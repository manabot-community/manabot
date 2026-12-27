//! Current stack and unfinished decisions, projected once from rules authority.
//! References link only to exact, visible incarnations.

#[cfg(test)]
use crate::state::permission::{PlayDuration, PlayTerms};

pub use crate::decision_view::{ClauseTarget, ManaOutput, VisibleReference};
use crate::decision_view::{
    DecisionProgram, DelayedProgram, OpeningSeat, OpeningStatus, PendingPrograms, WaitingEvent,
};

use crate::flow::decision::DecisionKind;
use crate::flow::decision_group::LibraryEnd as OrderedEnd;
use crate::state::ability::Actor;
#[cfg(test)]
use crate::state::ability::LibraryEnd;
use serde::{Deserialize, Serialize};

use crate::{
    agent::{
        action::{Action, AgentError},
        observation::KEYWORD_COUNT,
    },
    flow::{
        decision::{Decision, ResolutionRef, SuspendedResolution},
        game::{DivisionParent, Game, PendingChoice},
        payment::CostComponent,
        selection_sampling::VisibleObjects,
        trigger::{DelayedTrigger, DelayedTriggerEvent, PendingTrigger},
    },
    state::{
        ability::{
            DamageRecipientFilter, DelayedExpiry, DelayedFrequency, Effect, Per,
            PlayerControlDuration, Program, TriggerCarrier, TriggerCondition, TriggerRule,
            TriggerRuleBody, TriggerSubject,
        },
        bound_program::BoundProgram,
        game_object::{ObjectId, PlayerId, PublicId, Target},
        mana::ManaCost,
        stack_object::StackObject,
        zone::ZoneType,
    },
};

/// Stable continuation frame kinds used by the viewer projection.
pub(crate) mod kind {
    pub(crate) const SPELL: u8 = 1;
    pub(crate) const ACTIVATED_ABILITY: u8 = 2;
    pub(crate) const TRIGGERED_ABILITY: u8 = 3;
    pub(crate) const ANNOUNCEMENT: u8 = 4;
    pub(crate) const RESOLUTION: u8 = 5;
    pub(crate) const OBLIGATION: u8 = 6;
    pub(crate) const WAITING_TRIGGER: u8 = 7;
    pub(crate) const PLACING_TRIGGER: u8 = 8;
    pub(crate) const TRIGGER_PLACEMENT: u8 = 9;
    pub(crate) const DELAYED_TRIGGER: u8 = 10;
    pub(crate) const SCHEDULED_TURN: u8 = 11;
    pub(crate) const ADDITIONAL_COMBAT: u8 = 12;
    pub(crate) const PLAYER_CONTROL: u8 = 13;
    pub(crate) const DELEGATED_DECISION: u8 = 14;
    pub(crate) const OPENING: u8 = 15;
    pub(crate) const SKIPPED_TURN_ACTION: u8 = 16;
}

pub(crate) mod obligation {
    pub(crate) const PAYMENT: u8 = 1;
    pub(crate) const MANA_UPFRONT: u8 = 2;
    pub(crate) const CHOOSE_OBJECT: u8 = 4;
    pub(crate) const SCRY: u8 = 8;
    pub(crate) const DISCARD_FROM_REVEALED_HAND: u8 = 16;
    pub(crate) const EXILE_LINKED: u8 = 18;
    pub(crate) const DISTRIBUTE_COUNTERS: u8 = 19;
    pub(crate) const SURVEIL: u8 = 22;
    pub(crate) const ORDER_LIBRARY_BOTTOM: u8 = 23;
    // Retired code 26 means "choose a permanent to exile" in saved rows.
    pub(crate) const ORDER_LIBRARY_TOP: u8 = 27;
    pub(crate) const ASSIGN_COMBAT_DAMAGE: u8 = 32;
    pub(crate) const ORDER_SPELL_COPIES: u8 = 40;
    pub(crate) const ANNOUNCE_HYBRID: u8 = 41;
    pub(crate) const PROLIFERATE: u8 = 42;
    pub(crate) const EACH_PLAYER_MAY: u8 = 43;
    pub(crate) const ATTACH_ON_ENTRY: u8 = 44;
    /// A turn in an "each player chooses" walk (`SelectObjects` with a walk):
    /// what the chosen objects suffer (exile, sacrifice, keep) is the
    /// resolving effect's, not the code's.
    pub(crate) const EACH_PLAYER_CHOOSES: u8 = 45;
    pub const BEHOLD: u8 = 46;
    pub const CHOOSE_CONNIVER: u8 = 47;
    pub const VOTE: u8 = 48;
    pub const ORDER_GRAVEYARD: u8 = 49;
    pub const CHOOSE_ROOM_DOOR: u8 = 50;
    pub const ALLOCATE_REDIRECTION: u8 = 51;
}

pub(crate) mod opening {
    pub(crate) const KEEP_OR_MULLIGAN: u8 = 1;
    pub(crate) const KEPT: u8 = 2;
    pub(crate) const WAITING: u8 = 3;
    pub(crate) const BOTTOM: u8 = 4;
    pub(crate) const ENTRY: u8 = 5;
    pub(crate) const EXILE: u8 = 6;
    pub(crate) const COMPANION: u8 = 7;
}

/// Highest continuation kind a capture may carry.
pub const MAX_FRAME_KIND: u8 = kind::SKIPPED_TURN_ACTION;

/// Highest opening-hands code a capture may carry.
pub const MAX_OPENING_CODE: u8 = opening::COMPANION;

fn opening_frame(seat: usize, facts: OpeningSeat) -> ContinuationFrame {
    ContinuationFrame {
        kind: kind::OPENING,
        controller: seat,
        mode: Some(facts.mulligans),
        decision: match facts.status {
            OpeningStatus::ChoosingCompanion => opening::COMPANION,
            OpeningStatus::Deciding => opening::KEEP_OR_MULLIGAN,
            OpeningStatus::Kept => opening::KEPT,
            OpeningStatus::Waiting => opening::WAITING,
            OpeningStatus::Bottoming => opening::BOTTOM,
            OpeningStatus::Entering => opening::ENTRY,
            OpeningStatus::Exiling => opening::EXILE,
        },
        active_clause: facts.to_bottom,
        ..Default::default()
    }
}

/// A target's exact viewer reference. A stack entry carries its own ID;
/// its source remains available independently through the entry.
pub(crate) struct VisibleTarget<'a> {
    pub(crate) reference: VisibleReference,
    pub(crate) stack: Option<&'a StackObject>,
}

/// Public stack entries precede the viewer's private announcement/resolution
/// frames; public waiting delayed triggers follow them. Parent indices retain
/// interrupted payment relationships.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "python", pyo3::pyclass(get_all, frozen))]
#[serde(deny_unknown_fields)]
pub struct ContinuationFrame {
    /// Complete originating program when no catalog join can identify it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub program: Vec<(u16, i32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program_description: Option<String>,
    /// Effect execution tokens, a separate ordered occurrence from the source program.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effect_execution: Vec<(u16, i32)>,
    /// References in the order of their one-based slots in effect execution tokens.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effect_execution_references: Vec<VisibleReference>,
    /// Every retained fact as `name: value` text. Filled only by
    /// decision context and capture. Policy observations leave it absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect_execution_description: Option<String>,
    /// Plain-language pending work for the same viewer-safe Academy decision,
    /// filled with `effect_execution_description`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effect_execution_summary: Vec<String>,
    /// Viewer-safe exact subjects retained by a delayed ability, separate from event context.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remembered: Vec<VisibleReference>,
    /// Source's captured ability lender, retained after source departure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inherited_from: Option<VisibleReference>,
    /// The public attacker restriction of a scheduled/current extra combat.
    /// Its token is a fact; its readable form comes from the rules predicate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attackers: Option<String>,
    /// Amount actually dealt in the damage event that fired this trigger.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub trigger_damage: i32,
    /// Transform count captured for this ability's source (CR 701.27g).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub source_transforms: u32,
    /// 1 spell, 2 activated stack ability, 3 triggered stack ability,
    /// 4 announcement, 5 resolution, 6 obligation, 7 waiting trigger,
    /// 8 trigger being placed, 9 two-pass placement cursor, 10 waiting
    /// delayed trigger (CR 603.7; `decision` names its event, see
    /// [`delayed_event_code`]), 11 scheduled turn, 12 additional combat (decision: 1 when an extra main follows, 2 for consecutive combats after a main),
    /// 13 player control (context: controlled player, decision: 1 combat/2 turn, +4 when a pending control promises an extra turn after it,
    /// mode: 0 pending/1 active; creation order), 14 delegated decision
    /// (controller: chooser, context: player whose decision it is), 15 opening hands.
    pub kind: u8,
    /// Kind 6: the obligation's `decision_code`. Kinds 7 and 8: trigger
    /// ordering class (1 ordinary, 2 ability-triggered). Kind 9: placement
    /// group plus one. Kind 10: delayed event code. Zero otherwise.
    pub decision: u8,
    pub parent: Option<usize>,
    pub controller: usize,
    pub source: VisibleReference,
    pub mode: Option<usize>,
    pub ability: Option<usize>,
    pub kicked: bool,
    /// The printed spell an announcement casts, as `spell_profile_code`.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub spell_profile: u8,
    pub active_clause: Option<usize>,
    pub targets: Vec<ClauseTarget>,
    pub context: Option<VisibleReference>,
    pub sacrifice: Option<VisibleReference>,
    pub cost: Option<[u8; 7]>,
    pub hybrid: Vec<[u8; 2]>,
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub phyrexian: [u8; 5],
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub phyrexian_any: u8,
    /// Pips payable as any mana type (CR 609.4), included in cost[6].
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub any_mana: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_remaining: Option<UnfundedMana>,
    /// The payment has a purpose (a cast spell or an activation), so some
    /// spend-restricted mana may pay it. Named for the first restriction.
    pub lesson: bool,
    pub waterbend: bool,
    pub can_decline: bool,
    pub mana_outputs: Vec<ManaOutput>,
    pub resolutions_this_turn: u32,
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub triggering_amount: i32,
    /// The announced value of X (CR 107.3) of the spell or ability this frame
    /// casts, activates or resolves; zero when it has none.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub x: i32,
    /// Remaining division budget to distribute across the active clause's
    /// unassigned targets (CR 601.2d, 602.2b); zero outside `DivideAmount`.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub division_remaining: i32,
    /// Keywords a static grants this spell on the stack (a Lesson's lifelink),
    /// in `Keyword::ALL` order.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub granted_keywords: [bool; KEYWORD_COUNT],
    /// Waiting frequency: 1 once, 2 each match. Missing historical data is unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delayed_frequency: Option<u8>,
    /// A waiting delayed trigger that ends in this turn's cleanup step.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub this_turn: bool,
    /// A waiting delayed trigger that ends as its controller's next turn begins (CR 502.1).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub until_next_turn: bool,
    /// A waiting delayed trigger that ends at the end of its controller's next turn (CR 514.2).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub until_end_of_next_turn: bool,
}

/// A concrete payment's pips not covered by its payer's pool.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "python", pyo3::pyclass(get_all, frozen))]
#[serde(deny_unknown_fields)]
pub struct UnfundedMana {
    pub cost: [u8; 7],
    pub hybrid: Vec<[u8; 2]>,
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub phyrexian: [u8; 5],
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub phyrexian_any: u8,
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub any_mana: u8,
}

pub const MAX_DELAYED_EVENT_CODE: u8 = 11;

/// A waiting delayed trigger's event as its frame's `decision`: 1 the watched
/// object dies, 2 it dies or is exiled, 3 any creature dies, 4 the end
/// step, 5 its controller casts a matching spell, 6 upkeep,
/// 7 its controller's end step, 8 a `TriggerCondition` watcher, 9 its controller
/// taps a matching permanent for mana, 10 its controller's end step on their
/// next turn, 11 any player taps a matching permanent for mana. Frequency is
/// projected separately.
pub fn delayed_event_code(event: &DelayedTriggerEvent) -> u8 {
    waiting_event_code(WaitingEvent::of(event))
}

fn waiting_event_code(event: WaitingEvent) -> u8 {
    match event {
        WaitingEvent::Dies => 1,
        WaitingEvent::DiesOrExiled => 2,
        WaitingEvent::AnyCreatureDies => 3,
        WaitingEvent::EndStep => 4,
        WaitingEvent::YouCastSpell => 5,
        WaitingEvent::Upkeep => 6,
        WaitingEvent::YourEndStep => 7,
        WaitingEvent::Condition => 8,
        WaitingEvent::TapForMana => 9,
        WaitingEvent::YourNextEndStep => 10,
        WaitingEvent::AnyPlayerTapForMana => 11,
    }
}

/// A rules program as a frame shows it: its learning tokens and text, or
/// nothing for no instructions.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ProgramProjection {
    pub(crate) tokens: Vec<(u16, i32)>,
    pub(crate) description: Option<String>,
}

impl ProgramProjection {
    pub(crate) fn of(effects: &[crate::state::ability::Effect]) -> Self {
        if effects.is_empty() {
            return Self {
                tokens: Vec::new(),
                description: None,
            };
        }
        Self {
            tokens: crate::cards::tokens::rules_tokens(
                &effects,
                crate::cards::content_pack::default_content_pack(),
            )
            .expect("rules program tokens"),
            description: Some(super::ability_description::effects_description(effects)),
        }
    }
    pub(crate) fn of_trigger(body: &TriggerRuleBody) -> Self {
        if let (None, Program::Effects(effects)) = (&body.intervening_if, &body.program) {
            return Self::of(effects);
        }
        Self {
            tokens: crate::cards::tokens::rules_tokens(
                body,
                crate::cards::content_pack::default_content_pack(),
            )
            .expect("rules trigger program tokens"),
            description: Some(super::ability_description::trigger_body_description(body)),
        }
    }
}

/// The last captured effect program in this viewer's append-only frame list.
#[derive(Default)]
struct FramePrograms<'a> {
    previous: Option<(&'a [Effect], usize)>,
}

impl<'a> FramePrograms<'a> {
    fn write_trigger(
        &mut self,
        rule: TriggerRule<'a>,
        bound: Option<&'a BoundProgram>,
        frames: &[ContinuationFrame],
        next: &mut ContinuationFrame,
    ) {
        match (
            rule.intervening_if,
            bound.map(BoundProgram::segments),
            rule.program,
        ) {
            (None, Some([segment]), _) => self.write(segment.effects(), frames, next),
            (None, None, Program::Effects(effects)) => self.write(effects, frames, next),
            _ => {
                let projection = ProgramProjection::of_trigger(&rule.shown(bound));
                next.program = projection.tokens;
                next.program_description = projection.description;
            }
        }
    }

    fn write(
        &mut self,
        effects: &'a [Effect],
        frames: &[ContinuationFrame],
        next: &mut ContinuationFrame,
    ) {
        if effects.is_empty() {
            return;
        }
        if let Some((_, index)) = self.previous.filter(|(previous, _)| *previous == effects) {
            next.program = frames[index].program.clone();
            next.program_description = frames[index].program_description.clone();
        } else {
            next.program(effects);
            self.previous = Some((effects, frames.len()));
        }
    }
}

impl ContinuationFrame {
    fn program(&mut self, effects: &[crate::state::ability::Effect]) {
        let ProgramProjection {
            tokens,
            description,
        } = ProgramProjection::of(effects);
        self.program = tokens;
        self.program_description = description;
    }
    fn cost(&mut self, cost: &ManaCost) {
        self.cost = Some(cost.cost);
        self.phyrexian = cost.phyrexian;
        self.phyrexian_any = cost.phyrexian_any;
        self.any_mana = cost.any_mana;
        self.hybrid = hybrid_codes(cost);
        self.lesson = !cost.purpose.is_resolving();
    }
}

/// A cost's hybrid pips as color pairs; a monocolored hybrid pairs with
/// generic.
pub(crate) fn hybrid_codes(cost: &ManaCost) -> Vec<[u8; 2]> {
    cost.hybrid
        .iter()
        .map(|pair| pair.map(|color| color as u8))
        .chain(
            cost.monocolored_hybrid()
                .iter()
                .map(|&color| [crate::state::mana::Color::Generic as u8, color as u8]),
        )
        .collect()
}

/// The damage that fired a "whenever this deals damage" trigger, or zero for
/// any other trigger.
pub(crate) fn trigger_damage(event: TriggerCarrier<&TriggerCondition>, amount: i32) -> i32 {
    match event {
        TriggerCarrier::Condition(condition)
            if matches!(
                condition.leaf(),
                TriggerCondition::DealsDamage {
                    source: TriggerSubject::This,
                    to: DamageRecipientFilter::Any,
                    per: Per::Batch,
                    min_amount: None,
                    max_amount: None,
                    ..
                }
            ) =>
        {
            amount
        }
        _ => 0,
    }
}

impl<'a> VisibleObjects<'a> {
    pub(crate) fn frame_references(
        &self,
        effect: &crate::flow::decision::EffectFrame,
        parent: Option<&[VisibleReference]>,
    ) -> Vec<VisibleReference> {
        let mut remembered = Vec::with_capacity(effect.remembered.len());
        let suffix = effect.new_captures();
        if suffix.len() < effect.remembered.len() {
            remembered.extend_from_slice(parent.unwrap_or_default());
        }
        debug_assert_eq!(remembered.len() + suffix.len(), effect.remembered.len());
        remembered.extend(suffix.iter().map(|b| self.reference(b.object)));
        remembered
    }

    pub(crate) fn sees_printing(&self, object: ObjectId) -> bool {
        let reference = self.reference(object);
        // A face-up copy of a nameless permanent still has a physical printing.
        // A face-down permanent's public identity alone reveals no printing.
        reference.definition.is_some()
            || (reference.object.is_some() && !self.game.state[object].is_face_down())
    }

    pub(crate) fn reference(&self, object: ObjectId) -> VisibleReference {
        let (game, viewer) = (self.game, self.viewer);
        if game.state.live(object).is_none() {
            if let Some(card) = game.state.card_id(object).filter(|card| {
                let owner = game.state.cards[*card].owner;
                game.outside_game_card(owner, object).is_some()
                    && (owner == viewer || game.revealed_outside_game().contains(&object))
            }) {
                let card = &game.state.cards[card];
                return VisibleReference {
                    object: Some(card.public_id.0 as i32),
                    definition: Some(card.definition.0),
                    player: None,
                };
            }
            return VisibleReference {
                definition: game
                    .object_lki(object)
                    .and_then(|lki| lki.definition_id.catalog_id())
                    .map(|id| id.0),
                ..VisibleReference::default()
            };
        }
        let record = &game.state[object];
        let zone = game.state.zones.zone_of(object);
        // Ordinary visibility needs no walk of retained event batches. Only
        // otherwise hidden objects need the prospective-entry permission.
        let visible = matches!(
            zone,
            Some(ZoneType::Battlefield | ZoneType::Graveyard | ZoneType::Stack)
        ) || match zone {
            Some(ZoneType::Command) => game.command_visible(object, viewer),
            Some(ZoneType::Exile) => !self.hides_exiled_card(object),
            Some(ZoneType::Hand) => {
                game.shares_information(viewer, record.owner)
                    || self.opponent_hand().contains(&object)
            }
            Some(ZoneType::Library) => self.library(record.owner).binary_search(&object).is_ok(),
            _ => false,
        };
        if !visible && self.public().binary_search(&object).is_err() {
            return VisibleReference::default();
        }
        let permanent = game
            .state
            .permanent_of(object)
            .and_then(|id| game.state.permanents[id].as_ref());
        // A face-down spell is named by its stack entry, and only its
        // controller may look at the card (CR 708.4, 708.5).
        let spell = if record.is_face_down() {
            game.spell_on_stack(object)
        } else {
            None
        };
        VisibleReference {
            object: Some(
                permanent
                    .map(|p| p.id)
                    .or(spell.map(|spell| spell.id))
                    .unwrap_or(record.id)
                    .0 as i32,
            ),
            definition: permanent
                .map_or_else(
                    || match spell {
                        _ if zone == Some(ZoneType::Command) => {
                            record.retained_base().0.catalog_id()
                        }
                        Some(spell) if game.shares_information(viewer, spell.controller) => {
                            record.retained_base().0.catalog_id()
                        }
                        _ => record.definition_id.catalog_id(),
                    },
                    |p| game.observed_permanent_definition(viewer, p),
                )
                .map(|id| id.0),
            player: None,
        }
    }

    /// Use the observed object ID (including a face-down alias) for a visible focus row.
    pub(crate) fn focus_id(&self, object: ObjectId) -> Option<PublicId> {
        self.reference(object)
            .object
            .map(|_| self.game.observed_object_id(object))
    }

    /// A resolving ability keeps its stack row after its source leaves view (CR 113.7a).
    pub(crate) fn source_focus(&self, source: Option<ObjectId>) -> Option<PublicId> {
        source.and_then(|object| {
            self.focus_id(object)
                .or_else(|| self.game.resolving_abilities().next_back())
        })
    }

    pub(crate) fn object_reference(&self, object_id: ObjectId) -> VisibleReference {
        self.game
            .state
            .object(object_id)
            .map(|_| self.reference(object_id))
            .unwrap_or_default()
    }

    pub(crate) fn target(&self, target: Target) -> VisibleTarget<'a> {
        let game = self.game;
        let stack = if matches!(target, Target::StackSpell(_) | Target::StackAbility(_)) {
            game.stack_index_of(target)
                .map(|index| &game.state.stack_objects[index])
        } else {
            None
        };
        let reference = match target {
            Target::Player(player) => VisibleReference::player(player.0),
            // A departed permanent keeps its public definition (CR 603.10a).
            Target::Permanent(id) => match game.permanent_object(id) {
                Some(object) => self.reference(object),
                None => VisibleReference::definition(
                    game.departed_permanent_lki(id).map(|lki| lki.definition_id),
                ),
            },
            Target::StackSpell(_) | Target::StackAbility(_) => match stack {
                Some(entry) => VisibleReference {
                    object: Some(entry.id().0 as i32),
                    definition: entry
                        .source_definition_id()
                        .and_then(|id| id.catalog_id())
                        .map(|id| id.0),
                    player: None,
                },
                // A departed spell keeps its public definition (CR 608.2h).
                None => VisibleReference::definition(match target {
                    Target::StackSpell(object) => game
                        .state
                        .spell_lki
                        .get(&object)
                        .map(|spell| spell.definition_id),
                    _ => None,
                }),
            },
            Target::GraveyardCard(object) => self.reference(object),
            Target::ExiledCard(object) => game
                .state
                .discarded_card_now(object)
                .map(|current| self.reference(current))
                .unwrap_or_default(),
        };
        VisibleTarget { reference, stack }
    }
}

impl Game {
    fn project_payment_cost(
        &self,
        frame: &mut ContinuationFrame,
        payer: PlayerId,
        cost: &ManaCost,
    ) {
        frame.cost(cost);
        let remaining = self.unfunded_mana(payer, cost);
        frame.mana_remaining = Some(UnfundedMana {
            cost: remaining.cost,
            phyrexian: remaining.phyrexian,
            phyrexian_any: remaining.phyrexian_any,
            any_mana: remaining.any_mana,
            hybrid: hybrid_codes(&remaining),
        });
    }

    /// Whether retained inputs can recover an activation from catalog joins.
    /// Execution always consumes the captured effects, regardless of this answer.
    pub(crate) fn activation_catalog_program(
        &self,
        object: ObjectId,
        face: crate::state::card::CardDefId,
        inherited: Option<crate::state::card::CardDefId>,
        index: usize,
        grant: Option<crate::state::card::AbilityGrant>,
        effects: &crate::state::ability::Program,
    ) -> bool {
        let definition = if let Some(attachment) = grant.and_then(|grant| grant.attachment) {
            self.state
                .object(attachment.grantor)
                .ok()
                .and_then(|source| source.attached_grants().nth(attachment.index))
        } else {
            self.source_face(object, face).and_then(|source| {
                source.activated_abilities.get(index).or_else(|| {
                    crate::cards::content_pack::default_content_pack()
                        .definition(inherited?)?
                        .activated_abilities
                        .get(index.checked_sub(source.activated_abilities.len())?)
                })
            })
        };
        definition.is_some_and(|definition| &definition.effects == effects)
    }

    pub(crate) fn command_visible(&self, object: ObjectId, viewer: PlayerId) -> bool {
        let record = &self.state[object];
        !record.is_face_down() || record.owner == viewer
            // CR 702.106e reveals the choice without turning the card face up.
            || (self.is_game_over() && self.state.format.as_ref().is_none_or(|rules| rules.reveal_command_at_end)
                && record.is_conspiracy_card())
    }

    pub(crate) fn visible_reference(&self, object: ObjectId, viewer: PlayerId) -> VisibleReference {
        self.visible_objects(viewer).reference(object)
    }

    pub(crate) fn object_reference(&self, object: ObjectId, viewer: PlayerId) -> VisibleReference {
        self.visible_objects(viewer).object_reference(object)
    }

    pub(crate) fn sees_printing(&self, object: ObjectId, viewer: PlayerId) -> bool {
        self.visible_objects(viewer).sees_printing(object)
    }

    pub(crate) fn target_reference(&self, target: Target, viewer: PlayerId) -> VisibleReference {
        self.visible_target(target, viewer).reference
    }

    pub(crate) fn visible_target(&self, target: Target, viewer: PlayerId) -> VisibleTarget<'_> {
        self.visible_objects(viewer).target(target)
    }

    /// The native observation owns the result. Nonacting viewers receive only
    /// public stack facts, never another player's announced private choices.
    pub fn continuation_frames(&self, viewer: PlayerId) -> Vec<ContinuationFrame> {
        self.build_continuation_frames(viewer, false)
    }

    pub fn public_schedule(&self) -> crate::experience::ScheduleView {
        let turn = &self.state.turn;
        let actions = turn
            .skipped_turn_actions()
            .iter()
            .filter_map(|action| {
                let id = self.state.permanent_of(action.source)?;
                let permanent = self.state.permanents[id].as_ref()?;
                Some(crate::experience::SkippedTurnActionView {
                    player_index: action.controller.0 as u32,
                    source_id: permanent.id.0,
                    description: super::ability_description::effects_description(&action.effects),
                })
            })
            .collect();
        turn.schedule_with_actions(actions)
    }

    pub(crate) fn build_continuation_frames(
        &self,
        viewer: PlayerId,
        text: bool,
    ) -> Vec<ContinuationFrame> {
        self.try_build_continuation_frames(viewer, text, &self.pending_programs(viewer))
            .expect("valid continuation state")
    }

    pub(crate) fn try_build_continuation_frames(
        &self,
        viewer: PlayerId,
        text: bool,
        pending: &PendingPrograms,
    ) -> Result<Vec<ContinuationFrame>, AgentError> {
        let skipped_actions = self.state.turn.skipped_turn_actions();
        let mut frames = Vec::with_capacity(
            skipped_actions.len()
                + pending.stack.len()
                + pending.delayed.len()
                + pending.offered_triggers.len()
                + usize::from(!pending.offered_triggers.is_empty()),
        );
        let mut programs = FramePrograms::default();
        if let Some(seats) = pending.opening {
            frames.extend(
                (0..)
                    .zip(seats)
                    .map(|(seat, facts)| opening_frame(seat, facts)),
            );
        }
        for (object, program) in self
            .state
            .stack_objects
            .iter()
            .rev()
            .zip(pending.stack.iter().cloned())
        {
            frames.push(self.stack_frame(object, program, &frames, &mut programs));
        }
        if self.action_space().and_then(|s| s.player) == Some(viewer) && !self.is_game_over() {
            self.append_private_frames(viewer, &mut frames, &mut programs)?;
        }
        frames.extend(
            self.state
                .delayed_triggers
                .iter()
                .zip(pending.delayed.iter().cloned())
                .map(|(trigger, waiting)| self.delayed_trigger_frame(trigger, waiting)),
        );
        frames.extend(skipped_actions.iter().enumerate().map(|(index, action)| {
            let program = ProgramProjection::of(&action.effects);
            ContinuationFrame {
                kind: kind::SKIPPED_TURN_ACTION,
                controller: action.controller.0,
                source: self.object_reference(action.source, viewer),
                mode: Some(index),
                program: program.tokens,
                program_description: program.description,
                ..Default::default()
            }
        }));
        // Mode is the ordinal, not a raw object identity. An extra turn's
        // program is what its creator arranged for that turn.
        frames.extend(pending.turns.iter().enumerate().map(|(index, turn)| {
            let program = ProgramProjection::of(&turn.during);
            ContinuationFrame {
                kind: kind::SCHEDULED_TURN,
                controller: turn.player.0,
                mode: Some(index),
                program: program.tokens,
                program_description: program.description,
                ..Default::default()
            }
        }));
        frames.extend(pending.combats.iter().map(|combat| ContinuationFrame {
            kind: kind::ADDITIONAL_COMBAT,
            controller: self.active_player().0,
            decision: u8::from(combat.followed_by_main) | u8::from(combat.after_main) << 1,
            mode: Some(combat.ordinal),
            attackers: combat.attackers.as_ref().map(|attackers| {
                super::ability_description::predicate_description(attackers, "creatures")
            }),
            ..Default::default()
        }));
        frames.extend(pending.controls.iter().map(|control| ContinuationFrame {
            kind: kind::PLAYER_CONTROL,
            controller: control.controller.0,
            context: Some(VisibleReference::player(control.player.0)),
            decision: match control.duration {
                PlayerControlDuration::NextCombat => 1,
                PlayerControlDuration::NextTurn => 2,
            } | u8::from(control.extra_turn_after) << 2,
            mode: Some(usize::from(control.active)),
            ..Default::default()
        }));
        if let Some(delegation) = pending.delegation {
            frames.push(ContinuationFrame {
                kind: kind::DELEGATED_DECISION,
                controller: delegation.chooser.0,
                context: Some(VisibleReference::player(delegation.player.0)),
                ..Default::default()
            });
        }
        self.project_effect_execution(viewer, &mut frames, text)?;
        Ok(frames)
    }

    fn delayed_trigger_frame(
        &self,
        trigger: &DelayedTrigger,
        waiting: DelayedProgram,
    ) -> ContinuationFrame {
        let mut frame = self.program_frame(waiting.program);
        frame.kind = kind::DELAYED_TRIGGER;
        frame.decision = waiting_event_code(waiting.event);
        frame.delayed_frequency = Some(match waiting.frequency {
            DelayedFrequency::Once => 1,
            DelayedFrequency::EachMatch => 2,
        });
        frame.this_turn = waiting.expiry == DelayedExpiry::ThisTurn;
        frame.until_next_turn = waiting.expiry == DelayedExpiry::UntilYourNextTurn;
        frame.until_end_of_next_turn = waiting.expiry == DelayedExpiry::UntilEndOfYourNextTurn;
        let program = trigger.effects.projection();
        frame.program = program.tokens.clone();
        frame.program_description = program.description.clone();
        if let DelayedTriggerEvent::Whenever(condition) = &trigger.event {
            if let (TriggerCondition::DealsDamage { .. }, Some(body)) =
                (condition.as_ref(), &mut frame.program_description)
            {
                let event = super::ability_description::condition_description(condition, "");
                *body = format!("{event}, {body}");
            }
        }
        if let Some((who, predicate)) = trigger.is_mana_trigger() {
            let mut predicate_program = crate::cards::tokens::rules_tokens(
                predicate,
                crate::cards::content_pack::default_content_pack(),
            )
            .expect("delayed mana trigger predicate");
            predicate_program.append(&mut frame.program);
            frame.program = predicate_program;
            if let Some(description) = &mut frame.program_description {
                let permanent = super::ability_description::with_indefinite_article(
                    &super::ability_description::predicate_description(predicate, "permanent"),
                );
                let who = match who {
                    Actor::You => "you tap",
                    Actor::Opponent => "an opponent taps",
                    Actor::AnyPlayer => "a player taps",
                };
                *description = format!("Whenever {who} {permanent} for mana, {description}");
            }
        }
        frame
    }

    pub(crate) fn remembered_references(
        &self,
        objects: &[crate::state::binding::ObjectBinding],
        viewer: PlayerId,
    ) -> Vec<VisibleReference> {
        let visible = self.visible_objects(viewer);
        objects
            .iter()
            .map(|binding| visible.reference(binding.object))
            .collect()
    }

    pub(crate) fn viewer_pending_triggers(
        &self,
        viewer: PlayerId,
    ) -> impl Iterator<Item = &PendingTrigger> {
        self.state
            .trigger_placement
            .iter()
            .flat_map(move |placement| {
                // CR 115.4: the chooser can be someone other than the trigger's
                // controller. Only the trigger being placed follows that choice.
                let waiting = placement
                    .remaining
                    .iter()
                    .filter(move |trigger| self.decision_controller(trigger.controller) == viewer);
                let placing = placement.placing.iter().filter(move |_| {
                    self.action_space().and_then(|space| space.player) == Some(viewer)
                });
                waiting.chain(placing)
            })
    }

    /// The acting viewer's announcement, resolution and placement frames.
    fn append_private_frames<'a>(
        &'a self,
        viewer: PlayerId,
        frames: &mut Vec<ContinuationFrame>,
        programs: &mut FramePrograms<'a>,
    ) -> Result<(), AgentError> {
        let mut parent = None;
        if let Some(caller) = &self.state.cast_caller {
            self.append_suspended_frames(caller, viewer, frames, programs, None);
            parent = frames.len().checked_sub(1);
        }
        if let Some(pending) = &self.pending_choice {
            let mut announcement = self.announcement_frame(pending, viewer)?;
            announcement.parent = parent;
            frames.push(announcement);
            parent = frames.len().checked_sub(1);
        }
        if let Some(suspended) = &self.state.suspended_decision {
            self.append_suspended_frames(suspended, viewer, frames, programs, parent);
        }
        if let Some(placement) = &self.state.trigger_placement {
            let parent = frames.len();
            frames.push(ContinuationFrame {
                kind: kind::TRIGGER_PLACEMENT,
                decision: placement.group + 1,
                controller: placement.controller().0,
                ..ContinuationFrame::default()
            });
            for trigger in self.viewer_pending_triggers(viewer) {
                let placing = placement
                    .placing
                    .as_ref()
                    .is_some_and(|placing| placing.id == trigger.id);
                let mut frame = self.program_frame(self.trigger_program(trigger, viewer));
                frame.kind = if placing {
                    kind::PLACING_TRIGGER
                } else {
                    kind::WAITING_TRIGGER
                };
                frame.parent = Some(parent);
                frame.decision = match trigger.ordering_class {
                    crate::flow::trigger::TriggerOrderingClass::Ordinary => 1,
                    crate::flow::trigger::TriggerOrderingClass::AbilityTriggered => 2,
                };
                if placing
                    && matches!(
                        &self.pending_choice,
                        Some(PendingChoice::DivideAmount { parent, .. })
                            if matches!(parent.as_ref(), DivisionParent::Trigger { .. })
                    )
                {
                    // The placement frame keeps its end-of-clauses marker
                    // during division. The announcement frame carries each target's clause.
                    frame.active_clause = Some(trigger.bound.clause_count());
                }
                if let Some(rule) = self.pending_trigger_program(trigger) {
                    programs.write_trigger(
                        rule,
                        trigger.modes_chosen.then_some(&trigger.bound),
                        frames,
                        &mut frame,
                    );
                }
                frames.push(frame);
            }
        }
        Ok(())
    }

    /// CR 603.3b. flush_triggers offers a subsequence of the placement batch.
    /// Every visible waiting trigger takes a frame, even in a later APNAP group.
    pub(crate) fn actions_with_trigger_frames<'a>(
        &'a self,
        viewer: PlayerId,
        actions: &'a [Action],
    ) -> impl Iterator<Item = (&'a Action, Option<(&'a PendingTrigger, usize)>)> {
        let base = self.state.stack_objects.len() + usize::from(self.pending_choice.is_some()) + 1;
        let mut triggers = self.viewer_pending_triggers(viewer).enumerate();
        actions.iter().map(move |action| {
            let trigger = match action {
                Action::ChooseTrigger { trigger_id, .. } => triggers
                    .find(|(_, trigger)| trigger.id == *trigger_id)
                    .map(|(index, trigger)| (trigger, base + index)),
                _ => None,
            };
            (action, trigger)
        })
    }

    fn stack_frame<'a>(
        &self,
        object: &'a StackObject,
        mut program: DecisionProgram,
        frames: &[ContinuationFrame],
        programs: &mut FramePrograms<'a>,
    ) -> ContinuationFrame {
        let chosen_modes = std::mem::take(&mut program.chosen_modes);
        let mut frame = self.program_frame(program);
        match object {
            StackObject::Spell(spell) => {
                frame.kind = kind::SPELL;
                if !chosen_modes.is_empty() || spell.announced_costs.spliced().next().is_some() {
                    frame.program(&spell.bound.displayed());
                }
            }
            StackObject::ActivatedAbility(ability) => {
                frame.kind = kind::ACTIVATED_ABILITY;
                if ability.program || !chosen_modes.is_empty() {
                    match ability.bound.displayed() {
                        std::borrow::Cow::Borrowed(body) => {
                            programs.write(body, frames, &mut frame)
                        }
                        std::borrow::Cow::Owned(body) => frame.program(&body),
                    }
                }
            }
            StackObject::TriggeredAbility(ability) => {
                frame.kind = kind::TRIGGERED_ABILITY;
                if let Some(rule) = crate::flow::resolution::stacked_trigger_program(ability) {
                    programs.write_trigger(rule, Some(&ability.bound), frames, &mut frame);
                }
            }
        }
        frame
    }

    fn program_frame(&self, program: DecisionProgram) -> ContinuationFrame {
        let mut frame = ContinuationFrame {
            controller: program.controller.0,
            source: program.source,
            mode: program.picks_owed.or(program.mode),
            ability: program.ability,
            inherited_from: program.inherited_from.map(|id| VisibleReference {
                definition: Some(id),
                ..Default::default()
            }),
            kicked: program.kicked,
            spell_profile: program.spell_profile,
            x: program.x,
            active_clause: program.active_clause,
            targets: program.targets,
            context: program.context,
            remembered: program.remembered,
            source_transforms: program.source_transforms,
            resolutions_this_turn: program.resolutions_this_turn,
            triggering_amount: program.triggering_amount,
            trigger_damage: program.trigger_damage,
            sacrifice: program.sacrifice,
            granted_keywords: program.granted_keywords,
            ..ContinuationFrame::default()
        };
        if let Some(mana) = &program.mana {
            match mana.payer {
                Some(payer) => self.project_payment_cost(&mut frame, payer, &mana.cost),
                None => frame.cost(&mana.cost),
            }
        }
        frame
    }

    fn announcement_frame(
        &self,
        pending: &PendingChoice,
        viewer: PlayerId,
    ) -> Result<ContinuationFrame, AgentError> {
        let mut program = self.announced_program(pending, viewer)?;
        let chosen_modes = std::mem::take(&mut program.chosen_modes);
        let mut frame = self.program_frame(program);
        frame.kind = kind::ANNOUNCEMENT;
        // Several modes need the selected instructions, just as on the stack.
        match pending {
            PendingChoice::Pay { payment, .. } => match payment.owed.first() {
                Some(CostComponent::Mana { .. } | CostComponent::TapPays { .. }) => {
                    frame.waterbend = payment.waterbends();
                }
                Some(CostComponent::Behold { .. }) => frame.decision = obligation::BEHOLD,
                _ => {}
            },
            PendingChoice::DivideAmount {
                slots,
                next,
                remaining,
                parent,
                ..
            } => {
                frame.division_remaining = *remaining;
                frame.context = parent
                    .chosen()
                    .get(slots[*next])
                    .map(|t| self.target_reference(*t, viewer));
            }
            PendingChoice::AnnounceHybrid { .. } | PendingChoice::ActivationHybrid { .. } => {
                frame.decision = obligation::ANNOUNCE_HYBRID;
            }
            _ => {}
        }
        if let PendingChoice::SpellMode {
            object,
            cast,
            chosen_modes: live,
            ..
        } = pending
        {
            // The announced spell binds nothing until casting finishes.
            if !live.is_empty() {
                let face = cast.spell(&self.state[*object]);
                frame.program(&face.spell_effects.selected(live));
            }
        } else if let Some((object, cast)) = self.pending_spell_cast() {
            if !chosen_modes.is_empty() || cast.announced_costs.spliced().next().is_some() {
                frame.program(&self.announced_spell(object)?.bound.displayed());
            }
        } else if !chosen_modes.is_empty() {
            if let Some(activation) = pending.activation_program() {
                frame.program(&activation.selected(&chosen_modes));
            }
        }
        Ok(frame)
    }

    fn append_suspended_frames<'a>(
        &self,
        suspended: &'a SuspendedResolution,
        viewer: PlayerId,
        frames: &mut Vec<ContinuationFrame>,
        programs: &mut FramePrograms<'a>,
        mut parent: Option<usize>,
    ) {
        let visible = self.visible_objects(viewer);
        for part in suspended.continuation() {
            let mut frame = match part {
                ResolutionRef::Frame(effect) => {
                    let remembered = visible
                        .frame_references(effect, parent.map(|i| frames[i].remembered.as_slice()));
                    let mut frame =
                        self.program_frame(self.effect_program(effect, viewer, remembered));
                    frame.kind = kind::RESOLUTION;
                    programs.write(&effect.program, frames, &mut frame);
                    frame
                }
                ResolutionRef::Decision(decision) => {
                    let mut frame = self.resolution_decision_frame(decision, viewer);
                    // A vote has no source of its own; it is the resolving spell's.
                    if matches!(decision, Decision::Vote { .. }) {
                        if let Some(parent) = parent {
                            frame.source = frames[parent].source.clone();
                        }
                    }
                    frame
                }
            };
            frame.parent = parent;
            frames.push(frame);
            parent = Some(frames.len() - 1);
        }
    }

    fn resolution_decision_frame(
        &self,
        decision: &Decision,
        viewer: PlayerId,
    ) -> ContinuationFrame {
        let suspended = self.suspended_decision(decision, viewer);
        let mut frame = ContinuationFrame {
            kind: kind::OBLIGATION,
            decision: obligation_code(suspended.kind, suspended.each_player, suspended.ordered_end),
            controller: suspended.player.0,
            source: suspended.source,
            context: suspended.context,
            ability: suspended.ability,
            mode: suspended.count,
            can_decline: suspended.can_decline,
            waterbend: suspended.waterbend,
            mana_outputs: suspended.mana_outputs,
            ..ContinuationFrame::default()
        };
        if let Some(cost) = &suspended.cost {
            self.project_payment_cost(&mut frame, suspended.player, cost);
        }
        frame
    }
}

/// Highest obligation code `decision_code` assigns. Captured continuation
/// frames are validated against it; raise it with each new code.
pub const MAX_DECISION_CODE: u8 = obligation::ALLOCATE_REDIRECTION;

/// A suspended obligation's stable code in `ContinuationFrame::decision`
/// (1..=`MAX_DECISION_CODE`). Codes are part of retained captures: append
/// new ones, never renumber.
pub fn decision_code(decision: &Decision) -> u8 {
    let ordered_end = match decision {
        Decision::OrderLibrary { end, .. } => Some(OrderedEnd::from(*end)),
        _ => None,
    };
    obligation_code(decision.kind(), decision.walks_each_player(), ordered_end)
}

fn obligation_code(kind: DecisionKind, each_player: bool, ordered_end: Option<OrderedEnd>) -> u8 {
    use DecisionKind as Kind;
    match kind {
        Kind::AssignCombatDamage => obligation::ASSIGN_COMBAT_DAMAGE,
        Kind::ChooseConniver => obligation::CHOOSE_CONNIVER,
        Kind::OrderMeldedCards => 34,
        Kind::OrderEntryChoices => 35,
        Kind::PartitionPiles => 37,
        Kind::ChoosePile => 38,
        Kind::ChooseEntryValue => 36,
        Kind::OrderReplacement => 29,
        Kind::EnterAttacking => 39,
        Kind::Behold => obligation::BEHOLD,
        Kind::Proliferate => obligation::PROLIFERATE,
        Kind::Vote => obligation::VOTE,
        Kind::EachPlayerMay => obligation::EACH_PLAYER_MAY,
        Kind::AttachOnEntry => obligation::ATTACH_ON_ENTRY,
        Kind::EnterAsCopy => 30,
        Kind::ChoosePaymentX => 24,
        Kind::SearchNamed => 25,
        Kind::Payment => obligation::PAYMENT,
        Kind::ManaUpfront => obligation::MANA_UPFRONT,
        Kind::ManaChoice => 3,
        Kind::ManaSpend => 31,
        Kind::ChooseObject => obligation::CHOOSE_OBJECT,
        Kind::SelectObjects if each_player => obligation::EACH_PLAYER_CHOOSES,
        Kind::SelectObjects => 28,
        Kind::Scry => obligation::SCRY,
        Kind::ChooseOption | Kind::NameCard => 10,
        Kind::Learn => 11,
        Kind::Discard => 12,
        Kind::LegendRule => 13,
        Kind::OpponentSplitsRevealed => 15,
        Kind::DiscardFromRevealedHand => obligation::DISCARD_FROM_REVEALED_HAND,
        Kind::CastDuringResolution => 17,
        Kind::ExileLinked => obligation::EXILE_LINKED,
        Kind::DistributeCounters => obligation::DISTRIBUTE_COUNTERS,
        Kind::Retarget => 21,
        Kind::ManifestDread => 33,
        Kind::Surveil => obligation::SURVEIL,
        Kind::OrderLibrary => match ordered_end {
            Some(OrderedEnd::Top) => obligation::ORDER_LIBRARY_TOP,
            _ => obligation::ORDER_LIBRARY_BOTTOM,
        },
        Kind::OrderGraveyard => obligation::ORDER_GRAVEYARD,
        Kind::ChooseRoomDoor => obligation::CHOOSE_ROOM_DOOR,
        Kind::AllocateRedirection => obligation::ALLOCATE_REDIRECTION,
        Kind::OrderSpellCopies => obligation::ORDER_SPELL_COPIES,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::decision::ManaProduction;
    use crate::{
        flow::decision::{EffectFrame, SpendCompletion},
        state::payment::How,
        state::permission::PlayCost,
    };

    #[test]
    fn trigger_rows_preserve_context_conditions_and_chosen_modes() {
        use std::sync::Arc;

        use crate::state::ability::{Condition, InlineTrigger, Modes};

        let gain = InlineTrigger::new(TriggerCarrier::Delayed, vec![Effect::gain_life(1)]);
        let other = InlineTrigger::new(TriggerCarrier::Delayed, vec![Effect::gain_life(2)]);
        let mut conditional = other.clone();
        conditional.body.intervening_if = Some(Condition::YourTurn);
        let modal = InlineTrigger::new(
            TriggerCarrier::Delayed,
            Program::Modes(Box::new(Modes {
                modes: vec![vec![Effect::gain_life(3)], vec![Effect::gain_life(4)]],
                ..Default::default()
            })),
        );
        let gain = Arc::new(gain);
        let modal = Arc::new(modal);
        let bound_gain = BoundProgram::inline_trigger(&gain, &[]).unwrap();
        let bound_modal = BoundProgram::inline_trigger(&modal, &[1]).unwrap();
        let no_modes = BoundProgram::inline_trigger(&modal, &[]).unwrap();
        let rows = [
            (gain.rule(), None),
            (gain.rule(), Some(&bound_gain)),
            (other.rule(), None),
            (conditional.rule(), None),
            (modal.rule(), None),
            (modal.rule(), Some(&bound_modal)),
            (modal.rule(), Some(&no_modes)),
        ];
        let mut programs = FramePrograms::default();
        let mut frames = Vec::new();
        for (index, (rule, bound)) in rows.into_iter().enumerate() {
            let mut frame = ContinuationFrame {
                triggering_amount: index as i32,
                ..Default::default()
            };
            programs.write_trigger(rule, bound, &frames, &mut frame);
            let expected = ProgramProjection::of_trigger(&rule.shown(bound));
            assert_eq!(frame.program, expected.tokens);
            assert_eq!(frame.program_description, expected.description);
            assert_eq!(frame.triggering_amount, index as i32);
            frames.push(frame);
        }
    }

    #[test]
    fn nested_resolution_rows_keep_their_own_program_and_context() {
        use crate::state::player::PlayerConfig;

        let players =
            ["a", "b"].map(|name| PlayerConfig::new(name, [("Forest".into(), 40)].into()));
        let mut game = Game::new(Vec::from(players), 23, false);
        game.keep_opening_hands();
        let actor = game.agent_player();
        let gain = vec![Effect::gain_life(1)];
        let programs = [gain.clone(), gain, vec![Effect::gain_life(2)], vec![]];
        let mut frame = EffectFrame::new(actor, vec![]);
        frame.program = programs[0].clone();
        for (index, program) in programs.iter().enumerate().skip(1) {
            frame.choose_value_scope(vec![]);
            frame.program = program.clone();
            frame.x = index as i32;
        }
        game.continue_resolution(
            frame,
            Some(Decision::ChoosePaymentX {
                player: actor,
                unit: None,
                if_declined: Vec::new(),
                min: 0,
                max: None,
                if_paid: vec![],
            }),
        );

        let frames = game.continuation_frames(actor);
        assert_eq!(frames.len(), programs.len() + 1);
        for (index, (row, program)) in frames.iter().zip(programs).enumerate() {
            let expected = ProgramProjection::of(&program);
            assert_eq!(row.kind, kind::RESOLUTION);
            assert_eq!(row.parent, index.checked_sub(1));
            assert_eq!(row.x, index as i32);
            assert_eq!(row.program, expected.tokens);
            assert_eq!(row.program_description, expected.description);
        }
        assert_eq!(frames.last().unwrap().parent, Some(frames.len() - 2));
        assert!(game.continuation_frames(game.next_player(actor)).is_empty());
    }

    #[test]
    fn face_down_spell_reference_uses_stack_alias_for_both_viewers() {
        use crate::{
            flow::game::CastChoices,
            state::{card::SpellProfile, player::PlayerConfig},
        };

        let players = ["a", "b"].map(|name| {
            PlayerConfig::new(
                name,
                [("Grim Haruspex".into(), 20), ("Forest".into(), 20)].into(),
            )
        });
        let mut game = Game::new(Vec::from(players), 23, false);
        game.keep_opening_hands();
        let controller = PlayerId(0);
        let permanent = game
            .scenario_force_battlefield(controller, "Forest", true)
            .unwrap();
        let forest = game.permanent_object(permanent).unwrap();
        let before = game.visible_reference(forest, controller);
        game.scenario_clear_hand(controller);
        game.scenario_force_card_in_hand(controller, "Grim Haruspex")
            .unwrap();
        let card = game.state.zones.zone_objects(ZoneType::Hand, controller)[0];
        let definition = game.state[card].definition_id.0;
        let (spell, _) = game
            .announce_spell_on_stack(
                controller,
                card,
                CastChoices {
                    profile: SpellProfile::FaceDown,
                    ..Default::default()
                },
            )
            .unwrap();
        let alias = game.spell_on_stack(spell).unwrap().id.0 as i32;
        for viewer in [controller, game.next_player(controller)] {
            assert_eq!(game.visible_reference(forest, viewer), before);
            let reference = game.visible_reference(spell, viewer);
            assert_eq!(reference.object, Some(alias));
            assert_eq!(
                reference.definition,
                (viewer == controller).then_some(definition)
            );
        }
    }

    #[test]
    fn departed_sources_and_stack_targets_never_follow_new_incarnations() {
        use crate::state::player::PlayerConfig;
        let deck = [("Forest".into(), 20), ("Gray Ogre".into(), 20)].into();
        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", deck),
                PlayerConfig::new("b", [("Forest".into(), 40)].into()),
            ],
            23,
            false,
        );
        let permanent = game
            .scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
            .unwrap();
        let reference = game.permanent_object(permanent).unwrap();
        assert!(game
            .visible_reference(reference, PlayerId(0))
            .object
            .is_some());
        let object_id = game.move_object(reference, ZoneType::Hand);
        assert!(game
            .visible_reference(reference, PlayerId(0))
            .object
            .is_none());
        assert!(game
            .target_reference(Target::StackSpell(object_id), PlayerId(0))
            .object
            .is_none());
        assert!(game
            .object_reference(object_id, PlayerId(1))
            .object
            .is_none());
    }

    #[test]
    fn mana_output_is_a_child_of_the_payment_it_interrupts() {
        use crate::{
            flow::payment::PaymentProgress,
            state::{mana::Mana, player::PlayerConfig},
        };
        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", [("Forest".into(), 40)].into()),
                PlayerConfig::new("b", [("Forest".into(), 40)].into()),
            ],
            23,
            false,
        );
        game.keep_opening_hands();
        let actor = game.agent_player();
        game.suspend_rule_decision(Decision::ManaChoice {
            player: actor,
            choices: vec![Mana::parse("U")],
            production: ManaProduction::Output {
                source: None,
                tapped: None,
                then: vec![],
            },
            resume: Some(Box::new(Decision::Payment(PaymentProgress::new(
                actor,
                CostComponent::resolving(&crate::state::ability::PaymentCost::waterbend(2)),
                vec![],
                vec![],
            )))),
        });
        let frames = game.continuation_frames(actor);
        assert_eq!(frames.len(), 3);
        assert_eq!(frames[1].decision, 1);
        assert_eq!(frames[1].cost.unwrap()[6], 2);
        assert_eq!(frames[1].parent, Some(0));
        assert_eq!(frames[2].decision, 3);
        assert_eq!(frames[2].parent, Some(1));
        assert_eq!(frames[2].mana_outputs[0].mana, [0, 1, 0, 0, 0, 0]);
    }

    #[test]
    fn every_decision_code_is_within_the_validated_bound() {
        use crate::{
            flow::{
                decision::{CastOffer, OfferedCards},
                payment::PaymentProgress,
            },
            state::{game_object::PermanentId, permanent::CounterKind, predicate::CardPredicate},
        };
        let player = PlayerId(0);
        let game = Game::new(
            vec![
                crate::state::player::PlayerConfig::new("a", [("Forest".into(), 40)].into()),
                crate::state::player::PlayerConfig::new("b", [("Forest".into(), 40)].into()),
            ],
            23,
            false,
        );
        let predicate = CardPredicate::default();
        // One value per variant. `decision_code`'s exhaustive match makes a
        // new variant fail to compile until it has a code; add it here too.
        let question = crate::flow::proposed_event::EntryQuestion {
            object: game.state.zones.latest().next(),
            kind: crate::state::card::ValueChoiceKind::Color,
        };
        let decisions = [
            Decision::Behold(PaymentProgress::new(player, vec![], vec![], vec![])),
            Decision::Proliferate {
                player,
                candidates: vec![],
                chosen: vec![],
            },
            Decision::Vote {
                player,
                candidates: vec![],
                votes: vec![],
                waiting: vec![],
                effects: vec![],
            },
            Decision::EachPlayerMay {
                player,
                accepting: vec![],
                effects: vec![],
            },
            Decision::AttachOnEntry {
                player,
                aura: question.object.unwrap(),
                candidates: vec![],
            },
            Decision::OrderEntryChoices {
                player,
                questions: Vec::new(),
            },
            Decision::ChooseEntryValue {
                player,
                question,
                scope: crate::cards::names::NameScope {
                    start: 0,
                    end: 5,
                    filter: crate::state::card::NameFilter::Any,
                },
                bid: None,
            },
            Decision::ChooseConniver {
                count: 1,
                player,
                candidates: Vec::new(),
                others: Vec::new(),
            },
            Decision::OrderMeldedCards {
                player,
                cards: [game.state.players[0].deck[0], game.state.players[0].deck[1]],
            },
            Decision::ManaSpend {
                player,
                cost: ManaCost::default(),
                spent: Default::default(),
                completion: Box::new(SpendCompletion::Foretell(game.state.players[0].deck[0])),
            },
            Decision::AssignCombatDamage {
                player,
                attacker: game.state.object_of(game.state.players[0].deck[0]),
                blocker: Some(game.state.object_of(game.state.players[1].deck[0])),
                minimum: 2,
                remaining: 5,
                last: true,
                pass: crate::flow::game::CombatDamagePass::Normal,
                assigned: Vec::new(),
            },
            Decision::OrderReplacement {
                player: PlayerId(0),
                candidates: Vec::new(),
            },
            Decision::AllocateRedirection(Box::new(
                crate::flow::proposed_event::RedirectionAllocation {
                    player,
                    source: game.state.object_of(game.state.players[0].deck[0]),
                    identity: crate::flow::proposed_event::ReplacementId {
                        source: game.state.object_of(game.state.players[0].deck[0]),
                        definition_index: 0,
                        static_ability: false,
                        effect: None,
                        copy_definition: None,
                    },
                    shield: crate::state::game_object::Timestamp(0),
                    destination: crate::flow::proposed_event::ProposedDamageTarget::Player(player),
                    remaining: 2,
                    recipients: Vec::new(),
                    allocated: Vec::new(),
                },
            )),
            Decision::ChoosePaymentX {
                player,
                unit: None,
                if_declined: Vec::new(),
                min: 0,
                max: None,
                if_paid: Vec::new(),
            },
            Decision::SearchNamed {
                player,
                owner: player,
                name: Some("Gray Ogre".into()),
                remaining: Some(4),
                any_number: false,
                hand_exiles: None,
            },
            Decision::Payment(PaymentProgress::new(
                player,
                CostComponent::resolving(&crate::state::ability::PaymentCost::waterbend(1)),
                vec![],
                vec![],
            )),
            Decision::ManaUpfront {
                player,
                permanent: PermanentId(0),
                ability_index: 0,
                activation: Box::new(crate::flow::decision::ManaUpfrontActivation::new(
                    ManaCost::default(),
                    &crate::state::card::ActivatedAbilityDefinition {
                        costs: vec![crate::state::ability::PaymentCost::source(How::Tapped)],
                        effects: vec![crate::state::ability::Effect::add_mana(
                            crate::state::mana::Mana::parse("G"),
                        )]
                        .into(),
                        ..Default::default()
                    },
                )),
                tap_remaining: 0,
                departure_remaining: 0,
                resume: None,
            },
            Decision::ManaChoice {
                player,
                choices: vec![],
                production: ManaProduction::Output {
                    source: None,
                    tapped: None,
                    then: vec![],
                },
                resume: None,
            },
            Decision::ChooseObject {
                player,
                clause: crate::state::ability::ObjectClause::permanent_you_control(
                    predicate.clone(),
                ),
                excluded: Vec::new(),
                optional: false,
                effect: Box::new(crate::state::ability::Effect::tap(
                    crate::state::ability::ObjectSelector::chosen(predicate.clone()),
                )),
            },
            Decision::DistributeCounters {
                player,
                kind: CounterKind::PlusOnePlusOne,
                remaining: 1,
                recipients: vec![],
                allocations: vec![],
            },
            Decision::SelectObjects {
                look: None,
                origin: crate::flow::decision::SelectionOrigin::Other,
                may: false,
                distinct_names: false,
                player,
                from: None,
                pool: vec![],
                candidates: vec![],
                selected: vec![],
                max_total_mana_value: None,
                slots: None,
                min: 0,
                max: 1,
                effects: vec![],
                if_declined: vec![],
                walk: None,
            },
            Decision::SelectObjects {
                look: None,
                origin: crate::flow::decision::SelectionOrigin::Other,
                may: false,
                distinct_names: false,
                player,
                from: None,
                pool: vec![],
                candidates: vec![],
                selected: vec![],
                max_total_mana_value: None,
                slots: None,
                min: 0,
                max: 1,
                effects: vec![],
                if_declined: vec![],
                walk: Some(Box::new(crate::flow::decision::SelectionWalk {
                    from: crate::state::ability::ObjectSelector::Selected,
                    own: true,
                    by_you: false,
                    min: 0.into(),
                    max: None,
                    max_total_power: None,
                    greatest: None,
                    card_types: Vec::new(),
                    card_type: None,
                    subtypes: Vec::new(),
                    subtype: None,
                    next_type: 0,
                    waiting: vec![],
                    chosen: vec![],
                    unchosen: vec![],
                    discard_in_place: false,
                })),
            },
            Decision::Scry {
                player,
                looked: vec![],
                remaining: vec![],
                top: vec![],
                bottom: vec![],
            },
            Decision::ManifestDread {
                player,
                looked: vec![],
            },
            Decision::Surveil {
                player,
                looked: vec![],
                graveyard: vec![],
            },
            Decision::OrderLibrary {
                player,
                object_ids: vec![],
                next: 0,
                end: LibraryEnd::Bottom,
            },
            Decision::OrderLibrary {
                player,
                object_ids: vec![],
                next: 0,
                end: LibraryEnd::Top,
            },
            Decision::OrderGraveyard {
                player,
                object_ids: vec![],
                next: 0,
                rest: None,
            },
            Decision::ChooseRoomDoor {
                player,
                room: game.state.zones.latest().next().unwrap(),
                mode: Default::default(),
            },
            Decision::OrderSpellCopies {
                player,
                spell: Target::StackSpell(game.state.zones.latest().next().unwrap()),
                exceptions: vec![],
                recipients: vec![],
                next: 0,
            },
            Decision::DiscardFromRevealedHand {
                player,
                owner: player,
                predicate: predicate.clone(),
                optional: false,
            },
            Decision::PartitionPiles {
                player,
                owner: player,
                chooser: player,
                looked: vec![],
                next: 0,
                face_up: vec![],
                public: false,
                outcome: Default::default(),
            },
            Decision::ChoosePile {
                player,
                owner: player,
                looked: vec![],
                face_up: vec![],
                public: false,
                outcome: Default::default(),
            },
            Decision::OpponentSplitsRevealed {
                player,
                owner: player,
                revealed: vec![],
                chosen: vec![],
                remaining: 1,
                effects: vec![],
            },
            Decision::CastDuringResolution {
                player,
                offer: CastOffer {
                    predicate: predicate.clone(),
                    cost: PlayCost::WithoutPayingManaCost,
                    ..CastOffer::new(OfferedCards::Zone(ZoneType::Hand))
                },
                spends: None,
            },
            Decision::ExileLinked {
                player,
                owner: player,
                zone: ZoneType::Graveyard,
                predicate,
                up_to: true,
                until: PlayDuration::WhileControllingSource,
                terms: Box::new(PlayTerms {
                    own_turn_only: true,
                    flash: true,
                    spending: Some(crate::state::mana::ManaSpending::AnyType),
                    ..PlayTerms::default()
                }),
                grantee: player,
                source: None,
            },
            Decision::ChooseOption {
                player,
                options: vec![],
            },
            Decision::Learn { player },
            Decision::Discard {
                player,
                remaining: 1,
                selected: vec![],
            },
            Decision::Retarget {
                player,
                object: crate::flow::retarget::Retargeted::Stack(Target::Player(player)),
                chosen: Vec::new(),
                may_keep: false,
            },
            Decision::LegendRule {
                player,
                groups: vec![],
                keep: vec![],
            },
            Decision::EnterAttacking {
                player,
                object: game.state.zones.latest().next().unwrap(),
                defenders: vec![],
            },
            Decision::EnterAsCopy {
                player,
                object_id: game.state.zones.latest().next().unwrap(),
                candidates: vec![],
                replacement_index: 0,
            },
        ];
        let codes: Vec<u8> = decisions.iter().map(decision_code).collect();
        assert!(codes
            .iter()
            .all(|code| (1..=MAX_DECISION_CODE).contains(code)));
        assert_eq!(codes.iter().max(), Some(&MAX_DECISION_CODE));
        assert!(!codes.contains(&26), "26 keeps its retained exile meaning");
    }
}
