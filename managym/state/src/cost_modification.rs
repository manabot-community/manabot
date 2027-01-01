//! Modifiers applied when announcing a spell or an activated ability.

use std::sync::Arc;

use crate::{
    ability::{
        Actor, Condition, EffectValue, ObjectProperty, ObjectSelector, PlayerQuantity,
        PlayerSelector, Whose,
    },
    card::StaticAbility,
    mana::ManaCost,
    predicate::CardPredicate,
    zone::ZoneType,
};

#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub struct CostModification {
    pub subject: CostSubject,
    /// The source zone named by an activation modifier (CR 602.2b, 601.2f).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activation_zone: Option<ZoneType>,
    #[author(default = Actor::You)]
    #[serde(skip_serializing_if = "Actor::is_you")]
    pub who: Actor,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<CostTarget>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<Condition>,
    pub change: CostChange,
}

impl CostModification {
    fn new(subject: CostSubject, change: CostChange) -> Self {
        Self {
            subject,
            activation_zone: None,
            who: Actor::You,
            target: None,
            condition: None,
            change,
        }
    }

    pub fn increase(subject: CostSubject, amount: impl Into<ManaAmount>) -> Self {
        Self::new(subject, CostChange::Increase(amount.into()))
    }

    pub fn reduce(subject: CostSubject, amount: impl Into<ManaAmount>) -> Self {
        Self::reduce_with_floor(subject, amount, 0)
    }

    /// The floor limits what this reduction can remove from the cost.
    pub fn reduce_with_floor(
        subject: CostSubject,
        amount: impl Into<ManaAmount>,
        minimum_mana: u8,
    ) -> Self {
        Self::new(
            subject,
            CostChange::Reduce {
                amount: amount.into(),
                minimum_mana,
            },
        )
    }

    pub fn alternative(subject: CostSubject, cost: ManaCost) -> Self {
        Self::new(subject, CostChange::Alternative(cost))
    }

    pub fn loyalty(subject: CostSubject, adjustment: i32) -> Self {
        Self::new(subject, CostChange::Loyalty(adjustment))
    }

    pub fn who(mut self, who: Actor) -> Self {
        self.who = who;
        self
    }

    pub fn when(mut self, condition: Condition) -> Self {
        self.condition = Some(condition);
        self
    }

    pub fn if_targets(mut self, target: CostTarget) -> Self {
        self.target = Some(target);
        self
    }

    /// The variable part of the price. Its condition and target filter
    /// still apply to each matching spell at price lock.
    pub fn amount(&self) -> Option<&EffectValue> {
        let amount = match &self.change {
            CostChange::Increase(amount) | CostChange::Reduce { amount, .. } => amount,
            CostChange::IncreaseLife(value) => return Some(value),
            CostChange::Alternative(_) | CostChange::Loyalty(_) => return None,
        };
        match amount {
            ManaAmount::Generic(value) | ManaAmount::Repeated { count: value, .. } => Some(value),
            ManaAmount::Mana(_) => None,
        }
    }

    pub(crate) fn lock_amount(
        self: &Arc<Self>,
        mut read: impl FnMut(&EffectValue) -> i32,
    ) -> Arc<Self> {
        let Some(value) = self.amount() else {
            return Arc::clone(self);
        };
        if matches!(value, EffectValue::Fixed(_)) {
            return Arc::clone(self);
        }
        let mut locked = (**self).clone();
        match &mut locked.change {
            CostChange::Increase(amount) | CostChange::Reduce { amount, .. } => match amount {
                ManaAmount::Generic(value) | ManaAmount::Repeated { count: value, .. } => {
                    *value = EffectValue::Fixed(read(value).max(0));
                }
                ManaAmount::Mana(_) => {}
            },
            CostChange::IncreaseLife(value) => {
                *value = EffectValue::Fixed(read(value).max(0));
            }
            CostChange::Alternative(_) | CostChange::Loyalty(_) => {}
        }
        Arc::new(locked)
    }

    /// Whether moving a card out of `from` and onto the stack (CR 601.2a)
    /// can change this modifier's condition or amount. Only fixed amounts,
    /// counts of permanents or of cards in other zones, unfiltered color
    /// counts among permanents, player quantities other than the moved-from
    /// zone's size (speed, life, turns) and max speed are known not to change;
    /// anything else (such as power/toughness, which CDAs like Maro can tie to
    /// hand size) may.
    pub fn reads_cast_move(&self, from: ZoneType) -> bool {
        self.amount()
            .is_some_and(|value| value_reads_zones(value, [from, ZoneType::Stack]))
            || self
                .condition
                .as_ref()
                .is_some_and(|condition| condition_reads_zones(condition, [from, ZoneType::Stack]))
    }
}

fn value_reads_zones(value: &EffectValue, zones: [ZoneType; 2]) -> bool {
    match value {
        EffectValue::Fixed(_) => false,
        EffectValue::PermanentsEnteredThisTurn { .. }
        | EffectValue::AttackedThisTurn(_)
        | EffectValue::AttackedThisTurnBy { .. }
        | EffectValue::DamageSourcesThisTurn { .. }
        | EffectValue::SpellsCastThisTurn { .. }
        | EffectValue::CreaturesDiedThisTurn { .. } => false,
        EffectValue::DistinctPermanentNames(predicate)
        | EffectValue::MostPermanentsSharingName(predicate) => {
            predicate.source_relation().is_some() || zones.contains(&ZoneType::Battlefield)
        }
        EffectValue::Objects { of, in_zone: None } => match of.as_ref() {
            ObjectSelector::Each(each)
                if each.except.is_none()
                    && each.max_mana_value.is_none()
                    && each.exact_mana_value.is_none() =>
            {
                zones.into_iter().any(|zone| each.clause.accepts_zone(zone))
            }
            _ => true,
        },
        EffectValue::Property {
            of,
            property: ObjectProperty::Colors,
            ..
        } => match of.as_ref() {
            ObjectSelector::Each(each)
                if each.except.is_none()
                    && each.max_mana_value.is_none()
                    && each.exact_mana_value.is_none()
                    && each.clause.predicate.is_default()
                    && each.clause.any_of.is_empty() =>
            {
                zones.into_iter().any(|zone| each.clause.accepts_zone(zone))
            }
            _ => true,
        },
        EffectValue::Arithmetic { left, right, .. } => {
            value_reads_zones(left, zones) || value_reads_zones(right, zones)
        }
        EffectValue::Player {
            who: PlayerSelector::You | PlayerSelector::EachOpponent | PlayerSelector::EachPlayer,
            quantity,
            ..
        } => match quantity {
            PlayerQuantity::CardsInHand => zones.contains(&ZoneType::Hand),
            PlayerQuantity::CardsInLibrary => zones.contains(&ZoneType::Library),
            PlayerQuantity::CardsInGraveyard => zones.contains(&ZoneType::Graveyard),
            PlayerQuantity::LifeTotal
            | PlayerQuantity::StartingLife
            | PlayerQuantity::TurnsTaken
            | PlayerQuantity::ExtraTurnsBegun
            | PlayerQuantity::TotalCounters
            | PlayerQuantity::Counters(_)
            | PlayerQuantity::RingTemptations
            | PlayerQuantity::Speed
            | PlayerQuantity::Count => false,
            PlayerQuantity::PartySize => zones.contains(&ZoneType::Battlefield),
        },
        _ => true,
    }
}

fn condition_reads_zones(condition: &Condition, zones: [ZoneType; 2]) -> bool {
    match condition {
        Condition::Compare { left, right, .. } => {
            value_reads_zones(left, zones) || value_reads_zones(right, zones)
        }
        Condition::AllOf(items) | Condition::AnyOf(items) => items
            .iter()
            .any(|condition| condition_reads_zones(condition, zones)),
        Condition::Not(condition) => condition_reads_zones(condition, zones),
        // Recorded spell types are stable. The pending cast joins history
        // only after its cost has been paid (CR 601.2i).
        Condition::CastThisTurn { spell, .. } => !spell.only_card_types(),
        Condition::HasMaxSpeed => false,
        _ => true,
    }
}

impl From<CostModification> for StaticAbility {
    fn from(modifier: CostModification) -> Self {
        Self::CostModification(Arc::new(modifier))
    }
}

#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
#[author(tag = "subject")]
pub enum CostSubject {
    /// The spell or activated ability with this text.
    This,
    Spells {
        predicate: CardPredicate,
        origin: CastOrigin,
    },
    Activated {
        source: CardPredicate,
        ability: Option<ActivatedKind>,
        /// "Other": not abilities of the permanent granting this modifier.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        other: bool,
        /// Exclude mana abilities (CR 605.1a).
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        #[author(default = false)]
        non_mana: bool,
        /// Include abilities of sources outside the battlefield (CR 113.6, 602.2b).
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        #[author(default = false)]
        any_zone: bool,
    },
    /// "This Equipment's equip abilities": activations of this permanent's
    /// own abilities, only those of `ability` when given.
    ThisActivated { ability: Option<ActivatedKind> },
    /// Plotting a card from hand, a special action (CR 116.2k, 702.170a).
    Plot,
    /// Unlocking a locked door of a Room, a special action (CR 709.5e, 116.2m).
    Unlock,
    /// Turning this face-down permanent up for its disguise cost (CR 702.168e, 116.2b).
    ThisDisguise,
}

/// A keyword activated ability that cost effects name.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum ActivatedKind {
    /// Equip (CR 702.6a).
    Equip,
    /// Power-up (CR 702.193a).
    PowerUp,
    /// Exhaust (CR 702.177a), mana abilities included.
    Exhaust,
    /// Boast (CR 702.142a).
    Boast,
}

impl CostSubject {
    pub fn spells(predicate: CardPredicate) -> Self {
        Self::Spells {
            predicate,
            origin: CastOrigin::Any,
        }
    }

    pub fn activated(source: CardPredicate) -> Self {
        Self::Activated {
            source,
            ability: None,
            other: false,
            non_mana: false,
            any_zone: false,
        }
    }

    pub fn equip() -> Self {
        Self::Activated {
            source: CardPredicate::default(),
            ability: Some(ActivatedKind::Equip),
            other: false,
            non_mana: false,
            any_zone: false,
        }
    }

    /// "Power-up abilities of other creatures you control."
    pub fn other_power_up(source: CardPredicate) -> Self {
        Self::Activated {
            source,
            ability: Some(ActivatedKind::PowerUp),
            other: true,
            non_mana: false,
            any_zone: false,
        }
    }
}

#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum CastOrigin {
    Any,
    OutsideHand,
    Graveyard,
    /// A spell cast from either zone (CR 601.2a, 601.2f).
    GraveyardOrExile,
    /// A spell cast from exile (CR 601.2a, 601.2f).
    Exile,
}

impl CastOrigin {
    pub fn is_any(&self) -> bool {
        *self == Self::Any
    }

    pub fn matches(self, zone: Option<ZoneType>) -> bool {
        match self {
            Self::Any => true,
            Self::OutsideHand => zone != Some(ZoneType::Hand),
            Self::Graveyard => zone == Some(ZoneType::Graveyard),
            Self::GraveyardOrExile => matches!(zone, Some(ZoneType::Graveyard | ZoneType::Exile)),
            Self::Exile => zone == Some(ZoneType::Exile),
        }
    }
}

// Cost modifications live in shared statics or ability lists. Keep the
// predicate inline so constructing a targeted modifier needs no extra box.
#[allow(clippy::large_enum_variant)]
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum CostTarget {
    /// The permanent granting this modifier.
    This,
    /// The change repeats for each target of the spell beyond the first
    /// (CR 601.2f; Strive, CR 702.104a).
    BeyondFirst,
    Matching {
        predicate: CardPredicate,
        /// Controller and owner restrictions relative to the player who pays
        /// (the caster or activator) or, for a battlefield modifier, to its
        /// controller.
        #[serde(skip_serializing_if = "Whose::is_any")]
        whose: Whose,
        /// Earn the change once per unit of this property of the target
        /// ("for each color of the creature it targets"), not once (CR 601.2f).
        #[serde(skip_serializing_if = "Option::is_none")]
        per: Option<ObjectProperty>,
    },
}

#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum ManaAmount {
    Generic(EffectValue),
    Mana(ManaCost),
    /// `mana` once for each of `count` (CR 118.7b, 601.2f): Eluge's "{U} less
    /// for each land you control with a flood counter on it".
    Repeated {
        mana: ManaCost,
        count: EffectValue,
    },
}

impl From<i32> for ManaAmount {
    fn from(amount: i32) -> Self {
        Self::Generic(amount.into())
    }
}

impl From<EffectValue> for ManaAmount {
    fn from(amount: EffectValue) -> Self {
        Self::Generic(amount)
    }
}

impl From<ManaCost> for ManaAmount {
    fn from(amount: ManaCost) -> Self {
        Self::Mana(amount)
    }
}

#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum CostChange {
    Increase(ManaAmount),
    Reduce {
        amount: ManaAmount,
        #[serde(skip_serializing_if = "crate::is_zero")]
        minimum_mana: u8,
    },
    Alternative(ManaCost),
    Loyalty(i32),
    /// An additional cost of paying this much life (CR 118.8, 601.2f).
    IncreaseLife(EffectValue),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ability::Aggregate;

    #[test]
    fn reads_cast_move_checks_power_and_toughness_but_not_vivid_colors() {
        let greatest_power = CostModification::reduce(
            CostSubject::This,
            ObjectSelector::each_you_control(CardPredicate::creature())
                .property(ObjectProperty::Power, Aggregate::Max)
                .non_negative(),
        );
        let greatest_toughness = CostModification::reduce(
            CostSubject::This,
            ObjectSelector::each_you_control(CardPredicate::creature())
                .property(ObjectProperty::Toughness, Aggregate::Max),
        );
        let vivid = CostModification::reduce(
            CostSubject::This,
            ObjectSelector::each_you_control(CardPredicate::default())
                .property(ObjectProperty::Colors, Aggregate::Distinct),
        );
        let filtered_colors = CostModification::reduce(
            CostSubject::This,
            ObjectSelector::each_you_control(
                CardPredicate::creature().with(|fields| fields.min_power = Some(4)),
            )
            .property(ObjectProperty::Colors, Aggregate::Distinct),
        );

        assert!(greatest_power.reads_cast_move(ZoneType::Hand));
        assert!(greatest_toughness.reads_cast_move(ZoneType::Hand));
        assert!(!vivid.reads_cast_move(ZoneType::Hand));
        assert!(filtered_colors.reads_cast_move(ZoneType::Hand));
    }

    #[test]
    fn spell_cost_locks_repeated_mana_but_one_shot_prices_at_announcement() {
        use crate::effect::Modification;
        let modifier = Arc::new(CostModification::reduce_with_floor(
            CostSubject::This,
            ManaAmount::Repeated {
                mana: ManaCost::default(),
                count: EffectValue::X,
            },
            1,
        ));
        let resolve = |value: &EffectValue| {
            assert_eq!(value, &EffectValue::X);
            3
        };
        let locked = Modification::SpellCost(modifier.clone()).resolve(resolve);
        let Modification::SpellCost(fixed) = locked else {
            panic!()
        };
        assert_eq!(fixed.amount(), Some(&EffectValue::Fixed(3)));
        assert_eq!(modifier.amount(), Some(&EffectValue::X));
        let live = Modification::NextSpellCost(modifier.clone()).resolve(|_| panic!());
        assert_eq!(live, Modification::NextSpellCost(modifier));
    }

    #[test]
    fn reads_cast_move_distinguishes_recorded_types_from_live_zone_counts() {
        let first = |spell| {
            Condition::Not(Box::new(Condition::CastThisTurn {
                who: Actor::You,
                spell,
                from_hand: false,
            }))
        };
        let discount = CostModification::reduce(CostSubject::This, 1);
        let history = first(CardPredicate::instant_or_sorcery());
        let fixed = discount.clone().when(history.clone());
        assert!(!fixed.reads_cast_move(ZoneType::Hand));
        assert!(!fixed.reads_cast_move(ZoneType::Graveyard));
        assert!(discount
            .when(first(CardPredicate::colorless()))
            .reads_cast_move(ZoneType::Hand));

        let variable = CostModification::reduce(
            CostSubject::This,
            EffectValue::Player {
                who: PlayerSelector::You,
                quantity: PlayerQuantity::CardsInHand,
                aggregate: Default::default(),
            },
        )
        .when(history);
        assert!(variable.reads_cast_move(ZoneType::Hand));
        assert!(!variable.reads_cast_move(ZoneType::Graveyard));
    }

    #[test]
    fn reads_cast_move_reads_only_the_moved_from_zone_size_and_not_speed() {
        let player = |quantity| {
            CostModification::reduce(
                CostSubject::This,
                EffectValue::Player {
                    who: PlayerSelector::You,
                    quantity,
                    aggregate: Default::default(),
                },
            )
        };
        for quantity in [
            PlayerQuantity::Speed,
            PlayerQuantity::LifeTotal,
            PlayerQuantity::StartingLife,
            PlayerQuantity::TurnsTaken,
            PlayerQuantity::ExtraTurnsBegun,
        ] {
            assert!(
                !player(quantity).reads_cast_move(ZoneType::Hand),
                "{quantity:?}"
            );
        }
        assert!(player(PlayerQuantity::CardsInHand).reads_cast_move(ZoneType::Hand));
        assert!(!player(PlayerQuantity::CardsInHand).reads_cast_move(ZoneType::Graveyard));
        assert!(player(PlayerQuantity::CardsInLibrary).reads_cast_move(ZoneType::Library));
        assert!(!player(PlayerQuantity::CardsInLibrary).reads_cast_move(ZoneType::Hand));

        let max_speed = CostModification::reduce(CostSubject::This, 1).when(Condition::HasMaxSpeed);
        assert!(!max_speed.reads_cast_move(ZoneType::Hand));
    }
}
