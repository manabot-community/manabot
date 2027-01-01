//! Board facts that determine whether a frozen payment model is sufficient.

use super::*;
use crate::compiler::facts::{mana_ability_reads, mana_parts_reads};
use crate::flow::history_reads::HistoryMask;
use crate::flow::layers::{fixed_entry_mana, seed_statics};
use crate::state::card::{
    is_static_mana_output, DamageTransform, Keyword, Keywords, PrintedCharacteristics,
    StaticAbility, TriggeredManaAbility,
};
use crate::state::{
    ability::Condition,
    cost_modification::{ActivatedKind, CostChange, CostSubject},
    effect::Modification,
    predicate::CardPredicate,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::flow) struct PaymentMask(u16);

impl std::ops::BitOr for PaymentMask {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl PaymentMask {
    pub(in crate::flow) const STATEFUL_TRIGGERS: Self = Self(1 << 0);
    pub(in crate::flow) const MANA_MULTIPLIERS: Self = Self(1 << 1);
    pub(in crate::flow) const WRITES_NON_PT: Self = Self(1 << 2);
    /// A non-P/T write can change during payment without its source leaving.
    pub(in crate::flow) const DYNAMIC_WRITES_NON_PT: Self = Self(1 << 3);
    const STATEFUL_ABILITIES: Self = Self(1 << 4);
    /// We cannot tell which departures affect at least one mana ability.
    const UNTRACKED_ABILITIES: Self = Self(1 << 5);
    const DAMAGE_REPLACEMENTS: Self = Self(1 << 6);
    const LIFE_REPLACEMENTS: Self = Self(1 << 7);
    pub(in crate::flow) const COUNTER_OR_ZONE_REPLACEMENTS: Self = Self(1 << 8);
    /// The same scan finds printed skip replacements for step transitions (CR 614.10).
    pub(in crate::flow) const SKIP_REPLACEMENTS: Self = Self(1 << 9);
    /// A payment rule inspects keywords or abilities.
    const READS_KEYWORDS: Self = Self(1 << 10);
    const DYNAMIC_ACTIVATIONS: Self = Self(1 << 11);

    pub(in crate::flow) fn has(self, mask: Self) -> bool {
        self.0 & mask.0 != 0
    }

    fn include(&mut self, mask: Self) {
        self.0 |= mask.0;
    }

    fn note_non_pt_write(&mut self, dynamic: bool) {
        self.include(Self::WRITES_NON_PT);
        self.include_if(Self::DYNAMIC_WRITES_NON_PT, dynamic);
    }

    fn include_if(&mut self, mask: Self, enabled: bool) {
        if enabled {
            self.include(mask);
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::flow) struct BoardArithmeticProfile {
    pub(in crate::flow) flags: PaymentMask,
    pub(in crate::flow) reads: StateReads,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PaymentProfileBuilder {
    flags: PaymentMask,
    reads: StateReads,
    /// An inert grant matters only if some payment rule reads keywords.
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

impl PaymentProfileBuilder {
    /// A fixed entry choice can turn dynamic output into ordinary mana.
    /// In that case classify the materialized activation on the live seed.
    pub(crate) fn printed(face: &PrintedCharacteristics) -> Option<Self> {
        if face.activated_abilities.iter().any(fixed_entry_mana) {
            return None;
        }
        Some(Self::collect(
            &face.triggered_mana_abilities,
            &face.activated_abilities,
            seed_statics(face).map(|(_, a)| a),
            &face.replacement_effects,
        ))
    }

    pub(in crate::flow) fn of(view: &Characteristics, replacements: &[ReplacementEffect]) -> Self {
        Self::collect(
            &view.triggered_mana_abilities,
            view.activated_abilities.iter().map(|a| &a.ability),
            &view.static_abilities,
            replacements,
        )
    }

    fn collect<'a>(
        triggers: &[TriggeredManaAbility],
        activations: impl IntoIterator<Item = &'a ActivatedAbilityDefinition>,
        statics: impl IntoIterator<Item = &'a StaticAbility>,
        replacements: &[ReplacementEffect],
    ) -> Self {
        let mut profile = Self::default();
        for trigger in triggers {
            profile.add_trigger(&trigger.predicate);
        }
        for ability in activations {
            profile.add_activation(ability);
        }
        for ability in statics {
            profile.add_static(ability);
        }
        for replacement in replacements {
            profile.add_replacement(replacement);
        }
        profile
    }

    fn add_trigger(&mut self, predicate: &CardPredicate) {
        let mut reads = StateReads::default();
        reads.predicate(predicate);
        self.flags
            .include_if(PaymentMask::READS_KEYWORDS, reads.reads_keywords());
        self.flags.include_if(
            PaymentMask::STATEFUL_TRIGGERS,
            *predicate
                != (CardPredicate::default()
                    .with(|fields| fields.card_type = predicate.fast().card_type)),
        );
    }

    fn add_reads(&mut self, reads: StateReads) {
        self.flags
            .include_if(PaymentMask::READS_KEYWORDS, reads.reads_keywords());
        self.reads.merge_state(reads);
    }

    pub(in crate::flow) fn has_dynamic_activations(&self) -> bool {
        self.flags.has(PaymentMask::DYNAMIC_ACTIVATIONS)
    }

    fn add_activation(&mut self, ability: &ActivatedAbilityDefinition) {
        let parts = ability.mana_parts();
        let dynamic = parts.is_some_and(|(output, _)| !is_static_mana_output(output));
        self.flags.include_if(
            PaymentMask::DYNAMIC_ACTIVATIONS,
            dynamic || activation_cost_is_dynamic(ability),
        );
        let Some((output, suffix)) = parts else {
            return;
        };
        if dynamic || availability_reads_board(ability) {
            self.flags.include(PaymentMask::STATEFUL_ABILITIES);
            self.flags.include_if(
                PaymentMask::UNTRACKED_ABILITIES,
                !suffix.is_empty() || output_departure_reads(ability, output).is_none(),
            );
        }
        self.add_reads(mana_parts_reads(ability, output, suffix));
    }

    pub(in crate::flow) fn add_static(&mut self, ability: &StaticAbility) {
        if let Some(profile) = Self::for_static(ability) {
            self.merge(profile);
        }
    }

    fn for_static(ability: &StaticAbility) -> Option<Self> {
        use StaticAbility::*;

        let mut profile = Self::default();
        let mut reads = StateReads::default();
        let mut inert_keywords = false;
        match ability {
            Continuous(effect) => {
                reads.scope(&effect.scope, effect.condition.as_ref());
                if effect.in_zone == Some(ZoneType::Graveyard) {
                    // CR 113.6m: the static functions only while its source sits in a graveyard.
                    reads.facts.include(FactMask::GRAVEYARD);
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
                if profile.flags.has(PaymentMask::WRITES_NON_PT)
                    && (effect.condition.is_some()
                        || effect.in_zone.is_some()
                        || !static_scope_reads_only_types(&effect.scope))
                {
                    profile.flags.include(PaymentMask::DYNAMIC_WRITES_NON_PT);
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
                if profile.flags.has(PaymentMask::WRITES_NON_PT) && condition.is_some() {
                    profile.flags.include(PaymentMask::DYNAMIC_WRITES_NON_PT);
                }
            }
            KeywordGrant(grant) => {
                reads.scope(&grant.scope, grant.condition.as_ref());
                if grant.keywords.has(Keyword::Haste) {
                    profile.flags.note_non_pt_write(
                        grant.condition.is_some() || !static_scope_reads_only_types(&grant.scope),
                    );
                }
                inert_keywords = keywords_payment_inert(grant.keywords);
            }
            TypeGrant(grant) => {
                reads.scope(&grant.scope, grant.condition.as_ref());
                profile.flags.note_non_pt_write(
                    grant.condition.is_some() || !static_scope_reads_only_types(&grant.scope),
                );
            }
            SetsLandType(set) => {
                reads.predicate(&set.predicate);
                if let Some(condition) = &set.condition {
                    reads.condition(condition);
                }
                profile.flags.note_non_pt_write(
                    set.condition.is_some() || !reads_only_types(&set.predicate),
                );
            }
            GrantsAnyColorManaAbility(predicate) => {
                reads.predicate(predicate);
                profile
                    .flags
                    .note_non_pt_write(!reads_only_types(predicate));
            }
            CostModification(modifier) => {
                let never_mana = |kind: &Option<ActivatedKind>| {
                    matches!(
                        kind,
                        Some(ActivatedKind::Equip | ActivatedKind::PowerUp | ActivatedKind::Boast)
                    )
                };
                let (source, non_mana) = match &modifier.subject {
                    CostSubject::Activated {
                        source,
                        ability,
                        non_mana,
                        ..
                    } => (Some(source), *non_mana || never_mana(ability)),
                    CostSubject::ThisActivated { ability } => (None, never_mana(ability)),
                    CostSubject::This
                    | CostSubject::Spells { .. }
                    | CostSubject::Plot
                    | CostSubject::Unlock
                    | CostSubject::ThisDisguise => return None,
                };
                if matches!(modifier.change, CostChange::Loyalty(_)) {
                    return None;
                }
                // Equip and power-up are never mana abilities, so no payment
                // step reads their price; exhaust abilities can be.
                if !non_mana {
                    if let Some(source) = source {
                        reads.predicate(source);
                    }
                    reads.cost_modification(modifier);
                    profile.flags.note_non_pt_write(true);
                }
            }
            Restriction(rule) if restricts_payment(&rule.kind) => {
                reads.scope(&rule.scope, rule.unless.as_ref());
                profile.flags.note_non_pt_write(
                    rule.unless.is_some() || !static_scope_reads_only_types(&rule.scope),
                );
            }
            HasActivatedAbilitiesOf {
                source, predicate, ..
            } => {
                reads.inherited_abilities(*source, predicate);
                profile.flags.note_non_pt_write(true);
            }
            AttachedHas(ability) => {
                reads = mana_ability_reads(ability).unwrap_or_default();
                profile.flags.include(PaymentMask::WRITES_NON_PT);
            }
            ActivateAbilitiesAsThoughHaste(predicate) => {
                profile
                    .flags
                    .note_non_pt_write(!reads_only_types(predicate));
            }
            HasChosenCreatureType | HasChosenBasicLandType | AttachedSetsCharacteristics(_) => {
                profile.flags.include(PaymentMask::WRITES_NON_PT);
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
            | Disguise(_)
            | Suspend { .. }
            | Ward(_)
            | Toxic(_)
            | Enlist
            | Vanishing(_)
            | Fading(_)
            | Reconfigure
            | LookAtLibraryTop
            | PlotLibraryTop
            | RevealLibraryTop
            | Restriction(_)
            | CreatureRule { .. }
            | AttackTax { .. }
            | BlockTax { .. }
            | SuppressEntersTriggers(_)
            | IgnoreHexproof(_)
            | SuppressWardTriggers(_)
            | KeepMarkedDamage
            | TriggersAdditionalTime(_)
            | OffBattlefieldCharacteristics { .. }
            | TriggeredGrant(_)
            | UntapsDuringOtherUntapSteps
            | UntapsPermanentsDuringOtherUntapSteps(_)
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
        profile
            .flags
            .include_if(PaymentMask::READS_KEYWORDS, reads.reads_keywords());
        if inert_keywords {
            profile.keyword_reads.merge_state(reads);
        } else {
            profile.reads.merge_state(reads);
        }
        Some(profile)
    }

    /// Every state read of the static, including keyword-only grants.
    pub(crate) fn payment_reads(ability: &StaticAbility) -> Option<StateReads> {
        Self::for_static(ability).map(|profile| {
            let mut reads = profile.reads;
            reads.merge_state(profile.keyword_reads);
            reads
        })
    }

    /// Close over every source before deciding if keyword-only grants matter.
    pub(in crate::flow) fn finish(
        mut self,
        reads: StateReads,
        keyword_reads: StateReads,
    ) -> BoardArithmeticProfile {
        self.reads.merge_state(reads);
        if self.flags.has(PaymentMask::READS_KEYWORDS) {
            self.reads.merge_state(self.keyword_reads);
            self.reads.merge_state(keyword_reads);
        }
        BoardArithmeticProfile {
            flags: self.flags,
            reads: self.reads,
        }
    }

    /// Keep a layer-suppressed ability's zone and keyword dependencies: a
    /// payment step may restore it.
    pub(in crate::flow) fn keep_suppressed(&mut self, seed: Self) {
        self.flags.include_if(
            PaymentMask::READS_KEYWORDS,
            seed.flags.has(PaymentMask::READS_KEYWORDS),
        );
        self.reads.facts.include(seed.reads.facts.graveyard());
        self.keyword_reads
            .facts
            .include(seed.keyword_reads.facts.graveyard());
    }

    pub(super) fn add_static_modification<N>(&mut self, modification: &Modification<N>) {
        use Modification::*;

        match modification {
            AddKeywords(keywords) | LoseKeywords(keywords) => {
                self.flags
                    .include_if(PaymentMask::WRITES_NON_PT, keywords.has(Keyword::Haste));
            }
            DamageLifeFloor | LifeTotalCantChange | CantGainLife | ExileLibraryInsteadOfPayLife => {
                self.flags.include(PaymentMask::LIFE_REPLACEMENTS)
            }
            FirstCoinFlipWins
            | ReuseExhaustOnceEachTurn
            | ExtraPowerUpActivation
            | ExtraLoyaltyActivations(_)
            | ExtraBoastActivation
            | PayLifeForMana(_)
            | CantCastOrActivate
            | CantActivate(_) => self.flags.include(PaymentMask::WRITES_NON_PT),
            CantActivatePowerUp
            | CantDraw
            | CantDrawMoreThan(_)
            | OpponentEffectsCantCauseDiscard
            | OpponentEffectsCantCauseSacrifice => {}
            DamageCantBePrevented(_) | SourcesDamageCantBePrevented { .. } => {
                self.flags.include(PaymentMask::DAMAGE_REPLACEMENTS)
            }
            // Protection prevents damage (CR 702.16e).
            GrantStatic(ability) if matches!(**ability, StaticAbility::Protection(_)) => {
                self.flags.include(PaymentMask::DAMAGE_REPLACEMENTS);
            }
            Replacement(effect) => self.add_replacement(effect),
            Restriction(kind) => {
                use crate::state::card::Restriction::*;

                self.flags.include_if(
                    PaymentMask::WRITES_NON_PT,
                    restricts_payment(kind) || matches!(kind, CantActivateNonmanaAbilities),
                );
            }
            Copy(_) | HasAbilitiesOfSource => {
                self.flags.note_non_pt_write(true);
            }
            GrantStatic(ability) => {
                self.flags.note_non_pt_write(
                    Self::for_static(ability)
                        .is_some_and(|inner| inner.flags.has(PaymentMask::DYNAMIC_WRITES_NON_PT)),
                );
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
            | AllCreatureTypes => self.flags.include(PaymentMask::WRITES_NON_PT),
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
            | BlockRequirement(_)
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
            | LookAtOpponentFaceDownCreatures
            | ControlledWhileSearchingLibrary
            | SearchedCardsExiled
            | SpendAnyManaToCast(_)
            | SpendAnyColorToCast(_)
            | SpendAnyColorToActivate(_)
            | CantLoseAndOpponentsCantWin
            | PayLifeToAddMana
            | SetEnchant(_)
            | Hexproof => {}
        }
    }

    /// The shortcut callers also rule out mana abilities that read board
    /// characteristics. Ordinary P/T and keyword effects leave their taps fixed.
    pub(super) fn allows_independent_taps(self) -> bool {
        !self.flags.has(
            PaymentMask::WRITES_NON_PT
                | PaymentMask::MANA_MULTIPLIERS
                | PaymentMask::DAMAGE_REPLACEMENTS
                | PaymentMask::LIFE_REPLACEMENTS
                | PaymentMask::COUNTER_OR_ZONE_REPLACEMENTS,
        ) && !self.reads.facts.has(FactMask::LIFE)
            && self.reads.history == HistoryMask::default()
    }

    pub(in crate::flow) fn add_replacement(&mut self, replacement: &ReplacementEffect) {
        match replacement {
            ReplacementEffect::ActiveIf { active_if, effect } => {
                let mut reads = StateReads::default();
                reads.condition(active_if);
                self.add_reads(reads);
                self.add_replacement(effect);
            }
            ReplacementEffect::Skip { .. } => self.flags.include(PaymentMask::SKIP_REPLACEMENTS),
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
                self.flags.include(PaymentMask::DAMAGE_REPLACEMENTS);
                let mut reads = StateReads::default();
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
                self.add_reads(reads);
            }
            ReplacementEffect::MultiplyTappedMana { predicate, .. } => {
                self.flags.include(PaymentMask::MANA_MULTIPLIERS);
                self.add_trigger(predicate);
            }
            ReplacementEffect::ModifyLifeGain { .. } | ReplacementEffect::ModifyLifeLoss { .. } => {
                self.flags.include(PaymentMask::LIFE_REPLACEMENTS)
            }
            ReplacementEffect::ExileInstead
            | ReplacementEffect::ExileOnResolve { .. }
            | ReplacementEffect::ExileIfWouldDie { .. }
            | ReplacementEffect::EnterZoneInstead { .. }
            | ReplacementEffect::GraveyardInstead { .. }
            | ReplacementEffect::ModifyCounters { .. } => self
                .flags
                .include(PaymentMask::COUNTER_OR_ZONE_REPLACEMENTS),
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
            | ReplacementEffect::ExploreInstead { .. }
            | ReplacementEffect::EntersPrepared
            | ReplacementEffect::EntersTapped { .. }
            | ReplacementEffect::EntersAttacking { .. }
            | ReplacementEffect::EntersUntapped { .. }
            | ReplacementEffect::EntersTappedUnless(_)
            | ReplacementEffect::Riot { .. }
            | ReplacementEffect::EntersWithCounters { .. }
            | ReplacementEffect::UnspentManaBecomesRed
            | ReplacementEffect::AsTransforms(_)
            | ReplacementEffect::TurnedFaceUpWithCounters { .. }
            | ReplacementEffect::MultiplyTokens { .. }
            | ReplacementEffect::AddTokens { .. }
            | ReplacementEffect::ReplaceTokenCreation { .. }
            | ReplacementEffect::EntersAsCopy { .. } => {}
        }
    }

    pub(in crate::flow) fn add_effect(&mut self, modification: &Modification) {
        if matches!(
            modification,
            Modification::Replacement(_) | Modification::DamageLifeFloor
        ) {
            self.add_static_modification(modification);
        }
    }

    pub(in crate::flow) fn merge(&mut self, other: Self) {
        self.flags.include(other.flags);
        self.reads.merge_state(other.reads);
        self.keyword_reads.merge_state(other.keyword_reads);
    }
}

impl BoardArithmeticProfile {
    pub(super) fn stateful_tap(self) -> bool {
        self.reads.facts.has(FactMask::TAPPED | FactMask::MANA)
    }

    pub(super) fn sensitive_tap(self) -> bool {
        self.flags
            .has(PaymentMask::STATEFUL_TRIGGERS | PaymentMask::DYNAMIC_WRITES_NON_PT)
    }

    pub(super) fn inert_for_unused_mana(self) -> bool {
        !self.flags.has(
            PaymentMask::DYNAMIC_WRITES_NON_PT
                | PaymentMask::UNTRACKED_ABILITIES
                | PaymentMask::STATEFUL_TRIGGERS
                | PaymentMask::COUNTER_OR_ZONE_REPLACEMENTS,
        ) && !self.reads.facts.has(FactMask::MANA | FactMask::GRAVEYARD)
    }

    /// The profile covers every layered mana ability before output and cost finalization.
    pub(super) fn mana_ability_reads_board(&self, raw: &ActivatedAbilityDefinition) -> bool {
        let reads = self.flags.has(PaymentMask::STATEFUL_ABILITIES) && ability_reads_board(raw);
        debug_assert_eq!(reads, ability_reads_board(raw));
        reads
    }

    pub(super) fn independent_counter_taps(self) -> bool {
        !self.stateful_tap()
            && !self.sensitive_tap()
            && !self
                .flags
                .has(PaymentMask::STATEFUL_ABILITIES | PaymentMask::DYNAMIC_ACTIVATIONS)
            && !self.counter_change_matters()
    }

    fn counter_change_matters(self) -> bool {
        self.reads.facts.has(FactMask::COUNTERS)
            || self.flags.has(PaymentMask::COUNTER_OR_ZONE_REPLACEMENTS)
    }

    pub(super) fn activation_mutates(self, facts: ActivationFacts, help: Help) -> bool {
        let reads = self.reads;
        facts.chooses_graveyard()
            || facts.announces_x
            || facts.chosen_exile
            || facts.exhaust_closes_reuse
            || facts.funded_tap_cost
            || facts.counters
            || facts.counter_tap && self.counter_change_matters()
            || facts.discards_hand
            || facts.unverified_suffix
            || facts.life
                && (reads.facts.has(FactMask::LIFE)
                    || reads.history.reads(HistoryMask::LIFE_CHANGE)
                    || self.flags.has(
                        PaymentMask::STATEFUL_TRIGGERS
                            | PaymentMask::DAMAGE_REPLACEMENTS
                            | PaymentMask::LIFE_REPLACEMENTS,
                    ))
            || facts.sacrifices
                && (facts.rule_source
                    || self.flags.has(PaymentMask::UNTRACKED_ABILITIES)
                    || facts.read_source
                    || reads.facts.has(FactMask::GRAVEYARD)
                    || self.sensitive_tap()
                    || self.flags.has(PaymentMask::COUNTER_OR_ZONE_REPLACEMENTS)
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
    pub(super) collect_evidence: bool,
    pub(super) forage: bool,
    pub(super) chosen_exile: bool,
    pub(super) rule_source: bool,
    /// Another mana ability's output or activation condition may read the departing source.
    pub(super) read_source: bool,
    pub(super) discards_hand: bool,
    pub(super) unverified_suffix: bool,
    pub(super) reads: bool,
}

impl ActivationFacts {
    pub(super) fn chooses_graveyard(self) -> bool {
        self.collect_evidence || self.forage
    }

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
            collect_evidence: self.collect_evidence || other.collect_evidence,
            forage: self.forage || other.forage,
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
    ability.has_dynamic_mana_output() || availability_reads_board(ability)
}

pub(in crate::flow) fn activation_cost_is_dynamic(ability: &ActivatedAbilityDefinition) -> bool {
    ability.restrictions.power_up
        || ability
            .cost_modifications
            .iter()
            .any(|modifier| modifier.target.is_none())
}

fn availability_reads_board(ability: &ActivatedAbilityDefinition) -> bool {
    ability.restrictions.condition.is_some() || cost_reads_board(ability)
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
    output_departure_reads(ability, output)
}

fn output_departure_reads<'a>(
    ability: &'a ActivatedAbilityDefinition,
    output: &'a Effect,
) -> Option<SmallVec<[DepartureRead<'a>; 2]>> {
    if cost_reads_board(ability) {
        return None;
    }

    let mut reads = SmallVec::new();
    match output {
        Effect::AddManaPerColor {
            predicate,
            of: None,
        } => reads.push(DepartureRead {
            predicate,
            colors_only: true,
        }),
        Effect::AddManaPerColor { of: Some(of), .. } | Effect::AddManaOfType { of } => match of {
            ManaTypeSource::ColorsAmong(predicate) => reads.push(DepartureRead {
                predicate,
                colors_only: true,
            }),
            ManaTypeSource::CouldProduce(predicate) => reads.push(DepartureRead {
                predicate,
                colors_only: false,
            }),
            // Linked notes and exiled cards do not read other permanents.
            ManaTypeSource::LastNoted | ManaTypeSource::ColorsOfExiledWithSource => {}
        },
        // Fixed combinations do not read other permanents.
        Effect::AddManaCombination {
            amount: EffectValue::Fixed(_),
            ..
        } => {}
        // Food Chain reads only the mana value of its own paid cost.
        Effect::AddOneColorManaValue { amount, .. } if value_reads_only_paid_mana_value(amount) => {
        }
        _ if !is_static_mana_output(output) => return None,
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
            == CardPredicate::default().with(|fields| fields.entered_this_turn = true))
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
    predicate.only_type_line_and_colors()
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
        board.arithmetic.flags.has(PaymentMask::STATEFUL_ABILITIES)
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
fn dynamic_activation_prices_are_separate_from_conditional_mana_availability() {
    let mut ability = ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Tapped)],
        effects: vec![Effect::add_mana(Mana::parse("G"))].into(),
        ..Default::default()
    };
    ability.restrictions.condition = Some(Box::new(Condition::SourceMatches(
        CardPredicate::creature(),
    )));
    let mut profile = PaymentProfileBuilder::default();
    profile.add_activation(&ability);
    assert!(profile.flags.has(PaymentMask::STATEFUL_ABILITIES));
    assert!(!profile.has_dynamic_activations());

    ability.effects = vec![Effect::AddManaPerColor {
        predicate: Box::new(CardPredicate::creature()),
        of: None,
    }]
    .into();
    profile.add_activation(&ability);
    assert!(profile.has_dynamic_activations());

    let mut nonmana = ActivatedAbilityDefinition::default();
    nonmana.restrictions.power_up = true;
    let mut profile = PaymentProfileBuilder::default();
    profile.add_activation(&nonmana);
    assert!(profile.has_dynamic_activations());
    assert!(!profile.flags.has(PaymentMask::STATEFUL_ABILITIES));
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
        let mut profile = PaymentProfileBuilder::default();
        for ability in &card.printed.activated_abilities {
            profile.add_activation(ability);
        }
        assert!(profile.flags.has(PaymentMask::STATEFUL_ABILITIES), "{name}");
        assert_eq!(
            profile.flags.has(PaymentMask::UNTRACKED_ABILITIES),
            untracked,
            "{name}"
        );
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

#[cfg(test)]
#[test]
fn damage_life_floor_couples_mana_activations_for_printed_and_resolved_effects() {
    let mut printed = PaymentProfileBuilder::default();
    let mut resolved = PaymentProfileBuilder::default();
    let floor = Modification::DamageLifeFloor;
    printed.add_static_modification(&floor);
    resolved.add_effect(&floor);
    for builder in [printed, resolved] {
        assert!(!builder.allows_independent_taps());
        let profile = builder.finish(StateReads::default(), StateReads::default());
        assert!(profile.activation_mutates(
            ActivationFacts {
                life: true,
                ..Default::default()
            },
            Help::default(),
        ));
    }
}

#[cfg(test)]
#[test]
fn life_cost_activation_ignores_speed_only_reads() {
    let facts = ActivationFacts {
        life: true,
        ..Default::default()
    };
    let with = |reads| {
        let profile = PaymentProfileBuilder::default().finish(reads, StateReads::default());
        profile.activation_mutates(facts, Help::default())
    };
    let mut speed = StateReads::default();
    speed.facts.include(FactMask::SPEED);
    let mut life = StateReads::default();
    life.facts.include(FactMask::LIFE);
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
                source: CardPredicate::default().with(|fields| fields.tapped = true),
                ability: Some(ability),
                other: true,
                non_mana: false,
                any_zone: false,
            },
            2,
        ))
    };
    let exhaust = PaymentProfileBuilder::payment_reads(&reducing(ActivatedKind::Exhaust))
        .expect("exhaust reductions are tracked");
    let equip = PaymentProfileBuilder::payment_reads(&reducing(ActivatedKind::Equip))
        .expect("equip reductions are tracked");
    assert_ne!(exhaust, equip, "exhaust reads its source predicate");
}

#[cfg(test)]
#[test]
fn catalog_payment_rules_track_graveyard_costs_of_mana_abilities() {
    let pack = crate::cards::content_pack::default_content_pack();
    for name in [
        "Rubble Rouser",
        "Molt Tender",
        "Thornvault Forager",
        "Cryptex",
    ] {
        let card = pack.definition(pack.definition_id(name).unwrap()).unwrap();
        assert!(
            card.activated_abilities
                .iter()
                .filter_map(mana_ability_reads)
                .any(|reads| reads.facts.has(FactMask::GRAVEYARD)),
            "{name}"
        );
    }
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
        if reads.is_some_and(|reads| !reads.facts.has(FactMask::GRAVEYARD)) {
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
                let reads = PaymentProfileBuilder::payment_reads(ability);
                check(&printing.name, ability, reads, &mut missed);
            }
            for ability in &printing.activated_abilities {
                check(
                    &printing.name,
                    ability,
                    mana_ability_reads(ability),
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
        scope: StaticScope::you_control(CardPredicate::card_type(
            crate::state::card::CardType::Land,
        )),
        condition: None,
        characteristic_defining: false,
        in_zone: None,
        modifications: vec![Modification::AddSubtypes(vec!["Plains".into()])],
    });
    let unconditional = PaymentProfileBuilder::for_static(&unconditional_land_types).unwrap();
    assert!(unconditional.flags.has(PaymentMask::WRITES_NON_PT));
    assert!(!unconditional
        .finish(Default::default(), Default::default())
        .sensitive_tap());

    let conditional_land_types = StaticAbility::Continuous(StaticContinuous {
        scope: StaticScope::you_control(CardPredicate::card_type(
            crate::state::card::CardType::Land,
        )),
        condition: Some(Condition::ControlsDistinctNamesAtLeast {
            count: 3,
            predicate: CardPredicate::card_type(crate::state::card::CardType::Land),
            split_names: false,
        }),
        characteristic_defining: false,
        in_zone: None,
        modifications: vec![Modification::AddSubtypes(vec!["Plains".into()])],
    });
    let conditional = PaymentProfileBuilder::for_static(&conditional_land_types).unwrap();
    assert!(conditional.flags.has(PaymentMask::WRITES_NON_PT));
    assert!(conditional
        .finish(Default::default(), Default::default())
        .sensitive_tap());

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
    let zirda_profile = PaymentProfileBuilder::for_static(&zirda).unwrap();
    assert!(!zirda_profile.flags.has(PaymentMask::WRITES_NON_PT));
    assert!(!zirda_profile.flags.has(PaymentMask::DYNAMIC_WRITES_NON_PT));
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
                    || mana_ability_reads(ability).is_some(),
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
        let mut printed = PaymentProfileBuilder::default();
        printed.add_static(&StaticAbility::restriction(StaticScope::This, kind));
        let mut applied = PaymentProfileBuilder::default();
        applied.add_static_modification(&Modification::<i32>::Restriction(kind));
        assert_eq!(printed.allows_independent_taps(), independent, "{kind:?}");
        assert_eq!(applied.allows_independent_taps(), independent, "{kind:?}");
    }
}

#[cfg(test)]
#[test]
fn suppressed_keyword_reader_keeps_only_zone_and_keyword_dependencies() {
    use crate::state::card::{StaticKeywordGrant, StaticScope};
    let mut seed = PaymentProfileBuilder::default();
    seed.add_static(&StaticAbility::KeywordGrant(StaticKeywordGrant {
        scope: StaticScope::This,
        keywords: Keywords::of(&[Keyword::Flying]),
        condition: Some(Condition::AllOf(vec![
            Condition::AnyGraveyardAtLeast { count: 3 },
            Condition::SourceMatches(CardPredicate::default().with(|fields| {
                fields.keyword = Some(Keyword::Reach);
                fields.tapped = true;
            })),
        ])),
    }));
    let mut board = PaymentProfileBuilder::default();
    let mut keyword_reads = StateReads::default();
    keyword_reads.condition(&Condition::HasMaxSpeed);
    assert!(!board
        .finish(StateReads::default(), keyword_reads)
        .reads
        .any());
    board.keep_suppressed(seed);
    let profile = board.finish(StateReads::default(), keyword_reads);
    assert_eq!(profile.reads.facts, FactMask::SPEED | FactMask::GRAVEYARD);
}
