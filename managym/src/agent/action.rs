use crate::state::card::SpellProfile;
use crate::state::{
    game_object::{ObjectId, PermanentId, PlayerId, PublicId},
    target::Target,
};

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    strum::EnumCount,
    strum::VariantNames,
    strum::IntoStaticStr,
)]
#[repr(i32)]
pub enum ActionType {
    PriorityPlayLand = 0,
    PriorityCastSpell = 1,
    PriorityPassPriority = 2,
    DeclareAttacker = 3,
    DeclareBlocker = 4,
    ChooseTarget = 5,
    PriorityActivateAbility = 6,
    /// Scry: keep this card on top of the library.
    ScryKeep = 7,
    /// Scry: put this card on the bottom of the library.
    ScryBottom = 8,
    /// Pick a card for look-and-select.
    SelectCard = 9,
    /// Decline / done: finish an optional selection, decline to pay,
    /// stop choosing "up to N" targets.
    DeclineChoice = 10,
    /// Pay an optional or demanded cost (kicker, ward, "unless ... pays",
    /// waterbend mana remainder).
    PayCost = 11,
    /// Choose a mode of a modal effect.
    ChooseMode = 12,
    /// Tap a permanent for a waterbend cost or produce mana for a pending payment.
    TapForCost = 13,
    LearnTakeLesson = 14,
    LearnDiscard = 15,
    ChooseTrigger = 16,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub enum Action {
    ChooseTrigger {
        player: PlayerId,
        trigger_id: crate::flow::trigger::TriggerId,
    },
    PlayLand {
        /// The land face played: a modal card's back face enters back face
        /// up (CR 712.9). Serialized under `CastSpell`'s profile key.
        #[serde(rename = "adventure", skip_serializing_if = "SpellProfile::is_front")]
        profile: SpellProfile,
        player: PlayerId,
        #[serde(rename = "card")]
        object: ObjectId,
        #[serde(skip_serializing_if = "Option::is_none")]
        route: Option<crate::flow::cast_permission::PlayRoute>,
    },
    CastSpell {
        #[serde(rename = "adventure", skip_serializing_if = "SpellProfile::is_front")]
        profile: SpellProfile,
        player: PlayerId,
        #[serde(rename = "card")]
        object: ObjectId,
        #[serde(skip_serializing_if = "Option::is_none")]
        route: Option<crate::flow::cast_permission::PlayRoute>,
        /// The spell's own flash permission schedules a cleanup sacrifice (CR 603.7a).
        #[serde(skip_serializing_if = "crate::state::is_zero")]
        flash_cleanup_sacrifice: bool,
    },
    ActivateAbility {
        player: PlayerId,
        permanent: PermanentId,
        ability_index: usize,
    },
    /// An ability of a card in its owner's hand or graveyard (cycling,
    /// graveyard returns). Same action type as `ActivateAbility`; its focus
    /// is the card, as for casting it.
    ActivateCardAbility {
        player: PlayerId,
        #[serde(rename = "card")]
        object: ObjectId,
        ability_index: usize,
    },
    /// The suspend special action (CR 702.62a, 116.2f): pay the suspend
    /// cost and exile this card face up from hand with its time counters.
    Suspend {
        player: PlayerId,
        #[serde(rename = "card", serialize_with = "crate::state::game_object::exact")]
        object: ObjectId,
    },
    /// CR 116.2g: pay {3} to put the revealed outside-game companion into hand.
    TakeCompanion {
        player: PlayerId,
        #[serde(rename = "card", serialize_with = "crate::state::game_object::exact")]
        object: ObjectId,
    },
    /// The foretell special action (CR 702.143a): pay {2} and exile this
    /// card from hand face down. Same action type as `ActivateCardAbility`
    /// (a card ability functioning from hand); its focus is the card.
    Foretell {
        player: PlayerId,
        #[serde(rename = "card")]
        object: ObjectId,
    },
    /// CR 701. Manifest permits a creature card to be turned face up for its mana cost.
    TurnFaceUp {
        player: PlayerId,
        object: ObjectId,
    },
    /// CR 116.2k: pay a locked door's mana cost to unlock it. A special action.
    UnlockDoor {
        player: PlayerId,
        object: ObjectId,
        door: crate::state::permanent::RoomDoor,
    },
    /// CR 709.5e: lock an unlocked door, offered while resolving an effect.
    LockDoor {
        player: PlayerId,
        object: ObjectId,
        door: crate::state::permanent::RoomDoor,
    },
    PassPriority {
        player: PlayerId,
    },
    DeclareAttacker {
        player: PlayerId,
        permanent: PermanentId,
        #[serde(serialize_with = "crate::flow::combat::serialize_attack")]
        attack: Option<crate::flow::combat::AttackTarget>,
        /// CR 701.43a: exert the creature as it attacks.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        exert: bool,
    },
    DeclareBlocker {
        player: PlayerId,
        blocker: PermanentId,
        attacker: Option<PermanentId>,
    },
    ChooseTarget {
        player: PlayerId,
        target: Target,
    },
    /// Scry decision for the current top revealed card.
    ScryCard {
        player: PlayerId,
        #[serde(rename = "card")]
        object: ObjectId,
        to_bottom: bool,
    },
    LearnTakeLesson {
        player: PlayerId,
        #[serde(rename = "card")]
        object: ObjectId,
    },
    LearnDiscard {
        player: PlayerId,
        #[serde(rename = "card")]
        object: ObjectId,
    },
    /// Select a card in a look-and-select decision.
    SelectCard {
        player: PlayerId,
        #[serde(rename = "card")]
        object: ObjectId,
    },
    /// Decline / finish the current optional choice.
    Decline {
        player: PlayerId,
    },
    /// Pay the pending optional/demanded cost.
    PayCost {
        player: PlayerId,
    },
    /// Choose mode `mode` of the pending modal decision.
    ChooseMode {
        player: PlayerId,
        mode: usize,
    },
    /// Tap `permanent` to pay {1} of a pending cost directly: convoke,
    /// improvise or waterbend.
    WaterbendTap {
        player: PlayerId,
        permanent: PermanentId,
    },
    /// Tap fixed-output source `permanent` for mana toward the pending mana
    /// payment.
    TapForMana {
        player: PlayerId,
        permanent: PermanentId,
    },
    /// CR 116.2c, 605.3a: use a resolved effect's permission to pay 1 life for {C}.
    PayLifeToAddMana {
        player: PlayerId,
    },
    /// Plot this card as a special action (CR 116.2k, 702.170a): from hand
    /// for its printed plot cost, or from the top of its owner's library when
    /// `granted` (CR 702.170f), for its mana cost. A top card with a printed
    /// plot cost can be plotted either way.
    Plot {
        player: PlayerId,
        #[serde(rename = "card", serialize_with = "crate::state::game_object::exact")]
        object: ObjectId,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        granted: bool,
    },
}

impl Action {
    pub(crate) fn flash_cleanup_sacrifice(&self) -> bool {
        matches!(
            self,
            Self::CastSpell {
                flash_cleanup_sacrifice: true,
                ..
            }
        )
    }

    pub(crate) fn spell_profile(&self) -> SpellProfile {
        match self {
            Self::CastSpell { profile, .. } | Self::PlayLand { profile, .. } => *profile,
            _ => SpellProfile::Front,
        }
    }

    /// The player performing this rules action, whose resources and objects
    /// it uses. The published ActionSpace.player separately authorizes its chooser.
    pub fn player(&self) -> PlayerId {
        match self {
            Action::ChooseTrigger { player, .. }
            | Action::PlayLand { player, .. }
            | Action::CastSpell { player, .. }
            | Action::ActivateAbility { player, .. }
            | Action::ActivateCardAbility { player, .. }
            | Action::TurnFaceUp { player, .. }
            | Action::UnlockDoor { player, .. }
            | Action::LockDoor { player, .. }
            | Action::TakeCompanion { player, .. }
            | Action::Foretell { player, .. }
            | Action::Plot { player, .. }
            | Action::Suspend { player, .. }
            | Action::PassPriority { player, .. }
            | Action::DeclareAttacker { player, .. }
            | Action::DeclareBlocker { player, .. }
            | Action::ChooseTarget { player, .. }
            | Action::ScryCard { player, .. }
            | Action::LearnTakeLesson { player, .. }
            | Action::LearnDiscard { player, .. }
            | Action::SelectCard { player, .. }
            | Action::Decline { player, .. }
            | Action::PayCost { player, .. }
            | Action::ChooseMode { player, .. }
            | Action::WaterbendTap { player, .. }
            | Action::PayLifeToAddMana { player }
            | Action::TapForMana { player, .. } => *player,
        }
    }

    pub(crate) fn declared(&self) -> Option<bool> {
        match self {
            Self::DeclareAttacker { attack, .. } => Some(attack.is_some()),
            Self::DeclareBlocker { attacker, .. } => Some(attacker.is_some()),
            _ => None,
        }
    }

    pub fn action_type(&self) -> ActionType {
        match self {
            Action::ChooseTrigger { .. } => ActionType::ChooseTrigger,
            Action::PlayLand { .. } => ActionType::PriorityPlayLand,
            Action::CastSpell { .. } => ActionType::PriorityCastSpell,
            Action::ActivateAbility { .. }
            | Action::ActivateCardAbility { .. }
            | Action::Suspend { .. }
            | Action::TurnFaceUp { .. }
            | Action::UnlockDoor { .. }
            | Action::LockDoor { .. }
            | Action::TakeCompanion { .. }
            | Action::Foretell { .. }
            | Action::Plot { .. } => ActionType::PriorityActivateAbility,
            Action::PassPriority { .. } => ActionType::PriorityPassPriority,
            Action::DeclareAttacker { .. } => ActionType::DeclareAttacker,
            Action::DeclareBlocker { .. } => ActionType::DeclareBlocker,
            Action::ChooseTarget { .. } => ActionType::ChooseTarget,
            Action::ScryCard { to_bottom, .. } => {
                if *to_bottom {
                    ActionType::ScryBottom
                } else {
                    ActionType::ScryKeep
                }
            }
            Action::LearnTakeLesson { .. } => ActionType::LearnTakeLesson,
            Action::LearnDiscard { .. } => ActionType::LearnDiscard,
            Action::SelectCard { .. } => ActionType::SelectCard,
            Action::Decline { .. } => ActionType::DeclineChoice,
            Action::PayCost { .. } | Action::PayLifeToAddMana { .. } => ActionType::PayCost,
            Action::ChooseMode { .. } => ActionType::ChooseMode,
            Action::WaterbendTap { .. } | Action::TapForMana { .. } => ActionType::TapForCost,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[repr(i32)]
pub enum ActionSpaceKind {
    GameOver = 0,
    Priority = 1,
    DeclareAttacker = 2,
    DeclareBlocker = 3,
    ChooseTarget = 4,
    /// Mid-resolution scry: keep or bottom, one card at a time.
    Scry = 5,
    /// Mid-resolution look-at-top-N, select up to K matching to hand.
    LookAndSelect = 6,
    /// "You may pay [cost]" — kicker at cast, ward / "unless ... pays" at
    /// resolution.
    PayOrNot = 7,
    /// "Choose one —" modal effect.
    Modal = 8,
    /// Retrieve an owned Lesson, discard then draw, or decline.
    Learn = 9,
    /// Waterbend cost payment: tap permanents / pay the remainder.
    Waterbend = 10,
    Discard = 11,
    LegendRule = 12,
    OrderTriggers = 13,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ActionSpace {
    /// The player authorized to choose, resolved when the space is published.
    pub player: Option<PlayerId>,
    pub kind: ActionSpaceKind,
    pub actions: Vec<Action>,
    pub focus: Vec<PublicId>,
}

impl ActionSpace {
    pub(crate) fn priority(player: PlayerId, actions: Vec<Action>) -> Self {
        Self {
            player: Some(player),
            kind: ActionSpaceKind::Priority,
            actions,
            focus: Vec::new(),
        }
    }

    pub fn game_over() -> Self {
        Self {
            player: None,
            kind: ActionSpaceKind::GameOver,
            actions: Vec::new(),
            focus: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AgentError(pub String);

impl std::fmt::Display for AgentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for AgentError {}

#[derive(Debug)]
pub enum PolicyReadError {
    Capacity { count: usize, capacity: usize },
    Agent(AgentError),
}

impl From<AgentError> for PolicyReadError {
    fn from(error: AgentError) -> Self {
        Self::Agent(error)
    }
}

/// Policy support selection only; the game's legal actions remain complete.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ActionOverflow {
    #[default]
    Error,
    FirstLegal,
}

impl std::str::FromStr for ActionOverflow {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "error" => Ok(Self::Error),
            "first-legal" => Ok(Self::FirstLegal),
            _ => Err("unknown action overflow policy"),
        }
    }
}

/// Retain a prefix without renumbering native actions or their Commands.
pub fn policy_action_count(
    count: usize,
    capacity: usize,
    overflow: ActionOverflow,
) -> Result<usize, PolicyReadError> {
    if overflow == ActionOverflow::Error && count > capacity {
        return Err(PolicyReadError::Capacity { count, capacity });
    }
    Ok(count.min(capacity))
}
