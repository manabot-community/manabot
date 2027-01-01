use std::{
    ops::{Bound, RangeBounds},
    sync::Arc,
};

use ecow::EcoVec;
use smallvec::SmallVec;

use crate::state::{
    ability::{
        AbilityKey, Actor, AdditionalStep, DayNight, Effect, HistoryTurn, KeywordAction,
        PlayerControlDuration, TurnCount, TurnOccurrence,
    },
    card::{ReplacementEffect, Skipped},
    game_object::{AbilitySource, ObjectId, PermanentLki, PlayerId},
    predicate::{CardPredicate, GraveyardArrival},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[repr(i32)]
pub enum PhaseKind {
    // CR 500.1 — Turn phases in order.
    Beginning = 0,
    PrecombatMain = 1,
    Combat = 2,
    PostcombatMain = 3,
    Ending = 4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[repr(i32)]
pub enum StepKind {
    // CR 501-514 — Step order for a standard two-player turn.
    Untap = 0,
    Upkeep = 1,
    Draw = 2,
    Main = 3,
    BeginningOfCombat = 4,
    DeclareAttackers = 5,
    DeclareBlockers = 6,
    /// CR 510.4 — Additional damage step for first strike or double strike.
    FirstStrikeCombatDamage = 7,
    CombatDamage = 8,
    EndOfCombat = 9,
    PostcombatMain = 10,
    End = 11,
    Cleanup = 12,
}

// Viewer JSON uses the public enum names. The integer column belongs to
// captures written through 0.2.x and is independent of the enum's order.
macro_rules! turn_wire_names {
    ($kind:ident { $($variant:ident => ($name:literal, $code:literal)),+ $(,)? }) => {
        impl $kind {
            pub(crate) fn name(self) -> &'static str {
                match self { $(Self::$variant => $name,)+ }
            }

            pub(crate) fn from_name(name: &str) -> Option<Self> {
                match name { $($name => Some(Self::$variant),)+ _ => None }
            }

            pub(crate) fn from_legacy_code(code: i64) -> Option<Self> {
                match code { $($code => Some(Self::$variant),)+ _ => None }
            }
        }
    };
}

turn_wire_names!(PhaseKind {
    Beginning => ("BEGINNING", 0),
    PrecombatMain => ("PRECOMBAT_MAIN", 1),
    Combat => ("COMBAT", 2),
    PostcombatMain => ("POSTCOMBAT_MAIN", 3),
    Ending => ("ENDING", 4),
});

turn_wire_names!(StepKind {
    Untap => ("BEGINNING_UNTAP", 0),
    Upkeep => ("BEGINNING_UPKEEP", 1),
    Draw => ("BEGINNING_DRAW", 2),
    Main => ("PRECOMBAT_MAIN_STEP", 3),
    BeginningOfCombat => ("COMBAT_BEGIN", 4),
    DeclareAttackers => ("COMBAT_DECLARE_ATTACKERS", 5),
    DeclareBlockers => ("COMBAT_DECLARE_BLOCKERS", 6),
    FirstStrikeCombatDamage => ("COMBAT_FIRST_STRIKE_DAMAGE", 12),
    CombatDamage => ("COMBAT_DAMAGE", 7),
    EndOfCombat => ("COMBAT_END", 8),
    PostcombatMain => ("POSTCOMBAT_MAIN_STEP", 9),
    End => ("ENDING_END", 10),
    Cleanup => ("ENDING_CLEANUP", 11),
});

pub const PHASE_STEPS: [&[StepKind]; 5] = [
    // CR 500.1 — Structured phase/step progression.
    &[StepKind::Untap, StepKind::Upkeep, StepKind::Draw],
    &[StepKind::Main],
    &[
        StepKind::BeginningOfCombat,
        StepKind::DeclareAttackers,
        StepKind::DeclareBlockers,
        StepKind::CombatDamage,
        StepKind::EndOfCombat,
    ],
    &[StepKind::PostcombatMain],
    &[StepKind::End, StepKind::Cleanup],
];

/// The step position after `(phase, step)` in the turn structure (CR 500.1),
/// with no additional combat phase scheduled.
pub(super) fn position_after(phase: usize, step: usize) -> (usize, usize) {
    if step + 1 < PHASE_STEPS[phase].len() {
        (phase, step + 1)
    } else {
        ((phase + 1) % PHASE_STEPS.len(), 0)
    }
}

/// An extra turn still to be taken (CR 500.7). `during` is what its creator
/// arranged for that turn alone; it runs from `source` as the turn begins.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ExtraTurn {
    pub player: PlayerId,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub during: Vec<Effect>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<AbilitySource>,
}

impl ExtraTurn {
    pub fn plain(player: PlayerId) -> Self {
        Self {
            player,
            during: Vec::new(),
            source: None,
        }
    }
}

/// CR 500.8, 500.10. Keep combat entries in their original serialized form.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(untagged)]
pub enum AdditionalPhase {
    Combat(AdditionalCombat),
    UpkeepOnly { upkeep_only: u32 },
}

impl AdditionalPhase {
    fn combat(&self) -> Option<&AdditionalCombat> {
        match self {
            Self::Combat(combat) => Some(combat),
            Self::UpkeepOnly { .. } => None,
        }
    }
}

/// An additional combat phase this turn (CR 500.8).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct AdditionalCombat {
    /// Only matching creatures can attack during it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attackers: Option<CardPredicate>,
    /// An additional main phase follows it (Waves of Aggression). Such a
    /// combat begins after the current main phase ends, not at a combat's end.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub followed_by_main: bool,
    /// It begins when the current main phase ends rather than at the end of
    /// the combat under way, with no main phase invented before the next one
    /// (Full Throttle).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub after_main: bool,
}

impl AdditionalCombat {
    /// Waits for a main phase to end (CR 500.8).
    pub fn follows_main(&self) -> bool {
        self.after_main || self.followed_by_main
    }
}

/// Scheduled or active player control, in creation order. Later active
/// effects win; neither the turn's active player nor resource ownership moves.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct PlayerControl {
    pub player: PlayerId,
    pub controller: PlayerId,
    pub duration: PlayerControlDuration,
    pub active: bool,
    /// Moves to the extra-turn schedule when this interval begins (CR 500.7).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub extra_turn_after: bool,
}

/// What one player has done this turn, for conditions that read turn history
/// ("if you attacked this turn", "your second card each turn"). The owner of
/// every such fact: the turn reset, the state hash and the policy's player
/// row all read this struct.
#[cfg_attr(feature = "python", pyo3::pyclass(get_all, set_all))]
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    Hash,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct PlayerTurnHistory {
    /// Declared one or more attackers (raid; CR 508.1). Creatures put onto
    /// the battlefield attacking were never declared and do not count.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub attacked: bool,
    /// Declared an attacker at a player or a planeswalker (CR 508.1a); an
    /// attack on a battle or a creature put onto the battlefield attacking
    /// (CR 508.4) does not count.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub attacked_player_or_planeswalker: bool,
    /// The inherent speed trigger already fired this turn (CR 702.179d "only once each turn"); a countered trigger still counts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub speed_trigger_fired: bool,
    /// Permanents this player sacrificed (CR 701.21).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub permanents_sacrificed: u16,
    /// A land entered the battlefield under this player's control.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub land_entered: bool,
    /// Cards this player drew ("your Nth card each turn").
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub cards_drawn: u32,
    /// The kinds of bending this player has done: one bit per [`Bending`]
    /// ("if you've done all four this turn").
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub bent: u8,
    /// Life this player lost (CR 119.3; damage, payment or a set life total
    /// lower than before), summed over every loss this turn.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub life_lost: u32,
    /// Separate occurrences, independent of the amount gained.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub life_gains: u16,
    /// Mana spent by this player to cast spells this turn.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub mana_spent_casting: u32,
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub life_gained: u32,
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub creatures_died: u16,
    /// The nontoken share of `creatures_died` (CR 111.1).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub nontoken_creatures_died: u16,
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub permanents_left: u16,
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub nonland_permanents_left: u16,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub warped_this_turn: bool,
    /// Loyalty abilities this player activated (CR 606), wherever their
    /// sources are now.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub loyalty_abilities_activated: u16,
    /// Exhaust activations this player has begun this turn (CR 702.177b).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub exhaust_abilities_activated: u16,
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub cards_discarded: u16,
    /// Committed library-to-graveyard moves, including moves other than mill.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub cards_from_library_to_graveyard: u16,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scried: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub surveilled: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub searched_library: bool,
    /// Applied noncombat damage, including damage when life totals cannot change.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub noncombat_damage_taken: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub proliferated: bool,
    /// +1/+1 counters this player put on creatures (CR 122.6), including
    /// those a creature entered the battlefield with.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub plus_one_counters_put_on_creatures: u32,
    /// Counters of any kind this player put on creatures (CR 122.6),
    /// including those a creature entered the battlefield with.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub counters_put_on_creatures: u32,
    /// Applied combat damage (CR 510.2), including damage when life totals
    /// cannot change. With `noncombat_damage_taken`, all damage dealt to
    /// this player this turn (CR 120.3).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub combat_damage_taken: u32,
    /// Equip abilities this player activated (CR 702.6a, 602.2b), counted
    /// as each is put on the stack.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub equip_abilities_activated: u16,
    /// The greatest total power of the creatures this player declared as
    /// attackers in one declaration this turn (CR 508.1a).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    pub max_attack_batch_power: u32,
    /// Combat phases begun during this player's turn (CR 500.8, 500.11):
    /// a skipped phase never begins.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub combat_phases: u16,
    /// End steps begun during this player's turn (CR 500.8, 513.1).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub end_steps: u16,
    /// Postcombat main phases begun during this player's turn (CR 500.8,
    /// 500.11, 505.1a): the first is the turn's second main phase and later
    /// ones are additional main phases, which are not "your second main
    /// phase".
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub postcombat_mains: u16,
    /// This player has flipped a coin this turn (CR 705), whether or not
    /// their flip was replaced.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flipped_coin: bool,
    /// Lands played and spells cast this turn from anywhere other than
    /// their player's hand (CR 305.1, 601.2a).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub plays_outside_hand: u16,
    /// Cards that left this player's graveyard.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub cards_left_graveyard: u16,
    /// Cards this player owns that were put into exile, from any zone.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub cards_put_into_exile: u16,
    /// Tokens created under this player's control (CR 111.2).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub tokens_created: u16,
    /// Dilemmas this player faced (CR 700.17).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub dilemmas_faced: u16,
    /// Permanents put into this player's hand from the battlefield (CR 400.3).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub permanents_returned_to_hand: u16,
    /// Creatures that left the battlefield under this player's control, to
    /// any zone (CR 400.7).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub creatures_left: u16,
    /// Creatures that left the battlefield for exile under this player's
    /// control (CR 406.1).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub creatures_exiled: u16,
    /// Food permanents this player sacrificed (CR 701.21a, 111.10b), by
    /// last known information (CR 608.2h).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub foods_sacrificed: u16,
    /// Artifact permanents this player sacrificed (CR 701.21a), by last known
    /// information (CR 608.2h).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub artifacts_sacrificed: u16,
    /// Permanent cards put into this player's graveyard from anywhere
    /// (CR 700.11).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub descended: u16,
    /// Permanents that entered face down under this player's control
    /// (CR 708.2).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub face_down_permanents_entered: u16,
    /// Permanents this player turned face up (CR 708.8).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub permanents_turned_face_up: u16,
    /// Artifacts put into a graveyard from the battlefield under this
    /// player's control, tokens included (CR 700.4), by last known
    /// information (CR 608.2h).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub artifacts_died: u16,
    /// Creature cards put into this player's graveyard from anywhere, tokens
    /// excluded (CR 111.7, 400.7).
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub creature_cards_put_into_graveyard: u16,
    /// Crimes this player committed (CR 700.13), one per qualifying spell or
    /// ability however many targets qualify.
    #[serde(default, skip_serializing_if = "crate::state::is_zero")]
    #[schemars(with = "u32")]
    pub crimes_committed: u16,
}

impl PlayerTurnHistory {
    fn count(&self, count: TurnCount) -> Option<u32> {
        Some(match count {
            TurnCount::SpellsCast | TurnCount::SpellsCastFromHand => return None,
            TurnCount::LifeGained => self.life_gained,
            TurnCount::LifeLost => self.life_lost,
            TurnCount::LoyaltyActivations => u32::from(self.loyalty_abilities_activated),
            TurnCount::EquipActivations => u32::from(self.equip_abilities_activated),
            TurnCount::CardsDiscarded => u32::from(self.cards_discarded),
            TurnCount::CardsFromLibraryToGraveyard => {
                u32::from(self.cards_from_library_to_graveyard)
            }
            TurnCount::CreaturesDied => u32::from(self.creatures_died),
            TurnCount::NontokenCreaturesDied => u32::from(self.nontoken_creatures_died),
            TurnCount::CardsDrawn => self.cards_drawn,
            TurnCount::PermanentsSacrificed => u32::from(self.permanents_sacrificed),
            TurnCount::PlusOneCountersPutOnCreatures => self.plus_one_counters_put_on_creatures,
            TurnCount::CountersPutOnCreatures => self.counters_put_on_creatures,
            TurnCount::DamageTaken => self.combat_damage_taken + self.noncombat_damage_taken,
            TurnCount::CombatDamageTaken => self.combat_damage_taken,
            TurnCount::NoncombatDamageTaken => self.noncombat_damage_taken,
            TurnCount::PlaysOutsideHand => u32::from(self.plays_outside_hand),
            TurnCount::CardsLeftGraveyard => u32::from(self.cards_left_graveyard),
            TurnCount::CardsPutIntoExile => u32::from(self.cards_put_into_exile),
            TurnCount::TokensCreated => u32::from(self.tokens_created),
            TurnCount::DilemmasFaced => u32::from(self.dilemmas_faced),
            TurnCount::PermanentsReturnedToHand => u32::from(self.permanents_returned_to_hand),
            TurnCount::CreaturesLeft => u32::from(self.creatures_left),
            TurnCount::CreaturesExiled => u32::from(self.creatures_exiled),
            TurnCount::FoodsSacrificed => u32::from(self.foods_sacrificed),
            TurnCount::ArtifactsSacrificed => u32::from(self.artifacts_sacrificed),
            TurnCount::Descended => u32::from(self.descended),
            TurnCount::FaceDownPermanentsEntered => u32::from(self.face_down_permanents_entered),
            TurnCount::PermanentsTurnedFaceUp => u32::from(self.permanents_turned_face_up),
            TurnCount::ArtifactsDied => u32::from(self.artifacts_died),
            TurnCount::CreatureCardsPutIntoGraveyard => {
                u32::from(self.creature_cards_put_into_graveyard)
            }
            TurnCount::CrimesCommitted => u32::from(self.crimes_committed),
            TurnCount::AttackedPlayerOrPlaneswalker => {
                u32::from(self.attacked_player_or_planeswalker)
            }
        })
    }

    pub fn performed(&self, action: KeywordAction) -> bool {
        match action {
            KeywordAction::Search => self.searched_library,
            KeywordAction::Scry => self.scried,
            KeywordAction::Surveil => self.surveilled,
            // No card asks turn history about these keyword actions.
            KeywordAction::Connive
            | KeywordAction::Investigate
            | KeywordAction::Forage
            | KeywordAction::CollectEvidence
            | KeywordAction::SolveCase
            | KeywordAction::ManifestDread
            | KeywordAction::GiveGift => false,
            KeywordAction::Proliferate => self.proliferated,
            KeywordAction::Discard => self.cards_discarded > 0,
            KeywordAction::FaceDilemma => self.dilemmas_faced > 0,
            KeywordAction::Waterbend => self.bent & Bending::Water as u8 != 0,
            KeywordAction::Earthbend => self.bent & Bending::Earth as u8 != 0,
            KeywordAction::Firebend => self.bent & Bending::Fire as u8 != 0,
            KeywordAction::Airbend => self.bent & Bending::Air as u8 != 0,
        }
    }
}

#[cfg(feature = "python")]
#[pyo3::pymethods]
impl PlayerTurnHistory {
    #[new]
    fn py_new() -> Self {
        Self::default()
    }
}

/// A kind of bending (CR 701.65–701.67 and firebending, CR 702.189); its
/// value is its bit in [`PlayerTurnHistory::bent`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[repr(u8)]
pub enum Bending {
    Water = 1,
    Earth = 2,
    Fire = 4,
    Air = 8,
}

impl Bending {
    pub const ALL: [Bending; 4] = [Bending::Water, Bending::Earth, Bending::Fire, Bending::Air];
}

/// Damage one permanent dealt another this turn. Each names its exact
/// battlefield appearance (CR 400.7). Combat damage to players is
/// [`TurnState::combat_hit_sources`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
struct DamagePair(
    #[serde(serialize_with = "crate::state::game_object::exact")] ObjectId,
    #[serde(serialize_with = "crate::state::game_object::exact")] ObjectId,
);

/// Per-turn counts by ability key, sorted by key so equal logs serialize and
/// hash identically. Clones share storage until written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TurnAbilityCounts(EcoVec<(AbilityKey, u32)>);

impl serde::Serialize for TurnAbilityCounts {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|(key, count)| (key, count)))
    }
}

impl TurnAbilityCounts {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, key: &AbilityKey) -> Option<u32> {
        self.0
            .binary_search_by(|(k, _)| k.cmp(key))
            .ok()
            .map(|i| self.0[i].1)
    }

    /// Adds one to `key`'s count and returns the new count.
    pub fn increment(&mut self, key: AbilityKey) -> u32 {
        match self.0.binary_search_by(|(k, _)| k.cmp(&key)) {
            Ok(i) => {
                let entry = &mut self.0.make_mut()[i];
                entry.1 += 1;
                entry.1
            }
            Err(i) => {
                self.0.insert(i, (key, 1));
                1
            }
        }
    }

    pub fn clear(&mut self) {
        if !self.0.is_empty() {
            self.0 = EcoVec::new();
        }
    }

    /// Forgets the uses of `source`'s printed abilities (CR 707.2, 607.1: a
    /// new copiable value is a new instance of each printed ability).
    pub fn clear_printed(&mut self, source: ObjectId) {
        if self.0.iter().any(|(k, _)| {
            k.source == source && matches!(k.set, crate::state::ability::AbilitySet::Printed(_))
        }) {
            self.0 = self
                .0
                .iter()
                .filter(|(k, _)| {
                    !(k.source == source
                        && matches!(k.set, crate::state::ability::AbilitySet::Printed(_)))
                })
                .cloned()
                .collect();
        }
    }

    /// Sets `key`'s count outright.
    pub fn insert(&mut self, key: AbilityKey, count: u32) {
        match self.0.binary_search_by(|(k, _)| k.cmp(&key)) {
            Ok(i) => self.0.make_mut()[i].1 = count,
            Err(i) => self.0.insert(i, (key, count)),
        }
    }

    pub fn contains_key(&self, key: &AbilityKey) -> bool {
        self.get(key).is_some()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&AbilityKey, u32)> + '_ {
        self.0.iter().map(|(key, count)| (key, *count))
    }

    pub fn keys(&self) -> impl Iterator<Item = &AbilityKey> + '_ {
        self.0.iter().map(|(key, _)| key)
    }

    /// Entries whose key lies in `bounds`, ascending.
    pub fn range(
        &self,
        bounds: impl RangeBounds<AbilityKey>,
    ) -> impl Iterator<Item = (&AbilityKey, u32)> + '_ {
        let start = match bounds.start_bound() {
            Bound::Included(k) => self.0.partition_point(|(e, _)| e < k),
            Bound::Excluded(k) => self.0.partition_point(|(e, _)| e <= k),
            Bound::Unbounded => 0,
        };
        let end = match bounds.end_bound() {
            Bound::Included(k) => self.0.partition_point(|(e, _)| e <= k),
            Bound::Excluded(k) => self.0.partition_point(|(e, _)| e < k),
            Bound::Unbounded => self.0.len(),
        };
        self.0[start..end.max(start)]
            .iter()
            .map(|(key, count)| (key, *count))
    }
}

/// Sorted by source then recipient, so each source's hits form one slice.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, serde::Serialize)]
pub struct DamageHistory(EcoVec<DamagePair>);

impl DamageHistory {
    pub fn record(&mut self, source: ObjectId, recipient: ObjectId) {
        let pair = DamagePair(source, recipient);
        if let Err(index) = self.0.binary_search(&pair) {
            self.0.insert(index, pair);
        }
    }

    pub fn contains(&self, source: ObjectId, recipient: ObjectId) -> bool {
        self.0.binary_search(&DamagePair(source, recipient)).is_ok()
    }

    pub fn recipients(&self, source: ObjectId) -> impl Iterator<Item = ObjectId> + '_ {
        let start = self.0.partition_point(|pair| pair.0 < source);
        self.0[start..]
            .iter()
            .take_while(move |pair| pair.0 == source)
            .map(|pair| pair.1)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Visit every `ObjectId` (source or recipient) recorded in this turn's
    /// damage history.
    pub(crate) fn visit_objects(&self, mut visit: impl FnMut(ObjectId)) {
        for DamagePair(source, recipient) in &self.0 {
            visit(*source);
            visit(*recipient);
        }
    }
}

/// A source as it dealt combat damage to a player (CR 510.2). "Was dealt
/// combat damage by a legendary creature this turn" asks what the source was
/// then, not what it has become or where it has gone (CR 608.2h).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct CombatHitSource {
    pub player: PlayerId,
    pub source: PermanentLki,
}

/// A source's damage as it was dealt (CR 120.2). "Red sources you controlled
/// dealt 4 or more damage this turn" asks the source's controller and colors
/// then, not what it has become or where it has gone (CR 608.2h).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct RecordedDamageDealt {
    pub controller: PlayerId,
    pub combat: bool,
    pub amount: u32,
    /// Bit set over [`Color::bit`] of the source when it dealt the damage.
    pub colors: u8,
    /// The object that dealt it: a new incarnation after a zone change counts
    /// as another source (CR 400.7). Totals-only games omit the identity
    /// to preserve their canonical replay bytes.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::state::game_object::exact"
    )]
    pub source: Option<ObjectId>,
}

/// One cast this turn: the spell's stack appearance and the printed profile
/// it was cast as. The profile outlives the appearance: once an Adventure,
/// Omen or back face leaves the stack, the card shows its front again, but
/// "if you've cast an instant or sorcery spell this turn" still asks what was
/// cast (CR 716.3, 702.181, 712.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordedCast {
    pub object: ObjectId,
    pub profile: crate::state::card::SpellProfile,
    /// Cast from anywhere other than a hand ("from anywhere other than your
    /// hand"), read as the spell was cast.
    pub outside_hand: bool,
    /// How many spells either player had cast this turn before this one.
    /// Storm (CR 702.40a) asks it, and the seats' lists share no order.
    pub ordinal: u16,
}

/// A front-face cast from hand records `(slot, ordinal)`; anything else adds
/// its profile, and a cast from outside a hand adds `true`.
impl serde::Serialize for RecordedCast {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self {
            object,
            profile,
            outside_hand,
            ordinal,
        } = *self;
        if outside_hand {
            serde::Serialize::serialize(&(object, ordinal, profile, true), serializer)
        } else if profile.is_front() {
            serde::Serialize::serialize(&(object, ordinal), serializer)
        } else {
            serde::Serialize::serialize(&(object, ordinal, profile), serializer)
        }
    }
}

/// Ordered casts by seat for the current and previous turns. Shared by
/// game snapshots until a spell is cast or the turn changes.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct TurnCasts {
    #[serde(rename = "spells_cast")]
    pub this_turn: [Vec<RecordedCast>; 2],
    /// Count-only cast history from an outside referee. Never invent a
    /// source for rules that test what was cast.
    #[doc(hidden)]
    #[serde(skip_serializing_if = "no_unidentified_casts")]
    pub unidentified: [u32; 2],
    /// Seats that cast a spell in a turn before the current one (CR 601.2i:
    /// "the first spell you've cast this game"), set as each turn ends.
    #[serde(skip_serializing_if = "no_flags")]
    pub cast_in_earlier_turn: [bool; 2],
    /// Every spell name each seat has cast this game with how often, capped
    /// at two (CR 601.2i; "another spell named ..." needs only none, one or
    /// more). A copy was never cast (CR 707.10) and a face-down spell has no
    /// name (CR 708.2), so neither is recorded. Sorted by name.
    #[serde(skip_serializing_if = "no_names")]
    pub names_cast: [Vec<(Box<str>, u8)>; 2],
    #[serde(flatten)]
    pub previous: Option<Arc<CompletedTurn>>,
}

fn no_names(names: &[Vec<(Box<str>, u8)>; 2]) -> bool {
    names.iter().all(Vec::is_empty)
}

impl TurnCasts {
    /// Note that `seat` cast a spell named `name`.
    pub fn record_name(&mut self, seat: PlayerId, name: &str) {
        let names = &mut self.names_cast[seat.0];
        match names.binary_search_by(|(known, _)| (**known).cmp(name)) {
            Ok(at) => names[at].1 = (names[at].1 + 1).min(2),
            Err(at) => names.insert(at, (name.into(), 1)),
        }
    }

    /// How many spells named `name` `seat` has cast this game, at most two.
    pub fn times_cast_named(&self, seat: PlayerId, name: &str) -> u8 {
        let names = &self.names_cast[seat.0];
        names
            .binary_search_by(|(known, _)| (**known).cmp(name))
            .map_or(0, |at| names[at].1)
    }
}

fn no_flags(flags: &[bool; 2]) -> bool {
    *flags == [false; 2]
}

/// The preceding turn taken, including an extra turn (CR 500.7).
#[derive(Clone, Debug, serde::Serialize)]
pub struct CompletedTurn {
    #[serde(rename = "last_turn_player")]
    pub active_player: PlayerId,
    #[serde(rename = "previous_spells_cast", skip_serializing_if = "no_casts")]
    pub casts: [Vec<RecordedCast>; 2],
    #[doc(hidden)]
    #[serde(
        rename = "previous_unidentified",
        skip_serializing_if = "no_unidentified_casts"
    )]
    pub unidentified: [u32; 2],
    #[serde(
        rename = "previous_history",
        skip_serializing_if = "crate::state::is_zero"
    )]
    pub history: [PlayerTurnHistory; 2],
}

fn no_casts(casts: &[Vec<RecordedCast>; 2]) -> bool {
    casts.iter().all(Vec::is_empty)
}

fn no_unidentified_casts(counts: &[u32; 2]) -> bool {
    *counts == [0; 2]
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct SkippedTurnAction {
    pub controller: PlayerId,
    #[serde(serialize_with = "crate::state::game_object::exact")]
    pub source: ObjectId,
    pub effects: Vec<Effect>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct TurnState {
    #[serde(skip_serializing_if = "EcoVec::is_empty")]
    pub player_controls: EcoVec<PlayerControl>,
    pub active_player: PlayerId,
    pub turn_number: u32,
    /// Completed turns by seat, used only for training trace lengths.
    #[serde(skip)]
    pub turns_completed: [u32; 2],
    /// Boundaries between a seat's main/combat segments and between turns.
    #[serde(skip)]
    pub phase_segments_completed: [u32; 2],
    pub lands_played: u32,
    #[serde(flatten)]
    pub casts: Arc<TurnCasts>,
    /// Each player's history this turn, by player index. Resets every turn.
    pub history: [PlayerTurnHistory; 2],
    /// Each graveyard arrival this turn, in order, with its origin and exact
    /// appearance. Leaving the graveyard mints a new object (CR 400.7).
    #[serde(skip_serializing_if = "EcoVec::is_empty")]
    #[serde(serialize_with = "crate::state::game_object::exact::<[_], _>")]
    pub graveyard_arrivals: EcoVec<(ObjectId, GraveyardArrival)>,
    /// The hand appearance of each card drawn this turn (CR 121.1), kept only
    /// while a card in the game asks which they are.
    #[serde(skip_serializing_if = "EcoVec::is_empty")]
    #[serde(serialize_with = "crate::state::game_object::exact::<[_], _>")]
    pub drawn_this_turn: EcoVec<ObjectId>,
    /// Each permanent that entered the battlefield this turn, as the exact
    /// appearance and the controller it entered under (CR 400.7). Its
    /// characteristics are read through the live object or its LKI
    /// (CR 603.10a), so a creature that died since still counts.
    #[serde(
        skip_serializing_if = "EcoVec::is_empty",
        serialize_with = "crate::state::game_object::exact::<[_], _>"
    )]
    pub entered_this_turn: EcoVec<(ObjectId, PlayerId)>,
    /// Characteristics at entry (CR 603.6a, 400.7), captured only for
    /// pools that read HistoryMask::ENTERED_PERMANENTS.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entered_characteristics: Option<Arc<Vec<PermanentLki>>>,
    /// Each creature that died this turn (CR 700.4), as it last existed on
    /// the battlefield (CR 603.10a), captured only for pools that read
    /// HistoryMask::DIED_THIS_TURN.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub died_this_turn: Option<Arc<Vec<PermanentLki>>>,

    /// Positive damage one permanent dealt another this turn; combat damage
    /// to players is `combat_hit_sources`.
    #[serde(skip_serializing_if = "DamageHistory::is_empty")]
    pub damage_pairs: DamageHistory,
    /// The controller of the source at the moment it dealt each positive
    /// damage to a permanent (CR 608.2h), read by "dealt damage this turn by
    /// a source you controlled". Derived from the same events as
    /// `damage_pairs`, recorded only when a card in the match reads it
    /// (`HistoryMask::DAMAGE_CONTROLLERS`). Boxed to stay within
    /// `TrackedState`'s inline footprint ceiling.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damage_controllers: Option<Box<Vec<(PlayerId, ObjectId)>>>,
    /// Each distinct appearance of a source dealing combat damage to a
    /// player this turn, in the order dealt.
    #[serde(skip_serializing_if = "EcoVec::is_empty")]
    pub combat_hit_sources: EcoVec<CombatHitSource>,
    /// Each positive damage event a source dealt this turn, in the order
    /// dealt (CR 120.2). Written only for matches whose cards read it.
    /// Shared via `Option<Arc<Vec<_>>>` (8 bytes inline, CoW on fork) to stay
    /// within `TrackedState`'s inline footprint ceiling.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damage_dealt_this_turn: Option<Arc<Vec<RecordedDamageDealt>>>,
    /// Total damage each object received this turn (CR 120.3), keyed by exact
    /// appearance and sorted. Written only for matches whose cards read it
    /// (`HistoryMask::DAMAGE_RECEIVED_AMOUNT`); unlike marked damage it
    /// survives regeneration and departure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damage_received_this_turn: Option<Arc<Vec<(ObjectId, u32)>>>,
    /// Sorted by exact battlefield appearance, incremented only at declaration commit.
    #[serde(
        skip_serializing_if = "EcoVec::is_empty",
        serialize_with = "crate::state::game_object::exact::<[_], _>"
    )]
    pub attacks_this_turn: EcoVec<(ObjectId, u32)>,
    /// Exact `(crewer, vehicle)` appearances paired by a crew cost paid this
    /// turn, sorted and deduplicated. Paying the cost crews the Vehicle even
    /// if the ability is countered (CR 702.122d), and a new appearance of
    /// either is a new object with no crew history (CR 400.7).
    #[serde(
        skip_serializing_if = "EcoVec::is_empty",
        serialize_with = "crate::state::game_object::exact::<[_], _>"
    )]
    pub crewed_this_turn: EcoVec<(ObjectId, ObjectId)>,
    /// Exact `(saddler, mount)` appearances paired by a saddle cost paid this
    /// turn, sorted and deduplicated. Paying the cost saddles the Mount even
    /// if the ability is countered (CR 702.171c), and a new appearance of
    /// either has no saddle history (CR 400.7).
    /// Saddle participation is tracked separately from crew participation.
    #[serde(
        skip_serializing_if = "EcoVec::is_empty",
        serialize_with = "crate::state::game_object::exact::<[_], _>"
    )]
    pub saddled_this_turn: EcoVec<(ObjectId, ObjectId)>,
    /// Exact battlefield appearances each player put a lore counter on this
    /// `(permanent_object, by_player, kind)` for counters put on permanents this
    /// turn, sorted and deduplicated; entry counters included (CR 122.6).
    #[serde(
        skip_serializing_if = "EcoVec::is_empty",
        serialize_with = "crate::state::game_object::exact::<[_], _>"
    )]
    pub counters_put_this_turn: EcoVec<(ObjectId, PlayerId, crate::state::permanent::CounterKind)>,
    /// Exact `(permanent_object, targeting controller)` pairs that a spell or
    /// ability targeted this turn, sorted and deduplicated. A new appearance
    /// is a new object with no targeting history (CR 400.7). Written only for
    /// matches whose cards read it (Valiant, CR 603.2).
    #[serde(
        skip_serializing_if = "EcoVec::is_empty",
        serialize_with = "crate::state::game_object::exact::<[_], _>"
    )]
    pub targeted_this_turn: EcoVec<(ObjectId, PlayerId)>,
    /// Once-each-turn uses by exact source, ability set and slot. A
    /// `TriggerCondition::OnceEachTurn` is recorded as it fires, an
    /// `Effect::MayOnceEachTurn` option as it is taken, an activated "once
    /// each turn" ability as it is activated.
    #[serde(
        rename = "ability_triggers_this_turn",
        skip_serializing_if = "TurnAbilityCounts::is_empty"
    )]
    pub ability_uses_this_turn: TurnAbilityCounts,
    /// Resolution counts for rules that check the Nth resolution this turn.
    /// Resets every turn.
    pub ability_resolutions_this_turn: TurnAbilityCounts,
    /// Extra turns still to be taken (CR 500.7), the most recently created
    /// last: it is taken first.
    #[serde(skip_serializing_if = "EcoVec::is_empty")]
    pub extra_turns: EcoVec<ExtraTurn>,
    /// Extra turns each seat has begun this game (CR 500.7).
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    pub extra_turns_begun: [u8; 2],
    /// The extra turn now beginning, until the game runs its `during`
    /// instructions at the start of its untap step.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beginning: Option<Box<ExtraTurn>>,
    /// CR 614.10b, in the order the turns were skipped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped_turn_actions: Option<Box<Vec<SkippedTurnAction>>>,
    /// While extra turns are being taken: the player whose turn follows them,
    /// the one who would have played after the turn they interrupted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resume_with: Option<PlayerId>,
    /// Additional phases in creation order. The newest is taken first.
    #[serde(
        rename = "additional_combats",
        skip_serializing_if = "EcoVec::is_empty"
    )]
    pub additional_phases: EcoVec<AdditionalPhase>,
    /// During an upkeep-only beginning phase, whose phase exit is pending.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upkeep_only_after: Option<PhaseKind>,
    /// Additional upkeep steps to follow the current one (CR 500.9).
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    pub additional_upkeep_steps: u32,
    /// Additional end steps to follow the current one (CR 500.9).
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    pub additional_end_steps: u32,
    /// The current upkeep is an additional step, so not the turn's first.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub in_additional_upkeep: bool,
    /// During an additional combat phase that limits its attackers: which
    /// creatures can attack ("only land creatures can attack"). Boxed: it is
    /// rarely set and would otherwise hold a whole predicate inline in every
    /// cloned game.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub combat_attackers: Option<Box<CardPredicate>>,
    /// The current combat phase is followed by an additional main phase.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub combat_followed_by_main: bool,
    /// While an additional main phase is pending or being played: the step
    /// position the turn returns to when it ends.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_main_resume: Option<(u8, u8)>,
    /// Day, night, or neither (CR 732.1). Unlike the rest of the turn state
    /// it persists across turns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day_night: Option<DayNight>,
    pub current_phase: usize,
    pub current_step: usize,
    pub step_initialized: bool,
    pub turn_based_actions_complete: bool,
    pub cleanup_priority: bool,
    /// The active player has drawn a card during the current step, so a
    /// later draw in their draw step is not their first one there (Bard,
    /// King of Dale).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub active_drew_this_step: bool,
}

impl TurnState {
    /// Own turns begun, including the current turn, with both seats at zero during opening.
    pub fn own_turn_round(&self, seat: usize) -> u32 {
        self.turns_completed[seat] + u32::from(self.turn_number > 0 && self.active_player.0 == seat)
    }

    /// The turn a delayed watcher counts in: the game's own turn number with
    /// `any_player`, else `controller`'s own-turn round.
    pub fn delayed_turn(&self, controller: PlayerId, any_player: bool) -> u32 {
        if any_player {
            self.turn_number
        } else {
            self.own_turn_round(controller.0)
        }
    }

    /// Players this exact source appearance dealt combat damage to this
    /// turn, in seat order. A later appearance of the same card is a new
    /// object with no hits (CR 400.7).
    pub fn combat_players(&self, source: ObjectId) -> Vec<PlayerId> {
        let mut players = Vec::new();
        for hit in self
            .combat_hit_sources
            .iter()
            .filter(|hit| hit.source.object == source)
        {
            if let Err(index) = players.binary_search(&hit.player) {
                players.insert(index, hit.player);
            }
        }
        players
    }

    pub(super) fn casts_mut(&mut self) -> &mut TurnCasts {
        Arc::make_mut(&mut self.casts)
    }

    /// Spells cast this turn by either player, including a referee's
    /// unidentified ones.
    pub fn spells_cast_so_far(&self) -> u16 {
        let identified = self.casts.this_turn.iter().map(Vec::len).sum::<usize>();
        let unidentified = self.casts.unidentified.iter().sum::<u32>() as usize;
        u16::try_from(identified + unidentified).unwrap_or(u16::MAX)
    }

    /// The record of this turn's cast of that exact stack appearance.
    pub fn cast_of(&self, spell: ObjectId) -> Option<RecordedCast> {
        self.casts
            .this_turn
            .iter()
            .flatten()
            .find(|cast| cast.object == spell)
            .copied()
    }

    pub fn creature_died_this_turn(&self) -> bool {
        self.history.iter().any(|seat| seat.creatures_died > 0)
    }

    pub fn last_turn_player(&self) -> Option<PlayerId> {
        self.casts.previous.as_ref().map(|turn| turn.active_player)
    }

    pub fn casts_for(&self, player: PlayerId, turn: HistoryTurn) -> &[RecordedCast] {
        match turn {
            HistoryTurn::ThisTurn => &self.casts.this_turn[player.0],
            HistoryTurn::LastTurn => self
                .casts
                .previous
                .as_ref()
                .map_or(&[], |turn| turn.casts[player.0].as_slice()),
        }
    }

    pub fn count(&self, player: PlayerId, turn: HistoryTurn, count: TurnCount) -> u32 {
        if count == TurnCount::SpellsCast {
            let unidentified = match turn {
                HistoryTurn::ThisTurn => self.casts.unidentified[player.0],
                HistoryTurn::LastTurn => self
                    .casts
                    .previous
                    .as_ref()
                    .map_or(0, |last| last.unidentified[player.0]),
            };
            return unidentified.saturating_add(self.casts_for(player, turn).len() as u32);
        }
        if count == TurnCount::SpellsCastFromHand {
            return self
                .casts_for(player, turn)
                .iter()
                .filter(|cast| !cast.outside_hand)
                .count() as u32;
        }
        self.histories(turn)
            .and_then(|histories| histories[player.0].count(count))
            .unwrap_or_default()
    }

    /// Each player's history for `turn`, by player index. The game's first
    /// turn has no preceding turn.
    pub fn histories(&self, turn: HistoryTurn) -> Option<&[PlayerTurnHistory; 2]> {
        match turn {
            HistoryTurn::ThisTurn => Some(&self.history),
            HistoryTurn::LastTurn => self.casts.previous.as_ref().map(|turn| &turn.history),
        }
    }

    /// Whether any seat `who` names, relative to `you`, has a `turn` history
    /// matching `done`.
    pub fn any_history(
        &self,
        who: Actor,
        you: PlayerId,
        turn: HistoryTurn,
        done: impl Fn(&PlayerTurnHistory) -> bool,
    ) -> bool {
        self.histories(turn).is_some_and(|histories| {
            histories
                .iter()
                .enumerate()
                .any(|(seat, history)| who.includes(you, PlayerId(seat)) && done(history))
        })
    }

    /// Distinct sources the given players controlled when they dealt damage this turn.
    pub(crate) fn damage_sources(&self, players: &[PlayerId]) -> usize {
        let damage = self.damage_dealt_this_turn();
        if damage.is_empty() {
            return 0;
        }
        let mut sources: SmallVec<[ObjectId; 32]> = damage
            .iter()
            .filter(|dealt| players.contains(&dealt.controller))
            .filter_map(|dealt| dealt.source)
            .collect();
        sources.sort_unstable();
        sources.dedup();
        sources.len()
    }

    /// Public damage totals in stable (combat, source colors) order.
    pub(crate) fn damage_totals(&self, player: PlayerId) -> impl Iterator<Item = (bool, u8, u32)> {
        // The combat bit sorts above the five source color bits.
        const MASKS: usize = 1 << crate::state::mana::Color::COLORS.len();
        let mut totals = [0u32; 2 * MASKS];
        for damage in self.damage_dealt_this_turn() {
            if damage.controller == player {
                totals[usize::from(damage.combat) * MASKS + usize::from(damage.colors)] +=
                    damage.amount;
            }
        }
        totals.into_iter().enumerate().filter_map(|(key, amount)| {
            (amount != 0).then_some((key >= MASKS, (key % MASKS) as u8, amount))
        })
    }

    pub fn noncombat_damage_taken_last_turn(&self, player: PlayerId) -> u32 {
        self.histories(HistoryTurn::LastTurn)
            .map_or(0, |histories| histories[player.0].noncombat_damage_taken)
    }

    pub fn attack_count(&self, object: ObjectId) -> u32 {
        self.attacks_this_turn
            .binary_search_by_key(&object, |entry| entry.0)
            .map_or(0, |index| self.attacks_this_turn[index].1)
    }

    pub fn record_attack(&mut self, object: ObjectId) {
        match self
            .attacks_this_turn
            .binary_search_by_key(&object, |entry| entry.0)
        {
            Ok(index) => self.attacks_this_turn.make_mut()[index].1 += 1,
            Err(index) => self.attacks_this_turn.insert(index, (object, 1)),
        }
    }

    pub fn record_crew(&mut self, crewer: ObjectId, vehicle: ObjectId) {
        if let Err(index) = self.crewed_this_turn.binary_search(&(crewer, vehicle)) {
            self.crewed_this_turn.insert(index, (crewer, vehicle));
        }
    }

    pub fn record_saddle(&mut self, saddler: ObjectId, mount: ObjectId) {
        if let Err(index) = self.saddled_this_turn.binary_search(&(saddler, mount)) {
            self.saddled_this_turn.insert(index, (saddler, mount));
        }
    }

    pub fn record_counter_put(
        &mut self,
        object: ObjectId,
        by: PlayerId,
        kind: crate::state::permanent::CounterKind,
    ) {
        if let Err(index) = self
            .counters_put_this_turn
            .binary_search(&(object, by, kind))
        {
            self.counters_put_this_turn
                .insert(index, (object, by, kind));
        }
    }

    /// `(by_player, kind)` entries recorded on `object` this turn, in sorted order.
    pub fn counters_put_entries(
        &self,
        object: ObjectId,
    ) -> impl Iterator<Item = (PlayerId, crate::state::permanent::CounterKind)> + '_ {
        let start = self
            .counters_put_this_turn
            .partition_point(|&(obj, _, _)| obj < object);
        self.counters_put_this_turn[start..]
            .iter()
            .take_while(move |&&(obj, _, _)| obj == object)
            .map(|&(_, player, kind)| (player, kind))
    }

    /// Record that `by` targeted `object`; returns the seats that had already
    /// targeted it this turn, as a bit mask over seats.
    pub fn record_targeted(&mut self, object: ObjectId, by: PlayerId) -> u8 {
        let start = self
            .targeted_this_turn
            .partition_point(|&(obj, _)| obj < object);
        let prior = self.targeted_this_turn[start..]
            .iter()
            .take_while(|&&(obj, _)| obj == object)
            .fold(0u8, |mask, &(_, seat)| mask | 1 << seat.0);
        if let Err(index) = self.targeted_this_turn.binary_search(&(object, by)) {
            self.targeted_this_turn.insert(index, (object, by));
        }
        prior
    }

    /// Whether `by` targeted `object` this turn.
    pub fn targeted_by(&self, object: ObjectId, by: PlayerId) -> bool {
        self.targeted_this_turn.binary_search(&(object, by)).is_ok()
    }

    /// Kinds `by` put on `object` this turn, in kind order.
    pub fn counters_put_by(
        &self,
        object: ObjectId,
        by: PlayerId,
    ) -> impl Iterator<Item = crate::state::permanent::CounterKind> + '_ {
        let start = self
            .counters_put_this_turn
            .partition_point(|&(obj, player, _)| (obj, player) < (object, by));
        self.counters_put_this_turn[start..]
            .iter()
            .take_while(move |&&(obj, player, _)| obj == object && player == by)
            .map(|&(_, _, kind)| kind)
    }

    pub fn put_counter_on(
        &self,
        by: PlayerId,
        object: ObjectId,
        kind: Option<crate::state::permanent::CounterKind>,
    ) -> bool {
        match kind {
            Some(kind) => self
                .counters_put_this_turn
                .binary_search(&(object, by, kind))
                .is_ok(),
            None => self.counters_put_by(object, by).next().is_some(),
        }
    }

    /// Whether `crewer` crewed `vehicle` this turn, both as these exact appearances.
    pub fn crewed_by(&self, crewer: ObjectId, vehicle: ObjectId) -> bool {
        self.crewed_this_turn
            .binary_search(&(crewer, vehicle))
            .is_ok()
    }

    /// Whether `saddler` saddled `mount` this turn, both as these exact appearances.
    pub fn saddled_by(&self, saddler: ObjectId, mount: ObjectId) -> bool {
        self.saddled_this_turn
            .binary_search(&(saddler, mount))
            .is_ok()
    }

    /// The Mounts `saddler` saddled this turn.
    pub fn saddled_mounts(&self, saddler: ObjectId) -> impl Iterator<Item = ObjectId> + '_ {
        let start = self
            .saddled_this_turn
            .partition_point(|&(s, _)| s < saddler);
        self.saddled_this_turn[start..]
            .iter()
            .take_while(move |&&(s, _)| s == saddler)
            .map(|&(_, mount)| mount)
    }

    /// How many creatures crewed `vehicle` this turn, as exact appearances (CR 702.122d).
    pub fn crewers_of(&self, vehicle: ObjectId) -> u32 {
        self.crewed_this_turn
            .iter()
            .filter(|&&(_, v)| v == vehicle)
            .count() as u32
    }

    /// Reverse the unique (crewer, vehicle) pairs once for a whole battlefield.
    /// Keep departed crewers and distinguish a returned Vehicle from its old appearance.
    pub(crate) fn crewer_counts(
        &self,
        reads: super::history_reads::HistoryMask,
    ) -> impl Fn(ObjectId) -> u32 {
        let mut counts = crate::fast_hash::FastHashMap::default();
        if reads.reads(super::history_reads::HistoryMask::CREWED) {
            counts.reserve(self.crewed_this_turn.len());
            for &(_, vehicle) in &self.crewed_this_turn {
                *counts.entry(vehicle).or_insert(0) += 1;
            }
        }
        move |vehicle| counts.get(&vehicle).copied().unwrap_or_default()
    }

    /// The Vehicles `crewer` crewed this turn.
    pub fn crewed_vehicles(&self, crewer: ObjectId) -> impl Iterator<Item = ObjectId> + '_ {
        let start = self.crewed_this_turn.partition_point(|&(c, _)| c < crewer);
        self.crewed_this_turn[start..]
            .iter()
            .take_while(move |&&(c, _)| c == crewer)
            .map(|&(_, vehicle)| vehicle)
    }

    pub fn new(active_player: PlayerId) -> Self {
        Self {
            player_controls: EcoVec::new(),
            active_player,
            turn_number: 1,
            turns_completed: [0; 2],
            phase_segments_completed: [0; 2],
            lands_played: 0,
            casts: Default::default(),

            attacks_this_turn: EcoVec::new(),
            crewed_this_turn: EcoVec::new(),
            saddled_this_turn: EcoVec::new(),
            counters_put_this_turn: EcoVec::new(),
            targeted_this_turn: EcoVec::new(),
            damage_pairs: Default::default(),
            damage_controllers: None,
            combat_hit_sources: EcoVec::new(),
            damage_dealt_this_turn: None,
            damage_received_this_turn: None,
            history: Default::default(),
            graveyard_arrivals: EcoVec::new(),
            drawn_this_turn: EcoVec::new(),
            entered_this_turn: EcoVec::new(),
            entered_characteristics: None,
            died_this_turn: None,
            ability_resolutions_this_turn: TurnAbilityCounts::default(),
            ability_uses_this_turn: TurnAbilityCounts::default(),
            extra_turns: EcoVec::new(),
            extra_turns_begun: [0; 2],
            beginning: None,
            skipped_turn_actions: None,
            resume_with: None,
            additional_phases: EcoVec::new(),
            upkeep_only_after: None,
            combat_followed_by_main: false,
            extra_main_resume: None,
            additional_upkeep_steps: 0,
            additional_end_steps: 0,
            in_additional_upkeep: false,
            combat_attackers: None,
            day_night: None,
            current_phase: 0,
            current_step: 0,
            step_initialized: false,
            turn_based_actions_complete: false,
            cleanup_priority: false,
            active_drew_this_step: false,
        }
    }

    pub fn record_graveyard_arrival(&mut self, object: ObjectId, origin: GraveyardArrival) {
        debug_assert!(self.graveyard_arrival(object).is_none());
        self.graveyard_arrivals.push((object, origin));
    }

    /// How this exact graveyard appearance arrived, if it arrived this turn.
    pub(crate) fn graveyard_arrival(&self, object: ObjectId) -> Option<GraveyardArrival> {
        self.graveyard_arrivals
            .iter()
            .find_map(|&(arrival, origin)| (arrival == object).then_some(origin))
    }

    pub fn current_phase_kind(&self) -> PhaseKind {
        match self.current_phase {
            0 => PhaseKind::Beginning,
            1 => PhaseKind::PrecombatMain,
            2 => PhaseKind::Combat,
            3 => PhaseKind::PostcombatMain,
            4 => PhaseKind::Ending,
            _ => unreachable!("invalid phase index"),
        }
    }

    /// How far the turn has progressed, even during a CR 500.10 beginning phase.
    fn phase_in_sequence(&self) -> PhaseKind {
        self.upkeep_only_after
            .unwrap_or_else(|| self.current_phase_kind())
    }

    /// Would this be the active player's first actual draw this draw step?
    pub(crate) fn first_draw_in_draw_step(&self, player: PlayerId) -> bool {
        player == self.active_player
            && !self.active_drew_this_step
            && self.current_step_kind() == StepKind::Draw
    }

    pub fn current_step_kind(&self) -> StepKind {
        PHASE_STEPS[self.current_phase][self.current_step]
    }

    /// Whether this turn's attackers are not yet declared: the beginning
    /// phase, the first main phase or the beginning of the first combat.
    pub(super) fn before_attackers_declared(&self) -> bool {
        match self.phase_in_sequence() {
            PhaseKind::Beginning | PhaseKind::PrecombatMain => true,
            PhaseKind::Combat => {
                self.current_step_kind() == StepKind::BeginningOfCombat
                    && self.first_of_turn(TurnOccurrence::CombatPhase)
            }
            _ => false,
        }
    }

    /// No combat damage step has begun, and the turn has not moved past its
    /// first combat phase: a skipped damage step still ends the window.
    pub fn before_combat_damage_step(&self) -> bool {
        (self.phase_in_sequence() < PhaseKind::Combat
            || (self.current_phase_kind() == PhaseKind::Combat
                && self.current_step_kind() < StepKind::FirstStrikeCombatDamage))
            && self.history[self.active_player.0].combat_phases <= 1
    }

    /// The occurrence is under way and is the first of its kind this turn.
    pub fn first_of_turn(&self, occurrence: TurnOccurrence) -> bool {
        let history = &self.history[self.active_player.0];
        match occurrence {
            TurnOccurrence::CombatPhase => {
                self.current_phase_kind() == PhaseKind::Combat && history.combat_phases == 1
            }
            TurnOccurrence::EndStep => {
                self.current_step_kind() == StepKind::End && history.end_steps == 1
            }
            TurnOccurrence::Upkeep => {
                self.current_step_kind() == StepKind::Upkeep && !self.in_additional_upkeep
            }
        }
    }

    pub(crate) fn skipped_turn_actions(&self) -> &[SkippedTurnAction] {
        self.skipped_turn_actions
            .as_deref()
            .map_or(&[], Vec::as_slice)
    }

    pub(crate) fn damage_controllers(&self) -> &[(PlayerId, ObjectId)] {
        self.damage_controllers
            .as_deref()
            .map_or(&[], Vec::as_slice)
    }

    pub(crate) fn died_this_turn(&self) -> &[PermanentLki] {
        self.died_this_turn.as_deref().map_or(&[], Vec::as_slice)
    }

    pub(crate) fn entered_as(&self, object: ObjectId) -> Option<&PermanentLki> {
        self.entered_characteristics
            .as_ref()?
            .iter()
            .find(|lki| lki.object == object)
    }

    pub(crate) fn damage_dealt_this_turn(&self) -> &[RecordedDamageDealt] {
        self.damage_dealt_this_turn
            .as_deref()
            .map_or(&[], Vec::as_slice)
    }

    pub(crate) fn damage_received_this_turn(&self) -> &[(ObjectId, u32)] {
        self.damage_received_this_turn
            .as_deref()
            .map_or(&[], Vec::as_slice)
    }

    pub(crate) fn damage_received_by(&self, object: ObjectId) -> u32 {
        self.damage_received_this_turn
            .as_deref()
            .and_then(|rows| {
                rows.binary_search_by_key(&object, |row| row.0)
                    .ok()
                    .map(|index| rows[index].1)
            })
            .unwrap_or(0)
    }

    pub(crate) fn add_damage_received(&mut self, object: ObjectId, amount: u32) {
        let rows = Arc::make_mut(
            self.damage_received_this_turn
                .get_or_insert_with(|| Arc::new(Vec::new())),
        );
        match rows.binary_search_by_key(&object, |row| row.0) {
            Ok(index) => rows[index].1 += amount,
            Err(index) => rows.insert(index, (object, amount)),
        }
    }

    pub(crate) fn push_damage_dealt(&mut self, damage: RecordedDamageDealt) {
        Arc::make_mut(
            self.damage_dealt_this_turn
                .get_or_insert_with(|| Arc::new(Vec::new())),
        )
        .push(damage);
    }

    /// Current combat includes ordinary combat so an
    /// unrestricted extra combat needs no new scheduling state to display.
    pub(crate) fn schedule_with_actions(
        &self,
        skipped_turn_actions: Vec<crate::experience::SkippedTurnActionView>,
    ) -> crate::experience::ScheduleView {
        use crate::experience::{CombatView, ScheduleView};
        let combat = |attackers: Option<&CardPredicate>,
                      followed_by_main: bool,
                      after_main: bool| CombatView {
            followed_by_main,
            after_main,
            player_index: self.active_player.0 as u32,
            attackers: attackers.map(|predicate| {
                crate::agent::ability_description::predicate_description(predicate, "creatures")
            }),
        };
        ScheduleView {
            skipped_turn_actions,
            extra_turns: self
                .extra_turns
                .iter()
                .rev()
                .map(|turn| turn.player.0 as u32)
                .collect(),
            resume_with: self.resume_with.map(|player| player.0 as u32),
            current_combat: (self.current_phase_kind() == PhaseKind::Combat).then(|| {
                combat(
                    self.combat_attackers.as_deref(),
                    self.combat_followed_by_main,
                    false,
                )
            }),
            additional_combats: self
                .additional_combats()
                .rev()
                .map(|pending| {
                    combat(
                        pending.attackers.as_ref(),
                        pending.followed_by_main,
                        pending.after_main,
                    )
                })
                .collect(),
            additional_upkeep_steps: self.total_additional_upkeep_steps(),
            additional_end_steps: self.additional_end_steps,
        }
    }

    pub fn can_cast_sorceries(&self) -> bool {
        // CR 117.1a, 307.1 — Sorcery timing is restricted to main phases.
        matches!(
            self.current_phase_kind(),
            PhaseKind::PrecombatMain | PhaseKind::PostcombatMain
        )
    }

    pub fn step_has_priority(step: StepKind) -> bool {
        // CR 502.4, 514.3a — No priority in untap or most cleanup steps.
        !matches!(step, StepKind::Untap | StepKind::Cleanup)
    }

    pub(super) fn end_control_interval(&mut self, ended: StepKind) {
        let ends = |control: &PlayerControl| {
            control.active
                && ended
                    == match control.duration {
                        PlayerControlDuration::NextCombat => StepKind::EndOfCombat,
                        PlayerControlDuration::NextTurn => StepKind::Cleanup,
                    }
        };
        // Probe first so a shared log is never copied for an unrelated step.
        if self.player_controls.iter().any(ends) {
            self.player_controls.retain(|control| !ends(control));
        }
    }

    /// CR 725.1d and 514.3a both start a new cleanup step of this turn.
    /// A turn-long control interval ends only when the turn actually advances.
    pub(crate) fn start_cleanup(&mut self) {
        if self.current_phase_kind() == PhaseKind::Combat {
            self.end_control_interval(StepKind::EndOfCombat);
        }
        // Cleanup joins the final segment even when earlier phases were skipped.
        if self.phase_in_sequence() < PhaseKind::PostcombatMain {
            self.phase_segments_completed[self.active_player.0] += 1;
        }
        self.clear_additional_phases();
        self.current_phase = PhaseKind::Ending as usize;
        self.current_step = PHASE_STEPS[self.current_phase].len() - 1;
        self.reset_step();
    }

    fn clear_additional_phases(&mut self) {
        self.additional_phases.clear();
        self.upkeep_only_after = None;
        self.additional_upkeep_steps = 0;
        self.additional_end_steps = 0;
        self.in_additional_upkeep = false;
        self.combat_attackers = None;
        self.combat_followed_by_main = false;
        self.extra_main_resume = None;
    }

    pub fn advance_step(&mut self) {
        self.end_control_interval(self.current_step_kind());
        self.advance_step_position();
    }

    /// Begin pending intervals only after the game commits to taking this step.
    pub(super) fn start_control_interval(&mut self) {
        let started = self.current_step_kind();
        let active_player = self.active_player;
        let begins = |control: &PlayerControl| {
            control.player == active_player
                && !control.active
                && started
                    == match control.duration {
                        PlayerControlDuration::NextCombat => StepKind::BeginningOfCombat,
                        PlayerControlDuration::NextTurn => StepKind::Untap,
                    }
        };
        if !self.player_controls.iter().any(begins) {
            return;
        }
        for control in self.player_controls.make_mut() {
            if !begins(control) {
                continue;
            }
            control.active = true;
            if std::mem::take(&mut control.extra_turn_after) {
                self.extra_turns.push(ExtraTurn::plain(control.player));
            }
        }
    }

    pub fn additional_combats(&self) -> impl DoubleEndedIterator<Item = &AdditionalCombat> {
        self.additional_phases
            .iter()
            .filter_map(AdditionalPhase::combat)
    }

    pub fn push_additional_combat(&mut self, combat: AdditionalCombat) {
        self.additional_phases.push(AdditionalPhase::Combat(combat));
    }

    pub fn push_additional_upkeep_phases(&mut self, count: u32) {
        if count == 0 {
            return;
        }
        if let Some(AdditionalPhase::UpkeepOnly { upkeep_only }) =
            self.additional_phases.make_mut().last_mut()
        {
            *upkeep_only = upkeep_only.saturating_add(count);
        } else {
            self.additional_phases
                .push(AdditionalPhase::UpkeepOnly { upkeep_only: count });
        }
    }

    pub fn total_additional_upkeep_steps(&self) -> u32 {
        self.additional_phases
            .iter()
            .fold(self.additional_upkeep_steps, |total, phase| match phase {
                AdditionalPhase::Combat(_) => total,
                AdditionalPhase::UpkeepOnly { upkeep_only } => total.saturating_add(*upkeep_only),
            })
    }

    /// The count of additional steps pending after the current `step`.
    pub(crate) fn additional_steps_mut(&mut self, step: AdditionalStep) -> &mut u32 {
        match step {
            AdditionalStep::Upkeep => &mut self.additional_upkeep_steps,
            AdditionalStep::End => &mut self.additional_end_steps,
        }
    }

    pub(super) fn reset_step(&mut self) {
        self.cleanup_priority = false;
        self.active_drew_this_step = false;
        self.step_initialized = false;
        self.turn_based_actions_complete = false;
    }

    /// CR 500.9 repeats stay inside the current phase. Otherwise, leaving an
    /// upkeep-only phase resumes the ordinary exit of the phase it followed.
    fn exit_position(&self) -> (usize, usize) {
        if let Some(phase) = self.upkeep_only_after {
            if self.additional_upkeep_steps == 0 {
                let phase = phase as usize;
                return (phase, PHASE_STEPS[phase].len() - 1);
            }
        }
        (self.current_phase, self.current_step)
    }

    fn combat_after(&self, ended: StepKind) -> bool {
        let Some(AdditionalPhase::Combat(next)) = self.additional_phases.last() else {
            return false;
        };
        match ended {
            StepKind::Main | StepKind::PostcombatMain => next.follows_main(),
            // A combat added during combat precedes even an owed main.
            StepKind::EndOfCombat => !(self.combat_followed_by_main && next.follows_main()),
            _ => false,
        }
    }

    pub(super) fn next_step_position(&self) -> (usize, usize) {
        let (phase, step) = self.exit_position();
        let ended = PHASE_STEPS[phase][step];
        if step + 1 == PHASE_STEPS[phase].len()
            && ended != StepKind::Cleanup
            && matches!(
                self.additional_phases.last(),
                Some(AdditionalPhase::UpkeepOnly { .. })
            )
        {
            return (PhaseKind::Beginning as usize, 1);
        }
        if self.combat_after(ended) {
            return (PhaseKind::Combat as usize, 0);
        }
        if matches!(ended, StepKind::Main | StepKind::PostcombatMain)
            || (ended == StepKind::EndOfCombat && !self.combat_followed_by_main)
        {
            if let Some((phase, step)) = self.extra_main_resume {
                return (phase as usize, step as usize);
            }
        }
        match ended {
            StepKind::Upkeep if self.additional_upkeep_steps > 0 => (phase, step),
            StepKind::End if self.additional_end_steps > 0 => (phase, step),
            _ => position_after(phase, step),
        }
    }

    fn advance_step_position(&mut self) {
        self.reset_step();
        let from = self.exit_position();
        let ended = PHASE_STEPS[from.0][from.1];
        let next = self.next_step_position();
        let started = PHASE_STEPS[next.0][next.1];
        if started == StepKind::Upkeep && ended != StepKind::Untap {
            self.in_additional_upkeep = true;
            if ended == StepKind::Upkeep {
                self.additional_upkeep_steps -= 1;
            } else {
                self.upkeep_only_after = Some(self.phase_in_sequence());
                if let Some(AdditionalPhase::UpkeepOnly { upkeep_only }) =
                    self.additional_phases.make_mut().last_mut()
                {
                    *upkeep_only -= 1;
                    if *upkeep_only == 0 {
                        self.additional_phases.pop();
                    }
                }
            }
            (self.current_phase, self.current_step) = next;
            return;
        }
        self.upkeep_only_after = None;
        self.in_additional_upkeep = false;
        (self.current_phase, self.current_step) = next;
        if self.combat_after(ended) {
            if matches!(ended, StepKind::Main | StepKind::PostcombatMain) {
                let resume = position_after(from.0, from.1);
                self.extra_main_resume
                    .get_or_insert((resume.0 as u8, resume.1 as u8));
            }
            if let Some(AdditionalPhase::Combat(combat)) = self.additional_phases.pop() {
                self.combat_followed_by_main |= combat.followed_by_main;
                self.combat_attackers = combat.attackers.map(Box::new);
            }
        } else if matches!(
            ended,
            StepKind::Main | StepKind::PostcombatMain | StepKind::EndOfCombat
        ) {
            if !self.combat_followed_by_main {
                self.extra_main_resume = None;
            }
            self.combat_followed_by_main = false;
            self.combat_attackers = None;
        } else if ended == StepKind::End && started == StepKind::End {
            self.additional_end_steps -= 1;
        }
        if matches!(
            started,
            StepKind::BeginningOfCombat | StepKind::PostcombatMain
        ) {
            self.phase_segments_completed[self.active_player.0] += 1;
        }
        if started != StepKind::Untap {
            return;
        }
        self.clear_additional_phases();
        self.turn_number += 1;
        for completed in &mut self.phase_segments_completed {
            *completed += 1;
        }
        // CR 305.2 — The land-play allowance resets each new turn.
        self.lands_played = 0;
        // Turn-scoped counters reset with the turn.

        self.damage_pairs.0.clear();
        self.damage_controllers = None;
        self.combat_hit_sources.clear();
        self.damage_dealt_this_turn = None;
        self.damage_received_this_turn = None;
        self.attacks_this_turn.clear();
        self.crewed_this_turn.clear();
        self.saddled_this_turn.clear();
        self.counters_put_this_turn.clear();
        self.targeted_this_turn.clear();
        let mut history = std::mem::take(&mut self.history);
        // Only the current turn reads the main-phase count. Keep it out of
        // completed-turn history so it does not change later replay digests.
        history[self.active_player.0].postcombat_mains = 0;
        self.graveyard_arrivals.clear();
        self.drawn_this_turn.clear();
        self.entered_this_turn.clear();
        self.entered_characteristics = None;
        self.died_this_turn = None;
        let active_player = self.active_player;
        let casts = self.casts_mut();
        for seat in 0..2 {
            casts.cast_in_earlier_turn[seat] |=
                !casts.this_turn[seat].is_empty() || casts.unidentified[seat] > 0;
        }
        let previous = CompletedTurn {
            active_player,
            casts: std::mem::take(&mut casts.this_turn),
            unidentified: std::mem::take(&mut casts.unidentified),
            history,
        };
        casts.previous = Some(Arc::new(previous));
        self.ability_resolutions_this_turn.clear();
        self.ability_uses_this_turn.clear();
        self.turns_completed[self.active_player.0] += 1;
        self.active_player = self.commit_next_turn();
    }

    /// CR 500.7. Keep the proposal on the schedule through replacement choices.
    pub(super) fn peek_next_turn(&self) -> NextTurn {
        match self.extra_turns.last() {
            Some(turn) => NextTurn {
                player: turn.player,
                extra: true,
            },
            None => NextTurn {
                player: self
                    .resume_with
                    .unwrap_or(PlayerId(1 - self.active_player.0)),
                extra: false,
            },
        }
    }

    /// CR 614.10a. Only an ordinary turn advances the normal rotation.
    pub(super) fn skip_next_turn(&mut self) -> NextTurn {
        let next = self.peek_next_turn();
        if next.extra {
            self.extra_turns.pop();
        } else {
            self.resume_with = Some(PlayerId(1 - next.player.0));
        }
        next
    }

    fn commit_next_turn(&mut self) -> PlayerId {
        let next = self.peek_next_turn();
        if let Some(turn) = self.extra_turns.pop() {
            self.resume_with
                .get_or_insert(PlayerId(1 - self.active_player.0));
            let begun = &mut self.extra_turns_begun[next.player.0];
            *begun = begun.saturating_add(1);
            if !turn.during.is_empty() {
                self.beginning = Some(Box::new(turn));
            }
        } else {
            self.resume_with = None;
        }
        next.player
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NextTurn {
    pub player: PlayerId,
    pub extra: bool,
}

impl NextTurn {
    pub(super) fn skipped_by(self, you: PlayerId, effect: &ReplacementEffect) -> bool {
        matches!(effect, ReplacementEffect::Skip { who, what, .. }
            if who.includes(you, self.player)
                && (*what == Skipped::Turn || self.extra && *what == Skipped::ExtraTurn))
    }
}

#[cfg(test)]
mod schedule_tests {
    use super::*;
    use crate::state::{
        card::CardType,
        zone::{ZoneManager, ZoneType},
    };

    #[test]
    fn damage_dealt_hash_preserves_source_generation_only_when_recorded() {
        use crate::{flow::game::Game, state::player::PlayerConfig};

        let players = ["A", "B"]
            .map(|name| PlayerConfig::new(name, [("Island".into(), 20)].into()))
            .to_vec();
        let game = Game::new(players, 19, false);
        let controller = PlayerId(0);
        let first = game.state.zones.zone_objects(ZoneType::Library, controller)[0];
        let next = ZoneManager::successor_id(first).unwrap();
        let with_damage = |source| {
            let mut fork = game.fork_unobserved();
            fork.state.record_damage_dealt_log(RecordedDamageDealt {
                controller,
                combat: false,
                amount: 1,
                colors: 0,
                source,
            });
            fork
        };
        assert_ne!(
            with_damage(Some(first)).state.deterministic_hash(),
            with_damage(Some(next)).state.deterministic_hash()
        );
        let totals = with_damage(None).state.deterministic_hash_value();
        let record = totals["turn"]["damage_dealt_this_turn"][0]
            .as_object()
            .unwrap();
        assert!(!record.contains_key("source"));
    }

    /// CR 120.2: one source dealing damage repeatedly is one source, per controller.
    #[test]
    fn damage_sources_count_each_object_once() {
        let mut turn = TurnState::new(PlayerId(0));
        let mut zones = ZoneManager::default();
        let [a, b, c] = [(); 3].map(|_| zones.allocate());
        for (seat, source) in [(0, a), (0, a), (0, b), (1, a), (1, c)] {
            turn.push_damage_dealt(RecordedDamageDealt {
                controller: PlayerId(seat),
                combat: false,
                amount: 1,
                colors: 0,
                source: Some(source),
            });
        }
        assert_eq!(turn.damage_sources(&[PlayerId(0)]), 2);
        assert_eq!(turn.damage_sources(&[PlayerId(0), PlayerId(1)]), 3);
    }

    #[test]
    fn damage_dealt_totals_group_by_player_combat_and_color_mask() {
        let mut turn = TurnState::new(PlayerId(0));
        let source = ZoneManager::default().allocate();
        for (seat, combat, colors, amount) in [
            (0, true, 31, 2),
            (0, false, 9, 4),
            (1, false, 9, 8),
            (0, false, 0, 1),
            (0, true, 0, 3),
            (0, false, 9, 5),
        ] {
            turn.push_damage_dealt(RecordedDamageDealt {
                controller: PlayerId(seat),
                combat,
                colors,
                amount,
                source: Some(source),
            });
        }
        assert_eq!(
            turn.damage_totals(PlayerId(0)).collect::<Vec<_>>(),
            [(false, 0, 1), (false, 9, 9), (true, 0, 3), (true, 31, 2)]
        );
    }

    #[test]
    fn graveyard_arrival_tracks_each_origin_until_untap() {
        let mut zones = ZoneManager::default();
        let absent = zones.allocate();
        let mut turn = TurnState::new(PlayerId(0));
        let arrivals = [
            (ZoneType::Library, false, GraveyardArrival::Other),
            (ZoneType::Battlefield, false, GraveyardArrival::Battlefield),
            (ZoneType::Hand, true, GraveyardArrival::Discarded),
        ]
        .map(|(from, discarded, expected)| {
            let object = zones.allocate();
            turn.record_graveyard_arrival(
                object,
                GraveyardArrival::from_move(Some(from), discarded),
            );
            (object, expected)
        });
        turn.advance_step();
        assert_eq!(turn.graveyard_arrival(absent), None);
        for (object, origin) in arrivals {
            assert_eq!(turn.graveyard_arrival(object), Some(origin));
        }
        finish_turn(&mut turn);
        assert!(turn.graveyard_arrivals.is_empty());
    }

    /// CR 500.7, 614.10a: an extra turn counts as begun only when it is
    /// taken, not while it waits or when a skip spends it.
    #[test]
    fn extra_turns_begun_counts_only_turns_that_begin() {
        let mut turn = TurnState::new(PlayerId(0));
        turn.extra_turns.push(ExtraTurn::plain(PlayerId(0)));
        assert_eq!(turn.extra_turns_begun, [0, 0]);
        assert_eq!(turn.commit_next_turn(), PlayerId(0));
        assert_eq!(turn.extra_turns_begun, [1, 0]);

        let mut turn = TurnState::new(PlayerId(0));
        turn.extra_turns.push(ExtraTurn::plain(PlayerId(1)));
        turn.skip_next_turn();
        assert_eq!(turn.extra_turns_begun, [0, 0]);
    }

    #[test]
    fn only_pending_controls_serialize_the_promised_turn() {
        let mut turn = TurnState::new(PlayerId(1));
        turn.player_controls.push(PlayerControl {
            player: PlayerId(1),
            controller: PlayerId(0),
            duration: PlayerControlDuration::NextTurn,
            active: false,
            extra_turn_after: true,
        });
        let serialized = |turn: &TurnState| serde_json::to_value(&turn.player_controls[0]).unwrap();
        assert_eq!(serialized(&turn)["extra_turn_after"], true);

        turn.start_control_interval();
        assert!(turn.player_controls[0].active);
        assert!(serialized(&turn).get("extra_turn_after").is_none());
        assert_eq!(turn.extra_turns.len(), 1);
    }

    #[test]
    fn skipped_turns_preserve_resume_and_only_taken_turns_run_their_program() {
        let mut turn = TurnState::new(PlayerId(0));
        let mut scheduled = ExtraTurn::plain(PlayerId(1));
        scheduled.during.push(Effect::mill(1));
        turn.extra_turns.push(scheduled);
        turn.extra_turns.push(ExtraTurn::plain(PlayerId(0)));
        finish_turn(&mut turn);
        assert_eq!(turn.resume_with, Some(PlayerId(1)));
        let proposed = turn.peek_next_turn();
        assert_eq!(
            proposed,
            NextTurn {
                player: PlayerId(1),
                extra: true
            }
        );
        assert_eq!(turn.skip_next_turn(), proposed);
        assert_eq!(turn.resume_with, Some(PlayerId(1)));
        for player in [PlayerId(1), PlayerId(0), PlayerId(1)] {
            assert_eq!(
                turn.skip_next_turn(),
                NextTurn {
                    player,
                    extra: false
                }
            );
        }
        assert_eq!(turn.turn_number, 2);
        assert_eq!(turn.turns_completed, [1, 0]);
        finish_turn(&mut turn);
        assert_eq!(turn.turn_number, 3);
        assert_eq!(turn.active_player, PlayerId(0));
        assert_eq!(turn.extra_turns_begun, [1, 0]);
        assert!(turn.beginning.is_none());
        assert_eq!(turn.resume_with, None);
        finish_turn(&mut turn);
        assert_eq!(turn.active_player, PlayerId(1));
    }

    #[test]
    fn own_turn_clock_counts_extra_turns_and_the_resumed_turn() {
        let mut turn = TurnState::new(PlayerId(1));
        assert_eq!([turn.own_turn_round(0), turn.own_turn_round(1)], [0, 1]);
        turn.extra_turns.push(ExtraTurn::plain(PlayerId(1)));
        for expected in [[0, 2], [1, 2], [1, 3]] {
            finish_turn(&mut turn);
            assert_eq!([turn.own_turn_round(0), turn.own_turn_round(1)], expected);
        }
    }

    #[test]
    fn previous_active_seat_tracks_the_turn_taken() {
        let mut turn = TurnState::new(PlayerId(0));
        assert_eq!(turn.last_turn_player(), None);
        turn.extra_turns.push(ExtraTurn::plain(PlayerId(0)));
        for (previous, current) in [(0, 0), (0, 1), (1, 0)] {
            turn.current_phase = PHASE_STEPS.len() - 1;
            turn.current_step = PHASE_STEPS[turn.current_phase].len() - 1;
            turn.advance_step();
            assert_eq!(turn.last_turn_player(), Some(PlayerId(previous)));
            assert_eq!(turn.active_player, PlayerId(current));
            assert!(no_casts(&turn.casts.previous.as_ref().unwrap().casts));
        }
    }

    #[test]
    fn phase_segment_clock_counts_extra_turns_and_combats() {
        let mut turn = TurnState::new(PlayerId(0));
        let start = turn.phase_segments_completed;
        turn.extra_turns.push(ExtraTurn::plain(PlayerId(0)));
        turn.push_additional_combat(AdditionalCombat {
            attackers: None,
            followed_by_main: false,
            after_main: false,
        });
        finish_turn(&mut turn);
        assert_eq!(turn.active_player, PlayerId(0));
        assert_eq!(turn.phase_segments_completed, [start[0] + 4, start[1] + 1],);
        finish_turn(&mut turn);
        assert_eq!(turn.active_player, PlayerId(1));
        assert_eq!(turn.phase_segments_completed, [start[0] + 7, start[1] + 2],);
        finish_turn(&mut turn);
        assert_eq!(turn.phase_segments_completed, [start[0] + 8, start[1] + 5],);
    }

    #[test]
    fn phase_segment_clock_counts_cleanup_jump_once() {
        for (phase, jump) in [
            (PhaseKind::PrecombatMain, 1),
            (PhaseKind::Combat, 1),
            (PhaseKind::PostcombatMain, 0),
            (PhaseKind::Ending, 0),
        ] {
            let mut turn = TurnState::new(PlayerId(1));
            while turn.current_phase_kind() != phase {
                turn.advance_step();
            }
            let start = turn.phase_segments_completed;
            turn.start_cleanup();
            assert_eq!(turn.phase_segments_completed, [start[0], start[1] + jump]);
            turn.start_cleanup();
            assert_eq!(turn.phase_segments_completed, [start[0], start[1] + jump]);
            finish_turn(&mut turn);
            assert_eq!(
                turn.phase_segments_completed,
                [start[0] + 1, start[1] + jump + 1],
            );
        }
    }

    #[test]
    fn public_schedule_preserves_opposite_queues_and_normal_resume() {
        let mut turn = TurnState::new(PlayerId(0));
        turn.extra_turns = [ExtraTurn::plain(PlayerId(0)), ExtraTurn::plain(PlayerId(1))]
            .into_iter()
            .collect();
        assert_eq!(turn.schedule_with_actions(vec![]).extra_turns, vec![1, 0]);
        turn.extra_turns.make_mut().reverse();
        assert_eq!(turn.schedule_with_actions(vec![]).extra_turns, vec![0, 1]);
        assert_eq!(turn.commit_next_turn(), PlayerId(0));
        let schedule = turn.schedule_with_actions(vec![]);
        assert_eq!(schedule.extra_turns, vec![1]);
        assert_eq!(schedule.resume_with, Some(1));
        assert_eq!(turn.commit_next_turn(), PlayerId(1));
        assert!(turn.schedule_with_actions(vec![]).extra_turns.is_empty());
        assert_eq!(turn.schedule_with_actions(vec![]).resume_with, Some(1));
        assert_eq!(turn.commit_next_turn(), PlayerId(1));
        assert_eq!(turn.schedule_with_actions(vec![]).resume_with, None);
    }

    #[test]
    fn public_schedule_keeps_current_restriction_then_clears_it_for_unrestricted_combat() {
        let mut turn = TurnState::new(PlayerId(0));
        turn.current_phase = PhaseKind::Combat as usize;
        turn.current_step = 4; // End of combat.
        for combat in [
            AdditionalCombat {
                attackers: None,
                followed_by_main: false,
                after_main: false,
            },
            AdditionalCombat {
                attackers: Some(CardPredicate::card_type(CardType::Land)),
                followed_by_main: false,
                after_main: false,
            },
        ] {
            turn.push_additional_combat(combat);
        }
        let schedule = turn.schedule_with_actions(vec![]);
        assert_eq!(
            schedule.additional_combats[0].attackers.as_deref(),
            Some("land creatures")
        );
        assert!(schedule.additional_combats[1].attackers.is_none());
        turn.advance_step();
        assert_eq!(
            turn.schedule_with_actions(vec![])
                .current_combat
                .unwrap()
                .attackers
                .as_deref(),
            Some("land creatures")
        );
        turn.current_step = 4;
        turn.advance_step();
        let schedule = turn.schedule_with_actions(vec![]);
        assert!(schedule.additional_combats.is_empty());
        assert!(schedule.current_combat.unwrap().attackers.is_none());
        turn.current_step = 4;
        turn.advance_step();
        assert!(turn.schedule_with_actions(vec![]).current_combat.is_none());
    }

    #[test]
    fn additional_end_steps_repeat_the_end_step_and_cleanup_discards_them() {
        let mut turn = TurnState::new(PlayerId(0));
        while turn.current_step_kind() != StepKind::End {
            turn.advance_step();
        }
        turn.additional_end_steps = 2;
        for left in [1, 0] {
            turn.advance_step();
            assert_eq!(turn.current_step_kind(), StepKind::End);
            assert_eq!(turn.additional_end_steps, left);
        }
        turn.advance_step();
        assert_eq!(turn.current_step_kind(), StepKind::Cleanup);

        let mut turn = TurnState::new(PlayerId(0));
        while turn.current_step_kind() != StepKind::End {
            turn.advance_step();
        }
        turn.additional_end_steps = 1;
        turn.start_cleanup();
        assert_eq!(turn.additional_end_steps, 0);
        turn.advance_step();
        assert_eq!(turn.current_step_kind(), StepKind::Untap);
    }

    #[test]
    fn additional_upkeep_steps_repeat_only_the_upkeep() {
        use StepKind::*;
        let mut turn = TurnState::new(PlayerId(0));
        turn.advance_step();
        assert!(turn.first_of_turn(TurnOccurrence::Upkeep));
        *turn.additional_steps_mut(AdditionalStep::Upkeep) = 2;
        for left in [1, 0] {
            turn.advance_step();
            assert_eq!(turn.current_step_kind(), Upkeep);
            assert_eq!(turn.additional_upkeep_steps, left);
            assert!(!turn.first_of_turn(TurnOccurrence::Upkeep));
        }
        turn.advance_step();
        assert_eq!(turn.current_step_kind(), Draw);
        assert!(!turn.in_additional_upkeep);
    }

    #[test]
    fn upkeep_only_phases_resume_the_phase_sequence() {
        use StepKind::*;
        for (ended, next) in [
            (Draw, Main),
            (Main, BeginningOfCombat),
            (EndOfCombat, PostcombatMain),
            (PostcombatMain, End),
        ] {
            let mut turn = TurnState::new(PlayerId(0));
            while turn.current_step_kind() != ended {
                turn.advance_step();
            }
            let phase = turn.current_phase_kind();
            let segments = turn.phase_segments_completed;
            turn.push_additional_upkeep_phases(2);
            turn.advance_step();
            // A same-phase repeat takes precedence over the pending phase.
            turn.additional_upkeep_steps = 1;
            for (pending, phases) in [(2, 1), (1, 1), (0, 0)] {
                assert_eq!(turn.current_phase_kind(), PhaseKind::Beginning);
                assert_eq!(turn.current_step_kind(), Upkeep);
                assert_eq!(turn.phase_in_sequence(), phase);
                assert_eq!(turn.phase_segments_completed, segments);
                assert!(!turn.can_cast_sorceries());
                assert!(!turn.first_of_turn(TurnOccurrence::Upkeep));
                assert_eq!(turn.before_attackers_declared(), phase < PhaseKind::Combat);
                assert_eq!(turn.before_combat_damage_step(), phase < PhaseKind::Combat);
                assert_eq!(
                    turn.schedule_with_actions(vec![]).additional_upkeep_steps,
                    pending
                );
                assert_eq!(turn.additional_phases.len(), phases);
                turn.advance_step();
            }
            assert_eq!(turn.current_step_kind(), next);
            assert_eq!(turn.upkeep_only_after, None);
            assert!(!turn.in_additional_upkeep);
        }
    }

    #[test]
    fn upkeep_only_phases_share_combat_order_and_preserve_owed_mains() {
        use StepKind::*;
        for (followed_by_main, combat_first, expected) in [
            (true, true, "CUUMCME"),
            (true, false, "UUCMCME"),
            (false, true, "CUUCME"),
            (false, false, "UUCCME"),
        ] {
            let mut turn = TurnState::new(PlayerId(0));
            while turn.current_step_kind() != Main {
                turn.advance_step();
            }
            turn.push_additional_combat(AdditionalCombat {
                attackers: None,
                followed_by_main,
                after_main: !followed_by_main,
            });
            while turn.current_step_kind() != CombatDamage {
                turn.advance_step();
            }
            let combat = AdditionalCombat {
                attackers: None,
                followed_by_main: false,
                after_main: false,
            };
            if combat_first {
                turn.push_additional_upkeep_phases(2);
                turn.push_additional_combat(combat);
            } else {
                turn.push_additional_combat(combat);
                turn.push_additional_upkeep_phases(2);
            }
            let mut seen = String::new();
            for _ in 0..24 {
                turn.advance_step();
                match turn.current_step_kind() {
                    Upkeep => seen.push('U'),
                    BeginningOfCombat => seen.push('C'),
                    PostcombatMain => seen.push('M'),
                    End => {
                        seen.push('E');
                        break;
                    }
                    Untap | Draw => panic!("unexpected beginning step"),
                    _ => {}
                }
            }
            assert_eq!(seen, expected);
            assert!(turn.extra_main_resume.is_none());
        }
    }

    #[test]
    fn upkeep_only_runs_coalesce_and_end_the_turn_discards_the_schedule() {
        let mut turn = TurnState::new(PlayerId(0));
        turn.current_phase = PhaseKind::PostcombatMain as usize;
        turn.push_additional_upkeep_phases(0);
        assert!(turn.additional_phases.is_empty());
        turn.push_additional_upkeep_phases(u32::MAX);
        turn.push_additional_upkeep_phases(1);
        assert_eq!(turn.additional_phases.len(), 1);
        assert_eq!(turn.total_additional_upkeep_steps(), u32::MAX);
        turn.advance_step();
        let segments = turn.phase_segments_completed;
        turn.start_cleanup();
        assert_eq!(turn.phase_segments_completed, segments);
        assert_eq!(turn.current_step_kind(), StepKind::Cleanup);
        assert!(turn.additional_phases.is_empty());
        assert!(!turn.in_additional_upkeep);
        assert_eq!(turn.upkeep_only_after, None);
    }

    #[test]
    fn additional_combat_and_main_follow_the_main_phase_then_resume() {
        use StepKind::*;
        let steps = |turn: &mut TurnState| {
            let mut seen = vec![turn.current_step_kind()];
            while turn.current_step_kind() != Cleanup {
                turn.advance_step();
                seen.push(turn.current_step_kind());
            }
            seen
        };
        // Cast in the precombat main phase: extra combat and main come first.
        let mut turn = TurnState::new(PlayerId(0));
        while turn.current_step_kind() != Main {
            turn.advance_step();
        }
        turn.push_additional_combat(AdditionalCombat {
            attackers: None,
            followed_by_main: true,
            after_main: false,
        });
        assert_eq!(
            steps(&mut turn),
            vec![
                Main,
                BeginningOfCombat,
                DeclareAttackers,
                DeclareBlockers,
                CombatDamage,
                EndOfCombat,
                PostcombatMain,
                BeginningOfCombat,
                DeclareAttackers,
                DeclareBlockers,
                CombatDamage,
                EndOfCombat,
                PostcombatMain,
                End,
                Cleanup
            ]
        );
        // Cast in the postcombat main phase: the turn then resumes at its end.
        let mut turn = TurnState::new(PlayerId(0));
        while turn.current_step_kind() != PostcombatMain {
            turn.advance_step();
        }
        turn.push_additional_combat(AdditionalCombat {
            attackers: None,
            followed_by_main: true,
            after_main: false,
        });
        assert_eq!(
            steps(&mut turn),
            vec![
                PostcombatMain,
                BeginningOfCombat,
                DeclareAttackers,
                DeclareBlockers,
                CombatDamage,
                EndOfCombat,
                PostcombatMain,
                End,
                Cleanup
            ]
        );
        assert!(turn.extra_main_resume.is_none() && !turn.combat_followed_by_main);
    }

    /// Full Throttle's combats and a combat/main pair added in the same main
    /// phase run newest first, and no main is invented between consecutive
    /// combats (CR 500.8).
    #[test]
    fn consecutive_combats_interleave_with_a_combat_and_main_pair() {
        use StepKind::*;
        let combat = |followed_by_main: bool| AdditionalCombat {
            attackers: None,
            followed_by_main,
            after_main: !followed_by_main,
        };
        for (cast_order, expected) in [
            // The pair was added last, so it happens first.
            ([false, false, true], "MCMCCCME"),
            // The pair was added first, so it follows the two combats.
            ([true, false, false], "MCCCMCME"),
        ] {
            let mut turn = TurnState::new(PlayerId(0));
            while turn.current_step_kind() != Main {
                turn.advance_step();
            }
            for combat in cast_order.map(combat) {
                turn.push_additional_combat(combat);
            }
            let mut seen = String::new();
            loop {
                match turn.current_step_kind() {
                    Main | PostcombatMain => seen.push('M'),
                    BeginningOfCombat => seen.push('C'),
                    End => break,
                    _ => {}
                }
                turn.advance_step();
            }
            seen.push('E');
            assert_eq!(seen, expected);
        }
    }

    #[test]
    fn stacked_followed_by_main_combats_each_get_their_main() {
        use StepKind::*;
        let mut turn = TurnState::new(PlayerId(0));
        while turn.current_step_kind() != Main {
            turn.advance_step();
        }
        for _ in 0..2 {
            turn.push_additional_combat(AdditionalCombat {
                attackers: None,
                followed_by_main: true,
                after_main: false,
            });
        }
        let mut seen = vec![turn.current_step_kind()];
        while turn.current_step_kind() != End {
            turn.advance_step();
            seen.push(turn.current_step_kind());
        }
        assert_eq!(seen.iter().filter(|k| **k == PostcombatMain).count(), 3);
        assert_eq!(seen.iter().filter(|k| **k == BeginningOfCombat).count(), 3);
    }

    #[test]
    fn combat_added_during_a_followed_by_main_combat_runs_before_that_main() {
        use StepKind::*;
        let mut turn = TurnState::new(PlayerId(0));
        while turn.current_step_kind() != Main {
            turn.advance_step();
        }
        turn.push_additional_combat(AdditionalCombat {
            attackers: None,
            followed_by_main: true,
            after_main: false,
        });
        let mut seen = vec![turn.current_step_kind()];
        for _ in 0..4 {
            turn.advance_step();
            seen.push(turn.current_step_kind());
        }
        // Added while the anchored combat is under way.
        turn.push_additional_combat(AdditionalCombat {
            attackers: None,
            followed_by_main: false,
            after_main: false,
        });
        while turn.current_step_kind() != End {
            turn.advance_step();
            seen.push(turn.current_step_kind());
        }
        assert_eq!(
            seen,
            vec![
                Main,
                BeginningOfCombat,
                DeclareAttackers,
                DeclareBlockers,
                CombatDamage,
                EndOfCombat,
                BeginningOfCombat,
                DeclareAttackers,
                DeclareBlockers,
                CombatDamage,
                EndOfCombat,
                PostcombatMain,
                BeginningOfCombat,
                DeclareAttackers,
                DeclareBlockers,
                CombatDamage,
                EndOfCombat,
                PostcombatMain,
                End
            ]
        );
    }

    #[test]
    fn public_schedule_shows_the_extra_main_after_combat() {
        let mut turn = TurnState::new(PlayerId(0));
        turn.push_additional_combat(AdditionalCombat {
            attackers: None,
            followed_by_main: true,
            after_main: false,
        });
        assert!(turn.schedule_with_actions(vec![]).additional_combats[0].followed_by_main);
        while turn.current_phase_kind() != PhaseKind::Combat {
            turn.advance_step();
        }
        assert!(
            turn.schedule_with_actions(vec![])
                .current_combat
                .unwrap()
                .followed_by_main
        );
    }

    fn finish_turn(turn: &mut TurnState) {
        let number = turn.turn_number;
        while turn.turn_number == number {
            turn.advance_step();
        }
    }

    /// "Last turn" is the immediately preceding turn, an extra turn included,
    /// and a turn two turns back reads nothing.
    #[test]
    fn last_turn_history_is_the_immediately_preceding_turn_across_an_extra_turn() {
        let mut turn = TurnState::new(PlayerId(0));
        turn.history[1].noncombat_damage_taken = 3;
        turn.history[0].cards_discarded = 2;
        turn.extra_turns.push(ExtraTurn::plain(PlayerId(0)));

        finish_turn(&mut turn);
        assert_eq!(turn.active_player, PlayerId(0), "extra turn");
        assert_eq!(turn.noncombat_damage_taken_last_turn(PlayerId(1)), 3);
        let last = turn.histories(HistoryTurn::LastTurn).unwrap();
        assert_eq!(last[0].cards_discarded, 2);
        assert_eq!(turn.history, [PlayerTurnHistory::default(); 2]);

        finish_turn(&mut turn);
        assert_eq!(turn.active_player, PlayerId(1));
        assert_eq!(turn.noncombat_damage_taken_last_turn(PlayerId(1)), 0);
        assert_eq!(
            turn.histories(HistoryTurn::LastTurn),
            Some(&[PlayerTurnHistory::default(); 2])
        );
    }
}

/// `PlayerTurnHistory` counters are `u16`; a long loop pins them at the
/// maximum instead of wrapping to zero.
pub(crate) fn saturating_bump(counter: &mut u16, by: u16) {
    *counter = counter.saturating_add(by);
}

#[cfg(test)]
mod saturating_bump_tests {
    use super::saturating_bump;

    #[test]
    fn counter_at_max_stays_there() {
        let mut counter = u16::MAX - 1;
        saturating_bump(&mut counter, 1);
        assert_eq!(counter, u16::MAX);
        saturating_bump(&mut counter, 1);
        assert_eq!(counter, u16::MAX);
    }
}
