//! Waiting trigger occurrences and the resumable, two-pass placement round.
//! Collection owns arrivals; placement owns a detached batch until every
//! controller has placed its abilities (CR 603.3b, 2026-09-25 rules snapshot).

use std::sync::Arc;

use crate::agent::continuation::ProgramProjection;
use crate::flow::targeting::TargetAnnouncement;

use crate::state::binding::ObjectBinding;

use crate::state::{
    ability::{
        Actor, Condition, DelayedEventRef, DelayedExpiry, DelayedFrequency, Program,
        TriggerRuleBody,
    },
    game_object::{AbilitySource, ObjectId, PlayerId},
    predicate::CardPredicate,
    stack_object::TriggerOccurrence,
    zone::ZoneType,
};

/// Stable occurrence identity; never a strategic ordering preference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
pub struct TriggerId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum TriggerOrderingClass {
    Ordinary,
    AbilityTriggered,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct TriggerPlacement {
    pub remaining: Vec<PendingTrigger>,
    pub active: PlayerId,
    /// Ordinary AP/NAP, then ability-triggered AP/NAP. Four means complete.
    pub group: u8,
    pub placing: Option<PendingTrigger>,
}

impl TriggerPlacement {
    pub fn controller(&self) -> PlayerId {
        if self.group.is_multiple_of(2) {
            self.active
        } else {
            PlayerId(1 - self.active.0)
        }
    }

    pub fn in_current_group(&self, trigger: &PendingTrigger) -> bool {
        let class = if self.group < 2 {
            TriggerOrderingClass::Ordinary
        } else {
            TriggerOrderingClass::AbilityTriggered
        };
        self.group < 4 && trigger.controller == self.controller() && trigger.ordering_class == class
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingTrigger {
    pub occurrence: TriggerOccurrence,
    pub targets: TargetAnnouncement,
    pub id: TriggerId,
    pub ordering_class: TriggerOrderingClass,
    pub attacker: Option<crate::state::game_object::PermanentId>,
    /// Distinguishes choosing no modes from not having chosen yet.
    pub modes_chosen: bool,
}

impl std::ops::Deref for PendingTrigger {
    type Target = TriggerOccurrence;
    fn deref(&self) -> &Self::Target {
        &self.occurrence
    }
}
impl std::ops::DerefMut for PendingTrigger {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.occurrence
    }
}

/// A delayed triggered ability (CR 603.7) waiting for its event. It fires
/// with `effects` inline, from `source_card` (the exact `source_ref`, when
/// that is a battlefield object, supplies last known information).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct DelayedTrigger {
    /// Exact subjects captured at delayed-trigger creation, independent of event context.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub remembered: Vec<ObjectBinding>,
    /// A spell that has left the stack, kept as the thing the fired ability
    /// reads as its triggering spell (CR 608.2h): paradigm's copies are made
    /// from it.
    #[serde(rename = "departed_spell", skip_serializing_if = "Option::is_none")]
    pub departed: Option<std::sync::Arc<crate::state::stack_object::Departed>>,
    pub event: DelayedTriggerEvent,
    pub controller: PlayerId,
    #[serde(flatten)]
    pub source_identity: AbilitySource,
    pub effects: DelayedEffects,
    pub frequency: DelayedFrequency,
    pub expiry: DelayedExpiry,
    /// The X captured when the creating instruction resolved
    /// (`Effect::CreateDelayedTrigger::x`); the fired ability's X.
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    pub x: i32,
    /// The creating permanent's transform count when the delayed trigger was
    /// created (CR 701.28f): "transform this" does nothing once it has turned
    /// over since. `None` when the source was not a battlefield permanent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_transforms: Option<u32>,
}

/// A delayed trigger's instructions, fixed when it is created, with their
/// learning tokens and text: every observation of the waiting trigger shows
/// that program, so it is projected once rather than per observation. Forks
/// share it. The cached projection is not serialized.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DelayedEffects(Arc<DelayedProgram>);

#[derive(Debug, PartialEq, Eq)]
struct DelayedProgram {
    body: TriggerRuleBody,
    projection: ProgramProjection,
}

impl DelayedEffects {
    pub fn new(program: impl Into<Program>) -> Self {
        Self::with_intervening_if(program, None)
    }

    pub fn with_intervening_if(
        program: impl Into<Program>,
        intervening_if: Option<Condition>,
    ) -> Self {
        let body = TriggerRuleBody {
            intervening_if,
            program: program.into(),
        };
        let projection = ProgramProjection::of_trigger(&body);
        Self(Arc::new(DelayedProgram { body, projection }))
    }

    pub fn body(&self) -> &TriggerRuleBody {
        &self.0.body
    }

    pub(crate) fn projection(&self) -> &ProgramProjection {
        &self.0.projection
    }
}

impl serde::Serialize for DelayedEffects {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.body.serialize(serializer)
    }
}

/// Event matching only; frequency and expiry belong to the waiting watcher.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub enum DelayedTriggerEvent {
    /// The exact object dies (or, `or_exiled`, is exiled: earthbend's "when
    /// it dies or is exiled"). Removed once it leaves the battlefield any
    /// way; the departed permanent is the trigger's context.
    Leaves {
        #[serde(serialize_with = "crate::state::game_object::exact")]
        watched: ObjectId,
        or_exiled: bool,
        /// Whose control it must leave from, relative to the watcher's
        /// controller ("dies under your control").
        #[serde(skip_serializing_if = "crate::state::ability::Actor::is_any")]
        controller: crate::state::ability::Actor,
    },
    /// Any ordinary [`TriggerCondition`], matched by the shared trigger matcher.
    Whenever(Box<crate::state::ability::TriggerCondition>),
    /// [`Self::Whenever`], heard only during the controller's `turn`th own
    /// turn, as [`crate::flow::turn::TurnState::own_turn_round`] counts it, or,
    /// with `any_player`, during the game's `turn`th turn whoever takes it
    /// ("at the beginning of the next turn's upkeep").
    OnTurn {
        turn: u32,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        any_player: bool,
        condition: Box<crate::state::ability::TriggerCondition>,
    },
}

impl DelayedTriggerEvent {
    /// Earthbend's dies-or-is-exiled watcher has no printed equivalent.
    pub(crate) fn as_delayed_event(&self) -> Option<DelayedEventRef<'_>> {
        Some(match self {
            Self::Leaves {
                or_exiled: true, ..
            } => return None,
            Self::Leaves {
                controller: Actor::AnyPlayer,
                ..
            } => DelayedEventRef::Dies,
            Self::Leaves { controller, .. } => DelayedEventRef::DiesUnderControl(*controller),
            Self::Whenever(condition) => DelayedEventRef::Whenever(condition),
            Self::OnTurn {
                any_player: true,
                condition,
                ..
            } => DelayedEventRef::OnNextTurn(condition),
            Self::OnTurn { condition, .. } => DelayedEventRef::OnYourNextTurn(condition),
        })
    }
}

/// CR 610.3. Only source-held durations end when the source leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExileReturn {
    Never,
    /// A `Never` link whose source a command-zone emblem names (CR 114.4):
    /// the emblem keeps reading it after the source leaves.
    Retained,
    UntilSourceLeaves {
        to: ZoneType,
    },
    UntilOpponentBecomesMonarch {
        holder: PlayerId,
        to: ZoneType,
    },
}

// Preserve existing digest bytes. Battlefield returns omit the field entirely.
impl serde::Serialize for ExileReturn {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Never => serializer.serialize_bool(false),
            Self::Retained => serializer.serialize_str("retained"),
            Self::UntilSourceLeaves { to } => to.serialize(serializer),
            Self::UntilOpponentBecomesMonarch { holder, to } => {
                use serde::ser::SerializeStruct;
                let mut row = serializer.serialize_struct("UntilOpponentBecomesMonarch", 2)?;
                row.serialize_field("until_opponent_becomes_monarch", holder)?;
                row.serialize_field("to", to)?;
                row.end()
            }
        }
    }
}

impl ExileReturn {
    fn returns_to_battlefield(&self) -> bool {
        matches!(
            self,
            Self::UntilSourceLeaves {
                to: ZoneType::Battlefield
            }
        )
    }
}

/// A source-held link (CR 607.2a) or a player-held duration (CR 610.3).
/// The latter survives even when no ability watches the original source.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ExileLink {
    #[serde(serialize_with = "crate::state::game_object::exact")]
    pub source: ObjectId,
    /// CR 607.1a, 607.5: the ability set latched when the link was created
    /// (`Printed(def_id)` or `Acquired(grant_key)`).
    pub ability_set: crate::state::ability::AbilitySet,
    /// The appearance found by the exiling effect (CR 400.7j), not any
    /// later appearance of the same physical card.
    /// V16 recorded a row here, so its bytes keep the slot alone.
    #[serde(rename = "exiled_card")]
    pub exiled_object: ObjectId,
    /// The turn the card was exiled ("exiled with ... this turn").
    pub turn: u32,
    #[serde(skip_serializing_if = "ExileReturn::returns_to_battlefield")]
    pub returns: ExileReturn,
}

impl ExileLink {
    pub fn held_by_source(&self) -> bool {
        !matches!(
            self.returns,
            ExileReturn::UntilOpponentBecomesMonarch { .. } | ExileReturn::Retained
        )
    }

    pub fn returns_when_source_leaves(&self) -> bool {
        matches!(self.returns, ExileReturn::UntilSourceLeaves { .. })
    }

    pub fn linked_source(&self) -> crate::state::ability::LinkedAbilitySource {
        crate::state::ability::LinkedAbilitySource {
            creator: self.source,
            set: self.ability_set,
        }
    }
}

impl PendingTrigger {
    pub(crate) fn final_modes(&self) -> Option<&[usize]> {
        self.modes_chosen.then_some(&self.chosen_modes)
    }

    /// A newly fired occurrence, before its controller chooses modes or targets.
    pub fn new(
        id: TriggerId,
        controller: PlayerId,
        source_identity: impl Into<Option<AbilitySource>>,
        ability_index: usize,
    ) -> Self {
        Self {
            occurrence: TriggerOccurrence::new(controller, source_identity, ability_index),
            id,
            ordering_class: TriggerOrderingClass::Ordinary,
            targets: TargetAnnouncement::default(),
            attacker: None,
            modes_chosen: false,
        }
    }
}

impl DelayedTrigger {
    pub fn source_object(&self) -> ObjectId {
        self.source_identity.object()
    }
    pub fn source_ref(&self) -> Option<ObjectId> {
        self.source_identity.reference()
    }
    /// The tapper and filter when this is a triggered mana ability: it
    /// resolves during payment and never uses the stack (CR 605.1b, 605.4a).
    pub fn is_mana_trigger(&self) -> Option<(Actor, &CardPredicate)> {
        match &self.event {
            DelayedTriggerEvent::Whenever(condition) => condition.mana_tap(),
            DelayedTriggerEvent::Leaves { .. } | DelayedTriggerEvent::OnTurn { .. } => None,
        }
    }
}

// The pending record historically separated its two source projections with
// target progress. Preserve that field order in v16's streamed state bytes.
impl serde::Serialize for PendingTrigger {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        if self.program {
            map.serialize_entry("program", &self.program)?;
        }
        if self.follows_departure {
            map.serialize_entry("follows_departure", &true)?;
        }
        if !self.remembered.is_empty() {
            map.serialize_entry("remembered", &self.remembered)?;
        }
        if let Some(source) = &self.source_identity {
            map.serialize_entry("source_card", &source.object())?;
        }
        map.serialize_entry("targets", &self.targets.answers.chosen)?;
        map.serialize_entry("target_req_indices", &self.targets.answers.clauses)?;
        if !self.targets.answers.divisions.is_empty() {
            map.serialize_entry("target_divisions", &self.targets.answers.divisions)?;
        }
        map.serialize_entry("requirement_index", &self.targets.clause)?;
        if self.source_identity.is_some() {
            let source_ref = self.source_ref();
            map.serialize_entry("source_ref", &crate::state::game_object::Exact(&source_ref))?;
        }
        map.serialize_entry("source_lki", &self.source_lki)?;
        map.serialize_entry("ability_index", &self.ability_index)?;
        map.serialize_entry("controller", &self.controller)?;
        map.serialize_entry("id", &self.id)?;
        map.serialize_entry("ordering_class", &self.ordering_class)?;
        map.serialize_entry("context", &self.context)?;
        if let Some(spell) = &self.departed {
            map.serialize_entry("departed_spell", spell)?;
        }
        if self.player.is_some() {
            map.serialize_entry("player", &self.player)?;
        }
        if !self.announced_costs.is_empty() {
            map.serialize_entry("announced_costs", &self.announced_costs)?;
        }
        if self.triggering_amount != 0 {
            map.serialize_entry("triggering_amount", &self.triggering_amount)?;
        }
        if self.triggering_modes != 0 {
            map.serialize_entry("triggering_modes", &self.triggering_modes)?;
        }
        if self.x != 0 {
            map.serialize_entry("x", &self.x)?;
        }
        if !self.spent.is_empty() {
            map.serialize_entry("spent", &self.spent)?;
        }
        if self.attacked.is_some() {
            map.serialize_entry("attacked", &self.attacked)?;
        }
        if self.attacker.is_some() {
            map.serialize_entry("attacker", &self.attacker)?;
        }
        if !self.chosen_modes.is_empty() {
            map.serialize_entry("chosen_modes", &self.chosen_modes)?;
        }
        if self.modes_chosen {
            map.serialize_entry("modes_chosen", &true)?;
        }
        map.serialize_entry("inline_effects", &self.inline)?;
        if let Some(donor) = self.inherited_from {
            map.serialize_entry("inherited_from", &donor)?;
        }
        if self.acquired.is_some() {
            map.serialize_entry("acquired", &self.acquired)?;
        }
        map.end()
    }
}
