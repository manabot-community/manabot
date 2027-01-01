use smallvec::SmallVec;

use super::{
    ability::{AbilitySet, AbilitySlot},
    card::{ActivatedAbilityDefinition, Keyword},
    game_object::{AttachmentTarget, Object, ObjectId, PlayerId, PublicId, Timestamp},
};

/// Counter kinds the engine knows (CR 122). A new kind is one variant here.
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
#[serde(rename_all = "snake_case")]
pub enum CounterKind {
    PlusOnePlusOne,
    /// CR 122.1d: replaces the next untap.
    Stun,
    /// No rules meaning of its own; cards count it.
    Fire,
    /// CR 122.1b keyword counter.
    DoubleStrike,
    /// No rules meaning of its own; cards count it (the Ascensions).
    Quest,
    /// CR 122.1h: a permanent with one that would die is exiled instead.
    Finality,
    /// No rules meaning of its own; cards count it (Zhao, the Moon Slayer).
    Conqueror,
    /// Removed by damage to a planeswalker (CR 120.3c).
    Loyalty,
    /// Removed by damage to a battle (CR 120.3h).
    Defense,
    /// CR 715.2: a Saga's chapter abilities trigger as these are put on it.
    Lore,
    Trample,
    /// CR 122.1a: -1/-1 to power and toughness (layer 7c); annihilates with
    /// +1/+1 counters as a state-based action (CR 704.5q).
    MinusOneMinusOne,
    /// No rules meaning of its own; cumulative upkeep counts it (CR 702.24a).
    Age,
    /// No rules meaning of its own; cards count it (Dark Depths).
    Ice,
    /// No rules meaning of its own; station puts them on and a Spacecraft's
    /// or Planet's "N+" abilities count them (CR 702.184).
    Charge,
    Poison,
    Plan,
    Incubation,
    /// No rules meaning of their own; cards count them (Mazemind Tome,
    /// Ravenous Amulet, Fishing Pole).
    Page,
    Soul,
    Bait,
    /// No rules meaning of its own; Tinybones lets its controller play the
    /// exiled cards that have one.
    Stash,
    Revival,
    Wish,
    Divinity,
    Fellowship,
    Manifestation,
    /// No rules meaning of its own; cards count it (Edgar Markov's Coffin).
    Bloodline,
    /// No rules meaning of its own; cards count it (Faithbound Judge,
    /// Sinner's Judgment).
    Judgment,
    /// No rules meaning of its own; cards count it (Soulcipher Board).
    Omen,
    /// No rules meaning of its own; Toxrill shrinks creatures by it.
    Slime,
    /// No rules meaning of its own; Grolnok lets its controller play the
    /// exiled cards they own that have one.
    Croak,
    /// No rules meaning of its own; Investigator's Journal removes it to draw.
    Suspect,
    /// No rules meaning of its own; Wedding Announcement counts it.
    Invitation,
    /// Vanishing (CR 702.63a) puts, removes and counts these.
    Time,
    /// Each one on an Equipment gives the creature it equips +1/+0 (layer
    /// 7c), whatever abilities the Equipment has.
    Hone,
    /// CR 122.1b keyword counter.
    Indestructible,
    /// CR 122.1b keyword counter.
    Haste,
    /// CR 122.1b keyword counter.
    Flying,
    /// CR 122.1b keyword counter.
    FirstStrike,
    /// CR 122.1b keyword counter.
    Deathtouch,
    /// CR 122.1b keyword counter.
    Lifelink,
    /// CR 122.1b keyword counter.
    Menace,
    /// CR 122.1b keyword counter.
    Reach,
    /// CR 122.1b keyword counter.
    Vigilance,
    /// CR 122.1c: if the permanent would be dealt damage or destroyed, remove
    /// one of these instead.
    Shield,
    /// No rules meaning of its own; Alien Invasion counts it.
    Invasion,
    /// No rules meaning of its own; Ultima's effects last while a land has one.
    Blight,
    /// No rules meaning of its own; Peter Parker's Camera counts and removes it.
    Film,
    /// CR 122.1b keyword counter.
    Hexproof,
    /// No rules meaning of its own; Lady Octopus counts it.
    Ingenuity,
    /// No rules meaning of its own; Comforting Counsel counts it.
    Growth,
    /// No rules meaning of its own; Goliath Daydreamer casts exiled cards
    /// that have one.
    Dream,
    /// CR 122.1b keyword counter.
    Decayed,
    /// No rules meaning of its own; Gemstone Caverns reads it.
    Luck,
    /// No rules meaning of its own; Beckett Mariner counts and removes it.
    Promotion,
    /// No rules meaning of its own; Helix Pinnacle counts it.
    Tower,
    /// No rules meaning of its own; Peace in Our Time counts and wins on it.
    Peace,
    /// No rules meaning of its own; Strixhaven Stadium counts it.
    Point,
    /// No rules meaning of its own; Dauthi Voidwalker puts it on the cards it
    /// exiles and plays one that has it.
    Void,
    /// CR 122.1: no rules meaning of its own; Nine Lives counts it.
    Incarnation,
    /// CR 122.1: no rules meaning of its own.
    Coin,
    /// No rules meaning of its own; Phylactery Lich watches for it.
    Phylactery,
    /// No rules meaning of its own; Treasure Map counts it.
    Landmark,
    /// CR 122.1: a player counter spent to pay `{E}` (CR 107.14).
    Energy,
    /// No rules meaning of its own; Malcolm, Alluring Scoundrel counts it.
    Chorus,
    /// No rules meaning of its own; Staff of the Storyteller counts it.
    Story,
    /// No rules meaning of its own; Intrepid Adversary's static counts it.
    Valor,
    /// No rules meaning of its own; Palantír of Orthanc counts it.
    Influence,
    /// No rules meaning of its own; Karn, Scion of Urza counts it.
    Silver,
    /// No rules meaning of its own; cards count it (Chainsaw).
    Rev,
    /// Level up adds these and level symbols count them (CR 702.87, CR 711).
    Level,
    /// Fading (CR 702.32a).
    Fade,
    /// CR 122.1: no rules meaning of its own; Archfiend of the Dross counts
    /// and removes it.
    Oil,
    /// No rules meaning of its own; The One Ring counts it.
    Burden,
    /// No rules meaning of its own; cards count it (Gemstone Mine).
    Mining,
    /// CR 122.1: a player counter; cards count it (Katara, Waterbending Master).
    Experience,
    /// No rules meaning of its own; Twitching Doll counts it.
    Nest,
    /// CR 122.1: no rules meaning of its own; Sauron, Dino Devotee tracks it.
    Saurian,
    /// CR 122.1: no rules meaning of its own; Rotisserie Elemental exiles that many cards.
    Skewer,
    /// CR 122.1: no rules meaning of its own; Eluge makes a land an Island while it has one.
    Flood,
    /// CR 122.1: no rules meaning of its own; Stocking the Pantry adds and removes it.
    Supply,
    /// CR 122.1: no rules meaning of its own; Unwilling Vessel adds it and counts every counter on it.
    Possession,
    /// CR 122.1: no rules meaning of its own; Blood Spatter Analysis counts it.
    Bloodstain,
    /// CR 122.1: no rules meaning of its own; Illicit Masquerade's death trigger looks for it.
    Impostor,
    /// No rules meaning of its own; Bandit's Haul puts one on itself and
    /// removes two to draw (CR 122.1).
    Loot,
    /// No rules meaning of its own; Braided Net removes one to tap a permanent.
    Net,
    /// No rules meaning of its own; Brass's Tunnel-Grinder counts it.
    Bore,
    /// No rules meaning of its own; Grasping Shadows counts it and Shadows'
    /// Lair removes it.
    Dread,
    /// Cryptex counts these to allow its sacrifice ability (CR 122.1).
    Unlock,
}

impl CounterKind {
    /// The serialized name (`stun`, `double_strike`, ...).
    pub fn name(self) -> &'static str {
        match self {
            CounterKind::PlusOnePlusOne => "plus_one_plus_one",
            CounterKind::Stun => "stun",
            CounterKind::Fire => "fire",
            CounterKind::DoubleStrike => "double_strike",
            CounterKind::Quest => "quest",
            CounterKind::Finality => "finality",
            CounterKind::Conqueror => "conqueror",
            CounterKind::Lore => "lore",
            CounterKind::Loyalty => "loyalty",
            CounterKind::Defense => "defense",
            CounterKind::Trample => "trample",
            CounterKind::MinusOneMinusOne => "minus_one_minus_one",
            CounterKind::Age => "age",
            CounterKind::Ice => "ice",
            CounterKind::Poison => "poison",
            CounterKind::Plan => "plan",
            CounterKind::Revival => "revival",
            CounterKind::Wish => "wish",
            CounterKind::Divinity => "divinity",
            CounterKind::Fellowship => "fellowship",
            CounterKind::Manifestation => "manifestation",
            CounterKind::Incubation => "incubation",
            CounterKind::Page => "page",
            CounterKind::Soul => "soul",
            CounterKind::Bait => "bait",
            CounterKind::Charge => "charge",
            CounterKind::Stash => "stash",
            CounterKind::Bloodline => "bloodline",
            CounterKind::Judgment => "judgment",
            CounterKind::Omen => "omen",
            CounterKind::Slime => "slime",
            CounterKind::Croak => "croak",
            CounterKind::Suspect => "suspect",
            CounterKind::Invitation => "invitation",
            CounterKind::Time => "time",
            CounterKind::Hone => "hone",
            CounterKind::Indestructible => "indestructible",
            CounterKind::Haste => "haste",
            CounterKind::Flying => "flying",
            CounterKind::FirstStrike => "first_strike",
            CounterKind::Deathtouch => "deathtouch",
            CounterKind::Lifelink => "lifelink",
            CounterKind::Menace => "menace",
            CounterKind::Reach => "reach",
            CounterKind::Vigilance => "vigilance",
            CounterKind::Shield => "shield",
            CounterKind::Invasion => "invasion",
            CounterKind::Blight => "blight",
            CounterKind::Film => "film",
            CounterKind::Hexproof => "hexproof",
            CounterKind::Ingenuity => "ingenuity",
            CounterKind::Growth => "growth",
            CounterKind::Dream => "dream",
            CounterKind::Decayed => "decayed",
            CounterKind::Luck => "luck",
            CounterKind::Promotion => "promotion",
            CounterKind::Tower => "tower",
            CounterKind::Peace => "peace",
            CounterKind::Point => "point",
            CounterKind::Void => "void",
            CounterKind::Incarnation => "incarnation",
            CounterKind::Coin => "coin",
            CounterKind::Phylactery => "phylactery",
            CounterKind::Landmark => "landmark",
            CounterKind::Rev => "rev",
            CounterKind::Energy => "energy",
            CounterKind::Chorus => "chorus",
            CounterKind::Story => "story",
            CounterKind::Valor => "valor",
            CounterKind::Influence => "influence",
            CounterKind::Silver => "silver",
            CounterKind::Level => "level",
            CounterKind::Fade => "fade",
            CounterKind::Oil => "oil",
            CounterKind::Burden => "burden",
            CounterKind::Mining => "mining",
            CounterKind::Experience => "experience",
            CounterKind::Nest => "nest",
            CounterKind::Saurian => "saurian",
            CounterKind::Skewer => "skewer",
            CounterKind::Flood => "flood",
            CounterKind::Supply => "supply",
            CounterKind::Possession => "possession",
            CounterKind::Bloodstain => "bloodstain",
            CounterKind::Impostor => "impostor",
            CounterKind::Loot => "loot",
            CounterKind::Net => "net",
            CounterKind::Bore => "bore",
            CounterKind::Dread => "dread",
            CounterKind::Unlock => "unlock",
        }
    }

    /// Counters whose layer 7c power/toughness change the layers apply
    /// (CR 613.4c): +1/+1, -1/-1, and hone on an Equipment.
    pub fn modifies_pt(self) -> bool {
        matches!(
            self,
            Self::PlusOnePlusOne | Self::MinusOneMinusOne | Self::Hone
        )
    }

    pub fn keyword(self) -> Option<Keyword> {
        match self {
            Self::Decayed => Some(Keyword::Decayed),
            Self::DoubleStrike => Some(Keyword::DoubleStrike),
            Self::Trample => Some(Keyword::Trample),
            Self::Indestructible => Some(Keyword::Indestructible),
            Self::Haste => Some(Keyword::Haste),
            Self::Flying => Some(Keyword::Flying),
            Self::FirstStrike => Some(Keyword::FirstStrike),
            Self::Deathtouch => Some(Keyword::Deathtouch),
            Self::Lifelink => Some(Keyword::Lifelink),
            Self::Menace => Some(Keyword::Menace),
            Self::Reach => Some(Keyword::Reach),
            Self::Vigilance => Some(Keyword::Vigilance),
            Self::Hexproof => Some(Keyword::Hexproof),
            _ => None,
        }
    }

    /// The counter that grants `keyword` (CR 122.1b), if one exists.
    pub fn keyword_counter(keyword: Keyword) -> Option<CounterKind> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.keyword() == Some(keyword))
    }

    pub const ALL: [CounterKind; 90] = [
        CounterKind::PlusOnePlusOne,
        CounterKind::Stun,
        CounterKind::Fire,
        CounterKind::DoubleStrike,
        CounterKind::Quest,
        CounterKind::Finality,
        CounterKind::Conqueror,
        CounterKind::Loyalty,
        CounterKind::Defense,
        CounterKind::Lore,
        CounterKind::Trample,
        CounterKind::MinusOneMinusOne,
        CounterKind::Age,
        CounterKind::Ice,
        CounterKind::Charge,
        CounterKind::Poison,
        CounterKind::Plan,
        CounterKind::Incubation,
        CounterKind::Page,
        CounterKind::Soul,
        CounterKind::Bait,
        CounterKind::Stash,
        CounterKind::Revival,
        CounterKind::Wish,
        CounterKind::Divinity,
        CounterKind::Fellowship,
        CounterKind::Manifestation,
        CounterKind::Bloodline,
        CounterKind::Judgment,
        CounterKind::Omen,
        CounterKind::Slime,
        CounterKind::Croak,
        CounterKind::Suspect,
        CounterKind::Invitation,
        CounterKind::Time,
        CounterKind::Hone,
        CounterKind::Indestructible,
        CounterKind::Haste,
        CounterKind::Flying,
        CounterKind::FirstStrike,
        CounterKind::Deathtouch,
        CounterKind::Lifelink,
        CounterKind::Menace,
        CounterKind::Reach,
        CounterKind::Vigilance,
        CounterKind::Shield,
        CounterKind::Invasion,
        CounterKind::Blight,
        CounterKind::Film,
        CounterKind::Hexproof,
        CounterKind::Ingenuity,
        CounterKind::Growth,
        CounterKind::Dream,
        CounterKind::Decayed,
        CounterKind::Luck,
        CounterKind::Promotion,
        CounterKind::Tower,
        CounterKind::Peace,
        CounterKind::Point,
        CounterKind::Void,
        CounterKind::Incarnation,
        CounterKind::Coin,
        CounterKind::Phylactery,
        CounterKind::Landmark,
        CounterKind::Energy,
        CounterKind::Chorus,
        CounterKind::Story,
        CounterKind::Valor,
        CounterKind::Influence,
        CounterKind::Silver,
        CounterKind::Rev,
        CounterKind::Level,
        CounterKind::Fade,
        CounterKind::Oil,
        CounterKind::Burden,
        CounterKind::Mining,
        CounterKind::Experience,
        CounterKind::Nest,
        CounterKind::Saurian,
        CounterKind::Skewer,
        CounterKind::Flood,
        CounterKind::Supply,
        CounterKind::Possession,
        CounterKind::Bloodstain,
        CounterKind::Impostor,
        CounterKind::Loot,
        CounterKind::Net,
        CounterKind::Bore,
        CounterKind::Dread,
        CounterKind::Unlock,
    ];
}

/// Counters on one object by kind (CR 122.1), +1/+1 included. Stored
/// sparsely: only kinds with a positive count, in `CounterKind` order, so a
/// permanent carries nothing for the kinds it lacks however many the engine
/// knows. Serialized as a map of those entries, so hashes do not see absent
/// kinds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counters(SmallVec<[(CounterKind, i32); 2]>);

impl Counters {
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Every counter on the object, of whatever kind (CR 122.1).
    pub fn total(&self) -> i32 {
        self.0.iter().map(|(_, count)| *count).sum()
    }

    #[inline]
    pub fn get(&self, kind: CounterKind) -> i32 {
        self.0
            .iter()
            .find(|(present, _)| *present == kind)
            .map_or(0, |(_, count)| *count)
    }

    /// Add `delta` counters of `kind`, clamped at zero. Returns whether the
    /// count changed.
    pub fn change(&mut self, kind: CounterKind, delta: i32) -> bool {
        match self.0.binary_search_by_key(&kind, |(present, _)| *present) {
            Ok(index) => {
                let old = self.0[index].1;
                let new = old.saturating_add(delta).max(0);
                if new == 0 {
                    self.0.remove(index);
                } else {
                    self.0[index].1 = new;
                }
                new != old
            }
            Err(index) if delta > 0 => {
                self.0.insert(index, (kind, delta));
                true
            }
            Err(_) => false,
        }
    }

    /// The kinds present, with their counts, in `CounterKind` order.
    pub fn iter(&self) -> impl Iterator<Item = (CounterKind, i32)> + '_ {
        self.0.iter().copied()
    }
}

impl serde::Serialize for Counters {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.iter())
    }
}

/// Casting choices retained by the permanent a spell becomes (CR 400.7d).
/// A stack copy keeps printed choices and X but paid nothing. A cast for zero
/// has an empty payment receipt.
#[derive(Clone, Debug, PartialEq, Eq, crate::walk::Walk)]
pub struct SpellEntry {
    pub announced_costs: crate::stack_object::AnnouncedCosts,
    pub x: u8,
    pub payment: Option<crate::payment::PaymentReceipt>,
    /// Where the spell was cast from, kept after it resolves (CR 400.7d).
    /// `None` for a stack copy or a cast from outside the game.
    pub cast_from: Option<crate::zone::ZoneType>,
    /// The keyword whose cost paid for the cast (CR 118.9). A stack copy was
    /// never cast and keeps no payment, but still copies this choice
    /// (CR 707.10, 702.74a).
    pub cast_keyword: Option<crate::permission::PlayKeyword>,
    /// The opponent promised the gift as the spell was cast (CR 702.174a);
    /// a stack copy keeps it (CR 707.10).
    pub gift_recipient: Option<PlayerId>,
    /// The stack object this permanent was cast as (CR 400.7: a new object per
    /// zone change). `None` for a stack copy or a permanent that was never cast.
    pub cast_spell: Option<ObjectId>,
}

impl SpellEntry {
    /// The origin of the cast spell that became this permanent: `None` when
    /// nothing was cast (a CR 707.10 stack copy), `Some(None)` when it was cast
    /// from outside the game (CR 400.11), which is no zone.
    pub fn cast_origin(&self) -> Option<Option<crate::zone::ZoneType>> {
        (self.payment.is_some() || self.cast_from.is_some()).then_some(self.cast_from)
    }

    /// Whether the spell was cast, or copied from a spell cast, with `keyword`.
    pub fn was_cast_with(&self, keyword: crate::permission::PlayKeyword) -> bool {
        self.cast_keyword == Some(keyword)
    }
}

// Keep the field names and order used by recorded game digests.
fn serialize_spell_entry<S: serde::Serializer>(
    spell: &Option<std::sync::Arc<SpellEntry>>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeMap;
    let mut map = serializer.serialize_map(None)?;
    map.serialize_entry(
        "was_cast",
        &spell.as_ref().is_some_and(|entry| entry.payment.is_some()),
    )?;
    let Some(entry) = spell else { return map.end() };
    if entry.x != 0 {
        map.serialize_entry("cast_x", &entry.x)?;
    }
    if let Some(payment) = entry.payment.as_ref().filter(|paid| !paid.is_empty()) {
        map.serialize_entry("cast_spent", payment)?;
    }
    if !entry.announced_costs.is_empty() {
        map.serialize_entry("announced_costs", &entry.announced_costs)?;
    }
    if let Some(zone) = entry
        .cast_from
        .filter(|zone| *zone != crate::zone::ZoneType::Hand)
    {
        map.serialize_entry("cast_from", &zone)?;
    }
    // A cast spell's keyword is already inside `cast_spent`.
    if entry.payment.is_none() {
        if let Some(keyword) = entry.cast_keyword {
            map.serialize_entry("copied_cast_keyword", &keyword)?;
        }
    }
    if let Some(recipient) = entry.gift_recipient {
        map.serialize_entry("gift_recipient", &recipient)?;
    }
    map.end()
}

/// The answer belonging to this battlefield incarnation (CR 614.12a).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, crate::walk::Walk)]
#[serde(rename = "EntryChoice")]
pub enum ValueChoice {
    Color(crate::mana::Color),
    CreatureType(String),
    CardName(String),
    /// "Choose a noncreature card type" (CR 205.2a).
    CardType(crate::card::CardType),
    /// "Choose a basic land type" (CR 305.6): the subtype name.
    BasicLandType(String),
    Opponent(PlayerId),
    /// "Choose a player" (CR 109.4).
    Player(PlayerId),
    Number(u32),
    /// "Choose odd or even" (CR 107.1b: zero is even).
    Parity(Parity),
    /// The anchor word chosen as the permanent entered; its other abilities
    /// are linked to this answer (CR 607.2d).
    AnchorWord(String),
    /// "Choose a creature ...": the exact appearances a later linked ability
    /// means by "the chosen creature" (CR 607.2). More than one only when the
    /// choosing ability happened more than once (CR 607.3). Observations
    /// carry these as permanent relations, never as this answer.
    #[serde(skip_deserializing)]
    Objects(
        #[serde(serialize_with = "crate::game_object::exact")] Vec<crate::game_object::ObjectId>,
    ),
}

impl ValueChoice {
    pub fn player(&self) -> Option<PlayerId> {
        match self {
            Self::Opponent(player) | Self::Player(player) => Some(*player),
            _ => None,
        }
    }
}

/// Whether a number is odd or even (CR 107.1b).
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
)]
pub enum Parity {
    Odd,
    Even,
}

impl Parity {
    /// Offer order: "choose odd or even".
    pub const ALL: [Parity; 2] = [Parity::Odd, Parity::Even];

    pub fn of(number: u32) -> Self {
        if number.is_multiple_of(2) {
            Self::Even
        } else {
            Self::Odd
        }
    }
}

/// History that survives removing marked damage or untapping.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PermanentHistory(u8);

#[derive(Clone, Copy, Debug, strum::EnumIter)]
#[repr(u8)]
pub enum PermanentHistoryFlag {
    TakenThisTurn = 1,
    DealtCombat = 2,
    DealtThisTurn = 4,
    TappedThisTurn = 8,
    DealtDamage = 16,
}

impl PermanentHistory {
    const THIS_TURN: u8 = PermanentHistoryFlag::TakenThisTurn as u8
        | PermanentHistoryFlag::DealtThisTurn as u8
        | PermanentHistoryFlag::TappedThisTurn as u8;

    /// The individual facts whose values differ between two permanents.
    pub fn differences(self, other: Self) -> impl Iterator<Item = PermanentHistoryFlag> {
        use strum::IntoEnumIterator;
        let different = self.0 ^ other.0;
        PermanentHistoryFlag::iter().filter(move |flag| different & *flag as u8 != 0)
    }

    /// This permanent was dealt damage this turn, even if it is no longer marked.
    pub fn taken_this_turn(self) -> bool {
        self.0 & PermanentHistoryFlag::TakenThisTurn as u8 != 0
    }

    /// Return whether this is the first damage dealt to it this turn.
    pub fn record_taken(&mut self) -> bool {
        let first = !self.taken_this_turn();
        self.0 |= PermanentHistoryFlag::TakenThisTurn as u8;
        first
    }

    /// This battlefield incarnation has dealt positive combat damage (CR 120.2, 400.7).
    pub fn dealt_combat(self) -> bool {
        self.0 & PermanentHistoryFlag::DealtCombat as u8 != 0
    }

    /// Return whether this is the first combat damage of this incarnation.
    pub fn record_dealt_combat(&mut self) -> bool {
        let first = !self.dealt_combat();
        self.0 |= PermanentHistoryFlag::DealtCombat as u8;
        first
    }

    /// This permanent dealt positive damage this turn (CR 120.2, 400.7).
    pub fn dealt_this_turn(self) -> bool {
        self.0 & PermanentHistoryFlag::DealtThisTurn as u8 != 0
    }

    /// Return whether this is the first damage it dealt this turn.
    pub fn record_dealt(&mut self) -> bool {
        let first = !self.dealt_this_turn();
        self.0 |= PermanentHistoryFlag::DealtThisTurn as u8;
        first
    }

    /// This battlefield incarnation has dealt positive damage of any kind
    /// (CR 120.2, 400.7). Recorded only when the match's cards read it.
    pub fn dealt_damage(self) -> bool {
        self.0 & PermanentHistoryFlag::DealtDamage as u8 != 0
    }

    /// Return whether this is the first damage of this incarnation.
    pub fn record_dealt_ever(&mut self) -> bool {
        let first = !self.dealt_damage();
        self.0 |= PermanentHistoryFlag::DealtDamage as u8;
        first
    }

    /// This permanent became tapped this turn (CR 701.26a); entering tapped is not that.
    pub fn tapped_this_turn(self) -> bool {
        self.0 & PermanentHistoryFlag::TappedThisTurn as u8 != 0
    }

    fn record_tapped(&mut self) {
        self.0 |= PermanentHistoryFlag::TappedThisTurn as u8;
    }

    /// Whether any per-turn flag is set, so the cleanup step must clear it.
    pub fn any_this_turn(self) -> bool {
        self.0 & Self::THIS_TURN != 0
    }

    fn clear_turn(&mut self) {
        self.0 &= !Self::THIS_TURN;
    }
}

impl serde::Serialize for PermanentHistory {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        if self.taken_this_turn() {
            map.serialize_entry("dealt_damage_this_turn", &true)?;
        }
        if self.dealt_combat() {
            map.serialize_entry("dealt_combat_damage", &true)?;
        }
        if self.dealt_this_turn() {
            map.serialize_entry("has_dealt_damage_this_turn", &true)?;
        }
        if self.tapped_this_turn() {
            map.serialize_entry("tapped_this_turn", &true)?;
        }
        if self.dealt_damage() {
            map.serialize_entry("dealt_damage", &true)?;
        }
        map.end()
    }
}

/// Designations a permanent carries until it leaves the battlefield
/// (CR 400.7): never copiable, never layered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PermanentDesignations(u8);

/// A designation a permanent can carry (CR 701.37b, 701.54, 701.60, 701.64, 720.3b, 723.3).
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
#[serde(rename_all = "snake_case")]
pub enum Designation {
    Harnessed,
    Suspected,
    Prepared,
    Monstrous,
    RingBearer,
    /// CR 709.5: a Room's left door is unlocked.
    LeftDoorUnlocked,
    /// CR 709.5: a Room's right door is unlocked.
    RightDoorUnlocked,
    Solved,
}

/// A Room's door (CR 709.5): the left or right half of the combined card.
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
pub enum RoomDoor {
    #[serde(rename = "left_door_unlocked")]
    #[author(rename = "left_door_unlocked")]
    Left,
    #[serde(rename = "right_door_unlocked")]
    #[author(rename = "right_door_unlocked")]
    Right,
}

/// Which doors of a Room an effect may change (CR 709.5e): unlock a locked
/// door, lock an unlocked door, or either ("lock or unlock a door").
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    Hash,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
pub enum RoomDoorMode {
    #[default]
    Unlock,
    Lock,
    LockOrUnlock,
}

impl RoomDoorMode {
    pub fn is_unlock(&self) -> bool {
        *self == Self::Unlock
    }

    /// Whether this mode may change a door that is `unlocked` now.
    pub fn changes(self, unlocked: bool) -> bool {
        match self {
            Self::Unlock => !unlocked,
            Self::Lock => unlocked,
            Self::LockOrUnlock => true,
        }
    }
}

impl RoomDoor {
    pub const ALL: [Self; 2] = [Self::Left, Self::Right];

    /// CR 709.5: the designation recording this door as unlocked.
    pub fn designation(self) -> Designation {
        match self {
            RoomDoor::Left => Designation::LeftDoorUnlocked,
            RoomDoor::Right => Designation::RightDoorUnlocked,
        }
    }
}

impl Designation {
    /// Every designation, in the order projections list them.
    pub const ALL: [Designation; 8] = [
        Designation::Harnessed,
        Designation::Suspected,
        Designation::Prepared,
        Designation::Monstrous,
        Designation::RingBearer,
        Designation::LeftDoorUnlocked,
        Designation::RightDoorUnlocked,
        Designation::Solved,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Designation::Harnessed => "harnessed",
            Designation::Suspected => "suspected",
            Designation::Prepared => "prepared",
            Designation::Monstrous => "monstrous",
            Designation::RingBearer => "ring_bearer",
            Designation::LeftDoorUnlocked => "left_door_unlocked",
            Designation::RightDoorUnlocked => "right_door_unlocked",
            Designation::Solved => "solved",
        }
    }

    fn bit(self) -> u8 {
        1 << self as u8
    }
}

impl PermanentDesignations {
    /// Earlier designations were absent from departure digests. Keep their
    /// representation stable for appearances without the new designation.
    pub(crate) fn omit_from_departure(&self) -> bool {
        !self.has(Designation::RingBearer)
            && !self.has(Designation::LeftDoorUnlocked)
            && !self.has(Designation::RightDoorUnlocked)
            && !self.has(Designation::Solved)
    }

    pub fn has(self, designation: Designation) -> bool {
        self.0 & designation.bit() != 0
    }

    /// Returns whether the designation changed.
    pub fn set(&mut self, designation: Designation, on: bool) -> bool {
        let before = self.0;
        if on {
            self.0 |= designation.bit();
        } else {
            self.0 &= !designation.bit();
        }
        before != self.0
    }

    pub fn iter(self) -> impl Iterator<Item = Designation> {
        Designation::ALL
            .into_iter()
            .filter(move |designation| self.has(*designation))
    }

    pub fn bits(self) -> u8 {
        self.0
    }
}

impl serde::Serialize for PermanentDesignations {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        for designation in self.iter() {
            map.serialize_entry(designation.name(), &true)?;
        }
        map.end()
    }
}

impl crate::walk::Walk for PermanentDesignations {
    fn walk(&self, v: &mut dyn crate::walk::Visitor) {
        v.node(self);
    }
}

/// This incarnation owns the source, so only set and slot are needed (CR 400.7).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, crate::walk::Walk)]
pub struct PermanentAbilityHistory {
    /// Power-up repeats once per activation so extra grants can count uses.
    #[serde(rename = "exhausted", skip_serializing_if = "<[_]>::is_empty")]
    spent_abilities: Vec<(AbilitySet, AbilitySlot)>,
    /// `TriggerCondition::Once` abilities already put on the stack (CR 603.2h).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    spent_triggers: Vec<(AbilitySet, AbilitySlot)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    chosen_modes: Vec<(AbilitySet, AbilitySlot, usize)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    chosen_modes_this_turn: Vec<(AbilitySet, AbilitySlot, usize)>,
}

impl PermanentAbilityHistory {
    fn modes(&self) -> impl Iterator<Item = &(AbilitySet, AbilitySlot, usize)> {
        self.chosen_modes.iter().chain(&self.chosen_modes_this_turn)
    }

    pub fn ability_sets(&self) -> impl Iterator<Item = AbilitySet> + '_ {
        self.spent_abilities
            .iter()
            .map(|entry| entry.0)
            .chain(self.spent_triggers.iter().map(|entry| entry.0))
            .chain(self.modes().map(|entry| entry.0))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, crate::walk::Walk)]
pub struct Permanent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chosen: Option<std::sync::Arc<ValueChoice>>,
    /// Number of transformations of this incarnation (CR 701.27g).
    #[serde(skip_serializing_if = "crate::is_zero")]
    pub transforms: u32,
    /// Entered by manifest: the permanent's public id stays its viewer id
    /// through reveal, never the deck-order id of the card it hid. Whether
    /// it is face down now is `Object::is_face_down`.
    #[serde(rename = "manifested", skip_serializing_if = "std::ops::Not::not")]
    pub entered_face_down: bool,
    /// Entered face down without being manifested, cloaked or cast face down
    /// (CR 708.2a): an effect put it onto the battlefield face down, so no
    /// special action turns it up for its mana cost (CR 701.40b, 701.58b).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub plain_face_down_entry: bool,
    pub id: PublicId,
    #[serde(rename = "card")]
    pub object: ObjectId,
    pub controller: PlayerId,
    /// In a two-seat game this bit and the current controller retain the
    /// entry controller (CR 110.2) across any number of layer-2 changes.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub control_differs_from_entry: bool,
    pub tapped: bool,
    /// Phased out (CR 110.5, 702.26): a status like `tapped`, ended by
    /// phasing in. The game treats the permanent as though it doesn't exist.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub phased_out: bool,
    #[serde(flatten)]
    pub designations: PermanentDesignations,
    /// Class level (CR 717.2d); `0` is the initial level 1.
    #[serde(skip_serializing_if = "crate::is_zero")]
    pub class_level: u8,
    #[serde(rename = "summoning_sick")]
    pub without_continuous_control: bool,
    pub damage: i32,
    /// Whether a source with deathtouch dealt damage since the last SBA check
    /// (CR 704.5h). Unlike marked damage, this expires at that check.
    pub deathtouch_damage: bool,
    #[serde(flatten)]
    pub history: PermanentHistory,
    /// Turn of this battlefield entry. Zero denotes pregame entry.
    #[serde(default, skip_serializing_if = "crate::is_zero")]
    pub entry_turn: u32,
    /// Counters of every kind (CR 122.1). Any permanent can carry them,
    /// including lands; +1/+1 counters change P/T only through
    /// `Game::characteristics`.
    #[serde(skip_serializing_if = "Counters::is_empty")]
    pub counters: Counters,
    /// Keyword-counter timestamps, renewed on additions (CR 613.7c).
    /// An unmapped counter entered with the permanent at timestamp `id`.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub keyword_counter_timestamps: std::collections::BTreeMap<CounterKind, Timestamp>,
    /// Static ability order (CR 613.7d/e/f/g). Starts at entry and renews
    /// on attachment, turning face up or transforming.
    pub timestamp: Timestamp,
    pub attacking: bool,
    /// Present only when a spell resolved into this permanent. Forks share it.
    #[serde(flatten, serialize_with = "serialize_spell_entry")]
    pub spell_entry: Option<std::sync::Arc<SpellEntry>>,
    /// What this Aura or Equipment is attached to (CR 301.5, 303.4).
    /// State-based actions clear or settle it once that is no longer legal.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::game_object::exact")]
    pub attached_to: Option<AttachmentTarget>,
    #[serde(flatten)]
    pub ability_history: Option<Box<PermanentAbilityHistory>>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub loyalty_activated_this_turn: bool,
    /// Types of mana last spent on this permanent's noting ability (CR 607.2,
    /// 106.1b). A set of at most six bits, so forks copy it with the permanent.
    #[serde(skip_serializing_if = "crate::mana::ManaTypeSet::omit")]
    pub noted_mana_types: crate::mana::ManaTypeSet,
    /// Loyalty activations this turn after the first (CR 606.3): only a
    /// granted extra activation ever raises it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub further_loyalty_activations_this_turn: u8,
}

fn is_zero(value: &u8) -> bool {
    *value == 0
}

impl Permanent {
    /// The exact object this Aura or Equipment is attached to, if any.
    pub fn attached_object(&self) -> Option<ObjectId> {
        self.attached_to.and_then(AttachmentTarget::object)
    }

    /// The player this Aura enchants, if any (CR 303.4, 702.5d).
    pub fn attached_player(&self) -> Option<PlayerId> {
        self.attached_to.and_then(AttachmentTarget::player)
    }

    pub fn entered_this_turn(&self, turn: u32) -> bool {
        turn != 0 && self.entry_turn == turn
    }

    /// `loyalty_adjustment` includes all additional loyalty costs and modifiers.
    pub fn can_pay_counters(
        &self,
        ability: &ActivatedAbilityDefinition,
        loyalty_adjustment: i32,
    ) -> bool {
        let mut owed = Counters::default();
        for (kind, count) in ability.remove_source_counters() {
            if kind == CounterKind::Loyalty && ability.loyalty_cost().is_some() {
                continue;
            }
            owed.change(kind, i32::from(count));
            if self.counter_count(kind) < owed.get(kind) {
                return false;
            }
        }
        ability.loyalty_cost().is_none_or(|loyalty| {
            let removed =
                -(loyalty.counter_change(i32::from(ability.x_min)) + loyalty_adjustment).min(0);
            self.counter_count(CounterKind::Loyalty) >= removed
        })
    }

    /// Whether this object has used up the ability: a once-per-object
    /// ability ever (CR 702.177a, 602.5b), "once each turn" already this
    /// turn (CR 602.5b), which the turn ledger records.
    pub fn activation_used(
        &self,
        identity: (AbilitySet, AbilitySlot),
        ability: &ActivatedAbilityDefinition,
        limits: ActivationLimits,
        used_this_turn: bool,
    ) -> bool {
        let spent = self
            .spent_abilities()
            .iter()
            .filter(|&&used| used == identity)
            .count();
        if ability.restrictions.power_up && limits.power_up_barred {
            return true;
        }
        let allowed = if ability.restrictions.power_up {
            1 + usize::from(limits.extra_power_up)
        } else {
            1
        };
        (ability.loyalty_cost().is_some()
            && self.loyalty_activated_this_turn
            && self.further_loyalty_activations_this_turn >= limits.extra_loyalty)
            || ((ability.restrictions.once_only
                || ability.restrictions.power_up
                || (ability.restrictions.exhaust && !limits.reuse_exhaust))
                && spent >= allowed)
            || (ability.restrictions.once_each_turn && used_this_turn)
    }

    /// Record an activation against the ability's per-object use limits.
    pub fn record_activation(
        &mut self,
        identity: (AbilitySet, AbilitySlot),
        ability: &ActivatedAbilityDefinition,
    ) {
        if ability.loyalty_cost().is_some() {
            if self.loyalty_activated_this_turn {
                self.further_loyalty_activations_this_turn =
                    self.further_loyalty_activations_this_turn.saturating_add(1);
            }
            self.loyalty_activated_this_turn = true;
        }
        if ability.restrictions.once_per_object()
            && (ability.restrictions.power_up || !self.spent_abilities().contains(&identity))
        {
            let history = self.ability_history.get_or_insert_default();
            history.spent_abilities.push(identity);
            history.spent_abilities.sort_unstable();
        }
    }

    pub fn chosen_opponent(&self) -> Option<PlayerId> {
        match self.chosen.as_deref() {
            Some(ValueChoice::Opponent(player)) => Some(*player),
            _ => None,
        }
    }

    pub fn chosen_player(&self) -> Option<PlayerId> {
        match self.chosen.as_deref() {
            Some(ValueChoice::Player(player)) => Some(*player),
            _ => None,
        }
    }

    pub fn entry_controller(&self) -> PlayerId {
        if self.control_differs_from_entry {
            PlayerId(1 - self.controller.0)
        } else {
            self.controller
        }
    }

    pub fn new(id: PublicId, object_id: ObjectId, object: &Object) -> Self {
        Self {
            chosen: None,
            transforms: 0,
            entered_face_down: false,
            plain_face_down_entry: false,
            id,
            object: object_id,
            controller: object.owner,
            control_differs_from_entry: false,
            tapped: false,
            phased_out: false,
            designations: PermanentDesignations::default(),
            class_level: 0,
            // CR 302.6: control since the turn began, whatever the
            // permanent is now; `permanent_can_tap` reads whether it is a
            // creature without haste when that matters.
            without_continuous_control: true,
            damage: 0,
            deathtouch_damage: false,
            history: PermanentHistory::default(),
            entry_turn: 0,
            timestamp: Timestamp::entered_at(id),
            counters: Counters::default(),
            keyword_counter_timestamps: Default::default(),
            attacking: false,
            spell_entry: Default::default(),
            attached_to: None,
            ability_history: None,
            loyalty_activated_this_turn: false,
            noted_mana_types: crate::mana::ManaTypeSet::EMPTY,
            further_loyalty_activations_this_turn: 0,
        }
    }

    /// CR 122.1d: a tapped permanent with a stun counter that would become
    /// untapped stays tapped and loses one stun counter instead. Every untap
    /// path (untap step, effects, costs) goes through here. Returns whether
    /// it went from tapped to untapped.
    pub fn untap(&mut self) -> bool {
        if self.tapped && self.counters.get(CounterKind::Stun) > 0 {
            self.counters.change(CounterKind::Stun, -1);
            false
        } else {
            std::mem::replace(&mut self.tapped, false)
        }
    }

    #[inline]
    pub fn counter_count(&self, kind: CounterKind) -> i32 {
        self.counters.get(kind)
    }

    /// Add `delta` counters of `kind`, clamped at zero. Returns whether the
    /// count changed.
    pub fn change_counters(&mut self, kind: CounterKind, delta: i32) -> bool {
        self.counters.change(kind, delta)
    }

    /// "With a counter on it" / "with no counters on it" read every kind.
    pub fn has_counters(&self) -> bool {
        !self.counters.is_empty()
    }

    pub fn tap(&mut self) {
        self.tapped = true;
        self.history.record_tapped();
    }

    pub fn clear_damage(&mut self) {
        self.damage = 0;
        self.deathtouch_damage = false;
    }

    pub fn take_damage(&mut self, amount: i32) {
        self.damage += amount;
        if amount > 0 {
            self.history.record_taken();
        }
    }

    /// Whether any of this permanent's "this turn" facts is set.
    pub fn has_turn_history(&self) -> bool {
        self.loyalty_activated_this_turn
            || self.history.any_this_turn()
            || self
                .ability_history
                .as_ref()
                .is_some_and(|h| !h.chosen_modes_this_turn.is_empty())
    }

    /// "This turn" facts end with the turn, not in the cleanup step: cleanup
    /// can grant priority and repeat first (CR 514.3a).
    pub fn clear_turn_history(&mut self) {
        self.history.clear_turn();
        self.loyalty_activated_this_turn = false;
        self.further_loyalty_activations_this_turn = 0;
        if let Some(history) = &mut self.ability_history {
            history.chosen_modes_this_turn.clear();
            if history.spent_abilities.is_empty()
                && history.spent_triggers.is_empty()
                && history.chosen_modes.is_empty()
            {
                self.ability_history = None;
            }
        }
    }

    pub fn is_phased_out(&self) -> bool {
        self.phased_out
    }

    /// Returns whether the status changed.
    pub fn set_phased_out(&mut self, phased_out: bool) -> bool {
        std::mem::replace(&mut self.phased_out, phased_out) != phased_out
    }

    pub fn has_designation(&self, designation: Designation) -> bool {
        self.designations.has(designation)
    }

    /// Returns whether the designation changed.
    pub fn set_designation(&mut self, designation: Designation, on: bool) -> bool {
        self.designations.set(designation, on)
    }

    pub fn class_level(&self) -> u8 {
        self.class_level.max(1)
    }

    /// Levels only go up. Returns whether it changed.
    pub fn set_class_level(&mut self, level: u8) -> bool {
        if level > self.class_level() {
            self.class_level = level;
            true
        } else {
            false
        }
    }

    pub fn spent_abilities(&self) -> &[(AbilitySet, AbilitySlot)] {
        self.ability_history
            .as_ref()
            .map_or(&[], |h| &h.spent_abilities)
    }

    /// CR 707.2: a permanent that becomes a copy has new printed abilities, so
    /// the once-each-turn and exhaust uses of the old ones start over.
    pub fn clear_printed_spent_abilities(&mut self) {
        let Some(history) = &mut self.ability_history else {
            return;
        };
        history
            .spent_abilities
            .retain(|(set, _)| !matches!(set, AbilitySet::Printed(_)));
        if history.spent_abilities.is_empty()
            && history.spent_triggers.is_empty()
            && history.chosen_modes.is_empty()
            && history.chosen_modes_this_turn.is_empty()
        {
            self.ability_history = None;
        }
    }

    /// `TriggerCondition::Once` abilities already put on the stack (CR 603.2h).
    pub fn spent_triggers(&self) -> &[(AbilitySet, AbilitySlot)] {
        self.ability_history
            .as_ref()
            .map_or(&[], |h| &h.spent_triggers)
    }

    /// Record that a "triggers only once" ability went on the stack (CR 603.2h).
    pub fn spend_trigger(&mut self, identity: (AbilitySet, AbilitySlot)) {
        let history = self.ability_history.get_or_insert_default();
        if !history.spent_triggers.contains(&identity) {
            history.spent_triggers.push(identity);
        }
    }

    pub fn has_chosen_mode(&self, (set, slot): (AbilitySet, AbilitySlot), mode: usize) -> bool {
        self.ability_history.as_ref().is_some_and(|h| {
            let key = (set, slot, mode);
            h.chosen_modes.binary_search(&key).is_ok()
                || h.chosen_modes_this_turn.binary_search(&key).is_ok()
        })
    }

    pub fn record_chosen_mode(
        &mut self,
        (set, slot): (AbilitySet, AbilitySlot),
        mode: usize,
        this_turn: bool,
    ) {
        let history = self.ability_history.get_or_insert_default();
        let modes = if this_turn {
            &mut history.chosen_modes_this_turn
        } else {
            &mut history.chosen_modes
        };
        let key = (set, slot, mode);
        if let Err(index) = modes.binary_search(&key) {
            modes.insert(index, key);
        }
    }

    /// Viewer projections expose distinct indices across all abilities.
    pub fn chosen_mode_indices(&self) -> impl Iterator<Item = usize> {
        let Some(history) = &self.ability_history else {
            return Vec::new().into_iter();
        };
        let mut indices: Vec<_> = history.modes().map(|entry| entry.2).collect();
        indices.sort_unstable();
        indices.dedup();
        indices.into_iter()
    }
}

/// Player-wide allowances that stretch per-object activation limits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActivationLimits {
    /// An exhaust ability may be reused (Drafts "reuse exhaust" statics).
    pub reuse_exhaust: bool,
    /// Extra power-up activations per object (CR 702.193).
    pub extra_power_up: u8,
    /// Boast abilities may be activated twice each turn (CR 702.142a).
    pub extra_boast: bool,
    /// Power-up abilities can't be activated at all.
    pub power_up_barred: bool,
    /// Further loyalty activations this permanent may make this turn
    /// (CR 606.3), from its own `ExtraLoyaltyActivations` records.
    pub extra_loyalty: u8,
}

impl crate::walk::Walk for PermanentHistory {
    fn walk(&self, v: &mut dyn crate::walk::Visitor) {
        v.node(self);
    }
}

impl crate::walk::Walk for Counters {
    fn walk(&self, v: &mut dyn crate::walk::Visitor) {
        v.node(self);
        for (kind, count) in self.iter() {
            kind.walk(v);
            count.walk(v);
        }
    }
}

#[cfg(test)]
mod designation_tests {
    use super::*;

    #[test]
    fn designations_list_names_in_bit_order_and_serialize_only_when_set() {
        let mut designations = PermanentDesignations::default();
        assert_eq!(serde_json::to_string(&designations).unwrap(), "{}");
        assert!(designations.set(Designation::Prepared, true));
        assert!(!designations.set(Designation::Prepared, true));
        assert!(designations.set(Designation::Harnessed, true));
        assert_eq!(
            designations
                .iter()
                .map(Designation::name)
                .collect::<Vec<_>>(),
            ["harnessed", "prepared"]
        );
        assert_eq!(
            serde_json::to_string(&designations).unwrap(),
            r#"{"harnessed":true,"prepared":true}"#
        );
    }
}
