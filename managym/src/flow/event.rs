use std::sync::Arc;

use crate::{
    flow::turn::StepKind,
    state::{
        ability::DayNight,
        card::CardDefId,
        game_object::{ObjectId, PermanentId, PlayerId, PublicId, Target},
        payment::Toward,
        permanent::CounterKind,
        zone::ZoneType,
    },
};

/// Viewer-safe exact identity captured while a rules object still exists.
///
/// This is committed domain-event data, not a presentation queue: the
/// experience adapter decides which typed `PresentationEvent` to project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ObjectEventRef {
    pub entity: PublicId,
    pub incarnation: u32,
}

impl From<ObjectEventRef> for crate::experience::ObjectRenderId {
    fn from(event: ObjectEventRef) -> Self {
        Self {
            entity: event.entity.0,
            incarnation: event.incarnation,
        }
    }
}

/// One permanent's total damage in a damage batch (CR 510.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DamagedPermanent {
    pub object: ObjectId,
    pub amount: i32,
    pub combat: bool,
    /// CR 120.4a.
    pub excess: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum EventSubject {
    Object(ObjectEventRef),
    Player(PlayerId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum EventEntity {
    Object(ObjectEventRef),
    Definition(CardDefId),
    Card(ObjectId),
    Permanent(PermanentId),
    Player(PlayerId),
}

/// One committed hit within a simultaneous combat damage step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct CombatPlayerHit {
    #[serde(serialize_with = "crate::state::game_object::exact")]
    pub source: ObjectId,
    pub recipient: PlayerId,
    pub amount: i32,
}

/// One permanent that died in a simultaneous event: its graveyard arrival,
/// the departed battlefield object and its controller as it last existed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Death {
    #[serde(serialize_with = "crate::state::game_object::exact")]
    pub arrival: ObjectId,
    #[serde(serialize_with = "crate::state::game_object::exact")]
    pub departed: ObjectId,
    pub controller: PlayerId,
}

/// One block assignment in a simultaneous CR 509.3 event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct BlockAssignment {
    pub attacker: PermanentId,
    /// True only for the assignment that changed this attacker from unblocked to blocked.
    pub became_blocked: bool,
    /// Absent when an effect makes an attacker blocked without a creature.
    pub blocker: Option<(PermanentId, BlockerStatus)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum BlockerStatus {
    NewlyBlocking,
    AlreadyBlocking,
    EnteredBlocking,
}

/// One object a batch put into exile (CR 400.7, 603.10a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExiledMove {
    /// The new object in exile.
    pub arrived: ObjectId,
    /// The object as it was in `from`, whose last known information a
    /// look-back trigger reads.
    pub departed: ObjectId,
    pub from: ZoneType,
    /// Who controlled it on the battlefield, else whose zone it left.
    pub controller: PlayerId,
    /// A card rather than a token (CR 111.7).
    pub is_card: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub enum GameEvent {
    PermanentSacrificed {
        #[serde(rename = "card")]
        object_id: ObjectId,
        controller: PlayerId,
        /// The exploit ability's source when this sacrifice is its exploit
        /// (CR 702.110b): that creature exploits the sacrificed one.
        #[serde(skip)]
        exploiter: Option<ObjectId>,
    },
    /// A champion ability exiled `championed` from the battlefield
    /// (CR 702.72c); `champion` is the permanent whose ability did it.
    PermanentChampioned {
        #[serde(serialize_with = "crate::state::game_object::exact")]
        champion: ObjectId,
        #[serde(serialize_with = "crate::state::game_object::exact")]
        championed: ObjectId,
        controller: PlayerId,
    },
    /// Public definition reveal; outside/hidden copies have no public object identity.
    CardRevealed {
        owner: PlayerId,
        definition: CardDefId,
    },
    CardMoved {
        /// CR 400.7e, f, j: the object this move made, never a later
        /// appearance of the same physical card. V16 records its slot only.
        #[serde(rename = "card")]
        object_id: ObjectId,
        /// The exact departure for pre-move facts (CR 603.10a). The v16
        /// event projection has no generation fields; see state/hash.rs.
        #[serde(skip)]
        departed: Option<ObjectId>,
        from: Option<ZoneType>,
        to: ZoneType,
        controller: PlayerId,
        /// This move committed a discard, including one with a replaced destination.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        discarded: bool,
        /// CR 400.7k: this move is a Madness trigger putting an uncast exiled card
        /// into a public zone (not a second discard, but discard-tracking effects
        /// such as Mayhem find this graveyard arrival).
        #[serde(skip)]
        madness_fallback: bool,
        /// Exiled during its controller's craft activation, including by a
        /// mana ability used to pay for it (CR 702.167a, 605.3a).
        #[serde(skip)]
        craft_material: bool,
        /// The card arrived face down: its identity is not public.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        face_down: bool,
        /// The card left a public zone, excluding face-down exile (CR 400.2,
        /// 406.3). Face-down battlefield identities are tracked separately.
        #[serde(skip)]
        public_source: bool,
        /// Every player saw the card as it moved: it arrived face up in a
        /// public zone, or was shuffled into a library. Only a seen card can
        /// trigger its own discard ability (CR 603.2f).
        #[serde(skip)]
        visible: bool,
    },
    DamageDealt {
        source: Option<ObjectId>,
        target: DamageTarget,
        amount: u32,
        /// Combat damage (CR 510.2); everything else is noncombat damage.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        combat: bool,
        /// A spell dealt it to the one permanent all its targets name
        /// (CR 115.1, 115.9c), read while the spell is still on the stack.
        #[serde(skip)]
        only_target: bool,
        /// Damage beyond the lethal amount, read before it was marked
        /// (CR 120.4a); zero for a player and for a noncreature permanent.
        #[serde(skip)]
        excess: u32,
        /// A creature recipient's toughness as the damage was dealt
        /// (CR 120.3); `None` for a player or a noncreature permanent.
        #[serde(skip)]
        recipient_toughness: Option<i32>,
    },
    LifeChanged {
        player: PlayerId,
        old: i32,
        new: i32,
        /// One-based occurrence on a gain, zero on a loss. Set at commit.
        #[serde(skip_serializing_if = "crate::state::is_zero")]
        gain_ordinal: u32,
    },
    SpellCast {
        #[serde(rename = "card")]
        object_id: ObjectId,
        targets: Vec<Target>,
        caster: PlayerId,
        /// Cumulative mana spent casting by the payer before and after payment.
        spend_before: u32,
        spend_after: u32,
    },
    /// A copy of a spell was put onto the stack without being cast
    /// (CR 707.10).
    SpellCopied {
        #[serde(rename = "card")]
        object_id: ObjectId,
        controller: PlayerId,
    },
    SpellResolved {
        #[serde(rename = "card")]
        object_id: ObjectId,
    },
    SpellCountered {
        #[serde(rename = "card")]
        object_id: ObjectId,
        by: Option<ObjectId>,
    },
    /// An activated or triggered ability was countered (CR 701.6b): its
    /// stack id, the card it came from, its controller and the countering
    /// source.
    AbilityCountered {
        ability: PublicId,
        #[serde(rename = "source_card", skip_serializing_if = "Option::is_none")]
        source_object: Option<ObjectId>,
        controller: PlayerId,
        by: Option<ObjectId>,
    },
    /// A triggered ability was put on the stack as `ability`; `attacker` is
    /// the attacking creature whose attack triggered its own ability.
    AbilityTriggered {
        /// `None` for a player's inherent ability (CR 702.179d).
        #[serde(rename = "source_card", skip_serializing_if = "Option::is_none")]
        source_object: Option<ObjectId>,
        controller: PlayerId,
        ability: PublicId,
        #[serde(skip_serializing_if = "Option::is_none")]
        attacker: Option<PermanentId>,
    },
    /// A player activated a loyalty ability (CR 606) once its costs were
    /// paid (CR 602.2b, 601.2i): its exact source and the loyalty counters that
    /// payment removed (none for a [+N] or [0] cost).
    LoyaltyAbilityActivated {
        player: PlayerId,
        #[serde(rename = "source_card")]
        source_object: ObjectId,
        #[serde(skip_serializing_if = "crate::state::is_zero")]
        counters_removed: u32,
    },
    /// A player committed a crime (CR 700.13): a spell they cast or an
    /// ability they activated or put on the stack targeted an opponent or
    /// something an opponent controls or owns in a graveyard. At most once
    /// per spell or ability (CR 700.13). Trigger-only.
    CrimeCommitted {
        player: PlayerId,
    },
    /// A player activated an ability (CR 602.2b, 601.2i), a mana ability included
    /// (CR 605.3b), of `source_object` as it was at activation.
    /// Trigger-only (`Game::emit_trigger_event`), and emitted only while an
    /// ability watches activations.
    AbilityActivated {
        player: PlayerId,
        source_object: ObjectId,
        /// An exhaust ability (CR 702.177a).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        exhaust: bool,
        /// The activation on the stack; `None` for a mana ability (CR 605.3b).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stack_ability: Option<PublicId>,
    },
    /// A player drew a card (CR 121.2).
    CardDrawn {
        player: PlayerId,
        nth_this_turn: u32,
        /// The first card the active player drew in their draw step (CR 504.1).
        #[serde(skip)]
        first_in_draw_step: bool,
    },
    /// A permanent transitioned from untapped to tapped.
    PermanentTapped {
        permanent: PermanentId,
        for_mana: bool,
        /// The cost this tap paid, when it paid one (crew, saddle, teamwork).
        #[serde(skip_serializing_if = "Option::is_none")]
        toward: Option<Toward>,
        /// It had not become tapped yet this turn.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        first_this_turn: bool,
        /// The player who tapped it (CR 701.26a); `None` when no player did,
        /// as in a regeneration replacement (CR 701.19a).
        #[serde(skip)]
        by: Option<PlayerId>,
    },
    /// A permanent transitioned from tapped to untapped.
    PermanentUntapped {
        permanent: PermanentId,
    },
    MonarchChanged {
        from: Option<PlayerId>,
        to: PlayerId,
    },
    /// It became day or night (CR 732.2); `from` is absent when it was
    /// neither, which is no change of day to night or night to day.
    DayNightChanged {
        from: Option<DayNight>,
        to: DayNight,
    },
    /// A permanent became the target of a spell or ability (ward, CR
    /// 702.21): `by` is a `Target::StackSpell` or `Target::StackAbility`.
    PermanentTargeted {
        permanent: PermanentId,
        by: Target,
        by_controller: PlayerId,
        /// Seats (bit `seat`) whose spells or abilities already targeted
        /// this permanent this turn, before this event. Zero unless a card
        /// reads it (CR 603.2).
        #[serde(skip_serializing_if = "crate::state::is_zero")]
        prior_targeters: u8,
    },
    /// A spell on the stack became the target of a spell or ability
    /// (CR 115.1).
    SpellTargeted {
        spell: ObjectId,
        by: Target,
        by_controller: PlayerId,
    },
    /// A player became the target of a spell or ability (CR 115.1).
    PlayerTargeted {
        player: PlayerId,
        by: Target,
        by_controller: PlayerId,
    },
    /// The declare-attackers turn-based action completed with one or more
    /// attackers (CR 508.1 — attack triggers fire on the whole batch).
    AttackersDeclared {
        player: PlayerId,
        attackers: Vec<PermanentId>,
        #[allow(clippy::box_collection)] // a thin pointer; `Vec` would widen every event
        #[serde(skip_serializing_if = "Option::is_none")]
        permanent_defenders: Option<Box<Vec<(PermanentId, super::combat::AttackTarget)>>>,
        /// The attackers' total power as they were declared (negative
        /// totals read zero).
        total_power: u32,
        /// The greatest `total_power` among this player's earlier
        /// declarations this turn, so "the first time each turn" survives
        /// the history update this declaration makes.
        earlier_max_power: u32,
    },
    /// Viewer-safe attacker identities captured at declaration completion.
    CombatAttackersDeclared {
        player: PlayerId,
        defender: PlayerId,
        attackers: Vec<ObjectEventRef>,
        #[allow(clippy::box_collection)] // a thin pointer; `Vec` would widen every event
        #[serde(skip_serializing_if = "Option::is_none")]
        permanent_defenders: Option<Box<Vec<(ObjectEventRef, ObjectEventRef)>>>,
    },
    /// Block changes from a declaration, an effect, or a simultaneous entry batch.
    /// Trigger-only (CR 509.3).
    BlocksAssigned(Vec<BlockAssignment>),
    /// Viewer-safe assignments after the complete blocker declaration loop.
    BlockersDeclared {
        assignments: Vec<(ObjectEventRef, Vec<ObjectEventRef>)>,
    },
    /// Combat damage in native assignment order.
    CombatDamageDealt {
        source: ObjectEventRef,
        target: EventSubject,
        amount: u32,
    },
    /// `by` put `count` (> 0) `kind` counters on a permanent (CR 122.6),
    /// leaving `total` of that kind on it.
    CountersPut {
        permanent: PermanentId,
        kind: CounterKind,
        count: i32,
        total: i32,
        by: PlayerId,
        /// +1/+1 counters a resolving training ability put on its source:
        /// that creature trained (CR 702.149c).
        #[serde(skip)]
        trained: bool,
        /// The first counters put on this permanent this turn (CR 122.6).
        #[serde(skip)]
        first_this_turn: bool,
    },
    /// `by` put `count` (> 0) `kind` counters on a player (CR 122.6).
    PlayerCountersPut {
        player: PlayerId,
        kind: CounterKind,
        count: i32,
        by: PlayerId,
    },
    /// The last `kind` counter left a permanent that had some (CR 702.63a).
    LastCounterRemoved {
        permanent: PermanentId,
        kind: CounterKind,
    },
    /// A Class became `level` (CR 717.2a).
    ClassLevelGained {
        permanent: PermanentId,
        level: u8,
    },
    /// A player bent (waterbend, earthbend, firebend or airbend).
    Bent {
        player: PlayerId,
        kind: crate::flow::turn::Bending,
    },
    /// A player scried (CR 701.22).
    Scried {
        player: PlayerId,
        /// Cards the scry put on the bottom of the library (CR 701.22a).
        #[serde(default, skip_serializing_if = "crate::state::is_zero")]
        bottom: u32,
    },
    /// A player proliferated.
    Proliferated {
        player: PlayerId,
    },
    /// A player chose one or more modes for a spell or ability (CR 700.17).
    FacedDilemma {
        player: PlayerId,
    },
    /// A player finished surveilling, even with an empty library (CR 701.25).
    Surveilled {
        player: PlayerId,
    },
    /// A player manifested dread (CR 701.62), even with fewer than two cards
    /// in their library (CR 701.62b). `graveyard_cards` are the cards that
    /// actually arrived in the graveyard this way.
    ManifestedDread {
        player: PlayerId,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        graveyard_cards: Vec<ObjectId>,
    },
    /// A permanent connived, even when its draw or discard did not happen (CR 701.50f).
    Connived {
        player: PlayerId,
    },
    Voted {
        player: PlayerId,
        #[serde(serialize_with = "crate::state::game_object::exact")]
        object: ObjectId,
    },
    /// A player flipped a coin and won or lost the flip (CR 705.2).
    CoinFlipped {
        player: PlayerId,
        won: bool,
    },
    /// A player rolled a `sides`-sided die with this natural result (CR 706.2).
    DieRolled {
        player: PlayerId,
        sides: u8,
        result: u8,
    },
    /// A player searched their library (CR 701.23), whatever it found.
    LibrarySearched {
        player: PlayerId,
    },
    /// The creatures that dealt combat damage to a player in one combat
    /// damage step (CR 510.2).
    CombatDamageToPlayers {
        hits: Vec<CombatPlayerHit>,
    },
    /// Cards `owner` owns left their graveyard in one batch; `cards` are
    /// their graveyard appearances (CR 603.10a). Built for trigger matching.
    CardsLeftGraveyard {
        owner: PlayerId,
        #[serde(skip)]
        cards: Vec<ObjectId>,
    },
    /// Objects put into exile in one batch, each with the zone it left. Built
    /// for trigger matching.
    CardsExiled {
        #[serde(skip)]
        cards: Vec<ExiledMove>,
    },
    /// Cards put into a library in one batch, each with the zone it left.
    /// Built for trigger matching.
    CardsPutIntoLibrary {
        #[serde(skip)]
        cards: Vec<(ObjectId, ZoneType)>,
    },
    /// Trigger occurrence for one permanent dealt damage in a damage batch,
    /// summed across its sources (CR 510.2).
    PermanentDealtDamage {
        object: ObjectId,
        amount: i32,
        /// Every permanent dealt damage in the same batch, in order, and this
        /// one's position, for "one or more" triggers (CR 603.2c).
        #[serde(skip)]
        batch: Arc<[DamagedPermanent]>,
        #[serde(skip)]
        index: usize,
    },
    /// A player played a land or cast a spell from exile; `exiled` is the
    /// card's exile appearance, which linked abilities name (CR 607.2a).
    /// Trigger-only (`Game::emit_trigger_event`).
    ExiledCardPlayed {
        player: PlayerId,
        exiled: ObjectId,
    },
    /// A player played a land (CR 305.1); `land` is its battlefield
    /// appearance. Trigger-only (`Game::emit_trigger_event`).
    LandPlayed {
        player: PlayerId,
        nth_this_turn: u32,
        land: ObjectId,
        /// The zone the land was played from (CR 305.1), read before it moves;
        /// `None` from outside the game (CR 400.11).
        from: Option<ZoneType>,
    },
    /// Ledger-only: a land play from outside the player's own hand committed
    /// its allowance, even if an entry replacement redirects the move.
    LandPlayedOutsideHand {
        player: PlayerId,
    },
    /// Each permanent that dealt combat damage in one combat damage step,
    /// to any recipients, with its total (CR 510.2): a trailing trample
    /// split is one entry. Trigger-only (`Game::emit_trigger_event`); the
    /// ledger records the same damage as `DamageDealt`.
    CombatDamageTotals {
        dealt: Vec<(ObjectId, u32)>,
    },
    /// The permanents one simultaneous event put from the battlefield into
    /// a graveyard (CR 700.4), for "one or more ... die" triggers.
    /// Trigger-only (`Game::emit_trigger_event`).
    DeathBatch {
        deaths: Vec<Death>,
    },
    /// Every event one simultaneous commit emitted, for "one or more"
    /// triggers (CR 603.2c) that fire once for the whole batch. Built by the
    /// trigger drain; trigger-only.
    Simultaneous {
        events: Vec<GameEvent>,
    },
    /// Ends the open simultaneous batch: events emitted after it are a
    /// separate commit (CR 603.2c), e.g. two taps paid one after the other.
    /// Trigger-only; the drain consumes it.
    BatchBreak,
    /// One simultaneous state-based death batch in deterministic object order.
    PermanentsDied {
        objects: Vec<ObjectEventRef>,
    },
    /// A creature paid a crew or saddle cost (CR 702.122b, 702.171c), before the
    /// ability resolves; `toward` is `Toward::Crew` or `Toward::Saddle`.
    CrewsOrSaddles {
        creature: PermanentId,
        target: PermanentId,
        toward: crate::state::payment::Toward,
    },
    /// A permanent turned over without changing appearance identity (CR 701.27).
    PermanentTransformed {
        permanent: PermanentId,
    },
    /// A permanent's controller changed (CR 108.4, 110.2); emitted after the
    /// new controller is installed, so `from` and `to` are never equal.
    ControlChanged {
        object: ObjectId,
        permanent: PermanentId,
        from: PlayerId,
        to: PlayerId,
    },
    TurnStarted {
        player: PlayerId,
        turn_number: u32,
    },
    StepStarted {
        step: StepKind,
    },
    /// One player's committed discards in a simultaneous event, as the
    /// cards arrived. Trigger-only.
    CardsDiscarded {
        player: PlayerId,
        cards: Vec<ObjectId>,
    },
    /// The cycling activation is on the stack and its discard has committed.
    CardCycled {
        #[serde(serialize_with = "crate::state::game_object::exact")]
        object: ObjectId,
        player: PlayerId,
        /// The announced X of cycling {X}; 0 for fixed costs.
        #[serde(skip_serializing_if = "crate::state::is_zero")]
        x: u8,
    },
    /// A card in exile became plotted (CR 702.170a).
    CardPlotted {
        #[serde(serialize_with = "crate::state::game_object::exact")]
        object: ObjectId,
        owner: PlayerId,
    },
    /// The same permanent with its face revealed (CR 708.8).
    PermanentTurnedFaceUp {
        permanent: PermanentId,
        /// The player who turned it face up (CR 708.8).
        by: PlayerId,
        /// The announced X of a turn-up cost such as disguise {X}; 0 otherwise.
        #[serde(skip_serializing_if = "crate::state::is_zero")]
        x: u8,
    },
    /// CR 709.5, 116.2k: a Room's door became unlocked.
    DoorUnlocked {
        permanent: PermanentId,
        door: crate::state::permanent::RoomDoor,
        /// CR 709.5e: both doors are unlocked once this one is.
        fully_unlocked: bool,
    },
    /// An Aura, Equipment or Fortification became attached to a permanent
    /// (CR 701.3a); not emitted when it was already attached to that host (CR 701.3b).
    PermanentAttached {
        attachment: PermanentId,
        host: PermanentId,
    },
    /// A player discovered `value` (CR 701.57a–b), after the card was cast or
    /// put into hand and the rest went to the bottom.
    Discovered {
        player: PlayerId,
        value: u32,
    },
    Investigated {
        player: PlayerId,
    },
    /// A player foraged (CR 701.61a); once the Food is sacrificed or the third card exiled.
    Foraged {
        player: PlayerId,
    },
    /// A player collected evidence (CR 701.59a), once per paid cost,
    /// including X = 0 with no cards exiled.
    CollectedEvidence {
        player: PlayerId,
    },
    /// A Case became solved (CR 720.3b); never for one already solved.
    SolvedCase {
        player: PlayerId,
        permanent: PermanentId,
    },
    /// CR 509.1h, 509.3g. Trigger-only, once at the end of declaration.
    AttackersUnblocked {
        player: PlayerId,
        attackers: Vec<(PermanentId, Option<super::combat::AttackTarget>)>,
    },
    /// A permanent became monstrous (CR 701.37a); `amount` is the monstrosity
    /// number it became monstrous with (CR 701.37c).
    BecameMonstrous {
        permanent: PermanentId,
        amount: i32,
    },
    /// A Mount that was not saddled became saddled (CR 702.171b).
    PermanentSaddled {
        permanent: PermanentId,
    },
    RingTempted {
        player: PlayerId,
        bearer: Option<ObjectId>,
    },
    /// `attacker` tapped `enlisted` to pay its enlist cost (CR 702.154a).
    CreatureEnlisted {
        attacker: PermanentId,
        enlisted: PermanentId,
    },
    /// CR 702.174d: `player` gave a gift.
    GaveGift {
        player: PlayerId,
    },
    /// `explorer` finished exploring (CR 701.44a) under `controller`'s last
    /// known control (CR 701.44c). `revealed` is the card that explore
    /// revealed, if any (CR 701.44d).
    Explored {
        explorer: ObjectId,
        controller: PlayerId,
        revealed: Option<ObjectId>,
    },
}

const _: () = assert!(std::mem::size_of::<GameEvent>() <= 56);

/// The trigger index reserves the next four bits for entry and state triggers.
pub(super) const FIRST_RESERVED_TRIGGER_BIT: u64 = 62;

/// Only kinds used by trigger conditions occupy trigger index bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    PermanentSacrificed,
    PermanentChampioned,
    CardMoved,
    DamageDealt,
    LifeChanged,
    SpellCast,
    SpellCopied,
    AbilityTriggered,
    CardDrawn,
    PermanentTapped,
    PermanentTargeted,
    PlayerTargeted,
    SpellTargeted,
    AttackersDeclared,
    CountersPut,
    PlayerCountersPut,
    ClassLevelGained,
    Bent,
    Scried,
    LibrarySearched,
    CombatDamageToPlayers,
    CombatDamageTotals,
    StepStarted,
    Surveilled,
    ManifestedDread,
    Connived,
    Proliferated,
    FacedDilemma,
    CardsLeftGraveyard,
    PermanentDealtDamage,
    ExiledCardPlayed,
    LandPlayed,
    PermanentUntapped,
    LoyaltyAbilityActivated,
    CrimeCommitted,
    AbilityActivated,
    DeathBatch,
    Simultaneous,
    CardsDiscarded,
    BlocksAssigned,
    CardCycled,
    CardPlotted,
    PermanentTransformed,
    ControlChanged,
    CrewsOrSaddles,
    LastCounterRemoved,
    CardsExiled,
    CardsPutIntoLibrary,
    PermanentTurnedFaceUp,
    PermanentAttached,
    DoorUnlocked,
    Discovered,
    Investigated,
    Foraged,
    CollectedEvidence,
    SolvedCase,
    AttackersUnblocked,
    BecameMonstrous,
    CreatureEnlisted,
    GaveGift,
    PermanentSaddled,
    Explored,

    // The explicit discriminant prevents indexed kinds from using reserved bits.
    CardRevealed = FIRST_RESERVED_TRIGGER_BIT as isize,
    SpellResolved,
    SpellCountered,
    AbilityCountered,
    CombatAttackersDeclared,
    BlockersDeclared,
    CombatDamageDealt,
    CoinFlipped,
    DieRolled,
    PermanentsDied,
    TurnStarted,
    BatchBreak,
    DayNightChanged,
    MonarchChanged,
    LandPlayedOutsideHand,
    Voted,
    RingTempted,
}

impl GameEvent {
    /// The exact pre-move appearance, including after the successor moves
    /// again. Rules readers never recover this from a storage row.
    pub(crate) fn departed_object(&self) -> Option<ObjectId> {
        match self {
            Self::CardMoved { departed, .. } => *departed,
            _ => None,
        }
    }

    pub fn kind(&self) -> EventKind {
        match self {
            GameEvent::PermanentSacrificed { .. } => EventKind::PermanentSacrificed,
            GameEvent::PermanentChampioned { .. } => EventKind::PermanentChampioned,
            GameEvent::CardRevealed { .. } => EventKind::CardRevealed,
            GameEvent::CardMoved { .. } => EventKind::CardMoved,
            GameEvent::CardsDiscarded { .. } => EventKind::CardsDiscarded,
            GameEvent::CardsLeftGraveyard { .. } => EventKind::CardsLeftGraveyard,
            GameEvent::CardsExiled { .. } => EventKind::CardsExiled,
            GameEvent::CardsPutIntoLibrary { .. } => EventKind::CardsPutIntoLibrary,
            GameEvent::PermanentDealtDamage { .. } => EventKind::PermanentDealtDamage,
            GameEvent::ExiledCardPlayed { .. } => EventKind::ExiledCardPlayed,
            GameEvent::LandPlayed { .. } => EventKind::LandPlayed,
            GameEvent::LandPlayedOutsideHand { .. } => EventKind::LandPlayedOutsideHand,
            GameEvent::DamageDealt { .. } => EventKind::DamageDealt,
            GameEvent::LifeChanged { .. } => EventKind::LifeChanged,
            GameEvent::SpellCast { .. } => EventKind::SpellCast,
            GameEvent::SpellResolved { .. } => EventKind::SpellResolved,
            GameEvent::SpellCopied { .. } => EventKind::SpellCopied,
            GameEvent::SpellCountered { .. } => EventKind::SpellCountered,
            GameEvent::AbilityCountered { .. } => EventKind::AbilityCountered,
            GameEvent::AbilityTriggered { .. } => EventKind::AbilityTriggered,
            GameEvent::LoyaltyAbilityActivated { .. } => EventKind::LoyaltyAbilityActivated,
            GameEvent::CrimeCommitted { .. } => EventKind::CrimeCommitted,
            GameEvent::AbilityActivated { .. } => EventKind::AbilityActivated,
            GameEvent::DeathBatch { .. } => EventKind::DeathBatch,
            GameEvent::Simultaneous { .. } => EventKind::Simultaneous,
            GameEvent::BatchBreak => EventKind::BatchBreak,
            GameEvent::CardDrawn { .. } => EventKind::CardDrawn,
            GameEvent::PermanentTapped { .. } => EventKind::PermanentTapped,
            GameEvent::PermanentUntapped { .. } => EventKind::PermanentUntapped,
            GameEvent::PermanentTurnedFaceUp { .. } => EventKind::PermanentTurnedFaceUp,
            GameEvent::DoorUnlocked { .. } => EventKind::DoorUnlocked,
            GameEvent::PermanentAttached { .. } => EventKind::PermanentAttached,
            GameEvent::PermanentTransformed { .. } => EventKind::PermanentTransformed,
            GameEvent::ControlChanged { .. } => EventKind::ControlChanged,
            GameEvent::MonarchChanged { .. } => EventKind::MonarchChanged,
            GameEvent::DayNightChanged { .. } => EventKind::DayNightChanged,
            GameEvent::PermanentTargeted { .. } => EventKind::PermanentTargeted,
            GameEvent::PlayerTargeted { .. } => EventKind::PlayerTargeted,
            GameEvent::SpellTargeted { .. } => EventKind::SpellTargeted,
            GameEvent::AttackersDeclared { .. } => EventKind::AttackersDeclared,
            GameEvent::CombatAttackersDeclared { .. } => EventKind::CombatAttackersDeclared,
            GameEvent::CardCycled { .. } => EventKind::CardCycled,
            GameEvent::CardPlotted { .. } => EventKind::CardPlotted,
            GameEvent::BlocksAssigned(_) => EventKind::BlocksAssigned,
            GameEvent::AttackersUnblocked { .. } => EventKind::AttackersUnblocked,
            GameEvent::BlockersDeclared { .. } => EventKind::BlockersDeclared,
            GameEvent::CombatDamageDealt { .. } => EventKind::CombatDamageDealt,
            GameEvent::CountersPut { .. } => EventKind::CountersPut,
            GameEvent::PlayerCountersPut { .. } => EventKind::PlayerCountersPut,
            GameEvent::LastCounterRemoved { .. } => EventKind::LastCounterRemoved,
            GameEvent::ClassLevelGained { .. } => EventKind::ClassLevelGained,
            GameEvent::BecameMonstrous { .. } => EventKind::BecameMonstrous,
            GameEvent::PermanentSaddled { .. } => EventKind::PermanentSaddled,
            GameEvent::CreatureEnlisted { .. } => EventKind::CreatureEnlisted,
            GameEvent::Explored { .. } => EventKind::Explored,
            GameEvent::Bent { .. } => EventKind::Bent,
            GameEvent::Scried { .. } => EventKind::Scried,
            GameEvent::Surveilled { .. } => EventKind::Surveilled,
            GameEvent::ManifestedDread { .. } => EventKind::ManifestedDread,
            GameEvent::Connived { .. } => EventKind::Connived,
            GameEvent::RingTempted { .. } => EventKind::RingTempted,
            GameEvent::Discovered { .. } => EventKind::Discovered,
            GameEvent::Investigated { .. } => EventKind::Investigated,
            GameEvent::Foraged { .. } => EventKind::Foraged,
            GameEvent::CollectedEvidence { .. } => EventKind::CollectedEvidence,
            GameEvent::SolvedCase { .. } => EventKind::SolvedCase,
            GameEvent::GaveGift { .. } => EventKind::GaveGift,
            GameEvent::Proliferated { .. } => EventKind::Proliferated,
            GameEvent::FacedDilemma { .. } => EventKind::FacedDilemma,
            GameEvent::LibrarySearched { .. } => EventKind::LibrarySearched,
            GameEvent::Voted { .. } => EventKind::Voted,
            GameEvent::CoinFlipped { .. } => EventKind::CoinFlipped,
            GameEvent::DieRolled { .. } => EventKind::DieRolled,
            GameEvent::CombatDamageToPlayers { .. } => EventKind::CombatDamageToPlayers,
            GameEvent::CombatDamageTotals { .. } => EventKind::CombatDamageTotals,
            GameEvent::PermanentsDied { .. } => EventKind::PermanentsDied,
            GameEvent::CrewsOrSaddles { .. } => EventKind::CrewsOrSaddles,
            GameEvent::TurnStarted { .. } => EventKind::TurnStarted,
            GameEvent::StepStarted { .. } => EventKind::StepStarted,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub enum DamageTarget {
    Player(PlayerId),
    Permanent(PermanentId),
}

/// The committed rules-event ledger, in emission order.
///
/// Every `SEGMENT` events the unsealed tail is sealed into an immutable,
/// reference-counted segment, so a fork shares the game's history and copies
/// at most one partial segment: cloning a long game no longer costs its past.
/// Readers see one ordered sequence; `Index`, `iter` and `len` cover the
/// whole ledger, and `take` drains it like the `Vec` it replaces.
#[derive(Clone, Debug, Default)]
pub struct EventLedger {
    sealed: Option<Arc<Segment>>,
    tail: Vec<GameEvent>,
}

#[derive(Debug)]
struct Segment {
    earlier: Option<Arc<Segment>>,
    events: Vec<GameEvent>,
    /// Events in this segment and every earlier one.
    len: usize,
}

const SEGMENT: usize = 32;

impl EventLedger {
    pub fn push(&mut self, event: GameEvent) {
        if self.tail.len() == SEGMENT {
            let events = std::mem::replace(&mut self.tail, Vec::with_capacity(SEGMENT));
            let len = self.sealed_len() + events.len();
            self.sealed = Some(Arc::new(Segment {
                earlier: self.sealed.take(),
                events,
                len,
            }));
        }
        self.tail.push(event);
    }

    fn sealed_len(&self) -> usize {
        self.sealed.as_ref().map_or(0, |segment| segment.len)
    }

    pub fn len(&self) -> usize {
        self.sealed_len() + self.tail.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Sealed segments, oldest first.
    fn segments(&self) -> Vec<&[GameEvent]> {
        let mut segments = Vec::new();
        let mut cursor = self.sealed.as_deref();
        while let Some(segment) = cursor {
            segments.push(segment.events.as_slice());
            cursor = segment.earlier.as_deref();
        }
        segments.reverse();
        segments
    }

    pub fn iter(&self) -> impl Iterator<Item = &GameEvent> {
        self.segments()
            .into_iter()
            .flatten()
            .chain(self.tail.iter())
    }

    pub fn get(&self, index: usize) -> Option<&GameEvent> {
        let sealed_len = self.sealed_len();
        if index >= sealed_len {
            return self.tail.get(index - sealed_len);
        }
        let mut cursor = self.sealed.as_deref();
        while let Some(segment) = cursor {
            let start = segment.len - segment.events.len();
            if index >= start {
                return segment.events.get(index - start);
            }
            cursor = segment.earlier.as_deref();
        }
        None
    }

    /// Remove and return every event, oldest first.
    pub fn take(&mut self) -> Vec<GameEvent> {
        let events = self.iter().cloned().collect();
        self.clear();
        events
    }

    pub fn clear(&mut self) {
        self.sealed = None;
        self.tail.clear();
    }
}

impl std::ops::Index<usize> for EventLedger {
    type Output = GameEvent;

    fn index(&self, index: usize) -> &GameEvent {
        self.get(index).expect("event index within the ledger")
    }
}

/// Equal ledgers hold the same events, however they are segmented.
impl PartialEq for EventLedger {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().eq(other.iter())
    }
}

impl Eq for EventLedger {}

impl PartialEq<Vec<GameEvent>> for EventLedger {
    fn eq(&self, other: &Vec<GameEvent>) -> bool {
        self.len() == other.len() && self.iter().eq(other.iter())
    }
}

/// Serializes as the plain event sequence, so witnesses and hashes read
/// exactly what the `Vec` they replace produced.
impl serde::Serialize for EventLedger {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn life(new: i32) -> GameEvent {
        GameEvent::LifeChanged {
            player: PlayerId(0),
            old: new + 1,
            new,
            gain_ordinal: 0,
        }
    }

    #[test]
    fn ledger_reads_as_one_sequence_across_sealed_segments_and_forks() {
        let mut ledger = EventLedger::default();
        let count = 3 * SEGMENT + 5;
        for index in 0..count {
            ledger.push(life(index as i32));
        }
        let expected: Vec<_> = (0..count as i32).map(life).collect();
        assert_eq!(ledger.len(), count);
        assert_eq!(ledger, expected);
        assert!(ledger.iter().eq(expected.iter()));
        for (index, event) in expected.iter().enumerate() {
            assert_eq!(&ledger[index], event);
        }
        assert_eq!(ledger.get(count), None);
        assert_eq!(
            serde_json::to_value(&ledger).unwrap(),
            serde_json::to_value(&expected).unwrap()
        );

        // A fork shares the sealed history and diverges independently.
        let mut fork = ledger.clone();
        fork.push(life(-1));
        ledger.push(life(-2));
        assert_eq!(ledger.len(), count + 1);
        assert_eq!(fork[count], life(-1));
        assert_eq!(ledger[count], life(-2));
        assert_ne!(fork, ledger);
        assert!(fork.iter().take(count).eq(expected.iter()));

        let drained = ledger.take();
        assert_eq!(drained.len(), count + 1);
        assert_eq!(drained[..count], expected[..]);
        assert!(ledger.is_empty());
        assert_eq!(fork.len(), count + 1, "draining one fork leaves the other");
    }
}
