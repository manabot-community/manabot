//! Facts read by a layer instruction or a payment rule. Characteristic
//! reads order instructions within a layer. State reads invalidate the
//! result across revisions. A granted ability contributes only the latter.

use crate::{
    flow::{
        history_reads::HistoryMask,
        mana::{last_counter_sacrifice, PaymentProfileBuilder},
    },
    state::{
        ability::{
            Condition, Effect, EffectValue, Except, ManaTypeSource, ObjectProperty, ObjectSelector,
            PaymentCost, PlayerQuantity,
        },
        card::{ActivatedAbilityDefinition, InheritedAbilitySource, StaticScope},
        cost_modification::{CostModification, CostTarget},
        effect::Modification,
        predicate::{CardPredicate, PredicateDomain as D},
        zone::ZoneType,
    },
};

pub(crate) const NAME: u16 = 1;
pub(crate) const CARD_TYPES: u16 = 2;
pub(crate) const SUBTYPES: u16 = 4;
pub(crate) const SUPERTYPES: u16 = 8;
pub(crate) const COLORS: u16 = 16;
pub(crate) const KEYWORDS: u16 = 32;
pub(crate) const POWER: u16 = 64;
pub(crate) const ABILITIES: u16 = 128;
pub(crate) const CONTROL: u16 = 256;
const OBJECT_KIND: u16 = 512;

/// Low ten bits are CR 613.8 reads. The next ten identify fields of
/// graveyard/exile cards a Delve payment can move. The high ten track
/// revisions, including zone membership independent of those fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FactMask(u32);

impl std::ops::BitOr for FactMask {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl FactMask {
    const FIELDS: u32 = (1 << 10) - 1;
    const DELVE: u32 = Self::FIELDS << 10;
    const REVISIONS: u32 = Self::FIELDS << 20;

    pub(crate) const MANA: Self = Self(1 << 20);
    /// Hand and library sizes.
    pub(crate) const HAND: Self = Self(1 << 21);
    pub(crate) const TAPPED: Self = Self(1 << 22);
    pub(crate) const LIFE: Self = Self(1 << 23);
    pub(crate) const COMBAT: Self = Self(1 << 24);
    /// Speed and venture progress share a revision.
    pub(crate) const SPEED: Self = Self(1 << 25);
    pub(crate) const COUNTERS: Self = Self(1 << 26);
    pub(crate) const STEP: Self = Self(1 << 27);
    pub(crate) const STACK: Self = Self(1 << 28);
    pub(crate) const GRAVEYARD: Self = Self(1 << 29);

    fn zone_revision(zone: ZoneType) -> Self {
        match zone {
            ZoneType::Hand | ZoneType::Library => Self::HAND,
            ZoneType::Graveyard | ZoneType::Exile => Self::GRAVEYARD,
            ZoneType::Battlefield | ZoneType::Stack | ZoneType::Command => Self::default(),
        }
    }

    /// Revisions advanced when minting an appearance. Battlefield and stack
    /// changes are tracked separately by the board and stack writers.
    pub(crate) fn zone_move(from: Option<ZoneType>, to: ZoneType) -> Self {
        from.map(Self::zone_revision).unwrap_or_default() | Self::zone_revision(to)
    }

    pub(crate) fn has(self, mask: Self) -> bool {
        self.0 & mask.0 != 0
    }

    pub(crate) fn include(&mut self, mask: Self) {
        self.0 |= mask.0;
    }

    pub(crate) fn include_if(&mut self, mask: Self, enabled: bool) {
        if enabled {
            self.include(mask);
        }
    }

    pub(crate) fn from_fields(fields: u16) -> Self {
        Self(u32::from(fields))
    }

    pub(crate) fn fields(self) -> u16 {
        (self.0 & Self::FIELDS) as u16
    }

    fn include_fields(&mut self, fields: u16) {
        self.0 |= u32::from(fields);
    }

    fn delve(&mut self, fields: u16) {
        self.0 |= u32::from(fields) << 10;
    }

    pub(crate) fn graveyard(self) -> Self {
        Self(self.0 & (Self::GRAVEYARD.0 | Self::DELVE))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct StateReads {
    pub(crate) facts: FactMask,
    pub(crate) history: HistoryMask,
}

impl StateReads {
    /// A grant's future predicates do not order the granting instruction.
    pub(crate) fn merge_state(&mut self, other: Self) {
        self.facts.0 |= other.facts.0 & !FactMask::FIELDS;
        self.history.include(other.history);
    }

    pub(crate) fn any(self) -> bool {
        self.facts.0 & FactMask::REVISIONS != 0 || !self.history.is_empty()
    }

    pub(crate) fn overlaps(self, changes: Self) -> bool {
        self.facts.0 & changes.facts.0 & FactMask::REVISIONS != 0
            || self.history.reads(changes.history)
    }

    /// The selected card's P/T can depend on any state slice through
    /// a characteristic-defining ability. Keep its selector fields exact.
    pub(crate) fn include_card_pt(&mut self) {
        if self.facts.0 & (u32::from(POWER) << 10) != 0
            || (self.facts.has(FactMask::HAND) && self.facts.fields() & POWER != 0)
        {
            self.facts.0 |= FactMask::REVISIONS;
            self.history = HistoryMask::ALL;
        }
    }

    /// Whether a keyword or ability another static grants can change the result.
    pub(crate) fn reads_keywords(&self) -> bool {
        self.facts.fields() & (KEYWORDS | ABILITIES) != 0
    }

    pub(crate) fn predicate(&mut self, p: &CardPredicate) {
        self.selector_predicate(p, false);
    }

    fn selector_predicate(&mut self, p: &CardPredicate, changes_on_delve: bool) {
        let mut fields = 0;
        for (read, field) in [
            (D::NAME, NAME),
            (D::TYPES, CARD_TYPES),
            // Attachments contribute Equipment and Aura subtypes.
            (
                D::SUBTYPES | D::EQUIPPED | D::ENCHANTED | D::MODIFIED,
                SUBTYPES,
            ),
            (D::SUPERTYPES, SUPERTYPES),
            (D::COLORS, COLORS),
            (D::KEYWORDS, KEYWORDS),
            (D::PT | D::BASE_POWER, POWER),
            (D::ABILITIES, ABILITIES),
            (D::CONTROL, CONTROL),
        ] {
            if p.reads(read) {
                fields |= field;
            }
        }
        self.facts.include_fields(fields);
        self.facts.include_if(FactMask::TAPPED, p.reads(D::TAPPED));
        self.facts.include_if(FactMask::COMBAT, p.reads(D::COMBAT));
        self.facts
            .include_if(FactMask::COUNTERS, p.reads(D::COUNTERS));
        super::deps::predicate_history(&mut self.history, p);
        self.facts
            .include_if(FactMask::GRAVEYARD, p.reads(D::EXILED));
        if changes_on_delve {
            self.facts
                .include_if(FactMask::GRAVEYARD, p.reads(D::MANA_COST | D::ADVENTURE));
            self.facts.delve(fields);
            if p.reads(D::TOKEN) {
                self.facts.delve(OBJECT_KIND);
            }
        }
    }

    pub(crate) fn inherited_abilities(
        &mut self,
        source: InheritedAbilitySource,
        predicate: &CardPredicate,
    ) {
        if let InheritedAbilitySource::Battlefield { different_name, .. } = source {
            // Donors' layered abilities, controllers and (CR 201.2a) names.
            let name = if different_name { NAME } else { 0 };
            self.facts.include_fields(ABILITIES | CONTROL | name);
            self.selector_predicate(predicate, false);
            return;
        }
        self.facts.include(FactMask::GRAVEYARD);
        self.selector_predicate(predicate, true);
    }

    fn zone(&mut self, zone: ZoneType) -> bool {
        let revision = FactMask::zone_revision(zone);
        self.facts.include(revision);
        self.facts
            .include_if(FactMask::STACK, zone == ZoneType::Stack);
        revision.has(FactMask::GRAVEYARD)
    }

    /// Returns whether the result can contain a card moved by Delve.
    fn selector(&mut self, of: &ObjectSelector) -> bool {
        match of {
            ObjectSelector::Matching {
                of,
                predicate,
                in_zone,
                owned_by: _,
                controlled_by: _,
            } => {
                let changes_on_delve =
                    self.selector(of) | in_zone.is_some_and(|zone| self.zone(zone));
                self.selector_predicate(predicate, changes_on_delve);
                changes_on_delve
            }
            ObjectSelector::Zone(zone) | ObjectSelector::ZoneOf { zone, .. } => self.zone(*zone),
            ObjectSelector::ExiledWithSource => {
                self.zone(ZoneType::Exile);
                false
            }
            ObjectSelector::AttachedTo(of) => {
                self.selector(of);
                false
            }
            ObjectSelector::LibraryTop(amount)
            | ObjectSelector::LibraryBottom(amount)
            | ObjectSelector::LibraryTopOf { count: amount, .. } => {
                self.zone(ZoneType::Library);
                self.value(amount);
                false
            }
            ObjectSelector::Each(each) => {
                let crate::state::ability::EachSelector {
                    clause,
                    controller,
                    except,
                    exact_mana_value,
                    max_mana_value,
                    max_toughness,
                    min_power,
                    same_name_as_target: _,
                    could_produce,
                } = &**each;
                let mut changes_on_delve = false;
                for branch in clause.branches_in(ZoneType::Battlefield) {
                    if controller.is_some() || !branch.whose.controlled_by.is_any() {
                        self.facts.include_fields(CONTROL);
                    }
                    self.predicate(&branch.predicate);
                }
                for branch in clause.branches_in(ZoneType::Stack) {
                    self.zone(ZoneType::Stack);
                    self.selector_predicate(&branch.predicate, false);
                }
                if controller.is_none() {
                    for zone in [ZoneType::Graveyard, ZoneType::Exile] {
                        for branch in clause.branches_in(zone) {
                            changes_on_delve |= self.zone(zone);
                            self.selector_predicate(&branch.predicate, true);
                        }
                    }
                }
                if let Some(Except::Matching { whose, predicate }) = except {
                    if !whose.controlled_by.is_any() {
                        self.facts.include_fields(CONTROL);
                    }
                    self.predicate(predicate);
                }
                if could_produce.is_some() {
                    self.facts.include_fields(ABILITIES | SUBTYPES | CARD_TYPES);
                }
                if max_toughness.is_some() || min_power.is_some() {
                    self.facts.include_fields(POWER);
                }
                for bound in [exact_mana_value, max_mana_value, max_toughness, min_power]
                    .into_iter()
                    .flatten()
                {
                    self.value(bound);
                }
                changes_on_delve
            }
            _ => false,
        }
    }

    /// Choices and values a mana ability needs before it can produce mana.
    /// The source scan handles fixed fees and the source's own tap/counters.
    fn payment_cost(&mut self, cost: &PaymentCost) {
        use PaymentCost::*;
        match cost {
            All(parts) | AnyOf(parts) => {
                for part in parts {
                    self.payment_cost(part);
                }
            }
            ExileFromGraveyard { predicate, .. }
            | ExileFromGraveyardX { predicate }
            | ExileFromGraveyardSymbols { predicate, .. }
            | ExileFromGraveyardCardTypes { predicate, .. } => {
                self.zone(ZoneType::Graveyard);
                self.selector_predicate(predicate, true);
            }
            Craft {
                predicate, slots, ..
            } => {
                self.zone(ZoneType::Graveyard);
                self.selector_predicate(predicate, true);
                for slot in slots {
                    self.selector_predicate(slot, true);
                }
            }
            Forage | CollectEvidence(_) | CollectEvidenceX | CollectEvidenceLinked(_) => {
                self.zone(ZoneType::Graveyard);
            }
            CollectEvidenceValue(amount) => {
                self.zone(ZoneType::Graveyard);
                self.value(amount);
            }
            Discard | DiscardX | DiscardAtRandom | DiscardHand => {
                self.zone(ZoneType::Hand);
            }
            DiscardMatching(predicate) | ExileFromHand(predicate) => {
                self.zone(ZoneType::Hand);
                self.predicate(predicate);
            }
            Reveal(predicate) | Behold { predicate, .. } | BeholdChosenType { predicate, .. } => {
                self.zone(ZoneType::Hand);
                self.predicate(predicate);
            }
            Choose(clause) => {
                for branch in clause.branches() {
                    for zone in branch.zones.iter() {
                        let changes_on_delve = self.zone(zone);
                        self.selector_predicate(&branch.predicate, changes_on_delve);
                    }
                }
            }
            Object { what, .. }
            | Exile { what, .. }
            | ObjectManaCost { of: what, .. }
            | RemoveCounters { from: what, .. }
            | RemoveCountersX { from: what, .. } => {
                self.selector(what);
            }
            RemoveCountersValue { from, count, .. } => {
                self.selector(from);
                self.value(count);
            }
            LifeValue(amount) | GenericMana(amount) | BlightX { max: amount } => self.value(amount),
            Sacrifice(cost)
            | SacrificeX(cost)
            | SacrificeManaValueX(cost)
            | SacrificePowerX(cost)
            | ReturnToHand(cost) => self.predicate(&cost.predicate),
            Tap(cost, _) | TapX(cost) => self.predicate(&cost.predicate),
            Unattach(predicate) => self.predicate(predicate),
            ExileTotalManaValue { predicate, .. } | ExileTotalManaValueX { predicate, .. } => {
                self.predicate(predicate);
            }
            TapPower { .. } | SacrificePower { .. } => self.facts.include_fields(POWER),
            Mana(_)
            | Waterbend { .. }
            | Life(_)
            | OpponentGainsLife(_)
            | GetCounters { .. }
            | AddCounters { .. }
            | Blight(_)
            | RevealChosen
            | Loyalty(_) => {}
        }
    }

    pub(crate) fn cost_modification(&mut self, modifier: &CostModification) {
        if let Some(condition) = &modifier.condition {
            self.condition(condition);
        }
        if let Some(CostTarget::Matching {
            whose,
            predicate,
            per,
            ..
        }) = &modifier.target
        {
            if !whose.controlled_by.is_any() {
                self.facts.include_fields(CONTROL);
            }
            self.predicate(predicate);
            if let Some(property) = per {
                self.property(*property, false);
            }
        }
        if let Some(amount) = modifier.amount() {
            self.value(amount);
        }
    }

    pub(crate) fn value(&mut self, value: &EffectValue) {
        self.history.include(super::deps::value_history(value));
        match value {
            EffectValue::Arithmetic { left, right, .. } => {
                self.value(left);
                self.value(right);
            }
            EffectValue::Property { of, property, .. } => {
                let changes_on_delve = self.selector(of);
                self.property(*property, changes_on_delve);
            }
            EffectValue::Objects { of, in_zone } => {
                self.selector(of);
                if let Some(zone) = in_zone {
                    self.zone(*zone);
                }
            }
            EffectValue::SharedCardTypesWithExiledWithSource => {
                self.zone(ZoneType::Exile);
            }
            EffectValue::GraveyardsAtLeast { .. } => {
                self.zone(ZoneType::Graveyard);
            }
            EffectValue::DistinctPermanentNames(predicate)
            | EffectValue::MostPermanentsSharingName(predicate) => {
                self.distinct_names(predicate);
            }
            EffectValue::PermanentsEnteredThisTurn { predicate, .. }
            | EffectValue::AttackedThisTurn(predicate)
            | EffectValue::AttackedThisTurnBy { predicate, .. }
            | EffectValue::SpellsCastThisTurn { predicate, .. }
            | EffectValue::CreaturesDiedThisTurn { predicate, .. } => self.predicate(predicate),
            EffectValue::Devotion { .. } => self.facts.include_fields(CONTROL),
            EffectValue::Player { quantity, .. } => match quantity {
                PlayerQuantity::CardsInHand | PlayerQuantity::CardsInLibrary => {
                    self.facts.include(FactMask::HAND)
                }
                PlayerQuantity::LifeTotal => self.facts.include(FactMask::LIFE),
                PlayerQuantity::CardsInGraveyard => self.facts.include(FactMask::GRAVEYARD),
                PlayerQuantity::TotalCounters | PlayerQuantity::Counters(_) => {
                    self.facts.include(FactMask::COUNTERS)
                }
                PlayerQuantity::Speed | PlayerQuantity::RingTemptations => {
                    self.facts.include(FactMask::SPEED)
                }
                PlayerQuantity::PartySize => {
                    self.facts.include_fields(CONTROL | CARD_TYPES | SUBTYPES);
                }
                PlayerQuantity::TurnsTaken | PlayerQuantity::ExtraTurnsBegun => {
                    self.history.include(HistoryMask::TURN)
                }
                PlayerQuantity::StartingLife | PlayerQuantity::Count => {}
            },
            _ => {}
        }
    }

    fn property(&mut self, property: ObjectProperty, changes_on_delve: bool) {
        let fields = match property {
            ObjectProperty::Power | ObjectProperty::Toughness | ObjectProperty::BasePower => POWER,
            ObjectProperty::Colors | ObjectProperty::ColorCombination => COLORS,
            ObjectProperty::BasicLandTypes | ObjectProperty::Subtypes(_) => SUBTYPES,
            ObjectProperty::CardTypes | ObjectProperty::PermanentTypes => CARD_TYPES,
            ObjectProperty::Keywords(_) => KEYWORDS | ABILITIES,
            ObjectProperty::Counters(_)
            | ObjectProperty::TotalCounters
            | ObjectProperty::CounterKinds
            | ObjectProperty::ManaValue
            | ObjectProperty::ManaSpent
            | ObjectProperty::AnnouncedX
            | ObjectProperty::UnlockedDoors
            | ObjectProperty::ManaSymbols(_)
            | ObjectProperty::ColorsSpent => 0,
            ObjectProperty::DamageDealtThisTurn => {
                self.history.include(HistoryMask::DAMAGE_RECEIVED_AMOUNT);
                0
            }
            ObjectProperty::CrewersThisTurn => {
                self.history.include(HistoryMask::CREWED);
                0
            }
        };
        self.facts.include_if(
            FactMask::COUNTERS,
            matches!(
                property,
                ObjectProperty::Counters(_)
                    | ObjectProperty::TotalCounters
                    | ObjectProperty::CounterKinds
            ),
        );
        self.facts.include_fields(fields);
        if changes_on_delve {
            self.facts.delve(fields | OBJECT_KIND);
        }
    }

    fn distinct_names(&mut self, predicate: &CardPredicate) {
        self.predicate(predicate);
        self.facts.include_fields(NAME | CONTROL);
    }

    /// Facts a history-reading condition watches; one the scan cannot name
    /// watches every fact.
    fn condition_history(&mut self, condition: &Condition) {
        let facts = crate::compiler::history(condition);
        self.history.include(if facts.is_empty() {
            HistoryMask::ALL
        } else {
            facts
        });
    }

    pub(crate) fn condition(&mut self, condition: &Condition) {
        match condition {
            Condition::Compare { left, right, .. } => {
                if condition.is_default_attacked_this_turn() || condition.is_land_entered_this_turn() {
                    self.condition_history(condition);
                    return;
                }
                self.value(left);
                self.value(right);
            }
            Condition::IsPrime(value) => self.value(value),
            Condition::ControlsDistinctNamesAtLeast { predicate, .. } => {
                self.distinct_names(predicate);
            }
            Condition::SourceMatches(predicate) => self.predicate(predicate),
            Condition::AttachedTo {
                attachment,
                host,
                predicate,
            } => {
                self.selector(attachment);
                self.predicate(predicate);
                if !host.controlled_by.is_any() {
                    self.facts.include_fields(CONTROL);
                }
            }
            Condition::AllOf(conditions) | Condition::AnyOf(conditions) => {
                for condition in conditions {
                    self.condition(condition);
                }
            }
            Condition::Not(condition) => self.condition(condition),
            Condition::SourceTapped => self.facts.include(FactMask::TAPPED),
            Condition::SourceOnBattlefield | Condition::RememberedAttackersAtYou(_) => {}
            Condition::YourTurn => self.history.include(HistoryMask::TURN),
            Condition::SourceAttacking
            | Condition::SourceAttackingAlone
            | Condition::SourceAttackedThisCombat => self.facts.include(FactMask::COMBAT),
            Condition::AttackingYou(predicate) => {
                self.facts.include(FactMask::COMBAT);
                self.predicate(predicate);
            }
            Condition::AttackedThisCombat { predicate, .. } => {
                self.facts.include(FactMask::COMBAT);
                self.history.include(HistoryMask::ATTACKS);
                self.predicate(predicate);
            }
            Condition::CastThisTurn {
                spell: predicate, ..
            }
            | Condition::CastAnotherThisTurn(predicate) => {
                self.condition_history(condition);
                self.predicate(predicate);
            }
            Condition::FirstOfTurn(crate::state::ability::TurnOccurrence::Upkeep) => {
                self.facts.include(FactMask::STEP)
            }
            Condition::FirstSpellOfGame | Condition::CastAnotherNamedThisGame { .. } => {
                self.condition_history(condition)
            }
            Condition::BentAllFourThisTurn
            | Condition::PermanentLeftThisTurn { .. }
            | Condition::WarpedThisTurn { .. }
            | Condition::DealtCombatDamageBy { .. }
            | Condition::PerformedThisTurn { .. }
            | Condition::FirstOfTurn(_)
            | Condition::SourceDealtCombatDamage
            | Condition::SourceDealtDamage
            | Condition::SourceDamagedCreatureThisTurn => self.condition_history(condition),
            Condition::PutCounterOnSourceThisTurn { .. } => {
                self.facts.include(FactMask::COUNTERS);
                self.condition_history(condition);
            }
            Condition::UnspentManaAtLeast { .. } => self.facts.include(FactMask::MANA),
            Condition::HasMaxSpeed | Condition::CompletedDungeon | Condition::Monarch { .. } => {
                self.facts.include(FactMask::SPEED)
            }
            Condition::AnyGraveyardAtLeast { .. } => self.facts.include(FactMask::GRAVEYARD),
            Condition::ObjectsShareColor { of }
            | Condition::ObjectsShareName { of }
            | Condition::ObjectsShareCardType { of, .. } => {
                let field = match condition {
                    Condition::ObjectsShareColor { .. } => COLORS,
                    Condition::ObjectsShareName { .. } => NAME,
                    _ => CARD_TYPES,
                };
                if self.selector(of) {
                    self.facts.delve(field);
                }
                self.facts.include_fields(field);
            }
            Condition::DuringCombat
            | Condition::BeforeCombatDamage
            | Condition::DuringMainPhase
            | Condition::DuringEndStep
            | Condition::DuringUntapStep => {
                self.facts.include(FactMask::STEP)
            }
            // Global and resolution-context conditions: no layer
            // board reads them, so none is a `StateReads` flag.
            Condition::DayNight { .. }
            | Condition::OwnsMeldPair { .. }
            | Condition::Always { .. }
            | Condition::HasEnduringStory { .. }
            | Condition::HasCitysBlessing
            | Condition::AsCast(_)
            | Condition::Kicked { .. }
            | Condition::OffspringPaid
            | Condition::GiftPromised
            | Condition::AdditionalCostPaid(_)
            | Condition::PaidToward { .. }
            | Condition::CastWithKeyword { .. }
            | Condition::CastFrom { .. }
            | Condition::TargetMatches { .. }
            | Condition::AllTargetsLegal { .. }
            | Condition::MovedMatching { .. }
            | Condition::SourceSuspended
            | Condition::SourceUnprepared { .. }
            | Condition::SourceHarnessed { .. }
            | Condition::SourceSaddled { .. }
            | Condition::SourceClassLevel { .. }
            | Condition::SourceClassLevelAtLeast { .. }
            // Fixed on entry; adds no dynamic dependency.
            | Condition::SourceChosenAnchorWord { .. }
            | Condition::TriggeringHadCounters { .. }
            | Condition::TriggeringMatches { .. }
            | Condition::CardsThisWayMatch { .. }
            | Condition::TriggeringSpellMatches { .. }
            | Condition::SpellManaFrom(_)
            | Condition::TriggeringSpellManaFrom { .. }
            | Condition::TargetCardExiled { .. }
            | Condition::Moved { .. }
            | Condition::WonFlip { .. }
            | Condition::Suspected
            | Condition::CountersPut { .. } => {}
        }
    }

    pub(crate) fn scope(&mut self, scope: &StaticScope, condition: Option<&Condition>) {
        if let Some(condition) = condition {
            self.condition(condition);
        }
        match scope {
            StaticScope::Matching { predicate, .. } | StaticScope::AttachedToThis(predicate) => {
                self.predicate(predicate)
            }
            StaticScope::AttackingYou(p) | StaticScope::AttackingOpponent(p) => {
                self.facts.include(FactMask::COMBAT);
                self.predicate(p);
            }
            StaticScope::AttackingEnchantedPlayer => self.facts.include(FactMask::COMBAT),
            StaticScope::SpellsYouControl(p) => self.predicate(p),
            StaticScope::YourCreaturesAndCreatureCards => {
                self.predicate(&CardPredicate::creature())
            }
            StaticScope::This | StaticScope::Attached | StaticScope::AllObjects => {}
        }
    }

    pub(crate) fn modification(&mut self, modification: &Modification<EffectValue>) {
        match modification {
            Modification::Control => self.facts.include_fields(CONTROL),
            Modification::SetBasePt { power, toughness } => {
                for value in power.iter().chain(toughness.iter()) {
                    self.value(value);
                }
            }
            Modification::ModifyPt { power, toughness } => {
                self.value(power);
                self.value(toughness);
            }
            // CR 613.8a: whether the subtypes apply depends on the card types.
            Modification::AddSubtypes(_) => self.facts.include_fields(CARD_TYPES),
            Modification::GrantActivated(ability) => {
                self.merge_state(mana_ability_reads(ability).unwrap_or_default())
            }
            Modification::GrantStatic(ability) => {
                self.merge_state(PaymentProfileBuilder::payment_reads(ability).unwrap_or_default())
            }
            _ => {}
        }
    }
}

/// Reads by a mana ability are evaluated at its actual payment step, outside
/// the layer plans that build its source's characteristics.
pub(crate) fn mana_ability_reads(ability: &ActivatedAbilityDefinition) -> Option<StateReads> {
    let (output, suffix) = ability.mana_parts()?;
    Some(mana_parts_reads(ability, output, suffix))
}

pub(crate) fn mana_parts_reads(
    ability: &ActivatedAbilityDefinition,
    output: &Effect,
    suffix: &[Effect],
) -> StateReads {
    fn effect_reads(reads: &mut StateReads, effect: &Effect) {
        match effect {
            Effect::If {
                condition,
                then,
                otherwise,
            } => {
                reads.condition(condition);
                for effect in then.iter().chain(otherwise) {
                    effect_reads(reads, effect);
                }
            }
            Effect::AddMana { amount, .. }
            | Effect::AddOneColorManaValue { amount, .. }
            | Effect::AddManaCombination { amount, .. }
            | Effect::GainLife { amount, .. }
            | Effect::DrainLife { amount }
            | Effect::LoseLife { amount, .. }
            | Effect::PutCounters { amount, .. } => {
                reads.value(amount);
            }
            Effect::DealDamage {
                amount, what, by, ..
            } => {
                reads.value(amount);
                reads.selector(what);
                if let Some(source) = by {
                    reads.selector(source);
                }
            }
            Effect::May { effects } => {
                for effect in effects {
                    effect_reads(reads, effect);
                }
            }
            Effect::ChooseOne { options } => {
                for effect in options.iter().flatten() {
                    effect_reads(reads, effect);
                }
            }
            Effect::AddManaPerColor {
                of: None,
                predicate,
            } => {
                reads.facts.include_fields(COLORS);
                reads.predicate(predicate);
            }
            Effect::AddManaPerColor { of: Some(of), .. } | Effect::AddManaOfType { of } => {
                match of {
                    ManaTypeSource::ColorsAmong(predicate) => {
                        reads.facts.include_fields(COLORS);
                        reads.predicate(predicate);
                    }
                    // The link rides the graveyard-and-exile revision.
                    ManaTypeSource::ColorsOfExiledWithSource => {
                        reads.zone(ZoneType::Exile);
                    }
                    // The source's own noted types ride its characteristics revision.
                    ManaTypeSource::LastNoted => {}
                    // The other permanents' own mana abilities report the state
                    // their outputs branch on or count.
                    ManaTypeSource::CouldProduce(_) | ManaTypeSource::PaidCouldProduce => {
                        reads
                            .facts
                            .include_fields(ABILITIES | SUBTYPES | CARD_TYPES);
                        if let ManaTypeSource::CouldProduce(predicate) = of {
                            reads.predicate(predicate);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let mut reads = StateReads::default();
    if let Some(condition) = &ability.restrictions.condition {
        reads.condition(condition);
    }
    for cost in &ability.costs {
        reads.payment_cost(cost);
    }
    for modifier in &ability.cost_modifications {
        reads.cost_modification(modifier);
    }
    // The source scan accounts for its own last-counter departure.
    // Only independent reads should couple different counter taps.
    effect_reads(&mut reads, output);
    if last_counter_sacrifice(suffix).is_none() {
        for effect in suffix {
            effect_reads(&mut reads, effect);
        }
    }
    reads
}

#[test]
fn granting_an_ability_tracks_its_state_without_ordering_on_its_predicate() {
    use crate::state::{ability::PaymentCost, card::Keyword, mana::Mana, payment::How};
    let mut ability = ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Sacrificed)],
        effects: vec![Effect::add_mana(Mana::parse("R"))].into(),
        ..Default::default()
    };
    ability.restrictions.condition = Some(Box::new(Condition::SourceMatches(
        CardPredicate::default().with(|fields| {
            fields.keyword = Some(Keyword::Flying);
            fields.tapped = true;
            fields.attacked_this_turn = true;
        }),
    )));
    assert!(mana_ability_reads(&ability).unwrap().reads_keywords());
    let mut grant = StateReads::default();
    grant.modification(&Modification::AddSubtypes(vec!["Forest".into()]));
    grant.modification(&Modification::GrantActivated(Box::new(ability)));
    assert_eq!(grant.facts.fields(), CARD_TYPES);
    assert!(grant.facts.has(FactMask::TAPPED));
    assert_eq!(grant.history, HistoryMask::ATTACKS);
}
