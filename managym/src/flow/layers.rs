//! CR 613 evaluation over a single explicit battlefield context. Effects inspect
//! instructions, not final values, when determining dependencies. A context is
//! private derived data; it never calls `Game::characteristics`.

use crate::compiler::facts::{
    mana_ability_reads, FactMask, StateReads, ABILITIES, CARD_TYPES, COLORS, CONTROL, KEYWORDS,
    NAME, POWER, SUBTYPES, SUPERTYPES,
};
use crate::state::permission::PlayKeyword;
use crate::{
    cards::content_pack::default_content_pack,
    flow::{
        combat::AttackTarget,
        game::Game,
        history_reads::HistoryMask,
        mana::PaymentProfileBuilder,
        proposed_event::{EntryFace, ZoneEntry},
        statics::{Asker, CharacteristicDetails, Characteristics},
        value::{evaluate_value, ValueEnv},
    },
    state::{
        ability::{
            AbilityOrigin, Actor, Aggregate, BoundController, Condition, Effect, EffectValue,
            EffectiveTrigger, Except, GrantKey, ObjectProperty, ObjectSelector, PlayerQuantity,
            PlayerSelector, PropertyValue, TriggeredAbility, ValueNeeds, Whose,
        },
        card::{
            AbilityGrant, ActivatedAbilityDefinition, ActivationZone, AttachedGrant, CardType,
            CardTypes, EffectiveActivation, InheritedAbilitySource, Keyword, Keywords,
            StaticAbility, StaticScope,
        },
        effect::{CopyException, Modification},
        game_object::{
            BattlefieldFacts, CardId, CopiableValues, Object, ObjectId, ObjectKind, PermanentId,
            PermanentLki, PlayerId, PublicId, Timestamp,
        },
        mana::{Color, Colors, Mana, ManaCost, SpendingContext, SpendingObject},
        permanent::{CounterKind, Counters, Permanent, ValueChoice},
        predicate::{CardPredicate, PredicateSource},
        subtype::{is_creature_type, subtype_category, subtype_corresponds_to, CreatureTypes},
        zone::ZoneType,
    },
};
use smallvec::SmallVec;
use std::{
    borrow::Cow,
    cell::{Cell, LazyCell, OnceCell, RefCell},
    collections::{BTreeMap, HashMap},
    ops::Range,
    sync::Arc,
};

impl Game {
    /// Form and layer-1 copy records determine the copiable face. Later
    /// layers and the object's battlefield status are absent from the snapshot.
    #[inline]
    pub(crate) fn copiable_object(&self, object: ObjectId) -> Cow<'_, Object> {
        self.copiable_object_with_timestamp(object).0
    }

    #[inline]
    pub(crate) fn copiable_object_with_timestamp(
        &self,
        object: ObjectId,
    ) -> (Cow<'_, Object>, Option<Timestamp>) {
        let printed = &self.state[object];
        match self.state.effects.copy_on(object) {
            Some((values, timestamp)) => {
                let mut copy = printed.clone();
                let faces =
                    crate::cards::content_pack::default_content_pack().transforming_faces(printed);
                copy.become_copy_of_values(values.clone(), faces, &[]);
                (Cow::Owned(copy), Some(timestamp))
            }
            None => (Cow::Borrowed(printed), None),
        }
    }

    pub(super) fn copiable_printed(
        &self,
        object: ObjectId,
    ) -> &crate::state::card::PrintedCharacteristics {
        self.state
            .effects
            .copy_on(object)
            .map_or(&self.state[object], |(values, _)| {
                &values.definition.printed
            })
    }

    pub(super) fn copiable_values(&self, object: ObjectId) -> CopiableValues {
        crate::cards::content_pack::default_content_pack()
            .copiable_values(&self.copiable_object(object))
    }
}

const BASIC_LANDS: [(&str, &str); 5] = [
    ("Plains", "W"),
    ("Island", "U"),
    ("Swamp", "B"),
    ("Mountain", "R"),
    ("Forest", "G"),
];

/// Evaluation order, including the four distinct power/toughness sublayers.
/// Copiable values are resolved before these layers, when the seed is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Layer {
    Name,
    Control,
    Type,
    Color,
    Ability,
    CharacteristicPower, // 7a
    BasePower,           // 7b
    ModifyPower,         // 7c
    SwitchPower,         // 7d
}

impl Layer {
    const ALL: [Self; 9] = [
        Self::Name,
        Self::Control,
        Self::Type,
        Self::Color,
        Self::Ability,
        Self::CharacteristicPower,
        Self::BasePower,
        Self::ModifyPower,
        Self::SwitchPower,
    ];

    #[inline]
    const fn bit(self) -> u16 {
        1u16 << (self as u8)
    }

    /// Bitmask of all layers strictly after `self` in evaluation order.
    #[inline]
    const fn after_mask(self) -> u16 {
        !0u16 << (self as u8 + 1)
    }
}

/// Compact provenance key for static abilities, counters, and effect records.
/// Seed statics (len 2) and resolved records (len 3) stay inline with no heap
/// allocation; granted statics spill to a `Vec`.
#[derive(Clone, Debug)]
enum NodeKey {
    Inline { len: u8, data: [usize; 3] },
    Heap(Vec<usize>),
}

impl NodeKey {
    #[inline]
    fn from_2(a: usize, b: usize) -> Self {
        Self::Inline {
            len: 2,
            data: [a, b, 0],
        }
    }

    #[inline]
    fn from_3(a: usize, b: usize, c: usize) -> Self {
        Self::Inline {
            len: 3,
            data: [a, b, c],
        }
    }

    #[inline]
    fn as_slice(&self) -> &[usize] {
        match self {
            Self::Inline { len, data } => &data[..usize::from(*len)],
            Self::Heap(vec) => vec.as_slice(),
        }
    }

    fn extended(&self, a: usize, b: usize) -> Self {
        let slice = self.as_slice();
        let mut vec = Vec::with_capacity(slice.len() + 2);
        vec.extend_from_slice(slice);
        vec.push(a);
        vec.push(b);
        Self::Heap(vec)
    }
}

impl PartialEq for NodeKey {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl Eq for NodeKey {}

impl PartialOrd for NodeKey {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for NodeKey {
    #[inline]
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.as_slice().cmp(other.as_slice())
    }
}

/// CR 613.7a: renewing an object's timestamp moves its static effects
/// together without changing the order in which it acquired the abilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct EffectTimestamp {
    effective: Timestamp,
    acquired: Timestamp,
}

impl EffectTimestamp {
    fn new(object: Timestamp, acquired: Timestamp) -> Self {
        Self {
            effective: object.max(acquired),
            acquired,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct StaticEntry {
    origin: AbilityOrigin,
    key: NodeKey,
    ability: StaticAbility,
}
// Derived fields written by `finish_object`: tracked per object so
// Layer 5-7-only mutations skip recomputing creature types, activation
// purposes and static lists.
const DIRTY_TYPES: u8 = 1 << 0;
const DIRTY_ACTIVATIONS: u8 = 1 << 1;
const DIRTY_STATICS: u8 = 1 << 2;
const DIRTY_ALL: u8 = DIRTY_TYPES | DIRTY_ACTIVATIONS | DIRTY_STATICS;

/// Sentinel `LayerObject::view_index` meaning the permanent still shares
/// `seeds[slot].view` without cloning or materializing an owned `Characteristics`.
const SEED_VIEW: u32 = u32::MAX;

#[derive(Clone, Debug, PartialEq)]
struct LayerObject {
    /// `SEED_VIEW` borrows `seeds[slot].view`; otherwise indexes `owned_views`.
    view_index: u32,
    controller: PlayerId,
    /// `None` borrows `seeds[slot].statics`; `Some(v)` holds owned post-mutation
    /// statics (after ability loss, hexproof removal, or `GrantStatic`).
    statics_override: Option<Vec<StaticEntry>>,
    dirty: u8,
}

/// A layer node's source object and cached battlefield slot (`None` for a
/// command-zone emblem), immutable for one evaluation pass.
#[derive(Clone, Copy)]
struct NodeSource {
    object: ObjectId,
    permanent: Option<PermanentId>,
    /// The zone a non-battlefield source's ability functions in; its holder
    /// is the source's controller (CR 108.4, 113.6m).
    zone: ZoneType,
}

impl NodeSource {
    fn origin(self) -> AbilityOrigin {
        self.permanent
            .map_or(AbilityOrigin::Object(self.object), AbilityOrigin::Permanent)
    }

    #[inline]
    fn permanent(object: ObjectId, id: PermanentId) -> Self {
        Self {
            object,
            permanent: Some(id),
            zone: ZoneType::Battlefield,
        }
    }

    #[inline]
    fn command(object: ObjectId) -> Self {
        Self::in_zone(object, ZoneType::Command)
    }

    #[inline]
    fn in_zone(object: ObjectId, zone: ZoneType) -> Self {
        Self {
            object,
            permanent: None,
            zone,
        }
    }
}

/// Borrowed result of one CR 613 pass handed to [`Game::compute_board`] before
/// the thread-local scratch buffers are cleared.
pub(super) struct EvaluatedBoard<'a> {
    objects: &'a mut [Option<LayerObject>],
    owned_views: &'a mut [Option<Characteristics>],
    seeds: &'a [Option<Arc<SourceSeed>>],
    pool_history_reads: HistoryMask,
    /// Whether a live static ability that can reach an entering permanent
    /// removes abilities (a basic land type overwrite, CR 305.7, or an
    /// ability loss), even when nothing on the battlefield matches yet. Entry
    /// builds its prospective view only on such a board (CR 614.12).
    pub removes_abilities: bool,
    /// Colors a functioning `StaticScope::AllObjects` color addition gives
    /// every card outside the battlefield and every spell (Painter's
    /// Servant, CR 613.1e). Battlefield permanents get theirs through the
    /// layer pass itself; a Layer 6 ability loss does not undo this
    /// (CR 613.6).
    pub global_added_colors: u8,
    /// Creature types a functioning `StaticScope::YourCreaturesAndCreatureCards`
    /// addition gives each player's creature cards outside the battlefield and
    /// creature spells (Leyline of Transformation, CR 613.1d). Recorded as the
    /// type layer applies, so a layer 6 ability loss does not undo it
    /// (CR 613.6).
    pub off_battlefield_creature_types: [Vec<String>; 2],
    pub global_color_sources: Vec<(AbilityOrigin, u8)>,
    pub has_layer_effects: bool,
    pub has_layers_before_power: bool,
    pub command_static_sources: [Vec<ObjectId>; 2],
    /// Reads of every node except those in `keyword_reads`.
    pub reads: StateReads,
    /// Reads of nodes that only add or remove payment-inert keywords.
    pub keyword_reads: StateReads,
}

pub(super) struct EvaluatedSlot<'a> {
    pub controller: PlayerId,
    pub view: Arc<Characteristics>,
    pub seed: &'a SourceSeed,
    pub shares_seed_details: bool,
}

impl<'a> EvaluatedBoard<'a> {
    #[inline]
    pub fn len(&self) -> usize {
        self.objects.len()
    }

    #[inline]
    pub fn take_slot(&mut self, slot: usize) -> Option<EvaluatedSlot<'a>> {
        let object = self.objects[slot].take()?;
        let seed = self.seeds[slot].as_deref().unwrap();
        let (view, shares_seed_details) = if object.view_index == SEED_VIEW {
            (Arc::clone(&seed.view), true)
        } else {
            let mut owned = self.owned_views[object.view_index as usize].take().unwrap();
            let shares = Arc::ptr_eq(&seed.view.details, &owned.details);
            if !shares
                && (owned.triggered_abilities != seed.view.triggered_abilities
                    || owned.activated_abilities != seed.view.activated_abilities)
            {
                owned.source_history_reads =
                    HistoryMask::source_abilities(&owned, self.pool_history_reads);
            }
            (Arc::new(owned), shares)
        };
        Some(EvaluatedSlot {
            controller: object.controller,
            view,
            seed,
            shares_seed_details,
        })
    }
}

impl Game {
    /// Look up the printed source of an effective replacement or prevention
    /// ability. Only coverage needs to retain the layer node's attribution.
    pub(super) fn coverage_static_source(
        &self,
        object: ObjectId,
        index: usize,
    ) -> Option<(ObjectId, usize)> {
        let Some(permanent) = self.state.permanent_of(object) else {
            return Some((object, index));
        };
        evaluate_board(self, None, |board| {
            let row = board.objects.get(permanent.0)?.as_ref()?;
            let seed = board.seeds.get(permanent.0)?.as_deref()?;
            let entry = row
                .statics_override
                .as_deref()
                .unwrap_or(&seed.statics)
                .get(index)?;
            match *entry.key.as_slice() {
                [usize::MAX, slot, ..] => match entry.origin {
                    AbilityOrigin::Object(source) => Some((source, slot)),
                    _ => None,
                },
                [_, usize::MAX, ..] => None,
                [source, slot, ..] => Some((self.permanent_object(PermanentId(source))?, slot)),
                _ => None,
            }
        })
    }
}

/// The proposed appearance and its permanent row. Neither belongs to a zone
/// or to the game's permanent slots until the simultaneous batch commits.
pub(super) struct EnteringPermanent {
    record: Object,
    permanent: Permanent,
    id: PermanentId,
    mana_value: u8,
    entry_modifications: Option<Arc<super::proposed_event::EntryModifications>>,
    prepared: bool,
    from: Option<ZoneType>,
    meld_partner: Option<CardId>,
}

impl EnteringPermanent {
    fn enters_as_land(&self) -> bool {
        let printed = self.record.types.is_land();
        self.entry_modifications
            .as_ref()
            .map_or(printed, |mods| mods.is_land(printed))
    }

    pub(super) fn new(
        game: &Game,
        object: ObjectId,
        from: Option<ZoneType>,
        terms: &ZoneEntry,
    ) -> Option<Self> {
        let record = terms.prospective_object(game, object, from)?;
        let mana_value = match terms.face {
            EntryFace::Melded { partner, .. } => {
                game.meld_mana_value(game.state.card_of(object)?, partner)
            }
            _ => record.mana_value_with_x(0),
        };
        let controller = terms.controller.unwrap_or(record.owner);
        let permanent = terms.clone().permanent(
            PublicId(game.state.id_gen.watermark()),
            object,
            &record,
            controller,
            game.state.turn.turn_number,
            true,
        );
        Some(Self {
            permanent,
            record,
            mana_value,
            id: PermanentId(game.state.permanents.len()),
            entry_modifications: terms.entry_modifications.clone(),
            prepared: terms.prepared,
            from,
            meld_partner: match terms.face {
                EntryFace::Melded { partner, .. } => Some(partner),
                _ => None,
            },
        })
    }

    pub(super) fn matches(
        &self,
        game: &Game,
        predicate: &CardPredicate,
        source: ObjectId,
        view: &Characteristics,
    ) -> bool {
        game.with_predicate_source(Asker::Source(source), predicate, |asker| {
            self.predicate_view(view).matches(predicate, asker.as_ref())
        })
    }

    /// A power/toughness effect cannot change a simple entrant's card types.
    pub(super) fn unmodified_types(&self, game: &Game, moment: EntryMoment) -> Option<CardTypes> {
        if !self.record.statics.is_empty()
            || self.entry_modifications.is_some()
            || !self.permanent.counters.is_empty()
            || game.layer_board().has_layers_before_power
        {
            return None;
        }
        let types = self.record.types;
        debug_assert_eq!(types, game.entering_characteristics(self, moment).types);
        Some(types)
    }

    /// With no layer effects on the battlefield or this entrant, its layer
    /// seed already is the final view.
    pub(super) fn unmodified_view(&self) -> Option<Arc<Characteristics>> {
        (self.record.statics.is_empty()
            && self.permanent.counters.is_empty()
            && self.entry_modifications.is_none())
        .then(|| {
            build_seed(
                self.id,
                &self.permanent,
                &self.record,
                EffectTimestamp::new(
                    self.permanent.timestamp,
                    Timestamp::entered_at(self.permanent.id),
                ),
            )
            .view
        })
    }

    fn predicate_view<'a>(&'a self, view: &'a Characteristics) -> CharacteristicView<'a> {
        permanent_predicate_view(
            &self.permanent,
            &self.record,
            view,
            DerivedStatus::Entering { entry: self, view },
        )
    }
}

/// Replacement effects inspect the entrant against the existing battlefield
/// (CR 614.12). Defender selection needs its creature type on arrival (CR 508.4).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum EntryMoment {
    Replacement,
    Arrival,
}

/// Ordinary characteristics evaluate directly on the game. Only an entry
/// question adds a projected row to the layer pass.
pub(super) trait LayerInput: Copy {
    fn game(&self) -> &Game;
    fn projection(&self) -> Option<(&EnteringPermanent, EntryMoment)>;

    fn entering(&self) -> Option<&EnteringPermanent> {
        self.projection().map(|(p, _)| p)
    }

    fn arrival(&self) -> Option<&EnteringPermanent> {
        self.projection()
            .and_then(|(p, moment)| (moment == EntryMoment::Arrival).then_some(p))
    }

    fn entry(&self, id: PermanentId) -> Option<&EnteringPermanent> {
        self.entering().filter(|entry| entry.id == id)
    }

    fn permanent(&self, id: PermanentId) -> &Permanent {
        self.entry(id)
            .map_or_else(|| self.game().live_permanent(id), |e| &e.permanent)
    }

    fn record(&self, id: PermanentId) -> &Object {
        self.entry(id).map_or_else(
            || &self.game().state[self.game().live_permanent(id).object],
            |e| &e.record,
        )
    }
    /// On arrival, a moved card has left its prior zone. Replacement
    /// conditions still count it there. A newly created token has no prior zone.
    fn zone_size(&self, zone: ZoneType, player: PlayerId) -> usize {
        let size = self.game().state.zones.size(zone, player);
        let Some(entry) = self
            .arrival()
            .filter(|e| e.from == Some(zone) && e.record.owner == player)
        else {
            return size;
        };
        size - 1 - usize::from(entry.meld_partner.is_some())
    }

    fn departed_zone(&self, zone: ZoneType, card: CardId) -> bool {
        self.arrival().is_some_and(|e| {
            e.from == Some(zone)
                && (Some(card) == e.meld_partner
                    || self.game().state.object_of(card) == e.permanent.object)
        })
    }

    fn mana_cost(&self, id: PermanentId) -> Option<&ManaCost> {
        if let Some(entry) = self.entry(id) {
            return entry.record.mana_cost.as_ref();
        }
        let game = self.game();
        let object = game.live_permanent(id).object;
        game.copiable_printed(object).mana_cost.as_ref()
    }

    fn mana_value(&self, id: PermanentId) -> i32 {
        self.entry(id).map_or_else(
            || self.game().permanent_mana_value(id),
            |e| i32::from(e.mana_value),
        )
    }

    fn phased_in(&self, id: PermanentId) -> bool {
        self.entry(id).is_some() || !self.game().is_phased_out(id)
    }

    fn attached(&self, id: PermanentId) -> Option<PermanentId> {
        self.permanent(id)
            .attached_object()
            .and_then(|object| self.game().lookup_current_permanent(object).ok())
    }
}

/// CR 700.5, 707.2, 708.2: count symbols in copiable mana costs. The caller
/// selects phased-in permanents controlled by the player at this moment.
pub(super) fn devotion(
    input: impl LayerInput,
    permanents: impl Iterator<Item = PermanentId>,
    colors: &Colors,
) -> i32 {
    permanents
        .filter(|&id| !input.record(id).is_face_down())
        .filter_map(|id| input.mana_cost(id))
        .map(|cost| cost.symbols_of(colors) as i32)
        .sum()
}

impl LayerInput for &Game {
    fn game(&self) -> &Game {
        self
    }
    fn projection(&self) -> Option<(&EnteringPermanent, EntryMoment)> {
        None
    }
}

#[derive(Clone, Copy)]
pub(super) struct EntryLayers<'a> {
    pub game: &'a Game,
    pub permanent: &'a EnteringPermanent,
    pub moment: EntryMoment,
}

impl LayerInput for EntryLayers<'_> {
    fn game(&self) -> &Game {
        self.game
    }
    fn projection(&self) -> Option<(&EnteringPermanent, EntryMoment)> {
        Some((self.permanent, self.moment))
    }
}

/// Active evaluator state during CR 613 pass. Borrowing `live` and `seeds`
/// keeps unmodified permanents atomic-free during evaluation and dependency
/// probes; modified permanents materialize inline in `owned_views` with no
/// `Arc::make_mut` refcount checks.
struct Eval<'b, 's, I> {
    input: I,
    // Layer effects may apply to the proposed permanent before it is counted.
    targets: &'b [PermanentId],
    seeds: &'s [Option<Arc<SourceSeed>>],
    objects: Vec<Option<LayerObject>>,
    owned_views: Vec<Option<Characteristics>>,
    // Only wide trigger lists need an index. Dependency probes seed their
    // own counts from the abilities in their copy of the board.
    trigger_slots: Vec<Option<TriggerSlots>>,
    live: &'b [PermanentId],
    has_attachments: bool,
    // Dependency probes share attachment identities, never intermediate characteristics.
    attachments_by_host: &'b OnceCell<Vec<SmallVec<[PermanentId; 1]>>>,
    reads: StateReads,
    /// Colors the layer 5 pass has added board-wide so far; layer 6 and 7
    /// statics reading off-battlefield cards see them (CR 613.1e).
    global_added_colors: u8,
    /// See [`EvaluatedBoard::off_battlefield_creature_types`].
    off_battlefield_creature_types: [Vec<String>; 2],
}

/// Predicate inputs shared by all candidates in a layer scan.
struct LayerPredicate<'a> {
    predicate: &'a CardPredicate,
    source: Option<PredicateSource<'a>>,
    reads_abilities: bool,
    reads_modified: bool,
    reads_equipped: bool,
    reads_enchanted: bool,
}

/// Definition-derived static node owned inline by a [`SourceSeed`].
#[derive(Clone)]
struct SeedNode {
    source: NodeSource,
    key: NodeKey,
    plan: SourcePlan,
}

/// Either a dynamically granted static ability (layer 6) or a fixed
/// single-target counter/effect record.
enum DynamicNodeKind {
    Granted {
        plan: Box<SourcePlan>,
        /// Populated on first application for multi-layer static effects (CR 613.6).
        targets: Option<Vec<PermanentId>>,
    },
    Resolved {
        layer: Layer,
        operation: Operation<i32>,
    },
}

struct DynamicNode {
    origin: AbilityOrigin,
    source: NodeSource,
    key: NodeKey,
    timestamp: EffectTimestamp,
    kind: DynamicNodeKind,
}

/// An effect keeps one identity across layers. Seed statics borrow their
/// immutable provenance and [`SourcePlan`] from `seeds` without atomic cloning.
enum EvalNode {
    Seed {
        slot: u32,
        node_index: u32,
        /// Populated on first application for multi-layer static effects (CR 613.6).
        targets: Option<Vec<PermanentId>>,
    },
    Dynamic(DynamicNode),
}

/// Definition-derived instructions, shared across revisions and search forks.
#[derive(Clone)]
struct SourcePlan {
    cda: bool,
    layers: u16,
    scope: StaticScope,
    creature_subtypes: Option<Box<CreatureSubtypeMatch>>,
    condition: Option<Condition>,
    parts: Vec<(Layer, Operation)>,
    reads: StateReads,
}

#[derive(Clone)]
struct CreatureSubtypeMatch {
    short: Box<[u64]>,
    long: Box<[String]>,
    includes_creature_type: bool,
}

impl CreatureSubtypeMatch {
    fn prepare(scope: &mut StaticScope) -> Option<Box<Self>> {
        let StaticScope::Matching { predicate, .. } = scope else {
            return None;
        };
        if predicate.subtypes_any.len() < 2 {
            return None;
        }
        // Compare every other restriction before specializing the predicate.
        let names = std::mem::take(&mut predicate.subtypes_any);
        let exact = **predicate == CardPredicate::creature();
        predicate.subtypes_any = names;
        exact.then(|| Box::new(Self::new(&predicate.subtypes_any)))
    }

    fn new(names: &[String]) -> Self {
        let capacity = (2 * names.len()).next_power_of_two();
        let mut short = vec![Self::EMPTY; capacity];
        let mut long = Vec::new();
        for name in names {
            if let Some(key) = Self::short_key(name) {
                let slot = Self::slot(&short, key);
                short[slot] = key;
            } else {
                long.push(name.clone());
            }
        }
        long.sort_unstable();
        Self {
            short: short.into(),
            long: long.into(),
            includes_creature_type: names.iter().any(|name| is_creature_type(name)),
        }
    }

    // Invalid UTF-8 distinct from the 0xff padding of even the empty name.
    const EMPTY: u64 = 0xfefe_fefe_fefe_fefe;

    fn slot(table: &[u64], key: u64) -> usize {
        let mask = table.len() - 1;
        let hash = key.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut index = (hash >> 32) as usize & mask;
        while table[index] != Self::EMPTY && table[index] != key {
            index = (index + 1) & mask;
        }
        index
    }

    fn short_key(name: &str) -> Option<u64> {
        // Fixed-width loads keep short names in registers. 0xff cannot occur
        // in UTF-8, so padding preserves length as well as every input byte.
        fn pack<const N: usize>(name: &[u8]) -> u64 {
            let mut word = [0xff; 8];
            word[..N].copy_from_slice(name);
            u64::from_le_bytes(word)
        }
        let bytes = name.as_bytes();
        Some(match bytes.len() {
            0 => u64::MAX,
            1 => pack::<1>(bytes),
            2 => pack::<2>(bytes),
            3 => pack::<3>(bytes),
            4 => pack::<4>(bytes),
            5 => pack::<5>(bytes),
            6 => pack::<6>(bytes),
            7 => pack::<7>(bytes),
            8 => pack::<8>(bytes),
            _ => return None,
        })
    }

    fn contains(&self, name: &str) -> bool {
        match Self::short_key(name) {
            Some(key) => self.short[Self::slot(&self.short, key)] == key,
            None => self.long.binary_search_by(|s| s.as_str().cmp(name)).is_ok(),
        }
    }
}

/// One live incarnation's copiable object, bound static plans, and precomputed
/// board summaries. Holding the card keeps definition identity valid even when
/// a fixture/copy detaches it.
#[derive(Clone)]
pub(super) struct SourceSeed {
    source: Object,
    incarnation: PublicId,
    timestamp: EffectTimestamp,
    chosen: Option<Arc<crate::state::permanent::ValueChoice>>,
    controller: PlayerId,
    view: Arc<Characteristics>,
    statics: Vec<StaticEntry>,
    nodes: Vec<SeedNode>,
    nodes_layers: u16,
    nodes_reads: StateReads,
    /// Reads of nodes that only add or remove payment-inert keywords.
    nodes_keyword_reads: StateReads,
    pub(super) is_aura: bool,
    pub(super) has_printed_replacements: bool,
    pub(super) has_shared_activations: bool,
    pub(super) has_dynamic_activations: bool,
    pub(super) arithmetic: PaymentProfileBuilder,
