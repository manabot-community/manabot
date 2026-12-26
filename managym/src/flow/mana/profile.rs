//! Board facts that determine whether a frozen payment model is sufficient.

use super::*;
use crate::flow::history_reads::HistoryReads;
use crate::flow::layers::{mana_ability_read_set, ReadSet, StateReads};
use crate::state::card::{DamageTransform, Keyword, Keywords, StaticAbility};
use crate::state::{
    ability::Condition,
    cost_modification::{ActivatedKind, CostChange, CostSubject},
    effect::Modification,
    predicate::CardPredicate,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::flow) struct BoardArithmeticProfile {
    pub(super) stateful_triggers: bool,
    pub(super) mana_multipliers: bool,
    pub(super) writes_non_pt: bool,
    /// A non-P/T write whose effect on other permanents can change during
    /// payment without its own source leaving (conditional static, non-type
    /// scope, ability inheritance, or mana-ability cost modifier).
    pub(super) dynamic_writes_non_pt: bool,
    stateful_abilities: bool,
    /// We cannot tell which departures affect at least one mana ability.
    untracked_abilities: bool,
    damage_replacements: bool,
    life_replacements: bool,
    pub(super) counter_or_zone_replacements: bool,
    /// A functioning printed skip replacement may exist (CR 614.10). Not a
    /// payment fact: this walk already sees every printed replacement, so step
    /// transitions need no battlefield scan of their own.
    pub(in crate::flow) skip_replacements: bool,
    /// A payment rule (mana ability, triggered mana, replacement or static)
    /// inspects keywords or abilities.
    reads_keywords: bool,
    reads: StateReads,
    /// Reads of statics that only add or remove payment-inert keywords. A
    /// tap that changes their output matters only when `reads_keywords`.
    keyword_reads: StateReads,
}

/// Keywords no payment step consults except through a keyword or ability
/// predicate: combat, evasion, targeting and destruction rules. Mana
/// abilities never target (CR 605.1a) and sacrifice ignores indestructible.
pub(in crate::flow) fn keywords_payment_inert(keywords: Keywords) -> bool {
    use Keyword::*;
    keywords.iter().all(|keyword| {
        matches!(
            keyword,
            Flying
                | Reach
                | Vigilance
                | Trample
                | FirstStrike
                | DoubleStrike
                | Defender
                | Menace
                | Hexproof
                | Shroud
                | Indestructible
        )
    })
}

// CR 602.5, 701.21a, 122.6. Removing a restriction during payment
// can make an unavailable mana ability payable.
fn restricts_payment(kind: &crate::state::card::Restriction) -> bool {
    use crate::state::card::Restriction::*;
    matches!(
        kind,
        CantActivateAbilities | CantBeSacrificed | CantHaveCountersPutOnIt
    )
}

impl BoardArithmeticProfile {
    pub(in crate::flow) fn of(view: &Characteristics, replacements: &[ReplacementEffect]) -> Self {
        let mut profile = Self {
            stateful_triggers: view.triggered_mana_abilities.iter().any(|trigger| {
                trigger.predicate
                    != (CardPredicate {
                        card_type: trigger.predicate.card_type,
                        ..Default::default()
                    })
            }),
            ..Default::default()
        };
        for trigger in &view.triggered_mana_abilities {
            let mut reads = ReadSet::default();
            reads.predicate(&trigger.predicate);
            profile.reads_keywords |= reads.reads_keywords();
        }
        for ability in &view.activated_abilities {
            profile.add_activation(ability);
        }
        for ability in &view.static_abilities {
            profile.add_static(ability);
        }
        for replacement in replacements {
            profile.add_replacement(replacement);
        }
        profile
    }

    fn add_activation(&mut self, ability: &ActivatedAbilityDefinition) {
        let Some(reads) = mana_ability_read_set(ability) else {
            return;
        };
        if ability_reads_board(ability) {
            self.stateful_abilities = true;
            self.untracked_abilities |= departure_reads(ability).is_none();
        }
        self.reads_keywords |= reads.reads_keywords();
        self.reads.merge(reads.state);
    }

    pub(in crate::flow) fn add_static(&mut self, ability: &StaticAbility) {
        if let Some(profile) = Self::for_static(ability) {
            self.merge(profile);
        }
    }

    fn for_static(ability: &StaticAbility) -> Option<Self> {
        use StaticAbility::*;

        let mut profile = Self::default();
        let mut reads = ReadSet::default();
        let mut inert_keywords = false;
        match ability {
            Continuous(effect) => {
                reads.scope(&effect.scope, effect.condition.as_ref());
                if effect.in_zone == Some(ZoneType::Graveyard) {
                    // CR 113.6m: the static functions only while its source sits in a graveyard.
                    reads.state.graveyard.any = true;
                }
                inert_keywords = !effect.modifications.is_empty();
                for modification in &effect.modifications {
                    reads.modification(modification);
                    profile.add_static_modification(modification);
                    inert_keywords &= matches!(
                        modification,
                        Modification::AddKeywords(keywords) | Modification::LoseKeywords(keywords)
                            if keywords_payment_inert(*keywords)
                    );
                }
                if profile.writes_non_pt
                    && (effect.condition.is_some()
                        || effect.in_zone.is_some()
                        || !static_scope_reads_only_types(&effect.scope))
                {
                    profile.dynamic_writes_non_pt = true;
                }
            }
            PlayerHas {
                modification,
                condition,
                ..
            } => {
                if let Some(condition) = condition {
                    reads.condition(condition);
                }
                profile.add_static_modification(modification);
                if profile.writes_non_pt && condition.is_some() {
                    profile.dynamic_writes_non_pt = true;
                }
            }
            KeywordGrant(grant) => {
                reads.scope(&grant.scope, grant.condition.as_ref());
                profile.writes_non_pt = grant.keywords.has(Keyword::Haste);
                profile.dynamic_writes_non_pt = profile.writes_non_pt
                    && (grant.condition.is_some() || !static_scope_reads_only_types(&grant.scope));
                inert_keywords = keywords_payment_inert(grant.keywords);
            }
            TypeGrant(grant) => {
                reads.scope(&grant.scope, grant.condition.as_ref());
                profile.writes_non_pt = true;
                profile.dynamic_writes_non_pt =
                    grant.condition.is_some() || !static_scope_reads_only_types(&grant.scope);
            }
            SetsLandType(set) => {
                reads.predicate(&set.predicate);
                if let Some(condition) = &set.condition {
                    reads.condition(condition);
                }
                profile.writes_non_pt = true;
                profile.dynamic_writes_non_pt =
                    set.condition.is_some() || !reads_only_types(&set.predicate);
            }
            GrantsAnyColorManaAbility(predicate) => {
                reads.predicate(predicate);
                profile.writes_non_pt = true;
                profile.dynamic_writes_non_pt = !reads_only_types(predicate);
            }
            CostModification(modifier) => {
                let never_mana = |kind: &Option<ActivatedKind>| {
                    matches!(
                        kind,
                        Some(ActivatedKind::Equip | ActivatedKind::PowerUp | ActivatedKind::Boast)
                    )
                };
                let (source, keyword) = match &modifier.subject {
                    CostSubject::Activated {
                        source,
                        ability,
                        non_mana,
                        ..
                    } => (Some(source), *non_mana || never_mana(ability)),
                    CostSubject::ThisActivated { ability } => (None, never_mana(ability)),
                    CostSubject::This | CostSubject::Spells { .. } | CostSubject::Plot => {
                        return None
                    }
                };
                if matches!(modifier.change, CostChange::Loyalty(_)) {
                    return None;
                }
                // Equip and power-up are never mana abilities, so no payment
                // step reads their price; exhaust abilities can be.
                if !keyword {
                    if let Some(source) = source {
                        reads.predicate(source);
                    }
                    reads.cost_modification(modifier);
                }
                profile.writes_non_pt = !keyword;
                profile.dynamic_writes_non_pt = !keyword;
            }
            Restriction(rule) if restricts_payment(&rule.kind) => {
                reads.scope(&rule.scope, rule.unless.as_ref());
                profile.writes_non_pt = true;
                profile.dynamic_writes_non_pt =
                    rule.unless.is_some() || !static_scope_reads_only_types(&rule.scope);
            }
            HasActivatedAbilitiesOf { predicate, .. } => {
                reads.inherited_abilities(predicate);
                profile.writes_non_pt = true;
                profile.dynamic_writes_non_pt = true;
            }
            AttachedHas(ability) => {
                reads = mana_ability_read_set(ability).unwrap_or_default();
                profile.writes_non_pt = true;
            }
            ActivateAbilitiesAsThoughHaste(predicate) => {
                profile.writes_non_pt = true;
                profile.dynamic_writes_non_pt = !reads_only_types(predicate);
            }
            HasChosenCreatureType | HasChosenBasicLandType | AttachedSetsCharacteristics(_) => {
                profile.writes_non_pt = true;
            }
            // Cast prices and permissions are settled before the first mana
            // payment. Combat, untap and ordinary triggers wait for priority.
            BeginOnBattlefield
            | BeginOnBattlefieldWith { .. }
            | OpeningHandReveal { .. }
            | AnyNumberInDeck
            | HexproofFrom(_)
            | AbilitiesCantTarget(_)
            | CantBeTargetedBy { .. }
            | Protection(_)
            | Landwalk(_)
            | SpellsCantBeCountered(_)
            | PlayPermission(_)
            | CastSpellsAsThoughFlash { .. }
            | BlockRestriction(_)
            | CantBeCountered
            | CantBeCopied
            | CantSpendManaToCast
            | FlashIf(_)
            | FlashWithCleanupSacrifice
            | CastOnlyIf(_)
            | Foretell(_)
            | Madness(_)
            | Miracle(_)
            | Companion(_)
            | Plot(_)
            | Dredge(_)
            | Morph(_)
            | Suspend { .. }
            | Ward(_)
            | Toxic(_)
            | Enlist
            | Vanishing(_)
            | Fading(_)
            | Reconfigure
            | LookAtLibraryTop
            | LookAtOpponentFaceDownCreatures
            | RevealLibraryTop
            | Restriction(_)
            | CreatureRule { .. }
            | AttackTax { .. }
            | SuppressEntersTriggers(_)
            | IgnoreHexproof(_)
            | SuppressWardTriggers(_)
            | KeepMarkedDamage
            | TriggersAdditionalTime(_)
            | OffBattlefieldCharacteristics { .. }
            | TriggeredGrant(_)
            | UntapsDuringOtherUntapSteps
            | MayNotUntap
            | UntapLimit { .. }
            | MayExertAsAttacks { .. }
            | SpellsHaveAssist { .. }
            | SpellsHaveCasualty { .. }
            | Splice { .. }
            | SpellsHaveConspire { .. }
            | SpellsHaveAlternative { .. }
            | GraveyardCardsHaveScavenge
            | CardsInHandHaveMiracle { .. } => return None,
        }
        profile.reads_keywords |= reads.reads_keywords();
        if inert_keywords {
            profile.keyword_reads = reads.state;
        } else {
            profile.reads = reads.state;
        }
        Some(profile)
    }

    /// Every state read of the static, including keyword-only grants.
    pub(in crate::flow) fn payment_reads(ability: &StaticAbility) -> Option<StateReads> {
        Self::for_static(ability).map(|profile| {
            let mut reads = profile.reads;
            reads.merge(profile.keyword_reads);
            reads
        })
    }

    /// State that can change what a payment step sees. Valid on a finished
    /// board profile, see [`Self::finish`].
    pub(in crate::flow) fn reads(self) -> StateReads {
        debug_assert_eq!(
            self.keyword_reads,
            StateReads::default(),
            "unfinished profile"
        );
        self.reads
    }

    /// Close a board's profile over its layer pass's reads, split as payment
    /// and keyword-only. Keyword-only reads count once, here, when a payment
    /// rule reads keywords.
    pub(in crate::flow) fn finish(&mut self, reads: StateReads, keyword_reads: StateReads) {
        self.reads.merge(reads);
        self.keyword_reads.merge(keyword_reads);
        if self.reads_keywords {
            self.reads.merge(self.keyword_reads);
        }
        self.keyword_reads = StateReads::default();
    }

    /// Keep a layer-suppressed ability's zone and keyword dependencies: a
    /// payment step may restore it.
    pub(in crate::flow) fn keep_suppressed(&mut self, seed: Self) {
        self.reads_keywords |= seed.reads_keywords;
        self.reads.graveyard.merge(seed.reads.graveyard);
        self.keyword_reads
            .graveyard
            .merge(seed.keyword_reads.graveyard);
    }

    pub(super) fn add_static_modification<N>(&mut self, modification: &Modification<N>) {
        use Modification::*;

        match modification {
            AddKeywords(keywords) | LoseKeywords(keywords) => {
                self.writes_non_pt |= keywords.has(Keyword::Haste);
            }
            LifeTotalCantChange | CantGainLife | ExileLibraryInsteadOfPayLife => {
                self.life_replacements = true
            }
            FirstCoinFlipWins
            | ReuseExhaustOnceEachTurn
            | ExtraPowerUpActivation
            | ExtraLoyaltyActivations(_)
            | ExtraBoastActivation
            | PayLifeForMana(_)
            | CantCastOrActivate
            | CantActivate(_) => self.writes_non_pt = true,
            CantActivatePowerUp
            | CantDraw
            | CantDrawMoreThan(_)
            | OpponentEffectsCantCauseDiscard
            | OpponentEffectsCantCauseSacrifice => {}
            DamageCantBePrevented(_) | SourcesDamageCantBePrevented { .. } => {
                self.damage_replacements = true
            }
            // Protection prevents damage (CR 702.16e).
            GrantStatic(ability) if matches!(**ability, StaticAbility::Protection(_)) => {
                self.damage_replacements = true;
            }
            Replacement(effect) => self.add_replacement(effect),
            Restriction(kind) => {
                use crate::state::card::Restriction::*;

                self.writes_non_pt |=
                    restricts_payment(kind) || matches!(kind, CantActivateNonmanaAbilities);
            }
            Copy(_) | HasAbilitiesOfSource => {
                self.writes_non_pt = true;
                self.dynamic_writes_non_pt = true;
            }
            GrantStatic(ability) => {
                self.writes_non_pt = true;
                if Self::for_static(ability).is_some_and(|inner| inner.dynamic_writes_non_pt) {
                    self.dynamic_writes_non_pt = true;
                }
            }
            StateBasedActionDoesntApply(_)
            | SetName(_)
            | SetCreatureTypes(_)
            | AddTypes(_)
            | RemoveTypes(_)
            | SetTypes { .. }
            | SetColors(_)
            | AddColors(_)
            | SetChosenColor
            | AddChosenColor
            | AddChosenCreatureType
            | SetBasicLandType(_)
            | SetChosenBasicLandType
            | GrantEmbalm
            | TriggersAdditionalTime
            | NoManaCost
            | SetLoyalty(_)
            | GrantActivated(_)
            | AddSubtypes(_)
            | LoseLandTypes
            | BecomeCreature
            | Nonlegendary
            | Legendary
            | LoseAllAbilities
            | LoseNonManaAbilities
            | Control
            | AllCreatureTypes => self.writes_non_pt = true,
            GrantTriggered(_)
            | SwitchPt
            | Firebending(_)
            | SetBasePt { .. }
            | ModifyPt { .. }
            | Saddled
            | KeepUnspentMana(_)
            | MaxHandSize(_)
            | NothingCanBeCountered
            | AttackRequirement(_)
            | EachCreatureAttacksAndAvoidsController
            | CreaturesAttackEachCombat
            | AttackTax(_)
            | AdditionalLandPlay
            | UnlimitedLandPlays
            | LoyaltyAtInstantSpeed(_)
            | NextCreatureCastFlash
            | SpellCost(_)
            | NextSpellCost(_)
            | NextSpellFree(_)
            | NextSpellHasStorm(_)
            | CreatureRule(_)
            | BlockRestriction(_)
            | CantCast(_)
            | CantCastMoreThan { .. }
            | CastOnlyFromHand
            | CantPlayFromHand
            | CastOnlyAsSorcery
            | CantCastOrActivateNonmana
            | HandRevealed
            | SeesOpponentsHands
            | ControlledWhileSearchingLibrary
            | SearchedCardsExiled
            | SpendAnyManaToCast(_)
            | SpendAnyColorToCast(_)
            | SpendAnyColorToActivate(_)
            | CantLoseAndOpponentsCantWin
            | DamageLifeFloor
            | PayLifeToAddMana
            | SetEnchant(_)
            | Hexproof => {}
        }
    }

    /// The shortcut callers also rule out mana abilities that read board
    /// characteristics. Ordinary P/T and keyword effects leave their taps fixed.
    pub(super) fn allows_independent_taps(self) -> bool {
        !self.writes_non_pt
            && !self.mana_multipliers
            && !self.damage_replacements
            && !self.life_replacements
            && !self.counter_or_zone_replacements
            && !self.reads.life
            && self.reads.history == HistoryReads::default()
    }

    pub(in crate::flow) fn add_replacement(&mut self, replacement: &ReplacementEffect) {
        match replacement {
            ReplacementEffect::ActiveIf { active_if, effect } => {
                let mut reads = ReadSet::default();
                reads.condition(active_if);
                self.reads_keywords |= reads.reads_keywords();
                self.reads.merge(reads.state);
                self.add_replacement(effect);
            }
            ReplacementEffect::ExileInstead | ReplacementEffect::ExileOnResolve { .. } => {
                self.counter_or_zone_replacements = true;
            }
            ReplacementEffect::Skip { .. } => self.skip_replacements = true,
            // Destruction is no payment event.
            ReplacementEffect::Regenerate
            | ReplacementEffect::ShieldDestruction
            | ReplacementEffect::DestroyInstead { .. } => {}
            ReplacementEffect::ModifyDamage {
                source,
                recipient,
                transform,
                ..
            } => {
                self.damage_replacements = true;
                let mut reads = ReadSet::default();
                for predicate in source
                    .predicate()
                    .into_iter()
                    .chain(recipient.permanent_predicate())
                {
                    reads.predicate(predicate);
                }
                if let DamageTransform::Add(value) = transform {
                    reads.value(value);
                }
                self.reads_keywords |= reads.reads_keywords();
                self.reads.merge(reads.state);
            }
            ReplacementEffect::MultiplyTappedMana { predicate, .. } => {
                let mut reads = ReadSet::default();
                reads.predicate(predicate);
                self.reads_keywords |= reads.reads_keywords();
                self.mana_multipliers = true;
                self.stateful_triggers |= *predicate
                    != (CardPredicate {
                        card_type: predicate.card_type,
                        ..Default::default()
                    });
            }
            ReplacementEffect::ModifyLifeGain { .. } => self.life_replacements = true,
            ReplacementEffect::ExileIfWouldDie { .. }
            | ReplacementEffect::EnterZoneInstead { .. }
            | ReplacementEffect::GraveyardInstead { .. }
            | ReplacementEffect::ModifyCounters { .. } => self.counter_or_zone_replacements = true,
            ReplacementEffect::AsEntersChoose { .. }
            | ReplacementEffect::AsEntersMove { .. }
            | ReplacementEffect::AsEntersPutCounter { .. }
            | ReplacementEffect::AsEntersCreateEmblem { .. }
            | ReplacementEffect::EnterOrZone { .. }
            | ReplacementEffect::DiscardedInstead { .. }
            | ReplacementEffect::DrawInstead { .. }
            | ReplacementEffect::ModifyMill { .. }
            | ReplacementEffect::ModifyDraw { .. }
            | ReplacementEffect::ConniveInstead { .. }
            | ReplacementEffect::EntersPrepared
            | ReplacementEffect::EntersTapped { .. }
            | ReplacementEffect::EntersAttacking { .. }
            | ReplacementEffect::EntersUntapped { .. }
            | ReplacementEffect::EntersTappedUnless(_)
            | ReplacementEffect::Riot { .. }
            | ReplacementEffect::EntersWithCounters { .. }
            | ReplacementEffect::UnspentManaBecomesRed
            | ReplacementEffect::AsTransforms(_)
            | ReplacementEffect::MultiplyTokens { .. }
            | ReplacementEffect::AddTokens { .. }
            | ReplacementEffect::ReplaceTokenCreation { .. }
            | ReplacementEffect::EntersAsCopy { .. } => {}
        }
    }

    pub(in crate::flow) fn add_effect(&mut self, modification: &Modification) {
        if let Modification::Replacement(effect) = modification {
            self.add_replacement(effect);
        }
    }

    pub(in crate::flow) fn merge(&mut self, other: Self) {
        self.stateful_triggers |= other.stateful_triggers;
        self.mana_multipliers |= other.mana_multipliers;
        self.writes_non_pt |= other.writes_non_pt;
        self.dynamic_writes_non_pt |= other.dynamic_writes_non_pt;
        self.stateful_abilities |= other.stateful_abilities;
        self.untracked_abilities |= other.untracked_abilities;
        self.damage_replacements |= other.damage_replacements;
        self.life_replacements |= other.life_replacements;
        self.counter_or_zone_replacements |= other.counter_or_zone_replacements;
        self.skip_replacements |= other.skip_replacements;
        self.reads_keywords |= other.reads_keywords;
        self.reads.merge(other.reads);
        self.keyword_reads.merge(other.keyword_reads);
    }

    pub(super) fn stateful_tap(self) -> bool {
        let reads = self.reads();
        reads.tapped || reads.mana
    }

    pub(super) fn sensitive_tap(self) -> bool {
        self.stateful_triggers || self.dynamic_writes_non_pt
    }

    pub(super) fn inert_for_unused_mana(self) -> bool {
        !self.dynamic_writes_non_pt
            && !self.reads().mana
            && !self.reads().graveyard.any
            && !self.untracked_abilities
            && !self.stateful_triggers
            && !self.counter_or_zone_replacements
    }

    /// The profile covers every layered mana ability before output and cost finalization.
    pub(super) fn mana_ability_reads_board(&self, raw: &ActivatedAbilityDefinition) -> bool {
        let reads = self.stateful_abilities && ability_reads_board(raw);
        debug_assert_eq!(reads, ability_reads_board(raw));
        reads
    }

    pub(super) fn activation_mutates(self, facts: ActivationFacts, help: Help) -> bool {
        let reads = self.reads();
        facts.announces_x
            || facts.chosen_exile
            || facts.exhaust_closes_reuse
            || facts.funded_tap_cost
            || facts.counters
            || facts.counter_tap && (reads.counters || self.counter_or_zone_replacements)
            || facts.discards_hand
            || facts.unverified_suffix
            || facts.life
                && (reads.life
                    || reads.history.reads(HistoryReads::LIFE_CHANGE)
                    || self.stateful_triggers
                    || self.damage_replacements
                    || self.life_replacements)
            || facts.sacrifices
                && (facts.rule_source
                    || self.untracked_abilities
                    || facts.read_source
                    || reads.graveyard.any
                    || self.sensitive_tap()
                    || self.counter_or_zone_replacements
                    || help.delve.is_some())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct ActivationFacts {
    /// A chosen tap must survive the nested activations that fund its fee.
    pub(super) funded_tap_cost: bool,
    /// This payment step can make previously used exhaust abilities unavailable.
    pub(super) exhaust_closes_reuse: bool,
    pub(super) counters: bool,
    pub(super) counter_tap: bool,
    pub(super) life: bool,
    pub(super) sacrifices: bool,
    pub(super) announces_x: bool,
    pub(super) chosen_exile: bool,
    pub(super) rule_source: bool,
    /// Another mana ability's output or activation condition may read the departing source.
    pub(super) read_source: bool,
    pub(super) discards_hand: bool,
    pub(super) unverified_suffix: bool,
    pub(super) reads: bool,
}

impl ActivationFacts {
    /// `activation_mutates` holds for the union exactly when it holds for
    /// either side. It asks about a departing source only when it departs.
    pub(super) fn union(self, other: Self) -> Self {
        Self {
            funded_tap_cost: self.funded_tap_cost || other.funded_tap_cost,
            exhaust_closes_reuse: self.exhaust_closes_reuse || other.exhaust_closes_reuse,
            counters: self.counters || other.counters,
            counter_tap: self.counter_tap || other.counter_tap,
            life: self.life || other.life,
            sacrifices: self.sacrifices || other.sacrifices,
            announces_x: self.announces_x || other.announces_x,
            chosen_exile: self.chosen_exile || other.chosen_exile,
            rule_source: self.sacrifices && self.rule_source
                || other.sacrifices && other.rule_source,
            read_source: self.sacrifices && self.read_source
                || other.sacrifices && other.read_source,
            discards_hand: self.discards_hand || other.discards_hand,
            unverified_suffix: self.unverified_suffix || other.unverified_suffix,
            reads: self.reads || other.reads,
        }
    }
}

/// Read the original definition before dynamic output is priced on this board.
fn ability_reads_board(ability: &ActivatedAbilityDefinition) -> bool {
    ability.has_dynamic_mana_output()
        || ability.restrictions.condition.is_some()
        || cost_reads_board(ability)
}

fn cost_reads_board(ability: &ActivatedAbilityDefinition) -> bool {
    ability.tap_cost().is_some()
        || ability.sacrifice().is_some()
        || !ability.cost_modifications.is_empty()
}

/// A controlled permanent whose departure may change output or availability.
struct DepartureRead<'a> {
    predicate: &'a CardPredicate,
    /// Only its colors matter, so a colorless permanent doesn't count.
    colors_only: bool,
}

/// An empty set means no departure matters. None means we need exact search.
fn departure_reads(
    ability: &ActivatedAbilityDefinition,
) -> Option<SmallVec<[DepartureRead<'_>; 2]>> {
    let (output, []) = ability.mana_parts()? else {
        return None;
    };
    if cost_reads_board(ability) {
        return None;
    }

    let mut reads = SmallVec::new();
    match output {
        Effect::AddManaPerColor { predicate }
        | Effect::AddManaOfType {
            of: ManaTypeSource::ColorsAmong(predicate),
        } => reads.push(DepartureRead {
            predicate,
            colors_only: true,
        }),
        Effect::AddManaOfType {
            of: ManaTypeSource::CouldProduce(predicate),
        } => reads.push(DepartureRead {
            predicate,
            colors_only: false,
        }),
        // Linked notes and fixed combinations do not read other permanents.
        Effect::AddManaOfType {
            of: ManaTypeSource::LastNoted,
        }
        | Effect::AddManaCombination {
            amount: EffectValue::Fixed(_),
            ..
        } => {}
        // Food Chain reads only the mana value of its own paid cost.
        Effect::AddOneColorManaValue { amount, .. } if value_reads_only_paid_mana_value(amount) => {
        }
        _ if ability.has_dynamic_mana_output() => return None,
        _ => {}
    }
    if let Some(condition) = &ability.restrictions.condition {
        add_condition_reads(condition, &mut reads)?;
    }
    reads
        .iter()
        .all(|read| reads_only_types(read.predicate))
        .then_some(reads)
}

/// A count can change only if a match leaves, regardless of threshold or polarity.
fn add_condition_reads<'a>(
    condition: &'a Condition,
    reads: &mut SmallVec<[DepartureRead<'a>; 2]>,
) -> Option<()> {
    match condition {
        // Entry time cannot change during payment. The model tracks source presence.
        Condition::SourceMatches(predicate) => (*predicate
            == CardPredicate {
                entered_this_turn: true,
                ..Default::default()
            })
        .then_some(()),
        Condition::AnyOf(children) | Condition::AllOf(children) => children
            .iter()
            .try_for_each(|child| add_condition_reads(child, reads)),
        Condition::Not(child) => add_condition_reads(child, reads),
        _ => {
            let (predicate, _) = condition.control_count_threshold()?;
            reads.push(DepartureRead {
                predicate,
                colors_only: false,
            });
            Some(())
        }
    }
}

fn value_reads_only_paid_mana_value(value: &EffectValue) -> bool {
    match value {
        EffectValue::Fixed(_) => true,
        EffectValue::Property {
            of,
            property: crate::state::ability::ObjectProperty::ManaValue,
            ..
        } => matches!(of.as_ref(), crate::state::ability::ObjectSelector::Paid(_)),
        EffectValue::Arithmetic { left, right, .. } => {
            value_reads_only_paid_mana_value(left) && value_reads_only_paid_mana_value(right)
        }
        _ => false,
    }
}

/// No tap or sacrifice during payment changes which permanents these match.
fn reads_only_types(predicate: &CardPredicate) -> bool {
    fn strip_supertype(predicate: &mut CardPredicate) {
        predicate.supertype = None;
        for child in predicate.any_of.iter_mut().chain(&mut predicate.none_of) {
            strip_supertype(child);
        }
    }
    if predicate.only_types_subtypes_and_colors() {
        return true;
    }
    let mut stripped = predicate.clone();
    strip_supertype(&mut stripped);
    stripped.only_types_subtypes_and_colors()
}

fn static_scope_reads_only_types(scope: &crate::state::card::StaticScope) -> bool {
    use crate::state::card::StaticScope;
    match scope {
        StaticScope::This
        | StaticScope::Attached
        | StaticScope::AllObjects
        | StaticScope::YourCreaturesAndCreatureCards
        | StaticScope::SpellsYouControl(_) => true,
        StaticScope::Matching { predicate, .. } => reads_only_types(predicate),
        StaticScope::AttachedToThis(_)
        | StaticScope::AttackingYou(_)
        | StaticScope::AttackingOpponent(_)
        | StaticScope::AttackingEnchantedPlayer => false,
    }
}

impl Game {
    /// Could losing this permanent change a mana ability's output or availability?
    pub(super) fn mana_departure_reads(
        &self,
        board: &LayerBoard,
        player: PlayerId,
        permanent: PermanentId,
    ) -> bool {
        board.arithmetic.stateful_abilities
            && self.iter_battlefield_permanents(player).any(|reader| {
                board
                    .view(reader)
                    .activated_abilities
                    .iter()
                    .filter_map(|ability| departure_reads(ability))
                    .flatten()
                    .any(|read| {
                        !(read.colors_only && board.view(permanent).colors.is_empty())
                            && self.permanent_matches_predicate_on_board(
                                permanent,
                                read.predicate,
                                Asker::if_present(self.permanent_object(reader)),
                                board,
                            )
                    })
            })
    }

    pub(super) fn supplies_payment_rules(&self, object: ObjectId, view: &Characteristics) -> bool {
        !view.static_abilities.is_empty()
            || !view.triggered_mana_abilities.is_empty()
            || self.state[object]
                .replacement_effects
                .iter()
                .any(|replacement| {
                    !matches!(
                        replacement,
                        ReplacementEffect::EntersWithCounters {
                            on: crate::state::card::EntryScope::This,
                            ..
                        }
                    )
                })
            || self
                .state
                .exile_links
                .iter()
                .any(|link| link.source == object)
            || self
                .state
                .effects
                .as_slice()
                .iter()
                .any(|effect| effect.source_object == Some(object))
    }
}

#[cfg(test)]
#[test]
fn mana_departure_profile_distinguishes_stable_conditions_and_fixed_combinations() {
    let pack = default_content_pack();
    for (name, untracked) in [
        ("Bleachbone Verge", false),
        ("Dark Fortress", false),
        ("Mox Jasper", false),
        ("Baxter Building", false),
        ("Cascading Cataracts", false),
        ("Fanatic of Rhonas", true),
        ("Lys Alana Dignitary", true),
    ] {
        let card = pack.definition(pack.definition_id(name).unwrap()).unwrap();
        let mut profile = BoardArithmeticProfile::default();
        for ability in &card.printed.activated_abilities {
            profile.add_activation(ability);
        }
        assert!(profile.stateful_abilities, "{name}");
        assert_eq!(profile.untracked_abilities, untracked, "{name}");
    }
}

#[cfg(test)]
#[test]
fn mana_departure_reads_include_both_output_and_condition() {
    let lands = CardPredicate::land();
    let creatures = CardPredicate::creature();
    let count = ObjectSelector::each_you_control(creatures.clone()).count();
    let mut ability = ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Tapped)],
        effects: vec![Effect::AddManaOfType {
            of: ManaTypeSource::CouldProduce(Box::new(lands.clone())),
        }]
        .into(),
        ..Default::default()
    };
    ability.restrictions.condition = Some(Box::new(Condition::AllOf(vec![Condition::Not(
        Box::new(Condition::at_least(count.clone(), 2)),
    )])));
    {
        let reads = departure_reads(&ability).unwrap();
        assert_eq!(reads.len(), 2);
        for predicate in [&lands, &creatures] {
            assert!(reads
                .iter()
                .any(|read| !read.colors_only && read.predicate == predicate));
        }
    }

    ability.effects = vec![Effect::AddManaCombination {
        amount: count,
        colors: [Color::Green, Color::White].into(),
        restriction: None,
    }]
    .into();
    assert!(departure_reads(&ability).is_none());
}

/// A life-cost mana ability is only worth probing when a static reads life.
#[cfg(test)]
#[test]
fn life_cost_activation_ignores_speed_only_reads() {
    let facts = ActivationFacts {
        life: true,
        ..Default::default()
    };
    let with = |reads| {
        let mut profile = BoardArithmeticProfile::default();
        profile.finish(reads, StateReads::default());
        profile.activation_mutates(facts, Help::default())
    };
    let mut speed = StateReads::default();
    speed.speed = true;
    let mut life = StateReads::default();
    life.life = true;
    assert!(!with(speed));
    assert!(with(life));
}

/// Exhaust abilities can be mana abilities (Loot, the Pathfinder), so their
/// cost reductions are payment reads; equip never is.
#[cfg(test)]
#[test]
fn exhaust_cost_modification_is_a_payment_read_but_equip_is_not() {
    use crate::state::cost_modification::CostModification;
    let reducing = |ability| {
        StaticAbility::from(CostModification::reduce(
            CostSubject::Activated {
                source: CardPredicate {
                    tapped: true,
                    ..Default::default()
                },
                ability: Some(ability),
                other: true,
                non_mana: false,
                any_zone: false,
            },
            2,
        ))
    };
    let exhaust = BoardArithmeticProfile::payment_reads(&reducing(ActivatedKind::Exhaust))
        .expect("exhaust reductions are tracked");
    let equip = BoardArithmeticProfile::payment_reads(&reducing(ActivatedKind::Equip))
        .expect("equip reductions are tracked");
    assert_ne!(exhaust, equip, "exhaust reads its source predicate");
}

#[cfg(test)]
#[test]
fn catalog_payment_rules_report_graveyard_and_exile_reads() {
    fn mentions_zone(value: &serde_json::Value) -> bool {
        use serde_json::Value;
        match value {
            Value::String(value) => matches!(value.as_str(), "Graveyard" | "Exile"),
            Value::Array(values) => values.iter().any(mentions_zone),
            Value::Object(fields) => fields.iter().any(|(key, value)| {
                // A granted trigger resolves later; it is not read while paying.
                if key == "GrantTriggered" {
                    return false;
                }
                // A spend restriction constrains mana later; paying never reads the zone.
                if key == "restriction" {
                    return false;
                }
                // Exile as a payment operation names the destination.
                // Recurse through its selector like any other cost field.
                if key == "Exile" && value.get("what").is_some() {
                    return mentions_zone(value);
                }
                if let ("Move", Value::Object(movement)) = (key.as_str(), value) {
                    // A destination is a write. Selectors may still read zones.
                    return movement
                        .iter()
                        .any(|(field, value)| field != "to" && mentions_zone(value));
                }
                matches!(key.as_str(), "Graveyard" | "Exile" | "AnyGraveyardAtLeast")
                    || mentions_zone(value)
            }),
            _ => false,
        }
    }

    fn check(
        name: &str,
        ability: &impl serde::Serialize,
        reads: Option<StateReads>,
        missed: &mut Vec<String>,
    ) {
        if reads.is_some_and(|reads| !reads.graveyard.any) {
            let definition = serde_json::to_value(ability).unwrap();
            if mentions_zone(&definition) {
                missed.push(format!("{name}: {definition}"));
            }
        }
    }

    assert!(!mentions_zone(&serde_json::json!({
        "Exile": {"what": {"Chosen": {"clause": {"zones": ["Battlefield"]}}}}
    })));
    assert!(mentions_zone(&serde_json::json!({
        "Exile": {"what": {"Each": {"clause": {"zones": ["Exile"]}}}}
    })));

    let mut missed = Vec::new();
    for row in crate::cards::content_pack::default_content_pack().definitions() {
        for printing in std::iter::once(row.printed.as_ref()).chain(
            row.inset
                .iter()
                .map(|inset| inset.characteristics().as_ref()),
        ) {
            for ability in &printing.statics {
                let reads = BoardArithmeticProfile::payment_reads(ability);
                check(&printing.name, ability, reads, &mut missed);
            }
            for ability in &printing.activated_abilities {
                check(
                    &printing.name,
                    ability,
                    crate::flow::layers::mana_ability_reads(ability),
                    &mut missed,
                );
            }
        }
    }
    assert!(
        missed.is_empty(),
        "untracked payment reads:\n{}",
        missed.join("\n")
    );
}

#[cfg(test)]
#[test]
fn unconditional_type_and_color_statics_do_not_couple_unrelated_sacrifices() {
    use crate::state::card::{StaticContinuous, StaticScope};
    use crate::state::cost_modification::CostModification;
    use crate::state::predicate::CardPredicate;

    let unconditional_land_types = StaticAbility::Continuous(StaticContinuous {
        scope: StaticScope::you_control(CardPredicate {
            card_type: Some(crate::state::card::CardType::Land),
            ..Default::default()
        }),
        condition: None,
        characteristic_defining: false,
        in_zone: None,
        modifications: vec![Modification::AddSubtypes(vec!["Plains".into()])],
    });
    let unconditional = BoardArithmeticProfile::for_static(&unconditional_land_types).unwrap();
    assert!(unconditional.writes_non_pt);
    assert!(!unconditional.dynamic_writes_non_pt);
    assert!(!unconditional.sensitive_tap());

    let conditional_land_types = StaticAbility::Continuous(StaticContinuous {
        scope: StaticScope::you_control(CardPredicate {
            card_type: Some(crate::state::card::CardType::Land),
            ..Default::default()
        }),
        condition: Some(Condition::ControlsDistinctNamesAtLeast {
            count: 3,
            predicate: CardPredicate {
                card_type: Some(crate::state::card::CardType::Land),
                ..Default::default()
            },
            split_names: false,
        }),
        characteristic_defining: false,
        in_zone: None,
        modifications: vec![Modification::AddSubtypes(vec!["Plains".into()])],
    });
    let conditional = BoardArithmeticProfile::for_static(&conditional_land_types).unwrap();
    assert!(conditional.writes_non_pt);
    assert!(conditional.dynamic_writes_non_pt);
    assert!(conditional.sensitive_tap());

    let zirda = StaticAbility::from(CostModification::reduce(
        CostSubject::Activated {
            source: CardPredicate::default(),
            ability: None,
            other: false,
            non_mana: true,
            any_zone: true,
        },
        2,
    ));
    let zirda_profile = BoardArithmeticProfile::for_static(&zirda).unwrap();
    assert!(!zirda_profile.writes_non_pt);
    assert!(!zirda_profile.dynamic_writes_non_pt);
}

/// Reflecting Pool runs every mana output it finds, but its own read set
/// leaves their state reads to the abilities that own them. Those count only
/// when the payment engine runs the ability. A loyalty ability's are missed:
/// nothing in the catalog makes a planeswalker a land.
#[cfg(test)]
#[test]
fn every_board_read_mana_output_reports_its_own_payment_reads() {
    use crate::state::card::{is_mana_output, mana_output_choices};

    for row in crate::cards::content_pack::default_content_pack().definitions() {
        for ability in &row.printed.activated_abilities {
            let reads_board = ability
                .effects
                .all_effects()
                .any(|effect| is_mana_output(effect) && mana_output_choices(effect).is_none());
            assert!(
                !reads_board
                    || ability.loyalty_cost().is_some()
                    || mana_ability_read_set(ability).is_some(),
                "{} has a mana output no payment read set covers",
                row.printed.name
            );
        }
    }
}

#[cfg(test)]
#[test]
fn coupled_colors_depend_on_payment_restrictions() {
    use crate::state::card::{Restriction::*, StaticScope};

    for (kind, independent) in [
        (CantActivateAbilities, false),
        (CantBeSacrificed, false),
        (CantHaveCountersPutOnIt, false),
        (DoesntUntap, true),
    ] {
        let mut printed = BoardArithmeticProfile::default();
        printed.add_static(&StaticAbility::restriction(StaticScope::This, kind));
        let mut applied = BoardArithmeticProfile::default();
        applied.add_static_modification(&Modification::<i32>::Restriction(kind));
        assert_eq!(printed.allows_independent_taps(), independent, "{kind:?}");
        assert_eq!(applied.allows_independent_taps(), independent, "{kind:?}");
    }
}
