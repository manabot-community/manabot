//! Turn history and spell payment facts that can affect rules in this match.

use std::{any::Any, sync::LazyLock};

use crate::{
    cards::content_pack::{default_content_pack, SpentManaRead},
    flow::{statics::Characteristics, turn::TurnState},
    state::{
        ability::{
            Actor, AttackSize, Condition, EffectValue, HistoryTurn, KeywordAction, ObjectProperty,
            TriggerCondition, TurnCount, TurnOccurrence,
        },
        card::{CardDefId, Keyword},
        game_object::ObjectId,
        permanent::{CounterKind, PermanentHistoryFlag},
        predicate::{CardPredicate, GraveyardArrival},
        walk::{Visitor, Walk},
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
    FlippedCoin,
    SpellsCast,
    PlaysOutsideHand,
    CardsLeftGraveyard,
    CardsPutIntoExile,
    TokensCreated,
    DilemmasFaced,
    PermanentsReturnedToHand,
    CreaturesLeft,
}

impl PlayerHistoryFact {
    pub(crate) const fn offset(turn: HistoryTurn) -> u32 {
        match turn {
            HistoryTurn::ThisTurn => HistoryReads::OBJECT_COUNT as u32,
            HistoryTurn::LastTurn => HistoryReads::OBJECT_COUNT as u32 + Self::ALL.len() as u32,
        }
    }

    pub(crate) const fn bit(self, turn: HistoryTurn) -> HistoryReads {
        HistoryReads::from_bit((Self::offset(turn) + self as u32) as usize)
    }

    #[cfg(any(feature = "python", test))]
    const fn turn_mask(turn: HistoryTurn) -> HistoryReads {
        let mut mask = HistoryReads::EMPTY;
        let mut fact = 0;
        while fact < Self::ALL.len() {
            mask = mask.union(HistoryReads::from_bit(Self::offset(turn) as usize + fact));
            fact += 1;
        }
        mask
    }

    #[cfg(test)]
    pub(crate) fn reader(self, turn: HistoryTurn) -> HistoryReads {
        self.bit(turn)
    }

    /// Facts a `TurnHistory` value of `count` reads on `turn`.
    pub(crate) fn count_reads(count: TurnCount, turn: HistoryTurn) -> HistoryReads {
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
            TurnCount::PlaysOutsideHand => Self::PlaysOutsideHand,
            TurnCount::CardsLeftGraveyard => Self::CardsLeftGraveyard,
            TurnCount::CardsPutIntoExile => Self::CardsPutIntoExile,
            TurnCount::TokensCreated => Self::TokensCreated,
            TurnCount::DilemmasFaced => Self::DilemmasFaced,
            TurnCount::PermanentsReturnedToHand => Self::PermanentsReturnedToHand,
            TurnCount::CreaturesLeft => Self::CreaturesLeft,
            TurnCount::DamageTaken => {
                return Self::CombatDamageTaken
                    .bit(turn)
                    .union(Self::NoncombatDamageTaken.bit(turn))
            }
        })
        .bit(turn)
    }

    fn performed_reads(actions: &[KeywordAction]) -> HistoryReads {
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
            .fold(HistoryReads::EMPTY, |mask, fact| {
                mask.union(fact.bit(HistoryTurn::ThisTurn))
            })
    }
}

/// One committed turn-history write: the bit it changed in the `HistoryReads`
/// space, or every bit for an untyped write or a turn rollover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub(crate) struct HistoryWrite(u8);

impl HistoryWrite {
    pub(crate) const ALL: Self = Self(u8::MAX);

    /// The write of a single object fact such as `HistoryReads::ENTRY`.
    pub(crate) const fn object(fact: HistoryReads) -> Self {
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

    pub(crate) fn reads(self) -> HistoryReads {
        if self == Self::ALL {
            HistoryReads::ALL
        } else {
            HistoryReads::from_bit(usize::from(self.0))
        }
    }
}

const _: () = assert!(BIT_COUNT < u8::MAX as usize);

const TURN_BIT: usize = HistoryReads::OBJECT_COUNT + 2 * PlayerHistoryFact::ALL.len();
const BIT_COUNT: usize = TURN_BIT + 1;
const WORDS: usize = if BIT_COUNT.div_ceil(64) > 3 {
    BIT_COUNT.div_ceil(64)
} else {
    3
};

/// Inline bitset over object and per-turn player history facts; grows with
/// the fact vocabulary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct HistoryReads([u64; WORDS]);

macro_rules! object_history_bits {
    ($($fact:ident = $bit:literal),+ $(,)?) => {
        impl HistoryReads {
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
}

impl HistoryReads {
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
    pub(super) const TURN: Self = Self::from_bit(TURN_BIT);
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

    pub(super) fn include(&mut self, reads: Self) {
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

    pub(crate) fn definition(id: CardDefId) -> Self {
        static READS: LazyLock<Vec<HistoryReads>> = LazyLock::new(catalog_reads);
        READS.get(id.0 as usize).copied().unwrap_or(Self::ALL)
    }

    pub(crate) fn card_name_reads_graveyard_order(name: &str) -> bool {
        default_content_pack()
            .definition_id(name)
            .is_some_and(|id| Self::definition(id).reads(Self::GRAVEYARD_ORDER))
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
        static PREDICATES: LazyLock<Vec<CardPredicate>> = LazyLock::new(|| {
            HistoryReads::catalog_predicates(|node| {
                match node.downcast_ref::<crate::state::ability::ObjectSelector>()? {
                    crate::state::ability::ObjectSelector::GraveyardTopMatching {
                        predicate,
                        ..
                    } => Some(predicate),
                    _ => None,
                }
            })
        });
        &PREDICATES
    }

    /// Every producer predicate a catalog rule can ask of the mana that paid
    /// for a spell (CR 601.2h). Producers that agree on all of them leave the
    /// same future, so a payment has no reason to tell them apart. A
    /// `TriggeringSpellManaFrom` reading `SourceRelation::This` only
    /// distinguishes its own live permanent, which `mana_sources_in_use()`
    /// already preserves while that permanent is on the battlefield.
    pub(super) fn mana_source_predicates() -> &'static [CardPredicate] {
        static PREDICATES: LazyLock<Vec<CardPredicate>> = LazyLock::new(|| {
            HistoryReads::catalog_predicates(|node| match node.downcast_ref::<Condition>()? {
                Condition::SpellManaFrom(predicate) => Some(predicate),
                Condition::TriggeringSpellManaFrom(predicate)
                    if predicate.source_relation
                        != Some(crate::state::predicate::SourceRelation::This) =>
                {
                    Some(predicate)
                }
                _ => None,
            })
        });
        &PREDICATES
    }

    fn catalog_predicates(select: fn(&dyn Any) -> Option<&CardPredicate>) -> Vec<CardPredicate> {
        struct Collector(Vec<CardPredicate>, fn(&dyn Any) -> Option<&CardPredicate>);
        impl Visitor for Collector {
            fn node(&mut self, node: &dyn Any) {
                if let Some(predicate) = (self.1)(node) {
                    if !self.0.contains(predicate) {
                        self.0.push(predicate.clone());
                    }
                }
            }
        }
        let mut collector = Collector(Vec::new(), select);
        for definition in default_content_pack().definitions() {
            definition.walk(&mut collector);
        }
        collector.0
    }

    pub(super) fn program(program: &impl Walk) -> Self {
        Self::scan(program, |_, _| {})
    }

    fn scan(program: &impl Walk, dependency: impl FnMut(&str, &str)) -> Self {
        let mut reader = Reader {
            reads: Self::EMPTY,
            skip_value: None,
            dependency,
        };
        program.walk(&mut reader);
        reader.reads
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
        // CR 121.1: which source can ask for the cards drawn this turn.
        if possible.reads(Self::DRAWN) {
            for trigger in &view.triggered_abilities {
                facts = facts.union(Self::program(&trigger.ability).intersection(Self::DRAWN));
            }
        }
        // CR 601.2h: which source asks where the spell's mana came from.
        if possible.reads(Self::MANA_SOURCES) {
            for trigger in &view.triggered_abilities {
                facts =
                    facts.union(Self::program(&trigger.ability).intersection(Self::MANA_SOURCES));
            }
        }
        if possible.reads(Self::SOURCE_FACTS) {
            for trigger in &view.triggered_abilities {
                facts =
                    facts.union(Self::program(&trigger.ability).intersection(Self::SOURCE_FACTS));
            }
            for ability in &view.activated_abilities {
                facts =
                    facts.union(Self::program(&ability.ability).intersection(Self::SOURCE_FACTS));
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

/// Which facts a definition reads from the mana spent to cast it.
pub(crate) fn spent_mana_read(program: &impl Walk) -> Option<SpentManaRead> {
    #[derive(Default)]
    struct Spent {
        colors: bool,
        amount: bool,
        sources: bool,
    }
    impl Visitor for Spent {
        fn field(&mut self, owner: &'static str, field: &'static str, value: &dyn Any) {
            self.colors |= owner.ends_with("::ManaSpentToCast")
                && field == "color"
                && value
                    .downcast_ref::<Option<crate::state::mana::Color>>()
                    .is_some_and(Option::is_some);
        }
        fn variant(&mut self, _ty: &'static str, name: &'static str) {
            match name {
                "ColorsSpentToCast" | "ColorsSpent" | "NoteManaTypeSpent" => self.colors = true,
                "ManaSpentToCast" => self.amount = true,
                "SpellManaFrom" | "TriggeringSpellManaFrom" => self.sources = true,
                _ => {}
            }
        }
    }
    let mut spent = Spent::default();
    program.walk(&mut spent);
    (spent.colors || spent.amount || spent.sources).then_some(SpentManaRead {
        colors: spent.colors,
        sources: spent.sources,
    })
}

/// Reads the facts a program's nodes ask about. Each handler downcasts one
/// AST node type or names one variant or field; everything else is ignored.
struct Reader<F> {
    // Walk visits the comparison before its operands. Only the exact
    // operand covered by a turn flag can skip its object-history read.
    skip_value: Option<*const EffectValue>,
    reads: HistoryReads,
    dependency: F,
}

impl<F: FnMut(&str, &str)> Visitor for Reader<F> {
    fn node(&mut self, node: &dyn Any) {
        use HistoryTurn::ThisTurn;
        use PlayerHistoryFact as Player;

        let reads = if let Some(trigger) = node.downcast_ref::<TriggerCondition>() {
            match trigger {
                TriggerCondition::BecomesTapped {
                    first_this_turn: true,
                    ..
                } => HistoryReads::FIRST_TAP,
                TriggerCondition::PutsCountersOn {
                    first_this_turn: true,
                    ..
                } => HistoryReads::COUNTERS_PUT,
                TriggerCondition::BecomesTargeted {
                    first_this_turn: true,
                    ..
                } => HistoryReads::TARGETED_THIS_TURN,
                TriggerCondition::Attacks {
                    nth: Some(_),
                    attackers,
                    ..
                } => {
                    if matches!(attackers, AttackSize::TotalPowerAtLeast(_)) {
                        HistoryReads::ATTACKS.union(Player::MaxAttackBatchPower.bit(ThisTurn))
                    } else {
                        HistoryReads::ATTACKS
                    }
                }
                TriggerCondition::Draws { nth: Some(_), .. } => Player::CardsDrawn.bit(ThisTurn),
                TriggerCondition::Casts { nth: Some(_), .. } => Player::SpellsCast.bit(ThisTurn),
                TriggerCondition::GainsLife { nth: Some(_), .. } => Player::LifeGains.bit(ThisTurn),
                _ => return,
            }
        } else if let Some(value) = node.downcast_ref::<EffectValue>() {
            if self.skip_value == Some(std::ptr::from_ref(value)) {
                self.skip_value = None;
                return;
            }
            match value {
                EffectValue::PermanentsEnteredThisTurn { .. } => HistoryReads::ENTERED_PERMANENTS,
                EffectValue::TurnHistory { count, turn, .. } => Player::count_reads(*count, *turn),
                EffectValue::AttackedThisTurn(_) | EffectValue::AttackedThisTurnBy { .. } => {
                    HistoryReads::ATTACKS
                }
                EffectValue::DamageDealtThisTurn { .. } => HistoryReads::DAMAGE_DEALT_LOG,
                EffectValue::Property {
                    property: ObjectProperty::DamageDealtThisTurn,
                    ..
                } => HistoryReads::DAMAGE_RECEIVED_AMOUNT,
                _ => return,
            }
        } else if let Some(condition) = node.downcast_ref::<Condition>() {
            match condition {
                Condition::PermanentLeftThisTurn { nonland, .. } => if *nonland {
                    Player::NonlandPermanentsLeft
                } else {
                    Player::PermanentsLeft
                }
                .bit(ThisTurn),
                Condition::PerformedThisTurn { any_of, .. } => Player::performed_reads(any_of),
                Condition::FirstOfTurn(TurnOccurrence::CombatPhase) => {
                    Player::CombatPhases.bit(ThisTurn)
                }
                Condition::FirstOfTurn(TurnOccurrence::EndStep) => Player::EndSteps.bit(ThisTurn),
                Condition::Compare { left, .. } if condition.is_default_attacked_this_turn() => {
                    self.skip_value = Some(std::ptr::from_ref(left.as_ref()));
                    Player::Attacked.bit(ThisTurn)
                }
                Condition::Compare { left, .. } if condition.is_land_entered_this_turn() => {
                    self.skip_value = Some(std::ptr::from_ref(left.as_ref()));
                    Player::LandEntered.bit(ThisTurn)
                }
                _ => return,
            }
        } else {
            return;
        };
        self.reads.include(reads);
    }

    fn field(&mut self, _owner: &'static str, field: &'static str, value: &dyn Any) {
        let set = value.downcast_ref::<bool>() == Some(&true);
        let reads = match field {
            "damaged_by" if value.downcast_ref::<Actor>().is_some_and(|a| !a.is_any()) => {
                HistoryReads::DAMAGE_CONTROLLERS
            }
            "dealt_damage_this_turn" if set => HistoryReads::DAMAGE_TAKEN,
            "has_dealt_damage_this_turn" if set => HistoryReads::DAMAGE_DEALT,
            "counter_put_by_you_this_turn"
                if value
                    .downcast_ref::<Option<CounterKind>>()
                    .is_some_and(Option::is_some) =>
            {
                HistoryReads::COUNTERS_PUT
            }
            "crewed_source_this_turn" | "attacked_this_turn" if set => {
                if field == "attacked_this_turn" {
                    HistoryReads::ATTACKS
                } else {
                    HistoryReads::CREWED
                }
            }
            "entered_this_turn" if set => HistoryReads::ENTRY,
            "from_battlefield_this_turn" | "put_into_graveyard_this_turn" if set => {
                HistoryReads::GRAVEYARD_ARRIVAL
            }
            "discarded_this_turn" if set => HistoryReads::DISCARDED,
            "token_name" | "emblem_key" | "back_face" | "result" => {
                let name = value
                    .downcast_ref::<String>()
                    .or_else(|| value.downcast_ref::<Option<String>>()?.as_ref());
                if let Some(name) = name {
                    (self.dependency)(field, name);
                }
                return;
            }
            _ => return,
        };
        self.reads.include(reads);
    }

    fn variant(&mut self, ty: &'static str, name: &'static str) {
        use HistoryTurn::{LastTurn, ThisTurn};
        use PlayerHistoryFact as Player;

        const DAYBOUND: &str = Keyword::Daybound.name();
        const NIGHTBOUND: &str = Keyword::Nightbound.name();
        let reads = match name {
            "Expend" => Player::ManaSpentCasting.bit(ThisTurn),
            "GraveyardTopMatching" => HistoryReads::GRAVEYARD_ORDER,
            "ManaSpentToCast" => HistoryReads::MANA_SPENT,
            "SpellManaFrom" => HistoryReads::MANA_SPENT.union(HistoryReads::MANA_SOURCES),
            "TriggeringSpellManaFrom" => HistoryReads::MANA_SOURCES,
            "CastThisTurn"
            | "CastAnotherThisTurn"
            | "FirstSpellOfGame"
            | "CastAnotherNamedThisGame" => Player::SpellsCast.bit(ThisTurn),
            "Surge" if ty == "AlternativeCost" => Player::SpellsCast.bit(ThisTurn),
            "WarpedThisTurn" => Player::Warped.bit(ThisTurn),
            "SetDayNight" => Player::SpellsCast.bit(LastTurn),
            "AttackedThisCombat" => HistoryReads::ATTACKS,
            "DealtCombatDamageBy" => HistoryReads::COMBAT_HITS,
            "CrewedByThis" => HistoryReads::CREWED,
            "PutCounterOnSourceThisTurn" => HistoryReads::SOURCE_COUNTERS_PUT,
            "CreatureDamagedByThis" => HistoryReads::DAMAGE_PAIRS,
            "DamagedBySourceInCombat" => HistoryReads::COMBAT_HITS,
            "SourceDealtCombatDamage" => HistoryReads::SOURCE_COMBAT_DAMAGE,
            "SourceDealtDamage" => HistoryReads::SOURCE_DAMAGE,
            "SourceDamagedCreatureThisTurn" => HistoryReads::DAMAGE_PAIRS,
            "DrawnThisTurn" => HistoryReads::DRAWN,
            "ManaSpent" | "ColorsSpent" | "ColorsSpentToCast" | "NoteManaTypeSpent" => {
                HistoryReads::MANA_SPENT
            }
            "BentAllFourThisTurn" => Player::Bent.bit(ThisTurn),
            "FirstCoinFlipWins" => Player::FlippedCoin.bit(ThisTurn),
            "ReuseExhaustOnceEachTurn" => Player::ExhaustActivations.bit(ThisTurn),
            DAYBOUND | NIGHTBOUND => Player::SpellsCast.bit(LastTurn),
            _ => return,
        };
        self.reads.include(reads);
    }
}

fn catalog_reads() -> Vec<HistoryReads> {
    let pack = default_content_pack();
    let mut dependencies = Vec::with_capacity(pack.len());
    let mut catalog = Vec::with_capacity(pack.len());
    for definition in pack.definitions() {
        let mut children = Vec::new();
        catalog.push(HistoryReads::scan(definition, |field, name| {
            children.push(match field {
                "token_name" => pack.token_id(name),
                "emblem_key" => pack.emblem_id(name),
                _ => pack.definition_id(name),
            });
        }));
        dependencies.push(children);
    }

    // Definitions may create each other. Propagate until no row gains a bit.
    loop {
        let mut changed = false;
        for (id, children) in dependencies.iter().enumerate() {
            let mut reads = catalog[id];
            for &child in children {
                reads.include(child.map_or(HistoryReads::ALL, |id| catalog[id.0 as usize]));
            }
            changed |= reads != catalog[id];
            catalog[id] = reads;
        }
        if !changed {
            return catalog;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_history_readers() {
        use HistoryTurn::{LastTurn, ThisTurn};
        use PlayerHistoryFact as Player;

        // A new reader variant needs a catalog witness for the fact it reads.
        let cases = [
            (HistoryReads::FIRST_TAP, "msh.captain_america_living_legend"),
            (HistoryReads::DAMAGE_TAKEN, "fin.qutrub_forayer"),
            (HistoryReads::DAMAGE_DEALT, "msh.red_guardian_super_soldier"),
            (HistoryReads::DAMAGE_RECEIVED_AMOUNT, "woe.tangled_colony"),
            (HistoryReads::COUNTERS_PUT, "msh.kid_loki"),
            (HistoryReads::COUNTERS_PUT, "tdm.stalwart_successor"),
            (
                HistoryReads::TARGETED_THIS_TURN,
                "blb.emberheart_challenger",
            ),
            (HistoryReads::SOURCE_DAMAGE, "tdm.karakyk_guardian"),
            (HistoryReads::DRAWN, "leg.sylvan_library"),
            (HistoryReads::ATTACKS, "khm.varragoth_bloodsky_sire"),
            (HistoryReads::ENTRY, "fra.gallia_the_merrymaker"),
            (HistoryReads::DAMAGE_PAIRS, "dka.predator_ooze"),
            (
                HistoryReads::DAMAGE_CONTROLLERS,
                "neo.kumano_faces_kakkazan",
            ),
            (HistoryReads::COMBAT_HITS, "fin.blitzball"),
            (HistoryReads::CREWED, "fin.balthier_and_fran"),
            (
                HistoryReads::GRAVEYARD_ARRIVAL,
                "msh.night_nurse_healer_of_heroes",
            ),
            (
                HistoryReads::SOURCE_COMBAT_DAMAGE,
                "fra.ruric_thar_magecrusher",
            ),
            (HistoryReads::SOURCE_COUNTERS_PUT, "sos.fractal_tender"),
            (
                HistoryReads::ENTERED_PERMANENTS,
                "msh.iron_man_master_of_machines",
            ),
            (HistoryReads::DISCARDED, "spm.spider_islanders"),
            (HistoryReads::DISCARDED, "spm.norman_osborn"),
            (HistoryReads::MANA_SPENT, "tle.toph_greatest_earthbender"),
            (HistoryReads::MANA_SPENT, "tle.uncle_s_musings"),
            (HistoryReads::MANA_SPENT, "fin.the_emperor_of_palamecia"),
            (HistoryReads::MANA_SPENT, "sos.magmablood_archaic"),
            (HistoryReads::MANA_SOURCES, "afr.devour_intellect"),
            (HistoryReads::MANA_SOURCES, "hob.smaug_wicked_worm"),
        ];
        let pack = default_content_pack();
        for (fact, key) in cases {
            let (id, definition) = pack
                .definition_entries()
                .find(|(_, row)| row.key == key)
                .unwrap_or_else(|| panic!("missing catalog witness {key}"));
            let reads = HistoryReads::definition(id);
            assert_ne!(reads, HistoryReads::ALL, "{key} fell back to all reads");
            assert!(reads.reads(fact), "{key} is missing history bit {fact:?}");
            if matches!(fact, HistoryReads::MANA_SPENT | HistoryReads::MANA_SOURCES) {
                assert!(
                    HistoryReads::program(definition).reads(fact),
                    "{key}'s own rules should read {fact:?}"
                );
            }
        }
        let (smithy_id, _) = pack
            .definition_entries()
            .find(|(_, row)| row.key == "lci.thousand_moons_smithy")
            .expect("missing catalog witness lci.thousand_moons_smithy");
        assert!(
            HistoryReads::definition(smithy_id).reads(HistoryReads::MANA_SOURCES),
            "lci.thousand_moons_smithy should inherit MANA_SOURCES from Barracks of the Thousand"
        );
        let (_, barracks) = pack
            .back_face_row(smithy_id)
            .expect("missing Barracks of the Thousand back face");
        assert!(
            HistoryReads::program(barracks).reads(HistoryReads::MANA_SOURCES),
            "Barracks of the Thousand should read MANA_SOURCES"
        );
        for (id, definition) in pack.definition_entries() {
            if let Some(read) = crate::cards::content_pack::spent_mana_read(id) {
                let history = HistoryReads::program(definition);
                if read.colors || !read.sources {
                    assert!(
                        history.reads(HistoryReads::MANA_SPENT),
                        "{}'s payment receipt read is missing MANA_SPENT from HistoryReads",
                        definition.key
                    );
                }
                if read.sources {
                    assert!(
                        history.reads(HistoryReads::MANA_SOURCES),
                        "{}'s payment receipt read is missing MANA_SOURCES from HistoryReads",
                        definition.key
                    );
                }
            }
        }
        assert!(
            HistoryReads::mana_source_predicates()
                .iter()
                .all(|predicate| !predicate.reads_source()),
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
                HistoryReads::program(pack.definition(id).unwrap()),
                HistoryReads::definition(id),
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
        assert_eq!(HistoryReads::definition(forest), HistoryReads::default());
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
                HistoryReads::ATTACKS,
            ),
            (
                Condition::permanent_entered_this_turn(CardPredicate::land()),
                Condition::permanent_entered_this_turn(CardPredicate::creature()),
                PlayerHistoryFact::LandEntered,
                HistoryReads::ENTERED_PERMANENTS,
            ),
        ] {
            let bit = fact.bit(HistoryTurn::ThisTurn);
            let mut scan = crate::flow::layers::ReadSet::default();
            scan.condition(&flag);
            assert_eq!(scan.state.history, bit);
            assert_eq!(HistoryReads::program(&flag), bit);
            assert_eq!(HistoryReads::program(&filtered), objects);
            let two = Condition::at_least(flag.at_least_one_value().unwrap().clone(), 2);
            assert_eq!(HistoryReads::program(&two), objects);
            assert_eq!(
                HistoryReads::program(&Condition::AllOf(vec![flag, two])),
                bit.union(objects)
            );
        }
    }
}
