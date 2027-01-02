// effect.rs
// Continuous effects from resolving spells and abilities (CR 611), as
// records on `GameState::effects`.
//
// A card applies one by composing a closed vocabulary: what it modifies
// (`Modification`, grouped by CR 613 layer), whom (`Affected`) and how long
// (`EffectDuration`). Adding cards adds records, never engine fields; a new
// mechanic adds a variant here, and the exhaustive observability guard then
// requires its tensor, token and LLM-text encoding.
//
// Static abilities are not recorded: they stay derived from the permanents
// that have them and join the same layer application with the permanent's
// own timestamp (`Permanent::timestamp`, CR 613.7a/d/e/f/g). `flow/statics.rs`
// applies both by layer, then by timestamp. Expiry is one function per
// boundary in `flow/effects.rs`.
//
// Entry copies are part of an object's form. Duration-limited copies are
// layer-1 records. Both retain the root and exceptions of the copied form.

use crate::symbol::SubtypeId;
use std::{collections::BTreeMap, sync::Arc};

use super::{
    ability::{DamageKind, EffectValue, TriggeredAbility},
    card::{
        AbilityRating, ActivatedAbilityDefinition, ActivationZone, CardDefId, CardType,
        DamageSource, DamageTransform, Keywords, PrintedCharacteristics, ReplacementEffect,
        Restriction, StaticAbility,
    },
    cost_modification::{CostChange, CostSubject, ManaAmount},
    game_object::{CopiableValues, ObjectId, PlayerId, Timestamp},
    mana::{Color, Colors, ManaCost},
};

/// How a continuous effect changes a player's maximum hand size (CR 402.2).
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum MaxHandSize<N = i32> {
    Set(u8),
    Adjust(i32),
    Unlimited,
    /// "Each opponent's maximum hand size is seven minus ..." The amount is
    /// read while the static functions (CR 604.2) and applies in the
    /// source's timestamp order (CR 613.11); a negative result counts as 0
    /// (CR 107.1b).
    SetTo(N),
}

impl<N> MaxHandSize<N> {
    pub fn map_amount<M>(&self, amount: impl FnOnce(&N) -> M) -> MaxHandSize<M> {
        match self {
            Self::Set(size) => MaxHandSize::Set(*size),
            Self::Adjust(delta) => MaxHandSize::Adjust(*delta),
            Self::Unlimited => MaxHandSize::Unlimited,
            Self::SetTo(value) => MaxHandSize::SetTo(amount(value)),
        }
    }
}

/// An enchant ability limited to a specific creature incarnation (CR 702.5a).
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum EnchantCreature {
    Selected(super::ability::ObjectSelector),
    #[author(runtime)]
    Exact(#[serde(serialize_with = "super::game_object::exact")] Option<ObjectId>),
}

/// CR 508.1d. Resolution locks the defender to its exact identity.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum RequiredDefender {
    Player(crate::ability::PlayerSelector),
    /// "attacks [that planeswalker or battle] if able" (CR 508.1d): the
    /// object the selector picks as the effect resolves.
    Object(crate::ability::ObjectSelector),
    #[author(runtime)]
    Exact(crate::game_object::AttackTarget),
}

/// CR 509.1c. Resolution locks the attacker to its exact identity.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum RequiredAttacker {
    /// "blocks [that attacker] this combat if able": the object the selector
    /// picks as the effect resolves.
    Object(crate::ability::ObjectSelector),
    #[author(runtime)]
    Exact(#[serde(serialize_with = "super::game_object::exact")] crate::game_object::ObjectId),
}

/// What a continuous effect changes. `N` is the type of its P/T amounts:
/// `EffectValue` for a static ability (read in its layer, CR 613.4) or a
/// resolving instruction (locked as it resolves, CR 608.2h), and `i32` for
/// the resulting record.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    strum::IntoStaticStr,
    strum::VariantNames,
    crate::walk::Walk,
)]
#[strum(const_into_str)]
pub enum Modification<N = i32> {
    /// Layer 1 copy values fixed when the effect resolves (CR 707.2).
    #[author(runtime)]
    Copy(std::sync::Arc<super::game_object::CopiableValues>),
    /// A state-based action is ignored for the affected permanent, or for
    /// permanents the affected player controls.
    StateBasedActionDoesntApply(super::card::StateBasedAction),
    /// Layer 1 name replacement (CR 613.1a, 201.2): "named [name]". The
    /// permanent loses every other name.
    SetName(crate::symbol::NameId),
    /// Replace creature subtypes, retaining land/artifact/enchantment types.
    SetCreatureTypes(Vec<SubtypeId>),
    /// Add card types without replacing existing ones.
    AddTypes(Vec<CardType>),
    /// Layer 4 (CR 613.1d): the permanent loses these card types ("isn't a
    /// creature"). Its subtypes of a lost type go with it (CR 205.1a).
    RemoveTypes(Vec<CardType>),
    /// Replace card types and subtypes ("is a land ...").
    SetTypes {
        types: Vec<CardType>,
        subtypes: Vec<SubtypeId>,
    },
    /// Layer 5 color replacement or addition.
    SetColors(Colors),
    AddColors(Colors),
    /// Layer 5: the color the source's "as enters, choose a color" chose
    /// (Shimmerwilds Growth: "Enchanted land is the chosen color").
    SetChosenColor,
    /// Layer 5: the chosen color added to the colors an object already has
    /// (CR 613.1e; Painter's Servant: "... are the chosen color in addition
    /// to their other colors").
    AddChosenColor,
    /// Layer 4: the creature type the source's "as enters, choose a creature
    /// type" chose (Lifecraft Engine).
    AddChosenCreatureType,
    /// Layer 4 (CR 305.7, CR 613.1d): the land's subtype becomes this basic
    /// land type, replacing its land types and the abilities from its rules
    /// text, and it gains that type's intrinsic mana ability.
    #[author(runtime)]
    SetBasicLandType(SubtypeId),
    /// `SetBasicLandType` with the basic land type the resolving ability
    /// chose (Elsewhere Flask).
    SetChosenBasicLandType,
    /// "Gains embalm" on a graveyard card (CR 702.128a). Resolution fixes the
    /// embalm cost to that card's mana cost, recording a `GrantActivated`.
    GrantEmbalm,
    /// "Has no mana cost": the description of `CopyException::NoManaCost`,
    /// never a record of its own.
    #[author(runtime)]
    NoManaCost,
    /// Layer 6 abilities granted by a continuous effect.
    GrantActivated(Box<ActivatedAbilityDefinition>),
    GrantTriggered(Box<TriggeredAbility>),
    GrantStatic(Box<StaticAbility>),
    /// "If a triggered ability of that creature triggers, that ability
    /// triggers an additional time" (CR 603.2d). A record on the creature,
    /// not an ability it has, so losing abilities doesn't remove it.
    TriggersAdditionalTime,
    /// Layer 7d, after setters, modifiers and counters.
    SwitchPt,
    /// Layer 4: adds creature subtypes ("becomes an Ally in addition to its
    /// other types").
    AddSubtypes(Vec<SubtypeId>),
    /// Layer 4: loses every land type, basic or not (CR 305.7). It keeps its
    /// card types and its other subtypes.
    LoseLandTypes,
    /// Layer 4: becomes a creature in addition to its other types. A crewed
    /// Vehicle "becomes an artifact creature" (CR 702.122a) with its printed
    /// P/T, already an artifact; an earthbent land "becomes a 0/0 creature
    /// ... that's still a land", with its base P/T and haste as records of
    /// the same timestamp.
    BecomeCreature,
    /// Layer 4: loses the legendary supertype ("except it isn't
    /// legendary", CR 707.9b).
    Nonlegendary,
    /// Layer 4: gains the legendary supertype (CR 205.4); timestamp-ordered
    /// against `Nonlegendary`.
    Legendary,
    /// Layer 6: gains keywords.
    AddKeywords(Keywords),
    /// Layer 6: loses all abilities (CR 613.1f).
    LoseAllAbilities,
    /// Layer 6: retain mana abilities (Blood Sun).
    LoseNonManaAbilities,
    /// Layer 6: gains firebending N; grants add up.
    Firebending(u8),
    /// Layer 7b: sets base power and/or toughness; an absent value leaves
    /// that base alone.
    SetBasePt {
        power: Option<N>,
        toughness: Option<N>,
    },
    /// "Except its starting loyalty is N" (CR 306.5b, 707.9b): the copiable
    /// loyalty a copy exception sets. Only `CopyException::SetLoyalty`
    /// projects as this; no layer applies it to a permanent.
    #[author(runtime)]
    SetLoyalty(N),
    /// Layer 7c: gets +power/+toughness.
    ModifyPt {
        power: N,
        toughness: N,
    },
    /// A rules restriction on the affected permanent.
    Restriction(Restriction),
    /// A replacement provided by the affected object or player (CR 614).
    Replacement(Box<ReplacementEffect>),
    /// The Mount is saddled (CR 702.171b): a designation with no rules
    /// meaning of its own, read by "while saddled" abilities.
    Saddled,
    /// Layer 6: loses these keywords, whatever grants them.
    LoseKeywords(Keywords),
    /// Rules effect on a player: unspent mana of this color stays as steps
    /// and phases end (CR 106.4).
    KeepUnspentMana(Color),
    /// Rules effect on a player, applied in timestamp order (CR 613.11).
    MaxHandSize(MaxHandSize<N>),
    /// Rules effect on the game, recorded on the player who created it:
    /// damage can't be prevented (CR 615.12). Prevention effects and
    /// protection's damage prevention don't apply while it lasts; other
    /// replacement effects on damage still do.
    DamageCantBePrevented(DamageKind),
    /// Damage of `kind` dealt by `sources` can't be prevented, for the
    /// controller of the static ("combat damage that would be dealt by
    /// creatures you control can't be prevented", CR 615.12). Other damage
    /// stays preventable.
    SourcesDamageCantBePrevented {
        kind: DamageKind,
        sources: Box<crate::card::DamageSource>,
    },
    /// Rules effect on the game: spells and abilities can't be countered
    /// (CR 101.2, 701.6). They stay legal targets and the countering object's
    /// other effects still happen.
    NothingCanBeCountered,
    /// Rules effect on the game (CR 508.1d, 611.2c): each creature attacks
    /// each combat if able, and its controller's creatures attack a player
    /// other than the effect's controller if able. Applied to both players, it
    /// binds creatures that enter later; it does not goad.
    EachCreatureAttacksAndAvoidsController,
    /// Rules effect on a player's creatures (CR 508.1d, 611.2c): each
    /// creature the affected player controls attacks each combat if able. It
    /// binds creatures that enter later and, unlike a requirement, never
    /// obliges paying an attack cost.
    CreaturesAttackEachCombat,
    /// Rules effect on the affected player (CR 508.1d, 508.1h, 611.2c):
    /// creatures can't attack that player unless their controller pays this
    /// cost for each of them. Never taxes attacks on their planeswalkers or
    /// battles (CR 506.2).
    AttackTax(ManaCost),
    /// One more land play for the affected player (CR 305.2).
    AdditionalLandPlay,
    /// CR 606.3 timing permission on the affected player.
    LoyaltyAtInstantSpeed(Box<super::predicate::CardPredicate>),
    /// The next creature card the player plays may be played as though it had
    /// flash (Scout's Warning). Playing a creature card ends every such record,
    /// even at ordinary timing.
    NextCreatureCastFlash,
    /// The next spell the player casts that matches the predicate may be cast
    /// without paying its mana cost (World War Hulk). Casting any matching
    /// spell ends every such record, whether or not the cost was waived.
    NextSpellFree(Box<super::predicate::CardPredicate>),
    /// The next spell the player casts that matches the predicate has storm
    /// (CR 702.40a; Storm, Force of Nature). The grant is latched onto the
    /// spell as it is cast, before it joins the turn's cast spells, and casting
    /// any matching spell ends every such record. Each record is a separate
    /// instance of storm (CR 702.40b).
    NextSpellHasStorm(Box<super::predicate::CardPredicate>),
    /// The next spell the player casts that the modifier's subject matches is
    /// priced by it (Don & Raph's affinity). Casting any matching spell ends
    /// every such record, even when the change reduced nothing.
    NextSpellCost(std::sync::Arc<super::cost_modification::CostModification>),
    /// Rules effect on a player: an exception to attack declaration or combat
    /// damage assignment for the creatures they control (CR 611.2c), read as
    /// a record so it survives ability loss and covers creatures entering
    /// later ("assign combat damage equal to toughness").
    CreatureRule(super::card::CreatureRule),
    /// Rules effect: a filtered block restriction on the affected creature
    /// (CR 509.1b). A record, not an ability, so losing all abilities leaves it.
    BlockRestriction(Box<super::card::BlockRestriction>),
    /// Rules effect on a player: spells they cast are priced by this
    /// modification while the record lasts (CR 601.2f).
    SpellCost(std::sync::Arc<super::cost_modification::CostModification>),
    /// Rules effect on a player: their life total can't change (CR 119.7):
    /// life gain, life loss and damage leave it alone, and they can pay no
    /// life other than 0 (CR 119.8).
    LifeTotalCantChange,
    /// Rules effect on a player: they can't activate power-up abilities
    /// (CR 702.193).
    CantActivatePowerUp,
    /// Rules effect on a player: they can't cast spells the predicate
    /// matches ("players can't cast spells this turn"). "Can't" beats any
    /// permission to cast (CR 101.2).
    CantCast(Box<crate::predicate::CardPredicate>),
    /// Rules effect on a player: they can't cast more than `each_turn` of the
    /// matching spells each turn (CR 601.3).
    CantCastMoreThan {
        spells: Box<crate::predicate::CardPredicate>,
        each_turn: u8,
    },
    /// "You can cast only `count` more spells this turn": on resolution it
    /// becomes a `CantCastMoreThan` whose limit is the matching spells the
    /// player has already cast this turn plus `count` (CR 601.3, 611.2a).
    CantCastMoreThanAdditional {
        spells: Box<crate::predicate::CardPredicate>,
        count: u8,
    },
    /// The affected player has hexproof.
    Hexproof,
    /// Layer 2 (CR 613.1b): the source's controller (static ability) or
    /// the player specified at resolution controls the affected permanent.
    Control,
    /// "has all activated and triggered abilities of" the record's source
    /// definition (Koh, the Face Stealer's last chosen card), layer 6.
    HasAbilitiesOfSource,
    /// Layer 4: has all creature types (CR 205.3m), while it is a creature.
    /// A later type change that replaces its creature types or removes
    /// Creature ends it; losing abilities does not.
    AllCreatureTypes,
    /// The affected player can't gain life.
    CantGainLife,
    /// The affected player can cast spells only from their hand.
    CastOnlyFromHand,
    /// The affected player can't play lands or cast spells from their hand
    /// (CR 101.2, 305.1, 601.1a). Other zones and activated abilities of hand
    /// cards are untouched.
    CantPlayFromHand,
    /// The affected player can cast spells only any time they could cast a
    /// sorcery (CR 307.5, 101.2): this beats flash and resolution-time casts.
    CastOnlyAsSorcery,
    /// The affected player can't cast spells or activate nonmana abilities.
    CantCastOrActivateNonmana,
    /// The affected player can't cast spells or activate abilities, mana
    /// abilities included (CR 101.2, 602.5, 605.3a).
    CantCastOrActivate,
    /// The affected player can't activate abilities, mana abilities included
    /// (CR 605.3a), of the battlefield permanents the predicate matches.
    /// Cards in other zones are untouched (CR 109.2).
    CantActivate(Box<crate::predicate::CardPredicate>),
    /// The affected player plays with their hand revealed (CR 402.3).
    HandRevealed,
    /// The affected player can't lose the game and their opponents can't win it.
    CantLoseAndOpponentsCantWin,
    /// "Damage that would reduce your life total to less than 1 reduces it to
    /// 1 instead" (CR 120.3a, 614.1a). Life loss that isn't damage ignores it.
    DamageLifeFloor,
    /// The first time the affected player flips a coin each turn, they win the flip.
    FirstCoinFlipWins,
    /// During their turn, the affected player may reuse an exhaust ability if
    /// they have begun none this turn.
    ReuseExhaustOnceEachTurn,
    /// The affected player may activate each power-up ability of their
    /// permanents one more time (CR 702.193). Each source stacks.
    ExtraPowerUpActivation,
    /// The affected planeswalker's controller may activate its loyalty
    /// abilities this many more times this turn (CR 606.3).
    ExtraLoyaltyActivations(u8),
    /// The affected player may activate the loyalty abilities of each matching
    /// planeswalker they control up to `count` times each turn rather than only
    /// once (CR 606.3, CR 101.1). The predicate is asked from the static's own
    /// source; sources take the greatest count and do not stack.
    LoyaltyActivationsPerTurn {
        planeswalkers: Box<super::predicate::CardPredicate>,
        count: u8,
    },
    /// During their turn, the affected player may activate each boast ability
    /// one more time (CR 702.142a). Sources do not stack.
    ExtraBoastActivation,
    /// The affected player sees their opponents' hands (CR 402.3).
    SeesOpponentsHands,
    /// The source's controller makes the choices for the affected player
    /// while they search their own library (CR 701.23, CR 724).
    ControlledWhileSearchingLibrary,
    /// Cards the affected player finds while searching their own library are
    /// exiled instead (CR 614.1a); the source's controller may play them
    /// while they remain exiled, spending mana as though of any color.
    SearchedCardsExiled,
    /// Each pip of this color in a cost the affected player pays may cost two life.
    PayLifeForMana(Color),
    /// The affected player may spend mana as though it were mana of any type
    /// to cast spells matching the predicate.
    SpendAnyManaToCast(Box<crate::predicate::CardPredicate>),
    /// The affected player can't draw cards (CR 101.2, 121.3).
    CantDraw,
    /// The affected player can't draw more than this many cards each turn
    /// (CR 121.2b, 121.3).
    CantDrawMoreThan(u8),
    /// Spells and abilities the affected player's opponents control can't
    /// cause them to discard cards (CR 101.2, 701.9).
    OpponentEffectsCantCauseDiscard,
    /// Spells and abilities the affected player's opponents control can't
    /// cause them to sacrifice permanents (CR 101.2, 701.21).
    OpponentEffectsCantCauseSacrifice,
    /// CR 116.2c, 605.3a and 119.4: pay 1 life to add {C} at mana ability timing.
    PayLifeToAddMana,
    /// CR 614.1a, 118.8: "If you would pay life while your library has at
    /// least that many cards in it, exile that many cards from the top of
    /// your library instead." The payment still counts as made (CR 118.11).
    ExileLibraryInsteadOfPayLife,
    /// Layer 6 replaces the enchant ability with one tied to this return (CR 702.5a).
    SetEnchant(Box<EnchantCreature>),
    /// CR 106.1b: mana of any color cannot substitute for {C}.
    SpendAnyColorToCast(Box<crate::predicate::CardPredicate>),
    /// CR 106.1b: "You may spend mana as though it were mana of any color to
    /// activate abilities of [matching permanents you control]": the
    /// predicate reads the ability's source, and {C} still takes only
    /// colorless mana.
    SpendAnyColorToActivate(Box<crate::predicate::CardPredicate>),
    /// CR 305.2: no limit on the number of lands played on your turn.
    UnlimitedLandPlays,
    AttackRequirement(Box<RequiredDefender>),
    /// The affected player may look at face-down creatures their opponents
    /// control (CR 708.5).
    LookAtOpponentFaceDownCreatures,
    /// CR 509.1c: the affected creature blocks this attacker this combat if able.
    BlockRequirement(Box<RequiredAttacker>),
}

impl Modification<EffectValue> {
    /// The record's form, with every amount resolved.
    ///
    /// CR 608.2h: a spell-cost amount ("cost {X} less, where X is the life you
    /// lost this turn") is fixed as the effect resolves, not re-read at each
    /// cast. CR 107.1b: a negative amount counts as 0.
    pub fn resolve(&self, amount: impl FnMut(&EffectValue) -> i32) -> Modification<i32> {
        match self {
            Self::SpellCost(modifier) => Modification::SpellCost(modifier.lock_amount(amount)),
            // NextSpellCost is priced at the next spell's announcement (CR 601.2f).
            _ => self.map_amount(amount),
        }
    }
}

impl<N> Modification<N> {
    pub fn required_defender(&self) -> Option<crate::game_object::AttackTarget> {
        let Self::AttackRequirement(defender) = self else {
            return None;
        };
        match defender.as_ref() {
            RequiredDefender::Exact(target) => Some(*target),
            RequiredDefender::Player(_) | RequiredDefender::Object(_) => None,
        }
    }

    pub fn required_attacker(&self) -> Option<crate::game_object::ObjectId> {
        let Self::BlockRequirement(attacker) = self else {
            return None;
        };
        match attacker.as_ref() {
            RequiredAttacker::Exact(attacker) => Some(*attacker),
            RequiredAttacker::Object(_) => None,
        }
    }

    pub fn grants_mana_ability(&self) -> bool {
        match self {
            Self::GrantActivated(ability) => ability.is_mana_ability(),
            Self::GrantStatic(ability) => ability.grants_mana_ability(),
            Self::AddSubtypes(subtypes) => crate::subtype::has_basic_land_type(subtypes),
            Self::SetBasicLandType(_) | Self::SetChosenBasicLandType => true,
            _ => false,
        }
    }

    pub fn coverage_rating(&self) -> AbilityRating {
        match self {
            Self::GrantStatic(ability) => ability.coverage_rating(),
            Self::GrantActivated(_) | Self::GrantTriggered(_) | Self::Firebending(_) => {
                AbilityRating::Resolution
            }
            Self::AddSubtypes(_) if self.grants_mana_ability() => AbilityRating::Resolution,
            Self::SetBasicLandType(_) | Self::SetChosenBasicLandType => AbilityRating::Resolution,
            Self::Copy(_)
            | Self::StateBasedActionDoesntApply(_)
            | Self::SetName(_)
            | Self::SetCreatureTypes(_)
            | Self::AddTypes(_)
            | Self::RemoveTypes(_)
            | Self::SetTypes { .. }
            | Self::SetColors(_)
            | Self::AddColors(_)
            | Self::SetChosenColor
            | Self::AddChosenColor
            | Self::AddChosenCreatureType
            | Self::GrantEmbalm
            | Self::NoManaCost
            | Self::TriggersAdditionalTime
            | Self::SwitchPt
            | Self::AddSubtypes(_)
            | Self::LoseLandTypes
            | Self::BecomeCreature
            | Self::Nonlegendary
            | Self::Legendary
            | Self::AddKeywords(_)
            | Self::LoseAllAbilities
            | Self::LoseNonManaAbilities
            | Self::SetBasePt { .. }
            | Self::SetLoyalty(_)
            | Self::ModifyPt { .. }
            | Self::Restriction(_)
            | Self::Replacement(_)
            | Self::Saddled
            | Self::LoseKeywords(_)
            | Self::KeepUnspentMana(_)
            | Self::MaxHandSize(_)
            | Self::DamageCantBePrevented(_)
            | Self::SourcesDamageCantBePrevented { .. }
            | Self::NothingCanBeCountered
            | Self::AttackRequirement(_)
            | Self::BlockRequirement(_)
            | Self::EachCreatureAttacksAndAvoidsController
            | Self::CreaturesAttackEachCombat
            | Self::AttackTax(_)
            | Self::AdditionalLandPlay
            | Self::UnlimitedLandPlays
            | Self::LoyaltyAtInstantSpeed(_)
            | Self::NextCreatureCastFlash
            | Self::NextSpellFree(_)
            | Self::NextSpellHasStorm(_)
            | Self::NextSpellCost(_)
            | Self::CreatureRule(_)
            | Self::BlockRestriction(_)
            | Self::SpellCost(_)
            | Self::LifeTotalCantChange
            | Self::CantActivatePowerUp
            | Self::CantCast(_)
            | Self::CantActivate(_)
            | Self::CantCastMoreThan { .. }
            | Self::CantCastMoreThanAdditional { .. }
            | Self::Hexproof
            | Self::Control
            | Self::HasAbilitiesOfSource
            | Self::AllCreatureTypes
            | Self::CantGainLife
            | Self::CastOnlyFromHand
            | Self::CantPlayFromHand
            | Self::CastOnlyAsSorcery
            | Self::CantCastOrActivateNonmana
            | Self::CantCastOrActivate
            | Self::HandRevealed
            | Self::CantLoseAndOpponentsCantWin
            | Self::DamageLifeFloor
            | Self::FirstCoinFlipWins
            | Self::ReuseExhaustOnceEachTurn
            | Self::ExtraPowerUpActivation
            | Self::ExtraLoyaltyActivations(_)
            | Self::LoyaltyActivationsPerTurn { .. }
            | Self::ExtraBoastActivation
            | Self::SeesOpponentsHands
            | Self::LookAtOpponentFaceDownCreatures
            | Self::ControlledWhileSearchingLibrary
            | Self::SearchedCardsExiled
            | Self::PayLifeForMana(_)
            | Self::SpendAnyManaToCast(_)
            | Self::SpendAnyColorToCast(_)
            | Self::SpendAnyColorToActivate(_)
            | Self::CantDraw
            | Self::CantDrawMoreThan(_)
            | Self::OpponentEffectsCantCauseDiscard
            | Self::OpponentEffectsCantCauseSacrifice
            | Self::PayLifeToAddMana
            | Self::ExileLibraryInsteadOfPayLife
            | Self::SetEnchant(_) => AbilityRating::Listed,
        }
    }

    /// For a cast prohibition (CR 601.3): the spells it names, and how many
    /// of them the player may still cast each turn. Zero is none.
    pub fn cast_prohibition(&self) -> Option<(&crate::predicate::CardPredicate, u8)> {
        match self {
            Self::CantCast(spells) => Some((spells, 0)),
            Self::CantCastMoreThan { spells, each_turn } => Some((spells, *each_turn)),
            _ => None,
        }
    }

    /// The first `Some` among this modification's amounts, in field order.
    pub fn find_amount<'a, T>(&'a self, mut f: impl FnMut(&'a N) -> Option<T>) -> Option<T> {
        match self {
            Self::SetBasePt { power, toughness } => {
                [power, toughness].into_iter().flatten().find_map(f)
            }
            Self::ModifyPt { power, toughness } => f(power).or_else(|| f(toughness)),
            Self::SetLoyalty(loyalty) => f(loyalty),
            Self::MaxHandSize(MaxHandSize::SetTo(value)) => f(value),
            Self::Copy(_)
            | Self::StateBasedActionDoesntApply(_)
            | Self::SetName(_)
            | Self::SetCreatureTypes(_)
            | Self::AddTypes(_)
            | Self::RemoveTypes(_)
            | Self::SetTypes { .. }
            | Self::SetColors(_)
            | Self::AddColors(_)
            | Self::GrantEmbalm
            | Self::TriggersAdditionalTime
            | Self::NoManaCost
            | Self::GrantActivated(_)
            | Self::SetEnchant(_)
            | Self::GrantTriggered(_)
            | Self::GrantStatic(_)
            | Self::SwitchPt
            | Self::AddSubtypes(_)
            | Self::LoseLandTypes
            | Self::BecomeCreature
            | Self::Nonlegendary
            | Self::Legendary
            | Self::AddKeywords(_)
            | Self::LoseAllAbilities
            | Self::LoseNonManaAbilities
            | Self::Firebending(_)
            | Self::Restriction(_)
            | Self::Replacement(_)
            | Self::Saddled
            | Self::LoseKeywords(_)
            | Self::KeepUnspentMana(_)
            | Self::MaxHandSize(_)
            | Self::DamageCantBePrevented(_)
            | Self::SourcesDamageCantBePrevented { .. }
            | Self::NothingCanBeCountered
            | Self::AttackRequirement(_)
            | Self::BlockRequirement(_)
            | Self::EachCreatureAttacksAndAvoidsController
            | Self::CreaturesAttackEachCombat
            | Self::AttackTax(_)
            | Self::AdditionalLandPlay
            | Self::UnlimitedLandPlays
            | Self::LoyaltyAtInstantSpeed(_)
            | Self::NextCreatureCastFlash
            | Self::NextSpellFree(_)
            | Self::NextSpellHasStorm(_)
            | Self::NextSpellCost(_)
            | Self::CreatureRule(_)
            | Self::BlockRestriction(_)
            | Self::SpellCost(_)
            | Self::PayLifeToAddMana
            | Self::ExileLibraryInsteadOfPayLife
            | Self::LifeTotalCantChange
            | Self::CantActivatePowerUp
            | Self::CantCast(_)
            | Self::CantCastMoreThan { .. }
            | Self::CantCastMoreThanAdditional { .. }
            | Self::Hexproof
            | Self::Control
            | Self::HasAbilitiesOfSource
            | Self::AllCreatureTypes
            | Self::CantGainLife
            | Self::CantDraw
            | Self::CantDrawMoreThan(_)
            | Self::OpponentEffectsCantCauseDiscard
            | Self::OpponentEffectsCantCauseSacrifice
            | Self::CastOnlyFromHand
            | Self::CantPlayFromHand
            | Self::CastOnlyAsSorcery
            | Self::CantCastOrActivateNonmana
            | Self::CantCastOrActivate
            | Self::CantActivate(_)
            | Self::HandRevealed
            | Self::FirstCoinFlipWins
            | Self::ReuseExhaustOnceEachTurn
            | Self::ExtraPowerUpActivation
            | Self::ExtraLoyaltyActivations(_)
            | Self::LoyaltyActivationsPerTurn { .. }
            | Self::ExtraBoastActivation
            | Self::SeesOpponentsHands
            | Self::LookAtOpponentFaceDownCreatures
            | Self::ControlledWhileSearchingLibrary
            | Self::SearchedCardsExiled
            | Self::PayLifeForMana(_)
            | Self::SpendAnyManaToCast(_)
            | Self::SpendAnyColorToCast(_)
            | Self::SpendAnyColorToActivate(_)
            | Self::SetChosenColor
            | Self::AddChosenColor
            | Self::AddChosenCreatureType
            | Self::SetBasicLandType(_)
            | Self::SetChosenBasicLandType
            | Self::CantLoseAndOpponentsCantWin
            | Self::DamageLifeFloor => None,
        }
    }

    /// The flat observation name of the rule carried by this record.
    pub fn record_name(&self) -> &'static str {
        match self {
            Self::Restriction(kind) => kind.name(),
            Self::Replacement(effect) => effect.name(),
            _ => self.into_str(),
        }
    }

    pub fn replacement(effect: ReplacementEffect) -> Self {
        Self::Replacement(Box::new(effect))
    }

    /// A fixed power/toughness bonus (layer 7c).
    pub fn pump(power: i32, toughness: i32) -> Self
    where
        N: From<i32>,
    {
        Self::ModifyPt {
            power: power.into(),
            toughness: toughness.into(),
        }
    }

    /// Whether this modification can give a permanent the Creature card type.
    pub fn grants_creature_type(&self) -> bool {
        match self {
            Self::BecomeCreature => true,
            Self::AddTypes(types) | Self::SetTypes { types, .. } => {
                types.contains(&CardType::Creature)
            }
            _ => false,
        }
    }

    pub fn map_amount<M>(&self, mut amount: impl FnMut(&N) -> M) -> Modification<M> {
        match self {
            Self::Copy(values) => Modification::Copy(values.clone()),
            Self::StateBasedActionDoesntApply(action) => {
                Modification::StateBasedActionDoesntApply(*action)
            }
            Self::SetName(name) => Modification::SetName(*name),
            Self::SetCreatureTypes(types) => Modification::SetCreatureTypes(types.clone()),
            Self::AddTypes(types) => Modification::AddTypes(types.clone()),
            Self::RemoveTypes(types) => Modification::RemoveTypes(types.clone()),
            Self::SetTypes { types, subtypes } => Modification::SetTypes {
                types: types.clone(),
                subtypes: subtypes.clone(),
            },
            Self::SetColors(colors) => Modification::SetColors(colors.clone()),
            Self::AddColors(colors) => Modification::AddColors(colors.clone()),
            Self::SetChosenColor => Modification::SetChosenColor,
            Self::AddChosenColor => Modification::AddChosenColor,
            Self::AddChosenCreatureType => Modification::AddChosenCreatureType,
            Self::SetBasicLandType(subtype) => Modification::SetBasicLandType(*subtype),
            Self::SetChosenBasicLandType => Modification::SetChosenBasicLandType,
            Self::GrantEmbalm => Modification::GrantEmbalm,
            Self::TriggersAdditionalTime => Modification::TriggersAdditionalTime,
            Self::NoManaCost => Modification::NoManaCost,
            Self::GrantActivated(ability) => Modification::GrantActivated(ability.clone()),
            Self::AttackRequirement(defender) => Modification::AttackRequirement(defender.clone()),
            Self::BlockRequirement(attacker) => Modification::BlockRequirement(attacker.clone()),
            Self::SetEnchant(enchant) => Modification::SetEnchant(enchant.clone()),
            Self::GrantTriggered(ability) => Modification::GrantTriggered(ability.clone()),
            Self::GrantStatic(ability) => Modification::GrantStatic(ability.clone()),
            Self::SwitchPt => Modification::SwitchPt,
            Self::AddSubtypes(subtypes) => Modification::AddSubtypes(subtypes.clone()),
            Self::LoseLandTypes => Modification::LoseLandTypes,
            Self::BecomeCreature => Modification::BecomeCreature,
            Self::Nonlegendary => Modification::Nonlegendary,
            Self::Legendary => Modification::Legendary,
            Self::AddKeywords(keywords) => Modification::AddKeywords(*keywords),
            Self::LoseAllAbilities => Modification::LoseAllAbilities,
            Self::LoseNonManaAbilities => Modification::LoseNonManaAbilities,
            Self::Firebending(amount) => Modification::Firebending(*amount),
            Self::SetBasePt { power, toughness } => Modification::SetBasePt {
                power: power.as_ref().map(&mut amount),
                toughness: toughness.as_ref().map(&mut amount),
            },
            Self::ModifyPt { power, toughness } => Modification::ModifyPt {
                power: amount(power),
                toughness: amount(toughness),
            },
            Self::SetLoyalty(loyalty) => Modification::SetLoyalty(amount(loyalty)),
            Self::Restriction(kind) => Modification::Restriction(*kind),
            Self::Replacement(effect) => Modification::Replacement(effect.clone()),
            Self::Saddled => Modification::Saddled,
            Self::LoseKeywords(keywords) => Modification::LoseKeywords(*keywords),
            Self::KeepUnspentMana(color) => Modification::KeepUnspentMana(*color),
            Self::LoyaltyAtInstantSpeed(p) => Modification::LoyaltyAtInstantSpeed(p.clone()),
            Self::AdditionalLandPlay => Modification::AdditionalLandPlay,
            Self::UnlimitedLandPlays => Modification::UnlimitedLandPlays,
            Self::MaxHandSize(change) => Modification::MaxHandSize(change.map_amount(&mut amount)),
            Self::DamageCantBePrevented(kind) => Modification::DamageCantBePrevented(*kind),
            Self::SourcesDamageCantBePrevented { kind, sources } => {
                Modification::SourcesDamageCantBePrevented {
                    kind: *kind,
                    sources: sources.clone(),
                }
            }
            Self::NothingCanBeCountered => Modification::NothingCanBeCountered,
            Self::EachCreatureAttacksAndAvoidsController => {
                Modification::EachCreatureAttacksAndAvoidsController
            }
            Self::CreaturesAttackEachCombat => Modification::CreaturesAttackEachCombat,
            Self::AttackTax(cost) => Modification::AttackTax(cost.clone()),
            Self::NextCreatureCastFlash => Modification::NextCreatureCastFlash,
            Self::NextSpellFree(p) => Modification::NextSpellFree(p.clone()),
            Self::NextSpellHasStorm(p) => Modification::NextSpellHasStorm(p.clone()),
            Self::NextSpellCost(modifier) => Modification::NextSpellCost(modifier.clone()),
            Self::CreatureRule(rule) => Modification::CreatureRule(*rule),
            Self::BlockRestriction(r) => Modification::BlockRestriction(r.clone()),
            Self::SpellCost(modifier) => Modification::SpellCost(modifier.clone()),
            Self::PayLifeToAddMana => Modification::PayLifeToAddMana,
            Self::ExileLibraryInsteadOfPayLife => Modification::ExileLibraryInsteadOfPayLife,
            Self::LifeTotalCantChange => Modification::LifeTotalCantChange,
            Self::CantActivatePowerUp => Modification::CantActivatePowerUp,
            Self::CantCast(spells) => Modification::CantCast(spells.clone()),
            Self::CantActivate(permanents) => Modification::CantActivate(permanents.clone()),
            Self::CantCastMoreThan { spells, each_turn } => Modification::CantCastMoreThan {
                spells: spells.clone(),
                each_turn: *each_turn,
            },
            Self::CantCastMoreThanAdditional { spells, count } => {
                Modification::CantCastMoreThanAdditional {
                    spells: spells.clone(),
                    count: *count,
                }
            }
            Self::CantGainLife => Modification::CantGainLife,
            Self::CantDraw => Modification::CantDraw,
            Self::CantDrawMoreThan(limit) => Modification::CantDrawMoreThan(*limit),
            Self::OpponentEffectsCantCauseDiscard => Modification::OpponentEffectsCantCauseDiscard,
            Self::OpponentEffectsCantCauseSacrifice => {
                Modification::OpponentEffectsCantCauseSacrifice
            }
            Self::CastOnlyFromHand => Modification::CastOnlyFromHand,
            Self::CantPlayFromHand => Modification::CantPlayFromHand,
            Self::CastOnlyAsSorcery => Modification::CastOnlyAsSorcery,
            Self::CantCastOrActivateNonmana => Modification::CantCastOrActivateNonmana,
            Self::CantCastOrActivate => Modification::CantCastOrActivate,
            Self::HandRevealed => Modification::HandRevealed,
            Self::CantLoseAndOpponentsCantWin => Modification::CantLoseAndOpponentsCantWin,
            Self::DamageLifeFloor => Modification::DamageLifeFloor,
            Self::FirstCoinFlipWins => Modification::FirstCoinFlipWins,
            Self::ReuseExhaustOnceEachTurn => Modification::ReuseExhaustOnceEachTurn,
            Self::ExtraPowerUpActivation => Modification::ExtraPowerUpActivation,
            Self::ExtraLoyaltyActivations(n) => Modification::ExtraLoyaltyActivations(*n),
            Self::LoyaltyActivationsPerTurn {
                planeswalkers,
                count,
            } => Modification::LoyaltyActivationsPerTurn {
                planeswalkers: planeswalkers.clone(),
                count: *count,
            },
            Self::ExtraBoastActivation => Modification::ExtraBoastActivation,
            Self::SeesOpponentsHands => Modification::SeesOpponentsHands,
            Self::LookAtOpponentFaceDownCreatures => Modification::LookAtOpponentFaceDownCreatures,
            Self::ControlledWhileSearchingLibrary => Modification::ControlledWhileSearchingLibrary,
            Self::SearchedCardsExiled => Modification::SearchedCardsExiled,
            Self::PayLifeForMana(color) => Modification::PayLifeForMana(*color),
            Self::SpendAnyManaToCast(spells) => Modification::SpendAnyManaToCast(spells.clone()),
            Self::SpendAnyColorToCast(spells) => Modification::SpendAnyColorToCast(spells.clone()),
            Self::SpendAnyColorToActivate(sources) => {
                Modification::SpendAnyColorToActivate(sources.clone())
            }
            Self::Hexproof => Modification::Hexproof,
            Self::Control => Modification::Control,
            Self::HasAbilitiesOfSource => Modification::HasAbilitiesOfSource,
            Self::AllCreatureTypes => Modification::AllCreatureTypes,
        }
    }
}

/// Exceptions applied to copiable characteristics (CR 707.9b). Keep the
/// serialized vocabulary shared with continuous modifications for saved policies.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
#[serde(rename = "Modification")]
pub enum CopyException<N = i32> {
    AddSubtypes(Vec<SubtypeId>),
    SetCreatureTypes(Vec<SubtypeId>),
    AddTypes(Vec<CardType>),
    SetTypes {
        types: Vec<CardType>,
        subtypes: Vec<SubtypeId>,
    },
    SetColors(Colors),
    BecomeCreature,
    GrantActivated(Box<ActivatedAbilityDefinition>),
    GrantTriggered(Box<TriggeredAbility>),
    GrantStatic(Box<StaticAbility>),
    /// "Except it has [ability] if that creature doesn't have [ability]"
    /// (Flesh Duplicate): granted only when the copiable values have no
    /// static of the same kind, whatever its amount.
    GrantStaticIfAbsent(Box<StaticAbility>),
    Nonlegendary,
    /// "Except it has no mana cost" (CR 707.9b, 702.128a).
    NoManaCost,
    /// "Except its name is X" (CR 707.9b): part of the copiable values, so a
    /// copy of the copy keeps it.
    SetName(crate::symbol::NameId),
    /// "Except it's legendary" (CR 707.9b).
    Legendary,
    AddKeywords(Keywords),
    SetBasePt {
        power: Option<N>,
        toughness: Option<N>,
    },
    /// "Except its starting loyalty is N" (CR 306.5b, 707.9b): part of the
    /// copiable values, so a copy of the copy keeps it.
    SetLoyalty(N),
    /// "Except it's [colors] in addition to its other colors" (CR 707.9b): the
    /// copiable values gain the colors, and color-defining abilities stay
    /// (CR 707.9d).
    AddColors(Colors),
}

impl<N> CopyException<N> {
    /// The first `Some` among this exception's amounts, in field order.
    pub fn find_amount<'a, T>(&'a self, mut f: impl FnMut(&'a N) -> Option<T>) -> Option<T> {
        match self {
            Self::SetBasePt { power, toughness } => {
                [power, toughness].into_iter().flatten().find_map(f)
            }
            Self::SetLoyalty(loyalty) => f(loyalty),
            Self::AddSubtypes(_)
            | Self::SetCreatureTypes(_)
            | Self::AddTypes(_)
            | Self::SetTypes { .. }
            | Self::SetColors(_)
            | Self::AddColors(_)
            | Self::BecomeCreature
            | Self::GrantActivated(_)
            | Self::GrantTriggered(_)
            | Self::GrantStatic(_)
            | Self::GrantStaticIfAbsent(_)
            | Self::Nonlegendary
            | Self::NoManaCost
            | Self::SetName(_)
            | Self::Legendary
            | Self::AddKeywords(_) => None,
        }
    }

    /// The same exception with each amount replaced by `amount` of it: read
    /// at resolution into a number, or a resolved number back into a value
    /// for description.
    pub fn map<M>(&self, mut amount: impl FnMut(&N) -> M) -> CopyException<M> {
        match self {
            Self::SetBasePt { power, toughness } => CopyException::SetBasePt {
                power: power.as_ref().map(&mut amount),
                toughness: toughness.as_ref().map(amount),
            },
            Self::SetLoyalty(loyalty) => CopyException::SetLoyalty(amount(loyalty)),
            Self::AddSubtypes(types) => CopyException::AddSubtypes(types.clone()),
            Self::SetCreatureTypes(types) => CopyException::SetCreatureTypes(types.clone()),
            Self::AddTypes(types) => CopyException::AddTypes(types.clone()),
            Self::SetTypes { types, subtypes } => CopyException::SetTypes {
                types: types.clone(),
                subtypes: subtypes.clone(),
            },
            Self::SetColors(colors) => CopyException::SetColors(colors.clone()),
            Self::AddColors(colors) => CopyException::AddColors(colors.clone()),
            Self::BecomeCreature => CopyException::BecomeCreature,
            Self::GrantActivated(ability) => CopyException::GrantActivated(ability.clone()),
            Self::GrantTriggered(ability) => CopyException::GrantTriggered(ability.clone()),
            Self::GrantStatic(ability) => CopyException::GrantStatic(ability.clone()),
            Self::GrantStaticIfAbsent(ability) => {
                CopyException::GrantStaticIfAbsent(ability.clone())
            }
            Self::Nonlegendary => CopyException::Nonlegendary,
            Self::NoManaCost => CopyException::NoManaCost,
            Self::SetName(name) => CopyException::SetName(*name),
            Self::Legendary => CopyException::Legendary,
            Self::AddKeywords(keywords) => CopyException::AddKeywords(*keywords),
        }
    }
}

impl<N: Clone> CopyException<N> {
    /// Common representation for text and policy projection.
    pub fn modification(&self) -> Modification<N> {
        match self {
            Self::SetBasePt { power, toughness } => Modification::SetBasePt {
                power: power.clone(),
                toughness: toughness.clone(),
            },
            Self::AddSubtypes(types) => Modification::AddSubtypes(types.clone()),
            Self::SetCreatureTypes(types) => Modification::SetCreatureTypes(types.clone()),
            Self::AddTypes(types) => Modification::AddTypes(types.clone()),
            Self::SetTypes { types, subtypes } => Modification::SetTypes {
                types: types.clone(),
                subtypes: subtypes.clone(),
            },
            Self::SetColors(colors) => Modification::SetColors(colors.clone()),
            Self::AddColors(colors) => Modification::AddColors(colors.clone()),
            Self::BecomeCreature => Modification::BecomeCreature,
            Self::GrantActivated(ability) => Modification::GrantActivated(ability.clone()),
            Self::GrantTriggered(ability) => Modification::GrantTriggered(ability.clone()),
            Self::GrantStatic(ability) | Self::GrantStaticIfAbsent(ability) => {
                Modification::GrantStatic(ability.clone())
            }
            Self::Nonlegendary => Modification::Nonlegendary,
            Self::NoManaCost => Modification::NoManaCost,
            Self::SetName(name) => Modification::SetName(*name),
            Self::Legendary => Modification::Legendary,
            Self::AddKeywords(keywords) => Modification::AddKeywords(*keywords),
            Self::SetLoyalty(loyalty) => Modification::SetLoyalty(loyalty.clone()),
        }
    }
}

impl CopyException {
    pub fn apply(&self, definition: &mut PrintedCharacteristics) {
        match self {
            Self::AddSubtypes(subtypes) => {
                for subtype in subtypes {
                    // CR 205.3d: the copied card types, not the original
                    // permanent's animation or other layer effects, matter.
                    if definition
                        .types
                        .types
                        .iter()
                        .any(|&kind| subtype.corresponds_to(kind))
                        && !definition.subtypes.contains(subtype)
                    {
                        definition.subtypes.push(*subtype);
                    }
                }
            }
            Self::SetCreatureTypes(types) => {
                definition
                    .subtypes
                    .retain(|subtype| !subtype.is_creature_type());
                definition.subtypes.extend_from_slice(types);
                definition.keywords = definition
                    .keywords
                    .without(Keywords::of(&[crate::card::Keyword::Changeling]));
                omit_copy_cda(definition, |modification| match modification {
                    Modification::AllCreatureTypes | Modification::SetCreatureTypes(_) => true,
                    Modification::AddSubtypes(types)
                    | Modification::SetTypes {
                        subtypes: types, ..
                    } => types.iter().any(|subtype| subtype.is_creature_type()),
                    _ => false,
                });
            }
            Self::BecomeCreature => {
                definition.types.types.insert(CardType::Creature);
            }
            Self::AddTypes(types) => definition.types.types.extend(types),
            Self::SetTypes { types, subtypes } => {
                // CR 205.1a and 205.3d: keep spell types and subtypes of
                // surviving types whose subtype category wasn't set.
                let mut new_types = std::mem::take(&mut definition.types);
                new_types
                    .types
                    .retain(|kind| matches!(kind, CardType::Instant | CardType::Sorcery));
                new_types.types.extend(types);
                let keeps_subtype = |subtype: &SubtypeId| {
                    new_types
                        .types
                        .iter()
                        .any(|&kind| subtype.corresponds_to(kind))
                        && !subtypes
                            .iter()
                            .any(|set| set.category() == subtype.category())
                };
                definition.subtypes.retain(|subtype| keeps_subtype(subtype));
                definition.subtypes.extend_from_slice(subtypes);
                let keeps_creature_types = new_types.has_creature_subtypes()
                    && !subtypes.iter().any(|subtype| subtype.is_creature_type());
                if !keeps_creature_types {
                    definition.keywords = definition
                        .keywords
                        .without(Keywords::of(&[crate::card::Keyword::Changeling]));
                }
                omit_copy_cda(definition, |modification| match modification {
                    Modification::AddTypes(_)
                    | Modification::SetTypes { .. }
                    | Modification::BecomeCreature => true,
                    Modification::AllCreatureTypes | Modification::SetCreatureTypes(_) => {
                        !keeps_creature_types
                    }
                    Modification::AddSubtypes(types) => {
                        types.iter().any(|subtype| !keeps_subtype(subtype))
                    }
                    _ => false,
                });
                definition.types = new_types;
            }
            Self::SetColors(colors) => {
                definition.color_override = Some(colors.clone());
                omit_copy_cda(definition, |modification| {
                    matches!(
                        modification,
                        Modification::SetColors(_) | Modification::AddColors(_)
                    )
                });
            }
            Self::AddColors(colors) => {
                let combined = definition.colors().union(colors).copied().collect();
                definition.color_override = Some(combined);
            }
            // "Except it has [this card's] other abilities" (CR 707.9b).
            Self::GrantActivated(ability) => {
                definition.activated_abilities.push((**ability).clone())
            }
            Self::GrantTriggered(ability) => definition.abilities.push((**ability).clone()),
            Self::GrantStatic(ability) => definition.add_static((**ability).clone()),
            Self::GrantStaticIfAbsent(ability) => {
                let kind = std::mem::discriminant(&**ability);
                if !definition
                    .statics
                    .iter()
                    .any(|present| std::mem::discriminant(present) == kind)
                {
                    definition.add_static((**ability).clone());
                }
            }
            Self::Nonlegendary => definition.supertypes.remove_legendary(),
            Self::NoManaCost => definition.mana_cost = None,
            Self::SetName(name) => definition.name = *name,
            Self::Legendary => {
                if !definition.is_legendary() {
                    definition.supertypes.push("Legendary".into());
                }
            }
            Self::AddKeywords(keywords) => {
                definition.keywords = definition.keywords.union(*keywords);
            }
            Self::SetBasePt { power, toughness } => {
                // CR 707.9d: a copy with fixed P/T omits any CDA that defines
                // either characteristic being replaced.
                omit_copy_cda(definition, |modification| {
                    matches!(modification, Modification::SetBasePt {
                        power: defined_power, toughness: defined_toughness,
                    } if (power.is_some() && defined_power.is_some())
                        || (toughness.is_some() && defined_toughness.is_some()))
                });
                definition.power = power.or(definition.power);
                definition.toughness = toughness.or(definition.toughness);
            }
            Self::SetLoyalty(loyalty) => definition.loyalty = Some(*loyalty),
        }
    }
}

/// CR 707.9d: an exception that defines a characteristic omits its CDA.
fn omit_copy_cda(
    definition: &mut PrintedCharacteristics,
    defines_characteristic: impl Fn(&Modification<EffectValue>) -> bool,
) {
    definition.statics.retain(|ability| {
        !matches!(ability, StaticAbility::Continuous(effect)
            if effect.characteristic_defining && effect.modifications.iter().any(&defines_characteristic))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::Keyword;

    /// CR 707.9b: a name and supertype exception edits the copiable values,
    /// which a later copy of the copy reads.
    #[test]
    fn name_and_legendary_exceptions_rewrite_the_copiable_values() {
        let mut values = PrintedCharacteristics {
            name: "Glider Staff".into(),
            ..Default::default()
        };
        CopyException::SetName("Absorbing Man".into()).apply(&mut values);
        CopyException::Legendary.apply(&mut values);
        CopyException::Legendary.apply(&mut values);
        assert_eq!(values.name, "Absorbing Man");
        assert_eq!(values.supertypes, ["Legendary"]);
    }

    #[test]
    fn modification_restriction_replacement_and_static_variants_are_disjoint() {
        use strum::VariantNames;

        use crate::card::StaticScope;

        // Both containers wrap the same rule type under the same name.
        let rule = Restriction::CantBlock;
        let temporary: Modification = Modification::Restriction(rule);
        let printed = StaticAbility::restriction(StaticScope::This, rule);
        assert!(matches!(temporary, Modification::Restriction(kind) if kind == rule));
        assert!(matches!(printed, StaticAbility::Restriction(ability) if ability.kind == rule));

        let enums = [
            ("Modification", Modification::<i32>::VARIANTS),
            ("StaticAbility", StaticAbility::VARIANTS),
            ("Restriction", Restriction::VARIANTS),
            ("ReplacementEffect", ReplacementEffect::VARIANTS),
        ];
        for (i, &(left, names)) in enums.iter().enumerate() {
            for &(right, other_names) in &enums[i + 1..] {
                for name in names {
                    // These containers express the same rules, including
                    // additional triggers scoped by a static ability or
                    // recorded on a creature by a continuous effect.
                    if left == "Modification"
                        && right == "StaticAbility"
                        && matches!(
                            *name,
                            "Restriction"
                                | "CreatureRule"
                                | "BlockRestriction"
                                | "TriggersAdditionalTime"
                                | "AttackTax"
                        )
                    {
                        continue;
                    }
                    assert!(
                        !other_names.contains(name),
                        "{left} and {right} share {name}"
                    );
                }
            }
        }
    }

    #[test]
    fn copy_exceptions_omit_cdas_for_replaced_color_and_creature_types() {
        let pt = StaticAbility::cda(vec![Modification::SetBasePt {
            power: Some(EffectValue::Fixed(2)),
            toughness: Some(EffectValue::Fixed(2)),
        }]);
        let mut printing = PrintedCharacteristics {
            subtypes: vec!["Clue".into(), "Bird".into()],
            keywords: Keywords::of(&[Keyword::Changeling, Keyword::Flying]),
            statics: vec![
                StaticAbility::cda(vec![Modification::SetColors([Color::Blue].into())]),
                StaticAbility::cda(vec![Modification::AllCreatureTypes]),
                pt.clone(),
            ],
            ..Default::default()
        };
        CopyException::SetCreatureTypes(vec!["Frog".into()]).apply(&mut printing);
        CopyException::SetColors([Color::Green].into()).apply(&mut printing);
        assert_eq!(printing.subtypes, ["Clue", "Frog"]);
        assert_eq!(printing.colors(), [Color::Green].into());
        assert_eq!(printing.keywords, Keywords::of(&[Keyword::Flying]));
        assert_eq!(printing.statics, [pt]);
    }

    /// CR 707.9b: "in addition to its other colors" keeps the copied colors.
    #[test]
    fn adding_a_copy_color_keeps_the_copied_colors() {
        let mut printing = PrintedCharacteristics {
            mana_cost: Some(crate::mana::ManaCost::parse("{1}{G}")),
            ..Default::default()
        };
        CopyException::AddColors([Color::Black].into()).apply(&mut printing);
        assert_eq!(printing.colors(), [Color::Green, Color::Black].into());
    }

    #[test]
    fn a_copy_type_replacement_drops_inapplicable_subtypes_and_type_cdas() {
        use crate::card::CardTypes;

        let mut printing = PrintedCharacteristics {
            types: CardTypes::new([CardType::Artifact, CardType::Creature]),
            subtypes: vec!["Equipment".into(), "Dog".into()],
            supertypes: ["Legendary".into()].into_iter().collect(),
            keywords: Keywords::of(&[Keyword::Changeling, Keyword::Flying]),
            statics: vec![StaticAbility::cda(vec![Modification::AllCreatureTypes])],
            ..Default::default()
        };
        CopyException::SetTypes {
            types: vec![CardType::Creature],
            subtypes: vec!["Demon".into()],
        }
        .apply(&mut printing);
        assert_eq!(printing.types, CardTypes::new([CardType::Creature]));
        assert_eq!(printing.subtypes, ["Demon"]);
        assert_eq!(printing.supertypes, ["Legendary"]);
        assert_eq!(printing.keywords, Keywords::of(&[Keyword::Flying]));
        assert!(printing.statics.is_empty());
    }
}

/// A copy effect (CR 707.2) on the object it makes a copy: what it copies
/// and the exceptions that are part of its copiable values. `Object`'s
/// definition is the result; this keeps the inputs for observation.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, crate::walk::Walk)]
pub struct CopyEffect {
    /// The printed definition at the root of the copy chain.
    pub of: CardDefId,
    /// Exceptions in the order they applied, a copied copy's first: a copy
    /// of a copy inherits them (CR 707.9b).
    pub exceptions: Vec<CopyException>,
    /// CR 607.5: the linked set each retained ability keeps, by the index in
    /// `exceptions` of the `GrantActivated` that gives it.
    #[serde(skip)]
    pub linked_sets: Vec<(usize, crate::ability::AbilitySet)>,
}

impl CopyEffect {
    pub(crate) fn new(of: CardDefId) -> Self {
        Self {
            of,
            exceptions: Vec::new(),
            linked_sets: Vec::new(),
        }
    }

    /// The retained links by ability slot, for a face this copy shows with
    /// `activated_len` activated abilities. Each shown face has every
    /// `GrantActivated` exception appended, in order, after its own.
    pub fn retained_links(
        &self,
        activated_len: usize,
    ) -> impl Iterator<Item = (usize, crate::ability::AbilitySet)> + '_ {
        self.linked_sets.iter().map(move |&(index, set)| {
            let following = self.exceptions[index..]
                .iter()
                .filter(|exception| matches!(exception, CopyException::GrantActivated(_)))
                .count();
            (activated_len - following, set)
        })
    }
}

/// How long a continuous effect lasts.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    strum::IntoStaticStr,
    crate::walk::Walk,
)]
pub enum EffectDuration {
    /// Ends in the cleanup step (CR 514.2).
    EndOfTurn,
    /// No stated duration: for the rest of the game, or for as long as an
    /// affected object remains the same object (CR 400.7).
    Indefinite,
    /// "For as long as you control [this]": ends once the effect's
    /// controller no longer controls its exact source object (CR 611.2b).
    WhileYouControlSource,
    /// "Until your next turn": ends as the record controller's next turn
    /// begins, before that turn's untap step phases anything in (CR 502.1).
    UntilYourNextTurn,
    /// "Until the end of your next turn": becomes `EndOfTurn` as the record
    /// controller's next turn begins, then ends in that turn's cleanup step.
    UntilEndOfYourNextTurn,
    /// Ends when the exact exiled source is cast (CR 611.2).
    UntilSourceCastFromExile,
    /// "It doesn't untap during its controller's next untap step": ends
    /// after the untap step of the affected permanent's controller at that
    /// time, whether or not it would have untapped.
    ControllersNextUntapStep,
    /// "During its controller's next turn" (CR 611.2a): waits until a turn
    /// of the affected permanent's controller at that time begins, then
    /// lasts through that turn (as `EndOfTurn`). Until then it binds nothing.
    ControllersNextTurn,
    /// "Won't untap during your next untap step" (exert, CR 701.43a): binds
    /// only on the record controller's untap step and ends after it, whoever
    /// controls the affected permanent by then.
    YourNextUntapStep,
    /// "For as long as [this] remains on the battlefield": ends once its
    /// exact source object leaves the battlefield, whoever controls it
    /// (CR 611.2b).
    WhileSourceOnBattlefield,
    /// "For as long as [this] remains tapped": never starts if its exact
    /// source isn't tapped, and ends once it untaps, leaves the battlefield
    /// or phases out, whoever controls it (CR 611.2b).
    WhileSourceTapped,
    /// "For as long as it's [designation]": ends for good once the affected
    /// permanent loses the designation (CR 611.2b). Phasing out keeps
    /// designations (CR 702.26d), so it doesn't end this.
    WhileAffectedHasDesignation(crate::permanent::Designation),
    /// "For as long as [that permanent] has a [kind] counter on it": ends
    /// for good once the affected object has none, even if it gets another
    /// later (CR 611.2b).
    WhileAffectedHasCounter(crate::permanent::CounterKind),
    /// "For as long as it remains tapped": never starts on an affected
    /// permanent that isn't tapped, and ends for good once it untaps, leaves
    /// the battlefield or phases out (CR 611.2b).
    WhileAffectedTapped,
    /// "Until end of combat": ends as the end of combat step ends, or in the
    /// cleanup step if combat never ended (CR 511.3, 514.2).
    EndOfCombat,
    /// "Until you lose control of [it]" (CR 702.62a): ends once someone other
    /// than the record controller controls the affected permanent.
    WhileYouControlAffected,
    /// "While [this] is attached" (CR 702.151b): ends once the affected
    /// attachment is unattached or leaves the battlefield (CR 611.2b), even if
    /// the ability that started it is gone.
    WhileAttached,
    /// "For as long as that Aura is attached to it" (CR 611.2b): like
    /// `WhileAttached`, bound to the attachment the trigger remembered
    /// (`remembered[0]`) rather than to the ability's source, so the effect
    /// outlives its source. It never starts if that attachment is no longer
    /// attached to the affected permanent.
    WhileRememberedAttached,
    /// "Until the next end step" (CR 611.2a, 513.1a): ends as the next end
    /// step begins, before its "at the beginning of the end step" triggers
    /// look. Made during an end step, it survives that turn's cleanup (CR
    /// 514.2 ends only `EndOfTurn` records) and lasts to the next turn's.
    UntilNextEndStep,
}

impl EffectDuration {
    /// Whether the effect lasts only while its exact source stays as it was.
    pub(crate) fn source_reads(self) -> super::ability::ContextMask {
        match self {
            Self::WhileYouControlSource
            | Self::WhileSourceOnBattlefield
            | Self::WhileSourceTapped
            | Self::WhileAttached
            | Self::UntilSourceCastFromExile => super::ability::ContextMask::SOURCE_OBJECT,
            Self::WhileRememberedAttached => super::ability::ContextMask::REMEMBERED,
            Self::WhileYouControlAffected
            | Self::EndOfTurn
            | Self::EndOfCombat
            | Self::Indefinite
            | Self::UntilNextEndStep
            | Self::UntilYourNextTurn
            | Self::UntilEndOfYourNextTurn
            | Self::ControllersNextUntapStep
            | Self::ControllersNextTurn
            | Self::YourNextUntapStep
            | Self::WhileAffectedHasCounter(_)
            | Self::WhileAffectedTapped
            | Self::WhileAffectedHasDesignation(_) => super::ability::ContextMask::NONE,
        }
    }
}

/// Whom a continuous effect record affects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, crate::walk::Walk)]
pub enum Affected {
    Player(PlayerId),
    /// Waiting to bind to the next spell this player actually casts (CR 601.2i).
    NextSpell(PlayerId),
    /// One stack or battlefield incarnation; the record ends when it changes zones
    /// (CR 400.7). An effect affecting a set fixed at resolution (CR 611.2c)
    /// is one record per object, sharing a timestamp.
    Object(#[serde(serialize_with = "crate::game_object::exact")] ObjectId),
    /// CR 601.3b, 611.2c: waiting for a spell of the specified type.
    NextSpellOfType(PlayerId, crate::card::CardType),
}

impl Affected {
    pub fn next_spell_selector(self) -> Option<crate::ability::ObjectSelector> {
        use crate::ability::ObjectSelector;
        match self {
            Self::NextSpell(_) => Some(ObjectSelector::NextSpellYouCast),
            Self::NextSpellOfType(_, kind) => Some(ObjectSelector::NextSpellOfType(kind)),
            _ => None,
        }
    }
}

/// One continuous effect from a resolved spell or ability.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, crate::walk::Walk)]
pub struct ContinuousEffect {
    /// From the game's object-id clock, shared with permanents' timestamps
    /// (CR 613.7).
    pub timestamp: Timestamp,
    /// The definition of the spell or ability's source, kept after the
    /// source leaves (last-known information).
    pub source: Option<CardDefId>,
    pub controller: PlayerId,
    pub affected: Affected,
    pub modification: Modification,
    pub duration: EffectDuration,
    /// The exact source object for a source-bound duration or for a player
    /// replacement, protection, or granted static.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::game_object::exact")]
    pub source_object: Option<ObjectId>,
}

impl ContinuousEffect {
    pub fn affects_object(&self, object: ObjectId) -> bool {
        self.affected == Affected::Object(object)
    }

    pub fn affects_player(&self, player: PlayerId) -> bool {
        self.affected == Affected::Player(player)
    }
}

/// Categories of player records consulted while pricing or spending a spell.
#[derive(Clone, Copy)]
pub enum SpellCostRecord {
    Increase = 1,
    GenericReduction = 2,
    ManaReduction = 4,
    OneShot = 8,
    FaceDownGenericReduction = 16,
    ReadsCastMove = 32,
}

impl SpellCostRecord {
    fn bits(modification: &Modification) -> u8 {
        let (modifier, one_shot) = match modification {
            Modification::SpellCost(modifier) => (modifier, 0),
            Modification::NextSpellCost(modifier) => (modifier, Self::OneShot as u8),
            _ => return 0,
        };
        let price = match modifier.change {
            CostChange::Increase(_) => Self::Increase as u8,
            CostChange::Reduce {
                amount: ManaAmount::Generic(_),
                ..
            } => {
                // A top-level flag is required even when the predicate has alternatives.
                if modifier.condition.is_none()
                    && modifier.target.is_none()
                    && matches!(&modifier.subject, CostSubject::Spells { predicate, .. }
                        if predicate.fast().has(crate::predicate::FastFlag::FaceDown))
                {
                    Self::FaceDownGenericReduction as u8
                } else {
                    Self::GenericReduction as u8
                }
            }
            CostChange::Reduce {
                amount: ManaAmount::Mana(_) | ManaAmount::Repeated { .. },
                ..
            } => Self::ManaReduction as u8,
            CostChange::Alternative(_) | CostChange::Loyalty(_) | CostChange::IncreaseLife(_) => 0,
        };
        // Only these inputs can make CostModification::reads_cast_move true.
        let reads = modifier.condition.is_some()
            || !matches!(modifier.amount(), None | Some(EffectValue::Fixed(_)));
        price | one_shot | if reads { Self::ReadsCastMove as u8 } else { 0 }
    }
}

/// Player records queried repeatedly while enumerating casts and payments.
#[derive(Clone, Copy)]
pub enum PlayerEffectRecord {
    Spending = 1,
    PayLifeForMana = 2,
    LifeTotalCantChange = 4,
    ExileLibraryInsteadOfPayLife = 8,
    NextCreatureCastFlash = 16,
    NextSpellFree = 32,
    CantPlayFromHand = 64,
    PayLifeToAddMana = 128,
}

impl PlayerEffectRecord {
    fn bits(modification: &Modification) -> u8 {
        let kind = match modification {
            Modification::SpendAnyManaToCast(_) | Modification::SpendAnyColorToCast(_) => {
                Self::Spending
            }
            Modification::PayLifeForMana(_) => Self::PayLifeForMana,
            Modification::LifeTotalCantChange => Self::LifeTotalCantChange,
            Modification::ExileLibraryInsteadOfPayLife => Self::ExileLibraryInsteadOfPayLife,
            Modification::NextCreatureCastFlash => Self::NextCreatureCastFlash,
            Modification::NextSpellFree(_) => Self::NextSpellFree,
            Modification::CantPlayFromHand => Self::CantPlayFromHand,
            Modification::PayLifeToAddMana => Self::PayLifeToAddMana,
            _ => return 0,
        };
        kind as u8
    }
}

/// Every continuous-effect record in timestamp order, indexed by whom it
/// affects so a permanent's layers read only its own records. The canonical
/// state hash serializes the ordered records alone (`as_slice`); the index
/// is derived and rebuilt when records end.
#[derive(Clone, Debug, Default)]
pub struct EffectRecords {
    /// Absent when there are no records, so empty effects cost no allocation
    /// and forks share the populated table until one of them writes.
    inner: Option<Arc<EffectRecordsInner>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct EffectRecordsInner {
    records: Vec<ContinuousEffect>,
    /// Indices into `records` by affected object, ascending.
    by_object: BTreeMap<ObjectId, Vec<usize>>,
    /// Indices into `records` by affected player, ascending.
    by_player: [Vec<usize>; 2],
    next_spell: [Vec<usize>; 2],
    /// Common battlefield reads skip the object index when these records are absent.
    restriction_bits: u32,
    player_effect_bits: [u8; 2],
    spell_cost_bits: [u8; 2],
    has_additional_trigger: bool,
    has_added_subtypes: bool,
    has_copy: bool,
    has_attack_requirement: bool,
    has_block_requirement: bool,
    has_attack_tax: bool,
    has_card_ability: bool,
    has_replacement: bool,
    /// A prevention shield watches one exact damage source (CR 615.12).
    has_exact_damage_source: bool,
}

impl PartialEq for EffectRecords {
    fn eq(&self, other: &Self) -> bool {
        match (&self.inner, &other.inner) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            _ => false,
        }
    }
}

impl Eq for EffectRecords {}

impl EffectRecordsInner {
    fn push(&mut self, record: ContinuousEffect) {
        let index = self.records.len();
        match record.affected {
            Affected::Object(object) => self.by_object.entry(object).or_default().push(index),
            Affected::Player(player) => self.by_player[player.0].push(index),
            Affected::NextSpell(player) | Affected::NextSpellOfType(player, _) => {
                self.next_spell[player.0].push(index);
            }
        }
        self.summarize(&record);
        self.records.push(record);
    }

    /// Fold one record into the summary bits that let common reads skip the table.
    fn summarize(&mut self, record: &ContinuousEffect) {
        if let Affected::Player(player) = record.affected {
            self.player_effect_bits[player.0] |= PlayerEffectRecord::bits(&record.modification);
            self.spell_cost_bits[player.0] |= SpellCostRecord::bits(&record.modification);
        }
        match record.modification {
            Modification::TriggersAdditionalTime => self.has_additional_trigger = true,
            Modification::AddSubtypes(_) => self.has_added_subtypes = true,
            Modification::AttackRequirement(_) | Modification::CreaturesAttackEachCombat => {
                self.has_attack_requirement = true
            }
            Modification::BlockRequirement(_) => self.has_block_requirement = true,
            Modification::AttackTax(_) => self.has_attack_tax = true,
            Modification::Copy(_) => self.has_copy = true,
            Modification::GrantActivated(ref ability)
                if ability.zone != ActivationZone::Battlefield =>
            {
                self.has_card_ability = true;
            }
            Modification::Restriction(kind) => self.restriction_bits |= kind.bit(),
            Modification::Replacement(ref effect) => {
                self.has_replacement = true;
                if matches!(
                    &**effect,
                    ReplacementEffect::ModifyDamage {
                        source: DamageSource::Exact(_),
                        ..
                    }
                ) {
                    self.has_exact_damage_source = true;
                }
            }
            _ => {}
        }
    }

    /// Drop records in place, given `remap[old] = new index` or `DROPPED`.
    /// Simultaneous departures each end their own effects, so a uniquely owned
    /// table must not be rebuilt once per departing object.
    fn retain_remapped(&mut self, remap: &[usize]) {
        let mut index = 0;
        self.records.retain(|_| {
            let kept = remap[index] != DROPPED;
            index += 1;
            kept
        });
        let reindex = |indices: &mut Vec<usize>| {
            indices.retain_mut(|index| match remap[*index] {
                DROPPED => false,
                new => {
                    *index = new;
                    true
                }
            });
        };
        self.by_object.retain(|_, indices| {
            reindex(indices);
            !indices.is_empty()
        });
        self.by_player.iter_mut().for_each(reindex);
        self.next_spell.iter_mut().for_each(reindex);
        let records = std::mem::take(&mut self.records);
        self.restriction_bits = 0;
        self.player_effect_bits = [0; 2];
        self.spell_cost_bits = [0; 2];
        self.has_additional_trigger = false;
        self.has_added_subtypes = false;
        self.has_copy = false;
        self.has_attack_requirement = false;
        self.has_block_requirement = false;
        self.has_attack_tax = false;
        self.has_card_ability = false;
        self.has_replacement = false;
        self.has_exact_damage_source = false;
        for record in &records {
            self.summarize(record);
        }
        self.records = records;
    }
}

const DROPPED: usize = usize::MAX;

impl EffectRecords {
    fn write(&mut self) -> &mut EffectRecordsInner {
        Arc::make_mut(self.inner.get_or_insert_with(Default::default))
    }

    pub fn push(&mut self, record: ContinuousEffect) {
        self.write().push(record);
    }

    /// CR 615.7: use up `prevented` points of the finite prevention shield
    /// recorded at `timestamp`, ending the record when nothing remains.
    pub fn spend_prevention(
        &mut self,
        timestamp: Timestamp,
        prevented: u32,
        mut removed: impl FnMut(&Modification),
    ) {
        let shield = |record: &ContinuousEffect| match &record.modification {
            Modification::Replacement(effect) if record.timestamp == timestamp => {
                matches!(
                    &**effect,
                    ReplacementEffect::ModifyDamage {
                        transform: crate::card::DamageTransform::PreventNextAmount(_),
                        ..
                    }
                )
            }
            _ => false,
        };
        let remaining_of = |record: &ContinuousEffect| match &record.modification {
            Modification::Replacement(effect) => match &**effect {
                ReplacementEffect::ModifyDamage {
                    transform: crate::card::DamageTransform::PreventNextAmount(remaining),
                    ..
                } => *remaining,
                _ => 0,
            },
            _ => 0,
        };
        // Filter before taking a writable fork, as `deplete_redirection` does.
        let mut partial = false;
        self.retain(|record| {
            if shield(record) {
                if remaining_of(record) <= prevented {
                    removed(&record.modification);
                    return false;
                }
                partial = true;
            }
            true
        });
        if partial {
            for record in &mut self.write().records {
                if record.timestamp != timestamp {
                    continue;
                }
                if let Modification::Replacement(effect) = &mut record.modification {
                    if let ReplacementEffect::ModifyDamage {
                        transform: crate::card::DamageTransform::PreventNextAmount(remaining),
                        ..
                    } = &mut **effect
                    {
                        *remaining -= prevented;
                    }
                }
            }
        }
    }

    pub fn extend(&mut self, records: impl IntoIterator<Item = ContinuousEffect>) {
        let mut records = records.into_iter();
        let Some(first) = records.next() else {
            return;
        };
        let inner = self.write();
        inner.push(first);
        for record in records {
            inner.push(record);
        }
    }

    /// Bind the player's waiting effects to the stack appearance just cast.
    /// Keep the original timestamps and record order when changing their subject.
    pub fn bind_next_spell(
        &mut self,
        player: PlayerId,
        spell: ObjectId,
        types: crate::card::CardTypes,
    ) {
        if !self.awaits_spell(player) {
            return;
        }
        let inner = self.write();
        inner.next_spell[player.0].retain(|&index| {
            let effect = &mut inner.records[index];
            if let Affected::NextSpellOfType(_, kind) = effect.affected {
                if !types.types.contains(&kind) {
                    return true;
                }
            }
            effect.affected = Affected::Object(spell);
            effect.duration = EffectDuration::Indefinite;
            inner.by_object.entry(spell).or_default().push(index);
            false
        });
    }

    pub fn on_next_spell(&self, player: PlayerId) -> impl Iterator<Item = &ContinuousEffect> {
        self.inner.as_deref().into_iter().flat_map(move |inner| {
            inner.next_spell[player.0]
                .iter()
                .map(|&index| &inner.records[index])
        })
    }

    pub fn awaits_spell(&self, player: PlayerId) -> bool {
        self.inner
            .as_ref()
            .is_some_and(|inner| !inner.next_spell[player.0].is_empty())
    }

    #[inline]
    pub fn has_additional_trigger(&self) -> bool {
        self.inner
            .as_ref()
            .is_some_and(|inner| inner.has_additional_trigger)
    }

    #[inline]
    pub fn on_count(&self, object: ObjectId) -> usize {
        self.inner
            .as_ref()
            .and_then(|inner| inner.by_object.get(&object))
            .map_or(0, Vec::len)
    }

    /// Records affecting `object`, in timestamp order.
    #[inline]
    pub fn on(&self, object: ObjectId) -> impl DoubleEndedIterator<Item = &ContinuousEffect> {
        let records = self.as_slice();
        self.indices_on(object).iter().map(|&i| &records[i])
    }

    /// Positions in `as_slice` for this appearance, in timestamp order.
    #[inline]
    pub fn indices_on(&self, object: ObjectId) -> &[usize] {
        self.inner
            .as_deref()
            .and_then(|inner| inner.by_object.get(&object))
            .map_or(&[], Vec::as_slice)
    }

    /// The latest layer-1 copy on this appearance (CR 613.2a, 613.7).
    #[inline]
    pub fn copy_on(&self, object: ObjectId) -> Option<(&CopiableValues, Timestamp)> {
        if !self.inner.as_ref().is_some_and(|inner| inner.has_copy) {
            return None;
        }
        self.on(object)
            .rev()
            .find_map(|record| match &record.modification {
                Modification::Copy(values) => Some((values.as_ref(), record.timestamp)),
                _ => None,
            })
    }

    #[inline]
    pub fn has_added_subtypes(&self) -> bool {
        self.inner
            .as_deref()
            .is_some_and(|inner| inner.has_added_subtypes)
    }

    pub fn has_card_ability(&self) -> bool {
        self.inner
            .as_deref()
            .is_some_and(|inner| inner.has_card_ability)
    }

    #[inline]
    pub fn has_attack_tax(&self) -> bool {
        self.inner
            .as_deref()
            .is_some_and(|inner| inner.has_attack_tax)
    }

    #[inline]
    pub fn has_attack_requirement(&self) -> bool {
        self.inner
            .as_deref()
            .is_some_and(|inner| inner.has_attack_requirement)
    }

    #[inline]
    pub fn has_block_requirement(&self) -> bool {
        self.inner
            .as_deref()
            .is_some_and(|inner| inner.has_block_requirement)
    }

    /// Activated abilities granted to this card that function outside the
    /// battlefield, in timestamp order.
    #[inline]
    pub fn card_abilities_on(
        &self,
        object: ObjectId,
    ) -> impl Iterator<Item = &ActivatedAbilityDefinition> {
        self.inner
            .as_deref()
            .filter(|inner| inner.has_card_ability)
            .and_then(|inner| Some((inner, inner.by_object.get(&object)?)))
            .into_iter()
            .flat_map(|(inner, indices)| indices.iter().map(|&index| &inner.records[index]))
            .filter_map(|record| match &record.modification {
                Modification::GrantActivated(ability)
                    if ability.zone != ActivationZone::Battlefield =>
                {
                    Some(ability.as_ref())
                }
                _ => None,
            })
    }

    /// Records affecting `player`, in timestamp order.
    #[inline]
    pub fn on_player(&self, player: PlayerId) -> impl Iterator<Item = &ContinuousEffect> {
        self.inner.as_deref().into_iter().flat_map(move |inner| {
            inner.by_player[player.0]
                .iter()
                .map(|&index| &inner.records[index])
        })
    }

    /// Whether `player`'s turn start would end any of their "until the end of
    /// your next turn" records.
    pub fn has_end_of_your_next_turn(&self, player: PlayerId) -> bool {
        self.iter().any(|effect| {
            effect.duration == EffectDuration::UntilEndOfYourNextTurn && effect.controller == player
        })
    }

    /// `player`'s turn begins: their "until the end of your next turn" records
    /// now end in this turn's cleanup step.
    pub fn begin_end_of_your_next_turn(&mut self, player: PlayerId) {
        if !self.has_end_of_your_next_turn(player) {
            return;
        }
        for effect in &mut self.write().records {
            if effect.duration == EffectDuration::UntilEndOfYourNextTurn
                && effect.controller == player
            {
                effect.duration = EffectDuration::EndOfTurn;
            }
        }
    }

    /// A turn begins for the controller of each `due` object: their
    /// "during its controller's next turn" records now last through it.
    pub fn begin_controllers_next_turn(&mut self, due: &[ObjectId]) {
        for effect in &mut self.write().records {
            if effect.duration == EffectDuration::ControllersNextTurn
                && matches!(effect.affected, Affected::Object(object) if due.contains(&object))
            {
                effect.duration = EffectDuration::EndOfTurn;
            }
        }
    }

    pub fn iter(&self) -> std::slice::Iter<'_, ContinuousEffect> {
        self.as_slice().iter()
    }

    pub fn as_slice(&self) -> &[ContinuousEffect] {
        self.inner.as_deref().map_or(&[], |inner| &inner.records)
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_none()
    }

    pub fn has_player_effect(&self, player: PlayerId, kind: PlayerEffectRecord) -> bool {
        self.inner
            .as_ref()
            .is_some_and(|inner| inner.player_effect_bits[player.0] & kind as u8 != 0)
    }

    pub fn has_spell_cost(&self, player: PlayerId, kind: SpellCostRecord) -> bool {
        self.inner
            .as_ref()
            .is_some_and(|inner| inner.spell_cost_bits[player.0] & kind as u8 != 0)
    }

    pub fn has_spell_costs(&self, player: PlayerId) -> bool {
        self.inner.as_ref().is_some_and(|inner| {
            inner.spell_cost_bits[player.0] & !(SpellCostRecord::ReadsCastMove as u8) != 0
        })
    }

    /// Whether any record carries this kind of restriction.
    #[inline]
    pub fn has_restriction(&self, kind: Restriction) -> bool {
        self.inner
            .as_ref()
            .is_some_and(|inner| inner.restriction_bits & kind.bit() != 0)
    }

    /// Whether any record carries a replacement or prevention effect.
    #[inline]
    pub fn has_replacement(&self) -> bool {
        self.inner
            .as_ref()
            .is_some_and(|inner| inner.has_replacement)
    }

    /// CR 400.7a: a prevention effect watching a permanent spell as a source
    /// of damage keeps watching the permanent it becomes.
    pub fn retarget_damage_source(&mut self, spell: ObjectId, permanent: ObjectId) {
        if !self
            .inner
            .as_ref()
            .is_some_and(|inner| inner.has_exact_damage_source)
        {
            return;
        }
        let watched = DamageSource::Exact(spell);
        let watches = |record: &ContinuousEffect| {
            matches!(&record.modification, Modification::Replacement(effect)
                if matches!(&**effect, ReplacementEffect::ModifyDamage { source, .. }
                    if *source == watched))
        };
        if !self.iter().any(watches) {
            return;
        }
        for record in &mut self.write().records {
            if let Modification::Replacement(effect) = &mut record.modification {
                if let ReplacementEffect::ModifyDamage { source, .. } = &mut **effect {
                    if *source == watched {
                        *source = DamageSource::Exact(permanent);
                    }
                }
            }
        }
    }

    /// Whether any depleting redirection shield is live (CR 614.9).
    pub fn has_redirection(&self) -> bool {
        self.iter().any(|record| {
            matches!(
                &record.modification,
                Modification::Replacement(effect) if matches!(
                    &**effect,
                    ReplacementEffect::ModifyDamage {
                        transform: DamageTransform::RedirectNext { .. },
                        ..
                    }
                )
            )
        })
    }

    /// Spend `moved` of the redirection `timestamp` names (CR 615.7), dropping
    /// the record once nothing is left.
    pub fn deplete_redirection(
        &mut self,
        timestamp: Timestamp,
        moved: u32,
        mut removed: impl FnMut(&Modification),
    ) {
        // Filter before taking a writable fork. Exhausted shields never need
        // a private copy, and several records can share one timestamp.
        let mut partial = false;
        self.retain(|record| {
            if record.timestamp == timestamp {
                if let Modification::Replacement(effect) = &record.modification {
                    if let ReplacementEffect::ModifyDamage {
                        transform: DamageTransform::RedirectNext { amount, .. },
                        ..
                    } = &**effect
                    {
                        if *amount <= moved {
                            removed(&record.modification);
                            return false;
                        }
                        partial = true;
                    }
                }
            }
            true
        });
        if partial {
            for record in &mut self.write().records {
                if record.timestamp != timestamp {
                    continue;
                }
                if let Modification::Replacement(effect) = &mut record.modification {
                    if let ReplacementEffect::ModifyDamage {
                        transform: DamageTransform::RedirectNext { amount, .. },
                        ..
                    } = &mut **effect
                    {
                        *amount -= moved;
                    }
                }
            }
        }
    }

    /// Keep the records `keep` accepts, in order. Edits a uniquely owned table
    /// in place, rebuilds a shared one, and leaves it untouched when every
    /// record is kept.
    pub fn retain(&mut self, mut keep: impl FnMut(&ContinuousEffect) -> bool) {
        let Some(shared) = self.inner.as_ref() else {
            return;
        };
        let Some(first_drop) = shared.records.iter().position(|record| !keep(record)) else {
            return;
        };
        if let Some(inner) = self.inner.as_mut().and_then(Arc::get_mut) {
            let mut remap = smallvec::SmallVec::<[usize; 16]>::with_capacity(inner.records.len());
            remap.extend(0..first_drop);
            remap.push(DROPPED);
            let mut next = first_drop;
            for record in &inner.records[first_drop + 1..] {
                if keep(record) {
                    remap.push(next);
                    next += 1;
                } else {
                    remap.push(DROPPED);
                }
            }
            if next == 0 {
                self.inner = None;
            } else {
                inner.retain_remapped(&remap);
            }
            return;
        }
        let shared = self.inner.as_ref().expect("checked above");
        let mut rebuilt = EffectRecordsInner::default();
        for record in &shared.records[..first_drop] {
            rebuilt.push(record.clone());
        }
        for record in &shared.records[first_drop + 1..] {
            if keep(record) {
                rebuilt.push(record.clone());
            }
        }
        if rebuilt.records.is_empty() {
            self.inner = None;
            return;
        }
        self.inner = Some(Arc::new(rebuilt));
    }
}

#[cfg(test)]
mod effect_records_tests {
    use super::*;

    fn record(affected: Affected, duration: EffectDuration) -> ContinuousEffect {
        ContinuousEffect {
            timestamp: Timestamp(0),
            source: None,
            controller: PlayerId(0),
            affected,
            modification: Modification::AllCreatureTypes,
            duration,
            source_object: None,
        }
    }

    #[test]
    fn added_subtypes_follow_the_spell_until_its_grant_ends() {
        let player = PlayerId(0);
        let spell = ObjectId::in_slot(1, 0);
        let other = ObjectId::in_slot(2, 0);
        let mut effects = EffectRecords::default();
        effects.push(record(Affected::Object(other), EffectDuration::Indefinite));
        assert!(!effects.has_added_subtypes());

        effects.push(ContinuousEffect {
            modification: Modification::AddSubtypes(vec!["Vampire".into()]),
            ..record(Affected::NextSpell(player), EffectDuration::EndOfTurn)
        });
        assert!(effects.has_added_subtypes());
        effects.bind_next_spell(player, spell, Default::default());
        assert!(effects.has_added_subtypes());

        effects.retain(|effect| !effect.affects_object(spell));
        assert_eq!(effects.on_count(other), 1);
        assert!(!effects.has_added_subtypes());
    }

    #[test]
    fn expiring_player_effects_preserves_other_seats_and_forks() {
        let mut effects = EffectRecords::default();
        for player in [PlayerId(0), PlayerId(1)] {
            effects.push(ContinuousEffect {
                modification: Modification::LifeTotalCantChange,
                ..record(Affected::Player(player), EffectDuration::EndOfTurn)
            });
        }
        effects.push(ContinuousEffect {
            modification: Modification::PayLifeToAddMana,
            ..record(Affected::Player(PlayerId(0)), EffectDuration::EndOfTurn)
        });
        let original = effects.clone();
        effects.retain(|effect| effect.affected == Affected::Player(PlayerId(1)));
        let channel = PlayerEffectRecord::PayLifeToAddMana;
        assert!(original.has_player_effect(PlayerId(0), channel));
        assert!(!original.has_player_effect(PlayerId(1), channel));
        assert!(!effects.has_player_effect(PlayerId(0), channel));
        let lock = PlayerEffectRecord::LifeTotalCantChange;
        assert!(original.has_player_effect(PlayerId(0), lock));
        assert!(!effects.has_player_effect(PlayerId(0), lock));
        assert!(effects.has_player_effect(PlayerId(1), lock));
    }

    #[test]
    fn fork_writes_do_not_reach_the_source() {
        let mut source = EffectRecords::default();
        source.push(record(
            Affected::Object(ObjectId::in_slot(1, 0)),
            EffectDuration::EndOfTurn,
        ));
        let mut fork = source.clone();
        fork.push(record(
            Affected::Object(ObjectId::in_slot(2, 0)),
            EffectDuration::EndOfTurn,
        ));
        assert_eq!(source.as_slice().len(), 1);
        assert_eq!(fork.as_slice().len(), 2);
        assert_eq!(source.on(ObjectId::in_slot(2, 0)).count(), 0);
    }

    #[test]
    fn retaining_everything_keeps_the_shared_table() {
        let mut source = EffectRecords::default();
        source.push(record(
            Affected::Object(ObjectId::in_slot(1, 0)),
            EffectDuration::EndOfTurn,
        ));
        let mut fork = source.clone();
        fork.retain(|_| true);
        assert!(Arc::ptr_eq(
            source.inner.as_ref().unwrap(),
            fork.inner.as_ref().unwrap()
        ));
    }

    #[test]
    fn departures_one_by_one_edit_an_owned_table_like_a_rebuild() {
        let creature = |slot| ObjectId::in_slot(slot, 0);
        let mut owned = EffectRecords::default();
        for slot in 1..=4 {
            owned.push(record(
                Affected::Object(creature(slot)),
                EffectDuration::WhileSourceOnBattlefield,
            ));
        }
        owned.push(ContinuousEffect {
            modification: Modification::Restriction(Restriction::CantBlock),
            ..record(Affected::Object(creature(2)), EffectDuration::EndOfTurn)
        });
        owned.push(record(
            Affected::Player(PlayerId(1)),
            EffectDuration::EndOfTurn,
        ));
        let table = Arc::as_ptr(owned.inner.as_ref().unwrap());
        for slot in [2, 4] {
            let mut shared = owned.clone();
            shared.retain(|effect| !effect.affects_object(creature(slot)));
            owned.retain(|effect| !effect.affects_object(creature(slot)));
            assert_eq!(owned, shared);
            assert!(!owned.has_restriction(Restriction::CantBlock));
            assert_eq!(owned.on(creature(slot)).count(), 0);
        }
        assert_eq!(Arc::as_ptr(owned.inner.as_ref().unwrap()), table);
        assert_eq!(owned.on(creature(3)).count(), 1);
        assert_eq!(owned.as_slice().len(), 3);
    }

    #[test]
    fn retaining_nothing_equals_default() {
        let mut records = EffectRecords::default();
        records.push(record(
            Affected::Object(ObjectId::in_slot(1, 0)),
            EffectDuration::EndOfTurn,
        ));
        records.retain(|_| false);
        assert_eq!(records, EffectRecords::default());
        assert!(records.is_empty());
    }

    #[test]
    fn turn_start_without_matching_records_keeps_the_shared_table() {
        let mut source = EffectRecords::default();
        source.push(record(
            Affected::Object(ObjectId::in_slot(1, 0)),
            EffectDuration::EndOfTurn,
        ));
        let mut fork = source.clone();
        fork.begin_end_of_your_next_turn(PlayerId(0));
        assert!(Arc::ptr_eq(
            source.inner.as_ref().unwrap(),
            fork.inner.as_ref().unwrap()
        ));
    }
}
