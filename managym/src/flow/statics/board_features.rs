//! Cold-board filters for rules checked at every instruction or turn boundary.
//! The catalog face can rule a mechanic out even when another write has
//! invalidated its layered view. Positive matches still go through the layers.

use super::{Game, LayerBoard, LibraryTopAccess};
use crate::{
    cards::content_pack::default_content_pack,
    flow::{
        event::EventKind,
        triggers::{exact_move_subject, indexed_condition_kinds, EventMask},
    },
    state::{
        ability::{PlayerSelector, TriggerSubject, TriggeredAbility},
        card::{
            CardType, Keyword, Keywords, PrintedCharacteristics, ReplacementEffect, StaticAbility,
            StaticScope,
        },
        effect::Modification,
        game_object::{Object, PlayerId},
        zone::ZoneType,
    },
};
use strum::EnumCount;

#[derive(Clone, Copy, PartialEq, Eq, EnumCount)]
pub(in crate::flow) enum BoardFeature {
    PlayerDesignation,
    DayNight,
    Skip,
    Visibility,
    Control,
    Restriction,
    GlobalColors,
    SearchControl,
    AttackTax,
    BlockTax,
    SuppressEnters,
    MayNotUntap,
    SpellKeywordGrant,
    IgnoreHexproof,
    SuppressWardTriggers,
    MayExertAsAttacks,
    UntapLimit,
    SelfCreatureRules,
    SharedCreatureRules,
    SpellTriggerGrant,
    SpellsHaveAssist,
    SpellsHaveConspire,
    SpellsHaveAlternative,
    SpellsHaveCasualty,
    CardsInHandHaveMiracle,
    TriggerDoubler,
    OffBattlefieldCreatureTypes,
}

impl BoardFeature {
    fn bit(self) -> u32 {
        1 << self as u32
    }
}

/// Functioning static abilities on the layered board.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::flow) struct StaticMask(u32);

impl StaticMask {
    pub(super) fn note(&mut self, ability: &StaticAbility) {
        self.0 |= Self::of(ability).0;
    }

    fn of(ability: &StaticAbility) -> Self {
        let feature = match ability {
            StaticAbility::CreatureRule {
                scope: StaticScope::This,
                ..
            } => BoardFeature::SelfCreatureRules,
            StaticAbility::CreatureRule { .. } => BoardFeature::SharedCreatureRules,
            StaticAbility::AttackTax { .. } => BoardFeature::AttackTax,
            StaticAbility::BlockTax { .. } => BoardFeature::BlockTax,
            StaticAbility::IgnoreHexproof(_) => BoardFeature::IgnoreHexproof,
            StaticAbility::SuppressWardTriggers(_) => BoardFeature::SuppressWardTriggers,
            StaticAbility::SuppressEntersTriggers(_) => BoardFeature::SuppressEnters,
            StaticAbility::SpellsHaveAssist { .. } => BoardFeature::SpellsHaveAssist,
            StaticAbility::SpellsHaveCasualty { .. } => BoardFeature::SpellsHaveCasualty,
            StaticAbility::SpellsHaveConspire { .. } => BoardFeature::SpellsHaveConspire,
            StaticAbility::SpellsHaveAlternative { .. } => BoardFeature::SpellsHaveAlternative,
            StaticAbility::CardsInHandHaveMiracle { .. } => BoardFeature::CardsInHandHaveMiracle,
            StaticAbility::TriggersAdditionalTime(_) => BoardFeature::TriggerDoubler,
            StaticAbility::MayNotUntap => BoardFeature::MayNotUntap,
            StaticAbility::UntapLimit { .. } => BoardFeature::UntapLimit,
            StaticAbility::MayExertAsAttacks { .. } => BoardFeature::MayExertAsAttacks,
            StaticAbility::KeywordGrant(grant)
                if matches!(grant.scope, StaticScope::SpellsYouControl(_)) =>
            {
                BoardFeature::SpellKeywordGrant
            }
            StaticAbility::TriggeredGrant(grant)
                if matches!(grant.scope, StaticScope::SpellsYouControl(_)) =>
            {
                BoardFeature::SpellTriggerGrant
            }
            _ => return Self::default(),
        };
        Self(feature.bit())
    }
}

impl LayerBoard {
    #[inline]
    pub(in crate::flow) fn has_feature(&self, feature: BoardFeature) -> bool {
        use BoardFeature::*;
        match feature {
            SelfCreatureRules
            | SharedCreatureRules
            | SpellTriggerGrant
            | SpellsHaveAssist
            | SpellsHaveConspire
            | SpellsHaveAlternative
            | SpellsHaveCasualty
            | CardsInHandHaveMiracle
            | TriggerDoubler
            | MayNotUntap
            | UntapLimit
            | MayExertAsAttacks
            | SpellKeywordGrant
            | AttackTax
            | BlockTax
            | IgnoreHexproof
            | SuppressWardTriggers
            | SuppressEnters => self.static_kinds.0 & feature.bit() != 0,
            PlayerDesignation => self.storied != [false; 2] || self.ascend != [false; 2],
            DayNight => !self.day_night_bound.is_empty(),
            Skip => self
                .arithmetic
                .flags
                .has(crate::flow::mana::PaymentMask::SKIP_REPLACEMENTS),
            Control => !self.control_changes.is_empty(),
            Restriction => self.restriction_bits != 0,
            GlobalColors => self.global_added_colors != 0,
            OffBattlefieldCreatureTypes => self
                .off_battlefield_creature_types
                .iter()
                .any(|types| !types.is_empty()),
            SearchControl => self.player_modifications.iter().flatten().any(|rule| {
                matches!(
                    rule.modification,
                    Modification::ControlledWhileSearchingLibrary
                        | Modification::SearchedCardsExiled
                )
            }),
            Visibility => {
                self.has_hand_reveal_effect
                    || self
                        .play_rules
                        .iter()
                        .any(|p| p.library_top != LibraryTopAccess::Hidden)
                    || self.player_modifications.iter().flatten().any(|rule| {
                        matches!(
                            rule.modification,
                            Modification::SeesOpponentsHands
                                | Modification::HandRevealed
                                | Modification::LookAtOpponentFaceDownCreatures
                        )
                    })
            }
        }
    }
}

fn keyword_features(keywords: Keywords) -> u32 {
    let mut bits = 0;
    if keywords.has(Keyword::Storied) || keywords.has(Keyword::Ascend) {
        bits |= BoardFeature::PlayerDesignation.bit();
    }
    if keywords.has(Keyword::Daybound) || keywords.has(Keyword::Nightbound) {
        bits |= BoardFeature::DayNight.bit();
    }
    bits
}

fn replacement_features(effect: &ReplacementEffect) -> u32 {
    match effect {
        ReplacementEffect::Skip { .. } => BoardFeature::Skip.bit(),
        ReplacementEffect::ModifyLifeLoss { .. } => BoardFeatures::LIFE_LOSS_REPLACEMENTS,
        ReplacementEffect::ActiveIf { effect, .. } => replacement_features(effect),
        _ => 0,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct BoardFeatures {
    mechanics: u32,
    triggers: EventMask,
}

const _: () = assert!(BoardFeature::COUNT + 4 < u32::BITS as usize);
impl BoardFeatures {
    const LIFE_LOSS_REPLACEMENTS: u32 = 1 << (BoardFeature::COUNT + 4);
    // Unlike LayerBoard::has_feature, these describe possible changes across
    // revisions, even when a conditional effect is currently inactive.
    const ADDS_CREATURE_TYPE: u32 = 1 << BoardFeature::COUNT;
    const REMOVES_CREATURE_TYPE: u32 = 1 << (BoardFeature::COUNT + 1);
    const PRINTED_REPLACEMENTS: u32 = 1 << (BoardFeature::COUNT + 2);
    const MOVE_OBSERVER: u32 = 1 << (BoardFeature::COUNT + 3);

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
            Modification::Control => self.mechanics |= BoardFeature::Control.bit(),
            Modification::SeesOpponentsHands
            | Modification::HandRevealed
            | Modification::LookAtOpponentFaceDownCreatures => {
                self.mechanics |= BoardFeature::Visibility.bit()
            }
            Modification::ControlledWhileSearchingLibrary | Modification::SearchedCardsExiled => {
                self.mechanics |= BoardFeature::SearchControl.bit()
            }
            Modification::AddKeywords(keys) => self.mechanics |= keyword_features(*keys),
            Modification::DamageLifeFloor => self.mechanics |= Self::LIFE_LOSS_REPLACEMENTS,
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
            Modification::Restriction(_) => self.mechanics |= BoardFeature::Restriction.bit(),
            Modification::Firebending(_) => {
                self.triggers = self.triggers | EventMask::of(EventKind::AttackersDeclared)
            }
            _ => {}
        }
    }

    fn include_trigger(&mut self, ability: &TriggeredAbility) {
        let events = indexed_condition_kinds(&ability.condition);
        self.triggers = self.triggers | events;
        if events.contains(EventKind::CardMoved)
            && !matches!(
                exact_move_subject(&ability.condition),
                Some(TriggerSubject::This)
            )
        {
            self.mechanics |= Self::MOVE_OBSERVER;
        }
    }

    fn include_static(&mut self, ability: &StaticAbility) {
        self.mechanics |= StaticMask::of(ability).0;
        match ability {
            StaticAbility::LookAtLibraryTop | StaticAbility::RevealLibraryTop => {
                self.mechanics |= BoardFeature::Visibility.bit()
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
            StaticAbility::Restriction(_) => self.mechanics |= BoardFeature::Restriction.bit(),
            StaticAbility::Continuous(effect) => {
                for modification in &effect.modifications {
                    if matches!(effect.scope, StaticScope::AllObjects)
                        && matches!(
                            modification,
                            Modification::AddColors(_) | Modification::AddChosenColor
                        )
                    {
                        self.mechanics |= BoardFeature::GlobalColors.bit();
                    }
                    if matches!(effect.scope, StaticScope::YourCreaturesAndCreatureCards) {
                        self.mechanics |= BoardFeature::OffBattlefieldCreatureTypes.bit();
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
        let mask = feature.bit();
        let cached = self.state.board_features.get();
        if cached.is_some_and(|features| features.mechanics & mask == 0) {
            debug_assert!(!self.with_layer_board(|board| board.has_feature(feature)));
            return false;
        }
        {
            let derived = self.derived.borrow();
            if derived.revisions == self.state.revisions() {
                if let Some(board) = &derived.board {
                    return board.has_feature(feature);
                }
            }
        }
        let possible = self.board_features().mechanics & mask != 0;
        debug_assert!(
            possible || !self.with_layer_board(|board| board.has_feature(feature)),
            "cold board feature filter missed a layered rule"
        );
        possible
    }

    pub(in crate::flow) fn has_printed_skip_replacement(&self) -> bool {
        self.may_have_board_feature(BoardFeature::Skip)
            && self.with_layer_board(|board| board.has_feature(BoardFeature::Skip))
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

    // A dormant rule can turn on halfway through a batch. Check all sources,
    // even when the current layered board has no active visibility rules.
    pub(in crate::flow) fn may_change_visibility_during_moves(&self) -> bool {
        let mask = BoardFeature::Visibility.bit()
            | BoardFeature::Control.bit()
            | BoardFeature::SearchControl.bit();
        self.board_features().mechanics & mask != 0
    }

    // The layer board filters battlefield sources for ability loss (CR 613.1f).
    pub(in crate::flow) fn may_have_printed_replacements(&self) -> bool {
        self.board_features().mechanics & BoardFeatures::PRINTED_REPLACEMENTS != 0
    }

    pub(in crate::flow) fn may_have_life_loss_replacements(&self) -> bool {
        self.board_features().mechanics & BoardFeatures::LIFE_LOSS_REPLACEMENTS != 0
    }

    // A departure can restore a suppressed listener. Read the possible
    // rules on the completed board, including inactive grants and copies.
    pub(in crate::flow) fn may_observe_other_moves(&self) -> bool {
        self.board_features().mechanics & BoardFeatures::MOVE_OBSERVER != 0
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
                board.mechanics |= BoardFeature::Control.bit();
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
