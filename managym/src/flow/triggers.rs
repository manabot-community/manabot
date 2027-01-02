// triggers.rs
// Triggered ability processing: event handling, trigger matching, and target selection.

use super::history_reads::PlayerHistoryFact;
use super::modes::ModeSelection;
use crate::flow::decision::Frame;
use crate::state::ability::Modes;
use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
};

use crate::{
    agent::action::{Action, ActionSpace, ActionSpaceKind, AgentError},
    cards::content_pack::default_content_pack,
    flow::{
        combat::AttackTarget,
        event::{
            BlockerStatus, CombatPlayerHit, DamageTarget, DamagedPermanent, EventKind, ExiledMove,
            GameEvent,
        },
        functioning_abilities::{trigger_functions_in_hand, StaticSource},
        game::{Game, GameState},
        presentation::{FactId, MoveEnd},
        statics::{Asker, BoardFeature, Characteristics, LayerBoard},
        targeting::TargetStep,
        trigger::{
            DelayedTrigger, DelayedTriggerEvent, PendingTrigger, TriggerId, TriggerPlacement,
        },
        turn::{Bending, StepKind},
    },
    state::{
        ability::{
            effect_target_clauses, AbilityKey, AbilitySet, Actor, AttackSize, AttackedKind,
            ContextMask, DamageRecipientFilter, DelayedFrequency, Effect, EffectiveTrigger,
            GrantKey, HistoryTurn, InlineTrigger, IntrinsicRule, KeywordAction,
            LinkedAbilitySource, Per, Program, SpellTargetFilter, SpellTargetQuantifier,
            TargetSpec, TriggerCarrier, TriggerCondition, TriggerRule, TriggerSubject,
            TriggeredAbility, TurnStep,
        },
        binding::ObjectBinding,
        bound_program::BoundProgram,
        card::{CardDefId, CardType, PrintedCharacteristics, StaticAbility, StaticScope},
        game_object::{
            AbilitySource, ObjectId, ObjectKind, PermanentId, PermanentLki, PlayerId, Target,
            Timestamp,
        },
        permanent::CounterKind,
        stack_object::{Departed, StackObject, TriggeredAbilityOnStack},
        zone::ZoneType,
    },
};

/// One occurrence of a matched triggered ability, before it waits to be
/// placed: a printed ability by index, or a granted one's effects.
#[derive(Clone)]
struct FiredTrigger<'a> {
    cause: Option<FactId>,
    context: Option<Target>,
    remembered: Vec<ObjectBinding>,
    player: Option<PlayerId>,
    amount: i32,
    /// CR 603.2: "triggers only [n time(s)] each turn".
    limit: Option<u8>,
    /// CR 603.2h: "This ability triggers only once."
    once: bool,
    follows_departure: bool,
    source: &'a TriggerSourceSnapshot,
    ability: TriggerAbility,
    reads_cast_origin: bool,
}

/// One occurrence of a matched delayed trigger, before it is enqueued.
struct FiredDelayedTrigger {
    cause: Option<FactId>,
    trigger: DelayedTrigger,
    context: Option<Target>,
    remembered: Vec<ObjectBinding>,
    player: Option<PlayerId>,
    amount: i32,
    follows_departure: bool,
}

/// A slot in the source's printed abilities or its ordered list of grants.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum TriggerAbility {
    Printed(usize),
    Granted(usize),
}

impl TriggerAbility {
    fn key(self, source: &TriggerSourceSnapshot) -> AbilityKey {
        match self {
            Self::Printed(index) => AbilityKey::printed(source.object, source.definition, index),
            Self::Granted(position) => AbilityKey::for_trigger(
                source.object,
                source.definition,
                &source.granted_abilities()[position],
            ),
        }
    }

    fn pending(self, id: TriggerId, source: &TriggerSourceSnapshot) -> PendingTrigger {
        let identity = AbilitySource::exact(source.object);
        match self {
            Self::Printed(index) => PendingTrigger::new(id, source.controller, identity, index),
            Self::Granted(position) => {
                let trigger = &source.granted_abilities()[position];
                let mut pending =
                    PendingTrigger::new(id, source.controller, identity, trigger.slot);
                pending.inline = Some(Arc::new(InlineTrigger {
                    event: TriggerCarrier::Condition(trigger.ability.condition.clone()),
                    body: trigger.ability.trigger_rule().shown(None),
                }));
                pending.inherited_from = trigger.inherited_from;
                pending.acquired = trigger.acquired.map(|grant| grant.key);
                pending.program = trigger.program;
                pending
            }
        }
    }
}

fn trigger_abilities<'a>(
    printed: &'a [TriggeredAbility],
    granted: &'a [EffectiveTrigger],
) -> impl Iterator<Item = (TriggerAbility, &'a TriggeredAbility)> {
    printed
        .iter()
        .enumerate()
        .map(|(index, ability)| (TriggerAbility::Printed(index), ability))
        .chain(
            granted
                .iter()
                .enumerate()
                .map(|(position, grant)| (TriggerAbility::Granted(position), &grant.ability)),
        )
}

/// Per-entry filters peeled from wrappers (`FromZone`, `WasCreated`) when
/// matching a `Simultaneous` batch event.
#[derive(Clone, Copy, Default)]
struct BatchEntryFilter {
    from: Option<ZoneType>,
    /// Whose zone the entry came from; restricts `from`.
    from_owner: Actor,
    was_created: bool,
    was_cast: bool,
    entered_or_cast_from: Option<ZoneType>,
}

impl BatchEntryFilter {
    fn combine(self, inner: Self) -> Option<Self> {
        if matches!((self.from, inner.from), (Some(a), Some(b)) if a != b) {
            return None;
        }
        Some(Self {
            from: self.from.or(inner.from),
            from_owner: if self.from_owner.is_any() {
                inner.from_owner
            } else {
                self.from_owner
            },
            was_created: self.was_created || inner.was_created,
            was_cast: self.was_cast || inner.was_cast,
            entered_or_cast_from: self.entered_or_cast_from.or(inner.entered_or_cast_from),
        })
    }
}

/// The object whose trigger is matched against an event: its controller,
/// whether it was present for the event, the ability set for linked exile
/// (CR 607.5), and any objects a delayed trigger captured (CR 603.7c).
#[derive(Clone, Copy)]
struct TriggerOwner<'a> {
    object: ObjectId,
    controller: PlayerId,
    present: bool,
    set: Option<AbilitySet>,
    entry_filter: BatchEntryFilter,
    remembered: &'a [ObjectBinding],
}

impl TriggerOwner<'_> {
    /// CR 603.7c, 400.7: a capture names an appearance, even after it departs.
    fn remembers(self, object: ObjectId) -> bool {
        self.remembered
            .iter()
            .any(|binding| binding.object == object)
    }
}

/// Shared only while matching one event or one simultaneous damage batch.
#[derive(Default)]
struct TriggerMatches {
    training_attackers: Option<BTreeSet<PermanentId>>,
    damage: Option<HashMap<(ObjectId, PlayerId), Vec<DamageMatch>>>,
}

struct DamageMatch {
    condition: TriggerCondition,
    remembered: Vec<ObjectBinding>,
    first: Option<usize>,
}

impl TriggerMatches {
    /// Identical printed and granted leaves can share a recipient, but each
    /// still emits its own occurrence. A delayed trigger can bind different
    /// remembered objects even with the same source and condition.
    fn first_damage(
        &mut self,
        owner: TriggerOwner<'_>,
        condition: &TriggerCondition,
        find: impl FnOnce() -> Option<usize>,
    ) -> Option<usize> {
        let entries = self
            .damage
            .get_or_insert_with(HashMap::new)
            .entry((owner.object, owner.controller))
            .or_default();
        if let Some(found) = entries
            .iter()
            .find(|entry| entry.condition == *condition && entry.remembered == owner.remembered)
        {
            return found.first;
        }
        let first = find();
        entries.push(DamageMatch {
            condition: condition.clone(),
            remembered: owner.remembered.to_vec(),
            first,
        });
        first
    }
}

/// The event member bound by a per-object ability, or the matching members
/// of a batch event ("one or more"): attackers, or moved cards.
#[derive(Clone)]
enum TriggerMember {
    Event,
    Combatant(PermanentId),
    /// A declared attacker of an exactly-sized attack, with the others
    /// declared beside it ("that creature" of "if you attacked with exactly
    /// one other creature", CR 508.1). A creature put onto the battlefield
    /// attacking later was never declared (CR 508.4).
    AttackerWith(PermanentId, Vec<PermanentId>),
    AttackBatch(Vec<PermanentId>),
    Cards(Vec<ObjectId>),
    CombatHit(CombatPlayerHit),
    CombatTotal(ObjectId, u32),
    /// The matching damage of one simultaneous damage event, summed.
    DamageTotal(i32),
}

/// A live battlefield source's layered abilities.
#[derive(Clone)]
struct LiveTriggers {
    view: Arc<Characteristics>,
    /// Where the abilities it didn't print start in the view's list.
    granted_from: usize,
}

/// An event-time source. One captured before a possible departure carries
/// last-known facts (CR 603.6c, 704.3); one read from the current board
/// carries its live abilities until a trigger fires.
#[derive(Clone, serde::Serialize)]
pub(crate) struct TriggerSourceSnapshot {
    #[serde(rename = "card")]
    pub(crate) object: ObjectId,
    controller: PlayerId,
    #[serde(skip)]
    definition: CardDefId,
    /// Event kinds from the index on the board where this source was captured.
    #[serde(skip)]
    lookback: LookbackKinds,
    pub(crate) lki: Option<Arc<PermanentLki>>,
    #[serde(skip)]
    live: Option<LiveTriggers>,
    /// A card discarded from hand: only its abilities that function in a
    /// hand see the discard (CR 113.6m, 603.10a).
    #[serde(skip)]
    discarded: bool,
    /// Extra occurrences of the source's triggers, counted on the board the
    /// snapshot was taken from when that board is gone by the time the
    /// triggers fire (CR 603.2d, 603.10a). `None`: the current board answers.
    #[serde(skip)]
    additional_triggers: Option<AdditionalTriggerCounts>,
    /// Covering "enters or leaves" statics on the board before the event, for
    /// a source that departs in it, since the live board no longer covers a
    /// departed source (CR 603.2d, 603.10a). `None`: the current board answers.
    #[serde(skip)]
    transition_grantors: Option<Arc<[TransitionGrantor]>>,
}

/// A "triggers an additional time" static captured with its grantor.
#[derive(Clone)]
pub(crate) struct TransitionGrantor {
    grantor: super::functioning_abilities::StaticSource,
    additional: crate::state::card::AdditionalTriggers,
}

/// Only these four index bits survive in the pre-move snapshot (CR 603.10a).
#[derive(Clone, Copy)]
struct LookbackKinds(u8);

impl LookbackKinds {
    const MOVE: u8 = 1;
    const BATCH: u8 = 2;
    const SACRIFICE: u8 = 4;
    const DEATH: u8 = 8;
    const ALL: Self = Self(Self::MOVE | Self::BATCH | Self::SACRIFICE | Self::DEATH);

    fn watches(self, mask: u8) -> bool {
        self.0 & mask != 0
    }
}

impl From<EventMask> for LookbackKinds {
    fn from(mask: EventMask) -> Self {
        Self(
            (u8::from(mask.contains(EventKind::CardMoved)) * Self::MOVE)
                | (u8::from(mask.contains(EventKind::Simultaneous)) * Self::BATCH)
                | (u8::from(mask.contains(EventKind::PermanentSacrificed)) * Self::SACRIFICE)
                | (u8::from(mask.contains(EventKind::DeathBatch)) * Self::DEATH),
        )
    }
}

/// CR 603.6c, 603.10a. A host and several attachments can all watch the
/// same departure. Record how many ordinary observers precede each listener.
#[derive(Default)]
struct DepartureSources<'a> {
    observers: Vec<&'a TriggerSourceSnapshot>,
    exact: HashMap<ObjectId, smallvec::SmallVec<[(usize, &'a TriggerSourceSnapshot); 1]>>,
}

impl<'a> DepartureSources<'a> {
    fn new(game: &Game, before: &'a [TriggerSourceSnapshot]) -> Self {
        let mut sources = Self::default();
        for source in before {
            if !source
                .lookback
                .watches(LookbackKinds::MOVE | LookbackKinds::BATCH)
            {
                continue;
            }
            let object = match game.exact_departure_subject(source) {
                Some(TriggerSubject::This) => source.object,
                Some(TriggerSubject::Attached) => {
                    // A later SBA pass may see an Aura after its host has left.
                    let Some(host) = source
                        .lki
                        .as_ref()
                        .and_then(|lki| lki.attached_to?.object())
                    else {
                        continue;
                    };
                    host
                }
                _ => {
                    sources.observers.push(source);
                    continue;
                }
            };
            sources
                .exact
                .entry(object)
                .or_default()
                .push((sources.observers.len(), source));
        }
        sources
    }

    fn matching(&self, event: &GameEvent) -> impl Iterator<Item = &'a TriggerSourceSnapshot> + '_ {
        let mut exact = event
            .departed_object()
            .and_then(|id| self.exact.get(&id))
            .map_or(&[][..], |listeners| listeners.as_slice())
            .iter()
            .peekable();
        let mut position = 0;
        let kind = if matches!(event, GameEvent::Simultaneous { .. }) {
            LookbackKinds::BATCH
        } else {
            LookbackKinds::MOVE
        };
        std::iter::from_fn(move || {
            if let Some(&(_, source)) = exact.next_if(|(at, _)| *at == position) {
                return Some(source);
            }
            let source = self.observers.get(position)?;
            position += 1;
            Some(*source)
        })
        .filter(move |source| source.lookback.watches(kind))
    }
}

enum Lookback<'a, 'snapshot> {
    Departure(&'a DepartureSources<'snapshot>),
    Control(&'a [TriggerSourceSnapshot]),
}

/// Extra occurrences of a source's triggers: every cause, plus those only a
/// creature dying or attacking, or a life gain, adds (CR 603.2d). Every
/// captured source carries one, so the counts stay narrow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct AdditionalTriggerCounts {
    any: u16,
    on_creature_dies: u16,
    on_creature_attacks: u16,
    on_life_gain: u16,
}

impl AdditionalTriggerCounts {
    pub(crate) fn for_event(
        self,
        creature_dies: bool,
        creature_attacks: bool,
        life_gain: bool,
    ) -> usize {
        let mut times = usize::from(self.any);
        if creature_dies {
            times += usize::from(self.on_creature_dies);
        }
        if creature_attacks {
            times += usize::from(self.on_creature_attacks);
        }
        if life_gain {
            times += usize::from(self.on_life_gain);
        }
        times
    }
}

fn for_each_attack_match(
    per: Per,
    matching: impl Iterator<Item = PermanentId>,
    mut emit: impl FnMut(TriggerMember),
) {
    match per {
        Per::Object => {
            for id in matching {
                emit(TriggerMember::Combatant(id));
            }
        }
        Per::Batch => {
            let matching: Vec<_> = matching.collect();
            if !matching.is_empty() {
                emit(TriggerMember::AttackBatch(matching));
            }
        }
    }
}

/// Whether `event` declares creatures as attackers (CR 508.1m). A creature
/// put onto the battlefield attacking never "attacks" (CR 508.4). A batch
/// holding the declaration also holds its taps, which attacking does not
/// cause (CR 508.1f), so batch watchers are never doubled.
fn is_creature_attacking_event(event: &GameEvent) -> bool {
    matches!(event, GameEvent::AttackersDeclared { attackers, .. } if !attackers.is_empty())
}

/// Whether `event` is `player` gaining life. A covered source shares the
/// doubler's "you", so another player's gain never counts.
fn is_life_gain_by(event: &GameEvent, player: PlayerId) -> bool {
    matches!(event, GameEvent::LifeChanged { player: gainer, gain_ordinal: 1.., .. } if *gainer == player)
}

impl TriggerSourceSnapshot {
    fn granted_abilities(&self) -> &[EffectiveTrigger] {
        match (&self.lki, &self.live) {
            (Some(lki), _) => &lki.granted_abilities,
            (None, Some(live)) => live
                .view
                .triggered_abilities
                .get(live.granted_from..)
                .unwrap_or_default(),
            (None, None) => &[],
        }
    }

    fn printed_abilities<'a>(&self, face: &'a PrintedCharacteristics) -> &'a [TriggeredAbility] {
        match (&self.lki, &self.live) {
            (Some(lki), _) => lki.printed_triggers(face),
            (None, Some(live)) => live.view.printed_triggers(face),
            (None, None) => &face.abilities,
        }
    }

    /// The facts a fired trigger keeps about its source.
    fn fired_lki(&self, game: &Game) -> Option<Arc<PermanentLki>> {
        if self.live.is_some() {
            return game.snapshot_current_permanent(self.object).map(Arc::new);
        }
        self.lki.clone()
    }
}

impl From<PermanentLki> for TriggerSourceSnapshot {
    fn from(lki: PermanentLki) -> Self {
        Self {
            object: lki.object,
            controller: lki.controller,
            definition: lki.definition_id,
            lookback: LookbackKinds::ALL,
            lki: Some(Arc::new(lki)),
            live: None,
            discarded: false,
            additional_triggers: None,
            transition_grantors: None,
        }
    }
}

/// One bit per indexed event kind, with separate index bits for per-object entries
/// and state triggers (CR 603.8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct EventMask(u128);

impl EventMask {
    pub(super) const NONE: Self = Self(0);
    pub(super) const ALL: Self = Self(u128::MAX);
    const LAND_ENTERS: Self = Self(1 << super::event::FIRST_RESERVED_TRIGGER_BIT);
    const SELF_ENTERS: Self = Self(Self::LAND_ENTERS.0 << 1);
    const ENTERS: Self = Self(Self::LAND_ENTERS.0 << 2);
    const STATE_TRIGGER: Self = Self(Self::LAND_ENTERS.0 << 3);

    pub(super) fn of(kind: EventKind) -> Self {
        let kinds = Self::for_event(kind);
        debug_assert_ne!(kinds, Self::NONE, "unindexed trigger kind {kind:?}");
        kinds
    }

    fn for_event(kind: EventKind) -> Self {
        if (kind as u64) < super::event::FIRST_RESERVED_TRIGGER_BIT {
            Self(1 << kind as u64)
        } else {
            Self::NONE
        }
    }

    pub(super) fn contains(self, kind: EventKind) -> bool {
        self.intersects(Self::for_event(kind))
    }

    fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

#[test]
fn unindexed_events_have_no_trigger_bits() {
    for kind in [EventKind::CardRevealed, EventKind::LandPlayedOutsideHand] {
        assert!(!EventMask::ALL.contains(kind));
    }
}

#[cfg(all(test, debug_assertions))]
#[test]
#[should_panic(expected = "unindexed trigger kind")]
fn unindexed_trigger_conditions_are_rejected() {
    EventMask::of(EventKind::CardRevealed);
}

impl std::ops::BitOr for EventMask {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

pub(super) fn exact_move_subject(condition: &TriggerCondition) -> Option<&TriggerSubject> {
    match condition {
        TriggerCondition::Dies {
            subject,
            per: Per::Object,
        }
        | TriggerCondition::LeavesTheBattlefield {
            subject,
            per: Per::Object,
            ..
        } if matches!(subject, TriggerSubject::This | TriggerSubject::Attached) => Some(subject),
        _ => None,
    }
}

/// Per-object entry listeners have separate slots in the source index.
pub(super) fn indexed_condition_kinds(condition: &TriggerCondition) -> EventMask {
    match condition.leaf() {
        TriggerCondition::AnyOf(alternatives) => alternatives
            .iter()
            .fold(EventMask::NONE, |kinds, alternative| {
                kinds | indexed_condition_kinds(alternative)
            }),
        TriggerCondition::Transforms {
            or_enters: true, ..
        } => condition_event_kinds(condition) | EventMask::ENTERS,
        TriggerCondition::EntersTheBattlefield {
            subject,
            per: Per::Object,
        } => match subject {
            TriggerSubject::This => EventMask::SELF_ENTERS,
            TriggerSubject::Matching { predicate, .. }
                if predicate.fast().card_type == Some(CardType::Land) =>
            {
                EventMask::LAND_ENTERS
            }
            _ => EventMask::ENTERS,
        },
        _ => condition_event_kinds(condition),
    }
}

/// The kinds of event a trigger condition can fire on. Wrappers defer to
/// the condition they wrap. Debug builds assert, each time a condition
/// fires, that its event's kind is listed here, so the index below never
/// leaves out a source that would have fired.
fn condition_event_kinds(condition: &TriggerCondition) -> EventMask {
    match condition.leaf() {
        TriggerCondition::AnyOf(alternatives) => alternatives
            .iter()
            .fold(EventMask::NONE, |kinds, alternative| {
                kinds | condition_event_kinds(alternative)
            }),
        // The loss that would match it ends a two-seat game first.
        TriggerCondition::ChosenPlayerLoses => EventMask::NONE,
        TriggerCondition::Sacrificed {
            per: Per::Batch, ..
        } => EventMask::of(EventKind::Simultaneous),
        TriggerCondition::Sacrificed { .. } | TriggerCondition::Exploits { .. } => {
            EventMask::of(EventKind::PermanentSacrificed)
        }
        TriggerCondition::Championed { .. } => EventMask::of(EventKind::PermanentChampioned),
        TriggerCondition::Casts { .. }
        | TriggerCondition::Expend(_)
        | TriggerCondition::YouCastThis
        | TriggerCondition::SpellTargetsOnlyThis { .. } => EventMask::of(EventKind::SpellCast),
        TriggerCondition::CopiesSpell { .. } => EventMask::of(EventKind::SpellCopied),
        TriggerCondition::Dies {
            per: Per::Batch, ..
        }
        | TriggerCondition::Dies {
            subject: TriggerSubject::GreatestPower(_),
            ..
        } => EventMask::of(EventKind::DeathBatch),
        TriggerCondition::EntersTheBattlefield {
            per: Per::Batch, ..
        }
        | TriggerCondition::BecomesTapped {
            per: Per::Batch, ..
        }
        | TriggerCondition::BecomesUntapped {
            per: Per::Batch, ..
        }
        | TriggerCondition::PutsCountersOn {
            per: Per::Batch, ..
        }
        | TriggerCondition::PutIntoGraveyard {
            per: Per::Batch, ..
        }
        | TriggerCondition::LeavesTheBattlefield {
            per: Per::Batch, ..
        }
        | TriggerCondition::DealsDamage {
            per: Per::Batch, ..
        } => EventMask::of(EventKind::Simultaneous),
        TriggerCondition::EntersTheBattlefield { .. }
        | TriggerCondition::Dies { .. }
        | TriggerCondition::LeavesTheBattlefield { .. } => EventMask::of(EventKind::CardMoved),
        TriggerCondition::TurnedFaceUp { .. } => EventMask::of(EventKind::PermanentTurnedFaceUp),
        TriggerCondition::UnlocksDoor { .. } | TriggerCondition::FullyUnlocksRoom { .. } => {
            EventMask::of(EventKind::DoorUnlocked)
        }
        TriggerCondition::BecomesAttached { .. } => EventMask::of(EventKind::PermanentAttached),
        TriggerCondition::Transforms { or_enters, .. } => {
            let transforms = EventMask::of(EventKind::PermanentTransformed);
            if *or_enters {
                transforms | EventMask::of(EventKind::CardMoved)
            } else {
                transforms
            }
        }
        TriggerCondition::ControlChanged { .. } => EventMask::of(EventKind::ControlChanged),
        TriggerCondition::YouCycleThis => EventMask::of(EventKind::CardCycled),
        TriggerCondition::BecomesPlotted => EventMask::of(EventKind::CardPlotted),
        TriggerCondition::Attacks { .. } => EventMask::of(EventKind::AttackersDeclared),
        TriggerCondition::AttacksUnblocked { .. } => EventMask::of(EventKind::AttackersUnblocked),
        TriggerCondition::CrewsOrSaddles { .. } => EventMask::of(EventKind::CrewsOrSaddles),
        TriggerCondition::Blocks { .. } | TriggerCondition::BecomesBlocked { .. } => {
            EventMask::of(EventKind::BlocksAssigned)
        }
        TriggerCondition::Discards { per, .. } => EventMask::of(match per {
            Per::Batch => EventKind::CardsDiscarded,
            Per::Object => EventKind::CardMoved,
        }),
        TriggerCondition::Performs { any_of, .. } => {
            any_of.iter().fold(EventMask::NONE, |kinds, action| {
                kinds | EventMask::of(keyword_action_event(*action))
            })
        }
        TriggerCondition::PutIntoGraveyard { .. } => EventMask::of(EventKind::CardMoved),
        TriggerCondition::LeavesGraveyard { .. } => EventMask::of(EventKind::CardsLeftGraveyard),
        TriggerCondition::PutIntoExile { .. } => EventMask::of(EventKind::CardsExiled),
        TriggerCondition::PutIntoLibrary => EventMask::of(EventKind::CardsPutIntoLibrary),
        TriggerCondition::DealsCombatDamage { to: Some(_), .. } => {
            EventMask::of(EventKind::CombatDamageToPlayers)
        }
        TriggerCondition::DealsDamage { .. } => EventMask::of(EventKind::DamageDealt),
        TriggerCondition::IsDealtDamage { .. } => EventMask::of(EventKind::PermanentDealtDamage),
        TriggerCondition::PlaysExiledWithThis { .. } => EventMask::of(EventKind::ExiledCardPlayed),
        TriggerCondition::PlaysLand { .. } => EventMask::of(EventKind::LandPlayed),
        TriggerCondition::DealsCombatDamage { to: None, .. } => {
            EventMask::of(EventKind::CombatDamageTotals)
        }
        TriggerCondition::BecomesTapped { .. } | TriggerCondition::TappedForMana { .. } => {
            EventMask::of(EventKind::PermanentTapped)
        }
        TriggerCondition::BecomesUntapped { .. } => EventMask::of(EventKind::PermanentUntapped),
        TriggerCondition::BecomesTargeted {
            players, spells, ..
        } => {
            let mut kinds = EventMask::of(EventKind::PermanentTargeted);
            if players.is_some() {
                kinds = kinds | EventMask::of(EventKind::PlayerTargeted);
            }
            if *spells {
                kinds = kinds | EventMask::of(EventKind::SpellTargeted);
            }
            kinds
        }
        TriggerCondition::BeginningOf { .. } => EventMask::of(EventKind::StepStarted),
        TriggerCondition::YourAttackingCreatureTriggers => {
            EventMask::of(EventKind::AbilityTriggered)
        }
        TriggerCondition::GainsLife { .. } | TriggerCondition::LosesLife { .. } => {
            EventMask::of(EventKind::LifeChanged)
        }
        TriggerCondition::Draws { .. } => EventMask::of(EventKind::CardDrawn),
        TriggerCondition::ActivatesLoyaltyAbility { .. } => {
            EventMask::of(EventKind::LoyaltyAbilityActivated)
        }
        TriggerCondition::CommitsCrime { .. } => EventMask::of(EventKind::CrimeCommitted),
        TriggerCondition::ActivatesAbility { .. } => EventMask::of(EventKind::AbilityActivated),
        TriggerCondition::NthCounter { .. }
        | TriggerCondition::Trains { .. }
        | TriggerCondition::Chapter { .. } => EventMask::of(EventKind::CountersPut),
        TriggerCondition::PutsCountersOn { players, .. } => {
            let kinds = EventMask::of(EventKind::CountersPut);
            if *players {
                kinds | EventMask::of(EventKind::PlayerCountersPut)
            } else {
                kinds
            }
        }
        TriggerCondition::BecomesClassLevel(_) => EventMask::of(EventKind::ClassLevelGained),
        TriggerCondition::BecomesMonstrous { .. } => EventMask::of(EventKind::BecameMonstrous),
        TriggerCondition::BecomesSaddled { .. } => EventMask::of(EventKind::PermanentSaddled),
        TriggerCondition::Enlists { .. } => EventMask::of(EventKind::CreatureEnlisted),
        TriggerCondition::Explores { .. } => EventMask::of(EventKind::Explored),
        TriggerCondition::ScryToBottom { .. } => EventMask::of(EventKind::Scried),
        TriggerCondition::LastCounterRemoved { .. } => EventMask::of(EventKind::LastCounterRemoved),
        condition if condition.is_state() => EventMask::STATE_TRIGGER,
        wrapper => unreachable!("TriggerCondition::leaf left wrapper {wrapper:?}"),
    }
}

/// The amount a fired trigger binds from its event (`EffectValue::TriggeringAmount`):
/// the damage of its own combat hit, combat total, or damage event, the life
/// a player actually gained or lost, or the number of matching cards in a batch.
fn event_amount(event: &GameEvent, member: &TriggerMember) -> i32 {
    match (event, member) {
        (_, TriggerMember::CombatHit(hit)) => hit.amount,
        (_, TriggerMember::Cards(cards)) => cards.len() as i32,
        // "Attack with one or more creatures ... that many": the attackers
        // declared, even if some leave before resolution (CR 508.3a).
        (_, TriggerMember::AttackBatch(attackers)) => attackers.len() as i32,
        (_, TriggerMember::CombatTotal(_, total)) => *total as i32,
        (_, TriggerMember::DamageTotal(total)) => *total,
        // "That much" is the life gained or lost.
        (GameEvent::LifeChanged { old, new, .. }, _) => (new - old).abs(),
        (GameEvent::DamageDealt { amount, .. }, _) => *amount as i32,
        // "Discover N": N as announced (CR 701.57a).
        (GameEvent::Discovered { value, .. }, _) => *value as i32,
        (GameEvent::Scried { bottom, .. }, _) => *bottom as i32,
        (GameEvent::PermanentDealtDamage { amount, .. }, _) => *amount,
        (GameEvent::CountersPut { count, .. } | GameEvent::PlayerCountersPut { count, .. }, _) => {
            *count
        }
        _ => 0,
    }
}

/// The event that reports a keyword action.
fn keyword_action_event(action: KeywordAction) -> EventKind {
    match action {
        KeywordAction::Search => EventKind::LibrarySearched,
        KeywordAction::Scry => EventKind::Scried,
        KeywordAction::Surveil => EventKind::Surveilled,
        KeywordAction::ManifestDread => EventKind::ManifestedDread,
        KeywordAction::Connive => EventKind::Connived,
        KeywordAction::Discover => EventKind::Discovered,
        KeywordAction::Investigate => EventKind::Investigated,
        KeywordAction::Forage => EventKind::Foraged,
        KeywordAction::CollectEvidence => EventKind::CollectedEvidence,
        KeywordAction::SolveCase => EventKind::SolvedCase,
        KeywordAction::GiveGift => EventKind::GaveGift,
        KeywordAction::Proliferate => EventKind::Proliferated,
        KeywordAction::FaceDilemma => EventKind::FacedDilemma,
        KeywordAction::Waterbend
        | KeywordAction::Earthbend
        | KeywordAction::Firebend
        | KeywordAction::Airbend => EventKind::Bent,
        KeywordAction::Discard => EventKind::CardMoved,
    }
}

/// The player and keyword action an event reports, if it reports one.
fn performed_action(event: &GameEvent) -> Option<(PlayerId, KeywordAction)> {
    match event {
        GameEvent::LibrarySearched { player } => Some((*player, KeywordAction::Search)),
        GameEvent::Scried { player, .. } => Some((*player, KeywordAction::Scry)),
        GameEvent::Surveilled { player } => Some((*player, KeywordAction::Surveil)),
        GameEvent::ManifestedDread { player, .. } => Some((*player, KeywordAction::ManifestDread)),
        GameEvent::Connived { player } => Some((*player, KeywordAction::Connive)),
        GameEvent::Discovered { player, .. } => Some((*player, KeywordAction::Discover)),
        GameEvent::Investigated { player } => Some((*player, KeywordAction::Investigate)),
        GameEvent::Foraged { player } => Some((*player, KeywordAction::Forage)),
        GameEvent::CollectedEvidence { player } => Some((*player, KeywordAction::CollectEvidence)),
        GameEvent::SolvedCase { player, .. } => Some((*player, KeywordAction::SolveCase)),
        GameEvent::GaveGift { player } => Some((*player, KeywordAction::GiveGift)),
        GameEvent::Proliferated { player } => Some((*player, KeywordAction::Proliferate)),
        GameEvent::FacedDilemma { player } => Some((*player, KeywordAction::FaceDilemma)),
        GameEvent::Bent { player, kind } => Some((
            *player,
            match kind {
                Bending::Water => KeywordAction::Waterbend,
                Bending::Earth => KeywordAction::Earthbend,
                Bending::Fire => KeywordAction::Firebend,
                Bending::Air => KeywordAction::Airbend,
            },
        )),
        GameEvent::CardMoved {
            discarded: true,
            controller,
            ..
        } => Some((*controller, KeywordAction::Discard)),
        _ => None,
    }
}

/// The trigger step a started step is, if abilities can watch its beginning.
pub(super) fn turn_step(step: StepKind) -> Option<TurnStep> {
    match step {
        StepKind::Upkeep => Some(TurnStep::Upkeep),
        StepKind::Draw => Some(TurnStep::Draw),
        StepKind::Main => Some(TurnStep::FirstMain),
        StepKind::BeginningOfCombat => Some(TurnStep::Combat),
        StepKind::End => Some(TurnStep::End),
        StepKind::EndOfCombat => Some(TurnStep::EndOfCombat),
        StepKind::PostcombatMain => Some(TurnStep::PostcombatMain),
        StepKind::Cleanup => Some(TurnStep::Cleanup),
        _ => None,
    }
}

/// An exact source and the event kinds its active abilities can see.
#[derive(Debug, PartialEq, Eq)]
struct TriggerSourceEntry {
    object: ObjectId,
    kinds: EventMask,
    location: TriggerLocation,
    watches_others: EventMask,
    watches_graveyard: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum TriggerLocation {
    Battlefield(PermanentId),
    Command(PlayerId),
}

impl TriggerSourceEntry {
    /// The source as it is now, with no facts to outlive the current board.
    fn live(&self, game: &Game) -> TriggerSourceSnapshot {
        match self.location {
            TriggerLocation::Battlefield(id) => {
                let permanent = game.state.permanents[id]
                    .as_ref()
                    .expect("indexed permanent");
                let definition = game.copiable_object(self.object);
                let view = game.layer_view(id);
                TriggerSourceSnapshot {
                    object: self.object,
                    controller: permanent.controller,
                    definition: definition.definition_id,
                    lookback: LookbackKinds::from(self.kinds),
                    lki: None,
                    live: Some(LiveTriggers {
                        granted_from: view.printed_triggers(&definition).len(),
                        view,
                    }),
                    discarded: false,
                    additional_triggers: None,
                    transition_grantors: None,
                }
            }
            TriggerLocation::Command(controller) => TriggerSourceSnapshot {
                object: self.object,
                controller,
                definition: game.state[self.object].definition_id,
                lookback: LookbackKinds::from(self.kinds),
                lki: None,
                live: None,
                discarded: false,
                additional_triggers: None,
                transition_grantors: None,
            },
        }
    }
}

/// Battlefield and command-zone sources in exact object order. Layered grants
/// and losses determine each permanent’s active abilities at this revision.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct TriggerIndex {
    sources: Vec<TriggerSourceEntry>,
    kinds: EventMask,
}

impl TriggerIndex {
    pub(super) fn objects_for(&self, kind: EventKind) -> impl Iterator<Item = ObjectId> + '_ {
        self.sources(EventMask::for_event(kind))
            .map(|entry| entry.object)
    }

    fn sources(&self, kinds: EventMask) -> impl Iterator<Item = &TriggerSourceEntry> {
        let sources = if self.kinds.intersects(kinds) {
            self.sources.as_slice()
        } else {
            &[]
        };
        sources
            .iter()
            .filter(move |entry| entry.kinds.intersects(kinds))
    }
}

impl GameState {
    /// All occurrences waiting to join the stack, including the group being ordered.
    pub(super) fn unplaced_triggers(&self) -> impl Iterator<Item = &PendingTrigger> {
        let placing = self
            .trigger_placement
            .as_deref()
            .into_iter()
            .flat_map(|placement| placement.remaining.iter().chain(placement.placing.as_ref()));
        self.pending_triggers.iter().chain(placing)
    }

    pub(super) fn stacked_triggers(&self) -> impl Iterator<Item = &TriggeredAbilityOnStack> {
        self.stack_objects.iter().filter_map(|object| match object {
            StackObject::TriggeredAbility(trigger) => Some(trigger),
            _ => None,
        })
    }
}

impl Game {
    // CR 107.3m, 400.7d. Only the entry event carries X from this spell.
    fn entering_spell(
        &self,
        source: ObjectId,
        event: &GameEvent,
    ) -> Option<&crate::state::permanent::SpellEntry> {
        if Self::is_entry_event(source, event) {
            self.state.spell_entry(source)
        } else {
            None
        }
    }

    fn is_entry_event(source: ObjectId, event: &GameEvent) -> bool {
        let enters = |event: &GameEvent| {
            matches!(event, GameEvent::CardMoved {
                object_id, to: ZoneType::Battlefield, ..
            } if *object_id == source)
        };
        match event {
            GameEvent::Simultaneous { events } => events.iter().any(enters),
            _ => enters(event),
        }
    }

    /// A waiting trigger keeps the definition of the appearance that fired it.
    pub(crate) fn pending_trigger_definition(&self, trigger: &PendingTrigger) -> CardDefId {
        trigger.source_lki.as_ref().map_or_else(
            || {
                trigger
                    .source_object()
                    .and_then(|source| self.observed_source_definition(source))
                    .unwrap_or(CardDefId::ANONYMOUS)
            },
            |lki| lki.definition_id,
        )
    }

    pub(crate) fn pending_trigger_face(
        &self,
        trigger: &PendingTrigger,
    ) -> Option<&PrintedCharacteristics> {
        self.source_face(
            trigger.source_object()?,
            self.pending_trigger_definition(trigger),
        )
        .map(Arc::as_ref)
    }

    pub(crate) fn pending_trigger_rule<'a>(
        &'a self,
        trigger: &'a PendingTrigger,
    ) -> Option<TriggerRule<'a>> {
        if let Some(inline) = &trigger.inline {
            return Some(inline.rule());
        }
        self.pending_trigger_face(trigger)?
            .abilities
            .get(trigger.ability_index)
            .map(TriggeredAbility::trigger_rule)
    }

    fn bind_trigger(&self, trigger: &PendingTrigger, modes: &[usize]) -> Option<BoundProgram> {
        if let Some(inline) = &trigger.inline {
            return BoundProgram::inline_trigger(inline, modes);
        }
        let id = self.pending_trigger_definition(trigger);
        let face = self.source_face(trigger.source_object()?, id)?;
        let index = trigger.ability_index;
        let facts = default_content_pack()
            .compiled(id, face)
            .and_then(|row| row.triggers.get(index)?.segment);
        BoundProgram::printed_trigger(face, index, modes, facts)
    }

    /// The program a pending frame projects, by the stacked rule
    /// (`stacked_trigger_program`).
    pub(crate) fn pending_trigger_program<'a>(
        &'a self,
        trigger: &'a PendingTrigger,
    ) -> Option<TriggerRule<'a>> {
        let rule = self.pending_trigger_rule(trigger)?;
        let show_program = trigger.program
            || crate::flow::resolution::catalog_join_misses(
                rule,
                trigger.inherited_from.or_else(|| {
                    trigger
                        .inline
                        .is_none()
                        .then(|| self.pending_trigger_definition(trigger))
                }),
                trigger.ability_index,
                trigger.modes_chosen.then(|| trigger.bound.mode_count()),
            );
        show_program.then_some(rule)
    }

    pub(super) fn placing_trigger(&self) -> Option<&PendingTrigger> {
        self.state.trigger_placement.as_ref()?.placing.as_ref()
    }

    pub(super) fn placing_trigger_mut(&mut self) -> Option<&mut PendingTrigger> {
        self.state
            .trigger_placement_mut()
            .as_mut()?
            .placing
            .as_mut()
    }

    pub(crate) fn flush_triggers(&mut self) -> Option<ActionSpace> {
        if matches!(
            &self.pending_choice,
            Some(super::game::PendingChoice::DivideAmount { parent, .. })
                if matches!(parent.as_ref(), super::game::DivisionParent::Trigger { .. })
        ) {
            return self.pending_choice_action_space();
        }
        if self.state.trigger_placement.is_none() {
            if self.state.pending_triggers.is_empty() {
                return None;
            }
            *self.state.trigger_placement_mut() = Some(Box::new(TriggerPlacement {
                remaining: std::mem::take(self.state.pending_triggers_mut()),
                active: self.active_player(),
                group: 0,
                placing: None,
            }));
        }
        'placement: loop {
            let placement = self.state.trigger_placement_mut().as_mut().unwrap();
            if placement.placing.is_none() {
                while placement.group < 4 {
                    let candidates: Vec<_> = placement
                        .remaining
                        .iter()
                        .filter(|t| placement.in_current_group(t))
                        .map(|t| t.id)
                        .collect();
                    if candidates.len() > 1 {
                        let player = placement.controller();
                        return Some(ActionSpace {
                            player: Some(player),
                            kind: ActionSpaceKind::OrderTriggers,
                            actions: candidates
                                .into_iter()
                                .map(|trigger_id| Action::ChooseTrigger { player, trigger_id })
                                .collect(),
                            focus: Vec::new(),
                        });
                    }
                    if let Some(id) = candidates.first() {
                        let index = placement
                            .remaining
                            .iter()
                            .position(|t| t.id == *id)
                            .unwrap();
                        placement.placing = Some(placement.remaining.remove(index));
                        break;
                    }
                    placement.group += 1;
                }
            }
            let Some(mut trigger) = placement.placing.take() else {
                *self.state.trigger_placement_mut() = None;
                return None;
            };
            // CR 700.2b: a modal trigger's mode is chosen first; with no
            // mode that has legal targets it is removed (CR 700.2a).
            if let Some(rule) = self.pending_mode_rule(&trigger) {
                let when_kicked = rule.when_kicked;
                match self.trigger_mode_selection(&trigger, rule) {
                    ModeSelection::Impossible => continue,
                    ModeSelection::Complete => {
                        trigger.modes_chosen = true;
                        self.finish_mode_choice(
                            trigger.controller,
                            when_kicked,
                            trigger.bound.mode_count(),
                        );
                    }
                    ModeSelection::Choose(actions) => {
                        let controller = trigger.controller;
                        self.state.trigger_placement_mut().as_mut().unwrap().placing =
                            Some(trigger);
                        return Some(ActionSpace {
                            player: Some(controller),
                            kind: ActionSpaceKind::Modal,
                            actions,
                            focus: Vec::new(),
                        });
                    }
                }
            }
            // A modal trigger binds each pick as it is announced. An empty
            // selection is final too, even though it has no segments.
            if !trigger.modes_chosen && trigger.bound.segments().is_empty() {
                let Some(bound) = self.bind_trigger(&trigger, &[]) else {
                    continue;
                };
                trigger.bound = bound;
            }
            match self.advance_trigger_targets(&mut trigger) {
                TargetStep::Impossible => continue 'placement,
                TargetStep::Complete => self.place_triggered_ability_on_stack(trigger),
                TargetStep::Offer(offer) => {
                    self.state.trigger_placement_mut().as_mut().unwrap().placing = Some(trigger);
                    return Some(offer.into_action_space());
                }
                TargetStep::Divide { slots, total } => {
                    self.begin_trigger_division(trigger, slots, total);
                    if let Some(space) = self.pending_choice_action_space() {
                        return Some(space);
                    }
                }
            }
        }
    }

    /// The modal rule applies until the mode choice is complete.
    pub(crate) fn pending_mode_rule<'a>(
        &'a self,
        trigger: &'a PendingTrigger,
    ) -> Option<&'a Modes> {
        if trigger.modes_chosen {
            return None;
        }
        self.pending_trigger_rule(trigger)?.modes()
    }

    fn restricted_trigger_key(&self, trigger: &PendingTrigger, rule: &Modes) -> Option<AbilityKey> {
        if !rule.unchosen && !rule.unchosen_this_turn {
            return None;
        }
        trigger.source_ref()?;
        let face = trigger
            .inline
            .is_none()
            .then(|| self.pending_trigger_definition(trigger));
        trigger.occurrence.ability_key(face)
    }

    fn trigger_mode_selection(&self, trigger: &PendingTrigger, rule: &Modes) -> ModeSelection {
        let source = self.restricted_trigger_key(trigger, rule).and_then(|key| {
            let id = self.lookup_current_permanent(key.source).ok()?;
            Some((self.state.permanents[id].as_ref()?, (key.set, key.slot)))
        });
        self.mode_selection(
            trigger.controller,
            rule,
            &trigger.bound.chosen_modes(),
            trigger.x,
            trigger.triggering_amount,
            trigger.triggering_modes,
            false,
            |index| {
                !source
                    .is_some_and(|(permanent, identity)| permanent.has_chosen_mode(identity, index))
                    && self.trigger_mode_targets_available(
                        trigger,
                        &effect_target_clauses(&rule.modes[index]),
                    )
            },
        )
    }

    /// Choose the placing modal trigger's mode; its targets follow.
    pub(crate) fn choose_trigger_mode(
        &mut self,
        player: PlayerId,
        mode: usize,
    ) -> Result<(), AgentError> {
        let trigger = self
            .placing_trigger()
            .ok_or_else(|| AgentError("no pending trigger mode".into()))?;
        let Some(rule) = self.pending_mode_rule(trigger) else {
            return Err(AgentError("no pending trigger mode".into()));
        };
        if !matches!(self.trigger_mode_selection(trigger, rule), ModeSelection::Choose(actions) if actions.contains(&Action::ChooseMode {player, mode}))
        {
            return Err(AgentError("illegal trigger mode".into()));
        }
        let key = self.restricted_trigger_key(trigger, rule);
        let this_turn = rule.unchosen_this_turn;
        let invalid = || AgentError("invalid trigger mode binding".into());
        if trigger.bound.segments().is_empty() {
            let bound = self.bind_trigger(trigger, &[mode]).ok_or_else(invalid)?;
            self.placing_trigger_mut().ok_or_else(invalid)?.bound = bound;
        } else {
            self.placing_trigger_mut()
                .and_then(|t| t.bound.append_mode(mode))
                .ok_or_else(invalid)?;
        }
        if let Some(key) = key {
            if let Ok(permanent) = self.lookup_current_permanent(key.source) {
                self.state
                    .record_chosen_mode(permanent, (key.set, key.slot), mode, this_turn);
            }
        }
        Ok(())
    }

    pub(crate) fn decline_trigger_target(&mut self, player: PlayerId) -> Result<(), AgentError> {
        let trigger = self
            .placing_trigger()
            .ok_or_else(|| AgentError("no pending trigger".into()))?;
        if let Some(rule) = self.pending_mode_rule(trigger) {
            if !matches!(self.trigger_mode_selection(trigger, rule), ModeSelection::Choose(actions) if actions.contains(&Action::Decline {player}))
            {
                return Err(AgentError("trigger cannot decline mode".into()));
            }
            let when_kicked = rule.when_kicked;
            let placing = self.placing_trigger_mut().expect("validated trigger");
            placing.modes_chosen = true;
            let chosen = placing.bound.mode_count();
            self.finish_mode_choice(player, when_kicked, chosen);
            return Ok(());
        }
        self.trigger_target_action(player, None)
    }

    pub(crate) fn choose_trigger(
        &mut self,
        player: PlayerId,
        id: TriggerId,
    ) -> Result<(), AgentError> {
        let placement = self
            .state
            .trigger_placement_mut()
            .as_mut()
            .ok_or_else(|| AgentError("no trigger order pending".into()))?;
        if placement.placing.is_some() || placement.controller() != player {
            return Err(AgentError("not the pending trigger controller".into()));
        }
        let index = placement
            .remaining
            .iter()
            .position(|t| t.id == id && placement.in_current_group(t))
            .ok_or_else(|| AgentError("trigger is not in the current group".into()))?;
        placement.placing = Some(placement.remaining.remove(index));
        Ok(())
    }

    fn place_triggered_ability_on_stack(&mut self, trigger: PendingTrigger) {
        let source_definition_id = trigger
            .source_identity
            .map(|_| self.pending_trigger_definition(&trigger));
        let source_face = source_definition_id.and_then(|definition| {
            let face = self
                .source_face(trigger.source_object()?, definition)
                .expect("placing trigger has a source face");
            (!default_content_pack()
                .definition(definition)
                .is_some_and(|row| Arc::ptr_eq(face, &row.printed)))
            .then(|| face.clone())
        });
        let id = self.state.id_gen_mut().next_id();
        let controller = trigger.controller;
        let source_object = trigger.source_object();
        let answers = trigger.targets.answers;
        self.emit_targeted(&answers.chosen, Target::StackAbility(id), controller);
        // Trigger ordering can suspend before dispatch. Pending events are
        // part of the saved state even without listeners (CR 603.3b).
        self.emit_crime_if_committed(&answers.chosen, controller, true);
        self.push_to_stack(StackObject::TriggeredAbility(TriggeredAbilityOnStack {
            source_face,
            source_transforms: trigger
                .occurrence
                .source_lki
                .as_ref()
                .map_or(0, |lki| lki.transforms),
            id,
            source_definition_id,
            answers,
            occurrence: trigger.occurrence,
            bound: trigger.bound,
        }));
        #[cfg(any(test, feature = "python"))]
        if let Some(batch) = &mut self.external_trigger_batch {
            batch.record(trigger.id, id);
        }
        self.presentation_placing(trigger.id);
        self.emit(GameEvent::AbilityTriggered {
            source_object,
            controller,
            ability: id,
            attacker: trigger.attacker,
        });
        self.state.priority_mut().on_stack_grown();
    }

    #[cfg(test)]
    pub(crate) fn legal_targets_for_spec(
        &self,
        spec: &TargetSpec,
        controller: PlayerId,
    ) -> Vec<Target> {
        self.target_candidates(spec, controller, None)
            .filter(|&target| self.test_target_is_legal(target, spec, controller))
            .collect()
    }

    /// Visit each domain once across alternatives. Spells and abilities share
    /// the same newest-first stack order in offers and replays.
    pub(super) fn target_candidates<'a>(
        &'a self,
        spec: &'a TargetSpec,
        controller: PlayerId,
        linked: Option<LinkedAbilitySource>,
    ) -> impl Iterator<Item = Target> + 'a {
        const SEATS: [PlayerId; 2] = [PlayerId(0), PlayerId(1)];
        let players = SEATS
            .into_iter()
            .filter(move |&player| spec.matches_player(controller, player))
            .map(Target::Player);
        let graveyards = SEATS
            .into_iter()
            .filter(move |&owner| {
                spec.graveyard_predicates(controller, owner)
                    .next()
                    .is_some()
            })
            .flat_map(|owner| {
                self.state
                    .zones
                    .zone_objects(ZoneType::Graveyard, owner)
                    .iter()
                    .copied()
            })
            .map(Target::GraveyardCard);
        let exiled = SEATS
            .into_iter()
            .filter(move |&owner| {
                !spec.exiled_with_source
                    && spec.exile_predicates(controller, owner).next().is_some()
            })
            .flat_map(|owner| {
                self.state
                    .zones
                    .zone_objects(ZoneType::Exile, owner)
                    .iter()
                    .copied()
            })
            .chain(
                linked
                    .filter(|_| spec.exiled_with_source)
                    .into_iter()
                    .flat_map(|linked| self.state.exiled_with(linked)),
            )
            .map(Target::ExiledCard);

        let spells = spec.accepts_zone(ZoneType::Stack);
        let abilities = spec.accepts_abilities();
        let stack = if spells || abilities {
            &self.state.stack_objects[..]
        } else {
            &[]
        };
        let stack = stack
            .iter()
            .rev()
            .filter(move |object| match object {
                StackObject::Spell(_) => spells,
                _ => abilities,
            })
            .map(StackObject::as_target);

        let battlefield = spec
            .permanent_clause()
            .into_iter()
            .flat_map(move |clause| clause.battlefield_seats(controller))
            .flat_map(|seat| self.iter_battlefield_permanents(seat))
            .map(Target::Permanent);
        players
            .chain(graveyards)
            .chain(exiled)
            .chain(stack)
            .chain(battlefield)
    }

    /// Collect occurrences in order without placing them on the stack.
    pub(crate) fn collect_waiting_triggers(&mut self) {
        self.process_game_events();
        self.check_state_triggers();
    }

    /// Reconcile enduring stories and day and night, and capture state triggers before the next
    /// instruction or choice can change the board (CR 603.2, 603.8). Stack
    /// placement and state-based actions stay at priority. Payment rollback
    /// restores captures made during a payment frame.
    pub(crate) fn settle_event_boundary(&mut self) {
        self.sync_player_designations();
        if self.sync_day_night() {
            self.process_game_events();
        }
        self.check_state_triggers();
    }

    /// Casts and activations commit crimes at announcement (CR 700.13).
    /// A cast inside a resolving effect can suspend again before dispatch.
    pub(super) fn emit_announcement_targets(
        &mut self,
        targets: &[Target],
        by: Target,
        controller: PlayerId,
    ) {
        if targets.is_empty() {
            return;
        }
        self.emit_targeted(targets, by, controller);
        // A cast inside a resolving effect can suspend before dispatch, so
        // its pending events are saved state even without listeners.
        self.emit_crime_if_committed(targets, controller, self.state.cast_caller.is_some());
    }

    /// CR 700.13: `controller` commits a crime when the spell or ability they
    /// just put on the stack targets an opponent, a permanent, spell, or
    /// ability an opponent controls, or a card in an opponent's graveyard.
    /// One crime per stack object however many targets qualify (CR 700.13);
    /// retargeting and uncast copies never reach this call.
    fn emit_crime_if_committed(
        &mut self,
        targets: &[Target],
        controller: PlayerId,
        always_emit: bool,
    ) {
        let emit = always_emit
            || self.watches(EventMask::of(EventKind::CrimeCommitted))
            || self.delayed_watches(EventKind::CrimeCommitted);
        let record = self.pool_history_reads.reads(
            PlayerHistoryFact::CrimesCommitted
                .bit(HistoryTurn::ThisTurn)
                .union(PlayerHistoryFact::CrimesCommitted.bit(HistoryTurn::LastTurn)),
        );
        if !emit && !record {
            return;
        }
        let against_opponent = |game: &Self, target: &Target| match *target {
            Target::Player(player) => player != controller,
            Target::Permanent(id) => game
                .last_known_controller(id)
                .is_some_and(|c| c != controller),
            Target::StackSpell(object) => game
                .spell_controller(object)
                .is_some_and(|c| c != controller),
            Target::StackAbility(_) => game
                .stack_index_of(*target)
                .is_some_and(|index| game.state.stack_objects[index].controller() != controller),
            Target::GraveyardCard(object) => game
                .object_owner(object)
                .is_some_and(|owner| owner != controller),
            Target::ExiledCard(_) => false,
        };
        if !targets.iter().any(|target| against_opponent(self, target)) {
            return;
        }
        if record {
            self.state
                .record_player(controller, PlayerHistoryFact::CrimesCommitted)
                .crimes_committed += 1;
        }
        if emit {
            self.emit_trigger_event(GameEvent::CrimeCommitted { player: controller });
        }
    }

    pub(super) fn emit_permanent_attached(&mut self, attachment: PermanentId, host: PermanentId) {
        let kind = EventKind::PermanentAttached;
        if self.may_watch(EventMask::of(kind)) || self.delayed_watches(kind) {
            self.emit_trigger_event(GameEvent::PermanentAttached { attachment, host });
        }
    }

    pub(super) fn emit_attackers_unblocked(&mut self) {
        let kind = EventKind::AttackersUnblocked;
        if !self.watches(EventMask::of(kind)) && !self.delayed_watches(kind) {
            return;
        }
        let attackers: Vec<_> = self.unblocked_attackers().collect();
        if !attackers.is_empty() {
            self.emit_trigger_event(GameEvent::AttackersUnblocked {
                player: self.active_player(),
                attackers,
            });
        }
    }

    /// Whether `targets` (CR 115.1) satisfy a trigger's target filter.
    fn targets_match(
        &self,
        filter: &SpellTargetFilter,
        targets: &[Target],
        source_controller: PlayerId,
        owner: TriggerOwner<'_>,
    ) -> bool {
        match filter {
            SpellTargetFilter::Any => true,
            SpellTargetFilter::Single => targets.len() == 1,
            SpellTargetFilter::Matches {
                quantifier,
                player,
                permanent,
            } => {
                let matches = |target| match target {
                    Target::Player(target) => {
                        player.is_some_and(|who| who.includes(source_controller, target))
                    }
                    Target::Permanent(target) => permanent.as_ref().is_some_and(|subject| {
                        self.subject_matches_permanent(subject, owner, target)
                    }),
                    _ => false,
                };
                match quantifier {
                    SpellTargetQuantifier::Any => targets.iter().copied().any(matches),
                    SpellTargetQuantifier::Only => targets.first().is_some_and(|&first| {
                        matches(first) && targets.iter().all(|&target| target == first)
                    }),
                }
            }
        }
    }

    /// An activation's chosen targets against a filter; a mana ability is
    /// not on the stack and has none (CR 605.1a).
    fn activation_targets_match(
        &self,
        filter: &SpellTargetFilter,
        stack_ability: Option<crate::state::game_object::PublicId>,
        source_controller: PlayerId,
        owner: TriggerOwner<'_>,
    ) -> bool {
        if filter.is_any() {
            return true;
        }
        stack_ability
            .and_then(|id| self.stack_index_of(Target::StackAbility(id)))
            .is_some_and(|index| {
                self.targets_match(
                    filter,
                    self.state.stack_objects[index].targets(),
                    source_controller,
                    owner,
                )
            })
    }

    /// Offer an activation (CR 602.2b, 605.3b) to the abilities watching
    /// for one. Mana abilities activate inside payments, so nothing is
    /// recorded while no ability could trigger, and whether the ability was an
    /// exhaust ability is read only then.
    pub(crate) fn emit_ability_activated(
        &mut self,
        player: PlayerId,
        source_object: ObjectId,
        stack_ability: Option<crate::state::game_object::PublicId>,
        exhaust: impl FnOnce(&Self) -> bool,
    ) {
        if self.watches(EventMask::of(EventKind::AbilityActivated)) {
            let exhaust = exhaust(self);
            self.emit_trigger_event(GameEvent::AbilityActivated {
                player,
                source_object,
                exhaust,
                stack_ability,
            });
        }
    }

    /// Close the open simultaneous batch so the next commit is its own (CR
    /// 603.2c). Nothing is recorded unless a "one or more" trigger is watching.
    pub(crate) fn break_simultaneous_batch(&mut self) {
        if !self.state.pending_events.is_empty()
            && self.watches(EventMask::of(EventKind::Simultaneous))
        {
            self.emit_trigger_event(GameEvent::BatchBreak);
        }
    }

    /// Match pending committed events against the applicable exact sources.
    pub(crate) fn process_game_events(&mut self) {
        self.drain_pending_events(None, &[]);
    }

    /// Pre-batch watchers for cards leaving a graveyard or entering exile.
    pub(super) fn departure_sources(&self) -> Vec<TriggerSourceSnapshot> {
        self.snapshot_lookback_sources(
            EventMask::of(EventKind::CardsLeftGraveyard)
                | EventMask::of(EventKind::CardsExiled)
                | EventMask::of(EventKind::CardsPutIntoLibrary),
            |_| true,
        )
    }

    /// One "put into exile" occurrence for every card this batch exiled.
    fn check_exile_batch_triggers(
        &mut self,
        events: &[GameEvent],
        departure_sources: &[TriggerSourceSnapshot],
    ) {
        let mut cards = events.iter().filter_map(|event| match event {
            GameEvent::CardMoved {
                object_id,
                departed,
                from: Some(from),
                to: ZoneType::Exile,
                controller,
                ..
            } if *from != ZoneType::Exile => Some(ExiledMove {
                arrived: *object_id,
                departed: departed.unwrap_or(*object_id),
                from: *from,
                controller: *controller,
                is_card: matches!(
                    self.state.objects.provenance(*object_id),
                    Some((_, _, ObjectKind::Card))
                ),
            }),
            _ => None,
        });
        let kind = EventMask::of(EventKind::CardsExiled);
        let Some(first) = cards.next() else { return };
        if departure_sources.is_empty()
            && self.state.delayed_triggers.is_empty()
            && !self.watches(kind)
        {
            return;
        }
        let cards = std::iter::once(first).chain(cards).collect();
        let event = GameEvent::CardsExiled { cards };
        // Moves outside a snapshotted batch have no watcher to look back to.
        if departure_sources.is_empty() {
            let sources = self.indexed_sources(kind);
            self.check_triggers_for_event(&event, &sources, None, &[]);
        } else {
            self.check_triggers_for_event(&event, departure_sources, None, &[]);
        }
    }

    /// One "put into a library" occurrence for every nontoken card a batch
    /// moved into a library from outside a library.
    fn check_library_batch_triggers(
        &mut self,
        events: &[GameEvent],
        departure_sources: &[TriggerSourceSnapshot],
    ) {
        let mut cards = events.iter().filter_map(|event| match event {
            GameEvent::CardMoved {
                object_id,
                departed,
                from: Some(from),
                to: ZoneType::Library,
                ..
            } if *from != ZoneType::Library
                && matches!(
                    self.state.objects.provenance(*object_id),
                    Some((_, _, ObjectKind::Card))
                ) =>
            {
                Some((departed.unwrap_or(*object_id), *from))
            }
            _ => None,
        });
        let kind = EventMask::of(EventKind::CardsPutIntoLibrary);
        let Some(first) = cards.next() else { return };
        if departure_sources.is_empty() && !self.watches(kind) {
            return;
        }
        let cards = std::iter::once(first).chain(cards).collect();
        let event = GameEvent::CardsPutIntoLibrary { cards };
        if departure_sources.is_empty() {
            let sources = self.indexed_sources(kind);
            self.check_triggers_for_event(&event, &sources, None, &[]);
        } else {
            self.check_triggers_for_event(&event, departure_sources, None, &[]);
        }
    }

    /// Leaves-the-battlefield triggers look back to the whole pre-batch
    /// battlefield. Other triggers see the completed battlefield.
    pub(crate) fn process_event_batch(
        &mut self,
        before: &[TriggerSourceSnapshot],
        departure_sources: &[TriggerSourceSnapshot],
    ) {
        self.drain_pending_events(Some(before), departure_sources);
    }

    /// Only specialize unambiguous per-object listeners. Mixed and granted
    /// abilities still go through ordinary matching on both boards.
    fn exact_departure_subject(&self, source: &TriggerSourceSnapshot) -> Option<&TriggerSubject> {
        if !source.granted_abilities().is_empty() || source.lookback.watches(LookbackKinds::BATCH) {
            return None;
        }
        let face = self.source_face(source.object, source.definition)?;
        let mut watched = None;
        for ability in source.printed_abilities(face) {
            if !condition_event_kinds(&ability.condition).contains(EventKind::CardMoved) {
                continue;
            }
            let subject = exact_move_subject(&ability.condition)?;
            if watched
                .replace(subject)
                .is_some_and(|prior| prior != subject)
            {
                return None;
            }
        }
        watched
    }

    fn drain_pending_events(
        &mut self,
        before: Option<&[TriggerSourceSnapshot]>,
        departure_sources: &[TriggerSourceSnapshot],
    ) {
        let mut departures = None;
        while !self.state.pending_events.is_empty() {
            // Triggered abilities see the designation a storied permanent
            // grants as the batch's events finish (CR 702.195a, 603.2d).
            self.sync_player_designations();
            let events = std::mem::take(self.state.pending_events_mut());
            self.check_recipient_damage_triggers(&events);
            if !departure_sources.is_empty() {
                // Each owner's cards that left their graveyard in this batch,
                // as they were there (CR 603.10a).
                let mut departed: [Vec<ObjectId>; 2] = Default::default();
                for event in &events {
                    if let GameEvent::CardMoved {
                        object_id,
                        departed: before,
                        from: Some(ZoneType::Graveyard),
                        ..
                    } = event
                    {
                        if let Some((_, owner, ObjectKind::Card)) =
                            self.state.objects.provenance(*object_id)
                        {
                            departed[owner.0].push(before.unwrap_or(*object_id));
                        }
                    }
                }
                for (seat, cards) in departed.into_iter().enumerate() {
                    if !cards.is_empty() {
                        self.check_triggers_for_event(
                            &GameEvent::CardsLeftGraveyard {
                                owner: PlayerId(seat),
                                cards,
                            },
                            departure_sources,
                            None,
                            &[],
                        );
                    }
                }
            }
            self.check_exile_batch_triggers(&events, departure_sources);
            self.check_library_batch_triggers(&events, departure_sources);
            let mut after_departures = None;
            let mut prior_controllers: Vec<(ObjectId, PlayerId)> = Vec::new();
            for event in &events {
                if let GameEvent::ControlChanged { object, from, .. } = event {
                    if !prior_controllers.iter().any(|&(id, _)| id == *object) {
                        prior_controllers.push((*object, *from));
                    }
                }
            }
            for commit in events.split_inclusive(|event| matches!(event, GameEvent::BatchBreak)) {
                let arrivals: Vec<ObjectId> = commit
                    .iter()
                    .filter_map(|event| match event {
                        GameEvent::CardMoved {
                            object_id,
                            to: ZoneType::Graveyard,
                            ..
                        } => Some(*object_id),
                        _ => None,
                    })
                    .collect();
                for event in commit {
                    let waiting = self.state.pending_triggers.len();
                    match (event, before) {
                        (
                            GameEvent::CardMoved {
                                from: Some(ZoneType::Battlefield),
                                ..
                            },
                            Some(before),
                        ) => {
                            let sources = departures
                                .get_or_insert_with(|| DepartureSources::new(self, before));
                            // All moves in this batch see the completed board. Surviving
                            // self and attached listeners fire only from the earlier view.
                            let after = after_departures.get_or_insert_with(|| {
                                if !self.may_observe_other_moves() {
                                    debug_assert!(self
                                        .trigger_index()
                                        .sources(EventMask::of(EventKind::CardMoved))
                                        .all(|entry| !entry
                                            .watches_others
                                            .contains(EventKind::CardMoved)));
                                    return Vec::new();
                                }
                                let mut after =
                                    self.indexed_sources(EventMask::of(EventKind::CardMoved));
                                after.retain(|source| {
                                    self.exact_departure_subject(source).is_none()
                                });
                                after
                            });
                            self.check_triggers_for_event(
                                event,
                                after,
                                Some(Lookback::Departure(sources)),
                                &arrivals,
                            );
                        }
                        (
                            GameEvent::PermanentSacrificed { .. } | GameEvent::DeathBatch { .. },
                            Some(before),
                        ) => {
                            let kind = if matches!(event, GameEvent::DeathBatch { .. }) {
                                LookbackKinds::DEATH
                            } else {
                                LookbackKinds::SACRIFICE
                            };
                            let sources = if before.iter().any(|s| s.lookback.watches(kind)) {
                                before
                            } else {
                                &[]
                            };
                            self.check_triggers_for_event(event, sources, None, &arrivals);
                        }
                        (GameEvent::ControlChanged { .. }, _) if !prior_controllers.is_empty() => {
                            // CR 603.10d: abilities that trigger when a player loses control of
                            // a permanent look back to the board immediately before the change.
                            let after = self.trigger_ability_sources(event);
                            let before_control: Vec<_> = after
                                .iter()
                                .cloned()
                                .map(|mut source| {
                                    if let Some(&(_, prior)) = prior_controllers
                                        .iter()
                                        .find(|&&(object, _)| object == source.object)
                                    {
                                        source.controller = prior;
                                    }
                                    source
                                })
                                .collect();
                            self.check_triggers_for_event(
                                event,
                                &after,
                                Some(Lookback::Control(&before_control)),
                                &arrivals,
                            );
                        }
                        _ => {
                            let sources = self.trigger_ability_sources(event);
                            self.check_triggers_for_event(event, &sources, None, &arrivals);
                        }
                    }
                    self.speed_triggers(event);
                    self.monarch_triggers(event);
                    self.decayed_triggers(event);
                    self.siege_triggers(event);
                    self.presentation_triggers(event, waiting);
                }
            }
            // CR 603.2c: "one or more" triggers see each commit at once.
            let sources = self.indexed_sources(EventMask::of(EventKind::Simultaneous));
            if sources.is_empty()
                && before.is_none_or(|sources| {
                    sources.is_empty()
                        || (self.state.graveyard_triggers_absent()
                            && !sources
                                .iter()
                                .any(|source| source.lookback.watches(LookbackKinds::BATCH)))
                })
                && !self.delayed_watches(EventKind::Simultaneous)
            {
                self.state.recycle_pending_events(events);
                continue;
            }
            for commit in events.split(|event| matches!(event, GameEvent::BatchBreak)) {
                if !commit.iter().any(|event| {
                    matches!(
                        event,
                        GameEvent::PermanentTapped { .. }
                            | GameEvent::PermanentUntapped { .. }
                            | GameEvent::CardMoved { .. }
                            | GameEvent::PermanentSacrificed { .. }
                            | GameEvent::CountersPut { .. }
                            | GameEvent::PlayerCountersPut { .. }
                            | GameEvent::DamageDealt { .. }
                    )
                }) {
                    continue;
                }
                let batch = GameEvent::Simultaneous {
                    events: commit.to_vec(),
                };
                let departs = commit.iter().any(|event| {
                    matches!(
                        event,
                        GameEvent::CardMoved {
                            from: Some(ZoneType::Battlefield),
                            ..
                        }
                    )
                });
                match before {
                    // "One or more ... leave" looks back to the board before
                    // the whole batch (CR 603.10a).
                    Some(before) if departs => {
                        let lookback =
                            departures.get_or_insert_with(|| DepartureSources::new(self, before));
                        self.check_triggers_for_event(
                            &batch,
                            &sources,
                            Some(Lookback::Departure(lookback)),
                            &[],
                        );
                    }
                    _ => self.check_triggers_for_event(&batch, &sources, None, &[]),
                }
            }
            self.state.recycle_pending_events(events);
        }
    }

    /// "Whenever [a permanent] is dealt damage" counts one occurrence per
    /// damaged permanent across simultaneous sources (CR 510.2). Matched
    /// before state-based actions, so a permanent dealt lethal damage still
    /// triggers its own ability.
    fn check_recipient_damage_triggers(&mut self, events: &[GameEvent]) {
        if !events.iter().any(|event| {
            matches!(
                event,
                GameEvent::DamageDealt {
                    target: DamageTarget::Permanent(_),
                    ..
                }
            )
        }) {
            return;
        }
        let sources = self.indexed_sources(EventMask::of(EventKind::PermanentDealtDamage));
        if sources.is_empty() {
            return;
        }
        // Each damaged permanent's total, and whether all of it was combat
        // damage, in first-damaged order.
        let mut totals: Vec<DamagedPermanent> = Vec::new();
        for event in events {
            let GameEvent::DamageDealt {
                target: DamageTarget::Permanent(permanent),
                amount,
                combat,
                excess,
                ..
            } = event
            else {
                continue;
            };
            let Some(object) = self.state.permanents[*permanent].as_ref().map(|p| p.object) else {
                continue;
            };
            match totals.iter_mut().find(|damaged| damaged.object == object) {
                Some(damaged) => {
                    damaged.amount = damaged.amount.saturating_add(*amount as i32);
                    damaged.combat &= *combat;
                    damaged.excess = damaged.excess.saturating_add(*excess);
                }
                None => totals.push(DamagedPermanent {
                    object,
                    amount: *amount as i32,
                    combat: *combat,
                    excess: *excess,
                }),
            }
        }
        let batch: Arc<[DamagedPermanent]> = totals.into();
        let mut matches = TriggerMatches::default();
        for (index, damaged) in batch.iter().enumerate() {
            let event = GameEvent::PermanentDealtDamage {
                object: damaged.object,
                amount: damaged.amount,
                batch: Arc::clone(&batch),
                index,
            };
            self.check_triggers_with_matches(&event, &sources, None, &[], &mut matches);
        }
    }

    /// Match printed and granted triggers against the selected source snapshot.
    fn firing_triggers<'a>(
        &self,
        event: &GameEvent,
        sources: impl IntoIterator<Item = &'a TriggerSourceSnapshot>,
        accepts: impl Fn(&TriggerCondition) -> bool,
        matches: &mut TriggerMatches,
    ) -> Vec<FiredTrigger<'a>> {
        let mut fired = Vec::new();
        for source in sources {
            let face = self
                .source_face(source.object, source.definition)
                .expect("source face");
            let printed = source.printed_abilities(face);
            let granted = source.granted_abilities();
            for (origin, ability) in trigger_abilities(printed, granted) {
                let TriggeredAbility {
                    condition, program, ..
                } = ability;
                if source.discarded && !trigger_functions_in_hand(condition) {
                    continue;
                }
                let Some((leaf, limit, entry_filter)) =
                    self.match_trigger_wrappers(condition, event, source.object, source.controller)
                else {
                    continue;
                };
                let key = origin.key(source);
                let once = condition.once();
                if once && self.trigger_spent(source.object, key) {
                    continue;
                }
                // A wholly optional once-per-turn ability stops triggering
                // after its option is taken. Unlike "triggers only once,"
                // matching the event does not itself spend the use.
                // A target clause around the option (Carpet of Flowers) keeps the
                // limit: no target is chosen for a trigger that cannot happen.
                // The option may sit under a target clause and an `If` that
                // keeps a zero-sized use from being offered.
                fn is_once_on_use(effects: &[Effect]) -> bool {
                    match effects {
                        [Effect::MayOnceEachTurn { .. }] => true,
                        [Effect::TargetClause { effects, .. }] => is_once_on_use(effects),
                        [Effect::If {
                            then, otherwise, ..
                        }] => otherwise.is_empty() && is_once_on_use(then),
                        _ => false,
                    }
                }
                let once_on_use =
                    matches!(program, Program::Effects(effects) if is_once_on_use(effects));
                // The option's own use is spent when it is taken, not here:
                // only an explicit `OnceEachTurn` wrapper spends on matching.
                if limit
                    .or(once_on_use.then_some(1))
                    .is_some_and(|max| self.once_each_turn_reached(key, max))
                {
                    continue;
                }
                let rule = ability.trigger_rule();
                // A batch may yield many occurrences. Analyze a grant or edited
                // face only on the first match, then reuse it for every member.
                let mut context_reads = None;
                let mut emitted = false;
                let owner = TriggerOwner {
                    object: source.object,
                    controller: source.controller,
                    present: true,
                    // CR 607.2a, 607.5: a linked exile must share the ability set.
                    set: Some(match key.set {
                        AbilitySet::Printed(face) => Self::printed_set(face),
                        acquired => acquired,
                    }),
                    entry_filter,
                    remembered: &[],
                };
                // CR 603.2d: coverage is shared, but each occurrence has its own cause.
                let mut counts = None;
                let single_trigger = once || limit == Some(1);
                let mut trigger_count = |member: &TriggerMember| {
                    if single_trigger {
                        return 1;
                    }
                    let counts =
                        counts.get_or_insert_with(|| self.additional_trigger_counts(source));
                    let creature_dies = counts.on_creature_dies > 0
                        && self.creature_dying_causes_trigger(condition, owner, event, member);
                    1 + counts.for_event(
                        creature_dies,
                        is_creature_attacking_event(event),
                        is_life_gain_by(event, source.controller),
                    ) + self
                        .additional_zone_transition_times(source, condition, owner, event, member)
                };
                self.collect_occurrences(
                    leaf,
                    event,
                    owner,
                    matches,
                    &mut |leaf, member, cause| {
                        if !accepts(leaf) || single_trigger && emitted {
                            return;
                        }
                        if let GameEvent::PermanentTargeted {
                            permanent,
                            by_controller,
                            ..
                        } = event
                        {
                            if ability.is_ward()
                                && self.ward_triggers_suppressed(*permanent, *by_controller)
                            {
                                return;
                            }
                        }
                        let context_mask = *context_reads.get_or_insert_with(|| match origin {
                            TriggerAbility::Printed(index) => {
                                default_content_pack().trigger_reads(source.definition, face, index)
                            }
                            TriggerAbility::Granted(_) => rule.context_reads(),
                        });
                        let context = self.trigger_context(
                            leaf,
                            context_mask.reads(ContextMask::TRIGGERING_OBJECT),
                            &member,
                            event,
                        );
                        let remembered = self.member_remembered(
                            &member,
                            event,
                            context_mask.reads(ContextMask::REMEMBERED),
                        );
                        if rule.intervening_if.is_some_and(|condition| {
                            let announced_x = match leaf {
                                TriggerCondition::EntersTheBattlefield {
                                    subject: TriggerSubject::This,
                                    ..
                                } => Some(
                                    self.entering_spell(source.object, event)
                                        .map_or(0, |spell| i32::from(spell.x)),
                                ),
                                _ => None,
                            };
                            !self.check_intervening_if(
                                condition,
                                source.controller,
                                source.object,
                                context,
                                announced_x,
                                &remembered,
                            )
                        }) {
                            return;
                        }
                        let count = trigger_count(&member);
                        fired.extend(std::iter::repeat_n(
                            FiredTrigger {
                                cause,
                                source,
                                ability: origin,
                                reads_cast_origin: context_mask
                                    .reads(ContextMask::SOURCE_CAST_ORIGIN),
                                context,
                                remembered,
                                player: self.event_player(leaf, event, &member, || {
                                    context_mask.reads(ContextMask::TRIGGERING_EVENT_VALUE)
                                }),
                                amount: event_amount(event, &member),
                                limit,
                                once,
                                follows_departure: self.trigger_follows_departure(
                                    leaf,
                                    source.object,
                                    source.lki.as_deref(),
                                    event,
                                    &member,
                                ),
                            },
                            count,
                        ));
                        emitted = true;
                    },
                );
            }
        }

        fired
    }

    /// CR 603.2h: whether this exact incarnation already put the ability on the stack.
    fn trigger_spent(&self, source: ObjectId, key: AbilityKey) -> bool {
        self.lookup_current_permanent(source)
            .ok()
            .and_then(|id| self.state.permanents[id].as_ref())
            .is_some_and(|permanent| permanent.spent_triggers().contains(&(key.set, key.slot)))
    }

    fn trigger_follows_departure(
        &self,
        leaf: &TriggerCondition,
        source: ObjectId,
        lki: Option<&PermanentLki>,
        event: &GameEvent,
        member: &TriggerMember,
    ) -> bool {
        let Some(subject) = leaf.departure_subject() else {
            return false;
        };
        // CR 400.7e follows the object that triggered this occurrence, not
        // just any object that moved in the same event.
        let source_moved = match (event, member) {
            (GameEvent::DeathBatch { .. }, TriggerMember::Cards(departed)) => {
                departed.contains(&source)
            }
            (GameEvent::PermanentSacrificed { object_id, .. }, _) => *object_id == source,
            _ => event.departed_object() == Some(source),
        };
        source_moved
            // CR 400.7f also covers an Aura that goes to the graveyard after
            // its host leaves. Equipment does not get that exception.
            || (matches!(subject, TriggerSubject::Attached)
                && lki.or_else(|| self.object_lki(source)).map_or_else(
                    || {
                        self.lookup_current_permanent(source)
                            .is_ok_and(|id| self.layer_view(id).has_subtype("Aura"))
                    },
                    |lki| lki.battlefield.subtypes.iter().any(|subtype| subtype == "Aura"),
                ))
    }

    /// CR 603.2g: an entry the battlefield's `SuppressEntersTriggers` statics
    /// cover triggers nothing, whether matched alone or inside a batch.
    fn entry_triggers_suppressed(&self, event: &GameEvent) -> bool {
        let GameEvent::CardMoved {
            object_id,
            to: ZoneType::Battlefield,
            ..
        } = event
        else {
            return false;
        };
        self.may_have_board_feature(BoardFeature::SuppressEnters)
            && self
                .lookup_current_permanent(*object_id)
                .ok()
                .is_some_and(|id| {
                    self.has_functioning_static(None, |source, ability| {
                        matches!(ability, crate::state::card::StaticAbility::SuppressEntersTriggers(predicate)
                        if self.permanent_matches_predicate(id, predicate, Asker::Source(source.object)))
                    })
                })
    }

    /// CR 702.21a, 603.2: a `SuppressWardTriggers` static of the targeting
    /// player keeps the targeted permanent's ward from triggering.
    fn ward_triggers_suppressed(&self, id: PermanentId, by_controller: PlayerId) -> bool {
        self.may_have_board_feature(BoardFeature::SuppressWardTriggers)
            && self.with_layer_board(|board| {
                self.has_functioning_static_on_board(board, Some(by_controller), |holder, ability| {
                    matches!(ability, StaticAbility::SuppressWardTriggers(predicate)
                        if self.permanent_matches_predicate_on_board(id, predicate, Asker::Source(holder.object), board))
                })
            })
    }

    fn check_triggers_for_event(
        &mut self,
        event: &GameEvent,
        sources: &[TriggerSourceSnapshot],
        before_move: Option<Lookback<'_, '_>>,
        graveyard_arrivals: &[ObjectId],
    ) {
        self.check_triggers_with_matches(
            event,
            sources,
            before_move,
            graveyard_arrivals,
            &mut TriggerMatches::default(),
        );
    }

    fn check_triggers_with_matches(
        &mut self,
        event: &GameEvent,
        sources: &[TriggerSourceSnapshot],
        before_move: Option<Lookback<'_, '_>>,
        graveyard_arrivals: &[ObjectId],
        matches: &mut TriggerMatches,
    ) {
        if self.entry_triggers_suppressed(event) {
            return;
        }
        #[cfg(feature = "benchmark")]
        crate::benchmark_layers::record(|m| {
            m.trigger_sources += (sources.len()
                + match &before_move {
                    Some(Lookback::Control(before)) => before.len(),
                    Some(Lookback::Departure(before)) => before.matching(event).count(),
                    None => 0,
                }) as u64
        });
        self.graveyard_triggers(event, graveyard_arrivals, matches);
        self.cast_triggers(event);
        self.delayed_triggers_for_event(event, matches);
        let fired = if let Some(before_move) = before_move {
            let looks_back = |leaf: &TriggerCondition| match event {
                GameEvent::ControlChanged { .. } => matches!(
                    leaf,
                    TriggerCondition::ControlChanged {
                        from: Actor::You,
                        ..
                    }
                ),
                _ => leaf.is_battlefield_departure(),
            };
            let mut fired = match before_move {
                Lookback::Control(before) => {
                    self.firing_triggers(event, before, looks_back, matches)
                }
                Lookback::Departure(before) => {
                    self.firing_triggers(event, before.matching(event), looks_back, matches)
                }
            };
            fired.extend(self.firing_triggers(event, sources, |leaf| !looks_back(leaf), matches));
            // Keep occurrence IDs in source and ability order across both views.
            fired.sort_by_key(|trigger| (trigger.source.object, trigger.ability));
            fired
        } else {
            self.firing_triggers(event, sources, |_| true, matches)
        };

        #[cfg(feature = "benchmark")]
        crate::benchmark_layers::record(|m| m.triggers_found += fired.len() as u64);
        let mut source_lki: Option<(&TriggerSourceSnapshot, Option<Arc<PermanentLki>>)> = None;
        for FiredTrigger {
            cause,
            context,
            remembered,
            player,
            amount,
            limit,
            once,
            follows_departure,
            source,
            ability,
            reads_cast_origin,
        } in fired
        {
            // A modal spell's chosen modes (CR 700.2d) are fixed as it is cast,
            // so a counter can't change them.
            let modes = match event {
                GameEvent::SpellCast { object_id, .. } if self.spell_is_modal(*object_id) => self
                    .spell_on_stack(*object_id)
                    .map_or(0, |spell| spell.bound.mode_count() as u8),
                _ => 0,
            };
            let source_object = source.object;
            let attacker = match event {
                GameEvent::AttackersDeclared { attackers, .. } => attackers
                    .iter()
                    .copied()
                    .find(|id| self.permanent_object(*id) == Some(source.object)),
                _ => None,
            };
            if once {
                let key = ability.key(source);
                if self.trigger_spent(source.object, key) {
                    continue;
                }
                if let Ok(id) = self.lookup_current_permanent(source.object) {
                    if let Some(permanent) = self.state.permanents[id].as_mut() {
                        permanent.spend_trigger((key.set, key.slot));
                    }
                }
            }
            if let Some(max) = limit {
                let key = ability.key(source);
                if self.once_each_turn_reached(key, max) {
                    continue;
                }
                self.spend_once_each_turn(key);
            }
            // One source's triggers share its facts.
            if !matches!(&source_lki, Some((captured, _)) if std::ptr::eq(*captured, source)) {
                source_lki = Some((source, source.fired_lki(self)));
            }
            let mut trigger = ability.pending(self.next_trigger_id(), source);
            trigger.follows_departure = follows_departure;
            trigger.triggering_amount = amount;
            trigger.triggering_modes = modes;
            trigger.source_lki = source_lki.as_ref().and_then(|(_, lki)| lki.clone());
            trigger.context = context;
            trigger.remembered = remembered;
            trigger.player = player;
            trigger.attacker = attacker;
            // CR 508.1, 608.2c: "the player or planeswalker it's attacking"
            // is fixed when the attack is declared.
            trigger.attacked = attacker.and_then(|id| {
                self.state
                    .combat
                    .as_ref()
                    .and_then(|combat| combat.defender(id))
            });
            // CR 702.29: cycling {X}'s trigger knows the X it was paid with.
            if let GameEvent::CardCycled { x, .. } = event {
                trigger.x = i32::from(*x);
            }
            // CR 702.37e, 107.3: a turned-face-up trigger knows the X it was paid with.
            if let GameEvent::PermanentTurnedFaceUp { x, .. } = event {
                trigger.x = i32::from(*x);
            }
            // CR 701.37c: "monstrosity X" abilities read the X it became monstrous with.
            if let GameEvent::BecameMonstrous { amount, .. } = event {
                trigger.x = *amount;
            }
            // CR 400.7d, 702.190: other triggers also remember the spell's
            // announced costs. CR 707.10: a copy retains the cast choice.
            if let Some(spell) = self.state.spell_entry(source_object) {
                trigger.announced_costs = spell.announced_costs.clone();
                if Self::is_entry_event(source_object, event) {
                    trigger.x = i32::from(spell.x);
                    trigger.spent = spell.payment.clone().unwrap_or_default();
                }
                if let Some(keyword) = spell.cast_keyword {
                    trigger.spent.cast_with(keyword);
                }
                if let (true, Some(from)) = (reads_cast_origin, spell.cast_origin()) {
                    trigger.spent.record_cast_origin(from);
                }
            }
            if let Some(fact) = cause {
                self.presentation_trigger_cause(trigger.id, fact);
            }
            self.state.pending_triggers_mut().push(trigger);
        }
    }

    fn collect_occurrences(
        &self,
        condition: &TriggerCondition,
        event: &GameEvent,
        owner: TriggerOwner<'_>,
        matches: &mut TriggerMatches,
        emit: &mut dyn FnMut(&TriggerCondition, TriggerMember, Option<FactId>),
    ) {
        let TriggerOwner {
            object: source_object,
            controller: source_controller,
            present: source_was_on_battlefield,
            entry_filter,
            ..
        } = owner;
        let matches_kind = |kind: AttackedKind, target| match (kind, target) {
            (AttackedKind::Any, _) => true,
            (AttackedKind::Monarch, AttackTarget::Player(player)) => {
                self.state.monarch == Some(player)
            }
            (AttackedKind::EnchantedPlayer, AttackTarget::Player(player)) => {
                self.enchanted_player(source_object) == Some(player)
            }
            (
                AttackedKind::Player | AttackedKind::PlayerOrPlaneswalker,
                AttackTarget::Player(_),
            ) => true,
            (AttackedKind::PlayerOrPlaneswalker, AttackTarget::Permanent(object)) => self
                .lookup_current_permanent(object)
                .is_ok_and(|id| self.characteristics(id).types.is_planeswalker()),
            _ => false,
        };
        let matches_subject =
            |subject: &TriggerSubject, id| self.subject_matches_permanent(subject, owner, id);
        let matches_predicate = |id, predicate: &crate::state::predicate::CardPredicate| {
            self.permanent_matches_predicate(id, predicate, Asker::Source(source_object))
        };
        let mut emit_moves = |cards: Vec<ObjectId>, end| {
            if !cards.is_empty() {
                let cause = self.presentation_moved_cause(&cards, end);
                emit(condition, TriggerMember::Cards(cards), cause);
            }
        };
        match (condition, event) {
            (TriggerCondition::AnyOf(alternatives), _) => {
                for alternative in alternatives {
                    if !condition_event_kinds(alternative).contains(event.kind()) {
                        continue;
                    }
                    let Some((leaf, _, inner_filter)) = self.match_trigger_wrappers(
                        alternative,
                        event,
                        source_object,
                        source_controller,
                    ) else {
                        continue;
                    };
                    let Some(combined_filter) = entry_filter.combine(inner_filter) else {
                        continue;
                    };
                    let mut matched = false;
                    self.collect_occurrences(
                        leaf,
                        event,
                        TriggerOwner {
                            entry_filter: combined_filter,
                            ..owner
                        },
                        matches,
                        &mut |leaf, member, cause| {
                            matched = true;
                            emit(leaf, member, cause);
                        },
                    );
                    if matched {
                        break;
                    }
                }
            }
            (
                TriggerCondition::AttacksUnblocked {
                    subject,
                    per,
                    attacked,
                    attacked_kind,
                },
                GameEvent::AttackersUnblocked { player, attackers },
            ) => {
                let defender = self.next_player(*player);
                let matching = attackers.iter().filter_map(|&(id, target)| {
                    (matches_subject(subject, id)
                        && match target {
                            Some(target) => {
                                attacked.includes(source_controller, defender)
                                    && matches_kind(*attacked_kind, target)
                            }
                            // CR 506.4c: the attacker may have lost its planeswalker defender.
                            None => attacked.is_any() && attacked_kind.is_any(),
                        })
                    .then_some(id)
                });
                for_each_attack_match(*per, matching, |member| emit(condition, member, None));
            }
            (
                TriggerCondition::Attacks {
                    subject,
                    per,
                    attackers: size,
                    attacked,
                    attacked_kind,
                    nth,
                },
                GameEvent::AttackersDeclared {
                    attackers,
                    player,
                    permanent_defenders,
                    total_power,
                    earlier_max_power,
                },
            ) => {
                let permanent_defenders = permanent_defenders
                    .as_deref()
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                // For "this creature trains", its exact appearance is the only candidate.
                // Membership in the eligible set also proves it was declared as an attacker.
                let source;
                let candidates =
                    if *size == AttackSize::WithGreaterPower && *subject == TriggerSubject::This {
                        source = self.state.permanent_of(source_object);
                        source.as_slice()
                    } else {
                        attackers
                    };
                let defender = self.next_player(*player);
                let destination = |id| {
                    permanent_defenders
                        .iter()
                        .find_map(|&(source, target)| (source == id).then_some(target))
                        .unwrap_or(AttackTarget::Player(defender))
                };
                // Only the threshold can stop early. Remember every matching
                // attacker for the intervening-if check at resolution.
                let batch_matches = match *size {
                    AttackSize::Alone => attackers.len() == 1,
                    AttackSize::AtLeast(n) => attackers.len() >= usize::from(n),
                    AttackSize::Exact(n) => attackers.len() == usize::from(n),
                    AttackSize::TotalPowerAtLeast(n) => *total_power >= n,
                    AttackSize::MatchingAtLeast(n) => {
                        attackers
                            .iter()
                            .filter(|&&id| matches_subject(subject, id))
                            .take(usize::from(n))
                            .count()
                            == usize::from(n)
                    }
                    AttackSize::AtLeastAtPlayerAndPlaneswalkers(n) => {
                        attackers
                            .iter()
                            .filter(|&&id| {
                                self.attack_target_is_player_or_planeswalker(
                                    destination(id),
                                    source_controller,
                                )
                            })
                            .take(usize::from(n))
                            .count()
                            == usize::from(n)
                    }
                    AttackSize::Any
                    | AttackSize::AloneAtDefender
                    | AttackSize::AtLeastAtDefender(_)
                    | AttackSize::WithGreaterPower => true,
                };
                if !batch_matches || !attacked.includes(source_controller, defender) {
                    return;
                }
                let matching = candidates.iter().copied().filter(|&id| {
                    let kind_matches = |target| matches_kind(*attacked_kind, target);
                    let candidate_matches = match *size {
                        AttackSize::AloneAtDefender => {
                            let target = destination(id);
                            kind_matches(target)
                                && !attackers
                                    .iter()
                                    .any(|&other| other != id && destination(other) == target)
                        }
                        AttackSize::AtLeastAtDefender(n) => {
                            let target = destination(id);
                            kind_matches(target)
                                && attackers
                                    .iter()
                                    .filter(|&&other| destination(other) == target)
                                    .take(usize::from(n))
                                    .count()
                                    == usize::from(n)
                        }
                        _ => attacked_kind.is_any() || kind_matches(destination(id)),
                    };
                    if *size == AttackSize::WithGreaterPower
                        && !matches
                            .training_attackers
                            .get_or_insert_with(|| self.training_attackers(attackers))
                            .contains(&id)
                    {
                        return false;
                    }
                    // A total-power size counts its own qualifying
                    // declarations; only the first is known without a log.
                    let ordinal_matches = |ordinal| match *size {
                        AttackSize::TotalPowerAtLeast(n) => {
                            debug_assert_eq!(
                                ordinal, 1,
                                "only the first total-power attack is tracked"
                            );
                            ordinal == 1 && *earlier_max_power < n
                        }
                        _ => self
                            .permanent_object(id)
                            .is_some_and(|object| self.state.turn.attack_count(object) == ordinal),
                    };
                    candidate_matches
                        && nth.is_none_or(ordinal_matches)
                        && matches_subject(subject, id)
                });
                match per {
                    Per::Object if matches!(size, AttackSize::Exact(_)) => {
                        for id in matching {
                            let others = attackers.iter().copied().filter(|&o| o != id).collect();
                            emit(condition, TriggerMember::AttackerWith(id, others), None);
                        }
                    }
                    _ => for_each_attack_match(*per, matching, |member| {
                        emit(condition, member, None)
                    }),
                }
            }
            (
                TriggerCondition::Blocks { subject, attacker },
                GameEvent::BlocksAssigned(assignments),
            ) => {
                for assignment in assignments {
                    let Some((blocker, status)) = assignment.blocker else {
                        continue;
                    };
                    if status == BlockerStatus::EnteredBlocking
                        || !matches_subject(subject, blocker)
                    {
                        continue;
                    }
                    let bound = match attacker {
                        None if status == BlockerStatus::NewlyBlocking => blocker,
                        Some(predicate) if matches_predicate(assignment.attacker, predicate) => {
                            assignment.attacker
                        }
                        _ => continue,
                    };
                    emit(condition, TriggerMember::Combatant(bound), None);
                }
            }
            (
                TriggerCondition::BecomesBlocked { subject, by },
                GameEvent::BlocksAssigned(assignments),
            ) => {
                for assignment in assignments {
                    if !matches_subject(subject, assignment.attacker) {
                        continue;
                    }
                    let bound = match (by, assignment.blocker) {
                        (None, _) if assignment.became_blocked => assignment.attacker,
                        (Some(predicate), Some((blocker, _)))
                            if matches_predicate(blocker, predicate) =>
                        {
                            blocker
                        }
                        _ => continue,
                    };
                    emit(condition, TriggerMember::Combatant(bound), None);
                }
            }
            (
                TriggerCondition::Dies {
                    subject: TriggerSubject::GreatestPower(subject),
                    ..
                },
                GameEvent::DeathBatch { deaths },
            ) => {
                // One trigger per qualifying creature, ties included
                // (CR 603.10a): each is judged against the board as it was
                // immediately before the whole batch left.
                let mut greatest_power = [None; 2];
                for death in deaths {
                    if !self.subject_matches_moved(
                        subject,
                        source_object,
                        source_controller,
                        source_was_on_battlefield,
                        (death.arrival, death.controller),
                        Some(death.departed),
                    ) {
                        continue;
                    }
                    let Some(creature) = self
                        .object_lki(death.departed)
                        .filter(|lki| lki.was_creature())
                    else {
                        continue;
                    };
                    let greatest = &mut greatest_power[death.controller.0];
                    if greatest.is_none() {
                        *greatest = self.greatest_power_before_deaths(death.controller, deaths);
                    }
                    if *greatest == Some(creature.power) {
                        emit_moves(vec![death.departed], MoveEnd::Departed);
                    }
                }
            }
            (
                TriggerCondition::Dies {
                    subject,
                    per: Per::Batch,
                },
                GameEvent::DeathBatch { deaths },
            ) => {
                let matching: Vec<ObjectId> = deaths
                    .iter()
                    .filter(|death| {
                        self.subject_matches_moved(
                            subject,
                            source_object,
                            source_controller,
                            source_was_on_battlefield,
                            (death.arrival, death.controller),
                            Some(death.departed),
                        )
                    })
                    // Death triggers read the creatures as they last existed on
                    // the battlefield (CR 603.10a, 608.2h).
                    .map(|death| death.departed)
                    .collect();
                emit_moves(matching, MoveEnd::Departed);
            }
            (
                TriggerCondition::Discards {
                    who,
                    per: Per::Batch,
                    card,
                },
                GameEvent::CardsDiscarded { player, cards },
            ) => {
                if !who.includes(source_controller, *player) {
                    return;
                }
                let matching: Vec<ObjectId> = cards
                    .iter()
                    .copied()
                    .filter(|&discarded| {
                        self.subject_matches_moved(
                            card,
                            source_object,
                            source_controller,
                            source_was_on_battlefield,
                            (discarded, *player),
                            None,
                        )
                    })
                    .collect();
                emit_moves(matching, MoveEnd::Arrived);
            }
            (
                TriggerCondition::LeavesGraveyard {
                    whose,
                    predicate,
                    per,
                },
                GameEvent::CardsLeftGraveyard { owner, cards },
            ) => {
                if !whose.includes(source_controller, *owner) {
                    return;
                }
                let matching = cards.iter().copied().filter(|&card| {
                    self.recorded_object_matches_predicate(
                        card,
                        predicate,
                        Asker::Source(source_object),
                    )
                });
                match per {
                    Per::Object => {
                        for card in matching {
                            emit_moves(vec![card], MoveEnd::Departed);
                        }
                    }
                    Per::Batch => emit_moves(matching.collect(), MoveEnd::Departed),
                }
            }
            (TriggerCondition::PutIntoLibrary, GameEvent::CardsPutIntoLibrary { cards }) => {
                emit_moves(
                    cards.iter().map(|&(card, _)| card).collect(),
                    MoveEnd::Departed,
                );
            }
            (
                TriggerCondition::PutIntoExile {
                    from,
                    whose,
                    predicate,
                    include_tokens,
                    controlled_on_battlefield,
                },
                GameEvent::CardsExiled { cards },
            ) => {
                let matching: Vec<_> = cards
                    .iter()
                    .filter(|moved| from.contains(moved.from))
                    .filter(|moved| moved.is_card || *include_tokens)
                    .filter(|moved| {
                        if whose.is_any() {
                            return true;
                        }
                        if *controlled_on_battlefield && moved.from == ZoneType::Battlefield {
                            return whose.includes(source_controller, moved.controller);
                        }
                        self.state
                            .objects
                            .provenance(moved.arrived)
                            .is_some_and(|(_, owner, _)| whose.includes(source_controller, owner))
                    })
                    .filter(|moved| {
                        predicate.is_default()
                            || self.recorded_object_matches_predicate(
                                moved.departed,
                                predicate,
                                Asker::Source(source_object),
                            )
                    })
                    .map(|moved| moved.arrived)
                    .collect();
                emit_moves(matching, MoveEnd::Arrived);
            }
            (
                TriggerCondition::DealsCombatDamage {
                    subject,
                    to: Some(to),
                    per: Per::Object,
                },
                GameEvent::CombatDamageToPlayers { hits },
            ) => {
                for hit in hits {
                    if self.hit_matches(hit, subject, *to, owner) {
                        emit(condition, TriggerMember::CombatHit(*hit), None);
                    }
                }
            }
            // "One or more [subject] deal combat damage to a player": once
            // for each player they hit, with the damage they dealt in total.
            (
                TriggerCondition::DealsCombatDamage {
                    subject,
                    to: Some(to),
                    per: Per::Batch,
                },
                GameEvent::CombatDamageToPlayers { hits },
            ) => {
                let mut batches: Vec<CombatPlayerHit> = Vec::new();
                for hit in hits {
                    if !self.hit_matches(hit, subject, *to, owner) {
                        continue;
                    }
                    match batches.iter_mut().find(|b| b.recipient == hit.recipient) {
                        Some(batch) => batch.amount += hit.amount,
                        None => batches.push(*hit),
                    }
                }
                for batch in batches {
                    emit(condition, TriggerMember::CombatHit(batch), None);
                }
            }
            (
                TriggerCondition::DealsCombatDamage {
                    subject,
                    to: None,
                    per: Per::Object,
                },
                GameEvent::CombatDamageTotals { dealt },
            ) => {
                for &(dealer, amount) in dealt {
                    if self.subject_matches_damage_source(subject, owner, dealer) {
                        emit(condition, TriggerMember::CombatTotal(dealer, amount), None);
                    }
                }
            }
            (
                TriggerCondition::DealsDamage {
                    per: Per::Batch,
                    min_amount,
                    max_amount,
                    ..
                },
                _,
            ) => {
                if let GameEvent::Simultaneous { events } = event {
                    let matching = events.iter().filter(|inner| {
                        matches!(inner, GameEvent::DamageDealt { .. })
                            && self.batch_member_fires(condition, owner, inner)
                    });
                    let total = matching
                        .clone()
                        .filter_map(|inner| match inner {
                            GameEvent::DamageDealt { amount, .. } => Some(*amount as i32),
                            _ => None,
                        })
                        .fold(0i32, i32::saturating_add);
                    if total > 0
                        && min_amount.is_none_or(|min| total as u32 >= min)
                        && max_amount.is_none_or(|max| total as u32 <= max)
                    {
                        let cause = self.presentation_simultaneous_cause(matching);
                        emit(condition, TriggerMember::DamageTotal(total), cause);
                    }
                }
            }
            _ if condition_event_kinds(condition) == EventMask::of(EventKind::Simultaneous) => {
                if let GameEvent::Simultaneous { events } = event {
                    let mut fired = events
                        .iter()
                        .filter(|inner| self.batch_member_fires(condition, owner, inner))
                        .peekable();
                    if fired.peek().is_none() {
                        return;
                    }
                    if matches!(
                        condition,
                        TriggerCondition::EntersTheBattlefield { .. }
                            | TriggerCondition::PutIntoGraveyard { .. }
                            | TriggerCondition::BecomesUntapped { .. }
                    ) {
                        let cause = self.presentation_simultaneous_cause(fired.clone());
                        let objects = fired
                            .filter_map(|inner| match inner {
                                GameEvent::CardMoved { object_id, .. } => Some(*object_id),
                                GameEvent::PermanentUntapped { permanent } => {
                                    self.permanent_object(*permanent)
                                }
                                _ => None,
                            })
                            .collect();
                        emit(condition, TriggerMember::Cards(objects), cause);
                    } else {
                        let cause = self.presentation_simultaneous_cause(fired);
                        emit(condition, TriggerMember::Event, cause);
                    }
                }
            }
            (
                TriggerCondition::IsDealtDamage {
                    subject,
                    kind,
                    min_amount,
                    excess_only,
                    per,
                },
                GameEvent::PermanentDealtDamage { batch, index, .. },
            ) => {
                let qualifies = |damaged: &DamagedPermanent| {
                    kind.includes(damaged.combat)
                        && (!excess_only || damaged.excess > 0)
                        && min_amount.is_none_or(|min| {
                            u32::try_from(damaged.amount).is_ok_and(|amount| amount >= min)
                        })
                        && self.subject_matches_damage_source(subject, owner, damaged.object)
                };
                let fires = match per {
                    Per::Object => qualifies(&batch[*index]),
                    Per::Batch if batch.len() == 1 => qualifies(&batch[*index]),
                    // CR 603.2c. An earlier AnyOf alternative may have matched
                    // before we first visit this leaf. Start at recipient zero.
                    Per::Batch => {
                        matches.first_damage(owner, condition, || batch.iter().position(qualifies))
                            == Some(*index)
                    }
                };
                if fires {
                    debug_assert!(condition_event_kinds(condition).contains(event.kind()));
                    emit(condition, TriggerMember::Event, None);
                }
            }
            _ if self.trigger_condition_fires(condition, owner, event) => {
                debug_assert!(condition_event_kinds(condition).contains(event.kind()));
                emit(condition, TriggerMember::Event, None);
            }
            _ => {}
        }
    }

    /// Whether the moved card belongs to `whose` for a trigger controlled by
    /// `controller`: the zone it left is its owner's (CR 108.3, 404.1).
    fn entered_from_zone_of(&self, event: &GameEvent, whose: Actor, controller: PlayerId) -> bool {
        whose.is_any()
            || matches!(event, GameEvent::CardMoved { object_id, .. }
                if whose.includes(controller, self.state[*object_id].owner))
    }

    /// Whether the entry moved from `zone`, or was a spell cast from there
    /// (CR 400.7d).
    fn entered_or_cast_from(&self, event: &GameEvent, zone: ZoneType) -> bool {
        self.event_origin(event) == Some(zone)
            || matches!(event, GameEvent::CardMoved { object_id, .. }
                if self.state.spell_entry(*object_id)
                    .is_some_and(|entry| entry.cast_from == Some(zone)))
    }

    /// Whether this permanent was a spell somebody cast: a copy of a spell,
    /// a token, and a card put onto the battlefield were not (CR 707.10).
    /// A spell never changes controller, so whoever cast it controls it as
    /// it enters ("if you cast it").
    fn was_cast(&self, object: ObjectId) -> bool {
        self.state
            .spell_entry(object)
            .is_some_and(|entry| entry.payment.is_some())
    }

    /// Whether one event of a batch passes the trigger's per-entry wrappers
    /// and matches its leaf condition.
    fn batch_member_fires(
        &self,
        condition: &TriggerCondition,
        owner: TriggerOwner<'_>,
        member: &GameEvent,
    ) -> bool {
        let filter = owner.entry_filter;
        !self.entry_triggers_suppressed(member)
            && filter
                .from
                .is_none_or(|zone| self.event_origin(member) == Some(zone))
            && self.entered_from_zone_of(member, filter.from_owner, owner.controller)
            && filter
                .entered_or_cast_from
                .is_none_or(|zone| self.entered_or_cast_from(member, zone))
            && (!filter.was_created
                || matches!(
                    member,
                    GameEvent::CardMoved {
                        object_id,
                        from: None,
                        ..
                    } if self.state.objects.provenance(*object_id)
                        .is_some_and(|(_, _, kind)| kind == ObjectKind::Token)
                ))
            && (!filter.was_cast
                || matches!(member, GameEvent::CardMoved { object_id, .. }
                    if self.was_cast(*object_id)))
            && self.trigger_condition_fires(condition, owner, member)
    }

    /// Whether `member` of `event` is one the whole condition
    /// triggers on by itself.
    fn batch_member_causes_trigger(
        &self,
        condition: &TriggerCondition,
        owner: TriggerOwner<'_>,
        event: &GameEvent,
        member: &GameEvent,
    ) -> bool {
        let Some((leaf, _, filter)) =
            self.match_trigger_wrappers(condition, event, owner.object, owner.controller)
        else {
            return false;
        };
        let Some(entry_filter) = owner.entry_filter.combine(filter) else {
            return false;
        };
        let owner = TriggerOwner {
            entry_filter,
            ..owner
        };
        match leaf {
            TriggerCondition::AnyOf(alternatives) => alternatives
                .iter()
                .any(|inner| self.batch_member_causes_trigger(inner, owner, event, member)),
            leaf => self.batch_member_fires(leaf, owner, member),
        }
    }

    fn member_remembered(
        &self,
        member: &TriggerMember,
        event: &GameEvent,
        reads_remembered: bool,
    ) -> Vec<ObjectBinding> {
        if !reads_remembered {
            return Vec::new();
        }
        let objects: Vec<ObjectId> = match member {
            TriggerMember::AttackBatch(matching) | TriggerMember::AttackerWith(_, matching) => {
                matching
                    .iter()
                    .filter_map(|&id| self.permanent_object(id))
                    .collect()
            }
            TriggerMember::Cards(cards) => cards.clone(),
            TriggerMember::Event => match event {
                GameEvent::DamageDealt {
                    target: DamageTarget::Permanent(id),
                    ..
                } => self
                    .permanent_object(*id)
                    .or_else(|| self.departed_permanent_lki(*id).map(|lki| lki.object))
                    .into_iter()
                    .collect(),
                GameEvent::PermanentTargeted { permanent, .. } => {
                    self.permanent_object(*permanent).into_iter().collect()
                }
                // CR 611.2b: "that Aura" is the attachment that moved.
                GameEvent::PermanentAttached { attachment, .. } => {
                    self.permanent_object(*attachment).into_iter().collect()
                }
                GameEvent::ManifestedDread {
                    graveyard_cards, ..
                } => graveyard_cards.clone(),
                // CR 603.2, 707.10d: remember the cast occurrence even if redirected.
                GameEvent::SpellCast { targets, .. } => {
                    let mut objects = Vec::new();
                    for target in targets {
                        if let Some(object) = self.target_object(*target) {
                            if !objects.contains(&object) {
                                objects.push(object);
                            }
                        }
                    }
                    objects
                }
                _ => return Vec::new(),
            },
            _ => return Vec::new(),
        };
        objects
            .into_iter()
            .map(|object| ObjectBinding {
                object,
                selection: None,
                known_to: [PlayerId(0), PlayerId(1)]
                    .map(|viewer| self.view_for_seat(viewer).sees_printing(object)),
            })
            .collect()
    }

    pub(super) fn permanent_or_lki(&self, object: ObjectId) -> Option<PermanentId> {
        self.state
            .permanent_of(object)
            .or_else(|| self.object_lki(object).map(|lki| lki.permanent))
    }

    /// Bind the event object once so the intervening condition and the
    /// resulting stack ability read the same occurrence (CR 603.4).
    fn trigger_context(
        &self,
        condition: &TriggerCondition,
        reads_triggering: bool,
        member: &TriggerMember,
        event: &GameEvent,
    ) -> Option<Target> {
        match member {
            TriggerMember::Combatant(id) | TriggerMember::AttackerWith(id, _) => {
                return Some(Target::Permanent(*id));
            }
            TriggerMember::CombatHit(hit) if reads_triggering => {
                return self.permanent_or_lki(hit.source).map(Target::Permanent);
            }
            TriggerMember::CombatHit(_) => return None,
            // A declared batch is one player's attack (CR 508.1), so its first
            // attacker names the triggering controller.
            TriggerMember::AttackBatch(matching) if reads_triggering => {
                if let Some(&id) = matching.first() {
                    return Some(Target::Permanent(id));
                }
            }
            TriggerMember::CombatTotal(source, _) => {
                return self.permanent_or_lki(*source).map(Target::Permanent);
            }
            TriggerMember::Event
            | TriggerMember::AttackBatch(_)
            | TriggerMember::Cards(_)
            | TriggerMember::DamageTotal(_) => {}
        }
        match event {
            GameEvent::PermanentTargeted { by, .. }
            | GameEvent::PlayerTargeted { by, .. }
            | GameEvent::SpellTargeted { by, .. } => Some(*by),
            GameEvent::CrewsOrSaddles { target, .. } if reads_triggering => {
                Some(Target::Permanent(*target))
            }
            GameEvent::AbilityActivated {
                stack_ability: Some(id),
                ..
            } if reads_triggering => Some(Target::StackAbility(*id)),
            GameEvent::PermanentAttached { host, .. } if reads_triggering => {
                Some(Target::Permanent(*host))
            }
            GameEvent::ControlChanged { permanent, .. }
            | GameEvent::PermanentTapped { permanent, .. }
            | GameEvent::PermanentTransformed { permanent }
            | GameEvent::PermanentTurnedFaceUp { permanent, .. }
                if reads_triggering =>
            {
                Some(Target::Permanent(*permanent))
            }
            GameEvent::CardMoved {
                object_id,
                to: ZoneType::Battlefield,
                ..
            } if reads_triggering && matches!(condition, TriggerCondition::Transforms { .. }) => {
                self.permanent_or_lki(*object_id).map(Target::Permanent)
            }
            GameEvent::AbilityTriggered {
                ability,
                attacker: Some(_),
                ..
            } => Some(Target::StackAbility(*ability)),
            _ if !reads_triggering => None,
            GameEvent::SpellCast { object_id, .. } => Some(Target::StackSpell(*object_id)),
            // "Another creature" you sacrificed, as it last existed (CR 603.10a).
            GameEvent::PermanentSacrificed { object_id, .. } => {
                self.permanent_or_lki(*object_id).map(Target::Permanent)
            }
            GameEvent::LandPlayed { land, .. } => self
                .lookup_current_permanent(*land)
                .ok()
                .map(Target::Permanent),
            // "Destroy that creature" after "deals damage to a Vampire": the
            // damaged permanent, live or as it last existed.
            GameEvent::DamageDealt {
                target: DamageTarget::Permanent(permanent),
                ..
            } if matches!(
                condition,
                TriggerCondition::DealsDamage {
                    to: DamageRecipientFilter::Permanent(_)
                        | DamageRecipientFilter::OnlyTargetPermanent(_),
                    ..
                }
            ) =>
            {
                Some(Target::Permanent(*permanent))
            }
            GameEvent::CardMoved {
                object_id,
                to: ZoneType::Graveyard,
                ..
            } if matches!(condition, TriggerCondition::PutIntoGraveyard { .. }) => {
                Some(Target::GraveyardCard(*object_id))
            }
            // "That creature" / "that source" of a damage trigger: the dealing
            // permanent live or as it last existed, else the dealing spell,
            // as `subject_matches_damage_source` matched it.
            GameEvent::DamageDealt {
                source: Some(source),
                ..
            } => Some(
                self.permanent_or_lki(*source)
                    .map_or(Target::StackSpell(*source), Target::Permanent),
            ),
            GameEvent::PermanentDealtDamage { object, .. } => {
                self.permanent_or_lki(*object).map(Target::Permanent)
            }
            // "That creature" / "that permanent" of a counter trigger.
            GameEvent::CountersPut { permanent, .. } => Some(Target::Permanent(*permanent)),
            GameEvent::CardMoved {
                object_id,
                to: ZoneType::Battlefield,
                ..
            } => self
                .lookup_current_permanent(*object_id)
                .ok()
                .map(Target::Permanent),
            GameEvent::CardMoved {
                from: Some(ZoneType::Battlefield),
                ..
            } => event
                .departed_object()
                .and_then(|object| self.object_lki(object))
                .map(|lki| Target::Permanent(lki.permanent)),
            GameEvent::CardMoved {
                object_id,
                to: ZoneType::Graveyard,
                ..
            } => Some(Target::GraveyardCard(*object_id)),
            GameEvent::CardMoved {
                object_id,
                to: ZoneType::Exile,
                discarded: true,
                ..
            } => Some(Target::ExiledCard(*object_id)),
            GameEvent::AttackersDeclared { attackers, .. } if attackers.len() == 1 => {
                Some(Target::Permanent(attackers[0]))
            }
            _ => None,
        }
    }

    /// "That player" for a trigger whose event `leaf` matched `event`: the
    /// recipient of a combat hit, the caster, drawer or performer, whose
    /// graveyard a card was put into, or whose step it is. A permanent that
    /// dies, leaves, enters or is sacrificed binds its controller as it
    /// last existed, which an owner's graveyard need not share (Massacre
    /// Wurm and a stolen creature).
    fn event_player(
        &self,
        leaf: &TriggerCondition,
        event: &GameEvent,
        member: &TriggerMember,
        reads_event_value: impl FnOnce() -> bool,
    ) -> Option<PlayerId> {
        match event {
            GameEvent::PermanentTurnedFaceUp { by, .. } => Some(*by),
            GameEvent::DoorUnlocked { permanent, .. } => self.state.permanents[*permanent]
                .as_ref()
                .map(|p| p.controller),
            GameEvent::AttackersUnblocked { player, .. } => Some(*player),
            GameEvent::AttackersDeclared { player, .. } if reads_event_value() => Some(*player),
            GameEvent::BlocksAssigned(_) => match member {
                TriggerMember::Combatant(id) => {
                    self.state.permanents[*id].as_ref().map(|p| p.controller)
                }
                _ => None,
            },
            GameEvent::CombatDamageToPlayers { .. } => match member {
                TriggerMember::CombatHit(hit) => Some(hit.recipient),
                _ => None,
            },
            GameEvent::SpellCast { caster, .. } => Some(*caster),
            GameEvent::CardDrawn { player, .. } => Some(*player),
            GameEvent::LandPlayed { player, .. } => Some(*player),
            GameEvent::CardsDiscarded { player, .. } => Some(*player),
            GameEvent::LoyaltyAbilityActivated { player, .. }
            | GameEvent::CrimeCommitted { player }
            | GameEvent::AbilityActivated { player, .. }
            | GameEvent::CardCycled { player, .. }
            | GameEvent::CardPlotted { owner: player, .. } => Some(*player),
            GameEvent::LifeChanged { player, .. } => Some(*player),
            GameEvent::DamageDealt {
                target: DamageTarget::Player(player),
                ..
            } => Some(*player),
            GameEvent::PermanentSacrificed { controller, .. } => Some(*controller),
            GameEvent::CardMoved { controller, .. }
                if leaf.is_battlefield_departure()
                    || matches!(leaf, TriggerCondition::EntersTheBattlefield { .. }) =>
            {
                Some(*controller)
            }
            GameEvent::CardMoved {
                object_id: object,
                to: ZoneType::Graveyard,
                ..
            } => Some(self.state[*object].owner),
            GameEvent::StepStarted { .. } => Some(self.active_player()),
            _ => performed_action(event).map(|(player, _)| player),
        }
    }

    /// Extra occurrences for permanents entering or leaving the battlefield
    /// (CR 603.2d): one per covering static whose scope matches any entry or
    /// departure that caused the trigger, so a "one or more" batch repeats
    /// once per static, not once per permanent. A departure is read from its
    /// last known information (CR 603.10a).
    fn additional_zone_transition_times(
        &self,
        source: &TriggerSourceSnapshot,
        condition: &TriggerCondition,
        owner: TriggerOwner<'_>,
        event: &GameEvent,
        member: &TriggerMember,
    ) -> usize {
        use crate::state::card::AdditionalTriggerEvent;
        // The board after the event may have lost its doublers, so a source
        // captured before it answers for itself.
        let captured = source
            .transition_grantors
            .as_deref()
            .is_some_and(|grantors| !grantors.is_empty());
        if !captured && !self.layer_board().has_feature(BoardFeature::TriggerDoubler) {
            return 0;
        }
        let events = match event {
            GameEvent::Simultaneous { events } => events.as_slice(),
            event => std::slice::from_ref(event),
        };
        // (object, battlefield slot, controller, entering)
        let mut moving: Vec<(ObjectId, PermanentId, PlayerId, bool)> = Vec::new();
        for moved in events {
            match moved {
                GameEvent::CardMoved {
                    object_id,
                    from,
                    to: ZoneType::Battlefield,
                    controller,
                    ..
                } if *from != Some(ZoneType::Battlefield)
                    && self.batch_member_causes_trigger(condition, owner, event, moved) =>
                {
                    if let Ok(permanent) = self.lookup_current_permanent(*object_id) {
                        moving.push((*object_id, permanent, *controller, true));
                    }
                }
                GameEvent::CardMoved {
                    departed: Some(departed),
                    from: Some(ZoneType::Battlefield),
                    to,
                    ..
                } if *to != ZoneType::Battlefield
                    && self.batch_member_causes_trigger(condition, owner, event, moved) =>
                {
                    if let Some(lki) = self.object_lki(*departed) {
                        moving.push((*departed, lki.permanent, lki.controller, false));
                    }
                }
                GameEvent::DeathBatch { .. } => {
                    if let TriggerMember::Cards(departed) = member {
                        for &object in departed {
                            if let Some(lki) = self.object_lki(object) {
                                moving.push((object, lki.permanent, lki.controller, false));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if moving.is_empty() {
            return 0;
        }
        let mut times = 0;
        let mut count =
            |grantor: &super::functioning_abilities::StaticSource,
             additional: &crate::state::card::AdditionalTriggers| {
                let (scope, leaves) = match &additional.on {
                    Some(AdditionalTriggerEvent::Enters(scope)) => (scope, false),
                    Some(AdditionalTriggerEvent::EntersOrLeaves(scope)) => (scope, true),
                    _ => return,
                };
                let covered = moving
                    .iter()
                    .any(|&(object, permanent, controller, entering)| {
                        (entering || leaves)
                            && self.matches_static_scope(
                                scope,
                                grantor.permanent,
                                grantor.controller,
                                permanent,
                                controller,
                                |predicate| {
                                    self.recorded_object_matches_predicate(
                                        object,
                                        predicate,
                                        Asker::Source(grantor.object),
                                    )
                                },
                            )
                    });
                times += usize::from(covered);
            };
        match &source.transition_grantors {
            Some(captured) => captured
                .iter()
                .for_each(|entry| count(&entry.grantor, &entry.additional)),
            None => self.for_each_covering_additional_trigger(source, count),
        }
        times
    }

    /// CR 603.2d: a death must cause this occurrence. Death batches already
    /// bind the matching arrivals, while simultaneous events retain all moves.
    fn creature_dying_causes_trigger(
        &self,
        condition: &TriggerCondition,
        owner: TriggerOwner<'_>,
        event: &GameEvent,
        member: &TriggerMember,
    ) -> bool {
        let creature = |object| {
            self.object_lki(object)
                .is_some_and(|lki| lki.was_creature())
        };
        let dies = |movement: &GameEvent| {
            matches!(movement, GameEvent::CardMoved {
                departed: Some(object),
                from: Some(ZoneType::Battlefield),
                to: ZoneType::Graveyard,
                ..
            } if creature(*object))
        };
        match (event, member) {
            (GameEvent::DeathBatch { .. }, TriggerMember::Cards(departed)) => {
                departed.iter().copied().any(creature)
            }
            (GameEvent::Simultaneous { events }, _) => events.iter().any(|inner| {
                dies(inner) && self.batch_member_causes_trigger(condition, owner, event, inner)
            }),
            _ => dies(event),
        }
    }

    /// One extra occurrence for each "triggers an additional time" static
    /// whose scope covers the source. A look-back snapshot carries its counts
    /// from the board before the event; any other source is counted on the
    /// current board, where it must still be a permanent, or an emblem the
    /// grantor's controller owns when the static covers those.
    pub(super) fn additional_trigger_counts(
        &self,
        source: &TriggerSourceSnapshot,
    ) -> AdditionalTriggerCounts {
        source
            .additional_triggers
            .unwrap_or_else(|| self.current_additional_trigger_counts(source))
    }

    /// How many extra times a triggered mana ability of `permanent` triggers
    /// (CR 603.2d, 605.1b): causes that name no event, since a triggered mana
    /// ability's event is a permanent being tapped for mana.
    pub(super) fn additional_mana_triggers(
        &self,
        board: &LayerBoard,
        object: ObjectId,
        controller: PlayerId,
    ) -> usize {
        let counts = self.recorded_additional_trigger_counts(object);
        if !board.has_feature(BoardFeature::TriggerDoubler) {
            return usize::from(counts.any);
        }
        let source = TriggerSourceSnapshot {
            object,
            controller,
            definition: self.copiable_object(object).definition_id,
            lookback: LookbackKinds::ALL,
            lki: None,
            live: None,
            discarded: false,
            additional_triggers: None,
            transition_grantors: None,
        };
        usize::from(self.with_static_trigger_counts(&source, counts).any)
    }

    fn captured_transition_grantors(
        &self,
        source: &TriggerSourceSnapshot,
    ) -> Option<Arc<[TransitionGrantor]>> {
        use crate::state::card::AdditionalTriggerEvent;
        if !self.layer_board().has_feature(BoardFeature::TriggerDoubler) {
            return None;
        }
        let mut captured = Vec::new();
        self.for_each_covering_additional_trigger(source, |grantor, additional| {
            if matches!(
                additional.on,
                Some(AdditionalTriggerEvent::Enters(_) | AdditionalTriggerEvent::EntersOrLeaves(_))
            ) {
                captured.push(TransitionGrantor {
                    grantor: grantor.clone(),
                    additional: additional.clone(),
                });
            }
        });
        Some(captured.into())
    }

    fn current_additional_trigger_counts(
        &self,
        source: &TriggerSourceSnapshot,
    ) -> AdditionalTriggerCounts {
        let counts = self.recorded_additional_trigger_counts(source.object);
        if self.layer_board().has_feature(BoardFeature::TriggerDoubler) {
            self.with_static_trigger_counts(source, counts)
        } else {
            counts
        }
    }

    fn recorded_additional_trigger_counts(&self, object: ObjectId) -> AdditionalTriggerCounts {
        let mut counts = AdditionalTriggerCounts::default();
        if !self.state.effects.has_additional_trigger() {
            return counts;
        }
        // A record on the creature (CR 603.2d), not an ability it has.
        counts.any = self
            .state
            .effects
            .on(object)
            .filter(|effect| {
                effect.modification == crate::state::effect::Modification::TriggersAdditionalTime
            })
            .count()
            .try_into()
            .unwrap_or(u16::MAX);
        counts
    }

    fn with_static_trigger_counts(
        &self,
        source: &TriggerSourceSnapshot,
        mut counts: AdditionalTriggerCounts,
    ) -> AdditionalTriggerCounts {
        use crate::state::card::AdditionalTriggerEvent;
        self.for_each_covering_additional_trigger(source, |_, additional| {
            let count = match &additional.on {
                None => &mut counts.any,
                Some(AdditionalTriggerEvent::CreatureDies) => &mut counts.on_creature_dies,
                Some(AdditionalTriggerEvent::CreatureAttacks) => &mut counts.on_creature_attacks,
                Some(AdditionalTriggerEvent::GainsLife) => &mut counts.on_life_gain,
                // Decided per entering permanent when the event is checked.
                Some(
                    AdditionalTriggerEvent::Enters(_) | AdditionalTriggerEvent::EntersOrLeaves(_),
                ) => {
                    return;
                }
            };
            *count = count.saturating_add(1);
        });
        counts
    }

    /// Visit each `TriggersAdditionalTime` static whose condition holds and
    /// whose scope covers `source`: a permanent still on the battlefield, or
    /// an emblem of the grantor's controller when the static covers those.
    fn for_each_covering_additional_trigger(
        &self,
        source: &TriggerSourceSnapshot,
        mut visit: impl FnMut(
            &super::functioning_abilities::StaticSource,
            &crate::state::card::AdditionalTriggers,
        ),
    ) {
        use crate::state::card::StaticAbility;
        let permanent = self.lookup_current_permanent(source.object).ok();
        let emblem = permanent.is_none()
            && source.lki.is_none()
            && self.state.zones.zone_of(source.object) == Some(ZoneType::Command)
            && self.state[source.object].kind() == crate::state::game_object::ObjectKind::Emblem;
        if permanent.is_none() && !emblem {
            return;
        }
        self.for_each_functioning_static(None, |grantor, ability| {
            let StaticAbility::TriggersAdditionalTime(additional) = ability else {
                return;
            };
            if additional.condition.as_ref().is_some_and(|condition| {
                !self.condition_holds(
                    condition,
                    grantor.controller,
                    None,
                    Some(grantor.object),
                    None,
                )
            }) {
                return;
            }
            let covered = match permanent {
                Some(permanent) => self.matches_static_scope(
                    &additional.scope,
                    grantor.permanent,
                    grantor.controller,
                    permanent,
                    source.controller,
                    |predicate| match &source.lki {
                        Some(lki) => self.lki_matches_predicate(
                            lki,
                            predicate,
                            Asker::Source(grantor.object),
                        ),
                        None => self.object_matches_predicate(
                            source.object,
                            predicate,
                            Asker::Source(grantor.object),
                        ),
                    },
                ),
                None => additional.include_own_emblems && source.controller == grantor.controller,
            };
            if covered {
                visit(&grantor, additional);
            }
        });
    }

    /// Wait for a delayed triggered ability's event (CR 603.7).
    pub(crate) fn add_delayed_trigger(&mut self, trigger: DelayedTrigger) {
        self.state.delayed_triggers_mut().push(trigger);
    }

    /// Match ordinary events against waiting watchers. `Leaves` matches at
    /// the exact object's battlefield departure instead.
    /// One-shot triggers are removed as they fire (CR 603.7c).
    fn delayed_triggers_for_event(&mut self, event: &GameEvent, matches: &mut TriggerMatches) {
        if self.state.delayed_triggers.is_empty() {
            return;
        }
        let mut fired = Vec::new();
        let mut spent = Vec::new();
        for (index, trigger) in self.state.delayed_triggers.iter().enumerate() {
            let before = fired.len();
            match &trigger.event {
                DelayedTriggerEvent::Whenever(condition)
                | DelayedTriggerEvent::OnTurn { condition, .. }
                    if condition_event_kinds(condition).contains(event.kind())
                        && trigger.is_mana_trigger().is_none()
                        && !matches!(
                            trigger.event,
                            DelayedTriggerEvent::OnTurn { turn, any_player, .. }
                                if turn != self.state.turn.delayed_turn(trigger.controller, any_player)
                        ) =>
                {
                    let source_object = trigger.source_object();
                    let Some((leaf, _once, entry_filter)) = self.match_trigger_wrappers(
                        condition,
                        event,
                        source_object,
                        trigger.controller,
                    ) else {
                        continue;
                    };
                    if trigger
                        .effects
                        .body()
                        .intervening_if
                        .as_ref()
                        .is_some_and(|condition| {
                            !self.check_condition(
                                condition,
                                trigger.controller,
                                Some(&Frame::for_delayed_check(trigger)),
                            )
                        })
                    {
                        continue;
                    }
                    let context_mask = trigger.effects.body().program.context_reads();
                    let reads_triggering = context_mask.reads(ContextMask::TRIGGERING_OBJECT);
                    let reads_remembered = context_mask.reads(ContextMask::REMEMBERED);
                    self.collect_occurrences(
                        leaf,
                        event,
                        TriggerOwner {
                            object: source_object,
                            controller: trigger.controller,
                            // CR 603.7: it sees every event after its
                            // creation, wherever its source is by then.
                            present: true,
                            set: None,
                            entry_filter,
                            remembered: &trigger.remembered,
                        },
                        matches,
                        &mut |leaf, member, cause| {
                            fired.push(FiredDelayedTrigger {
                                cause,
                                trigger: trigger.clone(),
                                context: self.trigger_context(
                                    leaf,
                                    reads_triggering,
                                    &member,
                                    event,
                                ),
                                remembered: self.member_remembered(
                                    &member,
                                    event,
                                    reads_remembered,
                                ),
                                player: self.event_player(leaf, event, &member, || {
                                    context_mask.reads(ContextMask::TRIGGERING_EVENT_VALUE)
                                }),
                                amount: event_amount(event, &member),
                                follows_departure: trigger.source_ref().is_some_and(|source| {
                                    self.trigger_follows_departure(
                                        leaf, source, None, event, &member,
                                    )
                                }),
                            });
                        },
                    );
                }
                _ => continue,
            }
            if fired.len() == before {
                continue;
            }
            if trigger.frequency == DelayedFrequency::Once {
                spent.push(index);
            }
        }
        for index in spent.into_iter().rev() {
            self.state.delayed_triggers_mut().remove(index);
        }
        for FiredDelayedTrigger {
            cause,
            trigger,
            context,
            remembered,
            player,
            amount,
            follows_departure,
        } in fired
        {
            let pending = self.fire_delayed_trigger(&trigger, context, player);
            pending.follows_departure = follows_departure;
            pending.remembered.extend(remembered);
            pending.triggering_amount = amount;
            let id = pending.id;
            if let Some(fact) = cause {
                self.presentation_trigger_cause(id, fact);
            }
        }
    }

    /// Put a delayed trigger's occurrence in the waiting list.
    pub(crate) fn fire_delayed_trigger(
        &mut self,
        trigger: &DelayedTrigger,
        context: Option<Target>,
        player: Option<PlayerId>,
    ) -> &mut PendingTrigger {
        let spell = trigger
            .departed
            .as_deref()
            .and_then(Departed::spell)
            .map(|copy| Target::StackSpell(copy.spell.object));
        let pending = self.enqueue_inline_trigger(
            trigger.source_identity,
            trigger.controller,
            InlineTrigger {
                event: TriggerCarrier::Delayed,
                body: trigger.effects.body().clone(),
            },
            spell.or(context),
        );
        pending.departed = trigger.departed.clone();
        if let (Some(transforms), Some(lki)) = (trigger.source_transforms, &mut pending.source_lki)
        {
            Arc::make_mut(lki).transforms = transforms;
        }
        pending.player = player;
        pending.remembered = trigger.remembered.clone();
        pending.x = trigger.x;
        pending
    }

    /// A fresh identity for the trigger occurrence about to be enqueued.
    fn next_trigger_id(&mut self) -> TriggerId {
        let id = TriggerId(self.state.trigger_enqueue_counter);
        *self.state.trigger_enqueue_counter_mut() =
            id.0.checked_add(1)
                .expect("trigger occurrence identity exhausted");
        id
    }

    /// Put an occurrence with inline effects (no `Object::abilities` entry to
    /// reference: a delayed, reflexive or granted ability) in the
    /// waiting list, with its source's last known information when that was
    /// a battlefield object.
    pub(crate) fn enqueue_inline_trigger(
        &mut self,
        source: impl Into<Option<AbilitySource>>,
        controller: PlayerId,
        inline: InlineTrigger,
        context: Option<Target>,
    ) -> &mut PendingTrigger {
        let source = source.into();
        let source_lki = source
            .and_then(AbilitySource::reference)
            .and_then(|object| {
                self.object_lki(object)
                    .cloned()
                    .or_else(|| self.snapshot_current_permanent(object))
            });
        let id = self.next_trigger_id();
        self.state.pending_triggers_mut().push({
            let mut pending = PendingTrigger::new(id, controller, source, 0);
            pending.source_lki = source_lki.map(Arc::new);
            pending.context = context;
            pending.inline = Some(Arc::new(inline));
            pending.program = true;
            pending
        });
        self.state
            .pending_triggers_mut()
            .last_mut()
            .expect("enqueued trigger")
    }

    /// CR 603.8: test live abilities, then capture their sources before any
    /// occurrence is enqueued. A waiting or stacked occurrence still owns
    /// the snapshot from the check that fired it.
    fn check_state_triggers(&mut self) {
        if !self.may_watch(EventMask::STATE_TRIGGER) {
            return;
        }
        let mut fired = Vec::new();
        for source in self.trigger_index().sources(EventMask::STATE_TRIGGER) {
            let face = &self.state[source.object];
            let view;
            let (controller, printed, granted) = match source.location {
                TriggerLocation::Battlefield(id) => {
                    let permanent = self.state.permanents[id]
                        .as_ref()
                        .expect("indexed permanent");
                    view = self.layer_view(id);
                    let printed = view.printed_triggers(face);
                    (permanent.controller, printed, view.granted_triggers(face))
                }
                TriggerLocation::Command(controller) => {
                    (controller, face.abilities.as_slice(), &[][..])
                }
            };
            let object = Some(source.object);
            for (origin, ability) in trigger_abilities(printed, granted) {
                let condition = &ability.condition;
                if !condition.is_state() {
                    continue;
                }
                let holds = match condition {
                    TriggerCondition::State(condition) => self.condition_holds(
                        condition,
                        controller,
                        None,
                        object,
                        Some(super::value::TriggeringContext {
                            target: None,
                            announced_x: None,
                        }),
                    ),
                    _ => unreachable!("non-state condition passed the state trigger check"),
                };
                if holds && !self.state_trigger_waiting(source.object, origin, granted) {
                    fired.push((source.live(self), origin));
                }
            }
        }
        for (source, origin) in fired {
            let mut trigger = origin.pending(self.next_trigger_id(), &source);
            trigger.source_lki = source.fired_lki(self);
            self.state.pending_triggers_mut().push(trigger);
        }
    }

    /// CR 603.8: a state trigger doesn't trigger again while that exact
    /// source's occurrence is waiting or on the stack, including while it
    /// resolves. A printed occurrence is its definition index with no program
    /// of its own; an acquired one is its acquiring effect and slot in that grant
    /// (CR 607.5), compared by program only when no effect acquired it.
    fn state_trigger_waiting(
        &self,
        source: ObjectId,
        origin: TriggerAbility,
        granted: &[EffectiveTrigger],
    ) -> bool {
        let same = |source_ref: Option<ObjectId>,
                    ability_index: usize,
                    acquired: Option<GrantKey>,
                    inline: &Option<Arc<InlineTrigger>>| {
            source_ref == Some(source)
                && match origin {
                    TriggerAbility::Printed(index) => {
                        ability_index == index && acquired.is_none() && inline.is_none()
                    }
                    TriggerAbility::Granted(position) => {
                        let trigger = &granted[position];
                        ability_index == trigger.slot
                            && acquired == trigger.acquired.map(|grant| grant.key)
                            && inline.as_deref().is_some_and(|inline| {
                                matches!(inline.event, TriggerCarrier::Condition(_))
                                    && (trigger.acquired.is_some()
                                        || &inline.body.program
                                            == trigger.ability.trigger_rule().program)
                            })
                    }
                }
        };
        self.state.unplaced_triggers().any(|trigger| {
            same(
                trigger.source_ref(),
                trigger.ability_index,
                trigger.acquired,
                &trigger.inline,
            )
        }) || self.state.stacked_triggers().any(|trigger| {
            same(
                trigger.source_ref(),
                trigger.ability_index,
                trigger.acquired,
                &trigger.inline,
            )
        })
    }

    /// CR 702.179d: whenever an opponent loses life during a player's turn, if
    /// that player has speed less than 4, they increase their speed by 1; this
    /// triggers only once each turn. The ability belongs to the player, so the
    /// trigger has no source object. Speed 0 means the player has no speed and
    /// no such ability.
    pub(super) fn life_loss_triggers_speed(&self, player: PlayerId) -> bool {
        let active = self.active_player();
        player != active
            && (1..crate::state::player::MAX_SPEED).contains(&self.state.players[active.0].speed)
            && !self.state.turn.history[active.0].speed_trigger_fired
    }

    fn speed_triggers(&mut self, event: &GameEvent) {
        let GameEvent::LifeChanged {
            player, old, new, ..
        } = event
        else {
            return;
        };
        if new >= old || !self.life_loss_triggers_speed(*player) {
            return;
        }
        let active = self.active_player();
        self.state.mark_speed_trigger_fired(active);
        self.enqueue_inline_trigger(None, active, IntrinsicRule::SpeedIncrease.trigger(), None);
    }

    /// CR 310.11: a Siege that loses its last defense counter has the
    /// defeat trigger, whatever its printed abilities.
    fn siege_triggers(&mut self, event: &GameEvent) {
        let &GameEvent::LastCounterRemoved {
            permanent,
            kind: CounterKind::Defense,
        } = event
        else {
            return;
        };
        if !self.characteristics(permanent).has_subtype("Siege") {
            return;
        }
        let Some(lki) = self
            .permanent_object(permanent)
            .and_then(|object| self.snapshot_current_permanent(object))
        else {
            return;
        };
        let object = lki.object;
        let controller = lki.controller;
        self.enqueue_inline_trigger(
            AbilitySource::exact(object),
            controller,
            IntrinsicRule::SiegeDefeat.trigger(),
            None,
        );
    }

    /// CR 702.147a: each declared attacker with decayed triggers. A creature
    /// put onto the battlefield attacking was never declared (CR 508.4).
    fn decayed_triggers(&mut self, event: &GameEvent) {
        let GameEvent::AttackersDeclared {
            player, attackers, ..
        } = event
        else {
            return;
        };
        for &attacker in attackers {
            if !self
                .characteristics(attacker)
                .keywords
                .has(crate::state::card::Keyword::Decayed)
            {
                continue;
            }
            let Some(lki) = self
                .permanent_object(attacker)
                .and_then(|object| self.snapshot_current_permanent(object))
            else {
                continue;
            };
            let object = lki.object;
            // CR 603.2d: doublers cover keyword triggers too.
            let extra = self
                .current_additional_trigger_counts(&lki.into())
                .for_event(false, true, false);
            let trigger = IntrinsicRule::Decayed.trigger();
            for _ in 0..=extra {
                self.enqueue_inline_trigger(
                    AbilitySource::exact(object),
                    *player,
                    trigger.clone(),
                    None,
                );
            }
        }
    }

    /// "When you cast this spell" abilities of the spell just cast; the spell
    /// is the source and its caster controls the trigger.
    fn cast_triggers(&mut self, event: &GameEvent) {
        let GameEvent::SpellCast {
            object_id: object,
            caster,
            ..
        } = event
        else {
            return;
        };
        let object = *object;
        let caster = *caster;
        let (spent, cast_x, announced_costs, storm) = self
            .spell_on_stack(object)
            .map(|spell| {
                (
                    spell.spent.clone(),
                    spell.x,
                    spell.announced_costs.for_copy(),
                    spell.storm,
                )
            })
            .unwrap_or_default();
        let fired: Vec<_> = self.state[object]
            .abilities
            .iter()
            .enumerate()
            .filter_map(|(index, ability)| {
                let TriggeredAbility {
                    condition,
                    intervening_if,
                    ..
                } = ability;
                if *condition.leaf() != TriggerCondition::YouCastThis
                    || !self.trigger_condition_functions(object, condition)
                {
                    return None;
                }
                let (_, limit, _) =
                    self.match_trigger_wrappers(condition, event, object, caster)?;
                let key = AbilityKey::printed(object, self.state[object].definition_id, index);
                let context = ability
                    .trigger_rule()
                    .context_reads()
                    .reads(ContextMask::TRIGGERING_OBJECT)
                    .then_some(Target::StackSpell(object));
                if limit.map_or_else(
                    || self.once_each_turn_spent(key),
                    |max| self.once_each_turn_reached(key, max),
                ) || intervening_if.as_ref().is_some_and(|condition| {
                    !self.check_intervening_if(
                        condition,
                        caster,
                        object,
                        context,
                        Some(i32::from(cast_x)),
                        &[],
                    )
                }) {
                    return None;
                }
                Some((index, limit.map(|_| key), context))
            })
            .collect();
        let source = AbilitySource::new(object, self.state.live(object));
        let granted = self.granted_cast_triggers(event, object, caster);
        for (index, key, context) in fired {
            if let Some(key) = key {
                self.spend_once_each_turn(key);
            }
            let id = self.next_trigger_id();
            let mut trigger = PendingTrigger::new(id, caster, source, index);
            trigger.context = context;
            trigger.spent = spent.clone();
            // "When you cast this spell, copy it X times": X is the spell's.
            trigger.x = i32::from(cast_x);
            trigger.announced_costs = announced_costs.clone();
            self.state.pending_triggers_mut().push(trigger);
        }
        let enqueue_copy = |game: &mut Self, grant| {
            let copy = InlineTrigger::new(
                TriggerCarrier::Condition(TriggerCondition::YouCastThis),
                vec![Effect::CopyTriggeringObject],
            );
            let context = Some(Target::StackSpell(object));
            game.enqueue_inline_trigger(source, caster, copy, context)
                .acquired = Some(grant);
        };
        // CR 702.153a: a paid casualty copies the spell while the static that
        // gave it casualty still functions.
        for grant in self.paid_casualty_grants(object, caster) {
            enqueue_copy(self, grant);
        }
        for (grant, inline) in granted {
            let context = inline
                .rule()
                .context_reads()
                .reads(ContextMask::TRIGGERING_OBJECT)
                .then_some(Target::StackSpell(object));
            let trigger = self.enqueue_inline_trigger(source, caster, inline, context);
            trigger.acquired = Some(grant);
        }
        // "When that mana is spent to cast [a spell], copy that spell": one
        // trigger of the object that made each such unit.
        for origin in spent.copy_triggers().flatten() {
            self.enqueue_inline_trigger(
                AbilitySource::exact(origin.object),
                caster,
                InlineTrigger::new(TriggerCarrier::Delayed, vec![Effect::CopyTriggeringObject]),
                Some(Target::StackSpell(object)),
            );
        }
        // CR 702.78a: each paid instance of conspire triggers on its own and
        // copies the spell once.
        for grant in self.paid_conspire_grants(object, caster) {
            enqueue_copy(self, grant);
        }
        // CR 702.56a: replicate copies the spell once per payment, each copy
        // with a chance to choose new targets.
        let replicate = announced_costs.replicate_count();
        if replicate > 0 {
            let copies = Effect::Repeat {
                count: i32::from(replicate).into(),
                effect: Box::new(Effect::CopyTriggeringObject),
            };
            self.enqueue_inline_trigger(
                source,
                caster,
                InlineTrigger::new(
                    TriggerCarrier::Condition(TriggerCondition::YouCastThis),
                    vec![copies],
                ),
                Some(Target::StackSpell(object)),
            );
        }
        // CR 702.153a: each paid printed casualty copies the spell once, with
        // the exceptions its card names for the copy (X is the cast's).
        let casualties: Vec<_> = announced_costs
            .paid_printed_casualty()
            .filter_map(|slot| match self.state[object].additional_costs.get(slot) {
                Some(crate::state::card::AdditionalCost::Casualty { exceptions, .. }) => {
                    Some(exceptions.clone())
                }
                _ => None,
            })
            .collect();
        for exceptions in casualties {
            let copy = Effect::CopySpell {
                what: crate::state::ability::ObjectSelector::Triggering,
                exceptions,
                targets: crate::state::ability::CopyTargets::MayChooseNew,
            };
            let trigger = self.enqueue_inline_trigger(
                source,
                caster,
                InlineTrigger::new(
                    TriggerCarrier::Condition(TriggerCondition::YouCastThis),
                    vec![copy],
                ),
                Some(Target::StackSpell(object)),
            );
            trigger.x = i32::from(cast_x);
        }
        // CR 702.40a, b: each instance of storm triggers separately, copying
        // the spell once per other spell cast before it this turn.
        for _ in 0..storm {
            let copies = Effect::Repeat {
                count: crate::state::ability::EffectValue::SpellsCastBeforeTriggering {
                    who: Actor::AnyPlayer,
                    spells: Box::new(crate::state::predicate::CardPredicate::default()),
                },
                effect: Box::new(Effect::CopyTriggeringObject),
            };
            self.enqueue_inline_trigger(
                source,
                caster,
                InlineTrigger::new(
                    TriggerCarrier::Condition(TriggerCondition::YouCastThis),
                    vec![copies],
                ),
                Some(Target::StackSpell(object)),
            );
        }
    }

    // CR 601.2i: an unpaid grant cannot stand in for one lost during payment.
    fn paid_conspire_grants(&self, object: ObjectId, caster: PlayerId) -> Vec<GrantKey> {
        let Some(spell) = self
            .spell_on_stack(object)
            .filter(|s| s.announced_costs.conspire_grants().next().is_some())
        else {
            return Vec::new();
        };
        let current = self.conspire_grants(caster, object, &Default::default());
        spell
            .announced_costs
            .conspire_grants()
            .filter(|grant| current.contains(grant))
            .map(|grant| grant.key)
            .collect()
    }

    /// The grants of casualty `spell` was cast having paid and still has.
    fn paid_casualty_grants(&self, spell: ObjectId, caster: PlayerId) -> Vec<GrantKey> {
        let Some(paid) = self
            .spell_on_stack(spell)
            .filter(|s| s.announced_costs.casualty_grants().next().is_some())
        else {
            return Vec::new();
        };
        let current = self.casualty_instances(caster, spell, &Default::default());
        paid.announced_costs
            .casualty_grants()
            .filter(|grant| current.iter().any(|instance| instance.grant == *grant))
            .map(|grant| grant.key)
            .collect()
    }

    pub(super) fn static_grant_key(&self, source: StaticSource) -> GrantKey {
        let timestamp = source
            .permanent
            .and_then(|id| self.state.permanents[id].as_ref())
            .map_or(Timestamp(0), |permanent| permanent.timestamp);
        GrantKey::new(source.permanent, timestamp, Some(source.index))
    }

    /// "When you cast this spell" abilities that statics give the spell on
    /// the stack (CR 604.1, 113.6): one per granting instance, so two
    /// grants of cascade each trigger (CR 702.85c).
    fn granted_cast_triggers(
        &self,
        event: &GameEvent,
        object: ObjectId,
        caster: PlayerId,
    ) -> Vec<(GrantKey, InlineTrigger)> {
        let mut granted = Vec::new();
        if !self
            .layer_board()
            .has_feature(BoardFeature::SpellTriggerGrant)
        {
            return granted;
        }
        self.for_each_functioning_static(Some(caster), |source, ability| {
            let StaticAbility::TriggeredGrant(grant) = ability else {
                return;
            };
            let StaticScope::SpellsYouControl(spells) = &grant.scope else {
                return;
            };
            let TriggeredAbility {
                condition,
                intervening_if,
                program,
            } = grant.ability.as_ref();
            if *condition.leaf() != TriggerCondition::YouCastThis
                || !self.object_matches_predicate(object, spells, Asker::Source(source.object))
                || self
                    .match_trigger_wrappers(condition, event, object, caster)
                    .is_none()
            {
                return;
            }
            let mut inline = InlineTrigger::new(
                TriggerCarrier::Condition(condition.clone()),
                program.clone(),
            );
            inline.body.intervening_if = intervening_if.clone();
            granted.push((self.static_grant_key(source), inline));
        });
        granted
    }

    /// Abilities that function from their owner's graveyard (CR 113.6k):
    /// the exact graveyard object is the source, and its owner controls it.
    ///
    /// `arrivals` are the cards put into a graveyard by this commit. Deaths,
    /// departures and sacrifices look back to before it, where their ability
    /// did not yet function (CR 603.10a); "put into a graveyard from
    /// anywhere" does not look back (CR 603.6c).
    fn graveyard_triggers(
        &mut self,
        event: &GameEvent,
        arrivals: &[ObjectId],
        matches: &mut TriggerMatches,
    ) {
        if self.state.graveyard_triggers_absent() {
            return;
        }
        let mut fired = Vec::new();
        for owner in [PlayerId(0), PlayerId(1)] {
            for &object in self
                .state
                .zones
                .zone_objects(ZoneType::Graveyard, owner)
                .iter()
            {
                for (ability_index, ability) in self.state[object].abilities.iter().enumerate() {
                    let TriggeredAbility {
                        condition: full @ TriggerCondition::InGraveyard { condition },
                        intervening_if,
                        program,
                    } = ability
                    else {
                        continue;
                    };
                    if !self.trigger_condition_functions(object, full) {
                        continue;
                    }
                    let Some((leaf, limit, entry_filter)) =
                        self.match_trigger_wrappers(condition, event, object, owner)
                    else {
                        continue;
                    };
                    if leaf.departure_subject().is_some() && arrivals.contains(&object) {
                        continue;
                    }
                    let key = AbilityKey::printed(
                        object,
                        self.state[object].definition_id,
                        ability_index,
                    );
                    let source_present = !matches!(
                        event,
                        GameEvent::CardMoved { object_id, .. } if *object_id == object
                    );
                    if limit.map_or_else(
                        || self.once_each_turn_spent(key),
                        |max| self.once_each_turn_reached(key, max),
                    ) {
                        continue;
                    }
                    let mut matched = None;
                    self.collect_occurrences(
                        leaf,
                        event,
                        TriggerOwner {
                            object,
                            controller: owner,
                            present: source_present,
                            set: Some(Self::printed_set(self.state[object].definition_id)),
                            entry_filter,
                            remembered: &[],
                        },
                        matches,
                        &mut |leaf, member, cause| {
                            matched.get_or_insert_with(|| {
                                // The triggering object ("a 1/1 creature you
                                // control enters") binds like a battlefield
                                // trigger's (CR 603.4).
                                let context_mask = program.context_reads();
                                let context = self.trigger_context(
                                    leaf,
                                    context_mask.reads(ContextMask::TRIGGERING_OBJECT),
                                    &member,
                                    event,
                                );
                                let player = context_mask
                                    .reads(ContextMask::TRIGGERING_EVENT_VALUE)
                                    .then(|| self.event_player(leaf, event, &member, || true))
                                    .flatten();
                                (cause, context, player)
                            });
                        },
                    );
                    if let Some((cause, context, player)) = matched.filter(|_| {
                        intervening_if.as_ref().is_none_or(|condition| {
                            self.check_intervening_if(condition, owner, object, None, None, &[])
                        })
                    }) {
                        fired.push((
                            object,
                            ability_index,
                            owner,
                            limit.map(|_| key),
                            cause,
                            context,
                            player,
                        ));
                    }
                }
            }
        }
        for (object, ability_index, owner, key, cause, context, player) in fired {
            if let Some(key) = key {
                self.spend_once_each_turn(key);
            }
            let source_ref = self.state.live(object);
            let id = self.next_trigger_id();
            if let Some(fact) = cause {
                self.presentation_trigger_cause(id, fact);
            }
            let mut trigger = PendingTrigger::new(
                id,
                owner,
                AbilitySource::new(object, source_ref),
                ability_index,
            );
            trigger.context = context;
            trigger.player = player;
            self.state.pending_triggers_mut().push(trigger);
        }
    }

    /// Without a listed spend, a float still matters if it has an additional
    /// cost or effect, or its tap fires a battlefield trigger. Inspect only
    /// already legal activations and use the live event's trigger matching.
    pub(crate) fn usable_floats_without_spend(&self, player: PlayerId, floats: &mut Vec<Action>) {
        let listeners = self.indexed_sources(
            EventMask::of(EventKind::PermanentTapped) | EventMask::of(EventKind::Simultaneous),
        );
        if !listeners.is_empty() {
            self.append_mana_floats(player, floats);
        }
        floats.retain(|action| {
            let permanent = match *action {
                Action::TapForMana { permanent, .. } => permanent,
                Action::ActivateAbility {
                    permanent,
                    ability_index,
                    ..
                } => {
                    let view = self.characteristics(permanent);
                    let ability = &view.activated_abilities[ability_index];
                    if ability.restrictions.requires_priority()
                        || ability.mana_activation_has_side_effects()
                    {
                        return true;
                    }
                    if !ability.taps_source() {
                        return false;
                    }
                    permanent
                }
                _ => unreachable!("only mana production is appended after passing priority"),
            };
            let tap = GameEvent::PermanentTapped {
                permanent,
                for_mana: true,
                toward: None,
                first_this_turn: !self.state.tapped_this_turn(permanent),
                by: Some(player),
            };
            let fires = |event: &GameEvent| {
                !self
                    .firing_triggers(event, &listeners, |_| true, &mut TriggerMatches::default())
                    .is_empty()
            };
            !listeners.is_empty()
                && (fires(&tap) || fires(&GameEvent::Simultaneous { events: vec![tap] }))
        });
    }

    /// The sources whose abilities can see a battlefield departure or a
    /// sacrifice, as they exist before the event: the indexed permanents with a
    /// printed or granted ability of those kinds, including a departing
    /// object's own, so leave-the-battlefield abilities look back in time
    /// (CR 603.6c, 603.10a).
    pub(crate) fn snapshot_trigger_sources(
        &self,
        departs: impl Fn(ObjectId) -> bool,
    ) -> Vec<TriggerSourceSnapshot> {
        self.snapshot_lookback_sources(
            EventMask::of(EventKind::CardMoved)
                | EventMask::of(EventKind::PermanentSacrificed)
                | EventMask::of(EventKind::DeathBatch)
                | EventMask::of(EventKind::Simultaneous),
            departs,
        )
    }

    /// Sources of look-back triggers, each with its extra occurrences counted
    /// on the board before the event, so a doubler leaving, entering or
    /// changing in the same event neither adds nor removes one (CR 603.2d,
    /// 603.10a).
    fn snapshot_lookback_sources(
        &self,
        kinds: EventMask,
        departs: impl Fn(ObjectId) -> bool,
    ) -> Vec<TriggerSourceSnapshot> {
        let mut sources = self.indexed_sources_matching(kinds, |entry| {
            entry.watches_others.intersects(kinds) || departs(entry.object)
        });
        for source in &mut sources {
            source.lki = source.fired_lki(self);
            source.live = None;
            source.additional_triggers = Some(self.current_additional_trigger_counts(source));
            source.transition_grantors = self.captured_transition_grantors(source);
        }
        sources
    }

    /// The indexed objects as they are now with an ability of any of
    /// `kinds`, in object order.
    fn indexed_sources(&self, kinds: EventMask) -> Vec<TriggerSourceSnapshot> {
        self.indexed_sources_matching(kinds, |_| true)
    }

    fn indexed_sources_matching(
        &self,
        kinds: EventMask,
        include: impl Fn(&TriggerSourceEntry) -> bool,
    ) -> Vec<TriggerSourceSnapshot> {
        if !self.may_watch(kinds) {
            return Vec::new();
        }
        self.trigger_index()
            .sources(kinds)
            .filter(|entry| include(entry))
            .map(|entry| entry.live(self))
            .collect()
    }

    fn delayed_watches(&self, kind: EventKind) -> bool {
        self.state.delayed_triggers.iter().any(|trigger| {
            matches!(
                &trigger.event,
                DelayedTriggerEvent::Whenever(condition)
                | DelayedTriggerEvent::OnTurn { condition, .. }
                    if condition_event_kinds(condition).contains(kind)
            )
        })
    }

    /// Whether any trigger watches any of `kinds`, without sharing the index.
    fn watches(&self, kinds: EventMask) -> bool {
        if !self.may_watch(kinds) {
            return false;
        }
        #[cfg(debug_assertions)]
        self.validate_derived();
        let cached = self
            .derived
            .borrow_mut()
            .at(&self.state)
            .trigger_index
            .as_ref()
            .map(|index| index.kinds);
        cached
            .unwrap_or_else(|| self.trigger_index().kinds)
            .intersects(kinds)
    }

    fn may_watch(&self, kinds: EventMask) -> bool {
        let possible = self.possible_trigger_kinds().intersects(kinds);
        debug_assert!(
            possible || !self.trigger_index().kinds.intersects(kinds),
            "cold trigger filter missed a listener for {kinds:?}"
        );
        possible
    }

    /// Trigger candidates at the current source and characteristic revisions.
    /// Layered grants/conditions can change the event kinds without a zone move.
    pub(super) fn trigger_index(&self) -> Arc<TriggerIndex> {
        #[cfg(debug_assertions)]
        self.validate_derived();
        let cached = self
            .derived
            .borrow_mut()
            .at(&self.state)
            .trigger_index
            .clone();
        if let Some(index) = cached {
            return index;
        }
        let index = Arc::new(self.build_trigger_index());
        self.derived.borrow_mut().at(&self.state).trigger_index = Some(index.clone());
        index
    }

    pub(super) fn build_trigger_index(&self) -> TriggerIndex {
        #[cfg(feature = "benchmark")]
        crate::benchmark_layers::record(|m| m.trigger_indexes += 1);
        let mut sources: Vec<TriggerSourceEntry> = self.with_layer_board(|board| {
            board
                .iter()
                .filter_map(|(id, view)| {
                    if view.triggered_abilities.is_empty() || !self.permanent_abilities_function(id)
                    {
                        return None;
                    }
                    let permanent = self.state.permanents[id].as_ref().unwrap();
                    let object = permanent.object;
                    self.trigger_source_entry(
                        object,
                        TriggerLocation::Battlefield(id),
                        view.triggered_abilities.iter().map(|grant| &grant.ability),
                    )
                })
                .collect()
        });
        sources.extend(self.functioning_command_objects(None).filter_map(
            |(controller, object)| {
                self.trigger_source_entry(
                    object,
                    TriggerLocation::Command(controller),
                    self.state[object].abilities.iter(),
                )
            },
        ));
        // Object order (a battlefield card has one current object, so its
        // entity orders it): the order the fired triggers are numbered in.
        sources.sort_by_key(|entry| entry.object);
        let kinds = sources
            .iter()
            .fold(EventMask::NONE, |kinds, entry| kinds | entry.kinds);
        let graveyard = self.graveyard_event_kinds(|object, condition| {
            self.trigger_condition_functions(object, condition)
        });
        TriggerIndex {
            sources,
            kinds: kinds | graveyard,
        }
    }

    // CR 113.6k: graveyard listeners need events recorded even though they
    // are matched separately from battlefield and command-zone sources.
    pub(super) fn graveyard_event_kinds(
        &self,
        include: impl Fn(ObjectId, &TriggerCondition) -> bool,
    ) -> EventMask {
        let mut kinds = EventMask::NONE;
        if !self.state.graveyard_triggers_absent() {
            let mut present = false;
            for owner in [PlayerId(0), PlayerId(1)] {
                for &object in self
                    .state
                    .zones
                    .zone_objects(ZoneType::Graveyard, owner)
                    .iter()
                {
                    for ability in &self.state[object].abilities {
                        let condition = &ability.condition;
                        if !matches!(condition, TriggerCondition::InGraveyard { .. }) {
                            continue;
                        }
                        present = true;
                        if include(object, condition) {
                            kinds = kinds | condition_event_kinds(condition);
                        }
                    }
                }
            }
            if !present {
                self.state.mark_graveyard_triggers_absent();
            }
        }
        kinds
    }

    fn trigger_source_entry<'a>(
        &self,
        object: ObjectId,
        location: TriggerLocation,
        abilities: impl Iterator<Item = &'a TriggeredAbility>,
    ) -> Option<TriggerSourceEntry> {
        let mut entry = TriggerSourceEntry {
            object,
            location,
            kinds: EventMask::NONE,
            watches_others: EventMask::NONE,
            watches_graveyard: false,
        };
        for TriggeredAbility { condition, .. } in abilities {
            if !self.trigger_condition_functions(object, condition) {
                continue;
            }
            let events = indexed_condition_kinds(condition);
            entry.kinds = entry.kinds | events;
            // Keep composite listeners in the normal matcher for their alternatives.
            entry.watches_graveyard |= matches!(
                condition.leaf(),
                TriggerCondition::PutIntoGraveyard {
                    per: Per::Object,
                    ..
                } | TriggerCondition::AnyOf(_)
            );
            if !matches!(exact_move_subject(condition), Some(TriggerSubject::This))
                && !matches!(
                    condition.leaf(),
                    TriggerCondition::UnlocksDoor { .. }
                        | TriggerCondition::BecomesTapped {
                            subject: TriggerSubject::This,
                            ..
                        }
                )
            {
                entry.watches_others = entry.watches_others | events;
            }
        }
        (entry.kinds != EventMask::NONE).then_some(entry)
    }

    fn entry_sources(&self, object: ObjectId, discarded: bool) -> Vec<TriggerSourceSnapshot> {
        // Ordinary entries cannot fire death, departure or discard triggers.
        // A replacement can change a discard's destination (CR 701.8).
        let mut observers = EventMask::ENTERS;
        if discarded {
            observers = observers | EventMask::of(EventKind::CardMoved);
        }
        if !self.may_watch(observers | EventMask::LAND_ENTERS | EventMask::SELF_ENTERS) {
            return Vec::new();
        }
        let index = self.trigger_index();
        // A simultaneous entrant can change this permanent's type. If the
        // appearance has already moved on, leave matching to the trigger.
        if index.kinds.intersects(EventMask::LAND_ENTERS)
            && self
                .state
                .permanent_of(object)
                .is_none_or(|id| self.with_layer_view(id, |view| view.is_land()))
        {
            observers = observers | EventMask::LAND_ENTERS;
        }
        let mut sources: Vec<_> = index
            .sources(observers)
            .map(|entry| entry.live(self))
            .collect();
        if !index.kinds.intersects(EventMask::SELF_ENTERS) {
            return sources;
        }
        // A self-entry trigger can only see this exact appearance. Merge it
        // in occurrence order unless its other abilities already included it.
        if let Ok(at) = index
            .sources
            .binary_search_by_key(&object, |entry| entry.object)
        {
            let entrant = &index.sources[at];
            if entrant.kinds.intersects(EventMask::SELF_ENTERS)
                && !entrant.kinds.intersects(observers)
            {
                let at = sources.partition_point(|source| source.object < object);
                sources.insert(at, entrant.live(self));
            }
        }
        sources
    }

    /// Current listeners for this event, plus a departed permanent's last
    /// battlefield abilities or a card's own discard or cycling abilities.
    fn trigger_ability_sources(&self, event: &GameEvent) -> Vec<TriggerSourceSnapshot> {
        let mut sources = match event {
            GameEvent::CardMoved {
                object_id,
                from,
                to: ZoneType::Battlefield,
                discarded,
                ..
            } if *from != Some(ZoneType::Battlefield) => self.entry_sources(*object_id, *discarded),
            // CR 603.6: the remaining per-card move listeners watch departures,
            // graveyard arrivals and discards. Batch events dispatch separately.
            GameEvent::CardMoved {
                from,
                to,
                discarded: false,
                ..
            } if *from != Some(ZoneType::Battlefield) => {
                if *to != ZoneType::Graveyard {
                    return Vec::new();
                }
                self.indexed_sources_matching(EventMask::of(EventKind::CardMoved), |entry| {
                    entry.watches_graveyard
                })
            }
            // CR 603.2, 709.5d–e: skip unrelated self-only listeners before
            // snapshotting. Batch tap triggers see the simultaneous event separately.
            GameEvent::PermanentTapped { permanent, .. }
            | GameEvent::DoorUnlocked { permanent, .. } => {
                let kind = event.kind();
                self.indexed_sources_matching(EventMask::for_event(kind), |entry| {
                    match entry.location {
                        TriggerLocation::Battlefield(id) => {
                            id == *permanent || entry.watches_others.contains(kind)
                        }
                        TriggerLocation::Command(_) => true,
                    }
                })
            }
            _ => self.indexed_sources(EventMask::for_event(event.kind())),
        };
        // Cycling and plotting triggers function off the battlefield, so the
        // index doesn't hold them; the event names the one source to offer.
        let off_battlefield = match event {
            GameEvent::CardCycled { object, player, .. } => {
                Some((object, player, TriggerCondition::YouCycleThis))
            }
            GameEvent::CardPlotted { object, owner } => {
                Some((object, owner, TriggerCondition::BecomesPlotted))
            }
            _ => None,
        };
        if let Some((object, player, wanted)) = off_battlefield {
            if let Ok(card) = self.state.object(*object) {
                if card
                    .abilities
                    .iter()
                    .any(|ability| *ability.condition.leaf() == wanted)
                {
                    sources.push(TriggerSourceSnapshot {
                        object: *object,
                        controller: *player,
                        definition: card.definition_id,
                        lookback: LookbackKinds::ALL,
                        lki: None,
                        live: None,
                        discarded: false,
                        additional_triggers: None,
                        transition_grantors: None,
                    });
                }
            }
        }

        if let GameEvent::CardMoved {
            object_id,
            from: Some(ZoneType::Hand),
            discarded: true,
            visible: true,
            ..
        } = event
        {
            let card = &self.state[*object_id];
            let source = TriggerSourceSnapshot {
                object: *object_id,
                controller: card.owner,
                definition: card.definition_id,
                lookback: LookbackKinds::ALL,
                lki: None,
                live: None,
                discarded: true,
                additional_triggers: None,
                transition_grantors: None,
            };
            if let Err(index) = sources.binary_search_by_key(object_id, |source| source.object) {
                sources.insert(index, source);
            }
        }

        if let GameEvent::CardMoved {
            from: Some(ZoneType::Battlefield),
            ..
        } = event
        {
            if let Some(lki) = event
                .departed_object()
                .and_then(|object| self.object_lki(object))
            {
                if let Err(index) =
                    sources.binary_search_by_key(&lki.object, |source| source.object)
                {
                    sources.insert(index, lki.clone().into());
                }
            }
        }

        sources
    }

    /// Peel and test wrappers at event time, retaining the leaf's cardinality and bindings.
    fn match_trigger_wrappers<'a>(
        &self,
        mut condition: &'a TriggerCondition,
        event: &GameEvent,
        object: ObjectId,
        controller: PlayerId,
    ) -> Option<(&'a TriggerCondition, Option<u8>, BatchEntryFilter)> {
        let mut limit: Option<u8> = None;
        let mut entry_filter = BatchEntryFilter::default();
        let is_enter_batch = matches!(event, GameEvent::Simultaneous { .. });
        loop {
            let (inner, enabled) = match condition {
                TriggerCondition::WasCast { condition } => {
                    if is_enter_batch {
                        entry_filter.was_cast = true;
                        (condition, true)
                    } else {
                        let entering = match event {
                            GameEvent::CardMoved { object_id, .. } => *object_id,
                            _ => object,
                        };
                        (condition, self.was_cast(entering))
                    }
                }
                TriggerCondition::FromZone {
                    zone,
                    owner,
                    condition,
                } => {
                    if is_enter_batch {
                        let ok = entry_filter.from.is_none_or(|prev| prev == *zone);
                        entry_filter.from = Some(*zone);
                        entry_filter.from_owner = *owner;
                        (condition, ok)
                    } else {
                        (
                            condition,
                            self.event_origin(event) == Some(*zone)
                                && self.entered_from_zone_of(event, *owner, controller),
                        )
                    }
                }
                TriggerCondition::EnteredOrCastFrom { zone, condition } => {
                    if is_enter_batch {
                        entry_filter.entered_or_cast_from = Some(*zone);
                        (condition, true)
                    } else {
                        (condition, self.entered_or_cast_from(event, *zone))
                    }
                }
                TriggerCondition::WasCreated { condition } => {
                    if is_enter_batch {
                        entry_filter.was_created = true;
                        (condition, true)
                    } else {
                        (
                            condition,
                            matches!(event, GameEvent::CardMoved { object_id, from: None, .. }
                                if self.state.objects.provenance(*object_id)
                                    .is_some_and(|(_, _, kind)| kind == ObjectKind::Token)),
                        )
                    }
                }
                TriggerCondition::Prepared { condition } => (
                    condition,
                    matches!(event, GameEvent::SpellCast { object_id, .. }
                        if self.spell_on_stack(*object_id).is_some_and(|spell| spell.from_prepared)),
                ),
                TriggerCondition::While { holds, condition } => (
                    condition,
                    self.check_source_condition(holds, controller, object),
                ),
                TriggerCondition::OnceEachTurn { condition, max } => {
                    limit = Some(limit.map_or(*max, |held| held.min(*max)));
                    (condition, true)
                }
                // CR 603.2h: spent by `firing_triggers` and `check_triggers_for_event`.
                TriggerCondition::Once { condition } => (condition, true),
                TriggerCondition::InGraveyard { .. } => return None,
                TriggerCondition::AnyOf(_) => {
                    let any_limit = condition.once_each_turn().then_some(1);
                    return Some((condition, limit.or(any_limit), entry_filter));
                }
                leaf => {
                    debug_assert!(
                        leaf.inner().is_none(),
                        "unhandled trigger wrapper: {leaf:?}"
                    );
                    return Some((leaf, limit, entry_filter));
                }
            };
            if !enabled {
                return None;
            }
            condition = inner;
        }
    }

    /// `set` names the ability set the trigger belongs to (CR 607.1a,
    /// 607.5), so a predicate can read what that set exiled; `None` for a
    /// delayed trigger, which links nothing.
    fn trigger_condition_fires(
        &self,
        condition: &TriggerCondition,
        owner: TriggerOwner<'_>,
        event: &GameEvent,
    ) -> bool {
        let TriggerOwner {
            object: source_object,
            controller: source_controller,
            present: source_was_on_battlefield,
            set,
            ..
        } = owner;
        match (condition, event) {
            (
                TriggerCondition::Exploits {
                    subject,
                    sacrificed,
                },
                GameEvent::PermanentSacrificed {
                    object_id,
                    exploiter: Some(exploiter),
                    ..
                },
            ) => {
                // Both are matched before the sacrifice moves (CR 603.10a):
                // a creature that exploits itself still triggers.
                let Ok(exploiter_permanent) = self.lookup_current_permanent(*exploiter) else {
                    return false;
                };
                let exploiter_controller = self.state.permanents[exploiter_permanent]
                    .as_ref()
                    .map(|permanent| permanent.controller);
                exploiter_controller.is_some_and(|controller| {
                    self.subject_matches_moved(
                        subject,
                        source_object,
                        source_controller,
                        source_was_on_battlefield,
                        (*exploiter, controller),
                        None,
                    )
                }) && self.object_matches_predicate(
                    *object_id,
                    sacrificed,
                    Asker::Source(source_object),
                )
            }
            (
                TriggerCondition::Championed { subject, exiled },
                GameEvent::PermanentChampioned {
                    champion,
                    championed,
                    controller,
                },
            ) => {
                // Matched before the exile moves (CR 603.10a), and only while
                // the champion is on the battlefield (CR 113.6).
                self.subject_matches_moved(
                    subject,
                    source_object,
                    source_controller,
                    source_was_on_battlefield,
                    (*champion, *controller),
                    None,
                ) && self.object_matches_predicate(
                    *championed,
                    exiled,
                    Asker::Source(source_object),
                )
            }
            (
                TriggerCondition::Sacrificed { subject, .. },
                GameEvent::PermanentSacrificed { .. },
            ) => self.subject_matches_moved_object(
                subject,
                source_object,
                source_controller,
                source_was_on_battlefield,
                event,
            ),
            (
                TriggerCondition::EntersTheBattlefield { subject, .. }
                | TriggerCondition::Dies {
                    subject,
                    per: Per::Object,
                }
                | TriggerCondition::LeavesTheBattlefield { subject, .. },
                GameEvent::CardMoved {
                    from,
                    to,
                    departed,
                    craft_material,
                    ..
                },
            ) => {
                let matches_move = match condition {
                    TriggerCondition::EntersTheBattlefield { .. } => {
                        *to == ZoneType::Battlefield && *from != Some(ZoneType::Battlefield)
                    }
                    TriggerCondition::Dies { .. } => {
                        departed.is_some()
                            && *from == Some(ZoneType::Battlefield)
                            && *to == ZoneType::Graveyard
                    }
                    TriggerCondition::LeavesTheBattlefield {
                        to: dest,
                        except_to,
                        while_activating_craft,
                        ..
                    } => {
                        (!*while_activating_craft || *craft_material)
                            && departed.is_some()
                            && *from == Some(ZoneType::Battlefield)
                            && *to != ZoneType::Battlefield
                            && dest.is_none_or(|dest| dest == *to)
                            && except_to.is_none_or(|except| except != *to)
                    }
                    _ => unreachable!(),
                };
                matches_move
                    && self.subject_matches_moved_object(
                        subject,
                        source_object,
                        source_controller,
                        source_was_on_battlefield,
                        event,
                    )
            }
            (
                TriggerCondition::PlaysExiledWithThis { who },
                GameEvent::ExiledCardPlayed { player, exiled },
            ) => {
                who.includes(source_controller, *player)
                    && set.is_some_and(|set| {
                        self.exiled_with(
                            LinkedAbilitySource {
                                creator: source_object,
                                set,
                            },
                            *exiled,
                        )
                    })
            }
            (
                TriggerCondition::PlaysLand {
                    who,
                    min_nth,
                    predicate,
                    played_from,
                    outside_hand,
                    another,
                },
                GameEvent::LandPlayed {
                    player,
                    land,
                    from,
                    nth_this_turn,
                },
            ) => {
                let linked = set.map(|set| LinkedAbilitySource {
                    creator: source_object,
                    set,
                });
                who.includes(source_controller, *player)
                    && min_nth.is_none_or(|min| *nth_this_turn >= min)
                    && (!another || *land != source_object)
                    && played_from.is_none_or(|zone| Some(zone) == *from)
                    && (!outside_hand
                        || *from != Some(ZoneType::Hand)
                        || self.state[*land].owner != *player)
                    && self.object_matches_predicate(
                        *land,
                        predicate,
                        linked.map_or(Asker::Source(source_object), Asker::Linked),
                    )
            }
            (
                TriggerCondition::Expend(threshold),
                GameEvent::SpellCast {
                    caster,
                    spend_before,
                    spend_after,
                    ..
                },
            ) => {
                *caster == source_controller && spend_before < threshold && threshold <= spend_after
            }
            (
                TriggerCondition::ControlChanged { subject, from, to },
                GameEvent::ControlChanged {
                    permanent,
                    from: was,
                    to: now,
                    ..
                },
            ) => {
                from.includes(source_controller, *was)
                    && to.includes(source_controller, *now)
                    && self.subject_matches_permanent(subject, owner, *permanent)
            }
            (
                TriggerCondition::CrewsOrSaddles {
                    subject,
                    crew,
                    saddle,
                },
                GameEvent::CrewsOrSaddles {
                    creature, toward, ..
                },
            ) if match toward {
                crate::state::payment::Toward::Crew => *crew,
                _ => *saddle,
            } =>
            {
                self.subject_matches_permanent(subject, owner, *creature)
            }
            (
                TriggerCondition::Transforms { subject, into, .. },
                GameEvent::PermanentTransformed { permanent },
            ) => {
                self.subject_matches_permanent(subject, owner, *permanent)
                    && into.as_ref().is_none_or(|predicate| {
                        self.permanent_matches_predicate(
                            *permanent,
                            predicate,
                            Asker::Source(source_object),
                        )
                    })
            }
            (
                TriggerCondition::Transforms {
                    subject,
                    or_enters: true,
                    ..
                },
                GameEvent::CardMoved {
                    to: ZoneType::Battlefield,
                    ..
                },
            ) => self.subject_matches_moved_object(
                subject,
                source_object,
                source_controller,
                source_was_on_battlefield,
                event,
            ),
            (TriggerCondition::BecomesPlotted, GameEvent::CardPlotted { object, owner }) => {
                *object == source_object && *owner == source_controller
            }
            (TriggerCondition::YouCycleThis, GameEvent::CardCycled { object, player, .. }) => {
                *object == source_object && *player == source_controller
            }
            (
                TriggerCondition::SpellTargetsOnlyThis { predicate },
                GameEvent::SpellCast {
                    object_id: object,
                    targets,
                    ..
                },
            ) => {
                self.object_matches_predicate(*object, predicate, Asker::Source(source_object))
                    && self.state.permanent_of(source_object).is_some_and(|id| {
                        !targets.is_empty() && targets.iter().all(|t| *t == Target::Permanent(id))
                    })
            }
            (
                TriggerCondition::DealsCombatDamage {
                    subject,
                    to: Some(to),
                    ..
                },
                GameEvent::CombatDamageToPlayers { hits },
            ) => hits
                .iter()
                .any(|hit| self.hit_matches(hit, subject, *to, owner)),
            (
                TriggerCondition::DealsCombatDamage {
                    subject, to: None, ..
                },
                GameEvent::CombatDamageTotals { dealt },
            ) => dealt
                .iter()
                .any(|(dealer, _)| self.subject_matches_damage_source(subject, owner, *dealer)),
            (
                TriggerCondition::BecomesTapped {
                    subject,
                    toward: wanted,
                    first_this_turn: only_first,
                    by: wanted_by,
                    ..
                },
                GameEvent::PermanentTapped {
                    permanent,
                    toward,
                    first_this_turn,
                    by,
                    ..
                },
            ) if (wanted.is_none() || wanted == toward)
                && (*first_this_turn || !only_first)
                && (wanted_by.is_any()
                    || by.is_some_and(|tapper| wanted_by.includes(source_controller, tapper))) =>
            {
                self.subject_matches_permanent(subject, owner, *permanent)
            }
            (
                TriggerCondition::UnlocksDoor { door },
                GameEvent::DoorUnlocked {
                    permanent,
                    door: unlocked,
                    ..
                },
            ) => {
                door == unlocked
                    && self.state.permanents[*permanent]
                        .as_ref()
                        .is_some_and(|p| p.object == source_object)
            }
            (
                TriggerCondition::FullyUnlocksRoom { who },
                GameEvent::DoorUnlocked {
                    permanent,
                    fully_unlocked: true,
                    ..
                },
            ) => self.state.permanents[*permanent]
                .as_ref()
                .is_some_and(|p| who.includes(source_controller, p.controller)),
            (
                TriggerCondition::BecomesAttached {
                    subject,
                    host_whose,
                    host,
                    host_mana_value_at_most_attachment,
                },
                GameEvent::PermanentAttached {
                    attachment,
                    host: attached_to,
                },
            ) => {
                self.subject_matches_permanent(subject, owner, *attachment)
                    && self.attached_host_matches(
                        owner,
                        *host_whose,
                        host,
                        *host_mana_value_at_most_attachment,
                        *attachment,
                        *attached_to,
                    )
            }
            (
                TriggerCondition::TurnedFaceUp { subject, by },
                GameEvent::PermanentTurnedFaceUp {
                    permanent,
                    by: player,
                    ..
                },
            ) => {
                by.includes(source_controller, *player)
                    && self.subject_matches_permanent(subject, owner, *permanent)
            }
            (
                TriggerCondition::BecomesUntapped { subject, .. },
                GameEvent::PermanentUntapped { permanent },
            )
            | (
                TriggerCondition::TappedForMana { subject },
                GameEvent::PermanentTapped {
                    permanent,
                    for_mana: true,
                    ..
                },
            ) => self.subject_matches_permanent(subject, owner, *permanent),
            (
                TriggerCondition::BecomesTargeted {
                    by,
                    spell,
                    players: Some(who),
                    abilities_only,
                    ..
                },
                GameEvent::PlayerTargeted {
                    player,
                    by: targeting,
                    by_controller,
                },
            ) => {
                who.includes(source_controller, *player)
                    && by.includes(source_controller, *by_controller)
                    && self.targeting_object_matches(
                        targeting,
                        *abilities_only,
                        spell.as_ref(),
                        source_object,
                    )
            }
            (
                TriggerCondition::BecomesTargeted {
                    subject,
                    by,
                    spell,
                    abilities_only,
                    first_this_turn,
                    ..
                },
                GameEvent::PermanentTargeted {
                    permanent,
                    by: targeting,
                    by_controller,
                    prior_targeters,
                },
            ) => {
                by.includes(source_controller, *by_controller)
                    && (!*first_this_turn
                        || [PlayerId(0), PlayerId(1)].into_iter().all(|seat| {
                            !by.includes(source_controller, seat)
                                || prior_targeters & (1 << seat.0) == 0
                        }))
                    && self.targeting_object_matches(
                        targeting,
                        *abilities_only,
                        spell.as_ref(),
                        source_object,
                    )
                    && self.subject_matches_permanent(subject, owner, *permanent)
            }
            (
                TriggerCondition::BecomesTargeted {
                    subject,
                    by,
                    spell,
                    abilities_only,
                    spells: true,
                    ..
                },
                GameEvent::SpellTargeted {
                    spell: targeted,
                    by: targeting,
                    by_controller,
                },
            ) => {
                by.includes(source_controller, *by_controller)
                    && self.targeting_object_matches(
                        targeting,
                        *abilities_only,
                        spell.as_ref(),
                        source_object,
                    )
                    && self.subject_matches_spell(
                        subject,
                        source_object,
                        source_controller,
                        *targeted,
                    )
            }
            (
                TriggerCondition::YourAttackingCreatureTriggers,
                GameEvent::AbilityTriggered {
                    controller,
                    attacker: Some(attacker),
                    ..
                },
            ) => {
                *controller == source_controller
                    && self.state.permanents[*attacker]
                        .as_ref()
                        .is_some_and(|permanent| permanent.controller == source_controller)
            }
            (
                TriggerCondition::NthCounter { kind, nth },
                GameEvent::CountersPut {
                    permanent,
                    kind: put,
                    count,
                    total,
                    ..
                },
            ) if kind == put => {
                let threshold = i32::from(*nth);
                self.state.permanent_of(source_object) == Some(*permanent)
                    && total - count < threshold
                    && threshold <= *total
            }
            (
                TriggerCondition::LastCounterRemoved { subject, kind },
                GameEvent::LastCounterRemoved {
                    permanent,
                    kind: removed,
                },
            ) => kind == removed && self.subject_matches_permanent(subject, owner, *permanent),
            (
                TriggerCondition::BecomesMonstrous { subject },
                GameEvent::BecameMonstrous { permanent, .. },
            ) => self.subject_matches_permanent(subject, owner, *permanent),
            (
                TriggerCondition::Explores { subject, revealed },
                GameEvent::Explored {
                    explorer,
                    controller,
                    revealed: card,
                },
            ) => {
                // CR 701.44d: the card as it was revealed, even after it moved.
                let revealed_matches = revealed.as_ref().is_none_or(|predicate| {
                    card.is_some_and(|object| {
                        self.recorded_object_matches_predicate(
                            object,
                            predicate,
                            Asker::Source(source_object),
                        )
                    })
                });
                // CR 701.44c: a departed explorer still explored, by last known information.
                revealed_matches
                    && match self.state.permanent_of(*explorer) {
                        Some(permanent) => {
                            self.subject_matches_permanent(subject, owner, permanent)
                        }
                        None => self.subject_matches_moved(
                            subject,
                            source_object,
                            source_controller,
                            source_was_on_battlefield,
                            (*explorer, *controller),
                            Some(*explorer),
                        ),
                    }
            }
            (TriggerCondition::ScryToBottom { who }, GameEvent::Scried { player, bottom }) => {
                *bottom > 0 && who.includes(source_controller, *player)
            }
            (
                TriggerCondition::BecomesSaddled { subject },
                GameEvent::PermanentSaddled { permanent },
            ) => self.subject_matches_permanent(subject, owner, *permanent),
            (
                TriggerCondition::Enlists { subject },
                GameEvent::CreatureEnlisted { attacker, .. },
            ) => self.subject_matches_permanent(subject, owner, *attacker),
            (
                TriggerCondition::BecomesClassLevel(level),
                GameEvent::ClassLevelGained {
                    permanent,
                    level: gained,
                },
            ) => level == gained && self.state.permanent_of(source_object) == Some(*permanent),
            (
                TriggerCondition::Chapter { chapter },
                GameEvent::CountersPut {
                    permanent,
                    kind: CounterKind::Lore,
                    count,
                    total,
                    ..
                },
            ) => {
                let threshold = i32::from(*chapter);
                self.state.permanent_of(source_object) == Some(*permanent)
                    && if self.read_ahead_entry_turn(*permanent) {
                        // CR 702.155a
                        threshold == *total && *count > 0
                    } else {
                        total - count < threshold && threshold <= *total
                    }
            }
            (
                TriggerCondition::Trains { subject },
                GameEvent::CountersPut {
                    permanent,
                    trained: true,
                    ..
                },
            ) => self.subject_matches_permanent(subject, owner, *permanent),
            (
                TriggerCondition::PutsCountersOn {
                    who,
                    kind,
                    subject,
                    first_this_turn: only_first,
                    ..
                },
                GameEvent::CountersPut {
                    permanent,
                    kind: put,
                    by,
                    first_this_turn,
                    ..
                },
            ) => {
                (*first_this_turn || !only_first)
                    && kind.is_none_or(|kind| kind == *put)
                    && who.includes(source_controller, *by)
                    && self.subject_matches_permanent(subject, owner, *permanent)
            }
            (
                TriggerCondition::PutsCountersOn {
                    who,
                    kind,
                    players: true,
                    ..
                },
                GameEvent::PlayerCountersPut { kind: put, by, .. },
            ) => kind.is_none_or(|kind| kind == *put) && who.includes(source_controller, *by),
            (
                TriggerCondition::CopiesSpell { who, predicate },
                GameEvent::SpellCopied {
                    object_id: object,
                    controller,
                },
            ) => {
                who.includes(source_controller, *controller)
                    && self.object_matches_predicate(
                        *object,
                        predicate,
                        Asker::Source(source_object),
                    )
            }
            (
                TriggerCondition::Casts {
                    who,
                    predicate,
                    nth,
                    min_nth,
                    targets: filter,
                    owner: spell_owner,
                    cast_from,
                    cast_outside_hand,
                    card_only,
                    not_owned_by_caster,
                    modal,
                },
                GameEvent::SpellCast {
                    object_id: object,
                    caster,
                    targets,
                    ..
                },
            ) => {
                let caster = *caster;
                let linked = set.map(|set| LinkedAbilitySource {
                    creator: source_object,
                    set,
                });
                who.includes(source_controller, caster)
                    && (!card_only || self.state[*object].is_card())
                    && spell_owner.includes(source_controller, self.state[*object].owner)
                    && (!not_owned_by_caster || self.state[*object].owner != caster)
                    && (!modal || self.spell_is_modal(*object))
                    && cast_from.is_none_or(|zone| {
                        self.spell_on_stack(*object)
                            .is_some_and(|spell| spell.cast_from == Some(zone))
                    })
                    && (!cast_outside_hand
                        || self.spell_on_stack(*object).is_some_and(|spell| {
                            spell.cast_from != Some(ZoneType::Hand)
                                || self.state[*object].owner != caster
                        }))
                    && self.object_matches_predicate(
                        *object,
                        predicate,
                        linked.map_or(Asker::Source(source_object), Asker::Linked),
                    )
                    && self.targets_match(filter, targets, source_controller, owner)
                    && (nth.is_some() || min_nth.is_some()).then(|| {
                        self.state.turn.cast_of(*object).map(|this| {
                            self.state
                                .turn
                                .casts_for(caster, HistoryTurn::ThisTurn)
                                .iter()
                                .filter(|&&cast| {
                                    cast.ordinal < this.ordinal
                                        // A resolved cast's appearance may be stale. Its slot retains card identity.
                                        && (!card_only || self.state.objects.card_id(cast.object).is_some())
                                        && (!cast_outside_hand || cast.outside_hand)
                                        && self.recorded_cast_matches_predicate(
                                            cast,
                                            predicate,
                                            Asker::Source(source_object),
                                        )
                                })
                                .count()
                        })
                    }).is_none_or(|earlier| {
                        earlier.is_some_and(|earlier| {
                            nth.is_none_or(|n| earlier == n as usize - 1)
                                && min_nth.is_none_or(|n| earlier + 1 >= n as usize)
                        })
                    })
            }
            (
                TriggerCondition::GainsLife {
                    who,
                    nth,
                    player_condition,
                },
                GameEvent::LifeChanged {
                    player,
                    gain_ordinal,
                    ..
                },
            ) => {
                *gain_ordinal > 0
                    && who.includes(source_controller, *player)
                    && nth.is_none_or(|n| n == *gain_ordinal)
                    && player_condition.as_ref().is_none_or(|condition| {
                        self.check_source_condition(condition, *player, source_object)
                    })
            }
            (
                TriggerCondition::DealsDamage {
                    kind,
                    source,
                    to,
                    per,
                    min_amount,
                    max_amount,
                    equal_to_recipient_toughness,
                },
                GameEvent::DamageDealt {
                    source: Some(damage_source),
                    target,
                    combat,
                    amount,
                    only_target,
                    recipient_toughness,
                    ..
                },
            ) => {
                kind.includes(*combat)
                    // A batch compares its summed total instead.
                    && (*per == Per::Batch
                        || (min_amount.is_none_or(|min| *amount as u32 >= min)
                            && max_amount.is_none_or(|max| *amount as u32 <= max)))
                    && (!*equal_to_recipient_toughness
                        || recipient_toughness.is_some_and(|t| *amount as i32 == t))
                    && match (to, target) {
                        (DamageRecipientFilter::Any, _) => true,
                        (
                            DamageRecipientFilter::Player(actor)
                            | DamageRecipientFilter::PlayerOrPlaneswalker(actor),
                            DamageTarget::Player(player),
                        ) => actor.includes(source_controller, *player),
                        (
                            DamageRecipientFilter::PlayerOrPlaneswalker(actor),
                            DamageTarget::Permanent(id),
                        ) => self.state.permanents[*id].as_ref().map_or_else(
                            || {
                                self.departed_permanent_lki(*id).is_some_and(|lki| {
                                    actor.includes(source_controller, lki.controller)
                                        && lki.battlefield.types.is_planeswalker()
                                })
                            },
                            |permanent| {
                                actor.includes(source_controller, permanent.controller)
                                    && self.characteristics(*id).types.is_planeswalker()
                            },
                        ),
                        (DamageRecipientFilter::EnchantedPlayer, DamageTarget::Player(player)) => {
                            self.enchanted_player(source_object) == Some(*player)
                        }
                        (
                            DamageRecipientFilter::Permanent(recipient),
                            DamageTarget::Permanent(permanent),
                        ) => self.damaged_permanent_matches(recipient, owner, *permanent),
                        (
                            DamageRecipientFilter::OnlyTargetPermanent(recipient),
                            DamageTarget::Permanent(permanent),
                        ) => {
                            *only_target
                                && self.damaged_permanent_matches(recipient, owner, *permanent)
                        }
                        (DamageRecipientFilter::This, DamageTarget::Permanent(id)) => {
                            self.permanent_object(*id)
                                .or_else(|| self.departed_permanent_lki(*id).map(|lki| lki.object))
                                == Some(source_object)
                        }
                        _ => false,
                    }
                    && self.subject_matches_damage_source(source, owner, *damage_source)
            }
            (
                TriggerCondition::LosesLife { who },
                GameEvent::LifeChanged {
                    player, old, new, ..
                },
            ) => new < old && who.includes(source_controller, *player),
            (
                TriggerCondition::Draws {
                    except_first_in_draw_step,
                    who,
                    nth,
                    player_condition,
                },
                GameEvent::CardDrawn {
                    player,
                    nth_this_turn,
                    first_in_draw_step,
                },
            ) => {
                who.includes(source_controller, *player)
                    && !(*except_first_in_draw_step && *first_in_draw_step)
                    && nth.is_none_or(|n| n == *nth_this_turn)
                    && player_condition.as_ref().is_none_or(|condition| {
                        self.check_source_condition(condition, *player, source_object)
                    })
            }
            (
                TriggerCondition::ActivatesLoyaltyAbility {
                    who,
                    min_counters_removed,
                },
                GameEvent::LoyaltyAbilityActivated {
                    player,
                    counters_removed,
                    ..
                },
            ) => {
                who.includes(source_controller, *player) && counters_removed >= min_counters_removed
            }
            (TriggerCondition::CommitsCrime { who }, GameEvent::CrimeCommitted { player }) => {
                who.includes(source_controller, *player)
            }
            (
                TriggerCondition::ActivatesAbility {
                    who,
                    source,
                    exhaust_only,
                    nonmana_only,
                    targets,
                    any_zone,
                },
                GameEvent::AbilityActivated {
                    player,
                    source_object: activated,
                    exhaust,
                    stack_ability,
                },
            ) => {
                let asker = Asker::Source(source_object);
                who.includes(source_controller, *player)
                    && (*exhaust || !exhaust_only)
                    && (stack_ability.is_some() || !nonmana_only)
                    && ((*any_zone && source.is_default())
                        || match self.object_lki(*activated) {
                            Some(lki) => self.lki_matches_predicate(lki, source, asker),
                            None => {
                                // A cost can move the source before this event (CR 602.2b).
                                (self.state.permanent_of(*activated).is_some()
                                    || (*any_zone && self.state.object(*activated).is_ok()))
                                    && self.object_matches_predicate(*activated, source, asker)
                            }
                        })
                    && self.activation_targets_match(
                        targets,
                        *stack_ability,
                        source_controller,
                        owner,
                    )
            }
            (
                TriggerCondition::BeginningOf {
                    step,
                    whose,
                    attached_controller,
                    chosen_player,
                },
                GameEvent::StepStarted { step: started },
            ) => {
                let active = self.active_player();
                let step_matches = match *step {
                    TurnStep::SecondMain => {
                        *started == StepKind::PostcombatMain
                            && self.state.turn.history[active.0].postcombat_mains == 1
                    }
                    step => turn_step(*started) == Some(step),
                };
                step_matches
                    && if *chosen_player {
                        self.source_chosen_player(source_object) == Some(active)
                    } else if *attached_controller {
                        let host_controller = || {
                            let aura = self.lookup_current_permanent(source_object).ok()?;
                            let host = self.attached_permanent(aura)?;
                            self.state.permanents[host].as_ref().map(|p| p.controller)
                        };
                        self.enchanted_player(source_object)
                            .or_else(host_controller)
                            == Some(active)
                    } else {
                        whose.includes(source_controller, active)
                    }
            }
            (TriggerCondition::Performs { who, any_of }, _) => {
                performed_action(event).is_some_and(|(player, action)| {
                    who.includes(source_controller, player) && any_of.contains(&action)
                })
            }
            (
                TriggerCondition::Discards {
                    who,
                    per: Per::Object,
                    card,
                },
                GameEvent::CardMoved {
                    discarded: true,
                    controller: player,
                    ..
                },
            ) => {
                who.includes(source_controller, *player)
                    && self.subject_matches_moved_object(
                        card,
                        source_object,
                        source_controller,
                        source_was_on_battlefield,
                        event,
                    )
            }
            (
                TriggerCondition::PutIntoGraveyard {
                    whose,
                    predicate,
                    except_from,
                    ..
                },
                GameEvent::CardMoved {
                    object_id: object,
                    from,
                    to: ZoneType::Graveyard,
                    ..
                },
            ) => {
                let moved = &self.state[*object];
                except_from.is_none_or(|zone| *from != Some(zone))
                    && moved.is_card()
                    && whose.includes(source_controller, moved.owner)
                    && self.object_matches_predicate(
                        *object,
                        predicate,
                        Asker::Source(source_object),
                    )
            }
            _ => false,
        }
    }

    /// The zone a cast spell was cast from, or a moved card came from.
    fn event_origin(&self, event: &GameEvent) -> Option<ZoneType> {
        match event {
            GameEvent::SpellCast { object_id, .. } => self
                .spell_on_stack(*object_id)
                .and_then(|spell| spell.cast_from),
            GameEvent::CardMoved { from, .. } => *from,
            _ => None,
        }
    }

    /// CR 702.149a checks layered power at declaration. Every attacker strictly
    /// below the maximum attacked alongside a stronger creature.
    fn training_attackers(&self, attackers: &[PermanentId]) -> BTreeSet<PermanentId> {
        self.with_layer_board(|board| {
            let powers: Vec<_> = attackers
                .iter()
                .map(|&id| (id, board.view(id).power))
                .collect();
            let maximum = powers
                .iter()
                .map(|&(_, power)| power)
                .max()
                .unwrap_or(i32::MIN);
            powers
                .into_iter()
                .filter_map(|(id, power)| (power < maximum).then_some(id))
                .collect()
        })
    }

    fn hit_matches(
        &self,
        hit: &CombatPlayerHit,
        subject: &TriggerSubject,
        to: Actor,
        owner: TriggerOwner<'_>,
    ) -> bool {
        to.includes(owner.controller, hit.recipient)
            && match subject {
                TriggerSubject::Remembered => owner.remembers(hit.source),
                _ => self
                    .state
                    .permanent_of(hit.source)
                    .is_some_and(|id| self.subject_matches_permanent(subject, owner, id)),
            }
    }

    fn subject_matches_moved_object(
        &self,
        subject: &TriggerSubject,
        source_object: ObjectId,
        source_controller: PlayerId,
        source_was_on_battlefield: bool,
        event: &GameEvent,
    ) -> bool {
        let (moved_object, moved_controller) = match event {
            GameEvent::CardMoved {
                object_id,
                controller,
                ..
            } => (*object_id, *controller),
            GameEvent::PermanentSacrificed {
                object_id,
                controller,
                ..
            } => (*object_id, *controller),
            _ => return false,
        };
        self.subject_matches_moved(
            subject,
            source_object,
            source_controller,
            source_was_on_battlefield,
            (moved_object, moved_controller),
            event.departed_object(),
        )
    }

    /// Whether the object `moved` (its arrival and the player the move
    /// belongs to), departed from `departed`, is `subject`.
    fn subject_matches_moved(
        &self,
        subject: &TriggerSubject,
        source_object: ObjectId,
        source_controller: PlayerId,
        source_was_on_battlefield: bool,
        (moved_object, moved_controller): (ObjectId, PlayerId),
        departed: Option<ObjectId>,
    ) -> bool {
        let lki = departed.and_then(|object| self.object_lki(object));
        // The source is the moved object as it entered, or as it was before
        // it left (CR 603.10a looks back to the departed object).
        let is_source = moved_object == source_object || departed == Some(source_object);
        match subject {
            TriggerSubject::CreatureDamagedByThis => {
                let object = departed.unwrap_or(moved_object);
                source_was_on_battlefield
                    && self.state.turn.damage_pairs.contains(source_object, object)
                    && lki.map_or_else(
                        || {
                            self.lookup_current_permanent(object)
                                .is_ok_and(|id| self.characteristics(id).is_creature())
                        },
                        |lki| lki.was_creature(),
                    )
            }
            TriggerSubject::ThisOr(other) => {
                is_source
                    || self.subject_matches_moved(
                        other,
                        source_object,
                        source_controller,
                        source_was_on_battlefield,
                        (moved_object, moved_controller),
                        departed,
                    )
            }
            TriggerSubject::This => is_source,
            // Needs the whole death batch; `Dies` reads it from `DeathBatch`.
            TriggerSubject::GreatestPower(_) => false,
            TriggerSubject::ChosenBySource => self
                .chosen_objects(source_object)
                .contains(&departed.unwrap_or(moved_object)),
            TriggerSubject::CrewedByThis { predicate } => {
                let object = departed.unwrap_or(moved_object);
                source_was_on_battlefield
                    && self.state.turn.crewed_by(source_object, object)
                    && lki.map_or_else(
                        || {
                            self.object_matches_predicate(
                                moved_object,
                                predicate,
                                Asker::Source(source_object),
                            )
                        },
                        |lki| {
                            self.lki_matches_predicate(lki, predicate, Asker::Source(source_object))
                        },
                    )
            }
            TriggerSubject::Matching {
                whose,
                predicate,
                another,
            } => {
                source_was_on_battlefield
                    && whose.matches(source_controller, moved_controller, || {
                        lki.map(|lki| lki.owner).or_else(|| {
                            self.state
                                .objects
                                .provenance(moved_object)
                                .map(|(_, owner, _)| owner)
                        })
                    })
                    && !(*another && is_source)
                    && lki.map_or_else(
                        || {
                            self.object_matches_predicate(
                                moved_object,
                                predicate,
                                Asker::Source(source_object),
                            )
                        },
                        |lki| {
                            self.lki_matches_predicate(lki, predicate, Asker::Source(source_object))
                        },
                    )
            }
            // Exact-object departures use DelayedTriggerEvent::Leaves.
            TriggerSubject::Remembered => false,
            // The Aura is still attached to the departed object as the
            // event is matched (CR 603.10a).
            TriggerSubject::Attached => self
                .state
                .permanent_of(source_object)
                .and_then(|aura| self.state.permanents[aura].as_ref())
                .and_then(|aura| aura.attached_object())
                .or_else(|| self.object_lki(source_object)?.attached_to?.object())
                .is_some_and(|attached| {
                    Some(attached) == departed && self.state.object_lki.contains(attached)
                }),
        }
    }

    /// The comparison includes creatures that did not match the trigger subject.
    fn greatest_power_before_deaths(
        &self,
        controller: PlayerId,
        deaths: &[crate::flow::event::Death],
    ) -> Option<i32> {
        let survivors = self
            .iter_battlefield_permanents(controller)
            .map(|id| self.layer_view(id))
            .filter(|view| view.types.is_creature())
            .map(|view| view.power);
        let departed = deaths
            .iter()
            .filter(|death| death.controller == controller)
            .filter_map(|death| self.object_lki(death.departed))
            .filter(|lki| lki.was_creature())
            .map(|lki| lki.power);
        survivors.chain(departed).max()
    }

    /// Whether the object that dealt damage matches the triggering subject.
    fn subject_matches_damage_source(
        &self,
        subject: &TriggerSubject,
        owner: TriggerOwner<'_>,
        damage_source: ObjectId,
    ) -> bool {
        let TriggerOwner {
            object: source_object,
            controller: source_controller,
            ..
        } = owner;
        match subject {
            TriggerSubject::ThisOr(other) => {
                damage_source == source_object
                    || self.subject_matches_damage_source(other, owner, damage_source)
            }
            TriggerSubject::This => damage_source == source_object,
            TriggerSubject::Matching {
                whose,
                predicate,
                another,
            } => {
                !(*another && damage_source == source_object)
                    && self.damage_source_in_scope(
                        *whose,
                        Some(predicate),
                        source_controller,
                        source_object,
                        Some(damage_source),
                    )
            }
            TriggerSubject::GreatestPower(_) => false,
            TriggerSubject::Remembered => owner.remembers(damage_source),
            TriggerSubject::Attached
            | TriggerSubject::ChosenBySource
            | TriggerSubject::CreatureDamagedByThis
            | TriggerSubject::CrewedByThis { .. } => self
                .state
                .permanent_of(damage_source)
                .is_some_and(|permanent| self.subject_matches_permanent(subject, owner, permanent)),
        }
    }

    /// A damaged permanent matches while on the battlefield, or as it last
    /// existed once lethal damage has already put it into a graveyard: the
    /// damage event happened to that object (CR 608.2h).
    fn damaged_permanent_matches(
        &self,
        subject: &TriggerSubject,
        owner: TriggerOwner<'_>,
        permanent: PermanentId,
    ) -> bool {
        if self.state.permanents[permanent].is_some() {
            return self.subject_matches_permanent(subject, owner, permanent);
        }
        let Some(lki) = self.departed_permanent_lki(permanent) else {
            return false;
        };
        match subject {
            TriggerSubject::Matching {
                whose,
                predicate,
                another,
            } => {
                whose.matches(owner.controller, lki.controller, || Some(lki.owner))
                    && !(*another && lki.object == owner.object)
                    && self.lki_matches_predicate(lki, predicate, Asker::Source(owner.object))
            }
            TriggerSubject::Remembered => owner.remembers(lki.object),
            _ => false,
        }
    }

    /// The spell or ability that targeted: `abilities_only` admits only an
    /// ability on the stack, `spell` only a spell matching it (CR 113.8), so
    /// asking for both never matches.
    fn targeting_object_matches(
        &self,
        targeting: &Target,
        abilities_only: bool,
        spell: Option<&crate::state::predicate::CardPredicate>,
        source_object: ObjectId,
    ) -> bool {
        (!abilities_only || matches!(targeting, Target::StackAbility(_)))
            && spell.is_none_or(|predicate| match targeting {
                Target::StackSpell(object) => {
                    self.object_matches_predicate(*object, predicate, Asker::Source(source_object))
                }
                _ => false,
            })
    }

    /// A spell on the stack as the subject of a "[subject] spell" trigger.
    /// Relations only a permanent can bear never match.
    fn subject_matches_spell(
        &self,
        subject: &TriggerSubject,
        source_object: ObjectId,
        source_controller: PlayerId,
        object: ObjectId,
    ) -> bool {
        let Some(spell) = self.spell_on_stack(object) else {
            return false;
        };
        match subject {
            TriggerSubject::ThisOr(other) => {
                object == source_object
                    || self.subject_matches_spell(other, source_object, source_controller, object)
            }
            TriggerSubject::This => object == source_object,
            TriggerSubject::Matching {
                whose,
                predicate,
                another,
            } => {
                whose.matches(source_controller, spell.controller, || {
                    Some(self.state[object].owner)
                }) && !(*another && object == source_object)
                    && self.object_matches_predicate(
                        object,
                        predicate,
                        Asker::Source(source_object),
                    )
            }
            _ => false,
        }
    }

    /// CR 701.3a: the permanent an attachment became attached to.
    fn attached_host_matches(
        &self,
        owner: TriggerOwner<'_>,
        whose: crate::state::ability::Whose,
        predicate: &crate::state::predicate::CardPredicate,
        mana_value_at_most_attachment: bool,
        attachment: PermanentId,
        host: PermanentId,
    ) -> bool {
        let Some(permanent) = self.state.permanents[host].as_ref() else {
            return false;
        };
        whose.matches(owner.controller, permanent.controller, || {
            Some(self.state[permanent.object].owner)
        }) && self.permanent_matches_predicate(host, predicate, Asker::Source(owner.object))
            && (!mana_value_at_most_attachment
                || self.permanent_mana_value(host) <= self.permanent_mana_value(attachment))
    }

    fn subject_matches_permanent(
        &self,
        subject: &TriggerSubject,
        owner: TriggerOwner<'_>,
        permanent_id: PermanentId,
    ) -> bool {
        let Some(permanent) = self.state.permanents[permanent_id].as_ref() else {
            return false;
        };
        match subject {
            TriggerSubject::CreatureDamagedByThis => {
                self.state
                    .turn
                    .damage_pairs
                    .contains(owner.object, permanent.object)
                    && self.characteristics(permanent_id).is_creature()
            }
            TriggerSubject::ThisOr(other) => {
                permanent.object == owner.object
                    || self.subject_matches_permanent(other, owner, permanent_id)
            }
            TriggerSubject::This => permanent.object == owner.object,
            TriggerSubject::Remembered => owner.remembers(permanent.object),
            TriggerSubject::GreatestPower(_) => false,
            TriggerSubject::ChosenBySource => self
                .chosen_objects(owner.object)
                .contains(&permanent.object),
            TriggerSubject::CrewedByThis { predicate } => {
                self.state.turn.crewed_by(owner.object, permanent.object)
                    && self.permanent_matches_predicate(
                        permanent_id,
                        predicate,
                        Asker::Source(owner.object),
                    )
            }
            TriggerSubject::Attached => {
                self.state
                    .permanent_of(owner.object)
                    .and_then(|source| self.attached_permanent(source))
                    == Some(permanent_id)
            }
            TriggerSubject::Matching {
                whose,
                predicate,
                another,
            } => {
                whose.matches(owner.controller, permanent.controller, || {
                    Some(self.state[permanent.object].owner)
                }) && !(*another && permanent.object == owner.object)
                    && self.permanent_matches_predicate(
                        permanent_id,
                        predicate,
                        Asker::Source(owner.object),
                    )
            }
        }
    }
}

#[cfg(test)]
#[path = "target_authority_tests.rs"]
mod target_authority_tests;

#[cfg(test)]
#[path = "trigger_filter_tests.rs"]
mod trigger_filter_tests;

impl Game {
    /// CR 702.155a: a Saga with read ahead that entered this turn.
    fn read_ahead_entry_turn(&self, permanent: PermanentId) -> bool {
        self.state.permanents[permanent]
            .as_ref()
            .is_some_and(|saga| saga.entered_this_turn(self.state.turn.turn_number))
            && self
                .characteristics(permanent)
                .keywords
                .has(crate::state::card::Keyword::ReadAhead)
    }
}
