// predicate.rs
// Reusable structural predicates over cards, shared by trigger subjects,
// blocking restrictions, and zone counting (no scattered string compares).

use crate::symbol::{NameId, SubtypeId, Supertype};
use crate::{ability::CompareOp, card::CardTypeSet, permanent::Designation};
use std::sync::Arc;
mod wire;
pub use wire::CardPredicate as WirePredicate;

use super::card::{CardType, CardTypes, Keyword, PrintedCharacteristics};
use super::game_object::{ObjectId, ObjectKind, PlayerId};
use super::mana::{Color, ManaCost};
use super::permanent::{CounterKind, Parity, ValueChoice};
use super::permission::PlayKeyword;
use super::zone::ZoneType;

/// CR 202.1. Only printed symbols participate in predicate identity, even
/// when comparing against a cost with a spending context or adjusted value.
#[derive(
    Clone,
    Debug,
    serde::Serialize,
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    crate::walk::Walk,
)]
#[serde(transparent)]
pub struct PrintedManaCost(Box<ManaCost>);

impl PrintedManaCost {
    pub fn as_cost(&self) -> &ManaCost {
        &self.0
    }

    fn symbols(cost: &ManaCost) -> impl Ord + std::hash::Hash + '_ {
        let ManaCost {
            cost: pips,
            x,
            phyrexian,
            hybrid,
            monocolored_hybrid: _,
            purpose: _,
            mana_value: _,
            any_mana: _,
            phyrexian_any: _,
        } = cost;
        (pips, x, phyrexian, hybrid, cost.monocolored_hybrid())
    }

    fn matches(&self, cost: &ManaCost) -> bool {
        Self::symbols(&self.0) == Self::symbols(cost)
    }
}

impl PartialEq for PrintedManaCost {
    fn eq(&self, other: &Self) -> bool {
        self.matches(&other.0)
    }
}
impl Eq for PrintedManaCost {}
impl PartialOrd for PrintedManaCost {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PrintedManaCost {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        Self::symbols(&self.0).cmp(&Self::symbols(&other.0))
    }
}
impl std::hash::Hash for PrintedManaCost {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        Self::symbols(&self.0).hash(state);
    }
}

impl<'de> serde::Deserialize<'de> for PrintedManaCost {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize, Default)]
        #[serde(default, deny_unknown_fields)]
        struct Symbols {
            cost: [u8; 7],
            mana_value: u8,
            x: u8,
            phyrexian: [u8; 5],
            hybrid: Vec<[Color; 2]>,
            monocolored_hybrid: Option<std::sync::Arc<Vec<Color>>>,
        }
        let symbols = Symbols::deserialize(d)?;
        let mut printed = ManaCost {
            cost: symbols.cost,
            x: symbols.x,
            phyrexian: symbols.phyrexian,
            hybrid: symbols.hybrid,
            monocolored_hybrid: symbols.monocolored_hybrid,
            ..Default::default()
        };
        printed.update_mana_value();
        if printed.mana_value != symbols.mana_value {
            return Err(serde::de::Error::custom(
                "mana value disagrees with printed symbols",
            ));
        }
        Ok(Self(Box::new(printed)))
    }
}

/// How the candidate relates to the source of the asking ability.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
pub enum SourceRelation {
    Namesake,
    ChosenColor,
    ChosenSubtype,
    /// A spell of the card type this source chose (CR 205.2a).
    ChosenCardType,
    ChosenName,
    /// Same name as a card the asking ability's set exiled (CR 607.2a).
    ExiledWithSourceName,
    /// Shares a card type with a card the asking ability's set exiled
    /// (CR 607.2a, 205.2a: "if it shares a card type with the exiled card").
    SharesCardTypeWithExiledWithSource,
    /// Shares no land type with a land the asking ability's controller
    /// controls (CR 205.3i). A land with no land type shares none.
    /// Valid only in a resolving selection: `Game::captured_selection_predicate`
    /// replaces it with the controller's land types before any candidate is
    /// read. Any other reader (static, trigger subject, `Each`, count, target)
    /// fails a debug assertion.
    SharesNoLandTypeWithYourLands,
    /// Same name as a legendary permanent the asking source's controller
    /// controls (CR 201.2). An empty name names nothing (CR 201.2a).
    NamesakeOfLegendaryYouControl,
    /// Same name as a token the asking source's controller controls
    /// (CR 201.2, 111.1). An empty name names nothing (CR 201.2a).
    NamesakeOfTokenYouControl,
    /// Mana value of the parity the source chose (CR 107.1b, 202.3e: zero is
    /// even, and a spell's X counts on the stack).
    ChosenParity,
    /// Mana value at most the asking source's current power (Loki
    /// Laufeyson's "mana value less than or equal to Loki's power"). Read
    /// from the source's battlefield power; a source that left reads nothing.
    ManaValueAtMostSourcePower,
    /// Mana value at most the total mana spent to cast the asking source's
    /// spell, including {X} and cost increases (CR 601.2h, 202.3e); a source
    /// that was not cast spent none (Mockingbird).
    ManaValueAtMostManaSpentToCast,
    /// Power greater than the asking source's current power (Skulk, CR
    /// 702.118a: "can't be blocked by creatures with greater power"). Read
    /// from the source's battlefield power; a source that left reads nothing.
    /// For a scoped blocking restriction the attacker is the source.
    PowerGreaterThanSource,
    /// Power less than the asking source's current power ("Creatures with
    /// power less than this creature's power can't block it", CR 509.1b).
    /// Read like `PowerGreaterThanSource`.
    PowerLessThanSource,
    /// Mana value equal to the asking source's current power (Jackal,
    /// Genius Geneticist); a spell's X counts on the stack (CR 202.3e).
    ManaValueEqualsSourcePower,
    /// Mana value equal to the number the source chose (CR 607.2d, 202.3e: a
    /// spell's X counts on the stack, and cost changes never alter it).
    ManaValueEqualsChosenNumber,
    /// Any object but the asking source itself ("another", CR 109.1).
    /// Candidates without an object identity (printings) are never the
    /// source.
    Other,
    /// The asking source itself ("her", "this permanent", CR 109.1): the
    /// exact appearance that carries the ability.
    This,
    /// Power at most the asking source's current power (Earthshaker Khenra:
    /// "power less than or equal to Earthshaker Khenra's power"; CR 608.2b
    /// rechecks it on resolution). Read like `PowerGreaterThanSource`.
    PowerAtMostSource,
    /// Shares a color with the asking source (CR 105.2, 202.2: "a card that
    /// shares a color with the spell", Dream Halls). Colorless objects share
    /// none. Read from `PredicateSource::colors`.
    SharesColorWithSource,
}

#[derive(Clone, Copy)]
pub struct PredicateSource<'a> {
    pub name: NameId,
    pub chosen: Option<&'a ValueChoice>,
    /// Whether a card linked-exiled by the asking ability has the given name.
    pub exiled_name: Option<&'a dyn Fn(NameId) -> bool>,
    /// The distinct card types linked-exiled by the asking ability (CR 607.2a).
    pub exiled_card_types: Option<&'a dyn Fn() -> CardTypes>,
    /// Whether the asking source's controller controls a legendary
    /// permanent with the given name, as its characteristics are now.
    pub legendary_name_you_control: Option<&'a dyn Fn(NameId) -> bool>,
    /// Whether the asking source's controller controls a token with the
    /// given name, as its characteristics are now.
    pub token_name_you_control: Option<&'a dyn Fn(NameId) -> bool>,
    /// The asking source's current power, when it is on the battlefield.
    pub power: Option<i32>,
    /// The asking source's controller ("you"), when it has one.
    pub controller: Option<PlayerId>,
    /// The asking source's exact appearance, when it has one.
    pub object: Option<ObjectId>,
    /// Mana spent to cast the asking source's spell (CR 601.2h), when read.
    pub mana_spent: Option<i32>,
    /// The asking source's color bits (CR 105.2), read by
    /// `SourceRelation::SharesColorWithSource`.
    pub colors: u8,
}

/// Turn history belongs to the candidate's current graveyard appearance.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, crate::walk::Walk,
)]
pub enum GraveyardArrival {
    Other,
    Battlefield,
    Discarded,
}

impl GraveyardArrival {
    pub fn from_move(from: Option<ZoneType>, discarded: bool) -> Self {
        let from_battlefield = from == Some(ZoneType::Battlefield);
        debug_assert!(!(discarded && from_battlefield));
        if discarded {
            Self::Discarded
        } else if from_battlefield {
            Self::Battlefield
        } else {
            Self::Other
        }
    }
}

/// Whether a permanent must hold no counters or at least one.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    crate::walk::Walk,
)]
#[author(default)]
pub enum CounterPresence {
    #[default]
    Unconstrained,
    Absent,
    Present,
}

impl CounterPresence {
    pub fn is_unconstrained(&self) -> bool {
        *self == Self::Unconstrained
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
enum CounterPresenceRepr {
    Absent(bool),
    Present(String),
}

impl serde::Serialize for CounterPresence {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Unconstrained => CounterPresenceRepr::Absent(false),
            Self::Absent => CounterPresenceRepr::Absent(true),
            Self::Present => CounterPresenceRepr::Present("present".into()),
        }
        .serialize(serializer)
    }
}

impl<'de> serde::Deserialize<'de> for CounterPresence {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match CounterPresenceRepr::deserialize(deserializer)? {
            CounterPresenceRepr::Absent(false) => Self::Unconstrained,
            CounterPresenceRepr::Absent(true) => Self::Absent,
            CounterPresenceRepr::Present(_) => Self::Present,
        })
    }
}

/// Aggregate reads for the whole expression, including excluded alternatives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PredicateDomain(u64);
macro_rules! domains {
    ($($name:ident),*) => {
        impl PredicateDomain {
            $(pub const $name:Self = Self(1 << DomainBit::$name as u8);)*
        }
        #[allow(non_camel_case_types)]
        enum DomainBit { $($name),* }
    };
}
domains!(
    SOURCE,
    PT,
    ABILITIES,
    EQUIPPED,
    ENCHANTED,
    MODIFIED,
    GRAVEYARD_ARRIVAL,
    COLORS,
    WARPED,
    MANA_VALUE,
    MANA_COST,
    NAME,
    TYPES,
    SUBTYPES,
    SUPERTYPES,
    CONTROL,
    KEYWORDS,
    TAPPED,
    COMBAT,
    COUNTERS,
    EXILED,
    ADVENTURE,
    TOKEN,
    DAMAGE_TAKEN,
    DAMAGE_DEALT,
    COUNTERS_PUT,
    CREWED,
    ATTACKS,
    ENTRY,
    FROM_GRAVEYARD_MOVE,
    DISCARDED,
    SOURCE_POWER,
    MANA_SPENT,
    OTHER,
    BRANCH,
    MIN_COLORS,
    BASE_POWER
);
impl PredicateDomain {
    fn include(&mut self, domain: Self, when: bool) {
        if when {
            self.0 |= domain.0;
        }
    }
    fn only(self, allowed: &[Self]) -> bool {
        self.0 & !allowed.iter().fold(0, |bits, d| bits | d.0) == 0
    }
}

// The same table packs and unpacks flags. Evaluation visits only set bits.
macro_rules! flags {
    ($($flag:ident => $field:ident),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum FastFlag { $($flag),* }
        impl FastFlag {
            const ALL: &[Self] = &[$(Self::$flag),*];
            fn pack(w: &WirePredicate) -> u32 {
                0 $(| (u32::from(w.$field) << Self::$flag as u32))*
            }
            fn unpack(bits: u32, w: &mut WirePredicate) {
                $(w.$field = bits & (1 << Self::$flag as u32) != 0;)*
            }
        }
    }
}
flags! {
    InCombat => in_combat,
    AttackingAlone => attacking_alone,
    Blocking => blocking,
    Blocked => blocked,
    Token => token,
    Attacking => attacking,
    AttackingYou => attacking_you,
    Tapped => tapped,
    Untapped => untapped,
    Entered => entered_this_turn,
    FromBattlefield => from_battlefield_this_turn,
    Graveyard => put_into_graveyard_this_turn,
    Discarded => discarded_this_turn,
    Warped => warped,
    HasX => has_x_in_mana_cost,
    Adventure => has_adventure,
    NoAbilities => no_abilities,
    EvenManaValue => even_mana_value,
    ToughnessGreaterThanPower => toughness_greater_than_power,
    Attacked => attacked_this_turn,
    WasDealtDamageThisTurn => was_dealt_damage_this_turn,
    HasDealtDamageThisTurn => has_dealt_damage_this_turn,
    Crewed => crewed_source_this_turn,
    Equipped => equipped,
    Enchanted => enchanted,
    EnchantedByYou => enchanted_by_you,
    AboveBasePower => power_greater_than_base_power,
    Modified => modified,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FastLeafMask {
    flags: u32,
    pub card_type: Option<CardType>,
    pub types_any: CardTypeSet,
    pub colors: u8,
    pub subtype: Option<SubtypeId>,
    pub named: Option<NameId>,
    pub keyword: Option<Keyword>,
    pub supertype: Option<Supertype>,
    pub with_counter: Option<CounterKind>,
}

/// Each node conjoins its fast mask and leaves with one optional disjunction
/// and zero or more negated children. Only shapes with an authored form exist.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CardPredicate {
    domain: PredicateDomain,
    fast: FastLeafMask,
    extra: Option<Arc<PredicateExtra>>,
}
const _: () = assert!(std::mem::size_of::<CardPredicate>() <= 64);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct PredicateExtra {
    leaves: Vec<PredicateNode>,
    subtypes_any: Box<[SubtypeId]>,
    any_of: Vec<CardPredicate>,
    none_of: Vec<CardPredicate>,
    compat: Option<Box<PredicateWireCompat>>,
}
// compatibility: remove in 0.5.0 (engine-refactor)
// Masks discard repetitions and order. Only retain noncanonical spellings.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PredicateWireCompat {
    types: Vec<CardType>,
    colors: Vec<Color>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prop {
    Power,
    Toughness,
    Total,
    ManaValue,
    Colors,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Fixed(i32),
    SourcePower,
    ManaSpent,
    ChosenNumber,
    ChosenParity,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PredicateNode {
    Compare(Prop, CompareOp, Value),
    Relation(RelKind),
    Has(Symbol),
    Cost(PrintedManaCost),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Symbol {
    Counters(CounterPresence),
    Counter(CounterKind),
    CounterPut(CounterKind),
    Designation(Designation),
    Play(PlayKeyword),
    Cast(PlayKeyword),
    ManaSymbol(Color),
    Name(NameId),
    Keyword(Keyword),
    Supertype(Supertype),
}

use CompareOp::{Ge, Le};
use PredicateNode::{Compare, Has, Relation};
use Prop::*;
use Value::*;

// Map the wire vocabulary in both directions from one exhaustive table.
macro_rules! relations {
    ($($rel:ident),* ; $($name:ident => ($prop:ident,$op:ident,$rhs:ident)),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum RelKind { $($rel),* }
        impl From<SourceRelation> for PredicateNode {
            fn from(r: SourceRelation) -> Self {
                match r {
                    $(SourceRelation::$rel => Relation(RelKind::$rel),)*
                    $(SourceRelation::$name => Compare($prop, CompareOp::$op, $rhs),)*
                }
            }
        }
        impl PredicateNode {
            fn source_relation(&self) -> Option<SourceRelation> {
                match *self {
                    $(Relation(RelKind::$rel) => Some(SourceRelation::$rel),)*
                    $(Compare($prop, CompareOp::$op, $rhs) => Some(SourceRelation::$name),)*
                    _ => None,
                }
            }
        }
    }
}
relations! {
    Namesake, ChosenColor, ChosenSubtype, ChosenCardType, ChosenName, ExiledWithSourceName,
    SharesCardTypeWithExiledWithSource, SharesNoLandTypeWithYourLands,
    NamesakeOfLegendaryYouControl, NamesakeOfTokenYouControl, Other, This, SharesColorWithSource;
    ChosenParity => (ManaValue, Eq, ChosenParity),
    ManaValueAtMostSourcePower => (ManaValue, Le, SourcePower),
    ManaValueAtMostManaSpentToCast => (ManaValue, Le, ManaSpent),
    PowerGreaterThanSource => (Power, Gt, SourcePower),
    PowerLessThanSource => (Power, Lt, SourcePower),
    ManaValueEqualsSourcePower => (ManaValue, Eq, SourcePower),
    ManaValueEqualsChosenNumber => (ManaValue, Eq, ChosenNumber),
    PowerAtMostSource => (Power, Le, SourcePower),
}
impl WirePredicate {
    fn domain(&self) -> PredicateDomain {
        use PredicateDomain as D;
        use SourceRelation as R;
        let mut d = D::default();
        let r = self.source_relation;
        let mut add = |bit, when| d.include(bit, when);
        add(
            D::SOURCE,
            r.is_some()
                || self.counter_put_by_you_this_turn.is_some()
                || self.crewed_source_this_turn
                || self.attacking_you
                || self.enchanted_by_you,
        );
        add(
            D::PT,
            self.min_power.is_some()
                || self.max_power.is_some()
                || self.min_toughness.is_some()
                || self.max_toughness.is_some()
                || self.max_power_plus_toughness.is_some()
                || self.toughness_greater_than_power
                || matches!(
                    r,
                    Some(R::PowerGreaterThanSource | R::PowerLessThanSource | R::PowerAtMostSource)
                ),
        );
        add(
            D::SOURCE_POWER,
            matches!(
                r,
                Some(
                    R::ManaValueAtMostSourcePower
                        | R::ManaValueEqualsSourcePower
                        | R::PowerGreaterThanSource
                        | R::PowerLessThanSource
                        | R::PowerAtMostSource
                )
            ),
        );
        add(D::MANA_SPENT, r == Some(R::ManaValueAtMostManaSpentToCast));
        add(
            D::MANA_VALUE,
            self.min_mana_value.is_some()
                || self.max_mana_value.is_some()
                || self.even_mana_value
                || matches!(
                    r,
                    Some(
                        R::ChosenParity
                            | R::ManaValueEqualsChosenNumber
                            | R::ManaValueAtMostSourcePower
                            | R::ManaValueAtMostManaSpentToCast
                            | R::ManaValueEqualsSourcePower
                    )
                ),
        );
        add(
            D::MANA_COST,
            self.mana_cost.is_some() || self.has_mana_symbol.is_some() || self.has_x_in_mana_cost,
        );
        add(
            D::NAME,
            self.named.is_some()
                || matches!(
                    r,
                    Some(
                        R::Namesake
                            | R::ChosenName
                            | R::ExiledWithSourceName
                            | R::NamesakeOfLegendaryYouControl
                            | R::NamesakeOfTokenYouControl
                    )
                ),
        );
        add(
            D::TYPES,
            self.card_type.is_some()
                || !self.card_types_any.is_empty()
                || matches!(
                    r,
                    Some(R::ChosenCardType | R::SharesCardTypeWithExiledWithSource)
                ),
        );
        add(
            D::SUBTYPES,
            self.subtype.is_some()
                || !self.subtypes_any.is_empty()
                || matches!(r, Some(R::ChosenSubtype | R::SharesNoLandTypeWithYourLands)),
        );
        add(
            D::SUPERTYPES,
            self.supertype.is_some() || r == Some(R::NamesakeOfLegendaryYouControl),
        );
        add(
            D::COLORS,
            !self.colors_any.is_empty()
                || self.min_colors.is_some()
                || matches!(r, Some(R::ChosenColor | R::SharesColorWithSource)),
        );
        add(D::MIN_COLORS, self.min_colors.is_some());
        add(D::CONTROL, self.modified || self.enchanted_by_you);
        add(D::BASE_POWER, self.power_greater_than_base_power);
        add(D::ABILITIES, self.no_abilities);
        add(D::KEYWORDS, self.keyword.is_some() || self.no_abilities);
        add(D::EQUIPPED, self.equipped);
        add(D::ENCHANTED, self.enchanted || self.enchanted_by_you);
        add(D::MODIFIED, self.modified);
        add(D::TAPPED, self.tapped);
        add(
            D::COMBAT,
            self.in_combat
                || self.attacking
                || self.attacking_alone
                || self.blocking
                || self.blocked,
        );
        add(
            D::COUNTERS,
            !self.counters.is_unconstrained() || self.with_counter.is_some() || self.modified,
        );
        add(
            D::EXILED,
            matches!(
                r,
                Some(R::ExiledWithSourceName | R::SharesCardTypeWithExiledWithSource)
            ),
        );
        add(D::ADVENTURE, self.has_adventure);
        add(D::TOKEN, self.token);
        add(D::DAMAGE_TAKEN, self.was_dealt_damage_this_turn);
        add(D::DAMAGE_DEALT, self.has_dealt_damage_this_turn);
        add(D::COUNTERS_PUT, self.counter_put_by_you_this_turn.is_some());
        add(D::CREWED, self.crewed_source_this_turn);
        add(D::ATTACKS, self.attacked_this_turn);
        add(D::ENTRY, self.entered_this_turn);
        add(
            D::FROM_GRAVEYARD_MOVE,
            self.from_battlefield_this_turn || self.put_into_graveyard_this_turn,
        );
        add(D::DISCARDED, self.discarded_this_turn);
        add(
            D::GRAVEYARD_ARRIVAL,
            self.from_battlefield_this_turn
                || self.put_into_graveyard_this_turn
                || self.discarded_this_turn,
        );
        add(D::WARPED, self.warped);
        add(
            D::OTHER,
            self.untapped
                || self.play_keyword.is_some()
                || self.cast_with.is_some()
                || self.designation.is_some(),
        );
        add(
            D::BRANCH,
            !self.any_of.is_empty() || !self.none_of.is_empty(),
        );
        for child in self.any_of.iter().chain(&self.none_of) {
            d.0 |= child.domain.0;
        }
        d
    }
}

impl FastLeafMask {
    pub fn has(&self, flag: FastFlag) -> bool {
        self.flags & (1 << flag as u32) != 0
    }

    pub fn flags(&self) -> impl Iterator<Item = FastFlag> {
        let mut bits = self.flags;
        std::iter::from_fn(move || {
            if bits == 0 {
                return None;
            }
            let flag = FastFlag::ALL[bits.trailing_zeros() as usize];
            bits &= bits - 1;
            Some(flag)
        })
    }

    fn colors(&self) -> impl Iterator<Item = Color> + '_ {
        (0..=Color::Generic as u8)
            .map(Color::from_index)
            .filter(|c| self.colors & c.bit() != 0)
    }
}

impl From<WirePredicate> for CardPredicate {
    fn from(w: WirePredicate) -> Self {
        let domain = w.domain();
        let fast = FastLeafMask {
            flags: FastFlag::pack(&w),
            card_type: w.card_type,
            types_any: w.card_types_any.iter().copied().collect(),
            colors: w.colors_any.iter().fold(0, |bits, c| bits | c.bit()),
            subtype: w.subtype,
            named: w.named,
            keyword: w.keyword,
            supertype: w.supertype,
            with_counter: w.with_counter,
        };
        let mut leaves = Vec::new();
        if let Some(r) = w.source_relation {
            leaves.push(r.into());
        }
        for (prop, op, value) in [
            (Power, Ge, w.min_power),
            (Power, Le, w.max_power),
            (Toughness, Ge, w.min_toughness.map(i32::from)),
            (Toughness, Le, w.max_toughness.map(i32::from)),
            (Total, Le, w.max_power_plus_toughness.map(i32::from)),
            (ManaValue, Ge, w.min_mana_value.map(i32::from)),
            (ManaValue, Le, w.max_mana_value.map(i32::from)),
            (Colors, Ge, w.min_colors.map(i32::from)),
        ] {
            if let Some(n) = value {
                leaves.push(Compare(prop, op, Fixed(n)));
            }
        }
        leaves.extend(
            [
                (!w.counters.is_unconstrained()).then_some(Symbol::Counters(w.counters)),
                w.counter_put_by_you_this_turn.map(Symbol::CounterPut),
                w.designation.map(Symbol::Designation),
                w.play_keyword.map(Symbol::Play),
                w.cast_with.map(Symbol::Cast),
                w.has_mana_symbol.map(Symbol::ManaSymbol),
            ]
            .into_iter()
            .flatten()
            .map(Has),
        );
        if let Some(cost) = w.mana_cost {
            leaves.push(PredicateNode::Cost(cost));
        }
        let compat = (!fast
            .types_any
            .into_iter()
            .eq(w.card_types_any.iter().copied())
            || !fast.colors().eq(w.colors_any.iter().copied()))
        .then(|| {
            Box::new(PredicateWireCompat {
                types: w.card_types_any,
                colors: w.colors_any,
            })
        });
        let extra = (!leaves.is_empty()
            || !w.subtypes_any.is_empty()
            || !w.any_of.is_empty()
            || !w.none_of.is_empty()
            || compat.is_some())
        .then(|| {
            Arc::new(PredicateExtra {
                leaves,
                subtypes_any: w.subtypes_any,
                any_of: w.any_of,
                none_of: w.none_of,
                compat,
            })
        });
        Self {
            domain,
            fast,
            extra,
        }
    }
}

impl CardPredicate {
    /// Restore authoring order and wire spellings for serialization and descriptions.
    pub fn wire(&self) -> WirePredicate {
        let f = &self.fast;
        let mut w = WirePredicate {
            card_type: f.card_type,
            subtype: f.subtype,
            named: f.named,
            keyword: f.keyword,
            supertype: f.supertype,
            with_counter: f.with_counter,
            ..Default::default()
        };
        FastFlag::unpack(f.flags, &mut w);
        if let Some(compat) = self.extra.as_ref().and_then(|e| e.compat.as_ref()) {
            w.card_types_any = compat.types.clone();
            w.colors_any = compat.colors.clone();
        } else {
            w.card_types_any = f.types_any.into_iter().collect();
            w.colors_any = f.colors().collect();
        }
        if let Some(e) = &self.extra {
            w.subtypes_any = e.subtypes_any.clone();
            w.any_of = e.any_of.clone();
            w.none_of = e.none_of.clone();
            for node in &e.leaves {
                match *node {
                    Compare(Power, Ge, Fixed(n)) => w.min_power = Some(n),
                    Compare(Power, Le, Fixed(n)) => w.max_power = Some(n),
                    Compare(Toughness, Ge, Fixed(n)) => w.min_toughness = Some(n as u8),
                    Compare(Toughness, Le, Fixed(n)) => w.max_toughness = Some(n as u8),
                    Compare(Total, Le, Fixed(n)) => w.max_power_plus_toughness = Some(n as u8),
                    Compare(ManaValue, Ge, Fixed(n)) => w.min_mana_value = Some(n as u8),
                    Compare(ManaValue, Le, Fixed(n)) => w.max_mana_value = Some(n as u8),
                    Compare(Colors, Ge, Fixed(n)) => w.min_colors = Some(n as u8),
                    Has(Symbol::Counters(v)) => w.counters = v,
                    Has(Symbol::CounterPut(k)) => w.counter_put_by_you_this_turn = Some(k),
                    Has(Symbol::Designation(d)) => w.designation = Some(d),
                    Has(Symbol::Play(k)) => w.play_keyword = Some(k),
                    Has(Symbol::Cast(k)) => w.cast_with = Some(k),
                    Has(Symbol::ManaSymbol(c)) => w.has_mana_symbol = Some(c),
                    PredicateNode::Cost(ref cost) => w.mana_cost = Some(cost.clone()),
                    _ => w.source_relation = node.source_relation(),
                }
            }
        }
        w
    }
    /// Editing always recompiles the node and its transitive read mask.
    pub fn update(&mut self, edit: impl FnOnce(&mut WirePredicate)) {
        *self = self.with(edit);
    }

    pub fn with(&self, edit: impl FnOnce(&mut WirePredicate)) -> Self {
        let mut w = self.wire();
        edit(&mut w);
        w.into()
    }
    #[inline]
    pub fn reads(&self, domain: PredicateDomain) -> bool {
        self.domain.0 & domain.0 != 0
    }

    pub fn is_default(&self) -> bool {
        self.domain.0 == 0
    }

    pub fn only_card_types(&self) -> bool {
        self.domain.only(&[PredicateDomain::TYPES])
    }

    pub fn only_types_subtypes_and_colors(&self) -> bool {
        use PredicateDomain as D;
        self.domain
            .only(&[D::TYPES, D::SUBTYPES, D::COLORS, D::BRANCH])
    }

    pub fn only_type_line_and_colors(&self) -> bool {
        use PredicateDomain as D;
        self.domain
            .only(&[D::TYPES, D::SUBTYPES, D::COLORS, D::BRANCH, D::SUPERTYPES])
    }

    pub fn min_mana_value(&self) -> Option<u8> {
        self.leaves().iter().find_map(|node| match *node {
            Compare(ManaValue, Ge, Fixed(n)) => Some(n as u8),
            _ => None,
        })
    }

    pub fn requires_designation(&self) -> bool {
        self.leaves()
            .iter()
            .any(|n| matches!(n, Has(Symbol::Designation(_))))
    }

    pub fn requires_tapped(&self) -> bool {
        self.fast.has(FastFlag::Tapped)
    }
    /// Local leaves for partial observations. Only the domain includes child reads.
    pub fn fast(&self) -> &FastLeafMask {
        &self.fast
    }

    pub fn leaves(&self) -> &[PredicateNode] {
        self.extra.as_ref().map_or(&[], |e| &e.leaves)
    }
    /// The prepared layer lookup may skip evaluation only for exactly
    /// "a creature with any of these subtypes".
    pub fn creature_subtypes_only(&self) -> Option<&[SubtypeId]> {
        let e = self.extra.as_ref()?;
        (self.fast == Self::creature().fast
            && e.leaves.is_empty()
            && e.any_of.is_empty()
            && e.none_of.is_empty()
            && !e.subtypes_any.is_empty())
        .then_some(&e.subtypes_any)
    }

    pub fn sole_subtype(&self) -> Option<&str> {
        self.fast
            .subtype
            .as_deref()
            .filter(|_| self.extra.is_none() && self.domain.only(&[PredicateDomain::SUBTYPES]))
    }

    pub fn source_relation(&self) -> Option<SourceRelation> {
        self.leaves().first()?.source_relation()
    }

    pub fn subtypes_any(&self) -> &[SubtypeId] {
        self.extra.as_ref().map_or(&[], |e| &e.subtypes_any)
    }

    pub fn any_of(&self) -> &[Self] {
        self.extra.as_ref().map_or(&[], |e| &e.any_of)
    }

    pub fn none_of(&self) -> &[Self] {
        self.extra.as_ref().map_or(&[], |e| &e.none_of)
    }

    pub fn matches_card_types(&self, has: impl Fn(CardType) -> bool) -> bool {
        self.fast.card_type.is_none_or(&has)
            && (self.fast.types_any.is_empty() || self.fast.types_any.into_iter().any(has))
    }

    pub fn matches_subtypes(&self, subtypes: &[SubtypeId], all: bool) -> bool {
        let has = |s: SubtypeId| subtypes.contains(&s) || (all && s.is_creature_type());
        self.fast.subtype.is_none_or(has)
            && (self.subtypes_any().is_empty() || self.subtypes_any().iter().copied().any(has))
    }

    pub fn accepts_name<T>(&self, name: T) -> bool
    where
        NameId: PartialEq<T>,
    {
        self.fast.named.is_none_or(|n| !n.is_empty() && n == name)
    }

    pub fn card_type(card_type: CardType) -> Self {
        WirePredicate {
            card_type: Some(card_type),
            ..Default::default()
        }
        .into()
    }

    pub fn land() -> Self {
        Self::card_type(CardType::Land)
    }

    /// Chainable: also requires this graveyard appearance was discarded this turn.
    pub fn discarded_this_turn(self) -> Self {
        self.with(|w| w.discarded_this_turn = true)
    }

    pub fn nonland() -> Self {
        Self::excluding(Self::land())
    }

    pub fn creature() -> Self {
        Self::card_type(CardType::Creature)
    }

    pub fn permanent() -> Self {
        WirePredicate {
            card_types_any: vec![
                CardType::Artifact,
                CardType::Battle,
                CardType::Creature,
                CardType::Enchantment,
                CardType::Land,
                CardType::Planeswalker,
            ],
            ..Default::default()
        }
        .into()
    }

    pub fn creature_or_planeswalker() -> Self {
        WirePredicate {
            card_types_any: vec![CardType::Creature, CardType::Planeswalker],
            ..Default::default()
        }
        .into()
    }

    pub fn instant_or_sorcery() -> Self {
        WirePredicate {
            card_types_any: vec![CardType::Instant, CardType::Sorcery],
            ..Default::default()
        }
        .into()
    }

    /// "colorless": no color at all (CR 105.2c).
    pub fn colorless() -> Self {
        Self::excluding(
            WirePredicate {
                colors_any: Color::COLORS.to_vec(),
                ..Default::default()
            }
            .into(),
        )
    }

    pub fn noncreature() -> Self {
        Self::excluding(Self::creature())
    }

    pub fn basic_land() -> Self {
        WirePredicate {
            card_type: Some(CardType::Land),
            supertype: Some("basic".into()),
            ..Default::default()
        }
        .into()
    }

    pub fn nonbasic_land() -> Self {
        WirePredicate {
            card_type: Some(CardType::Land),
            ..Self::nonbasic().wire()
        }
        .into()
    }

    /// An Army creature, the permanents an amass chooses among (CR 701.47a).
    pub fn army_creature() -> Self {
        WirePredicate {
            subtype: Some("Army".into()),
            ..Self::creature().wire()
        }
        .into()
    }

    pub fn subtype(subtype: &str) -> Self {
        WirePredicate {
            subtype: Some(subtype.into()),
            ..Default::default()
        }
        .into()
    }

    pub fn keyword(keyword: Keyword) -> Self {
        WirePredicate {
            keyword: Some(keyword),
            ..Default::default()
        }
        .into()
    }

    pub fn supertype(supertype: &str) -> Self {
        WirePredicate {
            supertype: Some(supertype.into()),
            ..Default::default()
        }
        .into()
    }

    pub fn token() -> Self {
        WirePredicate {
            token: true,
            ..Default::default()
        }
        .into()
    }

    pub fn nontoken() -> Self {
        Self::excluding(Self::token())
    }

    pub fn nonbasic() -> Self {
        Self::excluding(Self::supertype("basic"))
    }

    pub fn nonlegendary() -> Self {
        Self::excluding(Self::supertype("legendary"))
    }

    pub fn excluding(excluded: Self) -> Self {
        Self::default().and_not(excluded)
    }

    pub fn and_not(self, excluded: Self) -> Self {
        self.with(|w| w.none_of.push(excluded))
    }

    /// Capture the source's choice before evaluating without a source (CR 607.2d).
    pub fn bind_chosen_subtype(&self, chosen: Option<&ValueChoice>) -> Option<Self> {
        let ValueChoice::CreatureType(name) = chosen? else {
            return None;
        };
        if self.source_relation() != Some(SourceRelation::ChosenSubtype)
            || self.fast.subtype.is_some()
        {
            return None;
        }
        Some(
            WirePredicate {
                source_relation: None,
                subtype: Some(name.as_str().into()),
                ..self.wire()
            }
            .into(),
        )
    }

    pub fn with_source(self, relation: SourceRelation) -> Self {
        self.with(|w| w.source_relation = Some(relation))
    }

    pub fn namesake() -> Self {
        Self::default().with_source(SourceRelation::Namesake)
    }
}

/// Facts supplied by an appearance. Expensive layer reads stay lazy.
pub trait PredicateTarget {
    fn types(&self) -> CardTypeSet;
    fn subtypes(&self) -> (&[SubtypeId], bool);
    fn colors(&self) -> u8;
    fn name(&self) -> NameId;
    fn object(&self) -> Option<ObjectId>;
    fn mana_value(&self) -> u8;
    fn mana_cost(&self) -> Option<&ManaCost>;
    fn pt(&self) -> (i32, i32);
    fn has(&self, symbol: Symbol, source: Option<&PredicateSource<'_>>) -> bool;
    fn status(&self, flag: FastFlag, source: Option<&PredicateSource<'_>>) -> bool;
}

pub struct PrintedTarget<'a> {
    pub face: &'a PrintedCharacteristics,
    pub kind: ObjectKind,
    pub candidate: Option<ObjectId>,
    pub mana_value: u8,
    pub pt: (i32, i32),
    pub added_colors: u8,
    pub arrival: Option<GraveyardArrival>,
    pub warped: bool,
    pub has_counter: &'a dyn Fn(CounterKind) -> bool,
}
impl<'a> PrintedTarget<'a> {
    pub fn new(face: &'a PrintedCharacteristics, kind: ObjectKind) -> Self {
        Self {
            face,
            kind,
            candidate: None,
            mana_value: face.mana_cost.as_ref().map_or(0, |c| c.mana_value),
            pt: (face.power.unwrap_or(0), face.toughness.unwrap_or(0)),
            added_colors: 0,
            arrival: None,
            warped: false,
            has_counter: &|_| false,
        }
    }
}
impl PredicateTarget for PrintedTarget<'_> {
    fn types(&self) -> CardTypeSet {
        self.face.types.types
    }
    fn subtypes(&self) -> (&[SubtypeId], bool) {
        (&self.face.subtypes, self.face.has_all_creature_types())
    }
    fn colors(&self) -> u8 {
        self.face.color_bits() | self.added_colors
    }
    fn name(&self) -> NameId {
        self.face.name
    }
    fn object(&self) -> Option<ObjectId> {
        self.candidate
    }
    fn mana_value(&self) -> u8 {
        self.mana_value
    }
    fn mana_cost(&self) -> Option<&ManaCost> {
        self.face.mana_cost.as_ref()
    }
    fn pt(&self) -> (i32, i32) {
        self.pt
    }
    fn has(&self, symbol: Symbol, _: Option<&PredicateSource<'_>>) -> bool {
        match symbol {
            Symbol::Name(n) => !n.is_empty() && self.face.matches_name(|name| name == n),
            Symbol::Counter(k) => (self.has_counter)(k),
            Symbol::Counters(p) => p != CounterPresence::Present,
            Symbol::Keyword(k) => self.face.keywords.has(k),
            Symbol::Supertype(s) => self.face.supertypes.mask().contains(s),
            Symbol::Play(k) => self.face.has_play_keyword(k),
            Symbol::Cast(_) | Symbol::Designation(_) | Symbol::CounterPut(_) => false,
            Symbol::ManaSymbol(c) => self
                .mana_cost()
                .is_some_and(|cost| cost.symbols_of(&[c].into()) > 0),
        }
    }
    fn status(&self, flag: FastFlag, _: Option<&PredicateSource<'_>>) -> bool {
        use FastFlag::*;
        match flag {
            InCombat => true, // This restriction applies only to permanents.
            Token => self.kind == ObjectKind::Token,
            FromBattlefield => self.arrival == Some(GraveyardArrival::Battlefield),
            Graveyard => self.arrival.is_some(),
            Discarded => self.arrival == Some(GraveyardArrival::Discarded),
            Warped => self.warped,
            Adventure => self.face.has_adventure(),
            NoAbilities => !self.face.has_abilities(),
            _ => false,
        }
    }
}

impl RelKind {
    fn matches(self, t: &impl PredicateTarget, source: &PredicateSource<'_>) -> bool {
        let name = t.name();
        match self {
            Self::Other => source.object.is_none_or(|own| t.object() != Some(own)),
            Self::This => t.object().is_some() && t.object() == source.object,
            Self::Namesake => !name.is_empty() && name == source.name,
            Self::ChosenColor => {
                matches!(source.chosen, Some(ValueChoice::Color(c)) if t.colors() & c.bit() != 0)
            }
            Self::ChosenSubtype => matches!(source.chosen, Some(ValueChoice::CreatureType(s)) if {
                let (subtypes, all) = t.subtypes();
                subtypes.iter().any(|id| id == s) || (all && crate::subtype::is_creature_type(s))
            }),
            Self::ChosenCardType => {
                matches!(source.chosen, Some(ValueChoice::CardType(ty)) if t.types().contains(ty))
            }
            Self::ChosenName => {
                matches!(source.chosen, Some(ValueChoice::CardName(n)) if !name.is_empty() && name == n.as_str())
            }
            Self::ExiledWithSourceName => {
                !name.is_empty() && source.exiled_name.is_some_and(|f| f(name))
            }
            Self::SharesCardTypeWithExiledWithSource => source
                .exiled_card_types
                .is_some_and(|f| f().types.intersection(&t.types()).next().is_some()),
            Self::SharesNoLandTypeWithYourLands => {
                debug_assert!(
                    false,
                    "SharesNoLandTypeWithYourLands is read only through \
                     Game::captured_selection_predicate during a resolving selection"
                );
                false
            }
            Self::NamesakeOfLegendaryYouControl => {
                !name.is_empty() && source.legendary_name_you_control.is_some_and(|f| f(name))
            }
            Self::NamesakeOfTokenYouControl => {
                !name.is_empty() && source.token_name_you_control.is_some_and(|f| f(name))
            }
            Self::SharesColorWithSource => source.colors & t.colors() & 0b11111 != 0,
        }
    }
}

impl PredicateNode {
    fn matches(&self, t: &impl PredicateTarget, source: Option<&PredicateSource<'_>>) -> bool {
        match *self {
            Relation(r) => source.is_some_and(|s| r.matches(t, s)),
            Has(symbol) => t.has(symbol, source),
            PredicateNode::Cost(ref expected) => {
                t.mana_cost().is_some_and(|cost| expected.matches(cost))
            }
            Compare(prop, op, rhs) => {
                let right = match rhs {
                    Fixed(n) => Some(n),
                    SourcePower => source.and_then(|s| s.power),
                    ManaSpent => source.and_then(|s| s.mana_spent),
                    ChosenNumber => {
                        return matches!(source.and_then(|s| s.chosen), Some(ValueChoice::Number(n)) if u32::from(t.mana_value()) == *n)
                    }
                    ChosenParity => {
                        return matches!(source.and_then(|s| s.chosen), Some(ValueChoice::Parity(p)) if Parity::of(u32::from(t.mana_value())) == *p)
                    }
                };
                right.is_some_and(|n| {
                    op.test(
                        match prop {
                            Power => t.pt().0,
                            Toughness => t.pt().1,
                            Total => {
                                let (p, t) = t.pt();
                                p + t
                            }
                            ManaValue => i32::from(t.mana_value()),
                            Colors => t.colors().count_ones() as i32,
                        },
                        n,
                    )
                })
            }
        }
    }
}

impl CardPredicate {
    // Check before short-circuiting, including under exclusions and later alternatives.
    fn source_available(&self, source: Option<&PredicateSource<'_>>) -> bool {
        source.is_some() || !self.reads(PredicateDomain::SOURCE)
    }

    pub fn matches_printed_spell(
        &self,
        candidate: Option<ObjectId>,
        face: &PrintedCharacteristics,
        kind: ObjectKind,
        source: Option<&PredicateSource<'_>>,
        added_colors: u8,
    ) -> bool {
        self.matches(
            &PrintedTarget {
                candidate,
                added_colors,
                ..PrintedTarget::new(face, kind)
            },
            source,
        )
    }

    pub fn matches(&self, t: &impl PredicateTarget, source: Option<&PredicateSource<'_>>) -> bool {
        let available = self.source_available(source);
        debug_assert!(
            available,
            "source-relative predicate needs a source: {self:?}"
        );
        available
            && self.matches_node(&|p| {
                let f = &p.fast;
                if !p.matches_types(t.types(), || t.subtypes(), || t.colors())
                    || !f.named.is_none_or(|n| t.has(Symbol::Name(n), source))
                    || !f.keyword.is_none_or(|k| t.has(Symbol::Keyword(k), source))
                    || !f
                        .supertype
                        .is_none_or(|s| t.has(Symbol::Supertype(s), source))
                    || !f
                        .with_counter
                        .is_none_or(|k| t.has(Symbol::Counter(k), source))
                {
                    return false;
                }
                for flag in f.flags() {
                    if !match flag {
                        FastFlag::EvenManaValue => t.mana_value().is_multiple_of(2),
                        FastFlag::HasX => t.mana_cost().is_some_and(|c| c.x > 0),
                        FastFlag::ToughnessGreaterThanPower => {
                            let (p, t) = t.pt();
                            t > p
                        }
                        _ => t.status(flag, source),
                    } {
                        return false;
                    }
                }
                p.leaves().iter().all(|leaf| leaf.matches(t, source))
            })
    }
    fn matches_node(&self, test: &impl Fn(&Self) -> bool) -> bool {
        test(self)
            && self.extra.as_ref().is_none_or(|e| {
                let matches = |p: &Self| p.matches_node(test);
                (e.any_of.is_empty() || e.any_of.iter().any(matches))
                    && !e.none_of.iter().any(matches)
            })
    }
    fn matches_types<'a>(
        &self,
        types: CardTypeSet,
        subtypes: impl FnOnce() -> (&'a [SubtypeId], bool),
        colors: impl FnOnce() -> u8,
    ) -> bool {
        let f = &self.fast;
        f.card_type.is_none_or(|ty| types.contains(&ty))
            && (f.types_any.is_empty() || f.types_any.intersection(&types).next().is_some())
            && (f.colors == 0 || f.colors & colors() != 0)
            && ((f.subtype.is_none() && self.subtypes_any().is_empty()) || {
                let (ids, all) = subtypes();
                self.matches_subtypes(ids, all)
            })
    }
    pub(crate) fn matches_spending(
        &self,
        types: CardTypeSet,
        subtypes: &[SubtypeId],
        all: bool,
        colors: u8,
    ) -> bool {
        let valid = self.only_types_subtypes_and_colors();
        debug_assert!(valid);
        valid && self.matches_node(&|p| p.matches_types(types, || (subtypes, all), || colors))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{CardTypes, Keywords};

    fn matches(predicate: &CardPredicate, kind: ObjectKind, flying: bool) -> bool {
        let creature = PrintedCharacteristics {
            name: "Test creature".into(),
            types: CardTypes::new([CardType::Creature]),
            subtypes: vec!["Angel".into()],
            keywords: if flying {
                Keywords::of(&[Keyword::Flying])
            } else {
                Default::default()
            },
            ..Default::default()
        };
        predicate.matches_printed_spell(None, &creature, kind, None, 0)
    }

    #[test]
    fn predicate_preserves_noncanonical_lists_and_distinct_damage_reads() {
        use PredicateDomain as D;
        let w = WirePredicate {
            card_type: Some(CardType::Creature),
            card_types_any: vec![CardType::Artifact, CardType::Creature, CardType::Creature],
            colors_any: vec![Color::Green, Color::White, Color::Green],
            was_dealt_damage_this_turn: true,
            ..Default::default()
        };
        let received = CardPredicate::from(w.clone());
        assert_eq!(received.wire(), w);
        assert_eq!(
            serde_json::to_string(&received).unwrap(),
            r#"{"colors_any":["Green","White","Green"],"card_type":"Creature","card_types_any":["Artifact","Creature","Creature"],"subtype":null,"max_power":null,"dealt_damage_this_turn":true,"min_mana_value":null}"#
        );
        let mut outer = CardPredicate::excluding(received);
        assert!(outer.reads(D::DAMAGE_TAKEN));
        assert!(!outer.reads(D::DAMAGE_DEALT));
        outer.update(|w| {
            w.none_of[0].update(|child| {
                child.was_dealt_damage_this_turn = false;
                child.has_dealt_damage_this_turn = true;
            })
        });
        assert!(!outer.reads(D::DAMAGE_TAKEN));
        assert!(outer.reads(D::DAMAGE_DEALT));
    }

    #[test]
    fn predicate_source_bounds_survive_nested_alternatives() {
        use PredicateDomain as D;
        use SourceRelation as R;
        let printing = PrintedCharacteristics::default();
        let target = PrintedTarget {
            mana_value: 4,
            pt: (3, 5),
            ..PrintedTarget::new(&printing, ObjectKind::Card)
        };
        let mut source = PredicateSource {
            name: NameId::EMPTY,
            chosen: None,
            exiled_name: None,
            exiled_card_types: None,
            legendary_name_you_control: None,
            token_name_you_control: None,
            power: Some(4),
            controller: None,
            object: None,
            mana_spent: Some(3),
            colors: 0,
        };
        for (relation, expected) in [
            (R::PowerGreaterThanSource, false),
            (R::PowerAtMostSource, true),
            (R::PowerLessThanSource, true),
            (R::ManaValueAtMostSourcePower, true),
            (R::ManaValueEqualsSourcePower, true),
            (R::ManaValueAtMostManaSpentToCast, false),
        ] {
            let leaf = CardPredicate::default().with_source(relation);
            assert_eq!(leaf.wire().source_relation, Some(relation));
            let p = CardPredicate::default().with(|w| w.any_of = vec![CardPredicate::land(), leaf]);
            assert!(p.reads(D::SOURCE));
            assert_eq!(
                p.reads(D::MANA_SPENT),
                relation == R::ManaValueAtMostManaSpentToCast
            );
            assert_ne!(p.reads(D::SOURCE_POWER), p.reads(D::MANA_SPENT));
            assert_eq!(p.matches(&target, Some(&source)), expected, "{relation:?}");
        }
        let parity = CardPredicate::default().with_source(R::ChosenParity);
        source.chosen = Some(&ValueChoice::Parity(Parity::Even));
        assert!(parity.matches(&target, Some(&source)));
        let number = CardPredicate::default().with_source(R::ManaValueEqualsChosenNumber);
        source.chosen = Some(&ValueChoice::Number(260));
        assert!(!number.matches(&target, Some(&source)));
        source.chosen = Some(&ValueChoice::Number(4));
        assert!(number.matches(&target, Some(&source)));
        let combat = CardPredicate::default().with(|w| w.in_combat = true);
        assert!(combat.matches(&target, None));
        assert!(!combat.with(|w| w.blocked = true).matches(&target, None));
    }

    #[test]
    fn printed_spell_predicates_share_printed_and_added_colors() {
        let printing = PrintedCharacteristics {
            mana_cost: Some(ManaCost::parse("{U}")),
            ..Default::default()
        };
        let source = PredicateSource {
            name: "Painter's Servant".into(),
            chosen: Some(&ValueChoice::Color(Color::Red)),
            exiled_name: None,
            exiled_card_types: None,
            legendary_name_you_control: None,
            token_name_you_control: None,
            power: None,
            controller: None,
            object: None,
            mana_spent: None,
            colors: 0,
        };
        let predicate = CardPredicate::default()
            .with_source(SourceRelation::ChosenColor)
            .with(|fields| {
                fields.colors_any = vec![Color::Red];
                fields.min_colors = Some(2);
            });
        let matches = |added| {
            predicate.matches_printed_spell(None, &printing, ObjectKind::Card, Some(&source), added)
        };
        assert!(matches(Color::Red.bit()));
        assert!(!matches(Color::Blue.bit()));
        assert!(!matches(Color::Green.bit()));
    }

    fn exact(text: &str) -> CardPredicate {
        CardPredicate::default().with(|fields| {
            fields.mana_cost = Some(PrintedManaCost(Box::new(ManaCost::parse(text))))
        })
    }

    #[test]
    fn exact_cost_matches_printed_symbols_only() {
        let costs = [
            "{0}", "{1}", "{X}", "{U}", "{C}", "{W/P}", "{U/B}", "{2/W}", "{W}", "{2}",
        ];
        for text in costs {
            let predicate = exact(text);
            let json = serde_json::to_string(&predicate).unwrap();
            let decoded: CardPredicate = serde_json::from_str(&json).unwrap();
            assert_eq!(decoded, predicate);
            assert!(!decoded.only_types_subtypes_and_colors());
            for candidate in costs.into_iter().map(Some).chain([None]) {
                let card = PrintedCharacteristics {
                    mana_cost: candidate.map(ManaCost::parse),
                    ..Default::default()
                };
                assert_eq!(
                    decoded.matches_printed_spell(None, &card, ObjectKind::Card, None, 0),
                    candidate == Some(text),
                    "{text} vs {candidate:?}"
                );
            }
        }
        assert!(!CardPredicate::default().reads(PredicateDomain::MANA_COST));
    }

    #[test]
    fn exact_cost_identity_and_legacy_predicates() {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let hash = |p: &CardPredicate| {
            let mut h = DefaultHasher::new();
            p.hash(&mut h);
            h.finish()
        };
        let a = exact("{1}");
        let b = exact("{1}");
        assert_eq!(a.cmp(&b), std::cmp::Ordering::Equal);
        assert_eq!(hash(&a), hash(&b));
        assert!(exact("{0}") < a);

        let empty = CardPredicate::default();
        assert_eq!(
            serde_json::to_string(&empty).unwrap(),
            r#"{"card_type":null,"card_types_any":[],"subtype":null,"max_power":null,"min_mana_value":null}"#
        );
        let legacy: CardPredicate = serde_json::from_str(r#"{"subtype":"Army"}"#).unwrap();
        let mut predicates = [legacy, empty.clone(), CardPredicate::subtype("Angel")];
        predicates.sort();
        assert_eq!(
            predicates,
            [
                empty,
                CardPredicate::subtype("Angel"),
                CardPredicate::subtype("Army")
            ]
        );
    }

    #[cfg(feature = "authoring")]
    #[test]
    fn exact_cost_search_round_trips() {
        use crate::authoring::{Authoring, Json};
        let authored = Json::parse(
            r#"{"any_of":[{"mana_cost":"{0}"},{"mana_cost":"{1}"}],"card_type":"Artifact"}"#,
        )
        .unwrap();
        let predicate =
            CardPredicate::from_json(authored.clone(), &mut Default::default()).unwrap();
        assert_eq!(predicate.to_json(), authored);
    }

    #[test]
    fn mana_symbol_predicate_counts_symbols_independently_of_color() {
        let predicate =
            CardPredicate::default().with(|fields| fields.has_mana_symbol = Some(Color::Blue));
        assert!(!predicate.only_types_subtypes_and_colors());
        for (mana_cost, color_override, expected) in [
            (Some("{1}{U}"), Some(Default::default()), true),
            (Some("{R}"), Some([Color::Blue].into()), false),
            (Some("{U/R}"), None, true),
            (Some("{2/U}"), None, true),
            (Some("{U/P}"), None, true),
            (None, Some([Color::Blue].into()), false),
        ] {
            let printing = PrintedCharacteristics {
                mana_cost: mana_cost.map(ManaCost::parse),
                color_override,
                ..Default::default()
            };
            let blue_symbols = printing
                .mana_cost
                .as_ref()
                .map_or(0, |cost| cost.symbols_of(&[Color::Blue].into()));
            assert_eq!(blue_symbols > 0, expected, "{mana_cost:?}");
            assert_eq!(
                predicate.matches_printed_spell(None, &printing, ObjectKind::Card, None, 0),
                expected,
                "{mana_cost:?}"
            );
        }
    }

    #[test]
    fn predicate_negates_atoms_and_conjunctions_inside_alternatives() {
        let ground_creature =
            CardPredicate::creature().and_not(CardPredicate::keyword(Keyword::Flying));
        let token_angel = CardPredicate::subtype("Angel").with(|fields| fields.token = true);
        let predicate = CardPredicate::excluding(
            CardPredicate::keyword(Keyword::Flying).with(|w| w.token = true),
        )
        .with(|w| w.any_of = vec![ground_creature, token_angel]);
        assert!(matches(&predicate, ObjectKind::Card, false));
        assert!(matches(&predicate, ObjectKind::Token, false));
        assert!(!matches(&predicate, ObjectKind::Card, true));
        assert!(!matches(&predicate, ObjectKind::Token, true));
    }

    #[test]
    fn predicate_namesake_and_entry_choice_have_distinct_absence_semantics() {
        let source = Some(PredicateSource {
            name: "".into(),
            chosen: None,
            exiled_name: None,
            exiled_card_types: None,
            legendary_name_you_control: None,
            token_name_you_control: None,
            power: None,
            controller: None,
            object: None,
            mana_spent: None,
            colors: 0,
        });
        let printing = PrintedCharacteristics::default();
        let matches = |p: CardPredicate| {
            p.matches_printed_spell(None, &printing, ObjectKind::Card, source.as_ref(), 0)
        };
        assert!(!matches(CardPredicate::namesake()));
        let chosen = CardPredicate::default().with_source(SourceRelation::ChosenSubtype);
        assert!(!matches(chosen.clone()));
        assert!(matches(CardPredicate::excluding(chosen)));
    }

    #[test]
    fn off_battlefield_counter_matches_inside_exclusions() {
        let predicate = CardPredicate::excluding(
            CardPredicate::default().with(|fields| fields.with_counter = Some(CounterKind::Void)),
        );
        let matches = |held| {
            predicate.matches(
                &PrintedTarget {
                    has_counter: &|kind| Some(kind) == held,
                    ..PrintedTarget::new(&PrintedCharacteristics::default(), ObjectKind::Card)
                },
                None,
            )
        };
        assert!(matches(None));
        assert!(!matches(Some(CounterKind::Void)));
    }

    #[test]
    fn predicate_graveyard_arrival_composes_in_alternatives_and_exclusions() {
        let predicate = CardPredicate::excluding(
            CardPredicate::default().with(|fields| fields.from_battlefield_this_turn = true),
        )
        .with(|fields| {
            fields.any_of = vec![
                CardPredicate::default().with(|fields| fields.put_into_graveyard_this_turn = true),
                CardPredicate::token(),
            ]
        });
        let printing = PrintedCharacteristics::default();
        let matches = |arrival| {
            predicate.matches(
                &PrintedTarget {
                    arrival,
                    ..PrintedTarget::new(&printing, ObjectKind::Card)
                },
                None,
            )
        };
        assert!(!matches(None));
        assert!(matches(Some(GraveyardArrival::Other)));
        assert!(matches(Some(GraveyardArrival::Discarded)));
        assert!(!matches(Some(GraveyardArrival::Battlefield)));
    }

    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "source-relative predicate needs a source")]
    fn rules_predicate_checks_direct_source_before_other_fields() {
        matches(
            &CardPredicate::namesake().with(|fields| fields.card_type = Some(CardType::Land)),
            ObjectKind::Card,
            false,
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "source-relative predicate needs a source")]
    fn rules_predicate_checks_source_in_later_alternative() {
        matches(
            &CardPredicate::default().with(|fields| {
                fields.any_of = vec![CardPredicate::creature(), CardPredicate::namesake()]
            }),
            ObjectKind::Card,
            false,
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "source-relative predicate needs a source")]
    fn rules_predicate_checks_source_in_exclusion() {
        matches(
            &CardPredicate::excluding(CardPredicate::namesake()),
            ObjectKind::Card,
            false,
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "read only through Game::captured_selection_predicate")]
    fn land_type_relation_is_read_only_by_a_resolving_selection() {
        let land = PrintedCharacteristics {
            name: "Test land".into(),
            types: CardTypes::new([CardType::Land]),
            subtypes: vec!["Forest".into()],
            ..Default::default()
        };
        let source = PredicateSource {
            name: "Asker".into(),
            chosen: None,
            exiled_name: None,
            exiled_card_types: None,
            legendary_name_you_control: None,
            token_name_you_control: None,
            power: None,
            controller: None,
            object: None,
            mana_spent: None,
            colors: 0,
        };
        CardPredicate::default()
            .with_source(SourceRelation::SharesNoLandTypeWithYourLands)
            .matches_printed_spell(None, &land, ObjectKind::Card, Some(&source), 0);
    }

    #[test]
    fn printed_spell_predicate_uses_candidate_object_identity() {
        let printing = PrintedCharacteristics::default();
        let source_id = ObjectId::in_slot(7, 1);
        let other_id = ObjectId::in_slot(7, 2);
        let source = PredicateSource {
            name: "Asker".into(),
            chosen: None,
            exiled_name: None,
            exiled_card_types: None,
            legendary_name_you_control: None,
            token_name_you_control: None,
            power: None,
            controller: None,
            object: Some(source_id),
            mana_spent: None,
            colors: 0,
        };
        let this = CardPredicate::default().with_source(SourceRelation::This);
        let other = CardPredicate::default().with_source(SourceRelation::Other);
        assert!(this.matches_printed_spell(
            Some(source_id),
            &printing,
            ObjectKind::Card,
            Some(&source),
            0
        ));
        assert!(!this.matches_printed_spell(
            Some(other_id),
            &printing,
            ObjectKind::Card,
            Some(&source),
            0
        ));
        assert!(!this.matches_printed_spell(None, &printing, ObjectKind::Card, Some(&source), 0));
        assert!(!other.matches_printed_spell(
            Some(source_id),
            &printing,
            ObjectKind::Card,
            Some(&source),
            0
        ));
        assert!(other.matches_printed_spell(
            Some(other_id),
            &printing,
            ObjectKind::Card,
            Some(&source),
            0
        ));
    }

    #[test]
    fn predicate_rejects_missing_source_under_negation() {
        let excluded = CardPredicate::default().with_source(SourceRelation::ChosenSubtype);
        let predicate = CardPredicate::excluding(excluded);
        assert!(!predicate.source_available(None));
        assert!(predicate.source_available(Some(&PredicateSource {
            name: "".into(),
            chosen: None,
            exiled_name: None,
            exiled_card_types: None,
            legendary_name_you_control: None,
            token_name_you_control: None,
            power: None,
            controller: None,
            object: None,
            mana_spent: None,
            colors: 0,
        })));
        if !cfg!(debug_assertions) {
            assert!(!matches(&predicate, ObjectKind::Card, false));
        }
    }
}
