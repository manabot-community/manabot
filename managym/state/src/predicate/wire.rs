// compatibility: remove in 0.5.0 (engine-refactor)
// Keep the original type name for Walk field owners. Field order also
// determines catalog bytes, token streams, hashing and lexical order.
use super::*;

#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
#[serde(default)]
#[author(default)]
pub struct CardPredicate {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_relation: Option<SourceRelation>,
    /// "named [name]": the object's name as it is (or last was) equals this
    /// one (CR 201.2). An empty name names nothing (CR 201.2a).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub named: Option<NameId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyword: Option<Keyword>,
    /// "with no counters on it" or "with counters on it" (CR 122.1). Only
    /// battlefield permanents carry counters, so card-only matching ignores
    /// `Absent` and refuses `Present`. Serialized under its original
    /// `no_counters` key so existing programs keep their tokens.
    #[serde(
        rename = "no_counters",
        skip_serializing_if = "CounterPresence::is_unconstrained"
    )]
    pub counters: CounterPresence,
    /// An attacking or blocking creature (CR 506.4); only battlefield
    /// permanents are in combat, so card-only matching ignores it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub in_combat: bool,
    /// "attacking alone" (CR 506.5): the only creature still attacking.
    /// Battlefield-only, like `in_combat`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub attacking_alone: bool,
    /// "blocking" (CR 506.4, 509.1g): a creature recorded as blocking,
    /// including one whose attacker left combat. Battlefield-only.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub blocking: bool,
    /// "blocked" (CR 509.1h): an attacking creature that has been blocked,
    /// even after every blocker left combat. Battlefield-only.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub blocked: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub token: bool,
    /// "with a [kind] counter on it": a permanent, or one as it last
    /// existed. Card-only matching refuses it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub with_counter: Option<CounterKind>,
    /// "attacking": all currently attacking permanents, including those put in attacking.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub attacking: bool,
    /// "attacking you" (CR 506.3, 508.1b): attacking the asking source's
    /// controller itself, not a planeswalker or battle they control.
    /// Battlefield-only; needs a source with a controller.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub attacking_you: bool,
    /// "tapped": only permanents are tapped.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub tapped: bool,
    /// "untapped" (CR 701.26): only permanents that are not tapped.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub untapped: bool,
    /// "Face-down" is a permanent status (CR 110.5, 708.2).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub face_down: bool,
    /// "That entered this turn": the exact battlefield incarnation (CR 400.7).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub entered_this_turn: bool,
    /// "card in a graveyard that was put there from the battlefield this
    /// turn" (Brought Back): game history, so card-only matching refuses it
    /// and the game supplies the arrival history.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub from_battlefield_this_turn: bool,
    /// "card in a graveyard that was put there this turn" from any zone
    /// (Abyssal Harvester): answered by the game from turn history.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub put_into_graveyard_this_turn: bool,
    /// "card in a graveyard that its owner discarded this turn" (mayhem,
    /// CR 702.187a): the exact graveyard appearance, from turn history.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub discarded_this_turn: bool,
    /// "a warped card you own in exile" (CR 702.185b): a card in exile that
    /// warp's delayed trigger exiled. The game answers from its play grant.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub warped: bool,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub subtypes_any: Box<[SubtypeId]>,
    /// Has at least one of these colors ("white or blue"), as its
    /// characteristics are now (layer 5).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub colors_any: Vec<Color>,
    /// "multicolored" is two or more colors (CR 105.2b), as its
    /// characteristics are now (layer 5).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_colors: Option<u8>,
    /// Exact printed symbols. A card with no mana cost cannot match even {0}.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mana_cost: Option<PrintedManaCost>,
    /// Has a mana-cost symbol of this color, including hybrid and Phyrexian.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_mana_symbol: Option<Color>,
    /// CR 106.7: a battlefield permanent that could produce this type of
    /// mana, ignoring whether its costs can be paid now. `Generic` is not a type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub could_produce: Option<Color>,
    /// The mana cost contains X, regardless of its announced value.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_x_in_mana_cost: bool,
    /// "has an Adventure" (CR 716.2): the card, permanent, or spell carries
    /// an Adventure's alternative characteristics. An Adventure spell on the
    /// stack uses those characteristics instead, so it has none (CR 716.4).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_adventure: bool,
    /// Has no abilities after continuous effects are applied (CR 113.12, 613.1f).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_abilities: bool,
    /// Has the disguise ability (CR 702.168a) after continuous effects, so a
    /// creature that lost all abilities does not match.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_disguise: bool,
    /// Has an unearth ability (CR 702.84a) after continuous effects, so a
    /// permanent that lost all abilities (CR 613.1f) does not match.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_unearth: bool,
    /// Has an activated ability (CR 602.1), mana abilities included
    /// (CR 605.1a), after continuous effects on the battlefield and as
    /// printed elsewhere.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_activated_ability: bool,
    /// A face-up card with this keyword ability that plays it ("card with
    /// flashback", "card with warp"). Only cards outside the battlefield can
    /// match.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play_keyword: Option<PlayKeyword>,
    /// "cast for its warp cost": the permanent's own cast paid that keyword's
    /// cost (CR 400.7d, 702.185a). A copy was never cast. Matches live and
    /// entering permanents; a departure does not record the keyword.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cast_with: Option<PlayKeyword>,
    /// Even mana value includes zero and uses the chosen X on the stack (CR 202.3e).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub even_mana_value: bool,
    /// "that doesn't have a name" (CR 201.2a): face-down permanents (CR 708.2a)
    /// and face-up copies of them (CR 707.2) have an empty name. Not `face_down`:
    /// a face-up copy has no name yet is not face down.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_name: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supertype: Option<Supertype>,
    /// At least one alternative must match ("artifact or Lesson").
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub any_of: Vec<super::CardPredicate>,
    /// Every exclusion must fail.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub none_of: Vec<super::CardPredicate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_power: Option<i32>,
    /// "with toughness N or greater", checked against effective toughness
    /// on the battlefield.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_toughness: Option<u8>,
    /// Card's toughness must be this value or less.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_toughness: Option<u8>,
    /// "Total power and toughness N or less" (CR 208.1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_power_plus_toughness: Option<u8>,
    /// "with toughness greater than its power" (CR 208.1), compared on
    /// effective power and toughness on the battlefield.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub toughness_greater_than_power: bool,
    /// Card must have this card type.
    pub card_type: Option<CardType>,
    /// Card must have at least one of these card types ("artifact,
    /// creature, or enchantment").
    pub card_types_any: Vec<CardType>,
    /// Card must have this subtype (e.g. "Ally", "Lesson").
    pub subtype: Option<SubtypeId>,
    /// Card's power must be `max_power` or less ("power N or less").
    /// Checked against effective power when a permanent is in play.
    pub max_power: Option<i32>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub attacked_this_turn: bool,
    /// "that was dealt damage this turn" (CR 120.3): a permanent, or one as
    /// it last existed, even if the damage is no longer marked. Card-only
    /// matching refuses it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[serde(rename = "dealt_damage_this_turn")]
    #[author(rename = "dealt_damage_this_turn")]
    pub was_dealt_damage_this_turn: bool,
    /// "that dealt damage this turn" (CR 120.2): the permanent dealt positive
    /// damage this turn. Distinct from `was_dealt_damage_this_turn`, which means
    /// it was dealt damage.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_dealt_damage_this_turn: bool,
    /// "that you've put one or more +1/+1 counters on this turn" (CR 122.6):
    /// the permanent's controller put a counter of this kind on this exact
    /// appearance, entry counters included, even if it has since left.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counter_put_by_you_this_turn: Option<crate::permanent::CounterKind>,
    /// "that crewed it this turn" (CR 702.122): the permanent is a creature
    /// that crewed the asking Vehicle this turn, as these exact appearances.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub crewed_source_this_turn: bool,
    /// "that saddled it this turn" (CR 702.171c): the permanent is a creature
    /// that saddled the asking Mount this turn, as these exact appearances.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub saddled_source_this_turn: bool,
    /// "Equipped" (CR 301.5c): a battlefield permanent with an Equipment
    /// attached to it. Only battlefield permanents carry attachments.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub equipped: bool,
    /// "Enchanted" (CR 303.4): a battlefield permanent with an Aura attached
    /// to it, whoever controls that Aura.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub enchanted: bool,
    /// "Enchanted by an Aura you control" (CR 303.4, 109.5): a battlefield
    /// permanent with an Aura attached to it that the asking source's
    /// controller controls.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub enchanted_by_you: bool,
    /// "With power greater than its base power" (CR 208.4, 613.4): current
    /// power exceeds the power left by layers 7a and 7b alone.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub power_greater_than_base_power: bool,
    /// "Modified" (CR 700.9): a battlefield permanent with a counter, an
    /// attached Equipment, or an attached Aura its controller controls.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub modified: bool,
    /// Card's mana value must be `min_mana_value` or greater ("with mana
    /// value 3 or greater"). Cards without a mana cost have mana value 0.
    pub min_mana_value: Option<u8>,
    /// "with mana value N or less".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_mana_value: Option<u8>,
    /// A designation on the live or last known battlefield appearance.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub designation: Option<crate::permanent::Designation>,
}

impl serde::Serialize for super::CardPredicate {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.wire().serialize(s)
    }
}
impl<'de> serde::Deserialize<'de> for super::CardPredicate {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        CardPredicate::deserialize(d).map(Into::into)
    }
}
impl crate::catalog_bin::CatalogBin for super::CardPredicate {
    fn encode(&self, out: &mut Vec<u8>) {
        self.wire().encode(out)
    }
    fn decode(input: &mut crate::catalog_bin::Reader) -> Self {
        CardPredicate::decode(input).into()
    }
}
impl crate::walk::Walk for super::CardPredicate {
    fn walk(&self, v: &mut dyn crate::walk::Visitor) {
        v.node(self);
        self.wire().walk(v);
    }
}
impl std::hash::Hash for super::CardPredicate {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.wire().hash(state)
    }
}
impl Ord for super::CardPredicate {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        if self == other {
            std::cmp::Ordering::Equal
        } else {
            self.wire().cmp(&other.wire())
        }
    }
}
impl PartialOrd for super::CardPredicate {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(feature = "authoring")]
const _: () = {
    use crate::authoring::{Authoring, AuthoringError, Fields, Json, Keys, Object, Path};
    impl Authoring for super::CardPredicate {
        const MERGES: bool = CardPredicate::MERGES;
        const KEYS: Keys = CardPredicate::KEYS;
        fn to_json(&self) -> Json {
            self.wire().to_json()
        }
        fn from_json(value: Json, at: &mut Path) -> Result<Self, AuthoringError> {
            CardPredicate::from_json(value, at).map(Into::into)
        }
        fn absent() -> Option<Self> {
            Some(Self::default())
        }
        fn is_author_default(&self) -> bool {
            self.is_default()
        }
        fn write_fields(&self, out: &mut Object) {
            self.wire().write_fields(out)
        }
        fn take_fields(fields: &mut Fields, at: &mut Path) -> Result<Self, AuthoringError> {
            CardPredicate::take_fields(fields, at).map(Into::into)
        }
    }
};
