//! Cold-board filters for rules checked at every instruction or turn boundary.
//! The catalog face can rule a mechanic out even when another write has
//! invalidated its layered view. Positive matches still go through the layers.

use super::{Game, LayerBoard, LibraryTopAccess};
use crate::{
    cards::content_pack::default_content_pack,
    flow::{
        event::EventKind,
        triggers::{indexed_condition_kinds, EventKinds},
    },
    state::{
        ability::{Ability, PlayerSelector},
        card::{
            CardType, Keyword, Keywords, PrintedCharacteristics, ReplacementEffect, StaticAbility,
            StaticScope,
        },
        effect::Modification,
        game_object::{Object, PlayerId},
        zone::ZoneType,
    },
};
use std::sync::LazyLock;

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
    OffBattlefieldCreatureTypes = 1 << 20,
}

impl BoardFeature {
    fn on_board(self, board: &LayerBoard) -> bool {
        match self {
            Self::PlayerDesignation => board.storied != [false; 2] || board.ascend != [false; 2],
            Self::DayNight => !board.day_night_bound.is_empty(),
            Self::Skip => board.arithmetic.skip_replacements,
            Self::Control => !board.control_changes.is_empty(),
            Self::MayNotUntap => board.static_kinds.may_not_untap,
            Self::UntapLimit => board.static_kinds.untap_limit,
            Self::MayExertAsAttacks => board.static_kinds.may_exert_as_attacks,
            Self::SpellKeywordGrant => board.static_kinds.spell_keyword_grant,
            Self::AttackTax => board.static_kinds.attack_tax,
            Self::IgnoreHexproof => board.static_kinds.ignore_hexproof,
            Self::SuppressWardTriggers => board.static_kinds.suppress_ward_triggers,
            Self::SuppressEnters => board.static_kinds.entry_trigger_suppression,
            Self::Restriction => board.restriction_bits != 0,
            Self::GlobalColors => board.global_added_colors != 0,
            Self::OffBattlefieldCreatureTypes => board
                .off_battlefield_creature_types
                .iter()
                .any(|t| !t.is_empty()),
            Self::SearchControl => board.player_modifications.iter().flatten().any(|rule| {
                matches!(
                    rule.modification,
                    Modification::ControlledWhileSearchingLibrary
                        | Modification::SearchedCardsExiled
                )
            }),
            Self::Visibility => {
                board.has_hand_reveal_effect
                    || board.play_rules.iter().any(|p| {
                        p.library_top != LibraryTopAccess::Hidden
                            || p.look_at_opponent_face_down_creatures
                    })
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

#[derive(Clone, Copy, Default)]
pub(in crate::flow) struct BoardFeatures {
    mechanics: u32,
    triggers: EventKinds,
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
                self.triggers = EventKinds::ALL;
            }
            Modification::HasAbilitiesOfSource => {
                self.mechanics = u32::MAX;
                self.triggers = EventKinds::ALL;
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
                self.triggers = self.triggers | EventKinds::of(EventKind::AttackersDeclared)
            }
            _ => {}
        }
    }

    fn include_trigger(&mut self, ability: &Ability) {
        let Ability::Triggered { condition, .. } = ability;
        self.triggers = self.triggers | indexed_condition_kinds(condition);
    }

    fn include_static(&mut self, ability: &StaticAbility) {
        match ability {
            StaticAbility::LookAtLibraryTop
            | StaticAbility::LookAtOpponentFaceDownCreatures
            | StaticAbility::RevealLibraryTop => self.mechanics |= BoardFeature::Visibility as u32,
            StaticAbility::TypeGrant(grant) if grant.types.contains(&CardType::Creature) => {
                self.mechanics |= Self::ADDS_CREATURE_TYPE;
            }
            StaticAbility::KeywordGrant(grant) => {
                if matches!(grant.scope, StaticScope::SpellsYouControl(_)) {
                    self.mechanics |= BoardFeature::SpellKeywordGrant as u32;
                }
                self.mechanics |= keyword_features(grant.keywords)
            }
            StaticAbility::PlayerHas { modification, .. } => {
                self.include_modification(modification)
            }
            StaticAbility::TriggeredGrant(grant) => self.include_trigger(&grant.ability),
            StaticAbility::MayNotUntap => self.mechanics |= BoardFeature::MayNotUntap as u32,
            StaticAbility::UntapLimit { .. } => self.mechanics |= BoardFeature::UntapLimit as u32,
            StaticAbility::MayExertAsAttacks { .. } => {
                self.mechanics |= BoardFeature::MayExertAsAttacks as u32
            }
            StaticAbility::AttackTax { .. } => self.mechanics |= BoardFeature::AttackTax as u32,
            StaticAbility::IgnoreHexproof(_) => {
                self.mechanics |= BoardFeature::IgnoreHexproof as u32
            }
            StaticAbility::SuppressWardTriggers(_) => {
                self.mechanics |= BoardFeature::SuppressWardTriggers as u32
            }
            StaticAbility::SuppressEntersTriggers(_) => {
                self.mechanics |= BoardFeature::SuppressEnters as u32
            }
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
                    if matches!(effect.scope, StaticScope::YourCreaturesAndCreatureCards) {
                        self.mechanics |= BoardFeature::OffBattlefieldCreatureTypes as u32;
                    }
                    self.include_modification(modification);
                }
            }
            _ => {}
        }
    }
}

fn printed_features(face: &PrintedCharacteristics) -> BoardFeatures {
    let mut features = BoardFeatures {
        mechanics: keyword_features(face.keywords),
        triggers: EventKinds::NONE,
    };
    for ability in &face.abilities {
        features.include_trigger(ability);
    }
    // CR 702.174b: the permanent-spell gift trigger is seeded from the face.
    if let Some(gift) = face.gift().filter(|_| face.types.is_permanent()) {
        features.include_trigger(&Ability::gift_enters(gift, PlayerSelector::You));
    }
    for ability in &face.statics {
        features.include_static(ability);
    }
    for effect in &face.replacement_effects {
        features.mechanics |= BoardFeatures::PRINTED_REPLACEMENTS | replacement_features(effect);
    }
    features
}

// An object can keep its catalog ID when copy exceptions or a scenario edit
// changes its printed face. Only the identical printing can use the cached features.
static PRINTINGS: LazyLock<Vec<(&'static PrintedCharacteristics, BoardFeatures)>> =
    LazyLock::new(|| {
        default_content_pack()
            .definitions()
            .map(|d| (&*d.printed, printed_features(&d.printed)))
            .collect()
    });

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

    pub(in crate::flow) fn possible_trigger_kinds(&self) -> EventKinds {
        self.board_features().triggers
    }

    #[inline]
    fn board_features(&self) -> &BoardFeatures {
        self.state
            .board_features
            .get_or_init(|| self.scan_board_features())
    }

    fn scan_board_features(&self) -> BoardFeatures {
        let printings = &*PRINTINGS;
        let features = |object: &Object| match printings.get(object.definition_id.0 as usize) {
            Some(&(face, bits)) if std::ptr::eq(face, &**object) => bits,
            _ => printed_features(object),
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
        BoardFeature::OffBattlefieldCreatureTypes as u32,
        BoardFeature::MayNotUntap as u32,
        BoardFeature::UntapLimit as u32,
        BoardFeature::SpellKeywordGrant as u32,
        BoardFeature::SearchControl as u32,
        BoardFeature::IgnoreHexproof as u32,
        BoardFeature::SuppressWardTriggers as u32,
        BoardFeature::MayExertAsAttacks as u32,
        BoardFeatures::ADDS_CREATURE_TYPE,
        BoardFeatures::REMOVES_CREATURE_TYPE,
        BoardFeatures::PRINTED_REPLACEMENTS,
    ] {
        assert!(mask.is_power_of_two());
        assert_eq!(seen & mask, 0);
        seen |= mask;
    }
}
