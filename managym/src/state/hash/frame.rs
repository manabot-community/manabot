use crate::{
    flow::{
        decision::{
            BlockReturn, Decision, DepartedPt, Execution, Frame, FrameCaptures, FrameRef,
            FrameTargets, PendingManaOutput, RetainedDeparture, ReturnAction, RootCompletion,
            TargetIteration,
        },
        proposed_event::EventBatch,
        resolution::ManaSplit,
    },
    state::{
        ability::Effect,
        binding::ZoneSelection,
        effect::CopyException,
        game_object::{ObjectId, PlayerId, PublicId, Target},
        payment::PaymentReceipt,
        permanent::ValueChoice,
    },
};
use serde::Serialize;
use std::{borrow::Cow, sync::Arc};

// compatibility: remove in 0.5.0 (engine)
// v61 hashes the original interleaving of invocation, scope and result fields.
// Borrow the live values so hashing a suspension never clones the caller chain.
#[derive(Serialize)]
struct CanonicalFrame<'a> {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    program: &'a Vec<Effect>,
    #[serde(rename = "copy_ability", skip_serializing_if = "Option::is_none")]
    copiable_ability: &'a Option<Arc<CopyException>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    batch: &'a Option<EventBatch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    iteration: &'a Option<Box<TargetIteration>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mana_split: &'a Option<Box<ManaSplit>>,
    #[serde(skip_serializing_if = "FrameCaptures::is_empty")]
    remembered: &'a FrameCaptures,
    #[serde(skip_serializing_if = "Option::is_none")]
    inherited_from: &'a Option<crate::state::card::CardDefId>,
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    source_transforms: u32,
    #[serde(
        flatten,
        serialize_with = "crate::state::game_object::serialize_frame_source"
    )]
    source_identity: &'a Option<crate::state::game_object::AbilitySource>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    follows_departure: bool,
    controller: PlayerId,
    #[serde(skip_serializing_if = "Option::is_none")]
    resolving_controller: Option<PlayerId>,
    resolutions_this_turn: u32,
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    triggering_amount: i32,
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    triggering_modes: u8,
    #[serde(
        flatten,
        serialize_with = "crate::state::stack_object::AnnouncedCosts::serialize_choices"
    )]
    announced_costs: &'a crate::state::stack_object::AnnouncedCosts,
    #[serde(
        rename = "cast_condition_met",
        skip_serializing_if = "crate::state::is_zero"
    )]
    cast_conditions: crate::state::bound_program::CastConditions,
    x: i32,
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    times_paid: i32,
    #[serde(skip_serializing_if = "PaymentReceipt::is_empty")]
    spent: &'a PaymentReceipt,
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    excess_damage: i32,
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    damage_dealt: i32,
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    life_lost: i32,
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    cards_drawn: i32,
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    counters_removed: i32,
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    counters_moved: i32,
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    surveilled_top: i32,
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    scried_bottom: u32,
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    countered: i32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    countered_abilities: &'a Vec<(PublicId, PlayerId)>,
    #[serde(
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "crate::state::game_object::exact"
    )]
    countered_ability_sources: &'a Vec<ObjectId>,
    #[serde(rename = "draw_applied", skip_serializing_if = "Option::is_none")]
    applied_replacements: &'a Option<Vec<crate::flow::proposed_event::ReplacementId>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    chosen_value: &'a Option<Box<ValueChoice>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    secret_kind: Option<&'a crate::state::card::ValueChoiceKind>,
    #[serde(skip_serializing_if = "is_no_player")]
    accepting: [bool; 2],
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(serialize_with = "crate::state::game_object::exact")]
    this_way: &'a Vec<ObjectId>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    hidden_this_way: &'a Vec<ObjectId>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(serialize_with = "crate::state::game_object::exact")]
    damaged: &'a Vec<ObjectId>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(serialize_with = "crate::state::game_object::exact")]
    tapped: &'a Vec<ObjectId>,
    #[serde(skip_serializing_if = "is_no_player")]
    damaged_players: [bool; 2],
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(serialize_with = "crate::state::game_object::exact")]
    selected: &'a Vec<ObjectId>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(serialize_with = "crate::state::game_object::exact")]
    unselected: &'a Vec<ObjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    selected_from: &'a Option<Arc<ZoneSelection>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(serialize_with = "crate::state::game_object::exact")]
    moved: &'a Vec<ObjectId>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    moved_from: &'a Arc<[RetainedDeparture]>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    departed_pt: &'a Arc<[DepartedPt]>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    selected_revealed: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    selected_library_top: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    selected_by_each: bool,
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    heads: i32,
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    die_result: i32,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    counters_put: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    suspected: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    counters_put_on: &'a Vec<ObjectId>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    iterating_colors: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::state::game_object::exact")]
    chosen: &'a Option<ObjectId>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(serialize_with = "crate::state::game_object::exact")]
    created: &'a Vec<ObjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::state::game_object::exact")]
    amassed: &'a Option<ObjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::state::game_object::exact")]
    exile_piles: &'a Option<Vec<Vec<ObjectId>>>,
    #[serde(flatten)]
    targets: &'a FrameTargets,
    #[serde(rename = "context_target")]
    context: &'a Option<Target>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::state::game_object::exact")]
    attached: &'a Option<ObjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::state::game_object::exact")]
    entered_attached_to: &'a Option<ObjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    triggering_player: Option<PlayerId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attacked: &'a Option<crate::state::game_object::AttackTarget>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::state::game_object::exact")]
    grantor: &'a Option<ObjectId>,
    #[serde(
        rename = "ability",
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_ability_index"
    )]
    ability_key: &'a Option<crate::state::ability::AbilityKey>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ability_face: &'a Option<crate::state::card::CardDefId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    acquired: &'a Option<crate::state::ability::GrantKey>,
    queue: CanonicalQueue<'a>,
    completion: CanonicalCompletion<'a>,
}

// Replay, policy spans and text share the 0.4.x instruction order.
pub(crate) struct CanonicalQueue<'a>(&'a Frame);

impl<'a> CanonicalQueue<'a> {
    pub(crate) fn try_for_each<E>(
        &self,
        mut visit: impl FnMut(&Effect) -> Result<(), E>,
    ) -> Result<(), E> {
        for (binding, program) in self.0.programs() {
            match binding {
                Some(BlockReturn::PopForPlayer(player)) => {
                    visit(&Effect::RestoreController(player))?
                }
                Some(BlockReturn::NextColor { color, iterating }) => {
                    visit(&Effect::BindColor { color, iterating })?
                }
                None => {}
            }
            program.iter().try_for_each(&mut visit)?;
        }
        Ok(())
    }

    pub(crate) fn effects(&self) -> Cow<'a, [Effect]> {
        let (first, second) = self.0.program.as_slices();
        if self.0.blocks.is_empty() && second.is_empty() {
            return Cow::Borrowed(first);
        }
        let mut effects = Vec::new();
        let Ok(()) = self.try_for_each(|effect| {
            effects.push(effect.clone());
            Ok::<_, std::convert::Infallible>(())
        });
        Cow::Owned(effects)
    }
}

impl Serialize for CanonicalQueue<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut seq = serializer.serialize_seq(None)?;
        self.try_for_each(|effect| seq.serialize_element(effect))?;
        seq.end()
    }
}

impl Frame {
    pub(crate) fn wire_queue(&self) -> CanonicalQueue<'_> {
        CanonicalQueue(self)
    }
}

impl Serialize for Execution {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.current().serialize(serializer)
    }
}

// Replacement instructions can be retained in a batch before they are pushed.
impl Serialize for Frame {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        FrameRef {
            frame: self,
            callers: &[],
            root: &RootCompletion::Priority,
        }
        .serialize(serializer)
    }
}

#[derive(Serialize)]
struct SavedDecision<'a> {
    frame: FrameRef<'a>,
    decision: &'a Decision,
}

#[derive(Serialize)]
struct ManaOutput<'a> {
    #[serde(flatten)]
    output: &'a PendingManaOutput,
    caller: FrameRef<'a>,
    resume: &'a Option<Box<Decision>>,
}

#[derive(Serialize)]
enum CanonicalCompletion<'a> {
    StateBased {
        next: &'a RootCompletion,
    },
    Frame(FrameRef<'a>),
    Manifested(FrameRef<'a>),
    Selection(FrameRef<'a>),
    Pass(FrameRef<'a>),
    ResolutionPayment(FrameRef<'a>),
    Event {
        event: &'a crate::flow::event::GameEvent,
        frame: FrameRef<'a>,
    },
    Connive {
        #[serde(skip_serializing_if = "crate::flow::decision::is_one")]
        count: i32,
        frame: FrameRef<'a>,
        #[serde(serialize_with = "crate::state::game_object::exact")]
        remaining: &'a Vec<ObjectId>,
    },
    Decision(SavedDecision<'a>),
    DiscardDuringResolution(SavedDecision<'a>),
    ManaOutput(ManaOutput<'a>),
    #[serde(untagged)]
    Root(&'a RootCompletion),
}

impl<'a> FrameRef<'a> {
    fn completion<E: serde::ser::Error>(self) -> Result<CanonicalCompletion<'a>, E> {
        use CanonicalCompletion as Wire;
        let parent = || {
            self.parent()
                .ok_or_else(|| E::custom("missing resolution caller"))
        };
        Ok(match &self.frame.return_to {
            ReturnAction::Root => Wire::Root(self.root),
            ReturnAction::StateBased => Wire::StateBased { next: self.root },
            ReturnAction::Return => Wire::Frame(parent()?),
            ReturnAction::Manifested => Wire::Manifested(parent()?),
            ReturnAction::Selection { .. } => Wire::Selection(parent()?),
            ReturnAction::Pass => Wire::Pass(parent()?),
            ReturnAction::ResolutionPayment => Wire::ResolutionPayment(parent()?),
            ReturnAction::Event(event) => Wire::Event {
                event,
                frame: parent()?,
            },
            ReturnAction::Connive { count, remaining } => Wire::Connive {
                count: *count,
                frame: parent()?,
                remaining,
            },
            ReturnAction::Resume(decision) => Wire::Decision(SavedDecision {
                frame: parent()?,
                decision,
            }),
            ReturnAction::DiscardDuringResolution(decision) => {
                Wire::DiscardDuringResolution(SavedDecision {
                    frame: parent()?,
                    decision,
                })
            }
            ReturnAction::ManaOutput(output) => Wire::ManaOutput(ManaOutput {
                output,
                caller: parent()?,
                resume: &output.resume,
            }),
        })
    }
}

impl Serialize for FrameRef<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let env = &self.env;
        let scope = self.scope();
        let results = self.results();
        CanonicalFrame {
            program: &env.program,
            copiable_ability: &env.copiable_ability,
            batch: &self.batch,
            iteration: &self.iteration,
            mana_split: &self.mana_split,
            remembered: &scope.remembered,
            inherited_from: &env.inherited_from,
            source_transforms: env.source_transforms,
            source_identity: &env.source_identity,
            follows_departure: env.follows_departure,
            controller: self.actor,
            resolving_controller: (env.resolving_controller != self.actor)
                .then_some(env.resolving_controller),
            resolutions_this_turn: env.resolutions_this_turn,
            triggering_amount: env.triggering_amount,
            triggering_modes: env.triggering_modes,
            announced_costs: &env.announced_costs,
            cast_conditions: env.cast_conditions,
            x: env.x,
            times_paid: results.times_paid,
            spent: &env.spent,
            excess_damage: results.excess_damage,
            damage_dealt: results.damage_dealt,
            life_lost: results.life_lost,
            cards_drawn: results.cards_drawn,
            counters_removed: results.counters_removed,
            counters_moved: results.counters_moved,
            surveilled_top: results.surveilled_top,
            scried_bottom: results.scried_bottom,
            countered: results.countered,
            countered_abilities: &results.countered_abilities,
            countered_ability_sources: &results.countered_ability_sources,
            applied_replacements: &env.applied_replacements,
            chosen_value: &scope.chosen_value,
            secret_kind: scope.secret_kind.as_deref(),
            accepting: scope.accepting,
            this_way: &results.this_way,
            hidden_this_way: &results.hidden_this_way,
            damaged: &results.damaged,
            tapped: &results.tapped,
            damaged_players: results.damaged_players,
            selected: &scope.selected,
            unselected: &scope.unselected,
            selected_from: &scope.selected_from,
            moved: &results.moved,
            moved_from: &results.moved_from,
            departed_pt: &results.departed_pt,
            selected_revealed: scope.selected_revealed,
            selected_library_top: scope.selected_library_top,
            selected_by_each: scope.selected_by_each,
            heads: results.heads,
            die_result: results.die_result,
            counters_put: results.counters_put,
            suspected: results.suspected,
            counters_put_on: &results.counters_put_on,
            iterating_colors: self.iterating_colors(),
            chosen: &results.chosen,
            created: &scope.created,
            amassed: &results.amassed,
            exile_piles: &results.exile_piles,
            targets: &self.targets,
            context: &env.context,
            attached: &env.attached,
            entered_attached_to: &env.entered_attached_to,
            triggering_player: env.triggering_player,
            attacked: &env.attacked,
            grantor: &env.grantor,
            ability_key: &env.ability_key,
            ability_face: &env.ability_face,
            acquired: &env.acquired,
            queue: CanonicalQueue(self),
            completion: self.completion()?,
        }
        .serialize(serializer)
    }
}

fn serialize_ability_index<S: serde::Serializer>(
    key: &Option<crate::state::ability::AbilityKey>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serde::Serialize::serialize(&key.map(|key| key.slot.index()), serializer)
}

fn is_no_player(seats: &[bool; 2]) -> bool {
    !seats.iter().any(|&seat| seat)
}
