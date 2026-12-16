//! Tests for cards filed in `src/blb.rs`, in card order.

use crate::support::{
    game::{five_color_setup, move_card, move_to_hand, pin_top, response_priority_setup, Scenario},
    inspect::{counters, library, permanent_named, zone_of},
    play::{
        cast, cast_card, cast_owned, choose_mode, resolve_top, select_card, selection_command,
        settle, spend_colorless,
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

/// CR 702.175a: offspring is an optional additional cost; paying it makes a
/// 1/1 token copy as the creature enters, and declining makes none.
#[test]
fn darkstar_augur_offspring_makes_a_one_one_token_copy_only_when_paid() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::permanent,
        play::{cast_card, choose, settle},
    };
    use managym::state::player::ManaPayment;

    for paid in [false, true] {
        let mut s = five_color_unfunded_setup(&["Darkstar Augur"]);
        let augur = force_new_card_in_hand(&mut s, 0, "Darkstar Augur");
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "2BB");
        cast_card(&mut s, augur);
        choose(&mut s, |a| {
            if paid {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        settle(&mut s);
        let bodies = s.battlefield_permanents_named(0, "Darkstar Augur");
        assert_eq!(bodies.len(), if paid { 2 } else { 1 });
        let mut sizes: Vec<_> = bodies
            .iter()
            .map(|&id| {
                let c = s.game().characteristics(id);
                (c.power, c.toughness)
            })
            .collect();
        sizes.sort();
        assert_eq!(
            sizes,
            if paid {
                vec![(1, 1), (2, 3)]
            } else {
                vec![(2, 3)]
            }
        );
        let _ = permanent(&s, bodies[0]);
    }
}

/// CR 115.1, 603.3d: Pawpatch Recruit's trigger puts its counter on a
/// creature other than the one that became the target.
#[test]
fn pawpatch_recruit_never_targets_the_creature_that_became_the_target() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::counters,
        play::{cast_card, settle},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_setup(&[
        "Pawpatch Recruit",
        "Gray Ogre",
        "Gnarled Professor",
        "Unsummon",
        "Savor",
    ]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let recruit = s.force_permanent_on_battlefield(0, "Pawpatch Recruit");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let professor = s.force_permanent_on_battlefield(0, "Gnarled Professor");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let bounce = force_new_card_in_hand(&mut s, 1, "Unsummon");
    cast(&mut s, "Savor");
    assert!(s.choose_target(Target::Permanent(foe)));
    s.pass_priority();
    s.set_player_mana_pool(1, "U");
    cast_card(&mut s, bounce);
    assert!(s.choose_target(Target::Permanent(ogre)));
    let offered: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::ChooseTarget { target, .. } => Some(*target),
            _ => None,
        })
        .collect();
    assert!(
        offered.contains(&Target::Permanent(recruit)),
        "{offered:?} {:?}",
        s.action_space()
    );
    assert!(
        offered.contains(&Target::Permanent(professor)),
        "{offered:?}"
    );
    assert!(!offered.contains(&Target::Permanent(ogre)), "{offered:?}");
    assert!(s.choose_target(Target::Permanent(professor)));
    settle(&mut s);
    assert_eq!(counters(&s, professor), 1);
    assert_eq!(counters(&s, recruit), 0);
}

/// XMage `PawpatchRecruitTest::testCopiedTriggerAbility`: one opposing spell
/// targeting two of your creatures triggers Pawpatch Recruit once per target,
/// each excluding its own creature.
#[test]
fn pawpatch_recruit_triggers_once_for_each_creature_a_spell_targets() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::counters,
        play::{cast_card, settle},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_setup(&[
        "Pawpatch Recruit",
        "Gray Ogre",
        "Gnarled Professor",
        "Twin Bolt",
        "Savor",
    ]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let recruit = s.force_permanent_on_battlefield(0, "Pawpatch Recruit");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let professor = s.force_permanent_on_battlefield(0, "Gnarled Professor");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let arc = force_new_card_in_hand(&mut s, 1, "Twin Bolt");
    cast(&mut s, "Savor");
    assert!(s.choose_target(Target::Permanent(foe)));
    s.pass_priority();
    s.set_player_mana_pool(1, "1R");
    cast_card(&mut s, arc);
    assert!(s.choose_target(Target::Permanent(recruit)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    let order = s.action_space();
    assert_eq!(
        order.kind,
        managym::agent::action::ActionSpaceKind::OrderTriggers
    );
    assert_eq!(order.actions.len(), 2, "one trigger per targeted creature");
    s.step_action(0);
    while s.choose_target(Target::Permanent(professor)) {}
    assert_eq!(
        s.game().state.stack_objects.len(),
        4,
        "Savor, Twin Bolt, two triggers"
    );
    settle(&mut s);
    assert_eq!(counters(&s, professor), 2);
}

/// Pawpatch Recruit ruling: with no other creature to receive the counter,
/// the trigger has no legal target and is removed from the stack.
#[test]
fn pawpatch_recruit_trigger_is_removed_when_the_targeted_creature_is_alone() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, settle},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_setup(&["Pawpatch Recruit", "Gray Ogre", "Unsummon", "Savor"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let recruit = s.force_permanent_on_battlefield(0, "Pawpatch Recruit");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let bounce = force_new_card_in_hand(&mut s, 1, "Unsummon");
    cast(&mut s, "Savor");
    assert!(s.choose_target(Target::Permanent(foe)));
    s.pass_priority();
    s.set_player_mana_pool(1, "U");
    cast_card(&mut s, bounce);
    assert!(s.choose_target(Target::Permanent(recruit)));
    assert_eq!(
        s.game().state.stack_objects.len(),
        2,
        "no trigger was put on the stack"
    );
    settle(&mut s);
    assert!(
        s.game().state.permanents[recruit].is_none(),
        "Unsummon returned it"
    );
    assert!(s.game().state.stack_objects.is_empty());
}

/// Pawpatch Recruit ruling: a spell that targets a single creature you control
/// more than once (Magma Opus damage and tap) triggers it only once.
#[test]
fn pawpatch_recruit_triggers_once_when_one_spell_targets_a_creature_twice() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::counters,
        play::{cast_card, choose, settle},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_setup(&[
        "Pawpatch Recruit",
        "Gray Ogre",
        "Hill Giant",
        "Magma Opus",
        "Savor",
    ]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let recruit = s.force_permanent_on_battlefield(0, "Pawpatch Recruit");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let opus = force_new_card_in_hand(&mut s, 1, "Magma Opus");
    cast(&mut s, "Savor");
    assert!(s.choose_target(Target::Permanent(foe)));
    s.pass_priority();
    s.set_player_mana_pool(1, "7UR");
    cast_card(&mut s, opus);
    assert!(s.choose_target(Target::Permanent(giant)));
    assert!(s.choose_target(Target::Permanent(recruit)));
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 3, .. }));
    assert!(s.choose_target(Target::Permanent(recruit)));
    assert!(s.choose_target(Target::Permanent(foe)));
    crate::support::play::pay_rest(&mut s);
    // The Giant (damage) and the Recruit (damage and tap) each trigger once.
    let order = s.action_space();
    assert_eq!(
        order.kind,
        managym::agent::action::ActionSpaceKind::OrderTriggers
    );
    assert_eq!(
        order.actions.len(),
        2,
        "Recruit is targeted twice, triggers once"
    );
    s.step_action(0);
    while s.choose_target(Target::Permanent(giant)) {}
    settle(&mut s);
    assert_eq!(counters(&s, giant), 1);
}

fn class_level(
    s: &crate::support::game::Scenario,
    class: managym::state::game_object::PermanentId,
) -> u8 {
    s.game()
        .class_level(crate::support::inspect::card_of(s, class))
}

/// CR 717.2a: pay for the next level as a sorcery and let it resolve.
fn level_up(
    s: &mut crate::support::game::Scenario,
    class: managym::state::game_object::PermanentId,
    mana: &str,
) {
    let index = usize::from(class_level(s, class)) - 1;
    s.set_player_mana_pool(0, mana);
    crate::support::play::activate(s, class, index);
    settle(s);
}

#[test]
fn stormchasers_talent_otter_then_recovers_a_spell_at_two_and_makes_otters_at_three() {
    use crate::support::{game::plant_in_graveyard, inspect::zone_of};
    let mut s = five_color_setup(&["Stormchaser's Talent", "Opt", "Shock"]);
    let spell = plant_in_graveyard(&mut s, 0, "Shock");
    crate::support::play::enter_and_settle(&mut s, "Stormchaser's Talent");
    let class = permanent_named(&s, "Stormchaser's Talent");
    assert_eq!(s.battlefield_permanents_named(0, "Otter Token").len(), 1);
    let otter = permanent_named(&s, "Otter Token");
    assert_eq!(s.game().characteristics(otter).pt(), (1, 1));
    level_up(&mut s, class, "3U");
    assert_eq!(class_level(&s, class), 2);
    assert_eq!(
        zone_of(&s, spell),
        Some(managym::state::zone::ZoneType::Hand)
    );
    level_up(&mut s, class, "5U");
    assert_eq!(class_level(&s, class), 3);
    s.set_player_mana_pool(0, "U");
    cast(&mut s, "Opt");
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Otter Token").len(), 2);
}

#[test]
fn hunters_talent_bites_on_entering_and_draws_at_the_end_step_only_with_a_four_power_creature() {
    use crate::support::play::{enter_until_target, pass_until};
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};
    let mut s = five_color_setup(&["Hunter's Talent", "Gray Ogre", "Savannah Lions"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Savannah Lions");
    enter_until_target(&mut s, "Hunter's Talent");
    assert!(s.choose_target(Target::Permanent(ogre)));
    assert!(s.battlefield_permanents_named(1, "Savannah Lions").len() == 1);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    let lions = s.battlefield_permanents_named(1, "Savannah Lions")[0];
    assert!(s.choose_target(Target::Permanent(lions)));
    settle(&mut s);
    assert!(
        s.battlefield_permanents_named(1, "Savannah Lions")
            .is_empty(),
        "3 damage kills the lions"
    );
    let class = permanent_named(&s, "Hunter's Talent");
    level_up(&mut s, class, "1G");
    level_up(&mut s, class, "3G");
    assert_eq!(class_level(&s, class), 3);
    let hand = s.game().state.zones.size(
        managym::state::zone::ZoneType::Hand,
        managym::state::game_object::PlayerId(0),
    );
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    let after = s.game().state.zones.size(
        managym::state::zone::ZoneType::Hand,
        managym::state::game_object::PlayerId(0),
    );
    assert_eq!(after, hand, "a 3-power creature is not enough");
}

#[test]
fn hunters_talent_level_three_draws_at_the_end_step_with_a_four_power_creature() {
    use crate::support::game::set_counters;
    use managym::{
        flow::turn::StepKind,
        state::{game_object::PlayerId, permanent::CounterKind, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Hunter's Talent", "Gray Ogre"]);
    let class = s.force_permanent_on_battlefield(0, "Hunter's Talent");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    level_up(&mut s, class, "1G");
    level_up(&mut s, class, "3G");
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 2);
    let hand = s.game().state.zones.size(ZoneType::Hand, PlayerId(0));
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(
        s.game().state.zones.size(ZoneType::Hand, PlayerId(0)),
        hand + 1
    );
}

#[test]
fn scavengers_talent_makes_one_food_per_turn_and_mills_on_sacrifice_at_level_two() {
    use crate::support::play::activate_first;
    use managym::state::{game_object::PlayerId, zone::ZoneType};
    let mut s = five_color_setup(&["Scavenger's Talent", "Gray Ogre"]);
    let class = s.force_permanent_on_battlefield(0, "Scavenger's Talent");
    for _ in 0..2 {
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let object = crate::support::inspect::card_of(&s, ogre);
        crate::support::play::move_and_settle(&mut s, object, ZoneType::Graveyard);
    }
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
    level_up(&mut s, class, "1B");
    let food = permanent_named(&s, "Food Token");
    let library = s.game().state.zones.size(ZoneType::Library, PlayerId(1));
    s.set_player_mana_pool(0, "2");
    activate_first(&mut s, food);
    crate::support::play::target_opponent(&mut s);
    settle(&mut s);
    assert_eq!(
        s.game().state.zones.size(ZoneType::Library, PlayerId(1)),
        library - 2
    );
}

#[test]
fn scavengers_talent_level_three_sacrifices_three_others_and_returns_a_creature_with_finality() {
    use crate::support::{game::plant_in_graveyard, play::choose};
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};
    let mut s = five_color_setup(&["Scavenger's Talent", "Gray Ogre", "Savannah Lions"]);
    let class = s.force_permanent_on_battlefield(0, "Scavenger's Talent");
    let ogres: Vec<_> = (0..3)
        .map(|_| s.force_permanent_on_battlefield(0, "Gray Ogre"))
        .collect();
    let dead = plant_in_graveyard(&mut s, 0, "Savannah Lions");
    level_up(&mut s, class, "1B");
    level_up(&mut s, class, "2B");
    s.advance_to_active_step(0, StepKind::End);
    s.pass_priority();
    s.pass_priority();
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    for _ in 0..3 {
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    }
    crate::support::play::select_card(&mut s, dead);
    settle(&mut s);
    for ogre in ogres {
        assert!(s.game().state.permanents[ogre].is_none(), "sacrificed");
    }
    assert!(s.game().state.permanents[class].is_some());
    let lions = permanent_named(&s, "Savannah Lions");
    assert_eq!(
        crate::support::inspect::counters_of(&s, lions, CounterKind::Finality),
        1
    );
}

fn hand_size(s: &crate::support::game::Scenario, player: usize) -> usize {
    s.game().state.zones.size(
        managym::state::zone::ZoneType::Hand,
        managym::state::game_object::PlayerId(player),
    )
}

#[test]
fn bandits_talent_opponent_discards_one_nonland_or_two_cards() {
    use crate::support::{
        game::{clear_hand, force_new_card_in_hand},
        play::{enter_and_settle, pass_until, select_card},
    };
    let mut s = five_color_setup(&["Bandit's Talent", "Gray Ogre", "Mountain"]);
    clear_hand(&mut s, 1);
    let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    force_new_card_in_hand(&mut s, 1, "Mountain");
    force_new_card_in_hand(&mut s, 1, "Mountain");
    let class = crate::support::inspect::library_card(&s, 0, "Bandit's Talent");
    crate::support::game::move_card(&mut s, class, managym::state::zone::ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::LookAndSelect,
    );
    assert_eq!(
        s.action_space().player,
        Some(managym::state::game_object::PlayerId(1))
    );
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(hand_size(&s, 1), 2, "one nonland card satisfies the cost");

    let mut s = five_color_setup(&["Bandit's Talent", "Mountain"]);
    clear_hand(&mut s, 1);
    for _ in 0..3 {
        force_new_card_in_hand(&mut s, 1, "Mountain");
    }
    enter_and_settle(&mut s, "Bandit's Talent");
    settle(&mut s);
    assert_eq!(hand_size(&s, 1), 1, "no nonland card: discard two");
}

#[test]
fn bandits_talent_level_two_drains_an_opponent_with_one_or_fewer_cards_at_their_upkeep() {
    use crate::support::game::{clear_hand, force_new_card_in_hand};
    use managym::flow::turn::StepKind;
    for (cards, loses) in [(1, true), (2, false)] {
        let mut s = five_color_setup(&["Bandit's Talent", "Mountain"]);
        let class = s.force_permanent_on_battlefield(0, "Bandit's Talent");
        level_up(&mut s, class, "B");
        clear_hand(&mut s, 1);
        for _ in 0..cards {
            force_new_card_in_hand(&mut s, 1, "Mountain");
        }
        let life = s.life(1);
        s.advance_to_active_step(1, StepKind::Upkeep);
        settle(&mut s);
        assert_eq!(
            s.life(1),
            if loses { life - 2 } else { life },
            "{cards} cards"
        );
    }
}

#[test]
fn bandits_talent_level_three_draws_an_extra_card_when_the_opponent_has_one_or_fewer() {
    use crate::support::game::{clear_hand, force_new_card_in_hand};
    use managym::flow::turn::StepKind;
    for (cards, extra) in [(1, 1), (2, 0)] {
        let mut s = five_color_setup(&["Bandit's Talent", "Mountain"]);
        let class = s.force_permanent_on_battlefield(0, "Bandit's Talent");
        level_up(&mut s, class, "B");
        level_up(&mut s, class, "3B");
        s.advance_to_active_step(1, StepKind::End);
        s.advance_to_active_step(0, StepKind::Upkeep);
        clear_hand(&mut s, 1);
        for _ in 0..cards {
            force_new_card_in_hand(&mut s, 1, "Mountain");
        }
        let hand = hand_size(&s, 0);
        s.advance_to_active_step(0, StepKind::Draw);
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::Main);
        assert_eq!(hand_size(&s, 0), hand + 1 + extra, "{cards} cards");
    }
}

#[test]
fn maha_sets_opponent_base_toughness_before_counters_and_spares_its_own_side() {
    use crate::support::game::set_counters;
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Maha, Its Feathers Night", "Gray Ogre", "Savannah Lions"]);
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let mine = s.force_permanent_on_battlefield(0, "Savannah Lions");
    assert_eq!(s.game().characteristics(theirs).pt(), (2, 2));
    s.force_permanent_on_battlefield(0, "Maha, Its Feathers Night");
    assert_eq!(
        s.game().characteristics(theirs).pt(),
        (2, 1),
        "power is kept"
    );
    assert_eq!(s.game().characteristics(mine).pt(), (2, 1));
    set_counters(&mut s, theirs, CounterKind::PlusOnePlusOne, 2);
    assert_eq!(
        s.game().characteristics(theirs).pt(),
        (4, 3),
        "base 1 + counters"
    );
}

/// XMage `PawpatchRecruitTest::testCopiedTriggerAbility`: when Delney makes
/// the trigger happen twice, each instance still excludes the creature that
/// became the target (CR 603.2d, 115.1).
#[test]
fn pawpatch_recruit_extra_trigger_instances_each_exclude_the_targeted_creature() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::counters,
        play::{cast_card, settle},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_setup(&[
        "Pawpatch Recruit",
        "Delney, Streetwise Lookout",
        "Gray Ogre",
        "Gnarled Professor",
        "Unsummon",
        "Savor",
    ]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let recruit = s.force_permanent_on_battlefield(0, "Pawpatch Recruit");
    s.force_permanent_on_battlefield(0, "Delney, Streetwise Lookout");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let professor = s.force_permanent_on_battlefield(0, "Gnarled Professor");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let bounce = force_new_card_in_hand(&mut s, 1, "Unsummon");
    cast(&mut s, "Savor");
    assert!(s.choose_target(Target::Permanent(foe)));
    s.pass_priority();
    s.set_player_mana_pool(1, "U");
    cast_card(&mut s, bounce);
    assert!(s.choose_target(Target::Permanent(ogre)));
    while s.action_space().kind == managym::agent::action::ActionSpaceKind::OrderTriggers {
        s.step_action(0);
    }
    for _ in 0..2 {
        let offered: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::ChooseTarget { target, .. } => Some(*target),
                _ => None,
            })
            .collect();
        assert!(!offered.contains(&Target::Permanent(ogre)), "{offered:?}");
        assert!(
            offered.contains(&Target::Permanent(professor)),
            "{offered:?}"
        );
        assert!(s.choose_target(Target::Permanent(professor)));
    }
    settle(&mut s);
    assert_eq!(counters(&s, professor), 2);
    assert_eq!(counters(&s, recruit), 0);
}

/// Offspring ruling: a countered creature spell never reaches the
/// battlefield, so the offspring trigger never happens and no token appears.
#[test]
fn darkstar_augur_countered_with_offspring_paid_makes_no_token() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, choose, settle},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_unfunded_setup(&["Darkstar Augur", "Essence Scatter"]);
    let augur = force_new_card_in_hand(&mut s, 0, "Darkstar Augur");
    let scatter = force_new_card_in_hand(&mut s, 1, "Essence Scatter");
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.set_player_mana_pool(0, "2BB");
    cast_card(&mut s, augur);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    s.pass_priority();
    s.set_player_mana_pool(1, "1U");
    cast_card(&mut s, scatter);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Darkstar Augur")
        .is_empty());
}

/// Offspring rulings: the token is a copy that enters (its "enters" abilities
/// trigger) but is never cast, and the cost is paid at most once.
#[test]
fn darkstar_augur_offspring_token_enters_without_being_cast() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, choose, settle},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_unfunded_setup(&["Darkstar Augur"]);
    let augur = force_new_card_in_hand(&mut s, 0, "Darkstar Augur");
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "2BB");
    cast_card(&mut s, augur);
    let offered_pay = s
        .action_space()
        .actions
        .iter()
        .filter(|a| matches!(a, Action::PayCost { .. }))
        .count();
    assert_eq!(offered_pay, 1, "offspring is offered once, not per copy");
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    let bodies = s.battlefield_permanents_named(0, "Darkstar Augur");
    assert_eq!(bodies.len(), 2);
    let casts: u32 = (0..2)
        .map(|p| {
            s.game().state.turn.count(
                managym::state::game_object::PlayerId(p),
                managym::state::ability::HistoryTurn::ThisTurn,
                managym::state::ability::TurnCount::SpellsCast,
            )
        })
        .sum();
    assert_eq!(casts, 1, "only the original spell was cast");
}

/// Offspring ruling: if the creature leaves the battlefield before the
/// offspring ability resolves, the token copy is still created.
#[test]
fn darkstar_augur_token_is_made_even_if_the_original_dies_first() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, choose, settle},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_unfunded_setup(&["Darkstar Augur", "Lightning Bolt"]);
    let augur = force_new_card_in_hand(&mut s, 0, "Darkstar Augur");
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.set_player_mana_pool(0, "2BB");
    cast_card(&mut s, augur);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    s.pass_priority();
    s.pass_priority();
    s.pass_priority();
    let original = s.battlefield_permanents_named(0, "Darkstar Augur");
    assert_eq!(original.len(), 1, "offspring trigger is still on the stack");
    s.set_player_mana_pool(1, "R");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(original[0])));
    settle(&mut s);
    let bodies = s.battlefield_permanents_named(0, "Darkstar Augur");
    assert_eq!(bodies.len(), 1);
    let c = s.game().characteristics(bodies[0]);
    assert_eq!((c.power, c.toughness), (1, 1));
}

/// Offspring rulings: when the original creature is copying something else as
/// the offspring ability resolves, the token enters as that copy except it is
/// 1/1, and the copied creature's "enters" abilities trigger for the token.
#[test]
fn darkstar_augur_token_copies_what_the_original_is_copying_and_its_enters_trigger_fires() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, choose, settle},
    };
    use managym::state::{player::ManaPayment, zone::ZoneType};

    let mut s = five_color_unfunded_setup(&["Darkstar Augur", "Mirrorform", "Mistmeadow Council"]);
    let council = s.force_permanent_on_battlefield(1, "Mistmeadow Council");
    let augur = force_new_card_in_hand(&mut s, 0, "Darkstar Augur");
    let mirror = force_new_card_in_hand(&mut s, 0, "Mirrorform");
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.set_player_mana_pool(0, "2BB");
    cast_card(&mut s, augur);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    s.pass_priority();
    s.pass_priority();
    assert_eq!(
        s.battlefield_permanents_named(0, "Darkstar Augur").len(),
        1,
        "the offspring trigger is on the stack above the entered original"
    );
    s.set_player_mana_pool(0, "4UU");
    cast_card(&mut s, mirror);
    assert!(s.choose_target(Target::Permanent(council)));
    let hand = s.zone_size(0, ZoneType::Hand);
    settle(&mut s);
    let copies = s.battlefield_permanents_named(0, "Mistmeadow Council");
    assert_eq!(
        copies.len(),
        2,
        "the original and its token are both Councils"
    );
    let mut sizes: Vec<_> = copies
        .iter()
        .map(|&id| {
            let c = s.game().characteristics(id);
            (c.power, c.toughness)
        })
        .collect();
    sizes.sort();
    assert_eq!(sizes[0], (1, 1), "the token is 1/1");
    assert_ne!(sizes[1], (1, 1));
    assert!(s
        .battlefield_permanents_named(0, "Darkstar Augur")
        .is_empty());
    assert_eq!(
        s.zone_size(0, ZoneType::Hand),
        hand + 1,
        "the token's copied \"enters\" draw triggered"
    );
}

/// Pass priority until exactly one stack object has resolved.
fn resolve_top_of_stack(s: &mut crate::support::game::Scenario) {
    let before = s.game().state.stack_objects.len();
    for _ in 0..4 {
        if s.game().state.stack_objects.len() < before {
            return;
        }
        s.pass_priority();
    }
    panic!("the top of the stack never resolved");
}

/// CR 603.3b, 608.1: Pawpatch Recruit's trigger goes on the stack above the
/// spell that targeted a creature and resolves first.
#[test]
fn pawpatch_recruit_trigger_resolves_before_the_spell_that_caused_it() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::counters,
        play::{cast_card, settle},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_setup(&[
        "Pawpatch Recruit",
        "Gray Ogre",
        "Gnarled Professor",
        "Unsummon",
        "Savor",
    ]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(0, "Pawpatch Recruit");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let professor = s.force_permanent_on_battlefield(0, "Gnarled Professor");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let bounce = force_new_card_in_hand(&mut s, 1, "Unsummon");
    cast(&mut s, "Savor");
    assert!(s.choose_target(Target::Permanent(foe)));
    s.pass_priority();
    s.set_player_mana_pool(1, "U");
    cast_card(&mut s, bounce);
    assert!(s.choose_target(Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(professor)));
    assert_eq!(s.game().state.stack_objects.len(), 3);
    resolve_top_of_stack(&mut s);
    assert_eq!(counters(&s, professor), 1, "the trigger resolved");
    assert!(
        s.game().state.permanents[ogre].is_some(),
        "Unsummon is still on the stack"
    );
    assert_eq!(s.game().state.stack_objects.len(), 2);
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_none());
}

/// CR 603.3b: Stormchaser's Talent's level 3 trigger resolves before the
/// instant or sorcery that caused it.
#[test]
fn stormchasers_talent_level_three_otter_arrives_before_the_spell_resolves() {
    let mut s = five_color_setup(&["Stormchaser's Talent", "Opt"]);
    let class = s.force_permanent_on_battlefield(0, "Stormchaser's Talent");
    level_up(&mut s, class, "3U");
    level_up(&mut s, class, "5U");
    s.set_player_mana_pool(0, "U");
    cast(&mut s, "Opt");
    assert_eq!(s.game().state.stack_objects.len(), 2);
    assert!(s.battlefield_permanents_named(0, "Otter Token").is_empty());
    resolve_top_of_stack(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Otter Token").len(), 1);
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "Opt is still waiting"
    );
    settle(&mut s);
}

/// CR 608.2b: if either of Hunter's Talent's targets is illegal on
/// resolution, the bite deals no damage.
#[test]
fn hunters_talent_deals_no_damage_when_its_creature_is_gone_on_resolution() {
    use crate::support::play::{enter_until_target, pass_until};
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};
    let mut s = five_color_setup(&["Hunter's Talent", "Gray Ogre", "Savannah Lions"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
    enter_until_target(&mut s, "Hunter's Talent");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(lions)));
    let object = crate::support::inspect::card_of(&s, ogre);
    crate::support::game::move_card(&mut s, object, ZoneType::Graveyard);
    settle(&mut s);
    assert!(
        s.game().state.permanents[lions].is_some(),
        "an illegal first target means no damage"
    );
}

/// CR 603.3b: Scavenger's Talent's sacrifice trigger resolves before the
/// ability whose cost sacrificed the permanent.
#[test]
fn scavengers_talent_mill_resolves_before_the_ability_that_sacrificed() {
    use crate::support::play::activate_first;
    use managym::state::{game_object::PlayerId, zone::ZoneType};
    let mut s = five_color_setup(&["Scavenger's Talent", "Gray Ogre"]);
    let class = s.force_permanent_on_battlefield(0, "Scavenger's Talent");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let object = crate::support::inspect::card_of(&s, ogre);
    crate::support::play::move_and_settle(&mut s, object, ZoneType::Graveyard);
    level_up(&mut s, class, "1B");
    let food = permanent_named(&s, "Food Token");
    let library = s.game().state.zones.size(ZoneType::Library, PlayerId(1));
    let life = s.life(0);
    s.set_player_mana_pool(0, "2");
    activate_first(&mut s, food);
    crate::support::play::target_opponent(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    resolve_top_of_stack(&mut s);
    assert_eq!(
        s.game().state.zones.size(ZoneType::Library, PlayerId(1)),
        library - 2
    );
    assert_eq!(s.life(0), life, "the Food ability has not resolved yet");
    settle(&mut s);
    assert_eq!(s.life(0), life + 3);
}

mod emberheart_challenger {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, pin_top, Scenario},
        inspect::{top_spell, zone_of},
        play::{cast, cast_card, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{
            game_object::{ObjectId, PermanentId, PlayerId, Target},
            zone::ZoneType,
        },
    };

    const NAME: &str = "Emberheart Challenger";

    /// Seat 0 controls the Challenger; the two pinned top cards stand for
    /// "exile the top card" of seat 0's library.
    fn setup() -> (Scenario, PermanentId, Vec<ObjectId>) {
        let mut s = five_color_setup(&[
            NAME,
            "Giant Growth",
            "Act of Treason",
            "Redirect",
            "Gray Ogre",
            "Craw Wurm",
        ]);
        let challenger = s.force_permanent_on_battlefield(0, NAME);
        let top = pin_top(&mut s, &["Craw Wurm", "Gray Ogre", "Craw Wurm"]);
        (s, challenger, top)
    }

    fn pump(s: &mut Scenario, target: PermanentId) {
        cast(s, "Giant Growth");
        assert!(s.choose_target(Target::Permanent(target)));
        settle(s);
    }

    fn exiled(s: &Scenario, card: ObjectId) -> bool {
        zone_of(s, card) == Some(ZoneType::Exile)
    }

    /// Give `player` priority with the stack nonempty, then have them cast
    /// `name` at `target` in response.
    fn respond_at(s: &mut Scenario, player: usize, name: &str, target: PermanentId) {
        s.advance_until(
            |s| {
                s.action_space().kind == ActionSpaceKind::Priority
                    && s.action_space().player == Some(PlayerId(player))
            },
            "no priority".into(),
        );
        let card = force_new_card_in_hand(s, player, name);
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(s, card);
        assert!(s.choose_target(Target::Permanent(target)));
    }

    /// XMage ValiantTest: only the first spell or ability its controller
    /// targets it with each turn triggers it (CR 603.2).
    #[test]
    fn first_own_targeting_triggers_and_the_second_does_not() {
        let (mut s, challenger, top) = setup();
        pump(&mut s, challenger);
        assert!(exiled(&s, top[0]), "first targeting exiles the top card");
        pump(&mut s, challenger);
        assert!(
            !exiled(&s, top[1]),
            "second targeting this turn does nothing"
        );
        assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Library));
    }

    /// Prowess: a noncreature spell cast adds +1/+1 on top of Giant Growth.
    #[test]
    fn prowess_grows_it_for_each_noncreature_spell() {
        let (mut s, challenger, _top) = setup();
        pump(&mut s, challenger);
        assert_eq!(
            crate::support::inspect::observed(&s, challenger).power,
            2 + 3 + 1
        );
    }

    /// The count resets each turn.
    #[test]
    fn it_triggers_again_on_a_later_turn() {
        let (mut s, challenger, top) = setup();
        pump(&mut s, challenger);
        assert!(exiled(&s, top[0]));
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "1G");
        pump(&mut s, challenger);
        // The draw step took the next card; Valiant exiled the one below it.
        assert!(exiled(&s, top[2]));
    }

    /// An opponent's spell never triggers Valiant and does not use up the
    /// first time for its controller.
    #[test]
    fn an_opponents_targeting_neither_triggers_nor_counts() {
        let (mut s, challenger, top) = setup();
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Giant Growth");
        assert!(s.choose_target(Target::Permanent(ogre)));
        respond_at(&mut s, 1, "Giant Growth", challenger);
        settle(&mut s);
        assert!(!exiled(&s, top[0]), "an opponent's spell does not trigger");
        pump(&mut s, challenger);
        assert!(
            exiled(&s, top[0]),
            "its controller's first targeting still does"
        );
    }

    /// Ruling: Valiant triggers and resolves before the spell that caused it.
    #[test]
    fn valiant_resolves_before_the_spell_that_targeted() {
        let (mut s, challenger, top) = setup();
        cast(&mut s, "Giant Growth");
        assert!(s.choose_target(Target::Permanent(challenger)));
        while s.action_space().kind == ActionSpaceKind::OrderTriggers {
            s.step_action(0);
        }
        assert_eq!(
            s.game().state.stack_objects.len(),
            3,
            "spell, Valiant and prowess"
        );
        assert!(!exiled(&s, top[0]));
        for _ in 0..4 {
            s.pass_priority();
        }
        assert!(exiled(&s, top[0]));
        assert_eq!(top_spell(&s).controller, PlayerId(0), "Giant Growth waits");
        assert_eq!(s.game().characteristics(challenger).pt(), (3, 3));
        settle(&mut s);
        assert_eq!(s.game().characteristics(challenger).pt(), (6, 6));
    }

    /// XMage ValiantTest: targeting recorded before a control change counts
    /// for the new controller, so stealing then targeting does not trigger.
    #[test]
    fn the_new_controllers_earlier_targeting_counts() {
        let mut s = five_color_setup(&[
            NAME,
            "Giant Growth",
            "Act of Treason",
            "Gray Ogre",
            "Craw Wurm",
        ]);
        let challenger = s.force_permanent_on_battlefield(1, NAME);
        let top = pin_top(&mut s, &["Craw Wurm", "Gray Ogre"]);
        cast(&mut s, "Act of Treason");
        assert!(s.choose_target(Target::Permanent(challenger)));
        settle(&mut s);
        assert_eq!(
            s.game().state.permanents[challenger]
                .as_ref()
                .unwrap()
                .controller,
            PlayerId(0)
        );
        assert!(
            !exiled(&s, top[0]),
            "seat 0 targeted a creature seat 1 controlled"
        );
        pump(&mut s, challenger);
        assert!(!exiled(&s, top[0]), "seat 0 already targeted it this turn");
    }

    fn exiled_from(s: &Scenario, seat: usize) -> usize {
        s.game()
            .state
            .zones
            .zone_objects(ZoneType::Exile, PlayerId(seat))
            .len()
    }

    /// XMage ValiantTest: the previous controller's trigger does not reset the
    /// count; the thief's Act of Treason is already its first targeting, so
    /// neither it nor the thief's later spell triggers Valiant.
    #[test]
    fn a_thiefs_act_of_treason_is_its_first_targeting_so_the_follow_up_does_not_trigger() {
        let (mut s, challenger, top) = setup();
        pump(&mut s, challenger);
        assert!(exiled(&s, top[0]), "the first controller's targeting");
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(1, "2R");
        let treason = force_new_card_in_hand(&mut s, 1, "Act of Treason");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, treason);
        assert!(s.choose_target(Target::Permanent(challenger)));
        settle(&mut s);
        assert_eq!(exiled_from(&s, 1), 0, "the thief's spell never triggers");
        s.set_player_mana_pool(1, "1G");
        let growth = force_new_card_in_hand(&mut s, 1, "Giant Growth");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, growth);
        assert!(s.choose_target(Target::Permanent(challenger)));
        settle(&mut s);
        assert_eq!(
            exiled_from(&s, 1),
            0,
            "Act of Treason was the first targeting"
        );
    }

    /// XMage ValiantTest: targeting while the Challenger has lost its
    /// abilities is still remembered, so no later targeting triggers it
    /// (CR 603.2 reads the turn's event history).
    #[test]
    fn targeting_while_stripped_of_abilities_still_counts() {
        let mut s = five_color_setup(&[
            NAME,
            "Giant Growth",
            "Witness Protection",
            "Disenchant",
            "Gray Ogre",
            "Craw Wurm",
        ]);
        let challenger = s.force_permanent_on_battlefield(0, NAME);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let top = pin_top(&mut s, &["Craw Wurm", "Gray Ogre", "Craw Wurm"]);
        s.advance_to_active_step(1, StepKind::Main);
        let aura = force_new_card_in_hand(&mut s, 1, "Witness Protection");
        s.set_player_mana_pool(1, "U");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, aura);
        assert!(s.choose_target(Target::Permanent(challenger)));
        settle(&mut s);
        assert_eq!(
            s.game().characteristics(challenger).name,
            "Legitimate Businessperson"
        );
        // Seat 1 casts a spell so seat 0 may respond at instant speed.
        let respond = |s: &mut Scenario, spell: &str, target: PermanentId| {
            s.set_player_mana_pool(1, "1G");
            let card = force_new_card_in_hand(s, 1, "Giant Growth");
            s.game_mut().scenario_refresh_priority().unwrap();
            cast_card(s, card);
            assert!(s.choose_target(Target::Permanent(ogre)));
            s.set_player_mana_pool(0, "1W1G");
            respond_at(s, 0, spell, target);
            settle(s);
        };
        respond(&mut s, "Giant Growth", challenger);
        assert!(!exiled(&s, top[0]), "no abilities, no Valiant");
        let witness = s.battlefield_permanents_named(1, "Witness Protection")[0];
        respond(&mut s, "Disenchant", witness);
        assert_eq!(s.game().characteristics(challenger).name, NAME);
        respond(&mut s, "Giant Growth", challenger);
        assert!(!exiled(&s, top[0]), "already targeted this turn");
    }

    /// XMage ValiantTest: an opponent's activated ability targeting it neither
    /// triggers nor uses up the first time for its controller.
    #[test]
    fn an_opponents_activated_ability_does_not_count() {
        use crate::support::{game::set_counters, play::activate};
        use managym::state::permanent::CounterKind;
        let mut s = five_color_setup(&[NAME, "Giant Growth", "Walking Ballista", "Craw Wurm"]);
        let challenger = s.force_permanent_on_battlefield(0, NAME);
        let ballista = s.force_permanent_on_battlefield(1, "Walking Ballista");
        set_counters(&mut s, ballista, CounterKind::PlusOnePlusOne, 2);
        let top = pin_top(&mut s, &["Craw Wurm", "Craw Wurm"]);
        cast(&mut s, "Giant Growth");
        assert!(s.choose_target(Target::Permanent(challenger)));
        // The opponent answers with the Ballista while the pump is on the stack.
        s.advance_until(
            |s| {
                s.action_space().kind == ActionSpaceKind::Priority
                    && s.action_space().player == Some(PlayerId(1))
            },
            "no priority".into(),
        );
        activate(&mut s, ballista, 1);
        assert!(s.choose_target(Target::Permanent(challenger)));
        settle(&mut s);
        assert_eq!(exiled_from(&s, 1), 0);
        assert!(exiled(&s, top[0]), "the controller's own spell triggered");
    }

    /// Ruling: a spell retargeted at the creature is a new targeting.
    #[test]
    fn a_retargeted_spell_triggers_valiant() {
        let (mut s, challenger, top) = setup();
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let growth = cast(&mut s, "Giant Growth");
        assert!(s.choose_target(Target::Permanent(ogre)));
        cast(&mut s, "Redirect");
        assert!(s.choose_target(Target::StackSpell(growth)));
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::ChooseTarget,
            "no new target".into(),
        );
        assert!(s.choose_target(Target::Permanent(challenger)));
        settle(&mut s);
        assert!(exiled(&s, top[0]));
    }

    /// Rulings `87b1c5f8a9bb`: a copy of a spell you control, given the
    /// Challenger as its new target, triggers Valiant when it has not been
    /// targeted yet this turn.
    #[test]
    fn a_copy_given_it_as_a_new_target_triggers_valiant() {
        use crate::support::play::choose;
        use managym::agent::action::Action;
        let mut s = five_color_setup(&[
            NAME,
            "Leyline of Resonance",
            "Giant Growth",
            "Gray Ogre",
            "Craw Wurm",
        ]);
        let challenger = s.force_permanent_on_battlefield(0, NAME);
        s.force_permanent_on_battlefield(0, "Leyline of Resonance");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let top = pin_top(&mut s, &["Craw Wurm", "Gray Ogre"]);
        cast(&mut s, "Giant Growth");
        assert!(s.choose_target(Target::Permanent(ogre)));
        while s.action_space().kind == ActionSpaceKind::OrderTriggers {
            s.step_action(0);
        }
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::ChooseTarget,
            "no new target".into(),
        );
        choose(
            &mut s,
            |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == challenger),
        );
        settle(&mut s);
        assert!(exiled(&s, top[0]), "the copy's new target triggers Valiant");
    }

    /// XMage ValiantTest, CR 400.7: a blinked Challenger is a new object, so
    /// targeting it again triggers Valiant again within the same turn.
    #[test]
    fn a_blinked_challenger_triggers_again() {
        let mut s =
            five_color_setup(&[NAME, "Giant Growth", "Ephemerate", "Gray Ogre", "Craw Wurm"]);
        let challenger = s.force_permanent_on_battlefield(0, NAME);
        let top = pin_top(&mut s, &["Craw Wurm", "Gray Ogre", "Craw Wurm"]);
        pump(&mut s, challenger);
        assert!(exiled(&s, top[0]));
        cast(&mut s, "Ephemerate");
        assert!(s.choose_target(Target::Permanent(challenger)));
        settle(&mut s);
        assert!(!exiled(&s, top[1]), "a second targeting of one object");
        let blinked = s.battlefield_permanents_named(0, NAME)[0];
        assert_ne!(blinked, challenger, "a new permanent");
        pump(&mut s, blinked);
        assert!(exiled(&s, top[1]), "the new object triggers again");
    }

    /// Targeting history is visible to the model: by its controller, by an
    /// opponent (CR 115.1).
    #[test]
    fn targeting_history_is_observed_per_seat() {
        use crate::support::inspect::visible_permanent;
        use managym::agent::observation::Observation;
        let (mut s, challenger, _) = setup();
        let seen = |s: &Scenario| {
            let view = Observation::for_player(s.game(), PlayerId(0));
            let p = visible_permanent(s.game(), &view, challenger);
            (p.targeted_this_turn, p.opponent_targeted_this_turn)
        };
        assert_eq!(seen(&s), (false, false));
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Giant Growth");
        assert!(s.choose_target(Target::Permanent(ogre)));
        respond_at(&mut s, 1, "Giant Growth", challenger);
        assert_eq!(seen(&s), (false, true));
        settle(&mut s);
        pump(&mut s, challenger);
        assert_eq!(seen(&s), (true, true));
    }
}

mod sunspine_lynx {
    use crate::support::{
        game::{five_color_setup, protection, until_end_of_turn},
        play::{cast, resolve_top, settle},
    };
    use managym::state::{card::SourceQuality, mana::Color};

    const NAME: &str = "Sunspine Lynx";

    /// CR 608.2c: each player's damage counts only the nonbasic lands that
    /// player controls, and both amounts are read before either is dealt.
    #[test]
    fn deals_each_player_damage_equal_to_their_own_nonbasic_lands() {
        let mut s = five_color_setup(&[NAME, "Evolving Wilds"]);
        s.force_permanent_on_battlefield(0, "Evolving Wilds");
        s.force_permanent_on_battlefield(1, "Evolving Wilds");
        s.force_permanent_on_battlefield(1, "Evolving Wilds");
        let (mine, theirs) = (s.life(0), s.life(1));
        cast(&mut s, NAME);
        settle(&mut s);
        assert_eq!(s.life(0), mine - 1, "one nonbasic land");
        assert_eq!(s.life(1), theirs - 2, "two nonbasic lands");
    }

    /// Players can't gain life while the Lynx is on the battlefield; a spell
    /// that also does something else still does it.
    #[test]
    fn stops_life_gain_but_not_the_rest_of_the_spell() {
        for lynx in [false, true] {
            let mut s = five_color_setup(&[NAME, "Moment of Craving", "Gray Ogre"]);
            if lynx {
                s.force_permanent_on_battlefield(1, NAME);
            }
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let card = s.game().permanent_object(ogre).unwrap();
            let mine = s.life(0);
            s.set_player_mana_pool(0, "1B");
            cast(&mut s, "Moment of Craving");
            assert!(s.choose_target(managym::state::game_object::Target::Permanent(ogre)));
            resolve_top(&mut s);
            assert_eq!(
                s.life(0),
                if lynx { mine } else { mine + 2 },
                "lynx: {lynx}"
            );
            let _ = card;
        }
    }

    /// Rulings `8a1510f24e75`: Providence sets life to 26; under the Lynx a
    /// total below 26 cannot rise, while one above 26 still falls.
    #[test]
    fn setting_life_higher_is_stopped_but_setting_it_lower_is_not() {
        use managym::state::game_object::PlayerId;
        for (start, end) in [(20, 20), (28, 26)] {
            let mut s = five_color_setup(&[NAME, "Providence"]);
            s.force_permanent_on_battlefield(1, NAME);
            s.game_mut().scenario_set_life(PlayerId(0), start);
            cast(&mut s, "Providence");
            crate::support::play::spend_colorless(&mut s);
            settle(&mut s);
            assert_eq!(s.life(0), end, "from {start}");
        }
    }

    /// Rulings `1578dd9f4d27`: the Lynx stops only prevention; Ancient
    /// Adamantoise's redirection of damage still applies.
    #[test]
    fn damage_redirection_is_not_prevention() {
        use managym::state::game_object::{PlayerId, Target};
        let mut s = five_color_setup(&[NAME, "Ancient Adamantoise", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(1, NAME);
        let turtle = s.force_permanent_on_battlefield(0, "Ancient Adamantoise");
        s.set_player_mana_pool(0, "2R");
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        resolve_top(&mut s);
        s.assert_life(0, 20);
        assert_eq!(crate::support::inspect::permanent(&s, turtle).damage, 3);
    }

    #[test]
    fn basic_lands_deal_nothing() {
        let mut s = five_color_setup(&[NAME]);
        let (mine, theirs) = (s.life(0), s.life(1));
        cast(&mut s, NAME);
        settle(&mut s);
        assert_eq!((s.life(0), s.life(1)), (mine, theirs));
    }

    /// "Damage can't be prevented" stops protection's prevention (CR 615.12)
    /// while the Lynx is on the battlefield.
    #[test]
    fn stops_protection_from_preventing_damage() {
        for lynx in [false, true] {
            let mut s = five_color_setup(&[NAME, "Pyroclasm", "Gray Ogre"]);
            if lynx {
                s.force_permanent_on_battlefield(1, NAME);
            }
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let card = s.game().permanent_object(ogre).unwrap();
            until_end_of_turn(&mut s, ogre, protection(SourceQuality::Color(Color::Red)));
            s.set_player_mana_pool(0, "2R");
            cast(&mut s, "Pyroclasm");
            resolve_top(&mut s);
            let alive = s.game().lookup_current_permanent(card).is_ok();
            assert_eq!(alive, !lynx, "lynx on battlefield: {lynx}");
        }
    }
}

const CLAW: &str = "Hired Claw";

fn claw_attack(names: &[&str]) -> (Scenario, Vec<managym::state::game_object::PermanentId>) {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with_group, settle},
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(names);
    let attackers: Vec<_> = names
        .iter()
        .map(|name| {
            let id = s.force_permanent_on_battlefield(0, name);
            clear_summoning_sickness(&mut s, id);
            id
        })
        .collect();
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &attackers);
    settle(&mut s);
    (s, attackers)
}

/// Attacking with two Lizards is one trigger: the opponent takes 1, not 2.
#[test]
fn hired_claw_triggers_once_for_a_group_of_lizards() {
    let (s, _) = claw_attack(&[CLAW, "Gastal Thrillseeker"]);
    s.assert_life(1, 19);
}

/// Ruling `ad8579d81ddf`: the pump needs the opponent to have lost life this
/// turn, even if they gained more back, and only once each turn.
#[test]
fn hired_claw_pumps_once_after_the_opponent_lost_life_even_if_they_gain_it_back() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::counters,
        play::{activate, offers_ability},
    };
    let mut s = five_color_setup(&[CLAW]);
    let claw = s.force_permanent_on_battlefield(0, CLAW);
    clear_summoning_sickness(&mut s, claw);
    s.set_player_mana_pool(0, "1R");
    assert!(!offers_ability(&mut s, claw, 0), "no life lost yet");
    let (mut s, attackers) = claw_attack(&[CLAW]);
    let claw = attackers[0];
    s.game_mut().state.players[1].life += 5;
    s.set_player_mana_pool(0, "1R");
    assert!(offers_ability(&mut s, claw, 0), "life was lost this turn");
    activate(&mut s, claw, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(counters(&s, claw), 1);
    assert!(!offers_ability(&mut s, claw, 0), "once each turn");
}

const MOUSE: &str = "Manifold Mouse";

/// Offspring makes a 1/1 copy; at the beginning of combat each Mouse's
/// trigger targets a Mouse first and chooses the keyword on resolution.
#[test]
fn manifold_mouse_grants_double_strike_or_trample_chosen_on_resolution() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, choose, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind, flow::turn::StepKind, state::card::Keyword,
        state::player::ManaPayment,
    };
    let mut s = five_color_unfunded_setup(&[MOUSE]);
    let card = force_new_card_in_hand(&mut s, 0, MOUSE);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "3R");
    cast_card(&mut s, card);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    let mice = s.battlefield_permanents_named(0, MOUSE);
    assert_eq!(mice.len(), 2);
    s.advance_to_step(StepKind::BeginningOfCombat);
    for _ in 0..8 {
        match s.action_space().kind {
            ActionSpaceKind::OrderTriggers => s.step_action(0),
            ActionSpaceKind::ChooseTarget => {
                let mouse = mice[0];
                assert!(s.choose_target(Target::Permanent(mouse)));
            }
            ActionSpaceKind::Modal => choose_mode(&mut s, 1),
            ActionSpaceKind::Priority => s.pass_priority(),
            _ => break,
        }
        if s.current_step() != StepKind::BeginningOfCombat {
            break;
        }
    }
    let granted: Vec<_> = mice
        .iter()
        .map(|&m| {
            let k = s.game().characteristics(m).keywords;
            (k.has(Keyword::DoubleStrike), k.has(Keyword::Trample))
        })
        .collect();
    assert!(
        granted.contains(&(false, true)),
        "second choice is trample: {granted:?}"
    );
}

/// Rockface Village's restricted {R} pays for creature spells only; it can
/// pay neither a noncreature spell nor an activation (including its own).
#[test]
fn rockface_village_red_mana_is_creature_spells_only() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::castable,
    };
    let mut s = five_color_unfunded_setup(&[CLAW, "Lightning Bolt", "Rockface Village"]);
    s.force_permanent_on_battlefield(0, "Rockface Village");
    let claw = force_new_card_in_hand(&mut s, 0, CLAW);
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(castable(&mut s, claw), "restricted R casts a creature");
    assert!(!castable(&mut s, bolt), "but not an instant");
}

/// The restricted {R} cannot pay an activated ability's {R}: a second
/// Village's pump is not offered on Villages alone, but is with a Mountain.
#[test]
fn rockface_village_red_mana_cannot_pay_an_activation() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        play::offers_ability,
    };
    for mountain in [false, true] {
        let mut s = five_color_unfunded_setup(&[CLAW, "Rockface Village", "Mountain"]);
        let village = s.force_permanent_on_battlefield(0, "Rockface Village");
        s.force_permanent_on_battlefield(0, "Rockface Village");
        let claw = s.force_permanent_on_battlefield(0, CLAW);
        clear_summoning_sickness(&mut s, claw);
        if mountain {
            s.force_permanent_on_battlefield(0, "Mountain");
        }
        assert_eq!(
            offers_ability(&mut s, village, 1),
            mountain,
            "mountain: {mountain}"
        );
    }
}

/// The sorcery-speed ability pumps only the four named creature types.
#[test]
fn rockface_village_pumps_lizards_mice_otters_and_raccoons_at_sorcery_speed() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        inspect::offered_targets,
        play::{activate, spend_colorless},
    };
    use managym::state::card::Keyword;
    let mut s = five_color_unfunded_setup(&[CLAW, "Gray Ogre", "Rockface Village", "Mountain"]);
    let village = s.force_permanent_on_battlefield(0, "Rockface Village");
    s.force_permanent_on_battlefield(0, "Mountain");
    let claw = s.force_permanent_on_battlefield(0, CLAW);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, claw);
    activate(&mut s, village, 1);
    spend_colorless(&mut s);
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::Permanent(claw)));
    assert!(!offered.contains(&Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(claw)));
    settle(&mut s);
    let c = s.game().characteristics(claw);
    assert_eq!((c.power, c.toughness), (2, 2));
    assert!(c.keywords.has(Keyword::Haste));
}

/// Eddymurk Crab costs {1} less per instant or sorcery in your graveyard, enters
/// tapped off your turn, and taps up to two creatures.
#[test]
fn eddymurk_crab_discounts_enters_tapped_off_turn_and_taps_creatures() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::tapped,
        play::{castable_with_pool, settle},
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_unfunded_setup(&["Eddymurk Crab", "Lightning Bolt", "Gray Ogre"]);
    let crab = force_new_card_in_hand(&mut s, 0, "Eddymurk Crab");
    assert!(!castable_with_pool(&mut s, "4UU", crab));
    plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    assert!(castable_with_pool(&mut s, "4UU", crab));
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.advance_to_active_step(1, StepKind::Main);
    s.pass_priority();
    s.set_player_mana_pool(0, "4UU");
    cast_card(&mut s, crab);
    crate::support::play::pay_rest(&mut s);
    crate::support::play::resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(theirs)));
    settle(&mut s);
    let crab = s.battlefield_permanents_named(0, "Eddymurk Crab")[0];
    assert!(tapped(&s, crab), "enters tapped on the opponent's turn");
    assert!(tapped(&s, theirs));
}
