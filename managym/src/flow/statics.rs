//! Derived characteristics and rules questions. `layers::evaluate_board` owns
//! CR 613 evaluation; this module caches its immutable board and exposes the one
//! public view. Activation prices and dynamic mana outputs are finalized afterwards.
mod board_features;
use super::effects::ActivationLock;
pub(crate) use board_features::BoardFeatures;
pub(super) use board_features::{BoardFeature, StaticMask};

use crate::state::ability::is_prime;
#[cfg(test)]
use crate::state::ability::EffectValue;
use crate::state::ability::{AbilityKey, AbilitySet, AbilitySlot};
use crate::state::card::CardDefId;
#[cfg(test)]
use crate::state::permission::{PlayDuration, PlayTerms};

use super::{
    cast_permission::StaticPlaySource,
    cost_modification::{CostModifierSource, UnlockCosts},
};
use crate::{
    compiler::{FactMask, StateReads},
    flow::{
        combat::AttackTarget,
        combat_actions::AttackObligation,
        decision::Frame,
        game::{Game, Revisions, TrackedState},
        history_reads::HistoryMask,
        layers::{
            evaluate_board, fixed_activation, matches_view, EnteringPermanent, EntryLayers,
            EntryMoment, SourceSeed,
        },
        mana::{BoardArithmeticProfile, PaymentProfileBuilder},
        triggers::TriggerIndex,
        turn::RecordedCast,
    },
    state::{
        ability::{
            AbilityOrigin, Actor, Condition, ContextMask, EffectiveTrigger, HistoryTurn,
            LinkedAbilitySource, PaymentCost, TargetSpec, TriggeredAbility, ValueNeeds, Whose,
        },
        card::{
            AlternativeCost, CardTypes, CreatureRule, EffectiveActivation, Keyword, Keywords,
            PrintedCharacteristics, ReplacementEffect, Restriction, SpellProfile, StaticAbility,
            StaticRestriction, StaticScope,
        },
        cost_modification::{CastOrigin, CostChange, CostSubject, CostTarget},
        effect::Modification,
        game_object::{ObjectId, PermanentId, PlayerId, Target},
        mana::{Color, ManaCost},
        permanent::{ActivationLimits, Permanent, ValueChoice},
        predicate::{
            CardPredicate, GraveyardArrival, PredicateDomain, PredicateSource, PrintedTarget,
        },
        subtype::{is_creature_type, CreatureTypes},
        symbol::{NameId, SubtypeId},
        zone::ZoneType,
    },
};
use std::{
    borrow::Cow,
    cell::{Cell, OnceCell},
    collections::{BTreeMap, BTreeSet},
    ops::Deref,
    sync::{Arc, OnceLock},
};

/// Lazy lookups for a single controller and immutable target list.
#[derive(Default)]
pub(crate) struct TargetLookups {
    pub(super) mana: super::mana::IndirectMana,
    tokens: OnceCell<Vec<u32>>,
    probed: Cell<bool>,
    // CR 201.2b: each name of a Room counts separately. None means multiple objects.
    sole_owner: OnceCell<Vec<(u32, Option<ObjectId>)>>,
}

/// The ability or rules operation asking whether a candidate matches.
#[derive(Clone, Copy)]
pub(crate) enum Asker<'a> {
    /// An ability of this exact object appearance, live or departed.
    Source(ObjectId),
    /// The exact object and set that own a linked ability.
    Linked(LinkedAbilitySource),
    /// One linked source and immutable board for a single target enumeration.
    TargetList(&'a LinkedAbilitySource, &'a TargetLookups),
    /// An ability of an entering object with its prospective entry choice.
    Entering(ObjectId, &'a ValueChoice),
    /// A spell copy choosing targets before it has an appearance.
    /// A chosen-type check fails until that choice exists on the copy.
    PendingSpell(&'a PrintedCharacteristics),
    /// A resolving frame. A frame made by the rules can have no source.
    Frame(&'a Frame),
    /// An ability predicate evaluated without a retained source.
    /// The catalog audit rejects source relations in this authored slot.
    SourceNotKept,
    /// An engine-built predicate that never reads an ability source.
    Rules,
}

impl Asker<'_> {
    /// Use the ability's exact object when available. The slot is audited
    /// because the evaluator can run without that object, such as after it leaves.
    pub(crate) fn if_present(source: Option<ObjectId>) -> Self {
        source.map_or(Self::SourceNotKept, Self::Source)
    }

    /// The linked ability whose exiled cards this asker names (CR 607.2a).
    pub(super) fn linked_source(self, game: &Game) -> Option<LinkedAbilitySource> {
        match self {
            Self::Linked(linked) => Some(linked),
            Self::TargetList(linked, _) => Some(*linked),
            Self::Frame(frame) => game.linked_ability_source(frame),
            other => other.object().map(|object| game.linked_to_printed(object)),
        }
    }

    fn object(self) -> Option<ObjectId> {
        match self {
            Self::Source(object) | Self::Entering(object, _) => Some(object),
            Self::Frame(frame) => frame.source(),
            Self::Linked(linked) => Some(linked.creator),
            Self::TargetList(linked, _) => Some(linked.creator),
            Self::PendingSpell(_) | Self::SourceNotKept | Self::Rules => None,
        }
    }
}

/// Count nonempty effective names, stopping early for threshold conditions.
pub(super) fn count_distinct_names(names: impl Iterator<Item = NameId>, limit: usize) -> usize {
    let mut seen = BTreeSet::new();
    names
        .filter(|n| !n.is_empty() && seen.insert(*n))
        .take(limit)
        .count()
}

/// The largest number of the nonempty `names` that are equal.
pub(super) fn most_shared_name(names: impl Iterator<Item = NameId>) -> usize {
    let mut counts = std::collections::BTreeMap::new();
    for name in names.filter(|n| !n.is_empty()) {
        *counts.entry(name).or_insert(0usize) += 1;
    }
    counts.into_values().max().unwrap_or(0)
}

/// CoW-shared heap fields of [`Characteristics`] (identity, subtypes,
/// colors, and ability lists). Kept behind an `Arc` so frequent layer 6/7
/// keyword, counter, and P/T updates clone only the small flat outer struct.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CharacteristicDetails {
    pub mana_abilities: Vec<crate::state::card::ManaAbility>,
    pub triggered_mana_abilities: Vec<crate::state::card::TriggeredManaAbility>,
    pub colors: crate::state::mana::Colors,
    /// Static sources still contributing to layer 5, in application order.
    pub color_origins: Vec<AbilityOrigin>,
    pub static_abilities: Vec<StaticAbility>,
    pub triggered_abilities: Vec<crate::state::ability::EffectiveTrigger>,
    /// Set by a characteristic-setting Aura, or printed (CR 201.2).
    pub name: NameId,
    /// Every subtype it has: printed or set, then added by records.
    pub subtypes: smallvec::SmallVec<[SubtypeId; 4]>,
    /// Subtypes added on top of its printed or set ones (layer 4), in record
    /// order; creature types a record replaced are in `creature_types`.
    pub added_subtypes: smallvec::SmallVec<[SubtypeId; 2]>,
    /// Its creature types (CR 205.3m); none unless it is a creature.
    pub creature_types: CreatureTypes,
    /// Its printed ward cost (layer 6), unless it has lost its abilities.
    pub ward: Option<PaymentCost>,
    /// The replacement enchant ability (CR 702.5a). Its host is absent when
    /// the return instruction could not put a creature onto the battlefield.
    pub enchant_creature: Option<Option<ObjectId>>,
    /// Effective activations in layer/timestamp order, with current costs.
    /// Its index binds offers and payments; stacking captures the chosen effects.
    pub activated_abilities: Vec<EffectiveActivation>,
}

fn empty_details() -> Arc<CharacteristicDetails> {
    static EMPTY: OnceLock<Arc<CharacteristicDetails>> = OnceLock::new();
    Arc::clone(EMPTY.get_or_init(|| Arc::new(CharacteristicDetails::default())))
}

/// A battlefield permanent's characteristics with every static ability and
/// continuous-effect record applied (CR 613). A permanent that has left the
/// battlefield reads as the default: nameless, typeless, 0/0, no abilities.
#[derive(Clone, Debug, PartialEq)]
pub struct Characteristics {
    /// Whether a layer 3 effect set its name.
    pub name_set: bool,
    /// Whether a layer 4 effect replaced its creature types (Kellan's
    /// upgrades, a Citizen, a Skeleton) or removed them with Creature. A
    /// later grant of all creature types clears it, so it never accompanies
    /// `CreatureTypes::All`.
    pub creature_types_set: bool,
    /// Layer 4 supertype: its copiable values' legendary supertype, unless a
    /// `Modification::Nonlegendary` record removes it. The legend rule and
    /// the card row read this.
    pub is_legendary: bool,
    /// A creature by something other than its printed type: earthbend, its
    /// own counter threshold, or an effect.
    pub is_animated: bool,
    /// Layer 4 card types: printed, added by static type grants, and
    /// Creature when animated.
    pub types: CardTypes,
    /// Layer 6 keywords.
    pub keywords: Keywords,
    /// Sources of effective keywords supplied from outside the permanent.
    pub keyword_grants: Vec<(Keyword, AbilityOrigin)>,
    /// Firebending N granted by records after any ability loss, summed.
    pub firebending: u8,
    /// Whether it has lost all abilities (a record, or a characteristic-
    /// setting Aura); grants with later timestamps still apply.
    pub abilities_lost: bool,
    /// State-based actions this permanent is exempt from via layer 6.
    pub exempt_sbas: crate::state::card::StateBasedActions,
    pub power: i32,
    /// Power after layers 7a and 7b, before counters, pumps and switching
    /// (CR 208.4, 613.4).
    pub base_power: i32,
    pub toughness: i32,
    pub(crate) source_history_reads: HistoryMask,
    pub(super) details: Arc<CharacteristicDetails>,
}

/// CR 702.164b sums all instances of Toxic N.
pub(crate) fn toxic_value(abilities: &[StaticAbility]) -> i32 {
    abilities
        .iter()
        .map(|ability| match ability {
            StaticAbility::Toxic(n) => i32::from(*n),
            _ => 0,
        })
        .sum()
}

impl Default for Characteristics {
    fn default() -> Self {
        Self {
            name_set: false,
            creature_types_set: false,
            is_legendary: false,
            is_animated: false,
            types: CardTypes::default(),
            keywords: Keywords::default(),
            keyword_grants: Vec::new(),
            firebending: 0,
            abilities_lost: false,
            exempt_sbas: Default::default(),
            power: 0,
            base_power: 0,
            toughness: 0,
            source_history_reads: HistoryMask::default(),
            details: empty_details(),
        }
    }
}

impl Deref for Characteristics {
    type Target = CharacteristicDetails;

    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.details
    }
}

fn default_characteristics_slot() -> &'static Arc<Characteristics> {
    static DEFAULT: OnceLock<Arc<Characteristics>> = OnceLock::new();
    DEFAULT.get_or_init(|| Arc::new(Characteristics::default()))
}

impl Characteristics {
    pub(crate) fn toxic_value(&self) -> i32 {
        toxic_value(&self.static_abilities)
    }

    #[inline]
    /// Activations (printed or fixed mana taps) that a price can change.
    pub(super) fn has_activations(&self) -> bool {
        !self.activated_abilities.is_empty() || !self.mana_abilities.is_empty()
    }

    pub(super) fn details_mut(&mut self) -> &mut CharacteristicDetails {
        Arc::make_mut(&mut self.details)
    }

    pub(super) fn has_shared_activations(&self) -> bool {
        self.activated_abilities
            .iter()
            .any(|ability| ability.restrictions.any_player_may_activate)
    }

    /// Dynamic outputs and reductions can change without changing source plans.
    pub(super) fn has_dynamic_activations(&self) -> bool {
        self.activated_abilities.iter().any(|ability| {
            super::mana::activation_cost_is_dynamic(ability) || ability.has_dynamic_mana_output()
        })
    }

    /// Hexproof from any quality counts as hexproof when counting distinct
    /// keyword abilities (CR 702.11). Layers supply the statics at this point.
    pub(super) fn keyword_abilities<'a>(
        &self,
        statics: impl IntoIterator<Item = &'a StaticAbility>,
    ) -> Keywords {
        let mut keywords = self.keywords;
        if statics
            .into_iter()
            .any(|ability| matches!(ability, StaticAbility::HexproofFrom(_)))
        {
            keywords.insert(Keyword::Hexproof);
        }
        keywords
    }

    /// The printed triggered abilities it still has: none once it has lost
    /// all abilities.
    pub(super) fn printed_triggers<'a>(
        &self,
        face: &'a PrintedCharacteristics,
    ) -> &'a [TriggeredAbility] {
        if self.abilities_lost {
            &[]
        } else {
            &face.abilities
        }
    }

    /// The printed replacement effects it still has.
    pub(super) fn printed_replacements<'a>(
        &self,
        face: &'a PrintedCharacteristics,
    ) -> &'a [ReplacementEffect] {
        if self.keeps_printed_abilities() {
            &face.replacement_effects
        } else {
            &[]
        }
    }

    pub(super) fn keeps_printed_abilities(&self) -> bool {
        !self.abilities_lost
    }

    /// The enchant ability it still has (CR 702.5a).
    pub(super) fn enchant<'a>(&self, face: &'a PrintedCharacteristics) -> Option<&'a TargetSpec> {
        // A bestowed permanent is an Aura only while attached (CR 702.103b,
        // 702.103f); its enchant restriction comes from the Aura spell.
        face.enchant()
            .or_else(|| {
                self.has_subtype("Aura")
                    .then(|| face.bestow_spell()?.enchant())
                    .flatten()
            })
            .filter(|_| !self.abilities_lost && self.enchant_creature.is_none())
    }

    /// Layer 6 appends grants after the surviving printed abilities.
    pub(super) fn granted_triggers(&self, face: &PrintedCharacteristics) -> &[EffectiveTrigger] {
        let printed = self.printed_triggers(face).len();
        self.triggered_abilities.get(printed..).unwrap_or_default()
    }

    pub(crate) fn final_chapter(&self) -> Option<u8> {
        if !self.has_subtype("Saga") {
            return None;
        }
        self.triggered_abilities
            .iter()
            .filter_map(|trigger| match trigger.ability.condition {
                crate::state::ability::TriggerCondition::Chapter { chapter } => Some(chapter),
                _ => None,
            })
            .max()
    }

    /// Disguise (CR 702.168a) among the abilities it has now (CR 613.1f).
    pub(super) fn has_disguise(&self) -> bool {
        self.details
            .static_abilities
            .iter()
            .any(|s| matches!(s, StaticAbility::Disguise(_)))
    }

    /// Unearth (CR 702.84a) among the abilities it has now (CR 613.1f).
    pub(super) fn has_unearth(&self) -> bool {
        self.details.activated_abilities.iter().any(|a| a.unearth)
    }

    pub(super) fn has_abilities(
        &self,
        statics_present: Option<bool>,
        printing: &PrintedCharacteristics,
    ) -> bool {
        let Self {
            name_set: _,
            creature_types_set: _,
            is_legendary: _,
            types: _,
            is_animated: _,
            keywords,
            keyword_grants: _,
            firebending,
            abilities_lost: _,
            exempt_sbas: _,
            power: _,
            base_power: _,
            toughness: _,
            source_history_reads: _,
            details,
        } = self;
        let CharacteristicDetails {
            mana_abilities,
            triggered_mana_abilities,
            colors: _,
            color_origins: _,
            static_abilities,
            triggered_abilities,
            name: _,
            subtypes: _,
            added_subtypes: _,
            creature_types: _,
            ward,
            enchant_creature,
            activated_abilities,
        } = details.as_ref();
        *keywords != Keywords::default()
            || !triggered_abilities.is_empty()
            || statics_present.unwrap_or(!static_abilities.is_empty())
            || !self.printed_replacements(printing).is_empty()
            || !mana_abilities.is_empty()
            || !triggered_mana_abilities.is_empty()
            || !activated_abilities.is_empty()
            || ward.is_some()
            || enchant_creature.is_some()
            || *firebending > 0
    }

    pub fn pt(&self) -> (i32, i32) {
        (self.power, self.toughness)
    }

    #[inline]
    pub fn is_creature(&self) -> bool {
        self.types.is_creature()
    }

    /// Waterbend accepts either of these layered types (CR 701.67a).
    pub(super) fn has_waterbend_type(&self) -> bool {
        use crate::state::card::CardType;
        self.types
            .types
            .iter()
            .any(|ty| matches!(ty, CardType::Creature | CardType::Artifact))
    }

    /// Whether it has every creature type. Mid-pass, `CreatureTypes::All`
    /// marks the grant, which requires a corresponding card type (CR 205.3d).
    #[inline]
    pub fn has_all_creature_types(&self) -> bool {
        self.creature_types.is_all() && self.types.has_creature_subtypes()
    }

    /// Whether a summoning-sick permanent with these characteristics can't
    /// attack or pay {T} (CR 302.6): it is a creature without haste.
    #[inline]
    pub fn restricted_by_summoning_sickness(&self) -> bool {
        self.is_creature() && !self.keywords.has(Keyword::Haste)
    }

    /// Count recorded activations by their current ability restrictions, including repeats.
    pub(crate) fn spent_activation_counts(
        &self,
        permanent: &Permanent,
        face: CardDefId,
    ) -> (i32, u32) {
        let mut exhaust = 0usize;
        let mut power_up = 0usize;
        for &identity in permanent.spent_abilities() {
            let found = self.activated_abilities.iter().find(|ability| {
                let key = AbilityKey::for_activation(permanent.object, face, ability);
                (key.set, key.slot) == identity
            });
            if let Some(ability) = found {
                exhaust += usize::from(ability.restrictions.exhaust);
                power_up += usize::from(ability.restrictions.power_up);
            }
        }
        (exhaust as i32, power_up as u32)
    }

    /// Printed or granted land.
    #[inline]
    pub fn is_land(&self) -> bool {
        self.types.is_land()
    }

    /// Whether it has this subtype, counting all creature types.
    #[inline]
    pub fn has_subtype(&self, subtype: &str) -> bool {
        self.subtypes.iter().any(|s| s == subtype)
            || (self.has_all_creature_types() && is_creature_type(subtype))
    }
}

/// Battlefield aggregates requested by dynamic mana outputs, activation costs and
/// play permissions.
#[derive(Clone, Default)]
struct BattlefieldTotals {
    colors: [Option<u8>; 2],
    named_artifact: Option<Arc<NamedArtifact>>,
    matches: BTreeMap<Box<CardPredicate>, [Option<u8>; 2]>,
}

#[derive(Clone)]
struct NamedArtifact {
    predicate: CardPredicate,
    present: [Option<bool>; 2],
}

/// Revision-scoped derived values. The raw board feeds explicit rules reads;
/// final entries additionally price activations and materialize mana outputs.
#[derive(Clone, Default)]
pub(crate) struct DerivedCache {
    revisions: Revisions,
    board: Option<Arc<LayerBoard>>,
    totals: Option<Arc<BattlefieldTotals>>,
    /// Copiable payloads survive unrelated board revisions and are shared by forks.
    sources: Vec<Option<Arc<SourceSeed>>>,
    /// Indexed by PermanentId, as are the authoritative permanent slots.
    characteristics: Vec<Option<Arc<Characteristics>>>,
    pub(super) trigger_index: Option<Arc<TriggerIndex>>,
    /// Debug: the state's write count when the cached board and trigger index
    /// last matched a fresh derivation. Reads between writes skip the repeat;
    /// scans that read the board per source, event or ability would otherwise
    /// rebuild it hundreds of times per decision.
    #[cfg(debug_assertions)]
    validated: Option<std::num::NonZeroU32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum LibraryTopAccess {
    #[default]
    Hidden,
    Controller,
    Public,
}

/// Adjacent grants can share a match. Keep intervening costs in order even
/// when the first once-per-turn source has already been spent (CR 118.9).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct AlternativeGrant {
    pub source: ObjectId,
    pub origin: CastOrigin,
    pub predicate: Option<Box<CardPredicate>>,
    pub cost: AlternativeCost,
    pub unlimited: bool,
    pub once_keys: Vec<AbilityKey>,
}

/// Static rules affecting this player’s plays and activations on the evaluated board.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct PlayerPlayRules {
    pub library_top: LibraryTopAccess,
    /// CR 702.170f: nonland cards on top of the library have plot.
    pub plot_library_top: bool,
    pub cast_prohibitions: Vec<CastProhibition>,
    /// Creatures that pay {T} costs as though they had haste, per source.
    activation_haste: Vec<(CardPredicate, ObjectId)>,
    station_rules: Vec<(CardPredicate, ObjectId)>,
    pub play_permissions: Vec<StaticPlaySource>,
    pub alternatives: Vec<AlternativeGrant>,
    pub scavenge_grants: usize,
    pub spell_cost_modifiers: Vec<CostModifierSource>,
    /// Additional life for targeting the source itself, keyed by its current appearance.
    pub target_life_costs: BTreeMap<ObjectId, Vec<CostModifierSource>>,
    pub activation_cost_modifiers: Vec<CostModifierSource>,
    /// Each special action has its own modifiers (CR 116.2, 709.5e, 702.170a).
    pub plot_cost_modifiers: Vec<CostModifierSource>,
    pub unlock_costs: UnlockCosts,
    /// "Cast [predicate] spells as though they had flash" from each source,
    /// with the condition that source asks as the spell is announced.
    pub flash_spells: Vec<FlashPermission>,
}

impl PlayerPlayRules {
    fn has_activation_price_modifiers(&self) -> bool {
        self.activation_cost_modifiers.iter().any(|source| {
            source.modifier.target.is_none()
                && matches!(
                    source.modifier.change,
                    CostChange::Reduce { .. } | CostChange::Increase(_)
                )
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FlashPermission {
    pub source: ObjectId,
    pub predicate: CardPredicate,
    pub condition: Option<Condition>,
    /// Only cards the permission's controller owns.
    pub owned: bool,
}

/// A player rule a functioning static gives the player it affects ("You
/// have hexproof", "you may play an additional land"). Its condition is
/// the source's, asked whenever the rule is read.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PlayerRule {
    pub modification: Modification,
    pub source: ObjectId,
    pub slot: usize,
    /// The source's controller, for whom the condition is asked.
    pub controller: PlayerId,
    when: Option<Condition>,
}

impl PlayerRule {
    pub(super) fn applies(&self, game: &Game) -> bool {
        self.when.as_ref().is_none_or(|condition| {
            game.check_source_condition(condition, self.controller, self.source)
        })
    }
}

/// Sources with a static ability that functions in their current zone. Runtime
/// conditions are evaluated by consumers and never affect membership.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct StaticSources {
    /// Effective battlefield statics after layer evaluation, in battlefield
    /// order by committed controller. A control change invalidates the board.
    battlefield: [Vec<PermanentId>; 2],
    /// Functioning command-zone objects (CR 114.4, 315.5) carrying static
    /// abilities, per seat.
    command: [Vec<ObjectId>; 2],
}

/// Layer evaluation visits permanent slots. Rules scans visit each controller's
/// battlefield in zone order, which can differ after a control change.
fn order_battlefield(game: &Game, battlefield: &mut [Vec<PermanentId>; 2]) {
    for (seat, list) in battlefield.iter_mut().enumerate() {
        if list.len() > 1 {
            let by_slot = std::mem::take(list);
            *list = game
                .iter_battlefield_including_phased_out(PlayerId(seat))
                .filter(|id| by_slot.binary_search(id).is_ok())
                .collect();
        }
    }
}

impl StaticSources {
    pub(super) fn battlefield_ids(
        &self,
        controller: Option<PlayerId>,
    ) -> impl Iterator<Item = PermanentId> + '_ {
        super::functioning_abilities::seats(controller)
            .iter()
            .flat_map(|seat| self.battlefield[seat.0].iter().copied())
    }

    pub(super) fn command_objects(
        &self,
        controller: Option<PlayerId>,
    ) -> impl Iterator<Item = (PlayerId, ObjectId)> + '_ {
        super::functioning_abilities::seats(controller)
            .iter()
            .copied()
            .flat_map(|seat| {
                self.command[seat.0]
                    .iter()
                    .copied()
                    .map(move |object| (seat, object))
            })
    }
}

#[derive(Debug, PartialEq)]
pub(super) struct ScopedBlockRestriction {
    pub source: ObjectId,
    pub controller: PlayerId,
    pub scope: StaticScope,
    pub restriction: crate::state::card::BlockRestriction,
}

#[derive(Debug, PartialEq)]
pub(super) struct LayerBoard {
    pub(super) player_modifications: [Vec<PlayerRule>; 2],
    /// A continuous effect (not a static) reveals a hand (CR 701.20a): the
    /// visibility board feature must see it so a warm cache still remembers
    /// the revealed decklist.
    has_hand_reveal_effect: bool,
    control_changes: Vec<(PermanentId, PlayerId)>,
    objects: Vec<Option<Arc<Characteristics>>>,
    land_counts: [OnceLock<u32>; 2],
    /// Static play rules indexed by the player they affect.
    pub play_rules: [PlayerPlayRules; 2],
    pub(super) scoped_block_restrictions: Vec<ScopedBlockRestriction>,
    restrictions: Vec<(PermanentId, PlayerId, StaticRestriction)>,
    restriction_bits: u32,
    /// Filtered functioning static generators (`O(|generators|)` downstream
    /// gathers across the battlefield and command zone).
    pub(super) static_sources: StaticSources,
    /// See [`EvaluatedBoard::removes_abilities`](super::layers::EvaluatedBoard).
    pub(super) removes_abilities: bool,
    pub(super) only_creature_ability_loss: bool,
    /// See [`EvaluatedBoard::global_added_colors`](super::layers::EvaluatedBoard).
    pub(super) global_added_colors: u8,
    /// See [`EvaluatedBoard::off_battlefield_creature_types`](super::layers::EvaluatedBoard).
    pub(super) off_battlefield_creature_types: [Vec<SubtypeId>; 2],
    global_color_sources: Vec<(AbilityOrigin, u8)>,
    has_layer_effects: bool,
    pub(super) has_layers_before_power: bool,
    static_kinds: StaticMask,
    /// State revisions that invalidate this board. Per-node field reads only
    /// order dependencies during layer evaluation.
    pub(super) reads: StateReads,
    /// Only boards that read the stack depend on this revision.
    stack_revision: Option<u32>,
    /// Finalization can inspect state beyond the raw layer view. Ordinary
    /// fixed activations retain their finalized entry across state writes
    /// that leave the board unchanged.
    dynamic_activations: bool,
    activation_modifiers: [bool; 2],
    /// Permanents with an ability "any player may activate" (CR 602.2), so an
    /// opponent's activation offers visit only these, never the whole board.
    shared_activations: Vec<PermanentId>,
    pub(super) arithmetic: BoardArithmeticProfile,
    /// Phased-in permanents with surviving printed replacements, in battlefield
    /// order. ActiveIf conditions are checked for each event.
    pub(super) replacement_sources: [Vec<PermanentId>; 2],
    /// Phased-in sources of activations or turn-face-up actions in battlefield order.
    pub(super) priority_sources: [Vec<PermanentId>; 2],
    /// Phased-in sources of effective triggered mana abilities, in battlefield order.
    pub(super) mana_trigger_sources: [Vec<PermanentId>; 2],
    /// Phased-in permanents with daybound or nightbound (CR 702.145), in
    /// slot order: the only ones day and night reconcile, so a board
    /// without any skips that scan.
    pub(super) day_night_bound: Vec<PermanentId>,
    /// Which controllers have a phased-in storied permanent (CR 702.195a):
    /// the only players the enduring story check counts permanents for.
    pub(super) storied: [bool; 2],
    /// Which controllers have a phased-in permanent with ascend (CR 702.131a):
    /// the only players the city's blessing check counts permanents for.
    pub(super) ascend: [bool; 2],
    /// Which controllers have a phased-in permanent with start your engines!
    /// (CR 702.179a): the only players that gain speed from the state check.
    pub(super) engines: [bool; 2],
    /// The legend rule can only apply when at least two layered views are legendary.
    pub(super) multiple_legends: bool,
    /// Any layered view with the Aura subtype (including an unattached Aura).
    pub(super) has_auras: bool,
    pub(super) has_battles: bool,
    /// Sagas with chapter abilities, in permanent slot order.
    pub(super) final_chapters: Vec<(PermanentId, u8)>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CastProhibition {
    /// The static ability's source, or a rules effect's source object.
    pub source: Option<ObjectId>,
    pub spells: CardPredicate,
    /// The affected player may cast this many matching spells each turn
    /// before the rest are prohibited; zero prohibits them outright.
    pub each_turn: u8,
    pub player: PlayerId,
    /// A condition on the source's controller ("during your turn").
    pub when: Option<(Condition, PlayerId)>,
}

impl LayerBoard {
    #[inline]
    pub(super) fn has_restriction(&self, kind: Restriction) -> bool {
        self.restriction_bits & kind.bit() != 0
    }

    /// Auras can test their host directly, Sagas inspect chapter triggers,
    /// and conditional player rules can inspect the turn outside the layers.
    pub(super) fn sba_reads_turn_or_stack(&self) -> bool {
        self.has_auras
            || !self.final_chapters.is_empty()
            || self
                .reads
                .facts
                .has(FactMask::MANA | FactMask::TAPPED | FactMask::STEP | FactMask::STACK)
            || !self.reads.history.is_empty()
            || self
                .player_modifications
                .iter()
                .flatten()
                .any(|rule| rule.when.is_some())
    }

    #[inline]
    pub(super) fn get(&self, id: PermanentId) -> Option<&Characteristics> {
        self.objects.get(id.0).and_then(Option::as_deref)
    }

    #[inline]
    pub(super) fn iter(&self) -> impl Iterator<Item = (PermanentId, &Characteristics)> {
        self.objects
            .iter()
            .enumerate()
            .filter_map(|(slot, view)| Some((PermanentId(slot), view.as_deref()?)))
    }

    /// Resolve the asking source against this board once for the whole scan.
    pub(super) fn matching_permanents<'a>(
        &'a self,
        game: &'a Game,
        player: PlayerId,
        predicate: &'a CardPredicate,
        asker: Asker<'a>,
    ) -> impl Iterator<Item = (PermanentId, &'a Characteristics)> + 'a {
        let source = game.object_predicate_source(asker, predicate, |id| Some(self.view(id)));
        game.iter_battlefield_permanents(player)
            .filter_map(|id| self.get(id).map(|view| (id, view)))
            .filter(move |&(id, view)| {
                game.with_namesakes(Some(self), None, source, |source| {
                    matches_view(game, id, predicate, view, source)
                })
            })
    }

    pub(super) fn most_permanents_sharing_name(
        &self,
        game: &Game,
        controller: PlayerId,
        predicate: &CardPredicate,
        asker: Asker<'_>,
    ) -> usize {
        most_shared_name(
            self.matching_permanents(game, controller, predicate, asker)
                .map(|(_, view)| view.name),
        )
    }

    /// Distinct names, counting each of a Room's unlocked-door names when
    /// `split_names` (CR 201.2b, 709.5c).
    pub(super) fn distinct_object_names(
        &self,
        game: &Game,
        controller: PlayerId,
        predicate: &CardPredicate,
        asker: Asker<'_>,
        limit: usize,
        split_names: bool,
    ) -> usize {
        if !split_names {
            return self.distinct_permanent_names(game, controller, predicate, asker, limit);
        }
        count_distinct_names(
            self.matching_permanents(game, controller, predicate, asker)
                .flat_map(|(_, view)| view.name.parts()),
            limit,
        )
    }

    pub(super) fn distinct_permanent_names(
        &self,
        game: &Game,
        controller: PlayerId,
        predicate: &CardPredicate,
        asker: Asker<'_>,
        limit: usize,
    ) -> usize {
        count_distinct_names(
            self.matching_permanents(game, controller, predicate, asker)
                .map(|(_, view)| view.name),
            limit,
        )
    }

    #[inline]
    pub(super) fn view(&self, id: PermanentId) -> &Characteristics {
        self.get(id)
            .unwrap_or_else(|| default_characteristics_slot().as_ref())
    }

    #[inline]
    pub(super) fn view_arc(&self, id: PermanentId) -> Arc<Characteristics> {
        self.objects
            .get(id.0)
            .and_then(Clone::clone)
            .unwrap_or_else(|| Arc::clone(default_characteristics_slot()))
    }

    /// Permanents carrying an ability any player may activate (CR 602.2).
    pub(super) fn shared_activations(&self) -> &[PermanentId] {
        &self.shared_activations
    }

    #[inline]
    fn needs_finalization(&self) -> bool {
        self.dynamic_activations || self.activation_modifiers != [false; 2]
    }

    /// Conditional activation rules can read state outside the layer plan.
    pub(super) fn fixed_activation_reads(&self, player: PlayerId) -> Option<StateReads> {
        (!self.needs_finalization_for(player)
            && self.player_modifications[player.0].is_empty()
            && self.play_rules[player.0].activation_haste.is_empty())
        .then_some(self.reads)
    }

    #[inline]
    fn needs_finalization_for(&self, player: PlayerId) -> bool {
        self.dynamic_activations || self.activation_modifiers[player.0]
    }
}

/// Borrowed raw board view when activation finalization is a no-op, or an owned
/// finalized `Arc<Characteristics>` otherwise.
pub(super) enum CharacteristicsRef<'a> {
    Borrowed(&'a Characteristics),
    Owned(Arc<Characteristics>),
}

impl Deref for CharacteristicsRef<'_> {
    type Target = Characteristics;

    #[inline]
    fn deref(&self) -> &Characteristics {
        match self {
            Self::Borrowed(view) => view,
            Self::Owned(view) => view,
        }
    }
}
impl std::fmt::Debug for DerivedCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DerivedCache")
    }
}
impl DerivedCache {
    #[inline]
    pub(super) fn at(&mut self, state: &TrackedState) -> &mut Self {
        let revisions = state.revisions();
        let stack_changed = self
            .board
            .as_ref()
            .and_then(|board| board.stack_revision)
            .is_some_and(|revision| revision != state.stack_revision);
        if self.revisions != revisions || stack_changed {
            self.invalidate(state, stack_changed);
        }
        self
    }

    fn totals_mut(&mut self) -> &mut BattlefieldTotals {
        Arc::make_mut(self.totals.get_or_insert_default())
    }

    fn invalidate(&mut self, state: &TrackedState, stack_changed: bool) {
        let revisions = state.revisions();
        let history = if self.revisions.history == revisions.history {
            HistoryMask::EMPTY
        } else {
            state
                .history_writes_since(self.revisions.history)
                .unwrap_or(HistoryMask::ALL)
        };
        let mut facts = FactMask::default();
        facts.include_if(FactMask::HAND, self.revisions.hand != revisions.hand);
        facts.include_if(
            FactMask::MANA,
            self.revisions.mana_pools != revisions.mana_pools,
        );
        facts.include_if(
            FactMask::TAPPED | FactMask::COMBAT,
            self.revisions.tapped_and_combat != revisions.tapped_and_combat,
        );
        facts.include_if(FactMask::LIFE, self.revisions.life != revisions.life);
        facts.include_if(
            FactMask::SPEED | FactMask::STEP,
            self.revisions.speed_and_step != revisions.speed_and_step,
        );
        facts.include_if(
            FactMask::COUNTERS,
            self.revisions.counters != revisions.counters,
        );
        facts.include_if(FactMask::STACK, stack_changed);
        facts.include_if(
            FactMask::GRAVEYARD,
            self.revisions.graveyard_and_exile != revisions.graveyard_and_exile,
        );
        let state_changed = StateReads { facts, history };
        #[cfg(feature = "benchmark")]
        if state_changed.facts.has(FactMask::MANA) {
            crate::benchmark_layers::record(|m| m.mana_invalidations += 1);
        }
        let board_changed = self.revisions.characteristics != revisions.characteristics
            || self
                .board
                .as_ref()
                .is_some_and(|board| board.reads.overlaps(state_changed));
        if board_changed
            || (state_changed.any()
                && self
                    .board
                    .as_ref()
                    .is_some_and(|board| board.needs_finalization()))
        {
            self.characteristics.clear();
        }
        // Event kinds come from raw layered triggers. Activation prices and
        // mana outputs cannot change that index; matching still reads live LKI.
        if board_changed || self.revisions.triggers != revisions.triggers {
            self.trigger_index = None;
        }
        if board_changed {
            self.board = None;
            self.totals = None;
        } else if let Some(totals) = self.totals.as_ref().filter(|t| !t.matches.is_empty()) {
            // Colors and exact artifact names depend only on the layered board.
            // Leave the general match table behind without copying it on forks.
            let colors = totals.colors;
            let named_artifact = totals.named_artifact.clone();
            self.totals =
                (named_artifact.is_some() || colors.iter().any(Option::is_some)).then(|| {
                    Arc::new(BattlefieldTotals {
                        colors,
                        named_artifact,
                        ..Default::default()
                    })
                });
        }
        self.revisions = revisions;
    }
}
impl Game {
    pub(super) fn entering_characteristics(
        &self,
        entry: &EnteringPermanent,
        moment: EntryMoment,
    ) -> Arc<Characteristics> {
        let evaluate = |sources: Option<&mut Vec<Option<Arc<SourceSeed>>>>| {
            evaluate_board(
                EntryLayers {
                    game: self,
                    permanent: entry,
                    moment,
                },
                sources,
                |mut board| {
                    board
                        .take_slot(board.len() - 1)
                        .expect("proposed permanent")
                        .view
                },
            )
        };
        let unmodified = (!self.layer_board().has_layer_effects)
            .then(|| entry.unmodified_view())
            .flatten();
        let view = unmodified.unwrap_or_else(|| {
            let mut sources = std::mem::take(&mut self.derived.borrow_mut().sources);
            let view = evaluate(Some(&mut sources));
            // Only the existing permanents have reusable source plans.
            sources.pop();
            self.derived.borrow_mut().sources = sources;
            view
        });
        debug_assert_eq!(view, evaluate(None), "stale prospective layer view");
        view
    }

    fn compute_board(&self, sources: Option<&mut Vec<Option<Arc<SourceSeed>>>>) -> LayerBoard {
        let use_seed_summaries = sources.is_some();
        evaluate_board(self, sources, |mut evaluated| {
            let mut objects = Vec::with_capacity(evaluated.len());
            let mut scoped_block_restrictions = Vec::new();
            let mut restrictions = Vec::new();
            let mut restriction_bits = 0;
            let mut control_changes = Vec::new();
            let mut player_modifications: [Vec<PlayerRule>; 2] = Default::default();
            let mut play_rules: [PlayerPlayRules; 2] = Default::default();
            let mut unlock_modifiers: [Vec<CostModifierSource>; 2] = Default::default();
            let mut dynamic_activations = false;
            let mut static_kinds = StaticMask::default();
            let mut arithmetic = PaymentProfileBuilder::default();
            // Player-scoped granted play statics ("until end of turn, you may
            // play cards from the top of your library") fold into the same
            // rules a permanent's static would, keyed to the granting source.
            let mut granted_play_statics = Vec::new();
            let mut has_hand_reveal_effect = false;
            for effect in self.state.effects.as_slice() {
                has_hand_reveal_effect |= matches!(
                    effect.modification,
                    Modification::HandRevealed
                        | Modification::SeesOpponentsHands
                        | Modification::LookAtOpponentFaceDownCreatures
                );
                arithmetic.add_effect(&effect.modification);
                if let (
                    crate::state::effect::Affected::Player(player),
                    Modification::GrantStatic(ability),
                    Some(source),
                ) = (&effect.affected, &effect.modification, effect.source_object)
                {
                    granted_play_statics.push((ability.as_ref(), *player, source));
                }
                if let (crate::state::effect::Affected::Player(player), Some((spells, each_turn))) =
                    (&effect.affected, effect.modification.cast_prohibition())
                {
                    play_rules[player.0]
                        .cast_prohibitions
                        .push(CastProhibition {
                            source: effect.source_object,
                            spells: spells.clone(),
                            each_turn,
                            player: *player,
                            when: None,
                        });
                }
            }
            let mut apply_static_rule = |ability: &StaticAbility,
                                         controller: PlayerId,
                                         object_id: ObjectId,
                                         public_id: crate::state::game_object::PublicId,
                                         slot: usize| {
                let permissions = &mut play_rules[controller.0];
                match ability {
                    StaticAbility::BlockRestriction(rule) if !rule.scope.is_this() => {
                        scoped_block_restrictions.push(ScopedBlockRestriction {
                            source: object_id,
                            controller,
                            scope: rule.scope.clone(),
                            restriction: rule.restriction.as_ref().clone(),
                        });
                    }
                    StaticAbility::PlayerHas {
                        who,
                        modification,
                        condition,
                        enchanted,
                    } => {
                        let enchanted_player = enchanted.then(|| self.enchanted_player(object_id));
                        for (seat, rules) in play_rules.iter_mut().enumerate() {
                            let applies = match enchanted_player {
                                Some(player) => player == Some(PlayerId(seat)),
                                None => who.includes(controller, PlayerId(seat)),
                            };
                            if !applies {
                                continue;
                            }
                            match modification.cast_prohibition() {
                                Some((spells, each_turn)) => {
                                    rules.cast_prohibitions.push(CastProhibition {
                                        source: Some(object_id),
                                        spells: spells.clone(),
                                        each_turn,
                                        player: PlayerId(seat),
                                        when: condition
                                            .clone()
                                            .map(|condition| (condition, controller)),
                                    });
                                }
                                // `maximum_hand_size` reads its own amount in
                                // timestamp order (CR 613.11).
                                None if matches!(**modification, Modification::MaxHandSize(_)) => {}
                                None => player_modifications[seat].push(PlayerRule {
                                    modification: modification.map_amount(|value| match value {
                                        crate::state::ability::EffectValue::Fixed(amount) => {
                                            *amount
                                        }
                                        _ => 0,
                                    }),
                                    source: object_id,
                                    slot,
                                    controller,
                                    when: condition.clone(),
                                }),
                            }
                        }
                    }
                    StaticAbility::GraveyardCardsHaveScavenge => {
                        play_rules[controller.0].scavenge_grants += 1;
                    }
                    StaticAbility::PlayPermission(play) => {
                        for (seat, rules) in play_rules.iter_mut().enumerate() {
                            if play.who.includes(controller, PlayerId(seat)) {
                                rules.play_permissions.push(StaticPlaySource {
                                    source: object_id,
                                    permanent_id: public_id,
                                    controller,
                                    slot: u8::try_from(slot).expect("static ability slot"),
                                    ability: Arc::clone(play),
                                });
                            }
                        }
                    }
                    StaticAbility::LookAtLibraryTop => {
                        permissions.library_top =
                            permissions.library_top.max(LibraryTopAccess::Controller)
                    }
                    StaticAbility::PlotLibraryTop => {
                        play_rules[controller.0].plot_library_top = true;
                    }
                    StaticAbility::RevealLibraryTop => {
                        permissions.library_top = LibraryTopAccess::Public;
                    }
                    StaticAbility::CostModification(modifier) => {
                        for (seat, rules) in play_rules.iter_mut().enumerate() {
                            if modifier.who.includes(controller, PlayerId(seat)) {
                                let modifiers = match modifier.subject {
                                    CostSubject::Spells { .. }
                                        if matches!(
                                            modifier.change,
                                            CostChange::IncreaseLife(_)
                                        ) && matches!(
                                            modifier.target,
                                            Some(CostTarget::This)
                                        ) =>
                                    {
                                        rules.target_life_costs.entry(object_id).or_default()
                                    }
                                    CostSubject::Spells { .. } => &mut rules.spell_cost_modifiers,
                                    CostSubject::Activated { .. }
                                    | CostSubject::ThisActivated { .. } => {
                                        &mut rules.activation_cost_modifiers
                                    }
                                    CostSubject::Plot => &mut rules.plot_cost_modifiers,
                                    CostSubject::Unlock => &mut unlock_modifiers[seat],
                                    CostSubject::This | CostSubject::ThisDisguise => continue,
                                };
                                modifiers.push(CostModifierSource {
                                    object: object_id,
                                    controller,
                                    modifier: Arc::clone(modifier),
                                });
                            }
                        }
                    }
                    StaticAbility::CastSpellsAsThoughFlash {
                        predicate,
                        owned,
                        condition,
                    } => permissions.flash_spells.push(FlashPermission {
                        source: object_id,
                        owned: *owned,
                        predicate: predicate.clone(),
                        condition: condition.clone(),
                    }),
                    StaticAbility::ActivateAbilitiesAsThoughHaste(predicate) => permissions
                        .activation_haste
                        .push((predicate.clone(), object_id)),
                    StaticAbility::CreatureRule {
                        scope,
                        rule: CreatureRule::StationWithToughnessWhenGreater,
                        condition: None,
                    } => {
                        if let Some(predicate) =
                            scope.inclusive_predicate(Whose::controlled_by(Actor::You))
                        {
                            permissions
                                .station_rules
                                .push((predicate.clone(), object_id));
                        }
                    }
                    _ => {}
                }
            };
            // Slots count down from 255, which never names a printed static. Each
            // grant by one source to one player keeps its own slot, so two
            // activations' once-each-turn permissions are spent independently.
            let mut grants_per_source = BTreeMap::new();
            for (ability, player, source) in granted_play_statics {
                // Keep the granting appearance's public ID across departure (CR 611.2a).
                if let Some(reference) = self.object_event_ref(source) {
                    let granted = grants_per_source.entry((player, source)).or_insert(0);
                    let slot = 255usize.saturating_sub(*granted);
                    *granted += 1;
                    apply_static_rule(ability, player, source, reference.entity, slot);
                }
            }
            let mut battlefield: [Vec<PermanentId>; 2] = Default::default();
            let mut replacement_sources: [Vec<PermanentId>; 2] = Default::default();
            let mut priority_sources: [Vec<PermanentId>; 2] = Default::default();
            let mut mana_trigger_sources: [Vec<PermanentId>; 2] = Default::default();
            let mut day_night_bound = Vec::new();
            let mut storied = [false; 2];
            let mut ascend = [false; 2];
            let mut engines = [false; 2];
            let mut legends = 0usize;
            let mut has_auras = false;
            let mut has_battles = false;
            let mut final_chapters = Vec::new();
            let mut shared_activations = Vec::new();
            for slot in 0..evaluated.len() {
                let Some(entry) = evaluated.take_slot(slot) else {
                    objects.push(None);
                    continue;
                };
                let id = PermanentId(slot);
                let permanent = self.state.permanents[id].as_ref().unwrap();
                if entry.controller != permanent.controller && !self.is_phased_out(id) {
                    control_changes.push((id, entry.controller));
                }
                let profile = if use_seed_summaries && entry.shares_seed_details {
                    if entry.seed.has_shared_activations {
                        shared_activations.push(id);
                    }
                    has_auras |= entry.seed.is_aura;
                    entry.seed.arithmetic
                } else {
                    if entry.view.has_shared_activations() {
                        shared_activations.push(id);
                    }
                    has_auras = has_auras || entry.view.has_subtype("Aura");
                    // A payment step may restore abilities suppressed by a
                    // layer. Keep their dependencies in the search.
                    arithmetic.keep_suppressed(entry.seed.arithmetic);
                    PaymentProfileBuilder::of(
                        &entry.view,
                        &self.copiable_printed(permanent.object).replacement_effects,
                    )
                };
                debug_assert_eq!(
                    profile.has_dynamic_activations(),
                    entry.view.has_dynamic_activations()
                );
                dynamic_activations |= profile.has_dynamic_activations();
                arithmetic.merge(profile);
                if !entry.view.static_abilities.is_empty() {
                    let controller = entry.controller;
                    let mut has_static = false;
                    for (slot, ability) in self.functioning_battlefield_statics(
                        permanent.object,
                        &entry.view.static_abilities,
                    ) {
                        has_static = true;
                        static_kinds.note(ability);
                        if let StaticAbility::Restriction(rule) = ability {
                            restriction_bits |= rule.kind.bit();
                            restrictions.push((id, controller, rule.clone()));
                        } else {
                            apply_static_rule(
                                ability,
                                controller,
                                permanent.object,
                                permanent.id,
                                slot,
                            );
                        }
                    }
                    if has_static {
                        battlefield[permanent.controller.0].push(id);
                    }
                }
                if !permanent.is_phased_out() {
                    let seat = permanent.controller.0;
                    if entry.seed.has_printed_replacements && entry.view.keeps_printed_abilities() {
                        replacement_sources[seat].push(id);
                    }
                    if !entry.view.activated_abilities.is_empty()
                        || self.state[permanent.object].is_face_down()
                    {
                        priority_sources[seat].push(id);
                    }
                    if !entry.view.triggered_mana_abilities.is_empty() {
                        mana_trigger_sources[seat].push(id);
                    }
                    let keywords = &entry.view.keywords;
                    if keywords.has(Keyword::Daybound) || keywords.has(Keyword::Nightbound) {
                        day_night_bound.push(id);
                    }
                    if keywords.has(Keyword::Storied) {
                        storied[entry.controller.0] = true;
                    }
                    if keywords.has(Keyword::Ascend) {
                        ascend[entry.controller.0] = true;
                    }
                    if keywords.has(Keyword::StartYourEngines) {
                        engines[entry.controller.0] = true;
                    }
                }
                legends += usize::from(entry.view.is_legendary);
                has_battles |= entry.view.types.is_battle();
                if !entry.view.triggered_abilities.is_empty() {
                    if let Some(chapter) = entry.view.final_chapter() {
                        final_chapters.push((id, chapter));
                    }
                }
                objects.push(Some(entry.view));
            }
            let mut static_sources = StaticSources {
                battlefield,
                command: evaluated.command_static_sources,
            };
            for (controller, object) in static_sources.command_objects(None) {
                let record_id = self.state[object].id;
                for (slot, ability) in self.functioning_object_statics_indexed(object) {
                    arithmetic.add_static(ability);
                    static_kinds.note(ability);
                    apply_static_rule(ability, controller, object, record_id, slot);
                }
            }
            if let Some(entries) = self.state.graveyard_static_entries.as_deref() {
                for &source in entries.keys() {
                    for (_, ability) in self.graveyard_continuous_statics(source) {
                        arithmetic.add_static(ability);
                    }
                }
            }
            for (_, object) in self.functioning_command_objects(None) {
                for replacement in &self.state[object].replacement_effects {
                    arithmetic.add_replacement(replacement);
                }
            }
            order_battlefield(self, &mut static_sources.battlefield);
            order_battlefield(self, &mut replacement_sources);
            order_battlefield(self, &mut priority_sources);
            order_battlefield(self, &mut mana_trigger_sources);
            #[cfg(debug_assertions)]
            {
                for seat in [PlayerId(0), PlayerId(1)] {
                    let replacements = self.iter_battlefield_permanents(seat).filter(|id| {
                        let face = self.copiable_printed(self.live_permanent(*id).object);
                        !objects[id.0]
                            .as_ref()
                            .unwrap()
                            .printed_replacements(face)
                            .is_empty()
                    });
                    debug_assert!(replacement_sources[seat.0].iter().copied().eq(replacements));
                    let expected = self.iter_battlefield_permanents(seat).filter(|id| {
                        let object = self.live_permanent(*id).object;
                        objects[id.0]
                            .as_ref()
                            .unwrap()
                            .static_abilities
                            .iter()
                            .any(|ability| self.static_ability_functions(object, ability))
                    });
                    debug_assert!(
                        static_sources.battlefield_ids(Some(seat)).eq(expected),
                        "StaticSources differs from functioning battlefield statics for {seat:?}"
                    );
                }
                for (seat, object) in self.functioning_command_objects(None) {
                    if self.functioning_object_statics(object).next().is_some() {
                        debug_assert!(
                            static_sources.command[seat.0].contains(&object),
                            "StaticSources missed functioning command-zone static {object:?}"
                        );
                    }
                }
            }
            let arithmetic = arithmetic.finish(evaluated.reads, evaluated.keyword_reads);
            let mut reads = evaluated.reads;
            reads.merge_state(evaluated.keyword_reads);
            for (rules, sources) in play_rules.iter_mut().zip(unlock_modifiers) {
                if !sources.is_empty() {
                    rules.unlock_costs = UnlockCosts::from_sources(sources);
                }
            }
            let activation_modifiers = std::array::from_fn(|seat| {
                play_rules[seat].has_activation_price_modifiers()
                    || player_modifications[seat].iter().any(|rule| {
                        matches!(rule.modification, Modification::SpendAnyColorToActivate(_))
                    })
            });
            let mut board = LayerBoard {
                land_counts: Default::default(),
                activation_modifiers,
                player_modifications,
                has_hand_reveal_effect,
                control_changes,
                reads,
                stack_revision: reads
                    .facts
                    .has(FactMask::STACK)
                    .then_some(self.state.stack_revision),
                dynamic_activations,
                shared_activations,
                arithmetic,
                replacement_sources,
                priority_sources,
                mana_trigger_sources,
                scoped_block_restrictions,
                restrictions,
                restriction_bits,
                static_sources,
                removes_abilities: evaluated.removes_abilities,
                only_creature_ability_loss: evaluated.only_creature_ability_loss,
                global_added_colors: evaluated.global_added_colors,
                off_battlefield_creature_types: evaluated.off_battlefield_creature_types,
                global_color_sources: evaluated.global_color_sources,
                has_layers_before_power: evaluated.has_layers_before_power,
                has_layer_effects: evaluated.has_layer_effects,
                static_kinds,
                objects,
                play_rules,
                day_night_bound,
                storied,
                ascend,
                engines,
                multiple_legends: legends >= 2,
                has_auras,
                has_battles,
                final_chapters,
            };
            if board.has_feature(BoardFeature::SpellsHaveAlternative) {
                let grants = self.alternative_grants(&board);
                for (rules, alternatives) in board.play_rules.iter_mut().zip(grants) {
                    rules.alternatives = alternatives;
                }
            }
            board
        })
    }

    fn alternative_grants(&self, board: &LayerBoard) -> [Vec<AlternativeGrant>; 2] {
        use std::ops::ControlFlow;
        let mut grants: [Vec<AlternativeGrant>; 2] = Default::default();
        let _ = self.try_for_each_functioning_static_on_board(board, None, |source, ability| {
            let StaticAbility::SpellsHaveAlternative {
                who,
                predicate,
                origin,
                once_each_turn,
                cost,
            } = ability
            else {
                return ControlFlow::Continue(());
            };
            let filter = (!predicate.is_default()).then_some(predicate);
            for (seat, entries) in grants.iter_mut().enumerate() {
                if !who.includes(source.controller, PlayerId(seat)) {
                    continue;
                }
                let group = entries.last_mut().filter(|prev| {
                    prev.origin == *origin
                        && prev.cost == **cost
                        && prev.predicate.as_deref() == filter
                        && !predicate.reads(PredicateDomain::SOURCE)
                });
                let grant = match group {
                    Some(grant) => grant,
                    None => {
                        entries.push(AlternativeGrant {
                            source: source.object,
                            origin: *origin,
                            predicate: filter.cloned().map(Box::new),
                            cost: (**cost).clone(),
                            unlimited: false,
                            once_keys: Vec::new(),
                        });
                        entries.last_mut().unwrap()
                    }
                };
                if *once_each_turn {
                    grant.once_keys.push(AbilityKey {
                        source: source.object,
                        set: AbilitySet::Printed(self.state[source.object].definition_id),
                        slot: AbilitySlot::Static(source.index),
                    });
                } else {
                    grant.unlimited = true;
                }
            }
            ControlFlow::Continue(())
        });
        grants
    }

    pub(crate) fn library_top_access(&self) -> [LibraryTopAccess; 2] {
        self.with_layer_board(|board| {
            [PlayerId(0), PlayerId(1)].map(|owner| {
                self.visible_library_top_access(owner, board.play_rules[owner.0].library_top)
            })
        })
    }

    fn visible_library_top_access(
        &self,
        owner: PlayerId,
        access: LibraryTopAccess,
    ) -> LibraryTopAccess {
        if self
            .state
            .knowledge
            .library_top_announcement
            .as_ref()
            .is_some_and(|announcement| {
                announcement.conceals(owner, self.state.zones.top(ZoneType::Library, owner))
            })
        {
            LibraryTopAccess::Hidden
        } else {
            access
        }
    }

    #[inline]
    pub(super) fn library_top_access_for(&self, owner: PlayerId) -> LibraryTopAccess {
        if !self.may_have_board_feature(BoardFeature::Visibility) {
            return LibraryTopAccess::Hidden;
        }
        self.visible_library_top_access(
            owner,
            self.with_layer_board(|board| board.play_rules[owner.0].library_top),
        )
    }

    pub(crate) fn looks_at_library_top(&self, owner: PlayerId) -> bool {
        self.library_top_access_for(owner) != LibraryTopAccess::Hidden
    }

    /// Debug check that the board and trigger index cached at the current
    /// revisions still match a fresh derivation, catching a write that
    /// advanced no revision. Runs once per write: later reads skip it.
    #[cfg(debug_assertions)]
    pub(super) fn validate_derived(&self) {
        let writes = self.state.writes();
        if self.derived.borrow().validated == Some(writes) {
            return;
        }
        if self.state.graveyard_triggers_absent() {
            for owner in [PlayerId(0), PlayerId(1)] {
                for &object in self
                    .state
                    .zones
                    .zone_objects(ZoneType::Graveyard, owner)
                    .iter()
                {
                    assert!(
                        !super::game::has_graveyard_trigger(&self.state[object].abilities),
                        "graveyard trigger marked absent"
                    );
                }
            }
        }
        let (board, index) = {
            let mut derived = self.derived.borrow_mut();
            let derived = derived.at(&self.state);
            (derived.board.clone(), derived.trigger_index.clone())
        };
        if let Some(board) = board {
            let fresh = self.compute_board(None);
            // Recompute only the aggregates populated on the cached board.
            for (seat, count) in board.land_counts.iter().enumerate() {
                if count.get().is_some() {
                    self.land_count_on(&fresh, PlayerId(seat));
                }
            }
            assert_eq!(*board, fresh, "stale layer context");
        }
        // Building the index reads the board validated just above.
        self.derived.borrow_mut().validated = Some(writes);
        if let Some(index) = index {
            let fresh = self.build_trigger_index();
            if *index != fresh {
                self.derived.borrow_mut().validated = None;
            }
            assert_eq!(*index, fresh, "stale trigger index");
        }
    }

    /// Borrow the cached [`LayerBoard`] without atomic `Arc::clone`/`Arc::drop`
    /// on revision hits. Callers must not invoke `self.derived.borrow_mut()`
    /// (e.g., `characteristics()` or trigger indexing) inside `f`.
    #[inline]
    pub(super) fn with_layer_board<R>(&self, f: impl FnOnce(&LayerBoard) -> R) -> R {
        let revisions = self.state.revisions();
        #[cfg(debug_assertions)]
        self.validate_derived();
        {
            let derived = self.derived.borrow();
            if derived.revisions == revisions {
                if let Some(board) = derived.board.as_deref() {
                    return f(board);
                }
            }
        }
        let board = self.layer_board();
        f(&board)
    }

    #[inline]
    pub(super) fn with_layer_view<R>(
        &self,
        id: PermanentId,
        f: impl FnOnce(&Characteristics) -> R,
    ) -> R {
        self.with_layer_board(|board| f(board.view(id)))
    }

    /// Colors every non-battlefield card and spell has in addition to its
    /// own (Painter's Servant, CR 613.1e).
    pub(crate) fn global_added_colors(&self) -> u8 {
        if !self.may_have_board_feature(BoardFeature::GlobalColors) {
            return 0;
        }
        self.with_layer_board(|board| board.global_added_colors)
    }

    #[inline]
    pub(crate) fn has_off_battlefield_creature_types(&self) -> bool {
        self.may_have_board_feature(BoardFeature::OffBattlefieldCreatureTypes)
            || (self.state.effects.has_added_subtypes()
                && !self.state.stack_objects.is_empty()
                && self.stack_spell_has_added_subtypes())
    }

    /// A spell cast under a permission that adds creature types (The Tomb of
    /// Aclazotz) is that type on the stack too (CR 400.7a, 613.1d).
    fn stack_spell_has_added_subtypes(&self) -> bool {
        self.state.stack_objects.iter().any(|stacked| {
            matches!(stacked, crate::state::stack_object::StackObject::Spell(spell)
                if self.object_added_subtypes(spell.object).next().is_some())
        })
    }

    fn object_added_subtypes(&self, object: ObjectId) -> impl Iterator<Item = &SubtypeId> {
        let effects = &self.state.effects;
        effects
            .has_added_subtypes()
            .then(|| effects.on(object))
            .into_iter()
            .flatten()
            .filter_map(|effect| match &effect.modification {
                Modification::AddSubtypes(types) => Some(types),
                _ => None,
            })
            .flatten()
    }

    /// Subtypes a creature card outside the battlefield (or a creature spell)
    /// has once a global creature type addition applies, when that changes
    /// its printed ones (CR 613.1d). `None` when nothing is added.
    pub(crate) fn effective_off_battlefield_subtypes(
        &self,
        object: ObjectId,
    ) -> Option<Vec<SubtypeId>> {
        let added = self.live_added_subtypes(object);
        (!added.is_empty()).then(|| {
            let mut all = self.state[object].subtypes.clone();
            all.extend(added);
            all
        })
    }

    fn live_added_subtypes(&self, object: ObjectId) -> Vec<SubtypeId> {
        let card = &self.state[object];
        if self.is_face_down_in_exile(object) || !card.types.is_creature() {
            return Vec::new();
        }
        let mut added = self.added_spell_types(object, None);
        added.retain(|t| !card.has_subtype(t));
        added
    }

    /// Both players' [`Self::off_battlefield_creature_types`], read together.
    pub(crate) fn all_off_battlefield_creature_types(&self) -> [Vec<SubtypeId>; 2] {
        if !self.may_have_board_feature(BoardFeature::OffBattlefieldCreatureTypes) {
            return Default::default();
        }
        self.with_layer_board(|board| board.off_battlefield_creature_types.clone())
    }

    pub(crate) fn global_color_sources(&self, id: ObjectId) -> Vec<String> {
        let printed = self.state[id].color_bits();
        self.color_source_names(
            None,
            self.layer_board()
                .global_color_sources
                .iter()
                .filter_map(|&(origin, added)| (added & !printed != 0).then_some(origin)),
        )
    }

    /// Effective colors of a card or spell, or zero when its printing suffices.
    pub(crate) fn color_override_bits(&self, id: ObjectId, added: u8) -> u8 {
        if added == 0 {
            return 0;
        }
        let object = &self.state[id];
        if !object.is_card() && object.kind() != crate::state::game_object::ObjectKind::Copy {
            return 0;
        }
        let printed = object.color_bits();
        if added & !printed != 0 {
            added | printed
        } else {
            0
        }
    }

    pub(super) fn layer_board(&self) -> Arc<LayerBoard> {
        let revisions = self.state.revisions();
        #[cfg(debug_assertions)]
        self.validate_derived();
        // A shared borrow on a hit: `with_layer_board` callers read the board here.
        {
            let derived = self.derived.borrow();
            if derived.revisions == revisions {
                if let Some(board) = derived.board.as_ref() {
                    return Arc::clone(board);
                }
            }
        }
        if let Some(board) = self.derived.borrow_mut().at(&self.state).board.clone() {
            return board;
        }
        let mut sources = std::mem::take(&mut self.derived.borrow_mut().sources);
        let board = Arc::new(self.compute_board(Some(&mut sources)));
        self.derived.borrow_mut().sources = sources;
        debug_assert_eq!(*board, self.compute_board(None), "stale layer source plan");
        self.derived.borrow_mut().at(&self.state).board = Some(board.clone());
        board
    }
    /// Commit layer 2 before subsequent instructions, triggers or choices.
    /// A change can end an effect lasting while its source is controlled.
    pub(crate) fn refresh_control(&mut self) {
        self.refresh_control_with(None, None);
    }

    pub(crate) fn refresh_control_with(
        &mut self,
        returned: Option<bool>,
        rule: Option<crate::experience::PresentationRule>,
    ) {
        loop {
            if !self.may_have_board_feature(BoardFeature::Control) {
                return;
            }
            let board = self.layer_board();
            if board.control_changes.is_empty() {
                return;
            }
            for &(id, controller) in &board.control_changes {
                self.commit_control_change(id, controller, returned, rule);
            }
        }
    }

    /// Whether a duration "for as long as this source has its ability" still
    /// holds: it is neither phased out nor stripped of abilities.
    pub(super) fn source_keeps_abilities(&self, id: PermanentId) -> bool {
        !self.is_phased_out(id) && !self.layer_view(id).abilities_lost
    }

    pub(super) fn layer_view(&self, id: PermanentId) -> Arc<Characteristics> {
        self.with_layer_board(|board| board.view_arc(id))
    }

    pub(super) fn colors_among_permanents(
        &self,
        player: PlayerId,
        predicate: &CardPredicate,
        asker: Asker<'_>,
    ) -> u8 {
        let scan = || {
            self.with_layer_board(|board| {
                board
                    .matching_permanents(self, player, predicate, asker)
                    .fold(0, |colors, (_, view)| colors | Color::bits(&view.colors))
            })
        };
        // A predicate can read live status (e.g. tapped) even when that
        // status doesn't invalidate the board's layered characteristics.
        if *predicate != CardPredicate::default() {
            return scan();
        }
        let cached = self
            .derived
            .borrow_mut()
            .at(&self.state)
            .totals
            .as_ref()
            .and_then(|totals| totals.colors[player.0]);
        if let Some(colors) = cached {
            debug_assert_eq!(colors, scan(), "stale permanent colors");
            return colors;
        }
        let colors = scan();
        self.derived.borrow_mut().totals_mut().colors[player.0] = Some(colors);
        colors
    }

    fn controls_named_artifact(
        &self,
        player: PlayerId,
        predicate: &CardPredicate,
        asker: Asker<'_>,
    ) -> bool {
        let scan = || {
            self.with_layer_board(|board| {
                board
                    .matching_permanents(self, player, predicate, asker)
                    .next()
                    .is_some()
            })
        };
        let cached = self
            .derived
            .borrow_mut()
            .at(&self.state)
            .totals
            .as_ref()
            .and_then(|totals| totals.named_artifact.as_ref())
            .filter(|entry| entry.predicate == *predicate)
            .and_then(|entry| entry.present[player.0]);
        if let Some(present) = cached {
            debug_assert_eq!(present, scan(), "stale named artifact");
            return present;
        }
        let present = scan();
        // Extra restrictions can read live status or the asking source.
        let exact = CardPredicate::card_type(crate::state::card::CardType::Artifact)
            .with(|fields| fields.named = predicate.fast().named);
        if *predicate == exact {
            let mut derived = self.derived.borrow_mut();
            let slot = &mut derived.totals_mut().named_artifact;
            let entry = match slot {
                Some(entry) if entry.predicate == exact => entry,
                _ => slot.insert(Arc::new(NamedArtifact {
                    predicate: exact,
                    present: [None; 2],
                })),
            };
            Arc::make_mut(entry).present[player.0] = Some(present);
        }
        present
    }

    /// Permanents `controller` controls matching `predicate`, for costs and
    /// limits asked once per ability or card.
    pub(super) fn controlled_matches(
        &self,
        controller: PlayerId,
        predicate: &CardPredicate,
        asker: Asker<'_>,
    ) -> u8 {
        let scan = || {
            let count = self.count_battlefield_matching(controller, predicate, asker);
            u8::try_from(count).unwrap_or(u8::MAX)
        };
        if predicate.reads(PredicateDomain::SOURCE) {
            return scan();
        }
        let cached = self
            .derived
            .borrow_mut()
            .at(&self.state)
            .totals
            .as_ref()
            .and_then(|totals| totals.matches.get(predicate))
            .and_then(|counts| counts[controller.0]);
        if let Some(count) = cached {
            debug_assert_eq!(count, scan(), "stale match count");
            return count;
        }
        let count = scan();
        self.derived
            .borrow_mut()
            .totals_mut()
            .matches
            .entry(Box::new(predicate.clone()))
            .or_default()[controller.0] = Some(count);
        count
    }

    /// One immutable board read for a whole-board consumer. In debug this
    /// validates the entire board once, rather than once per permanent.
    pub(super) fn layer_views(
        &self,
        ids: impl Iterator<Item = PermanentId>,
    ) -> impl Iterator<Item = (PermanentId, Arc<Characteristics>)> {
        let board = self.layer_board();
        ids.filter_map(move |id| {
            board
                .objects
                .get(id.0)
                .and_then(Clone::clone)
                .map(|view| (id, view))
        })
    }
    pub fn characteristics(&self, id: PermanentId) -> Arc<Characteristics> {
        let fast = self.with_layer_board(|board| {
            let raw = board.view(id);
            if !board.needs_finalization() || !raw.has_activations() {
                Some(board.view_arc(id))
            } else {
                None
            }
        });
        if let Some(view) = fast {
            #[cfg(debug_assertions)]
            {
                debug_assert_eq!(
                    view,
                    self.finalize_characteristics(id, self.layer_view(id)),
                    "characteristics fast path diverged"
                );
            }
            return view;
        }
        self.characteristics_from(id, || self.layer_view(id))
    }
    /// Read several final views at one immutable game state, preserving the
    /// caller's order. Each cached finalized view still has its independent
    /// debug recomputation.
    pub(crate) fn characteristics_many<'a>(
        &'a self,
        ids: impl Iterator<Item = PermanentId> + 'a,
    ) -> impl Iterator<Item = (PermanentId, Arc<Characteristics>)> + 'a {
        let board = self.layer_board();
        let needs_finalization = board.needs_finalization();
        ids.filter_map(move |id| {
            let raw = board.objects.get(id.0).and_then(Clone::clone)?;
            let view = if !needs_finalization || !raw.has_activations() {
                #[cfg(debug_assertions)]
                {
                    debug_assert_eq!(
                        raw,
                        self.finalize_characteristics(id, raw.clone()),
                        "characteristics_many fast path diverged"
                    );
                }
                raw
            } else {
                self.characteristics_from(id, || raw)
            };
            Some((id, view))
        })
    }
    /// Borrow `raw` directly when `board` needs no activation finalization for
    /// the permanent's controller, even when another player pays (CR 602.2).
    #[inline]
    pub(super) fn finalized_view<'a>(
        &self,
        board: &'a LayerBoard,
        controller: PlayerId,
        id: PermanentId,
        raw: &'a Characteristics,
    ) -> CharacteristicsRef<'a> {
        if raw.has_activations() && board.needs_finalization_for(controller) {
            CharacteristicsRef::Owned(self.characteristics_from(id, || board.view_arc(id)))
        } else {
            #[cfg(debug_assertions)]
            if raw.has_activations() {
                debug_assert_eq!(
                    *raw,
                    *self.finalize_characteristics(id, board.view_arc(id)),
                    "finalized_view fast path diverged"
                );
            }
            CharacteristicsRef::Borrowed(raw)
        }
    }

    fn characteristics_from(
        &self,
        id: PermanentId,
        raw: impl FnOnce() -> Arc<Characteristics>,
    ) -> Arc<Characteristics> {
        let revisions = self.state.revisions();
        let fast = {
            let derived = self.derived.borrow();
            if derived.revisions == revisions {
                Some(derived.characteristics.get(id.0).and_then(Clone::clone))
            } else {
                None
            }
        };
        let cached = match fast {
            Some(hit) => hit,
            None => self
                .derived
                .borrow_mut()
                .at(&self.state)
                .characteristics
                .get(id.0)
                .and_then(Clone::clone),
        };
        if let Some(view) = cached {
            #[cfg(debug_assertions)]
            {
                debug_assert_eq!(
                    view,
                    self.finalize_characteristics(id, raw()),
                    "stale characteristics"
                );
            }
            return view;
        }
        let view = self.finalize_characteristics(id, raw());
        let mut derived = self.derived.borrow_mut();
        let cache = &mut derived.at(&self.state).characteristics;
        cache.resize(self.state.permanents.len(), None);
        if let Some(slot) = cache.get_mut(id.0) {
            *slot = Some(view.clone());
        }
        view
    }
    fn finalize_characteristics(
        &self,
        id: PermanentId,
        mut view: Arc<Characteristics>,
    ) -> Arc<Characteristics> {
        // Only activations need finalization. Every other view is already
        // complete and can share the board's immutable allocation across reads.
        if !view.has_activations() {
            return view;
        }
        let Some(permanent) = self.state.permanents.get(id.0).and_then(Option::as_ref) else {
            return view;
        };
        let board = self.layer_board();
        if !board.activation_modifiers[permanent.controller.0] && !view.has_dynamic_activations() {
            return view;
        }

        for index in 0..view.activated_abilities.len() {
            let ability = &view.activated_abilities[index];
            let cost = ability.mana_cost.clone();
            let cost =
                if cost.x == 0 && cost.monocolored_hybrid().is_empty() && !ability.has_mode_costs()
                {
                    self.price_activation_cost(&board, id, ability, cost)
                } else {
                    cost
                };
            let output = if ability.mana_cost.x == 0 && ability.has_dynamic_mana_output() {
                let mut frame = Frame::new(permanent.controller, Vec::new());
                frame.bind_source(Some(permanent.object), Some(permanent.object));
                ability.mana_parts().and_then(|(output, _)| {
                    if output.context_reads().reads(ContextMask::PAID_COST) {
                        return None;
                    }
                    self.current_mana_output(output, &frame, permanent.chosen.as_deref())
                })
            } else {
                None
            };
            if cost != ability.mana_cost || output.is_some() {
                if let Some(details) = self.matching_priced_details(&board, id, &view, &cost) {
                    #[cfg(debug_assertions)]
                    {
                        let mut expected = (*view.details).clone();
                        expected.activated_abilities[0].mana_cost = cost;
                        debug_assert_eq!(*details, expected);
                    }
                    Arc::make_mut(&mut view).details = details;
                    return view;
                }
                let ability =
                    &mut Arc::make_mut(&mut view).details_mut().activated_abilities[index];
                ability.mana_cost = cost;
                if let (Some(output), Some(effects)) = (output, ability.effects.effects_mut()) {
                    effects[0] = output;
                }
            }
        }
        self.tax_fixed_mana(&board, id, &mut view);
        view
    }

    /// Tokens created together often occupy consecutive slots. Price each
    /// independently, then share only the heap fields when the sole change
    /// is the same price. Counters and other layer results stay per permanent.
    fn matching_priced_details(
        &self,
        board: &LayerBoard,
        id: PermanentId,
        view: &Characteristics,
        cost: &ManaCost,
    ) -> Option<Arc<CharacteristicDetails>> {
        let [ability] = view.activated_abilities.as_slice() else {
            return None;
        };
        if !view.mana_abilities.is_empty() || ability.pays_inline() {
            return None;
        }
        let slot = id.0.checked_sub(1)?;
        let derived = self.derived.borrow();
        let previous = derived.characteristics.get(slot)?.as_ref()?;
        (previous.activated_abilities.first()?.mana_cost == *cost
            && board.get(PermanentId(slot))?.details == view.details)
            .then(|| Arc::clone(&previous.details))
    }

    /// A fixed `{T}: Add` ability an activation price taxes becomes a priced
    /// activated mana ability, so one view feeds payment, offers and the
    /// autotapper.
    fn tax_fixed_mana(&self, board: &LayerBoard, id: PermanentId, view: &mut Arc<Characteristics>) {
        let Some(mut ability) = fixed_activation(&view.mana_abilities, 0) else {
            return;
        };
        let cost = self.price_activation_cost(board, id, &ability, ManaCost::default());
        if cost == ManaCost::default() {
            return;
        }
        ability.mana_cost = cost;
        let details = Arc::make_mut(view).details_mut();
        details.mana_abilities.clear();
        details.activated_abilities.push(ability);
    }

    pub(super) fn layer_state_condition(
        &self,
        condition: &Condition,
        controller: PlayerId,
        source: ObjectId,
    ) -> bool {
        debug_assert!(!matches!(
            condition,
            Condition::Compare { .. }
                | Condition::IsPrime(_)
                | Condition::ControlsDistinctNamesAtLeast { .. }
                | Condition::AllOf(_)
                | Condition::AnyOf(_)
                | Condition::Not(_)
        ));
        self.condition_holds(condition, controller, None, Some(source), None)
    }
    /// Power and toughness in the object's current zone (CR 604.3): a
    /// characteristic-defining ability applies everywhere. On the stack
    /// "you" means the spell's controller; elsewhere off the battlefield it
    /// means the owner (CR 109.5), including owned outside-game copies.
    pub fn object_pt(&self, object_id: ObjectId) -> (i32, i32) {
        if let Some(permanent) = self.state.permanent_of(object_id) {
            return self.with_layer_view(permanent, Characteristics::pt);
        }
        // An outside-game card is allocated but in no zone.
        let object = self
            .state
            .object(object_id)
            .unwrap_or_else(|_| self.state.entry_object(object_id));
        let Some(cda) = object.pt_cda().filter(|_| {
            self.object_ability_functions(
                object_id,
                crate::flow::functioning_abilities::FunctionZones::AllZones,
            )
        }) else {
            return (object.power.unwrap_or(0), object.toughness.unwrap_or(0));
        };
        let controller = self
            .spell_on_stack(object_id)
            .map(|spell| spell.controller)
            .unwrap_or(object.owner);
        self.off_battlefield_pt(object, controller, Some(cda))
    }

    /// Contextual predicates must read CDA power rather than a printed star's
    /// placeholder. Layer computation itself uses its explicit board context.
    pub(crate) fn object_matches_predicate(
        &self,
        object: ObjectId,
        predicate: &CardPredicate,
        asker: Asker<'_>,
    ) -> bool {
        if let Some(id) = self.state.permanent_of(object) {
            return self.permanent_matches_predicate(id, predicate, asker);
        }
        self.with_predicate_source(asker, predicate, |source| {
            let added_colors = if predicate.reads(PredicateDomain::COLORS) {
                self.global_added_colors()
            } else {
                0
            };
            let creature_types = if predicate.reads(PredicateDomain::SUBTYPES) {
                self.all_off_battlefield_creature_types()
            } else {
                Default::default()
            };
            let matches = self.off_battlefield_matcher(
                predicate,
                source,
                added_colors,
                &creature_types,
                |id| self.object_pt(id),
            );
            matches(object)
        })
    }

    /// Supply the source's effective name and entry choice for this appearance.
    /// Layer computation supplies its current view instead of reading the final board.
    pub(super) fn object_predicate_source<'a>(
        &'a self,
        asker: Asker<'a>,
        predicate: &CardPredicate,
        view: impl FnOnce(PermanentId) -> Option<&'a Characteristics>,
    ) -> Option<PredicateSource<'a>> {
        if !predicate.reads(PredicateDomain::SOURCE) {
            return None;
        }
        if let Asker::PendingSpell(face) = asker {
            return Some(PredicateSource {
                name: face.name,
                chosen: None,
                exiled_name: None,
                exiled_card_types: None,
                legendary_name_you_control: None,
                other_permanent_named: None,
                lands_you_control: None,
                token_name_you_control: None,
                room_name_you_control: None,
                combat: Some(self),
                power: None,
                controller: None,
                object: None,
                mana_spent: None,
                colors: face.color_bits() | self.global_added_colors(),
                attached: None,
                grantor: None,
            });
        }
        let object = asker.object()?;
        let permanent = self.state.permanent_of(object);
        let view = permanent.and_then(view);
        let name = view
            .map(|view| view.name)
            .or_else(|| self.object_lki(object).map(|lki| lki.battlefield.name))
            .unwrap_or_else(|| self.state.source_base(object).1.name);
        let entry_choice = || match permanent {
            Some(id) => self.live_permanent(id).chosen.as_deref(),
            None => self
                .object_lki(object)
                .and_then(|lki| lki.battlefield.chosen.as_deref())
                .or_else(|| {
                    self.state
                        .object(object)
                        .ok()
                        .and_then(|object| object.chosen_value())
                }),
        };
        let chosen = match asker {
            Asker::Entering(_, chosen) => Some(chosen),
            Asker::Frame(frame) => frame.scope().chosen_value.as_deref().or_else(entry_choice),
            _ => entry_choice(),
        };
        Some(PredicateSource {
            name,
            chosen,
            exiled_name: None,
            exiled_card_types: None,
            legendary_name_you_control: None,
            other_permanent_named: None,
            lands_you_control: None,
            token_name_you_control: None,
            room_name_you_control: None,
            combat: Some(self),
            power: predicate
                .reads(PredicateDomain::SOURCE_POWER)
                .then(|| {
                    view.map(|view| view.power)
                        .or_else(|| self.object_lki(object).map(|lki| lki.power))
                })
                .flatten(),
            controller: match asker {
                Asker::Frame(frame) => Some(frame.actor),
                _ => permanent
                    .map(|id| self.live_permanent(id).controller)
                    .or_else(|| self.object_lki(object).map(|lki| lki.controller)),
            },
            object: Some(object),
            colors: if predicate.reads(PredicateDomain::COLORS) {
                match view {
                    Some(view) => crate::state::mana::Color::bits(&view.colors),
                    // A departed object reads its last known colors (CR 608.2h).
                    None if self.state.object(object).is_err() => {
                        self.object_lki(object).map_or(0, |lki| {
                            crate::state::mana::Color::bits(&lki.battlefield.colors)
                        })
                    }
                    None => {
                        let printed = match self.spell_on_stack(object) {
                            Some(spell) => crate::cards::content_pack::spell_face(
                                &self.state[object],
                                spell.profile,
                            )
                            .map_or_else(
                                || self.state[object].color_bits(),
                                |face| face.color_bits(),
                            ),
                            None => self.state[object].color_bits(),
                        };
                        printed | self.global_added_colors()
                    }
                }
            } else {
                0
            },
            mana_spent: predicate
                .reads(PredicateDomain::MANA_SPENT)
                .then(|| match asker {
                    // An entering spell's payment rides its frame (CR 601.2h).
                    Asker::Frame(frame) => i32::from(frame.env.spent.total()),
                    _ => self.source_spent_to_cast(
                        object,
                        &crate::state::ability::EffectValue::ManaSpentToCast {
                            color: None,
                            from: None,
                        },
                    ),
                }),
            grantor: match asker {
                Asker::Frame(frame) => frame.env.grantor,
                _ => None,
            },
            attached: if predicate.reads(PredicateDomain::ATTACHMENT) {
                match permanent {
                    Some(id) => self.live_permanent(id).attached_object(),
                    None => self
                        .object_lki(object)
                        .and_then(|lki| lki.attached_to?.object()),
                }
            } else {
                None
            },
        })
    }

    /// Keep the live source's layer view borrowed for this match. The lookup
    /// runs only when the predicate needs it, outside partial layer evaluation.
    pub(super) fn with_predicate_source(
        &self,
        asker: Asker<'_>,
        predicate: &CardPredicate,
        matches: impl FnOnce(Option<PredicateSource<'_>>) -> bool,
    ) -> bool {
        let mut view = None;
        let source = self.object_predicate_source(asker, predicate, |id| {
            Some(view.insert(self.layer_view(id)))
        });
        self.with_namesakes(None, None, source, |source| {
            self.with_linked_predicate_source(asker, source, matches)
        })
    }

    fn with_linked_predicate_source(
        &self,
        asker: Asker<'_>,
        source: Option<PredicateSource<'_>>,
        matches: impl FnOnce(Option<PredicateSource<'_>>) -> bool,
    ) -> bool {
        let Some(source) = source else {
            return matches(None);
        };
        let linked = match asker {
            Asker::Linked(linked) => Some(linked),
            Asker::TargetList(linked, _) => Some(*linked),
            Asker::Frame(frame) => self.linked_ability_source(frame),
            _ => None,
        };
        let Some(linked) = linked else {
            return matches(Some(source));
        };
        let exiled_name = |name: NameId| {
            self.linked_exiled_cards(linked)
                .any(|card| card.name == name)
        };
        let exiled_card_types = || self.linked_exiled_card_types(linked);
        matches(Some(PredicateSource {
            exiled_name: Some(&exiled_name),
            exiled_card_types: Some(&exiled_card_types),
            ..source
        }))
    }

    fn linked_exiled_cards(
        &self,
        linked: LinkedAbilitySource,
    ) -> impl Iterator<Item = &PrintedCharacteristics> {
        self.state.exiled_with(linked).filter_map(move |object| {
            self.state.card_of(object)?;
            Some(&*self.state[object])
        })
    }

    /// Distinct card types among cards still in exile with this ability (CR 607.2a, 205.2a).
    pub(crate) fn linked_exiled_card_types(&self, linked: LinkedAbilitySource) -> CardTypes {
        CardTypes::new(
            self.linked_exiled_cards(linked)
                .flat_map(|card| card.types.types.iter().copied()),
        )
    }

    pub(crate) fn graveyard_arrival(
        &self,
        object: ObjectId,
        reads_arrival: bool,
    ) -> Option<GraveyardArrival> {
        if reads_arrival && self.state.zones.zone_of(object) == Some(ZoneType::Graveyard) {
            self.state.turn.graveyard_arrival(object)
        } else {
            None
        }
    }

    /// Inspect the predicate once per scan. Each matching attempt reads that card's
    /// values, with CDA power and toughness supplied by the caller's current
    /// layer.
    pub(super) fn off_battlefield_matcher<'a>(
        &'a self,
        predicate: &'a CardPredicate,
        source: Option<PredicateSource<'a>>,
        added_colors: u8,
        creature_types: &'a [Vec<SubtypeId>; 2],
        pt: impl Fn(ObjectId) -> (i32, i32) + 'a,
    ) -> impl Fn(ObjectId) -> bool + 'a {
        let reads_mana_value = predicate.reads(PredicateDomain::MANA_VALUE);
        let reads_pt = predicate.reads(PredicateDomain::PT);
        let reads_arrival = predicate.reads(PredicateDomain::GRAVEYARD_ARRIVAL);
        let reads_warped = predicate.reads(PredicateDomain::WARPED);
        let reads_subtypes = predicate.reads(PredicateDomain::SUBTYPES);
        let global_types = reads_subtypes && creature_types.iter().any(|types| !types.is_empty());
        let check_types =
            reads_subtypes && (global_types || self.state.effects.has_added_subtypes());
        move |id| {
            let object = &self.state[id];
            let hidden = self.is_face_down_in_exile(id);
            let added_subtypes = if check_types && !hidden {
                let global = if global_types {
                    let player = self.spell_controller(id).unwrap_or(object.owner);
                    creature_types[player.0].as_slice()
                } else {
                    &[]
                };
                self.added_creature_types(id, global)
            } else {
                Cow::Borrowed(&[][..])
            };
            predicate.matches(
                &PrintedTarget {
                    face: object,
                    kind: object.kind(),
                    candidate: Some(id),
                    has_counter: &|kind| {
                        self.state
                            .object_counters
                            .get(&id)
                            .is_some_and(|counters| counters.get(kind) > 0)
                    },
                    mana_value: if reads_mana_value {
                        self.object_mana_value(id)
                    } else {
                        0
                    },
                    pt: if reads_pt { pt(id) } else { (0, 0) },
                    arrival: self.graveyard_arrival(id, reads_arrival),
                    warped: reads_warped && self.is_warped(id),
                    face_down: object.is_face_down() || hidden,
                    added_colors,
                    added_subtypes: &added_subtypes,
                },
                source.as_ref(),
            )
        }
    }

    /// Combine global and spell-specific grants without copying the common case.
    fn added_creature_types<'t>(
        &self,
        object: ObjectId,
        global: &'t [SubtypeId],
    ) -> Cow<'t, [SubtypeId]> {
        let mut types = Cow::Borrowed(global);
        for added in self.object_added_subtypes(object) {
            if !types.contains(added) {
                types.to_mut().push(*added);
            }
        }
        types
    }

    /// Creature types a creature spell's controller's statics give it. A spell
    /// not yet on the stack is controlled by `caster` (CR 601.2a); without one,
    /// a departed spell without LKI keeps its owner from provenance (CR 400.7).
    #[inline]
    pub(crate) fn spell_creature_types(
        &self,
        object: ObjectId,
        caster: Option<PlayerId>,
    ) -> Vec<SubtypeId> {
        if !self.has_off_battlefield_creature_types() {
            return Vec::new();
        }
        self.added_spell_types(object, caster)
    }

    fn added_spell_types(&self, object: ObjectId, caster: Option<PlayerId>) -> Vec<SubtypeId> {
        if !self.may_have_board_feature(BoardFeature::OffBattlefieldCreatureTypes) {
            return self.added_creature_types(object, &[]).into_owned();
        }
        let controller = self.spell_controller(object).or(caster).unwrap_or_else(|| {
            self.state
                .objects
                .provenance(object)
                .map_or_else(|| self.state[object].owner, |(_, owner, _)| owner)
        });
        self.with_layer_board(|board| {
            self.added_creature_types(object, &board.off_battlefield_creature_types[controller.0])
                .into_owned()
        })
    }

    pub(super) fn exhaust_reuse_available(&self, player: PlayerId) -> bool {
        self.active_player() == player
            && self.state.turn.history[player.0].exhaust_abilities_activated == 0
            && self.player_has(player, &Modification::ReuseExhaustOnceEachTurn)
    }

    /// Further loyalty activations granted to this permanent this turn
    /// (CR 606.3); each record stacks.
    pub(crate) fn extra_loyalty_activations(&self, object: ObjectId) -> u8 {
        self.state
            .effects
            .on(object)
            .filter_map(|effect| match effect.modification {
                Modification::ExtraLoyaltyActivations(n) => Some(n),
                _ => None,
            })
            .fold(0, u8::saturating_add)
    }

    /// Loyalty activations per turn the controller's effects and functioning
    /// statics allow `permanent` (CR 606.3, CR 101.1); the greatest count wins
    /// and a static whose source lost the ability no longer applies
    /// (CR 613.1f).
    pub(crate) fn loyalty_activations_per_turn(
        &self,
        permanent: PermanentId,
        controller: PlayerId,
    ) -> u8 {
        let granted = |modification: &Modification, asker: Asker<'_>| match modification {
            Modification::LoyaltyActivationsPerTurn {
                planeswalkers,
                count,
            } if self.permanent_matches_predicate(permanent, planeswalkers, asker) => Some(*count),
            _ => None,
        };
        let from_effects = self
            .player_effects(controller)
            .filter_map(|effect| granted(&effect.modification, Asker::SourceNotKept));
        if self.with_layer_board(|board| board.player_modifications[controller.0].is_empty()) {
            return from_effects.fold(1, u8::max);
        }
        let board = self.layer_board();
        let from_statics = board.player_modifications[controller.0]
            .iter()
            .filter(|rule| rule.applies(self))
            .filter_map(|rule| granted(&rule.modification, Asker::Source(rule.source)));
        from_effects.chain(from_statics).fold(1, u8::max)
    }

    /// What stretches `player`'s per-object activation limits right now.
    pub(crate) fn activation_limits(&self, player: PlayerId) -> ActivationLimits {
        let active = self.active_player() == player;
        let exhaust = active && self.state.turn.history[player.0].exhaust_abilities_activated == 0;
        let mut limits = ActivationLimits::default();
        for effect in self.player_effects(player) {
            match effect.modification {
                Modification::ReuseExhaustOnceEachTurn => limits.reuse_exhaust = exhaust,
                Modification::ExtraBoastActivation => limits.extra_boast = active,
                Modification::CantActivatePowerUp => limits.power_up_barred = true,
                _ => {}
            }
        }
        if self.with_layer_board(|board| board.player_modifications[player.0].is_empty()) {
            return limits;
        }
        // Conditions can read the board recursively.
        let board = self.layer_board();
        for rule in &board.player_modifications[player.0] {
            match rule.modification {
                Modification::ReuseExhaustOnceEachTurn if exhaust && rule.applies(self) => {
                    limits.reuse_exhaust = true
                }
                Modification::ExtraBoastActivation if active && rule.applies(self) => {
                    limits.extra_boast = true
                }
                Modification::ExtraPowerUpActivation if rule.applies(self) => {
                    limits.extra_power_up = limits.extra_power_up.saturating_add(1)
                }
                _ => {}
            }
        }
        limits
    }

    /// Read the amount assigned without changing the creature's own power.
    fn station_power(&self, board: &LayerBoard, id: PermanentId) -> i32 {
        let view = board.view(id);
        let controller = self.live_permanent(id).controller;
        self.power_or_toughness(board, controller, view.pt(), |predicate, source| {
            let source = self.object_predicate_source(Asker::Source(source), predicate, |id| {
                Some(board.view(id))
            });
            matches_view(self, id, predicate, view, source)
        })
    }

    fn power_or_toughness(
        &self,
        board: &LayerBoard,
        controller: PlayerId,
        (power, toughness): (i32, i32),
        matches: impl Fn(&CardPredicate, ObjectId) -> bool,
    ) -> i32 {
        if toughness > power
            && board.play_rules[controller.0]
                .station_rules
                .iter()
                .any(|(predicate, source)| matches(predicate, *source))
        {
            toughness
        } else {
            power.max(0)
        }
    }

    /// Station reads the paid creature as it is or last existed (CR 608.2h),
    /// with the statics that are functioning when the amount is read.
    pub(super) fn station_amount(&self, object: ObjectId) -> i32 {
        self.with_layer_board(|board| {
            if let Some(id) = self.state.permanent_of(object) {
                return self.station_power(board, id);
            }
            self.object_lki(object).map_or(0, |lki| {
                self.power_or_toughness(
                    board,
                    lki.controller,
                    (lki.power, lki.toughness),
                    |predicate, source| {
                        let source =
                            self.object_predicate_source(Asker::Source(source), predicate, |id| {
                                Some(board.view(id))
                            });
                        super::layers::matches_departure(
                            lki,
                            predicate,
                            source,
                            self.state.turn.turn_number,
                        )
                    },
                )
            })
        })
    }

    pub(super) fn lki_matches_predicate(
        &self,
        lki: &crate::state::game_object::PermanentLki,
        predicate: &CardPredicate,
        asker: Asker<'_>,
    ) -> bool {
        self.with_predicate_source(asker, predicate, |source| {
            super::layers::matches_departure(lki, predicate, source, self.state.turn.turn_number)
        })
    }

    pub(super) fn card_this_way_matches(
        &self,
        frame: &Frame,
        object: ObjectId,
        predicate: &CardPredicate,
        asker: Asker<'_>,
    ) -> bool {
        // An unrevealed discard to a hidden zone has no known characteristics (CR 701.9c).
        if frame.results().hidden_this_way.contains(&object) {
            return *predicate == CardPredicate::default();
        }
        // "Revealed this way" reads the printed card, not the face-down mask.
        if self
            .state
            .object(object)
            .is_ok_and(|card| card.is_face_down())
        {
            return self.printing_matches_predicate(object, predicate, asker);
        }
        self.recorded_object_matches_predicate(object, predicate, asker)
    }

    /// A recorded event can still ask what its departed card was. Read the
    /// retained base and LKI independently of the object's later appearances.
    pub(crate) fn recorded_object_matches_predicate(
        &self,
        object: ObjectId,
        predicate: &CardPredicate,
        asker: Asker<'_>,
    ) -> bool {
        if self.state.live(object).is_some() {
            return self.object_matches_predicate(object, predicate, asker);
        }
        if let Some(lki) = self.object_lki(object) {
            return self.lki_matches_predicate(lki, predicate, asker);
        }
        self.printing_matches_predicate(object, predicate, asker)
    }

    pub(crate) fn printing_matches_predicate(
        &self,
        object: ObjectId,
        predicate: &CardPredicate,
        asker: Asker<'_>,
    ) -> bool {
        let (_, printing) = self
            .state
            .objects
            .retained_base(object)
            .expect("retained printing");
        let (_, owner, kind) = self
            .state
            .objects
            .provenance(object)
            .expect("recorded provenance");
        let pt = if predicate.reads(PredicateDomain::PT) {
            self.printed_pt(printing, owner)
        } else {
            (0, 0)
        };
        self.with_predicate_source(asker, predicate, |source| {
            predicate.matches(
                &PrintedTarget {
                    candidate: Some(object),
                    pt,
                    added_colors: self.recorded_predicate_colors(object, predicate),
                    ..PrintedTarget::new(printing, kind)
                },
                source.as_ref(),
            )
        })
    }

    /// A cast this turn asks what was cast. A departed Adventure still
    /// matches as the inset spell recorded at cast time.
    pub(super) fn recorded_cast_matches_predicate(
        &self,
        cast: RecordedCast,
        predicate: &CardPredicate,
        asker: Asker<'_>,
    ) -> bool {
        // Exclude only the spell that became this permanent. Blinking or
        // recasting creates a new object (CR 400.7).
        if predicate.source_relation() == Some(crate::state::predicate::SourceRelation::Other)
            && asker
                .object()
                .and_then(|source| self.state.spell_entry(source))
                .is_some_and(|entry| entry.cast_spell == Some(cast.object))
        {
            return false;
        }
        self.recorded_spell_matches_predicate(cast.object, cast.profile, predicate, asker)
    }

    /// Unidentified and recorded casts for one seat (CR 601.2i). A referee's
    /// unidentified casts satisfy only an unrestricted spell predicate.
    fn matching_casts_this_turn<'a>(
        &'a self,
        seat: PlayerId,
        predicate: &'a CardPredicate,
        excluded: Option<ObjectId>,
        asker: Asker<'a>,
    ) -> (usize, impl Iterator<Item = &'a RecordedCast> + 'a) {
        let casts = &self.state.turn.casts;
        let unrestricted = predicate.is_default();
        let unidentified = if unrestricted {
            casts.unidentified[seat.0] as usize
        } else {
            0
        };
        let recorded = casts.this_turn[seat.0].iter().filter(move |&&cast| {
            Some(cast.object) != excluded
                && (unrestricted || self.recorded_cast_matches_predicate(cast, predicate, asker))
        });
        (unidentified, recorded)
    }

    pub(super) fn spells_cast_this_turn(
        &self,
        seat: PlayerId,
        predicate: &CardPredicate,
        excluded: Option<ObjectId>,
        asker: Asker<'_>,
    ) -> usize {
        let (unidentified, recorded) =
            self.matching_casts_this_turn(seat, predicate, excluded, asker);
        let count = if excluded.is_none() && predicate.is_default() {
            self.state.turn.casts.this_turn[seat.0].len()
        } else {
            recorded.count()
        };
        unidentified + count
    }

    /// Creature types a global addition gives a spell or card (CR 613.1d);
    /// a departed spell keeps its controller's.
    fn recorded_predicate_subtypes(
        &self,
        object: ObjectId,
        predicate: &CardPredicate,
    ) -> Vec<SubtypeId> {
        if !predicate.reads(PredicateDomain::SUBTYPES) || !self.has_off_battlefield_creature_types()
        {
            Vec::new()
        } else if self.state.live(object).is_some() {
            self.live_added_subtypes(object)
        } else {
            self.added_spell_types(object, None)
        }
    }

    /// Departed spells keep their stack colors (CR 608.2h).
    fn recorded_predicate_colors(&self, object: ObjectId, predicate: &CardPredicate) -> u8 {
        if !predicate.reads(PredicateDomain::COLORS) {
            return 0;
        }
        self.state.spell_lki.get(&object).map_or_else(
            || self.global_added_colors(),
            |spell| Color::bits(&spell.colors),
        )
    }

    /// All five color tests of spell_matches_predicate in one lookup (CR 608.2h).
    pub(super) fn source_color_bits(&self, object: ObjectId) -> u8 {
        let colors = if let Some(id) = self.state.permanent_of(object) {
            self.with_layer_board(|board| Color::bits(&board.view(id).colors))
        } else if self.state.live(object).is_some() {
            self.state[object].color_bits() | self.global_added_colors()
        } else if let Some(lki) = self.object_lki(object) {
            Color::bits(&lki.battlefield.colors)
        } else if let Some(spell) = self.state.spell_lki.get(&object) {
            let face = self.state.recorded_spell_printing(object, spell.profile);
            face.color_bits() | Color::bits(&spell.colors)
        } else {
            self.state.source_base(object).1.color_bits() | self.global_added_colors()
        };
        colors & ((1 << Color::COLORS.len()) - 1)
    }

    /// A departed spell uses the profile of that exact stack incarnation.
    pub(super) fn spell_matches_predicate(
        &self,
        object: ObjectId,
        predicate: &CardPredicate,
        asker: Asker<'_>,
    ) -> bool {
        let profile = self
            .state
            .spell_lki
            .get(&object)
            .map_or(SpellProfile::Front, |spell| spell.profile);
        self.recorded_spell_matches_predicate(object, profile, predicate, asker)
    }

    fn recorded_spell_matches_predicate(
        &self,
        object: ObjectId,
        profile: SpellProfile,
        predicate: &CardPredicate,
        asker: Asker<'_>,
    ) -> bool {
        if profile.is_front() || self.state.live(object).is_some() {
            return self.recorded_object_matches_predicate(object, predicate, asker);
        }
        let (_, _, kind) = self
            .state
            .objects
            .provenance(object)
            .expect("recorded provenance");
        let spell = self.state.recorded_spell_printing(object, profile);
        self.with_predicate_source(asker, predicate, |source| {
            predicate.matches_printed_spell(
                Some(object),
                spell,
                kind,
                source.as_ref(),
                self.recorded_predicate_colors(object, predicate),
                &self.recorded_predicate_subtypes(object, predicate),
            )
        })
    }

    pub(crate) fn spell_keywords(&self, object: ObjectId, controller: PlayerId) -> Keywords {
        let mut keywords = Keywords::default();
        self.for_each_spell_keyword_source(object, controller, |source| {
            keywords = keywords.union(source);
        });
        keywords
    }

    /// CR 702.40b: each instance triggers separately, even when the keyword
    /// is already present on the spell.
    pub(super) fn spell_storm_instances(&self, object: ObjectId, controller: PlayerId) -> u8 {
        let mut instances = 0u8;
        self.for_each_spell_keyword_source(object, controller, |source| {
            if source.has(Keyword::Storm) {
                instances = instances.saturating_add(1);
            }
        });
        instances
    }

    fn for_each_spell_keyword_source(
        &self,
        object: ObjectId,
        controller: PlayerId,
        mut visit: impl FnMut(Keywords),
    ) {
        visit(self.state[object].keywords);
        if let Some(spell) = self.spell_on_stack(object) {
            visit(spell.spent.keywords_gained());
        }
        for record in self.state.effects.on(object) {
            if let Modification::AddKeywords(gained) = record.modification {
                visit(gained);
            }
        }
        if !self.may_have_board_feature(BoardFeature::SpellKeywordGrant) {
            return;
        }
        self.for_each_functioning_static(Some(controller), |source, ability| {
            let StaticAbility::KeywordGrant(grant) = ability else {
                return;
            };
            let StaticScope::SpellsYouControl(predicate) = &grant.scope else {
                return;
            };
            if self.object_matches_predicate(object, predicate, Asker::Source(source.object))
                && grant
                    .condition
                    .as_ref()
                    .is_none_or(|c| self.check_static_condition(c, controller))
            {
                visit(grant.keywords);
            }
        });
    }

    pub(super) fn matches_static_scope(
        &self,
        scope: &StaticScope,
        source: Option<PermanentId>,
        source_controller: PlayerId,
        target: PermanentId,
        target_controller: PlayerId,
        matches: impl FnOnce(&CardPredicate) -> bool,
    ) -> bool {
        let predicate = match scope {
            StaticScope::This => return source == Some(target),
            StaticScope::Attached => {
                return source.and_then(|id| self.attached_permanent(id)) == Some(target);
            }
            StaticScope::AttachedToThis(predicate)
                if source.is_some() && self.attached_permanent(target) == source =>
            {
                predicate.as_ref()
            }
            StaticScope::AttackingEnchantedPlayer => {
                return source
                    .and_then(|id| self.state.permanents[id].as_ref()?.attached_player())
                    .is_some_and(|player| self.attacking_player(target, player));
            }
            StaticScope::SpellsYouControl(_) => return false,
            StaticScope::Matching {
                whose,
                predicate,
                another,
            } if (!another || source != Some(target))
                && whose.matches(source_controller, target_controller, || {
                    Some(self.state[self.live_permanent(target).object].owner)
                }) =>
            {
                predicate.as_ref()
            }
            StaticScope::AttackingYou(p)
                if self
                    .state
                    .combat
                    .as_ref()
                    .and_then(|combat| combat.defender(target))
                    == Some(AttackTarget::Player(source_controller)) =>
            {
                p
            }
            StaticScope::AttackingOpponent(p)
                if matches!(
                    self.state.combat.as_ref().and_then(|combat| combat.defender(target)),
                    Some(AttackTarget::Player(player)) if player != source_controller
                ) =>
            {
                p
            }
            _ => return false,
        };
        matches(predicate)
    }

    pub(crate) fn static_scope_applies(
        &self,
        scope: &StaticScope,
        source: PermanentId,
        controller: PlayerId,
        target: PermanentId,
    ) -> bool {
        let Some(permanent) = self.state.permanents[target].as_ref() else {
            return false;
        };
        self.matches_static_scope(
            scope,
            Some(source),
            controller,
            target,
            permanent.controller,
            |predicate| {
                self.permanent_matches_predicate(
                    target,
                    predicate,
                    Asker::Source(self.live_permanent(source).object),
                )
            },
        )
    }

    /// Read a permanent while it remains on the battlefield, or from its last
    /// known information after departure (CR 608.2h).
    pub(crate) fn with_permanent_or_lki<T>(
        &self,
        id: PermanentId,
        live: impl FnOnce(&crate::state::permanent::Permanent) -> T,
        departed: impl FnOnce(&crate::state::game_object::PermanentLki) -> T,
    ) -> Option<T> {
        match self.state.permanents[id].as_ref() {
            Some(permanent) => Some(live(permanent)),
            None => self.departed_permanent_lki(id).map(departed),
        }
    }

    /// The permanent's current controller, or its last known controller after departure.
    pub(crate) fn last_known_controller(&self, id: PermanentId) -> Option<PlayerId> {
        self.with_permanent_or_lki(id, |p| p.controller, |lki| lki.controller)
    }

    /// Whether the permanent is the only creature still attacking (CR 506.5).
    /// A departed attacker's row stays in `attack_targets`; only creatures
    /// still in combat count (CR 506.4).
    pub(crate) fn is_attacking_alone(&self, id: PermanentId) -> bool {
        self.state.combat.as_deref().is_some_and(|combat| {
            let mut attacking = combat
                .attackers()
                .filter(|&attacker| self.still_in_combat(attacker));
            attacking.next() == Some(id) && attacking.next().is_none()
        })
    }

    /// Whether the permanent is recorded as a blocking creature (CR 509.1g).
    pub(crate) fn is_blocking_creature(&self, id: PermanentId) -> bool {
        self.state
            .combat
            .as_deref()
            .is_some_and(|combat| combat.is_blocking(id))
    }

    /// Whether the permanent is an attacking creature that has been blocked
    /// (CR 509.1h), whether or not any blocker remains.
    pub(crate) fn is_blocked_attacker(&self, id: PermanentId) -> bool {
        self.state.permanents[id]
            .as_ref()
            .is_some_and(|permanent| permanent.attacking)
            && self
                .state
                .combat
                .as_deref()
                .is_some_and(|combat| combat.is_blocked(id))
    }

    /// Whether the permanent is attacking or blocking (CR 506.4).
    pub(crate) fn permanent_in_combat(&self, permanent_id: PermanentId) -> bool {
        self.state.permanents[permanent_id]
            .as_ref()
            .is_some_and(|permanent| permanent.attacking)
            || self
                .state
                .combat
                .as_ref()
                .is_some_and(|combat| combat.is_blocking(permanent_id))
    }

    /// The permanent an Aura or Equipment is attached to, if that exact
    /// object is still on the battlefield.
    pub(crate) fn attached_permanent(&self, source: PermanentId) -> Option<PermanentId> {
        let attached = self.state.permanents[source].as_ref()?.attached_object()?;
        self.lookup_current_permanent(attached).ok()
    }

    /// The phased-in permanents attached to `host` (CR 301.5, 303.4).
    pub(crate) fn attachments(&self, host: PermanentId) -> impl Iterator<Item = PermanentId> + '_ {
        let host = self.permanent_object(host);
        self.state
            .permanents
            .iter()
            .enumerate()
            .filter(move |(_, permanent)| {
                host.is_some()
                    && permanent
                        .as_ref()
                        .is_some_and(|permanent| permanent.attached_object() == host)
            })
            .map(|(slot, _)| PermanentId(slot))
            .filter(|&id| !self.is_phased_out(id))
    }

    /// "Equipped" (CR 301.5c): an Equipment is attached to the permanent.
    pub(crate) fn permanent_equipped(&self, host: PermanentId) -> bool {
        self.attachments(host)
            .any(|id| self.with_layer_view(id, |view| view.has_subtype("Equipment")))
    }

    /// "Enchanted" (CR 303.4): an Aura, whoever controls it, is attached.
    pub(crate) fn permanent_enchanted(&self, host: PermanentId) -> bool {
        self.attachments(host)
            .any(|id| self.with_layer_view(id, |view| view.has_subtype("Aura")))
    }

    /// "Enchanted by an Aura you control" (CR 303.4, 109.5).
    pub(crate) fn permanent_enchanted_by(&self, host: PermanentId, you: PlayerId) -> bool {
        self.attachments(host).any(|id| {
            self.with_layer_view(id, |view| view.has_subtype("Aura"))
                && self.state.permanents[id]
                    .as_ref()
                    .is_some_and(|aura| aura.controller == you)
        })
    }

    /// "Modified" (CR 700.9): a counter, an Equipment, or an Aura controlled
    /// by the host's controller. Phased-out attachments do not count.
    pub(crate) fn permanent_modified(&self, host: PermanentId) -> bool {
        let Some(permanent) = self.state.permanents[host].as_ref() else {
            return false;
        };
        !permanent.counters.is_empty()
            || self
                .attachments(host)
                .any(|id| self.attachment_modifies(id, permanent.controller))
    }

    pub(super) fn attachment_modifies(&self, id: PermanentId, host_controller: PlayerId) -> bool {
        self.with_layer_view(id, |view| {
            view.has_subtype("Equipment")
                || (view.has_subtype("Aura")
                    && self.state.permanents[id]
                        .as_ref()
                        .is_some_and(|aura| aura.controller == host_controller))
        })
    }

    /// The attached permanent, if it is still a creature.
    pub(crate) fn attached_creature(&self, source: PermanentId) -> Option<PermanentId> {
        self.attached_permanent(source)
            .filter(|&creature| self.with_layer_view(creature, Characteristics::is_creature))
    }

    pub(super) fn blocker_requirements(&self, board: &LayerBoard, target: PermanentId) -> usize {
        self.restriction_count_on(board, target, Restriction::BlocksEachCombat)
    }

    pub(super) fn has_blocking_requirements(&self, board: &LayerBoard) -> bool {
        let kind = Restriction::BlocksEachCombat;
        self.state.effects.has_restriction(kind) || board.has_restriction(kind)
    }

    pub(super) fn may_have_restriction(&self, kind: Restriction) -> bool {
        self.state.effects.has_restriction(kind)
            || (self.may_have_board_feature(BoardFeature::Restriction)
                && self.with_layer_board(|board| board.has_restriction(kind)))
    }

    pub(crate) fn has_restriction(&self, target: PermanentId, kind: Restriction) -> bool {
        self.may_have_restriction(kind)
            && self.has_restriction_on(&self.layer_board(), target, kind)
    }

    pub(super) fn has_restriction_on(
        &self,
        board: &LayerBoard,
        target: PermanentId,
        kind: Restriction,
    ) -> bool {
        self.restriction_sources(board, target, kind)
            .next()
            .is_some()
    }

    pub(super) fn restriction_count_on(
        &self,
        board: &LayerBoard,
        target: PermanentId,
        kind: Restriction,
    ) -> usize {
        self.restriction_sources(board, target, kind).count()
    }

    pub(super) fn min_blockers_on(&self, board: &LayerBoard, target: PermanentId) -> usize {
        self.min_blocker_sources_on(board, target)
            .map(|(_, count)| usize::from(count))
            .max()
            .unwrap_or(0)
    }

    pub(crate) fn min_blocker_sources(&self, target: PermanentId) -> Vec<(PermanentId, u8)> {
        let kind = Restriction::MinBlockers(0);
        if !self.may_have_restriction(kind) {
            return Vec::new();
        }
        self.min_blocker_sources_on(&self.layer_board(), target)
            .collect()
    }

    fn min_blocker_sources_on<'a>(
        &'a self,
        board: &'a LayerBoard,
        target: PermanentId,
    ) -> impl Iterator<Item = (PermanentId, u8)> + 'a {
        let kind = Restriction::MinBlockers(0);
        self.restriction_sources_where(board, target, kind, |rule| {
            matches!(rule, Restriction::MinBlockers(_))
        })
        .filter_map(|(source, rule)| match rule {
            Restriction::MinBlockers(count) => Some((source, count)),
            _ => None,
        })
    }

    /// CantBlock lists every distinct source. Other badges show the holder's
    /// own restriction only when there is no external source to name.
    pub(crate) fn displayed_restriction_sources(
        &self,
        target: PermanentId,
        kind: Restriction,
    ) -> Vec<PermanentId> {
        let board = self.layer_board();
        let mut sources = Vec::new();
        let mut own = false;
        for source in self.restriction_sources(&board, target, kind) {
            if kind == Restriction::CantBlock {
                if !sources.contains(&source) {
                    sources.push(source);
                }
            } else if source == target {
                own = true;
            } else {
                sources.push(source);
            }
        }
        if own && sources.is_empty() {
            sources.push(target);
        }
        sources
    }

    pub(super) fn restriction_sources<'a>(
        &'a self,
        board: &'a LayerBoard,
        target: PermanentId,
        kind: Restriction,
    ) -> impl Iterator<Item = PermanentId> + 'a {
        self.restriction_sources_where(board, target, kind, move |rule| rule == kind)
            .map(|(source, _)| source)
    }

    /// Sources of restrictions on `target` whose kind satisfies `matches`
    /// (parameterized kinds such as `MinBlockers(n)`).
    /// Continuous effects use `target` here and carry their provenance on the effect record.
    fn restriction_sources_where<'a>(
        &'a self,
        board: &'a LayerBoard,
        target: PermanentId,
        kind: Restriction,
        matches: impl Fn(Restriction) -> bool + Copy + 'a,
    ) -> impl Iterator<Item = (PermanentId, Restriction)> + 'a {
        let records = self
            .state
            .effects
            .has_restriction(kind)
            .then(|| self.effects_on(target))
            .into_iter()
            .flatten()
            .filter_map(move |record| match record.modification {
                Modification::Restriction(rule)
                    if matches(rule)
                        && (record.duration
                            != crate::state::effect::EffectDuration::YourNextUntapStep
                            || record.controller == self.active_player()) =>
                {
                    Some((target, rule))
                }
                _ => None,
            });
        let printed = if board.has_restriction(kind) {
            board.restrictions.as_slice()
        } else {
            &[]
        };
        records.chain(
            printed
                .iter()
                .filter_map(move |(source, controller, rule)| {
                    (matches(rule.kind)
                        && self.static_scope_applies(&rule.scope, *source, *controller, target)
                        && !self.restriction_excepted(rule, *source, *controller))
                    .then_some((*source, rule.kind))
                }),
        )
    }

    /// Whether a restriction's "unless" holds for its source ("unless you
    /// control two or more other Wolves"), lifting it.
    fn restriction_excepted(
        &self,
        rule: &StaticRestriction,
        source: PermanentId,
        controller: PlayerId,
    ) -> bool {
        rule.unless.as_ref().is_some_and(|condition| {
            self.check_source_condition(condition, controller, self.live_permanent(source).object)
        })
    }

    /// Static prohibitions follow the source's current name in its zone.
    pub(super) fn source_activation_lock_on(
        &self,
        board: &LayerBoard,
        object: ObjectId,
    ) -> ActivationLock {
        use Restriction::{CantActivateAbilities, CantActivateNonmanaAbilities};
        if !board.has_restriction(CantActivateAbilities)
            && !board.has_restriction(CantActivateNonmanaAbilities)
            && !self.state.effects.has_restriction(CantActivateAbilities)
            && !self
                .state
                .effects
                .has_restriction(CantActivateNonmanaAbilities)
        {
            return ActivationLock::None;
        }
        if let Some(id) = self.state.permanent_of(object) {
            return if self.has_restriction_on(board, id, CantActivateAbilities) {
                ActivationLock::All
            } else if self.has_restriction_on(board, id, CantActivateNonmanaAbilities) {
                ActivationLock::Nonmana
            } else {
                ActivationLock::None
            };
        }
        let mut lock = ActivationLock::None;
        for (source, controller, rule) in &board.restrictions {
            if !rule.any_zone || self.restriction_excepted(rule, *source, *controller) {
                continue;
            }
            let Some(predicate) = rule.scope.inclusive_predicate(Whose::ANY) else {
                continue;
            };
            if self.object_matches_predicate(
                object,
                predicate,
                Asker::Source(self.live_permanent(*source).object),
            ) {
                match rule.kind {
                    CantActivateAbilities => return ActivationLock::All,
                    CantActivateNonmanaAbilities => lock = ActivationLock::Nonmana,
                    _ => {}
                }
            }
        }
        lock
    }

    pub(crate) fn required_defender(&self, attacker: PermanentId) -> Option<AttackTarget> {
        if !self.state.effects.has_attack_requirement() {
            return None;
        }
        self.effects_on(attacker)
            .find_map(|effect| effect.modification.required_defender())
    }

    /// Conservative hint for declaration search, before checking defenders.
    pub(crate) fn must_attack(&self, attacker: PermanentId) -> bool {
        self.has_restriction(attacker, Restriction::AttacksEachCombat)
            || self.required_defender(attacker).is_some()
            || self.attack_requirement_sources(attacker).next().is_some()
            || self.creatures_attack_each_combat(attacker)
    }

    /// CR 508.1d, 611.2c: a resolved effect makes the controller's creatures
    /// attack each combat if able, including ones that enter later.
    fn creatures_attack_each_combat(&self, attacker: PermanentId) -> bool {
        self.state.effects.has_attack_requirement()
            && self
                .player_effects(self.live_permanent(attacker).controller)
                .any(|effect| effect.modification == Modification::CreaturesAttackEachCombat)
    }

    /// CR 508.1d: satisfy as many requirements as possible without forcing
    /// payment. A required player also satisfies "attacks each combat".
    pub(super) fn attack_requirement(&self, attacker: PermanentId) -> AttackObligation {
        let mut any = self.has_restriction(attacker, Restriction::AttacksEachCombat)
            || self.creatures_attack_each_combat(attacker);
        let free =
            |target| self.attack_permitted(attacker, target) && self.attack_tax(target).is_none();
        if let Some(target) = self.required_defender(attacker) {
            if self
                .declaration_targets(self.active_player())
                .any(|legal| legal == target)
                && free(target)
            {
                return AttackObligation::MustAttackTarget(target);
            }
        }
        for source in self.attack_requirement_sources(attacker) {
            any = true;
            // In a duel only the source controller's creatures can attack
            // a player other than that controller.
            if source == self.live_permanent(attacker).controller {
                let opponent = AttackTarget::Player(self.next_player(source));
                if free(opponent) {
                    return AttackObligation::MustAttackTarget(opponent);
                }
            }
        }
        if any && self.declaration_targets(self.active_player()).any(free) {
            AttackObligation::MustAttack
        } else {
            AttackObligation::Free
        }
    }

    /// The controllers whose "each creature attacks each combat if able and
    /// attacks a player other than you if able" effect binds `attacker`
    /// (CR 508.1d). The effect is on the game, so later arrivals are bound.
    fn attack_requirement_sources(
        &self,
        attacker: PermanentId,
    ) -> impl Iterator<Item = PlayerId> + '_ {
        let owner = self.live_permanent(attacker).controller;
        self.player_effects(owner)
            .filter(|effect| {
                effect.modification == Modification::EachCreatureAttacksAndAvoidsController
            })
            .map(|effect| effect.controller)
    }

    /// Instant timing for `player` playing `object`: printed instant or flash,
    /// or a conditional "as though it had flash" that currently holds.
    pub(crate) fn has_instant_timing(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &crate::flow::game::CastChoices,
    ) -> bool {
        let granted_flash = self.granted_flash(
            object,
            cast,
            self.cast_play_permission(object, cast).as_ref(),
        );
        self.has_instant_timing_with_flash(player, object, cast, granted_flash, None)
    }

    pub(super) fn has_instant_timing_with_flash(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &crate::flow::game::CastChoices,
        granted_flash: bool,
        rules: Option<&PlayerPlayRules>,
    ) -> bool {
        if cast.flash_cleanup_sacrifice {
            return true;
        }
        let spell = cast.spell(&self.state[object]);
        let grants_flash = |rules: &PlayerPlayRules| {
            rules.flash_spells.iter().any(|flash| {
                (!flash.owned || self.state[object].owner == player)
                    && cast.matches_spell(
                        self,
                        object,
                        &flash.predicate,
                        Asker::Source(flash.source),
                    )
                    && flash.condition.as_ref().is_none_or(|condition| {
                        self.check_source_condition(condition, player, flash.source)
                    })
            })
        };
        let instant = cast.announced_costs.has_flash_surcharge()
            || granted_flash
            || spell.is_instant_speed()
            || (!spell.types.is_land()
                && rules.map_or_else(
                    || grants_flash(&self.layer_board().play_rules[player.0]),
                    grants_flash,
                ))
            || (spell.types.is_creature()
                && !self.state.effects.is_empty()
                && self.has_next_creature_cast_flash(player, spell.types.is_land()))
            || (!spell.statics.is_empty()
                && spell.flash_if().is_some_and(|condition| {
                    self.object_ability_functions(
                        object,
                        crate::flow::functioning_abilities::FunctionZones::Casting,
                    ) && self.check_static_condition(condition, player)
                }));
        // "Can't" beats "can" (CR 101.2): sorcery-only casters get no flash.
        instant && (spell.types.is_land() || !self.casts_only_as_sorcery(player))
    }

    /// Answer a game-state condition for `controller` ("you") alone.
    pub(crate) fn check_static_condition(
        &self,
        condition: &Condition,
        controller: PlayerId,
    ) -> bool {
        debug_assert!(
            condition.needs().fits(ValueNeeds::default()),
            "condition needs a binding outside a controller-only check: {condition:?}"
        );
        self.condition_holds(condition, controller, None, None, None)
    }

    /// Answer a condition asked by the exact source, such as a spell discount
    /// or a trigger gated by the source's current state.
    pub(crate) fn check_source_condition_announced(
        &self,
        condition: &Condition,
        controller: PlayerId,
        source: ObjectId,
        announced: Option<&crate::state::stack_object::AnnouncedCosts>,
    ) -> bool {
        debug_assert!(
            condition.needs().fits(ValueNeeds::SOURCE),
            "condition needs more than its source: {condition:?}"
        );
        self.condition_holds_announced(condition, controller, None, Some(source), None, announced)
    }

    pub(crate) fn check_source_condition(
        &self,
        condition: &Condition,
        controller: PlayerId,
        source: ObjectId,
    ) -> bool {
        self.check_source_condition_announced(condition, controller, source, None)
    }

    /// Answer an intervening "if" (CR 603.4) of the ability of the exact
    /// battlefield object `source`, as its event occurs and as it resolves.
    /// `triggering` is the permanent whose event fired it.
    pub(crate) fn check_intervening_if(
        &self,
        condition: &Condition,
        controller: PlayerId,
        source: ObjectId,
        triggering: Option<Target>,
        announced_x: Option<i32>,
        remembered: &[crate::state::binding::ObjectBinding],
    ) -> bool {
        let has_frame = !remembered.is_empty() || matches!(triggering, Some(Target::StackSpell(_)));
        debug_assert!(
            condition.needs().fits(
                ValueNeeds::SOURCE
                    .union(ValueNeeds::TRIGGERING)
                    .union(ValueNeeds::FRAME.when(has_frame))
                    .union(ValueNeeds::ANNOUNCED_X.when(announced_x.is_some()))
                    .union(ValueNeeds::REMEMBERED.when(!remembered.is_empty()))
            ),
            "intervening-if condition needs more than its source and event: {condition:?}"
        );
        // CR 603.4: the batch members are "those creatures" the condition reads,
        // and the triggering spell is the object a cast-history count is
        // measured against (CR 601.2i).
        let frame = has_frame.then(|| {
            Frame::for_remembered(
                super::decision::FrameEnv {
                    context: triggering,
                    source_identity: Some(crate::state::game_object::AbilitySource::exact(source)),
                    ..super::decision::FrameEnv::new(controller)
                },
                remembered,
            )
        });
        self.condition_holds(
            condition,
            controller,
            frame.as_ref(),
            Some(source),
            Some(super::value::TriggeringContext {
                target: triggering,
                announced_x,
            }),
        )
    }

    /// Answer `condition` for `controller`, reading `frame` for the
    /// resolution-only questions (CR 608.2c).
    pub(crate) fn check_condition(
        &self,
        condition: &Condition,
        controller: PlayerId,
        frame: Option<&Frame>,
    ) -> bool {
        self.condition_holds(
            condition,
            controller,
            frame,
            frame.and_then(|frame| frame.source_ref()),
            frame.map(|frame| super::value::TriggeringContext {
                target: frame.env.context,
                announced_x: Some(frame.env.x),
            }),
        )
    }

    /// The source questions read `source`, the ability's exact object, which
    /// answers nothing once it has left the battlefield; the triggering
    /// questions read `triggering`, as it is or last existed.
    pub(crate) fn condition_holds(
        &self,
        condition: &Condition,
        controller: PlayerId,
        frame: Option<&Frame>,
        source: Option<ObjectId>,
        triggering: Option<super::value::TriggeringContext>,
    ) -> bool {
        self.condition_holds_announced(condition, controller, frame, source, triggering, None)
    }

    /// As `condition_holds`, reading `announced` as the costs chosen so far
    /// while a spell is still being priced (CR 601.2b, 601.2f).
    fn condition_holds_announced(
        &self,
        condition: &Condition,
        controller: PlayerId,
        frame: Option<&Frame>,
        source: Option<ObjectId>,
        triggering: Option<super::value::TriggeringContext>,
        announced: Option<&crate::state::stack_object::AnnouncedCosts>,
    ) -> bool {
        let triggering_target = triggering.and_then(|context| context.target);
        let source_id = || source.and_then(|source| self.lookup_current_permanent(source).ok());
        let source_permanent = || source_id().and_then(|id| self.state.permanents[id].as_ref());
        let announced_costs = || match frame {
            _ if announced.is_some() => announced,
            Some(frame) => Some(&frame.env.announced_costs),
            None => source.and_then(|object| {
                self.spell_on_stack(object)
                    .map(|spell| &spell.announced_costs)
                    .or_else(|| {
                        self.state
                            .spell_entry(object)
                            .map(|entry| &entry.announced_costs)
                    })
            }),
        };
        let asker = frame
            .filter(|frame| frame.source().is_some())
            .map_or_else(|| Asker::if_present(source), Asker::Frame);
        let holds = |inner: &Condition| {
            self.condition_holds_announced(inner, controller, frame, source, triggering, announced)
        };
        match condition {
            Condition::OwnsMeldPair { partner } => source.is_some_and(|object| {
                self.meld_partners(controller, object, partner)
                    .next()
                    .is_some()
            }),
            Condition::IsPrime(value) => {
                let read = match frame {
                    Some(frame) => self.effect_value(value, frame),
                    None => self.bound_value(value, controller, source, triggering),
                };
                is_prime(read)
            }
            Condition::Compare { left, op, right } => {
                if condition.is_default_attacked_this_turn() {
                    return self.state.turn.history[controller.0].attacked;
                }
                if condition.is_land_entered_this_turn() {
                    return self.state.turn.history[controller.0].land_entered;
                }
                let read = |value| match frame {
                    Some(frame) => self.effect_value(value, frame),
                    None => self.bound_value(value, controller, source, triggering),
                };
                op.test(read(left), read(right))
            }
            Condition::Always => true,
            Condition::DuringCombat => {
                self.state.turn.current_phase_kind() == crate::flow::turn::PhaseKind::Combat
            }
            Condition::BeforeCombatDamage => self.state.turn.before_combat_damage_step(),
            Condition::DuringUntapStep => {
                self.state.turn.current_step_kind() == crate::flow::turn::StepKind::Untap
            }
            Condition::DuringEndStep => {
                self.state.turn.current_step_kind() == crate::flow::turn::StepKind::End
            }
            Condition::DuringMainPhase => matches!(
                self.state.turn.current_phase_kind(),
                crate::flow::turn::PhaseKind::PrecombatMain
                    | crate::flow::turn::PhaseKind::PostcombatMain
            ),
            Condition::FirstOfTurn(occurrence) => self.state.turn.first_of_turn(*occurrence),
            Condition::YourTurn => self.active_player() == controller,
            Condition::PutCounterOnSourceThisTurn { kind } => source
                .is_some_and(|object| self.state.turn.put_counter_on(controller, object, *kind)),
            Condition::CompletedDungeon => self.state.players[controller.0].dungeon.has_completed_any(),
            Condition::HasEnduringStory => self.state.players[controller.0].enduring_story,
            Condition::HasCitysBlessing => self.state.players[controller.0].citys_blessing,
            Condition::Monarch { who } => self.state.monarch.is_some_and(|monarch| match who {
                crate::state::ability::PlayerSelector::You => monarch == controller,
                crate::state::ability::PlayerSelector::EachOpponent => monarch != controller,
                crate::state::ability::PlayerSelector::EachPlayer => true,
                crate::state::ability::PlayerSelector::AttachedController => source_permanent()
                    .and_then(|source| source.attached_to)
                    .and_then(|host| match host {
                        crate::state::game_object::AttachmentTarget::Permanent(object) => {
                            self.lookup_current_permanent(object).ok()
                        }
                        _ => None,
                    })
                    .is_some_and(|host| self.live_permanent(host).controller == monarch),
                other => unreachable!("monarch condition read without a frame: {other:?}"),
            }),
            Condition::HasMaxSpeed => {
                self.state.players[controller.0].speed >= crate::state::player::MAX_SPEED
            }
            Condition::DayNight(when) => self.state.turn.day_night == Some(*when),
            Condition::AnyGraveyardAtLeast { count } => [PlayerId(0), PlayerId(1)]
                .into_iter()
                .any(|player| self.state.zones.size(ZoneType::Graveyard, player) >= *count),
            Condition::ControlsDistinctNamesAtLeast {
                count,
                predicate,
                split_names,
            } => {
                if *count == 1 && predicate.fast().named.is_some_and(|name| !name.is_empty())
                    && predicate.fast().card_type == Some(crate::state::card::CardType::Artifact)
                {
                    return self.controls_named_artifact(controller, predicate, asker);
                }
                self.with_layer_board(|board| {
                    board.distinct_object_names(
                        self,
                        controller,
                        predicate,
                        asker,
                        *count,
                        *split_names,
                    ) == *count
                })
            }
            Condition::UnspentManaAtLeast { count } => {
                u32::from(self.pooled_mana(controller).total()) >= *count
            }
            Condition::CastThisTurn {
                who,
                spell,
                from_hand,
            } => [PlayerId(0), PlayerId(1)]
                .into_iter()
                .filter(|&player| who.includes(controller, player))
                .flat_map(|player| &self.state.turn.casts.this_turn[player.0])
                .any(|&cast| {
                    (!from_hand || !cast.outside_hand)
                        && self.recorded_cast_matches_predicate(cast, spell, asker)
                }),
            Condition::FirstSpellOfGame => {
                let casts = &self.state.turn.casts;
                !casts.cast_in_earlier_turn[controller.0]
                    && casts.unidentified[controller.0] == 0
                    && casts.this_turn[controller.0]
                        .first()
                        .map_or(true, |cast| Some(cast.object) == source)
            }
            Condition::CastAnotherNamedThisGame { named: name } => {
                let casts = &self.state.turn.casts;
                let own = source.is_some_and(|source| {
                    casts.this_turn[controller.0].iter().any(|cast| {
                        cast.object == source
                            && cast.profile != SpellProfile::FaceDown
                            && self.state.recorded_spell_printing(cast.object, cast.profile).name
                                == **name
                    })
                });
                casts.times_cast_named(controller, name) > u8::from(own)
            }
            Condition::CastAnotherThisTurn(predicate) => {
                let (unidentified, mut recorded) =
                    self.matching_casts_this_turn(controller, predicate, source, asker);
                unidentified > 0 || recorded.next().is_some()
            }
            Condition::AttackedThisCombat { count, predicate } => {
                self.state.turn.active_player == controller
                    && self.state.combat.as_ref().is_some_and(|combat| {
                        combat
                            .attacked
                            .iter()
                            .filter(|&&object| {
                                self.recorded_object_matches_predicate(object, predicate, asker)
                            })
                            .count()
                            >= *count
                    })
            }
            Condition::AttackingYou(predicate) => {
                self.state.combat.as_ref().is_some_and(|combat| {
                    combat.attack_targets.iter().any(|&(id, defender)| {
                        defender == Some(AttackTarget::Player(controller))
                            && self.still_in_combat(id)
                            && self.permanent_matches_predicate(id, predicate, asker)
                    })
                })
            }
            Condition::RememberedAttackersAtYou(at_least) => frame.is_none_or(|frame| {
                let at_you = |target| self.attack_target_is_player_or_planeswalker(target, controller);
                let count = frame
                    .scope().remembered
                    .iter()
                    .map(|binding| binding.object)
                    .filter(|&object| match self.state.permanent_of(object) {
                        // Departed: its last known combat was the declared one.
                        None => true,
                        Some(id) => self.state.combat.as_ref().is_some_and(|combat| {
                            combat
                                .attack_targets
                                .iter()
                                .any(|&(row, target)| row == id && target.is_some_and(at_you))
                        }),
                    })
                    .take(usize::from(*at_least))
                    .count();
                count >= usize::from(*at_least)
            }),
            Condition::PermanentLeftThisTurn { who, nonland } => {
                self.state
                    .turn
                    .any_history(*who, controller, HistoryTurn::ThisTurn, |history| {
                        if *nonland {
                            history.nonland_permanents_left > 0
                        } else {
                            history.permanents_left > 0
                        }
                    })
            }
            Condition::WarpedThisTurn { who } => {
                self.state
                    .turn
                    .any_history(*who, controller, HistoryTurn::ThisTurn, |history| {
                        history.warped_this_turn
                    })
            }
            Condition::BentAllFourThisTurn => self.state.turn.history[controller.0].bent == 0b1111,
            Condition::PerformedThisTurn { who, any_of } => {
                self.state
                    .turn
                    .any_history(*who, controller, HistoryTurn::ThisTurn, |history| {
                        any_of.iter().any(|action| history.performed(*action))
                    })
            }
            Condition::DealtCombatDamageBy {
                who,
                source: predicate,
            } => self.state.turn.combat_hit_sources.iter().any(|hit| {
                who.includes(controller, hit.player)
                    && self.lki_matches_predicate(&hit.source, predicate, asker)
            }),
            Condition::SourceDealtCombatDamage => {
                source_permanent().is_some_and(|permanent| permanent.history.dealt_combat())
            }
            Condition::SourceDamagedCreatureThisTurn => source.is_some_and(|source| {
                self.state.turn.damage_pairs.recipients(source).any(|object| {
                    object != source
                        && (self
                            .lookup_current_permanent(object)
                            .is_ok_and(|id| self.characteristics(id).is_creature())
                            || self
                                .object_lki(object)
                                .is_some_and(|lki| lki.was_creature()))
                })
            }),
            Condition::SourceDealtDamage => {
                source_permanent().is_some_and(|permanent| permanent.history.dealt_damage())
            }
            Condition::AllOf(conditions) => conditions.iter().all(holds),
            Condition::AnyOf(conditions) => conditions.iter().any(holds),
            Condition::Not(condition) => !holds(condition),
            Condition::CastFrom { zone, owner } => {
                source.is_some_and(|object| match self.spell_on_stack(object) {
                    Some(spell) => {
                        self.spell_was_cast(spell)
                            && spell.controller == controller
                            && self.cast_from_matches(
                                spell.object,
                                controller,
                                spell.cast_from,
                                *zone,
                                *owner,
                            )
                    }
                    None => frame
                        .and_then(|frame| frame.env.spent.cast_origin())
                        .or_else(|| self.state.spell_entry(object).and_then(|entry| entry.cast_origin()))
                        .is_some_and(|from| {
                            self.cast_from_matches(object, controller, from, *zone, *owner)
                        }),
                })
            }
            Condition::AsCast(_) => frame.is_some_and(|frame| frame.env.cast_conditions.met()),
            Condition::Kicked => announced_costs().is_some_and(|costs| costs.has_optional_additional_cost()),
            Condition::GiftPromised | Condition::OffspringPaid | Condition::AdditionalCostPaid(_) => {
                condition.additional_cost_paid().is_some_and(|kind| {
                    announced_costs().is_some_and(|costs| costs.paid_count(kind) > 0)
                })
            }
            Condition::PaidToward(toward) => frame.map_or_else(
                || {
                    source.is_some_and(|object| match self.spell_on_stack(object) {
                        Some(spell) => spell.spent.paid_toward(*toward),
                        None => self
                            .state
                            .spell_entry(object)
                            .and_then(|entry| entry.payment.as_ref())
                            .is_some_and(|paid| paid.paid_toward(*toward)),
                    })
                },
                |frame| frame.env.spent.paid_toward(*toward),
            ),
            Condition::CastWithKeyword(keyword) => frame.map_or_else(
                || {
                    source.is_some_and(|object| match self.spell_on_stack(object) {
                        Some(spell) => spell.spent.was_cast_with(*keyword),
                        None => self
                            .state
                            .spell_entry(object)
                            .is_some_and(|entry| entry.was_cast_with(*keyword)),
                    })
                },
                |frame| frame.env.spent.was_cast_with(*keyword),
            ),
            Condition::AllTargetsLegal => frame.is_some_and(|frame| {
                !frame.targets.slots.is_empty() && frame.targets.slots.iter().all(|slot| slot.legal)
            }),
            Condition::TargetMatches {
                whose,
                another,
                predicate,
            } => frame
                .and_then(Frame::primary_target)
                .is_some_and(|target| match target {
                    Target::Permanent(id) => {
                        let allows = |object, target_controller, owner| {
                            (!another || source != Some(object))
                                && whose.matches(controller, target_controller, || Some(owner))
                        };
                        self.with_permanent_or_lki(
                            id,
                            |permanent| {
                                allows(
                                    permanent.object,
                                    permanent.controller,
                                    self.state[permanent.object].owner,
                                ) && (predicate.is_default()
                                    || self.permanent_matches_predicate(id, predicate, asker))
                            },
                            |lki| {
                                allows(lki.object, lki.controller, lki.owner)
                                    && (predicate.is_default()
                                        || self.lki_matches_predicate(lki, predicate, asker))
                            },
                        )
                        .unwrap_or(false)
                    }
                    // A card in a graveyard or exile has no controller; `whose`
                    // reads its owner.
                    Target::GraveyardCard(object) | Target::ExiledCard(object) => {
                        // The card may have moved since targeting; ownership
                        // survives the zone change.
                        let owner = self
                            .state
                            .objects
                            .provenance(object)
                            .map(|(_, owner, _)| owner);
                        (!another || source != Some(object))
                            && owner.is_some_and(|owner| {
                                whose.matches(controller, owner, || Some(owner))
                            })
                            && (predicate.is_default()
                                || self.recorded_object_matches_predicate(object, predicate, asker))
                    }
                    // CR 608.2b: a targeted spell's characteristics are read
                    // as the spell resolves ("counter target spell if it's blue").
                    Target::StackSpell(object) => self.spell_on_stack(object).is_some_and(|spell| {
                        (!another || source != Some(object))
                            && whose.matches(controller, spell.controller, || {
                                Some(self.state[object].owner)
                            })
                            && (predicate.is_default()
                                || self.object_matches_predicate(object, predicate, asker))
                    }),
                    _ => false,
                }),
            Condition::SourceMatches(predicate) => asker.object().is_some_and(|object| {
                self.recorded_object_matches_predicate(object, predicate, asker)
            }),
            Condition::SourceHarnessed => {
                source_permanent().is_some_and(|p| self.is_harnessed(p.object))
            }
            Condition::SourceUnprepared => {
                source_permanent().is_some_and(|p| !self.is_prepared(p.object))
            }
            // A departed attacker's row stays in `attack_targets`; only
            // creatures still in combat count (CR 506.4).
            Condition::SourceAttackingAlone => {
                source_id().is_some_and(|id| self.is_attacking_alone(id))
            }
            Condition::SourceAttacking => {
                source_permanent().is_some_and(|permanent| permanent.attacking)
            }
            Condition::SourceAttackedThisCombat => source.is_some_and(|object| {
                self.state
                    .combat
                    .as_ref()
                    .is_some_and(|combat| combat.attacked.contains(&object))
            }),
            Condition::SourceOnBattlefield => source_permanent().is_some(),
            Condition::SourceSuspended => source.is_some_and(|object| self.is_suspended(object)),
            Condition::SourceTapped => source_permanent()
                .map(|permanent| permanent.tapped)
                .or_else(|| {
                    source
                        .and_then(|object| self.object_lki(object))
                        .map(|lki| lki.battlefield.tapped)
                })
                .unwrap_or(false),
            Condition::SourceClassLevel(level) => {
                source_permanent().is_some_and(|p| self.class_level(p.object) == *level)
            }
            Condition::SourceClassLevelAtLeast(level) => {
                source_permanent().is_some_and(|p| self.class_level(p.object) >= *level)
            }
            Condition::SourceChosenAnchorWord(word) => source_permanent().is_some_and(|p| {
                matches!(p.chosen.as_deref(),
                    Some(crate::state::permanent::ValueChoice::AnchorWord(chosen)) if chosen == word)
            }),
            Condition::SourceSaddled => match source_id() {
                Some(id) => {
                    self.permanent_has_modification(id, &crate::state::effect::Modification::Saddled)
                }
                // CR 608.2h: the Mount left before the ability resolved.
                None => source
                    .and_then(|object| self.object_lki(object))
                    .is_some_and(|lki| lki.saddled),
            },
            Condition::TriggeringHadCounters => {
                matches!(triggering_target, Some(Target::Permanent(id))
                if self.with_permanent_or_lki(
                    id,
                    |permanent| permanent.has_counters(),
                    |lki| !lki.counters.is_empty(),
                ).unwrap_or(false))
            }
            Condition::TriggeringMatches(predicate) => {
                matches!(triggering_target, Some(Target::Permanent(id))
                if self.with_permanent_or_lki(
                    id,
                    |_| self.permanent_matches_predicate(id, predicate, asker),
                    |lki| self.lki_matches_predicate(lki, predicate, asker),
                ).unwrap_or(false))
            }
            Condition::Moved => frame.is_some_and(|frame| !frame.results().moved.is_empty()),
            Condition::MovedMatching {
                whose,
                another,
                predicate,
            } => frame.is_some_and(|frame| {
                frame
                    .results().moved_from
                    .iter()
                    .filter(|departure| !(*another && Some(departure.object) == source))
                    .filter_map(|departure| self.object_lki(departure.object))
                    .any(|lki| {
                        whose.matches(controller, lki.controller, || Some(lki.owner))
                            && self.lki_matches_predicate(lki, predicate, asker)
                    })
            }),
            Condition::WonFlip => frame.is_some_and(|frame| frame.results().heads > 0),
            Condition::Suspected => frame.is_some_and(|frame| frame.results().suspected),
            Condition::CountersPut => frame.is_some_and(|frame| frame.results().counters_put),
            Condition::CardsThisWayMatch(predicate) => frame.is_some_and(|frame| {
                frame
                    .results().this_way
                    .iter()
                    .any(|object| self.card_this_way_matches(frame,*object,predicate,asker))
            }),
            Condition::AttachedTo {
                attachment,
                host,
                predicate,
            } => {
                use super::resolution::GameValueEnv;
                let env = frame.map_or_else(
                    || GameValueEnv::bound(self, controller, source, triggering),
                    |frame| GameValueEnv::resolving(self, frame),
                );
                let mut attached = false;
                env.for_each_object(attachment, |object, _| {
                    attached |= !attached
                        && self
                            .lookup_current_permanent(object)
                            .ok()
                            .and_then(|id| self.attached_permanent(id))
                            .is_some_and(|id| {
                                let permanent = self.live_permanent(id);
                                host.matches(controller, permanent.controller, || {
                                    Some(self.state[permanent.object].owner)
                                }) && self.permanent_matches_predicate(id, predicate, asker)
                            });
                });
                attached
            }
            Condition::ObjectsShareColor { of } => frame.is_some_and(|frame| {
                // Multiple target clauses can name the same object.
                let mut first = [None; Color::COLORS.len()];
                self.select(of, frame).into_iter().any(|object| {
                    let colors = self.state.permanent_of(object).map_or_else(
                        || self.state[object].color_bits() | self.global_added_colors(),
                        |permanent| Color::bits(&self.layer_view(permanent).colors),
                    );
                    first.iter_mut().zip(Color::COLORS).any(|(seen, color)| {
                        colors & color.bit() != 0 && *seen.get_or_insert(object) != object
                    })
                })
            }),
            Condition::ObjectsShareName { of } => frame.is_some_and(|frame| {
                let mut owners = BTreeMap::new();
                self.select(of, frame).into_iter().any(|object| {
                    let name = self.state.permanent_of(object).map_or_else(
                        || self.state[object].name,
                        |id| self.layer_view(id).name,
                    );
                    // Multiple target clauses can select the same object (CR 201.2).
                    name.parts().any(|part| owners.insert(part, object).is_some_and(|other| other != object))
                })
            }),
            Condition::ObjectsShareCardType { of, any_pair } => frame.is_some_and(|frame| {
                let mut common = u16::MAX;
                let mut seen = 0u16;
                let mut distinct = Vec::new();
                for object in self.select(of, frame) {
                    let types = self.state.permanent_of(object).map_or_else(
                        || self.state[object].types.types.clone(),
                        |permanent| self.layer_view(permanent).types.types.clone(),
                    );
                    let mask = types
                        .iter()
                        .fold(0u16, |mask, &card_type| mask | 1u16 << (card_type as u8));
                    if *any_pair {
                        // Multiple target clauses can name the same object.
                        if distinct.contains(&object) {
                            continue;
                        }
                        distinct.push(object);
                        if seen & mask != 0 {
                            return true;
                        }
                        seen |= mask;
                    } else {
                        common &= mask;
                    }
                }
                !*any_pair && common != 0
            }),
            Condition::SpellManaFrom(predicate) => frame
                .is_some_and(|frame| self.payment_mana_from(&frame.env.spent, predicate, asker)),
            Condition::TriggeringSpellManaFrom(predicate) => {
                let Some(Target::StackSpell(spell)) = triggering_target else {
                    return false;
                };
                self.spell_info(spell).is_some_and(|spell| {
                    self.payment_mana_from(&spell.spent, predicate, asker)
                })
            }
            Condition::TriggeringSpellMatches(predicate) => matches!(
                triggering_target,
                Some(Target::StackSpell(object_id)) if self.spell_matches_predicate(object_id, predicate, asker)
            ),
            Condition::TargetCardExiled(predicate) => {
                let Some(Target::GraveyardCard(object)) =
                    frame.and_then(Frame::primary_target)
                else {
                    return false;
                };
                // CR 400.7j: the exiled object the targeted card became.
                self.state.zones.successor(object).is_some_and(|exiled| {
                    self.state.zones.zone_of(exiled) == Some(ZoneType::Exile)
                        && self.object_matches_predicate(exiled, predicate, asker)
                })
            }
        }
    }

    fn payment_mana_from(
        &self,
        receipt: &crate::state::payment::PaymentReceipt,
        predicate: &CardPredicate,
        asker: Asker<'_>,
    ) -> bool {
        receipt
            .mana()
            .iter()
            .filter_map(|unit| unit.source)
            .any(|origin| self.recorded_object_matches_predicate(origin.object, predicate, asker))
    }

    pub(crate) fn permanent_is_battlefield_creature(&self, id: PermanentId) -> bool {
        self.with_layer_view(id, Characteristics::is_creature)
    }
    pub(super) fn cast_from_matches(
        &self,
        object: ObjectId,
        controller: PlayerId,
        from: Option<ZoneType>,
        required: Option<ZoneType>,
        owner: Option<crate::state::ability::Actor>,
    ) -> bool {
        required.is_none_or(|zone| Some(zone) == from)
            && owner.is_none_or(|who| {
                who.includes(
                    controller,
                    self.object_lki(object)
                        .map_or_else(|| self.state.entry_object(object).owner, |lki| lki.owner),
                )
            })
    }

    pub(crate) fn permanent_matches_predicate(
        &self,
        id: PermanentId,
        predicate: &CardPredicate,
        asker: Asker<'_>,
    ) -> bool {
        self.with_layer_board(|board| {
            self.permanent_matches_predicate_on_board(id, predicate, asker, board)
        })
    }

    fn land_count_on(&self, board: &LayerBoard, controller: PlayerId) -> u32 {
        *board.land_counts[controller.0].get_or_init(|| {
            self.iter_battlefield_permanents(controller)
                .filter(|&id| board.view(id).is_land())
                .count() as u32
        })
    }

    /// Use the asking source's controller even after it leaves (CR 608.2b).
    /// During layer evaluation, read names from the supplied partial board.
    fn with_namesakes(
        &self,
        board: Option<&LayerBoard>,
        target_lookups: Option<&TargetLookups>,
        source: Option<PredicateSource<'_>>,
        matches: impl FnOnce(Option<PredicateSource<'_>>) -> bool,
    ) -> bool {
        let Some(controller) = source.and_then(|s| s.controller) else {
            return matches(source);
        };
        let token_name = |name: NameId| {
            let lookup = |board: &LayerBoard| {
                let mut names = self
                    .iter_battlefield_permanents(controller)
                    .filter(|&id| {
                        self.state[self.live_permanent(id).object].kind()
                            == crate::state::game_object::ObjectKind::Token
                    })
                    .map(|id| board.view(id).name)
                    .filter(|name| !name.is_empty());
                if let Some(index) = target_lookups {
                    index
                        .tokens
                        .get_or_init(|| {
                            let mut keys: Vec<_> = names.map(NameId::raw).collect();
                            keys.sort_unstable();
                            keys.dedup();
                            keys
                        })
                        .binary_search(&name.raw())
                        .is_ok()
                } else {
                    names.any(|candidate| candidate == name)
                }
            };
            board.map_or_else(|| self.with_layer_board(lookup), lookup)
        };
        let legendary_name = |name: NameId| {
            let lookup = |board: &LayerBoard| {
                self.iter_battlefield_permanents(controller).any(|id| {
                    let view = board.view(id);
                    view.is_legendary && view.name == name
                })
            };
            board.map_or_else(|| self.with_layer_board(lookup), lookup)
        };
        let lands_you_control = || {
            let count = |board: &LayerBoard| self.land_count_on(board, controller);
            board.map_or_else(|| self.with_layer_board(count), count)
        };
        let room_name = |name: NameId| {
            let lookup = |board: &LayerBoard| {
                self.iter_battlefield_permanents(controller).any(|id| {
                    let view = board.view(id);
                    view.has_subtype("Room")
                        && view.name.parts().any(|x| name.parts().any(|y| x == y))
                })
            };
            board.map_or_else(|| self.with_layer_board(lookup), lookup)
        };
        let other_named = |candidate, name: NameId| {
            let lookup = |board: &LayerBoard| {
                // Availability checks often stop after one candidate.
                if let Some(index) = target_lookups.filter(|index| index.probed.replace(true)) {
                    let owners = index.sole_owner.get_or_init(|| {
                        let mut owners = Vec::new();
                        for id in self.iter_battlefield_permanents(controller) {
                            let object = self.live_permanent(id).object;
                            for part in board.view(id).name.parts() {
                                owners.push((part.raw(), Some(object)));
                            }
                        }
                        owners.sort_unstable_by_key(|&(key, _)| key);
                        owners.dedup_by(|next, kept| {
                            if next.0 != kept.0 {
                                return false;
                            }
                            if next.1 != kept.1 {
                                kept.1 = None;
                            }
                            true
                        });
                        owners
                    });
                    return name.parts().any(|part| {
                        owners
                            .binary_search_by_key(&part.raw(), |&(key, _)| key)
                            .is_ok_and(|i| owners[i].1.is_none() || owners[i].1 != candidate)
                    });
                }
                let parts: smallvec::SmallVec<[NameId; 2]> = name.parts().collect();
                self.iter_battlefield_permanents(controller).any(|id| {
                    Some(self.live_permanent(id).object) != candidate
                        && board
                            .view(id)
                            .name
                            .parts()
                            .any(|part| parts.contains(&part))
                })
            };
            board.map_or_else(|| self.with_layer_board(lookup), lookup)
        };
        matches(source.map(|source| PredicateSource {
            other_permanent_named: Some(&other_named),
            lands_you_control: Some(&lands_you_control),
            token_name_you_control: Some(&token_name),
            legendary_name_you_control: Some(&legendary_name),
            room_name_you_control: Some(&room_name),
            combat: Some(self),
            ..source
        }))
    }

    pub(super) fn permanent_matches_predicate_on_board(
        &self,
        id: PermanentId,
        predicate: &CardPredicate,
        asker: Asker<'_>,
        board: &LayerBoard,
    ) -> bool {
        // A battlefield candidate reads the asking ability's linked exiles
        // too (a played land "shares a card type with the exiled card").
        let source = self.object_predicate_source(asker, predicate, |id| Some(board.view(id)));
        let target_lookups = match asker {
            Asker::TargetList(_, names) => Some(names),
            _ => None,
        };
        self.with_namesakes(Some(board), target_lookups, source, |source| {
            self.with_linked_predicate_source(asker, source, |source| {
                super::layers::matches_target_view(
                    self,
                    id,
                    predicate,
                    board.view(id),
                    source,
                    target_lookups.map(|index| &index.mana),
                )
            })
        })
    }

    /// Tapping a grantor ignores summoning sickness (CR 302.6). Only its
    /// controller can sacrifice it (CR 701.21a, 101.2).
    pub(crate) fn can_pay_grantor(&self, player: PlayerId, ability: &EffectiveActivation) -> bool {
        use crate::state::payment::How;
        ability.grantor_costs().all(|how| {
            let Some(id) = ability
                .acquired
                .and_then(|grant| grant.attachment)
                .and_then(|grant| self.state.permanent_of(grant.grantor))
            else {
                return false;
            };
            let grantor = self.live_permanent(id);
            match how {
                How::Tapped => !grantor.tapped,
                How::Sacrificed => grantor.controller == player && self.can_be_sacrificed(id),
                How::Exiled => true,
                _ => false,
            }
        })
    }

    /// Whether a static grants `id` payment of {T} costs as though it had
    /// haste (CR 302.6) on `board`.
    pub(super) fn grants_activation_haste(
        &self,
        board: &LayerBoard,
        id: PermanentId,
        view: &Characteristics,
    ) -> bool {
        let controller = self.live_permanent(id).controller;
        board.play_rules[controller.0]
            .activation_haste
            .iter()
            .any(|(predicate, source)| {
                let source =
                    self.object_predicate_source(Asker::Source(*source), predicate, |id| {
                        Some(board.view(id))
                    });
                matches_view(self, id, predicate, view, source)
            })
    }

    /// Whether summoning sickness bars `id` from paying a {T} cost of an
    /// activated ability (CR 302.6), read with `view` on `board`.
    pub(super) fn summoning_sick_for_activation(
        &self,
        board: &LayerBoard,
        id: PermanentId,
        view: &Characteristics,
    ) -> bool {
        view.restricted_by_summoning_sickness() && !self.grants_activation_haste(board, id, view)
    }

    /// Whether the permanent can pay the {T} cost of an activated ability:
    /// `permanent_can_tap`, except that a static may waive summoning sickness.
    pub(crate) fn permanent_can_pay_tap_cost(&self, permanent_id: PermanentId) -> bool {
        let Some(permanent) = self.state.permanents[permanent_id].as_ref() else {
            return false;
        };
        if permanent.tapped {
            return false;
        }
        !permanent.without_continuous_control
            || self.with_layer_board(|board| {
                let view = board.view(permanent_id);
                !self.summoning_sick_for_activation(board, permanent_id, view)
            })
    }

    /// Whether the permanent can pay a {T} cost or attack (CR 302.6): it is
    /// untapped, and a creature under its controller's control since the
    /// turn began or with haste, as its characteristics report it. A
    /// temporary grant must not erase the restriction that applies again when
    /// the grant expires (CR 702.10).
    pub(crate) fn permanent_can_tap(&self, permanent_id: PermanentId) -> bool {
        let Some(permanent) = self.state.permanents[permanent_id].as_ref() else {
            return false;
        };
        if permanent.tapped {
            return false;
        }
        !permanent.without_continuous_control
            || !self.with_layer_view(
                permanent_id,
                Characteristics::restricted_by_summoning_sickness,
            )
    }
}

#[cfg(test)]
mod cache_tests {
    use super::*;
    use crate::agent::action::ActionSpaceKind;
    use crate::flow::turn::StepKind;
    use crate::state::{
        ability::{Actor, Aggregate, Effect, ObjectProperty, ObjectSelector, PaymentCost},
        card::{ActivatedAbilityDefinition, StaticContinuous},
        effect::{EffectDuration, Modification},
        mana::Mana,
        payment::How,
        permanent::CounterKind,
        player::PlayerConfig,
    };

    fn grant_pt_static(
        game: &mut Game,
        on: PermanentId,
        scope: StaticScope,
        condition: Option<Condition>,
        bonus: i32,
    ) {
        let affected = game.affected_permanent(on).unwrap();
        game.apply_continuous(
            None,
            PlayerId(0),
            [affected],
            Modification::GrantStatic(Box::new(StaticAbility::Continuous(StaticContinuous {
                scope,
                condition,
                characteristic_defining: false,
                in_zone: None,
                modifications: vec![Modification::ModifyPt {
                    power: EffectValue::Fixed(bonus),
                    toughness: EffectValue::Fixed(bonus),
                }],
            }))),
            EffectDuration::Indefinite,
        );
    }

    #[test]
    fn ring_bearer_scope_tracks_designation_changes_on_a_cached_board() {
        use crate::state::permanent::Designation::RingBearer;
        let mut game = scan_fixture();
        let first = game.create_token("token.soldier", PlayerId(0)).unwrap();
        let second = game.create_token("token.soldier", PlayerId(0)).unwrap();
        grant_pt_static(
            &mut game,
            first,
            StaticScope::you_control(
                CardPredicate::default().with(|fields| fields.designation = Some(RingBearer)),
            ),
            None,
            1,
        );
        let base = game.characteristics(first).pt();
        let boosted = (base.0 + 1, base.1 + 1);
        game.state
            .edit_permanent(first, |p| p.set_designation(RingBearer, true));
        assert_eq!(game.characteristics(first).pt(), boosted);
        assert_eq!(game.characteristics(second).pt(), base);
        game.state
            .edit_permanent(first, |p| p.set_designation(RingBearer, false));
        game.state
            .edit_permanent(second, |p| p.set_designation(RingBearer, true));
        assert_eq!(game.characteristics(first).pt(), base);
        assert_eq!(game.characteristics(second).pt(), boosted);
    }

    mod speed_and_life_reads {
        use super::*;
        use crate::state::ability::{PlayerQuantity, PlayerSelector};

        /// A game with a cached board that reads only `reads`.
        fn watching(reads: StateReads) -> (Game, Arc<LayerBoard>) {
            let players =
                ["a", "b"].map(|name| PlayerConfig::new(name, [("Mountain".into(), 40)].into()));
            let mut game = Game::new(Vec::from(players), 92, true);
            game.keep_opening_hands();
            let mut board = game.compute_board(None);
            board.reads = reads;
            let board = Arc::new(board);
            game.derived.borrow_mut().at(&game.state).board = Some(board.clone());
            (game, board)
        }

        fn cached(game: &Game) -> Option<Arc<LayerBoard>> {
            game.derived.borrow_mut().at(&game.state).board.clone()
        }

        #[test]
        fn speed_and_life_revisions_are_independent() {
            let life = StateReads {
                facts: FactMask::LIFE,
                ..StateReads::default()
            };
            let speed = StateReads {
                facts: FactMask::SPEED,
                ..StateReads::default()
            };

            let (mut game, board) = watching(speed);
            *game.state.life_mut(PlayerId(0)).unwrap() -= 1;
            assert!(Arc::ptr_eq(&board, &cached(&game).unwrap()));
            *game.state.speed_mut(PlayerId(0)) = 1;
            assert!(cached(&game).is_none());

            let (mut game, board) = watching(life);
            *game.state.speed_mut(PlayerId(0)) = 1;
            assert!(Arc::ptr_eq(&board, &cached(&game).unwrap()));
            *game.state.life_mut(PlayerId(0)).unwrap() -= 1;
            assert!(cached(&game).is_none());
        }

        #[test]
        fn speed_reads_come_from_speed_conditions_and_quantities() {
            let mut reads = StateReads::default();
            reads.condition(&Condition::HasMaxSpeed);
            assert!(reads.facts.has(FactMask::SPEED) && !reads.facts.has(FactMask::LIFE));

            let mut reads = StateReads::default();
            reads.value(&EffectValue::Player {
                who: PlayerSelector::You,
                quantity: PlayerQuantity::Speed,
                aggregate: Default::default(),
            });
            assert!(reads.facts.has(FactMask::SPEED) && !reads.facts.has(FactMask::LIFE));

            let mut reads = StateReads::default();
            reads.value(&EffectValue::Player {
                who: PlayerSelector::You,
                quantity: PlayerQuantity::LifeTotal,
                aggregate: Default::default(),
            });
            assert!(reads.facts.has(FactMask::LIFE) && !reads.facts.has(FactMask::SPEED));
        }
    }

    mod history_writes {
        use super::*;
        use crate::flow::history_reads::HistoryMask;

        /// A game with a cached board that watches only `reads`.
        fn watching(reads: HistoryMask) -> (Game, Arc<LayerBoard>) {
            let players =
                ["a", "b"].map(|name| PlayerConfig::new(name, [("Mountain".into(), 40)].into()));
            let mut game = Game::new(Vec::from(players), 91, true);
            game.keep_opening_hands();
            let mut board = game.compute_board(None);
            board.reads.history = reads;
            let board = Arc::new(board);
            game.derived.borrow_mut().at(&game.state).board = Some(board.clone());
            (game, board)
        }

        fn cached(game: &Game) -> Option<Arc<LayerBoard>> {
            game.derived.borrow_mut().at(&game.state).board.clone()
        }

        fn lose_life(game: &mut Game) {
            game.state.record_life_change(PlayerId(0), 20, 19);
        }

        #[test]
        fn casting_evicts_only_a_cast_this_turn_reader() {
            use crate::state::{ability::Condition, predicate::CardPredicate};
            let condition = Condition::CastThisTurn {
                who: crate::state::ability::Actor::You,
                spell: CardPredicate::noncreature(),
                from_hand: false,
            };
            let reads = crate::compiler::history(&condition);
            assert!(!reads.is_empty());
            let cast = |game: &mut Game| {
                let object = game
                    .state
                    .zones
                    .top(ZoneType::Library, PlayerId(0))
                    .unwrap();
                game.state.record_cast(
                    PlayerId(0),
                    crate::flow::turn::RecordedCast {
                        object,
                        profile: crate::state::card::SpellProfile::Front,
                        outside_hand: false,
                        ordinal: 0,
                    },
                );
            };
            let (mut game, _) = watching(reads);
            cast(&mut game);
            assert!(cached(&game).is_none());
            let (mut game, board) = watching(HistoryMask::ENTRY);
            cast(&mut game);
            assert!(Arc::ptr_eq(&board, &cached(&game).unwrap()));
        }

        #[test]
        fn tracked_state_narrow_writes_preserve_unrelated_caches() {
            use crate::flow::sba::SbaReads;
            let players =
                ["a", "b"].map(|name| PlayerConfig::new(name, [("Mountain".into(), 40)].into()));
            let mut game = Game::new(Vec::from(players), 91, true);
            game.keep_opening_hands();
            let board = game.layer_board();
            let index = game.trigger_index();
            let player = PlayerId(0);
            let mut other = game.clone();

            game.state.record_land_play();
            game.state.cast_permissions_mut();
            game.state.shuffle_library_excluding(player, &[]);
            let top = game.state.zones.top(ZoneType::Library, player).unwrap();
            game.state.reposition_library(player, top, usize::MAX);
            game.state.swap_library(player, 0, 1);
            let hand = game
                .state
                .zones
                .zone_objects(ZoneType::Hand, player)
                .to_vec();
            let library = game
                .state
                .zones
                .zone_objects(ZoneType::Library, player)
                .to_vec();
            game.state
                .reassign_hidden(player, hand.clone(), library.clone());
            assert!(Arc::ptr_eq(&board, &game.layer_board()));
            assert!(Arc::ptr_eq(&index, &game.trigger_index()));

            // A pure reorder keeps the BoardOnly SBA verdict; a resized hand
            // and exile links drop it.
            let probe = |game: &mut Game| game.state.stable_sba = Some(SbaReads::BoardOnly);
            probe(&mut game);
            game.state
                .reassign_hidden(player, hand.clone(), library.clone());
            assert_eq!(game.state.stable_sba, Some(SbaReads::BoardOnly));
            let mut bigger = hand;
            let mut smaller = library;
            bigger.push(smaller.pop().unwrap());
            game.state.reassign_hidden(player, bigger, smaller);
            assert_eq!(game.state.stable_sba, None);
            probe(&mut game);
            game.state.exile_links_mut();
            assert_eq!(game.state.stable_sba, None);

            // Drawing from an empty library arms the SBA loss check.
            probe(&mut other);
            other.state.set_drew_when_empty(player, true);
            assert_eq!(other.state.stable_sba, None);
        }

        #[test]
        fn unwatched_write_keeps_the_board() {
            let (mut game, board) = watching(HistoryMask::ENTRY);
            lose_life(&mut game);
            game.state.record_draw(PlayerId(0));
            assert!(Arc::ptr_eq(&board, &cached(&game).unwrap()));
        }

        #[test]
        fn watched_write_evicts_the_board() {
            let (mut game, _) = watching(HistoryMask::ENTRY);
            let object = game
                .state
                .zones
                .top(ZoneType::Library, PlayerId(0))
                .unwrap();
            game.state.record_entered(object, PlayerId(0));
            assert!(cached(&game).is_none());
        }

        #[test]
        fn untyped_write_evicts_a_history_reader() {
            let (mut game, _) = watching(HistoryMask::ENTRY);
            game.state.turn.active_drew_this_step = true;
            assert!(cached(&game).is_none());
        }

        #[test]
        fn overflowing_the_log_evicts_the_board() {
            let (mut game, board) = watching(HistoryMask::ENTRY);
            for _ in 0..16 {
                lose_life(&mut game);
            }
            assert!(Arc::ptr_eq(&board, &cached(&game).unwrap()));
            let (mut game, _) = watching(HistoryMask::ENTRY);
            for _ in 0..17 {
                lose_life(&mut game);
            }
            assert!(cached(&game).is_none());
        }

        #[test]
        fn forks_carry_the_log() {
            let (mut game, board) = watching(HistoryMask::ENTRY);
            let mut fork = game.clone();
            lose_life(&mut fork);
            assert!(Arc::ptr_eq(&board, &cached(&fork).unwrap()));
            let object = fork
                .state
                .zones
                .top(ZoneType::Library, PlayerId(0))
                .unwrap();
            fork.state.record_entered(object, PlayerId(0));
            assert!(cached(&fork).is_none());
            lose_life(&mut game);
            assert!(Arc::ptr_eq(&board, &cached(&game).unwrap()));
        }
    }

    /// A game whose cached board disagrees with its state at the same
    /// revisions, as a write that advanced no revision would leave it.
    #[cfg(debug_assertions)]
    fn with_stale_board(game: &Game) {
        let mut board = game.compute_board(None);
        board.reads.facts.include(FactMask::MANA);
        game.derived.borrow_mut().at(&game.state).board = Some(Arc::new(board));
    }

    fn opening_game() -> Game {
        let players =
            ["a", "b"].map(|name| PlayerConfig::new(name, [("Mountain".into(), 40)].into()));
        Game::new(Vec::from(players), 244, true)
    }

    fn scan_fixture() -> Game {
        let mut game = opening_game();
        game.play().unwrap();
        game
    }

    #[test]
    fn unidentified_casts_count_only_for_unrestricted_spell_queries() {
        let players = ["a", "b"].map(|name| PlayerConfig::new(name, [("Shock".into(), 40)].into()));
        let mut game = Game::new(Vec::from(players), 244, true);
        let seat = PlayerId(0);
        let object = game.state.zones.top(ZoneType::Library, seat).unwrap();
        game.state.record_cast(
            seat,
            RecordedCast {
                object,
                profile: SpellProfile::Front,
                outside_hand: false,
                ordinal: 0,
            },
        );
        game.state.turn.casts_mut().unidentified = [2, 0];
        for (seat, predicate, excluded, expected) in [
            (seat, CardPredicate::default(), None, 3),
            (seat, CardPredicate::default(), Some(object), 2),
            (PlayerId(1), CardPredicate::default(), None, 0),
            (seat, CardPredicate::instant_or_sorcery(), None, 1),
            (seat, CardPredicate::instant_or_sorcery(), Some(object), 0),
        ] {
            assert_eq!(
                game.spells_cast_this_turn(seat, &predicate, excluded, Asker::Rules),
                expected
            );
            assert_eq!(
                game.condition_holds(
                    &Condition::CastAnotherThisTurn(predicate),
                    seat,
                    None,
                    excluded,
                    None,
                ),
                expected > 0
            );
        }
    }

    #[test]
    fn ordinary_entries_leave_the_layer_board_cold() {
        let mut game = scan_fixture();
        let seat = PlayerId(0);
        game.derived.borrow_mut().board = None;
        for _ in 0..4 {
            let object = game.prepare_token("token.soldier", seat, None).unwrap();
            game.state.place_object(object, seat, ZoneType::Battlefield);
            game.install_permanent(object, seat, Default::default(), 0, false, false);
            assert!(game.derived.borrow().board.is_none());
        }
    }

    #[test]
    fn priority_sources_follow_face_abilities_control_and_phasing() {
        let mut game = scan_fixture();
        let player = PlayerId(0);
        let other = PlayerId(1);
        let stolen = game.create_token("token.soldier", other).unwrap();
        let first = game.create_token("token.soldier", player).unwrap();
        let object = game.live_permanent(first).object;
        let sources = |game: &Game| game.layer_board().priority_sources.clone();
        assert_eq!(sources(&game), [vec![], vec![]]);
        game.state[object].turn_face_down(PrintedCharacteristics::face_down().clone());
        assert_eq!(sources(&game), [vec![first], vec![]]);
        assert!(game.state[object].turn_face_up());
        assert_eq!(sources(&game), [vec![], vec![]]);

        for id in [first, stolen] {
            let object = game.live_permanent(id).object;
            game.state[object]
                .activated_abilities
                .push(ActivatedAbilityDefinition::default());
        }
        assert_eq!(sources(&game), [vec![first], vec![stolen]]);
        game.apply_continuous(
            None,
            player,
            [game.affected_permanent(stolen).unwrap()],
            Modification::Control,
            EffectDuration::Indefinite,
        );
        game.refresh_control();
        assert_eq!(sources(&game), [vec![first, stolen], vec![]]);
        game.phase_out([stolen]);
        assert_eq!(sources(&game), [vec![first], vec![]]);
        game.phase_in(player);
        assert_eq!(sources(&game), [vec![first, stolen], vec![]]);
        game.state[object].activated_abilities.clear();
        assert_eq!(sources(&game), [vec![stolen], vec![]]);
    }

    #[test]
    fn inert_copy_and_phased_out_replacement_leave_the_layer_board_cold() {
        let mut game = scan_fixture();
        let seat = PlayerId(0);
        let source = game.create_token("token.soldier", seat).unwrap();
        let target = game.create_token("token.soldier", seat).unwrap();
        let object = game.live_permanent(source).object;
        let copy = game.copiable_values(object);
        game.apply_continuous(
            None,
            seat,
            [game.affected_permanent(target).unwrap()],
            Modification::Copy(copy.into()),
            EffectDuration::EndOfTurn,
        );
        game.state[object].replacement_effects = vec![ReplacementEffect::ShieldDestruction];
        assert_eq!(game.functioning_replacements(None).count(), 1);
        game.phase_out([source]);
        game.derived.borrow_mut().board = None;
        assert!(game.functioning_replacements(None).next().is_none());
        assert!(game.derived.borrow().board.is_none());
    }

    #[test]
    fn emblem_replacement_leaves_the_layer_board_cold() {
        let mut game = scan_fixture();
        let seat = PlayerId(0);
        let emblem = game.create_emblem("emblem.chandra_torch_of_defiance", seat);
        game.state[emblem].replacement_effects = vec![ReplacementEffect::ShieldDestruction];
        game.derived.borrow_mut().board = None;

        assert!(!game.may_have_printed_replacements());
        assert_eq!(
            game.functioning_replacements(None)
                .map(|(object, controller, _, _)| (object, controller))
                .collect::<Vec<_>>(),
            [(emblem, seat)]
        );
        assert!(game.derived.borrow().board.is_none());
    }

    #[test]
    fn granting_may_not_untap_enables_the_untap_choice() {
        let mut game = scan_fixture();
        let player = PlayerId(0);
        let soldier = game.create_token("token.soldier", player).unwrap();
        game.tap_permanent(soldier, false, None);
        assert!(game.ask_next_may_not_untap(player).is_none());

        let affected = game.affected_permanent(soldier).unwrap();
        game.apply_continuous(
            None,
            player,
            [affected],
            Modification::GrantStatic(Box::new(StaticAbility::MayNotUntap)),
            EffectDuration::Indefinite,
        );
        assert!(game.ask_next_may_not_untap(player).is_some());
    }

    #[test]
    fn may_not_untap_checks_after_expiry_and_phasing_in() {
        let mut game = opening_game();
        let player = game.active_player();
        let soldier = game.create_token("token.soldier", player).unwrap();
        let object = game.permanent_object(soldier).unwrap();
        game.state[object].statics = vec![StaticAbility::MayNotUntap];
        game.tap_permanent(soldier, false, None);
        let affected = game.affected_permanent(soldier).unwrap();
        game.apply_continuous(
            None,
            player,
            [affected],
            Modification::Restriction(Restriction::DoesntUntap),
            EffectDuration::UntilYourNextTurn,
        );
        game.phase_out([soldier]);

        game.keep_opening_hands();

        assert_eq!(game.state.turn.current_step_kind(), StepKind::Untap);
        assert!(!game.state.permanents[soldier].as_ref().unwrap().phased_out);
        assert!(!game.doesnt_untap(soldier));
        assert_eq!(game.action_space().unwrap().kind, ActionSpaceKind::Modal);
    }

    #[test]
    fn untap_checks_restrictions_before_their_source_untaps() {
        let mut game = opening_game();
        let player = game.active_player();
        let [before, holder, after, stunned] = [(); 4].map(|_| {
            let id = game.create_token("token.squirrel_1_1_g", player).unwrap();
            game.state.tap(id);
            id
        });
        let source = game.permanent_object(holder).unwrap();
        game.record_continuous(
            Some(source),
            Some(source),
            player,
            [before, after].map(|id| game.affected_permanent(id).unwrap()),
            Modification::Restriction(Restriction::CantBecomeUntapped),
            EffectDuration::WhileSourceTapped,
        );
        for id in [after, stunned] {
            game.state.permanents[id]
                .as_mut()
                .unwrap()
                .change_counters(CounterKind::Stun, 1);
        }

        game.untap_all_permanents(player);

        for id in [before, holder, after, stunned] {
            let p = game.live_permanent(id);
            assert_eq!(p.tapped, id != holder);
            assert_eq!(p.counter_count(CounterKind::Stun), i32::from(id == after));
        }
        assert!(!game.cant_become_untapped(after));
    }

    #[test]
    fn while_affected_tapped_never_starts_untapped_and_ends_on_untap() {
        let mut game = opening_game();
        let player = game.active_player();
        let target = game.create_token("token.soldier", player).unwrap();
        let object = game.permanent_object(target).unwrap();
        let lock = |game: &mut Game| {
            let affected = game.affected_permanent(target).unwrap();
            game.record_continuous(
                None,
                None,
                player,
                [affected],
                Modification::Restriction(Restriction::CantActivateAbilities),
                EffectDuration::WhileAffectedTapped,
            );
            game.state
                .effects
                .iter()
                .filter(|effect| effect.duration == EffectDuration::WhileAffectedTapped)
                .count()
        };
        // CR 611.2b: an untapped permanent is never locked.
        assert_eq!(lock(&mut game), 0);
        game.tap_permanent(target, false, None);
        assert_eq!(lock(&mut game), 1);
        game.untap_permanent(target);
        assert!(!game
            .state
            .effects
            .iter()
            .any(|effect| effect.affects_object(object)));
        // Tapping it again does not bring the lock back.
        game.tap_permanent(target, false, None);
        assert!(!game
            .state
            .effects
            .iter()
            .any(|effect| effect.duration == EffectDuration::WhileAffectedTapped));
    }

    #[test]
    fn may_not_untap_resumes_without_repeating_the_start_of_untap() {
        let mut game = opening_game();
        let player = game.active_player();
        let guard = game.create_token("token.soldier", player).unwrap();
        let phased = game.create_token("token.soldier", player).unwrap();
        let object = game.permanent_object(guard).unwrap();
        game.state[object].statics = vec![StaticAbility::MayNotUntap];
        game.tap_permanent(guard, false, None);
        let affected = game.affected_permanent(guard).unwrap();
        game.record_continuous(
            Some(object),
            Some(object),
            player,
            [affected],
            Modification::Restriction(Restriction::CantPhaseIn),
            EffectDuration::WhileSourceTapped,
        );
        game.phase_out([phased]);
        game.keep_opening_hands();
        assert_eq!(game.action_space().unwrap().kind, ActionSpaceKind::Modal);
        assert!(game.state.permanents[phased].as_ref().unwrap().phased_out);

        // An effect added after the turn began lasts until the next turn.
        game.apply_continuous(
            None,
            player,
            [affected],
            Modification::Restriction(Restriction::CantAttack),
            EffectDuration::UntilYourNextTurn,
        );
        // The untap answer removes the phasing restriction immediately.
        game.step(1).unwrap();
        assert!(!game.state.permanents[guard].as_ref().unwrap().tapped);
        assert!(game.has_restriction(guard, Restriction::CantAttack));
        assert!(game.state.permanents[phased].as_ref().unwrap().phased_out);
    }

    #[test]
    fn damage_dealt_colors_follow_layers_then_freeze_at_departure() {
        let mut game = scan_fixture();
        let player = PlayerId(0);
        let soldier = game.create_token("token.soldier", player).unwrap();
        let object = game.permanent_object(soldier).unwrap();
        game.apply_continuous(
            None,
            player,
            [game.affected_permanent(soldier).unwrap()],
            Modification::AddColors([Color::Blue].into()),
            EffectDuration::EndOfTurn,
        );
        let colors = Color::Red.bit() | Color::Blue.bit();
        assert_eq!(game.source_color_bits(object), colors);
        game.move_object(object, ZoneType::Graveyard);
        assert_eq!(game.source_color_bits(object), colors);
    }

    #[test]
    fn damage_dealt_colors_keep_the_adventure_and_its_stack_colors() {
        use crate::flow::game::CastChoices;
        let player = PlayerId(0);
        let players =
            ["a", "b"].map(|name| PlayerConfig::new(name, [("Questing Druid".into(), 20)].into()));
        let mut game = Game::new(Vec::from(players), 708, false);
        game.keep_opening_hands();
        let holder = game.create_token("token.soldier", player).unwrap();
        let object = game.permanent_object(holder).unwrap();
        game.state[object].statics = vec![StaticAbility::continuous(
            StaticScope::AllObjects,
            None,
            vec![Modification::AddColors([Color::Blue].into())],
        )];
        let hand = game.state.zones.top(ZoneType::Hand, player).unwrap();
        assert_eq!(
            game.source_color_bits(hand),
            Color::Green.bit() | Color::Blue.bit()
        );
        let cast = CastChoices::default()
            .with_profile(SpellProfile::Adventure)
            .unwrap();
        let (spell, _) = game.announce_spell_on_stack(player, hand, cast).unwrap();
        let colors = Color::Red.bit() | Color::Blue.bit();
        assert_eq!(game.source_color_bits(spell), colors);
        game.move_object(spell, ZoneType::Graveyard);
        game.phase_out([holder]);
        assert_eq!(game.global_added_colors(), 0);
        assert_eq!(game.source_color_bits(spell), colors);
    }

    #[test]
    fn tomb_spell_subtypes_stack_with_the_casters_global_types() {
        let players =
            ["a", "b"].map(|name| PlayerConfig::new(name, [("Gray Ogre".into(), 20)].into()));
        let mut game = Game::new(Vec::from(players), 708, false);
        game.keep_opening_hands();
        let caster = PlayerId(0);
        let [other, tomb] = [PlayerId(1), caster].map(|owner| {
            let hand = game.state.zones.top(ZoneType::Hand, owner).unwrap();
            game.announce_spell_on_stack(caster, hand, Default::default())
                .unwrap()
                .0
        });
        let has = |game: &Game, spell, subtype: &str| {
            game.object_matches_predicate(spell, &CardPredicate::subtype(subtype), Asker::Rules)
        };
        game.push_object_effect(other, caster, Modification::AddColors([Color::Blue].into()));
        assert!(!game.has_off_battlefield_creature_types());
        assert!(has(&game, tomb, "Ogre"));
        // The Tomb of Aclazotz binds its grant to this spell (CR 400.7a).
        game.push_object_effect(
            tomb,
            caster,
            Modification::AddSubtypes(vec!["Vampire".into()]),
        );
        assert!(game.has_off_battlefield_creature_types());
        assert!(has(&game, tomb, "Vampire"));
        assert!(!has(&game, other, "Vampire"));

        let holder = game.create_token("token.soldier", caster).unwrap();
        let source = game.permanent_object(holder).unwrap();
        game.state[source].statics = vec![StaticAbility::continuous(
            StaticScope::YourCreaturesAndCreatureCards,
            None,
            vec![Modification::AddSubtypes(vec!["Ally".into()])],
        )];
        assert!(has(&game, other, "Ally"));
        assert!(!has(&game, other, "Vampire"));
        for subtype in ["Ogre", "Ally", "Vampire"] {
            assert!(has(&game, tomb, subtype));
        }
        game.push_object_effect(tomb, caster, Modification::AddSubtypes(vec!["Ally".into()]));
        assert_eq!(
            game.effective_off_battlefield_subtypes(tomb).unwrap(),
            ["Ogre", "Ally", "Vampire"]
        );

        game.phase_out([holder]);
        assert!(game.has_off_battlefield_creature_types());
        game.move_object(tomb, ZoneType::Graveyard);
        assert!(!game.state.effects.is_empty());
        assert!(!game.state.effects.has_added_subtypes());
        assert!(!game.has_off_battlefield_creature_types());
        assert!(!has(&game, other, "Vampire"));
    }

    #[test]
    fn only_a_functioning_all_objects_static_adds_global_colors() {
        let mut game = scan_fixture();
        let holder = game.create_token("token.soldier", PlayerId(0)).unwrap();
        let object = game.permanent_object(holder).unwrap();
        let add_blue = |scope| {
            StaticAbility::continuous(
                scope,
                None,
                vec![Modification::AddColors([Color::Blue].into())],
            )
        };
        game.state[object].statics = vec![add_blue(StaticScope::This)];
        assert_eq!(game.global_added_colors(), 0);
        game.state[object].statics = vec![add_blue(StaticScope::AllObjects)];
        assert_eq!(game.global_added_colors(), Color::Blue.bit());
        game.phase_out([holder]);
        assert_eq!(game.global_added_colors(), 0);
    }

    #[test]
    fn trigger_filter_tracks_conditions_inside_static_grants() {
        use crate::{
            flow::{event::EventKind, triggers::EventMask},
            state::{ability::TriggeredAbility, card::StaticTriggeredGrant},
        };

        let mut game = scan_fixture();
        let holder = game.create_token("token.soldier", PlayerId(0)).unwrap();
        let object = game.permanent_object(holder).unwrap();
        game.state[object].statics = vec![StaticAbility::continuous(
            StaticScope::This,
            None,
            vec![Modification::GrantTriggered(Box::new(
                TriggeredAbility::firebending(2),
            ))],
        )];
        let attacks = EventMask::of(EventKind::AttackersDeclared);
        assert_eq!(game.possible_trigger_kinds(), attacks);

        game.state[object]
            .statics
            .push(StaticAbility::TriggeredGrant(StaticTriggeredGrant {
                scope: StaticScope::This,
                ability: Box::new(TriggeredAbility::on_second_draw(vec![])),
            }));
        let affected = game.affected_permanent(holder).unwrap();
        game.apply_continuous(
            None,
            PlayerId(0),
            [affected],
            Modification::GrantStatic(Box::new(StaticAbility::Vanishing(1))),
            EffectDuration::EndOfTurn,
        );
        let printed = attacks | EventMask::of(EventKind::CardDrawn);
        assert_eq!(
            game.possible_trigger_kinds(),
            printed
                | EventMask::of(EventKind::StepStarted)
                | EventMask::of(EventKind::LastCounterRemoved)
        );
        game.end_turn_effects();
        assert_eq!(game.possible_trigger_kinds(), printed);
    }

    #[test]
    fn permanent_restrictions_read_the_same_kind_from_statics_and_records() {
        let mut game = scan_fixture();
        let player = PlayerId(0);
        let holder = game.create_token("token.soldier", player).unwrap();
        let other = game.create_token("token.soldier", player).unwrap();
        let object = game.permanent_object(holder).unwrap();
        let affected = game.affected_permanent(holder).unwrap();

        for kind in Restriction::ALL {
            game.state[object].statics = vec![StaticAbility::restriction(StaticScope::This, kind)];
            assert!(game.has_restriction(holder, kind), "{kind:?} static");
            assert!(!game.has_restriction(other, kind), "{kind:?} other static");
            game.state[object].statics.clear();
            assert!(!game.has_restriction(holder, kind), "{kind:?} absent");

            game.apply_continuous(
                None,
                player,
                [affected],
                Modification::Restriction(kind),
                crate::state::effect::EffectDuration::EndOfTurn,
            );
            assert!(game.has_restriction(holder, kind), "{kind:?} record");
            assert!(!game.has_restriction(other, kind), "{kind:?} other record");

            let board = game.layer_board();
            assert_eq!(game.restriction_count_on(&board, holder, kind), 1);
            match kind {
                Restriction::MinBlockers(count) => {
                    assert_eq!(game.min_blockers_on(&board, holder), usize::from(count));
                }
                Restriction::BlocksEachCombat => {
                    assert!(game.has_blocking_requirements(&board));
                    assert_eq!(game.blocker_requirements(&board, holder), 1);
                }
                _ => {}
            }

            game.end_turn_effects();
            assert!(!game.state.effects.has_restriction(kind), "{kind:?} index");
            assert!(!game.has_restriction(holder, kind), "{kind:?} expired");
        }
    }

    #[test]
    fn player_rule_statics_and_records_drive_the_same_checks() {
        let mut game = scan_fixture();
        let controller = game.active_player();
        let opponent = game.next_player(controller);
        let holder = game.create_token("token.soldier", controller).unwrap();
        let object = game.permanent_object(holder).unwrap();
        let blocked_life_gain = |game: &Game, player| !game.can_gain_life(player);
        type PlayerCheck = fn(&Game, PlayerId) -> bool;
        let rules: [(Modification, PlayerCheck); 10] = [
            (Modification::CantGainLife, blocked_life_gain),
            (Modification::CantPlayFromHand, Game::cant_play_from_hand),
            (Modification::CastOnlyFromHand, Game::casts_only_from_hand),
            (
                Modification::CantCastOrActivateNonmana,
                Game::nonmana_priority_locked,
            ),
            (
                Modification::CantLoseAndOpponentsCantWin,
                Game::protected_from_loss,
            ),
            (Modification::SeesOpponentsHands, |game, player| {
                game.view_for_seat(player).reveals_opponent_hand()
            }),
            (
                Modification::CantCastOrActivate,
                Game::nonmana_priority_locked,
            ),
            (
                Modification::CantActivate(Box::default()),
                |game, player| {
                    let board = game.layer_board();
                    game.has_activation_bars(&board, player)
                },
            ),
            (Modification::HandRevealed, |game, player| {
                game.view_for_seat(game.next_player(player))
                    .reveals_opponent_hand()
            }),
            (
                Modification::LookAtOpponentFaceDownCreatures,
                |game, player| {
                    game.player_has(player, &Modification::LookAtOpponentFaceDownCreatures)
                },
            ),
        ];
        for (modification, restricted) in rules {
            assert!(!restricted(&game, opponent), "{modification:?} absent");
            game.state[object].statics = vec![StaticAbility::PlayerHas {
                who: Actor::Opponent,
                modification: Box::new(modification.map_amount(|&amount| amount.into())),
                condition: Some(Condition::YourTurn),
                enchanted: false,
            }];
            assert!(restricted(&game, opponent), "{modification:?} static");
            assert!(
                !restricted(&game, controller),
                "{modification:?} controller"
            );
            game.state[object].statics.clear();
            assert!(!restricted(&game, opponent), "{modification:?} removed");

            game.apply_continuous(
                None,
                controller,
                [crate::state::effect::Affected::Player(opponent)],
                modification.clone(),
                EffectDuration::EndOfTurn,
            );
            assert!(restricted(&game, opponent), "{modification:?} record");
            assert!(
                !restricted(&game, controller),
                "{modification:?} controller"
            );
            game.end_turn_effects();
            assert!(!restricted(&game, opponent), "{modification:?} expired");
        }
    }

    #[test]
    fn rollover_refreshes_only_turn_readers() {
        use crate::state::ability::{PlayerQuantity, PlayerSelector};

        let mut game = scan_fixture();
        let active = game.active_player();
        let next = game.next_player(active);
        let soldier = game.create_token("token.soldier", next).unwrap();
        let rollover = |game: &mut Game| {
            let step = game.state.turn.current_step;
            game.state.advance_step_from(step);
            assert_eq!(game.active_player(), next);
        };
        let threshold = game.state.turn.own_turn_round(next.0) as i32 + 1;
        for condition in [
            Condition::YourTurn,
            Condition::at_least(
                EffectValue::Player {
                    who: PlayerSelector::You,
                    quantity: PlayerQuantity::TurnsTaken,
                    aggregate: Default::default(),
                },
                threshold,
            ),
        ] {
            let mut fork = game.fork_unobserved();
            grant_pt_static(&mut fork, soldier, StaticScope::This, Some(condition), 1);
            assert_eq!(fork.characteristics(soldier).pt(), (2, 2));
            let board = fork.layer_board();
            fork.state.start_cleanup();
            assert!(Arc::ptr_eq(&board, &fork.layer_board()));
            rollover(&mut fork);
            assert_eq!(fork.characteristics(soldier).pt(), (3, 3));
        }
        let board = game.layer_board();
        let index = game.trigger_index();
        game.state.start_cleanup();
        rollover(&mut game);
        assert!(Arc::ptr_eq(&board, &game.layer_board()));
        assert!(Arc::ptr_eq(&index, &game.trigger_index()));
    }

    #[test]
    fn rollover_expires_graveyard_arrival_predicates() {
        use crate::flow::proposed_event::{DiscardCause, ZoneEntry};

        let mut game = scan_fixture();
        let player = PlayerId(0);
        let soldier = game.create_token("token.soldier", player).unwrap();
        let card = game.state.zones.zone_objects(ZoneType::Hand, player)[0];
        let _ = game
            .move_object_with_entry(
                game.latest_appearance(card).unwrap(),
                ZoneType::Graveyard,
                ZoneEntry {
                    discard: Some(DiscardCause::Cost(player)),
                    ..Default::default()
                },
            )
            .unwrap();
        for predicate in [
            CardPredicate::default().with(|fields| fields.put_into_graveyard_this_turn = true),
            CardPredicate::default().with(|fields| fields.discarded_this_turn = true),
        ] {
            let mut fork = game.fork_unobserved();
            let count = ObjectSelector::graveyard(Actor::You, predicate).count();
            grant_pt_static(
                &mut fork,
                soldier,
                StaticScope::This,
                Some(Condition::at_least(count, 1)),
                1,
            );
            fork.state.start_cleanup();
            assert_eq!(fork.characteristics(soldier).power, 3);
            let step = fork.state.turn.current_step;
            fork.state.advance_step_from(step);
            assert_eq!(fork.characteristics(soldier).power, 2);
        }
    }

    fn grant_power_sum(game: &mut Game, on: PermanentId, cards: ObjectSelector) {
        let affected = game.affected_permanent(on).unwrap();
        let power = cards.property(ObjectProperty::Power, Aggregate::Sum);
        game.apply_continuous(
            None,
            PlayerId(0),
            [affected],
            Modification::GrantStatic(Box::new(StaticAbility::continuous(
                StaticScope::This,
                None,
                vec![Modification::SetBasePt {
                    power: Some(power),
                    toughness: None,
                }],
            ))),
            EffectDuration::Indefinite,
        );
    }

    fn power_from_cda(zone: ZoneType, power: EffectValue) -> (Game, PermanentId) {
        let mut game = opening_game();
        game.keep_opening_hands();
        let player = PlayerId(0);
        let soldier = game.create_token("token.soldier", player).unwrap();
        let top = game.state.zones.top(ZoneType::Library, player).unwrap();
        let card = game.move_object(top, zone);
        game.state[card].statics = vec![StaticAbility::cda(vec![Modification::SetBasePt {
            power: Some(power),
            toughness: None,
        }])];
        grant_power_sum(&mut game, soldier, ObjectSelector::Zone(zone));
        (game, soldier)
    }

    #[test]
    fn hand_power_follows_a_cda_counting_graveyard_cards() {
        let count = ObjectSelector::Zone(ZoneType::Graveyard).count();
        let (mut game, soldier) = power_from_cda(ZoneType::Hand, count);
        assert_eq!(game.characteristics(soldier).power, 0);
        let top = game
            .state
            .zones
            .top(ZoneType::Library, PlayerId(0))
            .unwrap();
        game.move_object(top, ZoneType::Graveyard);
        assert_eq!(game.characteristics(soldier).power, 1);
    }

    #[test]
    fn graveyard_power_follows_a_cda_counting_counters() {
        let counters = ObjectSelector::each_you_control(CardPredicate::creature())
            .property(ObjectProperty::TotalCounters, Aggregate::Sum);
        let (mut game, soldier) = power_from_cda(ZoneType::Graveyard, counters);
        assert_eq!(game.characteristics(soldier).power, 0);
        game.state
            .change_counters(soldier, CounterKind::Quest, 1)
            .unwrap();
        assert_eq!(game.characteristics(soldier).power, 1);
    }

    #[test]
    fn graveyard_power_follows_a_cda_counting_attackers() {
        let attackers = ObjectSelector::each_you_control(
            CardPredicate::default().with(|fields| fields.attacking = true),
        )
        .count();
        let (mut game, soldier) = power_from_cda(ZoneType::Graveyard, attackers);
        game.state.clear_summoning_sickness(soldier);
        game.state.begin_combat();
        assert_eq!(game.characteristics(soldier).power, 0);
        game.declare_attacker(soldier, Some(AttackTarget::Player(PlayerId(1))), false)
            .unwrap();
        assert_eq!(game.characteristics(soldier).power, 1);
    }

    #[test]
    fn graveyard_moves_refresh_only_listeners_and_graveyard_readers() {
        use crate::state::ability::{TriggerCondition, TriggeredAbility};

        let mut game = opening_game();
        game.keep_opening_hands();
        let player = PlayerId(0);
        let soldier = game.create_token("token.soldier", player).unwrap();
        let top = game.state.zones.top(ZoneType::Library, player).unwrap();
        let mut fork = game.fork_unobserved();
        grant_pt_static(
            &mut fork,
            soldier,
            StaticScope::This,
            Some(Condition::AnyGraveyardAtLeast { count: 1 }),
            1,
        );
        assert_eq!(fork.characteristics(soldier).pt(), (2, 2));
        let card = fork.move_object(top, ZoneType::Graveyard);
        assert_eq!(fork.characteristics(soldier).pt(), (3, 3));
        fork.move_object(card, ZoneType::Exile);
        assert_eq!(fork.characteristics(soldier).pt(), (2, 2));

        let board = game.layer_board();
        let index = game.trigger_index();
        let card = game.move_object(top, ZoneType::Graveyard);
        assert!(Arc::ptr_eq(&board, &game.layer_board()));
        assert!(Arc::ptr_eq(&index, &game.trigger_index()));
        let card = game.move_object(card, ZoneType::Exile);
        game.state[card].abilities = vec![TriggeredAbility {
            condition: TriggerCondition::InGraveyard {
                condition: Box::new(TriggerCondition::Draws {
                    except_first_in_draw_step: false,
                    who: Actor::You,
                    nth: None,
                    player_condition: None,
                }),
            },
            intervening_if: None,
            program: vec![Effect::gain_life(1)].into(),
        }];
        let board = game.layer_board();
        let before = game.trigger_index();
        let listener = game.move_object(card, ZoneType::Graveyard);
        assert_ne!(before, game.trigger_index());
        assert!(Arc::ptr_eq(&board, &game.layer_board()));
        game.move_object(listener, ZoneType::Exile);
        assert_eq!(before, game.trigger_index());
        assert!(Arc::ptr_eq(&board, &game.layer_board()));
    }

    fn expect_warm_board(game: &Game) -> impl Fn(&Game) + use<> {
        game.possible_trigger_kinds();
        let board = game.layer_board();
        let index = game.trigger_index();
        move |game| {
            assert!(game.state.board_features.get().is_some());
            assert!(Arc::ptr_eq(&board, &game.layer_board()));
            assert!(Arc::ptr_eq(&index, &game.trigger_index()));
            assert_eq!(*board, game.compute_board(None));
        }
    }

    #[test]
    fn declarations_refresh_combat_readers_and_preserve_unrelated_boards() {
        let mut game = scan_fixture();
        let active = game.active_player();
        let defender = game.next_player(active);
        let attacker = game.create_token("token.soldier", active).unwrap();
        let blocker = game.create_token("token.soldier", defender).unwrap();
        game.state.clear_summoning_sickness(attacker);
        game.state.begin_combat();
        let attack = |game: &mut Game| {
            game.declare_attacker(attacker, Some(AttackTarget::Player(defender)), false)
                .unwrap();
        };
        for (id, condition) in [
            (attacker, Condition::SourceAttacking),
            (blocker, Condition::AttackingYou(CardPredicate::creature())),
        ] {
            let mut fork = game.fork_unobserved();
            grant_pt_static(&mut fork, id, StaticScope::This, Some(condition), 1);
            assert_eq!(fork.characteristics(id).pt(), (2, 2));
            attack(&mut fork);
            assert_eq!(fork.characteristics(id).pt(), (3, 3));
            fork.remove_permanent_from_combat(attacker);
            assert_eq!(fork.characteristics(id).pt(), (2, 2));
        }
        let check = expect_warm_board(&game);
        attack(&mut game);
        check(&game);
        game.declare_blocker(blocker, Some(attacker)).unwrap();
        check(&game);
        game.state.finish_combat();
        check(&game);
    }

    #[test]
    fn keyword_grants_survive_draw_and_announcement() {
        let players =
            ["a", "b"].map(|name| PlayerConfig::new(name, [("Gray Ogre".into(), 40)].into()));
        let mut game = Game::new(Vec::from(players), 244, false);
        game.keep_opening_hands();
        let soldier = game.create_token("token.soldier", PlayerId(0)).unwrap();
        let object = game.permanent_object(soldier).unwrap();
        game.state[object].statics.push(StaticAbility::continuous(
            StaticScope::This,
            None,
            vec![Modification::AddKeywords(Keywords::of(&[Keyword::Flying]))],
        ));
        assert!(game.characteristics(soldier).keywords.has(Keyword::Flying));
        let board = game.layer_board();
        game.draw_cards(PlayerId(0), 1);
        assert!(Arc::ptr_eq(&board, &game.layer_board()));
        assert_cast_reuses_board(&mut game);
    }

    #[test]
    fn empty_combat_reuses_the_board_until_the_phase_changes() {
        use crate::flow::turn::PhaseKind;

        let mut game = scan_fixture();
        game.state.turn.current_phase = PhaseKind::PrecombatMain as usize;
        game.state.turn.current_step = 0;
        let id = game.create_token("token.soldier", PlayerId(0)).unwrap();
        grant_pt_static(
            &mut game,
            id,
            StaticScope::This,
            Some(Condition::DuringCombat),
            2,
        );
        assert_eq!(game.characteristics(id).pt(), (2, 2));
        game.state.advance_step_from(0);
        assert_eq!(
            game.state.turn.current_step_kind(),
            StepKind::BeginningOfCombat
        );
        assert_eq!(game.characteristics(id).pt(), (4, 4));

        let assert_warm = expect_warm_board(&game);
        game.state.begin_combat();
        assert!(game.state.combat.is_some());
        assert_warm(&game);
        game.state.finish_combat();
        assert!(game.state.combat.is_none());
        assert_warm(&game);
        let end = crate::flow::turn::PHASE_STEPS[PhaseKind::Combat as usize].len() - 1;
        game.state.advance_step_from(end);
        assert_eq!(
            game.state.turn.current_step_kind(),
            StepKind::PostcombatMain
        );
        assert_eq!(game.characteristics(id).pt(), (2, 2));
    }

    #[test]
    fn ending_or_replacing_combat_forgets_attack_history_without_live_attackers() {
        let mut game = scan_fixture();
        let id = game
            .create_token("token.soldier", game.active_player())
            .unwrap();
        let object = game.permanent_object(id).unwrap();
        grant_pt_static(
            &mut game,
            id,
            StaticScope::This,
            Some(Condition::AttackedThisCombat {
                count: 1,
                predicate: CardPredicate::default(),
            }),
            1,
        );
        game.state.begin_combat();
        game.state.combat_mut().unwrap().attacked.push(object);
        assert_eq!(game.characteristics(id).pt(), (3, 3));
        let mut fork = game.fork_unobserved();
        fork.state.begin_combat();
        assert_eq!(fork.characteristics(id).pt(), (2, 2));
        game.state.finish_combat();
        assert_eq!(game.characteristics(id).pt(), (2, 2));
    }

    #[test]
    fn combat_teardown_updates_attackers_and_orphaned_blockers_in_the_fork() {
        let mut game = scan_fixture();
        let attacker = game.create_token("token.soldier", PlayerId(0)).unwrap();
        let blocker = game.create_token("token.soldier", PlayerId(1)).unwrap();
        grant_pt_static(
            &mut game,
            attacker,
            StaticScope::all(CardPredicate::default().with(|fields| fields.in_combat = true)),
            None,
            1,
        );
        game.state.begin_combat();
        game.state.clear_summoning_sickness(attacker);
        assert_eq!(game.characteristics(attacker).pt(), (2, 2));
        game.declare_attacker(attacker, Some(AttackTarget::Player(PlayerId(1))), false)
            .unwrap();
        assert_eq!(game.characteristics(attacker).pt(), (3, 3));
        assert_eq!(game.characteristics(blocker).pt(), (2, 2));
        game.declare_blocker(blocker, Some(attacker)).unwrap();
        let board = game.layer_board();
        let mut fork = game.fork_unobserved();
        fork.remove_permanent_from_combat(attacker);
        assert_eq!(fork.characteristics(attacker).pt(), (2, 2));
        assert_eq!(fork.characteristics(blocker).pt(), (3, 3));
        fork.state.finish_combat();
        assert_eq!(fork.characteristics(blocker).pt(), (2, 2));
        assert!(Arc::ptr_eq(&board, &game.layer_board()));
        assert_eq!(game.characteristics(attacker).pt(), (3, 3));
        assert_eq!(game.characteristics(blocker).pt(), (3, 3));
        game.state.finish_combat();
        assert_eq!(game.characteristics(attacker).pt(), (2, 2));
        assert_eq!(game.characteristics(blocker).pt(), (2, 2));
    }

    #[test]
    fn empty_attack_declaration_leaves_the_layer_board_cold() {
        use crate::flow::combat::AttackTarget;

        let mut game = scan_fixture();
        game.state.combat = Some(Box::default());
        game.create_token_attacking(
            "token.soldier",
            PlayerId(0),
            AttackTarget::Player(PlayerId(1)),
        )
        .unwrap();
        let combat = game.state.combat.as_mut().unwrap();
        assert_eq!(combat.attack_targets.len(), 1);
        combat.already_attacking = 1;
        game.derived.borrow_mut().board = None;

        assert_eq!(game.declared_attack_tax(), None);
        assert!(game.derived.borrow().board.is_none());
    }

    #[test]
    fn affected_mana_value_is_available_to_an_off_battlefield_cda() {
        use crate::state::ability::{Aggregate, ObjectProperty, ObjectSelector};
        use crate::state::mana::ManaCost;

        let mut game = scan_fixture();
        let player = PlayerId(0);
        game.keep_opening_hands();
        let object = game.state.zones.zone_objects(ZoneType::Hand, player)[0];
        let mana_value =
            ObjectSelector::Affected.property(ObjectProperty::ManaValue, Aggregate::Sum);
        game.state[object].mana_cost = Some(ManaCost::parse("{4}{R}"));
        game.state[object].statics = vec![StaticAbility::cda(vec![Modification::SetBasePt {
            power: Some(mana_value.clone()),
            toughness: Some(mana_value.plus(1)),
        }])];

        assert_eq!(game.object_pt(object), (5, 6));
        assert_eq!(game.printed_power(&game.state[object], player), 5);
    }

    #[cfg(debug_assertions)]
    fn rejects_stale_board(read: impl FnOnce()) -> bool {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).is_err_and(|panic| {
            panic
                .downcast_ref::<String>()
                .is_some_and(|m| m.contains("stale"))
        })
    }

    #[cfg(debug_assertions)]
    #[test]
    fn a_stale_board_is_trusted_until_the_next_write() {
        let mut game = scan_fixture();
        game.layer_board();
        with_stale_board(&game);
        game.layer_board();
        game.trigger_index();
        game.state.priority_mut();
        assert!(rejects_stale_board(|| {
            game.layer_board();
        }));
        assert!(rejects_stale_board(|| {
            game.trigger_index();
        }));
    }

    #[cfg(debug_assertions)]
    #[test]
    fn a_declaration_is_not_a_write() {
        use crate::flow::combat::DeclarationKind;

        let mut game = scan_fixture();
        game.state.combat = Some(Box::default());
        let writes = game.state.writes();
        game.state.next_declarer(DeclarationKind::Attackers);
        game.state
            .decline_declarer(DeclarationKind::Attackers, PermanentId(0));
        assert_eq!(game.state.writes(), writes);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn a_fork_validates_its_own_writes() {
        let game = scan_fixture();
        game.layer_board();
        let mut fork = game.clone();
        with_stale_board(&fork);
        fork.state.priority_mut();
        assert!(rejects_stale_board(|| {
            fork.layer_board();
        }));
        game.layer_board();
    }

    #[test]
    fn identical_artifacts_keep_their_controllers_activation_prices() {
        use crate::state::mana::ManaCost;

        let players = ["a", "b"].map(|name| {
            PlayerConfig::new(
                name,
                [
                    ("Forensic Gadgeteer".into(), 4),
                    ("Eerie Gravestone".into(), 36),
                ]
                .into(),
            )
        });
        let mut game = Game::new(Vec::from(players), 418, true);
        game.keep_opening_hands();
        game.scenario_force_battlefield(PlayerId(0), "Forensic Gadgeteer", true)
            .unwrap();
        let stones = [1, 0, 0].map(|player| {
            game.scenario_force_battlefield(PlayerId(player), "Eerie Gravestone", true)
                .unwrap()
        });
        assert!(game
            .change_counters(stones[2], CounterKind::PlusOnePlusOne, 1)
            .unwrap());
        let [opponent, first, second] = stones.map(|id| game.characteristics(id));
        assert_eq!(
            opponent.activated_abilities[0].mana_cost.cost,
            ManaCost::parse("1B").cost
        );
        assert_eq!(
            first.activated_abilities[0].mana_cost.cost,
            ManaCost::parse("B").cost
        );
        assert!(Arc::ptr_eq(&first.details, &second.details));
        assert_eq!(second.power, game.layer_view(stones[2]).power);
    }

    #[test]
    fn activation_discount_reads_the_grantors_chosen_subtype() {
        use crate::state::{
            cost_modification::{CostModification, CostSubject},
            mana::ManaCost,
            predicate::SourceRelation,
        };

        let player = PlayerId(0);
        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", [("Forest".into(), 38), ("Gray Ogre".into(), 2)].into()),
                PlayerConfig::new("b", [("Mountain".into(), 40)].into()),
            ],
            244,
            true,
        );
        game.keep_opening_hands();
        let grantor = game
            .scenario_force_battlefield(player, "Forest", true)
            .unwrap();
        let wizard = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        let other = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        let grantor_object = game.live_permanent(grantor).object;
        let wizard_object = game.live_permanent(wizard).object;
        let other_object = game.live_permanent(other).object;
        game.state.permanents[grantor].as_mut().unwrap().chosen =
            Some(Arc::new(ValueChoice::CreatureType("Wizard".into())));
        game.state[grantor_object].statics.push(
            CostModification::reduce_with_floor(
                CostSubject::activated(
                    CardPredicate::creature().with_source(SourceRelation::ChosenSubtype),
                ),
                1,
                1,
            )
            .into(),
        );
        game.state[wizard_object].subtypes.push("Wizard".into());
        for object in [wizard_object, other_object] {
            game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
                mana_cost: ManaCost::parse("2R"),
                effects: vec![Effect::add_mana(Mana::parse("G"))].into(),
                ..Default::default()
            }];
        }

        assert_eq!(
            game.characteristics(wizard).activated_abilities[0]
                .mana_cost
                .cost,
            ManaCost::parse("1R").cost,
        );
        assert_eq!(
            game.characteristics(other).activated_abilities[0]
                .mana_cost
                .cost,
            ManaCost::parse("2R").cost,
        );
    }

    #[test]
    fn shared_names_require_distinct_objects_and_use_current_layer_names() {
        let players =
            ["a", "b"].map(|name| PlayerConfig::new(name, [("Sol Ring".into(), 40)].into()));
        let mut game = Game::new(Vec::from(players), 418, true);
        game.play().unwrap();
        let player = PlayerId(0);
        let [first, second] = [(); 2].map(|_| {
            game.scenario_force_battlefield(player, "Sol Ring", true)
                .unwrap()
        });
        let mut frame = Frame::new(player, vec![]);
        frame.remember_exact(game.permanent_object(first).unwrap());
        let remembered = &mut frame.scope_mut().remembered;
        remembered.push(remembered[0].clone());
        let shares = |game: &Game, frame: &Frame| {
            game.condition_holds(
                &Condition::ObjectsShareName {
                    of: Box::new(ObjectSelector::Remembered),
                },
                player,
                Some(frame),
                None,
                None,
            )
        };
        assert!(!shares(&game, &frame));
        frame.scope_mut().remembered.edit()[1].object = game.permanent_object(second).unwrap();
        assert!(shares(&game, &frame));
        for (id, name, expected) in [
            (first, "", false),
            (second, "", false),
            (first, "Fire // Ice", false),
            (second, "Ice // Water", true),
        ] {
            game.apply_continuous(
                None,
                player,
                [game.affected_permanent(id).unwrap()],
                Modification::SetName(name.into()),
                EffectDuration::Indefinite,
            );
            assert_eq!(shares(&game, &frame), expected, "{name}");
        }
    }

    #[test]
    fn named_artifact_follows_control_and_phasing_in_each_fork() {
        use crate::state::card::CardType;
        let players =
            ["a", "b"].map(|name| PlayerConfig::new(name, [("Sol Ring".into(), 40)].into()));
        let mut game = Game::new(Vec::from(players), 418, true);
        game.play().unwrap();
        let first = PlayerId(0);
        let second = PlayerId(1);
        let ring = game
            .scenario_force_battlefield(first, "Sol Ring", true)
            .unwrap();
        let condition = |tapped| Condition::ControlsDistinctNamesAtLeast {
            count: 1,
            split_names: false,
            predicate: CardPredicate::card_type(CardType::Artifact).with(|fields| {
                fields.named = Some("Sol Ring".into());
                fields.tapped = tapped;
            }),
        };
        let answers = |game: &Game| {
            [first, second].map(|p| game.check_static_condition(&condition(false), p))
        };
        assert_eq!(answers(&game), [true, false]);
        assert!(!game.check_static_condition(&condition(true), first));
        game.tap_permanent(ring, false, None);
        assert!(game.check_static_condition(&condition(true), first));
        assert_eq!(answers(&game), [true, false]);

        let mut fork = game.fork_unobserved();
        let affected = fork.affected_permanent(ring).unwrap();
        fork.apply_continuous(
            None,
            second,
            [affected],
            Modification::Control,
            EffectDuration::Indefinite,
        );
        assert_eq!(answers(&fork), [false, true]);
        fork.phase_out([ring]);
        assert_eq!(answers(&fork), [false, false]);
        assert_eq!(answers(&game), [true, false]);
    }

    #[test]
    fn permanent_colors_follow_control_and_phasing_in_each_fork() {
        let first = PlayerId(0);
        let second = PlayerId(1);
        let deck = [("Gray Ogre".into(), 40)].into();
        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", deck),
                PlayerConfig::new("b", [("Forest".into(), 40)].into()),
            ],
            418,
            true,
        );
        game.play().unwrap();
        let ogre = game
            .scenario_force_battlefield(first, "Gray Ogre", true)
            .unwrap();
        let any = CardPredicate::default();
        let tapped = CardPredicate::default().with(|fields| fields.tapped = true);
        let red = Color::Red.bit();
        assert_eq!(game.colors_among_permanents(first, &any, Asker::Rules), red);
        assert_eq!(game.colors_among_permanents(second, &any, Asker::Rules), 0);
        assert_eq!(
            game.colors_among_permanents(first, &tapped, Asker::Rules),
            0
        );
        game.tap_permanent(ogre, false, None);
        assert_eq!(
            game.colors_among_permanents(first, &tapped, Asker::Rules),
            red
        );

        let mut fork = game.clone();
        let affected = fork.affected_permanent(ogre).unwrap();
        fork.apply_continuous(
            None,
            second,
            [affected],
            Modification::Control,
            EffectDuration::Indefinite,
        );
        assert_eq!(fork.colors_among_permanents(first, &any, Asker::Rules), 0);
        assert_eq!(
            fork.colors_among_permanents(second, &any, Asker::Rules),
            red
        );
        fork.phase_out([ogre]);
        assert_eq!(fork.colors_among_permanents(second, &any, Asker::Rules), 0);
        assert_eq!(game.colors_among_permanents(first, &any, Asker::Rules), red);
        assert_eq!(game.colors_among_permanents(second, &any, Asker::Rules), 0);
    }

    fn announce_from_hand(game: &mut Game) {
        let player = PlayerId(0);
        let card = game.state.zones.zone_objects(ZoneType::Hand, player)[0];
        let hand_size = game.hand_size(player);
        let (spell, _) = game
            .announce_spell_on_stack(player, card, Default::default())
            .unwrap();
        assert_eq!(game.state.zones.zone_of(spell), Some(ZoneType::Stack));
        assert_eq!(game.hand_size(player), hand_size - 1);
    }

    fn assert_cast_reuses_board(game: &mut Game) {
        let board = game.layer_board();
        game.snapshot_trigger_sources(|_| true);
        let triggers = game.derived.borrow().trigger_index.clone().unwrap();
        announce_from_hand(game);
        assert!(Arc::ptr_eq(&board, &game.layer_board()));
        game.snapshot_trigger_sources(|_| true);
        assert!(Arc::ptr_eq(
            &triggers,
            game.derived.borrow().trigger_index.as_ref().unwrap()
        ));
    }

    #[test]
    fn announcing_a_spell_reuses_boards_with_counters_and_resolved_animation() {
        let opponent = PlayerId(1);
        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", [("Gray Ogre".into(), 40)].into()),
                PlayerConfig::new(
                    "b",
                    [("Helpful Hunter".into(), 20), ("Mountain".into(), 20)].into(),
                ),
            ],
            244,
            false,
        );
        game.keep_opening_hands();
        game.scenario_force_battlefield(opponent, "Helpful Hunter", true)
            .unwrap();
        let land = game
            .scenario_force_battlefield(opponent, "Mountain", true)
            .unwrap();
        assert_cast_reuses_board(&mut game);

        assert!(game
            .change_counters(land, CounterKind::PlusOnePlusOne, 1)
            .unwrap());
        assert_cast_reuses_board(&mut game);

        game.animate_permanent(land, None, opponent);
        assert_cast_reuses_board(&mut game);
        let view = game.characteristics(land);
        assert!(view.is_creature() && view.keywords.has(Keyword::Haste));
        assert_eq!(view.pt(), (1, 1));

        game.apply_continuous(
            None,
            opponent,
            [game.affected_permanent(land).unwrap()],
            Modification::pump(2, 1),
            EffectDuration::EndOfTurn,
        );
        assert_cast_reuses_board(&mut game);
        assert_eq!(game.characteristics(land).pt(), (3, 2));
    }

    #[test]
    fn announcing_a_spell_reuses_subtype_bonuses_with_and_without_a_lesson() {
        let opponent = PlayerId(1);
        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", [("Gray Ogre".into(), 40)].into()),
                PlayerConfig::new(
                    "b",
                    [
                        ("First-Time Flyer".into(), 10),
                        ("White Lotus Reinforcements".into(), 10),
                        ("Firebending Lesson".into(), 20),
                    ]
                    .into(),
                ),
            ],
            244,
            false,
        );
        game.keep_opening_hands();
        let flyer = game
            .scenario_force_battlefield(opponent, "First-Time Flyer", true)
            .unwrap();
        let lotus = game
            .scenario_force_battlefield(opponent, "White Lotus Reinforcements", true)
            .unwrap();
        assert_eq!(game.characteristics(flyer).pt(), (2, 3));
        assert_eq!(game.characteristics(lotus).pt(), (2, 3));
        assert_cast_reuses_board(&mut game);

        let lesson = game
            .state
            .zones
            .zone_objects(ZoneType::Library, opponent)
            .iter()
            .copied()
            .find(|&id| game.state[id].name == "Firebending Lesson")
            .unwrap();
        game.move_object(lesson, ZoneType::Graveyard);
        assert_eq!(game.characteristics(flyer).pt(), (3, 4));
        assert_cast_reuses_board(&mut game);
    }

    #[test]
    fn announcing_a_spell_reuses_type_counts_until_the_counted_zones_change() {
        let player = PlayerId(0);
        let mut game = Game::new(
            vec![
                PlayerConfig::new(
                    "a",
                    [
                        ("Dragonfly Swarm".into(), 10),
                        ("Suki, Kyoshi Warrior".into(), 10),
                        ("Firebending Lesson".into(), 10),
                        ("Maro".into(), 10),
                    ]
                    .into(),
                ),
                PlayerConfig::new("b", [("Mountain".into(), 40)].into()),
            ],
            244,
            false,
        );
        game.keep_opening_hands();
        let swarm = game
            .scenario_force_battlefield(player, "Dragonfly Swarm", true)
            .unwrap();
        assert_eq!(game.characteristics(swarm).power, 0);
        assert_cast_reuses_board(&mut game);
        let suki = game
            .scenario_force_battlefield(player, "Suki, Kyoshi Warrior", true)
            .unwrap();
        assert_eq!(game.characteristics(suki).power, 2);
        assert_cast_reuses_board(&mut game);

        let lesson = game
            .state
            .zones
            .zone_objects(ZoneType::Library, player)
            .iter()
            .copied()
            .find(|&id| game.state[id].name == "Firebending Lesson")
            .unwrap();
        game.move_object(lesson, ZoneType::Graveyard);
        assert_eq!(game.characteristics(swarm).power, 1);
        assert_cast_reuses_board(&mut game);

        let maro = game
            .scenario_force_battlefield(player, "Maro", true)
            .unwrap();
        assert_eq!(game.characteristics(suki).power, 3);
        let before = game.characteristics(maro).power;
        announce_from_hand(&mut game);
        assert_eq!(game.characteristics(maro).power, before - 1);
        assert_eq!(game.characteristics(swarm).power, 1);
        assert_eq!(game.characteristics(suki).power, 3);
    }

    #[test]
    fn announcing_a_spell_refreshes_direct_and_indirect_hand_thresholds() {
        let player = PlayerId(0);
        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", [("Maro".into(), 30), ("Gray Ogre".into(), 10)].into()),
                PlayerConfig::new("b", [("Mountain".into(), 40)].into()),
            ],
            244,
            false,
        );
        game.keep_opening_hands();
        let ogre = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        let maro = game
            .state
            .zones
            .zone_objects(ZoneType::Library, player)
            .iter()
            .copied()
            .find(|&id| game.state[id].name == "Maro")
            .unwrap();
        game.move_object(maro, ZoneType::Graveyard);
        let hand_size = game.hand_size(player);
        for condition in [
            Condition::at_least(
                EffectValue::Player {
                    who: crate::state::ability::PlayerSelector::You,
                    quantity: crate::state::ability::PlayerQuantity::CardsInHand,
                    aggregate: Default::default(),
                },
                hand_size,
            ),
            Condition::at_least(
                ObjectSelector::graveyard(
                    Actor::You,
                    CardPredicate::subtype("Elemental")
                        .with(|fields| fields.min_power = Some(hand_size)),
                )
                .count(),
                1,
            ),
        ] {
            let mut fork = game.clone();
            let object = fork.live_permanent(ogre).object;
            fork.state[object].statics.push(StaticAbility::continuous(
                StaticScope::This,
                Some(condition),
                vec![Modification::pump(1, 1)],
            ));
            fork.apply_continuous(
                None,
                player,
                [fork.affected_permanent(ogre).unwrap()],
                Modification::pump(2, 0),
                EffectDuration::EndOfTurn,
            );
            assert_eq!(fork.characteristics(ogre).pt(), (5, 3));
            announce_from_hand(&mut fork);
            assert_eq!(fork.characteristics(ogre).pt(), (4, 2));
        }

        // Count graveyard creatures excluding those whose power is at the
        // threshold. Casting makes Maro cross it without changing graveyards.
        let predicate = CardPredicate::creature()
            .and_not(CardPredicate::creature().with(|fields| fields.min_power = Some(hand_size)));
        let object = game.live_permanent(ogre).object;
        game.state[object]
            .statics
            .push(StaticAbility::cda(vec![Modification::SetBasePt {
                power: Some(ObjectSelector::graveyard(Actor::You, predicate).count()),
                toughness: None,
            }]));
        assert_eq!(game.characteristics(ogre).power, 0);
        announce_from_hand(&mut game);
        assert_eq!(game.characteristics(ogre).power, 1);
    }

    #[test]
    fn announcing_a_spell_updates_power_read_through_a_graveyard_card() {
        let player = PlayerId(0);
        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", [("Maro".into(), 40)].into()),
                PlayerConfig::new("b", [("Gray Ogre".into(), 40)].into()),
            ],
            244,
            false,
        );
        game.keep_opening_hands();
        let ogre = game
            .scenario_force_battlefield(PlayerId(1), "Gray Ogre", true)
            .unwrap();
        let maro = game.state.zones.top(ZoneType::Library, player).unwrap();
        game.move_object(maro, ZoneType::Graveyard);
        grant_power_sum(
            &mut game,
            ogre,
            ObjectSelector::graveyard(Actor::AnyPlayer, CardPredicate::creature()),
        );
        let hand_size = game.hand_size(player);
        assert_eq!(game.characteristics(ogre).power, hand_size);
        let card = game.state.zones.zone_objects(ZoneType::Hand, player)[0];
        game.announce_spell_on_stack(player, card, Default::default())
            .unwrap();
        assert_eq!(game.characteristics(ogre).power, hand_size - 1);
    }

    #[test]
    fn drawing_adds_only_a_history_revision_to_the_zone_move() {
        let mut game = opening_game();
        game.keep_opening_hands();
        let player = game.active_player();
        let top = game.state.zones.top(ZoneType::Library, player).unwrap();
        let baseline = game.state.revisions();
        let board = game.layer_board();
        let index = game.trigger_index();
        let mut moved = game.clone();
        let in_hand = moved
            .put_library_top_in_hand(moved.latest_appearance(top).unwrap())
            .unwrap();
        let mut expected = moved.state.revisions();
        // The zone move alone advances only the hand revision.
        let mut hand_only = baseline;
        hand_only.hand = expected.hand;
        assert!(expected.hand > baseline.hand);
        assert_eq!(expected, hand_only);
        expected.history += 1;

        let batch = game.event_batch(
            crate::flow::proposed_event::EventBinding::None,
            [crate::flow::proposed_event::ProposedEvent::Draw {
                player,
                draw_step: true,
            }],
        );
        let results = game.complete_immediate_batch(batch).unwrap();
        let drawn = &results[0];
        assert!(drawn.committed);
        assert_eq!(drawn.departed().unwrap().id(), top);
        assert!(drawn.arrivals().eq([in_hand.arrival.id()]));
        assert_eq!(
            game.state.zones.zone_of(in_hand.arrival.id()),
            Some(ZoneType::Hand)
        );
        assert_eq!(game.state.revisions(), expected);
        assert!(Arc::ptr_eq(&board, &game.layer_board()));
        assert!(Arc::ptr_eq(&index, &game.trigger_index()));
    }

    #[test]
    fn recording_creature_damage_reuses_the_layer_board() {
        use crate::flow::proposed_event::ProposedDamageTarget;

        let player = PlayerId(0);
        let deck = [("Gray Ogre".into(), 40)].into();
        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", deck),
                PlayerConfig::new("b", [("Mountain".into(), 40)].into()),
            ],
            418,
            true,
        );
        game.play().unwrap();
        let source = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        let target = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        let source = game.permanent_object(source).unwrap();
        let target = game.permanent_object(target).unwrap();
        let board = game.layer_board();

        assert!(
            game.commit_damage(Some(source), ProposedDamageTarget::Object(target), 1, true)
                .committed
        );
        assert!(game.state.turn.damage_pairs.contains(source, target));
        assert!(Arc::ptr_eq(&board, &game.layer_board()));
    }

    #[test]
    fn mana_revision_reuses_independent_board_but_reprices_dynamic_outputs() {
        let deck = [("Mountain".into(), 24), ("Gray Ogre".into(), 16)].into();
        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", deck),
                PlayerConfig::new("b", [("Mountain".into(), 40)].into()),
            ],
            244,
            true,
        );
        game.play().unwrap();
        let id = game
            .scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
            .unwrap();
        let raw = game.layer_view(id);
        assert!(Arc::ptr_eq(&raw, &game.characteristics(id)));
        *game.state.mana_pool_mut(PlayerId(0)) = Mana::parse("R").into();
        assert!(Arc::ptr_eq(&raw, &game.characteristics(id)));
        let affected = game.affected_permanent(id).unwrap();
        game.apply_continuous(
            None,
            PlayerId(0),
            [affected],
            Modification::GrantActivated(Box::new(ActivatedAbilityDefinition {
                costs: vec![PaymentCost::source(How::Tapped)],
                effects: vec![Effect::If {
                    condition: Box::new(Condition::UnspentManaAtLeast { count: 2 }),
                    then: vec![Effect::add_mana(Mana::parse("RR"))],
                    otherwise: vec![Effect::add_mana(Mana::parse("R"))],
                }]
                .into(),
                ..Default::default()
            })),
            EffectDuration::Indefinite,
        );
        let board = game.layer_board();
        let before = game.characteristics(id);
        let mut branch = game.clone();
        *branch.state.mana_pool_mut(PlayerId(0)) = Mana::parse("RR").into();
        let after = branch.characteristics(id);
        assert!(Arc::ptr_eq(&board, &branch.layer_board()));
        assert_eq!(
            before.activated_abilities[0].mana_choices(),
            Some(vec![Mana::parse("R")])
        );
        assert_eq!(
            after.activated_abilities[0].mana_choices(),
            Some(vec![Mana::parse("RR")])
        );
        assert_eq!(
            game.characteristics(id),
            before,
            "clone owns its mana and finalized view"
        );

        // A granted static whose nested condition reads mana must invalidate
        // layers, including when the condition was previously false.
        let affected = branch.affected_permanent(id).unwrap();
        branch.apply_continuous(
            None,
            PlayerId(0),
            [affected],
            Modification::GrantStatic(Box::new(StaticAbility::Continuous(StaticContinuous {
                scope: StaticScope::This,
                condition: Some(Condition::AnyOf(vec![Condition::UnspentManaAtLeast {
                    count: 3,
                }])),
                characteristic_defining: false,
                in_zone: None,
                modifications: vec![Modification::ModifyPt {
                    power: EffectValue::Fixed(2),
                    toughness: EffectValue::Fixed(2),
                }],
            }))),
            EffectDuration::Indefinite,
        );
        assert_eq!(branch.characteristics(id).pt(), (2, 2));
        *branch.state.mana_pool_mut(PlayerId(0)) = Mana::parse("RRR").into();
        assert_eq!(branch.characteristics(id).pt(), (4, 4));
        *branch.state.mana_pool_mut(PlayerId(0)) = Mana::default().into();
        assert_eq!(branch.characteristics(id).pt(), (2, 2));
    }

    #[test]
    fn power_comparison_uses_layer_creatures_and_invalidates_on_tap() {
        use crate::state::ability::{Aggregate, CompareOp, ObjectProperty, ObjectSelector};
        let deck = [("Gray Ogre".into(), 40)].into();
        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", deck),
                PlayerConfig::new("b", [("Mountain".into(), 40)].into()),
            ],
            244,
            true,
        );
        game.play().unwrap();
        let id = game
            .scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
            .unwrap();
        let other = game
            .scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
            .unwrap();
        let affected = game.affected_permanent(id).unwrap();
        game.apply_continuous(
            None,
            PlayerId(0),
            [affected],
            Modification::GrantStatic(Box::new(StaticAbility::Continuous(StaticContinuous {
                scope: StaticScope::This,
                condition: Some(Condition::compare(
                    ObjectSelector::each_you_control(
                        CardPredicate::creature().with(|fields| fields.tapped = true),
                    )
                    .property(ObjectProperty::Power, Aggregate::Sum),
                    CompareOp::Ge,
                    2,
                )),
                characteristic_defining: false,
                in_zone: None,
                modifications: vec![Modification::ModifyPt {
                    power: EffectValue::Fixed(1),
                    toughness: EffectValue::Fixed(0),
                }],
            }))),
            EffectDuration::Indefinite,
        );
        assert_eq!(game.characteristics(id).power, 2);
        game.state.tap(other);
        assert_eq!(game.characteristics(id).power, 3);
        game.state.untap(other);
        assert_eq!(game.characteristics(id).power, 2);
    }

    #[test]
    fn tap_revision_tracks_nested_granted_predicates_and_stun_counters() {
        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", [("Gray Ogre".into(), 40)].into()),
                PlayerConfig::new("b", [("Mountain".into(), 40)].into()),
            ],
            244,
            true,
        );
        game.play().unwrap();
        let id = game
            .scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
            .unwrap();
        let board = game.layer_board();
        let mut branch = game.clone();
        branch.state.tap(id);
        assert!(Arc::ptr_eq(&board, &branch.layer_board()));
        assert!(!game.state.permanents[id].as_ref().unwrap().tapped);

        let affected = branch.affected_permanent(id).unwrap();
        branch.apply_continuous(
            None,
            PlayerId(0),
            [affected],
            Modification::GrantActivated(Box::new(ActivatedAbilityDefinition {
                costs: vec![PaymentCost::source(How::Tapped)],
                effects: vec![Effect::add_mana(Mana::parse("R"))].into(),
                ..Default::default()
            })),
            EffectDuration::Indefinite,
        );
        let fixed = branch.characteristics(id);
        branch.state.untap(id);
        *branch.state.mana_pool_mut(PlayerId(0)) = Mana::parse("R").into();
        assert!(Arc::ptr_eq(&fixed, &branch.characteristics(id)));

        let affected = branch.affected_permanent(id).unwrap();
        branch.apply_continuous(
            None,
            PlayerId(0),
            [affected],
            Modification::GrantActivated(Box::new(ActivatedAbilityDefinition {
                costs: vec![PaymentCost::source(How::Tapped)],
                effects: vec![Effect::If {
                    condition: Box::new(Condition::at_least(
                        ObjectSelector::each_you_control(
                            CardPredicate::default().with(|fields| fields.tapped = true),
                        )
                        .count(),
                        1,
                    )),
                    then: vec![Effect::add_mana(Mana::parse("RR"))],
                    otherwise: vec![Effect::add_mana(Mana::parse("R"))],
                }]
                .into(),
                ..Default::default()
            })),
            EffectDuration::Indefinite,
        );
        let before = branch.characteristics(id);
        let board = branch.layer_board();
        branch.state.tap(id);
        let after = branch.characteristics(id);
        assert!(Arc::ptr_eq(&board, &branch.layer_board()));
        assert_eq!(
            before.activated_abilities[1].effects.selected(&[]).as_ref(),
            vec![Effect::add_mana(Mana::parse("R"))]
        );
        assert_eq!(
            after.activated_abilities[1].effects.selected(&[]).as_ref(),
            vec![Effect::add_mana(Mana::parse("RR"))]
        );

        // Both a nested target predicate and a nested source condition must
        // invalidate, even when the granting node itself reads neither.
        for in_scope in [true, false] {
            let mut branch = game.clone();
            let tapped = CardPredicate::default().with(|fields| {
                fields.any_of = vec![CardPredicate::default().with(|fields| fields.tapped = true)]
            });
            let affected = branch.affected_permanent(id).unwrap();
            branch.apply_continuous(
                None,
                PlayerId(0),
                [affected],
                Modification::GrantStatic(Box::new(StaticAbility::Continuous(StaticContinuous {
                    scope: if in_scope {
                        StaticScope::you_control(tapped.clone())
                    } else {
                        StaticScope::This
                    },
                    condition: (!in_scope)
                        .then(|| Condition::AnyOf(vec![Condition::SourceMatches(tapped)])),
                    characteristic_defining: false,
                    in_zone: None,
                    modifications: vec![Modification::ModifyPt {
                        power: EffectValue::Fixed(2),
                        toughness: EffectValue::Fixed(2),
                    }],
                }))),
                EffectDuration::Indefinite,
            );
            assert_eq!(branch.characteristics(id).pt(), (2, 2));
            branch.state.tap(id);
            assert_eq!(branch.characteristics(id).pt(), (4, 4));
            branch.state.untap(id);
            assert_eq!(branch.characteristics(id).pt(), (2, 2));
        }

        // Untapping through a stun counter keeps the tap state and reuses an
        // unrelated board, while evicting a board with a counter-reading static.
        let permanent = game.state.permanents[id].as_mut().unwrap();
        permanent.tapped = true;
        permanent.change_counters(CounterKind::Stun, 1);
        let board = game.layer_board();
        game.state.untap(id);
        assert!(game.state.permanents[id].as_ref().unwrap().tapped);
        assert_eq!(
            game.state.permanents[id]
                .as_ref()
                .unwrap()
                .counter_count(CounterKind::Stun),
            0
        );
        assert!(Arc::ptr_eq(&board, &game.layer_board()));

        grant_pt_static(
            &mut game,
            id,
            StaticScope::you_control(
                CardPredicate::default().with(|fields| {
                    fields.counters = crate::state::predicate::CounterPresence::Absent
                }),
            ),
            None,
            2,
        );
        let permanent = game.state.permanents[id].as_mut().unwrap();
        permanent.tapped = true;
        permanent.change_counters(CounterKind::Stun, 1);
        assert_eq!(game.characteristics(id).pt(), (2, 2));
        let board = game.layer_board();
        game.state.untap(id);
        assert!(!Arc::ptr_eq(&board, &game.layer_board()));
        assert_eq!(game.characteristics(id).pt(), (4, 4));
    }

    #[test]
    fn counter_revision_reuses_unrelated_board_and_evicts_counter_readers() {
        use crate::flow::proposed_event::ProposedDamageTarget;
        use crate::state::ability::{
            Aggregate, CompareOp, ObjectClause, ObjectProperty, ObjectSelector, PlayerSelector,
            TurnCount,
        };

        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", [("Gray Ogre".into(), 40)].into()),
                PlayerConfig::new(
                    "b",
                    [
                        ("Mountain".into(), 36),
                        ("Liliana, Dreadhorde General".into(), 4),
                    ]
                    .into(),
                ),
            ],
            430,
            true,
        );
        game.play().unwrap();
        let attacker = game
            .scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
            .unwrap();
        let walker = game
            .scenario_force_battlefield(PlayerId(1), "Liliana, Dreadhorde General", true)
            .unwrap();
        let attacker_obj = game.permanent_object(attacker).unwrap();
        let walker_obj = game.permanent_object(walker).unwrap();
        assert!(game
            .state
            .change_counters(walker, CounterKind::Loyalty, 4)
            .is_some());
        let starting_loyalty = 4;

        // Damaging a player records life_lost in turn history without evicting
        // an unrelated layer board, while evicting a board that reads life loss.
        let board = game.layer_board();
        assert!(
            game.commit_damage(
                Some(attacker_obj),
                ProposedDamageTarget::Player(PlayerId(1)),
                2,
                true,
            )
            .committed
        );
        assert_eq!(game.state.turn.history[1].life_lost, 2);
        assert!(Arc::ptr_eq(&board, &game.layer_board()));

        let mut life_loss_branch = game.clone();
        grant_pt_static(
            &mut life_loss_branch,
            attacker,
            StaticScope::This,
            Some(Condition::at_least(
                EffectValue::this_turn_count(PlayerSelector::EachOpponent, TurnCount::LifeLost),
                4,
            )),
            2,
        );
        assert_eq!(life_loss_branch.characteristics(attacker).pt(), (2, 2));
        assert!(
            life_loss_branch
                .commit_damage(
                    Some(attacker_obj),
                    ProposedDamageTarget::Player(PlayerId(1)),
                    2,
                    true,
                )
                .committed
        );
        assert_eq!(life_loss_branch.characteristics(attacker).pt(), (4, 4));

        // Damaging a planeswalker sets dealt_damage_this_turn and removes
        // loyalty counters; neither evicts an unrelated layer board.
        let board = game.layer_board();
        assert!(
            game.commit_damage(
                Some(attacker_obj),
                ProposedDamageTarget::Object(walker_obj),
                1,
                true,
            )
            .committed
        );
        assert!(game.state.permanents[walker]
            .as_ref()
            .unwrap()
            .history
            .taken_this_turn());
        assert_eq!(
            game.state.permanents[walker]
                .as_ref()
                .unwrap()
                .counter_count(CounterKind::Loyalty),
            starting_loyalty - 1
        );
        assert!(Arc::ptr_eq(&board, &game.layer_board()));

        // +1/+1, -1/-1, and keyword counters always evict characteristics.
        assert!(game
            .state
            .change_counters(attacker, CounterKind::PlusOnePlusOne, 1)
            .is_some());
        assert!(!Arc::ptr_eq(&board, &game.layer_board()));
        assert_eq!(game.characteristics(attacker).pt(), (3, 3));
        let board = game.layer_board();
        assert!(game
            .state
            .change_counters(attacker, CounterKind::Trample, 1)
            .is_some());
        assert!(!Arc::ptr_eq(&board, &game.layer_board()));
        assert!(game
            .characteristics(attacker)
            .keywords
            .has(Keyword::Trample));

        // Counter-reading statics evict on non-P/T counter writes.
        let mut quest_branch = game.clone();
        grant_pt_static(
            &mut quest_branch,
            attacker,
            StaticScope::This,
            Some(Condition::at_least(
                ObjectSelector::This
                    .property(ObjectProperty::Counters(CounterKind::Quest), Aggregate::Sum),
                1,
            )),
            2,
        );
        assert_eq!(quest_branch.characteristics(attacker).pt(), (3, 3));
        assert!(quest_branch
            .state
            .change_counters(attacker, CounterKind::Quest, 1)
            .is_some());
        assert_eq!(quest_branch.characteristics(attacker).pt(), (5, 5));

        let mut loyalty_branch = game.clone();
        grant_pt_static(
            &mut loyalty_branch,
            attacker,
            StaticScope::This,
            Some(Condition::compare(
                ObjectSelector::each(ObjectClause::permanent(CardPredicate::default())).property(
                    ObjectProperty::Counters(CounterKind::Loyalty),
                    Aggregate::Sum,
                ),
                CompareOp::Ge,
                starting_loyalty - 1,
            )),
            1,
        );
        assert_eq!(loyalty_branch.characteristics(attacker).pt(), (4, 4));
        assert!(loyalty_branch
            .state
            .change_counters(walker, CounterKind::Loyalty, -1)
            .is_some());
        assert_eq!(loyalty_branch.characteristics(attacker).pt(), (3, 3));
    }

    #[test]
    fn council_of_reeds_exemptions_follow_control_and_functioning_sources() {
        use crate::state::card::StateBasedAction::LegendRule;
        let you = PlayerId(0);
        let opponent = PlayerId(1);
        let council = "Council of Reeds";
        let deck = || {
            [
                (council.into(), 8),
                ("Gray Ogre".into(), 8),
                ("Island".into(), 24),
            ]
            .into()
        };
        let mut game = Game::new(
            vec![
                PlayerConfig::new("you", deck()),
                PlayerConfig::new("opponent", deck()),
            ],
            418,
            true,
        );
        let mut put = |who, name| game.scenario_force_battlefield(who, name, true).unwrap();
        let first = put(you, council);
        let ally = put(you, "Gray Ogre");
        let last = put(you, council);
        let enemy = put(opponent, "Gray Ogre");
        let land = put(you, "Island");
        let object = game.permanent_object(ally).unwrap();
        game.state[object].statics.push(StaticAbility::continuous(
            StaticScope::you_control(CardPredicate::creature()),
            None,
            vec![Modification::AddKeywords(Keywords::of(&[Keyword::Flying]))],
        ));
        let check = |game: &Game, ours, theirs| {
            assert_eq!(*game.layer_board(), game.compute_board(None));
            let exempt = |id| game.characteristics(id).exempt_sbas.contains(LegendRule);
            assert_eq!(exempt(ally), ours);
            assert_eq!(exempt(enemy), theirs);
            assert!(!exempt(land));
            assert!(game.characteristics(ally).keywords.has(Keyword::Flying));
            assert!(!game.characteristics(enemy).keywords.has(Keyword::Flying));
        };
        check(&game, true, false);
        let other = game
            .scenario_force_battlefield(opponent, council, true)
            .unwrap();
        check(&game, true, true);
        game.apply_continuous(
            None,
            you,
            [game.affected_permanent(other).unwrap()],
            Modification::Control,
            EffectDuration::Indefinite,
        );
        game.refresh_control();
        check(&game, true, false);
        for source in [first, other, last] {
            game.apply_continuous(
                None,
                you,
                [game.affected_permanent(source).unwrap()],
                Modification::LoseAllAbilities,
                EffectDuration::Indefinite,
            );
            check(&game, source != last, false);
        }
    }

    #[test]
    fn static_matching_scope_preserves_ownership_and_another_when_grants_batch() {
        let you = PlayerId(0);
        let opponent = PlayerId(1);
        let deck = || [("Gray Ogre".into(), 40)].into();
        let mut game = Game::new(
            vec![
                PlayerConfig::new("you", deck()),
                PlayerConfig::new("opponent", deck()),
            ],
            418,
            true,
        );
        game.play().unwrap();
        let mut ogre = |player| {
            game.scenario_force_battlefield(player, "Gray Ogre", true)
                .unwrap()
        };
        let [source, ally, stolen, enemy] = [ogre(you), ogre(you), ogre(opponent), ogre(opponent)];
        game.apply_continuous(
            None,
            you,
            [game.affected_permanent(stolen).unwrap()],
            Modification::Control,
            EffectDuration::Indefinite,
        );

        let owners = StaticScope::matching(
            Whose {
                controlled_by: Actor::You,
                owned_by: Actor::Opponent,
            },
            CardPredicate::creature(),
            false,
        );
        let others = StaticScope::other_you_control(CardPredicate::creature());
        let grant = |scope, keyword| {
            StaticAbility::continuous(
                scope,
                None,
                vec![Modification::AddKeywords(Keywords::of(&[keyword]))],
            )
        };
        let object = game.permanent_object(source).unwrap();
        game.state[object].statics = vec![
            grant(
                StaticScope::you_control(CardPredicate::creature()),
                Keyword::Flying,
            ),
            grant(others.clone(), Keyword::Vigilance),
            grant(owners.clone(), Keyword::Haste),
            StaticAbility::restriction(owners, Restriction::CantBlock),
            StaticAbility::restriction(others, Restriction::CantAttack),
        ];

        for (id, controlled, another, stolen) in [
            (source, true, false, false),
            (ally, true, true, false),
            (stolen, true, true, true),
            (enemy, false, false, false),
        ] {
            let keywords = game.characteristics(id).keywords;
            assert_eq!(keywords.has(Keyword::Flying), controlled);
            assert_eq!(keywords.has(Keyword::Vigilance), another);
            assert_eq!(keywords.has(Keyword::Haste), stolen);
            assert_eq!(game.has_restriction(id, Restriction::CantAttack), another);
            assert_eq!(game.has_restriction(id, Restriction::CantBlock), stolen);
        }
    }

    #[test]
    fn static_source_index_scales_and_checks_command_zone_predicates() {
        use crate::state::{ability::EffectValue, card::CardType};

        let mut game = Game::new(
            vec![
                PlayerConfig::new(
                    "a",
                    [("Gray Ogre".into(), 39), ("Hare Apparent".into(), 1)].into(),
                ),
                PlayerConfig::new("b", [("Mountain".into(), 40)].into()),
            ],
            431,
            true,
        );
        game.play().unwrap();

        // Populate 64 vanilla tokens alongside 1 battlefield anthem and 1 command-zone emblem.
        let mut tokens = Vec::new();
        for _ in 0..64 {
            tokens.push(game.create_token("token.ally", PlayerId(0)).unwrap());
        }
        let hare = game
            .scenario_force_battlefield(PlayerId(0), "Hare Apparent", true)
            .unwrap();
        let anthem = game
            .scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
            .unwrap();
        let anthem_obj = game.permanent_object(anthem).unwrap();
        game.state[anthem_obj].statics = vec![StaticAbility::continuous(
            StaticScope::you_control(CardPredicate::creature()),
            Some(Condition::at_least(
                ObjectSelector::each_you_control(CardPredicate::card_type(CardType::Artifact))
                    .count(),
                1,
            )),
            vec![Modification::ModifyPt {
                power: EffectValue::Fixed(1),
                toughness: EffectValue::Fixed(1),
            }],
        )];
        let emblem = game.create_emblem("emblem.chandra_torch_of_defiance", PlayerId(0));
        // The emblem has no name, so it cannot be its own namesake.
        assert!(game.state[emblem].name.is_empty());
        game.state[emblem].statics = vec![StaticAbility::continuous(
            StaticScope::you_control(CardPredicate::creature()),
            Some(Condition::SourceMatches(CardPredicate::excluding(
                CardPredicate::namesake(),
            ))),
            vec![Modification::ModifyPt {
                power: EffectValue::Fixed(0),
                toughness: EffectValue::Fixed(1),
            }],
        )];

        // The deck-construction ability survives on the Hare. Only the
        // conditional anthem and the emblem function in their current zones.
        assert_eq!(
            game.characteristics(hare).static_abilities,
            [StaticAbility::AnyNumberInDeck]
        );
        let board = game.layer_board();
        assert_eq!(board.static_sources.battlefield[0], vec![anthem]);
        assert!(board.static_sources.battlefield[1].is_empty());
        assert_eq!(board.static_sources.command[0], vec![emblem]);
        assert!(board.static_sources.command[1].is_empty());
        assert_eq!(game.characteristics(tokens[0]).pt(), (1, 2));
        assert_eq!(game.characteristics(tokens[63]).pt(), (1, 2));

        // Adding Artifact type in Layer 4 flips the anthem's condition to true
        // during the same layer rebuild, proving condition-independence.
        let affected_token = game.affected_permanent(tokens[0]).unwrap();
        game.apply_continuous(
            None,
            PlayerId(0),
            [affected_token],
            Modification::AddTypes(vec![CardType::Artifact]),
            EffectDuration::Indefinite,
        );
        assert_eq!(game.characteristics(tokens[0]).pt(), (2, 3));
        assert_eq!(game.characteristics(tokens[63]).pt(), (2, 3));

        // A layer-6 grant makes the Hare a source alongside the anthem.
        grant_pt_static(
            &mut game,
            hare,
            StaticScope::you_control(CardPredicate::creature()),
            None,
            1,
        );
        let board = game.layer_board();
        assert_eq!(board.static_sources.battlefield[0], [hare, anthem]);
        let mut functioning_slots = Vec::new();
        game.for_each_functioning_static(Some(PlayerId(0)), |source, _| {
            if source.permanent == Some(hare) {
                functioning_slots.push(source.index);
            }
        });
        assert_eq!(functioning_slots, [1]);
        assert_eq!(game.characteristics(tokens[63]).pt(), (3, 4));

        // Losing all abilities removes the Hare from the finalized static index.
        let affected_granted = game.affected_permanent(hare).unwrap();
        game.apply_continuous(
            None,
            PlayerId(0),
            [affected_granted],
            Modification::LoseAllAbilities,
            EffectDuration::Indefinite,
        );
        let board = game.layer_board();
        assert_eq!(board.static_sources.battlefield[0], vec![anthem]);
        assert_eq!(game.characteristics(tokens[63]).pt(), (2, 3));

        // Phasing out the anthem removes it from the index (CR 702.26b).
        game.phase_out([anthem]);
        let board = game.layer_board();
        assert!(board.static_sources.battlefield[0].is_empty());
        assert_eq!(game.characteristics(tokens[63]).pt(), (1, 2));
    }

    #[test]
    fn play_routes_evaluates_conditional_grant_outside_layer_borrow() {
        use crate::{
            flow::cast_permission::{PlayGrant, PlayRoute},
            state::ability::{Aggregate, CompareOp, ObjectProperty, ObjectSelector},
        };
        let deck = [("Gray Ogre".into(), 40)].into();
        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", deck),
                PlayerConfig::new("b", [("Mountain".into(), 40)].into()),
            ],
            244,
            true,
        );
        game.play().unwrap();
        let player = PlayerId(0);
        game.scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        let card = game
            .state
            .zone_cards(ZoneType::Hand, player)
            .next()
            .expect("opening hand card");
        let object = game.state.object_of(card);
        let object = game.move_object(object, ZoneType::Exile);
        game.state.cast_permissions.grant(PlayGrant::new(
            object,
            player,
            PlayDuration::ThisTurn,
            PlayTerms {
                condition: Some(Condition::compare(
                    ObjectSelector::each_you_control(CardPredicate::creature())
                        .property(ObjectProperty::Power, Aggregate::Sum),
                    CompareOp::Ge,
                    2,
                )),
                ..PlayTerms::default()
            },
        ));
        let board = game.layer_board();
        let mut casts = game.permitted_priority_casts(
            player,
            object,
            crate::state::card::SpellProfile::Front,
            &board.play_rules[player.0],
            game.cant_play_from_hand_on(&board, player),
            game.issued_grants(object),
        );
        assert!(matches!(
            casts.next().and_then(|(cast, _)| cast.route),
            Some(PlayRoute::Grant(_))
        ));
    }

    #[test]
    fn fixed_entry_choice_mana_resolves_in_layers_without_finalization_clone() {
        use crate::state::{mana::Color, permanent::ValueChoice};
        let deck = [
            ("Secluded Courtyard".into(), 4),
            ("Heraldic Banner".into(), 4),
            ("Uncharted Haven".into(), 4),
            ("Mountain".into(), 28),
        ]
        .into();
        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", deck),
                PlayerConfig::new("b", [("Mountain".into(), 40)].into()),
            ],
            431,
            true,
        );
        game.keep_opening_hands();
        let courtyard = game
            .scenario_force_battlefield(PlayerId(0), "Secluded Courtyard", true)
            .unwrap();
        let banner = game
            .scenario_force_battlefield(PlayerId(0), "Heraldic Banner", true)
            .unwrap();
        let haven = game
            .scenario_force_battlefield(PlayerId(0), "Uncharted Haven", true)
            .unwrap();
        game.state.permanents[courtyard].as_mut().unwrap().chosen =
            Some(Arc::new(ValueChoice::CreatureType("Cat".into())));
        game.state.permanents[banner].as_mut().unwrap().chosen =
            Some(Arc::new(ValueChoice::Color(Color::Green)));
        game.state.permanents[haven].as_mut().unwrap().chosen =
            Some(Arc::new(ValueChoice::Color(Color::Blue)));

        let board = game.layer_board();
        assert!(!board.dynamic_activations);
        for id in [courtyard, banner, haven] {
            let raw = game.layer_view(id);
            let final_view = game.characteristics(id);
            assert!(Arc::ptr_eq(&raw, &final_view));
            assert!(!final_view.has_dynamic_activations());
        }
        assert_eq!(
            game.characteristics(banner).activated_abilities[0].mana_choices(),
            Some(vec![Mana::parse("G")])
        );
        assert_eq!(
            game.characteristics(haven).activated_abilities[0].mana_choices(),
            Some(vec![Mana::parse("U")])
        );
        assert_eq!(
            game.characteristics(courtyard).activated_abilities[0]
                .mana_choices()
                .unwrap()
                .len(),
            5
        );

        // Pool and tap revisions preserve the shared Arc view without cloning.
        let banner_before = game.characteristics(banner);
        *game.state.mana_pool_mut(PlayerId(0)) = Mana::parse("R").into();
        game.state.tap(haven);
        assert!(Arc::ptr_eq(&banner_before, &game.characteristics(banner)));

        // Updating `chosen` invalidates the retained `SourceSeed` cleanly.
        game.state.permanents[banner].as_mut().unwrap().chosen =
            Some(Arc::new(ValueChoice::Color(Color::White)));
        assert_eq!(
            game.characteristics(banner).activated_abilities[0].mana_choices(),
            Some(vec![Mana::parse("W")])
        );
    }

    #[test]
    fn compound_conditions_read_the_announced_costs_of_a_spell_being_priced() {
        use crate::state::{
            card::AdditionalCost,
            stack_object::{AdditionalCostKind, AnnouncedCosts},
        };
        let mut game = opening_game();
        let seat = PlayerId(0);
        let source = game.prepare_token("token.soldier", seat, None).unwrap();
        let mut bargained = AnnouncedCosts::NONE;
        bargained.record_additional(0, &AdditionalCost::Bargain, 1);
        let paid = Condition::AdditionalCostPaid(AdditionalCostKind::Bargain);
        let ask = |condition: &Condition, announced: &AnnouncedCosts| {
            game.check_source_condition_announced(condition, seat, source, Some(announced))
        };
        for (alias, kind, cost) in [
            (
                Condition::GiftPromised,
                AdditionalCostKind::Gift,
                AdditionalCost::Gift(crate::state::card::GiftKind::Card),
            ),
            (
                Condition::OffspringPaid,
                AdditionalCostKind::Offspring,
                AdditionalCost::Offspring(PaymentCost::Life(1)),
            ),
        ] {
            let mut announced = AnnouncedCosts::NONE;
            announced.record_additional(0, &cost, 1);
            for condition in [alias, Condition::AdditionalCostPaid(kind)] {
                assert!(ask(&condition, &announced));
                assert!(!ask(&condition, &bargained));
            }
        }
        let all = Condition::AllOf(vec![paid.clone(), Condition::Always]);
        let any = Condition::AnyOf(vec![
            Condition::Not(Box::new(Condition::Always)),
            paid.clone(),
        ]);
        let not = Condition::Not(Box::new(paid));
        assert!(ask(&all, &bargained) && ask(&any, &bargained) && !ask(&not, &bargained));
        let none = AnnouncedCosts::NONE;
        assert!(!ask(&all, &none) && !ask(&any, &none) && ask(&not, &none));
    }
}
