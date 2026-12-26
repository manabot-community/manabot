//! Cold-board filters for rules checked at every instruction or turn boundary.
//! The catalog face can rule a mechanic out even when another write has
//! invalidated its layered view. Positive matches still go through the layers.

use super::{Game, LayerBoard, LibraryTopAccess};
use crate::{
    cards::content_pack::default_content_pack,
    flow::{
        event::EventKind,
        triggers::{indexed_condition_kinds, EventMask},
    },
    state::{
        ability::{PlayerSelector, TriggeredAbility},
        card::{
            CardType, Keyword, Keywords, PrintedCharacteristics, ReplacementEffect, StaticAbility,
            StaticScope,
        },
        effect::Modification,
        game_object::{Object, PlayerId},
        zone::ZoneType,
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::flow) enum BoardFeature {
    PlayerDesignation = 1,
    DayNight = 2,
    Skip = 4,
    Visibility = 8,
    Control = 16,
    AttackTax = 32,
    SuppressEnters = 64,
    Restriction = 128,
    GlobalColors = 256,
    MayNotUntap = 512,
    SpellKeywordGrant = 1024,
    SearchControl = 2048,
    IgnoreHexproof = 16384,
    SuppressWardTriggers = 32768,
    MayExertAsAttacks = 4096,
    UntapLimit = 1 << 19,
}

/// Functioning statics on the layered board. Mechanics also used by the
/// cold board filter share the corresponding BoardFeature bit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::flow) struct StaticMask(u32);

impl StaticMask {
    const SELF_CREATURE_RULES: u32 = 1 << 20;
    const SHARED_CREATURE_RULES: u32 = 1 << 21;
    const SPELL_TRIGGER_GRANT: u32 = 1 << 22;
    const SPELLS_HAVE_ASSIST: u32 = 1 << 23;
    const SPELLS_HAVE_CONSPIRE: u32 = 1 << 24;
    const SPELLS_HAVE_ALTERNATIVE: u32 = 1 << 25;
    const SPELLS_HAVE_CASUALTY: u32 = 1 << 26;
    const CARDS_IN_HAND_HAVE_MIRACLE: u32 = 1 << 27;
    const TRIGGER_DOUBLER: u32 = 1 << 28;
    pub(in crate::flow) fn self_creature_rules(self) -> bool {
        self.0 & Self::SELF_CREATURE_RULES != 0
    }
    pub(in crate::flow) fn shared_creature_rules(self) -> bool {
        self.0 & Self::SHARED_CREATURE_RULES != 0
    }
    pub(in crate::flow) fn spell_trigger_grant(self) -> bool {
        self.0 & Self::SPELL_TRIGGER_GRANT != 0
    }
    pub(in crate::flow) fn spells_have_assist(self) -> bool {
        self.0 & Self::SPELLS_HAVE_ASSIST != 0
    }
    pub(in crate::flow) fn spells_have_conspire(self) -> bool {
        self.0 & Self::SPELLS_HAVE_CONSPIRE != 0
    }
    pub(in crate::flow) fn spells_have_alternative(self) -> bool {
        self.0 & Self::SPELLS_HAVE_ALTERNATIVE != 0
    }
    pub(in crate::flow) fn spells_have_casualty(self) -> bool {
        self.0 & Self::SPELLS_HAVE_CASUALTY != 0
    }
    pub(in crate::flow) fn cards_in_hand_have_miracle(self) -> bool {
        self.0 & Self::CARDS_IN_HAND_HAVE_MIRACLE != 0
    }
    pub(in crate::flow) fn trigger_doubler(self) -> bool {
        self.0 & Self::TRIGGER_DOUBLER != 0
    }

    pub(super) fn note(&mut self, ability: &StaticAbility) {
        self.0 |= Self::of(ability).0;
    }
    fn of(ability: &StaticAbility) -> Self {
        Self(match ability {
            StaticAbility::CreatureRule {
                scope: StaticScope::This,
                ..
            } => Self::SELF_CREATURE_RULES,
            StaticAbility::CreatureRule { .. } => Self::SHARED_CREATURE_RULES,
            StaticAbility::AttackTax { .. } => BoardFeature::AttackTax as u32,
            StaticAbility::IgnoreHexproof(_) => BoardFeature::IgnoreHexproof as u32,
            StaticAbility::SuppressWardTriggers(_) => BoardFeature::SuppressWardTriggers as u32,
            StaticAbility::SuppressEntersTriggers(_) => BoardFeature::SuppressEnters as u32,
            StaticAbility::SpellsHaveAssist { .. } => Self::SPELLS_HAVE_ASSIST,
            StaticAbility::SpellsHaveCasualty { .. } => Self::SPELLS_HAVE_CASUALTY,
            StaticAbility::SpellsHaveConspire { .. } => Self::SPELLS_HAVE_CONSPIRE,
            StaticAbility::SpellsHaveAlternative { .. } => Self::SPELLS_HAVE_ALTERNATIVE,
            StaticAbility::CardsInHandHaveMiracle { .. } => Self::CARDS_IN_HAND_HAVE_MIRACLE,
            StaticAbility::TriggersAdditionalTime(_) => Self::TRIGGER_DOUBLER,
            StaticAbility::MayNotUntap => BoardFeature::MayNotUntap as u32,
            StaticAbility::UntapLimit { .. } => BoardFeature::UntapLimit as u32,
            StaticAbility::MayExertAsAttacks { .. } => BoardFeature::MayExertAsAttacks as u32,
            StaticAbility::KeywordGrant(grant)
                if matches!(grant.scope, StaticScope::SpellsYouControl(_)) =>
            {
                BoardFeature::SpellKeywordGrant as u32
            }
            StaticAbility::TriggeredGrant(grant)
                if matches!(grant.scope, StaticScope::SpellsYouControl(_)) =>
            {
                Self::SPELL_TRIGGER_GRANT
            }
            _ => 0,
        })
    }

    pub(in crate::flow) fn ignore_hexproof(self) -> bool {
        self.0 & BoardFeature::IgnoreHexproof as u32 != 0
    }
}

impl BoardFeature {
    fn on_board(self, board: &LayerBoard) -> bool {
        match self {
            Self::MayNotUntap
            | Self::UntapLimit
            | Self::MayExertAsAttacks
            | Self::SpellKeywordGrant
            | Self::AttackTax
            | Self::IgnoreHexproof
            | Self::SuppressWardTriggers
            | Self::SuppressEnters => board.static_kinds.0 & self as u32 != 0,
            Self::PlayerDesignation => board.storied != [false; 2] || board.ascend != [false; 2],
            Self::DayNight => !board.day_night_bound.is_empty(),
            Self::Skip => board
                .arithmetic
                .flags
                .has(crate::flow::mana::PaymentMask::SKIP_REPLACEMENTS),
            Self::Control => !board.control_changes.is_empty(),
            Self::Restriction => board.restriction_bits != 0,
            Self::GlobalColors => board.global_added_colors != 0,
            Self::SearchControl => board.player_modifications.iter().flatten().any(|rule| {
                matches!(
                    rule.modification,
                    Modification::ControlledWhileSearchingLibrary
                        | Modification::SearchedCardsExiled
                )
            }),
            Self::Visibility => {
                board.has_hand_reveal_effect
                    || board
                        .play_rules
                        .iter()
                        .any(|p| p.library_top != LibraryTopAccess::Hidden)
                    || board.player_modifications.iter().flatten().any(|rule| {
                        matches!(
                            rule.modification,
                            Modification::SeesOpponentsHands | Modification::HandRevealed
                        )
                    })
            }
        }
    }
}

fn keyword_features(keywords: Keywords) -> u32 {
    let mut bits = 0;
    if keywords.has(Keyword::Storied) || keywords.has(Keyword::Ascend) {
        bits |= BoardFeature::PlayerDesignation as u32;
    }
    if keywords.has(Keyword::Daybound) || keywords.has(Keyword::Nightbound) {
        bits |= BoardFeature::DayNight as u32;
    }
    bits
}

fn replacement_features(effect: &ReplacementEffect) -> u32 {
    match effect {
        ReplacementEffect::Skip { .. } => BoardFeature::Skip as u32,
        ReplacementEffect::ActiveIf { effect, .. } => replacement_features(effect),
        _ => 0,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct BoardFeatures {
    mechanics: u32,
    triggers: EventMask,
}

impl BoardFeatures {
    // Unlike BoardFeature::on_board, these describe possible changes across
    // revisions, even when a conditional effect is currently inactive.
    const ADDS_CREATURE_TYPE: u32 = 1 << 16;
    const REMOVES_CREATURE_TYPE: u32 = 1 << 17;
    const PRINTED_REPLACEMENTS: u32 = 1 << 18;

    fn include_printing(&mut self, mut other: Self, on_battlefield: bool) {
        // Command replacements are visited independently (CR 114.4).
        if !on_battlefield {
            other.mechanics &= !Self::PRINTED_REPLACEMENTS;
        }
        self.mechanics |= other.mechanics;
        self.triggers = self.triggers | other.triggers;
    }

    fn include_modification<N>(&mut self, modification: &Modification<N>) {
        match modification {
            m if m.grants_creature_type() => self.mechanics |= Self::ADDS_CREATURE_TYPE,
            Modification::SetTypes { .. } => self.mechanics |= Self::REMOVES_CREATURE_TYPE,
            Modification::RemoveTypes(types) if types.contains(&CardType::Creature) => {
                self.mechanics |= Self::REMOVES_CREATURE_TYPE;
            }
            Modification::Control => self.mechanics |= BoardFeature::Control as u32,
            Modification::SeesOpponentsHands | Modification::HandRevealed => {
                self.mechanics |= BoardFeature::Visibility as u32
            }
            Modification::ControlledWhileSearchingLibrary | Modification::SearchedCardsExiled => {
                self.mechanics |= BoardFeature::SearchControl as u32
            }
            Modification::AddKeywords(keys) => self.mechanics |= keyword_features(*keys),
            Modification::Replacement(effect) => self.mechanics |= replacement_features(effect),
            Modification::Copy(values) => {
                // Layer 1 uses the copied face for printed replacements (CR 613.1a).
                self.mechanics |= !Self::PRINTED_REPLACEMENTS;
                if !values.definition.printed.replacement_effects.is_empty() {
                    self.mechanics |= Self::PRINTED_REPLACEMENTS;
                }
                self.triggers = EventMask::ALL;
            }
            Modification::HasAbilitiesOfSource => {
                self.mechanics = u32::MAX;
                self.triggers = EventMask::ALL;
            }
            Modification::GrantStatic(ability) => {
                self.include_static(ability);
                for trigger in ability.keyword_triggers() {
                    self.include_trigger(&trigger);
                }
            }
            Modification::GrantTriggered(ability) => self.include_trigger(ability),
            Modification::Restriction(_) => self.mechanics |= BoardFeature::Restriction as u32,
            Modification::Firebending(_) => {
                self.triggers = self.triggers | EventMask::of(EventKind::AttackersDeclared)
            }
            _ => {}
        }
    }

    fn include_trigger(&mut self, ability: &TriggeredAbility) {
        self.triggers = self.triggers | indexed_condition_kinds(&ability.condition);
    }

    fn include_static(&mut self, ability: &StaticAbility) {
        self.mechanics |= StaticMask::of(ability).0;
        match ability {
            StaticAbility::LookAtLibraryTop | StaticAbility::RevealLibraryTop => {
                self.mechanics |= BoardFeature::Visibility as u32
            }
            StaticAbility::TypeGrant(grant) if grant.types.contains(&CardType::Creature) => {
                self.mechanics |= Self::ADDS_CREATURE_TYPE;
            }
            StaticAbility::KeywordGrant(grant) => {
                self.mechanics |= keyword_features(grant.keywords)
            }
            StaticAbility::PlayerHas { modification, .. } => {
                self.include_modification(modification)
            }
            StaticAbility::TriggeredGrant(grant) => self.include_trigger(&grant.ability),
            StaticAbility::Restriction(_) => self.mechanics |= BoardFeature::Restriction as u32,
            StaticAbility::Continuous(effect) => {
                for modification in &effect.modifications {
                    if matches!(effect.scope, StaticScope::AllObjects)
                        && matches!(
                            modification,
                            Modification::AddColors(_) | Modification::AddChosenColor
                        )
                    {
                        self.mechanics |= BoardFeature::GlobalColors as u32;
                    }
                    self.include_modification(modification);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn of(face: &PrintedCharacteristics) -> Self {
        let mut features = BoardFeatures {
            mechanics: keyword_features(face.keywords),
            triggers: EventMask::NONE,
        };
        for ability in &face.abilities {
            features.include_trigger(ability);
        }
        // CR 702.174b: the permanent-spell gift trigger is seeded from the face.
        if let Some(gift) = face.gift().filter(|_| face.types.is_permanent()) {
            features.include_trigger(&TriggeredAbility::gift_enters(gift, PlayerSelector::You));
        }
        for ability in &face.statics {
            features.include_static(ability);
        }
        for effect in &face.replacement_effects {
            features.mechanics |=
                BoardFeatures::PRINTED_REPLACEMENTS | replacement_features(effect);
        }
        features
    }
}

impl Game {
    #[inline]
    pub(in crate::flow) fn may_have_board_feature(&self, feature: BoardFeature) -> bool {
        #[cfg(debug_assertions)]
        self.validate_derived();
        let mask = feature as u32;
        let cached = self.state.board_features.get();
        if cached.is_some_and(|features| features.mechanics & mask == 0) {
            debug_assert!(!self.with_layer_board(|board| feature.on_board(board)));
            return false;
        }
        {
            let derived = self.derived.borrow();
            if derived.revisions == self.state.revisions() {
                if let Some(board) = &derived.board {
                    return feature.on_board(board);
                }
            }
        }
        let possible = self.board_features().mechanics & mask != 0;
        debug_assert!(
            possible || !self.with_layer_board(|board| feature.on_board(board)),
            "cold board feature filter missed a layered rule"
        );
        possible
    }

    pub(in crate::flow) fn has_printed_skip_replacement(&self) -> bool {
        self.may_have_board_feature(BoardFeature::Skip)
            && self.with_layer_board(|board| BoardFeature::Skip.on_board(board))
    }

    // Copies (CR 613.1a) can change either way. Layer 4 (CR 613.1d)
    // only matters if it can reverse the live object's creature status.
    pub(in crate::flow) fn creature_type_can_change(&self, printed_creature: bool) -> bool {
        let mask = if printed_creature {
            BoardFeatures::REMOVES_CREATURE_TYPE
        } else {
            BoardFeatures::ADDS_CREATURE_TYPE
        };
        self.board_features().mechanics & mask != 0
    }

    // The layer board filters battlefield sources for ability loss (CR 613.1f).
    pub(in crate::flow) fn may_have_printed_replacements(&self) -> bool {
        self.board_features().mechanics & BoardFeatures::PRINTED_REPLACEMENTS != 0
    }

    pub(in crate::flow) fn possible_trigger_kinds(&self) -> EventMask {
        self.board_features().triggers
    }

    #[inline]
    fn board_features(&self) -> &BoardFeatures {
        self.state
            .board_features
            .get_or_init(|| self.scan_board_features())
    }

    fn scan_board_features(&self) -> BoardFeatures {
        let pack = default_content_pack();
        let features = |object: &Object| {
            pack.compiled(object.definition_id, object)
                .map_or_else(|| BoardFeatures::of(object), |face| face.board)
        };
        let mut board = BoardFeatures::default();
        for permanent in self.state.permanents.iter().flatten() {
            board.include_printing(
                features(&self.state[permanent.object]),
                !permanent.is_phased_out(),
            );
            if permanent.control_differs_from_entry {
                board.mechanics |= BoardFeature::Control as u32;
            }
        }
        for player in [PlayerId(0), PlayerId(1)] {
            for &object in self
                .state
                .zones
                .zone_objects(ZoneType::Command, player)
                .iter()
            {
                board.include_printing(features(&self.state[object]), false);
            }
        }
        for effect in self.state.effects.iter() {
            board.include_modification(&effect.modification);
        }
        board.triggers = board.triggers | self.graveyard_event_kinds(|_, _| true);
        board
    }
}

#[test]
fn board_feature_masks_are_disjoint() {
    let mut seen = 0;
    for mask in [
        BoardFeature::PlayerDesignation as u32,
        BoardFeature::DayNight as u32,
        BoardFeature::Skip as u32,
        BoardFeature::Visibility as u32,
        BoardFeature::Control as u32,
        BoardFeature::AttackTax as u32,
        BoardFeature::SuppressEnters as u32,
        BoardFeature::Restriction as u32,
        BoardFeature::GlobalColors as u32,
        BoardFeature::MayNotUntap as u32,
        BoardFeature::UntapLimit as u32,
        BoardFeature::SpellKeywordGrant as u32,
        BoardFeature::SearchControl as u32,
        BoardFeature::IgnoreHexproof as u32,
        BoardFeature::SuppressWardTriggers as u32,
        BoardFeature::MayExertAsAttacks as u32,
        StaticMask::SELF_CREATURE_RULES,
        StaticMask::SHARED_CREATURE_RULES,
        StaticMask::SPELL_TRIGGER_GRANT,
        StaticMask::SPELLS_HAVE_ASSIST,
        StaticMask::SPELLS_HAVE_CONSPIRE,
        StaticMask::SPELLS_HAVE_ALTERNATIVE,
        StaticMask::SPELLS_HAVE_CASUALTY,
        StaticMask::CARDS_IN_HAND_HAVE_MIRACLE,
        StaticMask::TRIGGER_DOUBLER,
        BoardFeatures::ADDS_CREATURE_TYPE,
        BoardFeatures::REMOVES_CREATURE_TYPE,
        BoardFeatures::PRINTED_REPLACEMENTS,
    ] {
        assert!(mask.is_power_of_two());
        assert_eq!(seen & mask, 0);
        seen |= mask;
    }
}
