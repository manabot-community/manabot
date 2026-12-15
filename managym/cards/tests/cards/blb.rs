//! Tests for cards filed in `src/blb.rs`, in card order.

use crate::support::{
    game::{
        five_color_setup, five_color_unfunded_setup, move_card, move_to_hand, pin_top,
        response_priority_setup, Scenario,
    },
    inspect::{counters, library, permanent_named, zone_of},
    play::{
        cast, cast_card, cast_owned, choose_mode, command, resolve_top, select_card,
        selection_command, settle, spend_colorless,
    },
};
use managym::{
    agent::{action::Action, observation::Observation},
    flow::event::GameEvent,
    state::{
        card::ReplacementEffect,
        game_object::{ObjectId, PlayerId, Target},
        zone::ZoneType,
    },
};

#[test]
fn savor_makes_food_with_a_real_tap_cost_and_cindermaw_prevents_its_life_gain() {
    for blocked in [false, true] {
        let mut s = five_color_setup(&["Savor", "Gnarled Professor", "Giant Cindermaw"]);
        let target = s.force_permanent_on_battlefield(1, "Gnarled Professor");
        if blocked {
            s.force_permanent_on_battlefield(1, "Giant Cindermaw");
        }
        cast(&mut s, "Savor");
        assert!(s.choose_target(Target::Permanent(target)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(target).toughness, 2);
        let food = permanent_named(&s, "Food Token");
        s.game_mut().state.permanents[food].as_mut().unwrap().tapped = true;
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a,Action::ActivateAbility{permanent,..} if *permanent==food)));
        s.game_mut().state.permanents[food].as_mut().unwrap().tapped = false;
        s.game_mut().scenario_refresh_priority().unwrap();
        let index = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a,Action::ActivateAbility{permanent,..} if *permanent==food))
            .unwrap();
        let life = s.life(0);
        s.step_action(index);
        spend_colorless(&mut s);
        assert!(s.game().state.permanents[food].is_none());
        settle(&mut s);
        assert_eq!(s.life(0), life + if blocked { 0 } else { 3 });
    }
}

#[test]
fn savor_makes_no_food_if_its_only_target_leaves_in_response() {
    use crate::support::{game::force_new_card_in_hand, inspect::zone_of, play::cast_card};
    use managym::state::{player::ManaPayment, zone::ZoneType};

    let mut s = five_color_setup(&["Savor", "Gray Ogre", "Unsummon"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let bounce = force_new_card_in_hand(&mut s, 1, "Unsummon");
    let savor = cast(&mut s, "Savor");
    assert!(s.choose_target(Target::Permanent(victim)));
    s.pass_priority();
    s.set_player_mana_pool(1, "U");
    cast_card(&mut s, bounce);
    assert!(s.choose_target(Target::Permanent(victim)));
    settle(&mut s);
    assert!(s.game().state.permanents[victim].is_none());
    assert_eq!(zone_of(&s, savor), Some(ZoneType::Graveyard));
    assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
}

#[test]
fn diresight_surveils_two_draws_two_and_loses_two_life() {
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Diresight"]);
    cast(&mut s, "Diresight");
    spend_colorless(&mut s);
    let hand = s.zone_size(0, ZoneType::Hand);
    let library = s.zone_size(0, ZoneType::Library);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, hand + 2);
    let milled = s.zone_size(0, ZoneType::Graveyard) - 1;
    assert!(milled <= 2);
    s.assert_zone_size(0, ZoneType::Library, library - 2 - milled);
    s.assert_life(0, 18);
}

/// Feed the Cycle ({1}{B}) costs a forage or {B} more. The caster picks
/// as the cost is paid: sacrifice a Food, exile three graveyard cards
/// (the first commits to three), or pay {B}; the receipt says which. The
/// automatic payer leaves that choice to the player and pays only the mana.
#[test]
fn feed_the_cycle_forages_with_a_food_or_three_cards_or_pays_black() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{can_cast, has_action, now, offer_labels, offered_cards, top_spell},
        play::{cast_card, choose_mode, fork_selecting, pass_until, pay_rest, select_card, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{
            game_object::{PlayerId, Target},
            payment::{How, Toward},
            player::ManaPayment,
            zone::ZoneType,
        },
    };
    for auto in [false, true] {
        for branch in ["food", "cards", "mana"] {
            let mut s = five_color_unfunded_setup(&[
                "Feed the Cycle",
                "Gray Ogre",
                "Hill Giant",
                "Unsummon",
            ]);
            let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let response = force_new_card_in_hand(&mut s, 1, "Unsummon");
            s.force_permanent_on_battlefield(1, "Island");
            s.force_permanent_on_battlefield(0, "Swamp");
            s.force_permanent_on_battlefield(0, "Mountain");
            if auto {
                s.game_mut().mana_payment[0] = ManaPayment::Auto;
            }
            let feed = force_new_card_in_hand(&mut s, 0, "Feed the Cycle");
            // No Food, an empty graveyard and no third land: neither half.
            s.game_mut().scenario_refresh_priority().unwrap();
            assert!(!can_cast(&s, feed));

            s.force_permanent_on_battlefield(0, "Swamp");
            s.game_mut().scenario_refresh_priority().unwrap();
            let mut mana_only = s.clone();
            cast_card(&mut mana_only, feed);
            assert_eq!(mana_only.action_space().kind, ActionSpaceKind::ChooseTarget);

            let food = s
                .game_mut()
                .create_token("token.food", PlayerId(0))
                .unwrap();
            let food = s.game().state.permanents[food].as_ref().unwrap().object;
            let cards: Vec<_> = (0..3)
                .map(|_| {
                    let card = plant_in_graveyard(&mut s, 0, "Hill Giant");
                    now(&s, card)
                })
                .collect();
            cast_card(&mut s, feed);
            // Forage or pay {B} is announced before targets (CR 601.2b).
            let labels = offer_labels(&s);
            for label in ["Forage", "Pay {B}"] {
                assert!(labels.iter().any(|offer| offer == label), "{labels:?}");
            }
            choose_mode(&mut s, usize::from(branch == "mana"));
            pass_until(&mut s, ActionSpaceKind::ChooseTarget);
            assert!(s.choose_target(Target::Permanent(victim)));

            if branch != "mana" {
                assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
                assert_eq!(s.action_space().player, Some(PlayerId(0)));
                assert!(!can_cast(&s, response));
                assert!(!has_action(&s, |a| matches!(
                    a,
                    Action::PassPriority { .. }
                )));
                assert_eq!(offered_cards(&s).len(), 2);
                let mut offered = crate::support::inspect::offered_cards_with_aliases(&s);
                offered.sort();
                let mut expected = cards.clone();
                expected.push(food);
                expected.sort();
                assert_eq!(offered, expected);
                assert!(!has_action(&s, |a| matches!(a, Action::PayCost { .. })));
                let labels = offer_labels(&s);
                for label in ["Sacrifice Food Token (forage)", "Exile Hill Giant (forage)"] {
                    assert!(labels.iter().any(|offer| offer == label), "{labels:?}");
                }

                // A fork at the forage choice: each way to forage is its own
                // line, and the cost leaves when its payment completes.
                let finished = |mut fork: crate::support::game::Scenario| {
                    if fork.action_space().kind == ActionSpaceKind::PayOrNot {
                        pay_rest(&mut fork);
                    }
                    (
                        fork.game().state.permanent_of(food).is_some(),
                        fork.zone_size(0, ZoneType::Exile),
                    )
                };
                assert_eq!(finished(fork_selecting(&s, food)), (false, 0));
                let mut fork = fork_selecting(&s, cards[0]);
                select_card(&mut fork, cards[1]);
                select_card(&mut fork, cards[2]);
                assert_eq!(finished(fork), (true, 3));
                assert!(s.game().state.permanent_of(food).is_some());
                assert_eq!(s.zone_size(0, ZoneType::Exile), 0);
            }

            match branch {
                "food" => select_card(&mut s, food),
                "cards" => {
                    select_card(&mut s, cards[0]);
                    // Committed: two more identical cards (1 offer + 1 alias), and nothing else.
                    assert_eq!(offered_cards(&s).len(), 1);
                    assert_eq!(
                        crate::support::inspect::offered_cards_with_aliases(&s).len(),
                        2
                    );
                    select_card(&mut s, cards[1]);
                    select_card(&mut s, cards[2]);
                }
                _ => {}
            }
            if s.action_space().kind == ActionSpaceKind::PayOrNot {
                pay_rest(&mut s);
            }
            let spell = top_spell(&s);
            assert_eq!(
                spell.spent.total(),
                if branch == "mana" { 3 } else { 2 },
                "auto={auto} {branch}"
            );
            assert_eq!(
                spell
                    .spent
                    .contributed(How::Sacrificed, Toward::Forage)
                    .collect::<Vec<_>>(),
                if branch == "food" { vec![food] } else { vec![] }
            );
            assert_eq!(
                spell.spent.contributed(How::Exiled, Toward::Forage).count(),
                if branch == "cards" { 3 } else { 0 }
            );
            assert_eq!(
                s.zone_size(0, ZoneType::Exile),
                if branch == "cards" { 3 } else { 0 }
            );
            assert_eq!(
                s.battlefield_permanents_named(0, "Food Token").len(),
                usize::from(branch != "food")
            );
            let mut respond = s.clone();
            respond.pass_priority();
            assert!(can_cast(&respond, response));
            settle(&mut s);
            assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        }
    }
}

/// Feed the Cycle under Teval with one Swamp and a Food token: forage by
/// the Food and delve pays {1} only when the graveyard holds a card to
/// exile. The Food token itself is never such a card (CR 111.8). With three
/// graveyard cards forage can instead exile all three, but then nothing is
/// left to delve.
#[test]
fn feed_the_cycle_forages_a_food_token_and_delves_another_card() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{can_cast, now, top_spell},
        play::{cast_card, pass_until, select_card},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            game_object::PlayerId,
            payment::{How, Toward},
            zone::ZoneType,
        },
    };
    let mut s = five_color_unfunded_setup(&[
        "Feed the Cycle",
        "Teval, Arbiter of Virtue",
        "Gray Ogre",
        "Hill Giant",
    ]);
    let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Teval, Arbiter of Virtue");
    s.force_permanent_on_battlefield(0, "Swamp");
    let food = s
        .game_mut()
        .create_token("token.food", PlayerId(0))
        .unwrap();
    let food = s.game().state.permanents[food].as_ref().unwrap().object;
    let feed = force_new_card_in_hand(&mut s, 0, "Feed the Cycle");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, feed), "the Food token can't be delved");
    let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, feed));
    cast_card(&mut s, feed);
    // Paying {B} instead is not offered: one Swamp can't pay {B}{B}.
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(victim)));
    select_card(&mut s, food);
    select_card(&mut s, giant);
    let spell = top_spell(&s);
    assert_eq!(
        spell
            .spent
            .contributed(How::Sacrificed, Toward::Forage)
            .collect::<Vec<_>>(),
        [food]
    );
    assert_eq!(
        spell
            .spent
            .contributed(How::Exiled, Toward::Delve)
            .collect::<Vec<_>>(),
        [now(&s, giant)]
    );
    assert_eq!(spell.spent.total(), 1);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    s.assert_zone_size(0, ZoneType::Exile, 1);
}

#[test]
fn feed_the_cycle_delves_its_food_only_if_it_reaches_the_payers_graveyard() {
    use crate::support::{
        game::{
            five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard,
            until_end_of_turn,
        },
        inspect::{can_cast, card_of, now, offered_cards, top_spell},
        play::{cast_card, pass_until, select_card},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            effect::Modification,
            game_object::PlayerId,
            payment::{How, Toward},
        },
    };

    for modification in [
        None,
        Some(Modification::Control),
        Some(Modification::replacement(
            ReplacementEffect::exile_this_instead_of_dying(),
        )),
    ] {
        let mut s = five_color_unfunded_setup(&[
            "Feed the Cycle",
            "Teval, Arbiter of Virtue",
            "Copy Artifact",
            "Gray Ogre",
        ]);
        let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Teval, Arbiter of Virtue");
        s.force_permanent_on_battlefield(0, "Swamp");

        let token = s
            .game_mut()
            .create_token("token.food", PlayerId(1))
            .unwrap();
        let printed = s.game().state[card_of(&s, token)].clone();
        let owner = usize::from(modification == Some(Modification::Control));
        let copy = s.force_permanent_on_battlefield(owner, "Copy Artifact");
        let food = card_of(&s, copy);
        s.game_mut().state[food].become_copy_of(&printed, &[]);
        let feeds_delve = modification.is_none();
        if let Some(effect) = modification {
            until_end_of_turn(&mut s, copy, effect);
        }

        let feed = force_new_card_in_hand(&mut s, 0, "Feed the Cycle");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(can_cast(&s, feed), feeds_delve);
        let cards = ["Forest", "Island"].map(|name| plant_in_graveyard(&mut s, 0, name));
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, feed);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(victim)));
        select_card(&mut s, food);

        let mut expected = cards.map(|card| now(&s, card)).to_vec();
        if feeds_delve {
            expected.push(food);
        }
        assert_eq!(offered_cards(&s), expected);
        let chosen = *expected.last().unwrap();
        select_card(&mut s, chosen);
        let receipt = &top_spell(&s).spent;
        assert_eq!(
            receipt
                .contributed(How::Sacrificed, Toward::Forage)
                .collect::<Vec<_>>(),
            [food]
        );
        assert_eq!(
            receipt
                .contributed(How::Exiled, Toward::Delve)
                .collect::<Vec<_>>(),
            [now(&s, chosen)]
        );
    }
}

fn convocation_draw(s: &mut crate::support::game::Scenario) {
    use crate::support::play::activate_named;
    use managym::state::zone::ZoneType;
    let hand = s.zone_size(0, ZoneType::Hand);
    let life = s.life(0);
    activate_named(s, "Lunar Convocation", 0);
    spend_colorless(s);
    s.assert_life(0, life - 2);
    settle(s);
    s.assert_zone_size(0, ZoneType::Hand, hand + 1);
}

fn collector_food(s: &mut crate::support::game::Scenario) {
    use crate::support::play::{activate_first, enter_and_settle};
    enter_and_settle(s, "Cat Collector");
    let food = permanent_named(s, "Food Token");
    activate_first(s, food);
    spend_colorless(s);
    settle(s);
}

#[test]
fn lunar_convocation_checks_life_history_when_the_end_step_begins() {
    use crate::support::play::{fork_stepping, play_and_settle};
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind, search_state::witness};

    let mut s = five_color_setup(&["Lunar Convocation", "Cat Collector"]);
    collector_food(&mut s);
    play_and_settle(&mut s, "Lunar Convocation");
    let root = s.game().clone();
    let root_witness = witness(&root);
    let frame = |s: &crate::support::game::Scenario| {
        serde_json::to_value(s.game().semantic_decision_frame().unwrap()).unwrap()
    };
    let root_frame = frame(&s);
    let restore = |s: &mut crate::support::game::Scenario| {
        *s.game_mut() = root.clone();
        assert_eq!(frame(s), root_frame);
        assert_eq!(witness(s.game()), root_witness);
    };

    restore(&mut s);
    convocation_draw(&mut s);
    s.advance_to_step(StepKind::End);
    assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
    assert_eq!(s.action_space().actions.len(), 2);
    for order in 0..2 {
        let mut branch = fork_stepping(&s, order);
        settle(&mut branch);
        branch.assert_life(1, 19);
        assert_eq!(branch.battlefield_permanents_named(0, "Bat Token").len(), 1);
    }

    restore(&mut s);
    s.advance_to_step(StepKind::End);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    s.set_player_mana_pool(0, "1B");
    convocation_draw(&mut s);
    s.assert_life(1, 19);
    assert!(s.battlefield_permanents_named(0, "Bat Token").is_empty());
    assert_eq!(witness(&root), root_witness);
}

#[test]
fn lunar_convocation_ignores_gain_and_loss_that_first_happen_during_the_end_step() {
    use crate::support::play::play_and_settle;
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Lunar Convocation", "Cat Collector"]);
    play_and_settle(&mut s, "Lunar Convocation");
    s.advance_to_step(StepKind::End);
    assert!(s.game().state.stack_objects.is_empty());
    s.set_player_mana_pool(0, "3B");
    convocation_draw(&mut s);
    collector_food(&mut s);
    s.assert_life(0, 21);
    s.assert_life(1, 20);
    assert!(s.battlefield_permanents_named(0, "Bat Token").is_empty());
}

#[test]
fn lunar_convocation_counts_equal_gain_and_loss_then_resets() {
    use crate::support::play::play_and_settle;
    use managym::flow::turn::StepKind;
    for gained in [false, true] {
        let mut s = five_color_setup(&["Lunar Convocation", "Cat Collector"]);
        if gained {
            collector_food(&mut s);
            collector_food(&mut s);
        }
        play_and_settle(&mut s, "Lunar Convocation");
        for _ in 0..3 {
            convocation_draw(&mut s);
        }
        s.assert_life(0, if gained { 20 } else { 14 });
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        let bats = usize::from(gained);
        let opponent_life = if gained { 19 } else { 20 };
        for active in [1, 0] {
            s.assert_life(1, opponent_life);
            assert_eq!(s.battlefield_permanents_named(0, "Bat Token").len(), bats);
            s.advance_to_active_step(active, StepKind::End);
            assert!(s.game().state.stack_objects.is_empty());
            assert_eq!(s.game().state.turn.history[0].life_gains, 0);
            assert_eq!(s.game().state.turn.history[0].life_lost, 0);
        }
    }
}

#[test]
fn bakersbane_duo_triggers_once_per_listener_at_committed_spell_payment() {
    use crate::support::{
        game::{force_new_card_in_hand, plant_in_graveyard},
        inspect::top_spell,
        play::{activate_first, cast_card, enter_and_settle, pass_until, play_and_settle},
    };
    use managym::{
        agent::{action::ActionSpaceKind, observation::Observation},
        flow::turn::StepKind,
        state::{game_object::PlayerId, player::ManaPayment},
    };

    let mut s = five_color_setup(&[
        "Bakersbane Duo",
        "Gray Ogre",
        "Hill Giant",
        "Tolarian Terror",
        "Consider",
        "Counterspell",
    ]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let first = enter_and_settle(&mut s, "Bakersbane Duo");
    let second = enter_and_settle(&mut s, "Bakersbane Duo");
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    play_and_settle(&mut s, "Gray Ogre");
    assert_eq!(s.game().state.turn.history[0].mana_spent_casting, 3);

    let food = permanent_named(&s, "Food Token");
    activate_first(&mut s, food);
    settle(&mut s);
    s.assert_life(0, 23);
    assert_eq!(s.game().state.turn.history[0].mana_spent_casting, 3);

    plant_in_graveyard(&mut s, 0, "Counterspell");
    for _ in 0..4 {
        plant_in_graveyard(&mut s, 0, "Consider");
    }
    cast(&mut s, "Tolarian Terror");
    assert_eq!(top_spell(&s).spent.total(), 2);
    let target = top_spell(&s).object;
    pass_until(&mut s, ActionSpaceKind::Priority);
    assert_eq!(s.game().state.stack_objects.len(), 3);
    let pending = s.game().clone();
    for countered in [false, true] {
        *s.game_mut() = pending.clone();
        if countered {
            s.pass_priority();
            cast_card(&mut s, counter);
            assert!(s.choose_target(Target::StackSpell(target)));
        }
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Tolarian Terror").len(),
            usize::from(!countered)
        );
        for viewer in [PlayerId(0), PlayerId(1)] {
            let obs = Observation::for_player(s.game(), viewer);
            let (payer, opponent) = if viewer.0 == 0 {
                (&obs.agent, &obs.opponent)
            } else {
                (&obs.opponent, &obs.agent)
            };
            assert_eq!(payer.turn_history.mana_spent_casting, 5);
            assert_eq!(
                opponent.turn_history.mana_spent_casting,
                if countered { 2 } else { 0 }
            );
        }
        let late = play_and_settle(&mut s, "Bakersbane Duo");
        assert_eq!(s.game().state.turn.history[0].mana_spent_casting, 7);
        // A full four spent with the late listener present cannot cross four again.
        play_and_settle(&mut s, "Hill Giant");
        assert_eq!(s.game().state.turn.history[0].mana_spent_casting, 11);
        for (source, power) in [(first, 3), (second, 3), (late, 2)] {
            let permanent = s.game().state.permanent_of(source).unwrap();
            assert_eq!(s.game().characteristics(permanent).power, power);
        }
        s.advance_to_active_step(1, StepKind::Main);
        assert!(s
            .game()
            .state
            .turn
            .history
            .iter()
            .all(|history| history.mana_spent_casting == 0));
        for permanent in s.battlefield_permanents_named(0, "Bakersbane Duo") {
            assert_eq!(s.game().characteristics(permanent).power, 2);
        }
    }
}

#[test]
fn expend_counts_final_payment_instead_of_mana_value() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{now, top_spell},
        play::{cast_card, choose_mode, play_and_settle},
    };
    use managym::state::player::ManaPayment;

    for (spell, paid, mana_value) in [
        ("Savor", 3, 2),
        ("Feed the Cycle", 3, 2),
        ("Think Twice", 3, 2),
        ("Tolarian Terror", 2, 7),
    ] {
        let mut s = five_color_setup(&[
            "Bakersbane Duo",
            "Llanowar Elves",
            "Thalia, Guardian of Thraben",
            "Gray Ogre",
            "Savor",
            "Feed the Cycle",
            "Think Twice",
            "Tolarian Terror",
        ]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let duo = s.force_permanent_on_battlefield(0, "Bakersbane Duo");
        let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
        play_and_settle(&mut s, "Llanowar Elves");
        assert_eq!(s.game().state.turn.history[0].mana_spent_casting, 1);
        let object = match spell {
            "Think Twice" => {
                let card = plant_in_graveyard(&mut s, 0, spell);
                let card = now(&s, card);
                cast_card(&mut s, card);
                card
            }
            "Feed the Cycle" => {
                s.game_mut()
                    .create_token("token.food", managym::state::game_object::PlayerId(0))
                    .unwrap();
                let card = cast(&mut s, spell);
                choose_mode(&mut s, 1); // Pay {B} rather than forage.
                assert!(s.choose_target(Target::Permanent(victim)));
                card
            }
            "Savor" => {
                s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
                let card = cast(&mut s, spell);
                assert!(s.choose_target(Target::Permanent(victim)));
                card
            }
            _ => {
                for _ in 0..4 {
                    plant_in_graveyard(&mut s, 0, "Think Twice");
                }
                plant_in_graveyard(&mut s, 0, "Savor");
                cast(&mut s, spell)
            }
        };
        assert_eq!(top_spell(&s).spent.total(), paid, "{spell}");
        assert_eq!(
            s.game().state[now(&s, object)]
                .mana_value_cost()
                .unwrap()
                .mana_value,
            mana_value,
            "{spell}"
        );
        assert_eq!(
            s.game().state.turn.history[0].mana_spent_casting,
            1 + u32::from(paid)
        );
        settle(&mut s);
        if paid == 2 {
            assert_eq!(s.game().characteristics(duo).power, 2, "{spell}");
            play_and_settle(&mut s, "Llanowar Elves");
        }
        assert_eq!(s.game().characteristics(duo).power, 3, "{spell}");
    }
}

#[test]
fn three_tree_mascot_changeling_and_once_per_turn_mana() {
    use crate::support::game::{five_color_unfunded_setup, move_to_hand};
    use crate::support::inspect::{can_cast, permanent_of};
    use crate::support::play::{
        cast_card, choose_entry_value, choose_mode, offers_ability, pass_until, pay_rest, settle,
    };
    use managym::agent::action::ActionSpaceKind;
    use managym::flow::turn::StepKind;
    use managym::state::mana::{Mana, ManaRestriction};

    let mut s = five_color_unfunded_setup(&[
        "Three Tree Mascot",
        "Adaptive Automaton",
        "Secluded Courtyard",
        "Ballyrush Banneret",
    ]);
    s.allow_priority_floats();

    // Ballyrush Banneret discounts Three Tree Mascot by {1} (Kithkin/Soldier via Changeling).
    s.force_permanent_on_battlefield(0, "Ballyrush Banneret");
    // Secluded Courtyard naming Elf produces restricted Elf creature-spell / ability mana.
    let courtyard_card = move_to_hand(&mut s, "Secluded Courtyard");
    crate::support::play::choose(
        &mut s,
        |a| matches!(a, managym::agent::action::Action::PlayLand { object, .. } if *object == courtyard_card),
    );
    choose_entry_value(&mut s, "Elf");
    settle(&mut s);
    let courtyard = permanent_of(&s, courtyard_card).unwrap();

    // Cast Three Tree Mascot for {1} using Courtyard's Elf-only mana!
    let mascot_card = move_to_hand(&mut s, "Three Tree Mascot");
    s.game_mut().state.players[0].mana_pool =
        Mana::restricted_to(ManaRestriction::only(["Elf"], ["Elf"]), [0, 0, 0, 0, 1, 0]).into();
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, mascot_card));
    cast_card(&mut s, mascot_card);
    settle(&mut s);
    let mascot = permanent_of(&s, mascot_card).unwrap();
    assert!(s.game().characteristics(mascot).has_subtype("Elf"));
    assert!(s.game().characteristics(mascot).has_subtype("Kithkin"));

    // Adaptive Automaton naming Elf buffs Three Tree Mascot (+1/+1 -> 3/2).
    s.set_player_mana_pool(0, "3");
    let auto = move_to_hand(&mut s, "Adaptive Automaton");
    cast_card(&mut s, auto);
    pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_entry_value(&mut s, "Elf");
    settle(&mut s);
    assert_eq!(s.game().characteristics(mascot).pt(), (3, 2));

    // Mana ability {1}: Add one mana of any color works once per turn.
    let _ = courtyard;
    s.set_player_mana_pool(0, "2");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(offers_ability(&mut s, mascot, 0));
    crate::support::play::activate(&mut s, mascot, 0);
    choose_mode(&mut s, 0); // White
    assert_eq!(
        s.game().state.players[0].mana_pool.unrestricted_colors()[0],
        1
    );
    assert!(!offers_ability(&mut s, mascot, 0));

    // Available again next turn.
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "1");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(offers_ability(&mut s, mascot, 0));
}

#[test]
fn cr_700_14_bark_knuckle_boxer_expends_across_spells() {
    use crate::support::{
        game::five_color_setup,
        inspect::{keywords, permanent_of},
        play::{cast, resolve_top, settle, spend_colorless},
    };
    use managym::{
        flow::event::GameEvent,
        state::{card::Keyword, zone::ZoneType},
    };

    let mut s = five_color_setup(&["Bark-Knuckle Boxer", "Divination"]);
    s.set_player_mana_pool(0, "3GU");
    let boxer = cast(&mut s, "Bark-Knuckle Boxer");
    spend_colorless(&mut s);
    settle(&mut s);
    let boxer = permanent_of(&s, boxer).unwrap();
    assert!(!keywords(&s, boxer).has(Keyword::Indestructible));
    cast(&mut s, "Divination");
    spend_colorless(&mut s);
    let events = s.drain_events();
    let spends: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            GameEvent::SpellCast {
                spend_before,
                spend_after,
                ..
            } => Some((*spend_before, *spend_after)),
            _ => None,
        })
        .collect();
    assert_eq!(spends, [(0, 2), (2, 5)]);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    resolve_top(&mut s);
    assert!(keywords(&s, boxer).has(Keyword::Indestructible));
    let hand = s.zone_size(0, ZoneType::Hand);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
}

#[test]
fn three_tree_mascot_applies_changeling_before_type_and_ability_changes() {
    use crate::support::{
        game::{five_color_setup, move_card, move_to_hand, until_end_of_turn},
        inspect::{permanent_of, top_spell},
        play::{cast_card, settle},
    };
    use managym::state::{
        card::Keyword, effect::Modification, player::ManaPayment, zone::ZoneType,
    };

    let mut s = five_color_setup(&["Three Tree Mascot"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let mascot = move_to_hand(&mut s, "Three Tree Mascot");
    for zone in [ZoneType::Graveyard, ZoneType::Exile, ZoneType::Hand] {
        let current = move_card(&mut s, mascot, zone);
        for kind in [
            "Mouse",
            "Frog",
            "Rabbit",
            "Lizard",
            "Brushwagg",
            "Shapeshifter",
        ] {
            assert!(
                s.game().state[current].has_subtype(kind),
                "{kind} in {zone:?}"
            );
        }
    }
    cast_card(&mut s, mascot);
    assert!(s.game().state[top_spell(&s).object].has_subtype("Brushwagg"));
    settle(&mut s);
    let mascot = permanent_of(&s, mascot).unwrap();
    let root = s.snapshot();

    until_end_of_turn(
        &mut s,
        mascot,
        Modification::SetCreatureTypes(vec!["Frog".into()]),
    );
    let changed = s.game().characteristics(mascot);
    assert!(changed.has_subtype("Frog"));
    assert!(!changed.has_subtype("Mouse"));
    assert!(!changed.has_subtype("Shapeshifter"));
    assert!(changed.keywords.has(Keyword::Changeling));

    s.restore(&root);
    until_end_of_turn(&mut s, mascot, Modification::LoseAllAbilities);
    let changed = s.game().characteristics(mascot);
    assert!(!changed.keywords.has(Keyword::Changeling));
    assert!(changed.has_subtype("Frog"));
    assert!(changed.has_subtype("Brushwagg"));
}

#[test]
fn hop_to_it_creates_three_rabbits_in_one_batch() {
    let mut s = five_color_setup(&["Hop to It"]);
    cast(&mut s, "Hop to It");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Rabbit Token").len(), 3);
}

#[test]
fn repel_calamity_destroys_a_creature_with_power_or_toughness_four_or_more() {
    let mut s = five_color_setup(&["Repel Calamity", "Gray Ogre", "Craw Wurm"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    cast_owned(&mut s, "Repel Calamity");
    assert_eq!(
        crate::support::inspect::offered_targets(&s),
        vec![Target::Permanent(wurm)]
    );
    assert!(s.choose_target(Target::Permanent(wurm)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Craw Wurm").is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

#[test]
fn stargaze_takes_x_of_the_top_two_x_and_mills_the_rest_for_x_life() {
    let mut s = five_color_setup(&["Stargaze", "Craw Wurm", "Gray Ogre"]);
    let top = pin_top(&mut s, &["Craw Wurm", "Gray Ogre"]);
    cast_owned(&mut s, "Stargaze");
    choose_mode(&mut s, 1);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, top[0]);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Graveyard));
    assert_eq!(s.life(0), 19);
}

fn cast_stargaze(n: usize, x: usize, life: i32, skip: bool) -> (Scenario, Vec<ObjectId>) {
    let mut s = response_priority_setup(&["Stargaze", "Clinquant Skymage"]);
    s.game_mut().skip_trivial = skip;
    s.game_mut().scenario_set_life(PlayerId(0), life);
    s.force_permanent_on_battlefield(0, "Clinquant Skymage");
    let spell = move_to_hand(&mut s, "Stargaze");
    let top = pin_top(
        &mut s,
        &["Island", "Forest", "Plains", "Mountain", "Swamp"][..n],
    );
    for id in library(&s, 0).into_iter().rev().skip(n) {
        move_card(&mut s, id, ZoneType::Exile);
    }
    cast_card(&mut s, spell);
    choose_mode(&mut s, x);
    s.drain_events();
    resolve_top(&mut s);
    (s, top)
}

fn pick_stargaze_card(s: &mut Scenario, available: &mut Vec<ObjectId>, index: usize) {
    let actions: Vec<_> = available
        .iter()
        .map(|&object| Action::SelectCard {
            player: PlayerId(0),
            object,
        })
        .collect();
    assert_eq!(s.action_space().actions, actions);
    select_card(s, available.remove(index));
}

fn assert_stargaze_result(s: &mut Scenario, life: i32, x: u32) {
    assert!(s.game().state.suspended_decision.is_none());
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(s.life(0), life - x as i32);
    assert_eq!(s.game().state.turn.history[0].life_lost, x);
    assert_eq!(s.game().is_game_over(), life == x as i32);
    assert!(Observation::for_player(s.game(), PlayerId(1))
        .opponent
        .known_hand
        .is_empty());
    for event in s.drain_events() {
        match event {
            GameEvent::CardRevealed { .. } | GameEvent::LibrarySearched { .. } => {
                panic!("{event:?}")
            }
            GameEvent::LifeChanged { .. } => assert_ne!(x, 0),
            _ => {}
        }
    }
}

// CR 609.3, 121.5, 704.5a–b. Putting every available card in hand isn't a draw.
#[test]
fn stargaze_puts_a_library_shorter_than_x_all_into_hand_for_x_life() {
    for (n, x, life, first) in [
        (2, 3, 20, 0),
        (2, 3, 20, 1),
        (2, 2, 20, 0),
        (1, 3, 20, 0),
        (0, 3, 20, 0),
        (1, 3, 3, 0),
    ] {
        for skip in [false, true] {
            let (mut s, top) = cast_stargaze(n, x, life, skip);
            let mut remaining = top.clone();
            if n == 2 {
                pick_stargaze_card(&mut s, &mut remaining, first);
            }
            if !skip && !remaining.is_empty() {
                pick_stargaze_card(&mut s, &mut remaining, 0);
            }
            assert_stargaze_result(&mut s, life, x as u32);
            assert!(library(&s, 0).is_empty());
            for id in top {
                assert_eq!(zone_of(&s, id), Some(ZoneType::Hand));
            }
            assert_eq!(counters(&s, permanent_named(&s, "Clinquant Skymage")), 0);
        }
    }
}

// CR 608.2c, 609.3. Look through the last available card, stopping at twice X.
#[test]
fn stargaze_looks_at_a_whole_library_shorter_than_twice_x_for_x_life() {
    for n in 3..=5 {
        let (mut s, top) = cast_stargaze(n, 2, 20, false);
        let (looked, untouched) = top.split_at(n.min(4));
        let mut remaining = looked.to_vec();
        for index in [2, 0] {
            pick_stargaze_card(&mut s, &mut remaining, index);
        }
        assert_stargaze_result(&mut s, 20, 2);
        for id in [top[2], top[0]] {
            assert_eq!(zone_of(&s, id), Some(ZoneType::Hand));
        }
        let other = Observation::for_player(s.game(), PlayerId(1));
        for id in remaining {
            assert_eq!(zone_of(&s, id), Some(ZoneType::Graveyard));
            let current = crate::support::inspect::now(&s, id);
            assert!(other
                .opponent_cards
                .iter()
                .any(|c| c.zone == ZoneType::Graveyard
                    && c.id == s.game().state[current].id.0 as i32));
        }
        assert_eq!(library(&s, 0), untouched);
    }
}

// CR 107.3a, 119.3.
#[test]
fn stargaze_for_zero_touches_nothing_and_loses_no_life() {
    for n in [0, 3] {
        let (mut s, mut top) = cast_stargaze(n, 0, 20, false);
        assert_stargaze_result(&mut s, 20, 0);
        top.reverse();
        assert_eq!(library(&s, 0), top);
    }
}

#[test]
fn stargaze_look_stays_private_across_views_and_replay() {
    for (n, x) in [(2, 3), (3, 2), (5, 2)] {
        let (mut s, top) = cast_stargaze(n, x, 20, false);
        select_card(&mut s, top[1]);
        let looked = &top[..n.min(2 * x)];
        let mine = Observation::for_player(s.game(), PlayerId(0));
        let visible: Vec<_> = mine
            .agent_cards
            .iter()
            .filter(|c| c.zone == ZoneType::Library)
            .map(|c| c.id)
            .collect();
        assert_eq!(visible.len(), looked.len());
        for (position, &id) in looked.iter().enumerate() {
            let card = &s.game().state[id];
            assert!(visible.contains(&(card.id.0 as i32)));
            assert_eq!(
                mine.agent.known_library[&(position as u32)],
                card.definition_id.0
            );
        }
        assert_eq!(mine.agent.known_library.len(), looked.len());
        let mut sampled = s.game().clone();
        sampled.determinize(PlayerId(1), 4012).unwrap();
        for game in [s.game(), &sampled] {
            let other = Observation::for_player(game, PlayerId(1));
            assert!(other.opponent.known_library.is_empty());
            assert!(!other
                .opponent_cards
                .iter()
                .any(|c| c.zone == ZoneType::Library));
            assert!(game
                .state
                .suspended_decision
                .as_ref()
                .unwrap()
                .decision
                .publicly_revealed()
                .is_empty());
        }
        let command = selection_command(&s, top[0]);
        s.assert_exact_restore(|s| {
            s.game_mut().execute_semantic_command(&command).unwrap();
        });
        assert_eq!(s.life(0), 20 - x as i32);
    }
}

/// Cast Cruelclaw's Heist at the opponent, promising the gift or not, and
/// stop with it on the stack.
fn cast_cruelclaws_heist(s: &mut crate::support::game::Scenario, promise: bool) {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, choose, spend_colorless},
    };
    use managym::state::game_object::PlayerId;

    let heist = force_new_card_in_hand(s, 0, "Cruelclaw's Heist");
    cast_card(s, heist);
    choose(s, |a| {
        if promise {
            matches!(a, Action::PayCost { .. })
        } else {
            matches!(a, Action::Decline { .. })
        }
    });
    if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::Player(PlayerId(1))));
    }
    spend_colorless(s);
}

/// CR 702.174b: the gift is drawn before the hand is revealed, so a card the
/// opponent just drew can be taken; the exiled card is castable with any mana.
#[test]
fn cruelclaws_heist_gift_draws_first_then_exiles_a_castable_card() {
    use crate::support::{
        game::{five_color_setup, pin_library_top},
        inspect::{can_cast, hand, zone_of},
        play::{select_card, settle},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Cruelclaw's Heist", "Gray Ogre"]);
    s.game_mut()
        .scenario_clear_hand(managym::state::game_object::PlayerId(1));
    let ogre = pin_library_top(&mut s, 1, &["Gray Ogre"])[0];
    cast_cruelclaws_heist(&mut s, true);
    let observation = managym::agent::observation::Observation::for_player(
        s.game(),
        managym::state::game_object::PlayerId(1),
    );
    let spell = observation
        .stack_objects
        .last()
        .expect("the spell is on the stack");
    assert_eq!(
        spell.gift_recipient,
        Some(s.game().state.players[1].id.0 as i32)
    );
    crate::support::play::resolve_top(&mut s);
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    assert!(hand(&s, 1).is_empty());
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(0, "WWW");
    assert!(can_cast(&s, ogre), "any mana type pays for the exiled card");
}

/// Declining the gift: no draw, and the exiled card cannot be cast.
#[test]
fn cruelclaws_heist_without_the_gift_exiles_with_no_permission() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{can_cast, hand, zone_of},
        play::{resolve_top, select_card, settle},
    };
    use managym::state::{game_object::PlayerId, zone::ZoneType};

    let mut s = five_color_setup(&["Cruelclaw's Heist", "Gray Ogre"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    cast_cruelclaws_heist(&mut s, false);
    resolve_top(&mut s);
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    assert!(hand(&s, 1).is_empty(), "no gift, no draw");
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    assert!(!can_cast(&s, ogre));
}

/// The exiled card keeps its own timing: an Adventurer's creature face is
/// sorcery-speed only, while its instant Adventure is castable at instant
/// speed; both are payable with mana of any type (CR 716.2a).
#[test]
fn cruelclaws_heist_exiled_adventurer_keeps_its_timing_and_casts_either_face() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{now, zone_of},
        play::{cast_profiles, resolve_top, select_card, settle},
    };
    use managym::state::{card::SpellProfile, game_object::PlayerId, zone::ZoneType};

    let mut s = five_color_setup(&["Cruelclaw's Heist", "Murderous Rider", "Gray Ogre"]);
    // Swift End needs a legal target to be offered.
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().scenario_clear_hand(PlayerId(1));
    let adventurer = force_new_card_in_hand(&mut s, 1, "Murderous Rider");
    cast_cruelclaws_heist(&mut s, true);
    resolve_top(&mut s);
    select_card(&mut s, adventurer);
    settle(&mut s);
    let card = now(&s, adventurer);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(0, "WWW");
    let main = cast_profiles(&mut s, card);
    assert!(main.contains(&SpellProfile::Front) && main.contains(&SpellProfile::Adventure));
    s.advance_to_active_step(0, managym::flow::turn::StepKind::BeginningOfCombat);
    s.set_player_mana_pool(0, "WWW");
    let combat = cast_profiles(&mut s, card);
    assert_eq!(
        combat,
        vec![SpellProfile::Adventure],
        "only the instant Adventure is castable outside a sorcery window"
    );
}

/// CR 707.10 + 702.174b: Forking a gifted Heist copies the gift promise, so
/// the copy draws for the player the original promised (the Fork's caster),
/// and the copy's controller exiles from the new target's hand.
#[test]
fn cruelclaws_heist_forked_by_the_gift_recipient_draws_for_the_promised_player() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, pin_library_top},
        inspect::{hand, top_spell, zone_of},
        play::{cast_card, resolve_top, select_card, settle},
    };
    use managym::state::{game_object::PlayerId, zone::ZoneType};

    let mut s = five_color_setup(&["Cruelclaw's Heist", "Gray Ogre", "Fork", "Forest"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    s.game_mut().scenario_clear_hand(PlayerId(0));
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    pin_library_top(&mut s, 1, &["Forest"]);
    cast_cruelclaws_heist(&mut s, true);
    let heist = top_spell(&s).object;
    let fork = force_new_card_in_hand(&mut s, 1, "Fork");
    s.pass_priority();
    cast_card(&mut s, fork);
    assert!(s.choose_target(Target::StackSpell(heist)));
    crate::support::play::pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(
        s.choose_target(Target::Player(PlayerId(0))),
        "the copy may choose a new target opponent"
    );
    resolve_top(&mut s);
    select_card(&mut s, ogre);
    assert_eq!(
        hand(&s, 1).len(),
        1,
        "the copy's gift draws for the promised player before the original resolves"
    );
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), 2, "the original's gift draws again");
}

/// A gifted hand of lands (after the draw) leaves nothing to exile or cast.
#[test]
fn cruelclaws_heist_with_only_lands_exiles_nothing() {
    use crate::support::{
        game::{five_color_setup, pin_library_top},
        inspect::hand,
        play::{resolve_top, settle},
    };
    use managym::state::game_object::PlayerId;

    let mut s = five_color_setup(&["Cruelclaw's Heist", "Gray Ogre"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    pin_library_top(&mut s, 1, &["Forest"]);
    cast_cruelclaws_heist(&mut s, true);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), 1);
    assert_eq!(s.zone_size(1, managym::state::zone::ZoneType::Exile), 0);
}

/// A countered Heist neither draws nor exiles (the gift is part of resolving).
#[test]
fn cruelclaws_heist_countered_gives_no_gift() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{hand, top_spell},
        play::{cast_card, resolve_top},
    };
    use managym::state::{game_object::PlayerId, zone::ZoneType};

    let mut s = five_color_setup(&["Cruelclaw's Heist", "Gray Ogre", "Counterspell"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    cast_cruelclaws_heist(&mut s, true);
    let heist = top_spell(&s).object;
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    s.pass_priority();
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(heist)));
    resolve_top(&mut s);
    assert_eq!(hand(&s, 1).len(), 1, "no card drawn");
    assert_eq!(s.zone_size(1, ZoneType::Exile), 0);
}

/// CR 601.2h, 614.12: Mockingbird may copy a creature whose mana value is at
/// most the mana spent to cast it ({X} included), and keeps flying and Bird.
#[test]
fn mockingbird_copies_only_creatures_within_the_mana_spent() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::permanent_of,
        play::{cast_card, choose_mode, resolve_top},
    };
    use managym::state::card::Keyword;
    let mut s = five_color_unfunded_setup(&["Mockingbird", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Hill Giant");
    let bird = force_new_card_in_hand(&mut s, 0, "Mockingbird");
    s.set_player_mana_pool(0, "2U");
    cast_card(&mut s, bird);
    choose_mode(&mut s, 2); // X = 2: three mana spent in all
    resolve_top(&mut s);
    let offered: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::ChooseTarget { target, .. } => Some(*target),
            _ => None,
        })
        .collect();
    // Mana value 3 fits; Hill Giant's 4 does not.
    assert_eq!(offered, vec![Target::Permanent(ogre)]);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    let copy = s
        .game()
        .characteristics(permanent_of(&s, bird).expect("entered"));
    assert_eq!(copy.name, "Gray Ogre");
    assert!(copy.subtypes.iter().any(|t| t == "Bird"));
    assert!(copy.keywords.has(Keyword::Flying));
}

/// CR 707.9b, 601.2h: put onto the battlefield without being cast, zero mana
/// was spent, so no creature qualifies and Mockingbird stays itself.
#[test]
fn mockingbird_put_onto_the_battlefield_uncast_copies_nothing() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{enter_and_settle, settle},
    };
    let mut s = five_color_unfunded_setup(&["Mockingbird", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let bird = enter_and_settle(&mut s, "Mockingbird");
    settle(&mut s);
    let permanent = crate::support::inspect::permanent_of(&s, bird).expect("entered");
    assert_eq!(s.game().characteristics(permanent).name, "Mockingbird");
}

/// "You may have Mockingbird enter as a copy": declining keeps Mockingbird.
#[test]
fn mockingbird_may_decline_to_copy() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::permanent_of,
        play::{cast_card, choose, choose_mode, resolve_top},
    };
    let mut s = five_color_unfunded_setup(&["Mockingbird", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let bird = force_new_card_in_hand(&mut s, 0, "Mockingbird");
    s.set_player_mana_pool(0, "2U");
    cast_card(&mut s, bird);
    choose_mode(&mut s, 2);
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    let permanent = permanent_of(&s, bird).expect("entered");
    assert_eq!(s.game().characteristics(permanent).name, "Mockingbird");
}

fn thundertrap_trainer_cast(pool: &str, offspring: bool) -> crate::support::game::Scenario {
    let mut s = five_color_unfunded_setup(&["Thundertrap Trainer"]);
    s.set_player_mana_pool(0, pool);
    cast(&mut s, "Thundertrap Trainer");
    if offspring {
        command(&mut s, |a| matches!(a, Action::PayCost { .. }));
    } else {
        command(&mut s, |a| matches!(a, Action::Decline { .. }));
    }
    spend_colorless(&mut s);
    settle(&mut s);
    s
}

#[test]
fn thundertrap_trainer_without_offspring_enters_alone() {
    let s = thundertrap_trainer_cast("5U", false);
    assert_eq!(
        s.battlefield_permanents_named(0, "Thundertrap Trainer")
            .len(),
        1
    );
}

#[test]
fn thundertrap_trainer_offspring_adds_a_one_one_token_copy_for_four_more() {
    let s = thundertrap_trainer_cast("5U", true);
    let trainers = s.battlefield_permanents_named(0, "Thundertrap Trainer");
    assert_eq!(trainers.len(), 2);
    let mut sizes: Vec<_> = trainers
        .iter()
        .map(|&id| s.game().characteristics(id).pt())
        .collect();
    sizes.sort();
    assert_eq!(sizes, [(1, 1), (1, 2)]);
}

#[test]
fn thundertrap_trainer_offspring_needs_the_extra_four() {
    let mut s = five_color_unfunded_setup(&["Thundertrap Trainer"]);
    s.set_player_mana_pool(0, "1U");
    cast(&mut s, "Thundertrap Trainer");
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::PayCost { .. })));
}

/// The offspring cost is paid at most once: one extra token however much mana is left.
#[test]
fn thundertrap_trainer_offspring_is_paid_only_once() {
    let mut s = five_color_unfunded_setup(&["Thundertrap Trainer"]);
    s.set_player_mana_pool(0, "9U");
    cast(&mut s, "Thundertrap Trainer");
    command(&mut s, |a| matches!(a, Action::PayCost { .. }));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Thundertrap Trainer")
            .len(),
        2
    );
}

/// A countered creature spell never enters, so offspring makes no token.
#[test]
fn thundertrap_trainer_countered_with_offspring_makes_no_token() {
    let mut s = five_color_unfunded_setup(&["Thundertrap Trainer", "Counterspell"]);
    s.set_player_mana_pool(0, "5U");
    let trainer = cast(&mut s, "Thundertrap Trainer");
    command(&mut s, |a| matches!(a, Action::PayCost { .. }));
    spend_colorless(&mut s);
    s.set_player_mana_pool(1, "UU");
    crate::support::cards::counter_pending_spell(&mut s, trainer, 1);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Thundertrap Trainer")
        .is_empty());
}

/// The offspring token is created, not cast: a creature-cast trigger fires
/// once for the spell and not again for the token.
#[test]
fn thundertrap_trainer_offspring_token_is_not_cast() {
    let mut s = five_color_unfunded_setup(&["Thundertrap Trainer", "Silk, Web Weaver"]);
    s.force_permanent_on_battlefield(0, "Silk, Web Weaver");
    s.set_player_mana_pool(0, "5U");
    cast(&mut s, "Thundertrap Trainer");
    command(&mut s, |a| matches!(a, Action::PayCost { .. }));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Thundertrap Trainer")
            .len(),
        2
    );
    assert_eq!(
        s.battlefield_permanents_named(0, "Human Citizen Token")
            .len(),
        1
    );
}
