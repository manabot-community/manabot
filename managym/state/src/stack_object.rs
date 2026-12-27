use super::card::{AbilityGrant, CardDefId};
use super::game_object::{
    AbilitySource, Exact, ObjectId, PermanentLki, PlayerId, PublicId, Target,
};
use crate::binding::ObjectBinding;
use crate::bound_program::{ClauseId, ClauseLayout};
use crate::card::{AdditionalCost, GiftKind, PrintedCharacteristics, SpellProfile};
use crate::payment::PaymentReceipt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, crate::walk::Walk)]
pub struct CostGrant {
    #[serde(serialize_with = "crate::game_object::exact")]
    pub source: ObjectId,
    pub key: crate::ability::GrantKey,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, crate::walk::Walk)]
pub enum AnnouncedPrintedCost {
    Kicker,
    Optional,
    Bargain,
    CollectEvidence,
    Gift(GiftKind),
    FlashSurcharge,
    Replicate,
    Entwine,
    Offspring,
    Buyback,
    AnyNumber,
    Squad,
    Casualty,
}

/// Printed cost identity independent of the choices made at announcement.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
pub enum AdditionalCostKind {
    Kicker,
    Optional,
    Bargain,
    Gift,
    FlashSurcharge,
    Replicate,
    Entwine,
    Offspring,
    Buyback,
    AnyNumber,
    Squad,
    Casualty,
    CollectEvidence,
}

impl AnnouncedPrintedCost {
    pub fn kind(self) -> AdditionalCostKind {
        match self {
            Self::Kicker => AdditionalCostKind::Kicker,
            Self::Optional => AdditionalCostKind::Optional,
            Self::Bargain => AdditionalCostKind::Bargain,
            Self::CollectEvidence => AdditionalCostKind::CollectEvidence,
            Self::Gift(_) => AdditionalCostKind::Gift,
            Self::FlashSurcharge => AdditionalCostKind::FlashSurcharge,
            Self::Replicate => AdditionalCostKind::Replicate,
            Self::Entwine => AdditionalCostKind::Entwine,
            Self::Offspring => AdditionalCostKind::Offspring,
            Self::Buyback => AdditionalCostKind::Buyback,
            Self::AnyNumber => AdditionalCostKind::AnyNumber,
            Self::Squad => AdditionalCostKind::Squad,
            Self::Casualty => AdditionalCostKind::Casualty,
        }
    }
}

fn is_one(n: &u8) -> bool {
    *n == 1
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, crate::walk::Walk)]
pub enum AnnouncedCost {
    Printed {
        slot: usize,
        kind: AnnouncedPrintedCost,
        #[serde(skip_serializing_if = "is_one")]
        count: u8,
    },
    Casualty(CostGrant),
    Conspire(CostGrant),
    Splice {
        card: CardDefId,
        #[serde(serialize_with = "crate::game_object::exact")]
        revealed: Option<ObjectId>,
    },
}

/// Choices made during announcement, in order. Ordinary spells allocate nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, crate::walk::Walk)]
pub struct AnnouncedCosts(Option<std::sync::Arc<Vec<AnnouncedCost>>>);

impl AnnouncedCosts {
    pub const NONE: Self = Self(None);

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    pub fn entries(&self) -> &[AnnouncedCost] {
        self.0.as_deref().map_or(&[], Vec::as_slice)
    }

    /// Keep ordinary casts byte-identical in canonical state.
    pub fn serialize_choices<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(1))?;
        self.write_choices(&mut map)?;
        map.end()
    }

    fn write_choices<M: serde::ser::SerializeMap>(&self, map: &mut M) -> Result<(), M::Error> {
        if self.is_empty() {
            map.serialize_entry("kicked", &false)
        } else {
            map.serialize_entry("announced_costs", self)
        }
    }

    pub fn printed(&self) -> impl Iterator<Item = (usize, AnnouncedPrintedCost, u8)> + '_ {
        self.entries().iter().filter_map(|entry| match *entry {
            AnnouncedCost::Printed { slot, kind, count } => Some((slot, kind, count)),
            _ => None,
        })
    }

    pub fn printed_payments<'a>(
        &'a self,
        spell: &'a PrintedCharacteristics,
    ) -> impl Iterator<Item = &'a crate::ability::PaymentCost> {
        self.printed().flat_map(|(slot, _, count)| {
            spell
                .additional_costs
                .get(slot)
                .and_then(AdditionalCost::payment)
                .into_iter()
                .flat_map(move |cost| std::iter::repeat_n(cost, usize::from(count)))
        })
    }

    pub fn has_announced_x(&self, spell: &PrintedCharacteristics) -> bool {
        spell.mana_cost.as_ref().is_some_and(|cost| cost.x > 0)
            || spell.replicate().is_some()
            || spell
                .payment_costs()
                .any(crate::ability::PaymentCost::announces_x)
            || self
                .printed_payments(spell)
                .any(crate::ability::PaymentCost::announces_x)
    }

    pub fn record_additional(&mut self, slot: usize, cost: &AdditionalCost, count: u8) {
        use AnnouncedPrintedCost as Kind;
        let kind = match cost {
            AdditionalCost::Pay(_) => return,
            AdditionalCost::Kicker(_) | AdditionalCost::Multikicker(_) => Kind::Kicker,
            AdditionalCost::Entwine(_) => Kind::Entwine,
            AdditionalCost::Optional(_) => Kind::Optional,
            AdditionalCost::Bargain => Kind::Bargain,
            AdditionalCost::CollectEvidence(_) => Kind::CollectEvidence,
            AdditionalCost::Gift(gift) => Kind::Gift(*gift),
            AdditionalCost::FlashSurcharge(_) => Kind::FlashSurcharge,
            AdditionalCost::AnyNumber(_) => Kind::AnyNumber,
            AdditionalCost::Replicate(_) => Kind::Replicate,
            AdditionalCost::Offspring(_) => Kind::Offspring,
            AdditionalCost::Buyback(_) => Kind::Buyback,
            AdditionalCost::Squad(_) => Kind::Squad,
            AdditionalCost::Casualty { .. } => Kind::Casualty,
        };
        self.record(AnnouncedCost::Printed { slot, kind, count });
    }

    pub fn from_legacy_kicked(face: Option<&PrintedCharacteristics>) -> Self {
        let mut costs = Self::NONE;
        if let Some((slot, cost)) = face.and_then(PrintedCharacteristics::kicked_cost_slot) {
            costs.record_additional(slot, cost, 1);
        } else {
            costs.record(AnnouncedCost::Printed {
                slot: 0,
                kind: AnnouncedPrintedCost::Kicker,
                count: 1,
            });
        }
        costs
    }

    pub fn has_printed_slot(&self, slot: usize) -> bool {
        self.printed().any(|(i, _, _)| i == slot)
    }

    pub fn paid_count(&self, kind: AdditionalCostKind) -> u8 {
        self.printed()
            .filter(|(_, k, _)| k.kind() == kind)
            .fold(0u8, |sum, (_, _, n)| sum.saturating_add(n))
    }

    pub fn kicker_count(&self) -> u8 {
        self.paid_count(AdditionalCostKind::Kicker)
    }

    pub fn was_kicked(&self) -> bool {
        self.kicker_count() > 0
    }

    pub fn was_entwined(&self) -> bool {
        self.paid_count(AdditionalCostKind::Entwine) > 0
    }

    pub fn was_optional_paid(&self) -> bool {
        self.paid_count(AdditionalCostKind::Optional) > 0
    }

    /// CR 701.59c: evidence was collected as the spell was cast.
    pub fn was_evidence_collected(&self) -> bool {
        self.paid_count(AdditionalCostKind::CollectEvidence) > 0
    }

    /// In a two-player game the caster promises the gift to their only opponent.
    /// Copies retain that choice even if their controller differs (CR 707.10).
    pub fn gift_recipient(&self, caster: PlayerId) -> Option<PlayerId> {
        self.gift_promised().map(|_| PlayerId(1 - caster.0))
    }

    pub fn gift_promised(&self) -> Option<GiftKind> {
        self.printed().find_map(|(_, kind, _)| match kind {
            AnnouncedPrintedCost::Gift(gift) => Some(gift),
            _ => None,
        })
    }

    pub fn has_flash_surcharge(&self) -> bool {
        self.paid_count(AdditionalCostKind::FlashSurcharge) > 0
    }

    pub fn was_buyback_paid(&self) -> bool {
        self.paid_count(AdditionalCostKind::Buyback) > 0
    }

    /// The announced printed casualty slots (CR 702.153a), one per paid cost.
    pub fn paid_printed_casualty(&self) -> impl Iterator<Item = usize> + '_ {
        self.printed()
            .filter_map(|(slot, kind, _)| (kind == AnnouncedPrintedCost::Casualty).then_some(slot))
    }

    pub fn replicate_count(&self) -> u8 {
        self.paid_count(AdditionalCostKind::Replicate)
    }
    /// Legacy catalog conditions and observation fields use one bit.
    pub fn has_optional_additional_cost(&self) -> bool {
        use AnnouncedPrintedCost::*;
        self.printed()
            .any(|(_, kind, _)| matches!(kind, Kicker | Entwine | Optional | Bargain | Gift(_)))
    }

    pub fn record(&mut self, cost: AnnouncedCost) {
        if let AnnouncedCost::Printed { slot, count, .. } = cost {
            if let Some(index) = self
                .entries()
                .iter()
                .position(|e| matches!(e, AnnouncedCost::Printed { slot: i, .. } if *i == slot))
            {
                let entries = std::sync::Arc::make_mut(self.0.get_or_insert_with(Default::default));
                if count == 0 {
                    entries.remove(index);
                    if entries.is_empty() {
                        self.0 = None;
                    }
                } else {
                    entries[index] = cost;
                }
                return;
            }
            if count == 0 {
                return;
            }
        } else if self.entries().contains(&cost) {
            return;
        }
        std::sync::Arc::make_mut(self.0.get_or_insert_with(Default::default)).push(cost);
    }

    pub fn casualty_grants(&self) -> impl Iterator<Item = CostGrant> + '_ {
        self.entries().iter().filter_map(|cost| match cost {
            AnnouncedCost::Casualty(grant) => Some(*grant),
            _ => None,
        })
    }

    pub fn conspire_grants(&self) -> impl Iterator<Item = CostGrant> + '_ {
        self.entries().iter().filter_map(|cost| match cost {
            AnnouncedCost::Conspire(grant) => Some(*grant),
            _ => None,
        })
    }

    pub fn grants(&self) -> impl Iterator<Item = CostGrant> + '_ {
        self.entries().iter().filter_map(|cost| match cost {
            AnnouncedCost::Printed { .. } | AnnouncedCost::Splice { .. } => None,
            AnnouncedCost::Casualty(grant) | AnnouncedCost::Conspire(grant) => Some(*grant),
        })
    }

    pub fn spliced(&self) -> impl DoubleEndedIterator<Item = (CardDefId, Option<ObjectId>)> + '_ {
        self.entries().iter().filter_map(|entry| match *entry {
            AnnouncedCost::Splice { card, revealed } => Some((card, revealed)),
            _ => None,
        })
    }

    /// Copies keep appended text in order, including duplicate definitions,
    /// but neither trigger grants nor keep the original hand cards revealed.
    pub fn for_copy(&self) -> Self {
        if self.entries().iter().all(|e| {
            matches!(
                e,
                AnnouncedCost::Printed { .. } | AnnouncedCost::Splice { revealed: None, .. }
            )
        }) {
            return self.clone();
        }
        let entries: Vec<_> = self
            .entries()
            .iter()
            .filter_map(|&entry| match entry {
                AnnouncedCost::Printed { .. } => Some(entry),
                AnnouncedCost::Splice { card, .. } => Some(AnnouncedCost::Splice {
                    card,
                    revealed: None,
                }),
                AnnouncedCost::Casualty(_) | AnnouncedCost::Conspire(_) => None,
            })
            .collect();
        Self((!entries.is_empty()).then(|| entries.into()))
    }
}

/// The target, clause and division answers of one announcement (CR 601.2c-d),
/// held the same way while it is being announced and once it is on the stack.
#[derive(Clone, Debug, Default, PartialEq, Eq, crate::walk::Walk)]
pub struct TargetAnswers {
    pub chosen: Vec<Target>,
    /// One segment-local identity per chosen slot, even for activations.
    pub clauses: Vec<ClauseId>,
    pub divisions: Vec<i32>,
    pub layout: ClauseLayout,
}

impl TargetAnswers {
    /// Preserve the list indices used by v61 and public observations.
    pub fn indices(&self) -> smallvec::SmallVec<[usize; 4]> {
        self.clauses
            .iter()
            .filter_map(|&id| self.layout.flat(id))
            .collect()
    }

    pub fn activation_indices(&self) -> smallvec::SmallVec<[usize; 4]> {
        let mut indices = self.indices();
        if indices.iter().all(|&i| i == 0) {
            indices.clear();
        }
        indices
    }

    fn write_stacked<M: serde::ser::SerializeMap>(&self, map: &mut M) -> Result<(), M::Error> {
        map.serialize_entry("targets", &self.chosen)?;
        map.serialize_entry("target_req_indices", self.indices().as_slice())?;
        if !self.divisions.is_empty() {
            map.serialize_entry("target_divisions", &self.divisions)?;
        }
        Ok(())
    }

    /// An activated ability omits its clause indices when they are empty.
    pub fn serialize_activated<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("targets", &self.chosen)?;
        let indices = self.activation_indices();
        if !indices.is_empty() {
            map.serialize_entry("target_req_indices", indices.as_slice())?;
        }
        if !self.divisions.is_empty() {
            map.serialize_entry("target_divisions", &self.divisions)?;
        }
        map.end()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, crate::walk::Walk)]
pub struct SpellOnStack {
    /// CR 603.7a: this cast used the spell's own conditional flash permission.
    pub flash_cleanup_sacrifice: bool,
    pub leave_stack: crate::permission::LeaveStack,
    /// The casting zone (CR 601.2a, 707.12). A stack copy (CR 707.10)
    /// or a cast from outside the game (CR 400.11) has no casting zone.
    pub cast_from: Option<super::zone::ZoneType>,
    /// A prepare spell, including copies of a prepare spell (CR 723.3d).
    pub from_prepared: bool,
    pub profile: SpellProfile,
    pub id: PublicId,
    pub object: ObjectId,
    pub controller: PlayerId,
    /// Immutable meaning of the source card. The serialized field name stays
    /// legacy-compatible for benchmark snapshots and observation adapters.
    pub source_definition_id: CardDefId,
    /// Clauses index the card's `target_requirements()`. Copies retain the
    /// divided amounts through retargeting.
    pub answers: TargetAnswers,
    pub announced_costs: AnnouncedCosts,
    /// The value of X announced while casting (CR 107.3); its mana value
    /// on the stack includes it only for printed {X} symbols (CR 202.3e).
    pub x: u8,
    /// How many instances of storm the spell was cast with (CR 702.40a):
    /// its own keyword plus each granted by a resolved effect.
    pub storm: u8,
    pub bound: crate::bound_program::BoundProgram,
    /// The mana actually spent to cast it (CR 601.2h), for "mana spent to
    /// cast" and converge; empty for a spell cast without paying mana.
    pub spent: PaymentReceipt,
    /// Additional counters this spell enters with from resolved triggers or
    /// effects targeting/referencing it on the stack (e.g., Wildgrowth Archaic).
    /// Non-copiable (CR 707.10) and dropped if the spell leaves the stack (CR 400.7).
    pub extra_entry_counters: Option<Box<super::permanent::Counters>>,
    /// The defender of the attacker returned to pay Sneak (CR 702.190b); the
    /// permanent spell enters tapped and attacking it if still legal.
    pub sneak_defender: Option<super::game_object::AttackTarget>,
    /// The opponent promised the gift as this spell was cast (CR 702.174a);
    /// a copy keeps the same recipient (CR 707.10).
    pub gift_recipient: Option<PlayerId>,
}

impl SpellOnStack {
    pub fn cast_condition_met(&self) -> bool {
        self.bound.cast_conditions.met()
    }
}

// The v61 stream puts the capture first and the modes after storm. Both
// now belong to the same bound program.
impl serde::Serialize for SpellOnStack {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        if self.cast_condition_met() {
            map.serialize_entry("cast_condition_met", &true)?;
        }
        if self.flash_cleanup_sacrifice {
            map.serialize_entry("flash_cleanup_sacrifice", &true)?;
        }
        if !crate::is_zero(&self.leave_stack) {
            map.serialize_entry("leave_stack", &self.leave_stack)?;
        }
        map.serialize_entry("cast_from", &self.cast_from)?;
        if self.from_prepared {
            map.serialize_entry("from_prepared", &true)?;
        }
        if !self.profile.is_front() {
            map.serialize_entry("adventure", &self.profile)?;
        }
        map.serialize_entry("id", &self.id)?;
        map.serialize_entry("card", &self.object)?;
        map.serialize_entry("controller", &self.controller)?;
        map.serialize_entry("source_card_registry_key", &self.source_definition_id)?;
        self.answers.write_stacked(&mut map)?;
        self.announced_costs.write_choices(&mut map)?;
        if self.x != 0 {
            map.serialize_entry("x", &self.x)?;
        }
        if self.storm != 0 {
            map.serialize_entry("storm", &self.storm)?;
        }
        write_spell_modes(&self.bound, &mut map)?;
        if !self.spent.is_empty() {
            map.serialize_entry("spent", &self.spent)?;
        }
        if let Some(counters) = &self.extra_entry_counters {
            map.serialize_entry("extra_entry_counters", counters)?;
        }
        if let Some(defender) = &self.sneak_defender {
            map.serialize_entry("sneak_defender", defender)?;
        }
        if let Some(recipient) = &self.gift_recipient {
            map.serialize_entry("gift_recipient", recipient)?;
        }
        map.end()
    }
}

/// Preserve the v16 scalar field for positions expressible by a single mode.
pub fn serialize_spell_modes<S: serde::Serializer>(
    bound: &crate::bound_program::BoundProgram,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeMap;
    let mut map = serializer.serialize_map(Some(1))?;
    write_spell_modes(bound, &mut map)?;
    map.end()
}

fn write_spell_modes<M: serde::ser::SerializeMap>(
    bound: &crate::bound_program::BoundProgram,
    map: &mut M,
) -> Result<(), M::Error> {
    let chosen = bound.chosen_modes();
    if chosen.len() > 1 {
        map.serialize_entry("chosen_modes", chosen.as_slice())
    } else {
        map.serialize_entry("mode", &chosen.first())
    }
}

fn cast_from_hand(zone: &Option<super::zone::ZoneType>) -> bool {
    *zone == Some(super::zone::ZoneType::Hand)
}

/// The choices and face to copy if the triggering spell has left the stack.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, crate::walk::Walk)]
pub struct CopiableSpell {
    pub spell: SpellOnStack,
    pub values: super::game_object::CopiableValues,
}

/// What a trigger's copy effect copies once its triggering stack object has
/// left the stack: the final spell face and choices, or the ability as it
/// last was (CR 707.10, 608.2h).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, crate::walk::Walk)]
#[serde(untagged)]
pub enum Departed {
    Spell(CopiableSpell),
    Ability(StackObject),
}

impl Departed {
    pub fn spell(&self) -> Option<&CopiableSpell> {
        match self {
            Departed::Spell(copy) => Some(copy),
            Departed::Ability(_) => None,
        }
    }
}

/// A spell as it is on the stack or last existed there (CR 608.2h): what
/// "its controller", "the mana spent to cast that spell" and "its mana value"
/// read after the spell is countered, resolves or otherwise leaves. Copies of
/// spells are spells too (CR 707.10); one cast without paying mana spent none.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, crate::walk::Walk)]
pub struct SpellLki {
    #[serde(skip_serializing_if = "AnnouncedCosts::is_empty")]
    pub announced_costs: AnnouncedCosts,
    #[serde(serialize_with = "super::game_object::exact")]
    pub object: ObjectId,
    pub definition_id: CardDefId,
    pub controller: PlayerId,
    #[serde(default, skip_serializing_if = "SpellProfile::is_front")]
    pub profile: SpellProfile,
    /// Including its announced X (CR 202.3e).
    pub mana_value: u8,
    #[serde(skip_serializing_if = "crate::is_zero")]
    pub x: u8,
    /// Where it was cast from (CR 601.2a), for "cast from outside your hand".
    #[serde(skip_serializing_if = "cast_from_hand")]
    pub cast_from: Option<super::zone::ZoneType>,
    /// The mana actually spent to cast it (CR 601.2h) and the objects
    /// that produced it, for "mana spent to cast" and "mana from a
    /// Treasure was spent" after the spell has left the stack.
    #[serde(skip_serializing_if = "PaymentReceipt::is_empty")]
    pub spent: PaymentReceipt,
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub colors: crate::mana::Colors,
    /// The targets it had, for "those creatures" after it has left (CR 608.2h).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<Target>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, crate::walk::Walk)]
pub struct ActivatedAbilityOnStack {
    #[serde(flatten, serialize_with = "serialize_activation_program")]
    pub bound: crate::bound_program::BoundProgram,
    /// The exact activated ability when its effect makes it a copiable value.
    #[serde(rename = "copy_ability", skip_serializing_if = "Option::is_none")]
    pub copiable_ability: Option<std::sync::Arc<crate::effect::CopyException>>,
    /// No catalog identity describes this dynamically granted program.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub program: bool,
    /// Captured from the activated definition; no copy of it is ever made.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cant_be_copied: bool,
    #[serde(skip_serializing_if = "crate::is_zero")]
    pub source_transforms: u32,
    /// The definition lending the activated ability, fixed at activation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inherited_from: Option<CardDefId>,
    pub id: PublicId,
    pub controller: PlayerId,
    #[serde(rename = "source_card_registry_key")]
    pub source_definition_id: CardDefId,
    /// The exact source; recorded as its slot under `source_card` and whole
    /// under `source_ref`.
    #[serde(flatten, serialize_with = "serialize_activation_source")]
    pub source_object: ObjectId,
    pub ability_index: usize,
    #[serde(flatten, serialize_with = "TargetAnswers::serialize_activated")]
    pub answers: TargetAnswers,
    /// Exact object attached to the source when the ability was activated.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::game_object::exact")]
    pub attached: Option<ObjectId>,
    /// The announced value of X (CR 602.2b, 601.2b).
    #[serde(skip_serializing_if = "crate::is_zero")]
    pub x: i32,
    /// A loyalty ability's signed loyalty-counter change paid as its cost
    /// (CR 606.4); `None` for any other ability.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loyalty_change: Option<i32>,
    /// The activated ability's retained linked set (CR 607.5).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked_set: Option<super::ability::AbilitySet>,
    /// CR 607.5: the Layer-6 acquiring effect that granted or inherited this
    /// activated ability, fixed at activation. Printed / Layer-1 copies have none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub acquired: Option<AbilityGrant>,
    /// What activating it paid (CR 602.2b): the mana spent and the objects
    /// tapped, sacrificed, discarded or exiled for its cost.
    #[serde(skip_serializing_if = "PaymentReceipt::is_empty")]
    pub paid: PaymentReceipt,
}

pub fn serialize_ability_modes<S: serde::Serializer>(
    bound: &crate::bound_program::BoundProgram,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeMap;
    let mut map = serializer.serialize_map(None)?;
    if bound.mode_count() != 0 {
        map.serialize_entry("chosen_modes", bound.chosen_modes().as_slice())?;
    }
    map.end()
}

fn serialize_activation_program<S: serde::Serializer>(
    bound: &crate::bound_program::BoundProgram,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeMap;
    let mut map = serializer.serialize_map(None)?;
    if bound.mode_count() != 0 {
        map.serialize_entry("chosen_modes", bound.chosen_modes().as_slice())?;
    }
    map.serialize_entry("effects", &bound.displayed())?;
    if let Some(bases) = ClauseLayout::new(bound.segments()).requirement_bases() {
        map.serialize_entry("requirement_bases", &bases)?;
    }
    map.end()
}

fn serialize_activation_source<S: serde::Serializer>(
    source: &ObjectId,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeMap;
    let mut map = serializer.serialize_map(Some(2))?;
    map.serialize_entry("source_card", source)?;
    map.serialize_entry("source_ref", &Exact(source))?;
    map.end()
}

/// Event-time facts and choices carried intact from collection to resolution.
#[derive(Clone, Debug, PartialEq, Eq, crate::walk::Walk)]
pub struct TriggerOccurrence {
    pub program: bool,
    /// Whether this occurrence can find its source's departure arrival (CR 400.7e, f).
    pub follows_departure: bool,
    pub triggering_amount: i32,
    /// Modes chosen for the spell that fired this cast trigger (CR 700.2d).
    pub triggering_modes: u8,
    /// Exact subjects captured at delayed-trigger creation, independent of event context.
    pub remembered: Vec<ObjectBinding>,
    pub controller: PlayerId,
    pub source_identity: Option<AbilitySource>,
    pub source_lki: Option<std::sync::Arc<PermanentLki>>,
    pub ability_index: usize,
    /// Object from the triggering event that the ability's effects
    /// reference (e.g. the spell that targeted a warded permanent).
    pub context: Option<Target>,
    /// Final copy choices when the triggering spell has already left.
    pub departed: Option<std::sync::Arc<Departed>>,
    /// The trigger's player ("they": the caster of the triggering spell).
    pub player: Option<PlayerId>,
    /// The player or planeswalker the triggering creature was attacking when
    /// its attack was declared (CR 508.1, 608.2c).
    pub attacked: Option<super::game_object::AttackTarget>,
    pub announced_costs: AnnouncedCosts,
    /// The ability's X (`PendingTrigger::x`).
    pub x: i32,
    /// The mana spent to cast the permanent whose entering triggered this,
    /// for its own "mana spent to cast" (`PendingTrigger::spent`).
    pub spent: PaymentReceipt,
    /// The complete rule when this is not a slot on the source's face.
    pub inline: Option<std::sync::Arc<super::ability::InlineTrigger>>,
    pub inherited_from: Option<CardDefId>,
    /// CR 607.5: the Layer-6 acquiring effect that granted or inherited this
    /// triggered ability, or `None` for printed / Layer-1 copied abilities.
    pub acquired: Option<super::ability::GrantKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, crate::walk::Walk)]
pub struct TriggeredAbilityOnStack {
    pub occurrence: TriggerOccurrence,
    pub bound: crate::bound_program::BoundProgram,
    /// Captured characteristics if the catalog row alone cannot identify the
    /// triggering face. Forks and copied abilities share this immutable value.
    pub source_face: Option<std::sync::Arc<super::card::PrintedCharacteristics>>,
    pub source_transforms: u32,
    pub id: PublicId,
    pub source_definition_id: Option<CardDefId>,
    pub answers: TargetAnswers,
}

impl std::ops::Deref for TriggeredAbilityOnStack {
    type Target = TriggerOccurrence;
    fn deref(&self) -> &Self::Target {
        &self.occurrence
    }
}
impl std::ops::DerefMut for TriggeredAbilityOnStack {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.occurrence
    }
}

// The canonical stack encoding interleaves occurrence and placement fields.
impl serde::Serialize for TriggeredAbilityOnStack {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        if self.source_face.is_some() {
            map.serialize_entry("source_face", &self.source_face)?;
        }
        if self.program {
            map.serialize_entry("program", &self.program)?;
        }
        if self.follows_departure {
            map.serialize_entry("follows_departure", &self.follows_departure)?;
        }
        if self.triggering_amount != 0 {
            map.serialize_entry("triggering_amount", &self.triggering_amount)?;
        }
        if self.triggering_modes != 0 {
            map.serialize_entry("triggering_modes", &self.triggering_modes)?;
        }
        if !self.remembered.is_empty() {
            map.serialize_entry("remembered", &self.remembered)?;
        }
        if self.source_transforms != 0 {
            map.serialize_entry("source_transforms", &self.source_transforms)?;
        }
        map.serialize_entry("id", &self.id)?;
        map.serialize_entry("controller", &self.controller)?;
        if let Some(source) = self.source_identity {
            map.serialize_entry("source_card", &source.object())?;
            map.serialize_entry(
                "source_ref",
                &crate::game_object::Exact(&source.reference()),
            )?;
        }
        map.serialize_entry("source_lki", &self.source_lki)?;
        if self.source_definition_id.is_some() {
            map.serialize_entry("source_card_registry_key", &self.source_definition_id)?;
        }
        map.serialize_entry("ability_index", &self.ability_index)?;
        self.answers.write_stacked(&mut map)?;
        map.serialize_entry("context", &self.context)?;
        if self.departed.is_some() {
            map.serialize_entry("departed_spell", &self.departed)?;
        }
        if self.player.is_some() {
            map.serialize_entry("player", &self.player)?;
        }
        if !self.announced_costs.is_empty() {
            map.serialize_entry("announced_costs", &self.announced_costs)?;
        }
        if self.x != 0 {
            map.serialize_entry("x", &self.x)?;
        }
        if !self.spent.is_empty() {
            map.serialize_entry("spent", &self.spent)?;
        }
        if self.bound.mode_count() != 0 {
            map.serialize_entry("chosen_modes", self.bound.chosen_modes().as_slice())?;
        }
        map.serialize_entry("inline_effects", &self.inline)?;
        if self.inherited_from.is_some() {
            map.serialize_entry("inherited_from", &self.inherited_from)?;
        }
        if self.acquired.is_some() {
            map.serialize_entry("acquired", &self.acquired)?;
        }
        map.end()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, crate::walk::Walk)]
pub enum StackObject {
    Spell(SpellOnStack),
    ActivatedAbility(ActivatedAbilityOnStack),
    TriggeredAbility(TriggeredAbilityOnStack),
}

impl StackObject {
    /// Whether this is an activated or triggered ability; `None` for a spell.
    pub fn ability_kind(&self) -> Option<super::ability::StackAbilityKind> {
        use super::ability::StackAbilityKind;
        match self {
            StackObject::Spell(_) => None,
            StackObject::ActivatedAbility(_) => Some(StackAbilityKind::Activated),
            StackObject::TriggeredAbility(_) => Some(StackAbilityKind::Triggered),
        }
    }

    pub fn id(&self) -> PublicId {
        match self {
            StackObject::Spell(spell) => spell.id,
            StackObject::ActivatedAbility(ability) => ability.id,
            StackObject::TriggeredAbility(triggered) => triggered.id,
        }
    }

    pub fn controller(&self) -> PlayerId {
        match self {
            StackObject::Spell(spell) => spell.controller,
            StackObject::ActivatedAbility(ability) => ability.controller,
            StackObject::TriggeredAbility(triggered) => triggered.controller,
        }
    }

    /// The object as a target: a spell by its object, an ability by its id.
    pub fn as_target(&self) -> Target {
        match self {
            StackObject::Spell(spell) => Target::StackSpell(spell.object),
            object => Target::StackAbility(object.id()),
        }
    }

    /// An effect of a spell uses the spell itself as its exact source.
    /// Abilities retain the source captured when they were created.
    pub fn effect_source(&self) -> Option<AbilitySource> {
        match self {
            Self::Spell(spell) => Some(AbilitySource::new(spell.object, Some(spell.object))),
            Self::ActivatedAbility(ability) => Some(AbilitySource::new(
                ability.source_object,
                Some(ability.source_object),
            )),
            Self::TriggeredAbility(trigger) => trigger.source_identity,
        }
    }

    /// `None` only for a player's inherent triggered ability (CR 702.179d).
    pub fn source_object(&self) -> Option<ObjectId> {
        self.effect_source().map(AbilitySource::object)
    }

    /// The exact source object of an ability; spells have none.
    pub fn source_ref(&self) -> Option<ObjectId> {
        match self {
            Self::Spell(_) => None,
            ability => ability.effect_source().and_then(AbilitySource::reference),
        }
    }

    pub fn source_definition_id(&self) -> Option<CardDefId> {
        match self {
            StackObject::Spell(spell) => Some(spell.source_definition_id),
            StackObject::ActivatedAbility(ability) => Some(ability.source_definition_id),
            StackObject::TriggeredAbility(triggered) => triggered.source_definition_id,
        }
    }

    /// Legacy numeric observation projection. Internal state uses
    /// [`CardDefId`]; the current Python/observation ABI still exposes an
    /// integer registry key with the same value.
    pub fn source_card_registry_key(&self) -> Option<PublicId> {
        self.source_definition_id().map(|id| PublicId(id.0))
    }

    /// The spell's kicker choice, including the choice carried by its ETB trigger.
    pub fn kicked(&self) -> bool {
        match self {
            Self::Spell(spell) => spell.announced_costs.has_optional_additional_cost(),
            Self::TriggeredAbility(trigger) => {
                trigger.announced_costs.has_optional_additional_cost()
            }
            Self::ActivatedAbility(_) => false,
        }
    }

    pub fn ability_index(&self) -> Option<usize> {
        match self {
            StackObject::Spell(_) => None,
            StackObject::ActivatedAbility(ability) => Some(ability.ability_index),
            StackObject::TriggeredAbility(triggered) => Some(triggered.ability_index),
        }
    }

    /// The mana spent to cast the spell, or to cast the permanent whose
    /// entering triggered this ability; empty for an activated ability.
    pub fn spent(&self) -> &PaymentReceipt {
        match self {
            Self::Spell(spell) => &spell.spent,
            Self::TriggeredAbility(trigger) => &trigger.spent,
            Self::ActivatedAbility(_) => PaymentReceipt::none(),
        }
    }

    pub fn x(&self) -> i32 {
        match self {
            Self::Spell(spell) => i32::from(spell.x),
            Self::ActivatedAbility(ability) => ability.x,
            Self::TriggeredAbility(trigger) => trigger.x,
        }
    }

    pub fn bound(&self) -> &crate::bound_program::BoundProgram {
        match self {
            Self::Spell(spell) => &spell.bound,
            Self::ActivatedAbility(ability) => &ability.bound,
            Self::TriggeredAbility(trigger) => &trigger.bound,
        }
    }

    pub fn answers(&self) -> &TargetAnswers {
        match self {
            Self::Spell(spell) => &spell.answers,
            Self::ActivatedAbility(ability) => &ability.answers,
            Self::TriggeredAbility(trigger) => &trigger.answers,
        }
    }

    pub fn target_index(&self, slot: usize) -> Option<usize> {
        self.bound().flat(*self.answers().clauses.get(slot)?)
    }

    pub fn target_divisions(&self) -> &[i32] {
        &self.answers().divisions
    }

    pub fn targets(&self) -> &[Target] {
        &self.answers().chosen
    }

    pub fn follows_departure(&self) -> bool {
        matches!(self, Self::TriggeredAbility(trigger) if trigger.follows_departure)
    }

    pub fn triggering_player(&self) -> Option<PlayerId> {
        match self {
            Self::TriggeredAbility(trigger) => trigger.player,
            Self::Spell(_) | Self::ActivatedAbility(_) => None,
        }
    }

    /// The triggering event's object for a triggered ability (CR 603.3d).
    pub fn context(&self) -> Option<Target> {
        match self {
            Self::TriggeredAbility(trigger) => trigger.context,
            Self::Spell(_) | Self::ActivatedAbility(_) => None,
        }
    }

    /// The objects a triggered ability's event bound as "those" subjects.
    pub fn remembered(&self) -> &[ObjectBinding] {
        match self {
            Self::TriggeredAbility(trigger) => &trigger.remembered,
            Self::Spell(_) | Self::ActivatedAbility(_) => &[],
        }
    }

    /// The retained linked set an activated ability brought with it (CR 607.5).
    pub fn linked_set(&self) -> Option<super::ability::AbilitySet> {
        match self {
            Self::ActivatedAbility(ability) => ability.linked_set,
            Self::Spell(_) | Self::TriggeredAbility(_) => None,
        }
    }

    pub fn targets_mut(&mut self) -> &mut [Target] {
        match self {
            StackObject::Spell(spell) => &mut spell.answers.chosen,
            StackObject::ActivatedAbility(ability) => &mut ability.answers.chosen,
            StackObject::TriggeredAbility(triggered) => &mut triggered.answers.chosen,
        }
    }
}

impl TriggeredAbilityOnStack {
    pub fn ability_key(&self) -> Option<crate::ability::AbilityKey> {
        self.occurrence.ability_key(self.source_definition_id)
    }
}
impl TriggerOccurrence {
    pub fn new(
        controller: PlayerId,
        source_identity: impl Into<Option<AbilitySource>>,
        ability_index: usize,
    ) -> Self {
        Self {
            controller,
            source_identity: source_identity.into(),
            ability_index,
            source_lki: None,
            inline: None,
            inherited_from: None,
            acquired: None,
            program: false,
            follows_departure: false,
            remembered: Vec::new(),
            context: None,
            departed: None,
            player: None,
            attacked: None,
            triggering_amount: 0,
            triggering_modes: 0,
            announced_costs: Default::default(),
            x: 0,
            spent: Default::default(),
        }
    }

    pub fn ability_key(&self, face: Option<CardDefId>) -> Option<crate::ability::AbilityKey> {
        use crate::ability::{AbilityKey, AbilitySet, AbilitySlot, TriggerCarrier};
        let set = match self.inline.as_deref().map(|inline| &inline.event) {
            None => AbilitySet::Printed(face?),
            Some(TriggerCarrier::Condition(_)) => AbilitySet::Acquired(self.acquired?),
            Some(
                TriggerCarrier::Delayed
                | TriggerCarrier::Madness
                | TriggerCarrier::Reflexive
                | TriggerCarrier::DungeonRoom(..),
            ) => return None,
        };
        Some(AbilityKey {
            source: self.source_object()?,
            set,
            slot: AbilitySlot::Triggered(self.ability_index),
        })
    }

    pub fn source_object(&self) -> Option<ObjectId> {
        self.source_identity.map(AbilitySource::object)
    }

    pub fn source_ref(&self) -> Option<ObjectId> {
        self.source_identity.and_then(AbilitySource::reference)
    }
}

impl ActivatedAbilityOnStack {
    pub fn source_object(&self) -> ObjectId {
        self.source_object
    }

    /// Per-turn identity of a printed activated ability ("the third time this
    /// ability has resolved this turn"); lent and granted programs have none.
    pub fn ability_key(&self) -> Option<crate::ability::AbilityKey> {
        (self.inherited_from.is_none() && !self.program && self.acquired.is_none()).then(|| {
            crate::ability::AbilityKey::activated(
                self.source_object,
                self.source_definition_id,
                self.ability_index,
            )
        })
    }
}

#[test]
fn paid_count_separates_printed_kinds_and_ignores_gift_payload() {
    let mut costs = AnnouncedCosts::NONE;
    costs.record_additional(0, &AdditionalCost::Gift(GiftKind::Treasure), 1);
    costs.record_additional(
        1,
        &AdditionalCost::Squad(crate::ability::PaymentCost::Life(1)),
        3,
    );
    assert_eq!(costs.paid_count(AdditionalCostKind::Gift), 1);
    assert_eq!(costs.gift_promised(), Some(GiftKind::Treasure));
    assert_eq!(costs.paid_count(AdditionalCostKind::Squad), 3);
    assert_eq!(costs.paid_count(AdditionalCostKind::Bargain), 0);
}
