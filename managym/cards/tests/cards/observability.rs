//! State witnesses describe what each viewer sees. Exhaustive patterns keep
//! new state fields and card rules in review alongside the directed examples.
//! Catalog tests check the learning tokens independently of the viewer.
//! Policy graph projections are tested in the engine's policy_input module.

use managym::state::card::SourceQuality;
use managym::state::cost_modification::{CostModification, CostSubject};
use managym::state::permission::{PlayDuration, PlayScope, PlayTerms, StaticPlay};
use managym::state::stack_object::AdditionalCostKind;

use crate::support::game::move_card;
use crate::support::inspect::{current_object, observed, visible_permanent, zone_of};
use crate::support::{
    game::{
        clear_summoning_sickness, deck, five_color_setup, five_color_unfunded_setup,
        force_new_card_in_hand, move_to_hand, protection, put_onto_battlefield, until_end_of_turn,
        ur_lessons_setup, Scenario,
    },
    inspect::{card_of, library_card},
    play::{
        activate, cast, cast_card, choose, choose_mode, pass_until, resolve_top, settle,
        spend_colorless, tap_for_mana, target_opponent,
    },
};
use managym::flow::zones::TransformCause;
use managym::state::ability::{
    AbilitySet, AbilitySlot, EntersUnder, ExileStop, ManaTypeSource, Modes, Program,
};
use managym::state::game_object::ObjectKind;
use managym::{
    agent::{
        action::{Action, ActionSpaceKind},
        continuation::{delayed_event_code, ContinuationFrame, MAX_DELAYED_EVENT_CODE},
        observation::{CardData, CharacteristicsData, ContinuousEffectData, Observation},
        record_vocabulary::missing_program_tokens,
    },
    flow::{
        trigger::DelayedTriggerEvent,
        turn::{PlayerTurnHistory, StepKind, TurnState},
    },
    state::{
        effect::{Affected, CopyException, EffectDuration, MaxHandSize, Modification},
        game_object::{ObjectId, PermanentId, PlayerId, Target},
        mana::Color,
        permanent::CounterKind,
        zone::ZoneType,
    },
};
use managym::{
    cards::{
        content_pack::default_content_pack,
        tokens::{
            catalog_tokens, definition_tokens, definition_tokens_unchecked, name_value,
            rules_tokens_unchecked, TokenKind,
        },
    },
    state::{
        ability::{
            Actor, AdditionalStep, Aggregate, AttackSize, BoundController, CastFrom, CastManaValue,
            CastWindow, Condition, DamageKind, DamageRecipientFilter, DayNight, DelayedEvent,
            DelayedExpiry, DelayedFrequency, Effect, EffectValue, Except, KeywordAction,
            LinkedChooser, LinkedExile, ObjectClause, ObjectProperty, ObjectSelector, PaymentCost,
            Per, PlayerQuantity, PlayerSelector, SpellTargetFilter, SpellTargetQuantifier,
            TargetRelation, TargetRequirement, TargetSpec, TriggerCondition, TriggerSubject,
            TriggeredAbility, TurnOccurrence, TurnStep, Whose,
        },
        card::{
            ActivatedAbilityDefinition, ActivationRestrictions, AdditionalCost,
            AdditionalTriggerEvent, AdditionalTriggers, AlternativeCost, BlockRestriction,
            CardType, DamageRecipient, DamageSource, DamageTransform, EntryScope, GiftKind,
            InheritedAbilitySource, InsetSpell, Keyword, Keywords, ManaPaymentAssist,
            ObjectDefinition, PrintedCharacteristics, ReplacementEffect, Restriction,
            SacrificeCost, SetCharacteristics, StaticAbility, StaticBlockRestriction,
            StaticKeywordGrant, StaticLandType, StaticRestriction, StaticScope,
            StaticTriggeredGrant, StaticTypeGrant, TriggeredManaAbility, TriggeredManaOutput,
        },
        mana::{Mana, ManaCost, ManaRestriction, ManaSpending, SpendPredicate},
        payment::How,
        permanent::Permanent,
        player::Player,
        predicate::{CardPredicate, SourceRelation},
        subtype::SubtypeCategory,
    },
    Game, PlayerConfig,
};
use std::collections::BTreeSet;
use std::sync::Arc;

// ---------------------------------------------------------------------------
// Where each piece of state is observed.

/// How the policy sees one state field.
#[derive(Clone, Copy, Debug)]
enum Seen {
    Power,
    Ward,
    Kicker,
    /// Observed through another field named here.
    Via(&'static str),
    /// Changes which actions are legal (the action space), as described.
    Actions(&'static str),
    /// Never visible at a decision point, with the reason.
    Transient(&'static str),
    /// Object identity or bookkeeping rather than game state.
    Identity,
}

fn permanent_fields(permanent: &Permanent) -> Vec<(&'static str, Seen)> {
    let Permanent {
        chosen: _,
        entered_face_down: _,
        plain_face_down_entry: _,
        transforms: _,
        id: _,
        object: _,
        controller: _,
        control_differs_from_entry: _,
        tapped: _,
        phased_out: _,
        designations: _,
        noted_mana_types: _,
        class_level: _,
        without_continuous_control: _,
        damage: _,
        deathtouch_damage: _,
        entry_turn: _,
        history: _,
        timestamp: _,
        counters: _,
        attacking: _,
        spell_entry: _,
        attached_to: _,
        ability_history: _,
        loyalty_activated_this_turn: _,
        further_loyalty_activations_this_turn: _,
        keyword_counter_timestamps: _,
    } = permanent;
    vec![
        (
            "chosen",
            Seen::Via("chosen color, creature type or card name fact"),
        ),
        ("id", Seen::Identity),
        (
            "entered_this_turn",
            Seen::Via("PermanentData.entered_this_turn"),
        ),
        ("card", Seen::Via("PermanentData.registry_key")),
        (
            "manifested",
            Seen::Via("face_down field and viewer-specific definition and object reference"),
        ),
        ("controller", Seen::Via("PermanentData.controller_id")),
        (
            "control_differs_from_entry",
            Seen::Via("PermanentData.entry_controller_id"),
        ),
        (
            "plain_face_down_entry",
            Seen::Actions("a plain face-down creature offers no turn-up for its mana cost"),
        ),
        ("transforms", Seen::Via("PermanentData.transforms")),
        ("tapped", Seen::Via("PermanentData.tapped")),
        ("phased_out", Seen::Via("PermanentData.phased_out")),
        ("designations", Seen::Via("PermanentData.designations")),
        (
            "noted_mana_types",
            Seen::Via("PermanentData.noted_mana_types"),
        ),
        ("class_level", Seen::Via("PermanentData.class_level")),
        (
            "summoning_sick",
            Seen::Via("PermanentData.is_summoning_sick"),
        ),
        ("damage", Seen::Via("PermanentData.damage")),
        (
            "deathtouch_damage",
            Seen::Transient("the state-based action check consumes the record before priority"),
        ),
        (
            "dealt_damage_this_turn",
            Seen::Via("PermanentData.dealt_damage_this_turn"),
        ),
        (
            "dealt_combat_damage",
            Seen::Via("PermanentData.dealt_combat_damage"),
        ),
        ("timestamp", Seen::Via("PermanentData.timestamp")),
        ("counters", Seen::Via("counters")),
        (
            "keyword_counter_timestamps",
            Seen::Via("keyword_counter_timestamps"),
        ),
        ("attacking", Seen::Via("PermanentData.attacking")),
        (
            "spell_entry",
            Seen::Transient("its own entering trigger captures the spell's choices and payment"),
        ),
        ("attached_to", Seen::Via("PermanentData.attached_to")),
        (
            "ability_history.spent_abilities",
            Seen::Via("used_abilities"),
        ),
        (
            "loyalty_activated_this_turn",
            Seen::Via("PermanentData.loyalty_activated_this_turn"),
        ),
        (
            "further_loyalty_activations_this_turn",
            Seen::Via("PermanentData.further_loyalty_activations_this_turn"),
        ),
    ]
}

fn player_fields(player: &Player) -> Vec<(&'static str, Seen)> {
    let Player {
        id: _,
        index: _,
        deck: _,
        sideboard: _,
        companion: _,
        name: _,
        life: _,
        starting_life: _,
        drew_when_empty: _,
        enduring_story: _,
        citys_blessing: _,
        speed: _,
        ring_temptations: _,
        counters: _,
        mana_pool: _,
        dungeon: _,
    } = player;
    vec![
        ("id", Seen::Identity),
        ("index", Seen::Identity),
        (
            "companion",
            Seen::Via("revealed definition and availability in PlayerData"),
        ),
        ("deck", Seen::Via("decklists (main and unseen counts)")),
        ("sideboard", Seen::Via("decklists (sideboard counts)")),
        ("name", Seen::Identity),
        ("life", Seen::Via("PlayerData.life")),
        (
            "starting_life",
            Seen::Actions("activations gated on life above it are offered or withheld"),
        ),
        (
            "drew_when_empty",
            Seen::Transient("the player loses at the next state-based check"),
        ),
        ("enduring_story", Seen::Via("PlayerData.enduring_story")),
        ("citys_blessing", Seen::Via("PlayerData.citys_blessing")),
        ("speed", Seen::Via("PlayerData.speed")),
        ("ring_temptations", Seen::Via("PlayerData.ring_temptations")),
        ("counters", Seen::Via("counters")),
        ("mana_pool", Seen::Via("PlayerData.mana")),
        (
            "dungeon",
            Seen::Via("PlayerData.completed_dungeons and the venture decision"),
        ),
    ]
}

/// A witness's record form: fixed amounts only.
fn resolved(modification: &Modification<EffectValue>) -> Modification {
    modification.resolve(|value| match value {
        EffectValue::Fixed(amount) => *amount,
        other => panic!("witness amounts are fixed: {other:?}"),
    })
}

/// One value of every `Modification` variant, with whether it affects a
/// player.
fn modification_witnesses() -> Vec<(bool, Modification<EffectValue>)> {
    let pack = default_content_pack();
    let definition_id = pack.definition_id("Gray Ogre").unwrap();
    let copy = std::sync::Arc::new(managym::state::game_object::CopiableValues {
        definition_id: Some(definition_id),
        definition: pack.definition(definition_id).unwrap().clone(),
        faces: None,
        copy_overrides_faces: false,
        copy: None,
    });
    let permanent = |modification| (false, modification);
    let mut witnesses = vec![
        permanent(Modification::Copy(copy)),
        (
            true,
            Modification::StateBasedActionDoesntApply(
                managym::state::card::StateBasedAction::LegendRule,
            ),
        ),
        permanent(Modification::SetCreatureTypes(vec!["Bear".into()])),
        permanent(Modification::AddTypes(vec![CardType::Artifact])),
        permanent(Modification::LoseLandTypes),
        permanent(Modification::SetTypes {
            types: vec![CardType::Land],
            subtypes: vec![],
        }),
        permanent(Modification::SetColors([Color::Red].into_iter().collect())),
        permanent(Modification::SetChosenColor),
        permanent(Modification::AddChosenColor),
        permanent(Modification::AddChosenCreatureType),
        permanent(Modification::SetBasicLandType("Swamp".into())),
        permanent(Modification::SetChosenBasicLandType),
        permanent(Modification::AddColors([Color::Blue].into_iter().collect())),
        permanent(Modification::AttackRequirement(Box::new(
            managym::state::effect::RequiredDefender::Player(
                managym::state::ability::PlayerSelector::ChosenPlayer,
            ),
        ))),
        permanent(Modification::BlockRequirement(Box::new(
            managym::state::effect::RequiredAttacker::Object(ObjectSelector::Moved),
        ))),
        permanent(Modification::SetEnchant(Box::new(
            managym::state::effect::EnchantCreature::Selected(ObjectSelector::Moved),
        ))),
        permanent(Modification::GrantActivated(Box::default())),
        permanent(Modification::GrantTriggered(Box::new(TriggeredAbility {
            condition: TriggerCondition::beginning_of(TurnStep::Upkeep, Actor::You),
            intervening_if: None,
            program: vec![Effect::draw_cards(EffectValue::Fixed(1))].into(),
        }))),
        permanent(Modification::GrantStatic(Box::new(
            StaticAbility::controller_has(Modification::MaxHandSize(MaxHandSize::Unlimited)),
        ))),
        permanent(Modification::SwitchPt),
        permanent(Modification::LoseNonManaAbilities),
        permanent(Modification::AddSubtypes(vec!["Ally".into()])),
        permanent(Modification::BecomeCreature),
        permanent(Modification::AddKeywords(Keywords::of(&[Keyword::Flying]))),
        permanent(Modification::Nonlegendary),
        permanent(Modification::Legendary),
        permanent(Modification::LoseAllAbilities),
        permanent(Modification::Firebending(2)),
        permanent(Modification::SetLoyalty(3.into())),
        permanent(Modification::base_pt(Some(4), None)),
        permanent(Modification::pump(2, 1)),
        permanent(Modification::Saddled),
        (true, Modification::Hexproof),
        permanent(Modification::LoseKeywords(Keywords::of(&[
            Keyword::Hexproof,
        ]))),
        permanent(Modification::replacement(
            ReplacementEffect::exile_this_instead_of_dying(),
        )),
        permanent(Modification::replacement(ReplacementEffect::Regenerate)),
        permanent(Modification::replacement(ReplacementEffect::ModifyDamage {
            source: DamageSource::any(),
            recipient: DamageRecipient::This,
            kind: DamageKind::Combat,
            transform: DamageTransform::PreventAll,
        })),
        permanent(Modification::replacement(ReplacementEffect::ExileInstead)),
        permanent(Modification::replacement(
            ReplacementEffect::ExileOnResolve {
                counter: Some(CounterKind::Dream),
                yours: false,
                returns: false,
                plotted: false,
            },
        )),
        (true, Modification::KeepUnspentMana(Color::Red)),
        (true, Modification::MaxHandSize(MaxHandSize::Unlimited)),
        (true, Modification::AdditionalLandPlay),
        (true, Modification::UnlimitedLandPlays),
        (true, Modification::LoyaltyAtInstantSpeed(Box::default())),
        (true, Modification::NextCreatureCastFlash),
        (true, Modification::NextSpellFree(Box::default())),
        (true, Modification::NextSpellHasStorm(Box::default())),
        (
            true,
            Modification::CreatureRule(
                managym::state::card::CreatureRule::AssignDamageWithAbsolutePower,
            ),
        ),
        permanent(Modification::BlockRestriction(Box::new(
            BlockRestriction::CantBeBlockedBy(Default::default()),
        ))),
        (
            true,
            Modification::SpellCost(std::sync::Arc::new(CostModification::reduce(
                CostSubject::spells(Default::default()),
                1,
            ))),
        ),
        (
            true,
            Modification::NextSpellCost(std::sync::Arc::new(CostModification::reduce(
                CostSubject::spells(Default::default()),
                1,
            ))),
        ),
        (
            true,
            Modification::replacement(ReplacementEffect::Skip {
                optional: false,
                then: Vec::new(),
                who: Actor::You,
                what: managym::state::card::Skipped::CombatPhases,
            }),
        ),
        (true, Modification::LifeTotalCantChange),
        (true, Modification::PayLifeToAddMana),
        (true, Modification::ExileLibraryInsteadOfPayLife),
        (true, Modification::CantGainLife),
        (true, Modification::CantDraw),
        (true, Modification::CantDrawMoreThan(1)),
        (true, Modification::CastOnlyFromHand),
        (true, Modification::CastOnlyAsSorcery),
        permanent(Modification::RemoveTypes(vec![CardType::Creature])),
        (true, Modification::CantCastOrActivateNonmana),
        (true, Modification::CantCastOrActivate),
        (true, Modification::HandRevealed),
        (true, Modification::FirstCoinFlipWins),
        (true, Modification::ReuseExhaustOnceEachTurn),
        (true, Modification::ExtraPowerUpActivation),
        permanent(Modification::ExtraLoyaltyActivations(2)),
        (
            true,
            Modification::LoyaltyActivationsPerTurn {
                planeswalkers: Box::default(),
                count: 2,
            },
        ),
        (true, Modification::ExtraBoastActivation),
        (true, Modification::SeesOpponentsHands),
        (true, Modification::LookAtOpponentFaceDownCreatures),
        (true, Modification::ControlledWhileSearchingLibrary),
        (true, Modification::SearchedCardsExiled),
        (true, Modification::PayLifeForMana(Color::Black)),
        (true, Modification::SpendAnyManaToCast(Box::default())),
        (true, Modification::SpendAnyColorToCast(Box::default())),
        (true, Modification::SpendAnyColorToActivate(Box::default())),
        (true, Modification::CantLoseAndOpponentsCantWin),
        (true, Modification::DamageLifeFloor),
        (true, Modification::CantActivatePowerUp),
        (true, Modification::CantActivate(Box::default())),
        (true, Modification::CantPlayFromHand),
        (true, Modification::CantCast(Box::default())),
        (
            true,
            Modification::CantCastMoreThan {
                spells: Box::default(),
                each_turn: 1,
            },
        ),
        (
            true,
            Modification::CantCastMoreThanAdditional {
                spells: Box::default(),
                count: 1,
            },
        ),
        permanent(Modification::Control),
        permanent(Modification::HasAbilitiesOfSource),
        permanent(Modification::SetName("Humble Merchant".into())),
        permanent(Modification::AllCreatureTypes),
        permanent(Modification::GrantEmbalm),
        permanent(Modification::TriggersAdditionalTime),
        permanent(Modification::NoManaCost),
        (
            true,
            Modification::replacement(ReplacementEffect::MultiplyTokens {
                predicate: Default::default(),
                multiplier: 2,
                controlled_by: Actor::You,
            }),
        ),
        (
            true,
            Modification::replacement(ReplacementEffect::ModifyCounters {
                controlled_by: Actor::You,
                effects_only: false,
                kind: None,
                predicate: CardPredicate::default(),
                multiplier: 1,
                additional: 1,
                who: Actor::AnyPlayer,
                divisor: 1,
                players: false,
            }),
        ),
        (true, Modification::DamageCantBePrevented(DamageKind::Any)),
        (
            true,
            Modification::SourcesDamageCantBePrevented {
                kind: DamageKind::Combat,
                sources: Box::new(DamageSource::Matching {
                    whose: Whose::controlled_by(Actor::You),
                    predicate: None,
                }),
            },
        ),
        (true, Modification::NothingCanBeCountered),
        (true, Modification::OpponentEffectsCantCauseDiscard),
        (true, Modification::OpponentEffectsCantCauseSacrifice),
        (true, Modification::EachCreatureAttacksAndAvoidsController),
        (true, Modification::CreaturesAttackEachCombat),
        (true, Modification::AttackTax(ManaCost::parse("{2}"))),
        permanent(Modification::replacement(
            ReplacementEffect::EntersWithCounters {
                tapped_if: None,
                on: EntryScope::This,
                kind: CounterKind::PlusOnePlusOne,
                count: 1.into(),
                condition: None,
                extra_counters: Vec::new(),
            },
        )),
    ];
    witnesses.extend(
        Restriction::ALL
            .into_iter()
            .map(|kind| permanent(Modification::Restriction(kind))),
    );
    witnesses
}

/// The token each `ObjectSelector` contributes; no wildcard.
fn selector_token(selector: &ObjectSelector) -> &'static str {
    match selector {
        ObjectSelector::This => "ObjectSelector::This",
        ObjectSelector::Affected => "ObjectSelector::Affected",
        ObjectSelector::ClauseTarget(_) => "ObjectSelector::ClauseTarget",
        ObjectSelector::AllTargets => "ObjectSelector::AllTargets",
        ObjectSelector::Target(_) => "ObjectSelector::Target",
        ObjectSelector::Targets => "ObjectSelector::Targets",
        ObjectSelector::TargetAndSameName(_) => "ObjectSelector::TargetAndSameName",
        ObjectSelector::Triggering => "ObjectSelector::Triggering",
        ObjectSelector::AttackedDefender => "ObjectSelector::AttackedDefender",
        ObjectSelector::TriggeringDamageRecipient => "ObjectSelector::TriggeringDamageRecipient",
        ObjectSelector::TriggeringSpellTargets => "ObjectSelector::TriggeringSpellTargets",
        ObjectSelector::Stack { .. } => "ObjectSelector::Stack",
        ObjectSelector::Attached => "ObjectSelector::Attached",
        ObjectSelector::AttachedTo(_) => "ObjectSelector::AttachedTo",
        ObjectSelector::CanEquip { .. } => "ObjectSelector::CanEquip",
        ObjectSelector::CreatedThisWay => "ObjectSelector::CreatedThisWay",
        ObjectSelector::Amassed => "ObjectSelector::Amassed",
        ObjectSelector::LibraryTop(_) => "ObjectSelector::LibraryTop",
        ObjectSelector::LibraryBottom(_) => "ObjectSelector::LibraryBottom",
        ObjectSelector::LibraryTopOf { .. } => "ObjectSelector::LibraryTopOf",
        ObjectSelector::GraveyardTopMatching { .. } => "ObjectSelector::GraveyardTopMatching",
        ObjectSelector::LibraryExceptBottom => "ObjectSelector::LibraryExceptBottom",
        ObjectSelector::ExiledWithSource => "ObjectSelector::ExiledWithSource",
        ObjectSelector::Remembered => "ObjectSelector::Remembered",
        ObjectSelector::Grantor => "ObjectSelector::Grantor",
        ObjectSelector::Moved => "ObjectSelector::Moved",
        ObjectSelector::Departed => "ObjectSelector::Departed",
        ObjectSelector::CountersPutThisWay => "ObjectSelector::CountersPutThisWay",
        ObjectSelector::CardsThisWay => "ObjectSelector::CardsThisWay",
        ObjectSelector::DamagedThisWay => "ObjectSelector::DamagedThisWay",
        ObjectSelector::Selected => "ObjectSelector::Selected",
        ObjectSelector::DrawnThisTurn => "ObjectSelector::DrawnThisTurn",
        ObjectSelector::Unselected => "ObjectSelector::Unselected",
        ObjectSelector::Paid(_) => "ObjectSelector::Paid",
        ObjectSelector::PaidToward(_) => "ObjectSelector::PaidToward",
        ObjectSelector::Matching { .. } => "ObjectSelector::Matching",
        ObjectSelector::Zone(_) => "ObjectSelector::Zone",
        ObjectSelector::OutsideGame => "ObjectSelector::OutsideGame",
        ObjectSelector::ZoneOf { .. } => "ObjectSelector::ZoneOf",
        ObjectSelector::Union(_) => "ObjectSelector::Union",
        ObjectSelector::Players(_) => "ObjectSelector::Players",
        ObjectSelector::NextSpellOfType(_) => "ObjectSelector::NextSpellOfType",
        ObjectSelector::CounteredAbilitySources => "ObjectSelector::CounteredAbilitySources",
        ObjectSelector::NextSpellYouCast => "ObjectSelector::NextSpellYouCast",
        ObjectSelector::Chosen { .. } => "ObjectSelector::Chosen",
        ObjectSelector::Each { .. } => "ObjectSelector::Each",
    }
}

fn selector_witnesses() -> Vec<ObjectSelector> {
    vec![
        ObjectSelector::Affected,
        ObjectSelector::This,
        ObjectSelector::target(TargetSpec::creature()),
        ObjectSelector::Targets,
        ObjectSelector::ClauseTarget(0),
        ObjectSelector::AllTargets,
        ObjectSelector::TargetAndSameName(Some(Box::new(TargetSpec::creature()))),
        ObjectSelector::Triggering,
        ObjectSelector::TriggeringDamageRecipient,
        ObjectSelector::AttackedDefender,
        ObjectSelector::TriggeringSpellTargets,
        ObjectSelector::Stack {
            controller: Actor::Opponent,
        },
        ObjectSelector::Attached,
        ObjectSelector::AttachedTo(Box::new(ObjectSelector::target(TargetSpec::creature()))),
        ObjectSelector::CanEquip {
            equipment: Box::new(ObjectSelector::Remembered),
            hosts: Box::new(ObjectSelector::each_you_control(CardPredicate::subtype(
                "Samurai",
            ))),
        },
        ObjectSelector::CreatedThisWay,
        ObjectSelector::Amassed,
        ObjectSelector::Remembered,
        ObjectSelector::GraveyardTopMatching {
            owner: PlayerSelector::You,
            predicate: Box::new(CardPredicate::creature()),
        },
        ObjectSelector::LibraryExceptBottom,
        ObjectSelector::ExiledWithSource,
        ObjectSelector::Grantor,
        ObjectSelector::Moved,
        ObjectSelector::Departed,
        ObjectSelector::CountersPutThisWay,
        ObjectSelector::CardsThisWay,
        ObjectSelector::DamagedThisWay,
        ObjectSelector::Selected,
        ObjectSelector::DrawnThisTurn,
        ObjectSelector::Unselected,
        ObjectSelector::LibraryTop(Box::new(EffectValue::Fixed(3))),
        ObjectSelector::LibraryBottom(Box::new(EffectValue::TriggeringAmount)),
        ObjectSelector::Paid(How::Sacrificed),
        ObjectSelector::PaidToward(managym::state::payment::Toward::Convoke),
        ObjectSelector::Matching {
            of: Box::new(ObjectSelector::CardsThisWay),
            predicate: Box::new(CardPredicate::creature()),
            in_zone: None,
            owned_by: Actor::AnyPlayer,
            controlled_by: Actor::AnyPlayer,
        },
        ObjectSelector::Zone(ZoneType::Hand),
        ObjectSelector::OutsideGame,
        ObjectSelector::ZoneOf {
            player: PlayerSelector::target(TargetSpec::opponent()),
            zone: ZoneType::Library,
        },
        ObjectSelector::ZoneOf {
            player: PlayerSelector::TargetClause(0),
            zone: ZoneType::Hand,
        },
        ObjectSelector::Union(vec![ObjectSelector::This, ObjectSelector::Selected]),
        ObjectSelector::Players(PlayerSelector::You),
        ObjectSelector::NextSpellYouCast,
        ObjectSelector::NextSpellOfType(CardType::Creature),
        ObjectSelector::CounteredAbilitySources,
        ObjectSelector::another_chosen(CardPredicate::creature()),
        ObjectSelector::Each(Box::new(managym_state::ability::EachSelector {
            max_mana_value: Some(Box::new(EffectValue::X)),
            ..managym_state::ability::EachSelector::new(ObjectClause::creature_you_control())
        })),
        ObjectSelector::graveyard(Actor::AnyPlayer, CardPredicate::creature()),
    ]
}

/// The token each `Except` contributes; no wildcard.
fn except_token(except: &Except) -> &'static str {
    match except {
        Except::This => "Except::This",
        Except::Triggering => "Except::Triggering",
        Except::Moved => "Except::Moved",
        Except::Target => "Except::Target",
        Except::CreatedThisWay => "Except::CreatedThisWay",
        Except::Remembered => "Except::Remembered",
        Except::Selected => "Except::Selected",
        Except::SelectedAndKin => "Except::SelectedAndKin",
        Except::Matching { .. } => "Except::Matching",
    }
}

/// The token each `PlayerSelector` contributes; no wildcard.
fn player_selector_token(player: &PlayerSelector) -> &'static str {
    match player {
        PlayerSelector::You => "PlayerSelector::You",
        PlayerSelector::EachOpponent => "PlayerSelector::EachOpponent",
        PlayerSelector::EachPlayer => "PlayerSelector::EachPlayer",
        PlayerSelector::TriggeringPlayer => "PlayerSelector::TriggeringPlayer",
        PlayerSelector::TriggeringPlayersOpponents => "PlayerSelector::TriggeringPlayersOpponents",
        PlayerSelector::TriggeringController => "PlayerSelector::TriggeringController",
        PlayerSelector::TargetClause(_) => "PlayerSelector::TargetClause",
        PlayerSelector::Target(_) => "PlayerSelector::Target",
        PlayerSelector::TargetController => "PlayerSelector::TargetController",
        PlayerSelector::TargetOrController => "PlayerSelector::TargetOrController",
        PlayerSelector::TargetOwner => "PlayerSelector::TargetOwner",
        PlayerSelector::Accepting => "PlayerSelector::Accepting",
        PlayerSelector::Declining => "PlayerSelector::Declining",
        PlayerSelector::EnchantedPlayer => "PlayerSelector::EnchantedPlayer",
        PlayerSelector::AttachedController => "PlayerSelector::AttachedController",
        PlayerSelector::SourceOwner => "PlayerSelector::SourceOwner",
        PlayerSelector::OwnerOf(_) => "PlayerSelector::OwnerOf",
        PlayerSelector::ControllerOf(_) => "PlayerSelector::ControllerOf",
        PlayerSelector::ControlsMost(_) => "PlayerSelector::ControlsMost",
        PlayerSelector::DamagedThisWay => "PlayerSelector::DamagedThisWay",
        PlayerSelector::ChosenPlayer => "PlayerSelector::ChosenPlayer",
        PlayerSelector::ResolvingController => "PlayerSelector::ResolvingController",
    }
}

fn player_selector_witnesses() -> Vec<PlayerSelector> {
    vec![
        PlayerSelector::You,
        PlayerSelector::EachOpponent,
        PlayerSelector::EachPlayer,
        PlayerSelector::TriggeringPlayer,
        PlayerSelector::TriggeringPlayersOpponents,
        PlayerSelector::TriggeringController,
        PlayerSelector::target(TargetSpec::player()),
        PlayerSelector::TargetClause(0),
        PlayerSelector::TargetController,
        PlayerSelector::TargetOrController,
        PlayerSelector::TargetOwner,
        PlayerSelector::OwnerOf(Box::new(ObjectSelector::ExiledWithSource)),
        PlayerSelector::ControllerOf(Box::new(ObjectSelector::Moved)),
        PlayerSelector::ControlsMost(Box::new(CardPredicate::creature())),
        PlayerSelector::Accepting,
        PlayerSelector::Declining,
        PlayerSelector::EnchantedPlayer,
        PlayerSelector::AttachedController,
        PlayerSelector::SourceOwner,
        PlayerSelector::DamagedThisWay,
        PlayerSelector::ChosenPlayer,
        PlayerSelector::ResolvingController,
    ]
}

/// Turn-scoped state. Per-player turn history reaches each player's row.
fn turn_fields(turn: &TurnState) -> Vec<(&'static str, Seen)> {
    let TurnState {
        player_controls: _,
        active_player: _,
        turn_number: _,
        turns_completed: _,
        phase_segments_completed: _,
        lands_played: _,
        casts,
        history,
        graveyard_arrivals: _,
        drawn_this_turn: _,
        entered_this_turn: _,
        entered_characteristics: _,
        died_this_turn: _,
        ability_uses_this_turn: _,
        attacks_this_turn: _,
        crewed_this_turn: _,
        saddled_this_turn: _,
        counters_put_this_turn: _,
        targeted_this_turn: _,
        damage_pairs: _,
        damage_dealt_this_turn: _,
        damage_received_this_turn: _,
        damage_controllers: _,
        combat_hit_sources: _,
        ability_resolutions_this_turn: _,
        extra_turns: _,
        extra_turns_begun: _,
        beginning: _,
        skipped_turn_actions: _,
        resume_with: _,
        additional_phases: _,
        upkeep_only_after: _,
        combat_followed_by_main: _,
        extra_main_resume: _,
        additional_upkeep_steps: _,
        additional_end_steps: _,
        in_additional_upkeep: _,
        combat_attackers: _,
        day_night: _,
        current_phase: _,
        current_step: _,
        step_initialized: _,
        turn_based_actions_complete: _,
        cleanup_priority: _,
        active_drew_this_step: _,
    } = turn;
    let managym::flow::turn::TurnCasts {
        this_turn: _,
        unidentified: _,
        cast_in_earlier_turn: _,
        names_cast: _,
        previous,
    } = casts.as_ref();
    if let Some(previous) = previous.as_deref() {
        let managym::flow::turn::CompletedTurn {
            active_player: _,
            casts: _,
            unidentified: _,
            history: _,
        } = previous;
    }
    let PlayerTurnHistory {
        attacked: _,
        attacked_player_or_planeswalker: _,
        permanents_sacrificed: _,
        land_entered: _,
        cards_drawn: _,
        bent: _,
        life_gains: _,
        mana_spent_casting: _,
        life_gained: _,
        creatures_died: _,
        nontoken_creatures_died: _,
        permanents_left: _,
        nonland_permanents_left: _,
        warped_this_turn: _,
        loyalty_abilities_activated: _,
        exhaust_abilities_activated: _,
        speed_trigger_fired: _,
        cards_discarded: _,
        cards_from_library_to_graveyard: _,
        scried: _,
        surveilled: _,
        proliferated: _,
        flipped_coin: _,
        plays_outside_hand: _,
        plays_from_exile: _,
        cards_left_graveyard: _,
        cards_put_into_exile: _,
        tokens_created: _,
        dilemmas_faced: _,
        permanents_returned_to_hand: _,
        creatures_left: _,
        creatures_exiled: _,
        foods_sacrificed: _,
        descended: _,
        face_down_permanents_entered: _,
        permanents_turned_face_up: _,
        artifacts_died: _,
        creature_cards_put_into_graveyard: _,
        crimes_committed: _,
        plus_one_counters_put_on_creatures: _,
        counters_put_on_creatures: _,
        searched_library: _,
        noncombat_damage_taken: _,
        combat_damage_taken: _,
        equip_abilities_activated: _,
        max_attack_batch_power: _,
        combat_phases: _,
        end_steps: _,
        postcombat_mains: _,
        life_lost: _,
        artifacts_sacrificed: _,
    } = history[0];
    vec![
        ("player_controls", Seen::Via("player control frame: controller, affected player, duration, active/pending, creation order")),
        ("drawn_this_turn", Seen::Via("recorded draw history on viewer-authorized hand cards")),
        ("attacks_this_turn", Seen::Via("exact attacking permanent")),
        ("active_player", Seen::Via("PlayerData.is_active")),
        (
            "turn_number",
            Seen::Via("TurnData.turn_number"),
        ),
        (
            "lands_played",
            Seen::Via("the land-play action is offered only while one remains"),
        ),
        (
            "day_night",
            Seen::Via("TurnData.day_night"),
        ),
        (
            "casts.this_turn",
            Seen::Via("PlayerData.spells_cast and PlayerData.spells_cast_from_hand"),
        ),
        ("casts.unidentified", Seen::Via("PlayerData.spells_cast")),
        ("history.exhaust_abilities_activated", Seen::Via("player turn state")),
        (
            "history.speed_trigger_fired",
            Seen::Transient("the engine queues the speed trigger itself; it is never offered as a choice"),
        ),
        ("history.equip_abilities_activated", Seen::Via("player turn state")),
        ("history.max_attack_batch_power", Seen::Via("player turn state")),
        ("history.combat_phases", Seen::Via("player turn state")),
        ("history.end_steps", Seen::Via("player turn state")),
        ("history.postcombat_mains", Seen::Via("player turn state")),
        ("history.flipped_coin", Seen::Via("player turn state")),
        ("history.plays_outside_hand", Seen::Via("player turn state")),
        ("history.plays_from_exile", Seen::Via("player turn state")),
        ("history.cards_left_graveyard", Seen::Via("PlayerData.turn_history")),
        ("history.cards_put_into_exile", Seen::Via("PlayerData.turn_history")),
        (
            "history.tokens_created",
            Seen::Via("player turn history and the optional replacement offer that reads it"),
        ),
        ("history.dilemmas_faced", Seen::Via("player turn history")),
        ("history.permanents_returned_to_hand", Seen::Via("player turn history")),
        ("history.creatures_left", Seen::Via("player turn history")),
        ("history.creatures_exiled", Seen::Via("player turn history")),
        ("history.artifacts_sacrificed", Seen::Via("player turn history")),
        ("history.foods_sacrificed", Seen::Via("player turn history")),
        ("history.descended", Seen::Via("player turn history")),
        ("history.artifacts_died", Seen::Via("player turn history")),
        (
            "history.creature_cards_put_into_graveyard",
            Seen::Via("player turn history"),
        ),
        ("history.crimes_committed", Seen::Via("player turn history")),
        (
            "history.face_down_permanents_entered",
            Seen::Via("player turn history"),
        ),
        (
            "history.permanents_turned_face_up",
            Seen::Via("player turn history"),
        ),
        ("casts.previous.casts", Seen::Via("PlayerData.spells_cast_last_turn")),
        ("casts.previous.unidentified", Seen::Via("PlayerData.spells_cast_last_turn")),
        ("casts.previous.active_player", Seen::Via("TurnData.last_turn_player_id")),
        (
            "history",
            Seen::Via("each player's history fields, listed next"),
        ),
        (
            "extra_turns",
            Seen::Via("PlayerData.extra_turns"),
        ),
        ("extra_turns_begun", Seen::Via("player history")),
        ("casts.cast_in_earlier_turn", Seen::Via("player history")),
        ("casts.names_cast", Seen::Via("player history")),
        (
            "skipped_turn_actions", Seen::Via("Public continuation frames, Academy schedule and PolicyInput source programs in skip order"),
        ),
        (
            "beginning",
            Seen::Via("the scheduled-turn continuation program until the turn starts, then its records and delayed triggers"),
        ),
        (
            "additional_phases",
            Seen::Via("PlayerData.additional_combats and additional_upkeep_steps, in order in PolicyInput"),
        ),
        (
            "upkeep_only_after",
            Seen::Via("PolicyInput.step_after_passes"),
        ),
        (
            "additional_end_steps",
            Seen::Via("PlayerData.additional_end_steps"),
        ),
        (
            "combat_attackers",
            Seen::Actions("attack offers omit creatures the additional combat excludes"),
        ),
        (
            "resume_with",
            Seen::Via("the player after the interrupted turn: the extra-turn fields and the active player"),
        ),
        (
            "history.life_gained", Seen::Via("player turn state"),
        ),
        (
            "history.creatures_died", Seen::Via("player turn state"),
        ),
        (
            "history.nontoken_creatures_died", Seen::Via("player turn state"),
        ),
        (
            "history.permanents_left", Seen::Via("player turn state"),
        ),
        (
            "history.nonland_permanents_left", Seen::Via("player turn state"),
        ),
        (
            "history.warped_this_turn", Seen::Via("player turn state"),
        ),
        (
            "history.loyalty_abilities_activated", Seen::Via("player turn state"),
        ),
        (
            "history.cards_discarded", Seen::Via("player turn state"),
        ),
        (
            "history.cards_from_library_to_graveyard", Seen::Via("player turn state"),
        ),
        (
            "history.scried", Seen::Via("player turn state"),
        ),
        (
            "history.surveilled", Seen::Via("player turn state"),
        ),
        (
            "history.searched_library", Seen::Via("player turn state"),
        ),
        (
            "history.noncombat_damage_taken", Seen::Via("player turn state"),
        ),
        (
            "history.combat_damage_taken", Seen::Via("player turn state"),
        ),
        (
            "casts.previous.history", Seen::Via("preceding turn's noncombat damage in player turn state"),
        ),
        (
            "history.mana_spent_casting",
            Seen::Via("mana_spent_casting fact on the player"),
        ),
        (
            "history.life_gains",
            Seen::Via("life_gains fact on the player"),
        ),
        (
            "history.cards_drawn",
            Seen::Via("PlayerData.turn_history.cards_drawn"),
        ),
        (
            "history.bent",
            Seen::Via("PlayerData.turn_history.bent"),
        ),
        (
            "history.life_lost",
            Seen::Via("PlayerData.turn_history.life_lost"),
        ),
        (
            "entered_this_turn",
            Seen::Via("permanent field entered_this_turn while the permanent is on the battlefield"),
        ),
        (
            "graveyard_arrivals",
            Seen::Via("CardData graveyard arrival and discard fields, and mayhem cast offers"),
        ),
        (
            "history.attacked",
            Seen::Via("PlayerData.turn_history.attacked"),
        ),
        (
            "history.attacked_player_or_planeswalker",
            Seen::Via("PlayerData.turn_history.attacked_player_or_planeswalker"),
        ),
        (
            "history.permanents_sacrificed",
            Seen::Via("PlayerData.turn_history.permanents_sacrificed"),
        ),
        (
            "history.land_entered",
            Seen::Via("PlayerData.turn_history.land_entered"),
        ),
        (
            "ability_triggers_this_turn",
            Seen::Via("used once-each-turn limits on permanent rows"),
        ),
        (
            "damage_pairs", Seen::Via("damage source and recipient relation"),
        ),
        (
            "damage_dealt_this_turn", Seen::Via("PlayerData.damage_dealt_this_turn"),
        ),
        (
            "damage_received_this_turn", Seen::Via("PermanentData.damage_received_this_turn"),
        ),
        (
            "damage_controllers",
            Seen::Via("damage source and recipient relation; the source's controller follows from its source row"),
        ),
        (
            "targeted_this_turn",
            Seen::Via("targeted_this_turn fact rows and PermanentData.targeted_this_turn/opponent_targeted_this_turn"),
        ),
        (
            "counters_put_this_turn",
            Seen::Via("counter_put_this_turn fact rows on the permanent and the put_lore_counter_on_source term of each play grant"),
        ),
        (
            "crewed_this_turn",
            Seen::Via("crewer and crewed Vehicle relation and PermanentData.crewers_this_turn"),
        ),
        (
            "saddled_this_turn",
            Seen::Via("saddled answer edges and PermanentData.saddled_mounts"),
        ),
        (
            "combat_hit_sources",
            Seen::Via("combat_damage_source facts on the damaged player's row"),
        ),
        (
            "ability_resolutions_this_turn",
            Seen::Via("ability_resolution facts on live sources and prior resolutions on stack rows"),
        ),
        ("current_phase", Seen::Via("TurnData.phase")),
        ("current_step", Seen::Via("TurnData.step")),
        ("step_initialized", Seen::Identity),
        ("turn_based_actions_complete", Seen::Identity),
        ("cleanup_priority", Seen::Identity),
        (
            "active_drew_this_step",
            Seen::Via("the draw step's turn-based draw precedes its priority: the step and the cards-drawn field"),
        ),
    ]
}

// One list drives both the exhaustive match and the witness coverage check.
macro_rules! effect_variants {
    ($($variant:ident $(as $serialized:ident)?),+ $(,)?) => {
        fn effect_token(effect: &Effect) -> &'static str {
            match effect {
                $(Effect::$variant { .. } => effect_variants!(@name $variant $($serialized)?),)+
            }
        }

        const EFFECT_TOKENS: &[&str] = &[$(effect_variants!(@name $variant $($serialized)?)),+];
    };
    // Tokens carry the serialized variant name.
    (@name $variant:ident) => {
        concat!("Effect::", stringify!($variant))
    };
    (@name $variant:ident $serialized:ident) => {
        concat!("Effect::", stringify!($serialized))
    };
}

effect_variants! {
    Cloak,
    Discover,
    CreateTokenCopy,
    ExileMeldPair,
    MeldExiled,
    Transform,
    SetDayNight,
    ControlPlayer,
    TakeExtraTurn,
    BecomeMonarch,
    ChangeSpeed,
    WinGame,
    LoseGame,
    EndTheTurn,
    AdditionalCombatPhase,
    AdditionalStep,
    Paradigm,
    PayLifeBid,
    Vote,
    EachPlayerChooses,
    NameAndExileFromTargetPlayer,
    ExileNamed,
    SearchAndExileNamed,
    OptionalManaPaymentX,
    MayExileTriggeringWithSource,
    ChooseExiledWithSource,
    HaveAbilitiesOf,
    ApplyContinuous,
    ShareAbilities,
    OptionalPayment,
    Sacrifice,
    DrainLife,
    ExchangeLifeTotals,
    SetLifeTotal,
    RevealTopCrossLoseLife,
    MillCards,
    SelectObjects as SelectCards,
    TargetClause,
    SelectTargetRequirement,
    Destroy,
    DiscardHand,
    Discard,
    Reveal,
    RevealUntil,
    ExileUntil,
    If,
    RepeatWhile,
    DealDamage,
    Counter,
    DrawCards,
    EachPlayerMay,
    ChooseValue,
    OpponentChoosesRevealed,
    LoseLife,
    CreateEmblem,
    MayCast,
    CreateToken,
    Amass,
    Endure,
    Investigate,
    GiveGift,
    Fabricate,
    Incubate,
    PutCounters,
    AddSpellEntryCounters,
    PutCountersFrom,
    MoveCounters,
    Train,
    Move,
    Prepare,
    Unprepare,
    LinkExiled,
    RingTemptsYou,
    Enlist,
    ChooseRingBearer,
    Harness,
    Solve,
    UnlockDoor,
    TurnFaceUp,
    Monstrosity,
    Suspect,
    Unsuspect,
    PhaseOut,
    Tap,
    Untap,
    Unattach,
    RemoveAllCounters,
    GainLife,
    Repeat,
    Sequence,
    OnNthResolutionThisTurn,
    Scry,
    ManifestDread,
    SeparatePiles,
    Proliferate,
    AddCounterOfEachKind,
    AddAnotherCounter,
    RememberChoice,
    FlipCoins,
    RollDie,
    Surveil,
    RevealLibraryTop,
    PutTopCardsInHand,
    OpenSealedPack,
    Conjure,
    Learn,
    May,
    ChooseOne,
    DiscardCards,
    CounterUnlessPays,
    Earthbend,
    AddMana,
    ForEachTarget,
    Simultaneously,
    Airbend,
    GrantPlay,
    BecomePlotted,
    ExileLinked,
    CumulativeUpkeep,
    ShuffleLibrary,
    NoteManaTypeSpent,
    ShuffleAndPlace,
    ShuffleIntoLibrary,
    ShuffleGraveyardIntoLibrary,
    OwnerPutsIntoLibrary,
    RevealHandDiscardChosen,
    LookAt,
    MayOnceEachTurn,
    WhenYouDo,
    Attach,
    DistributeCountersToTappedOpponentCreatures,
    CreateDelayedTrigger,
    ForPlayer,
    RestoreController,
    ForEachColor,
    BindColor,
    GainControl,
    ExchangeControl,
    CopyTriggeringObject,
    CopySpell,
    BecomeCopy,
    ChangeTarget,
    AddOneColorManaValue,
    AddManaCombination,
    AddManaPerColor,
    AddManaOfType,
    Fight,
    RemoveCounters,
    Remember,
    SetClassLevel,
    RecordSourceChoice,
    MayLookAtWhileExiled,
    Connive,
    Explore,
    ChooseDamageSource,
    VentureIntoTheDungeon,
    EnterRoom,
    ExileFaceDownPiles,
}

/// One value of every `Effect` variant.
fn effect_witnesses() -> Vec<Effect> {
    let creature = CardPredicate::creature;
    let target = || TargetSpec::creature();
    let value = || {
        ObjectSelector::each_you_control(
            CardPredicate::creature()
                .with(|fields| fields.with_counter = Some(CounterKind::PlusOnePlusOne)),
        )
        .count()
    };
    let draw = || vec![Effect::draw_cards(EffectValue::Fixed(1))];
    vec![
        Effect::Amass {
            subtype: "Goblin".into(),
            token: "token.goblin_army".into(),
            count: EffectValue::X,
        },
        Effect::CreateTokenCopy {
            count: 1.into(),
            of: ObjectSelector::target(TargetSpec::creature()),
            exceptions: vec![CopyException::Nonlegendary],
            tapped: false,
            tapped_and_attacking: false,
        },
        Effect::BecomeCopy {
            what: ObjectSelector::This,
            of: ObjectSelector::Triggering,
            exceptions: vec![],
            retain_ability: true,
            duration: None,
        },
        Effect::until_end_of_turn(ObjectSelector::This, Modification::pump(1, 1)),
        Effect::put_counters(ObjectSelector::This, CounterKind::PlusOnePlusOne, 1),
        Effect::PutCountersFrom {
            from: ObjectSelector::Triggering,
            on: ObjectSelector::This,
            kind: None,
        },
        Effect::MoveCounters {
            from: ObjectSelector::This,
            to: ObjectSelector::target(target()),
            kind: Some(CounterKind::PlusOnePlusOne),
            count: EffectValue::X,
        },
        Effect::AddSpellEntryCounters {
            spell: ObjectSelector::Triggering,
            kind: CounterKind::PlusOnePlusOne,
            amount: ObjectSelector::Triggering
                .property(ObjectProperty::ColorsSpent, Aggregate::Sum),
        },
        Effect::Train,
        Effect::ShareAbilities {
            among: ObjectSelector::each(ObjectClause::creature_you_control()),
            keywords: Keywords::of(&[Keyword::Flying, Keyword::Fear]),
            protection: true,
            landwalk: true,
            duration: EffectDuration::EndOfTurn,
        },
        Effect::may_sacrifice(CardPredicate::creature(), true),
        Effect::exile_linked(
            ObjectSelector::target(target()),
            LinkedExile::UntilSourceLeaves,
        ),
        Effect::tap(ObjectSelector::Attached),
        Effect::untap(ObjectSelector::This),
        Effect::unattach(ObjectSelector::This),
        Effect::Prepare {
            what: ObjectSelector::This,
        },
        Effect::Unprepare {
            what: ObjectSelector::Attached,
        },
        Effect::LinkExiled {
            what: ObjectSelector::Selected,
            to: ObjectSelector::Moved,
        },
        Effect::RingTemptsYou,
        Effect::Enlist,
        Effect::ChooseRingBearer {
            what: ObjectSelector::Selected,
        },
        Effect::Harness {
            what: ObjectSelector::This,
        },
        Effect::Solve {
            what: ObjectSelector::This,
        },
        Effect::UnlockDoor {
            what: ObjectSelector::This,
            mode: Default::default(),
        },
        Effect::TurnFaceUp {
            what: ObjectSelector::This,
        },
        Effect::Monstrosity {
            what: ObjectSelector::This,
            amount: 4.into(),
        },
        Effect::Suspect {
            what: ObjectSelector::This,
        },
        Effect::Unsuspect {
            what: ObjectSelector::This,
        },
        Effect::PhaseOut {
            what: ObjectSelector::This,
        },
        Effect::Connive {
            count: EffectValue::X,
            what: ObjectSelector::This,
        },
        Effect::Explore {
            what: ObjectSelector::This,
        },
        Effect::Endure {
            what: ObjectSelector::This,
            count: EffectValue::X,
            token: "token.spirit_x_w".into(),
        },
        Effect::Discover {
            value: EffectValue::Fixed(3),
        },
        Effect::Investigate {
            token: "token.clue".into(),
        },
        Effect::GiveGift {
            to: PlayerSelector::EachOpponent,
            gift: GiftKind::Card,
        },
        Effect::Incubate {
            count: EffectValue::X,
            token: "token.incubator".into(),
        },
        Effect::Fabricate {
            count: EffectValue::X,
            token: "token.servo_1_1_c".into(),
        },
        Effect::RemoveAllCounters {
            from: ObjectSelector::Attached,
            kind: Some(CounterKind::Bloodline),
        },
        Effect::RemoveCounters {
            from: ObjectSelector::target(target()),
            count: EffectValue::X,
            optional: true,
            chosen: None,
        },
        Effect::MayLookAtWhileExiled {
            what: ObjectSelector::Moved,
            viewer: managym::state::ability::ExileViewer::You,
            condition: None,
            until: Default::default(),
        },
        Effect::OptionalPayment {
            cost: Box::new(PaymentCost::waterbend(2)),
            repeat: false,
            max_times: None,
            if_paid: draw(),
            if_declined: vec![Effect::discard()],
        },
        Effect::mill(2),
        Effect::SelectObjects {
            may: false,
            distinct_names: false,
            distinct_powers: false,
            random: false,
            from: ObjectSelector::CardsThisWay,
            predicate: Box::new(creature()),
            max_total_mana_value: None,
            exact_mana_value: None,
            slots: Vec::new(),
            max_mana_value: None,
            min: 0,
            max: EffectValue::Fixed(2),
            effects: draw(),
            if_declined: draw(),
            slot_per_color: false,
        },
        Effect::SelectObjects {
            may: false,
            distinct_names: false,
            distinct_powers: true,
            random: false,
            from: ObjectSelector::CardsThisWay,
            predicate: Box::new(creature()),
            max_total_mana_value: None,
            exact_mana_value: None,
            slots: Vec::new(),
            max_mana_value: None,
            min: 0,
            max: EffectValue::Fixed(2),
            effects: draw(),
            if_declined: draw(),
            slot_per_color: false,
        },
        Effect::DrainLife { amount: value() },
        Effect::ExchangeLifeTotals {
            with: PlayerSelector::EachOpponent,
        },
        Effect::SetLifeTotal {
            who: PlayerSelector::You,
            amount: value(),
        },
        Effect::RevealTopCrossLoseLife {
            players: PlayerSelector::EachPlayer,
        },
        Effect::TargetClause {
            requirement: Box::new(TargetRequirement::one(target())),
            effects: draw(),
        },
        Effect::SelectTargetRequirement { index: 0 },
        Effect::destroy(ObjectSelector::target(target())),
        Effect::DiscardHand {
            who: PlayerSelector::EachOpponent,
        },
        Effect::Discard {
            who: PlayerSelector::target(TargetSpec::opponent()),
            count: 2.into(),
        },
        Effect::DiscardCards {
            what: ObjectSelector::Selected,
        },
        Effect::Reveal {
            what: ObjectSelector::Selected,
        },
        Effect::reveal_until_to(CardPredicate::creature(), ZoneType::Hand),
        Effect::ExileUntil {
            player: PlayerSelector::You,
            until: Box::new(ExileStop::Card(CardPredicate::creature())),
            max_mana_value: None,
            linked: false,
            effects: vec![],
        },
        Effect::If {
            condition: Box::new(Condition::YourTurn),
            then: draw(),
            otherwise: vec![],
        },
        Effect::deal_damage(value(), ObjectSelector::target(target())),
        Effect::Counter {
            what: ObjectSelector::target(TargetSpec::spell()),
            exile_if: Some(Box::new(CardPredicate::default())),
            to: None,
        },
        Effect::DrawCards {
            who: PlayerSelector::Accepting,
            count: value(),
        },
        Effect::EachPlayerMay { effects: draw() },
        Effect::ChooseValue {
            secret: false,
            random: false,
            kind: managym::state::card::ValueChoiceKind::CreatureType,
            effects: draw(),
        },
        Effect::OpponentChoosesRevealed {
            from: ObjectSelector::Selected,
            count: 1,
            effects: draw(),
        },
        Effect::LoseLife {
            player: PlayerSelector::TriggeringPlayer,
            amount: EffectValue::Fixed(2),
        },
        Effect::CreateEmblem {
            key: "emblem.vivien_reid".into(),
        },
        Effect::MayCast(Box::new(CastWindow {
            after_cast: vec![Effect::LoseLife {
                player: PlayerSelector::You,
                amount: EffectValue::Fixed(2),
            }],
            ..CastWindow::new(CastFrom::Objects(ObjectSelector::Moved))
        })),
        Effect::MayCast(Box::new(CastWindow {
            if_none_cast: vec![Effect::gain_life(1)],
            ..CastWindow::new(CastFrom::Objects(ObjectSelector::Moved))
        })),
        Effect::MayCast(Box::new(
            CastWindow {
                mana_value: Some(CastManaValue::Below(
                    ObjectSelector::each_you_control(CardPredicate::subtype("Mountain")).count(),
                )),
                ..CastWindow::new(CastFrom::UntilNonland)
            }
            .free(),
        )),
        Effect::MayCast(Box::new(CastWindow {
            any_number: true,
            ..CastWindow::new(CastFrom::EachLibraryTop).free()
        })),
        Effect::MayCast(Box::new(CastWindow {
            mana_value: Some(CastManaValue::TotalAtMost(6.into())),
            any_number: true,
            ..CastWindow::new(CastFrom::CopiesOf(ObjectSelector::Moved)).free()
        })),
        Effect::MayCast(Box::new(CastWindow::new(CastFrom::Cascade).free())),
        Effect::MayCast(Box::new(CastWindow {
            leave_stack: managym::state::permission::LeaveStack::ExileInsteadOfGraveyard,
            ..CastWindow::new(CastFrom::Graveyard)
        })),
        Effect::MayCast(Box::new(CastWindow {
            predicate: CardPredicate::card_type(CardType::Instant),
            ..CastWindow::new(CastFrom::Hand).free()
        })),
        Effect::MayCast(Box::new(CastWindow::new(CastFrom::LibraryTop).free())),
        Effect::MayCast(Box::new(CastWindow {
            predicate: CardPredicate::subtype("Ally"),
            ..CastWindow::new(CastFrom::ExiledWithSource { owner: Actor::You })
        })),
        Effect::create_tokens("token.clue", value()),
        Effect::gain_life(value()),
        Effect::Repeat {
            count: value(),
            effect: Box::new(Effect::CopyTriggeringObject),
        },
        Effect::Sequence { effects: draw() },
        Effect::RepeatWhile {
            effects: draw(),
            condition: Box::new(Condition::Moved),
            optional: false,
        },
        Effect::OnNthResolutionThisTurn {
            n: 2,
            effect: Box::new(Effect::draw_cards(EffectValue::Fixed(1))),
            otherwise: vec![],
        },
        Effect::scry(1),
        Effect::ManifestDread,
        Effect::SeparatePiles {
            look: 5,
            public: false,
            controller_splits: false,
            permanents_of: None,
        },
        Effect::ExileFaceDownPiles { per_pile: 3 },
        Effect::surveil(1),
        Effect::Proliferate,
        Effect::AddCounterOfEachKind {
            what: ObjectSelector::This,
        },
        Effect::AddAnotherCounter {
            what: ObjectSelector::This,
            kind: None,
        },
        Effect::RememberChoice {
            on: ObjectSelector::This,
        },
        Effect::FlipCoins { count: 1 },
        Effect::RollDie { sides: 20 },
        Effect::RevealLibraryTop,
        Effect::PutTopCardsInHand { count: 1 },
        Effect::OpenSealedPack,
        Effect::Conjure {
            cards: vec!["Black Lotus".into()],
            zone: managym::state::zone::ZoneType::Library,
        },
        Effect::Learn,
        Effect::VentureIntoTheDungeon,
        Effect::EnterRoom {
            dungeon: managym::state::dungeon::DungeonId::LostMineOfPhandelver,
            room: 0,
        },
        Effect::ChooseDamageSource {
            effects: vec![Effect::ApplyContinuous {
                affected: ObjectSelector::you(),
                modification: Modification::replacement(ReplacementEffect::ModifyDamage {
                    source: DamageSource::Selected,
                    recipient: DamageRecipient::This,
                    kind: DamageKind::Any,
                    transform: DamageTransform::PreventNext {
                        then: vec![Effect::Learn],
                    },
                }),
                duration: EffectDuration::EndOfTurn,
            }],
        },
        Effect::May { effects: draw() },
        Effect::ChooseOne {
            options: vec![draw(), vec![Effect::discard()]],
        },
        Effect::CounterUnlessPays {
            what: ObjectSelector::target(TargetSpec::spell()),
            x: None,
            cost: Box::new(PaymentCost::Mana(ManaCost::parse("{2}"))),
            exile_if: Some(Box::new(CardPredicate::default())),
            if_paid: draw(),
        },
        Effect::Earthbend {
            count: EffectValue::Fixed(1),
            what: ObjectSelector::target(TargetSpec::land_you_control()),
        },
        Effect::AddMana {
            mana: Mana::parse("R"),
            amount: EffectValue::ExcessDamage,
            until_end_of_combat: true,
        },
        Effect::ForEachTarget { effects: draw() },
        Effect::Simultaneously { effects: draw() },
        Effect::Airbend {
            what: ObjectSelector::Each(Box::new(managym_state::ability::EachSelector {
                except: Some(Except::Target),
                ..managym_state::ability::EachSelector::new(ObjectClause::creature())
            })),
        },
        Effect::BecomePlotted {
            what: ObjectSelector::Moved,
        },
        Effect::GrantPlay {
            what: ObjectSelector::Moved,
            until: PlayDuration::WhileInZone,
            terms: Box::new(PlayTerms {
                play_lands: true,
                spending: Some(ManaSpending::AnyColor),
                condition: Some(Condition::at_least(
                    ObjectSelector::each_you_control(CardPredicate::subtype("Wizard")).count(),
                    1,
                )),
                ..PlayTerms::default()
            }),
            to_owner: false,
            keyword: Some(managym::state::permission::PlayKeyword::Harmonize),
        },
        Effect::Remember {
            what: ObjectSelector::chosen(CardPredicate::creature()),
        },
        Effect::SetClassLevel(2),
        Effect::RecordSourceChoice {
            what: ObjectSelector::Selected,
        },
        Effect::ExileLinked {
            chooser: LinkedChooser::Owner,
            zone: ZoneType::Battlefield,
            predicate: Box::new(CardPredicate::card_type(CardType::Creature)),
            up_to: false,
            until: PlayDuration::WhileControllingSource,
            terms: Box::new(PlayTerms {
                own_turn_only: true,
                flash: true,
                spending: Some(managym::state::mana::ManaSpending::AnyType),
                ..PlayTerms::default()
            }),
            player: PlayerSelector::target(TargetSpec::opponent()),
        },
        Effect::CumulativeUpkeep {
            each: ManaCost::parse("{1}"),
        },
        Effect::ShuffleLibrary,
        Effect::NoteManaTypeSpent,
        Effect::shuffle_and_place(
            ObjectSelector::Selected,
            managym::state::ability::LibraryEnd::Top,
        ),
        Effect::ShuffleIntoLibrary {
            player: PlayerSelector::TargetClause(0),
            what: ObjectSelector::ClauseTarget(1),
            into_owners_libraries: false,
        },
        Effect::ShuffleGraveyardIntoLibrary,
        Effect::OwnerPutsIntoLibrary {
            if_top: Vec::new(),
            top: false,
            target: Some(Box::new(TargetSpec::permanent(
                CardPredicate::default().with(|fields| {
                    fields.card_types_any = vec![CardType::Creature, CardType::Enchantment]
                }),
            ))),
        },
        Effect::RevealHandDiscardChosen {
            player: PlayerSelector::target(TargetSpec::opponent()),
            predicate: Box::new(CardPredicate::default().with(|fields| {
                fields.none_of = vec![
                    CardPredicate::card_type(CardType::Land),
                    CardPredicate::card_type(CardType::Instant),
                    CardPredicate::card_type(CardType::Sorcery),
                ]
            })),
            optional: true,
        },
        Effect::LookAt {
            what: ObjectSelector::Selected,
        },
        Effect::MayOnceEachTurn { effects: draw() },
        Effect::WhenYouDo {
            per_created_token: Some("token.soldier".into()),
            intervening_if: Some(Box::new(Condition::Always)),
            x: None,
            program: draw().into(),
        },
        Effect::Fight {
            first: ObjectSelector::This,
            second: ObjectSelector::target(target()),
        },
        Effect::Attach {
            attachment: ObjectSelector::Remembered,
            what: ObjectSelector::target(TargetSpec::creature_you_control()),
            optional: false,
            to_player: None,
        },
        Effect::ExchangeControl {
            what: ObjectSelector::Targets,
        },
        Effect::DistributeCountersToTappedOpponentCreatures {
            kind: CounterKind::Stun,
            count: 3,
        },
        Effect::CreateDelayedTrigger {
            intervening_if: None,
            x: None,
            remember: None,
            event: DelayedEvent::Whenever(Box::new(TriggerCondition::dies(
                TriggerSubject::matching(Actor::AnyPlayer, CardPredicate::creature(), false),
            ))),
            frequency: DelayedFrequency::EachMatch,
            expiry: DelayedExpiry::ThisTurn,
            program: vec![Effect::gain_life(1)].into(),
        },
        Effect::ForPlayer {
            player: PlayerSelector::TargetController,
            effects: vec![Effect::discard()],
        },
        Effect::RestoreController(PlayerId(0)),
        Effect::ForEachColor {
            effects: vec![Effect::discard()],
        },
        Effect::BindColor {
            color: Some(Color::White),
            iterating: true,
        },
        Effect::Vote {
            candidates: ObjectSelector::each(ObjectClause::creature()),
            effects: vec![],
        },
        Effect::EachPlayerChooses {
            from: ObjectSelector::each(ObjectClause::creature()),
            own: true,
            starting_with_you: true,
            chooser: PlayerSelector::EachPlayer,
            by_you: true,
            per_chooser: false,
            min: 0.into(),
            max: Some(1.into()),
            max_total_power: Some(4),
            greatest: None,
            card_types: Box::default(),
            subtypes: None,
            effects: vec![Effect::Sacrifice {
                who: PlayerSelector::EachPlayer,
                what: ObjectSelector::Unselected,
                optional: false,
                exploit: false,
            }],
        },
        Effect::ExileMeldPair {
            partner: "Fang, Fearless l'Cie".into(),
        },
        Effect::MeldExiled {
            fronts: [
                "Vanille, Cheerful l'Cie".into(),
                "Fang, Fearless l'Cie".into(),
            ],
            result: "Ragnarok, Divine Deliverance".into(),
        },
        Effect::transform_this(),
        Effect::SetDayNight(DayNight::Night),
        Effect::ControlPlayer {
            player: PlayerSelector::target(TargetSpec::opponent()),
            duration: managym::state::ability::PlayerControlDuration::NextCombat,
            extra_turn_after: false,
        },
        Effect::take_extra_turn(),
        Effect::Cloak,
        Effect::Attach {
            attachment: ObjectSelector::This,
            what: ObjectSelector::This,
            optional: false,
            to_player: Some(PlayerSelector::TriggeringPlayer),
        },
        Effect::BecomeMonarch {
            player: PlayerSelector::You,
        },
        Effect::ChangeSpeed {
            player: PlayerSelector::You,
            delta: 1,
            floor: 1,
        },
        Effect::TakeExtraTurn {
            who: PlayerSelector::You,
            during: vec![Effect::LoseGame],
        },
        Effect::WinGame,
        Effect::LoseGame,
        Effect::EndTheTurn,
        Effect::AdditionalCombatPhase {
            attackers: Some(Box::new(CardPredicate::creature())),
            followed_by_main: false,
            after_main: true,
        },
        Effect::AdditionalStep {
            step: AdditionalStep::Upkeep,
            count: EffectValue::Fixed(1),
        },
        Effect::Paradigm,
        Effect::PayLifeBid {
            token: "token.black_rat".to_string(),
        },
        Effect::NameAndExileFromTargetPlayer {
            player: PlayerSelector::target(TargetSpec::opponent()),
            count: Some(4),
            filter: Default::default(),
            draw_for_hand_exiled: true,
        },
        Effect::SearchAndExileNamed {
            player: PlayerSelector::TargetController,
            named: ObjectSelector::target(TargetSpec::permanent(CardPredicate::card_type(
                CardType::Artifact,
            ))),
            any_number: true,
            draw_for_hand_exiled: true,
        },
        Effect::ExileNamed {
            name: "Gray Ogre".into(),
            player: PlayerSelector::target(TargetSpec::opponent()),
            count: Some(4),
            draw_for_hand_exiled: true,
        },
        Effect::OptionalManaPaymentX {
            min: 0,
            max: None,
            if_paid: vec![Effect::discard()],
        },
        Effect::MayExileTriggeringWithSource,
        Effect::ChooseExiledWithSource {
            predicate: Box::new(CardPredicate::creature()),
        },
        Effect::HaveAbilitiesOf {
            definition: managym::state::card::CardDefId(0),
        },
        Effect::GainControl {
            player: PlayerSelector::You,
            what: ObjectSelector::target(TargetSpec::creature()),
            duration: EffectDuration::EndOfTurn,
        },
        Effect::CopyTriggeringObject,
        Effect::CopySpell {
            what: ObjectSelector::Triggering,
            exceptions: Vec::new(),
            targets: managym::state::ability::CopyTargets::Each(
                ObjectSelector::each_other_you_control(CardPredicate::creature()),
            ),
        },
        Effect::ChangeTarget {
            may_keep: false,
            what: ObjectSelector::target(TargetSpec::spell_or_ability_with_single_target()),
        },
        Effect::AddOneColorManaValue {
            expiry: Default::default(),
            spend_effect: None,
            chosen_color: false,
            restriction: Some(ManaRestriction::only_predicates(
                [SpendPredicate::Spell(
                    CardPredicate::default().with_source(SourceRelation::ChosenSubtype),
                )]
                .into(),
            )),
            amount: ObjectSelector::each_you_control(CardPredicate::default()).property(
                ObjectProperty::Subtypes(SubtypeCategory::Creature),
                Aggregate::MostCommon,
            ),
        },
        Effect::AddManaCombination {
            amount: ObjectSelector::This
                .property(ObjectProperty::Power, Aggregate::Sum)
                .non_negative(),
            colors: [Color::Blue, Color::Red].into(),
            restriction: None,
        },
        Effect::AddManaCombination {
            amount: 2.into(),
            colors: Color::COLORS.into_iter().collect(),
            restriction: Some(managym::state::mana::ManaRestriction::OnlySpellsFrom(
                ZoneType::Exile,
            )),
        },
        Effect::AddManaPerColor {
            predicate: Box::new(creature()),
            of: None,
        },
        Effect::AddManaPerColor {
            predicate: Box::default(),
            of: Some(ManaTypeSource::ColorsOfExiledWithSource),
        },
        Effect::AddManaOfType {
            of: ManaTypeSource::ColorsAmong(Box::new(creature())),
        },
    ]
}

/// The token every triggered-ability condition contributes.
fn trigger_token(condition: &TriggerCondition) -> &'static str {
    match condition {
        TriggerCondition::AnyOf(_) => "TriggerCondition::AnyOf",
        TriggerCondition::WasCast { .. } => "TriggerCondition::WasCast",
        TriggerCondition::WasCreated { .. } => "TriggerCondition::WasCreated",
        TriggerCondition::Sacrificed { .. } => "TriggerCondition::Sacrificed",
        TriggerCondition::Exploits { .. } => "TriggerCondition::Exploits",
        TriggerCondition::Championed { .. } => "TriggerCondition::Championed",
        TriggerCondition::Trains { .. } => "TriggerCondition::Trains",
        TriggerCondition::OnceEachTurn { .. } => "TriggerCondition::OnceEachTurn",
        TriggerCondition::Once { .. } => "TriggerCondition::Once",
        TriggerCondition::Expend(_) => "TriggerCondition::Expend",
        TriggerCondition::YouCycleThis => "TriggerCondition::YouCycleThis",
        TriggerCondition::BecomesPlotted => "TriggerCondition::BecomesPlotted",
        TriggerCondition::YouCastThis => "TriggerCondition::YouCastThis",
        TriggerCondition::ChosenPlayerLoses => "TriggerCondition::ChosenPlayerLoses",
        TriggerCondition::State(_) => "TriggerCondition::State",
        TriggerCondition::SpellTargetsOnlyThis { .. } => "TriggerCondition::SpellTargetsOnlyThis",
        TriggerCondition::FromZone { .. } => "TriggerCondition::FromZone",
        TriggerCondition::EnteredOrCastFrom { .. } => "TriggerCondition::EnteredOrCastFrom",
        TriggerCondition::Prepared { .. } => "TriggerCondition::Prepared",
        TriggerCondition::EntersTheBattlefield { .. } => "TriggerCondition::EntersTheBattlefield",
        TriggerCondition::TurnedFaceUp { .. } => "TriggerCondition::TurnedFaceUp",
        TriggerCondition::BecomesAttached { .. } => "TriggerCondition::BecomesAttached",
        TriggerCondition::Transforms { .. } => "TriggerCondition::Transforms",
        TriggerCondition::ControlChanged { .. } => "TriggerCondition::ControlChanged",
        TriggerCondition::Dies { .. } => "TriggerCondition::Dies",
        TriggerCondition::Attacks { .. } => "TriggerCondition::Attacks",
        TriggerCondition::AttacksUnblocked { .. } => "TriggerCondition::AttacksUnblocked",
        TriggerCondition::CrewsOrSaddles { .. } => "TriggerCondition::CrewsOrSaddles",
        TriggerCondition::Blocks { .. } => "TriggerCondition::Blocks",
        TriggerCondition::BecomesBlocked { .. } => "TriggerCondition::BecomesBlocked",
        TriggerCondition::BecomesTapped { .. } => "TriggerCondition::BecomesTapped",
        TriggerCondition::BecomesClassLevel(_) => "TriggerCondition::BecomesClassLevel",
        TriggerCondition::BecomesMonstrous { .. } => "TriggerCondition::BecomesMonstrous",
        TriggerCondition::BecomesSaddled { .. } => "TriggerCondition::BecomesSaddled",
        TriggerCondition::Enlists { .. } => "TriggerCondition::Enlists",
        TriggerCondition::Explores { .. } => "TriggerCondition::Explores",
        TriggerCondition::ScryToBottom { .. } => "TriggerCondition::ScryToBottom",
        TriggerCondition::BecomesUntapped { .. } => "TriggerCondition::BecomesUntapped",
        TriggerCondition::TappedForMana { .. } => "TriggerCondition::TappedForMana",
        TriggerCondition::BecomesTargeted { .. } => "TriggerCondition::BecomesTargeted",
        TriggerCondition::LeavesTheBattlefield { .. } => "TriggerCondition::LeavesTheBattlefield",
        TriggerCondition::While { .. } => "TriggerCondition::While",
        TriggerCondition::InGraveyard { .. } => "TriggerCondition::InGraveyard",
        TriggerCondition::YourAttackingCreatureTriggers => {
            "TriggerCondition::YourAttackingCreatureTriggers"
        }
        TriggerCondition::NthCounter { .. } => "TriggerCondition::NthCounter",
        TriggerCondition::LastCounterRemoved { .. } => "TriggerCondition::LastCounterRemoved",
        TriggerCondition::Chapter { .. } => "TriggerCondition::Chapter",
        TriggerCondition::Casts { .. } => "TriggerCondition::Casts",
        TriggerCondition::Draws { .. } => "TriggerCondition::Draws",
        TriggerCondition::CopiesSpell { .. } => "TriggerCondition::CopiesSpell",
        TriggerCondition::ActivatesAbility { .. } => "TriggerCondition::ActivatesAbility",
        TriggerCondition::ActivatesLoyaltyAbility { .. } => {
            "TriggerCondition::ActivatesLoyaltyAbility"
        }
        TriggerCondition::CommitsCrime { .. } => "TriggerCondition::CommitsCrime",
        TriggerCondition::GainsLife { .. } => "TriggerCondition::GainsLife",
        TriggerCondition::LosesLife { .. } => "TriggerCondition::LosesLife",
        TriggerCondition::PutsCountersOn { .. } => "TriggerCondition::PutsCountersOn",
        TriggerCondition::BeginningOf { .. } => "TriggerCondition::BeginningOf",
        TriggerCondition::Performs { .. } => "TriggerCondition::Performs",
        TriggerCondition::Discards { .. } => "TriggerCondition::Discards",
        TriggerCondition::PutIntoGraveyard { .. } => "TriggerCondition::PutIntoGraveyard",
        TriggerCondition::LeavesGraveyard { .. } => "TriggerCondition::LeavesGraveyard",
        TriggerCondition::PutIntoExile { .. } => "TriggerCondition::PutIntoExile",
        TriggerCondition::PutIntoLibrary => "TriggerCondition::PutIntoLibrary",
        TriggerCondition::DealsCombatDamage { .. } => "TriggerCondition::DealsCombatDamage",
        TriggerCondition::DealsDamage { .. } => "TriggerCondition::DealsDamage",
        TriggerCondition::IsDealtDamage { .. } => "TriggerCondition::IsDealtDamage",
        TriggerCondition::PlaysExiledWithThis { .. } => "TriggerCondition::PlaysExiledWithThis",
        TriggerCondition::PlaysLand { .. } => "TriggerCondition::PlaysLand",
        TriggerCondition::UnlocksDoor { .. } => "TriggerCondition::UnlocksDoor",
        TriggerCondition::FullyUnlocksRoom { .. } => "TriggerCondition::FullyUnlocksRoom",
    }
}

fn trigger_witnesses() -> Vec<TriggerCondition> {
    let this = || TriggerSubject::This;
    let enters = || {
        Box::new(TriggerCondition::EntersTheBattlefield {
            subject: this(),
            per: managym_state::ability::Per::Object,
        })
    };
    vec![
        TriggerCondition::AnyOf(vec![
            TriggerCondition::EntersTheBattlefield {
                subject: this(),
                per: managym_state::ability::Per::Object,
            },
            TriggerCondition::dies(this()),
        ]),
        TriggerCondition::YouCycleThis,
        TriggerCondition::BecomesPlotted,
        TriggerCondition::TurnedFaceUp {
            subject: this(),
            by: Default::default(),
        },
        TriggerCondition::BecomesAttached {
            subject: this(),
            host_whose: Default::default(),
            host: Default::default(),
            host_mana_value_at_most_attachment: false,
        },
        TriggerCondition::Transforms {
            subject: this(),
            into: Some(
                CardPredicate::default()
                    .with(|fields| fields.named = Some("Huntmaster of the Fells".into())),
            ),
            or_enters: true,
        },
        TriggerCondition::ControlChanged {
            subject: TriggerSubject::Remembered,
            from: Actor::You,
            to: Actor::AnyPlayer,
        },
        TriggerCondition::crews_or_saddles(this()),
        TriggerCondition::Blocks {
            subject: this(),
            attacker: None,
        },
        TriggerCondition::Blocks {
            subject: this(),
            attacker: Some(CardPredicate::default()),
        },
        TriggerCondition::BecomesBlocked {
            subject: this(),
            by: None,
        },
        TriggerCondition::BecomesBlocked {
            subject: this(),
            by: Some(
                CardPredicate::default().with(|fields| fields.colors_any = vec![Color::White]),
            ),
        },
        TriggerCondition::WasCast {
            condition: enters(),
        },
        TriggerCondition::WasCreated {
            condition: enters(),
        },
        TriggerCondition::Casts {
            owner: Default::default(),
            who: Actor::Opponent,
            predicate: CardPredicate::creature(),
            nth: Some(2),
            min_nth: Some(2),
            targets: SpellTargetFilter::Any,
            cast_from: None,
            cast_outside_hand: false,
            card_only: true,
            not_owned_by_caster: false,
            modal: false,
        },
        TriggerCondition::Casts {
            owner: Default::default(),
            who: Actor::You,
            predicate: CardPredicate::default(),
            nth: None,
            min_nth: None,
            targets: SpellTargetFilter::Matches {
                quantifier: SpellTargetQuantifier::Any,
                player: None,
                permanent: Some(TriggerSubject::This),
            },
            cast_from: None,
            cast_outside_hand: false,
            card_only: false,
            not_owned_by_caster: false,
            modal: false,
        },
        TriggerCondition::GainsLife {
            who: Actor::You,
            nth: Some(1),
            player_condition: None,
        },
        TriggerCondition::LosesLife {
            who: Actor::Opponent,
        },
        TriggerCondition::PutsCountersOn {
            who: Actor::You,
            kind: Some(CounterKind::PlusOnePlusOne),
            subject: TriggerSubject::This,
            per: managym_state::ability::Per::Object,
            players: false,
            first_this_turn: false,
        },
        TriggerCondition::ActivatesAbility {
            who: Actor::You,
            source: CardPredicate::creature(),
            exhaust_only: true,
            nonmana_only: false,
            targets: SpellTargetFilter::Any,
            any_zone: false,
        },
        TriggerCondition::Dies {
            subject: TriggerSubject::another(CardPredicate::creature()),
            per: Per::Batch,
        },
        TriggerCondition::Draws {
            except_first_in_draw_step: false,
            who: Actor::AnyPlayer,
            nth: None,
            player_condition: None,
        },
        TriggerCondition::Draws {
            except_first_in_draw_step: true,
            who: Actor::AnyPlayer,
            nth: None,
            player_condition: None,
        },
        TriggerCondition::ActivatesLoyaltyAbility {
            who: Actor::You,
            min_counters_removed: 2,
        },
        TriggerCondition::CommitsCrime { who: Actor::You },
        TriggerCondition::beginning_of(TurnStep::Upkeep, Actor::You),
        TriggerCondition::Performs {
            who: Actor::Opponent,
            any_of: vec![KeywordAction::Search],
        },
        TriggerCondition::Discards {
            who: Actor::AnyPlayer,
            per: Per::Batch,
            card: TriggerSubject::any(CardPredicate::default()),
        },
        TriggerCondition::Discards {
            who: Actor::You,
            per: Per::Object,
            card: TriggerSubject::This,
        },
        TriggerCondition::PutIntoGraveyard {
            whose: Actor::Opponent,
            predicate: CardPredicate::default(),
            except_from: Some(ZoneType::Battlefield),
            per: managym_state::ability::Per::Object,
        },
        TriggerCondition::LeavesGraveyard {
            whose: Actor::You,
            predicate: CardPredicate::creature(),
            per: Per::Object,
        },
        TriggerCondition::PutIntoExile {
            from: managym::state::zone::ZoneSet::of(&[ZoneType::Graveyard, ZoneType::Battlefield]),
            whose: Actor::AnyPlayer,
            predicate: CardPredicate::creature(),
            include_tokens: true,
            controlled_on_battlefield: true,
        },
        TriggerCondition::PutIntoLibrary,
        TriggerCondition::DealsCombatDamage {
            subject: TriggerSubject::any(CardPredicate::creature()),
            to: Some(Actor::You),
            per: Per::Batch,
        },
        TriggerCondition::DealsDamage {
            kind: DamageKind::Noncombat,
            source: TriggerSubject::you_control(CardPredicate::default()),
            to: DamageRecipientFilter::Player(Actor::Opponent),
            per: managym_state::ability::Per::Object,
            min_amount: None,
            max_amount: None,
            equal_to_recipient_toughness: false,
        },
        TriggerCondition::DealsDamage {
            kind: DamageKind::Combat,
            source: TriggerSubject::you_control(CardPredicate::creature()),
            to: DamageRecipientFilter::Any,
            per: managym_state::ability::Per::Object,
            min_amount: None,
            max_amount: None,
            equal_to_recipient_toughness: false,
        },
        TriggerCondition::DealsDamage {
            kind: DamageKind::Combat,
            source: TriggerSubject::any(CardPredicate::creature()),
            to: DamageRecipientFilter::EnchantedPlayer,
            per: managym_state::ability::Per::Object,
            min_amount: None,
            max_amount: None,
            equal_to_recipient_toughness: false,
        },
        TriggerCondition::DealsDamage {
            kind: DamageKind::Any,
            source: this(),
            to: DamageRecipientFilter::Permanent(Box::new(TriggerSubject::any(
                CardPredicate::subtype("Vampire"),
            ))),
            per: managym_state::ability::Per::Object,
            min_amount: Some(4),
            max_amount: None,
            equal_to_recipient_toughness: false,
        },
        TriggerCondition::DealsDamage {
            kind: DamageKind::Noncombat,
            source: TriggerSubject::you_control(CardPredicate::creature()),
            to: DamageRecipientFilter::OnlyTargetPermanent(Box::new(TriggerSubject::any(
                CardPredicate::creature(),
            ))),
            per: managym_state::ability::Per::Object,
            min_amount: None,
            max_amount: None,
            equal_to_recipient_toughness: true,
        },
        TriggerCondition::PlaysExiledWithThis { who: Actor::You },
        TriggerCondition::plays_land(
            Actor::AnyPlayer,
            CardPredicate::default()
                .with_source(SourceRelation::SharesCardTypeWithExiledWithSource),
        ),
        TriggerCondition::plays_land(Actor::You, CardPredicate::default())
            .from_zone(ZoneType::Exile),
        TriggerCondition::plays_land(Actor::You, CardPredicate::default()).from_outside_hand(),
        TriggerCondition::IsDealtDamage {
            subject: TriggerSubject::This,
            kind: DamageKind::Any,
            min_amount: None,
            excess_only: false,
            per: Per::Object,
        },
        TriggerCondition::IsDealtDamage {
            subject: TriggerSubject::you_control(CardPredicate::permanent()),
            kind: DamageKind::Combat,
            min_amount: Some(3),
            excess_only: false,
            per: Per::Object,
        },
        TriggerCondition::Sacrificed {
            subject: TriggerSubject::another_you_control(CardPredicate::creature()),
            per: Per::Object,
        },
        TriggerCondition::Exploits {
            subject: TriggerSubject::you_control(CardPredicate::creature()),
            sacrificed: CardPredicate::nontoken(),
        },
        TriggerCondition::Championed {
            subject: this(),
            exiled: CardPredicate::subtype("Faerie"),
        },
        TriggerCondition::Trains { subject: this() },
        TriggerCondition::OnceEachTurn {
            max: 1,
            condition: enters(),
        },
        TriggerCondition::Once {
            condition: enters(),
        },
        TriggerCondition::EntersTheBattlefield {
            subject: this(),
            per: managym_state::ability::Per::Object,
        },
        TriggerCondition::dies(this()),
        TriggerCondition::attacks(this(), Per::Object),
        TriggerCondition::AttacksUnblocked {
            subject: this(),
            per: Per::Object,
            attacked: Actor::AnyPlayer,
            attacked_kind: Default::default(),
        },
        TriggerCondition::Blocks {
            subject: TriggerSubject::matching(
                Actor::Opponent,
                CardPredicate::creature().with(|fields| fields.max_toughness = Some(1)),
                false,
            ),
            attacker: None,
        },
        TriggerCondition::BecomesTapped {
            subject: this(),
            toward: None,
            per: managym_state::ability::Per::Object,
            first_this_turn: false,
            by: Actor::AnyPlayer,
        },
        TriggerCondition::BecomesTapped {
            subject: this(),
            toward: None,
            per: managym_state::ability::Per::Object,
            first_this_turn: false,
            by: Actor::You,
        },
        TriggerCondition::BecomesUntapped {
            subject: TriggerSubject::Attached,
            per: managym_state::ability::Per::Object,
        },
        TriggerCondition::BecomesClassLevel(2),
        TriggerCondition::BecomesMonstrous {
            subject: TriggerSubject::This,
        },
        TriggerCondition::BecomesSaddled {
            subject: TriggerSubject::This,
        },
        TriggerCondition::Enlists {
            subject: TriggerSubject::This,
        },
        TriggerCondition::Explores {
            subject: TriggerSubject::This,
            revealed: Some(CardPredicate::land()),
        },
        TriggerCondition::ScryToBottom { who: Actor::You },
        TriggerCondition::TappedForMana { subject: this() },
        TriggerCondition::UnlocksDoor {
            door: managym_state::permanent::RoomDoor::Left,
        },
        TriggerCondition::FullyUnlocksRoom { who: Actor::You },
        TriggerCondition::BecomesTargeted {
            subject: this(),
            by: Actor::You,
            spell: Some(CardPredicate::subtype("Aura")),
            players: None,
            abilities_only: false,
            spells: true,
            first_this_turn: false,
        },
        TriggerCondition::BecomesTargeted {
            subject: this(),
            by: Actor::You,
            spell: None,
            players: None,
            abilities_only: false,
            spells: false,
            first_this_turn: true,
        },
        TriggerCondition::PutsCountersOn {
            who: Actor::You,
            kind: None,
            subject: TriggerSubject::you_control(CardPredicate::creature()),
            per: managym_state::ability::Per::Object,
            players: false,
            first_this_turn: false,
        },
        TriggerCondition::LeavesTheBattlefield {
            subject: TriggerSubject::This,
            to: None,
            except_to: None,
            per: managym::state::ability::Per::Object,
            while_activating_craft: false,
        },
        TriggerCondition::While {
            holds: Condition::YourTurn,
            condition: enters(),
        },
        TriggerCondition::SpellTargetsOnlyThis {
            predicate: CardPredicate::creature(),
        },
        TriggerCondition::FromZone {
            zone: ZoneType::Exile,
            owner: Actor::AnyPlayer,
            condition: enters(),
        },
        TriggerCondition::EnteredOrCastFrom {
            zone: ZoneType::Graveyard,
            condition: enters(),
        },
        TriggerCondition::Prepared {
            condition: Box::new(TriggerCondition::casts(
                Actor::You,
                CardPredicate::default(),
            )),
        },
        TriggerCondition::InGraveyard {
            condition: Box::new(TriggerCondition::Draws {
                except_first_in_draw_step: false,
                who: Actor::You,
                nth: Some(2),
                player_condition: None,
            }),
        },
        TriggerCondition::YourAttackingCreatureTriggers,
        TriggerCondition::NthCounter {
            kind: CounterKind::Plan,
            nth: 7,
        },
        TriggerCondition::LastCounterRemoved {
            subject: TriggerSubject::This,
            kind: CounterKind::Time,
        },
        TriggerCondition::Chapter { chapter: 2 },
        TriggerCondition::YouCastThis,
        TriggerCondition::ChosenPlayerLoses,
        TriggerCondition::Expend(4),
        TriggerCondition::State(Condition::at_least(
            ObjectSelector::This
                .property(ObjectProperty::Counters(CounterKind::Page), Aggregate::Sum),
            4,
        )),
    ]
}

/// The token every `Condition` variant contributes. No wildcard.
fn condition_token(condition: &Condition) -> &'static str {
    match condition {
        Condition::YourTurn => "Condition::YourTurn",
        Condition::HasEnduringStory => "Condition::HasEnduringStory",
        Condition::HasCitysBlessing => "Condition::HasCitysBlessing",
        Condition::Monarch { .. } => "Condition::Monarch",
        Condition::HasMaxSpeed => "Condition::HasMaxSpeed",
        Condition::CompletedDungeon => "Condition::CompletedDungeon",
        Condition::DayNight(_) => "Condition::DayNight",
        Condition::DuringCombat => "Condition::DuringCombat",
        Condition::BeforeCombatDamage => "Condition::BeforeCombatDamage",
        Condition::DuringMainPhase => "Condition::DuringMainPhase",
        Condition::DuringEndStep => "Condition::DuringEndStep",
        Condition::DuringUntapStep => "Condition::DuringUntapStep",
        Condition::FirstOfTurn(_) => "Condition::FirstOfTurn",
        Condition::Always => "Condition::Always",
        Condition::AnyGraveyardAtLeast { .. } => "Condition::AnyGraveyardAtLeast",
        Condition::ControlsDistinctNamesAtLeast { .. } => "Condition::ControlsDistinctNamesAtLeast",
        Condition::UnspentManaAtLeast { .. } => "Condition::UnspentManaAtLeast",
        Condition::SourceDamagedCreatureThisTurn => "Condition::SourceDamagedCreatureThisTurn",
        Condition::AttackedThisCombat { .. } => "Condition::AttackedThisCombat",
        Condition::AttackingYou(_) => "Condition::AttackingYou",
        Condition::BentAllFourThisTurn => "Condition::BentAllFourThisTurn",
        Condition::PermanentLeftThisTurn { .. } => "Condition::PermanentLeftThisTurn",
        Condition::WarpedThisTurn { .. } => "Condition::WarpedThisTurn",
        Condition::CastThisTurn { .. } => "Condition::CastThisTurn",
        Condition::CastAnotherThisTurn(_) => "Condition::CastAnotherThisTurn",
        Condition::FirstSpellOfGame => "Condition::FirstSpellOfGame",
        Condition::CastAnotherNamedThisGame { .. } => "Condition::CastAnotherNamedThisGame",
        Condition::AllOf(_) => "Condition::AllOf",
        Condition::Compare { .. } => "Condition::Compare",
        Condition::IsPrime(_) => "Condition::IsPrime",
        Condition::PerformedThisTurn { .. } => "Condition::PerformedThisTurn",
        Condition::SourceDealtCombatDamage => "Condition::SourceDealtCombatDamage",
        Condition::SourceDealtDamage => "Condition::SourceDealtDamage",
        Condition::DealtCombatDamageBy { .. } => "Condition::DealtCombatDamageBy",
        Condition::AnyOf(_) => "Condition::AnyOf",
        Condition::CastFrom { .. } => "Condition::CastFrom",
        Condition::Not(_) => "Condition::Not",
        Condition::AsCast(_) => "Condition::AsCast",
        Condition::Kicked => "Condition::Kicked",
        Condition::AdditionalCostPaid(_) => "Condition::AdditionalCostPaid",
        Condition::GiftPromised => "Condition::GiftPromised",
        Condition::OffspringPaid => "Condition::OffspringPaid",
        Condition::PaidToward(_) => "Condition::PaidToward",
        Condition::CastWithKeyword(_) => "Condition::CastWithKeyword",
        Condition::AllTargetsLegal => "Condition::AllTargetsLegal",
        Condition::TargetMatches { .. } => "Condition::TargetMatches",
        Condition::OwnsMeldPair { .. } => "Condition::OwnsMeldPair",
        Condition::SourceMatches(_) => "Condition::SourceMatches",
        Condition::SourceUnprepared => "Condition::SourceUnprepared",
        Condition::SourceHarnessed => "Condition::SourceHarnessed",
        Condition::SourceTapped => "Condition::SourceTapped",
        Condition::SourceAttackingAlone => "Condition::SourceAttackingAlone",
        Condition::SourceAttacking => "Condition::SourceAttacking",
        Condition::SourceAttackedThisCombat => "Condition::SourceAttackedThisCombat",
        Condition::SourceSaddled => "Condition::SourceSaddled",
        Condition::TargetCardExiled(_) => "Condition::TargetCardExiled",
        Condition::TriggeringHadCounters => "Condition::TriggeringHadCounters",
        Condition::TriggeringMatches(_) => "Condition::TriggeringMatches",
        Condition::CardsThisWayMatch(_) => "Condition::CardsThisWayMatch",
        Condition::MovedMatching { .. } => "Condition::MovedMatching",
        Condition::ObjectsShareColor { .. } => "Condition::ObjectsShareColor",
        Condition::ObjectsShareName { .. } => "Condition::ObjectsShareName",
        Condition::ObjectsShareCardType { .. } => "Condition::ObjectsShareCardType",
        Condition::AttachedTo { .. } => "Condition::AttachedTo",
        Condition::TriggeringSpellMatches(_) => "Condition::TriggeringSpellMatches",
        Condition::SpellManaFrom(_) => "Condition::SpellManaFrom",
        Condition::TriggeringSpellManaFrom(_) => "Condition::TriggeringSpellManaFrom",
        Condition::Moved => "Condition::Moved",
        Condition::Suspected => "Condition::Suspected",
        Condition::WonFlip => "Condition::WonFlip",
        Condition::CountersPut => "Condition::CountersPut",
        Condition::PutCounterOnSourceThisTurn { .. } => "Condition::PutCounterOnSourceThisTurn",
        Condition::SourceClassLevel(_) => "Condition::SourceClassLevel",
        Condition::SourceClassLevelAtLeast(_) => "Condition::SourceClassLevelAtLeast",
        Condition::SourceChosenAnchorWord(_) => "Condition::SourceChosenAnchorWord",
        Condition::SourceSuspended => "Condition::SourceSuspended",
        Condition::SourceOnBattlefield => "Condition::SourceOnBattlefield",
        Condition::RememberedAttackersAtYou(_) => "Condition::RememberedAttackersAtYou",
    }
}

/// One value of every `Condition` variant.
fn condition_witnesses() -> Vec<Condition> {
    vec![
        Condition::YourTurn,
        Condition::HasEnduringStory,
        Condition::HasCitysBlessing,
        Condition::Monarch {
            who: PlayerSelector::You,
        },
        Condition::HasMaxSpeed,
        Condition::CompletedDungeon,
        Condition::DayNight(DayNight::Day),
        Condition::DuringCombat,
        Condition::BeforeCombatDamage,
        Condition::DuringMainPhase,
        Condition::DuringEndStep,
        Condition::DuringUntapStep,
        Condition::FirstOfTurn(TurnOccurrence::EndStep),
        Condition::Always,
        Condition::AnyGraveyardAtLeast { count: 20 },
        Condition::ControlsDistinctNamesAtLeast {
            count: 1,
            predicate: CardPredicate::creature(),
            split_names: false,
        },
        Condition::UnspentManaAtLeast { count: 3 },
        Condition::SourceDamagedCreatureThisTurn,
        Condition::AttackedThisCombat {
            count: 3,
            predicate: CardPredicate::creature(),
        },
        Condition::AttackingYou(CardPredicate::creature()),
        Condition::PermanentLeftThisTurn {
            who: Actor::You,
            nonland: false,
        },
        Condition::WarpedThisTurn {
            who: Actor::AnyPlayer,
        },
        Condition::CastThisTurn {
            who: Actor::You,
            spell: CardPredicate::instant_or_sorcery(),
            from_hand: true,
        },
        Condition::CastAnotherThisTurn(CardPredicate::default()),
        Condition::FirstSpellOfGame,
        Condition::CastAnotherNamedThisGame {
            named: "Approach of the Second Sun".into(),
        },
        Condition::BentAllFourThisTurn,
        Condition::AllOf(vec![Condition::YourTurn]),
        Condition::AsCast(Box::new(Condition::YourTurn)),
        Condition::Compare {
            left: Box::new(EffectValue::player(
                PlayerSelector::You,
                PlayerQuantity::LifeTotal,
            )),
            op: managym::state::ability::CompareOp::Ge,
            right: Box::new(1.into()),
        },
        Condition::IsPrime(Box::new(3.into())),
        Condition::PerformedThisTurn {
            who: Actor::You,
            any_of: vec![KeywordAction::Scry, KeywordAction::Surveil],
        },
        Condition::SourceDealtCombatDamage,
        Condition::SourceDealtDamage,
        Condition::PutCounterOnSourceThisTurn { kind: None },
        Condition::SourceClassLevel(2),
        Condition::SourceClassLevelAtLeast(2),
        Condition::DealtCombatDamageBy {
            who: Actor::Opponent,
            source: CardPredicate::creature(),
        },
        Condition::AnyOf(vec![Condition::YourTurn]),
        Condition::CastFrom {
            zone: Some(ZoneType::Hand),
            owner: Some(Actor::You),
        },
        Condition::not(Condition::YourTurn),
        Condition::Kicked,
        Condition::AdditionalCostPaid(AdditionalCostKind::CollectEvidence),
        Condition::GiftPromised,
        Condition::OffspringPaid,
        Condition::PaidToward(managym::state::payment::Toward::Alternative),
        Condition::CastWithKeyword(managym::state::permission::PlayKeyword::Mayhem),
        Condition::AllTargetsLegal,
        Condition::target_matches(CardPredicate::creature()),
        Condition::SourceHarnessed,
        Condition::OwnsMeldPair {
            partner: "Fang, Fearless l'Cie".into(),
        },
        Condition::SourceUnprepared,
        Condition::SourceTapped,
        Condition::SourceAttackingAlone,
        Condition::SourceAttacking,
        Condition::SourceAttackedThisCombat,
        Condition::SourceSaddled,
        Condition::SourceMatches(
            CardPredicate::subtype("Scout").with(|fields| fields.modified = true),
        ),
        Condition::TargetCardExiled(CardPredicate::creature()),
        Condition::TriggeringHadCounters,
        Condition::TriggeringMatches(
            CardPredicate::default().with(|fields| fields.attacking = true),
        ),
        Condition::CardsThisWayMatch(CardPredicate::creature()),
        Condition::MovedMatching {
            whose: Default::default(),
            another: true,
            predicate: CardPredicate::creature(),
        },
        Condition::ObjectsShareColor {
            of: Box::new(ObjectSelector::CardsThisWay),
        },
        Condition::ObjectsShareName {
            of: Box::new(ObjectSelector::CardsThisWay),
        },
        Condition::ObjectsShareCardType {
            of: Box::new(ObjectSelector::CardsThisWay),
            any_pair: true,
        },
        Condition::TriggeringSpellMatches(CardPredicate::subtype("Lesson")),
        Condition::SpellManaFrom(CardPredicate::subtype("Treasure")),
        Condition::TriggeringSpellManaFrom(CardPredicate::subtype("Treasure")),
        Condition::AttachedTo {
            attachment: Box::new(ObjectSelector::This),
            host: Whose::controlled_by(Actor::You),
            predicate: CardPredicate::creature(),
        },
        Condition::Moved,
        Condition::WonFlip,
        Condition::CountersPut,
        Condition::SourceChosenAnchorWord("Abzan".into()),
        Condition::SourceOnBattlefield,
        Condition::SourceSuspended,
        Condition::RememberedAttackersAtYou(2),
    ]
}

/// One static ability or additional cost: its learning token, where its
/// effect is seen beyond that token, and the real card whose directed test in
/// `tests/cards/<file>.rs` runs it.
struct Witnessed {
    token: &'static str,
    seen: Seen,
    card: &'static str,
    file: &'static str,
    test: &'static str,
}

const fn witnessed(
    token: &'static str,
    seen: Seen,
    card: &'static str,
    file: &'static str,
    test: &'static str,
) -> Witnessed {
    Witnessed {
        token,
        seen,
        card,
        file,
        test,
    }
}

/// No wildcard: a new `StaticAbility` must be named here.
fn static_seen(ability: &StaticAbility) -> Witnessed {
    match ability {
        StaticAbility::Companion(_) => witnessed(
            "StaticAbility::Companion",
            Seen::Actions("a starting deck that meets the condition can reveal its companion before the opening hand"),
            "Jegantha, the Wellspring",
            "iko",
            "jegantha_requires_distinct_printed_symbols",
        ),
        StaticAbility::Dredge(_) => witnessed(
            "StaticAbility::Dredge",
            Seen::Actions("an optional draw replacement offered while the card is in the graveyard"),
            "Life from the Loam",
            "rav",
            "replaces_a_spell_draw_with_mill_three_and_return",
        ),
        StaticAbility::HasChosenCreatureType => witnessed("StaticAbility::HasChosenCreatureType", Seen::Via("effective subtype and entry choice fact"), "Adaptive Automaton", "m12", "entry_choice_adaptive_automaton"),
        StaticAbility::HasChosenBasicLandType => witnessed("StaticAbility::HasChosenBasicLandType", Seen::Via("effective subtype and entry choice fact"), "Multiversal Passage", "spm", "multiversal_passage_is_the_chosen_type_and_asks_before_the_life_payment"),
        StaticAbility::OffBattlefieldCharacteristics { .. } => witnessed(
            "StaticAbility::OffBattlefieldCharacteristics",
            Seen::Via("effective card types, subtypes and power/toughness by zone"),
            "Grist, the Hunger Tide",
            "mh2",
            "cr_113_6b_grist_is_an_insect_creature_everywhere_but_the_battlefield",
        ),
        StaticAbility::OpeningHandReveal { .. } => witnessed(
            "StaticAbility::OpeningHandReveal",
            Seen::Actions("revealing a retained opening card creates a public delayed trigger"),
            "Chancellor of the Dross",
            "nph",
            "opening_hand_actions_follow_mulligans_and_starting_player_order",
        ),
        StaticAbility::Reconfigure => witnessed(
            "StaticAbility::Reconfigure",
            Seen::Via("the authored attach and unattach activations in the action space"),
            "Lion Sash",
            "neo",
            "cr_702_151_reconfigure_does_not_count_as_equip_activation",
        ),
        StaticAbility::BeginOnBattlefield => witnessed("StaticAbility::BeginOnBattlefield", Seen::Actions("retained opening card can enter"), "Leyline Axe", "fdn", "leyline_axe_moves_its_grants_when_equipped_again"),
        StaticAbility::BeginOnBattlefieldWith { .. } => witnessed("StaticAbility::BeginOnBattlefieldWith", Seen::Actions("retained opening card can enter, then the exile it owes"), "Gemstone Caverns", "tsp", "beginning_with_caverns_puts_a_luck_counter_on_it_and_exiles_a_card"),
        StaticAbility::AnyNumberInDeck => witnessed(
            "StaticAbility::AnyNumberInDeck",
            Seen::Via("the definition's learning tokens and the Constructed unlimited mask"),
            "Hare Apparent",
            "fdn",
            "hare_apparent_can_exceed_the_constructed_copy_limit",
        ),
        StaticAbility::Splice { .. } => witnessed(
            "StaticAbility::Splice",
            Seen::Actions("eligible hand cards are offered for splice while casting an Arcane spell"),
            "Through the Breach",
            "chk",
            "through_the_breach_and_goryos_vengeance_splice_ordered_reveal_payment",
        ),
        StaticAbility::SpellsHaveConspire { .. } => witnessed(
            "StaticAbility::SpellsHaveConspire",
            Seen::Actions("conspire is offered as the spell is cast"),
            "Raiding Schemes",
            "ecl",
            "raiding_schemes_conspire_taps_two_sharing_a_color_and_copies_once",
        ),
        StaticAbility::Landwalk(_) => witnessed(
            "StaticAbility::Landwalk",
            Seen::Actions("a defender controlling the land type has no legal blocker option"),
            "Thada Adel, Acquisitor",
            "wwk",
            "thada_adel_islandwalk_follows_the_defenders_island_subtype",
        ),
        StaticAbility::Continuous(_) => witnessed(
            "StaticAbility::Continuous",
            Seen::Power,
            "Beorn the Fierce",
            "hob",
            "beorn_adds_bear_and_keeps_trample_after_kellan_replaces_types",
        ),
        StaticAbility::PlayPermission(_) => witnessed(
            "StaticAbility::PlayPermission", Seen::Actions("paid and free hand casts have distinct prices"), "Omniscience", "m13", "omniscience_offers_paid_and_free_casts_with_optional_costs",
        ),
        StaticAbility::CastSpellsAsThoughFlash { .. } => witnessed(
            "StaticAbility::CastSpellsAsThoughFlash", Seen::Actions("instant timing still requires permission for the zone"), "High Fae Trickster", "fdn", "high_fae_trickster_changes_timing_after_zone_permission",
        ),
        StaticAbility::GrantsAnyColorManaAbility(_) => witnessed(
            "StaticAbility::GrantsAnyColorManaAbility",
            Seen::Actions("granted mana abilities make more costs payable"),
            "Great Divide Guide",
            "tla",
            "guide_grants_tap_mana_with_sickness_and_removes_it_on_departure",
        ),
        StaticAbility::HasActivatedAbilitiesOf {
            source: InheritedAbilitySource::ExiledWithSource,
            ..
        } => witnessed(
            "StaticAbility::HasActivatedAbilitiesOf",
            Seen::Actions("abilities of exiled creature cards are offered"),
            "Patchwork Crawler",
            "vow",
            "patchwork_crawler_has_the_abilities_of_creature_cards_it_exiled",
        ),
        StaticAbility::HasActivatedAbilitiesOf {
            source: InheritedAbilitySource::Graveyard(_),
            ..
        } => witnessed(
            "StaticAbility::HasActivatedAbilitiesOf",
            Seen::Actions("abilities of Elf cards in your graveyard are offered"),
            "Thranduil, the Elvenking",
            "hob",
            "thranduil_graveyard_elf_abilities_owner_zone_and_lost_regained_links",
        ),
        StaticAbility::HasActivatedAbilitiesOf {
            source: InheritedAbilitySource::Battlefield { .. },
            ..
        } => witnessed(
            "StaticAbility::HasActivatedAbilitiesOf",
            Seen::Actions("abilities of differently named creatures you control are offered"),
            "Marvin, Murderous Mimic",
            "dsk",
            "marvin_gains_only_activated_abilities_of_differently_named_controlled_creatures",
        ),
        StaticAbility::BlockRestriction(rule) if !rule.scope.is_this() => witnessed(
            "StaticAbility::BlockRestriction",
            Seen::Actions("block offers omit forbidden pairs"),
            "emblem.the_ring",
            "ltr",
            "samwise_bearer_cannot_be_blocked_by_greater_power",
        ),
        StaticAbility::BlockRestriction(_) => witnessed(
            "StaticAbility::BlockRestriction",
            Seen::Actions("block offers omit forbidden pairs"),
            "token.spirit",
            "tla",
            "spirit_tokens_cannot_block_or_be_blocked_by_nonspirits",
        ),
        StaticAbility::CostModification(_) => witnessed(
            "StaticAbility::CostModification",
            Seen::Actions("casts become affordable at the reduced cost"),
            "Gran-Gran",
            "tla",
            "gran_gran_reduction_threshold_noncreature_and_generic_floor",
        ),
        StaticAbility::HexproofFrom(_) => witnessed("StaticAbility::HexproofFrom", Seen::Via("its learning tokens and the legal actions"), "Knight of Grace", "dom", "knights_restrict_opposing_sources_and_count_either_battlefield"),
        StaticAbility::CantBeTargetedBy { .. } => witnessed("StaticAbility::CantBeTargetedBy", Seen::Via("the legal targets of an opposing spell"), "Vines of Vastwood", "zen", "vines_of_vastwood_stops_only_the_casters_opponents_from_targeting_the_creature"),
        StaticAbility::AbilitiesCantTarget(_) => witnessed("StaticAbility::AbilitiesCantTarget", Seen::Via("its learning tokens and the legal actions"), "Species 8472", "trk", "species_8472_cannot_be_targeted_by_opponents_artifact_abilities"),
        StaticAbility::GraveyardCardsHaveScavenge => witnessed(
            "StaticAbility::GraveyardCardsHaveScavenge",
            Seen::Actions("creature cards in the graveyard get affordable scavenge offers"),
            "Varolz, the Scar-Striped",
            "dgm",
            "varolz_scavenge_pays_and_uses_graveyard_power",
        ),
        StaticAbility::Protection(_) => witnessed("StaticAbility::Protection", Seen::Via("its learning tokens and the legal actions"), "Progenitus", "con", "progenitus_protection_covers_targets_blocks_damage_and_attachments"),
        StaticAbility::PlayerHas { .. } => witnessed("StaticAbility::PlayerHas", Seen::Via("its learning tokens and the legal actions"), "Crystal Barricade", "fdn", "crystal_barricade_gives_its_controller_hexproof"),
        StaticAbility::SpellsCantBeCountered(_) => witnessed("StaticAbility::SpellsCantBeCountered", Seen::Via("its learning tokens and the legal actions"), "Sphinx of the Final Word", "ogw", "sphinx_keeps_its_controllers_instant_on_the_stack"),
        StaticAbility::CantBeCountered => witnessed(
            "StaticAbility::CantBeCountered",
            Seen::Via("the spell's learning tokens; a counter leaves it on the stack"),
            "Rending Volley",
            "dtk",
            "rending_volley_targets_white_or_blue_creatures_and_cannot_be_countered",
        ),
        StaticAbility::CantSpendManaToCast => witnessed(
            "StaticAbility::CantSpendManaToCast",
            Seen::Actions("mana cannot cover a missing generic or hybrid pip"),
            "Hogaak, Arisen Necropolis",
            "mh1",
            "hogaak_rejects_mana_for_each_missing_pip",
        ),
        StaticAbility::CantBeCopied => witnessed(
            "StaticAbility::CantBeCopied",
            Seen::Via("the spell's learning tokens; a copy effect adds nothing to the stack"),
            "Choreographed Sparks",
            "sos",
            "spell_copy_sparks_cannot_be_copied",
        ),
        StaticAbility::FlashWithCleanupSacrifice => witnessed(
            "StaticAbility::FlashWithCleanupSacrifice",
            Seen::Actions("the cast is offered at instant timing and the spell records the cleanup sacrifice"),
            "Necromancy",
            "vis",
            "necromancy_own_flash_sacrifices_at_cleanup_and_grants_priority",
        ),
        StaticAbility::FlashIf(_) => witnessed(
            "StaticAbility::FlashIf",
            Seen::Actions("the cast is offered at instant timing"),
            "Serpent of the Pass",
            "tla",
            "serpent_of_the_pass_is_cheaper_per_graveyard_spell_and_flashes_with_three_lessons",
        ),
        StaticAbility::CardsInHandHaveMiracle { .. } => witnessed(
            "StaticAbility::CardsInHandHaveMiracle",
            Seen::Actions("the first card drawn each turn is offered a reveal"),
            "Lorehold, the Historian",
            "sos",
            "lorehold_miracle_reveals_before_the_second_draw_and_casts_for_two",
        ),
        StaticAbility::Miracle(_) => witnessed(
            "StaticAbility::Miracle",
            Seen::Actions("the first draw offers a reveal for the printed miracle cost"),
            "Metamorphosis Fanatic",
            "dsc",
            "metamorphosis_fanatic_miracle_casts_for_one_black_and_reanimates_with_lifelink",
        ),
        StaticAbility::Madness(_) => witnessed(
            "StaticAbility::Madness",
            Seen::Actions("a discarded card is offered from exile for its madness cost"),
            "Fiery Temper",
            "tor",
            "fiery_temper_targets_above_thrill_and_pays_madness_plus_tax",
        ),
        StaticAbility::Plot(_) => witnessed(
            "StaticAbility::Plot",
            Seen::Actions("plotting is offered from hand and is public in exile"),
            "Slickshot Show-Off",
            "otj",
            "slickshot_show_off_plot_is_public_and_uses_no_stack",
        ),
        StaticAbility::Foretell(_) => witnessed(
            "StaticAbility::Foretell",
            Seen::Actions("foretelling is offered from hand; then the foretold permission fields"),
            "Sozin's Comet",
            "tla",
            "sozins_comet_foretells_face_down_and_casts_on_a_later_turn",
        ),
        StaticAbility::Suspend { .. } => witnessed(
            "StaticAbility::Suspend",
            Seen::Actions("suspending is offered from hand; then time counters on the exiled card"),
            "Living End",
            "tsp",
            "suspend_exiles_the_card_face_up_without_using_the_stack",
        ),
        StaticAbility::Morph(_) => witnessed(
            "StaticAbility::Morph",
            Seen::Actions("a face-down cast is its own offer; then the turn-up action"),
            "Grim Haruspex",
            "ktk",
            "morph_is_castable_face_down_without_the_printed_colors",
        ),
        StaticAbility::Disguise(_) => witnessed(
            "StaticAbility::Disguise",
            Seen::Actions("a face-down cast is its own offer; then the turn-up action"),
            "Concealed Weapon",
            "mkm",
            "concealed_weapon_disguise_casts_as_nameless_ward_two_creature",
        ),
        StaticAbility::Fading(_) => witnessed(
            "StaticAbility::Fading",
            Seen::Via("counters"),
            "Parallax Wave",
            "nem",
            "parallax_wave_survives_its_last_fade_counter",
        ),
        StaticAbility::Vanishing(_) => witnessed(
            "StaticAbility::Vanishing",
            Seen::Via("counters"),
            "Flesh Duplicate",
            "who",
            "flesh_duplicate_vanishes_after_three_of_its_controllers_upkeeps",
        ),
        StaticAbility::Ward(_) => witnessed(
            "StaticAbility::Ward",
            Seen::Ward,
            "Waterfall Aerialist",
            "stx",
            "ward_asks_spell_controller_and_counters_on_decline",
        ),
        StaticAbility::ActivateAbilitiesAsThoughHaste(_) => witnessed(
            "StaticAbility::ActivateAbilitiesAsThoughHaste",
            Seen::Actions("a {T} ability is offered the turn its creature entered"),
            "Shang-Chi, Master of Kung Fu",
            "msh",
            "shang_chi_lets_summoning_sick_creatures_activate_tap_abilities_but_not_attack",
        ),
        StaticAbility::RevealLibraryTop => witnessed(
            "StaticAbility::RevealLibraryTop",
            Seen::Via("both viewers see the top card only"),
            "Melek, Izzet Paragon", "dgm", "cr_601_3e_melek_and_garruks_horde_adventure_faces",
        ),
        StaticAbility::LookAtLibraryTop => witnessed(
            "StaticAbility::LookAtLibraryTop",
            Seen::Via("the controller's library top is a visible CardData row"),
            "Hakoda, Selfless Commander",
            "tla",
            "hakoda_reveals_the_top_card_to_you_and_casts_allies_from_it",
        ),
        StaticAbility::PlotLibraryTop => witnessed(
            "StaticAbility::PlotLibraryTop",
            Seen::Actions("the top card of the library is offered as Action::Plot"),
            "Fblthp, Lost on the Range",
            "otj",
            "fblthp_offers_plot_for_the_top_card_at_its_mana_cost",
        ),
        StaticAbility::AttachedHas(_) => witnessed(
            "StaticAbility::AttachedHas",
            Seen::Actions("the attached creature is offered the granted activation"),
            "Trusty Boomerang",
            "tla",
            "trusty_boomerang_grants_its_creature_a_tap_ability_that_returns_it",
        ),
        StaticAbility::AttachedSetsCharacteristics(_) => witnessed(
            "StaticAbility::AttachedSetsCharacteristics",
            Seen::Via(
                "the enchanted creature's characteristics-set, P/T and lost-abilities fields",
            ),
            "Honest Work",
            "tla",
            "honest_work_turns_the_creature_into_a_humble_merchant",
        ),
        StaticAbility::KeywordGrant(_) => witnessed(
            "StaticAbility::KeywordGrant",
            Seen::Via("the granted permanents' keyword fields"),
            "Badgermole",
            "tla",
            "badgermole_earthbends_and_grants_trample_to_countered_creatures",
        ),
        StaticAbility::Restriction(_) => witnessed(
            "StaticAbility::Restriction",
            Seen::Actions("attack, block and untap offers omit what it forbids"),
            "Flopsie, Bumi's Buddy",
            "tla",
            "flopsie_counters_your_team_and_limits_big_attackers_to_one_blocker",
        ),
        StaticAbility::CastOnlyIf(_) => witnessed(
            "StaticAbility::CastOnlyIf", Seen::Actions("threshold opens the cast"), "Proft, Sinister Mastermind", "fra", "proft_needs_threshold_to_cast_but_not_to_activate",
        ),
        StaticAbility::SpellsHaveCasualty { .. } => witnessed(
            "StaticAbility::SpellsHaveCasualty",
            Seen::Actions("the casualty choice, its labelled sacrifice and the copy trigger on the stack"),
            "Silverquill, the Disputant",
            "sos",
            "silverquill_granted_spell_casualty_copies_only_when_paid",
        ),
        StaticAbility::SpellsHaveAssist { .. } => witnessed(
            "StaticAbility::SpellsHaveAssist",
            Seen::Actions("a spell castable only with the granted help is offered; then its taps or exiles, each a receipt reference"),
            "Teval, Arbiter of Virtue",
            "tdm",
            "teval_grants_delve_and_takes_life_equal_to_mana_value",
        ),
        StaticAbility::SpellsHaveAlternative { .. } => witnessed(
            "StaticAbility::SpellsHaveAlternative",
            Seen::Actions("the granted alternative cost is offered as a cast choice for matching spells"),
            "Amazing Spider-Man",
            "spm",
            "amazing_spider_man_grants_web_slinging_to_colored_legendary_spells",
        ),
        StaticAbility::MayExertAsAttacks { .. } => witnessed(
            "StaticAbility::MayExertAsAttacks",
            Seen::Actions("the attack declaration offers an exerting attack for each defender"),
            "Glorybringer",
            "akh",
            "exerting_deals_four_damage_and_skips_one_untap",
        ),
        StaticAbility::MayNotUntap => witnessed(
            "StaticAbility::MayNotUntap",
            Seen::Via("the untap step's choice and the permanent's tapped field"),
            "Lwaxana Troi, Charming Guest",
            "trk",
            "lwaxana_asks_at_untap_and_staying_tapped_keeps_the_doubling_across_turns",
        ),
        StaticAbility::UntapsDuringOtherUntapSteps => witnessed(
            "StaticAbility::UntapsDuringOtherUntapSteps",
            Seen::Via("the permanent's tapped field after another player's untap step"),
            "Bender's Waterskin",
            "tla",
            "benders_waterskin_untaps_during_the_other_players_untap_step",
        ),
        StaticAbility::UntapsPermanentsDuringOtherUntapSteps(_) => witnessed(
            "StaticAbility::UntapsPermanentsDuringOtherUntapSteps",
            Seen::Via("the matching permanents' tapped field after another player's untap step"),
            "Dazzling Theater // Prop Room",
            "dsk",
            "prop_room_untaps_creatures_you_control_in_the_other_players_untap_step",
        ),
        StaticAbility::SuppressEntersTriggers(_) => witnessed(
            "StaticAbility::SuppressEntersTriggers", Seen::Via("affected entry triggers never reach the stack"),
            "Karn, Argent Defender", "fra", "karn_suppresses_simultaneous_creature_entry_triggers"),
        StaticAbility::IgnoreHexproof(_) => witnessed(
            "StaticAbility::IgnoreHexproof",
            Seen::Actions("an opposing hexproof creature is offered as a target while the creature keeps hexproof"),
            "Nowhere to Run",
            "dsk",
            "opposing_hexproof_creatures_become_targetable_but_keep_hexproof",
        ),
        StaticAbility::SuppressWardTriggers(_) => witnessed(
            "StaticAbility::SuppressWardTriggers",
            Seen::Via("the ward trigger never reaches the stack"),
            "Nowhere to Run",
            "dsk",
            "ward_does_not_trigger_on_opposing_creatures",
        ),
        StaticAbility::TypeGrant(_) => witnessed(
            "StaticAbility::TypeGrant",
            Seen::Via("the granted permanents' card type fields"),
            "Toph, the First Metalbender",
            "tla",
            "toph_makes_your_nontoken_artifacts_lands_and_earthbends_at_your_end_step",
        ),
        StaticAbility::CreatureRule { .. } => witnessed(
            "StaticAbility::CreatureRule",
            Seen::Actions("the defender is offered as an attacker while it holds"),
            "Platypus-Bear",
            "tla",
            "platypus_bear_mills_two_and_attacks_once_a_lesson_is_in_your_graveyard",
        ),
        StaticAbility::BlockTax { .. } => witnessed(
            "StaticAbility::BlockTax",
            Seen::Actions("blocks offered only while the total tax stays payable, then its payment"),
            "Archangel of Tithes",
            "ori",
            "archangel_of_tithes_taxes_every_block_while_attacking",
        ),
        StaticAbility::AttackTax { .. } => witnessed(
            "StaticAbility::AttackTax",
            Seen::Actions("attacks offered only while the total tax stays payable, then its payment"),
            "Dáin, Lord of the Iron Hills",
            "hob",
            "dain_taxes_attacks_on_its_controller_once_storied",
        ),
        StaticAbility::TriggersAdditionalTime(_) => witnessed(
            "StaticAbility::TriggersAdditionalTime",
            Seen::Via("each additional occurrence's stack row"),
            "Katara, the Fearless",
            "tla",
            "katara_the_fearless_makes_ally_triggers_trigger_an_additional_time",
        ),
        StaticAbility::KeepMarkedDamage => witnessed(
            "StaticAbility::KeepMarkedDamage",
            Seen::Via("the permanent's damage field, which survives cleanup"),
            "Ancient Adamantoise",
            "fin",
            "adamantoise_takes_damage_for_its_controller_and_keeps_it_through_cleanup",
        ),
        StaticAbility::SetsLandType(_) => witnessed(
            "StaticAbility::SetsLandType",
            Seen::Via("the land's abilities-lost field and added-subtype fact row"),
            "Zhao, the Moon Slayer",
            "tla",
            "zhao_taps_nonbasic_lands_and_makes_them_mountains_once_he_conquers",
        ),
        StaticAbility::Toxic(_) => witnessed(
            "StaticAbility::Toxic",
            Seen::Via("the permanent's ability text and the damaged player's poison counters"),
            "Skrelv, Defector Mite",
            "one",
            "skrelv_defector_mite_toxic_poisons_only_on_combat_damage_to_a_player",
        ),
        StaticAbility::Enlist => witnessed(
            "StaticAbility::Enlist",
            Seen::Actions("the active player picks an untapped creature to tap as the attack is declared"),
            "Guardian of New Benalia",
            "dmu",
            "enlisting_taps_the_helper_and_adds_its_power",
        ),
        StaticAbility::UntapLimit { .. } => witnessed(
            "StaticAbility::UntapLimit",
            Seen::Actions("the active player picks which tapped land untaps as their untap step begins"),
            "Winter Orb",
            "lea",
            "winter_orb_untaps_one_chosen_land_and_everything_else",
        ),
        StaticAbility::TriggeredGrant(_) => witnessed(
            "StaticAbility::TriggeredGrant",
            Seen::Via("the granted ability's stack rows and their effects"),
            "Sokka, Tenacious Tactician",
            "tla",
            "sokka_tenacious_tactician_gives_allies_menace_and_prowess_and_makes_allies",
        ),
    }
}

fn block_restriction_token(restriction: &BlockRestriction) -> &'static str {
    match restriction {
        BlockRestriction::CantBlock(_) => "BlockRestriction::CantBlock",
        BlockRestriction::CantBeBlockedBy(_) => "BlockRestriction::CantBeBlockedBy",
    }
}

/// No wildcard: a new `AdditionalCost` must be named here.
fn cost_seen(cost: &AdditionalCost) -> Witnessed {
    match cost {
        AdditionalCost::Pay(_) => witnessed(
            "AdditionalCost::Pay",
            Seen::Actions("the spell offers each payable way to pay (sacrifice, discard, life, forage, waterbend, mana, behold), then that cost's choices; what paid is a receipt reference"),
            "Countersculpt",
            "fra",
            "countersculpt_announces_payable_additional_costs",
        ),
        AdditionalCost::FlashSurcharge(_) => witnessed("AdditionalCost::FlashSurcharge", Seen::Actions("timing-dependent total casting cost"), "Harbinger of the Tides","ori","harbinger_requires_its_surcharge_only_for_its_own_flash_permission"),
        AdditionalCost::Kicker(_) => witnessed(
            "AdditionalCost::Kicker",
            Seen::Kicker,
            "Firebending Lesson",
            "tla",
            "firebending_lesson_kicked_deals_five",
        ),
        AdditionalCost::Entwine(_) => witnessed(
            "AdditionalCost::Entwine",
            Seen::Actions("the cast offers the entwine cost and paying it chooses every mode"),
            "Savage Beating",
            "dst",
            "savage_beating_entwined_chooses_both_modes",
        ),
        AdditionalCost::Optional(PaymentCost::Waterbend { .. }) => witnessed(
            "AdditionalCost::Optional",
            Seen::Kicker,
            "Spirit Water Revival",
            "tla",
            "spirit_water_revival_waterbends_its_additional_cost",
        ),
        AdditionalCost::Optional(_) => witnessed(
            "AdditionalCost::Optional",
            Seen::Actions("the cast offers a yes-or-no optional additional cost; paying it marks the spell kicked, then that cost's choices"),
            "Cinder Strike",
            "ecl",
            "cinder_strike_blights_a_chosen_creature_to_deal_four",
        ),
        AdditionalCost::AnyNumber(_) => witnessed(
            "AdditionalCost::AnyNumber",
            Seen::Actions("the caster announces a count independently of X before selecting cards"),
            "March of Otherworldly Light",
            "neo",
            "march_of_otherworldly_light_announces_exiles_before_targeting",
        ),
        AdditionalCost::Replicate(_) => witnessed(
            "AdditionalCost::Replicate",
            Seen::Actions("the announcement offers each payable replicate count; the stack spell's announced X shows it"),
            "Shattering Spree",
            "gpt",
            "shattering_spree_replicated_twice_destroys_three_artifacts",
        ),
        AdditionalCost::Gift(_) => witnessed(
            "AdditionalCost::Gift",
            Seen::Actions("promising the gift is a cast choice; the promise is the spell's kicked flag"),
            "Bilbo's Gambit",
            "hob",
            "bilbos_gambit_gift_order_uncounterable_return_and_prohibition",
        ),
        AdditionalCost::Bargain => witnessed(
            "AdditionalCost::Bargain",
            Seen::Actions("bargain is a cast choice when a permanent can be sacrificed; the sacrifice is an action and a receipt reference"),
            "Archon's Glory",
            "woe",
            "archons_glory_gains_flying_and_lifelink_only_when_bargained",
        ),
        AdditionalCost::Buyback(_) => witnessed(
            "AdditionalCost::Buyback",
            Seen::Actions("buyback is offered as an additional payment and recorded on the stack"),
            "Corpse Dance",
            "tmp",
            "corpse_dance_buyback_returns_the_resolving_spell",
        ),
        AdditionalCost::Multikicker(_) => witnessed(
            "AdditionalCost::Multikicker",
            Seen::Actions("the cast offers every affordable kicker count in order"),
            "Everflowing Chalice",
            "wwk",
            "everflowing_chalice_prices_the_total_and_taps_for_each_counter",
        ),
        AdditionalCost::Squad(_) => witnessed(
            "AdditionalCost::Squad",
            Seen::Actions("the chosen count remains visible on the spell and squad trigger"),
            "Securitron Squadron",
            "pip",
            "securitron_squadron_tokens_see_each_other",
        ),
        AdditionalCost::Offspring(_) => witnessed(
            "AdditionalCost::Offspring",
            Seen::Actions("the cast offers the offspring cost as a yes-or-no choice that never marks the spell kicked"),
            "Darkstar Augur",
            "blb",
            "offspring_requires_payment_and_the_ability_on_entry",
        ),
        AdditionalCost::CollectEvidence(_) => witnessed(
            "AdditionalCost::CollectEvidence",
            Seen::Actions("paying the optional cost exiles graveyard cards and widens the search"),
            "Analyze the Pollen",
            "mkm",
            "collecting_evidence_exiles_the_graveyard_and_widens_the_search",
        ),
        AdditionalCost::Casualty { .. } => witnessed(
            "AdditionalCost::Casualty",
            Seen::Actions("the cast offers the casualty sacrifice as a yes-or-no choice that never marks the spell kicked; paying it puts a copy trigger on the stack"),
            "Ob Nixilis, the Adversary",
            "snc",
            "ob_nixilis_casualty_triggers_only_when_paid_and_never_kicks",
        ),
    }
}

/// No wildcard: a new `AlternativeCost` must be named here.
fn alternative_cost_seen(cost: &AlternativeCost) -> Witnessed {
    match cost {
        AlternativeCost::Evoke(_) => witnessed(
            "AlternativeCost::Evoke",
            Seen::Actions("the cast offers a yes-or-no evoke cost taken rather than the mana cost; the evoked permanent is sacrificed as it enters"),
            "Catharsis",
            "ecl",
            "catharsis_evoked_with_white_makes_kithkin_then_is_sacrificed",
        ),
        AlternativeCost::Blitz(_) => witnessed(
            "AlternativeCost::Blitz",
            Seen::Actions("the cast offers a yes-or-no blitz cost taken rather than the mana cost; the blitzed permanent has haste and is sacrificed at the next end step"),
            "Caldaia Guardian",
            "ncc",
            "blitzed_guardian_attacks_then_is_sacrificed_and_draws",
        ),
        AlternativeCost::Sneak(_) => witnessed(
            "AlternativeCost::Sneak",
            Seen::Actions("the cast is offered at its caster's declare blockers step while they control an unblocked attacker; paying returns that attacker, a receipt reference"),
            "Elektra, Daughter of the Hand",
            "msh",
            "elektra_sneaks_in_tapped_and_attacking_by_returning_an_unblocked_attacker",
        ),
        AlternativeCost::Pay { cost, .. } if matches!(cost.as_ref(), PaymentCost::ExileFromHand(_)) => witnessed(
            "AlternativeCost::Pay",
            Seen::Actions("the alternative is offered only while another matching card is in hand outside your turn, then its exile choices"),
            "Force of Negation",
            "mh1",
            "force_of_negation_offers_its_alternative_only_outside_your_turn",
        ),
        AlternativeCost::Pay { cost, .. } if matches!(cost.as_ref(), PaymentCost::OpponentGainsLife(_)) => witnessed(
            "AlternativeCost::Pay",
            Seen::Actions("the opponent's ability to gain life gates the alternative and the cost changes their public life total"),
            "Invigorate",
            "mmq",
            "invigorate_requires_a_forest_and_distinguishes_prohibition_from_replacement",
        ),
        AlternativeCost::Pay { .. } => witnessed(
            "AlternativeCost::Pay",
            Seen::Actions("the alternative is a cast choice only while its condition holds; the receipt holds the mana paid"),
            "Blasphemous Edict",
            "fdn",
            "blasphemous_edict_costs_one_black_at_thirteen_creatures",
        ),
        AlternativeCost::WebSlinging(_) => witnessed(
            "AlternativeCost::WebSlinging",
            Seen::Actions("web-slinging is a cast choice while a tapped creature can be returned; the returned creature is an action"),
            "Spider-Man, Web-Slinger",
            "spm",
            "web_slinging_returns_a_tapped_creature_for_the_alternative_cost",
        ),
        AlternativeCost::Cleave(_) => witnessed(
            "AlternativeCost::Cleave",
            Seen::Actions("a cleaved cast is its own offer with the cleaved spell profile, which announcement frames and stack rows also carry"),
            "Lantern Flare",
            "vow",
            "lantern_flare_cleave_announces_x_keeps_mana_value_and_casts_from_exile",
        ),
        AlternativeCost::Dash(_) => witnessed(
            "AlternativeCost::Dash",
            Seen::Actions("a dashed cast is a yes-or-no cast choice; the dashed permanent has haste and returns to hand at the next end step"),
            "Ragavan, Nimble Pilferer",
            "mh2",
            "dashed_ragavan_returns_to_hand_at_the_end_step",
        ),
        AlternativeCost::Impending(_) => witnessed(
            "AlternativeCost::Impending",
            Seen::Actions("an impending cast is a yes-or-no cast choice; the permanent enters with time counters and is no creature while it has one"),
            "Overlord of the Balemurk",
            "dsk",
            "overlord_cast_for_impending_is_a_noncreature_enchantment_with_five_time_counters",
        ),
        AlternativeCost::Emerge { .. } => witnessed(
            "AlternativeCost::Emerge",
            Seen::Actions("an emerge cast is a yes-or-no cast choice; the sacrificed permanent is a SelectCard choice that reduces the generic cost by its mana value"),
            "Crabomination",
            "mh3",
            "crabomination_emerge_sacrifices_an_artifact_and_pays_the_reduced_cost",
        ),
        AlternativeCost::Surge(_) => witnessed(
            "AlternativeCost::Surge",
            Seen::Actions("an earlier cast enables the surge choice; the selected keyword reaches the spell's receipt"),
            "Reckless Bushwhacker",
            "ogw",
            "reckless_bushwhacker_surges_after_its_casters_previous_spell",
        ),
        AlternativeCost::Bestow(_) => witnessed(
            "AlternativeCost::Bestow",
            Seen::Actions("a bestowed cast is an Aura spell with enchant creature; the bestowed permanent is an Aura only while attached"),
            "Springheart Nantuko",
            "mh3",
            "springheart_nantuko_bestowed_is_an_aura_that_pumps_its_host",
        ),
        AlternativeCost::Overload(_) => witnessed(
            "AlternativeCost::Overload",
            Seen::Actions("an overloaded cast is its own offer with the changed spell profile"),
            "Cyclonic Rift",
            "rtr",
            "cyclonic_rift_overload_is_castable_with_no_legal_target",
        ),
    }
}

/// One witness per `StaticAbility` variant and `BlockRestriction` side.
fn static_witnesses() -> Vec<StaticAbility> {
    let creature = CardPredicate::creature;
    vec![
        StaticAbility::Companion(managym::state::card::CompanionCondition::NoRepeatedManaSymbols),
        StaticAbility::HasChosenCreatureType,
        StaticAbility::HasChosenBasicLandType,
        StaticAbility::OffBattlefieldCharacteristics {
            types: vec![CardType::Creature],
            subtypes: vec!["Insect".into()],
            power: 1,
            toughness: 1,
        },
        StaticAbility::BeginOnBattlefield,
        StaticAbility::OpeningHandReveal {
            when: Box::new(TriggerCondition::beginning_of(
                TurnStep::Upkeep,
                Actor::AnyPlayer,
            )),
            program: vec![Effect::gain_life(1)].into(),
        },
        StaticAbility::AnyNumberInDeck,
        StaticAbility::Continuous(managym::state::card::StaticContinuous {
            scope: StaticScope::This,
            condition: None,
            characteristic_defining: false,
            in_zone: None,
            modifications: vec![Modification::ModifyPt {
                power: EffectValue::Fixed(2),
                toughness: EffectValue::Fixed(2),
            }],
        }),
        StaticAbility::PlayPermission(Arc::new(StaticPlay::new(
            PlayScope::LibraryTop { owner: Actor::You },
            PlayTerms::default(),
        ))),
        StaticAbility::cast_as_though_flash(CardPredicate::default()),
        StaticAbility::GrantsAnyColorManaAbility(creature()),
        StaticAbility::HasActivatedAbilitiesOf {
            source: InheritedAbilitySource::ExiledWithSource,
            predicate: creature(),
            scope: StaticScope::This,
            once_each_turn: false,
        },
        StaticAbility::HasActivatedAbilitiesOf {
            source: InheritedAbilitySource::Graveyard(Actor::You),
            predicate: CardPredicate::subtype("Elf"),
            scope: StaticScope::This,
            once_each_turn: false,
        },
        StaticAbility::BlockRestriction(StaticBlockRestriction {
            scope: StaticScope::Attached,
            restriction: Box::new(BlockRestriction::CantBeBlockedBy(creature())),
        }),
        StaticAbility::BlockRestriction(StaticBlockRestriction::this(BlockRestriction::CantBlock(
            creature(),
        ))),
        StaticAbility::BlockRestriction(StaticBlockRestriction::this(
            BlockRestriction::CantBeBlockedBy(creature()),
        )),
        CostModification::reduce(
            CostSubject::spells(CardPredicate::default()),
            EffectValue::Fixed(1),
        )
        .into(),
        StaticAbility::HexproofFrom(managym::state::card::SourceQuality::Color(Color::Black)),
        StaticAbility::AbilitiesCantTarget(managym::state::card::SourceQuality::CardType(
            CardType::Artifact,
        )),
        StaticAbility::Protection(managym::state::card::SourceQuality::Everything),
        StaticAbility::Landwalk(CardPredicate::subtype("Island")),
        StaticAbility::GraveyardCardsHaveScavenge,
        StaticAbility::controller_has(Modification::Hexproof),
        StaticAbility::SpellsCantBeCountered(managym::state::card::UncounterableSpells {
            who: Actor::You,
            predicate: CardPredicate::instant_or_sorcery(),
            by_spells: None,
        }),
        StaticAbility::CantBeTargetedBy {
            quality: managym::state::card::SourceQuality::Everything,
            opponents_only: false,
            spells_only: false,
            permanents: None,
        },
        StaticAbility::CantBeCountered,
        StaticAbility::CantBeCopied,
        StaticAbility::CantSpendManaToCast,
        StaticAbility::FlashIf(Condition::YourTurn),
        StaticAbility::FlashWithCleanupSacrifice,
        StaticAbility::Foretell(ManaCost::parse("{2}")),
        StaticAbility::Madness(ManaCost::parse("{R}")),
        StaticAbility::Miracle(ManaCost::parse("{1}{B}")),
        StaticAbility::Plot(ManaCost::parse("{1}{R}")),
        StaticAbility::Ward(PaymentCost::waterbend(4)),
        StaticAbility::Vanishing(3),
        StaticAbility::Fading(5),
        StaticAbility::Suspend {
            time: 3,
            cost: ManaCost::parse("{2}"),
        },
        StaticAbility::Morph(ManaCost::parse("{B}")),
        StaticAbility::Disguise(ManaCost::parse("{2}{R}")),
        StaticAbility::LookAtLibraryTop,
        StaticAbility::PlotLibraryTop,
        StaticAbility::RevealLibraryTop,
        StaticAbility::ActivateAbilitiesAsThoughHaste(CardPredicate::creature()),
        StaticAbility::AttachedHas(ActivatedAbilityDefinition::default()),
        StaticAbility::AttachedSetsCharacteristics(SetCharacteristics {
            named: "Humble Merchant".into(),
            creature_types: vec!["Citizen".into()],
            power: 1,
            toughness: 1,
        }),
        StaticAbility::KeywordGrant(StaticKeywordGrant {
            scope: StaticScope::This,
            condition: None,
            keywords: Keywords::of(&[Keyword::Trample]),
        }),
        StaticAbility::Restriction(StaticRestriction {
            any_zone: false,
            scope: StaticScope::This,
            kind: Restriction::DoesntUntap,
            unless: None,
        }),
        StaticAbility::Restriction(StaticRestriction {
            any_zone: false,
            scope: StaticScope::This,
            kind: Restriction::CantBecomeUntapped,
            unless: None,
        }),
        StaticAbility::UntapsDuringOtherUntapSteps,
        StaticAbility::UntapsPermanentsDuringOtherUntapSteps(StaticScope::This),
        StaticAbility::MayNotUntap,
        StaticAbility::MayExertAsAttacks { when_you_do: None },
        StaticAbility::SpellsHaveCasualty {
            predicate: CardPredicate::default(),
            power: 1,
        },
        StaticAbility::SpellsHaveAssist {
            predicate: CardPredicate::default(),
            origin: managym::state::cost_modification::CastOrigin::Any,
            assist: ManaPaymentAssist::Delve,
        },
        StaticAbility::SpellsHaveAlternative {
            who: Actor::You,
            predicate: CardPredicate::default(),
            origin: managym::state::cost_modification::CastOrigin::Any,
            once_each_turn: false,
            cost: Box::new(AlternativeCost::WebSlinging(ManaCost::parse("{W}"))),
        },
        StaticAbility::CastOnlyIf(Condition::YourTurn),
        StaticAbility::TypeGrant(StaticTypeGrant {
            scope: StaticScope::This,
            types: vec![CardType::Creature],
            subtypes: Vec::new(),
            condition: Some(Condition::at_least(
                ObjectSelector::This
                    .property(ObjectProperty::Counters(CounterKind::Fire), Aggregate::Sum),
                3,
            )),
        }),
        StaticAbility::CreatureRule {
            scope: StaticScope::This,
            rule: managym::state::card::CreatureRule::AttacksDespiteDefender,
            condition: Some(Condition::YourTurn),
        },
        StaticAbility::AttackTax {
            cost: ManaCost::parse("{1}"),
            condition: Some(Condition::HasEnduringStory),
            include_planeswalkers: false,
        },
        StaticAbility::BlockTax {
            cost: ManaCost::parse("{1}"),
            condition: Some(Condition::YourTurn),
        },
        StaticAbility::SuppressEntersTriggers(CardPredicate::creature()),
        StaticAbility::IgnoreHexproof(CardPredicate::creature()),
        StaticAbility::SuppressWardTriggers(CardPredicate::creature()),
        StaticAbility::TriggersAdditionalTime(AdditionalTriggers::of(StaticScope::you_control(
            CardPredicate::subtype("Ally"),
        ))),
        StaticAbility::TriggersAdditionalTime(AdditionalTriggers {
            condition: Some(Condition::HasEnduringStory),
            ..AdditionalTriggers::of(StaticScope::you_control(CardPredicate::subtype("Dwarf")))
        }),
        StaticAbility::TriggersAdditionalTime(AdditionalTriggers {
            on: Some(AdditionalTriggerEvent::CreatureDies),
            include_own_emblems: true,
            ..AdditionalTriggers::of(StaticScope::Attached)
        }),
        StaticAbility::KeepMarkedDamage,
        StaticAbility::SetsLandType(StaticLandType {
            predicate: CardPredicate::creature(),
            subtype: "Mountain".into(),
            condition: Some(Condition::at_least(
                ObjectSelector::This.property(
                    ObjectProperty::Counters(CounterKind::Conqueror),
                    Aggregate::Sum,
                ),
                1,
            )),
        }),
        StaticAbility::TriggeredGrant(StaticTriggeredGrant {
            scope: StaticScope::This,
            ability: Box::new(TriggeredAbility {
                condition: TriggerCondition::Performs {
                    who: Actor::You,
                    any_of: vec![KeywordAction::Scry],
                },
                intervening_if: None,
                program: vec![Effect::discard()].into(),
            }),
        }),
    ]
}

fn cost_witnesses() -> Vec<AdditionalCost> {
    vec![
        AdditionalCost::Pay(PaymentCost::Discard),
        AdditionalCost::Pay(PaymentCost::Sacrifice(SacrificeCost {
            count: 1,
            predicate: CardPredicate::creature(),
            another: false,
            attached_to_source: false,
            distinct_names: false,
        })),
        AdditionalCost::kicker(ManaCost::parse("{4}")),
        AdditionalCost::Entwine(PaymentCost::Mana(ManaCost::parse("{1}{R}"))),
        AdditionalCost::FlashSurcharge(PaymentCost::Mana(ManaCost::parse("{2}"))),
        AdditionalCost::Optional(PaymentCost::waterbend(6)),
        AdditionalCost::Optional(PaymentCost::Blight(1)),
        AdditionalCost::Pay(PaymentCost::Waterbend { generic: 0, x: 1 }),
        AdditionalCost::AnyNumber(PaymentCost::ExileFromHand(Default::default())),
        AdditionalCost::Replicate(ManaCost::parse("{R}")),
        AdditionalCost::Pay(PaymentCost::AnyOf(vec![
            PaymentCost::Life(5),
            PaymentCost::Mana(ManaCost::parse("{2}")),
        ])),
        AdditionalCost::Bargain,
        AdditionalCost::CollectEvidence(8),
        AdditionalCost::Gift(GiftKind::Treasure),
        AdditionalCost::Gift(GiftKind::Card),
        AdditionalCost::Gift(GiftKind::TappedFish),
        AdditionalCost::Gift(GiftKind::Food),
        AdditionalCost::Buyback(PaymentCost::Mana(ManaCost::default())),
        AdditionalCost::Multikicker(PaymentCost::Mana(ManaCost::default())),
        AdditionalCost::Squad(PaymentCost::Mana(ManaCost::default())),
        AdditionalCost::Offspring(PaymentCost::Mana(ManaCost::default())),
        AdditionalCost::Casualty {
            cost: PaymentCost::Mana(ManaCost::default()),
            exceptions: Vec::new(),
        },
        AdditionalCost::Pay(PaymentCost::AnyOf(vec![
            PaymentCost::Reveal(CardPredicate::subtype("Merfolk")),
            PaymentCost::Mana(ManaCost::parse("{3}")),
        ])),
        AdditionalCost::Pay(PaymentCost::AnyOf(vec![
            PaymentCost::Forage,
            PaymentCost::Mana(ManaCost::parse("{B}")),
        ])),
    ]
}

fn alternative_cost_witnesses() -> Vec<AlternativeCost> {
    vec![
        AlternativeCost::Evoke(PaymentCost::Mana(ManaCost::parse("{2}{W}"))),
        AlternativeCost::Blitz(PaymentCost::Mana(ManaCost::parse("{2}{G}"))),
        AlternativeCost::Sneak(ManaCost::parse("{1}{B}{B}")),
        AlternativeCost::exile_from_hand_off_turn(CardPredicate::default()),
        AlternativeCost::pay_mana(ManaCost::parse("{B}"), Condition::Always),
        AlternativeCost::WebSlinging(ManaCost::parse("{W}")),
        AlternativeCost::Cleave(ManaCost::parse("{X}{R}{W}")),
        AlternativeCost::Overload(ManaCost::parse("{6}{U}")),
        AlternativeCost::Surge(ManaCost::parse("{1}{R}")),
        AlternativeCost::Bestow(PaymentCost::Mana(ManaCost::parse("{1}{G}"))),
        AlternativeCost::Impending(ManaCost::parse("{1}{B}")),
        AlternativeCost::Emerge {
            cost: ManaCost::parse("{5}{B}{B}"),
            from: Box::new(CardPredicate::default()),
        },
        AlternativeCost::Pay {
            cast_with: None,
            cost: PaymentCost::OpponentGainsLife(3).into(),
            condition: None,
        },
    ]
}

// ---------------------------------------------------------------------------
// Fixtures.

/// Player 0 controls one Gray Ogre; both libraries are otherwise Mountains.
fn ogre_game() -> (Game, PermanentId) {
    let mut game = Game::new(
        vec![
            PlayerConfig::new("agent", deck(&[("Gray Ogre", 4), ("Mountain", 36)])),
            PlayerConfig::new("opponent", deck(&[("Mountain", 40)])),
        ],
        7,
        false,
    );
    game.step(0).unwrap();
    game.step(0).unwrap();
    let ogre = game
        .scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
        .unwrap();
    (game, ogre)
}

fn observe(s: &Scenario, viewer: usize) -> Observation {
    Observation::for_player(s.game(), PlayerId(viewer))
}

fn listed_card(view: &Observation, id: i32) -> Option<&CardData> {
    view.agent_cards
        .iter()
        .chain(&view.opponent_cards)
        .find(|card| card.id == id)
}

fn effect<'a>(view: &'a Observation, name: &str) -> &'a ContinuousEffectData {
    &view
        .shared_effects
        .as_ref()
        .unwrap()
        .iter()
        .find(|shared| shared.effect.modification == name)
        .unwrap_or_else(|| panic!("no shared effect {name}"))
        .effect
}

fn tokens_of(definition: &ObjectDefinition) -> Vec<(TokenKind, i32)> {
    definition_tokens(definition, default_content_pack()).unwrap()
}

fn spell(effects: Vec<Effect>) -> ObjectDefinition {
    ObjectDefinition::face(PrintedCharacteristics {
        name: "Gray Ogre".into(),
        spell_effects: effects.into(),
        ..Default::default()
    })
}

// ---------------------------------------------------------------------------
// (a) Guards name a real place for every variant and field.

#[test]
fn additional_step_omits_defaults_and_captures_the_triggers_amount() {
    let repeat = Effect::AdditionalStep {
        step: AdditionalStep::Upkeep,
        count: EffectValue::Fixed(1),
    };
    assert_eq!(
        serde_json::to_string(&repeat).unwrap(),
        r#"{"AdditionalStep":{"step":"Upkeep"}}"#
    );
    let phases = Effect::AdditionalStep {
        step: AdditionalStep::UpkeepAfterPhase,
        count: EffectValue::TriggeringAmount,
    };
    assert!(phases
        .context_reads()
        .reads(managym::state::ability::ContextMask::TRIGGERING_EVENT_VALUE));
    let pack = default_content_pack();
    let tokens = rules_tokens_unchecked(&phases, pack).unwrap();
    assert!(tokens.contains(&(
        TokenKind::Variant as u16,
        name_value("AdditionalStep::UpkeepAfterPhase")
    )));
    assert!(missing_program_tokens(&tokens).is_empty());
}

#[test]
fn every_effect_variant_reaches_the_learning_tokens() {
    // `MayCast` has one witness for each place its window finds cards.
    let witnesses = effect_witnesses();
    let names: BTreeSet<_> = witnesses.iter().map(effect_token).collect();
    let missing: Vec<_> = EFFECT_TOKENS
        .iter()
        .filter(|name| !names.contains(**name))
        .collect();
    assert!(missing.is_empty(), "missing effect witnesses: {missing:?}");
    let pack = default_content_pack();
    // Check both serialization paths against the printed and runtime union.
    let mut missing = BTreeSet::new();
    for effect in witnesses {
        let tokens = definition_tokens_unchecked(&spell(vec![effect.clone()]), pack).unwrap();
        if matches!(effect, Effect::AddOneColorManaValue { .. }) {
            assert!(tokens.contains(&(
                TokenKind::Variant as u16,
                name_value("SourceRelation::ChosenSubtype")
            )));
        }
        let name = effect_token(&effect);
        let expected = (TokenKind::Variant as u16, name_value(name));
        assert!(tokens.contains(&expected), "{effect:?}");
        for (path, tokens) in [
            ("spell", tokens),
            ("rules", rules_tokens_unchecked(&effect, pack).unwrap()),
        ] {
            for (kind, value) in missing_program_tokens(&tokens) {
                missing.insert(format!(
                    "{name} ({path}): {:?} (kind {kind}), value {value} (0x{:08x})",
                    TokenKind::of(kind),
                    value as u32
                ));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "unregistered effect tokens:\n{}",
        missing.into_iter().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn every_trigger_condition_and_ability_reaches_the_learning_tokens() {
    for condition in trigger_witnesses() {
        let ability = TriggeredAbility {
            intervening_if: None,
            condition: condition.clone(),
            program: vec![Effect::draw_cards(EffectValue::Fixed(1))].into(),
        };
        let definition = ObjectDefinition::face(PrintedCharacteristics {
            name: "Gray Ogre".into(),
            abilities: vec![ability],
            ..Default::default()
        });
        let tokens = tokens_of(&definition);
        for name in [trigger_token(&condition), "Ability::Triggered"] {
            assert!(
                tokens.contains(&(TokenKind::Variant, name_value(name))),
                "{name}"
            );
        }
        let (field, present) = match condition {
            TriggerCondition::Draws {
                except_first_in_draw_step,
                ..
            } => ("except_first_in_draw_step", except_first_in_draw_step),
            TriggerCondition::Blocks { attacker, .. } => ("attacker", attacker.is_some()),
            TriggerCondition::BecomesBlocked { by, .. } => ("by", by.is_some()),
            TriggerCondition::Casts { card_only, .. } => ("card_only", card_only),
            _ => continue,
        };
        assert_eq!(
            tokens.contains(&(TokenKind::Field, name_value(field))),
            present
        );
        assert!(!tokens.contains(&(TokenKind::Field, name_value("per"))));
    }
}

/// A triggered mana ability's tapping actor and each output reach the
/// learning tokens.
#[test]
fn every_triggered_mana_output_and_actor_reaches_the_learning_tokens() {
    fn output_token(output: &TriggeredManaOutput) -> &'static str {
        match output {
            TriggeredManaOutput::Fixed(_) => "TriggeredManaOutput::Fixed",
            TriggeredManaOutput::FixedIfProduced { .. } => "TriggeredManaOutput::FixedIfProduced",
            TriggeredManaOutput::OneProducedType => "TriggeredManaOutput::OneProducedType",
            TriggeredManaOutput::ChosenColor => "TriggeredManaOutput::ChosenColor",
            TriggeredManaOutput::AnyColor => "TriggeredManaOutput::AnyColor",
        }
    }
    for (who, actor) in [
        (Actor::You, "Actor::You"),
        (Actor::AnyPlayer, "Actor::AnyPlayer"),
    ] {
        for output in [
            TriggeredManaOutput::Fixed(Mana::parse("G")),
            TriggeredManaOutput::FixedIfProduced {
                produced: Color::Colorless,
                mana: Mana::parse("C"),
            },
            TriggeredManaOutput::OneProducedType,
            TriggeredManaOutput::ChosenColor,
            TriggeredManaOutput::AnyColor,
        ] {
            let definition = ObjectDefinition::face(PrintedCharacteristics {
                name: "Gray Ogre".into(),
                triggered_mana_abilities: vec![TriggeredManaAbility {
                    who,
                    enchanted: false,
                    predicate: CardPredicate::default(),
                    output: output.clone(),
                }],
                ..Default::default()
            });
            let tokens = tokens_of(&definition);
            for name in [actor, output_token(&output)] {
                assert!(
                    tokens.contains(&(TokenKind::Variant, name_value(name))),
                    "{name} in {output:?}"
                );
            }
        }
    }
}

/// Every trigger actor, step, keyword action and batching choice is a
/// parameter of one event and reaches the learning tokens.
#[test]
fn every_trigger_event_parameter_reaches_the_learning_tokens() {
    let steps = [
        TurnStep::Upkeep,
        TurnStep::Draw,
        TurnStep::FirstMain,
        TurnStep::Combat,
        TurnStep::End,
        TurnStep::EndOfCombat,
    ];
    let mut actions = vec![
        KeywordAction::Search,
        KeywordAction::Scry,
        KeywordAction::Surveil,
        KeywordAction::Discover,
        KeywordAction::Investigate,
        KeywordAction::GiveGift,
        KeywordAction::Proliferate,
    ];
    actions.extend(KeywordAction::BENDING);
    let mut conditions = Vec::new();
    let mut expected = Vec::new();
    for who in [Actor::You, Actor::Opponent, Actor::AnyPlayer] {
        conditions.push(TriggerCondition::Draws {
            except_first_in_draw_step: false,
            who,
            nth: None,
            player_condition: None,
        });
        expected.push(format!("Actor::{who:?}"));
    }
    for step in steps {
        conditions.push(TriggerCondition::BeginningOf {
            step,
            whose: Actor::You,
            attached_controller: false,
            chosen_player: false,
        });
        expected.push(format!("TurnStep::{step:?}"));
    }
    conditions.push(TriggerCondition::Performs {
        who: Actor::You,
        any_of: actions.clone(),
    });
    expected.extend(
        actions
            .iter()
            .map(|action| format!("KeywordAction::{action:?}")),
    );
    for subject in [TriggerSubject::Attached] {
        expected.push(format!("TriggerSubject::{subject:?}"));
        conditions.push(TriggerCondition::DealsCombatDamage {
            subject,
            to: Some(Actor::AnyPlayer),
            per: Per::Object,
        });
    }
    for per in [Per::Object, Per::Batch] {
        conditions.push(TriggerCondition::DealsCombatDamage {
            subject: TriggerSubject::This,
            to: Some(Actor::AnyPlayer),
            per,
        });
        expected.push(format!("Per::{per:?}"));
    }
    conditions.push(TriggerCondition::CopiesSpell {
        who: Actor::You,
        predicate: CardPredicate::default(),
    });
    conditions.push(TriggerCondition::Casts {
        owner: Default::default(),
        who: Actor::You,
        predicate: CardPredicate::default(),
        nth: None,
        min_nth: None,
        targets: SpellTargetFilter::Matches {
            quantifier: SpellTargetQuantifier::Any,
            player: Some(Actor::Opponent),
            permanent: Some(TriggerSubject::matching(
                Actor::Opponent,
                CardPredicate::creature().with(|fields| fields.max_toughness = Some(1)),
                false,
            )),
        },
        cast_from: None,
        cast_outside_hand: false,
        card_only: false,
        not_owned_by_caster: false,
        modal: false,
    });
    expected.push("SpellTargetFilter::Matches".into());
    for attackers in [
        AttackSize::Any,
        AttackSize::Alone,
        AttackSize::AloneAtDefender,
        AttackSize::AtLeast(2),
        AttackSize::MatchingAtLeast(2),
        AttackSize::WithGreaterPower,
        AttackSize::Exact(2),
        AttackSize::TotalPowerAtLeast(12),
    ] {
        conditions.push(TriggerCondition::Attacks {
            subject: TriggerSubject::you_control(CardPredicate::creature()),
            per: Per::Batch,
            attackers,
            attacked: Actor::AnyPlayer,
            attacked_kind: Default::default(),
            nth: None,
        });
        expected.push(match attackers {
            AttackSize::AtLeast(_) => "AttackSize::AtLeast".to_string(),
            AttackSize::MatchingAtLeast(_) => "AttackSize::MatchingAtLeast".to_string(),
            AttackSize::Exact(_) => "AttackSize::Exact".to_string(),
            AttackSize::TotalPowerAtLeast(_) => "AttackSize::TotalPowerAtLeast".to_string(),
            _ => format!("AttackSize::{attackers:?}"),
        });
    }
    use managym::state::ability::AttackedKind;
    for attacked_kind in [
        AttackedKind::Player,
        AttackedKind::PlayerOrPlaneswalker,
        AttackedKind::Monarch,
        AttackedKind::EnchantedPlayer,
    ] {
        conditions.push(TriggerCondition::Attacks {
            subject: TriggerSubject::Remembered,
            per: Per::Object,
            attackers: AttackSize::Any,
            attacked: Actor::AnyPlayer,
            attacked_kind,
            nth: None,
        });
        expected.push(format!("AttackedKind::{attacked_kind:?}"));
    }
    let definition = ObjectDefinition::face(PrintedCharacteristics {
        name: "Gray Ogre".into(),
        abilities: conditions
            .into_iter()
            .map(|condition| TriggeredAbility {
                intervening_if: None,
                condition,
                program: vec![Effect::draw_cards(EffectValue::Fixed(1))].into(),
            })
            .collect(),
        ..Default::default()
    });
    let tokens = tokens_of(&definition);
    assert!(tokens.contains(&(TokenKind::Field, name_value("max_toughness"))));
    for name in expected {
        assert!(
            tokens.contains(&(TokenKind::Variant, name_value(&name))),
            "{name}"
        );
    }

    // Each controller and "another" combination has a distinct token stream.
    // The unrestricted subject omits its default restriction.
    let mut subjects: Vec<Vec<(TokenKind, i32)>> = Vec::new();
    for controlled_by in [Actor::You, Actor::Opponent, Actor::AnyPlayer] {
        for another in [false, true] {
            let tokens = tokens_of(&ObjectDefinition::face(PrintedCharacteristics {
                name: "Gray Ogre".into(),
                abilities: vec![TriggeredAbility {
                    intervening_if: None,
                    condition: TriggerCondition::dies(TriggerSubject::matching(
                        controlled_by,
                        CardPredicate::creature(),
                        another,
                    )),
                    program: vec![Effect::draw_cards(EffectValue::Fixed(1))].into(),
                }],
                ..Default::default()
            }));
            let restricted = controlled_by != Actor::AnyPlayer;
            for (kind, name) in [
                (TokenKind::Field, "whose".to_string()),
                (TokenKind::Field, "controlled_by".to_string()),
                (TokenKind::Variant, format!("Actor::{controlled_by:?}")),
            ] {
                assert_eq!(
                    tokens.contains(&(kind, name_value(&name))),
                    restricted,
                    "{controlled_by:?} {name}"
                );
            }
            assert!(!subjects.contains(&tokens), "{controlled_by:?} {another}");
            subjects.push(tokens);
        }
    }
}

#[test]
fn every_condition_reaches_the_learning_tokens() {
    let witnesses = condition_witnesses();
    let names: BTreeSet<_> = witnesses.iter().map(condition_token).collect();
    assert_eq!(names.len(), witnesses.len(), "one witness per variant");
    for condition in witnesses {
        let tokens = tokens_of(&spell(vec![Effect::If {
            condition: Box::new(condition.clone()),
            then: vec![Effect::discard()],
            otherwise: vec![],
        }]));
        let expected = (TokenKind::Variant, name_value(condition_token(&condition)));
        assert!(tokens.contains(&expected), "{condition:?}");
    }
}

#[test]
fn trigger_program_projects_legacy_effect_lists_and_named_modal_rules() {
    use managym::cards::{content_pack::default_content_pack, tokens::rules_tokens};
    use managym::state::ability::{Program, TriggerRuleBody};
    let pack = default_content_pack();
    let effects = vec![Effect::discard()];
    let plain = TriggerRuleBody::new(effects.clone());
    assert_eq!(
        rules_tokens(&plain, pack).unwrap(),
        rules_tokens(&effects, pack).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&plain).unwrap(),
        serde_json::to_value(&effects).unwrap()
    );

    let modal = TriggerRuleBody {
        intervening_if: Some(Condition::attacked_this_turn()),
        program: Program::from(Modes {
            modes: vec![effects, vec![Effect::scry(1)]],
            ..Default::default()
        }),
    };
    let tokens = rules_tokens(&modal, pack).unwrap();
    for (kind, name) in [
        (TokenKind::Structure, "TriggerRuleBody"),
        (TokenKind::Field, "intervening_if"),
        (TokenKind::Variant, "Condition::Compare"),
        (TokenKind::Variant, "EffectValue::AttackedThisTurn"),
        (TokenKind::Field, "effects"),
        (TokenKind::Variant, "Program::Modes"),
        (TokenKind::Structure, "/Program::Modes"),
    ] {
        assert!(tokens.contains(&(kind as u16, name_value(name))), "{name}");
    }
    assert!(!tokens.contains(&(TokenKind::Variant as u16, name_value("Effect::If"))));
}

#[test]
fn an_intervening_if_reaches_the_learning_tokens() {
    let definition = ObjectDefinition::face(PrintedCharacteristics {
        name: "Gray Ogre".into(),
        abilities: vec![TriggeredAbility {
            condition: TriggerCondition::beginning_of(TurnStep::End, Actor::You),
            intervening_if: Some(Condition::attacked_this_turn()),
            program: vec![Effect::discard()].into(),
        }],
        ..Default::default()
    });
    let expected = (
        TokenKind::Variant,
        name_value(condition_token(&Condition::attacked_this_turn())),
    );
    assert!(tokens_of(&definition).contains(&expected));
}

#[test]
fn every_permanent_and_player_field_names_where_it_is_seen() {
    let (game, ogre) = ogre_game();
    let permanent = game.state.permanents[ogre].as_ref().unwrap();
    let player = &game.state.players[0];
    for (field, seen) in permanent_fields(permanent)
        .into_iter()
        .chain(player_fields(player))
        .chain(turn_fields(&game.state.turn))
    {
        match seen {
            Seen::Via(place) | Seen::Actions(place) | Seen::Transient(place) => {
                assert!(!place.is_empty(), "{field}")
            }
            Seen::Identity => {}
            _ => panic!("{field} is state, not a static or cost"),
        }
    }
}

#[test]
fn every_continuous_effect_variant_reaches_the_learning_tokens() {
    use strum::VariantNames;

    let witnesses = modification_witnesses();
    let kinds: BTreeSet<_> = witnesses.iter().map(|(_, rule)| rule.into_str()).collect();
    assert_eq!(
        kinds,
        Modification::<EffectValue>::VARIANTS
            .iter()
            .copied()
            .collect()
    );

    let variants = managym::agent::observation::MODIFICATION_NAMES;
    let names: BTreeSet<_> = witnesses
        .iter()
        .map(|(_, rule)| rule.record_name())
        .collect();
    assert_eq!(witnesses.len(), variants.len());
    assert_eq!(
        names,
        BTreeSet::from(variants),
        "one witness per observed modification"
    );
    let records = managym::agent::record_vocabulary::record_names();
    for (on_player, modification) in witnesses {
        let name = format!("Modification::{}", modification.record_name());
        if matches!(modification, Modification::Copy(_)) {
            // The resolved snapshot is a shared effect, not a card program.
            assert!(managym::agent::record_vocabulary::runtime_tokens()
                .iter()
                .any(|token| token.name == name));
            continue;
        }
        let affected = if on_player {
            ObjectSelector::you()
        } else {
            ObjectSelector::This
        };
        let effect = Effect::ApplyContinuous {
            affected,
            modification: modification.clone(),
            duration: EffectDuration::EndOfTurn,
        };
        let tokens = tokens_of(&spell(vec![effect]));
        let expected = match modification {
            Modification::Restriction(kind) => format!("Restriction::{}", kind.name()),
            Modification::Replacement(effect) => format!("ReplacementEffect::{}", effect.name()),
            _ => {
                let token = Some((TokenKind::Variant as u16, name_value(&name)));
                assert!(
                    records.iter().any(|r| r.name == name && r.token == token),
                    "{name}"
                );
                name
            }
        };
        assert!(
            tokens.contains(&(TokenKind::Variant, name_value(&expected))),
            "{expected}"
        );
    }
    for duration in [
        EffectDuration::EndOfTurn,
        EffectDuration::Indefinite,
        EffectDuration::UntilYourNextTurn,
        EffectDuration::UntilSourceCastFromExile,
        EffectDuration::ControllersNextUntapStep,
        EffectDuration::WhileSourceOnBattlefield,
        EffectDuration::EndOfCombat,
    ] {
        let effect = Effect::ApplyContinuous {
            affected: ObjectSelector::This,
            modification: Modification::Restriction(Restriction::CantBeBlocked),
            duration,
        };
        let name = format!("EffectDuration::{duration:?}");
        assert!(tokens_of(&spell(vec![effect])).contains(&(TokenKind::Variant, name_value(&name))));
    }
    let tokens_for = |affected| {
        tokens_of(&spell(vec![Effect::ApplyContinuous {
            affected,
            modification: Modification::Restriction(Restriction::CantBeBlocked),
            duration: EffectDuration::EndOfTurn,
        }]))
    };
    for controller in [
        BoundController::TargetPlayer,
        BoundController::ChosenPlayer,
        BoundController::DamagedBySourceInCombat,
        BoundController::TriggeringPlayer,
    ] {
        let tokens = tokens_for(ObjectSelector::each_controlled_by(
            controller,
            CardPredicate::creature(),
        ));
        let name = format!("BoundController::{controller:?}");
        assert!(
            tokens.contains(&(TokenKind::Variant, name_value(&name))),
            "{name}"
        );
    }
    for except in [
        Except::This,
        Except::Triggering,
        Except::Target,
        Except::Moved,
        Except::CreatedThisWay,
        Except::Remembered,
        Except::Matching {
            whose: Whose::controlled_by(Actor::You),
            predicate: Box::new(CardPredicate::token()),
        },
    ] {
        let name = except_token(&except);
        let tokens = tokens_for(ObjectSelector::Each(Box::new(
            managym_state::ability::EachSelector {
                except: Some(except),
                ..managym_state::ability::EachSelector::new(ObjectClause::creature())
            },
        )));
        assert!(
            tokens.contains(&(TokenKind::Variant, name_value(name))),
            "{name}"
        );
    }
}

/// Every selector a verb can act through, every player a verb can name and
/// both exile links reach the tokens, and two verbs that differ only in
/// their selector are different token sequences of one shape.
#[test]
fn every_object_and_player_selector_reaches_the_learning_tokens() {
    for selector in selector_witnesses() {
        let name = selector_token(&selector);
        let tokens = tokens_of(&spell(vec![Effect::tap(selector)]));
        assert!(
            tokens.contains(&(TokenKind::Variant, name_value(name))),
            "{name}"
        );
    }
    // Witness the layer-only selector on its own.
    let affected = ObjectSelector::Affected;
    let tokens = rules_tokens_unchecked(&affected, default_content_pack()).unwrap();
    assert!(tokens.contains(&(
        TokenKind::Variant as u16,
        name_value(selector_token(&affected)),
    )));

    for player in player_selector_witnesses() {
        let name = player_selector_token(&player);
        let effect = Effect::Move {
            unrevealed: false,
            face_down: false,
            cloaked: false,
            shuffled: false,
            library_end: None,
            library_depth: None,
            what: ObjectSelector::Moved,
            to: ZoneType::Battlefield,
            tapped: false,
            transformed: false,
            attacking: false,
            under: Some(EntersUnder::Player(player)),
            with_counters: Vec::new(),
            entry_modifications: Vec::new(),
            linked: None,
            optional: false,
            attacking_player: None,
            attach_to: None,
        };
        assert!(
            tokens_of(&spell(vec![effect])).contains(&(TokenKind::Variant, name_value(name))),
            "{name}"
        );
    }
    for linked in [
        LinkedExile::WithSource,
        LinkedExile::UntilSourceLeaves,
        LinkedExile::Champion,
        LinkedExile::UntilOpponentBecomesMonarch,
    ] {
        let effect = Effect::exile_linked(ObjectSelector::This, linked);
        let name = format!("LinkedExile::{linked:?}");
        assert!(tokens_of(&spell(vec![effect])).contains(&(TokenKind::Variant, name_value(&name))));
    }
    let this = tokens_of(&spell(vec![Effect::exile(ObjectSelector::This)]));
    let attached = tokens_of(&spell(vec![Effect::exile(ObjectSelector::Attached)]));
    assert_ne!(this, attached);
    assert_eq!(this.len(), attached.len(), "the verb's shape is shared");
}

#[test]
fn every_target_relation_reaches_the_learning_tokens() {
    for relation in [
        TargetRelation::DistinctFromEarlier,
        TargetRelation::AttachedToEarlier(0),
        TargetRelation::DifferentControllerFrom(0),
        TargetRelation::OwnedByEarlier(0),
    ] {
        let name = format!("TargetRelation::{relation:?}");
        let name = name.split('(').next().unwrap();
        let clause = Effect::TargetClause {
            requirement: Box::new(TargetRequirement {
                relation: Some(relation),
                ..TargetRequirement::one(TargetSpec::creature())
            }),
            effects: vec![Effect::gain_life(1)],
        };
        assert!(
            tokens_of(&spell(vec![clause])).contains(&(TokenKind::Variant, name_value(name))),
            "{name}"
        );
    }
    let loaming = tokens_of(&card_definition("Loaming Shaman"));
    for name in [
        "TargetRelation::OwnedByEarlier",
        "Effect::ShuffleIntoLibrary",
    ] {
        assert!(loaming.contains(&(TokenKind::Variant, name_value(name))));
    }
}

// ---------------------------------------------------------------------------
// (b) Directed: each mechanic moves its named field or token.

#[test]
fn printed_and_granted_keywords_reach_the_viewer_and_learning_tokens() {
    let (base_game, ogre) = ogre_game();
    let visible = |game: &Game| {
        visible_permanent(game, &Observation::for_player(game, PlayerId(0)), ogre)
            .characteristics
            .keywords
    };
    let bare = tokens_of(&ObjectDefinition::face(PrintedCharacteristics {
        name: "Gray Ogre".into(),
        ..Default::default()
    }));
    for keyword in Keyword::ALL {
        let name = keyword.name();
        let keywords = Keywords::of(&[keyword]);

        let mut granted = base_game.clone();
        let affected = granted.affected_permanent(ogre).unwrap();
        granted.apply_continuous(
            None,
            PlayerId(0),
            [affected],
            Modification::AddKeywords(keywords),
            EffectDuration::EndOfTurn,
        );
        let mut printed = base_game.clone();
        let object = printed.state.permanents[ogre].as_ref().unwrap().object;
        printed.state[object].keywords = keywords;
        assert!(!visible(&base_game).has(keyword), "{name}");
        assert!(visible(&granted).has(keyword), "{name}");
        assert!(visible(&printed).has(keyword), "{name}");

        let definition = ObjectDefinition::face(PrintedCharacteristics {
            name: "Gray Ogre".into(),
            keywords,
            ..Default::default()
        });
        let keyword_token = (TokenKind::Variant, name_value(&format!("Keyword::{name}")));
        let tokens = tokens_of(&definition);
        let at = tokens
            .iter()
            .position(|token| *token == (TokenKind::Field, name_value("keywords")))
            .unwrap();
        assert_eq!(
            &tokens[at + 1..at + 4],
            [
                (TokenKind::Structure, name_value("[")),
                keyword_token,
                (TokenKind::Structure, name_value("/[")),
            ],
            "{name}"
        );
        assert!(!bare.contains(&keyword_token), "{name}");
    }
}

#[test]
fn activation_timing_reaches_the_activated_ability_tokens() {
    for (restrictions, field, absent) in [
        (
            ActivationRestrictions::sorcery(),
            "sorcery_timing",
            "instant_timing",
        ),
        (
            ActivationRestrictions::instant(),
            "instant_timing",
            "sorcery_timing",
        ),
    ] {
        let definition = ObjectDefinition::face(PrintedCharacteristics {
            name: "Gray Ogre".into(),
            activated_abilities: vec![ActivatedAbilityDefinition {
                restrictions,
                effects: vec![Effect::surveil(1)].into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        let tokens = tokens_of(&definition);
        let at = tokens
            .iter()
            .position(|token| *token == (TokenKind::Field, name_value(field)))
            .expect("timing token");
        assert_eq!(tokens[at + 1], (TokenKind::Boolean, 1));
        assert!(!tokens.contains(&(TokenKind::Field, name_value(absent))));
    }
}

#[test]
fn an_uncopiable_ability_reaches_the_activated_ability_tokens() {
    let definition = ObjectDefinition::face(PrintedCharacteristics {
        name: "Gray Ogre".into(),
        activated_abilities: vec![ActivatedAbilityDefinition {
            cant_be_copied: true,
            effects: vec![Effect::surveil(1)].into(),
            ..Default::default()
        }],
        ..Default::default()
    });
    let tokens = tokens_of(&definition);
    let at = tokens
        .iter()
        .position(|token| *token == (TokenKind::Field, name_value("cant_be_copied")))
        .expect("cant_be_copied token");
    assert_eq!(tokens[at + 1], (TokenKind::Boolean, 1));
}

#[test]
fn permanent_status_reaches_both_viewers() {
    let (base, ogre) = ogre_game();
    macro_rules! check {
        ($p:ident, $mutation:expr, $field:ident) => {{
            let mut changed = base.clone();
            let $p = changed.state.permanents[ogre].as_mut().unwrap();
            $mutation;
            for viewer in [PlayerId(0), PlayerId(1)] {
                let before = Observation::for_player(&base, viewer);
                let after = Observation::for_player(&changed, viewer);
                assert_ne!(
                    visible_permanent(&base, &before, ogre).$field,
                    visible_permanent(&changed, &after, ogre).$field,
                    stringify!($field)
                );
            }
        }};
    }
    check!(
        p,
        p.loyalty_activated_this_turn = true,
        loyalty_activated_this_turn
    );
    check!(
        p,
        p.noted_mana_types = managym::state::mana::ManaTypeSet::bit(1),
        noted_mana_types
    );
    check!(
        p,
        p.further_loyalty_activations_this_turn = 1,
        further_loyalty_activations_this_turn
    );
    check!(p, p.control_differs_from_entry = true, entry_controller_id);
    check!(p, p.tapped = !p.tapped, tapped);
    check!(
        p,
        p.without_continuous_control = !p.without_continuous_control,
        is_summoning_sick
    );
    check!(p, p.damage = 1, damage);
    check!(
        p,
        p.entry_turn = base.state.turn.turn_number,
        entered_this_turn
    );
    check!(p, p.history.record_taken(), dealt_damage_this_turn);
    check!(p, p.history.record_dealt_combat(), dealt_combat_damage);
    check!(p, p.attacking = true, attacking);
}

#[test]
fn life_mana_turn_schedule_and_history_stay_with_their_player() {
    let (mut game, _) = ogre_game();
    let before = Observation::for_player(&game, PlayerId(0));
    let player = &mut game.state.players[0];
    player.life = 7;
    player.mana_pool = Mana::parse("R").into();
    player.enduring_story = true;
    player.citys_blessing = true;
    game.state.monarch = Some(PlayerId(0));
    let turn = &mut game.state.turn;
    turn.turn_number += 1;
    turn.day_night = Some(DayNight::Night);
    let history = &mut turn.history[0];
    history.cards_drawn += 1;
    history.bent = 0b0101;
    history.attacked = true;
    history.permanents_sacrificed = 2;
    history.land_entered = true;
    turn.extra_turns
        .push(managym::flow::turn::ExtraTurn::plain(PlayerId(0)));
    turn.push_additional_combat(managym::flow::turn::AdditionalCombat::default());
    turn.additional_upkeep_steps = 1;
    turn.add_steps(AdditionalStep::UpkeepAfterPhase, 2);
    turn.additional_end_steps = 1;
    for viewer in [0, 1] {
        let view = Observation::for_player(&game, PlayerId(viewer));
        assert_eq!(view.turn.turn_number, before.turn.turn_number + 1);
        assert_eq!(view.turn.day_night, Some(DayNight::Night));
        let [player, other] = if viewer == 0 {
            [&view.agent, &view.opponent]
        } else {
            [&view.opponent, &view.agent]
        };
        assert_eq!(player.additional_upkeep_steps, 3);
        assert_eq!(other.additional_upkeep_steps, 0);
        assert_eq!(player.life, 7);
        assert_eq!(player.mana, [0, 0, 0, 1, 0, 0]);
        assert!(player.enduring_story);
        assert!(player.citys_blessing);
        assert!(player.monarch);
        assert!(!other.monarch);
        assert_eq!(player.turn_history, game.state.turn.history[0]);
        assert_eq!(other.turn_history, before.opponent.turn_history);
        assert_eq!(
            (
                player.extra_turns,
                player.additional_combats,
                player.additional_end_steps
            ),
            (1, 1, 1)
        );
        assert_eq!(
            (
                other.extra_turns,
                other.additional_combats,
                other.additional_end_steps
            ),
            (0, 0, 0)
        );
    }
}

#[test]
fn opponent_hidden_cards_do_not_reach_the_viewer() {
    let game = |opponent: &[(&str, usize)]| {
        Game::new(
            vec![
                PlayerConfig::new("agent", deck(&[("Gray Ogre", 4), ("Mountain", 36)])),
                PlayerConfig::new("opponent", deck(opponent)),
            ],
            11,
            false,
        )
    };
    let mountains = game(&[("Mountain", 40)]);
    let ogres = game(&[("Gray Ogre", 20), ("Mountain", 20)]);
    let hand = |game: &Game| {
        let mut names = game
            .state
            .zones
            .zone_objects(ZoneType::Hand, PlayerId(1))
            .iter()
            .map(|object| game.state[*object].name.to_string())
            .collect::<Vec<_>>();
        names.sort();
        names
    };
    assert_ne!(hand(&mountains), hand(&ogres), "the hidden hands differ");
    let view = |game: &Game| Observation::for_player(game, PlayerId(0));
    let (left, right) = (view(&mountains), view(&ogres));
    assert_eq!(left.agent, right.agent);
    assert_eq!(left.agent_cards, right.agent_cards);
    assert_eq!(left.opponent_cards, right.opponent_cards);
    assert_eq!(left.opponent_permanents, right.opponent_permanents);
    assert_eq!(left.opponent.zone_counts, right.opponent.zone_counts);
    assert_eq!(left.opponent.known_hand, right.opponent.known_hand);
    assert_eq!(left.opponent.known_library, right.opponent.known_library);
}

#[test]
fn adventure_learning_tokens_encode_damage_without_printed_identity() {
    let pack = default_content_pack();
    let mut card = card_definition("Smaug, the Great Calamity");
    let original = definition_tokens(&card, pack).unwrap();
    let printed = std::sync::Arc::make_mut(&mut card.printed);
    let Some(managym::state::card::InsetSpell::Adventure(spell)) = printed.inset.as_mut() else {
        panic!("Smaug has an Adventure")
    };
    let spell = std::sync::Arc::make_mut(spell);
    spell.name = "Different name".into();
    spell.text_box = "Different wording".into();
    assert_eq!(original, definition_tokens(&card, pack).unwrap());
    let printed = std::sync::Arc::make_mut(&mut card.printed);
    let Some(managym::state::card::InsetSpell::Adventure(spell)) = printed.inset.as_mut() else {
        panic!("Smaug has an Adventure")
    };
    let spell = std::sync::Arc::make_mut(spell);
    spell.spell_effects.effects_mut().unwrap()[0] =
        Effect::deal_damage(4, ObjectSelector::target(TargetSpec::creature()));
    assert_ne!(original, definition_tokens(&card, pack).unwrap());
}

#[test]
fn object_replacements_project_whose_in_printed_programs() {
    use managym::state::card::{DamageRecipient, DamageSource};

    let assert_control_scope = |card: &ObjectDefinition, variant: &str, actor: &str| {
        let expected = [
            (TokenKind::Variant, name_value(variant)),
            (TokenKind::Field, name_value("whose")),
            (TokenKind::Structure, name_value("Whose")),
            (TokenKind::Field, name_value("controlled_by")),
            (TokenKind::Variant, name_value(actor)),
            (TokenKind::Structure, name_value("/Whose")),
        ];
        assert!(
            tokens_of(card)
                .windows(expected.len())
                .any(|w| w == expected),
            "{variant} on {}",
            card.registry_name()
        );
    };
    for (name, variant, actor) in [
        ("Head of the Hunt", "ExileIfWouldDie", "Actor::Opponent"),
        (
            "Garruk, Veiled Butcher",
            "ExileIfWouldDie",
            "Actor::Opponent",
        ),
        ("The Darkness Crystal", "ExileIfWouldDie", "Actor::Opponent"),
        ("Leader, Super-Genius", "ConniveInstead", "Actor::You"),
        ("Twists and Turns", "ExploreInstead", "Actor::You"),
    ] {
        let card = card_definition(name);
        assert_control_scope(&card, &format!("ReplacementEffect::{variant}"), actor);
        let [effect] = card.printed.replacement_effects.as_slice() else {
            panic!("{name} should have one printed replacement");
        };
        let mut effect = effect.clone();
        match &mut effect {
            ReplacementEffect::ExileIfWouldDie { whose, .. }
            | ReplacementEffect::ConniveInstead { whose, .. }
            | ReplacementEffect::ExploreInstead { whose, .. } => *whose = Whose::ANY,
            _ => panic!("unexpected replacement on {name}"),
        }
        let program = serde_json::to_value(effect).unwrap();
        assert!(program[variant].get("whose").is_none(), "{name}");
    }

    for (name, variant) in [
        ("Twinflame Tyrant", "DamageSource::Matching"),
        ("Crystal Barricade", "DamageRecipient::Matching"),
    ] {
        assert_control_scope(&card_definition(name), variant, "Actor::You");
    }

    assert_eq!(
        DamageSource::matching(Whose::controlled_by(Actor::You), CardPredicate::default()),
        DamageSource::controlled_by(Actor::You),
    );
    assert_eq!(
        serde_json::to_value(DamageRecipient::player(Actor::You)).unwrap(),
        serde_json::json!({ "Matching": { "players": "You" } }),
    );
}

#[test]
fn learning_tokens_never_carry_names_or_printed_text() {
    let pack = default_content_pack();
    for (_, definition) in pack.definition_entries() {
        let tokens = definition_tokens(definition, pack).unwrap();
        for field in ["key", "scryfall_id", "name", "text_box"] {
            assert!(
                !tokens.contains(&(TokenKind::Field, name_value(field))),
                "{}: {field}",
                definition.name
            );
        }
        if !definition.text_box.is_empty() {
            assert!(!tokens.contains(&(TokenKind::Text, name_value(&definition.text_box))));
        }
    }
}

// ---------------------------------------------------------------------------
// Static abilities and additional costs.

/// The definition of the card named `name`, or of the token keyed `name`
/// (`token.*`), in the default pack.
fn card_definition(name: &str) -> ObjectDefinition {
    let pack = default_content_pack();

    let id = if name.starts_with("emblem.") {
        pack.emblem_id(name)
    } else if name.starts_with("token.") {
        pack.token_id(name)
    } else {
        pack.definition_id(name)
    }
    .unwrap_or_else(|| panic!("{name}"));
    pack.definition(id).unwrap().clone()
}

/// The source of `fn name(` through the next top-level `fn` in `source`.
fn function_body<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let signature = format!("fn {name}(");
    if let Some(at) = source.find(&format!("\n{signature}")) {
        let start = at + 1;
        let end = source[start..]
            .find("\nfn ")
            .map_or(source.len(), |offset| start + offset);
        return Some(&source[start..end]);
    }
    // A test inside a top-level module shares that module's card constants
    // and setup helpers, so the module is its body.
    let test = source.find(&format!("\n    {signature}"))?;
    let start = source[..test].rfind("\nmod ")? + 1;
    let end = start + source[start..].find("\n}\n")?;
    Some(&source[start..end])
}

/// The cost a static ability gives other spells ("spells you cast have
/// delve"): its card prints that cost as much as a spell with the keyword.
fn granted_cost(ability: &StaticAbility) -> Option<&AlternativeCost> {
    match ability {
        StaticAbility::SpellsHaveAlternative { cost, .. } => Some(cost),
        _ => None,
    }
}

/// The statics an entry copy grants through its exceptions (CR 707.9b).
fn copy_exception_statics(
    effect: &managym::state::card::ReplacementEffect,
) -> impl Iterator<Item = &StaticAbility> {
    let exceptions = match effect {
        managym::state::card::ReplacementEffect::EntersAsCopy { exceptions, .. } => &exceptions[..],
        _ => &[],
    };
    exceptions.iter().filter_map(|exception| match exception {
        CopyException::GrantStatic(granted) | CopyException::GrantStaticIfAbsent(granted) => {
            Some(&**granted)
        }
        _ => None,
    })
}

/// The statics a card's continuous statics grant (Lord of Atlantis's islandwalk).
fn continuously_granted_statics(ability: &StaticAbility) -> impl Iterator<Item = &StaticAbility> {
    let modifications = match ability {
        StaticAbility::Continuous(continuous) => &continuous.modifications[..],
        _ => &[],
    };
    modifications
        .iter()
        .filter_map(|modification| match modification {
            Modification::GrantStatic(granted) => Some(&**granted),
            _ => None,
        })
}

/// Statics only a resolving spell grants (CR 611.2c); no card prints them, so
/// only the bare-definition token check and the behavior test apply.
fn granted_by_spell_only(token: &str) -> bool {
    matches!(token, "StaticAbility::CantBeTargetedBy")
}

/// Every variant is witnessed by a real card that prints it, and that card's
/// named directed test exists in its card test file and names the card.
#[test]
fn every_static_and_cost_variant_names_a_real_card_and_its_behavior_test() {
    let statics = static_witnesses().into_iter().map(|ability| {
        let row = static_seen(&ability);
        let card = card_definition(row.card);
        // A copy exception's grant (Flesh Duplicate's vanishing) prints it too.
        let granted = granted_by_spell_only(row.token);
        let printed = granted
            || card
                .statics
                .iter()
                .chain(
                    card.split_halves()
                        .into_iter()
                        .flat_map(|(left, right)| left.statics.iter().chain(right.statics.iter())),
                )
                .chain(card.statics.iter().flat_map(continuously_granted_statics))
                .chain(
                    card.replacement_effects
                        .iter()
                        .flat_map(copy_exception_statics),
                )
                .any(|candidate| {
                    std::mem::discriminant(candidate) == std::mem::discriminant(&ability)
                });
        (row, printed)
    });
    let costs = cost_witnesses().into_iter().map(|cost| {
        let row = cost_seen(&cost);
        let card = card_definition(row.card);
        let printed = card
            .additional_costs
            .iter()
            .any(|candidate| std::mem::discriminant(candidate) == std::mem::discriminant(&cost));
        (row, printed)
    });
    let alternatives = alternative_cost_witnesses().into_iter().map(|cost| {
        let row = alternative_cost_seen(&cost);
        let card = card_definition(row.card);
        let printed = card
            .alternative_costs
            .iter()
            .chain(card.statics.iter().filter_map(granted_cost))
            .any(|candidate| std::mem::discriminant(candidate) == std::mem::discriminant(&cost));
        (row, printed)
    });
    for (row, printed) in statics.chain(costs).chain(alternatives) {
        assert!(printed, "{} does not print {}", row.card, row.token);
        let path = format!("{}/tests/cards/{}.rs", env!("CARGO_MANIFEST_DIR"), row.file);
        let source = std::fs::read_to_string(&path).unwrap();
        let body = function_body(&source, row.test)
            .unwrap_or_else(|| panic!("{path} has no test {}", row.test));
        // The test names the card itself or through a setup helper it calls.
        let card = format!("{:?}", row.card);
        let runs_card = body.contains(&card)
            || source
                .match_indices("\nfn ")
                .filter_map(|(at, _)| source[at + 4..].split('(').next())
                .any(|helper| {
                    body.contains(&format!("{helper}("))
                        && function_body(&source, helper).is_some_and(|it| it.contains(&card))
                });
        assert!(runs_card, "{} does not run {}", row.test, row.card);
        match row.seen {
            Seen::Power | Seen::Ward | Seen::Kicker => {}
            Seen::Via(place) | Seen::Actions(place) | Seen::Transient(place) => {
                assert!(!place.is_empty(), "{}", row.token)
            }
            Seen::Identity => panic!("{} is rules, not identity", row.token),
        }
    }
}

/// Each variant's token is in the real card's tokens, and removing the
/// ability from the card removes the token and changes the card's tokens.
#[test]
fn every_static_and_cost_variant_reaches_the_learning_tokens() {
    let variant = |name: &str| (TokenKind::Variant, name_value(name));
    for ability in static_witnesses() {
        let row = static_seen(&ability);
        let card = card_definition(row.card);
        let mut names = vec![row.token];
        if let StaticAbility::BlockRestriction(restriction) = &ability {
            names.push(block_restriction_token(&restriction.restriction));
        }
        let tokens = tokens_of(&card);
        let mut stripped = card.clone();
        let printed = Arc::make_mut(&mut stripped.printed);
        printed.statics.retain(|candidate| {
            std::mem::discriminant(candidate) != std::mem::discriminant(&ability)
        });
        if let Some(managym::state::card::InsetSpell::Split { left, right }) = &mut printed.inset {
            for half in [left, right] {
                Arc::make_mut(half).statics.retain(|candidate| {
                    std::mem::discriminant(candidate) != std::mem::discriminant(&ability)
                });
            }
        }
        for candidate in &mut printed.statics {
            if let StaticAbility::Continuous(continuous) = candidate {
                continuous.modifications.retain(|modification| {
                    !matches!(modification, Modification::GrantStatic(granted)
                        if std::mem::discriminant(&**granted) == std::mem::discriminant(&ability))
                });
            }
        }
        // A copy exception granting the same static (Sakashima) goes too.
        for effect in &mut printed.replacement_effects {
            if let managym::state::card::ReplacementEffect::EntersAsCopy { exceptions, .. } = effect
            {
                exceptions.retain(|exception| {
                    !matches!(exception, CopyException::GrantStatic(granted)
                        | CopyException::GrantStaticIfAbsent(granted)
                        if std::mem::discriminant(&**granted) == std::mem::discriminant(&ability))
                });
            }
        }
        let without = tokens_of(&stripped);
        if !granted_by_spell_only(row.token) {
            assert_ne!(tokens, without, "{}", row.card);
            for name in names {
                assert!(tokens.contains(&variant(name)), "{} lacks {name}", row.card);
                assert!(!without.contains(&variant(name)), "{name}");
            }
        }
        // The token also appears for a bare definition with only this ability.
        let bare = ObjectDefinition::face(PrintedCharacteristics {
            name: "Gray Ogre".into(),
            statics: vec![ability.clone()],
            ..Default::default()
        });
        assert!(
            tokens_of(&bare).contains(&variant(row.token)),
            "{ability:?}"
        );
    }
    for cost in cost_witnesses() {
        let row = cost_seen(&cost);
        let card = card_definition(row.card);
        let tokens = tokens_of(&card);
        let mut stripped = card.clone();
        let differs = |candidate: &AdditionalCost| {
            std::mem::discriminant(candidate) != std::mem::discriminant(&cost)
        };
        let printed = Arc::make_mut(&mut stripped.printed);
        printed.additional_costs.retain(differs);
        let without = tokens_of(&stripped);
        assert_ne!(tokens, without, "{}", row.card);
        assert!(tokens.contains(&variant(row.token)), "{}", row.card);
        assert!(!without.contains(&variant(row.token)), "{}", row.token);
    }
    for cost in alternative_cost_witnesses() {
        let row = alternative_cost_seen(&cost);
        let card = card_definition(row.card);
        let tokens = tokens_of(&card);
        let mut stripped = card.clone();
        let differs = |candidate: &AlternativeCost| {
            std::mem::discriminant(candidate) != std::mem::discriminant(&cost)
        };
        let printed = Arc::make_mut(&mut stripped.printed);
        printed.alternative_costs.retain(differs);
        printed
            .statics
            .retain(|ability| granted_cost(ability).is_none_or(|cost| differs(cost)));
        // The changed text keeps its keyword ability (CR 702.96a, 702.148a).
        if let Some(
            InsetSpell::Cleave(swapped)
            | InsetSpell::Overload(swapped)
            | InsetSpell::Bestow(swapped),
        ) = printed.inset.as_mut()
        {
            Arc::make_mut(swapped).alternative_costs.retain(differs);
        }
        let without = tokens_of(&stripped);
        assert_ne!(tokens, without, "{}", row.card);
        assert!(tokens.contains(&variant(row.token)), "{}", row.card);
        assert!(!without.contains(&variant(row.token)), "{}", row.token);
    }
}

#[test]
fn visible_statics_and_costs_change_the_ogres_characteristics() {
    let (mut base_game, ogre) = ogre_game();
    base_game
        .scenario_force_card_in_hand(PlayerId(0), "Gray Ogre")
        .unwrap();
    let hand = *base_game
        .state
        .zones
        .zone_objects(ZoneType::Hand, PlayerId(0))
        .iter()
        .find(|&&id| base_game.state[id].name == "Gray Ogre")
        .unwrap();
    let base = Observation::for_player(&base_game, PlayerId(0));
    let object = base_game.state.permanents[ogre].as_ref().unwrap().object;
    let edits = static_witnesses()
        .into_iter()
        .map(|ability| {
            let row = static_seen(&ability);
            let edit: Box<dyn Fn(&mut PrintedCharacteristics)> =
                Box::new(move |definition| definition.statics.push(ability.clone()));
            (row, edit)
        })
        .chain(cost_witnesses().into_iter().map(|cost| {
            let row = cost_seen(&cost);
            let edit: Box<dyn Fn(&mut PrintedCharacteristics)> =
                Box::new(move |definition| definition.additional_costs.push(cost.clone()));
            (row, edit)
        }))
        .chain(alternative_cost_witnesses().into_iter().map(|cost| {
            let row = alternative_cost_seen(&cost);
            let edit: Box<dyn Fn(&mut PrintedCharacteristics)> =
                Box::new(move |definition| definition.alternative_costs.push(cost.clone()));
            (row, edit)
        }));
    let mut checked = 0;
    for (row, edit) in edits {
        let mut game = base_game.clone();
        edit(
            &mut game.state[if matches!(row.seen, Seen::Kicker) {
                hand
            } else {
                object
            }],
        );
        let after = Observation::for_player(&game, PlayerId(0));
        let old = &visible_permanent(&base_game, &base, ogre).characteristics;
        let new = &visible_permanent(&game, &after, ogre).characteristics;
        match row.seen {
            Seen::Kicker => {
                let id = base_game.state[hand].id.0 as i32;
                assert_ne!(
                    listed_card(&base, id).unwrap().characteristics.kicker_cost,
                    listed_card(&after, id).unwrap().characteristics.kicker_cost,
                    "{}",
                    row.token
                );
            }
            Seen::Ward => assert_ne!(old.ward_cost, new.ward_cost),
            Seen::Power => assert_ne!(old.power, new.power),
            _ => continue,
        }
        checked += 1;
    }
    assert_eq!(checked, 4);
}

#[test]
fn no_maximum_hand_size_keeps_the_hand_through_cleanup() {
    let hand_count = |has_static: bool| {
        let mut s = ur_lessons_setup();
        let proft = put_onto_battlefield(&mut s, 0, "Proft's Eidetic Memory");
        s.pass_priority();
        resolve_top(&mut s);
        if !has_static {
            let object = card_of(&s, proft);
            move_card(&mut s, object, ZoneType::Hand);
        }
        s.game_mut().draw_cards(PlayerId(0), 5);
        s.advance_to_active_step(0, StepKind::End);
        resolve_top(&mut s);
        while s.action_space().kind == ActionSpaceKind::Discard {
            s.step_action(0);
        }
        s.advance_to_active_step(1, StepKind::Upkeep);
        let view = observe(&s, 0);
        assert!(!view.agent.no_maximum_hand_size);
        view.agent.zone_counts[ZoneType::Hand as usize]
    };
    let kept = hand_count(true);
    let discarded = hand_count(false);
    assert_eq!(discarded, 7);
    assert!(kept > discarded, "{kept} vs {discarded}");
}

/// June's conditional unblockability removes the blocks against it from the
/// defending player's action space.
#[test]
fn cant_be_blocked_if_removes_blocks_from_the_action_space() {
    let valid_actions = |draws: usize| {
        let mut s = five_color_setup(&["June, Bounty Hunter", "Callous Inspector"]);
        let june = s.force_permanent_on_battlefield(0, "June, Bounty Hunter");
        s.force_permanent_on_battlefield(1, "Callous Inspector");
        clear_summoning_sickness(&mut s, june);
        s.game_mut().draw_cards(PlayerId(0), draws);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        s.declare_attack();
        s.advance_to_active_step(0, StepKind::DeclareBlockers);
        observe(&s, 1).action_space.actions.len()
    };
    assert!(valid_actions(2) < valid_actions(0));
}

// ---------------------------------------------------------------------------
// Tokens.

/// Every `token.*` definition is a definition reference from a card that
/// creates it, and a created token's observation carries its characteristics.
#[test]
fn every_token_is_referenced_by_its_creator_and_observed_with_its_characteristics() {
    let pack = default_content_pack();
    let catalog = catalog_tokens(pack).unwrap();
    let tokens = managym_cards::token_catalog();
    assert!(!tokens.is_empty());
    for definition in tokens {
        let row = pack.token_id(definition.key).unwrap();
        let token = pack.definition(row).unwrap();
        assert!(
            token.kind == managym_state::game_object::ObjectKind::Token,
            "{}",
            token.key
        );
        // Dungeon rooms (CR 309) create tokens from the engine's room programs,
        // not from a card definition.
        if matches!(token.key, "token.skeleton_1_1_b" | "token.the_atropal") {
            continue;
        }
        let row = row.0 as i32;
        let referencing = catalog
            .definition_ref_source_tokens
            .iter()
            .zip(&catalog.definition_ref_target_rows)
            .filter(|(_, &target)| target == row)
            .count();
        assert!(
            referencing > 0,
            "{}: {referencing} creating references",
            token.key
        );

        let (mut game, ogre) = ogre_game();
        if token.types.is_enchantment() && token.subtypes.iter().any(|name| name == "Aura") {
            game.create_token_attached(token.key, PlayerId(0), ogre);
        } else {
            game.create_token(token.key, PlayerId(0));
        }
        let observation = Observation::for_player(&game, PlayerId(0));
        let slot = observation
            .agent_permanents
            .iter()
            .position(|permanent| {
                permanent.characteristics.name == token.name && permanent.is_token
            })
            .unwrap_or_else(|| panic!("{} is not observed", token.key));
        let c = &observation.agent_permanents[slot].characteristics;
        assert_eq!(c.card_types.is_creature, token.types.is_creature());
        assert_eq!(c.card_types.is_artifact, token.types.is_artifact());
        assert_eq!(
            c.keywords.has(Keyword::Flying),
            token.keywords.has(Keyword::Flying)
        );
    }
}

// ---------------------------------------------------------------------------
// Where a card row's values come from on the battlefield.

/// Where a `CardData` field reads while its card is on the battlefield (Jack
/// Heart, 2026-11-02). A layered field reads `Game::characteristics` there
/// and the printed card plus its CDAs elsewhere; a printed field never states a
/// characteristic continuous effects change. The pattern is exhaustive, so a
/// new field does not compile until it is classified.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CardSource {
    Layered,
    Printed(&'static str),
}

macro_rules! sources {
    ($ty:ident { $($field:ident => $source:expr),* $(,)? }) => {{
        #[allow(dead_code)]
        fn exhaustive(value: &$ty) {
            let $ty { $($field: _),* } = value;
        }
        vec![$((stringify!($field), $source)),*]
    }};
}

fn card_sources() -> Vec<(&'static str, CardSource)> {
    use CardSource::*;
    sources!(CharacteristicsData {
        name => Layered,
        text_box => Printed("the printed text names the definition; lost abilities are \
            PermanentData.abilities_lost"),
        power => Layered,
        printed_loyalty => Printed("starting loyalty on the copiable face"),
        printed_defense => Printed("starting defense on the copiable face"),
        toughness => Layered,
        is_legendary => Layered,
        is_ally => Layered,
        is_lesson => Layered,
        ward_cost => Layered,
        ward_life => Layered,
        ward_program => Layered,
        kicker_cost => Printed("a cost paid when casting"),
        card_types => Layered,
        keywords => Layered,
        mana_cost => Printed("a cost paid when casting; a copy carries the copied cost"),

    })
}

/// The card row of `permanent` as the viewer's JSON observation states it.
fn card_json(s: &Scenario, viewer: usize, permanent: PermanentId) -> serde_json::Value {
    let id = s.game().state[card_of(s, permanent)].id.0 as i64;
    let observation: serde_json::Value =
        serde_json::from_str(&Observation::for_player(s.game(), PlayerId(viewer)).to_json())
            .unwrap();
    let permanent_cards = ["agent_permanents", "opponent_permanents"]
        .into_iter()
        .flat_map(|rows| observation[rows].as_array().unwrap().clone())
        .map(|permanent| permanent["card"].clone());
    ["agent_cards", "opponent_cards"]
        .into_iter()
        .flat_map(|rows| observation[rows].as_array().unwrap().clone())
        .chain(permanent_cards)
        .find(|object| object["id"].as_i64() == Some(id))
        .expect("card row")
}

/// Every layered card field moves under some continuous effect while its
/// card is on the battlefield, and no printed field moves: records change
/// Gran-Gran's supertype, P/T, keywords, subtypes and types, Dragonfly
/// Swarm loses its ward, Sire of Seven Deaths its ward paid in life, and
/// Honest Work renames the Drake.
#[test]
fn layered_card_fields_read_characteristics_on_the_battlefield() {
    let mut s = five_color_setup(&[
        "Gran-Gran",
        "Dragonfly Swarm",
        "Honest Work",
        "Wind Drake",
        "Sire of Seven Deaths",
    ]);
    let gran = s.force_permanent_on_battlefield(0, "Gran-Gran");
    let swarm = s.force_permanent_on_battlefield(0, "Dragonfly Swarm");
    let drake = s.force_permanent_on_battlefield(1, "Wind Drake");
    let sire = s.force_permanent_on_battlefield(1, "Sire of Seven Deaths");
    let witnesses = [gran, swarm, drake, sire];
    let before = witnesses.map(|id| card_json(&s, 0, id));
    let gran_card = s.game().state.permanents[gran].as_ref().unwrap().object;
    s.game_mut().state[gran_card]
        .statics
        .push(StaticAbility::TypeGrant(StaticTypeGrant {
            scope: StaticScope::This,
            types: vec![CardType::Artifact, CardType::Sorcery],
            subtypes: Vec::new(),
            condition: None,
        }));
    for modification in [
        Modification::Nonlegendary,
        Modification::ModifyPt {
            power: 1,
            toughness: 1,
        },
        Modification::AddKeywords(Keywords::of(&[Keyword::Flying])),
        Modification::AddSubtypes(vec!["Lesson".into()]),
        Modification::BecomeCreature,
    ] {
        until_end_of_turn(&mut s, gran, modification);
    }
    until_end_of_turn(&mut s, swarm, Modification::LoseAllAbilities);
    until_end_of_turn(&mut s, sire, Modification::LoseAllAbilities);
    until_end_of_turn(
        &mut s,
        swarm,
        Modification::AddSubtypes(vec!["Ally".into()]),
    );
    cast(&mut s, "Honest Work");
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(drake)));
    settle(&mut s);
    let after = witnesses.map(|id| card_json(&s, 0, id));

    let mut moved = BTreeSet::new();
    for (before, after) in before.iter().zip(&after) {
        for (field, value) in before.as_object().unwrap() {
            if after[field] != *value {
                moved.insert(field.as_str());
            }
        }
    }
    for (field, source) in card_sources() {
        match source {
            CardSource::Layered => assert!(
                moved.contains(field),
                "{field} is layered, so one of these effects must move it"
            ),
            CardSource::Printed(_) => {
                assert!(!moved.contains(field), "{field} is printed by definition")
            }
        }
    }
    let swarm_row = &after[1];
    assert_eq!(
        swarm_row["ward_cost"], 0,
        "ward is an ability the record removed"
    );
    assert_eq!(swarm_row["is_ally"], true);
    assert_eq!(before[3]["ward_life"], 7);
    assert!(after[3].get("ward_life").is_none());
    let drake_row = &after[2];
    assert_eq!(drake_row["name"], "Humble Merchant");
    assert_eq!(
        (drake_row["power"].clone(), drake_row["toughness"].clone()),
        (1.into(), 1.into())
    );
}

/// Off the battlefield the row is the printed card: the same records leave a
/// card's row unchanged once it is in the graveyard.
#[test]
fn card_rows_off_the_battlefield_read_the_printed_card() {
    let mut s = five_color_setup(&["Gran-Gran"]);
    let gran = s.force_permanent_on_battlefield(0, "Gran-Gran");
    let object = card_of(&s, gran);
    assert!(s.game().state[object].is_legendary());
    until_end_of_turn(&mut s, gran, Modification::Nonlegendary);
    assert_eq!(card_json(&s, 0, gran)["is_legendary"], false);
    let object = move_card(&mut s, object, ZoneType::Graveyard);
    let id = s.game().state[object].id.0 as i32;
    let observation = Observation::for_player(s.game(), PlayerId(0));
    let row = observation
        .agent_cards
        .iter()
        .find(|row| row.id == id)
        .unwrap();
    assert_eq!(row.zone, ZoneType::Graveyard);
    assert!(
        row.is_legendary,
        "printed again once it has left the battlefield"
    );
}

/// A `Nonlegendary` record outside a copy (CR 205.4): the legend rule
/// spares the permanent and its legendary flag clears, both from
/// `Characteristics::is_legendary`.
#[test]
fn a_nonlegendary_record_clears_the_legend_rule_and_legendary_flag_together() {
    let mut s = ur_lessons_setup();
    let first = put_onto_battlefield(&mut s, 0, "Gran-Gran");
    assert!(
        visible_permanent(s.game(), &observe(&s, 0), first)
            .characteristics
            .is_legendary
    );
    until_end_of_turn(&mut s, first, Modification::Nonlegendary);
    assert!(!s.game().characteristics(first).is_legendary);
    assert!(
        !visible_permanent(s.game(), &observe(&s, 0), first)
            .characteristics
            .is_legendary
    );
    let second = put_onto_battlefield(&mut s, 0, "Gran-Gran");
    s.pass_priority();
    assert_ne!(s.action_space().kind, ActionSpaceKind::LegendRule);
    for id in [first, second] {
        assert_eq!(zone_of(&s, card_of(&s, id)), Some(ZoneType::Battlefield));
    }
}

// ---------------------------------------------------------------------------
// Directed states
// ---------------------------------------------------------------------------

/// Record a continuous effect on `affected`, as a resolving spell would.
fn apply(s: &mut Scenario, affected: Affected, modification: Modification) {
    s.game_mut().apply_continuous(
        None,
        PlayerId(0),
        [affected],
        modification,
        EffectDuration::EndOfTurn,
    );
}

fn on_permanent(s: &Scenario, id: PermanentId) -> Affected {
    s.game().affected_permanent(id).expect("on the battlefield")
}

#[test]
fn qualified_abilities_and_player_hexproof_reach_both_viewers() {
    let mut s = five_color_setup(&[
        "Knight of Grace",
        "Progenitus",
        "Crystal Barricade",
        "Katilda, Dawnhart Martyr",
    ]);
    let knight = s.force_permanent_on_battlefield(0, "Knight of Grace");
    let hydra = s.force_permanent_on_battlefield(1, "Progenitus");
    let katilda = s.force_permanent_on_battlefield(0, "Katilda, Dawnhart Martyr");
    s.force_permanent_on_battlefield(1, "Crystal Barricade");
    for viewer in 0..2 {
        let view = observe(&s, viewer);
        assert_eq!(view.agent.hexproof, viewer == 1);
        assert_eq!(view.opponent.hexproof, viewer == 0);
        assert_eq!(
            visible_permanent(s.game(), &view, knight).hexproof_from,
            ["black"]
        );
        assert_eq!(
            visible_permanent(s.game(), &view, hydra).protection_from,
            ["everything"]
        );
        assert_eq!(
            visible_permanent(s.game(), &view, katilda).protection_from,
            ["Vampire"]
        );
    }
}

/// CR 115.9: a permanent's own "can't be the target of [quality] spells or
/// abilities your opponents control" reaches both viewers' permanent data.
#[test]
fn thrun_cant_be_targeted_by_reaches_both_viewers() {
    let mut s = five_color_setup(&["Thrun, Breaker of Silence"]);
    let thrun = s.force_permanent_on_battlefield(0, "Thrun, Breaker of Silence");
    for viewer in 0..2 {
        let view = observe(&s, viewer);
        assert_eq!(
            visible_permanent(s.game(), &view, thrun).cant_be_targeted_by,
            ["nongreen, opponents only"]
        );
    }
}

/// CR 702.16a, 102.2: a bound seat keeps its identity on the wire, so one
/// board read by either viewer names the same public player id.
#[test]
fn true_name_nemesis_names_the_chosen_seat_for_both_viewers() {
    use crate::support::play::{cast, choose_mode, resolve_top, spend_colorless};

    for choice in 0..2usize {
        let mut s = five_color_setup(&["True-Name Nemesis"]);
        cast(&mut s, "True-Name Nemesis");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        choose_mode(&mut s, choice);
        let nemesis = s.battlefield_permanents_named(0, "True-Name Nemesis")[0];
        let chosen = s.game().state.players[choice].id.0;
        for viewer in 0..2 {
            let view = observe(&s, viewer);
            assert_eq!(
                visible_permanent(s.game(), &view, nemesis).protection_from,
                [format!("player {chosen}")]
            );
        }
    }
}

/// CR 115.9, 102.2: Vines of Vastwood's grant names the caster's opponents by
/// the caster's public player id for both viewers.
#[test]
fn vines_of_vastwood_names_the_casters_opponents_for_both_viewers() {
    use crate::support::play::{cast, settle, spend_colorless};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Vines of Vastwood", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Vines of Vastwood");
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    let caster = s.game().state.players[0].id.0;
    for viewer in 0..2 {
        let view = observe(&s, viewer);
        assert_eq!(
            visible_permanent(s.game(), &view, ogre).cant_be_targeted_by,
            [format!("opponents of player {caster}")]
        );
    }
}

/// CR 615.1: Dromoka's Command's first bullet names the targeted spell as the
/// prevented damage source for both viewers, after the spell has resolved.
#[test]
fn dromokas_command_shield_names_the_targeted_spell_for_both_viewers() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{
            cast, cast_card, choose_mode, resolve_everything, spend_colorless, target_opponent,
        },
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Dromoka's Command", "Lightning Bolt", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    spend_colorless(&mut s);
    let bolt = s.game().state.stack_objects.last().unwrap().as_target();
    let card = force_new_card_in_hand(&mut s, 0, "Dromoka's Command");
    cast_card(&mut s, card);
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 2);
    assert!(s.choose_target(bolt));
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_everything(&mut s);
    for viewer in 0..2 {
        let shared = observe(&s, viewer).shared_effects.unwrap();
        let described: Vec<_> = shared
            .iter()
            .filter_map(|shared| shared.effect.description.as_deref())
            .collect();
        assert_eq!(
            described,
            ["Prevent all damage Lightning Bolt would deal"],
            "viewer {viewer}"
        );
    }
}

/// Gray Ogres for both players, tapped, in player 0's main phase.
fn ogre_state() -> (Scenario, PermanentId) {
    let mut s = five_color_unfunded_setup(&["Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
    (s, ogre)
}

#[test]
fn poison_counters_join_the_affected_player_for_both_viewers() {
    let (mut s, _) = ogre_state();
    s.game_mut().state.players[1]
        .counters
        .change(CounterKind::Poison, 8);
    for viewer in [0, 1] {
        let view = observe(&s, viewer);
        for player in [&view.agent, &view.opponent] {
            assert_eq!(
                player.counters.get("poison").copied(),
                (player.player_index == 1).then_some(8)
            );
        }
    }
}

#[test]
fn every_counter_kind_is_visible_on_the_affected_permanent() {
    for kind in CounterKind::ALL {
        let (mut s, ogre) = ogre_state();
        s.game_mut().state.permanents[ogre]
            .as_mut()
            .unwrap()
            .change_counters(kind, 1);
        for viewer in [0, 1] {
            let view = observe(&s, viewer);
            let p = visible_permanent(s.game(), &view, ogre);
            if kind == CounterKind::PlusOnePlusOne {
                assert_eq!(p.plus1_counters, 1);
            } else {
                assert_eq!(p.counters.get(kind.name()), Some(&1), "{kind:?}");
            }
            if let Some(keyword) = kind.keyword() {
                assert!(p.characteristics.keywords.has(keyword), "{kind:?}");
            }
        }
    }
}

#[test]
fn a_counter_put_this_turn_records_which_player_put_it() {
    let (mut s, ogre) = ogre_state();
    let object = s.game().permanent_object(ogre).unwrap();
    assert!(visible_permanent(s.game(), &observe(&s, 0), ogre)
        .counters_put_this_turn
        .is_empty());
    s.game_mut()
        .state
        .turn
        .record_counter_put(object, PlayerId(1), CounterKind::Lore);
    for viewer in [0, 1] {
        let view = observe(&s, viewer);
        let p = visible_permanent(s.game(), &view, ogre);
        assert_eq!(p.counters_put_this_turn, ["lore"]);
        assert!(p.opponent_counters_put_this_turn.is_empty());
    }
}

fn equipped(on_first: bool) -> (Scenario, PermanentId, [PermanentId; 2]) {
    let mut s = five_color_unfunded_setup(&["Trusty Boomerang", "Gray Ogre"]);
    let first = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let boomerang = s.force_permanent_on_battlefield(0, "Trusty Boomerang");
    let host = s
        .game()
        .permanent_object(if on_first { first } else { second });
    s.game_mut().state.permanents[boomerang]
        .as_mut()
        .unwrap()
        .attached_to = host.map(managym::state::game_object::AttachmentTarget::Permanent);
    (s, boomerang, [first, second])
}

/// Curse of Hospitality enchanting `seat`.
fn cursed(seat: usize) -> (Scenario, PermanentId) {
    let mut s = five_color_unfunded_setup(&["Curse of Hospitality"]);
    let curse = s.force_permanent_on_battlefield(0, "Curse of Hospitality");
    s.game_mut().state.permanents[curse]
        .as_mut()
        .unwrap()
        .attached_to = Some(managym::state::game_object::AttachmentTarget::of_player(
        PlayerId(seat),
    ));
    (s, curse)
}

#[test]
fn a_curse_on_the_viewer_differs_from_a_curse_on_the_opponent() {
    for seat in [0, 1] {
        let (s, curse) = cursed(seat);
        for viewer in [0, 1] {
            let view = observe(&s, viewer);
            let target = if seat == viewer {
                &view.agent
            } else {
                &view.opponent
            };
            assert_eq!(
                visible_permanent(s.game(), &view, curse).attached_to,
                Some(target.id)
            );
        }
    }
}

#[test]
fn equipment_on_one_creature_differs_from_equipment_on_another() {
    for first in [true, false] {
        let (s, boomerang, creatures) = equipped(first);
        let view = observe(&s, 0);
        let target = creatures[usize::from(!first)];
        assert_eq!(
            visible_permanent(s.game(), &view, boomerang).attached_to,
            Some(visible_permanent(s.game(), &view, target).id)
        );
    }
}

fn united_front_with_x(x: usize) -> Scenario {
    let mut s = five_color_setup(&["United Front", "Gray Ogre"]);
    s.set_player_mana_pool(0, &format!("{x}WW"));
    cast(&mut s, "United Front");
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    choose_mode(&mut s, x);
    s
}

#[test]
fn stack_x_one_and_three_differ() {
    let one = united_front_with_x(1);
    let three = united_front_with_x(3);
    for viewer in [0, 1] {
        let x = |s: &Scenario| observe(s, viewer).stack_objects[0].x;
        assert_eq!((x(&one), x(&three)), (1, 3));
    }
}

#[test]
fn announced_x_offers_carry_their_value() {
    let mut s = five_color_setup(&["United Front", "Gray Ogre"]);
    s.set_player_mana_pool(0, "3WW");
    assert!(observe(&s, 0)
        .action_space
        .actions
        .iter()
        .all(|offer| !offer.announces_x));
    cast(&mut s, "United Front");
    let observation = Observation::for_player(s.game(), PlayerId(0));
    let offers = &observation.action_space.actions;
    assert!(offers.len() > 1 && offers.iter().all(|offer| offer.announces_x));
    for offer in offers {
        let mode = offer.mode_index.expect("an X offer has its value");
        assert_eq!(offer.description, Some(format!("X = {mode}")));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TophState {
    Absent,
    Present,
    Abilityless,
}

fn tile_beside(toph: TophState) -> (Scenario, PermanentId) {
    let mut s = five_color_unfunded_setup(&["Toph, the First Metalbender", "White Lotus Tile"]);
    let tile = s.force_permanent_on_battlefield(0, "White Lotus Tile");
    if toph != TophState::Absent {
        let permanent = s.force_permanent_on_battlefield(0, "Toph, the First Metalbender");
        if toph == TophState::Abilityless {
            let affected = on_permanent(&s, permanent);
            apply(&mut s, affected, Modification::LoseAllAbilities);
        }
    }
    (s, tile)
}

/// A granted land type sets both the permanent's land flag and its granted-land flag. Removing Toph's abilities in layer 6 cannot undo the type effect
/// that already applied in layer 4 (CR 613.6).
#[test]
fn a_toph_granted_land_sets_the_permanents_land_and_granted_flags() {
    let (plain, tile) = tile_beside(TophState::Absent);
    let (granted, _) = tile_beside(TophState::Present);
    let (abilityless, _) = tile_beside(TophState::Abilityless);
    for (s, expected) in [(&plain, false), (&granted, true), (&abilityless, true)] {
        let view = observe(s, 0);
        let p = visible_permanent(s.game(), &view, tile);
        assert_eq!(p.characteristics.card_types.is_land, expected);
        assert_eq!(p.is_granted_land, expected);
    }
}

#[test]
fn granted_firebending_reaches_the_permanent_and_shared_effect() {
    let (mut s, ogre) = ogre_state();
    let affected = on_permanent(&s, ogre);
    apply(&mut s, affected, Modification::Firebending(4));
    let view = observe(&s, 0);
    assert_eq!(
        visible_permanent(s.game(), &view, ogre).granted_firebending,
        4
    );
    assert_eq!(effect(&view, "Firebending").amount, Some(4));
}

#[test]
fn entry_choice_is_public_in_permanent_facts_and_printed_rules() {
    use managym::state::permanent::{Parity, ValueChoice};
    for (card, choice, expected, rule) in [
        (
            "Heraldic Banner",
            "Green",
            ValueChoice::Color(Color::Green),
            "EntryChoiceKind::Color",
        ),
        (
            "Adaptive Automaton",
            "Atog",
            ValueChoice::CreatureType("Atog".into()),
            "EntryChoiceKind::CreatureType",
        ),
        (
            "Sorcerous Spyglass",
            "Forest",
            ValueChoice::CardName("Forest".into()),
            "Restriction::CantActivateNonmanaAbilities",
        ),
        (
            "Lost Order of Jarkeld",
            "opponent",
            ValueChoice::Opponent(PlayerId(1)),
            "EntryChoiceKind::Opponent",
        ),
        (
            "Gollum, Riddle Master",
            "even",
            ValueChoice::Parity(Parity::Even),
            "EntryChoiceKind::Parity",
        ),
    ] {
        let mut s = five_color_setup(&[card]);
        cast(&mut s, card);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        for frame in &Observation::for_player(s.game(), PlayerId(0)).continuation {
            assert_execution_tokens_registered(frame);
        }
        crate::support::play::choose_entry_value(&mut s, choice);
        let id = s.battlefield_permanents_named(0, card)[0];
        for viewer in [0, 1] {
            assert_eq!(
                visible_permanent(s.game(), &observe(&s, viewer), id)
                    .chosen
                    .as_ref(),
                Some(&expected)
            );
        }
        let tokens = tokens_of(&card_definition(card));
        for name in ["ReplacementEffect::AsEntersChoose", rule] {
            assert!(
                tokens.contains(&(TokenKind::Variant, name_value(name))),
                "{card}: {name}"
            );
        }
    }
}

#[test]
fn each_added_subtype_reaches_the_permanent() {
    for subtype in ["Elf", "Construct", "Citizen"] {
        let (mut changed, ogre) = ogre_state();
        let affected = on_permanent(&changed, ogre);
        apply(
            &mut changed,
            affected,
            Modification::AddSubtypes(vec![subtype.into()]),
        );
        let view = observe(&changed, 0);
        assert_eq!(
            visible_permanent(changed.game(), &view, ogre).temp_subtypes,
            [subtype]
        );
        assert_eq!(effect(&view, "AddSubtypes").subtypes, [subtype]);
    }
}

#[test]
fn honest_work_marks_set_characteristics_and_joins_the_aura_to_its_host() {
    let mut s = five_color_setup(&["Honest Work", "Wind Drake"]);
    let drake = s.force_permanent_on_battlefield(1, "Wind Drake");
    let before = observe(&s, 0);
    assert_eq!(visible_permanent(s.game(), &before, drake).name, None);
    assert_eq!(
        visible_permanent(s.game(), &before, drake).creature_types,
        None
    );
    s.set_player_mana_pool(0, "U");
    cast(&mut s, "Honest Work");
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(drake)));
    settle(&mut s);
    let work = s.battlefield_permanents_named(0, "Honest Work")[0];
    let view = observe(&s, 0);
    let host = visible_permanent(s.game(), &view, drake);
    assert_eq!(host.name.as_deref(), Some("Humble Merchant"));
    assert_eq!(host.creature_types.as_ref().unwrap(), &["Citizen"]);
    assert_eq!(
        visible_permanent(s.game(), &view, work).attached_to,
        Some(host.id)
    );
}

#[test]
fn set_name_and_set_creature_types_reach_the_viewer_independently() {
    for (aura, name, subtype) in [
        (
            "Witness Protection",
            Some("Legitimate Businessperson"),
            "Citizen",
        ),
        ("Eaten by Piranhas", None, "Skeleton"),
    ] {
        let mut s = five_color_setup(&[aura, "Juggernaut"]);
        let juggernaut = s.force_permanent_on_battlefield(1, "Juggernaut");
        cast(&mut s, aura);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(juggernaut)));
        settle(&mut s);
        let view = observe(&s, 0);
        let creature = visible_permanent(s.game(), &view, juggernaut);
        assert_eq!(creature.name.as_deref(), name);
        assert_eq!(creature.creature_types.as_ref().unwrap(), &[subtype]);
    }
}

#[test]
fn lo_and_li_grant_lifelink_to_a_lesson_on_the_stack() {
    let lesson = |with_lo_and_li: bool| {
        let mut s = five_color_unfunded_setup(&[
            "Lo and Li, Twin Tutors",
            "Firebending Lesson",
            "Gray Ogre",
        ]);
        if with_lo_and_li {
            s.force_permanent_on_battlefield(0, "Lo and Li, Twin Tutors");
        }
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Firebending Lesson");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(ogre)));
        observe(&s, 1).stack_objects[0]
            .granted_keywords
            .is_some_and(|keys| keys.has(Keyword::Lifelink))
    };
    assert!(lesson(true));
    assert!(!lesson(false));
}

#[test]
fn every_delayed_trigger_event_has_its_own_viewer_code() {
    let watched = managym::state::zone::ZoneManager::default().allocate();
    let events =
        [
            DelayedTriggerEvent::Leaves {
                watched,
                or_exiled: false,
                controller: Actor::AnyPlayer,
            },
            DelayedTriggerEvent::Leaves {
                watched,
                or_exiled: true,
                controller: Actor::AnyPlayer,
            },
            DelayedTriggerEvent::Whenever(Box::new(TriggerCondition::dies(
                TriggerSubject::matching(Actor::AnyPlayer, CardPredicate::creature(), false),
            ))),
            DelayedTriggerEvent::Whenever(Box::new(TriggerCondition::beginning_of(
                TurnStep::End,
                Actor::AnyPlayer,
            ))),
            DelayedTriggerEvent::Whenever(Box::new(TriggerCondition::beginning_of(
                TurnStep::End,
                Actor::You,
            ))),
            DelayedTriggerEvent::Whenever(Box::new(TriggerCondition::casts(
                Actor::You,
                CardPredicate::subtype("Lesson"),
            ))),
            DelayedTriggerEvent::Whenever(Box::new(TriggerCondition::beginning_of(
                TurnStep::Upkeep,
                Actor::AnyPlayer,
            ))),
            DelayedTriggerEvent::Whenever(Box::new(TriggerCondition::TappedForMana {
                subject: TriggerSubject::you_control(CardPredicate::subtype("Mountain")),
            })),
            DelayedTriggerEvent::Whenever(Box::new(TriggerCondition::TappedForMana {
                subject: TriggerSubject::any(CardPredicate::subtype("Island")),
            })),
            DelayedTriggerEvent::Whenever(Box::new(TriggerCondition::Attacks {
                subject: TriggerSubject::any(CardPredicate::creature()),
                per: Per::Batch,
                attackers: AttackSize::Any,
                attacked: Actor::Opponent,
                attacked_kind: managym::state::ability::AttackedKind::Player,
                nth: None,
            })),
            DelayedTriggerEvent::OnTurn {
                turn: 1,
                any_player: false,
                condition: Box::new(TriggerCondition::beginning_of(TurnStep::End, Actor::You)),
            },
        ];
    // Frozen viewer event codes, in the order the events are listed.
    let codes: Vec<u8> = events.iter().map(delayed_event_code).collect();
    assert_eq!(
        codes,
        [1, 2, 3, 4, 7, 5, 6, 9, MAX_DELAYED_EVENT_CODE, 8, 10]
    );
}

/// Fatal Fissure's waiting trigger is a public continuation frame for both
/// viewers — its source, controller, event, watched creature and "this turn"
/// — until it fires or ends at cleanup.
#[test]
fn a_waiting_delayed_trigger_is_observed_until_it_fires_or_expires() {
    let waiting = |s: &Scenario, viewer: usize| {
        observe(s, viewer)
            .continuation
            .into_iter()
            .find(|frame| frame.kind == 10)
    };
    let setup = || {
        let mut s = five_color_setup(&["Fatal Fissure", "Lightning Strike", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Forest");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        assert_eq!(waiting(&s, 0), None);
        cast(&mut s, "Fatal Fissure");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        (s, ogre)
    };
    let (mut s, ogre) = setup();
    let fissure = s.game().state.delayed_triggers[0].source_object();
    for viewer in [0, 1] {
        let frame = waiting(&s, viewer).expect("visible");
        assert_eq!((frame.controller, frame.decision), (0, 1));
        assert!(frame.this_turn);
        assert!(!frame.until_next_turn);
        assert!(!frame.until_end_of_next_turn);
        let watched = s.game().state.permanents[ogre].as_ref().unwrap().id.0 as i32;
        assert_eq!(frame.context.unwrap().object, Some(watched));
        assert!(frame
            .remembered
            .iter()
            .any(|reference| reference.object == Some(watched)));
        assert!(definitions_seen(&s, viewer).contains(&current_object(&s, fissure).definition_id.0));
    }
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(waiting(&s, 0), None, "ended at cleanup");

    let (mut s, ogre) = setup();
    cast(&mut s, "Lightning Strike");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert_eq!(waiting(&s, 0), None, "fired");
}

/// High Tide's waiting "whenever a player taps an Island" trigger is public to
/// both viewers, projects its definition, and ends at cleanup.
#[test]
fn a_waiting_high_tide_is_observed_by_both_viewers_until_cleanup() {
    let waiting = |s: &Scenario, viewer: usize| {
        observe(s, viewer)
            .continuation
            .into_iter()
            .find(|frame| frame.kind == 10)
    };
    let mut s = five_color_unfunded_setup(&["High Tide"]);
    let tide = force_new_card_in_hand(&mut s, 0, "High Tide");
    assert_eq!(waiting(&s, 0), None);
    s.set_player_mana_pool(0, "U");
    cast_card(&mut s, tide);
    settle(&mut s);
    for viewer in [0, 1] {
        let frame = waiting(&s, viewer).expect("visible");
        assert_eq!((frame.controller, frame.decision), (0, 11));
        assert!(frame.this_turn);
        assert!(definitions_seen(&s, viewer).contains(&current_object(&s, tide).definition_id.0));
    }
    s.advance_to_active_step(1, StepKind::Main);
    for viewer in [0, 1] {
        assert_eq!(waiting(&s, viewer), None, "ended at cleanup");
    }
}

#[test]
fn creature_death_counts_for_the_departing_controller_in_either_view() {
    let (mut game, ogre) = ogre_game();
    let permanent = game.state.permanents[ogre].as_ref().unwrap();
    let controller = permanent.controller.0;
    game.move_object(permanent.object, ZoneType::Graveyard);
    for viewer in 0..2 {
        let view = Observation::for_player(&game, PlayerId(viewer));
        for player in [&view.agent, &view.opponent] {
            assert_eq!(
                player.turn_history.creatures_died,
                u16::from(player.player_index == controller as i32)
            );
        }
    }
}

#[test]
fn turn_number_and_seat_reach_the_player_rows() {
    let mut s = five_color_unfunded_setup(&[]);
    let turn = |s: &Scenario, viewer: usize| {
        let view = observe(s, viewer);
        (
            view.turn.turn_number,
            view.agent.player_index,
            view.opponent.player_index,
        )
    };
    let first = s.game().state.turn.turn_number;
    assert_eq!(turn(&s, 0), (first, 0, 1));
    assert_eq!(turn(&s, 1).1, 1, "seat 1 is on the draw");
    s.advance_to_active_step(1, StepKind::Main);
    assert_ne!(turn(&s, 0).0, first, "a new turn");
}

// ---------------------------------------------------------------------------
// Viewer safety
// ---------------------------------------------------------------------------

fn definitions_seen(s: &Scenario, viewer: usize) -> BTreeSet<u32> {
    let view = observe(s, viewer);
    let mut seen: BTreeSet<_> = view
        .object_records()
        .filter_map(|object| u32::try_from(object.registry_key).ok())
        .collect();
    for player in [&view.agent, &view.opponent] {
        seen.extend(player.known_hand.keys().copied());
        seen.extend(player.known_library.values().copied());
    }
    for frame in &view.continuation {
        for reference in std::iter::once(&frame.source)
            .chain(&frame.context)
            .chain(&frame.sacrifice)
            .chain(&frame.inherited_from)
            .chain(&frame.remembered)
            .chain(&frame.effect_execution_references)
            .chain(frame.targets.iter().map(|target| &target.reference))
        {
            seen.extend(reference.definition);
        }
        seen.extend(
            frame
                .program
                .iter()
                .chain(&frame.effect_execution)
                .filter_map(|&(kind, value)| {
                    (kind == TokenKind::DefinitionRef as u16).then_some(value as u32)
                }),
        );
    }
    seen
}

#[test]
fn foretold_and_hand_cards_never_reach_the_opponent() {
    let mut s = five_color_setup(&["Sozin's Comet", "United Front"]);
    let comet = library_card(&s, 0, "Sozin's Comet");
    let comet = move_card(&mut s, comet, ZoneType::Hand);
    let front = move_to_hand(&mut s, "United Front");
    s.set_player_mana_pool(0, "3");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::Foretell { object, .. } if *object == comet),
    );
    assert_eq!(zone_of(&s, comet), Some(ZoneType::Exile));
    let hidden = [comet, front].map(|object| current_object(&s, object).definition_id.0);

    let face_down = observe(&s, 0)
        .agent_cards
        .iter()
        .flat_map(|card| &card.cast_permissions)
        .filter(|p| p.foretold)
        .count();
    assert_eq!(face_down, 1, "its owner sees the foretold card");
    for definition in hidden {
        assert!(definitions_seen(&s, 0).contains(&definition));
        assert!(
            !definitions_seen(&s, 1).contains(&definition),
            "definition {definition} leaks to the opponent"
        );
    }
    assert!(!observe(&s, 1)
        .opponent_cards
        .iter()
        .flat_map(|card| &card.cast_permissions)
        .any(|p| p.foretold));
}

// ---------------------------------------------------------------------------
// Combat, lost abilities, used activations and player state
// ---------------------------------------------------------------------------

/// Two ogres for player 1 and one for player 0, in player 0's main phase.
fn combat_state() -> (Scenario, PermanentId, [PermanentId; 2]) {
    let mut s = five_color_unfunded_setup(&["Gray Ogre"]);
    let blocker = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let first = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(1, "Gray Ogre");
    (s, blocker, [first, second])
}

fn declare(
    s: &mut Scenario,
    attackers: &[PermanentId],
    blocks: Option<(PermanentId, PermanentId)>,
) {
    for attacker in attackers {
        s.game_mut().state.permanents[*attacker]
            .as_mut()
            .unwrap()
            .attacking = true;
    }
    s.game_mut().state.combat = Some(Box::new(managym::flow::combat::CombatState {
        attack_targets: attackers
            .iter()
            .map(|&id| {
                (
                    id,
                    Some(managym::flow::combat::AttackTarget::Player(PlayerId(0))),
                )
            })
            .collect(),
        attacker_to_blockers: blocks
            .map(|(attacker, blocker)| (attacker, vec![blocker]))
            .into_iter()
            .collect(),
        blocked: blocks.map(|(attacker, _)| attacker).into_iter().collect(),
        ..Default::default()
    }));
}

#[test]
fn attacking_creatures_differ_from_idle_ones() {
    let (idle, _, [first, _]) = combat_state();
    let (mut attacking, ..) = combat_state();
    declare(&mut attacking, &[first], None);
    assert!(!observed(&idle, first).attacking);
    assert!(observed(&attacking, first).attacking);
}

#[test]
fn blocking_one_attacker_differs_from_blocking_another() {
    let (mut on_first, blocker, [first, second]) = combat_state();
    let (mut on_second, ..) = combat_state();
    declare(&mut on_first, &[first, second], Some((first, blocker)));
    declare(&mut on_second, &[first, second], Some((second, blocker)));
    for (s, blocked, free) in [(&on_first, first, second), (&on_second, second, first)] {
        let view = observe(s, 0);
        let attacker = visible_permanent(s.game(), &view, blocked);
        assert!(attacker.blocked);
        assert!(!visible_permanent(s.game(), &view, free).blocked);
        assert_eq!(
            visible_permanent(s.game(), &view, blocker).blocking,
            Some(attacker.id)
        );
    }
}

#[test]
fn a_creature_that_lost_its_abilities_differs() {
    let (baseline, ogre) = ogre_state();
    let (mut changed, _) = ogre_state();
    let affected = on_permanent(&changed, ogre);
    apply(&mut changed, affected, Modification::LoseAllAbilities);
    assert!(!observed(&baseline, ogre).abilities_lost);
    assert!(observed(&changed, ogre).abilities_lost);
}

fn mai(exhausted: bool) -> (Scenario, PermanentId) {
    let mut s = five_color_unfunded_setup(&["Mai, Jaded Edge"]);
    let mai = s.force_permanent_on_battlefield(1, "Mai, Jaded Edge");
    if exhausted {
        let object = &s.game().state[card_of(&s, mai)];
        let face = object.definition_id;
        let ability = object.activated_abilities[0].clone();
        s.game_mut().state.permanents[mai]
            .as_mut()
            .unwrap()
            .record_activation(
                (AbilitySet::Printed(face), AbilitySlot::Activated(0)),
                &ability,
            );
    }
    (s, mai)
}

#[test]
fn a_spent_exhaust_ability_differs_from_an_unused_one() {
    let (unused, mai_id) = mai(false);
    let (spent, _) = mai(true);
    let before = observed(&unused, mai_id);
    let after = observed(&spent, mai_id);
    assert!(before.used_abilities.is_empty());
    assert_eq!(before.exhausted_abilities, 0);
    assert_eq!(after.used_abilities, [0]);
    assert_eq!(after.exhausted_abilities, 1);
}

#[test]
fn kept_red_mana_and_no_hand_size_apply_only_to_the_affected_player() {
    for keep_mana in [true, false] {
        let (mut s, _) = ogre_state();
        let before = observe(&s, 0);
        let modification = if keep_mana {
            Modification::KeepUnspentMana(Color::Red)
        } else {
            Modification::MaxHandSize(MaxHandSize::Unlimited)
        };
        apply(&mut s, Affected::Player(PlayerId(1)), modification);
        let after = observe(&s, 0);
        assert_eq!(before.agent, after.agent);
        assert_eq!(after.opponent.keeps_red_mana, keep_mana);
        assert_eq!(after.opponent.no_maximum_hand_size, !keep_mana);
    }
}

// ---------------------------------------------------------------------------
// Cast permissions, restricted mana and announced X
// ---------------------------------------------------------------------------

fn object_id(s: &Scenario, object: ObjectId) -> i32 {
    current_object(s, object).id.0 as i32
}

/// Airbend's permission names the same owner and cost for both viewers.
#[test]
fn airbend_permission_reaches_both_viewers() {
    let mut s = five_color_setup(&["Airbending Lesson", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let id = object_id(&s, ogre_card);
    cast(&mut s, "Airbending Lesson");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);

    let airbender = Observation::for_player(s.game(), PlayerId(0));
    let listed = airbender
        .opponent_cards
        .iter()
        .find(|c| c.id == id)
        .expect("the exiled Ogre is public");
    let permission = listed.cast_permissions.first().expect("a permission");
    assert_eq!(permission.player_id, airbender.opponent.id);
    assert_eq!(permission.cost.as_ref().map(|c| c.mana_value), Some(2));
    assert!(airbender.to_json().contains("\"cast_permission\""));

    let owner = observe(&s, 1);
    assert_eq!(permission.player_id, owner.agent.id);
    assert_eq!(
        listed_card(&owner, id).unwrap().cast_permissions,
        listed.cast_permissions
    );
}

/// Avatar's Wrath's lock is on the restricted player's row for both viewers,
/// and the permissions it overrides stay visible.
#[test]
fn hand_only_lock_reaches_both_viewers() {
    let mut s = five_color_setup(&["Avatar's Wrath", "Gray Ogre", "Craw Wurm"]);
    let spared = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let wurm_id = object_id(&s, card_of(&s, wurm));
    assert!(observe(&s, 0).opponent.hand_only_until.is_none());
    cast(&mut s, "Avatar's Wrath");
    assert!(s.choose_target(Target::Permanent(spared)));
    settle(&mut s);

    let caster = Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(caster.opponent.hand_only_until, Some(caster.agent.id));
    assert_eq!(caster.agent.hand_only_until, None);
    let locked = observe(&s, 1);
    assert_eq!(locked.agent.hand_only_until, Some(locked.opponent.id));
    assert!(!listed_card(&locked, wurm_id)
        .unwrap()
        .cast_permissions
        .is_empty());
}

/// Restricted mana is split by what it may pay for: Jasmine Dragon Tea
/// Shop's green counts under Ally only.
#[test]
fn restricted_mana_is_encoded_by_spending_subtype() {
    let mut s = five_color_setup(&["Jasmine Dragon Tea Shop"]);
    s.allow_priority_floats();
    let shop = s.force_permanent_on_battlefield(0, "Jasmine Dragon Tea Shop");
    s.set_player_mana_pool(0, "");
    activate(&mut s, shop, 0);
    choose_mode(&mut s, 4);

    let observation = Observation::for_player(s.game(), PlayerId(0));
    let classes = &observation.agent.restricted_mana;
    assert_eq!(classes.len(), 1);
    assert_eq!(classes[0].spells, ["Ally"]);
    assert_eq!(classes[0].abilities, ["Ally"]);
    assert_eq!(classes[0].mana, [0, 0, 0, 0, 1, 0]);
}

/// Animal Attendant's mana counts as ordinary green and states its spend
/// effect as a program on its player, in catalog tokens, for both viewers.
#[test]
fn pooled_mana_classes_are_programs_on_their_player() {
    let mut s = five_color_setup(&["Animal Attendant"]);
    s.allow_priority_floats();
    let attendant = s.force_permanent_on_battlefield(0, "Animal Attendant");
    clear_summoning_sickness(&mut s, attendant);
    s.set_player_mana_pool(0, "");
    activate(&mut s, attendant, 0);
    choose_mode(&mut s, 4);

    for viewer in [0, 1] {
        let observation = Observation::for_player(s.game(), PlayerId(viewer));
        let owner = if viewer == 0 {
            &observation.agent
        } else {
            &observation.opponent
        };
        assert_eq!(owner.mana, [0, 0, 0, 0, 1, 0]);
        assert_eq!(owner.lesson_mana, [0; 6]);
        let classes = &owner.pooled_mana_classes;
        assert_eq!(classes.len(), 1);
        assert_eq!(classes[0].mana, [0, 0, 0, 0, 1, 0]);
        assert!(classes[0]
            .effect
            .as_ref()
            .is_some_and(|effect| effect.contains("non-Human creature spell")));
        assert!(!classes[0].program.is_empty());
        // Every program token is one the Attendant's own definition spells.
        let definition = managym_cards::catalog()
            .iter()
            .find(|definition| definition.name == "Animal Attendant")
            .unwrap();
        let tokens = tokens_of(&ObjectDefinition::card(definition));
        for &(kind, value) in &classes[0].program {
            assert!(
                TokenKind::of(kind).is_numeric()
                    || tokens.iter().any(|&(k, v)| k as u16 == kind && v == value),
                "program token ({kind}, {value}) is outside the definition's vocabulary"
            );
        }
    }
}

/// A life ward carries the price in the tokens its definition spells.
#[test]
fn a_ward_paid_in_life_is_a_program_on_its_permanent() {
    let mut s = five_color_setup(&["Sire of Seven Deaths", "Tolarian Terror"]);
    s.force_permanent_on_battlefield(0, "Sire of Seven Deaths");
    s.force_permanent_on_battlefield(0, "Tolarian Terror");
    s.game_mut().scenario_refresh_priority().unwrap();

    for viewer in [0, 1] {
        let observation = Observation::for_player(s.game(), PlayerId(viewer));
        let permanents = if viewer == 0 {
            &observation.agent_permanents
        } else {
            &observation.opponent_permanents
        };
        let named = |name: &str| {
            permanents
                .iter()
                .position(|permanent| permanent.characteristics.name == name)
                .unwrap()
        };
        let sire = &permanents[named("Sire of Seven Deaths")].characteristics;
        assert_eq!((sire.ward_cost, sire.ward_life), (0, 7));
        // Variant, amount, close: the serialization of `PaymentCost::Life(7)`.
        assert_eq!(
            sire.ward_program[..2],
            [
                (TokenKind::Variant as u16, name_value("PaymentCost::Life")),
                (TokenKind::Integer as u16, 7)
            ]
        );
        // A mana ward stays in its field and states no program.
        let terror = &permanents[named("Tolarian Terror")].characteristics;
        assert_eq!((terror.ward_cost, terror.ward_life), (2, 0));
        assert!(terror.ward_program.is_empty());

        let definition = managym_cards::catalog()
            .iter()
            .find(|definition| definition.name == "Sire of Seven Deaths")
            .unwrap();
        let tokens = tokens_of(&ObjectDefinition::card(definition));
        for &(kind, value) in &sire.ward_program {
            assert!(
                kind == TokenKind::Integer as u16
                    || tokens.iter().any(|&(k, v)| k as u16 == kind && v == value),
                "program token ({kind}, {value}) is outside the definition's vocabulary"
            );
        }
    }
}

/// A stack frame shows of its receipt only what it does not already say. The
/// mana spent to cast a spell that counts it (converge) is an execution
/// occurrence of the frame for both viewers, in registered tokens; mana no
/// rule reads adds nothing, and neither does a source paying its own printed
/// {T} or sacrifice. Another object that paid is shown
/// (`payment_contributions_reach_the_stack_frame_as_references`).
#[test]
fn cast_receipt_reaches_the_stack_frame_only_when_a_rule_reads_it() {
    let mut s = five_color_setup(&["Uncle's Musings", "Kyoshi Warrior Guard"]);
    s.set_player_mana_pool(0, "WUGG");
    cast(&mut s, "Uncle's Musings");
    let marker = (TokenKind::Text as u16, name_value("mana spent"));
    for viewer in [0, 1] {
        let observation = Observation::for_player(s.game(), PlayerId(viewer));
        let frame = &observation.continuation[0];
        assert_eq!(frame.kind, 1);
        assert!(frame.effect_execution.contains(&marker));
        assert_execution_tokens_registered(frame);
    }

    let mut s = five_color_setup(&["Kyoshi Warrior Guard"]);
    s.set_player_mana_pool(0, "1W");
    cast(&mut s, "Kyoshi Warrior Guard");
    let observation = Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(observation.continuation[0].kind, 1);
    assert!(observation.continuation[0].effect_execution.is_empty());

    // Airship Engine Room's "{4}, {T}, Sacrifice this land": the receipt holds
    // the land's tap and sacrifice, and the frame repeats neither.
    let mut s = five_color_setup(&["Airship Engine Room"]);
    let room = s.force_permanent_on_battlefield(0, "Airship Engine Room");
    s.set_player_mana_pool(0, "4");
    activate(&mut s, room, 0);
    let ability = crate::support::inspect::top_activation(&s);
    assert_eq!(ability.paid.contributions().len(), 2);
    for viewer in [0, 1] {
        let observation = Observation::for_player(s.game(), PlayerId(viewer));
        let frame = &observation.continuation[0];
        assert_eq!(frame.kind, 2, "the activated ability's stack frame");
        assert!(frame.effect_execution.is_empty());
        assert!(frame.effect_execution_references.is_empty());
    }
}

/// Use the runtime emission guard's admission rules for the projected frame.
fn assert_execution_tokens_registered(frame: &ContinuationFrame) {
    let missing = missing_program_tokens(&frame.effect_execution);
    assert!(
        missing.is_empty(),
        "unregistered execution tokens: {missing:?}"
    );
}

/// A choice interrupts the parent after it has drained three life. Its
/// discard branch drains a different amount in a child result scope.
#[test]
fn life_lost_this_way_survives_a_private_choice_and_its_child_scope() {
    use crate::support::play::{fork_choosing, fork_selecting};

    let mut s = five_color_setup(&["Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let object = card_of(&s, ogre);
    let lose = |amount| Effect::LoseLife {
        player: PlayerSelector::EachOpponent,
        amount: EffectValue::Fixed(amount),
    };
    let gain = Effect::gain_life(EffectValue::LifeLostThisWay);
    s.game_mut().state[object]
        .activated_abilities
        .push(ActivatedAbilityDefinition {
            effects: vec![
                lose(3),
                Effect::may_discard(1, vec![lose(1), gain.clone()]),
                gain,
            ]
            .into(),
            ..Default::default()
        });
    let fodder = move_to_hand(&mut s, "Plains");
    activate(&mut s, ogre, 0);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);

    let actor = Observation::for_player(s.game(), PlayerId(0));
    let capture = s.game().capture_decision(PlayerId(0), 0).unwrap();
    assert!(capture.frames.iter().any(|frame| frame
        .effect_execution_description
        .as_deref()
        .is_some_and(|description| description.contains("life lost this way: 3"))));
    let retained = [
        (TokenKind::Text as u16, name_value("life lost this way")),
        (TokenKind::Integer as u16, 3),
    ];
    let frame = actor
        .continuation
        .iter()
        .find(|frame| {
            frame
                .effect_execution
                .windows(2)
                .any(|tokens| tokens == retained)
        })
        .expect("the acting viewer can read the pending gain");
    assert_execution_tokens_registered(frame);

    let root = s.game().state.deterministic_hash();
    assert_eq!(s.action_space().actions.len(), 2);
    for (mut fork, lost) in [
        (
            fork_choosing(&s, |action| matches!(action, Action::Decline { .. })),
            3,
        ),
        (fork_selecting(&s, fodder), 4),
    ] {
        settle(&mut fork);
        fork.assert_life(0, 20 + lost);
        fork.assert_life(1, 20 - lost);
    }
    assert_eq!(s.game().state.deterministic_hash(), root);
    s.assert_life(0, 20);
    s.assert_life(1, 17);
}

/// An object that paid a cost other than with mana is a public fact of the
/// receipt: the stack frame references it for both players, with what was
/// done to it, and keeps naming what it was after it has left (Hungry Ghoul,
/// `fdn::hungry_ghoul_receipt_names_the_sacrificed_creature_after_it_has_left`).
/// A receipt of mana alone that no rule reads still adds nothing.
#[test]
fn payment_contributions_reach_the_stack_frame_as_references() {
    let mut s = five_color_setup(&["Hungry Ghoul", "Gray Ogre"]);
    let ghoul = s.force_permanent_on_battlefield(0, "Hungry Ghoul");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre_definition = s.game().state[card_of(&s, ogre)].definition_id.0;
    s.set_player_mana_pool(0, "1");
    activate(&mut s, ghoul, 0);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    let sacrificed = (TokenKind::Variant as u16, name_value("How::Sacrificed"));
    for viewer in [0, 1] {
        let observation = Observation::for_player(s.game(), PlayerId(viewer));
        let frame = &observation.continuation[0];
        assert_eq!(frame.kind, 2, "the activated ability's stack frame");
        assert!(frame.effect_execution.contains(&sacrificed));
        assert_execution_tokens_registered(frame);
        // The departed Ogre is referenced by what it last was.
        assert!(frame
            .effect_execution_references
            .iter()
            .any(|reference| reference.definition == Some(ogre_definition)));
    }
}

/// A tap or exiled card that pays part of a spell's mana cost is a
/// contribution like any other: the stack frame says which keyword it paid
/// under (convoke, `ecl::appeal_to_eirdu_convokes_for_generic_and_for_white`;
/// improvise, `msh::ironheart_improvises_with_artifacts_and_grants_it_to_noncreature_spells`;
/// delve, `tdm::teval_grants_delve_and_takes_life_equal_to_mana_value`).
#[test]
fn help_paying_a_mana_cost_reaches_the_stack_frame_by_keyword() {
    for (spell, helper, how, toward) in [
        ("Hill Giant", "Savannah Lions", "Exiled", "Delve"),
        ("Appeal to Eirdu", "Savannah Lions", "Tapped", "Convoke"),
        ("Dramatic Reversal", "Glider Staff", "Tapped", "Improvise"),
    ] {
        let mut s = five_color_unfunded_setup(&[
            spell,
            helper,
            "Teval, Arbiter of Virtue",
            "Ironheart, Clever Champion",
        ]);
        let land = match toward {
            "Delve" => {
                s.force_permanent_on_battlefield(0, "Teval, Arbiter of Virtue");
                for _ in 0..3 {
                    crate::support::game::plant_in_graveyard(&mut s, 0, helper);
                }
                "Mountain"
            }
            "Improvise" => {
                s.force_permanent_on_battlefield(0, "Ironheart, Clever Champion");
                s.force_permanent_on_battlefield(0, helper);
                "Island"
            }
            _ => {
                for _ in 0..3 {
                    s.force_permanent_on_battlefield(0, helper);
                }
                "Plains"
            }
        };
        s.force_permanent_on_battlefield(0, land);
        let card = crate::support::game::force_new_card_in_hand(&mut s, 0, spell);
        crate::support::play::cast_card(&mut s, card);
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            s.step_action(0);
            if s.action_space().kind == ActionSpaceKind::ChooseTarget {
                choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            }
        }
        // Take every help on offer, a convoking creature paying what it is
        // first offered; the land pays what is left.
        while let Some(help) = s.action_space().actions.iter().position(|a| {
            matches!(
                a,
                Action::WaterbendTap { .. } | Action::SelectCard { .. } | Action::ChooseMode { .. }
            )
        }) {
            s.step_action(help);
        }
        let paid = [
            (
                TokenKind::Variant as u16,
                name_value(&format!("How::{how}")),
            ),
            (
                TokenKind::Variant as u16,
                name_value(&format!("Toward::{toward}")),
            ),
        ];
        for viewer in [0, 1] {
            let observation = Observation::for_player(s.game(), PlayerId(viewer));
            let frame = observation
                .continuation
                .iter()
                .find(|frame| frame.kind == 1)
                .unwrap_or_else(|| panic!("{spell} is on the stack: {:?}", s.action_space()));
            for token in paid {
                assert!(frame.effect_execution.contains(&token), "{spell}");
            }
            assert!(!frame.effect_execution_references.is_empty());
            assert_execution_tokens_registered(frame);
        }
    }
}

/// Station's tap is a contribution toward `Station`, and the resolving
/// ability reads its power from the same receipt: the stack frame names the
/// tapped creature for both players, and the definition's tokens carry the
/// keyword and the value its effect reads (Lumen-Class Frigate,
/// `eoe::lumen_class_frigate_stations_for_the_tapped_creatures_power`).
#[test]
fn a_station_tap_reaches_the_stack_frame_and_the_definition_tokens() {
    let mut s = five_color_unfunded_setup(&["Lumen-Class Frigate", "Gray Ogre"]);
    let frigate = s.force_permanent_on_battlefield(0, "Lumen-Class Frigate");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre_definition = s.game().state[card_of(&s, ogre)].definition_id.0;
    activate(&mut s, frigate, 0);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    let paid = ["How::Tapped", "Toward::Station"]
        .map(|name| (TokenKind::Variant as u16, name_value(name)));
    for viewer in [0, 1] {
        let observation = Observation::for_player(s.game(), PlayerId(viewer));
        let frame = &observation.continuation[0];
        assert_eq!(frame.kind, 2, "the activated ability's stack frame");
        for token in paid {
            assert!(frame.effect_execution.contains(&token));
        }
        assert!(frame
            .effect_execution_references
            .iter()
            .any(|reference| reference.definition == Some(ogre_definition)));
        assert_execution_tokens_registered(frame);
        let description = observation.stack_objects[0].description.as_deref().unwrap();
        assert!(description.contains("the tapped creature’s contribution to station"));
        assert!(description.contains("from what paid its cost: 2"));
    }

    let pack = default_content_pack();
    let definition = pack
        .definition(pack.definition_id("Lumen-Class Frigate").unwrap())
        .unwrap();
    let rules = tokens_of(definition);
    for variant in [
        "PaymentCost::Tap",
        "Toward::Station",
        "EffectValue::StationAmount",
    ] {
        assert!(
            rules.contains(&(TokenKind::Variant, name_value(variant))),
            "{variant}"
        );
    }
}

/// A permanent sacrificed to bargain or to forage is a contribution toward
/// that cost on the spell's stack frame, for both players
/// (`woe::archons_glory_gains_flying_and_lifelink_only_when_bargained`,
/// `blb::feed_the_cycle_forages_with_a_food_or_three_cards_or_pays_black`).
#[test]
fn bargain_and_forage_sacrifices_reach_the_stack_frame() {
    for (spell, token, land, toward) in [
        ("Archon's Glory", "token.treasure", "Plains", "Bargain"),
        ("Feed the Cycle", "token.food", "Swamp", "Forage"),
    ] {
        let mut s = five_color_unfunded_setup(&[spell, "Gray Ogre"]);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(0, land);
        s.force_permanent_on_battlefield(0, "Mountain");
        s.game_mut().create_token(token, PlayerId(0)).unwrap();
        let card = crate::support::game::force_new_card_in_hand(&mut s, 0, spell);
        crate::support::play::cast_card(&mut s, card);
        // Bargain, the target, the sacrifice, then whatever mana is left.
        for _ in 0..8 {
            if s.game().state.stack_objects.len() == 1
                && s.action_space().kind == ActionSpaceKind::Priority
            {
                break;
            }
            let wanted = s
                .action_space()
                .actions
                .iter()
                .position(|a| matches!(a, Action::PayCost { .. } | Action::SelectCard { .. }));
            s.step_action(wanted.unwrap_or(0));
        }
        let paid = (
            TokenKind::Variant as u16,
            name_value(&format!("Toward::{toward}")),
        );
        for viewer in [0, 1] {
            let observation = Observation::for_player(s.game(), PlayerId(viewer));
            let frame = observation
                .continuation
                .iter()
                .find(|frame| frame.kind == 1)
                .unwrap_or_else(|| panic!("{spell} is on the stack: {:?}", s.action_space()));
            assert!(frame.effect_execution.contains(&paid), "{spell}");
            assert_execution_tokens_registered(frame);
        }
    }
}

/// A spend rider is visible before and after it applies: the pooled unit
/// states it as a program in its definition's tokens, and the cast spell's
/// stack frame states what it did (Carnelian Orb's haste,
/// `clb::carnelian_orb_gives_haste_only_to_a_dragon_its_mana_paid_for`;
/// Pyromancer's Goggles's copy,
/// `ori::pyromancers_goggles_copies_a_red_instant_its_mana_paid_for`).
#[test]
fn spend_riders_reach_the_pool_program_and_the_cast_receipt() {
    for (source, spell, rider, outcome) in [
        (
            "Carnelian Orb of Dragonkind",
            "Shivan Dragon",
            "SpellGainsKeyword",
            "gains",
        ),
        (
            "Pyromancer's Goggles",
            "Lightning Bolt",
            "CopySpell",
            "copies",
        ),
        (
            "Cavern of Souls",
            "Gray Ogre",
            "SpellCantBeCountered",
            "cant_be_countered",
        ),
    ] {
        let mut s = five_color_setup(&[source, spell]);
        if source == "Cavern of Souls" {
            let land = move_to_hand(&mut s, source);
            choose(
                &mut s,
                |action| matches!(action, Action::PlayLand { object, .. } if *object == land),
            );
            crate::support::play::choose_entry_value(&mut s, "Ogre");
            let cavern = s.battlefield_permanents_named(0, source)[0];
            s.set_player_mana_pool(0, "RRRRRR");
            s.allow_priority_floats();
            activate(&mut s, cavern, 0);
            choose_mode(&mut s, 3);
        } else {
            let permanent = s.force_permanent_on_battlefield(0, source);
            s.set_player_mana_pool(0, "RRRRRR");
            s.allow_priority_floats();
            tap_for_mana(&mut s, permanent);
        }
        let definition = managym_cards::catalog()
            .iter()
            .find(|definition| definition.name == source)
            .unwrap();
        let tokens = tokens_of(&ObjectDefinition::card(definition));
        let variant = (
            TokenKind::Variant,
            name_value(&format!("SpendEffect::{rider}")),
        );
        assert!(tokens.contains(&variant), "{source} spells {rider}");
        let mut spend_effect = None;
        for viewer in [0, 1] {
            let observation = Observation::for_player(s.game(), PlayerId(viewer));
            let owner = if viewer == 0 {
                &observation.agent
            } else {
                &observation.opponent
            };
            let [class] = &owner.pooled_mana_classes[..] else {
                panic!("{source}'s unit is its own class")
            };
            spend_effect = class.effect.clone();
            assert!(class.program.contains(&(variant.0 as u16, variant.1)));
            assert!(
                missing_program_tokens(&class.program).is_empty(),
                "{source}"
            );
        }

        cast_spending_rider(&mut s, spell, &spend_effect.unwrap());
        let field = (TokenKind::Field as u16, name_value(outcome));
        for viewer in [0, 1] {
            let observation = Observation::for_player(s.game(), PlayerId(viewer));
            let frame = observation
                .continuation
                .iter()
                .find(|frame| frame.kind == 1)
                .expect("the spell's stack frame");
            assert!(
                frame.effect_execution.contains(&field),
                "{spell}: {outcome}"
            );
            assert_execution_tokens_registered(frame);
        }
    }
}

/// Cast `spell`, spending the rider unit first whenever a unit is offered.
fn cast_spending_rider(s: &mut Scenario, spell: &str, effect: &str) {
    cast(s, spell);
    let rider_label = format!("(spend effect: {effect})");
    let mut used_rider = false;
    for _ in 0..16 {
        // On the stack since its announcement (CR 601.2a); cast at 601.2i.
        if !s.game().state.turn.casts.this_turn[0].is_empty() {
            assert!(used_rider, "{spell} paid with the offered rider unit");
            return;
        }
        if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
            target_opponent(s);
            continue;
        }
        // The spending decision's own frame, receipt so far included, stays
        // inside the registered vocabulary.
        for frame in &Observation::for_player(s.game(), PlayerId(0)).continuation {
            assert_execution_tokens_registered(frame);
        }
        let frame = s.game().semantic_decision_frame().unwrap();
        let index = if used_rider {
            0
        } else {
            let index = frame
                .offers
                .iter()
                .position(|offer| offer.label.contains(&rider_label))
                .unwrap_or_else(|| panic!("missing {rider_label}: {:?}", frame.offers));
            assert!(matches!(
                s.action_space().actions[index],
                Action::ChooseMode { .. }
            ));
            used_rider = true;
            index
        };
        s.step_action(index);
    }
    panic!("{spell} was not cast: {:?}", s.action_space());
}

/// A spell on the stack shows its announced X on its stack row, its one row.
#[test]
fn announced_x_reaches_the_stack_row() {
    let mut s = five_color_setup(&["United Front"]);
    s.set_player_mana_pool(0, "3WW");
    let front = cast(&mut s, "United Front");
    choose_mode(&mut s, 3);
    let id = object_id(&s, front);
    for viewer in [PlayerId(0), PlayerId(1)] {
        let observation = Observation::for_player(s.game(), viewer);
        let spell = observation
            .stack_objects
            .iter()
            .find(|object| {
                object
                    .spell
                    .as_ref()
                    .is_some_and(|spell| spell.object_id == id)
            })
            .unwrap();
        assert!(spell.spell.as_ref().unwrap().has_announced_x);
        assert_eq!(spell.x, 3);
        assert!(listed_card(&observation, id).is_none());
        assert_eq!(spell.effective_mana_value(), Some(5));
        assert_eq!(spell.spell.as_ref().unwrap().mana_cost.mana_value, 2);
    }
}

// --- Viewer safety -------------------------------------------------------

/// A foretold card and its permission reach only its owner.
#[test]
fn foretold_card_and_permission_reach_only_the_owner() {
    let mut s = five_color_setup(&["Sozin's Comet"]);
    let comet = library_card(&s, 0, "Sozin's Comet");
    let comet = move_card(&mut s, comet, ZoneType::Hand);
    s.set_player_mana_pool(0, "2");
    let opponent_before = observe(&s, 1);
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::Foretell { object, .. } if *object == comet),
    );
    let id = object_id(&s, comet);

    let owner = Observation::for_player(s.game(), PlayerId(0));
    let permission = &listed_card(&owner, id)
        .expect("the owner sees it")
        .cast_permissions[0];
    assert!(permission.foretold);
    assert_eq!(permission.after_turn, Some(owner.turn.turn_number));
    let opponent = Observation::for_player(s.game(), PlayerId(1));
    assert!(listed_card(&opponent, id).is_none());
    let json = opponent.to_json();
    assert!(!json.contains("Sozin") && !json.contains("foretold") && !json.contains("face_down"));
    assert!(opponent
        .agent_cards
        .iter()
        .chain(&opponent.opponent_cards)
        .all(|card| card.cast_permissions.is_empty()));
    assert_eq!(opponent.opponent_cards, opponent_before.opponent_cards);

    // The grant retains its threshold when the owner reaches a later turn.
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    let owner = observe(&s, 0);
    let now = &listed_card(&owner, id).unwrap().cast_permissions[0];
    assert_eq!(now.after_turn, permission.after_turn);
    assert!(owner.turn.turn_number > now.after_turn.unwrap());
}

// ---------------------------------------------------------------------------
// Continuous-effect records
// ---------------------------------------------------------------------------

#[test]
fn phased_out_prepared_designation_reaches_observation() {
    let mut s = five_color_setup(&["Goblin Glasswright"]);
    let prepared = crate::support::game::enter_battlefield(&mut s, "Goblin Glasswright");
    let unprepared = s.force_permanent_on_battlefield(0, "Goblin Glasswright");
    s.game_mut().phase_out([prepared, unprepared]);
    s.game_mut().scenario_refresh_priority().unwrap();
    s.assert_zone_size(0, ZoneType::Exile, 0);
    for viewer in [0, 1] {
        let observation = Observation::for_player(s.game(), PlayerId(viewer));
        for id in [prepared, unprepared] {
            let observed_id = crate::support::inspect::permanent(&s, id).id.0 as i32;
            let permanent = observation
                .agent_permanents
                .iter()
                .chain(&observation.opponent_permanents)
                .find(|row| row.id == observed_id)
                .unwrap();
            assert!(permanent.phased_out);
            assert_eq!(
                permanent.designations,
                if id == prepared {
                    vec!["prepared".to_string()]
                } else {
                    vec![]
                }
            );
        }
    }
}

#[test]
fn each_modification_reaches_a_shared_effect_row_with_its_duration_and_order() {
    for (on_player, modification) in modification_witnesses() {
        let (mut s, ogre) = ogre_state();
        let affected = if on_player {
            Affected::Player(PlayerId(1))
        } else {
            on_permanent(&s, ogre)
        };
        let record = resolved(&modification);
        s.game_mut().apply_continuous(
            None,
            PlayerId(0),
            [affected],
            record.clone(),
            EffectDuration::Indefinite,
        );
        for viewer in [0, 1] {
            let view = observe(&s, viewer);
            let records = view.shared_effects.as_ref().unwrap();
            let shared = records
                .iter()
                .find(|record| record.effect.modification == modification.record_name())
                .unwrap();
            assert_eq!(shared.effect.duration, "Indefinite");
            assert!(shared.effect.timestamp > 0);
            assert_eq!(shared.members.len(), 1);
            assert_eq!(shared.members[0].order, 0);
        }
    }
}

#[test]
fn maximum_hand_size_effect_program_distinguishes_setting_and_adjustment() {
    for (change, variant, amount, description) in [
        (
            MaxHandSize::Set(5),
            "Set",
            Some(5),
            "maximum hand size is 5",
        ),
        (
            MaxHandSize::Adjust(5),
            "Adjust",
            Some(5),
            "maximum hand size is increased by 5",
        ),
        (
            MaxHandSize::SetTo(5),
            "SetTo",
            Some(5),
            "maximum hand size is 5",
        ),
        (
            MaxHandSize::Unlimited,
            "Unlimited",
            None,
            "no maximum hand size",
        ),
    ] {
        let (mut s, _) = ogre_state();
        apply(
            &mut s,
            Affected::Player(PlayerId(1)),
            Modification::MaxHandSize(change),
        );
        let observation = observe(&s, 0);
        let records = observation.shared_effects.unwrap();
        let effect = &records[0].effect;
        assert_eq!(effect.modification, "MaxHandSize");
        assert_eq!(effect.amount, amount);
        assert!(effect
            .description
            .as_deref()
            .unwrap()
            .ends_with(description));
        assert!(effect.program.contains(&(
            TokenKind::Variant as u16,
            name_value(&format!("MaxHandSize::{variant}")),
        )));
        assert!(missing_program_tokens(&effect.program).is_empty());
    }
}

#[test]
fn a_token_copy_reaches_copy_and_exceptions_for_both_viewers() {
    let mut s = five_color_setup(&["Ran and Shaw", "Waterbending Lesson"]);
    for _ in 0..3 {
        let lesson = library_card(&s, 0, "Waterbending Lesson");
        move_card(&mut s, lesson, ZoneType::Graveyard);
    }
    cast(&mut s, "Ran and Shaw");
    settle(&mut s);
    let dragons = s.battlefield_permanents_named(0, "Ran and Shaw");
    let is_tok = |id: PermanentId| s.game().state[card_of(&s, id)].kind() == ObjectKind::Token;
    let token = *dragons.iter().find(|id| is_tok(**id)).unwrap();
    let source = *dragons.iter().find(|id| !is_tok(**id)).unwrap();
    let key = s.game().state[card_of(&s, source)].registry_key().0 as i32;
    for viewer in [0, 1] {
        let view = observe(&s, viewer);
        let dragon = visible_permanent(s.game(), &view, token);
        let copy = dragon.copy.as_ref().unwrap();
        assert_eq!(copy.registry_key, key);
        let exception = copy
            .exceptions
            .iter()
            .find(|e| e.modification == "Nonlegendary")
            .unwrap();
        assert_eq!(exception.timestamp, dragon.timestamp());
        assert_eq!(exception.source_registry_key, Some(key));
        assert!(visible_permanent(s.game(), &view, source).copy.is_none());
    }
}

#[test]
fn a_later_record_has_a_later_order_than_an_earlier_one() {
    let (mut s, ogre) = ogre_state();
    let affected = on_permanent(&s, ogre);
    apply(&mut s, affected, Modification::LoseAllAbilities);
    apply(
        &mut s,
        affected,
        Modification::AddKeywords(Keywords::of(&[Keyword::Flying])),
    );
    let view = observe(&s, 0);
    let loss = effect(&view, "LoseAllAbilities").timestamp;
    assert!(effect(&view, "AddKeywords").timestamp > loss);
    assert!(visible_permanent(s.game(), &view, ogre).timestamp() < loss);
    // CR 613.7: the later grant survives the earlier loss.
    assert!(
        managym::agent::observation::Observation::for_player(s.game(), PlayerId(0))
            .opponent_permanents[0]
            .keywords
            .has(Keyword::Flying)
    );
}

#[test]
fn transforms_and_scheduled_combat_restrictions_reach_the_viewer() {
    let mut s = five_color_setup(&["Aang, Swift Savior"]);
    let aang = s.force_permanent_on_battlefield(0, "Aang, Swift Savior");
    assert_eq!(observed(&s, aang).transforms, 0);
    s.game_mut()
        .transform_permanent(aang, TransformCause::Instruction);
    s.game_mut()
        .transform_permanent(aang, TransformCause::Instruction);
    assert_eq!(observed(&s, aang).transforms, 2, "a round trip is visible");
    s.game_mut()
        .state
        .turn
        .push_additional_combat(managym::flow::turn::AdditionalCombat {
            attackers: Some(CardPredicate::creature()),
            followed_by_main: false,
            after_main: false,
        });
    let before = Observation::for_player(s.game(), PlayerId(0));
    s.game_mut().state.turn.extra_turns = vec![
        managym::flow::turn::ExtraTurn::plain(PlayerId(0)),
        managym::flow::turn::ExtraTurn::plain(PlayerId(1)),
    ]
    .into();
    let order = observe(&s, 0).continuation;
    s.game_mut().state.turn.extra_turns.make_mut().reverse();
    assert_ne!(
        order,
        observe(&s, 0).continuation,
        "same turn counts, different order"
    );
    assert!(before
        .continuation
        .iter()
        .any(|f| f.kind == 12 && f.attackers.is_some()));
}

#[test]
fn off_battlefield_cda_power_reaches_the_card_and_learning_tokens() {
    let mut s = five_color_setup(&["Suki, Kyoshi Warrior", "Gray Ogre"]);
    s.force_card_in_hand(0, "Suki, Kyoshi Warrior");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let observation = Observation::for_player(s.game(), PlayerId(0));
    let suki = observation
        .agent_cards
        .iter()
        .find(|c| c.name == "Suki, Kyoshi Warrior" && c.zone == ZoneType::Hand)
        .unwrap();
    assert_eq!(suki.power, 2);
    let tokens = tokens_of(&card_definition("Suki, Kyoshi Warrior"));
    assert!(tokens.contains(&(TokenKind::Variant, name_value("EffectValue::Objects"))));
}

#[test]
fn library_order_and_any_target_are_distinct_learning_rules() {
    let effect = |rest| {
        Effect::look_at_top(
            3,
            CardPredicate::default(),
            1,
            1,
            Effect::put_in_hand_unrevealed(ObjectSelector::Selected),
            rest,
        )
    };
    assert_ne!(
        tokens_of(&spell(vec![effect(
            managym::state::ability::LibraryEnd::Bottom
        )])),
        tokens_of(&spell(vec![effect(
            managym::state::ability::LibraryEnd::BottomRandom
        )]))
    );
    let tokens = tokens_of(&card_definition("Lightning Strike"));
    assert!(tokens.contains(&(TokenKind::Structure, name_value("TargetSpec"))));
    assert!(tokens.contains(&(TokenKind::Field, name_value("players"))));
    assert!(tokens.contains(&(TokenKind::Variant, name_value("ZoneType::Battlefield"))));
}

#[test]
fn target_clause_fields_reach_the_learning_vocabulary() {
    let pack = default_content_pack();
    for (spec, field) in [
        (TargetSpec::player(), "players"),
        (TargetSpec::spell(), "zones"),
        (TargetSpec::creature_you_control(), "controlled_by"),
        (
            TargetSpec::permanent_you_own(CardPredicate::creature()),
            "owned_by",
        ),
        (TargetSpec::ability(), "abilities"),
        (
            TargetSpec::spell_or_ability_with_single_target(),
            "single_target",
        ),
        (TargetSpec::creature(), "predicate"),
        (TargetSpec::creature_or_spell(), "any_of"),
    ] {
        let tokens = rules_tokens_unchecked(&spec, pack).unwrap();
        let missing = missing_program_tokens(&tokens);
        assert!(missing.is_empty(), "{field}: {missing:?}");
        assert!(tokens.contains(&(TokenKind::Field as u16, name_value(field))));
    }
}

#[test]
fn object_clause_tokens_match_across_targets_choices_batches_and_copies() {
    use managym::state::card::EntryCopyScope;

    let pack = default_content_pack();
    let clause = ObjectClause::any_of(vec![
        ObjectClause::creature_opponent_controls(),
        ObjectClause::permanent_you_control(CardPredicate::card_type(CardType::Artifact)),
    ]);
    let expected = rules_tokens_unchecked(&clause, pack).unwrap();
    assert_eq!(
        expected.first(),
        Some(&(TokenKind::Structure as u16, name_value("ObjectClause")))
    );
    let selectors = [
        ObjectSelector::target(clause.clone().into()),
        ObjectSelector::chosen_matching(clause.clone()),
        ObjectSelector::each(clause.clone()),
    ];
    let copy = EntryCopyScope::This(clause);
    for tokens in selectors
        .iter()
        .map(|selector| rules_tokens_unchecked(selector, pack).unwrap())
        .chain([rules_tokens_unchecked(&copy, pack).unwrap()])
    {
        assert!(tokens
            .windows(expected.len())
            .any(|inner| inner == expected));
        assert!(missing_program_tokens(&tokens).is_empty());
    }
}

/// A random pick (Getaway Barrel, Curse-Marred Demon) and a random bottom
/// order are rules the policy reads, distinct from a chosen pick and order.
#[test]
fn random_selection_and_random_bottom_order_are_distinct_learning_rules() {
    use managym::state::ability::{LibraryEnd, ObjectSelector};
    let look = |rest| {
        Effect::look_at_top(
            3,
            CardPredicate::default(),
            0,
            1,
            Effect::move_to(
                ObjectSelector::Selected,
                managym::state::zone::ZoneType::Hand,
            ),
            rest,
        )
    };
    assert_ne!(
        tokens_of(&spell(vec![look(LibraryEnd::Bottom)])),
        tokens_of(&spell(vec![look(LibraryEnd::BottomRandom)]))
    );
    let mut random = look(LibraryEnd::Bottom);
    if let Effect::SelectObjects { random: flag, .. } = &mut random {
        *flag = true;
    }
    assert_ne!(
        tokens_of(&spell(vec![look(LibraryEnd::Bottom)])),
        tokens_of(&spell(vec![random]))
    );
    let barrel = tokens_of(&card_definition("Getaway Barrel"));
    assert!(barrel.contains(&(TokenKind::Field, name_value("random"))));
    assert!(barrel.contains(&(TokenKind::Variant, name_value("LibraryEnd::BottomRandom"))));
}

/// Secret of Bloodbending's scheduled/active authority is public state;
/// the paid and unpaid durations have distinct rule tokens and frames.
#[test]
fn secret_of_bloodbending_control_reaches_tokens_and_continuation_frames() {
    use managym::flow::turn::PlayerControl;
    use managym::state::ability::PlayerControlDuration;
    let mut s = five_color_setup(&["Secret of Bloodbending"]);
    let baseline = observe(&s, 0).continuation;
    s.game_mut().state.turn.player_controls.push(PlayerControl {
        player: PlayerId(1),
        controller: PlayerId(0),
        duration: PlayerControlDuration::NextCombat,
        active: false,
        extra_turn_after: false,
    });
    let pending = observe(&s, 0).continuation;
    assert_ne!(pending, baseline);
    s.game_mut().state.turn.player_controls.make_mut()[0].duration =
        PlayerControlDuration::NextTurn;
    let whole_turn = observe(&s, 0).continuation;
    assert_ne!(pending, whole_turn);
    s.game_mut().state.turn.player_controls.make_mut()[0].active = true;
    let active = observe(&s, 0).continuation;
    assert_ne!(active, whole_turn);
    let mut controls = active.iter().filter(|f| f.kind == 13);
    let control = controls.next().unwrap();
    assert!(controls.next().is_none());
    assert_eq!(
        (control.controller, control.mode, control.decision),
        (0, Some(1), 2)
    );
    assert_eq!(control.context.as_ref().unwrap().player, Some(1));
    let tokens = tokens_of(&card_definition("Secret of Bloodbending"));
    for variant in [
        "Effect::ControlPlayer",
        "PlayerControlDuration::NextCombat",
        "PlayerControlDuration::NextTurn",
    ] {
        assert!(
            tokens.contains(&(TokenKind::Variant, name_value(variant))),
            "{variant}"
        );
    }
}

#[test]
fn delayed_lifetime_reaches_tokens_independently() {
    for frequency in [DelayedFrequency::Once, DelayedFrequency::EachMatch] {
        for expiry in [
            DelayedExpiry::ThisTurn,
            DelayedExpiry::UntilYourNextTurn,
            DelayedExpiry::UntilEndOfYourNextTurn,
            DelayedExpiry::Never,
        ] {
            let tokens = tokens_of(&spell(vec![Effect::CreateDelayedTrigger {
                intervening_if: None,
                x: None,
                event: DelayedEvent::Whenever(Box::new(TriggerCondition::beginning_of(
                    TurnStep::Upkeep,
                    Actor::AnyPlayer,
                ))),
                frequency,
                expiry,
                remember: None,
                program: vec![Effect::gain_life(1)].into(),
            }]));
            assert!(tokens.contains(&(
                TokenKind::Variant,
                name_value(match frequency {
                    DelayedFrequency::Once => "DelayedFrequency::Once",
                    DelayedFrequency::EachMatch => "DelayedFrequency::EachMatch",
                })
            )));
            assert!(tokens.contains(&(
                TokenKind::Variant,
                name_value(match expiry {
                    DelayedExpiry::ThisTurn => "DelayedExpiry::ThisTurn",
                    DelayedExpiry::UntilYourNextTurn => "DelayedExpiry::UntilYourNextTurn",
                    DelayedExpiry::UntilEndOfYourNextTurn =>
                        "DelayedExpiry::UntilEndOfYourNextTurn",
                    DelayedExpiry::Never => "DelayedExpiry::Never",
                })
            )));
        }
    }
}

/// Replacement definitions reach the same catalog as spell programs; these
/// two cards differ in both causal applicability and transformation, not text.
#[test]
fn counter_and_creation_replacements_reach_learning_tokens() {
    let doubling = tokens_of(&card_definition("Doubling Season"));
    let caradora = tokens_of(&card_definition("Caradora, Heart of Alacria"));
    for variant in [
        "ReplacementEffect::ModifyCounters",
        "ReplacementEffect::MultiplyTokens",
    ] {
        assert!(doubling.contains(&(TokenKind::Variant, name_value(variant))));
    }
    assert!(caradora.contains(&(
        TokenKind::Variant,
        name_value("ReplacementEffect::ModifyCounters")
    )));
    assert!(tokens_of(&card_definition("Nyxbloom Ancient")).contains(&(
        TokenKind::Variant,
        name_value("ReplacementEffect::MultiplyTappedMana")
    )));
    assert!(caradora.contains(&(TokenKind::Text, name_value("Vehicle"))));
    let mut definition = card_definition("Doubling Season");
    let managym::state::card::ReplacementEffect::ModifyCounters { effects_only, .. } =
        Arc::make_mut(&mut definition.printed)
            .replacement_effects
            .get_mut(1)
            .unwrap()
    else {
        panic!("counter rule")
    };
    *effects_only = false;
    assert_ne!(doubling, tokens_of(&definition));
}

#[test]
fn merchant_counted_tap_cost_reaches_learning_tokens() {
    let definition = managym_cards::catalog()
        .iter()
        .find(|object| object.name == "The Cabbage Merchant")
        .unwrap();
    let tokens = tokens_of(&ObjectDefinition::card(definition));
    let cost = tokens
        .iter()
        .position(|token| *token == (TokenKind::Structure, name_value("TapCost")))
        .unwrap();
    let count = tokens[cost..]
        .iter()
        .position(|token| *token == (TokenKind::Field, name_value("count")))
        .unwrap()
        + cost;
    assert_eq!(tokens[count + 1], (TokenKind::Integer, 2));
    assert!(tokens[cost..count].contains(&(TokenKind::Text, name_value("Food"))));
}

#[test]
fn turn_state_records_life_spells_graveyard_entries_and_restricted_mana() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::card_of,
        play::{cast, settle},
    };
    // Life and spells are counted per seat.
    let mut s = five_color_setup(&["Bloodchief Ascension", "Lightning Strike"]);
    cast(&mut s, "Lightning Strike");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.force_permanent_on_battlefield(0, "Bloodchief Ascension");
    let view = observe(&s, 0);
    assert_eq!(
        (
            view.agent.turn_history.life_lost,
            view.opponent.turn_history.life_lost
        ),
        (0, 3)
    );
    assert_eq!((view.agent.spells_cast, view.opponent.spells_cast), (1, 0));

    // A graveyard card put there from the battlefield, read by Brought Back
    // in the viewer's hand.
    let mut s = five_color_setup(&["Brought Back", "Gray Ogre", "Lightning Strike"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    cast(&mut s, "Lightning Strike");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    force_new_card_in_hand(&mut s, 0, "Brought Back");
    let observation = Observation::for_player(s.game(), PlayerId(0));
    let slot = observation
        .agent_cards
        .iter()
        .position(|object| object.id == current_object(&s, ogre_card).id.0 as i32)
        .expect("graveyard row");
    assert!(observation.agent_cards[slot].from_battlefield_this_turn);
    assert_eq!(
        observation
            .agent_cards
            .iter()
            .filter(|card| card.from_battlefield_this_turn)
            .count(),
        1
    );

    // Powerstone mana in a pool (its production is exercised by the
    // castability test in `tests/cards/bro.rs`).
    let mut s = five_color_setup(&["Gray Ogre"]);
    s.game_mut().state.players[0].mana_pool = managym::state::mana::Mana::restricted_to(
        managym::state::mana::ManaRestriction::ExceptNonartifactSpells,
        [0, 0, 0, 0, 0, 1],
    )
    .into();
    let view = observe(&s, 0);
    let mana = &view.agent.restricted_mana[0];
    assert!(mana.except_nonartifact_spells);
    assert_eq!(mana.mana, [0, 0, 0, 0, 0, 1]);
}

#[test]
fn release_and_lita_tokens_preserve_identity_and_expose_their_rules() {
    let pack = default_content_pack();
    let plain = pack
        .definition(pack.token_id("token.plain_spirit").unwrap())
        .unwrap();
    let tla = pack
        .definition(pack.token_id("token.spirit").unwrap())
        .unwrap();
    assert_ne!(tokens_of(plain), tokens_of(tla));
    let zeppelin = pack
        .definition(pack.token_id("token.zeppelin").unwrap())
        .unwrap();
    assert!(tokens_of(zeppelin).contains(&(TokenKind::Variant, name_value("Keyword::flying"))));
    for variant in ["PaymentCost::TapPower", "Toward::Crew"] {
        assert!(
            tokens_of(zeppelin).contains(&(TokenKind::Variant, name_value(variant))),
            "{variant}"
        );
    }

    let release = pack
        .definition(pack.definition_id("Release to Memory").unwrap())
        .unwrap();
    let rules = tokens_of(release);
    for variant in [
        "EffectValue::Objects",
        "ObjectSelector::Moved",
        "CardType::Creature",
    ] {
        assert!(
            rules.contains(&(TokenKind::Variant, name_value(variant))),
            "{variant}"
        );
    }
    assert!(rules.contains(&(TokenKind::Field, name_value("predicate"))));

    let (mut game, _) = ogre_game();
    let plain_id = game.create_token(plain.key, PlayerId(0)).unwrap();
    let tla_id = game.create_token(tla.key, PlayerId(0)).unwrap();
    let vehicle = game.create_token(zeppelin.key, PlayerId(0)).unwrap();
    let view = Observation::for_player(&game, PlayerId(0));
    let plain = visible_permanent(&game, &view, plain_id);
    let tla = visible_permanent(&game, &view, tla_id);
    assert_ne!(plain.registry_key, tla.registry_key);
    assert!(!plain.keywords.has(Keyword::Flying));
    assert!(!tla.keywords.has(Keyword::Flying));
    let vehicle = visible_permanent(&game, &view, vehicle);
    assert!(vehicle.keywords.has(Keyword::Flying));
    assert!(!vehicle.card_types.is_creature);
    assert!(vehicle.card_types.is_artifact);
    assert_eq!((vehicle.power, vehicle.toughness), (5, 5));
}

#[test]
fn pooled_mana_expiry_preserves_totals_beyond_one_class_capacity() {
    let mut s = five_color_setup(&["Animal Attendant"]);
    s.set_player_mana_pool(0, "255");
    s.game_mut().state.players[0].mana_pool.add(
        &managym::state::mana::Mana::parse("1")
            .with_expiry(managym::state::mana::ManaExpiry::EndOfCombat),
        None,
    );
    for viewer in [0, 1] {
        let observation = Observation::for_player(s.game(), PlayerId(viewer));
        let player = if viewer == 0 {
            &observation.agent
        } else {
            &observation.opponent
        };
        assert_eq!(player.mana[5], 256);
        assert_eq!(player.combat_mana, 1);
        assert_eq!(player.pooled_mana_classes.len(), 1);
        assert!(player.pooled_mana_classes[0].combat);
        assert_eq!(player.pooled_mana_classes[0].expiry, "end_of_combat");
        assert_eq!(player.pooled_mana_classes[0].mana[5], 1);
        let class = &player.pooled_mana_classes[0];
        assert_eq!(class.effect, None);
        assert_eq!(class.restriction, None);
        let serialized = serde_json::to_value(class).unwrap();
        assert!(serialized.get("effect").is_none());
        assert!(serialized.get("restriction").is_none());
        assert_eq!(
            serde_json::from_value::<managym::agent::observation::PooledManaClassData>(serialized)
                .unwrap(),
            *class
        );
    }
}

#[test]
fn library_knowledge_positions_reach_their_named_rows() {
    let mut s = five_color_setup(&["Hakoda, Selfless Commander"]);
    s.force_permanent_on_battlefield(0, "Hakoda, Selfless Commander");
    s.game_mut().scenario_refresh_priority().unwrap();
    let observation = Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(observation.agent.known_library.len(), 1);
    assert!(observation.agent.known_library.contains_key(&0));
    let other = Observation::for_player(s.game(), PlayerId(1));
    assert!(other.opponent.known_library.is_empty());
}

#[test]
fn lunar_insight_catalog_tokens_describe_its_draw_amount() {
    let tokens = tokens_of(&card_definition("Lunar Insight"));
    for variant in [
        "Effect::DrawCards",
        "EffectValue::Property",
        "ObjectProperty::ManaValue",
        "Aggregate::Distinct",
        "ObjectSelector::Each",
        "CardType::Land",
    ] {
        assert!(
            tokens.contains(&(TokenKind::Variant, name_value(variant))),
            "{variant}"
        );
    }
    assert!(tokens.contains(&(TokenKind::Field, name_value("none_of"))));
}

#[test]
fn felling_blow_catalog_tokens_describe_both_instructions() {
    let tokens = tokens_of(&card_definition("Felling Blow"));
    for variant in ["Effect::PutCounters", "Effect::DealDamage"] {
        assert!(
            tokens.contains(&(TokenKind::Variant, name_value(variant))),
            "{variant}"
        );
    }
}

#[test]
fn paranormal_analyst_catalog_tokens_move_the_remembered_card() {
    let tokens = tokens_of(&card_definition("Paranormal Analyst"));
    for variant in ["Effect::Move", "ObjectSelector::Remembered"] {
        assert!(
            tokens.contains(&(TokenKind::Variant, name_value(variant))),
            "{variant}"
        );
    }
}

#[test]
fn drake_hatcher_catalog_tokens_bind_damage_and_price_the_drake() {
    let tokens = tokens_of(&card_definition("Drake Hatcher"));
    for variant in [
        "EffectValue::TriggeringAmount",
        "Effect::PutCounters",
        "Effect::CreateToken",
    ] {
        assert!(
            tokens.contains(&(TokenKind::Variant, name_value(variant))),
            "{variant}"
        );
    }
    assert!(tokens.contains(&(
        TokenKind::Variant,
        name_value("PaymentCost::RemoveCounters")
    )));
}

#[test]
fn self_entry_adds_to_the_learning_tokens_for_another_nontoken_cat() {
    let another = TriggerSubject::another_you_control(
        CardPredicate::subtype("Cat").and_not(CardPredicate::token()),
    );
    let encode = |subject| {
        tokens_of(&ObjectDefinition::face(PrintedCharacteristics {
            abilities: vec![TriggeredAbility {
                condition: TriggerCondition::EntersTheBattlefield {
                    subject,
                    per: managym_state::ability::Per::Object,
                },
                intervening_if: None,
                program: vec![Effect::create_tokens("token.cat_1_1_w", 1)].into(),
            }],
            ..Default::default()
        }))
    };
    assert_ne!(
        encode(another.clone()),
        encode(TriggerSubject::ThisOr(Box::new(another)))
    );
}

#[test]
fn every_static_and_cost_variant_covers_the_cost_modification_parts() {
    let witnesses: &[(&str, &[&str])] = &[
        ("Allies at Last", &["CostSubject::This"]),
        (
            "Aang, Master of Elements",
            &[
                "CostSubject::Spells",
                "CastOrigin::Any",
                "CostChange::Reduce",
                "ManaAmount::Mana",
            ],
        ),
        (
            "Bilbo, Thief in the Night",
            &["CastOrigin::OutsideHand", "ManaAmount::Generic"],
        ),
        ("Training Grounds", &["CostSubject::Activated"]),
        ("Firion, Wild Rose Warrior", &["CostSubject::ThisActivated"]),
        ("Dwarven Mauler", &["CostTarget::This"]),
        ("Warrior's Blades", &["CostTarget::Matching"]),
        ("Officious Interrogation", &["CostTarget::BeyondFirst"]),
        ("Thalia, the Survivor", &["CostChange::Increase"]),
        ("Aven Interrupter", &["CastOrigin::GraveyardOrExile"]),
        (
            "Kíli the Resourceful",
            &["CostChange::Alternative", "TurnCount::EquipActivations"],
        ),
        ("Carth the Lion", &["CostChange::Loyalty"]),
        ("Fugitive Codebreaker", &["CostSubject::ThisDisguise"]),
    ];
    for (card, expected) in witnesses {
        let tokens = tokens_of(&card_definition(card));
        for name in *expected {
            assert!(
                tokens.contains(&(TokenKind::Variant, name_value(name))),
                "{card} lacks {name}"
            );
        }
        assert!(
            tokens.contains(&(TokenKind::Structure, name_value("CostModification"))),
            "{card}"
        );
    }
}

#[test]
fn player_control_card_costs_and_trigger_threshold_reach_learning_tokens() {
    let bracelet = tokens_of(&card_definition("The Dominion Bracelet"));
    assert!(bracelet.contains(&(TokenKind::Field, name_value("cost_modifications"))));
    for variant in [
        "CostSubject::This",
        "CostChange::Reduce",
        "ManaAmount::Generic",
        "ObjectProperty::Power",
        "PaymentCost::Object",
        "ObjectSelector::Grantor",
        "How::Exiled",
    ] {
        assert!(
            bracelet.contains(&(TokenKind::Variant, name_value(variant))),
            "{variant}"
        );
    }
    let cube = tokens_of(&card_definition("Construct a Cosmic Cube"));
    assert!(cube.contains(&(
        TokenKind::Variant,
        name_value("TriggerCondition::NthCounter")
    )));
    assert!(cube.contains(&(TokenKind::Variant, name_value("Effect::WhenYouDo"))));
}

#[test]
fn wedding_ring_event_player_conditions_reach_learning_tokens() {
    let ring = tokens_of(&card_definition("Wedding Ring"));
    let restriction = (TokenKind::Field, name_value("player_condition"));
    assert_eq!(
        ring.iter().filter(|token| **token == restriction).count(),
        2
    );
    for name in [
        "Condition::YourTurn",
        "Condition::ControlsDistinctNamesAtLeast",
    ] {
        let token = (TokenKind::Variant, name_value(name));
        assert_eq!(
            ring.iter().filter(|entry| **entry == token).count(),
            2,
            "{name}"
        );
    }
}

#[test]
fn urzas_saga_catalog_tokens_include_both_printed_search_costs() {
    let pack = default_content_pack();
    let tokens = definition_tokens_unchecked(&card_definition("Urza's Saga"), pack).unwrap();
    let start = tokens
        .iter()
        .position(|token| *token == (TokenKind::Field as u16, name_value("any_of")))
        .unwrap();
    let alternatives = &tokens[start..];
    for cost in ["{0}", "{1}"] {
        let expected = rules_tokens_unchecked(&ManaCost::parse(cost), pack).unwrap();
        assert!(alternatives
            .windows(expected.len())
            .any(|tokens| tokens == expected));
    }
}

#[test]
fn mazes_end_exposes_its_distinct_name_threshold_and_win_instruction() {
    let maze = tokens_of(&card_definition("Maze's End"));
    let passage = tokens_of(&card_definition("Fabled Passage"));
    let condition = (
        TokenKind::Variant,
        name_value("Condition::ControlsDistinctNamesAtLeast"),
    );
    let threshold = [
        condition,
        (TokenKind::Field, name_value("count")),
        (TokenKind::Integer, 10),
    ];
    assert!(maze
        .windows(threshold.len())
        .any(|tokens| tokens == threshold));
    assert!(!passage.contains(&condition));
    assert!(maze.contains(&(TokenKind::Variant, name_value("Effect::WinGame"))));
}

#[test]
fn power_batch_catalog_tokens_distinguish_source_target_and_total() {
    for (name, selector) in [
        ("Halana and Alena, Partners", "ObjectSelector::This"),
        ("Surrak, the Hunt Caller", "ObjectSelector::Each"),
        ("Bulk Up", "ObjectSelector::Target"),
    ] {
        let tokens = tokens_of(&card_definition(name));
        for variant in [
            selector,
            "EffectValue::Property",
            "ObjectProperty::Power",
            "Aggregate::Sum",
        ] {
            assert!(
                tokens.contains(&(TokenKind::Variant, name_value(variant))),
                "{name}: {variant}"
            );
        }
    }
}

#[test]
fn counter_costs_state_and_untap_triggers_and_counter_counts_reach_the_tokens() {
    let tome = tokens_of(&card_definition("Mazemind Tome"));
    let amulet = tokens_of(&card_definition("Ravenous Amulet"));
    assert!(tome.contains(&(TokenKind::Variant, name_value("PaymentCost::AddCounters"))));
    assert!(tome.contains(&(TokenKind::Variant, name_value("TriggerCondition::State"))));
    assert!(tome.contains(&(TokenKind::Variant, name_value("Condition::Compare"))));
    assert!(amulet.contains(&(TokenKind::Variant, name_value("ObjectProperty::Counters"))));
    let pole = tokens_of(&card_definition("Fishing Pole"));
    for variant in [
        "PaymentCost::Object",
        "ObjectSelector::Grantor",
        "How::Tapped",
        "TriggerCondition::BecomesUntapped",
        "TriggerSubject::Attached",
    ] {
        assert!(
            pole.contains(&(TokenKind::Variant, name_value(variant))),
            "{variant}"
        );
    }
    for (tokens, kind) in [
        (&tome, "CounterKind::page"),
        (&amulet, "CounterKind::soul"),
        (&pole, "CounterKind::bait"),
    ] {
        assert!(
            tokens.contains(&(TokenKind::Variant, name_value(kind))),
            "{kind}"
        );
    }
}

/// A 17/3 trampling War Mammoth blocked by Llanowar Elves, paused on the
/// first combat damage assignment (1 through 17 to the Elves).
fn trample_assignment() -> (Scenario, PermanentId, PermanentId) {
    let mut s = Scenario::new(
        deck(&[("Forest", 24), ("War Mammoth", 16)]),
        deck(&[("Forest", 24), ("Llanowar Elves", 36)]),
        70213,
    );
    let mammoth = s.force_permanent_on_battlefield(0, "War Mammoth");
    let elves = s.force_permanent_on_battlefield(1, "Llanowar Elves");
    clear_summoning_sickness(&mut s, mammoth);
    until_end_of_turn(&mut s, mammoth, Modification::pump(14, 0));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    s.declare_attack();
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    s.declare_block();
    pass_until(&mut s, ActionSpaceKind::Modal);
    (s, mammoth, elves)
}

/// Combat damage is an announced amount: each offer writes its number in
/// `has_x`/`x`, so 15 and 16 stay distinct where the mode index saturates,
/// keeps its "assigns" wording, and focuses the attacker and the blocker.
#[test]
fn combat_damage_amounts_carry_their_value_and_focus_attacker_and_blocker() {
    let (s, mammoth, elves) = trample_assignment();
    let observation = Observation::for_player(s.game(), PlayerId(0));
    let offers = &observation.action_space.actions;
    assert_eq!(offers.len(), 17);
    let combatants = [mammoth, elves];
    let public_ids = combatants.map(|id| visible_permanent(s.game(), &observation, id).id);
    for (index, offer) in offers.iter().enumerate() {
        let amount = index + 1;
        assert!(offer.announces_x);
        assert_eq!(offer.mode_index, Some(amount));
        assert_eq!(
            offer.description,
            Some(format!(
                "War Mammoth assigns {amount} to Llanowar Elves, {} to defending player",
                17 - amount
            ))
        );
        assert_eq!(offer.focus, public_ids);
    }
}

/// The attacker, blocker and assigned damage are public battlefield state, so
/// a defender's possible world keeps the attacker's pending assignment.
#[test]
fn a_possible_world_keeps_a_pending_combat_damage_assignment() {
    use managym::possible_worlds::{MaterializeMode, PossibleWorldSpace};
    let (s, ..) = trample_assignment();
    let space = PossibleWorldSpace::for_viewer(s.game(), PlayerId(1));
    assert!(!space.worlds().is_empty());
    let expected = Observation::for_player(s.game(), PlayerId(0)).action_space;
    for index in 0..space.worlds().len().min(4) {
        let branch = space
            .materialize_index(
                s.game(),
                index,
                17,
                MaterializeMode::RefreshOpponentCommitment,
            )
            .expect("an assignment is a supported acting prompt");
        assert_eq!(
            branch.action_space().unwrap().actions,
            s.game().action_space().unwrap().actions
        );
        assert_eq!(
            Observation::for_player(&branch, PlayerId(0)).action_space,
            expected
        );
    }
}

#[test]
fn foundations_piles_and_target_divisions_are_in_the_card_programs() {
    for (name, kind) in [
        ("Curator of Destinies", "Effect::SeparatePiles"),
        ("Biogenic Upgrade", "EffectValue::TargetDivision"),
    ] {
        assert!(tokens_of(&card_definition(name)).contains(&(TokenKind::Variant, name_value(kind))));
    }
    assert!(tokens_of(&card_definition("Biogenic Upgrade"))
        .contains(&(TokenKind::Field, name_value("division"))));
}

#[test]
fn daybound_and_nightbound_are_keyword_facts_for_both_viewers() {
    let mut s = five_color_setup(&["Fearful Villager"]);
    let villager = s.force_permanent_on_battlefield(0, "Fearful Villager");
    for viewer in [0, 1] {
        assert!(visible_permanent(s.game(), &observe(&s, viewer), villager)
            .keywords
            .has(Keyword::Daybound));
    }
    s.game_mut().scenario_set_day_night(DayNight::Night);
    for viewer in [0, 1] {
        let view = observe(&s, viewer);
        assert!(visible_permanent(s.game(), &view, villager)
            .keywords
            .has(Keyword::Nightbound));
        assert_eq!(view.turn.day_night, Some(DayNight::Night));
    }
}

#[test]
fn changeling_is_a_keyword_fact_for_both_viewers() {
    let mut s = five_color_setup(&["Taurean Mauler"]);
    let mauler = s.force_permanent_on_battlefield(0, "Taurean Mauler");
    for viewer in [0, 1] {
        assert!(visible_permanent(s.game(), &observe(&s, viewer), mauler)
            .keywords
            .has(Keyword::Changeling));
    }
}

#[test]
fn shroud_is_a_keyword_fact_and_learning_token_for_both_viewers() {
    let (mut s, ogre) = ogre_state();
    let affected = on_permanent(&s, ogre);
    apply(
        &mut s,
        affected,
        Modification::AddKeywords(Keywords::of(&[Keyword::Shroud])),
    );
    for viewer in [0, 1] {
        let view = observe(&s, viewer);
        assert!(visible_permanent(s.game(), &view, ogre)
            .keywords
            .has(Keyword::Shroud));
        assert_eq!(effect(&view, "AddKeywords").keywords, ["shroud"]);
    }
    let shrouded = ObjectDefinition::face(PrintedCharacteristics {
        name: "Gray Ogre".into(),
        keywords: Keywords::of(&[Keyword::Shroud]),
        ..Default::default()
    });
    assert!(tokens_of(&shrouded).contains(&(TokenKind::Variant, name_value("Keyword::shroud"))));
}

#[test]
fn counted_bonuses_read_counters_on_the_source() {
    let mut s = five_color_setup(&["Gray Ogre"]);
    let source = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let recipient = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = card_of(&s, source);
    let bonus = ObjectSelector::This.property(
        ObjectProperty::Counters(CounterKind::Charge),
        Aggregate::Sum,
    );
    s.game_mut().state[card]
        .statics
        .push(StaticAbility::continuous(
            StaticScope::other_you_control(CardPredicate::creature()),
            None,
            vec![Modification::ModifyPt {
                power: bonus.clone(),
                toughness: bonus,
            }],
        ));
    crate::support::game::set_counters(&mut s, recipient, CounterKind::Charge, 5);
    assert_eq!(s.game().characteristics(recipient).pt(), (2, 2));
    crate::support::game::set_counters(&mut s, source, CounterKind::Charge, 2);
    for viewer in [0, 1] {
        let view = observe(&s, viewer);
        let p = visible_permanent(s.game(), &view, recipient);
        assert_eq!((p.power, p.toughness), (4, 4));
    }
}

#[test]
fn graveyard_replacements_encode_the_mover_destination_and_reveal_instruction() {
    for (name, mover, redirect) in [
        ("Progenitus", "This", "OwnerLibrary"),
        ("Darksteel Colossus", "This", "OwnerLibrary"),
        ("Gravebane Zombie", "ThisPermanent", "OwnerLibrary"),
        ("Dryad Militant", "Matching", "Exile"),
        ("Necrodominance", "Matching", "Exile"),
    ] {
        let tokens = tokens_of(&card_definition(name));
        for variant in [
            "ReplacementEffect::GraveyardInstead".to_owned(),
            format!("GraveyardMover::{mover}"),
            format!("ReplacementZone::{redirect}"),
        ] {
            assert!(
                tokens.contains(&(TokenKind::Variant, name_value(&variant))),
                "{name}: {variant}"
            );
        }
        if redirect == "OwnerLibrary" {
            assert!(tokens.contains(&(TokenKind::Field, name_value("reveal"))));
        }
        if mover == "Matching" {
            let includes_tokens =
                tokens.contains(&(TokenKind::Field, name_value("include_tokens")));
            assert_eq!(includes_tokens, name == "Necrodominance", "{name}");
        }
    }
}

#[test]
fn entry_scopes_encode_whose_permanents_enter_tapped() {
    for (name, scope) in [
        ("Orb of Dreams", "Matching"),
        ("Authority of the Consuls", "Matching"),
        ("Radiant Restraints", "EnchantedPlayer"),
        ("Zhao, the Moon Slayer", "Matching"),
    ] {
        let tokens = tokens_of(&card_definition(name));
        for variant in [
            "ReplacementEffect::EntersTapped".to_owned(),
            format!("EntryScope::{scope}"),
        ] {
            assert!(
                tokens.contains(&(TokenKind::Variant, name_value(&variant))),
                "{name}: {variant}"
            );
        }
    }
}

#[test]
fn foundations_replacement_programs_identify_their_subject_and_amount() {
    for (name, variants) in [
        (
            "Wilt-Leaf Liege",
            &["ReplacementEffect::DiscardedInstead"][..],
        ),
        (
            "Eruth, Tormented Prophet",
            &["ReplacementEffect::DrawInstead", "Effect::GrantPlay"][..],
        ),
        (
            "Kaya, Geist Hunter",
            &["ReplacementEffect::MultiplyTokens"][..],
        ),
        (
            "Myojin of Night's Reach",
            &["Condition::CastFrom", "Effect::DiscardHand"][..],
        ),
        (
            "Giada, Font of Hope",
            &[
                "EntryScope::Matching",
                "EffectValue::Objects",
                "ObjectSelector::Each",
            ][..],
        ),
        (
            "Prime Speaker Zegana",
            &[
                "EffectValue::Property",
                "ObjectProperty::Power",
                "Aggregate::Max",
                "ObjectSelector::Each",
            ][..],
        ),
        (
            "Banner of Kinship",
            &[
                "ReplacementEffect::AsEntersChoose",
                "EntryChoiceKind::CreatureType",
            ][..],
        ),
        ("Wildwood Scourge", &["EffectValue::X"][..]),
        (
            "Necrodominance",
            &[
                "ReplacementEffect::Skip",
                "StaticAbility::PlayerHas",
                "Modification::MaxHandSize",
                "MaxHandSize::Set",
                "Effect::ChooseValue",
                "EntryChoiceKind::LifeToPay",
                "EffectValue::ChosenNumber",
            ][..],
        ),
        (
            "Angel of Vitality",
            &["ReplacementEffect::ModifyLifeGain"][..],
        ),
        (
            "Bloodletter of Aclazotz",
            &["ReplacementEffect::ModifyLifeLoss"][..],
        ),
        ("Crystal Barricade", &["DamageTransform::PreventAll"][..]),
        (
            "Soul-Scar Mage",
            &["DamageTransform::ReplaceWithCounters"][..],
        ),
        (
            "Magma Pummeler",
            &["DamageTransform::PreventAndRemoveCounters"][..],
        ),
        (
            "Anti-Venom, Horrifying Healer",
            &[
                "DamageTransform::PreventAndAddCounters",
                "PreventionCounterAmount::PreventedDamage",
            ][..],
        ),
        ("Angel's Grace", &["Modification::DamageLifeFloor"][..]),
        (
            "Deflecting Palm",
            &[
                "Effect::ChooseDamageSource",
                "DamageSource::Selected",
                "DamageTransform::PreventNext",
            ][..],
        ),
        ("Dromoka's Command", &["DamageSource::Target"][..]),
        (
            "Library of Leng",
            &["ReplacementEffect::DiscardedInstead"][..],
        ),
        ("Pongify", &["Effect::Destroy", "Effect::CreateToken"][..]),
    ] {
        let program = tokens_of(&card_definition(name));
        for variant in variants {
            assert!(
                program.contains(&(TokenKind::Variant, name_value(variant))),
                "{name}: {variant}"
            );
        }
    }
}

/// A kicker paid by returning a land is part of the card's learning tokens
/// (not only a mana kicker), and the action space includes the PayOrNot offer.
#[test]
fn a_return_to_hand_kicker_reaches_the_learning_tokens_and_the_offer() {
    let card = card_definition("Chocobo Kick");
    let mut stripped = card.clone();
    Arc::make_mut(&mut stripped.printed)
        .additional_costs
        .clear();
    assert_ne!(tokens_of(&card), tokens_of(&stripped));

    let mut s = five_color_unfunded_setup(&[
        "Chocobo Kick",
        "Forest",
        "Mountain",
        "Hill Giant",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Forest");
    s.force_permanent_on_battlefield(0, "Mountain");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Hill Giant");
    let kick = force_new_card_in_hand(&mut s, 0, "Chocobo Kick");
    cast_card(&mut s, kick);
    let observation = Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(observation.action_space.actions.len(), 2);
}

/// A Tiered spell's tier prices reach the learning tokens: removing them
/// changes the definition's tokens.
#[test]
fn tiered_prices_reach_the_learning_tokens() {
    let card = card_definition("Fire Magic");
    let mut stripped = card.clone();
    let printed = Arc::make_mut(&mut stripped.printed);
    let Program::Modes(rule) = &mut printed.spell_effects else {
        panic!("a Tiered spell has modes");
    };
    rule.costs.clear();
    assert_ne!(tokens_of(&card), tokens_of(&stripped));
}

#[test]
fn moment_of_reckoning_reoffers_the_same_mode_under_trivial_skipping() {
    use crate::support::game::response_priority_setup;

    let mut s = response_priority_setup(&["Moment of Reckoning", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "3WWBB");
    cast(&mut s, "Moment of Reckoning");
    choose_mode(&mut s, 0);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    let observed = Observation::for_player(s.game(), PlayerId(0)).action_space;
    assert_eq!(
        observed
            .actions
            .iter()
            .map(|a| a.mode_index)
            .collect::<Vec<_>>(),
        [Some(0), None],
        "the viewer can repeat the selected mode or finish"
    );
    s.assert_exact_restore(|s| choose_mode(s, 0));
}

/// A player's granted protection reads as the same program a permanent's
/// does, described by its holder.
#[test]
fn player_protection_records_share_the_permanent_grants_program() {
    let observed = |quality| {
        let mut s = five_color_setup(&["Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let grant = protection(quality);
        apply(&mut s, Affected::Player(PlayerId(0)), grant.clone());
        let permanent = on_permanent(&s, ogre);
        apply(&mut s, permanent, grant);
        let observation = Observation::for_player(s.game(), PlayerId(0));
        let player = observation.agent.effects[0].clone();
        let granted = observation
            .agent_permanents
            .iter()
            .find_map(|permanent| permanent.effects.first())
            .expect("the permanent's grant")
            .clone();
        assert_eq!(player.modification, "GrantStatic");
        assert_eq!(player.program, granted.program);
        (player.program, player.description.unwrap())
    };
    let (everything, everything_text) = observed(SourceQuality::Everything);
    let (opponents, opponents_text) = observed(SourceQuality::Opponents);
    assert_ne!(everything, opponents);
    assert_eq!(everything_text, "Protection from everything");
    assert_eq!(opponents_text, "Protection from each opponent");
}

#[test]
fn party_thrasher_exposes_the_origin_of_its_convoke_grant() {
    let tokens = tokens_of(&card_definition("Party Thrasher"));
    for variant in [
        "StaticAbility::SpellsHaveAssist",
        "CastOrigin::Exile",
        "ManaPaymentAssist::Convoke",
    ] {
        assert!(
            tokens.contains(&(TokenKind::Variant, name_value(variant))),
            "{variant}"
        );
    }
}

/// CR 118.9 + CR 202.2: Dream Halls' "shares a color with the spell" relation
/// reaches the learning tokens of the grant that names it.
#[test]
fn a_color_sharing_alternative_cost_reaches_the_learning_tokens() {
    let ability = StaticAbility::SpellsHaveAlternative {
        who: Actor::AnyPlayer,
        predicate: CardPredicate::default(),
        origin: managym::state::cost_modification::CastOrigin::Any,
        once_each_turn: false,
        cost: Box::new(AlternativeCost::Pay {
            cost: Arc::new(PaymentCost::DiscardMatching(Box::new(
                CardPredicate::default().with_source(SourceRelation::SharesColorWithSource),
            ))),
            condition: None,
            cast_with: None,
        }),
    };
    let definition = ObjectDefinition::face(PrintedCharacteristics {
        name: "Gray Ogre".into(),
        statics: vec![ability],
        ..Default::default()
    });
    let tokens = definition_tokens_unchecked(&definition, default_content_pack()).unwrap();
    assert!(tokens.contains(&(
        TokenKind::Variant as u16,
        name_value("SourceRelation::SharesColorWithSource")
    )));
}

/// WOE 4's three shapes reach the learning tokens through their own fields:
/// an `Each` power floor, a target gated on a paid additional cost, and an
/// attacker count any player's attacks feed (CR 508.1a).
#[test]
fn woe_selector_target_and_attack_shapes_reach_the_learning_tokens() {
    use managym::cards::{content_pack::default_content_pack, tokens::rules_tokens};
    use managym_state::stack_object::AdditionalCostKind;
    let each = rules_tokens(
        &ObjectSelector::Each(Box::new(managym_state::ability::EachSelector {
            min_power: Some(Box::new(EffectValue::Fixed(4))),
            ..managym_state::ability::EachSelector::new(ObjectClause::creature())
        })),
        default_content_pack(),
    )
    .unwrap();
    assert!(each.contains(&(TokenKind::Field as u16, name_value("min_power"))));

    let gated = Effect::TargetClause {
        requirement: Box::new(TargetRequirement {
            only_if_paid: Some(AdditionalCostKind::Bargain),
            ..TargetRequirement::one(TargetSpec::creature())
        }),
        effects: vec![Effect::gain_life(1)],
    };
    assert!(
        tokens_of(&spell(vec![gated])).contains(&(TokenKind::Field, name_value("only_if_paid")))
    );

    let anyone = EffectValue::AttackedThisTurnBy {
        who: Actor::AnyPlayer,
        predicate: Box::new(CardPredicate::creature()),
    };
    let you = EffectValue::AttackedThisTurn(Box::new(CardPredicate::creature()));
    let anyone = rules_tokens(&anyone, default_content_pack()).unwrap();
    assert!(anyone.contains(&(TokenKind::Field as u16, name_value("who"))));
    assert!(!rules_tokens(&you, default_content_pack())
        .unwrap()
        .contains(&(TokenKind::Field as u16, name_value("who"))));
}

/// CR 700.2i: while a pawprint spell is still choosing modes, the announced
/// spell binds nothing yet, so the live chosen modes and remaining {P} must
/// reach every consumer or two different histories look identical.
#[test]
fn pawprint_choice_in_progress_shows_chosen_modes_and_remaining_budget() {
    let seen = |modes: usize| {
        let mut s = five_color_setup(&["Season of the Burrow"]);
        cast(&mut s, "Season of the Burrow");
        for _ in 0..modes {
            choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
        }
        let observation = Observation::for_player(s.game(), PlayerId(0));
        let context = s.game().decision_context(PlayerId(0)).expect("context");
        (observation.continuation, context.pending)
    };
    let (one_frames, one_pending) = seen(1);
    let (two_frames, two_pending) = seen(2);
    assert_ne!(one_frames, two_frames, "continuation must differ");
    assert!(one_pending.iter().any(|p| p == "4 {P} remaining"));
    assert!(two_pending.iter().any(|p| p == "3 {P} remaining"));
}

/// CR 603.7b + 514.2: Season of the Bold's waiting trigger is observed as
/// "until the end of your next turn" through the opponent's turn, and becomes
/// an ordinary "this turn" frame once its controller's next turn begins.
#[test]
fn season_of_the_bold_waiting_trigger_frame_moves_from_next_turn_to_this_turn() {
    let waiting = |s: &Scenario, viewer: usize| {
        observe(s, viewer)
            .continuation
            .into_iter()
            .find(|frame| frame.kind == 10)
            .expect("waiting trigger visible")
    };
    let mut s = five_color_setup(&["Season of the Bold"]);
    cast(&mut s, "Season of the Bold");
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 2, .. }));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    for viewer in [0, 1] {
        let frame = waiting(&s, viewer);
        assert!(frame.until_end_of_next_turn);
        assert!(!frame.this_turn);
        assert!(!frame.until_next_turn);
    }
    crate::support::play::next_precombat_main_of(&mut s, 1);
    assert!(waiting(&s, 1).until_end_of_next_turn, "opponent's turn");
    crate::support::play::next_precombat_main_of(&mut s, 0);
    for viewer in [0, 1] {
        let frame = waiting(&s, viewer);
        assert!(frame.this_turn);
        assert!(!frame.until_end_of_next_turn);
    }
}
