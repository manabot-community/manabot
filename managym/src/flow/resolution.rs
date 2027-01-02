use super::history_reads::PlayerHistoryFact;
use crate::state::ability::{
    AbilitySet, CounterDestination, EntersUnder, InlineTrigger, ObjectClause, Program,
    TriggerCarrier,
};
use crate::state::permanent::{PermanentDesignations, RoomDoor, ValueChoice};
use crate::state::permission::{PlayDuration, PlayTerms};
use crate::state::symbol::{NameId, SubtypeId};
// resolution.rs
// Resolving stack objects. Effects execute through a Frame so a
// resolution can suspend on a mid-resolution decision (see decision.rs).

use rand::{seq::SliceRandom, Rng};
use std::{borrow::Cow, collections::BTreeSet, sync::Arc};

use crate::{
    agent::action::AgentError,
    cards::content_pack::default_content_pack,
    flow::{
        cast_permission::{FaceDownViewer, PlayGrant},
        decision::{
            reads_power_or_toughness, CastOffer, Decision, DepartedPt, Execution, Frame, FrameEnv,
            FrameProgram, Leftover, OfferedCards, PaymentXKind, PileOutcome, ResolutionTarget,
            ReturnAction, RootCompletion, SelectionDomain, SelectionOrigin, SelectionWalk,
            TargetIteration,
        },
        event::GameEvent,
        game::Game,
        knowledge::Audience,
        payment::{CostComponent, PaymentProgress},
        proposed_event::{
            CounterProvenance, DiscardCause, EntryFace, EventBatch, EventBinding, EventCause,
            LibraryDeparture, ProposedDamageTarget, ProposedEvent, TokenSource, ZoneEntry,
        },
        statics::{Asker, BoardFeature, Characteristics, LayerBoard, TargetLookups},
        trigger::{DelayedEffects, DelayedTrigger, DelayedTriggerEvent},
        value::{bind_departed_source, evaluate_value, TriggeringContext, ValueEnv},
    },
    state::{
        ability::{
            Actor, Aggregate, AttachHost, BoundClause, BoundController, CastFrom, CastManaValue,
            CastWindow, CompareOp, Condition, ContextMask, CopyTargets, DelayedEvent,
            DelayedExpiry, DelayedFrequency, Effect, EffectValue, Except, ExileStop, ExileViewer,
            HistoryTurn, LibraryEnd, LinkedChooser, LinkedExile, ObjectProperty, ObjectSelector,
            PaymentCost, PlayerSelector, PropertyValue, TargetSpec, TargetsTogether,
            TriggerCondition, TriggerRule, TriggerSubject, TriggeredAbility, TurnStep, ValueNeeds,
            SELECT_EXACTLY_MAX,
        },
        binding::ZoneSelection,
        card::{
            CardDefId, CardType, CardTypes, DamageSource, DamageTransform, Keyword,
            PrintedCharacteristics, RedirectTarget, ReplacementEffect, SourceQuality,
            StaticAbility,
        },
        effect::{Affected, CopyException, EffectDuration, Modification},
        game_object::{
            AbilitySource, AttachmentTarget, CopiableValues, Object, ObjectId, ObjectKind,
            PermanentId, PermanentLki, PlayerId, PublicId, Target,
        },
        mana::{Color, Colors, Mana, ManaCost, ManaRestriction},
        payment::{How, PaymentReceipt, Toward},
        permanent::{CounterKind, Counters, Designation},
        predicate::{CardPredicate, SourceRelation},
        stack_object::{
            ActivatedAbilityOnStack, CopiableSpell, Departed, SpellOnStack, StackObject,
            TriggeredAbilityOnStack,
        },
        subtype::{CreatureTypes, SubtypeSet},
        zone::ZoneType,
    },
};

use crate::{
    flow::decision::FrameTargets,
    state::bound_program::{BoundSegment, ClauseId, ClauseLayout},
};

impl Frame {
    /// A program-less frame carrying only what a delayed trigger captured, so
    /// its intervening-if reads `Remembered` when it would trigger (CR 603.4).
    pub(crate) fn for_delayed_check(trigger: &DelayedTrigger) -> Self {
        Self::for_remembered(
            FrameEnv {
                source_identity: Some(trigger.source_identity),
                ..FrameEnv::new(trigger.controller)
            },
            &trigger.remembered,
        )
    }

    pub(crate) fn for_remembered(
        env: FrameEnv,
        remembered: &[crate::state::binding::ObjectBinding],
    ) -> Self {
        let mut frame = Self::from_env(env, Vec::new());
        if !remembered.is_empty() {
            frame.scope_mut().remembered = remembered.to_vec().into();
        }
        frame
    }

    /// Lower each segment in its own authored numbering. Only the queue's
    /// SelectTargetRequirement op uses a scope-wide index (v61).
    pub(super) fn for_stack(
        env: impl Into<Arc<FrameEnv>>,
        segments: &[BoundSegment],
        first_segment: u16,
        slots: Vec<ResolutionTarget>,
    ) -> Self {
        let env = env.into();
        let layout = ClauseLayout::new(segments);
        let modal = layout.has_multiple_targeted_segments();
        let active = layout.clause_id(0, first_segment).unwrap_or_default();
        let targets = FrameTargets {
            slots,
            active,
            layout,
        };
        if let [segment] = segments {
            if !segment
                .effects()
                .iter()
                .any(|e| matches!(e, Effect::TargetClause { .. }))
            {
                return Self {
                    targets,
                    program: FrameProgram::Bound {
                        segment: segment.clone(),
                        pc: 0,
                    },
                    ..Self::from_env(env, Vec::new())
                };
            }
        }
        let mut queue = Vec::with_capacity(segments.iter().map(|s| s.effects().len()).sum());
        let mut index = 0;
        for segment in segments {
            let start = index;
            let effects = segment.effects();
            if modal
                && start != 0
                && segment.clause_count() == 1
                && !effects
                    .iter()
                    .any(|e| matches!(e, Effect::TargetClause { .. }))
            {
                queue.push(Effect::SelectTargetRequirement { index });
            }
            for effect in effects {
                if let Effect::TargetClause {
                    requirement,
                    effects,
                } = effect
                {
                    // An empty declaration leaves "it" alone except at a
                    // bullet boundary, where trailing instructions are local.
                    if !effects.is_empty() || (modal && index == start) {
                        queue.push(Effect::SelectTargetRequirement { index });
                    }
                    index += 1;
                    if !requirement.unpaid(&env.announced_costs) {
                        queue.extend_from_slice(effects);
                    }
                } else {
                    queue.push(effect.clone());
                }
            }
            index = start + segment.clause_count();
        }
        Self {
            targets,
            ..Self::from_env(env, queue)
        }
    }
}

/// Characteristics of the spell or ability source, with its decision's
/// controller. An ability keeps its controller even if its source changes hands.
/// Stored as compact bitmasks so target legality checks never allocate.
/// One value answers every protection and hexproof-from quality (CR 702.16:
/// damage, enchanting or equipping, blocking and targeting alike).
#[derive(Clone, Copy)]
pub(crate) struct TargetingSource {
    pub(super) controller: PlayerId,
    colors: u8,
    types: u16,
    subtypes: SubtypeSet,
    /// The targeting stack object is an ability (CR 115.9).
    pub(super) from_ability: bool,
    /// The source itself is a spell. Both flags hold for a cast trigger (CR 702.16b).
    source_is_spell: bool,
}

#[inline]
const fn card_type_bit(card_type: CardType) -> u16 {
    1u16 << (card_type as u8)
}

fn types_mask(types: &CardTypes) -> u16 {
    types
        .types
        .iter()
        .fold(0u16, |mask, &card_type| mask | card_type_bit(card_type))
}

impl TargetingSource {
    fn from_face(controller: PlayerId, face: &PrintedCharacteristics, colors: u8) -> Self {
        Self {
            controller,
            colors,
            types: types_mask(&face.types),
            subtypes: SubtypeSet::new(&face.subtypes, face.has_all_creature_types()),
            source_is_spell: false,
            from_ability: false,
        }
    }

    /// A dungeon room's ability (CR 309.4): a colorless, typeless source that
    /// is no object, controlled by the venturing player.
    pub(super) fn dungeon_room(controller: PlayerId) -> Self {
        Self {
            controller,
            colors: 0,
            types: 0,
            subtypes: SubtypeSet::new(&[], false),
            source_is_spell: false,
            from_ability: true,
        }
    }

    /// A permanent's characteristics after continuous effects.
    pub(super) fn layered(controller: PlayerId, view: &Characteristics) -> Self {
        Self {
            controller,
            colors: Color::bits(&view.colors),
            types: types_mask(&view.types),
            subtypes: SubtypeSet::new(&view.subtypes, view.has_all_creature_types()),
            source_is_spell: false,
            from_ability: false,
        }
    }

    fn from_lki(controller: PlayerId, lki: &PermanentLki) -> Self {
        let facts = &lki.battlefield;
        Self {
            controller,
            colors: Color::bits(&facts.colors),
            types: types_mask(&facts.types),
            subtypes: SubtypeSet::new(
                &facts.subtypes,
                lki.creature_types.is_all() && facts.types.has_creature_subtypes(),
            ),
            source_is_spell: false,
            from_ability: false,
        }
    }

    /// Whether `ability` is protection from this source for a permanent
    /// `protected` controls (CR 702.16a, 702.16k).
    pub(super) fn is_warded_off_by(&self, ability: &StaticAbility, protected: PlayerId) -> bool {
        ability.protects_from(|quality| match quality {
            SourceQuality::Opponents => self.controller != protected,
            SourceQuality::Player(player) => self.controller == player,
            SourceQuality::OpponentsOf(player) => self.controller != player,
            quality => self.matches(quality),
        })
    }

    #[inline]
    pub(super) fn matches(&self, quality: SourceQuality) -> bool {
        matches_source_quality(
            quality,
            self.colors,
            self.source_is_spell,
            |kind| self.types & card_type_bit(kind) != 0,
            |subtype| self.subtypes.contains(subtype),
        )
    }
}

pub(crate) fn matches_source_quality(
    quality: SourceQuality,
    colors: u8,
    source_is_spell: bool,
    has_type: impl FnOnce(CardType) -> bool,
    has_subtype: impl FnOnce(&str) -> bool,
) -> bool {
    match quality {
        SourceQuality::Everything => true,
        SourceQuality::ChosenColor | SourceQuality::ChosenPlayer => false,
        // A relation between controllers, never a characteristic.
        SourceQuality::Opponents | SourceQuality::Player(_) | SourceQuality::OpponentsOf(_) => {
            false
        }
        SourceQuality::ColoredSpells => source_is_spell && colors != 0,
        SourceQuality::Monocolored => colors.count_ones() == 1,
        SourceQuality::Multicolored => colors.count_ones() >= 2,
        SourceQuality::NotColor(color) => colors & color.bit() == 0,
        SourceQuality::Color(Color::Colorless) => colors == 0,
        SourceQuality::Color(color) => colors & color.bit() != 0,
        SourceQuality::CardType(kind) => has_type(kind),
        SourceQuality::Subtype(subtype) => has_subtype(subtype),
    }
}

/// Stack abilities own their face through an immutable catalog row or an
/// appearance-specific snapshot (CR 113.7a).
pub(crate) fn stacked_trigger_face(
    trigger: &TriggeredAbilityOnStack,
) -> Option<&PrintedCharacteristics> {
    trigger.source_face.as_deref().or_else(|| {
        Some(
            &default_content_pack()
                .definition(trigger.source_definition_id?)
                .expect("captured trigger face")
                .printed,
        )
    })
}

pub(crate) fn stacked_trigger_rule(trigger: &TriggeredAbilityOnStack) -> TriggerRule<'_> {
    match &trigger.inline {
        Some(inline) => inline.rule(),
        None => stacked_trigger_face(trigger)
            .expect("a printed trigger has a source face")
            .abilities[trigger.ability_index]
            .trigger_rule(),
    }
}

/// Projection retains the whole trigger, including its intervening condition.
pub(crate) fn stacked_trigger_reads(trigger: &TriggeredAbilityOnStack) -> ContextMask {
    if let Some(inline) = &trigger.inline {
        return inline.rule().context_reads();
    }
    match (trigger.source_definition_id, stacked_trigger_face(trigger)) {
        (Some(id), Some(face)) => {
            default_content_pack().trigger_reads(id, face, trigger.ability_index)
        }
        _ => stacked_trigger_rule(trigger).context_reads(),
    }
}

/// The program a catalog join and the projected mode cannot recover.
pub(crate) fn stacked_trigger_program(
    trigger: &TriggeredAbilityOnStack,
) -> Option<TriggerRule<'_>> {
    let rule = stacked_trigger_rule(trigger);
    stacked_trigger_needs_program(trigger, rule).then_some(rule)
}

fn stacked_trigger_needs_program(trigger: &TriggeredAbilityOnStack, rule: TriggerRule<'_>) -> bool {
    trigger.program
        || catalog_join_misses(
            rule,
            trigger.inherited_from.or_else(|| {
                trigger
                    .inline
                    .is_none()
                    .then_some(trigger.source_definition_id)
                    .flatten()
            }),
            trigger.ability_index,
            Some(trigger.bound.mode_count()),
        )
}

/// An inherited trigger joins its donor's slot, while a printed trigger joins
/// its source's slot. A catalog grant without either uses its existing grant
/// projection. When modes are unchosen, the whole catalog rule is visible.
pub(crate) fn catalog_join_misses(
    rule: TriggerRule<'_>,
    definition: Option<CardDefId>,
    index: usize,
    mode_count: Option<usize>,
) -> bool {
    if rule.modes().is_some() && mode_count.is_some_and(|count| count != 1) {
        return true;
    }
    definition.is_some_and(|definition| {
        default_content_pack()
            .definition(definition)
            .and_then(|row| row.abilities.get(index))
            .is_none_or(|ability| {
                let printed = ability.trigger_rule();
                printed.event != rule.event
                    || printed.intervening_if != rule.intervening_if
                    || (!std::ptr::eq(printed.program, rule.program)
                        && printed.program != rule.program)
            })
    })
}

/// The live board supplies static reads. Spell pricing binds the selected
/// face, and resolution binds the frame and its instruction results.
pub(super) struct GameValueEnv<'a> {
    game: &'a Game,
    controller: PlayerId,
    source: Option<ObjectId>,
    triggering: Option<TriggeringContext>,
    frame: Option<&'a Frame>,
    slot: Option<ResolutionTarget>,
    asker: Asker<'a>,
    affected_printing: Option<&'a PrintedCharacteristics>,
    affected_object: Option<ObjectId>,
    affected_player: Option<PlayerId>,
    cast_spell: Option<&'a PrintedCharacteristics>,
    announced_costs: Option<&'a crate::state::stack_object::AnnouncedCosts>,
}

impl<'a> GameValueEnv<'a> {
    pub(super) fn bound(
        game: &'a Game,
        controller: PlayerId,
        source: Option<ObjectId>,
        triggering: Option<TriggeringContext>,
    ) -> Self {
        Self {
            game,
            controller,
            source,
            triggering,
            frame: None,
            slot: None,
            asker: Asker::if_present(source),
            affected_printing: None,
            affected_object: None,
            affected_player: None,
            cast_spell: None,
            announced_costs: None,
        }
    }

    pub(super) fn resolving(game: &'a Game, frame: &'a Frame) -> Self {
        Self {
            game,
            controller: frame.actor,
            source: frame.source_ref(),
            triggering: Some(TriggeringContext {
                target: frame.env.context,
                announced_x: Some(frame.env.x),
            }),
            frame: Some(frame),
            slot: None,
            asker: Asker::Frame(frame),
            affected_printing: None,
            affected_object: None,
            affected_player: None,
            cast_spell: None,
            announced_costs: None,
        }
    }

    fn affected_printing(&self) -> Option<(&PrintedCharacteristics, u8)> {
        let printing = self.affected_printing?;
        let mana_value = printing
            .mana_cost
            .as_ref()
            .map_or(0, |cost| cost.mana_value);
        Some((printing, mana_value))
    }

    fn matches_affected(
        &self,
        of: &ObjectSelector,
        printing: &PrintedCharacteristics,
        mana_value: u8,
    ) -> bool {
        super::value::matches_selection(
            of,
            &|predicate| {
                predicate.matches(
                    &crate::state::predicate::PrintedTarget {
                        mana_value,
                        ..crate::state::predicate::PrintedTarget::new(printing, ObjectKind::Card)
                    },
                    None,
                )
            },
            &|owner| owner.is_any(),
            &|controller| controller.is_any(),
        )
    }

    fn matches_object_selector(&self, of: &ObjectSelector, object: ObjectId) -> bool {
        super::value::matches_selection(
            of,
            &|predicate| match (self.frame, super::value::selector_base(of)) {
                (Some(frame), ObjectSelector::CardsThisWay) => self
                    .game
                    .card_this_way_matches(frame, object, predicate, self.asker),
                _ => self.matches(object, predicate),
            },
            &|owner| self.owned_by(object, owner),
            &|controller| {
                self.game
                    .source_controller(object)
                    .is_some_and(|actual| controller.includes(self.controller, actual))
            },
        )
    }

    fn owned_by(&self, object: ObjectId, owner: Actor) -> bool {
        self.game
            .object_owner(object)
            .is_some_and(|object_owner| owner.includes(self.controller, object_owner))
    }

    fn source_permanent(&self) -> Option<PermanentId> {
        self.source
            .and_then(|object| self.game.lookup_current_permanent(object).ok())
    }

    fn matches(&self, object: ObjectId, predicate: &CardPredicate) -> bool {
        self.game
            .recorded_object_matches_predicate(object, predicate, self.asker)
    }

    /// Departures use their battlefield LKI. An arrival of the same card
    /// (or either part of a meld) does not supply a second object.
    fn for_each_moved(
        &self,
        of: &ObjectSelector,
        mut visit: impl FnMut(ObjectId, Option<&PermanentLki>),
    ) -> Option<()> {
        let frame = self.frame?;
        let mut departed_slots = std::collections::BTreeSet::new();
        for lki in frame
            .results()
            .moved_from
            .iter()
            .filter_map(|departure| self.game.object_lki(departure.object))
        {
            departed_slots.insert(lki.object.slot());
            if let Some(partner) = lki.meld_partner {
                departed_slots.insert(partner.slot());
            }
            if super::value::matches_selection(
                of,
                &|predicate| self.game.lki_matches_predicate(lki, predicate, self.asker),
                &|owner| owner.includes(self.controller, lki.owner),
                &|controller| controller.includes(self.controller, lki.controller),
            ) {
                visit(lki.object, Some(lki));
            }
        }
        if *super::value::selector_base(of) == ObjectSelector::Departed {
            return Some(());
        }
        for object in frame
            .results()
            .moved
            .iter()
            .filter_map(|id| self.game.state.live(*id))
        {
            if !departed_slots.contains(&object.slot()) && self.matches_object_selector(of, object)
            {
                visit(object, None);
            }
        }
        Some(())
    }

    pub(super) fn for_each_object(
        &self,
        of: &ObjectSelector,
        mut visit: impl FnMut(ObjectId, Option<(PermanentId, &super::statics::Characteristics)>),
    ) -> Option<()> {
        let game = self.game;
        let base = super::value::selector_base(of);
        let mut visit = |object, view: Option<(PermanentId, &super::statics::Characteristics)>| {
            if self.matches_object_selector(of, object) {
                visit(object, view);
            }
        };
        let frame = self.frame;
        match base {
            ObjectSelector::Affected => return None,
            ObjectSelector::Attached => {
                let attached = if let Some(frame) = frame {
                    game.frame_attached(frame)
                } else {
                    self.source_permanent()
                        .and_then(|source| game.attached_permanent(source))
                };
                attached
                    .and_then(|id| game.permanent_object(id))
                    .into_iter()
                    .for_each(|object| visit(object, None));
            }
            ObjectSelector::This if frame.is_none() => {
                self.source
                    .and_then(|object| game.live_source_object(object))
                    .into_iter()
                    .for_each(|object| visit(object, None));
            }
            ObjectSelector::ExiledWithSource => {
                let linked = match frame {
                    Some(frame) => game.linked_ability_source(frame),
                    None if self.affected_printing.is_some() && self.source.is_none() => None,
                    None => Some(game.linked_to_printed(self.source?)),
                };
                if let Some(linked) = linked {
                    game.state
                        .exiled_with(linked)
                        .for_each(|object| visit(object, None));
                }
            }
            ObjectSelector::Triggering if frame.is_none() => {
                game.select_triggering(self.triggering.and_then(|context| context.target))
                    .into_iter()
                    .for_each(|object| visit(object, None));
            }
            ObjectSelector::Each(each) => {
                let crate::state::ability::EachSelector {
                    clause,
                    controller: bound,
                    except,
                    max_mana_value,
                    exact_mana_value,
                    max_toughness,
                    min_power,
                    same_name_as_target,
                } = &**each;
                debug_assert!(clause.only_batch_zones());
                let controller = self.controller;
                // CR 201.2a, 608.2b: the name of the still-present target.
                let target_permanent = match frame.and_then(|f| game.present_primary_target(f)) {
                    Some(Target::Permanent(id)) => Some(id),
                    _ => None,
                };
                let target_name = if *same_name_as_target {
                    let Some(id) = target_permanent else {
                        return Some(());
                    };
                    let name = game.layer_view(id).name;
                    if name == NameId::EMPTY {
                        return Some(());
                    }
                    Some(name)
                } else {
                    None
                };
                let seats = match bound {
                    None => [true; 2],
                    Some(BoundController::TriggeringPlayer) => {
                        let player = frame?.env.triggering_player?;
                        [PlayerId(0), PlayerId(1)].map(|seat| seat == player)
                    }
                    Some(BoundController::TargetPlayer | BoundController::TargetClause(_)) => {
                        // CR 608.2b: only still-legal player targets of the named clause.
                        let frame = frame?;
                        let active = frame.targets.active;
                        let clause = if let Some(BoundController::TargetClause(index)) = bound {
                            active.sibling(*index)?
                        } else {
                            active
                        };
                        let mut seats = [false; 2];
                        for slot in frame.legal_slots(Some(clause)) {
                            if let Target::Player(seat) = slot.target {
                                seats[seat.0] |= game.target_is_present(slot.target);
                            }
                        }
                        seats
                    }
                    Some(BoundController::ChosenPlayer) => {
                        let chosen = self
                            .source
                            .and_then(|source| game.state.permanent_of(source))
                            .and_then(|id| game.live_permanent(id).chosen_opponent());
                        [PlayerId(0), PlayerId(1)].map(|seat| chosen == Some(seat))
                    }
                    Some(BoundController::AffectedPlayer) => {
                        [PlayerId(0), PlayerId(1)].map(|seat| self.affected_player == Some(seat))
                    }
                    Some(BoundController::TargetController) => {
                        let mut seats = [false; 2];
                        if let Some(id) = target_permanent {
                            seats[game.live_permanent(id).controller.0] = true;
                        }
                        seats
                    }
                    Some(BoundController::DamagedBySourceInCombat) => {
                        let mut seats = [false; 2];
                        if let Some(source) = frame?.source() {
                            for seat in game.state.turn.combat_players(source) {
                                seats[seat.0] = true;
                            }
                        }
                        seats
                    }
                };
                let except = except.as_ref();
                if frame.is_none()
                    && !matches!(
                        except,
                        None | Some(Except::This | Except::Triggering | Except::Matching { .. })
                    )
                {
                    return None;
                }
                let excluded = frame.map(|frame| game.excluded_objects(except, frame));
                let excluded_triggering = match except {
                    Some(Except::Triggering) if frame.is_none() => self
                        .triggering
                        .and_then(|context| context.target)
                        .and_then(|target| game.target_object(target)),
                    _ => None,
                };
                let exact = exact_mana_value
                    .as_ref()
                    .map(|value| evaluate_value(self, value));
                let max = max_mana_value
                    .as_ref()
                    .map(|value| evaluate_value(self, value));
                let toughness = max_toughness
                    .as_ref()
                    .map(|value| evaluate_value(self, value));
                let power = min_power.as_ref().map(|value| evaluate_value(self, value));
                let is_excluded = |object| {
                    excluded_triggering == Some(object)
                        || (matches!(except, Some(Except::This)) && self.source == Some(object))
                        || excluded
                            .as_ref()
                            .is_some_and(|ids| ids.clone().any(|id| id == object))
                };
                let permanents = clause
                    .battlefield_seats(controller)
                    .filter(|seat| seats[seat.0])
                    .flat_map(|seat| game.iter_battlefield_permanents(seat));
                let mut board = None;
                for id in permanents {
                    let permanent = game.live_permanent(id);
                    let object = permanent.object;
                    if is_excluded(object)
                        || matches!(except, Some(Except::Matching { whose, predicate })
                            if whose.matches(controller, permanent.controller, || Some(game.state[object].owner))
                                && self.matches(object, predicate))
                    {
                        continue;
                    }
                    let board = board.get_or_insert_with(|| game.layer_board());
                    if let Some(view) = board.get(id) {
                        if game.permanent_matches_clause_on_board(
                            id, clause, controller, self.asker, board,
                        ) && super::value::matches_mana_value(exact, max, || {
                            game.permanent_mana_value(id)
                        }) && toughness.is_none_or(|limit| view.toughness <= limit)
                            && power.is_none_or(|limit| view.power >= limit)
                            && target_name.is_none_or(|name| view.name == name)
                        {
                            visit(object, Some((id, view)));
                        }
                    }
                }

                for object in game.matching_spells(
                    clause,
                    controller,
                    except,
                    |player, object| seats[player.0] && !is_excluded(object),
                    |object, predicate| self.matches(object, predicate),
                ) {
                    if super::value::matches_mana_value(exact, max, || {
                        i32::from(game.object_mana_value(object))
                    }) && toughness.is_none_or(|limit| {
                        matches!(
                            game.card_property(object, ObjectProperty::Toughness),
                            Some(PropertyValue::Number(value)) if value <= limit
                        )
                    }) && power.is_none_or(|limit| {
                        matches!(
                            game.card_property(object, ObjectProperty::Power),
                            Some(PropertyValue::Number(value)) if value >= limit
                        )
                    }) {
                        visit(object, None);
                    }
                }

                if bound.is_none() {
                    for (zone, owner) in clause.public_zone_seats(controller) {
                        for card in game.state.zone_cards(zone, owner) {
                            let object = game.state.object_of(card);
                            if !is_excluded(object)
                                && clause.zone_predicates(zone, controller, owner).any(
                                    |predicate| {
                                        // CR 406.3, 708.2: a face-down exiled card has no
                                        // characteristics, so only a bare "card" matches it.
                                        (zone != ZoneType::Exile
                                            || predicate.is_default()
                                            || !game.is_face_down_in_exile(object))
                                            && self.matches(object, predicate)
                                    },
                                )
                                && super::value::matches_mana_value(exact, max, || {
                                    i32::from(game.object_mana_value(object))
                                })
                                && toughness.is_none_or(|limit| {
                                    matches!(
                                        game.card_property(object, ObjectProperty::Toughness),
                                        Some(PropertyValue::Number(value)) if value <= limit
                                    )
                                })
                                && power.is_none_or(|limit| {
                                    matches!(
                                        game.card_property(object, ObjectProperty::Power),
                                        Some(PropertyValue::Number(value)) if value >= limit
                                    )
                                })
                            {
                                visit(object, None);
                            }
                        }
                    }
                }
            }
            ObjectSelector::AttachedTo(hosts) if frame.is_none() => {
                // Every attachment of the permanents `hosts` names: "another
                // creature you control with a Communicator attached".
                let mut named = Vec::new();
                let collect: &mut dyn FnMut(
                    ObjectId,
                    Option<(PermanentId, &super::statics::Characteristics)>,
                ) = &mut |object, _| named.push(object);
                self.for_each_object(hosts, collect)?;
                for host in named
                    .into_iter()
                    .filter_map(|host| game.state.permanent_of(host))
                {
                    game.attachments(host)
                        .filter_map(|id| game.permanent_object(id))
                        .for_each(|object| visit(object, None));
                }
            }
            ObjectSelector::CardsThisWay => {
                for &object in &frame?.results().this_way {
                    visit(object, None);
                }
            }
            ObjectSelector::Zone(zone) => {
                game.state
                    .zones
                    .zone_objects(*zone, self.controller)
                    .iter()
                    .copied()
                    .filter(|object| game.state.card_of(*object).is_some())
                    .for_each(|object| visit(object, None));
            }
            _ => game
                .select(base, frame?)
                .into_iter()
                .for_each(|object| visit(object, None)),
        }
        Some(())
    }
}

impl ValueEnv for GameValueEnv<'_> {
    fn bindings(&self) -> ValueNeeds {
        let affected = self.affected_object.is_some() || self.affected_player.is_some();
        if self.frame.is_some() {
            return if affected {
                ValueNeeds::RESOLUTION.union(ValueNeeds::AFFECTED)
            } else {
                ValueNeeds::RESOLUTION
            };
        }
        // A printing read off the battlefield has no source: nothing is
        // exiled with it (CR 607.2a), which is a value, not a missing read.
        ValueNeeds::SOURCE
            .when(self.source.is_some() || self.affected_printing.is_some())
            .union(ValueNeeds::TRIGGERING.when(self.triggering.is_some()))
            .union(ValueNeeds::AFFECTED.when(self.affected_printing.is_some() || affected))
            .union(ValueNeeds::CAST_SPELL.when(self.cast_spell.is_some()))
            .union(ValueNeeds::ANNOUNCED_COSTS.when(self.announced_costs.is_some()))
            .union(
                ValueNeeds::ANNOUNCED_X.when(
                    self.triggering
                        .is_some_and(|context| context.announced_x.is_some()),
                ),
            )
    }

    fn property(
        &self,
        of: &ObjectSelector,
        property: ObjectProperty,
        aggregate: Aggregate,
    ) -> Option<i32> {
        let game = self.game;
        if let Some(predicate) = super::value::color_count_predicate(of, property, aggregate) {
            let colors = game.colors_among_permanents(self.controller, predicate, self.asker);
            return Some(colors.count_ones() as i32);
        }
        let live_or_lki = |object| game.object_property_or_lki(object, property);
        let target = |target| game.target_property(target, property);
        if matches!(super::value::selector_base(of), ObjectSelector::Affected) {
            if let Some(object) = self.affected_object {
                return Some(
                    aggregate.properties(
                        self.matches_object_selector(of, object)
                            .then(|| live_or_lki(object))
                            .flatten()
                            .into_iter(),
                    ),
                );
            }
            let (printing, mana_value) = self.affected_printing()?;
            return Some(
                aggregate.properties(
                    self.matches_affected(of, printing, mana_value)
                        .then(|| {
                            Game::printing_property(
                                printing,
                                property,
                                || mana_value,
                                || (printing.power.unwrap_or(0), printing.toughness.unwrap_or(0)),
                            )
                        })
                        .into_iter(),
                ),
            );
        }
        let property_of = |object| {
            if let Some(id) = game.state.permanent_of(object) {
                Some(game.permanent_property(id, property, || game.layer_view(id)))
            } else {
                game.spell_on_stack(object)
                    .and_then(|_| target(Target::StackSpell(object)))
                    .or_else(|| game.card_property(object, property))
            }
        };
        if matches!(
            super::value::selector_base(of),
            ObjectSelector::Moved | ObjectSelector::Departed
        ) {
            return aggregate.read(|add| {
                self.for_each_moved(of, |object, lki| {
                    let value = lki.map_or_else(
                        || property_of(object),
                        |lki| Some(game.departed_property(lki, property)),
                    );
                    if let Some(value) = value {
                        add(value);
                    }
                })
            });
        }
        // CR 608.2h: read the recorded appearance even after it changes zones.
        let recorded_property = |object| {
            live_or_lki(object)
                .or_else(|| property_of(object))
                .or_else(|| game.departed_card_property(object, property))
        };
        let paid_property =
            |object, how| recorded_property(game.paid_appearance(object, how).unwrap_or(object));
        match of {
            ObjectSelector::This => {
                let value = match self.asker {
                    Asker::PendingSpell(face) if property == ObjectProperty::Power => Some(
                        PropertyValue::Number(game.printed_power(face, self.controller)),
                    ),
                    _ => self
                        .source
                        .and_then(|source| live_or_lki(source).or_else(|| property_of(source)))
                        .or_else(|| match self.asker {
                            Asker::Source(object) if property == ObjectProperty::Power => {
                                Some(PropertyValue::Number(game.object_pt(object).0))
                            }
                            _ => None,
                        }),
                };
                Some(aggregate.properties(value.into_iter()))
            }
            // The enchanted creature's power, live or last known. A static
            // reads the present host through the general arm below.
            ObjectSelector::Attached if self.frame.is_some() => Some(
                aggregate.properties(
                    game.frame_attached_object(self.frame?)
                        .and_then(live_or_lki)
                        .into_iter(),
                ),
            ),
            ObjectSelector::Triggering => Some(
                aggregate.properties(
                    self.triggering
                        .and_then(|context| context.target)
                        .and_then(target)
                        .into_iter(),
                ),
            ),
            targets @ (ObjectSelector::Target(_)
            | ObjectSelector::Targets
            | ObjectSelector::ClauseTarget(_)
            | ObjectSelector::AllTargets) => {
                let frame = self.frame?;
                // A card still in the graveyard is read live (CR 608.2h).
                let target = |chosen| {
                    matches!(chosen, Target::GraveyardCard(card) if game.state.card_of(card).is_none())
                        .then(|| frame.departed_property(chosen, property))
                        .flatten()
                        .or_else(|| target(chosen))
                };
                // A singular read can vary by recipient within the active clause.
                if let (ObjectSelector::Target(_), Some(slot)) = (
                    targets,
                    self.slot.filter(|slot| slot.clause == frame.targets.active),
                ) {
                    return Some(aggregate.properties(target(slot.target).into_iter()));
                }
                let mut seen = Vec::new();
                Some(
                    aggregate.properties(frame.slots(targets)?.filter_map(|slot| {
                        if !Game::target_contributes(targets, &seen, slot.target) {
                            return None;
                        }
                        if matches!(targets, ObjectSelector::AllTargets) {
                            seen.push(slot.target);
                        }
                        target(slot.target)
                    })),
                )
            }
            ObjectSelector::Paid(how) => Some(
                aggregate.properties(
                    self.frame?
                        .env
                        .spent
                        .referred_as(*how)
                        .filter_map(|object| paid_property(object, *how)),
                ),
            ),
            // "the chosen or revealed creature's power": each member is read
            // where it paid (CR 608.2h).
            ObjectSelector::Union(members)
                if members
                    .iter()
                    .all(|member| matches!(member, ObjectSelector::Paid(_))) =>
            {
                let spent = &self.frame?.env.spent;
                Some(aggregate.properties(members.iter().flat_map(|member| {
                    let ObjectSelector::Paid(how) = member else {
                        unreachable!("guarded to Paid members")
                    };
                    spent
                        .referred_as(*how)
                        .filter_map(move |object| paid_property(object, *how))
                })))
            }
            ObjectSelector::PaidToward(toward) => Some(
                aggregate.properties(
                    self.frame?
                        .env
                        .spent
                        .contributions()
                        .iter()
                        .filter(|paid| paid.toward == *toward)
                        .filter_map(|paid| paid_property(paid.object, paid.how)),
                ),
            ),
            ObjectSelector::Remembered => Some(
                aggregate.properties(
                    self.frame?
                        .scope()
                        .remembered
                        .iter()
                        .filter_map(|binding| recorded_property(binding.object)),
                ),
            ),
            ObjectSelector::CardsThisWay => Some(
                aggregate.properties(
                    self.frame?
                        .results()
                        .this_way
                        .iter()
                        .copied()
                        .filter_map(recorded_property),
                ),
            ),
            _ => aggregate.read(|add| {
                self.for_each_object(of, |object, view| {
                    let value = if let Some((id, view)) = view {
                        Some(game.permanent_property(id, property, || view))
                    } else {
                        property_of(object)
                    };
                    if let Some(value) = value {
                        add(value);
                    }
                })
            }),
        }
    }

    fn objects(&self, of: &ObjectSelector, zone: Option<ZoneType>) -> Option<i32> {
        if self.affected_printing.is_some() && zone.is_none() {
            if let Some(predicate) = of.as_each_you_control() {
                return Some(self.game.count_battlefield_matching(
                    self.controller,
                    predicate,
                    self.asker,
                ) as i32);
            }
            if let Some((owner, predicate)) = of.as_each_zone_card(ZoneType::Graveyard) {
                return Some(
                    [PlayerId(0), PlayerId(1)]
                        .into_iter()
                        .filter(|&player| owner.includes(self.controller, player))
                        .map(|player| {
                            self.game
                                .count_graveyard_matching(player, predicate, self.asker)
                        })
                        .sum::<usize>() as i32,
                );
            }
        }
        if matches!(of, ObjectSelector::Moved) && zone.is_none() {
            return Some(self.frame?.results().moved.len() as i32);
        }
        if zone.is_none()
            && matches!(
                super::value::selector_base(of),
                ObjectSelector::Moved | ObjectSelector::Departed
            )
        {
            let mut count = 0;
            self.for_each_moved(of, |_, _| count += 1)?;
            return Some(count);
        }
        if matches!(super::value::selector_base(of), ObjectSelector::Affected) {
            if let Some(object) = self.affected_object {
                return Some(i32::from(
                    zone.is_none_or(|zone| self.game.state.zones.zone_of(object) == Some(zone))
                        && self.matches_object_selector(of, object),
                ));
            }
            let (printing, mana_value) = self.affected_printing()?;
            return Some(i32::from(
                zone.is_none() && self.matches_affected(of, printing, mana_value),
            ));
        }
        // Count the discard even after its arrival has left (CR 608.2h).
        // Zone-specific selections still require a live card.
        if let ObjectSelector::Matching {
            of: paid,
            predicate,
            in_zone: None,
            owned_by: Actor::AnyPlayer,
            controlled_by: Actor::AnyPlayer,
        } = of
        {
            if zone.is_none() && **paid == ObjectSelector::Paid(How::Discarded) {
                let discarded = self.frame?.env.spent.referred_as(How::Discarded);
                return Some(
                    discarded
                        .filter(|&card| {
                            let object = self.game.state.paid_discard(card).unwrap_or(card);
                            self.matches(object, predicate)
                        })
                        .count() as i32,
                );
            }
        }
        let mut count = 0;
        self.for_each_object(of, |object, _| {
            if zone.is_none_or(|zone| self.game.state.zones.zone_of(object) == Some(zone)) {
                count += 1;
            }
        })?;
        Some(count)
    }

    fn game(&self) -> &Game {
        self.game
    }

    fn players(&self, who: &PlayerSelector) -> Option<impl Iterator<Item = PlayerId>> {
        self.game
            .players_for_selector(who, self.controller, self.frame)
    }

    fn most_permanents_sharing_name(&self, predicate: &CardPredicate) -> usize {
        self.game.with_layer_board(|board| {
            board.most_permanents_sharing_name(self.game, self.controller, predicate, self.asker)
        })
    }

    fn distinct_permanent_names(&self, predicate: &CardPredicate) -> usize {
        self.game.with_layer_board(|board| {
            board.distinct_permanent_names(
                self.game,
                self.controller,
                predicate,
                self.asker,
                usize::MAX,
            )
        })
    }

    fn triggering_object(&self) -> Option<ObjectId> {
        self.game
            .select_triggering(self.triggering?.target)
            .into_iter()
            .next()
    }

    fn entered_permanents(
        &self,
        predicate: &CardPredicate,
        another: bool,
        except: Option<ObjectId>,
    ) -> usize {
        self.game.matching_entries(
            self.controller,
            self.source,
            another,
            except,
            predicate,
            |object, entered_as| match entered_as {
                Some(lki) => self.game.lki_matches_predicate(lki, predicate, self.asker),
                None => self
                    .game
                    .recorded_object_matches_predicate(object, predicate, self.asker),
            },
        )
    }

    fn creatures_died(&self, predicate: &CardPredicate, who: Actor) -> usize {
        self.game
            .state
            .turn
            .died_this_turn()
            .iter()
            .filter(|lki| {
                who.includes(self.controller, lki.controller)
                    && self.game.lki_matches_predicate(lki, predicate, self.asker)
            })
            .count()
    }

    fn spells_cast(&self, predicate: &CardPredicate, seat: PlayerId, another: bool) -> usize {
        self.game.spells_cast_this_turn(
            seat,
            predicate,
            self.source.filter(|_| another),
            self.asker,
        )
    }

    fn attacked_creatures(&self, predicate: &CardPredicate, who: Actor) -> usize {
        let turn = &self.game.state.turn;
        if !who.includes(self.controller, turn.active_player) {
            return 0;
        }
        // The default predicate counts every declared attacker, including one
        // that has since left or phased out, without a history lookup.
        if predicate.is_default() {
            return turn.attacks_this_turn.len();
        }
        turn.attacks_this_turn
            .iter()
            .filter(|&&(object, _)| {
                self.game
                    .recorded_object_matches_predicate(object, predicate, self.asker)
            })
            .count()
    }

    fn atom(&self, value: &EffectValue) -> Option<i32> {
        if matches!(value, EffectValue::SharedCardTypesWithExiledWithSource) {
            let spell = self.cast_spell?;
            let linked = self.game.linked_to_printed(self.source?);
            let exiled = self.game.linked_exiled_card_types(linked);
            return Some(spell.types.types.intersection(&exiled.types).count() as i32);
        }
        if let EffectValue::ManaSpentToCast { .. } | EffectValue::ColorsSpentToCast = value {
            return Some(match self.frame {
                Some(frame) => self.game.spent_to_cast(&frame.env.spent, value, self.asker),
                None => self.game.source_spent_to_cast(self.source?, value),
            });
        }
        if matches!(value, EffectValue::X) {
            return self.triggering?.announced_x;
        }
        if let EffectValue::TimesAdditionalCostPaid(kind) = value {
            let costs = self
                .announced_costs
                .or_else(|| self.frame.map(|frame| &frame.env.announced_costs))?;
            return Some(i32::from(costs.paid_count(*kind)));
        }
        let frame = self.frame?;
        Some(match value {
            EffectValue::TimesKicked => i32::from(frame.env.announced_costs.kicker_count()),
            EffectValue::TimesPaid => frame.results().times_paid,
            EffectValue::ChosenNumber => {
                match frame.scope().chosen_value.as_deref().or(match self.asker {
                    Asker::Entering(_, chosen) => Some(chosen),
                    _ => None,
                }) {
                    Some(crate::state::permanent::ValueChoice::Number(number)) => {
                        i32::try_from(*number).unwrap_or(i32::MAX)
                    }
                    _ => 0,
                }
            }
            EffectValue::TriggeringAmount => frame.env.triggering_amount,
            EffectValue::TriggeringSpellModes => i32::from(frame.env.triggering_modes),
            EffectValue::ExcessDamage => frame.results().excess_damage,
            EffectValue::DamageDealtThisWay => frame.results().damage_dealt,
            EffectValue::LifeLostThisWay => frame.results().life_lost,
            EffectValue::CardsDrawnThisWay => frame.results().cards_drawn,
            EffectValue::CardsRevealedThisWay => frame.results().cards_revealed,
            EffectValue::CountersRemovedThisWay => frame.results().counters_removed,
            EffectValue::CountersMovedThisWay => frame.results().counters_moved,
            EffectValue::SurveilledOnTop => frame.results().surveilled_top,
            EffectValue::CoinsHeads => frame.results().heads,
            EffectValue::DieResult => frame.results().die_result,
            EffectValue::CounteredThisWay => frame.results().countered,
            EffectValue::StationAmount => frame
                .env
                .spent
                .contributed(How::Tapped, Toward::Station)
                .next()
                .map_or(0, |object| self.game.station_amount(object)),
            EffectValue::ManaSpentToCast { .. } | EffectValue::ColorsSpentToCast => 0,
            EffectValue::TargetDivision => self
                .slot
                .or_else(|| frame.active_targets().next())
                .map_or(0, |slot| slot.division),
            EffectValue::SpellsCastBeforeTriggering { who, spells } => {
                let turn = &self.game.state.turn;
                let Some(this) = (match frame.env.context {
                    Some(Target::StackSpell(spell)) => turn.cast_of(spell),
                    _ => None,
                }) else {
                    return Some(0);
                };
                let seats = [PlayerId(0), PlayerId(1)]
                    .into_iter()
                    .filter(|&seat| who.includes(frame.actor, seat));
                // A referee's unidentified casts are some spell of unknown kind.
                let unidentified = if **spells == CardPredicate::default() {
                    seats
                        .clone()
                        .map(|seat| turn.casts.unidentified[seat.0])
                        .sum::<u32>() as i32
                } else {
                    0
                };
                unidentified
                    + seats
                        .flat_map(|seat| turn.casts_for(seat, HistoryTurn::ThisTurn))
                        .filter(|cast| {
                            cast.ordinal < this.ordinal
                                && self
                                    .game
                                    .recorded_cast_matches_predicate(**cast, spells, self.asker)
                        })
                        .count() as i32
            }
            _ => return None,
        })
    }
}

fn selects_scoped_partition(what: &ObjectSelector) -> bool {
    match what {
        ObjectSelector::Selected | ObjectSelector::Unselected => true,
        ObjectSelector::Union(members) => members.iter().all(selects_scoped_partition),
        _ => false,
    }
}

/// CR 106.1, 608.2d. Pick a multiset in color order. Only the complete
/// output enters the pool, before the next instruction runs.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ManaSplit {
    pub(crate) remaining: u8,
    colors: Colors,
    restriction: Option<ManaRestriction>,
    pub(crate) selected: [u8; 6],
}

impl ManaSplit {
    pub(super) fn new(amount: i32, colors: &Colors, restriction: &Option<ManaRestriction>) -> Self {
        Self {
            remaining: amount.clamp(0, u8::MAX as i32) as u8,
            colors: colors.clone(),
            restriction: restriction.clone(),
            selected: [0; 6],
        }
    }

    fn output(&self, amounts: [u8; 6]) -> Mana {
        match &self.restriction {
            Some(r) => Mana::restricted_to(r.clone(), amounts),
            None => Mana {
                mana: amounts,
                ..Default::default()
            },
        }
    }

    pub(crate) fn chosen_mana(&self) -> Mana {
        self.output(self.selected)
    }

    pub(super) fn pick(&mut self, mode: usize) -> Option<()> {
        let color = *self.colors.iter().nth(mode)?;
        self.selected[color as usize] += 1;
        self.remaining -= 1;
        self.colors.retain(|c| *c >= color);
        Some(())
    }

    pub(crate) fn progress(&self) -> String {
        let mut text = format!("{} remaining", self.remaining);
        for (symbol, count) in ["W", "U", "B", "R", "G", "C"]
            .into_iter()
            .zip(self.selected)
        {
            if count > 0 {
                text.push_str(&format!(", {count}{{{symbol}}} chosen"));
            }
        }
        text
    }

    pub(super) fn step_choices(&self) -> impl Iterator<Item = Mana> + '_ {
        self.colors
            .iter()
            .map(|&color| self.output(Mana::single(color).mana))
    }

    pub(super) fn completed(&self) -> Option<Mana> {
        if self.remaining > 0 && self.colors.len() > 1 {
            return None;
        }
        let mut amounts = self.selected;
        if let Some(color) = self.colors.first() {
            amounts[*color as usize] += self.remaining;
        }
        Some(self.output(amounts))
    }

    pub(super) fn advance(self: Box<Self>, frame: &mut Frame) -> Option<Decision> {
        if let Some(mana) = self.completed() {
            frame.program.edit().push_front(Effect::add_mana(mana));
            return None;
        }
        let options = self
            .step_choices()
            .map(|mana| vec![Effect::add_mana(mana)])
            .collect();
        frame.mana_split = Some(self);
        Some(Decision::ChooseOption {
            player: frame.actor,
            options,
        })
    }
}

/// Announce the generic sides of monocolored hybrids before discounting
/// them (CR 118.13, 118.7a). The other hybrid symbols owe a colored pip
/// either way and can use the ordinary mana payment matcher.
fn object_mana_payment(cost: ManaCost, discount: u8) -> PaymentCost {
    let cost = cost.with_x(0);
    let hybrids = cost.monocolored_hybrid();
    if hybrids.is_empty() {
        return PaymentCost::Mana(cost.reduced_generic(discount));
    }
    let mut obligations = BTreeSet::from([[0u8; 7]]);
    for &color in hybrids {
        obligations = obligations
            .into_iter()
            .flat_map(|pips| {
                let mut colored = pips;
                colored[color as usize] = colored[color as usize].saturating_add(1);
                let mut generic = pips;
                generic[Color::Generic as usize] =
                    generic[Color::Generic as usize].saturating_add(2);
                [colored, generic]
            })
            .collect();
    }
    PaymentCost::AnyOf(
        obligations
            .into_iter()
            .map(|pips| {
                PaymentCost::Mana(
                    cost.clone()
                        .with_announced_hybrid(hybrids.len(), pips, false)
                        .reduced_generic(discount),
                )
            })
            .collect(),
    )
}

fn select_union<T: PartialEq>(
    members: &[ObjectSelector],
    select: impl FnMut(&ObjectSelector) -> Vec<T>,
) -> Vec<T> {
    let mut selected = Vec::new();
    for value in members.iter().flat_map(select) {
        if !selected.contains(&value) {
            selected.push(value);
        }
    }
    selected
}

/// Where a countered spell goes (CR 701.6a, 614.1a).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CounterFate {
    Graveyard,
    Exile,
    Hand,
    LibraryTop,
}

impl From<CounterDestination> for CounterFate {
    fn from(destination: CounterDestination) -> Self {
        match destination {
            CounterDestination::Hand => Self::Hand,
            CounterDestination::LibraryTop => Self::LibraryTop,
        }
    }
}

impl Game {
    fn conjure_into(&mut self, player: PlayerId, names: &[String], zone: ZoneType) {
        use crate::state::game_object::Card;
        self.remember_decklist(player, &[]);
        let mut created = smallvec::SmallVec::<[_; 9]>::new();
        for name in names {
            let id = self.state.id_gen_mut().next_id();
            let Some(object) = default_content_pack().instantiate(name, player, id) else {
                continue;
            };
            let card = Card::of(&object);
            let definition = card.definition;
            let object = self.add_object(object);
            created.push(self.state.register_conjured_card(object, card));
            self.remember_conjured_card(player, definition);
        }
        // Capture classifies each move by deck membership.
        self.state.extend_deck(player, &created);
        let mut placed = Vec::with_capacity(created.len());
        for card in created {
            let object = self.state.object_of(card);
            let definition = self.state.cards[card].definition;
            placed.push(object);
            self.state.place_object(object, player, zone);
            self.capture_object_move(object, None, Some(zone), player);
            self.emit(GameEvent::CardRevealed {
                owner: player,
                definition,
            });
        }
        if zone == ZoneType::Hand {
            self.remember_hand_minima(player, &placed);
        }
    }

    fn open_sealed_pack(&mut self, player: PlayerId) -> Option<Decision> {
        use super::decision::LibraryLook;
        use crate::state::{game_object::Card, player::SealedPacks};
        const CUBE_BOOSTER_PACK_SIZE: usize = 15;

        let packs = self.state.sealed_packs()?;
        let source = packs.source.clone();
        let names: Vec<_> = match source.as_ref() {
            SealedPacks::Packs { seats } => {
                let pack = seats[player.0].get(packs.opened[player.0])?;
                self.state.sealed_packs_mut()?.opened[player.0] += 1;
                pack.iter().collect()
            }
            SealedPacks::Cube { pool } => rand::seq::index::sample(
                self.state.rng_mut(),
                pool.len(),
                CUBE_BOOSTER_PACK_SIZE.min(pool.len()),
            )
            .into_iter()
            .map(|index| &pool[index])
            .collect(),
        };
        let mut pool = Vec::with_capacity(names.len());
        for name in names {
            let object = default_content_pack().instantiate(
                name,
                player,
                self.state.id_gen_mut().next_id(),
            )?;
            let card = Card::of(&object);
            let definition = card.definition;
            let object = self.add_object(object);
            self.state.register_pack_card(object, card);
            pool.push(object);
            self.emit(GameEvent::CardRevealed {
                owner: player,
                definition,
            });
        }
        Some(Decision::SelectObjects {
            origin: SelectionOrigin::OutsideGame,
            player,
            from: None,
            candidates: pool.clone(),
            pool,
            look: Some(LibraryLook::Revealed),
            selected: Vec::new(),
            max_total_mana_value: None,
            slots: None,
            min: 1,
            max: 1,
            may: false,
            distinct_names: false,
            distinct_powers: false,
            effects: vec![Effect::move_to(ObjectSelector::Selected, ZoneType::Hand)],
            if_declined: Vec::new(),
            walk: None,
        })
    }

    /// A spell uses the characteristics of the face being cast.
    pub(super) fn spell_targeting_source(
        &self,
        controller: PlayerId,
        face: &PrintedCharacteristics,
    ) -> TargetingSource {
        TargetingSource {
            source_is_spell: true,
            ..self.face_targeting_source(controller, face)
        }
    }

    pub(super) fn face_targeting_source(
        &self,
        controller: PlayerId,
        face: &PrintedCharacteristics,
    ) -> TargetingSource {
        TargetingSource::from_face(
            controller,
            face,
            face.color_bits() | self.global_added_colors(),
        )
    }

    /// At retargeting and resolution (CR 115.7, 608.2b), the stack object
    /// distinguishes a spell from an ability, even one triggered by casting it.
    pub(super) fn stack_targeting_source(
        &self,
        stacked: &StackObject,
        copy_face: Option<&Object>,
    ) -> TargetingSource {
        match stacked {
            StackObject::Spell(spell) => {
                let face = copy_face.unwrap_or_else(|| &self.state[spell.object]);
                self.spell_targeting_source(spell.controller, face)
            }
            StackObject::ActivatedAbility(_) | StackObject::TriggeredAbility(_) => {
                self.ability_targeting_source(stacked.controller(), stacked.effect_source())
            }
        }
    }

    pub(super) fn ability_targeting_source(
        &self,
        controller: PlayerId,
        source: Option<AbilitySource>,
    ) -> TargetingSource {
        match source {
            Some(source) => self.targeting_source(controller, source.object()),
            // A dungeon room ability has no source object (CR 309.4).
            None => TargetingSource::dungeon_room(controller),
        }
    }

    /// An ability keeps its source's qualities, including those of a departed
    /// spell, without becoming a spell itself (CR 113.3, 115.9).
    pub(super) fn targeting_source(
        &self,
        controller: PlayerId,
        source: ObjectId,
    ) -> TargetingSource {
        let qualities = if let Some(id) = self.state.permanent_of(source) {
            TargetingSource::layered(controller, &self.layer_view(id))
        } else if let Some(lki) = self.object_lki(source) {
            TargetingSource::from_lki(controller, lki)
        } else if self.spell_on_stack(source).is_some() {
            self.spell_targeting_source(controller, &self.state[source])
        } else if let Some(spell) = self.state.spell_lki.get(&source) {
            let printing = self.state.recorded_spell_printing(source, spell.profile);
            TargetingSource {
                source_is_spell: true,
                ..TargetingSource::from_face(controller, printing, Color::bits(&spell.colors))
            }
        } else {
            self.face_targeting_source(controller, self.state.source_base(source).1)
        };
        TargetingSource {
            from_ability: true,
            ..qualities
        }
    }

    /// Protection on a permanent applies to damage, enchant/equip, blocks,
    /// and targeting alike. Resolve source qualities only for a protected object.
    pub(super) fn protected_from(&self, permanent: PermanentId, source: &TargetingSource) -> bool {
        let protected = self.state.permanents[permanent]
            .as_ref()
            .expect("live protected permanent")
            .controller;
        self.layer_view(permanent)
            .static_abilities
            .iter()
            .any(|ability| source.is_warded_off_by(ability, protected))
    }

    pub(super) fn protected_from_permanent(
        &self,
        recipient: PermanentId,
        source: PermanentId,
    ) -> bool {
        let controller = self.state.permanents[source]
            .as_ref()
            .expect("live protection source")
            .controller;
        let source = TargetingSource::layered(controller, &self.layer_view(source));
        self.protected_from(recipient, &source)
    }

    pub(crate) fn permanent_power_or_lki(&self, object: ObjectId) -> Option<i32> {
        self.object_property_or_lki(object, ObjectProperty::Power)
            .map(PropertyValue::count)
    }

    fn object_property_or_lki(
        &self,
        object: ObjectId,
        property: ObjectProperty,
    ) -> Option<PropertyValue> {
        self.state
            .permanent_of(object)
            .map(|id| self.permanent_property(id, property, || self.layer_view(id)))
            .or_else(|| {
                self.object_lki(object)
                    .map(|lki| self.departed_property(lki, property))
            })
    }

    // CR 115.3: an object targeted by several clauses contributes only
    // once to a property read over the whole group.
    pub(super) fn target_contributes(
        selector: &ObjectSelector,
        previous: &[Target],
        target: Target,
    ) -> bool {
        !matches!(selector, ObjectSelector::AllTargets) || !previous.contains(&target)
    }

    /// A target permanent's or spell's property as it is, or as it last
    /// existed (CR 608.2h). A spell's power and toughness are not read.
    fn target_property(&self, target: Target, property: ObjectProperty) -> Option<PropertyValue> {
        match target {
            Target::Permanent(id) => self.with_permanent_or_lki(
                id,
                |_| self.permanent_property(id, property, || self.layer_view(id)),
                |lki| self.departed_property(lki, property),
            ),
            Target::StackSpell(object) => {
                let spell = self.spell_info(object)?;
                let printing = || self.state.recorded_spell_printing(object, spell.profile);
                match property {
                    ObjectProperty::ManaValue => {
                        Some(PropertyValue::Number(i32::from(spell.mana_value)))
                    }
                    ObjectProperty::AnnouncedX => Some(PropertyValue::Number(i32::from(spell.x))),
                    ObjectProperty::ManaSpent => {
                        Some(PropertyValue::Number(i32::from(spell.spent.total())))
                    }
                    ObjectProperty::ColorsSpent => {
                        Some(PropertyValue::Number(i32::from(spell.spent.colors())))
                    }
                    ObjectProperty::ManaSymbols(color) => Some(PropertyValue::Number(
                        Self::symbols_in(&printing().mana_cost, color),
                    )),
                    ObjectProperty::Colors => Some(PropertyValue::colors(&spell.colors)),
                    ObjectProperty::ColorCombination => {
                        Some(PropertyValue::color_combination(&spell.colors))
                    }
                    ObjectProperty::CardTypes => Some(PropertyValue::card_types(&printing().types)),
                    ObjectProperty::PermanentTypes => {
                        Some(PropertyValue::permanent_types(&printing().types))
                    }
                    ObjectProperty::Keywords(listed) => {
                        Some(PropertyValue::keywords(printing().keywords, listed))
                    }
                    _ => None,
                }
            }
            Target::GraveyardCard(object) | Target::ExiledCard(object) => {
                self.card_property(object, property).or_else(|| {
                    // CR 608.2h: a card that already left the graveyard during this
                    // resolution (e.g. Reanimate) is read by its graveyard printed
                    // characteristics (X = 0, ignoring any battlefield copy state).
                    let (_, printed) = self.state.objects.retained_base(object)?;
                    Some(Self::printing_property(
                        printed,
                        property,
                        || printed.mana_cost.as_ref().map_or(0, |cost| cost.mana_value),
                        || (printed.power.unwrap_or(0), printed.toughness.unwrap_or(0)),
                    ))
                })
            }
            _ => None,
        }
    }

    pub(super) fn permanent_property<
        V: std::ops::Deref<Target = super::statics::Characteristics>,
    >(
        &self,
        id: PermanentId,
        property: ObjectProperty,
        view: impl FnOnce() -> V,
    ) -> PropertyValue {
        match property {
            ObjectProperty::Power => PropertyValue::Number(view().power),
            ObjectProperty::BasePower => PropertyValue::Number(view().base_power),
            ObjectProperty::Toughness => PropertyValue::Number(view().toughness),
            ObjectProperty::ManaValue => PropertyValue::Number(self.permanent_mana_value(id)),
            ObjectProperty::DamageDealtThisTurn => PropertyValue::Number(
                self.state.permanents[id]
                    .as_ref()
                    .map_or(0, |p| self.state.turn.damage_received_by(p.object))
                    as i32,
            ),
            ObjectProperty::CrewersThisTurn => PropertyValue::Number(
                self.state.permanents[id]
                    .as_ref()
                    .map_or(0, |p| self.state.turn.crewers_of(p.object)) as i32,
            ),
            ObjectProperty::AnnouncedX => PropertyValue::Number(0),
            ObjectProperty::UnlockedDoors => {
                PropertyValue::Number(Self::unlocked_doors(&self.live_permanent(id).designations))
            }
            // CR 601.2h: the mana spent to cast it stays with the permanent
            // its spell became; a permanent put onto the battlefield spent none.
            ObjectProperty::ManaSpent => PropertyValue::Number(
                self.live_permanent(id)
                    .spell_entry
                    .as_ref()
                    .and_then(|entry| entry.payment.as_ref())
                    .map_or(0, |paid| i32::from(paid.total())),
            ),
            ObjectProperty::ColorsSpent => PropertyValue::Number(
                self.live_permanent(id)
                    .spell_entry
                    .as_ref()
                    .and_then(|entry| entry.payment.as_ref())
                    .map_or(0, |paid| i32::from(paid.colors())),
            ),
            ObjectProperty::ManaSymbols(color) => PropertyValue::Number(Self::symbols_in(
                &self
                    .copiable_printed(self.live_permanent(id).object)
                    .mana_cost,
                color,
            )),
            ObjectProperty::CardTypes => PropertyValue::card_types(&view().types),
            ObjectProperty::PermanentTypes => PropertyValue::permanent_types(&view().types),
            ObjectProperty::Keywords(listed) => {
                let view = view();
                PropertyValue::keywords(view.keyword_abilities(&view.static_abilities), listed)
            }
            ObjectProperty::Colors => PropertyValue::colors(&view().colors),
            ObjectProperty::ColorCombination => PropertyValue::color_combination(&view().colors),
            ObjectProperty::BasicLandTypes => PropertyValue::basic_land_types(&view().subtypes),
            ObjectProperty::Subtypes(category) => {
                let view = view();
                PropertyValue::subtypes(category, &view.subtypes, view.has_all_creature_types())
            }
            ObjectProperty::Counters(kind) => PropertyValue::Number(
                self.state.permanents[id]
                    .as_ref()
                    .map_or(0, |permanent| permanent.counter_count(kind)),
            ),
            ObjectProperty::TotalCounters => PropertyValue::Number(
                self.state.permanents[id]
                    .as_ref()
                    .map_or(0, |permanent| permanent.counters.total()),
            ),
            ObjectProperty::CounterKinds => PropertyValue::counter_kinds(
                &self.state.permanents[id]
                    .as_ref()
                    .expect("a selected permanent exists")
                    .counters,
            ),
        }
    }

    /// CR 709.5: how many of a Room's doors its designations record unlocked.
    fn unlocked_doors(designations: &PermanentDesignations) -> i32 {
        RoomDoor::ALL
            .iter()
            .filter(|door| designations.has(door.designation()))
            .count() as i32
    }

    fn symbols_in(cost: &Option<ManaCost>, color: Color) -> i32 {
        cost.as_ref()
            .map_or(0, |cost| cost.symbols_of(&BTreeSet::from([color])) as i32)
    }

    fn departed_property(&self, lki: &PermanentLki, property: ObjectProperty) -> PropertyValue {
        match property {
            ObjectProperty::DamageDealtThisTurn => {
                PropertyValue::Number(self.state.turn.damage_received_by(lki.object) as i32)
            }
            ObjectProperty::CrewersThisTurn => {
                PropertyValue::Number(self.state.turn.crewers_of(lki.object) as i32)
            }
            ObjectProperty::Power => PropertyValue::Number(lki.power),
            ObjectProperty::BasePower => PropertyValue::Number(lki.power),
            ObjectProperty::Toughness => PropertyValue::Number(lki.toughness),
            ObjectProperty::ManaValue => {
                PropertyValue::Number(i32::from(lki.battlefield.mana_value))
            }
            ObjectProperty::UnlockedDoors => {
                PropertyValue::Number(Self::unlocked_doors(&lki.designations))
            }
            ObjectProperty::AnnouncedX
            | ObjectProperty::ManaSpent
            | ObjectProperty::ColorsSpent
            | ObjectProperty::ManaSymbols(_) => PropertyValue::Number(0),
            ObjectProperty::CardTypes => PropertyValue::card_types(&lki.battlefield.types),
            ObjectProperty::PermanentTypes => {
                PropertyValue::permanent_types(&lki.battlefield.types)
            }
            ObjectProperty::Keywords(listed) => PropertyValue::keywords(lki.keywords, listed),
            ObjectProperty::Colors => PropertyValue::colors(&lki.battlefield.colors),
            ObjectProperty::ColorCombination => {
                PropertyValue::color_combination(&lki.battlefield.colors)
            }
            ObjectProperty::BasicLandTypes => {
                PropertyValue::basic_land_types(&lki.battlefield.subtypes)
            }
            ObjectProperty::Subtypes(category) => PropertyValue::subtypes(
                category,
                &lki.battlefield.subtypes,
                lki.creature_types.is_all(),
            ),
            ObjectProperty::Counters(kind) => PropertyValue::Number(lki.counters.get(kind)),
            ObjectProperty::TotalCounters => PropertyValue::Number(lki.counters.total()),
            ObjectProperty::CounterKinds => PropertyValue::counter_kinds(&lki.counters),
        }
    }

    /// A card read as printed once the appearance named is gone, as a card
    /// that left exile had no other values there.
    fn departed_card_property(
        &self,
        object: ObjectId,
        property: ObjectProperty,
    ) -> Option<PropertyValue> {
        let (_, printing) = self.state.objects.retained_base(object)?;
        Some(Self::printing_property(
            printing,
            property,
            || {
                printing
                    .mana_cost
                    .as_ref()
                    .map_or(0, |cost| cost.mana_value)
            },
            || (printing.power.unwrap_or(0), printing.toughness.unwrap_or(0)),
        ))
    }

    pub(super) fn card_property(
        &self,
        object: ObjectId,
        property: ObjectProperty,
    ) -> Option<PropertyValue> {
        let added_colors = if matches!(
            property,
            ObjectProperty::Colors | ObjectProperty::ColorCombination
        ) {
            self.global_added_colors()
        } else {
            0
        };
        self.card_property_with_pt(object, property, added_colors, || self.object_pt(object))
    }

    pub(super) fn card_property_with_pt(
        &self,
        object: ObjectId,
        property: ObjectProperty,
        added_colors: u8,
        pt: impl FnOnce() -> (i32, i32),
    ) -> Option<PropertyValue> {
        self.state.card_of(object)?;
        // Counters belong to the object, wherever it is (CR 122.1).
        let counters = || self.state.object_counters.get(&object);
        match property {
            ObjectProperty::Colors | ObjectProperty::ColorCombination => {
                // CR 613.1e: global effects can add colors outside the battlefield.
                let mut colors = self.state[object].colors();
                colors.extend(
                    crate::state::mana::Color::COLORS
                        .into_iter()
                        .filter(|color| added_colors & color.bit() != 0),
                );
                return Some(if property == ObjectProperty::Colors {
                    PropertyValue::colors(&colors)
                } else {
                    PropertyValue::color_combination(&colors)
                });
            }
            ObjectProperty::Counters(kind) => {
                let count = counters().map_or(0, |counters| counters.get(kind));
                return Some(PropertyValue::Number(count));
            }
            ObjectProperty::TotalCounters => {
                let total = counters().map_or(0, |counters| counters.total());
                return Some(PropertyValue::Number(total));
            }
            _ => {}
        }
        Some(Self::printing_property(
            &self.state[object],
            property,
            || self.object_mana_value(object),
            pt,
        ))
    }

    fn printing_property(
        card: &PrintedCharacteristics,
        property: ObjectProperty,
        mana_value: impl FnOnce() -> u8,
        pt: impl FnOnce() -> (i32, i32),
    ) -> PropertyValue {
        match property {
            ObjectProperty::ManaValue => PropertyValue::Number(i32::from(mana_value())),
            ObjectProperty::AnnouncedX
            | ObjectProperty::UnlockedDoors
            | ObjectProperty::ManaSpent
            | ObjectProperty::ColorsSpent => PropertyValue::Number(0),
            ObjectProperty::ManaSymbols(color) => {
                PropertyValue::Number(Self::symbols_in(&card.mana_cost, color))
            }
            ObjectProperty::CardTypes => PropertyValue::card_types(&card.types),
            ObjectProperty::PermanentTypes => PropertyValue::permanent_types(&card.types),
            ObjectProperty::Keywords(listed) => PropertyValue::keywords(card.keywords, listed),
            ObjectProperty::Colors => PropertyValue::colors(&card.colors()),
            ObjectProperty::ColorCombination => PropertyValue::color_combination(&card.colors()),
            ObjectProperty::BasicLandTypes => PropertyValue::basic_land_types(&card.subtypes),
            ObjectProperty::Subtypes(category) => {
                PropertyValue::subtypes(category, &card.subtypes, card.has_all_creature_types())
            }
            ObjectProperty::Power | ObjectProperty::BasePower => PropertyValue::Number(pt().0),
            ObjectProperty::Toughness => PropertyValue::Number(pt().1),
            ObjectProperty::Counters(_)
            | ObjectProperty::TotalCounters
            | ObjectProperty::DamageDealtThisTurn
            | ObjectProperty::CrewersThisTurn => PropertyValue::Number(0),
            ObjectProperty::CounterKinds => PropertyValue::counter_kinds(&Default::default()),
        }
    }

    /// Resolve a quantity against the frame's targets, payments and instruction results.
    pub(crate) fn effect_value(&self, value: &EffectValue, frame: &Frame) -> i32 {
        self.effect_value_in(value, frame, None, Asker::Frame(frame))
    }

    /// Resolve a quantity with `controller` as "you", for a chooser in an
    /// "each player chooses" walk.
    pub(super) fn effect_value_for(
        &self,
        value: &EffectValue,
        frame: &Frame,
        controller: PlayerId,
    ) -> i32 {
        let env = GameValueEnv {
            controller,
            ..GameValueEnv::resolving(self, frame)
        };
        evaluate_value(&env, value)
    }

    /// A simultaneous instruction can read a different amount for each recipient.
    /// Other selectors still see the complete frame and the same pre-event board.
    pub(super) fn effect_value_in(
        &self,
        value: &EffectValue,
        frame: &Frame,
        slot: Option<ResolutionTarget>,
        asker: Asker<'_>,
    ) -> i32 {
        let env = GameValueEnv {
            slot,
            asker,
            ..GameValueEnv::resolving(self, frame)
        };
        evaluate_value(&env, value)
    }

    /// Evaluate an amount a pending ability reads from what paid its cost.
    pub(crate) fn paid_cost_value(
        &self,
        value: &EffectValue,
        controller: PlayerId,
        paid: &crate::state::payment::PaymentReceipt,
    ) -> i32 {
        let frame = Frame::from_env(
            FrameEnv {
                spent: paid.clone(),
                ..FrameEnv::new(controller)
            },
            Vec::new(),
        );
        self.effect_value(value, &frame)
    }

    pub(super) fn bound_value(
        &self,
        value: &EffectValue,
        controller: PlayerId,
        source: Option<ObjectId>,
        triggering: Option<TriggeringContext>,
    ) -> i32 {
        evaluate_value(
            &GameValueEnv::bound(self, controller, source, triggering),
            value,
        )
    }

    pub(super) fn spell_cost_value(
        &self,
        value: &EffectValue,
        controller: PlayerId,
        source: Option<ObjectId>,
        spell: &PrintedCharacteristics,
        announced_costs: &crate::state::stack_object::AnnouncedCosts,
    ) -> i32 {
        evaluate_value(
            &GameValueEnv {
                cast_spell: Some(spell),
                announced_costs: Some(announced_costs),
                ..GameValueEnv::bound(self, controller, source, None)
            },
            value,
        )
    }

    /// Evaluate a known printing without binding it to a physical card.
    pub(crate) fn printed_pt(
        &self,
        printing: &PrintedCharacteristics,
        you: PlayerId,
    ) -> (i32, i32) {
        self.off_battlefield_pt(printing, you, printing.pt_cda())
    }

    pub(super) fn printed_power(&self, printing: &PrintedCharacteristics, you: PlayerId) -> i32 {
        let power = printing.pt_cda().and_then(|(power, _)| power);
        self.printed_stat(printing, you, printing.power, power)
    }

    pub(super) fn off_battlefield_pt(
        &self,
        printing: &PrintedCharacteristics,
        you: PlayerId,
        cda: Option<(Option<&EffectValue>, Option<&EffectValue>)>,
    ) -> (i32, i32) {
        let (power, toughness) = cda.unwrap_or_default();
        (
            self.printed_stat(printing, you, printing.power, power),
            self.printed_stat(printing, you, printing.toughness, toughness),
        )
    }

    /// A characteristic-defining ability reads the retained printing in every zone (CR 604.3).
    fn printed_stat(
        &self,
        printing: &PrintedCharacteristics,
        controller: PlayerId,
        printed: Option<i32>,
        cda: Option<&EffectValue>,
    ) -> i32 {
        let Some(value) = cda else {
            return printed.unwrap_or(0);
        };
        evaluate_value(
            &GameValueEnv {
                affected_printing: Some(printing),
                ..GameValueEnv::bound(self, controller, None, None)
            },
            value,
        )
    }

    /// Evaluate a mana output or price with only its controller bound.
    pub(crate) fn controller_value(&self, value: &EffectValue, controller: PlayerId) -> i32 {
        self.bound_value(value, controller, None, None)
    }

    pub(crate) fn resolve_top_of_stack(&mut self) -> Result<(), AgentError> {
        // The resolving object stays on the stack until its final step
        // (CR 608.2m/n).
        let Some(stacked) = self.state.stack_objects.last().cloned() else {
            return Ok(());
        };
        let source = stacked.effect_source();
        let Some(targets) = self.resolution_targets(&stacked, source) else {
            // CR 702.103e: a bestowed spell with an illegal target is not
            // countered; it resolves as a creature spell.
            if let StackObject::Spell(spell) = &stacked {
                if spell
                    .spent
                    .was_cast_with(crate::state::permission::PlayKeyword::Bestow)
                {
                    let spell = spell.clone();
                    self.presentation_resolving(&stacked);
                    return self.resolve_spell_object(spell, source, Vec::new());
                }
            }
            if let StackObject::Spell(spell) = stacked {
                self.run_execution(
                    Frame {
                        batch: Some(self.event_batch(
                            EventBinding::Countered {
                                by: None,
                                exiled: Vec::new(),
                            },
                            [self.zone_move_proposal(
                                spell.object,
                                ZoneType::Graveyard,
                                ZoneEntry::default(),
                            )],
                        )),
                        ..Frame::new(spell.controller, Vec::new())
                    }
                    .with_root(RootCompletion::Continue),
                )?;
            } else {
                self.remove_stack_ability(stacked.id());
                self.presentation_ability_fizzled(&stacked);
            }
            return Ok(());
        };
        self.presentation_resolving(&stacked);
        match stacked {
            StackObject::Spell(spell) => self.resolve_spell_object(spell, source, targets),
            StackObject::ActivatedAbility(ability) => {
                self.resolve_activated_ability(ability, source, targets)
            }
            StackObject::TriggeredAbility(trigger) => {
                self.resolve_triggered_ability(trigger, targets)
            }
        }
    }

    /// CR 702.185a: the exact permanent the paid spell becomes is the
    /// subject of a once-only delayed trigger at the next end step.
    pub(super) fn schedule_warp_exile(&mut self, entered: ObjectId, controller: PlayerId) {
        use crate::state::ability::{DelayedExpiry, DelayedFrequency};
        self.add_delayed_trigger(DelayedTrigger {
            departed: None,
            remembered: Vec::new(),
            event: DelayedTriggerEvent::Whenever(Box::new(TriggerCondition::beginning_of(
                TurnStep::End,
                Actor::AnyPlayer,
            ))),
            controller,
            source_identity: AbilitySource::new(entered, Some(entered)),
            effects: DelayedEffects::new(vec![
                Effect::move_to(ObjectSelector::This, ZoneType::Exile),
                Effect::ForPlayer {
                    player: PlayerSelector::SourceOwner,
                    effects: vec![Effect::GrantPlay {
                        what: ObjectSelector::Moved,
                        until: PlayDuration::WhileInExileAfterThisTurn,
                        terms: Box::new(PlayTerms {
                            warped: true,
                            ..PlayTerms::default()
                        }),
                        to_owner: false,
                        keyword: None,
                    }],
                },
            ]),
            frequency: DelayedFrequency::Once,
            expiry: DelayedExpiry::Never,
            x: 0,
            source_transforms: None,
        });
    }

    /// Rebound (CR 702.88a): at the beginning of its owner's next upkeep, that
    /// player may cast the exiled card without paying its mana cost. The cast
    /// happens as the trigger resolves (CR 608.2g), so declining leaves it
    /// exiled for good.
    pub(super) fn schedule_rebound(&mut self, exiled: ObjectId) {
        use crate::state::ability::{DelayedExpiry, DelayedFrequency};
        let owner = self.state[exiled].owner;
        self.add_delayed_trigger(DelayedTrigger {
            departed: None,
            remembered: Vec::new(),
            event: DelayedTriggerEvent::Whenever(Box::new(TriggerCondition::beginning_of(
                TurnStep::Upkeep,
                Actor::You,
            ))),
            controller: owner,
            source_identity: AbilitySource::new(exiled, Some(exiled)),
            effects: DelayedEffects::new(vec![Effect::MayCast(Box::new(
                CastWindow::new(CastFrom::Objects(ObjectSelector::This)).free(),
            ))]),
            frequency: DelayedFrequency::Once,
            expiry: DelayedExpiry::Never,
            x: 0,
            source_transforms: None,
        });
    }

    /// CR 603.7a: "return it to your hand at the beginning of the next end
    /// step", for the exact card just exiled in place of the graveyard. A
    /// card that has since left exile is a new object (CR 400.7) and stays.
    /// The replacement's source owns the trigger (CR 603.7e).
    pub(super) fn schedule_exile_return(&mut self, exiled: ObjectId, source: ObjectId) {
        use crate::state::ability::{DelayedExpiry, DelayedFrequency};
        self.add_delayed_trigger(DelayedTrigger {
            departed: None,
            remembered: vec![crate::state::binding::ObjectBinding {
                object: exiled,
                selection: None,
                known_to: [PlayerId(0), PlayerId(1)]
                    .map(|viewer| self.view_for_seat(viewer).sees_printing(exiled)),
            }],
            event: DelayedTriggerEvent::Whenever(Box::new(TriggerCondition::beginning_of(
                TurnStep::End,
                Actor::AnyPlayer,
            ))),
            controller: self.state[exiled].owner,
            source_identity: AbilitySource::new(source, Some(source)),
            effects: DelayedEffects::new(vec![Effect::move_to(
                ObjectSelector::Remembered,
                ZoneType::Hand,
            )]),
            frequency: DelayedFrequency::Once,
            expiry: DelayedExpiry::Never,
            x: 0,
            source_transforms: None,
        });
    }

    /// CR 603.7a/g, 514.3a: sacrifice the permanent this spell became at the
    /// next cleanup, independent of its later abilities and controller.
    pub(super) fn schedule_cleanup_sacrifice(&mut self, entered: ObjectId, controller: PlayerId) {
        use crate::state::ability::{DelayedExpiry, DelayedFrequency};
        self.add_delayed_trigger(DelayedTrigger {
            departed: None,
            remembered: Vec::new(),
            event: DelayedTriggerEvent::Whenever(Box::new(TriggerCondition::beginning_of(
                TurnStep::Cleanup,
                Actor::AnyPlayer,
            ))),
            controller,
            source_identity: AbilitySource::new(entered, Some(entered)),
            effects: DelayedEffects::new(vec![Effect::Sacrifice {
                who: PlayerSelector::EachPlayer,
                what: ObjectSelector::This,
                optional: false,
                exploit: false,
            }]),
            frequency: DelayedFrequency::Once,
            expiry: DelayedExpiry::Never,
            x: 0,
            source_transforms: None,
        });
    }

    /// CR 702.109a: the exact permanent the dashed spell becomes returns to
    /// its owner's hand at the beginning of the next end step. The delayed
    /// trigger exists independently of the permanent's abilities.
    pub(super) fn schedule_dash_return(&mut self, entered: ObjectId, controller: PlayerId) {
        use crate::state::ability::{DelayedExpiry, DelayedFrequency};
        self.add_delayed_trigger(DelayedTrigger {
            departed: None,
            remembered: Vec::new(),
            event: DelayedTriggerEvent::Whenever(Box::new(TriggerCondition::beginning_of(
                TurnStep::End,
                Actor::AnyPlayer,
            ))),
            controller,
            source_identity: AbilitySource::new(entered, Some(entered)),
            effects: DelayedEffects::new(vec![Effect::move_to(
                ObjectSelector::This,
                ZoneType::Hand,
            )]),
            frequency: DelayedFrequency::Once,
            expiry: DelayedExpiry::Never,
            x: 0,
            source_transforms: None,
        });
    }

    /// CR 702.152a: "Sacrifice it at the beginning of the next end step."
    pub(super) fn schedule_blitz_sacrifice(&mut self, entered: ObjectId, controller: PlayerId) {
        use crate::state::ability::{DelayedExpiry, DelayedFrequency};
        self.add_delayed_trigger(DelayedTrigger {
            departed: None,
            remembered: Vec::new(),
            event: DelayedTriggerEvent::Whenever(Box::new(TriggerCondition::beginning_of(
                TurnStep::End,
                Actor::AnyPlayer,
            ))),
            controller,
            source_identity: AbilitySource::new(entered, Some(entered)),
            effects: DelayedEffects::new(vec![Effect::sacrifice_this()]),
            frequency: DelayedFrequency::Once,
            expiry: DelayedExpiry::Never,
            x: 0,
            source_transforms: None,
        });
    }

    fn resolve_spell_object(
        &mut self,
        spell: SpellOnStack,
        source: Option<AbilitySource>,
        targets: Vec<ResolutionTarget>,
    ) -> Result<(), AgentError> {
        let object = spell.object;
        use crate::state::bound_program::SegmentKind;
        let program = &spell.bound;
        let segments = program.segments();
        let main_count = segments.partition_point(|s| !matches!(s.kind(), SegmentKind::Splice(_)));
        let (main, splices) = segments.split_at(main_count);
        let mut targets = targets;
        let mut splice_targets = smallvec::SmallVec::<[Vec<ResolutionTarget>; 2]>::new();
        if !splices.is_empty() {
            splice_targets.resize_with(splices.len(), Vec::new);
            targets.retain(|slot| {
                let Some(splice) = usize::from(slot.clause.segment).checked_sub(main_count) else {
                    return true;
                };
                splice_targets[splice].push(*slot);
                false
            });
        }
        // CR 702.174b: the promised opponent gets the gift before the
        // spell's other effects.
        // A permanent spell's gift is a trigger on entry instead.
        let gift = spell
            .announced_costs
            .gift_promised()
            .filter(|_| !self.state[object].types.is_permanent())
            .map(|gift| {
                // CR 707.10: a copy gives the gift to the original's recipient.
                let player = if spell.gift_recipient == Some(spell.controller) {
                    PlayerSelector::You
                } else {
                    PlayerSelector::EachOpponent
                };
                Effect::GiveGift { to: player, gift }
            });
        let announced_costs = spell.announced_costs.for_copy();
        let env = FrameEnv {
            source_identity: source,
            announced_costs,
            cast_conditions: program.cast_conditions,
            x: i32::from(spell.x),
            spent: spell.spent,
            ..FrameEnv::new(spell.controller)
        };
        let mut frame = Frame::for_stack(env, main, 0, targets);
        if let Some(name) = frame.env.spent.creature_type() {
            frame.scope_mut().chosen_value =
                Some(Box::new(ValueChoice::CreatureType(name.to_owned())));
        }
        let mut frame = frame.with_root(RootCompletion::Spell {
            object,
            attach_to: None,
        });
        frame.prepend_effects(gift.into_iter());
        // CR 702.47: legality was checked for the entire spell. Execute
        // each text in a fresh scope, retaining its local clause numbering.
        // Only the last scope finishes the spell and moves its source.
        for (offset, (segment, local)) in splices.iter().zip(splice_targets).enumerate().rev() {
            let next = Frame {
                scope: frame.scope.clone(),
                ..Frame::for_stack(
                    Arc::clone(&frame.env),
                    std::slice::from_ref(segment),
                    (main_count + offset) as u16,
                    local,
                )
            };
            frame.append_segment(next);
        }
        self.run_execution(frame)
    }

    /// CR 725.1: waiting triggers have been discarded and stacked abilities
    /// cease to exist. All spells leave in one zone-change batch.
    fn exile_stack(&mut self) -> EventBatch {
        self.state
            .stack_objects_mut()
            .retain(|item| matches!(item, StackObject::Spell(_)));
        let moves: Vec<_> = self
            .state
            .stack_objects
            .iter()
            .rev()
            .filter_map(|spell| {
                Some(self.zone_move_proposal(
                    spell.source_object()?,
                    ZoneType::Exile,
                    Default::default(),
                ))
            })
            .collect();
        self.event_batch(EventBinding::None, moves)
    }

    /// Counter an activated or triggered ability: it is removed from the
    /// stack and does nothing (CR 701.6b).
    pub(crate) fn counter_ability(
        &mut self,
        id: PublicId,
        by: Option<ObjectId>,
    ) -> Option<StackObject> {
        if !self.counters_can_happen() {
            return None;
        }
        let ability = self.remove_stack_ability(id)?;
        self.emit(GameEvent::AbilityCountered {
            ability: id,
            source_object: ability.source_object(),
            controller: ability.controller(),
            by,
        });
        Some(ability)
    }

    /// Counter each counterable spell (CR 701.6a). Remember which spells this
    /// instruction exiles before replacements can change their destination.
    pub(crate) fn counter_spells(
        &self,
        spells: impl IntoIterator<Item = ObjectId>,
        by: Option<ObjectId>,
        fate: impl Fn(ObjectId) -> CounterFate,
    ) -> EventBatch {
        let mut exiled = Vec::new();
        let events: Vec<_> = spells
            .into_iter()
            .filter(|object| self.spell_can_be_countered(*object, by))
            .map(|object| {
                let (to, library_end) = match fate(object) {
                    CounterFate::Exile => {
                        exiled.push(object);
                        (ZoneType::Exile, None)
                    }
                    CounterFate::Graveyard => (ZoneType::Graveyard, None),
                    CounterFate::Hand => (ZoneType::Hand, None),
                    CounterFate::LibraryTop => (ZoneType::Library, Some(LibraryEnd::Top)),
                };
                self.zone_move_proposal(
                    object,
                    to,
                    ZoneEntry {
                        library_end,
                        ..ZoneEntry::default()
                    },
                )
            })
            .collect();
        self.event_batch(EventBinding::Countered { by, exiled }, events)
    }

    fn spell_can_be_countered(&self, object: ObjectId, by: Option<ObjectId>) -> bool {
        let Some(spell) = self.spell_on_stack(object) else {
            return false;
        };
        if !self.counters_can_happen() || spell.spent.spell_cant_be_countered() {
            return false;
        }
        if self
            .functioning_object_statics(object)
            .any(|ability| matches!(ability, StaticAbility::CantBeCountered))
            || self
                .state
                .effects
                .on(object)
                .any(|effect| matches!(&effect.modification,
                    Modification::GrantStatic(ability) if **ability == StaticAbility::CantBeCountered))
        {
            return false;
        }
        // "Spells you control can't be countered this turn" is a player's
        // granted static, so it covers spells cast afterwards too.
        // "Can't be countered by [spells]" only protects against a countering
        // spell (CR 701.6a); an ability from the same source still counters.
        let protects = |protection: &managym_state::card::UncounterableSpells, asker: Asker<'_>| {
            self.object_matches_predicate(object, &protection.predicate, asker)
                && protection.by_spells.as_ref().is_none_or(|by_spells| {
                    by.is_some_and(|source| {
                        self.spell_on_stack(source).is_some()
                            && self.object_matches_predicate(source, by_spells, Asker::Rules)
                    })
                })
        };
        let granted = self.player_effects(spell.controller).any(|effect| {
            matches!(&effect.modification, Modification::GrantStatic(ability)
                if matches!(&**ability, StaticAbility::SpellsCantBeCountered(protection)
                    if protection.who.includes(spell.controller, spell.controller)
                        && protects(protection, Asker::Rules)))
        });
        !granted
            && !self.has_functioning_static(None, |source, ability| {
                matches!(ability, StaticAbility::SpellsCantBeCountered(protection)
                    if protection.who.includes(source.controller, spell.controller)
                        && protects(protection, Asker::Source(source.object)))
            })
    }

    /// CR 607.1a, 607.5: exact creating object and ability set for a linked
    /// exile write or linked read.
    ///
    /// Layer-6 granted or inherited abilities carry `acquired: Some(grant_key)`
    /// (`AbilitySet::Acquired(grant_key)`) so abilities acquired together
    /// through one effect pair with each other and never with the permanent's
    /// printed abilities or any other grant; printed and Layer-1 copied
    /// abilities carry `acquired: None` and derive `AbilitySet::Printed(def)`
    /// here.
    pub(crate) fn linked_ability_source(
        &self,
        frame: &Frame,
    ) -> Option<crate::state::ability::LinkedAbilitySource> {
        let creator = frame.source_ref()?;
        let set = match frame.env.acquired {
            Some(key) => crate::state::ability::AbilitySet::Acquired(key),
            // Triggered and activated frames record `ability_face`; a spell
            // frame falls back to the source's face now.
            None => match frame.env.ability_face {
                Some(face) => Self::printed_set(face),
                None => self.printed_ability_set(creator),
            },
        };
        Some(crate::state::ability::LinkedAbilitySource { creator, set })
    }

    /// The link of `object`'s printed abilities (CR 607.2a), as its static
    /// abilities read cards exiled with it.
    pub(crate) fn linked_to_printed(
        &self,
        object: ObjectId,
    ) -> crate::state::ability::LinkedAbilitySource {
        crate::state::ability::LinkedAbilitySource {
            creator: object,
            set: self.printed_ability_set(object),
        }
    }

    /// What the ability on `object` that brought `linked_set` with it names as
    /// exiled; without one, the set of the object's printed abilities.
    pub(crate) fn linked_with(
        &self,
        object: ObjectId,
        linked_set: Option<AbilitySet>,
    ) -> crate::state::ability::LinkedAbilitySource {
        linked_set.map_or_else(
            || self.linked_to_printed(object),
            |set| crate::state::ability::LinkedAbilitySource {
                creator: object,
                set,
            },
        )
    }

    /// The printed ability set of `object`'s face now (or as it last
    /// existed), else its base card (CR 607.1a).
    pub(crate) fn printed_ability_set(
        &self,
        object: ObjectId,
    ) -> crate::state::ability::AbilitySet {
        Self::printed_set(
            self.observed_source_definition(object)
                .unwrap_or_else(|| self.state.source_base(object).0),
        )
    }

    /// The abilities printed on `face`'s card share one set: both faces of a
    /// transforming card are printed on one object, so an ability of either
    /// face is linked to the other's exiles (CR 607.2a; Jacob Hauken,
    /// Inspector's exiles are Hauken's Insight's "cards exiled with this
    /// permanent").
    pub(crate) fn printed_set(face: CardDefId) -> crate::state::ability::AbilitySet {
        crate::state::ability::AbilitySet::Printed(default_content_pack().card_of_face(face))
    }

    /// Whether `exiled` was exiled by the ability linked to `linked`: the
    /// same exact object and the same printed face or acquiring effect
    /// (CR 607.2a, 607.5, 400.7).
    pub(crate) fn exiled_with(
        &self,
        linked: crate::state::ability::LinkedAbilitySource,
        exiled: ObjectId,
    ) -> bool {
        self.state
            .exile_links
            .iter()
            .any(|link| link.exiled_object == exiled && link.linked_source() == linked)
    }

    /// The face an ability on the stack came from: the card as it stands
    /// while that face is up, else that face's row (the card has turned over
    /// or left since; the ability exists independently, CR 113.7a).
    pub(crate) fn source_face(
        &self,
        object: ObjectId,
        face: CardDefId,
    ) -> Option<&std::sync::Arc<PrintedCharacteristics>> {
        if let Ok(current) = self.state.object(object) {
            if let Some((values, _)) = self.state.effects.copy_on(object) {
                if values.definition_id == face.catalog_id() {
                    return Some(&values.definition.printed);
                }
            }
            if current.definition_id == face {
                return Some(current.copiable_face());
            }
        } else if let Some(values) = self.state.object_lki.retained_form(object) {
            if values.definition_id == face.catalog_id() {
                return Some(&values.definition.printed);
            }
        }
        let (base, printed) = self.state.objects.get(object.slot())?.retained_definition();
        if base == face {
            Some(printed)
        } else {
            default_content_pack()
                .definition(face)
                .map(|row| &row.printed)
        }
    }

    fn resolve_activated_ability(
        &mut self,
        ability: ActivatedAbilityOnStack,
        source: Option<AbilitySource>,
        targets: Vec<ResolutionTarget>,
    ) -> Result<(), AgentError> {
        let counted_key = ability
            .ability_key()
            .filter(|_| ability.bound.effects().any(Effect::reads_resolution_count));
        let resolutions_this_turn = counted_key
            .map(|key| self.state.record_ability_resolution(key))
            .unwrap_or(0);
        let program = if ability.program {
            ability.bound.effects().cloned().collect()
        } else {
            Vec::new()
        };
        // CR 113.7a: an activated ability exists independently of its source.
        // Source-relative effects still require the original battlefield object;
        // independent effects (such as drawing) resolve after that object leaves.
        // CR 607.5: a retained ability reads the set it brought with it.
        let (linked_face, linked_grant) = match ability.linked_set {
            Some(AbilitySet::Printed(face)) => (face, None),
            Some(AbilitySet::Acquired(key)) => (ability.source_definition_id, Some(key)),
            None => (ability.source_definition_id, None),
        };
        let env = FrameEnv {
            program,
            copiable_ability: ability.copiable_ability,
            source_identity: source,
            inherited_from: ability.inherited_from,
            source_transforms: ability.source_transforms,
            x: ability.x,
            spent: ability.paid,
            attached: ability.attached,
            grantor: ability
                .acquired
                .and_then(|grant| grant.attachment)
                .map(|attachment| attachment.grantor),
            acquired: linked_grant.or(ability.acquired.map(|grant| grant.key)),
            // The face it was activated from: a linked exile pairs with that
            // face's abilities even if the source turns over first (CR 607.2a).
            ability_face: Some(linked_face),
            resolutions_this_turn,
            ..FrameEnv::new(ability.controller)
        };
        let frame = Frame::for_stack(env, ability.bound.segments(), 0, targets);
        self.run_execution(frame.with_root(RootCompletion::Ability(ability.id)))
    }

    fn resolve_triggered_ability(
        &mut self,
        triggered: TriggeredAbilityOnStack,
        targets: Vec<ResolutionTarget>,
    ) -> Result<(), AgentError> {
        let source_controller = triggered
            .source_lki
            .as_ref()
            .map(|lki| lki.controller)
            .unwrap_or(triggered.controller);
        let rule = stacked_trigger_rule(&triggered);
        let entered_attached_to = match rule.event {
            TriggerCarrier::Condition(TriggerCondition::EntersTheBattlefield {
                subject: TriggerSubject::This,
                ..
            }) => triggered
                .source_lki
                .as_ref()
                .and_then(|lki| lki.attached_to)
                .and_then(AttachmentTarget::object)
                .filter(|_| {
                    rule.bound_reads(&triggered.bound)
                        .reads(ContextMask::SOURCE_ATTACHMENT)
                }),
            _ => None,
        };
        let project_program = stacked_trigger_needs_program(&triggered, rule);
        let effects = || triggered.bound.effects();
        let intervening_if = rule.intervening_if.cloned();
        let reads_resolution_count = effects().any(Effect::reads_resolution_count);
        let ability_key = triggered.ability_key();
        let copiable_ability = match rule.event {
            TriggerCarrier::Condition(condition) if effects().any(Effect::retains_copy_ability) => {
                Some(Arc::new(CopyException::GrantTriggered(Box::new(
                    TriggeredAbility {
                        condition: condition.clone(),
                        intervening_if: intervening_if.clone(),
                        program: rule.program.clone(),
                    },
                ))))
            }
            _ => None,
        };

        let occurrence = triggered.occurrence;
        let env = FrameEnv {
            program: if project_program {
                effects().cloned().collect()
            } else {
                Vec::new()
            },
            copiable_ability,
            entered_attached_to,
            source_identity: occurrence.source_identity,
            follows_departure: occurrence.follows_departure,
            inherited_from: occurrence.inherited_from,
            source_transforms: triggered.source_transforms,
            announced_costs: occurrence.announced_costs,
            triggering_amount: occurrence.triggering_amount,
            triggering_modes: occurrence.triggering_modes,
            x: occurrence.x,
            spent: occurrence.spent,
            context: occurrence.context,
            triggering_player: occurrence.player,
            attacked: occurrence.attacked,
            ability_key,
            ability_face: ability_key.and(triggered.source_definition_id),
            // A granted trigger reads its grantor while that permanent is
            // still on the battlefield (CR 109.2, 400.7).
            grantor: occurrence
                .acquired
                .and_then(crate::state::ability::GrantKey::grantor)
                .and_then(|grantor| self.permanent_object(grantor)),
            acquired: occurrence.acquired,
            ..FrameEnv::new(occurrence.controller)
        };
        let mut frame = Frame::for_stack(env, triggered.bound.segments(), 0, targets)
            .with_root(RootCompletion::Ability(triggered.id));
        if !occurrence.remembered.is_empty() {
            frame.scope_mut().remembered = occurrence.remembered.into();
        }
        // CR 603.4: recheck before counting a resolution. The frame keeps
        // the spell's kicker choice even if its permanent has since left.
        if intervening_if.as_ref().is_some_and(|condition| {
            !self.check_condition(condition, source_controller, Some(&frame))
        }) {
            self.presentation_resolution_cancelled();
            self.remove_stack_ability(triggered.id);
            return Ok(());
        }

        if let Some(key) = ability_key.filter(|_| reads_resolution_count) {
            frame.env_mut().resolutions_this_turn = self.state.record_ability_resolution(key);
        }

        self.run_execution(frame)
    }

    /// CR 608.2b: check every chosen slot against its own clause once, before
    /// any instruction. Zero chosen optional targets still resolve; a nonempty
    /// all-illegal set suppresses the entire spell or ability, even untargeted
    /// instructions. The retained slots also enter clones and state hashes.
    fn resolution_targets(
        &self,
        stacked: &StackObject,
        source: Option<AbilitySource>,
    ) -> Option<Vec<ResolutionTarget>> {
        if stacked.targets().is_empty() {
            return Some(Vec::new());
        }
        // A targeted ability has a source, except a dungeon room's (CR 309.4);
        // only an inherent player ability lacks one otherwise.
        let room = matches!(stacked, StackObject::TriggeredAbility(trigger)
        if trigger.inline.as_deref().is_some_and(|inline| {
            matches!(inline.event, crate::state::ability::TriggerCarrier::DungeonRoom(..))
        }));
        if source.is_none() && !room {
            return None;
        }
        let requirements = stacked.bound().clauses();
        let divisions = stacked.target_divisions();
        let targeting = self.stack_targeting_source(stacked, None);
        let mut slots: Vec<_> = stacked
            .targets()
            .iter()
            .enumerate()
            .map(|(index, target)| {
                let clause = *stacked.answers().clauses.get(index)?;
                let requirement = *requirements.iter().find(|r| r.id == clause)?;
                Some(ResolutionTarget {
                    target: *target,
                    clause,
                    legal: self.target_fits_clause(
                        *target,
                        requirement,
                        &targeting,
                        source,
                        stacked.linked_set(),
                        stacked.x(),
                        stacked.spent(),
                        stacked.follows_departure(),
                        stacked.context(),
                        stacked.triggering_player(),
                        stacked.remembered(),
                    ),
                    division: divisions.get(index).copied().unwrap_or(0),
                })
            })
            .collect::<Option<_>>()?;
        for requirement in &requirements {
            let Some(together) = requirement.together() else {
                continue;
            };
            let clause = slots
                .iter()
                .filter(|slot| slot.clause == requirement.id)
                .map(|slot| slot.target);
            if !self.targets_hold_together(together, clause) {
                for slot in slots
                    .iter_mut()
                    .filter(|slot| slot.clause == requirement.id)
                {
                    slot.legal = false;
                }
            }
        }
        self.require_target_relations(&mut slots, &requirements);
        slots.iter().any(|slot| slot.legal).then_some(slots)
    }

    /// Clause relations at resolution (CR 608.2b). "Attached to that
    /// creature" also needs that creature to remain a legal target. When
    /// targets "controlled by different players" share a last known
    /// controller, both sides become illegal: neither alone breaks the rule.
    fn require_target_relations(
        &self,
        slots: &mut [ResolutionTarget],
        requirements: &[BoundClause<'_>],
    ) {
        use crate::state::ability::TargetRelation;
        for index in 0..slots.len() {
            let clause = slots[index].clause;
            let Some(&requirement) = requirements.iter().find(|r| r.id == clause) else {
                continue;
            };
            let Some(relation) = requirement.relation() else {
                continue;
            };
            let others = |legal_only: bool| {
                slots
                    .iter()
                    .enumerate()
                    .filter(move |(other, slot)| *other != index && (!legal_only || slot.legal))
                    .map(|(_, slot)| (slot.clause, slot.target))
            };
            let host_legal = matches!(
                relation,
                TargetRelation::AttachedToEarlier(_)
                    | TargetRelation::OwnedByEarlier(_)
                    | TargetRelation::OwnedByControllerOf(_)
            );
            if self.relation_admits(requirement, slots[index].target, others(host_legal)) {
                continue;
            }
            slots[index].legal = false;
            if let TargetRelation::DifferentControllerFrom(host) = relation {
                for slot in slots
                    .iter_mut()
                    .filter(|slot| Some(slot.clause) == clause.sibling(host))
                {
                    slot.legal = false;
                }
            }
        }
    }

    /// Whether a clause's targets stand to each other as `together` asks
    /// (CR 115.1). The same reading serves announcement and resolution
    /// (CR 608.2b): each target is read as it is now, a departed permanent
    /// as it last existed on the battlefield (CR 608.2h), and a target with
    /// neither reading drops out of the comparison. A graveyard card's owner
    /// fixes its graveyard even after it leaves.
    pub(crate) fn targets_hold_together(
        &self,
        together: TargetsTogether,
        targets: impl Iterator<Item = Target>,
    ) -> bool {
        match together {
            TargetsTogether::ShareCreatureType => targets
                .filter_map(|target| self.last_known_creature_types(target))
                .reduce(|common, types| common.intersection(&types))
                .is_some_and(|common| !common.is_empty()),
            TargetsTogether::ShareCardType => targets
                .filter_map(|target| self.last_known_card_types(target))
                .reduce(|common, types| common & types)
                .is_some_and(|common| common != 0),
            TargetsTogether::DistinctCardTypes => {
                let mut assignments = vec![0_u16];
                for types in targets.filter_map(|target| self.last_known_card_types(target)) {
                    let mut next: Vec<u16> = assignments
                        .iter()
                        .flat_map(|&assignment| {
                            (0..u16::BITS)
                                .map(|bit| 1 << bit)
                                .filter(move |&bit| types & bit != 0 && assignment & bit == 0)
                                .map(move |bit| assignment | bit)
                        })
                        .collect();
                    if next.is_empty() {
                        return false;
                    }
                    next.sort_unstable();
                    next.dedup();
                    assignments = next;
                }
                true
            }
            TargetsTogether::DistinctNames => self.distinct_target_names(targets).is_some(),
            TargetsTogether::SameGraveyard => {
                let mut owners = targets.map(|target| match target {
                    Target::GraveyardCard(id) => {
                        self.state.objects.get(id.slot()).map(|object| object.owner)
                    }
                    _ => None,
                });
                let first = owners.next().flatten();
                first.is_some() && owners.all(|owner| owner == first)
            }
        }
    }

    /// A permanent target's creature types: current ones while it remains,
    /// else as it last existed on the battlefield (CR 608.2h).
    fn last_known_creature_types(&self, target: Target) -> Option<CreatureTypes> {
        match target {
            Target::Permanent(id) => self.with_permanent_or_lki(
                id,
                |_| self.layer_view(id).creature_types.clone(),
                |lki| lki.creature_types.clone(),
            ),
            // The exact card appearance, so one that has left the graveyard
            // reads as it last was there (CR 608.2h); changeling applies in
            // every zone (CR 702.73a).
            Target::GraveyardCard(object) | Target::ExiledCard(object) => self
                .state
                .object(object)
                .ok()
                .map(|card| card.creature_types()),
            _ => None,
        }
    }

    /// The nonempty names of a legal prefix, or None if two already coincide.
    pub(super) fn distinct_target_names(
        &self,
        targets: impl Iterator<Item = Target>,
    ) -> Option<Vec<NameId>> {
        let mut names = Vec::new();
        for name in targets.filter_map(|target| self.last_known_name(target)) {
            if names.contains(&name) {
                return None;
            }
            names.push(name);
        }
        Some(names)
    }

    /// A target's nonempty name. A live permanent uses its layered name and a
    /// departed permanent uses its last battlefield name (CR 608.2h).
    pub(super) fn last_known_name(&self, target: Target) -> Option<NameId> {
        let name = match target {
            Target::Permanent(id) if self.state.permanents[id].is_some() => {
                self.layer_view(id).name
            }
            Target::Permanent(id) => self.departed_permanent_lki(id)?.battlefield.name,
            Target::GraveyardCard(object) | Target::ExiledCard(object) => {
                self.state.object(object).ok()?.name
            }
            _ => return None,
        };
        (!name.is_empty()).then_some(name)
    }

    /// A target's card types as a [`card_type_bit`] mask: a permanent's
    /// current ones, else as it last existed on the battlefield (CR 608.2h);
    /// a graveyard card's while it remains there.
    fn last_known_card_types(&self, target: Target) -> Option<u16> {
        match target {
            Target::Permanent(id) => self.with_permanent_or_lki(
                id,
                |_| types_mask(&self.layer_view(id).types),
                |lki| types_mask(&lki.battlefield.types),
            ),
            Target::GraveyardCard(object) | Target::ExiledCard(object) => self
                .state
                .object(object)
                .ok()
                .map(|card| types_mask(&card.types)),
            _ => None,
        }
    }

    /// Instructions cannot act on an object that has left its expected zone
    /// (CR 400.7). This is deliberately independent of TargetSpec: hexproof,
    /// controller and characteristic changes during resolution do not retarget.
    fn target_is_present(&self, target: Target) -> bool {
        match target {
            Target::Permanent(id) => self.permanent_object(id).is_some(),
            Target::GraveyardCard(object) => {
                self.state.card_of(object).is_some()
                    && self.state.zones.zone_of(object) == Some(ZoneType::Graveyard)
            }
            Target::ExiledCard(object) => {
                self.state.card_of(object).is_some()
                    && self.state.zones.zone_of(object) == Some(ZoneType::Exile)
            }
            Target::StackSpell(_) | Target::StackAbility(_) => {
                self.stack_index_of(target).is_some()
            }
            Target::Player(player) => self.state.loss(player.0).is_none(),
        }
    }

    /// The permanent the resolving ability's Aura or Equipment is attached
    /// to as it resolves, if that permanent is still here.
    pub(crate) fn frame_attached(&self, frame: &Frame) -> Option<PermanentId> {
        self.lookup_current_permanent(self.frame_attached_object(frame)?)
            .ok()
    }

    /// The object that ability's source is attached to, which may have left.
    /// A source that left with no last known information falls back to the
    /// attachment paid as a cost.
    fn frame_attached_object(&self, frame: &Frame) -> Option<ObjectId> {
        self.attachment_of(frame.source_ref()?)
            .unwrap_or(frame.env.attached)
            // An Aura's own enters ability can use its departed host's last
            // known characteristics (CR 608.2h, Pain for All).
            .or_else(|| {
                frame
                    .env
                    .entered_attached_to
                    .filter(|host| self.object_lki(*host).is_some())
            })
    }

    /// What `source` is attached to, or was as it left the battlefield
    /// (CR 303.4, 608.2h). `None` when neither is known.
    fn attachment_of(&self, source: ObjectId) -> Option<Option<ObjectId>> {
        match self.lookup_current_permanent(source) {
            Ok(id) => Some(
                self.state.permanents[id]
                    .as_ref()?
                    .attached_object()
                    .filter(|host| {
                        self.lookup_current_permanent(*host).is_ok()
                            || self.state.zones.zone_of(*host) == Some(ZoneType::Graveyard)
                    }),
            ),
            Err(_) => Some(
                self.object_lki(source)?
                    .attached_to
                    .and_then(AttachmentTarget::object),
            ),
        }
    }

    /// The player the resolving ability's Aura enchants, or enchanted as it
    /// left the battlefield (CR 608.2h).
    fn frame_enchanted_player(&self, frame: &Frame) -> Option<PlayerId> {
        self.enchanted_player(frame.source_ref()?)
    }

    /// The player `source`'s as-enters choice named (CR 607.2d), including its last
    /// battlefield appearance.
    pub(crate) fn source_chosen_player(&self, source: ObjectId) -> Option<PlayerId> {
        let chosen = match self.state.permanent_of(source) {
            Some(id) => &self.live_permanent(id).chosen,
            None => &self.object_lki(source)?.battlefield.chosen,
        };
        chosen.as_deref().and_then(ValueChoice::player)
    }

    /// The player the Aura `aura` enchants, or enchanted as it left the
    /// battlefield (CR 303.4, 702.5d).
    pub(crate) fn enchanted_player(&self, aura: ObjectId) -> Option<PlayerId> {
        match self.lookup_current_permanent(aura) {
            Ok(aura) => self.state.permanents[aura].as_ref()?.attached_player(),
            Err(_) => self.object_lki(aura)?.attached_to?.player(),
        }
    }

    /// `player` flips `count` coins in one instruction (CR 705.1) and
    /// returns how many came up heads, each a won flip (CR 705.2). The only
    /// authority for coin flips: one fair bit per coin from the game's random
    /// source, so replays and forks agree on every outcome.
    pub(crate) fn flip_coins(&mut self, player: PlayerId, count: u8) -> i32 {
        let first_flip = !std::mem::replace(
            &mut self
                .state
                .record_player(player, PlayerHistoryFact::FlippedCoin)
                .flipped_coin,
            true,
        );
        // "The first time you flip one or more coins" covers the whole set,
        // and replaced flips draw no randomness (CR 614.1a, 705.1).
        let replaced = first_flip && self.player_has(player, &Modification::FirstCoinFlipWins);
        let mut heads = 0;
        for _ in 0..count {
            let won = replaced || self.state.rng_mut().gen_bool(0.5);
            self.emit(GameEvent::CoinFlipped { player, won });
            heads += i32::from(won);
        }
        heads
    }

    fn search_and_exile_named(
        &mut self,
        player: PlayerId,
        owner: PlayerId,
        name: Option<String>,
        remaining: Option<usize>,
        any_number: bool,
        draw_for_hand_exiled: bool,
    ) -> Option<Decision> {
        self.remember_hand(owner);
        if player == owner {
            self.emit(GameEvent::LibrarySearched { player });
        }
        Some(Decision::SearchNamed {
            player,
            owner,
            name: name.filter(|name| !name.is_empty()),
            remaining,
            any_number,
            hand_exiles: draw_for_hand_exiled.then_some(0),
        })
    }

    fn choose_option(&mut self, frame: &Frame, mut options: Vec<Vec<Effect>>) -> Option<Decision> {
        options.retain(|option| self.can_choose(option, frame));
        options
            .iter()
            .any(|option| !option.is_empty())
            .then_some(Decision::ChooseOption {
                player: frame.actor,
                options,
            })
    }

    fn can_choose(&mut self, option: &[Effect], frame: &Frame) -> bool {
        let Some(first) = option.first() else {
            return true;
        };
        // CR 608.2d: an option whose resolution choice has nobody to pick
        // does nothing, so it is not offered.
        if let Some((clause, except, optional)) = first.chosen() {
            let excluded = self
                .excluded_objects(except, frame)
                .filter_map(|object| self.state.permanent_of(object))
                .collect();
            let decision = Decision::ChooseObject {
                player: frame.actor,
                clause: clause.clone(),
                excluded,
                optional,
                effect: Box::new(first.clone()),
            };
            // An optional pick may be declined, and later effects of the
            // option still resolve, so only a lone mandatory pick is dropped.
            return optional
                || option.len() > 1
                || !self
                    .choice_candidates(&decision, Asker::Frame(frame))
                    .is_empty();
        }
        // CR 608.2d: a mandatory selection from a zone holding fewer than
        // `min` cards, or a reveal from an empty library, can't be chosen.
        match first {
            // A search of a library may find nothing (CR 701.23a), so only a
            // hand or graveyard selection is dropped when it can't be filled.
            Effect::SelectObjects {
                from: from @ ObjectSelector::Zone(ZoneType::Hand | ZoneType::Graveyard),
                predicate,
                slots,
                min,
                may: false,
                random: false,
                ..
            } if *min > 0 && slots.is_empty() => {
                let predicate = self.captured_selection_predicate(predicate, frame);
                return self
                    .select(from, frame)
                    .into_iter()
                    .filter(|&object| {
                        self.matches_selection_predicate(from, frame, object, &predicate)
                    })
                    .count()
                    >= *min;
            }
            Effect::RevealLibraryTop => {
                return self.state.zones.size(ZoneType::Library, frame.actor) > 0;
            }
            _ => {}
        }
        // CR 121.2b, 608.2d: a player can't choose to draw more cards than
        // their draw allowance leaves.
        if let Effect::DrawCards { count, who } = first {
            let count = self.effect_value(count, frame).max(0) as u32;
            return self.selected_players(who, frame).all(|player| {
                self.remaining_draws_this_turn(player)
                    .is_none_or(|remaining| remaining >= count)
            });
        }
        // CR 701.17b: a player can't choose to mill more cards than their library holds.
        let Effect::MillCards { count, player } = first else {
            return true;
        };
        let count = self.effect_value(count, frame).max(0) as u32;
        let short = self
            .selected_players(player, frame)
            .find(|&player| count as usize > self.state.zones.size(ZoneType::Library, player));
        if let Some(player) = short {
            self.presentation_mill_skipped(player, count);
        }
        short.is_none()
    }

    /// The players a selector names as the effect resolves; a target player
    /// that is no longer a legal target is skipped.
    fn selected_players(
        &self,
        who: &PlayerSelector,
        frame: &Frame,
    ) -> impl DoubleEndedIterator<Item = PlayerId> + Clone {
        self.players_for_selector(who, frame.actor, Some(frame))
            .expect("a resolution frame supplies every player selector")
    }

    fn choice_order(
        &self,
        who: &PlayerSelector,
        frame: &Frame,
        starting_with_you: bool,
    ) -> Vec<PlayerId> {
        let mut players: Vec<_> = self.selected_players(who, frame).collect();
        if starting_with_you {
            if let Some(pos) = players.iter().position(|&p| p == frame.actor) {
                players.rotate_left(pos);
            }
        }
        players
    }

    pub(crate) fn selected_player(&self, who: &PlayerSelector, frame: &Frame) -> Option<PlayerId> {
        let mut players = self.selected_players(who, frame);
        let first = players.next()?;
        players.next().is_none().then_some(first)
    }

    /// The spells and abilities `what` names that are on the stack: chosen
    /// targets or the triggering object. Anything else is not selected.
    fn select_stack_targets(&self, what: &ObjectSelector, frame: &Frame) -> Vec<Target> {
        let on_stack = |t: &Target| matches!(t, Target::StackSpell(_) | Target::StackAbility(_));
        let mut targets: Vec<Target> = match (what, frame.slots(what)) {
            (ObjectSelector::Stack { controller }, _) => {
                self.stack_controlled_by(*controller, frame.actor).collect()
            }
            (ObjectSelector::Triggering, _) => frame.env.context.into_iter().collect(),
            // A copy created by an earlier instruction (CR 707.10) is on the stack.
            (ObjectSelector::CreatedThisWay, _) => frame
                .scope()
                .created
                .iter()
                .map(|&copy| Target::StackSpell(copy))
                .filter(|spell| self.stack_index_of(*spell).is_some())
                .collect(),
            (_, Some(slots)) => slots.map(|slot| slot.target).collect(),
            (_, None) => self
                .select(what, frame)
                .into_iter()
                .map(Target::StackSpell)
                .filter(|spell| self.stack_index_of(*spell).is_some())
                .collect(),
        };
        targets.retain(on_stack);
        targets
    }

    /// Spells and abilities on the stack that `who` controls, from `you`'s
    /// point of view, bottom first.
    fn stack_controlled_by(
        &self,
        who: crate::state::ability::Actor,
        you: PlayerId,
    ) -> impl Iterator<Item = Target> + '_ {
        self.state
            .stack_objects
            .iter()
            .filter(move |stacked| who.includes(you, stacked.controller()))
            .map(StackObject::as_target)
    }

    /// The one spell or ability `what` names on the stack; several select nothing.
    fn select_stack_target(&self, what: &ObjectSelector, frame: &Frame) -> Option<Target> {
        let targets = self.select_stack_targets(what, frame);
        let [target] = targets.as_slice() else {
            return None;
        };
        Some(*target)
    }

    /// Both seats fit on the stack. A missing frame leaves frame-dependent selectors
    /// unavailable, while an absent target in a bound frame selects nobody.
    pub(super) fn players_for_selector(
        &self,
        who: &PlayerSelector,
        controller: PlayerId,
        frame: Option<&Frame>,
    ) -> Option<impl DoubleEndedIterator<Item = PlayerId> + Clone> {
        let both = || [self.active_player(), self.non_active_player()];
        let player = match who {
            PlayerSelector::EachPlayer => return Some(both().map(Some).into_iter().flatten()),
            PlayerSelector::Accepting => {
                let accepting = &frame?.scope().accepting;
                let seats = both().map(|seat| accepting[seat.0].then_some(seat));
                return Some(seats.into_iter().flatten());
            }
            PlayerSelector::Declining => {
                let accepting = &frame?.scope().accepting;
                let seats = both().map(|seat| (!accepting[seat.0]).then_some(seat));
                return Some(seats.into_iter().flatten());
            }
            PlayerSelector::DamagedThisWay => {
                let damaged = &frame?.results().damaged_players;
                let seats = both().map(|seat| damaged[seat.0].then_some(seat));
                return Some(seats.into_iter().flatten());
            }
            PlayerSelector::You => Some(controller),
            PlayerSelector::EachOpponent => Some(PlayerId(1 - controller.0)),
            PlayerSelector::TriggeringPlayer => frame?.env.triggering_player,
            PlayerSelector::TriggeringPlayersOpponents => frame?
                .env
                .triggering_player
                .map(|player| PlayerId(1 - player.0)),
            PlayerSelector::Target(_) => match self.present_primary_target(frame?) {
                Some(Target::Player(player)) => Some(player),
                _ => None,
            },
            // Every still-legal player target of the clause, in APNAP order
            // (CR 101.4, 608.2b): "two target players each draw a card".
            PlayerSelector::TargetClause(index) => {
                let frame = frame?;
                let clause = frame.targets.active.sibling(*index)?;
                let targeted = |seat: PlayerId| {
                    frame
                        .legal_slots(Some(clause))
                        .any(|slot| slot.target == Target::Player(seat))
                };
                let seats = both().map(|seat| targeted(seat).then_some(seat));
                return Some(seats.into_iter().flatten());
            }
            PlayerSelector::EnchantedPlayer => self.frame_enchanted_player(frame?),
            PlayerSelector::AttachedController => {
                let source = self.lookup_current_permanent(frame?.source_ref()?).ok()?;
                match self.state.permanents[source].as_ref()?.attached_to? {
                    AttachmentTarget::Permanent(host) => {
                        let host = self.lookup_current_permanent(host).ok()?;
                        Some(self.live_permanent(host).controller)
                    }
                    _ => None,
                }
            }
            PlayerSelector::ChosenPlayer => frame?
                .scope()
                .chosen_value
                .as_deref()
                .and_then(ValueChoice::player)
                .or_else(|| self.source_chosen_player(frame?.source_ref()?)),
            PlayerSelector::ResolvingController => {
                let frame = frame?;
                Some(frame.env.resolving_controller)
            }
            PlayerSelector::SourceOwner => {
                frame?.source().and_then(|source| self.object_owner(source))
            }
            PlayerSelector::TargetOwner => {
                frame?.primary_target().and_then(|target| match target {
                    Target::Permanent(id) => self.with_permanent_or_lki(
                        id,
                        |permanent| self.state[permanent.object].owner,
                        |lki| lki.owner,
                    ),
                    Target::StackSpell(object) => self
                        .state
                        .live(object)
                        .map(|object| self.state[object].owner),
                    _ => None,
                })
            }
            PlayerSelector::OwnerOf(what) => {
                let owned = self.select(what, frame?);
                let seats = both().map(|seat| {
                    owned
                        .iter()
                        .any(|object| self.object_owner(*object) == Some(seat))
                        .then_some(seat)
                });
                return Some(seats.into_iter().flatten());
            }
            PlayerSelector::ControllerOf(what) => {
                let frame = frame?;
                let controlled = self.select(what, frame);
                let seats = both().map(|seat| {
                    controlled
                        .iter()
                        .any(|object| self.object_controller(*object, frame) == Some(seat))
                        .then_some(seat)
                });
                return Some(seats.into_iter().flatten());
            }
            PlayerSelector::ControlsMost(predicate) => {
                let frame = frame?;
                let counts = both().map(|seat| {
                    (
                        seat,
                        self.count_battlefield_matching(seat, predicate, Asker::Frame(frame)),
                    )
                });
                let most = counts.iter().map(|&(_, n)| n).max()?;
                return Some(
                    counts
                        .map(|(seat, n)| (n == most).then_some(seat))
                        .into_iter()
                        .flatten(),
                );
            }
            PlayerSelector::TargetController => {
                self.controller_of_target(frame?.primary_target(), frame?)
            }
            PlayerSelector::TargetOrController => match frame?.primary_target() {
                Some(Target::Player(player)) => Some(player),
                target => self.controller_of_target(target, frame?),
            },
            PlayerSelector::TriggeringController => {
                self.controller_of_target(frame?.env.context, frame?)
            }
        };
        Some([player, None].into_iter().flatten())
    }

    /// The owner of `object` as it is or last existed (CR 108.3).
    pub(super) fn object_owner(&self, object: ObjectId) -> Option<PlayerId> {
        self.state
            .live(object)
            .map(|object| self.state[object].owner)
            .or_else(|| self.object_lki(object).map(|lki| lki.owner))
            .or_else(|| {
                self.state
                    .objects
                    .provenance(object)
                    .map(|(_, owner, _)| owner)
            })
    }

    /// The controller of `object` as it is or last existed (CR 108.4,
    /// 608.2h): a permanent or spell now, else the battlefield record of a
    /// departure this frame moved (a moved card keeps its slot).
    fn object_controller(&self, object: ObjectId, frame: &Frame) -> Option<PlayerId> {
        if let Ok(permanent) = self.lookup_current_permanent(object) {
            return Some(self.live_permanent(permanent).controller);
        }
        self.spell_info(object)
            .map(|spell| spell.controller)
            .or_else(|| self.object_lki(object).map(|lki| lki.controller))
            .or_else(|| {
                frame
                    .results()
                    .moved_from
                    .iter()
                    .rev()
                    .filter_map(|departure| self.object_lki(departure.object))
                    .find_map(|lki| (lki.object.slot() == object.slot()).then_some(lki.controller))
            })
    }

    /// A spell or permanent's controller, using last known information after it leaves.
    fn controller_of_target(&self, target: Option<Target>, frame: &Frame) -> Option<PlayerId> {
        match target? {
            Target::Permanent(id) => self.last_known_controller(id),
            Target::StackSpell(object) => self.spell_info(object).map(|spell| spell.controller),
            Target::StackAbility(ability) => self
                .stack_index_of(Target::StackAbility(ability))
                .map(|index| self.state.stack_objects[index].controller())
                .or_else(|| {
                    frame
                        .results()
                        .countered_abilities
                        .iter()
                        .find_map(|&(id, controller)| (id == ability).then_some(controller))
                }),
            _ => None,
        }
    }

    /// A selection's predicate as it is read when the selection is made, so
    /// the candidates and the stored sampling commitment are one value:
    /// "doesn't share a land type with a land you control" becomes the land
    /// types the resolving player controls now (CR 205.3i), and "of the
    /// chosen type" becomes the type its source chose (CR 607.2d), read from
    /// last known information if the source left (CR 608.2h).
    fn captured_selection_predicate<'a>(
        &self,
        predicate: &'a CardPredicate,
        frame: &Frame,
    ) -> Cow<'a, CardPredicate> {
        let controller = frame.actor;
        if predicate.source_relation() == Some(SourceRelation::ChosenSubtype) {
            let source = self.object_predicate_source(Asker::Frame(frame), predicate, |_| None);
            if let Some(captured) = predicate.bind_chosen_subtype(source.and_then(|s| s.chosen)) {
                return Cow::Owned(captured);
            }
        }
        if predicate.reads(crate::state::predicate::PredicateDomain::ROOM_NAMES) {
            let board = self.layer_board();
            let room = SubtypeId::from("Room");
            let mut names: Vec<_> = self
                .iter_battlefield_permanents(controller)
                .map(|id| board.view(id))
                .filter(|view| view.subtypes.contains(&room))
                .flat_map(|view| view.name.parts())
                .collect();
            names.sort();
            names.dedup();
            return Cow::Owned(predicate.bind_room_names(&names));
        }
        if predicate.source_relation() != Some(SourceRelation::SharesNoLandTypeWithYourLands) {
            return Cow::Borrowed(predicate);
        }
        let board = self.layer_board();
        let land_types: BTreeSet<_> = self
            .iter_battlefield_permanents(controller)
            .map(|id| board.view(id))
            .filter(|view| view.is_land())
            .flat_map(|land| &land.subtypes)
            .filter(|name| name.corresponds_to(CardType::Land))
            .collect();
        let mut captured = predicate.with(|w| w.source_relation = None);
        for land_type in land_types {
            captured = captured.and_not(CardPredicate::subtype(land_type));
        }
        Cow::Owned(captured)
    }

    /// The owner and zone a zone selector reads: the resolving player's,
    /// or the one selected player's.
    fn selection_zone(
        &self,
        selector: &ObjectSelector,
        frame: &Frame,
    ) -> Option<(PlayerId, ZoneType)> {
        match selector {
            ObjectSelector::Zone(zone) => Some((frame.actor, *zone)),
            ObjectSelector::ZoneOf { player, zone } => {
                Some((self.selected_player(player, frame)?, *zone))
            }
            _ => None,
        }
    }

    fn selection_zones(
        &self,
        selector: &ObjectSelector,
        frame: &Frame,
    ) -> smallvec::SmallVec<[(PlayerId, ZoneType); 2]> {
        let members = match selector {
            ObjectSelector::Union(members) => members.as_slice(),
            _ => std::slice::from_ref(selector),
        };
        let mut zones = smallvec::SmallVec::new();
        for member in members {
            let Some(zone) = self.selection_zone(member, frame) else {
                // A union with outside-game cards has its own search rules.
                return smallvec::SmallVec::new();
            };
            if !zones.contains(&zone) {
                zones.push(zone);
            }
        }
        zones
    }

    /// The library a top-of-library selector reads: the controller's own for
    /// `LibraryTop`, the one resolved player's for `LibraryTopOf`.
    fn library_top_owner(&self, what: &ObjectSelector, frame: &Frame) -> Option<PlayerId> {
        match what {
            ObjectSelector::LibraryTop(_) => Some(frame.actor),
            ObjectSelector::LibraryTopOf { player, .. } => self.selected_player(player, frame),
            _ => None,
        }
    }

    /// Who sees a selection pool lying in the chooser's library outside a
    /// whole-zone search: everyone once the instruction revealed every pool
    /// card (CR 701.20a), else the chooser who looked at them, unless a
    /// `LibraryTop` domain already names that private inspection.
    fn library_look(
        &self,
        chooser: PlayerId,
        from: &ObjectSelector,
        pool: &[ObjectId],
    ) -> Option<super::decision::LibraryLook> {
        use super::decision::LibraryLook;
        let in_library = |object: &ObjectId| {
            self.state.zones.zone_of(*object) == Some(ZoneType::Library)
                && self.state[*object].owner == chooser
        };
        if pool.is_empty() || !pool.iter().all(in_library) {
            return None;
        }
        if pool
            .iter()
            .all(|object| self.was_revealed_in_library(chooser, *object))
        {
            Some(LibraryLook::Revealed)
        } else {
            (!from.is_library_top()).then_some(LibraryLook::Private)
        }
    }

    pub(crate) fn present_primary_target(&self, frame: &Frame) -> Option<Target> {
        frame
            .primary_target()
            .filter(|target| self.target_is_present(*target))
    }

    /// CR 608.2h, 611.2c. Freeze choices and exact objects as the record
    /// is created. A damage replacement still reads its amount at the event.
    fn bind_modification(
        &self,
        modification: &Modification<EffectValue>,
        frame: &Frame,
    ) -> Option<Modification> {
        let chosen_color = || match frame.scope().chosen_value.as_deref()? {
            ValueChoice::Color(color) => Some(*color),
            _ => None,
        };
        let mut modification = match (modification, frame.scope().chosen_value.as_deref()) {
            (Modification::AttackRequirement(defender), _) => {
                use crate::state::{effect::RequiredDefender, game_object::AttackTarget};
                let target = match defender.as_ref() {
                    RequiredDefender::Player(selector) => {
                        AttackTarget::Player(self.selected_player(selector, frame)?)
                    }
                    RequiredDefender::Object(selector) => {
                        AttackTarget::Permanent(*self.select(selector, frame).first()?)
                    }
                    RequiredDefender::Exact(_) => return None,
                };
                Modification::AttackRequirement(Box::new(RequiredDefender::Exact(target)))
            }
            (Modification::BlockRequirement(attacker), _) => {
                use crate::state::effect::RequiredAttacker;
                let attacker = match attacker.as_ref() {
                    RequiredAttacker::Object(selector) => {
                        let attacker = *self.select(selector, frame).first()?;
                        self.state.permanent_of(attacker)?;
                        attacker
                    }
                    RequiredAttacker::Exact(_) => return None,
                };
                Modification::BlockRequirement(Box::new(RequiredAttacker::Exact(attacker)))
            }
            (Modification::SetChosenColor, _) => {
                Modification::SetColors([chosen_color()?].into_iter().collect())
            }
            (Modification::AddChosenCreatureType, Some(ValueChoice::CreatureType(name))) => {
                Modification::AddSubtypes(vec![name.as_str().into()])
            }
            (Modification::AddChosenCreatureType, _) => return None,
            (Modification::SetChosenBasicLandType, Some(ValueChoice::BasicLandType(name))) => {
                Modification::SetBasicLandType(name.as_str().into())
            }
            (Modification::SetChosenBasicLandType, _) => return None,
            (Modification::SetEnchant(enchant), _) => {
                use crate::state::effect::EnchantCreature;
                let EnchantCreature::Selected(selector) = enchant.as_ref() else {
                    return None;
                };
                let host = self
                    .select(selector, frame)
                    .into_iter()
                    .next()
                    .filter(|object| self.state.permanent_of(*object).is_some());
                Modification::SetEnchant(Box::new(EnchantCreature::Exact(host)))
            }
            // Bound per affected player in `Effect::ApplyContinuous`.
            (Modification::CantCastMoreThanAdditional { .. }, _) => return None,
            (modification, _) => modification.resolve(|value| self.effect_value(value, frame)),
        };
        if let Modification::Replacement(effect) = &mut modification {
            if let ReplacementEffect::ModifyDamage {
                source, transform, ..
            } = effect.as_mut()
            {
                if matches!(source, DamageSource::Target) {
                    // CR 115.1: an illegal target leaves no source to prevent.
                    *source = DamageSource::Exact(match frame.primary_target()? {
                        Target::StackSpell(id) => id,
                        Target::Permanent(id) => self.permanent_object(id)?,
                        _ => return None,
                    });
                } else if matches!(source, DamageSource::Selected) {
                    let chosen = *frame.scope().selected.first()?;
                    let (_, pinned) = self
                        .damage_source_choices()
                        .into_iter()
                        .find(|(offered, _)| *offered == chosen)?;
                    *source = DamageSource::Exact(pinned);
                }
                if let DamageTransform::Add(value) | DamageTransform::AtLeast(value) = transform {
                    // CR 608.2h: a value only the resolving frame can read
                    // (announced X) locks now; the damage event reads the rest.
                    if !value.needs().fits(ValueNeeds::SOURCE) {
                        let locked = self.effect_value(value, frame);
                        *value = Box::new(EffectValue::Fixed(locked));
                    }
                }
                if let DamageTransform::RedirectNext {
                    to: to @ RedirectTarget::Selected,
                    ..
                } = transform
                {
                    *to = match frame.primary_target()? {
                        Target::Permanent(id) => RedirectTarget::Exact(self.permanent_object(id)?),
                        Target::Player(player) => RedirectTarget::ExactPlayer(player),
                        _ => return None,
                    };
                }
            }
        }
        if let Modification::GrantStatic(ability) = &mut modification {
            match ability.as_mut() {
                StaticAbility::Protection(quality @ SourceQuality::ChosenColor)
                | StaticAbility::HexproofFrom(quality @ SourceQuality::ChosenColor) => {
                    *quality = SourceQuality::Color(chosen_color()?);
                }
                StaticAbility::BlockRestriction(rule) => {
                    use crate::state::card::BlockRestriction::*;
                    let (CantBeBlockedBy(predicate) | CantBlock(predicate)) =
                        rule.restriction.as_mut();
                    if predicate.source_relation() == Some(SourceRelation::ChosenColor) {
                        let color = chosen_color()?;
                        *predicate = predicate.with(|w| {
                            w.source_relation = None;
                            w.colors_any = vec![color];
                        });
                    }
                }
                StaticAbility::CantBeTargetedBy {
                    quality: quality @ SourceQuality::Opponents,
                    ..
                } => *quality = SourceQuality::OpponentsOf(frame.actor),
                _ => {}
            }
        }
        Some(modification)
    }

    /// CR 611.2b: "for as long as that Aura is attached to it" follows the
    /// attachment the trigger remembered, not the ability's source; from here
    /// it is an ordinary `WhileAttached` record on that attachment.
    fn attachment_bound_duration(
        &self,
        frame: &Frame,
        duration: EffectDuration,
    ) -> Option<(Option<ObjectId>, EffectDuration)> {
        if duration != EffectDuration::WhileRememberedAttached {
            return Some((frame.source_ref(), duration));
        }
        // No remembered Aura: the effect never began, so it must not bind to the source.
        let aura = frame.scope().remembered.first()?.object;
        Some((Some(aura), EffectDuration::WhileAttached))
    }

    fn apply_continuous_in_frame(
        &mut self,
        frame: &Frame,
        affected: Vec<Affected>,
        modification: Modification,
        duration: EffectDuration,
    ) {
        let Some((mut source_object, duration)) = self.attachment_bound_duration(frame, duration)
        else {
            return;
        };
        if duration == EffectDuration::UntilSourceCastFromExile {
            source_object = source_object
                .filter(|source| self.state.zones.zone_of(*source) == Some(ZoneType::Exile));
        }
        self.record_continuous(
            frame.source(),
            source_object,
            frame.actor,
            affected,
            modification,
            duration,
        );
    }

    /// The players and battlefield permanents a selector names, fixed now
    /// (CR 611.2c), including player targets in the active clause.
    fn resolve_affected(&self, what: &ObjectSelector, frame: &Frame) -> Vec<Affected> {
        match what {
            ObjectSelector::Players(who) => {
                return self
                    .selected_players(who, frame)
                    .map(Affected::Player)
                    .collect();
            }
            ObjectSelector::Union(members) => {
                return select_union(members, |member| self.resolve_affected(member, frame));
            }
            // CR 120.3: the permanent or player the triggering damage hit.
            ObjectSelector::TriggeringDamageRecipient => {
                return self
                    .select(what, frame)
                    .into_iter()
                    .filter(|&object| self.lookup_current_permanent(object).is_ok())
                    .map(Affected::Object)
                    .chain(frame.env.triggering_player.map(Affected::Player))
                    .collect();
            }
            ObjectSelector::AttackedDefender => {
                return match frame.env.attacked {
                    Some(crate::state::game_object::AttackTarget::Player(player)) => {
                        vec![Affected::Player(player)]
                    }
                    // CR 310.1: a battle is attacked too, but is not a player or planeswalker.
                    Some(crate::state::game_object::AttackTarget::Permanent(object))
                        if self.lookup_current_permanent(object).is_ok_and(|id| {
                            self.layer_view(id)
                                .types
                                .types
                                .contains(&crate::state::card::CardType::Planeswalker)
                        }) =>
                    {
                        vec![Affected::Object(object)]
                    }
                    _ => Vec::new(),
                };
            }
            _ => {}
        }
        if let Some(slots) = frame.slots(what) {
            // Target slots name players as well as objects.
            return slots
                .filter_map(|slot| self.affected_target(slot.target))
                .collect();
        }
        self.select(what, frame)
            .into_iter()
            .filter(|&object| self.lookup_current_permanent(object).is_ok())
            .map(Affected::Object)
            .collect()
    }

    fn continuous_affected(&self, what: &ObjectSelector, frame: &Frame) -> Vec<Affected> {
        match (what, frame.env.context) {
            (ObjectSelector::NextSpellYouCast, _) => vec![Affected::NextSpell(frame.actor)],
            (ObjectSelector::NextSpellOfType(kind), _) => {
                vec![Affected::NextSpellOfType(frame.actor, *kind)]
            }
            // "When you next cast a creature spell ... it gains haste."
            (ObjectSelector::Triggering, Some(Target::StackSpell(spell))) => self
                .spell_on_stack(spell)
                .map(|_| Affected::Object(spell))
                .into_iter()
                .collect(),
            // A copy of a permanent spell is still on the stack (CR 608.3f).
            (ObjectSelector::CreatedThisWay, _) => frame
                .scope()
                .created
                .iter()
                .copied()
                .filter(|&object| {
                    self.spell_on_stack(object).is_some()
                        || self.lookup_current_permanent(object).is_ok()
                })
                .map(Affected::Object)
                .collect(),
            (ObjectSelector::Union(members), _) => {
                select_union(members, |member| self.continuous_affected(member, frame))
            }
            // "Exile it ... it gains suspend": the card just exiled.
            (ObjectSelector::Moved, _) => self
                .select(what, frame)
                .into_iter()
                .filter(|&object| {
                    self.state.zones.zone_of(object) == Some(ZoneType::Exile)
                        || self.lookup_current_permanent(object).is_ok()
                })
                .map(Affected::Object)
                .collect(),
            _ => match frame.slots(what) {
                // A continuous effect may name a graveyard card (embalm).
                Some(slots) => slots
                    .filter_map(|slot| match slot.target {
                        Target::GraveyardCard(object) => self
                            .target_is_present(slot.target)
                            .then_some(Affected::Object(object)),
                        target => self.affected_target(target),
                    })
                    .collect(),
                None => self.resolve_affected(what, frame),
            },
        }
    }

    /// Each card's embalm cost is its own mana cost; a card without one has
    /// an unpayable cost (CR 118.6) and gets nothing to activate.
    fn grant_embalm(&mut self, frame: &Frame, affected: Vec<Affected>, duration: EffectDuration) {
        for card in affected {
            let Affected::Object(object) = card else {
                continue;
            };
            if let Some(cost) = self.state[object].mana_cost.clone() {
                let embalm = crate::state::card::ActivatedAbilityDefinition::embalm(cost);
                self.apply_continuous_in_frame(
                    frame,
                    vec![card],
                    Modification::GrantActivated(Box::new(embalm)),
                    duration,
                );
            }
        }
    }

    pub(super) fn affected_target(&self, target: Target) -> Option<Affected> {
        match target {
            Target::Player(player) if self.target_is_present(target) => {
                Some(Affected::Player(player))
            }
            Target::Permanent(id) => self.affected_permanent(id),
            _ => None,
        }
    }

    /// An instruction runs to completion (None) or stops execution for a
    /// decision or an error. Missing subjects complete without a decision.
    /// A `Chosen` verb suspends first, then runs with the chosen object bound.
    pub(crate) fn execute_frame_effect(
        &mut self,
        effect: &Effect,
        frame: &mut Execution,
    ) -> Option<Result<Decision, AgentError>> {
        if frame.results().chosen.is_none() {
            if let Some((clause, except, optional)) = effect.chosen() {
                // What a sacrifice moves answers a following "if you do"; a
                // declined or impossible choice moves nothing.
                let excluded = self
                    .excluded_objects(except, frame)
                    .filter_map(|object| self.state.permanent_of(object))
                    .collect();
                if matches!(effect, Effect::Sacrifice { .. } | Effect::Move { .. }) {
                    frame.results_mut().moved.clear();
                    frame.results_mut().moved_from = Default::default();
                }
                let decision = Decision::ChooseObject {
                    player: frame.actor,
                    clause: clause.clone(),
                    excluded,
                    optional,
                    effect: Box::new(effect.clone()),
                };
                return (!self
                    .choice_candidates(&decision, Asker::Frame(frame))
                    .is_empty())
                .then_some(Ok(decision));
            }
        }
        match effect {
            Effect::ChooseDamageSource { effects } => {
                let candidates: Vec<ObjectId> = self
                    .damage_source_choices()
                    .into_iter()
                    .map(|(offered, _)| offered)
                    .collect();
                if candidates.is_empty() {
                    return None;
                }
                Some(Decision::select_one(
                    frame.actor,
                    candidates,
                    effects.clone(),
                ))
            }
            Effect::ApplyContinuous {
                affected,
                modification,
                duration,
            } => {
                let affected = match modification {
                    // "That card gains '...'" for an ability that works from
                    // another zone (CR 113.6): the card is not a permanent.
                    Modification::GrantActivated(ability)
                        if ability.zone != crate::state::card::ActivationZone::Battlefield =>
                    {
                        self.select(affected, frame)
                            .into_iter()
                            .filter(|&object| {
                                self.state.zones.zone_of(object) == Some(ability.zone.zone())
                            })
                            .map(Affected::Object)
                            .collect()
                    }
                    _ => self.continuous_affected(affected, frame),
                };
                if affected.is_empty() {
                    return None;
                }
                if matches!(modification, Modification::GrantEmbalm) {
                    self.grant_embalm(frame, affected, *duration);
                    return None;
                }
                // "Double the power ... of each creature": each recipient
                // reads its own amount, all before any record applies
                // (CR 701.10b, 608.2h).
                if modification
                    .find_amount(|value| ValueNeeds::AFFECTED.fits(value.needs()).then_some(()))
                    .is_some()
                {
                    let resolved: Vec<_> = affected
                        .into_iter()
                        .map(|recipient| {
                            let env = GameValueEnv {
                                affected_object: match recipient {
                                    Affected::Object(object) => Some(object),
                                    Affected::Player(_)
                                    | Affected::NextSpell(_)
                                    | Affected::NextSpellOfType(_, _) => None,
                                },
                                ..GameValueEnv::resolving(self, frame)
                            };
                            let resolved =
                                modification.resolve(|value| evaluate_value(&env, value));
                            (recipient, resolved)
                        })
                        .collect();
                    for (recipient, modification) in resolved {
                        self.apply_continuous_in_frame(
                            frame,
                            vec![recipient],
                            modification,
                            *duration,
                        );
                    }
                    return None;
                }
                if let Modification::CantCastMoreThanAdditional { spells, count } = modification {
                    // CR 601.3, 611.2a: each affected player's matching casts
                    // so far this turn plus `count`.
                    let asker = frame.source_ref().map_or(Asker::Rules, Asker::Source);
                    for recipient in affected {
                        let Affected::Player(player) = recipient else {
                            continue;
                        };
                        let already = self.state.turn.casts.this_turn[player.0]
                            .iter()
                            .filter(|&&cast| {
                                self.recorded_cast_matches_predicate(cast, spells, asker)
                            })
                            .count();
                        let limit = Modification::CantCastMoreThan {
                            spells: spells.clone(),
                            each_turn: u8::try_from(already)
                                .unwrap_or(u8::MAX)
                                .saturating_add(*count),
                        };
                        self.apply_continuous_in_frame(frame, vec![recipient], limit, *duration);
                    }
                    return None;
                }
                let modification = self.bind_modification(modification, frame)?;
                self.apply_continuous_in_frame(frame, affected, modification, *duration);
                None
            }
            Effect::ShareAbilities {
                among,
                keywords,
                protection,
                landwalk,
                duration,
            } => {
                // CR 611.2c: the creatures and the abilities they share are
                // fixed as this resolves; each quality is shared on its own
                // (CR 702.1c).
                let creatures = self.selected_permanents(among, frame);
                let board = self.layer_board();
                let mut shared_keywords = crate::state::card::Keywords::default();
                let mut qualities: Vec<StaticAbility> = Vec::new();
                for &id in &creatures {
                    let view = board.view(id);
                    shared_keywords = shared_keywords.union(view.keywords);
                    for ability in view.static_abilities.iter() {
                        let shared = match ability {
                            StaticAbility::Protection(_) => *protection,
                            StaticAbility::Landwalk(_) => *landwalk,
                            _ => false,
                        };
                        if shared && !qualities.contains(ability) {
                            qualities.push(ability.clone());
                        }
                    }
                }
                let affected: Vec<_> = creatures
                    .iter()
                    .map(|&id| Affected::Object(self.live_permanent(id).object))
                    .collect();
                let shared_keywords = shared_keywords.intersection(*keywords);
                let mut grants = Vec::new();
                if shared_keywords != crate::state::card::Keywords::default() {
                    grants.push(Modification::AddKeywords(shared_keywords));
                }
                grants.extend(
                    qualities
                        .into_iter()
                        .map(|quality| Modification::GrantStatic(Box::new(quality))),
                );
                for grant in grants {
                    self.apply_continuous_in_frame(frame, affected.clone(), grant, *duration);
                }
                None
            }
            Effect::Train => {
                let provenance = CounterProvenance {
                    training: true,
                    ..CounterProvenance::new(EventCause::Effect)
                };
                let batch = self.event_batch(
                    EventBinding::None,
                    self.selected_permanents(&ObjectSelector::This, frame)
                        .into_iter()
                        .filter_map(|id| {
                            Some(ProposedEvent::CounterChange {
                                provenance,
                                target: self.permanent_object(id)?,
                                kind: CounterKind::PlusOnePlusOne,
                                delta: 1,
                                by: Some(frame.actor),
                            })
                        }),
                );
                frame.batch = Some(batch);
                None
            }
            Effect::PutCounters { on, kind, amount } => {
                if !frame.iterating_colors() {
                    frame.results_mut().counters_put = false;
                    frame.results_mut().counters_put_on.clear();
                }
                let put = |recipient, count| {
                    ProposedEvent::put_counters(recipient, *kind, count, frame.actor)
                };
                let batch = if let Some(slots) = frame.slots(on) {
                    self.event_batch(
                        EventBinding::CountersPut,
                        slots.filter_map(|slot| {
                            put(
                                self.affected_target(slot.target)?,
                                self.effect_value_in(
                                    amount,
                                    frame,
                                    Some(slot),
                                    Asker::Frame(frame),
                                ),
                            )
                        }),
                    )
                } else {
                    // CR 608.2c: an amount that reads the recipient is evaluated
                    // for each one before any counter lands.
                    let per_recipient = ValueNeeds::AFFECTED.fits(amount.needs());
                    let shared = (!per_recipient).then(|| self.effect_value(amount, frame));
                    let recipients = self.resolve_affected(on, frame);
                    let events: Vec<_> = recipients
                        .into_iter()
                        .filter_map(|recipient| {
                            let count = shared.unwrap_or_else(|| {
                                let env = GameValueEnv {
                                    affected_object: match recipient {
                                        Affected::Object(object) => Some(object),
                                        _ => None,
                                    },
                                    affected_player: match recipient {
                                        Affected::Player(player) => Some(player),
                                        _ => None,
                                    },
                                    ..GameValueEnv::resolving(self, frame)
                                };
                                evaluate_value(&env, amount)
                            });
                            put(recipient, count)
                        })
                        .collect();
                    self.event_batch(EventBinding::CountersPut, events)
                };
                frame.batch = Some(batch);
                None
            }
            Effect::AddSpellEntryCounters {
                spell,
                kind,
                amount,
            } => {
                let count = self.effect_value(amount, frame);
                if count <= 0 {
                    return None;
                }
                for object in self.select(spell, frame) {
                    if let Some(index) = self.stack_index_of(Target::StackSpell(object)) {
                        if let StackObject::Spell(stacked) =
                            &mut self.state.stack_objects_mut()[index]
                        {
                            stacked
                                .extra_entry_counters
                                .get_or_insert_with(Default::default)
                                .change(*kind, count);
                        }
                    }
                }
                None
            }
            Effect::PutCountersFrom {
                from,
                on,
                kind: only,
            } => {
                // "Double the counters on each X" (`from == on`) reads every
                // permanent's own counters; otherwise one source feeds all.
                let shared = (from != on).then(|| self.selected_counters(from, frame));
                let mut events = Vec::new();
                for id in self.selected_permanents(on, frame) {
                    let permanent = self.live_permanent(id);
                    let counters = shared.as_ref().unwrap_or(&permanent.counters);
                    for (kind, delta) in counters.iter() {
                        if only.is_some_and(|only| only != kind) {
                            continue;
                        }
                        events.push(ProposedEvent::CounterChange {
                            provenance: crate::flow::proposed_event::CounterProvenance::new(
                                crate::flow::proposed_event::EventCause::Effect,
                            ),
                            target: permanent.object,
                            kind,
                            delta,
                            by: Some(frame.actor),
                        });
                    }
                }
                frame.batch = Some(self.event_batch(EventBinding::None, events));
                None
            }
            Effect::MoveCounters {
                from,
                to,
                kind,
                count,
            } => {
                // CR 122.5 & CR 609.3: moving removes up to the available
                // counters from `from` and puts that many onto `to` in one
                // event batch so replacements and triggers apply to both.
                frame.results_mut().counters_moved = 0;
                let requested = self.effect_value(count, frame);
                if requested <= 0 {
                    return None;
                }
                let from_ids = self.selected_permanents(from, frame);
                let to_ids = self.selected_permanents(to, frame);
                let ([from_id], [to_id]) = (from_ids.as_slice(), to_ids.as_slice()) else {
                    return None;
                };
                if from_id == to_id {
                    return None;
                }
                // CR 122.5: counters that can't be put on the destination
                // are not removed from the source.
                if !self.can_have_counters_put_on(*to_id) {
                    return None;
                }
                let from_permanent = self.state.permanents[*from_id].as_ref()?;
                let kind = match *kind {
                    Some(kind) => kind,
                    None => {
                        let present: Vec<_> = CounterKind::ALL
                            .into_iter()
                            .filter(|kind| from_permanent.counter_count(*kind) > 0)
                            .collect();
                        // One kind is no choice.
                        match present[..] {
                            [] => return None,
                            [only] => only,
                            _ => {
                                let options = present.into_iter().map(|kind| {
                                    vec![Effect::MoveCounters {
                                        from: from.clone(),
                                        to: to.clone(),
                                        kind: Some(kind),
                                        count: EffectValue::Fixed(requested),
                                    }]
                                });
                                return Some(Ok(Decision::ChooseOption {
                                    player: frame.actor,
                                    options: options.collect(),
                                }));
                            }
                        }
                    }
                };
                let available = from_permanent.counter_count(kind);
                let amount = available.min(requested);
                if amount <= 0 {
                    return None;
                }
                let (Some(from_object), Some(to_object)) = (
                    self.permanent_object(*from_id),
                    self.permanent_object(*to_id),
                ) else {
                    return None;
                };
                let provenance = crate::flow::proposed_event::CounterProvenance::new(
                    crate::flow::proposed_event::EventCause::Effect,
                );
                let events = [
                    ProposedEvent::CounterChange {
                        provenance,
                        target: from_object,
                        kind,
                        delta: -amount,
                        by: Some(frame.actor),
                    },
                    ProposedEvent::CounterChange {
                        provenance,
                        target: to_object,
                        kind,
                        delta: amount,
                        by: Some(frame.actor),
                    },
                ];
                frame.batch = Some(self.event_batch(EventBinding::CountersMoved, events));
                None
            }
            Effect::AddAnotherCounter { what, kind } => {
                // CR 122.1, 608.2d: the kind is chosen among those present as it resolves.
                let [id] = self.selected_permanents(what, frame)[..] else {
                    return None;
                };
                let permanent = self.state.permanents[id].as_ref()?;
                let kind = match *kind {
                    Some(kind) => kind,
                    None => {
                        let present: Vec<_> = CounterKind::ALL
                            .into_iter()
                            .filter(|kind| permanent.counter_count(*kind) > 0)
                            .collect();
                        match present[..] {
                            [] => return None,
                            [only] => only,
                            _ => {
                                let options = present.into_iter().map(|kind| {
                                    vec![Effect::AddAnotherCounter {
                                        what: what.clone(),
                                        kind: Some(kind),
                                    }]
                                });
                                return Some(Ok(Decision::ChooseOption {
                                    player: frame.actor,
                                    options: options.collect(),
                                }));
                            }
                        }
                    }
                };
                if permanent.counter_count(kind) <= 0 || !self.can_have_counters_put_on(id) {
                    return None;
                }
                let object = self.permanent_object(id)?;
                frame.batch = Some(self.event_batch(
                    EventBinding::None,
                    [ProposedEvent::CounterChange {
                        provenance: crate::flow::proposed_event::CounterProvenance::new(
                            crate::flow::proposed_event::EventCause::Effect,
                        ),
                        target: object,
                        kind,
                        delta: 1,
                        by: Some(frame.actor),
                    }],
                ));
                None
            }
            Effect::Sacrifice {
                who,
                what,
                optional,
                exploit,
            } => {
                debug_assert!(
                    !optional || what.is_chosen(),
                    "\"you may sacrifice\" chooses among permanents"
                );
                // A player sacrifices only what they control (CR 701.21a).
                let players = self.selected_players(who, frame);
                let events = self
                    .selected_permanents(what, frame)
                    .into_iter()
                    .filter_map(|id| {
                        let permanent = self.state.permanents[id].as_ref()?;
                        if !players.clone().any(|player| player == permanent.controller) {
                            return None;
                        }
                        self.effect_sacrifice(frame, permanent)
                    });
                // The exploit ability's source exploits only while it is
                // still on the battlefield as the ability resolves.
                let exploiter = frame
                    .source_ref()
                    .filter(|&source| *exploit && self.lookup_current_permanent(source).is_ok());
                // "If you do" reads only what the resolving player sacrificed.
                let binding = if let Some(exploiter) = exploiter {
                    EventBinding::Exploit { exploiter }
                } else if *who == PlayerSelector::You {
                    EventBinding::Moved {
                        holder: None,
                        reordered: Vec::new(),
                        linked: None,
                        shuffle: false,
                        library_end: None,
                        reveal: false,
                        attacking: None,
                    }
                } else {
                    EventBinding::OwnSacrifices
                };
                frame.batch = Some(self.event_batch(binding, events));
                None
            }
            Effect::Move {
                unrevealed,
                face_down,
                cloaked,
                shuffled,
                library_end,
                library_depth,
                what,
                to,
                tapped,
                transformed,
                attacking,
                attacking_player,
                under,
                with_counters,
                entry_modifications,
                linked,
                optional: _,
                attach_to,
            } => {
                // CR 401.5: "just beneath the top X cards".
                let depth_end = library_depth.as_ref().map(|depth| {
                    match u8::try_from(self.effect_value(depth, frame).max(0)) {
                        Ok(0) => LibraryEnd::Top,
                        Ok(depth) => LibraryEnd::FromTop(depth.saturating_add(1)),
                        Err(_) => LibraryEnd::Bottom,
                    }
                });
                let library_end = &depth_end.or(*library_end);
                // Select before clearing: a `Moved` selector reads the objects
                // the previous instruction moved (flicker's return).
                let mut selected = self.select(what, frame);
                if *shuffled {
                    use rand::seq::SliceRandom;
                    selected.shuffle(&mut self.state.rng);
                }
                frame.results_mut().moved.clear();
                frame.results_mut().moved_from = Default::default();
                let source = frame.source_ref();
                // The owner still shuffles when the specific object
                // to be shuffled has left its original zone.
                if selected.is_empty()
                    && *to == ZoneType::Library
                    && library_end.is_none()
                    && *what == ObjectSelector::This
                {
                    if let Some(owner) = source.and_then(|object| self.object_owner(object)) {
                        self.shuffle_library(owner);
                    }
                }
                // "Until this leaves the battlefield" (CR 610.3 pragmatics,
                // Banisher Priest ruling): the exact source must still be on
                // the battlefield; a later incarnation of the same card does
                // not keep the old link alive.
                if *linked == Some(LinkedExile::UntilSourceLeaves)
                    && source.is_none_or(|source| self.lookup_current_permanent(source).is_err())
                {
                    return None;
                }
                let controller = match under {
                    None => Some(frame.actor),
                    Some(EntersUnder::Owner) => None,
                    Some(EntersUnder::Player(who)) => Some(self.selected_player(who, frame)?),
                };
                // "Attached to target opponent" or "to target creature":
                // nothing to attach to once that target is no longer legal.
                // CR 303.4g: an Aura without its host stays put; CR 301.5c: any
                // other permanent (an Equipment) enters unattached instead.
                let attach_choice = match attach_to {
                    Some(AttachHost::Permanent(host)) => match host.as_ref() {
                        // An `except` clause has no entry-time form yet; it leaves
                        // the host unresolved rather than being dropped.
                        ObjectSelector::Chosen {
                            clause,
                            except: None,
                        } => Some(std::sync::Arc::new((**clause).clone())),
                        _ => None,
                    },
                    _ => None,
                };
                let attached_to = attach_to
                    .as_ref()
                    .filter(|_| attach_choice.is_none())
                    .and_then(|host| self.attach_hosts(host, frame).into_iter().next());
                let host_missing =
                    attach_to.is_some() && attach_choice.is_none() && attached_to.is_none();
                let mut counters = Counters::default();
                let mut conditional = Vec::new();
                for entry in with_counters {
                    let count = self.effect_value(&entry.count, frame).max(0);
                    match &entry.if_entering {
                        None => {
                            counters.change(entry.kind, count);
                        }
                        Some(predicate) if count > 0 => {
                            conditional.push(((**predicate).clone(), entry.kind, count));
                        }
                        Some(_) => {}
                    }
                }
                let entry_modifications = (!entry_modifications.is_empty()
                    || !conditional.is_empty())
                .then(|| {
                    std::sync::Arc::new(super::proposed_event::EntryModifications {
                        modifications: entry_modifications
                            .iter()
                            .map(|m| m.resolve(|value| self.effect_value(value, frame)))
                            .collect(),
                        source: source.and_then(|source| self.observed_source_definition(source)),
                        controller: frame.actor,
                        conditional_counters: conditional,
                    })
                });
                let library_top_departure = what.is_library_top();
                let cards_this_way = matches!(
                    super::value::selector_base(what),
                    ObjectSelector::CardsThisWay
                );
                let inspected_selection = frame.scope().selected_from.is_none()
                    && !(*to == ZoneType::Hand && *unrevealed)
                    && !(*to == ZoneType::Exile && *face_down)
                    && selects_scoped_partition(what);
                let ninja_defender = frame.env.spent.returned_attack_target();
                let mut events = Vec::new();
                let mut reordered = Vec::new();
                let reads_departed_pt = reads_power_or_toughness(frame);
                for object in selected {
                    let from = self.state.zones.zone_of(object);
                    // CR 608.2h: a later instruction reads a characteristic-
                    // defined card as it last existed in the graveyard.
                    if reads_departed_pt
                        && from == Some(ZoneType::Graveyard)
                        && self.state[object].pt_cda().is_some()
                    {
                        let (power, toughness) = self.object_pt(object);
                        let departed = DepartedPt {
                            object,
                            power,
                            toughness,
                        };
                        frame.results_mut().departed_pt = frame
                            .results()
                            .departed_pt
                            .iter()
                            .copied()
                            .chain([departed])
                            .collect();
                    }
                    // "Put that card on top" of the library it is already in
                    // (Cruel Tutor, after its shuffle) only reorders it.
                    if let (Some(ZoneType::Library), ZoneType::Library, Some(_)) =
                        (from, *to, library_end)
                    {
                        reordered.push(object);
                        continue;
                    }
                    if host_missing
                        && *to == ZoneType::Battlefield
                        && self.state[object].has_subtype("Aura")
                    {
                        continue;
                    }
                    // A token cannot return after leaving the battlefield (CR 111.7).
                    if *to == ZoneType::Battlefield
                        && !self.state[object].is_card()
                        && from != Some(ZoneType::Battlefield)
                    {
                        continue;
                    }
                    // CR 701.20a: preserve other known positions when the departing
                    // card is identified. A private pick keeps its offset hidden.
                    let library_departure = if library_top_departure {
                        LibraryDeparture::Top
                    } else if from == Some(ZoneType::Library)
                        && (inspected_selection
                            || (cards_this_way
                                && self.was_revealed_in_library(self.state[object].owner, object)))
                    {
                        LibraryDeparture::Inspected
                    } else {
                        LibraryDeparture::Unspecified
                    };
                    let entry = if *to == ZoneType::Battlefield {
                        ZoneEntry {
                            // CR 702.49a: ninjutsu enters attacking the returned
                            // creature's defender, if it is still attackable.
                            attack_target: ninja_defender.filter(|&defender| {
                                *attacking
                                    && self.state.combat.is_some()
                                    && self
                                        .attack_targets(frame.actor)
                                        .any(|target| target == defender)
                            }),
                            tapped: *tapped,
                            face: if *cloaked {
                                EntryFace::Cloaked
                            } else if *face_down {
                                EntryFace::FaceDown
                            } else if *transformed {
                                EntryFace::Transformed
                            } else {
                                EntryFace::Front
                            },
                            counters: counters.clone(),
                            entry_modifications: entry_modifications.clone(),
                            controller,
                            attached_to,
                            attach_choice: attach_choice.clone(),
                            library_departure,
                            ..ZoneEntry::default()
                        }
                    } else {
                        // "exile it with a stash counter on it" (CR 122.1) or
                        // "exile them face down" (CR 406.3).
                        ZoneEntry {
                            face_down: *face_down && *to == ZoneType::Exile,
                            counters: counters.clone(),
                            library_departure,
                            madness: (from == Some(ZoneType::Exile)
                                && *to == ZoneType::Graveyard
                                && source == Some(object)
                                && self.resolving_madness(frame))
                            .then_some(super::proposed_event::MadnessMove::Fallback),
                            discard: (from == Some(ZoneType::Hand) && *to == ZoneType::Graveyard)
                                .then(|| DiscardCause::effect(frame)),
                            ..ZoneEntry::default()
                        }
                    };
                    if entry
                        .discard
                        .is_some_and(|cause| self.discard_prohibited(object, cause))
                    {
                        continue;
                    }
                    events.push(self.zone_move_proposal(object, *to, entry));
                }
                let order = match library_end {
                    Some(LibraryEnd::Top | LibraryEnd::Bottom) if !events.is_empty() => None,
                    Some(end) => {
                        self.reorder_library_cards(std::mem::take(&mut reordered), &[], *end, frame)
                    }
                    None => None,
                };
                frame.batch = Some(
                    self.event_batch(
                        EventBinding::Moved {
                            holder: (*linked == Some(LinkedExile::UntilOpponentBecomesMonarch))
                                .then(|| frame.env.resolving_controller),
                            reordered,
                            linked: linked.and_then(|linked| {
                                self.linked_ability_source(frame)
                                    .map(|source| (source, linked))
                            }),
                            shuffle: *to == ZoneType::Library && library_end.is_none(),
                            library_end: *library_end,
                            reveal: *to == ZoneType::Hand && !unrevealed,
                            attacking: (*attacking
                                && *to == ZoneType::Battlefield
                                && ninja_defender.is_none())
                            .then(|| match attacking_player {
                                None => Some(
                                    crate::flow::proposed_event::AttackingDestination::AnyDefender,
                                ),
                                // An unresolved player means the arrival is
                                // not attacking (CR 506.3b).
                                Some(selector) => self
                                    .selected_player(selector, frame)
                                    .map(crate::flow::proposed_event::AttackingDestination::Player),
                            })
                            .flatten(),
                        },
                        events,
                    ),
                );
                order
            }
            Effect::Prepare { what } | Effect::Unprepare { what } => {
                for id in self.selected_permanents(what, frame) {
                    if matches!(effect, Effect::Prepare { .. }) {
                        self.prepare(id);
                    } else {
                        self.unprepare(self.live_permanent(id).object);
                    }
                }
                None
            }
            Effect::LinkExiled { what, to } => {
                // PaidToward already names the exile arrivals. Tokens that
                // ceased to exist and cards that moved again cannot be linked.
                let mut exiled = self.select(what, frame);
                exiled.retain(|&object| self.state.zones.zone_of(object) == Some(ZoneType::Exile));
                for host in self.select(to, frame) {
                    let link = self.linked_to_printed(host);
                    for &card in &exiled {
                        self.state.link_exile(
                            link.creator,
                            link.set,
                            card,
                            crate::flow::trigger::ExileReturn::Never,
                        );
                    }
                }
                None
            }
            Effect::SetClassLevel(level) => {
                if let Some(id) = self.source_permanent_id(frame) {
                    self.set_class_level(id, *level);
                }
                None
            }
            Effect::Suspect { what } => {
                let mut suspected = false;
                for id in self.selected_permanents(what, frame) {
                    suspected |= self.suspect(id);
                }
                frame.results_mut().suspected = suspected;
                None
            }
            Effect::Unsuspect { what } => {
                self.unsuspect(self.selected_permanents(what, frame));
                None
            }
            Effect::PhaseOut { what } => {
                let selected = self.selected_permanents(what, frame);
                self.phase_out(selected);
                None
            }
            Effect::Monstrosity { what, amount } => {
                let mut permanents = self.select(what, frame);
                permanents.retain(|&object| {
                    self.lookup_current_permanent(object).is_ok_and(|id| {
                        !self
                            .live_permanent(id)
                            .has_designation(Designation::Monstrous)
                    })
                });
                if permanents.is_empty() {
                    return None;
                }
                let amount = self.effect_value(amount, frame).max(0);
                let events: Vec<_> = permanents
                    .iter()
                    .filter_map(|&object| {
                        ProposedEvent::put_counters(
                            Affected::Object(object),
                            CounterKind::PlusOnePlusOne,
                            amount,
                            frame.actor,
                        )
                    })
                    .collect();
                frame.batch = Some(
                    self.event_batch(EventBinding::Monstrosity { permanents, amount }, events),
                );
                None
            }
            Effect::RingTemptsYou => {
                let player = frame.actor;
                if self.state.players[player.0].ring_temptations == 0 {
                    self.create_emblem("emblem.the_ring", player);
                }
                self.state.advance_ring_temptations(player);
                let board = self.layer_board();
                let candidates: Vec<_> = self
                    .iter_battlefield_permanents(player)
                    .filter(|&id| board.view(id).types.is_creature())
                    .map(|id| self.live_permanent(id).object)
                    .collect();
                if candidates.is_empty() {
                    self.emit(GameEvent::RingTempted {
                        player,
                        bearer: None,
                    });
                    return None;
                }
                Some(Decision::select_one(
                    player,
                    candidates,
                    vec![Effect::ChooseRingBearer {
                        what: ObjectSelector::Selected,
                    }],
                ))
            }
            Effect::ChooseRingBearer { what } => {
                let player = frame.actor;
                let chosen = self.selected_permanents(what, frame).into_iter().next()?;
                let previous = self
                    .iter_battlefield_including_phased_out(player)
                    .find(|&id| {
                        self.live_permanent(id)
                            .has_designation(Designation::RingBearer)
                    });
                if previous != Some(chosen) {
                    if let Some(id) = previous {
                        self.state.edit_permanent(id, |p| {
                            p.set_designation(Designation::RingBearer, false)
                        });
                    }
                    self.state.edit_permanent(chosen, |p| {
                        p.set_designation(Designation::RingBearer, true)
                    });
                }
                self.emit(GameEvent::RingTempted {
                    player,
                    bearer: Some(self.live_permanent(chosen).object),
                });
                None
            }
            Effect::Harness { what } => {
                for id in self.selected_permanents(what, frame) {
                    self.harness(id);
                }
                None
            }
            Effect::TurnFaceUp { what } => {
                // Select before clearing: "return it face down, then turn it
                // face up" reads the objects the previous instruction moved.
                let selected = self.selected_permanents(what, frame);
                // What actually turned face up answers a following "if you
                // can't" (CR 701.40g).
                frame.results_mut().moved.clear();
                frame.results_mut().moved_from = Default::default();
                let mut counters = Vec::new();
                for id in selected {
                    let object = self.live_permanent(id).object;
                    if self.turn_permanent_face_up(object, frame.actor, 0, &mut counters) {
                        frame.results_mut().moved.push(object);
                    }
                }
                if !counters.is_empty() {
                    frame.batch = Some(self.event_batch(EventBinding::None, counters));
                }
                None
            }
            Effect::UnlockDoor { what, mode } => {
                let rooms = self.selected_permanents(what, frame);
                for &id in &rooms {
                    let permanent = self.live_permanent(id);
                    let mut changeable = RoomDoor::ALL
                        .into_iter()
                        .filter(|d| mode.changes(permanent.has_designation(d.designation())));
                    let Some(door) = changeable.next() else {
                        continue;
                    };
                    if rooms.len() == 1 && changeable.next().is_some() {
                        return Some(Ok(Decision::ChooseRoomDoor {
                            player: frame.actor,
                            room: permanent.object,
                            mode: *mode,
                        }));
                    }
                    if permanent.has_designation(door.designation()) {
                        self.lock_door(id, door);
                    } else {
                        self.unlock_door(id, door);
                    }
                }
                None
            }
            Effect::Solve { what } => {
                for id in self.selected_permanents(what, frame) {
                    self.solve(id);
                }
                None
            }
            Effect::Enlist => {
                if let (Some(attacker), Some(enlisted)) = (
                    self.source_permanent_id(frame),
                    frame
                        .results()
                        .chosen
                        .and_then(|object| self.state.permanent_of(object)),
                ) {
                    self.enlist(attacker, enlisted);
                }
                None
            }
            Effect::Tap { what } => {
                self.break_simultaneous_batch();
                for id in self.selected_permanents(what, frame) {
                    let by = match (
                        frame.scope().selected_by_each,
                        *what == ObjectSelector::Selected,
                    ) {
                        (true, true) => self.state.permanents[id]
                            .as_ref()
                            .map_or(frame.actor, |permanent| permanent.controller),
                        _ => frame.actor,
                    };
                    self.tap_in_batch(id, false, Some(by));
                }
                None
            }
            Effect::Unattach { what } => {
                for id in self.selected_permanents(what, frame) {
                    self.detach_permanent(id);
                }
                None
            }
            Effect::Untap { what } => {
                for id in self.selected_permanents(what, frame) {
                    self.untap_permanent(id);
                }
                None
            }
            Effect::RemoveAllCounters { from, kind } => {
                let kinds = match kind {
                    Some(kind) => std::slice::from_ref(kind),
                    None => &CounterKind::ALL[..],
                };
                for affected in self.resolve_affected(from, frame) {
                    match affected {
                        Affected::Object(object) => {
                            let Ok(id) = self.lookup_current_permanent(object) else {
                                continue;
                            };
                            for &kind in kinds {
                                let count = self.state.permanents[id]
                                    .as_ref()
                                    .map_or(0, |permanent| permanent.counter_count(kind));
                                if count > 0 {
                                    self.remove_effect_counters(affected, kind, count);
                                    let left = self.state.permanents[id]
                                        .as_ref()
                                        .map_or(count, |permanent| permanent.counter_count(kind));
                                    frame.results_mut().counters_removed += count - left;
                                }
                            }
                        }
                        // Players hold counters too (CR 122.1: poison, energy, ...).
                        Affected::Player(player) => {
                            for &kind in kinds {
                                let count = self.state.players[player.0].counters.get(kind);
                                if count > 0 {
                                    self.remove_effect_counters(affected, kind, count);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                None
            }
            Effect::RemoveCounters {
                from,
                count,
                optional,
                chosen,
            } => {
                let permanents = self.selected_permanents(from, frame);
                let mut remaining = self.effect_value(count, frame);
                // A card in exile keeps counters too (CR 122.1, 702.62a).
                if permanents.is_empty() && !self.state.object_counters.is_empty() {
                    if let Some(kind) = *chosen {
                        for object in self.select(from, frame) {
                            frame.results_mut().counters_removed +=
                                self.remove_exiled_counters(object, kind, remaining);
                        }
                        return None;
                    }
                }
                if let Some(kind) = *chosen {
                    for &id in &permanents {
                        let present = |game: &Self| {
                            game.state.permanents[id]
                                .as_ref()
                                .map_or(0, |permanent| permanent.counter_count(kind))
                        };
                        let before = present(self);
                        if before > 0 {
                            if let Some(object) = self.permanent_object(id) {
                                self.remove_effect_counters(Affected::Object(object), kind, 1);
                            }
                            frame.results_mut().counters_removed += before - present(self);
                        }
                    }
                    remaining -= 1;
                }
                // Choosing among kinds continues on one permanent only.
                let [permanent_id] = permanents[..] else {
                    return None;
                };
                let permanent = self.state.permanents[permanent_id].as_ref()?;
                let mut options: Vec<Vec<Effect>> = CounterKind::ALL
                    .into_iter()
                    .filter(|kind| remaining > 0 && permanent.counter_count(*kind) > 0)
                    .map(|kind| {
                        vec![Effect::RemoveCounters {
                            from: from.clone(),
                            count: EffectValue::Fixed(remaining),
                            optional: *optional,
                            chosen: Some(kind),
                        }]
                    })
                    .collect();
                if options.is_empty() {
                    return None;
                }
                // "Up to": stopping is a legal choice. Otherwise every
                // remaining counter must go while any is left.
                if *optional {
                    options.push(Vec::new());
                }
                Some(Decision::ChooseOption {
                    player: frame.actor,
                    options,
                })
            }
            Effect::Destroy {
                what,
                cant_regenerate,
            } => {
                // One simultaneous destruction: leave-the-battlefield
                // abilities look back at the permanents as they all were
                // before it (CR 603.10a).
                let events = self
                    .selected_permanents(what, frame)
                    .into_iter()
                    .filter_map(|id| self.permanent_object(id))
                    .map(|target| ProposedEvent::Destroy {
                        target,
                        cause: EventCause::Effect,
                        cant_regenerate: *cant_regenerate,
                    });
                frame.batch = Some(self.event_batch(EventBinding::Destroyed, events));
                None
            }
            Effect::DistributeCountersToTappedOpponentCreatures { kind, count } => {
                let recipients: Vec<_> = self
                    .iter_battlefield_permanents(PlayerId(1 - frame.actor.0))
                    .filter(|&id| self.permanent_is_battlefield_creature(id))
                    .filter_map(|id| self.state.permanents[id].as_ref())
                    .filter(|permanent| permanent.tapped)
                    .map(|permanent| permanent.object)
                    .collect();
                (*count > 0 && !recipients.is_empty()).then_some(Decision::DistributeCounters {
                    player: frame.actor,
                    kind: *kind,
                    remaining: *count,
                    recipients,
                    allocations: Vec::new(),
                })
            }
            Effect::ExchangeLifeTotals { with } => {
                frame.results_mut().life_lost = 0;
                let other = self.selected_player(with, frame)?;
                let me = frame.actor;
                let life = |game: &Self, player: PlayerId| game.state.players[player.0].life;
                let (mine, theirs) = (life(self, me), life(self, other));
                let (high, low) = if mine > theirs {
                    (me, other)
                } else {
                    (other, me)
                };
                if other == me
                    || mine == theirs
                    || self.life_total_cant_change(high)
                    || !self.can_gain_life(low)
                {
                    return None;
                }
                let diff = (mine - theirs).abs();
                frame.batch = Some(self.event_batch(
                    EventBinding::LifeExchange { player: me },
                    [
                        ProposedEvent::life_change(high, -diff),
                        ProposedEvent::life_change(low, diff),
                    ],
                ));
                None
            }
            Effect::SetLifeTotal { who, amount } => {
                let total = self.effect_value(amount, frame);
                let events: Vec<ProposedEvent> = self
                    .selected_players(who, frame)
                    .filter_map(|player| {
                        let delta = total.saturating_sub(self.state.players[player.0].life);
                        let possible = match delta.signum() {
                            0 => false,
                            1 => self.can_gain_life(player),
                            _ => !self.life_total_cant_change(player),
                        };
                        possible.then_some(ProposedEvent::life_change(player, delta))
                    })
                    .collect();
                frame.batch = Some(self.event_batch(EventBinding::None, events));
                None
            }
            Effect::RevealTopCrossLoseLife { players } => {
                let players: Vec<PlayerId> = self.selected_players(players, frame).collect();
                let tops: Vec<Option<ObjectId>> = players
                    .iter()
                    .map(|&player| self.library_top_objects(player, 1).into_iter().next())
                    .collect();
                let revealed: Vec<ObjectId> = tops.iter().flatten().copied().collect();
                self.reveal_cards(&revealed);
                for (&player, top) in players.iter().zip(&tops) {
                    if let Some(top) = top {
                        self.remember_library_objects(player, &[*top], Audience::Public);
                    }
                }
                let losses: Vec<ProposedEvent> = players
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &player)| {
                        let other = tops
                            .iter()
                            .enumerate()
                            .filter(|&(j, _)| j != i)
                            .find_map(|(_, top)| *top)?;
                        let amount = i32::from(self.object_mana_value(other));
                        (amount > 0).then_some(ProposedEvent::life_change(player, -amount))
                    })
                    .collect();
                frame.results_mut().this_way = revealed;
                if !losses.is_empty() {
                    frame.batch = Some(self.event_batch(EventBinding::None, losses));
                }
                None
            }
            Effect::DrainLife { amount } => {
                let amount = self.effect_value(amount, frame).max(0);
                frame.batch = Some(self.event_batch(
                    EventBinding::None,
                    [
                        ProposedEvent::life_change(PlayerId(1 - frame.actor.0), -amount),
                        ProposedEvent::life_change(frame.actor, amount),
                    ],
                ));
                None
            }
            Effect::MillCards { count, player } => {
                let count = self.effect_value(count, frame).max(0);
                let events: Vec<_> = self
                    .selected_players(player, frame)
                    .map(|player| ProposedEvent::Mill { player, count })
                    .collect();
                frame.results_mut().this_way.clear();
                frame.batch = Some(self.event_batch(EventBinding::Milled, events));
                None
            }
            Effect::SelectObjects {
                from,
                predicate,
                max_mana_value,
                max_total_mana_value,
                exact_mana_value,
                slots,
                slot_per_color,
                min,
                max,
                may,
                distinct_names,
                distinct_powers,
                random,
                effects,
                if_declined,
            } => {
                // One predicate, read once, both offers the candidates and
                // is stored as the selection's sampling commitment. A mana
                // value bound read now ("less than or equal to the number of
                // lands you control") joins it, so the offer shows the limit;
                // a bound below zero admits no card.
                let color_slots: Vec<CardPredicate>;
                let slots = if *slot_per_color {
                    let colors = self.colors_among_permanents(
                        frame.actor,
                        &CardPredicate::default(),
                        Asker::Frame(frame),
                    );
                    color_slots = Color::COLORS
                        .into_iter()
                        .filter(|color| colors & color.bit() != 0)
                        .map(|color| {
                            CardPredicate::default().with(|fields| fields.colors_any = vec![color])
                        })
                        .collect();
                    &color_slots
                } else {
                    slots
                };
                let mut predicate = self.captured_selection_predicate(predicate, frame);
                let max_mv = max_mana_value
                    .as_ref()
                    .map(|value| self.effect_value(value, frame));
                // A total budget is read once; a negative one admits no pick.
                let total_mv = max_total_mana_value
                    .as_ref()
                    .map(|value| self.effect_value(value, frame));
                let exact_mv = exact_mana_value
                    .as_ref()
                    .map(|value| self.effect_value(value, frame));
                let exact_bound = exact_mv.and_then(|exact| u8::try_from(exact).ok());
                let mut admits_none = max_mv.is_some_and(|limit| limit < 0)
                    || total_mv.is_some_and(|limit| limit < 0)
                    || (exact_mv.is_some() && exact_bound.is_none());
                let upper = max_mv.and_then(|limit| u8::try_from(limit).ok());
                if upper.is_some() || exact_bound.is_some() {
                    predicate = Cow::Owned(predicate.with(|w| {
                        if let Some(bound) = upper {
                            w.max_mana_value =
                                Some(w.max_mana_value.map_or(bound, |n| n.min(bound)));
                        }
                        if let Some(exact) = exact_bound {
                            // Exactly N must still satisfy both printed bounds.
                            admits_none |= w.min_mana_value.is_some_and(|min| min > exact)
                                || w.max_mana_value.is_some_and(|max| max < exact);
                            w.min_mana_value = Some(exact);
                            w.max_mana_value = Some(exact);
                        }
                    }));
                }
                let outside = *from == ObjectSelector::OutsideGame;
                // A search of the library and outside the game (CR 400.11)
                // pools both; outside-game cards match by printing.
                let searches_both = matches!(
                    from,
                    ObjectSelector::Union(members)
                        if members.contains(&ObjectSelector::OutsideGame)
                            && members.contains(&ObjectSelector::Zone(ZoneType::Library))
                );
                let library = ObjectSelector::Zone(ZoneType::Library);
                // CR 724.4: controlling a player gives no access to cards
                // that player owns outside the game.
                let controlled_search =
                    searches_both && self.library_search_controller(frame.actor).is_some();
                let from = if controlled_search { &library } else { from };
                let searches_both = searches_both && !controlled_search;
                // A selection from a zone or from milled cards chooses cards, so
                // a transient token there is not a candidate. Other selectors
                // name objects: "create a token, then attach this to it" selects
                // the token through `CreatedThisWay`.
                let zones = self.selection_zones(from, frame);
                let searches_library = zones.iter().any(|(_, zone)| *zone == ZoneType::Library);
                let cards_only = !zones.is_empty()
                    || matches!(
                        from,
                        ObjectSelector::CardsThisWay
                            | ObjectSelector::LibraryTop(_)
                            | ObjectSelector::LibraryTopOf { .. }
                    );
                let outside_pool = if outside || searches_both {
                    self.outside_game_candidates(frame.actor, &predicate, Asker::Frame(frame))
                } else {
                    Vec::new()
                };
                let pool = if outside {
                    outside_pool.clone()
                } else {
                    self.select(from, frame)
                };
                // Choosing from another player's hand is looking at it; a
                // random pick looks at nothing.
                for &(owner, zone) in &zones {
                    if zone == ZoneType::Hand && !*random && owner != frame.actor {
                        self.remember_hand(owner);
                    }
                }
                let library_top = from.is_library_top();
                // Whose library the chooser looks into; only a player's own
                // look is that player's memory of it.
                let library_owner = self.library_top_owner(from, frame).unwrap_or(frame.actor);
                if library_top && library_owner == frame.actor {
                    self.remember_library_objects(frame.actor, &pool, Audience::Owner);
                } else if library_top && !*random {
                    self.remember_library_objects(library_owner, &pool, Audience::Opponent);
                }
                // Outside-game candidates already match the predicate's
                // printing.
                let candidates: Vec<_> = if admits_none {
                    Vec::new()
                } else if outside {
                    pool.clone()
                } else {
                    let graveyard_types = *from == ObjectSelector::Zone(ZoneType::Graveyard)
                        && predicate.only_card_types();
                    pool.iter()
                        .copied()
                        .filter(|&object| {
                            if searches_both && self.state.zones.zone_of(object).is_none() {
                                return outside_pool.contains(&object);
                            }
                            if cards_only && self.state.card_of(object).is_none() {
                                return false;
                            }
                            let matches_predicate = |predicate: &CardPredicate| {
                                self.matches_selection_predicate(from, frame, object, predicate)
                            };
                            let matches = if graveyard_types {
                                predicate.matches_card_types(self.state[object].types.types)
                            } else if slots.is_empty() {
                                matches_predicate(&predicate)
                            } else {
                                slots.iter().any(matches_predicate)
                            };
                            matches
                                && total_mv.is_none_or(|limit| {
                                    i32::from(self.object_mana_value(object)) <= limit
                                })
                                && !self.selection_refused(frame, object, effects)
                        })
                        .collect()
                };
                let mut max = self.effect_value(max, frame).max(0) as usize;
                if *slot_per_color && slots.is_empty() {
                    // No colors among your permanents: no card to choose.
                    max = 0;
                }
                if !slots.is_empty() {
                    max = max.min(self.filled_selection_slots(
                        slots.iter(),
                        candidates.iter().copied(),
                        Asker::Frame(frame),
                    ));
                }
                let available = if *distinct_powers {
                    candidates
                        .iter()
                        .map(|&object| self.object_pt(object).0)
                        .collect::<std::collections::HashSet<_>>()
                        .len()
                } else if *distinct_names {
                    candidates
                        .iter()
                        .map(|&object| self.state.entry_object(object).name.as_str())
                        .collect::<std::collections::HashSet<_>>()
                        .len()
                } else {
                    candidates.len()
                };
                // A total budget caps how many cards can be chosen at all:
                // count the cheapest candidates that fit under it.
                if let Some(limit) = total_mv {
                    let mut values: Vec<i32> = candidates
                        .iter()
                        .map(|&object| i32::from(self.object_mana_value(object)))
                        .collect();
                    values.sort_unstable();
                    let mut spent = 0;
                    let affordable = values
                        .into_iter()
                        .take_while(|value| {
                            spent += value;
                            spent <= limit
                        })
                        .count();
                    max = max.min(affordable);
                }
                let min = if *min == SELECT_EXACTLY_MAX {
                    max
                } else {
                    (*min).min(max)
                };
                let can_select = max > 0 && available > 0 && (!*may || available >= min);
                let min = min.min(available);
                if searches_library || searches_both {
                    frame.complete_with_event(GameEvent::LibrarySearched {
                        player: frame.actor,
                    });
                }
                if !can_select {
                    frame.select_scope(Vec::new(), pool, None, if_declined.clone());
                    None
                } else if *random {
                    // Nobody chooses (CR 701.9a): draw the cards from the
                    // game's own generator, so clones of one state agree.
                    let chosen: Vec<ObjectId> = candidates
                        .choose_multiple(self.state.rng_mut(), max.min(candidates.len()))
                        .copied()
                        .collect();
                    let unchosen = pool
                        .into_iter()
                        .filter(|object| !chosen.contains(object))
                        .collect();
                    frame.select_scope(chosen, unchosen, None, effects.clone());
                    None
                } else {
                    let look = if zones.is_empty() {
                        self.library_look(library_owner, from, &pool)
                    } else {
                        None
                    };
                    let selection =
                        |owner, zone, predicate: Cow<'_, CardPredicate>| ZoneSelection {
                            owner,
                            zone,
                            predicate: predicate.into_owned(),
                        };
                    Some(Decision::SelectObjects {
                        origin: match from {
                            ObjectSelector::OutsideGame => {
                                super::decision::SelectionOrigin::OutsideGame
                            }
                            _ if searches_both => super::decision::SelectionOrigin::OutsideGame,
                            ObjectSelector::CardsThisWay => {
                                super::decision::SelectionOrigin::Milled
                            }
                            _ if searches_library || library_top => {
                                super::decision::SelectionOrigin::Library
                            }
                            ObjectSelector::Zone(ZoneType::Hand) => {
                                super::decision::SelectionOrigin::Hand
                            }
                            _ => super::decision::SelectionOrigin::Other,
                        },
                        player: frame.actor,
                        from: match zones.as_slice() {
                            [] if library_top => Some(SelectionDomain::LibraryTop(Arc::new(
                                selection(library_owner, ZoneType::Library, predicate),
                            ))),
                            [] if look.is_some() => Some(SelectionDomain::LibraryPool(Arc::new(
                                selection(frame.actor, ZoneType::Library, predicate),
                            ))),
                            [] => None,
                            &[(owner, zone)] => Some(SelectionDomain::Zone(Arc::new(selection(
                                owner, zone, predicate,
                            )))),
                            zones => Some(SelectionDomain::Zones(
                                zones
                                    .iter()
                                    .map(|&(owner, zone)| selection(owner, zone, predicate.clone()))
                                    .collect(),
                            )),
                        },
                        pool,
                        look,
                        candidates,
                        selected: Vec::new(),
                        max_total_mana_value: total_mv
                            .map(|limit| u8::try_from(limit).unwrap_or(u8::MAX)),
                        slots: (!slots.is_empty()).then(|| slots.as_slice().into()),
                        min,
                        max,
                        may: *may,
                        distinct_names: *distinct_names,
                        distinct_powers: *distinct_powers,
                        effects: effects.clone(),
                        if_declined: if_declined.clone(),
                        walk: None,
                    })
                }
            }
            Effect::SelectTargetRequirement { index } => {
                frame.targets.active = frame.targets.clause_id(*index)?;
                None
            }
            Effect::TargetClause { .. }
            | Effect::BindColor { .. }
            | Effect::RestoreController(_) => {
                return Some(Err(AgentError(
                    "unlowered instruction in resolution".into(),
                )));
            }

            Effect::DiscardHand { who } => {
                let players = self.selected_players(who, frame);
                let hands = players.flat_map(|player| {
                    self.state
                        .zone_cards(ZoneType::Hand, player)
                        .map(|card| self.state.object_of(card))
                });
                frame.batch = Some(self.discard_batch(
                    EventBinding::ThisWay,
                    DiscardCause::effect(frame),
                    hands,
                ));
                None
            }
            // Cards already picked, one per chooser or more, leave together.
            Effect::DiscardCards { what } => {
                let mut cards = self.select(what, frame);
                // Only a card in a hand can be discarded (CR 701.9a).
                cards.retain(|&card| self.state.zones.zone_of(card) == Some(ZoneType::Hand));
                frame.results_mut().this_way.clear();
                frame.batch = Some(self.discard_batch(
                    EventBinding::ThisWay,
                    DiscardCause::effect(frame),
                    cards,
                ));
                None
            }
            Effect::Discard { who, count } => {
                frame.results_mut().this_way.clear();
                // Drawn cards stay bound only until the discard; a stale
                // binding would make identical hand cards distinguishable.
                frame.results_mut().moved.clear();
                frame.results_mut().moved_from = Default::default();
                let count = self.effect_value(count, frame);
                if count <= 0 {
                    return None;
                }
                let cause = frame.env.resolving_controller;
                let affected: Vec<PlayerId> = self
                    .selected_players(who, frame)
                    .filter(|&player| {
                        !self.opponent_effect_prohibits(
                            player,
                            cause,
                            &Modification::OpponentEffectsCantCauseDiscard,
                        )
                    })
                    .collect();
                let mut waiting = [self.active_player(), self.non_active_player()]
                    .into_iter()
                    .filter(|&player| affected.contains(&player) && self.hand_size(player) > 0);
                let player = waiting.next()?;
                match waiting.next() {
                    None => Some(Decision::Discard {
                        player,
                        remaining: (count as usize)
                            .min(self.state.zone_cards(ZoneType::Hand, player).count()),
                        selected: Vec::new(),
                    }),
                    Some(other) => self.walk_selection(
                        SelectionWalk {
                            from: ObjectSelector::Zone(ZoneType::Hand),
                            own: true,
                            by_you: false,
                            min: count.into(),
                            max: Some(count.into()),
                            max_total_power: None,
                            greatest: None,
                            card_types: Vec::new(),
                            card_type: None,
                            subtypes: Vec::new(),
                            subtype: None,
                            next_type: 0,
                            waiting: vec![player, other],
                            chosen: Vec::new(),
                            unchosen: Vec::new(),
                            discard_in_place: true,
                        },
                        vec![Effect::DiscardCards {
                            what: ObjectSelector::Selected,
                        }],
                        frame,
                    ),
                }
            }
            Effect::CopyTriggeringObject => {
                let departed = self.frame_departed(frame.current()).cloned();
                self.choose_copy_targets(frame.env.context?, frame.actor, &[], departed.as_deref())
            }
            Effect::ChangeTarget { what, may_keep } => {
                let object = self
                    .select_stack_target(what, frame)
                    .filter(|target| self.stack_index_of(*target).is_some())?;
                self.start_retarget(
                    frame.actor,
                    super::retarget::Retargeted::Stack(object),
                    *may_keep,
                )
            }
            Effect::AdditionalCombatPhase {
                attackers,
                followed_by_main,
                after_main,
            } => {
                // CR 500.8: "after this main phase" adds nothing outside a main phase.
                if (*followed_by_main || *after_main) && !self.state.turn.can_cast_sorceries() {
                    return None;
                }
                self.state
                    .push_additional_combat(crate::flow::turn::AdditionalCombat {
                        attackers: attackers.as_deref().cloned(),
                        followed_by_main: *followed_by_main,
                        after_main: *after_main,
                    });
                None
            }
            Effect::AdditionalStep { step, count } => {
                let count = self.effect_value(count, frame).max(0) as u32;
                self.state.add_steps(*step, count);
                None
            }
            Effect::TakeExtraTurn { who, during } => {
                // A target that is no longer a legal player takes no turn.
                let player = self.selected_player(who, frame)?;
                self.state.push_extra_turn(crate::flow::turn::ExtraTurn {
                    player,
                    during: during.clone(),
                    source: frame.env.source_identity.filter(|_| !during.is_empty()),
                });
                None
            }
            Effect::CopySpell {
                what,
                exceptions,
                targets,
            } => {
                let original = self.select_stack_target(what, frame)?;
                let resolved = self.resolve_copy_exceptions(exceptions, frame);
                let departed = self.frame_departed(frame.current()).cloned();
                let selector = match targets {
                    CopyTargets::MayChooseNew => {
                        return self
                            .choose_copy_targets(
                                original,
                                frame.actor,
                                &resolved,
                                departed.as_deref(),
                            )
                            .map(Ok);
                    }
                    CopyTargets::Each(selector) | CopyTargets::Set(selector) => selector,
                    CopyTargets::Keep => {
                        frame.scope_mut().created.clear();
                        if let Some(Target::StackSpell(copy)) = self.copy_stack_object(
                            original,
                            frame.actor,
                            &resolved,
                            departed.as_deref(),
                        ) {
                            frame.scope_mut().created.push(copy);
                        }
                        return None;
                    }
                };
                let candidates = self
                    .selected_permanents(selector, frame)
                    .into_iter()
                    .map(Target::Permanent);
                let legal = self.legal_spell_copy_targets(
                    original,
                    frame.actor,
                    &resolved,
                    candidates,
                    departed.as_deref(),
                );
                if matches!(targets, CopyTargets::Set(_)) && legal.len() > 1 {
                    let objects: Vec<_> = legal
                        .iter()
                        .filter_map(|target| self.target_object(*target))
                        .collect();
                    return Some(Ok(Decision::SelectObjects {
                        origin: SelectionOrigin::Other,
                        player: frame.actor,
                        from: None,
                        pool: objects.clone(),
                        look: None,
                        candidates: objects,
                        selected: Vec::new(),
                        max_total_mana_value: None,
                        slots: None,
                        min: 1,
                        max: 1,
                        distinct_names: false,
                        distinct_powers: false,
                        may: false,
                        walk: None,
                        effects: vec![Effect::CopySpell {
                            what: what.clone(),
                            exceptions: exceptions.clone(),
                            targets: CopyTargets::Set(ObjectSelector::Selected),
                        }],
                        if_declined: Vec::new(),
                    }));
                }
                if legal.len() > 1 {
                    return Some(Ok(Decision::OrderSpellCopies {
                        player: frame.actor,
                        spell: original,
                        exceptions: resolved,
                        recipients: legal
                            .into_iter()
                            .map(|target| self.target_object(target).expect("live copy recipient"))
                            .collect(),
                        next: 0,
                    }));
                }
                self.publish_spell_copies(
                    original,
                    frame.actor,
                    &resolved,
                    legal,
                    departed.as_deref(),
                );
                None
            }
            Effect::WinGame => {
                self.win_game(frame.actor);
                None
            }
            Effect::LoseGame => {
                self.lose_game(frame.actor);
                None
            }
            Effect::EndTheTurn => {
                // CR 725.1a: collect occurrences from earlier instructions
                // before discarding them. Later triggers wait for cleanup.
                self.collect_waiting_triggers();
                self.state.pending_triggers_mut().clear();
                self.capture_resolution(frame);
                *frame = Frame {
                    batch: Some(self.exile_stack()),
                    ..Frame::new(frame.actor, Vec::new())
                }
                .with_root(RootCompletion::EndTurn);
                None
            }
            Effect::ControlPlayer {
                player,
                duration,
                extra_turn_after,
            } => {
                for player in self.selected_players(player, frame).collect::<Vec<_>>() {
                    self.state
                        .push_player_control(crate::flow::turn::PlayerControl {
                            player,
                            controller: frame.actor,
                            duration: *duration,
                            active: false,
                            extra_turn_after: *extra_turn_after,
                        });
                }
                None
            }
            Effect::ExileMeldPair { .. } => {
                let source = frame.source_ref()?;
                let Some(chosen) = frame.results().chosen else {
                    return Some(Ok(Decision::ChooseObject {
                        player: frame.actor,
                        clause: ObjectClause::creature_you_control(),
                        excluded: self.source_permanent_id(frame).into_iter().collect(),
                        optional: false,
                        effect: Box::new(effect.clone()),
                    }));
                };
                let events = [source, chosen].into_iter().map(|object| {
                    self.zone_move_proposal(object, ZoneType::Exile, Default::default())
                });
                frame.batch = Some(self.event_batch(
                    EventBinding::Moved {
                        holder: None,
                        reordered: Vec::new(),
                        linked: None,
                        shuffle: false,
                        library_end: None,
                        reveal: false,
                        attacking: None,
                    },
                    events,
                ));
                None
            }
            Effect::MeldExiled { fronts, result } => {
                let [first, second] = *frame.results().moved.as_slice() else {
                    return None;
                };
                let cards = [self.state.card_of(first)?, self.state.card_of(second)?];
                let content = crate::cards::content_pack::default_content_pack();
                for ((object, card), name) in [first, second].into_iter().zip(cards).zip(fronts) {
                    if self.state.zones.zone_of(object) != Some(ZoneType::Exile)
                        || content.definition(self.state.cards[card].definition)?.name != *name
                    {
                        return None;
                    }
                }
                let entry = ZoneEntry {
                    face: EntryFace::Melded {
                        partner: cards[1],
                        result: content.definition_id(result)?,
                    },
                    ..Default::default()
                };
                frame.batch = Some(self.event_batch(
                    EventBinding::None,
                    [self.zone_move_proposal(first, ZoneType::Battlefield, entry)],
                ));
                None
            }
            Effect::SetDayNight(to) => {
                // Match what turned over now: a later instruction can turn
                // it back before the resolution ends (CR 603.2).
                self.set_day_night(*to);
                self.process_game_events();
                None
            }
            Effect::Transform { what, may } => {
                let cause = crate::flow::zones::TransformCause::Instruction;
                let selected = if *what == ObjectSelector::This {
                    // CR 701.27g: only if it hasn't turned over since this
                    // ability went on the stack.
                    let id = self.source_permanent_id(frame)?;
                    let unchanged = frame.env.source_transforms
                        == self.state.permanents[id].as_ref()?.transforms;
                    if unchanged {
                        vec![id]
                    } else {
                        Vec::new()
                    }
                } else {
                    self.selected_permanents(what, frame)
                };
                let selected: Vec<_> = selected
                    .into_iter()
                    .filter(|id| !*may || self.can_transform(*id, cause))
                    .collect();
                if selected.is_empty() {
                    return None;
                }
                if *may {
                    let mut payment = PaymentProgress::new(
                        frame.actor,
                        vec![CostComponent::mana(ManaCost::default())],
                        vec![Effect::Transform {
                            what: what.clone(),
                            may: false,
                        }],
                        Vec::new(),
                    );
                    payment.spends = None;
                    return Some(Ok(payment.decision()));
                }
                for id in selected {
                    self.transform_permanent(id, cause);
                }
                None
            }
            Effect::GainControl {
                player,
                what,
                duration,
            } => {
                // "If they do" (CR 608.2c) names the permanents whose
                // control actually changed to the player, bound as `Moved`.
                frame.results_mut().moved.clear();
                frame.results_mut().moved_from = Default::default();
                let player = self.selected_player(player, frame)?;
                let permanents = self.selected_permanents(what, frame);
                if permanents.is_empty() {
                    // CR 108.4a: a spell's controller on the stack changes
                    // for as long as it stays there, whatever the duration.
                    for target in self.select_stack_targets(what, frame) {
                        let Target::StackSpell(spell) = target else {
                            continue;
                        };
                        let index = self.stack_index_of(target)?;
                        if let StackObject::Spell(on_stack) =
                            &mut self.state.stack_objects_mut()[index]
                        {
                            on_stack.controller = player;
                            frame.results_mut().moved.push(spell);
                        }
                    }
                    return None;
                }
                let (source_object, duration) = self.attachment_bound_duration(frame, *duration)?;
                let mut affected = Vec::new();
                for id in permanents {
                    let permanent = self.live_permanent(id);
                    affected.push(Affected::Object(permanent.object));
                    if permanent.controller != player {
                        frame.results_mut().moved.push(permanent.object);
                    }
                }
                self.record_continuous(
                    frame.source(),
                    source_object,
                    player,
                    affected,
                    Modification::Control,
                    duration,
                );
                frame.results_mut().moved.retain(|&object| {
                    self.state
                        .permanent_of(object)
                        .is_some_and(|id| self.live_permanent(id).controller == player)
                });
                None
            }
            Effect::ExchangeControl { what } => {
                let pair = self.selected_permanents(what, frame);
                let [first, second] = pair[..] else {
                    return None;
                };
                let first_controller = self.live_permanent(first).controller;
                let second_controller = self.live_permanent(second).controller;
                if first_controller == second_controller {
                    return None;
                }
                for (player, id) in [(second_controller, first), (first_controller, second)] {
                    let affected = self.affected_permanent(id);
                    self.record_continuous(
                        frame.source(),
                        frame.source_ref(),
                        player,
                        affected,
                        Modification::Control,
                        EffectDuration::Indefinite,
                    );
                }
                None
            }
            Effect::Airbend { what } => {
                let events: Vec<_> = self
                    .select(what, frame)
                    .into_iter()
                    .filter(|&object| {
                        matches!(
                            self.state.zones.zone_of(object),
                            Some(ZoneType::Battlefield | ZoneType::Stack)
                        )
                    })
                    .map(|object| {
                        self.zone_move_proposal(object, ZoneType::Exile, ZoneEntry::default())
                    })
                    .collect();
                if !events.is_empty() {
                    frame.batch = Some(self.event_batch(
                        EventBinding::Bending {
                            player: frame.actor,
                            kind: crate::flow::turn::Bending::Air,
                        },
                        events,
                    ));
                }
                None
            }
            Effect::BecomePlotted { what } => {
                for object in self.select(what, frame) {
                    self.become_plotted(object);
                }
                None
            }
            Effect::GrantPlay {
                what,
                until,
                terms,
                to_owner,
                keyword,
            } => {
                let origin = frame
                    .source_ref()
                    .map(|source| self.state.source_base(source).0);
                let mut group = None;
                let reads_source = terms
                    .condition
                    .as_ref()
                    .is_some_and(|c| !c.needs().fits(ValueNeeds::default()));
                let source = match until {
                    PlayDuration::WhileControllingSource
                    | PlayDuration::WhileSourceOnBattlefield
                    | PlayDuration::WhileSourceFunctions => frame.source_ref(),
                    _ => frame.source_ref().filter(|_| reads_source),
                };
                let terms = Arc::new((**terms).clone());
                for object in self.select(what, frame) {
                    if self.state.card_of(object).is_none() {
                        continue;
                    }
                    let zone = self.state.zones.zone_of(object);
                    if !matches!(zone, Some(ZoneType::Exile | ZoneType::Graveyard))
                        || (*until == PlayDuration::WhileInExileAfterThisTurn
                            && zone != Some(ZoneType::Exile))
                    {
                        continue;
                    }
                    if group.is_none() {
                        group = terms
                            .plays_per_group()
                            .map(|plays| self.state.cast_permissions_mut().new_group(plays));
                    }
                    let grant = PlayGrant {
                        origin,
                        group,
                        keyword: *keyword,
                        expires_on_turn_of: (*until == PlayDuration::UntilYourNextTurn)
                            .then_some(frame.actor),
                        source,
                        ..self.bind_play_grant(
                            object,
                            if *to_owner {
                                self.state[object].owner
                            } else {
                                frame.actor
                            },
                            *until,
                            Arc::clone(&terms),
                        )
                    };
                    self.state.cast_permissions_mut().grant(grant);
                }
                None
            }
            Effect::ExileLinked {
                chooser,
                zone,
                predicate,
                up_to,
                until,
                terms,
                player,
                ..
            } => {
                let owner = self.selected_player(player, frame)?;
                if *zone == ZoneType::Hand {
                    self.reveal_hand(owner);
                }
                let decision = Decision::ExileLinked {
                    player: match chooser {
                        LinkedChooser::Controller => frame.actor,
                        LinkedChooser::Owner => owner,
                    },
                    owner,
                    zone: *zone,
                    predicate: (**predicate).clone(),
                    up_to: *up_to,
                    until: *until,
                    terms: terms.clone(),
                    grantee: frame.actor,
                    source: frame.source_ref(),
                };
                (!self
                    .linked_exile_candidates(&decision, Asker::Frame(frame))
                    .is_empty())
                .then_some(decision)
            }
            Effect::MayCast(window) => self.open_cast_window(window, frame),
            Effect::CumulativeUpkeep { each } => {
                let ages = self
                    .source_permanent_id(frame)
                    .and_then(|id| self.state.permanents[id].as_ref())?
                    .counter_count(CounterKind::Age);
                let cost = (0..ages).fold(ManaCost::default(), |cost, _| cost.plus(each));
                Some(Decision::Payment(PaymentProgress::new(
                    frame.actor,
                    vec![CostComponent::mana(cost)],
                    Vec::new(),
                    vec![Effect::sacrifice_this()],
                )))
            }
            Effect::Reveal { what } => {
                let objects = self.select(what, frame);
                frame.results_mut().cards_revealed = objects.len() as i32;
                if let Some((owner, ZoneType::Hand)) = self.selection_zone(what, frame) {
                    self.reveal_hand(owner);
                } else {
                    // Cards a player chose from their hand stay known there
                    // (CR 701.20a); the rest of the hand is not revealed.
                    let (in_hand, elsewhere): (Vec<ObjectId>, Vec<ObjectId>) =
                        objects.iter().copied().partition(|&object| {
                            self.state.zones.zone_of(object) == Some(ZoneType::Hand)
                        });
                    for owner in [PlayerId(0), PlayerId(1)] {
                        let held: Vec<_> = in_hand
                            .iter()
                            .copied()
                            .filter(|&object| self.state[object].owner == owner)
                            .collect();
                        if !held.is_empty() {
                            self.reveal_hand_cards(owner, &held);
                        }
                    }
                    self.reveal_cards(&elsewhere);
                }
                // Revealing shows identity (CR 701.20a). Its library position
                // becomes public only where the instruction names one: the top
                // cards, or what a selection of exactly the top card chose.
                // A card chosen from several looked-at cards, even through a
                // nested one-card selection, keeps its offset private.
                match (what, objects.as_slice()) {
                    (ObjectSelector::LibraryTop(_) | ObjectSelector::LibraryTopOf { .. }, top)
                        if !top.is_empty() =>
                    {
                        let owner = self.library_top_owner(what, frame).unwrap_or(frame.actor);
                        self.remember_library_objects(owner, top, Audience::Public);
                    }
                    // Each player's top cards revealed together ("each player
                    // reveals ... from the top of their library").
                    (ObjectSelector::Union(members), _)
                        if members.iter().all(|member| {
                            matches!(
                                member,
                                ObjectSelector::LibraryTop(_) | ObjectSelector::LibraryTopOf { .. }
                            )
                        }) =>
                    {
                        for member in members {
                            let top = self.select(member, frame);
                            if !top.is_empty() {
                                let owner =
                                    self.library_top_owner(member, frame).unwrap_or(frame.actor);
                                self.remember_library_objects(owner, &top, Audience::Public);
                            }
                        }
                    }
                    (ObjectSelector::Selected, [object])
                        if frame.scope().selected_library_top
                            && self.state.zones.zone_of(*object) == Some(ZoneType::Library) =>
                    {
                        self.remember_library_objects(
                            self.state[*object].owner,
                            &objects,
                            Audience::Public,
                        );
                    }
                    _ => {}
                }
                if *what == ObjectSelector::Selected {
                    frame.scope_mut().selected_revealed = true;
                }
                // "If a [card] is revealed this way" reads what was revealed.
                frame.results_mut().this_way = objects;
                None
            }
            Effect::RevealUntil {
                predicate,
                count,
                effects,
            } => {
                let count = self.effect_value(count, frame).clamp(0, u8::MAX.into()) as u8;
                let (found, passed) =
                    self.reveal_until(frame.actor, predicate, count, Asker::Frame(frame));
                frame.results_mut().cards_revealed = (found.len() + passed.len()) as i32;
                frame.select_scope(found, passed, None, effects.clone());
                None
            }
            Effect::ExileUntil {
                player,
                until,
                max_mana_value,
                effects,
                linked,
            } => {
                let bound = max_mana_value
                    .as_deref()
                    .map(|value| self.effect_value(value, frame));
                let players: Vec<_> = self.selected_players(player, frame).collect();
                let (mut found, mut exiled, mut passed) = (Vec::new(), Vec::new(), Vec::new());
                for player in players {
                    let mut total = 0;
                    let (cards, hit) = self.exile_until(player, |game, top| match &**until {
                        ExileStop::Card(predicate) => {
                            bound.is_none_or(|bound| {
                                i64::from(game.object_mana_value(top)) <= i64::from(bound)
                            }) && game.object_matches_predicate(top, predicate, Asker::Frame(frame))
                        }
                        ExileStop::TotalManaValue(at_least) => {
                            total += u32::from(game.object_mana_value(top));
                            total >= *at_least
                        }
                    });
                    let before_hit = cards.len() - usize::from(hit.is_some());
                    passed.extend_from_slice(&cards[..before_hit]);
                    exiled.extend(cards);
                    found.extend(hit);
                }
                let link_source = linked.then(|| self.linked_ability_source(frame)).flatten();
                if let Some(source) = link_source {
                    for &object in &exiled {
                        self.state.link_exile(
                            source.creator,
                            source.set,
                            object,
                            crate::flow::trigger::ExileReturn::Never,
                        );
                    }
                }
                let (selected, rest) = match &**until {
                    ExileStop::Card(_) => (found, passed),
                    ExileStop::TotalManaValue(_) => (exiled, Vec::new()),
                };
                frame.select_scope(selected, rest, None, effects.clone());
                None
            }
            Effect::Discover { value } => {
                // CR 701.57a, 107.1b: N is read once; the completion event
                // follows the cast-or-hand and bottom placement (CR 701.57b).
                let value = self.effect_value(value, frame).max(0);
                let player = frame.actor;
                let nonland = CardPredicate::nonland();
                let (mut passed, hit) = self.exile_until(player, |game, top| {
                    i32::from(game.object_mana_value(top)) <= value
                        && game.object_matches_predicate(top, &nonland, Asker::Frame(frame))
                });
                if hit.is_some() {
                    passed.pop();
                }
                // "The discovered card" (Hit the Mother Lode) reads what was exiled.
                let hit: Vec<_> = hit.into_iter().collect();
                frame.results_mut().this_way.clone_from(&hit);
                frame.complete_with_event(GameEvent::Discovered {
                    player,
                    value: value as u32,
                });
                let mut cast = CastWindow::new(CastFrom::Objects(ObjectSelector::Selected)).free();
                cast.mana_value = Some(CastManaValue::TotalAtMost(EffectValue::Fixed(value)));
                cast.if_none_cast = vec![Effect::move_to(ObjectSelector::Selected, ZoneType::Hand)];
                let mut to_bottom = Effect::move_to(ObjectSelector::Unselected, ZoneType::Library);
                if let Effect::Move { library_end, .. } = &mut to_bottom {
                    *library_end = Some(LibraryEnd::BottomRandom);
                }
                frame.select_scope(
                    hit,
                    passed,
                    None,
                    vec![Effect::MayCast(Box::new(cast)), to_bottom],
                );
                None
            }
            Effect::Paradigm => {
                self.start_paradigm(frame);
                None
            }
            Effect::RevealHandDiscardChosen {
                player,
                predicate,
                optional,
            } => {
                frame.results_mut().moved.clear();
                frame.results_mut().moved_from = Default::default();
                let owner = self.selected_player(player, frame)?;
                self.reveal_hand(owner);
                if self.opponent_effect_prohibits(
                    owner,
                    frame.env.resolving_controller,
                    &Modification::OpponentEffectsCantCauseDiscard,
                ) {
                    return None;
                }
                let decision = Decision::DiscardFromRevealedHand {
                    player: frame.actor,
                    owner,
                    predicate: (**predicate).clone(),
                    optional: *optional,
                };
                (!self.revealed_hand_candidates(&decision).is_empty()).then_some(decision)
            }
            Effect::LookAt { what } => {
                // Looking at your own hand teaches the opponent nothing; an
                // opponent's cards teach the controller their definitions.
                // Library cards stay private to the looker, who may be the
                // library's owner or not (CR 401.2); nothing is revealed.
                let objects = self.select(what, frame);
                for owner in [PlayerId(0), PlayerId(1)] {
                    let held = |zone| -> Vec<_> {
                        objects
                            .iter()
                            .copied()
                            .filter(|&object| {
                                self.state.zones.zone_of(object) == Some(zone)
                                    && self.state[object].owner == owner
                            })
                            .collect()
                    };
                    let (looked, in_hand) = (held(ZoneType::Library), held(ZoneType::Hand));
                    if !looked.is_empty() {
                        self.remember_library_objects(
                            owner,
                            &looked,
                            Audience::private(owner, frame.actor),
                        );
                    }
                    if owner != frame.actor {
                        self.remember_hand_minima(owner, &in_hand);
                    }
                }
                None
            }
            Effect::OwnerPutsIntoLibrary {
                target,
                top,
                if_top,
            } => {
                // A permanent, or a spell on the stack: moving a spell there
                // does not counter it (CR 701.6a).
                let chosen = self.present_primary_target(frame)?;
                let object_id = self.target_object(chosen)?;
                let target = ObjectSelector::Target(target.clone());
                let first_end = if *top {
                    LibraryEnd::Top
                } else {
                    LibraryEnd::FromTop(2)
                };
                let mut first = vec![Effect::put_in_library(target.clone(), first_end)];
                let bottom = Effect::put_in_library(target, LibraryEnd::Bottom);
                if *top && !if_top.is_empty() {
                    // A replacement can prevent the chosen top placement. Only
                    // the cards that reached the library earn its follow-up.
                    first.push(Effect::If {
                        condition: Box::new(Condition::compare(
                            EffectValue::Objects {
                                of: Box::new(ObjectSelector::Moved),
                                in_zone: Some(ZoneType::Library),
                            },
                            CompareOp::Gt,
                            0,
                        )),
                        then: if_top.clone(),
                        otherwise: vec![
                            Effect::put_in_library(ObjectSelector::Moved, LibraryEnd::Bottom),
                            bottom.clone(),
                        ],
                    });
                }
                Some(Decision::ChooseOption {
                    player: self.state[object_id].owner,
                    options: vec![first, vec![bottom]],
                })
            }
            Effect::MayLookAtWhileExiled {
                what,
                viewer,
                condition,
                until,
            } => {
                let viewer = match (viewer, frame.source_ref()) {
                    (ExileViewer::SourceController, Some(source)) => {
                        let mut viewers = BTreeSet::from([frame.actor]);
                        if let Ok(id) = self.lookup_current_permanent(source) {
                            viewers.insert(self.live_permanent(id).controller);
                        }
                        FaceDownViewer::Source { source, viewers }
                    }
                    _ => FaceDownViewer::Player(frame.actor),
                };
                for object in self.select(what, frame) {
                    self.let_look_at_face_down(
                        object,
                        viewer.clone(),
                        condition.as_deref().cloned(),
                        *until,
                    );
                }
                None
            }
            Effect::Remember { what } => {
                let bindings = self.capture_bindings(what, frame);
                let mut seen = (bindings.len() > 16).then(|| {
                    frame
                        .scope()
                        .remembered
                        .iter()
                        .map(|binding| binding.object)
                        .collect::<BTreeSet<_>>()
                });
                for binding in bindings {
                    let new = match &mut seen {
                        Some(seen) => seen.insert(binding.object),
                        None => !frame
                            .scope()
                            .remembered
                            .iter()
                            .any(|existing| existing.object == binding.object),
                    };
                    if new {
                        frame.scope_mut().remembered.push(binding);
                    }
                }
                None
            }
            Effect::RecordSourceChoice { what } => {
                let objects: Vec<_> = self
                    .selected_permanents(what, frame)
                    .into_iter()
                    .map(|id| self.live_permanent(id).object)
                    .collect();
                if let Some(id) = self.source_permanent_id(frame) {
                    self.record_chosen_objects(id, objects);
                }
                None
            }
            Effect::ShuffleGraveyardIntoLibrary => {
                let player = frame.actor;
                let graveyard = self
                    .state
                    .zones
                    .zone_objects(ZoneType::Graveyard, player)
                    .to_vec();
                // The whole graveyard moves as one batch, so "one or more
                // cards are put into a library" triggers once (CR 603.2c).
                let events = graveyard.into_iter().map(|object| {
                    self.zone_move_proposal(object, ZoneType::Library, ZoneEntry::default())
                });
                frame.batch = Some(self.event_batch(
                    EventBinding::Shuffle {
                        players: vec![player],
                    },
                    events,
                ));
                None
            }
            Effect::DealDamage {
                amount,
                what,
                by,
                excess_to_controller,
                cant_be_prevented,
            } => {
                // A skipped or fully prevented instruction damages nothing
                // "this way"; the batch binding fills in what it committed.
                frame.results_mut().damaged.clear();
                frame.results_mut().damaged_players = [false; 2];
                frame.results_mut().excess_damage = 0;
                frame.results_mut().damage_dealt = 0;
                let damage = |source, affected, amount| ProposedEvent::Damage {
                    source,
                    target: match affected {
                        Affected::NextSpell(_) | Affected::NextSpellOfType(_, _) => {
                            unreachable!("damage selects only present recipients")
                        }
                        Affected::Player(player) => ProposedDamageTarget::Player(player),
                        Affected::Object(object) => ProposedDamageTarget::Object(object),
                    },
                    amount,
                    combat: false,
                    cant_be_prevented: *cant_be_prevented,
                };
                let binding = EventBinding::Damage { result: None };
                let eval_amount = |slot, affected_object, affected_player| {
                    let env = GameValueEnv {
                        slot,
                        affected_object,
                        affected_player,
                        ..GameValueEnv::resolving(self, frame)
                    };
                    evaluate_value(&env, amount)
                };
                let mut events = Vec::new();
                let mut recipients = None;
                let mut emit = |source, affected_object| {
                    if matches!(what, ObjectSelector::Affected) {
                        // Each source deals the damage to itself (CR 120.3).
                        if let Some(object) = affected_object {
                            events.push(damage(
                                source,
                                Affected::Object(object),
                                eval_amount(None, affected_object, None),
                            ));
                        }
                    } else if let Some(slots) = frame.slots(what) {
                        for slot in slots {
                            let Some(affected) = self.affected_target(slot.target) else {
                                continue;
                            };
                            events.push(damage(
                                source,
                                affected,
                                eval_amount(Some(slot), affected_object, None),
                            ));
                        }
                    } else {
                        let recipients =
                            recipients.get_or_insert_with(|| self.resolve_affected(what, frame));
                        // CR 608.2c: only a player-relative amount varies per recipient.
                        if recipients.len() > 1 && !ValueNeeds::AFFECTED.fits(amount.needs()) {
                            let shared = eval_amount(None, affected_object, None);
                            for &target in recipients.iter() {
                                events.push(damage(source, target, shared));
                            }
                        } else {
                            for &target in recipients.iter() {
                                let player = match target {
                                    Affected::Player(player) => Some(player),
                                    _ => None,
                                };
                                events.push(damage(
                                    source,
                                    target,
                                    eval_amount(None, affected_object, player),
                                ));
                            }
                        }
                    }
                };
                match by {
                    None => emit(frame.source_ref(), None),
                    Some(selector) => {
                        for source in self.select_damage_sources(selector, frame) {
                            emit(Some(source), Some(source));
                        }
                    }
                }
                if *excess_to_controller {
                    events = events
                        .into_iter()
                        .flat_map(|event| self.split_excess_to_controller(event))
                        .collect();
                }
                if !events.is_empty() {
                    frame.batch = Some(self.event_batch(binding, events));
                }
                None
            }
            Effect::AddMana {
                mana,
                amount,
                until_end_of_combat,
            } => {
                let count = self.effect_value(amount, frame).max(0);
                let origin = frame.source().map(|source| self.mana_origin(source));
                let combat_mana;
                let added = if *until_end_of_combat {
                    combat_mana = mana
                        .clone()
                        .with_expiry(crate::state::mana::ManaExpiry::EndOfCombat);
                    &combat_mana
                } else {
                    mana
                };
                let pool = self.state.mana_pool_mut(frame.actor);
                for _ in 0..count {
                    pool.add(added, origin);
                }
                if *until_end_of_combat {
                    self.record_bending(frame.actor, crate::flow::turn::Bending::Fire);
                }
                None
            }
            Effect::LoseLife { player, amount } => {
                let amount = self.effect_value(amount, frame).max(0);
                let events = self
                    .selected_players(player, frame)
                    .map(|player| ProposedEvent::life_change(player, -amount));
                frame.batch = Some(self.event_batch(EventBinding::LifeLost, events));
                None
            }
            Effect::Fight { first, second } => {
                // Both exact creatures must still be present (CR 701.14b).
                frame.results_mut().excess_damage = 0;
                frame.results_mut().damage_dealt = 0;
                frame.results_mut().damaged.clear();
                frame.results_mut().damaged_players = [false; 2];
                let fighter = |what| {
                    let [object] = *self.select(what, frame).as_slice() else {
                        return None;
                    };
                    let id = self.lookup_current_permanent(object).ok()?;
                    (!self.is_phased_out(id) && self.permanent_is_battlefield_creature(id))
                        .then_some((object, id))
                };
                let (first_ref, first) = fighter(first)?;
                let (second_ref, second) = fighter(second)?;
                // Each deals damage equal to its power at once (CR 701.14a).
                let first_power = self.characteristics(first).power;
                let second_power = self.characteristics(second).power;
                frame.batch = Some(self.event_batch(
                    EventBinding::Damage { result: Some(0) },
                    [
                        ProposedEvent::Damage {
                            source: Some(first_ref),
                            target: ProposedDamageTarget::Object(second_ref),
                            amount: first_power,
                            combat: false,
                            cant_be_prevented: false,
                        },
                        ProposedEvent::Damage {
                            source: Some(second_ref),
                            target: ProposedDamageTarget::Object(first_ref),
                            amount: second_power,
                            combat: false,
                            cant_be_prevented: false,
                        },
                    ],
                ));
                None
            }
            Effect::ShuffleIntoLibrary {
                player,
                what,
                into_owners_libraries,
            } => {
                let players: Vec<PlayerId> = self.selected_players(player, frame).collect();
                if players.is_empty() {
                    return None;
                }
                // CR 608.2f: with several players, each reads `what` as
                // themselves ("their hand"), then all moves are one batch.
                let controller = frame.actor;
                let mut objects = Vec::new();
                for &each in &players {
                    if players.len() > 1
                        || matches!(
                            player,
                            PlayerSelector::Accepting
                                | PlayerSelector::EachPlayer
                                | PlayerSelector::EachOpponent
                        )
                    {
                        frame.actor = each;
                    }
                    objects.extend(self.select(what, frame));
                }
                frame.actor = controller;
                let players = if *into_owners_libraries {
                    let active = self.active_player();
                    let mut owners: Vec<PlayerId> = objects
                        .iter()
                        .filter_map(|&object| self.object_owner(object))
                        .collect();
                    owners.sort_by_key(|&owner| owner != active);
                    owners.dedup();
                    owners
                } else {
                    players
                };
                let events = objects.into_iter().map(|object| {
                    self.zone_move_proposal(object, ZoneType::Library, ZoneEntry::default())
                });
                frame.batch = Some(self.event_batch(EventBinding::Shuffle { players }, events));
                None
            }
            Effect::NoteManaTypeSpent => {
                // CR 607.2a: a source that left is a new object (CR 400.7).
                let id = frame
                    .source()
                    .and_then(|source| self.state.permanent_of(source))?;
                let mut noted = crate::state::mana::ManaTypeSet::EMPTY;
                for unit in frame.env.spent.mana() {
                    noted.insert(crate::state::mana::ManaTypeSet::bit(usize::from(
                        unit.color,
                    )));
                }
                if self.state.permanents[id]
                    .as_ref()
                    .is_some_and(|permanent| permanent.noted_mana_types != noted)
                {
                    self.state
                        .edit_permanent(id, |permanent| permanent.noted_mana_types = noted);
                }
                None
            }
            Effect::ShuffleLibrary => {
                self.shuffle_library(frame.actor);
                None
            }
            Effect::ShuffleAndPlace { what, end } => {
                let owner = frame.actor;
                let placed: Vec<ObjectId> = self
                    .select(what, frame)
                    .into_iter()
                    .filter(|&object| self.state.zones.contains(object, ZoneType::Library, owner))
                    .collect();
                self.shuffle_library_excluding(owner, &placed);
                self.reorder_library_cards(placed, &[], *end, frame)
            }
            Effect::Counter { what, exile_if, to } => {
                let by = frame.source();
                let mut spells = Vec::new();
                frame.results_mut().countered = 0;
                frame.results_mut().countered_ability_sources.clear();
                for target in self.select_stack_targets(what, frame) {
                    match target {
                        Target::StackAbility(ability) => {
                            if let Some(index) = self.stack_index_of(target) {
                                let controller = self.state.stack_objects[index].controller();
                                frame
                                    .results_mut()
                                    .countered_abilities
                                    .push((ability, controller));
                            }
                            if let Some(countered) = self.counter_ability(ability, by) {
                                if let Some(source) = countered.source_object() {
                                    if !frame.results().countered_ability_sources.contains(&source)
                                    {
                                        frame.results_mut().countered_ability_sources.push(source);
                                    }
                                }
                                frame.results_mut().countered += 1;
                            }
                        }
                        Target::StackSpell(object) => spells.push(object),
                        _ => {}
                    }
                }
                if !spells.is_empty() {
                    frame.batch = Some(self.counter_spells(spells, by, |object| {
                        if exile_if.as_ref().is_some_and(|predicate| {
                            self.object_matches_predicate(object, predicate, Asker::Frame(frame))
                        }) {
                            CounterFate::Exile
                        } else {
                            to.map_or(CounterFate::Graveyard, CounterFate::from)
                        }
                    }));
                }
                None
            }
            Effect::BecomeCopy {
                what,
                of,
                exceptions,
                retain_ability,
                duration,
            } => {
                let mut affected = self.select(what, frame);
                affected.retain(|&object| self.lookup_current_permanent(object).is_ok());
                if affected.is_empty() {
                    return None;
                }
                let copied = self.select_one_or_lki(of, frame)?;
                let values = self.copiable_values_or_lki(copied)?;
                let mut exceptions = self.resolve_copy_exceptions(exceptions, frame);
                // CR 607.5: a retained activated ability stays linked to what
                // it exiled, which the copied printed abilities do not share.
                let mut retained_link = None;
                if *retain_ability {
                    exceptions.push(frame.env.copiable_ability.as_deref()?.clone());
                    retained_link = self.linked_ability_source(frame).map(|source| source.set);
                }
                let content = default_content_pack();
                let copies = std::iter::repeat_n(values, affected.len());
                for (object, values) in affected.into_iter().zip(copies) {
                    let faces = content.transforming_faces(&self.state[object]);
                    if let Some(duration) = duration {
                        let mut copy = self.state[object].clone();
                        copy.become_copy_of_values(values, faces, &exceptions);
                        copy.link_retained_activation(retained_link);
                        self.apply_continuous_in_frame(
                            frame,
                            vec![Affected::Object(object)],
                            Modification::Copy(Arc::new(content.copiable_values(&copy))),
                            *duration,
                        );
                    } else {
                        self.supersede_copy_effects(object);
                        self.state.clear_printed_ability_uses(object);
                        self.state[object].become_copy_of_values(values, faces, &exceptions);
                        self.state[object].link_retained_activation(retained_link);
                    }
                }
                self.refresh_control();
                None
            }
            Effect::CreateTokenCopy {
                of,
                count,
                exceptions,
                tapped,
                tapped_and_attacking,
            } => {
                let count = self.effect_value(count, frame);
                let exceptions = self.resolve_copy_exceptions(exceptions, frame);
                let copied: Vec<ObjectId> = match of {
                    ObjectSelector::This => vec![frame.source()?],
                    // The target as it was chosen, even once the resolution
                    // has moved it ("exile ..., create a copy of it").
                    ObjectSelector::Target(_) => vec![match frame.primary_target()? {
                        // Legality was checked at resolution start. An earlier
                        // clause can have moved it, so read its exact last form.
                        Target::Permanent(id) => self
                            .permanent_object(id)
                            .or_else(|| self.departed_permanent_lki(id).map(|lki| lki.object))?,
                        // Copied once this resolution has exiled it: the
                        // exiled object the targeted card became (CR 400.7j).
                        Target::GraveyardCard(object) => {
                            self.state.zones.successor(object).filter(|exiled| {
                                self.state.zones.zone_of(*exiled) == Some(ZoneType::Exile)
                            })?
                        }
                        _ => return None,
                    }],
                    // The triggering or enchanted permanent, or what it
                    // last was if it has left (CR 608.2h, 707.2).
                    ObjectSelector::Triggering | ObjectSelector::Attached => {
                        vec![self.select_one_or_lki(of, frame)?]
                    }
                    // Each remembered object as it last was (CR 608.2h).
                    ObjectSelector::Remembered => frame
                        .scope()
                        .remembered
                        .iter()
                        .map(|binding| binding.object)
                        .filter(|object| {
                            self.state.live(*object).is_some() || self.object_lki(*object).is_some()
                        })
                        .collect(),
                    selector => self.select(selector, frame),
                };
                if copied.is_empty() {
                    return None;
                }
                // Every copiable value is read before any token exists, so
                // the copies are created simultaneously (CR 707.2).
                let exceptions = std::iter::repeat_n(exceptions, copied.len());
                let events = copied
                    .into_iter()
                    .zip(exceptions)
                    .map(|(object, exceptions)| ProposedEvent::CreateTokens {
                        definition: Box::new(TokenSource::Copy {
                            values: self.copiable_values_or_lki(object).expect("copy source"),
                            exceptions,
                        }),
                        controller: frame.actor,
                        count,
                        added: None,
                        entry: ZoneEntry {
                            tapped: *tapped || *tapped_and_attacking,
                            ..Default::default()
                        },
                    });
                frame.batch = Some(self.event_batch(
                    EventBinding::Created {
                        attacking: *tapped_and_attacking,
                    },
                    events,
                ));
                None
            }
            Effect::OptionalPayment {
                cost,
                repeat,
                max_times,
                if_paid,
                if_declined,
            } => {
                // CR 608.2d, 608.2g: announce the count before selecting mana sources.
                if let (true, PaymentCost::Mana(unit)) = (*repeat, cost.as_ref()) {
                    if unit.mana_value > 0 {
                        return Some(Ok(Decision::ChoosePaymentX {
                            player: frame.actor,
                            min: 1,
                            max: *max_times,
                            kind: PaymentXKind::Repeat(unit.clone()),
                            if_paid: if_paid.clone(),
                            if_declined: if_declined.clone(),
                        }));
                    }
                }
                // CR 701.59a, 107.3d: announce X before exiling any card.
                if let PaymentCost::CollectEvidenceX = cost.as_ref() {
                    let graveyard = self
                        .graveyard_mana_value(frame.actor)
                        .min(u32::from(u8::MAX));
                    return Some(Ok(Decision::ChoosePaymentX {
                        player: frame.actor,
                        min: 0,
                        max: Some(graveyard as u8),
                        kind: PaymentXKind::CollectEvidence,
                        if_paid: if_paid.clone(),
                        if_declined: if_declined.clone(),
                    }));
                }
                let owed = CostComponent::resolving(&self.bind_resolution_cost(cost, frame));
                if !*repeat {
                    return Some(Ok(PaymentProgress::new(
                        frame.actor,
                        owed,
                        if_paid.clone(),
                        if_declined.clone(),
                    )
                    .decision()));
                }
                // CR 118.12: each pass is one payment; paying re-asks, and
                // stopping runs the original branches once.
                let mut payment = PaymentProgress::new(
                    frame.actor,
                    owed,
                    vec![effect.clone()],
                    vec![Effect::If {
                        condition: Box::new(crate::state::ability::Condition::compare(
                            EffectValue::TimesPaid,
                            crate::state::ability::CompareOp::Gt,
                            EffectValue::Fixed(0),
                        )),
                        then: if_paid.clone(),
                        otherwise: if_declined.clone(),
                    }],
                );
                payment.times_paid = 1;
                Some(payment.decision())
            }
            Effect::WhenYouDo {
                per_created_token,
                intervening_if,
                x,
                program,
            } => {
                let source = frame.env.source_identity?;
                if let Some(condition) = intervening_if {
                    if !self.check_intervening_if(
                        condition,
                        frame.actor,
                        source.reference()?,
                        frame.env.context,
                        None,
                        &frame.scope().remembered,
                    ) {
                        return None;
                    }
                }
                let count = match per_created_token {
                    Some(key) => {
                        let definition = default_content_pack().token_id(key)?;
                        frame
                            .scope()
                            .created
                            .iter()
                            .filter(|&&object| {
                                self.state.live(object).is_some()
                                    && self.state[object].kind() == ObjectKind::Token
                                    && self.state[object].definition_id.catalog_id()
                                        == Some(definition)
                            })
                            .count()
                    }
                    None => 1,
                };
                if count == 0 {
                    return None;
                }

                let x = x
                    .as_ref()
                    .map_or(frame.env.x, |x| self.effect_value(x, frame));
                let departed = self.frame_departed(frame.current()).cloned();
                // CR 400.7e, 603.12: the trigger can follow a departure
                // caused by the instruction it reacts to.
                let follows_departure = source.reference().is_some_and(|source| {
                    frame
                        .results()
                        .moved_from
                        .iter()
                        .any(|departure| departure.object == source)
                });
                let mut inline = InlineTrigger::new(TriggerCarrier::Reflexive, program.clone());
                inline.body.intervening_if = intervening_if.as_deref().cloned();
                for inline in std::iter::repeat_n(inline, count) {
                    let trigger =
                        self.enqueue_inline_trigger(source, frame.actor, inline, frame.env.context);
                    trigger.follows_departure = follows_departure;
                    trigger.remembered = frame.scope().remembered.to_vec();
                    trigger.departed = departed.clone();
                    trigger.announced_costs = frame.env.announced_costs.clone();
                    trigger.x = x;
                    trigger.spent = frame.env.spent.clone();
                    trigger.player = frame.env.triggering_player;
                    trigger.acquired = frame.env.acquired;
                }
                None
            }
            Effect::MayOnceEachTurn { effects } => {
                let key = frame.env.ability_key?;
                if self.once_each_turn_spent(key) {
                    return None;
                }
                // An option that is itself a free cast is spent by casting.
                if let [Effect::MayCast(window)] = effects.as_slice() {
                    let mut decision = self.open_cast_window(window, frame)?;
                    if let Decision::CastDuringResolution { spends, .. } = &mut decision {
                        *spends = Some(key);
                    }
                    return Some(Ok(decision));
                }
                let mut payment = PaymentProgress::new(
                    frame.actor,
                    vec![CostComponent::mana(ManaCost::default())],
                    effects.clone(),
                    Vec::new(),
                );
                payment.spends = Some(key);
                Some(payment.decision())
            }
            Effect::If {
                condition,
                then,
                otherwise,
            } => {
                let branch = if self.check_condition(condition, frame.actor, Some(frame)) {
                    then
                } else {
                    otherwise
                };
                frame.prepend_effects(branch.iter().cloned());
                None
            }
            Effect::RepeatWhile {
                effects,
                condition,
                optional,
            } => {
                // Each pass is its own scope, so its "if you do" reads that
                // pass alone. The body can suspend: check the condition only
                // when its instructions and their choices have finished.
                let pass = effects
                    .iter()
                    .cloned()
                    .chain([Effect::If {
                        condition: condition.clone(),
                        then: vec![if *optional {
                            Effect::OptionalPayment {
                                cost: Box::new(crate::state::ability::PaymentCost::Mana(
                                    Default::default(),
                                )),
                                repeat: false,
                                max_times: None,
                                if_paid: vec![effect.clone()],
                                if_declined: Vec::new(),
                            }
                        } else {
                            effect.clone()
                        }],
                        otherwise: Vec::new(),
                    }])
                    .collect();
                frame.repeat_pass(pass);
                None
            }
            Effect::DrawCards { who, count } => {
                // Each card is its own draw (CR 121.2), in player order;
                // drawing from an empty library sets `drew_when_empty`, and
                // the player loses via state-based actions (CR 704.5c).
                let count = self.effect_value(count, frame).max(0) as usize;
                let instruction: Vec<_> = self
                    .selected_players(who, frame)
                    .map(|player| (player, count))
                    .collect();
                frame.results_mut().cards_drawn = 0;
                // Only the drawing players' earlier cards are superseded; other
                // players' shuffled cards stay bound for their own draws.
                let drawers: Vec<_> = instruction.iter().map(|(player, _)| *player).collect();
                let mut moved = std::mem::take(&mut frame.results_mut().moved);
                moved.retain(|&id| {
                    self.object_owner(id)
                        .is_some_and(|owner| !drawers.contains(&owner))
                });
                frame.results_mut().moved = moved;
                frame.batch = Some(self.draw_instruction(frame, instruction, false));
                None
            }
            Effect::Connive { what, count } => {
                // CR 701.50e skips the event itself, including replacement choices.
                let count = self.effect_value(count, frame);
                if count <= 0 {
                    return None;
                }

                let connivers = self.select_distinct_or_lki(what, frame);
                self.next_conniver(frame, connivers, count)
            }
            Effect::Explore { what } => {
                // CR 701.44c–d: use last known control for departed explorers
                // and resolve in APNAP order.
                let active = self.active_player();
                let mut explorers: Vec<_> = self
                    .select_distinct_or_lki(what, frame)
                    .into_iter()
                    .map(|id| {
                        (
                            self.permanent_controller_or_lki(id).unwrap_or(frame.actor),
                            id,
                        )
                    })
                    .collect();
                explorers.sort_by_key(|&(player, _)| player != active);
                // Each explorer resolves in its own scope, which names only
                // that explorer, so the counter lands by identity and the
                // enclosing scope's remembered objects survive. Scopes nest
                // from the last explorer outward, so the first runs first.
                for &(player, explorer) in explorers.iter().rev() {
                    let mut child = frame.child_scope(Vec::new());
                    child.remember_exact(explorer);
                    child.actor = player;
                    child.batch = Some(self.event_with_inherited_replacements(
                        &child,
                        EventBinding::Explore,
                        Some(ProposedEvent::Explore {
                            explorer,
                            controller: player,
                        }),
                    ));
                    frame.push(child, ReturnAction::Return);
                }
                None
            }
            Effect::CreateEmblem { key } => {
                let emblem = self.create_emblem(key, frame.actor);
                if let Some(choice @ ValueChoice::CreatureType(_)) =
                    frame.scope().chosen_value.as_deref()
                {
                    self.state[emblem].set_chosen_value(choice.clone());
                }
                None
            }
            Effect::Investigate { token } => {
                // CR 701.16a: complete the action once, whatever replaces the creation.
                frame.complete_with_event(GameEvent::Investigated {
                    player: frame.actor,
                });
                frame.batch = Some(self.event_batch(
                    EventBinding::Created { attacking: false },
                    [ProposedEvent::CreateTokens {
                        definition: Box::new(TokenSource::Registered {
                            key: token.clone(),
                            base_pt: None,
                        }),
                        controller: frame.actor,
                        count: 1,
                        added: None,
                        entry: ZoneEntry::default(),
                    }],
                ));
                None
            }
            Effect::CreateToken {
                token,
                count,
                tapped_and_attacking,
                tapped,
                base_pt,
                attach_to,
                attacking,
                blocking,
            } => {
                let count = self.effect_value(count, frame).max(0);
                // Nothing to attach to once the named object or player is
                // gone, so the token isn't created (CR 303.4g).
                // Batch one creation event per host so replacements can
                // order them together (CR 616.1). This covers both
                // multiple selected Rats and cards returned from meld.
                let hosts: smallvec::SmallVec<[Option<AttachmentTarget>; 2]> = match attach_to {
                    None => smallvec::smallvec![None],
                    Some(host) => {
                        let hosts = self.attach_hosts(host, frame);
                        if hosts.is_empty() {
                            frame.scope_mut().created.clear();
                            return None;
                        }
                        hosts.into_iter().map(Some).collect()
                    }
                };
                let base_pt = base_pt.as_deref().map(|(power, toughness)| {
                    // CR 107.1b: a negative size is zero.
                    (
                        self.effect_value(power, frame).max(0),
                        self.effect_value(toughness, frame).max(0),
                    )
                });
                // CR 509.3g: the named creature must still be attacking;
                // otherwise the token is created not blocking.
                let blocked_attacker = blocking
                    .as_ref()
                    .and_then(|attacker| self.select_one_or_lki(attacker, frame))
                    .filter(|&attacker| {
                        self.lookup_current_permanent(attacker)
                            .is_ok_and(|id| self.live_permanent(id).attacking)
                    });
                frame.batch = Some(
                    self.event_batch(
                        EventBinding::Created {
                            attacking: *tapped_and_attacking || *attacking,
                        },
                        hosts
                            .into_iter()
                            .map(|attached_to| ProposedEvent::CreateTokens {
                                definition: Box::new(TokenSource::Registered {
                                    key: token.clone(),
                                    base_pt,
                                }),
                                controller: frame.actor,
                                count,
                                added: None,
                                entry: ZoneEntry {
                                    tapped: *tapped || *tapped_and_attacking,
                                    enters_attacking: *attacking,
                                    blocked_attacker,
                                    attached_to,
                                    ..Default::default()
                                },
                            }),
                    ),
                );
                None
            }
            Effect::Endure { what, count, token } => {
                // CR 608.2h: N is read once. CR 701.63b: enduring 0 is nothing.
                let amount = self.effect_value(count, frame);
                if amount <= 0 {
                    return None;
                }
                // "This creature" is named by its source even once it has left.
                let object = match what {
                    ObjectSelector::This => frame.source_ref(),
                    _ => self.select_one_or_lki(what, frame),
                }?;
                let permanent = self.lookup_current_permanent(object).ok();
                let controller = match permanent {
                    Some(id) => self.live_permanent(id).controller,
                    None => self.object_lki(object)?.controller,
                };
                let size = EffectValue::Fixed(amount);
                let spirit = vec![Effect::CreateToken {
                    token: token.clone(),
                    count: EffectValue::Fixed(1),
                    tapped_and_attacking: false,
                    tapped: false,
                    base_pt: Some(Box::new((size.clone(), size.clone()))),
                    attach_to: None,
                    attacking: false,
                    blocking: None,
                }];
                // "You" is the enduring permanent's controller (CR 701.63a).
                frame.for_player(controller, &[]);
                self.resolve_counters_or_tokens(frame, object, amount, spirit)
            }
            Effect::Fabricate { count, token } => {
                let amount = self.effect_value(count, frame);
                let object = frame.source_ref()?;
                if amount <= 0 {
                    return None;
                }
                let servos = vec![Effect::CreateToken {
                    token: token.clone(),
                    count: EffectValue::Fixed(amount),
                    tapped_and_attacking: false,
                    tapped: false,
                    base_pt: None,
                    attach_to: None,
                    attacking: false,
                    blocking: None,
                }];
                // CR 113.8: the triggered ability's controller makes the choice.
                self.resolve_counters_or_tokens(frame, object, amount, servos)
            }
            Effect::Incubate { count, token } => {
                // CR 701.53a: one Incubator token entering with N +1/+1
                // counters, so a token doubler doubles the tokens and the
                // counters on each (CR 614.1c).
                let amount = self.effect_value(count, frame).max(0);
                let mut counters = Counters::default();
                counters.change(CounterKind::PlusOnePlusOne, amount);
                frame.batch = Some(self.event_batch(
                    EventBinding::Created { attacking: false },
                    [ProposedEvent::CreateTokens {
                        definition: Box::new(TokenSource::Registered {
                            key: token.clone(),
                            base_pt: None,
                        }),
                        controller: frame.actor,
                        count: 1,
                        added: None,
                        entry: ZoneEntry {
                            counters,
                            ..Default::default()
                        },
                    }],
                ));
                None
            }
            Effect::Amass {
                subtype,
                token,
                count,
            } => {
                let Some(army) = frame.results_mut().chosen.take() else {
                    // N is fixed as the instruction begins (CR 608.2h); the
                    // choice and any Army creation resume with it.
                    let locked = Effect::Amass {
                        subtype: subtype.clone(),
                        token: token.clone(),
                        count: EffectValue::Fixed(self.effect_value(count, frame).max(0)),
                    };
                    frame.results_mut().amassed = None;
                    if self.controls_army(frame) {
                        return Some(Ok(Decision::ChooseObject {
                            player: frame.actor,
                            clause: ObjectClause::permanent_you_control(
                                CardPredicate::army_creature(),
                            ),
                            excluded: Vec::new(),
                            optional: false,
                            effect: Box::new(locked),
                        }));
                    }
                    // CR 701.47a: without an Army, create one first, then
                    // choose among the Armies that exist.
                    frame.program.edit().push_front(locked);
                    frame.batch = Some(self.event_batch(
                        EventBinding::Amass,
                        [ProposedEvent::CreateTokens {
                            definition: Box::new(TokenSource::Registered {
                                key: token.clone(),
                                base_pt: None,
                            }),
                            controller: frame.actor,
                            count: 1,
                            added: None,
                            entry: ZoneEntry::default(),
                        }],
                    ));
                    return None;
                };
                frame.results_mut().amassed = Some(army);
                // CR 701.47a: the counters, then the subtype.
                if self
                    .state
                    .permanent_of(army)
                    .is_some_and(|id| !self.characteristics(id).has_subtype(subtype))
                {
                    frame.program.edit().push_front(Effect::ApplyContinuous {
                        affected: ObjectSelector::Amassed,
                        modification: Modification::AddSubtypes(vec![subtype.as_str().into()]),
                        duration: EffectDuration::Indefinite,
                    });
                }
                let amount = self.effect_value(count, frame);
                if amount > 0 {
                    frame.batch = Some(self.event_batch(
                        EventBinding::None,
                        [ProposedEvent::CounterChange {
                            provenance: crate::flow::proposed_event::CounterProvenance::new(
                                crate::flow::proposed_event::EventCause::Effect,
                            ),
                            target: army,
                            kind: CounterKind::PlusOnePlusOne,
                            delta: amount,
                            by: Some(frame.actor),
                        }],
                    ));
                }
                None
            }
            Effect::Attach {
                to_player: Some(player),
                ..
            } => {
                let who = self.selected_player(player, frame)?;
                self.attach_source_to_player(frame, who);
                None
            }
            Effect::Attach {
                attachment, what, ..
            } => {
                if !attachment.is_this() {
                    // "Become attached ... this way" (CR 701.3b) names only
                    // the attachments that moved, bound as `Moved`.
                    let selected = self.selected_permanents(attachment, frame);
                    let host = self.selected_permanents(what, frame).first().copied();
                    frame.results_mut().moved.clear();
                    frame.results_mut().moved_from = Default::default();
                    let host = host?;
                    for attachment in selected {
                        if self.attach_permanent_to(attachment, host) {
                            frame
                                .results_mut()
                                .moved
                                .extend(self.permanent_object(attachment));
                        }
                    }
                    return None;
                }
                if let (ObjectSelector::Target(_), Some(Target::GraveyardCard(card))) =
                    (what, self.present_primary_target(frame))
                {
                    if let Some(RootCompletion::Spell { attach_to, .. }) = frame.active_root_mut() {
                        *attach_to = Some(AttachmentTarget::Card(card));
                    }
                    return None;
                }
                // Enchant player (CR 303.4, 702.5d): the chosen target is a player.
                if let (ObjectSelector::Target(_), Some(Target::Player(player))) =
                    (what, self.present_primary_target(frame))
                {
                    if let Some(RootCompletion::Spell { attach_to, .. }) = frame.active_root_mut() {
                        *attach_to = Some(AttachmentTarget::of_player(player));
                    } else {
                        self.attach_source_to_player(frame, player);
                    }
                    return None;
                }
                let hosts = self.selected_permanents(what, frame);
                frame.results_mut().moved.clear();
                frame.results_mut().moved_from = Default::default();
                // CR 701.3a: one attachment attaches to one host. Several
                // hosts (living weapon under a token doubler) are
                // interchangeable bodies, so the first stands for the choice.
                if let Some(permanent_id) = hosts.into_iter().next() {
                    if let Some(RootCompletion::Spell { attach_to, .. }) = frame.active_root_mut() {
                        *attach_to = self
                            .permanent_object(permanent_id)
                            .map(AttachmentTarget::Permanent);
                    } else if let Some(source) = self.source_permanent_id(frame) {
                        if self.attach_permanent_to(source, permanent_id) {
                            frame
                                .results_mut()
                                .moved
                                .extend(self.permanent_object(source));
                        }
                    }
                }
                None
            }
            Effect::GiveGift { to, gift } => {
                // CR 702.174d: the giver gave a gift once the recipient's
                // delivery has been carried out, even when it is replaced.
                frame.complete_with_event(GameEvent::GaveGift {
                    player: frame.actor,
                });
                frame.prepend_effects(std::iter::once(Effect::ForPlayer {
                    player: to.clone(),
                    effects: vec![gift.delivery_effect()],
                }));
                None
            }
            Effect::ForPlayer { player, effects } => {
                for actor in self.selected_players(player, frame).rev() {
                    frame.for_player(actor, effects);
                }
                None
            }
            Effect::ForEachColor { effects } => {
                frame.for_each_color(effects);
                None
            }
            Effect::MayExileTriggeringWithSource => {
                // CR 400.7e: the card the dying creature became, while it is
                // still that graveyard object; `Move` exiles it as the frame's
                // target and retains the link.
                if !self
                    .select(&ObjectSelector::Triggering, frame)
                    .into_iter()
                    .any(|object| {
                        self.state.card_of(object).is_some()
                            && self.state.zones.zone_of(object) == Some(ZoneType::Graveyard)
                    })
                {
                    return None;
                }
                Some(Decision::ChooseOption {
                    player: frame.actor,
                    options: vec![
                        vec![Effect::exile_linked(
                            ObjectSelector::Triggering,
                            LinkedExile::WithSource,
                        )],
                        vec![],
                    ],
                })
            }
            Effect::ChooseExiledWithSource { predicate } => {
                let source = self.linked_ability_source(frame)?;
                let options: Vec<Vec<Effect>> = self
                    .state
                    .exiled_with(source)
                    .filter(|object| {
                        self.object_matches_predicate(*object, predicate, Asker::Frame(frame))
                    })
                    .map(|object_id| {
                        vec![Effect::HaveAbilitiesOf {
                            definition: self.state[object_id].definition_id,
                        }]
                    })
                    .collect();
                (!options.is_empty()).then_some(Decision::ChooseOption {
                    player: frame.actor,
                    options,
                })
            }
            Effect::HaveAbilitiesOf { definition } => {
                let id = self.source_permanent_id(frame)?;
                let affected = self.affected_permanent(id)?;
                let timestamp = self.state.id_gen_mut().next_timestamp();
                self.state
                    .effects
                    .push(crate::state::effect::ContinuousEffect {
                        timestamp,
                        source: Some(*definition),
                        controller: frame.actor,
                        affected,
                        modification: Modification::HasAbilitiesOfSource,
                        duration: EffectDuration::Indefinite,
                        source_object: None,
                    });
                None
            }
            Effect::NameAndExileFromTargetPlayer {
                player,
                count,
                filter,
                draw_for_hand_exiled,
            } => {
                self.selected_player(player, frame)?;
                let names = default_content_pack().name_candidates();
                Some(Decision::NameCard {
                    scope: names.scope(*filter),
                    names,
                    player: frame.actor,
                    after: super::decision::AfterNaming::Exile {
                        player: player.clone(),
                        count: *count,
                        draw_for_hand_exiled: *draw_for_hand_exiled,
                    },
                })
            }
            Effect::ExileNamed {
                name,
                player,
                count,
                draw_for_hand_exiled,
            } => {
                let player = self.selected_player(player, frame)?;
                self.search_and_exile_named(
                    frame.actor,
                    player,
                    Some(name.clone()),
                    *count,
                    count.is_none(),
                    *draw_for_hand_exiled,
                )
            }
            Effect::SearchAndExileNamed {
                player,
                named,
                any_number,
                draw_for_hand_exiled,
            } => {
                let owner = self.selected_player(player, frame)?;
                let name = self
                    .select(named, frame)
                    .first()
                    .map(|&object| {
                        self.state
                            .permanent_of(object)
                            .map_or_else(|| self.state[object].name, |id| self.layer_view(id).name)
                    })
                    .or_else(|| match (named, frame.primary_target()) {
                        (ObjectSelector::Target(_), Some(Target::Permanent(id))) => self
                            .departed_permanent_lki(id)
                            .map(|lki| lki.battlefield.name),
                        _ => None,
                    });
                self.search_and_exile_named(
                    frame.actor,
                    owner,
                    name.map(|n| n.to_string()),
                    None,
                    *any_number,
                    *draw_for_hand_exiled,
                )
            }
            Effect::OptionalManaPaymentX { min, max, if_paid } => Some(Decision::ChoosePaymentX {
                player: frame.actor,
                min: *min,
                max: *max,
                kind: PaymentXKind::Mana,
                if_declined: Vec::new(),
                if_paid: if_paid.clone(),
            }),
            Effect::EachPlayerMay { effects } => Some(Decision::EachPlayerMay {
                player: self.active_player(),
                accepting: Vec::new(),
                effects: effects.clone(),
            }),
            Effect::PayLifeBid { token } => {
                let question = super::proposed_event::EntryQuestion {
                    object: None,
                    kind: crate::state::card::ValueChoiceKind::LifeToPay,
                };
                let mut decision = question.decision(self, frame.actor);
                if let Decision::ChooseEntryValue { bid, .. } = &mut decision {
                    *bid = Some(super::decision::LifeBid {
                        token: token.clone(),
                        passes: 0,
                        totals: [0; 2],
                    });
                }
                Some(decision)
            }
            Effect::ChooseValue {
                secret,
                kind,
                random,
                effects,
            } => {
                let decision = super::proposed_event::EntryQuestion {
                    object: None,
                    kind: kind.clone(),
                }
                .decision(self, frame.actor);
                let secret_kind = secret.then(|| Box::new(kind.clone()));
                if !random {
                    frame.choose_value_scope(effects.clone(), secret_kind);
                    return Some(Ok(decision));
                }
                // Sample the entire vocabulary, independent of prompt pagination.
                let scope = match &decision {
                    Decision::ChooseEntryValue { scope, .. } | Decision::NameCard { scope, .. } => {
                        *scope
                    }
                    _ => return None,
                };
                let row = match scope.len() {
                    0 => return None,
                    1 => scope.start,
                    _ => self.state.rng_mut().gen_range(scope.start..scope.end),
                };
                let value = match decision {
                    Decision::NameCard { names, .. } => ValueChoice::CardName(
                        names.get(names.catalog_row(scope, row))?.name.clone(),
                    ),
                    _ => self.entry_value(frame.actor, kind, row).ok()?,
                };
                frame.choose_value_scope(effects.clone(), secret_kind);
                frame.scope_mut().chosen_value = Some(Box::new(value));
                None
            }
            Effect::OpponentChoosesRevealed {
                from,
                count,
                effects,
            } => {
                let owner = frame.actor;
                let revealed = self.select(from, frame);
                if revealed.is_empty() {
                    return None;
                }
                for &object in &revealed {
                    // A card this instruction already revealed stays revealed
                    // (CR 701.20a); showing it again is no new event.
                    if self.was_revealed_in_library(owner, object) {
                        continue;
                    }
                    let definition = self.state.entry_object(object).definition_id;
                    if self.state.zones.zone_of(object).is_none() {
                        self.remember_sideboard_card(owner, definition);
                    } else {
                        self.remember_decklist(owner, &[object]);
                    }
                    self.emit(GameEvent::CardRevealed { owner, definition });
                }
                self.reveal_in_library(&revealed);
                // Choosing every revealed card (or none) leaves nothing to decide.
                if *count == 0 || *count >= revealed.len() {
                    let (selected, unselected) = if *count == 0 {
                        (Vec::new(), revealed)
                    } else {
                        (revealed, Vec::new())
                    };
                    frame.select_scope(selected, unselected, None, effects.clone());
                    return None;
                }
                Some(Decision::OpponentSplitsRevealed {
                    player: self.next_player(owner),
                    owner,
                    revealed,
                    chosen: Vec::new(),
                    remaining: *count,
                    effects: effects.clone(),
                })
            }
            Effect::Vote {
                candidates,
                effects,
            } => {
                let candidates = self.select(candidates, frame);
                if candidates.is_empty() {
                    return None;
                }
                let mut voters = self
                    .choice_order(&PlayerSelector::EachPlayer, frame, true)
                    .into_iter();
                Some(Decision::Vote {
                    player: voters.next()?,
                    waiting: voters.collect(),
                    candidates,
                    votes: Vec::new(),
                    effects: effects.clone(),
                })
            }
            Effect::EachPlayerChooses {
                from,
                own,
                starting_with_you,
                chooser,
                per_chooser,
                by_you,
                min,
                max,
                max_total_power,
                greatest,
                card_types,
                subtypes,
                effects,
            } => {
                let waiting = self.choice_order(chooser, frame, *starting_with_you);
                if waiting.is_empty() {
                    return None;
                }
                let bound = |value: &EffectValue| {
                    if *per_chooser {
                        value.clone()
                    } else {
                        EffectValue::Fixed(self.effect_value(value, frame))
                    }
                };
                self.walk_selection(
                    SelectionWalk {
                        from: from.clone(),
                        own: *own,
                        by_you: *by_you,
                        min: bound(min),
                        max: max.as_ref().map(bound),
                        max_total_power: *max_total_power,
                        greatest: *greatest,
                        card_types: card_types.to_vec(),
                        card_type: None,
                        subtypes: subtypes.as_deref().cloned().unwrap_or_default(),
                        subtype: None,
                        next_type: 0,
                        waiting,
                        chosen: Vec::new(),
                        unchosen: Vec::new(),
                        discard_in_place: false,
                    },
                    effects.clone(),
                    frame,
                )
            }
            Effect::CreateDelayedTrigger {
                intervening_if,
                event,
                frequency,
                expiry,
                remember,
                x,
                program,
            } => {
                let x = x.as_ref().map_or(0, |x| self.effect_value(x, frame));
                let remembered = remember
                    .as_ref()
                    .map_or_else(Vec::new, |what| self.capture_bindings(what, frame));
                let events = match event {
                    DelayedEvent::Dies | DelayedEvent::DiesUnderControl(_) => remembered
                        .iter()
                        .map(|binding| binding.object)
                        .filter(|object| self.lookup_current_permanent(*object).is_ok())
                        .map(|watched| DelayedTriggerEvent::Leaves {
                            watched,
                            or_exiled: false,
                            controller: match event {
                                DelayedEvent::DiesUnderControl(actor) => *actor,
                                _ => Actor::AnyPlayer,
                            },
                        })
                        .collect(),
                    DelayedEvent::OnYourNextTurn(condition) => {
                        vec![DelayedTriggerEvent::OnTurn {
                            turn: self.state.turn.own_turn_round(frame.actor.0) + 1,
                            any_player: false,
                            condition: condition.clone(),
                        }]
                    }
                    DelayedEvent::OnNextTurn(condition) => {
                        vec![DelayedTriggerEvent::OnTurn {
                            turn: self.state.turn.turn_number + 1,
                            any_player: true,
                            condition: condition.clone(),
                        }]
                    }
                    DelayedEvent::Whenever(condition) => {
                        let mut condition = condition.clone();
                        if let Some(crate::state::permanent::ValueChoice::CardName(name)) =
                            frame.scope().chosen_value.as_deref()
                        {
                            condition.bind_chosen_name(name);
                        }
                        vec![DelayedTriggerEvent::Whenever(condition)]
                    }
                };
                let mut program = program.clone();
                if frame
                    .source_ref()
                    .is_some_and(|source| self.object_lki(source).is_some())
                {
                    let env = GameValueEnv::resolving(self, frame);
                    let lists = match &mut program {
                        Program::Effects(effects) => std::slice::from_mut(effects),
                        Program::Modes(modes) => modes.modes.as_mut_slice(),
                    };
                    for instruction in lists.iter_mut().flatten() {
                        if let Effect::Move { with_counters, .. } = instruction {
                            for entry in with_counters {
                                bind_departed_source(&mut entry.count, &env);
                            }
                        }
                    }
                }
                let program = DelayedEffects::with_intervening_if(
                    program,
                    intervening_if.as_deref().cloned(),
                );
                // CR 701.28f: count the source's transforms as this is created.
                let source_transforms = self
                    .source_permanent_id(frame)
                    .and_then(|id| self.state.permanents[id].as_ref())
                    .map(|permanent| permanent.transforms);
                for event in events {
                    self.add_delayed_trigger(DelayedTrigger {
                        departed: None,
                        remembered: remembered.clone(),
                        event,
                        controller: frame.actor,
                        source_identity: frame.env.source_identity?,
                        effects: program.clone(),
                        frequency: *frequency,
                        expiry: *expiry,
                        x,
                        source_transforms,
                    });
                }
                None
            }
            Effect::VentureIntoTheDungeon => self.venture(frame.actor),
            Effect::EnterRoom { dungeon, room } => {
                self.enter_room(frame.actor, *dungeon, *room);
                None
            }
            Effect::BecomeMonarch { player } => {
                let who = self.selected_player(player, frame)?;
                frame.batch = self.become_monarch(who);
                None
            }
            Effect::ChangeSpeed {
                player,
                delta,
                floor,
            } => {
                let who = self.selected_player(player, frame)?;
                let speed = self.state.players[who.0].speed;
                let next = if *delta >= 0 {
                    speed.saturating_add(*delta as u8)
                } else if speed > *floor {
                    speed.saturating_sub(delta.unsigned_abs()).max(*floor)
                } else {
                    speed
                };
                self.set_player_speed(who, next);
                None
            }
            Effect::GainLife { who, amount } => {
                let delta = self.effect_value(amount, frame).max(0);
                let events = self
                    .selected_players(who, frame)
                    .map(|player| ProposedEvent::life_change(player, delta));
                frame.batch = Some(self.event_batch(EventBinding::None, events));
                None
            }
            Effect::Repeat { count, effect } => {
                let count = self.effect_value(count, frame);
                if count > 1 {
                    frame.program.edit().push_front(Effect::Repeat {
                        count: (count - 1).into(),
                        effect: effect.clone(),
                    });
                }
                if count > 0 {
                    frame.program.edit().push_front((**effect).clone());
                }
                None
            }
            Effect::OnNthResolutionThisTurn {
                n,
                effect,
                otherwise,
            } => {
                if frame.env.resolutions_this_turn == *n {
                    frame.program.edit().push_front((**effect).clone());
                } else {
                    for effect in otherwise.iter().rev() {
                        frame.program.edit().push_front(effect.clone());
                    }
                }
                None
            }
            Effect::Scry { count } => {
                let count = self.effect_value(count, frame);
                if count <= 0 {
                    return None;
                }
                let player = frame.actor;
                frame.complete_with_event(GameEvent::Scried { player, bottom: 0 });
                let remaining = self.library_top_objects(player, count as usize);
                if remaining.is_empty() {
                    self.record_public_choice(
                        player,
                        crate::agent::public_facts::PublicChoice::Scried,
                        0,
                        0,
                    );
                    return None;
                }
                self.remember_library_objects(player, &remaining, Audience::Owner);
                Some(Decision::Scry {
                    player,
                    looked: remaining.clone(),
                    remaining,
                    top: Vec::new(),
                    bottom: Vec::new(),
                })
            }
            Effect::ManifestDread | Effect::Cloak => {
                let player = frame.actor;
                let (count, entry) = if matches!(effect, Effect::Cloak) {
                    (1, ZoneEntry::cloaked(player))
                } else {
                    (2, ZoneEntry::manifested(player))
                };
                let looked = self.library_top_objects(player, count);
                self.remember_library_objects(player, &looked, Audience::Owner);
                let bind = entry.face == EntryFace::Cloaked || super::decision::reads_moved(frame);
                if entry.face != EntryFace::Cloaked {
                    // CR 701.62b: manifesting dread is announced even from a
                    // library of fewer than two cards.
                    frame.complete_with_event(GameEvent::ManifestedDread {
                        player,
                        graveyard_cards: Vec::new(),
                    });
                }
                match looked.as_slice() {
                    [] => {
                        if bind {
                            frame.results_mut().moved.clear();
                            frame.results_mut().moved_from = Default::default();
                        }
                    }
                    [only] => {
                        frame.batch =
                            Some(self.face_down_batch(*only, entry, LibraryDeparture::Top, bind));
                    }
                    _ => return Some(Ok(Decision::ManifestDread { player, looked })),
                }
                None
            }
            Effect::SeparatePiles {
                permanents_of: Some(who),
                ..
            } => {
                // CR 700.3: the controller separates; that player chooses.
                let splitter = frame.actor;
                let chooser = self.selected_players(who, frame).next().unwrap_or(splitter);
                let looked: Vec<_> = self
                    .iter_battlefield_permanents(chooser)
                    .filter_map(|id| Some(self.state.permanents[id].as_ref()?.object))
                    .collect();
                (!looked.is_empty()).then_some(Decision::PartitionPiles {
                    player: splitter,
                    owner: chooser,
                    chooser,
                    looked,
                    next: 0,
                    face_up: Vec::new(),
                    public: true,
                    outcome: PileOutcome::SacrificeChosen,
                })
            }
            Effect::ExileFaceDownPiles { per_pile } => {
                // CR 608.2c, 400.7: each batch finishes before the next starts.
                // Only cards that arrived in exile belong to the pile.
                let owner = frame.actor;
                let results = frame.results_mut();
                if let Some(mut piles) = results.exile_piles.take() {
                    let settled = results.moved.iter().copied().filter(|&object| {
                        self.state.zones.zone_of(object) == Some(ZoneType::Exile)
                    });
                    if let Some(first) = piles.pop() {
                        return Some(Ok(Decision::ChoosePile {
                            player: owner,
                            owner,
                            looked: first.iter().copied().chain(settled).collect(),
                            face_up: first,
                            public: false,
                            outcome: PileOutcome::ExileTurnFaceUp,
                        }));
                    }
                    results.exile_piles = Some(vec![settled.collect()]);
                } else {
                    results.exile_piles = Some(Vec::new());
                }

                let mut exile = Effect::move_to(
                    ObjectSelector::LibraryTop(Box::new(EffectValue::Fixed(*per_pile as i32))),
                    ZoneType::Exile,
                );
                if let Effect::Move { face_down, .. } = &mut exile {
                    *face_down = true;
                }
                let program = frame.program.edit();
                program.push_front(Effect::ExileFaceDownPiles {
                    per_pile: *per_pile,
                });
                program.push_front(Effect::MayLookAtWhileExiled {
                    what: ObjectSelector::Moved,
                    viewer: ExileViewer::SourceController,
                    condition: None,
                    until: Default::default(),
                });
                program.push_front(exile);
                None
            }
            Effect::SeparatePiles {
                look,
                public,
                controller_splits,
                permanents_of: None,
            } => {
                let owner = frame.actor;
                let looked = self.library_top_objects(owner, *look);
                let opponent = self.next_player(owner);
                // CR 700.3: the controller separates and an opponent chooses
                // for a public split only when the card says so.
                let (splitter, chooser) = if *public && !*controller_splits {
                    (opponent, owner)
                } else {
                    (owner, opponent)
                };
                if *public {
                    self.reveal_cards(&looked);
                    self.remember_library_objects(owner, &looked, Audience::Public);
                } else {
                    self.remember_library_objects(owner, &looked, Audience::Owner);
                }
                Some(if looked.is_empty() {
                    Decision::ChoosePile {
                        player: chooser,
                        owner,
                        looked,
                        face_up: Vec::new(),
                        public: *public,
                        outcome: PileOutcome::HandOrGraveyard,
                    }
                } else {
                    Decision::PartitionPiles {
                        player: splitter,
                        owner,
                        chooser,
                        looked,
                        next: 0,
                        face_up: Vec::new(),
                        public: *public,
                        outcome: PileOutcome::HandOrGraveyard,
                    }
                })
            }
            Effect::RollDie { sides } => {
                let result = self.state.rng_mut().gen_range(1..=*sides);
                self.emit(GameEvent::DieRolled {
                    player: frame.actor,
                    sides: *sides,
                    result,
                });
                frame.results_mut().die_result = i32::from(result);
                None
            }
            Effect::FlipCoins { count } => {
                frame.results_mut().heads = self.flip_coins(frame.actor, *count);
                None
            }
            Effect::Proliferate => {
                let candidates: Vec<_> = [self.active_player(), self.non_active_player()]
                    .into_iter()
                    .flat_map(|seat| {
                        (!self.state.players[seat.0].counters.is_empty())
                            .then_some(Target::Player(seat))
                            .into_iter()
                            .chain(
                                self.iter_battlefield_permanents(seat)
                                    .filter(|&id| {
                                        self.state.permanents[id]
                                            .as_ref()
                                            .is_some_and(|p| !p.counters.is_empty())
                                    })
                                    .map(Target::Permanent),
                            )
                    })
                    .collect();
                frame.complete_with_event(GameEvent::Proliferated {
                    player: frame.actor,
                });
                (!candidates.is_empty()).then_some(Decision::Proliferate {
                    player: frame.actor,
                    candidates,
                    chosen: Vec::new(),
                })
            }
            Effect::AddCounterOfEachKind { what } => {
                frame.batch = Some(self.one_more_of_each_counter_kind(
                    self.resolve_affected(what, frame),
                    frame.actor,
                ));
                None
            }
            Effect::RememberChoice { on } => {
                if let Some(value) = frame.scope().chosen_value.as_deref() {
                    let value = Arc::new(value.clone());
                    for object in self.select(on, frame) {
                        if let Ok(permanent) = self.lookup_current_permanent(object) {
                            let secret = frame.scope().secret_kind.as_deref();
                            if let Some(kind) = secret {
                                self.state.set_secret_choice(super::SecretChoice {
                                    object,
                                    chooser: frame.actor,
                                    kind: kind.clone(),
                                    value: value.clone(),
                                });
                            } else {
                                self.state.take_secret_choice(object);
                            }
                            self.state.edit_permanent(permanent, |permanent| {
                                permanent.chosen = secret.is_none().then(|| value.clone());
                            });
                        }
                    }
                }
                None
            }
            Effect::Surveil { count } => {
                frame.results_mut().this_way.clear();
                frame.results_mut().surveilled_top = 0;
                let count = self.effect_value(count, frame).max(0) as usize;
                if count > 0 {
                    frame.complete_with_event(GameEvent::Surveilled {
                        player: frame.actor,
                    });
                }
                let looked = self.library_top_objects(frame.actor, count);
                self.remember_library_objects(frame.actor, &looked, Audience::Owner);
                (!looked.is_empty()).then_some(Decision::Surveil {
                    player: frame.actor,
                    looked,
                    graveyard: Vec::new(),
                })
            }
            Effect::RevealLibraryTop => {
                frame.results_mut().this_way =
                    self.reveal_library_top(frame.actor).into_iter().collect();
                self.reveal_in_library(&frame.results().this_way);
                None
            }
            Effect::PutTopCardsInHand { count } => {
                for object_id in self.library_top_objects(frame.actor, *count) {
                    if let Some(appearance) = self.latest_appearance(object_id) {
                        let _ = self.put_library_top_in_hand(appearance);
                    }
                }
                None
            }
            Effect::OpenSealedPack => self.open_sealed_pack(frame.actor),
            Effect::Conjure { cards, zone } => {
                self.conjure_into(frame.actor, cards, *zone);
                None
            }
            Effect::Learn => Some(Decision::Learn {
                player: frame.actor,
            }),
            Effect::May { effects } => self.choose_option(frame, vec![effects.clone(), Vec::new()]),
            Effect::ChooseOne { options } => self.choose_option(frame, options.clone()),
            Effect::CounterUnlessPays {
                what,
                cost,
                x,
                exile_if,
                if_paid,
            } => {
                // The spell or ability may already have left the stack (e.g.
                // it was countered in response) — the effect does nothing.
                let target = self.select_stack_target(what, frame)?;
                let index = self.stack_index_of(target)?;
                let spell_controller = self.state.stack_objects[index].controller();
                let x = x
                    .as_ref()
                    .map_or(frame.env.x, |x| self.effect_value(x, frame));
                let x = super::cost_modification::generic_amount(x);
                let cost = self.bind_resolution_cost(cost, frame);
                let mut payment = PaymentProgress::new(
                    spell_controller,
                    CostComponent::resolving(&cost.with_x(x)),
                    if_paid.clone(),
                    Vec::new(),
                );
                payment.counters_on_decline = Some(target);
                // The spell cannot change while its controller decides.
                payment.exiles_countered = match (target, exile_if) {
                    (Target::StackSpell(spell), Some(predicate)) => {
                        self.object_matches_predicate(spell, predicate, Asker::Frame(frame))
                    }
                    _ => false,
                };
                Some(payment.decision())
            }
            Effect::Earthbend { count, what } => {
                let count = self.effect_value(count, frame);
                let selected = self.selected_permanents(what, frame);
                let bent = !selected.is_empty();
                let mut events = Vec::new();
                for permanent_id in selected {
                    let Some(watched) = self.permanent_object(permanent_id) else {
                        continue;
                    };
                    self.animate_permanent(permanent_id, frame.source(), frame.actor);
                    // Earthbend 0 still animates the land and creates its return trigger.
                    events.push(ProposedEvent::CounterChange {
                        provenance: crate::flow::proposed_event::CounterProvenance::new(
                            crate::flow::proposed_event::EventCause::Effect,
                        ),
                        target: watched,
                        kind: CounterKind::PlusOnePlusOne,
                        delta: count,
                        by: Some(frame.actor),
                    });
                    // CR 701.66a, 603.7a: the earthbend controller gets the land
                    // back even if control changes before it dies or is exiled.
                    self.add_delayed_trigger(DelayedTrigger {
                        departed: None,
                        remembered: Vec::new(),
                        event: DelayedTriggerEvent::Leaves {
                            watched,
                            or_exiled: true,
                            controller: Actor::AnyPlayer,
                        },
                        controller: frame.actor,
                        source_identity: crate::state::game_object::AbilitySource::new(
                            watched,
                            Some(watched),
                        ),
                        effects: DelayedEffects::new(vec![Effect::put_onto_battlefield(
                            ObjectSelector::This,
                            true,
                        )]),
                        frequency: DelayedFrequency::Once,
                        expiry: DelayedExpiry::Never,
                        x: 0,
                        source_transforms: None,
                    });
                }
                let binding = if bent {
                    EventBinding::Bending {
                        player: frame.actor,
                        kind: crate::flow::turn::Bending::Earth,
                    }
                } else {
                    EventBinding::None
                };
                frame.batch = Some(self.event_batch(binding, events));
                None
            }
            Effect::AddManaCombination {
                amount,
                colors,
                restriction,
            } => Box::new(ManaSplit::new(
                self.effect_value(amount, frame),
                colors,
                restriction,
            ))
            .advance(frame),
            Effect::AddOneColorManaValue { .. }
            | Effect::AddManaPerColor { .. }
            | Effect::AddManaOfType { .. } => {
                let output = self.current_mana_output(
                    effect,
                    frame,
                    frame.scope().chosen_value.as_deref().or_else(|| {
                        self.source_permanent_id(frame)
                            .and_then(|s| self.live_permanent(s).chosen.as_deref())
                    }),
                );
                frame.prepend_effects(output.into_iter());
                None
            }
            Effect::Sequence { effects } => {
                frame.prepend_effects(effects.iter().cloned());
                None
            }
            Effect::Simultaneously { effects } => {
                let mut merged: Option<super::proposed_event::EventBatch> = None;
                // Freeze repeat counts before any instruction changes the frame.
                let counts: smallvec::SmallVec<[_; 4]> = effects
                    .iter()
                    .map(|effect| match effect {
                        Effect::Repeat { count, effect } => (
                            effect.as_ref(),
                            self.effect_value(count, frame).max(0) as usize,
                        ),
                        effect => (effect, 1),
                    })
                    .collect();
                for effect in counts
                    .into_iter()
                    .flat_map(|(effect, n)| std::iter::repeat_n(effect, n))
                {
                    match self.execute_frame_effect(effect, frame) {
                        None => {}
                        Some(Err(error)) => return Some(Err(error)),
                        Some(Ok(_)) => {
                            return Some(Err(AgentError(
                                "simultaneous instruction requires a decision".into(),
                            )))
                        }
                    }
                    let Some(batch) = frame.batch.take() else {
                        continue;
                    };
                    match &mut merged {
                        None => merged = Some(batch),
                        Some(merged) => merged.merge_proposals(batch),
                    }
                }
                frame.batch = merged;
                None
            }
            Effect::ForEachTarget { effects } => {
                frame.iteration = Some(Box::new(TargetIteration {
                    layout: frame.targets.layout.clone(),
                    remaining: frame.active_targets().collect(),
                    effects: effects.clone(),
                }));
                None
            }
        }
        .map(Ok)
    }

    /// Begin a resolution cast window: gather its cards, freeze its bounds
    /// (CR 608.2h) and offer them. With nothing castable the window closes
    /// at once.
    fn open_cast_window(&mut self, window: &CastWindow, frame: &mut Execution) -> Option<Decision> {
        let player = frame.actor;
        let mut leftover = Leftover::Stay;
        let mut below = None;
        let cards = match &window.from {
            CastFrom::Hand => OfferedCards::Zone(ZoneType::Hand),
            CastFrom::Graveyard => OfferedCards::Zone(ZoneType::Graveyard),
            CastFrom::Objects(what) => OfferedCards::Objects(self.select(what, frame)),
            // A paradigm trigger's spell has left the stack: copy it as it
            // last existed there (CR 707.12), wherever its card is now.
            CastFrom::CopiesOf(ObjectSelector::Triggering)
                if self
                    .frame_departed(frame.current())
                    .is_some_and(|departed| departed.spell().is_some()) =>
            {
                let values = self
                    .frame_departed(frame.current())?
                    .spell()?
                    .values
                    .clone();
                let id = self.state.id_gen_mut().next_id();
                let source = Object::from_copiable_values(id, player, &values);
                OfferedCards::Objects(vec![self.create_spell_copy(
                    source,
                    id,
                    player,
                    ZoneType::Exile,
                )])
            }
            CastFrom::CopiesOf(what) => {
                let mut copies = Vec::new();
                for object in self.select(what, frame) {
                    if self.state.zones.zone_of(object) == Some(ZoneType::Exile)
                        && self.state[object].is_card()
                    {
                        let id = self.state.id_gen_mut().next_id();
                        copies.push(self.create_spell_copy(
                            self.state[object].clone(),
                            id,
                            player,
                            ZoneType::Exile,
                        ));
                    }
                }
                OfferedCards::Objects(copies)
            }
            CastFrom::ExiledWithSource { owner } => OfferedCards::ExiledWith {
                source: self.linked_ability_source(frame)?,
                owner: *owner,
            },
            CastFrom::ExiledWithCounter { counter, owner } => OfferedCards::Objects(
                [PlayerId(0), PlayerId(1)]
                    .into_iter()
                    .filter(|&seat| owner.includes(player, seat))
                    .flat_map(|seat| {
                        self.state
                            .zones
                            .zone_objects(ZoneType::Exile, seat)
                            .iter()
                            .copied()
                    })
                    .filter(|object| {
                        self.state
                            .object_counters
                            .get(object)
                            .is_some_and(|counters| counters.get(*counter) > 0)
                    })
                    .collect(),
            ),
            CastFrom::LibraryTop => {
                let object = *self
                    .state
                    .zones
                    .zone_objects(ZoneType::Library, player)
                    .last()?;
                // Even declining this offer leaves evidence about the next draw.
                self.pin_library_objects(player, &[object]);
                OfferedCards::Library(vec![object])
            }
            CastFrom::LookLibraryTop(count) => {
                let count = usize::try_from(self.effect_value(count, frame)).unwrap_or(0);
                let looked: Vec<ObjectId> = self
                    .state
                    .zones
                    .zone_objects(ZoneType::Library, player)
                    .iter()
                    .rev()
                    .take(count)
                    .copied()
                    .collect();
                if looked.is_empty() {
                    return None;
                }
                // Even declining this offer leaves evidence about those cards.
                self.pin_library_objects(player, &looked);
                leftover = Leftover::Bottom(looked.clone());
                OfferedCards::Library(looked)
            }
            CastFrom::EachLibraryTop => {
                let mut objects = Vec::new();
                for owner in [PlayerId(0), PlayerId(1)] {
                    if let Some(moved) = self
                        .library_top_card(owner)
                        .and_then(|card| self.latest_appearance(self.state.object_of(card)))
                        .and_then(|appearance| self.move_library_top(appearance, ZoneType::Exile))
                    {
                        objects.push(moved.arrival.into_id());
                    }
                }
                OfferedCards::Objects(objects)
            }
            CastFrom::UntilNonland => {
                let hit = self
                    .exile_until(player, |game, top| !game.state[top].types.is_land())
                    .1?;
                leftover = Leftover::Hand;
                OfferedCards::Objects(vec![hit])
            }
            CastFrom::Cascade => {
                // CR 702.85a / CR 608.2h: if the spell with cascade left the stack
                // before the trigger resolves, use its last known mana value there.
                let source_value = i32::from(
                    frame
                        .source()
                        .map_or(0, |object| self.object_mana_value(object)),
                );
                let (exiled, hit) = self.exile_until(player, |game, top| {
                    !game.state[top].types.is_land()
                        && i32::from(game.object_mana_value(top)) < source_value
                });
                below = Some(source_value);
                leftover = Leftover::Bottom(exiled);
                OfferedCards::Objects(hit.into_iter().collect())
            }
        };
        let mut budget = None;
        match &window.mana_value {
            Some(CastManaValue::Below(value)) => below = Some(self.effect_value(value, frame)),
            Some(CastManaValue::TotalAtMost(value)) => {
                budget = Some(self.effect_value(value, frame))
            }
            None => {}
        }
        let offer = CastOffer {
            cards,
            predicate: window.predicate.clone(),
            below,
            budget,
            remaining: window
                .max_casts
                .or_else(|| (!window.any_number).then_some(1)),
            cost: window.cost.clone(),
            leave_stack: window.leave_stack,
            if_none_cast: window.if_none_cast.clone(),
            after_cast: window.after_cast.clone(),
            leftover,
            spending: window.spending,
            play_lands: window.play_lands,
            keyword: window.keyword,
            transformed: window.transformed,
        };
        if self.resolution_window_open(player, &offer) {
            return Some(Decision::CastDuringResolution {
                player,
                offer,
                spends: None,
            });
        }
        self.close_cast_window(offer, frame);
        None
    }

    /// Paradigm (CR 702.192a): unless a spell with this name already gave
    /// you the trigger, wait for each of your first main phases with the
    /// resolving spell as it is on the stack. Your own paradigm triggers are
    /// the record of which names you have resolved.
    fn start_paradigm(&mut self, frame: &Execution) {
        let Some(&RootCompletion::Spell { object, .. }) = frame.active_root() else {
            return;
        };
        let (Some(spell), Some(source_identity)) = (
            self.spell_on_stack(object).cloned(),
            frame.env.source_identity,
        ) else {
            return;
        };
        let values = self.copiable_values(object);
        let resolved = self.state.delayed_triggers.iter().any(|trigger| {
            trigger.controller == frame.actor
                && trigger
                    .departed
                    .as_deref()
                    .and_then(Departed::spell)
                    .is_some_and(|copy| copy.values.definition.name == values.definition.name)
        });
        if resolved {
            return;
        }
        let departed = Departed::Spell(CopiableSpell {
            values,
            spell: SpellOnStack {
                announced_costs: spell.announced_costs.for_copy(),
                spent: spell.spent.without_mana(),
                extra_entry_counters: None,
                ..spell
            },
        });
        self.add_delayed_trigger(DelayedTrigger {
            remembered: Vec::new(),
            departed: Some(Arc::new(departed)),
            event: DelayedTriggerEvent::Whenever(Box::new(TriggerCondition::beginning_of(
                TurnStep::FirstMain,
                Actor::You,
            ))),
            controller: frame.actor,
            source_identity,
            effects: DelayedEffects::new(vec![Effect::MayCast(Box::new(
                CastWindow::new(CastFrom::CopiesOf(ObjectSelector::Triggering)).free(),
            ))]),
            frequency: DelayedFrequency::EachMatch,
            expiry: DelayedExpiry::Never,
            x: 0,
            source_transforms: None,
        });
    }

    /// Exile cards from the top of `player`'s library until one satisfies
    /// `hit`. The returned list includes the matching card as its last entry.
    fn exile_until(
        &mut self,
        player: PlayerId,
        mut hit: impl FnMut(&Self, ObjectId) -> bool,
    ) -> (Vec<ObjectId>, Option<ObjectId>) {
        let mut exiled = Vec::new();
        // A token that left the battlefield lingers in the library until
        // state-based actions run (CR 111.7, 111.8); it is not a card (CR 111.6),
        // so "exile cards until" passes over it (CR 701.57a).
        loop {
            let found = self
                .library_from_top(player)
                .enumerate()
                .find(|&(_, object)| self.state[object].is_card());
            let Some((depth, top)) = found else { break };
            let Some(appearance) = self.latest_appearance(top) else {
                break;
            };
            let moved = if depth == 0 {
                self.move_library_top(appearance, ZoneType::Exile)
            } else {
                self.move_appearance(appearance, ZoneType::Exile)
            };
            let Some(moved) = moved else { break };
            let top = moved.arrival.into_id();
            exiled.push(top);
            if hit(self, top) {
                return (exiled, Some(top));
            }
        }
        (exiled, None)
    }

    // -----------------------------------------------------------------------
    // Object selection.

    fn select_damage_sources(&self, selector: &ObjectSelector, frame: &Frame) -> Vec<ObjectId> {
        match selector {
            ObjectSelector::This => frame.source_ref().into_iter().collect(),
            ObjectSelector::Triggering | ObjectSelector::Remembered | ObjectSelector::Attached => {
                self.select_one_or_lki(selector, frame)
                    .into_iter()
                    .collect()
            }
            _ => self.select(selector, frame),
        }
    }

    /// Explore and connive still use a departed permanent's identity (CR 608.2h).
    fn select_distinct_or_lki(&self, what: &ObjectSelector, frame: &Frame) -> Vec<ObjectId> {
        let mut objects: Vec<_> = match what {
            ObjectSelector::This => frame.source_ref().into_iter().collect(),
            ObjectSelector::Triggering => self.select_one_or_lki(what, frame).into_iter().collect(),
            ObjectSelector::Remembered => frame
                .scope()
                .remembered
                .iter()
                .map(|binding| binding.object)
                .collect(),
            _ => self.select(what, frame),
        };
        // One permanent can be named by more than one target slot.
        if objects.len() > 1 {
            let mut seen = std::collections::HashSet::with_capacity(objects.len());
            objects.retain(|&id| seen.insert(id));
        }
        objects
    }

    /// The first object `what` names. A triggering, remembered or enchanted
    /// permanent that has left is read as it last existed (CR 608.2h), for verbs that use its
    /// characteristics: a copy's values, a damage source.
    pub(crate) fn select_one_or_lki(
        &self,
        what: &ObjectSelector,
        frame: &Frame,
    ) -> Option<ObjectId> {
        if let (ObjectSelector::Triggering, Some(Target::Permanent(id))) = (what, frame.env.context)
        {
            return self
                .permanent_object(id)
                .or_else(|| self.departed_permanent_lki(id).map(|lki| lki.object));
        }
        // The chosen target as it last was, once this resolution has moved it.
        if let (ObjectSelector::Target(_), Some(Target::Permanent(id))) =
            (what, frame.primary_target())
        {
            return self
                .permanent_object(id)
                .or_else(|| self.departed_permanent_lki(id).map(|lki| lki.object));
        }
        let known = |&object: &ObjectId| {
            self.state.live(object).is_some() || self.object_lki(object).is_some()
        };
        match what {
            ObjectSelector::Remembered => frame
                .scope()
                .remembered
                .iter()
                .map(|binding| binding.object)
                .find(known),
            ObjectSelector::Attached => self.frame_attached_object(frame).filter(known),
            _ => self.select(what, frame).into_iter().next(),
        }
    }

    /// CR 101.2: a chosen permanent or card is never offered when the
    /// selection's own `effects` would sacrifice it (CR 701.21a) or discard
    /// it (CR 701.9a) and a restriction forbids that, so a refused choice
    /// cannot count toward "for each one you didn't choose".
    fn selection_refused(&self, frame: &Frame, object: ObjectId, effects: &[Effect]) -> bool {
        let names_selected =
            |what: &ObjectSelector| *super::value::selector_base(what) == ObjectSelector::Selected;
        effects.iter().any(|effect| match effect {
            Effect::Simultaneously { effects } => self.selection_refused(frame, object, effects),
            Effect::Sacrifice { what, .. } if names_selected(what) => {
                self.state.permanent_of(object).is_some_and(|id| {
                    !self.can_be_sacrificed(id)
                        || self.state.permanents[id].as_ref().is_some_and(|permanent| {
                            self.effect_sacrifice(frame, permanent).is_none()
                        })
                })
            }
            Effect::DiscardCards { what } if names_selected(what) => {
                self.state.zones.zone_of(object) == Some(ZoneType::Hand)
                    && self.discard_prohibited(object, DiscardCause::effect(frame))
            }
            _ => false,
        })
    }

    fn matches_selection_predicate(
        &self,
        from: &ObjectSelector,
        frame: &Frame,
        object: ObjectId,
        predicate: &CardPredicate,
    ) -> bool {
        let asker = Asker::Frame(frame);
        match super::value::selector_base(from) {
            ObjectSelector::CardsThisWay => {
                self.card_this_way_matches(frame, object, predicate, asker)
            }
            // CR 608.2h: an object that left the battlefield to pay a cost is
            // read as it last existed there.
            ObjectSelector::Paid(_) | ObjectSelector::PaidToward(_) | ObjectSelector::Departed => {
                self.recorded_object_matches_predicate(object, predicate, asker)
            }
            _ => self.object_matches_predicate(object, predicate, asker),
        }
    }

    /// The objects a selector names as the instruction resolves. A `Chosen`
    /// selector names the object the resolving player chose for this
    /// instruction (`execute_frame_effect` suspended on the choice first).
    pub(crate) fn select(&self, what: &ObjectSelector, frame: &Frame) -> Vec<ObjectId> {
        match what {
            ObjectSelector::This => self.source_objects(frame),
            ObjectSelector::CounteredAbilitySources => {
                frame.results().countered_ability_sources.clone()
            }
            targets @ (ObjectSelector::Target(_)
            | ObjectSelector::Targets
            | ObjectSelector::ClauseTarget(_)
            | ObjectSelector::AllTargets) => {
                let mut objects: Vec<ObjectId> = Vec::new();
                for slot in frame.slots(targets).into_iter().flatten() {
                    if let Some(object) = self.present_target_object(slot.target) {
                        // One object can be the target of several clauses
                        // (CR 115.3); it is still one object.
                        if !objects.contains(&object) {
                            objects.push(object);
                        }
                    }
                }
                objects
            }
            ObjectSelector::TargetAndSameName(_) => {
                let target = match self.present_primary_target(frame) {
                    Some(Target::Permanent(target)) => target,
                    // "and all other cards with the same name from your
                    // graveyard": the owner's graveyard holds every copy.
                    Some(Target::GraveyardCard(card)) => {
                        let name = self.state[card].name;
                        let owner = self.state[card].owner;
                        return std::iter::once(card)
                            .chain(
                                self.state
                                    .zones
                                    .zone_objects(ZoneType::Graveyard, owner)
                                    .iter()
                                    .copied()
                                    .filter(|other| {
                                        *other != card && self.state[*other].name == name
                                    }),
                            )
                            .collect();
                    }
                    _ => return Vec::new(),
                };
                let named = CardPredicate::default()
                    .with(|fields| fields.named = Some(self.layer_view(target).name));
                std::iter::once(target)
                    .chain(
                        [PlayerId(0), PlayerId(1)]
                            .into_iter()
                            .flat_map(|player| self.iter_battlefield_permanents(player))
                            .filter(|id| *id != target)
                            .filter(|id| {
                                self.permanent_matches_predicate(*id, &named, Asker::Rules)
                            }),
                    )
                    .filter_map(|id| self.permanent_object(id))
                    .collect()
            }
            ObjectSelector::Triggering => self.select_triggering(frame.env.context),
            ObjectSelector::TriggeringSpellTargets => match frame.env.context {
                Some(Target::StackSpell(spell)) => self
                    .spell_info(spell)
                    .into_iter()
                    .flat_map(|lki| lki.targets)
                    .filter_map(|target| match target {
                        Target::Permanent(id) => self.permanent_object(id),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            },
            ObjectSelector::Stack { controller } => self
                .stack_controlled_by(*controller, frame.actor)
                .filter_map(|target| match target {
                    Target::StackSpell(spell) => Some(spell),
                    _ => None,
                })
                .collect(),
            ObjectSelector::OutsideGame => {
                self.outside_game_candidates(frame.actor, &CardPredicate::default(), Asker::Rules)
            }
            ObjectSelector::GraveyardTopMatching { owner, predicate } => self
                .selected_player(owner, frame)
                .and_then(|seat| {
                    self.state
                        .zones
                        .zone_objects(ZoneType::Graveyard, seat)
                        .iter()
                        .rev()
                        .copied()
                        .find(|&id| {
                            self.state[id].is_card()
                                && self.object_matches_predicate(id, predicate, Asker::Frame(frame))
                        })
                })
                .into_iter()
                .collect(),
            ObjectSelector::LibraryExceptBottom => {
                let objects = self
                    .state
                    .zones
                    .zone_objects(ZoneType::Library, frame.actor);
                let mut out: Vec<ObjectId> = objects.iter().skip(1).copied().collect();
                out.reverse();
                out
            }
            ObjectSelector::ExiledWithSource => self
                .linked_ability_source(frame)
                .map_or_else(Vec::new, |source| self.state.exiled_with(source).collect()),
            ObjectSelector::Attached => self
                .frame_attached_object(frame)
                .filter(|object| self.state.live(*object).is_some())
                .into_iter()
                .collect(),
            ObjectSelector::AttachedTo(of) => match (&**of, frame.source_ref()) {
                // The departed source itself, not the card it became.
                (ObjectSelector::This, Some(source))
                    if self.state.permanent_of(source).is_none()
                        && self.object_lki(source).is_some() =>
                {
                    vec![source]
                }
                _ => self.select(of, frame),
            }
            .into_iter()
            .flat_map(|host| match self.state.permanent_of(host) {
                Some(host) => self
                    .attachments(host)
                    .filter_map(|id| self.permanent_object(id))
                    .collect(),
                // A departed host answers with what was attached to it
                // as it left, keeping the attachments still on the board.
                None => self.object_lki(host).map_or_else(Vec::new, |lki| {
                    lki.attachments
                        .iter()
                        .flat_map(|attachments| attachments.iter())
                        .copied()
                        .filter(|&attachment| self.state.permanent_of(attachment).is_some())
                        .collect()
                }),
            })
            .collect(),
            ObjectSelector::CanEquip { equipment, hosts } => {
                let hosts = self.selected_permanents(hosts, frame);
                self.selected_permanents(equipment, frame)
                    .into_iter()
                    .filter(|&equipment| {
                        !self.is_phased_out(equipment)
                            && self.layer_view(equipment).has_subtype("Equipment")
                            && hosts
                                .iter()
                                .any(|&host| self.can_attach_to(equipment, host))
                    })
                    .filter_map(|id| self.permanent_object(id))
                    .collect()
            }
            ObjectSelector::Amassed => frame
                .results()
                .amassed
                .filter(|object| self.lookup_current_permanent(*object).is_ok())
                .into_iter()
                .collect(),
            ObjectSelector::CreatedThisWay => frame
                .scope()
                .created
                .iter()
                .copied()
                .filter(|object| self.lookup_current_permanent(*object).is_ok())
                .collect(),
            ObjectSelector::Grantor => frame
                .env
                .grantor
                .filter(|grantor| self.lookup_current_permanent(*grantor).is_ok())
                .into_iter()
                .collect(),
            ObjectSelector::Paid(how) => frame
                .env
                .spent
                .referred_as(*how)
                .filter_map(|object| self.paid_appearance(object, *how))
                .collect(),
            ObjectSelector::PaidToward(toward) => frame
                .env
                .spent
                .contributions()
                .iter()
                .filter(|paid| paid.toward == *toward)
                // A cost-exiled permanent is named by the card it became in
                // exile, not by its departed appearance (CR 400.7).
                .filter_map(|paid| {
                    if paid.how == How::Exiled {
                        if let Some(arrival) = self.exile_arrival(paid.object) {
                            return Some(arrival);
                        }
                    }
                    self.paid_appearance(paid.object, paid.how)
                })
                .collect(),
            ObjectSelector::Remembered | ObjectSelector::TriggeringDamageRecipient => frame
                .scope()
                .remembered
                .iter()
                .map(|binding| binding.object)
                .filter(|object| self.state.live(*object).is_some())
                .collect(),
            ObjectSelector::Matching {
                of,
                predicate,
                in_zone,
                owned_by,
                controlled_by,
            } => self
                .select(of, frame)
                .into_iter()
                .filter(|object| {
                    in_zone.is_none_or(|zone| self.state.zones.zone_of(*object) == Some(zone))
                        && (owned_by.is_any()
                            || self
                                .object_owner(*object)
                                .is_some_and(|owner| owned_by.includes(frame.actor, owner)))
                        && (controlled_by.is_any()
                            || self.source_controller(*object).is_some_and(|controller| {
                                controlled_by.includes(frame.actor, controller)
                            }))
                        && self.matches_selection_predicate(of, frame, *object, predicate)
                })
                .collect(),
            // CR 608.2h, 400.7: the departed battlefield objects, which no
            // longer exist, so there is no liveness filter.
            ObjectSelector::Departed => frame
                .results()
                .moved_from
                .iter()
                .map(|departure| departure.object)
                .collect(),
            ObjectSelector::Moved
            | ObjectSelector::CountersPutThisWay
            | ObjectSelector::CardsThisWay
            | ObjectSelector::DamagedThisWay
            | ObjectSelector::Selected
            | ObjectSelector::Unselected => (match what {
                ObjectSelector::Moved => &frame.results().moved,
                ObjectSelector::CountersPutThisWay => &frame.results().counters_put_on,
                ObjectSelector::CardsThisWay => &frame.results().this_way,
                ObjectSelector::DamagedThisWay => &frame.results().damaged,
                ObjectSelector::Selected => &frame.scope().selected,
                ObjectSelector::Unselected => &frame.scope().unselected,
                _ => unreachable!(),
            })
            .iter()
            .copied()
            .filter(|object| {
                self.state.live(*object).is_some()
                    || (matches!(what, ObjectSelector::Selected | ObjectSelector::Unselected)
                        && self.outside_game_card(frame.actor, *object).is_some())
            })
            .collect(),
            // A drawn card that has since left the hand is a new object
            // there or elsewhere (CR 400.7), so it no longer matches.
            ObjectSelector::DrawnThisTurn => self
                .state
                .zones
                .zone_objects(ZoneType::Hand, frame.actor)
                .iter()
                .copied()
                .filter(|object| self.state.turn.drawn_this_turn.contains(object))
                .collect(),
            ObjectSelector::LibraryTop(count) => {
                let count = self.effect_value(count, frame).max(0) as usize;
                self.library_top_objects(frame.actor, count)
            }
            ObjectSelector::LibraryBottom(count) => {
                let count = self.effect_value(count, frame).max(0) as usize;
                self.library_from_top(frame.actor)
                    .rev()
                    .take(count)
                    .collect()
            }
            ObjectSelector::LibraryTopOf { player, count } => {
                let count = self.effect_value(count, frame).max(0) as usize;
                self.selected_player(player, frame)
                    .map(|owner| self.library_top_objects(owner, count))
                    .unwrap_or_default()
            }
            ObjectSelector::Union(members) => {
                select_union(members, |member| self.select(member, frame))
            }
            ObjectSelector::Zone(_) | ObjectSelector::ZoneOf { .. } => {
                let Some((owner, zone)) = self.selection_zone(what, frame) else {
                    return Vec::new();
                };
                self.selection_zone_cards(owner, zone)
                    .into_iter()
                    .filter_map(|card| self.state.live(self.state.object_of(card)))
                    .collect()
            }
            ObjectSelector::Players(_)
            | ObjectSelector::AttackedDefender
            | ObjectSelector::NextSpellYouCast
            | ObjectSelector::NextSpellOfType(_)
            | ObjectSelector::Affected => Vec::new(),
            ObjectSelector::Chosen { .. } => {
                debug_assert!(
                    frame.results().chosen.is_some(),
                    "a Chosen selector is chosen first"
                );
                frame
                    .results()
                    .chosen
                    .filter(|object| self.lookup_current_permanent(*object).is_ok())
                    .into_iter()
                    .collect()
            }
            ObjectSelector::Each(_) => {
                let mut objects = Vec::new();
                let answered = GameValueEnv::resolving(self, frame)
                    .for_each_object(what, |object, _| objects.push(object));
                debug_assert!(answered.is_some());
                objects
            }
        }
    }

    fn resolving_madness(&self, frame: &Execution) -> bool {
        let Some(&RootCompletion::Ability(id)) = frame.active_root() else {
            return false;
        };
        matches!(self.state.stack_objects.last(),
            Some(StackObject::TriggeredAbility(trigger))
                if trigger.id == id && matches!(stacked_trigger_rule(trigger).event, TriggerCarrier::Madness))
    }

    fn select_triggering(&self, triggering: Option<Target>) -> Vec<ObjectId> {
        match triggering {
            Some(Target::Permanent(id)) => self.permanent_object(id).map_or_else(
                || {
                    self.departed_permanent_lki(id)
                        .map_or_else(Vec::new, |lki| {
                            self.departure_arrivals(lki.object).collect()
                        })
                },
                |object| vec![object],
            ),
            Some(Target::ExiledCard(object)) => {
                self.state.discarded_card_now(object).into_iter().collect()
            }
            Some(Target::GraveyardCard(object) | Target::StackSpell(object)) => {
                self.state.live(object).into_iter().collect()
            }
            _ => Vec::new(),
        }
    }

    /// Exact objects excluded by a selector, before the next instruction changes its results.
    fn excluded_objects<'a>(
        &'a self,
        except: Option<&Except>,
        frame: &'a Frame,
    ) -> impl Iterator<Item = ObjectId> + Clone + 'a {
        // "Another": the source as it is now, including the card a dying
        // source became (CR 400.7: Cemetery Desecrator's "exile another
        // card from a graveyard" as it dies).
        let source = match except {
            Some(Except::This) => self.source_objects(frame),
            _ => Vec::new(),
        };
        let one = match except {
            Some(Except::This) => frame.source_ref(),
            Some(Except::Triggering) => frame
                .env
                .context
                .and_then(|target| self.target_object(target)),
            _ => None,
        };
        let list = match except {
            Some(Except::Moved) => frame.results().moved.as_slice(),
            Some(Except::CreatedThisWay) => frame.scope().created.as_slice(),
            _ => &[],
        };
        let remembered = match except {
            Some(Except::Remembered) => &frame.scope().remembered[..],
            _ => &[],
        };
        let targets = matches!(except, Some(Except::Target))
            .then(|| frame.active_targets())
            .into_iter()
            .flatten()
            .filter_map(|slot| self.present_target_object(slot.target));
        let selected = match except {
            Some(Except::Selected) => frame.scope().selected.as_slice(),
            _ => &[],
        };
        let kin = match except {
            Some(Except::SelectedAndKin) => self.selected_and_kin(&frame.scope().selected),
            _ => Vec::new(),
        };
        one.into_iter()
            .chain(kin)
            .chain(selected.iter().copied())
            .chain(source)
            .chain(targets)
            .chain(list.iter().copied())
            .chain(remembered.iter().map(|b| b.object))
    }

    /// [`Except::SelectedAndKin`]: types are compared only between permanents
    /// of one controller.
    #[cold]
    fn selected_and_kin(&self, selected: &[ObjectId]) -> Vec<ObjectId> {
        let mut kin = selected.to_vec();
        for &chosen in selected {
            let Ok(id) = self.lookup_current_permanent(chosen) else {
                continue;
            };
            let types = self.characteristics(id).creature_types.clone();
            let controller = self.live_permanent(id).controller;
            kin.extend(
                self.iter_battlefield_permanents(controller)
                    .filter(|&other| self.characteristics(other).creature_types.shares(&types))
                    .map(|other| self.live_permanent(other).object),
            );
        }
        kin
    }

    /// A battlefield permanent's mana value (CR 202.3): that of its card;
    /// 0 without a mana cost.
    pub(super) fn permanent_mana_value(&self, id: PermanentId) -> i32 {
        self.permanent_object(id)
            .map_or(0, |object| i32::from(self.object_mana_value(object)))
    }

    /// The battlefield permanents a selector names.
    pub(super) fn selected_permanents(
        &self,
        what: &ObjectSelector,
        frame: &Frame,
    ) -> Vec<PermanentId> {
        self.select(what, frame)
            .into_iter()
            .filter_map(|object| self.lookup_current_permanent(object).ok())
            .collect()
    }

    fn resolve_counters_or_tokens(
        &self,
        frame: &mut Frame,
        object: ObjectId,
        amount: i32,
        tokens: Vec<Effect>,
    ) -> Option<Decision> {
        if self
            .lookup_current_permanent(object)
            .is_ok_and(|id| !self.is_phased_out(id) && self.can_have_counters_put_on(id))
        {
            frame.remember_exact(object);
            return Some(Decision::ChooseOption {
                player: frame.actor,
                options: vec![
                    vec![Effect::PutCounters {
                        on: ObjectSelector::Remembered,
                        kind: CounterKind::PlusOnePlusOne,
                        amount: EffectValue::Fixed(amount),
                    }],
                    tokens,
                ],
            });
        }
        frame.prepend_effects(tokens.into_iter());
        None
    }

    /// The counters on what a selector names, as it is or (for the source
    /// and the triggering permanent) as it last existed on the battlefield.
    fn selected_counters(&self, what: &ObjectSelector, frame: &Frame) -> Counters {
        let departed = |source: ObjectId| self.object_lki(source).map(|lki| lki.counters.clone());
        let present = |id: PermanentId| {
            self.state.permanents[id]
                .as_ref()
                .map(|permanent| permanent.counters.clone())
        };
        match what {
            ObjectSelector::This => {
                frame
                    .source_ref()
                    .and_then(|source| match self.lookup_current_permanent(source) {
                        Ok(id) => present(id),
                        Err(_) => departed(source),
                    })
            }
            ObjectSelector::Triggering => match frame.env.context {
                Some(Target::Permanent(id)) => self.with_permanent_or_lki(
                    id,
                    |p| p.counters.clone(),
                    |lki| lki.counters.clone(),
                ),
                _ => None,
            },
            other => self
                .selected_permanents(other, frame)
                .first()
                .and_then(|id| present(*id)),
        }
        .unwrap_or_default()
    }

    /// CR 400.7, 713. A departed permanent can become two cards. Each
    /// arrival remains identifiable only until its own next zone change.
    pub(super) fn departure_arrivals(
        &self,
        departed: ObjectId,
    ) -> impl Iterator<Item = ObjectId> + '_ {
        self.object_lki(departed)
            .into_iter()
            .flat_map(|lki| std::iter::once(lki.object).chain(lki.meld_partner))
            .filter_map(|previous| self.state.zones.successor(previous))
            .filter(|arrival| {
                matches!(
                    self.state.zones.zone_of(*arrival),
                    Some(ZoneType::Graveyard | ZoneType::Exile)
                )
            })
    }

    fn live_source_object(&self, source: ObjectId) -> Option<ObjectId> {
        self.state.live(source).filter(|object| {
            self.state
                .permanent_of(*object)
                .is_none_or(|id| !self.is_phased_out(id))
        })
    }

    fn source_objects(&self, frame: &Frame) -> Vec<ObjectId> {
        match frame.source_ref() {
            Some(source) => match self.live_source_object(source) {
                Some(object) => vec![object],
                // CR 702.167a: a source exiled to pay its own cost ("exile
                // this artifact: return this card transformed") is the card
                // now in exile.
                None if frame.env.follows_departure
                    || frame
                        .env
                        .spent
                        .referred_as(How::Exiled)
                        .any(|paid| paid == source) =>
                {
                    self.departure_arrivals(source).collect()
                }
                None => Vec::new(),
            },
            None => frame
                .source()
                .filter(|source| self.spell_on_stack(*source).is_some())
                .into_iter()
                .collect(),
        }
    }

    /// The exact object a chosen target is, when it is a card object.
    pub(crate) fn target_object(&self, target: Target) -> Option<ObjectId> {
        match target {
            Target::Permanent(id) => self.permanent_object(id),
            Target::GraveyardCard(object) | Target::ExiledCard(object) => Some(object),
            Target::StackSpell(object_id) => self.state.live(object_id),
            Target::Player(_) | Target::StackAbility(_) => None,
        }
    }

    fn present_target_object(&self, target: Target) -> Option<ObjectId> {
        self.target_is_present(target)
            .then(|| self.target_object(target))
            .flatten()
    }

    pub(crate) fn source_permanent_id(&self, frame: &Frame) -> Option<PermanentId> {
        frame
            .source_ref()
            .and_then(|source| self.lookup_current_permanent(source).ok())
    }

    /// What an "attached to" instruction names, while it is still there.
    fn attach_hosts(
        &self,
        host: &AttachHost,
        frame: &Frame,
    ) -> smallvec::SmallVec<[AttachmentTarget; 2]> {
        match host {
            AttachHost::Player(selector) => self
                .selected_player(selector, frame)
                .map(AttachmentTarget::of_player)
                .into_iter()
                .collect(),
            AttachHost::Permanent(selector) => self
                .selected_permanents(selector, frame)
                .into_iter()
                .filter_map(|host| self.permanent_object(host).map(AttachmentTarget::Permanent))
                .collect(),
        }
    }

    pub(super) fn can_attach_to(&self, attachment: PermanentId, host: PermanentId) -> bool {
        if attachment == host || self.is_phased_out(attachment) || self.is_phased_out(host) {
            return false;
        }
        let view = self.layer_view(attachment);
        if view.has_subtype("Aura") {
            return self.permanent_object(host).is_some_and(|object| {
                self.aura_can_enchant(attachment, AttachmentTarget::Permanent(object), &view)
            });
        }
        // CR 702.151a: reconfigure lets a creature Equipment attach to another creature.
        (!view.has_subtype("Equipment")
            || ((!view.is_creature() || self.has_reconfigure(attachment))
                && self.layer_view(host).is_creature()))
            && !self.protected_from_permanent(host, attachment)
    }

    pub(super) fn has_reconfigure(&self, permanent: PermanentId) -> bool {
        self.permanent_object(permanent).is_some_and(|object| {
            self.functioning_object_statics(object)
                .any(|ability| matches!(ability, StaticAbility::Reconfigure))
        })
    }

    /// Unattach `permanent`; reconfigure's noncreature state ends with the
    /// attachment (CR 702.151b).
    pub(crate) fn detach_permanent(&mut self, permanent: PermanentId) {
        let Some(state) = self.state.permanents[permanent].as_mut() else {
            return;
        };
        state.attached_to = None;
        let object = state.object;
        self.end_attached_effects(object);
    }

    /// CR 611.2b: effects lasting while `attachment` stays attached end when
    /// it is unattached or moves.
    fn end_attached_effects(&mut self, attachment: ObjectId) {
        self.end_effects(|effect| {
            effect.duration == EffectDuration::WhileAttached
                && (effect.affects_object(attachment) || effect.source_object == Some(attachment))
        });
    }

    /// Returns true when the attachment changes hosts. An attachment already
    /// on this host keeps its timestamp (CR 701.3b).
    pub(crate) fn attach_permanent_to(
        &mut self,
        attachment: PermanentId,
        host: PermanentId,
    ) -> bool {
        let Some(current) = self.state.permanents[attachment].as_ref() else {
            return false;
        };
        let Some(object) = self.permanent_object(host) else {
            return false;
        };
        if current.attached_to == Some(AttachmentTarget::Permanent(object))
            || !self.can_attach_to(attachment, host)
        {
            return false;
        }
        self.attach(attachment, AttachmentTarget::Permanent(object));
        true
    }

    /// Attach the resolving Aura to `player` if it can enchant them.
    fn attach_source_to_player(&mut self, frame: &Frame, player: PlayerId) {
        let Some(aura) = self.source_permanent_id(frame) else {
            return;
        };
        let Some(permanent) = self.state.permanents[aura].as_ref() else {
            return;
        };
        let source = self.targeting_source(permanent.controller, permanent.object);
        let legal = self.state[permanent.object]
            .enchant()
            .is_some_and(|enchant| self.can_enchant_player(player, enchant, &source));
        // CR 701.3b: attaching to the player it already enchants does nothing.
        let host = AttachmentTarget::of_player(player);
        if legal && permanent.attached_to != Some(host) {
            self.attach(aura, host);
        }
    }

    /// CR 702.151b: a reconfigure permanent is no creature while attached.
    pub(super) fn apply_reconfigured_noncreature(&mut self, attachment: PermanentId) {
        let Some(permanent) = self.state.permanents[attachment].as_ref() else {
            return;
        };
        let (object, controller) = (permanent.object, permanent.controller);
        self.apply_continuous(
            Some(object),
            controller,
            [Affected::Object(object)],
            Modification::RemoveTypes(vec![CardType::Creature]),
            EffectDuration::WhileAttached,
        );
    }

    fn attach(&mut self, attachment: PermanentId, host: AttachmentTarget) {
        // CR 702.151b: a reconfigure permanent attached to a creature stops
        // being a creature for as long as it stays attached.
        let reconfigured =
            matches!(host, AttachmentTarget::Permanent(_)) && self.has_reconfigure(attachment);
        if reconfigured {
            self.detach_permanent(attachment);
        } else if let Some(object) = self.permanent_object(attachment) {
            self.end_attached_effects(object);
        }
        if let Some(permanent) = self.state.permanents[attachment].as_mut() {
            permanent.attached_to = Some(host);
            self.renew_permanent_timestamp(attachment);
            if reconfigured {
                self.apply_reconfigured_noncreature(attachment);
            }
            if let AttachmentTarget::Permanent(host_object) = host {
                if let Ok(host) = self.lookup_current_permanent(host_object) {
                    self.emit_permanent_attached(attachment, host);
                }
            }
        }
    }

    fn resolve_copy_exceptions(
        &self,
        exceptions: &[CopyException<EffectValue>],
        frame: &Frame,
    ) -> Vec<CopyException> {
        exceptions
            .iter()
            .map(|exception| exception.map(|value| self.effect_value(value, frame)))
            .collect()
    }

    fn exile_arrival(&self, object: ObjectId) -> Option<ObjectId> {
        self.state
            .zones
            .successor(object)
            .filter(|&id| self.state.zones.zone_of(id) == Some(ZoneType::Exile))
    }

    /// The paying appearance's battlefield LKI (CR 608.2h), the exiled
    /// card an "exile a card" cost made (CR 400.7j), or the paying
    /// appearance while it remains.
    pub(crate) fn paid_appearance(&self, object: ObjectId, how: How) -> Option<ObjectId> {
        if how == How::Discarded {
            return self.state.paid_discard(object);
        }
        if self.object_lki(object).is_some() {
            return Some(object);
        }
        if how == How::Exiled {
            if let Some(exiled) = self.exile_arrival(object) {
                return Some(exiled);
            }
        }
        self.state.live(object)
    }

    /// Bind costs that read the resolving effect's context before offering payment.
    fn bind_resolution_cost(&self, cost: &PaymentCost, frame: &Frame) -> PaymentCost {
        match cost {
            PaymentCost::GenericMana(value) => PaymentCost::Mana(ManaCost::default().with_generic(
                super::cost_modification::generic_amount(self.effect_value(value, frame)),
            )),
            PaymentCost::LifeValue(value) => {
                PaymentCost::Life(self.effect_value(value, frame).max(0) as u32)
            }
            PaymentCost::RemoveCountersValue { from, kind, count } => {
                let count = self
                    .effect_value(count, frame)
                    .clamp(0, i32::from(u16::MAX)) as u16;
                // CR 118.5: a zero-counter cost is still a choice, paying nothing.
                PaymentCost::RemoveCounters {
                    from: from.clone(),
                    kind: Some(*kind),
                    count,
                }
            }
            PaymentCost::ObjectManaCost { of, reduce_generic } => self
                .select_one_or_lki(of, frame)
                .and_then(|object| self.copiable_values_or_lki(object))
                .and_then(|values| values.definition.printed.mana_cost.clone())
                .map(|cost| object_mana_payment(cost, *reduce_generic))
                // CR 118.6: an absent mana cost is unpayable.
                .unwrap_or_else(|| PaymentCost::AnyOf(Vec::new())),
            PaymentCost::All(parts) => PaymentCost::All(
                parts
                    .iter()
                    .map(|part| self.bind_resolution_cost(part, frame))
                    .collect(),
            ),
            PaymentCost::AnyOf(parts) => PaymentCost::AnyOf(
                parts
                    .iter()
                    .map(|part| self.bind_resolution_cost(part, frame))
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    /// Read the current form or the exact appearance's final values (CR 608.2h).
    fn copiable_values_or_lki(&self, copied: ObjectId) -> Option<CopiableValues> {
        let content = default_content_pack();
        if self.state.object(copied).is_ok() {
            Some(self.copiable_values(copied))
        } else {
            self.object_lki(copied)
                .map(|lki| content.departed_copiable_values(lki))
        }
    }

    #[cfg(test)]
    pub(crate) fn test_target_is_legal(
        &self,
        target: Target,
        spec: &TargetSpec,
        controller: PlayerId,
    ) -> bool {
        self.target_is_legal(
            target,
            spec,
            &TargetingSource {
                controller,
                colors: 0,
                types: 0,
                subtypes: SubtypeSet::default(),
                source_is_spell: false,
                from_ability: false,
            },
            Asker::Rules,
        )
    }

    /// The caller has established battlefield presence and phasing.
    fn permanent_target_is_legal(
        &self,
        id: PermanentId,
        clause: &ObjectClause,
        source: &TargetingSource,
        asker: Asker<'_>,
        board: &LayerBoard,
    ) -> bool {
        let controller = source.controller;
        let Some(permanent) = self.state.permanents[id].as_ref() else {
            return false;
        };
        // CR 702.11b applies regardless of target wording, including
        // when rechecking already selected targets (CR 608.2b).
        let view = board.view(id);
        let opposing = permanent.controller != controller;
        let ignores_hexproof = || {
            board.has_feature(BoardFeature::IgnoreHexproof)
                && self.has_functioning_static_on_board(board, Some(controller), |source, ability| {
                    matches!(ability, StaticAbility::IgnoreHexproof(predicate)
                        if self.permanent_matches_predicate_on_board(id, predicate, Asker::Source(source.object), board))
                })
        };
        let disallowed = view.keywords.has(Keyword::Shroud)
            || self.player_permanent_shielded_from_spell(permanent.controller, id, source, board)
            || (opposing && view.keywords.has(Keyword::Hexproof) && !ignores_hexproof())
            || view.static_abilities.iter().any(|ability| match ability {
                StaticAbility::HexproofFrom(q) => {
                    opposing && source.matches(*q) && !ignores_hexproof()
                }
                StaticAbility::AbilitiesCantTarget(q) => {
                    opposing && source.from_ability && source.matches(*q)
                }
                StaticAbility::CantBeTargetedBy {
                    quality,
                    opponents_only,
                    spells_only,
                    permanents: None,
                } => {
                    (!*opponents_only || opposing)
                        && !(*spells_only && source.from_ability)
                        && source.is_warded_off_by(
                            &StaticAbility::Protection(*quality),
                            permanent.controller,
                        )
                }
                _ => source.is_warded_off_by(ability, permanent.controller),
            });
        !disallowed && self.permanent_matches_clause_on_board(id, clause, controller, asker, board)
    }

    /// A single unrestricted spell clause can stop at the first legal target.
    /// Leave card identity exclusions and live stack objects to announcement.
    pub(super) fn simple_spell_target_available(
        &self,
        controller: PlayerId,
        object: ObjectId,
        face: &PrintedCharacteristics,
        spec: &TargetSpec,
    ) -> Option<bool> {
        if spec.exiled_with_source
            || spec.accepts_zone(ZoneType::Graveyard)
            || spec.accepts_zone(ZoneType::Exile)
            || (!self.state.stack_objects.is_empty()
                && (spec.accepts_zone(ZoneType::Stack) || spec.accepts_abilities()))
        {
            return None;
        }
        let battlefield = spec.accepts_zone(ZoneType::Battlefield);
        if !battlefield && !spec.accepts_players() {
            return Some(false);
        }
        let source = self.spell_targeting_source(controller, face);
        let asker = Asker::Linked(self.linked_with(object, None));
        if spec.accepts_players()
            && [PlayerId(0), PlayerId(1)]
                .into_iter()
                .any(|player| self.target_is_legal(Target::Player(player), spec, &source, asker))
        {
            return Some(true);
        }
        Some(
            battlefield
                && self.with_layer_board(|board| {
                    spec.objects.battlefield_seats(controller).any(|seat| {
                        self.iter_battlefield_permanents(seat).any(|id| {
                            self.permanent_target_is_legal(id, &spec.objects, &source, asker, board)
                        })
                    })
                }),
        )
    }

    /// Check whether a target is (still) legal for a given TargetSpec, from
    /// the perspective of `controller` ("you").
    pub(crate) fn target_is_legal(
        &self,
        target: Target,
        spec: &TargetSpec,
        source: &TargetingSource,
        asker: Asker<'_>,
    ) -> bool {
        let controller = source.controller;
        match target {
            Target::Permanent(id) => {
                let Some(clause) = spec.permanent_clause() else {
                    return false;
                };
                let Some(permanent) = self.state.permanents.get(id.0).and_then(|p| p.as_ref())
                else {
                    return false;
                };
                self.state.zones.zone_of(permanent.object) == Some(ZoneType::Battlefield)
                    && !self.is_phased_out(id)
                    && self.with_layer_board(|board| {
                        self.permanent_target_is_legal(id, clause, source, asker, board)
                    })
            }
            // A protected player can't be targeted by a matching source,
            // their own included unless the quality is opponents (CR 702.16b).
            Target::Player(player)
                if self.player_protected_from(player, source)
                    || (player != controller
                        && (self.player_has(player, &Modification::Hexproof)
                            || self.player_hexproof_from(player, source))) =>
            {
                false
            }
            Target::Player(player) => spec.matches_player(controller, player),
            Target::StackSpell(object) => self.spell_on_stack(object).is_some_and(|spell| {
                // A hand belongs to the card's owner (CR 400.3).
                let cast_from_owners_hand = spell.cast_from == Some(ZoneType::Hand);
                spec.targets_permanent.as_deref().is_none_or(|clause| {
                    self.with_layer_board(|board| {
                        spell.answers.chosen.iter().any(|target| match *target {
                            Target::Permanent(id) => {
                                self.state
                                    .permanents
                                    .get(id.0)
                                    .is_some_and(|slot| slot.is_some())
                                    && self.permanent_matches_clause_on_board(
                                        id, clause, controller, asker, board,
                                    )
                            }
                            _ => false,
                        })
                    })
                }) && spec.targets_player.is_none_or(|actor| {
                    spell.answers.chosen.iter().any(|target| {
                        matches!(*target, Target::Player(p) if actor.includes(controller, p))
                    })
                }) && spec
                    .spell_predicates(
                        controller,
                        spell.controller,
                        self.state[object].owner,
                        spell.answers.chosen.len(),
                        Some(cast_from_owners_hand),
                    )
                    .any(|predicate| {
                        predicate.is_default()
                            || self.object_matches_predicate(object, predicate, asker)
                    })
            }),
            Target::StackAbility(_) => self.stack_index_of(target).is_some_and(|index| {
                let ability = &self.state.stack_objects[index];
                let source = ability.source_object();
                ability.ability_kind().is_some_and(|kind| {
                    spec.admits_ability(
                        controller,
                        ability.controller(),
                        kind,
                        matches!(ability, StackObject::ActivatedAbility(a) if a.loyalty_change.is_some()),
                        ability.targets().len(),
                    ) && spec
                        .abilities
                        .as_ref()
                        .and_then(|ability| ability.source.as_deref())
                        // The CR 702.179d speed trigger has no source object, so
                        // only a source-restricted spec rejects it.
                        .is_none_or(|predicate| {
                            source.is_some_and(|source| {
                                self.recorded_object_matches_predicate(source, predicate, asker)
                            })
                        })
                })
            }),
            Target::GraveyardCard(object) => {
                self.matches_graveyard_card(object, spec, controller, asker)
            }
            // Face-down exile is hidden information, never a public target.
            Target::ExiledCard(object) => {
                self.state.card_of(object).is_some()
                    && self.state.zones.zone_of(object) == Some(ZoneType::Exile)
                    && !self.is_face_down_in_exile(object)
                    && (!spec.exiled_with_source
                        || asker
                            .linked_source(self)
                            .is_some_and(|linked| self.exiled_with(linked, object)))
                    && spec
                        .exile_predicates(controller, self.state[object].owner)
                        .any(|predicate| {
                            predicate.is_default()
                                || self.object_matches_predicate(object, predicate, asker)
                        })
            }
        }
    }

    pub(super) fn targets_for_characteristics<'a>(
        &'a self,
        requirement: impl Into<BoundClause<'a>>,
        source: Option<AbilitySource>,
        linked_set: Option<AbilitySet>,
        targeting: TargetingSource,
        x: i32,
        spent: &'a PaymentReceipt,
        follows_departure: bool,
        trigger_context: Option<Target>,
        triggering_player: Option<PlayerId>,
    ) -> impl Iterator<Item = Target> + 'a {
        let requirement = requirement.into();
        let linked = source.map(|source| self.linked_with(source.object(), linked_set));
        let mut fits = self.target_clause_filter(
            requirement,
            targeting,
            source,
            x,
            spent,
            follows_departure,
            trigger_context,
            triggering_player,
            &[],
        );
        let target_lookups = TargetLookups::default();
        self.target_candidates(requirement.spec, targeting.controller, linked)
            .filter(move |target| {
                let asker = linked.as_ref().map_or(Asker::Rules, |source| {
                    Asker::TargetList(source, &target_lookups)
                });
                fits(target, asker)
            })
    }

    /// Check a single target against the current board, including at resolution (CR 608.2b).
    pub(crate) fn target_fits_clause<'a>(
        &self,
        target: Target,
        requirement: impl Into<BoundClause<'a>>,
        targeting: &TargetingSource,
        source: Option<AbilitySource>,
        linked_set: Option<AbilitySet>,
        x: i32,
        spent: &PaymentReceipt,
        follows_departure: bool,
        trigger_context: Option<Target>,
        triggering_player: Option<PlayerId>,
        remembered: &[crate::state::binding::ObjectBinding],
    ) -> bool {
        let asker = source.map_or(Asker::Rules, |source| {
            Asker::Linked(self.linked_with(source.object(), linked_set))
        });
        self.target_clause_filter(
            requirement.into(),
            *targeting,
            source,
            x,
            spent,
            follows_departure,
            trigger_context,
            triggering_player,
            remembered,
        )(&target, asker)
    }

    pub(super) fn target_fits_pending_spell_clause<'a>(
        &self,
        target: Target,
        requirement: impl Into<BoundClause<'a>>,
        targeting: &TargetingSource,
        face: &PrintedCharacteristics,
        x: i32,
    ) -> bool {
        self.target_clause_filter(
            requirement.into(),
            *targeting,
            None,
            x,
            PaymentReceipt::none(),
            false,
            None,
            None,
            &[],
        )(&target, Asker::PendingSpell(face))
    }

    fn target_clause_filter<'a>(
        &'a self,
        requirement: BoundClause<'a>,
        targeting: TargetingSource,
        source: Option<AbilitySource>,
        x: i32,
        spent: &'a PaymentReceipt,
        follows_departure: bool,
        trigger_context: Option<Target>,
        triggering_player: Option<PlayerId>,
        remembered: &'a [crate::state::binding::ObjectBinding],
    ) -> impl FnMut(&Target, Asker<'_>) -> bool + 'a {
        // Every candidate sees the same board. A later target choice or resolution
        // creates its own filter and reads the limit from that position.
        let mut mana_value_limit = None;
        let announcement = move || {
            Frame::from_env(
                FrameEnv {
                    spent: spent.clone(),
                    context: trigger_context,
                    triggering_player,
                    source_identity: source,
                    x,
                    follows_departure,
                    ..FrameEnv::new(targeting.controller)
                },
                Vec::new(),
            )
        };
        let mut candidate = requirement.condition().map(|condition| {
            let mut frame = Box::new(announcement());
            frame.targets.slots.reserve(1);
            (condition, frame)
        });
        move |&target, asker| {
            if !self.target_is_legal(target, requirement.spec, &targeting, asker)
                || (requirement.another()
                    && source.is_some_and(|source| {
                        self.target_is_source(target, source, follows_departure)
                    }))
            {
                return false;
            }
            if triggering_player.is_none()
                && requirement.chooser() == crate::state::ability::TargetChooser::TriggeringPlayer
            {
                return false;
            }
            if let Some((condition, frame)) = &mut candidate {
                if !matches!(target, Target::Player(_)) {
                    return false;
                }
                frame.targets.slots.clear();
                frame.targets.slots.push(ResolutionTarget {
                    target,
                    clause: ClauseId::default(),
                    legal: true,
                    division: 0,
                });
                if !self.check_condition(condition, targeting.controller, Some(frame)) {
                    return false;
                }
            }
            if requirement.relation() == Some(crate::state::ability::TargetRelation::OtherThanHost)
                && self.target_is_sources_host(target, source)
            {
                return false;
            }
            if requirement.relation()
                == Some(crate::state::ability::TargetRelation::OtherThanTargeted)
                && self
                    .target_object(target)
                    .is_some_and(|object| remembered.iter().any(|b| b.object == object))
            {
                return false;
            }
            if requirement.relation()
                == Some(crate::state::ability::TargetRelation::OtherThanTriggering)
                && self.target_is_triggering(target, trigger_context)
            {
                return false;
            }
            if requirement.max_mana_value().is_some() || requirement.exact_mana_value().is_some() {
                let mana_value = match target {
                    Target::Permanent(_)
                    | Target::StackSpell(_)
                    | Target::GraveyardCard(_)
                    | Target::ExiledCard(_) => self.target_mana_value(target),
                    Target::Player(_) | Target::StackAbility(_) => return false,
                };
                let (max, exact) = mana_value_limit.get_or_insert_with(|| {
                    let frame = announcement();
                    let read = |bound: Option<&EffectValue>| {
                        bound.map(|value| self.effect_value_in(value, &frame, None, asker))
                    };
                    (
                        read(requirement.max_mana_value()),
                        read(requirement.exact_mana_value()),
                    )
                });
                let mana_value = i64::from(mana_value);
                return max.is_none_or(|max| mana_value <= i64::from(max))
                    && exact.is_none_or(|exact| mana_value == i64::from(exact));
            }
            true
        }
    }

    /// Whether `target` is the permanent `source` is, or was last, attached to.
    fn target_is_sources_host(&self, target: Target, source: Option<AbilitySource>) -> bool {
        let (Target::Permanent(target), Some(source)) = (target, source) else {
            return false;
        };
        self.attachment_of(source.object())
            .flatten()
            .is_some_and(|host| self.permanent_object(target) == Some(host))
    }

    /// Whether `target` is the triggering object or the card it became after
    /// leaving (CR 400.7, 603.3d).
    fn target_is_triggering(&self, target: Target, context: Option<Target>) -> bool {
        let Some(context) = context else {
            return false;
        };
        let triggering = match context {
            Target::Permanent(id) => self
                .permanent_object(id)
                .or_else(|| self.departed_permanent_lki(id).map(|lki| lki.object)),
            other => self.target_object(other),
        };
        let (Some(triggering), Some(object)) = (triggering, self.target_object(target)) else {
            return false;
        };
        triggering == object || self.departure_arrivals(triggering).any(|a| a == object)
    }

    fn target_is_source(
        &self,
        target: Target,
        source: AbilitySource,
        follows_departure: bool,
    ) -> bool {
        match target {
            Target::Permanent(id) => self.permanent_object(id) == Some(source.object()),
            Target::ExiledCard(card) => card == source.object(),
            Target::GraveyardCard(card) => {
                card == source.object()
                    || follows_departure
                        && source.reference().is_some_and(|object| {
                            self.departure_arrivals(object)
                                .any(|arrival| arrival == card)
                        })
            }
            _ => false,
        }
    }

    /// Battlefield matches in seat order, without targeting restrictions.
    pub(super) fn clause_permanents(
        &self,
        clause: &ObjectClause,
        controller: PlayerId,
        asker: Asker<'_>,
    ) -> Vec<PermanentId> {
        self.with_layer_board(|board| {
            clause
                .battlefield_seats(controller)
                .flat_map(|seat| self.iter_battlefield_permanents(seat))
                .filter(|&id| {
                    self.permanent_matches_clause_on_board(id, clause, controller, asker, board)
                })
                .collect()
        })
    }

    /// Match a permanent without targeting restrictions (e.g. CR 704.5m).
    pub(crate) fn permanent_matches_clause(
        &self,
        id: PermanentId,
        clause: &ObjectClause,
        controller: PlayerId,
        asker: Asker<'_>,
    ) -> bool {
        self.with_layer_board(|board| {
            self.permanent_matches_clause_on_board(id, clause, controller, asker, board)
        })
    }

    pub(super) fn permanent_matches_clause_on_board(
        &self,
        id: PermanentId,
        clause: &ObjectClause,
        controller: PlayerId,
        asker: Asker<'_>,
        board: &LayerBoard,
    ) -> bool {
        let Some(permanent) = self.state.permanents[id].as_ref() else {
            return false;
        };
        clause
            .permanent_predicates(
                controller,
                permanent.controller,
                self.state[permanent.object].owner,
            )
            .any(|predicate| {
                if predicate.only_card_types() {
                    predicate.matches_card_types(board.view(id).types.types)
                } else {
                    self.permanent_matches_predicate_on_board(id, predicate, asker, board)
                }
            })
    }

    /// The object's mana value: a transformed permanent's front face
    /// (CR 712.6d), a melded permanent's two cards together (CR 713.5c), 0
    /// face down (CR 708.2), and a spell on the stack counts its announced X
    /// (CR 202.3e). A departed appearance keeps its own mana value (CR 608.2h).
    pub(crate) fn object_mana_value(&self, object: ObjectId) -> u8 {
        if let Some(second) = self.state.zones.melded_card(object) {
            let first = self.state.card_of(object).expect("melded primary card");
            return self.meld_mana_value(first, second);
        }
        // A layer-1 copy shows the copied printing with no transforming
        // faces, so its cost is the copied mana cost. Reading it in place
        // avoids materializing the copiable object on this hot path.
        let Ok(appearance) = self.state.object(object) else {
            // Quiet removal can leave a departed token as its slot's latest generation.
            if let Some(lki) = self.object_lki(object) {
                return lki.battlefield.mana_value;
            }
            if let Some(spell) = self.state.spell_lki.get(&object) {
                return spell.mana_value;
            }
            if self.state.zones.is_latest(object) {
                return self.state.entry_object(object).mana_value_with_x(0);
            }
            return self
                .state
                .objects
                .retained_base(object)
                .and_then(|(_, printed)| printed.mana_cost.as_ref())
                .map_or(0, |cost| cost.mana_value);
        };
        let cost = match self.state.effects.copy_on(object) {
            Some((values, _)) => values.definition.printed.mana_cost.as_ref(),
            None => appearance.mana_value_cost(),
        };
        debug_assert_eq!(cost, self.copiable_object(object).mana_value_cost());
        let Some(cost) = cost else {
            return 0;
        };
        if cost.x == 0 {
            return cost.mana_value;
        }
        let x = self.spell_on_stack(object).map_or(0, |spell| spell.x);
        cost.mana_value_at(x)
    }
}

#[cfg(test)]
#[path = "resolution_tests.rs"]
mod resolution_tests;

impl Game {
    /// Read `ManaSpentToCast`/`ColorsSpentToCast` from a spell's payment.
    pub(super) fn spent_to_cast(
        &self,
        spent: &crate::state::payment::PaymentReceipt,
        value: &EffectValue,
        asker: Asker<'_>,
    ) -> i32 {
        match value {
            EffectValue::ManaSpentToCast {
                color: None,
                from: None,
            } => i32::from(spent.total()),
            EffectValue::ManaSpentToCast { color, from } => spent
                .mana()
                .iter()
                .filter(|unit| color.is_none_or(|color| unit.color == color as u8))
                .filter(|unit| {
                    from.as_deref().is_none_or(|predicate| {
                        unit.source.is_some_and(|origin| {
                            self.recorded_object_matches_predicate(origin.object, predicate, asker)
                        })
                    })
                })
                .count() as i32,
            _ => i32::from(spent.colors()),
        }
    }

    /// CR 603.4, 400.7d: without a frame (an intervening "if" or a static),
    /// read what was spent on the spell the source permanent came from. A
    /// copy of a spell was never paid for (CR 707.10), so it spent nothing.
    pub(super) fn source_spent_to_cast(&self, source: ObjectId, value: &EffectValue) -> i32 {
        let none = crate::state::payment::PaymentReceipt::default();
        let spent = self
            .state
            .spell_entry(source)
            .map_or(&none, |entry| entry.payment.as_ref().unwrap_or(&none));
        self.spent_to_cast(spent, value, Asker::Source(source))
    }
}
