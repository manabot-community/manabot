//! Turn history and spell payment facts that can affect rules in this match.

use crate::{
    cards::content_pack::default_content_pack,
    flow::{statics::Characteristics, turn::TurnState},
    state::{
        ability::{HistoryTurn, KeywordAction, TurnCount},
        game_object::ObjectId,
        permanent::PermanentHistoryFlag,
        predicate::{CardPredicate, GraveyardArrival},
    },
};

macro_rules! player_history_facts {
    ($($fact:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug)]
        pub(crate) enum PlayerHistoryFact {
            $($fact),+
        }

        impl PlayerHistoryFact {
            pub(crate) const ALL: &'static [Self] = &[$(Self::$fact),+];
        }
    };
}

player_history_facts! {
    Attacked,
    PermanentsSacrificed,
    LandEntered,
    CardsDrawn,
    Bent,
    LifeLost,
    LifeGains,
    ManaSpentCasting,
    LifeGained,
    CreaturesDied,
    NontokenCreaturesDied,
    PermanentsLeft,
    NonlandPermanentsLeft,
    Warped,
    LoyaltyActivations,
    ExhaustActivations,
    CardsDiscarded,
    CardsFromLibraryToGraveyard,
    Scried,
    Surveilled,
    SearchedLibrary,
    NoncombatDamageTaken,
    Proliferated,
    PlusOneCountersPutOnCreatures,
    CountersPutOnCreatures,
    CombatDamageTaken,
    EquipActivations,
    MaxAttackBatchPower,
    CombatPhases,
    EndSteps,
    PostcombatMains,
    FlippedCoin,
    SpellsCast,
    SpellsCastFromHand,
    PlaysOutsideHand,
    PlaysFromExile,
    CardsLeftGraveyard,
    CardsPutIntoExile,
    TokensCreated,
    DilemmasFaced,
    PermanentsReturnedToHand,
    CreaturesLeft,
    CreaturesExiled,
    FoodsSacrificed,
    ArtifactsSacrificed,
    Descended,
    FaceDownPermanentsEntered,
    PermanentsTurnedFaceUp,
    ArtifactsDied,
    CreatureCardsPutIntoGraveyard,
    CrimesCommitted,
    AttackedPlayerOrPlaneswalker,
}

impl PlayerHistoryFact {
    pub(crate) const fn offset(turn: HistoryTurn) -> u32 {
        match turn {
            HistoryTurn::ThisTurn => HistoryMask::OBJECT_COUNT as u32,
            HistoryTurn::LastTurn => HistoryMask::OBJECT_COUNT as u32 + Self::ALL.len() as u32,
        }
    }

    pub(crate) const fn bit(self, turn: HistoryTurn) -> HistoryMask {
        HistoryMask::from_bit((Self::offset(turn) + self as u32) as usize)
    }

    #[cfg(any(feature = "python", test))]
    const fn turn_mask(turn: HistoryTurn) -> HistoryMask {
        let mut mask = HistoryMask::EMPTY;
        let mut fact = 0;
        while fact < Self::ALL.len() {
            mask = mask.union(HistoryMask::from_bit(Self::offset(turn) as usize + fact));
            fact += 1;
        }
        mask
    }

    #[cfg(test)]
    pub(crate) fn reader(self, turn: HistoryTurn) -> HistoryMask {
        self.bit(turn)
    }

    /// Facts a `TurnHistory` value of `count` reads on `turn`.
    pub(crate) fn count_reads(count: TurnCount, turn: HistoryTurn) -> HistoryMask {
        (match count {
            TurnCount::PermanentsSacrificed => Self::PermanentsSacrificed,
            TurnCount::CardsDrawn => Self::CardsDrawn,
            TurnCount::LifeLost => Self::LifeLost,
            TurnCount::LifeGained => Self::LifeGained,
            TurnCount::CreaturesDied => Self::CreaturesDied,
            TurnCount::NontokenCreaturesDied => Self::NontokenCreaturesDied,
            TurnCount::LoyaltyActivations => Self::LoyaltyActivations,
            TurnCount::CardsDiscarded => Self::CardsDiscarded,
            TurnCount::CardsFromLibraryToGraveyard => Self::CardsFromLibraryToGraveyard,
            TurnCount::NoncombatDamageTaken => Self::NoncombatDamageTaken,
            TurnCount::PlusOneCountersPutOnCreatures => Self::PlusOneCountersPutOnCreatures,
            TurnCount::CountersPutOnCreatures => Self::CountersPutOnCreatures,
            TurnCount::CombatDamageTaken => Self::CombatDamageTaken,
            TurnCount::EquipActivations => Self::EquipActivations,
            TurnCount::SpellsCast => Self::SpellsCast,
            TurnCount::SpellsCastFromHand => Self::SpellsCastFromHand,
            TurnCount::PlaysOutsideHand => Self::PlaysOutsideHand,
            TurnCount::PlaysFromExile => Self::PlaysFromExile,
            TurnCount::CardsLeftGraveyard => Self::CardsLeftGraveyard,
            TurnCount::CardsPutIntoExile => Self::CardsPutIntoExile,
            TurnCount::TokensCreated => Self::TokensCreated,
            TurnCount::DilemmasFaced => Self::DilemmasFaced,
            TurnCount::PermanentsReturnedToHand => Self::PermanentsReturnedToHand,
            TurnCount::CreaturesLeft => Self::CreaturesLeft,
            TurnCount::CreaturesExiled => Self::CreaturesExiled,
            TurnCount::FoodsSacrificed => Self::FoodsSacrificed,
            TurnCount::ArtifactsSacrificed => Self::ArtifactsSacrificed,
            TurnCount::Descended => Self::Descended,
            TurnCount::FaceDownPermanentsEntered => Self::FaceDownPermanentsEntered,
            TurnCount::PermanentsTurnedFaceUp => Self::PermanentsTurnedFaceUp,
            TurnCount::ArtifactsDied => Self::ArtifactsDied,
            TurnCount::CreatureCardsPutIntoGraveyard => Self::CreatureCardsPutIntoGraveyard,
            TurnCount::CrimesCommitted => Self::CrimesCommitted,
            TurnCount::AttackedPlayerOrPlaneswalker => Self::AttackedPlayerOrPlaneswalker,
            TurnCount::DamageTaken => {
                return Self::CombatDamageTaken
                    .bit(turn)
                    .union(Self::NoncombatDamageTaken.bit(turn))
            }
        })
        .bit(turn)
    }

    pub(crate) fn performed_reads(actions: &[KeywordAction]) -> HistoryMask {
        actions
            .iter()
            .filter_map(|action| {
                Some(match action {
                    KeywordAction::Scry => Self::Scried,
                    KeywordAction::Surveil => Self::Surveilled,
                    KeywordAction::Search => Self::SearchedLibrary,
                    KeywordAction::Proliferate => Self::Proliferated,
                    KeywordAction::Discard => Self::CardsDiscarded,
                    KeywordAction::FaceDilemma => Self::DilemmasFaced,
                    KeywordAction::Waterbend
                    | KeywordAction::Earthbend
                    | KeywordAction::Firebend
                    | KeywordAction::Airbend => Self::Bent,
                    _ => return None,
                })
            })
            .fold(HistoryMask::EMPTY, |mask, fact| {
                mask.union(fact.bit(HistoryTurn::ThisTurn))
            })
    }
}

/// One committed turn-history write: the bit it changed in the `HistoryMask`
/// space, or every bit for an untyped write or a turn rollover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub(crate) struct HistoryWrite(u8);

impl HistoryWrite {
    pub(crate) const ALL: Self = Self(u8::MAX);

    /// The write of a single object fact such as `HistoryMask::ENTRY`.
    pub(crate) const fn object(fact: HistoryMask) -> Self {
        let mut word = 0;
        while word < WORDS {
            if fact.0[word] != 0 {
                assert!(
                    fact.0[word].is_power_of_two() && word == 0,
                    "one object fact"
                );
                return Self(fact.0[word].trailing_zeros() as u8);
            }
            word += 1;
        }
        panic!("empty history fact")
    }

    pub(crate) const fn player(fact: PlayerHistoryFact, turn: HistoryTurn) -> Self {
        Self((PlayerHistoryFact::offset(turn) + fact as u32) as u8)
    }

    pub(crate) fn reads(self) -> HistoryMask {
        if self == Self::ALL {
            HistoryMask::ALL
        } else {
            HistoryMask::from_bit(usize::from(self.0))
        }
    }
}

const _: () = assert!(BIT_COUNT < u8::MAX as usize);

const TURN_BIT: usize = HistoryMask::OBJECT_COUNT + 2 * PlayerHistoryFact::ALL.len();
const BIT_COUNT: usize = TURN_BIT + 1;
const WORDS: usize = if BIT_COUNT.div_ceil(64) > 3 {
    BIT_COUNT.div_ceil(64)
} else {
    3
};

/// Inline bitset over object and per-turn player history facts; grows with
/// the fact vocabulary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct HistoryMask([u64; WORDS]);

macro_rules! object_history_bits {
    ($($fact:ident = $bit:literal),+ $(,)?) => {
        impl HistoryMask {
            pub(crate) const OBJECT_COUNT: usize = [$($bit),+].len();
            $(pub(crate) const $fact: Self = Self::from_bit($bit);)+

            #[cfg(test)]
            pub(crate) const OBJECT_FACTS: &'static [(&str, Self)] =
                &[$((stringify!($fact), Self::$fact)),+];

            #[cfg(test)]
            pub(crate) const OBJECT_MASK: Self = Self::EMPTY$(.union(Self::$fact))+;
        }
    };
}

object_history_bits! {
    FIRST_TAP = 0,
    DAMAGE_TAKEN = 1,
    DAMAGE_DEALT = 2,
    COUNTERS_PUT = 3,
    ATTACKS = 4,
    ENTRY = 5,
    DAMAGE_PAIRS = 6,
    COMBAT_HITS = 7,
    CREWED = 8,
    GRAVEYARD_ARRIVAL = 9,
    SOURCE_COMBAT_DAMAGE = 10,
    SOURCE_COUNTERS_PUT = 11,
    ENTERED_PERMANENTS = 12,
    DISCARDED = 13,
    MANA_SPENT = 14,
    SOURCE_DAMAGE = 15,
    DRAWN = 16,
    MANA_SOURCES = 17,
    TARGETED_THIS_TURN = 18,
    GRAVEYARD_ORDER = 19,
    DAMAGE_CONTROLLERS = 20,
    DAMAGE_DEALT_LOG = 21,
    DAMAGE_RECEIVED_AMOUNT = 22,
    DIED_THIS_TURN = 23,
    DAMAGE_SOURCES = 24,
    SADDLED = 25,
}

impl HistoryMask {
    pub(crate) const EMPTY: Self = Self([0; WORDS]);
    pub(crate) const ALL: Self = Self([u64::MAX; WORDS]);
    // Choices and visible ranks must not depend on either hidden roster.
    pub(crate) fn closed(order: bool) -> Self {
        if !order || Self::graveyard_order_predicates().is_empty() {
            Self::ALL.without(Self::GRAVEYARD_ORDER)
        } else {
            Self::ALL
        }
    }

    /// Only rollover (or a conservative ALL write) changes the turn owner and counts.
    pub(crate) const TURN: Self = Self::from_bit(TURN_BIT);
    const SOURCE_FACTS: Self = Self::SOURCE_COMBAT_DAMAGE
        .union(Self::SOURCE_COUNTERS_PUT)
        .union(Self::SOURCE_DAMAGE);

    const fn from_bit(bit: usize) -> Self {
        let mut words = [0; WORDS];
        words[bit / 64] = 1 << (bit % 64);
        Self(words)
    }

    pub(crate) const fn union(mut self, other: Self) -> Self {
        let mut word = 0;
        while word < WORDS {
            self.0[word] |= other.0[word];
            word += 1;
        }
        self
    }

    const fn without(mut self, other: Self) -> Self {
        let mut word = 0;
        while word < WORDS {
            self.0[word] &= !other.0[word];
            word += 1;
        }
        self
    }

    /// Facts a committed life change writes (CR 119).
    pub(super) const LIFE_CHANGE: Self = PlayerHistoryFact::LifeLost
        .bit(HistoryTurn::ThisTurn)
        .union(PlayerHistoryFact::LifeGained.bit(HistoryTurn::ThisTurn))
        .union(PlayerHistoryFact::LifeGains.bit(HistoryTurn::ThisTurn));

    pub(crate) fn is_empty(self) -> bool {
        self == Self::EMPTY
    }

    /// Whether any fact in `facts` is read.
    #[inline]
    pub(crate) fn reads(self, facts: Self) -> bool {
        self.0
            .iter()
            .zip(facts.0)
            .any(|(own, fact)| own & fact != 0)
    }

    /// Roster-readable facts for an appearance: arrived, from battlefield, discarded.
    pub(crate) fn visible_arrival(self, turn: &TurnState, object: ObjectId) -> (bool, bool, bool) {
        let reads_arrival = self.reads(Self::GRAVEYARD_ARRIVAL);
        let reads_discard = self.reads(Self::DISCARDED);
        let origin = if reads_arrival || reads_discard {
            turn.graveyard_arrival(object)
        } else {
            None
        };
        (
            reads_arrival && origin.is_some(),
            reads_arrival && origin == Some(GraveyardArrival::Battlefield),
            reads_discard && origin == Some(GraveyardArrival::Discarded),
        )
    }

    pub(crate) fn reads_permanent(self, flag: PermanentHistoryFlag) -> bool {
        self.reads(match flag {
            PermanentHistoryFlag::TakenThisTurn => Self::DAMAGE_TAKEN,
            PermanentHistoryFlag::DealtCombat => Self::SOURCE_COMBAT_DAMAGE,
            PermanentHistoryFlag::DealtThisTurn => Self::DAMAGE_DEALT,
            PermanentHistoryFlag::TappedThisTurn => Self::FIRST_TAP,
            PermanentHistoryFlag::DealtDamage => Self::SOURCE_DAMAGE,
        })
    }

    #[cfg(any(feature = "python", test))]
    pub(crate) fn reads_player_history(self, turn: HistoryTurn) -> bool {
        self.reads(PlayerHistoryFact::turn_mask(turn))
    }

    #[cfg(any(feature = "python", test))]
    pub(crate) fn reads_player(self, fact: PlayerHistoryFact, turn: HistoryTurn) -> bool {
        self.reads(fact.bit(turn))
    }

    pub(crate) fn include(&mut self, reads: Self) {
        *self = self.union(reads);
    }

    /// Known definitions gate source-only reads on the effective ability.
    /// Unknown definitions keep the conservative pool gate.
    pub(super) fn for_pool(self) -> Self {
        if self == Self::ALL {
            self
        } else {
            self.without(Self::SOURCE_FACTS)
        }
    }

    pub(crate) fn card_name_reads_graveyard_order(name: &str) -> bool {
        default_content_pack()
            .definition_id(name)
            .is_some_and(|id| {
                default_content_pack()
                    .transitive_history(id)
                    .reads(Self::GRAVEYARD_ORDER)
            })
    }

    /// Only public cube pools opt closed matches into graveyard ordering; literal packs stay private.
    pub(crate) fn sealed_cube_reads_graveyard_order(
        packs: &crate::state::player::SealedPacks,
    ) -> bool {
        match packs {
            crate::state::player::SealedPacks::Cube { pool } => pool
                .iter()
                .any(|name| Self::card_name_reads_graveyard_order(name)),
            crate::state::player::SealedPacks::Packs { .. } => false,
        }
    }

    pub(super) fn graveyard_order_predicates() -> &'static [CardPredicate] {
        &default_content_pack().queries.graveyard_order
    }

    /// Every producer predicate a catalog rule can ask of the mana that paid
    /// for a spell (CR 601.2h). Producers that agree on all of them leave the
    /// same future, so a payment has no reason to tell them apart. A
    /// `TriggeringSpellManaFrom` reading `SourceRelation::This` only
    /// distinguishes its own live permanent, which `mana_sources_in_use()`
    /// already preserves while that permanent is on the battlefield.
    pub(super) fn mana_source_predicates() -> &'static [CardPredicate] {
        &default_content_pack().queries.mana_sources
    }

    pub(super) fn source_abilities(view: &Characteristics, possible: Self) -> Self {
        let mut facts = Self::EMPTY;
        if view
            .activated_abilities
            .iter()
            .any(|ability| ability.restrictions.power_up)
        {
            facts = facts.union(Self::ENTRY);
        }
        let mut triggers = possible.intersection(Self::DRAWN.union(Self::MANA_SOURCES));
        if possible.reads(Self::SOURCE_FACTS) {
            triggers.include(Self::SOURCE_FACTS);
        }
        if !triggers.is_empty() {
            for trigger in &view.triggered_abilities {
                facts.include(crate::compiler::history(&trigger.ability).intersection(triggers));
            }
        }
        if possible.reads(Self::SOURCE_FACTS) {
            for ability in &view.activated_abilities {
                facts = facts.union(
                    crate::compiler::history(&ability.ability).intersection(Self::SOURCE_FACTS),
                );
            }
        }
        facts
    }

    fn intersection(mut self, other: Self) -> Self {
        for (word, other) in self.0.iter_mut().zip(other.0) {
            *word &= other;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{
        ability::Condition,
        walk::{Visitor, Walk},
    };
    use std::any::Any;

    #[test]
    fn catalog_history_readers() {
        use HistoryTurn::{LastTurn, ThisTurn};
        use PlayerHistoryFact as Player;

        // A new reader variant needs a catalog witness for the fact it reads.
        let cases = [
            (HistoryMask::FIRST_TAP, "msh.captain_america_living_legend"),
            (HistoryMask::DAMAGE_TAKEN, "fin.qutrub_forayer"),
            (HistoryMask::DAMAGE_DEALT, "msh.red_guardian_super_soldier"),
            (
                HistoryMask::DAMAGE_DEALT_LOG,
                "lci.ojer_axonil_deepest_might",
            ),
            (HistoryMask::DAMAGE_SOURCES, "mkm.case_of_the_burning_masks"),
            (HistoryMask::COUNTERS_PUT, "msh.kid_loki"),
            (HistoryMask::COUNTERS_PUT, "tdm.stalwart_successor"),
            (HistoryMask::TARGETED_THIS_TURN, "blb.emberheart_challenger"),
            (HistoryMask::SOURCE_DAMAGE, "tdm.karakyk_guardian"),
            (HistoryMask::DRAWN, "leg.sylvan_library"),
            (HistoryMask::ATTACKS, "khm.varragoth_bloodsky_sire"),
            (HistoryMask::ENTRY, "fra.gallia_the_merrymaker"),
            (HistoryMask::DAMAGE_PAIRS, "dka.predator_ooze"),
            (HistoryMask::DAMAGE_CONTROLLERS, "neo.kumano_faces_kakkazan"),
            (HistoryMask::COMBAT_HITS, "fin.blitzball"),
            (HistoryMask::CREWED, "fin.balthier_and_fran"),
            (HistoryMask::SADDLED, "otj.giant_beaver"),
            (HistoryMask::SADDLED, "otj.calamity_galloping_inferno"),
            (HistoryMask::DAMAGE_RECEIVED_AMOUNT, "woe.tangled_colony"),
            (
                HistoryMask::GRAVEYARD_ARRIVAL,
                "msh.night_nurse_healer_of_heroes",
            ),
            (
                HistoryMask::SOURCE_COMBAT_DAMAGE,
                "fra.ruric_thar_magecrusher",
            ),
            (HistoryMask::SOURCE_COUNTERS_PUT, "sos.fractal_tender"),
            (
                HistoryMask::ENTERED_PERMANENTS,
                "msh.iron_man_master_of_machines",
            ),
            (HistoryMask::DIED_THIS_TURN, "dsk.undead_sprinter"),
            (HistoryMask::DISCARDED, "spm.spider_islanders"),
            (HistoryMask::DISCARDED, "spm.norman_osborn"),
            (HistoryMask::MANA_SPENT, "tle.toph_greatest_earthbender"),
            (HistoryMask::MANA_SPENT, "tle.uncle_s_musings"),
            (HistoryMask::MANA_SPENT, "fin.the_emperor_of_palamecia"),
            (HistoryMask::MANA_SPENT, "sos.magmablood_archaic"),
            (HistoryMask::MANA_SOURCES, "afr.devour_intellect"),
            (HistoryMask::MANA_SOURCES, "hob.smaug_wicked_worm"),
        ];
        let pack = default_content_pack();
        for (fact, key) in cases {
            let (id, definition) = pack
                .definition_entries()
                .find(|(_, row)| row.key == key)
                .unwrap_or_else(|| panic!("missing catalog witness {key}"));
            let reads = pack.transitive_history(id);
            assert_ne!(reads, HistoryMask::ALL, "{key} fell back to all reads");
            assert!(reads.reads(fact), "{key} is missing history bit {fact:?}");
            if matches!(fact, HistoryMask::MANA_SPENT | HistoryMask::MANA_SOURCES) {
                assert!(
                    crate::compiler::history(definition).reads(fact),
                    "{key}'s own rules should read {fact:?}"
                );
            }
        }
        let (smithy_id, _) = pack
            .definition_entries()
            .find(|(_, row)| row.key == "lci.thousand_moons_smithy")
            .expect("missing catalog witness lci.thousand_moons_smithy");
        assert!(
            pack.transitive_history(smithy_id)
                .reads(HistoryMask::MANA_SOURCES),
            "lci.thousand_moons_smithy should inherit MANA_SOURCES from Barracks of the Thousand"
        );
        let (_, barracks) = pack
            .back_face_row(smithy_id)
            .expect("missing Barracks of the Thousand back face");
        assert!(
            crate::compiler::history(barracks).reads(HistoryMask::MANA_SOURCES),
            "Barracks of the Thousand should read MANA_SOURCES"
        );
        for (id, definition) in pack.definition_entries() {
            if let Some(read) = pack.compiled(id, &definition.printed).unwrap().spent {
                let history = crate::compiler::history(definition);
                if read.colors || !read.sources {
                    assert!(
                        history.reads(HistoryMask::MANA_SPENT),
                        "{}'s payment receipt read is missing MANA_SPENT from HistoryMask",
                        definition.key
                    );
                }
                if read.sources {
                    assert!(
                        history.reads(HistoryMask::MANA_SOURCES),
                        "{}'s payment receipt read is missing MANA_SOURCES from HistoryMask",
                        definition.key
                    );
                }
            }
        }
        assert!(
            HistoryMask::mana_source_predicates()
                .iter()
                .all(|predicate| !predicate.reads(crate::state::predicate::PredicateDomain::SOURCE)),
            "mana_source_predicates() is evaluated without a source in same_mana_source_reads"
        );

        // Scan the printed definition too, so a linked definition cannot
        // supply a bit when this card's own reader stops being recognized.
        let player_cases = [
            // TurnHistory
            ("Whiplash Wordsmith", Player::NoncombatDamageTaken, ThisTurn),
            ("Command the Stage", Player::NoncombatDamageTaken, LastTurn),
            // Draws, Casts and GainsLife with an ordinal
            ("Astrologian's Planisphere", Player::CardsDrawn, ThisTurn),
            ("Emeritus of Conflict", Player::SpellsCast, ThisTurn),
            ("Vanguard Seraph", Player::LifeGains, ThisTurn),
            // Expend and CastThisTurn
            ("Bakersbane Duo", Player::ManaSpentCasting, ThisTurn),
            ("Radagast of Rhosgobel", Player::SpellsCast, ThisTurn),
            // WarpedThisTurn and both branches of PermanentLeftThisTurn
            ("Plasma Bolt", Player::Warped, ThisTurn),
            ("Plasma Bolt", Player::NonlandPermanentsLeft, ThisTurn),
            ("Fatal Push", Player::PermanentsLeft, ThisTurn),
            // PerformedThisTurn has no printed Search, Proliferate, Discard
            // or bending reader. Performs triggers read the current event.
            ("Surveillance Phantasm", Player::Scried, ThisTurn),
            ("Surveillance Phantasm", Player::Surveilled, ThisTurn),
            // FirstOfTurn
            ("Genji Glove", Player::CombatPhases, ThisTurn),
            ("Y'shtola Rhul", Player::EndSteps, ThisTurn),
            // BeginningOf SecondMain
            ("Acrobatic Cheerleader", Player::PostcombatMains, ThisTurn),
            // SetDayNight, Daybound and Nightbound
            ("Into the Night", Player::SpellsCast, LastTurn),
            ("Fearful Villager", Player::SpellsCast, LastTurn),
            ("Fearsome Werewolf", Player::SpellsCast, LastTurn),
            // BentAllFourThisTurn, FirstCoinFlipWins and ReuseExhaustOnceEachTurn
            ("Avatar Aang", Player::Bent, ThisTurn),
            ("Edgar, King of Figaro", Player::FlippedCoin, ThisTurn),
            ("Elvish Refueler", Player::ExhaustActivations, ThisTurn),
            // Raid, land entry,
            // and an ordinal Attacks with TotalPowerAtLeast
            ("Storm Fleet Spy", Player::Attacked, ThisTurn),
            ("Earth Rumble Wrestlers", Player::LandEntered, ThisTurn),
            ("Desert Were-Worm", Player::MaxAttackBatchPower, ThisTurn),
        ];
        for (name, fact, turn) in player_cases {
            let id = pack
                .definition_id(name)
                .unwrap_or_else(|| panic!("missing catalog witness {name}"));
            let other_turn = match turn {
                ThisTurn => LastTurn,
                LastTurn => ThisTurn,
            };
            for reads in [
                crate::compiler::history(pack.definition(id).unwrap()),
                pack.transitive_history(id),
            ] {
                assert!(
                    reads.reads_player(fact, turn),
                    "{name} is missing history bit {:?}",
                    fact.bit(turn)
                );
                assert!(
                    !reads.reads_player(fact, other_turn),
                    "{name} also reads history bit {:?}",
                    fact.bit(other_turn),
                );
            }
        }
        let forest = pack.definition_id("Forest").unwrap();
        assert_eq!(pack.transitive_history(forest), HistoryMask::default());
    }

    /// Every key `Serialize` writes for a catalog row must be a field or
    /// variant the walk visited, so a type with a hand-written `Serialize`
    /// that forgets its `Walk` mirror fails here instead of hiding reads.
    #[test]
    fn walk_visits_what_serialize_names() {
        use std::collections::BTreeSet;

        #[derive(Default)]
        struct Names(BTreeSet<&'static str>);
        impl Visitor for Names {
            fn field(&mut self, _: &'static str, field: &'static str, _: &dyn Any) {
                self.0.insert(field);
            }
            fn variant(&mut self, _: &'static str, name: &'static str) {
                self.0.insert(name);
            }
        }
        fn keys<'a>(value: &'a serde_json::Value, out: &mut BTreeSet<&'a str>) {
            match value {
                serde_json::Value::Object(fields) => {
                    for (key, value) in fields {
                        out.insert(key);
                        keys(value, out);
                    }
                }
                serde_json::Value::Array(items) => items.iter().for_each(|v| keys(v, out)),
                _ => {}
            }
        }

        // Keys a serializer renames or derives: `Exact` object ids,
        // `TriggerRuleBody`'s `effects` for its `program`, `TargetRequirement`'s
        // legacy `opponent_chooses` alias for `TargetChooser::Opponent` (whose
        // `chooser` field and `TargetChooser` variants are walked directly),
        // and the row wire shape's inset-spell and kind keys (their payloads
        // are walked).
        const SERIALIZE_ONLY: &[&str] = &[
            "entity",
            "incarnation",
            "effects",
            "opponent_chooses",
            "adventure",
            "omen",
            "prepared",
            "cleave",
            "overload",
            "bestow",
            "split_left",
            "split_right",
            "prototype",
            "is_token",
            "is_emblem",
        ];
        let pack = default_content_pack();
        let mut missing = std::collections::BTreeMap::new();
        for definition in pack.definitions() {
            let mut walked = Names::default();
            definition.walk(&mut walked);
            let value = serde_json::to_value(definition).unwrap();
            let mut written = BTreeSet::new();
            keys(&value, &mut written);
            for key in written {
                if !walked.0.contains(key) && !SERIALIZE_ONLY.contains(&key) {
                    missing.entry(key.to_string()).or_insert(definition.key);
                }
            }
        }
        assert!(
            missing.is_empty(),
            "Serialize names not walked: {missing:#?}"
        );
    }

    #[test]
    fn turn_flags_only_replace_their_own_single_event_reads() {
        use crate::state::predicate::CardPredicate;
        for (flag, filtered, fact, objects) in [
            (
                Condition::attacked_this_turn(),
                Condition::attacked_with_this_turn(CardPredicate::creature()),
                PlayerHistoryFact::Attacked,
                HistoryMask::ATTACKS,
            ),
            (
                Condition::permanent_entered_this_turn(CardPredicate::land()),
                Condition::permanent_entered_this_turn(CardPredicate::creature()),
                PlayerHistoryFact::LandEntered,
                HistoryMask::ENTERED_PERMANENTS,
            ),
        ] {
            let bit = fact.bit(HistoryTurn::ThisTurn);
            let mut scan = crate::compiler::StateReads::default();
            scan.condition(&flag);
            assert_eq!(scan.history, bit);
            assert_eq!(crate::compiler::history(&flag), bit);
            assert_eq!(crate::compiler::history(&filtered), objects);
            let two = Condition::at_least(flag.at_least_one_value().unwrap().clone(), 2);
            assert_eq!(crate::compiler::history(&two), objects);
            assert_eq!(
                crate::compiler::history(&Condition::AllOf(vec![flag, two])),
                bit.union(objects)
            );
        }
    }
}
