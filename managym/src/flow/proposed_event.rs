//! Typed proposed-event, replacement/prevention, and commit pipeline.
//!
//! `GameEvent` remains the factual committed-event stream consumed by
//! triggers, observations, and presentation. A batch retains proposals until
//! every replacement has been chosen, then commits them under one pre-event
//! source snapshot and returns its results with the consequences its caller
//! runs next.

use super::history_reads::PlayerHistoryFact;
use super::turn::{NextTurn, SkippedTurnAction};
use crate::agent::action::AgentError;
use crate::state::ability::{InlineTrigger, TriggerCarrier};
use std::{cell::LazyCell, collections::VecDeque, sync::Arc};

use super::{
    decision::{Decision, Frame, FrameEnv},
    identity::{DepartedObject, LatestAppearance, Transition},
    knowledge::Audience,
    layers::{EnteringPermanent, EntryMoment},
    priority::MandatoryLoopWatch,
    statics::{Asker, Characteristics},
};
use crate::state::{
    ability::{DamageKind, DayNight, EffectValue, LibraryEnd, ObjectClause, TurnStep},
    card::{
        CardType, DamageRecipient, DamageSource, DamageTransform, EntryCopyScope, EntryScope,
        EntryUnless, GraveyardMover, PreventionCounterAmount, PreventionCounterRecipient,
        RedirectTarget, ReplacementZone, Skipped, SpellProfile, TokenReplacement,
    },
};
use crate::{
    agent::ability_description::{condition_text, counter_description, describe_value},
    cards::content_pack::default_content_pack,
    flow::{
        event::GameEvent,
        game::{Game, GameOutcome},
    },
    state::{
        card::{CardDefId, Keyword, PrintedCharacteristics, ReplacementEffect, StaticAbility},
        effect::{Affected, ContinuousEffect, Modification},
        game_object::{
            AbilitySource, AttachmentTarget, CardId, ObjectId, ObjectKind, PermanentId,
            PermanentLki, PlayerId, Target, Timestamp,
        },
        payment::How,
        permanent::{CounterKind, Counters, Permanent, SpellEntry},
        predicate::{CardPredicate, PredicateSource},
        zone::ZoneType,
    },
};

/// The CR has no token limit. Bound creation per controller before repeated
/// doublers can allocate exponentially many objects (docs/engine.md#token-creation-limit).
pub const TOKEN_CREATION_LIMIT: usize = 250;

/// The instruction that made a hand departure a discard, retained when its
/// destination changes. A resolving cost is caused by the resolving ability.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) enum DiscardCause {
    Effect {
        controller: PlayerId,
        #[serde(serialize_with = "crate::state::game_object::exact")]
        source: Option<ObjectId>,
    },
    Cost(PlayerId),
    Cleanup,
}

impl DiscardCause {
    pub(crate) fn cause_and_player(self) -> (EventCause, Option<PlayerId>) {
        match self {
            Self::Effect { controller, .. } => (EventCause::Effect, Some(controller)),
            Self::Cost(player) => (EventCause::Cost, Some(player)),
            Self::Cleanup => (EventCause::TurnAction, None),
        }
    }

    pub(crate) fn effect(frame: &super::decision::Frame) -> Self {
        Self::Effect {
            controller: frame.env.resolving_controller,
            source: frame.source_ref(),
        }
    }
}

/// Where a rebound spell's move stands (CR 702.88a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) enum Rebound {
    /// Cast from its owner's hand, resolving: its own replacement exiles it.
    Resolving,
    /// Exiled by that replacement: its owner's next upkeep trigger casts it.
    Exiled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) enum MadnessMove {
    Exile,
    Fallback,
}

/// How a card enters its new zone.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub(crate) struct ZoneEntry {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chosen: Option<Arc<crate::state::permanent::ValueChoice>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discard: Option<DiscardCause>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub madness: Option<MadnessMove>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cast_from: Option<ZoneType>,
    /// The resolving Adventure proposes a graveyard move. Only its own
    /// replacement transfers the right to cast to the exile successor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolving_adventure: Option<PlayerId>,
    /// The graveyard move that finishes a resolving instant or sorcery
    /// (CR 608.2n).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub resolved_spell: bool,
    /// The resolved spell is exiled with "return it to your hand at the
    /// beginning of the next end step" (CR 603.7a).
    /// The replacement's source, which owns that delayed trigger (CR 603.7e).
    #[serde(
        serialize_with = "crate::state::game_object::exact",
        skip_serializing_if = "Option::is_none"
    )]
    pub exile_return: Option<ObjectId>,
    /// The resolved spell becomes plotted as it is exiled (CR 702.170a).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub exile_plotted: bool,
    /// Rebound (CR 702.88a) progress of the spell's own move.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rebound: Option<Rebound>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adventure_player: Option<PlayerId>,
    #[serde(
        rename = "cast_adventure",
        skip_serializing_if = "SpellProfile::is_front"
    )]
    pub profile: SpellProfile,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub prepared: bool,
    /// CR 702.167a: the exiled permanent is a craft material its controller
    /// pays as they activate Craft ("exiled while you're activating a craft
    /// ability").
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub craft_material: bool,
    /// Shuffle the owner's library after the batch, revealing this card first
    /// when requested. A replaced mill can shuffle without a zone change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shuffle_library: Option<bool>,
    /// An exact library position survives a simultaneous shuffle (CR 701.24g).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_end: Option<LibraryEnd>,
    /// Battlefield: enters tapped.
    pub tapped: bool,
    /// Battlefield: continuous effects already applying as it enters
    /// (CR 611.2e). Boxed so ordinary moves stay small and allocate nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_modifications: Option<Arc<EntryModifications>>,
    /// Battlefield: enters attacking this defender (CR 508.4).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attack_target: Option<super::combat::AttackTarget>,
    /// Battlefield: a replacement has it enter attacking; its controller still
    /// chooses the defender (CR 508.4, 614.1c).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub enters_attacking: bool,
    /// Battlefield: enters blocking this exact attacker (CR 400.7, 509.3d).
    #[serde(
        serialize_with = "crate::state::game_object::exact",
        skip_serializing_if = "Option::is_none"
    )]
    pub blocked_attacker: Option<ObjectId>,
    /// Battlefield or exile: enters with these counters ("exile it with a
    /// stash counter on it").
    pub counters: Counters,
    /// A resolving permanent spell supplies its choices and payment. The
    /// stack and suspended frame already serialize these, except the entry's
    /// historical X projection.
    #[serde(rename = "x", serialize_with = "entry_x")]
    pub spell: Option<Arc<SpellEntry>>,
    /// Battlefield: enters under this player's control; `None` is its owner.
    /// A resolving permanent spell enters under its controller (CR 110.2).
    pub controller: Option<PlayerId>,
    /// Exile: enters face down (foretell, CR 702.143a), so the move is
    /// secret from everyone but its owner (CR 406.3).
    pub face_down: bool,
    /// Battlefield: what the entering permanent shows.
    #[serde(flatten)]
    pub face: EntryFace,
    /// CR 614.1c, 614.12: this entry owns the prospective copy already on
    /// the row. It is an instruction for the new object, not old copy state
    /// carried across a zone change. The row already records its values.
    #[serde(skip)]
    pub entry_copy: bool,
    /// Battlefield: an Aura spell enters attached to this object (CR 303.4f),
    /// so triggers on its entry see it attached (CR 603.6a).
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::state::game_object::exact"
    )]
    pub attached_to: Option<crate::state::game_object::AttachmentTarget>,
    /// Battlefield: "attached to a creature you control" chosen as it enters
    /// (CR 303.4f, 301.5c), among the permanents this clause names.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attach_choice: Option<Arc<crate::state::ability::ObjectClause>>,
    /// How a card leaving a library relates to remembered library order.
    #[serde(flatten)]
    pub library_departure: LibraryDeparture,
}

/// Which remembered library positions a departure from a library consumes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LibraryDeparture {
    /// Unknown provenance: remembered order is forgotten.
    #[default]
    Unspecified,
    /// Sequential removal from the top prefix (draw, mill, top exile, top
    /// cast or play).
    Top,
    /// A private choice from a looked-at prefix (surveil, manifest dread,
    /// pile split, selected move, state edit).
    Inspected,
}

impl LibraryDeparture {
    /// The departure of the top card when `is_top`, else unspecified.
    pub(crate) fn top_if(is_top: bool) -> Self {
        if is_top {
            Self::Top
        } else {
            Self::Unspecified
        }
    }
}

/// Recorded bytes keep the historical optional boolean keys.
impl serde::Serialize for LibraryDeparture {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(serde::Serialize)]
        struct Keys {
            #[serde(skip_serializing_if = "std::ops::Not::not")]
            library_top_departure: bool,
            #[serde(skip_serializing_if = "std::ops::Not::not")]
            inspected_library_departure: bool,
        }
        Keys {
            library_top_departure: *self == Self::Top,
            inspected_library_departure: *self == Self::Inspected,
        }
        .serialize(serializer)
    }
}

impl ZoneEntry {
    /// An entry for a sequential departure from the top of a library.
    pub(crate) fn library_top() -> Self {
        Self {
            library_departure: LibraryDeparture::Top,
            ..Self::default()
        }
    }
}

/// Continuous effects already applying when an object enters (CR 611.2e),
/// resolved as the instruction moving it resolves. They become indefinite
/// records with the entrant's timestamp.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct EntryModifications {
    pub modifications: Vec<Modification>,
    pub source: Option<CardDefId>,
    pub controller: PlayerId,
    /// CR 614.12: counters that apply only if the permanent, as it would exist
    /// on the battlefield after copy effects and continuous effects, matches
    /// the predicate. Cold with the modifications so `ZoneEntry` stays small.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub conditional_counters: Vec<(CardPredicate, CounterKind, i32)>,
}

impl EntryModifications {
    /// Whether an entrant whose own types include Land (`printed_land`) is a
    /// land after these type-changing effects (CR 305.1, "a land enters").
    pub fn is_land(&self, printed_land: bool) -> bool {
        self.modifications
            .iter()
            .fold(printed_land, |land, modification| match modification {
                Modification::AddTypes(types) => land || types.contains(&CardType::Land),
                Modification::SetTypes { types, .. } => types.contains(&CardType::Land),
                _ => land,
            })
    }
}

/// What a card shows as it enters the battlefield. The forms exclude one
/// another: a manifest shows no face, and a meld result is the combined
/// card's single face.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum EntryFace {
    #[default]
    Front,
    /// A transforming double-faced card enters transformed (CR 712.11a).
    Transformed,
    /// A modal double-faced card played or cast as its back face enters
    /// with that face up (CR 712.9, 712.10). It never transforms.
    ModalBack,
    /// A face-down nameless 2/2 creature (CR 708.2a) that no manifest, cloak
    /// or disguise made: a resolving face-down morph spell (CR 702.37c) or an
    /// effect that puts a card onto the battlefield face down.
    FaceDown,
    /// A manifested card (CR 701.40a): a face-down 2/2 creature that turns up
    /// for its mana cost if it is a creature card (CR 701.40b).
    Manifested,
    /// A face-down 2/2 creature with ward {2}: a cloaked card (CR 701.58a) or a
    /// resolving face-down disguise spell (CR 702.168a).
    Cloaked,
    /// This card and `partner` enter melded as the `result` card
    /// (CR 701.42a, 713.6).
    Melded { partner: CardId, result: CardDefId },
}

impl EntryFace {
    /// Entering as a nameless face-down 2/2 (CR 708.2a).
    pub(crate) fn is_face_down(self) -> bool {
        matches!(self, Self::FaceDown | Self::Manifested | Self::Cloaked)
    }

    /// The face a permanent spell or land shows when it resolves or is played
    /// as `profile`. A back face is a modal card's back face, or the
    /// transformed face of a card cast with disturb (CR 702.146b, 712.10).
    pub(crate) fn played_as(
        profile: SpellProfile,
        card: &crate::state::game_object::Object,
    ) -> Self {
        match profile {
            SpellProfile::BackFace if card.retained_base().1.modal_back => Self::ModalBack,
            SpellProfile::BackFace => Self::Transformed,
            // CR 702.168a: a face-down disguise permanent has ward {2}.
            SpellProfile::FaceDown if card.retained_base().1.disguise().is_some() => Self::Cloaked,
            SpellProfile::FaceDown => Self::FaceDown,
            _ => Self::Front,
        }
    }
}

/// Recorded bytes keep the historical entry keys in their order: `manifested`
/// only when true, `transformed` always, `modal_back` only when true and
/// `meld` as a `[partner, result]` pair only when present.
impl serde::Serialize for EntryFace {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(serde::Serialize)]
        struct Keys {
            #[serde(skip_serializing_if = "std::ops::Not::not")]
            manifested: bool,
            transformed: bool,
            #[serde(skip_serializing_if = "std::ops::Not::not")]
            modal_back: bool,
            #[serde(skip_serializing_if = "Option::is_none")]
            meld: Option<(CardId, CardDefId)>,
            #[serde(skip_serializing_if = "std::ops::Not::not")]
            cloaked: bool,
        }
        Keys {
            manifested: self.is_face_down(),
            transformed: *self == EntryFace::Transformed,
            modal_back: *self == EntryFace::ModalBack,
            meld: match *self {
                EntryFace::Melded { partner, result } => Some((partner, result)),
                _ => None,
            },
            cloaked: *self == EntryFace::Cloaked,
        }
        .serialize(serializer)
    }
}

fn entry_x<S: serde::Serializer>(
    spell: &Option<Arc<SpellEntry>>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_u8(spell.as_ref().map_or(0, |entry| entry.x))
}

impl ZoneEntry {
    fn replacement_frame(&self, controller: PlayerId, source: ObjectId) -> Frame {
        Frame::from_env(
            FrameEnv {
                source_identity: Some(AbilitySource::exact(source)),
                announced_costs: self
                    .spell
                    .as_ref()
                    .map(|spell| spell.announced_costs.clone())
                    .unwrap_or_default(),
                x: self.spell.as_ref().map_or(0, |spell| i32::from(spell.x)),
                spent: self
                    .spell
                    .as_ref()
                    .and_then(|spell| spell.payment.clone())
                    .unwrap_or_default(),
                ..FrameEnv::new(controller)
            },
            Vec::new(),
        )
    }

    pub(super) fn manifested(controller: PlayerId) -> Self {
        Self {
            face: EntryFace::Manifested,
            controller: Some(controller),
            ..Default::default()
        }
    }

    pub(super) fn cloaked(controller: PlayerId) -> Self {
        Self {
            face: EntryFace::Cloaked,
            ..Self::manifested(controller)
        }
    }

    /// The entering object shows no printing: a foretold exile or a
    /// face-down permanent (CR 406.3, 708.2).
    pub(crate) fn is_face_down(&self) -> bool {
        self.face_down || self.face.is_face_down() || self.profile == SpellProfile::FaceDown
    }

    /// Apply entry counters granted by the mana spent to cast this spell and
    /// any stack-bound entry counter grants.
    pub(crate) fn from_spell(
        controller: PlayerId,
        spell: SpellEntry,
        extra_entry_counters: Option<&Counters>,
    ) -> Self {
        let mut counters = Counters::default();
        if let Some(receipt) = &spell.payment {
            counters.change(
                CounterKind::PlusOnePlusOne,
                i32::from(receipt.entry_counters()),
            );
        }
        if let Some(extra) = extra_entry_counters {
            for (kind, count) in extra.iter() {
                counters.change(kind, count);
            }
        }
        Self {
            controller: Some(controller),
            spell: Some(Arc::new(spell)),
            counters,
            ..Self::default()
        }
    }

    /// The terms `zone` takes: battlefield terms only for the battlefield;
    /// face down and counters for exile.
    pub(crate) fn for_zone(&self, zone: ZoneType) -> Self {
        let mut entry = match zone {
            ZoneType::Battlefield => Self {
                face_down: false,
                ..self.clone()
            },
            ZoneType::Stack => Self {
                profile: self.profile,
                ..Default::default()
            },
            ZoneType::Graveyard => Self {
                resolving_adventure: self.resolving_adventure,
                resolved_spell: self.resolved_spell,
                rebound: self.rebound,
                ..Default::default()
            },
            ZoneType::Exile => Self {
                adventure_player: self.adventure_player,
                rebound: self.rebound,
                exile_return: self.exile_return,
                exile_plotted: self.exile_plotted,
                craft_material: self.craft_material,
                face_down: self.face_down,
                counters: self.counters.clone(),
                ..Self::default()
            },
            _ => Self::default(),
        };
        entry.shuffle_library = self.shuffle_library;
        if zone == ZoneType::Library {
            entry.library_end = self.library_end;
        }
        entry.discard = self.discard;
        entry.madness = self.madness;
        entry.library_departure = self.library_departure;
        entry
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) enum ProposedDamageTarget {
    Player(PlayerId),
    Object(#[serde(serialize_with = "crate::state::game_object::exact")] ObjectId),
}

/// Initial cause is retained even after a replacement makes the placement an
/// effect for CR 614.16. Payment/turn completion still belongs to its caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) enum EventCause {
    Effect,
    Cost,
    TurnAction,
    /// A state-based action, which is not an effect (CR 704.1).
    StateBasedAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct CounterProvenance {
    pub cause: EventCause,
    pub replaced: bool,
    /// A resolving training ability puts these counters on its source
    /// (CR 702.149c): committing one makes that creature train.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub training: bool,
}

impl CounterProvenance {
    pub(crate) const fn new(cause: EventCause) -> Self {
        Self {
            cause,
            replaced: false,
            training: false,
        }
    }

    fn is_effect(self) -> bool {
        self.cause == EventCause::Effect || self.replaced
    }
}

/// Copiable values are captured before a creation can suspend. No physical
/// token or identity exists until creation replacements have finished.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) enum TokenSource {
    /// The token definition with this `token.*` key, with the base power and
    /// toughness a creating effect defines in place of the definition's.
    Registered {
        key: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        base_pt: Option<(i32, i32)>,
    },
    Copy {
        #[serde(flatten)]
        values: crate::state::game_object::CopiableValues,
        exceptions: Vec<crate::state::effect::CopyException>,
    },
}

impl TokenSource {
    fn matches(&self, predicate: &CardPredicate, source: Option<PredicateSource<'_>>) -> bool {
        let pack = default_content_pack();
        match self {
            Self::Registered { key, .. } => pack
                .token_id(key)
                .and_then(|id| pack.definition(id))
                .is_some_and(|row| {
                    predicate.matches_printed_spell(
                        None,
                        &row.printed,
                        ObjectKind::Token,
                        source.as_ref(),
                        0,
                        &[],
                    )
                }),
            Self::Copy { values, exceptions } => {
                let mut face = std::borrow::Cow::Borrowed(&*values.definition.printed);
                for exception in exceptions {
                    exception.apply(face.to_mut());
                }
                predicate.matches_printed_spell(
                    None,
                    &face,
                    ObjectKind::Token,
                    source.as_ref(),
                    0,
                    &[],
                )
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LifeChangeCause {
    Effect,
    Lifelink(ObjectId),
    Damage,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProposedEvent {
    Damage {
        source: Option<ObjectId>,
        target: ProposedDamageTarget,
        amount: i32,
        combat: bool,
        // CR 615.12: this event still undergoes non-prevention replacements.
        cant_be_prevented: bool,
    },
    LifeChange {
        cause: LifeChangeCause,
        player: PlayerId,
        delta: i32,
    },
    PlayerCounterChange {
        player: PlayerId,
        kind: CounterKind,
        delta: i32,
        /// Who put the counters; a positive change announces
        /// `PlayerCountersPut` for them (CR 122.6).
        by: Option<PlayerId>,
    },
    Destroy {
        target: ObjectId,
        cause: EventCause,
        /// CR 701.19c: regeneration shields don't apply to it.
        cant_regenerate: bool,
    },
    Sacrifice {
        target: ObjectId,
    },
    CreateTokens {
        definition: Box<TokenSource>,
        controller: PlayerId,
        count: i32,
        /// Further tokens added to this creation by replacements (CR 614.1a,
        /// "plus a Frog"); they share its entry terms and batch. Boxed and
        /// absent until a replacement adds one, so every proposal stays small.
        added: Option<Box<Vec<(TokenSource, i32)>>>,
        entry: ZoneEntry,
    },
    CounterChange {
        provenance: CounterProvenance,
        target: ObjectId,
        kind: CounterKind,
        delta: i32,
        by: Option<PlayerId>,
    },
    ZoneMove {
        object_id: ObjectId,
        from: Option<ZoneType>,
        to: ZoneType,
        entry: ZoneEntry,
    },
    /// One card drawn (CR 121.2): drawing several cards is that many events.
    /// `draw_step` marks the active player's turn-based draw (CR 504.1).
    Draw {
        player: PlayerId,
        draw_step: bool,
    },
    /// A creature connives (CR 701.50a), proposed so a "would connive"
    /// replacement can apply (CR 614.1a). It changes nothing itself: its
    /// binding runs the draw, discard and counter when nothing replaced it.
    /// `controller` is the creature's controller, or its last known one.
    Connive {
        count: i32,
        conniver: ObjectId,
        controller: PlayerId,
    },
    /// A creature explores (CR 701.44a), proposed so a "would explore"
    /// replacement can apply (CR 614.1a). Its binding runs the reveal and its
    /// consequences when nothing replaced it. `controller` is the creature's
    /// controller, or its last known one.
    Explore {
        explorer: ObjectId,
        controller: PlayerId,
    },
    /// `player` mills `count` cards (CR 701.17a), proposed so a "would mill"
    /// replacement can apply (CR 614.1a). It never commits: once every mill
    /// in the batch has finished its replacements it expands into
    /// library-to-graveyard moves (CR 616.1g), so no library card is
    /// identified while a mill replacement choice is pending.
    Mill {
        player: PlayerId,
        count: i32,
    },
    /// A turn still on the schedule, before its clock advances.
    BeginTurn(NextTurn),
}

impl ProposedEvent {
    pub(crate) fn life_change(player: PlayerId, delta: i32) -> Self {
        Self::LifeChange {
            player,
            delta,
            cause: LifeChangeCause::Effect,
        }
    }

    /// Redirect the whole hit in place, or return the portion that splits off.
    fn redirect_damage(&mut self, moved: u32, destination: ProposedDamageTarget) -> Option<Self> {
        let Self::Damage {
            source,
            amount,
            target,
            combat,
            cant_be_prevented,
        } = self
        else {
            return None;
        };
        if moved == 0 {
            return None;
        }
        if moved as i32 == *amount {
            *target = destination;
            return None;
        }
        *amount -= moved as i32;
        Some(Self::Damage {
            source: *source,
            amount: moved as i32,
            target: destination,
            combat: *combat,
            cant_be_prevented: *cant_be_prevented,
        })
    }

    /// An effect's instruction to destroy `target` (CR 701.8b).
    pub(crate) fn destroy(target: ObjectId) -> Self {
        Self::Destroy {
            target,
            cause: EventCause::Effect,
            cant_regenerate: false,
        }
    }

    pub(super) fn damage_counters(
        target: ProposedDamageTarget,
        kind: CounterKind,
        amount: i32,
        by: PlayerId,
        combat: bool,
    ) -> Option<Self> {
        let recipient = match target {
            ProposedDamageTarget::Object(object) => Affected::Object(object),
            ProposedDamageTarget::Player(player) => Affected::Player(player),
        };
        let mut placement = Self::put_counters(recipient, kind, amount, by)?;
        if let (true, Self::CounterChange { provenance, .. }) = (combat, &mut placement) {
            provenance.cause = EventCause::TurnAction;
        }
        Some(placement)
    }

    pub(super) fn put_counters(
        recipient: Affected,
        kind: CounterKind,
        count: i32,
        by: PlayerId,
    ) -> Option<Self> {
        // CR 107.1b: a negative placement cannot become a removal.
        if count <= 0 {
            return None;
        }
        Self::counter_change(recipient, kind, count, Some(by))
    }

    fn counter_change(
        recipient: Affected,
        kind: CounterKind,
        delta: i32,
        by: Option<PlayerId>,
    ) -> Option<Self> {
        match recipient {
            Affected::Player(player) => Some(Self::PlayerCounterChange {
                player,
                kind,
                delta,
                by,
            }),
            Affected::Object(target) => Some(Self::CounterChange {
                target,
                provenance: CounterProvenance::new(EventCause::Effect),
                kind,
                delta,
                by,
            }),
            Affected::NextSpell(_) | Affected::NextSpellOfType(_, _) => None,
        }
    }
}

// V16 records the former bare row and optional exact identity. Project both
// from the proposal's one identity and source zone; they cannot disagree.
impl serde::Serialize for ProposedEvent {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStructVariant;
        match self {
            Self::Damage {
                source,
                target,
                amount,
                combat,
                cant_be_prevented,
            } => {
                let mut variant = serializer.serialize_struct_variant(
                    "ProposedEvent",
                    0,
                    "Damage",
                    4 + usize::from(*cant_be_prevented),
                )?;
                variant.serialize_field("source", &RecordedExact(source))?;
                variant.serialize_field("target", target)?;
                variant.serialize_field("amount", amount)?;
                variant.serialize_field("combat", combat)?;
                if *cant_be_prevented {
                    variant.serialize_field("cant_be_prevented", cant_be_prevented)?;
                }
                variant.end()
            }
            Self::PlayerCounterChange {
                player,
                kind,
                delta,
                ..
            } => {
                let mut variant = serializer.serialize_struct_variant(
                    "ProposedEvent",
                    7,
                    "PlayerCounterChange",
                    3,
                )?;
                variant.serialize_field("player", player)?;
                variant.serialize_field("kind", kind)?;
                variant.serialize_field("delta", delta)?;
                variant.end()
            }
            Self::LifeChange {
                player,
                delta,
                cause,
            } => {
                let damage = *cause == LifeChangeCause::Damage;
                let mut variant = serializer.serialize_struct_variant(
                    "ProposedEvent",
                    1,
                    "LifeChange",
                    2 + usize::from(damage),
                )?;
                variant.serialize_field("player", player)?;
                variant.serialize_field("delta", delta)?;
                if damage {
                    variant.serialize_field("from_damage", &true)?;
                }
                variant.end()
            }
            Self::Destroy {
                target,
                cause,
                cant_regenerate,
            } => {
                // Recorded effect destructions carry no cause.
                let caused = *cause != EventCause::Effect;
                let mut variant = serializer.serialize_struct_variant(
                    "ProposedEvent",
                    2,
                    "Destroy",
                    1 + usize::from(caused) + usize::from(*cant_regenerate),
                )?;
                variant.serialize_field("target", &RecordedExact(target))?;
                if caused {
                    variant.serialize_field("cause", cause)?;
                }
                if *cant_regenerate {
                    variant.serialize_field("cant_regenerate", cant_regenerate)?;
                }
                variant.end()
            }
            Self::Sacrifice { target } => {
                let mut variant =
                    serializer.serialize_struct_variant("ProposedEvent", 3, "Sacrifice", 1)?;
                variant.serialize_field("target", &RecordedExact(target))?;
                variant.end()
            }
            Self::CreateTokens {
                definition,
                controller,
                count,
                added,
                entry,
            } => {
                let mut variant = serializer.serialize_struct_variant(
                    "ProposedEvent",
                    4,
                    "CreateTokens",
                    4 + usize::from(added.is_some()),
                )?;
                variant.serialize_field("definition", definition)?;
                variant.serialize_field("controller", controller)?;
                variant.serialize_field("count", count)?;
                if let Some(added) = added {
                    variant.serialize_field("added", added)?;
                }
                variant.serialize_field("entry", entry)?;
                variant.end()
            }
            Self::CounterChange {
                provenance,
                target,
                kind,
                delta,
                by,
            } => {
                let mut variant =
                    serializer.serialize_struct_variant("ProposedEvent", 5, "CounterChange", 5)?;
                variant.serialize_field("provenance", provenance)?;
                variant.serialize_field("target", &RecordedExact(target))?;
                variant.serialize_field("kind", kind)?;
                variant.serialize_field("delta", delta)?;
                variant.serialize_field("by", by)?;
                variant.end()
            }
            Self::ZoneMove {
                object_id,
                from,
                to,
                entry,
            } => {
                let mut variant =
                    serializer.serialize_struct_variant("ProposedEvent", 6, "ZoneMove", 5)?;
                variant.serialize_field("card", object_id)?;
                variant.serialize_field("object", &RecordedExact(&from.map(|_| *object_id)))?;
                variant.serialize_field("from", from)?;
                variant.serialize_field("to", to)?;
                variant.serialize_field("entry", entry)?;
                variant.end()
            }
            Self::Draw { player, draw_step } => {
                let mut variant =
                    serializer.serialize_struct_variant("ProposedEvent", 8, "Draw", 2)?;
                variant.serialize_field("player", player)?;
                variant.serialize_field("draw_step", draw_step)?;
                variant.end()
            }
            Self::Connive {
                count,
                conniver,
                controller,
            } => {
                let mut variant = serializer.serialize_struct_variant(
                    "ProposedEvent",
                    9,
                    "Connive",
                    if *count == 1 { 2 } else { 3 },
                )?;
                if *count != 1 {
                    variant.serialize_field("count", count)?;
                }
                variant.serialize_field("conniver", &RecordedExact(&Some(*conniver)))?;
                variant.serialize_field("controller", controller)?;
                variant.end()
            }
            Self::Explore {
                explorer,
                controller,
            } => {
                let mut variant =
                    serializer.serialize_struct_variant("ProposedEvent", 13, "Explore", 2)?;
                variant.serialize_field("explorer", &RecordedExact(&Some(*explorer)))?;
                variant.serialize_field("controller", controller)?;
                variant.end()
            }
            Self::BeginTurn(next) => {
                let (index, name) = if next.extra {
                    (11, "BeginExtraTurn")
                } else {
                    (12, "BeginTurn")
                };
                let mut variant =
                    serializer.serialize_struct_variant("ProposedEvent", index, name, 1)?;
                variant.serialize_field("player", &next.player)?;
                variant.end()
            }
            Self::Mill { player, count } => {
                let mut variant =
                    serializer.serialize_struct_variant("ProposedEvent", 10, "Mill", 2)?;
                variant.serialize_field("player", player)?;
                variant.serialize_field("count", count)?;
                variant.end()
            }
        }
    }
}

struct RecordedExact<'a, T>(&'a T);
impl<T: crate::state::game_object::ExactIds> serde::Serialize for RecordedExact<'_, T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        crate::state::game_object::exact(self.0, serializer)
    }
}

/// The definition namespace is part of identity: a static and a replacement
/// at index zero on the same object are different effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct ReplacementId {
    #[serde(serialize_with = "crate::state::game_object::exact")]
    pub(crate) source: ObjectId,
    pub(crate) definition_index: usize,
    pub(crate) static_ability: bool,
    /// The timestamp of the resolved continuous effect that offers it
    /// (`Fleeting Flight`'s shield); absent for a printed replacement.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) effect: Option<Timestamp>,
    /// An entrant can acquire a different own copy replacement at the same
    /// index (CR 616.1f). Other sources keep their battlefield identity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) copy_definition: Option<CardDefId>,
}

impl ReplacementId {
    fn continuous(source: ObjectId, record: &ContinuousEffect) -> Self {
        Self {
            source,
            definition_index: 0,
            static_ability: false,
            effect: Some(record.timestamp),
            copy_definition: None,
        }
    }
}

/// What a [`ReplacementCandidate`] does when applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CandidateEffect {
    /// A replacement declared in rules data (printed, granted or a stack-departure term).
    Declared(ReplacementEffect),
    /// CR 716.3d: the resolving Adventure is exiled and its controller may cast the permanent.
    AdventureExile,
    /// CR 702.88a: the resolving rebound spell is exiled, then recast at its owner's next upkeep.
    ReboundExile,
    MadnessExile,
    BuybackHand,
    /// CR 702.52a: mill this many cards and return the dredge card instead of drawing.
    Dredge(u8),
    DamageLifeFloor,
}

impl From<ReplacementEffect> for CandidateEffect {
    fn from(effect: ReplacementEffect) -> Self {
        Self::Declared(effect)
    }
}

impl CandidateEffect {
    pub(crate) fn declared(&self) -> Option<&ReplacementEffect> {
        match self {
            Self::Declared(effect) => Some(effect),
            Self::AdventureExile
            | Self::ReboundExile
            | Self::MadnessExile
            | Self::BuybackHand
            | Self::DamageLifeFloor
            | Self::Dredge(_) => None,
        }
    }
}

impl serde::Serialize for CandidateEffect {
    /// Policy input tokens name the Adventure exile `ReplacementEffect::AdventureExile`.
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Declared(effect) => effect.serialize(serializer),
            Self::AdventureExile => {
                serializer.serialize_unit_variant("ReplacementEffect", 0, "AdventureExile")
            }
            Self::MadnessExile => {
                serializer.serialize_unit_variant("ReplacementEffect", 0, "MadnessExile")
            }
            Self::BuybackHand => {
                serializer.serialize_unit_variant("ReplacementEffect", 0, "BuybackHand")
            }
            Self::ReboundExile => {
                serializer.serialize_unit_variant("ReplacementEffect", 0, "ReboundExile")
            }
            Self::DamageLifeFloor => {
                serializer.serialize_unit_variant("ReplacementEffect", 0, "DamageLifeFloor")
            }
            Self::Dredge(n) => {
                serializer.serialize_newtype_variant("ReplacementEffect", 0, "Dredge", n)
            }
        }
    }
}

/// One replacement the affected player may apply. A printed replacement's
/// identity is its source object and definition index; a resolved
/// continuous effect's (`Fleeting Flight`'s shield) is the object it
/// protects and the effect's timestamp, so two shields, or a shield and the
/// creature's own printed replacement, stay distinct.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ReplacementCandidate {
    pub(crate) identity: ReplacementId,
    pub(crate) effect: CandidateEffect,
    #[serde(skip)]
    printed: bool,
    /// The spell or ability that created a resolved effect, kept after it
    /// left (last-known information); absent for a printed replacement.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) source_definition: Option<CardDefId>,
    /// Rules controller for a continuous-effect replacement. A player record
    /// uses the affected seat, independent of who created it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) effect_controller: Option<PlayerId>,
}

fn token_name(key: &str) -> &str {
    let pack = default_content_pack();
    pack.token_id(key)
        .and_then(|id| pack.definition(id))
        .map_or(key, |row| row.registry_name())
}

impl ReplacementCandidate {
    fn matches_token(&self, game: &Game, token: &TokenSource, predicate: &CardPredicate) -> bool {
        predicate.is_default()
            || game.with_predicate_source(Asker::Source(self.source()), predicate, |source| {
                token.matches(predicate, source)
            })
    }

    fn controller(&self, game: &Game) -> Option<PlayerId> {
        self.effect_controller
            .or_else(|| game.source_controller(self.source()))
    }

    /// A replacement printed at `definition_index` of the source's
    /// `replacement_effects`.
    fn printed(source: ObjectId, definition_index: usize, effect: ReplacementEffect) -> Self {
        Self::declared(
            source,
            definition_index,
            CandidateEffect::Declared(effect),
            true,
        )
    }

    fn declared(
        source: ObjectId,
        definition_index: usize,
        effect: CandidateEffect,
        printed: bool,
    ) -> Self {
        Self {
            identity: ReplacementId {
                source,
                definition_index,
                static_ability: false,
                effect: None,
                copy_definition: None,
            },
            effect,
            printed,
            source_definition: None,
            effect_controller: None,
        }
    }

    /// CR 716.3d: exile the resolving Adventure, ordered with the other rule replacements.
    fn adventure_exile(source: ObjectId, text: &[ReplacementEffect]) -> Self {
        Self::declared(source, text.len(), CandidateEffect::AdventureExile, false)
    }

    /// CR 702.88a: exile the resolving rebound spell, ordered with the other rule replacements.
    fn rebound_exile(source: ObjectId, text: &[ReplacementEffect]) -> Self {
        Self::declared(source, text.len() + 2, CandidateEffect::ReboundExile, false)
    }

    /// Rule replacements share the source's identity space but come after its
    /// effective replacement text. The offset distinguishes rules that can coexist.
    fn rule(
        source: ObjectId,
        text: &[ReplacementEffect],
        offset: usize,
        effect: ReplacementEffect,
    ) -> Self {
        Self {
            printed: false,
            ..Self::printed(source, text.len() + offset, effect)
        }
    }

    fn from_static(source: ObjectId, slot: usize, effect: impl Into<CandidateEffect>) -> Self {
        let mut candidate = Self::declared(source, slot, effect.into(), true);
        candidate.identity.static_ability = true;
        candidate
    }

    /// A replacement placed on `object` by resolved continuous effect `record`,
    /// named for its source.
    fn effect_replacement(
        object: ObjectId,
        record: &ContinuousEffect,
        controller: PlayerId,
        effect: impl Into<CandidateEffect>,
    ) -> Self {
        Self {
            identity: ReplacementId::continuous(object, record),
            effect: effect.into(),
            printed: false,
            source_definition: record.source,
            effect_controller: Some(controller),
        }
    }

    pub(crate) fn source(&self) -> ObjectId {
        self.identity.source
    }

    /// CR 614.9: a resolved redirection shield is told apart by where it sends damage.
    pub(crate) fn redirect_destination(&self) -> Option<(RedirectTarget, u32)> {
        self.effect.declared()?.redirection()
    }

    /// What a player sees this offer as: the redirect destination, else the source.
    pub(crate) fn focus(&self) -> ReplacementFocus {
        if let (CandidateEffect::DamageLifeFloor, Some(player)) =
            (&self.effect, self.effect_controller)
        {
            return ReplacementFocus::Player(player);
        }
        match self.redirect_destination() {
            Some((RedirectTarget::ExactPlayer(player), _)) => ReplacementFocus::Player(player),
            Some((RedirectTarget::Exact(dest), _)) => ReplacementFocus::Object(dest),
            _ => ReplacementFocus::Object(self.source()),
        }
    }

    /// Whether the affected player may decline it.
    pub(crate) fn is_optional(&self) -> bool {
        matches!(self.effect, CandidateEffect::Dredge(_))
            || self
                .effect
                .declared()
                .is_some_and(ReplacementEffect::is_optional)
    }

    /// A mandatory skip consumes the entire turn. Other events can still
    /// be modified after the player declines their optional replacements.
    pub(crate) fn can_decline(candidates: &[Self]) -> bool {
        candidates.iter().any(Self::is_optional)
            && !candidates.iter().any(|candidate| {
                matches!(
                    candidate.effect.declared(),
                    Some(ReplacementEffect::Skip {
                        optional: false,
                        ..
                    })
                )
            })
    }

    fn damage_transform(&self) -> Option<&DamageTransform> {
        match self.effect.declared()? {
            ReplacementEffect::ModifyDamage { transform, .. } => Some(transform),
            _ => None,
        }
    }

    pub(crate) fn description(&self) -> String {
        let effect = match &self.effect {
            CandidateEffect::Declared(effect) => effect,
            CandidateEffect::AdventureExile => return "Exile on Adventure".into(),
            CandidateEffect::MadnessExile => return "Exile with madness".into(),
            CandidateEffect::BuybackHand => return "Return to hand with buyback".into(),
            CandidateEffect::ReboundExile => return "Exile with rebound".into(),
            CandidateEffect::DamageLifeFloor => return "Reduce life total to 1 instead".into(),
            CandidateEffect::Dredge(n) => return format!("Dredge {n}"),
        };
        match effect {
            ReplacementEffect::ExileOnResolve {
                counter: Some(counter),
                ..
            } => format!("Exile with a {} counter", counter_description(*counter)),
            ReplacementEffect::ExileOnResolve { plotted: true, .. } => {
                "Exile and plot instead".into()
            }
            ReplacementEffect::ExileOnResolve { returns: true, .. } => {
                "Exile, then return to hand at end step".into()
            }
            ReplacementEffect::ExileOnResolve { .. } => "Exile instead".into(),
            ReplacementEffect::ExileInstead
            | ReplacementEffect::GraveyardInstead {
                to: ReplacementZone::Exile,
                ..
            } => "Exile instead".into(),
            ReplacementEffect::GraveyardInstead {
                to: ReplacementZone::OwnerLibrary { end, reveal },
                ..
            } => {
                let action = match end {
                    Some(LibraryEnd::Top) => "Put on top of owner's library",
                    Some(LibraryEnd::Bottom) => "Put on bottom of owner's library",
                    Some(LibraryEnd::BottomRandom) => {
                        "Put on bottom of owner's library in a random order"
                    }
                    Some(LibraryEnd::FromTop(_)) => "Put into owner's library from the top",
                    None => "Shuffle into owner's library",
                };
                if *reveal && end.is_none() {
                    format!("Reveal and {}", action.to_lowercase())
                } else {
                    action.into()
                }
            }
            ReplacementEffect::ModifyLifeGain {
                multiplier,
                additional,
                ..
            } => match (*multiplier, *additional) {
                (1, additional) => format!("Gain {additional} additional life"),
                (multiplier, 0) => format!("Gain {multiplier} times as much life"),
                (multiplier, additional) => {
                    format!("Gain {multiplier} times as much life plus {additional}")
                }
            },
            ReplacementEffect::ModifyLifeLoss {
                multiplier,
                additional,
                ..
            } => match (*multiplier, *additional) {
                (1, additional) => format!("Lose {additional} additional life"),
                (multiplier, 0) => format!("Lose {multiplier} times as much life"),
                (multiplier, additional) => {
                    format!("Lose {multiplier} times as much life plus {additional}")
                }
            },
            ReplacementEffect::ModifyMill {
                multiplier,
                additional,
                ..
            } => match (*multiplier, *additional) {
                (1, 1) => "Mill 1 additional card".into(),
                (1, additional) => format!("Mill {additional} additional cards"),
                (multiplier, 0) => format!("Mill {multiplier} times as many cards"),
                (multiplier, additional) => {
                    format!("Mill {multiplier} times as many cards plus {additional}")
                }
            },
            ReplacementEffect::ModifyDraw { additional, .. } => {
                format!("Draw {additional} additional cards")
            }
            ReplacementEffect::Regenerate => "Regenerate".into(),
            ReplacementEffect::ShieldDestruction => "Remove a shield counter".into(),
            ReplacementEffect::DestroyInstead { remove, .. } => format!(
                "Remove all {} counters and heal it instead of destroying it",
                crate::agent::ability_description::counter_description(*remove)
            ),
            // `functioning_replacements` hands out the wrapped replacement.
            ReplacementEffect::ActiveIf { .. } => "Apply a conditional replacement".into(),
            ReplacementEffect::Skip { what, then, .. } if !then.is_empty() => {
                let turn = match what {
                    Skipped::ExtraTurn => "this extra turn",
                    _ => "this turn",
                };
                format!(
                    "Skip {turn}, then {}",
                    crate::agent::ability_description::effects_description(then)
                )
            }
            ReplacementEffect::Skip {
                what: Skipped::Turn,
                ..
            } => "Skip your next turn".into(),
            ReplacementEffect::Skip {
                what: Skipped::ExtraTurn,
                ..
            } => "Skip that extra turn".into(),
            ReplacementEffect::Skip { .. } => "Skip it".into(),
            ReplacementEffect::DiscardedInstead { to, .. } => {
                format!(
                    "Discard into {} instead",
                    crate::agent::ability_description::zone_word(*to)
                )
            }
            ReplacementEffect::DrawInstead { .. } => "Replace the draw".into(),
            ReplacementEffect::ConniveInstead { .. } => "Replace the connive".into(),
            ReplacementEffect::ExploreInstead { .. } => "Replace the explore".into(),
            ReplacementEffect::ExileIfWouldDie { .. } => "Exile instead of dying".into(),
            ReplacementEffect::EntersPrepared => "Enter prepared".into(),
            ReplacementEffect::EnterZoneInstead { to, .. } => format!(
                "Put into {} instead of entering",
                crate::agent::ability_description::zone_word(*to)
            ),
            ReplacementEffect::ModifyDamage {
                kind, transform, ..
            } => match transform {
                DamageTransform::PreventAll if *kind == DamageKind::Combat => {
                    "Prevent all combat damage".into()
                }
                DamageTransform::PreventAll => "Prevent all damage".into(),
                DamageTransform::PreventNext { .. } => "Prevent the next damage".into(),
                DamageTransform::PreventNextAmount(amount) => {
                    format!("Prevent the next {amount} damage")
                }
                DamageTransform::Prevent(amount) => format!("Prevent {amount} damage"),
                DamageTransform::Double => "Double the damage".into(),
                DamageTransform::Triple => "Triple the damage".into(),
                DamageTransform::AtLeast(_) => "Raise the damage to the minimum".into(),
                DamageTransform::RedirectToSource => "Redirect the damage to this".into(),
                DamageTransform::RedirectToAttached => {
                    "Redirect the damage to the enchanted creature".into()
                }
                DamageTransform::RedirectNext { .. } => {
                    "Redirect the next damage to the chosen target".into()
                }
                DamageTransform::ReplaceWithCounters(kind) => format!(
                    "Put that many {} counters on it instead", counter_description(*kind)
                ),
                DamageTransform::PreventAndAddCounters { kind, recipient, amount } => {
                    let quantity = match amount {
                        PreventionCounterAmount::Fixed(1) => "one".into(),
                        PreventionCounterAmount::Fixed(n) => n.to_string(),
                        PreventionCounterAmount::ThatMany => "that many".into(),
                    };
                    let noun = if matches!(amount, PreventionCounterAmount::Fixed(1)) {
                        "counter"
                    } else {
                        "counters"
                    };
                    let destination = match recipient {
                        PreventionCounterRecipient::DamagedPermanent => "the damaged permanent",
                        PreventionCounterRecipient::PreventionSource => "this permanent",
                    };
                    format!("Prevent the damage and put {quantity} {} {noun} on {destination}", counter_description(*kind))
                }
                DamageTransform::PreventAndMill { who } => {
                    let who = match who {
                        crate::state::ability::Actor::You => "you mill",
                        crate::state::ability::Actor::Opponent => "each opponent mills",
                        crate::state::ability::Actor::AnyPlayer => "each player mills",
                    };
                    format!("Prevent the damage and {who} that many cards")
                }
                DamageTransform::PreventAndRetaliate => {
                    "Prevent the damage and deal that much to the creature source, or to the source's controller if it isn't a creature".into()
                }
                DamageTransform::HealPriorDamage => "Heal the permanent first".into(),
                DamageTransform::Add(_) => "Increase the damage".into(),
                DamageTransform::PreventAndRemoveCounters { kind, .. } => {
                    format!(
                        "Prevent the damage and remove {} counters",
                        counter_description(*kind)
                    )
                }
            },
            ReplacementEffect::EntersTapped { .. } | ReplacementEffect::EntersTappedUnless(_) => {
                "Enter tapped".into()
            }
            ReplacementEffect::EntersAttacking { .. } => "Enter tapped and attacking".into(),
            ReplacementEffect::EntersUntapped { .. } => "Enter untapped".into(),
            ReplacementEffect::Riot { .. } => "Riot: a +1/+1 counter or haste".into(),
            ReplacementEffect::EntersWithCounters {
                kind,
                count,
                tapped_if,
                extra_counters,
                ..
            } => {
                let count = describe_value(count);
                let extra: String = extra_counters
                    .iter()
                    .map(|(kind, count)| {
                        format!(" and {} {} counters", describe_value(count), counter_description(*kind))
                    })
                    .collect();
                let tapped = tapped_if.as_deref().map_or_else(String::new, |condition| {
                    format!(" and enter tapped if {}", condition_text("it", condition))
                });
                let noun = if count == "1" { "counter" } else { "counters" };
                format!(
                    "Enter with {count} {} {noun}{extra}{tapped}",
                    counter_description(*kind)
                )
            }
            ReplacementEffect::UnspentManaBecomesRed => "Unspent mana becomes red".into(),
            ReplacementEffect::MultiplyTappedMana { multiplier, .. } => {
                format!("Mana from tapped permanents is multiplied by {multiplier}")
            }
            ReplacementEffect::ReplaceTokenCreation {
                with: TokenReplacement::Token(token),
                ..
            } => {
                let name = token_name(token);
                format!("Create {name} tokens instead")
            }
            ReplacementEffect::ReplaceTokenCreation {
                with: TokenReplacement::CopyOfAttached,
                ..
            } => "Create copies of the enchanted permanent instead".into(),
            ReplacementEffect::ReplaceTokenCreation {
                with: TokenReplacement::Each(tokens),
                ..
            } => {
                let names: Vec<_> = tokens.iter().map(|key| token_name(key)).collect();
                format!("Create one of each instead: {}", names.join(", "))
            }
            ReplacementEffect::MultiplyTokens { multiplier, .. } => {
                format!("Create {multiplier} times as many tokens")
            }
            ReplacementEffect::AddTokens {
                token,
                count,
                per_token,
                ..
            } => {
                let name = token_name(token);
                if *per_token {
                    format!("Create {count} additional {name} token for each token")
                } else {
                    format!("Create {count} additional {name} token")
                }
            }
            ReplacementEffect::ModifyCounters {
                multiplier: 1,
                additional: 0,
                divisor,
                ..
            } if *divisor > 1 => {
                format!("Place 1/{divisor} as many counters, rounded down")
            }
            ReplacementEffect::ModifyCounters {
                multiplier,
                additional,
                .. } => {
                if *multiplier == 1 && *additional < 0 {
                    format!("Place {} fewer counters", additional.unsigned_abs())
                } else {
                    format!("Place {multiplier} times the counters, plus {additional}")
                }
            }
            ReplacementEffect::AsEntersChoose { kind, .. } => {
                format!(
                    "{} as this enters",
                    crate::agent::ability_description::value_choice_description(kind)
                )
            }
            ReplacementEffect::AsTransforms(_) => "As this transforms".into(),
            ReplacementEffect::TurnedFaceUpWithCounters { .. } => {
                "Put counters as this is turned face up".into()
            }
            ReplacementEffect::AsEntersMove { how, .. } => match how {
                How::Sacrificed => "Sacrifice permanents as this enters".into(),
                _ => "Exile cards as this enters".into(),
            },
            ReplacementEffect::AsEntersPutCounter { .. } => "Put a counter as this enters".into(),
            ReplacementEffect::AsEntersCreateEmblem { .. } => "Get an emblem as this enters".into(),
            ReplacementEffect::EnterOrZone { .. } => "Pay or do not enter".into(),
            ReplacementEffect::EntersAsCopy { .. } => "Enter as a copy".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EventNode {
    pub event: ProposedEvent,
    /// Index of the original proposal; a creation's token entries keep its ordinal.
    pub(crate) ordinal: usize,
    pub(crate) sacrifice: Option<(ObjectId, PlayerId)>,
    pub(crate) applied: smallvec::SmallVec<[ReplacementId; 1]>,
    /// The event commits nothing: prevented (CR 615.1a), replaced with nothing
    /// or another action (CR 614.6, 122.1c), or impossible (CR 303.4g).
    pub(crate) suppressed: bool,
    pub(crate) extras: Option<Box<EventExtras>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct EventExtras {
    /// An optional copy replacement selected from a replacement order.
    pub(crate) selected_copy: Option<ReplacementId>,
    /// Only the last applied copy replacement supplies these counters.
    /// Merge them into the entry once all copy replacements are settled.
    pub(crate) copy_counters: Option<Box<[(CounterKind, i32)]>>,
    /// Riot instances applied to this entry whose controller has yet to
    /// choose a counter or haste (CR 702.136a-b).
    pub(crate) riot_owed: u8,
    pub(crate) second_card_first: Option<bool>,
    pub(crate) entry_payment: Option<Box<crate::state::ability::PaymentCost>>,
    /// The objects this entrant chose to exile or sacrifice in `BatchResources::taken`.
    pub(crate) entry_moved: Option<std::ops::Range<usize>>,
    /// The `AsEntersPutCounter` choice is made (or had no candidates).
    pub(crate) entry_counter_placed: bool,
    /// `EnterOrZone`: where the entry goes if its payment is declined.
    pub(crate) entry_otherwise: Option<ZoneType>,
    /// Damage and destruction replacements remove counters in replacement
    /// order when the batch commits (CR 615.12, 616.1).
    pub(crate) counter_removals: Vec<ReplacedCounterRemoval>,
    /// The regeneration shield spent on this destruction (CR 701.19a), by its
    /// record's timestamp; the permanent regenerates as the batch commits.
    pub(crate) regeneration: Option<Timestamp>,
    /// Events a damage prevention performs as part of applying (CR 615.5,
    /// 615.12): counter placements, retaliation damage, mills. Committed
    /// with the batch.
    pub(crate) followups: Vec<ProposedEvent>,
    /// The permanent healed by this replacement, even if a later replacement
    /// redirects the damage to a different recipient.
    pub(crate) heal_prior: Option<ObjectId>,
    /// The instructions a draw replacement runs in place of this draw
    /// (CR 614.1a), as the replacement's source controller. Draws among them
    /// carry this event's applied replacements (CR 614.5).
    pub(crate) instead: Option<Box<super::decision::Frame>>,
    /// "When you do": the reflexive trigger an applied replacement creates
    /// once this event commits as replaced (CR 603.12).
    pub(crate) reflexive: Option<Box<ReflexiveTrigger>>,
    /// Link the exiled card to the replacement's source and give its
    /// controller life as the move commits (`ExileIfWouldDie`).
    pub(crate) exile_link: Option<Box<ExileLinkGain>>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct ExileLinkGain {
    #[serde(serialize_with = "crate::state::game_object::exact")]
    pub source: ObjectId,
    pub controller: PlayerId,
    pub linked: bool,
    pub gain_life: i32,
}

/// A reflexive trigger of a replacement's `source`, controlled by the
/// player who controlled it as the replacement applied.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct ReflexiveTrigger {
    #[serde(serialize_with = "crate::state::game_object::exact")]
    pub source: ObjectId,
    pub controller: PlayerId,
    pub effects: Vec<crate::state::ability::Effect>,
    /// The trigger's context, such as the graveyard card a copy chose.
    pub context: Option<Target>,
    /// The trigger's player, such as a prevented source's controller.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<PlayerId>,
    /// The trigger's amount, such as the damage prevented.
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    pub amount: i32,
}

impl EventBatch {
    /// Simultaneous instructions combine their proposals before replacement.
    pub(super) fn merge_proposals(&mut self, other: Self) {
        if self.binding != other.binding {
            self.binding = EventBinding::None;
        }
        self.has_mill |= other.has_mill;
        let offset = self.events.nodes.last().map_or(0, |node| node.ordinal + 1);
        for mut node in other.events.nodes {
            node.ordinal += offset;
            self.events.push(node);
        }
    }

    pub(super) fn reordered(&self) -> &[ObjectId] {
        match &self.binding {
            EventBinding::Moved { reordered, .. } => reordered,
            _ => &[],
        }
    }

    /// An explicit library placement includes all arrivals. Otherwise only
    /// replaced discards are placed together on top.
    pub(super) fn library_placement(&self, results: &[EventResult]) -> (LibraryEnd, Vec<ObjectId>) {
        if let EventBinding::Moved {
            library_end: Some(end @ (LibraryEnd::Top | LibraryEnd::Bottom)),
            ..
        } = self.binding
        {
            // A single mover is already placed, including a melded pair
            // ordered before the move (CR 713.8).
            if results.len() <= 1 && self.reordered().is_empty() {
                return (end, Vec::new());
            }
            return (
                end,
                results.iter().flat_map(EventResult::arrivals).collect(),
            );
        }
        (LibraryEnd::Top, self.discards_into_library(results))
    }

    /// The cards a replaced discard left on top of a library.
    pub(super) fn discards_into_library(&self, results: &[EventResult]) -> Vec<ObjectId> {
        self.events
            .iter()
            .zip(results)
            .filter(|(pending, _)| {
                matches!(&pending.event, ProposedEvent::ZoneMove { to: ZoneType::Library, entry, .. }
                    if entry.discard.is_some())
            })
            .flat_map(|(_, result)| result.arrivals())
            .collect()
    }
}

/// `source` owns the replacement and its trigger. `amount` is the number
/// of counters to remove, capped by the counters available at commit.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct ReplacedCounterRemoval {
    #[serde(serialize_with = "crate::state::game_object::exact")]
    pub source: ObjectId,
    /// Bound before any later redirection. CanonicalEvent encodes the
    /// target when it isn't implicit in the v61 event and source.
    #[serde(skip)]
    pub target: ObjectId,
    pub kind: CounterKind,
    pub amount: i32,
    pub then: Vec<crate::state::ability::Effect>,
    /// `DestroyInstead` also heals the permanent's marked damage (CR 120.6).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub heal: bool,
}

impl EventNode {
    pub(crate) fn extras(&self) -> &EventExtras {
        static EMPTY: std::sync::LazyLock<EventExtras> =
            std::sync::LazyLock::new(EventExtras::default);
        self.extras.as_deref().unwrap_or_else(|| &EMPTY)
    }

    fn replace_with<Q>(
        &mut self,
        source: ObjectId,
        controller: PlayerId,
        effects: Vec<crate::state::ability::Effect>,
    ) -> Rewrite<Q> {
        let mut frame = Frame::new(controller, effects);
        frame.bind_source(Some(source), Some(source));
        if let ProposedEvent::Connive {
            conniver: object, ..
        }
        | ProposedEvent::Explore {
            explorer: object, ..
        } = self.event
        {
            frame.remember_exact(object);
        }
        frame.env_mut().applied_replacements = Some(self.applied.to_vec());
        self.extras.get_or_insert_default().instead = Some(Box::new(frame));
        Rewrite::Suppress
    }

    fn retains_choice_state(&self) -> bool {
        self.suppressed
            || !self.applied.is_empty()
            || self.extras.as_ref().is_some_and(|extra| {
                extra.selected_copy.is_some()
                    || extra.second_card_first.is_some()
                    || extra.entry_moved.is_some()
            })
            || matches!(&self.event, ProposedEvent::ZoneMove { entry, .. }
                if entry.chosen.is_some() || entry.attack_target.is_some() || entry.blocked_attacker.is_some() || entry.attached_to.is_some())
    }
}

/// A slot never changes for the life of the batch. The proposal ordinal
/// describes ancestry, and only the order determines when a slot is visited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct EventId(usize);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EventGraph {
    nodes: smallvec::SmallVec<[EventNode; 1]>,
    order: smallvec::SmallVec<[EventId; 1]>,
    resources: Option<Box<BatchResources>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct BatchResources {
    /// Each entrant owns a range of these reservations, including empty choices.
    taken: Vec<ObjectId>,
    /// A chosen shield can split a hit before the batch resumes. Keep its
    /// share out of further divisions until the original hit has run its round.
    redirected: smallvec::SmallVec<[(EventId, EventId); 1]>,
}

impl EventGraph {
    pub(crate) fn iter(
        &self,
    ) -> impl ExactSizeIterator<Item = &EventNode> + DoubleEndedIterator + '_ {
        self.order.iter().map(|id| self.by_id(*id))
    }

    pub(crate) fn by_id(&self, id: EventId) -> &EventNode {
        &self.nodes[id.0]
    }

    pub(crate) fn len(&self) -> usize {
        self.order.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    pub(crate) fn get(&self, position: usize) -> Option<&EventNode> {
        self.order.get(position).map(|id| self.by_id(*id))
    }

    pub(crate) fn first_mut(&mut self) -> Option<&mut EventNode> {
        let id = *self.order.first()?;
        Some(&mut self.nodes[id.0])
    }

    pub(crate) fn into_first(mut self) -> Option<EventNode> {
        let id = *self.order.first()?;
        Some(self.nodes.swap_remove(id.0))
    }

    pub(super) fn for_each_mut(&mut self, mut update: impl FnMut(&mut EventNode)) {
        for id in &self.order {
            update(&mut self.nodes[id.0]);
        }
    }

    pub(crate) fn taken(&self) -> &[ObjectId] {
        self.resources.as_ref().map_or(&[], |r| r.taken.as_slice())
    }

    pub(crate) fn redirected(&self, position: usize) -> impl Iterator<Item = &EventNode> {
        let parent = self.order[position];
        self.resources
            .iter()
            .flat_map(|r| &r.redirected)
            .filter(move |(id, _)| *id == parent)
            .map(|(_, child)| self.by_id(*child))
    }

    fn schedule_redirects(&mut self, position: usize) {
        let Some(resources) = &mut self.resources else {
            return;
        };
        let parent = self.order[position];
        let mut next = position + 1;
        resources.redirected.retain(|&mut (id, child)| {
            if id != parent {
                return true;
            }
            self.order.insert(next, child);
            next += 1;
            false
        });
    }

    fn append(&mut self, node: EventNode) -> EventId {
        let id = EventId(self.nodes.len());
        self.nodes.push(node);
        id
    }

    fn push(&mut self, node: EventNode) {
        let id = self.append(node);
        self.order.push(id);
    }

    /// A token creation retires when its entries take over.
    /// Empty expansions simply remove the parent from execution order.
    fn expand(&mut self, position: usize, children: impl Iterator<Item = EventNode>) {
        self.order.remove(position);
        let first = self.nodes.len();
        self.nodes.extend(children);
        self.order
            .insert_many(position, (first..self.nodes.len()).map(EventId));
    }
}

impl std::ops::Index<usize> for EventGraph {
    type Output = EventNode;

    fn index(&self, position: usize) -> &EventNode {
        self.by_id(self.order[position])
    }
}

impl std::ops::IndexMut<usize> for EventGraph {
    fn index_mut(&mut self, position: usize) -> &mut EventNode {
        &mut self.nodes[self.order[position].0]
    }
}

/// A logical simultaneous event: its current proposals in their original order,
/// the cursor of the proposal awaiting a choice, and how the owning
/// instruction consumes the committed results. No proposal is committed while
/// another member still needs a replacement choice. Nothing on the board
/// changes between proposal and commit, so pre-event trigger sources and last
/// known information are read as the batch commits rather than retained.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct EventBatch {
    #[serde(
        rename = "lifelink_proposed",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub damage_consequences_proposed: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_mill: bool,
    pub events: EventGraph,
    pub cursor: usize,
    pub binding: EventBinding,
}

/// One damaged recipient a redirection shield could take damage from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct RedirectionRecipient {
    #[serde(skip)]
    pub(crate) member: EventId,
    // compatibility: remove in 0.5.0 (v61 records positions at offer time)
    #[serde(rename = "member")]
    position: usize,
    pub(crate) target: ProposedDamageTarget,
    pub(crate) amount: u32,
}

/// CR 614.9, 616.1: a depleting redirection shield meets damage dealt to
/// several recipients at once, more than it can move. Its controller divides
/// the shield among them, one recipient at a time.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct RedirectionAllocation {
    pub(crate) player: PlayerId,
    /// The permanent the shield belongs to.
    #[serde(serialize_with = "crate::state::game_object::exact")]
    pub(crate) source: ObjectId,
    pub(crate) identity: ReplacementId,
    pub(crate) shield: Timestamp,
    pub(crate) destination: ProposedDamageTarget,
    /// Shield left to place on the recipients not yet allocated.
    pub(crate) remaining: u32,
    pub(crate) recipients: Vec<RedirectionRecipient>,
    /// Amounts redirected from the recipients already allocated, in order.
    pub(crate) allocated: Vec<u32>,
}

impl RedirectionAllocation {
    /// The amounts the next recipient may give up: the shield must still
    /// fit on the recipients after it.
    pub(crate) fn range(&self) -> std::ops::RangeInclusive<u32> {
        let index = self.allocated.len();
        let rest: u32 = self.recipients[index + 1..].iter().map(|r| r.amount).sum();
        self.remaining.saturating_sub(rest)..=self.remaining.min(self.recipients[index].amount)
    }

    pub(crate) fn current(&self) -> Option<&RedirectionRecipient> {
        self.recipients.get(self.allocated.len())
    }

    pub(crate) fn is_complete(&self) -> bool {
        self.allocated.len() == self.recipients.len()
    }

    /// Record the next recipient's amount, then fill in every recipient
    /// whose amount is forced.
    pub(crate) fn assign(&mut self, amount: u32) -> bool {
        if self.is_complete() || !self.range().contains(&amount) {
            return false;
        }
        let mut next = amount;
        loop {
            self.allocated.push(next);
            self.remaining -= next;
            if self.is_complete() {
                return true;
            }
            let range = self.range();
            if range.start() != range.end() {
                return true;
            }
            next = *range.start();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct EntryQuestion {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<ObjectId>,
    pub kind: crate::state::card::ValueChoiceKind,
}

impl EntryQuestion {
    pub(super) fn decision(self, game: &Game, player: PlayerId) -> Decision {
        use crate::{
            cards::{content_pack::default_content_pack, names::NameScope},
            state::card::ValueChoiceKind,
        };

        let end = match &self.kind {
            &ValueChoiceKind::CardName { filter } => {
                let names = default_content_pack().name_candidates();
                return Decision::NameCard {
                    player,
                    scope: names.scope(filter),
                    names,
                    after: super::decision::AfterNaming::Entry { question: self },
                };
            }
            ValueChoiceKind::Color => crate::state::mana::Color::COLORS.len(),
            ValueChoiceKind::ColorOrColorless => {
                crate::state::mana::Color::COLORS_OR_COLORLESS.len()
            }
            &ValueChoiceKind::PlayerCountersToPay(kind) => {
                game.state.players[player.0].counters.get(kind).max(0) as usize + 1
            }
            ValueChoiceKind::Opponent => 1,
            ValueChoiceKind::Player => 2,
            ValueChoiceKind::NoncreatureCardType | ValueChoiceKind::CardType => {
                self.kind.card_types().len()
            }
            ValueChoiceKind::BasicLandType => crate::state::subtype::BASIC_LAND_TYPES.len(),
            ValueChoiceKind::CreatureType
            | ValueChoiceKind::LorwynCreatureType
            | ValueChoiceKind::CreatureTypes(_) => self.kind.creature_types().len(),
            &ValueChoiceKind::Number { min, max } => usize::from(max.saturating_sub(min)) + 1,
            ValueChoiceKind::LifeToPay => game.life_budget(player).most_payable() as usize + 1,
            ValueChoiceKind::Parity => crate::state::permanent::Parity::ALL.len(),
            ValueChoiceKind::Riot => 2,
            ValueChoiceKind::AnchorWord(words) => words.len(),
        };
        Decision::ChooseEntryValue {
            player,
            question: self,
            scope: NameScope {
                start: 0,
                end,
                filter: crate::state::card::NameFilter::Any,
            },
            bid: None,
        }
    }
}

/// One round of CR 616.1. Replacing edits the current node in place.
/// Splitting also gives the redirected portion its own replacement history.
enum Rewrite<Q = MemberQuestion> {
    Keep,
    Replace,
    Split {
        moved: u32,
        destination: ProposedDamageTarget,
    },
    Suppress,
    Ask(Q),
}

/// A question on one member of a simultaneous event.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct MemberQuestion {
    #[serde(rename = "member")]
    position: usize,
    /// Entrants can be offered in OrderEntryChoices.
    object: Option<ObjectId>,
    pub(crate) decision: Decision,
    look_at_opponent_hand: bool,
}

impl MemberQuestion {
    pub(crate) fn entrant(&self) -> ObjectId {
        self.object
            .expect("OrderEntryChoices contains only entrants")
    }

    #[cfg(any(feature = "python", test))]
    pub(crate) fn event<'a>(&self, batch: &'a EventBatch) -> &'a ProposedEvent {
        &batch.events[self.position].event
    }
}

impl EventBatch {
    /// One riot instance answered (CR 702.136a): a +1/+1 counter, which the
    /// counter-placement replacements then see (CR 122.6), or indefinite haste.
    pub(crate) fn answer_riot(&mut self, counter: bool, controller: PlayerId) {
        self.events[self.cursor]
            .extras
            .get_or_insert_default()
            .riot_owed -= 1;
        let entry = self.cursor_entry_mut();
        if counter {
            entry.counters.change(CounterKind::PlusOnePlusOne, 1);
            return;
        }
        let modifications = entry.entry_modifications.get_or_insert_with(|| {
            Arc::new(EntryModifications {
                modifications: Vec::new(),
                source: None,
                controller,
                conditional_counters: Vec::new(),
            })
        });
        Arc::make_mut(modifications)
            .modifications
            .push(Modification::AddKeywords(crate::state::card::Keywords::of(
                &[Keyword::Haste],
            )));
    }

    /// The entry of the zone move at the cursor, which an entry payment,
    /// attachment or entry choice answers.
    /// The entry's payment was declined: it enters tapped (CR 614.1c), or
    /// goes to its `EnterOrZone` zone instead (CR 614.6).
    pub(crate) fn decline_entry_payment(&mut self) {
        let pending = &mut self.events[self.cursor];
        let otherwise = pending.extras().entry_otherwise;
        let ProposedEvent::ZoneMove { to, entry, .. } = &mut pending.event else {
            unreachable!("entry answers belong to a zone move")
        };
        match otherwise {
            Some(zone) => {
                *to = zone;
                *entry = entry.for_zone(zone);
            }
            None => entry.tapped = true,
        }
    }

    pub(crate) fn cursor_entry_mut(&mut self) -> &mut ZoneEntry {
        let ProposedEvent::ZoneMove { entry, .. } = &mut self.events[self.cursor].event else {
            unreachable!("entry answers belong to a zone move")
        };
        entry
    }

    /// Every object a pending move takes out of a zone, with its source,
    /// destination and entry. Its zone membership stays fixed until commit.
    pub(crate) fn pending_movers(
        &self,
    ) -> impl Iterator<Item = (ObjectId, ZoneType, ZoneType, &ZoneEntry)> {
        Self::zone_movers(self.events.iter())
    }

    /// Moves paused on a choice or retaining state from replacement evaluation.
    pub(crate) fn evaluated_movers(
        &self,
    ) -> impl Iterator<Item = (ObjectId, ZoneType, ZoneType, &ZoneEntry)> {
        Self::zone_movers(
            self.events
                .iter()
                .enumerate()
                .filter(|(index, pending)| *index == self.cursor || pending.retains_choice_state())
                .map(|(_, pending)| pending),
        )
    }

    fn zone_movers<'a>(
        events: impl Iterator<Item = &'a EventNode>,
    ) -> impl Iterator<Item = (ObjectId, ZoneType, ZoneType, &'a ZoneEntry)> {
        events
            .filter(|pending| !pending.suppressed)
            .filter_map(|pending| match &pending.event {
                ProposedEvent::ZoneMove {
                    object_id,
                    from: Some(from),
                    to,
                    entry,
                } => Some((*object_id, *from, *to, entry)),
                _ => None,
            })
    }

    /// Choosing replacements for a face-up battlefield entry exposes the
    /// entering object; a face-down entry stays hidden (CR 708.2).
    pub(crate) fn public_entries(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.pending_movers()
            .filter(|(_, _, to, entry)| *to == ZoneType::Battlefield && !entry.is_face_down())
            .map(|(object, ..)| object)
    }
}

/// Whom a battlefield arrival enters attacking (CR 508.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) enum AttackingDestination {
    /// Any defender the controller could attack.
    AnyDefender,
    /// Only this player: no planeswalker or battle of theirs is offered.
    Player(PlayerId),
}

/// Which result of the interrupted instruction its frame consumes. Consequent
/// child batches never replace these results with their own moves.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) enum EventBinding {
    None,
    /// A `PutCounters` instruction: `Condition::CountersPut` reads whether any
    /// counter was placed.
    CountersPut,
    /// A Monstrosity instruction (CR 701.37a): once the counters are put (or
    /// prevented or replaced), each of these still-live permanents becomes
    /// monstrous with `amount`.
    Monstrosity {
        #[serde(serialize_with = "crate::state::game_object::exact")]
        permanents: Vec<ObjectId>,
        amount: i32,
    },
    /// A `MoveCounters` instruction (CR 122.5): `EffectValue::CountersMovedThisWay`
    /// reads the counters actually removed from the source.
    CountersMoved,
    Moved {
        #[serde(skip_serializing_if = "Option::is_none")]
        holder: Option<PlayerId>,
        /// Library cards waiting to be ordered with arrivals from other zones (CR 401.4).
        #[serde(
            skip_serializing_if = "Vec::is_empty",
            serialize_with = "crate::state::game_object::exact"
        )]
        reordered: Vec<ObjectId>,
        linked: Option<(
            crate::state::ability::LinkedAbilitySource,
            crate::state::ability::LinkedExile,
        )>,
        shuffle: bool,
        library_end: Option<crate::state::ability::LibraryEnd>,
        reveal: bool,
        /// Battlefield arrivals enter attacking (CR 508.4), `None` when they
        /// enter without attacking.
        #[serde(skip_serializing_if = "Option::is_none")]
        attacking: Option<AttackingDestination>,
    },
    ThisWay,
    Surveil,
    Countered {
        #[serde(serialize_with = "crate::state::game_object::exact")]
        by: Option<ObjectId>,
        /// The countered spells the instruction itself sends to exile
        /// ("exile it instead", CR 614.1a): only their exile arrivals are
        /// "that card". A spell some other replacement exiles is not one.
        #[serde(
            skip_serializing_if = "Vec::is_empty",
            serialize_with = "crate::state::game_object::exact"
        )]
        exiled: Vec<ObjectId>,
    },
    /// A Destroy instruction, including when its zone moves end in exile.
    Destroyed,
    /// Only sacrifices made by the resolving player bind the following instruction.
    OwnSacrifices,
    /// An exploit ability's sacrifice while `exploiter`, its source, is on
    /// the battlefield (CR 702.110b): the sacrifice is also an exploit.
    Exploit {
        #[serde(serialize_with = "crate::state::game_object::exact")]
        exploiter: ObjectId,
    },
    LifeLost,
    /// An exchange of life totals: only `player`'s own loss is "the life lost
    /// this way".
    LifeExchange {
        player: PlayerId,
    },
    Damage {
        result: Option<usize>,
    },
    /// State-based departures, simultaneous with opposing counter removal.
    Deaths,
    Combat,
    /// Each of these players shuffles their library once the moves commit
    /// (CR 701.24d), including a player whose selection was empty.
    Shuffle {
        players: Vec<PlayerId>,
    },
    Bending {
        player: PlayerId,
        kind: crate::flow::turn::Bending,
    },
    Created {
        attacking: bool,
    },
    /// An amass instruction's Army token (CR 701.47a); the instruction
    /// resumes to choose an Army only if one exists.
    Amass,
    /// A linked exile (Hama, Azula): `actor` exiles, so orders a melded pair
    /// (CR 713.8); `grantee` may cast each exiled arrival as `grant` allows
    /// while controlling `source`. Without a source the cards are only exiled.
    ExileLinked {
        actor: PlayerId,
        grantee: PlayerId,
        #[serde(serialize_with = "crate::state::game_object::exact")]
        source: Option<ObjectId>,
        until: crate::state::permission::PlayDuration,
        terms: Box<crate::state::permission::PlayTerms>,
    },
    /// Milled cards can be followed only into a public zone (CR 701.17c).
    Milled,
    /// One draw of a draw instruction, followed by the draws it still owes
    /// in player order as (player, remaining count) runs. `start` is each
    /// seat's draw count when the instruction began ("cards drawn this way").
    Draw {
        owed: VecDeque<(PlayerId, usize)>,
        start: [u32; 2],
        /// Replacements of the whole instruction, which cannot apply again
        /// to a player's draws or anything that replaces them (CR 614.5).
        #[serde(skip_serializing_if = "Vec::is_empty")]
        applied: Vec<(PlayerId, ReplacementId)>,
    },
    /// One creature's connive: the event's replacement instructions run
    /// instead, or else the connive instructions themselves.
    Connive,
    /// One creature's explore: the event's replacement instructions run
    /// instead, or else the explore instructions themselves.
    Explore,
}

impl EventBinding {
    /// A move with no ordering, linking, shuffle or reveal.
    pub(super) fn moved() -> Self {
        Self::Moved {
            holder: None,
            reordered: Vec::new(),
            linked: None,
            shuffle: false,
            library_end: None,
            reveal: false,
            attacking: None,
        }
    }

    /// The player performing the batch's instruction, when it is not the
    /// effect's controller.
    pub(crate) fn actor(&self) -> Option<PlayerId> {
        match self {
            EventBinding::ExileLinked { actor, .. } => Some(*actor),
            _ => None,
        }
    }
}

/// One member's outcome, in the order of the batch's events.
#[derive(Debug, Default)]
pub(crate) struct EventResult {
    pub committed: bool,
    /// Signed difference of the committed life totals for a LifeChange member.
    pub life_delta: i32,
    pub transition: Option<Transition>,
    /// Draw order for library placement is independent of which card carried the meld.
    pub meld_partner_first: bool,
    pub excess_damage: Option<i32>,
    /// Damage actually dealt by a committed Damage member (CR 120.3).
    pub damage_dealt: i32,
    pub combat_damage: Option<(ObjectId, u32)>,
    pub combat_hit: Option<crate::flow::event::CombatPlayerHit>,
}

impl EventResult {
    fn from_transition(transition: Option<Transition>) -> Self {
        Self {
            committed: transition.is_some(),
            transition,
            ..Default::default()
        }
    }

    pub(super) fn departed(&self) -> Option<DepartedObject> {
        self.transition.as_ref()?.departed
    }

    pub fn arrivals(&self) -> impl DoubleEndedIterator<Item = ObjectId> {
        let mut arrivals = self.transition.as_ref().map_or([None; 2], |moved| {
            [
                Some(moved.arrival.id()),
                moved.meld_arrival.as_ref().map(LatestAppearance::id),
            ]
        });
        if self.meld_partner_first {
            arrivals.swap(0, 1);
        }
        arrivals.into_iter().flatten()
    }
}

type EventResults = smallvec::SmallVec<[EventResult; 1]>;
type Candidates = smallvec::SmallVec<[ReplacementCandidate; 1]>;

pub(crate) enum BatchProgress {
    Decision(Box<Decision>),
    /// Every member committed. Cards returning as a linked exile ends are
    /// consequences of the committed event: a new simultaneous event the
    /// caller runs next, which never replaces these results.
    Complete {
        results: EventResults,
        followups: Vec<ProposedEvent>,
    },
}

/// One proposed entry for this replacement round. Its terms may change on the
/// next round. Build its layer inputs only when a question reads them.
struct ProspectiveEntry<'a> {
    game: &'a Game,
    object: ObjectId,
    from: Option<ZoneType>,
    entry: &'a ZoneEntry,
    projected: std::cell::OnceCell<Option<Box<EnteringPermanent>>>,
    replacement_view: std::cell::OnceCell<Arc<Characteristics>>,
}

impl<'a> ProspectiveEntry<'a> {
    /// The view of a proposed battlefield entry, if `event` is one.
    fn of(game: &'a Game, event: &'a ProposedEvent) -> Option<Self> {
        match event {
            ProposedEvent::ZoneMove {
                object_id,
                from,
                to: ZoneType::Battlefield,
                entry,
            } => Some(Self {
                game,
                object: *object_id,
                from: *from,
                entry,
                projected: Default::default(),
                replacement_view: Default::default(),
            }),
            _ => None,
        }
    }

    fn permanent(&self) -> Option<&EnteringPermanent> {
        self.projected
            .get_or_init(|| {
                EnteringPermanent::new(self.game, self.object, self.from, self.entry).map(Box::new)
            })
            .as_deref()
    }

    fn replacement_view(&self) -> Option<(&EnteringPermanent, &Characteristics)> {
        let permanent = self.permanent()?;
        let view = self.replacement_view.get_or_init(|| {
            self.game
                .entering_characteristics(permanent, EntryMoment::Replacement)
        });
        Some((permanent, view))
    }

    fn matches(&self, predicate: &CardPredicate, source: ObjectId) -> bool {
        if predicate.only_card_types() {
            if predicate.is_default() {
                return self.permanent().is_some();
            }
            if let Some(types) = self
                .permanent()
                .and_then(|p| p.unmodified_types(self.game, EntryMoment::Replacement))
            {
                return predicate.matches_card_types(types.types);
            }
        }
        self.replacement_view()
            .is_some_and(|(permanent, view)| permanent.matches(self.game, predicate, source, view))
    }

    /// CR 614.12, 702.145b. Read daybound on the prospective face after
    /// copy effects, entry counters and continuous effects have applied.
    fn enters_transformed_at_night(&self) -> bool {
        if self.entry.face != EntryFace::Front
            || self.game.state.turn.day_night != Some(DayNight::Night)
        {
            return false;
        }
        let card = self.game.state.entry_object(self.object);
        card.is_card()
            && default_content_pack().transforming_faces(card).is_some()
            && self
                .replacement_view()
                .is_some_and(|(_, view)| view.keywords.has(Keyword::Daybound))
    }

    fn arrives_as_creature(&self) -> bool {
        self.permanent().is_some_and(|permanent| {
            if let Some(types) = permanent.unmodified_types(self.game, EntryMoment::Arrival) {
                return types.types.contains(&CardType::Creature);
            }
            self.game
                .entering_characteristics(permanent, EntryMoment::Arrival)
                .is_creature()
        })
    }
}

type ReplacementSource<'a> = (ObjectId, PlayerId, usize, &'a ReplacementEffect);

fn matching_sources<'a>(
    sources: impl Iterator<Item = ReplacementSource<'a>> + 'a,
    applies: impl Fn(ObjectId, PlayerId, &ReplacementEffect) -> bool + 'a,
) -> impl Iterator<Item = ReplacementCandidate> + 'a {
    sources.filter_map(move |(source, seat, index, effect)| {
        applies(source, seat, effect)
            .then(|| ReplacementCandidate::printed(source, index, effect.clone()))
    })
}

fn matching_records<'a>(
    game: &'a Game,
    records: impl Iterator<Item = &'a ContinuousEffect> + 'a,
    frame: impl Fn(&ContinuousEffect) -> Option<(ObjectId, PlayerId)> + 'a,
    applies: impl Fn(ObjectId, PlayerId, &ReplacementEffect) -> bool + 'a,
) -> impl Iterator<Item = ReplacementCandidate> + 'a {
    records.filter_map(move |record| {
        let Modification::Replacement(effect) = &record.modification else {
            return None;
        };
        let (source, controller) = frame(record)?;
        let effect = game.active_replacement(effect, controller, source)?;
        applies(source, controller, effect).then(|| {
            ReplacementCandidate::effect_replacement(source, record, controller, effect.clone())
        })
    })
}

/// What a replacement offer is about to the viewer (CR 614.9 destinations may be players).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReplacementFocus {
    Object(ObjectId),
    Player(PlayerId),
}

/// What makes two replacement candidates interchangeable: applying either one
/// leaves the same event and the same replacements applicable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DuplicateFoldKey {
    DamageLifeFloor,
    Skip(Skipped),
    PreventAll,
    Regenerate,
    Double,
    Triple,
    Prevent(u32),
    RedirectNext(RedirectTarget, u32),
    AddFixed(i32),
    LifeChange {
        multiplier: i32,
        additional: i32,
    },
    Mill {
        multiplier: i32,
        additional: i32,
    },
    Tokens(i32),
    /// CR 615.12: each copy mills the same seats. Under unpreventable damage the
    /// loop re-collects the unapplied copy, so folding still mills once per copy.
    PreventAndMill {
        milled: [bool; 2],
    },
    Counters {
        kind: Option<CounterKind>,
        multiplier: i32,
        additional: i32,
        divisor: i32,
    },
}

fn duplicate_fold_key(
    event: &ProposedEvent,
    candidate: &ReplacementCandidate,
    game: &Game,
) -> Option<DuplicateFoldKey> {
    if candidate.effect == CandidateEffect::DamageLifeFloor {
        return Some(DuplicateFoldKey::DamageLifeFloor);
    }
    let effect = candidate.effect.declared()?;
    use DamageTransform::*;
    match (event, effect) {
        (
            ProposedEvent::BeginTurn(_),
            ReplacementEffect::Skip {
                what,
                optional: false,
                then,
                ..
            },
        ) if then.is_empty() => Some(DuplicateFoldKey::Skip(*what)),
        // CR 701.19a: any one shield saves it and leaves the others unspent.
        (ProposedEvent::Destroy { .. }, ReplacementEffect::Regenerate) => {
            Some(DuplicateFoldKey::Regenerate)
        }
        (ProposedEvent::Damage { .. }, ReplacementEffect::ModifyDamage { transform, .. }) => {
            match transform {
                PreventAll => Some(DuplicateFoldKey::PreventAll),
                Double => Some(DuplicateFoldKey::Double),
                Triple => Some(DuplicateFoldKey::Triple),
                Prevent(amount) => Some(DuplicateFoldKey::Prevent(*amount)),
                Add(value) => match **value {
                    EffectValue::Fixed(n) => Some(DuplicateFoldKey::AddFixed(n.max(0))),
                    _ => None,
                },
                RedirectNext {
                    amount,
                    to: to @ (RedirectTarget::Exact(_) | RedirectTarget::ExactPlayer(_)),
                } => Some(DuplicateFoldKey::RedirectNext(*to, *amount)),
                RedirectNext { .. }
                | RedirectToSource
                | RedirectToAttached
                | AtLeast(_)
                | HealPriorDamage
                | ReplaceWithCounters(_)
                | PreventAndAddCounters { .. }
                | PreventAndRemoveCounters { .. }
                | PreventAndRetaliate
                | PreventNext { .. }
                | PreventNextAmount(_) => None,
                PreventAndMill { who } => {
                    let controller = candidate.controller(game)?;
                    Some(DuplicateFoldKey::PreventAndMill {
                        milled: [PlayerId(0), PlayerId(1)]
                            .map(|player| who.includes(controller, player)),
                    })
                }
            }
        }
        (
            ProposedEvent::LifeChange { .. },
            ReplacementEffect::ModifyLifeGain {
                multiplier,
                additional,
                ..
            }
            | ReplacementEffect::ModifyLifeLoss {
                multiplier,
                additional,
                ..
            },
        ) => Some(DuplicateFoldKey::LifeChange {
            multiplier: *multiplier,
            additional: *additional,
        }),
        (
            ProposedEvent::Mill { .. },
            ReplacementEffect::ModifyMill {
                multiplier,
                additional,
                ..
            },
        ) => Some(DuplicateFoldKey::Mill {
            multiplier: *multiplier,
            additional: *additional,
        }),
        (
            ProposedEvent::CreateTokens { .. },
            ReplacementEffect::MultiplyTokens {
                multiplier,
                predicate,
                ..
            },
        ) if predicate.is_default() => Some(DuplicateFoldKey::Tokens((*multiplier).max(0))),
        (
            event,
            ReplacementEffect::ModifyCounters {
                kind,
                multiplier,
                additional,
                divisor,
                ..
            },
        ) => {
            // A kind filter only distinguishes modifiers on a multi-kind entry.
            let kind = match event {
                ProposedEvent::CounterChange { .. } | ProposedEvent::PlayerCounterChange { .. } => {
                    None
                }
                ProposedEvent::ZoneMove {
                    to: ZoneType::Battlefield,
                    entry,
                    ..
                } => kind.filter(|_| entry.counters.iter().nth(1).is_some()),
                _ => return None,
            };
            Some(DuplicateFoldKey::Counters {
                kind,
                multiplier: *multiplier,
                additional: *additional,
                divisor: *divisor,
            })
        }
        _ => None,
    }
}

/// Keep one candidate per class of identical commutative replacements, so the
/// ordering prompt only offers genuinely different choices. A pool folds only
/// when no member can change what another matches; anything unknown fails
/// closed.
fn fold_duplicate_candidates(event: &ProposedEvent, candidates: &mut Candidates, game: &Game) {
    if candidates.len() < 2 {
        return;
    }
    let pool_is_safe = match event {
        // A redirect can change which copies still match the new recipient.
        ProposedEvent::Damage { .. } => candidates.iter().all(|candidate| {
            use DamageTransform::*;
            match candidate.damage_transform() {
                Some(RedirectToSource | RedirectToAttached) | None => false,
                Some(
                    Double
                    | Triple
                    | AtLeast(_)
                    | Add(_)
                    | Prevent(_)
                    | PreventAll
                    | HealPriorDamage
                    | ReplaceWithCounters(_)
                    | PreventAndAddCounters { .. }
                    | PreventAndRemoveCounters { .. }
                    | PreventAndRetaliate
                    | PreventAndMill { .. }
                    | RedirectNext { .. }
                    | PreventNext { .. }
                    | PreventNextAmount(_),
                ) => true,
            }
        }),
        ProposedEvent::LifeChange { .. } => candidates.iter().all(|c| {
            matches!(
                c.effect,
                CandidateEffect::DamageLifeFloor
                    | CandidateEffect::Declared(
                        ReplacementEffect::ModifyLifeGain { .. }
                            | ReplacementEffect::ModifyLifeLoss { .. }
                    )
            )
        }),
        ProposedEvent::BeginTurn(_) => candidates.iter().all(|c| {
            matches!(
                c.effect,
                CandidateEffect::Declared(ReplacementEffect::Skip { .. })
            )
        }),
        ProposedEvent::Mill { .. } => candidates.iter().all(|c| {
            matches!(
                c.effect,
                CandidateEffect::Declared(ReplacementEffect::ModifyMill { .. })
            )
        }),
        ProposedEvent::CreateTokens { .. } => candidates.iter().all(|c| {
            matches!(
                c.effect,
                CandidateEffect::Declared(
                    ReplacementEffect::MultiplyTokens { .. }
                        | ReplacementEffect::AddTokens { .. }
                        | ReplacementEffect::ReplaceTokenCreation {
                            with: TokenReplacement::Token(_),
                            optional: false,
                            ..
                        }
                )
            )
        }),
        ProposedEvent::CounterChange { .. }
        | ProposedEvent::PlayerCounterChange { .. }
        | ProposedEvent::ZoneMove {
            to: ZoneType::Battlefield,
            ..
        } => candidates.iter().all(|c| {
            matches!(
                c.effect,
                CandidateEffect::Declared(ReplacementEffect::ModifyCounters { .. })
            )
        }),
        _ => false,
    };
    let mut seen: smallvec::SmallVec<[DuplicateFoldKey; 8]> = smallvec::SmallVec::new();
    candidates.retain(|candidate| {
        let Some(key) = duplicate_fold_key(event, candidate, game) else {
            return true;
        };
        // PreventAll ends replacement outright, so a redirect cannot change it.
        if !pool_is_safe && key != DuplicateFoldKey::PreventAll {
            return true;
        }
        if seen.contains(&key) {
            return false;
        }
        seen.push(key);
        true
    });
}

fn equal_damage_additions(
    event: &ProposedEvent,
    candidates: &[ReplacementCandidate],
    game: &Game,
) -> bool {
    let [first, rest @ ..] = candidates else {
        return false;
    };
    if rest.is_empty() || !matches!(event, ProposedEvent::Damage { amount: 1.., .. }) {
        return false;
    }
    let Some(key @ DuplicateFoldKey::AddFixed(1..)) = duplicate_fold_key(event, first, game) else {
        return false;
    };
    !first.is_optional()
        && rest.iter().all(|candidate| {
            !candidate.is_optional() && duplicate_fold_key(event, candidate, game) == Some(key)
        })
}

fn prevent_all_damage() -> ReplacementEffect {
    ReplacementEffect::ModifyDamage {
        source: DamageSource::any(),
        recipient: DamageRecipient::any(),
        kind: DamageKind::Any,
        transform: DamageTransform::PreventAll,
    }
}

#[derive(Default)]
pub(super) struct MoveContext {
    pub known_creature: bool,
    pub shown_printing: Option<CardDefId>,
    pub decklist_recorded: bool,
}

impl Game {
    pub(super) fn discard_proposal(&self, object: ObjectId, cause: DiscardCause) -> ProposedEvent {
        self.zone_move_proposal(
            object,
            ZoneType::Graveyard,
            ZoneEntry {
                discard: Some(cause),
                ..Default::default()
            },
        )
    }

    /// CR 101.2 applies to sacrifices caused by effects, including pile choices.
    pub(super) fn effect_sacrifice(
        &self,
        frame: &Frame,
        permanent: &Permanent,
    ) -> Option<ProposedEvent> {
        if self.opponent_effect_prohibits(
            permanent.controller,
            frame.env.resolving_controller,
            &Modification::OpponentEffectsCantCauseSacrifice,
        ) {
            return None;
        }
        Some(ProposedEvent::Sacrifice {
            target: permanent.object,
        })
    }

    /// CR 701.9, 101.2: an opponent's spell or ability can't discard this card.
    pub(crate) fn discard_prohibited(&self, object: ObjectId, cause: DiscardCause) -> bool {
        let DiscardCause::Effect { controller, .. } = cause else {
            return false;
        };
        self.opponent_effect_prohibits(
            self.state[object].owner,
            controller,
            &Modification::OpponentEffectsCantCauseDiscard,
        )
    }

    pub(crate) fn discard_batch(
        &self,
        binding: EventBinding,
        cause: DiscardCause,
        objects: impl IntoIterator<Item = ObjectId>,
    ) -> EventBatch {
        self.event_batch(
            binding,
            objects
                .into_iter()
                .filter(|&object| !self.discard_prohibited(object, cause))
                .map(|object| self.discard_proposal(object, cause)),
        )
    }

    /// The card entering face down: manifested (CR 701.40a) or cloaked
    /// (CR 701.58a). Bind the entering permanent when the caller needs it.
    pub(super) fn face_down_batch(
        &self,
        object: ObjectId,
        entry: ZoneEntry,
        library_departure: LibraryDeparture,
        bind: bool,
    ) -> EventBatch {
        let binding = if bind {
            EventBinding::moved()
        } else {
            EventBinding::None
        };
        let event = self.zone_move_proposal(
            object,
            ZoneType::Battlefield,
            ZoneEntry {
                library_departure,
                ..entry
            },
        );
        self.event_batch(binding, [event])
    }

    /// A draw or connive inside replacement instructions inherits the replacements
    /// already applied to the original event (CR 614.5).
    pub(super) fn event_with_inherited_replacements(
        &self,
        frame: &Frame,
        binding: EventBinding,
        event: Option<ProposedEvent>,
    ) -> EventBatch {
        let mut batch = self.event_batch(binding, event);
        if let (Some(applied), Some(event)) =
            (&frame.env.applied_replacements, batch.events.first_mut())
        {
            event.applied.extend_from_slice(applied);
        }
        batch
    }

    pub(crate) fn event_batch(
        &self,
        binding: EventBinding,
        events: impl IntoIterator<Item = ProposedEvent>,
    ) -> EventBatch {
        let events = events.into_iter();
        let capacity = events.size_hint().0;
        let mut batch = EventBatch {
            damage_consequences_proposed: false,
            has_mill: false,
            events: EventGraph {
                nodes: smallvec::SmallVec::with_capacity(capacity),
                order: smallvec::SmallVec::with_capacity(capacity),
                resources: None,
            },
            cursor: 0,
            binding,
        };
        for (ordinal, event) in events.enumerate() {
            if let Some(node) = self.pending_event(ordinal, event) {
                batch.has_mill |= matches!(node.event, ProposedEvent::Mill { .. });
                batch.events.push(node);
            }
        }
        batch
    }

    /// A current proposal ready for replacement. A sacrifice becomes the
    /// graveyard move it causes. So does a destruction nothing can replace; one
    /// that can be (CR 701.19, 122.1c) stays proposed until those replacements
    /// are settled. An indestructible permanent is not destroyed (CR 702.12b).
    fn pending_event(&self, ordinal: usize, mut event: ProposedEvent) -> Option<EventNode> {
        if !self.proposal_is_current(&event) {
            return None;
        }
        let mut sacrifice = None;
        match event {
            ProposedEvent::Destroy {
                target,
                cause,
                cant_regenerate,
            } => {
                let id = self.lookup_current_permanent(target).ok()?;
                if self
                    .characteristics(id)
                    .keywords
                    .has(Keyword::Indestructible)
                {
                    return None;
                }
                if self
                    .destruction_replacements(target, cause, cant_regenerate)
                    .is_empty()
                {
                    event = self.destroyed_move(target)?;
                }
            }
            ProposedEvent::Sacrifice { target } => {
                let id = self.lookup_current_permanent(target).ok()?;
                let permanent = self.state.permanents[id].as_ref()?;
                sacrifice = Some((permanent.object, permanent.controller));
                event = self.destroyed_move(target)?;
            }
            _ => {}
        }
        Some(EventNode {
            event,
            ordinal,
            sacrifice,
            applied: smallvec::SmallVec::new(),
            suppressed: false,
            extras: None,
        })
    }

    /// The battlefield-to-graveyard move a destruction or sacrifice causes
    /// (CR 701.8a, 701.21a). Its destination is still open to replacement.
    fn destroyed_move(&self, target: ObjectId) -> Option<ProposedEvent> {
        let id = self.lookup_current_permanent(target).ok()?;
        Some(ProposedEvent::ZoneMove {
            object_id: self.state.permanents[id].as_ref()?.object,
            from: Some(ZoneType::Battlefield),
            to: ZoneType::Graveyard,
            entry: ZoneEntry::default(),
        })
    }

    /// What can be applied instead of destroying `target`: each regeneration
    /// shield on it and, against an effect, its shield counters.
    fn destruction_replacements(
        &self,
        target: ObjectId,
        cause: EventCause,
        cant_regenerate: bool,
    ) -> Candidates {
        let Ok(id) = self.lookup_current_permanent(target) else {
            return Candidates::new();
        };
        let Some(permanent) = &self.state.permanents[id] else {
            return Candidates::new();
        };
        let object = permanent.object;
        let mut out = Candidates::new();
        if cause == EventCause::Effect && permanent.counter_count(CounterKind::Shield) > 0 {
            out.push(ReplacementCandidate::rule(
                object,
                &self.copiable_printed(object).replacement_effects,
                0,
                ReplacementEffect::ShieldDestruction,
            ));
        }
        if !cant_regenerate && self.state.effects.has_replacement() {
            out.extend(matching_records(
                self,
                self.state.effects.on(object),
                |_| Some((object, permanent.controller)),
                |_, _, effect| matches!(effect, ReplacementEffect::Regenerate),
            ));
        }
        out.extend(
            self.matching_replacements(None, |source, controller, effect| {
                let ReplacementEffect::DestroyInstead {
                    whose,
                    predicate,
                    another,
                    ..
                } = effect
                else {
                    return false;
                };
                !(*another && source == object)
                    && whose.matches(controller, permanent.controller, || {
                        Some(self.state[object].owner)
                    })
                    && self.object_matches_predicate(object, predicate, Asker::Source(source))
            }),
        );
        out
    }

    fn prepare_event_members(
        &mut self,
        batch: &mut EventBatch,
        effect_controller: Option<PlayerId>,
    ) -> Option<Decision> {
        loop {
            let mut questions = Vec::new();
            let mut last_division = None;
            while batch.cursor < batch.events.len() {
                let position = batch.cursor;
                if let Some(candidate) = self.sole_redirection(batch, position) {
                    let player = candidate
                        .effect_controller
                        .unwrap_or_else(|| self.affected_player(&batch.events[position].event));
                    // The first question already covers every eligible hit.
                    // Only reuse it across consecutive, unchanged proposals.
                    if last_division == Some((candidate.identity, player)) {
                        batch.cursor += 1;
                        continue;
                    }
                    if let Some(allocation) =
                        self.redirection_allocation(batch, position, &candidate)
                    {
                        last_division = Some((allocation.identity, allocation.player));
                        questions.push(MemberQuestion {
                            position,
                            object: None,
                            decision: Decision::AllocateRedirection(Box::new(allocation)),
                            look_at_opponent_hand: false,
                        });
                        batch.cursor += 1;
                        continue;
                    }
                }
                // Member processing can change proposals or spend a shield.
                last_division = None;
                if let Some(question) =
                    self.member_question::<false>(position, batch, effect_controller, |_, _| true)
                {
                    questions.push(question);
                } else if let ProposedEvent::CreateTokens {
                    definition,
                    controller,
                    count,
                    added,
                    entry,
                } = &batch.events[position].event
                {
                    // CR 616.1g: replace the creation with its entries only after
                    // its own replacements finish. Earlier question positions stay valid.
                    let ordinal = batch.events[position].ordinal;
                    let primary =
                        std::iter::repeat_n(definition.as_ref(), (*count).max(0) as usize);
                    let extras = added.iter().flat_map(|tokens| tokens.iter()).flat_map(
                        |(source, extra)| std::iter::repeat_n(source, (*extra).max(0) as usize),
                    );
                    let room =
                        self.token_creation_room(batch, entry.controller.unwrap_or(*controller));
                    let entries =
                        self.allocate_tokens(primary.chain(extras).take(room), *controller, entry);
                    batch.events.expand(
                        position,
                        entries
                            .into_iter()
                            .filter_map(|event| self.pending_event(ordinal, event)),
                    );
                    continue;
                }
                batch.cursor += 1;
            }
            if !questions.is_empty() {
                return self.next_question(batch, questions);
            }
            if !batch.has_mill {
                return None;
            }
            self.expand_mills(batch);
        }
    }

    fn sole_redirection(
        &self,
        batch: &EventBatch,
        position: usize,
    ) -> Option<ReplacementCandidate> {
        let pending = &batch.events[position];
        if pending.suppressed
            || !matches!(pending.event, ProposedEvent::Damage { amount, .. } if amount > 0)
            || !self.state.effects.has_redirection()
            || batch
                .events
                .iter()
                .filter(|p| matches!(p.event, ProposedEvent::Damage { .. }))
                .nth(1)
                .is_none()
        {
            return None;
        }
        let mut candidates =
            self.collect_replacements(&pending.event, None, Some(&pending.applied[..]));
        candidates.retain(|candidate| !pending.applied.contains(&candidate.identity));
        fold_duplicate_candidates(&pending.event, &mut candidates, self);
        match candidates.as_slice() {
            [candidate]
                if !candidate.is_optional() && candidate.redirect_destination().is_some() =>
            {
                candidates.pop()
            }
            _ => None,
        }
    }

    /// CR 614.9: the shield `candidate` offers, divided among every damage
    /// proposal in the batch it still applies to. `None` when the shield
    /// moves all of them or only one is affected.
    pub(crate) fn redirection_allocation(
        &self,
        batch: &EventBatch,
        position: usize,
        candidate: &ReplacementCandidate,
    ) -> Option<RedirectionAllocation> {
        let (to, shield) = candidate.redirect_destination()?;
        let destination = self.redirect_destination(to)?;
        let shield_timestamp = candidate.identity.effect?;
        let identity = candidate.identity;
        // One timestamp may cover several attachments. An object record
        // uses the attached object itself as its replacement identity.
        let records: smallvec::SmallVec<[_; 3]> = self
            .state
            .effects
            .iter()
            .filter(|r| {
                r.timestamp == shield_timestamp
                    && (r.affects_object(identity.source)
                        || matches!(r.affected, Affected::Player(_)))
            })
            .collect();
        let effect = candidate.effect.declared()?;
        let mut recipients = Vec::new();
        for (index, other) in batch.events.iter().enumerate() {
            let ProposedEvent::Damage {
                amount,
                target,
                source,
                combat,
                ..
            } = other.event
            else {
                continue;
            };
            if amount <= 0 || other.suppressed || other.applied.contains(&identity) {
                continue;
            }
            if index != position {
                let Some(affected) = self.damage_target_controller(target) else {
                    continue;
                };
                let object = match target {
                    ProposedDamageTarget::Object(id) => Some(id),
                    ProposedDamageTarget::Player(_) => None,
                };
                // Redirection still applies to unpreventable damage (CR 614.9).
                let applies = self.damage_matcher(source, target, combat, amount, affected);
                if !records.iter().any(|record| {
                    let controller = match record.affected {
                        Affected::Player(player)
                            if player == affected
                                && record.source_object.or(object).or(source)
                                    == Some(identity.source) =>
                        {
                            player
                        }
                        Affected::Object(id) if Some(id) == source => {
                            self.source_controller(id).unwrap_or(record.controller)
                        }
                        Affected::Object(id) if Some(id) == object => affected,
                        _ => return false,
                    };
                    applies(
                        record.affects_player(affected),
                        identity.source,
                        controller,
                        record.controller,
                        effect,
                    )
                }) {
                    continue;
                }
            }
            recipients.push(RedirectionRecipient {
                member: batch.events.order[index],
                position: index,
                target,
                amount: amount as u32,
            });
        }
        let total: u32 = recipients.iter().map(|r| r.amount).sum();
        if recipients.len() < 2 || total <= shield || shield == 0 {
            return None;
        }
        Some(RedirectionAllocation {
            player: candidate
                .effect_controller
                .unwrap_or_else(|| self.affected_player(&batch.events[position].event)),
            source: identity.source,
            identity,
            shield: shield_timestamp,
            destination,
            remaining: shield,
            recipients,
            allocated: Vec::new(),
        })
    }

    /// Commit a finished division: spend the shield, redirect each
    /// recipient's share, and keep the rest as the original damage (CR 615.7).
    /// Every affected proposal has now used this replacement (CR 614.5).
    pub(crate) fn commit_redirection(
        &mut self,
        batch: &mut EventBatch,
        allocation: &RedirectionAllocation,
    ) {
        let total: u32 = allocation.allocated.iter().sum();
        self.state.deplete_redirection(allocation.shield, total);
        // Recipients were offered in execution order. Append siblings as we
        // go, then merge their ids in one pass without shifting later hits.
        let mut splits = smallvec::SmallVec::<[_; 2]>::new();
        for (recipient, &moved) in allocation.recipients.iter().zip(&allocation.allocated) {
            batch.events.nodes[recipient.member.0]
                .applied
                .push(allocation.identity);
            if let Some(child) = self.redirect_share(
                &mut batch.events,
                recipient.member,
                moved,
                allocation.destination,
            ) {
                splits.push((recipient.member, child));
            }
        }
        if !splits.is_empty() {
            let order = std::mem::take(&mut batch.events.order);
            batch.events.order.reserve(order.len() + splits.len());
            let mut splits = splits.into_iter().peekable();
            for id in order {
                batch.events.order.push(id);
                if let Some((_, sibling)) = splits.next_if(|(parent, _)| *parent == id) {
                    batch.events.order.push(sibling);
                }
            }
        }
    }

    /// CR 616.1g: once no member of the batch has a mill replacement left to
    /// choose, each mill becomes the moves of the top cards of its library, and
    /// those moves get their own replacements. Reading the libraries only now
    /// keeps every unseen card out of the batch while a choice is pending.
    #[cold]
    #[inline(never)]
    fn expand_mills(&self, batch: &mut EventBatch) {
        batch.has_mill = false;
        let order = std::mem::take(&mut batch.events.order);
        // Simultaneous mills consume successive cards from each library (CR 701.17a).
        let mut libraries = [PlayerId(0), PlayerId(1)].map(|player| self.library_from_top(player));
        for id in order {
            let pending = batch.events.by_id(id);
            let ProposedEvent::Mill { player, count } = pending.event else {
                batch.events.order.push(id);
                continue;
            };
            if pending.suppressed {
                continue;
            }
            let ordinal = pending.ordinal;
            for object in libraries[player.0].by_ref().take(count.max(0) as usize) {
                let event =
                    self.zone_move_proposal(object, ZoneType::Graveyard, ZoneEntry::library_top());
                if let Some(node) = self.pending_event(ordinal, event) {
                    batch.events.push(node);
                }
            }
        }
        batch.cursor = 0;
    }

    /// CR 614.5: copy the applied set at the instant of the split. Later
    /// changes to either portion are independent.
    fn redirect_share(
        &self,
        events: &mut EventGraph,
        parent: EventId,
        moved: u32,
        destination: ProposedDamageTarget,
    ) -> Option<EventId> {
        let node = &mut events.nodes[parent.0];
        let portion = node.event.redirect_damage(moved, destination)?;
        let mut child = self.pending_event(node.ordinal, portion)?;
        child.applied = node.applied.clone();
        Some(events.append(child))
    }

    /// Inspect the unfiltered round before choosing or applying a replacement.
    /// Normal play omits the observer. Conformance may stop a bad round.
    pub(crate) fn member_question<const AUDIT: bool>(
        &mut self,
        position: usize,
        batch: &mut EventBatch,
        effect_controller: Option<PlayerId>,
        mut inspect: impl FnMut(&EventNode, &[ReplacementCandidate]) -> bool,
    ) -> Option<MemberQuestion> {
        let parent = batch.events.order[position];
        let question = loop {
            let rewrite = self.rewrite_member::<AUDIT>(
                position,
                &mut batch.events.nodes[parent.0],
                &batch.binding,
                effect_controller,
                batch
                    .events
                    .resources
                    .as_ref()
                    .map_or(&[], |r| r.taken.as_slice()),
                &mut inspect,
            );
            match rewrite {
                Rewrite::Ask(question) => break Some(question),
                Rewrite::Keep => break None,
                Rewrite::Suppress => {
                    batch.events[position].suppressed = true;
                    break None;
                }
                Rewrite::Replace => {}
                Rewrite::Split { moved, destination } => {
                    self.stage_redirect(&mut batch.events, parent, moved, destination)
                }
            }
        };
        batch.events.schedule_redirects(position);
        question
    }

    fn stage_redirect(
        &self,
        events: &mut EventGraph,
        parent: EventId,
        moved: u32,
        destination: ProposedDamageTarget,
    ) {
        if let Some(child) = self.redirect_share(events, parent, moved, destination) {
            events
                .resources
                .get_or_insert_default()
                .redirected
                .push((parent, child));
        }
    }

    fn rewrite_member<const AUDIT: bool>(
        &mut self,
        position: usize,
        pending: &mut EventNode,
        binding: &EventBinding,
        effect_controller: Option<PlayerId>,
        taken: &[ObjectId],
        inspect: &mut impl FnMut(&EventNode, &[ReplacementCandidate]) -> bool,
    ) -> Rewrite {
        // Nothing can replace a prevented event. A shielded or
        // regenerated destruction is no graveyard move (CR 614.6).
        if pending.suppressed {
            return Rewrite::Keep;
        }
        // Rebuilt each round: an applied replacement changes the entry.
        let entering = ProspectiveEntry::of(self, &pending.event);
        let mut candidates = self.collect_replacements(
            &pending.event,
            entering.as_ref(),
            (!AUDIT).then_some(&pending.applied[..]),
        );
        if AUDIT && !inspect(pending, &candidates) {
            return Rewrite::Keep;
        }
        candidates.retain(|candidate| !pending.applied.contains(&candidate.identity));
        let mut copy_choices = self.entry_copy_choices(pending, &candidates);
        if let [(candidate, models)] = copy_choices.as_mut_slice() {
            if let Some(models) = models.take() {
                let object = candidate.identity.source;
                return Rewrite::Ask(MemberQuestion {
                    position,
                    object: Some(object),
                    decision: Decision::EnterAsCopy {
                        player: self.affected_player(&pending.event),
                        object_id: object,
                        candidates: models,
                        replacement_index: candidate.identity.definition_index,
                    },
                    look_at_opponent_hand: false,
                });
            }
        }
        // Every destruction replacement spends the event, so one that is
        // left unreplaced has none to apply.
        if let ProposedEvent::Destroy { target, .. } = pending.event {
            if candidates.is_empty() {
                let Some(event) = self.destroyed_move(target) else {
                    return Rewrite::Keep;
                };
                pending.event = event;
                return Rewrite::Replace;
            }
        }
        let eligible = if copy_choices.is_empty() {
            if let Some(counters) = pending
                .extras
                .as_mut()
                .and_then(|extras| extras.copy_counters.take())
            {
                let ProposedEvent::ZoneMove { entry, .. } = &mut pending.event else {
                    unreachable!("copy counters belong to a zone move");
                };
                for &(kind, count) in &*counters {
                    entry.counters.change(kind, count);
                }
                return Rewrite::Replace;
            }
            // CR 616.1d: after any copy, a daybound card entering at night
            // enters transformed, so later replacements see that face. Each
            // applied replacement loops back here, so one that grants
            // daybound is seen too.
            if entering
                .as_ref()
                .is_some_and(ProspectiveEntry::enters_transformed_at_night)
            {
                let ProposedEvent::ZoneMove { entry, .. } = &mut pending.event else {
                    unreachable!("an entry belongs to a zone move");
                };
                entry.face = EntryFace::Transformed;
                return Rewrite::Replace;
            }
            if let Some(entering) = &entering {
                if let Some(question) =
                    self.entry_question(position, entering, pending, taken, &candidates)
                {
                    return Rewrite::Ask(question);
                }
                // CR 702.136b: collect Riot instances after copy, face and
                // entry choices settle the entrant's characteristics.
                if let Some(riot) = candidates.iter().find(|c| {
                    matches!(
                        c.effect,
                        CandidateEffect::Declared(ReplacementEffect::Riot { .. })
                    )
                }) {
                    return self.apply_replacement(pending, riot);
                }
                if pending.extras().riot_owed > 0 {
                    let object = entering.object;
                    return Rewrite::Ask(MemberQuestion {
                        position,
                        object: Some(object),
                        decision: EntryQuestion {
                            object: Some(object),
                            kind: crate::state::card::ValueChoiceKind::Riot,
                        }
                        .decision(self, self.entry_controller(object, entering.entry)),
                        look_at_opponent_hand: false,
                    });
                }
            }
            candidates.retain(|c| {
                !matches!(
                    c.effect,
                    CandidateEffect::Declared(ReplacementEffect::EntersAsCopy { .. })
                )
            });
            // CR 616.1g: finish replacing the entry before replacing the
            // counter placement it contains.
            if entering.is_some()
                && candidates.iter().any(|c| {
                    !matches!(
                        c.effect,
                        CandidateEffect::Declared(ReplacementEffect::ModifyCounters { .. })
                    )
                })
            {
                candidates.retain(|c| {
                    !matches!(
                        c.effect,
                        CandidateEffect::Declared(ReplacementEffect::ModifyCounters { .. })
                    )
                });
            }
            // CR 616.1: equal mandatory additions leave the same next choice.
            // Increasing positive damage cannot enable an inactive AtLeast floor,
            // the only amount-sensitive match. Audit still observes every round.
            if !AUDIT && equal_damage_additions(&pending.event, &candidates, self) {
                for candidate in &candidates {
                    if !pending.applied.contains(&candidate.identity) {
                        match self.apply_replacement(pending, candidate) {
                            Rewrite::Replace => {}
                            other => return other,
                        }
                    }
                }
                return Rewrite::Replace;
            }
            fold_duplicate_candidates(&pending.event, &mut candidates, self);
            candidates
        } else {
            copy_choices
                .into_iter()
                .map(|(candidate, _)| candidate.clone())
                .collect()
        };
        let entry_object = entering.as_ref().map(|entry| entry.object);
        let decision = match eligible.as_slice() {
            [] => {
                let mut choice = self.meld_order_choice(pending, effect_controller);
                if choice.is_none() {
                    let attack = entering.as_ref().and_then(|entry| {
                        let (player, defenders) = self.attacking_entry_defenders(binding, entry)?;
                        Some((entry.object, player, defenders))
                    });
                    if let Some((object, player, defenders)) = attack {
                        if defenders.len() > 1 {
                            choice = Some(Decision::EnterAttacking {
                                player,
                                object,
                                defenders,
                            });
                        } else {
                            let ProposedEvent::ZoneMove { entry, .. } = &mut pending.event else {
                                unreachable!("an attacking entry is a zone move");
                            };
                            entry.attack_target = defenders.first().copied();
                        }
                    }
                }
                let choice =
                    choice.or_else(|| self.enter_attached_choice(pending, !AUDIT && position != 0));
                if pending.suppressed {
                    if let ProposedEvent::ZoneMove {
                        object_id,
                        from: Some(ZoneType::Stack),
                        ..
                    } = pending.event
                    {
                        pending.event = self.zone_move_proposal(
                            object_id,
                            ZoneType::Graveyard,
                            ZoneEntry::default(),
                        );
                        pending.suppressed = false;
                        return Rewrite::Replace;
                    }
                }
                let Some(choice) = choice else {
                    return Rewrite::Keep;
                };
                choice
            }
            [candidate] if !candidate.is_optional() => {
                return self.apply_replacement(pending, candidate);
            }
            _ => Decision::OrderReplacement {
                player: self.affected_player(&pending.event),
                candidates: eligible.into_vec(),
            },
        };
        Rewrite::Ask(MemberQuestion {
            position,
            object: entry_object,
            decision,
            look_at_opponent_hand: false,
        })
    }

    fn next_question(
        &mut self,
        batch: &mut EventBatch,
        mut questions: Vec<MemberQuestion>,
    ) -> Option<Decision> {
        // CR 101.4: the active player makes their choices first.
        let active = self.active_player();
        if questions.iter().any(|q| q.decision.player() == active) {
            questions.retain(|q| q.decision.player() == active);
        }

        // Replacement orders, attackers’ defenders and attachments are
        // local to each entrant. Other offers keep the same candidates until
        // the batch commits.
        if questions.iter().any(|q| {
            q.object.is_some()
                && !matches!(
                    q.decision,
                    Decision::OrderReplacement { .. }
                        | Decision::EnterAttacking { .. }
                        | Decision::AttachOnEntry { .. }
                )
        }) {
            questions.retain(|q| q.object.is_some());
        } else {
            questions.truncate(1);
        }
        for q in &mut questions {
            if matches!(&q.decision, Decision::AttachOnEntry { candidates, .. } if candidates.is_empty())
            {
                q.decision = self.enter_attached_choice(&mut batch.events[q.position], false)?;
            }
        }
        if questions.len() > 1 {
            return Some(Decision::OrderEntryChoices {
                player: questions[0].decision.player(),
                questions,
            });
        }
        Some(self.begin_member_question(batch, questions.into_iter().next()?))
    }

    /// CR 701.19a: spend the shield, remove all damage, tap the permanent and
    /// remove it from combat.
    fn regenerate(&mut self, target: ObjectId, shield: Timestamp) {
        let Ok(id) = self.lookup_current_permanent(target) else {
            return;
        };
        self.state.effects.retain(|record| {
            record.timestamp != shield || record.affected != Affected::Object(target)
        });
        self.state.clear_damage(id);
        // The rest of a mass destruction stays one simultaneous event.
        self.tap_in_batch(id, false, None);
        self.remove_permanent_from_combat(id);
    }

    pub(crate) fn advance_event_batch(
        &mut self,
        batch: &mut EventBatch,
        effect_controller: Option<PlayerId>,
    ) -> Result<BatchProgress, AgentError> {
        // Earlier instructions and paid tap/life costs happened before this
        // proposal. Match them while their sources still exist; committing a
        // sacrifice must not erase the source's already-earned tap trigger.
        self.process_game_events();
        // Answered replacements and entry values live on their members. Revisit
        // those members after a choice: copying can supply another entry rule.
        batch.cursor = 0;
        loop {
            if let Some(decision) = self.prepare_event_members(batch, effect_controller) {
                return Ok(BatchProgress::Decision(Box::new(decision)));
            }
            if batch.damage_consequences_proposed {
                break;
            }
            let consequences = self.damage_consequences(&batch.events);
            if consequences.is_empty() {
                break;
            }
            batch.damage_consequences_proposed = true;
            for event in consequences {
                if let Some(pending) = self.pending_event(batch.events.len(), event) {
                    batch.events.push(pending);
                }
            }
        }
        if batch.events.len() == 1
            && !matches!(batch.binding, EventBinding::Combat | EventBinding::Deaths)
        {
            let node = &batch.events[0];
            if node.extras.is_none()
                && !node.suppressed
                && matches!(
                    node.event,
                    ProposedEvent::Damage { .. }
                        | ProposedEvent::LifeChange { .. }
                        | ProposedEvent::PlayerCounterChange { .. }
                        | ProposedEvent::CounterChange { .. }
                )
            {
                let result = self.commit_single_event(&node.event);
                return Ok(BatchProgress::Complete {
                    results: smallvec::smallvec![result],
                    followups: Vec::new(),
                });
            }
        }
        // A floor can replace the entire loss. Even a zero member owns
        // the life change for all damage to that seat (CR 120.4c).
        let mut loss_proposed = [false; 2];
        if batch.damage_consequences_proposed {
            for member in batch.events.iter() {
                if let ProposedEvent::LifeChange {
                    cause: LifeChangeCause::Damage,
                    player,
                    ..
                } = member.event
                {
                    loss_proposed[player.0] = true;
                }
            }
        }
        // Every member is ready. The board has not changed since the
        // proposals were made, so leave-the-battlefield abilities and last
        // known information are read now, before any member commits, as the
        // permanents all were before the event (CR 603.10a).
        let mut revealed_departures = Vec::new();
        let departing: smallvec::SmallVec<[_; 1]> = batch
            .events
            .iter()
            .map(|pending| match &pending.event {
                ProposedEvent::ZoneMove {
                    object_id,
                    from: Some(ZoneType::Stack),
                    to,
                    entry,
                } => {
                    // CR 708.9: a face-down spell that doesn't resolve onto
                    // the battlefield is revealed.
                    let reveals = !pending.suppressed
                        && *to != ZoneType::Battlefield
                        && (!to.is_public() || entry.is_face_down())
                        && self.state[*object_id].is_face_down()
                        && self.proposal_is_current(&pending.event);
                    if reveals {
                        revealed_departures.push(*object_id);
                    }
                    (None, reveals)
                }
                ProposedEvent::ZoneMove {
                    object_id,
                    from: Some(ZoneType::Battlefield),
                    to,
                    entry,
                } => {
                    let lki = self.snapshot_departing_permanent(*object_id);
                    // CR 708.9: reveal the physical card when the arrival
                    // itself won't show it. Replacements fixed the destination.
                    let reveals = !pending.suppressed
                        && (!to.is_public() || entry.is_face_down())
                        && lki.is_some()
                        && self.state[*object_id].is_face_down()
                        && self.proposal_is_current(&pending.event);
                    if reveals {
                        revealed_departures.push(*object_id);
                    }
                    (lki, reveals)
                }
                _ => (None, false),
            })
            .collect();
        // Count simultaneous reveals together before any card goes hidden.
        self.remember_revealed_decklists(&revealed_departures);
        let sources = if departing.iter().any(|(lki, _)| lki.is_some()) {
            // CR 603.10a. A self-only listener needs LKI only when its
            // own appearance is leaving. Index the whole simultaneous batch.
            let objects = std::cell::LazyCell::new(|| {
                let mut ids: smallvec::SmallVec<[_; 1]> = departing
                    .iter()
                    .filter_map(|(lki, _)| lki.as_ref().map(|lki| lki.object))
                    .collect();
                ids.sort_unstable();
                ids
            });
            self.snapshot_trigger_sources(|object| objects.binary_search(&object).is_ok())
        } else {
            Vec::new()
        };
        // CR 603.10a: graveyard-departure and exile- or library-entry triggers
        // look back, including when the source enters the battlefield from the
        // graveyard in this batch.
        let departure_sources = if batch.events.iter().any(|pending| {
            matches!(
                pending.event,
                ProposedEvent::ZoneMove {
                    from: Some(ZoneType::Graveyard),
                    ..
                } | ProposedEvent::ZoneMove {
                    to: ZoneType::Exile | ZoneType::Library,
                    ..
                }
            )
        }) {
            self.departure_sources()
        } else {
            Vec::new()
        };
        let first_event = self.state.pending_events.len();
        let mut results = EventResults::with_capacity(batch.events.len());
        let mut followups = Vec::new();
        let mut died = Vec::new();
        let mut deaths = Vec::new();
        let mut destroyed = Vec::new();
        let mut shuffles = Vec::new();
        let mut fixed_arrivals = Vec::new();
        let shuffle_moved = matches!(batch.binding, EventBinding::Moved { shuffle: true, .. });
        let mut hits = Vec::new();
        let mut totals: Vec<(ObjectId, u32)> = Vec::new();
        let mut entering_blocks = Vec::new();
        // Each trigger's controller is the prevented permanent's controller
        // as its counters come off, read before this batch's deaths.
        let mut removed_this_way: Vec<(&ReplacedCounterRemoval, PlayerId, i32)> = Vec::new();
        let mut reflexive: Vec<ReflexiveTrigger> = Vec::new();
        let mut life_gains: Vec<(PlayerId, i32)> = Vec::new();
        let mut discards: [Vec<ObjectId>; 2] = Default::default();
        // Sacrifice is committed with this batch, after all replacement
        // choices. Match its subjects while every pre-batch permanent still
        // exists: moving a Food first would erase the predicate it satisfied.
        // Trigger placement still waits for the entire resolution to finish.
        if batch
            .events
            .iter()
            .any(|pending| pending.sacrifice.is_some())
        {
            let mut departed = std::collections::BTreeSet::new();
            let mut sacrifices = false;
            let exploiter = match batch.binding {
                EventBinding::Exploit { exploiter } => Some(exploiter),
                _ => None,
            };
            for pending in batch.events.iter() {
                if !self.proposal_is_current(&pending.event) {
                    continue;
                }
                if let ProposedEvent::ZoneMove { object_id, .. } = &pending.event {
                    if !departed.insert(*object_id) {
                        continue;
                    }
                }
                if let Some((object_id, controller)) = pending.sacrifice {
                    let (was_food, was_artifact) =
                        if let Some(id) = self.state.permanent_of(object_id) {
                            self.with_layer_board(|board| {
                                let view = board.view(id);
                                (view.has_subtype("Food"), view.types.is_artifact())
                            })
                        } else if let Some(lki) = self.object_lki(object_id) {
                            let facts = &lki.battlefield;
                            (
                                facts.subtypes.iter().any(|s| s == "Food"),
                                facts.types.is_artifact(),
                            )
                        } else {
                            let face = self.state.source_base(object_id).1;
                            (face.has_subtype("Food"), face.types.is_artifact())
                        };
                    let mut facts = [PlayerHistoryFact::PermanentsSacrificed; 3];
                    let mut recorded = 1;
                    if was_food {
                        facts[recorded] = PlayerHistoryFact::FoodsSacrificed;
                        recorded += 1;
                    }
                    if was_artifact {
                        facts[recorded] = PlayerHistoryFact::ArtifactsSacrificed;
                        recorded += 1;
                    }
                    let history = self.state.record_players(controller, &facts[..recorded]);
                    super::turn::saturating_bump(&mut history.permanents_sacrificed, 1);
                    if was_food {
                        super::turn::saturating_bump(&mut history.foods_sacrificed, 1);
                    }
                    if was_artifact {
                        super::turn::saturating_bump(&mut history.artifacts_sacrificed, 1);
                    }
                    self.emit(GameEvent::PermanentSacrificed {
                        object_id,
                        controller,
                        exploiter,
                    });
                    sacrifices = true;
                }
            }
            if sacrifices {
                self.process_event_batch(&sources, &[]);
            }
        }
        // CR 702.72c: a permanent exiled by a champion ability is championed
        // by the ability's source, matched before it leaves the battlefield.
        if let EventBinding::Moved {
            linked: Some((champion, crate::state::ability::LinkedExile::Champion)),
            ..
        } = batch.binding
        {
            let controller = self
                .lookup_current_permanent(champion.creator)
                .ok()
                .and_then(|id| self.state.permanents[id].as_ref())
                .map(|permanent| permanent.controller);
            let mut championed = false;
            for pending in batch.events.iter() {
                if let (
                    Some(controller),
                    ProposedEvent::ZoneMove {
                        object_id,
                        from: Some(ZoneType::Battlefield),
                        to: ZoneType::Exile,
                        ..
                    },
                ) = (controller, &pending.event)
                {
                    if self.proposal_is_current(&pending.event) {
                        self.emit(GameEvent::PermanentChampioned {
                            champion: champion.creator,
                            championed: *object_id,
                            controller,
                        });
                        championed = true;
                    }
                }
            }
            if championed {
                self.process_event_batch(&sources, &[]);
            }
        }
        // CR 704.8: deaths and opposing-counter removal are simultaneous.
        // Departure LKI and look-back sources still see both kinds of counters.
        if matches!(batch.binding, EventBinding::Deaths) {
            self.annihilate_opposing_counters();
        }
        // Heal removes damage marked before this batch, so simultaneous damage
        // from several sources at once still accumulates (CR 120.3).
        for pending in batch.events.iter() {
            if let (Some(object), ProposedEvent::Damage { amount, .. }) =
                (pending.extras().heal_prior, &pending.event)
            {
                if *amount > 0 && !pending.suppressed {
                    if let Some(id) = self.state.permanent_of(object) {
                        self.state.clear_damage(id);
                    }
                }
            }
        }
        let known_creature = self.plain_attacking_tokens(batch);
        let hidden_batch = !shuffle_moved
            && batch.events.len() > 1
            && self.record_viewer_history
            && !departing.iter().any(|(_, reveals)| *reveals)
            && self.plain_face_down_moves(batch);
        let mut recorded = [false; 2];
        let mut revealed_run = None;
        for (index, (pending, (departing_lki, reveals_departure))) in
            batch.events.iter().zip(departing).enumerate()
        {
            let event = &pending.event;
            let explicit_end = match event {
                ProposedEvent::ZoneMove {
                    to: ZoneType::Library,
                    entry,
                    ..
                } => entry.library_end,
                _ => None,
            };
            let end = explicit_end.or(match batch.binding {
                EventBinding::Moved { library_end, .. } => library_end,
                _ => None,
            });
            // CR 400.7, 406.3: hidden exile returns can only reduce evidence.
            // Other events can change either seat's visibility through statics.
            let returning = !shuffle_moved
                && !pending.suppressed
                && pending.applied.is_empty()
                && matches!(event,
                    ProposedEvent::ZoneMove {
                        from: Some(ZoneType::Exile), to, entry, ..
                    } if entry.shuffle_library.is_none()
                        && (*to == ZoneType::Hand
                            || (*to == ZoneType::Library && end == Some(LibraryEnd::BottomRandom)))
                );
            if !returning && !hidden_batch {
                recorded = [false; 2];
            }
            // "When damage is prevented this way" (CR 603.12).
            if let (Some(trigger), ProposedEvent::Damage { .. }) =
                (pending.extras().reflexive.as_deref(), event)
            {
                reflexive.push(trigger.clone());
            }
            for removal in &pending.extras().counter_removals {
                let removed =
                    self.remove_counters_up_to(removal.target, removal.kind, removal.amount);
                if removal.heal {
                    if let Some(id) = self.state.permanent_of(removal.target) {
                        self.state.clear_damage(id);
                    }
                }
                if removed == 0 || removal.then.is_empty() {
                    continue;
                }
                if let Some(controller) = self.source_controller(removal.source) {
                    match removed_this_way.iter_mut().find(|(seen, ..)| {
                        seen.source == removal.source && seen.then == removal.then
                    }) {
                        Some((.., total)) => *total += removed,
                        None => removed_this_way.push((removal, controller, removed)),
                    }
                }
            }
            if let (Some(shield), ProposedEvent::Destroy { target, .. }) =
                (pending.extras().regeneration, event)
            {
                self.regenerate(*target, shield);
            }
            followups.extend(pending.extras().followups.iter().cloned());
            if pending.suppressed {
                if let ProposedEvent::BeginTurn(next) = event {
                    self.commit_skipped_turn();
                    if let Some(timestamp) = pending.applied.last().and_then(|id| id.effect) {
                        self.spend_turn_skip_record(*next, timestamp);
                    }
                }
                results.push(EventResult::default());
                continue;
            }
            let appearance = match event {
                ProposedEvent::ZoneMove {
                    object_id,
                    from,
                    to,
                    entry,
                } => match self.current_zone_move(*object_id, *from, *to, entry) {
                    Some(appearance) => Some(appearance),
                    None => {
                        results.push(EventResult::default());
                        continue;
                    }
                },
                _ if self.proposal_is_current(event) => None,
                _ => {
                    results.push(EventResult::default());
                    continue;
                }
            };
            let death = match (&batch.binding, event) {
                (
                    EventBinding::Deaths,
                    ProposedEvent::ZoneMove {
                        object_id,
                        to: ZoneType::Graveyard,
                        ..
                    },
                ) => self.object_event_ref(*object_id),
                _ => None,
            };
            let destroyed_ref = match (&batch.binding, event) {
                (
                    EventBinding::Destroyed,
                    ProposedEvent::ZoneMove {
                        object_id,
                        from: Some(ZoneType::Battlefield),
                        to: ZoneType::Graveyard,
                        ..
                    },
                ) if self.presentation.is_some() => self.object_event_ref(*object_id),
                _ => None,
            };
            let mut context = MoveContext {
                known_creature,
                ..Default::default()
            };
            if let ProposedEvent::ZoneMove {
                object_id,
                from,
                to,
                entry,
            } = event
            {
                let card = self.state.entry_object(*object_id);
                let owner = card.owner;
                let revealed_to_hand =
                    matches!(batch.binding, EventBinding::Moved { reveal: true, .. })
                        && *to == ZoneType::Hand
                        && matches!(from, Some(ZoneType::Library | ZoneType::Graveyard) | None);
                // Outside-game cards are revealed by their caller. A library
                // card may already be public for this instruction (CR 701.20a).
                let reveal_from_library = revealed_to_hand
                    && *from == Some(ZoneType::Library)
                    && !self.library_position_is_public(*object_id)
                    && !self.was_revealed_in_library(owner, *object_id);
                let reveal = (reveal_from_library
                    || reveals_departure
                    || entry.shuffle_library == Some(true))
                .then(|| card.retained_base().0)
                .and_then(CardDefId::catalog_id);
                if hidden_batch
                    || returning
                        && card.is_card()
                        && match to {
                            ZoneType::Hand => !self
                                .view_for_seat(PlayerId(1 - owner.0))
                                .sees_entire_hand(owner),
                            // An empty library can expose the arrival as a public top.
                            ZoneType::Library => {
                                self.state.zones.size(ZoneType::Library, owner) > 0
                                    && !self.is_face_down_in_exile(*object_id)
                            }
                            _ => false,
                        }
                {
                    context.decklist_recorded = recorded[owner.0];
                    recorded[owner.0] = true;
                } else {
                    recorded[owner.0] = false;
                }
                if *from == Some(ZoneType::Library)
                    && *to == ZoneType::Battlefield
                    && self.record_viewer_history
                    && !shuffle_moved
                    && self.state.knowledge.known_library[owner.0].public.len() > 1
                    && self.plain_revealed_entry(pending).is_some()
                    && batch
                        .events
                        .get(index + 1)
                        .and_then(|next| self.plain_revealed_entry(next))
                        .is_some_and(|next| {
                            next != *object_id && self.state.entry_object(next).owner == owner
                        })
                {
                    // CR 701.20a. A public rank becomes a visible permanent. An
                    // unranked card can add evidence (ranks are bounded), so
                    // keep the last scan too. At least one public rank survives
                    // for the next departure, whose scan subsumes this one.
                    let stable = match revealed_run {
                        Some((next, stable)) if next == index => {
                            context.decklist_recorded = stable;
                            stable
                        }
                        _ => !self.may_change_visibility_during_moves(),
                    };
                    revealed_run = Some((index + 1, stable));
                }
                context.shown_printing = if reveals_departure {
                    reveal
                } else {
                    revealed_to_hand.then_some(card.definition_id)
                };
                if reveal_from_library {
                    self.remember_decklist(owner, &[*object_id]);
                }
                if let Some(reveal_before_shuffle) = entry.shuffle_library {
                    let revealed_in_library = reveal_before_shuffle
                        && *from == Some(ZoneType::Library)
                        && *to == ZoneType::Library;
                    if reveal_before_shuffle && !reveals_departure {
                        let revealed: Vec<_> = shuffles
                            .iter()
                            .filter(|(seat, _)| *seat == owner)
                            .filter_map(|(_, object)| *object)
                            .chain(std::iter::once(*object_id))
                            .collect();
                        self.remember_decklist(owner, &revealed);
                    }
                    shuffles.push((owner, revealed_in_library.then_some(*object_id)));
                } else if shuffle_moved {
                    // The shuffle survives a replacement that sends the object
                    // to a different zone (CR 701.24c).
                    if !shuffles.iter().any(|(seat, _)| *seat == owner) {
                        shuffles.push((owner, None));
                    }
                }
                if let Some(definition) = reveal {
                    self.emit(GameEvent::CardRevealed { owner, definition });
                }
            }
            let discarding = match event {
                ProposedEvent::ZoneMove {
                    object_id, entry, ..
                } if entry.discard.is_some() => Some(self.state.entry_object(*object_id).owner),
                _ => None,
            };
            let departure_controller = departing_lki.as_ref().map(|lki| lki.controller);
            if let Some(sink) = self.presentation.as_deref_mut() {
                sink.milling = matches!(batch.binding, EventBinding::Milled);
            }
            let mut result = self.commit_proposed_event(
                event,
                loss_proposed,
                appearance,
                context,
                departing_lki,
                &mut followups,
            );
            if let Some(sink) = self.presentation.as_deref_mut() {
                sink.milling = false;
            }
            if let Some((departed, controller)) = result.departed().zip(departure_controller) {
                // CR 700.4: a battlefield object dies if it arrives in a graveyard.
                if let Some(arrival) = result
                    .arrivals()
                    .find(|&arrival| self.state.zones.zone_of(arrival) == Some(ZoneType::Graveyard))
                {
                    deaths.push(crate::flow::event::Death {
                        arrival,
                        departed: departed.id(),
                        controller,
                    });
                }
            }
            if let Some(second_first) = pending.extras().second_card_first {
                self.order_meld_arrivals(&mut result, second_first, &batch.binding);
            }
            if result.committed {
                if let ProposedEvent::ZoneMove {
                    to: ZoneType::Battlefield,
                    entry,
                    ..
                } = event
                {
                    entering_blocks.extend(entry.blocked_attacker.zip(result.arrivals().next()));
                }
                // "When you do" fires only if the replaced move happened. An
                // entry copy's trigger belongs to the permanent that arrived
                // on the battlefield, not the spell it replaced.
                if let Some(trigger) = pending.extras().reflexive.as_deref() {
                    if trigger.context.is_some() {
                        let arrived = result.arrivals().find(|&object| {
                            self.state.zones.zone_of(object) == Some(ZoneType::Battlefield)
                        });
                        if let Some(object) = arrived {
                            reflexive.push(ReflexiveTrigger {
                                source: object,
                                ..trigger.clone()
                            });
                        }
                    } else if result
                        .arrivals()
                        .any(|object| self.state.zones.zone_of(object) == Some(ZoneType::Exile))
                    {
                        reflexive.push(trigger.clone());
                    }
                }
                if let Some(link) = pending.extras().exile_link.as_ref() {
                    for object in result.arrivals() {
                        if self.state.zones.zone_of(object) != Some(ZoneType::Exile) {
                            continue;
                        }
                        if link.linked {
                            let ability_set = self.linked_to_printed(link.source).set;
                            self.state.link_exile(
                                link.source,
                                ability_set,
                                object,
                                crate::flow::trigger::ExileReturn::Never,
                            );
                        }
                        if link.gain_life > 0 {
                            life_gains.push((link.controller, link.gain_life));
                        }
                    }
                }
                if let Some(player) = discarding {
                    discards[player.0].extend(result.arrivals());
                }
                if let Some(end) = end.filter(|end| *end != LibraryEnd::Top) {
                    self.place_library_arrivals(&result, end);
                }
                if let Some(end) = end {
                    fixed_arrivals.extend(result.arrivals().filter_map(|object| {
                        (self.state.zones.zone_of(object) == Some(ZoneType::Library))
                            .then_some((object, end))
                    }));
                }
                died.extend(death);
                destroyed.extend(destroyed_ref);
                if matches!(batch.binding, EventBinding::Combat) {
                    hits.extend(result.combat_hit);
                    if let Some((source, amount)) = result.combat_damage {
                        match totals.iter_mut().find(|(dealer, _)| *dealer == source) {
                            Some((_, total)) => *total += amount,
                            None => totals.push((source, amount)),
                        }
                    }
                }
            }
            results.push(result);
        }
        // CR 120.3d, 603.2: wither and infect damage is dealt as -1/-1
        // counters in this same batch, so "toughness as damage was dealt"
        // reads the creature after they landed.
        if batch.events.iter().any(|pending| {
            !pending.suppressed
                && matches!(
                    pending.event,
                    ProposedEvent::CounterChange {
                        kind: CounterKind::MinusOneMinusOne,
                        ..
                    }
                )
        }) {
            for index in first_event..self.state.pending_events.len() {
                let GameEvent::DamageDealt {
                    target: crate::flow::event::DamageTarget::Permanent(id),
                    recipient_toughness: Some(_),
                    ..
                } = self.state.pending_events[index]
                else {
                    continue;
                };
                let toughness = self.layer_view(id).toughness;
                if let GameEvent::DamageDealt {
                    recipient_toughness,
                    ..
                } = &mut self.state.pending_events_mut()[index]
                {
                    *recipient_toughness = Some(toughness);
                }
            }
        }
        // Cards put on the bottom "in a random order" are shuffled there
        // together once every arrival has been placed (CR 401.4).
        let random_bottoms = self.by_library_owner(
            fixed_arrivals
                .iter()
                .filter(|(_, end)| *end == LibraryEnd::BottomRandom)
                .map(|&(object, _)| object),
        );
        // Keep only the positions and knowledge that survive the shuffle
        // (CR 701.24g). Use the order already chosen for melded arrivals.
        let mut fixed_positions: Vec<_> = fixed_arrivals
            .into_iter()
            .filter_map(|(object, end)| {
                let owner = self.state[object].owner;
                if !shuffles.iter().any(|(seat, _)| *seat == owner) {
                    return None;
                }
                let position = self.library_from_top(owner).position(|id| id == object)?;
                let knowledge = &self.state.knowledge.known_library[owner.0];
                Some((
                    object,
                    owner,
                    end,
                    position,
                    knowledge.public.contains_key(&position),
                    knowledge.own.contains_key(&position),
                    knowledge
                        .opponent
                        .as_deref()
                        .is_some_and(|view| view.contains_key(&position)),
                ))
            })
            .collect();
        fixed_positions.sort_by_key(|&(_, _, end, position, _, _, _)| match end {
            LibraryEnd::Top => usize::MAX - position,
            LibraryEnd::Bottom | LibraryEnd::BottomRandom | LibraryEnd::FromTop(_) => position,
        });
        // All simultaneous moves have used the pre-shuffle ordering. Include
        // the replacement's same-zone reveals in the shuffle's retirement.
        for (owner, revealed) in shuffles {
            if let Some(object) = revealed {
                self.reveal_in_library(&[object]);
            }
            self.shuffle_library(owner);
        }
        for &(object, owner, end, _, _, _, _) in &fixed_positions {
            let index = self.library_index(owner, end, 1);
            self.place_library_arrival(owner, object, index);
        }
        for (object, owner, _, _, public, own, opponent) in fixed_positions {
            if public {
                self.remember_library_objects(owner, &[object], Audience::Public);
            }
            if own {
                self.remember_library_objects(owner, &[object], Audience::Owner);
            }
            if opponent {
                self.remember_library_objects(owner, &[object], Audience::Opponent);
            }
        }
        for (owner, mut objects) in random_bottoms {
            objects.retain(|object| self.state.zones.zone_of(*object) == Some(ZoneType::Library));
            self.place_library_order(owner, &mut objects, LibraryEnd::BottomRandom);
        }
        // Derive control once all simultaneous moves are visible. An Aura
        // departing with its host cannot transfer the departing host back.
        self.refresh_control();
        // All entrants and departures are visible before deciding which creatures
        // entered blocking, and before any entry or block triggers are matched.
        if !entering_blocks.is_empty() {
            self.record_entering_blockers(entering_blocks);
        }

        if self
            .history_reads()
            .reads(super::history_reads::HistoryMask::ENTERED_PERMANENTS)
        {
            self.snapshot_batch_entries(batch, &results);
        }

        self.link_entry_exiles(batch, &results);
        self.record_created_tokens(batch, &results);
        if let EventBinding::Moved {
            linked: Some((linked_source, linked_exile)),
            holder,
            ..
        } = batch.binding
        {
            use crate::{flow::trigger::ExileReturn, state::ability::LinkedExile};
            for (pending, result) in batch.events.iter().zip(&results) {
                let origin = match &pending.event {
                    ProposedEvent::ZoneMove { from, .. } => *from,
                    _ => None,
                };
                let to = origin.unwrap_or(ZoneType::Battlefield);
                let returns = match linked_exile {
                    LinkedExile::WithSource | LinkedExile::Champion => ExileReturn::Never,
                    LinkedExile::UntilSourceLeaves => ExileReturn::UntilSourceLeaves { to },
                    LinkedExile::UntilOpponentBecomesMonarch => {
                        let Some(holder) = holder else {
                            debug_assert!(false, "missing resolving controller");
                            continue;
                        };
                        ExileReturn::UntilOpponentBecomesMonarch { holder, to }
                    }
                };
                for object in result.arrivals() {
                    if self.state.zones.zone_of(object) != Some(ZoneType::Exile) {
                        continue;
                    }
                    match returns {
                        ExileReturn::UntilSourceLeaves { to: zone }
                            if self
                                .lookup_current_permanent(linked_source.creator)
                                .is_err() =>
                        {
                            followups.push(self.zone_move_proposal(
                                object,
                                zone,
                                ZoneEntry::default(),
                            ));
                        }
                        _ => self.state.link_exile(
                            linked_source.creator,
                            linked_source.set,
                            object,
                            returns,
                        ),
                    }
                }
            }
        }
        // One "when one or more counters are removed this way" trigger per
        // source for the whole simultaneous event, X the counters removed.
        for (removal, controller, removed) in removed_this_way {
            self.enqueue_inline_trigger(
                AbilitySource::exact(removal.source),
                controller,
                InlineTrigger::new(TriggerCarrier::Reflexive, removal.then.clone()),
                None,
            )
            .x = removed;
        }
        for (player, amount) in life_gains {
            self.change_life(player, amount)?;
        }
        for trigger in reflexive {
            let pending = self.enqueue_inline_trigger(
                AbilitySource::exact(trigger.source),
                trigger.controller,
                InlineTrigger::new(TriggerCarrier::Reflexive, trigger.effects),
                trigger.context,
            );
            pending.player = trigger.player;
            pending.triggering_amount = trigger.amount;
        }
        if !died.is_empty() {
            self.emit_observation_event(GameEvent::PermanentsDied { objects: died });
        }
        if !deaths.is_empty() {
            self.emit_trigger_event(GameEvent::DeathBatch { deaths });
        }
        if !destroyed.is_empty() {
            self.presentation_destroyed(&destroyed);
        }
        if !hits.is_empty() {
            self.emit(GameEvent::CombatDamageToPlayers { hits });
        }
        if !totals.is_empty() {
            self.emit_trigger_event(GameEvent::CombatDamageTotals { dealt: totals });
        }
        for (seat, cards) in discards
            .into_iter()
            .enumerate()
            .filter(|(_, cards)| !cards.is_empty())
        {
            super::turn::saturating_bump(
                &mut self
                    .state
                    .record_player(PlayerId(seat), PlayerHistoryFact::CardsDiscarded)
                    .cards_discarded,
                cards.len() as u16,
            );
            self.emit_trigger_event(GameEvent::CardsDiscarded {
                player: PlayerId(seat),
                cards,
            });
        }
        self.process_event_batch(&sources, &departure_sources);
        self.settle_event_boundary();
        Ok(BatchProgress::Complete { results, followups })
    }

    /// A settled hit, life change or counter change needs neither a departure
    /// snapshot nor simultaneous bookkeeping. Keep both trigger boundaries.
    fn commit_single_event(&mut self, event: &ProposedEvent) -> EventResult {
        let result = if self.proposal_is_current(event) {
            self.commit_proposed_event(
                event,
                [false; 2],
                None,
                MoveContext::default(),
                None,
                &mut Vec::new(),
            )
        } else {
            EventResult::default()
        };
        self.refresh_control();
        self.process_event_batch(&[], &[]);
        self.settle_event_boundary();
        result
    }

    /// CR 101.4c: a look belongs to the selected entry instruction.
    pub(crate) fn begin_member_question(
        &mut self,
        batch: &mut EventBatch,
        q: MemberQuestion,
    ) -> Decision {
        batch.cursor = q.position;
        if matches!(&q.decision, Decision::Payment(p) | Decision::Behold(p) if p.entry.is_some()) {
            batch.events[q.position]
                .extras
                .get_or_insert_default()
                .entry_payment = None;
        }
        if q.look_at_opponent_hand {
            self.remember_hand(self.next_player(q.decision.player()));
        }
        q.decision
    }

    fn entry_question(
        &self,
        position: usize,
        entering: &ProspectiveEntry<'_>,
        pending: &EventNode,
        taken: &[ObjectId],
        candidates: &[ReplacementCandidate],
    ) -> Option<MemberQuestion> {
        let (object, entry) = (entering.object, entering.entry);
        let player = self.entry_controller(object, entry);
        let ask = |decision, look_at_opponent_hand| {
            Some(MemberQuestion {
                position,
                object: Some(object),
                decision,
                look_at_opponent_hand,
            })
        };
        let extras = pending.extras();
        if let Some(cost) = &extras.entry_payment {
            let mut progress = super::payment::PaymentProgress::new(
                player,
                super::payment::CostComponent::resolving(cost),
                Vec::new(),
                Vec::new(),
            );
            progress.entry = Some(object);
            return ask(progress.decision(), false);
        }
        let face = self.battlefield_entry_face(object, entry)?;
        let replacements = self.entry_replacements_for_face(entering, face);
        let read_ahead = Self::read_ahead_choice(face);
        if replacements.is_empty() && read_ahead.is_none() {
            return None;
        }
        if extras.entry_moved.is_none() {
            if let Some(decision) = self.entry_move_choice(entering, taken, replacements) {
                return ask(decision, false);
            }
        }
        if !extras.entry_counter_placed {
            if let Some(decision) = self.entry_counter_choice(entering, replacements, candidates) {
                return ask(decision, false);
            }
        }
        if entry.chosen.is_some() {
            return None;
        }
        let (kind, look_at_opponent_hand) = replacements
            .iter()
            .find_map(|effect| match effect {
                ReplacementEffect::AsEntersChoose {
                    kind,
                    look_at_opponent_hand,
                } => Some((kind.clone(), *look_at_opponent_hand)),
                _ => None,
            })
            .or(read_ahead.map(|kind| (kind, false)))?;
        let question = EntryQuestion {
            object: Some(object),
            kind,
        };
        ask(question.decision(self, player), look_at_opponent_hand)
    }

    /// CR 702.155a: a Saga with read ahead chooses a chapter number from 1 to
    /// its final chapter as it enters.
    fn read_ahead_choice(
        face: &PrintedCharacteristics,
    ) -> Option<crate::state::card::ValueChoiceKind> {
        if !face.is_saga() || !face.keywords.has(crate::state::card::Keyword::ReadAhead) {
            return None;
        }
        let max = face
            .abilities
            .iter()
            .filter_map(|ability| match ability {
                crate::state::ability::TriggeredAbility {
                    condition: crate::state::ability::TriggerCondition::Chapter { chapter },
                    ..
                } => Some(*chapter),
                _ => None,
            })
            .max()?;
        Some(crate::state::card::ValueChoiceKind::Number { min: 1, max })
    }

    /// The entry's own `AsEntersMove`.
    fn entry_move_replacement(
        replacements: &[ReplacementEffect],
    ) -> Option<(
        &ObjectClause,
        How,
        Option<&EffectValue>,
        Option<(CounterKind, u8)>,
    )> {
        replacements.iter().find_map(|effect| match effect {
            ReplacementEffect::AsEntersMove {
                what,
                how,
                max,
                counters_per_object,
            } => Some((what, *how, max.as_ref(), *counters_per_object)),
            _ => None,
        })
    }

    /// `AsEntersMove`: pick any number of objects, up to `max`. X is the
    /// entering spell's, so 0 if it was not cast. `taken` are objects other
    /// entrants of this event already chose to give up.
    fn entry_move_choice(
        &self,
        entering: &ProspectiveEntry<'_>,
        taken: &[ObjectId],
        replacements: &[ReplacementEffect],
    ) -> Option<Decision> {
        let (object, entry) = (entering.object, entering.entry);
        let (what, how, max, _) = Self::entry_move_replacement(replacements)?;
        let player = self.entry_controller(object, entry);
        let frame = entry.replacement_frame(player, object);
        let max = max.map(|max| {
            self.effect_value_in(max, &frame, None, Asker::Frame(&frame))
                .max(0) as usize
        });
        let candidates: Vec<_> = self
            .entry_clause_objects(what, player, object, entry)
            .into_iter()
            .filter_map(|target| self.target_object(target))
            .filter(|candidate| !taken.contains(candidate))
            .collect();
        let max = max.unwrap_or(candidates.len());
        Self::entry_selection(
            super::decision::SelectionOrigin::AsEnters(how),
            player,
            candidates,
            0,
            max,
        )
    }

    /// `AsEntersPutCounter`: choose one permanent already on the battlefield.
    /// Nothing entering alongside is a candidate (CR 614.12).
    fn entry_counter_choice(
        &self,
        entering: &ProspectiveEntry<'_>,
        replacements: &[ReplacementEffect],
        candidates: &[ReplacementCandidate],
    ) -> Option<Decision> {
        let (object, entry) = (entering.object, entering.entry);
        let (clause, _) = Self::entry_counter_replacement(replacements)?;
        // CR 614.6: a replacement that sends the entrant elsewhere
        // settles first, so no "as it enters" choice is made for an
        // entry that never happens.
        if candidates.iter().any(|c| {
            matches!(
                c.effect,
                CandidateEffect::Declared(ReplacementEffect::EnterZoneInstead { .. })
            )
        }) {
            return None;
        }
        let player = self.entry_controller(object, entry);
        let candidates: Vec<_> = self
            .entry_clause_objects(clause, player, object, entry)
            .into_iter()
            .filter_map(|target| self.target_object(target))
            .collect();
        Self::entry_selection(
            super::decision::SelectionOrigin::AsEntersCounter,
            player,
            candidates,
            1,
            1,
        )
    }

    fn entry_selection(
        origin: super::decision::SelectionOrigin,
        player: PlayerId,
        candidates: Vec<ObjectId>,
        min: usize,
        max: usize,
    ) -> Option<Decision> {
        let max = max.min(candidates.len());
        (max > 0).then(|| Decision::SelectObjects {
            origin,
            player,
            from: None,
            pool: candidates.clone(),
            look: None,
            candidates,
            selected: Vec::new(),
            max_total_mana_value: None,
            slots: None,
            min,
            max,
            may: false,
            distinct_names: false,
            distinct_powers: false,
            effects: Vec::new(),
            if_declined: Vec::new(),
            walk: None,
        })
    }

    fn entry_counter_replacement(
        replacements: &[ReplacementEffect],
    ) -> Option<(&ObjectClause, CounterKind)> {
        replacements.iter().find_map(|effect| match effect {
            ReplacementEffect::AsEntersPutCounter { on, kind } => Some((on, *kind)),
            _ => None,
        })
    }

    /// The chosen permanent gets its counter in the same batch as the entry.
    pub(crate) fn choose_entry_counter(&mut self, batch: &mut EventBatch, chosen: Vec<ObjectId>) {
        let position = batch.cursor;
        let kind = ProspectiveEntry::of(self, &batch.events[position].event).and_then(|entering| {
            Self::entry_counter_replacement(self.own_entry_replacements(&entering))
                .map(|(_, kind)| kind)
        });
        let pending = &mut batch.events[position];
        pending.extras.get_or_insert_default().entry_counter_placed = true;
        let ordinal = pending.ordinal;
        let by = match &pending.event {
            ProposedEvent::ZoneMove {
                object_id, entry, ..
            } => Some(self.entry_controller(*object_id, entry)),
            _ => None,
        };
        if let (Some(kind), Some(&target)) = (kind, chosen.first()) {
            let event = ProposedEvent::CounterChange {
                provenance: CounterProvenance::new(EventCause::Effect),
                target,
                kind,
                delta: 1,
                by,
            };
            if let Some(node) = self.pending_event(ordinal, event) {
                batch.events.push(node);
            }
        }
    }

    /// The chosen objects leave in the same batch as the entry, which already
    /// carries their counters (CR 614.12a).
    pub(crate) fn choose_entry_move(
        &mut self,
        batch: &mut EventBatch,
        how: How,
        chosen: Vec<ObjectId>,
    ) {
        let position = batch.cursor;
        let counters =
            ProspectiveEntry::of(self, &batch.events[position].event).and_then(|entering| {
                Self::entry_move_replacement(self.own_entry_replacements(&entering))?.3
            });
        let pending = &mut batch.events[position];
        if let (Some((kind, each)), ProposedEvent::ZoneMove { entry, .. }) =
            (counters, &mut pending.event)
        {
            entry
                .counters
                .change(kind, i32::from(each) * chosen.len() as i32);
        }
        let ordinal = pending.ordinal;
        let taken = &mut batch.events.resources.get_or_insert_default().taken;
        let start = taken.len();
        taken.extend_from_slice(&chosen);
        let range = start..taken.len();
        batch.events[position]
            .extras
            .get_or_insert_default()
            .entry_moved = Some(range);
        for object in chosen {
            let event = match how {
                How::Sacrificed => ProposedEvent::Sacrifice { target: object },
                _ => self.zone_move_proposal(object, ZoneType::Exile, ZoneEntry::default()),
            };
            if let Some(node) = self.pending_event(ordinal, event) {
                batch.events.push(node);
            }
        }
    }

    /// CR 607.2a: link what an entry exiled to the permanent that arrived.
    fn link_entry_exiles(&mut self, batch: &EventBatch, results: &[EventResult]) {
        for (entering, arrival) in batch.events.iter().zip(results) {
            let Some(range) = &entering.extras().entry_moved else {
                continue;
            };
            let cards = &batch.events.taken()[range.clone()];
            let Some(source) = arrival
                .arrivals()
                .find(|&object| self.state.zones.zone_of(object) == Some(ZoneType::Battlefield))
            else {
                continue;
            };
            let ability_set = self.linked_to_printed(source).set;
            for (pending, result) in batch.events.iter().zip(results) {
                if !matches!(&pending.event, ProposedEvent::ZoneMove { object_id, .. } if cards.contains(object_id))
                {
                    continue;
                }
                for object in result.arrivals() {
                    if self.state.zones.zone_of(object) == Some(ZoneType::Exile) {
                        self.state.link_exile(
                            source,
                            ability_set,
                            object,
                            crate::flow::trigger::ExileReturn::Never,
                        );
                    }
                }
            }
        }
    }

    // Simultaneous entrants affect one another immediately (CR 603.6a, 611.3c).
    // Snapshot them against the same board before processing triggers.
    fn snapshot_batch_entries(&mut self, batch: &EventBatch, results: &[EventResult]) {
        let mut entries = Vec::new();
        for (pending, result) in batch.events.iter().zip(results) {
            if let ProposedEvent::ZoneMove {
                to: ZoneType::Battlefield,
                ..
            } = &pending.event
            {
                if result.committed {
                    entries.extend(
                        result
                            .arrivals()
                            .filter_map(|object| self.snapshot_current_permanent(object)),
                    );
                }
            }
        }
        if !entries.is_empty() {
            self.state.record_entry_characteristics(entries);
        }
    }

    /// CR 111.2: count each token that arrived from nowhere for its creator.
    /// Read at commit, so every member of one event is still "the first time".
    fn record_created_tokens(&mut self, batch: &EventBatch, results: &[EventResult]) {
        for (pending, result) in batch.events.iter().zip(results) {
            let ProposedEvent::ZoneMove {
                from: None, entry, ..
            } = &pending.event
            else {
                continue;
            };
            for object in result.arrivals() {
                if self.state.zones.zone_of(object) != Some(ZoneType::Battlefield)
                    || self.state[object].kind() != ObjectKind::Token
                {
                    continue;
                }
                let controller = self.entry_controller(object, entry);
                super::turn::saturating_bump(
                    &mut self
                        .state
                        .record_player(controller, PlayerHistoryFact::TokensCreated)
                        .tokens_created,
                    1,
                );
            }
        }
    }

    /// CR 508.4: a creation may already specify attacking before its
    /// individual entrants have chosen defenders.
    pub(crate) fn tokens_enter_attacking(
        &self,
        binding: &EventBinding,
        controller: PlayerId,
        entry: &ZoneEntry,
    ) -> bool {
        entry.attack_target.is_some()
            || (matches!(binding, EventBinding::Created { attacking: true })
                && self.state.combat.is_some()
                && controller == self.active_player())
    }

    fn plain_revealed_entry(&self, pending: &EventNode) -> Option<ObjectId> {
        let ProposedEvent::ZoneMove {
            object_id,
            from: Some(ZoneType::Library),
            to: ZoneType::Battlefield,
            entry,
        } = &pending.event
        else {
            return None;
        };
        let object = *object_id;
        if pending.suppressed
            || !pending.applied.is_empty()
            || pending.extras.is_some()
            || *entry
                != (ZoneEntry {
                    controller: entry.controller,
                    library_departure: LibraryDeparture::Inspected,
                    ..Default::default()
                })
            || !self.proposal_is_current(&pending.event)
        {
            return None;
        }
        let card = self.state.entry_object(object);
        (card.is_card()
            && card.copy().is_none()
            && card.form_faces().is_none()
            && card.statics.is_empty()
            && self
                .state
                .knowledge
                .library_top_exposure
                .as_ref()
                .is_some_and(|seats| seats[card.owner.0].instruction.contains(&object)))
        .then_some(object)
    }

    // CR 406.3, 708.5: hiding cards can only reduce the opponent's evidence
    // unless they can inspect an arrival or another rule changes visibility.
    // In a uniform batch the first departure then captures each owner's maximum.
    fn plain_face_down_moves(&self, batch: &EventBatch) -> bool {
        let ProposedEvent::ZoneMove {
            to: destination, ..
        } = &batch.events[0].event
        else {
            return false;
        };
        batch.events.iter().all(|pending| {
            let ProposedEvent::ZoneMove {
                object_id,
                from,
                to,
                entry,
            } = &pending.event
            else {
                return false;
            };
            if to != destination
                || !entry.is_face_down()
                || pending.suppressed
                || !pending.applied.is_empty()
                || entry.shuffle_library.is_some()
                || entry.entry_modifications.is_some()
                || entry.entry_copy
                || !self.state.zones.is_latest(*object_id)
            {
                return false;
            }
            let card = self.state.entry_object(*object_id);
            card.is_card()
                && match (from, to) {
                    (Some(ZoneType::Battlefield), ZoneType::Exile) => entry.face_down,
                    (Some(ZoneType::Exile), ZoneType::Battlefield) => {
                        entry.face.is_face_down()
                            && entry.controller.is_none_or(|holder| holder == card.owner)
                            && self.decision_controller(card.owner) == card.owner
                    }
                    _ => false,
                }
        }) && !self.may_change_visibility_during_moves()
    }

    // Check the same type invariant as EnteringPermanent::unmodified_types
    // before the first insertion invalidates the board. No member can add
    // a layer effect or change another member's type during commit.
    fn plain_attacking_tokens(&self, batch: &EventBatch) -> bool {
        if !matches!(batch.binding, EventBinding::Created { attacking: true })
            || batch.events.len() < 2
        {
            return false;
        }
        let mut definition = None;
        batch.events.iter().all(|pending| {
            let ProposedEvent::ZoneMove {
                object_id,
                from: None,
                to: ZoneType::Battlefield,
                entry,
            } = &pending.event
            else {
                return false;
            };
            if pending.suppressed
                || !pending.applied.is_empty()
                || entry.attack_target.is_none()
                || !self.state.zones.is_latest(*object_id)
                || *entry
                    != (ZoneEntry {
                        tapped: entry.tapped,
                        attack_target: entry.attack_target,
                        controller: entry.controller,
                        ..Default::default()
                    })
            {
                return false;
            }
            let token = self.state.entry_object(*object_id);
            token.kind() == ObjectKind::Token
                && token.definition_id == *definition.get_or_insert(token.definition_id)
                && token.copy().is_none()
                && token.form_faces().is_none()
                && token.statics.is_empty()
                && token.types.is_creature()
        }) && definition
            .and_then(|id| default_content_pack().row(id))
            .is_some_and(|row| row.kind == crate::cards::content_pack::DefinitionKind::Token)
            && !self.layer_board().has_layers_before_power
    }

    fn token_creation_room(&self, batch: &EventBatch, controller: PlayerId) -> usize {
        // Include phased-out tokens and entries awaiting the simultaneous
        // commit, even if a replacement choice resumed an earlier member.
        let queued = batch
            .events
            .iter()
            .filter_map(|pending| match &pending.event {
                ProposedEvent::ZoneMove {
                    object_id,
                    to: ZoneType::Battlefield,
                    entry,
                    ..
                } if self.entry_controller(*object_id, entry) == controller => Some(*object_id),
                _ => None,
            });
        let reserved = self
            .state
            .zones
            .battlefield_objects(controller)
            .iter()
            .copied()
            .chain(queued)
            .filter(|&id| self.state.entry_object(id).kind() == ObjectKind::Token)
            .take(TOKEN_CREATION_LIMIT)
            .count();
        TOKEN_CREATION_LIMIT - reserved
    }

    /// The physical tokens of a creation whose replacements have finished,
    /// allocated outside every zone, as entry proposals under its terms.
    fn allocate_tokens<'a>(
        &mut self,
        definitions: impl Iterator<Item = &'a TokenSource>,
        controller: PlayerId,
        entry: &ZoneEntry,
    ) -> Vec<ProposedEvent> {
        let mut entries = Vec::new();
        for definition in definitions {
            let object = match definition {
                TokenSource::Registered { key, base_pt } => {
                    self.prepare_token(key, controller, *base_pt)
                }
                TokenSource::Copy { values, exceptions } => {
                    Some(self.prepare_token_copy(values, controller, exceptions))
                }
            };
            if let Some(object) = object {
                entries.push(self.zone_move_proposal(object, ZoneType::Battlefield, entry.clone()));
            }
        }
        entries
    }

    fn entry_controller(&self, object: ObjectId, entry: &ZoneEntry) -> PlayerId {
        entry
            .controller
            .unwrap_or(self.state.entry_object(object).owner)
    }

    /// CR 508.4: a permanent put onto the battlefield attacking (a created
    /// token or a moved card) chooses its defender as it enters when multiple
    /// defenders are legal, and takes the sole defender otherwise. Returns the
    /// choosing player and the legal defenders of an entry still to choose.
    fn attacking_entry_defenders(
        &self,
        binding: &EventBinding,
        entering: &ProspectiveEntry<'_>,
    ) -> Option<(PlayerId, Vec<super::combat::AttackTarget>)> {
        let only = match binding {
            _ if entering.entry.enters_attacking => None,
            EventBinding::Created { attacking: true } => None,
            EventBinding::Moved {
                attacking: Some(AttackingDestination::AnyDefender),
                ..
            } => None,
            EventBinding::Moved {
                attacking: Some(AttackingDestination::Player(player)),
                ..
            } => Some(*player),
            _ => return None,
        };
        if entering.entry.attack_target.is_some() || self.state.combat.is_none() {
            return None;
        }
        // Only a creature enters attacking (CR 506.3, 508.4); a noncreature
        // is never asked what it attacks.
        if !entering.arrives_as_creature() {
            return None;
        }
        let player = self.entry_controller(entering.object, entering.entry);
        if player != self.active_player() {
            return None;
        }
        // CR 508.4: an effect naming the player attacks that player and
        // never a planeswalker or battle; if they are not defending, the
        // entrant is simply not attacking.
        let defenders = self.attack_targets(player).filter(|target| {
            only.is_none_or(|only| *target == super::combat::AttackTarget::Player(only))
        });
        let defenders: Vec<_> = defenders.collect();
        (!defenders.is_empty()).then_some((player, defenders))
    }

    /// CR 303.4f–g, 301.5c: an entering attachment chooses a legal host
    /// without targeting. Protection applies, hexproof and shroud do not.
    fn enter_attached_choice(&self, pending: &mut EventNode, defer: bool) -> Option<Decision> {
        let ProposedEvent::ZoneMove {
            object_id,
            to: ZoneType::Battlefield,
            ref entry,
            ..
        } = pending.event
        else {
            return None;
        };
        let face = self.battlefield_entry_face(object_id, entry)?;
        let aura = face.has_subtype("Aura");
        let constraint = entry.attach_choice.as_deref();
        if !aura {
            if constraint.is_none() || entry.attached_to.is_some() || !face.has_subtype("Equipment")
            {
                return None;
            }
            // CR 702.151a: only Reconfigure lets a creature Equipment attach.
            if face.types.is_creature()
                && !face
                    .statics
                    .iter()
                    .any(|a| matches!(a, StaticAbility::Reconfigure))
            {
                return None;
            }
        }
        let player = self.entry_controller(object_id, entry);
        let source = self.face_targeting_source(player, face);
        let enchant = face.enchant().filter(|_| !face.types.is_creature());
        let matches_clause = |id, clause| {
            self.permanent_matches_clause(id, clause, player, Asker::Source(object_id))
        };
        let legal_host = |id| {
            let eligible = if aura {
                enchant
                    .and_then(|spec| spec.permanent_clause())
                    .is_some_and(|clause| matches_clause(id, clause))
            } else {
                self.layer_view(id).is_creature()
            };
            eligible && !self.protected_from(id, &source)
        };
        if let Some(attachment) = entry.attached_to {
            // CR 303.4g: an Aura that can't enchant the stated object or
            // player stays where it is.
            let legal = enchant.is_some_and(|spec| match attachment {
                AttachmentTarget::Player(seat) => {
                    self.can_enchant_player(PlayerId(seat as usize), spec, &source)
                }
                AttachmentTarget::Permanent(host) => self
                    .lookup_current_permanent(host)
                    .ok()
                    .is_some_and(legal_host),
                AttachmentTarget::Card(card) => {
                    self.matches_graveyard_card(card, spec, player, Asker::Source(object_id))
                }
            });
            if !legal {
                pending.suppressed = true;
            }
            return None;
        }
        // A specified permanent clause rules out players and graveyard cards.
        let unrestricted = enchant.filter(|_| constraint.is_none());
        let seats = [self.active_player(), self.non_active_player()];
        let players = seats
            .into_iter()
            .filter(|&seat| {
                unrestricted.is_some_and(|spec| self.can_enchant_player(seat, spec, &source))
            })
            .map(Target::Player);
        let permanents = seats
            .into_iter()
            .flat_map(|seat| self.iter_battlefield_permanents(seat))
            .filter(|&id| {
                constraint.is_none_or(|clause| matches_clause(id, clause)) && legal_host(id)
            })
            .map(Target::Permanent);
        let cards = unrestricted
            .is_some_and(|spec| spec.accepts_zone(ZoneType::Graveyard))
            .then_some(seats)
            .into_iter()
            .flatten()
            .flat_map(|seat| {
                self.state
                    .zones
                    .zone_objects(ZoneType::Graveyard, seat)
                    .iter()
                    .copied()
            })
            .filter(|&card| {
                unrestricted.is_some_and(|spec| {
                    self.matches_graveyard_card(card, spec, player, Asker::Source(object_id))
                })
            })
            .map(Target::GraveyardCard);
        let mut hosts = players.chain(permanents).chain(cards);
        let Some(first) = hosts.next() else {
            // An Aura stays put. Equipment enters unattached.
            pending.suppressed |= aura;
            return None;
        };
        // Suppression (including the stack fallback) must happen this round.
        // Leave later lists empty until next_question selects the visible ones.
        let candidates = if defer {
            Vec::new()
        } else {
            std::iter::once(first).chain(hosts).collect()
        };
        Some(Decision::AttachOnEntry {
            player,
            aura: object_id,
            candidates,
        })
    }

    /// CR 616.1c: copy replacements take priority over other entry terms.
    /// An own replacement may ask which permanent to copy once selected.
    fn entry_copy_choices<'a>(
        &self,
        pending: &EventNode,
        candidates: &'a [ReplacementCandidate],
    ) -> Vec<(&'a ReplacementCandidate, Option<Vec<Target>>)> {
        let ProposedEvent::ZoneMove {
            object_id,
            to: ZoneType::Battlefield,
            entry,
            ..
        } = &pending.event
        else {
            return Vec::new();
        };
        candidates
            .iter()
            .filter(|candidate| {
                pending
                    .extras()
                    .selected_copy
                    .is_none_or(|id| id == candidate.identity)
            })
            .filter_map(|candidate| match candidate.effect.declared()? {
                ReplacementEffect::EntersAsCopy {
                    on: EntryCopyScope::This(clause),
                    ..
                } => {
                    let player = self.entry_controller(*object_id, entry);
                    let models = self.entry_clause_objects(clause, player, *object_id, entry);
                    (!models.is_empty()).then_some((candidate, Some(models)))
                }
                ReplacementEffect::EntersAsCopy {
                    on: EntryCopyScope::Matching { .. },
                    ..
                } => Some((candidate, None)),
                _ => None,
            })
            .collect()
    }

    /// A decline spends the offered replacement and preserves the current copy.
    pub(crate) fn choose_entry_copy(
        &mut self,
        batch: &mut EventBatch,
        replacement_index: usize,
        of: Option<Target>,
    ) {
        let pending = &mut batch.events[batch.cursor];
        if let Some(extras) = &mut pending.extras {
            extras.selected_copy = None;
        }
        let ProposedEvent::ZoneMove {
            object_id, entry, ..
        } = &pending.event
        else {
            unreachable!("entry copy decision belongs to a zone move");
        };
        let identity = self.own_entry_replacement_id(*object_id, replacement_index);
        pending.applied.push(identity);
        let Some(of) = of else { return };
        self.count_replacement(identity, &pending.event);
        let source = self.target_object(of).expect("offered model");
        let ReplacementEffect::EntersAsCopy {
            tapped,
            exceptions,
            additional_counters,
            copied_counters,
            then,
            ..
        } = self
            .battlefield_entry_face(*object_id, entry)
            .expect("offered entry has a permanent face")
            .replacement_effects[replacement_index]
            .clone()
        else {
            unreachable!("entry copy decision binds its replacement");
        };
        if !then.is_empty() && matches!(of, Target::GraveyardCard(_)) {
            pending.extras.get_or_insert_default().reflexive = Some(Box::new(ReflexiveTrigger {
                source: *object_id,
                controller: self.entry_controller(*object_id, entry),
                effects: then,
                context: Some(of),
                player: None,
                amount: 0,
            }));
        }
        self.apply_entry_copy(
            pending,
            source,
            tapped,
            &exceptions,
            additional_counters.as_ref(),
            copied_counters,
        );
    }

    /// Objects an as-enters instruction may name: battlefield permanents, and
    /// cards in the graveyards the clause names (CR 614.12a, 707.5), never the
    /// entering card itself.
    fn entry_clause_objects(
        &self,
        clause: &crate::state::ability::ObjectClause,
        player: PlayerId,
        entering: ObjectId,
        entry: &ZoneEntry,
    ) -> Vec<Target> {
        // The entry's frame carries what was spent to cast it (CR 601.2h).
        let frame = entry.replacement_frame(player, entering);
        let mut models: Vec<Target> = self
            .clause_permanents(clause, player, Asker::Frame(&frame))
            .into_iter()
            .map(Target::Permanent)
            .collect();
        if clause.accepts_zone(ZoneType::Graveyard) {
            for seat in [PlayerId(0), PlayerId(1)] {
                for &card in self
                    .state
                    .zones
                    .zone_objects(ZoneType::Graveyard, seat)
                    .iter()
                {
                    if card != entering
                        && clause.branches_in(ZoneType::Graveyard).any(|branch| {
                            branch.whose.matches(player, seat, || Some(seat))
                                && self.object_matches_predicate(
                                    card,
                                    &branch.predicate,
                                    Asker::Frame(&frame),
                                )
                        })
                    {
                        models.push(Target::GraveyardCard(card));
                    }
                }
            }
        }
        models
    }

    pub(super) fn coverage_entry_value(&mut self, event: &ProposedEvent) {
        if self.ability_coverage.is_none() {
            return;
        }
        let ProposedEvent::ZoneMove {
            object_id, entry, ..
        } = event
        else {
            return;
        };
        if let Some(index) = self
            .battlefield_entry_face(*object_id, entry)
            .and_then(|face| {
                face.replacement_effects
                    .iter()
                    .position(|effect| matches!(effect, ReplacementEffect::AsEntersChoose { .. }))
            })
        {
            self.count_replacement(self.own_entry_replacement_id(*object_id, index), event);
        }
    }

    fn own_entry_replacement_id(&self, object: ObjectId, index: usize) -> ReplacementId {
        ReplacementId {
            source: object,
            definition_index: index,
            static_ability: false,
            effect: None,
            copy_definition: Some(self.state.entry_object(object).definition_id),
        }
    }

    fn apply_entry_copy(
        &mut self,
        pending: &mut EventNode,
        source: ObjectId,
        tapped: bool,
        exceptions: &[crate::state::effect::CopyException],
        additional_counters: Option<&(CounterKind, EffectValue)>,
        copied_counters: bool,
    ) {
        let ProposedEvent::ZoneMove {
            object_id: object,
            entry,
            ..
        } = &mut pending.event
        else {
            unreachable!("copy replacement belongs to a zone move");
        };
        let pack = default_content_pack();
        // CR 122.6, 707.9e: the copied permanent's counters as they are now.
        let copied: Vec<(CounterKind, i32)> = if copied_counters {
            self.state
                .permanent_of(source)
                .and_then(|id| self.state.permanents[id].as_ref())
                .map(|permanent| {
                    CounterKind::ALL
                        .into_iter()
                        .map(|kind| (kind, permanent.counter_count(kind)))
                        .filter(|&(_, count)| count > 0)
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let source = self.copiable_values(source);
        let mut faces = pack.transforming_faces(self.state.entry_object(*object));
        if let Some(faces) = faces.as_mut() {
            if matches!(entry.face, EntryFace::Transformed | EntryFace::ModalBack) {
                faces.orientation = crate::state::game_object::Orientation::Back;
            }
        }
        self.state
            .entry_object_mut(*object)
            .become_copy_of_values(source, faces, exceptions);
        if !matches!(
            entry.face,
            EntryFace::FaceDown
                | EntryFace::Manifested
                | EntryFace::Cloaked
                | EntryFace::Melded { .. }
        ) {
            entry.face = EntryFace::Front;
        }
        entry.entry_copy = true;
        entry.tapped |= tapped;
        // CR 707.9e: a later copy supersedes the earlier copy's extra counters.
        let mut counters: Vec<(CounterKind, i32)> = copied;
        counters.extend(additional_counters.and_then(|(kind, value)| {
            let frame = entry.replacement_frame(self.entry_controller(*object, entry), *object);
            let asker = entry
                .chosen
                .as_ref()
                .map_or(Asker::Frame(&frame), |chosen| {
                    Asker::Entering(*object, chosen)
                });
            let count = self.effect_value_in(value, &frame, None, asker);
            (count > 0).then_some((*kind, count))
        }));
        if counters.is_empty() {
            if let Some(extras) = &mut pending.extras {
                extras.copy_counters = None;
            }
        } else {
            pending.extras.get_or_insert_default().copy_counters =
                Some(counters.into_boxed_slice());
        }
    }

    #[cfg(any(feature = "python", test))]
    pub(crate) fn entry_copy_replacement(
        &self,
        event: &ProposedEvent,
        index: usize,
    ) -> Option<&ReplacementEffect> {
        let entering = ProspectiveEntry::of(self, event)?;
        self.own_entry_replacements(&entering).get(index)
    }

    /// Own replacements of the face that would enter, as it would exist on
    /// the battlefield (CR 614.12): a static ability that removes its
    /// abilities (an ability loss, or a basic land type, CR 305.7), or the
    /// effect putting it there (CR 611.2e), leaves it none. Other permanents
    /// can still replace the same entry.
    fn own_entry_replacements(&self, entering: &ProspectiveEntry<'_>) -> &[ReplacementEffect] {
        let Some(face) = self.battlefield_entry_face(entering.object, entering.entry) else {
            return &[];
        };
        self.entry_replacements_for_face(entering, face)
    }

    fn entry_replacements_for_face<'a>(
        &self,
        entering: &ProspectiveEntry<'_>,
        face: &'a PrintedCharacteristics,
    ) -> &'a [ReplacementEffect] {
        if !face.replacement_effects.is_empty()
            && (self.layer_board().removes_abilities
                || !face.statics.is_empty()
                || entering.entry.entry_modifications.is_some())
            && entering
                .replacement_view()
                .is_some_and(|(_, view)| view.printed_replacements(face).is_empty())
        {
            return &[];
        }
        &face.replacement_effects
    }

    pub(crate) fn choose_replacement(
        &mut self,
        batch: &mut EventBatch,
        candidate: &ReplacementCandidate,
    ) {
        let pending = &mut batch.events[batch.cursor];
        if matches!(
            candidate.effect,
            CandidateEffect::Declared(ReplacementEffect::EntersAsCopy {
                on: EntryCopyScope::This(_),
                ..
            })
        ) {
            pending.extras.get_or_insert_default().selected_copy = Some(candidate.identity);
        } else {
            match self.apply_replacement::<std::convert::Infallible>(pending, candidate) {
                Rewrite::Suppress => pending.suppressed = true,
                Rewrite::Split { moved, destination } => {
                    let parent = batch.events.order[batch.cursor];
                    self.stage_redirect(&mut batch.events, parent, moved, destination);
                }
                Rewrite::Replace | Rewrite::Keep => {}
            }
        }
    }

    /// "You may": the offered replacement is spent without applying (CR 614.5).
    pub(crate) fn decline_replacement(
        &mut self,
        batch: &mut EventBatch,
        candidates: &[ReplacementCandidate],
    ) {
        let declined = candidates
            .iter()
            .filter(|candidate| candidate.is_optional());
        batch.events[batch.cursor]
            .applied
            .extend(declined.map(|candidate| candidate.identity));
    }

    fn affected_player(&self, event: &ProposedEvent) -> PlayerId {
        match event {
            ProposedEvent::Damage { target, .. } => self
                .damage_target_controller(*target)
                .expect("current target"),
            ProposedEvent::CreateTokens { controller, .. } => *controller,
            ProposedEvent::LifeChange { player, .. }
            | ProposedEvent::PlayerCounterChange { player, .. }
            | ProposedEvent::Draw { player, .. }
            | ProposedEvent::BeginTurn(NextTurn { player, .. })
            | ProposedEvent::Mill { player, .. } => *player,
            ProposedEvent::Connive { controller, .. }
            | ProposedEvent::Explore { controller, .. } => *controller,
            ProposedEvent::Destroy { target, .. }
            | ProposedEvent::Sacrifice { target }
            | ProposedEvent::CounterChange { target, .. } => {
                let id = self
                    .lookup_current_permanent(*target)
                    .expect("current object");
                self.state.permanents[id]
                    .as_ref()
                    .expect("permanent")
                    .controller
            }
            ProposedEvent::ZoneMove {
                object_id: object,
                to: ZoneType::Battlefield,
                entry,
                ..
            } => self.entry_controller(*object, entry),
            ProposedEvent::ZoneMove {
                object_id: object, ..
            } => self
                .state
                .permanent_of(*object)
                .and_then(|id| self.state.permanents[id].as_ref().map(|p| p.controller))
                .or_else(|| self.spell_on_stack(*object).map(|s| s.controller))
                .unwrap_or_else(|| self.state.entry_object(*object).owner),
        }
    }

    /// Execute an event whose caller requires an immediate result. Game
    /// operations that can ask a replacement question retain an EventBatch on
    /// their Frame; this entry point must never turn Pending into success.
    pub(crate) fn apply_immediate_event(
        &mut self,
        event: ProposedEvent,
    ) -> Result<bool, AgentError> {
        let batch = self.event_batch(EventBinding::None, [event]);
        Ok(self
            .complete_immediate_batch(batch)?
            .first()
            .is_some_and(|result| result.committed))
    }

    /// Commit `batch` and every consequence of it without a retained caller,
    /// returning the root's results.
    /// An optional entry copy is declined: no caller can ask for it.
    pub(crate) fn complete_immediate_batch(
        &mut self,
        mut batch: EventBatch,
    ) -> Result<EventResults, AgentError> {
        let mut watch = None;
        let (results, mut followups) = self.advance_immediate_batch(&mut batch)?;
        while !followups.is_empty() {
            let Some(mut next) = self.followup_batch(followups, &mut watch) else {
                break;
            };
            followups = self.advance_immediate_batch(&mut next)?.1;
        }
        Ok(results)
    }

    /// CR 104.4b: retaliation can create a fresh damage event without
    /// reaching another stack resolution. Include the pending events in
    /// the sample since the same board can lead to different damage.
    pub(super) fn followup_batch(
        &mut self,
        followups: Vec<ProposedEvent>,
        watch: &mut Option<MandatoryLoopWatch>,
    ) -> Option<EventBatch> {
        if !followups
            .iter()
            .any(|event| matches!(event, ProposedEvent::Damage { .. }))
        {
            *watch = None;
        } else if watch.get_or_insert_default().repeats(|| {
            let mut hasher = blake3::Hasher::new();
            hasher.update(&self.state.loop_fingerprint().to_le_bytes());
            hasher.update(&serde_json::to_vec(&followups).expect("followups serialize"));
            let digest = hasher.finalize();
            let mut fingerprint = [0; 8];
            fingerprint.copy_from_slice(&digest.as_bytes()[..8]);
            self.mandatory_loop_sample(u64::from_le_bytes(fingerprint))
        }) {
            self.finish_game(GameOutcome::Draw {
                mandatory_loop: true,
            });
            return None;
        }
        Some(self.event_batch(EventBinding::None, followups))
    }

    fn advance_immediate_batch(
        &mut self,
        batch: &mut EventBatch,
    ) -> Result<(EventResults, Vec<ProposedEvent>), AgentError> {
        loop {
            match self.advance_event_batch(batch, None)? {
                BatchProgress::Complete { results, followups } => return Ok((results, followups)),
                BatchProgress::Decision(decision) => match *decision {
                    Decision::EnterAsCopy {
                        replacement_index, ..
                    } => self.choose_entry_copy(batch, replacement_index, None),
                    Decision::OrderReplacement { candidates, .. }
                        if ReplacementCandidate::can_decline(&candidates) =>
                    {
                        self.decline_replacement(batch, &candidates)
                    }
                    _ => {
                        return Err(AgentError(
                            "event requiring a choice needs a retained caller".into(),
                        ))
                    }
                },
            }
        }
    }

    fn proposal_is_current(&self, event: &ProposedEvent) -> bool {
        match event {
            ProposedEvent::Damage {
                source,
                target,
                amount,
                ..
            } => {
                *amount > 0
                    && source.is_none_or(|source| self.damage_source_is_known(source))
                    && match target {
                        ProposedDamageTarget::Player(player) => {
                            self.state.players.get(player.0).is_some()
                        }
                        ProposedDamageTarget::Object(object) => {
                            self.lookup_current_permanent(*object).is_ok()
                        }
                    }
            }
            ProposedEvent::CreateTokens {
                controller, count, ..
            } => *count > 0 && self.state.players.get(controller.0).is_some(),
            ProposedEvent::PlayerCounterChange { player, delta, .. }
            | ProposedEvent::LifeChange { player, delta, .. } => {
                *delta != 0 && self.state.players.get(player.0).is_some()
            }
            ProposedEvent::Destroy { target, .. } => self.lookup_current_permanent(*target).is_ok(),
            // CR 101.2: a permanent that can't be sacrificed stays.
            ProposedEvent::Sacrifice { target } => self
                .lookup_current_permanent(*target)
                .is_ok_and(|id| self.can_be_sacrificed(id)),
            // CR 614.17c: a prohibited placement never happens, so nothing
            // is offered the chance to replace it.
            ProposedEvent::CounterChange { target, delta, .. } => self
                .lookup_current_permanent(*target)
                .is_ok_and(|id| *delta <= 0 || self.can_have_counters_put_on(id)),
            ProposedEvent::ZoneMove {
                object_id,
                from,
                to,
                entry,
            } => self
                .current_zone_move(*object_id, *from, *to, entry)
                .is_some(),
            ProposedEvent::Draw { player, .. } => self.state.players.get(player.0).is_some(),
            ProposedEvent::Connive { controller, .. }
            | ProposedEvent::Explore { controller, .. } => {
                self.state.players.get(controller.0).is_some()
            }
            ProposedEvent::BeginTurn(next) => self.state.turn.peek_next_turn() == *next,
            // CR 701.17b, 614.7: a player cannot mill an empty library.
            ProposedEvent::Mill { player, count } => {
                *count > 0
                    && self.state.players.get(player.0).is_some()
                    && self.library_from_top(*player).next().is_some()
            }
        }
    }

    fn current_zone_move(
        &self,
        object: ObjectId,
        from: Option<ZoneType>,
        to: ZoneType,
        entry: &ZoneEntry,
    ) -> Option<LatestAppearance> {
        if self.state.objects.get(object.slot()).is_none()
            || self.state.zones.zone_of(object) != from
            // CR 315.3
            || (from == Some(ZoneType::Command) && self.state[object].is_conspiracy_card())
            // CR 406.7: exiling an exiled object gives it a new appearance.
            || (from == Some(to)
                && to != ZoneType::Exile
                && !(to == ZoneType::Library && entry.shuffle_library.is_some()))
            || *entry != entry.for_zone(to)
        {
            return None;
        }
        let appearance = self.latest_appearance(object)?;
        (to != ZoneType::Battlefield || self.battlefield_entry_face(object, entry).is_some())
            .then_some(appearance)
    }

    /// A damage source is the current object, a departed one with last known
    /// information, or an earlier incarnation of a real card: a resolved
    /// spell is the source of the delayed triggers it created (CR 603.7d)
    /// though no battlefield record of it exists.
    fn damage_source_is_known(&self, source: ObjectId) -> bool {
        self.state.live(source).is_some()
            || self.object_lki(source).is_some()
            || self
                .state
                .zones
                .generation(source.slot())
                .is_some_and(|current| source.generation() < current)
    }

    /// Replacements on a discard from hand. Sampling asks this same question
    /// about a printing provisionally assigned to that hand (including a
    /// printing currently hidden under a manifest).
    fn hand_replacements(
        &self,
        object: ObjectId,
        discard: Option<DiscardCause>,
    ) -> Vec<ReplacementCandidate> {
        let face = &self.state[object];
        let mut out = Vec::new();
        for (index, effect) in face
            .retained_base()
            .1
            .replacement_effects
            .iter()
            .enumerate()
        {
            let applies = match effect {
                ReplacementEffect::GraveyardInstead {
                    what: GraveyardMover::This,
                    ..
                } => true,
                ReplacementEffect::DiscardedInstead {
                    by, yours: false, ..
                } => {
                    matches!(discard, Some(DiscardCause::Effect { controller, .. }) if by.includes(face.owner, controller))
                }
                _ => false,
            };
            if applies {
                out.push(ReplacementCandidate::printed(object, index, effect.clone()));
            }
        }
        out.extend(self.replacements_with_players(
            self.functioning_replacements(None),
            [PlayerId(0), PlayerId(1)],
            &[],
            self.graveyard_replacement_matcher(object, true),
        ));
        if let Some(DiscardCause::Effect {
            controller: causer, ..
        }) = discard
        {
            let discarder = face.owner;
            out.extend(
                self.matching_replacements(None, move |_, controller, effect| {
                    matches!(effect, ReplacementEffect::DiscardedInstead { by, yours: true, .. }
                    if controller == discarder && by.includes(discarder, causer))
                }),
            );
        }
        out
    }

    /// CR 614.1, 616.1: start with the proposed destination. An effect on
    /// the departing object competes with printed battlefield replacements.
    fn departure_replacements<'a, I: Iterator<Item = ReplacementSource<'a>> + 'a>(
        &'a self,
        object: ObjectId,
        from: Option<ZoneType>,
        to: ZoneType,
        entry: &ZoneEntry,
        sources: impl Fn() -> I,
    ) -> Vec<ReplacementCandidate> {
        let mut out = Vec::new();
        let graveyard = to == ZoneType::Graveyard;
        if graveyard && from == Some(ZoneType::Hand) {
            return self.hand_replacements(object, entry.discard);
        }
        if graveyard && from == Some(ZoneType::Battlefield) {
            let Ok(id) = self.lookup_current_permanent(object) else {
                return Vec::new();
            };
            let Some(permanent) = &self.state.permanents[id] else {
                return Vec::new();
            };
            out.extend(self.replacements_with_players(
                sources(),
                [PlayerId(0), PlayerId(1)],
                &[],
                move |source, controller, effect| {
                    matches!(effect, ReplacementEffect::ExileIfWouldDie { whose, predicate, damaged_by, .. }
                    if whose.matches(controller, permanent.controller, || Some(self.state[object].owner))
                        && (damaged_by.is_any()
                            || self.state.turn.damage_controllers().iter().any(|&(by, hit)| {
                                hit == object && damaged_by.includes(controller, by)
                            }))
                        && self.permanent_matches_predicate(id, predicate, Asker::Source(source)))
                },
            ));
        }
        let face = self.state.entry_object(object);
        let exile = ReplacementEffect::ExileInstead;
        if from == Some(ZoneType::Stack) {
            let spell = self.spell_on_stack(object);
            if graveyard && entry.resolving_adventure.is_some() {
                out.push(ReplacementCandidate::adventure_exile(
                    object,
                    &face.replacement_effects,
                ));
            }
            // CR 702.27a applies only to the graveyard move as the spell resolves.
            if graveyard
                && entry.resolved_spell
                && spell.is_some_and(|s| s.announced_costs.was_buyback_paid())
            {
                out.push(ReplacementCandidate::declared(
                    object,
                    face.replacement_effects.len() + 4,
                    CandidateEffect::BuybackHand,
                    false,
                ));
            }
            if graveyard && entry.rebound == Some(Rebound::Resolving) {
                out.push(ReplacementCandidate::rebound_exile(
                    object,
                    &face.replacement_effects,
                ));
            }
            use crate::state::permission::LeaveStack;
            if graveyard
                && spell
                    .is_some_and(|s| s.leave_stack == LeaveStack::BottomOfLibraryInsteadOfGraveyard)
            {
                out.push(ReplacementCandidate::rule(
                    object,
                    &face.replacement_effects,
                    1,
                    ReplacementEffect::GraveyardInstead {
                        what: GraveyardMover::This,
                        to: ReplacementZone::OwnerLibrary {
                            end: Some(LibraryEnd::Bottom),
                            reveal: false,
                        },
                        counter: None,
                        linked: false,
                    },
                ));
            }
            if spell.is_some_and(|s| {
                s.leave_stack == LeaveStack::Exile
                    || graveyard && s.leave_stack == LeaveStack::ExileInsteadOfGraveyard
            }) {
                out.push(ReplacementCandidate::rule(
                    object,
                    &face.replacement_effects,
                    1,
                    exile.clone(),
                ));
            }
            if graveyard && entry.resolved_spell && self.state.effects.has_replacement() {
                out.extend(self.state.effects.on(object).filter_map(|record| {
                    match &record.modification {
                        Modification::Replacement(effect)
                            if matches!(
                                **effect,
                                ReplacementEffect::ExileOnResolve { yours, .. }
                                    if !yours || self.state[object].owner == record.controller
                            ) =>
                        {
                            Some(ReplacementCandidate::effect_replacement(
                                record.source_object.unwrap_or(object),
                                record,
                                record.controller,
                                (**effect).clone(),
                            ))
                        }
                        _ => None,
                    }
                }));
            }
        }
        if let Some(id) = self.state.permanent_of(object) {
            if graveyard
                && self.state.permanents[id]
                    .as_ref()
                    .unwrap()
                    .counter_count(CounterKind::Finality)
                    > 0
            {
                out.push(ReplacementCandidate::rule(
                    object,
                    &self.copiable_printed(object).replacement_effects,
                    0,
                    exile.clone(),
                ));
            }
            for record in self
                .effects_on(id)
                .filter(|r| matches!(&r.modification, Modification::Replacement(e) if **e == exile))
            {
                out.push(ReplacementCandidate::effect_replacement(
                    object,
                    record,
                    record.controller,
                    exile.clone(),
                ));
            }
        }
        if !graveyard {
            return out;
        }
        let applies = self.graveyard_replacement_matcher(object, false);
        if self.state.effects.has_replacement() {
            let controller = self.source_controller(object).unwrap_or(face.owner);
            out.extend(matching_records(
                self,
                self.state.effects.on(object),
                |_| Some((object, controller)),
                &applies,
            ));
        }
        // An object's own text can function outside the battlefield. On the
        // battlefield both scopes read the active face and ability layer.
        if from != Some(ZoneType::Battlefield) && !self.is_face_down_in_exile(object) {
            for (index, effect) in face.replacement_effects.iter().enumerate() {
                if matches!(
                    effect,
                    ReplacementEffect::GraveyardInstead {
                        what: GraveyardMover::This,
                        ..
                    }
                ) {
                    out.push(ReplacementCandidate::printed(object, index, effect.clone()));
                }
            }
        }
        out.extend(self.replacements_with_players(
            sources(),
            [PlayerId(0), PlayerId(1)],
            &[],
            applies,
        ));
        out
    }

    fn matching_replacements<'a>(
        &'a self,
        controller: Option<PlayerId>,
        applies: impl Fn(ObjectId, PlayerId, &ReplacementEffect) -> bool + 'a,
    ) -> impl Iterator<Item = ReplacementCandidate> + 'a {
        matching_sources(self.functioning_replacements(controller), applies)
    }

    /// How many cards each instructed player draws after the replacements of
    /// the whole instruction (CR 121.2a), with the replacements that applied.
    /// Every `ModifyDraw` adds a fixed number, so their order cannot matter
    /// and nobody is asked. `already` replaced an event this instruction
    /// descends from (CR 614.5).
    pub(super) fn instructed_draws(
        &self,
        instruction: impl IntoIterator<Item = (PlayerId, usize)>,
        already: &[ReplacementId],
    ) -> (VecDeque<(PlayerId, usize)>, Vec<(PlayerId, ReplacementId)>) {
        let mut owed = VecDeque::new();
        let mut applied = Vec::new();
        for (player, mut count) in instruction {
            // "Would draw one or more cards": nothing to replace otherwise.
            if count > 0 {
                for (source, controller, index, effect) in self.functioning_replacements(None) {
                    let ReplacementEffect::ModifyDraw { who, additional } = effect else {
                        continue;
                    };
                    let identity =
                        ReplacementCandidate::printed(source, index, effect.clone()).identity;
                    if who.includes(controller, player) && !already.contains(&identity) {
                        count += additional;
                        applied.push((player, identity));
                    }
                }
            }
            owed.push_back((player, count));
        }
        (owed, applied)
    }

    /// Whether `player` skips `what` (CR 614.10): the starting player's first
    /// draw step (CR 103.8a), a printed replacement, or a record on a player.
    pub(super) fn skips(&self, player: PlayerId, what: Skipped) -> bool {
        if what == Skipped::Step(TurnStep::Draw)
            && self.state.turn.turn_number == 1
            && player == self.active_player()
        {
            return true;
        }
        self.has_printed_skip_replacement()
            && self
                .matching_replacements(None, |_, you, effect| effect.skips(you, player, what))
                .next()
                .is_some()
            || self.state.effects.has_replacement() && self.record_skips(player, what)
    }

    fn graveyard_replacement_matcher(
        &self,
        object: ObjectId,
        in_hand: bool,
    ) -> impl Fn(ObjectId, PlayerId, &ReplacementEffect) -> bool + Copy + '_ {
        let face = self.state.entry_object(object);
        // CR 108.4a: a card with no controller (hand, library) is asked
        // about its owner.
        let mover_controller = self
            .lookup_current_permanent(object)
            .ok()
            .and_then(|id| self.state.permanents[id].as_ref().map(|p| p.controller))
            .or_else(|| self.spell_controller(object))
            .unwrap_or(face.owner);
        move |source, controller, effect| match effect {
            ReplacementEffect::GraveyardInstead {
                what: GraveyardMover::This,
                ..
            } => !in_hand && source == object,
            ReplacementEffect::GraveyardInstead {
                what: GraveyardMover::ThisPermanent,
                ..
            } => !in_hand && source == object && self.state.permanent_of(object).is_some(),
            ReplacementEffect::GraveyardInstead {
                what:
                    GraveyardMover::Matching {
                        whose,
                        predicate,
                        include_tokens,
                    },
                ..
            } => {
                (face.is_card() || (*include_tokens && face.kind() == ObjectKind::Token))
                    && whose.matches(controller, mover_controller, || Some(face.owner))
                    && if in_hand {
                        self.printing_matches_predicate(object, predicate, Asker::Source(source))
                    } else if self.is_face_down_in_exile(object) {
                        // CR 406.3: still a card, but its printing has no bearing on the move.
                        predicate.is_default()
                    } else {
                        self.object_matches_predicate(object, predicate, Asker::Source(source))
                    }
            }
            _ => false,
        }
    }

    pub(super) fn draw_replacements(
        &self,
        player: PlayerId,
    ) -> impl Iterator<Item = ReplacementCandidate> + '_ {
        // "Except the first one you draw in each of your draw steps."
        let first_in_draw_step = self.state.turn.first_draw_in_draw_step(player);
        let declared = self.matching_replacements(None, move |_, controller, effect| {
            matches!(effect, ReplacementEffect::DrawInstead {
                who,
                except_first_in_draw_step,
                ..
            } if who.includes(controller, player)
                && !(*except_first_in_draw_step && first_in_draw_step))
        });
        declared.chain(self.dredge_replacements(player))
    }

    /// CR 702.52a-b: each dredge card in the drawing player's graveyard, while
    /// their library holds at least that many cards.
    fn dredge_replacements(&self, player: PlayerId) -> Vec<ReplacementCandidate> {
        let library = self.state.zones.size(ZoneType::Library, player);
        self.state
            .zones
            .zone_objects(ZoneType::Graveyard, player)
            .card_objects(&self.state.objects)
            .filter_map(|(object, _)| {
                let face = self.state[object].retained_base().1;
                let (slot, n) = face
                    .statics
                    .iter()
                    .enumerate()
                    .find_map(|(slot, ability)| match ability {
                        StaticAbility::Dredge(n) => Some((slot, *n)),
                        _ => None,
                    })?;
                (library >= usize::from(n)).then(|| {
                    let mut candidate = ReplacementCandidate::declared(
                        object,
                        slot,
                        CandidateEffect::Dredge(n),
                        false,
                    );
                    candidate.identity.static_ability = true;
                    candidate
                })
            })
            .collect()
    }

    fn replacements_with_players<'a, const N: usize>(
        &'a self,
        sources: impl Iterator<Item = ReplacementSource<'a>> + 'a,
        players: [PlayerId; N],
        applied: &'a [ReplacementId],
        applies: impl Fn(ObjectId, PlayerId, &ReplacementEffect) -> bool + Copy + 'a,
    ) -> impl Iterator<Item = ReplacementCandidate> + 'a {
        let records = self.state.effects.has_replacement().then(|| {
            players.into_iter().flat_map(move |player| {
                matching_records(
                    self,
                    self.player_effects(player),
                    move |record| {
                        // CR 614.5: skip spent effects before matching and cloning.
                        // Multiple activations of one source have distinct timestamps.
                        let source = record.source_object?;
                        (!applied.contains(&ReplacementId::continuous(source, record)))
                            .then_some((source, player))
                    },
                    applies,
                )
            })
        });
        matching_sources(sources, applies).chain(records.into_iter().flatten())
    }

    fn turn_skip_replacements(&self, next: NextTurn) -> Candidates {
        self.replacements_with_players(
            self.functioning_replacements(None),
            [PlayerId(0), PlayerId(1)],
            &[],
            |_, you, effect| next.skipped_by(you, effect),
        )
        .collect()
    }

    fn collect_replacements(
        &self,
        event: &ProposedEvent,
        entering: Option<&ProspectiveEntry<'_>>,
        applied: Option<&[ReplacementId]>,
    ) -> Candidates {
        match event {
            ProposedEvent::ZoneMove {
                object_id,
                from,
                to,
                entry,
            } => self.zone_move_replacements(*object_id, *from, *to, entry, entering).into(),
            ProposedEvent::Destroy {
                target,
                cause,
                cant_regenerate,
            } => self.destruction_replacements(*target, *cause, *cant_regenerate),
            ProposedEvent::LifeChange { player, delta, .. }
                if *delta > 0 && self.can_gain_life(*player) =>
            {
                self.matching_replacements(None, |_, controller, effect| {
                    matches!(effect, ReplacementEffect::ModifyLifeGain { who, .. }
                        if who.includes(controller, *player))
                })
                .collect()
            }
            ProposedEvent::LifeChange { player, delta, cause }
                if *delta < 0 && !self.life_total_cant_change(*player) =>
            {
                let mut candidates: Candidates = self.replacements_with_players(
                    self.functioning_replacements(None), [*player], applied.unwrap_or_default(),
                    |_, controller, effect| matches!(effect, ReplacementEffect::ModifyLifeLoss { who, .. }
                        if who.includes(controller, *player))
                ).collect();
                let life = self.state.players[player.0].life;
                if *cause == LifeChangeCause::Damage && life >= 1 && life.saturating_add(*delta) < 1 {
                    self.add_player_replacements(
                        &mut candidates, *player, None,
                        |m| matches!(m, Modification::DamageLifeFloor),
                        || CandidateEffect::DamageLifeFloor,
                    );
                }
                candidates
            }
            ProposedEvent::BeginTurn(next) => self.turn_skip_replacements(*next),
            ProposedEvent::Mill { player, count } if *count > 0 => self
                .matching_replacements(None, |_, controller, effect| {
                    matches!(effect, ReplacementEffect::ModifyMill { who, .. }
                        if who.includes(controller, *player))
                })
                .collect(),
            ProposedEvent::CreateTokens {
                controller,
                count,
                definition,
                added,
                ..
            } if *count > 0 => {
                let applies = |source, you, effect: &ReplacementEffect| {
                    let predicate = match effect {
                        ReplacementEffect::MultiplyTokens { controlled_by, predicate, .. }
                            if controlled_by.includes(you, *controller) => predicate,
                        _ if you != *controller => return false,
                        ReplacementEffect::ReplaceTokenCreation {
                            with: TokenReplacement::CopyOfAttached,
                            ..
                        } if self.attached_host(source).is_none() => return false,
                        ReplacementEffect::AddTokens { predicate, .. }
                        | ReplacementEffect::ReplaceTokenCreation { predicate, .. } => predicate,
                        _ => return false,
                    };
                    predicate.is_default() || self.with_predicate_source(Asker::Source(source), predicate, |source| {
                        definition.matches(predicate, source)
                            || added.as_deref().into_iter().flatten().any(|(extra, n)| {
                                (*n > 0 || !matches!(effect, ReplacementEffect::MultiplyTokens { .. }))
                                    && extra.matches(predicate, source)
                            })
                    })
                };
                self.replacements_with_players(
                    self.functioning_replacements(None),
                    [*controller],
                    &[],
                    applies,
                )
                .collect()
            }
            // CR 120.8. Zero damage never reaches a replacement or spends a shield.
            ProposedEvent::Damage {
                source,
                target,
                combat,
                amount,
                cant_be_prevented,
            } if *amount > 0 => self.damage_replacements(
                *source,
                *target,
                *combat,
                *cant_be_prevented,
                *amount,
                applied,
            ),
            ProposedEvent::CounterChange {
                target,
                kind,
                provenance,
                delta,
                by,
            } if *delta > 0 => {
                let Ok(id) = self.lookup_current_permanent(*target) else {
                    return Candidates::new();
                };
                let controller = self.state.permanents[id]
                    .as_ref()
                    .expect("current target")
                    .controller;
                self.counter_replacements(
                    controller,
                    provenance.is_effect(),
                    *by,
                    applied.unwrap_or_default(),
                    |source, affected, predicate| {
                        affected.is_none_or(|k| k == *kind)
                            && self.permanent_matches_predicate(
                                id,
                                predicate,
                                Asker::Source(source),
                            )
                    },
                )
                .collect()
            }
            ProposedEvent::PlayerCounterChange {
                player,
                kind,
                delta,
                by,
            } if *delta > 0 => {
                let (player, kind, by) = (*player, *kind, *by);
                let matches = move |_: ObjectId, you: PlayerId, effect: &ReplacementEffect| {
                    matches!(effect, ReplacementEffect::ModifyCounters { controlled_by, kind: affected, who, players: true, .. }
                        if controlled_by.includes(you, player)
                            && affected.is_none_or(|k| k == kind)
                            && (who.is_any() || by.is_some_and(|by| who.includes(you, by))))
                };
                self.replacements_with_players(self.functioning_replacements(None), [player], &[], matches)
                    .collect()
            }
            ProposedEvent::Draw { player, .. } => self.draw_replacements(*player).collect(),
            ProposedEvent::Connive {
                conniver,
                controller, ..
            } => self
                .matching_replacements(None, |source, source_controller, effect| {
                    matches!(effect, ReplacementEffect::ConniveInstead {
                        whose,
                        predicate,
                        ..
                    } if whose.matches(source_controller, *controller, || self.object_owner(*conniver))
                        && self.recorded_object_matches_predicate(
                            *conniver,
                            predicate,
                            Asker::Source(source),
                        ))
                })
                .collect(),
            ProposedEvent::Explore {
                explorer,
                controller,
            } => self
                .matching_replacements(None, |source, source_controller, effect| {
                    matches!(effect, ReplacementEffect::ExploreInstead {
                        whose,
                        predicate,
                        ..
                    } if whose.matches(source_controller, *controller, || self.object_owner(*explorer))
                        && self.recorded_object_matches_predicate(
                            *explorer,
                            predicate,
                            Asker::Source(source),
                        ))
                })
                .collect(),
            _ => Candidates::new(),
        }
    }

    /// Whether moving `object` from `from` to the graveyard of `player`
    /// leaves a card there with no replacement to apply (CR 614.1). A token
    /// is never such a card: it can't move from the graveyard (CR 111.8).
    pub(crate) fn joins_graveyard_unreplaced(
        &self,
        player: PlayerId,
        object: ObjectId,
        from: ZoneType,
    ) -> bool {
        self.card_arrives_in_graveyard(player, object, from, || self.functioning_replacements(None))
    }

    fn card_arrives_in_graveyard<'a, I: Iterator<Item = ReplacementSource<'a>> + 'a>(
        &'a self,
        player: PlayerId,
        object: ObjectId,
        from: ZoneType,
        sources: impl Fn() -> I,
    ) -> bool {
        self.state[object].owner == player
            && self.state.card_of(object).is_some()
            && self
                .departure_replacements(
                    object,
                    Some(from),
                    ZoneType::Graveyard,
                    &Default::default(),
                    sources,
                )
                .is_empty()
    }

    /// All candidates in one sacrifice decision see the same functioning
    /// sources. Each permanent still checks its own predicates and redirects.
    pub(super) fn sacrifice_feeds_graveyard(
        &self,
        player: PlayerId,
    ) -> impl Fn(PermanentId) -> bool + '_ {
        let sources = LazyCell::new(|| self.functioning_replacements(None).collect::<Vec<_>>());
        move |id| {
            self.permanent_object(id).is_some_and(|object| {
                self.card_arrives_in_graveyard(player, object, ZoneType::Battlefield, || {
                    sources.iter().copied()
                })
            })
        }
    }

    fn zone_move_replacements(
        &self,
        object: ObjectId,
        from: Option<ZoneType>,
        to: ZoneType,
        entry: &ZoneEntry,
        entering: Option<&ProspectiveEntry<'_>>,
    ) -> Vec<ReplacementCandidate> {
        let mut candidates = entering.map_or_else(Vec::new, |entering| {
            self.battlefield_entry_replacements(entering)
        });
        if to != ZoneType::Exile {
            candidates.extend(self.departure_replacements(object, from, to, entry, || {
                self.functioning_replacements(None)
            }));
        }
        // CR 702.35a, 616.1f. Madness replaces only the graveyard move
        // of a discard, even when another replacement preserves the discard.
        if to == ZoneType::Graveyard && from == Some(ZoneType::Hand) && entry.discard.is_some() {
            let face = self.state[object].retained_base().1;
            if face.madness_cost().is_some() {
                candidates.push(ReplacementCandidate::declared(
                    object,
                    face.replacement_effects.len() + 3,
                    CandidateEffect::MadnessExile,
                    false,
                ));
            }
        }
        // An earlier entry replacement may supply the first counters. Entry
        // counters, including intrinsic loyalty, are placed by effects (CR 614.16).
        if let Some(entering) = entering.filter(|_| !entry.counters.is_empty()) {
            candidates.extend(self.counter_replacements(
                self.entry_controller(object, entry),
                true,
                Some(self.entry_controller(object, entry)),
                &[],
                |source, affected, predicate| {
                    entry
                        .counters
                        .iter()
                        .any(|(kind, count)| count > 0 && affected.is_none_or(|k| k == kind))
                        && entering.matches(predicate, source)
                },
            ));
        }
        candidates
    }

    /// Counter replacements (CR 614.16) on a permanent `controller`
    /// controls: printed ones, and those an effect gave that player.
    fn counter_replacements<'a>(
        &'a self,
        controller: PlayerId,
        from_effect: bool,
        by: Option<PlayerId>,
        applied: &'a [ReplacementId],
        applies: impl Fn(ObjectId, Option<CounterKind>, &crate::state::predicate::CardPredicate) -> bool
            + Copy
            + 'a,
    ) -> impl Iterator<Item = ReplacementCandidate> + 'a {
        let matches = move |source: ObjectId, you: PlayerId, effect: &ReplacementEffect| {
            matches!(effect, ReplacementEffect::ModifyCounters { controlled_by, kind, predicate, effects_only, who, .. }
                if controlled_by.includes(you, controller)
                    && (!effects_only || from_effect)
                    && (who.is_any() || by.is_some_and(|by| who.includes(you, by)))
                    && applies(source, *kind, predicate))
        };
        self.replacements_with_players(
            self.functioning_replacements(None),
            [controller],
            applied,
            matches,
        )
    }

    fn damage_replacements(
        &self,
        damage_source: Option<ObjectId>,
        target: ProposedDamageTarget,
        combat: bool,
        cant_be_prevented: bool,
        amount: i32,
        applied: Option<&[ReplacementId]>,
    ) -> Candidates {
        let mut candidates =
            self.damage_replacement_candidates(damage_source, target, combat, amount, applied);
        let preventable = LazyCell::new(|| {
            !cant_be_prevented && self.damage_can_be_prevented(damage_source, combat)
        });
        candidates.retain(|candidate| {
            candidate
                .damage_transform()
                .is_none_or(|transform| transform.applies_when_unpreventable() || *preventable)
        });
        candidates
    }

    fn damage_matcher(
        &self,
        damage_source: Option<ObjectId>,
        target: ProposedDamageTarget,
        combat: bool,
        amount: i32,
        affected_controller: PlayerId,
    ) -> impl Fn(bool, ObjectId, PlayerId, PlayerId, &ReplacementEffect) -> bool + '_ {
        // A record attached to the damaged player is "this" recipient too
        // (CR 615.7, Bandage). `creator` is who "you" names for the damage
        // source ("a source you control"); `controller` stays the affected
        // player's seat for the recipient.
        move |attached_player: bool,
              source,
              controller,
              creator: PlayerId,
              effect: &ReplacementEffect| {
            let ReplacementEffect::ModifyDamage {
                source: dealer,
                recipient,
                kind,
                transform,
            } = effect
            else {
                return false;
            };
            kind.includes(combat)
                && self.damage_transform_applies(transform, source, controller, target, amount)
                && self.damage_source_matches(dealer, creator, source, damage_source)
                && (self.damage_recipient_matches(
                    recipient,
                    controller,
                    source,
                    target,
                    affected_controller,
                ) || (attached_player
                    && matches!(recipient, DamageRecipient::This)
                    && matches!(target, ProposedDamageTarget::Player(_))))
        }
    }

    fn damage_replacement_candidates(
        &self,
        damage_source: Option<ObjectId>,
        target: ProposedDamageTarget,
        combat: bool,
        amount: i32,
        applied: Option<&[ReplacementId]>,
    ) -> Candidates {
        let Some(affected_controller) = self.damage_target_controller(target) else {
            return Candidates::new();
        };
        let applies_to =
            self.damage_matcher(damage_source, target, combat, amount, affected_controller);
        let applies = |source, controller, effect: &ReplacementEffect| {
            applies_to(false, source, controller, controller, effect)
        };
        let mut out: Candidates = self.matching_replacements(None, &applies).collect();
        let damaged_object = match target {
            ProposedDamageTarget::Object(object) => Some(object),
            ProposedDamageTarget::Player(_) => None,
        };
        let has_records = self.state.effects.has_replacement();
        if has_records {
            if let Some(dealer) = damage_source {
                out.extend(matching_records(
                    self,
                    self.state.effects.on(dealer),
                    |record| {
                        Some((
                            dealer,
                            self.source_controller(dealer).unwrap_or(record.controller),
                        ))
                    },
                    &applies,
                ));
            }
            // PreventAll ends the event even in a mixed pool. Once a live
            // round has an unused shield, later shields need no matching.
            // Audit rounds still enumerate every matching identity.
            let mut kept_shield = applied.is_some_and(|used| {
                out.iter().any(|candidate| {
                    matches!(
                        candidate.damage_transform(),
                        Some(DamageTransform::PreventAll)
                    ) && !used.contains(&candidate.identity)
                })
            });
            // Only fold live, pure redirection pools. A source-relative
            // redirect elsewhere in the pool can make order matter (CR 616).
            let out_was_empty = out.is_empty();
            let fold_redirects = LazyCell::new(|| {
                applied.is_some() && out_was_empty
                    && damaged_object.is_none_or(|id| self.state.effects.on_count(id) == 0)
                    && self.player_effects(affected_controller).all(|r| {
                        matches!(&r.modification, Modification::Replacement(e) if e.redirection().is_some())
                    })
            });
            let mut last_redirect: Option<&ContinuousEffect> = None;
            for record in self.player_effects(affected_controller) {
                let Modification::Replacement(effect) = &record.modification else {
                    continue;
                };
                let shield = matches!(
                    &**effect,
                    ReplacementEffect::ModifyDamage {
                        transform: DamageTransform::PreventAll,
                        ..
                    }
                );
                if shield && kept_shield {
                    continue;
                }
                let Some(source) = record.source_object.or(damaged_object).or(damage_source) else {
                    continue;
                };
                if last_redirect.is_some_and(|last| last.modification == record.modification) {
                    continue;
                }
                if !applies_to(true, source, affected_controller, record.controller, effect) {
                    continue;
                }
                if let Some(used) = applied.filter(|_| shield) {
                    if used
                        .iter()
                        .any(|id| id.source == source && id.effect == Some(record.timestamp))
                    {
                        continue;
                    }
                    kept_shield = true;
                }
                // A different spell object cannot affect these predicates.
                last_redirect = (matches!(&**effect, ReplacementEffect::ModifyDamage {
                    source: DamageSource::Exact(_),
                    recipient: DamageRecipient::Matching { another: false, permanents, .. },
                    transform: DamageTransform::RedirectNext { .. },
                    ..
                } if permanents.as_deref().is_none_or(CardPredicate::is_default))
                    && *fold_redirects
                    && !applied.is_some_and(|used| {
                        used.iter()
                            .any(|id| id.source == source && id.effect == Some(record.timestamp))
                    }))
                .then_some(record);
                out.push(ReplacementCandidate::effect_replacement(
                    source,
                    record,
                    affected_controller,
                    (**effect).clone(),
                ));
            }
        }
        let Some(object) = damaged_object else {
            self.add_player_protection(&mut out, affected_controller, damage_source);
            return out;
        };
        let id = self.state.permanent_of(object).expect("live damage target");
        let view = self.layer_view(id);
        let targeting_source = LazyCell::new(|| {
            let source = damage_source?;
            Some(self.targeting_source(self.source_controller(source)?, source))
        });
        let protected = self.state.permanents[id]
            .as_ref()
            .expect("live damage target")
            .controller;
        for (index, ability) in view.static_abilities.iter().enumerate() {
            if targeting_source
                .as_ref()
                .is_some_and(|source| source.is_warded_off_by(ability, protected))
            {
                out.push(ReplacementCandidate::from_static(
                    object,
                    index,
                    prevent_all_damage(),
                ));
            }
        }
        if self.state.permanents[id]
            .as_ref()
            .is_some_and(|permanent| permanent.counter_count(CounterKind::Shield) > 0)
        {
            out.push(ReplacementCandidate::rule(
                object,
                &self.copiable_printed(object).replacement_effects,
                0,
                ReplacementEffect::ModifyDamage {
                    source: DamageSource::any(),
                    recipient: DamageRecipient::This,
                    kind: DamageKind::Any,
                    transform: DamageTransform::PreventAndRemoveCounters {
                        kind: CounterKind::Shield,
                        then: Vec::new(),
                    },
                },
            ));
        }
        if has_records && damaged_object != damage_source {
            // Preserve raw rounds for conformance and mixed pools for CR
            // 616 ordering. With only exact shields, identical records have
            // the same applicability. Keep the first unused identity before
            // validating destinations or cloning the declared effects.
            let records = self.state.effects.on(object);
            let frame = |_: &ContinuousEffect| Some((object, affected_controller));
            let mut count = 0;
            let mut runs = 0;
            let mut previous = None;
            if let Some(applied) = applied.filter(|_| {
                out.is_empty()
                    && self.state.effects.on_count(object) > 1
                    && self.state.effects.on(object).all(|record| {
                        let Modification::Replacement(effect) = &record.modification else {
                            return false;
                        };
                        if effect.redirection().is_none() {
                            return false;
                        }
                        count += 1;
                        runs += usize::from(previous != Some(effect));
                        previous = Some(effect);
                        true
                    })
            }) {
                out.reserve_exact(runs);
                if runs == count {
                    out.extend(matching_records(self, records, frame, applies));
                    return out;
                }
                let mut last_kept: Option<&ContinuousEffect> = None;
                let distinct = records.filter(|&next| {
                    if last_kept.is_some_and(|kept| {
                        next.modification == kept.modification
                            && !applied
                                .iter()
                                .any(|id| id.source == object && id.effect == Some(kept.timestamp))
                    }) {
                        return false;
                    }
                    last_kept = Some(next);
                    true
                });
                out.extend(matching_records(self, distinct, frame, applies));
            } else {
                out.extend(matching_records(self, records, frame, applies));
            }
        }
        out
    }

    fn add_player_protection(
        &self,
        candidates: &mut Candidates,
        player: PlayerId,
        damage_source: Option<ObjectId>,
    ) {
        let source = LazyCell::new(|| {
            let source = damage_source?;
            Some(self.targeting_source(self.source_controller(source)?, source))
        });
        let protects = |modification: &Modification| match modification {
            // Matching `Protection` first keeps other grants from forcing `source`.
            Modification::GrantStatic(ability) => {
                matches!(**ability, StaticAbility::Protection(_))
                    // Only protection from everything holds with no source to read.
                    && (ability.protects_from(|_| false)
                        || source
                            .as_ref()
                            .is_some_and(|source| source.is_warded_off_by(ability, player)))
            }
            _ => false,
        };
        self.add_player_replacements(candidates, player, damage_source, protects, || {
            prevent_all_damage().into()
        });
    }

    fn add_player_replacements(
        &self,
        candidates: &mut Candidates,
        player: PlayerId,
        fallback_source: Option<ObjectId>,
        applies: impl Fn(&Modification) -> bool,
        effect: impl Fn() -> CandidateEffect,
    ) {
        let board = self.layer_board();
        let statics = board.player_modifications[player.0]
            .iter()
            .filter(|rule| applies(&rule.modification) && rule.applies(self))
            .map(|rule| ReplacementCandidate::from_static(rule.source, rule.slot, effect()));
        let records = self
            .player_effects(player)
            .filter(|record| applies(&record.modification))
            .filter_map(|record| {
                Some(ReplacementCandidate::effect_replacement(
                    record.source_object.or(fallback_source)?,
                    record,
                    player,
                    effect(),
                ))
            });
        candidates.extend(statics.chain(records));
    }

    fn retaliation_target(
        &self,
        source: ObjectId,
        dealer: ObjectId,
    ) -> Option<ProposedDamageTarget> {
        if self.spell_matches_predicate(dealer, &CardPredicate::creature(), Asker::Source(source)) {
            self.lookup_current_permanent(dealer).ok()?;
            Some(ProposedDamageTarget::Object(dealer))
        } else {
            self.source_controller(dealer)
                .map(ProposedDamageTarget::Player)
        }
    }

    fn prevention_counter_target(
        &self,
        recipient: PreventionCounterRecipient,
        source: ObjectId,
        target: ProposedDamageTarget,
    ) -> Option<ObjectId> {
        match (recipient, target) {
            (PreventionCounterRecipient::PreventionSource, _) => Some(source),
            (
                PreventionCounterRecipient::DamagedPermanent,
                ProposedDamageTarget::Object(object),
            ) => Some(object),
            (PreventionCounterRecipient::DamagedPermanent, ProposedDamageTarget::Player(_)) => None,
        }
        .filter(|&object| self.lookup_current_permanent(object).is_ok())
    }

    /// The player or permanent still eligible to receive damage (CR 120.1a, 400.7).
    fn redirect_destination(&self, to: RedirectTarget) -> Option<ProposedDamageTarget> {
        let dest = match to {
            RedirectTarget::Selected => return None,
            RedirectTarget::ExactPlayer(player) => {
                return (player.0 < self.state.players.len())
                    .then_some(ProposedDamageTarget::Player(player));
            }
            RedirectTarget::Exact(dest) => dest,
        };
        let types = self
            .characteristics(self.lookup_current_permanent(dest).ok()?)
            .types
            .clone();
        (types.is_creature() || types.is_planeswalker() || types.is_battle())
            .then_some(ProposedDamageTarget::Object(dest))
    }

    /// CR 616.1. Recheck live amounts after each replacement, before
    /// anything in the batch commits. A floor stops applying once met.
    fn damage_transform_applies(
        &self,
        transform: &DamageTransform,
        replacement_source: ObjectId,
        controller: PlayerId,
        target: ProposedDamageTarget,
        amount: i32,
    ) -> bool {
        let kind = match transform {
            DamageTransform::AtLeast(floor) => {
                return amount > 0
                    && amount
                        < self.bound_value(floor, controller, Some(replacement_source), None);
            }
            DamageTransform::PreventAndRemoveCounters { kind, .. } => kind,
            DamageTransform::RedirectToSource => {
                return self.state.permanent_of(replacement_source).is_some();
            }
            DamageTransform::RedirectToAttached => {
                return self.attached_host(replacement_source).is_some();
            }
            DamageTransform::RedirectNext { amount, to } => {
                return *amount > 0 && self.redirect_destination(*to).is_some();
            }
            DamageTransform::PreventAndAddCounters { recipient, .. } => {
                return self
                    .prevention_counter_target(*recipient, replacement_source, target)
                    .is_some();
            }
            _ => return true,
        };
        let ProposedDamageTarget::Object(object) = target else {
            return false;
        };
        self.state
            .permanent_of(object)
            .and_then(|id| self.state.permanents[id].as_ref())
            .is_some_and(|permanent| permanent.counter_count(*kind) > 0)
    }

    fn battlefield_entry_replacements(
        &self,
        entering: &ProspectiveEntry<'_>,
    ) -> Vec<ReplacementCandidate> {
        let (object, entry) = (entering.object, entering.entry);
        // Entry conditions read the prospective controller, including
        // a spell or reanimation controlled by someone other than its owner.
        let entering_controller = self.entry_controller(object, entry);
        let mut entries: Vec<_> = self
            .own_entry_replacements(entering)
            .iter()
            .enumerate()
            .filter_map(|(definition_index, effect)| {
                let effect = match effect {
                    ReplacementEffect::EntersAsCopy {
                        on: EntryCopyScope::This(_),
                        ..
                    } => effect.clone(),
                    _ if self.replaces_own_entry(effect, object, entry, entering_controller) => {
                        effect.clone()
                    }
                    ReplacementEffect::EntersTappedUnless(EntryUnless::Condition(condition))
                        if !self.entry_condition(
                            Some(condition),
                            object,
                            entry,
                            entering_controller,
                            object,
                        ) =>
                    {
                        ReplacementEffect::enters_tapped()
                    }
                    ReplacementEffect::EntersTappedUnless(EntryUnless::PayOrCondition {
                        condition,
                        ..
                    }) if self.entry_condition(
                        Some(condition),
                        object,
                        entry,
                        entering_controller,
                        object,
                    ) =>
                    {
                        return None;
                    }
                    // Nothing payable: the permanent simply enters tapped.
                    ReplacementEffect::EntersTappedUnless(EntryUnless::PayOrCondition {
                        cost,
                        ..
                    }) if !self.entry_cost_payable(entering_controller, object, cost) => {
                        ReplacementEffect::enters_tapped()
                    }
                    ReplacementEffect::EntersTappedUnless(
                        EntryUnless::Pay(_) | EntryUnless::PayOrCondition { .. },
                    )
                    | ReplacementEffect::EnterOrZone { .. } => effect.clone(),
                    _ => return None,
                };
                let mut candidate = ReplacementCandidate::printed(object, definition_index, effect);
                if matches!(
                    candidate.effect,
                    CandidateEffect::Declared(ReplacementEffect::EntersAsCopy { .. })
                ) {
                    candidate.identity = self.own_entry_replacement_id(object, definition_index);
                }
                Some(candidate)
            })
            .collect();
        // CR 306.5b, 715.3a, 702.32 and 702.63 use the entering face,
        // including a face chosen by an earlier copy replacement.
        if let Some(face) = self.battlefield_entry_face(object, entry) {
            let loyalty = face
                .loyalty
                .filter(|&n| n > 0 && face.types.is_planeswalker());
            // CR 310.4b: a battle enters with its printed defense in counters.
            let defense = face.defense.filter(|&n| n > 0 && face.types.is_battle());
            let lore = face.is_saga().then_some(1);
            let read_ahead = face.keywords.has(crate::state::card::Keyword::ReadAhead);
            let keyword_counters = face
                .statics
                .iter()
                .filter_map(StaticAbility::entry_counters)
                .map(|(kind, n)| (kind, Some(i32::from(n))));
            let mut next_offset = 0;
            for (kind, count) in [
                (CounterKind::Loyalty, loyalty),
                (CounterKind::Defense, defense),
                (CounterKind::Lore, lore),
            ]
            .into_iter()
            .chain(keyword_counters)
            {
                if let Some(count) = count {
                    entries.push(ReplacementCandidate::rule(
                        object,
                        &face.replacement_effects,
                        next_offset,
                        ReplacementEffect::EntersWithCounters {
                            tapped_if: None,
                            on: EntryScope::This,
                            kind,
                            count: if kind == CounterKind::Lore && read_ahead {
                                EffectValue::ChosenNumber
                            } else {
                                EffectValue::Fixed(count)
                            },
                            condition: None,
                            extra_counters: Vec::new(),
                        },
                    ));
                }
                next_offset += 1;
            }
            // CR 702.150a, 616.1g: once loyalty would be placed, the
            // controller orders Compleated with other counter modifiers.
            if entry.counters.get(CounterKind::Loyalty) > 0
                && face.keywords.has(Keyword::Compleated)
            {
                use crate::state::ability::Actor;
                let paid = entry
                    .spell
                    .as_ref()
                    .and_then(|spell| spell.payment.as_ref())
                    .map_or(0, |receipt| i32::from(receipt.phyrexian_paid_with_life()));
                if paid > 0 {
                    entries.push(ReplacementCandidate::rule(
                        object,
                        &face.replacement_effects,
                        next_offset,
                        ReplacementEffect::ModifyCounters {
                            controlled_by: Actor::You,
                            effects_only: false,
                            kind: Some(CounterKind::Loyalty),
                            predicate: CardPredicate::default(),
                            multiplier: 1,
                            additional: -2 * paid,
                            divisor: 1,
                            who: Actor::AnyPlayer,
                            players: false,
                        },
                    ));
                }
            }
            // CR 614.12: counters that depend on what the permanent would be as
            // it enters are read on the prospective permanent, after copy effects.
            if let Some(modifications) = &entry.entry_modifications {
                for (index, (predicate, kind, count)) in
                    modifications.conditional_counters.iter().enumerate()
                {
                    if entering.matches(predicate, object) {
                        entries.push(ReplacementCandidate::rule(
                            object,
                            &face.replacement_effects,
                            next_offset + 1 + index,
                            ReplacementEffect::EntersWithCounters {
                                tapped_if: None,
                                on: EntryScope::This,
                                kind: *kind,
                                count: EffectValue::Fixed(*count),
                                condition: None,
                                extra_counters: Vec::new(),
                            },
                        ));
                    }
                }
            }
        }
        if self.state.effects.has_replacement() {
            entries.extend(matching_records(
                self,
                self.state.effects.on(object),
                |_| Some((object, entering_controller)),
                |_, controller, effect| self.replaces_own_entry(effect, object, entry, controller),
            ));
        }
        // Keep own replacements before battlefield/command-zone grants.
        let first_grant = entries.len();
        entries.extend(
            self.matching_replacements(None, |source, controller, effect| {
                let condition = match effect {
                    ReplacementEffect::EntersAsCopy {
                        on: EntryCopyScope::Matching { whose, predicate },
                        ..
                    } => {
                        return whose.matches(controller, entering_controller, || {
                            Some(self.state.entry_object(object).owner)
                        }) && entering.matches(predicate, source)
                            && self.entry_condition(None, object, entry, controller, source);
                    }
                    ReplacementEffect::EntersTapped { on }
                    | ReplacementEffect::EntersAttacking { on }
                    | ReplacementEffect::EntersUntapped { on }
                    | ReplacementEffect::Riot { on } => {
                        return self.entry_scope_matches(
                            on,
                            source,
                            controller,
                            entering,
                            entering_controller,
                        );
                    }
                    ReplacementEffect::EnterZoneInstead {
                        on, unless_cast, ..
                    } => {
                        return !(*unless_cast
                            && entry
                                .spell
                                .as_ref()
                                .is_some_and(|spell| spell.cast_origin().is_some()))
                            && self.entry_scope_matches(
                                on,
                                source,
                                controller,
                                entering,
                                entering_controller,
                            );
                    }
                    ReplacementEffect::EntersWithCounters { on, condition, .. } => {
                        if !self.entry_scope_matches(
                            on,
                            source,
                            controller,
                            entering,
                            entering_controller,
                        ) {
                            return false;
                        }
                        condition.as_ref()
                    }
                    _ => return false,
                };
                self.entry_condition(condition, object, entry, controller, source)
            }),
        );
        // Preserve choice indices for external enter-untapped effects.
        entries[first_grant..].sort_by_key(|candidate| {
            matches!(
                candidate.effect,
                CandidateEffect::Declared(ReplacementEffect::EntersUntapped { .. })
            )
        });
        entries
    }

    fn replaces_own_entry(
        &self,
        effect: &ReplacementEffect,
        object: ObjectId,
        entry: &ZoneEntry,
        controller: PlayerId,
    ) -> bool {
        match effect {
            ReplacementEffect::EntersPrepared
            | ReplacementEffect::EntersTapped {
                on: EntryScope::This,
            }
            | ReplacementEffect::EntersUntapped {
                on: EntryScope::This,
            } => true,
            ReplacementEffect::Riot {
                on: EntryScope::This,
            } => true,
            ReplacementEffect::EntersWithCounters {
                on: EntryScope::This,
                condition,
                ..
            } => self.entry_condition(condition.as_ref(), object, entry, controller, object),
            _ => false,
        }
    }

    /// Whether a battlefield source's `scope` covers the entering permanent
    /// (CR 614.12). `EntryScope::This` is the entering object's own text,
    /// collected by `own_entry_replacements`.
    fn entry_scope_matches(
        &self,
        scope: &EntryScope,
        source: ObjectId,
        controller: PlayerId,
        entering: &ProspectiveEntry<'_>,
        entering_controller: PlayerId,
    ) -> bool {
        match scope {
            EntryScope::This => false,
            EntryScope::Matching { whose, predicate } => {
                whose.matches(controller, entering_controller, || {
                    Some(self.state.entry_object(entering.object).owner)
                }) && entering.matches(predicate, source)
            }
            EntryScope::EnchantedPlayer(predicate) => {
                self.lookup_current_permanent(source)
                    .ok()
                    .and_then(|aura| self.state.permanents[aura].as_ref())
                    .and_then(|aura| aura.attached_player())
                    == Some(entering_controller)
                    && entering.matches(predicate, source)
            }
        }
    }

    fn damage_target_controller(&self, target: ProposedDamageTarget) -> Option<PlayerId> {
        match target {
            ProposedDamageTarget::Player(player) => Some(player),
            ProposedDamageTarget::Object(object_ref) => {
                let permanent_id = self.lookup_current_permanent(object_ref).ok()?;
                self.state.permanents[permanent_id]
                    .as_ref()
                    .map(|permanent| permanent.controller)
            }
        }
    }

    fn entry_condition(
        &self,
        condition: Option<&crate::state::ability::Condition>,
        object: ObjectId,
        entry: &ZoneEntry,
        controller: PlayerId,
        source: ObjectId,
    ) -> bool {
        match condition {
            Some(crate::state::ability::Condition::CastFrom { zone, owner }) => entry
                .spell
                .as_ref()
                .and_then(|spell| spell.cast_origin())
                .is_some_and(|from| {
                    self.cast_from_matches(object, controller, from, *zone, *owner)
                }),
            Some(condition) => {
                let frame = entry.replacement_frame(controller, source);
                self.check_condition(condition, controller, Some(&frame))
            }
            None => true,
        }
    }

    pub(super) fn damage_source_matches(
        &self,
        filter: &DamageSource,
        controller: PlayerId,
        replacement_source: ObjectId,
        damage_source: Option<ObjectId>,
    ) -> bool {
        match filter {
            DamageSource::This => damage_source == Some(replacement_source),
            DamageSource::Exact(chosen) => damage_source == Some(*chosen),
            // Pinned to `Exact` before any record exists.
            DamageSource::Selected | DamageSource::Target => false,
            DamageSource::Attached => {
                let host = self
                    .state
                    .permanent_of(replacement_source)
                    .and_then(|id| self.attached_permanent(id))
                    .and_then(|id| self.permanent_object(id));
                damage_source.is_some() && damage_source == host
            }
            DamageSource::Matching { whose, predicate } => self.damage_source_in_scope(
                *whose,
                predicate.as_deref(),
                controller,
                replacement_source,
                damage_source,
            ),
        }
    }

    fn damage_recipient_matches(
        &self,
        recipient: &DamageRecipient,
        controller: PlayerId,
        replacement_source: ObjectId,
        target: ProposedDamageTarget,
        affected_controller: PlayerId,
    ) -> bool {
        match recipient {
            DamageRecipient::This => target == ProposedDamageTarget::Object(replacement_source),
            DamageRecipient::Matching {
                players,
                whose,
                permanents,
                another,
            } => match target {
                ProposedDamageTarget::Player(player) => {
                    players.is_some_and(|actor| actor.includes(controller, player))
                }
                ProposedDamageTarget::Object(object) => {
                    let Some(predicate) = permanents else {
                        return false;
                    };
                    (!another || object != replacement_source)
                        && whose.matches(controller, affected_controller, || {
                            self.object_owner(object)
                        })
                        && self.object_matches_predicate(
                            object,
                            predicate,
                            Asker::Source(replacement_source),
                        )
                }
            },
        }
    }

    fn count_replacement(&mut self, identity: ReplacementId, event: &ProposedEvent) {
        if self.ability_coverage.is_some() {
            if let Some(key) = self.coverage_replacement(identity, event) {
                self.coverage_sink().count(key).applied += 1;
            }
        }
    }

    /// Automatic and player-chosen replacements consume their identity together
    /// with the transformation, so neither path can offer it a second time.
    fn apply_replacement<Q>(
        &mut self,
        pending: &mut EventNode,
        candidate: &ReplacementCandidate,
    ) -> Rewrite<Q> {
        let identity = candidate.identity;
        if candidate.printed {
            self.count_replacement(identity, &pending.event);
        }
        pending.applied.push(identity);
        let effect = match &candidate.effect {
            CandidateEffect::Declared(effect) => effect,
            CandidateEffect::AdventureExile => {
                if let ProposedEvent::ZoneMove { to, entry, .. } = &mut pending.event {
                    *to = ZoneType::Exile;
                    entry.adventure_player = entry.resolving_adventure.take();
                    // An exiled card takes no graveyard terms; a leftover
                    // one would make the proposal read as stale.
                    entry.resolved_spell = false;
                }
                return Rewrite::Replace;
            }
            CandidateEffect::MadnessExile => {
                if let ProposedEvent::ZoneMove {
                    object_id, entry, ..
                } = &mut pending.event
                {
                    entry.madness = Some(MadnessMove::Exile);
                    pending.event =
                        self.zone_move_proposal(*object_id, ZoneType::Exile, entry.clone());
                }
                return Rewrite::Replace;
            }
            CandidateEffect::BuybackHand => {
                if let ProposedEvent::ZoneMove { to, entry, .. } = &mut pending.event {
                    *to = ZoneType::Hand;
                    *entry = entry.for_zone(*to);
                }
                return Rewrite::Replace;
            }
            CandidateEffect::DamageLifeFloor => {
                if let ProposedEvent::LifeChange { player, delta, .. } = &mut pending.event {
                    *delta = 1 - self.state.players[player.0].life;
                }
                return Rewrite::Replace;
            }
            CandidateEffect::Dredge(n) => {
                let source = candidate.source();
                return pending.replace_with(
                    source,
                    self.state[source].owner,
                    vec![
                        crate::state::ability::Effect::mill(i32::from(*n)),
                        crate::state::ability::Effect::move_to(
                            crate::state::ability::ObjectSelector::This,
                            ZoneType::Hand,
                        ),
                    ],
                );
            }
            CandidateEffect::ReboundExile => {
                if let ProposedEvent::ZoneMove { to, entry, .. } = &mut pending.event {
                    *to = ZoneType::Exile;
                    *entry = entry.for_zone(*to);
                    entry.rebound = Some(Rebound::Exiled);
                }
                return Rewrite::Replace;
            }
        };
        if let ReplacementEffect::EntersAsCopy {
            on: EntryCopyScope::Matching { .. },
            tapped,
            exceptions,
            additional_counters,
            copied_counters,
            ..
        } = effect
        {
            self.apply_entry_copy(
                pending,
                candidate.identity.source,
                *tapped,
                exceptions,
                additional_counters.as_ref(),
                *copied_counters,
            );
            return Rewrite::Replace;
        }
        match (&mut pending.event, effect) {
            (ProposedEvent::BeginTurn(next), ReplacementEffect::Skip { then, .. }) => {
                if !then.is_empty() {
                    self.state.queue_skipped_turn_action(SkippedTurnAction {
                        controller: candidate.controller(self).unwrap_or(next.player),
                        source: identity.source,
                        effects: then.clone(),
                    });
                }
                return Rewrite::Suppress;
            }
            (ProposedEvent::Destroy { target, .. }, effect) => {
                let (kind, amount, heal) = match effect {
                    ReplacementEffect::Regenerate => {
                        pending.extras.get_or_insert_default().regeneration = identity.effect;
                        return Rewrite::Suppress;
                    }
                    ReplacementEffect::ShieldDestruction => (CounterKind::Shield, 1, false),
                    ReplacementEffect::DestroyInstead { remove, .. } => {
                        let amount = self
                            .lookup_current_permanent(*target)
                            .ok()
                            .and_then(|id| self.state.permanents[id].as_ref())
                            .map_or(0, |permanent| permanent.counter_count(*remove));
                        (*remove, amount, true)
                    }
                    _ => return Rewrite::Replace,
                };
                let extras = pending.extras.get_or_insert_default();
                extras.counter_removals.push(ReplacedCounterRemoval {
                    source: identity.source,
                    target: *target,
                    kind,
                    amount,
                    then: Vec::new(),
                    heal,
                });
                return Rewrite::Suppress;
            }
            (
                ProposedEvent::ZoneMove { to, entry, .. },
                ReplacementEffect::GraveyardInstead {
                    to: redirect,
                    counter,
                    linked,
                    ..
                },
            ) => {
                *to = match *redirect {
                    ReplacementZone::Exile => ZoneType::Exile,
                    ReplacementZone::OwnerLibrary { end, reveal } => {
                        entry.library_end = end;
                        if end.is_none() {
                            entry.shuffle_library = Some(reveal);
                        }
                        ZoneType::Library
                    }
                };
                *entry = entry.for_zone(*to);
                if let Some(counter) = counter {
                    entry.counters.change(*counter, 1);
                }
                let source = candidate.identity.source;
                if *linked && *to == ZoneType::Exile {
                    if let Some(controller) = self.source_controller(source) {
                        pending.extras.get_or_insert_default().exile_link =
                            Some(Box::new(ExileLinkGain {
                                source,
                                controller,
                                linked: true,
                                gain_life: 0,
                            }));
                    }
                }
            }
            (
                ProposedEvent::ZoneMove { to, entry, .. },
                ReplacementEffect::ExileOnResolve {
                    counter,
                    returns,
                    plotted,
                    ..
                },
            ) => {
                *to = ZoneType::Exile;
                *entry = entry.for_zone(*to);
                if let Some(counter) = counter {
                    entry.counters.change(*counter, 1);
                }
                entry.exile_return = returns.then_some(identity.source);
                entry.exile_plotted = *plotted;
            }
            (
                ProposedEvent::ZoneMove { to, entry, .. },
                ReplacementEffect::EnterZoneInstead { to: instead, .. },
            ) => {
                *to = *instead;
                *entry = entry.for_zone(*to);
            }
            (ProposedEvent::ZoneMove { to, entry, .. }, ReplacementEffect::ExileInstead) => {
                *to = ZoneType::Exile;
                *entry = entry.for_zone(*to);
            }
            (
                ProposedEvent::ZoneMove { to, entry, .. },
                ReplacementEffect::ExileIfWouldDie {
                    then,
                    linked,
                    gain_life,
                    ..
                },
            ) => {
                *to = ZoneType::Exile;
                *entry = entry.for_zone(*to);
                let source = candidate.identity.source;
                if *linked || *gain_life > 0 {
                    if let Some(controller) = self.source_controller(source) {
                        pending.extras.get_or_insert_default().exile_link =
                            Some(Box::new(ExileLinkGain {
                                source,
                                controller,
                                linked: *linked,
                                gain_life: *gain_life,
                            }));
                    }
                }
                if let (false, Some(controller)) = (then.is_empty(), self.source_controller(source))
                {
                    pending.extras.get_or_insert_default().reflexive =
                        Some(Box::new(ReflexiveTrigger {
                            source,
                            controller,
                            effects: then.clone(),
                            context: None,
                            player: None,
                            amount: 0,
                        }));
                }
            }
            (
                ProposedEvent::LifeChange { delta, .. },
                ReplacementEffect::ModifyLifeGain {
                    multiplier,
                    additional,
                    ..
                },
            ) => {
                *delta = delta
                    .saturating_mul(*multiplier)
                    .saturating_add(*additional);
            }
            (
                ProposedEvent::LifeChange { delta, .. },
                ReplacementEffect::ModifyLifeLoss {
                    multiplier,
                    additional,
                    ..
                },
            ) => {
                *delta = delta
                    .saturating_mul(*multiplier)
                    .saturating_sub(*additional);
            }
            (
                ProposedEvent::Mill { count, .. },
                ReplacementEffect::ModifyMill {
                    multiplier,
                    additional,
                    ..
                },
            ) => {
                *count = count
                    .saturating_mul(*multiplier)
                    .saturating_add(*additional)
                    .max(0);
            }
            (
                ProposedEvent::ZoneMove {
                    object_id, entry, ..
                },
                ReplacementEffect::DiscardedInstead { to, .. },
            ) => {
                pending.event = self.zone_move_proposal(*object_id, *to, entry.clone());
            }
            (
                ProposedEvent::Damage {
                    source: dealer,
                    amount,
                    target,
                    combat,
                    cant_be_prevented,
                },
                ReplacementEffect::ModifyDamage { transform, .. },
            ) => {
                let source = identity.source;
                let proposed = *amount;
                // CR 615.12. Counter changes and milling use the proposed amount
                // even when the damage stays on the event.
                let mut prevent_if_possible = || {
                    if !*cant_be_prevented && self.damage_can_be_prevented(*dealer, *combat) {
                        *amount = 0;
                    }
                };
                match transform {
                    DamageTransform::ReplaceWithCounters(kind) => {
                        let by = candidate.controller(self);
                        let Some(mut placement) = by.and_then(|by| {
                            ProposedEvent::damage_counters(*target, *kind, proposed, by, *combat)
                        }) else {
                            *amount = 0;
                            return Rewrite::Suppress;
                        };
                        if let ProposedEvent::CounterChange { provenance, .. } = &mut placement {
                            provenance.replaced = true;
                        }
                        // CR 614.6, 614.17c: even a prohibited placement takes the
                        // place of the damage. Only legal placements can be modified.
                        pending.event = placement;
                        if !self.proposal_is_current(&pending.event) {
                            return Rewrite::Suppress;
                        }
                    }
                    DamageTransform::PreventNext { then } => {
                        if let Some(controller) = candidate.effect_controller {
                            pending.extras.get_or_insert_default().reflexive =
                                Some(Box::new(ReflexiveTrigger {
                                    source,
                                    controller,
                                    effects: then.clone(),
                                    context: None,
                                    player: dealer
                                        .and_then(|dealer| self.source_controller(dealer)),
                                    amount: proposed,
                                }));
                        }
                        *amount = 0;
                        self.state
                            .effects
                            .retain(|record| Some(record.timestamp) != identity.effect);
                    }
                    DamageTransform::PreventNextAmount(remaining) => {
                        let prevented = proposed.min(i32::try_from(*remaining).unwrap_or(i32::MAX));
                        *amount -= prevented;
                        if let Some(effect) = identity.effect {
                            self.state.spend_prevention(effect, prevented as u32);
                        }
                    }
                    DamageTransform::RedirectToSource => {
                        *target = ProposedDamageTarget::Object(source);
                    }
                    DamageTransform::RedirectToAttached => {
                        if let Some(host) = self.attached_host(source) {
                            *target = ProposedDamageTarget::Object(host);
                        }
                    }
                    DamageTransform::RedirectNext { amount: shield, to } => {
                        if let (Some(dest), Some(timestamp)) =
                            (self.redirect_destination(*to), identity.effect)
                        {
                            let moved = (*shield).min(proposed as u32);
                            self.state.deplete_redirection(timestamp, moved);
                            return Rewrite::Split {
                                moved,
                                destination: dest,
                            };
                        }
                    }
                    DamageTransform::PreventAndAddCounters {
                        kind,
                        recipient,
                        amount: quantity,
                    } => {
                        if let Some(object) =
                            self.prevention_counter_target(*recipient, source, *target)
                        {
                            prevent_if_possible();
                            let delta = match quantity {
                                PreventionCounterAmount::Fixed(n) => {
                                    (*n).min(i32::MAX as u32) as i32
                                }
                                PreventionCounterAmount::ThatMany => proposed,
                            };
                            pending.extras.get_or_insert_default().followups.push(
                                ProposedEvent::CounterChange {
                                    provenance: CounterProvenance::new(EventCause::Effect),
                                    target: object,
                                    kind: *kind,
                                    delta,
                                    by: candidate.controller(self),
                                },
                            );
                        }
                    }
                    DamageTransform::PreventAndRetaliate => {
                        *amount = 0;
                        pending.extras.get_or_insert_default().followups.extend(
                            dealer
                                .and_then(|dealer| self.retaliation_target(source, dealer))
                                .map(|target| ProposedEvent::Damage {
                                    source: Some(source),
                                    amount: proposed,
                                    target,
                                    combat: false,
                                    cant_be_prevented: false,
                                }),
                        );
                    }
                    DamageTransform::PreventAndMill { who } => {
                        prevent_if_possible();
                        let controller = candidate.controller(self).unwrap_or(PlayerId(0));
                        pending.extras.get_or_insert_default().followups.extend(
                            [PlayerId(0), PlayerId(1)]
                                .into_iter()
                                .filter(|&player| who.includes(controller, player))
                                .map(|player| ProposedEvent::Mill {
                                    player,
                                    count: proposed,
                                }),
                        );
                    }
                    DamageTransform::PreventAll => *amount = 0,
                    DamageTransform::Prevent(prevented) => {
                        *amount = proposed.saturating_sub_unsigned(*prevented).max(0);
                    }
                    DamageTransform::Double => *amount = proposed.saturating_mul(2),
                    DamageTransform::Triple => *amount = proposed.saturating_mul(3),
                    DamageTransform::AtLeast(value) | DamageTransform::Add(value) => {
                        let controller = candidate.controller(self).unwrap_or(PlayerId(0));
                        let value = self.bound_value(value, controller, Some(source), None);
                        *amount = if matches!(transform, DamageTransform::AtLeast(_)) {
                            proposed.max(value)
                        } else {
                            proposed.saturating_add(value.max(0))
                        };
                    }
                    DamageTransform::HealPriorDamage => {
                        if let ProposedDamageTarget::Object(object) = *target {
                            pending.extras.get_or_insert_default().heal_prior = Some(object);
                        }
                    }
                    DamageTransform::PreventAndRemoveCounters { kind, then } => {
                        let ProposedDamageTarget::Object(object) = *target else {
                            return Rewrite::Keep;
                        };
                        prevent_if_possible();
                        let extras = pending.extras.get_or_insert_default();
                        extras.counter_removals.push(ReplacedCounterRemoval {
                            source,
                            target: object,
                            kind: *kind,
                            // A shield costs one counter per hit (CR 122.1c).
                            amount: match kind {
                                CounterKind::Shield => 1,
                                _ => proposed,
                            },
                            then: then.clone(),
                            heal: false,
                        });
                    }
                }
            }
            (
                ProposedEvent::CreateTokens {
                    definition,
                    count,
                    added,
                    ..
                },
                ReplacementEffect::ReplaceTokenCreation {
                    with, predicate, ..
                },
            ) => {
                let matches = |token: &TokenSource| candidate.matches_token(self, token, predicate);
                let replacement = match with {
                    TokenReplacement::Token(key) => TokenSource::Registered {
                        key: key.clone(),
                        base_pt: None,
                    },
                    TokenReplacement::CopyOfAttached => {
                        let Some(host) = self.attached_host(candidate.identity.source) else {
                            return Rewrite::Replace;
                        };
                        TokenSource::Copy {
                            values: self.copiable_values(host),
                            exceptions: Vec::new(),
                        }
                    }
                    TokenReplacement::Each(keys) => {
                        // CR 614.5: aggregate matches before adding replacements so
                        // stacked Manufactors grow counts, not the batch itself.
                        if keys.is_empty() {
                            return Rewrite::Replace;
                        }
                        let mut out = Vec::new();
                        let mut total = None;
                        let mut collect = |source: &TokenSource, n: i32| {
                            if matches(source) {
                                let count = total.get_or_insert(0_i32);
                                *count = count.saturating_add(n);
                            } else {
                                out.push((source.clone(), n));
                            }
                        };
                        collect(definition, *count);
                        for (source, n) in added.as_deref().into_iter().flatten() {
                            collect(source, *n);
                        }
                        let Some(total) = total else {
                            return Rewrite::Replace;
                        };
                        for key in keys {
                            let source = TokenSource::Registered {
                                key: key.clone(),
                                base_pt: None,
                            };
                            match out.iter_mut().find(|(s, _)| *s == source) {
                                Some((_, n)) => *n = n.saturating_add(total),
                                None => out.push((source, total)),
                            }
                        }
                        (**definition, *count) = out.remove(0);
                        *added = (!out.is_empty()).then(|| Box::new(out));
                        return Rewrite::Replace;
                    }
                };
                for (source, _) in added.as_deref_mut().into_iter().flatten() {
                    if matches(source) {
                        *source = replacement.clone();
                    }
                }
                if matches(definition) {
                    **definition = replacement;
                }
            }
            (
                ProposedEvent::CreateTokens {
                    definition,
                    count,
                    added,
                    ..
                },
                ReplacementEffect::MultiplyTokens {
                    multiplier,
                    predicate,
                    ..
                },
            ) => {
                let multiply = |token: &TokenSource, count: &mut i32| {
                    if candidate.matches_token(self, token, predicate) {
                        *count = count.saturating_mul(*multiplier).max(0);
                    }
                };
                multiply(definition, count);
                for (token, extra) in added.as_deref_mut().into_iter().flatten() {
                    multiply(token, extra);
                }
            }
            (
                ProposedEvent::CreateTokens {
                    definition,
                    count: created,
                    added,
                    ..
                },
                ReplacementEffect::AddTokens {
                    token,
                    count,
                    per_token,
                    predicate,
                },
            ) => {
                let amount = if *per_token {
                    let matching =
                        |token: &TokenSource| candidate.matches_token(self, token, predicate);
                    let primary = if matching(definition) { *created } else { 0 };
                    let total = added
                        .as_deref()
                        .into_iter()
                        .flatten()
                        .filter(|(source, _)| matching(source))
                        .fold(primary, |sum, (_, n)| sum.saturating_add(*n));
                    total.saturating_mul(*count)
                } else {
                    *count
                };
                if amount <= 0 {
                    return Rewrite::Replace;
                }
                added.get_or_insert_with(Default::default).push((
                    TokenSource::Registered {
                        key: token.clone(),
                        base_pt: None,
                    },
                    amount,
                ));
            }
            (
                event,
                ReplacementEffect::ModifyCounters {
                    kind,
                    multiplier,
                    additional,
                    divisor,
                    ..
                },
            ) => {
                let replace = |count: i32| {
                    count
                        .saturating_mul(*multiplier)
                        .saturating_add(*additional)
                        .max(0)
                        / (*divisor).max(1)
                };
                match event {
                    ProposedEvent::CounterChange {
                        delta, provenance, ..
                    } => {
                        provenance.replaced = true;
                        *delta = replace(*delta);
                    }
                    ProposedEvent::PlayerCounterChange { delta, .. } => *delta = replace(*delta),
                    ProposedEvent::ZoneMove { entry, .. } => {
                        for (placed, count) in entry.counters.clone().iter() {
                            if kind.is_none_or(|kind| kind == placed) {
                                entry.counters.change(placed, replace(count) - count);
                            }
                        }
                    }
                    _ => {}
                }
            }
            (ProposedEvent::ZoneMove { entry, .. }, ReplacementEffect::EntersPrepared) => {
                entry.prepared = true;
            }
            (
                ProposedEvent::ZoneMove { .. },
                ReplacementEffect::EntersTappedUnless(
                    EntryUnless::Pay(cost) | EntryUnless::PayOrCondition { cost, .. },
                ),
            ) => {
                pending.extras.get_or_insert_default().entry_payment = Some(Box::new(cost.clone()));
            }
            (
                ProposedEvent::ZoneMove { .. },
                ReplacementEffect::EnterOrZone { cost, otherwise },
            ) => {
                pending.extras.get_or_insert_default().entry_payment = Some(Box::new(cost.clone()));
                pending.extras.get_or_insert_default().entry_otherwise = Some(*otherwise);
            }
            (ProposedEvent::ZoneMove { entry, .. }, ReplacementEffect::EntersTapped { .. }) => {
                entry.tapped = true;
            }
            (ProposedEvent::ZoneMove { entry, .. }, ReplacementEffect::EntersAttacking { .. }) => {
                entry.tapped = true;
                entry.enters_attacking = true;
            }
            (ProposedEvent::ZoneMove { .. }, ReplacementEffect::Riot { .. }) => {
                pending.extras.get_or_insert_default().riot_owed += 1;
            }
            (ProposedEvent::ZoneMove { entry, .. }, ReplacementEffect::EntersUntapped { .. }) => {
                entry.tapped = false;
            }
            (
                ProposedEvent::ZoneMove {
                    object_id, entry, ..
                },
                ReplacementEffect::EntersWithCounters {
                    kind,
                    count,
                    tapped_if,
                    extra_counters,
                    ..
                },
            ) => {
                let source = candidate.source();
                let controller = candidate
                    .effect_controller
                    .or_else(|| {
                        (source != *object_id)
                            .then(|| self.source_controller(source))
                            .flatten()
                    })
                    .unwrap_or_else(|| self.entry_controller(*object_id, entry));
                let frame = entry.replacement_frame(controller, source);
                // Only the entering object's own replacement reads its prospective choice.
                let asker = match &entry.chosen {
                    Some(chosen)
                        if source == *object_id && candidate.effect_controller.is_none() =>
                    {
                        Asker::Entering(source, chosen)
                    }
                    _ => Asker::Frame(&frame),
                };
                let amount = self.effect_value_in(count, &frame, None, asker);
                let extra: Vec<_> = extra_counters
                    .iter()
                    .map(|(kind, count)| (*kind, self.effect_value_in(count, &frame, None, asker)))
                    .collect();
                if let Some(condition) = tapped_if {
                    entry.tapped |= self.entry_condition(
                        Some(condition),
                        *object_id,
                        entry,
                        controller,
                        source,
                    );
                }
                entry.counters.change(*kind, amount.max(0));
                for (kind, amount) in extra {
                    entry.counters.change(kind, amount.max(0));
                }
            }
            (ProposedEvent::Draw { .. }, ReplacementEffect::DrawInstead { effects, .. })
            | (ProposedEvent::Connive { .. }, ReplacementEffect::ConniveInstead { effects, .. })
            | (ProposedEvent::Explore { .. }, ReplacementEffect::ExploreInstead { effects, .. }) => {
                let source = candidate.source();
                let controller = self.source_controller(source).unwrap_or(PlayerId(0));
                return pending.replace_with(source, controller, effects.clone());
            }
            _ => {}
        }
        Rewrite::Replace
    }

    fn commit_proposed_event(
        &mut self,
        event: &ProposedEvent,
        loss_proposed: [bool; 2],
        appearance: Option<LatestAppearance>,
        context: MoveContext,
        lki: Option<PermanentLki>,
        followups: &mut Vec<ProposedEvent>,
    ) -> EventResult {
        let mut result = EventResult::default();
        result.committed = match *event {
            ProposedEvent::Damage {
                source,
                target,
                amount,
                combat,
                ..
            } => {
                let routed = matches!(target, ProposedDamageTarget::Player(player) if loss_proposed[player.0]);
                return self.commit_damage_member(source, target, amount, combat, routed);
            }
            ProposedEvent::PlayerCounterChange {
                player,
                kind,
                delta,
                by,
            } => {
                let changed = self.state.change_player_counters(player, kind, delta);
                if let Some(by) = by.filter(|_| changed && delta > 0) {
                    self.emit(GameEvent::PlayerCountersPut {
                        player,
                        kind,
                        count: delta,
                        by,
                    });
                }
                changed
            }
            ProposedEvent::LifeChange { player, delta, .. } => {
                result.life_delta = self.commit_life_change(player, delta);
                result.life_delta != 0
            }
            ProposedEvent::CreateTokens { .. } => unreachable!("creation owns an entry batch"),
            ProposedEvent::Destroy { .. } | ProposedEvent::Sacrifice { .. } => {
                unreachable!("normalized before replacement")
            }
            ProposedEvent::CounterChange {
                target,
                kind,
                delta,
                by,
                provenance,
            } => self.commit_counter_change(target, kind, delta, by, provenance.training),
            ProposedEvent::ZoneMove {
                from,
                to,
                ref entry,
                ..
            } => {
                if from == Some(ZoneType::Library) && to == ZoneType::Library {
                    debug_assert!(entry.shuffle_library.is_some());
                    return EventResult {
                        committed: true,
                        ..Default::default()
                    };
                }
                let Some(appearance) = appearance else {
                    debug_assert!(false, "zone move must be validated before commit");
                    return EventResult::default();
                };
                return EventResult::from_transition(self.commit_zone_move(
                    appearance,
                    to,
                    entry.for_zone(to),
                    context,
                    lki,
                    followups,
                ));
            }
            ProposedEvent::Draw { player, draw_step } => {
                return EventResult::from_transition(self.commit_draw(player, draw_step));
            }
            ProposedEvent::Connive { .. } | ProposedEvent::Explore { .. } => true,
            ProposedEvent::BeginTurn(_) => {
                self.advance_to_next_step();
                false
            }
            ProposedEvent::Mill { .. } => unreachable!("mill expands into graveyard moves"),
        };
        result
    }

    fn commit_counter_change(
        &mut self,
        target: ObjectId,
        kind: CounterKind,
        delta: i32,
        by: Option<PlayerId>,
        training: bool,
    ) -> bool {
        let Ok(permanent_id) = self.lookup_current_permanent(target) else {
            return false;
        };
        let Some(total) = self.change_counter_total(permanent_id, kind, delta) else {
            return false;
        };
        if let Some(by) = by.filter(|_| delta > 0) {
            self.emit_counters_put(permanent_id, kind, delta, total, by, training);
        }
        true
    }

    /// Record counters put during entry or by an effect before matching triggers (CR 122.6).
    pub(crate) fn emit_counters_put(
        &mut self,
        permanent: PermanentId,
        kind: CounterKind,
        count: i32,
        total: i32,
        by: PlayerId,
        training: bool,
    ) {
        let object = self.live_permanent(permanent).object;
        let printed_creature = self.state[object].types.is_creature();
        let is_creature = if self.creature_type_can_change(printed_creature) {
            self.permanent_is_battlefield_creature(permanent)
        } else {
            debug_assert_eq!(
                printed_creature,
                self.permanent_is_battlefield_creature(permanent)
            );
            printed_creature
        };
        if is_creature {
            use PlayerHistoryFact::{CountersPutOnCreatures, PlusOneCountersPutOnCreatures};
            let plus_one = kind == CounterKind::PlusOnePlusOne;
            let facts = [CountersPutOnCreatures, PlusOneCountersPutOnCreatures];
            let history = self
                .state
                .record_players(by, &facts[..1 + usize::from(plus_one)]);
            // Turn-history counts are also read as signed effect values.
            let count = count.unsigned_abs();
            let max = i32::MAX as u32;
            history.counters_put_on_creatures = history
                .counters_put_on_creatures
                .saturating_add(count)
                .min(max);
            if plus_one {
                history.plus_one_counters_put_on_creatures = history
                    .plus_one_counters_put_on_creatures
                    .saturating_add(count)
                    .min(max);
            }
        }
        let first_this_turn = self
            .state
            .turn
            .counters_put_entries(object)
            .next()
            .is_none();
        self.state.record_counter_put(object, by, kind);
        self.emit(GameEvent::CountersPut {
            permanent,
            kind,
            count,
            total,
            by,
            trained: training && kind == CounterKind::PlusOnePlusOne,
            first_this_turn,
        });
    }

    /// The live permanent an Aura or Equipment is attached to (CR 303.4).
    fn attached_host(&self, attachment: ObjectId) -> Option<ObjectId> {
        let attached = self.state.permanent_of(attachment)?;
        let host = self.state.permanents[attached]
            .as_ref()?
            .attached_object()?;
        let host_id = self.state.permanent_of(host)?;
        (!self.is_phased_out(attached) && !self.is_phased_out(host_id)).then_some(host)
    }

    /// Remove up to `amount` `kind` counters from a current permanent and
    /// return how many were removed.
    pub(super) fn remove_counters_up_to(
        &mut self,
        object: ObjectId,
        kind: CounterKind,
        amount: i32,
    ) -> i32 {
        let Ok(permanent_id) = self.lookup_current_permanent(object) else {
            return 0;
        };
        let before = self.state.permanents[permanent_id]
            .as_ref()
            .map_or(0, |permanent| permanent.counter_count(kind));
        let after = self
            .change_counter_total(permanent_id, kind, -amount.max(0))
            .unwrap_or(before);
        before - after
    }

    /// Change `kind` counters on a permanent by `delta` and return the new
    /// total, recording a removal that leaves none (CR 702.63a).
    pub(crate) fn change_counter_total(
        &mut self,
        permanent_id: PermanentId,
        kind: CounterKind,
        delta: i32,
    ) -> Option<i32> {
        let total = self.state.change_counters(permanent_id, kind, delta)?;
        if delta < 0 && total == 0 {
            self.emit(GameEvent::LastCounterRemoved {
                permanent: permanent_id,
                kind,
            });
        }
        Some(total)
    }

    /// CR 614.16 modifies placement only. Removing counters can commit
    /// directly after the previous instruction's triggers have been matched.
    pub(super) fn remove_effect_counters(&mut self, from: Affected, kind: CounterKind, count: i32) {
        let Some(event) = ProposedEvent::counter_change(from, kind, -count, None) else {
            return;
        };
        self.process_game_events();
        self.commit_single_event(&event);
    }

    pub(crate) fn change_counters(
        &mut self,
        permanent_id: PermanentId,
        kind: CounterKind,
        delta: i32,
    ) -> Result<bool, AgentError> {
        let Some(target) = self.permanent_object(permanent_id) else {
            return Ok(false);
        };
        self.apply_immediate_event(ProposedEvent::CounterChange {
            provenance: CounterProvenance::new(EventCause::Effect),
            target,
            kind,
            delta,
            by: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::state::ability::DamageKind;
    use std::collections::{BTreeMap, BTreeSet};

    use crate::{
        flow::{event::GameEvent, game::Game},
        state::{
            ability::Actor,
            game_object::{ObjectId, PlayerId},
            player::PlayerConfig,
            zone::ZoneType,
        },
    };

    use super::{
        CandidateEffect, CounterKind, CounterProvenance, DamageRecipient, DamageSource,
        DamageTransform, Decision, EventBatch, EventBinding, EventCause, ProposedDamageTarget,
        ProposedEvent, ReplacementCandidate, ReplacementEffect, ZoneEntry,
    };

    #[test]
    fn buyback_returns_only_a_resolving_paid_spell_to_its_owner() {
        use crate::{
            flow::game::CastChoices,
            state::{ability::PaymentCost, card::AdditionalCost},
        };
        let owner = PlayerId(0);
        let caster = PlayerId(1);
        for (paid, resolved_spell, destination) in [
            (true, true, ZoneType::Hand),
            (false, true, ZoneType::Graveyard),
            (true, false, ZoneType::Graveyard),
        ] {
            let mut game = Game::new(
                vec![
                    PlayerConfig::new("owner", [("Lightning Bolt".into(), 40)].into()),
                    PlayerConfig::new("caster", [("Mountain".into(), 40)].into()),
                ],
                614_927,
                false,
            );
            let card = game.library_from_top(owner).next().unwrap();
            let mut cast = CastChoices::default();
            if paid {
                cast.announced_costs.record_additional(
                    0,
                    &AdditionalCost::Buyback(PaymentCost::Life(1)),
                    1,
                );
            }
            let spell = game
                .push_spell_to_stack(
                    game.latest_appearance(card).unwrap(),
                    caster,
                    Default::default(),
                    &cast,
                )
                .unwrap();
            let arrival = game
                .move_object_with_entry(
                    spell,
                    ZoneType::Graveyard,
                    ZoneEntry {
                        resolved_spell,
                        ..Default::default()
                    },
                )
                .unwrap()
                .arrival
                .id();
            assert!(game
                .state
                .zones
                .zone_objects(destination, owner)
                .contains(arrival));
        }
    }

    fn game_with_ogre() -> (Game, crate::state::game_object::PermanentId) {
        let deck = BTreeMap::from([("Gray Ogre".to_string(), 16), ("Mountain".to_string(), 24)]);
        let mut game = Game::new(
            vec![
                PlayerConfig::new("p0", deck),
                PlayerConfig::new("p1", BTreeMap::from([("Mountain".to_string(), 40)])),
            ],
            614_900,
            false,
        );
        let permanent = game
            .scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
            .expect("scenario ogre");
        (game, permanent)
    }

    fn enter_opponents_ogre(game: &mut Game, owner: PlayerId, controller: PlayerId) -> ObjectId {
        let ogre = game
            .library_from_top(owner)
            .find(|&object| game.state[object].name == "Gray Ogre")
            .unwrap();
        game.move_object_with_entry(
            game.latest_appearance(ogre).unwrap(),
            ZoneType::Battlefield,
            ZoneEntry {
                controller: Some(controller),
                ..Default::default()
            },
        )
        .unwrap()
        .arrival
        .id()
    }

    #[test]
    fn simultaneous_token_and_card_entries_block_once_per_attacker_and_per_entrant() {
        use super::TokenSource;
        use crate::{
            flow::{
                combat::{AttackTarget, CombatState},
                turn::PhaseKind,
            },
            state::{
                ability::{Effect, TriggerCondition, TriggerSubject, TriggeredAbility},
                game_object::Target,
                predicate::CardPredicate,
            },
        };

        let (mut game, attacker) = game_with_ogre();
        let owner = PlayerId(0);
        let defender = PlayerId(1);
        let card = game
            .state
            .zones
            .zone_objects(ZoneType::Library, owner)
            .iter()
            .copied()
            .find(|&object| game.state[object].name == "Gray Ogre")
            .unwrap();
        let object = game.permanent_object(attacker).unwrap();
        game.state[object].abilities = [None, Some(CardPredicate::creature())]
            .into_iter()
            .map(|by| TriggeredAbility {
                condition: TriggerCondition::BecomesBlocked {
                    subject: TriggerSubject::This,
                    by,
                },
                intervening_if: None,
                program: vec![Effect::gain_life(1)].into(),
            })
            .collect();
        game.state.turn.current_phase = PhaseKind::Combat as usize;
        game.state.turn.current_step = 2;
        game.state.turn.turn_based_actions_complete = true;
        game.state.permanents[attacker].as_mut().unwrap().attacking = true;
        game.state.combat = Some(Box::new(CombatState {
            attack_targets: vec![(attacker, Some(AttackTarget::Player(defender)))],
            ..Default::default()
        }));

        let entry = ZoneEntry {
            blocked_attacker: Some(object),
            controller: Some(defender),
            ..Default::default()
        };
        let miss = game.zone_move_proposal(object, ZoneType::Graveyard, ZoneEntry::default());
        let card_move = game.zone_move_proposal(card, ZoneType::Battlefield, entry.clone());
        let create = ProposedEvent::CreateTokens {
            definition: Box::new(TokenSource::Registered {
                key: "token.soldier".into(),
                base_pt: None,
            }),
            controller: defender,
            count: 2,
            added: None,
            entry,
        };

        for events in [[miss.clone(), card_move.clone()], [card_move.clone(), miss]] {
            let mut branch = game.clone();
            let batch = branch.event_batch(EventBinding::None, events);
            branch.complete_immediate_batch(batch).unwrap();
            assert!(branch.state.pending_triggers.is_empty());
            assert!(branch
                .state
                .combat
                .as_ref()
                .unwrap()
                .orphaned_blockers
                .is_empty());
        }

        let batch = game.event_batch(EventBinding::None, [create, card_move]);
        let results = game.complete_immediate_batch(batch).unwrap();
        let entrants: Vec<_> = results
            .iter()
            .flat_map(|result| result.arrivals())
            .map(|object| game.lookup_current_permanent(object).unwrap())
            .collect();
        assert_eq!(entrants.len(), 3);
        let combat = game.state.combat.as_ref().unwrap();
        assert_eq!(combat.attacker_to_blockers[&attacker], entrants);
        let triggers: Vec<_> = game
            .state
            .pending_triggers
            .iter()
            .map(|trigger| (trigger.ability_index, trigger.context.unwrap()))
            .collect();
        let mut expected = vec![(0, Target::Permanent(attacker))];
        expected.extend(entrants.into_iter().map(|id| (1, Target::Permanent(id))));
        assert_eq!(triggers, expected);
    }

    #[test]
    fn zone_move_records_both_v16_identity_projections_from_one_object() {
        let (mut game, permanent) = game_with_ogre();
        let old = game.permanent_object(permanent).unwrap();
        let object = game.move_object(old, ZoneType::Hand);
        let proposal = game.zone_move_proposal(object, ZoneType::Exile, ZoneEntry::default());
        let value = serde_json::to_value(&proposal).unwrap();
        assert_eq!(value["ZoneMove"]["card"], serde_json::json!(object.slot()));
        assert_eq!(
            value["ZoneMove"]["object"],
            serde_json::json!({"entity": object.slot(), "incarnation": object.generation()})
        );
        let mut zones = crate::state::zone::ZoneManager::default();
        let entering = zones.allocate();
        let proposal = ProposedEvent::ZoneMove {
            object_id: entering,
            from: None,
            to: ZoneType::Battlefield,
            entry: ZoneEntry::default(),
        };
        assert!(serde_json::to_value(&proposal).unwrap()["ZoneMove"]["object"].is_null());
    }

    #[test]
    fn zone_move_result_separates_battlefield_lki_from_arrival() {
        let (mut game, permanent) = game_with_ogre();
        let battlefield = game.permanent_object(permanent).unwrap();
        let move_to_graveyard =
            game.zone_move_proposal(battlefield, ZoneType::Graveyard, ZoneEntry::default());
        let batch = game.event_batch(
            EventBinding::None,
            [move_to_graveyard.clone(), move_to_graveyard],
        );
        let results = game.complete_immediate_batch(batch).unwrap();
        let departed = results[0].departed().unwrap();
        let arrival = results[0].arrivals().next().unwrap();
        assert_eq!(departed.id(), battlefield);
        let lki = departed.lki(&game).unwrap();
        assert_eq!(lki.permanent, permanent);
        assert_ne!(arrival, battlefield);
        assert_eq!(game.state.zones.zone_of(arrival), Some(ZoneType::Graveyard));
        assert!(game.latest_appearance(battlefield).is_none());
        assert!(!results[1].committed);
        assert!(results[1].transition.is_none());
    }

    #[test]
    fn zone_move_result_has_no_departure_for_first_zone_entry_or_refused_move() {
        let (mut game, _) = game_with_ogre();
        let token = game
            .prepare_token("token.spirit", PlayerId(0), None)
            .unwrap();
        let entry = game.zone_move_proposal(token, ZoneType::Hand, ZoneEntry::default());
        let batch = game.event_batch(EventBinding::None, [entry]);
        let results = game.complete_immediate_batch(batch).unwrap();
        assert!(results[0].committed);
        assert!(results[0].departed().is_none());
        assert_eq!(results[0].arrivals().next(), Some(token));

        let exile = game.zone_move_proposal(token, ZoneType::Exile, ZoneEntry::default());
        let batch = game.event_batch(EventBinding::None, [exile]);
        let results = game.complete_immediate_batch(batch).unwrap();
        assert!(!results[0].committed);
        assert!(results[0].transition.is_none());
        assert_eq!(game.state.zones.zone_of(token), Some(ZoneType::Hand));
    }

    #[test]
    fn counter_history_counts_entry_and_effect_but_triggers_only_once() {
        use crate::state::ability::{
            Effect, Per, TriggerCondition, TriggerSubject, TriggeredAbility,
        };

        let (mut game, _) = game_with_ogre();
        let player = PlayerId(0);
        let ogre = game
            .library_from_top(player)
            .find(|&id| game.state[id].name == "Gray Ogre")
            .unwrap();
        game.state[ogre].abilities = vec![TriggeredAbility {
            condition: TriggerCondition::PutsCountersOn {
                who: Actor::AnyPlayer,
                kind: None,
                subject: TriggerSubject::This,
                per: Per::Object,
                players: false,
                first_this_turn: true,
            },
            intervening_if: None,
            program: vec![Effect::draw_cards(1.into())].into(),
        }];
        let mut entry = ZoneEntry::default();
        entry.counters.change(CounterKind::PlusOnePlusOne, 2);
        let target = game
            .move_object_with_entry(
                game.latest_appearance(ogre).unwrap(),
                ZoneType::Battlefield,
                entry,
            )
            .unwrap()
            .arrival
            .id();
        game.collect_waiting_triggers();
        assert_eq!(game.state.pending_triggers.len(), 1);
        assert!(game.commit_counter_change(target, CounterKind::Shield, 1, Some(player), false));
        game.collect_waiting_triggers();
        assert_eq!(game.state.pending_triggers.len(), 1);
        let history = &game.state.turn.history[0];
        assert_eq!(history.counters_put_on_creatures, 3);
        assert_eq!(history.plus_one_counters_put_on_creatures, 2);
    }

    #[test]
    fn counter_history_on_an_anthem_board_only_needs_layers_for_the_animated_land() {
        use crate::state::{
            card::{StaticAbility, StaticContinuous, StaticScope},
            effect::{EffectDuration, Modification},
            predicate::CardPredicate,
        };

        let (mut game, ogre) = game_with_ogre();
        let player = PlayerId(0);
        let creature = game.permanent_object(ogre).unwrap();
        game.state[creature]
            .statics
            .push(StaticAbility::Continuous(StaticContinuous {
                scope: StaticScope::you_control(CardPredicate::creature()),
                condition: None,
                characteristic_defining: false,
                in_zone: None,
                modifications: vec![Modification::pump(1, 1)],
            }));
        let land = game
            .scenario_force_battlefield(player, "Mountain", false)
            .unwrap();
        assert!(!game.creature_type_can_change(false));
        game.apply_continuous(
            None,
            player,
            [game.affected_permanent(land).unwrap()],
            Modification::BecomeCreature,
            EffectDuration::EndOfTurn,
        );
        assert!(!game.creature_type_can_change(true));
        assert!(game.creature_type_can_change(false));
        for target in [creature, game.permanent_object(land).unwrap()] {
            assert!(game.commit_counter_change(
                target,
                CounterKind::Shield,
                1,
                Some(player),
                false
            ));
        }
        assert_eq!(game.state.turn.history[0].counters_put_on_creatures, 2);
    }

    #[test]
    fn counter_history_excludes_creatures_that_lose_the_type_or_copy_a_land() {
        use crate::state::{
            card::CardType,
            effect::{EffectDuration, Modification},
        };

        let (mut game, ogre) = game_with_ogre();
        let player = PlayerId(0);
        let target = game.permanent_object(ogre).unwrap();
        let land = game
            .scenario_force_battlefield(player, "Mountain", false)
            .unwrap();
        let mountain = game.copiable_values(game.permanent_object(land).unwrap());
        for modification in [
            Modification::RemoveTypes(vec![CardType::Creature]),
            Modification::SetTypes {
                types: vec![CardType::Artifact],
                subtypes: vec![],
            },
            Modification::Copy(mountain.into()),
        ] {
            let mut case = game.fork_unobserved();
            case.apply_continuous(
                None,
                player,
                [case.affected_permanent(ogre).unwrap()],
                modification,
                EffectDuration::EndOfTurn,
            );
            assert!(case.commit_counter_change(
                target,
                CounterKind::Shield,
                1,
                Some(player),
                false
            ));
            assert_eq!(case.state.turn.history[0].counters_put_on_creatures, 0);
        }
    }

    #[test]
    fn counter_history_uses_creature_type_after_placement() {
        use crate::state::{
            ability::{Aggregate, Condition, ObjectProperty, ObjectSelector},
            card::{CardType, StaticAbility, StaticContinuous, StaticScope},
            effect::Modification,
        };

        let (mut game, _) = game_with_ogre();
        let player = PlayerId(1);
        let land = game
            .scenario_force_battlefield(player, "Mountain", false)
            .unwrap();
        let target = game.permanent_object(land).unwrap();
        let kind = CounterKind::PlusOnePlusOne;
        assert!(game.commit_counter_change(target, kind, 1, Some(player), false));
        let history = &game.state.turn.history[1];
        assert_eq!(history.counters_put_on_creatures, 0);
        assert_eq!(history.plus_one_counters_put_on_creatures, 0);

        game.state[target]
            .statics
            .push(StaticAbility::Continuous(StaticContinuous {
                scope: StaticScope::This,
                condition: Some(Condition::at_least(
                    ObjectSelector::This.property(ObjectProperty::Counters(kind), Aggregate::Sum),
                    2,
                )),
                characteristic_defining: false,
                in_zone: None,
                modifications: vec![Modification::AddTypes(vec![CardType::Creature])],
            }));
        assert!(!game.permanent_is_battlefield_creature(land));
        assert!(game.commit_counter_change(target, kind, 1, Some(player), false));
        let history = &game.state.turn.history[1];
        assert_eq!(history.counters_put_on_creatures, 1);
        assert_eq!(history.plus_one_counters_put_on_creatures, 1);
    }

    #[test]
    fn counter_cause_survives_replacement_and_controls_effect_only_applicability() {
        use crate::state::card::ReplacementEffect;
        use crate::state::predicate::CardPredicate;
        for cause in [EventCause::Effect, EventCause::Cost, EventCause::TurnAction] {
            for modified in [false, true] {
                let (mut game, target) = game_with_ogre();
                for (effects_only, multiplier, additional) in [(true, 2, 0), (false, 1, 1)] {
                    if !effects_only && !modified {
                        continue;
                    }
                    let source = game
                        .scenario_force_battlefield(PlayerId(0), "Mountain", true)
                        .unwrap();
                    let object = game.state.permanents[source].as_ref().unwrap().object;
                    game.state[object].replacement_effects =
                        vec![ReplacementEffect::ModifyCounters {
                            controlled_by: managym_state::ability::Actor::You,
                            effects_only,
                            kind: None,
                            predicate: CardPredicate::default(),
                            multiplier,
                            additional,
                            who: crate::state::ability::Actor::AnyPlayer,
                            divisor: 1,
                            players: false,
                        }];
                }
                let mut batch = game.event_batch(
                    EventBinding::None,
                    [ProposedEvent::CounterChange {
                        target: game.permanent_object(target).unwrap(),
                        kind: CounterKind::Loyalty,
                        delta: 1,
                        by: Some(PlayerId(0)),
                        provenance: CounterProvenance::new(cause),
                    }],
                );
                while let super::BatchProgress::Decision(decision) =
                    game.advance_event_batch(&mut batch, None).unwrap()
                {
                    let super::Decision::OrderReplacement { candidates, .. } = *decision else {
                        panic!("expected a replacement choice")
                    };
                    // Apply the unconditional +1 first when both are initially
                    // eligible. For costs/turn actions it is initially the only
                    // replacement; its result then admits the effect-only one.
                    let candidate = candidates
                        .iter()
                        .find(|candidate| {
                            matches!(
                                candidate.effect,
                                CandidateEffect::Declared(ReplacementEffect::ModifyCounters {
                                    effects_only: false,
                                    ..
                                })
                            )
                        })
                        .unwrap();
                    game.choose_replacement(&mut batch, candidate);
                }
                let expected = if modified {
                    4
                } else if cause == EventCause::Effect {
                    2
                } else {
                    1
                };
                assert_eq!(
                    game.state.permanents[target]
                        .as_ref()
                        .unwrap()
                        .counter_count(CounterKind::Loyalty),
                    expected
                );
                let ProposedEvent::CounterChange { provenance, .. } = batch.events[0].event else {
                    panic!("counter event")
                };
                assert_eq!(
                    provenance.cause, cause,
                    "replacement never rewrites cost/turn ownership"
                );
                assert_eq!(provenance.replaced, modified || cause == EventCause::Effect);
            }
        }
    }

    #[test]
    fn counter_replacement_who_scopes_to_the_player_putting_the_counters() {
        use crate::state::ability::Actor;
        use crate::state::card::ReplacementEffect;
        use crate::state::predicate::CardPredicate;
        for (by, expected) in [(PlayerId(0), 2), (PlayerId(1), 1)] {
            let (mut game, target) = game_with_ogre();
            let source = game
                .scenario_force_battlefield(PlayerId(0), "Mountain", true)
                .unwrap();
            let object = game.state.permanents[source].as_ref().unwrap().object;
            game.state[object].replacement_effects = vec![ReplacementEffect::ModifyCounters {
                controlled_by: managym_state::ability::Actor::You,
                effects_only: false,
                kind: None,
                predicate: CardPredicate::default(),
                multiplier: 1,
                additional: 1,
                who: Actor::You,
                divisor: 1,
                players: false,
            }];
            let mut batch = game.event_batch(
                EventBinding::None,
                [ProposedEvent::CounterChange {
                    target: game.permanent_object(target).unwrap(),
                    kind: CounterKind::Loyalty,
                    delta: 1,
                    by: Some(by),
                    provenance: CounterProvenance::new(EventCause::Effect),
                }],
            );
            while let super::BatchProgress::Decision(decision) =
                game.advance_event_batch(&mut batch, None).unwrap()
            {
                let super::Decision::OrderReplacement { candidates, .. } = *decision else {
                    panic!("expected a replacement choice")
                };
                game.choose_replacement(&mut batch, &candidates[0]);
            }
            assert_eq!(
                game.state.permanents[target]
                    .as_ref()
                    .unwrap()
                    .counter_count(CounterKind::Loyalty),
                expected,
                "counters put by player {by:?}"
            );
        }
    }

    #[test]
    fn exact_object_refs_gate_counter_destruction_and_zone_commits() {
        let (mut game, permanent) = game_with_ogre();
        let object_id = game.state.permanents[permanent]
            .as_ref()
            .expect("ogre")
            .object;
        let stale = game.permanent_object(permanent).expect("old object");

        let object_id = game.move_object(object_id, ZoneType::Hand);
        let object_id = game.move_object(object_id, ZoneType::Battlefield);
        let current = game.state.live(object_id).expect("new object");
        let current_permanent = game.state.permanent_of(object_id).expect("new permanent");

        assert!(!game
            .apply_immediate_event(ProposedEvent::CounterChange {
                provenance: CounterProvenance::new(EventCause::Effect),
                target: stale,
                kind: CounterKind::PlusOnePlusOne,
                delta: 2,
                by: None,
            })
            .unwrap());
        assert!(!game
            .apply_immediate_event(ProposedEvent::destroy(stale))
            .unwrap());
        assert!(!game
            .apply_immediate_event(ProposedEvent::ZoneMove {
                object_id: stale,
                from: Some(ZoneType::Battlefield),
                to: ZoneType::Exile,
                entry: ZoneEntry::default(),
            })
            .unwrap());
        assert_eq!(game.state.live(object_id), Some(current));
        assert_eq!(
            game.state.permanents[current_permanent]
                .as_ref()
                .expect("current permanent")
                .counter_count(CounterKind::PlusOnePlusOne),
            0
        );

        assert!(game
            .apply_immediate_event(ProposedEvent::CounterChange {
                provenance: CounterProvenance::new(EventCause::Effect),
                target: current,
                kind: CounterKind::PlusOnePlusOne,
                delta: 2,
                by: None,
            })
            .unwrap());
        assert_eq!(
            game.state.permanents[current_permanent]
                .as_ref()
                .expect("current permanent")
                .counter_count(CounterKind::PlusOnePlusOne),
            2
        );
        assert!(game
            .apply_immediate_event(ProposedEvent::destroy(current))
            .unwrap());
        assert_eq!(
            game.state
                .zones
                .successor(current)
                .and_then(|died| game.state.zones.zone_of(died)),
            Some(ZoneType::Graveyard)
        );
        assert!(game.object_lki(current).is_some());
    }

    #[test]
    fn damage_source_and_recipient_whose_agree_with_triggers_on_live_and_departed_sources() {
        use super::{
            CardPredicate, CardType, DamageRecipient, DamageSource, DamageTransform,
            ReplacementEffect,
        };
        use crate::state::ability::{
            Actor, DamageKind, DamageRecipientFilter, Effect, Per, TriggerCondition,
            TriggerSubject, TriggeredAbility, Whose,
        };

        let you = PlayerId(0);
        let opponent = PlayerId(1);
        let deck = BTreeMap::from([
            ("Gray Ogre".into(), 16),
            ("Lightning Bolt".into(), 8),
            ("Mountain".into(), 16),
        ]);
        let mut game = Game::new(
            vec![
                PlayerConfig::new("p0", deck.clone()),
                PlayerConfig::new("p1", deck),
            ],
            614_903,
            false,
        );
        let watcher = game
            .scenario_force_battlefield(you, "Gray Ogre", true)
            .unwrap();
        let watcher = game.permanent_object(watcher).unwrap();
        let dealer = enter_opponents_ogre(&mut game, you, opponent);

        let bolt = game
            .library_from_top(you)
            .find(|&object| game.state[object].name == "Lightning Bolt")
            .unwrap();
        let bolt = game
            .push_spell_to_stack(
                game.latest_appearance(bolt).unwrap(),
                opponent,
                Default::default(),
                &Default::default(),
            )
            .unwrap()
            .id();
        let split = Whose {
            controlled_by: Actor::Opponent,
            owned_by: Actor::You,
        };

        for (source, card_type) in [(dealer, CardType::Creature), (bolt, CardType::Instant)] {
            for departed in [false, true] {
                let mut game = game.clone();
                if departed {
                    let appearance = game.latest_appearance(source).unwrap();
                    let transition = game
                        .move_appearance(appearance, ZoneType::Graveyard)
                        .unwrap();
                    assert_eq!(transition.departed.unwrap().id(), source);
                }
                for (whose, card_type, matches) in [
                    (split, card_type, true),
                    (
                        Whose {
                            owned_by: Actor::Opponent,
                            ..split
                        },
                        card_type,
                        false,
                    ),
                    (
                        Whose {
                            controlled_by: Actor::You,
                            ..split
                        },
                        card_type,
                        false,
                    ),
                    (split, CardType::Land, false),
                ] {
                    let mut game = game.clone();
                    let predicate = CardPredicate::card_type(card_type);
                    game.state[watcher].replacement_effects =
                        vec![ReplacementEffect::ModifyDamage {
                            source: DamageSource::matching(whose, predicate.clone()),
                            recipient: DamageRecipient::player(Actor::Opponent),
                            kind: DamageKind::Any,
                            transform: DamageTransform::Double,
                        }];
                    game.state[watcher].abilities = vec![TriggeredAbility {
                        condition: TriggerCondition::DealsDamage {
                            kind: DamageKind::Any,
                            source: TriggerSubject::Matching {
                                whose,
                                predicate: Box::new(predicate),
                                another: false,
                            },
                            to: DamageRecipientFilter::Player(Actor::Opponent),
                            per: Per::Object,
                            min_amount: None,
                            max_amount: None,
                            equal_to_recipient_toughness: false,
                        },
                        intervening_if: None,
                        program: vec![Effect::gain_life(1)].into(),
                    }];
                    let life = game.state.players[1].life;
                    assert!(game
                        .apply_immediate_event(ProposedEvent::Damage {
                            source: Some(source),
                            target: ProposedDamageTarget::Player(opponent),
                            combat: false,
                            amount: 1,
                            cant_be_prevented: false,
                        })
                        .unwrap());
                    let context = (source, departed, whose, card_type);
                    assert_eq!(
                        life - game.state.players[1].life,
                        if matches { 2 } else { 1 },
                        "{context:?}"
                    );
                    assert_eq!(
                        game.state
                            .pending_triggers
                            .iter()
                            .any(|trigger| trigger.source_object() == Some(watcher)),
                        matches,
                        "{context:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn damage_source_and_recipient_whose_scope_players_and_permanents_independently() {
        use super::{
            CardPredicate, DamageRecipient, DamageSource, DamageTransform, ReplacementEffect,
        };
        use crate::state::ability::{Actor, Whose};
        use ProposedDamageTarget::{Object, Player};

        let (mut game, watcher) = game_with_ogre();
        let you = PlayerId(0);
        let opponent = PlayerId(1);
        let watcher = game.permanent_object(watcher).unwrap();
        let stolen = enter_opponents_ogre(&mut game, you, opponent);
        let opposing = game.create_token("token.soldier", opponent).unwrap();
        let opposing = game.permanent_object(opposing).unwrap();

        let split = Whose {
            controlled_by: Actor::Opponent,
            owned_by: Actor::You,
        };
        for filter in [
            DamageSource::This,
            DamageSource::Attached,
            DamageSource::controlled_by(Actor::You),
            DamageSource::matching(Whose::ANY, CardPredicate::creature()),
        ] {
            assert!(
                !game.damage_source_matches(&filter, you, watcher, None),
                "{filter:?}"
            );
        }
        let cases: [(DamageRecipient, &[(ProposedDamageTarget, bool)]); 4] = [
            (
                DamageRecipient::player(Actor::You),
                &[(Player(you), true), (Object(watcher), false)],
            ),
            (
                DamageRecipient::permanents(split, CardPredicate::creature(), false),
                &[
                    (Object(stolen), true),
                    (Object(opposing), false),
                    (Object(watcher), false),
                    (Player(you), false),
                ],
            ),
            (
                DamageRecipient::permanents(
                    Whose::owned_by(Actor::You),
                    CardPredicate::creature(),
                    true,
                ),
                &[(Object(watcher), false), (Object(stolen), true)],
            ),
            (
                DamageRecipient::player_or_permanents(
                    Actor::You,
                    split,
                    CardPredicate::creature(),
                    false,
                ),
                &[
                    (Player(you), true),
                    (Player(opponent), false),
                    (Object(stolen), true),
                ],
            ),
        ];
        for (recipient, targets) in cases {
            for &(target, matches) in targets {
                let mut game = game.clone();
                game.state.events.clear();
                game.state[watcher].replacement_effects = vec![ReplacementEffect::ModifyDamage {
                    source: DamageSource::any(),
                    recipient: recipient.clone(),
                    kind: DamageKind::Any,
                    transform: DamageTransform::Double,
                }];
                assert!(game
                    .apply_immediate_event(ProposedEvent::Damage {
                        source: None,
                        target,
                        combat: false,
                        amount: 1,
                        cant_be_prevented: false,
                    })
                    .unwrap());
                let amount = game.state.events.iter().find_map(|event| match event {
                    GameEvent::DamageDealt { amount, .. } => Some(*amount),
                    _ => None,
                });
                assert_eq!(
                    amount,
                    Some(if matches { 2 } else { 1 }),
                    "{recipient:?} on {target:?}"
                );
            }
        }
    }

    #[test]
    fn life_change_result_uses_the_applied_difference_at_the_storage_limit() {
        let (mut game, _) = game_with_ogre();
        let player = PlayerId(0);
        *game.state.life_mut(player).unwrap() = i32::MAX - 1;
        let batch = game.event_batch(EventBinding::None, [ProposedEvent::life_change(player, 3)]);
        let results = game.complete_immediate_batch(batch).unwrap();
        assert_eq!(game.state.players[0].life, i32::MAX);
        assert_eq!(results[0].life_delta, 1);
    }

    #[test]
    fn unfiltered_entry_requires_a_permanent_without_evaluating_layers() {
        let game = Game::new(
            vec![
                PlayerConfig::new("p0", BTreeMap::from([("Mountain".to_string(), 40)])),
                PlayerConfig::new("p1", BTreeMap::from([("Lightning Bolt".to_string(), 40)])),
            ],
            614_900,
            false,
        );
        let source = game.library_from_top(PlayerId(0)).next().unwrap();
        for (owner, applies) in [(PlayerId(0), true), (PlayerId(1), false)] {
            let object = game.library_from_top(owner).next().unwrap();
            let event =
                game.zone_move_proposal(object, ZoneType::Battlefield, ZoneEntry::default());
            let entry = super::ProspectiveEntry::of(&game, &event).unwrap();
            assert_eq!(
                entry.matches(&super::CardPredicate::default(), source),
                applies
            );
            assert!(entry.replacement_view.get().is_none());
        }
    }

    #[test]
    fn entry_matching_scope_uses_prospective_control_ownership_and_source_perspective() {
        use super::{CardPredicate, EntryCopyScope, EntryScope, ReplacementEffect};
        use crate::state::ability::{Actor, Condition, ObjectSelector, Whose};

        let (game, source) = game_with_ogre();
        let you = PlayerId(0);
        let opponent = PlayerId(1);
        let source = game.permanent_object(source).unwrap();
        let whose = Whose {
            controlled_by: Actor::Opponent,
            owned_by: Actor::You,
        };
        let controlled_creatures =
            ObjectSelector::each_you_control(CardPredicate::creature()).count();
        for replacement in [
            ReplacementEffect::EntersWithCounters {
                tapped_if: None,
                on: EntryScope::matching(whose, CardPredicate::default()),
                kind: CounterKind::PlusOnePlusOne,
                count: controlled_creatures.clone(),
                condition: Some(Condition::at_least(controlled_creatures, 1)),
                extra_counters: Vec::new(),
            },
            ReplacementEffect::EntersAsCopy {
                tapped: false,
                on: EntryCopyScope::matching(whose, CardPredicate::default()),
                exceptions: vec![],
                additional_counters: None,
                copied_counters: false,
                then: Vec::new(),
            },
        ] {
            let copies = matches!(replacement, ReplacementEffect::EntersAsCopy { .. });
            for (owner, controller, applies) in [
                (you, opponent, true),
                (opponent, opponent, false),
                (you, you, false),
            ] {
                let mut game = game.clone();
                game.state[source].replacement_effects = vec![replacement.clone()];
                let entrant = game
                    .library_from_top(owner)
                    .find(|&object| game.state[object].name == "Mountain")
                    .unwrap();
                let entry = game.zone_move_proposal(
                    entrant,
                    ZoneType::Battlefield,
                    ZoneEntry {
                        controller: Some(controller),
                        ..Default::default()
                    },
                );
                let batch = game.event_batch(EventBinding::None, [entry]);
                let result = &game.complete_immediate_batch(batch).unwrap()[0];
                let id = game
                    .lookup_current_permanent(result.arrivals().next().unwrap())
                    .unwrap();
                let permanent = game.state.permanents[id].as_ref().unwrap();
                assert_eq!(permanent.controller, controller);
                assert_eq!(
                    game.characteristics(id).name == "Gray Ogre",
                    applies && copies
                );
                assert_eq!(
                    permanent.counter_count(CounterKind::PlusOnePlusOne),
                    i32::from(applies && !copies)
                );
            }
        }
    }

    #[test]
    fn entry_and_other_replacement_choices_share_apnap_order() {
        use super::{BatchProgress, Decision, ReplacementEffect};
        use crate::state::ability::Actor;

        let (mut game, permanent) = game_with_ogre();
        let active = game.active_player();
        let other = game.next_player(active);
        let source = game.permanent_object(permanent).unwrap();
        game.state[source].replacement_effects = [1, 2]
            .map(|additional| ReplacementEffect::ModifyLifeGain {
                who: Actor::AnyPlayer,
                multiplier: 1,
                additional,
            })
            .to_vec();

        for entry_player in [active, other] {
            let mut game = game.clone();
            let life_player = game.next_player(entry_player);
            let entrant = game.library_from_top(life_player).next().unwrap();
            game.state[entrant].replacement_effects = vec![ReplacementEffect::enters_tapped(); 2];
            let entry = game.zone_move_proposal(
                entrant,
                ZoneType::Battlefield,
                ZoneEntry {
                    controller: Some(entry_player),
                    ..Default::default()
                },
            );
            let gain = ProposedEvent::life_change(life_player, 1);
            let events = if entry_player == active {
                [gain, entry]
            } else {
                [entry, gain]
            };
            let mut batch = game.event_batch(EventBinding::None, events);
            for (chooser, member) in [(active, 1), (other, 0)] {
                let BatchProgress::Decision(decision) =
                    game.advance_event_batch(&mut batch, None).unwrap()
                else {
                    panic!("expected competing replacements");
                };
                let Decision::OrderReplacement { player, candidates } = *decision else {
                    panic!("expected the member's replacement order");
                };
                assert_eq!(player, chooser);
                assert_eq!(batch.cursor, member);
                game.choose_replacement(&mut batch, &candidates[0]);
            }
            assert!(matches!(
                game.advance_event_batch(&mut batch, None).unwrap(),
                BatchProgress::Complete { .. }
            ));
        }
    }

    #[test]
    fn meld_and_replacement_choices_share_apnap_order() {
        use super::{Decision, EntryFace, ReplacementEffect};
        use crate::{
            cards::content_pack::default_content_pack,
            flow::decision::Frame,
            state::{
                ability::{Actor, Whose},
                predicate::CardPredicate,
            },
        };

        const FIRST: &str = "Vanille, Cheerful l'Cie";
        const SECOND: &str = "Fang, Fearless l'Cie";
        let deck = BTreeMap::from([
            (FIRST.into(), 1),
            (SECOND.into(), 1),
            ("Gray Ogre".into(), 18),
        ]);
        let mut game = Game::new(
            vec![
                PlayerConfig::new("p0", deck.clone()),
                PlayerConfig::new("p1", deck),
            ],
            614_901,
            true,
        );
        game.keep_opening_hands();
        let active = game.active_player();
        let other = game.next_player(active);
        let mut exile = |name| {
            let object = game.state.players[other.0]
                .deck
                .iter()
                .map(|&card| game.state.object_of(card))
                .find(|&object| game.state[object].name == name)
                .unwrap();
            game.move_object(object, ZoneType::Exile)
        };
        let first = exile(FIRST);
        let second = exile(SECOND);
        let primary = game.state.card_of(first).unwrap();
        let partner = game.state.card_of(second).unwrap();
        let result = default_content_pack()
            .definition_id("Ragnarok, Divine Deliverance")
            .unwrap();
        let melded = game
            .move_object_with_entry(
                game.latest_appearance(first).unwrap(),
                ZoneType::Battlefield,
                ZoneEntry {
                    face: EntryFace::Melded { partner, result },
                    ..Default::default()
                },
            )
            .unwrap()
            .arrival
            .into_id();
        let mut direct = game.clone();
        let split = direct
            .move_appearance(direct.latest_appearance(melded).unwrap(), ZoneType::Exile)
            .unwrap();
        assert_eq!(split.departed.unwrap().id(), melded);
        assert_eq!(split.arrival.id(), direct.state.object_of(primary));
        let separated = split.meld_arrival.unwrap();
        assert_eq!(separated.id(), direct.state.object_of(partner));
        assert_eq!(
            direct.state.zones.zone_of(separated.id()),
            Some(ZoneType::Exile)
        );

        let ogre = game
            .scenario_force_battlefield(active, "Gray Ogre", true)
            .unwrap();
        let creature = game.permanent_object(ogre).unwrap();
        game.state[creature].replacement_effects = vec![
            ReplacementEffect::ExileIfWouldDie {
                whose: Whose::controlled_by(Actor::You),
                damaged_by: Actor::AnyPlayer,
                predicate: CardPredicate::creature(),
                then: Vec::new(),
                linked: false,
                gain_life: 0,
            };
            2
        ];
        let mut frame = Frame::new(active, vec![]);
        frame.batch = Some(game.event_batch(
            EventBinding::Destroyed,
            [melded, creature].map(|target| ProposedEvent::destroy(target)),
        ));
        game.run_execution(frame).unwrap();
        game.tick().unwrap();

        let suspended = game.state.suspended_decision.as_ref().unwrap();
        assert!(matches!(
            &suspended.decision,
            Decision::OrderReplacement { player, candidates }
                if *player == active && candidates.len() == 2
        ));
        assert_eq!(game.action_space().unwrap().player, Some(active));
        game.step(0).unwrap();

        let suspended = game.state.suspended_decision.as_ref().unwrap();
        assert!(matches!(
            &suspended.decision,
            Decision::OrderMeldedCards { player, cards }
                if *player == other && *cards == [primary, partner]
        ));
        assert_eq!(game.action_space().unwrap().player, Some(other));
        for object in [melded, creature] {
            assert_eq!(
                game.state.zones.zone_of(object),
                Some(ZoneType::Battlefield)
            );
        }
        game.step(1).unwrap();

        assert_eq!(
            game.state
                .zones
                .zone_of(game.state.zones.successor(creature).unwrap()),
            Some(ZoneType::Exile)
        );
        assert_eq!(
            game.state
                .zones
                .zone_objects(ZoneType::Graveyard, other)
                .to_vec(),
            [game.state.object_of(primary), game.state.object_of(partner)]
        );
    }

    #[test]
    fn protection_prevents_damage_from_a_departed_changeling() {
        let controller = PlayerId(0);
        let opponent = PlayerId(1);
        let mut game = Game::new(
            vec![
                PlayerConfig::new(
                    "p0",
                    BTreeMap::from([
                        ("Gray Ogre".into(), 1),
                        ("Taurean Mauler".into(), 1),
                        ("Mountain".into(), 38),
                    ]),
                ),
                PlayerConfig::new(
                    "p1",
                    BTreeMap::from([
                        ("Katilda, Dawnhart Martyr".into(), 1),
                        ("Plains".into(), 39),
                    ]),
                ),
            ],
            614_902,
            false,
        );
        let katilda = game
            .scenario_force_battlefield(opponent, "Katilda, Dawnhart Martyr", true)
            .unwrap();
        let target = game.permanent_object(katilda).unwrap();
        for (name, expected_damage) in [("Taurean Mauler", 0), ("Gray Ogre", 1)] {
            let permanent = game
                .scenario_force_battlefield(controller, name, true)
                .unwrap();
            let source = game.permanent_object(permanent).unwrap();
            assert!(game
                .apply_immediate_event(ProposedEvent::destroy(source))
                .unwrap());
            game.apply_immediate_event(ProposedEvent::Damage {
                source: Some(source),
                target: ProposedDamageTarget::Object(target),
                combat: false,
                amount: 1,
                cant_be_prevented: false,
            })
            .unwrap();
            assert_eq!(
                game.state.permanents[katilda].as_ref().unwrap().damage,
                expected_damage,
                "{name}"
            );
        }
    }

    #[test]
    fn coverage_attributes_granted_protection_to_akromas_memorial() {
        assert_protection_coverage("Akroma's Memorial", Some("Gray Ogre"));
    }

    #[test]
    fn coverage_attributes_player_protection_to_absolute_virtues_static() {
        assert_protection_coverage("Absolute Virtue", None);
    }

    fn assert_protection_coverage(grantor: &str, protected_creature: Option<&str>) {
        use crate::flow::ability_coverage::{AbilityKind, CoverageKey};

        let deck = BTreeMap::from([
            (grantor.into(), 4),
            ("Gray Ogre".into(), 4),
            ("Forest".into(), 32),
        ]);
        let mut game = Game::new(
            vec![
                PlayerConfig::new("p0", deck.clone()),
                PlayerConfig::new("p1", deck),
            ],
            614_902,
            true,
        );
        let protected = PlayerId(0);
        let mut permanent = |player, name: &str| {
            let id = game.scenario_force_battlefield(player, name, true).unwrap();
            game.permanent_object(id).unwrap()
        };
        let grantor = permanent(protected, grantor);
        let source = permanent(PlayerId(1), "Gray Ogre");
        let target = protected_creature.map_or(ProposedDamageTarget::Player(protected), |name| {
            ProposedDamageTarget::Object(permanent(protected, name))
        });
        game.ability_coverage = Some(Box::default());
        assert!(!game
            .apply_immediate_event(ProposedEvent::Damage {
                source: Some(source),
                target,
                combat: false,
                amount: 1,
                cant_be_prevented: false,
            })
            .unwrap());
        let key = CoverageKey(game.state[grantor].definition_id, AbilityKind::Static, 1);
        let counts = &game.ability_coverage.as_ref().unwrap().counts;
        assert_eq!(counts.len(), 1);
        assert_eq!(counts[&key].applied, 1);
    }

    #[test]
    fn temporary_damage_replacement_on_both_endpoints_applies_once() {
        use super::{
            DamageRecipient, DamageSource, DamageTransform, Modification, ReplacementEffect,
        };
        use crate::state::effect::{Affected, EffectDuration};

        let (mut game, ogre) = game_with_ogre();
        let object = game.permanent_object(ogre).unwrap();
        game.state.permanents[ogre]
            .as_mut()
            .unwrap()
            .change_counters(CounterKind::PlusOnePlusOne, 2);
        for modification in [
            Modification::LoseAllAbilities,
            Modification::replacement(ReplacementEffect::ModifyDamage {
                source: DamageSource::This,
                recipient: DamageRecipient::This,
                kind: DamageKind::Any,
                transform: DamageTransform::Double,
            }),
        ] {
            game.apply_continuous(
                None,
                PlayerId(0),
                [Affected::Object(object)],
                modification,
                EffectDuration::EndOfTurn,
            );
        }
        assert!(game
            .apply_immediate_event(ProposedEvent::Damage {
                source: Some(object),
                target: ProposedDamageTarget::Object(object),
                combat: false,
                amount: 1,
                cant_be_prevented: false,
            })
            .unwrap());
        assert_eq!(game.live_permanent(ogre).damage, 2);
        game.end_turn_modifiers();
        assert!(!game.state.effects.has_replacement());
    }

    fn damage_test_game(cards: &[&str]) -> Game {
        let mut deck: BTreeMap<_, _> = cards.iter().map(|&name| (name.into(), 2)).collect();
        deck.insert("Plains".into(), 40 - 2 * deck.len());
        Game::new(
            vec![
                PlayerConfig::new("p0", deck.clone()),
                PlayerConfig::new("p1", deck),
            ],
            614_903,
            false,
        )
    }

    #[test]
    fn stacked_counter_removals_preserve_order_and_single_removal_encoding() {
        let mut game = damage_test_game(&["Magma Pummeler"]);
        let id = game
            .scenario_force_battlefield(PlayerId(0), "Magma Pummeler", true)
            .unwrap();
        let source = game.permanent_object(id).unwrap();
        let event = ProposedEvent::Damage {
            source: None,
            target: ProposedDamageTarget::Object(source),
            amount: 3,
            combat: false,
            cant_be_prevented: true,
        };
        let mut events = game.event_batch(EventBinding::None, [event]).events;
        let shield = super::ReplacedCounterRemoval {
            source,
            target: source,
            kind: CounterKind::Shield,
            amount: 1,
            then: Vec::new(),
            heal: false,
        };
        let counters = super::ReplacedCounterRemoval {
            kind: CounterKind::PlusOnePlusOne,
            amount: 3,
            ..shield.clone()
        };
        let mut encode = |removals| {
            events[0].extras.get_or_insert_default().counter_removals = removals;
            serde_json::to_value(&events).unwrap()
        };
        let empty = encode(vec![]);
        assert!(empty[0].get("counter_removal").is_none());
        assert!(empty[0].get("counter_removals").is_none());
        let single = encode(vec![shield.clone()]);
        assert_eq!(
            single[0]["counter_removal"],
            serde_json::json!({
                "source": crate::state::game_object::Exact(&source),
                "kind": CounterKind::Shield,
                "amount": 1,
                "then": [],
            })
        );
        assert!(single[0].get("counter_removals").is_none());
        assert!(single[0].get("counter_removal_targets").is_none());
        let stacked = encode(vec![shield.clone(), counters.clone()]);
        assert!(stacked[0].get("counter_removal").is_none());
        assert_eq!(
            stacked[0]["counter_removals"],
            serde_json::json!([shield, counters])
        );
        let other = game.library_from_top(PlayerId(0)).next().unwrap();
        let redirected = encode(vec![
            shield,
            super::ReplacedCounterRemoval {
                target: other,
                ..counters
            },
        ]);
        assert_eq!(
            redirected[0]["counter_removal_targets"],
            serde_json::json!(crate::state::game_object::Exact(&[source, other][..]))
        );
    }

    #[test]
    fn comeuppance_loop_draws_during_immediate_damage() {
        use crate::state::effect::{Affected, EffectDuration, Modification};

        let mut game = damage_test_game(&["Sol Ring"]);
        let mut sources = [None; 2];
        for player in [PlayerId(0), PlayerId(1)] {
            let ring = game
                .scenario_force_battlefield(player, "Sol Ring", true)
                .unwrap();
            let source = game.permanent_object(ring).unwrap();
            sources[player.0] = Some(source);
            game.apply_continuous(
                Some(source),
                player,
                [Affected::Player(player)],
                Modification::replacement(ReplacementEffect::ModifyDamage {
                    source: DamageSource::controlled_by(Actor::Opponent),
                    recipient: DamageRecipient::player(Actor::You),
                    kind: DamageKind::Any,
                    transform: DamageTransform::PreventAndRetaliate,
                }),
                EffectDuration::EndOfTurn,
            );
        }
        assert!(!game
            .apply_immediate_event(ProposedEvent::Damage {
                source: sources[0],
                target: ProposedDamageTarget::Player(PlayerId(1)),
                combat: false,
                amount: 3,
                cant_be_prevented: false,
            })
            .unwrap());
        assert!(game.state.mandatory_loop_draw());
    }

    fn assert_duplicate_damage_replacements(
        game: &mut Game,
        event: ProposedEvent,
        transform: DamageTransform,
        amount: i32,
        applied: usize,
    ) {
        let candidates = game.collect_replacements(&event, None, None);
        assert_eq!(candidates.len(), 2);
        assert!(candidates
            .iter()
            .all(|c| c.damage_transform() == Some(&transform)));
        assert_ne!(candidates[0].identity, candidates[1].identity);
        let mut batch = game.event_batch(EventBinding::None, [event]);
        assert!(matches!(
            game.advance_event_batch(&mut batch, None).unwrap(),
            super::BatchProgress::Complete { .. }
        ));
        let expected: Vec<_> = candidates[..applied].iter().map(|c| c.identity).collect();
        assert_eq!(batch.events[0].applied.as_slice(), expected);
        assert!(matches!(
            batch.events[0].event,
            ProposedEvent::Damage { amount: dealt, .. } if dealt == amount
        ));
    }

    #[test]
    fn duplicate_doublers_apply_once_each_even_with_different_filters() {
        use crate::flow::ability_coverage::{AbilityKind, CoverageKey};

        for second in ["Twinflame Tyrant", "Gratuitous Violence"] {
            let mut game = damage_test_game(&["Gray Ogre", "Twinflame Tyrant", second]);
            let attacker = PlayerId(0);
            let source = game
                .scenario_force_battlefield(attacker, "Gray Ogre", true)
                .unwrap();
            let keys = ["Twinflame Tyrant", second].map(|name| {
                let permanent = game
                    .scenario_force_battlefield(attacker, name, true)
                    .unwrap();
                let object = game.permanent_object(permanent).unwrap();
                CoverageKey(
                    game.state[object].definition_id,
                    AbilityKind::Replacement,
                    0,
                )
            });
            game.ability_coverage = Some(Box::default());
            let event = ProposedEvent::Damage {
                source: game.permanent_object(source),
                target: ProposedDamageTarget::Player(PlayerId(1)),
                combat: true,
                amount: 2,
                cant_be_prevented: false,
            };
            assert_duplicate_damage_replacements(&mut game, event, DamageTransform::Double, 8, 2);
            let counts = &game.ability_coverage.as_ref().unwrap().counts;
            for key in keys {
                assert_eq!(
                    counts[&key].applied as usize,
                    keys.iter().filter(|&&k| k == key).count()
                );
            }
        }
    }

    #[test]
    fn duplicate_player_damage_records_apply_once_each() {
        use crate::state::effect::{Affected, EffectDuration, Modification};

        let (mut game, ogre) = game_with_ogre();
        let source = game.permanent_object(ogre);
        let defender = PlayerId(1);
        for _ in 0..2 {
            game.apply_continuous(
                source,
                PlayerId(0),
                [Affected::Player(defender)],
                Modification::replacement(ReplacementEffect::ModifyDamage {
                    source: DamageSource::any(),
                    recipient: DamageRecipient::player_or_their_permanents(Actor::You),
                    kind: DamageKind::Any,
                    transform: DamageTransform::Double,
                }),
                EffectDuration::UntilYourNextTurn,
            );
        }
        let event = ProposedEvent::Damage {
            source,
            target: ProposedDamageTarget::Player(defender),
            combat: false,
            amount: 2,
            cant_be_prevented: false,
        };
        assert_duplicate_damage_replacements(&mut game, event, DamageTransform::Double, 8, 2);
    }

    #[test]
    fn duplicate_preventions_apply_until_no_damage_remains() {
        let mut game = damage_test_game(&["Daunting Defender", "Gray Ogre"]);
        let defender = game
            .scenario_force_battlefield(PlayerId(0), "Daunting Defender", true)
            .unwrap();
        game.scenario_force_battlefield(PlayerId(0), "Daunting Defender", true)
            .unwrap();
        let source = game
            .scenario_force_battlefield(PlayerId(1), "Gray Ogre", true)
            .unwrap();
        for (amount, remaining, applied) in [(3, 1, 2), (1, 0, 1)] {
            let event = ProposedEvent::Damage {
                source: game.permanent_object(source),
                target: ProposedDamageTarget::Object(game.permanent_object(defender).unwrap()),
                combat: false,
                amount,
                cant_be_prevented: false,
            };
            assert_duplicate_damage_replacements(
                &mut game,
                event,
                DamageTransform::Prevent(1),
                remaining,
                applied,
            );
        }
    }

    fn damage_order_fixture(
        effects: impl IntoIterator<Item = (DamageTransform, DamageRecipient)>,
    ) -> (Game, EventBatch) {
        let (mut game, ogre) = game_with_ogre();
        let object = game.permanent_object(ogre).unwrap();
        game.state[object].replacement_effects = effects
            .into_iter()
            .map(|(transform, recipient)| ReplacementEffect::ModifyDamage {
                source: DamageSource::any(),
                recipient,
                kind: DamageKind::Any,
                transform,
            })
            .collect();
        let batch = game.event_batch(
            EventBinding::None,
            [ProposedEvent::Damage {
                source: Some(object),
                target: ProposedDamageTarget::Player(PlayerId(0)),
                combat: false,
                amount: 3,
                cant_be_prevented: false,
            }],
        );
        (game, batch)
    }

    #[test]
    fn immediate_damage_requires_a_caller_to_order_replacements() {
        let (mut game, batch) = damage_order_fixture([
            (DamageTransform::Double, DamageRecipient::any()),
            (DamageTransform::Prevent(1), DamageRecipient::any()),
        ]);
        let life = game.state.players[0].life;
        let error = game
            .apply_immediate_event(batch.events[0].event.clone())
            .unwrap_err();
        assert!(error.0.contains("retained caller"));
        assert_eq!(game.state.players[0].life, life);
        assert!(game.state.suspended_decision.is_none());
    }

    #[cfg(feature = "benchmark")]
    #[test]
    #[ignore = "process-wide allocation counter, run alone with --test-threads 1"]
    fn single_hit_batch_adds_no_allocations() {
        for double in [false, true] {
            let warmed = || {
                let (mut game, batch) = damage_order_fixture(double.then(|| {
                    (
                        DamageTransform::Double,
                        DamageRecipient::player(Actor::AnyPlayer),
                    )
                }));
                let hit = batch.events[0].event.clone();
                game.enter_unobserved_playout();
                assert!(game.apply_immediate_event(hit.clone()).unwrap());
                (game, hit)
            };
            // Debug builds independently recompute the layer board after
            // writes. Measure that cost with the same hit already settled.
            let baseline = if cfg!(debug_assertions) {
                let (mut direct, mut settled) = warmed();
                if let ProposedEvent::Damage { amount, .. } = &mut settled {
                    if double {
                        *amount *= 2;
                    }
                }
                crate::allocator::start();
                let result = direct.commit_single_event(&settled);
                let traffic = crate::allocator::stop();
                assert!(result.committed);
                traffic
            } else {
                (0, 0)
            };
            let (mut game, hit) = warmed();
            let life = game.state.players[0].life;
            crate::allocator::start();
            let committed = game.apply_immediate_event(hit);
            let traffic = crate::allocator::stop();
            assert!(committed.unwrap());
            assert_eq!(
                game.state.players[0].life,
                life - if double { 6 } else { 3 }
            );
            assert_eq!(traffic, baseline, "double={double}");
        }
    }

    #[test]
    fn doubling_one_hit_keeps_batch_storage_inline() {
        let (mut game, mut batch) =
            damage_order_fixture([(DamageTransform::Double, DamageRecipient::any())]);
        let life = game.state.players[0].life;
        let super::BatchProgress::Complete { results, .. } =
            game.advance_event_batch(&mut batch, None).unwrap()
        else {
            panic!("single mandatory replacement should commit")
        };
        assert!(!results.spilled());
        assert_eq!(game.state.players[0].life, life - 6);
        assert!(batch.events.resources.is_none());
        assert!(!batch.events.nodes.spilled());
        assert!(!batch.events.order.spilled());
        let hit = &batch.events[0];
        assert_eq!(hit.applied.len(), 1);
        assert!(!hit.applied.spilled());
        assert!(hit.extras.is_none());
    }

    fn damage_choices(game: &mut Game, batch: &mut EventBatch) -> Vec<ReplacementCandidate> {
        game.member_question::<false>(0, batch, None, |_, _| true)
            .map_or_else(Vec::new, |q| match q.decision {
                Decision::OrderReplacement { candidates, .. } => candidates,
                other => panic!("unexpected damage question: {other:?}"),
            })
    }

    #[test]
    fn duplicate_shields_keep_the_first_unused_identity() {
        use crate::state::effect::{Affected, EffectDuration, Modification};

        for on_player in [false, true] {
            let (mut game, mut batch) = damage_order_fixture([]);
            let event = &mut batch.events[0].event;
            let ProposedEvent::Damage { source, target, .. } = event else {
                unreachable!()
            };
            let object = source.unwrap();
            let (attachment, dealer, recipient) = if on_player {
                (
                    Affected::Player(PlayerId(0)),
                    DamageSource::Exact(object),
                    DamageRecipient::player(Actor::You),
                )
            } else {
                *source = None;
                *target = ProposedDamageTarget::Object(object);
                (
                    Affected::Object(object),
                    DamageSource::any(),
                    DamageRecipient::This,
                )
            };
            for amount in [1, 1, 2] {
                game.apply_continuous(
                    Some(object),
                    PlayerId(0),
                    [attachment],
                    Modification::replacement(ReplacementEffect::ModifyDamage {
                        source: dealer.clone(),
                        recipient: recipient.clone(),
                        kind: DamageKind::Any,
                        transform: DamageTransform::RedirectNext {
                            amount,
                            to: super::RedirectTarget::Exact(object),
                        },
                    }),
                    EffectDuration::EndOfTurn,
                );
            }
            let raw = game.collect_replacements(event, None, None);
            assert_eq!(raw.len(), 3);
            assert_eq!(
                damage_choices(&mut game, &mut batch),
                [raw[0].clone(), raw[2].clone()]
            );
            batch.events[0].applied.push(raw[0].identity);
            assert_eq!(damage_choices(&mut game, &mut batch), raw[1..]);
        }
    }

    #[test]
    fn redirection_checks_each_attachment_and_damage_source() {
        use crate::state::effect::{Affected, EffectDuration, Modification};

        let (mut game, ogre) = game_with_ogre();
        let dealer = game.permanent_object(ogre).unwrap();
        let shield = |game: &mut Game, amount| {
            game.apply_continuous(
                Some(dealer),
                PlayerId(0),
                [Affected::Player(PlayerId(0)), Affected::Player(PlayerId(1))],
                Modification::replacement(ReplacementEffect::ModifyDamage {
                    source: DamageSource::Exact(dealer),
                    recipient: DamageRecipient::player(Actor::You),
                    kind: DamageKind::Any,
                    transform: DamageTransform::RedirectNext {
                        amount,
                        to: super::RedirectTarget::Exact(dealer),
                    },
                }),
                EffectDuration::EndOfTurn,
            );
        };
        shield(&mut game, 2);
        let damage = |player, source| ProposedEvent::Damage {
            source,
            target: ProposedDamageTarget::Player(PlayerId(player)),
            amount: 2,
            combat: false,
            cant_be_prevented: true,
        };
        let mut batch = game.event_batch(
            EventBinding::None,
            [
                damage(0, Some(dealer)),
                damage(1, None),
                damage(1, Some(dealer)),
            ],
        );
        let candidate = game.sole_redirection(&batch, 0).unwrap();
        let mut allocation = game.redirection_allocation(&batch, 0, &candidate).unwrap();
        assert_eq!(
            allocation
                .recipients
                .iter()
                .map(|r| r.member)
                .collect::<Vec<_>>(),
            [super::EventId(0), super::EventId(2)]
        );

        assert!(allocation.assign(1));
        game.commit_redirection(&mut batch, &allocation);
        assert_eq!(
            batch
                .events
                .iter()
                .map(|event| event.ordinal)
                .collect::<Vec<_>>(),
            [0, 0, 1, 2, 2]
        );
        // Another shield still addresses the same two hits, now at positions 0 and 3.
        shield(&mut game, 1);
        let candidate = game.sole_redirection(&batch, 0).unwrap();
        let mut second = game.redirection_allocation(&batch, 0, &candidate).unwrap();
        assert!(second
            .recipients
            .iter()
            .map(|r| r.member)
            .eq(allocation.recipients.iter().map(|r| r.member)));
        // compatibility: remove in 0.5.0 (v61 serializes positions, not slots)
        assert_eq!(
            blake3::hash(&serde_json::to_vec(&(&batch, &second)).unwrap()).to_string(),
            "55d6500178538e242a0dbc647649eabdaac87a264e4a179fd295b3c2ee7cdc92"
        );
        assert!(second.assign(0));
        game.commit_redirection(&mut batch, &second);
        assert!(
            matches!(batch.events[3].event, ProposedEvent::Damage { target: ProposedDamageTarget::Object(id), amount: 1, .. } if id == dealer)
        );
    }

    #[test]
    fn chosen_and_automatic_shares_keep_split_order_and_history() {
        use crate::state::effect::{Affected, EffectDuration, Modification};

        let (mut game, mut batch) = damage_order_fixture([]);
        let ProposedEvent::Damage {
            source: Some(dealer),
            amount,
            ..
        } = &mut batch.events[0].event
        else {
            unreachable!()
        };
        *amount = 4;
        let dealer = *dealer;
        for amount in [1, 2] {
            game.apply_continuous(
                Some(dealer),
                PlayerId(0),
                [Affected::Player(PlayerId(0))],
                Modification::replacement(ReplacementEffect::ModifyDamage {
                    source: DamageSource::any(),
                    recipient: DamageRecipient::player(Actor::You),
                    kind: DamageKind::Any,
                    transform: DamageTransform::RedirectNext {
                        amount,
                        to: super::RedirectTarget::Exact(dealer),
                    },
                }),
                EffectDuration::EndOfTurn,
            );
        }
        let super::BatchProgress::Decision(decision) =
            game.advance_event_batch(&mut batch, None).unwrap()
        else {
            panic!("expected a choice of shields")
        };
        let Decision::OrderReplacement { candidates, .. } = *decision else {
            panic!("expected a replacement order")
        };
        let first = candidates
            .iter()
            .find(|c| {
                matches!(
                    c.damage_transform(),
                    Some(DamageTransform::RedirectNext { amount: 1, .. })
                )
            })
            .unwrap();
        game.choose_replacement(&mut batch, first);
        assert!(matches!(
            game.advance_event_batch(&mut batch, None).unwrap(),
            super::BatchProgress::Complete { .. }
        ));
        let hits = batch
            .events
            .iter()
            .map(|hit| {
                let ProposedEvent::Damage { target, amount, .. } = hit.event else {
                    unreachable!()
                };
                (target, amount, hit.applied.len())
            })
            .collect::<Vec<_>>();
        assert_eq!(
            hits,
            [
                (ProposedDamageTarget::Player(PlayerId(0)), 1, 2),
                (ProposedDamageTarget::Object(dealer), 1, 1),
                (ProposedDamageTarget::Object(dealer), 2, 2),
            ]
        );
    }

    #[test]
    fn spending_a_redirect_reuses_layers_and_keeps_remaining_choices() {
        use crate::state::effect::{Affected, EffectDuration, Modification};

        let (mut game, mut batch) =
            damage_order_fixture([(DamageTransform::Double, DamageRecipient::any())]);
        let ProposedEvent::Damage {
            source: Some(source),
            ..
        } = batch.events[0].event
        else {
            unreachable!()
        };
        for amount in [1, 2] {
            game.apply_continuous(
                Some(source),
                PlayerId(0),
                [Affected::Player(PlayerId(0))],
                Modification::replacement(ReplacementEffect::ModifyDamage {
                    source: DamageSource::any(),
                    recipient: DamageRecipient::player(Actor::You),
                    kind: DamageKind::Any,
                    transform: DamageTransform::RedirectNext {
                        amount,
                        to: super::RedirectTarget::Exact(source),
                    },
                }),
                EffectDuration::EndOfTurn,
            );
        }
        let choices = damage_choices(&mut game, &mut batch);
        let first = choices
            .iter()
            .find(|c| {
                matches!(
                    c.damage_transform(),
                    Some(DamageTransform::RedirectNext { amount: 1, .. })
                )
            })
            .unwrap();
        let board = game.layer_board();
        game.choose_replacement(&mut batch, first);
        assert!(std::sync::Arc::ptr_eq(&board, &game.layer_board()));
        let warm = damage_choices(&mut game, &mut batch);
        assert_eq!(warm.len(), 2);
        game.state.invalidate_all();
        assert_eq!(board, game.layer_board());
        assert_eq!(warm, damage_choices(&mut game, &mut batch));
    }

    #[test]
    fn damage_substitution_only_spends_prevent_next_when_prevention_wins() {
        use crate::state::effect::{Affected, EffectDuration, Modification};

        let replace = DamageTransform::ReplaceWithCounters(CounterKind::Poison);
        let shield = DamageTransform::PreventNext { then: vec![] };
        for first in [&replace, &shield] {
            let (mut game, mut batch) =
                damage_order_fixture([(replace.clone(), DamageRecipient::any())]);
            let ProposedEvent::Damage { source, .. } = batch.events[0].event else {
                unreachable!()
            };
            game.apply_continuous(
                source,
                PlayerId(0),
                [Affected::Player(PlayerId(0))],
                Modification::replacement(ReplacementEffect::ModifyDamage {
                    source: DamageSource::any(),
                    recipient: DamageRecipient::player(Actor::You),
                    kind: DamageKind::Any,
                    transform: shield.clone(),
                }),
                EffectDuration::EndOfTurn,
            );

            let choices = damage_choices(&mut game, &mut batch);
            let choice = choices
                .iter()
                .find(|c| c.damage_transform() == Some(first))
                .unwrap();
            game.choose_replacement(&mut batch, choice);
            assert!(damage_choices(&mut game, &mut batch).is_empty());
            assert_eq!(game.state.effects.has_replacement(), first == &replace);
            assert_eq!(
                batch.events[0].extras().reflexive.is_some(),
                first == &shield
            );
            assert_eq!(
                matches!(
                    batch.events[0].event,
                    ProposedEvent::PlayerCounterChange { delta: 3, .. }
                ),
                first == &replace
            );
        }
    }

    #[test]
    fn damage_substitution_rechecks_placement_before_simultaneous_lifelink() {
        use crate::state::{
            card::Restriction,
            effect::{Affected, EffectDuration, Modification},
        };
        for (prohibited, expected) in [(false, 2), (true, 0)] {
            let (mut game, ogre) = game_with_ogre();
            let target = game.permanent_object(ogre).unwrap();
            let cat = game
                .create_token("token.cat_1_1_w_lifelink", PlayerId(1))
                .unwrap();
            let source = game.permanent_object(cat).unwrap();
            let kind = CounterKind::MinusOneMinusOne;
            let modify_damage = |transform| ReplacementEffect::ModifyDamage {
                source: DamageSource::any(),
                recipient: DamageRecipient::This,
                kind: DamageKind::Any,
                transform,
            };
            game.state[target].replacement_effects = vec![
                modify_damage(DamageTransform::ReplaceWithCounters(kind)),
                modify_damage(DamageTransform::PreventAll),
                ReplacementEffect::ModifyCounters {
                    controlled_by: Actor::You,
                    effects_only: true,
                    who: Actor::You,
                    divisor: 1,
                    players: false,
                    kind: Some(kind),
                    predicate: Default::default(),
                    multiplier: 2,
                    additional: 0,
                },
            ];
            if prohibited {
                game.apply_continuous(
                    Some(target),
                    PlayerId(0),
                    [Affected::Object(target)],
                    Modification::Restriction(Restriction::CantHaveCountersPutOnIt),
                    EffectDuration::EndOfTurn,
                );
            }
            game.state.events.clear();
            let damage = |target, amount| ProposedEvent::Damage {
                source: Some(source),
                target,
                amount,
                combat: true,
                cant_be_prevented: true,
            };
            let mut batch = game.event_batch(
                EventBinding::None,
                [
                    damage(ProposedDamageTarget::Object(target), 1),
                    damage(ProposedDamageTarget::Player(PlayerId(0)), 3),
                ],
            );
            assert!(damage_choices(&mut game, &mut batch).is_empty());
            let packet = &batch.events[0];
            assert_eq!(packet.suppressed, prohibited);
            assert_eq!(packet.applied.len(), if prohibited { 1 } else { 2 });
            assert!(matches!(
                packet.event,
                ProposedEvent::CounterChange {
                    provenance: CounterProvenance {
                        cause: EventCause::TurnAction,
                        replaced: true,
                        ..
                    },
                    by: Some(PlayerId(0)),
                    ..
                }
            ));
            game.complete_immediate_batch(batch).unwrap();
            let permanent = game.state.permanents[ogre].as_ref().unwrap();
            assert_eq!(permanent.damage, 0);
            assert_eq!(permanent.counter_count(kind), expected);
            assert_eq!(game.state.players[1].life, 23);
            assert_eq!(
                game.state
                    .events
                    .iter()
                    .filter(|e| matches!(e, GameEvent::DamageDealt { .. }))
                    .count(),
                1
            );
            assert_eq!(
                game.state
                    .events
                    .iter()
                    .any(|e| matches!(e, GameEvent::CountersPut { .. })),
                !prohibited
            );
        }
    }

    fn damage_outcomes(mut game: Game, mut batch: EventBatch) -> BTreeSet<i32> {
        let choices = damage_choices(&mut game, &mut batch);
        if choices.is_empty() {
            let ProposedEvent::Damage { amount, .. } = batch.events[0].event else {
                panic!("expected damage");
            };
            return BTreeSet::from([amount]);
        }
        choices
            .iter()
            .flat_map(|choice| {
                let mut branch = game.clone();
                let mut batch = batch.clone();
                branch.choose_replacement(&mut batch, choice);
                damage_outcomes(branch, batch)
            })
            .collect()
    }

    #[test]
    fn folding_keeps_every_distinct_damage_order_outcome() {
        use DamageTransform::{Double, Prevent};

        for (transforms, offered, outcomes) in [
            (
                [Double, Double, DamageTransform::add(1.into())],
                2,
                &[13, 14, 16][..],
            ),
            ([Prevent(1), Prevent(1), Double], 2, &[2, 3, 4]),
            ([Prevent(1), Prevent(2), Double], 3, &[0, 1, 2, 3]),
        ] {
            let (mut game, mut batch) =
                damage_order_fixture(transforms.map(|t| (t, DamageRecipient::any())));
            assert_eq!(damage_choices(&mut game, &mut batch).len(), offered);
            assert_eq!(
                damage_outcomes(game, batch),
                outcomes.iter().copied().collect()
            );
        }
    }

    #[test]
    fn fixed_adds_match_audited_rounds_for_players_and_permanents() {
        for on_player in [true, false] {
            let (mut game, mut batch) = damage_order_fixture(
                (0..8).map(|_| (DamageTransform::add(1.into()), DamageRecipient::any())),
            );
            if !on_player {
                let ProposedEvent::Damage { source, target, .. } = &mut batch.events[0].event
                else {
                    unreachable!()
                };
                *target = ProposedDamageTarget::Object(source.unwrap());
            }
            let mut audit = game.clone();
            let mut reference = batch.clone();
            let mut rounds = 0;
            assert!(audit
                .member_question::<true>(0, &mut reference, None, |_, _| {
                    rounds += 1;
                    true
                })
                .is_none());
            assert_eq!(rounds, 9);
            assert!(damage_choices(&mut game, &mut batch).is_empty());
            assert_eq!(batch.events[0], reference.events[0]);
            assert!(matches!(
                batch.events[0].event,
                ProposedEvent::Damage { amount: 11, .. }
            ));
            assert!(game.commit_single_event(&batch.events[0].event).committed);
            assert!(
                audit
                    .commit_single_event(&reference.events[0].event)
                    .committed
            );
            assert!(game.state.events.iter().eq(audit.state.events.iter()));
        }
    }

    #[test]
    fn fixed_adds_fold_only_when_equal() {
        use DamageTransform::{Double, Prevent};
        let add = |n: i32| DamageTransform::add(n.into());
        for (transforms, offered, outcomes) in [
            (vec![add(1), add(1)], 0, &[5][..]),
            (vec![add(1), add(2)], 2, &[6]),
            (vec![add(1), add(1), Double], 2, &[8, 9, 10]),
            (vec![add(1), add(1), Prevent(1)], 2, &[4]),
        ] {
            let (mut game, mut batch) = damage_order_fixture(
                transforms
                    .clone()
                    .into_iter()
                    .map(|t| (t, DamageRecipient::any())),
            );
            assert_eq!(damage_choices(&mut game, &mut batch).len(), offered);
            let (game, batch) =
                damage_order_fixture(transforms.into_iter().map(|t| (t, DamageRecipient::any())));
            assert_eq!(
                damage_outcomes(game, batch),
                outcomes.iter().copied().collect()
            );
        }
    }

    /// Every distinct value `read` sees once all replacement orders are
    /// explored, and the largest number of choices offered at the first prompt.
    fn explored_outcomes(
        game: &Game,
        batch: &EventBatch,
        read: &impl Fn(&Game, &ProposedEvent) -> i32,
    ) -> (BTreeSet<i32>, usize) {
        let mut game = game.clone();
        let mut batch = batch.clone();
        let Some(question) = game.member_question::<false>(0, &mut batch, None, |_, _| true) else {
            return (BTreeSet::from([read(&game, &batch.events[0].event)]), 0);
        };
        let Decision::OrderReplacement { candidates, .. } = question.decision else {
            panic!("expected a replacement order");
        };
        let mut outcomes = BTreeSet::new();
        for choice in &candidates {
            let mut branch = game.clone();
            let mut batch = batch.clone();
            branch.choose_replacement(&mut batch, choice);
            outcomes.extend(explored_outcomes(&branch, &batch, read).0);
        }
        (outcomes, candidates.len())
    }

    fn loss_modifier(multiplier: i32, additional: i32) -> ReplacementEffect {
        ReplacementEffect::ModifyLifeLoss {
            who: Actor::You,
            multiplier,
            additional,
        }
    }

    fn damage_life_totals(mut game: Game, mut batch: EventBatch) -> BTreeSet<i32> {
        let before = game.state.players[0].life;
        let super::BatchProgress::Decision(decision) =
            game.advance_event_batch(&mut batch, None).unwrap()
        else {
            return BTreeSet::from([game.state.players[0].life]);
        };
        let Decision::OrderReplacement { player, candidates } = *decision else {
            panic!("expected replacement order")
        };
        assert_eq!(player, PlayerId(0));
        assert_eq!(game.state.players[0].life, before);
        assert_eq!(candidates.len(), 2);
        candidates
            .iter()
            .flat_map(|choice| {
                let mut branch = game.clone();
                let mut pending = batch.clone();
                branch.choose_replacement(&mut pending, choice);
                damage_life_totals(branch, pending)
            })
            .collect()
    }

    #[test]
    fn bloodletter_doubles_life_paid_and_lost_to_a_lower_total() {
        use crate::{
            flow::decision::Frame,
            state::ability::{Effect, PlayerSelector},
        };
        let mut game = damage_test_game(&["Bloodletter of Aclazotz"]);
        game.keep_opening_hands();
        game.scenario_force_battlefield(PlayerId(0), "Bloodletter of Aclazotz", true)
            .unwrap();
        game.pay_life(PlayerId(1), 2).unwrap();
        assert_eq!(game.state.players[1].life, 16);
        game.run_execution(Frame::new(
            PlayerId(0),
            vec![Effect::SetLifeTotal {
                who: PlayerSelector::EachOpponent,
                amount: 13.into(),
            }],
        ))
        .unwrap();
        assert_eq!(game.state.players[1].life, 10);
    }

    #[test]
    fn cr_616_damage_life_loss_orders_modifiers() {
        let (mut game, ogre) = game_with_ogre();
        let source = game.permanent_object(ogre).unwrap();
        game.state[source].replacement_effects = vec![loss_modifier(2, 0), loss_modifier(1, 1)];
        let batch = game.event_batch(
            EventBinding::None,
            [ProposedEvent::Damage {
                source: None,
                target: ProposedDamageTarget::Player(PlayerId(0)),
                amount: 3,
                combat: false,
                cant_be_prevented: false,
            }],
        );
        assert_eq!(damage_life_totals(game, batch), BTreeSet::from([12, 13]));
    }

    #[test]
    fn cr_616_damage_life_loss_static_floor_and_duplicate_doublers() {
        let (mut game, batch) = damage_order_fixture([]);
        let ProposedEvent::Damage {
            source: Some(source),
            ..
        } = batch.events[0].event
        else {
            unreachable!()
        };
        game.state[source].replacement_effects = vec![loss_modifier(2, 0); 2];
        game.state[source]
            .statics
            .push(crate::state::card::StaticAbility::PlayerHas {
                who: Actor::You,
                modification: Box::new(super::Modification::DamageLifeFloor),
                condition: None,
                enchanted: false,
            });
        game.scenario_set_life(PlayerId(0), 3);
        assert_eq!(
            damage_life_totals(game.clone(), batch),
            BTreeSet::from([-5, -1, 1])
        );
        game.state[source].replacement_effects.clear();
        game.change_life(PlayerId(0), -3).unwrap();
        assert_eq!(
            game.state.players[0].life, 0,
            "direct loss ignores the floor"
        );
    }

    #[test]
    fn cr_616_damage_life_loss_floor_preserves_resolved_effect_digest() {
        use crate::state::effect::{Affected, EffectDuration, Modification};
        let (mut game, ogre) = game_with_ogre();
        let source = game.permanent_object(ogre).unwrap();
        game.apply_continuous(
            Some(source),
            PlayerId(0),
            [Affected::Player(PlayerId(0))],
            Modification::DamageLifeFloor,
            EffectDuration::EndOfTurn,
        );
        let mut legacy = game.state.effects.as_slice()[0].clone();
        assert_eq!(legacy.source_object.take(), Some(source));
        let digest = game.state.deterministic_hash();
        game.state.effects = Default::default();
        game.state.effects.push(legacy);
        assert_eq!(game.state.deterministic_hash(), digest);
    }

    #[test]
    fn cr_616_damage_life_loss_command_source() {
        let (mut game, batch) = damage_order_fixture([]);
        let emblem = game.create_emblem("emblem.chandra_torch_of_defiance", PlayerId(0));
        game.state[emblem].replacement_effects = vec![loss_modifier(2, 0)];
        game.complete_immediate_batch(batch).unwrap();
        assert_eq!(game.state.players[0].life, 14);
    }

    #[test]
    fn cr_616_damage_life_loss_continuous_source() {
        use crate::state::effect::{Affected, EffectDuration, Modification};
        for conditional in [false, true] {
            let (mut game, batch) = damage_order_fixture([]);
            let ProposedEvent::Damage {
                source: Some(source),
                ..
            } = batch.events[0].event
            else {
                unreachable!()
            };
            let mut effect = loss_modifier(2, 0);
            if conditional {
                effect = ReplacementEffect::ActiveIf {
                    active_if: crate::state::ability::Condition::YourTurn,
                    effect: Box::new(effect),
                };
            }
            game.apply_continuous(
                Some(source),
                PlayerId(0),
                [Affected::Player(PlayerId(0))],
                Modification::replacement(effect),
                EffectDuration::EndOfTurn,
            );
            game.complete_immediate_batch(batch).unwrap();
            assert_eq!(
                game.state.players[0].life,
                if conditional && game.active_player() != PlayerId(0) {
                    17
                } else {
                    14
                }
            );
        }
    }

    fn life_change_fixture(delta: i32, effects: &[(i32, i32)]) -> (Game, EventBatch) {
        let (mut game, ogre) = game_with_ogre();
        let object = game.permanent_object(ogre).unwrap();
        game.state[object].replacement_effects = effects
            .iter()
            .map(|&(multiplier, additional)| {
                let who = Actor::AnyPlayer;
                if delta > 0 {
                    ReplacementEffect::ModifyLifeGain {
                        who,
                        multiplier,
                        additional,
                    }
                } else {
                    ReplacementEffect::ModifyLifeLoss {
                        who,
                        multiplier,
                        additional,
                    }
                }
            })
            .collect();
        let batch = game.event_batch(
            EventBinding::None,
            [ProposedEvent::life_change(PlayerId(0), delta)],
        );
        (game, batch)
    }

    #[test]
    fn state_based_death_propagates_an_unanswerable_exile_life_gain() {
        let (mut game, _) = life_change_fixture(2, &[(1, 1), (2, 0)]);
        let watcher = game
            .scenario_force_battlefield(PlayerId(1), "Mountain", true)
            .unwrap();
        let watcher = game.permanent_object(watcher).unwrap();
        game.state[watcher]
            .replacement_effects
            .push(ReplacementEffect::ExileIfWouldDie {
                whose: crate::state::ability::Whose::controlled_by(Actor::Opponent),
                damaged_by: Actor::AnyPlayer,
                predicate: crate::state::predicate::CardPredicate::creature(),
                then: Vec::new(),
                linked: false,
                gain_life: 1,
            });
        let victim = game
            .scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
            .unwrap();
        let life = game.state.players[1].life;
        game.state.mark_damage(victim, 3, false);
        let error = game.stabilize_before_priority().unwrap_err();
        assert!(error.0.contains("retained caller"));
        assert_eq!(game.state.players[1].life, life);
    }

    #[test]
    fn life_gain_folds_equal_modifiers_and_keeps_distinct_orders() {
        let read = |_: &Game, event: &ProposedEvent| match event {
            ProposedEvent::LifeChange { delta, .. } => *delta,
            _ => panic!("expected life change"),
        };
        for (effects, offered, outcomes) in [
            (&[(1, 1), (1, 1)][..], 0, &[4][..]),
            (&[(1, 1), (1, 2)], 2, &[5]),
            (&[(1, 1), (1, 1), (2, 0)], 2, &[6, 7, 8]),
            (&[(2, 0), (2, 0), (1, 1)], 2, &[9, 10, 12]),
        ] {
            let (game, batch) = life_change_fixture(2, effects);
            let (found, first) = explored_outcomes(&game, &batch, &read);
            assert_eq!(first, offered, "{effects:?}");
            assert_eq!(found, outcomes.iter().copied().collect(), "{effects:?}");
        }
    }

    /// CR 616.1: doubling then adding one and adding one then doubling differ
    /// (7 vs 8 for a loss of 3), so the affected player orders them; identical
    /// modifiers fold without a prompt (CR 614.5-style duplicates).
    #[test]
    fn life_loss_folds_equal_modifiers_and_offers_non_commutative_orders() {
        let read = |_: &Game, event: &ProposedEvent| match event {
            ProposedEvent::LifeChange { delta, .. } => -*delta,
            _ => panic!("expected life change"),
        };
        for (effects, offered, outcomes) in [
            (&[(2, 0), (2, 0)][..], 0, &[12][..]),
            (&[(2, 0), (1, 1)], 2, &[7, 8]),
            (&[(1, 1), (1, 1)], 0, &[5]),
        ] {
            let (game, batch) = life_change_fixture(-3, effects);
            let (found, first) = explored_outcomes(&game, &batch, &read);
            assert_eq!(first, offered, "{effects:?}");
            assert_eq!(found, outcomes.iter().copied().collect(), "{effects:?}");
        }
    }

    fn mill_fixture(
        effects: &[(i32, i32)],
        players: &[PlayerId],
        count: i32,
    ) -> (Game, EventBatch) {
        let (mut game, ogre) = game_with_ogre();
        let object = game.permanent_object(ogre).unwrap();
        game.state[object].replacement_effects = effects
            .iter()
            .map(|&(multiplier, additional)| ReplacementEffect::ModifyMill {
                who: Actor::You,
                multiplier,
                additional,
            })
            .collect();
        let batch = game.event_batch(
            EventBinding::Milled,
            players
                .iter()
                .map(|&player| ProposedEvent::Mill { player, count }),
        );
        (game, batch)
    }

    #[test]
    fn a_later_simultaneous_mill_expands_in_place() {
        let (mut game, mills) = mill_fixture(&[], &[PlayerId(0)], 2);
        let mut batch = game.event_batch(
            EventBinding::None,
            [ProposedEvent::Damage {
                source: None,
                target: ProposedDamageTarget::Player(PlayerId(1)),
                combat: false,
                amount: 1,
                cant_be_prevented: false,
            }],
        );
        batch.merge_proposals(mills);
        let hit = batch.events.order[0];
        assert!(matches!(
            game.advance_event_batch(&mut batch, None).unwrap(),
            super::BatchProgress::Complete { .. }
        ));
        assert_eq!(batch.events.order[0], hit);
        assert!(batch.events.iter().map(|node| node.ordinal).eq([0, 1, 1]));
        assert_eq!(
            game.state
                .zones
                .zone_objects(ZoneType::Graveyard, PlayerId(0))
                .len(),
            2
        );
    }

    #[test]
    fn mill_modifiers_fold_equal_copies_and_keep_distinct_orders() {
        let read = |_: &Game, event: &ProposedEvent| match event {
            ProposedEvent::Mill { count, .. } => *count,
            _ => panic!("expected mill"),
        };
        for (effects, offered, outcomes) in [
            (&[(1, 4), (1, 4)][..], 0, &[10][..]),
            (&[(1, 1), (1, 4)], 2, &[7]),
            (&[(1, 4), (1, 4), (2, 0)], 2, &[12, 16, 20]),
            (&[(2, 0), (2, 0), (1, 4)], 2, &[12, 16, 24]),
        ] {
            let (game, batch) = mill_fixture(effects, &[PlayerId(0)], 2);
            let (found, first) = explored_outcomes(&game, &batch, &read);
            assert_eq!(first, offered, "{effects:?}");
            assert_eq!(found, outcomes.iter().copied().collect(), "{effects:?}");
        }
    }

    #[test]
    fn mill_replacements_order_before_graveyard_moves() {
        let graveyard = |game: &Game, player| {
            game.state
                .zones
                .zone_objects(ZoneType::Graveyard, player)
                .len()
        };
        let (game, batch) = mill_fixture(&[(2, 0), (1, 4)], &[PlayerId(0), PlayerId(1)], 2);
        let mut asked = game.clone();
        let mut asked_batch = batch.clone();
        let super::BatchProgress::Decision(decision) =
            asked.advance_event_batch(&mut asked_batch, None).unwrap()
        else {
            panic!("competing mill modifiers must prompt");
        };
        let Decision::OrderReplacement { player, candidates } = *decision else {
            panic!("expected replacement order");
        };
        assert_eq!(player, PlayerId(0));
        assert_eq!(candidates.len(), 2);
        // No library card is named while any seat's order is pending.
        assert!(asked_batch
            .events
            .iter()
            .all(|pending| matches!(pending.event, ProposedEvent::Mill { .. })));

        let mut milled = BTreeSet::new();
        for choice in &candidates {
            let mut branch = game.clone();
            let mut batch = batch.clone();
            branch.choose_replacement(&mut batch, choice);
            let progress = branch.advance_event_batch(&mut batch, None).unwrap();
            assert!(matches!(progress, super::BatchProgress::Complete { .. }));
            assert_eq!(graveyard(&branch, PlayerId(1)), 2);
            milled.insert(graveyard(&branch, PlayerId(0)));
        }
        // Only the ogre's controller is modified: (2 + 4) * 2 or 2 * 2 + 4.
        assert_eq!(milled, BTreeSet::from([8, 12]));

        // A zero count proposes nothing; so does an empty library.
        let (_, batch) = mill_fixture(&[(2, 0)], &[PlayerId(0)], 0);
        assert!(batch.events.is_empty());
        let (mut game, _) = mill_fixture(&[(2, 0)], &[PlayerId(0)], 1);
        let library = game.library_top_objects(PlayerId(0), usize::MAX);
        for object in library {
            let _ = game.move_object_with_entry(
                game.latest_appearance(object).unwrap(),
                ZoneType::Graveyard,
                ZoneEntry::default(),
            );
        }
        assert!(game
            .event_batch(
                EventBinding::Milled,
                [ProposedEvent::Mill {
                    player: PlayerId(0),
                    count: 3
                }]
            )
            .events
            .is_empty());
    }

    #[test]
    fn mill_reduced_to_zero_stays_zero() {
        let read = |_: &Game, event: &ProposedEvent| match event {
            ProposedEvent::Mill { count, .. } => *count,
            _ => panic!("expected mill"),
        };
        // CR 614.7: a mill replaced down to nothing cannot be revived by +4.
        let (game, batch) = mill_fixture(&[(0, 0), (1, 4)], &[PlayerId(0)], 2);
        let (found, _) = explored_outcomes(&game, &batch, &read);
        assert_eq!(found, BTreeSet::from([0]));
        // A negative adjustment clamps to zero, which then ends the mill.
        let (game, batch) = mill_fixture(&[(1, -2), (1, 4)], &[PlayerId(0)], 2);
        let (found, _) = explored_outcomes(&game, &batch, &read);
        assert_eq!(found, BTreeSet::from([0, 4]));
        let (game, batch) = mill_fixture(&[(1, -5)], &[PlayerId(0)], 2);
        let (found, _) = explored_outcomes(&game, &batch, &read);
        assert_eq!(found, BTreeSet::from([0]));
    }

    fn soldiers(count: i32, controller: Option<PlayerId>) -> ProposedEvent {
        ProposedEvent::CreateTokens {
            definition: Box::new(super::TokenSource::Registered {
                key: "token.soldier".into(),
                base_pt: None,
            }),
            controller: PlayerId(0),
            count,
            added: None,
            entry: ZoneEntry {
                controller,
                ..Default::default()
            },
        }
    }

    fn token_fixture(effects: Vec<ReplacementEffect>) -> (Game, EventBatch) {
        let (mut game, ogre) = game_with_ogre();
        let object = game.permanent_object(ogre).unwrap();
        game.state[object].replacement_effects = effects;
        let batch = game.event_batch(EventBinding::None, [soldiers(1, None)]);
        (game, batch)
    }

    #[test]
    fn token_cap_fills_primary_before_added_tokens_and_binds_only_arrivals() {
        use crate::{
            flow::decision::{Frame, RootCompletion},
            state::{
                ability::{Effect, ObjectSelector},
                predicate::CardPredicate,
            },
        };
        let (mut game, ogre) = game_with_ogre();
        let player = PlayerId(0);
        let object = game.permanent_object(ogre).unwrap();
        game.state[object].replacement_effects = vec![ReplacementEffect::AddTokens {
            predicate: CardPredicate::creature(),
            token: "token.frog".into(),
            count: 1,
            per_token: true,
        }];
        let before = game.state.objects.len();
        let life = game.state.players[0].life;
        let frame = Frame::new(
            player,
            vec![
                Effect::create_tokens("token.treasure", 245),
                Effect::create_tokens("token.soldier", 3),
                Effect::gain_life(ObjectSelector::CreatedThisWay.count()),
                Effect::create_tokens("token.soldier", 1),
                Effect::gain_life(ObjectSelector::CreatedThisWay.count()),
            ],
        );
        game.run_execution(frame.with_root(RootCompletion::Continue))
            .unwrap();

        assert_eq!(game.state.players[0].life, life + 5);
        assert_eq!(game.state.objects.len(), before + 250);
        let names: Vec<_> = game
            .state
            .latest_objects()
            .skip(before + 245)
            .map(|(_, object)| object.name.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "Soldier Token",
                "Soldier Token",
                "Soldier Token",
                "Frog Token",
                "Frog Token"
            ]
        );
    }

    #[test]
    fn token_cap_counts_queued_and_phased_out_tokens_by_entry_controller() {
        let (mut game, _) = game_with_ogre();
        let owner = PlayerId(0);
        let opponent = PlayerId(1);
        let phased = game.create_token("token.soldier", opponent).unwrap();
        game.phase_out([phased]);
        let batch = game.event_batch(
            EventBinding::None,
            [
                soldiers(245, Some(opponent)),
                soldiers(20, Some(opponent)),
                soldiers(250, None),
            ],
        );
        let before = game.state.objects.len();
        let results = game.complete_immediate_batch(batch).unwrap();
        assert_eq!(results.len(), 249 + 250);
        assert_eq!(game.state.objects.len(), before + results.len());
        assert_eq!(game.battlefield_permanents(opponent).len(), 249);
        assert_eq!(game.battlefield_permanents(owner).len(), 251); // includes the Ogre
        assert!(game.create_token("token.soldier", opponent).is_none());
        let leaving = game.battlefield_permanents(opponent)[0];
        game.move_object(game.permanent_object(leaving).unwrap(), ZoneType::Graveyard);
        assert!(game.create_token("token.soldier", opponent).is_some());
    }

    #[test]
    fn immediate_creation_declines_only_the_optional_replacement() {
        let (mut game, batch) = token_fixture(vec![
            ReplacementEffect::ReplaceTokenCreation {
                predicate: Default::default(),
                with: crate::state::card::TokenReplacement::Token("token.treasure".into()),
                optional: true,
            },
            ReplacementEffect::MultiplyTokens {
                predicate: Default::default(),
                controlled_by: Actor::You,
                multiplier: 2,
            },
        ]);
        let results = game.complete_immediate_batch(batch).unwrap();
        let arrivals: Vec<_> = results
            .iter()
            .flat_map(|result| result.arrivals())
            .collect();
        assert_eq!(arrivals.len(), 2);
        for object in arrivals {
            let id = game.lookup_current_permanent(object).unwrap();
            assert!(game.characteristics(id).is_creature());
        }
        assert!(game.state.suspended_decision.is_none());
    }

    #[test]
    fn token_multipliers_fold_equal_and_keep_non_commuting_adds() {
        use crate::state::predicate::CardPredicate;
        let multiply = |multiplier| ReplacementEffect::MultiplyTokens {
            predicate: Default::default(),
            controlled_by: Actor::You,
            multiplier,
        };
        let add = || ReplacementEffect::AddTokens {
            predicate: CardPredicate::default(),
            token: "token.soldier".into(),
            count: 1,
            per_token: false,
        };
        // Tokens in the batch: the created count plus every added one.
        let read = |_: &Game, event: &ProposedEvent| match event {
            ProposedEvent::CreateTokens { count, added, .. } => {
                count
                    + added
                        .iter()
                        .flat_map(|a| a.iter())
                        .map(|(_, n)| n)
                        .sum::<i32>()
            }
            _ => panic!("expected token creation"),
        };
        for (effects, offered, outcomes) in [
            (vec![multiply(2), multiply(2)], 0, &[4][..]),
            (vec![multiply(2), multiply(3)], 2, &[6]),
            (vec![multiply(2), multiply(2), add()], 2, &[5, 6, 8]),
        ] {
            let (game, batch) = token_fixture(effects);
            let (found, first) = explored_outcomes(&game, &batch, &read);
            assert_eq!(first, offered);
            assert_eq!(found, outcomes.iter().copied().collect());
        }
    }

    fn counter_fixture(cause: EventCause, effects: &[(bool, i32, i32)]) -> (Game, EventBatch) {
        use crate::state::predicate::CardPredicate;
        let (mut game, ogre) = game_with_ogre();
        let source = game
            .scenario_force_battlefield(PlayerId(0), "Mountain", true)
            .unwrap();
        let object = game.state.permanents[source].as_ref().unwrap().object;
        game.state[object].replacement_effects = effects
            .iter()
            .map(
                |&(effects_only, multiplier, additional)| ReplacementEffect::ModifyCounters {
                    controlled_by: managym_state::ability::Actor::You,
                    effects_only,
                    kind: None,
                    predicate: CardPredicate::default(),
                    multiplier,
                    additional,
                    who: Actor::AnyPlayer,
                    divisor: 1,
                    players: false,
                },
            )
            .collect();
        let batch = game.event_batch(
            EventBinding::None,
            [ProposedEvent::CounterChange {
                target: game.permanent_object(ogre).unwrap(),
                kind: CounterKind::Loyalty,
                delta: 2,
                by: Some(PlayerId(0)),
                provenance: CounterProvenance::new(cause),
            }],
        );
        (game, batch)
    }

    #[test]
    fn counter_modifiers_fold_equal_copies_and_rerun_effects_only_each_round() {
        let read = |_: &Game, event: &ProposedEvent| match event {
            ProposedEvent::CounterChange { delta, .. } => *delta,
            _ => panic!("expected counter change"),
        };
        for (cause, effects, offered, outcomes) in [
            (
                EventCause::Cost,
                &[(false, 1, 1), (false, 1, 1)][..],
                0,
                &[4][..],
            ),
            (EventCause::Effect, &[(false, 2, 0), (true, 2, 0)], 0, &[8]),
            (
                EventCause::Effect,
                &[(false, 1, 1), (false, 1, 1), (true, 2, 0)],
                2,
                &[6, 7, 8],
            ),
            // One copy applies unprompted, then the effects-only doubler joins the offer.
            (
                EventCause::Cost,
                &[(false, 1, 1), (false, 1, 1), (true, 2, 0)],
                2,
                &[7, 8],
            ),
        ] {
            let (game, batch) = counter_fixture(cause, effects);
            let (found, first) = explored_outcomes(&game, &batch, &read);
            assert_eq!(first, offered, "{cause:?} {effects:?}");
            assert_eq!(
                found,
                outcomes.iter().copied().collect(),
                "{cause:?} {effects:?}"
            );
        }
    }

    #[test]
    fn counter_activations_are_spent_per_timestamp_and_event() {
        use crate::state::effect::{Affected, EffectDuration, Modification};

        let (mut game, batch) = counter_fixture(EventCause::Effect, &[(true, 2, 0)]);
        let event = &batch.events[0].event;
        let ProposedEvent::CounterChange { target, .. } = *event else {
            unreachable!()
        };
        let you = PlayerId(0);
        for _ in 0..2 {
            game.apply_continuous(
                Some(target),
                you,
                [Affected::Player(you)],
                Modification::replacement(ReplacementEffect::ModifyCounters {
                    controlled_by: Actor::You,
                    effects_only: false,
                    kind: Some(CounterKind::Loyalty),
                    predicate: Default::default(),
                    multiplier: 1,
                    additional: 1,
                    who: Actor::You,
                    divisor: 1,
                    players: false,
                }),
                EffectDuration::EndOfTurn,
            );
        }
        let raw = game.collect_replacements(event, None, None);
        assert_eq!(raw.len(), 3);
        for (spent, remaining) in [(1, 2), (2, 1)] {
            let live = game.collect_replacements(event, None, Some(&[raw[spent].identity]));
            assert_eq!(live.as_slice(), &[raw[0].clone(), raw[remaining].clone()]);
        }
        let (outcomes, offered) = explored_outcomes(&game, &batch, &|_, event| match event {
            ProposedEvent::CounterChange { delta, .. } => *delta,
            _ => unreachable!(),
        });
        assert_eq!(offered, 2);
        assert_eq!(outcomes, BTreeSet::from([6, 7, 8]));

        let other = game
            .scenario_force_battlefield(you, "Gray Ogre", true)
            .unwrap();
        let other = game.permanent_object(other).unwrap();
        for (kind, by, expected) in [
            (CounterKind::Loyalty, you, 6),
            (CounterKind::PlusOnePlusOne, you, 4),
            (CounterKind::Loyalty, PlayerId(1), 4),
        ] {
            let mut branch = game.clone();
            let events = [target, other].map(|target| ProposedEvent::CounterChange {
                target,
                kind,
                by: Some(by),
                delta: 2,
                provenance: CounterProvenance::new(EventCause::Effect),
            });
            let mut batch = branch.event_batch(EventBinding::None, events);
            // Apply the printed doubler first on each recipient.
            for index in 0..2 {
                batch.cursor = index;
                if let Some(question) =
                    branch.member_question::<false>(index, &mut batch, None, |_, _| true)
                {
                    let Decision::OrderReplacement { candidates, .. } = question.decision else {
                        unreachable!()
                    };
                    branch.choose_replacement(&mut batch, &candidates[0]);
                    assert!(branch
                        .member_question::<false>(index, &mut batch, None, |_, _| true)
                        .is_none());
                }
                assert!(
                    matches!(batch.events[index].event, ProposedEvent::CounterChange { delta, .. } if delta == expected)
                );
            }
        }
    }

    fn folded_len(
        game: &Game,
        event: &ProposedEvent,
        object: ObjectId,
        effects: Vec<ReplacementEffect>,
    ) -> usize {
        let mut candidates: super::Candidates = effects
            .into_iter()
            .enumerate()
            .map(|(i, e)| ReplacementCandidate::printed(object, i, e))
            .collect();
        super::fold_duplicate_candidates(event, &mut candidates, game);
        candidates.len()
    }

    #[test]
    fn battlefield_entry_counter_modifiers_fold_by_kind_only_when_several_kinds() {
        use crate::state::predicate::CardPredicate;
        let (game, ogre) = game_with_ogre();
        let object = game.permanent_object(ogre).unwrap();
        let modify = |kind| ReplacementEffect::ModifyCounters {
            controlled_by: managym_state::ability::Actor::You,
            effects_only: false,
            kind,
            predicate: CardPredicate::default(),
            multiplier: 1,
            additional: 1,
            who: Actor::AnyPlayer,
            divisor: 1,
            players: false,
        };
        let entering = |kinds: &[CounterKind]| {
            let mut entry = ZoneEntry::default();
            for kind in kinds {
                entry.counters.change(*kind, 1);
            }
            ProposedEvent::ZoneMove {
                object_id: object,
                from: None,
                to: ZoneType::Battlefield,
                entry,
            }
        };
        let single = entering(&[CounterKind::PlusOnePlusOne]);
        let several = entering(&[CounterKind::PlusOnePlusOne, CounterKind::Shield]);
        let plus = Some(CounterKind::PlusOnePlusOne);
        // One kind: a wildcard and a +1/+1 modifier touch the same counters.
        assert_eq!(
            folded_len(&game, &single, object, vec![modify(None), modify(plus)]),
            1
        );
        // Several kinds: they touch different subsets and stay distinct.
        assert_eq!(
            folded_len(&game, &several, object, vec![modify(None), modify(plus)]),
            2
        );
        assert_eq!(
            folded_len(&game, &several, object, vec![modify(plus), modify(plus)]),
            1
        );
    }

    #[test]
    fn dynamic_damage_add_never_folds() {
        let property = || {
            DamageTransform::add(crate::state::ability::EffectValue::Property {
                of: Box::new(crate::state::ability::ObjectSelector::This),
                property: crate::state::ability::ObjectProperty::Power,
                aggregate: crate::state::ability::Aggregate::Sum,
            })
        };
        let (mut game, mut batch) =
            damage_order_fixture([property(), property()].map(|t| (t, DamageRecipient::any())));
        assert_eq!(damage_choices(&mut game, &mut batch).len(), 2);
    }

    #[test]
    fn unapplied_redirect_blocks_fixed_adds_with_distinct_recipients() {
        let player_only = || DamageRecipient::player(Actor::You);
        let (mut game, mut batch) = damage_order_fixture([
            (DamageTransform::add(1.into()), player_only()),
            (DamageTransform::add(1.into()), DamageRecipient::any()),
            (DamageTransform::RedirectToSource, DamageRecipient::any()),
        ]);
        assert_eq!(damage_choices(&mut game, &mut batch).len(), 3);
    }

    #[test]
    fn token_multipliers_fold_beside_replacement_of_creation() {
        use crate::state::predicate::CardPredicate;
        let (game, ogre) = game_with_ogre();
        let object = game.permanent_object(ogre).unwrap();
        let (_, batch) = token_fixture(vec![]);
        let event = batch.events[0].event.clone();
        let multiply = || ReplacementEffect::MultiplyTokens {
            predicate: Default::default(),
            controlled_by: Actor::You,
            multiplier: 2,
        };
        let replace = ReplacementEffect::ReplaceTokenCreation {
            predicate: CardPredicate::default(),
            with: crate::state::card::TokenReplacement::Token("token.soldier".into()),
            optional: false,
        };
        assert_eq!(
            folded_len(&game, &event, object, vec![multiply(), multiply(), replace]),
            2
        );
    }

    #[test]
    fn unapplied_redirect_keeps_doublers_with_different_recipients_available() {
        let player_only = || DamageRecipient::player(Actor::You);
        let (mut game, mut batch) = damage_order_fixture([
            (DamageTransform::Double, player_only()),
            (DamageTransform::Double, DamageRecipient::any()),
            (DamageTransform::add(1.into()), player_only()),
            (DamageTransform::RedirectToSource, DamageRecipient::any()),
        ]);
        assert_eq!(damage_choices(&mut game, &mut batch).len(), 4);
        // Only the broad Double followed by Add and the redirect can deal 7.
        assert_eq!(
            damage_outcomes(game, batch),
            BTreeSet::from([6, 7, 8, 12, 13, 14, 16])
        );
    }

    #[test]
    fn applied_redirect_no_longer_blocks_folding() {
        let (mut game, mut batch) = damage_order_fixture(
            [
                DamageTransform::Double,
                DamageTransform::Double,
                DamageTransform::RedirectToSource,
            ]
            .map(|t| (t, DamageRecipient::any())),
        );
        let choices = damage_choices(&mut game, &mut batch);
        assert_eq!(choices.len(), 3);
        let redirect = choices
            .iter()
            .find(|c| c.identity.definition_index == 2)
            .unwrap();
        game.choose_replacement(&mut batch, redirect);
        // The redirect still matches its new target but is already applied.
        assert!(damage_choices(&mut game, &mut batch).is_empty());
        assert_eq!(batch.events[0].applied.len(), 3);
        assert_eq!(damage_outcomes(game, batch), BTreeSet::from([12]));
    }

    #[test]
    fn prevent_all_folds_object_protection_and_printed_prevention() {
        for (defender, attacker) in [
            ("Gray Ogre", "Bloodtithe Harvester"),
            ("Chameleon Colossus", "Diregraf Ghoul"),
            ("Fog Bank", "Diregraf Ghoul"),
            ("Fog Bank", "Fog Bank"),
        ] {
            let mut game = damage_test_game(&["Akroma's Memorial", defender, attacker]);
            game.scenario_force_battlefield(PlayerId(0), "Akroma's Memorial", true)
                .unwrap();
            let defender = game
                .scenario_force_battlefield(PlayerId(0), defender, true)
                .unwrap();
            let attacker = game
                .scenario_force_battlefield(PlayerId(1), attacker, true)
                .unwrap();
            let event = ProposedEvent::Damage {
                source: game.permanent_object(attacker),
                target: ProposedDamageTarget::Object(game.permanent_object(defender).unwrap()),
                combat: true,
                amount: 2,
                cant_be_prevented: false,
            };
            assert_duplicate_damage_replacements(
                &mut game,
                event,
                DamageTransform::PreventAll,
                0,
                1,
            );
            assert_eq!(game.live_permanent(defender).damage, 0);
        }
    }

    #[test]
    fn prevent_all_keeps_first_unused_shield_in_live_rounds() {
        use crate::state::effect::{Affected, EffectDuration, Modification};

        let (mut game, ogre) = game_with_ogre();
        let dealer = game.permanent_object(ogre).unwrap();
        let defender = PlayerId(1);
        for (affected, source) in [
            (Affected::Object(dealer), DamageSource::This),
            (Affected::Player(defender), DamageSource::This),
            (Affected::Player(defender), DamageSource::Exact(dealer)),
        ] {
            game.apply_continuous(
                Some(dealer),
                defender,
                [affected],
                Modification::replacement(ReplacementEffect::ModifyDamage {
                    source,
                    recipient: DamageRecipient::any(),
                    kind: DamageKind::Any,
                    transform: DamageTransform::PreventAll,
                }),
                EffectDuration::EndOfTurn,
            );
        }
        let event = ProposedEvent::Damage {
            source: Some(dealer),
            target: ProposedDamageTarget::Player(defender),
            combat: false,
            amount: 2,
            cant_be_prevented: false,
        };
        let raw = game.collect_replacements(&event, None, None);
        assert_eq!(raw.len(), 3);
        for (index, expected) in raw.iter().enumerate() {
            let applied: Vec<_> = raw[..index].iter().map(|r| r.identity).collect();
            let mut live = game.collect_replacements(&event, None, Some(&applied));
            live.retain(|r| !applied.contains(&r.identity));
            assert_eq!(live.len(), 1);
            assert_eq!(live[0].identity, expected.identity);
        }
    }

    #[test]
    fn prevent_all_folds_overlapping_player_protection_records() {
        use crate::state::card::{SourceQuality, StaticAbility};
        use crate::state::effect::{Affected, EffectDuration, Modification};

        let (mut game, ogre) = game_with_ogre();
        let defender = PlayerId(1);
        for _ in 0..2 {
            game.apply_continuous(
                None,
                defender,
                [Affected::Player(defender)],
                Modification::GrantStatic(Box::new(StaticAbility::Protection(
                    SourceQuality::Everything,
                ))),
                EffectDuration::UntilYourNextTurn,
            );
        }
        let event = ProposedEvent::Damage {
            source: game.permanent_object(ogre),
            target: ProposedDamageTarget::Player(defender),
            combat: false,
            amount: 2,
            cant_be_prevented: false,
        };
        assert_duplicate_damage_replacements(&mut game, event, DamageTransform::PreventAll, 0, 1);
        assert_eq!(game.state.players[defender.0].life, 20);
    }

    #[test]
    fn prevent_all_keeps_the_choice_to_spend_a_shield_counter() {
        use super::{BatchProgress, Decision};

        let mut game =
            damage_test_game(&["Akroma's Memorial", "Gray Ogre", "Bloodtithe Harvester"]);
        let defender = PlayerId(0);
        game.scenario_force_battlefield(defender, "Akroma's Memorial", true)
            .unwrap();
        let ogre = game
            .scenario_force_battlefield(defender, "Gray Ogre", true)
            .unwrap();
        let harvester = game
            .scenario_force_battlefield(PlayerId(1), "Bloodtithe Harvester", true)
            .unwrap();
        game.change_counters(ogre, CounterKind::Shield, 1).unwrap();
        let event = ProposedEvent::Damage {
            source: game.permanent_object(harvester),
            target: ProposedDamageTarget::Object(game.permanent_object(ogre).unwrap()),
            combat: true,
            amount: 2,
            cant_be_prevented: false,
        };
        let mut batch = game.event_batch(EventBinding::None, [event]);
        let BatchProgress::Decision(decision) = game.advance_event_batch(&mut batch, None).unwrap()
        else {
            panic!("expected a choice between protection and the shield counter");
        };
        let Decision::OrderReplacement { player, candidates } = *decision else {
            panic!("expected replacement order");
        };
        assert_eq!(player, defender);
        let [protection, shield] = candidates.as_slice() else {
            panic!("expected one protection and one shield");
        };
        assert_eq!(
            protection.damage_transform(),
            Some(&DamageTransform::PreventAll)
        );
        assert!(shield
            .damage_transform()
            .is_some_and(|t| t.applies_when_unpreventable()));
        for (choice, remaining_shields) in [(protection, 1), (shield, 0)] {
            let mut branch = game.clone();
            let mut batch = batch.clone();
            branch.choose_replacement(&mut batch, choice);
            assert!(matches!(
                branch.advance_event_batch(&mut batch, None).unwrap(),
                BatchProgress::Complete { .. }
            ));
            assert_eq!(batch.events[0].applied.as_slice(), [choice.identity]);
            let ogre = branch.live_permanent(ogre);
            assert_eq!(ogre.damage, 0);
            assert_eq!(ogre.counter_count(CounterKind::Shield), remaining_shields);
        }
    }

    #[test]
    fn fog_bank_prevents_only_combat_damage_at_its_own_endpoints() {
        use super::BatchProgress;
        let deck = BTreeMap::from([("Fog Bank".into(), 20), ("Twinflame Tyrant".into(), 20)]);
        let mut game = Game::new(
            vec![
                PlayerConfig::new("p0", deck.clone()),
                PlayerConfig::new("p1", deck),
            ],
            614901,
            false,
        );
        let fog = game
            .scenario_force_battlefield(PlayerId(1), "Fog Bank", true)
            .unwrap();
        game.state.permanents[fog]
            .as_mut()
            .unwrap()
            .change_counters(CounterKind::PlusOnePlusOne, 1);
        let power = game.characteristics(fog).pt().0;
        assert_eq!(power, 1);
        let cat = game
            .create_token("token.cat_1_1_w_lifelink", PlayerId(0))
            .unwrap();
        let other = game
            .create_token("token.cat_1_1_w_lifelink", PlayerId(1))
            .unwrap();
        let damage = |source, target, combat, amount| ProposedEvent::Damage {
            source: Some(source),
            target: ProposedDamageTarget::Object(target),
            combat,
            amount,
            cant_be_prevented: false,
        };
        for (source, target, combat, amount, expected) in [
            (fog, cat, true, power, 0),
            (cat, fog, true, 1, 0),
            (fog, cat, false, power, 1),
            (cat, fog, false, 1, 1),
            (cat, other, true, 1, 1),
        ] {
            let mut branch = game.clone();
            branch
                .apply_immediate_event(damage(
                    game.permanent_object(source).unwrap(),
                    game.permanent_object(target).unwrap(),
                    combat,
                    amount,
                ))
                .unwrap();
            assert_eq!(
                branch.state.permanents[target].as_ref().unwrap().damage,
                expected
            );
            assert_eq!(
                branch.state.players[0].life,
                20 + if source == cat { expected } else { 0 }
            );
        }

        let tyrant = game
            .scenario_force_battlefield(PlayerId(0), "Twinflame Tyrant", true)
            .unwrap();
        let fog_object = game.permanent_object(fog).unwrap();
        let tyrant_object = game.permanent_object(tyrant).unwrap();
        let proposal = damage(game.permanent_object(cat).unwrap(), fog_object, true, 1);
        let mut batch = game.event_batch(EventBinding::None, [proposal.clone()]);
        let BatchProgress::Decision(decision) = game.advance_event_batch(&mut batch, None).unwrap()
        else {
            panic!("competing prevention and doubling")
        };
        let super::Decision::OrderReplacement { player, candidates } = *decision else {
            panic!("replacement order expected")
        };
        assert_eq!(player, PlayerId(1));
        assert_eq!(candidates.len(), 2);
        assert_eq!(batch.events[0].event, proposal);
        assert!(batch.events[0].applied.is_empty());
        let fog_effect = candidates
            .iter()
            .find(|c| c.source() == fog_object)
            .unwrap();
        let double = candidates
            .iter()
            .find(|c| c.source() == tyrant_object)
            .unwrap();
        for (choice, intermediate, identities) in [
            (fog_effect, 0, vec![fog_effect.identity]),
            (double, 2, vec![double.identity, fog_effect.identity]),
        ] {
            let mut branch = game.clone();
            let mut pending = batch.clone();
            branch.choose_replacement(&mut pending, choice);
            assert!(
                matches!(pending.events[0].event, ProposedEvent::Damage { amount, .. } if amount == intermediate)
            );
            assert_eq!(pending.events[0].applied.as_slice(), [choice.identity]);
            let BatchProgress::Complete { followups, .. } =
                branch.advance_event_batch(&mut pending, None).unwrap()
            else {
                panic!("replacement order must complete")
            };
            assert!(followups.is_empty());
            assert_eq!(pending.events[0].applied.as_slice(), identities);
            assert!(matches!(
                pending.events[0].event,
                ProposedEvent::Damage { amount: 0, .. }
            ));
            assert_eq!(branch.state.permanents[fog].as_ref().unwrap().damage, 0);
            assert_eq!(branch.state.players[0].life, 20);
        }
    }

    #[test]
    fn pridemate_triggers_once_per_lifelink_source_in_a_damage_batch() {
        use super::ProposedDamageTarget;
        let player = PlayerId(0);
        let deck = BTreeMap::from([("Ajani's Pridemate".into(), 20), ("Plains".into(), 20)]);
        for distinct in [false, true] {
            let mut game = Game::new(
                vec![
                    PlayerConfig::new("p0", deck.clone()),
                    PlayerConfig::new("p1", deck.clone()),
                ],
                614900,
                false,
            );
            let mate = game
                .scenario_force_battlefield(player, "Ajani's Pridemate", true)
                .unwrap();
            let mate_object = game.permanent_object(mate).unwrap();
            let mut cat = |owner| {
                let id = game
                    .create_token("token.cat_1_1_w_lifelink", owner)
                    .unwrap();
                game.permanent_object(id).unwrap()
            };
            let first = cat(player);
            let second = if distinct { cat(player) } else { first };
            let blocker = cat(PlayerId(1));
            game.state.events.clear();
            let damage = |source, target, amount| ProposedEvent::Damage {
                source: Some(source),
                target,
                amount,
                combat: true,
                cant_be_prevented: false,
            };
            let batch = game.event_batch(
                EventBinding::None,
                [
                    damage(first, ProposedDamageTarget::Object(blocker), 2),
                    damage(second, ProposedDamageTarget::Player(PlayerId(1)), 3),
                ],
            );
            game.complete_immediate_batch(batch).unwrap();
            let gains: Vec<_> = game
                .state
                .events
                .iter()
                .filter_map(|event| match event {
                    GameEvent::LifeChanged {
                        player: PlayerId(0),
                        old,
                        new,
                        ..
                    } if new > old => Some(new - old),
                    _ => None,
                })
                .collect();
            assert_eq!(gains, if distinct { vec![2, 3] } else { vec![5] });
            assert_eq!(game.state.players[0].life, 25);
            let triggers = &game.state.pending_triggers;
            assert_eq!(triggers.len(), gains.len());
            assert!(triggers
                .iter()
                .all(|trigger| trigger.source_object() == Some(mate_object)));
            if distinct {
                let first = triggers[0].id;
                assert!(game.flush_triggers().is_some());
                game.choose_trigger(player, first).unwrap();
            }
            assert!(game.flush_triggers().is_none());
            for _ in &gains {
                game.resolve_top_of_stack().unwrap();
            }
            let size = 2 + gains.len() as i32;
            assert_eq!(game.characteristics(mate).pt(), (size, size));
        }
    }

    #[test]
    fn direct_life_change_commits_once_and_emits_the_legacy_fact() {
        let (mut game, _) = game_with_ogre();
        game.state.events.clear();

        assert!(game
            .apply_immediate_event(ProposedEvent::life_change(PlayerId(0), -3))
            .unwrap());

        assert_eq!(game.state.players[0].life, 17);
        assert_eq!(
            game.state.events,
            vec![GameEvent::LifeChanged {
                player: PlayerId(0),
                old: 20,
                new: 17,
                gain_ordinal: 0,
            }]
        );
    }

    #[test]
    fn sacrifice_delve_checks_each_permanent_against_the_functioning_sources() {
        use crate::state::{
            ability::{Actor, Whose},
            card::{GraveyardMover, ReplacementEffect, ReplacementZone},
            effect::{Affected, EffectDuration, Modification},
            predicate::CardPredicate,
        };

        let payer = PlayerId(0);
        let (mut game, ogre) = game_with_ogre();
        let mountain = game
            .scenario_force_battlefield(payer, "Mountain", true)
            .unwrap();
        let source = game
            .scenario_force_battlefield(PlayerId(1), "Mountain", true)
            .unwrap();
        let object = game.permanent_object(source).unwrap();
        game.state[object].replacement_effects = vec![ReplacementEffect::ExileIfWouldDie {
            whose: Whose::controlled_by(Actor::Opponent),
            damaged_by: Actor::AnyPlayer,
            predicate: CardPredicate::creature(),
            then: Vec::new(),
            linked: false,
            gain_life: 0,
        }];
        let arrivals = |game: &Game| [ogre, mountain].map(game.sacrifice_feeds_graveyard(payer));
        assert_eq!(arrivals(&game), [false, true]);

        game.apply_continuous(
            None,
            PlayerId(1),
            [Affected::Object(object)],
            Modification::LoseAllAbilities,
            EffectDuration::EndOfTurn,
        );
        assert_eq!(arrivals(&game), [true, true]);

        let emblem = game.create_emblem("emblem.chandra_torch_of_defiance", PlayerId(1));
        game.state[emblem].replacement_effects = vec![ReplacementEffect::GraveyardInstead {
            what: GraveyardMover::all_cards(CardPredicate::creature()),
            to: ReplacementZone::Exile,
            counter: None,
            linked: false,
        }];
        assert_eq!(arrivals(&game), [false, true]);
        game.state.permanents[mountain]
            .as_mut()
            .unwrap()
            .change_counters(CounterKind::Finality, 1);
        assert_eq!(arrivals(&game), [false, false]);
    }

    #[test]
    fn creature_replacements_distinguish_owner_and_controller_even_after_departure() {
        use super::{CardPredicate, ReplacementEffect};
        use crate::state::ability::{
            Actor::{AnyPlayer, Opponent, You},
            Whose,
        };

        let (mut game, ogre) = game_with_ogre();
        let owner = PlayerId(0);
        let controller = PlayerId(1);
        game.commit_control_change(ogre, controller, None, None);
        let target = game.permanent_object(ogre).unwrap();
        let watcher = game
            .scenario_force_battlefield(owner, "Mountain", true)
            .unwrap();
        let source = game.permanent_object(watcher).unwrap();
        let connive = ProposedEvent::Connive {
            count: 1,
            conniver: target,
            controller,
        };
        for (owned_by, controlled_by, applies) in [
            (AnyPlayer, AnyPlayer, true),
            (You, AnyPlayer, true),
            (Opponent, AnyPlayer, false),
            (AnyPlayer, Opponent, true),
            (AnyPlayer, You, false),
            (You, Opponent, true),
            (Opponent, Opponent, false),
            (You, You, false),
        ] {
            let whose = Whose {
                owned_by,
                controlled_by,
            };
            let mut branch = game.clone();
            branch.state[source].replacement_effects = vec![
                ReplacementEffect::ExileIfWouldDie {
                    whose,
                    damaged_by: Actor::AnyPlayer,
                    predicate: CardPredicate::creature(),
                    then: vec![],
                    linked: false,
                    gain_life: 0,
                },
                ReplacementEffect::ConniveInstead {
                    whose,
                    predicate: CardPredicate::creature(),
                    effects: vec![],
                },
            ];
            let expected = usize::from(applies);
            assert_eq!(
                branch.collect_replacements(&connive, None, None).len(),
                expected,
                "live conniver with {whose:?}"
            );

            let batch = branch.event_batch(EventBinding::Deaths, [ProposedEvent::destroy(target)]);
            let results = branch.complete_immediate_batch(batch).unwrap();
            let arrival = results[0].arrivals().next().unwrap();
            let destination = if applies {
                ZoneType::Exile
            } else {
                ZoneType::Graveyard
            };
            assert_eq!(
                branch.state.zones.zone_of(arrival),
                Some(destination),
                "{whose:?}"
            );

            assert_eq!(
                branch.collect_replacements(&connive, None, None).len(),
                expected,
                "departed conniver with {whose:?}"
            );
        }
    }

    #[test]
    fn death_to_exile_effects_and_finality_share_replacement_pipeline() {
        use super::{BatchProgress, Decision};
        use crate::state::{
            ability::{Actor, Whose},
            card::ReplacementEffect,
            effect::{Affected, EffectDuration, Modification},
            predicate::CardPredicate,
        };

        // Single finality counter auto-applies through collect_replacements and exiles.
        let (mut game, ogre) = game_with_ogre();
        let object = game.permanent_object(ogre).unwrap();
        game.state.permanents[ogre]
            .as_mut()
            .unwrap()
            .change_counters(CounterKind::Finality, 1);
        let batch = game.event_batch(EventBinding::Deaths, [ProposedEvent::destroy(object)]);
        assert!(
            matches!(
                batch.events[0].event,
                ProposedEvent::ZoneMove {
                    to: ZoneType::Graveyard,
                    ..
                }
            ),
            "normalize_proposal leaves death replacement to collect_replacements"
        );
        let results = game.complete_immediate_batch(batch).unwrap();
        let exiled = results[0].arrivals().next().unwrap();
        assert_eq!(game.state.zones.zone_of(exiled), Some(ZoneType::Exile));

        // A temporary death replacement and a printed replacement compete (CR 616.1).
        let (mut game, ogre) = game_with_ogre();
        let object = game.permanent_object(ogre).unwrap();
        game.apply_continuous(
            None,
            PlayerId(1),
            [Affected::Object(object)],
            Modification::replacement(ReplacementEffect::exile_this_instead_of_dying()),
            EffectDuration::EndOfTurn,
        );
        let watcher = game
            .scenario_force_battlefield(PlayerId(1), "Mountain", true)
            .unwrap();
        let watcher_object = game.permanent_object(watcher).unwrap();
        game.state[watcher_object].replacement_effects = vec![ReplacementEffect::ExileIfWouldDie {
            whose: Whose::controlled_by(Actor::Opponent),
            damaged_by: Actor::AnyPlayer,
            predicate: CardPredicate::creature(),
            then: Vec::new(),
            linked: false,
            gain_life: 0,
        }];
        let mut batch = game.event_batch(EventBinding::Deaths, [ProposedEvent::destroy(object)]);
        let BatchProgress::Decision(decision) = game.advance_event_batch(&mut batch, None).unwrap()
        else {
            panic!("competing death-to-exile replacements should ask OrderReplacement")
        };
        let Decision::OrderReplacement { candidates, .. } = *decision else {
            panic!("expected OrderReplacement")
        };
        assert_eq!(candidates.len(), 2);
        for candidate in &candidates {
            let mut branch = game.clone();
            let mut pending = batch.clone();
            branch.choose_replacement(&mut pending, candidate);
            let BatchProgress::Complete { results, .. } =
                branch.advance_event_batch(&mut pending, None).unwrap()
            else {
                panic!("choosing one exile replacement completes the move")
            };
            let arrival = results[0].arrivals().next().unwrap();
            assert_eq!(branch.state.zones.zone_of(arrival), Some(ZoneType::Exile));
        }
    }

    #[test]
    fn token_replacement_matches_added_tokens_and_keeps_a_non_matching_primary() {
        use super::TokenSource;
        use crate::state::{
            card::{CardType, ReplacementEffect},
            predicate::CardPredicate,
        };

        let (mut game, _) = game_with_ogre();
        let source = game
            .scenario_force_battlefield(PlayerId(0), "Mountain", true)
            .unwrap();
        let source_object = game.permanent_object(source).unwrap();
        game.state[source_object].replacement_effects =
            vec![ReplacementEffect::ReplaceTokenCreation {
                with: crate::state::card::TokenReplacement::Token("token.frog".into()),
                optional: false,
                predicate: CardPredicate::card_type(CardType::Artifact),
            }];
        let registered = |key: &str| TokenSource::Registered {
            key: key.into(),
            base_pt: None,
        };
        let batch = game.event_batch(
            EventBinding::None,
            [ProposedEvent::CreateTokens {
                definition: Box::new(registered("token.hero")),
                controller: PlayerId(0),
                count: 1,
                added: Some(Box::new(vec![(registered("token.treasure"), 1)])),
                entry: ZoneEntry::default(),
            }],
        );
        let results = game.complete_immediate_batch(batch).unwrap();
        let mut names: Vec<_> = results
            .iter()
            .flat_map(|result| result.arrivals())
            .map(|object| game.state[object].name.to_string())
            .collect();
        names.sort();
        assert_eq!(names, ["Frog Token", "Hero Token"]);
    }

    #[cfg(feature = "benchmark")]
    #[test]
    #[ignore = "process-wide allocation counter, run alone with --test-threads 1"]
    fn ordinary_graveyard_payment_lookahead_allocates_nothing() {
        let (mut game, ogre) = game_with_ogre();
        let player = PlayerId(0);
        let card = game.library_from_top(player).next().unwrap();
        let hand = game.move_object(card, ZoneType::Hand);
        let check = || {
            assert!(game.joins_graveyard_unreplaced(player, hand, ZoneType::Hand));
            assert!(game.sacrifice_feeds_graveyard(player)(ogre));
        };
        check();
        crate::allocator::start();
        check();
        assert_eq!(crate::allocator::stop(), (0, 0));
    }

    #[test]
    fn payment_lookahead_respects_player_graveyard_replacements() {
        use crate::state::{
            ability::Whose,
            card::{GraveyardMover, ReplacementZone},
            effect::{Affected, EffectDuration, Modification},
        };

        let (mut game, ogre) = game_with_ogre();
        let player = PlayerId(0);
        let card = game.library_from_top(player).next().unwrap();
        let hand = game.move_object(card, ZoneType::Hand);
        let check = |game: &Game, arrives| {
            assert_eq!(
                game.joins_graveyard_unreplaced(player, hand, ZoneType::Hand),
                arrives
            );
            assert_eq!(game.sacrifice_feeds_graveyard(player)(ogre), arrives);
        };
        assert!(!game.state.effects.has_replacement());
        check(&game, true);
        game.apply_continuous(
            game.permanent_object(ogre),
            player,
            [Affected::Player(player)],
            Modification::replacement(ReplacementEffect::GraveyardInstead {
                what: GraveyardMover::cards(Whose::owned_by(Actor::You), Default::default()),
                to: ReplacementZone::Exile,
                counter: None,
                linked: false,
            }),
            EffectDuration::EndOfTurn,
        );
        check(&game, false);
    }

    #[test]
    fn face_down_exile_matches_any_card_but_does_not_reveal_creature_type() {
        use crate::state::{
            ability::Whose,
            card::{GraveyardMover, ReplacementZone},
            effect::{Affected, EffectDuration, Modification},
            predicate::CardPredicate,
        };
        let (mut game, ogre) = game_with_ogre();
        let player = PlayerId(0);
        let next = game
            .library_from_top(player)
            .find(|&id| game.state[id].name == "Gray Ogre")
            .unwrap();
        let hidden = game
            .move_object_with_entry(
                game.latest_appearance(next).unwrap(),
                ZoneType::Exile,
                ZoneEntry {
                    face_down: true,
                    ..Default::default()
                },
            )
            .unwrap()
            .arrival
            .into_id();
        assert!(game.is_face_down_in_exile(hidden));
        for (predicate, arrives) in [
            (CardPredicate::creature(), true),
            (CardPredicate::default(), false),
        ] {
            game.apply_continuous(
                game.permanent_object(ogre),
                player,
                [Affected::Player(player)],
                Modification::replacement(ReplacementEffect::GraveyardInstead {
                    what: GraveyardMover::cards(Whose::owned_by(Actor::You), predicate),
                    to: ReplacementZone::Exile,
                    counter: None,
                    linked: false,
                }),
                EffectDuration::EndOfTurn,
            );
            assert_eq!(
                game.joins_graveyard_unreplaced(player, hidden, ZoneType::Exile),
                arrives
            );
        }
        let batch = game.event_batch(
            EventBinding::None,
            [ProposedEvent::ZoneMove {
                object_id: hidden,
                from: Some(ZoneType::Exile),
                to: ZoneType::Graveyard,
                entry: ZoneEntry::default(),
            }],
        );
        let results = game.complete_immediate_batch(batch).unwrap();
        let arrival = results[0].arrivals().next().unwrap();
        assert_eq!(game.state.zones.zone_of(arrival), Some(ZoneType::Exile));
        assert_ne!(arrival, hidden);
        assert!(game.latest_appearance(hidden).is_none());
        assert!(!game.is_face_down_in_exile(arrival));
    }

    #[test]
    fn graveyard_replacements_follow_the_spell_controller_then_the_card_owner() {
        use crate::state::{
            ability::Whose,
            card::{GraveyardMover, ReplacementZone},
            game_object::Target,
            mana::Color,
            permanent::ValueChoice,
            stack_object::TargetAnswers,
        };

        let owner = PlayerId(0);
        let caster = PlayerId(1);
        let mut game = Game::new(
            vec![
                PlayerConfig::new("owner", [("Lightning Bolt".into(), 40)].into()),
                PlayerConfig::new("caster", [("Painter's Servant".into(), 40)].into()),
            ],
            614_901,
            false,
        );
        let painter = game
            .scenario_force_battlefield(caster, "Painter's Servant", true)
            .unwrap();
        game.state.permanents[painter].as_mut().unwrap().chosen =
            Some(ValueChoice::Color(Color::Blue).into());
        let source = game.permanent_object(painter).unwrap();
        let effects = [Actor::AnyPlayer, Actor::You, Actor::Opponent].map(|actor| {
            ReplacementEffect::GraveyardInstead {
                what: GraveyardMover::cards(Whose::controlled_by(actor), Default::default()),
                to: ReplacementZone::Exile,
                counter: None,
                linked: false,
            }
        });
        game.state[source].replacement_effects = effects.to_vec();

        let card = game.library_from_top(owner).next().unwrap();
        let hand = game.move_object(card, ZoneType::Hand);
        let spell = game
            .push_spell_to_stack(
                game.latest_appearance(hand).unwrap(),
                caster,
                TargetAnswers {
                    chosen: vec![Target::Player(owner)],
                    clauses: vec![managym_state::bound_program::ClauseId::new(0, 0)],
                    ..Default::default()
                },
                &Default::default(),
            )
            .unwrap()
            .into_id();

        let mut mover = spell;
        for (chooser, scope) in [(caster, 1), (owner, 2)] {
            let proposal =
                game.zone_move_proposal(mover, ZoneType::Graveyard, ZoneEntry::default());
            let mut batch = game.event_batch(EventBinding::None, [proposal]);
            let super::BatchProgress::Decision(decision) =
                game.advance_event_batch(&mut batch, None).unwrap()
            else {
                panic!("expected competing graveyard replacements");
            };
            let Decision::OrderReplacement { player, candidates } = *decision else {
                panic!("expected replacement order");
            };
            assert_eq!(player, chooser);
            assert_eq!(
                candidates,
                [0, scope].map(|index| ReplacementCandidate::printed(
                    source,
                    index,
                    effects[index].clone()
                ))
            );
            game.choose_replacement(&mut batch, &candidates[1]);
            let super::BatchProgress::Complete { results, .. } =
                game.advance_event_batch(&mut batch, None).unwrap()
            else {
                panic!("the chosen replacement should exile the card");
            };
            let exiled = results[0].arrivals().next().unwrap();
            assert_eq!(game.state.zones.zone_of(exiled), Some(ZoneType::Exile));
            mover = game.move_object(exiled, ZoneType::Hand);
        }

        game.move_object(source, ZoneType::Exile);
        assert_eq!(game.spell_controller(mover), None);
        assert_eq!(game.spell_controller(spell), Some(caster));
        let lki = &game.state.spell_lki[&spell];
        assert_eq!(lki.colors, [Color::Red, Color::Blue].into());
        assert_eq!(lki.targets, [Target::Player(owner)]);
    }

    #[test]
    fn graveyard_mover_matching_respects_include_tokens_and_skips_spell_copies() {
        use crate::state::{
            ability::Actor,
            card::{GraveyardMover, ReplacementEffect, ReplacementZone},
            predicate::CardPredicate,
        };

        let (mut game, ogre) = game_with_ogre();
        let ogre_object = game.permanent_object(ogre).unwrap();
        let token = game.create_token("token.saproling", PlayerId(0)).unwrap();
        let token_object = game.permanent_object(token).unwrap();
        let copy_id = game.state.id_gen_mut().next_id();
        let spell_copy = game.create_spell_copy(
            game.state[ogre_object].clone(),
            copy_id,
            PlayerId(0),
            ZoneType::Stack,
        );
        let source = game
            .scenario_force_battlefield(PlayerId(0), "Mountain", true)
            .unwrap();
        let source_object = game.permanent_object(source).unwrap();

        let to_graveyard = |object_id, from| ProposedEvent::ZoneMove {
            object_id,
            from: Some(from),
            to: ZoneType::Graveyard,
            entry: ZoneEntry::default(),
        };

        // Cards-only mover (`include_tokens: false`): matches cards, never tokens or spell copies.
        game.state[source_object].replacement_effects = vec![ReplacementEffect::GraveyardInstead {
            what: GraveyardMover::all_cards(CardPredicate::default()),
            to: ReplacementZone::Exile,
            counter: None,
            linked: false,
        }];
        assert_eq!(
            game.collect_replacements(
                &to_graveyard(ogre_object, ZoneType::Battlefield),
                None,
                None
            )
            .len(),
            1
        );
        assert!(game
            .collect_replacements(
                &to_graveyard(token_object, ZoneType::Battlefield),
                None,
                None
            )
            .is_empty());
        assert!(game
            .collect_replacements(&to_graveyard(spell_copy, ZoneType::Stack), None, None)
            .is_empty());

        // Card-or-token mover (`include_tokens: true`): matches cards and tokens, never spell copies.
        game.state[source_object].replacement_effects = vec![ReplacementEffect::GraveyardInstead {
            what: GraveyardMover::cards_or_tokens_owned_by(Actor::You),
            to: ReplacementZone::Exile,
            counter: None,
            linked: false,
        }];
        assert_eq!(
            game.collect_replacements(
                &to_graveyard(ogre_object, ZoneType::Battlefield),
                None,
                None
            )
            .len(),
            1
        );
        assert_eq!(
            game.collect_replacements(
                &to_graveyard(token_object, ZoneType::Battlefield),
                None,
                None
            )
            .len(),
            1
        );
        assert!(game
            .collect_replacements(&to_graveyard(spell_copy, ZoneType::Stack), None, None)
            .is_empty());
    }
}
