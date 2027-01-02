//! Terms for playing cards from a zone (CR 601.2a, 305.1). A static ability
//! supplies a scope and usage limit, while a resolving effect binds exact objects.

use crate::{
    ability::{Actor, Condition, ContextMask, EffectValue, PaymentCost},
    effect::Modification,
    mana::{ManaCost, ManaSpending},
    permanent::CounterKind,
    predicate::CardPredicate,
    zone::ZoneType,
};

#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
#[author(default)]
pub struct PlayTerms {
    #[serde(skip_serializing_if = "CardPredicate::is_default")]
    pub predicate: CardPredicate,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_mana_value: Option<EffectValue>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub play_lands: bool,
    #[serde(skip_serializing_if = "crate::is_zero")]
    pub face: PlayFace,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub own_turn_only: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub flash: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<Condition>,
    #[serde(skip_serializing_if = "crate::is_zero")]
    pub cost: PlayCost,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub additional_costs: Vec<PaymentCost>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spending: Option<ManaSpending>,
    #[serde(skip_serializing_if = "crate::is_zero")]
    pub leave_stack: LeaveStack,
    /// A permanent spell cast under these terms enters with one counter of
    /// this kind (CR 614.1c).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enters_with: Option<CounterKind>,
    /// The cards one instruction grants form a group of which a player may
    /// play only one: "you may play a card exiled with this" (CR 607.2a).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub one_of: bool,
    /// "You may play up to N of those cards": the grants one instruction
    /// issues share N plays, lands and spells alike (CR 305.1, 601.2a).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_limit: Option<u8>,
    /// "Each spell cast this way costs [mana] more to cast": a cost
    /// increase, applied before reductions (CR 601.2f).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_increase: Option<ManaCost>,
    /// "Each land played this way enters tapped" (CR 614.1c).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub lands_enter_tapped: bool,
    /// Set only by warp's own delayed trigger: the card these terms permit
    /// is a warped card (CR 702.185b).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub warped: bool,
    /// This permission opens only during the caster’s main phase with an empty stack (CR 702.170d).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub sorcery_only: bool,
    /// What the permanent played or cast this way gains as it enters and
    /// keeps for as long as it remains (CR 611.2a, 400.7a).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub entry_modifications: Vec<Modification<EffectValue>>,
}

impl PlayTerms {
    /// What using these terms reads from the granting ability's context.
    pub(crate) fn context_reads(&self) -> ContextMask {
        let Self {
            predicate: _,
            max_mana_value,
            play_lands: _,
            face: _,
            own_turn_only: _,
            flash: _,
            condition,
            cost: _,
            additional_costs,
            spending: _,
            leave_stack: _,
            enters_with: _,
            one_of: _,
            group_limit: _,
            cost_increase: _,
            lands_enter_tapped: _,
            warped: _,
            sorcery_only: _,
            entry_modifications,
        } = self;
        let mut reads = max_mana_value
            .as_ref()
            .map_or(ContextMask::NONE, |v| v.context_reads())
            | condition
                .as_ref()
                .map_or(ContextMask::NONE, |c| c.context_reads());
        for cost in additional_costs {
            reads = reads | cost.context_reads();
        }
        for modification in entry_modifications {
            modification.find_amount(|v| {
                reads = reads | v.context_reads();
                None::<()>
            });
        }
        reads
    }

    /// Plays the grants of one instruction share: `one_of` is one.
    pub fn plays_per_group(&self) -> Option<u8> {
        self.group_limit.or(self.one_of.then_some(1))
    }

    pub fn flashback(cost: PlayCost) -> Self {
        Self {
            face: PlayFace::FrontOnly,
            cost,
            leave_stack: LeaveStack::Exile,
            ..Self::default()
        }
    }
}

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
pub struct StaticPlay {
    pub from: PlayScope,
    pub who: Actor,
    #[serde(skip_serializing_if = "crate::is_zero")]
    pub limit: PlayLimit,
    /// The keyword this grant stands for ("has mayhem"), read by
    /// `Condition::CastWithKeyword` and shown in the offer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyword: Option<PlayKeyword>,
    pub terms: PlayTerms,
}

impl StaticPlay {
    pub fn warp(from: PlayScope, cost: ManaCost) -> Self {
        Self {
            keyword: Some(PlayKeyword::Warp),
            ..Self::new(
                from,
                PlayTerms {
                    cost: PlayCost::Mana(cost),
                    ..PlayTerms::default()
                },
            )
        }
    }

    pub fn new(from: PlayScope, terms: PlayTerms) -> Self {
        Self {
            from,
            who: Actor::You,
            limit: PlayLimit::Unlimited,
            keyword: None,
            terms,
        }
    }
}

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
#[author(tag = "scope")]
pub enum PlayScope {
    ThisCard(ZoneType),
    Zone {
        zone: ZoneType,
        owner: Actor,
    },
    LibraryTop {
        owner: Actor,
    },
    /// Cards exiled with this object (CR 607.2a), narrowed to those `owner`
    /// owns ("cards you own exiled with this creature") and, with
    /// `this_turn`, to those exiled this turn.
    ExiledWithSource {
        #[author(default)]
        #[serde(skip_serializing_if = "Actor::is_any")]
        owner: Actor,
        #[author(default)]
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        this_turn: bool,
    },
    /// Cards exiled with the objects this emblem names (CR 114.4, 607.2a),
    /// which stay linked after those objects leave the battlefield.
    ExiledWithChosen,
    ExiledWithCounter {
        counter: CounterKind,
        owner: Actor,
    },
    /// A card the permitted player owns that is outside the game (CR 400.11):
    /// in this engine, one still in their sideboard.
    OutsideGame,
    /// One permission over several places, so that it has one usage limit:
    /// "from outside the game or from your graveyard" (CR 601.3).
    AnyOf(Vec<PlayScope>),
}

impl PlayScope {
    /// The single places this scope names, none of them `AnyOf`.
    pub fn places(&self) -> &[PlayScope] {
        match self {
            Self::AnyOf(places) => places,
            place => std::slice::from_ref(place),
        }
    }
}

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
pub enum PlayDuration {
    ThisTurn,
    ThroughYourNextTurn,
    /// Ends as the permitted player's next end step begins (CR 513.1); a
    /// grant made during that player's end step lasts until their next one.
    UntilYourNextEndStep,
    /// Ends as the next turn of the grant's `expires_on_turn_of` player begins
    /// (CR 502.1, 611.2a): the effect's controller, not the permitted player.
    UntilYourNextTurn,
    WhileInZone,
    /// Ends when the grant's source exiles another card with the same
    /// effect; a new grant from that source replaces the old one.
    UntilAnotherExiledWithSource,
    WhileControllingSource,
    WhileSourceOnBattlefield,
    WhileSourceFunctions,
    /// Exact exile appearance, playable only after the turn it was exiled.
    WhileInExileAfterThisTurn,
}

impl PlayDuration {
    /// Whether the grant lasts only while its exact source stays as it was.
    pub(crate) fn source_reads(self) -> ContextMask {
        match self {
            Self::UntilAnotherExiledWithSource
            | Self::WhileControllingSource
            | Self::WhileSourceOnBattlefield
            | Self::WhileSourceFunctions => ContextMask::SOURCE_OBJECT,
            Self::ThisTurn
            | Self::ThroughYourNextTurn
            | Self::UntilYourNextEndStep
            | Self::UntilYourNextTurn
            | Self::WhileInZone
            | Self::WhileInExileAfterThisTurn => ContextMask::NONE,
        }
    }
}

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
pub enum PlayKeyword {
    Flashback,
    Disturb,
    Foretold,
    Adventure,
    Prepared,
    Mayhem,
    /// Sneak granted to a card without it (CR 702.190a).
    Sneak,
    /// Escape granted to a card without it (CR 702.138a): its mana cost plus
    /// exiling other cards from the graveyard.
    Escape,
    Warp,
    /// Evoke (CR 702.74a): the spell was cast for its evoke cost.
    Evoke,
    /// Dash (CR 702.109a): the spell was cast for its dash cost, so a
    /// creature has haste and returns to its owner's hand at the next end step.
    Dash,
    /// Bestow (CR 702.103a): the spell was cast for its bestow cost, so it is
    /// an Aura spell and, while attached, an Aura permanent.
    Bestow,
    /// Impending (CR 702.176a): the spell was cast for its impending cost, so
    /// the permanent enters with time counters and is no creature while it has one.
    Impending,
    /// Emerge (CR 702.119a): the spell was cast by sacrificing a permanent.
    Emerge,
    /// Harmonize (CR 702.180a): cast from the graveyard, optionally tapping a
    /// creature to reduce the generic cost by its power.
    Harmonize,
    /// Beam me up (CR 702.196a): cast from the graveyard for an alternative
    /// cost that returns a creature you control to its owner's hand.
    BeamMeUp,
    /// Suspend (CR 702.62a): the spell was cast as its last time counter was
    /// removed, so a creature has haste while its caster controls it.
    Suspend,
    /// The permission to cast a half from a graveyard (CR 702.127a).
    Aftermath,
    /// Cast a plotted card from exile (CR 702.170d).
    Plot,
    /// Surge (CR 702.117a): the spell was cast for its surge cost.
    Surge,
    /// Retrace (CR 702.81a): cast from the graveyard, discarding a land card
    /// as an additional cost.
    Retrace,
    Madness,
    /// Cast for the spell's own unkeyworded alternative cost (CR 118.9).
    AlternativeCost,
    /// Blitz (CR 702.152a): the spell was cast for its blitz cost, so a
    /// creature has haste, draws a card when it dies, and is sacrificed at the
    /// next end step.
    Blitz,
}

impl PlayKeyword {
    pub const ALL: [Self; 24] = [
        Self::Flashback,
        Self::Disturb,
        Self::Foretold,
        Self::Adventure,
        Self::Prepared,
        Self::Mayhem,
        Self::Sneak,
        Self::Escape,
        Self::Warp,
        Self::Evoke,
        Self::Dash,
        Self::Bestow,
        Self::Impending,
        Self::Emerge,
        Self::Harmonize,
        Self::BeamMeUp,
        Self::Suspend,
        Self::Aftermath,
        Self::Plot,
        Self::Surge,
        Self::Retrace,
        Self::Madness,
        Self::AlternativeCost,
        Self::Blitz,
    ];
}

#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
#[author(default)]
pub enum PlayFace {
    #[default]
    Any,
    FrontOnly,
    TransformedBack,
    /// "Cast it as an Adventure" (CR 716.3a): only the Adventure face.
    AdventureOnly,
    BestowOnly,
}

#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
#[author(default)]
pub enum PlayLimit {
    #[default]
    Unlimited,
    OnceEachTurn,
    OncePerPermanentTypeEachTurn,
}

#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
#[author(default)]
pub enum PlayCost {
    #[default]
    Normal,
    /// An alternative cost equal to the spell's own mana cost.
    OwnManaCost,
    WithoutPayingManaCost,
    Mana(ManaCost),
    /// A miracle cost (CR 702.94a): paid like `Mana`, and the fact that the
    /// optional step revealing the card is a miracle reveal.
    Miracle(ManaCost),
    /// Sneak (CR 702.190a) granted to a card: this mana and an unblocked
    /// attacker returned, in place of its mana cost. `None` is the card's own
    /// printed sneak cost, so a card with its own sneak ability and a granted
    /// one is cast through either (CR 702.190a).
    Sneak(Option<ManaCost>),
    /// Generic mana equal to mana value, fixed when the grant is created.
    WaterbendManaValue,
    /// Read from the printing occupying a face-down foretell slot.
    Foretell,
    /// "Pay life equal to its mana value rather than pay its mana cost"
    /// (CR 118.9, 119.4). Additional costs and cost increases still apply.
    PayLifeManaValue,
    /// Beam me up (CR 702.196a): this mana and a creature you control
    /// returned to its owner's hand, in place of its mana cost.
    BeamMeUp(ManaCost),
    /// Beam me up (CR 702.196a) granted to a card: its own mana cost and a
    /// creature returned, so a card with its own beam me up is cast through either.
    GrantedBeamMeUp,
    /// Replace mana with player counters during resolution (CR 118.9).
    PayCountersManaValue(CounterKind),
    /// Discard a card rather than pay the spell's mana cost, cast during
    /// resolution (CR 118.9, 701.9a). Additional costs and cost increases
    /// still apply (CR 118.9d).
    Discard,
}

impl PlayCost {
    /// Costs that CastOffer::cast_choices can apply during resolution.
    #[cfg(feature = "authoring")]
    pub(crate) fn supported_in_cast_window(&self) -> bool {
        match self {
            Self::Normal
            | Self::OwnManaCost
            | Self::WithoutPayingManaCost
            | Self::Mana(_)
            | Self::PayCountersManaValue(_)
            | Self::Discard
            | Self::Miracle(_) => true,
            Self::Sneak(_)
            | Self::BeamMeUp(_)
            | Self::GrantedBeamMeUp
            | Self::WaterbendManaValue
            | Self::Foretell
            | Self::PayLifeManaValue => false,
        }
    }

    /// Price the chosen spell face. A zero mana value needs no payment step.
    pub fn mana_value_payment(&self, mana_value: u8) -> Option<PaymentCost> {
        match self {
            _ if mana_value == 0 => None,
            Self::PayLifeManaValue => Some(PaymentCost::Life(mana_value.into())),
            Self::PayCountersManaValue(kind) => Some(PaymentCost::RemoveCounters {
                from: crate::ability::ObjectSelector::you(),
                kind: Some(*kind),
                count: mana_value.into(),
            }),
            _ => None,
        }
    }

    pub fn is_alternative(&self) -> bool {
        *self != Self::Normal
    }

    /// The non-mana cost this alternative pays with its mana.
    pub fn nonmana(&self) -> Option<PaymentCost> {
        match self {
            Self::Discard => Some(PaymentCost::Discard),
            Self::Sneak(_) | Self::BeamMeUp(_) | Self::GrantedBeamMeUp => {
                Some(crate::card::AlternativeCost::creature_return())
            }
            _ => None,
        }
    }
}

#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
#[author(default)]
pub enum LeaveStack {
    #[default]
    Normal,
    /// Exile on any departure from the stack (CR 702.34a).
    Exile,
    /// Exile instead of moving from the stack to a graveyard.
    ExileInsteadOfGraveyard,
    /// "Put it on the bottom of its owner's library instead of into a
    /// graveyard" (CR 614.1a).
    BottomOfLibraryInsteadOfGraveyard,
}
