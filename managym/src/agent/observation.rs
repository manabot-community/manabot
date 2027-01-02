mod permanent;
pub use permanent::{CharacteristicsData, PermanentData};

use crate::cards::names::NameOption;
use crate::fast_hash::FastHashMap;
use crate::flow::decision::SelectionOrigin;
use crate::permanent_details::visible_activations;
use crate::state::card::SpellProfile;
use crate::state::card::{Keyword, Keywords};
use crate::state::permission::{LeaveStack, PlayKeyword};
use crate::{
    agent::ability_description::{activated_ability_description, TriggerDescriptions},
    agent::action::{Action, ActionSpaceKind, ActionType, AgentError},
    cards::content_pack::default_content_pack,
    flow::{
        cast_permission::PlayRoute,
        decision::Decision,
        event::{EventEntity, EventSubject, GameEvent},
        game::Game,
        statics::{Characteristics, LibraryTopAccess},
        trigger::PendingTrigger,
        turn::{PhaseKind, PlayerTurnHistory, StepKind},
        view::View,
    },
    state::{
        ability::{AbilityKey, AbilitySet, DayNight, HistoryTurn, PaymentCost, TurnCount},
        card::{
            ActivatedAbilityDefinition, CardDefId, CardType, CardTypes, DamageSource,
            DamageTransform, ReplacementEffect, Restriction,
        },
        effect::{
            Affected, ContinuousEffect, CopyEffect, CopyException, MaxHandSize, Modification,
        },
        game_object::{
            AttachmentTarget, ObjectId, PermanentId, PlayerId, PublicId, Target, Timestamp,
        },
        mana::{Color, Mana, ManaCost, ManaRestriction, SpendPredicates},
        permanent::{ActivationLimits, CounterKind, Permanent, ValueChoice},
        predicate::GraveyardArrival,
        stack_object::StackObject,
        zone::ZoneType,
    },
};
use smallvec::{smallvec, SmallVec};
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, LazyLock};

use crate::state::player::is_zero_speed;

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnData {
    #[serde(default)]
    pub creature_died_this_turn: bool,
    /// Day, night, or neither (CR 732.1).
    #[serde(default, deserialize_with = "super::observation_json::day_night")]
    pub day_night: Option<DayNight>,
    pub turn_number: u32,
    #[serde(deserialize_with = "super::observation_json::phase")]
    pub phase: PhaseKind,
    #[serde(deserialize_with = "super::observation_json::step")]
    pub step: StepKind,
    pub active_player_id: i32,
    pub agent_player_id: i32,
    #[serde(default)]
    pub last_turn_player_id: Option<i32>,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
pub struct CompanionView {
    pub definition_id: u32,
    pub available: bool,
}

/// CR 106.4 and 106.13: floating mana by visible producer.
#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[cfg_attr(feature = "python", pyo3::pyclass(get_all, frozen))]
#[serde(deny_unknown_fields)]
pub struct PooledManaSource {
    pub source: crate::decision_view::VisibleReference,
    pub mana: [i32; 6],
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerData {
    /// CR 103.2b: the revealed definition and whether it is still outside the game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub companion: Option<CompanionView>,
    pub player_index: i32,
    pub id: i32,
    pub is_agent: bool,
    pub is_active: bool,
    pub life: i32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub counters: BTreeMap<String, i32>,
    pub zone_counts: [i32; 7],
    /// Lesson cards in this player's graveyard.
    pub graveyard_lessons: i32,
    /// Total until-end-of-combat mana in this player's pool (firebending).
    pub combat_mana: i32,
    /// Public pooled mana by W/U/B/R/G/C; restricted mana remains separate.
    pub mana: [i32; 6],
    /// Spend-restricted mana by color, whatever its restriction (CR 106.6).
    /// The name predates restrictions other than Herbalist's Lesson-only mana;
    /// `restricted_mana` and `pooled_mana_classes` split this total by
    /// restriction.
    pub lesson_mana: [i32; 6],
    /// Restriction classes with dedicated fields in the viewer schema.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restricted_mana: Vec<RestrictedManaData>,
    /// Classes with a spend effect, non-step expiry or other restriction.
    /// Totals include these amounts in `lesson_mana` for restricted mana
    /// and `mana` otherwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pooled_mana_classes: Vec<PooledManaClassData>,
    /// CR 106.4 and 106.13: source amounts already included in the pool totals.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pooled_mana_sources: Vec<PooledManaSource>,
    /// While set, this player can cast spells only from their hand until the
    /// named player's next turn begins (Avatar's Wrath). It overrides every
    /// card's `cast_permission`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hand_only_until: Option<i32>,
    /// Public permanent incarnation and permanent type already played this turn.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spent_graveyard_types: Vec<(u32, crate::state::card::CardType)>,
    /// Each source that dealt this player combat damage this turn, as it was
    /// then: its shown definition's registry key (none face down) and
    /// whether it was legendary (CR 510.2, 608.2h).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub combat_damage_sources: Vec<(Option<i32>, bool)>,
    /// Damage this player's sources dealt this turn, summed by whether it was
    /// combat damage and the source's color bits when it dealt it
    /// (`(combat, colors, amount)`, CR 120.2, 608.2h). Present only while a
    /// card in the game reads it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub damage_dealt_this_turn: Vec<(bool, u8, u32)>,
    /// Distinct sources that dealt damage this turn (CR 120.2, 608.2h);
    /// present only while a card in the game reads it.
    #[serde(default, skip_serializing_if = "managym_state::is_zero")]
    pub damage_sources_this_turn: u32,
    /// No maximum hand size for the rest of the game (Spirit Water Revival).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_maximum_hand_size: bool,
    /// The enduring story designation (CR 702.195a), held for the rest of
    /// the game.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub enduring_story: bool,
    /// The city's blessing designation (CR 702.131b), held for the rest of
    /// the game.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub citys_blessing: bool,
    /// The monarch designation (CR 726.1).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub monarch: bool,
    /// Speed (CR 702.179): `0` is no speed, otherwise `1..=4`.
    #[serde(default, skip_serializing_if = "is_zero_speed")]
    pub speed: u8,
    #[serde(default, skip_serializing_if = "managym_state::is_zero")]
    pub ring_temptations: u32,
    /// CR 309.7 / 701.49: the dungeon this player's venture marker is in and
    /// its room index (`DungeonId` ordinal, room index in that dungeon).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub venture_marker: Option<(u8, u8)>,
    /// CR 309.7: bit per `DungeonId` ordinal this player has completed.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub completed_dungeons: u8,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hexproof: bool,
    pub known_hand: BTreeMap<u32, u32>,
    /// Exact definitions at zero-based library positions, counted from top.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub known_library: BTreeMap<u32, u32>,
    /// Decklist counts by definition id, present when the viewer knows this
    /// player's decklist: always its own, and an opponent's open decklist
    /// (`DecklistDisclosure`). `None` means hidden; `Some` of an empty map
    /// means known and empty.
    ///
    /// The initial main deck.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main_counts: Option<BTreeMap<u32, u32>>,
    /// Owned catalog cards whose location the viewer does not know: the library less
    /// exact known positions, plus an opponent's hand less `known_hand` and
    /// face-down foretold exile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unseen_counts: Option<BTreeMap<u32, u32>>,
    /// The initial sideboard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sideboard_counts: Option<BTreeMap<u32, u32>>,
    /// Sideboard copies still outside the game, in no zone. Learn retrieval
    /// lowers it; it counts copies Learn cannot fetch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_sideboard_counts: Option<BTreeMap<u32, u32>>,
    /// Unspent red mana stays until end of turn (The Last Agni Kai).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keeps_red_mana: bool,
    /// What this player has done this turn (public: every event in it was).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub turn_history: PlayerTurnHistory,
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub noncombat_damage_taken_last_turn: u32,
    /// Spells this player cast this turn.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub spells_cast: u32,
    /// Spells this player cast this turn from their hand (CR 601.2a); zero unless a
    /// card in the game reads it.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub spells_cast_from_hand: u32,
    /// Spells this player cast during the preceding turn.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub spells_cast_last_turn: u32,
    /// Extra turns this player will take after this one (CR 500.7).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub extra_turns: u32,
    /// Extra turns this player has begun this game (CR 500.7).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub extra_turns_begun: u32,
    /// Whether this player has cast a spell in an earlier turn of the game.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cast_in_earlier_turn: bool,
    /// Spell names this player has cast this game, a name cast twice or more listed twice (CR 601.2i).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names_cast: Vec<String>,
    /// Additional combat phases still to come this turn, on the active
    /// player's row (CR 500.8).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub additional_combats: u32,
    /// Additional upkeep steps still to come this turn, on the active player's
    /// row (CR 500.9–10).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub additional_upkeep_steps: u32,
    /// Additional end steps still to come this turn, on the active player's
    /// row (CR 500.9).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub additional_end_steps: u32,
    /// Continuous effects on this player, in timestamp order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<ContinuousEffectData>,
}

/// Mana that may be spent only on the named purposes (CR 106.6): spells with
/// one of `spells`' subtypes, or abilities of sources with one of
/// `abilities`' subtypes; or, with `except_nonartifact_spells`, on anything
/// but casting a nonartifact spell (Powerstone). Amounts are W/U/B/R/G/C.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestrictedManaData {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spells: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub abilities: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub except_nonartifact_spells: bool,
    pub mana: [i32; 6],
}

pub(crate) fn default_mana_expiry() -> String {
    crate::state::mana::ManaExpiry::Step.as_str().into()
}

pub(crate) fn is_step_mana_expiry(expiry: &str) -> bool {
    expiry.is_empty() || expiry == crate::state::mana::ManaExpiry::Step.as_str()
}

/// Pooled mana of one class with a spend effect or non-step expiry. `program`
/// is the class and its amounts (W/U/B/R/G/C) in the learning-token vocabulary,
/// the same serialization the producing card's definition uses.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PooledManaClassData {
    #[serde(default)]
    pub combat: bool,
    #[serde(
        default = "default_mana_expiry",
        skip_serializing_if = "is_step_mana_expiry"
    )]
    pub expiry: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restriction: Option<String>,
    /// "a +1/+1 counter on a non-Human creature spell it casts".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<String>,
    pub mana: [i32; 6],
    pub program: Vec<(u16, i32)>,
}

impl RestrictedManaData {
    /// Preserve the viewer JSON split between restricted_mana and pooled_mana_classes.
    pub(super) fn supports(restriction: &ManaRestriction) -> bool {
        static CLASSES: LazyLock<[ManaRestriction; 4]> = LazyLock::new(|| {
            [
                ManaRestriction::spell(["Lesson"]),
                ManaRestriction::spell(["Lesson", "Shrine"]),
                ManaRestriction::only(["Ally"], ["Ally"]),
                ManaRestriction::ExceptNonartifactSpells,
            ]
        });
        CLASSES.contains(restriction)
    }

    /// The complete restriction: every subtype it names, of any vocabulary.
    fn new(restriction: &ManaRestriction, amounts: [u8; 6]) -> Self {
        Self {
            spells: restriction.spell_subtypes().map(String::from).collect(),
            abilities: restriction.source_subtypes().map(String::from).collect(),
            except_nonartifact_spells: *restriction == ManaRestriction::ExceptNonartifactSpells,
            mana: amounts.map(i32::from),
        }
    }

    /// The restriction this projects. Subtype order and repeats do not matter.
    pub fn restriction(&self) -> ManaRestriction {
        if self.except_nonartifact_spells {
            return ManaRestriction::ExceptNonartifactSpells;
        }
        ManaRestriction::Only(SpendPredicates::from_subtypes(
            self.spells.iter().map(String::as_str),
            self.abilities.iter().map(String::as_str),
        ))
    }

    /// Whether this mana may pay for a spell or an ability source with `subtype`.
    pub fn admits(&self, subtype: &str) -> bool {
        self.spells
            .iter()
            .chain(&self.abilities)
            .any(|name| name == subtype)
    }
}

/// A permission to play this card in its current zone. The
/// terms describe when it may be used; a pending offer to cast the card
/// exists only while they are all met and the player is not hand-only.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CastPermissionData {
    /// The player who may play the card.
    pub player_id: i32,
    /// The cost of casting it under this permission, with any-type mana
    /// already counted as generic; absent for a land, which is played.
    #[serde(
        default,
        deserialize_with = "super::observation_json::optional_mana_cost"
    )]
    pub cost: Option<ManaCost>,
    /// Ends in this turn's cleanup step.
    #[serde(default)]
    pub this_turn: bool,
    /// Ends in the cleanup step of the permitted player's next turn.
    #[serde(default)]
    pub through_next_turn: bool,
    /// Usable only during the permitted player's turn.
    #[serde(default)]
    pub own_turn_only: bool,
    /// Usable only on a turn numbered after this one.
    #[serde(default)]
    pub after_turn: Option<u32>,
    /// Entitlement follows the current controller of the source.
    #[serde(default)]
    pub follows_source_controller: bool,
    #[serde(default)]
    pub flashback: bool,
    #[serde(default)]
    pub harmonize: bool,
    /// Permanent sustaining this permission.
    #[serde(default)]
    pub source_permanent_id: Option<i32>,
    #[serde(default)]
    pub flash: bool,
    #[serde(default)]
    pub any_mana: bool,
    /// CR 609.4: mana may be spent as though it were mana of any color.
    #[serde(default)]
    pub any_color: bool,
    /// The cost's generic may be paid by waterbending.
    #[serde(default)]
    pub waterbend: bool,
    /// Foretold: face down, so only its owner sees the card or this permission.
    #[serde(default)]
    pub foretold: bool,
    /// Exiled face up and plotted (CR 702.170).
    #[serde(default)]
    pub plotted: bool,
    #[serde(default)]
    pub on_adventure: bool,
    /// CR 716.3a: it may be cast only as an Adventure.
    #[serde(default)]
    pub adventure_only: bool,
    /// This exact exiled copy stays prepared while linked to its source.
    #[serde(default)]
    pub prepared: bool,
    /// Its card lies face down in exile without Foretell (CR 406.3).
    #[serde(default)]
    pub face_down: bool,
    /// "You may play": a land face may be played. Otherwise only spells are cast.
    #[serde(default)]
    pub play_lands: bool,
    /// "Pay life equal to its mana value rather than pay its mana cost."
    #[serde(default)]
    pub pay_life: bool,
    /// This turn the permitted player put a lore counter on the permanent that granted it.
    #[serde(default)]
    pub put_lore_counter_on_source: bool,
    /// Ends as the permitted player's next end step begins.
    #[serde(default)]
    pub until_your_next_end_step: bool,
    /// Ends as this player's next turn begins (CR 502.1): the effect's
    /// controller, who need not be the permitted player.
    #[serde(default)]
    pub until_next_turn_of: Option<i32>,
    /// Playing a card through this grant ends the rest of the group one
    /// instruction issued ("you may play one of them").
    #[serde(default)]
    pub one_of: bool,
    /// Plays its group still allows when more than one ("up to two of
    /// them"); `one_of` states the last play.
    #[serde(default)]
    pub group_plays: Option<u8>,
    /// What must hold for the player to use it ("you control a Wizard").
    #[serde(default)]
    pub condition: Option<String>,
    /// Added to the cost of a spell cast with it; `cost` does not include it.
    #[serde(
        default,
        deserialize_with = "super::observation_json::optional_mana_cost"
    )]
    pub cost_increase: Option<ManaCost>,
    /// A land played with it enters tapped.
    #[serde(default)]
    pub lands_enter_tapped: bool,
    /// Its card was exiled by warp (CR 702.185b).
    #[serde(default)]
    pub warped: bool,
}

#[derive(Default, Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardTypeData {
    pub is_castable: bool,
    pub is_permanent: bool,
    pub is_non_land_permanent: bool,
    pub is_non_creature_permanent: bool,
    pub is_spell: bool,
    pub is_creature: bool,
    pub is_land: bool,
    pub is_planeswalker: bool,
    pub is_enchantment: bool,
    pub is_artifact: bool,
    pub is_kindred: bool,
    pub is_battle: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_conspiracy: bool,
}

impl CardTypeData {
    pub fn from_types(types: &CardTypes) -> Self {
        // Read the set once; the derived flags combine these same memberships.
        let mut data = Self {
            is_castable: false,
            is_permanent: false,
            is_non_land_permanent: false,
            is_non_creature_permanent: false,
            is_spell: false,
            is_creature: false,
            is_land: false,
            is_planeswalker: false,
            is_enchantment: false,
            is_artifact: false,
            is_kindred: false,
            is_battle: false,
            is_conspiracy: false,
        };
        for kind in &types.types {
            match kind {
                CardType::Creature => data.is_creature = true,
                CardType::Instant | CardType::Sorcery => data.is_spell = true,
                CardType::Planeswalker => data.is_planeswalker = true,
                CardType::Land => data.is_land = true,
                CardType::Enchantment => data.is_enchantment = true,
                CardType::Artifact => data.is_artifact = true,
                CardType::Kindred => data.is_kindred = true,
                CardType::Battle => data.is_battle = true,
                CardType::Conspiracy => data.is_conspiracy = true,
            }
        }
        data.is_castable = types.is_castable();
        data.is_permanent = data.is_creature
            || data.is_land
            || data.is_planeswalker
            || data.is_enchantment
            || data.is_artifact
            || data.is_battle;
        data.is_non_land_permanent = data.is_permanent && !data.is_land;
        data.is_non_creature_permanent = data.is_permanent && !data.is_creature;
        data
    }
}

/// A visible card outside the battlefield and stack. Historical card-list
/// records are normalized at the JSON boundary.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(from = "super::observation_json::WireCardData")]
pub struct CardData {
    pub characteristics: CharacteristicsData,
    pub zone: ZoneType,
    pub owner_id: i32,
    pub id: i32,
    pub registry_key: i32,
    /// Set for an object that is no card: a token or a copy of a spell.
    pub is_token: bool,
    /// Face down in exile or the command zone and visible to this viewer.
    pub face_down: bool,
    /// The permission to play this card from its current zone, when it has one.
    pub cast_permissions: Vec<CastPermissionData>,
    /// The value of X announced for this spell on the stack (CR 107.3),
    /// when its mana cost has X.
    pub x: Option<i32>,
    /// One-based depth from the top, or zero when order is irrelevant.
    pub graveyard_rank: i32,
    /// A graveyard card that was put there from the battlefield this turn
    /// (`TurnState::graveyard_arrivals`); policy input v10.
    pub from_battlefield_this_turn: bool,
    /// A graveyard card that was put there from any zone this turn
    /// (`TurnState::graveyard_arrivals`).
    pub put_into_graveyard_this_turn: bool,
    /// A graveyard card discarded there this turn (`TurnState::graveyard_arrivals`).
    pub discarded_this_turn: bool,
    /// A recorded draw still in hand this turn, visible to viewers who share the owner's information.
    /// Open decklists record draws only when a card in the roster reads draw history.
    pub drawn_this_turn: bool,
    /// Counters on it off the battlefield ("with a stash counter on it"),
    /// by `CounterKind` name.
    pub counters: BTreeMap<String, i32>,
    /// The creature type an emblem was created with (CR 114.1).
    pub chosen_creature_type: Option<String>,
    /// Choice bound to a visible command-zone object (CR 114.1, 702.106a).
    pub chosen: Option<ValueChoice>,
    /// Effective colors when a global effect adds one (Painter's Servant,
    /// CR 613.1e); the printed colors stand otherwise.
    pub colors: Option<Vec<String>>,
    pub color_sources: Vec<String>,
}

/// A visible outside-game copy, owned by the viewer or revealed for a choice.
/// The candidate binds action focus without assigning a game zone.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SideboardCardData {
    pub candidate_id: i32,
    pub owner_id: i32,
    pub registry_key: i32,
    pub name: String,
    pub text_box: Arc<str>,
}

/// A keyword set as observations carry it. JSON is an object keyed by
/// [`Keyword::name`]: the evergreen keywords are always present and required,
/// the rest appear only when held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeywordData(pub Keywords);

/// Number of evergreen keyword columns in each policy keyword block: the
/// first entries of [`Keyword::ALL`].
pub const KEYWORD_COUNT: usize = 14;

impl KeywordData {
    pub fn from_keywords(keywords: &Keywords) -> Self {
        Self(*keywords)
    }

    pub fn has(self, keyword: Keyword) -> bool {
        self.0.has(keyword)
    }

    /// Evergreen flags in policy column order.
    pub fn flags(&self) -> [bool; KEYWORD_COUNT] {
        std::array::from_fn(|column| self.0.has(Keyword::ALL[column]))
    }
}

impl serde::Serialize for KeywordData {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        for (index, keyword) in Keyword::ALL.into_iter().enumerate() {
            let held = self.0.has(keyword);
            if index < KEYWORD_COUNT || held {
                map.serialize_entry(keyword.name(), &held)?;
            }
        }
        map.end()
    }
}

impl<'de> serde::Deserialize<'de> for KeywordData {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = KeywordData;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a map of keyword names to flags")
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<KeywordData, A::Error> {
                let mut keywords = Keywords::default();
                let mut seen = Keywords::default();
                while let Some(name) = map.next_key::<String>()? {
                    let keyword = Keyword::named(&name)
                        .ok_or_else(|| serde::de::Error::unknown_field(&name, Keyword::NAMES))?;
                    if seen.has(keyword) {
                        return Err(serde::de::Error::duplicate_field(keyword.name()));
                    }
                    seen.insert(keyword);
                    if map.next_value::<bool>()? {
                        keywords.insert(keyword);
                    }
                }
                if let Some(missing) = Keyword::ALL[..KEYWORD_COUNT]
                    .iter()
                    .find(|keyword| !seen.has(**keyword))
                {
                    return Err(serde::de::Error::missing_field(missing.name()));
                }
                Ok(KeywordData(keywords))
            }
        }
        deserializer.deserialize_map(Visitor)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum StackObjectKindData {
    Spell = 0,
    ActivatedAbility = 1,
    TriggeredAbility = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum StackTargetKindData {
    Player = 0,
    Permanent = 1,
    StackObject = 2,
    Card = 3,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StackTargetData {
    #[serde(deserialize_with = "super::observation_json::stack_target")]
    pub kind: StackTargetKindData,
    pub player_id: Option<i32>,
    pub permanent_id: Option<i32>,
    pub stack_object_id: Option<i32>,
    pub card_id: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(from = "super::observation_json::WireStackObjectData")]
pub struct StackObjectData {
    /// Seats dealt combat damage this turn by the activated ability’s exact source.
    pub combat_damage_to_players: Vec<usize>,
    /// Effective power read by a pending source-power damage instruction.
    pub source_power: Option<i32>,
    /// The amount a pending activation reads from the objects that paid its
    /// cost, using live characteristics or their last known information.
    pub paid_amount: Option<i32>,
    pub mana_spent: u16,
    pub ability_resolutions: u32,
    /// Derived ability text; absent on spells and historical observations.
    pub description: Option<String>,
    pub stack_object_id: i32,
    pub kind: StackObjectKindData,
    pub controller_id: i32,
    pub source_card_registry_key: i32,
    pub source_permanent_id: Option<i32>,
    pub chosen_mode: Option<usize>,
    pub ability_index: Option<i32>,
    pub targets: Vec<StackTargetData>,
    /// The announced value of X (CR 107.3); omitted when zero.
    pub x: i32,
    /// Keywords a static grants this spell while on the stack (a Lesson's
    /// lifelink); absent when none.
    pub granted_keywords: Option<KeywordData>,
    /// Whether a spell's kicker cost was paid (CR 702.33).
    pub kicked: bool,
    /// The cast keyword or `AlternativeCost` for a marked printed alternative.
    pub cast_with: Option<String>,
    /// Printed Phyrexian symbols paid with life for Compleated (CR 702.150a).
    pub phyrexian_paid_with_life: u8,
    /// Appended spell text in resolution order, including duplicate names.
    pub spliced_cards: Vec<String>,
    /// The player or permanent a Sneak spell will enter attacking (CR 702.190b),
    /// in the shared object-reference space; absent for every other spell.
    pub sneak_defender: Option<i32>,
    /// The opponent promised the gift as this spell was cast (CR 702.174a);
    /// kept on copies so they stay distinguishable from the original.
    pub gift_recipient: Option<i32>,
    /// A prepare spell, including copies of a prepare spell.
    pub from_prepared: bool,
    #[serde(default)]
    pub buyback: bool,
    /// Evidence was collected as an additional cost (CR 701.59a).
    #[serde(default)]
    pub evidence_collected: bool,
    /// The "as you cast this spell" condition held as the spell was cast (CR 601.2i).
    #[serde(default)]
    pub cast_condition_met: bool,
    /// This spell used its own flash permission (CR 603.7a).
    #[serde(default)]
    pub flash_cleanup_sacrifice: bool,
    /// A spell cast with flashback, exiled when it leaves the stack
    /// (CR 702.34a); its stack copies are not.
    pub flashback: bool,
    /// The creature type chosen as the spell was cast (CR 601.2b): Celestial
    /// Reunion's "choose a creature type and behold".
    #[serde(default)]
    pub chosen_creature_type: Option<String>,
    /// Effective colors when a global effect adds one (CR 613.1e).
    #[serde(default)]
    pub colors: Option<Vec<String>>,
    #[serde(default)]
    pub color_sources: Vec<String>,
    /// A spell owns identity and characteristics; abilities do not.
    #[serde(default)]
    pub spell: Option<SpellData>,
    /// Text and Academy read a nonzero count as Multikicker if kicked, Squad otherwise.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub additional_cost_count: u8,
}

/// The live code of a printed spell profile. Offers and announcement frames
/// share these codes, so new profiles append to the vocabulary.
pub fn spell_profile_code(profile: SpellProfile) -> u8 {
    match profile {
        SpellProfile::Front => 0,
        SpellProfile::Adventure => 1,
        SpellProfile::Omen => 2,
        SpellProfile::BackFace => 3,
        SpellProfile::Swapped(_) => 4,
        SpellProfile::FaceDown => 5,
        SpellProfile::SplitRight => 6,
        SpellProfile::SplitLeft => 7,
        SpellProfile::Prototype => 8,
        SpellProfile::SplitFused => 9,
    }
}

impl StackObjectData {
    pub fn effective_mana_value(&self) -> Option<u8> {
        self.spell.as_ref().map(|spell| spell.effective_mana_value)
    }

    /// Update a detached observation's X and any mana value derived from its face cost.
    pub fn set_x(&mut self, x: i32) {
        if let Some(spell) = &mut self.spell {
            // Detached Python views can edit X. Keep a rules value that
            // came from a different cost, such as a disturbed Aura's front.
            if spell.effective_mana_value == SpellData::face_mana_value(&spell.mana_cost, self.x) {
                spell.effective_mana_value = SpellData::face_mana_value(&spell.mana_cost, x);
            }
        }
        self.x = x;
    }
}

/// One continuous effect affecting a player or permanent, as its holder's
/// `effects` list shows it: a `state::effect` record from a resolved spell or
/// ability, or a player's protection from a functioning static. All are public.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContinuousEffectData {
    /// Complete grant/type/color payload in the learning catalog vocabulary.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub program: Vec<(u16, i32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The `Modification` variant (`ModifyPt`, `AddKeywords`, ...).
    pub modification: String,
    /// P/T amounts: the change for `ModifyPt`, the base for `SetBasePt`
    /// (absent when that base is left alone).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toughness: Option<i32>,
    /// Firebending N.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<i32>,
    /// Keywords gained (field names, `first_strike`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    /// Subtypes gained.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subtypes: Vec<String>,
    /// The mana color kept (`Red`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// The `EffectDuration` variant (`EndOfTurn`, `Indefinite`,
    /// `WhileYouControlSource`, `UntilYourNextTurn`, ...).
    pub duration: String,
    /// Definition of the spell or ability's source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_registry_key: Option<i32>,
    /// The source's printed name: public, since the spell or ability resolved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_name: Option<String>,
    /// Timestamp order (CR 613.7); larger is later, comparable across
    /// records and permanents in one observation.
    pub timestamp: i32,
}

/// The copy effect that made a permanent a copy (CR 707.2). The
/// permanent's definition is already the copiable values it produced.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyData {
    /// The printed definition at the root of the copy chain.
    pub registry_key: i32,
    pub name: String,
    /// Exceptions that are part of its copiable values (CR 707.9b), in the
    /// order they applied: modifications with the copied definition as
    /// source, the copy's acquisition timestamp and an `Indefinite` duration.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exceptions: Vec<ContinuousEffectData>,
}

impl CopyData {
    fn new(copy: &CopyEffect, timestamp: i32) -> Self {
        let source = copy.of.catalog_id();
        let mut exceptions: Vec<ContinuousEffectData> = Vec::with_capacity(copy.exceptions.len());
        // Inherited grants can repeat between other exceptions. All rows in
        // this copy have the same provenance, so reuse only within this copy.
        let mut last_trigger: Option<(_, usize)> = None;
        for exception in &copy.exceptions {
            let record =
                |name| ContinuousEffectData::record(name, "Indefinite".into(), source, timestamp);
            let row = match exception {
                CopyException::AddSubtypes(types) => ContinuousEffectData {
                    subtypes: types.iter().map(ToString::to_string).collect(),
                    ..record("AddSubtypes")
                },
                CopyException::GrantTriggered(ability) => {
                    if let Some((previous, index)) = last_trigger {
                        if previous == ability {
                            exceptions.push(exceptions[index].clone());
                            continue;
                        }
                    }
                    last_trigger = Some((ability, exceptions.len()));
                    // CopyException serializes in the Modification vocabulary.
                    ContinuousEffectData {
                        program: crate::cards::tokens::rules_tokens(
                            exception,
                            default_content_pack(),
                        )
                        .expect("registered rules payload"),
                        description: Some(super::ability_description::granted_trigger_description(
                            "This", "gains", ability, "",
                        )),
                        ..record("GrantTriggered")
                    }
                }
                _ => ContinuousEffectData::of_modification(
                    &exception.modification(),
                    &crate::state::ability::ObjectSelector::This,
                    "Indefinite".into(),
                    source,
                    timestamp,
                ),
            };
            exceptions.push(row);
        }
        Self {
            registry_key: copy.of.0 as i32,
            name: default_content_pack()
                .definition(copy.of)
                .map(|definition| definition.name.to_string())
                .unwrap_or_default(),
            exceptions,
        }
    }
}

/// Every name `ContinuousEffectData::modification` takes, as the fact and
/// shared-effect encoders hash it (`Modification::{name}`). Debug builds check
/// each written name against this list.
pub const MODIFICATION_NAMES: [&str; 131] = [
    "SetCreatureTypes",
    "AddTypes",
    "RemoveTypes",
    "SetTypes",
    "SetColors",
    "AddColors",
    "GrantActivated",
    "GrantTriggered",
    "GrantStatic",
    "SwitchPt",
    "LoseNonManaAbilities",
    "AddSubtypes",
    "BecomeCreature",
    "Nonlegendary",
    "NoManaCost",
    "GrantEmbalm",
    "AddChosenCreatureType",
    "SetBasicLandType",
    "SetChosenBasicLandType",
    "AddKeywords",
    "LoseAllAbilities",
    "Firebending",
    "SetBasePt",
    "ModifyPt",
    "CantBeBlocked",
    "CantBlock",
    "DoesntUntap",
    "CantActivateAbilities",
    "MustBeBlockedByAllAble",
    "LoseKeywords",
    "ExileInstead",
    "GraveyardInstead",
    "KeepUnspentMana",
    "NextCreatureCastFlash",
    "Skip",
    "LifeTotalCantChange",
    "Control",
    "HasAbilitiesOfSource",
    "Saddled",
    "AdditionalLandPlay",
    "SetName",
    "MustBeBlocked",
    "Hexproof",
    "AllCreatureTypes",
    "LoyaltyAtInstantSpeed",
    "Copy",
    "StateBasedActionDoesntApply",
    "MultiplyTokens",
    "MaxHandSize",
    "DamageCantBePrevented",
    "NothingCanBeCountered",
    "ModifyDamage",
    "CantCast",
    "EntersWithCounters",
    "CantActivatePowerUp",
    "LoseLandTypes",
    "CantBecomeUntapped",
    Restriction::CantActivateNonmanaAbilities.name(),
    Restriction::CantAttackOrBlock.name(),
    Restriction::CantBeBlockedByMoreThanOne.name(),
    Restriction::MinBlockers(0).name(),
    Restriction::CantBeAttackedByMoreThanOne.name(),
    Restriction::AttacksEachCombat.name(),
    Restriction::BlocksEachCombat.name(),
    Restriction::CantAttackAlone.name(),
    Restriction::CantAttack.name(),
    "SpellCost",
    "NextSpellFree",
    "NextSpellHasStorm",
    "Legendary",
    "CreatureRule",
    "BlockRestriction",
    Restriction::CantAttackYou.name(),
    Restriction::CantBlockYourCreatures.name(),
    "CantGainLife",
    "CastOnlyFromHand",
    "CastOnlyAsSorcery",
    "CantCastOrActivateNonmana",
    "CantLoseAndOpponentsCantWin",
    "NextSpellCost",
    "EachCreatureAttacksAndAvoidsController",
    "SetChosenColor",
    "AddChosenColor",
    "FirstCoinFlipWins",
    "ReuseExhaustOnceEachTurn",
    "ExtraPowerUpActivation",
    "SeesOpponentsHands",
    "PayLifeForMana",
    "SpendAnyManaToCast",
    Restriction::CantBeAttacked.name(),
    Restriction::CantHaveCountersPutOnIt.name(),
    Restriction::CantBeSacrificed.name(),
    "CantDraw",
    "ExileOnResolve",
    Restriction::CantBeBeamedUp.name(),
    Restriction::CantPhaseIn.name(),
    "Regenerate",
    "CantCastMoreThan",
    "ModifyCounters",
    "TriggersAdditionalTime",
    "DamageLifeFloor",
    "CantCastOrActivate",
    "HandRevealed",
    "SetEnchant",
    "ControlledWhileSearchingLibrary",
    "SearchedCardsExiled",
    "PayLifeToAddMana",
    "SpendAnyColorToCast",
    "SpendAnyColorToActivate",
    "CantDrawMoreThan",
    "SourcesDamageCantBePrevented",
    "OpponentEffectsCantCauseDiscard",
    "OpponentEffectsCantCauseSacrifice",
    "UnlimitedLandPlays",
    "AttackRequirement",
    Restriction::CantBlockAlone.name(),
    Restriction::CantTurnFaceUp.name(),
    "ExtraBoastActivation",
    "SetLoyalty",
    "CreaturesAttackEachCombat",
    "AttackTax",
    "ExtraLoyaltyActivations",
    Restriction::CantAttackYouOrPlaneswalkers.name(),
    "ExileLibraryInsteadOfPayLife",
    "CantActivate",
    "CantPlayFromHand",
    Restriction::CantBecomeSuspected.name(),
    "LookAtOpponentFaceDownCreatures",
    "BlockRequirement",
    "LoyaltyActivationsPerTurn",
    "CantCastMoreThanAdditional",
];

impl ContinuousEffectData {
    pub(super) fn new(effect: &ContinuousEffect) -> Self {
        use crate::state::ability::ObjectSelector;
        let subject = match effect.affected {
            Affected::Player(_) => ObjectSelector::you(),
            _ => ObjectSelector::This,
        };
        let mut data = Self::of_modification(
            &effect.modification,
            &subject,
            match effect.duration {
                crate::state::effect::EffectDuration::WhileAffectedHasCounter(_)
                | crate::state::effect::EffectDuration::WhileAffectedHasDesignation(_) => {
                    format!("{:?}", effect.duration)
                }
                duration => <&'static str>::from(duration).to_owned(),
            },
            effect.source,
            effect.timestamp.0 as i32,
        );
        if let Some(selector) = effect.affected.next_spell_selector() {
            let mut program = crate::cards::tokens::rules_tokens(&selector, default_content_pack())
                .expect("registered spell selector");
            program.append(&mut data.program);
            data.program = program;
            data.description = Some(super::ability_description::continuous_description(
                &selector,
                &effect.modification.map_amount(|n| (*n).into()),
                effect.duration,
            ));
        }
        data
    }

    fn describe_program(
        &mut self,
        modification: &Modification,
        affected: &crate::state::ability::ObjectSelector,
    ) {
        let public = crate::cards::tokens::public_modification(modification);
        let modification = public.as_ref();
        self.program = crate::cards::tokens::rules_tokens(modification, default_content_pack())
            .expect("registered rules payload");
        match modification {
            Modification::GrantStatic(ability) if affected.is_you() => {
                self.description = Some(super::ability_description::static_ability_description(
                    ability,
                ));
            }
            _ => self.describe(modification, affected),
        }
    }

    /// The sentence alone, for a record whose token program is already set.
    fn describe(
        &mut self,
        modification: &Modification,
        affected: &crate::state::ability::ObjectSelector,
    ) {
        self.description = Some(super::ability_description::continuous_description(
            affected,
            &modification.map_amount(|amount| (*amount).into()),
            crate::state::effect::EffectDuration::Indefinite,
        ));
    }

    fn record(name: &str, duration: String, source: Option<CardDefId>, timestamp: i32) -> Self {
        debug_assert!(
            MODIFICATION_NAMES.contains(&name),
            "unknown modification {name}"
        );
        Self {
            modification: name.to_owned(),
            duration,
            source_registry_key: source.map(|id| id.0 as i32),
            source_name: source
                .and_then(|id| default_content_pack().definition(id))
                .map(|definition| definition.name.to_string()),
            timestamp,
            ..Default::default()
        }
    }

    /// One modification with its provenance: a record's, or a copy
    /// exception's (`CopyData`).
    fn of_modification(
        modification: &Modification,
        subject: &crate::state::ability::ObjectSelector,
        duration: String,
        source: Option<CardDefId>,
        timestamp: i32,
    ) -> Self {
        use crate::state::ability::{EffectValue, ObjectSelector};

        // The retired `Modification::ExileIfWouldDie` record is carried by
        // `GraveyardInstead` (see `token_renames`).
        let name = match modification {
            Modification::Replacement(effect)
                if matches!(effect.as_ref(), ReplacementEffect::ExileIfWouldDie { .. }) =>
            {
                "GraveyardInstead"
            }
            _ => modification.record_name(),
        };
        let mut data = Self::record(name, duration, source, timestamp);
        match modification {
            Modification::Copy(values) => {
                data.description = Some(format!("Copy of {}", values.definition.name));
            }
            Modification::StateBasedActionDoesntApply(action) => {
                data.describe(modification, subject);
                data.program = crate::cards::tokens::rules_tokens(action, default_content_pack())
                    .expect("SBA token program");
            }
            Modification::SetCreatureTypes(subtypes) | Modification::AddSubtypes(subtypes) => {
                data.subtypes = subtypes.iter().map(ToString::to_string).collect();
            }
            Modification::LoyaltyAtInstantSpeed(_)
            | Modification::CantCast(_)
            | Modification::CantActivate(_)
            | Modification::CantCastMoreThan { .. }
            | Modification::CantCastMoreThanAdditional { .. }
            | Modification::CantDrawMoreThan(_)
            | Modification::SourcesDamageCantBePrevented { .. }
            | Modification::SpendAnyManaToCast(_)
            | Modification::SpendAnyColorToCast(_)
            | Modification::SpendAnyColorToActivate(_)
            | Modification::SetName(_)
            | Modification::AddTypes(_)
            | Modification::RemoveTypes(_)
            | Modification::SetTypes { .. }
            | Modification::SetColors(_)
            | Modification::AddColors(_)
            | Modification::SetChosenColor
            | Modification::AddChosenColor
            | Modification::AddChosenCreatureType
            | Modification::SetBasicLandType(_)
            | Modification::SetChosenBasicLandType
            | Modification::GrantEmbalm
            | Modification::TriggersAdditionalTime
            | Modification::AttackRequirement(_)
            | Modification::BlockRequirement(_)
            | Modification::SetEnchant(_)
            | Modification::GrantActivated(_)
            | Modification::GrantTriggered(_) => {
                data.describe_program(modification, &ObjectSelector::This);
            }
            Modification::GrantStatic(_) => {
                data.describe_program(modification, subject);
            }
            Modification::SpellCost(_) | Modification::NextSpellCost(_) => {
                data.describe_program(modification, &ObjectSelector::you());
            }
            Modification::AddKeywords(keywords) | Modification::LoseKeywords(keywords) => {
                data.keywords = keywords.names().into_iter().map(str::to_owned).collect();
            }
            Modification::Firebending(amount) => {
                data.amount = Some(i32::from(*amount));
            }
            Modification::SetBasePt { power, toughness } => {
                (data.power, data.toughness) = (*power, *toughness);
            }
            Modification::ModifyPt { power, toughness } => {
                (data.power, data.toughness) = (Some(*power), Some(*toughness));
            }
            Modification::SetLoyalty(loyalty) => data.amount = Some(*loyalty),
            Modification::ExtraLoyaltyActivations(extra) => data.amount = Some(i32::from(*extra)),
            Modification::LoyaltyActivationsPerTurn { count, .. } => {
                data.amount = Some(i32::from(*count));
                data.describe_program(modification, &ObjectSelector::you());
            }
            Modification::AttackTax(_) => {
                data.describe_program(modification, &ObjectSelector::you());
            }
            Modification::Restriction(kind) => {
                if let Restriction::MinBlockers(count) = kind {
                    data.amount = Some(i32::from(*count));
                }
            }
            Modification::KeepUnspentMana(color) | Modification::PayLifeForMana(color) => {
                data.color = Some(format!("{color:?}"));
            }
            Modification::MaxHandSize(change) => {
                data.amount = match change {
                    MaxHandSize::Set(size) => Some(i32::from(*size)),
                    MaxHandSize::Adjust(delta) => Some(*delta),
                    MaxHandSize::SetTo(size) => Some(*size),
                    MaxHandSize::Unlimited => None,
                };
                data.describe_program(modification, &ObjectSelector::This);
            }
            Modification::Replacement(effect) => {
                data.amount = match effect.as_ref() {
                    ReplacementEffect::MultiplyTokens { multiplier, .. } => Some(*multiplier),
                    ReplacementEffect::EntersWithCounters {
                        count: EffectValue::Fixed(n),
                        ..
                    } => Some(*n),
                    ReplacementEffect::ModifyDamage {
                        transform: DamageTransform::Double,
                        ..
                    } => Some(2),
                    ReplacementEffect::ModifyDamage {
                        transform: DamageTransform::Prevent(n),
                        ..
                    } => i32::try_from(*n).ok(),
                    ReplacementEffect::ModifyDamage {
                        transform: DamageTransform::RedirectNext { amount, .. },
                        ..
                    } => i32::try_from(*amount).ok(),
                    _ => None,
                };
                let affected = if matches!(
                    effect.as_ref(),
                    ReplacementEffect::EntersWithCounters { .. }
                ) {
                    &ObjectSelector::Triggering
                } else {
                    &ObjectSelector::This
                };
                data.describe_program(modification, affected);
            }
            Modification::SwitchPt
            | Modification::LoseNonManaAbilities
            | Modification::LoseLandTypes
            | Modification::BecomeCreature
            | Modification::AllCreatureTypes
            | Modification::Nonlegendary
            | Modification::NoManaCost
            | Modification::Legendary
            | Modification::LoseAllAbilities
            | Modification::Saddled
            | Modification::AdditionalLandPlay
            | Modification::UnlimitedLandPlays
            | Modification::NextCreatureCastFlash
            | Modification::NextSpellFree(_)
            | Modification::NextSpellHasStorm(_)
            | Modification::CreatureRule(_)
            | Modification::BlockRestriction(_)
            | Modification::PayLifeToAddMana
            | Modification::ExileLibraryInsteadOfPayLife
            | Modification::LifeTotalCantChange
            | Modification::CantGainLife
            | Modification::CantDraw
            | Modification::OpponentEffectsCantCauseDiscard
            | Modification::OpponentEffectsCantCauseSacrifice
            | Modification::CastOnlyFromHand
            | Modification::CantPlayFromHand
            | Modification::CastOnlyAsSorcery
            | Modification::CantCastOrActivateNonmana
            | Modification::CantCastOrActivate
            | Modification::HandRevealed
            | Modification::FirstCoinFlipWins
            | Modification::ReuseExhaustOnceEachTurn
            | Modification::ExtraPowerUpActivation
            | Modification::ExtraBoastActivation
            | Modification::SeesOpponentsHands
            | Modification::LookAtOpponentFaceDownCreatures
            | Modification::ControlledWhileSearchingLibrary
            | Modification::SearchedCardsExiled
            | Modification::CantLoseAndOpponentsCantWin
            | Modification::DamageLifeFloor
            | Modification::CantActivatePowerUp
            | Modification::Hexproof
            | Modification::Control
            | Modification::HasAbilitiesOfSource
            | Modification::DamageCantBePrevented(_)
            | Modification::NothingCanBeCountered
            | Modification::EachCreatureAttacksAndAvoidsController
            | Modification::CreaturesAttackEachCombat => {}
        }
        data
    }

    /// Name the public choice while keeping runtime identities out of the program.
    fn name_public_choice(&mut self, game: &Game, effect: &ContinuousEffect) {
        if let Some(crate::state::game_object::AttackTarget::Player(player)) =
            effect.modification.required_defender()
        {
            self.description = self
                .description
                .take()
                .map(|text| text.replace("the chosen player", &game.state.players[player.0].name));
            return;
        }
        if let Some(attacker) = effect.modification.required_attacker() {
            let name = game.observed_object_name(attacker);
            self.description = self
                .description
                .take()
                .map(|text| text.replace("the chosen attacker", &name));
            return;
        }
        let Modification::Replacement(replacement) = &effect.modification else {
            return;
        };
        if let Some((dest, _)) = replacement.redirection() {
            let name = match dest {
                crate::state::card::RedirectTarget::ExactPlayer(player) => {
                    game.state.players[player.0].name.to_string()
                }
                crate::state::card::RedirectTarget::Exact(dest) => game.observed_object_name(dest),
                crate::state::card::RedirectTarget::Selected => return,
            };
            self.description = self
                .description
                .take()
                .map(|text| text.replace("the chosen target", &name));
        }
        if let ReplacementEffect::ModifyDamage {
            source: DamageSource::Exact(source),
            ..
        } = **replacement
        {
            let name = game.observed_object_name(source);
            self.description = self
                .description
                .take()
                .map(|text| text.replace("the chosen source", &name));
        }
    }

    pub(crate) fn observed(game: &Game, effect: &ContinuousEffect) -> Self {
        let mut data = Self::new(effect);
        data.name_public_choice(game, effect);
        data
    }
}

impl<'de> serde::Deserialize<'de> for PermanentData {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        super::observation_json::WirePermanentData::deserialize(deserializer)?
            .try_into()
            .map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum EventType {
    CardMoved = 0,
    DamageDealt = 1,
    LifeChanged = 2,
    SpellCast = 3,
    SpellResolved = 4,
    SpellCountered = 5,
    AbilityTriggered = 6,
    CombatAttackersDeclared = 7,
    BlockersDeclared = 8,
    CombatDamageDealt = 9,
    PermanentsDied = 10,
    TurnStarted = 11,
    CardRevealed = 12,
    AbilityCountered = 13,
    Voted = 14,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum EventEntityKind {
    None = 0,
    Card = 1,
    Permanent = 2,
    Player = 3,
    Object = 4,
    Definition = 5,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventData {
    pub event_type: i32,
    pub source_kind: i32,
    pub source_id: i32,
    pub target_kind: i32,
    pub target_id: i32,
    pub amount: i32,
    pub controller_id: i32,
    /// Committed CardMoved zone metadata; -1 for other event kinds.
    /// The learning event tensor remains intentionally unchanged.
    pub from_zone: i32,
    pub to_zone: i32,
    /// Exact viewer identity metadata for object subjects; -1 otherwise.
    /// These additive fields are excluded from the fixed learning tensor.
    pub source_incarnation: i32,
    pub target_incarnation: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionOption {
    /// Engine-owned meaning for choices whose index alone is insufficient.
    pub description: Option<String>,
    #[serde(deserialize_with = "super::observation_json::action")]
    #[serde(rename = "type")]
    pub action_type: ActionType,
    pub focus: Vec<i32>,
    /// Native yes/no declaration, shared by learning and experience consumers.
    pub declared: Option<bool>,
    pub mode_index: Option<usize>,
    /// Public definition named by this vocabulary choice; never an object ID.
    #[serde(default)]
    pub name_definition: Option<u32>,
    /// Vocabulary row, independent of executable definitions and physical objects.
    #[serde(default)]
    pub name_index: Option<usize>,
    /// Inclusive catalog bounds of a naming group, in sorted name order.
    #[serde(default)]
    pub name_group: Option<[usize; 2]>,
    /// Within the bounds, only printed artifact names belong to this group.
    #[serde(default)]
    pub name_group_artifact_only: bool,
    pub ability_index: Option<usize>,
    /// Decision-local continuation frame; occurrence IDs never enter policy features.
    pub continuation_index: Option<usize>,
    /// The tap pays part of the cost itself (convoke, improvise, waterbend)
    /// rather than making mana; both share `ActionType::TapForCost`.
    #[serde(default)]
    pub pays_directly: bool,
    /// The action is a mana ability (a fixed-source mana tap or a
    /// mana-producing activated ability) rather than a non-mana play.
    #[serde(default)]
    pub is_mana_ability: bool,
    /// `mode_index` is an announced number (X for a spell or activation, a
    /// replicate count, a resolving payment's X, an amount of combat damage)
    /// rather than an option index.
    #[serde(default)]
    pub announces_x: bool,
    /// Announced share assigned to the current target during `DivideAmount`
    /// (CR 601.2d, 602.2b); `None` outside target division.
    #[serde(default)]
    pub division_amount: Option<i32>,
    /// The printed spell this offer casts, as [`spell_profile_code`].
    #[serde(default)]
    pub spell_profile: u8,
    /// Base mana value of the selected permission, before reductions or additional costs.
    #[serde(default)]
    pub route_mana_value: Option<u8>,
    /// CardType + 1 when this play spends that permanent type for its source.
    #[serde(default)]
    pub quota_type: Option<u8>,
    /// The permission this play uses, as `Game::play_route_code`; absent for an
    /// ordinary hand play and every other action.
    #[serde(default)]
    pub play_route: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionSpaceData {
    #[serde(deserialize_with = "super::observation_json::space")]
    #[serde(rename = "type")]
    pub action_space_type: ActionSpaceKind,
    pub actions: Vec<ActionOption>,
    #[serde(skip)]
    pub focus: Vec<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    /// One public game setting, shared by both seats.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub decklists_closed: bool,
    /// Absent only in historical captures; v7 must not invent missing provenance.
    #[serde(default)]
    pub shared_effects: Option<Vec<super::shared_effects::SharedEffectData>>,
    #[serde(skip)]
    pub continuation: Vec<super::continuation::ContinuationFrame>,
    /// The typed holder this observation was built with, for the built-in
    /// heuristic. Only live viewer observations carry it.
    #[doc(hidden)]
    #[serde(skip)]
    pub decision: Option<
        Box<(
            crate::decision_view::DecisionHolder,
            crate::decision_view::PendingPrograms,
        )>,
    >,
    pub game_over: bool,
    pub won: bool,
    pub turn: TurnData,
    pub action_space: ActionSpaceData,
    pub agent: PlayerData,
    pub agent_cards: Vec<CardData>,
    pub agent_sideboard: Vec<SideboardCardData>,
    pub agent_permanents: Vec<PermanentData>,
    pub opponent: PlayerData,
    pub opponent_cards: Vec<CardData>,
    pub opponent_permanents: Vec<PermanentData>,
    pub stack_objects: Vec<StackObjectData>,
    pub recent_events: Vec<EventData>,
    #[serde(default)]
    pub decision_memory: crate::agent::decision_memory::DecisionLog,
    #[serde(default)]
    pub policy_history: crate::agent::policy_history::HistoryWindow,
}

impl crate::flow::game::PendingChoice {
    /// Object named by a mode, payment or decline option during announcement.
    fn focus_object(&self, game: &Game) -> Option<ObjectId> {
        use crate::flow::payment::CostComponent;

        match self {
            Self::SpellMode { object, .. }
            | Self::AnnounceHybrid { object, .. }
            | Self::AdditionalCost { object, .. }
            | Self::Splice { object, .. }
            | Self::HarmonizeTap { object, .. }
            | Self::EmergeSacrifice { object, .. }
            | Self::FreeCastChoice { object, .. }
            | Self::CastCostChoice { object, .. }
            | Self::AnnounceAdditionalCount { object, .. }
            | Self::AnnounceX { object, .. }
            | Self::TurnFaceUpX { object, .. } => Some(*object),
            Self::ChooseTargets { targeting, .. } => Some(targeting.object),
            Self::DivideAmount {
                slots,
                next,
                parent,
                ..
            } => match parent.chosen().get(slots[*next])? {
                Target::Permanent(id) => game.permanent_object(*id),
                Target::StackSpell(object)
                | Target::GraveyardCard(object)
                | Target::ExiledCard(object) => Some(*object),
                Target::Player(_) | Target::StackAbility(_) => None,
            },
            Self::ActivationMode(targeting) | Self::ActivatedTarget(targeting) => {
                game.activation_object(targeting.source)
            }
            Self::ActivationX { source, .. }
            | Self::ActivationHybrid { source, .. }
            | Self::ActivationUnattach { source, .. } => game.activation_object(*source),
            Self::Pay { payment, .. } => match &payment.owed[0] {
                CostComponent::Sacrifice(..) | CostComponent::ReturnToHand(..) => None,
                CostComponent::Mana { .. } if !payment.waterbends() => None,
                CostComponent::TapPays { tapped, .. } => Some(*tapped),
                CostComponent::RemoveCounters {
                    choosing_from: Some(object),
                    ..
                } => Some(*object),
                _ => game.payment_source_object(&payment.operation),
            },
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum DecklistColumn {
    Main,
    Unseen,
    Sideboard,
    Remaining,
}

impl View<'_> {
    /// Visit each positive (column, definition, count). Known empty decklists
    /// remain distinguishable from hidden ones in the scalar projection.
    fn visit_decklist(
        &self,
        data: &PlayerData,
        mut visit: impl FnMut(DecklistColumn, u32, u32),
    ) -> bool {
        let game = self.game;
        let player = PlayerId(data.player_index as usize);
        if !self.decklist_known(player) {
            return false;
        }
        let p = &game.state.players[player.0];
        // V16 roster counts use the current row's face for in-game cards.
        let roster_definition = |card| {
            let (face, _) = game.state.source_base(game.state.object_of(card));
            face.catalog_id()
                .unwrap_or(game.state.cards[card].definition)
                .0
        };
        count_definitions(p.deck.iter().copied().map(roster_definition), |id, n| {
            visit(DecklistColumn::Main, id, n)
        });
        count_definitions(
            p.sideboard.iter().copied().map(roster_definition),
            |id, n| visit(DecklistColumn::Sideboard, id, n),
        );
        count_definitions(
            game.remaining_sideboard(player).map(roster_definition),
            |id, n| visit(DecklistColumn::Remaining, id, n),
        );

        let unseen = self.unseen_objects(player);
        let mut known_positions = BTreeMap::<u32, u32>::new();
        for (&position, &definition) in &data.known_library {
            let object = game
                .library_from_top(player)
                .nth(position as usize)
                .expect("known library position");
            // An active inspection may already have removed this exact copy.
            if unseen.contains(&object) {
                *known_positions.entry(definition).or_default() += 1;
            }
        }
        count_definitions(
            unseen.iter().filter_map(|object| {
                let (printing, _) = game.state[*object].retained_base();
                printing.catalog_id().map(|definition| definition.0)
            }),
            |id, n| {
                let in_hand = if player == self.viewer {
                    0
                } else {
                    data.known_hand.get(&id).copied().unwrap_or(0)
                };
                let hidden = n
                    .saturating_sub(in_hand)
                    .saturating_sub(known_positions.get(&id).copied().unwrap_or(0));
                if hidden != 0 {
                    visit(DecklistColumn::Unseen, id, hidden);
                }
            },
        );
        true
    }
}

/// Visit each definition and its copy count in ascending definition order.
fn count_definitions(definitions: impl IntoIterator<Item = u32>, mut visit: impl FnMut(u32, u32)) {
    let mut ids: SmallVec<[u32; 64]> = definitions.into_iter().collect();
    ids.sort_unstable();
    for run in ids.chunk_by(|a, b| a == b) {
        visit(run[0], run.len() as u32);
    }
}

fn sorted_public_ids(game: &Game, ids: impl Iterator<Item = PermanentId>) -> Vec<i32> {
    let mut public: Vec<_> = ids
        .filter_map(|id| game.state.permanents[id].as_ref())
        .map(|permanent| permanent.id.0 as i32)
        .collect();
    public.sort_unstable();
    public
}

#[derive(Default, Clone, Copy)]
struct CombatRow {
    attacked_permanent: Option<i32>,
    blocking: Option<i32>,
    blocked: bool,
    first_strike: bool,
}

impl CombatRow {
    fn project(game: &Game) -> FastHashMap<PermanentId, Self> {
        let Some(combat) = &game.state.combat else {
            return FastHashMap::default();
        };
        // Typically one blocker per blocked attacker. Empty attacker lists
        // need no space, even on a wide battlefield before declarations.
        let mut rows = FastHashMap::<PermanentId, Self>::default();
        rows.reserve(2 * combat.blocked.len() + combat.first_strikers.len());
        // Blocked history survives the last blocker leaving combat (CR 509.1h).
        for &id in &combat.blocked {
            rows.entry(id).or_default().blocked = true;
        }
        for &id in &combat.first_strikers {
            rows.entry(id).or_default().first_strike = true;
        }
        for &(id, target) in &combat.attack_targets {
            if let Some(crate::flow::combat::AttackTarget::Permanent(object)) = target {
                rows.entry(id).or_default().attacked_permanent = game
                    .state
                    .permanent_of(object)
                    .and_then(|id| game.state.permanents[id].as_ref())
                    .map(|p| p.id.0 as i32);
            }
        }
        for (&attacker, blockers) in &combat.attacker_to_blockers {
            if blockers.is_empty() || !game.still_in_combat(attacker) {
                continue;
            }
            let public = game.state.permanents[attacker].as_ref().unwrap().id.0 as i32;
            for &blocker in blockers {
                // Match attacker_blocked_by's first live attacker in combat order.
                rows.entry(blocker)
                    .or_default()
                    .blocking
                    .get_or_insert(public);
            }
        }
        rows
    }
}

#[derive(Default)]
struct ActivationProjections {
    entries: std::collections::VecDeque<(
        ActivatedAbilityDefinition,
        (ActivatedAbilityDefinition, String),
    )>,
}

impl ActivationProjections {
    fn project(
        &mut self,
        ability: &ActivatedAbilityDefinition,
    ) -> (ActivatedAbilityDefinition, String) {
        if let Some((_, projected)) = self.entries.iter().find(|(key, _)| key == ability) {
            return projected.clone();
        }
        let public = crate::cards::tokens::public_activation(ability);
        let description = activated_ability_description(&public);
        let projected = (public, description);
        if self.entries.len() == 4 {
            self.entries.pop_front();
        }
        self.entries.push_back((ability.clone(), projected.clone()));
        projected
    }
}

impl Observation {
    pub fn new<'a, I>(game: &Game, recent_events: I) -> Self
    where
        I: IntoIterator<Item = &'a GameEvent>,
    {
        Self::try_new(game, recent_events).expect("valid observation state")
    }

    pub(crate) fn try_new<'a, I>(game: &Game, recent_events: I) -> Result<Self, AgentError>
    where
        I: IntoIterator<Item = &'a GameEvent>,
    {
        Self::try_build(&game.view(game.agent_player())?, recent_events, true)
    }

    /// Build a fixed-player, current-state projection.
    ///
    /// Unlike [`Self::new`], the perspective does not follow the player who
    /// currently owns the action space. Presentation events are deliberately
    /// absent: their visibility is a separate product boundary. If another
    /// player is deciding, the prompt kind remains public but its candidates
    /// and focus are suppressed.
    pub fn for_player(game: &Game, viewer: PlayerId) -> Self {
        Self::try_for_player(game, viewer).expect("valid observation state")
    }

    pub(crate) fn try_for_player(game: &Game, viewer: PlayerId) -> Result<Self, AgentError> {
        Self::try_for_player_with_events(game, viewer, &[])
    }

    pub(crate) fn try_for_player_with_events(
        game: &Game,
        viewer: PlayerId,
        recent_events: &[GameEvent],
    ) -> Result<Self, AgentError> {
        Self::for_view(&game.view(viewer)?, recent_events)
    }

    pub(crate) fn for_view(
        visible: &View<'_>,
        recent_events: &[GameEvent],
    ) -> Result<Self, AgentError> {
        Self::try_build(
            visible,
            recent_events,
            Self::viewer_has_actions(visible.game, visible.viewer),
        )
    }

    /// Common knowledge in native seat order. The public group read supplies
    /// the outcome separately from the board rows.
    pub(crate) fn public(game: &Game) -> Self {
        let [first, second] = [PlayerId(0), PlayerId(1)];
        let shared = super::shared_effects::project(game);
        let player_data = |player| Self::player_data(game, &shared, player, first, None);
        let mut observation = Self {
            decklists_closed: !game.state.disclosure.is_open(),
            continuation: Vec::new(),
            decision: None,
            game_over: false,
            won: false,
            turn: Self::turn_data(game, first),
            action_space: ActionSpaceData {
                action_space_type: ActionSpaceKind::GameOver,
                actions: Vec::new(),
                focus: Vec::new(),
            },
            agent: player_data(first),
            agent_cards: Vec::new(),
            agent_sideboard: Vec::new(),
            agent_permanents: Vec::new(),
            opponent: player_data(second),
            shared_effects: Some(shared),
            opponent_cards: Vec::new(),
            opponent_permanents: Vec::new(),
            stack_objects: Vec::new(),
            recent_events: Vec::new(),
            decision_memory: Default::default(),
            policy_history: Default::default(),
        };
        let added_colors = game.global_added_colors();
        let adds_types = game.has_off_battlefield_creature_types();
        for (owner, object) in game.functioning_command_objects(None) {
            observation.push_public_card(
                game,
                object,
                ZoneType::Command,
                owner,
                added_colors,
                adds_types,
            );
        }
        for owner in [first, second] {
            for zone in [ZoneType::Graveyard, ZoneType::Exile] {
                for &object in game.state.zones.zone_objects(zone, owner).iter() {
                    if Self::public_card_zone(game, object) == Some(zone) {
                        observation.push_public_card(
                            game,
                            object,
                            zone,
                            owner,
                            added_colors,
                            adds_types,
                        );
                    }
                }
            }
        }
        [
            observation.agent_permanents,
            observation.opponent_permanents,
        ] = observation.project_permanents(game, first, None);
        observation.rank_graveyards(game);
        observation.populate_stack_objects(game, None);
        observation
    }

    /// Rebase an absolute-seat public board for the requested viewer.
    #[cfg(any(feature = "python", test))]
    pub(super) fn public_for_viewer(mut self, viewer: PlayerId) -> Self {
        if viewer == PlayerId(1) {
            std::mem::swap(&mut self.agent, &mut self.opponent);
            std::mem::swap(&mut self.agent_cards, &mut self.opponent_cards);
            std::mem::swap(&mut self.agent_permanents, &mut self.opponent_permanents);
            self.agent.is_agent = true;
            self.opponent.is_agent = false;
            self.turn.agent_player_id = self.agent.id;
        }
        self
    }

    pub(super) fn public_card_zone(game: &Game, object: ObjectId) -> Option<ZoneType> {
        let zone = game.state.zones.zone_of(object)?;
        match zone {
            ZoneType::Exile if !game.is_face_down_in_exile(object) => Some(zone),
            ZoneType::Command if !game.state[object].is_face_down() => Some(zone),
            ZoneType::Battlefield | ZoneType::Stack | ZoneType::Graveyard => Some(zone),
            _ => None,
        }
    }

    fn turn_data(game: &Game, agent_player: PlayerId) -> TurnData {
        TurnData {
            creature_died_this_turn: game.state.turn.creature_died_this_turn(),
            day_night: game.state.turn.day_night,
            turn_number: game.state.turn.turn_number,
            phase: game.state.turn.current_phase_kind(),
            step: game.visible_step(),
            active_player_id: game.state.players[game.active_player().0].id.0 as i32,
            agent_player_id: game.state.players[agent_player.0].id.0 as i32,
            last_turn_player_id: game
                .state
                .turn
                .last_turn_player()
                .map(|player| game.state.players[player.0].id.0 as i32),
        }
    }

    fn try_build<'a>(
        visible: &View<'_>,
        recent_events: impl IntoIterator<Item = &'a GameEvent>,
        expose_actions: bool,
    ) -> Result<Self, AgentError> {
        let game = visible.game;
        let mut obs = Self::project_full_board(visible, expose_actions)?;
        let decision = visible.try_decision_holder()?;
        obs.continuation = game.try_build_continuation_frames(visible, false, &decision.1)?;
        obs.decision = Some(Box::new(decision));
        obs.policy_history = game.policy_history.clone();
        obs.decision_memory = game.decision_memory[visible.viewer.0].clone();
        obs.recent_events = recent_events
            .into_iter()
            .flat_map(|event| Self::event_data(visible, event))
            .collect();
        Ok(obs)
    }

    /// The board and offers `viewer` may read, without continuation frames or
    /// history. [`Game::try_decision_view`] and viewer observations share it.
    pub(crate) fn try_board(visible: &View<'_>) -> Result<Self, AgentError> {
        Self::project_full_board(
            visible,
            Self::viewer_has_actions(visible.game, visible.viewer),
        )
    }

    fn project_full_board(visible: &View<'_>, expose_actions: bool) -> Result<Self, AgentError> {
        let game = visible.game;
        let agent_player = visible.viewer;
        let mut obs = Self::project_board(visible, expose_actions)?;
        [obs.agent_permanents, obs.opponent_permanents] =
            obs.project_permanents(game, agent_player, Some(visible));
        [obs.agent_cards, obs.opponent_cards] = obs.project_cards(visible);
        obs.rank_graveyards(game);
        obs.agent_sideboard = visible
            .visible_sideboard()
            .map(|card| {
                let face = game
                    .state
                    .objects
                    .retained_base(game.state.object_of(card))
                    .expect("roster printing")
                    .1;
                let card = game.state.cards[card];
                SideboardCardData {
                    candidate_id: card.public_id.0 as i32,
                    owner_id: game.state.players[card.owner.0].id.0 as i32,
                    registry_key: card.definition.0 as i32,
                    name: face.name.to_string(),
                    text_box: Arc::clone(&face.text_box),
                }
            })
            .collect();
        for data in [&mut obs.agent, &mut obs.opponent] {
            let mut counts: [BTreeMap<u32, u32>; 4] = Default::default();
            if visible.visit_decklist(data, |column, definition, count| {
                counts[column as usize].insert(definition, count);
            }) {
                let [main, unseen, sideboard, remaining] = counts.map(Some);
                data.main_counts = main;
                data.unseen_counts = unseen;
                data.sideboard_counts = sideboard;
                data.remaining_sideboard_counts = remaining;
            }
        }
        Ok(obs)
    }

    fn viewer_has_actions(game: &Game, viewer: PlayerId) -> bool {
        game.action_space().and_then(|space| space.player) == Some(viewer)
    }

    fn project_board(visible: &View<'_>, expose_actions: bool) -> Result<Self, AgentError> {
        let game = visible.game;
        let agent_player = visible.viewer;
        let opponent_player = PlayerId((agent_player.0 + 1) % 2);

        let game_over = game.is_game_over();
        let won = game
            .winner_index()
            .is_some_and(|winner| winner == agent_player.0);

        let turn = Self::turn_data(game, agent_player);

        let action_space = game
            .action_space()
            .map(|space| ActionSpaceData {
                action_space_type: space.kind,
                actions: if expose_actions {
                    let mut descriptions = TriggerDescriptions::default();
                    let taps = game
                        .paying()
                        .filter(|(_, payment, _)| {
                            payment.paying_mana() && game.state.suspended_decision.is_none()
                        })
                        .map(|(player, payment, _)| {
                            game.published_help_taps(player, payment, &space.actions)
                        });
                    game.actions_with_trigger_frames(agent_player, &space.actions)
                        .map(|(action, trigger)| {
                            Self::action_option(
                                visible,
                                action,
                                trigger,
                                &mut descriptions,
                                taps.as_ref(),
                            )
                        })
                        .collect()
                } else {
                    Vec::new()
                },
                focus: if expose_actions {
                    space.focus.iter().map(|id| id.0 as i32).collect()
                } else {
                    Vec::new()
                },
            })
            .unwrap_or(ActionSpaceData {
                action_space_type: ActionSpaceKind::GameOver,
                actions: Vec::new(),
                focus: Vec::new(),
            });

        let shared = super::shared_effects::project(game);
        let player_data =
            |player| Self::player_data(game, &shared, player, agent_player, Some(visible));

        let mut obs = Self {
            continuation: Vec::new(),
            decision: None,
            decklists_closed: !game.state.disclosure.is_open(),
            game_over,
            won,
            turn,
            action_space,
            agent: player_data(agent_player),
            agent_cards: Vec::new(),
            agent_sideboard: Vec::new(),
            agent_permanents: Vec::new(),
            opponent: player_data(opponent_player),
            shared_effects: Some(shared),
            opponent_cards: Vec::new(),
            opponent_permanents: Vec::new(),
            stack_objects: Vec::new(),
            policy_history: Default::default(),
            decision_memory: Default::default(),
            recent_events: Vec::new(),
        };

        obs.populate_stack_objects(game, Some(visible));
        Ok(obs)
    }

    fn player_data(
        game: &Game,
        shared: &[super::shared_effects::SharedEffectData],
        player: PlayerId,
        agent: PlayerId,
        visible: Option<&View<'_>>,
    ) -> PlayerData {
        let viewer = visible.map(|objects| objects.viewer);
        let p = &game.state.players[player.0];
        let mut zone_counts = [0_i32; 7];
        for (zone_index, count) in zone_counts.iter_mut().enumerate() {
            *count = game
                .state
                .zones
                .size(Self::zone_from_index(zone_index), player) as i32;
        }

        let public_counts = |cards: &[crate::state::game_object::CardId]| {
            (viewer.is_none() && game.state.disclosure.is_open()).then(|| {
                let mut counts = BTreeMap::new();
                count_definitions(
                    cards
                        .iter()
                        .map(|&card| game.state.cards[card].definition.0),
                    |id, n| {
                        counts.insert(id, n);
                    },
                );
                counts
            })
        };

        let pool = p.mana_pool.mana();
        // Individual class counts are u8; public totals may exceed one class's
        // capacity when classes share a color.
        let mut mana = pool.mana.map(i32::from);
        let mut lesson_mana = [0_i32; 6];
        for (class, amounts) in pool.classes() {
            let total = if class.restriction.is_some() {
                &mut lesson_mana
            } else {
                &mut mana
            };
            for (sum, amount) in total.iter_mut().zip(amounts) {
                *sum += i32::from(*amount);
            }
        }
        PlayerData {
            companion: p.companion.map(|companion| CompanionView {
                definition_id: companion.definition.0,
                available: game
                    .state
                    .is_outside_game(game.state.object_of(companion.card)),
            }),
            main_counts: public_counts(&p.deck),
            unseen_counts: None,
            sideboard_counts: public_counts(&p.sideboard),
            remaining_sideboard_counts: None,
            player_index: p.index as i32,
            id: p.id.0 as i32,
            is_agent: player == agent,
            is_active: game.active_player() == player,
            life: p.life,
            counters: p
                .counters
                .iter()
                .map(|(k, n)| (k.name().into(), n))
                .collect(),
            zone_counts,
            graveyard_lessons: 0,
            combat_mana: pool.expiry_total(crate::state::mana::ManaExpiry::EndOfCombat) as i32,
            mana,
            lesson_mana,
            restricted_mana: pool
                .classes()
                .iter()
                .filter_map(|(class, amounts)| {
                    let restriction = class.restriction.as_ref()?;
                    RestrictedManaData::supports(restriction)
                        .then(|| RestrictedManaData::new(restriction, *amounts))
                })
                .collect(),
            pooled_mana_classes: pool
                .classes()
                .iter()
                .filter_map(|(class, amounts)| {
                    let other_restriction = class
                        .restriction
                        .as_ref()
                        .is_some_and(|restriction| !RestrictedManaData::supports(restriction));
                    if class.effect.is_none()
                        && class.expiry == crate::state::mana::ManaExpiry::Step
                        && !other_restriction
                    {
                        return None;
                    }
                    Some(PooledManaClassData {
                        combat: class.expiry == crate::state::mana::ManaExpiry::EndOfCombat,
                        expiry: class.expiry.as_str().into(),
                        restriction: class.restriction.as_ref().map(|r| r.describe()),
                        effect: class
                            .effect
                            .as_ref()
                            .map(crate::agent::ability_description::spend_effect_description),
                        mana: amounts.map(i32::from),
                        program: crate::cards::tokens::rules_tokens(
                            &Mana::of_class(class.clone(), *amounts),
                            default_content_pack(),
                        )
                        .expect("registered rules payload"),
                    })
                })
                .collect(),
            pooled_mana_sources: visible
                .into_iter()
                .flat_map(|visible| game.pooled_mana_sources(player, visible))
                .map(|(_, pooled)| pooled)
                .collect(),
            spent_graveyard_types: game
                .state
                .cast_permissions
                .spent_types
                .iter()
                .filter_map(|(owner, route)| match route {
                    crate::flow::cast_permission::PlayRoute::Static {
                        permanent_id,
                        kind: Some(kind),
                        ..
                    } if *owner == player => Some((permanent_id.0, *kind)),
                    _ => None,
                })
                .collect(),
            combat_damage_sources: game
                .state
                .turn
                .combat_hit_sources
                .iter()
                .filter(|hit| hit.player == player)
                .map(|hit| {
                    let facts = &hit.source.battlefield;
                    let definition = (!facts.face_down)
                        .then(|| hit.source.definition_id.catalog_id())
                        .flatten()
                        .map(|definition| definition.0 as i32);
                    (definition, facts.is_legendary)
                })
                .collect(),
            damage_dealt_this_turn: if game.state.turn.damage_dealt_this_turn().is_empty() {
                Vec::new()
            } else {
                game.state.turn.damage_totals(player).collect()
            },
            damage_sources_this_turn: if game
                .pool_history_reads
                .reads(crate::flow::history_reads::HistoryMask::DAMAGE_SOURCES)
            {
                game.state.turn.damage_sources(&[player]) as u32
            } else {
                0
            },
            hand_only_until: game
                .hand_only_until(player)
                .map(|until| game.state.players[until.0].id.0 as i32),
            hexproof: game.player_has(player, &Modification::Hexproof),
            // This flag tracks a resolved effect. Printed statics are in the card program.
            // A later "maximum hand size is N" overrides an earlier record.
            no_maximum_hand_size: game.has_no_maximum_hand_size_effect(player)
                && game.maximum_hand_size(player).is_none(),
            enduring_story: game.state.players[player.0].enduring_story,
            monarch: game.state.monarch == Some(player),
            citys_blessing: game.state.players[player.0].citys_blessing,
            speed: game.state.players[player.0].speed,
            ring_temptations: game.state.players[player.0].ring_temptations,
            venture_marker: game.state.players[player.0]
                .dungeon
                .current
                .map(|(dungeon, room)| (dungeon as u8, room)),
            completed_dungeons: game.state.players[player.0].dungeon.completed,
            known_library: visible
                .into_iter()
                .flat_map(|view| view.library_facts(player))
                .filter_map(|(position, definition)| {
                    Some((position as u32, definition.catalog_id()?.0))
                })
                .collect(),
            known_hand: visible
                .into_iter()
                .flat_map(|view| view.known_hand(player).iter())
                .filter_map(|(definition, count)| Some((definition.catalog_id()?.0, *count)))
                .collect(),
            keeps_red_mana: game.keeps_unspent_mana(player, crate::state::mana::Color::Red),
            turn_history: game.state.turn.history[player.0],
            noncombat_damage_taken_last_turn: game
                .state
                .turn
                .noncombat_damage_taken_last_turn(player),
            spells_cast: game.state.turn.count(
                player,
                HistoryTurn::ThisTurn,
                TurnCount::SpellsCast,
            ),
            spells_cast_from_hand: if game.history_reads().reads(
                crate::flow::history_reads::PlayerHistoryFact::SpellsCastFromHand
                    .bit(HistoryTurn::ThisTurn),
            ) {
                game.state
                    .turn
                    .count(player, HistoryTurn::ThisTurn, TurnCount::SpellsCastFromHand)
            } else {
                0
            },
            spells_cast_last_turn: game.state.turn.count(
                player,
                HistoryTurn::LastTurn,
                TurnCount::SpellsCast,
            ),
            extra_turns: game
                .state
                .turn
                .extra_turns
                .iter()
                .filter(|turn| turn.player == player)
                .count() as u32,
            extra_turns_begun: u32::from(game.state.turn.extra_turns_begun[player.0]),
            cast_in_earlier_turn: game.state.turn.casts.cast_in_earlier_turn[player.0],
            names_cast: game.state.turn.casts.names_cast[player.0]
                .iter()
                .flat_map(|(name, times)| {
                    std::iter::repeat_n(name.to_string(), usize::from(*times))
                })
                .collect(),
            additional_combats: if game.active_player() == player {
                game.state.turn.additional_combats().count() as u32
            } else {
                0
            },
            additional_upkeep_steps: if game.active_player() == player {
                game.state.turn.total_additional_upkeep_steps()
            } else {
                0
            },
            additional_end_steps: if game.active_player() == player {
                game.state.turn.additional_end_steps
            } else {
                0
            },
            effects: super::shared_effects::player_effects(game, player, shared),
        }
    }

    fn rank_graveyards(&mut self, game: &Game) {
        if !game
            .history_reads()
            .reads(crate::flow::history_reads::HistoryMask::GRAVEYARD_ORDER)
        {
            return;
        }
        // A decision can expose a card before its normal turn in the zone walk.
        for (player, cards) in [
            (&self.agent, &mut self.agent_cards),
            (&self.opponent, &mut self.opponent_cards),
        ] {
            let ranks: FastHashMap<_, _> = game
                .graveyard_ranks(PlayerId(player.player_index as usize))
                .map(|(object, rank)| (game.state[object].id.0 as i32, rank))
                .collect();
            for card in cards
                .iter_mut()
                .filter(|card| card.zone == ZoneType::Graveyard)
            {
                card.graveyard_rank = ranks[&card.id];
            }
        }
    }

    fn project_cards(&mut self, visible: &View<'_>) -> [Vec<CardData>; 2] {
        let game = visible.game;
        let agent_player = visible.viewer;
        let other = PlayerId(1 - agent_player.0);
        let agent_cap = game.state.zones.size(ZoneType::Hand, agent_player)
            + game.state.zones.size(ZoneType::Graveyard, agent_player)
            + game.state.zones.size(ZoneType::Exile, agent_player)
            + game.functioning_command_objects(None).count();
        let opp_cap = game.state.zones.size(ZoneType::Graveyard, other)
            + game.state.zones.size(ZoneType::Exile, other)
            + visible.opponent_hand().len();
        let mut cards = [Vec::with_capacity(agent_cap), Vec::with_capacity(opp_cap)];
        let added_colors = game.global_added_colors();
        let adds_types = game.has_off_battlefield_creature_types();
        visible.visit_visible_cards(|id, zone| {
            let seat = usize::from(game.state[id].owner != agent_player);
            let player = if seat == 0 {
                &mut self.agent
            } else {
                &mut self.opponent
            };
            let card = VisibleCard::new(game, id, zone, added_colors);
            player.graveyard_lessons += i32::from(card.graveyard_lesson(zone));
            let drawn = zone == ZoneType::Hand && visible.drawn_this_turn(id);
            cards[seat].push(Self::card_data(game, id, zone, card, drawn, adds_types));
        });
        cards
    }

    /// A spell owns characteristics and identity; a copy is never a card.
    fn spell_data(
        game: &Game,
        spell: &crate::state::stack_object::SpellOnStack,
        viewer: Option<&View<'_>>,
        adds_types: bool,
    ) -> SpellData {
        let object = &game.state[spell.object];
        // CR 708.5: only its controller may look at a face-down spell.
        let looked_at = viewer
            .filter(|&viewer| viewer.shares(spell.controller))
            .filter(|_| object.is_face_down())
            .and_then(|_| object.retained_base().0.catalog_id());
        let has_x = spell.announced_costs.has_announced_x(object);
        SpellData {
            object_id: game.observed_object_id(spell.object).0 as i32,
            owner_id: game.state.players[object.owner.0].id.0 as i32,
            registry_key: looked_at.map_or(object.registry_key().0, |id| id.0) as i32,
            is_copy: !object.is_card(),
            has_announced_x: has_x,
            cast_from_graveyard: spell.cast_from == Some(ZoneType::Graveyard),
            effective_mana_value: game.object_mana_value(spell.object),
            characteristics: {
                let (power, toughness) = game.object_pt(spell.object);
                CharacteristicsData {
                    power,
                    toughness,
                    is_ally: object.has_subtype("Ally")
                        || adds_types
                            && game
                                .effective_off_battlefield_subtypes(spell.object)
                                .is_some_and(|all| all.iter().any(|t| t == "Ally")),
                    ..Self::printed_characteristics_data(
                        game,
                        spell.object,
                        object.has_subtype("Lesson"),
                    )
                }
            },
        }
    }

    fn project_permanents(
        &self,
        game: &Game,
        agent_player: PlayerId,
        viewer: Option<&View<'_>>,
    ) -> [Vec<PermanentData>; 2] {
        // Grouped payloads can interleave even at one timestamp. Restore the
        // native record positions before looking up each exact appearance.
        let mut by_record: SmallVec<[Option<&ContinuousEffectData>; 8]> =
            smallvec![None; game.state.effects.iter().len()];
        if !by_record.is_empty() {
            for group in self.shared_effects.iter().flatten() {
                for member in &group.members {
                    // Static player protections follow the native records.
                    if let Some(slot) = by_record.get_mut(member.order) {
                        *slot = Some(&group.effect);
                    }
                }
            }
        }
        let sides = [agent_player, PlayerId((agent_player.0 + 1) % 2)];
        let mut rows = sides
            .map(|player| Vec::with_capacity(game.state.zones.size(ZoneType::Battlefield, player)));
        let ids = sides
            .into_iter()
            .flat_map(|player| game.iter_battlefield_including_phased_out(player));
        let crewers = game.state.turn.crewer_counts(game.history_reads());
        let combat = CombatRow::project(game);
        let cant_be_blocked = game.blocking_restriction();
        let mut limits = [None; 2];
        let mut projections = ActivationProjections::default();
        for (perm_id, characteristics) in game.characteristics_many(ids) {
            let permanent = game.state.permanents[perm_id].as_ref().unwrap();
            let side = usize::from(permanent.controller != agent_player);
            // Check capacity before constructing the large row on this hot path.
            let output = &mut rows[side];
            output.resize_with(output.len() + 1, || {
                Self::permanent_data(
                    game,
                    permanent,
                    &characteristics,
                    &by_record,
                    viewer,
                    if combat.is_empty() {
                        CombatRow::default()
                    } else {
                        combat.get(&perm_id).copied().unwrap_or_default()
                    },
                    cant_be_blocked(perm_id),
                    crewers(permanent.object),
                    &mut projections,
                    &mut limits[permanent.controller.0],
                )
            });
        }
        rows
    }

    fn populate_stack_objects(&mut self, game: &Game, viewer: Option<&View<'_>>) {
        let mut descriptions = TriggerDescriptions::default();
        let adds_types =
            !game.state.stack_objects.is_empty() && game.has_off_battlefield_creature_types();
        self.stack_objects.reserve(game.state.stack_objects.len());
        for object in game.state.stack_objects.iter().rev() {
            self.stack_objects.push(Self::stack_object_data(
                game,
                object,
                viewer,
                &mut descriptions,
                adds_types,
            ));
        }
    }

    /// List a card on `side`, its owner's.
    fn push_public_card(
        &mut self,
        game: &Game,
        id: ObjectId,
        zone: ZoneType,
        side: PlayerId,
        added_colors: u8,
        adds_types: bool,
    ) {
        let (player, cards) = if side.0 == self.agent.player_index as usize {
            (&mut self.agent, &mut self.agent_cards)
        } else {
            (&mut self.opponent, &mut self.opponent_cards)
        };
        let card = VisibleCard::new(game, id, zone, added_colors);
        player.graveyard_lessons += i32::from(card.graveyard_lesson(zone));
        cards.push(Self::card_data(game, id, zone, card, false, adds_types));
    }

    #[allow(clippy::too_many_arguments)]
    fn permanent_data(
        game: &Game,
        permanent: &Permanent,
        characteristics: &Characteristics,
        by_record: &[Option<&ContinuousEffectData>],
        viewer: Option<&View<'_>>,
        combat: CombatRow,
        cant_be_blocked_this_turn: bool,
        crewers_this_turn: u32,
        projections: &mut ActivationProjections,
        limits: &mut Option<ActivationLimits>,
    ) -> PermanentData {
        let live = &game.state[permanent.object];
        let face_down = live.is_face_down();
        let turn = &game.state.turn;
        let entry = Timestamp::entered_at(permanent.id);
        let (object, copy_timestamp) = game.copiable_object_with_timestamp(permanent.object);
        let face = object.definition_id;
        let resolution_counts = |abilities| {
            let counts = &turn.ability_resolutions_this_turn;
            if counts.is_empty() {
                Vec::new()
            } else {
                counts
                    .range(abilities)
                    .map(|(key, count)| (key.slot.index(), count))
                    .collect()
            }
        };
        let printed_abilities = AbilityKey::printed(permanent.object, face, 0)
            ..=AbilityKey::printed(permanent.object, face, usize::MAX);
        let activated_abilities = AbilityKey::activated(permanent.object, face, 0)
            ..=AbilityKey::activated(permanent.object, face, usize::MAX);
        let (exhausted_abilities, power_up_activations) = if permanent.spent_abilities().is_empty()
        {
            (0, 0)
        } else {
            characteristics.spent_activation_counts(permanent, face)
        };
        let (projected, used_abilities) = if characteristics.activated_abilities.is_empty() {
            (Default::default(), Vec::new())
        } else {
            let limits =
                *limits.get_or_insert_with(|| game.activation_limits(permanent.controller));
            let used = characteristics
                .activated_abilities
                .iter()
                .enumerate()
                .filter(|(_, ability)| game.activation_used(permanent, ability, limits))
                .map(|(index, _)| index)
                .collect();
            let projected = visible_activations(characteristics)
                .map(|entry| projections.project(&entry.ability))
                .unzip();
            (projected, used)
        };
        let (
            (remaining_activations, remaining_activated_abilities),
            (granted_mana_activations, granted_mana_abilities),
        ) = if characteristics.abilities_lost {
            (projected, Default::default())
        } else {
            (Default::default(), projected)
        };
        let changed_colors = Color::bits(&characteristics.colors) != object.color_bits();
        let show_colors = changed_colors
            || crate::cards::content_pack::shows_prototype(
                object.definition_id,
                object.mana_cost.as_ref(),
            );
        let mut exile_if_dies_this_turn = false;
        let indices = game.state.effects.indices_on(permanent.object);
        let mut effects = Vec::with_capacity(indices.len());
        for &i in indices {
            exile_if_dies_this_turn |=
                Game::exiles_instead_of_dying(&game.state.effects.as_slice()[i]);
            effects.push(by_record[i].expect("projected effect record").clone());
        }
        // Ally is a creature type, Lesson is a spell type.
        let mut is_ally = characteristics.has_all_creature_types();
        let mut is_lesson = false;
        for subtype in &characteristics.subtypes {
            match subtype.as_str() {
                "Ally" => is_ally = true,
                "Lesson" => is_lesson = true,
                _ => {}
            }
        }
        let mut hexproof_from = Vec::new();
        let mut cant_be_targeted_by = Vec::new();
        let mut protection_from = Vec::new();
        let mut landwalk = Vec::new();
        let player_id = |seat: PlayerId| game.state.players[seat.0].id.0 as usize;
        for ability in &characteristics.static_abilities {
            use crate::state::card::StaticAbility;
            match ability {
                StaticAbility::HexproofFrom(quality) => {
                    hexproof_from.push(quality.wire_label(player_id))
                }
                StaticAbility::Protection(quality) => {
                    protection_from.push(quality.wire_label(player_id))
                }
                StaticAbility::Landwalk(predicate) => landwalk.push(
                    crate::agent::ability_description::landwalk_description(predicate),
                ),
                StaticAbility::CantBeTargetedBy {
                    quality,
                    opponents_only,
                    spells_only,
                    permanents: None,
                } => {
                    let mut label = quality.wire_label(player_id);
                    if *opponents_only {
                        label.push_str(", opponents only");
                    }
                    if *spells_only {
                        label.push_str(", spells only");
                    }
                    cant_be_targeted_by.push(label);
                }
                _ => {}
            }
        }
        let mut counters_put_this_turn = Vec::new();
        let mut opponent_counters_put_this_turn = Vec::new();
        if !turn.counters_put_this_turn.is_empty() {
            for (by, kind) in turn.counters_put_entries(permanent.object) {
                let kinds = if by == permanent.controller {
                    &mut counters_put_this_turn
                } else {
                    &mut opponent_counters_put_this_turn
                };
                kinds.push(kind.name().to_string());
            }
        }
        let (targeted_by_controller, targeted_by_opponent) = if turn.targeted_this_turn.is_empty() {
            (false, false)
        } else {
            (
                turn.targeted_by(permanent.object, permanent.controller),
                turn.targeted_by(permanent.object, PlayerId(1 - permanent.controller.0)),
            )
        };
        permanent::PermanentData {
            chosen: match viewer.map_or_else(
                || permanent.chosen.as_deref(),
                |v| v.permanent_chosen(permanent),
            ) {
                Some(crate::state::permanent::ValueChoice::Objects(_)) => None,
                choice => choice.cloned(),
            },
            back_face_up: default_content_pack().back_face_up(&object),
            front_mana_value: (object.front_face_mana_cost_applies()
                || game.state.zones.melded_card(permanent.object).is_some())
            .then(|| game.object_mana_value(permanent.object)),
            color_sources: if changed_colors {
                game.color_source_names(
                    Some(&characteristics.name),
                    characteristics.color_origins.iter().copied(),
                )
            } else {
                Vec::new()
            },
            colors: show_colors.then(|| {
                characteristics
                    .colors
                    .iter()
                    .map(|c| format!("{c:?}"))
                    .collect()
            }),
            keyword_counter_timestamps: if permanent.keyword_counter_timestamps.is_empty() {
                BTreeMap::new()
            } else {
                permanent
                    .keyword_counter_timestamps
                    .iter()
                    .map(|(kind, timestamp)| (kind.name().to_string(), timestamp.0 as i32))
                    .collect()
            },
            transforms: permanent.transforms,
            id: permanent.id.0 as i32,
            registry_key: if !face_down && copy_timestamp.is_none() {
                face.catalog_id()
            } else if let Some(viewer) = viewer {
                viewer.observed_permanent_definition(permanent)
            } else {
                game.observed_source_definition(permanent.object)
            }
            .map_or(-1, |id| id.0 as i32),
            controller_id: game.state.players[permanent.controller.0].id.0 as i32,
            tapped: permanent.tapped,
            damage: permanent.damage,
            is_summoning_sick: permanent.without_continuous_control
                && characteristics.restricted_by_summoning_sickness(),
            plus1_counters: permanent.counter_count(CounterKind::PlusOnePlusOne),
            exile_if_dies_this_turn,
            blocked: combat.blocked,
            entry_controller_id: permanent
                .control_differs_from_entry
                .then(|| game.state.players[permanent.entry_controller().0].id.0 as i32),
            first_strike_participant: combat.first_strike,
            dealt_combat_damage: permanent.history.dealt_combat(),
            attacking: permanent.attacking,
            exhausted_abilities,
            power_up_activations,
            phased_out: permanent.phased_out,
            designations: if permanent.designations.bits() == 0 {
                Vec::new()
            } else {
                permanent
                    .designations
                    .iter()
                    .map(|d| d.name().to_string())
                    .collect()
            },
            noted_mana_types: permanent.noted_mana_types,
            class_level: permanent.class_level,
            chosen_modes: permanent.chosen_mode_indices().collect(),
            loyalty_activated_this_turn: permanent.loyalty_activated_this_turn,
            further_loyalty_activations_this_turn: permanent.further_loyalty_activations_this_turn,
            once_triggers_used: permanent.spent_triggers().len() as i32,
            once_each_turn_used: if turn.ability_uses_this_turn.is_empty() {
                0
            } else {
                turn.ability_uses_this_turn
                    .range(AbilityKey::printed(permanent.object, CardDefId(0), 0)..)
                    .take_while(|(key, _)| key.source == permanent.object)
                    .filter(|(key, _)| match key.set {
                        AbilitySet::Printed(printed) => printed == face,
                        AbilitySet::Acquired(_) => true,
                    })
                    .count() as i32
            },
            granted_firebending: i32::from(characteristics.firebending),
            toxic: characteristics.toxic_value() as u32,
            temp_subtypes: characteristics
                .added_subtypes
                .iter()
                .map(ToString::to_string)
                .collect(),
            cant_be_blocked_this_turn,
            is_animated: characteristics.is_animated,
            has_exile_link: game.state.exile_links.iter().any(|link| {
                link.held_by_source()
                    && link.source == permanent.object
                    && game.state.zones.zone_of(link.exiled_object) == Some(ZoneType::Exile)
            }),
            counters: if permanent.counters.is_empty() {
                BTreeMap::new()
            } else {
                permanent
                    .counters
                    .iter()
                    .filter(|(kind, _)| *kind != CounterKind::PlusOnePlusOne)
                    .map(|(kind, count)| (kind.name().to_string(), count))
                    .collect()
            },
            counters_put_this_turn,
            opponent_counters_put_this_turn,
            targeted_this_turn: targeted_by_controller,
            opponent_targeted_this_turn: targeted_by_opponent,
            // An enchanted player is named by its player id, which shares
            // the object reference space (CR 303.4, 702.5d).
            attached_to: permanent
                .attached_to
                .and_then(|attachment| match attachment {
                    // A host that left while a cost was paid or mid-resolution
                    // is gone before state-based actions unattach this
                    // (CR 400.7, 704.3).
                    AttachmentTarget::Permanent(object) => game
                        .lookup_current_permanent(object)
                        .ok()
                        .and_then(|_| game.object_event_ref(object))
                        .map(|object| object.entity.0 as i32),
                    AttachmentTarget::Card(card) => (game.state.zones.zone_of(card)
                        == Some(ZoneType::Graveyard))
                    .then(|| game.object_event_ref(card))
                    .flatten()
                    .map(|object| object.entity.0 as i32),
                    AttachmentTarget::Player(seat) => {
                        Some(game.state.players[seat as usize].id.0 as i32)
                    }
                }),
            name: characteristics
                .name_set
                .then(|| characteristics.name.to_string()),
            // All creature types is projected by its shared-effect row.
            creature_types: characteristics.creature_types_set.then(|| {
                characteristics
                    .creature_types
                    .listed()
                    .iter()
                    .map(ToString::to_string)
                    .collect()
            }),
            is_granted_land: characteristics.is_land() && !object.types.is_land(),
            attacked_permanent: combat.attacked_permanent,
            blocking: if permanent.attacking {
                None
            } else {
                combat.blocking
            },
            hexproof_from,
            cant_be_targeted_by,
            protection_from,
            landwalk,
            abilities_lost: characteristics.abilities_lost,
            remaining_activated_abilities,
            remaining_activations,
            granted_mana_abilities,
            granted_mana_activations,
            face_down,
            dealt_damage_this_turn: permanent.history.taken_this_turn(),
            damage_received_this_turn: turn.damage_received_by(permanent.object),
            crewers_this_turn,
            has_dealt_damage: permanent.history.dealt_damage(),
            has_dealt_damage_this_turn: permanent.history.dealt_this_turn(),
            tapped_this_turn: permanent.history.tapped_this_turn(),
            attacked_this_turn: !turn.attacks_this_turn.is_empty()
                && turn.attack_count(permanent.object) > 0,
            cast_with: permanent
                .spell_entry
                .as_deref()
                .filter(|_| !face_down)
                .and_then(|entry| entry.cast_keyword)
                .map(|keyword| format!("{keyword:?}")),
            kicked: !face_down
                && permanent
                    .spell_entry
                    .as_deref()
                    .is_some_and(|entry| entry.announced_costs.has_optional_additional_cost()),
            entered_this_turn: permanent.entered_this_turn(turn.turn_number),
            combat_damage_to_players: if turn.combat_hit_sources.is_empty() {
                Vec::new()
            } else {
                turn.combat_players(permanent.object)
                    .into_iter()
                    .map(|p| p.0)
                    .collect()
            },
            damaged_permanents: if turn.damage_pairs.is_empty() {
                Vec::new()
            } else {
                let ids = turn
                    .damage_pairs
                    .recipients(permanent.object)
                    .filter_map(|target| game.lookup_current_permanent(target).ok());
                sorted_public_ids(game, ids)
            },
            crewed_vehicles: if turn.crewed_this_turn.is_empty() {
                Vec::new()
            } else {
                let ids = turn
                    .crewed_vehicles(permanent.object)
                    .filter_map(|vehicle| game.state.permanent_of(vehicle));
                sorted_public_ids(game, ids)
            },
            saddled_mounts: if turn.saddled_this_turn.is_empty() {
                Vec::new()
            } else {
                let ids = turn
                    .saddled_mounts(permanent.object)
                    .filter_map(|mount| game.state.permanent_of(mount));
                sorted_public_ids(game, ids)
            },
            chosen_permanents: if let Some(ValueChoice::Objects(objects)) =
                permanent.chosen.as_deref()
            {
                let ids = objects
                    .iter()
                    .filter_map(|&object| game.state.permanent_of(object));
                sorted_public_ids(game, ids)
            } else {
                Vec::new()
            },
            ability_resolutions: resolution_counts(printed_abilities),
            activation_resolutions: resolution_counts(activated_abilities),
            used_abilities,
            effects,
            timestamp: (permanent.timestamp != entry).then_some(permanent.timestamp.0 as i32),
            copy: (viewer.is_some() || !face_down)
                .then(|| object.copy())
                .flatten()
                .map(|copy| CopyData::new(copy, copy_timestamp.unwrap_or(entry).0 as i32)),
            // A manifest alias persists after turning face up (CR 708.2).
            object_id: Some(
                if permanent.entered_face_down || face_down {
                    permanent.id
                } else {
                    live.id
                }
                .0 as i32,
            ),
            owner_id: game.state.players[live.owner.0].id.0 as i32,
            is_token: !live.is_card(),
            characteristics: permanent::CharacteristicsData {
                name: characteristics.name.to_string(),
                text_box: Arc::clone(&object.text_box),
                power: characteristics.power,
                toughness: characteristics.toughness,
                printed_loyalty: object.loyalty,
                printed_defense: object.defense,
                is_legendary: characteristics.is_legendary,
                is_ally,
                is_lesson,
                ward_cost: ward_value(characteristics.ward.as_ref()),
                ward_life: ward_life(characteristics.ward.as_ref()),
                ward_program: ward_program(characteristics.ward.as_ref()),
                kicker_cost: object
                    .optional_cost()
                    .map(|cost| i32::from(cost.mana_value))
                    .unwrap_or(0),
                card_types: CardTypeData::from_types(&characteristics.types),
                keywords: KeywordData::from_keywords(&characteristics.keywords),
                mana_cost: object.mana_cost.clone().unwrap_or_default(),
            },
        }
    }

    fn off_board_colors(game: &Game, id: ObjectId, bits: u8) -> (Option<Vec<String>>, Vec<String>) {
        if bits == 0 {
            return (None, Vec::new());
        }
        let colors = Color::COLORS
            .into_iter()
            .filter(|color| bits & color.bit() != 0)
            .map(|color| format!("{color:?}"))
            .collect();
        (Some(colors), game.global_color_sources(id))
    }

    fn card_data(
        game: &Game,
        id: ObjectId,
        zone: ZoneType,
        card: VisibleCard,
        drawn_this_turn: bool,
        adds_types: bool,
    ) -> CardData {
        let (colors, color_sources) = Self::off_board_colors(game, id, card.color_override);
        let mut characteristics = Self::printed_characteristics_data(game, id, card.is_lesson);
        (characteristics.power, characteristics.toughness) = card.power_toughness;
        characteristics.is_ally |= adds_types
            && game
                .effective_off_battlefield_subtypes(id)
                .is_some_and(|subtypes| subtypes.iter().any(|t| t == "Ally"));
        if game.state[id].kind() == crate::state::game_object::ObjectKind::Emblem {
            characteristics.name = game.unnamed_label(id).into();
            let (definition, face) = game.state[id].retained_base();
            characteristics.text_box = Arc::clone(&face.text_box);
            if default_content_pack().stable_key(definition) == Some("emblem.the_ring") {
                // CR 701.54c. Each printed line is one successive ability.
                let count = game.state.players[game.state[id].owner.0].ring_temptations;
                if let Some((end, _)) = face
                    .text_box
                    .match_indices('\n')
                    .nth(count.saturating_sub(1) as usize)
                {
                    characteristics.text_box = face.text_box[..end].into();
                }
            }
        }
        CardData {
            characteristics,
            zone,
            owner_id: game.state.players[game.state[id].owner.0].id.0 as i32,
            id: card.id,
            registry_key: if zone == ZoneType::Command {
                game.state[id].retained_base().0 .0 as i32
            } else {
                card.registry_key
            },
            is_token: card.is_token,
            face_down: game.is_face_down_in_exile(id)
                || (zone == ZoneType::Command && game.state[id].is_face_down()),
            cast_permissions: card.cast_permissions,
            x: None,
            graveyard_rank: 0,
            from_battlefield_this_turn: card.arrival == Some(GraveyardArrival::Battlefield),
            put_into_graveyard_this_turn: card.arrival.is_some(),
            discarded_this_turn: card.arrival == Some(GraveyardArrival::Discarded),
            drawn_this_turn,
            counters: card.counters,
            chosen_creature_type: match &card.chosen {
                Some(ValueChoice::CreatureType(name)) => Some(name.clone()),
                _ => None,
            },
            chosen: card.chosen,
            colors,
            color_sources,
        }
    }

    fn printed_characteristics_data(
        game: &Game,
        object_id: ObjectId,
        is_lesson: bool,
    ) -> CharacteristicsData {
        let record = &game.state[object_id];
        let object: &crate::state::card::PrintedCharacteristics = if record.is_face_down()
            && game.state.zones.zone_of(object_id) == Some(ZoneType::Command)
        {
            record.retained_base().1
        } else {
            record
        };
        Self::printed_face_data(object, is_lesson)
    }

    pub(super) fn printed_face_data(
        object: &crate::state::card::PrintedCharacteristics,
        is_lesson: bool,
    ) -> CharacteristicsData {
        CharacteristicsData {
            name: object.name.to_string(),
            text_box: Arc::clone(&object.text_box),
            power: object.power.unwrap_or(0),
            toughness: object.toughness.unwrap_or(0),
            printed_loyalty: object.loyalty,
            printed_defense: object.defense,
            is_legendary: object.is_legendary(),
            is_ally: object.has_subtype("Ally"),
            is_lesson,
            ward_cost: ward_value(object.ward()),
            ward_life: ward_life(object.ward()),
            ward_program: ward_program(object.ward()),
            kicker_cost: object
                .optional_cost()
                .map(|cost| i32::from(cost.mana_value))
                .unwrap_or(0),
            card_types: CardTypeData::from_types(&object.types),
            keywords: KeywordData::from_keywords(&object.keywords),
            mana_cost: object.mana_cost.clone().unwrap_or_default(),
        }
    }

    fn stack_object_data<'a>(
        game: &Game,
        stack_object: &'a StackObject,
        viewer: Option<&View<'_>>,
        descriptions: &mut TriggerDescriptions<'a>,
        adds_types: bool,
    ) -> StackObjectData {
        let source = stack_object.source_object();
        let shown_source = source.is_some()
            && (viewer.is_some()
                || source.is_some_and(|source| {
                    Self::public_card_zone(game, source).is_some()
                        || game.object_lki(source).is_some()
                }));
        let source_power = game.stack_source_power(stack_object);
        let paid_amount = game.stack_paid_amount(stack_object).map(|(_, value)| value);
        // A cast still being announced has no receipt yet, but its route
        // already names the keyword it is cast with.
        let cast_with = match stack_object {
            StackObject::Spell(spell) => spell
                .spent
                .cast_keyword()
                .or_else(|| game.pending_spell_cast_keyword(spell.object)),
            _ => None,
        };
        let harmonizing = cast_with == Some(PlayKeyword::Harmonize);
        let (colors, color_sources) = match stack_object {
            StackObject::Spell(spell) => {
                let mut bits = game.color_override_bits(spell.object, game.global_added_colors());
                if spell.profile == SpellProfile::Prototype {
                    bits |= game.state[spell.object].color_bits();
                }
                Self::off_board_colors(game, spell.object, bits)
            }
            _ => (None, Vec::new()),
        };
        StackObjectData {
            paid_amount,
            mana_spent: match stack_object {
                StackObject::Spell(spell) => spell.spent.total(),
                _ => 0,
            },
            combat_damage_to_players: match stack_object {
                StackObject::ActivatedAbility(a) => game
                    .state
                    .turn
                    .combat_players(a.source_object())
                    .into_iter()
                    .map(|p| p.0)
                    .collect(),
                _ => Vec::new(),
            },
            source_power,
            ability_resolutions: match stack_object {
                StackObject::TriggeredAbility(a) => a.ability_key(),
                StackObject::ActivatedAbility(a) => a.ability_key(),
                StackObject::Spell(_) => None,
            }
            .and_then(|key| game.state.turn.ability_resolutions_this_turn.get(&key))
            .unwrap_or(0),
            description: viewer
                .and_then(|viewer| match stack_object {
                    StackObject::Spell(spell) => {
                        let card = &game.state[spell.object];
                        let mut details = Vec::new();
                        if spell.bound.mode_count() > 1 {
                            use super::ability_description::effects_description;
                            details.push(if spell.bound.has_splice() {
                                effects_description(&spell.bound.displayed())
                            } else {
                                spell
                                    .bound
                                    .segments()
                                    .iter()
                                    .map(|segment| effects_description(segment.effects()))
                                    .collect::<Vec<_>>()
                                    .join(". ")
                            });
                        }
                        if spell.answers.divisions.iter().any(|&amount| amount > 0) {
                            details.push(super::effect_execution::division_description(
                                viewer,
                                &spell.answers.chosen,
                                &spell.answers.divisions,
                            ));
                        }
                        // A face-down spell shows no name to label it by.
                        if card.is_face_down() {
                            return Some(if viewer.shares(spell.controller) {
                                format!("{} (face down)", card.retained_base().1.name)
                            } else {
                                "Face-down spell".to_string()
                            });
                        }
                        (!details.is_empty())
                            .then(|| format!("{} — {}", card.name, details.join("; ")))
                    }
                    StackObject::ActivatedAbility(a) => Some(
                        super::ability_description::effects_description(&a.bound.displayed()),
                    ),
                    StackObject::TriggeredAbility(a) => {
                        let mut text = descriptions.stacked(viewer, a);
                        if let Some(event) = a
                            .context
                            .and_then(|target| game.trigger_event_label(target, viewer))
                        {
                            text.push_str(&event);
                        }
                        Some(text)
                    }
                })
                .map(|description| match source_power {
                    Some(power) => format!("{description} (source power {power})"),
                    None => description,
                })
                .map(|description| match paid_amount {
                    Some(amount) => format!("{description} (from what paid its cost: {amount})"),
                    None => description,
                }),
            stack_object_id: stack_object.id().0 as i32,
            kind: match stack_object {
                StackObject::Spell(_) => StackObjectKindData::Spell,
                StackObject::ActivatedAbility(_) => StackObjectKindData::ActivatedAbility,
                StackObject::TriggeredAbility(_) => StackObjectKindData::TriggeredAbility,
            },
            controller_id: game.state.players[stack_object.controller().0].id.0 as i32,
            source_card_registry_key: if shown_source {
                stack_object
                    .source_card_registry_key()
                    .map_or(-1, |key| key.0 as i32)
            } else {
                -1
            },
            source_permanent_id: match stack_object {
                StackObject::ActivatedAbility(_) if !shown_source => None,
                StackObject::ActivatedAbility(ability) => game
                    .object_event_ref(ability.source_object())
                    .map(|object| object.entity.0 as i32),
                StackObject::TriggeredAbility(ability) => ability
                    .source_lki
                    .as_ref()
                    .map(|lki| lki.presentation_id.0 as i32),
                _ => None,
            },
            chosen_mode: crate::state::ability::single_mode(&stack_object.bound().chosen_modes()),
            ability_index: shown_source
                .then(|| stack_object.ability_index())
                .flatten()
                .map(|index| index as i32),
            x: stack_object.x(),
            granted_keywords: match stack_object {
                StackObject::Spell(spell) => {
                    let keywords = game.spell_keywords(spell.object, spell.controller);
                    (!crate::state::is_zero(&keywords))
                        .then(|| KeywordData::from_keywords(&keywords))
                }
                _ => None,
            },
            cast_with: cast_with.map(|keyword| format!("{keyword:?}")),
            kicked: stack_object.kicked(),
            buyback: matches!(stack_object, StackObject::Spell(spell) if spell.announced_costs.was_buyback_paid()),
            evidence_collected: matches!(stack_object, StackObject::Spell(spell) if spell.announced_costs.was_evidence_collected()),
            cast_condition_met: matches!(stack_object, StackObject::Spell(spell) if spell.cast_condition_met()),
            additional_cost_count: game
                .stack_additional_count(stack_object)
                .map_or(0, |(_, n)| n),
            gift_recipient: match stack_object {
                StackObject::Spell(spell) => spell
                    .gift_recipient
                    .map(|player| game.state.players[player.0].id.0 as i32),
                _ => None,
            },
            phyrexian_paid_with_life: game.stack_compleated_payment(stack_object),
            spliced_cards: match stack_object {
                StackObject::Spell(spell) => spell
                    .announced_costs
                    .spliced()
                    .filter_map(|(id, _)| default_content_pack().definition(id))
                    .map(|definition| definition.printed.name.to_string())
                    .collect(),
                _ => Vec::new(),
            },
            sneak_defender: match stack_object {
                StackObject::Spell(spell) => match spell.sneak_defender {
                    Some(crate::flow::combat::AttackTarget::Player(player)) => {
                        Some(game.state.players[player.0].id.0 as i32)
                    }
                    Some(crate::flow::combat::AttackTarget::Permanent(object)) => game
                        .state
                        .permanent_of(object)
                        .and_then(|id| game.state.permanents[id].as_ref())
                        .map(|permanent| permanent.id.0 as i32),
                    None => None,
                },
                StackObject::ActivatedAbility(a) => {
                    // CR 702.49a: the ninja enters attacking this returned creature's target.
                    match a.paid.returned_attack_target() {
                        Some(crate::flow::combat::AttackTarget::Player(player)) => {
                            Some(game.state.players[player.0].id.0 as i32)
                        }
                        Some(crate::flow::combat::AttackTarget::Permanent(object)) => game
                            .state
                            .permanent_of(object)
                            .and_then(|id| game.state.permanents[id].as_ref())
                            .map(|permanent| permanent.id.0 as i32),
                        None => None,
                    }
                }
                _ => None,
            },
            from_prepared: matches!(stack_object, StackObject::Spell(spell) if spell.from_prepared),
            flash_cleanup_sacrifice: matches!(stack_object, StackObject::Spell(spell) if spell.flash_cleanup_sacrifice),
            flashback: matches!(stack_object, StackObject::Spell(spell)
                if spell.leave_stack == LeaveStack::Exile && !harmonizing),
            chosen_creature_type: match stack_object {
                StackObject::ActivatedAbility(a) => a.paid.creature_type().map(str::to_owned),
                StackObject::Spell(spell) => spell.spent.creature_type().map(str::to_owned),
                _ => None,
            },
            colors,
            color_sources,
            spell: match stack_object {
                StackObject::Spell(spell) => {
                    Some(Self::spell_data(game, spell, viewer, adds_types))
                }
                _ => None,
            },
            targets: stack_object
                .targets()
                .iter()
                .filter_map(|target| Self::stack_target_data(game, *target))
                .collect(),
        }
    }

    fn stack_target_data(game: &Game, target: Target) -> Option<StackTargetData> {
        match target {
            Target::Player(player) => Some(StackTargetData {
                kind: StackTargetKindData::Player,
                player_id: Some(game.state.players[player.0].id.0 as i32),
                permanent_id: None,
                stack_object_id: None,
                card_id: None,
            }),
            Target::Permanent(permanent_id) => {
                let permanent = game.state.permanents[permanent_id].as_ref()?;
                Some(StackTargetData {
                    kind: StackTargetKindData::Permanent,
                    player_id: None,
                    permanent_id: Some(permanent.id.0 as i32),
                    stack_object_id: None,
                    card_id: None,
                })
            }
            Target::GraveyardCard(object) | Target::ExiledCard(object) => Some(StackTargetData {
                kind: StackTargetKindData::Card,
                player_id: None,
                permanent_id: None,
                stack_object_id: None,
                card_id: Some(game.state.object(object).ok()?.id.0 as i32),
            }),
            Target::StackSpell(_) | Target::StackAbility(_) => {
                let index = game.stack_index_of(target)?;
                Some(StackTargetData {
                    kind: StackTargetKindData::StackObject,
                    player_id: None,
                    permanent_id: None,
                    stack_object_id: Some(game.state.stack_objects[index].id().0 as i32),
                    card_id: None,
                })
            }
        }
    }

    fn zone_from_index(index: usize) -> ZoneType {
        match index {
            0 => ZoneType::Library,
            1 => ZoneType::Hand,
            2 => ZoneType::Battlefield,
            3 => ZoneType::Graveyard,
            4 => ZoneType::Stack,
            5 => ZoneType::Exile,
            6 => ZoneType::Command,
            _ => unreachable!("invalid zone index: {index}"),
        }
    }

    /// Viewer-safe event rows. Hidden-to-hidden moves retain the zones and
    /// controller but omit the card slot for viewers who cannot see it.
    /// A face-down battlefield source is named by its permanent (CR 708.2)
    /// and names no object when it moves to a hidden zone.
    pub(crate) fn event_data(viewer: &View<'_>, event: &GameEvent) -> Vec<EventData> {
        let game = viewer.game;
        use crate::flow::event::DamageTarget;
        use EventEntity::{Card, Object, Player};

        let source_entity = |object| game.hidden_card_alias(object).map_or(Card(object), Object);
        match event {
            GameEvent::PermanentSacrificed { .. }
            | GameEvent::PermanentChampioned { .. }
            | GameEvent::Bent { .. } => Vec::new(),
            GameEvent::CardRevealed { owner, definition } => vec![Self::build_event_data(
                EventType::CardRevealed,
                Some(EventEntity::Definition(*definition)),
                None,
                0,
                Some(*owner),
            )],
            GameEvent::CardMoved {
                object_id,
                departed,
                from,
                to,
                controller,
                face_down,
                public_source,
                ..
            } => {
                let hidden = *face_down
                    || (from.is_none() && *to == ZoneType::Hand)
                    || (!to.is_public()
                        && ((!*public_source && !viewer.shares(*controller))
                            || departed
                                .and_then(|object| game.hidden_card_alias(object))
                                .is_some()));
                let mut data = Self::build_event_data(
                    EventType::CardMoved,
                    (!hidden).then_some(Card(*object_id)),
                    None,
                    0,
                    Some(*controller),
                );
                data.from_zone = from.map_or(-1, |zone| zone as i32);
                data.to_zone = *to as i32;
                vec![data]
            }
            GameEvent::DamageDealt {
                source,
                target,
                amount,
                ..
            } => {
                let target_entity = Some(match *target {
                    DamageTarget::Player(p) => EventEntity::Player(p),
                    DamageTarget::Permanent(p) => EventEntity::Permanent(p),
                });
                vec![Self::build_event_data(
                    EventType::DamageDealt,
                    source.map(source_entity),
                    target_entity,
                    *amount as i32,
                    None,
                )]
            }
            GameEvent::LifeChanged {
                player, old, new, ..
            } => vec![Self::build_event_data(
                EventType::LifeChanged,
                Some(EventEntity::Player(*player)),
                Some(EventEntity::Player(*player)),
                new - old,
                None,
            )],
            GameEvent::SpellCast { object_id, .. } => vec![Self::card_event_data(
                EventType::SpellCast,
                *object_id,
                PlayerId(0),
            )],
            // A copy shows as its own stack entry; it was not cast.
            GameEvent::SpellCopied { .. } => Vec::new(),
            GameEvent::SpellResolved { object_id } => vec![Self::card_event_data(
                EventType::SpellResolved,
                *object_id,
                PlayerId(0),
            )],
            GameEvent::SpellCountered { object_id, .. } => vec![Self::card_event_data(
                EventType::SpellCountered,
                *object_id,
                PlayerId(0),
            )],
            GameEvent::AbilityCountered {
                source_object,
                controller,
                ..
            } => vec![Self::build_event_data(
                EventType::AbilityCountered,
                source_object.map(source_entity),
                None,
                0,
                Some(*controller),
            )],
            GameEvent::AbilityTriggered {
                source_object,
                controller,
                ..
            } => vec![Self::build_event_data(
                EventType::AbilityTriggered,
                source_object.map(source_entity),
                None,
                0,
                Some(*controller),
            )],
            GameEvent::CombatAttackersDeclared {
                player,
                defender,
                attackers,
                permanent_defenders,
            } => attackers
                .iter()
                .map(|attacker| {
                    Self::build_event_data(
                        EventType::CombatAttackersDeclared,
                        Some(Object(*attacker)),
                        Some(
                            permanent_defenders
                                .as_deref()
                                .into_iter()
                                .flatten()
                                .find(|(a, _)| a == attacker)
                                .map_or(Player(*defender), |(_, object)| Object(*object)),
                        ),
                        0,
                        Some(*player),
                    )
                })
                .collect(),
            GameEvent::BlockersDeclared { assignments } => assignments
                .iter()
                .flat_map(|(attacker, blockers)| {
                    blockers.iter().map(|blocker| {
                        Self::build_event_data(
                            EventType::BlockersDeclared,
                            Some(Object(*attacker)),
                            Some(Object(*blocker)),
                            0,
                            None,
                        )
                    })
                })
                .collect(),
            GameEvent::CombatDamageDealt {
                source,
                target,
                amount,
            } => vec![Self::build_event_data(
                EventType::CombatDamageDealt,
                Some(Object(*source)),
                Some(match target {
                    EventSubject::Object(target) => Object(*target),
                    EventSubject::Player(player) => Player(*player),
                }),
                *amount as i32,
                None,
            )],
            GameEvent::PermanentsDied { objects } => objects
                .iter()
                .map(|object| {
                    Self::build_event_data(
                        EventType::PermanentsDied,
                        Some(Object(*object)),
                        None,
                        objects.len() as i32,
                        None,
                    )
                })
                .collect(),
            GameEvent::TurnStarted {
                player,
                turn_number,
            } => vec![Self::build_event_data(
                EventType::TurnStarted,
                Some(EventEntity::Player(*player)),
                None,
                *turn_number as i32,
                Some(*player),
            )],
            GameEvent::Voted { player, object } => vec![Self::build_event_data(
                EventType::Voted,
                Some(EventEntity::Player(*player)),
                game.object_event_ref(*object).map(Object),
                0,
                Some(*player),
            )],
            // Internal trigger-plumbing events; the underlying state changes
            // are already visible via CardMoved / permanent state. A loyalty
            // activation is its stack row and the player's turn-state count.
            GameEvent::CardDrawn { .. }
            | GameEvent::LoyaltyAbilityActivated { .. }
            | GameEvent::CrimeCommitted { .. }
            | GameEvent::AbilityActivated { .. }
            | GameEvent::DeathBatch { .. }
            | GameEvent::Simultaneous { .. }
            | GameEvent::BatchBreak
            | GameEvent::PermanentTapped { .. }
            | GameEvent::PermanentUntapped { .. }
            | GameEvent::PermanentTransformed { .. }
            | GameEvent::PermanentTurnedFaceUp { .. }
            | GameEvent::DoorUnlocked { .. }
            | GameEvent::PermanentAttached { .. }
            | GameEvent::ControlChanged { .. }
            | GameEvent::MonarchChanged { .. }
            | GameEvent::DayNightChanged { .. }
            | GameEvent::PermanentTargeted { .. }
            | GameEvent::PlayerTargeted { .. }
            | GameEvent::SpellTargeted { .. }
            | GameEvent::CardsLeftGraveyard { .. }
            | GameEvent::CardsExiled { .. }
            | GameEvent::CardsPutIntoLibrary { .. }
            | GameEvent::CardsDiscarded { .. }
            | GameEvent::PermanentDealtDamage { .. }
            | GameEvent::ExiledCardPlayed { .. }
            | GameEvent::LandPlayed { .. }
            | GameEvent::LandPlayedOutsideHand { .. }
            | GameEvent::CombatDamageToPlayers { .. }
            | GameEvent::CombatDamageTotals { .. }
            | GameEvent::LibrarySearched { .. }
            | GameEvent::CountersPut { .. }
            | GameEvent::PlayerCountersPut { .. }
            | GameEvent::LastCounterRemoved { .. }
            | GameEvent::ClassLevelGained { .. }
            | GameEvent::BecameMonstrous { .. }
            | GameEvent::PermanentSaddled { .. }
            | GameEvent::CreatureEnlisted { .. }
            | GameEvent::Explored { .. }
            | GameEvent::Scried { .. }
            | GameEvent::Proliferated { .. }
            | GameEvent::FacedDilemma { .. }
            | GameEvent::CoinFlipped { .. }
            | GameEvent::DieRolled { .. }
            | GameEvent::Surveilled { .. }
            | GameEvent::ManifestedDread { .. }
            | GameEvent::Connived { .. }
            | GameEvent::RingTempted { .. }
            | GameEvent::Discovered { .. }
            | GameEvent::Investigated { .. }
            | GameEvent::Foraged { .. }
            | GameEvent::CollectedEvidence { .. }
            | GameEvent::SolvedCase { .. }
            | GameEvent::GaveGift { .. }
            | GameEvent::AttackersDeclared { .. }
            | GameEvent::AttackersUnblocked { .. }
            | GameEvent::BlocksAssigned(_)
            | GameEvent::CardCycled { .. }
            | GameEvent::CardPlotted { .. }
            | GameEvent::CrewsOrSaddles { .. }
            | GameEvent::StepStarted { .. } => Vec::new(),
        }
    }

    fn card_event_data(event_type: EventType, object: ObjectId, controller: PlayerId) -> EventData {
        Self::build_event_data(
            event_type,
            Some(EventEntity::Card(object)),
            None,
            0,
            Some(controller),
        )
    }

    fn build_event_data(
        event_type: EventType,
        source: Option<EventEntity>,
        target: Option<EventEntity>,
        amount: i32,
        controller: Option<PlayerId>,
    ) -> EventData {
        let (source_kind, source_id, source_incarnation) = Self::event_entity(source);
        let (target_kind, target_id, target_incarnation) = Self::event_entity(target);

        EventData {
            event_type: event_type as i32,
            source_kind,
            source_id,
            target_kind,
            target_id,
            amount,
            controller_id: controller.map_or(-1, |player| player.0 as i32),
            from_zone: -1,
            to_zone: -1,
            source_incarnation,
            target_incarnation,
        }
    }

    fn event_entity(entity: Option<EventEntity>) -> (i32, i32, i32) {
        match entity {
            Some(EventEntity::Card(object)) => {
                (EventEntityKind::Card as i32, object.slot() as i32, -1)
            }
            Some(EventEntity::Permanent(permanent)) => {
                (EventEntityKind::Permanent as i32, permanent.0 as i32, -1)
            }
            Some(EventEntity::Player(player)) => {
                (EventEntityKind::Player as i32, player.0 as i32, -1)
            }
            Some(EventEntity::Object(object)) => (
                EventEntityKind::Object as i32,
                object.entity.0 as i32,
                object.incarnation as i32,
            ),
            Some(EventEntity::Definition(definition)) => {
                (EventEntityKind::Definition as i32, definition.0 as i32, -1)
            }
            None => (EventEntityKind::None as i32, -1, -1),
        }
    }

    fn action_option<'a>(
        visible: &View<'a>,
        action: &Action,
        trigger: Option<(&'a PendingTrigger, usize)>,
        descriptions: &mut TriggerDescriptions<'a>,
        taps: Option<&crate::flow::payment::HelpTapChoices<'_>>,
    ) -> ActionOption {
        let (trigger, frame) = trigger.unzip();
        let game = visible.game;
        let (name_index, name_definition, name_group, name_group_artifact_only) = match (
            action,
            game.state.suspended_decision.as_ref().map(|s| &s.decision),
        ) {
            (Action::ChooseMode { mode, .. }, Some(Decision::NameCard { names, scope, .. })) => {
                match names.option(*scope, *mode) {
                    Some(NameOption::Group(group)) => {
                        (None, None, Some(names.bounds(group)), group.artifact_only())
                    }
                    Some(NameOption::Name(row)) => (
                        Some(row),
                        names
                            .get(row)
                            .and_then(|candidate| candidate.definition)
                            .map(|id| id.0),
                        None,
                        false,
                    ),
                    None => (None, None, None, false),
                }
            }
            _ => (None, None, None, false),
        };
        let profile = action.spell_profile();
        let route = game.resolved_play_route(action);
        let (play_route, route_mana_value, quota_type) = match (action, route) {
            (Action::CastSpell { object, .. } | Action::PlayLand { object, .. }, Some(route)) => {
                let quota = match route {
                    PlayRoute::Static {
                        kind: Some(kind), ..
                    } => Some(kind as u8 + 1),
                    _ => None,
                };
                (
                    game.play_route_code(*object, route),
                    game.route_mana_value(
                        action.player(),
                        *object,
                        profile,
                        route,
                        action.flash_cleanup_sacrifice(),
                    ),
                    quota,
                )
            }
            _ => (None, None, None),
        };
        let mode_index = match action {
            Action::ChooseMode { mode, .. } => Some(*mode),
            _ => None,
        };
        ActionOption {
            spell_profile: spell_profile_code(profile),
            route_mana_value,
            quota_type,
            play_route,
            description: game.action_description_with_trigger(
                visible,
                action,
                trigger,
                descriptions,
                taps,
            ),
            continuation_index: frame.filter(|_| action.player() == visible.viewer),
            action_type: action.action_type(),
            pays_directly: matches!(action, Action::WaterbendTap { .. }),
            is_mana_ability: match action {
                Action::TapForMana { .. } => true,
                Action::ActivateAbility {
                    permanent,
                    ability_index,
                    ..
                } => game
                    .characteristics(*permanent)
                    .activated_abilities
                    .get(*ability_index)
                    .is_some_and(|ability| ability.pays_inline()),
                // CR 605.1a: a hand ability that adds mana and doesn't use the stack.
                Action::ActivateCardAbility {
                    object,
                    player,
                    ability_index,
                } => game.state.card_id(*object).is_some_and(|card| {
                    game.card_ability_in_zone(*player, card, *ability_index)
                        .is_some_and(|ability| ability.is_mana_ability())
                }),
                _ => false,
            },
            announces_x: mode_index.is_some() && game.announces_x(),
            division_amount: match (mode_index, &game.pending_choice) {
                (Some(amount), Some(crate::flow::game::PendingChoice::DivideAmount { .. })) => {
                    i32::try_from(amount).ok()
                }
                _ => None,
            },
            focus: Self::routed_focus(visible, action, route, trigger)
                .into_iter()
                .map(|id| id.0 as i32)
                .collect(),
            declared: action.declared(),
            name_index,
            name_definition,
            name_group,
            name_group_artifact_only,
            mode_index,
            ability_index: match action {
                Action::ActivateAbility { ability_index, .. }
                | Action::ActivateCardAbility { ability_index, .. } => Some(*ability_index),
                _ => None,
            },
        }
    }

    pub(crate) fn action_focus(visible: &View<'_>, action: &Action) -> SmallVec<[PublicId; 2]> {
        Self::routed_focus(
            visible,
            action,
            visible.game.resolved_play_route(action),
            visible.game.action_trigger(action),
        )
    }

    /// [`Self::action_focus`] with `route`, the action's resolved play route.
    fn routed_focus(
        visible: &View<'_>,
        action: &Action,
        route: Option<PlayRoute>,
        trigger: Option<&PendingTrigger>,
    ) -> SmallVec<[PublicId; 2]> {
        let game = visible.game;
        match action {
            Action::PayLifeToAddMana { .. } => SmallVec::new(),
            Action::ChooseTrigger { .. } => trigger
                .and_then(|t| t.source_ref())
                .and_then(|object| visible.live_reference(object)?.object)
                .map(|id| smallvec![PublicId(id as u32)])
                .unwrap_or_default(),
            Action::PlayLand { object, .. } | Action::CastSpell { object, .. }
                if let Some(PlayRoute::Static { source, .. }) = route
                    && game.state.live(source).is_some() =>
            {
                smallvec![game.state[object].id, game.state[source].id]
            }
            Action::CastSpell { object, .. } => {
                let mut focus = smallvec![game.state[object].id];
                if let Some(source) = game.preparation_source(*object) {
                    focus.push(game.state[source].id);
                }
                focus
            }
            Action::PlayLand { object, .. }
            | Action::ActivateCardAbility { object, .. }
            | Action::TurnFaceUp { object, .. }
            | Action::TakeCompanion { object, .. }
            | Action::Foretell { object, .. }
            | Action::Plot { object, .. }
            | Action::Suspend { object, .. }
            | Action::ScryCard { object, .. }
            | Action::SelectCard { object, .. }
            | Action::LearnDiscard { object, .. } => smallvec![game.observed_object_id(*object)],
            Action::UnlockDoor { object, .. } | Action::LockDoor { object, .. } => smallvec![game
                .state
                .permanent_of(*object)
                .and_then(|id| game.state.permanents[id].as_ref())
                .map_or_else(|| game.observed_object_id(*object), |room| room.id)],
            Action::LearnTakeLesson { object, .. } => game
                .state
                .card_id(*object)
                .map(|card| smallvec![game.state.cards[card].public_id])
                .unwrap_or_default(),
            Action::ActivateAbility {
                permanent,
                ability_index,
                ..
            } => {
                let Some(source) = game.state.permanents[*permanent].as_ref() else {
                    return smallvec![];
                };
                let mut focus = smallvec![source.id];
                let view = game.characteristics(*permanent);
                if let Some(grantor) = view
                    .activated_abilities
                    .get(*ability_index)
                    .filter(|ability| ability.has_grantor_cost())
                    .and_then(|ability| ability.acquired)
                    .and_then(|grant| grant.attachment)
                    .and_then(|grant| game.state.permanent_of(grant.grantor))
                {
                    focus.push(game.state.permanents[grantor].as_ref().unwrap().id);
                }
                focus
            }
            Action::DeclareAttacker {
                permanent, attack, ..
            } => {
                let mut focus: SmallVec<[_; 2]> = game.state.permanents[*permanent]
                    .iter()
                    .map(|p| p.id)
                    .collect();
                if let Some(crate::flow::combat::AttackTarget::Permanent(object)) = attack {
                    if let Some(id) = game.state.permanent_of(*object) {
                        focus.push(game.state.permanents[id].as_ref().unwrap().id);
                    }
                }
                focus
            }
            Action::WaterbendTap { permanent, .. } | Action::TapForMana { permanent, .. } => {
                game.state.permanents[*permanent]
                    .as_ref()
                    .map(|perm| smallvec![perm.id])
                    .unwrap_or_default()
            }
            Action::PassPriority { .. } => smallvec![],
            Action::DeclareBlocker {
                blocker, attacker, ..
            } => {
                let mut focus = SmallVec::new();
                if let Some(perm) = game.state.permanents[blocker].as_ref() {
                    focus.push(perm.id);
                }
                if let Some(attacker) = attacker {
                    if let Some(perm) = game.state.permanents[attacker].as_ref() {
                        focus.push(perm.id);
                    }
                }
                focus
            }
            Action::ChooseTarget { target, .. } => match target {
                crate::state::target::Target::Player(player) => {
                    smallvec![game.state.players[player.0].id]
                }
                crate::state::target::Target::Permanent(permanent_id) => game.state.permanents
                    [*permanent_id]
                    .as_ref()
                    .map(|perm| smallvec![perm.id])
                    .unwrap_or_default(),
                crate::state::target::Target::GraveyardCard(object)
                | crate::state::target::Target::ExiledCard(object) => {
                    smallvec![game.state[object].id]
                }
                crate::state::target::Target::StackSpell(object_id) => {
                    smallvec![game.state[object_id].id]
                }
                crate::state::target::Target::StackAbility(id) => smallvec![*id],
            },
            Action::Decline { .. } | Action::PayCost { .. } | Action::ChooseMode { .. } => {
                let suspended = game.state.suspended_decision.as_ref();
                let entry_focus = |object: Option<ObjectId>| {
                    object
                        .and_then(|object| visible.focus_id(object))
                        .into_iter()
                        .collect()
                };
                match (action, suspended.map(|s| &s.decision)) {
                    (
                        Action::ChooseMode { mode, .. },
                        Some(Decision::OrderReplacement { candidates, .. }),
                    ) => {
                        return candidates
                            .get(*mode)
                            .and_then(|candidate| match candidate.focus() {
                                crate::flow::proposed_event::ReplacementFocus::Object(object) => {
                                    visible
                                        .reference(object)
                                        .object
                                        .map(|id| PublicId(id as u32))
                                }
                                crate::flow::proposed_event::ReplacementFocus::Player(player) => {
                                    Some(game.state.players[player.0].id)
                                }
                            })
                            .into_iter()
                            .collect();
                    }
                    (
                        Action::ChooseMode { .. },
                        Some(
                            Decision::ChooseEntryValue { question, .. }
                            | Decision::NameCard {
                                after: crate::flow::decision::AfterNaming::Entry { question },
                                ..
                            },
                        ),
                    ) => return entry_focus(question.object),
                    (
                        Action::ChooseMode { mode, .. },
                        Some(Decision::OrderEntryChoices { questions, .. }),
                    ) => {
                        return entry_focus(questions.get(*mode).map(|question| question.entrant()))
                    }
                    (Action::Decline { .. }, Some(Decision::EnterAsCopy { object_id, .. })) => {
                        return entry_focus(Some(*object_id))
                    }
                    (
                        Action::ChooseMode { .. },
                        Some(Decision::PartitionPiles { looked, next, .. }),
                    ) => return smallvec![game.observed_object_id(looked[*next])],
                    // A redirected amount is about the recipient losing it
                    // and the destination taking it.
                    (
                        Action::ChooseMode { .. },
                        Some(Decision::AllocateRedirection(allocation)),
                    ) => {
                        return allocation
                            .current()
                            .map(|recipient| recipient.target)
                            .into_iter()
                            .chain([allocation.destination])
                            .filter_map(|target| match target {
                                crate::flow::proposed_event::ProposedDamageTarget::Object(
                                    object,
                                ) => game.state.permanent_of(object),
                                _ => None,
                            })
                            .filter_map(|permanent| game.state.permanents[permanent].as_ref())
                            .map(|permanent| permanent.id)
                            .collect();
                    }
                    // An amount of combat damage is about the attacker
                    // assigning it and the blocker receiving it.
                    (
                        Action::ChooseMode { .. },
                        Some(Decision::AssignCombatDamage {
                            attacker, blocker, ..
                        }),
                    ) => {
                        return std::iter::once(attacker)
                            .chain(blocker)
                            .filter_map(|object| game.state.permanent_of(*object))
                            .filter_map(|permanent| game.state.permanents[permanent].as_ref())
                            .map(|permanent| permanent.id)
                            .collect();
                    }
                    _ => {}
                }
                let source = suspended
                    .and_then(|s| s.execution.source())
                    .or_else(|| game.pending_choice.as_ref()?.focus_object(game));
                visible.source_focus(source).into_iter().collect()
            }
        }
    }

    /// All visible object identities, with borrowed characteristics.
    pub fn object_records(&self) -> impl Iterator<Item = ObjectData<'_>> + Clone + '_ {
        object_records(
            &self.agent_cards,
            &self.opponent_cards,
            &self.agent_permanents,
            &self.opponent_permanents,
            &self.stack_objects,
        )
    }

    pub fn historical(&self) -> bool {
        self.agent_permanents
            .iter()
            .chain(&self.opponent_permanents)
            .any(|p| p.object_id.is_none())
            || self
                .stack_objects
                .iter()
                .any(|s| s.kind == StackObjectKindData::Spell && s.spell.is_none())
    }

    pub fn validate(&self) -> bool {
        if self.agent.id == self.opponent.id {
            return false;
        }
        if self.agent.is_agent == self.opponent.is_agent {
            return false;
        }
        for object in &self.agent_sideboard {
            if object.owner_id != self.agent.id && object.owner_id != self.opponent.id {
                return false;
            }
        }
        // A battlefield card in a historical capture sits with its
        // controller, who may not own it.
        for (objects, side) in [
            (&self.agent_cards, self.agent.id),
            (&self.opponent_cards, self.opponent.id),
        ] {
            if objects
                .iter()
                .any(|object| object.zone != ZoneType::Battlefield && object.owner_id != side)
            {
                return false;
            }
        }
        for permanent in &self.agent_permanents {
            if permanent.controller_id != self.agent.id {
                return false;
            }
        }
        for permanent in &self.opponent_permanents {
            if permanent.controller_id != self.opponent.id {
                return false;
            }
        }
        true
    }

    pub fn to_json(&self) -> String {
        super::observation_json::to_json(self)
    }

    /// `to_json` plus nonempty public policy history (Python `toJSON()`).
    pub fn to_json_with_history(&self) -> String {
        super::observation_json::to_json_with_history(self)
    }
}

/// Every card-like object a board shows, whichever record holds it.
pub(crate) fn object_records<'a>(
    agent_cards: &'a [CardData],
    opponent_cards: &'a [CardData],
    agent_permanents: &'a [PermanentData],
    opponent_permanents: &'a [PermanentData],
    stack_objects: &'a [StackObjectData],
) -> impl Iterator<Item = ObjectData<'a>> + Clone + 'a {
    agent_cards
        .iter()
        .chain(opponent_cards)
        .map(|c| ObjectData {
            id: c.id,
            owner_id: c.owner_id,
            registry_key: c.registry_key,
            zone: c.zone,
            characteristics: &c.characteristics,
        })
        .chain(
            agent_permanents
                .iter()
                .chain(opponent_permanents)
                .filter_map(|p| {
                    Some(ObjectData {
                        id: p.object_id?,
                        owner_id: p.owner_id,
                        registry_key: p.registry_key,
                        zone: ZoneType::Battlefield,
                        characteristics: &p.characteristics,
                    })
                }),
        )
        .chain(stack_objects.iter().filter_map(|s| {
            let p = s.spell.as_ref()?;
            Some(ObjectData {
                id: p.object_id,
                owner_id: p.owner_id,
                registry_key: p.registry_key,
                zone: ZoneType::Stack,
                characteristics: &p.characteristics,
            })
        }))
}

/// A ward cost's mana value; 0 without ward and for a ward paid in life.
fn ward_value(cost: Option<&PaymentCost>) -> i32 {
    cost.and_then(PaymentCost::mana)
        .map_or(0, |cost| i32::from(cost.mana_value))
}

/// The life a ward costs; 0 without ward and for a ward paid in mana.
fn ward_life(cost: Option<&PaymentCost>) -> i32 {
    cost.map_or(0, |cost| cost.life() as i32)
}

/// A ward cost `ward_cost` cannot state, in learning tokens: empty without
/// ward and for a ward whose price is its mana value.
fn ward_program(cost: Option<&PaymentCost>) -> Vec<(u16, i32)> {
    match cost {
        Some(cost) if !matches!(cost, PaymentCost::Mana(_) | PaymentCost::Waterbend { .. }) => {
            crate::cards::tokens::rules_tokens(cost, default_content_pack())
                .expect("registered rules payload")
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod card_type_tests {
    use super::*;

    #[test]
    fn observation_type_flags_match_rules_for_every_type_combination() {
        let vocabulary = [
            CardType::Creature,
            CardType::Instant,
            CardType::Sorcery,
            CardType::Planeswalker,
            CardType::Land,
            CardType::Enchantment,
            CardType::Artifact,
            CardType::Kindred,
            CardType::Battle,
            CardType::Conspiracy,
        ];
        for mask in 0..(1 << vocabulary.len()) {
            let types = CardTypes::new(
                vocabulary
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| mask & (1 << index) != 0)
                    .map(|(_, kind)| *kind),
            );
            assert_eq!(
                CardTypeData::from_types(&types),
                CardTypeData {
                    is_castable: types.is_castable(),
                    is_permanent: types.is_permanent(),
                    is_non_land_permanent: types.is_non_land_permanent(),
                    is_non_creature_permanent: types.is_non_creature_permanent(),
                    is_spell: types.is_instant_or_sorcery(),
                    is_creature: types.is_creature(),
                    is_land: types.is_land(),
                    is_planeswalker: types.is_planeswalker(),
                    is_enchantment: types.is_enchantment(),
                    is_artifact: types.is_artifact(),
                    is_kindred: types.is_kindred(),
                    is_battle: types.is_battle(),
                    is_conspiracy: types.is_conspiracy(),
                },
                "type subset {mask}"
            );
        }
    }
}

impl std::ops::Deref for CardData {
    type Target = CharacteristicsData;
    fn deref(&self) -> &Self::Target {
        &self.characteristics
    }
}
impl std::ops::DerefMut for CardData {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.characteristics
    }
}
impl std::ops::Deref for PermanentData {
    type Target = CharacteristicsData;
    fn deref(&self) -> &Self::Target {
        &self.characteristics
    }
}
impl std::ops::DerefMut for PermanentData {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.characteristics
    }
}

/// A spell's own object identity and characteristics, including spell copies.
/// Abilities have no spell record; their source reference lives on the stack item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpellData {
    pub object_id: i32,
    pub owner_id: i32,
    pub registry_key: i32,
    pub is_copy: bool,
    pub has_announced_x: bool,
    pub cast_from_graveyard: bool,
    /// Rules mana value on the stack, including the announced X.
    pub effective_mana_value: u8,
    pub characteristics: CharacteristicsData,
}

impl SpellData {
    pub(super) fn face_mana_value(cost: &ManaCost, x: i32) -> u8 {
        cost.mana_value_at(x.clamp(0, i32::from(u8::MAX)) as u8)
    }
}

impl std::ops::Deref for SpellData {
    type Target = CharacteristicsData;
    fn deref(&self) -> &Self::Target {
        &self.characteristics
    }
}

/// Borrowed identity and characteristics of a visible game object in any zone.
#[derive(Clone, Copy)]
pub struct ObjectData<'a> {
    pub id: i32,
    pub owner_id: i32,
    pub registry_key: i32,
    pub zone: ZoneType,
    pub characteristics: &'a CharacteristicsData,
}
impl std::ops::Deref for ObjectData<'_> {
    type Target = CharacteristicsData;
    fn deref(&self) -> &Self::Target {
        self.characteristics
    }
}

#[cfg(test)]
mod focus_tests {
    use super::Observation;
    use crate::{
        state::{mana::ManaCost, zone::ZoneType},
        Game,
    };

    fn focus_game() -> Game {
        use crate::state::player::PlayerConfig;
        let deck =
            std::collections::BTreeMap::from([("Mountain".into(), 20), ("Gray Ogre".into(), 20)]);
        let mut game = Game::new(
            vec![
                PlayerConfig::new("first", deck.clone()),
                PlayerConfig::new("second", deck),
            ],
            31,
            false,
        );
        game.keep_opening_hands();
        game
    }

    fn step_focus_action(game: &mut Game, matches: impl Fn(&crate::agent::action::Action) -> bool) {
        let space = game.action_space().unwrap();
        let index = space
            .actions
            .iter()
            .position(matches)
            .unwrap_or_else(|| panic!("expected action in {space:?}"));
        game.step(index).unwrap();
    }

    #[test]
    fn pending_ability_focus_after_sacrificing_food() {
        use crate::{
            agent::action::Action,
            flow::decision::Decision,
            state::{
                ability::{Actor, Effect},
                card::ReplacementEffect,
                mana::Mana,
                player::ManaFloats,
            },
        };

        for (modal, mana) in [(false, false), (true, false), (false, true)] {
            let mut game = focus_game();
            let player = game.state.priority.holder;
            let food = game.create_token("token.food", player).unwrap();
            let source = game.permanent_object(food).unwrap();
            let source_id = game.state[source].id.0 as i32;
            let mut replacements = Vec::new();
            if mana {
                let activation = &mut game.state[source].activated_abilities[0];
                activation.mana_cost = ManaCost::default();
                activation.effects =
                    vec![Effect::add_mana(Mana::parse("R")), Effect::gain_life(3)].into();
                game.mana_floats[player.0] = ManaFloats::All;
            }
            if modal {
                game.state[source].activated_abilities[0].effects = vec![Effect::ChooseOne {
                    options: vec![vec![Effect::gain_life(1)], vec![Effect::gain_life(2)]],
                }]
                .into();
            } else {
                for (name, additional) in [("Gray Ogre", 1), ("Mountain", 2)] {
                    let permanent = game.scenario_force_battlefield(player, name, true).unwrap();
                    let object = game.permanent_object(permanent).unwrap();
                    game.state[object].replacement_effects =
                        vec![ReplacementEffect::ModifyLifeGain {
                            who: Actor::You,
                            multiplier: 1,
                            additional,
                        }];
                    replacements
                        .push(game.state.permanents[permanent].as_ref().unwrap().id.0 as i32);
                }
            }
            game.state
                .mana_pool_mut(player)
                .add(&Mana::parse("RR"), None);
            game.refresh_priority_actions(player);
            step_focus_action(&mut game, |action| {
                matches!(action,
                Action::ActivateAbility { permanent, ability_index: 0, .. } if *permanent == food)
            });
            if game.pending_choice.is_some() {
                step_focus_action(&mut game, |action| matches!(action, Action::PayCost { .. }));
            }
            assert!(
                game.state.live(source).is_none(),
                "Food was sacrificed as a cost"
            );
            let ability = game
                .state
                .stack_objects
                .last()
                .map(|entry| entry.id().0 as i32);
            assert_eq!(ability.is_none(), mana);
            if !mana {
                for _ in 0..2 {
                    step_focus_action(&mut game, |action| {
                        matches!(action, Action::PassPriority { .. })
                    });
                }
            }
            let decision = &game.state.suspended_decision.as_ref().unwrap().decision;
            assert!(if modal {
                matches!(decision, Decision::ChooseOption { .. })
            } else {
                matches!(decision, Decision::OrderReplacement { .. })
            });
            let obs = Observation::for_player(&game, player);
            assert_eq!(obs.action_space.focus, ability.as_slice());
            if !mana {
                assert!(
                    obs.object_records().all(|object| object.id != source_id),
                    "SBA retired Food's graveyard appearance before priority"
                );
            }
            assert_eq!(obs.action_space.actions.len(), 2);
            let mut focused = Vec::new();
            for option in &obs.action_space.actions {
                let [target] = option.focus[..] else {
                    panic!("expected a single focus row, got {option:?}");
                };
                focused.push(target);
            }
            if modal {
                let ability = ability.unwrap();
                assert_eq!(focused, [ability, ability]);
            } else {
                focused.sort_unstable();
                assert_eq!(focused, replacements);
            }
            crate::policy_input::project(&game).unwrap();
            game.step(0).unwrap();
            assert!(game.state.stack_objects.is_empty());
        }
    }

    #[test]
    fn pending_ability_focus_respects_the_chooser_and_has_no_off_stack_fallback() {
        use crate::{
            flow::{decision::Frame, turn::PlayerControl},
            state::{
                ability::{Effect, PlayerControlDuration},
                game_object::PlayerId,
            },
        };
        let (player, owner) = (PlayerId(0), PlayerId(1));
        let mut game = focus_game();
        let source = game.state.zones.zone_objects(ZoneType::Hand, owner)[0];
        let id = game.state[source].id.0 as i32;
        let mut frame = Frame::new(
            player,
            vec![Effect::ChooseOne {
                options: vec![vec![Effect::gain_life(1)], vec![Effect::gain_life(2)]],
            }],
        );
        frame.bind_source(Some(source), Some(source));
        game.run_execution(frame).unwrap();

        game.publish_action_space(game.suspended_decision_action_space().unwrap());
        let hidden = Observation::for_player(&game, player);
        assert!(hidden.action_space.focus.is_empty());
        assert!(hidden
            .action_space
            .actions
            .iter()
            .all(|action| action.focus.is_empty()));
        assert!(hidden.object_records().all(|object| object.id != id));

        game.state.turn.player_controls.push(PlayerControl {
            player,
            controller: owner,
            duration: PlayerControlDuration::NextTurn,
            active: true,
            extra_turn_after: false,
        });
        game.publish_action_space(game.suspended_decision_action_space().unwrap());
        assert_eq!(game.action_space().unwrap().player, Some(owner));
        let visible = Observation::for_player(&game, owner);
        assert_eq!(visible.action_space.focus, [id]);
        assert_eq!(visible.action_space.actions.len(), 2);
        assert!(visible
            .action_space
            .actions
            .iter()
            .all(|action| action.focus == [id]));
        assert!(Observation::for_player(&game, player)
            .action_space
            .actions
            .is_empty());
    }

    #[test]
    fn pending_ability_focus_does_not_name_an_unplaced_token_entrant() {
        use crate::{
            agent::action::Action,
            flow::{
                decision::{Decision, Frame},
                proposed_event::{EventBinding, ZoneEntry},
            },
            state::{
                ability::ObjectClause,
                card::{EntryCopyScope, ReplacementEffect},
            },
        };
        let mut game = focus_game();
        let player = game.active_player();
        game.scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        let token = game.prepare_token("token.food", player, None).unwrap();
        game.state.entry_object_mut(token).replacement_effects =
            vec![ReplacementEffect::EntersAsCopy {
                tapped: false,
                on: EntryCopyScope::This(ObjectClause::creature()),
                exceptions: Vec::new(),
                additional_counters: None,
                copied_counters: false,
                then: Vec::new(),
            }];
        let entry = game.zone_move_proposal(token, ZoneType::Battlefield, ZoneEntry::default());
        let mut frame = Frame::new(player, Vec::new());
        frame.batch = Some(game.event_batch(EventBinding::None, [entry]));
        game.run_execution(frame).unwrap();
        assert!(matches!(
            game.state.suspended_decision.as_ref().unwrap().decision,
            Decision::EnterAsCopy { object_id, .. } if object_id == token
        ));
        game.publish_action_space(game.suspended_decision_action_space().unwrap());
        let obs = Observation::for_player(&game, player);
        assert!(obs.action_space.focus.is_empty());
        let decline = game
            .action_space()
            .unwrap()
            .actions
            .iter()
            .position(|action| matches!(action, Action::Decline { .. }))
            .unwrap();
        assert!(obs.action_space.actions[decline].focus.is_empty());
        game.step(decline).unwrap();
        assert!(game.state.permanent_of(game.state.now(token)).is_some());
    }
}

#[cfg(test)]
mod characteristics_tests {
    use super::*;
    use crate::state::player::PlayerConfig;

    fn game() -> Game {
        Game::new(
            vec![
                PlayerConfig::new("a", [("United Front".into(), 20)].into()),
                PlayerConfig::new("b", [("Forest".into(), 20)].into()),
            ],
            111,
            false,
        )
    }

    #[test]
    fn permanent_rows_match_individual_views_in_battlefield_order() {
        use crate::state::effect::EffectDuration;

        let (a, b) = (PlayerId(0), PlayerId(1));
        let mut game = game();
        let check = |game: &Game| {
            for (first, second, viewer) in [(a, b, Some(a)), (b, a, Some(b)), (a, b, None)] {
                let seat = viewer.map(|id| game.view(id).unwrap());
                let viewer = seat.as_ref();
                let effects: Vec<_> = game
                    .state
                    .effects
                    .iter()
                    .map(|effect| ContinuousEffectData::observed(game, effect))
                    .collect();
                let by_record: Vec<_> = effects.iter().map(Some).collect();
                let mut expected = [Vec::new(), Vec::new()];
                let mut limits = [None; 2];
                for player in [first, second] {
                    for id in game.iter_battlefield_including_phased_out(player) {
                        let permanent = game.state.permanents[id].as_ref().unwrap();
                        let side = usize::from(permanent.controller != first);
                        expected[side].push(Observation::permanent_data(
                            game,
                            permanent,
                            &game.characteristics(id),
                            &by_record,
                            viewer,
                            CombatRow::default(),
                            false,
                            game.state.turn.crewers_of(permanent.object),
                            &mut ActivationProjections::default(),
                            &mut limits[permanent.controller.0],
                        ));
                    }
                }
                assert_eq!(
                    Observation::public(game).project_permanents(game, first, viewer),
                    expected
                );
            }
        };
        check(&game);
        let spirit = game.create_token("token.spirit", a).unwrap();
        let forest = game.scenario_force_battlefield(b, "Forest", true).unwrap();
        check(&game);
        let hidden = game.state.zones.zone_objects(ZoneType::Library, a)[0];
        game.manifest(hidden, a);
        game.apply_continuous(
            None,
            a,
            [game.affected_permanent(forest).unwrap()],
            Modification::Control,
            EffectDuration::Indefinite,
        );
        game.refresh_control();
        check(&game);
        game.phase_out([spirit]);
        check(&game);
    }

    #[test]
    fn permanent_projects_distinct_combat_seats_after_its_counters_change() {
        use crate::flow::proposed_event::ProposedDamageTarget;

        let mut game = game();
        let token = game.create_token("token.spirit", PlayerId(0)).unwrap();
        let source = game.permanent_object(token);
        for player in [PlayerId(1), PlayerId(0), PlayerId(1)] {
            assert!(
                game.commit_damage(source, ProposedDamageTarget::Player(player), 1, true)
                    .committed
            );
            game.state
                .change_counters(token, CounterKind::PlusOnePlusOne, 1);
        }
        // Damage snapshots retain different powers for the two hits on seat 1.
        assert_eq!(game.state.turn.combat_hit_sources.len(), 3);
        game.state.change_counters(token, CounterKind::Charge, 2);
        let observation = Observation::for_player(&game, PlayerId(0));
        let row = &observation.agent_permanents[0];
        assert_eq!(row.combat_damage_to_players, [0, 1]);
        assert_eq!(row.plus1_counters, 3);
        assert_eq!(row.counters, [("charge".into(), 2)].into());
    }

    #[test]
    fn viewers_link_attachments_damage_and_history_to_the_same_host() {
        use crate::agent::policy_history::HistoryReference;
        use crate::flow::proposed_event::ProposedDamageTarget;

        let (a, b) = (PlayerId(0), PlayerId(1));
        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", [("Angelic Destiny".into(), 20)].into()),
                PlayerConfig::new("b", [("Gray Ogre".into(), 20)].into()),
            ],
            111,
            false,
        );
        game.keep_opening_hands();
        game.record_viewer_history = true;
        let aura = game
            .scenario_force_battlefield(a, "Angelic Destiny", true)
            .unwrap();
        let host = game
            .scenario_force_battlefield(b, "Gray Ogre", true)
            .unwrap();
        let hidden = game.state.zones.zone_objects(ZoneType::Library, a)[0];
        let manifest = game.manifest(hidden, a);
        game.state.change_counters(host, CounterKind::Trample, 1);
        game.apply_continuous(
            None,
            b,
            [game.affected_permanent(host).unwrap()],
            Modification::AddKeywords(Keywords::of(&[Keyword::Lifelink])),
            crate::state::effect::EffectDuration::EndOfTurn,
        );
        assert!(game.attach_permanent_to(aura, host));
        let object = game.permanent_object(host).unwrap();
        assert!(
            game.commit_damage(
                Some(manifest),
                ProposedDamageTarget::Object(object),
                1,
                false
            )
            .committed
        );

        for viewer in [a, b] {
            let obs = Observation::for_player(&game, viewer);
            let (ours, theirs) = if viewer == a {
                (&obs.agent_permanents, &obs.opponent_permanents)
            } else {
                (&obs.opponent_permanents, &obs.agent_permanents)
            };
            let (aura, hidden, host) = (&ours[0], &ours[1], &theirs[0]);
            assert_eq!(aura.attached_to, Some(host.id));
            assert_eq!(host.characteristics.power, 6);
            assert!(hidden.face_down);
            assert_eq!(hidden.registry_key >= 0, viewer == a);
            let stamp = host.keyword_counter_timestamps[CounterKind::Trample.name()];
            assert!(host.timestamp() < stamp);
            assert!(host.characteristics.keywords.has(Keyword::Lifelink));
            let effect_stamp = obs.shared_effects.as_ref().unwrap()[0].effect.timestamp;
            assert!(stamp < effect_stamp && effect_stamp < aura.timestamp());
            assert_ne!(host.object_id, Some(host.id));
            assert!(matches!(obs.policy_history.back().unwrap().target,
                HistoryReference::Card { context_id: Some(id), .. } if Some(id) == host.object_id));
            assert_eq!(hidden.damaged_permanents, [host.id]);
        }
    }

    #[test]
    fn player_rows_preserve_selectors_duplicates_and_static_protection_order() {
        use crate::state::{card::StaticAbility, effect::EffectDuration};

        let (a, b) = (PlayerId(0), PlayerId(1));
        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", [("Absolute Virtue".into(), 20)].into()),
                PlayerConfig::new("b", [("Forest".into(), 20)].into()),
            ],
            111,
            false,
        );
        game.scenario_force_battlefield(a, "Absolute Virtue", true)
            .unwrap();
        let targets = [
            Affected::NextSpell(a),
            Affected::NextSpellOfType(a, CardType::Creature),
            Affected::NextSpellOfType(a, CardType::Instant),
            Affected::NextSpell(a),
            Affected::NextSpell(b),
        ];
        for duration in [EffectDuration::EndOfTurn, EffectDuration::Indefinite] {
            game.apply_continuous(
                None,
                a,
                targets,
                Modification::GrantStatic(Box::new(StaticAbility::CantBeCountered)),
                duration,
            );
        }
        let statics = game.static_player_protections(a);
        assert_eq!(statics.len(), 1);
        let expected = |player| {
            let mut rows: Vec<_> = game.state.effects.iter().chain(&statics)
                .filter(|record| matches!(record.affected, Affected::Player(id) | Affected::NextSpell(id) | Affected::NextSpellOfType(id, _) if id == player))
                .map(|record| ContinuousEffectData::observed(&game, record)).collect();
            rows.sort_by_key(|row| row.timestamp);
            rows
        };
        let public = Observation::public(&game);
        let other = Observation::for_player(&game, b);
        assert_eq!(public.agent.effects, expected(a));
        assert_eq!(public.opponent.effects, expected(b));
        assert_eq!(other.opponent.effects, public.agent.effects);
        assert_eq!(other.agent.effects, public.opponent.effects);
    }

    #[test]
    fn permanent_effects_follow_each_appearance_in_timestamp_order() {
        use crate::state::effect::EffectDuration;

        let mut game = game();
        let (a, b) = (PlayerId(0), PlayerId(1));
        let hidden = game.state.zones.zone_objects(ZoneType::Library, a)[0];
        let manifest = game.manifest(hidden, a);
        let forest = game.scenario_force_battlefield(b, "Forest", true).unwrap();
        let land = game.permanent_object(forest).unwrap();
        let token = game.create_token("token.spirit", a).unwrap();
        let spirit = game.permanent_object(token).unwrap();
        let copy =
            crate::cards::content_pack::default_content_pack().copiable_values(&game.state[land]);
        for (object, modification) in [
            (spirit, Modification::Copy(copy.into())),
            (
                manifest,
                Modification::ModifyPt {
                    power: 1,
                    toughness: 2,
                },
            ),
            (land, Modification::LoseAllAbilities),
            (spirit, Modification::LoseAllAbilities),
        ] {
            game.apply_continuous(
                None,
                a,
                [Affected::Object(object)],
                modification,
                EffectDuration::Indefinite,
            );
        }

        // Equal payloads share one header, including repeated memberships.
        game.apply_continuous(
            None,
            a,
            [land, spirit, land].map(Affected::Object),
            Modification::LoseAllAbilities,
            EffectDuration::Indefinite,
        );

        let check = |game: &Game, objects: [ObjectId; 3]| {
            for viewer in [a, b] {
                let obs = Observation::for_player(game, viewer);
                for object in objects {
                    let row = obs
                        .agent_permanents
                        .iter()
                        .chain(&obs.opponent_permanents)
                        .find(|row| row.object_id == Some(game.observed_object_id(object).0 as i32))
                        .unwrap();
                    let expected: Vec<_> = game
                        .state
                        .effects
                        .iter()
                        .filter(|effect| effect.affected == Affected::Object(object))
                        .map(|effect| ContinuousEffectData::observed(game, effect))
                        .collect();
                    assert_eq!(row.effects, expected);
                }
            }
        };
        check(&game, [manifest, land, spirit]);
        let hand = game.move_object(land, ZoneType::Hand);
        let returned = game.move_object(hand, ZoneType::Battlefield);
        assert_ne!(land, returned);
        check(&game, [manifest, returned, spirit]);
    }

    #[test]
    fn identical_tokens_keep_distinct_effective_characteristics_and_focus() {
        let mut game = game();
        let first = game.create_token("token.spirit", PlayerId(0)).unwrap();
        let second = game.create_token("token.spirit", PlayerId(0)).unwrap();
        game.state.permanents[first]
            .as_mut()
            .unwrap()
            .change_counters(CounterKind::PlusOnePlusOne, 1);
        let mut observation = Observation::for_player(&game, PlayerId(0));
        let first_row = &observation.agent_permanents[0];
        let second_row = &observation.agent_permanents[1];
        assert!(first_row.is_token && second_row.is_token);
        assert_eq!(
            (
                first_row.characteristics.power,
                first_row.characteristics.toughness
            ),
            (2, 2)
        );
        assert_eq!(
            (
                second_row.characteristics.power,
                second_row.characteristics.toughness
            ),
            (1, 1)
        );
        assert_eq!(first_row.registry_key, second_row.registry_key);
        assert_ne!(first_row.id, second_row.id);
        assert_ne!(first_row.object_id, second_row.object_id);
        assert_eq!(
            game.state.object_to_permanent[game.state.permanents[second]
                .as_ref()
                .unwrap()
                .object
                .slot()],
            Some(second)
        );
        let identity = first_row.object_id.unwrap();
        let action = ActionOption {
            action_type: ActionType::SelectCard,
            focus: vec![identity],
            declared: None,
            description: None,
            mode_index: None,
            name_definition: None,
            name_index: None,
            name_group: None,
            name_group_artifact_only: false,
            ability_index: None,
            continuation_index: None,
            pays_directly: false,
            is_mana_ability: false,
            announces_x: false,
            division_amount: None,
            spell_profile: 0,
            route_mana_value: None,
            quota_type: None,
            play_route: None,
        };
        observation.action_space.actions = vec![action];
        let focused = observation.action_space.actions[0].focus[0];
        assert_eq!(
            observation
                .object_records()
                .find(|o| o.id == focused)
                .unwrap()
                .characteristics
                .power,
            2
        );
        assert!(!observation.agent_cards.iter().any(|c| c.id == identity));
        let parsed = crate::agent::observation_json::parse(&observation.to_json()).unwrap();
        assert_eq!(parsed.to_json(), observation.to_json());
    }

    #[test]
    fn copied_spells_keep_identity_and_x_without_becoming_cards() {
        let mut game = game();
        let source = game.state.zones.latest().next().unwrap();
        let (spell, _) = game
            .announce_spell_on_stack(PlayerId(0), source, Default::default())
            .unwrap();
        let target = Target::StackSpell(spell);
        game.copy_stack_object(target, PlayerId(0), &[], None)
            .unwrap();
        for (index, object) in game.state.stack_objects.iter_mut().enumerate() {
            if let StackObject::Spell(spell) = object {
                spell.x = (index + 1) as u8;
            }
        }
        let observation = Observation::for_player(&game, PlayerId(0));
        let copy = observation.stack_objects[0].spell.as_ref().unwrap();
        let original = observation.stack_objects[1].spell.as_ref().unwrap();
        assert!(copy.is_copy && !original.is_copy);
        assert!(copy.has_announced_x);
        assert_eq!(observation.stack_objects[0].x, 2);
        assert!(original.has_announced_x);
        assert_eq!(observation.stack_objects[1].x, 1);
        assert_ne!(copy.object_id, original.object_id);
        assert_eq!(copy.registry_key, original.registry_key);
        let json = observation.to_json();
        let parsed = crate::agent::observation_json::parse(&json).unwrap();
        assert_eq!(parsed.to_json(), json);
        let mut historical = observation;
        for object in &mut historical.stack_objects {
            let spell = object.spell.take().unwrap();
            historical.agent_cards.push(spell.legacy_card(object.x));
        }
        assert!(crate::agent::observation_json::parse(&historical.to_json())
            .unwrap_err()
            .contains("ambiguous"));
    }

    #[test]
    fn is_mana_ability_marks_taps_and_mana_activations_only() {
        use crate::state::player::ManaFloats;

        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", [("Forest".into(), 20)].into()),
                PlayerConfig::new("b", [("Island".into(), 20)].into()),
            ],
            7,
            false,
        );
        game.mana_floats = [ManaFloats::All, ManaFloats::Off];
        for _ in 0..2 {
            game.scenario_force_battlefield(PlayerId(0), "Forest", true)
                .unwrap();
        }
        let _treasure = game.create_token("token.treasure", PlayerId(0)).unwrap();
        let _clue = game.create_token("token.clue", PlayerId(0)).unwrap();
        let actions = game.compute_player_actions(PlayerId(0));
        game.publish_action_space(crate::agent::action::ActionSpace {
            player: Some(PlayerId(0)),
            kind: ActionSpaceKind::Priority,
            actions,
            focus: Vec::new(),
        });

        let observation = Observation::for_player(&game, PlayerId(0));
        let tap_actions: Vec<_> = observation
            .action_space
            .actions
            .iter()
            .filter(|a| a.action_type == ActionType::TapForCost)
            .collect();
        let activate_actions: Vec<_> = observation
            .action_space
            .actions
            .iter()
            .filter(|a| a.action_type == ActionType::PriorityActivateAbility)
            .collect();
        let pass_actions: Vec<_> = observation
            .action_space
            .actions
            .iter()
            .filter(|a| a.action_type == ActionType::PriorityPassPriority)
            .collect();
        assert!(!tap_actions.is_empty());
        assert!(tap_actions.iter().all(|a| a.is_mana_ability));
        assert!(activate_actions.iter().any(|a| a.is_mana_ability));
        assert!(activate_actions.iter().any(|a| !a.is_mana_ability));
        assert_eq!(pass_actions.len(), 1);
        assert!(!pass_actions[0].is_mana_ability);

        let json = observation.to_json();
        assert!(!json.contains("\"is_mana_ability\""));
        let parsed = crate::agent::observation_json::parse(&json).unwrap();
        assert_eq!(parsed.to_json(), json);
    }
}

impl View<'_> {
    /// The viewer's remaining sideboard and revealed opposing candidates.
    pub(crate) fn visible_sideboard(
        &self,
    ) -> impl Iterator<Item = crate::state::game_object::CardId> + '_ {
        let game = self.game;
        let viewer = self.viewer;
        let revealed = game
            .revealed_outside_game()
            .into_iter()
            .filter(|&object| game.state.is_outside_game(object))
            .filter_map(|object| game.state.card_id(object))
            .filter(move |card| !game.state.players[viewer.0].sideboard.contains(card));
        game.remaining_sideboard(viewer).chain(revealed)
    }
}

/// Per-appearance fields of a visible card.
struct VisibleCard {
    is_lesson: bool,
    id: i32,
    registry_key: i32,
    power_toughness: (i32, i32),
    is_token: bool,
    cast_permissions: Vec<CastPermissionData>,
    arrival: Option<GraveyardArrival>,
    counters: BTreeMap<String, i32>,
    chosen: Option<ValueChoice>,
    color_override: u8,
}

impl VisibleCard {
    fn new(game: &Game, object_id: ObjectId, zone: ZoneType, added_colors: u8) -> Self {
        let object = &game.state[object_id];
        Self {
            color_override: game.color_override_bits(object_id, added_colors),
            // Exact objects reach observers as policy-input edges, never as this answer.
            chosen: object
                .chosen_value()
                .filter(|choice| !matches!(choice, ValueChoice::Objects(_)))
                .cloned(),
            is_lesson: object.has_subtype("Lesson"),
            power_toughness: game.object_pt(object_id),
            id: object.id.0 as i32,
            registry_key: object.registry_key().0 as i32,
            is_token: matches!(
                object.kind(),
                crate::state::game_object::ObjectKind::Token
                    | crate::state::game_object::ObjectKind::Copy
            ),
            cast_permissions: game
                .play_grants_on(object_id)
                .filter_map(|(grant, caster)| {
                    let face = game.grant_display_face(grant, caster)?;
                    Some(CastPermissionData::from_grant(game, grant, caster, face))
                })
                .collect(),
            arrival: game.graveyard_arrival(object_id, zone == ZoneType::Graveyard),
            counters: game
                .state
                .object_counters
                .get(&object_id)
                .map(|counters| {
                    counters
                        .iter()
                        .map(|(kind, count)| (kind.name().to_string(), count))
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    fn graveyard_lesson(&self, zone: ZoneType) -> bool {
        zone == ZoneType::Graveyard && !self.is_token && self.is_lesson
    }
}

impl View<'_> {
    /// Walk the viewer's face-up card objects in observation order. Kept separate
    /// from card data so other policy views can use the same reveal permissions.
    pub(crate) fn visit_visible_cards(&self, mut visit: impl FnMut(ObjectId, ZoneType)) {
        let game = self.game;
        let agent_player = self.viewer;
        let other = PlayerId(1 - agent_player.0);
        let perspectives = [agent_player, other];
        let top_access = game.library_top_access();
        let needs_dedup = !self.public().is_empty() || game.state.suspended_decision.is_some();

        // Only pending entries and decisions can repeat an object from a visible zone.
        let mut seen = needs_dedup.then(HashSet::new);
        let mut add_object = |object_id: ObjectId, zone: ZoneType| {
            if seen.as_mut().is_none_or(|set| set.insert(object_id)) {
                visit(object_id, zone);
            }
        };

        // Public entrants and cards revealed to all precede retained zone moves.
        for &object in self.public() {
            if let Some(zone) = game.state.zones.zone_of(object) {
                add_object(object, zone);
            }
        }

        for perspective in perspectives {
            let access = top_access[perspective.0];
            let top = || game.state.zones.top(ZoneType::Library, perspective);
            // Public reveals precede hand cards. Private looks follow them.
            if access == LibraryTopAccess::Public {
                if let Some(object) = top() {
                    add_object(object, ZoneType::Library);
                }
            }
            if perspective == agent_player {
                for &object in game
                    .state
                    .zones
                    .zone_objects(ZoneType::Hand, perspective)
                    .iter()
                {
                    add_object(object, ZoneType::Hand);
                }
            } else {
                for &object in self.opponent_hand() {
                    add_object(object, ZoneType::Hand);
                }
            }
            if let Some(suspended) = &game.state.suspended_decision {
                for &object in suspended
                    .decisions()
                    .flat_map(Decision::public_pile_objects)
                    .filter(|&&object| game.state[object].owner == perspective)
                {
                    add_object(object, ZoneType::Library);
                }
            }
            for object in self.inspected_library_movers() {
                if game
                    .state
                    .zones
                    .contains(object, ZoneType::Library, perspective)
                {
                    add_object(object, ZoneType::Library);
                }
            }
            if !self.shares(perspective) {
                continue;
            }
            if access == LibraryTopAccess::Controller {
                if let Some(object) = top() {
                    add_object(object, ZoneType::Library);
                }
            }

            // Library objects revealed to the agent by a pending mid-resolution
            // decision. Search candidates are derived from the current library;
            // scry/look choices retain their exact objects. Native information
            // sharing admits the deciding player and their controller.
            let Some(suspended) = game.state.suspended_decision.as_ref() else {
                continue;
            };
            for decision in suspended.decisions() {
                if let Decision::ChoosePile {
                    owner,
                    looked,
                    outcome: crate::flow::decision::PileOutcome::HandOrGraveyard,
                    ..
                } = decision
                {
                    if *owner == perspective {
                        for object in looked {
                            add_object(*object, ZoneType::Library);
                        }
                    }
                }
            }
            for decision in suspended
                .decisions()
                .filter(|d| d.player() == perspective && self.can_inspect_selection(d))
            {
                let objects = match decision {
                    Decision::SearchNamed { owner, .. } => game
                        .named_search_objects(*owner)
                        .filter(|object_id| {
                            game.state.zones.zone_of(*object_id) == Some(ZoneType::Library)
                        })
                        .collect(),
                    Decision::SelectObjects {
                        from: Some(domain), ..
                    } if !domain.whole_zones().is_empty() => {
                        // Face-down exiled cards stay hidden from a whole-zone
                        // choice (CR 406.3); the Exile pass reveals those the
                        // viewer may look at.
                        domain
                            .whole_zone_objects(game)
                            .filter(|&object_id| !game.is_face_down_in_exile(object_id))
                            .collect()
                    }
                    // A search of the library and outside the game (CR 400.11)
                    // pools both; the library cards in it are as visible to the
                    // chooser as in a library-only search.
                    Decision::SelectObjects {
                        origin: SelectionOrigin::OutsideGame,
                        from: None,
                        pool,
                        ..
                    } => pool.clone(),
                    decision @ Decision::DiscardFromRevealedHand { .. } => {
                        game.revealed_hand_objects(decision)
                    }
                    decision => decision.revealed_objects().to_vec(),
                };
                for object_id in objects {
                    let Some(zone) = game.state.zones.zone_of(object_id) else {
                        continue; // Outside-game choices are projected with their owner.
                    };
                    if zone != ZoneType::Hand {
                        add_object(object_id, zone);
                    }
                }
            }
        }

        for seat in [PlayerId(0), PlayerId(1)] {
            for &object in game
                .state
                .zones
                .zone_objects(ZoneType::Command, seat)
                .iter()
            {
                if self.command_visible(object) {
                    add_object(object, ZoneType::Command);
                }
            }
        }

        for player in perspectives {
            for object_id in game
                .state
                .zones
                .zone_objects(ZoneType::Graveyard, player)
                .iter()
            {
                add_object(*object_id, ZoneType::Graveyard);
            }
            for object_id in game
                .state
                .zones
                .zone_objects(ZoneType::Exile, player)
                .iter()
            {
                // A face-down card shows only to whoever may look at it.
                if !self.hides_exiled_card(*object_id) {
                    add_object(*object_id, ZoneType::Exile);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        EventData, EventEntityKind, Game, GameEvent, KeywordData, Observation, PlayerId, ZoneType,
        KEYWORD_COUNT,
    };
    use crate::{
        flow::{proposed_event::ZoneEntry, turn::PlayerControl},
        state::{
            ability::PlayerControlDuration,
            card::{Keyword, Keywords},
        },
        PlayerConfig,
    };
    use serde_json::json;
    use std::collections::BTreeMap;

    fn event_game() -> Game {
        let players = vec![
            PlayerConfig::new("viewer", BTreeMap::from([("Island".into(), 20)])),
            PlayerConfig::new("owner", BTreeMap::from([("Mountain".into(), 20)])),
        ];
        Game::new(players, 7, true)
    }

    fn source(row: &EventData) -> (i32, i32, i32) {
        (row.source_kind, row.source_id, row.source_incarnation)
    }

    #[test]
    fn painters_servant_colors_face_down_permanents_from_the_visible_baseline() {
        use crate::{
            flow::proposed_event::EntryFace,
            state::{mana::Color, permanent::ValueChoice},
        };

        let player = PlayerId(0);
        let mut game = Game::new(
            vec![
                PlayerConfig::new(
                    "viewer",
                    BTreeMap::from([
                        ("Painter's Servant".into(), 8),
                        ("Gray Ogre".into(), 8),
                        ("Mountain".into(), 8),
                    ]),
                ),
                PlayerConfig::new("opponent", BTreeMap::from([("Island".into(), 24)])),
            ],
            7,
            true,
        );
        for name in ["Gray Ogre", "Mountain"] {
            let object = [ZoneType::Hand, ZoneType::Library]
                .into_iter()
                .flat_map(|zone| game.state.zones.zone_objects(zone, player).iter())
                .copied()
                .find(|&id| game.state[id].name == name)
                .unwrap();
            let _ = game
                .move_object_with_entry(
                    game.latest_appearance(object).unwrap(),
                    ZoneType::Battlefield,
                    ZoneEntry {
                        face: EntryFace::FaceDown,
                        ..ZoneEntry::default()
                    },
                )
                .unwrap();
        }
        let assert_face_down_colors = |game: &Game, expected: Option<Vec<String>>| {
            let observation = Observation::public(game);
            let hidden: Vec<_> = observation
                .agent_permanents
                .iter()
                .filter(|p| p.face_down)
                .collect();
            assert_eq!(hidden.len(), 2);
            for permanent in hidden {
                assert_eq!(permanent.colors, expected);
            }
        };
        assert_face_down_colors(&game, None);

        let servant = game
            .scenario_force_battlefield(player, "Painter's Servant", true)
            .unwrap();
        game.state.permanents[servant].as_mut().unwrap().chosen =
            Some(ValueChoice::Color(Color::Red).into());
        assert_face_down_colors(&game, Some(vec!["Red".into()]));
    }

    #[test]
    fn graveyard_lessons_count_each_card_once_during_a_pending_entry() {
        use crate::{
            agent::env::{Env, RestoreOptions},
            flow::{decision::Frame, proposed_event::EventBinding},
        };

        let (first, second) = (PlayerId(0), PlayerId(1));
        let mut env = Env::new(7, true, false);
        env.reset(
            [
                ("Voice of All", "Plains"),
                ("Firebending Lesson", "Mountain"),
            ]
            .map(|(name, land)| {
                PlayerConfig::new(name, BTreeMap::from([(name.into(), 12), (land.into(), 16)]))
            })
            .to_vec(),
        )
        .unwrap();
        let game = env.fixture_game_mut();
        game.keep_opening_hands();

        // Give the entrant the Lesson subtype so its public reveal overlaps a counted row.
        let voice = game
            .library_from_top(first)
            .find(|&id| game.state[id].name == "Voice of All")
            .unwrap();
        let voice = game.move_object(voice, ZoneType::Graveyard);
        game.state[voice].subtypes.push("Lesson".into());
        for _ in 0..2 {
            let lesson = game
                .library_from_top(second)
                .find(|&id| game.state[id].has_subtype("Lesson"))
                .unwrap();
            game.move_object(lesson, ZoneType::Graveyard);
        }
        let id = game.state.id_gen_mut().next_id();
        let source = game.state.zones.zone_objects(ZoneType::Graveyard, second)[0];
        let copy =
            game.create_spell_copy(game.state[source].clone(), id, second, ZoneType::Graveyard);

        let mut frame = Frame::new(first, vec![]);
        let entry = game.zone_move_proposal(voice, ZoneType::Battlefield, ZoneEntry::default());
        frame.batch = Some(game.event_batch(EventBinding::None, [entry]));
        game.run_execution(frame).unwrap();
        game.publish_action_space(game.suspended_decision_action_space().unwrap());
        assert_eq!(game.pending_public_objects(), [voice]);

        let snapshot = env.snapshot().unwrap();
        for mut branch in [env, snapshot.restore(RestoreOptions::default()).unwrap()] {
            let game = branch.fixture_game_mut();
            assert!(game.state.zones.contains(copy, ZoneType::Graveyard, second));
            for (obs, expected) in [
                (Observation::public(game), [1, 2]),
                (branch.observation_for_player(0).unwrap(), [1, 2]),
                (branch.observation_for_player(1).unwrap(), [2, 1]),
            ] {
                assert_eq!(
                    [obs.agent.graveyard_lessons, obs.opponent.graveyard_lessons],
                    expected
                );
            }

            let obs = branch.step(0).unwrap().0;
            for player in [&obs.agent, &obs.opponent] {
                assert_eq!(
                    player.graveyard_lessons,
                    [0, 2][player.player_index as usize]
                );
            }
        }
    }

    #[test]
    fn face_down_permissions_and_counters_are_private_to_the_owner() {
        use crate::state::permanent::{CounterKind, Counters};

        let owner = PlayerId(1);
        let mut game = Game::new(
            vec![
                PlayerConfig::new("opponent", BTreeMap::from([("Island".into(), 20)])),
                PlayerConfig::new("owner", BTreeMap::from([("Sozin's Comet".into(), 20)]))
                    .with_sideboard(BTreeMap::from([("Mountain".into(), 1)])),
            ],
            7,
            true,
        );
        game.keep_opening_hands();
        let hand = game.state.zones.zone_objects(ZoneType::Hand, owner)[0];
        let card = game.state.card_of(hand).unwrap();
        game.complete_foretell(owner, card);
        let exiled = game.state.object_of(card);
        let mut counters = Counters::default();
        counters.change(CounterKind::Stash, 2);
        game.state.object_counters.insert(exiled, counters);

        for viewer in [owner, PlayerId(0)] {
            let obs = Observation::for_player(&game, viewer);
            let shown = obs
                .agent_cards
                .iter()
                .chain(&obs.opponent_cards)
                .find(|c| c.id == game.state[exiled].id.0 as i32);
            if viewer == owner {
                let shown = shown.unwrap();
                assert!(shown.face_down && shown.cast_permissions[0].foretold);
                assert_eq!(shown.counters[CounterKind::Stash.name()], 2);
                assert_eq!(obs.agent_sideboard.len(), 1);
            } else {
                assert!(shown.is_none());
            }
        }
    }

    #[test]
    fn hidden_moves_name_slots_only_for_entitled_viewers() {
        let (viewer, owner) = (PlayerId(0), PlayerId(1));
        let mut game = event_game();
        let object_id = game.state.zones.zone_objects(ZoneType::Hand, owner)[0];
        let absent = (EventEntityKind::None as i32, -1, -1);
        let card = (EventEntityKind::Card as i32, object_id.slot() as i32, -1);

        for controlled in [false, true] {
            if controlled {
                game.state.turn.player_controls.push(PlayerControl {
                    player: owner,
                    controller: viewer,
                    duration: PlayerControlDuration::NextTurn,
                    active: true,
                    extra_turn_after: false,
                });
            }
            let hidden = if controlled { card } else { absent };
            for (from, to, face_down, expected) in [
                (Some(ZoneType::Hand), ZoneType::Library, false, hidden),
                (Some(ZoneType::Library), ZoneType::Hand, false, hidden),
                (None, ZoneType::Hand, false, absent),
                (Some(ZoneType::Hand), ZoneType::Exile, true, absent),
            ] {
                let event = GameEvent::CardMoved {
                    object_id,
                    departed: None,
                    from,
                    to,
                    controller: owner,
                    discarded: false,
                    madness_fallback: false,
                    craft_material: false,
                    face_down,
                    public_source: false,
                    visible: false,
                };
                let rows = Observation::event_data(&game.view(viewer).unwrap(), &event);
                let [row] = rows.as_slice() else {
                    panic!("expected one row for {event:?}");
                };
                assert_eq!(source(row), expected, "{event:?}, controlled: {controlled}");
                assert_eq!(
                    (row.from_zone, row.to_zone, row.controller_id),
                    (
                        from.map_or(-1, |zone| zone as i32),
                        to as i32,
                        owner.0 as i32
                    )
                );
            }
        }
    }

    #[test]
    fn exile_departures_keep_move_time_visibility() {
        let (viewer, owner) = (PlayerId(0), PlayerId(1));
        let mut game = event_game();
        let mut object = game.state.zones.zone_objects(ZoneType::Hand, owner)[0];
        for to in [ZoneType::Hand, ZoneType::Library] {
            for face_down in [false, true] {
                let exiled = game
                    .move_object_with_entry(
                        game.latest_appearance(object).unwrap(),
                        ZoneType::Exile,
                        ZoneEntry {
                            face_down,
                            ..ZoneEntry::default()
                        },
                    )
                    .unwrap()
                    .arrival
                    .into_id();
                game.take_observation_events();
                object = game.move_object(exiled, to);
                let events = game.take_observation_events();
                let [event @ GameEvent::CardMoved { public_source, .. }] = events.as_slice() else {
                    panic!("expected one committed exile departure, got {events:?}");
                };
                assert_eq!(*public_source, !face_down);
                let card = (EventEntityKind::Card as i32, object.slot() as i32, -1);
                let expected = if face_down {
                    (EventEntityKind::None as i32, -1, -1)
                } else {
                    card
                };
                assert_eq!(
                    source(&Observation::event_data(&game.view(viewer).unwrap(), event)[0]),
                    expected
                );
                assert_eq!(
                    source(&Observation::event_data(&game.view(owner).unwrap(), event)[0]),
                    card
                );
            }
        }
    }

    #[test]
    fn keyword_data_writes_every_evergreen_flag_and_held_open_keywords() {
        let data = KeywordData(Keywords::of(&[Keyword::Flying, Keyword::Daybound]));
        let value = serde_json::to_value(data).unwrap();
        let map = value.as_object().unwrap();
        assert_eq!(map.len(), KEYWORD_COUNT + 1);
        assert_eq!(map["flying"], json!(true));
        assert_eq!(map["first_strike"], json!(false));
        assert_eq!(map["daybound"], json!(true));
        assert!(!map.contains_key("nightbound"));
        assert_eq!(serde_json::from_value::<KeywordData>(value).unwrap(), data);
        assert!(data.flags()[0] && !data.flags()[1..].contains(&true));
    }

    #[test]
    fn keyword_data_rejects_unknown_and_missing_evergreen_names() {
        let mut value = serde_json::to_value(KeywordData::default()).unwrap();
        value["not_a_keyword"] = json!(true);
        assert!(serde_json::from_value::<KeywordData>(value.clone()).is_err());
        value.as_object_mut().unwrap().remove("not_a_keyword");
        value.as_object_mut().unwrap().remove("hexproof");
        assert!(serde_json::from_value::<KeywordData>(value).is_err());
    }
}
