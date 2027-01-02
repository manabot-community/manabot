//! Constructed boards where one payment step changes the next step's rules.

use super::{counter_replacement_mana_setup, only_card_in_main, payment_game, step_action};
use crate::state::ability::DamageKind;
use crate::state::card::{ManaPaymentAssist, ManaPaymentAssists};
use crate::state::cost_modification::{CostModification, CostSubject};
use crate::{
    agent::action::Action,
    flow::{
        cast_permission::PlayGrant,
        decision::{Decision, Frame},
        game::Game,
        mana::{preview_action, PaymentMask, PaymentModel, PaymentPreviewState},
        payment::{
            CostComponent, CostPermissionContext, CostPip, Help, PaymentProgress, TapPayment,
        },
    },
    state::{
        ability::{
            Actor, Aggregate, Condition, Effect, EffectValue, ObjectProperty, ObjectSelector,
            PaymentCost, PlayerSelector, TurnCount,
        },
        card::{
            ActivatedAbilityDefinition, ActivationRestrictions, AdditionalCost, CardType,
            DamageRecipient, DamageSource, DamageTransform, Keyword, Keywords, ManaAbility,
            ReplacementEffect, Restriction, StaticAbility, StaticKeywordGrant, StaticScope,
        },
        effect::{EffectDuration, Modification},
        game_object::{ObjectId, PermanentId, PlayerId, Target},
        mana::{Color, Mana, ManaCost},
        payment::{How, Toward},
        permanent::CounterKind,
        permission::{PlayCost, PlayDuration, PlayKeyword, PlayTerms},
        player::{ManaFloats, ManaPayment},
        predicate::CardPredicate,
        stack_object::StackObject,
        zone::ZoneType,
    },
};

const PAYER: PlayerId = PlayerId(0);

fn put(game: &mut Game, name: &str) -> PermanentId {
    game.scenario_force_battlefield(PAYER, name, true).unwrap()
}

pub(crate) fn put_in_graveyard(game: &mut Game, name: &str) -> ObjectId {
    let card = game
        .state
        .zones
        .zone_objects(ZoneType::Library, PAYER)
        .iter()
        .copied()
        .find(|&card| game.state[card].name == name)
        .unwrap();
    game.move_object(card, ZoneType::Graveyard)
}

fn activate(permanent: PermanentId, ability_index: usize) -> Action {
    Action::ActivateAbility {
        player: PAYER,
        permanent,
        ability_index,
    }
}

fn tap(permanent: PermanentId) -> Action {
    Action::TapForMana {
        player: PAYER,
        permanent,
    }
}

fn offer(game: &Game, action: &Action) -> bool {
    game.action_space().unwrap().actions.contains(action)
}

fn pay_during_resolution(game: &mut Game, mana: &str, life: u32) {
    game.mana_floats[PAYER.0] = ManaFloats::All;
    let mut owed = vec![CostComponent::mana(ManaCost::parse(mana))];
    if life != 0 {
        owed.push(CostComponent::Life(life));
    }
    let mut payment = PaymentProgress::new(PAYER, owed, Vec::new(), Vec::new());
    payment.committed = true;
    game.continue_resolution(
        Frame::new(PAYER, Vec::new()),
        Some(Decision::Payment(payment)),
    )
    .unwrap();
    game.tick().unwrap();
}

fn choose_mana(game: &mut Game, output: &str) {
    let Decision::ManaChoice { choices, .. } =
        &game.state.suspended_decision.as_ref().unwrap().decision
    else {
        panic!("expected a mana choice");
    };
    let output = Mana::parse(output);
    let mode = choices.iter().position(|choice| *choice == output).unwrap();
    step_action(
        game,
        Action::ChooseMode {
            player: PAYER,
            mode,
        },
    )
    .unwrap();
}

fn finish_payment(game: &mut Game) {
    if game.state.suspended_decision.is_some() || game.pending_choice.is_some() {
        step_action(game, Action::PayCost { player: PAYER }).unwrap();
    }
    assert!(game.state.suspended_decision.is_none());
    assert!(game.pending_choice.is_none());
}

pub(crate) fn cast_offer(game: &Game, spell: ObjectId) -> Option<usize> {
    game.action_space()
        .unwrap()
        .actions
        .iter()
        .position(|action| matches!(action, Action::CastSpell { object, .. } if *object == spell))
}

fn graveyard_spell<const N: usize>(name: &str, deck: [(&str, usize); N]) -> (Game, ObjectId) {
    let mut game = payment_game(365, deck);
    game.keep_opening_hands();
    let card = only_card_in_main(&mut game, PAYER, name);
    let spell = game.move_object(card, ZoneType::Graveyard);
    (game, spell)
}

pub(crate) fn audience_flashback(forests: usize) -> (Game, ObjectId, PermanentId, PermanentId) {
    let (mut game, spell) = graveyard_spell(
        "Fire Nation Attacks",
        [
            ("Forest", 33),
            ("Mountain", 1),
            ("Dragonfly Swarm", 1),
            ("Raucous Audience", 1),
            ("Firebending Lesson", 3),
            ("Fire Nation Attacks", 1),
        ],
    );
    for _ in 0..3 {
        put_in_graveyard(&mut game, "Firebending Lesson");
    }
    let swarm = put(&mut game, "Dragonfly Swarm");
    let audience = put(&mut game, "Raucous Audience");
    put(&mut game, "Mountain");
    for _ in 0..forests {
        put(&mut game, "Forest");
    }
    game.scenario_refresh_priority().unwrap();
    assert_eq!(game.characteristics(swarm).power, 4);
    (game, spell, swarm, audience)
}

#[test]
fn cast_move_shrinks_audience_output_unless_floated_first() {
    let (mut game, spell, swarm, audience) = audience_flashback(6);
    assert!(cast_offer(&game, spell).is_none());

    game.mana_floats[PAYER.0] = ManaFloats::All;
    game.scenario_refresh_priority().unwrap();
    assert!(cast_offer(&game, spell).is_none());
    activate_for(&mut game, audience, 0, "GG");
    game.step(cast_offer(&game, spell).unwrap()).unwrap();
    finish_payment(&mut game);
    assert_eq!(game.characteristics(swarm).power, 3);
    assert_eq!(game.state.stack_objects.len(), 1);
}

#[test]
fn cast_move_preview_prices_flashback_after_the_graveyard_reduction_shrinks() {
    let (mut game, spell, _, _) = audience_flashback(6);
    game.state[spell]
        .statics
        .push(StaticAbility::from(CostModification::reduce(
            CostSubject::This,
            ObjectSelector::Zone(ZoneType::Graveyard).count(),
        )));
    game.scenario_refresh_priority().unwrap();
    let index = cast_offer(&game, spell).unwrap();
    let action = &game.action_space().unwrap().actions[index];
    let Action::CastSpell { profile, route, .. } = action else {
        unreachable!()
    };
    let cast = game
        .selected_priority_cast(
            PAYER,
            spell,
            *profile,
            *route,
            action.flash_cleanup_sacrifice(),
        )
        .unwrap();
    let quote = game.fixed_cast_price(PAYER, spell, &cast).unwrap();
    let price = crate::agent::ability_description::cost_description(&quote);
    assert_eq!(price, "{5}{R}");
    let preview = preview_action(&game, index);
    assert_eq!(preview.state, PaymentPreviewState::Exact);
    assert_eq!(preview.cost, Some(price));
}

#[test]
fn cast_move_preview_taps_audience_for_one_green_after_announcement() {
    let (mut game, spell, swarm, audience) = audience_flashback(7);
    let index = cast_offer(&game, spell).unwrap();
    let preview = preview_action(&game, index);
    assert_eq!(preview.state, PaymentPreviewState::Exact);
    let source = preview
        .sources
        .iter()
        .find(|source| source.label == "Raucous Audience")
        .unwrap();
    assert_eq!(source.output.amounts, Mana::parse("G").mana.map(u16::from));
    let produced = preview.pool_after_production.unwrap().amounts;
    assert_eq!(produced, Mana::parse("RGGGGGGGG").mana.map(u16::from));
    assert_eq!(game.characteristics(swarm).power, 4);

    game.step(index).unwrap();
    finish_payment(&mut game);
    assert!(game.live_permanent(audience).tapped);
    let Some(StackObject::Spell(paid)) = game.state.stack_objects.last() else {
        panic!("expected the paid flashback spell");
    };
    assert_eq!(paid.spent.amounts().map(u16::from), produced);
    for player in [PAYER, PlayerId(1)] {
        step_action(&mut game, Action::PassPriority { player }).unwrap();
    }
    assert_eq!(game.state.zones.size(ZoneType::Exile, PAYER), 1);
}

pub(crate) fn rubble_flashback() -> (Game, ObjectId, PermanentId) {
    let (mut game, spell) = graveyard_spell(
        "Tome Blast",
        [("Mountain", 38), ("Rubble Rouser", 1), ("Tome Blast", 1)],
    );
    let rouser = put(&mut game, "Rubble Rouser");
    for _ in 0..4 {
        put(&mut game, "Mountain");
    }
    game.scenario_refresh_priority().unwrap();
    (game, spell, rouser)
}

#[test]
fn cast_move_cannot_fund_rubble_rouser_with_the_flashback_spell() {
    let (mut game, spell, rouser) = rubble_flashback();
    assert!(cast_offer(&game, spell).is_none());
    let spare = put_in_graveyard(&mut game, "Mountain");
    game.scenario_refresh_priority().unwrap();
    game.step(cast_offer(&game, spell).unwrap()).unwrap();
    step_action(
        &mut game,
        Action::ChooseTarget {
            player: PAYER,
            target: Target::Player(PlayerId(1)),
        },
    )
    .unwrap();
    step_action(&mut game, activate(rouser, 0)).unwrap();
    let exile = Action::SelectCard {
        player: PAYER,
        object: spare,
    };
    if offer(&game, &exile) {
        step_action(&mut game, exile).unwrap();
    }
    choose_mana(&mut game, "R");
    finish_payment(&mut game);
    assert_eq!(game.state.zones.size(ZoneType::Exile, PAYER), 1);
    assert!(matches!(
        game.state.stack_objects.first(),
        Some(StackObject::Spell(_))
    ));
}

#[test]
fn cast_move_leaves_only_other_cards_for_mana_ability_costs() {
    for (source, lands, graveyard_lands) in [
        ("Molt Tender", 8, 0),
        ("Thornvault Forager", 7, 2),
        ("Cryptex", 8, 0),
    ] {
        let (mut game, spell) = graveyard_spell(
            "Fire Nation Attacks",
            [
                ("Mountain", 37),
                (source, 1),
                ("Gray Ogre", 1),
                ("Fire Nation Attacks", 1),
            ],
        );
        put(&mut game, source);
        for _ in 0..lands {
            put(&mut game, "Mountain");
        }
        for _ in 0..graveyard_lands {
            put_in_graveyard(&mut game, "Mountain");
        }
        game.scenario_refresh_priority().unwrap();
        assert!(cast_offer(&game, spell).is_none(), "{source}");

        // One extra card completes forage, and its mana value covers evidence 3.
        put_in_graveyard(&mut game, "Gray Ogre");
        game.scenario_refresh_priority().unwrap();
        assert!(cast_offer(&game, spell).is_some(), "{source}");
    }
}

#[test]
fn cast_move_from_hand_shrinks_maro_before_audience_taps() {
    let mut game = payment_game(
        365,
        [
            ("Forest", 37),
            ("Maro", 1),
            ("Raucous Audience", 1),
            ("Runeclaw Bear", 1),
        ],
    );
    game.keep_opening_hands();
    let spell = only_card_in_main(&mut game, PAYER, "Runeclaw Bear");
    for _ in 0..3 {
        game.scenario_force_card_in_hand(PAYER, "Forest").unwrap();
    }
    let maro = put(&mut game, "Maro");
    put(&mut game, "Raucous Audience");
    game.scenario_refresh_priority().unwrap();
    assert_eq!(game.characteristics(maro).power, 4);
    assert!(cast_offer(&game, spell).is_none());

    game.scenario_force_card_in_hand(PAYER, "Forest").unwrap();
    game.scenario_refresh_priority().unwrap();
    game.step(cast_offer(&game, spell).unwrap()).unwrap();
    assert_eq!(game.characteristics(maro).power, 4);
    finish_payment(&mut game);
}

#[test]
fn cast_move_from_exile_or_library_changes_zone_count_before_tapping() {
    for zone in [ZoneType::Exile, ZoneType::Library] {
        let mut game = payment_game(
            365,
            [
                ("Forest", 37),
                ("Gray Ogre", 1),
                ("Vizier of the Menagerie", 1),
                ("Runeclaw Bear", 1),
            ],
        );
        game.keep_opening_hands();
        let card = only_card_in_main(&mut game, PAYER, "Runeclaw Bear");
        if zone == ZoneType::Library {
            put(&mut game, "Vizier of the Menagerie");
        }
        let spell = game.move_object(card, zone);
        if zone == ZoneType::Exile {
            game.state.cast_permissions.grant(PlayGrant::new(
                spell,
                PAYER,
                PlayDuration::WhileInZone,
                PlayTerms::default(),
            ));
        }
        let reader = put(&mut game, "Gray Ogre");
        let count = game.state.zones.size(zone, PAYER) as i32;
        game.mana_floats[PAYER.0] = ManaFloats::All;
        set_conditional_mana(
            &mut game,
            reader,
            Condition::at_least(ObjectSelector::Zone(zone).count(), count),
        );
        game.scenario_refresh_priority().unwrap();
        assert!(cast_offer(&game, spell).is_none(), "{zone:?}");

        activate_for(&mut game, reader, 0, "GG");
        game.step(cast_offer(&game, spell).unwrap()).unwrap();
        finish_payment(&mut game);
        assert_eq!(game.state.zones.size(zone, PAYER) as i32, count - 1);
    }
}

fn grant_flashback(game: &mut Game, spell: ObjectId) {
    let mut grant = PlayGrant::new(
        spell,
        PAYER,
        PlayDuration::ThisTurn,
        PlayTerms::flashback(PlayCost::OwnManaCost),
    );
    grant.keyword = Some(PlayKeyword::Flashback);
    game.state.cast_permissions.grant(grant);
}

#[test]
fn cast_move_prevents_regrowth_from_targeting_itself() {
    let (mut game, spell) = graveyard_spell("Regrowth", [("Forest", 39), ("Regrowth", 1)]);
    grant_flashback(&mut game, spell);
    put(&mut game, "Forest");
    put(&mut game, "Forest");
    game.scenario_refresh_priority().unwrap();
    assert!(cast_offer(&game, spell).is_none());

    put_in_graveyard(&mut game, "Forest");
    game.scenario_refresh_priority().unwrap();
    assert!(cast_offer(&game, spell).is_some());
}

#[test]
fn cast_move_removes_the_only_legal_flashback_mode_when_swarm_shrinks() {
    let (mut game, spell) = graveyard_spell(
        "Sandbenders' Storm",
        [
            ("Forest", 34),
            ("Dragonfly Swarm", 1),
            ("Opt", 4),
            ("Sandbenders' Storm", 1),
        ],
    );
    grant_flashback(&mut game, spell);
    // No land to earthbend, so the destroy mode needs a creature with power 4.
    game.state
        .mana_pool_mut(PAYER)
        .add(&Mana::parse("CCCW"), None);
    for _ in 0..3 {
        put_in_graveyard(&mut game, "Opt");
    }
    let swarm = put(&mut game, "Dragonfly Swarm");
    game.scenario_refresh_priority().unwrap();
    assert_eq!(game.characteristics(swarm).power, 4);
    assert!(cast_offer(&game, spell).is_none());

    put_in_graveyard(&mut game, "Opt");
    game.scenario_refresh_priority().unwrap();
    game.step(cast_offer(&game, spell).unwrap()).unwrap();
    assert_eq!(game.characteristics(swarm).power, 4);
}

#[test]
fn lone_plain_tap_offers_one_fixed_action_and_credits_the_printed_activation() {
    use crate::flow::ability_coverage::{AbilityKind, CoverageKey};
    let mut game = payment_game(
        490,
        [
            ("Federation Outpost", 1),
            ("Forest", 38),
            ("Imprisoned in the Moon", 1),
        ],
    );
    game.keep_opening_hands();
    game.mana_payment[PAYER.0] = ManaPayment::Manual;
    let forest = put(&mut game, "Forest");
    let aura = put(&mut game, "Imprisoned in the Moon");
    assert!(game.attach_permanent_to(aura, forest));
    let land = put(&mut game, "Federation Outpost");
    game.ability_coverage = Some(Box::default());
    let face = game
        .coverage_face(game.permanent_object(land).unwrap())
        .unwrap();
    let key = CoverageKey(face, AbilityKind::Activated, 0);
    pay_during_resolution(&mut game, "1", 0);
    let actions = &game.action_space().unwrap().actions;
    for permanent in [land, forest] {
        assert_eq!(actions.iter().filter(|a| **a == tap(permanent)).count(), 1);
        assert!(!offer(&game, &activate(permanent, 0)));
    }
    assert!(game.coverage_offer_matches(&tap(land), |k| k == key));
    step_action(&mut game, tap(land)).unwrap();
    assert_eq!(game.coverage_sink().counts[&key].resolved, 1);
    assert!(game.state.permanents[land].as_ref().unwrap().tapped);
}

#[test]
fn lone_plain_tap_still_pays_activation_taxes() {
    let mut game = payment_game(490, [("Federation Outpost", 40)]);
    game.keep_opening_hands();
    let land = put(&mut game, "Federation Outpost");
    let object = game.permanent_object(land).unwrap();
    game.state[object]
        .statics
        .push(StaticAbility::from(CostModification::increase(
            CostSubject::ThisActivated { ability: None },
            1,
        )));
    let model = PaymentModel::current(&game, PAYER, None);
    assert!(model.sources[0].fixed.is_none());
    assert_eq!(model.sources[0].abilities.len(), 1);
    assert!(!game.can_pay_with_mana_abilities(PAYER, &ManaCost::parse("1"), None));
}

#[test]
fn player_activation_locks_agree_for_priority_payment_and_direct_mana_abilities() {
    for (rule, allowed) in [
        (Modification::CantCastOrActivateNonmana, true),
        (Modification::CantCastOrActivate, false),
    ] {
        let mut game = payment_game(363, [("Forest", 38), ("Gray Ogre", 2)]);
        game.keep_opening_hands();
        only_card_in_main(&mut game, PAYER, "Gray Ogre");
        let source = put(&mut game, "Forest");
        let object = game.live_permanent(source).object;
        game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
            costs: vec![PaymentCost::source(How::Tapped)],
            effects: vec![Effect::add_mana(Mana::parse("R"))].into(),
            ..Default::default()
        }];
        game.mana_floats[PAYER.0] = ManaFloats::All;
        game.apply_continuous(
            None,
            PAYER,
            [crate::state::effect::Affected::Player(PAYER)],
            rule,
            EffectDuration::EndOfTurn,
        );
        game.scenario_refresh_priority().unwrap();
        assert_eq!(offer(&game, &activate(source, 0)), allowed);
        assert_eq!(
            game.can_pay_mana_cost(PAYER, &ManaCost::parse("R")),
            allowed
        );
        assert_eq!(
            game.activate_ability_action(PAYER, source, 0).is_ok(),
            allowed
        );
    }
}

#[test]
fn nyxbloom_still_multiplies_after_the_last_mana_trigger_leaves() {
    let mut game = payment_game(
        361,
        [
            ("Nyxbloom Ancient", 1),
            ("Kinnan, Bonder Prodigy", 1),
            ("Sol Ring", 1),
            ("Forest", 37),
        ],
    );
    game.keep_opening_hands();
    put(&mut game, "Nyxbloom Ancient");
    put(&mut game, "Sol Ring");
    let kinnan = put(&mut game, "Kinnan, Bonder Prodigy");
    let source = game.live_permanent(kinnan).object;
    let seven = ManaCost::parse("{7}");
    assert_eq!(game.producible_mana(PAYER), Mana::parse("CCCCCCC"));
    assert!(game.can_pay_mana_cost(PAYER, &seven));

    game.move_object(source, ZoneType::Graveyard);
    assert!(game.with_layer_board(|board| board.mana_trigger_sources[PAYER.0].is_empty()));
    assert_eq!(game.producible_mana(PAYER), Mana::parse("CCCCCC"));
    assert!(!game.can_pay_mana_cost(PAYER, &seven));
    assert!(game.can_pay_mana_cost(PAYER, &ManaCost::parse("{6}")));
}

#[test]
fn announced_counted_taps_cannot_spend_the_same_tap_as_mana() {
    let mut game = payment_game(363, [("Forest", 37), ("Mountain", 1), ("Gray Ogre", 2)]);
    game.keep_opening_hands();
    let source = put(&mut game, "Forest");
    let red = put(&mut game, "Mountain");
    let first = put(&mut game, "Gray Ogre");
    let source_object = game.permanent_object(source).unwrap();
    game.state[source_object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::tap(
            CardPredicate::default().with(|fields| {
                fields.any_of = ["Mountain", "Gray Ogre"]
                    .into_iter()
                    .map(|name| {
                        CardPredicate::default().with(|fields| fields.named = Some(name.into()))
                    })
                    .collect()
            }),
            2,
        )],
        mana_cost: ManaCost::parse("R"),
        effects: vec![Effect::gain_life(1)].into(),
        ..Default::default()
    }];
    game.mana_floats[PAYER.0] = ManaFloats::All;
    only_card_in_main(&mut game, PAYER, "Forest");
    game.scenario_refresh_priority().unwrap();
    assert!(!offer(&game, &activate(source, 0)));

    let second = put(&mut game, "Gray Ogre");
    game.state
        .change_counters(second, CounterKind::PlusOnePlusOne, 1);
    game.scenario_refresh_priority().unwrap();
    step_action(&mut game, activate(source, 0)).unwrap();
    let select = |permanent| Action::SelectCard {
        player: PAYER,
        object: game.permanent_object(permanent).unwrap(),
    };
    let [red_as_cost, first_choice, second_choice] = [red, first, second].map(select);
    assert!(!offer(&game, &red_as_cost));
    assert!(offer(&game, &first_choice));
    assert!(offer(&game, &second_choice));
    step_action(&mut game, first_choice).unwrap();
    assert!(!offer(&game, &red_as_cost));
    step_action(&mut game, second_choice).unwrap();
    assert!(!game.live_permanent(first).tapped);
    assert!(!game.live_permanent(second).tapped);
    step_action(&mut game, tap(red)).unwrap();
    finish_payment(&mut game);
    assert!(game.live_permanent(first).tapped);
    assert!(game.live_permanent(second).tapped);
    assert!(game.live_permanent(red).tapped);
}

#[test]
fn coupled_payer_replacement_requires_the_completing_order() {
    let output = Effect::If {
        condition: Box::new(Condition::at_least(
            ObjectSelector::each_you_control(
                CardPredicate::creature().with(|fields| fields.min_power = Some(6)),
            )
            .count(),
            1,
        )),
        then: vec![Effect::add_mana(Mana::parse("GG"))],
        otherwise: vec![Effect::add_mana(Mana::parse("G"))],
    };
    for skip_trivial in [false, true] {
        let (mut env, ogre) = counter_replacement_mana_setup(output.clone());
        let game = env.fixture_game_mut();
        let source = game.permanent_object(ogre).unwrap();
        // Retain a priority choice after payment so the spell stays on the
        // stack for inspection with trivial-decision skipping enabled.
        game.state[source]
            .activated_abilities
            .push(ActivatedAbilityDefinition {
                costs: vec![PaymentCost::source(How::Sacrificed)],
                effects: vec![Effect::gain_life(1)].into(),
                ..Default::default()
            });
        let spell = only_card_in_main(game, PAYER, "Gray Ogre");
        game.state[spell].mana_cost = Some(ManaCost::parse("GG"));
        game.scenario_refresh_priority().unwrap();
        game.step(cast_offer(game, spell).unwrap()).unwrap();
        game.skip_trivial = skip_trivial;
        step_action(game, activate(ogre, 0)).unwrap();

        if !skip_trivial {
            let Decision::OrderReplacement { candidates, .. } =
                &game.state.suspended_decision.as_ref().unwrap().decision
            else {
                panic!("expected counter replacement order");
            };
            let caradora = candidates
                .iter()
                .position(|candidate| {
                    matches!(
                        candidate.effect.declared(),
                        Some(ReplacementEffect::ModifyCounters { additional: 1, .. })
                    )
                })
                .unwrap();
            assert_eq!(candidates.len(), 2);
            assert_eq!(
                game.action_space().unwrap().actions,
                [Action::ChooseMode {
                    player: PAYER,
                    mode: caradora
                }]
            );
            let models = || game.payment_cache.borrow().coupled.replacement_models;
            let before = models();
            assert_eq!(
                game.suspended_decision_action_space()
                    .unwrap()
                    .actions
                    .len(),
                1
            );
            assert_eq!(models() - before, 1);
            let pending = game.state.deterministic_hash();
            let err = game
                .execute_decision_action(&Action::ChooseMode {
                    player: PAYER,
                    mode: 1 - caradora,
                })
                .unwrap_err();
            assert!(err.0.contains("cannot complete the payment"));
            assert_eq!(
                game.payment_cache.borrow().coupled.replacement_models - before,
                2
            );
            assert_eq!(game.state.deterministic_hash(), pending);
            step_action(
                game,
                Action::ChooseMode {
                    player: PAYER,
                    mode: caradora,
                },
            )
            .unwrap();
            choose_mana(game, "GG");
            finish_payment(game);
        }
        assert_eq!(
            game.state.permanents[ogre]
                .as_ref()
                .unwrap()
                .counter_count(CounterKind::PlusOnePlusOne),
            4
        );
        assert_eq!(game.state.stack_objects.len(), 1);
    }
}

#[test]
fn coupled_opponent_replacement_requires_every_order_to_complete() {
    let mut game = payment_game(352, [("Forest", 37), ("Gray Ogre", 3)]);
    game.keep_opening_hands();
    game.mana_floats[PAYER.0] = ManaFloats::All;
    let damage = put(&mut game, "Gray Ogre");
    let reader = put(&mut game, "Gray Ogre");
    let damage_object = game.permanent_object(damage).unwrap();
    game.state[damage_object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Tapped)],
        effects: vec![
            Effect::add_mana(Mana::parse("R")),
            Effect::deal_damage(1, ObjectSelector::Players(PlayerSelector::EachOpponent)),
        ]
        .into(),
        ..Default::default()
    }];
    game.state[damage_object].replacement_effects = [
        DamageTransform::Double,
        DamageTransform::add(EffectValue::Fixed(1)),
    ]
    .into_iter()
    .map(|transform| ReplacementEffect::ModifyDamage {
        source: DamageSource::This,
        recipient: DamageRecipient::player_or_their_permanents(Actor::Opponent),
        kind: DamageKind::Noncombat,
        transform,
    })
    .collect();
    let reader_object = game.permanent_object(reader).unwrap();
    let green_for_damage = |amount| Effect::If {
        condition: Box::new(Condition::at_least(
            EffectValue::this_turn_count(PlayerSelector::EachOpponent, TurnCount::LifeLost),
            amount,
        )),
        then: vec![Effect::add_mana(Mana::parse("GG"))],
        otherwise: vec![Effect::add_mana(Mana::parse("G"))],
    };
    game.state[reader_object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Tapped)],
        effects: vec![green_for_damage(4)].into(),
        ..Default::default()
    }];

    let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    game.state[spell].mana_cost = Some(ManaCost::parse("RGG"));
    game.scenario_refresh_priority().unwrap();
    assert!(cast_offer(&game, spell).is_none());

    // Once either damage total suffices, the cast can begin. The opponent
    // retains both choices even though the payer is still paying.
    game.state[reader_object].activated_abilities[0]
        .effects
        .effects_mut()
        .unwrap()[0] = green_for_damage(3);
    game.scenario_refresh_priority().unwrap();
    game.step(cast_offer(&game, spell).unwrap()).unwrap();
    step_action(&mut game, activate(damage, 0)).unwrap();
    let opponent = PlayerId(1);
    assert_eq!(
        game.action_space().unwrap().actions,
        [
            Action::ChooseMode {
                player: opponent,
                mode: 0
            },
            Action::ChooseMode {
                player: opponent,
                mode: 1
            },
        ]
    );
    step_action(
        &mut game,
        Action::ChooseMode {
            player: opponent,
            mode: 0,
        },
    )
    .unwrap();
    choose_mana(&mut game, "R");
    step_action(&mut game, activate(reader, 0)).unwrap();
    choose_mana(&mut game, "GG");
    finish_payment(&mut game);
    assert_eq!(game.state.stack_objects.len(), 1);
}

#[test]
fn coupled_delve_counts_only_sacrifices_that_reach_the_graveyard() {
    for exile in [false, true] {
        let mut game = payment_game(353, [("Forest", 38), ("Gray Ogre", 2)]);
        game.keep_opening_hands();
        let source = put(&mut game, "Gray Ogre");
        let object = game.permanent_object(source).unwrap();
        game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
            costs: vec![
                PaymentCost::source(How::Tapped),
                PaymentCost::source(How::Sacrificed),
            ],
            effects: vec![Effect::add_mana(Mana::parse("G"))].into(),
            ..Default::default()
        }];
        if exile {
            game.apply_continuous(
                None,
                PAYER,
                [game.affected_permanent(source).unwrap()],
                Modification::replacement(ReplacementEffect::exile_this_instead_of_dying()),
                EffectDuration::Indefinite,
            );
        }
        let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
        game.state[spell].mana_cost = Some(ManaCost::parse("1G"));
        game.state[spell].mana_assists = ManaPaymentAssists::new([ManaPaymentAssist::Delve]);
        game.scenario_refresh_priority().unwrap();
        let cast = cast_offer(&game, spell);
        if exile {
            assert!(cast.is_none());
            continue;
        }
        game.step(cast.unwrap()).unwrap();
        step_action(&mut game, activate(source, 0)).unwrap();
        choose_mana(&mut game, "G");
        let sacrificed = game.state.zones.zone_objects(ZoneType::Graveyard, PAYER)[0];
        step_action(
            &mut game,
            Action::SelectCard {
                player: PAYER,
                object: sacrificed,
            },
        )
        .unwrap();
        finish_payment(&mut game);
        assert_eq!(game.state.stack_objects.len(), 1);
    }
}

#[test]
fn coupled_mana_uses_haste_before_removing_its_counter() {
    let mut game = payment_game(354, [("Forest", 39), ("Gray Ogre", 1)]);
    game.keep_opening_hands();
    let source = game
        .scenario_force_battlefield(PAYER, "Gray Ogre", false)
        .unwrap();
    let object = game.permanent_object(source).unwrap();
    let kind = CounterKind::PlusOnePlusOne;
    game.state.change_counters(source, kind, 1);
    game.state[object]
        .statics
        .push(StaticAbility::KeywordGrant(StaticKeywordGrant {
            scope: StaticScope::This,
            condition: Some(Condition::at_least(
                ObjectSelector::This.property(ObjectProperty::Counters(kind), Aggregate::Sum),
                1,
            )),
            keywords: Keywords::of(&[Keyword::Haste]),
        }));
    game.state[object].activated_abilities = vec![
        ActivatedAbilityDefinition {
            costs: vec![PaymentCost::source(How::Tapped)],
            effects: vec![Effect::add_mana(Mana::parse("G"))].into(),
            ..Default::default()
        },
        ActivatedAbilityDefinition {
            costs: vec![PaymentCost::remove_counters(kind, 1)],
            effects: vec![Effect::add_mana(Mana::parse("R"))].into(),
            ..Default::default()
        },
    ];
    pay_during_resolution(&mut game, "GR", 0);

    assert!(offer(&game, &activate(source, 0)));
    assert!(!offer(&game, &activate(source, 1)));
    step_action(&mut game, activate(source, 0)).unwrap();
    choose_mana(&mut game, "G");
    step_action(&mut game, activate(source, 1)).unwrap();
    choose_mana(&mut game, "R");
    finish_payment(&mut game);
}

fn time_tap() -> ActivatedAbilityDefinition {
    ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Tapped)],
        effects: vec![
            Effect::add_mana(Mana::parse("U")),
            Effect::remove_counter(ObjectSelector::This, CounterKind::Time),
        ]
        .into(),
        ..Default::default()
    }
}

#[test]
fn time_taps_match_native_payment_with_and_without_counters() {
    use crate::flow::mana::{ManaActivationKind, Obligation, PaymentCandidate, SourceReservation};
    for counters in [0, 3] {
        let mut game = payment_game(355, [("Forest", 39), ("Gray Ogre", 1)]);
        game.keep_opening_hands();
        let payer = put(&mut game, "Gray Ogre");
        let forest = put(&mut game, "Forest");
        let object = game.permanent_object(payer).unwrap();
        game.state[object].activated_abilities = vec![time_tap()];
        game.state
            .change_counters(payer, CounterKind::Time, counters);
        let model = PaymentModel::current(&game, PAYER, None);
        let pool = game.pooled_mana(PAYER);
        for (cost, payable) in [("GU", true), ("UU", false), ("2U", false)] {
            let owed = [Obligation::mana(ManaCost::parse(cost))];
            let problem = model.problem(&pool, &owed);
            assert_eq!(problem.witness().is_some(), payable);
            assert_eq!(problem.is_feasible(), payable);
            assert!(!problem.reserving_tap(payer).is_feasible());
            for step in [
                PaymentCandidate::Produce(forest, ManaActivationKind::FixedTap),
                PaymentCandidate::Produce(payer, ManaActivationKind::Activated(0)),
            ] {
                assert_eq!(
                    model.coupled.as_ref().unwrap().time_taps_payable(
                        &model,
                        &pool,
                        &owed,
                        Some(&step)
                    ),
                    Some(payable)
                );
                assert_eq!(
                    model.problem(&pool, &owed).witness_after(step).is_some(),
                    payable
                );
            }
        }
        if counters > 0 {
            let mut reserved = model.clone();
            reserved.reserve(SourceReservation::Counters {
                permanent: payer,
                kind: CounterKind::Time,
                amount: counters,
            });
            assert_eq!(
                reserved
                    .coupled
                    .as_ref()
                    .unwrap()
                    .time_taps_payable(&reserved, &pool, &[], None),
                None
            );
        }
    }
}

#[test]
fn time_taps_count_only_the_selected_output_during_payment() {
    use crate::flow::mana::PaymentCandidate;

    let mut game = payment_game(355, [("Forest", 37), ("Gray Ogre", 3)]);
    game.keep_opening_hands();
    let [first, second, choice] = std::array::from_fn(|_| put(&mut game, "Gray Ogre"));
    for payer in [first, second] {
        let object = game.permanent_object(payer).unwrap();
        game.state[object].activated_abilities = vec![time_tap()];
        game.state.change_counters(payer, CounterKind::Time, 1);
    }
    let object = game.permanent_object(choice).unwrap();
    game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Tapped)],
        effects: vec![Effect::ChooseOne {
            options: ["R", "G"]
                .map(|mana| vec![Effect::add_mana(Mana::parse(mana))])
                .into(),
        }]
        .into(),
        ..Default::default()
    }];
    pay_during_resolution(&mut game, "GUU", 0);
    step_action(&mut game, activate(choice, 0)).unwrap();
    let model = PaymentModel::current(&game, PAYER, None);
    let pool = game.pooled_mana(PAYER);
    let owed = game.payment_obligations_for(PAYER, &model);
    for (mode, payable) in [(0, false), (1, true)] {
        let step = PaymentCandidate::Mode(mode);
        assert_eq!(
            model
                .coupled
                .as_ref()
                .unwrap()
                .time_taps_payable(&model, &pool, &owed, Some(&step)),
            Some(payable)
        );
        assert_eq!(
            model.problem(&pool, &owed).witness_after(step).is_some(),
            payable
        );
        assert_eq!(
            offer(
                &game,
                &Action::ChooseMode {
                    player: PAYER,
                    mode
                }
            ),
            payable
        );
    }
    choose_mana(&mut game, "G");
    step_action(&mut game, activate(first, 0)).unwrap();
    assert_eq!(
        game.live_permanent(first).counter_count(CounterKind::Time),
        0
    );
    assert_eq!(
        game.live_permanent(second).counter_count(CounterKind::Time),
        1
    );
    choose_mana(&mut game, "U");
    activate_for(&mut game, second, 0, "U");
    finish_payment(&mut game);
    assert_eq!(
        game.live_permanent(second).counter_count(CounterKind::Time),
        0
    );
    assert_eq!(game.pooled_mana(PAYER).total(), 0);
}

#[test]
fn time_taps_must_preserve_haste_until_the_other_creature_taps() {
    let mut game = payment_game(355, [("Forest", 38), ("Gray Ogre", 2)]);
    game.keep_opening_hands();
    let payer = put(&mut game, "Gray Ogre");
    let sick = game
        .scenario_force_battlefield(PAYER, "Gray Ogre", false)
        .unwrap();
    let object = game.permanent_object(payer).unwrap();
    let other = game.permanent_object(sick).unwrap();
    game.state.change_counters(payer, CounterKind::Time, 1);
    game.state[object]
        .statics
        .push(StaticAbility::KeywordGrant(StaticKeywordGrant {
            scope: StaticScope::all(CardPredicate::creature()),
            condition: Some(Condition::at_least(
                ObjectSelector::This
                    .property(ObjectProperty::Counters(CounterKind::Time), Aggregate::Sum),
                1,
            )),
            keywords: Keywords::of(&[Keyword::Haste]),
        }));
    for id in [object, other] {
        game.state[id].activated_abilities = vec![time_tap()];
    }
    pay_during_resolution(&mut game, "UU", 0);
    assert!(offer(&game, &activate(sick, 0)));
    assert!(!offer(&game, &activate(payer, 0)));
    step_action(&mut game, activate(sick, 0)).unwrap();
    choose_mana(&mut game, "U");
    step_action(&mut game, activate(payer, 0)).unwrap();
    choose_mana(&mut game, "U");
    finish_payment(&mut game);
    assert_eq!(
        game.live_permanent(payer).counter_count(CounterKind::Time),
        0
    );
}

#[test]
fn coupled_counted_tap_reads_counters_removed_by_mana() {
    let mut game = payment_game(355, [("Forest", 38), ("Gray Ogre", 2)]);
    game.keep_opening_hands();
    let counted = put(&mut game, "Gray Ogre");
    let payer = put(&mut game, "Gray Ogre");
    let counted_object = game.permanent_object(counted).unwrap();
    let payer_object = game.permanent_object(payer).unwrap();
    let kind = CounterKind::PlusOnePlusOne;
    game.state.change_counters(payer, kind, 1);
    game.state[counted_object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::tap(
            CardPredicate::creature()
                .with(|fields| fields.with_counter = Some(CounterKind::PlusOnePlusOne)),
            1,
        )],
        effects: vec![Effect::add_mana(Mana::parse("G"))].into(),
        ..Default::default()
    }];
    game.state[payer_object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::remove_counters(kind, 1)],
        effects: vec![Effect::add_mana(Mana::parse("R"))].into(),
        ..Default::default()
    }];
    pay_during_resolution(&mut game, "GR", 0);

    assert!(offer(&game, &activate(counted, 0)));
    assert!(!offer(&game, &activate(payer, 0)));
    step_action(&mut game, activate(counted, 0)).unwrap();
    step_action(
        &mut game,
        Action::SelectCard {
            player: PAYER,
            object: payer_object,
        },
    )
    .unwrap();
    choose_mana(&mut game, "G");
    step_action(&mut game, activate(payer, 0)).unwrap();
    choose_mana(&mut game, "R");
    finish_payment(&mut game);
}

#[test]
fn shared_taps_count_convoke_or_mana_and_charge_filter_fees() {
    let mut game = payment_game(
        351,
        [
            ("Island", 36),
            ("Gilded Goose", 1),
            ("Three Tree Mascot", 1),
            ("Chromatic Star", 1),
            ("Wizard's Rockets", 1),
        ],
    );
    game.keep_opening_hands();
    for name in [
        "Island",
        "Gilded Goose",
        "Three Tree Mascot",
        "Chromatic Star",
        "Wizard's Rockets",
    ] {
        put(&mut game, name);
    }
    game.create_token("token.food", PAYER).unwrap();
    let payable = |cost| {
        game.payable_with_help(
            PAYER,
            &Mana::default(),
            &ManaCost::parse(cost),
            CostPermissionContext::from_help(Help {
                convoke: true,
                ..Default::default()
            }),
        )
    };
    // The Goose can produce red or convoke, never both. The Mascot
    // can filter without tapping and then convoke alongside the Goose.
    let before = game.payment_cache.borrow().coupled.states;
    assert!(!payable("3R"));
    assert!(game.payment_cache.borrow().coupled.states <= before + 1);
    assert!(payable("1RR"));
    assert!(payable("2R"));
}

#[test]
fn shared_taps_keep_a_food_tap_before_sacrifice_and_pending_filter_output() {
    let mut game = payment_game(
        351,
        [("Island", 37), ("Gilded Goose", 2), ("Wizard's Rockets", 1)],
    );
    game.keep_opening_hands();
    put(&mut game, "Gilded Goose");
    put(&mut game, "Gilded Goose");
    let rockets = put(&mut game, "Wizard's Rockets");
    let food = game.create_token("token.food", PAYER).unwrap();
    let object = game.permanent_object(food).unwrap();
    game.state[object].mana_abilities.push(ManaAbility {
        mana: Mana::parse("U"),
    });
    // Either Goose may eat the Food after its tap, but only one can.
    game.begin_mana_activation(PAYER, rockets, 0);
    assert!(!game.can_announce_mana_x(PAYER, 3));
    assert!(game.can_announce_mana_x(PAYER, 2));
}

#[test]
fn foundry_cannot_start_a_chain_of_paid_filters_without_mana() {
    let mut game = payment_game(
        351,
        [
            ("Forest", 33),
            ("Retrofitter Foundry", 1),
            ("Chromatic Star", 1),
            ("Wizard's Rockets", 1),
            ("Three Tree Mascot", 4),
        ],
    );
    game.keep_opening_hands();
    let foundry = put(&mut game, "Retrofitter Foundry");
    put(&mut game, "Chromatic Star");
    let rockets = put(&mut game, "Wizard's Rockets");
    for _ in 0..4 {
        put(&mut game, "Three Tree Mascot");
    }
    // Each Mascot is both a Servo and a filter. Reserving the sacrifice
    // still permits mana abilities, but none can produce the first unit.
    let ability = game.characteristics(foundry).activated_abilities[2].clone();
    let payable = |game: &Game| {
        game.activation_payable(
            PAYER,
            crate::flow::game::ActivationSource::Permanent(foundry),
            2,
            &ability,
            0,
        )
    };
    assert!(!payable(&game));

    // Isolate one nested fee from the outer sacrifice and X choices.
    // Its reserved sources alone suffice to reject it.
    let mut fee = game.fork_unobserved();
    fee.begin_mana_activation(PAYER, rockets, 0);
    fee.payment_cache.borrow_mut().coupled = Default::default();
    assert!(!fee.can_announce_mana_x(PAYER, 1));
    let models = fee.payment_cache.borrow().coupled.source_models;
    assert!(models <= 1, "{models} source models");

    put(&mut game, "Forest");
    assert!(payable(&game));
    assert!(game.can_pay_with_mana_abilities(PAYER, &ManaCost::parse("U"), None));
}

#[test]
fn coupled_fee_discount_reads_counters_removed_by_another_activation() {
    for (tap_source, life_cost) in [(true, 0), (false, 0), (false, 1)] {
        check_counter_discount(tap_source, life_cost);
    }
}

fn check_counter_discount(tap_source: bool, life_cost: u32) {
    let mut game = payment_game(
        356,
        [
            ("Forest", 37),
            ("Gray Ogre", 1),
            ("Mountain", 1),
            ("White Lotus Tile", 1),
        ],
    );
    game.keep_opening_hands();
    let discount = put(&mut game, "White Lotus Tile");
    let source = put(&mut game, "Gray Ogre");
    let mountain = put(&mut game, "Mountain");
    let discount_object = game.permanent_object(discount).unwrap();
    let source_object = game.permanent_object(source).unwrap();
    let kind = CounterKind::PlusOnePlusOne;
    game.state.change_counters(source, kind, 1);
    game.state[discount_object].activated_abilities.clear();
    game.state[discount_object].statics.push(
        CostModification::reduce_with_floor(
            CostSubject::activated(
                CardPredicate::creature()
                    .with(|fields| fields.with_counter = Some(CounterKind::PlusOnePlusOne)),
            ),
            1,
            1,
        )
        .into(),
    );
    game.state[source_object].activated_abilities = vec![
        ActivatedAbilityDefinition {
            mana_cost: ManaCost::parse("1R"),
            restrictions: ActivationRestrictions {
                once_only: !tap_source,
                ..Default::default()
            },
            costs: [
                tap_source.then_some(PaymentCost::source(How::Tapped)),
                (life_cost > 0).then_some(PaymentCost::Life(life_cost)),
            ]
            .into_iter()
            .flatten()
            .collect(),
            effects: vec![Effect::add_mana(Mana::parse("GG"))].into(),
            ..Default::default()
        },
        ActivatedAbilityDefinition {
            costs: vec![PaymentCost::remove_counters(kind, 1)],
            effects: vec![Effect::add_mana(Mana::parse("B"))].into(),
            ..Default::default()
        },
    ];
    pay_during_resolution(&mut game, "GGB", 0);
    assert!(offer(&game, &activate(source, 0)));
    assert!(!offer(&game, &activate(source, 1)));

    step_action(&mut game, activate(source, 0)).unwrap();
    step_action(&mut game, Action::PayCost { player: PAYER }).unwrap();
    assert!(game.state.permanents[mountain].as_ref().unwrap().tapped);
    choose_mana(&mut game, "GG");
    step_action(&mut game, activate(source, 1)).unwrap();
    choose_mana(&mut game, "B");
    finish_payment(&mut game);
    assert_eq!(game.state.players[PAYER.0].life, 20 - life_cost as i32);
}

#[test]
fn per_permanent_fee_discount_uses_each_asking_source() {
    let mut game = payment_game(361, [("Forest", 38), ("Gray Ogre", 2)]);
    game.keep_opening_hands();
    let forest = put(&mut game, "Forest");
    let ogre = put(&mut game, "Gray Ogre");
    put(&mut game, "Gray Ogre");
    for id in [forest, ogre] {
        let object = game.live_permanent(id).object;
        game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
            mana_cost: ManaCost::parse("3"),
            cost_modifications: vec![CostModification::reduce(
                CostSubject::This,
                ObjectSelector::each_you_control(CardPredicate::excluding(
                    CardPredicate::namesake(),
                ))
                .count(),
            )]
            .into_boxed_slice(),
            effects: vec![Effect::add_mana(Mana::parse("G"))].into(),
            ..Default::default()
        }];
    }
    // Two permanents have a different name from the Forest, one from the Ogre.
    let prices = [forest, ogre].map(|id| {
        game.characteristics(id).activated_abilities[0]
            .mana_cost
            .mana_value
    });
    assert_eq!(prices, [1, 2]);
}

#[test]
fn coupled_per_permanent_fee_discount_reads_tapped_lands() {
    let mut game = payment_game(361, [("Forest", 38), ("Gray Ogre", 2)]);
    game.keep_opening_hands();
    let forest = put(&mut game, "Forest");
    let source = put(&mut game, "Gray Ogre");
    let object = game.permanent_object(source).unwrap();
    game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
        mana_cost: ManaCost::parse("2"),
        restrictions: ActivationRestrictions {
            once_only: true,
            ..Default::default()
        },
        cost_modifications: vec![CostModification::reduce(
            CostSubject::This,
            ObjectSelector::each_you_control(CardPredicate::default().with(|fields| {
                fields.named = Some("Forest".into());
                fields.tapped = true;
            }))
            .count(),
        )]
        .into_boxed_slice(),
        effects: vec![Effect::add_mana(Mana::parse("GG"))].into(),
        ..Default::default()
    }];
    let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    game.state[spell].mana_cost = Some(ManaCost::parse("GG"));
    game.scenario_refresh_priority().unwrap();
    game.step(cast_offer(&game, spell).unwrap()).unwrap();

    assert!(!offer(&game, &activate(source, 0)));
    step_action(&mut game, tap(forest)).unwrap();
    step_action(&mut game, activate(source, 0)).unwrap();
    choose_mana(&mut game, "GG");
    finish_payment(&mut game);
    assert_eq!(game.state.stack_objects.len(), 1);
}

/// Losing hexproof on tap is unread by payment, so the only payment
/// (both Druids for black) is folded as on a board without the grant.
#[test]
fn forced_druid_taps_skip_the_payment_decision() {
    let mut game = payment_game(
        546,
        [("Paradise Druid", 2), ("Gray Ogre", 1), ("Forest", 37)],
    );
    game.keep_opening_hands();
    let first = put(&mut game, "Paradise Druid");
    let second = put(&mut game, "Paradise Druid");
    let object = game.live_permanent(first).object;
    game.state[object]
        .activated_abilities
        .push(ActivatedAbilityDefinition {
            costs: vec![PaymentCost::source(How::Tapped)],
            effects: vec![Effect::add_mana(Mana::parse("U"))].into(),
            ..Default::default()
        });
    let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    game.state[spell].mana_cost = Some(ManaCost::parse("BB"));
    game.scenario_refresh_priority().unwrap();
    game.step(cast_offer(&game, spell).unwrap()).unwrap();

    assert_eq!(game.state.stack_objects.len(), 1);
    for druid in [first, second] {
        assert!(game.live_permanent(druid).tapped);
    }
}

#[test]
fn wolfrider_feasibility_finds_red_before_searching_another_sacrifice() {
    let mut game = payment_game(
        545,
        [("Kessig Wolfrider", 1), ("Gray Ogre", 4), ("Swamp", 35)],
    );
    game.keep_opening_hands();
    let rider = put(&mut game, "Kessig Wolfrider");
    for _ in 0..4 {
        let source = put(&mut game, "Gray Ogre");
        let object = game.live_permanent(source).object;
        game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
            costs: vec![PaymentCost::source(How::Sacrificed)],
            effects: vec![Effect::any_color_mana()].into(),
            ..Default::default()
        }];
    }
    for _ in 0..2 {
        put(&mut game, "Swamp");
        put_in_graveyard(&mut game, "Swamp");
    }
    super::announce_activation(&mut game, PAYER, rider);

    let model = PaymentModel::current(&game, PAYER, None);
    let obligations = game.payment_obligations_for(PAYER, &model);
    let before = game.payment_cache.borrow().coupled.source_models;
    assert!(model
        .problem(&game.pooled_mana(PAYER), &obligations)
        .is_feasible());
    assert_eq!(
        game.payment_cache.borrow().coupled.source_models - before,
        2,
        "only the initial board and the board after the first sacrifice need source models"
    );
}

#[test]
fn wolfrider_alternate_mana_output_still_spends_the_activation_fee() {
    let mut game = payment_game(
        545,
        [
            ("Kessig Wolfrider", 1),
            ("Gray Ogre", 1),
            ("Mountain", 1),
            ("Swamp", 37),
        ],
    );
    game.keep_opening_hands();
    let rider = put(&mut game, "Kessig Wolfrider");
    let source = put(&mut game, "Gray Ogre");
    let object = game.live_permanent(source).object;
    game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
        mana_cost: ManaCost::parse("U"),
        costs: vec![PaymentCost::source(How::Sacrificed)],
        effects: vec![Effect::any_color_mana()].into(),
        ..Default::default()
    }];
    put(&mut game, "Mountain");
    put_in_graveyard(&mut game, "Swamp");
    put_in_graveyard(&mut game, "Swamp");
    game.state.mana_pool_mut(PAYER).add(&Mana::parse("U"), None);
    game.scenario_refresh_priority().unwrap();
    assert!(
        !offer(&game, &activate(rider, 0)),
        "the blue mana funds the sacrifice and cannot also fund Wolfrider"
    );

    game.state.mana_pool_mut(PAYER).add(&Mana::parse("B"), None);
    game.scenario_refresh_priority().unwrap();
    assert!(offer(&game, &activate(rider, 0)));
}

#[test]
fn food_chain_finds_red_early_but_keeps_the_first_legal_witness() {
    use crate::flow::mana::PaymentStep;

    let mut game = payment_game(
        546,
        [
            ("Food Chain", 1),
            ("Gray Ogre", 4),
            ("Shivan Dragon", 1),
            ("Forest", 34),
        ],
    );
    game.keep_opening_hands();
    game.mana_payment[0] = ManaPayment::Manual;
    put(&mut game, "Food Chain");
    for _ in 0..4 {
        put(&mut game, "Gray Ogre");
    }
    let spell = only_card_in_main(&mut game, PAYER, "Shivan Dragon");
    game.scenario_refresh_priority().unwrap();
    game.step(cast_offer(&game, spell).unwrap()).unwrap();

    let model = PaymentModel::current(&game, PAYER, None);
    assert!(model.coupled.is_some());
    let owed = game.payment_obligations_for(PAYER, &model);
    let pool = game.pooled_mana(PAYER);
    let states = || game.payment_cache.borrow().coupled.states;
    let before = states();
    assert!(model.problem(&pool, &owed).is_feasible());
    let feasible = states() - before;
    let before = states();
    let path = model.problem(&pool, &owed).witness().unwrap();
    // Two Ogres suffice if either makes red. Printed order tries white
    // until the final Ogre, which must supply both red pips.
    let outputs: Vec<_> = path
        .into_iter()
        .filter_map(|step| match step {
            PaymentStep::Output(mode) => Some(mode),
            _ => None,
        })
        .collect();
    assert_eq!(outputs, [0, 0, 0, 3]);
    assert!(feasible < states() - before);
}

#[test]
fn wolfrider_witness_keeps_the_first_output_until_the_last_sacrifice_needs_red() {
    use crate::flow::mana::PaymentStep;

    let mut game = payment_game(
        545,
        [("Kessig Wolfrider", 1), ("Gray Ogre", 2), ("Forest", 37)],
    );
    game.keep_opening_hands();
    let rider = put(&mut game, "Kessig Wolfrider");
    let sources = std::array::from_fn(|_| put(&mut game, "Gray Ogre"));
    for source in sources {
        let object = game.permanent_object(source).unwrap();
        game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
            costs: vec![PaymentCost::source(How::Sacrificed)],
            effects: vec![Effect::any_color_mana()].into(),
            ..Default::default()
        }];
    }
    put_in_graveyard(&mut game, "Forest");
    game.scenario_refresh_priority().unwrap();
    assert!(
        !offer(&game, &activate(rider, 0)),
        "both sacrifices can supply the missing cards, but only two mana"
    );
    game.state.mana_pool_mut(PAYER).add(&Mana::parse("B"), None);
    game.scenario_refresh_priority().unwrap();
    step_action(&mut game, activate(rider, 0)).unwrap();

    let model = PaymentModel::current(&game, PAYER, None);
    let obligations = game.payment_obligations_for(PAYER, &model);
    let [first, last] = sources;
    assert_eq!(
        model
            .problem(&game.pooled_mana(PAYER), &obligations)
            .witness(),
        Some(vec![
            PaymentStep::Activate(first, 0),
            PaymentStep::Spend,
            PaymentStep::Output(0),
            PaymentStep::Activate(last, 0),
            PaymentStep::Spend,
            PaymentStep::Output(3),
            PaymentStep::Spend,
        ])
    );
}

#[test]
fn graveyard_shortfall_offers_only_sources_whose_sacrifice_can_finish_payment() {
    let mut game = payment_game(
        545,
        [("Kessig Wolfrider", 1), ("Gray Ogre", 3), ("Forest", 36)],
    );
    game.keep_opening_hands();
    let rider = put(&mut game, "Kessig Wolfrider");
    let [redirected, first, second] = std::array::from_fn(|_| put(&mut game, "Gray Ogre"));
    for permanent in [redirected, first, second] {
        let object = game.permanent_object(permanent).unwrap();
        game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
            mana_cost: ManaCost::parse("U"),
            costs: vec![PaymentCost::source(How::Sacrificed)],
            effects: vec![Effect::add_mana(Mana::parse("R"))].into(),
            ..Default::default()
        }];
    }
    game.apply_continuous(
        None,
        PAYER,
        [game.affected_permanent(redirected).unwrap()],
        Modification::replacement(ReplacementEffect::exile_this_instead_of_dying()),
        EffectDuration::Indefinite,
    );
    put_in_graveyard(&mut game, "Forest");
    put_in_graveyard(&mut game, "Forest");
    // Only one Ogre can spend the blue mana. Its card must reach the graveyard.
    game.state
        .mana_pool_mut(PAYER)
        .add(&Mana::parse("UBB"), None);
    game.scenario_refresh_priority().unwrap();
    step_action(&mut game, activate(rider, 0)).unwrap();
    assert_eq!(
        game.mana_ability_actions(PAYER, true),
        [activate(first, 0), activate(second, 0)]
    );
    let space = game.action_space().unwrap();
    let index = game
        .resolve_action_index(space, &activate(first, 0))
        .unwrap();
    assert_eq!(
        game.resolve_action_index(space, &activate(second, 0)),
        Some(index)
    );
    assert_eq!(
        game.resolve_action_index(space, &activate(redirected, 0)),
        None
    );
}

#[test]
fn coupled_activation_offers_distinguish_a_hexproof_mana_source() {
    for (needs_hexproof, fixed) in [(false, false), (true, false), (true, true)] {
        let mut game = payment_game(
            545,
            [("Paradise Druid", 1), ("Gray Ogre", 4), ("Forest", 35)],
        );
        game.keep_opening_hands();
        let druid = put(&mut game, "Paradise Druid");
        let other = put(&mut game, "Gray Ogre");
        let reader = put(&mut game, "Gray Ogre");
        let other_object = game.live_permanent(other).object;
        let druid_object = game.live_permanent(druid).object;
        let extra = fixed.then(|| {
            let extra = put(&mut game, "Gray Ogre");
            for object in [
                druid_object,
                other_object,
                game.live_permanent(extra).object,
            ] {
                game.state[object].activated_abilities.clear();
                game.state[object].mana_abilities = vec![ManaAbility {
                    mana: Mana::parse("B"),
                }];
            }
            extra
        });
        game.state[other_object].activated_abilities =
            game.state[druid_object].activated_abilities.clone();
        let object = game.live_permanent(reader).object;
        game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
            costs: vec![PaymentCost::source(How::Tapped)],
            restrictions: ActivationRestrictions {
                condition: needs_hexproof.then_some(
                    Condition::at_least(
                        ObjectSelector::each_you_control(CardPredicate::keyword(Keyword::Hexproof))
                            .count(),
                        1,
                    )
                    .into(),
                ),
                ..Default::default()
            },
            effects: vec![Effect::add_mana(Mana::parse("CC"))].into(),
            ..Default::default()
        }];
        let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
        game.state[spell].mana_cost = Some(ManaCost::parse(if fixed { "2BBB" } else { "2BB" }));
        game.scenario_refresh_priority().unwrap();
        game.step(cast_offer(&game, spell).unwrap()).unwrap();

        if !needs_hexproof {
            // Nothing reads hexproof: the one payment needs no decision.
            assert_eq!(game.state.stack_objects.len(), 1);
            continue;
        }
        // Tapping the Druid first switches off the two mana needed from the
        // third creature.
        if let Some(extra) = extra {
            // Check before publication folds interchangeable permanents.
            let (_, payment, _) = game.paying().unwrap();
            let taps: Vec<_> = game
                .compute_announced_mana_actions(PAYER, payment, None)
                .into_iter()
                .filter(|a| matches!(a, Action::TapForMana { .. }))
                .collect();
            assert_eq!(taps, [tap(other), tap(extra)]);
            step_action(&mut game, tap(other)).unwrap();
            assert!(!offer(&game, &tap(druid)));
            assert!(offer(&game, &tap(extra)));
            continue;
        }
        assert!(!offer(&game, &activate(druid, 0)));
        step_action(&mut game, activate(other, 0)).unwrap();
        choose_mana(&mut game, "B");
        step_action(&mut game, activate(reader, 0)).unwrap();
        choose_mana(&mut game, "CC");
        step_action(&mut game, activate(druid, 0)).unwrap();
        choose_mana(&mut game, "B");
        finish_payment(&mut game);
        assert_eq!(game.state.stack_objects.len(), 1);
    }
}

#[test]
fn coupled_counted_tap_leaves_the_pre_payment_board_for_mana() {
    let mut game = payment_game(
        362,
        [
            ("Forest", 37),
            ("Island", 1),
            ("Gray Ogre", 1),
            ("Mountain", 1),
        ],
    );
    game.keep_opening_hands();
    let forest = put(&mut game, "Forest");
    let source = put(&mut game, "Gray Ogre");
    let mountain = put(&mut game, "Mountain");
    game.mana_floats[PAYER.0] = ManaFloats::All;
    let forest_object = game.permanent_object(forest).unwrap();
    let source_object = game.permanent_object(source).unwrap();
    let named =
        |name: &str| CardPredicate::default().with(|fields| fields.named = Some(name.into()));
    game.state[forest_object].statics = vec![StaticAbility::continuous(
        StaticScope::all(named("Mountain")),
        Some(Condition::SourceTapped),
        vec![Modification::LoseAllAbilities],
    )];
    game.state[source_object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::tap(
            CardPredicate::default()
                .with(|fields| fields.any_of = vec![named("Forest"), named("Island")]),
            1,
        )],
        mana_cost: ManaCost::parse("R"),
        effects: vec![Effect::gain_life(1)].into(),
        ..Default::default()
    }];
    only_card_in_main(&mut game, PAYER, "Forest");
    game.scenario_refresh_priority().unwrap();
    assert!(offer(&game, &activate(source, 0)));

    let island = put(&mut game, "Island");
    let island_object = game.permanent_object(island).unwrap();
    game.scenario_refresh_priority().unwrap();
    step_action(&mut game, activate(source, 0)).unwrap();
    assert!(offer(
        &game,
        &Action::SelectCard {
            player: PAYER,
            object: island_object
        }
    ));
    let begin = game.state.events.len();
    step_action(
        &mut game,
        Action::SelectCard {
            player: PAYER,
            object: forest_object,
        },
    )
    .unwrap();
    assert!(!game.live_permanent(forest).tapped);
    assert!(!offer(&game, &tap(forest)));
    assert!(offer(&game, &tap(mountain)));
    assert!(game
        .pending_receipt()
        .unwrap()
        .0
        .paid_as(How::Tapped)
        .any(|o| o == forest_object));

    step_action(&mut game, tap(mountain)).unwrap();
    finish_payment(&mut game);
    assert!(game.live_permanent(forest).tapped);
    assert!(!game.live_permanent(island).tapped);
    assert_eq!(game.state.stack_objects.len(), 1);
    let taps: Vec<_> = game
        .state
        .events
        .iter()
        .skip(begin)
        .filter_map(|event| match event {
            crate::flow::event::GameEvent::PermanentTapped {
                permanent,
                for_mana,
                ..
            } => Some((*permanent, *for_mana)),
            _ => None,
        })
        .collect();
    assert_eq!(taps, [(mountain, true), (forest, false)]);
}

#[test]
fn announced_mana_stays_in_pool_until_the_last_ability_produces() {
    for choose_output in [false, true] {
        let mut game = payment_game(
            371,
            [("Forest", 37), ("Kyoshi Village", 1), ("Gray Ogre", 2)],
        );
        game.keep_opening_hands();
        only_card_in_main(&mut game, PAYER, "Gray Ogre");
        let land = put(
            &mut game,
            if choose_output {
                "Kyoshi Village"
            } else {
                "Forest"
            },
        );
        let reader = put(&mut game, "Gray Ogre");
        let reader_object = game.permanent_object(reader).unwrap();
        game.state[reader_object]
            .statics
            .push(StaticAbility::continuous(
                StaticScope::This,
                Some(Condition::UnspentManaAtLeast { count: 1 }),
                vec![Modification::GrantActivated(Box::new(
                    ActivatedAbilityDefinition {
                        costs: vec![PaymentCost::source(How::Tapped)],
                        effects: vec![Effect::add_mana(Mana::parse("RR"))].into(),
                        ..Default::default()
                    },
                ))],
            ));
        game.scenario_refresh_priority().unwrap();
        let cast = game
            .action_space()
            .unwrap()
            .actions
            .iter()
            .find(|action| {
                action.action_type() == crate::agent::action::ActionType::PriorityCastSpell
            })
            .unwrap()
            .clone();
        step_action(&mut game, cast).unwrap();
        assert!(!offer(&game, &tap(reader)));
        if choose_output {
            step_action(&mut game, activate(land, 1)).unwrap();
            choose_mana(&mut game, "G");
        } else {
            step_action(&mut game, tap(land)).unwrap();
        }
        assert_eq!(game.pooled_mana(PAYER), Mana::parse("G"));
        let cost = game.pending_payment(PAYER).unwrap().mana().0;
        assert_eq!(cost.cost, ManaCost::parse("2R").cost);
        assert_eq!(game.pending_receipt().unwrap().0.total(), 0);
        assert!(offer(&game, &tap(reader)));
        step_action(&mut game, tap(reader)).unwrap();
        finish_payment(&mut game);
        assert_eq!(game.pooled_mana(PAYER).total(), 0);
        assert_eq!(game.state.stack_objects.len(), 1);
    }
}

#[test]
fn coupled_resolution_payment_keeps_choice_taps_beside_pay() {
    let mut game = payment_game(363, [("Forest", 38), ("Mountain", 1), ("Gray Ogre", 1)]);
    game.keep_opening_hands();
    put(&mut game, "Forest");
    let choice = put(&mut game, "Mountain");
    let choice_object = game.permanent_object(choice).unwrap();
    game.state[choice_object].mana_abilities.clear();
    game.state[choice_object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Tapped)],
        effects: vec![Effect::ChooseOne {
            options: ["G", "R"]
                .map(|mana| vec![Effect::add_mana(Mana::parse(mana))])
                .into(),
        }]
        .into(),
        ..Default::default()
    }];
    // A source with no native writes needs no coupled payment or reservations.
    assert!(PaymentModel::current(&game, PAYER, Some(choice))
        .coupled
        .is_none());
    let mutator = put(&mut game, "Gray Ogre");
    let mutator_object = game.permanent_object(mutator).unwrap();
    game.state[mutator_object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![
            PaymentCost::source(How::Tapped),
            PaymentCost::AddCounters {
                kind: CounterKind::PlusOnePlusOne,
                count: 1,
            },
        ],
        effects: vec![Effect::add_mana(Mana::parse("R"))].into(),
        ..Default::default()
    }];
    pay_during_resolution(&mut game, "G", 0);
    game.mana_floats[PAYER.0] = ManaFloats::Off;
    assert!(offer(&game, &Action::PayCost { player: PAYER }));
    step_action(&mut game, activate(choice, 0)).unwrap();
    choose_mana(&mut game, "G");
    finish_payment(&mut game);
    assert!(game.state.permanents[choice].as_ref().unwrap().tapped);
}

pub(crate) fn activate_for(game: &mut Game, source: PermanentId, index: usize, mana: &str) {
    step_action(game, activate(source, index)).unwrap();
    choose_mana(game, mana);
}

#[test]
fn mana_departure_unrelated_to_conditional_lands_stays_pure() {
    let mut game = payment_game(
        370,
        [
            ("Bleachbone Verge", 1),
            ("Dark Fortress", 1),
            ("Crystal Vein", 1),
            ("Swamp", 37),
        ],
    );
    game.keep_opening_hands();
    let verge = put(&mut game, "Bleachbone Verge");
    let fortress = put(&mut game, "Dark Fortress");
    game.state.permanents[fortress].as_mut().unwrap().entry_turn = 0;
    put(&mut game, "Swamp");
    let vein = put(&mut game, "Crystal Vein");

    game.payment_cache.borrow_mut().coupled.searches = 0;
    pay_during_resolution(&mut game, "WRCC", 0);
    activate_for(&mut game, vein, 1, "CC");
    activate_for(&mut game, verge, 1, "W");
    activate_for(&mut game, fortress, 0, "R");
    finish_payment(&mut game);
    assert_eq!(game.payment_cache.borrow().coupled.searches, 0);
}

fn sacrifice_for_two(game: &mut Game, name: &str, fee: &str) -> PermanentId {
    let source = put(game, name);
    let object = game.permanent_object(source).unwrap();
    game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
        mana_cost: ManaCost::parse(fee),
        costs: vec![
            PaymentCost::source(How::Tapped),
            PaymentCost::source(How::Sacrificed),
        ],
        effects: vec![Effect::add_mana(Mana::parse("CC"))].into(),
        ..Default::default()
    }];
    source
}

#[test]
fn mana_departure_requires_tapping_before_the_only_match_leaves() {
    for (reader, index, mana, source) in [
        ("Bleachbone Verge", 1, "W", "Plains"),
        ("Bleachbone Verge", 1, "W", "Crystal Vein"),
        ("Dark Fortress", 0, "B", "Mountain"),
        ("Fanatic of Rhonas", 1, "GGGG", "Serra Angel"),
    ] {
        let mut game = payment_game(370, [(reader, 1), (source, 1), ("Forest", 38)]);
        game.keep_opening_hands();
        let conditional = put(&mut game, reader);
        game.state.permanents[conditional]
            .as_mut()
            .unwrap()
            .entry_turn = 0;
        let sacrifice = sacrifice_for_two(&mut game, source, "0");
        if source == "Crystal Vein" {
            game.apply_continuous(
                None,
                PAYER,
                [game.affected_permanent(sacrifice).unwrap()],
                Modification::AddSubtypes(vec!["Plains".into()]),
                EffectDuration::Indefinite,
            );
        }
        let cost = format!("{mana}CC");

        // Commit the sacrifice without a caller to see what that order leaves.
        let mut reversed = game.clone();
        reversed.mana_floats[PAYER.0] = ManaFloats::All;
        reversed.activate_mana_ability(PAYER, sacrifice, 0).unwrap();
        reversed.tick().unwrap();
        choose_mana(&mut reversed, "CC");
        assert!(
            !reversed.can_pay_with_mana_abilities(PAYER, &ManaCost::parse(&cost), None),
            "{source}"
        );

        game.payment_cache.borrow_mut().coupled.searches = 0;
        pay_during_resolution(&mut game, &cost, 0);
        assert!(game.payment_cache.borrow().coupled.searches > 0, "{source}");
        assert!(!offer(&game, &activate(sacrifice, 0)), "{source}");

        // A frozen model would still count the conditional output after the sacrifice.
        let mut model = PaymentModel::current(&game, PAYER, None);
        let pos = model
            .sources
            .iter()
            .position(|s| s.permanent == sacrifice)
            .unwrap();
        model.coupled = None;
        let obligations = game.payment_obligations_for(PAYER, &model);
        assert!(
            model
                .problem(&game.pooled_mana(PAYER), &obligations)
                .activation_is_legal(pos, 0),
            "{source}"
        );

        activate_for(&mut game, conditional, index, mana);
        activate_for(&mut game, sacrifice, 0, "CC");
        finish_payment(&mut game);
    }
}

#[test]
fn mana_departure_upfront_fee_checks_the_pending_sacrifice() {
    for (source, matching) in [("Plains", true), ("Crystal Vein", false)] {
        let mut game = payment_game(370, [("Bleachbone Verge", 1), (source, 1), ("Swamp", 38)]);
        game.keep_opening_hands();
        let verge = put(&mut game, "Bleachbone Verge");
        let sacrifice = sacrifice_for_two(&mut game, source, "G");
        if !matching {
            put(&mut game, "Swamp");
        }
        game.state.mana_pool_mut(PAYER).add(&Mana::parse("G"), None);
        pay_during_resolution(&mut game, "WCC", 0);
        step_action(&mut game, activate(sacrifice, 0)).unwrap();
        assert!(matches!(
            game.state.suspended_decision.as_ref().unwrap().decision,
            Decision::ManaUpfront { .. }
        ));

        // Only the saved activation can now report the pending departure.
        let object = game.permanent_object(sacrifice).unwrap();
        game.state[object].activated_abilities.clear();
        assert_eq!(
            PaymentModel::current(&game, PAYER, None).coupled.is_some(),
            matching
        );
        game.payment_cache.borrow_mut().coupled.searches = 0;
        assert_eq!(game.can_pay_mana_upfront(PAYER), !matching);
        assert_eq!(game.payment_cache.borrow().coupled.searches > 0, matching);
        let pay = Action::PayCost { player: PAYER };
        assert_eq!(offer(&game, &pay), !matching);
        if matching {
            // After the last tap, the pooled green pays the fee automatically.
            activate_for(&mut game, verge, 1, "W");
            choose_mana(&mut game, "CC");
        } else {
            step_action(&mut game, pay).unwrap();
            choose_mana(&mut game, "CC");
            activate_for(&mut game, verge, 1, "W");
        }
        finish_payment(&mut game);
    }
}

#[test]
fn coupled_upfront_fee_can_use_another_source_to_save_pooled_green() {
    let mut game = payment_game(364, [("Mountain", 39), ("Gray Ogre", 1)]);
    game.keep_opening_hands();
    let mountain = put(&mut game, "Mountain");
    let source = put(&mut game, "Gray Ogre");
    let object = game.permanent_object(source).unwrap();
    game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
        mana_cost: ManaCost::parse("1"),
        costs: vec![
            PaymentCost::source(How::Tapped),
            PaymentCost::AddCounters {
                kind: CounterKind::Charge,
                count: 1,
            },
        ],
        effects: vec![Effect::add_mana(Mana::parse("B"))].into(),
        ..Default::default()
    }];
    game.state.mana_pool_mut(PAYER).add(&Mana::parse("G"), None);
    pay_during_resolution(&mut game, "BG", 0);

    // The pool can pay {1}, but only the Mountain leaves {G} for the caller.
    step_action(&mut game, activate(source, 0)).unwrap();
    step_action(&mut game, Action::PayCost { player: PAYER }).unwrap();
    choose_mana(&mut game, "B");
    finish_payment(&mut game);
    assert!(game.state.permanents[mountain].as_ref().unwrap().tapped);
    assert_eq!(game.pooled_mana(PAYER).total(), 0);
}

#[test]
fn coupled_upfront_spending_checks_life_and_source_presence() {
    let mut game = payment_game(364, [("Forest", 39), ("Gray Ogre", 1)]);
    game.keep_opening_hands();
    let source = put(&mut game, "Gray Ogre");
    let object = game.permanent_object(source).unwrap();
    game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![
            PaymentCost::source(How::Tapped),
            PaymentCost::Life(2),
            PaymentCost::AddCounters {
                kind: CounterKind::PlusOnePlusOne,
                count: 1,
            },
        ],
        mana_cost: ManaCost::parse("1"),
        effects: vec![Effect::add_mana(Mana::parse("B"))].into(),
        ..Default::default()
    }];
    game.scenario_set_life(PAYER, 2);
    game.state
        .mana_pool_mut(PAYER)
        .add(&Mana::parse("RG"), None);
    game.activate_mana_ability(PAYER, source, 0).unwrap();
    game.tick().unwrap();
    let Decision::ManaSpend { cost, .. } =
        &game.state.suspended_decision.as_ref().unwrap().decision
    else {
        panic!("expected a mana spending decision");
    };
    let cost = cost.clone();
    assert_eq!(game.mana_spend_choices(PAYER, &cost).len(), 2);
    // The spend is nested inside the mana ability, which stays the subject.
    let context = game.decision_context(PAYER).unwrap();
    assert_eq!(context.source.0.unwrap().label, "Gray Ogre");

    let mut missing = game.clone();
    missing.move_object(object, ZoneType::Graveyard);
    assert!(missing.mana_spend_choices(PAYER, &cost).is_empty());

    let mut short = game.clone();
    short.scenario_set_life(PAYER, 1);
    assert!(short.mana_spend_choices(PAYER, &cost).is_empty());

    step_action(
        &mut game,
        Action::ChooseMode {
            player: PAYER,
            mode: 0,
        },
    )
    .unwrap();
    choose_mana(&mut game, "B");
    assert_eq!(game.state.players[PAYER.0].life, 0);
}

#[test]
fn delve_with_combat_and_cast_rules_uses_the_pure_solver() {
    let mut game = payment_game(
        365,
        [
            ("Forest", 36),
            ("Teval, Arbiter of Virtue", 1),
            ("Ovika, Enigma Goliath", 1),
            ("Gray Ogre", 2),
        ],
    );
    game.keep_opening_hands();
    put(&mut game, "Teval, Arbiter of Virtue");
    let ovika = put(&mut game, "Ovika, Enigma Goliath");
    let spirits = Frame::new(PAYER, vec![Effect::create_tokens("token.spirit", 1)]);
    game.run_execution(spirits.with_root(crate::flow::decision::RootCompletion::Continue))
        .unwrap();
    for _ in 0..10 {
        put(&mut game, "Forest");
        put_in_graveyard(&mut game, "Forest");
    }
    let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    game.state[spell].mana_cost = Some(ManaCost::parse("4R"));
    game.scenario_refresh_priority().unwrap();
    assert!(cast_offer(&game, spell).is_none());
    assert_eq!(game.payment_cache.borrow().coupled.searches, 0);

    game.state[spell].mana_cost = Some(ManaCost::parse("4G"));
    game.scenario_refresh_priority().unwrap();
    assert!(cast_offer(&game, spell).is_some());
    assert_eq!(game.payment_cache.borrow().coupled.searches, 0);

    let flash = StaticAbility::FlashIf(Condition::at_least(
        ObjectSelector::Zone(ZoneType::Graveyard).count(),
        1,
    ));
    let grant = StaticAbility::continuous(
        StaticScope::This,
        None,
        vec![Modification::GrantStatic(Box::new(flash.clone()))],
    );
    let source = game.permanent_object(ovika).unwrap();
    for ability in [flash.clone(), grant] {
        game.state[source].statics.push(ability);
        game.scenario_refresh_priority().unwrap();
        assert!(game
            .characteristics(ovika)
            .static_abilities
            .contains(&flash));
        assert!(cast_offer(&game, spell).is_some());
        assert_eq!(game.payment_cache.borrow().coupled.searches, 0);
        game.state[source].statics.pop();
    }
}

#[test]
fn exile_arrival_updates_a_static_that_counts_exiled_cards() {
    let mut game = payment_game(365, [("Forest", 39), ("Gray Ogre", 1)]);
    game.keep_opening_hands();
    let source = put(&mut game, "Gray Ogre");
    let object = game.permanent_object(source).unwrap();
    game.state[object]
        .statics
        .push(StaticAbility::KeywordGrant(StaticKeywordGrant {
            scope: StaticScope::This,
            condition: Some(Condition::at_least(
                ObjectSelector::Zone(ZoneType::Exile).count(),
                1,
            )),
            keywords: Keywords::of(&[Keyword::Flying]),
        }));
    let library = game.state.zones.zone_objects(ZoneType::Library, PAYER)[0];
    assert!(!game.characteristics(source).keywords.has(Keyword::Flying));
    let exile = game.move_object(library, ZoneType::Exile);
    assert!(game.characteristics(source).keywords.has(Keyword::Flying));
    game.move_object(exile, ZoneType::Library);
    assert!(!game.characteristics(source).keywords.has(Keyword::Flying));
}

fn put_graveyard_reader(game: &mut Game) -> PermanentId {
    let source = put(game, "Gray Ogre");
    let count = ObjectSelector::graveyard(Actor::You, CardPredicate::default()).count();
    set_conditional_mana(game, source, Condition::at_least(count, 1));
    source
}

fn set_conditional_mana(game: &mut Game, source: PermanentId, condition: Condition) {
    let object = game.permanent_object(source).unwrap();
    game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Tapped)],
        effects: vec![Effect::If {
            condition: Box::new(condition),
            then: vec![Effect::add_mana(Mana::parse("GG"))],
            otherwise: vec![Effect::add_mana(Mana::parse("G"))],
        }]
        .into(),
        ..Default::default()
    }];
}

#[test]
fn molt_tender_can_pay_after_a_graveyard_reading_tap() {
    let mut game = payment_game(365, [("Forest", 36), ("Molt Tender", 2), ("Gray Ogre", 2)]);
    game.keep_opening_hands();
    put(&mut game, "Molt Tender");
    put_graveyard_reader(&mut game);
    let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    game.state[spell].mana_cost = Some(ManaCost::parse("GGR"));
    game.scenario_refresh_priority().unwrap();
    assert!(cast_offer(&game, spell).is_none());

    // The reader can make GG before the Tender exiles its only card for R.
    put_in_graveyard(&mut game, "Forest");
    game.scenario_refresh_priority().unwrap();
    assert!(cast_offer(&game, spell).is_some());
}

#[test]
fn coupled_delve_waits_for_graveyard_reading_mana() {
    for needs_exile in [false, true] {
        let mut game = payment_game(365, [("Forest", 37), ("Mountain", 1), ("Gray Ogre", 2)]);
        game.keep_opening_hands();
        game.mana_floats[PAYER.0] = ManaFloats::All;
        let forest = put(&mut game, "Forest");
        let mountain = (!needs_exile).then(|| put(&mut game, "Mountain"));
        let source = put_graveyard_reader(&mut game);
        let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
        let graveyard = put_in_graveyard(&mut game, "Forest");
        game.state[spell].mana_cost = Some(ManaCost::parse("1GGG"));
        game.state[spell].mana_assists = ManaPaymentAssists::new([ManaPaymentAssist::Delve]);
        game.scenario_refresh_priority().unwrap();
        game.step(cast_offer(&game, spell).unwrap()).unwrap();
        let exile = Action::SelectCard {
            player: PAYER,
            object: graveyard,
        };
        assert!(!offer(&game, &exile));
        let before = game.state.deterministic_hash();
        assert!(game.pay_with_object(PAYER, graveyard).is_err());
        assert_eq!(game.state.deterministic_hash(), before);

        step_action(&mut game, activate(source, 0)).unwrap();
        choose_mana(&mut game, "GG");
        assert!(offer(&game, &exile));
        step_action(&mut game, tap(forest)).unwrap();
        if let Some(mountain) = mountain {
            step_action(&mut game, tap(mountain)).unwrap();
        } else {
            step_action(&mut game, exile).unwrap();
        }
        finish_payment(&mut game);
        assert_eq!(game.state.stack_objects.len(), 1);
        assert_eq!(
            game.state.zones.size(ZoneType::Exile, PAYER),
            usize::from(needs_exile)
        );
    }
}

fn delve_board() -> (Game, PermanentId, PermanentId, ObjectId) {
    let mut game = payment_game(
        365,
        [
            ("Forest", 35),
            ("Island", 8),
            ("Swamp", 8),
            ("Teval, Arbiter of Virtue", 1),
            ("Theorix Metamage", 1),
            ("Raucous Audience", 1),
            ("Gray Ogre", 1),
        ],
    );
    game.keep_opening_hands();
    let teval = put(&mut game, "Teval, Arbiter of Virtue");
    let theorix = put(&mut game, "Theorix Metamage");
    let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    for _ in 0..10 {
        put(&mut game, "Forest");
    }
    // Move distinct printings so grouping by the card's name would still
    // take extra branches on this count-only board.
    for name in ["Island", "Swamp"] {
        put_in_graveyard(&mut game, name);
    }
    for _ in 0..13 {
        put_in_graveyard(&mut game, "Forest");
    }
    (game, teval, theorix, spell)
}

fn delve_payable(game: &Game, spell: ObjectId, cost: &ManaCost, improvise: bool) -> bool {
    game.payable_with_help(
        PAYER,
        &Mana::default(),
        cost,
        CostPermissionContext::from_help(Help {
            delve: Some(spell),
            improvise,
            ..Default::default()
        }),
    )
}

#[test]
fn delve_with_threshold_uses_the_pure_solver() {
    let (game, _, _, spell) = delve_board();
    let cost = ManaCost::parse("4R");
    let before = game.payment_cache.borrow().coupled.searches;
    assert!(!delve_payable(&game, spell, &cost, false));
    assert_eq!(game.payment_cache.borrow().coupled.searches, before);
}

#[test]
fn coupled_delve_keeps_audience_before_the_threshold_drops() {
    let (mut game, teval, theorix, spell) = delve_board();
    game.mana_floats[PAYER.0] = ManaFloats::All;
    let audience = put(&mut game, "Raucous Audience");
    let teval = game.permanent_object(teval).unwrap();
    let theorix = game.permanent_object(theorix).unwrap();
    game.state[teval].power = Some(3);
    game.state[theorix].power = Some(3);
    let StaticAbility::Continuous(threshold) = &mut game.state[theorix].statics[0] else {
        panic!("expected Theorix's threshold static");
    };
    threshold.condition = Some(Condition::at_least(
        ObjectSelector::Zone(ZoneType::Graveyard).count(),
        15,
    ));
    let cards = game
        .state
        .zones
        .zone_objects(ZoneType::Graveyard, PAYER)
        .to_vec();
    let exile = |object| Action::SelectCard {
        player: PAYER,
        object,
    };
    game.state[spell].mana_cost = Some(ManaCost::parse("1GGGGGGGGGGGG"));
    game.scenario_refresh_priority().unwrap();
    game.step(cast_offer(&game, spell).unwrap()).unwrap();
    assert!(cards.iter().all(|&card| !offer(&game, &exile(card))));

    step_action(&mut game, activate(audience, 0)).unwrap();
    choose_mana(&mut game, "GG");
    let payment = game.pending_payment(PAYER).unwrap();
    assert_eq!(game.delve_payment_objects(PAYER, payment, None), cards);
    step_action(&mut game, exile(cards[0])).unwrap();
    finish_payment(&mut game);
    assert_eq!(game.state.zones.size(ZoneType::Exile, PAYER), 1);
}

#[test]
fn coupled_delve_keeps_the_only_creature_for_filtered_mana() {
    let mut game = payment_game(365, [("Forest", 37), ("Swamp", 1), ("Gray Ogre", 2)]);
    game.keep_opening_hands();
    game.mana_floats[PAYER.0] = ManaFloats::All;
    let source = put(&mut game, "Gray Ogre");
    let object = game.permanent_object(source).unwrap();
    game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Tapped)],
        effects: vec![Effect::If {
            condition: Box::new(Condition::at_least(
                ObjectSelector::graveyard(Actor::You, CardPredicate::creature()).count(),
                1,
            )),
            then: vec![Effect::add_mana(Mana::parse("G"))],
            otherwise: vec![Effect::add_mana(Mana::parse("B"))],
        }]
        .into(),
        ..Default::default()
    }];
    let spell = only_card_in_main(&mut game, PAYER, "Swamp");
    game.state[spell].types.types = [CardType::Sorcery].into();
    game.state[spell].mana_cost = Some(ManaCost::parse("1G"));
    game.state[spell].mana_assists = ManaPaymentAssists::new([ManaPaymentAssist::Delve]);
    let creature = put_in_graveyard(&mut game, "Gray Ogre");
    let forest = put_in_graveyard(&mut game, "Forest");
    game.scenario_refresh_priority().unwrap();
    game.step(cast_offer(&game, spell).unwrap()).unwrap();
    let exile = |object| Action::SelectCard {
        player: PAYER,
        object,
    };
    assert!(!offer(&game, &exile(creature)));
    assert!(!offer(&game, &exile(forest)));
    // The graveyard-reading ability must be activated before either exile.
    step_action(&mut game, activate(source, 0)).unwrap();
    choose_mana(&mut game, "G");
    assert!(offer(&game, &exile(creature)));
    assert!(offer(&game, &exile(forest)));
    step_action(&mut game, exile(creature)).unwrap();
    finish_payment(&mut game);
    assert_eq!(game.state.zones.size(ZoneType::Exile, PAYER), 1);
}

#[test]
fn improvise_with_delve_and_threshold_uses_the_pure_solver() {
    let (mut game, _, theorix, spell) = delve_board();
    let lands: Vec<_> = game
        .iter_battlefield_permanents(PAYER)
        .filter_map(|id| game.permanent_object(id))
        .filter(|&object| game.state[object].name == "Forest")
        .collect();
    assert_eq!(lands.len(), 10);
    for &land in &lands {
        game.state[land].subtypes.clear();
        game.state[land].mana_abilities.clear();
    }
    let theorix = game.permanent_object(theorix).unwrap();
    game.state[theorix].statics.push(StaticAbility::continuous(
        StaticScope::you_control(CardPredicate::card_type(CardType::Land)),
        Some(Condition::at_least(
            ObjectSelector::Zone(ZoneType::Graveyard).count(),
            15,
        )),
        vec![Modification::AddTypes(vec![CardType::Artifact])],
    ));

    let cost = ManaCost::parse("4R");
    let before = game.payment_cache.borrow().coupled.searches;
    assert!(!delve_payable(&game, spell, &cost, true));
    assert_eq!(game.payment_cache.borrow().coupled.searches, before);
}

fn can_waterbend(game: &Game, generic: u8, pool: &str) -> bool {
    let permissions = CostPermissionContext::from_help(Help {
        waterbend: generic,
        ..Default::default()
    });
    game.payable_with_help(
        PAYER,
        &Mana::parse(pool),
        &ManaCost::default().with_generic(generic),
        permissions,
    )
}

fn grant_double_green_tap<V>() -> Modification<V> {
    Modification::GrantActivated(Box::new(ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Tapped)],
        effects: vec![Effect::add_mana(Mana::parse("GG"))].into(),
        ..Default::default()
    }))
}

#[test]
fn coupled_waterbend_shortfall_counts_a_dual_use_source_once() {
    let mut game = payment_game(
        368,
        [
            ("Forest", 38),
            ("Gran-Gran", 1),
            ("Ozai, the Phoenix King", 1),
        ],
    );
    game.keep_opening_hands();
    let forest = put(&mut game, "Forest");
    let gran = put(&mut game, "Gran-Gran");
    let ozai = put(&mut game, "Ozai, the Phoenix King");
    let object = game.permanent_object(ozai).unwrap();
    game.state[object].mana_abilities.push(ManaAbility {
        mana: Mana::parse("GG"),
    });
    // Ozai's flying and indestructible are payment-inert; a lifelink grant
    // on the same unspent-mana condition keeps the search coupled.
    game.state[object]
        .statics
        .push(StaticAbility::KeywordGrant(StaticKeywordGrant {
            scope: StaticScope::This,
            condition: Some(Condition::UnspentManaAtLeast { count: 6 }),
            keywords: Keywords::of(&[Keyword::Lifelink]),
        }));
    let affected = game.affected_permanent(gran).unwrap();
    game.record_continuous(
        Some(object),
        Some(object),
        PAYER,
        [affected],
        Modification::Restriction(Restriction::DoesntUntap),
        EffectDuration::WhileYouControlSource,
    );
    let states = game.payment_cache.borrow().coupled.states;
    assert!(!can_waterbend(&game, 5, ""));
    assert_eq!(game.payment_cache.borrow().coupled.states, states);
    assert!(can_waterbend(&game, 5, "G"));
    assert!(game.payment_cache.borrow().coupled.states > states);

    // The untap restriction may coexist with a record that opens new supply.
    game.apply_continuous(
        None,
        PAYER,
        [game.affected_permanent(forest).unwrap()],
        grant_double_green_tap(),
        EffectDuration::Indefinite,
    );
    assert!(can_waterbend(&game, 5, ""));
}

/// A coupled board (Ozai's unspent-mana reads) still offers the fixed land
/// taps a waterbend cost needs before its creature taps (CR 601.2g-h).
#[test]
fn coupled_waterbend_offers_fixed_taps_before_helper_taps() {
    let mut game = payment_game(
        373,
        [
            ("Forest", 36),
            ("Gray Ogre", 2),
            ("Ozai, the Phoenix King", 1),
        ],
    );
    game.keep_opening_hands();
    let forest = put(&mut game, "Forest");
    let other = put(&mut game, "Forest");
    let ozai = put(&mut game, "Ozai, the Phoenix King");
    let object = game.permanent_object(ozai).unwrap();
    game.state[object]
        .statics
        .push(StaticAbility::KeywordGrant(StaticKeywordGrant {
            scope: StaticScope::This,
            condition: Some(Condition::UnspentManaAtLeast { count: 6 }),
            keywords: Keywords::of(&[Keyword::Lifelink]),
        }));
    let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    game.state[spell].mana_cost = Some(ManaCost::default());
    game.state[spell].additional_costs = vec![AdditionalCost::Pay(PaymentCost::Waterbend {
        generic: 3,
        x: 0,
    })];
    game.scenario_refresh_priority().unwrap();
    game.step(cast_offer(&game, spell).unwrap()).unwrap();

    assert!(offer(&game, &tap(forest)) || offer(&game, &tap(other)));
    for _ in 0..2 {
        let next = if offer(&game, &tap(forest)) {
            forest
        } else {
            other
        };
        assert!(offer(&game, &tap(next)));
        step_action(&mut game, tap(next)).unwrap();
    }
    step_action(
        &mut game,
        Action::WaterbendTap {
            player: PAYER,
            permanent: ozai,
        },
    )
    .unwrap();
    finish_payment(&mut game);
    assert_eq!(game.state.stack_objects.len(), 1);
}

#[test]
fn coupled_waterbend_can_enable_an_initially_absent_mana_grant() {
    let mut game = payment_game(369, [("Forest", 39), ("Gray Ogre", 1)]);
    game.keep_opening_hands();
    put(&mut game, "Forest");
    let ogre = put(&mut game, "Gray Ogre");
    let object = game.permanent_object(ogre).unwrap();
    game.state[object].statics.push(StaticAbility::continuous(
        StaticScope::This,
        Some(Condition::UnspentManaAtLeast { count: 1 }),
        vec![grant_double_green_tap()],
    ));
    assert!(game.characteristics(ogre).activated_abilities.is_empty());
    assert!(can_waterbend(&game, 3, ""));
}

#[test]
fn counted_mana_tap_commits_after_funding_and_before_output() {
    use crate::flow::event::GameEvent;

    let mut game = payment_game(
        370,
        [
            ("Forest", 37),
            ("Island", 1),
            ("Mountain", 1),
            ("Gray Ogre", 1),
        ],
    );
    game.keep_opening_hands();
    game.mana_floats[PAYER.0] = ManaFloats::All;
    let payer = put(&mut game, "Island");
    let funder = put(&mut game, "Mountain");
    let filter = put(&mut game, "Gray Ogre");
    let payer_object = game.permanent_object(payer).unwrap();
    let island = CardPredicate::default().with(|fields| fields.named = Some("Island".into()));
    let island_tapped = Condition::at_least(
        ObjectSelector::each_you_control(island.with(|fields| fields.tapped = true)).count(),
        1,
    );
    let funder_object = game.permanent_object(funder).unwrap();
    game.state[funder_object].mana_abilities.clear();
    game.state[funder_object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Tapped)],
        effects: vec![Effect::If {
            condition: Box::new(island_tapped.clone()),
            then: vec![Effect::add_mana(Mana::parse("C"))],
            otherwise: vec![Effect::add_mana(Mana::parse("G"))],
        }]
        .into(),
        ..Default::default()
    }];
    game.state[payer_object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Sacrificed)],
        effects: vec![Effect::add_mana(Mana::parse("G"))].into(),
        ..Default::default()
    }];
    let filter_object = game.permanent_object(filter).unwrap();
    game.state[filter_object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::tap(island, 1)],
        mana_cost: ManaCost::parse("G"),
        effects: vec![Effect::If {
            condition: Box::new(island_tapped),
            then: vec![Effect::add_mana(Mana::parse("R"))],
            otherwise: vec![Effect::add_mana(Mana::parse("C"))],
        }]
        .into(),
        ..Default::default()
    }];
    game.scenario_refresh_priority().unwrap();
    let start_events = game.state.events.len();
    step_action(&mut game, activate(filter, 0)).unwrap();
    step_action(
        &mut game,
        Action::SelectCard {
            player: PAYER,
            object: payer_object,
        },
    )
    .unwrap();

    assert!(!game.live_permanent(payer).tapped);
    assert!(!offer(&game, &tap(payer)));
    assert!(!offer(&game, &activate(payer, 0)));
    assert!(game.continuation_frames(PAYER).iter().any(|frame| {
        frame
            .effect_execution_references
            .contains(&game.view_for_seat(PAYER).reference(payer_object))
    }));
    let mut fork = game.clone();
    step_action(&mut fork, activate(funder, 0)).unwrap();
    assert!(!fork.live_permanent(payer).tapped);
    choose_mana(&mut fork, "G");
    if offer(&fork, &Action::PayCost { player: PAYER }) {
        step_action(&mut fork, Action::PayCost { player: PAYER }).unwrap();
    }
    choose_mana(&mut fork, "R");
    finish_payment(&mut fork);
    assert!(fork.live_permanent(payer).tapped);
    assert!(!game.live_permanent(payer).tapped);
    assert_eq!(fork.pooled_mana(PAYER), Mana::parse("R"));
    let taps: Vec<_> = fork
        .state
        .events
        .iter()
        .skip(start_events)
        .filter_map(|event| match event {
            GameEvent::PermanentTapped {
                permanent,
                for_mana,
                ..
            } => Some((*permanent, *for_mana)),
            _ => None,
        })
        .collect();
    assert_eq!(taps, [(funder, true), (payer, false)]);
}

/// A convoke, improvise or waterbend tap pays the cost (CR 601.2h), after
/// the mana abilities (CR 601.2g): a mana ability can't read the helper's
/// tap, so the colored pip it would pay stays unpaid.
#[test]
fn help_tap_cannot_enable_the_mana_for_a_colored_pip() {
    for (assists, extra, helper_name, printed) in [
        (
            ManaPaymentAssists::new([ManaPaymentAssist::Improvise]),
            None,
            "White Lotus Tile",
            "1G",
        ),
        (
            ManaPaymentAssists::default(),
            Some(AdditionalCost::Pay(PaymentCost::waterbend(1))),
            "White Lotus Tile",
            "G",
        ),
        (
            ManaPaymentAssists::new([ManaPaymentAssist::Convoke]),
            None,
            "Gray Ogre",
            "1G",
        ),
    ] {
        let mut game = payment_game(
            366,
            [
                ("Forest", 36),
                ("Mountain", 1),
                ("Gray Ogre", 2),
                ("White Lotus Tile", 1),
            ],
        );
        game.keep_opening_hands();
        game.mana_floats[PAYER.0] = ManaFloats::All;
        let helper = put(&mut game, helper_name);
        let source = put(&mut game, "Mountain");
        let helper_object = game.permanent_object(helper).unwrap();
        game.state[helper_object].activated_abilities.clear();
        let source_object = game.permanent_object(source).unwrap();
        game.state[source_object].mana_abilities.clear();
        game.state[source_object].activated_abilities = vec![ActivatedAbilityDefinition {
            costs: vec![PaymentCost::source(How::Tapped)],
            effects: vec![Effect::If {
                condition: Box::new(Condition::at_least(
                    ObjectSelector::each_you_control(CardPredicate::default().with(|fields| {
                        fields.named = Some(helper_name.into());
                        fields.tapped = true;
                    }))
                    .count(),
                    1,
                )),
                then: vec![Effect::add_mana(Mana::parse("G"))],
                otherwise: vec![Effect::add_mana(Mana::parse("C"))],
            }]
            .into(),
            ..Default::default()
        }];
        let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
        game.state[spell].mana_cost = Some(ManaCost::parse(printed));
        game.state[spell].mana_assists = assists;
        game.state[spell].additional_costs = extra.into_iter().collect();
        game.scenario_refresh_priority().unwrap();
        assert!(
            cast_offer(&game, spell).is_none(),
            "{helper_name} {printed}"
        );
    }
}

/// A creature tapped for convoke (CR 601.2h) can't then be sacrificed for
/// mana: mana abilities come first (CR 601.2g). Sacrificed first, it pays
/// {R} and delve {1}, one short of {2}{R}{R}.
#[test]
fn convoke_cannot_precede_a_mana_sacrifice() {
    let mut game = payment_game(367, [("Forest", 37), ("Mountain", 1), ("Gray Ogre", 2)]);
    game.keep_opening_hands();
    game.mana_floats[PAYER.0] = ManaFloats::All;
    let creature = put(&mut game, "Gray Ogre");
    put(&mut game, "Mountain");
    let object = game.permanent_object(creature).unwrap();
    game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Sacrificed)],
        effects: vec![Effect::add_mana(Mana::parse("R"))].into(),
        ..Default::default()
    }];
    let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    game.state[spell].mana_assists =
        ManaPaymentAssists::new([ManaPaymentAssist::Convoke, ManaPaymentAssist::Delve]);
    game.state[spell].mana_cost = Some(ManaCost::parse("1RR"));
    game.scenario_refresh_priority().unwrap();
    // {1}{R}{R}: sacrifice for {R}, Mountain {R}, delve the creature {1}.
    assert!(cast_offer(&game, spell).is_some());
    game.state[spell].mana_cost = Some(ManaCost::parse("2RR"));
    game.scenario_refresh_priority().unwrap();
    assert!(cast_offer(&game, spell).is_none());
}

fn grant_convoke(game: &mut Game, source: PermanentId) {
    let object = game.permanent_object(source).unwrap();
    game.state[object]
        .statics
        .push(StaticAbility::SpellsHaveAssist {
            predicate: CardPredicate::default(),
            origin: crate::state::cost_modification::CastOrigin::Any,
            assist: ManaPaymentAssist::Convoke,
        });
}

#[test]
fn tower_must_leave_a_convoke_grant_for_the_remaining_pip() {
    for mode in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut game = payment_game(
            372,
            [
                ("Plains", 36),
                ("Phyrexian Tower", 1),
                ("Savannah Lions", 1),
                ("Gray Ogre", 2),
            ],
        );
        game.keep_opening_hands();
        game.mana_payment[0] = mode;
        let source = put(&mut game, "Gray Ogre");
        grant_convoke(&mut game, source);
        let lions = put(&mut game, "Savannah Lions");
        let tower = put(&mut game, "Phyrexian Tower");
        let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
        // Only the Lions can pay white. Sacrificing the Ogre removes convoke.
        game.state[spell].mana_cost = Some(ManaCost::parse("WBB"));
        game.scenario_refresh_priority().unwrap();
        assert!(cast_offer(&game, spell).is_none());

        let ogre = Action::SelectCard {
            player: PAYER,
            object: game.permanent_object(source).unwrap(),
        };

        // With a Plains the grantor can leave, but only mana can pay the rest.
        let mut funded = game.clone();
        funded.state[spell].mana_cost = Some(ManaCost::parse("1BB"));
        funded.mana_floats[0] = ManaFloats::All;
        let plains = put(&mut funded, "Plains");
        funded.scenario_refresh_priority().unwrap();
        funded.step(cast_offer(&funded, spell).unwrap()).unwrap();
        step_action(&mut funded, activate(tower, 0)).unwrap();
        step_action(&mut funded, ogre.clone()).unwrap();
        if mode == ManaPayment::Manual {
            choose_mana(&mut funded, "BB");
            assert!(!offer(
                &funded,
                &Action::WaterbendTap {
                    player: PAYER,
                    permanent: lions
                }
            ));
            if funded.paying().is_some() {
                step_action(&mut funded, tap(plains)).unwrap();
            }
        }
        finish_payment(&mut funded);
        assert!(funded.state.permanents[plains].as_ref().unwrap().tapped);
        assert!(!funded.state.permanents[lions].as_ref().unwrap().tapped);
        assert_eq!(funded.state.stack_objects.len(), 1);

        game.state[spell].mana_assists = ManaPaymentAssists::new([ManaPaymentAssist::Convoke]);
        game.scenario_refresh_priority().unwrap();
        game.step(cast_offer(&game, spell).unwrap()).unwrap();
        step_action(&mut game, activate(tower, 0)).unwrap();
        if offer(&game, &ogre) {
            step_action(&mut game, ogre).unwrap();
        }
        if mode == ManaPayment::Manual {
            choose_mana(&mut game, "BB");
        }
        assert!(game.state.permanents[source].is_none());
        step_action(
            &mut game,
            Action::WaterbendTap {
                player: PAYER,
                permanent: lions,
            },
        )
        .unwrap();
        finish_payment(&mut game);
        assert_eq!(game.state.stack_objects.len(), 1);
    }
}

#[test]
fn sacrificing_the_grantor_filters_the_pending_mana_choice() {
    for mode in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut game = payment_game(
            373,
            [("Plains", 36), ("Savannah Lions", 1), ("Gray Ogre", 3)],
        );
        game.keep_opening_hands();
        game.mana_payment[0] = mode;
        game.mana_floats[0] = ManaFloats::All;
        let source = sacrifice_for_two(&mut game, "Gray Ogre", "0");
        grant_convoke(&mut game, source);
        let object = game.permanent_object(source).unwrap();
        game.state[object].activated_abilities[0].effects = vec![Effect::ChooseOne {
            options: ["BB", "WBB", "WBBB"]
                .map(|mana| vec![Effect::add_mana(Mana::parse(mana))])
                .into(),
        }]
        .into();
        put(&mut game, "Savannah Lions");
        let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
        game.state[spell].mana_cost = Some(ManaCost::parse("WBB"));
        game.scenario_refresh_priority().unwrap();
        game.step(cast_offer(&game, spell).unwrap()).unwrap();
        step_action(&mut game, activate(source, 0)).unwrap();
        assert!(game.state.permanents[source].is_none());
        if mode == ManaPayment::Manual {
            let (_, payment, _) = game.paying().unwrap();
            assert!(!game.payment_help(PAYER, payment).convoke);
            let Decision::ManaChoice { choices, .. } =
                &game.state.suspended_decision.as_ref().unwrap().decision
            else {
                panic!("expected a choice of mana after sacrifice");
            };
            for (mode, mana) in choices.iter().enumerate() {
                assert_eq!(
                    offer(
                        &game,
                        &Action::ChooseMode {
                            player: PAYER,
                            mode
                        }
                    ),
                    *mana != Mana::parse("BB")
                );
            }
            choose_mana(&mut game, "WBB");
        }
        finish_payment(&mut game);
        assert_eq!(game.state.stack_objects.len(), 1);
    }
}

/// After a convoke tap pays part of the cost (CR 601.2h), a mana ability
/// that sacrifices its source is no longer offered (CR 601.2g); a plain
/// land tap commutes with the tap already made and still is.
#[test]
fn convoke_tap_ends_the_mana_abilities_but_keeps_land_taps() {
    for mode in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut game = payment_game(370, [("Forest", 37), ("Mountain", 2), ("Gray Ogre", 2)]);
        game.keep_opening_hands();
        game.mana_payment[0] = mode;
        game.mana_floats[PAYER.0] = ManaFloats::All;
        let creature = put(&mut game, "Gray Ogre");
        let treasure = put(&mut game, "Mountain");
        let mountain = put(&mut game, "Mountain");
        let object = game.permanent_object(treasure).unwrap();
        game.state[object].mana_abilities.clear();
        game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
            costs: vec![
                PaymentCost::source(How::Tapped),
                PaymentCost::source(How::Sacrificed),
            ],
            effects: vec![Effect::add_mana(Mana::parse("R"))].into(),
            ..Default::default()
        }];
        let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
        game.state[spell].mana_cost = Some(ManaCost::parse("1R"));
        grant_convoke(&mut game, treasure);
        game.scenario_refresh_priority().unwrap();
        game.step(cast_offer(&game, spell).unwrap()).unwrap();

        assert!(offer(&game, &activate(treasure, 0)));
        step_action(
            &mut game,
            Action::WaterbendTap {
                player: PAYER,
                permanent: creature,
            },
        )
        .unwrap();
        step_action(
            &mut game,
            Action::ChooseMode {
                player: PAYER,
                mode: TapPayment::fixed(Toward::Convoke, Color::Generic).mode(),
            },
        )
        .unwrap();
        if mode == ManaPayment::Manual {
            assert!(!offer(&game, &activate(treasure, 0)));
            assert!(offer(&game, &tap(mountain)));
            step_action(&mut game, tap(mountain)).unwrap();
        }
        finish_payment(&mut game);
        assert_eq!(game.state.stack_objects.len(), 1);
        assert!(game.state.permanents[treasure].is_some());
    }
}

#[test]
fn delve_witness_can_tap_a_sacrifice_but_skips_an_owed_tap() {
    use crate::flow::mana::{PaymentStep, SourceReservation};

    let mut game = payment_game(371, [("Forest", 38), ("Gray Ogre", 2)]);
    game.keep_opening_hands();
    let first = put(&mut game, "Forest");
    let second = put(&mut game, "Forest");
    let grantor = put(&mut game, "Gray Ogre");
    let object = game.permanent_object(grantor).unwrap();
    game.state[object]
        .statics
        .push(StaticAbility::SpellsHaveAssist {
            predicate: CardPredicate::default(),
            origin: crate::state::cost_modification::CastOrigin::Any,
            assist: ManaPaymentAssist::Delve,
        });
    // A graveyard reader leaves fixed taps independent of delve reservations.
    game.state[object].statics.push(StaticAbility::continuous(
        StaticScope::This,
        Some(Condition::at_least(
            ObjectSelector::graveyard(Actor::You, CardPredicate::default()).count(),
            1,
        )),
        vec![Modification::pump(1, 1)],
    ));
    let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    let help = Help {
        delve: Some(spell),
        ..Default::default()
    };
    let priced = ManaCost::parse("1G");
    let cost = help.cost_after_arrivals(&priced, 1);
    for (reservation, payer) in [
        (SourceReservation::owed(first, false, true), first),
        (SourceReservation::tap(first), second),
    ] {
        let mut model = PaymentModel::for_cost(
            &game,
            PAYER,
            None,
            crate::flow::payment::HelpSource::Fixed(help),
            game.current_hand_mana(PAYER),
            None,
            None,
            false,
        );
        model.reserve(reservation);
        let obligations = game.cost_obligations(
            PAYER,
            &cost,
            CostPermissionContext::from_help(help),
            0.into(),
            model.coupled.is_some(),
        );
        assert_eq!(
            model
                .problem(&game.pooled_mana(PAYER), &obligations)
                .witness(),
            Some(vec![PaymentStep::Fixed(payer), PaymentStep::Spend])
        );
    }
}

#[test]
fn reserving_delve_cannot_unlock_a_convoke_color() {
    let mut game = payment_game(371, [("Forest", 37), ("Gray Ogre", 3)]);
    game.keep_opening_hands();
    let helper = put(&mut game, "Gray Ogre");
    let object = game.permanent_object(helper).unwrap();
    game.state[object].statics = vec![StaticAbility::continuous(
        StaticScope::This,
        Some(Condition::at_least(
            ObjectSelector::graveyard(Actor::You, CardPredicate::creature()).count(),
            1,
        )),
        vec![Modification::SetColors(Default::default())],
    )];
    let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    let forest = put_in_graveyard(&mut game, "Forest");
    let ogre = put(&mut game, "Gray Ogre");
    let ogre = game.move_object(game.permanent_object(ogre).unwrap(), ZoneType::Graveyard);
    assert!(game.graveyard_payers(PAYER, spell).eq([forest, ogre]));
    game.state[spell].mana_cost = Some(ManaCost::parse("1R"));
    game.state[spell].mana_assists =
        ManaPaymentAssists::new([ManaPaymentAssist::Delve, ManaPaymentAssist::Convoke]);
    game.scenario_refresh_priority().unwrap();

    // The graveyard still contains the Ogre when convoke checks colors.
    assert!(cast_offer(&game, spell).is_none());
}

#[test]
fn improvise_and_delve_keep_the_artifact_type_in_either_order() {
    let mut game = payment_game(368, [("Forest", 38), ("Mountain", 1), ("Gray Ogre", 1)]);
    game.keep_opening_hands();
    game.mana_floats[PAYER.0] = ManaFloats::All;
    let helper = put(&mut game, "Mountain");
    let object = game.permanent_object(helper).unwrap();
    game.state[object].mana_abilities.clear();
    game.state[object].statics = vec![StaticAbility::continuous(
        StaticScope::This,
        Some(Condition::at_least(
            ObjectSelector::graveyard(Actor::You, CardPredicate::default()).count(),
            1,
        )),
        vec![Modification::AddTypes(vec![CardType::Artifact])],
    )];
    let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    let graveyard = put_in_graveyard(&mut game, "Forest");
    game.state[spell].mana_cost = Some(ManaCost::parse("2GG"));
    game.state[spell].mana_assists =
        ManaPaymentAssists::new([ManaPaymentAssist::Delve, ManaPaymentAssist::Improvise]);
    game.state
        .mana_pool_mut(PAYER)
        .add(&Mana::parse("GG"), None);
    game.scenario_refresh_priority().unwrap();
    game.step(cast_offer(&game, spell).unwrap()).unwrap();

    let improvise = Action::WaterbendTap {
        player: PAYER,
        permanent: helper,
    };
    let exile = Action::SelectCard {
        player: PAYER,
        object: graveyard,
    };
    for order in [[improvise.clone(), exile.clone()], [exile, improvise]] {
        let mut fork = game.fork_unobserved();
        for action in order {
            step_action(&mut fork, action).unwrap();
        }
        finish_payment(&mut fork);
        assert_eq!(fork.state.stack_objects.len(), 1);
        assert_eq!(fork.state.zones.size(ZoneType::Exile, PAYER), 1);
    }
}

#[test]
fn painland_auto_cast_keeps_the_fixed_prefix_and_damage() {
    for entry_trigger in [false, true] {
        let mut game = payment_game(
            357,
            [
                ("Forest", 30),
                ("Siege Rhino", 1),
                ("Battlefield Forge", 8),
                ("Gray Ogre", 1),
            ],
        );
        game.keep_opening_hands();
        game.mana_payment[PAYER.0] = ManaPayment::Auto;
        if entry_trigger {
            put(&mut game, "Siege Rhino");
        }
        let lands = [(); 8].map(|_| put(&mut game, "Battlefield Forge"));
        let skipped = game.skip_trivial_count;
        super::cast_only_card(&mut game, PAYER, "Gray Ogre");
        assert!(lands.iter().all(|&id| game.live_permanent(id).tapped));
        assert_eq!(game.state.players[PAYER.0].life, 19);
        assert_eq!(game.pooled_mana(PAYER), Mana::parse("CCCCC"));
        // Seven fixed taps, the colored activation and its output choice.
        assert_eq!(game.skip_trivial_count - skipped, 9);
    }
}

#[test]
fn painland_damage_can_trigger_the_active_opponents_speed() {
    let mut game = payment_game(357, [("Forest", 39), ("Battlefield Forge", 1)]);
    game.keep_opening_hands();
    let land = put(&mut game, "Battlefield Forge");
    let prediction = |game: &Game| {
        let scan = game.payment_sources(PAYER);
        let source = scan.sources.iter().find(|s| s.permanent == land).unwrap();
        let colored = &source.abilities[0];
        (!colored.facts.unverified_suffix).then_some(colored.life_delta)
    };

    game.set_player_speed(PAYER, 1);
    assert_eq!(game.active_player(), PAYER);
    assert_eq!(prediction(&game), Some(-1));

    let opponent = PlayerId(1);
    game.state.turn.active_player = opponent;
    game.set_player_speed(opponent, 1);
    assert_eq!(prediction(&game), None);
    game.set_player_speed(opponent, crate::state::player::MAX_SPEED);
    assert_eq!(prediction(&game), Some(-1));
    game.set_player_speed(opponent, 1);
    game.state.mark_speed_trigger_fired(opponent);
    assert_eq!(prediction(&game), Some(-1));
}

#[test]
fn painland_predictions_keep_each_colored_activation_at_low_life() {
    let mut game = payment_game(
        357,
        [("Forest", 36), ("Battlefield Forge", 3), ("Gray Ogre", 1)],
    );
    game.keep_opening_hands();
    let lands = [(); 3].map(|_| put(&mut game, "Battlefield Forge"));
    let check = |game: &Game, expected: [i32; 3]| {
        let scan = game.payment_sources(PAYER);
        for (land, delta) in lands.into_iter().zip(expected) {
            let source = scan.sources.iter().find(|s| s.permanent == land).unwrap();
            let view = game.characteristics(land);
            let (_, suffix) = view.activated_abilities[0].mana_parts().unwrap();
            assert_eq!(
                game.mana_suffix_life_delta(PAYER, source.object, suffix),
                Some(delta)
            );
            assert_eq!(source.abilities[0].life_delta, delta);
            assert!(!source.abilities[0].facts.unverified_suffix);
        }
        assert_eq!(
            game.mana_ability_actions(PAYER, true),
            lands.map(|id| activate(id, 0))
        );
    };
    check(&game, [-1; 3]);
    game.scenario_set_life(PAYER, 1);
    check(&game, [-1; 3]);
    let second = game.permanent_object(lands[1]).unwrap();
    game.state[second].keywords.insert(Keyword::Lifelink);
    check(&game, [-1, 0, -1]);
    let shield = put(&mut game, "Gray Ogre");
    let object = game.permanent_object(shield).unwrap();
    game.state[object].replacement_effects = vec![ReplacementEffect::ModifyDamage {
        source: DamageSource::any(),
        recipient: DamageRecipient::player_or_their_permanents(Actor::You),
        kind: DamageKind::Noncombat,
        transform: DamageTransform::PreventAll,
    }];
    check(&game, [0; 3]);
}

#[test]
fn coupled_damage_prevention_is_needed_before_sacrifice() {
    let mut game = payment_game(
        357,
        [("Forest", 38), ("Gray Ogre", 1), ("Tarnished Citadel", 1)],
    );
    game.keep_opening_hands();
    game.scenario_set_life(PAYER, 3);
    let protection = put(&mut game, "Gray Ogre");
    let citadel = put(&mut game, "Tarnished Citadel");
    let object = game.permanent_object(protection).unwrap();
    game.state[object].replacement_effects = vec![ReplacementEffect::ModifyDamage {
        source: DamageSource::any(),
        recipient: DamageRecipient::player_or_their_permanents(Actor::You),
        kind: DamageKind::Noncombat,
        transform: DamageTransform::PreventAll,
    }];
    game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![
            PaymentCost::source(How::Tapped),
            PaymentCost::source(How::Sacrificed),
        ],
        effects: vec![Effect::add_mana(Mana::parse("G"))].into(),
        ..Default::default()
    }];
    pay_during_resolution(&mut game, "GR", 2);

    assert!(offer(&game, &activate(citadel, 0)));
    assert!(!offer(&game, &activate(protection, 0)));
    step_action(&mut game, activate(citadel, 0)).unwrap();
    choose_mana(&mut game, "R");
    step_action(&mut game, activate(protection, 0)).unwrap();
    choose_mana(&mut game, "G");
    finish_payment(&mut game);
    assert_eq!(game.state.players[PAYER.0].life, 1);
}

#[test]
fn coupled_audience_needs_the_counter_until_its_tap() {
    let mut game = payment_game(
        358,
        [("Forest", 38), ("Gray Ogre", 1), ("Raucous Audience", 1)],
    );
    game.keep_opening_hands();
    let ogre = put(&mut game, "Gray Ogre");
    let audience = put(&mut game, "Raucous Audience");
    let kind = CounterKind::PlusOnePlusOne;
    game.state.change_counters(ogre, kind, 2);
    let object = game.permanent_object(ogre).unwrap();
    game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::remove_counters(kind, 1)],
        effects: vec![Effect::add_mana(Mana::parse("R"))].into(),
        ..Default::default()
    }];
    pay_during_resolution(&mut game, "GGR", 0);
    assert!(offer(&game, &activate(audience, 0)));
    assert!(!offer(&game, &activate(ogre, 0)));
    step_action(&mut game, activate(audience, 0)).unwrap();
    choose_mana(&mut game, "GG");
    step_action(&mut game, activate(ogre, 0)).unwrap();
    choose_mana(&mut game, "R");
    finish_payment(&mut game);
}

#[test]
fn coupled_sacrifice_history_counts_a_treasure_token() {
    let mut game = payment_game(359, [("Forest", 39), ("Gray Ogre", 1)]);
    game.keep_opening_hands();
    let ogre = put(&mut game, "Gray Ogre");
    let object = game.permanent_object(ogre).unwrap();
    game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Tapped)],
        effects: vec![Effect::If {
            condition: Box::new(Condition::at_least(
                EffectValue::this_turn_count(PlayerSelector::You, TurnCount::PermanentsSacrificed),
                1,
            )),
            then: vec![Effect::add_mana(Mana::parse("GG"))],
            otherwise: vec![Effect::add_mana(Mana::parse("G"))],
        }]
        .into(),
        ..Default::default()
    }];
    game.run_execution(Frame::new(
        PAYER,
        vec![Effect::create_tokens("token.treasure", 1)],
    ))
    .unwrap();
    let treasure = game
        .iter_battlefield_permanents(PAYER)
        .find(|id| *id != ogre)
        .unwrap();
    pay_during_resolution(&mut game, "GGR", 0);

    assert!(!offer(&game, &activate(ogre, 0)));
    step_action(&mut game, activate(treasure, 0)).unwrap();
    choose_mana(&mut game, "R");
    step_action(&mut game, activate(ogre, 0)).unwrap();
    choose_mana(&mut game, "GG");
    finish_payment(&mut game);
}

#[test]
fn coupled_tile_and_kyoshi_count_creatures_before_sacrifice() {
    for name in ["White Lotus Tile", "The Legend of Kyoshi"] {
        let mut game = payment_game(360, [("Forest", 37), ("Gray Ogre", 2), (name, 1)]);
        game.keep_opening_hands();
        let reader = put(&mut game, name);
        let sacrifice = put(&mut game, "Gray Ogre");
        let object = game.permanent_object(sacrifice).unwrap();
        game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
            costs: vec![
                PaymentCost::source(How::Tapped),
                PaymentCost::source(How::Sacrificed),
            ],
            effects: vec![Effect::add_mana(Mana::parse("R"))].into(),
            ..Default::default()
        }];
        // A second Ogre supplies the Tile's shared type. Kyoshi needs a
        // stronger creature for sacrificing the Ogre to change her output.
        let (mana, cost) = if name == "White Lotus Tile" {
            put(&mut game, "Gray Ogre");
            ("GG", "GGR")
        } else {
            game.transform_permanent(reader, crate::flow::zones::TransformCause::Instruction);
            game.state
                .change_counters(sacrifice, CounterKind::PlusOnePlusOne, 4);
            ("GGGGGG", "GGGGGGR")
        };
        pay_during_resolution(&mut game, cost, 0);

        assert!(offer(&game, &activate(reader, 0)));
        assert!(!offer(&game, &activate(sacrifice, 0)));
        step_action(&mut game, activate(reader, 0)).unwrap();
        choose_mana(&mut game, mana);
        step_action(&mut game, activate(sacrifice, 0)).unwrap();
        choose_mana(&mut game, "R");
        finish_payment(&mut game);
    }
}

#[test]
fn waterbend_help_taps_match_restored_payment() {
    check_published_help_taps(true);
}

#[test]
fn improvise_cast_retains_drum_choices_and_restore_batches_labels() {
    use crate::state::player::PlayerConfig;

    let mut env = crate::Env::new(372, false, false);
    env.reset(vec![
        PlayerConfig::new(
            "payer",
            [
                ("Island".into(), 36),
                ("Springleaf Drum".into(), 3),
                ("Kappa Cannoneer".into(), 1),
            ]
            .into(),
        ),
        PlayerConfig::new("opponent", [("Forest".into(), 40)].into()),
    ])
    .unwrap();
    let game = env.fixture_game_mut();
    game.keep_opening_hands();
    for counters in 0..3 {
        let drum = put(game, "Springleaf Drum");
        game.state
            .change_counters(drum, CounterKind::PlusOnePlusOne, counters);
    }
    let spell = only_card_in_main(game, PAYER, "Kappa Cannoneer");
    game.state
        .mana_pool_mut(PAYER)
        .add(&Mana::parse("3U"), None);
    game.scenario_refresh_priority().unwrap();
    let cast = cast_offer(game, spell).unwrap();
    #[cfg(feature = "benchmark")]
    crate::benchmark_payments::reset();
    env.step(cast as i64).unwrap();
    assert!(env.fixture_game_mut().state.help_taps.get().is_some());
    #[cfg(all(feature = "benchmark", not(debug_assertions)))]
    assert_eq!(crate::benchmark_payments::snapshot().supply_indexes, 2);

    #[cfg(feature = "benchmark")]
    crate::benchmark_payments::reset();
    let live = env.observation_for_player(0).unwrap();
    assert_eq!(live.action_space.actions.len(), 3);
    // Debug builds also verify the retained batch against a fresh solve.
    #[cfg(feature = "benchmark")]
    assert_eq!(
        crate::benchmark_payments::snapshot().supply_indexes,
        u64::from(cfg!(debug_assertions))
    );

    let mut restored = env.snapshot().unwrap().restore(Default::default()).unwrap();
    #[cfg(feature = "benchmark")]
    crate::benchmark_payments::reset();
    let cold = restored.observation_for_player(0).unwrap();
    #[cfg(feature = "benchmark")]
    assert_eq!(crate::benchmark_payments::snapshot().supply_indexes, 1);
    assert_eq!(live.to_json(), cold.to_json());
    for game in [env.fixture_game_mut(), restored.fixture_game_mut()] {
        crate::policy_input::project_with_offer_limit(game, 2, true)
            .and_then(crate::policy_input::PolicyInput::admit)
            .unwrap();
    }
    assert!(restored.fixture_game_mut().state.help_taps.get().is_none());
}

#[test]
fn staged_help_taps_match_restored_payment() {
    check_published_help_taps(false);
}

fn check_published_help_taps(waterbend: bool) {
    use crate::agent::observation::Observation;
    use crate::flow::game::{ActivationSource, PendingChoice};
    use crate::flow::payment::Operation;
    use crate::state::player::PlayerConfig;

    let mut env = crate::Env::new(372, false, false);
    env.reset(vec![
        PlayerConfig::new(
            "payer",
            [("Mountain".into(), 38), ("Gray Ogre".into(), 2)].into(),
        ),
        PlayerConfig::new("opponent", [("Forest".into(), 40)].into()),
    ])
    .unwrap();
    let game = env.fixture_game_mut();
    game.keep_opening_hands();
    let helper = put(game, "Gray Ogre");
    let object = game.permanent_object(helper).unwrap();
    game.state[object].color_override = Some([Color::White, Color::Red].into_iter().collect());
    game.state[object].types.types.insert(CardType::Artifact);
    let spell = only_card_in_main(game, PAYER, "Gray Ogre");
    game.state[spell].mana_cost = Some(ManaCost::parse(if waterbend { "WR" } else { "1WR" }));
    game.state[spell].mana_assists =
        ManaPaymentAssists::new([ManaPaymentAssist::Convoke, ManaPaymentAssist::Improvise]);
    if waterbend {
        game.state[spell]
            .additional_costs
            .push(AdditionalCost::Pay(PaymentCost::Waterbend {
                generic: 1,
                x: 0,
            }));
    }
    game.state
        .mana_pool_mut(PAYER)
        .add(&Mana::parse("CWR"), None);
    game.scenario_refresh_priority().unwrap();
    let cast = cast_offer(game, spell).unwrap();
    let decision = game.published_decision.take().unwrap();
    game.execute_published_choice(&decision.space, cast)
        .unwrap();
    // An evicted tap table must stay cold when the staged actions are
    // verified. Waterbend builds its actions for the first time at publication.
    game.state.help_taps.take();
    game.finish_published_choice(decision.space.player, cast)
        .unwrap();

    let tap = Action::WaterbendTap {
        player: PAYER,
        permanent: helper,
    };
    assert_eq!(
        game.action_description(&tap).as_deref(),
        Some(if waterbend {
            "Tap Gray Ogre to pay {W} or {R} or {1} (convoke) or {1} (improvise) or {1} (waterbend)"
        } else {
            "Tap Gray Ogre to pay {W} or {R} or {1} (convoke) or {1} (improvise)"
        })
    );
    let mut restored = env.snapshot().unwrap().restore(Default::default()).unwrap();
    let cold = restored.fixture_game_mut();
    let live = env.fixture_game_mut();
    assert_eq!(live.state.help_taps.get().is_some(), waterbend);
    assert!(cold.state.help_taps.get().is_none());
    let viewers = |game: &Game| {
        [PAYER, PlayerId(1)].map(|viewer| Observation::for_player(game, viewer).to_json())
    };
    assert_eq!(viewers(live), viewers(cold));

    let mut tapped = live.clone();
    tapped.state.tap(helper);
    assert!(tapped.execute_action(&tap).is_err());

    // An announcement can reserve the very same permanent with {T}.
    let mut reserved = live.clone();
    let Some(PendingChoice::Pay { payment, .. }) = &mut reserved.pending_choice else {
        panic!("expected an announced payment");
    };
    payment.operation =
        Operation::activation(ActivationSource::Permanent(helper), 0, Box::default(), 0);
    payment.owed.push(CostComponent::Source(How::Tapped));
    assert!(reserved.execute_action(&tap).is_err());

    for action in [
        tap,
        Action::ChooseMode {
            player: PAYER,
            mode: TapPayment::fixed(Toward::Improvise, Color::Generic).mode(),
        },
    ] {
        step_action(live, action.clone()).unwrap();
        step_action(cold, action).unwrap();
        assert_eq!(live.action_space(), cold.action_space());
        assert_eq!(viewers(live), viewers(cold));
    }
}

#[test]
fn convoke_tap_pays_hybrid_and_phyrexian_pips() {
    for pip in [
        CostPip::Hybrid {
            hybrid: [Color::Red, Color::White],
        },
        CostPip::Phyrexian {
            phyrexian: Color::Red,
        },
    ] {
        convoke_pip(pip);
    }
}

fn convoke_pip(pip: CostPip) {
    let mut game = payment_game(372, [("Mountain", 38), ("Gray Ogre", 2)]);
    game.keep_opening_hands();
    let creature = put(&mut game, "Gray Ogre");
    let mountain = put(&mut game, "Mountain");
    let _extra_mountain = put(&mut game, "Mountain");
    let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    let symbol = pip.symbol();
    game.state[spell].mana_cost = Some(ManaCost::parse(&format!("{{1}}{symbol}")));
    game.state[spell].mana_assists = ManaPaymentAssists::new([ManaPaymentAssist::Convoke]);
    game.scenario_refresh_priority().unwrap();
    game.step(cast_offer(&game, spell).unwrap()).unwrap();

    let tap_action = Action::WaterbendTap {
        player: PAYER,
        permanent: creature,
    };
    let tap_label = game
        .action_description(&tap_action)
        .expect("convoke tap has a label");
    assert!(
        tap_label.contains(&symbol),
        "expected {symbol} in tap offer label, got {tap_label:?}"
    );
    crate::policy_input::project(&game)
        .and_then(crate::policy_input::PolicyInput::admit)
        .expect("input admits convoke tap offer");

    step_action(&mut game, tap_action).unwrap();
    let payment = TapPayment {
        toward: Toward::Convoke,
        pip,
    };
    let mode_action = Action::ChooseMode {
        player: PAYER,
        mode: payment.mode(),
    };
    let mode_label = game
        .action_description(&mode_action)
        .expect("convoke mode has a label");
    assert!(
        mode_label.contains(&symbol),
        "expected {symbol} in mode label, got {mode_label:?}"
    );
    crate::policy_input::project(&game)
        .and_then(crate::policy_input::PolicyInput::admit)
        .expect("input admits convoke mode choice");

    step_action(&mut game, mode_action).unwrap();
    let context = game.decision_context(PAYER).unwrap();
    assert_eq!(
        context
            .mana_progress
            .as_ref()
            .map(|progress| progress.remaining.as_str()),
        Some("{1}")
    );

    step_action(&mut game, tap(mountain)).unwrap();
    finish_payment(&mut game);
    assert_eq!(game.state.stack_objects.len(), 1);
    assert!(game.state.permanents[creature].as_ref().unwrap().tapped);
}

/// A payment-relevant mana-reading static makes every tap stateful (the
/// coupled model), which empties the help actions while a fixed land is still
/// needed. Every waterbend still has an action: `Auto` and `Manual` with
/// floats off both finish the payment.
#[test]
fn coupled_announced_waterbend_always_offers_a_legal_action() {
    for (generic, creatures) in [(3u8, 1usize), (6, 4)] {
        for mode in [ManaPayment::Auto, ManaPayment::Manual] {
            let mut game = payment_game(371, [("Swamp", 20), ("Gray Ogre", 20)]);
            game.keep_opening_hands();
            game.mana_payment[PAYER.0] = mode;
            game.mana_floats[PAYER.0] = ManaFloats::Off;
            let stateful = put(&mut game, "Gray Ogre");
            let object = game.live_permanent(stateful).object;
            game.state[object]
                .statics
                .push(StaticAbility::KeywordGrant(StaticKeywordGrant {
                    scope: StaticScope::This,
                    condition: Some(Condition::UnspentManaAtLeast { count: 6 }),
                    keywords: Keywords::of(&[Keyword::Haste]),
                }));
            assert!(game.with_layer_board(|board| board.arithmetic.stateful_tap()));
            let swamp = put(&mut game, "Swamp");
            for _ in 0..creatures {
                put(&mut game, "Gray Ogre");
            }
            let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
            game.state[spell].mana_cost = Some(ManaCost::parse("0"));
            game.state[spell].additional_costs =
                vec![AdditionalCost::Pay(PaymentCost::waterbend(generic))];
            game.scenario_refresh_priority().unwrap();
            let cast = game
                .action_space()
                .unwrap()
                .actions
                .iter()
                .position(|a| matches!(a, Action::CastSpell { object, .. } if *object == spell))
                .expect("waterbend cast is offered");
            game.step(cast).unwrap();
            let on_stack = |game: &Game| {
                game.paying().is_none()
                    && matches!(game.state.stack_objects.as_slice(), [StackObject::Spell(_)])
            };
            for _ in 0..40 {
                if on_stack(&game) {
                    break;
                }
                let space = game.action_space().unwrap();
                assert!(!space.actions.is_empty(), "{mode:?} waterbend {generic}");
                let pick = space
                    .actions
                    .iter()
                    .position(|a| matches!(a, Action::WaterbendTap { .. } | Action::PayCost { .. }))
                    .or_else(|| {
                        space
                            .actions
                            .iter()
                            .position(|a| matches!(a, Action::TapForMana { .. }))
                    })
                    .unwrap_or(0);
                game.step(pick).unwrap();
                if game
                    .state
                    .zones
                    .zone_objects(ZoneType::Stack, PAYER)
                    .contains(spell)
                {
                    break;
                }
            }
            assert!(
                on_stack(&game),
                "{mode:?} waterbend {generic} finished casting"
            );
            // The creatures alone fall one short, so the Swamp must have paid.
            assert!(
                game.state.permanents[swamp].as_ref().unwrap().tapped,
                "{mode:?} waterbend {generic} taps the Swamp"
            );
        }
    }
}

/// Indestructible on tapped creatures changes nothing payment reads until a
/// mana ability inspects keywords; then every tap is ordered.
#[test]
fn tapped_keyword_grant_orders_taps_only_for_a_keyword_reader() {
    for reads_keyword in [false, true] {
        let mut game = payment_game(
            547,
            [("Adept Watershaper", 1), ("Gray Ogre", 1), ("Forest", 38)],
        );
        game.keep_opening_hands();
        put(&mut game, "Adept Watershaper");
        let reader = put(&mut game, "Gray Ogre");
        let object = game.live_permanent(reader).object;
        game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
            costs: vec![PaymentCost::source(How::Tapped)],
            restrictions: ActivationRestrictions {
                condition: reads_keyword.then_some(
                    Condition::at_least(
                        ObjectSelector::each_you_control(CardPredicate::keyword(
                            Keyword::Indestructible,
                        ))
                        .count(),
                        1,
                    )
                    .into(),
                ),
                ..Default::default()
            },
            effects: vec![Effect::add_mana(Mana::parse("C"))].into(),
            ..Default::default()
        }];
        game.scenario_refresh_priority().unwrap();
        let profile = game.with_layer_board(|board| board.arithmetic);
        assert_eq!(profile.stateful_tap(), reads_keyword);
    }
}

/// Offering the fixed taps of a coupled waterbend must not enumerate every
/// subset of the remaining helper creatures (measured: 56 states).
#[test]
fn coupled_waterbend_offers_fixed_taps_within_a_state_bound() {
    let mut game = payment_game(
        374,
        [
            ("Forest", 30),
            ("Gray Ogre", 8),
            ("Ozai, the Phoenix King", 1),
        ],
    );
    game.keep_opening_hands();
    let forests: Vec<_> = (0..4).map(|_| put(&mut game, "Forest")).collect();
    for _ in 0..6 {
        put(&mut game, "Gray Ogre");
    }
    let ozai = put(&mut game, "Ozai, the Phoenix King");
    let object = game.permanent_object(ozai).unwrap();
    game.state[object]
        .statics
        .push(StaticAbility::KeywordGrant(StaticKeywordGrant {
            scope: StaticScope::This,
            condition: Some(Condition::UnspentManaAtLeast { count: 6 }),
            keywords: Keywords::of(&[Keyword::Lifelink]),
        }));
    let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    game.state[spell].mana_cost = Some(ManaCost::default());
    game.state[spell].additional_costs = vec![AdditionalCost::Pay(PaymentCost::Waterbend {
        generic: 10,
        x: 0,
    })];
    game.scenario_refresh_priority().unwrap();
    let before = game.payment_cache.borrow().coupled.states;
    game.step(cast_offer(&game, spell).unwrap()).unwrap();
    assert!(forests.iter().any(|&forest| offer(&game, &tap(forest))));
    let visited = game.payment_cache.borrow().coupled.states - before;
    assert!(visited < 500, "{visited}");
}

/// A resolution waterbend ("unless pays {3}") on a coupled board completes
/// under both payment modes instead of stranding in an empty action space.
#[test]
fn coupled_resolution_waterbend_offers_fixed_taps_in_both_modes() {
    for mode in [ManaPayment::Auto, ManaPayment::Manual] {
        let mut game = payment_game(
            375,
            [
                ("Forest", 30),
                ("Gray Ogre", 8),
                ("Ozai, the Phoenix King", 1),
            ],
        );
        game.keep_opening_hands();
        game.mana_payment[PAYER.0] = mode;
        let forests: Vec<_> = (0..3).map(|_| put(&mut game, "Forest")).collect();
        put(&mut game, "Gray Ogre");
        let ozai = put(&mut game, "Ozai, the Phoenix King");
        let object = game.permanent_object(ozai).unwrap();
        game.state[object]
            .statics
            .push(StaticAbility::KeywordGrant(StaticKeywordGrant {
                scope: StaticScope::This,
                condition: Some(Condition::UnspentManaAtLeast { count: 6 }),
                keywords: Keywords::of(&[Keyword::Lifelink]),
            }));
        game.scenario_refresh_priority().unwrap();

        let mut payment = PaymentProgress::new(
            PAYER,
            vec![CostComponent::Mana {
                cost: ManaCost::default().with_generic(5),
                help: Help {
                    waterbend: 5,
                    ..Default::default()
                },
            }],
            Vec::new(),
            Vec::new(),
        );
        payment.committed = true;
        game.continue_resolution(
            Frame::new(PAYER, Vec::new()),
            Some(Decision::Payment(payment)),
        )
        .unwrap();
        game.tick().unwrap();

        for _ in 0..16 {
            if game.state.suspended_decision.is_none() {
                break;
            }
            let actions = game.action_space().unwrap().actions.clone();
            assert!(!actions.is_empty(), "{mode:?}: stranded");
            let next = actions
                .iter()
                .find(|a| matches!(a, Action::TapForMana { .. }))
                .or_else(|| {
                    actions
                        .iter()
                        .find(|a| matches!(a, Action::WaterbendTap { .. }))
                })
                .or_else(|| actions.iter().find(|a| matches!(a, Action::PayCost { .. })))
                .unwrap()
                .clone();
            step_action(&mut game, next).unwrap();
        }
        assert!(game.state.suspended_decision.is_none(), "{mode:?}");
        assert!(forests
            .iter()
            .chain([&ozai])
            .any(|&p| game.state.permanents[p].as_ref().unwrap().tapped));
    }
}

/// Previewing a fixed tap inside a coupled waterbend reports that the player
/// still chooses the remaining taps, not that the payment is unavailable.
#[test]
fn coupled_waterbend_fixed_tap_previews_as_needs_choice() {
    let mut game = payment_game(
        376,
        [
            ("Forest", 30),
            ("Gray Ogre", 8),
            ("Ozai, the Phoenix King", 1),
        ],
    );
    game.keep_opening_hands();
    let forest = put(&mut game, "Forest");
    for _ in 0..6 {
        put(&mut game, "Gray Ogre");
    }
    let ozai = put(&mut game, "Ozai, the Phoenix King");
    let object = game.permanent_object(ozai).unwrap();
    game.state[object]
        .statics
        .push(StaticAbility::KeywordGrant(StaticKeywordGrant {
            scope: StaticScope::This,
            condition: Some(Condition::UnspentManaAtLeast { count: 6 }),
            keywords: Keywords::of(&[Keyword::Lifelink]),
        }));
    let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    game.state[spell].mana_cost = Some(ManaCost::default());
    game.state[spell].additional_costs = vec![AdditionalCost::Pay(PaymentCost::Waterbend {
        generic: 7,
        x: 0,
    })];
    game.scenario_refresh_priority().unwrap();
    game.step(cast_offer(&game, spell).unwrap()).unwrap();

    let index = game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .position(|action| *action == tap(forest))
        .expect("the fixed tap is offered");
    let frame = game.semantic_decision_frame().unwrap();
    let preview = game
        .payment_preview(PAYER, frame.revision, &frame.fingerprint, index)
        .unwrap();
    assert_eq!(
        preview.state,
        crate::flow::mana::preview::PaymentPreviewState::NeedsChoice
    );
}

#[test]
fn channel_x_and_pinned_payments_match_exact_witnesses() {
    use crate::flow::mana::{ManaActivationKind, Obligation, PaymentCandidate};
    use crate::state::effect::Affected;

    let mut game = payment_game(365, [("Forest", 40)]);
    game.keep_opening_hands();
    let forest = put(&mut game, "Forest");
    game.scenario_set_life(PAYER, 7);
    for modification in [
        Modification::PayLifeToAddMana,
        Modification::LifeTotalCantChange,
    ] {
        let locked = modification == Modification::LifeTotalCantChange;
        game.apply_continuous(
            None,
            PAYER,
            [Affected::Player(PAYER)],
            modification,
            EffectDuration::EndOfTurn,
        );
        let model = PaymentModel::current(&game, PAYER, None);
        assert!(model.coupled.is_some());
        let pool = game.pooled_mana(PAYER);
        for x in 0..=5 {
            let owed = vec![Obligation::mana(ManaCost::parse("{X}{X}").with_x(x))];
            let problem = model.problem(&pool, &owed);
            let payable = x == 0 || !locked && x <= 4;
            assert_eq!(problem.witness().is_some(), payable);
            assert_eq!(problem.is_feasible(), payable);
            for step in [
                PaymentCandidate::PayLifeToAddMana,
                PaymentCandidate::Produce(forest, ManaActivationKind::FixedTap),
            ] {
                assert_eq!(
                    problem.step_is_legal(step.clone()),
                    problem.witness_after(step).is_some()
                );
            }
        }
    }
}

#[test]
fn channel_funds_a_mana_fee_before_the_saved_caller() {
    use crate::state::effect::Affected;

    let mut game = payment_game(364, [("Forest", 39), ("Gray Ogre", 1)]);
    game.keep_opening_hands();
    let source = put(&mut game, "Gray Ogre");
    let object = game.permanent_object(source).unwrap();
    game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
        mana_cost: ManaCost::parse("1"),
        costs: vec![PaymentCost::source(How::Tapped), PaymentCost::Life(1)],
        effects: vec![Effect::add_mana(Mana::parse("B")), Effect::gain_life(2)].into(),
        ..Default::default()
    }];
    game.scenario_set_life(PAYER, 2);
    game.apply_continuous(
        None,
        PAYER,
        [Affected::Player(PAYER)],
        Modification::PayLifeToAddMana,
        EffectDuration::EndOfTurn,
    );
    // The caller itself has no pip colorless mana can pay. Search still
    // needs to enter the activation and fund its generic fee with Channel.
    assert!(game.can_pay_with_mana_abilities(PAYER, &ManaCost::parse("B"), None));
    pay_during_resolution(&mut game, "BC", 0);
    step_action(&mut game, activate(source, 0)).unwrap();
    let channel = Action::PayLifeToAddMana { player: PAYER };
    step_action(&mut game, channel.clone()).unwrap();
    if matches!(
        game.state.suspended_decision.as_ref().map(|s| &s.decision),
        Some(Decision::ManaChoice { .. })
    ) {
        choose_mana(&mut game, "B");
    }
    assert_eq!(game.state.players[PAYER.0].life, 2);
    step_action(&mut game, channel).unwrap();
    finish_payment(&mut game);
    assert_eq!(game.state.players[PAYER.0].life, 1);
    assert_eq!(game.pooled_mana(PAYER).total(), 0);
}

#[test]
fn channel_and_phyrexian_payment_can_be_chosen_in_either_order() {
    use crate::state::effect::Affected;

    let mut root = payment_game(364, [("Forest", 40)]);
    root.keep_opening_hands();
    root.scenario_set_life(PAYER, 3);
    for modification in [
        Modification::PayLifeToAddMana,
        Modification::CantLoseAndOpponentsCantWin,
    ] {
        root.apply_continuous(
            None,
            PAYER,
            [Affected::Player(PAYER)],
            modification,
            EffectDuration::EndOfTurn,
        );
    }
    pay_during_resolution(&mut root, "{C}{B/P}", 0);
    let channel = Action::PayLifeToAddMana { player: PAYER };
    let phyrexian = root
        .action_space()
        .unwrap()
        .actions
        .iter()
        .find(|action| matches!(action, Action::ChooseMode { .. }))
        .unwrap()
        .clone();
    for order in [[channel.clone(), phyrexian.clone()], [phyrexian, channel]] {
        let mut game = root.clone();
        for action in order {
            step_action(&mut game, action).unwrap();
        }
        finish_payment(&mut game);
        assert_eq!(game.state.players[PAYER.0].life, 0);
        assert_eq!(game.pooled_mana(PAYER).total(), 0);
    }
}

#[test]
fn leyline_of_the_guildpact_with_crystal_vein_publishes_full_walking_ballista_x_without_coupling() {
    let mut game = payment_game(
        366,
        [
            ("Leyline of the Guildpact", 4),
            ("Crystal Vein", 4),
            ("Walking Ballista", 4),
            ("Plains", 6),
            ("Island", 6),
            ("Mountain", 6),
            ("Forest", 10),
        ],
    );
    game.keep_opening_hands();
    for _ in 0..3 {
        put(&mut game, "Leyline of the Guildpact");
    }
    for _ in 0..2 {
        put(&mut game, "Crystal Vein");
    }
    for name in [
        "Plains", "Plains", "Island", "Island", "Mountain", "Mountain", "Forest", "Forest",
        "Forest",
    ] {
        put(&mut game, name);
    }
    let ballista = only_card_in_main(&mut game, PAYER, "Walking Ballista");
    let profile = game.with_layer_board(|board| board.arithmetic);
    assert!(profile.flags.has(PaymentMask::WRITES_NON_PT));
    assert!(!profile.flags.has(PaymentMask::DYNAMIC_WRITES_NON_PT));
    assert!(PaymentModel::current(&game, PAYER, None).coupled.is_none());

    game.payment_cache.borrow_mut().coupled.searches = 0;
    game.scenario_refresh_priority().unwrap();
    game.step(cast_offer(&game, ballista).unwrap()).unwrap();
    let x_modes: Vec<usize> = game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::ChooseMode { mode, .. } => Some(*mode),
            _ => None,
        })
        .collect();
    // 9 basic lands (1 mana each) + 2 Crystal Veins (2 mana each) = 13 mana -> X in 0..=6.
    assert_eq!(x_modes, (0..=6).collect::<Vec<_>>());
    assert_eq!(game.payment_cache.borrow().coupled.searches, 0);
}

#[test]
fn food_chain_with_leyline_publishes_exact_ballista_x_and_skips_noncreature_exiles() {
    let mut game = payment_game(
        367,
        [
            ("Leyline of the Guildpact", 2),
            ("Food Chain", 2),
            ("Walking Ballista", 2),
            ("Lightning Bolt", 2),
            ("Llanowar Elves", 4),
            ("Gray Ogre", 4),
            ("Plains", 8),
            ("Forest", 16),
        ],
    );
    game.keep_opening_hands();
    put(&mut game, "Leyline of the Guildpact");
    put(&mut game, "Food Chain");
    for _ in 0..6 {
        put(&mut game, "Forest");
    }
    put(&mut game, "Llanowar Elves"); // MV 1 -> +2 (plus tap for +1 = 3 total)
    put(&mut game, "Gray Ogre"); // MV 3 -> +4
    let ballista = only_card_in_main(&mut game, PAYER, "Walking Ballista");
    game.scenario_force_card_in_hand(PAYER, "Lightning Bolt")
        .unwrap();
    let bolt = *game
        .state
        .zones
        .zone_objects(ZoneType::Hand, PAYER)
        .iter()
        .find(|&&id| game.state[id].name == "Lightning Bolt")
        .unwrap();

    // 6 lands + tap Llanowar Elves (1) + exile Llanowar Elves (2) + exile Gray Ogre (4) = 13 -> X in 0..=6.
    game.scenario_refresh_priority().unwrap();
    let mut ballista_game = game.clone();
    ballista_game
        .step(cast_offer(&ballista_game, ballista).unwrap())
        .unwrap();
    let x_modes: Vec<usize> = ballista_game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::ChooseMode { mode, .. } => Some(*mode),
            _ => None,
        })
        .collect();
    assert_eq!(x_modes, (0..=6).collect::<Vec<_>>());

    // Tap all lands and remove Walking Ballista: Lightning Bolt (non-creature)
    // cannot use Food Chain mana and must prove unpayability without exploring
    // creature exiles.
    game.move_object(ballista, ZoneType::Graveyard);
    for perm in game.iter_battlefield_permanents(PAYER).collect::<Vec<_>>() {
        if game.layer_view(perm).is_land() {
            game.tap_permanent(perm, false, None);
        }
    }
    game.payment_cache.borrow_mut().coupled.states = 0;
    game.scenario_refresh_priority().unwrap();
    assert!(cast_offer(&game, bolt).is_none());
    assert!(
        game.payment_cache.borrow().coupled.states <= 2,
        "non-creature spell should not branch over Food Chain exiles (states={})",
        game.payment_cache.borrow().coupled.states
    );
}

#[test]
fn food_chain_exiling_rule_source_still_restores_suppressed_mana_ability() {
    let mut game = payment_game(
        368,
        [
            ("Food Chain", 2),
            ("Magus of the Moon", 2),
            ("Crystal Vein", 4),
            ("Warping Wail", 4),
            ("Forest", 28),
        ],
    );
    game.keep_opening_hands();
    put(&mut game, "Food Chain");
    put(&mut game, "Magus of the Moon");
    put(&mut game, "Crystal Vein");
    let wail = only_card_in_main(&mut game, PAYER, "Warping Wail");

    // Under Magus of the Moon, Crystal Vein is only a Mountain ({R}) and cannot
    // pay Warping Wail's {1}{C}. Exiling Magus of the Moon to Food Chain restores
    // Crystal Vein's {T}, Sacrifice: Add {C}{C}, making Warping Wail castable.
    game.scenario_refresh_priority().unwrap();
    assert!(
        cast_offer(&game, wail).is_some(),
        "exiling Magus of the Moon to Food Chain must restore Crystal Vein's {{C}}{{C}}"
    );
}

#[test]
fn source_bound_control_effect_marks_source_as_payment_rule_source() {
    use crate::state::effect::Affected;

    let mut game = payment_game(369, [("Forest", 38), ("Gray Ogre", 2)]);
    game.keep_opening_hands();
    let controller_source = put(&mut game, "Gray Ogre");
    let stolen = put(&mut game, "Gray Ogre");
    let source_object = game.permanent_object(controller_source).unwrap();
    let stolen_object = game.permanent_object(stolen).unwrap();
    let view = game.layer_view(controller_source);
    assert!(!game.supplies_payment_rules(source_object, &view));

    game.record_continuous(
        Some(source_object),
        Some(source_object),
        PAYER,
        [Affected::Object(stolen_object)],
        Modification::Control,
        EffectDuration::WhileYouControlSource,
    );
    let view = game.layer_view(controller_source);
    assert!(game.supplies_payment_rules(source_object, &view));
}

#[test]
fn ironworks_choices_preserve_distinct_artifacts_and_required_opal_mana() {
    for (cost, count) in [("2", 4), ("2R", 3)] {
        let mut game = payment_game(
            343,
            [
                ("Krark-Clan Ironworks", 1),
                ("Campus Guide", 2),
                ("Mox Opal", 1),
                ("Forest", 36),
            ],
        );
        let ironworks = put(&mut game, "Krark-Clan Ironworks");
        let first = put(&mut game, "Campus Guide");
        let second = put(&mut game, "Campus Guide");
        game.change_counters(second, CounterKind::Charge, 1)
            .unwrap();
        let opal = put(&mut game, "Mox Opal");
        pay_during_resolution(&mut game, cost, 0);
        game.begin_mana_activation(PAYER, ironworks, 0);
        let expected = [ironworks, first, second, opal]
            .into_iter()
            .take(count)
            .map(|id| Action::SelectCard {
                player: PAYER,
                object: game.permanent_object(id).unwrap(),
            })
            .collect::<Vec<_>>();
        assert_eq!(game.mana_chosen_cost_actions(PAYER, None), expected);
        assert_eq!(
            game.mana_chosen_cost_actions(PAYER, Some(opal)).len(),
            count - 3
        );
    }
}

#[test]
fn spending_the_last_mana_can_remove_the_only_tapped_return() {
    for (pool, legal) in [("G", false), ("GG", true)] {
        let mut game = payment_game(347, [("Gray Ogre", 1), ("Forest", 39)]);
        game.keep_opening_hands();
        let id = put(&mut game, "Gray Ogre");
        let object = game.permanent_object(id).unwrap();
        game.state[object]
            .statics
            .push(StaticAbility::KeywordGrant(StaticKeywordGrant {
                scope: StaticScope::This,
                condition: Some(Condition::UnspentManaAtLeast { count: 1 }),
                keywords: Keywords::of(&[Keyword::Lifelink]),
            }));
        game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
            mana_cost: ManaCost::parse("G"),
            costs: vec![PaymentCost::ReturnToHand(
                crate::state::card::SacrificeCost {
                    predicate: CardPredicate::creature().with(|fields| {
                        fields.tapped = true;
                        fields.keyword = Some(Keyword::Lifelink);
                    }),
                    another: false,
                    count: 1,
                    attached_to_source: false,
                    distinct_names: false,
                },
            )],
            effects: vec![Effect::gain_life(1)].into(),
            ..Default::default()
        }];
        assert!(game.tap_permanent(id, false, None));
        game.tick().unwrap();
        game.state
            .mana_pool_mut(PAYER)
            .add(&Mana::parse(pool), None);
        game.scenario_refresh_priority().unwrap();
        assert_eq!(offer(&game, &activate(id, 0)), legal, "{pool}");
    }
}

#[test]
fn fear_of_abduction_rechecks_the_selected_exile_before_reserving_it() {
    let mut game = payment_game(
        365,
        [
            ("Fear of Abduction", 4),
            ("Gray Ogre", 4),
            ("Hill Giant", 4),
            ("Plains", 28),
        ],
    );
    game.keep_opening_hands();
    let spell = only_card_in_main(&mut game, PAYER, "Fear of Abduction");
    let [ogre, copy, giant] = ["Gray Ogre", "Gray Ogre", "Hill Giant"].map(|name| {
        let id = put(&mut game, name);
        game.live_permanent(id).object
    });
    let scion = game.create_token("token.eldrazi_scion", PAYER).unwrap();
    let foreign = game.create_token("token.soldier", PlayerId(1)).unwrap();
    game.state
        .mana_pool_mut(PAYER)
        .add(&Mana::parse("3WW"), None);
    game.mana_payment[PAYER.0] = ManaPayment::Auto;
    game.scenario_refresh_priority().unwrap();
    game.step(cast_offer(&game, spell).unwrap()).unwrap();

    // CR 601.2g-h. Only the Scion can fund the last mana.
    let select = |object| Action::SelectCard {
        player: PAYER,
        object,
    };
    assert_eq!(
        game.action_space().unwrap().actions,
        [select(ogre), select(giant)]
    );
    assert_eq!(game.action_aliases(), &[(0, copy)]);
    let mut replay = game.fork_unobserved();
    for id in [scion, foreign] {
        assert!(game
            .pay_with_object(PAYER, game.live_permanent(id).object)
            .is_err());
    }
    let mut stale = game.fork_unobserved();
    stale.move_object(giant, ZoneType::Hand);
    assert!(stale.pay_with_object(PAYER, giant).is_err());
    assert_eq!(game.action_aliases(), replay.action_aliases());

    let paid = |game: &mut Game| {
        step_action(game, select(giant)).unwrap();
        let Some(StackObject::Spell(spell)) = game.state.stack_objects.last() else {
            panic!("expected Fear of Abduction on the stack");
        };
        assert!(spell
            .spent
            .contributed(How::Exiled, Toward::LinkedExile)
            .eq([giant]));
        let arrival = game.state.zones.successor(giant).unwrap();
        assert_eq!(game.state.zones.zone_of(arrival), Some(ZoneType::Exile));
        assert!(game.state.permanents[scion].is_none());
        spell.spent.clone()
    };
    assert_eq!(paid(&mut game), paid(&mut replay));
}

#[test]
fn oculus_exile_picks_match_ordered_choices_through_payment() {
    for count in [6, 7] {
        let mut game = payment_game(
            365,
            [
                ("Abhorrent Oculus", 5),
                ("Forest", 5),
                ("Mountain", 5),
                ("Island", 5),
                ("Swamp", 5),
                ("Plains", 5),
                ("Gray Ogre", 5),
                ("Sol Ring", 5),
            ],
        );
        game.keep_opening_hands();
        let spell = only_card_in_main(&mut game, PAYER, "Abhorrent Oculus");
        game.state
            .mana_pool_mut(PAYER)
            .add(&Mana::parse("2U"), None);
        let mut cards = vec![];
        for name in [
            "Mountain",
            "Island",
            "Gray Ogre",
            "Forest",
            "Sol Ring",
            "Plains",
            "Swamp",
        ]
        .into_iter()
        .take(count)
        {
            cards.push(put_in_graveyard(&mut game, name));
            if cards.len() == 5 {
                game.scenario_refresh_priority().unwrap();
                assert!(cast_offer(&game, spell).is_none());
            }
        }
        let other = game
            .state
            .zones
            .zone_objects(ZoneType::Library, PlayerId(1))[0];
        let foreign = game.move_object(other, ZoneType::Graveyard);
        game.scenario_refresh_priority().unwrap();
        game.step(cast_offer(&game, spell).unwrap()).unwrap();
        cards.sort_by_key(|&id| (game.state[id].definition_id, id));
        let mut copies = game.fork_unobserved();
        let mut expected = cards.clone();
        expected.push(put_in_graveyard(&mut copies, "Forest"));
        expected.sort_by_key(|&id| (copies.state[id].definition_id, id));
        assert_eq!(
            copies.graveyard_exile_objects(PAYER, copies.pending_payment(PAYER).unwrap()),
            expected
        );
        let mut short = game.fork_unobserved();
        for &id in &cards[5..] {
            short.move_object(id, ZoneType::Exile);
        }
        assert!(short.pay_with_object(PAYER, cards[0]).is_err());
        assert!(short.pay_with_object(PAYER, cards[5]).is_err());
        assert!(short.pending_payment(PAYER).is_ok());
        // Only an exact clone retains the observation events included in the hash.
        let mut replay = game.clone();
        let mut search = game.fork_unobserved();
        for _ in 0..6 {
            let payment = game.pending_payment(PAYER).unwrap();
            assert_eq!(game.graveyard_exile_objects(PAYER, payment), cards);
            assert!(game.pay_with_object(PAYER, foreign).is_err());
            let object = cards.pop().unwrap();
            let action = Action::SelectCard {
                player: PAYER,
                object,
            };
            step_action(&mut game, action.clone()).unwrap();
            step_action(&mut search, action.clone()).unwrap();
            step_action(&mut replay, action).unwrap();
            assert_eq!(game.pending_receipt(), search.pending_receipt());
            assert_eq!(
                game.state.deterministic_hash(),
                replay.state.deterministic_hash()
            );
            if cards.len() > count - 6 {
                assert!(game.pay_with_object(PAYER, object).is_err());
            }
        }
        assert_eq!(game.state.zones.size(ZoneType::Exile, PAYER), 6);
    }
}

#[test]
fn filtered_exile_can_use_a_chosen_discard_or_sacrifice() {
    let mut game = payment_game(365, [("Forest", 20), ("Gray Ogre", 20)]);
    game.keep_opening_hands();
    let discard = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    let permanent = put(&mut game, "Gray Ogre");
    let sacrifice = game.permanent_object(permanent).unwrap();
    let land = put_in_graveyard(&mut game, "Forest");
    let creature = put_in_graveyard(&mut game, "Gray Ogre");
    let source = put(&mut game, "Gray Ogre");
    let card = game.permanent_object(source).unwrap();
    game.state[card].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::ExileFromGraveyard {
            predicate: CardPredicate::creature(),
            count: 2,
        }],
        ..Default::default()
    }];
    super::announce_activation(&mut game, PAYER, source);
    let Some(super::PendingChoice::Pay { payment, .. }) = &mut game.pending_choice else {
        unreachable!()
    };
    // Advance past the zero-mana component to the graveyard choice.
    assert!(matches!(payment.owed.remove(0), CostComponent::Mana { .. }));
    payment
        .receipt
        .contribute(discard, How::Discarded, Toward::Printed);
    payment
        .receipt
        .contribute(sacrifice, How::Sacrificed, Toward::Printed);
    assert_eq!(
        game.graveyard_exile_objects(PAYER, game.pending_payment(PAYER).unwrap())
            .len(),
        3
    );
    assert!(game.pay_with_object(PAYER, land).is_err());
    for object in [discard, sacrifice] {
        let mut branch = game.fork_unobserved();
        branch.pay_with_object(PAYER, object).unwrap();
    }
    game.pay_with_object(PAYER, creature).unwrap();
    let mut arrivals = [discard, sacrifice];
    arrivals.sort_by_key(|&id| (game.state[id].definition_id, id));
    assert_eq!(
        game.graveyard_exile_objects(PAYER, game.pending_payment(PAYER).unwrap()),
        arrivals
    );
    assert!(game.pay_with_object(PAYER, creature).is_err());
}

#[track_caller]
fn compare_color_offers(
    game: &mut Game,
    target: PermanentId,
    spell: ObjectId,
    payable: bool,
    case: impl std::fmt::Debug,
) -> Game {
    // An inert subtype change forces exact search without reading the
    // hand, so the search counters stay on the game being inspected.
    let mut exact = game.clone();
    exact.apply_continuous(
        None,
        PAYER,
        [exact.affected_permanent(target).unwrap()],
        Modification::AddSubtypes(vec![]),
        EffectDuration::Indefinite,
    );
    let before = game.payment_cache.borrow().coupled.states;
    game.scenario_refresh_priority().unwrap();
    exact.scenario_refresh_priority().unwrap();
    assert_eq!(game.action_space(), exact.action_space(), "{case:?}");
    assert_eq!(cast_offer(game, spell).is_some(), payable, "{case:?}");
    if !payable {
        assert!(exact.payment_cache.borrow().coupled.states > 0, "{case:?}");
        assert_eq!(
            game.payment_cache.borrow().coupled.states,
            before,
            "{case:?}"
        );
    }
    exact
}

#[test]
fn coupled_delve_colors() {
    for mode in [ManaPayment::Auto, ManaPayment::Manual] {
        for (name, treasure) in [("Ovika, Enigma Goliath", true), ("Arcane Epiphany", false)] {
            let mut game = payment_game(
                7,
                [
                    ("Forest", 32),
                    ("Island", 4),
                    ("Teval, Arbiter of Virtue", 1),
                    ("Air Nomad Legacy", 1),
                    ("Ozai, the Phoenix King", 1),
                    (name, 1),
                ],
            );
            game.keep_opening_hands();
            game.mana_payment[0] = mode;
            let spell = only_card_in_main(&mut game, PAYER, name);
            let teval = put(&mut game, "Teval, Arbiter of Virtue");
            put(&mut game, "Air Nomad Legacy");
            put(&mut game, "Ozai, the Phoenix King");
            for _ in 0..5 {
                put_in_graveyard(&mut game, "Forest");
            }
            for _ in 0..2 {
                put(&mut game, "Forest");
            }
            if treasure {
                game.create_token("token.treasure", PAYER).unwrap();
            } else {
                put(&mut game, "Island");
            }
            use crate::state::mana::ManaRestriction;
            for (blue, legal) in [
                (Mana::parse("U"), true),
                (
                    Mana::restricted_to(ManaRestriction::CannotPayGeneric, Mana::parse("U").mana),
                    true,
                ),
                (
                    Mana::restricted_to(
                        ManaRestriction::ExceptSpellsFromHand,
                        Mana::parse("U").mana,
                    ),
                    false,
                ),
            ] {
                let mut floating = game.clone();
                floating.state.mana_pool_mut(PAYER).add(&blue, None);
                floating.scenario_refresh_priority().unwrap();
                assert_eq!(
                    cast_offer(&floating, spell).is_some(),
                    legal,
                    "{name} {blue:?}"
                );
            }
            for payable in [false, true] {
                if payable {
                    put(&mut game, "Island");
                }
                let mut exact =
                    compare_color_offers(&mut game, teval, spell, payable, (name, mode));
                if !payable {
                    continue;
                }
                let mut replay = game.clone();
                let mut index = cast_offer(&game, spell).unwrap();
                for _ in 0..24 {
                    let action = game.action_space().unwrap().actions[index].clone();
                    step_action(&mut game, action.clone()).unwrap();
                    step_action(&mut exact, action.clone()).unwrap();
                    step_action(&mut replay, action).unwrap();
                    assert_eq!(game.action_space(), exact.action_space());
                    assert_eq!(
                        game.state.deterministic_hash(),
                        replay.state.deterministic_hash()
                    );
                    if game.paying().is_none() && !game.state.stack_objects.is_empty() {
                        break;
                    }
                    index = 0;
                }
                assert!(game.paying().is_none());
                assert!(matches!(
                    game.state.stack_objects.first(),
                    Some(StackObject::Spell(_))
                ));
            }
        }
    }
}

#[test]
fn coupled_delve_colors_can_open_after_a_tap() {
    for cost in ["1GG", "1U", "1UU"] {
        let mut game = payment_game(369, [("Forest", 35), ("Island", 3), ("Gray Ogre", 2)]);
        game.keep_opening_hands();
        let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
        put_in_graveyard(&mut game, "Forest");
        put(&mut game, "Forest");
        let ogre = put(&mut game, "Gray Ogre");
        let object = game.live_permanent(ogre).object;
        let condition = Condition::UnspentManaAtLeast { count: 1 };
        match cost {
            "1UU" => {
                put(&mut game, "Island");
                game.state[object]
                    .replacement_effects
                    .push(ReplacementEffect::ActiveIf {
                        active_if: condition,
                        effect: Box::new(ReplacementEffect::MultiplyTappedMana {
                            who: Actor::You,
                            predicate: CardPredicate::default(),
                            multiplier: 2,
                        }),
                    });
            }
            "1U" => {
                game.state[object]
                    .activated_abilities
                    .push(ActivatedAbilityDefinition {
                        costs: vec![PaymentCost::source(How::Tapped)],
                        effects: vec![Effect::AddManaPerColor {
                            predicate: Box::default(),
                            of: None,
                        }]
                        .into(),
                        ..Default::default()
                    });
                game.state[object].statics.push(StaticAbility::continuous(
                    StaticScope::This,
                    Some(condition),
                    vec![Modification::SetColors([Color::Blue].into())],
                ));
            }
            _ => game.state[object].statics.push(StaticAbility::continuous(
                StaticScope::This,
                Some(condition),
                vec![grant_double_green_tap()],
            )),
        }
        assert!(
            delve_payable(&game, spell, &ManaCost::parse(cost), false),
            "{cost}"
        );
        assert!(game.payment_cache.borrow().coupled.states > 0);
    }
}

#[test]
fn coupled_fixed_colors_match_exact_search() {
    use crate::state::player::PlayerConfig;
    let spell_name = "Ovika, Enigma Goliath";
    for (land, opponent, delve) in [
        ("Overgrown Tomb", "Forest", true),
        ("Golgari Guildgate", "Forest", true),
        ("Forest", "Golgari Guildgate", true),
        ("Ancient Tomb", "Forest", true),
        ("Mana Confluence", "Forest", true),
        ("Grove of the Burnwillows", "Forest", true),
        ("Cavern of Souls", "Forest", true),
        ("Forest", "Ancient Tomb", true),
        ("Forest", "Forest", false),
    ] {
        let mut game = Game::new(
            vec![
                PlayerConfig::new(
                    "payer",
                    [
                        ("Plains".into(), 36),
                        (land.into(), 1),
                        ("Teval, Arbiter of Virtue".into(), 1),
                        ("Air Nomad Legacy".into(), 1),
                        ("Ozai, the Phoenix King".into(), 1),
                        (spell_name.into(), 1),
                    ]
                    .into(),
                ),
                PlayerConfig::new("opponent", [(opponent.into(), 40)].into()),
            ],
            7,
            false,
        );
        game.keep_opening_hands();
        let spell = only_card_in_main(&mut game, PAYER, spell_name);
        if delve {
            put(&mut game, "Teval, Arbiter of Virtue");
            put_in_graveyard(&mut game, "Plains");
        }
        put(&mut game, "Air Nomad Legacy");
        let ozai = put(&mut game, "Ozai, the Phoenix King");
        put(&mut game, land);
        game.scenario_force_battlefield(PlayerId(1), opponent, true)
            .unwrap();
        // A single flexible land can cover at most one of Ovika's two colors.
        let flexible = matches!(
            land,
            "Mana Confluence" | "Grove of the Burnwillows" | "Cavern of Souls"
        );
        if !flexible {
            game.create_token("token.treasure", PAYER).unwrap();
        }
        game.state
            .mana_pool_mut(PAYER)
            .add(&Mana::parse("CCCCC"), None);
        game.apply_continuous(
            None,
            PAYER,
            [game.affected_permanent(ozai).unwrap()],
            Modification::pump(1, 1),
            EffectDuration::Indefinite,
        );
        for payable in [false, true] {
            if payable {
                if flexible {
                    game.create_token("token.treasure", PAYER).unwrap();
                }
                game.state.mana_pool_mut(PAYER).add(&Mana::parse("U"), None);
            }
            compare_color_offers(&mut game, ozai, spell, payable, (land, opponent, delve));
        }
    }
}

fn locked_blue_board() -> (Game, ObjectId, ObjectId) {
    let mut game = payment_game(
        7,
        [
            ("Snapcaster Mage", 1),
            ("Air Nomad Legacy", 1),
            ("Ozai, the Phoenix King", 1),
            ("Crystal Vein", 1),
            ("Island", 36),
        ],
    );
    game.keep_opening_hands();
    let spell = only_card_in_main(&mut game, PAYER, "Snapcaster Mage");
    put(&mut game, "Air Nomad Legacy");
    put(&mut game, "Ozai, the Phoenix King");
    let vein = put(&mut game, "Crystal Vein");
    let source = game.permanent_object(vein).unwrap();
    (game, spell, source)
}

#[test]
fn coupled_colors_include_an_island_returned_by_sacrifice() {
    use crate::flow::trigger::ExileLink;
    use crate::state::ability::AbilitySet;

    let (mut game, spell, source) = locked_blue_board();
    let island = put_in_graveyard(&mut game, "Island");
    let exiled_object = game.move_object(island, ZoneType::Exile);
    let ability_set = AbilitySet::Printed(game.state[source].definition_id);
    game.state.exile_links.push(ExileLink {
        source,
        ability_set,
        exiled_object,
        turn: 1,
        returns: crate::flow::trigger::ExileReturn::UntilSourceLeaves {
            to: ZoneType::Battlefield,
        },
    });
    game.scenario_refresh_priority().unwrap();
    assert!(cast_offer(&game, spell).is_some());
}

#[test]
fn coupled_colors_include_an_island_unlocked_by_mana_or_departure() {
    use crate::state::card::StaticRestriction;

    for unless in [None, Some(Condition::UnspentManaAtLeast { count: 1 })] {
        let (mut game, spell, vein) = locked_blue_board();
        let island = put(&mut game, "Island");
        // Keep the conditional restriction in play even after a sacrifice.
        let source = if unless.is_some() {
            game.permanent_object(island).unwrap()
        } else {
            vein
        };
        game.state[source]
            .statics
            .push(StaticAbility::Restriction(StaticRestriction {
                any_zone: false,
                scope: StaticScope::Matching {
                    another: false,
                    whose: Default::default(),
                    predicate: Box::new(CardPredicate::subtype("Island")),
                },
                kind: Restriction::CantActivateAbilities,
                unless,
            }));
        game.scenario_refresh_priority().unwrap();
        assert!(cast_offer(&game, spell).is_some());
    }
}

#[test]
fn coupled_colors_include_treasure_after_a_sacrifice_lock_leaves() {
    for continuous in [false, true] {
        let (mut game, spell, source) = locked_blue_board();
        let treasure = game.create_token("token.treasure", PAYER).unwrap();
        let kind = Restriction::CantBeSacrificed;
        if continuous {
            game.apply_continuous(
                Some(source),
                PAYER,
                [game.affected_permanent(treasure).unwrap()],
                Modification::Restriction(kind),
                EffectDuration::WhileSourceOnBattlefield,
            );
        } else {
            game.state[source].statics.push(StaticAbility::restriction(
                StaticScope::Matching {
                    another: false,
                    whose: Default::default(),
                    predicate: Box::new(CardPredicate::subtype("Treasure")),
                },
                kind,
            ));
        }
        game.scenario_refresh_priority().unwrap();
        assert!(cast_offer(&game, spell).is_some());
    }
}

#[test]
fn priority_only_mana_never_funds_another_activation_or_resolution() {
    let mut game = payment_game(363, [("Forest", 36), ("Gray Ogre", 4)]);
    game.keep_opening_hands();
    let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    let source = put(&mut game, "Gray Ogre");
    let object = game.live_permanent(source).object;
    let ability = ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Tapped)],
        restrictions: ActivationRestrictions::instant(),
        effects: vec![Effect::add_mana(Mana::parse("RRR"))].into(),
        ..Default::default()
    };
    game.state[object].activated_abilities = vec![
        ability.clone(),
        ActivatedAbilityDefinition {
            restrictions: ActivationRestrictions::sorcery(),
            ..ability.clone()
        },
        ActivatedAbilityDefinition {
            mana_cost: ManaCost::parse("R"),
            ..ability
        },
    ];
    for mode in [ManaFloats::Off, ManaFloats::Usable, ManaFloats::All] {
        game.mana_floats[0] = mode;
        game.scenario_refresh_priority().unwrap();
        assert!(cast_offer(&game, spell).is_none());
        assert!(!offer(&game, &activate(source, 2)));
        assert!(!game.can_pay_mana_cost(PAYER, &ManaCost::parse("R")));
        for index in 0..2 {
            let mut fork = game.clone();
            activate_for(&mut fork, source, index, "RRR");
            assert!(cast_offer(&fork, spell).is_some());
        }
    }
    game.push_spell_to_stack(
        game.latest_appearance(spell).unwrap(),
        PAYER,
        Default::default(),
        &Default::default(),
    )
    .unwrap();
    game.state.turn.active_player = PlayerId(1);
    game.scenario_refresh_priority().unwrap();
    assert!(!offer(&game, &activate(source, 1)));
    let mut response = game.clone();
    activate_for(&mut response, source, 0, "RRR");
    assert_eq!(response.state.stack_objects.len(), 1);
    assert_eq!(response.pooled_mana(PAYER), Mana::parse("RRR"));

    let forest = put(&mut game, "Forest");
    put(&mut game, "Forest");
    game.mana_payment[0] = ManaPayment::Manual;
    pay_during_resolution(&mut game, "1", 0);
    assert!(offer(&game, &tap(forest)));
    for index in 0..2 {
        assert!(!offer(&game, &activate(source, index)));
        assert!(game.execute_action(&activate(source, index)).is_err());
    }
    step_action(&mut game, tap(forest)).unwrap();
}

#[test]
fn priority_only_mana_pays_costs_before_color_and_stacks_discard_trigger_afterward() {
    let mut game = payment_game(
        363,
        [
            ("Forest", 35),
            ("Gray Ogre", 3),
            ("Ivora, Insatiable Heir", 2),
        ],
    );
    game.keep_opening_hands();
    only_card_in_main(&mut game, PAYER, "Gray Ogre");
    put(&mut game, "Ivora, Insatiable Heir");
    let source = put(&mut game, "Gray Ogre");
    let object = game.live_permanent(source).object;
    game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
        mana_cost: ManaCost::parse("1"),
        costs: vec![
            PaymentCost::Life(2),
            PaymentCost::DiscardHand,
            PaymentCost::source(How::Sacrificed),
        ],
        restrictions: ActivationRestrictions::instant(),
        effects: vec![Effect::AddOneColorManaValue {
            expiry: Default::default(),
            spend_effect: None,
            amount: EffectValue::Fixed(3),
            chosen_color: false,
            restriction: None,
        }]
        .into(),
        ..Default::default()
    }];
    game.mana_floats[0] = ManaFloats::Off;
    game.scenario_refresh_priority().unwrap();
    assert!(!offer(&game, &activate(source, 0)));
    put(&mut game, "Forest");
    game.scenario_refresh_priority().unwrap();
    step_action(&mut game, activate(source, 0)).unwrap();
    assert_eq!(game.state.players[0].life, 18);
    assert!(game
        .state
        .zones
        .zone_objects(ZoneType::Hand, PAYER)
        .is_empty());
    assert_eq!(
        game.state
            .zones
            .zone_objects(ZoneType::Graveyard, PAYER)
            .len(),
        2
    );
    assert!(game.state.stack_objects.is_empty());
    choose_mana(&mut game, "UUU");
    assert_eq!(game.pooled_mana(PAYER), Mana::parse("UUU"));
    assert_eq!(game.state.stack_objects.len(), 1);
}

#[test]
fn phyrexian_revoker_excludes_named_fixed_taps_until_it_leaves() {
    use crate::state::permanent::ValueChoice;
    for mode in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut game = payment_game(
            363,
            [("Forest", 38), ("Sol Ring", 1), ("Phyrexian Revoker", 1)],
        );
        game.keep_opening_hands();
        game.mana_payment[PAYER.0] = mode;
        let ring = put(&mut game, "Sol Ring");
        put(&mut game, "Forest");
        let revoker = put(&mut game, "Phyrexian Revoker");
        let cost = ManaCost::parse("{3}");
        assert!(game.can_pay_mana_cost(PAYER, &cost));
        game.state.permanents[revoker].as_mut().unwrap().chosen =
            Some(ValueChoice::CardName("Sol Ring".into()).into());
        assert_eq!(game.producible_mana(PAYER), Mana::parse("G"));
        assert!(!game.can_pay_mana_cost(PAYER, &cost));
        assert!(game.tap_for_mana_action(PAYER, ring).is_err());
        assert!(!game.live_permanent(ring).tapped);
        let object = game.live_permanent(ring).object;
        assert!(game.activations_prohibited(ring));
        game.state[object]
            .turn_face_down(crate::state::card::PrintedCharacteristics::face_down().clone());
        assert!(!game.activations_prohibited(ring));
        assert!(game.state[object].turn_face_up());
        assert!(game.activations_prohibited(ring));
        game.move_object(game.live_permanent(revoker).object, ZoneType::Graveyard);
        assert_eq!(game.producible_mana(PAYER), Mana::parse("GCC"));
        assert!(game.can_pay_mana_cost(PAYER, &cost));
    }
}

#[test]
fn phyrexian_revoker_sacrifice_unlocks_mana_during_payment() {
    use crate::state::permanent::ValueChoice;
    let mut game = payment_game(
        363,
        [("Forest", 38), ("Sol Ring", 1), ("Phyrexian Revoker", 1)],
    );
    game.keep_opening_hands();
    only_card_in_main(&mut game, PAYER, "Forest");
    let ring = sacrifice_for_two(&mut game, "Sol Ring", "0");
    let revoker = sacrifice_for_two(&mut game, "Phyrexian Revoker", "0");
    game.state.permanents[revoker].as_mut().unwrap().chosen =
        Some(ValueChoice::CardName("Sol Ring".into()).into());
    assert!(game.activate_ability_action(PAYER, ring, 0).is_err());
    assert!(game.can_pay_with_mana_abilities(PAYER, &ManaCost::parse("4"), None));
    game.activate_ability_action(PAYER, revoker, 0).unwrap();
    game.activate_ability_action(PAYER, ring, 0).unwrap();
}

fn bind_mine_effect(game: &mut Game, mine: PermanentId, land: PermanentId) {
    // A source-bound effect keeps the Mine in coupled search, while
    // the P/T change leaves the net output of each tap fixed.
    let source = game.permanent_object(mine);
    game.record_continuous(
        source,
        source,
        PAYER,
        [game.affected_permanent(land).unwrap()],
        Modification::pump(1, 1),
        EffectDuration::WhileYouControlSource,
    );
    assert!(PaymentModel::current(&game, PAYER, None).coupled.is_some());
}

#[test]
fn coupled_filter_counts_one_net_mana_per_tap_in_the_x_menu() {
    let spell = "Mimeoplasm, Revered One";
    let mut game = payment_game(
        367,
        [
            ("Forest", 35),
            ("Island", 1),
            ("Sunken Ruins", 1),
            ("Gemstone Mine", 1),
            ("Heartbeat of Spring", 1),
            (spell, 1),
        ],
    );
    game.keep_opening_hands();
    game.mana_payment[0] = ManaPayment::Manual;
    let spell = only_card_in_main(&mut game, PAYER, spell);
    let forest = put(&mut game, "Forest");
    put(&mut game, "Island");
    put(&mut game, "Sunken Ruins");
    let mine = put(&mut game, "Gemstone Mine");
    game.state.change_counters(mine, CounterKind::Mining, 1);

    let mut exact = compare_color_offers(&mut game, forest, spell, true, "filter");
    bind_mine_effect(&mut exact, mine, forest);
    let cast = |g: &mut Game| {
        let before = g.payment_cache.borrow().coupled.states;
        g.step(cast_offer(g, spell).unwrap()).unwrap();
        g.payment_cache.borrow().coupled.states - before
    };
    assert_eq!(cast(&mut game), 0);
    assert!(cast(&mut exact) > 0);
    assert_eq!(game.action_space(), exact.action_space());
    let modes = |g: &Game| {
        g.action_space()
            .unwrap()
            .actions
            .iter()
            .filter_map(|action| match action {
                Action::ChooseMode { mode, .. } => Some(*mode),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(modes(&game), [0, 1]);
    let mut bonus = game.clone();
    for g in [&mut game, &mut exact] {
        let last = g
            .action_space()
            .unwrap()
            .actions
            .iter()
            .position(|a| matches!(a, Action::ChooseMode { mode: 1, .. }))
            .unwrap();
        g.step(last).unwrap();
    }
    assert_eq!(game.action_space(), exact.action_space());

    put(&mut bonus, "Heartbeat of Spring");
    // A triggered mana ability makes the first excluded X affordable.
    let Some(super::PendingChoice::AnnounceX { object, cast, .. }) = &bonus.pending_choice else {
        panic!("expected the X menu");
    };
    assert_eq!(
        bonus
            .legal_x_values(
                PAYER,
                *object,
                cast,
                crate::flow::play::XAnnouncements::Scan(2..=2)
            )
            .next(),
        Some(2)
    );
}

fn filter_with_bound_effect() -> (Game, PermanentId, ObjectId) {
    let mut game = payment_game(
        368,
        [
            ("Forest", 35),
            ("Island", 1),
            ("Sunken Ruins", 1),
            ("Gemstone Mine", 1),
            ("Steel Hellkite", 2),
        ],
    );
    game.keep_opening_hands();
    game.mana_payment[0] = ManaPayment::Manual;
    let spell = only_card_in_main(&mut game, PAYER, "Steel Hellkite");
    let island = put(&mut game, "Island");
    put(&mut game, "Sunken Ruins");
    let mine = put(&mut game, "Gemstone Mine");
    game.state.change_counters(mine, CounterKind::Mining, 1);
    bind_mine_effect(&mut game, mine, island);
    (game, island, spell)
}

#[test]
fn coupled_filter_rejects_unaffordable_generic_spell_at_priority() {
    let (mut game, island, spell) = filter_with_bound_effect();
    assert!(game.pending_choice.is_none());
    compare_color_offers(&mut game, island, spell, false, "six generic");
}

#[test]
fn coupled_filter_bounds_activation_x_like_exhaustive_search() {
    let (mut game, island, _) = filter_with_bound_effect();
    let dragon = put(&mut game, "Steel Hellkite");
    let mut exact = game.clone();
    exact.apply_continuous(
        None,
        PAYER,
        [exact.affected_permanent(island).unwrap()],
        Modification::AddTypes(vec![]),
        EffectDuration::Indefinite,
    );
    let activate = |g: &mut Game| {
        g.scenario_refresh_priority().unwrap();
        let before = g.payment_cache.borrow().coupled.states;
        step_action(g, activate(dragon, 1)).unwrap();
        assert!(matches!(
            g.pending_choice,
            Some(super::PendingChoice::ActivationX { .. })
        ));
        g.payment_cache.borrow().coupled.states - before
    };
    assert!(activate(&mut game) < activate(&mut exact));
    assert_eq!(game.action_space(), exact.action_space());
    assert_eq!(game.action_space().unwrap().actions.len(), 4);
}

#[test]
fn jeweled_amulet_reserves_charges_and_couples_with_counter_rules() {
    use crate::flow::mana::SourceReservation;
    use crate::state::mana::ManaTypeSet;

    let mut game = payment_game(
        369,
        [
            ("Forest", 37),
            ("Jeweled Amulet", 1),
            ("Lotus Petal", 1),
            ("Doubling Season", 1),
        ],
    );
    game.keep_opening_hands();
    let amulet = put(&mut game, "Jeweled Amulet");
    game.state.permanents[amulet]
        .as_mut()
        .unwrap()
        .noted_mana_types = ManaTypeSet::of(Color::Blue);
    game.state.change_counters(amulet, CounterKind::Charge, 1);
    let mut replacements = game.clone();
    put(&mut replacements, "Doubling Season");
    assert!(PaymentModel::current(&replacements, PAYER, None)
        .coupled
        .is_some());

    let mut reader = game.clone();
    let forest = put(&mut reader, "Forest");
    let object = reader.permanent_object(forest).unwrap();
    reader.state[object].statics.push(
        CostModification::reduce_with_floor(
            CostSubject::activated(
                CardPredicate::default()
                    .with(|fields| fields.with_counter = Some(CounterKind::Charge)),
            ),
            1,
            1,
        )
        .into(),
    );
    assert!(PaymentModel::current(&reader, PAYER, None)
        .coupled
        .is_some());

    put(&mut game, "Lotus Petal");
    assert!(PaymentModel::current(&game, PAYER, None).coupled.is_none());
    game.state.change_counters(amulet, CounterKind::Charge, 1);
    let mut model = PaymentModel::current(&game, PAYER, None);
    assert!(model.coupled.is_none());
    model.reserve(SourceReservation::owed(amulet, false, true));
    model.reserve(SourceReservation::Counters {
        permanent: amulet,
        kind: CounterKind::Charge,
        amount: 1,
    });
    assert!(model
        .sources
        .iter()
        .any(|s| s.permanent == amulet && !s.abilities.is_empty()));
}

#[test]
fn coupled_filter_reserves_the_mine_only_on_its_last_counter() {
    let mut game = payment_game(
        369,
        [("Forest", 38), ("Gemstone Mine", 1), ("Doubling Season", 1)],
    );
    game.keep_opening_hands();
    let mine = put(&mut game, "Gemstone Mine");
    for last in [true, false] {
        game.state.change_counters(mine, CounterKind::Mining, 1);
        let mut model = PaymentModel::current(&game, PAYER, None);
        assert!(model.coupled.is_none());
        model.reserve(crate::flow::mana::SourceReservation::owed(
            mine, false, true,
        ));
        assert_eq!(
            model
                .sources
                .iter()
                .any(|s| s.permanent == mine && !s.abilities.is_empty()),
            !last
        );
    }
    put(&mut game, "Doubling Season");
    assert!(PaymentModel::current(&game, PAYER, None).coupled.is_some());
}

#[test]
fn coupled_filter_allows_life_to_cover_a_missing_pip() {
    use crate::flow::mana::Obligation;
    use crate::state::effect::Affected;

    let mut game = payment_game(370, [("Forest", 39), ("Gemstone Mine", 1)]);
    game.keep_opening_hands();
    let mine = put(&mut game, "Gemstone Mine");
    game.state.change_counters(mine, CounterKind::Mining, 1);
    game.apply_continuous(
        None,
        PAYER,
        [Affected::Player(PAYER)],
        Modification::PayLifeForMana(Color::Black),
        EffectDuration::EndOfTurn,
    );
    let model = PaymentModel::current(&game, PAYER, None);
    assert!(model.coupled.is_none());
    assert!(model
        .problem(&Mana::default(), &[Obligation::mana(ManaCost::parse("1B"))])
        .is_feasible());
}

#[test]
fn coupled_filter_mine_reservations_change_the_last_usable_counter() {
    use crate::flow::mana::{Obligation, SourceReservation};

    let mut game = payment_game(371, [("Forest", 39), ("Gemstone Mine", 1)]);
    game.keep_opening_hands();
    let mine = put(&mut game, "Gemstone Mine");
    let owed = Some(SourceReservation::owed(mine, false, true));
    let counter = Some(SourceReservation::Counters {
        permanent: mine,
        kind: CounterKind::Mining,
        amount: 1,
    });
    for available in 1..=3 {
        game.state.change_counters(mine, CounterKind::Mining, 1);
        let model = PaymentModel::current(&game, PAYER, None);
        assert!(model.coupled.is_none());
        let payable = |reservations| {
            model
                .problem(&Mana::default(), &[Obligation::mana(ManaCost::parse("1"))])
                .reserving(reservations, None)
                .is_feasible()
        };
        assert_eq!(payable([owed, None]), available > 1);
        assert_eq!(payable([counter, owed]), available > 2);
        assert_eq!(payable([owed, counter]), available > 2);
    }
}

#[test]
fn coupled_filter_reserved_mine_keeps_its_swamp_tap() {
    use crate::flow::mana::{Obligation, SourceReservation};

    let mut game = payment_game(
        372,
        [
            ("Forest", 38),
            ("Gemstone Mine", 1),
            ("Urborg, Tomb of Yawgmoth", 1),
        ],
    );
    game.keep_opening_hands();
    let mine = put(&mut game, "Gemstone Mine");
    game.state.change_counters(mine, CounterKind::Mining, 1);
    let urborg = put(&mut game, "Urborg, Tomb of Yawgmoth");
    assert!(game.tap_permanent(urborg, false, None));
    let reservations = [Some(SourceReservation::owed(mine, false, true)), None];
    let model = PaymentModel::current(&game, PAYER, None);
    assert!(model.coupled.is_none());
    let payable = |cost| {
        model
            .problem(&Mana::default(), &[Obligation::mana(ManaCost::parse(cost))])
            .reserving(reservations, None)
            .is_feasible()
    };
    assert!(payable("B"));
    assert!(!payable("G"));

    let forest = put(&mut game, "Forest");
    let model = PaymentModel::current(&game, PAYER, None);
    let index = model
        .sources
        .iter()
        .position(|s| s.permanent == forest)
        .unwrap();
    let pool = Mana::default();
    let cost = [Obligation::mana(ManaCost::parse("1R"))];
    let query = model.problem(&pool, &cost);
    assert!(query.activation_is_legal(index, 0));
    assert!(!query
        .reserving(reservations, None)
        .activation_is_legal(index, 0));
}

#[test]
fn grand_abolisher_marks_the_layer_board_as_writing_non_pt() {
    let mut game = payment_game(367, [("Forest", 30), ("Grand Abolisher", 4)]);
    game.keep_opening_hands();
    assert!(!game
        .with_layer_board(|board| board.arithmetic)
        .flags
        .has(PaymentMask::WRITES_NON_PT));
    put(&mut game, "Grand Abolisher");
    assert!(game
        .with_layer_board(|board| board.arithmetic)
        .flags
        .has(PaymentMask::WRITES_NON_PT));
}

#[test]
fn repeated_sacrifices_still_require_forage_and_distinct_departures() {
    let mut game = payment_game(372, [("Forest", 36), ("Gray Ogre", 4)]);
    game.keep_opening_hands();
    let first = put(&mut game, "Gray Ogre");
    let source = game.permanent_object(first).unwrap();
    let sacrifice = CostComponent::Sacrifice(
        crate::state::card::SacrificeCost {
            predicate: CardPredicate::creature(),
            count: 1,
            another: false,
            attached_to_source: false,
            distinct_names: false,
        },
        Toward::Printed,
    );
    let mut costs = vec![
        CostComponent::Forage { exiled: 0 },
        sacrifice.clone(),
        sacrifice,
    ];
    put(&mut game, "Gray Ogre");
    for _ in 0..2 {
        put_in_graveyard(&mut game, "Forest");
    }
    assert!(!game.nonmana_parts_payable(PAYER, source, &costs, None));
    put_in_graveyard(&mut game, "Forest");
    assert!(game.nonmana_parts_payable(PAYER, source, &costs, None));
    costs.push(costs[1].clone());
    assert!(!game.nonmana_parts_payable(PAYER, source, &costs, None));
    costs[3] = CostComponent::Source(How::Sacrificed);
    assert!(!game.nonmana_parts_payable(PAYER, source, &costs, None));
    put(&mut game, "Gray Ogre");
    assert!(game.nonmana_parts_payable(PAYER, source, &costs, None));
}

#[test]
fn forage_availability_tracks_reserved_food_and_partial_exile() {
    use crate::state::payment::PaymentReceipt;

    let mut game = payment_game(373, [("Forest", 39), ("Gingerbrute", 1)]);
    game.keep_opening_hands();
    let food = put(&mut game, "Gingerbrute");
    let food = game.permanent_object(food).unwrap();
    let first = put_in_graveyard(&mut game, "Forest");
    put_in_graveyard(&mut game, "Forest");
    let frame = Frame::new(PAYER, Vec::new());
    let payable = |game: &Game, exiled, receipt: &PaymentReceipt| {
        game.can_pay_component(
            PAYER,
            None,
            &frame,
            &CostComponent::Forage { exiled },
            receipt,
        )
    };
    let mut spent = PaymentReceipt::default();
    assert!(payable(&game, 0, &spent));
    spent.contribute(food, How::Sacrificed, Toward::Printed);
    assert!(!payable(&game, 0, &spent));
    let mut partial = PaymentReceipt::default();
    partial.contribute(first, How::Exiled, Toward::Forage);
    assert!(!payable(&game, 1, &partial));
    put_in_graveyard(&mut game, "Forest");
    assert!(payable(&game, 1, &partial));
    assert!(payable(&game, 0, &spent));
}

#[test]
fn roxanne_keeps_token_payment_order_across_a_treasure_sacrifice() {
    let mut game = payment_game(
        47,
        [
            ("Roxanne, Starfall Savant", 1),
            ("Gray Ogre", 1),
            ("Forest", 38),
        ],
    );
    game.keep_opening_hands();
    game.mana_payment[0] = ManaPayment::Manual;
    let roxanne = put(&mut game, "Roxanne, Starfall Savant");
    let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    let tokens = ["token.meteorite", "token.treasure"]
        .repeat(3)
        .into_iter()
        .map(|key| game.create_token(key, PAYER).unwrap())
        .collect::<Vec<_>>();
    // Start after entry triggers, with only the middle Meteorite named by an effect.
    game.state.pending_events_mut().clear();
    game.apply_continuous(
        Some(game.live_permanent(roxanne).object),
        PAYER,
        [game.affected_permanent(tokens[2]).unwrap()],
        Modification::Restriction(Restriction::CantBeSacrificed),
        EffectDuration::WhileSourceOnBattlefield,
    );
    game.scenario_refresh_priority().unwrap();
    assert!(game.interchangeable_permanents(tokens[1], tokens[5]));
    assert!(!game.interchangeable_permanents(tokens[0], tokens[2]));
    game.step(cast_offer(&game, spell).unwrap()).unwrap();

    let activations = |game: &Game| {
        let (_, payment, _) = game.paying().unwrap();
        game.compute_announced_mana_actions(PAYER, payment, None)
            .into_iter()
            .filter_map(|action| match action {
                Action::ActivateAbility { permanent, .. } => Some(permanent),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(activations(&game), tokens);
    step_action(&mut game, activate(tokens[1], 0)).unwrap();
    choose_mana(&mut game, "R");
    assert!(game.permanent_object(tokens[1]).is_none());
    assert_eq!(
        activations(&game),
        [tokens[0], tokens[2], tokens[3], tokens[4], tokens[5]]
    );
    step_action(&mut game, activate(tokens[0], 0)).unwrap();
    choose_mana(&mut game, "R");
    finish_payment(&mut game);
    assert_eq!(game.state.stack_objects.len(), 1);
}

fn evidence_board(
    values: &[u8],
    thresholds: &[u16],
) -> (Game, ObjectId, Vec<PermanentId>, Vec<ObjectId>) {
    let mut game = payment_game(365, [("Forest", 28), ("Gray Ogre", 10), ("Molt Tender", 2)]);
    game.keep_opening_hands();
    game.mana_floats[0] = ManaFloats::All;
    game.mana_payment[0] = ManaPayment::Manual;
    let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    game.state[spell].mana_cost = Some(ManaCost::parse("GG"));
    let sources = thresholds
        .iter()
        .map(|&min| {
            let source = put(&mut game, "Gray Ogre");
            let id = game.permanent_object(source).unwrap();
            game.state[id].activated_abilities = vec![ActivatedAbilityDefinition {
                costs: vec![
                    PaymentCost::source(How::Tapped),
                    PaymentCost::CollectEvidence(min),
                ],
                effects: vec![Effect::add_mana(Mana::parse("G"))].into(),
                ..Default::default()
            }];
            source
        })
        .collect();
    let cards = values
        .iter()
        .map(|mv| {
            let card = put_in_graveyard(&mut game, "Forest");
            game.state[card].mana_cost = Some(ManaCost::parse(&mv.to_string()));
            card
        })
        .collect();
    game.scenario_refresh_priority().unwrap();
    (game, spell, sources, cards)
}

#[test]
fn collect_evidence_mana_packs_disjoint_thresholds() {
    for values in [&[2, 2, 2][..], &[6]] {
        let (game, spell, _, _) = evidence_board(values, &[3, 3]);
        assert!(cast_offer(&game, spell).is_none(), "{values:?}");
    }
    for mode in [ManaPayment::Manual, ManaPayment::Auto] {
        let (mut game, spell, sources, cards) = evidence_board(&[4, 2, 1], &[3, 4]);
        game.mana_payment[0] = mode;
        game.skip_trivial = true;
        game.step(cast_offer(&game, spell).unwrap()).unwrap();
        if mode == ManaPayment::Manual {
            step_action(&mut game, activate(sources[0], 0)).unwrap();
        }
        let pick = |object| Action::SelectCard {
            player: PAYER,
            object,
        };
        assert!(!offer(&game, &pick(cards[0])));
        assert!(offer(&game, &pick(cards[1])));
        step_action(&mut game, pick(cards[1])).unwrap();
        assert_eq!(game.state.zones.size(ZoneType::Exile, PAYER), 3);
    }
}

#[test]
fn collect_evidence_mana_fee_can_sacrifice_its_evidence() {
    let (mut game, _, sources, _) = evidence_board(&[], &[3]);
    let source = sources[0];
    assert!(!offer(&game, &activate(source, 0)));
    let id = game.permanent_object(source).unwrap();
    game.state[id].activated_abilities[0].mana_cost = ManaCost::parse("1");
    let fuel = put(&mut game, "Gray Ogre");
    let fuel_id = game.permanent_object(fuel).unwrap();
    game.state[fuel_id].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Sacrificed)],
        effects: vec![Effect::add_mana(Mana::parse("R"))].into(),
        ..Default::default()
    }];
    game.scenario_refresh_priority().unwrap();
    step_action(&mut game, activate(source, 0)).unwrap();
    step_action(&mut game, activate(fuel, 0)).unwrap();
    choose_mana(&mut game, "R");
    let evidence = game.state.zones.zone_objects(ZoneType::Graveyard, PAYER)[0];
    step_action(
        &mut game,
        Action::SelectCard {
            player: PAYER,
            object: evidence,
        },
    )
    .unwrap();
    step_action(&mut game, Action::PayCost { player: PAYER }).unwrap();
    choose_mana(&mut game, "G");
    assert_eq!(game.state.zones.size(ZoneType::Exile, PAYER), 1);
}

#[test]
fn collect_evidence_mana_respects_outer_graveyard_bills() {
    for values in [&[2, 2, 2][..], &[3, 2, 1]] {
        let (mut game, _, _, _) = evidence_board(values, &[3]);
        let outer = put(&mut game, "Gray Ogre");
        let id = game.permanent_object(outer).unwrap();
        game.state[id].activated_abilities = vec![ActivatedAbilityDefinition {
            mana_cost: ManaCost::parse("G"),
            costs: vec![PaymentCost::CollectEvidence(3)],
            effects: vec![Effect::draw_cards(EffectValue::Fixed(1))].into(),
            ..Default::default()
        }];
        game.scenario_refresh_priority().unwrap();
        assert_eq!(offer(&game, &activate(outer, 0)), values[0] == 3);
    }
    for extra in [false, true] {
        let (mut game, spell, _, _) = evidence_board(&[3], &[3]);
        game.state[spell].mana_cost = Some(ManaCost::parse("1G"));
        game.state[spell].mana_assists = ManaPaymentAssists::new([ManaPaymentAssist::Delve]);
        if extra {
            put_in_graveyard(&mut game, "Forest");
        }
        game.scenario_refresh_priority().unwrap();
        assert_eq!(cast_offer(&game, spell).is_some(), extra);
    }
    let (mut game, _, sources, cards) = evidence_board(&[3], &[3]);
    let creature = put_in_graveyard(&mut game, "Gray Ogre");
    let outer = put(&mut game, "Gray Ogre");
    let id = game.permanent_object(outer).unwrap();
    game.state[id].activated_abilities = vec![ActivatedAbilityDefinition {
        mana_cost: ManaCost::parse("G"),
        costs: vec![PaymentCost::ExileFromGraveyard {
            predicate: CardPredicate::creature(),
            count: 1,
        }],
        effects: vec![Effect::draw_cards(EffectValue::Fixed(1))].into(),
        ..Default::default()
    }];
    game.scenario_refresh_priority().unwrap();
    step_action(&mut game, activate(outer, 0)).unwrap();
    step_action(&mut game, activate(sources[0], 0)).unwrap();
    let pick = |object| Action::SelectCard {
        player: PAYER,
        object,
    };
    assert!(!offer(&game, &pick(creature)));
    assert!(offer(&game, &pick(cards[0])));
}

#[test]
fn collect_evidence_mana_leaves_an_exile_for_molt_tender() {
    for extra in [false, true] {
        let (mut game, spell, sources, _) = evidence_board(&[3], &[3]);
        put(&mut game, "Molt Tender");
        let spare = extra.then(|| put_in_graveyard(&mut game, "Forest"));
        game.scenario_refresh_priority().unwrap();
        assert_eq!(cast_offer(&game, spell).is_some(), extra);
        if let Some(object) = spare {
            game.step(cast_offer(&game, spell).unwrap()).unwrap();
            step_action(&mut game, activate(sources[0], 0)).unwrap();
            assert!(!offer(
                &game,
                &Action::SelectCard {
                    player: PAYER,
                    object
                }
            ));
        }
    }
}

fn forage_board(cards: usize) -> (Game, ObjectId, PermanentId, Vec<ObjectId>) {
    let mut game = payment_game(
        365,
        [
            ("Forest", 9),
            ("Mountain", 9),
            ("Plains", 9),
            ("Gray Ogre", 10),
            ("Gingerbrute", 2),
            ("Thornvault Forager", 1),
        ],
    );
    game.keep_opening_hands();
    game.mana_floats[0] = ManaFloats::All;
    game.mana_payment[0] = ManaPayment::Manual;
    let spell = only_card_in_main(&mut game, PAYER, "Gray Ogre");
    game.state[spell].mana_cost = Some(ManaCost::parse("UG"));
    let source = put(&mut game, "Thornvault Forager");
    let cards = ["Forest", "Mountain", "Plains"]
        .into_iter()
        .take(cards)
        .map(|name| put_in_graveyard(&mut game, name))
        .collect();
    game.scenario_refresh_priority().unwrap();
    (game, spell, source, cards)
}

fn forage_pick(object: ObjectId) -> Action {
    Action::SelectCard {
        player: PAYER,
        object,
    }
}

#[test]
fn forage_mana_excludes_food_that_cannot_be_sacrificed() {
    for count in [2, 3] {
        let (mut game, spell, source, _) = forage_board(count);
        let activate = activate(source, 0);
        assert_eq!(cast_offer(&game, spell).is_some(), count == 3);
        let food = game.create_token("token.food", PAYER).unwrap();
        let pick = forage_pick(game.permanent_object(food).unwrap());
        game.scenario_refresh_priority().unwrap();
        assert!(cast_offer(&game, spell).is_some());
        game.record_continuous(
            game.permanent_object(source),
            game.permanent_object(source),
            PAYER,
            [game.affected_permanent(food).unwrap()],
            Modification::Restriction(Restriction::CantBeSacrificed),
            EffectDuration::WhileSourceOnBattlefield,
        );
        game.scenario_refresh_priority().unwrap();
        assert!(!game.can_be_sacrificed(food));
        assert_eq!(offer(&game, &activate), count == 3);
        if count == 3 {
            step_action(&mut game, activate).unwrap();
            assert!(!offer(&game, &pick));
        }
    }
}

#[test]
fn forage_mana_reserves_cards_for_delve_and_evidence() {
    for extra in [false, true] {
        let (mut game, spell, source, cards) = forage_board(3);
        game.state[spell].mana_cost = Some(ManaCost::parse("1UG"));
        game.state[spell].mana_assists = ManaPaymentAssists::new([ManaPaymentAssist::Delve]);
        let spare = extra.then(|| put_in_graveyard(&mut game, "Gray Ogre"));
        let outer = put(&mut game, "Gray Ogre");
        let id = game.permanent_object(outer).unwrap();
        game.state[id].activated_abilities = vec![ActivatedAbilityDefinition {
            mana_cost: ManaCost::parse("UG"),
            costs: vec![PaymentCost::CollectEvidence(3)],
            effects: vec![Effect::draw_cards(EffectValue::Fixed(1))].into(),
            ..Default::default()
        }];
        game.scenario_refresh_priority().unwrap();
        assert_eq!(cast_offer(&game, spell).is_some(), extra);
        assert_eq!(offer(&game, &activate(outer, 0)), extra);
        if let Some(spare) = spare {
            step_action(&mut game, activate(outer, 0)).unwrap();
            step_action(&mut game, activate(source, 0)).unwrap();
            assert!(!offer(&game, &forage_pick(spare)));
            assert!(offer(&game, &forage_pick(cards[0])));
        } else {
            let food = game.create_token("token.food", PAYER).unwrap();
            let pick = forage_pick(game.permanent_object(food).unwrap());
            game.scenario_refresh_priority().unwrap();
            game.step(cast_offer(&game, spell).unwrap()).unwrap();
            step_action(&mut game, activate(source, 0)).unwrap();
            assert_eq!(game.action_space().unwrap().actions, [pick]);
        }
    }
}

#[test]
fn forage_mana_must_wait_for_the_only_food_to_tap_for_red() {
    let (mut game, spell, source, _) = forage_board(0);
    game.state[spell].mana_cost = Some(ManaCost::parse("RUG"));
    let food = put(&mut game, "Gingerbrute");
    let id = game.permanent_object(food).unwrap();
    game.state[id].mana_abilities.push(ManaAbility {
        mana: Mana::parse("R"),
    });
    game.scenario_refresh_priority().unwrap();
    game.step(cast_offer(&game, spell).unwrap()).unwrap();
    assert!(!offer(&game, &activate(source, 0)));
    step_action(&mut game, tap(food)).unwrap();
    step_action(&mut game, activate(source, 0)).unwrap();
    step_action(&mut game, forage_pick(id)).unwrap();
    choose_mana(&mut game, "UG");
    finish_payment(&mut game);
}

#[test]
fn forage_mana_fee_can_supply_the_third_graveyard_card() {
    let (mut game, _, source, _) = forage_board(2);
    let id = game.permanent_object(source).unwrap();
    game.state[id].activated_abilities[0].mana_cost = ManaCost::parse("1");
    let fuel = put(&mut game, "Gray Ogre");
    let fuel_id = game.permanent_object(fuel).unwrap();
    game.state[fuel_id].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Sacrificed)],
        effects: vec![Effect::add_mana(Mana::parse("R"))].into(),
        ..Default::default()
    }];
    game.scenario_refresh_priority().unwrap();
    step_action(&mut game, activate(source, 0)).unwrap();
    step_action(&mut game, activate(fuel, 0)).unwrap();
    choose_mana(&mut game, "R");
    let cards = game
        .state
        .zones
        .zone_objects(ZoneType::Graveyard, PAYER)
        .to_vec();
    assert_eq!(cards.len(), 3);
    for card in cards {
        step_action(&mut game, forage_pick(card)).unwrap();
    }
    choose_mana(&mut game, "UG");
    assert_eq!(game.state.zones.size(ZoneType::Exile, PAYER), 3);
}

#[test]
fn forage_mana_cannot_consume_the_food_owed_to_an_outer_activation() {
    let (mut game, _, source, _) = forage_board(0);
    let food = put(&mut game, "Gingerbrute");
    let id = game.permanent_object(food).unwrap();
    game.state[id].activated_abilities = vec![ActivatedAbilityDefinition {
        mana_cost: ManaCost::parse("UG"),
        costs: vec![PaymentCost::source(How::Sacrificed)],
        effects: vec![Effect::draw_cards(EffectValue::Fixed(1))].into(),
        ..Default::default()
    }];
    game.scenario_refresh_priority().unwrap();
    assert!(!offer(&game, &activate(food, 0)));
    let spare = game.create_token("token.food", PAYER).unwrap();
    let spare = game.permanent_object(spare).unwrap();
    game.scenario_refresh_priority().unwrap();
    step_action(&mut game, activate(food, 0)).unwrap();
    step_action(&mut game, activate(source, 0)).unwrap();
    assert_eq!(game.action_space().unwrap().actions, [forage_pick(spare)]);
}

#[test]
fn squandered_resources_reads_the_paid_land_only_after_selection() {
    use crate::state::ability::ContextMask;
    let mut game = payment_game(
        501,
        [
            ("Forest", 37),
            ("Squandered Resources", 1),
            ("Reflecting Pool", 1),
            ("Food Chain", 1),
        ],
    );
    game.keep_opening_hands();
    for (name, paid) in [
        ("Squandered Resources", true),
        ("Reflecting Pool", false),
        ("Food Chain", true),
    ] {
        let id = put(&mut game, name);
        let raw = game.layer_view(id);
        let (output, _) = raw.activated_abilities[0].mana_parts().unwrap();
        assert_eq!(
            output.context_reads().reads(ContextMask::PAID_COST),
            paid,
            "{name}"
        );
        let ability = &game.characteristics(id).activated_abilities[0];
        assert_eq!(ability.mana_choices().is_none(), paid, "{name}");
    }
}

#[test]
fn squandered_resources_pool_must_go_first_but_forests_can_go_in_either_order() {
    for names in [
        ["Forest", "Reflecting Pool"],
        ["Reflecting Pool", "Forest"],
        ["Forest", "Forest"],
    ] {
        let mut game = payment_game(
            502,
            [
                ("Forest", 37),
                ("Squandered Resources", 1),
                ("Reflecting Pool", 1),
                ("Leaf-Crowned Visionary", 1),
            ],
        );
        game.keep_opening_hands();
        game.mana_payment[0] = ManaPayment::Manual;
        let spell = only_card_in_main(&mut game, PAYER, "Leaf-Crowned Visionary");
        let resources = put(&mut game, "Squandered Resources");
        let lands = names.map(|name| {
            let id = put(&mut game, name);
            game.state.permanents[id].as_mut().unwrap().tapped = true;
            id
        });
        let mut exact = compare_color_offers(&mut game, resources, spell, true, names);
        for game in [&mut game, &mut exact] {
            game.step(cast_offer(game, spell).unwrap()).unwrap();
            game.begin_mana_activation(PAYER, resources, 0);
            let mut expected = Vec::new();
            for (id, name) in lands.into_iter().zip(names) {
                let object = game.live_permanent(id).object;
                let pinned = game.mana_chosen_cost_actions(PAYER, Some(id));
                if name == "Forest" && names.contains(&"Reflecting Pool") {
                    assert!(pinned.is_empty());
                    assert!(game.pay_mana_chosen_cost(PAYER, object).is_err());
                    assert_eq!(game.permanent_object(id), Some(object));
                } else {
                    let action = Action::SelectCard {
                        player: PAYER,
                        object,
                    };
                    assert_eq!(pinned, [action.clone()]);
                    expected.push(action);
                }
            }
            assert_eq!(game.mana_chosen_cost_actions(PAYER, None), expected);
        }
    }
}

#[test]
fn squandered_resources_can_pay_after_the_land_type_supplier_sacrifices_itself() {
    for (mode, last_counter) in [ManaPayment::Auto, ManaPayment::Manual]
        .into_iter()
        .flat_map(|mode| [(mode, false), (mode, true)])
    {
        let mut game = payment_game(
            503,
            [
                ("Forest", 34),
                ("Gemstone Mine", 1),
                ("Squandered Resources", 1),
                ("Lotus Petal", 1),
                ("Blood Moon", 1),
                ("Tropical Island", 1),
                ("Predator Ooze", 1),
            ],
        );
        game.keep_opening_hands();
        game.mana_payment[0] = mode;
        let spell = only_card_in_main(&mut game, PAYER, "Predator Ooze");
        let resources = put(&mut game, "Squandered Resources");
        let petal = put(&mut game, "Lotus Petal");
        let dual = put(&mut game, "Tropical Island");
        let find = |game: &Game, name: &str| {
            game.state
                .latest_objects()
                .find(|(_, card)| card.name == name)
                .unwrap()
                .0
        };
        let moon = find(&game, "Blood Moon");
        let supplier = game.live_permanent(petal).object;
        game.state[supplier].statics = game.state[moon].statics.clone();
        // No land sacrifice can remove the supplier. Its own cost or the
        // suffix after removing the last mining counter restores green.
        if last_counter {
            let mine = find(&game, "Gemstone Mine");
            game.state[supplier].activated_abilities = game.state[mine].activated_abilities.clone();
            game.state.change_counters(petal, CounterKind::Mining, 1);
        }
        assert_eq!(
            game.permanent_producible_mana_types_on(&game.layer_board(), [dual]),
            crate::state::mana::ManaTypeSet::of(Color::Red)
        );
        compare_color_offers(&mut game, resources, spell, true, mode);
        game.step(cast_offer(&game, spell).unwrap()).unwrap();
        if mode == ManaPayment::Manual {
            assert!(offer(&game, &activate(petal, 0)));
            assert!(!offer(&game, &activate(resources, 0)));
            step_action(&mut game, activate(petal, 0)).unwrap();
            choose_mana(&mut game, "G");
            step_action(&mut game, activate(dual, 0)).unwrap();
            choose_mana(&mut game, "G");
            step_action(&mut game, activate(resources, 0)).unwrap();
            let object = game.live_permanent(dual).object;
            step_action(
                &mut game,
                Action::SelectCard {
                    player: PAYER,
                    object,
                },
            )
            .unwrap();
            choose_mana(&mut game, "G");
            finish_payment(&mut game);
        }
        for id in [petal, dual] {
            assert!(game.state.permanents[id].is_none());
        }
        assert_eq!(game.state.turn.casts.this_turn[0].len(), 1);
    }
}

#[test]
fn squandered_resources_counts_an_exile_return_only_if_its_source_can_leave() {
    use crate::flow::trigger::ExileReturn;
    use crate::state::ability::AbilitySet;

    for mode in [ManaPayment::Auto, ManaPayment::Manual] {
        for linked_land in [false, true] {
            let mut game = payment_game(
                507,
                [
                    ("Forest", 25),
                    ("Lotus Petal", 12),
                    ("Static Prison", 1),
                    ("Squandered Resources", 1),
                    ("Predator Ooze", 1),
                ],
            );
            game.keep_opening_hands();
            game.mana_payment[0] = mode;
            let spell = only_card_in_main(&mut game, PAYER, "Predator Ooze");
            let resources = put(&mut game, "Squandered Resources");
            let forest = put(&mut game, "Forest");
            let prison = put(&mut game, "Static Prison");
            // Tap and sacrifice supply GG. A third green requires the
            // exiled Petal to return before payment ends.
            let source = game
                .live_permanent(if linked_land { forest } else { prison })
                .object;
            let card = put_in_graveyard(&mut game, "Lotus Petal");
            let exiled = game.move_object(card, ZoneType::Exile);
            let ability_set = AbilitySet::Printed(game.state[source].definition_id);
            game.state.link_exile(
                source,
                ability_set,
                exiled,
                ExileReturn::UntilSourceLeaves {
                    to: ZoneType::Battlefield,
                },
            );
            compare_color_offers(&mut game, resources, spell, linked_land, mode);
        }
    }
}

#[test]
fn squandered_resources_counts_one_sacrifice_per_city_not_per_color() {
    for mode in [ManaPayment::Auto, ManaPayment::Manual] {
        let mut game = payment_game(
            504,
            [
                ("Mountain", 36),
                ("Forest", 1),
                ("Squandered Resources", 1),
                ("City of Brass", 1),
                ("Omnath, Locus of Creation", 1),
            ],
        );
        game.keep_opening_hands();
        game.mana_payment[0] = mode;
        let spell = only_card_in_main(&mut game, PAYER, "Omnath, Locus of Creation");
        let resources = put(&mut game, "Squandered Resources");
        put(&mut game, "City of Brass");
        put(&mut game, "Mountain");
        compare_color_offers(&mut game, resources, spell, false, mode);
        let forest = put(&mut game, "Forest");
        game.state.permanents[forest].as_mut().unwrap().tapped = true;
        let exact = compare_color_offers(&mut game, resources, spell, true, mode);
        let preview = |game: &Game| {
            serde_json::to_value(preview_action(game, cast_offer(game, spell).unwrap())).unwrap()
        };
        assert_eq!(preview(&game), preview(&exact));
    }
}

const MOON_DUALS: [&str; 8] = [
    "Tropical Island",
    "Savannah",
    "Bayou",
    "Underground Sea",
    "Taiga",
    "Tundra",
    "Volcanic Island",
    "Badlands",
];

fn moon_payment(mode: ManaPayment, spell: &str) -> (Game, PermanentId, ObjectId) {
    let mut game = payment_game(
        505,
        [
            ("Forest", 26),
            ("Squandered Resources", 1),
            ("Blood Moon", 1),
            ("Courser of Kruphix", 1),
            ("Calix, Guided by Fate", 1),
            ("Fires of Invention", 1),
            (spell, 1),
        ]
        .into_iter()
        .chain(MOON_DUALS.map(|name| (name, 1))),
    );
    game.keep_opening_hands();
    game.mana_payment[0] = mode;
    let spell = only_card_in_main(&mut game, PAYER, spell);
    let resources = put(&mut game, "Squandered Resources");
    for name in ["Blood Moon", "Courser of Kruphix", "Calix, Guided by Fate"] {
        put(&mut game, name);
    }
    (game, resources, spell)
}

#[test]
fn squandered_resources_moon_bounds_priority_and_the_paid_route_with_fires() {
    use crate::flow::mana::Obligation;
    for mode in [ManaPayment::Auto, ManaPayment::Manual] {
        let (mut game, _, spell) = moon_payment(mode, "Predator Ooze");
        put(&mut game, "Forest");
        for (i, &name) in MOON_DUALS[..7].iter().enumerate() {
            let id = put(&mut game, name);
            game.state.permanents[id].as_mut().unwrap().tapped = i % 2 == 0;
        }
        let before = game.payment_cache.borrow().coupled.states;
        game.scenario_refresh_priority().unwrap();
        assert!(cast_offer(&game, spell).is_none());
        let work = game.payment_cache.borrow().coupled.states - before;
        assert!(work < 64, "{mode:?}: {work} states");

        put(&mut game, "Fires of Invention");
        let model = PaymentModel::current(&game, PAYER, None);
        let before = game.payment_cache.borrow().coupled.states;
        assert!(!model
            .problem(
                &Mana::default(),
                &[Obligation::mana(ManaCost::parse("GGG"))]
            )
            .is_feasible());
        assert_eq!(game.payment_cache.borrow().coupled.states, before);
        game.scenario_refresh_priority().unwrap();
        assert!(cast_offer(&game, spell).is_some());
    }
}

#[test]
fn squandered_resources_bounds_floodpits_through_bestow_and_impending() {
    use crate::flow::mana::Obligation;
    use crate::state::player::PlayerConfig;

    let floodpits = "Overlord of the Floodpits";
    let opponent_board = ["Blood Moon", "Courser of Kruphix", floodpits];
    let fires_board = [
        "Tropical Island",
        "Underground Sea",
        "Taiga",
        "Plains",
        "Forest",
        "Calix, Guided by Fate",
        "Fires of Invention",
    ];
    let deck = opponent_board
        .into_iter()
        .chain(fires_board)
        .chain([
            "Island",
            "Squandered Resources",
            "Glyph Elemental",
            "Fire Nation Occupation",
        ])
        .map(|name| (name.to_owned(), 1))
        .chain([("Mountain".to_owned(), 26)]);
    for mode in [ManaPayment::Auto, ManaPayment::Manual] {
        let players =
            ["payer", "opponent"].map(|seat| PlayerConfig::new(seat, deck.clone().collect()));
        let mut game = Game::new(Vec::from(players), 506, false);
        game.keep_opening_hands();
        game.mana_payment[0] = mode;
        let spell = only_card_in_main(&mut game, PAYER, floodpits);
        for name in opponent_board {
            game.scenario_force_battlefield(PlayerId(1), name, true)
                .unwrap();
        }
        let resources = put(&mut game, "Squandered Resources");
        for _ in 0..2 {
            game.create_token("token.everywhere", PAYER).unwrap();
        }
        put(&mut game, "Glyph Elemental");
        compare_color_offers(&mut game, resources, spell, false, mode);
        // One basic Island can tap and then pay the sacrifice for impending.
        let mut payable = game.clone();
        put(&mut payable, "Island");
        compare_color_offers(&mut payable, resources, spell, true, mode);

        for name in fires_board {
            put(&mut game, name);
        }
        game.scenario_force_card_in_hand(PAYER, "Fire Nation Occupation")
            .unwrap();
        for lands in [8, 9] {
            put(&mut game, "Mountain");
            let before = game.payment_cache.borrow().coupled.states;
            let model = PaymentModel::current(&game, PAYER, None);
            for cost in ["3UU", "1UU", "2B"] {
                assert!(
                    model.coupled.as_ref().unwrap().payment_shortfall(
                        &model,
                        &Mana::default(),
                        &[Obligation::mana(ManaCost::parse(cost))],
                    ),
                    "{mode:?} {lands} lands: {cost}"
                );
            }
            game.scenario_refresh_priority().unwrap();
            let hand = game.state.zones.zone_objects(ZoneType::Hand, PAYER);
            assert_eq!(hand.len(), 2);
            for &free in hand.iter() {
                assert!(
                    cast_offer(&game, free).is_some(),
                    "{mode:?} {lands} lands: missing free cast for {}",
                    game.state[free].name
                );
            }
            let work = game.payment_cache.borrow().coupled.states - before;
            assert!(work < 64, "{mode:?} {lands} lands: {work} states");
        }
    }
}

#[test]
fn squandered_resources_moon_shares_one_probe_but_keeps_each_dual() {
    use crate::flow::mana::SourceClassCache;
    let (mut game, resources, spell) = moon_payment(ManaPayment::Manual, "Gray Ogre");
    let lands = MOON_DUALS.map(|name| {
        let id = put(&mut game, name);
        game.state.permanents[id].as_mut().unwrap().tapped = true;
        id
    });
    game.scenario_refresh_priority().unwrap();
    game.step(cast_offer(&game, spell).unwrap()).unwrap();
    game.begin_mana_activation(PAYER, resources, 0);
    let model = PaymentModel::current(&game, PAYER, None);
    let bills = game.payment_obligations_for(PAYER, &model);
    let mut classes = SourceClassCache::new(&model, &bills, &[]);
    classes.share_land_transitions(&game, model.coupled.as_ref().unwrap());
    let mut expected = Vec::new();
    for (index, source) in model.sources.iter().enumerate() {
        if lands.contains(&source.permanent) {
            let pinned = game.mana_chosen_cost_actions(PAYER, Some(source.permanent));
            assert!(classes.transition_payable(&game, index, (), || pinned.len() == 1));
            expected.extend(pinned);
        }
    }
    assert_eq!(classes.classes.len(), 1);
    assert_eq!(expected.len(), lands.len());
    assert_eq!(game.mana_chosen_cost_actions(PAYER, None), expected);
}
