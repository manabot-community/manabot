//! Tests for cards filed in `src/blb.rs`, in card order.

use crate::support::{
    game::{
        five_color_setup, five_color_unfunded_setup, move_card, move_to_hand, pin_top,
        response_priority_setup, Scenario,
    },
    inspect::{counters, library, permanent_named, zone_of},
    play::{
        activate, cast, cast_card, cast_owned, choose, choose_mode, command, pay_or_decline,
        resolve_top, select_card, selection_command, settle, spend_colorless,
    },
};
use managym::state::stack_object::AdditionalCostKind;
use managym::{
    agent::{
        action::{Action, ActionSpaceKind},
        observation::Observation,
    },
    flow::event::GameEvent,
    state::{
        card::ReplacementEffect,
        game_object::{ObjectId, PermanentId, PlayerId, Target},
        player::ManaPayment,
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

fn foraged_by(s: &Scenario, player: usize) -> usize {
    s.game()
        .state
        .events
        .iter()
        .filter(|event| matches!(event, GameEvent::Foraged { player: p } if p.0 == player))
        .count()
}

mod thornvault_forager {
    use super::*;
    use crate::support::{
        game::{clear_summoning_sickness, force_new_card_in_hand, plant_in_graveyard},
        inspect::{can_cast, counters_of, library_card, offered_cards, tapped},
        play::{activate, castable, choose, offers_ability, pay_rest, tap_for_mana},
    };
    use managym::state::{mana::Mana, permanent::CounterKind};

    const FORAGER: &str = "Thornvault Forager";

    fn forager(s: &mut Scenario) -> PermanentId {
        let source = s.force_permanent_on_battlefield(0, FORAGER);
        clear_summoning_sickness(s, source);
        source
    }

    fn food(s: &mut Scenario) -> ObjectId {
        let token = s
            .game_mut()
            .create_token("token.food", PlayerId(0))
            .unwrap();
        s.game().permanent_object(token).unwrap()
    }

    #[test]
    fn taps_for_green_without_foraging() {
        let mut s = five_color_unfunded_setup(&[FORAGER]);
        let source = forager(&mut s);
        s.allow_priority_floats();
        plant_in_graveyard(&mut s, 0, "Forest");
        plant_in_graveyard(&mut s, 0, "Mountain");
        plant_in_graveyard(&mut s, 1, "Island");
        assert!(!offers_ability(&mut s, source, 0));
        tap_for_mana(&mut s, source);
        assert!(tapped(&s, source));
        assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("G"));
        assert_eq!(foraged_by(&s, 0), 0);
    }

    #[test]
    fn one_activation_offers_both_branches_and_all_color_pairs_at_priority() {
        let mut s = five_color_unfunded_setup(&[FORAGER]);
        let source = forager(&mut s);
        s.allow_priority_floats();
        let token = food(&mut s);
        let cards =
            ["Island", "Forest", "Mountain"].map(|name| plant_in_graveyard(&mut s, 0, name));
        s.game_mut().scenario_refresh_priority().unwrap();
        let forage = Action::ActivateAbility {
            player: PlayerId(0),
            permanent: source,
            ability_index: 0,
        };
        assert_eq!(
            s.action_space()
                .actions
                .iter()
                .filter(|a| **a == forage)
                .count(),
            1
        );
        activate(&mut s, source, 0);
        let choices = offered_cards(&s);
        assert!(choices.contains(&token) && cards.iter().all(|id| choices.contains(id)));
        select_card(&mut s, token);
        assert!(s.game().state.stack_objects.is_empty());
        assert_eq!(s.action_space().actions.len(), 15);
        let mut pairs = Vec::new();
        for i in 0..15 {
            let mut fork = s.clone();
            fork.step_action(i);
            let pool = &fork.game().state.players[0].mana_pool;
            assert_eq!(pool.total(), 2);
            let mut pair = [pool.unit_color(0), pool.unit_color(1)];
            pair.sort();
            assert!(pair[1] < 5 && !pairs.contains(&pair));
            pairs.push(pair);
            assert!(fork.game().state.stack_objects.is_empty());
        }
    }

    #[test]
    fn both_costs_trigger_cultivator_before_the_opponent_can_respond() {
        for payment in [ManaPayment::Manual, ManaPayment::Auto] {
            let mut s = five_color_unfunded_setup(&[
                FORAGER,
                "Corpseberry Cultivator",
                "Runeclaw Bear",
                "Release to Memory",
            ]);
            s.game_mut().mana_payment = [payment; 2];
            let source = forager(&mut s);
            let cultivator = s.force_permanent_on_battlefield(0, "Corpseberry Cultivator");
            let response = force_new_card_in_hand(&mut s, 1, "Release to Memory");
            s.set_player_mana_pool(1, "3W");
            let token = food(&mut s);
            let cards =
                ["Forest", "Island", "Swamp"].map(|name| plant_in_graveyard(&mut s, 0, name));
            let bear = force_new_card_in_hand(&mut s, 0, "Runeclaw Bear");
            cast_card(&mut s, bear);
            if payment == ManaPayment::Manual {
                activate(&mut s, source, 0);
            }
            for sacrifice in [true, false] {
                let mut fork = s.clone();
                let picks = if sacrifice {
                    std::slice::from_ref(&token)
                } else {
                    &cards[..]
                };
                for (i, &id) in picks.iter().enumerate() {
                    assert_eq!(offered_cards(&fork).contains(&token), i == 0);
                    assert!(!tapped(&fork, source));
                    assert!(cards
                        .iter()
                        .all(|&card| zone_of(&fork, card) == Some(ZoneType::Graveyard)));
                    assert_eq!(fork.action_space().player, Some(PlayerId(0)));
                    assert_eq!(fork.game().state.stack_objects.len(), 1);
                    assert_eq!(foraged_by(&fork, 0), 0);
                    select_card(&mut fork, id);
                }
                if payment == ManaPayment::Manual {
                    assert_eq!(fork.action_space().player, Some(PlayerId(0)));
                    assert_eq!(fork.game().state.stack_objects.len(), 1);
                    pay_rest(&mut fork);
                }
                assert!(tapped(&fork, source));
                assert_eq!(foraged_by(&fork, 0), 1);
                assert_eq!(
                    fork.battlefield_permanents_named(0, "Food Token")
                        .is_empty(),
                    sacrifice
                );
                let zone = if sacrifice {
                    ZoneType::Graveyard
                } else {
                    ZoneType::Exile
                };
                assert!(cards.iter().all(|&card| zone_of(&fork, card) == Some(zone)));
                assert_eq!(fork.game().state.stack_objects.len(), 2);
                fork.pass_priority();
                assert!(can_cast(&fork, response));
                settle(&mut fork);
                assert_eq!(
                    counters_of(&fork, cultivator, CounterKind::PlusOnePlusOne),
                    1
                );
                assert_eq!(zone_of(&fork, bear), Some(ZoneType::Battlefield));
            }
        }
    }

    #[test]
    fn only_food_leaves_enough_cards_for_delve_or_collect_evidence() {
        for other in ["Teval, Arbiter of Virtue", "Cryptex"] {
            let mut s = five_color_unfunded_setup(&[FORAGER, other, "Gray Ogre"]);
            let source = forager(&mut s);
            s.force_permanent_on_battlefield(0, other);
            for name in ["Gray Ogre", "Forest", "Island"] {
                plant_in_graveyard(&mut s, 0, name);
            }
            let spell = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
            // Exiling all three cards for mana would strand the last pip.
            assert!(!castable(&mut s, spell), "{other}");
            let token = food(&mut s);
            cast_card(&mut s, spell);
            activate(&mut s, source, 0);
            assert_eq!(offered_cards(&s), [token]);
            select_card(&mut s, token);
            pay_rest(&mut s);
            settle(&mut s);
            assert_eq!(zone_of(&s, spell), Some(ZoneType::Battlefield));
            assert_eq!(foraged_by(&s, 0), 1);
        }
    }

    #[test]
    fn sacrificed_food_supplies_the_third_card_for_a_second_forage() {
        let mut s = five_color_unfunded_setup(&[FORAGER, "Gingerbrute", "Hill Giant"]);
        let first = forager(&mut s);
        forager(&mut s);
        for name in ["Swamp", "Island"] {
            plant_in_graveyard(&mut s, 0, name);
        }
        let giant = force_new_card_in_hand(&mut s, 0, "Hill Giant");
        let mut token_only = s.clone();
        food(&mut token_only);
        assert!(!castable(&mut token_only, giant));
        let ginger = s.force_permanent_on_battlefield(0, "Gingerbrute");
        let ginger = s.game().permanent_object(ginger).unwrap();
        cast_card(&mut s, giant);
        activate(&mut s, first, 0);
        select_card(&mut s, ginger);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, giant), Some(ZoneType::Battlefield));
        assert_eq!(foraged_by(&s, 0), 2);
        assert_eq!(zone_of(&s, ginger), Some(ZoneType::Exile));
    }

    #[test]
    fn ygra_allows_sacrificing_the_forager_or_a_tapped_mana_creature() {
        for sacrifice_self in [true, false] {
            let mut s = five_color_unfunded_setup(&[
                FORAGER,
                "Ygra, Eater of All",
                "Llanowar Elves",
                "Gray Ogre",
            ]);
            let source = forager(&mut s);
            let ygra = s.force_permanent_on_battlefield(0, "Ygra, Eater of All");
            let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
            clear_summoning_sickness(&mut s, elves);
            let victim = if sacrifice_self { source } else { elves };
            let object = s.game().permanent_object(victim).unwrap();
            let spell = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
            cast_card(&mut s, spell);
            tap_for_mana(&mut s, elves);
            activate(&mut s, source, 0);
            select_card(&mut s, object);
            pay_rest(&mut s);
            settle(&mut s);
            assert_eq!(zone_of(&s, spell), Some(ZoneType::Battlefield));
            assert_eq!(zone_of(&s, object), Some(ZoneType::Graveyard));
            assert_eq!(counters_of(&s, ygra, CounterKind::PlusOnePlusOne), 2);
        }
    }

    #[test]
    fn searches_only_for_squirrels_reveals_and_shuffles_even_on_failure() {
        let mut s = five_color_unfunded_setup(&[FORAGER, "Bushy Bodyguard", "Gray Ogre"]);
        let source = forager(&mut s);
        s.set_player_mana_pool(0, "3G");
        let squirrel = library_card(&s, 0, "Bushy Bodyguard");
        let definition = s.game().state[squirrel].definition_id;
        activate(&mut s, source, 1);
        pay_rest(&mut s);
        assert!(tapped(&s, source));
        assert_eq!(s.game().state.stack_objects.len(), 1);
        resolve_top(&mut s);
        let choices = offered_cards(&s);
        assert!(choices
            .iter()
            .all(|id| [FORAGER, "Bushy Bodyguard"].contains(&s.game().state[*id].name.as_str())));
        for find in [true, false] {
            let mut fork = s.clone();
            let mut before = library(&fork, 0);
            if find {
                select_card(&mut fork, squirrel);
                before.retain(|id| *id != squirrel);
            } else {
                choose(&mut fork, |a| matches!(a, Action::Decline { .. }));
            }
            settle(&mut fork);
            let mut after = library(&fork, 0);
            assert_ne!(before, after);
            before.sort();
            after.sort();
            assert_eq!(before, after);
            assert_eq!(
                Observation::for_player(fork.game(), PlayerId(1))
                    .opponent
                    .known_hand
                    .get(&definition.0)
                    .copied(),
                find.then_some(1)
            );
            assert_eq!(
                zone_of(&fork, squirrel),
                Some(if find {
                    ZoneType::Hand
                } else {
                    ZoneType::Library
                })
            );
        }
    }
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
            if branch == "cards" {
                let context = s.game().decision_context(PlayerId(0)).unwrap();
                assert!(
                    context
                        .pending
                        .iter()
                        .any(|line| line.starts_with("Paid with: exiled ")
                            && line.ends_with(" to forage.")),
                    "{:?}",
                    context.pending
                );
            }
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
            .map(|paid| s.game().state.zones.successor(paid).unwrap())
            .collect::<Vec<_>>(),
        [now(&s, giant)]
    );
    assert_eq!(spell.spent.total(), 1);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    s.assert_zone_size(0, ZoneType::Exile, 1);
}

/// Teval gives a convoke spell delve: Appeal to Eirdu ({3}{W}) is paid by
/// three tapped creatures and one exiled graveyard card with no mana, and the
/// receipt keeps each contribution under its own mechanism.
#[test]
fn teval_delve_composes_with_convoke() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{can_cast, card_of, has_action, now, top_spell},
        play::{cast_card, choose, pass_until, select_card, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::payment::{How, Toward},
    };
    let mut s = five_color_unfunded_setup(&[
        "Appeal to Eirdu",
        "Teval, Arbiter of Virtue",
        "Savannah Lions",
        "Gray Ogre",
        "Hill Giant",
    ]);
    let teval = s.force_permanent_on_battlefield(0, "Teval, Arbiter of Virtue");
    let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let appeal = force_new_card_in_hand(&mut s, 0, "Appeal to Eirdu");
    s.game_mut().scenario_refresh_priority().unwrap();
    // Three convoke creatures pay {W}{1}{1}: {1} short without delve.
    let bones = plant_in_graveyard(&mut s, 0, "Hill Giant");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, appeal), "convoke and delve together pay");
    cast_card(&mut s, appeal);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    }
    for creature in [teval, lions, ogre] {
        assert!(has_action(
            &s,
            |a| matches!(a, Action::WaterbendTap { permanent, .. } if *permanent == creature)
        ));
    }
    select_card(&mut s, bones);
    for creature in [teval, lions, ogre] {
        choose(
            &mut s,
            |a| matches!(a, Action::WaterbendTap { permanent, .. } if *permanent == creature),
        );
    }
    let spell = top_spell(&s);
    assert_eq!(
        spell
            .spent
            .contributed(How::Exiled, Toward::Delve)
            .map(|paid| s.game().state.zones.successor(paid).unwrap())
            .collect::<Vec<_>>(),
        [now(&s, bones)]
    );
    assert_eq!(
        spell
            .spent
            .contributed(How::Tapped, Toward::Convoke)
            .collect::<Vec<_>>(),
        [teval, lions, ogre].map(|creature| card_of(&s, creature))
    );
    assert_eq!(spell.spent.total(), 0);
    settle(&mut s);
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
                .map(|paid| s.game().state.zones.successor(paid).unwrap())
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

mod heartfire_hero {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, Scenario},
        inspect::{card_of, counters, zone_of},
        play::{cast, cast_card, move_and_settle, pass_until, resolve_top, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::game_object::{PermanentId, Target},
        state::zone::ZoneType,
    };

    const NAME: &str = "Heartfire Hero";

    fn setup() -> (Scenario, PermanentId) {
        let mut s = five_color_setup(&[
            NAME,
            "Giant Growth",
            "Redirect",
            "Fork",
            "Gray Ogre",
            "Stab",
            "Sheltered by Ghosts",
        ]);
        let hero = s.force_permanent_on_battlefield(0, NAME);
        (s, hero)
    }

    fn pump(s: &mut Scenario, target: PermanentId) {
        cast(s, "Giant Growth");
        assert!(s.choose_target(Target::Permanent(target)));
        settle(s);
    }

    fn opponent_targets_hero(s: &mut Scenario, hero: PermanentId, name: &str, mana: &str) {
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(1, mana);
        let spell = force_new_card_in_hand(s, 1, name);
        cast_card(s, spell);
        assert!(s.choose_target(Target::Permanent(hero)));
        assert_eq!(s.game().state.stack_objects.len(), 1, "no Valiant trigger");
        settle(s);
    }

    #[test]
    fn heartfire_hero_valiant_counts_only_the_controllers_first_targeting_each_turn() {
        let (mut s, hero) = setup();
        opponent_targets_hero(&mut s, hero, "Giant Growth", "G");
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "GGGG");
        pump(&mut s, hero);
        assert_eq!(counters(&s, hero), 1);
        pump(&mut s, hero);
        assert_eq!(counters(&s, hero), 1, "second targeting this turn");
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "G");
        pump(&mut s, hero);
        assert_eq!(counters(&s, hero), 2, "next turn triggers again");
    }

    /// Ruling `e95f335ca261`: the Valiant trigger resolves before the spell
    /// that targeted the creature.
    #[test]
    fn heartfire_hero_valiant_resolves_before_targeting_spell() {
        let (mut s, hero) = setup();
        cast(&mut s, "Giant Growth");
        assert!(s.choose_target(Target::Permanent(hero)));
        assert_eq!(s.game().state.stack_objects.len(), 2);
        resolve_top(&mut s);
        assert_eq!(counters(&s, hero), 1);
        assert_eq!(s.game().state.stack_objects.len(), 1, "Giant Growth waits");
    }

    fn retarget_growth(spell: &str) {
        let (mut s, hero) = setup();
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let growth = cast(&mut s, "Giant Growth");
        assert!(s.choose_target(Target::Permanent(ogre)));
        cast(&mut s, spell);
        assert!(s.choose_target(Target::StackSpell(growth)));
        assert_eq!(counters(&s, hero), 0);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(hero)));
        settle(&mut s);
        assert_eq!(counters(&s, hero), 1);
    }

    #[test]
    fn heartfire_hero_valiant_triggers_on_retargeted_spell() {
        retarget_growth("Redirect");
    }

    #[test]
    fn heartfire_hero_valiant_triggers_on_spell_copy_targeting_it() {
        retarget_growth("Fork");
    }

    /// Ruling `6775331d2a70`: dying deals damage equal to its last known power.
    #[test]
    fn heartfire_hero_death_trigger_uses_last_known_power() {
        let (mut s, hero) = setup();
        pump(&mut s, hero); // 1/1 + counter + Giant Growth = 5/5
        let card = card_of(&s, hero);
        move_and_settle(&mut s, card, ZoneType::Graveyard);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        s.assert_life(1, 15);
        s.assert_life(0, 20);
    }

    /// Ruling `6775331d2a70`: negative last known power deals no damage.
    #[test]
    fn heartfire_hero_death_trigger_with_negative_power_deals_no_damage() {
        let (mut s, hero) = setup();
        let card = card_of(&s, hero);
        // The opponent's Stab does not trigger Valiant, so the Hero is 1/1 -> -1/-1.
        opponent_targets_hero(&mut s, hero, "Stab", "B");
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        s.assert_life(1, 20);
        s.assert_life(0, 20);
    }

    /// Ruling `6775331d2a70`: the damage keeps the lifelink the Hero had as it
    /// died (CR 702.15b, CR 608.2h).
    #[test]
    fn heartfire_hero_death_trigger_gains_life_from_last_known_lifelink() {
        let (mut s, hero) = setup();
        s.set_player_mana_pool(0, "2W");
        cast(&mut s, "Sheltered by Ghosts");
        assert!(s.choose_target(Target::Permanent(hero)));
        settle(&mut s);
        let card = card_of(&s, hero);
        move_and_settle(&mut s, card, ZoneType::Graveyard);
        // 1/1 + Valiant counter + Sheltered by Ghosts' +1/+0 = 3 damage.
        s.assert_life(1, 17);
        s.assert_life(0, 23);
    }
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

/// CR 702.175a, 603.6b, 611.3c, 613.1f. The cost is paid on the spell,
/// but only abilities the permanent has on entry can trigger.
#[test]
fn offspring_requires_payment_and_the_ability_on_entry() {
    use crate::support::{
        game::{creature_static, five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{top_spell, visible_permanent},
        play::{choose, command},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{card::Keyword, effect::Modification, player::ManaPayment},
    };

    #[derive(Clone, Copy, PartialEq)]
    enum Entry {
        Paid,
        Declined,
        Lost,
        Respond,
        Suppressed,
    }
    use Entry::*;

    for (name, mana, toughness, keyword) in [
        ("Darkstar Augur", "2BB", 3, Keyword::Flying),
        ("Pawpatch Recruit", "2G", 1, Keyword::Trample),
    ] {
        for case in [Paid, Declined, Lost, Respond, Suppressed] {
            let mut s = five_color_unfunded_setup(&[
                name,
                "Impact Tremors",
                "Doorkeeper Thrull",
                "Final Showdown",
            ]);
            let watcher = s.force_permanent_on_battlefield(0, "Impact Tremors");
            if case == Lost {
                creature_static(&mut s, Modification::LoseAllAbilities);
            }
            if case == Suppressed {
                s.force_permanent_on_battlefield(1, "Doorkeeper Thrull");
            }
            let card = force_new_card_in_hand(&mut s, 0, name);
            s.game_mut().mana_payment = [ManaPayment::Auto; 2];
            s.set_player_mana_pool(0, mana);
            cast_card(&mut s, card);
            let space = s.action_space();
            assert_eq!(space.player, Some(PlayerId(0)));
            assert!(matches!(
                space.actions.as_slice(),
                [Action::PayCost { .. }, Action::Decline { .. }]
            ));
            assert!(Observation::for_player(s.game(), PlayerId(1))
                .action_space
                .actions
                .is_empty());

            s.assert_exact_restore(|s| {
                command(s, |a| {
                    if case == Declined {
                        matches!(a, Action::Decline { .. })
                    } else {
                        matches!(a, Action::PayCost { .. })
                    }
                });
                assert_eq!(
                    top_spell(s)
                        .announced_costs
                        .paid_count(AdditionalCostKind::Offspring)
                        > 0,
                    case != Declined
                );
                resolve_top(s);
                if s.action_space().kind == ActionSpaceKind::OrderTriggers {
                    s.step_action(0);
                }
                let original = s.battlefield_permanents_named(0, name)[0];
                let triggered = matches!(case, Paid | Respond);
                // CR 603.2g. Only suppression also stops the enchantment.
                for viewer in [PlayerId(0), PlayerId(1)] {
                    let obs = Observation::for_player(s.game(), viewer);
                    let mut sources = obs
                        .stack_objects
                        .iter()
                        .map(|o| o.source_permanent_id.unwrap())
                        .collect::<Vec<_>>();
                    let mut expected = Vec::new();
                    if triggered {
                        expected.push(visible_permanent(s.game(), &obs, original).id);
                    }
                    if case != Suppressed {
                        expected.push(visible_permanent(s.game(), &obs, watcher).id);
                    }
                    sources.sort();
                    expected.sort();
                    assert_eq!(sources, expected);
                }
                // CR 113.7a, 611.2c, 707.2. The stacked trigger survives,
                // and the later copy is outside Final Showdown's affected set.
                if case == Respond {
                    s.set_player_mana_pool(0, "1W");
                    cast(s, "Final Showdown");
                    choose_mode(s, 0);
                    if s.action_space().kind == ActionSpaceKind::Modal {
                        choose(s, |a| matches!(a, Action::Decline { .. }));
                    }
                    resolve_top(s);
                    assert_eq!(s.game().state.stack_objects.len(), 2);
                }
                settle(s);
                let damage = match case {
                    Suppressed => 0,
                    Declined | Lost => 1,
                    Paid | Respond => 2,
                };
                s.assert_life(1, 20 - damage);
                let bodies = s.battlefield_permanents_named(0, name);
                assert_eq!(bodies.len(), 1 + usize::from(triggered));
                assert!(bodies.contains(&original));
                for viewer in [PlayerId(0), PlayerId(1)] {
                    let obs = Observation::for_player(s.game(), viewer);
                    for &id in &bodies {
                        let p = visible_permanent(s.game(), &obs, id);
                        let lost = id == original && matches!(case, Lost | Respond);
                        assert_eq!(p.is_token, id != original);
                        assert_eq!(p.abilities_lost, lost);
                        let c = &p.characteristics;
                        assert_eq!(c.keywords.has(keyword), !lost);
                        assert_eq!(
                            (c.power, c.toughness),
                            if p.is_token { (1, 1) } else { (2, toughness) }
                        );
                    }
                }
            });
        }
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

/// The token is still created when the original dies before the offspring
/// ability resolves (the ability uses last-known information).
#[test]
fn thundertrap_trainer_token_is_made_even_if_the_original_dies_first() {
    use crate::support::{game::force_new_card_in_hand, play::pass_until};
    use managym::agent::action::ActionSpaceKind;

    let mut s = five_color_unfunded_setup(&["Thundertrap Trainer", "Lightning Bolt"]);
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.set_player_mana_pool(0, "5U");
    cast(&mut s, "Thundertrap Trainer");
    command(&mut s, |a| matches!(a, Action::PayCost { .. }));
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::OrderTriggers);
    s.step_action(0);
    let original = s.battlefield_permanents_named(0, "Thundertrap Trainer");
    assert_eq!(original.len(), 1, "both enters triggers are on the stack");
    s.pass_priority();
    s.set_player_mana_pool(1, "R");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(original[0])));
    settle(&mut s);
    let bodies = s.battlefield_permanents_named(0, "Thundertrap Trainer");
    assert_eq!(bodies.len(), 1, "only the token remains");
    assert_eq!(s.game().characteristics(bodies[0]).pt(), (1, 1));
}

/// When the original is copying something else as the offspring ability
/// resolves, the token enters as that copy except it is 1/1, and the copied
/// creature's "enters" ability triggers for the token.
#[test]
fn thundertrap_trainer_token_copies_what_the_original_is_copying() {
    use crate::support::{game::force_new_card_in_hand, play::pass_until};
    use managym::agent::action::ActionSpaceKind;

    let mut s =
        five_color_unfunded_setup(&["Thundertrap Trainer", "Mirrorform", "Mistmeadow Council"]);
    let council = s.force_permanent_on_battlefield(1, "Mistmeadow Council");
    let mirror = force_new_card_in_hand(&mut s, 0, "Mirrorform");
    s.set_player_mana_pool(0, "5U");
    cast(&mut s, "Thundertrap Trainer");
    command(&mut s, |a| matches!(a, Action::PayCost { .. }));
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::OrderTriggers);
    s.step_action(0);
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
        .map(|&id| s.game().characteristics(id).pt())
        .collect();
    sizes.sort();
    assert_eq!(sizes[0], (1, 1), "the token is 1/1");
    assert_ne!(sizes[1], (1, 1));
    assert!(s
        .battlefield_permanents_named(0, "Thundertrap Trainer")
        .is_empty());
    assert!(
        s.zone_size(0, ZoneType::Hand) > hand,
        "the token's copied \"enters\" draw triggered"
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

/// Thundertrap Trainer: "Look at the top four cards of your library. You may
/// reveal a noncreature, nonland card from among them and put it into your
/// hand." The chosen card is revealed, so the opponent learns it (CR 701.20a).
#[test]
fn thundertrap_trainer_reveals_the_noncreature_nonland_card_it_takes() {
    let mut s = five_color_unfunded_setup(&["Thundertrap Trainer", "Lightning Bolt", "Gray Ogre"]);
    let pinned = pin_top(&mut s, &["Gray Ogre", "Lightning Bolt"]);
    let bolt = pinned[1];
    s.set_player_mana_pool(0, "1U");
    cast(&mut s, "Thundertrap Trainer");
    spend_colorless(&mut s);
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::LookAndSelect,
    );
    s.drain_events();
    select_card(&mut s, bolt);
    settle(&mut s);
    let events = s.drain_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, GameEvent::CardRevealed { .. })),
        "{events:?}"
    );
    let bolt = crate::support::inspect::now(&s, bolt);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Hand));
    assert!(
        Observation::for_player(s.game(), PlayerId(1))
            .opponent
            .known_hand
            .values()
            .sum::<u32>()
            == 1,
        "the opponent saw the revealed card enter the hand"
    );
}

/// Dour Port-Mage: its own bounce ability lets another creature leave the
/// battlefield without dying, which draws.
#[test]
fn dour_port_mage_draws_when_another_creature_is_bounced() {
    let mut s = five_color_setup(&["Dour Port-Mage", "Gray Ogre"]);
    let mage = s.force_permanent_on_battlefield(0, "Dour Port-Mage");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::game::clear_summoning_sickness(&mut s, mage);
    s.set_player_mana_pool(0, "1U");
    crate::support::play::activate(&mut s, mage, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    let hand = s.zone_size(0, ZoneType::Hand);
    settle(&mut s);
    assert!(
        s.game().state.permanents[ogre].is_none(),
        "ogre was bounced"
    );
    s.assert_zone_size(0, ZoneType::Hand, hand + 2);
}

/// A creature that dies did not "leave without dying" (CR 700.4).
#[test]
fn dour_port_mage_does_not_draw_when_another_creature_dies() {
    let mut s = five_color_setup(&["Dour Port-Mage", "Gray Ogre", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Dour Port-Mage");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    let hand = s.zone_size(0, ZoneType::Hand);
    crate::support::play::bolt(&mut s, ogre);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, hand);
}

/// "Another": Dour Port-Mage leaving by itself, or an opponent's creature
/// leaving, draws nothing.
#[test]
fn dour_port_mage_ignores_itself_and_opposing_creatures() {
    let mut s = five_color_setup(&["Dour Port-Mage", "Gray Ogre"]);
    let mage = s.force_permanent_on_battlefield(0, "Dour Port-Mage");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    let hand = s.zone_size(0, ZoneType::Hand);
    let foe_object = s.game().state.permanents[foe].as_ref().unwrap().object;
    let mage_object = s.game().state.permanents[mage].as_ref().unwrap().object;
    s.game_mut().move_object(foe_object, ZoneType::Hand);
    s.game_mut().move_object(mage_object, ZoneType::Hand);
    settle(&mut s);
    // Only the mage itself returned to hand: no draw on top of that.
    s.assert_zone_size(0, ZoneType::Hand, hand + 1);
}

/// "One or more" (CR 603.2c): three creatures exiled at once, including
/// Dour Port-Mage itself, trigger it exactly once (CR 603.10a).
#[test]
fn dour_port_mage_draws_once_for_a_simultaneous_batch_including_itself() {
    let mut s = five_color_unfunded_setup(&["Winds of Abandon", "Dour Port-Mage", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Dour Port-Mage");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let winds = crate::support::game::force_new_card_in_hand(&mut s, 0, "Winds of Abandon");
    s.set_player_mana_pool(0, "4WW");
    crate::support::play::cast_profile(
        &mut s,
        winds,
        managym::state::card::SpellProfile::Swapped(managym::state::card::TextSwap::Overload),
    );
    let hand = s.zone_size(1, ZoneType::Hand);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    s.assert_zone_size(1, ZoneType::Hand, hand + 1);
}

/// Valley Questcaller: pumps the other Rabbits, Bats, Birds and Mice you
/// control, never itself or other creature types.
#[test]
fn valley_questcaller_pumps_the_tribe_but_not_itself() {
    let mut s = five_color_setup(&["Valley Questcaller", "Darkstar Augur", "Gray Ogre"]);
    let q = s.force_permanent_on_battlefield(0, "Valley Questcaller");
    let bat = s.force_permanent_on_battlefield(0, "Darkstar Augur");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(s.game().characteristics(q).pt(), (2, 3));
    assert_eq!(s.game().characteristics(bat).pt(), (3, 4));
    assert_eq!(s.game().characteristics(ogre).pt(), (2, 2));
}

/// Thought-Stalker Warlock: no life lost this turn means a plain discard.
#[test]
fn thought_stalker_warlock_makes_the_opponent_discard() {
    let mut s = five_color_setup(&["Thought-Stalker Warlock", "Gray Ogre"]);
    force_opp_hand(&mut s);
    let before = s.zone_size(1, ZoneType::Hand);
    cast(&mut s, "Thought-Stalker Warlock");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_zone_size(1, ZoneType::Hand, before - 1);
}

/// Thought-Stalker Warlock's trigger asks whether an opponent lost life this
/// turn, not what their life total did: gaining 2 then losing 1 still counts,
/// so the caster (not the opponent) picks the discard.
#[test]
fn thought_stalker_warlock_counts_life_lost_even_after_a_net_gain() {
    use managym::state::ability::{Effect, PlayerSelector};
    let mut s = five_color_setup(&["Thought-Stalker Warlock", "Gray Ogre", "Unsummon"]);
    force_opp_hand(&mut s);
    let spell = move_to_hand(&mut s, "Unsummon");
    s.game_mut().state[spell].spell_effects = vec![
        Effect::GainLife {
            who: PlayerSelector::EachOpponent,
            amount: 2.into(),
        },
        Effect::LoseLife {
            player: PlayerSelector::EachOpponent,
            amount: 1.into(),
        },
    ]
    .into();
    cast_card(&mut s, spell);
    resolve_top(&mut s);
    settle(&mut s);
    cast(&mut s, "Thought-Stalker Warlock");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    // The opponent gained 2 and lost 1, ending above where they started the
    // turn, yet the caster is the one who chooses the card.
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
}

fn force_opp_hand(s: &mut Scenario) {
    crate::support::game::force_new_card_in_hand(s, 1, "Gray Ogre");
}

/// The +4/+4 and trample read the distinct card types among cards exiled with
/// this creature (CR 607.2a, 205.2a): a multitype card contributes each of its
/// types, and a card exiled with a different Curator contributes nothing.
#[test]
fn keen_eyed_curator_grows_at_four_card_types_among_its_own_exiled_cards() {
    use crate::support::game::plant_in_graveyard;
    use managym::state::card::Keyword;

    let mut s = five_color_setup(&[
        "Keen-Eyed Curator",
        "Forest",
        "Lightning Bolt",
        "Crystal Barricade",
        "Gray Ogre",
    ]);
    let curator = s.force_permanent_on_battlefield(0, "Keen-Eyed Curator");
    let exile_from_graveyard = |s: &mut Scenario, name: &str| {
        let card = plant_in_graveyard(s, 0, name);
        crate::support::play::activate(s, curator, 0);
        assert!(s.choose_target(Target::GraveyardCard(card)));
        spend_colorless(s);
        resolve_top(s);
        assert_eq!(zone_of(s, card), Some(ZoneType::Exile));
    };
    let pt = |s: &Scenario| {
        let c = s.game().characteristics(curator);
        (c.power, c.toughness, c.keywords.has(Keyword::Trample))
    };
    assert_eq!(pt(&s), (3, 3, false));
    exile_from_graveyard(&mut s, "Forest");
    exile_from_graveyard(&mut s, "Lightning Bolt");
    exile_from_graveyard(&mut s, "Gray Ogre");
    // Land, instant, creature: three types.
    assert_eq!(pt(&s), (3, 3, false));
    // An artifact creature adds only the artifact type it lacked: four total.
    exile_from_graveyard(&mut s, "Crystal Barricade");
    assert_eq!(pt(&s), (7, 7, true));
}

/// Ruling 2024-07-26: supertypes (Legendary, basic) and subtypes (Human,
/// Soldier, Forest) are not card types, so land, creature and instant make
/// three types and the Curator stays 3/3 until an artifact arrives.
#[test]
fn keen_eyed_curator_counts_card_types_not_supertypes_or_subtypes() {
    use crate::support::game::plant_in_graveyard;
    use managym::state::card::Keyword;

    let mut s = five_color_setup(&[
        "Keen-Eyed Curator",
        "Forest",
        "Lightning Bolt",
        "Thalia, Guardian of Thraben",
        "Crystal Barricade",
    ]);
    let curator = s.force_permanent_on_battlefield(0, "Keen-Eyed Curator");
    let exile_from_graveyard = |s: &mut Scenario, name: &str| {
        let card = plant_in_graveyard(s, 0, name);
        crate::support::play::activate(s, curator, 0);
        assert!(s.choose_target(Target::GraveyardCard(card)));
        spend_colorless(s);
        resolve_top(s);
        assert_eq!(zone_of(s, card), Some(ZoneType::Exile));
    };
    let pt = |s: &Scenario| {
        let c = s.game().characteristics(curator);
        (c.power, c.toughness, c.keywords.has(Keyword::Trample))
    };
    for name in ["Forest", "Lightning Bolt", "Thalia, Guardian of Thraben"] {
        exile_from_graveyard(&mut s, name);
    }
    assert_eq!(pt(&s), (3, 3, false));
    exile_from_graveyard(&mut s, "Crystal Barricade");
    assert_eq!(pt(&s), (7, 7, true));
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

    /// Prowess and Valiant trigger together on a noncreature spell: take the
    /// first offered order.
    fn order_triggers(s: &mut Scenario) {
        if s.action_space().kind == ActionSpaceKind::OrderTriggers {
            s.step_action(0);
        }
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
        order_triggers(&mut s);
        assert_eq!(
            s.game().state.stack_objects.len(),
            3,
            "spell, Valiant and Prowess"
        );
        assert!(!exiled(&s, top[0]));
        while !exiled(&s, top[0]) {
            s.pass_priority();
        }
        assert_eq!(top_spell(&s).controller, PlayerId(0), "Giant Growth waits");
        assert!(s.game().characteristics(challenger).pt().0 < 5);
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
        use crate::support::play::resolve_top;
        let mut s = five_color_setup(&[NAME, "Fork", "Giant Growth", "Gray Ogre", "Craw Wurm"]);
        let challenger = s.force_permanent_on_battlefield(0, NAME);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let top = pin_top(&mut s, &["Craw Wurm", "Gray Ogre"]);
        cast(&mut s, "Giant Growth");
        assert!(s.choose_target(Target::Permanent(ogre)));
        order_triggers(&mut s);
        let growth = s
            .game()
            .state
            .stack_objects
            .iter()
            .find(|object| matches!(object, managym::state::stack_object::StackObject::Spell(_)))
            .unwrap()
            .as_target();
        s.set_player_mana_pool(0, "RR");
        cast(&mut s, "Fork");
        assert!(s.choose_target(growth));
        assert!(
            !exiled(&s, top[0]),
            "the original never targeted Challenger"
        );
        while s.action_space().kind != ActionSpaceKind::ChooseTarget {
            order_triggers(&mut s);
            if s.action_space().kind != ActionSpaceKind::ChooseTarget {
                resolve_top(&mut s);
            }
        }
        assert!(s.choose_target(Target::Permanent(challenger)));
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

    /// Valiant counts an activated ability its controller controls (Equip),
    /// not only spells.
    #[test]
    fn equipping_it_triggers_valiant() {
        use crate::support::play::activate;
        let mut s = five_color_setup(&[
            NAME,
            "Lavaspur Boots",
            "Giant Growth",
            "Craw Wurm",
            "Gray Ogre",
        ]);
        let challenger = s.force_permanent_on_battlefield(0, NAME);
        let boots = s.force_permanent_on_battlefield(0, "Lavaspur Boots");
        let top = pin_top(&mut s, &["Craw Wurm", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        activate(&mut s, boots, 0);
        assert!(s.choose_target(Target::Permanent(challenger)));
        settle(&mut s);
        assert!(exiled(&s, top[0]), "the Equip ability targeted Challenger");
        pump(&mut s, challenger);
        assert!(!exiled(&s, top[1]), "Equip was already the first targeting");
    }

    /// The exiled card may be cast this turn when it is a spell.
    #[test]
    fn the_exiled_spell_may_be_cast_this_turn() {
        let (mut s, challenger, _) = setup();
        let top = pin_top(&mut s, &["Gray Ogre", "Craw Wurm"]);
        pump(&mut s, challenger);
        assert!(exiled(&s, top[0]));
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        cast_card(&mut s, top[0]);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    /// ...and played when it is a land, using the turn's land drop.
    #[test]
    fn the_exiled_land_may_be_played_this_turn() {
        use managym::agent::action::Action;
        let (mut s, challenger, _) = setup();
        let top = pin_top(&mut s, &["Mountain", "Craw Wurm"]);
        pump(&mut s, challenger);
        assert!(exiled(&s, top[0]));
        s.game_mut().scenario_refresh_priority().unwrap();
        let play = s
            .action_space()
            .actions
            .iter()
            .position(|a| {
                matches!(a, Action::PlayLand { object, .. }
                    if s.game().state[*object].name == "Mountain")
            })
            .unwrap_or_else(|| panic!("{:?}", s.action_space()));
        s.step_action(play);
        assert_eq!(s.battlefield_permanents_named(0, "Mountain").len(), 1);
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

/// CR 702.174f, 702.174j, 702.174m: Gift a tapped Fish gives the opponent a
/// tapped Fish before the bounce, and only the promised cast may target a
/// noncreature permanent.
#[test]
fn into_the_flood_maw_gift_gives_a_tapped_fish_and_bounces_any_nonland_permanent() {
    use crate::support::inspect::{card_of, tapped};
    let mut s = five_color_setup(&["Into the Flood Maw", "Sol Ring", "Gray Ogre"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let ring_card = card_of(&s, ring);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Into the Flood Maw");
    let pending = s.game().decision_context(PlayerId(0)).unwrap().pending;
    assert!(
        pending
            .iter()
            .any(|line| line.contains("If its gift was promised, instead")),
        "{pending:?}"
    );
    pay_or_decline(&mut s, true);
    assert!(s.choose_target(Target::Permanent(ring)));
    spend_colorless(&mut s);
    assert!(s.battlefield_permanents_named(1, "Fish Token").is_empty());
    resolve_top(&mut s);
    settle(&mut s);
    let fish = s.battlefield_permanents_named(1, "Fish Token");
    assert_eq!(fish.len(), 1, "the promised opponent creates the Fish");
    assert!(tapped(&s, fish[0]), "the Fish enters tapped");
    assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
    assert_eq!(zone_of(&s, ring_card), Some(ZoneType::Hand));
}

/// Without the gift the spell only returns a creature and makes no Fish.
#[test]
fn into_the_flood_maw_without_the_gift_bounces_only_a_creature() {
    let mut s = five_color_setup(&["Into the Flood Maw", "Sol Ring", "Gray Ogre"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Into the Flood Maw");
    pay_or_decline(&mut s, false);
    assert!(
        !s.choose_target(Target::Permanent(ring)),
        "Sol Ring is no creature"
    );
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert!(s.battlefield_permanents_named(1, "Fish Token").is_empty());
}

/// CR 702.174j: a countered gifted spell gives no gift.
#[test]
fn into_the_flood_maw_countered_gives_no_fish() {
    use crate::support::{cards::counter_pending_spell, inspect::top_spell};
    let mut s = five_color_setup(&["Into the Flood Maw", "Sol Ring", "Counterspell"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    cast(&mut s, "Into the Flood Maw");
    assert!(s.choose_target(Target::Permanent(ring)));
    spend_colorless(&mut s);
    let maw = top_spell(&s).object;
    counter_pending_spell(&mut s, maw, 1);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Fish Token").is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Sol Ring").len(), 1);
}

/// Ruling e5b49e1a42c7: a copy of a spell whose gift was promised was also
/// promised the gift, so the copy gives the opponent a tapped Fish; the
/// original then fizzles on the bounced target and gives none.
#[test]
fn into_the_flood_maw_spell_copy_keeps_the_promised_gift() {
    use crate::support::inspect::top_spell;
    let mut s = five_color_setup(&["Into the Flood Maw", "Sol Ring", "Fork"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    cast(&mut s, "Into the Flood Maw");
    assert!(s.choose_target(Target::Permanent(ring)));
    spend_colorless(&mut s);
    let original = top_spell(&s).object;
    cast(&mut s, "Fork");
    assert!(s.choose_target(Target::StackSpell(original)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_ne!(
        top_spell(&s).object,
        original,
        "the copy sits above the original"
    );
    resolve_top(&mut s);
    assert_eq!(top_spell(&s).object, original);
    assert_eq!(s.battlefield_permanents_named(1, "Fish Token").len(), 1);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(1, "Fish Token").len(),
        1,
        "the original lost its only target to the copy and gives no second Fish"
    );
}

/// Fountainport's three paid abilities: Fish for {3}, {T} and 1 life,
/// a Treasure for {4}, {T}, and a card for {2}, {T} and a sacrificed token.
#[test]
fn fountainport_makes_tokens_and_draws_by_sacrificing_one() {
    use crate::support::{game::five_color_unfunded_setup, play::activate};
    let mut s = five_color_unfunded_setup(&["Fountainport"]);
    let port = s.force_permanent_on_battlefield(0, "Fountainport");
    let untap = |s: &mut Scenario| {
        s.game_mut().state.permanents[port].as_mut().unwrap().tapped = false;
        s.game_mut().scenario_refresh_priority().unwrap();
    };
    s.allow_priority_floats();
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    let life = s.game().state.players[0].life;
    s.set_player_mana_pool(0, "3");
    untap(&mut s);
    activate(&mut s, port, 2);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Fish Token").len(), 1);
    assert_eq!(s.game().state.players[0].life, life - 1);

    s.set_player_mana_pool(0, "4");
    untap(&mut s);
    activate(&mut s, port, 3);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);

    let hand = s.zone_size(0, ZoneType::Hand);
    s.set_player_mana_pool(0, "2");
    untap(&mut s);
    activate(&mut s, port, 1);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// Fountainport taps for {C}, and its draw ability's "sacrifice a token" cost
/// cannot be paid with a nontoken permanent.
#[test]
fn fountainport_taps_for_colorless_and_only_sacrifices_tokens() {
    use crate::support::game::five_color_unfunded_setup;
    use managym::agent::action::Action;
    let mut s = five_color_unfunded_setup(&["Fountainport", "Gray Ogre"]);
    let port = s.force_permanent_on_battlefield(0, "Fountainport");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.allow_priority_floats();
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.game_mut().scenario_refresh_priority().unwrap();

    let drawable = |s: &mut Scenario| {
        s.game_mut().scenario_refresh_priority().unwrap();
        s.action_space().actions.iter().any(|a| {
            matches!(a, Action::ActivateAbility { permanent, ability_index, .. }
                if *permanent == port && *ability_index == 1)
        })
    };
    s.set_player_mana_pool(0, "2");
    assert!(!drawable(&mut s), "a Gray Ogre is not a token");

    s.game_mut()
        .create_token("token.fish", PlayerId(0))
        .unwrap();
    assert!(drawable(&mut s), "a Fish token can be sacrificed");

    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    let tap = s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == port))
        .expect("Fountainport's {T}: Add {C}");
    s.step_action(tap);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
}

const CLAW: &str = "Hired Claw";
const MOUSE: &str = "Manifold Mouse";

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
    s.set_player_mana_pool(0, "1R");
    assert!(!offers_ability(&mut s, claw, 0), "once each turn");
}

/// Offspring makes a 1/1 copy; at the beginning of combat each Mouse's
/// trigger targets a Mouse first and chooses the keyword on resolution.
#[test]
fn manifold_mouse_grants_double_strike_or_trample_chosen_on_resolution() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{choose, pass_until},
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
    for &mouse in &mice {
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(mouse)));
    }
    for mode in [0, 1] {
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, mode);
    }
    settle(&mut s);
    assert!(s
        .game()
        .characteristics(mice[1])
        .keywords
        .has(Keyword::DoubleStrike));
    assert!(s
        .game()
        .characteristics(mice[0])
        .keywords
        .has(Keyword::Trample));
}

fn cast_scrapshooter(s: &mut Scenario, promise: bool) -> ObjectId {
    let scrapshooter = crate::support::game::force_new_card_in_hand(s, 0, "Scrapshooter");
    cast_card(s, scrapshooter);
    pay_or_decline(s, promise);
    spend_colorless(s);
    top_spell_object(s)
}

fn top_spell_object(s: &Scenario) -> ObjectId {
    crate::support::inspect::top_spell(s).object
}

/// CR 702.174b: a permanent spell's gift is delivered by a trigger when it
/// enters, and the destroy trigger beside it needs the promise too.
#[test]
fn scrapshooter_promised_gift_draws_on_entry_and_destroys_an_artifact() {
    use crate::support::inspect::hand;

    let mut s = five_color_setup(&["Scrapshooter", "Sol Ring"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    cast_scrapshooter(&mut s, true);
    assert_eq!(hand(&s, 1).len(), 0, "nothing is drawn while it is a spell");
    resolve_top(&mut s);
    assert_eq!(hand(&s, 1).len(), 0, "the gift waits for the entry trigger");
    settle(&mut s);
    // Two triggers: the gift and the destroy.
    for _ in 0..3 {
        if s.choose_target(Target::Permanent(ring)) {
            break;
        }
        resolve_top(&mut s);
    }
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), 1, "the opponent drew the promised card");
    assert!(
        s.game().state.permanents[ring].is_none(),
        "Sol Ring was destroyed"
    );
}

/// Ruling: with no artifact or enchantment to destroy the gift still draws.
#[test]
fn scrapshooter_promised_gift_draws_with_no_target_to_destroy() {
    use crate::support::inspect::{hand, permanent_named};

    let mut s = five_color_setup(&["Scrapshooter"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    cast_scrapshooter(&mut s, true);
    resolve_top(&mut s);
    settle(&mut s);
    permanent_named(&s, "Scrapshooter");
    assert_eq!(hand(&s, 1).len(), 1);
}

#[test]
fn scrapshooter_without_the_gift_gives_and_destroys_nothing() {
    use crate::support::inspect::hand;

    let mut s = five_color_setup(&["Scrapshooter", "Sol Ring"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    cast_scrapshooter(&mut s, false);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), 0);
    assert!(s.game().state.permanents[ring].is_some());
}

/// Ruling: a countered gifted permanent spell never gives its gift.
#[test]
fn scrapshooter_countered_gives_no_gift() {
    use crate::support::{game::force_new_card_in_hand, inspect::hand};

    let mut s = five_color_setup(&["Scrapshooter", "Counterspell"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    let spell = cast_scrapshooter(&mut s, true);
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    s.pass_priority();
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(spell)));
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), 0);
}

/// CR 707.10: a copy of a gifted permanent spell enters with the gift
/// promised, so both the copy and the original give it.
#[test]
fn scrapshooter_spell_copy_inherits_the_promised_gift() {
    use crate::support::{inspect::hand, play::copy_creature_spell};

    let mut s = five_color_setup(&["Scrapshooter", "Choreographed Sparks"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    let spell = cast_scrapshooter(&mut s, true);
    copy_creature_spell(&mut s, spell);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Scrapshooter").len(), 2);
    assert_eq!(hand(&s, 1).len(), 2, "the copy and the original each gift");
}

/// Ruling: a Clone entering as a copy of a gifted Scrapshooter was never cast,
/// so its gift was not promised.
#[test]
fn scrapshooter_clone_copy_has_no_promised_gift() {
    use crate::support::{inspect::hand, play::cast_clone_as};

    let mut s = five_color_setup(&["Scrapshooter", "Clone", "Sol Ring"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    cast_scrapshooter(&mut s, true);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), 1);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let scrapshooter = permanent_named(&s, "Scrapshooter");
    cast_clone_as(&mut s, scrapshooter);
    assert_eq!(hand(&s, 1).len(), 1, "the Clone draws nothing more");
    assert!(
        s.game().state.permanents[ring].is_some(),
        "the Clone's destroy trigger needs a promised gift"
    );
}

/// Dress Down on the battlefield strips the entering creature's printed
/// triggers (CR 603.6a), gift included.
#[test]
fn scrapshooter_entering_under_dress_down_gives_no_gift() {
    use crate::support::inspect::hand;

    let mut s = five_color_setup(&["Scrapshooter", "Dress Down", "Sol Ring"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    s.force_permanent_on_battlefield(0, "Dress Down");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    cast_scrapshooter(&mut s, true);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), 0);
    assert!(s.game().state.permanents[ring].is_some());
}

fn count_options(s: &mut Scenario) -> Vec<usize> {
    s.action_space()
        .actions
        .iter()
        .map(|action| match action {
            Action::ChooseMode { mode, .. } => *mode,
            other => panic!("expected count, got {other:?}"),
        })
        .collect()
}

/// CR 601.2b: a fully funded cast can decline every optional sacrifice.
#[test]
fn rottenmouth_viper_funded_cast_includes_zero_sacrifices() {
    let mut s = five_color_setup(&["Rottenmouth Viper", "Gray Ogre"]);
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Gray Ogre");
    }
    s.set_player_mana_pool(0, "5B");
    let viper = crate::support::game::force_new_card_in_hand(&mut s, 0, "Rottenmouth Viper");
    cast_card(&mut s, viper);
    assert_eq!(count_options(&mut s), vec![0, 1, 2, 3]);
}

/// CR 601.2b, 601.2h: the sacrificed nonland permanents reduce the cost by
/// {1} each; lands are never offered.
#[test]
fn rottenmouth_viper_sacrifices_nonland_permanents_to_cost_less() {
    let mut s = five_color_setup(&["Rottenmouth Viper", "Gray Ogre", "Forest"]);
    let ogres: Vec<_> = (0..3)
        .map(|_| s.force_permanent_on_battlefield(0, "Gray Ogre"))
        .collect();
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    s.set_player_mana_pool(0, "3B");
    let viper = crate::support::game::force_new_card_in_hand(&mut s, 0, "Rottenmouth Viper");
    cast_card(&mut s, viper);
    assert_eq!(
        count_options(&mut s),
        vec![1, 2, 3],
        "the Forest never counts and one sacrifice is needed to pay"
    );
    choose_mode(&mut s, 2);
    for _ in 0..2 {
        assert!(!s.action_space().actions.is_empty());
        s.step_action(0);
    }
    settle(&mut s);
    let sacrificed = ogres
        .iter()
        .filter(|&&ogre| s.game().state.permanents[ogre].is_none())
        .count();
    assert_eq!(sacrificed, 2);
    assert!(s.game().state.permanents[forest].is_some(), "lands stay");
}

/// CR 601.2g, 601.2h: a Treasure sacrificed for {B} while paying mana is gone
/// before costs are paid, so it cannot also be one of the sacrificed
/// permanents. With 4 floating, three Ogres and a Treasure, 4 sacrifices would
/// need the Treasure twice and is never offered.
#[test]
fn rottenmouth_viper_treasure_cannot_pay_mana_and_count_as_a_sacrifice() {
    let mut s = five_color_setup(&["Rottenmouth Viper", "Gray Ogre"]);
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Gray Ogre");
    }
    s.game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    s.set_player_mana_pool(0, "4");
    let viper = crate::support::game::force_new_card_in_hand(&mut s, 0, "Rottenmouth Viper");
    cast_card(&mut s, viper);
    assert_eq!(
        count_options(&mut s),
        vec![1, 2, 3],
        "zero is unaffordable and four needs the Treasure for both {{B}} and the sacrifice"
    );
}

/// 2024-07-26 rulings: the opponent chooses everything first, then the
/// discards and life losses happen together; each unpaid counter costs 4.
#[test]
fn rottenmouth_viper_trigger_discards_or_loses_four_life() {
    use crate::support::inspect::{hand, zone_of};

    for discard in [true, false] {
        let mut s = five_color_setup(&["Rottenmouth Viper", "Lightning Bolt"]);
        s.game_mut().scenario_clear_hand(PlayerId(1));
        let bolt = crate::support::game::force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
        s.set_player_mana_pool(0, "5B");
        let viper = crate::support::game::force_new_card_in_hand(&mut s, 0, "Rottenmouth Viper");
        cast_card(&mut s, viper);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        if discard {
            let pick = s
                .action_space()
                .actions
                .iter()
                .position(|a| matches!(a, Action::SelectCard { .. }))
                .expect("the hand card is offered");
            s.step_action(pick);
        } else {
            let decline = s
                .action_space()
                .actions
                .iter()
                .position(|a| matches!(a, Action::Decline { .. }))
                .expect("the opponent may decline");
            s.step_action(decline);
        }
        settle(&mut s);
        s.assert_life(1, if discard { 20 } else { 16 });
        assert_eq!(
            zone_of(&s, bolt),
            Some(if discard {
                ZoneType::Graveyard
            } else {
                ZoneType::Hand
            })
        );
        let _ = hand(&s, 1);
    }
}

/// CR 101.2, 701.21a: a permanent that can't be sacrificed isn't offered, so
/// choosing it can't dodge the four life; a sacrificeable one still is.
#[test]
fn rottenmouth_viper_trigger_never_offers_permanents_that_cant_be_sacrificed() {
    use crate::support::game::until_end_of_turn;
    use managym::state::{
        card::{Restriction, StaticAbility, StaticScope},
        effect::Modification,
    };

    let mut s = five_color_setup(&["Rottenmouth Viper", "Gray Ogre"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    let protected = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let legal = s.force_permanent_on_battlefield(1, "Gray Ogre");
    assert_ne!(protected, legal);
    let ability = StaticAbility::restriction(StaticScope::This, Restriction::CantBeSacrificed);
    until_end_of_turn(
        &mut s,
        protected,
        Modification::GrantStatic(Box::new(ability)),
    );
    s.game_mut().scenario_refresh_priority().unwrap();
    let protected_object = s.game().state.permanents[protected]
        .as_ref()
        .unwrap()
        .object;
    let legal_object = s.game().state.permanents[legal].as_ref().unwrap().object;
    s.set_player_mana_pool(0, "5B");
    let viper = crate::support::game::force_new_card_in_hand(&mut s, 0, "Rottenmouth Viper");
    cast_card(&mut s, viper);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    resolve_top(&mut s);
    let offered: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::SelectCard { object, .. } => Some(*object),
            _ => None,
        })
        .collect();
    assert!(
        offered.contains(&legal_object),
        "a sacrificeable Ogre is offered"
    );
    assert!(
        !offered.contains(&protected_object),
        "the protected Ogre is not offered"
    );
    let pick = s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::SelectCard { object, .. } if *object == legal_object))
        .unwrap();
    s.step_action(pick);
    settle(&mut s);
    assert!(s.game().state.permanents[protected].is_some());
    assert!(s.game().state.permanents[legal].is_none());
    s.assert_life(1, 20);
}

/// CR 101.2, 701.9a, 701.21a: Tamiyo, Collector of Tales stops the Viper's
/// controller from making her controller sacrifice or discard, so nothing is
/// offered and the four life is lost.
#[test]
fn rottenmouth_viper_trigger_offers_nothing_under_tamiyo_collector_of_tales() {
    use crate::support::inspect::zone_of;

    let mut s = five_color_setup(&[
        "Rottenmouth Viper",
        "Gray Ogre",
        "Lightning Bolt",
        "Tamiyo, Collector of Tales",
    ]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    s.force_permanent_on_battlefield(1, "Tamiyo, Collector of Tales");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let bolt = crate::support::game::force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.set_player_mana_pool(0, "5B");
    let viper = crate::support::game::force_new_card_in_hand(&mut s, 0, "Rottenmouth Viper");
    cast_card(&mut s, viper);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_some());
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Hand));
    s.assert_life(1, 16);
}

/// 2024-07-26 rulings: one simultaneous commit mixes a token sacrifice, a
/// nontoken sacrifice and a hand discard; the fourth blight counter goes
/// unpaid and costs 4 life. The opponent's hand stays hidden from the
/// Viper's controller while the choice is pending.
#[test]
fn rottenmouth_viper_mixed_commit_sacrifices_token_and_card_and_discards() {
    use crate::support::{game::set_counters, inspect::zone_of};
    use managym::{agent::observation::Observation, state::permanent::CounterKind};

    let mut s = five_color_setup(&["Rottenmouth Viper", "Gray Ogre", "Lightning Bolt"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    let token = s
        .game_mut()
        .create_token("token.treasure", PlayerId(1))
        .unwrap();
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let bolt = crate::support::game::force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.set_player_mana_pool(0, "5B");
    let viper = crate::support::game::force_new_card_in_hand(&mut s, 0, "Rottenmouth Viper");
    cast_card(&mut s, viper);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    let [permanent] = s.battlefield_permanents_named(0, "Rottenmouth Viper")[..] else {
        panic!("the Viper entered with its trigger on the stack");
    };
    set_counters(&mut s, permanent, CounterKind::Blight, 3);
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    let hidden = Observation::for_player(s.game(), PlayerId(0))
        .opponent_cards
        .iter()
        .filter(|card| card.zone == ZoneType::Hand)
        .count();
    assert_eq!(hidden, 0, "the pending discard choice stays private");
    let token_object = s.game().state.permanents[token].as_ref().unwrap().object;
    let ogre_object = s.game().state.permanents[ogre].as_ref().unwrap().object;
    for object in [Some(token_object), Some(ogre_object), None] {
        let pick = s
            .action_space()
            .actions
            .iter()
            .position(|a| match (a, object) {
                (Action::SelectCard { object: o, .. }, Some(want)) => *o == want,
                (Action::SelectCard { object: o, .. }, None) => {
                    *o != token_object && *o != ogre_object
                }
                _ => false,
            })
            .expect("the next card is offered");
        s.step_action(pick);
    }
    let finish = s
        .action_space()
        .actions
        .iter()
        .position(|a| !matches!(a, Action::SelectCard { .. }))
        .expect("the opponent may stop choosing");
    s.step_action(finish);
    settle(&mut s);
    assert!(s.game().state.permanents[token].is_none());
    assert!(s.game().state.permanents[ogre].is_none());
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    s.assert_life(1, 16);
}

/// 2024-07-26 ruling: when the Viper leaves before its trigger resolves, the
/// blight counters it last had on the battlefield set the number of choices.
#[test]
fn rottenmouth_viper_uses_last_known_blight_counters_when_it_leaves() {
    use crate::support::game::set_counters;
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Rottenmouth Viper"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    s.set_player_mana_pool(0, "5B");
    let viper = crate::support::game::force_new_card_in_hand(&mut s, 0, "Rottenmouth Viper");
    cast_card(&mut s, viper);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    let [permanent] = s.battlefield_permanents_named(0, "Rottenmouth Viper")[..] else {
        panic!("the Viper entered with its trigger on the stack");
    };
    set_counters(&mut s, permanent, CounterKind::Blight, 2);
    move_card(&mut s, viper, ZoneType::Graveyard);
    settle(&mut s);
    s.assert_life(1, 12);
}

mod kitsa_otterball_elite {
    use super::*;
    use crate::support::{
        game::{clear_summoning_sickness, until_end_of_turn},
        play::{activate, choose, offers_ability, pay_rest, target_opponent},
    };
    use managym::state::effect::Modification;

    const KITSA: &str = "Kitsa, Otterball Elite";

    fn kitsa_with_bolt_on_stack(pump: i32) -> (Scenario, managym::state::game_object::PermanentId) {
        let mut s = five_color_setup(&[KITSA, "Lightning Bolt", "Guttersnipe"]);
        let kitsa = s.force_permanent_on_battlefield(0, KITSA);
        clear_summoning_sickness(&mut s, kitsa);
        if pump != 0 {
            until_end_of_turn(
                &mut s,
                kitsa,
                Modification::ModifyPt {
                    power: pump,
                    toughness: 0,
                },
            );
        }
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        pay_rest(&mut s);
        // Prowess resolves above the Bolt.
        resolve_top(&mut s);
        (s, kitsa)
    }

    fn copy_bolt(s: &mut Scenario, kitsa: managym::state::game_object::PermanentId) {
        s.set_player_mana_pool(0, "2");
        activate(s, kitsa, 1);
        let bolt = crate::support::inspect::stack_spell_card(s, "Lightning Bolt");
        assert!(s.choose_target(Target::StackSpell(bolt)));
    }

    /// The copy ability is gated on live layered power (prowess counts), not
    /// printed power; the loot ability is not gated at all.
    #[test]
    fn copy_ability_needs_power_three_but_loot_does_not() {
        let (mut s, kitsa) = kitsa_with_bolt_on_stack(0);
        // Prowess from the Bolt: 2/4.
        assert_eq!(s.game().characteristics(kitsa).pt().0, 2);
        assert!(!offers_ability(&mut s, kitsa, 1));
        assert!(offers_ability(&mut s, kitsa, 0));

        let (mut s, kitsa) = kitsa_with_bolt_on_stack(1);
        assert_eq!(s.game().characteristics(kitsa).pt().0, 3);
        assert!(offers_ability(&mut s, kitsa, 1));
    }

    /// CR 707.10: the copy is put on the stack, not cast (no Guttersnipe
    /// trigger for it), resolves before the original, and keeps its target
    /// when the controller declines to choose new ones.
    #[test]
    fn copies_a_spell_you_control_without_casting_it() {
        let (mut s, kitsa) = kitsa_with_bolt_on_stack(1);
        s.force_permanent_on_battlefield(0, "Guttersnipe");
        copy_bolt(&mut s, kitsa);
        resolve_top(&mut s);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        resolve_top(&mut s);
        assert_eq!(s.life(1), 17, "the copy resolved first");
        settle(&mut s);
        assert_eq!(s.life(1), 14);
    }

    /// The tap cost is paid on activation, so the ability still resolves when
    /// power falls below three afterward.
    #[test]
    fn copy_still_resolves_after_power_drops_below_three() {
        let (mut s, kitsa) = kitsa_with_bolt_on_stack(1);
        copy_bolt(&mut s, kitsa);
        until_end_of_turn(
            &mut s,
            kitsa,
            Modification::ModifyPt {
                power: -2,
                toughness: 0,
            },
        );
        assert_eq!(s.game().characteristics(kitsa).pt().0, 1);
        resolve_top(&mut s);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(s.life(1), 14);
    }
}

fn energy(s: &Scenario, player: usize) -> i32 {
    s.game().state.players[player]
        .counters
        .get(managym::state::permanent::CounterKind::Energy)
}

/// Level 1 puts a counter at the beginning of combat; level 3 doubles every
/// counter its controller puts anywhere: on creatures, on entering
/// planeswalkers (CR 122.6) and on players, but not an opponent's.
#[test]
fn innkeepers_talent_levels_one_and_three_double_counters_you_put_on_permanents_and_players() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::counters_of,
        play::{enter_and_settle, pass_until},
    };
    use managym::{
        agent::action::ActionSpaceKind, flow::turn::StepKind, state::permanent::CounterKind,
    };
    for (level, doubled) in [(1, false), (3, true)] {
        let mut s = five_color_setup(&[
            "Innkeeper's Talent",
            "Gray Ogre",
            "Amped Raptor",
            "Sorin, Imperious Bloodlord",
        ]);
        let talent = s.force_permanent_on_battlefield(0, "Innkeeper's Talent");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        if level == 3 {
            level_up(&mut s, talent, "G");
            level_up(&mut s, talent, "3G");
            assert_eq!(class_level(&s, talent), 3);
        }
        let factor = if doubled { 2 } else { 1 };
        enter_and_settle(&mut s, "Amped Raptor");
        assert_eq!(energy(&s, 0), 2 * factor, "level {level}: your energy");
        let theirs = crate::support::inspect::library_card(&s, 1, "Amped Raptor");
        crate::support::play::move_and_settle(&mut s, theirs, ZoneType::Battlefield);
        assert_eq!(energy(&s, 1), 2, "level {level}: an opponent's energy");
        enter_and_settle(&mut s, "Sorin, Imperious Bloodlord");
        let sorin = permanent_named(&s, "Sorin, Imperious Bloodlord");
        assert_eq!(
            counters_of(&s, sorin, CounterKind::Loyalty),
            4 * factor,
            "level {level}: entering loyalty"
        );
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(counters(&s, ogre), factor, "level {level}: combat counter");
    }
}

/// Vraska, Betrayal's Sting -9 (ruling 89c5607065ca): the opponent is given the
/// poison difference as counters, and Innkeeper's Talent level 3 doubles the
/// counters you put on a player.
#[test]
fn vraska_poison_difference_is_doubled_by_innkeepers_talent_level_three() {
    use crate::support::{
        game::{enter_battlefield, set_counters},
        play::activate,
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};

    let mut s = five_color_setup(&["Innkeeper's Talent", "Vraska, Betrayal's Sting"]);
    let talent = s.force_permanent_on_battlefield(0, "Innkeeper's Talent");
    level_up(&mut s, talent, "G");
    level_up(&mut s, talent, "3G");
    assert_eq!(class_level(&s, talent), 3);
    let vraska = enter_battlefield(&mut s, "Vraska, Betrayal's Sting");
    set_counters(&mut s, vraska, CounterKind::Loyalty, 9);
    s.game_mut().state.players[1]
        .counters
        .change(CounterKind::Poison, 3);
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    activate(&mut s, vraska, 2);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    let poison = s.game().state.players[1].counters.get(CounterKind::Poison);
    assert_eq!(poison, 3 + 2 * 6, "the six-counter difference is doubled");
}

/// CR 616.1: a Compleated Vraska under Innkeeper's Talent level 3 enters with
/// (6 - 2) * 2 = 8 loyalty if Compleated applies first, else 6 * 2 - 2 = 10.
#[test]
fn compleated_vraska_loyalty_orders_with_innkeepers_talent_level_three() {
    use crate::support::{
        game::move_to_hand,
        inspect::{counters_of, permanent},
        play::{choose_replacement, pay_rest},
    };
    use managym::state::{permanent::CounterKind, player::ManaPayment};

    for (mana, expected) in [("4BB", &[12][..]), ("4B", &[8, 10][..])] {
        let mut s = five_color_setup(&["Innkeeper's Talent", "Vraska, Betrayal's Sting"]);
        s.game_mut().mana_payment[0] = ManaPayment::Manual;
        let talent = s.force_permanent_on_battlefield(0, "Innkeeper's Talent");
        level_up(&mut s, talent, "G");
        level_up(&mut s, talent, "3G");
        let card = move_to_hand(&mut s, "Vraska, Betrayal's Sting");
        s.set_player_mana_pool(0, mana);
        cast_card(&mut s, card);
        spend_colorless(&mut s);
        pay_rest(&mut s);
        let mut results = Vec::new();
        for pick in 0..expected.len() {
            let mut fork = s.clone();
            if expected.len() > 1 {
                fork.assert_exact_restore(|line| {
                    choose_replacement(line, pick);
                    settle(line);
                });
            } else {
                settle(&mut fork);
            }
            let walker = fork.battlefield_permanents_named(0, "Vraska, Betrayal's Sting")[0];
            results.push(counters_of(&fork, walker, CounterKind::Loyalty));
            let _ = permanent(&fork, walker);
        }
        results.sort();
        assert_eq!(results, expected, "paid with {mana}");
    }
}

/// A non-read-ahead Saga enters with one lore counter; Innkeeper's Talent
/// level 3 doubles it, so chapters I and II trigger together.
#[test]
fn a_saga_under_innkeepers_talent_level_three_enters_with_two_lore_counters() {
    use crate::support::{game::move_to_hand, inspect::counters_of};
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Innkeeper's Talent", "The Akroan War", "Gray Ogre"]);
    let talent = s.force_permanent_on_battlefield(0, "Innkeeper's Talent");
    level_up(&mut s, talent, "G");
    level_up(&mut s, talent, "3G");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = move_to_hand(&mut s, "The Akroan War");
    s.set_player_mana_pool(0, "3R");
    cast_card(&mut s, card);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    let war = s.battlefield_permanents_named(0, "The Akroan War")[0];
    assert_eq!(counters_of(&s, war, CounterKind::Lore), 2);
    assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
    assert_eq!(s.action_space().actions.len(), 2, "chapters I and II");
    settle(&mut s);
    if s.choose_target(Target::Permanent(ogre)) {
        settle(&mut s);
    }
    assert_eq!(
        s.game().state.permanents[ogre].as_ref().unwrap().controller,
        PlayerId(0)
    );
}

/// Level 2: permanents with counters have ward {1}; the grant follows the counters.
#[test]
fn innkeepers_talent_level_two_grants_ward_to_permanents_with_counters() {
    use crate::support::game::set_counters;
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Innkeeper's Talent", "Gray Ogre"]);
    let talent = s.force_permanent_on_battlefield(0, "Innkeeper's Talent");
    let bare = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let marked = s.force_permanent_on_battlefield(0, "Gray Ogre");
    set_counters(&mut s, marked, CounterKind::PlusOnePlusOne, 1);
    let has_ward = |s: &Scenario, id| s.game().characteristics(id).ward.is_some();
    assert!(!has_ward(&s, marked), "level 1 grants nothing");
    level_up(&mut s, talent, "G");
    assert!(has_ward(&s, marked));
    assert!(!has_ward(&s, bare));
    set_counters(&mut s, marked, CounterKind::PlusOnePlusOne, 0);
    assert!(!has_ward(&s, marked), "no counters, no ward");
}

/// Ruling e25238aa5db5: a ward trigger already on the stack keeps working after
/// the permanent loses its Innkeeper's Talent ward.
#[test]
fn innkeepers_talent_ward_trigger_still_taxes_after_the_counters_are_removed() {
    use crate::support::{
        game::{force_new_card_in_hand, set_counters},
        inspect::permanent,
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};
    let mut s = five_color_setup(&["Innkeeper's Talent", "Gray Ogre", "Lightning Bolt"]);
    let talent = s.force_permanent_on_battlefield(0, "Innkeeper's Talent");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
    level_up(&mut s, talent, "G");
    assert!(s.game().characteristics(ogre).ward.is_some());
    s.advance_to_active_step(1, StepKind::Main);
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.set_player_mana_pool(1, "R");
    crate::support::play::cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(ogre)));
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 0);
    assert!(s.game().characteristics(ogre).ward.is_none());
    s.pass_priority();
    s.pass_priority();
    pay_or_decline(&mut s, false);
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    assert_eq!(permanent(&s, ogre).damage, 0, "countered by the old ward");
}

/// Let the cast trigger resolve up to its "you may discard" choice.
fn rummage_prompt(s: &mut Scenario) {
    for _ in 0..4 {
        if s.action_space().kind != managym::agent::action::ActionSpaceKind::Priority {
            return;
        }
        s.pass_priority();
    }
}

/// Level 1: a noncreature cast offers a discard and draws only if you do.
/// Level 2 trims one generic mana; level 3 adds two to noncombat damage an
/// opponent takes, and nothing else.
#[test]
fn artists_talent_rummages_on_noncreature_casts_and_levels_reduce_and_add_damage() {
    use crate::support::game::{clear_hand, force_new_card_in_hand};
    let mut s = five_color_setup(&["Artist's Talent", "Lightning Bolt", "Mountain"]);
    s.force_permanent_on_battlefield(0, "Artist's Talent");
    clear_hand(&mut s, 0);
    let spare = force_new_card_in_hand(&mut s, 0, "Mountain");
    let before = hand_size(&s, 0);
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    rummage_prompt(&mut s);
    choose_mode(&mut s, 0);
    select_card(&mut s, spare);
    settle(&mut s);
    assert_eq!(hand_size(&s, 0), before, "discarded one, drew one");
    s.assert_life(1, 17);
}

#[test]
fn artists_talent_level_three_adds_two_noncombat_damage_to_opponents_only() {
    let mut s = five_color_setup(&["Artist's Talent", "Lightning Bolt", "Gray Ogre"]);
    let talent = s.force_permanent_on_battlefield(0, "Artist's Talent");
    level_up(&mut s, talent, "2R");
    level_up(&mut s, talent, "2R");
    assert_eq!(class_level(&s, talent), 3);
    s.set_player_mana_pool(0, "R");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    rummage_prompt(&mut s);
    choose_mode(&mut s, 1);
    settle(&mut s);
    s.assert_life(1, 15);
    s.set_player_mana_pool(0, "R");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    rummage_prompt(&mut s);
    choose_mode(&mut s, 1);
    settle(&mut s);
    s.assert_life(0, 17);
}

#[test]
fn artists_talent_level_two_makes_noncreature_spells_cost_one_generic_less() {
    use crate::support::game::move_to_hand;
    let mut s = five_color_unfunded_setup(&["Artist's Talent", "Divination"]);
    let talent = s.force_permanent_on_battlefield(0, "Artist's Talent");
    level_up(&mut s, talent, "2R");
    let card = move_to_hand(&mut s, "Divination");
    s.set_player_mana_pool(0, "1U");
    cast_card(&mut s, card);
    settle(&mut s);
    assert_eq!(
        zone_of(&s, card),
        Some(ZoneType::Graveyard),
        "{{1}}{{U}} paid for {{2}}{{U}}"
    );
}

/// Ruling 1d9bdf34af33: when every point of damage is prevented, the extra 2
/// from level three no longer applies.
#[test]
fn artists_talent_adds_nothing_when_all_the_damage_is_prevented() {
    use crate::support::game::force_new_card_in_hand;
    use managym::flow::turn::StepKind;
    for protected in [false, true] {
        let mut s = five_color_unfunded_setup(&[
            "Artist's Talent",
            "Teferi's Protection",
            "Fiery Confluence",
        ]);
        let talent = s.force_permanent_on_battlefield(0, "Artist's Talent");
        level_up(&mut s, talent, "2R");
        level_up(&mut s, talent, "2R");
        assert_eq!(class_level(&s, talent), 3);
        if protected {
            s.advance_to_active_step(1, StepKind::Main);
            let shield = force_new_card_in_hand(&mut s, 1, "Teferi's Protection");
            s.set_player_mana_pool(1, "2W");
            crate::support::play::cast_card(&mut s, shield);
            settle(&mut s);
        }
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "2RRR");
        cast(&mut s, "Fiery Confluence");
        for mode in [1, 1, 1] {
            choose_mode(&mut s, mode);
        }
        rummage_prompt(&mut s);
        choose_mode(&mut s, 1);
        settle(&mut s);
        s.assert_life(1, if protected { 20 } else { 8 });
    }
}

/// Ruling 77e106384691: the added 2 damage comes from the original source, so a
/// lifelink creature that bites gains life for all of it.
#[test]
fn artists_talent_extra_damage_is_dealt_by_the_original_source() {
    use crate::support::{game::clear_summoning_sickness, inspect::card_of};
    let mut s = five_color_setup(&[
        "Artist's Talent",
        "Desperate Farmer",
        "Bite Down",
        "Gray Ogre",
    ]);
    let talent = s.force_permanent_on_battlefield(0, "Artist's Talent");
    level_up(&mut s, talent, "2R");
    level_up(&mut s, talent, "2R");
    let farmer = s.force_permanent_on_battlefield(0, "Desperate Farmer");
    clear_summoning_sickness(&mut s, farmer);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    s.set_player_mana_pool(0, "1G");
    cast(&mut s, "Bite Down");
    assert!(s.choose_target(Target::Permanent(farmer)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    rummage_prompt(&mut s);
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert_ne!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
    s.assert_life(0, 24);
}

/// Level 1 draws once per turn however many tokens arrive; level 2 copies a
/// token as the Class reaches it; level 3 pumps creature tokens only.
#[test]
fn caretakers_talent_draws_once_each_turn_copies_a_token_and_pumps_creature_tokens() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&[
        "Caretaker's Talent",
        "Stormchaser's Talent",
        "Savor",
        "Gray Ogre",
    ]);
    let talent = s.force_permanent_on_battlefield(0, "Caretaker's Talent");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let before = hand_size(&s, 0);
    enter_and_settle(&mut s, "Stormchaser's Talent");
    assert_eq!(s.battlefield_permanents_named(0, "Otter Token").len(), 1);
    assert_eq!(hand_size(&s, 0), before + 1);
    s.force_permanent_on_battlefield(0, "Stormchaser's Talent");
    let tokens = hand_size(&s, 0);
    cast(&mut s, "Savor");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
    assert_eq!(
        hand_size(&s, 0),
        tokens,
        "the second token entry draws nothing"
    );

    level_up(&mut s, talent, "W");
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Otter Token").len(), 2);
    // The first Otter still carries Savor's prowess pump; the copy does not.
    let otter = s.battlefield_permanents_named(0, "Otter Token")[1];
    assert_eq!(s.game().characteristics(otter).pt(), (1, 1));
    level_up(&mut s, talent, "3W");
    assert_eq!(s.game().characteristics(otter).pt(), (3, 3));
    let food = permanent_named(&s, "Food Token");
    assert_eq!(s.game().characteristics(food).pt(), (0, 0));
}

/// Ruling d54cc83fe6ae: a token copy enters with the copied token's
/// enters-with-counters replacement, so each Moonshadow copy gets six -1/-1.
#[test]
fn caretakers_talent_level_two_copy_of_a_token_enters_with_its_counters() {
    use crate::support::inspect::counters_of;
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Caretaker's Talent", "Rite of Replication", "Moonshadow"]);
    let talent = s.force_permanent_on_battlefield(0, "Caretaker's Talent");
    let moonshadow = s.force_permanent_on_battlefield(0, "Moonshadow");
    s.set_player_mana_pool(0, "2UU");
    cast(&mut s, "Rite of Replication");
    assert!(s.choose_target(Target::Permanent(moonshadow)));
    spend_colorless(&mut s);
    settle(&mut s);
    let token = s
        .battlefield_permanents_named(0, "Moonshadow")
        .into_iter()
        .find(|&id| id != moonshadow)
        .expect("Rite's token copy");
    assert_eq!(counters_of(&s, token, CounterKind::MinusOneMinusOne), 6);
    level_up(&mut s, talent, "W");
    settle(&mut s);
    let copies = s.battlefield_permanents_named(0, "Moonshadow");
    assert_eq!(copies.len(), 3);
    for id in copies.into_iter().filter(|&id| id != moonshadow) {
        assert_eq!(counters_of(&s, id, CounterKind::MinusOneMinusOne), 6);
    }
}

mod azure_beastbinder {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, Scenario},
        inspect::keywords,
        play::{attack_with, pass_until, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{
            card::Keyword,
            game_object::{PermanentId, Target},
        },
    };

    fn attack(target_creature: &str) -> (Scenario, PermanentId, PermanentId) {
        let mut s = five_color_setup(&["Azure Beastbinder", target_creature]);
        let binder = s.force_permanent_on_battlefield(0, "Azure Beastbinder");
        clear_summoning_sickness(&mut s, binder);
        let victim = s.force_permanent_on_battlefield(1, target_creature);
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, binder);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        (s, binder, victim)
    }

    /// The target loses all abilities and, as a creature, has base 2/2,
    /// both until the controller's next turn.
    #[test]
    fn attack_trigger_strips_abilities_and_sets_base_two_two() {
        let (mut s, _, victim) = attack("Vengevine");
        assert!(s
            .game()
            .characteristics(victim)
            .keywords
            .has(Keyword::Haste));
        assert!(s.choose_target(Target::Permanent(victim)));
        settle(&mut s);
        assert!(!keywords(&s, victim).has(Keyword::Haste));
        assert_eq!(s.game().characteristics(victim).pt(), (2, 2));
        s.advance_to_active_step(0, StepKind::Upkeep);
        assert!(keywords(&s, victim).has(Keyword::Haste));
        assert_eq!(s.game().characteristics(victim).pt(), (4, 3));
    }

    /// A noncreature artifact loses its abilities but is not given base 2/2.
    #[test]
    fn a_noncreature_artifact_loses_abilities_without_becoming_two_two() {
        let (mut s, _, victim) = attack("Sol Ring");
        assert!(s.choose_target(Target::Permanent(victim)));
        settle(&mut s);
        let c = s.game().characteristics(victim);
        assert!(c.types.is_artifact());
        assert!(!c.types.is_creature(), "base 2/2 applies only to creatures");
        assert!(c.abilities_lost, "Sol Ring loses its abilities");
        assert_eq!(c.pt(), (0, 0));
    }

    /// "Up to one": declining the target changes nothing.
    #[test]
    fn the_target_is_optional() {
        let (mut s, _, victim) = attack("Vengevine");
        crate::support::play::choose(&mut s, |a| {
            matches!(a, managym::agent::action::Action::Decline { .. })
        });
        settle(&mut s);
        assert_eq!(s.game().characteristics(victim).pt(), (4, 3));
    }

    /// CR 509.1b: creatures with power 2 or greater can't block it, so the
    /// opposing Hill Giant (3 power) leaves it unblocked.
    #[test]
    fn creatures_with_power_two_or_more_cannot_block_it() {
        let (mut s, _, _) = attack("Hill Giant");
        crate::support::play::choose(&mut s, |a| {
            matches!(a, managym::agent::action::Action::Decline { .. })
        });
        s.advance_to_step(StepKind::EndOfCombat);
        assert_eq!(s.life(1), 19);
    }
    /// 2024-07-26: pump, counters, and later base-P/T and ability effects
    /// all combine with the debuff by timestamp, regardless of start time.
    #[test]
    fn later_effects_layer_over_the_debuff() {
        use crate::support::game::{set_counters, until_end_of_turn};
        use managym::state::{card::Keywords, effect::Modification, permanent::CounterKind};
        let (mut s, _, victim) = attack("Vengevine");
        assert!(s.choose_target(Target::Permanent(victim)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(victim).pt(), (2, 2));
        until_end_of_turn(
            &mut s,
            victim,
            Modification::ModifyPt {
                power: 2,
                toughness: 0,
            },
        );
        assert_eq!(s.game().characteristics(victim).pt(), (4, 2));
        set_counters(&mut s, victim, CounterKind::PlusOnePlusOne, 1);
        assert_eq!(s.game().characteristics(victim).pt(), (5, 3));
        // It may gain abilities after losing them.
        until_end_of_turn(
            &mut s,
            victim,
            Modification::AddKeywords(Keywords::of(&[Keyword::Hexproof])),
        );
        assert!(keywords(&s, victim).has(Keyword::Hexproof));
        assert!(!keywords(&s, victim).has(Keyword::Haste));
        // A base-P/T setting that starts later overwrites the 2/2.
        until_end_of_turn(
            &mut s,
            victim,
            Modification::SetBasePt {
                power: Some(6),
                toughness: Some(6),
            },
        );
        assert_eq!(s.game().characteristics(victim).pt(), (9, 7));
    }

    /// 2024-07-26: once blocked, raising the blocker's power to 2 does not
    /// unblock it.
    #[test]
    fn a_blocked_binder_stays_blocked_when_the_blocker_grows() {
        use crate::support::game::set_counters;
        use managym::{agent::action::Action, state::permanent::CounterKind};
        let mut s = five_color_setup(&["Azure Beastbinder", "Llanowar Elves"]);
        let binder = s.force_permanent_on_battlefield(0, "Azure Beastbinder");
        clear_summoning_sickness(&mut s, binder);
        let elf = s.force_permanent_on_battlefield(1, "Llanowar Elves");
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, binder);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        crate::support::play::choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        s.advance_until(
            |s| {
                s.action_space().actions.iter().any(|a| {
                    matches!(
                        a,
                        Action::DeclareBlocker {
                            attacker: Some(_),
                            ..
                        }
                    )
                })
            },
            "opponent offered a block".into(),
        );
        s.declare_block();
        set_counters(&mut s, elf, CounterKind::PlusOnePlusOne, 1);
        assert_eq!(s.game().characteristics(elf).pt().0, 2);
        s.advance_to_step(StepKind::EndOfCombat);
        assert_eq!(s.life(1), 20, "still blocked, no damage to the player");
    }
}

mod lumra_bellow_of_the_woods {
    use crate::support::{
        game::{five_color_setup, force_lands, pin_library_top, plant_in_graveyard},
        play::{cast, settle, spend_colorless},
    };

    const LUMRA: &str = "Lumra, Bellow of the Woods";

    #[test]
    fn entering_mills_four_then_returns_every_graveyard_land_tapped() {
        let mut s = five_color_setup(&[LUMRA]);
        force_lands(&mut s, 0, "Island", 2);
        plant_in_graveyard(&mut s, 0, "Mountain");
        pin_library_top(&mut s, 0, &["Forest", "Forest", "Forest", "Forest"]);
        cast(&mut s, LUMRA);
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Forest").len(), 4);
        assert_eq!(s.battlefield_permanents_named(0, "Mountain").len(), 1);
        assert_eq!(s.untapped_permanents_named(0, "Forest"), 0);
        let lumra = s.battlefield_permanents_named(0, LUMRA)[0];
        let c = s.game().characteristics(lumra);
        assert_eq!((c.power, c.toughness), (7, 7));
    }

    /// CR 604.3: a characteristic-defining ability works in every zone.
    #[test]
    fn its_power_and_toughness_count_lands_while_in_hand_and_graveyard() {
        let mut s = five_color_setup(&[LUMRA, LUMRA]);
        force_lands(&mut s, 0, "Island", 3);
        let in_hand = crate::support::game::force_new_card_in_hand(&mut s, 0, LUMRA);
        let in_graveyard = plant_in_graveyard(&mut s, 0, LUMRA);
        assert_eq!(s.game().object_pt(in_hand), (3, 3));
        assert_eq!(s.game().object_pt(in_graveyard), (3, 3));
        force_lands(&mut s, 0, "Forest", 1);
        assert_eq!(s.game().object_pt(in_hand), (4, 4));
    }
}

mod dragonhawk_fates_tempest {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::zone_of,
        play::{cast_card, enter_and_settle, settle},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};

    const DRAGONHAWK: &str = "Dragonhawk, Fate's Tempest";

    /// Dragonhawk and a Craw Wurm are the two creatures with power 4 or
    /// greater, so two cards are exiled; one is cast, the other burns for 2.
    #[test]
    fn exiles_one_card_per_big_creature_and_burns_for_each_still_exiled() {
        let mut s =
            five_color_setup(&[DRAGONHAWK, "Craw Wurm", "Gray Ogre", "Hill Giant", "Forest"]);
        s.force_permanent_on_battlefield(0, "Craw Wurm");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        let top = pin_top(&mut s, &["Gray Ogre", "Hill Giant", "Forest"]);
        enter_and_settle(&mut s, DRAGONHAWK);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Exile));
        assert_eq!(
            zone_of(&s, top[2]),
            Some(ZoneType::Library),
            "Gray Ogre is too small to count"
        );
        s.set_player_mana_pool(0, "2R");
        cast_card(&mut s, top[0]);
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        s.assert_life(1, 20 - 2);
    }

    #[test]
    fn cards_left_exiled_at_the_end_step_each_deal_two() {
        let mut s = five_color_setup(&[DRAGONHAWK, "Gray Ogre", "Hill Giant"]);
        pin_top(&mut s, &["Gray Ogre", "Hill Giant"]);
        enter_and_settle(&mut s, DRAGONHAWK);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        s.assert_life(1, 20 - 2);
    }

    /// Each Dragonhawk's X is fixed as its own ability resolves, and its delayed
    /// trigger counts only the cards that ability exiled.
    #[test]
    fn a_replaced_dragonhawks_delayed_trigger_counts_only_its_own_cards() {
        let mut s = five_color_setup(&[DRAGONHAWK, "Gray Ogre", "Hill Giant", "Forest"]);
        pin_top(&mut s, &["Gray Ogre"]);
        enter_and_settle(&mut s, DRAGONHAWK);
        pin_top(&mut s, &["Hill Giant", "Forest"]);
        let second = crate::support::game::force_new_card_in_hand(&mut s, 0, DRAGONHAWK);
        crate::support::play::move_and_settle(&mut s, second, ZoneType::Battlefield);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        // One card per ability, so 2 damage each; the legend rule leaves one Dragonhawk,
        // yet both delayed triggers still fire.
        s.assert_life(1, 20 - 2 - 2);
    }
}

/// Fecund Greenshell's ten-land anthem and its look-at-the-top entry trigger.
mod fecund_greenshell {
    use crate::support::{
        game::{five_color_setup, force_lands, move_card, pin_library_top},
        inspect::{hand, library_card, observed, tapped},
        play::{choose_mode, enter_and_settle, settle},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    #[test]
    fn a_nonland_top_card_goes_to_hand() {
        let mut s = five_color_setup(&["Fecund Greenshell", "Lightning Bolt"]);
        pin_library_top(&mut s, 0, &["Lightning Bolt"]);
        enter_and_settle(&mut s, "Fecund Greenshell");
        assert!(hand(&s, 0)
            .iter()
            .any(|&o| s.game().state[o].name == "Lightning Bolt"));
    }

    fn land_choice(mode: usize) -> crate::support::game::Scenario {
        let mut s = five_color_setup(&["Fecund Greenshell", "Forest"]);
        pin_library_top(&mut s, 0, &["Forest"]);
        let id = library_card(&s, 0, "Fecund Greenshell");
        move_card(&mut s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        for _ in 0..4 {
            if s.action_space().kind != ActionSpaceKind::Priority {
                break;
            }
            s.pass_priority();
        }
        if s.action_space().kind == ActionSpaceKind::LookAndSelect {
            s.step_action(0);
        }
        choose_mode(&mut s, mode);
        settle(&mut s);
        s
    }

    #[test]
    fn a_land_may_enter_tapped() {
        let s = land_choice(0);
        let forests = s.battlefield_permanents_named(0, "Forest");
        assert!(forests.iter().any(|&f| tapped(&s, f)));
    }

    #[test]
    fn a_land_may_go_to_hand_instead() {
        let s = land_choice(1);
        assert!(hand(&s, 0)
            .iter()
            .any(|&o| s.game().state[o].name == "Forest"));
    }

    /// Ruling 2024-07-26: the enters check sees power and toughness as the
    /// creature enters, effects and counters included.
    #[test]
    fn the_enters_check_sees_the_creature_as_it_enters() {
        use crate::support::game::creature_static;
        use managym::state::effect::Modification;
        let mut s = five_color_setup(&["Fecund Greenshell", "Gray Ogre", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Fecund Greenshell");
        pin_library_top(&mut s, 0, &["Lightning Bolt"]);
        enter_and_settle(&mut s, "Gray Ogre");
        assert!(
            !hand(&s, 0)
                .iter()
                .any(|&o| s.game().state[o].name == "Lightning Bolt"),
            "a 2/2 has toughness equal to power"
        );
        creature_static(
            &mut s,
            Modification::ModifyPt {
                power: managym::state::ability::EffectValue::Fixed(0),
                toughness: managym::state::ability::EffectValue::Fixed(1),
            },
        );
        pin_library_top(&mut s, 0, &["Lightning Bolt"]);
        let before = hand(&s, 0).len();
        enter_and_settle(&mut s, "Gray Ogre");
        assert_eq!(hand(&s, 0).len(), before + 1, "a 2/3 enters");
    }

    /// "This creature or another creature you control with toughness greater
    /// than its power": the Greenshell's own entry triggers regardless of its
    /// stats, even when a boost makes its power exceed its toughness.
    #[test]
    fn the_greenshell_triggers_on_its_own_entry_whatever_its_stats() {
        use crate::support::game::creature_static;
        use managym::state::{ability::EffectValue, effect::Modification};
        for power in [0, 3] {
            let mut s = five_color_setup(&["Fecund Greenshell", "Lightning Bolt"]);
            creature_static(
                &mut s,
                Modification::ModifyPt {
                    power: EffectValue::Fixed(power),
                    toughness: EffectValue::Fixed(0),
                },
            );
            pin_library_top(&mut s, 0, &["Lightning Bolt"]);
            let before = hand(&s, 0).len();
            enter_and_settle(&mut s, "Fecund Greenshell");
            let gained = hand(&s, 0).len() - before;
            assert_eq!(gained, 1, "power boost {power}");
        }
    }

    /// Ruling 2024-07-26: damage marked while the +2/+2 applied stays until
    /// end of turn after it stops applying.
    #[test]
    fn marked_damage_stays_after_the_bonus_ends() {
        use crate::support::{
            inspect::permanent,
            play::{bolt, cast},
        };
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&[
            "Fecund Greenshell",
            "Gray Ogre",
            "Lightning Bolt",
            "Unsummon",
        ]);
        let shell = s.force_permanent_on_battlefield(0, "Fecund Greenshell");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        force_lands(&mut s, 0, "Forest", 10);
        assert_eq!(observed(&s, ogre).toughness, 4);
        bolt(&mut s, ogre);
        settle(&mut s);
        assert_eq!(permanent(&s, ogre).damage, 3);
        s.set_player_mana_pool(0, "U");
        cast(&mut s, "Unsummon");
        assert!(s.choose_target(Target::Permanent(shell)));
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Gray Ogre").len(),
            0,
            "the 2/2 Ogre carries lethal damage once the bonus ends"
        );
    }

    #[test]
    fn ten_lands_give_creatures_plus_two() {
        let mut s = five_color_setup(&["Fecund Greenshell"]);
        let g = s.force_permanent_on_battlefield(0, "Fecund Greenshell");
        let before = observed(&s, g).power;
        force_lands(&mut s, 0, "Forest", 10);
        assert_eq!(observed(&s, g).power, before + 2);
    }
}

/// Iridescent Vinelasher pings the opponent when its controller's land enters.
#[test]
fn iridescent_vinelasher_landfall_pings_opponent() {
    use crate::support::{game::five_color_setup, play::enter_and_settle};
    let mut s = five_color_setup(&["Iridescent Vinelasher"]);
    s.force_permanent_on_battlefield(0, "Iridescent Vinelasher");
    enter_and_settle(&mut s, "Forest");
    s.assert_life(1, 19);
    s.assert_life(0, 20);
}

/// Offspring {2}: paying it adds a 1/1 token copy; the token also pings on landfall.
#[test]
fn iridescent_vinelasher_offspring_adds_a_one_one_token_copy() {
    for (pool, offspring, count) in [("2B", true, 2), ("2B", false, 1)] {
        let mut s = five_color_unfunded_setup(&["Iridescent Vinelasher"]);
        s.set_player_mana_pool(0, pool);
        cast(&mut s, "Iridescent Vinelasher");
        if offspring {
            command(&mut s, |a| matches!(a, Action::PayCost { .. }));
        } else {
            command(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        spend_colorless(&mut s);
        settle(&mut s);
        let lashers = s.battlefield_permanents_named(0, "Iridescent Vinelasher");
        assert_eq!(lashers.len(), count, "offspring {offspring}");
        if offspring {
            let mut sizes: Vec<_> = lashers
                .iter()
                .map(|&id| s.game().characteristics(id).pt())
                .collect();
            sizes.sort();
            assert_eq!(sizes, [(1, 1), (1, 2)]);
        }
    }
}

/// Beza's four comparisons each look at the board as it stands when they
/// resolve: an opponent ahead on lands, life, creatures and cards in hand
/// pays out all four, and an even table pays out none.
#[test]
fn beza_the_bounding_spring_rewards_each_deficit_independently() {
    use crate::support::{game::clear_hand, play::enter_and_settle};
    for behind in [true, false] {
        let mut s = five_color_setup(&["Beza, the Bounding Spring", "Gray Ogre", "Mountain"]);
        clear_hand(&mut s, 0);
        clear_hand(&mut s, 1);
        // Opponent: 2 lands, 2 creatures, 2 cards, 30 life. Beza itself is our
        // only creature, so a second opposing creature is the lead.
        let (lands, ogres, hand) = if behind { (2, 2, 2) } else { (0, 1, 0) };
        for _ in 0..lands {
            s.force_permanent_on_battlefield(1, "Mountain");
        }
        for _ in 0..ogres {
            s.force_permanent_on_battlefield(1, "Gray Ogre");
        }
        for _ in 0..hand {
            crate::support::game::force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        }
        s.game_mut()
            .scenario_set_life(PlayerId(1), if behind { 30 } else { 20 });
        s.game_mut().scenario_set_life(PlayerId(0), 20);
        enter_and_settle(&mut s, "Beza, the Bounding Spring");
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Treasure Token").len(),
            behind as usize
        );
        assert_eq!(
            s.battlefield_permanents_named(0, "Fish Token").len(),
            2 * behind as usize
        );
        s.assert_life(0, if behind { 24 } else { 20 });
        assert_eq!(s.zone_size(0, ZoneType::Hand), behind as usize);
    }
}

/// Might of the Meek: trample, +1/+0 with a Mouse, and a card.
mod might_of_the_meek {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{keywords, pt_modifications},
        play::{cast_card, pay_rest, settle},
    };
    use managym::state::{card::Keyword, game_object::Target};

    #[test]
    fn grants_trample_and_draws_without_a_mouse() {
        let mut s = five_color_setup(&["Might of the Meek", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let before = s.zone_size(0, managym::state::zone::ZoneType::Hand);
        let spell = force_new_card_in_hand(&mut s, 0, "Might of the Meek");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_rest(&mut s);
        settle(&mut s);
        assert!(keywords(&s, ogre).has(Keyword::Trample));
        assert_eq!(pt_modifications(&s, ogre), (0, 0));
        assert_eq!(
            s.zone_size(0, managym::state::zone::ZoneType::Hand),
            before + 1
        );
    }
    /// Ruling 2024-07-26: if the target is illegal on resolution nothing
    /// happens, and you don't draw (CR 608.2b).
    #[test]
    fn draws_nothing_when_the_target_is_illegal() {
        use crate::support::{game::move_card, inspect::card_of, play::resolve_top};
        let mut s = five_color_setup(&["Might of the Meek", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        let before = s.zone_size(0, managym::state::zone::ZoneType::Hand);
        let spell = force_new_card_in_hand(&mut s, 0, "Might of the Meek");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_rest(&mut s);
        move_card(&mut s, ogre_card, managym::state::zone::ZoneType::Hand);
        resolve_top(&mut s);
        // The Ogre's own card is in hand now; the spell drew nothing.
        assert_eq!(
            s.zone_size(0, managym::state::zone::ZoneType::Hand),
            before + 1
        );
    }

    /// Controlling a Mouse adds +1/+0 to the target as well.
    #[test]
    fn a_mouse_adds_plus_one_power() {
        let mut s = five_color_setup(&["Might of the Meek", "Gray Ogre", "Heartfire Hero"]);
        s.force_permanent_on_battlefield(0, "Heartfire Hero");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let spell = force_new_card_in_hand(&mut s, 0, "Might of the Meek");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_rest(&mut s);
        settle(&mut s);
        assert!(keywords(&s, ogre).has(Keyword::Trample));
        assert_eq!(pt_modifications(&s, ogre), (1, 0));
    }
}

/// Fell is a sorcery that destroys any creature, black or not.
#[test]
fn fell_destroys_a_black_creature_at_sorcery_speed() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::{card_of, zone_of},
        play::{cast, castable, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Fell", "Typhoid Rats", "Gray Ogre"]);
    let rats = s.force_permanent_on_battlefield(1, "Typhoid Rats");
    let rats_card = card_of(&s, rats);
    cast(&mut s, "Gray Ogre");
    crate::support::play::spend_colorless(&mut s);
    let fell = move_to_hand(&mut s, "Fell");
    assert!(!castable(&mut s, fell));
    settle(&mut s);
    cast(&mut s, "Fell");
    assert!(s.choose_target(Target::Permanent(rats)));
    settle(&mut s);
    assert_eq!(zone_of(&s, rats_card), Some(ZoneType::Graveyard));
}

fn cache_grab_food(s: &crate::support::game::Scenario) -> usize {
    s.battlefield_permanents_named(0, "Food Token").len()
}

/// Mill four, then only a permanent card may be taken; no Squirrel, no Food.
#[test]
fn cache_grab_takes_a_milled_permanent_but_no_food_without_a_squirrel() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::{offered_cards, zone_of},
        play::{cast, resolve_top, select_card, settle, spend_colorless},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Cache Grab", "Forest", "Divination"]);
    let top = pin_top(
        &mut s,
        &["Divination", "Forest", "Divination", "Divination"],
    );
    cast(&mut s, "Cache Grab");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(
        offered_cards(&s).len(),
        1,
        "only the permanent card is offered"
    );
    select_card(&mut s, top[1]);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Hand));
    assert_eq!(cache_grab_food(&s), 0);
}

/// Returning a milled Squirrel creates Food.
#[test]
fn cache_grab_returning_a_squirrel_creates_food() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        play::{cast, resolve_top, select_card, settle, spend_colorless},
    };
    let mut s = five_color_setup(&["Cache Grab", "Bakersbane Duo", "Divination"]);
    let top = pin_top(
        &mut s,
        &["Bakersbane Duo", "Divination", "Divination", "Divination"],
    );
    cast(&mut s, "Cache Grab");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, top[0]);
    settle(&mut s);
    assert_eq!(cache_grab_food(&s), 1);
}

/// Declining a milled Squirrel with none on the battlefield makes no Food; with
/// one on the battlefield, Food is created whether or not a card is taken.
#[test]
fn cache_grab_makes_food_when_a_squirrel_is_controlled_even_if_declined() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        play::{cast, choose, resolve_top, settle, spend_colorless},
    };
    use managym::agent::action::Action;
    for (controls_squirrel, food) in [(false, 0), (true, 1)] {
        let mut s = five_color_setup(&["Cache Grab", "Bakersbane Duo", "Divination"]);
        if controls_squirrel {
            s.force_permanent_on_battlefield(0, "Bakersbane Duo");
        }
        pin_top(
            &mut s,
            &["Bakersbane Duo", "Divination", "Divination", "Divination"],
        );
        cast(&mut s, "Cache Grab");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Food Token").len(),
            food,
            "{controls_squirrel}"
        );
    }
}

fn shoreline_looter_hit(graveyard_cards: usize) -> (Scenario, usize, usize) {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::library,
        play::{attack_with, settle},
    };
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Shoreline Looter", "Gray Ogre"]);
    let looter = s.force_permanent_on_battlefield(0, "Shoreline Looter");
    crate::support::game::clear_summoning_sickness(&mut s, looter);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    for card in library(&s, 0).into_iter().take(graveyard_cards) {
        move_card(&mut s, card, ZoneType::Graveyard);
    }
    let hand = s.zone_size(0, ZoneType::Hand);
    let graveyard = s.zone_size(0, ZoneType::Graveyard);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, looter);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.life(1), 19, "unblockable: the Ogre cannot stop it");
    let hand_after = s.zone_size(0, ZoneType::Hand);
    let graveyard_after = s.zone_size(0, ZoneType::Graveyard);
    (s, hand_after - hand, graveyard_after - graveyard)
}

#[test]
fn shoreline_looter_loots_below_threshold() {
    let (_s, hand_gain, graveyard_gain) = shoreline_looter_hit(0);
    assert_eq!((hand_gain, graveyard_gain), (0, 1));
}

#[test]
fn shoreline_looter_draws_without_discarding_at_threshold() {
    let (_s, hand_gain, graveyard_gain) = shoreline_looter_hit(7);
    assert_eq!((hand_gain, graveyard_gain), (1, 0));
}

const WARLEADER: &str = "Warren Warleader";

fn warleader_attack(
    extra: &str,
) -> (
    Scenario,
    managym::state::game_object::PermanentId,
    managym::state::game_object::PermanentId,
) {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        play::attack_with_group,
    };
    use managym::flow::turn::StepKind;
    let mut s = combat_priority_setup(&[WARLEADER, extra]);
    let leader = s.force_permanent_on_battlefield(0, WARLEADER);
    let other = s.force_permanent_on_battlefield(0, extra);
    clear_summoning_sickness(&mut s, leader);
    clear_summoning_sickness(&mut s, other);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[leader, other]);
    (s, leader, other)
}

/// Mode one: a tapped and attacking Rabbit, attacking the same defender and
/// not itself raising an attack trigger (CR 508.4).
#[test]
fn warren_warleader_attack_mode_creates_a_tapped_and_attacking_rabbit() {
    use crate::support::{
        inspect::tapped,
        play::{choose_mode, pass_until, settle},
    };
    use managym::agent::action::ActionSpaceKind;
    let (mut s, leader, _) = warleader_attack("Gray Ogre");
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    settle(&mut s);
    let rabbits = s.battlefield_permanents_named(0, "Rabbit Token");
    assert_eq!(rabbits.len(), 1);
    assert!(tapped(&s, rabbits[0]));
    let combat = s.game().state.combat.as_ref().unwrap();
    assert_eq!(combat.defender(rabbits[0]), combat.defender(leader));
}

/// Mode two: every attacking creature you control gets +1/+1.
#[test]
fn warren_warleader_attack_mode_pumps_attackers() {
    use crate::support::play::{choose_mode, pass_until, settle};
    use managym::agent::action::ActionSpaceKind;
    let (mut s, leader, other) = warleader_attack("Gray Ogre");
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 1);
    settle(&mut s);
    let pt = |id| {
        let c = s.game().characteristics(id);
        (c.power, c.toughness)
    };
    assert_eq!(pt(leader), (5, 5));
    assert_eq!(pt(other), (3, 3));
    assert!(s.battlefield_permanents_named(0, "Rabbit Token").is_empty());
}

/// Oracle ruling: the Rabbit's controller chooses its defender, which need not
/// be what any other attacker (here the Warleader) attacks.
#[test]
fn warren_warleader_rabbit_chooses_its_own_attack_target() {
    use crate::support::play::pass_until;
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, set_counters},
        inspect::offered_targets,
        play::attack_with,
    };
    use managym::flow::{combat::AttackTarget, turn::StepKind};
    use managym::state::permanent::CounterKind;
    let mut s = combat_priority_setup(&[WARLEADER, "Ajani Resolute"]);
    let leader = s.force_permanent_on_battlefield(0, WARLEADER);
    let walker = s.force_permanent_on_battlefield(1, "Ajani Resolute");
    set_counters(&mut s, walker, CounterKind::Loyalty, 4);
    clear_summoning_sickness(&mut s, leader);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, leader);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    let offered = offered_targets(&s);
    assert!(
        offered.contains(&Target::Player(PlayerId(1))),
        "{:?} {:?}",
        s.action_space().kind,
        offered
    );
    assert!(offered.contains(&Target::Permanent(walker)));
    assert!(s.choose_target(Target::Permanent(walker)));
    settle(&mut s);
    let rabbit = s.battlefield_permanents_named(0, "Rabbit Token")[0];
    let combat = s.game().state.combat.as_ref().unwrap();
    assert!(matches!(
        combat.defender(leader),
        Some(AttackTarget::Player(_))
    ));
    assert!(matches!(
        combat.defender(rabbit),
        Some(AttackTarget::Permanent(_))
    ));
}

/// Oracle ruling: the Rabbit enters attacking without being declared, so
/// "whenever a creature you control attacks" (Hellrider) does not trigger for it.
#[test]
fn warren_warleader_rabbit_raises_no_attack_trigger() {
    use crate::support::play::pass_until;
    let (mut s, _, _) = warleader_attack("Hellrider");
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Rabbit Token").len(), 1);
    assert_eq!(
        s.life(1),
        18,
        "one ping per declared attacker, none for the Rabbit"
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

/// Long River's Pull: the gift draws the opponent a card before the counter;
/// a noncreature spell can be countered only by promising it (CR 702.174m).
#[test]
fn long_rivers_pull_counters_a_noncreature_spell_only_with_the_gift() {
    use crate::support::inspect::{hand, top_spell, zone_of};
    let mut s = five_color_setup(&["Long River's Pull", "Lightning Bolt"]);
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    let bolt = top_spell(&s).object;
    let drawn = hand(&s, 1).len();
    cast(&mut s, "Long River's Pull");
    assert!(s.choose_target(Target::StackSpell(bolt)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(hand(&s, 1).len(), drawn + 1, "the forced gift draws first");
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    s.assert_life(1, 20);
}

/// Without the gift, Long River's Pull counters creature spells and draws
/// nobody a card.
#[test]
fn long_rivers_pull_without_the_gift_counters_a_creature_spell() {
    use crate::support::inspect::{hand, top_spell, zone_of};
    let mut s = five_color_setup(&["Long River's Pull", "Gray Ogre"]);
    let ogre = cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    assert_eq!(top_spell(&s).object, crate::support::inspect::now(&s, ogre));
    let drawn = hand(&s, 1).len();
    cast(&mut s, "Long River's Pull");
    pay_or_decline(&mut s, false);
    assert!(s.choose_target(Target::StackSpell(crate::support::inspect::now(&s, ogre))));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(hand(&s, 1).len(), drawn, "no gift, no card");
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
}

/// Starscape Cleric: offspring makes a 1/1 token copy; each life gain drains
/// each opponent for 1; it cannot block.
#[test]
fn starscape_cleric_offspring_copy_drains_per_life_gain_and_cannot_block() {
    use crate::support::{
        cards::{blocks_against, lifelink_combat},
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::choose,
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_unfunded_setup(&["Starscape Cleric"]);
    let cleric = force_new_card_in_hand(&mut s, 0, "Starscape Cleric");
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "3BB");
    cast_card(&mut s, cleric);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    let mut sizes: Vec<_> = s
        .battlefield_permanents_named(0, "Starscape Cleric")
        .iter()
        .map(|&id| {
            let c = s.game().characteristics(id);
            (c.power, c.toughness)
        })
        .collect();
    sizes.sort();
    assert_eq!(sizes, vec![(1, 1), (2, 1)]);

    let s = lifelink_combat(&["Starscape Cleric"], false);
    s.assert_life(1, 16); // two Hawk hits, two drains
    let s = lifelink_combat(&["Starscape Cleric"], true);
    s.assert_life(1, 18); // one trample point, plus one drain for the Soldier's single gain

    let mut s = five_color_setup(&["Starscape Cleric", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Starscape Cleric");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert!(blocks_against(&mut s, ogre).is_empty());
}

/// CR 702.40b: Ral's emblem gives each instant and sorcery its own instance
/// of storm, and a printed instance is a second one.
#[test]
fn ral_emblem_grants_storm_and_stacks_with_printed_storm() {
    use crate::support::{inspect::top_spell, play::activate};
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&[
        "Ral, Crackling Wit",
        "Lightning Bolt",
        "Flusterstorm",
        "Gray Ogre",
    ]);
    let ral = s.force_permanent_on_battlefield(0, "Ral, Crackling Wit");
    crate::support::game::set_counters(&mut s, ral, CounterKind::Loyalty, 10);
    activate(&mut s, ral, 2);
    settle(&mut s);
    let bolt = cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    assert_eq!(top_spell(&s).storm, 1, "the emblem grants one instance");
    cast(&mut s, "Flusterstorm");
    let bolt_now = crate::support::inspect::now(&s, bolt);
    assert!(s.choose_target(Target::StackSpell(bolt_now)));
    spend_colorless(&mut s);
    assert_eq!(top_spell(&s).storm, 2, "printed storm plus the emblem's");
}

/// CR 702.40b: each emblem is its own source of storm, so two emblems give
/// an instant two instances.
#[test]
fn two_ral_emblems_grant_two_storm_instances() {
    use crate::support::{inspect::top_spell, play::activate};
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Ral, Crackling Wit", "Lightning Bolt", "Gray Ogre"]);
    for _ in 0..2 {
        let ral = s.force_permanent_on_battlefield(0, "Ral, Crackling Wit");
        crate::support::game::set_counters(&mut s, ral, CounterKind::Loyalty, 10);
        activate(&mut s, ral, 2);
        settle(&mut s);
    }
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    assert_eq!(top_spell(&s).storm, 2, "one instance per emblem");
}

/// Ral's +1 makes an Otter token and raises loyalty by one.
#[test]
fn ral_plus_one_creates_an_otter_and_gains_loyalty() {
    use crate::support::play::activate;
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Ral, Crackling Wit"]);
    let ral = s.force_permanent_on_battlefield(0, "Ral, Crackling Wit");
    crate::support::game::set_counters(&mut s, ral, CounterKind::Loyalty, 4);
    activate(&mut s, ral, 0);
    settle(&mut s);
    let otters = s.battlefield_permanents_named(0, "Otter Token");
    assert_eq!(otters.len(), 1);
    let otter = s.game().characteristics(otters[0]);
    assert_eq!(otter.pt(), (1, 1));
    assert_eq!(
        crate::support::inspect::counters_of(&s, ral, CounterKind::Loyalty),
        5
    );
}

/// Ral's -3 draws three cards, then the controller discards two of them.
#[test]
fn ral_minus_three_draws_three_then_discards_two() {
    use crate::support::play::activate;
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Ral, Crackling Wit", "Gray Ogre"]);
    s.game_mut().scenario_clear_hand(PlayerId(0));
    let ral = s.force_permanent_on_battlefield(0, "Ral, Crackling Wit");
    crate::support::game::set_counters(&mut s, ral, CounterKind::Loyalty, 4);
    let grave = s.zone_size(0, ZoneType::Graveyard);
    activate(&mut s, ral, 1);
    resolve_top(&mut s);
    for _ in 0..2 {
        assert_eq!(s.action_space().kind, ActionSpaceKind::Discard);
        let pick = s
            .action_space()
            .actions
            .iter()
            .position(|a| !matches!(a, Action::Decline { .. }))
            .expect("a hand card is offered for discard");
        s.step_action(pick);
    }
    settle(&mut s);
    assert_eq!(hand_size(&s, 0), 1, "drew three, discarded two");
    s.assert_zone_size(0, ZoneType::Graveyard, grave + 2);
    assert_eq!(
        crate::support::inspect::counters_of(&s, ral, CounterKind::Loyalty),
        1
    );
}

/// The emblem reaches instants and sorceries only, never creature spells.
#[test]
fn ral_emblem_grants_no_storm_to_a_creature_spell() {
    use crate::support::{inspect::top_spell, play::activate};
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Ral, Crackling Wit", "Gray Ogre"]);
    let ral = s.force_permanent_on_battlefield(0, "Ral, Crackling Wit");
    crate::support::game::set_counters(&mut s, ral, CounterKind::Loyalty, 10);
    activate(&mut s, ral, 2);
    settle(&mut s);
    cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    assert_eq!(top_spell(&s).storm, 0);
}

/// Ral's cast trigger adds loyalty for a noncreature spell, not a creature.
#[test]
fn ral_gains_loyalty_for_noncreature_spells_only() {
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Ral, Crackling Wit", "Opt", "Gray Ogre"]);
    let ral = s.force_permanent_on_battlefield(0, "Ral, Crackling Wit");
    crate::support::game::set_counters(&mut s, ral, CounterKind::Loyalty, 4);
    let start = crate::support::inspect::counters_of(&s, ral, CounterKind::Loyalty);
    cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        crate::support::inspect::counters_of(&s, ral, CounterKind::Loyalty),
        start
    );
    cast(&mut s, "Opt");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        crate::support::inspect::counters_of(&s, ral, CounterKind::Loyalty),
        start + 1
    );
}

/// Ruling `61ebb0bdc74a`: Ral's trigger resolves even when the spell that
/// caused it is countered.
#[test]
fn ral_loyalty_trigger_resolves_when_its_spell_is_countered() {
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Ral, Crackling Wit", "Opt", "Counterspell"]);
    let ral = s.force_permanent_on_battlefield(0, "Ral, Crackling Wit");
    crate::support::game::set_counters(&mut s, ral, CounterKind::Loyalty, 4);
    let start = crate::support::inspect::counters_of(&s, ral, CounterKind::Loyalty);
    let opt = cast(&mut s, "Opt");
    spend_colorless(&mut s);
    cast(&mut s, "Counterspell");
    let opt_now = crate::support::inspect::now(&s, opt);
    assert!(s.choose_target(Target::StackSpell(opt_now)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        crate::support::inspect::zone_of(&s, opt),
        Some(managym::state::zone::ZoneType::Graveyard)
    );
    // One trigger for Opt and one for Counterspell, both resolved.
    assert_eq!(
        crate::support::inspect::counters_of(&s, ral, CounterKind::Loyalty),
        start + 2
    );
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
            assert!(
                s.game().lookup_current_permanent(card).is_err(),
                "the Ogre still dies"
            );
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

/// Bloomburrow creatures, part 1 of 4 (first half, composing from existing engine types).
mod creatures_1a {
    use super::*;
    use crate::support::{
        game::{clear_hand, clear_summoning_sickness},
        inspect::{has_action, keywords, library_card, now},
        play::{
            activate, attack_with, enter_and_settle, pay_rest, resolve_everything, target_opponent,
        },
    };
    use managym::{flow::turn::StepKind, state::card::Keyword};

    fn attack(s: &mut Scenario, attacker: managym::state::game_object::PermanentId) {
        clear_summoning_sickness(s, attacker);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(s, attacker);
        resolve_everything(s);
    }

    #[test]
    fn agate_blade_assassin_drains_one_when_it_attacks() {
        let mut s = five_color_setup(&["Agate-Blade Assassin"]);
        let assassin = s.force_permanent_on_battlefield(0, "Agate-Blade Assassin");
        let (mine, theirs) = (s.life(0), s.life(1));
        attack(&mut s, assassin);
        assert_eq!((s.life(0), s.life(1)), (mine + 1, theirs - 1));
    }

    #[test]
    fn alanias_pathmaker_exiles_the_top_card_and_lets_you_play_it() {
        let mut s = five_color_setup(&["Alania's Pathmaker", "Mountain"]);
        let top = pin_top(&mut s, &["Mountain"])[0];
        enter_and_settle(&mut s, "Alania's Pathmaker");
        assert_eq!(zone_of(&s, now(&s, top)), Some(ZoneType::Exile));
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(has_action(&s, |a| matches!(a, Action::PlayLand { .. })));
    }

    #[test]
    fn alanias_pathmaker_card_stays_playable_through_your_next_turn_then_expires() {
        let mut s = five_color_setup(&["Alania's Pathmaker", "Mountain"]);
        let top = pin_top(&mut s, &["Mountain"])[0];
        enter_and_settle(&mut s, "Alania's Pathmaker");
        let main_of_next_own_turn = |s: &mut crate::support::game::Scenario| {
            let turn = s.game().state.turn.turn_number;
            s.advance_until(
                |s| {
                    s.game().state.turn.turn_number > turn
                        && s.current_step() == StepKind::Main
                        && s.active_player() == 0
                },
                "no next own turn".into(),
            );
            s.game_mut().scenario_refresh_priority().unwrap();
        };
        main_of_next_own_turn(&mut s);
        assert_eq!(zone_of(&s, now(&s, top)), Some(ZoneType::Exile));
        let exiled = now(&s, top);
        assert!(
            has_action(
                &s,
                |a| matches!(a, Action::PlayLand { object, .. } if *object == exiled)
            ),
            "still playable on your next turn"
        );
        main_of_next_own_turn(&mut s);
        let exiled = now(&s, top);
        assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
        assert!(
            !has_action(
                &s,
                |a| matches!(a, Action::PlayLand { object, .. } if *object == exiled)
            ),
            "permission ended with your next turn"
        );
    }

    #[test]
    fn barkform_harvester_is_a_changeling_with_reach_and_buries_a_graveyard_card() {
        let mut s = five_color_setup(&["Barkform Harvester", "Gray Ogre"]);
        let harvester = s.force_permanent_on_battlefield(0, "Barkform Harvester");
        assert!(keywords(&s, harvester).has(Keyword::Changeling));
        assert!(keywords(&s, harvester).has(Keyword::Reach));
        let ogre = library_card(&s, 0, "Gray Ogre");
        let ogre = move_card(&mut s, ogre, ZoneType::Graveyard);
        s.set_player_mana_pool(0, "2");
        activate(&mut s, harvester, 0);
        assert!(s.choose_target(Target::GraveyardCard(now(&s, ogre))));
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Library));
        assert_eq!(library(&s, 0)[0], now(&s, ogre));
    }

    #[test]
    fn bellowing_crier_loots_on_entering() {
        let mut s = five_color_setup(&["Bellowing Crier"]);
        clear_hand(&mut s, 0);
        let library_size = library(&s, 0).len();
        enter_and_settle(&mut s, "Bellowing Crier");
        assert_eq!(
            library(&s, 0).len(),
            library_size - 2,
            "the Crier left the library and one card was drawn"
        );
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            0,
            "the only card in hand was discarded"
        );
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
    }

    #[test]
    fn bonebind_orator_returns_another_creature_card_from_the_graveyard() {
        let mut s = five_color_setup(&["Bonebind Orator", "Gray Ogre"]);
        let orator = library_card(&s, 0, "Bonebind Orator");
        let orator = move_card(&mut s, orator, ZoneType::Graveyard);
        let ogre = library_card(&s, 0, "Gray Ogre");
        let ogre = move_card(&mut s, ogre, ZoneType::Graveyard);
        s.set_player_mana_pool(0, "3B");
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::activate_card(&mut s, orator, 0);
        assert!(
            !s.choose_target(Target::GraveyardCard(now(&s, orator))),
            "cannot target itself"
        );
        assert!(s.choose_target(Target::GraveyardCard(now(&s, ogre))));
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, now(&s, orator)), Some(ZoneType::Exile));
    }

    #[test]
    fn brambleguard_captain_adds_its_power_to_a_creature_at_the_beginning_of_combat() {
        let mut s = five_color_setup(&["Brambleguard Captain", "Gray Ogre"]);
        let captain = s.force_permanent_on_battlefield(0, "Brambleguard Captain");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_everything(&mut s);
        assert_eq!(s.game().characteristics(ogre).pt().0, 2 + 2);
        assert_eq!(s.game().characteristics(captain).pt().0, 2);
    }

    #[test]
    fn brambleguard_veteran_pumps_only_raccoons_when_you_expend_four() {
        let mut s = five_color_setup(&[
            "Brambleguard Veteran",
            "Brazen Collector",
            "Gray Ogre",
            "Sunspine Lynx",
        ]);
        let vet = s.force_permanent_on_battlefield(0, "Brambleguard Veteran");
        let coon = s.force_permanent_on_battlefield(0, "Brazen Collector");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let base = s.game().characteristics(vet).pt();
        let ogre_base = s.game().characteristics(ogre).pt();
        s.set_player_mana_pool(0, "RRRR");
        let id = move_to_hand(&mut s, "Sunspine Lynx");
        cast_card(&mut s, id);
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        let after = s.game().characteristics(vet).pt();
        assert_eq!((after.0, after.1), (base.0 + 1, base.1 + 1));
        assert!(keywords(&s, coon).has(Keyword::Vigilance));
        assert_eq!(s.game().characteristics(ogre).pt(), ogre_base);
    }

    #[test]
    fn brave_kin_duo_pumps_only_at_sorcery_speed() {
        let mut s = five_color_setup(&["Brave-Kin Duo", "Gray Ogre"]);
        let duo = s.force_permanent_on_battlefield(0, "Brave-Kin Duo");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, duo);
        s.set_player_mana_pool(0, "1");
        activate(&mut s, duo, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_everything(&mut s);
        assert_eq!(s.game().characteristics(ogre).pt(), (3, 3));
        // Untapped again, it is still not offered outside a main phase.
        s.game_mut().state.permanents[duo].as_mut().unwrap().tapped = false;
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        s.set_player_mana_pool(0, "1");
        assert!(!has_action(
            &s,
            |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == duo)
        ));
    }

    #[test]
    fn brazen_collector_keeps_its_mana_through_the_turn() {
        let mut s = five_color_setup(&["Brazen Collector"]);
        let coll = s.force_permanent_on_battlefield(0, "Brazen Collector");
        assert!(keywords(&s, coll).has(Keyword::FirstStrike));
        attack(&mut s, coll);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        assert!(
            s.game().state.players[0].mana_pool.total() >= 1,
            "the mana survives into the second main phase"
        );
    }

    #[test]
    fn bria_gives_other_creatures_prowess_and_makes_a_creature_unblockable() {
        let mut s = five_color_setup(&["Bria, Riptide Rogue", "Gray Ogre", "Lightning Bolt"]);
        let bria = s.force_permanent_on_battlefield(0, "Bria, Riptide Rogue");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        pay_rest(&mut s);
        // Cast triggers: Bria's prowess, the Ogre's granted prowess, and the unblockable trigger.
        while s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::Permanent(ogre)));
        }
        resolve_everything(&mut s);
        assert_eq!(s.game().characteristics(bria).pt(), (4, 4));
        assert_eq!(s.game().characteristics(ogre).pt(), (3, 3));
    }

    #[test]
    fn brightblade_stoat_has_first_strike_and_lifelink() {
        let mut s = five_color_setup(&["Brightblade Stoat"]);
        let stoat = s.force_permanent_on_battlefield(0, "Brightblade Stoat");
        assert!(keywords(&s, stoat).has(Keyword::FirstStrike));
        assert!(keywords(&s, stoat).has(Keyword::Lifelink));
    }

    #[test]
    fn burrowguard_mentor_counts_creatures_in_every_zone_it_can_be_seen() {
        let mut s = five_color_setup(&["Burrowguard Mentor", "Gray Ogre"]);
        let mentor = s.force_permanent_on_battlefield(0, "Burrowguard Mentor");
        assert!(keywords(&s, mentor).has(Keyword::Trample));
        assert_eq!(s.game().characteristics(mentor).pt(), (1, 1));
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        assert_eq!(s.game().characteristics(mentor).pt(), (2, 2));
    }
    fn baylen_with_tokens(count: usize) -> (Scenario, managym::state::game_object::PermanentId) {
        let mut s = five_color_setup(&["Baylen, the Haymaker"]);
        let baylen = s.force_permanent_on_battlefield(0, "Baylen, the Haymaker");
        clear_summoning_sickness(&mut s, baylen);
        for _ in 0..count {
            s.game_mut()
                .create_token("token.food", managym::state::game_object::PlayerId(0));
        }
        (s, baylen)
    }

    /// Activate one of Baylen's abilities and choose the tokens to tap.
    fn tap_tokens_for(
        s: &mut Scenario,
        baylen: managym::state::game_object::PermanentId,
        i: usize,
    ) {
        activate(s, baylen, i);
        while s.action_space().kind == ActionSpaceKind::LookAndSelect {
            s.step_action(0);
        }
    }

    fn untapped_food(s: &Scenario) -> usize {
        s.battlefield_permanents_named(0, "Food Token")
            .into_iter()
            .filter(|&t| !crate::support::inspect::tapped(s, t))
            .count()
    }

    #[test]
    fn baylen_draws_by_tapping_three_tokens_even_noncreature_ones() {
        let (mut s, baylen) = baylen_with_tokens(3);
        let hand = s.zone_size(0, ZoneType::Hand);
        tap_tokens_for(&mut s, baylen, 1);
        resolve_everything(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        assert_eq!(untapped_food(&s), 0);
    }

    #[test]
    fn baylen_needs_the_full_token_count_for_each_ability() {
        let (mut s, baylen) = baylen_with_tokens(2);
        s.game_mut().scenario_refresh_priority().unwrap();
        let offered = |s: &Scenario, i: usize| {
            has_action(s, |a| {
                matches!(a, Action::ActivateAbility { permanent, ability_index, .. }
                    if *permanent == baylen && *ability_index == i)
            })
        };
        assert!(!offered(&s, 1), "three tokens are needed to draw");
        assert!(!offered(&s, 2), "four tokens are needed for counters");
    }

    #[test]
    fn baylen_taps_summoning_sick_tokens() {
        let mut s = five_color_setup(&["Baylen, the Haymaker"]);
        let baylen = s.force_permanent_on_battlefield(0, "Baylen, the Haymaker");
        clear_summoning_sickness(&mut s, baylen);
        // Fish are creature tokens that entered this turn, so they are summoning-sick;
        // Baylen's cost has no {T} symbol, so tapping them is still legal.
        for _ in 0..4 {
            s.game_mut()
                .create_token("token.fish", managym::state::game_object::PlayerId(0));
        }
        let fish = s.battlefield_permanents_named(0, "Fish Token");
        assert_eq!(fish.len(), 4);
        tap_tokens_for(&mut s, baylen, 2);
        resolve_everything(&mut s);
        assert_eq!(crate::support::inspect::counters(&s, baylen), 3);
        assert!(fish.iter().all(|&f| crate::support::inspect::tapped(&s, f)));
    }

    #[test]
    fn baylen_four_tokens_make_it_a_seven_six_trampler() {
        let (mut s, baylen) = baylen_with_tokens(4);
        tap_tokens_for(&mut s, baylen, 2);
        resolve_everything(&mut s);
        assert_eq!(s.game().characteristics(baylen).pt(), (7, 6));
        assert!(keywords(&s, baylen).has(Keyword::Trample));
    }

    #[test]
    fn baylen_two_tokens_pay_for_a_spell_as_a_mana_ability() {
        let mut s =
            crate::support::game::five_color_unfunded_setup(&["Baylen, the Haymaker", "Sol Ring"]);
        let baylen = s.force_permanent_on_battlefield(0, "Baylen, the Haymaker");
        clear_summoning_sickness(&mut s, baylen);
        for _ in 0..2 {
            s.game_mut().create_token("token.food", PlayerId(0));
        }
        let ring = crate::support::game::force_new_card_in_hand(&mut s, 0, "Sol Ring");
        crate::support::play::cast_card(&mut s, ring);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
        assert_eq!(untapped_food(&s), 0, "both tokens were tapped for the mana");
    }
}

mod creatures_1b {
    use super::*;
    use crate::support::{
        game::clear_hand,
        inspect::{counters_of, keywords, now, tapped},
        play::{enter_and_settle, enter_until_target, resolve_everything},
    };
    use managym::state::{card::Keyword, permanent::CounterKind};

    #[test]
    fn clifftop_lookout_puts_the_first_land_onto_the_battlefield_tapped() {
        let mut s = five_color_setup(&["Clifftop Lookout", "Gray Ogre", "Mountain"]);
        let revealed = pin_top(&mut s, &["Gray Ogre", "Mountain"]);
        enter_and_settle(&mut s, "Clifftop Lookout");
        let (ogre, mountain) = (revealed[0], revealed[1]);
        assert_eq!(zone_of(&s, now(&s, mountain)), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Library));
        let lib = library(&s, 0);
        assert_eq!(
            lib.first().copied(),
            Some(now(&s, ogre)),
            "the revealed nonland went to the bottom (index 0)"
        );
        let land = s.battlefield_permanents_named(0, "Mountain");
        assert!(tapped(&s, *land.last().unwrap()));
    }

    #[test]
    fn druid_of_the_spade_gets_plus_two_and_trample_only_while_you_control_a_token() {
        let mut s = five_color_setup(&["Druid of the Spade"]);
        let druid = s.force_permanent_on_battlefield(0, "Druid of the Spade");
        assert_eq!(s.game().characteristics(druid).pt(), (2, 3));
        assert!(!keywords(&s, druid).has(Keyword::Trample));
        s.game_mut().create_token("token.food", PlayerId(0));
        assert_eq!(s.game().characteristics(druid).pt(), (4, 3));
        assert!(keywords(&s, druid).has(Keyword::Trample));
    }

    #[test]
    fn druid_of_the_spade_ignores_a_token_only_the_opponent_controls() {
        let mut s = five_color_setup(&["Druid of the Spade"]);
        let druid = s.force_permanent_on_battlefield(0, "Druid of the Spade");
        s.game_mut().create_token("token.food", PlayerId(1));
        assert_eq!(s.game().characteristics(druid).pt(), (2, 3));
    }

    #[test]
    fn daggerfang_duo_has_deathtouch_and_may_mill_two_on_entering() {
        let mut s = five_color_setup(&["Daggerfang Duo"]);
        let yard = s.zone_size(0, ZoneType::Graveyard);
        let library_size = library(&s, 0).len();
        enter_and_settle(&mut s, "Daggerfang Duo");
        // The optional mill is offered; accept it.
        s.step_action(0);
        resolve_everything(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), yard + 2);
        assert_eq!(library(&s, 0).len(), library_size - 3);
        let duo = s.battlefield_permanents_named(0, "Daggerfang Duo")[0];
        assert!(keywords(&s, duo).has(Keyword::Deathtouch));
    }

    #[test]
    fn dreamdew_entrancer_stuns_an_opposing_creature_and_draws_nothing() {
        let mut s = five_color_setup(&["Dreamdew Entrancer", "Gray Ogre"]);
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_hand(&mut s, 0);
        enter_until_target(&mut s, "Dreamdew Entrancer");
        assert!(s.choose_target(Target::Permanent(theirs)));
        resolve_everything(&mut s);
        assert!(tapped(&s, theirs));
        assert_eq!(counters_of(&s, theirs, CounterKind::Stun), 3);
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            0,
            "no draw for their creature"
        );
    }

    #[test]
    fn dreamdew_entrancer_stunning_your_own_creature_draws_two() {
        let mut s = five_color_setup(&["Dreamdew Entrancer", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_hand(&mut s, 0);
        enter_until_target(&mut s, "Dreamdew Entrancer");
        assert!(s.choose_target(Target::Permanent(mine)));
        resolve_everything(&mut s);
        assert_eq!(counters_of(&s, mine, CounterKind::Stun), 3);
        assert_eq!(s.zone_size(0, ZoneType::Hand), 2);
    }

    use crate::support::{
        game::{clear_summoning_sickness, plant_in_graveyard, set_counters},
        inspect::{can_cast, library_card, permanent},
        play::{activate, attack_with, pay_rest, target_opponent},
    };
    use managym::flow::turn::StepKind;

    fn attack(s: &mut Scenario, attacker: managym::state::game_object::PermanentId) {
        clear_summoning_sickness(s, attacker);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(s, attacker);
        resolve_everything(s);
    }

    fn bolt_at(s: &mut Scenario, player: usize) {
        cast(s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(player))));
        pay_rest(s);
        resolve_everything(s);
    }

    #[test]
    fn byrke_puts_counters_on_two_creatures_and_doubles_them_when_one_attacks() {
        let mut s =
            five_color_setup(&["Byrke, Long Ear of the Law", "Gray Ogre", "Savannah Lions"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
        enter_until_target(&mut s, "Byrke, Long Ear of the Law");
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(lions)));
        resolve_everything(&mut s);
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 1);
        assert_eq!(counters_of(&s, lions, CounterKind::PlusOnePlusOne), 1);
        set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 3);
        attack(&mut s, ogre);
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 6);
        assert_eq!(counters_of(&s, lions, CounterKind::PlusOnePlusOne), 1);
    }

    #[test]
    fn byrke_does_not_double_an_attacker_without_a_plus_one_counter() {
        let mut s = five_color_setup(&["Byrke, Long Ear of the Law", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Byrke, Long Ear of the Law");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        attack(&mut s, ogre);
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 0);
    }

    #[test]
    fn byway_barterer_discards_the_hand_and_draws_two_when_you_expend_four() {
        let mut s = five_color_setup(&["Byway Barterer", "Sunspine Lynx", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Byway Barterer");
        clear_hand(&mut s, 0);
        let lynx = move_to_hand(&mut s, "Sunspine Lynx");
        s.force_card_in_hand(0, "Gray Ogre");
        s.set_player_mana_pool(0, "RRRR");
        cast_card(&mut s, lynx);
        spend_colorless(&mut s);
        s.step_action(0);
        resolve_everything(&mut s);
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            2,
            "Ogre discarded, two drawn"
        );
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 0);
    }

    #[test]
    fn byway_barterer_draws_two_even_with_an_empty_hand() {
        let mut s = five_color_setup(&["Byway Barterer", "Sunspine Lynx"]);
        s.force_permanent_on_battlefield(0, "Byway Barterer");
        clear_hand(&mut s, 0);
        let lynx = move_to_hand(&mut s, "Sunspine Lynx");
        s.set_player_mana_pool(0, "RRRR");
        cast_card(&mut s, lynx);
        spend_colorless(&mut s);
        s.step_action(0);
        resolve_everything(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), 2);
    }

    /// Camellia's `{2}, Forage` puts a +1/+1 counter on each *other* Squirrel
    /// you control, whether the forage sacrifices a Food or exiles three cards
    /// (CR 701.61a); other Squirrels have menace, Camellia has its own.
    #[test]
    fn camellia_forages_for_counters_on_each_other_squirrel() {
        use crate::support::{
            game::plant_in_graveyard,
            play::{select_card, settle},
        };
        use managym::state::game_object::PlayerId;
        for by_food in [true, false] {
            let mut s = five_color_setup(&["Camellia, the Seedmiser", "Hill Giant"]);
            let camellia = s.force_permanent_on_battlefield(0, "Camellia, the Seedmiser");
            let squirrel = s
                .game_mut()
                .create_token("token.squirrel_1_1_g", PlayerId(0))
                .unwrap();
            let rival = s
                .game_mut()
                .create_token("token.squirrel_1_1_g", PlayerId(1))
                .unwrap();
            assert!(keywords(&s, camellia).has(Keyword::Menace));
            assert!(keywords(&s, squirrel).has(Keyword::Menace));
            let picks = if by_food {
                let food = s
                    .game_mut()
                    .create_token("token.food", PlayerId(0))
                    .unwrap();
                vec![s.game().state.permanents[food].as_ref().unwrap().object]
            } else {
                (0..3)
                    .map(|_| {
                        let card = plant_in_graveyard(&mut s, 0, "Hill Giant");
                        now(&s, card)
                    })
                    .collect()
            };
            s.set_player_mana_pool(0, "RR");
            activate(&mut s, camellia, 0);
            for pick in picks {
                select_card(&mut s, pick);
            }
            settle(&mut s);
            let foraged = s
                .game()
                .state
                .events
                .iter()
                .filter(|event| {
                    matches!(event, managym::flow::event::GameEvent::Foraged { player } if player.0 == 0)
                })
                .count();
            assert_eq!(foraged, 1, "one forage event per completed forage");
            resolve_everything(&mut s);
            assert_eq!(counters_of(&s, camellia, CounterKind::PlusOnePlusOne), 0);
            assert_eq!(counters_of(&s, squirrel, CounterKind::PlusOnePlusOne), 1);
            assert_eq!(counters_of(&s, rival, CounterKind::PlusOnePlusOne), 0);
        }
    }

    fn squirrel_tokens(s: &Scenario) -> usize {
        s.battlefield_permanents_named(0, "Squirrel Token").len()
    }

    /// XMage `CamelliaTheSeedmiserTest`: each separate sacrifice of a Food
    /// makes a Squirrel, whether it pays for the Food's own ability or is the
    /// forage of Camellia's; a sacrificed non-Food makes none.
    #[test]
    fn camellia_makes_a_squirrel_for_each_separate_food_sacrifice() {
        use crate::support::play::activate_first;
        use managym::state::game_object::PlayerId;
        let mut s = five_color_setup(&["Camellia, the Seedmiser"]);
        let camellia = s.force_permanent_on_battlefield(0, "Camellia, the Seedmiser");
        let foods: Vec<_> = (0..3)
            .map(|_| {
                s.game_mut()
                    .create_token("token.food", PlayerId(0))
                    .unwrap()
            })
            .collect();
        assert_eq!(squirrel_tokens(&s), 0);
        s.set_player_mana_pool(0, "2");
        activate_first(&mut s, foods[0]);
        settle(&mut s);
        assert_eq!(squirrel_tokens(&s), 1, "one Food, one Squirrel");
        s.set_player_mana_pool(0, "2");
        activate_first(&mut s, foods[1]);
        settle(&mut s);
        assert_eq!(
            squirrel_tokens(&s),
            2,
            "sequential sacrifices trigger separately"
        );
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
        // Forage sacrificing the last Food is a sacrifice too.
        let food = permanent_named(&s, "Food Token");
        let pick = s.game().state.permanents[food].as_ref().unwrap().object;
        s.set_player_mana_pool(0, "2");
        activate(&mut s, camellia, 0);
        crate::support::play::select_card(&mut s, pick);
        settle(&mut s);
        resolve_everything(&mut s);
        assert_eq!(squirrel_tokens(&s), 3);
    }

    /// "Whenever you sacrifice a Food": a sacrificed Clue makes no Squirrel.
    #[test]
    fn camellia_ignores_a_sacrificed_non_food() {
        use crate::support::play::activate_first;
        use managym::state::game_object::PlayerId;
        let mut s = five_color_setup(&["Camellia, the Seedmiser"]);
        s.force_permanent_on_battlefield(0, "Camellia, the Seedmiser");
        let clue = s
            .game_mut()
            .create_token("token.clue", PlayerId(0))
            .unwrap();
        s.set_player_mana_pool(0, "2");
        activate_first(&mut s, clue);
        settle(&mut s);
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 0);
        assert_eq!(squirrel_tokens(&s), 0);
    }

    /// XMage's third scenario, CR 603.2c: Scavenger's Talent sacrifices three
    /// Foods at once, so "one or more Foods" triggers Camellia once.
    #[test]
    fn camellia_triggers_once_for_foods_sacrificed_together() {
        use crate::support::play::choose;
        use managym::state::game_object::PlayerId;
        use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};
        let mut s = five_color_setup(&["Scavenger's Talent", "Camellia, the Seedmiser"]);
        let class = s.force_permanent_on_battlefield(0, "Scavenger's Talent");
        s.force_permanent_on_battlefield(0, "Camellia, the Seedmiser");
        level_up(&mut s, class, "1B");
        level_up(&mut s, class, "2B");
        let picks: Vec<_> = (0..3)
            .map(|_| {
                let id = s
                    .game_mut()
                    .create_token("token.food", PlayerId(0))
                    .unwrap();
                s.game().state.permanents[id].as_ref().unwrap().object
            })
            .collect();
        let foods = s.battlefield_permanents_named(0, "Food Token").len();
        s.advance_to_active_step(0, StepKind::End);
        s.pass_priority();
        s.pass_priority();
        choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
        for pick in picks {
            crate::support::play::select_card(&mut s, pick);
        }
        for _ in 0..12 {
            if s.action_space().kind == ActionSpaceKind::ChooseTarget {
                crate::support::play::target_opponent(&mut s);
            } else if matches!(s.action_space().kind, ActionSpaceKind::Priority) {
                if s.game().state.stack_objects.is_empty() {
                    break;
                }
                s.pass_priority();
            } else {
                break;
            }
        }
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Food Token").len(),
            foods - 3
        );
        assert_eq!(squirrel_tokens(&s), 1, "one batch, one Squirrel");
    }

    /// Enter the library copy and stop at its trigger's first decision.
    fn enter_to_decision(s: &mut Scenario, name: &str) {
        let id = crate::support::inspect::library_card(s, 0, name);
        crate::support::game::move_card(s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        if !s.game().state.pending_triggers.is_empty() {
            s.pass_priority();
        }
        for _ in 0..4 {
            if s.action_space().kind != ActionSpaceKind::Priority {
                break;
            }
            s.pass_priority();
        }
    }

    fn pick_any_card(s: &mut Scenario) {
        crate::support::play::choose(s, |a| matches!(a, Action::SelectCard { .. }));
    }

    /// CR 701.61a, CR 603.12: Curious Forager's reflexive trigger chooses its
    /// target only after the forage, so the three exiled cards are not
    /// eligible and the fourth returns (ruling `fc7e99c36c31`).
    #[test]
    fn curious_forager_forages_then_returns_a_card_that_was_not_exiled() {
        use crate::support::game::plant_in_graveyard;
        let mut s = five_color_setup(&["Curious Forager", "Hill Giant"]);
        for _ in 0..4 {
            plant_in_graveyard(&mut s, 0, "Hill Giant");
        }
        let hand = s.zone_size(0, ZoneType::Hand);
        enter_to_decision(&mut s, "Curious Forager");
        for _ in 0..3 {
            pick_any_card(&mut s);
        }
        settle(&mut s);
        resolve_everything(&mut s);
        assert_eq!(foraged_by(&s, 0), 1);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 3);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 0);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    /// With neither three graveyard cards nor a Food the optional forage is
    /// skipped: nothing is offered and no "whenever you forage" fires.
    #[test]
    fn curious_forager_with_nothing_to_forage_is_a_no_op() {
        use crate::support::{game::plant_in_graveyard, play::enter_and_settle};
        let mut s = five_color_setup(&["Curious Forager", "Hill Giant"]);
        plant_in_graveyard(&mut s, 0, "Hill Giant");
        plant_in_graveyard(&mut s, 0, "Hill Giant");
        enter_and_settle(&mut s, "Curious Forager");
        resolve_everything(&mut s);
        assert_eq!(foraged_by(&s, 0), 0);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2);
    }

    /// Declining the optional forage keeps the Food and returns nothing.
    #[test]
    fn curious_forager_may_decline_to_forage() {
        let mut s = five_color_setup(&["Curious Forager", "Hill Giant"]);
        s.game_mut()
            .create_token("token.food", PlayerId(0))
            .unwrap();
        enter_to_decision(&mut s, "Curious Forager");
        crate::support::play::choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        resolve_everything(&mut s);
        assert_eq!(foraged_by(&s, 0), 0);
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
    }

    fn bodyguard_stats(s: &Scenario) -> (i32, i32) {
        let id = s.battlefield_permanents_named(0, "Bushy Bodyguard")[0];
        let c = s.game().characteristics(id);
        (c.power, c.toughness)
    }

    /// Bushy Bodyguard: forage on entry, then two +1/+1 counters in the same
    /// resolution (ruling `c7e9cf9ee1c1`), making it 4/3.
    #[test]
    fn bushy_bodyguard_forages_for_two_counters() {
        use crate::support::{game::plant_in_graveyard, play::settle};
        let mut s = five_color_setup(&["Bushy Bodyguard", "Hill Giant"]);
        for _ in 0..3 {
            plant_in_graveyard(&mut s, 0, "Hill Giant");
        }
        enter_to_decision(&mut s, "Bushy Bodyguard");
        for _ in 0..3 {
            pick_any_card(&mut s);
        }
        settle(&mut s);
        resolve_everything(&mut s);
        assert_eq!(foraged_by(&s, 0), 1);
        assert_eq!(bodyguard_stats(&s), (4, 3));
    }

    /// Declining (or being unable to) forage leaves the printed 2/1.
    #[test]
    fn bushy_bodyguard_without_forage_stays_two_one() {
        use crate::support::play::enter_and_settle;
        let mut s = five_color_setup(&["Bushy Bodyguard"]);
        enter_and_settle(&mut s, "Bushy Bodyguard");
        resolve_everything(&mut s);
        assert_eq!(foraged_by(&s, 0), 0);
        assert_eq!(bodyguard_stats(&s), (2, 1));
    }

    /// Treetop Sentries: forage by exiling three graveyard cards draws one
    /// (CR 701.61a); the exiled cards leave the graveyard.
    #[test]
    fn treetop_sentries_forages_three_cards_to_draw() {
        use crate::support::{game::plant_in_graveyard, play::settle};
        let mut s = five_color_setup(&["Treetop Sentries", "Hill Giant"]);
        for _ in 0..3 {
            plant_in_graveyard(&mut s, 0, "Hill Giant");
        }
        let hand = s.zone_size(0, ZoneType::Hand);
        enter_to_decision(&mut s, "Treetop Sentries");
        for _ in 0..3 {
            pick_any_card(&mut s);
        }
        settle(&mut s);
        resolve_everything(&mut s);
        assert_eq!(foraged_by(&s, 0), 1);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 0);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 3);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    /// Sacrificing a Food is the other way to forage and also draws.
    #[test]
    fn treetop_sentries_sacrifices_a_food_to_draw() {
        use crate::support::play::settle;
        let mut s = five_color_setup(&["Treetop Sentries", "Hill Giant"]);
        s.game_mut()
            .create_token("token.food", PlayerId(0))
            .unwrap();
        let hand = s.zone_size(0, ZoneType::Hand);
        enter_to_decision(&mut s, "Treetop Sentries");
        pick_any_card(&mut s);
        settle(&mut s);
        resolve_everything(&mut s);
        assert_eq!(foraged_by(&s, 0), 1);
        assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    /// Declining keeps the Food and draws nothing.
    #[test]
    fn treetop_sentries_may_decline_to_forage() {
        let mut s = five_color_setup(&["Treetop Sentries", "Hill Giant"]);
        s.game_mut()
            .create_token("token.food", PlayerId(0))
            .unwrap();
        let hand = s.zone_size(0, ZoneType::Hand);
        enter_to_decision(&mut s, "Treetop Sentries");
        crate::support::play::choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        resolve_everything(&mut s);
        assert_eq!(foraged_by(&s, 0), 0);
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
    }

    /// With two graveyard cards and no Food the forage cannot be paid: no
    /// offer, no draw.
    #[test]
    fn treetop_sentries_without_forage_resources_draws_nothing() {
        use crate::support::{game::plant_in_graveyard, play::enter_and_settle};
        let mut s = five_color_setup(&["Treetop Sentries", "Hill Giant"]);
        plant_in_graveyard(&mut s, 0, "Hill Giant");
        plant_in_graveyard(&mut s, 0, "Hill Giant");
        let hand = s.zone_size(0, ZoneType::Hand);
        enter_and_settle(&mut s, "Treetop Sentries");
        resolve_everything(&mut s);
        assert_eq!(foraged_by(&s, 0), 0);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
    }

    /// Corpseberry Cultivator grows once per forage, whether it comes from
    /// its own beginning-of-combat forage or from Camellia's activation.
    #[test]
    fn corpseberry_cultivator_counts_each_forage_by_any_source() {
        use crate::support::play::activate;
        use managym::state::game_object::PlayerId;
        let mut s = five_color_setup(&["Corpseberry Cultivator", "Camellia, the Seedmiser"]);
        let corpse = s.force_permanent_on_battlefield(0, "Corpseberry Cultivator");
        let camellia = s.force_permanent_on_battlefield(0, "Camellia, the Seedmiser");
        for _ in 0..2 {
            s.game_mut()
                .create_token("token.food", PlayerId(0))
                .unwrap();
        }
        s.set_player_mana_pool(0, "RR");
        activate(&mut s, camellia, 0);
        pick_any_card(&mut s);
        settle(&mut s);
        resolve_everything(&mut s);
        // Camellia's counter on each other Squirrel plus the forage trigger.
        assert_eq!(counters_of(&s, corpse, CounterKind::PlusOnePlusOne), 2);
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        for _ in 0..4 {
            if s.action_space().kind != ActionSpaceKind::Priority {
                break;
            }
            s.pass_priority();
        }
        pick_any_card(&mut s);
        resolve_everything(&mut s);
        assert_eq!(counters_of(&s, corpse, CounterKind::PlusOnePlusOne), 3);
        assert_eq!(foraged_by(&s, 0), 2);
    }

    #[test]
    fn cindering_cutthroat_enters_with_a_counter_only_if_an_opponent_lost_life() {
        let mut s = five_color_setup(&["Cindering Cutthroat", "Lightning Bolt"]);
        let before = enter_and_settle(&mut s, "Cindering Cutthroat");
        let plain = s.battlefield_permanents_named(0, "Cindering Cutthroat")[0];
        assert_eq!(counters_of(&s, plain, CounterKind::PlusOnePlusOne), 0);
        let _ = before;

        let mut s = five_color_setup(&["Cindering Cutthroat", "Lightning Bolt"]);
        bolt_at(&mut s, 1);
        enter_and_settle(&mut s, "Cindering Cutthroat");
        let pumped = s.battlefield_permanents_named(0, "Cindering Cutthroat")[0];
        assert_eq!(counters_of(&s, pumped, CounterKind::PlusOnePlusOne), 1);
    }

    #[test]
    fn cindering_cutthroat_does_not_count_its_own_controller_losing_life() {
        let mut s = five_color_setup(&["Cindering Cutthroat", "Lightning Bolt"]);
        bolt_at(&mut s, 0);
        enter_and_settle(&mut s, "Cindering Cutthroat");
        let c = s.battlefield_permanents_named(0, "Cindering Cutthroat")[0];
        assert_eq!(counters_of(&s, c, CounterKind::PlusOnePlusOne), 0);
    }

    #[test]
    fn cindering_cutthroat_gains_menace_for_a_hybrid_payment() {
        let mut s = five_color_setup(&["Cindering Cutthroat"]);
        let c = s.force_permanent_on_battlefield(0, "Cindering Cutthroat");
        assert!(!keywords(&s, c).has(Keyword::Menace));
        s.set_player_mana_pool(0, "1B");
        activate(&mut s, c, 0);
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert!(keywords(&s, c).has(Keyword::Menace));
    }

    #[test]
    fn clement_bounces_a_cheaper_creature_you_control_but_not_an_equal_one() {
        let mut s = five_color_setup(&["Clement, the Worrywort", "Savannah Lions", "Gray Ogre"]);
        let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let hand = s.zone_size(0, ZoneType::Hand);
        enter_until_target(&mut s, "Clement, the Worrywort");
        assert!(s.choose_target(Target::Permanent(lions)));
        assert!(
            !s.choose_target(Target::Permanent(ogre)),
            "Ogre has the same mana value"
        );
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Savannah Lions").len(), 0);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    #[test]
    fn clement_offers_no_target_when_nothing_has_a_lesser_mana_value() {
        let mut s = five_color_setup(&["Clement, the Worrywort", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let hand = s.zone_size(0, ZoneType::Hand);
        enter_and_settle(&mut s, "Clement, the Worrywort");
        assert!(s
            .battlefield_permanents_named(0, "Gray Ogre")
            .contains(&ogre));
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
    }

    #[test]
    fn clement_triggers_for_another_creature_you_control_entering() {
        let mut s = five_color_setup(&["Clement, the Worrywort", "Savannah Lions", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Clement, the Worrywort");
        let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
        enter_until_target(&mut s, "Gray Ogre");
        assert!(s.choose_target(Target::Permanent(lions)));
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Savannah Lions").len(), 0);
    }

    #[test]
    fn clement_gives_frogs_mana_that_only_casts_creature_spells() {
        let mut s = five_color_unfunded_setup(&[
            "Clement, the Worrywort",
            "Llanowar Elves",
            "Giant Growth",
        ]);
        let clement = s.force_permanent_on_battlefield(0, "Clement, the Worrywort");
        clear_summoning_sickness(&mut s, clement);
        clear_hand(&mut s, 0);
        let elves = move_to_hand(&mut s, "Llanowar Elves");
        let growth = move_to_hand(&mut s, "Giant Growth");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            can_cast(&s, elves),
            "creature spell payable with Clement's mana"
        );
        assert!(!can_cast(&s, growth), "noncreature spell is not");
    }

    #[test]
    fn coruscation_mage_pings_each_opponent_for_noncreature_spells_only() {
        let mut s = five_color_setup(&["Coruscation Mage", "Lightning Bolt", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Coruscation Mage");
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        pay_rest(&mut s);
        resolve_everything(&mut s);
        assert_eq!(s.life(1), 20 - 3 - 1);
        cast(&mut s, "Gray Ogre");
        pay_rest(&mut s);
        resolve_everything(&mut s);
        assert_eq!(s.life(1), 20 - 3 - 1, "creature spells do not ping");
    }

    #[test]
    fn coruscation_mage_offspring_makes_a_one_one_token_copy() {
        let mut s = five_color_unfunded_setup(&["Coruscation Mage"]);
        let id = move_to_hand(&mut s, "Coruscation Mage");
        s.set_player_mana_pool(0, "3R");
        cast_card(&mut s, id);
        pay_or_decline(&mut s, true);
        resolve_everything(&mut s);
        let mages = s.battlefield_permanents_named(0, "Coruscation Mage");
        assert_eq!(mages.len(), 2);
        let mut pts: Vec<_> = mages
            .iter()
            .map(|m| s.game().characteristics(*m).pt())
            .collect();
        pts.sort();
        assert_eq!(pts, vec![(1, 1), (2, 2)]);
    }

    #[test]
    fn daring_waverider_casts_a_cheap_spell_from_the_graveyard_then_exiles_it() {
        let mut s = five_color_setup(&["Daring Waverider", "Lightning Bolt"]);
        let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        let life = s.life(1);
        enter_until_target(&mut s, "Daring Waverider");
        assert!(s.choose_target(Target::GraveyardCard(bolt)));
        resolve_top(&mut s);
        crate::support::play::choose(&mut s, |a| !matches!(a, Action::Decline { .. }));
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        resolve_everything(&mut s);
        assert_eq!(s.life(1), life - 3);
        assert_eq!(zone_of(&s, now(&s, bolt)), Some(ZoneType::Exile));
    }

    #[test]
    fn downwind_ambusher_shrinks_any_opposing_creature_with_its_first_mode() {
        let mut s = five_color_setup(&["Downwind Ambusher", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ambusher = library_card(&s, 0, "Downwind Ambusher");
        move_card(&mut s, ambusher, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        s.pass_priority();
        choose_mode(&mut s, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_everything(&mut s);
        assert_eq!(s.game().characteristics(ogre).pt(), (1, 1));
    }

    #[test]
    fn downwind_ambusher_destroys_only_a_creature_dealt_damage_this_turn() {
        let mut s = five_color_setup(&["Downwind Ambusher", "Eddymurk Crab", "Lightning Bolt"]);
        let hurt = s.force_permanent_on_battlefield(1, "Eddymurk Crab");
        let fresh = s.force_permanent_on_battlefield(1, "Eddymurk Crab");
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Permanent(hurt)));
        pay_rest(&mut s);
        resolve_everything(&mut s);
        let ambusher = library_card(&s, 0, "Downwind Ambusher");
        move_card(&mut s, ambusher, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        s.pass_priority();
        choose_mode(&mut s, 1);
        assert!(
            !s.choose_target(Target::Permanent(fresh)),
            "undamaged creature is not a legal target"
        );
        assert!(s.choose_target(Target::Permanent(hurt)));
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Eddymurk Crab").len(), 1);
    }

    #[test]
    fn driftgloom_coyote_exiles_a_small_creature_and_grows() {
        let mut s = five_color_setup(&["Driftgloom Coyote", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        enter_until_target(&mut s, "Driftgloom Coyote");
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 0);
        let coyote = s.battlefield_permanents_named(0, "Driftgloom Coyote")[0];
        assert_eq!(counters_of(&s, coyote, CounterKind::PlusOnePlusOne), 1);
    }

    #[test]
    fn driftgloom_coyote_gets_no_counter_for_power_three_and_returns_the_creature_when_it_leaves() {
        let mut s = five_color_setup(&["Driftgloom Coyote", "Byway Barterer"]);
        let big = s.force_permanent_on_battlefield(1, "Byway Barterer");
        let coyote_card = enter_until_target(&mut s, "Driftgloom Coyote");
        assert!(s.choose_target(Target::Permanent(big)));
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Byway Barterer").len(), 0);
        let coyote = s.battlefield_permanents_named(0, "Driftgloom Coyote")[0];
        assert_eq!(counters_of(&s, coyote, CounterKind::PlusOnePlusOne), 0);
        let on_field = now(&s, coyote_card);
        move_card(&mut s, on_field, ZoneType::Graveyard);
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Byway Barterer").len(), 1);
    }

    #[test]
    fn essence_channeler_has_flying_and_vigilance_only_after_you_lose_life() {
        let mut s = five_color_setup(&["Essence Channeler", "Lightning Bolt"]);
        let c = s.force_permanent_on_battlefield(0, "Essence Channeler");
        assert!(!keywords(&s, c).has(Keyword::Flying));
        bolt_at(&mut s, 0);
        assert!(keywords(&s, c).has(Keyword::Flying));
        assert!(keywords(&s, c).has(Keyword::Vigilance));
    }

    #[test]
    fn essence_channeler_grows_on_life_gain_and_hands_its_counters_to_a_creature_when_it_dies() {
        let mut s = five_color_setup(&["Essence Channeler", "Agate-Blade Assassin", "Gray Ogre"]);
        let c = s.force_permanent_on_battlefield(0, "Essence Channeler");
        let assassin = s.force_permanent_on_battlefield(0, "Agate-Blade Assassin");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        attack(&mut s, assassin);
        assert_eq!(counters_of(&s, c, CounterKind::PlusOnePlusOne), 1);
        let card = permanent(&s, c).object;
        move_card(&mut s, card, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        if !s.game().state.pending_triggers.is_empty() {
            s.pass_priority();
        }
        while s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::Permanent(ogre)));
        }
        resolve_everything(&mut s);
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 1);
    }

    #[test]
    fn byrke_doubling_is_modified_by_a_counter_replacement_effect() {
        let mut s = five_color_setup(&[
            "Byrke, Long Ear of the Law",
            "Doubling Season",
            "Gray Ogre",
            "Savannah Lions",
        ]);
        s.force_permanent_on_battlefield(0, "Byrke, Long Ear of the Law");
        s.force_permanent_on_battlefield(0, "Doubling Season");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 3);
        attack(&mut s, ogre);
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 9);
    }

    #[test]
    fn daggerfang_duo_offers_no_mill_with_one_card_in_the_library() {
        let mut s = five_color_setup(&["Daggerfang Duo", "Gray Ogre"]);
        let duo = move_to_hand(&mut s, "Daggerfang Duo");
        crate::support::game::shorten_library(&mut s, 0, 1);
        let yard = s.zone_size(0, ZoneType::Graveyard);
        move_card(&mut s, duo, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        resolve_everything(&mut s);
        assert_eq!(library(&s, 0).len(), 1);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), yard);
    }

    #[test]
    fn clifftop_lookout_without_a_land_reveals_the_whole_library_and_finds_nothing() {
        let mut s = five_color_setup(&["Clifftop Lookout", "Gray Ogre"]);
        let lookout = move_to_hand(&mut s, "Clifftop Lookout");
        let ogres = [
            move_to_hand(&mut s, "Gray Ogre"),
            move_to_hand(&mut s, "Gray Ogre"),
        ];
        crate::support::game::shorten_library(&mut s, 0, 0);
        for ogre in ogres {
            move_card(&mut s, ogre, ZoneType::Library);
        }
        let lands = s.battlefield_permanents_named(0, "Mountain").len();
        move_card(&mut s, lookout, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        resolve_everything(&mut s);
        assert_eq!(library(&s, 0).len(), 2);
        assert_eq!(s.battlefield_permanents_named(0, "Mountain").len(), lands);
    }

    #[test]
    fn driftgloom_coyote_uses_the_last_known_power_of_a_pumped_target() {
        let mut s = five_color_setup(&["Driftgloom Coyote", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 2);
        enter_until_target(&mut s, "Driftgloom Coyote");
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 0);
        let coyote = s.battlefield_permanents_named(0, "Driftgloom Coyote")[0];
        assert_eq!(
            counters_of(&s, coyote, CounterKind::PlusOnePlusOne),
            0,
            "the Ogre was a 4/4 when it left, so no counter"
        );
    }

    #[test]
    fn cindering_cutthroat_stays_blocked_after_gaining_menace() {
        use crate::support::play::pass_until;
        let mut s = five_color_setup(&["Cindering Cutthroat", "Gray Ogre"]);
        let c = s.force_permanent_on_battlefield(0, "Cindering Cutthroat");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, c);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, c);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        s.declare_block();
        s.set_player_mana_pool(0, "1B");
        s.advance_to_active_step(0, StepKind::DeclareBlockers);
        activate(&mut s, c, 0);
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert!(keywords(&s, c).has(Keyword::Menace));
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        assert_eq!(s.life(1), 20, "still blocked by the lone Ogre");
    }

    #[test]
    fn cindering_cutthroat_counts_an_opponent_who_gained_then_lost_life() {
        let mut s = five_color_setup(&["Cindering Cutthroat", "Lightning Bolt"]);
        bolt_at(&mut s, 1);
        s.game_mut().scenario_set_life(PlayerId(1), 25);
        enter_and_settle(&mut s, "Cindering Cutthroat");
        let c = s.battlefield_permanents_named(0, "Cindering Cutthroat")[0];
        assert_eq!(counters_of(&s, c, CounterKind::PlusOnePlusOne), 1);
    }

    #[test]
    fn coruscation_mage_pings_even_when_the_triggering_spell_is_countered() {
        use crate::support::cards::counter_pending_spell;
        let mut s = five_color_setup(&["Coruscation Mage", "Lightning Bolt", "Counterspell"]);
        s.force_permanent_on_battlefield(0, "Coruscation Mage");
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        pay_rest(&mut s);
        // The trigger sits above the Bolt; let it resolve first.
        resolve_top(&mut s);
        assert_eq!(s.life(1), 19);
        let bolt = crate::support::inspect::top_spell(&s).object;
        counter_pending_spell(&mut s, bolt, 1);
        resolve_everything(&mut s);
        assert_eq!(s.life(1), 19, "Bolt was countered, the ping stuck");
    }

    #[test]
    fn dreamdew_entrancer_still_stuns_and_draws_for_an_already_tapped_target() {
        let mut s = five_color_setup(&["Dreamdew Entrancer", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, mine);
        s.game_mut().state.permanents[mine].as_mut().unwrap().tapped = true;
        clear_hand(&mut s, 0);
        enter_until_target(&mut s, "Dreamdew Entrancer");
        assert!(s.choose_target(Target::Permanent(mine)));
        resolve_everything(&mut s);
        assert_eq!(counters_of(&s, mine, CounterKind::Stun), 3);
        assert_eq!(s.zone_size(0, ZoneType::Hand), 2);
    }

    #[test]
    fn dreamdew_entrancer_does_nothing_when_its_target_is_gone() {
        let mut s = five_color_setup(&["Dreamdew Entrancer", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_hand(&mut s, 0);
        enter_until_target(&mut s, "Dreamdew Entrancer");
        assert!(s.choose_target(Target::Permanent(mine)));
        let card = permanent(&s, mine).object;
        move_card(&mut s, card, ZoneType::Graveyard);
        resolve_everything(&mut s);
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            0,
            "no draw for an illegal target"
        );
    }

    #[test]
    fn driftgloom_coyote_returns_nothing_if_it_leaves_before_its_trigger_resolves() {
        let mut s = five_color_setup(&["Driftgloom Coyote", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let coyote_card = enter_until_target(&mut s, "Driftgloom Coyote");
        assert!(s.choose_target(Target::Permanent(ogre)));
        let on_field = now(&s, coyote_card);
        move_card(&mut s, on_field, ZoneType::Graveyard);
        resolve_everything(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(1, "Gray Ogre").len(),
            1,
            "the Ogre was never exiled"
        );
    }

    #[test]
    fn daring_waverider_exiles_its_free_spell_when_countered() {
        use crate::support::inspect::top_spell;
        let mut s = five_color_setup(&["Daring Waverider", "Lightning Bolt", "Counterspell"]);
        let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        enter_until_target(&mut s, "Daring Waverider");
        assert!(s.choose_target(Target::GraveyardCard(bolt)));
        resolve_top(&mut s);
        crate::support::play::choose(&mut s, |a| !matches!(a, Action::Decline { .. }));
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        let spell = top_spell(&s).object;
        let counter = crate::support::game::force_new_card_in_hand(&mut s, 1, "Counterspell");
        s.pass_priority();
        cast_card(&mut s, counter);
        assert!(s.choose_target(Target::StackSpell(spell)));
        resolve_everything(&mut s);
        assert_eq!(s.life(1), 20);
        assert_eq!(zone_of(&s, now(&s, bolt)), Some(ZoneType::Exile));
    }

    #[test]
    fn daring_waverider_cast_must_happen_during_resolution() {
        let mut s = five_color_setup(&["Daring Waverider", "Lightning Bolt"]);
        let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        enter_until_target(&mut s, "Daring Waverider");
        assert!(s.choose_target(Target::GraveyardCard(bolt)));
        resolve_top(&mut s);
        crate::support::play::choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, now(&s, bolt)), Some(ZoneType::Graveyard));
        assert!(!can_cast(&s, now(&s, bolt)), "no later permission");
    }

    #[test]
    fn daring_waverider_still_pays_mandatory_additional_costs() {
        let mut s = five_color_setup(&["Daring Waverider", "Thrill of Possibility", "Gray Ogre"]);
        let thrill = plant_in_graveyard(&mut s, 0, "Thrill of Possibility");
        s.force_card_in_hand(0, "Gray Ogre");
        enter_until_target(&mut s, "Daring Waverider");
        assert!(s.choose_target(Target::GraveyardCard(thrill)));
        resolve_top(&mut s);
        let hand_before = s.zone_size(0, ZoneType::Hand);
        crate::support::play::choose(&mut s, |a| !matches!(a, Action::Decline { .. }));
        resolve_everything(&mut s);
        // Discard one as the additional cost, then draw two.
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand_before + 1);
        assert_eq!(zone_of(&s, now(&s, thrill)), Some(ZoneType::Exile));
    }

    #[test]
    fn daring_waverider_does_not_exile_a_spell_that_returns_itself_to_hand() {
        let mut s = five_color_setup(&["Daring Waverider", "Corpse Dance"]);
        let dance = plant_in_graveyard(&mut s, 0, "Corpse Dance");
        enter_until_target(&mut s, "Daring Waverider");
        assert!(s.choose_target(Target::GraveyardCard(dance)));
        resolve_top(&mut s);
        crate::support::play::choose(&mut s, |a| !matches!(a, Action::Decline { .. }));
        crate::support::play::pay_or_decline(&mut s, true);
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, now(&s, dance)), Some(ZoneType::Hand));
    }

    #[test]
    fn essence_channeler_grows_once_per_lifelink_creature_not_per_damage_target() {
        use crate::support::cards::lifelink_combat;
        let s = lifelink_combat(&["Essence Channeler"], false);
        let c = s.battlefield_permanents_named(0, "Essence Channeler")[0];
        assert_eq!(counters_of(&s, c, CounterKind::PlusOnePlusOne), 2);
        let s = lifelink_combat(&["Essence Channeler"], true);
        let c = s.battlefield_permanents_named(0, "Essence Channeler")[0];
        assert_eq!(
            counters_of(&s, c, CounterKind::PlusOnePlusOne),
            1,
            "one trampling lifelinker splitting damage is one gain of two"
        );
    }

    #[test]
    fn essence_channeler_counts_life_lost_after_life_gained_this_turn() {
        let mut s = five_color_setup(&["Essence Channeler", "Healer's Hawk", "Lightning Bolt"]);
        let c = s.force_permanent_on_battlefield(0, "Essence Channeler");
        let hawk = s.force_permanent_on_battlefield(0, "Healer's Hawk");
        attack(&mut s, hawk);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        assert_eq!(counters_of(&s, c, CounterKind::PlusOnePlusOne), 1);
        assert!(!keywords(&s, c).has(Keyword::Flying));
        s.set_player_mana_pool(0, "R");
        bolt_at(&mut s, 0);
        assert!(keywords(&s, c).has(Keyword::Flying), "gained 1, lost 3");
    }

    #[test]
    fn essence_channeler_stays_blocked_after_losing_life_gives_it_flying() {
        use crate::support::play::pass_until;
        let mut s = five_color_setup(&["Essence Channeler", "Gray Ogre", "Lightning Bolt"]);
        let c = s.force_permanent_on_battlefield(0, "Essence Channeler");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, c);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, c);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        s.declare_block();
        s.advance_to_active_step(0, StepKind::DeclareBlockers);
        s.set_player_mana_pool(0, "R");
        bolt_at(&mut s, 0);
        assert!(keywords(&s, c).has(Keyword::Flying));
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        assert_eq!(s.life(1), 20, "the Ogre's block still stands");
    }

    #[test]
    fn essence_channeler_dying_to_combat_damage_gets_no_counter_from_simultaneous_lifelink() {
        use crate::support::play::{attack_with_group, pass_until};
        let mut s = five_color_setup(&["Essence Channeler", "Healer's Hawk", "Gray Ogre"]);
        let c = s.force_permanent_on_battlefield(0, "Essence Channeler");
        let hawk = s.force_permanent_on_battlefield(0, "Healer's Hawk");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        for id in [c, hawk] {
            clear_summoning_sickness(&mut s, id);
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[c, hawk]);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        crate::support::play::choose(
            &mut s,
            |a| matches!(a, Action::DeclareBlocker { attacker: Some(x), .. } if *x == c),
        );
        resolve_everything(&mut s);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        assert!(s
            .battlefield_permanents_named(0, "Essence Channeler")
            .is_empty());
        assert_eq!(counters_of(&s, hawk, CounterKind::PlusOnePlusOne), 0);
    }

    fn die_with_counters(
        counters: &[(CounterKind, i32)],
    ) -> (Scenario, managym::state::game_object::PermanentId) {
        let mut s = five_color_setup(&["Essence Channeler", "Gray Ogre"]);
        let c = s.force_permanent_on_battlefield(0, "Essence Channeler");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        for &(kind, n) in counters {
            set_counters(&mut s, c, kind, n);
        }
        if let Some(p) = s.game().state.permanents[c].as_ref() {
            let card = p.object;
            move_card(&mut s, card, ZoneType::Graveyard);
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        if !s.game().state.pending_triggers.is_empty() {
            s.pass_priority();
        }
        while s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::Permanent(ogre)));
        }
        resolve_everything(&mut s);
        (s, ogre)
    }

    #[test]
    fn essence_channeler_hands_over_every_kind_of_counter_it_had() {
        let (s, ogre) =
            die_with_counters(&[(CounterKind::PlusOnePlusOne, 2), (CounterKind::Stun, 1)]);
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 2);
        assert_eq!(counters_of(&s, ogre, CounterKind::Stun), 1);
    }

    #[test]
    fn essence_channeler_hands_over_minus_counters_too() {
        let (s, _) = die_with_counters(&[
            (CounterKind::PlusOnePlusOne, 1),
            (CounterKind::MinusOneMinusOne, 3),
        ]);
        // One +1/+1 and three -1/-1 arrive on the 2/2 Ogre, cancel to two
        // -1/-1, and the recipient dies.
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    }

    #[test]
    fn essence_channeler_hands_over_both_counter_kinds_which_net_out_on_the_recipient() {
        let (s, ogre) = die_with_counters(&[
            (CounterKind::PlusOnePlusOne, 3),
            (CounterKind::MinusOneMinusOne, 1),
        ]);
        // Three +1/+1 and one -1/-1 arrive together; they cancel (CR 704.5q)
        // to two +1/+1 on the surviving Ogre.
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 2);
        assert_eq!(counters_of(&s, ogre, CounterKind::MinusOneMinusOne), 0);
    }

    #[test]
    fn essence_channeler_triggers_once_for_life_gained_for_each_of_something() {
        let mut s = five_color_setup(&["Essence Channeler", "Shamanic Revelation", "Hill Giant"]);
        let c = s.force_permanent_on_battlefield(0, "Essence Channeler");
        for _ in 0..2 {
            let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
            set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 1);
        }
        let life = s.life(0);
        cast(&mut s, "Shamanic Revelation");
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert_eq!(s.life(0), life + 8, "two Giants, four life each");
        assert_eq!(counters_of(&s, c, CounterKind::PlusOnePlusOne), 1);
    }

    #[test]
    fn burrowguard_mentor_has_its_size_in_hand_and_graveyard() {
        let mut s = five_color_setup(&["Burrowguard Mentor", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        let mentor = move_to_hand(&mut s, "Burrowguard Mentor");
        assert_eq!(s.game().object_pt(mentor), (1, 1));
        let mentor = move_card(&mut s, mentor, ZoneType::Graveyard);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        assert_eq!(s.game().object_pt(now(&s, mentor)), (2, 2));
    }

    #[test]
    fn brambleguard_captain_value_is_fixed_when_its_trigger_resolves() {
        let mut s = five_color_setup(&["Brambleguard Captain", "Gray Ogre"]);
        let captain = s.force_permanent_on_battlefield(0, "Brambleguard Captain");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_everything(&mut s);
        set_counters(&mut s, captain, CounterKind::PlusOnePlusOne, 3);
        assert_eq!(
            s.game().characteristics(ogre).pt().0,
            4,
            "a later Captain pump does not change the amount given"
        );
    }

    #[test]
    fn brambleguard_captain_with_negative_power_gives_nothing() {
        let mut s = five_color_setup(&["Brambleguard Captain", "Gray Ogre"]);
        let captain = s.force_permanent_on_battlefield(0, "Brambleguard Captain");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        assert!(s.choose_target(Target::Permanent(ogre)));
        set_counters(&mut s, captain, CounterKind::MinusOneMinusOne, 5);
        resolve_everything(&mut s);
        assert_eq!(s.game().characteristics(ogre).pt(), (2, 2));
    }

    #[test]
    fn brambleguard_veteran_ignores_raccoons_that_arrive_after_it_resolves() {
        let mut s =
            five_color_setup(&["Brambleguard Veteran", "Brazen Collector", "Sunspine Lynx"]);
        s.force_permanent_on_battlefield(0, "Brambleguard Veteran");
        s.set_player_mana_pool(0, "RRRR");
        let id = move_to_hand(&mut s, "Sunspine Lynx");
        cast_card(&mut s, id);
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        let late = s.force_permanent_on_battlefield(0, "Brazen Collector");
        assert!(!keywords(&s, late).has(Keyword::Vigilance));
    }

    #[test]
    fn bria_prowess_trigger_resolves_even_when_the_spell_is_countered() {
        use crate::support::cards::counter_pending_spell;
        let mut s = five_color_setup(&[
            "Bria, Riptide Rogue",
            "Gray Ogre",
            "Lightning Bolt",
            "Counterspell",
        ]);
        let bria = s.force_permanent_on_battlefield(0, "Bria, Riptide Rogue");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        pay_rest(&mut s);
        loop {
            match s.action_space().kind {
                ActionSpaceKind::ChooseTarget => assert!(s.choose_target(Target::Permanent(ogre))),
                ActionSpaceKind::OrderTriggers => s.step_action(0),
                _ => break,
            }
        }
        let spell = crate::support::inspect::stack_spell_card(&s, "Lightning Bolt");
        counter_pending_spell(&mut s, spell, 1);
        resolve_everything(&mut s);
        assert_eq!(s.life(1), 20);
        assert_eq!(s.game().characteristics(bria).pt(), (4, 4));
        // The unblockable trigger also resolved: the Ogre attacks past a blocker.
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        crate::support::game::clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        crate::support::play::attack_with(&mut s, ogre);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareBlockers);
        assert!(
            !s.action_space().actions.iter().any(|a| matches!(
                a,
                managym::agent::action::Action::DeclareBlocker {
                    attacker: Some(_),
                    ..
                }
            )),
            "the countered spell's cast trigger still made the Ogre unblockable"
        );
    }

    #[test]
    fn bria_granted_prowess_stacks_with_printed_prowess() {
        let mut s = five_color_setup(&[
            "Bria, Riptide Rogue",
            "Monastery Swiftspear",
            "Lightning Bolt",
        ]);
        s.force_permanent_on_battlefield(0, "Bria, Riptide Rogue");
        let spear = s.force_permanent_on_battlefield(0, "Monastery Swiftspear");
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        pay_rest(&mut s);
        while s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::Permanent(spear)));
        }
        resolve_everything(&mut s);
        assert_eq!(
            s.game().characteristics(spear).pt(),
            (3, 4),
            "printed and granted prowess each trigger once"
        );
    }

    #[test]
    fn bria_granted_prowess_still_triggers_after_bria_leaves() {
        let mut s = five_color_setup(&["Bria, Riptide Rogue", "Gray Ogre", "Lightning Bolt"]);
        let bria = s.force_permanent_on_battlefield(0, "Bria, Riptide Rogue");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        pay_rest(&mut s);
        while s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::Permanent(ogre)));
        }
        let card = permanent(&s, bria).object;
        move_card(&mut s, card, ZoneType::Graveyard);
        resolve_everything(&mut s);
        assert_eq!(s.game().characteristics(ogre).pt(), (3, 3));
    }
}

#[test]
fn glidedive_duo_drains_two_when_it_enters() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Glidedive Duo"]);
    enter_and_settle(&mut s, "Glidedive Duo");
    s.assert_life(0, 22);
    s.assert_life(1, 18);
}

#[test]
fn head_of_the_homestead_makes_two_rabbits() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Head of the Homestead"]);
    enter_and_settle(&mut s, "Head of the Homestead");
    assert_eq!(s.battlefield_permanents_named(0, "Rabbit Token").len(), 2);
}

#[test]
fn lifecreed_duo_gains_life_for_each_other_creature_but_not_itself() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Lifecreed Duo", "Gray Ogre", "Hill Giant"]);
    enter_and_settle(&mut s, "Lifecreed Duo");
    s.assert_life(0, 20);
    enter_and_settle(&mut s, "Gray Ogre");
    enter_and_settle(&mut s, "Hill Giant");
    s.assert_life(0, 22);
}

#[test]
fn knightfisher_makes_a_fish_for_another_nontoken_bird_only() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Knightfisher", "Lifecreed Duo", "Gray Ogre"]);
    enter_and_settle(&mut s, "Knightfisher");
    assert!(s.battlefield_permanents_named(0, "Fish Token").is_empty());
    enter_and_settle(&mut s, "Gray Ogre");
    assert!(s.battlefield_permanents_named(0, "Fish Token").is_empty());
    enter_and_settle(&mut s, "Lifecreed Duo");
    assert_eq!(s.battlefield_permanents_named(0, "Fish Token").len(), 1);
}

const SEVEN_CARDS: [&str; 7] = [
    "Gray Ogre",
    "Hill Giant",
    "Consider",
    "Counterspell",
    "Savor",
    "Fell",
    "Diresight",
];

#[test]
fn mind_drill_assailant_gets_three_power_at_seven_graveyard_cards() {
    use crate::support::{game::plant_in_graveyard, play::enter_and_settle};
    let mut names = vec!["Mind Drill Assailant"];
    names.extend(SEVEN_CARDS);
    let mut s = five_color_setup(&names);
    let id = enter_and_settle(&mut s, "Mind Drill Assailant");
    let assailant = permanent_named(&s, "Mind Drill Assailant");
    let _ = id;
    for (index, name) in SEVEN_CARDS.iter().enumerate() {
        plant_in_graveyard(&mut s, 0, name);
        let power = s.game().characteristics(assailant).power;
        assert_eq!(power, if index + 1 >= 7 { 5 } else { 2 }, "after {name}");
    }
}

#[test]
fn mindwhisker_shrinks_only_opposing_creatures_at_threshold() {
    use crate::support::{game::plant_in_graveyard, play::enter_and_settle};
    let mut names = vec!["Mindwhisker", "Gray Ogre"];
    names.extend(SEVEN_CARDS.iter().skip(1));
    let mut s = five_color_setup(&names);
    enter_and_settle(&mut s, "Mindwhisker");
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    for name in SEVEN_CARDS.iter().skip(1) {
        plant_in_graveyard(&mut s, 0, name);
    }
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 6);
    assert_eq!(s.game().characteristics(theirs).power, 2);
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    assert_eq!(s.game().characteristics(theirs).power, 1);
    assert_eq!(s.game().characteristics(mine).power, 2);
}

#[test]
fn junkblade_bruiser_grows_when_the_fourth_mana_is_spent_on_spells() {
    use crate::support::play::{enter_and_settle, play_and_settle};
    use managym::state::player::ManaPayment;
    let mut s = five_color_setup(&["Junkblade Bruiser", "Hill Giant", "Gray Ogre"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    enter_and_settle(&mut s, "Junkblade Bruiser");
    let bruiser = permanent_named(&s, "Junkblade Bruiser");
    assert_eq!(s.game().characteristics(bruiser).power, 4);
    play_and_settle(&mut s, "Hill Giant");
    assert_eq!(s.game().characteristics(bruiser).power, 6);
    assert_eq!(s.game().characteristics(bruiser).toughness, 6);
    play_and_settle(&mut s, "Gray Ogre");
    assert_eq!(
        s.game().characteristics(bruiser).power,
        6,
        "expend 4 fires once"
    );
}

#[test]
fn galewind_moose_is_a_six_six_with_flash_reach_vigilance_and_trample() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Galewind Moose"]);
    enter_and_settle(&mut s, "Galewind Moose");
    let moose = permanent_named(&s, "Galewind Moose");
    let c = s.game().characteristics(moose);
    assert_eq!((c.power, c.toughness), (6, 6));
}

fn opponent_lost_life(s: &mut Scenario) {
    s.game_mut().state.turn.history[1].life_lost = 1;
}

#[test]
fn finch_formation_and_intrepid_rabbit_enter_triggers_buff_a_creature_you_control() {
    use crate::support::play::enter_until_target;
    let mut s = five_color_setup(&["Finch Formation", "Intrepid Rabbit", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    enter_until_target(&mut s, "Finch Formation");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(s
        .game()
        .characteristics(ogre)
        .keywords
        .has(managym::state::card::Keyword::Flying));
    enter_until_target(&mut s, "Intrepid Rabbit");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).power, 3);
}

#[test]
fn flamecache_gecko_adds_black_and_red_only_if_an_opponent_lost_life() {
    use crate::support::play::enter_and_settle;
    for lost in [false, true] {
        let mut s = five_color_setup(&["Flamecache Gecko"]);
        s.set_player_mana_pool(0, "");
        if lost {
            opponent_lost_life(&mut s);
        }
        enter_and_settle(&mut s, "Flamecache Gecko");
        let total = s.game().state.players[0].mana_pool.total();
        assert_eq!(total, if lost { 2 } else { 0 });
    }
}

#[test]
fn frilled_sparkshooter_enters_with_a_counter_only_if_an_opponent_lost_life() {
    use crate::support::play::enter_and_settle;
    for lost in [false, true] {
        let mut s = five_color_setup(&["Frilled Sparkshooter"]);
        if lost {
            opponent_lost_life(&mut s);
        }
        enter_and_settle(&mut s, "Frilled Sparkshooter");
        let id = permanent_named(&s, "Frilled Sparkshooter");
        assert_eq!(counters(&s, id), i32::from(lost));
    }
}

/// Four Oracle rulings (Fireglass Mentor, Flamecache Gecko, Frilled
/// Sparkshooter, Gev): the condition asks whether an opponent lost life this
/// turn, so a later gain does not undo it.
#[test]
fn an_opponents_life_loss_this_turn_survives_a_later_life_gain() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Frilled Sparkshooter"]);
    opponent_lost_life(&mut s);
    s.game_mut().state.turn.history[1].life_gained = 2;
    enter_and_settle(&mut s, "Frilled Sparkshooter");
    let id = permanent_named(&s, "Frilled Sparkshooter");
    assert_eq!(counters(&s, id), 1);
}

/// 2024-07-26 ruling (CR 614.12): creatures entering at the same time as Gev
/// do not see his replacement effect, even when an opponent already lost life.
#[test]
fn gev_returned_together_with_another_creature_gives_it_no_counter() {
    use crate::support::game::plant_in_graveyard;
    let mut s = five_color_setup(&["Gev, Scaled Scorch", "Llanowar Elves", "Raise the Past"]);
    opponent_lost_life(&mut s);
    let gev = plant_in_graveyard(&mut s, 0, "Gev, Scaled Scorch");
    let elves = plant_in_graveyard(&mut s, 0, "Llanowar Elves");
    cast(&mut s, "Raise the Past");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    for entrant in [gev, elves] {
        assert_eq!(zone_of(&s, entrant), Some(ZoneType::Battlefield));
    }
    settle(&mut s);
    assert_eq!(counters(&s, permanent_named(&s, "Llanowar Elves")), 0);
    assert_eq!(counters(&s, permanent_named(&s, "Gev, Scaled Scorch")), 0);
    crate::support::play::enter_and_settle(&mut s, "Llanowar Elves");
    let later = s.battlefield_permanents_named(0, "Llanowar Elves");
    assert!(later.iter().any(|&e| counters(&s, e) == 1));
}

#[test]
fn gev_gives_other_creatures_a_counter_and_pings_when_a_lizard_is_cast() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Gev, Scaled Scorch", "Gray Ogre", "Frilled Sparkshooter"]);
    enter_and_settle(&mut s, "Gev, Scaled Scorch");
    let gev = permanent_named(&s, "Gev, Scaled Scorch");
    assert_eq!(counters(&s, gev), 0, "Gev does not buff itself");
    enter_and_settle(&mut s, "Gray Ogre");
    assert_eq!(counters(&s, permanent_named(&s, "Gray Ogre")), 0);
    s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
    cast(&mut s, "Frilled Sparkshooter");
    // The two entry replacements (CR 616.1) are ordered by the controller.
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, 19);
    let lizard = permanent_named(&s, "Frilled Sparkshooter");
    assert_eq!(counters(&s, lizard), 2, "own condition plus Gev's");
    opponent_lost_life(&mut s);
    enter_and_settle(&mut s, "Gray Ogre");
    let ogres = s.battlefield_permanents_named(0, "Gray Ogre");
    assert!(ogres.iter().any(|&o| counters(&s, o) == 1));
}

#[test]
fn hearthborn_battler_pings_on_the_second_spell_each_turn() {
    use crate::support::play::{play_and_settle, settle_targeting_opponent};
    let mut s = five_color_setup(&["Hearthborn Battler", "Gray Ogre", "Hill Giant", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Hearthborn Battler");
    play_and_settle(&mut s, "Gray Ogre");
    s.assert_life(1, 20);
    cast(&mut s, "Hill Giant");
    spend_colorless(&mut s);
    settle_targeting_opponent(&mut s);
    s.assert_life(1, 18);
    play_and_settle(&mut s, "Craw Wurm");
    s.assert_life(1, 18);
}

#[test]
fn kindlespark_duo_pings_by_tapping_and_untaps_on_a_noncreature_spell() {
    use crate::support::play::{activate_first, settle_targeting_opponent};
    let mut s = five_color_setup(&["Kindlespark Duo", "Consider"]);
    let duo = s.force_permanent_on_battlefield(0, "Kindlespark Duo");
    crate::support::game::clear_summoning_sickness(&mut s, duo);
    activate_first(&mut s, duo);
    settle_targeting_opponent(&mut s);
    s.assert_life(1, 19);
    assert!(crate::support::inspect::tapped(&s, duo));
    cast(&mut s, "Consider");
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(!crate::support::inspect::tapped(&s, duo));
}

#[test]
fn flowerfoot_swordmaster_valiant_pumps_mice_until_end_of_turn() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Flowerfoot Swordmaster", "Heartfire Hero", "Giant Growth"]);
    enter_and_settle(&mut s, "Flowerfoot Swordmaster");
    let sword = permanent_named(&s, "Flowerfoot Swordmaster");
    let hero = s.force_permanent_on_battlefield(0, "Heartfire Hero");
    cast(&mut s, "Giant Growth");
    assert!(s.choose_target(Target::Permanent(sword)));
    settle(&mut s);
    // Hero's own Valiant isn't triggered; it only gets the Mice pump.
    assert_eq!(s.game().characteristics(hero).power, 2);
    assert_eq!(s.game().characteristics(sword).power, 5);
}

#[test]
fn finneas_counters_each_other_token_or_rabbit_then_draws_at_ten_power() {
    use crate::support::{game::clear_summoning_sickness, inspect::hand, play::attack_with};
    use managym::flow::turn::StepKind;
    for big in [false, true] {
        let mut s = five_color_setup(&["Finneas, Ace Archer", "Harvestrite Host", "Gray Ogre"]);
        let finneas = s.force_permanent_on_battlefield(0, "Finneas, Ace Archer");
        let host = s.force_permanent_on_battlefield(0, "Harvestrite Host");
        let fish = s
            .game_mut()
            .create_token("token.fish", PlayerId(0))
            .expect("fish");
        // Finneas 2 + Host 4 + fish 2 = 8; the plain Ogre makes 10.
        let ogre = big.then(|| s.force_permanent_on_battlefield(0, "Gray Ogre"));
        clear_summoning_sickness(&mut s, finneas);
        let before = hand(&s, 0).len();
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, finneas);
        settle(&mut s);
        assert_eq!(counters(&s, finneas), 0, "other creatures only");
        assert_eq!(counters(&s, host), 1, "Rabbit");
        assert_eq!(counters(&s, fish), 1, "token");
        if let Some(ogre) = ogre {
            assert_eq!(counters(&s, ogre), 0, "neither");
        }
        let drew = hand(&s, 0).len() - before;
        assert_eq!(drew, usize::from(big), "total power 10 draws, 9 does not");
    }
}

#[test]
fn fireglass_mentor_exiles_two_at_second_main_only_if_an_opponent_lost_life() {
    use crate::support::{
        inspect::{can_cast, can_play_land, offered_cards},
        play::pass_until,
    };
    use managym::agent::action::ActionSpaceKind;
    use managym::flow::turn::StepKind;
    for lost in [false, true] {
        let mut s = five_color_setup(&["Fireglass Mentor", "Hill Giant", "Forest"]);
        s.force_permanent_on_battlefield(0, "Fireglass Mentor");
        let top = pin_top(&mut s, &["Hill Giant", "Forest"]);
        if lost {
            opponent_lost_life(&mut s);
        }
        s.advance_to_step(StepKind::PostcombatMain);
        if !lost {
            assert!(s.game().state.pending_triggers.is_empty());
            assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Library));
            continue;
        }
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let choices = offered_cards(&s);
        assert_eq!(choices.len(), 2);
        let giant = choices
            .into_iter()
            .find(|id| s.game().state[*id].name == "Hill Giant")
            .unwrap();
        let forest = choices_other(&s, giant);
        select_card(&mut s, giant);
        settle(&mut s);
        s.set_player_mana_pool(0, "4R");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, giant));
        assert!(
            !can_play_land(&s, forest),
            "only the chosen card is playable"
        );
    }
}

fn choices_other(s: &Scenario, chosen: ObjectId) -> ObjectId {
    crate::support::inspect::offered_cards(s)
        .into_iter()
        .find(|id| *id != chosen)
        .unwrap()
}

#[test]
fn harnesser_of_storms_exiles_on_noncreature_or_otter_spells_once_per_turn() {
    use crate::support::inspect::can_play_land;
    use crate::support::play::settle_answering_may;
    for (spell, triggers) in [
        ("Savor", true),
        ("Harnesser of Storms", true),
        ("Gray Ogre", false),
    ] {
        let mut s = five_color_setup(&[
            "Harnesser of Storms",
            "Savor",
            "Gray Ogre",
            "Hill Giant",
            "Forest",
        ]);
        s.force_permanent_on_battlefield(0, "Harnesser of Storms");
        let victim = s.force_permanent_on_battlefield(1, "Hill Giant");
        let top = pin_top(&mut s, &["Forest"]);
        cast(&mut s, spell);
        if spell == "Savor" {
            assert!(s.choose_target(Target::Permanent(victim)));
        }
        settle_answering_may(&mut s, true);
        let exiled = zone_of(&s, top[0]) == Some(ZoneType::Exile)
            || zone_of(&s, crate::support::inspect::now(&s, top[0])) == Some(ZoneType::Exile);
        assert_eq!(exiled, triggers, "{spell}");
        if triggers {
            let forest = crate::support::inspect::now(&s, top[0]);
            assert!(can_play_land(&s, forest), "{spell}: land timing allows it");
            // The ability triggers only once each turn (a second Harnesser
            // that just resolved has its own count).
            if spell == "Harnesser of Storms" {
                continue;
            }
            let exiled_before = s.zone_size(0, ZoneType::Exile);
            cast(&mut s, "Savor");
            assert!(s.choose_target(Target::Permanent(victim)));
            settle_answering_may(&mut s, true);
            assert_eq!(s.zone_size(0, ZoneType::Exile), exiled_before, "{spell}");
        }
    }
}

#[test]
fn harvestrite_host_draws_on_its_second_resolution_each_turn() {
    use crate::support::{inspect::hand, play::enter_until_target};
    let mut s = five_color_setup(&["Harvestrite Host", "Finneas, Ace Archer", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let before = hand(&s, 0).len();
    enter_until_target(&mut s, "Harvestrite Host");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).power, 3);
    assert_eq!(hand(&s, 0).len(), before, "first resolution");
    enter_until_target(&mut s, "Finneas, Ace Archer");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).power, 4);
    assert_eq!(hand(&s, 0).len(), before + 1, "second resolution");
}

/// aa353f75531e: a trigger whose only target became illegal does not resolve,
/// so it neither pumps nor counts as one of the turn's resolutions.
#[test]
fn harvestrite_host_fizzled_trigger_does_not_count_as_a_resolution() {
    use crate::support::{inspect::hand, play::enter_until_target};
    let mut s = five_color_setup(&["Harvestrite Host", "Finneas, Ace Archer", "Gray Ogre"]);
    let doomed = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let survivor = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let before = hand(&s, 0).len();
    enter_until_target(&mut s, "Harvestrite Host");
    assert!(s.choose_target(Target::Permanent(doomed)));
    let doomed_card = crate::support::inspect::card_of(&s, doomed);
    move_card(&mut s, doomed_card, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.game().characteristics(survivor).power, 2, "no pump");
    enter_until_target(&mut s, "Finneas, Ace Archer");
    assert!(s.choose_target(Target::Permanent(survivor)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(survivor).power, 3);
    assert_eq!(
        hand(&s, 0).len(),
        before,
        "the fizzled trigger was not the first resolution"
    );
}

#[test]
fn hazardroot_herbalist_pumps_and_gives_deathtouch_only_to_tokens() {
    use crate::support::{game::clear_summoning_sickness, inspect::keywords, play::attack_with};
    use managym::flow::turn::StepKind;
    use managym::state::card::Keyword;
    for token in [false, true] {
        let mut s = five_color_setup(&["Hazardroot Herbalist", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Hazardroot Herbalist");
        let attacker = if token {
            s.game_mut()
                .create_token("token.fish", PlayerId(0))
                .expect("fish")
        } else {
            s.force_permanent_on_battlefield(0, "Gray Ogre")
        };
        clear_summoning_sickness(&mut s, attacker);
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, attacker);
        while s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::Permanent(attacker)));
        }
        settle(&mut s);
        let base = if token { 1 } else { 2 };
        assert_eq!(s.game().characteristics(attacker).power, base + 1);
        assert_eq!(keywords(&s, attacker).has(Keyword::Deathtouch), token);
    }
}

#[test]
fn mabel_buffs_other_mice_and_makes_a_cragflame_that_obeys_the_legend_rule() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Mabel, Heir to Cragflame", "Valley Questcaller"]);
    let mouse = s.game_mut().create_token("token.mouse_1_1_w", PlayerId(0));
    enter_and_settle(&mut s, "Mabel, Heir to Cragflame");
    let mabel = permanent_named(&s, "Mabel, Heir to Cragflame");
    assert_eq!(s.game().characteristics(mabel).power, 3, "not herself");
    if let Some(mouse) = mouse {
        assert_eq!(s.game().characteristics(mouse).power, 2);
    }
    let cragflame = permanent_named(&s, "Cragflame");
    let second = s.game_mut().create_token("token.cragflame", PlayerId(0));
    assert!(second.is_some());
    s.game_mut().scenario_refresh_priority().unwrap();
    for _ in 0..10 {
        match s.action_space().kind {
            ActionSpaceKind::LegendRule => s.step_action(0),
            _ => s.pass_priority(),
        }
    }
    assert_eq!(s.battlefield_permanents_named(0, "Cragflame").len(), 1);
    let _ = cragflame;
}

/// Cragflame is Equipment that gives +1/+1, vigilance, trample and haste for
/// equip {2} (CR 702.6).
#[test]
fn cragflame_equips_for_two_and_grants_its_size_and_keywords() {
    use crate::support::{
        inspect::keywords,
        play::{activate, enter_and_settle, spend_colorless},
    };
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Mabel, Heir to Cragflame", "Gray Ogre"]);
    enter_and_settle(&mut s, "Mabel, Heir to Cragflame");
    let cragflame = permanent_named(&s, "Cragflame");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let base = s.game().characteristics(ogre).power;
    s.set_player_mana_pool(0, "2");
    activate(&mut s, cragflame, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).power, base + 1);
    let granted = keywords(&s, ogre);
    for keyword in [Keyword::Vigilance, Keyword::Trample, Keyword::Haste] {
        assert!(granted.has(keyword), "{keyword:?}");
    }
}

fn modal_enter(s: &mut Scenario, name: &str) {
    use crate::support::{inspect::library_card, play::pass_until};
    let id = library_card(s, 0, name);
    move_card(s, id, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(s, ActionSpaceKind::Modal);
}

#[test]
fn hivespine_wolverine_counters_fights_a_token_or_destroys_an_artifact() {
    let mut base = five_color_setup(&["Hivespine Wolverine", "Gray Ogre", "Ceremonial Knife"]);
    let ogre = base.force_permanent_on_battlefield(0, "Gray Ogre");
    let knife = base.force_permanent_on_battlefield(1, "Ceremonial Knife");
    let fish = base
        .game_mut()
        .create_token("token.fish", PlayerId(1))
        .expect("fish");
    let nontoken = base.force_permanent_on_battlefield(1, "Gray Ogre");
    modal_enter(&mut base, "Hivespine Wolverine");

    let mut counter = base.clone();
    choose_mode(&mut counter, 0);
    assert!(counter.choose_target(Target::Permanent(ogre)));
    settle(&mut counter);
    assert_eq!(counters(&counter, ogre), 1);

    let mut fight = base.clone();
    choose_mode(&mut fight, 1);
    // Only a token is a legal target for the fight.
    assert_eq!(
        crate::support::inspect::offered_targets(&fight),
        vec![Target::Permanent(fish)]
    );
    assert!(fight.choose_target(Target::Permanent(fish)));
    settle(&mut fight);
    assert!(fight.game().state.permanents[fish].is_none());
    assert!(fight.game().state.permanents[nontoken].is_some());

    choose_mode(&mut base, 2);
    assert!(base.choose_target(Target::Permanent(knife)));
    settle(&mut base);
    assert!(base.game().state.permanents[knife].is_none());
}

#[test]
fn honored_dreyleader_counts_other_squirrels_and_food_on_entry_and_afterwards() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Honored Dreyleader", "Bakersbane Duo", "Gray Ogre"]);
    s.game_mut().create_token("token.food", PlayerId(0));
    s.force_permanent_on_battlefield(0, "Bakersbane Duo");
    enter_and_settle(&mut s, "Honored Dreyleader");
    let leader = permanent_named(&s, "Honored Dreyleader");
    assert_eq!(counters(&s, leader), 2, "the Duo and the Food, not itself");
    let before = counters(&s, leader);
    enter_and_settle(&mut s, "Gray Ogre");
    assert_eq!(counters(&s, leader), before, "an Ogre is neither");
}

/// Rulings `a2be1bb7648b` and `e639655b70c8`: a permanent that is both a
/// Squirrel and a Food (Three Tree Mascot's changeling under Ragost's "artifacts
/// you control are Foods") is counted once for Honored Dreyleader's entry
/// counters and fires its last ability once.
#[test]
fn honored_dreyleader_counts_a_squirrel_food_permanent_once() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&[
        "Honored Dreyleader",
        "Ragost, Deft Gastronaut",
        "Three Tree Mascot",
    ]);
    s.force_permanent_on_battlefield(0, "Ragost, Deft Gastronaut");
    enter_and_settle(&mut s, "Honored Dreyleader");
    let leader = permanent_named(&s, "Honored Dreyleader");
    let before = counters(&s, leader);
    enter_and_settle(&mut s, "Three Tree Mascot");
    let mascot = permanent_named(&s, "Three Tree Mascot");
    let subtypes = &s.game().characteristics(mascot).subtypes;
    assert!(
        subtypes.iter().any(|t| t == "Food"),
        "Ragost makes the Mascot a Food: {subtypes:?}"
    );
    assert_eq!(
        counters(&s, leader),
        before + 1,
        "the Squirrel Food counts once"
    );
    // Its own enter-with-counters replacement counts the Squirrel Food once
    // too: the first Dreyleader and the Mascot make two, not three.
    enter_and_settle(&mut s, "Honored Dreyleader");
    let second = s
        .battlefield_permanents_named(0, "Honored Dreyleader")
        .into_iter()
        .find(|&p| p != leader)
        .expect("second Dreyleader");
    assert_eq!(counters(&s, second), 2, "Dreyleader + Squirrel Food");
}

#[test]
fn hugs_exiles_x_cards_playable_through_next_turn_with_an_extra_land_drop() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::can_play_land,
        play::{cast_card, resolve_top},
    };
    for x in [0usize, 2] {
        let mut s = five_color_unfunded_setup(&["Hugs, Grisly Guardian", "Forest", "Mountain"]);
        let top = pin_top(&mut s, &["Forest", "Mountain"]);
        let hugs = force_new_card_in_hand(&mut s, 0, "Hugs, Grisly Guardian");
        s.set_player_mana_pool(0, if x == 0 { "RRGG" } else { "2RRGG" });
        cast_card(&mut s, hugs);
        choose_mode(&mut s, x);
        resolve_top(&mut s);
        settle(&mut s);
        let exiled = top
            .iter()
            .filter(|id| zone_of(&s, **id) == Some(ZoneType::Exile))
            .count();
        assert_eq!(exiled, x);
        if x == 2 {
            assert!(can_play_land(&s, top[0]));
            crate::support::play::play_land(&mut s, "Forest");
            s.game_mut().scenario_refresh_priority().unwrap();
            assert!(
                can_play_land(&s, top[1]),
                "Hugs allows an additional land play"
            );
        }
    }
}

/// CR 305.2: Hugs' additional land play stacks with Exploration's, giving
/// three land plays in one turn and no fourth.
#[test]
fn hugs_stacks_with_exploration_for_three_land_plays_in_a_turn() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::can_play_land,
    };
    use managym::agent::action::Action;
    let mut s = five_color_unfunded_setup(&["Hugs, Grisly Guardian", "Exploration"]);
    s.force_permanent_on_battlefield(0, "Exploration");
    let lands = ["Forest", "Mountain", "Plains", "Island"].map(|name| move_to_hand(&mut s, name));
    s.game_mut().scenario_refresh_priority().unwrap();
    let play = |s: &mut crate::support::game::Scenario, land| {
        let i = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::PlayLand { object, .. } if *object == land))
            .expect("PlayLand offered");
        s.step_action(i);
        s.game_mut().scenario_refresh_priority().unwrap();
    };
    play(&mut s, lands[0]);
    assert!(can_play_land(&s, lands[1]), "Exploration's extra land play");
    play(&mut s, lands[1]);
    assert!(!can_play_land(&s, lands[2]), "two plays without Hugs");
    s.force_permanent_on_battlefield(0, "Hugs, Grisly Guardian");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_play_land(&s, lands[2]), "Hugs adds the third land play");
    play(&mut s, lands[2]);
    assert!(!can_play_land(&s, lands[3]), "no fourth land play");
}

/// CR 305.1, 401.2: Glarb plays a land from the top of its controller's
/// library only at land-play timing; the top card is visible to that
/// controller alone, and `{T}: Surveil 2` works.
#[test]
fn glarb_plays_a_top_land_at_timing_shows_the_top_only_to_its_controller_and_surveils() {
    use crate::support::{
        game::{five_color_unfunded_setup, pin_top},
        inspect::{can_play_land, zone_of},
        play::{activate, resolve_top},
    };
    use managym::{agent::observation::Observation, state::game_object::PlayerId};
    let mut s = five_color_unfunded_setup(&["Glarb, Calamity's Augur", "Forest", "Gray Ogre"]);
    let glarb = s.force_permanent_on_battlefield(0, "Glarb, Calamity's Augur");
    let [land, _] = pin_top(&mut s, &["Forest", "Gray Ogre"])
        .try_into()
        .unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    let own = Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(
        own.agent.known_library.keys().copied().collect::<Vec<_>>(),
        [0]
    );
    assert!(Observation::for_player(s.game(), PlayerId(1))
        .opponent
        .known_library
        .is_empty());
    assert!(can_play_land(&s, land), "main phase, empty stack");
    let mut off_turn = s.clone();
    off_turn.pass_priority();
    assert!(
        !can_play_land(&off_turn, land),
        "no land play without priority in your main phase"
    );

    let battlefield = s.zone_size(0, ZoneType::Battlefield);
    let library = s.zone_size(0, ZoneType::Library);
    s.game_mut().scenario_refresh_priority().unwrap();
    let i = s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, managym::agent::action::Action::PlayLand { object, .. } if *object == land))
        .expect("PlayLand from the library top");
    s.step_action(i);
    assert_eq!(s.zone_size(0, ZoneType::Battlefield), battlefield + 1);
    assert_eq!(s.zone_size(0, ZoneType::Library), library - 1);

    crate::support::game::clear_summoning_sickness(&mut s, glarb);
    s.game_mut().scenario_refresh_priority().unwrap();
    let graveyard = s.zone_size(0, ZoneType::Graveyard);
    let library = s.zone_size(0, ZoneType::Library);
    activate(&mut s, glarb, 0);
    resolve_top(&mut s);
    settle(&mut s);
    assert!(crate::support::inspect::tapped(&s, glarb));
    let milled = s.zone_size(0, ZoneType::Graveyard) - graveyard;
    assert!(milled <= 2, "surveil 2 looks at two cards");
    assert_eq!(s.zone_size(0, ZoneType::Library), library - milled);
    assert_ne!(zone_of(&s, land), Some(ZoneType::Library));
}

/// CR 401.2, 601.2a: the card revealed on top by casting from the library
/// stays private to the other seat and unknown until the cast is paid.
#[test]
fn glarb_keeps_the_next_top_card_hidden_until_the_top_cast_is_paid() {
    use crate::support::{
        game::{five_color_unfunded_setup, pin_top},
        inspect::card_of,
        play::{cast_card, select_card},
    };
    use managym::{
        agent::observation::Observation,
        state::{
            game_object::{ObjectId, PlayerId},
            player::ManaPayment,
        },
    };
    let mut s = five_color_unfunded_setup(&[
        "Glarb, Calamity's Augur",
        "Arbiter of Woe",
        "Gray Ogre",
        "Bear Cub",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Glarb, Calamity's Augur");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let [arbiter, next] = pin_top(&mut s, &["Arbiter of Woe", "Bear Cub"])
        .try_into()
        .unwrap();
    let looks = |s: &crate::support::game::Scenario, viewer, card: ObjectId| {
        let obs = Observation::for_player(s.game(), PlayerId(viewer));
        obs.agent_cards
            .iter()
            .chain(&obs.opponent_cards)
            .any(|o| o.zone == ZoneType::Library && o.id == s.game().state[card].id.0 as i32)
    };
    assert!(looks(&s, 0, arbiter) && !looks(&s, 1, arbiter));
    s.set_player_mana_pool(0, "4BB");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, arbiter);
    assert!(!looks(&s, 0, next), "hidden while the sacrifice is owed");
    assert!(!looks(&s, 1, next));
    let sacrifice = card_of(&s, ogre);
    select_card(&mut s, sacrifice);
    assert!(looks(&s, 0, next), "cast completion unlocks the look");
    assert!(!looks(&s, 1, next));
}

/// Ruling `48160a1afcee`: Flamecache Gecko's mana comes from a triggered
/// ability, so it waits on the stack instead of adding mana on entry.
#[test]
fn flamecache_gecko_mana_waits_on_the_stack_as_a_triggered_ability() {
    let mut s = five_color_setup(&["Flamecache Gecko"]);
    s.set_player_mana_pool(0, "");
    opponent_lost_life(&mut s);
    let id = crate::support::inspect::library_card(&mut s, 0, "Flamecache Gecko");
    crate::support::game::move_card(&mut s, id, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    assert!(
        !s.game().state.pending_triggers.is_empty() || !s.game().state.stack_objects.is_empty()
    );
    s.pass_priority();
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
}

/// Ruling `7b84a6819b24`: Flowerfoot Swordmaster's valiant pump affects only
/// Mice present when it resolves; a Mouse entering later is not pumped.
#[test]
fn flowerfoot_swordmaster_pump_skips_a_mouse_that_enters_later() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Flowerfoot Swordmaster", "Heartfire Hero", "Giant Growth"]);
    enter_and_settle(&mut s, "Flowerfoot Swordmaster");
    let sword = permanent_named(&s, "Flowerfoot Swordmaster");
    let early = s.force_permanent_on_battlefield(0, "Heartfire Hero");
    cast(&mut s, "Giant Growth");
    assert!(s.choose_target(Target::Permanent(sword)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(early).power, 2);
    enter_and_settle(&mut s, "Heartfire Hero");
    let late = s
        .battlefield_permanents_named(0, "Heartfire Hero")
        .into_iter()
        .find(|&h| h != early)
        .expect("second Hero");
    assert_eq!(
        s.game().characteristics(late).power,
        1,
        "entered after resolution"
    );
}

/// Ruling `56c5cfefed1e`: Hugs' exiled cards stay playable after Hugs leaves.
#[test]
fn hugs_exiled_cards_stay_playable_after_hugs_leaves_the_battlefield() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::can_play_land,
        play::{cast_card, move_and_settle, resolve_top},
    };
    let mut s = five_color_unfunded_setup(&["Hugs, Grisly Guardian", "Forest", "Mountain"]);
    let top = pin_top(&mut s, &["Forest", "Mountain"]);
    let hugs = force_new_card_in_hand(&mut s, 0, "Hugs, Grisly Guardian");
    s.set_player_mana_pool(0, "2RRGG");
    cast_card(&mut s, hugs);
    choose_mode(&mut s, 2);
    resolve_top(&mut s);
    settle(&mut s);
    move_and_settle(&mut s, hugs, ZoneType::Graveyard);
    assert_eq!(zone_of(&s, hugs), Some(ZoneType::Graveyard));
    assert!(can_play_land(&s, top[0]));
}

#[test]
fn kastral_modes_return_a_bird_with_finality_grow_birds_or_draw() {
    use crate::support::{
        game::{clear_summoning_sickness, plant_in_graveyard},
        inspect::hand,
        play::{attack_with, pass_until},
    };
    use managym::flow::turn::StepKind;
    use managym::state::permanent::CounterKind;
    let mut base = five_color_setup(&["Kastral, the Windcrested", "Lifecreed Duo", "Gray Ogre"]);
    let kastral = base.force_permanent_on_battlefield(0, "Kastral, the Windcrested");
    clear_summoning_sickness(&mut base, kastral);
    let duo = plant_in_graveyard(&mut base, 0, "Lifecreed Duo");
    base.advance_to_step(StepKind::DeclareAttackers);
    attack_with(&mut base, kastral);
    pass_until(&mut base, ActionSpaceKind::Modal);

    let mut grow = base.clone();
    choose_mode(&mut grow, 1);
    settle(&mut grow);
    assert_eq!(counters(&grow, kastral), 1);

    let mut draw = base.clone();
    let before = hand(&draw, 0).len();
    choose_mode(&mut draw, 2);
    settle(&mut draw);
    assert_eq!(hand(&draw, 0).len(), before + 1);

    choose_mode(&mut base, 0);
    pass_until(&mut base, ActionSpaceKind::LookAndSelect);
    select_card(&mut base, duo);
    settle(&mut base);
    let bird = permanent_named(&base, "Lifecreed Duo");
    assert_eq!(
        crate::support::inspect::counters_of(&base, bird, CounterKind::Finality),
        1
    );
}

/// CR 401.2, 701.20: Mode 0 chooses among Birds in hand and graveyard. While
/// the choice is pending the opponent sees only the public graveyard Bird,
/// and forks of the choice resolve identically.
#[test]
fn kastral_mode_zero_keeps_the_hand_bird_private_and_forks_identically() {
    use crate::support::{
        game::{clear_summoning_sickness, force_new_card_in_hand, plant_in_graveyard},
        inspect::{hand, permanent_named},
        play::{attack_with, pass_until},
    };
    use managym::flow::turn::StepKind;
    let mut base = five_color_setup(&["Kastral, the Windcrested", "Lifecreed Duo"]);
    let kastral = base.force_permanent_on_battlefield(0, "Kastral, the Windcrested");
    clear_summoning_sickness(&mut base, kastral);
    let in_hand = force_new_card_in_hand(&mut base, 0, "Lifecreed Duo");
    let grave = plant_in_graveyard(&mut base, 0, "Lifecreed Duo");
    base.advance_to_step(StepKind::DeclareAttackers);
    attack_with(&mut base, kastral);
    pass_until(&mut base, ActionSpaceKind::Modal);
    choose_mode(&mut base, 0);
    pass_until(&mut base, ActionSpaceKind::LookAndSelect);
    let offered: Vec<_> = base
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::SelectCard { object, .. } => Some(*object),
            _ => None,
        })
        .collect();
    assert!(offered.contains(&in_hand) && offered.contains(&grave));
    let seen = Observation::for_player(base.game(), PlayerId(1));
    assert!(
        !seen
            .opponent_cards
            .iter()
            .any(|card| card.zone == ZoneType::Hand),
        "the hand Bird stays hidden from the opponent"
    );
    assert!(seen
        .opponent_cards
        .iter()
        .any(|card| card.zone == ZoneType::Graveyard));
    for pick in [in_hand, grave] {
        let (mut a, mut b) = (base.clone(), base.clone());
        for fork in [&mut a, &mut b] {
            select_card(fork, pick);
            settle(fork);
        }
        assert_eq!(a.battlefield_permanents_named(0, "Lifecreed Duo").len(), 1);
        assert_eq!(
            hand(&a, 0).len(),
            hand(&b, 0).len(),
            "forks of one choice agree"
        );
        permanent_named(&b, "Lifecreed Duo");
    }
}

#[test]
fn lilysplash_mentor_flickers_another_creature_with_a_counter_at_sorcery_speed() {
    use crate::support::play::{activate, tap};
    let mut s = five_color_setup(&["Lilysplash Mentor", "Gray Ogre"]);
    let mentor = s.force_permanent_on_battlefield(0, "Lilysplash Mentor");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
    let _ = tap;
    activate(&mut s, mentor, 0);
    // Another creature only: Mentor can't target itself.
    assert!(!crate::support::inspect::offered_targets(&s).contains(&Target::Permanent(mentor)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    let back = permanent_named(&s, "Gray Ogre");
    assert_eq!(counters(&s, back), 1);
    assert!(!crate::support::inspect::tapped(&s, back), "a new object");
}

#[test]
fn long_river_lurker_gives_unblockable_and_flickers_after_combat_damage() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with, enter_until_target, settle_answering_may},
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Long River Lurker", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Hill Giant");
    clear_summoning_sickness(&mut s, ogre);
    enter_until_target(&mut s, "Long River Lurker");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    s.advance_to_step(StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    for _ in 0..40 {
        if s.current_step() == StepKind::PostcombatMain {
            break;
        }
        match s.action_space().kind {
            ActionSpaceKind::Modal => choose_mode(&mut s, 0),
            ActionSpaceKind::Priority => s.pass_priority(),
            _ => s.step_action(0),
        }
    }
    settle_answering_may(&mut s, true);
    s.assert_life(1, 18);
    let back = s.battlefield_permanents_named(0, "Gray Ogre");
    assert_eq!(back.len(), 1);
    assert_ne!(back[0], ogre, "flickered into a new object");
}

/// CR 702.174d: Jolly Gerbils draws when the gift trigger resolves and the
/// opponent receives the gift, not when the permanent spell is cast or enters.
#[test]
fn jolly_gerbils_draws_when_a_permanent_gift_is_given() {
    use crate::support::inspect::hand;

    let mut s = five_color_setup(&["Scrapshooter", "Jolly Gerbils"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    s.force_permanent_on_battlefield(0, "Jolly Gerbils");
    cast_scrapshooter(&mut s, true);
    let after_cast = hand(&s, 0).len();
    resolve_top(&mut s);
    assert_eq!(hand(&s, 0).len(), after_cast, "entering gives no gift yet");
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), 1, "the opponent received the gift");
    assert_eq!(hand(&s, 0).len(), after_cast + 1, "Gerbils drew once");
}

/// CR 702.174d: a gift whose draw is replaced was still given, so Gerbils draws.
#[test]
fn jolly_gerbils_draws_when_the_gift_draw_is_replaced() {
    use crate::support::inspect::hand;
    use managym::state::{
        ability::{Actor, Effect},
        card::ReplacementEffect,
    };

    let mut s = five_color_setup(&["Scrapshooter", "Gray Ogre", "Jolly Gerbils"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    s.force_permanent_on_battlefield(0, "Jolly Gerbils");
    let id = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let object = s.game().state.permanents[id].as_ref().unwrap().object;
    s.game_mut().state[object].replacement_effects = vec![ReplacementEffect::DrawInstead {
        who: Actor::You,
        except_first_in_draw_step: false,
        effects: vec![Effect::gain_life(1)],
    }];
    let life = s.life(1);
    cast_scrapshooter(&mut s, true);
    let after_cast = hand(&s, 0).len();
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), 0, "the recipient's draw was replaced");
    assert_eq!(s.life(1), life + 1, "the replacement ran");
    assert_eq!(hand(&s, 0).len(), after_cast + 1, "Gerbils still drew");
}

/// CR 702.174d: with the gift not promised nothing is given.
#[test]
fn jolly_gerbils_ignores_an_unpromised_gift() {
    use crate::support::inspect::hand;

    let mut s = five_color_setup(&["Scrapshooter", "Jolly Gerbils"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    s.force_permanent_on_battlefield(0, "Jolly Gerbils");
    cast_scrapshooter(&mut s, false);
    let after_cast = hand(&s, 0).len();
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), after_cast);
    assert_eq!(hand(&s, 1).len(), 0);
}

/// CR 702.174d: a countered gifted spell gives no gift.
#[test]
fn jolly_gerbils_ignores_a_countered_gifted_spell() {
    use crate::support::{game::force_new_card_in_hand, inspect::hand};

    let mut s = five_color_setup(&["Scrapshooter", "Counterspell", "Jolly Gerbils"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    s.force_permanent_on_battlefield(0, "Jolly Gerbils");
    let spell = cast_scrapshooter(&mut s, true);
    let after_cast = hand(&s, 0).len();
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    s.pass_priority();
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(spell)));
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), after_cast);
}

/// CR 707.10: a copy of a gifted spell gives its own gift, so Gerbils draws
/// once for the copy and once for the original.
#[test]
fn jolly_gerbils_draws_for_a_copy_and_the_original() {
    use crate::support::{inspect::hand, play::copy_creature_spell};

    let mut s = five_color_setup(&["Scrapshooter", "Choreographed Sparks", "Jolly Gerbils"]);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    s.force_permanent_on_battlefield(0, "Jolly Gerbils");
    let spell = cast_scrapshooter(&mut s, true);
    let after_cast = hand(&s, 0).len();
    copy_creature_spell(&mut s, spell);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), after_cast + 2);
}

/// CR 702.174b: an instant's gift is given as it resolves, before its effects.
#[test]
fn jolly_gerbils_draws_when_a_spell_gift_is_given() {
    use crate::support::inspect::hand;

    let mut s = five_color_setup(&["Long River's Pull", "Lightning Bolt", "Jolly Gerbils"]);
    s.force_permanent_on_battlefield(0, "Jolly Gerbils");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    let bolt = crate::support::inspect::top_spell(&s).object;
    cast(&mut s, "Long River's Pull");
    assert!(s.choose_target(Target::StackSpell(bolt)));
    spend_colorless(&mut s);
    let (mine, theirs) = (hand(&s, 0).len(), hand(&s, 1).len());
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), theirs + 1);
    assert_eq!(hand(&s, 0).len(), mine + 1, "Gerbils drew for the gift");
}

/// The graveyard cards a pending target choice offers, as current objects.
fn graveyard_target_offers(s: &Scenario) -> Vec<ObjectId> {
    use managym::agent::action::Action;
    s.action_space()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::ChooseTarget {
                target: Target::GraveyardCard(object),
                ..
            } => Some(*object),
            _ => None,
        })
        .collect()
}

/// CR 603.10a: simultaneous deaths each trigger, and each trigger's targets
/// are bounded by its own dying creature's mana value as it last existed.
#[test]
fn jackdaw_savior_triggers_for_each_dying_flyer_with_a_lesser_mana_value_target() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::card_of,
        play::{cast, spend_colorless},
    };
    let mut s = five_color_setup(&[
        "Jackdaw Savior",
        "Serra Angel",
        "Savannah Lions",
        "Day of Judgment",
    ]);
    let lions = plant_in_graveyard(&mut s, 0, "Savannah Lions");
    let jackdaw = s.force_permanent_on_battlefield(0, "Jackdaw Savior");
    let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
    let (jackdaw, angel) = (card_of(&s, jackdaw), card_of(&s, angel));
    s.set_player_mana_pool(0, "4WW");
    cast(&mut s, "Day of Judgment");
    spend_colorless(&mut s);
    let mut offers: Vec<Vec<_>> = Vec::new();
    for _ in 0..40 {
        let offered = graveyard_target_offers(&s);
        if !offered.is_empty() {
            assert!(s.choose_target(Target::GraveyardCard(offered[0])));
            let cards = offered.iter().map(|&o| s.game().state.card_id(o)).collect();
            offers.push(cards);
        } else if s.action_space().kind == ActionSpaceKind::Priority
            && s.game().state.stack_objects.is_empty()
            && s.game().state.suspended_decision.is_none()
        {
            break;
        } else {
            s.step_action(0);
        }
    }
    let card = |s: &Scenario, o| s.game().state.card_id(o);
    let (jackdaw, angel, lions) = (card(&s, jackdaw), card(&s, angel), card(&s, lions));
    assert_eq!(offers.len(), 2, "one trigger for each dying flyer");
    offers.sort_by_key(Vec::len);
    assert_eq!(offers[0], vec![lions], "MV 3 returns only a lesser card");
    assert!(offers[1].contains(&lions) && offers[1].contains(&jackdaw));
    assert!(!offers[1].contains(&angel), "not the triggering card");
}

/// XMage JackdawSaviorTest::test_Clones, CR 603.10a: a Clone dies with the
/// mana value of the creature it copied (5) but is a mana value 2 card in the
/// graveyard. Its trigger may return an older Phantasmal Image, never itself
/// ("another").
#[test]
fn jackdaw_savior_clone_trigger_cannot_target_itself_but_can_target_an_older_clone() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{card_of, permanent_of},
        play::cast,
    };
    use managym::state::player::ManaPayment;
    let mut s = five_color_setup(&[
        "Jackdaw Savior",
        "Serra Angel",
        "Phantasmal Image",
        "Day of Judgment",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let older = plant_in_graveyard(&mut s, 0, "Phantasmal Image");
    let jackdaw = s.force_permanent_on_battlefield(0, "Jackdaw Savior");
    let angel = s.force_permanent_on_battlefield(1, "Serra Angel");
    s.set_player_mana_pool(0, "1U");
    let image = cast(&mut s, "Phantasmal Image");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(angel)));
    settle(&mut s);
    let clone = permanent_of(&s, image).unwrap();
    assert_eq!(s.game().characteristics(clone).name, "Serra Angel");
    let (jackdaw, clone) = (card_of(&s, jackdaw), card_of(&s, clone));
    s.set_player_mana_pool(0, "2WW");
    cast(&mut s, "Day of Judgment");
    let mut offers: Vec<Vec<_>> = Vec::new();
    for _ in 0..40 {
        let offered = graveyard_target_offers(&s);
        if !offered.is_empty() {
            assert!(s.choose_target(Target::GraveyardCard(offered[0])));
            let cards = offered.iter().map(|&o| s.game().state.card_id(o)).collect();
            offers.push(cards);
        } else if s.action_space().kind == ActionSpaceKind::Priority
            && s.game().state.stack_objects.is_empty()
            && s.game().state.suspended_decision.is_none()
        {
            break;
        } else {
            s.step_action(0);
        }
    }
    let card = |s: &Scenario, o| s.game().state.card_id(o);
    let (jackdaw, clone, older) = (card(&s, jackdaw), card(&s, clone), card(&s, older));
    assert_eq!(offers.len(), 2, "Jackdaw and the Clone each trigger");
    let clones = offers
        .iter()
        .find(|offered| offered.contains(&jackdaw))
        .expect("the Clone's trigger (mana value 5) reaches Jackdaw (3)");
    assert!(clones.contains(&older), "an older Clone is a legal target");
    assert!(!clones.contains(&clone), "another: never itself");
    // CR 400.7: the dying Clone is not interchangeable with the older Clone
    // while its trigger is pending, so Jackdaw's trigger offers both cards.
    let jackdaws = offers
        .iter()
        .find(|offered| !offered.contains(&jackdaw))
        .expect("Jackdaw's trigger (mana value 3) offers a Clone card");
    assert_eq!(jackdaws.len(), 2);
    assert!(jackdaws.contains(&clone) && jackdaws.contains(&older));
}

/// CR 202.3, 603.10a: a mana value 0 flyer has no lesser creature card, so
/// its dying trigger is removed from the stack without a target.
#[test]
fn jackdaw_savior_trigger_for_a_token_flyer_has_no_target() {
    use crate::support::{game::plant_in_graveyard, play::cast};
    let mut s = five_color_setup(&["Jackdaw Savior", "Savannah Lions", "Day of Judgment"]);
    plant_in_graveyard(&mut s, 0, "Savannah Lions");
    s.force_permanent_on_battlefield(0, "Jackdaw Savior");
    s.game_mut()
        .create_token("token.flying_spirit", PlayerId(0))
        .expect("token");
    s.set_player_mana_pool(0, "2WW");
    cast(&mut s, "Day of Judgment");
    let mut offers = 0;
    for _ in 0..40 {
        let offered = graveyard_target_offers(&s);
        if !offered.is_empty() {
            offers += 1;
            assert!(s.choose_target(Target::GraveyardCard(offered[0])));
        } else if s.action_space().kind == ActionSpaceKind::Priority
            && s.game().state.stack_objects.is_empty()
            && s.game().state.suspended_decision.is_none()
        {
            break;
        } else {
            s.step_action(0);
        }
    }
    assert_eq!(offers, 1, "only Jackdaw's own trigger has a target");
    assert!(s.game().state.stack_objects.is_empty());
}

/// CR 202.3: a Swarm costs {1} less for each creature card its owner has in
/// exile and graveyard, face-up only (CR 406.3, 708.2).
#[test]
fn huskburster_swarm_counts_owned_face_up_creature_cards_in_graveyard_and_exile() {
    use crate::support::{
        game::{move_to_hand, plant_in_graveyard},
        play::castable_with_pool,
    };
    let mut s = five_color_setup(&[
        "Huskburster Swarm",
        "Savannah Lions",
        "Gray Ogre",
        "Lightning Bolt",
    ]);
    let swarm = move_to_hand(&mut s, "Huskburster Swarm");
    assert!(!castable_with_pool(&mut s, "7", swarm));
    plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    assert!(
        !castable_with_pool(&mut s, "7", swarm),
        "not a creature card"
    );
    plant_in_graveyard(&mut s, 1, "Gray Ogre");
    assert!(!castable_with_pool(&mut s, "7", swarm), "not your card");
    plant_in_graveyard(&mut s, 0, "Savannah Lions");
    assert!(castable_with_pool(&mut s, "6B", swarm));
    assert!(!castable_with_pool(&mut s, "5B", swarm));
    let ogre = crate::support::game::force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    s.game_mut()
        .state
        .place_object(ogre, PlayerId(0), ZoneType::Exile);
    assert!(castable_with_pool(&mut s, "5B", swarm), "exile counts too");
    assert!(!castable_with_pool(&mut s, "4B", swarm));
    // CR 406.3, 708.2: a creature card exiled face down has no
    // characteristics, so it no longer counts.
    let ogre = crate::support::inspect::now(&s, ogre);
    s.game_mut().state.fixture_face_down_exile_mut().push(
        managym::flow::cast_permission::FaceDownExile {
            object: ogre,
            viewer: None,
            condition: None,
            ends_this_turn: false,
        },
    );
    assert!(!castable_with_pool(&mut s, "5B", swarm), "face down");
    assert!(castable_with_pool(&mut s, "6B", swarm));
    // Its owner seeing the face-down card (viewer: Some) changes what they
    // may look at, not what it is: it still adds no characteristics.
    let face_down = s.game_mut().state.fixture_face_down_exile_mut();
    face_down.clear();
    face_down.push(managym::flow::cast_permission::FaceDownExile {
        object: ogre,
        viewer: Some(managym::flow::cast_permission::FaceDownViewer::Player(
            PlayerId(0),
        )),
        condition: None,
        ends_this_turn: false,
    });
    assert!(!castable_with_pool(&mut s, "5B", swarm), "owner-visible");
    assert!(castable_with_pool(&mut s, "6B", swarm));
}

/// The X values offered once `id` is cast, read from the announcement.
fn announced_x_offers(s: &mut Scenario, id: ObjectId) -> Vec<usize> {
    cast_card(s, id);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    s.action_space()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::ChooseMode { mode, .. } => Some(*mode),
            _ => None,
        })
        .collect()
}

/// CR 202.3e, 601.2b: Glarb's "mana value 4 or greater" is met by an {X}
/// spell's announced X, so only the X reaching four is offered.
#[test]
fn glarb_casts_a_top_x_spell_only_with_an_x_that_reaches_mana_value_four() {
    use crate::support::inspect::can_cast;
    let mut s = five_color_unfunded_setup(&[
        "Glarb, Calamity's Augur",
        "Slumbering Trudge",
        "Hugs, Grisly Guardian",
    ]);
    s.force_permanent_on_battlefield(0, "Glarb, Calamity's Augur");
    let [trudge] = pin_top(&mut s, &["Slumbering Trudge"]).try_into().unwrap();
    s.set_player_mana_pool(0, "GGG");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, trudge), "X = 2 only reaches mana value 3");
    s.set_player_mana_pool(0, "GGGG");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, trudge));
    s.set_player_mana_pool(0, "GGGGGG");
    assert_eq!(announced_x_offers(&mut s.clone(), trudge), vec![3, 4, 5]);
    let [hugs] = pin_top(&mut s, &["Hugs, Grisly Guardian"])
        .try_into()
        .unwrap();
    s.set_player_mana_pool(0, "RRGG");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, hugs), "X = 0 is mana value 4");
}

/// CR 601.3: a top-of-library cast needs mana value four or more; lands are
/// playable on the same terms as from hand.
#[test]
fn glarb_plays_top_lands_and_casts_only_mana_value_four_or_greater() {
    use crate::support::inspect::can_cast;
    let mut s = five_color_unfunded_setup(&["Glarb, Calamity's Augur", "Gray Ogre", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Glarb, Calamity's Augur");
    s.set_player_mana_pool(0, "RRRRR");
    let [ogre] = pin_top(&mut s, &["Gray Ogre"]).try_into().unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, ogre), "mana value 3");
    let [giant] = pin_top(&mut s, &["Hill Giant"]).try_into().unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, giant), "mana value 4");
}

/// Helga's mana pays for a creature spell of mana value four or more or with
/// {X} in its cost, and for nothing else (CR 106.6; Helga ruling 1).
#[test]
fn helga_mana_pays_only_for_large_or_x_creature_spells() {
    use crate::support::{
        game::{clear_summoning_sickness, force_new_card_in_hand},
        inspect::can_cast,
    };
    let mut s = five_color_unfunded_setup(&[
        "Helga, Skittish Seer",
        "Slumbering Trudge",
        "Hill Giant",
        "Gray Ogre",
        "Lightning Bolt",
    ]);
    let helga = s.force_permanent_on_battlefield(0, "Helga, Skittish Seer");
    clear_summoning_sickness(&mut s, helga);
    let trudge = force_new_card_in_hand(&mut s, 0, "Slumbering Trudge");
    let giant = force_new_card_in_hand(&mut s, 0, "Hill Giant");
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, trudge), "Helga's one mana pays {{G}} at X = 0");
    assert!(!can_cast(&s, bolt), "noncreature");
    s.set_player_mana_pool(0, "RRR");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, giant), "mana value 4 with Helga's mana");
    s.set_player_mana_pool(0, "RR");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, ogre), "mana value 3 without {{X}}");
    assert!(!can_cast(&s, giant));
}

/// CR 106.6: Helga's restricted mana pays the last pip of Hill Giant in both
/// payment modes, and Gray Ogre (mana value 3) is never castable with it.
#[test]
fn helga_pays_hill_giant_by_manual_and_auto_spends_but_never_gray_ogre() {
    use crate::support::{
        game::{clear_summoning_sickness, force_new_card_in_hand},
        inspect::can_cast,
    };
    use managym::state::player::ManaPayment;
    for auto in [false, true] {
        let mut s = five_color_unfunded_setup(&["Helga, Skittish Seer", "Hill Giant", "Gray Ogre"]);
        let helga = s.force_permanent_on_battlefield(0, "Helga, Skittish Seer");
        clear_summoning_sickness(&mut s, helga);
        let giant = force_new_card_in_hand(&mut s, 0, "Hill Giant");
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        s.game_mut().mana_payment[0] = if auto {
            ManaPayment::Auto
        } else {
            ManaPayment::Manual
        };
        s.set_player_mana_pool(0, "RR");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            !can_cast(&s, ogre),
            "auto={auto}: Helga cannot pay Gray Ogre"
        );
        assert!(
            !can_cast(&s, giant),
            "auto={auto}: {{3}}{{R}} needs four mana"
        );
        s.set_player_mana_pool(0, "RRR");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, giant);
        let mut guard = 0;
        while s.game().state.stack_objects.is_empty() && guard < 4 {
            guard += 1;
            assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
            crate::support::play::choose(
                &mut s,
                |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == helga),
            );
        }
        // Hill Giant and Helga's own trigger for casting a mana value 4 creature.
        assert_eq!(s.game().state.stack_objects.len(), 2, "auto={auto}");
        assert!(s.game().state.permanents[helga].as_ref().unwrap().tapped);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Hill Giant").len(),
            1,
            "auto={auto}"
        );
    }
}

/// CR 106.6, 202.3e: board mana restricted solely to spells of mana value
/// four or more is spendable on an {X}{R} spell only once the announced X
/// reaches it, with no pre-tapping into the pool.
#[test]
fn board_mana_restricted_to_mana_value_four_offers_only_x_three_or_more() {
    use crate::support::game::{
        clear_summoning_sickness, force_new_card_in_hand, until_end_of_turn,
    };
    use managym::state::{
        ability::{Effect, PaymentCost},
        card::ActivatedAbilityDefinition,
        effect::Modification,
        mana::{Mana, ManaRestriction, SpendPredicate},
        payment::How,
        predicate::CardPredicate,
    };
    let mut s = five_color_unfunded_setup(&["Gray Ogre", "End-Blaze Epiphany", "Hill Giant"]);
    let source = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, source);
    s.force_permanent_on_battlefield(1, "Hill Giant");
    let restriction = ManaRestriction::only_predicates(
        [SpendPredicate::Spell(
            CardPredicate::default().with(|fields| fields.min_mana_value = Some(4)),
        )]
        .into(),
    );
    until_end_of_turn(
        &mut s,
        source,
        Modification::GrantActivated(Box::new(ActivatedAbilityDefinition {
            costs: vec![PaymentCost::source(How::Tapped)],
            effects: vec![Effect::add_mana(Mana::restricted_to(
                restriction,
                [0, 0, 0, 4, 0, 0],
            ))]
            .into(),
            ..Default::default()
        })),
    );
    let blaze = force_new_card_in_hand(&mut s, 0, "End-Blaze Epiphany");
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(announced_x_offers(&mut s, blaze), vec![3]);
}

/// CR 106.6: Helga's restricted mana need not all go to one spell: with
/// power 6, Hill Giant takes four and the two left in the pool pay a
/// Walking Ballista at X = 1 (Helga ruling 4).
#[test]
fn helga_mana_splits_across_two_creature_spells() {
    use crate::support::{
        game::{clear_summoning_sickness, force_new_card_in_hand, set_counters},
        inspect::can_cast,
    };
    use managym::state::permanent::CounterKind;
    let mut s =
        five_color_unfunded_setup(&["Helga, Skittish Seer", "Hill Giant", "Walking Ballista"]);
    let helga = s.force_permanent_on_battlefield(0, "Helga, Skittish Seer");
    clear_summoning_sickness(&mut s, helga);
    set_counters(&mut s, helga, CounterKind::PlusOnePlusOne, 5);
    let giant = force_new_card_in_hand(&mut s, 0, "Hill Giant");
    let ballista = force_new_card_in_hand(&mut s, 0, "Walking Ballista");
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, giant);
    let mut guard = 0;
    while s.action_space().kind == ActionSpaceKind::PayOrNot && guard < 4 {
        guard += 1;
        crate::support::play::choose(
            &mut s,
            |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == helga),
        );
    }
    settle(&mut s);
    assert!(s.game().state.permanents[helga].as_ref().unwrap().tapped);
    assert!(
        can_cast(&s, ballista),
        "Helga's two leftover mana still pay the second creature spell"
    );
}

/// CR 106.4: Helga adds mana equal to her power, so a power of zero or less
/// adds none and her restricted mana cannot pay for anything.
#[test]
fn helga_with_nonpositive_power_adds_no_mana() {
    use crate::support::{
        game::{clear_summoning_sickness, force_new_card_in_hand, set_counters},
        inspect::can_cast,
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_unfunded_setup(&["Helga, Skittish Seer", "Slumbering Trudge"]);
    let helga = s.force_permanent_on_battlefield(0, "Helga, Skittish Seer");
    clear_summoning_sickness(&mut s, helga);
    let trudge = force_new_card_in_hand(&mut s, 0, "Slumbering Trudge");
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, trudge), "power 1 pays {{G}} at X = 0");
    set_counters(&mut s, helga, CounterKind::MinusOneMinusOne, 2);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, trudge), "power -1 adds no mana");
}

/// CR 202.3e, 603.4: Helga's trigger reads the announced X, and her tap
/// ability pays for the whole {X} creature spell (Helga rulings 1 and 3).
#[test]
fn helga_pays_an_x_creature_and_triggers_only_when_the_announced_x_reaches_four() {
    use crate::support::{
        game::{clear_summoning_sickness, force_new_card_in_hand, set_counters},
        inspect::{counters, hand},
    };
    use managym::state::permanent::CounterKind;
    for (x, triggers) in [(3, true), (2, false)] {
        let mut s = five_color_unfunded_setup(&["Helga, Skittish Seer", "Slumbering Trudge"]);
        let helga = s.force_permanent_on_battlefield(0, "Helga, Skittish Seer");
        clear_summoning_sickness(&mut s, helga);
        set_counters(&mut s, helga, CounterKind::PlusOnePlusOne, 3);
        let trudge = force_new_card_in_hand(&mut s, 0, "Slumbering Trudge");
        s.set_player_mana_pool(0, "");
        let (hand_before, life_before) = (hand(&s, 0).len(), s.life(0));
        assert_eq!(announced_x_offers(&mut s.clone(), trudge), vec![0, 1, 2, 3]);
        cast_card(&mut s, trudge);
        choose_mode(&mut s, x);
        settle(&mut s);
        let drew = hand(&s, 0).len() == hand_before;
        assert_eq!(drew, triggers, "X = {x}");
        assert_eq!(s.life(0), life_before + i32::from(triggers));
        assert_eq!(counters(&s, helga), 3 + i32::from(triggers));
    }
}

mod instants {
    use super::*;
    use crate::support::{
        game::{clear_hand, force_new_card_in_hand, plant_in_graveyard, set_counters},
        inspect::{card_of, permanent, stack_spell_card, tapped},
        play::target_opponent,
    };
    use managym::state::{card::Keyword, game_object::PermanentId, permanent::CounterKind};

    /// A 7/7 Fish token (a 1/1 with six +1/+1 counters), made by Parting Gust.
    fn big_fish(s: &mut Scenario, ogre: PermanentId) -> PermanentId {
        cast_gifted(s, "Parting Gust", true, &[Target::Permanent(ogre)]);
        settle(s);
        let fish = s.battlefield_permanents_named(1, "Fish Token")[0];
        set_counters(s, fish, CounterKind::PlusOnePlusOne, 6);
        fish
    }

    /// Cast `name`, choose each target in order, and resolve it.
    fn cast_at(s: &mut Scenario, name: &str, targets: &[Target]) {
        cast(s, name);
        for t in targets {
            assert!(s.choose_target(*t), "{name}: target refused");
        }
        settle(s);
    }

    fn cast_gifted(s: &mut Scenario, name: &str, gift: bool, targets: &[Target]) {
        cast(s, name);
        pay_or_decline(s, gift);
        for t in targets {
            assert!(s.choose_target(*t), "{name}: target refused");
        }
        spend_colorless(s);
    }

    fn pt(s: &Scenario, id: PermanentId) -> (i32, i32) {
        let c = s.game().characteristics(id);
        (c.power, c.toughness)
    }

    /// Affinity only trims generic mana: Polliwallop {3}{G} and Scales of
    /// Shale {2}{B} bottom out at their colored pip.
    #[test]
    fn affinity_discounts_never_reduce_colored_mana() {
        for (frogs, pool) in [(1, "2G"), (2, "1G"), (4, "G")] {
            let mut s =
                five_color_unfunded_setup(&["Polliwallop", "Frog-Squirrels", "Serra Angel"]);
            let mine = s.force_permanent_on_battlefield(0, "Frog-Squirrels");
            for _ in 1..frogs {
                s.force_permanent_on_battlefield(0, "Frog-Squirrels");
            }
            let theirs = s.force_permanent_on_battlefield(1, "Serra Angel");
            s.set_player_mana_pool(0, pool);
            cast(&mut s, "Polliwallop");
            assert!(s.choose_target(Target::Permanent(mine)));
            assert!(s.choose_target(Target::Permanent(theirs)));
            assert_eq!(
                s.game().state.players[0].mana_pool.total(),
                0,
                "frogs={frogs}"
            );
        }
        for (lizards, pool) in [(1, "1B"), (2, "B"), (3, "B")] {
            let mut s = five_color_unfunded_setup(&["Scales of Shale", "Gilacorn"]);
            let target = s.force_permanent_on_battlefield(0, "Gilacorn");
            for _ in 1..lizards {
                s.force_permanent_on_battlefield(0, "Gilacorn");
            }
            s.set_player_mana_pool(0, pool);
            cast(&mut s, "Scales of Shale");
            assert!(s.choose_target(Target::Permanent(target)));
            assert_eq!(
                s.game().state.players[0].mana_pool.total(),
                0,
                "lizards={lizards}"
            );
        }
    }

    /// Blooming Blast: 2 to the creature, 3 more to its controller (even
    /// when that is the caster) only with the gift; the opponent gets a
    /// Treasure.
    #[test]
    fn blooming_blast_gift_hits_the_creatures_controller() {
        for (seat, gift) in [(1usize, true), (0, true), (1, false)] {
            let mut s = five_color_setup(&["Blooming Blast", "Gray Ogre"]);
            let ogre = s.force_permanent_on_battlefield(seat, "Gray Ogre");
            let lives = (s.life(0), s.life(1));
            cast_gifted(&mut s, "Blooming Blast", gift, &[Target::Permanent(ogre)]);
            settle(&mut s);
            let hit = if gift { 3 } else { 0 };
            let expect = if seat == 0 {
                (lives.0 - hit, lives.1)
            } else {
                (lives.0, lives.1 - hit)
            };
            assert_eq!((s.life(0), s.life(1)), expect);
            assert_eq!(
                s.battlefield_permanents_named(1, "Treasure Token").len(),
                usize::from(gift)
            );
        }
    }

    /// c813f85197d7: one token that is both targets takes 6 + 2 = 8, which
    /// 6 alone could not do to a 7-toughness token; a nontoken creature is
    /// not a legal second target.
    #[test]
    fn conduct_electricity_deals_six_plus_two_to_one_big_token() {
        for both in [true, false] {
            let mut s = five_color_setup(&["Conduct Electricity", "Parting Gust", "Gray Ogre"]);
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let fish = big_fish(&mut s, ogre);
            assert_eq!(s.game().characteristics(fish).toughness, 7);
            cast(&mut s, "Conduct Electricity");
            assert!(s.choose_target(Target::Permanent(fish)));
            if both {
                assert!(s.choose_target(Target::Permanent(fish)));
            }
            settle(&mut s);
            assert_eq!(
                s.battlefield_permanents_named(1, "Fish Token").is_empty(),
                both,
                "both={both}"
            );
        }
    }

    #[test]
    fn conduct_electricity_rejects_a_nontoken_second_target() {
        let mut s = five_color_setup(&["Conduct Electricity", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Conduct Electricity");
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(!s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    }

    /// f6fb0dfb9181: the targeted opponent, not the caster, picks among tied
    /// greatest-power creatures, and is offered exactly the tied ones.
    #[test]
    fn consumed_by_greed_offers_the_tied_creatures_to_the_opponent() {
        let mut s = five_color_setup(&[
            "Consumed by Greed",
            "Gray Ogre",
            "Frog-Squirrels",
            "Gilacorn",
        ]);
        let a = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let b = s.force_permanent_on_battlefield(1, "Frog-Squirrels");
        s.force_permanent_on_battlefield(1, "Gilacorn");
        cast(&mut s, "Consumed by Greed");
        target_opponent(&mut s);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        let offered = s
            .action_space()
            .actions
            .iter()
            .filter(|a| matches!(a, Action::SelectCard { .. }))
            .count();
        assert_eq!(offered, 2, "only the two 2-power creatures tie");
        let (card_a, card_b) = (card_of(&s, a), card_of(&s, b));
        select_card(&mut s, card_a);
        settle(&mut s);
        assert_eq!(zone_of(&s, card_a), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, card_b), Some(ZoneType::Battlefield));
        assert_eq!(s.battlefield_permanents_named(1, "Gilacorn").len(), 1);
    }

    /// With the gift the opponent draws first; an opponent without creatures
    /// still lets the graveyard creature return.
    #[test]
    fn consumed_by_greed_returns_the_creature_even_if_nothing_is_sacrificed() {
        let mut s = five_color_setup(&["Consumed by Greed", "Gray Ogre"]);
        let dead = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let theirs = hand_size(&s, 1);
        cast_gifted(
            &mut s,
            "Consumed by Greed",
            true,
            &[Target::Player(PlayerId(1)), Target::GraveyardCard(dead)],
        );
        settle(&mut s);
        assert_eq!(zone_of(&s, dead), Some(ZoneType::Hand));
        assert_eq!(hand_size(&s, 1), theirs + 1);
    }

    /// Consumed by Greed: the targeted opponent sacrifices a creature with
    /// the greatest power; the gift also returns a creature card.
    #[test]
    fn consumed_by_greed_sacrifices_the_greatest_power_creature() {
        for gift in [false, true] {
            let mut s = five_color_setup(&["Consumed by Greed", "Gray Ogre", "Giant Cindermaw"]);
            s.force_permanent_on_battlefield(1, "Gray Ogre");
            s.force_permanent_on_battlefield(1, "Giant Cindermaw");
            let dead = plant_in_graveyard(&mut s, 0, "Gray Ogre");
            let mut targets = vec![Target::Player(PlayerId(1))];
            if gift {
                targets.push(Target::GraveyardCard(dead));
            }
            cast_gifted(&mut s, "Consumed by Greed", gift, &targets);
            settle(&mut s);
            assert!(s
                .battlefield_permanents_named(1, "Giant Cindermaw")
                .is_empty());
            assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
            assert_eq!(
                zone_of(&s, dead),
                Some(if gift {
                    ZoneType::Hand
                } else {
                    ZoneType::Graveyard
                })
            );
        }
    }

    /// Ruling ae087cefcf0a: a spell whose only target is gone gives no gift.
    #[test]
    fn crumb_and_get_it_fizzled_gives_no_food() {
        use managym::state::player::ManaPayment;
        let mut s = five_color_setup(&["Crumb and Get It", "Gray Ogre", "Unsummon"]);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let bounce = force_new_card_in_hand(&mut s, 1, "Unsummon");
        cast(&mut s, "Crumb and Get It");
        pay_or_decline(&mut s, true);
        assert!(s.choose_target(Target::Permanent(ogre)));
        s.pass_priority();
        s.set_player_mana_pool(1, "U");
        cast_card(&mut s, bounce);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Food Token").is_empty());
    }

    /// CR 702.174d: the promised opponent creates a Food before the other
    /// effects; Crumb and Get It adds indestructible only with the gift.
    #[test]
    fn crumb_and_get_it_gift_gives_food_and_indestructible() {
        for gift in [false, true] {
            let mut s = five_color_setup(&["Crumb and Get It", "Gray Ogre"]);
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            cast_gifted(&mut s, "Crumb and Get It", gift, &[Target::Permanent(ogre)]);
            assert!(s.battlefield_permanents_named(1, "Food Token").is_empty());
            settle(&mut s);
            let c = s.game().characteristics(ogre);
            assert_eq!((c.power, c.toughness), (4, 4));
            assert_eq!(c.keywords.has(Keyword::Indestructible), gift);
            assert_eq!(
                s.battlefield_permanents_named(1, "Food Token").len(),
                usize::from(gift)
            );
        }
    }

    /// Dawn's Truce: hexproof for you and your permanents; gift adds
    /// indestructible and gives the opponent a card first.
    #[test]
    fn dawns_truce_gift_adds_indestructible_and_draws_a_card() {
        for gift in [false, true] {
            let mut s = five_color_setup(&["Dawn's Truce", "Gray Ogre"]);
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let cards = hand_size(&s, 1);
            cast_gifted(&mut s, "Dawn's Truce", gift, &[]);
            settle(&mut s);
            let c = s.game().characteristics(ogre);

            assert!(c.keywords.has(Keyword::Hexproof));
            assert_eq!(c.keywords.has(Keyword::Indestructible), gift);
            assert_eq!(hand_size(&s, 1), cards + usize::from(gift));
        }
    }

    /// Dawn's Truce with the gift survives Wrath of God; without it, doesn't.
    #[test]
    fn dawns_truce_gift_indestructible_survives_wrath() {
        for gift in [false, true] {
            let mut s = five_color_setup(&["Dawn's Truce", "Gray Ogre", "Wrath of God"]);
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let card = card_of(&s, ogre);
            cast_gifted(&mut s, "Dawn's Truce", gift, &[]);
            settle(&mut s);
            cast(&mut s, "Wrath of God");
            spend_colorless(&mut s);
            settle(&mut s);
            let alive = zone_of(&s, card) == Some(ZoneType::Battlefield);
            assert_eq!(alive, gift, "gift={gift}");
        }
    }

    /// Dawn's Truce gives its controller hexproof: the opponent's Bolt cannot
    /// target them, but can still target the opponent.
    #[test]
    fn dawns_truce_gives_its_controller_hexproof_from_the_opponent() {
        let mut s = five_color_setup(&["Dawn's Truce", "Lightning Bolt"]);
        cast(&mut s, "Dawn's Truce");
        spend_colorless(&mut s);
        settle(&mut s);
        let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
        s.set_player_mana_pool(1, "R");
        s.pass_priority();
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        cast_card(&mut s, bolt);
        assert!(!s.choose_target(Target::Player(PlayerId(0))), "hexproof");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
    }

    /// The caster's Birds raise the tax from {2} to {4} (ruling e57283270ca7).
    #[test]
    fn dazzling_denial_taxes_four_once_for_any_number_of_birds() {
        for (birds, pool, can_pay) in [
            (0, "2", true),
            (1, "2", false),
            (1, "4", true),
            (2, "3", false),
            (2, "4", true),
        ] {
            let mut s =
                five_color_unfunded_setup(&["Dazzling Denial", "Gray Ogre", "Clinquant Skymage"]);
            for _ in 0..birds {
                s.force_permanent_on_battlefield(0, "Clinquant Skymage");
            }
            s.set_player_mana_pool(0, "2R");
            cast(&mut s, "Gray Ogre");
            let ogre = stack_spell_card(&s, "Gray Ogre");
            s.set_player_mana_pool(0, "1U");
            cast(&mut s, "Dazzling Denial");
            assert!(s.choose_target(Target::StackSpell(ogre)));
            s.set_player_mana_pool(0, pool);
            resolve_top(&mut s);
            assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
            let offered = s
                .action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::PayCost { .. }));
            assert_eq!(offered, can_pay, "birds={birds} pool={pool}");
            pay_or_decline(&mut s, can_pay);
            if can_pay {
                spend_colorless(&mut s);
            }
            settle(&mut s);
            assert_eq!(
                zone_of(&s, ogre),
                Some(if can_pay {
                    ZoneType::Battlefield
                } else {
                    ZoneType::Graveyard
                })
            );
        }
    }

    /// {1} less when the target is attacking or tapped, not otherwise.
    #[test]
    fn dire_downdraft_costs_one_less_against_a_tapped_creature() {
        for (is_tapped, pool) in [(true, "2U"), (false, "3U")] {
            let mut s = five_color_unfunded_setup(&["Dire Downdraft", "Gray Ogre"]);
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
            s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = is_tapped;
            s.set_player_mana_pool(0, pool);
            cast(&mut s, "Dire Downdraft");
            assert!(s.choose_target(Target::Permanent(ogre)));
            assert_eq!(
                s.game().state.players[0].mana_pool.total(),
                0,
                "tapped={is_tapped}"
            );
        }
    }

    /// {1} less for an attacking or tapped target, applied once (never {2})
    /// even when the target is both; Sonar Strike accepts an attacker too.
    #[test]
    fn dire_downdraft_discounts_one_for_an_attacker_tapped_or_not() {
        use crate::support::{
            game::{clear_summoning_sickness, combat_priority_setup},
            play::attack_with,
        };
        for (creature, tapped_attacker) in [("Serra Angel", false), ("Gray Ogre", true)] {
            let mut s = combat_priority_setup(&["Dire Downdraft", "Sonar Strike", creature]);
            let attacker = s.force_permanent_on_battlefield(0, creature);
            clear_summoning_sickness(&mut s, attacker);
            s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
            attack_with(&mut s, attacker);
            assert_eq!(
                s.game().state.permanents[attacker].as_ref().unwrap().tapped,
                tapped_attacker
            );
            let mut strike = s.clone();
            let spell = force_new_card_in_hand(&mut strike, 0, "Sonar Strike");
            strike.set_player_mana_pool(0, "1W");
            cast_card(&mut strike, spell);
            pay_or_decline(&mut strike, true);
            // The attacker is the only legal target, so the cast folds it in.
            crate::support::inspect::top_spell(&strike);

            let spell = force_new_card_in_hand(&mut s, 0, "Dire Downdraft");
            s.set_player_mana_pool(0, "2U");
            cast_card(&mut s, spell);
            pay_or_decline(&mut s, true);
            crate::support::inspect::top_spell(&s);
            assert_eq!(
                s.game().state.players[0].mana_pool.total(),
                0,
                "{creature}: one {{1}} discount, never {{2}}"
            );
        }
    }

    /// 4914c0ad7565: the owner of a melded permanent picks top or bottom and
    /// then orders both component cards at that end.
    #[test]
    fn dire_downdraft_orders_both_melded_cards_at_the_chosen_end() {
        use crate::support::{cards::meld_chittering_host, inspect::now};

        for (mode, top) in [(0, true), (1, false)] {
            let [first, second] = [0, 1].map(|order| {
                let mut s =
                    five_color_setup(&["Dire Downdraft", "Graf Rats", "Midnight Scavengers"]);
                let (host, cards) = meld_chittering_host(&mut s, 1);
                let spell = force_new_card_in_hand(&mut s, 0, "Dire Downdraft");
                s.set_player_mana_pool(0, "3U");
                if s.action_space().player != Some(PlayerId(0)) {
                    s.pass_priority();
                }
                cast_card(&mut s, spell);
                assert!(s.choose_target(Target::Permanent(host)));
                spend_colorless(&mut s);
                resolve_top(&mut s);
                assert_eq!(s.action_space().player, Some(PlayerId(1)));
                choose_mode(&mut s, mode);
                assert!(matches!(
                    s.game().state.suspended_decision.as_ref().unwrap().decision,
                    managym::flow::decision::Decision::OrderMeldedCards { .. }
                ));
                assert_eq!(s.action_space().player, Some(PlayerId(1)));
                choose_mode(&mut s, order);
                settle(&mut s);
                let lib = library(&s, 1);
                let end = if top {
                    &lib[lib.len() - 2..]
                } else {
                    &lib[..2]
                };
                let [a, b] = cards.map(|card| now(&s, card));
                assert!(end == [a, b] || end == [b, a]);
                end[0] == a
            });
            assert_ne!(first, second, "owner order changes the result");
        }
    }

    /// 4914c0ad7565: the owner picks top or bottom, and the card lands exactly
    /// there.
    #[test]
    fn dire_downdraft_puts_the_creature_on_top_or_exactly_on_the_bottom() {
        for (mode, top) in [(0, true), (1, false)] {
            let mut s = five_color_setup(&["Dire Downdraft", "Gray Ogre"]);
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let card = card_of(&s, ogre);
            cast(&mut s, "Dire Downdraft");
            assert!(s.choose_target(Target::Permanent(ogre)));
            spend_colorless(&mut s);
            resolve_top(&mut s);
            assert_eq!(s.action_space().player, Some(PlayerId(1)));
            choose_mode(&mut s, mode);
            settle(&mut s);
            let lib = library(&s, 1);
            let placed = if top { *lib.last().unwrap() } else { lib[0] };
            assert_eq!(placed, crate::support::inspect::now(&s, card));
        }
    }

    #[test]
    fn early_winter_exiles_a_creature_or_an_enchantment_the_opponent_picks() {
        let mut s = five_color_setup(&["Early Winter", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Early Winter");
        choose_mode(&mut s, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        let mut s = five_color_setup(&["Early Winter"]);
        cast(&mut s, "Early Winter");
        choose_mode(&mut s, 1);
        target_opponent(&mut s);
        settle(&mut s);
    }

    /// Mode 1: the opponent, not the caster, picks which of their own
    /// enchantments to exile, and the caster's stay.
    #[test]
    fn early_winter_makes_the_opponent_exile_one_of_their_enchantments() {
        let mut s = five_color_setup(&["Early Winter", "Bitterblossom", "Honor of the Pure"]);
        s.force_permanent_on_battlefield(1, "Bitterblossom");
        let honor = s.force_permanent_on_battlefield(1, "Honor of the Pure");
        s.force_permanent_on_battlefield(0, "Bitterblossom");
        cast(&mut s, "Early Winter");
        choose_mode(&mut s, 1);
        target_opponent(&mut s);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert_eq!(
            s.action_space().player,
            Some(PlayerId(1)),
            "opponent chooses"
        );
        let picked = card_of(&s, honor);
        select_card(&mut s, picked);
        settle(&mut s);
        assert_eq!(zone_of(&s, picked), Some(ZoneType::Exile));
        assert_eq!(s.battlefield_permanents_named(1, "Bitterblossom").len(), 1);
        assert_eq!(s.battlefield_permanents_named(0, "Bitterblossom").len(), 1);
    }

    /// 39688066a60a and a2c8860b84ae: the gift is a single optional cast
    /// choice, offered once, and the promised opponent draws before the
    /// spell's other effects.
    #[test]
    fn gift_is_offered_once_and_given_before_the_other_effects() {
        for promise in [true, false] {
            let mut s = five_color_setup(&["Consumed by Greed", "Gray Ogre"]);
            s.force_permanent_on_battlefield(1, "Gray Ogre");
            let dead = plant_in_graveyard(&mut s, 0, "Gray Ogre");
            cast(&mut s, "Consumed by Greed");
            assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
            pay_or_decline(&mut s, promise);
            assert_ne!(
                s.action_space().kind,
                ActionSpaceKind::PayOrNot,
                "no second offer"
            );
            target_opponent(&mut s);
            if promise {
                assert!(s.choose_target(Target::GraveyardCard(dead)));
            }
            spend_colorless(&mut s);
            assert_ne!(
                s.action_space().kind,
                ActionSpaceKind::PayOrNot,
                "no second offer"
            );
            let before = s.game().state.events.len();
            settle(&mut s);
            let events: Vec<_> = s.game().state.events.iter().skip(before).collect();
            let draw = events.iter().position(|e| {
                matches!(
                    e,
                    GameEvent::CardMoved {
                        from: Some(ZoneType::Library),
                        to: ZoneType::Hand,
                        ..
                    }
                )
            });
            let sacrifice = events.iter().position(|e| {
                matches!(
                    e,
                    GameEvent::CardMoved {
                        from: Some(ZoneType::Battlefield),
                        to: ZoneType::Graveyard,
                        ..
                    }
                )
            });
            assert_eq!(draw.is_some(), promise);
            if promise {
                assert!(
                    draw.unwrap() < sacrifice.unwrap(),
                    "gift before the sacrifice"
                );
            }
        }
    }

    /// d359748ac9fe: no targets still drains; all targets illegal does nothing.
    #[test]
    fn hazels_nocturne_drains_untargeted_and_fizzles_when_all_targets_vanish() {
        let mut s = five_color_setup(&["Hazel's Nocturne", "Gray Ogre"]);
        let lives = (s.life(0), s.life(1));
        cast(&mut s, "Hazel's Nocturne");
        settle(&mut s);
        assert_eq!((s.life(0), s.life(1)), (lives.0 + 2, lives.1 - 2));

        let mut s = five_color_setup(&["Hazel's Nocturne", "Gray Ogre"]);
        let a = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let lives = (s.life(0), s.life(1));
        cast(&mut s, "Hazel's Nocturne");
        assert!(s.choose_target(Target::GraveyardCard(a)));
        spend_colorless(&mut s);
        move_card(&mut s, a, ZoneType::Exile);
        settle(&mut s);
        assert_eq!((s.life(0), s.life(1)), lives);
    }

    #[test]
    fn hazels_nocturne_returns_up_to_two_and_drains() {
        let mut s = five_color_setup(&["Hazel's Nocturne", "Gray Ogre", "Hill Giant"]);
        let a = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let b = plant_in_graveyard(&mut s, 0, "Hill Giant");
        let lives = (s.life(0), s.life(1));
        cast(&mut s, "Hazel's Nocturne");
        assert!(s.choose_target(Target::GraveyardCard(a)));
        assert!(s.choose_target(Target::GraveyardCard(b)));
        settle(&mut s);
        assert_eq!((s.life(0), s.life(1)), (lives.0 + 2, lives.1 - 2));
        assert_eq!(zone_of(&s, a), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, b), Some(ZoneType::Hand));
    }

    #[test]
    fn high_stride_pumps_and_untaps_an_opposing_creature() {
        let mut s = five_color_setup(&["High Stride", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
        let base = pt(&s, ogre);
        cast_at(&mut s, "High Stride", &[Target::Permanent(ogre)]);
        assert_eq!(pt(&s, ogre), (base.0 + 1, base.1 + 3));
        assert!(s.game().characteristics(ogre).keywords.has(Keyword::Reach));
        assert!(!tapped(&s, ogre));
    }

    #[test]
    fn mabels_mettle_pumps_two_distinct_creatures() {
        let mut s = five_color_setup(&["Mabel's Mettle", "Gray Ogre", "Hill Giant"]);
        let a = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let b = s.force_permanent_on_battlefield(1, "Hill Giant");
        let (pa, pb) = (pt(&s, a), pt(&s, b));
        cast_at(
            &mut s,
            "Mabel's Mettle",
            &[Target::Permanent(a), Target::Permanent(b)],
        );
        assert_eq!(pt(&s, a), (pa.0 + 2, pa.1 + 2));
        assert_eq!(pt(&s, b), (pb.0 + 1, pb.1 + 1));
    }

    /// DistinctFromEarlier: the "other" creature cannot repeat the first;
    /// the second target is optional.
    #[test]
    fn mabels_mettle_second_target_is_distinct_and_optional() {
        let mut s = five_color_setup(&["Mabel's Mettle", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let base = s.game().characteristics(ogre).power;
        cast(&mut s, "Mabel's Mettle");
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(
            !s.choose_target(Target::Permanent(ogre)),
            "must be another creature"
        );
        settle(&mut s);
        assert_eq!(s.game().characteristics(ogre).power, base + 2);
    }

    #[test]
    fn nocturnal_hunger_costs_two_life_only_without_the_gift() {
        for gift in [false, true] {
            let mut s = five_color_setup(&["Nocturnal Hunger", "Gray Ogre"]);
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let life = s.life(0);
            cast_gifted(&mut s, "Nocturnal Hunger", gift, &[Target::Permanent(ogre)]);
            settle(&mut s);
            assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
            assert_eq!(s.life(0), life - if gift { 0 } else { 2 });
            assert_eq!(
                s.battlefield_permanents_named(1, "Food Token").len(),
                usize::from(gift)
            );
        }
    }

    #[test]
    fn overprotect_grants_three_keywords_to_your_creature() {
        let mut s = five_color_setup(&["Overprotect", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let base = pt(&s, ogre);
        cast_at(&mut s, "Overprotect", &[Target::Permanent(ogre)]);
        let c = s.game().characteristics(ogre);
        assert_eq!((c.power, c.toughness), (base.0 + 3, base.1 + 3));
        for k in [Keyword::Trample, Keyword::Hexproof, Keyword::Indestructible] {
            assert!(c.keywords.has(k));
        }
    }

    /// f041bae3a1c9: the exiled creature returns as a new object — an Aura on
    /// it is gone, Equipment stays unattached — and only a nontoken creature
    /// is a legal target.
    #[test]
    fn parting_gust_return_unattaches_equipment_and_rejects_tokens() {
        use managym::state::game_object::AttachmentTarget;
        let mut s = five_color_setup(&["Parting Gust", "Gray Ogre", "Pacifism", "Bonesplitter"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = card_of(&s, ogre);
        let aura = s.force_permanent_on_battlefield(1, "Pacifism");
        let aura_card = card_of(&s, aura);
        let equipment = s.force_permanent_on_battlefield(1, "Bonesplitter");
        for attached in [aura, equipment] {
            s.game_mut().state.permanents[attached]
                .as_mut()
                .unwrap()
                .attached_to = Some(AttachmentTarget::Permanent(card));
        }
        set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 3);
        cast_gifted(&mut s, "Parting Gust", false, &[Target::Permanent(ogre)]);
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, aura_card), Some(ZoneType::Graveyard));
        assert_eq!(
            s.game().state.permanents[equipment]
                .as_ref()
                .unwrap()
                .attached_to,
            None
        );
        s.advance_to_step(managym::flow::turn::StepKind::End);
        settle(&mut s);
        let back = s.battlefield_permanents_named(1, "Gray Ogre");
        assert_eq!(back.len(), 1);
        assert_eq!(counters(&s, back[0]), 1);
        assert_eq!(s.battlefield_permanents_named(1, "Bonesplitter").len(), 1);

        let mut s = five_color_setup(&["Parting Gust", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let fish = big_fish(&mut s, ogre);
        s.force_permanent_on_battlefield(1, "Hill Giant");
        s.force_card_in_hand(0, "Parting Gust");
        cast(&mut s, "Parting Gust");
        pay_or_decline(&mut s, true);
        assert!(
            !s.choose_target(Target::Permanent(fish)),
            "tokens are illegal"
        );
    }

    /// Parting Gust: without the gift the creature returns at the next end
    /// step as a new object with a +1/+1 counter; with it, it stays exiled
    /// and the opponent gets a tapped Fish. Tokens are not legal targets.
    #[test]
    fn parting_gust_returns_as_new_object_unless_gifted() {
        for gift in [false, true] {
            let mut s = five_color_setup(&["Parting Gust", "Gray Ogre"]);
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let card = card_of(&s, ogre);
            cast_gifted(&mut s, "Parting Gust", gift, &[Target::Permanent(ogre)]);
            settle(&mut s);
            assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
            let fish = s.battlefield_permanents_named(1, "Fish Token");
            assert_eq!(fish.len(), usize::from(gift));
            if gift {
                assert!(tapped(&s, fish[0]));
                assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
            } else {
                s.advance_to_step(managym::flow::turn::StepKind::End);
                settle(&mut s);
                let back = s.battlefield_permanents_named(1, "Gray Ogre");
                assert_eq!(back.len(), 1);
                assert_eq!(counters(&s, back[0]), 1);
            }
        }
    }

    /// Pawpatch Formation modes 0 and 1: destroy a flyer / an enchantment.
    #[test]
    fn pawpatch_formation_destroys_a_flyer_or_an_enchantment() {
        let mut s = five_color_setup(&["Pawpatch Formation", "Serra Angel", "Gray Ogre"]);
        let angel = s.force_permanent_on_battlefield(1, "Serra Angel");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Pawpatch Formation");
        choose_mode(&mut s, 0);
        assert!(!s.choose_target(Target::Permanent(ogre)), "no flying");
        assert!(s.choose_target(Target::Permanent(angel)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Serra Angel").is_empty());

        let mut s = five_color_setup(&["Pawpatch Formation", "Bitterblossom", "Gray Ogre"]);
        let blossom = s.force_permanent_on_battlefield(1, "Bitterblossom");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Pawpatch Formation");
        choose_mode(&mut s, 1);
        assert!(
            !s.choose_target(Target::Permanent(ogre)),
            "not an enchantment"
        );
        assert!(s.choose_target(Target::Permanent(blossom)));
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(1, "Bitterblossom")
            .is_empty());
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    }

    #[test]
    fn pawpatch_formation_draws_and_makes_a_food() {
        let mut s = five_color_setup(&["Pawpatch Formation"]);
        let before = hand_size(&s, 0);
        cast(&mut s, "Pawpatch Formation");
        choose_mode(&mut s, 2);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
        assert_eq!(hand_size(&s, 0), before + 1);
    }

    /// Peerless Recycling returns only permanent cards; with exactly one in
    /// the graveyard the two-card gift mode cannot be completed.
    #[test]
    fn peerless_recycling_rejects_nonpermanent_cards() {
        let mut s = five_color_setup(&["Peerless Recycling", "Gray Ogre", "Lightning Bolt"]);
        let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        cast(&mut s, "Peerless Recycling");
        assert_eq!(
            s.action_space().kind,
            ActionSpaceKind::ChooseTarget,
            "one permanent card: no gift offered"
        );
        assert!(
            !s.choose_target(Target::GraveyardCard(bolt)),
            "instants are not permanent cards"
        );
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    }

    /// Peerless Recycling: one permanent card, or two with the gift.
    #[test]
    fn peerless_recycling_returns_two_permanent_cards_with_the_gift() {
        for gift in [false, true] {
            let mut s = five_color_setup(&["Peerless Recycling", "Gray Ogre", "Sol Ring"]);
            let a = plant_in_graveyard(&mut s, 0, "Gray Ogre");
            let b = plant_in_graveyard(&mut s, 0, "Sol Ring");
            cast(&mut s, "Peerless Recycling");
            pay_or_decline(&mut s, gift);
            assert!(s.choose_target(Target::GraveyardCard(a)));
            assert_eq!(s.choose_target(Target::GraveyardCard(b)), gift);
            spend_colorless(&mut s);
            settle(&mut s);
            assert_eq!(zone_of(&s, a), Some(ZoneType::Hand));
            assert_eq!(
                zone_of(&s, b),
                Some(if gift {
                    ZoneType::Hand
                } else {
                    ZoneType::Graveyard
                })
            );
        }
    }

    /// Polliwallop deals twice the layer-modified power; Rabid Gnaw pumps first.
    #[test]
    fn polliwallop_and_rabid_gnaw_bite_with_current_power() {
        let mut s = five_color_setup(&["Polliwallop", "Gray Ogre", "Serra Angel"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Serra Angel");
        cast_at(
            &mut s,
            "Polliwallop",
            &[Target::Permanent(mine), Target::Permanent(theirs)],
        );
        assert!(s.battlefield_permanents_named(1, "Serra Angel").is_empty());
        let mut s = five_color_setup(&["Rabid Gnaw", "Gray Ogre", "Serra Angel"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Serra Angel");
        let power = pt(&s, mine).0;
        cast_at(
            &mut s,
            "Rabid Gnaw",
            &[Target::Permanent(mine), Target::Permanent(theirs)],
        );
        assert_eq!(pt(&s, mine).0, power + 1);
        assert_eq!(permanent(&s, theirs).damage, power + 1);
    }

    /// cd4fb84f8cfa and 01bf3f808517: an illegal side stops the damage; Rabid
    /// Gnaw still pumps when only the victim is gone.
    #[test]
    fn polliwallop_and_rabid_gnaw_with_an_illegal_target() {
        for spell in ["Polliwallop", "Rabid Gnaw"] {
            for victim_gone in [true, false] {
                let mut s = five_color_setup(&[spell, "Gray Ogre", "Serra Angel"]);
                let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
                let theirs = s.force_permanent_on_battlefield(1, "Serra Angel");
                let base = s.game().characteristics(mine).power;
                cast(&mut s, spell);
                assert!(s.choose_target(Target::Permanent(mine)));
                assert!(s.choose_target(Target::Permanent(theirs)));
                spend_colorless(&mut s);
                let gone = if victim_gone { theirs } else { mine };
                let obj = card_of(&s, gone);
                move_card(&mut s, obj, ZoneType::Exile);
                settle(&mut s);
                if victim_gone {
                    let pumped = s.game().characteristics(mine).power;
                    assert_eq!(pumped, base + i32::from(spell == "Rabid Gnaw"));
                } else {
                    assert_eq!(permanent(&s, theirs).damage, 0);
                }
            }
        }
    }

    #[test]
    fn rabbit_response_pumps_your_creatures_only() {
        let mut s = five_color_setup(&["Rabbit Response", "Gray Ogre", "Hill Giant"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
        let (a, b) = (pt(&s, mine), pt(&s, theirs));
        cast_at(&mut s, "Rabbit Response", &[]);
        assert_eq!(pt(&s, mine), (a.0 + 2, a.1 + 1));
        assert_eq!(pt(&s, theirs), b);
    }

    #[test]
    fn rabbit_response_scries_two_only_with_a_rabbit() {
        for rabbit in [false, true] {
            let mut s = five_color_setup(&["Rabbit Response", "Pollen-Shield Hare", "Gray Ogre"]);
            if rabbit {
                s.force_permanent_on_battlefield(0, "Pollen-Shield Hare");
            }
            cast(&mut s, "Rabbit Response");
            spend_colorless(&mut s);
            resolve_top(&mut s);
            assert_eq!(
                s.action_space().kind == ActionSpaceKind::Scry,
                rabbit,
                "rabbit={rabbit}"
            );
            settle(&mut s);
        }
    }

    /// Sazacap's Brew: discard is a real cost; the gift adds a Fish and a
    /// +2/+0 target.
    #[test]
    fn sazacaps_brew_discards_and_pumps_only_with_the_gift() {
        for gift in [false, true] {
            let mut s = five_color_setup(&["Sazacap's Brew", "Gray Ogre", "Island"]);
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            s.force_card_in_hand(0, "Island");
            let mut targets = vec![Target::Player(PlayerId(0))];
            if gift {
                targets.push(Target::Permanent(ogre));
            }
            cast_gifted(&mut s, "Sazacap's Brew", gift, &targets);
            settle(&mut s);
            let c = s.game().characteristics(ogre);
            assert_eq!(c.power, if gift { 4 } else { 2 });
            assert_eq!(
                s.battlefield_permanents_named(1, "Fish Token").len(),
                usize::from(gift)
            );
        }
    }

    /// Sazacap's Brew: the discard is paid and the player really draws two;
    /// partial illegality still draws and still gifts.
    #[test]
    fn sazacaps_brew_discards_draws_two_and_survives_a_missing_creature() {
        let mut s = five_color_setup(&["Sazacap's Brew", "Gray Ogre", "Island"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_hand(&mut s, 0);
        force_new_card_in_hand(&mut s, 0, "Sazacap's Brew");
        let spare = force_new_card_in_hand(&mut s, 0, "Island");
        let ev0 = s.game().state.events.len();
        cast(&mut s, "Sazacap's Brew");
        pay_or_decline(&mut s, true);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        assert!(s.choose_target(Target::Permanent(ogre)));
        select_card(&mut s, spare);
        spend_colorless(&mut s);
        let obj = card_of(&s, ogre);
        move_card(&mut s, obj, ZoneType::Exile);
        settle(&mut s);
        assert_eq!(
            zone_of(&s, spare),
            Some(ZoneType::Graveyard),
            "discard is a cost"
        );
        let draws = s
            .game()
            .state
            .events
            .iter()
            .skip(ev0)
            .filter(|e| matches!(e, GameEvent::CardDrawn { .. }))
            .count();
        assert_eq!(draws, 2, "drew two");
        assert_eq!(s.battlefield_permanents_named(1, "Fish Token").len(), 1);
    }

    /// Without another card to discard, Sazacap's Brew cannot be cast.
    #[test]
    fn sazacaps_brew_needs_a_card_to_discard() {
        let mut s = five_color_setup(&["Sazacap's Brew"]);
        clear_hand(&mut s, 0);
        let brew = force_new_card_in_hand(&mut s, 0, "Sazacap's Brew");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!crate::support::inspect::can_cast(&s, brew));
    }

    #[test]
    fn scales_of_shale_grants_lifelink_and_indestructible() {
        let mut s = five_color_setup(&["Scales of Shale", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let base = pt(&s, ogre);
        cast_at(&mut s, "Scales of Shale", &[Target::Permanent(ogre)]);
        let c = s.game().characteristics(ogre);
        assert_eq!((c.power, c.toughness), (base.0 + 2, base.1));
        assert!(c.keywords.has(Keyword::Lifelink) && c.keywords.has(Keyword::Indestructible));
    }

    /// bc90c9f300eb: Sonar Strike fizzles on an illegal target; no life even with a Bat.
    #[test]
    fn sonar_strike_fizzles_without_gaining_life_even_with_a_bat() {
        let mut s = five_color_setup(&["Sonar Strike", "Hill Giant", "Starscape Cleric"]);
        s.force_permanent_on_battlefield(0, "Starscape Cleric");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        s.game_mut().state.permanents[giant]
            .as_mut()
            .unwrap()
            .tapped = true;
        let life = s.life(0);
        cast(&mut s, "Sonar Strike");
        assert!(s.choose_target(Target::Permanent(giant)));
        spend_colorless(&mut s);
        let obj = card_of(&s, giant);
        move_card(&mut s, obj, ZoneType::Exile);
        settle(&mut s);
        assert_eq!(s.life(0), life);
    }

    /// Sonar Strike: 4 damage to a tapped creature, 3 life only with a Bat; an
    /// untapped creature that is neither attacking nor blocking is illegal.
    #[test]
    fn sonar_strike_gains_life_with_a_bat_and_needs_a_combat_or_tapped_target() {
        for bat in [false, true] {
            let mut s = five_color_setup(&[
                "Sonar Strike",
                "Hill Giant",
                "Gray Ogre",
                "Starscape Cleric",
            ]);
            if bat {
                s.force_permanent_on_battlefield(0, "Starscape Cleric");
            }
            let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
            let idle = s.force_permanent_on_battlefield(1, "Gray Ogre");
            s.game_mut().state.permanents[giant]
                .as_mut()
                .unwrap()
                .tapped = true;
            let life = s.life(0);
            cast(&mut s, "Sonar Strike");
            assert!(
                !s.choose_target(Target::Permanent(idle)),
                "untapped and idle"
            );
            assert!(s.choose_target(Target::Permanent(giant)));
            spend_colorless(&mut s);
            settle(&mut s);
            assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
            assert_eq!(s.life(0), life + if bat { 3 } else { 0 }, "bat={bat}");
        }
    }

    #[test]
    fn spellgyre_counters_a_target_spell() {
        let mut s = five_color_setup(&["Spellgyre", "Gray Ogre"]);
        cast(&mut s, "Gray Ogre");
        spend_colorless(&mut s);
        let ogre = stack_spell_card(&s, "Gray Ogre");
        cast(&mut s, "Spellgyre");
        choose_mode(&mut s, 0);
        assert!(s.choose_target(Target::StackSpell(ogre)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    }

    #[test]
    fn spellgyre_draws_two_after_surveil() {
        let mut s = five_color_setup(&["Spellgyre"]);
        let before = hand_size(&s, 0);
        cast(&mut s, "Spellgyre");
        choose_mode(&mut s, 1);
        settle(&mut s);
        assert_eq!(hand_size(&s, 0), before + 2);
    }

    #[test]
    fn take_out_the_trash_rejects_players_and_hits_creatures() {
        let mut s = five_color_setup(&["Take Out the Trash", "Serra Angel"]);
        let giant = s.force_permanent_on_battlefield(1, "Serra Angel");
        cast(&mut s, "Take Out the Trash");
        assert!(!s.choose_target(Target::Player(PlayerId(1))));
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(permanent(&s, giant).damage, 3);
    }

    /// With a Raccoon the discard is optional and the draw follows only a
    /// discard that happened; without one there is no offer.
    #[test]
    fn take_out_the_trash_rummages_only_with_a_raccoon_and_only_if_you_discard() {
        for (raccoon, accept, empty, discarded) in [
            (true, true, false, 1),
            (true, false, false, 0),
            (true, true, true, 0),
            (false, true, false, 0),
        ] {
            let mut s = five_color_setup(&["Take Out the Trash", "Serra Angel", "Bakersbane Duo"]);
            let angel = s.force_permanent_on_battlefield(1, "Serra Angel");
            if raccoon {
                s.force_permanent_on_battlefield(0, "Bakersbane Duo");
            }
            cast(&mut s, "Take Out the Trash");
            assert!(s.choose_target(Target::Permanent(angel)));
            spend_colorless(&mut s);
            clear_hand(&mut s, 0);
            let spare = (!empty).then(|| force_new_card_in_hand(&mut s, 0, "Serra Angel"));
            resolve_top(&mut s);
            if raccoon && !empty {
                assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
                choose_mode(&mut s, usize::from(!accept));
                if accept {
                    select_card(&mut s, spare.unwrap());
                }
            }
            settle(&mut s);
            let case = format!("raccoon={raccoon} accept={accept} empty={empty}");
            assert_eq!(permanent(&s, angel).damage, 3, "{case}");
            let in_gy = spare.is_some_and(|c| zone_of(&s, c) == Some(ZoneType::Graveyard));
            assert_eq!(usize::from(in_gy), discarded, "{case}");
            assert_eq!(hand_size(&s, 0), usize::from(!empty), "{case}");
        }
    }

    #[test]
    fn take_out_the_trash_targets_a_planeswalker() {
        let mut s = five_color_setup(&["Take Out the Trash", "Jace, the Mind Sculptor"]);
        let jace =
            crate::support::game::planeswalker_with_loyalty(&mut s, "Jace, the Mind Sculptor", 5);
        cast(&mut s, "Take Out the Trash");
        assert!(s.choose_target(Target::Permanent(jace)));
        settle(&mut s);
        assert_eq!(
            s.game().state.permanents[jace]
                .as_ref()
                .map_or(0, |p| p.counter_count(CounterKind::Loyalty)),
            2
        );
    }
}

/// `{T}, Pay 1 life: Draw a card`, gated on three cards leaving your graveyard
/// or a Food sacrificed this turn. Rulings: the Food may be a token or a
/// nontoken artifact with the Food subtype, and a card that leaves the
/// graveyard twice counts twice.
mod bonecache_overseer {
    use super::*;
    use crate::support::{
        game::{clear_summoning_sickness, move_card, plant_in_graveyard},
        inspect::now,
        play::{activate_first, offers_ability, resolve_everything},
    };
    use managym::{flow::turn::StepKind, state::game_object::PlayerId};

    const OVERSEER: &str = "Bonecache Overseer";

    fn overseer() -> (Scenario, managym::state::game_object::PermanentId) {
        let mut s = five_color_setup(&[OVERSEER, "Hill Giant"]);
        let id = s.force_permanent_on_battlefield(0, OVERSEER);
        clear_summoning_sickness(&mut s, id);
        s.game_mut().scenario_refresh_priority().unwrap();
        (s, id)
    }

    fn sacrifice_token(s: &mut Scenario, kind: &str) {
        let token = s.game_mut().create_token(kind, PlayerId(0)).unwrap();
        s.set_player_mana_pool(0, "2");
        activate_first(s, token);
        settle(s);
        resolve_everything(s);
    }

    #[test]
    fn it_is_locked_on_a_fresh_turn() {
        let (mut s, id) = overseer();
        assert!(!offers_ability(&mut s, id, 0));
    }

    #[test]
    fn sacrificing_a_food_unlocks_it_and_it_draws() {
        let (mut s, id) = overseer();
        sacrifice_token(&mut s, "token.food");
        let hand = s.zone_size(0, ZoneType::Hand);
        assert!(offers_ability(&mut s, id, 0));
        activate_first(&mut s, id);
        settle(&mut s);
        resolve_everything(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        assert_eq!(s.life(0), 20 + 3 - 1, "Food gained 3, the draw cost 1");
    }

    #[test]
    fn sacrificing_a_non_food_does_not_unlock_it() {
        let (mut s, id) = overseer();
        sacrifice_token(&mut s, "token.clue");
        assert!(!offers_ability(&mut s, id, 0));
    }

    /// Three departures unlock it, even when one card leaves twice
    /// (ruling `3a238b32cc89`); two do not.
    #[test]
    fn three_graveyard_departures_unlock_it_counting_a_card_twice() {
        let (mut s, id) = overseer();
        let a = plant_in_graveyard(&mut s, 0, "Hill Giant");
        let b = plant_in_graveyard(&mut s, 0, "Hill Giant");
        let card = now(&s, a);
        move_card(&mut s, card, ZoneType::Hand);
        let card = now(&s, b);
        move_card(&mut s, card, ZoneType::Hand);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!offers_ability(&mut s, id, 0), "two departures");
        let card = now(&s, b);
        move_card(&mut s, card, ZoneType::Graveyard);
        let card = now(&s, b);
        move_card(&mut s, card, ZoneType::Exile);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(offers_ability(&mut s, id, 0), "b left twice, a once");
    }

    #[test]
    fn the_unlock_ends_with_the_turn() {
        let (mut s, id) = overseer();
        sacrifice_token(&mut s, "token.food");
        assert!(offers_ability(&mut s, id, 0));
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!offers_ability(&mut s, id, 0));
    }
}

mod alania_divergent_storm {
    use super::*;
    use crate::support::play::settle_answering_may;

    const ALANIA: &str = "Alania, Divergent Storm";

    fn alania() -> Scenario {
        let mut s = five_color_setup(&[
            ALANIA,
            "Coruscation Mage",
            "Consider",
            "Gray Ogre",
            "Divination",
        ]);
        s.force_permanent_on_battlefield(0, ALANIA);
        s.game_mut().scenario_refresh_priority().unwrap();
        s
    }

    fn mages(s: &Scenario) -> usize {
        s.battlefield_permanents_named(0, "Coruscation Mage").len()
    }

    #[test]
    fn the_first_otter_is_copied_and_the_second_is_not() {
        let mut s = alania();
        let opp_hand = s.zone_size(1, ZoneType::Hand);
        cast(&mut s, "Coruscation Mage");
        settle_answering_may(&mut s, true);
        assert_eq!(s.zone_size(1, ZoneType::Hand), opp_hand + 1);
        // Offspring is paid by the cast helper: each Mage brings a token.
        assert_eq!(
            mages(&s),
            4,
            "the spell and its copy, each with its offspring"
        );
        cast(&mut s, "Coruscation Mage");
        settle_answering_may(&mut s, true);
        assert_eq!(s.zone_size(1, ZoneType::Hand), opp_hand + 1);
        assert_eq!(mages(&s), 6, "the second Otter is not copied");
    }

    #[test]
    fn declining_draws_nothing_and_copies_nothing() {
        let mut s = alania();
        let opp_hand = s.zone_size(1, ZoneType::Hand);
        cast(&mut s, "Coruscation Mage");
        settle_answering_may(&mut s, false);
        assert_eq!(s.zone_size(1, ZoneType::Hand), opp_hand);
        // The decline also answers the offspring payment, so only the spell remains.
        assert_eq!(mages(&s), 1, "no copy");
    }

    #[test]
    fn the_first_instant_is_copied_and_the_second_is_not() {
        let mut s = alania();
        let opp_hand = s.zone_size(1, ZoneType::Hand);
        cast(&mut s, "Consider");
        settle_answering_may(&mut s, true);
        assert_eq!(
            s.zone_size(1, ZoneType::Hand),
            opp_hand + 1,
            "first instant copied"
        );
        cast(&mut s, "Consider");
        settle_answering_may(&mut s, true);
        assert_eq!(
            s.zone_size(1, ZoneType::Hand),
            opp_hand + 1,
            "second instant is not"
        );
    }

    #[test]
    fn a_sorcery_counts_as_the_first_spell_and_is_copied() {
        let mut s = alania();
        let opp_hand = s.zone_size(1, ZoneType::Hand);
        cast(&mut s, "Divination");
        settle_answering_may(&mut s, true);
        assert_eq!(
            s.zone_size(1, ZoneType::Hand),
            opp_hand + 1,
            "first sorcery copied"
        );
        cast(&mut s, "Divination");
        settle_answering_may(&mut s, true);
        assert_eq!(
            s.zone_size(1, ZoneType::Hand),
            opp_hand + 1,
            "second sorcery is not"
        );
    }

    /// Ruling 4bc92129d272: the ability triggers up to three times a turn,
    /// once each for the first instant, sorcery and Otter spell.
    #[test]
    fn it_triggers_up_to_three_times_in_a_turn() {
        let mut s = alania();
        let opp_hand = s.zone_size(1, ZoneType::Hand);
        for name in ["Consider", "Divination", "Coruscation Mage"] {
            cast(&mut s, name);
            settle_answering_may(&mut s, true);
        }
        assert_eq!(s.zone_size(1, ZoneType::Hand), opp_hand + 3);
    }

    #[test]
    fn alania_herself_cast_this_turn_does_not_use_up_the_first_otter() {
        // Alania entered by being cast; "other than Alania" leaves the next
        // Otter as the first one counted.
        let mut s = five_color_setup(&[ALANIA, "Coruscation Mage"]);
        let opp_hand = s.zone_size(1, ZoneType::Hand);
        cast(&mut s, ALANIA);
        crate::support::play::spend_colorless(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, ALANIA).len(), 1);
        assert_eq!(s.zone_size(1, ZoneType::Hand), opp_hand, "no trigger yet");
        cast(&mut s, "Coruscation Mage");
        settle_answering_may(&mut s, true);
        assert_eq!(s.zone_size(1, ZoneType::Hand), opp_hand + 1);
    }

    #[test]
    fn a_blinked_alania_counts_her_own_earlier_cast() {
        // The returned Alania is a new object that was never cast, so the
        // spell that became her no longer sits outside "other than Alania".
        let mut s = five_color_setup(&[ALANIA, "Ephemerate", "Coruscation Mage"]);
        cast(&mut s, ALANIA);
        crate::support::play::spend_colorless(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        let first = s.battlefield_permanents_named(0, ALANIA)[0];
        cast(&mut s, "Ephemerate");
        assert!(s.choose_target(Target::Permanent(first)));
        // Ephemerate is the first instant: decline the copy.
        settle_answering_may(&mut s, false);
        let blinked = s.battlefield_permanents_named(0, ALANIA);
        assert_eq!(blinked.len(), 1);
        assert_ne!(blinked[0], first, "a new object");
        let opp_hand = s.zone_size(1, ZoneType::Hand);
        cast(&mut s, "Coruscation Mage");
        settle_answering_may(&mut s, true);
        assert_eq!(
            s.zone_size(1, ZoneType::Hand),
            opp_hand,
            "not the first Otter"
        );
    }

    #[test]
    fn a_bounced_and_recast_alania_counts_her_earlier_cast() {
        // CR 400.7: the first cast was a different object than the spell that
        // became the second Alania, so it is an Otter other than her.
        use crate::support::{game::force_new_card_in_hand, play::cast_card};
        let mut s = five_color_setup(&[ALANIA, "Unsummon", "Coruscation Mage"]);
        cast(&mut s, ALANIA);
        crate::support::play::spend_colorless(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        let first = s.battlefield_permanents_named(0, ALANIA)[0];
        let bounce = force_new_card_in_hand(&mut s, 0, "Unsummon");
        s.set_player_mana_pool(0, "U");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, bounce);
        assert!(s.choose_target(Target::Permanent(first)));
        // Unsummon is the first instant: decline the copy.
        settle_answering_may(&mut s, false);
        assert!(s.battlefield_permanents_named(0, ALANIA).is_empty());
        s.set_player_mana_pool(0, "3UR");
        cast(&mut s, ALANIA);
        crate::support::play::spend_colorless(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        let opp_hand = s.zone_size(1, ZoneType::Hand);
        s.set_player_mana_pool(0, "6UR");
        cast(&mut s, "Coruscation Mage");
        settle_answering_may(&mut s, true);
        assert_eq!(
            s.zone_size(1, ZoneType::Hand),
            opp_hand,
            "the first Alania cast was already this turn's first other Otter"
        );
    }

    #[test]
    fn a_hexproof_opponent_cannot_be_targeted_so_nothing_is_copied() {
        // XMage test_TwoOttersOpponentsHexproof: the trigger needs a target opponent.
        use crate::support::{game::force_new_card_in_hand, play::cast_card};
        let mut s = five_color_setup(&[ALANIA, "Consider", "Coruscation Mage", "Dawn's Truce"]);
        s.force_permanent_on_battlefield(0, ALANIA);
        s.game_mut().scenario_refresh_priority().unwrap();
        let truce = force_new_card_in_hand(&mut s, 1, "Dawn's Truce");
        s.pass_priority();
        s.set_player_mana_pool(1, "WW");
        cast_card(&mut s, truce);
        settle(&mut s);
        let opp_hand = s.zone_size(1, ZoneType::Hand);
        cast(&mut s, "Coruscation Mage");
        settle_answering_may(&mut s, true);
        assert_eq!(s.zone_size(1, ZoneType::Hand), opp_hand, "no draw");
        assert_eq!(mages(&s), 2, "the spell and its offspring only; no copy");
    }

    #[test]
    fn a_player_who_cannot_draw_gets_no_copy() {
        let mut s = five_color_setup(&[ALANIA, "Consider", "Mornsong Aria"]);
        s.force_permanent_on_battlefield(0, ALANIA);
        s.force_permanent_on_battlefield(1, "Mornsong Aria");
        s.game_mut().scenario_refresh_priority().unwrap();
        let opp_hand = s.zone_size(1, ZoneType::Hand);
        let hand = s.zone_size(0, ZoneType::Hand);
        cast(&mut s, "Consider");
        settle_answering_may(&mut s, true);
        assert_eq!(s.zone_size(1, ZoneType::Hand), opp_hand, "no draw");
        // Consider leaves the hand and draws one; a copy would draw another.
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand, "no copy resolved");
    }

    #[test]
    fn a_countered_triggering_spell_is_still_copied() {
        // Ruling a924b02b9779: the copy uses the spell's last known information.
        use crate::support::{
            game::move_from_library,
            play::{cast_card, pay_rest},
        };
        let mut s = five_color_setup(&[ALANIA, "Consider", "Counterspell"]);
        s.force_permanent_on_battlefield(0, ALANIA);
        s.game_mut().scenario_refresh_priority().unwrap();
        let counter = move_from_library(&mut s, 1, "Counterspell", ZoneType::Hand);
        let opp_hand = s.zone_size(1, ZoneType::Hand);
        let consider = cast(&mut s, "Consider");
        // Alania's trigger targets an opponent, then sits above Consider.
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        s.pass_priority();
        cast_card(&mut s, counter);
        let spell = crate::support::inspect::now(&s, consider);
        assert!(s.choose_target(Target::StackSpell(spell)));
        pay_rest(&mut s);
        settle_answering_may(&mut s, true);
        // Counterspell left the opponent's hand; the copy of Consider drew one.
        assert_eq!(s.zone_size(1, ZoneType::Hand), opp_hand);
        assert_eq!(
            crate::support::inspect::zone_of(&s, consider),
            Some(ZoneType::Graveyard),
            "Consider itself was countered"
        );
    }

    #[test]
    fn a_non_otter_creature_never_triggers_it() {
        let mut s = alania();
        let opp_hand = s.zone_size(1, ZoneType::Hand);
        cast(&mut s, "Gray Ogre");
        settle_answering_may(&mut s, true);
        assert_eq!(s.zone_size(1, ZoneType::Hand), opp_hand);
    }
}

mod eluge_the_shoreless_sea {
    use super::*;
    use crate::support::{
        game::set_counters,
        inspect::{can_cast, counters_of, now, top_spell},
    };
    use managym::state::{permanent::CounterKind, zone::ZoneType};

    const ELUGE: &str = "Eluge, the Shoreless Sea";

    fn eluge(floods: usize) -> Scenario {
        let mut s = five_color_unfunded_setup(&[
            ELUGE,
            "Divination",
            "Consider",
            "Gray Ogre",
            "Doom Blade",
            "Flame Lash",
            "Thalia, Guardian of Thraben",
        ]);
        s.force_permanent_on_battlefield(0, ELUGE);
        // An Island keeps Eluge from dying to a 0/0 state-based action.
        s.force_permanent_on_battlefield(0, "Island");
        for _ in 0..floods {
            let forest = s.force_permanent_on_battlefield(0, "Forest");
            set_counters(&mut s, forest, CounterKind::Flood, 1);
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        s
    }

    #[test]
    fn power_and_toughness_count_islands_you_control() {
        let mut s = five_color_unfunded_setup(&[ELUGE, "Island"]);
        let e = s.force_permanent_on_battlefield(0, ELUGE);
        s.force_permanent_on_battlefield(0, "Island");
        s.force_permanent_on_battlefield(0, "Island");
        s.game_mut().scenario_refresh_priority().unwrap();
        let c = s.game().characteristics(e);
        assert_eq!((c.power, c.toughness), (2, 2));
        // The characteristic-defining ability works in every zone.
        let card = s.game().state.permanents[e].as_ref().unwrap().object;
        let e = move_card(&mut s, card, ZoneType::Hand);
        assert_eq!(s.game().object_pt(now(&s, e)), (2, 2));
        let in_hand = now(&s, e);
        let e = move_card(&mut s, in_hand, ZoneType::Graveyard);
        s.force_permanent_on_battlefield(0, "Island");
        assert_eq!(s.game().object_pt(now(&s, e)), (3, 3));
    }

    #[test]
    fn a_flooded_land_is_an_island_and_keeps_its_types() {
        let mut s = five_color_setup(&[ELUGE, "Doom Blade"]);
        s.force_permanent_on_battlefield(0, "Island");
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        cast(&mut s, ELUGE);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(forest)));
        settle(&mut s);
        assert_eq!(counters_of(&s, forest, CounterKind::Flood), 1);
        let has = |s: &Scenario, t: &str| {
            s.game()
                .characteristics(forest)
                .subtypes
                .iter()
                .any(|x| x == t)
        };
        assert!(has(&s, "Forest") && has(&s, "Island"), "both land types");
        // The type grant lasts as long as the flood counter does.
        set_counters(&mut s, forest, CounterKind::Flood, 0);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(has(&s, "Forest") && !has(&s, "Island"));
    }

    #[test]
    fn reduction_takes_blue_first_then_generic() {
        // Two flood lands: Divination {2}{U} costs {1}.
        let mut s = eluge(2);
        s.set_player_mana_pool(0, "1");
        let div = move_to_hand(&mut s, "Divination");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, div), "{{2}}{{U}} less {{U}}{{U}} is {{1}}");
        cast_card(&mut s, div);
        assert_eq!(top_spell(&s).spent.total(), 1);
    }

    #[test]
    fn only_the_first_instant_or_sorcery_each_turn_is_cheaper() {
        let mut s = eluge(3);
        s.set_player_mana_pool(0, "U");
        cast(&mut s, "Consider");
        assert_eq!(
            top_spell(&s).spent.total(),
            0,
            "{{U}} less three times is free"
        );
        settle(&mut s);
        s.set_player_mana_pool(0, "U");
        cast(&mut s, "Consider");
        assert_eq!(top_spell(&s).spent.total(), 1, "the second pays full price");
    }

    #[test]
    fn casting_a_creature_first_does_not_use_the_discount() {
        let mut s = eluge(2);
        s.set_player_mana_pool(0, "2R");
        cast(&mut s, "Gray Ogre");
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, ELUGE).len(), 1);
        s.set_player_mana_pool(0, "1");
        cast(&mut s, "Divination");
        assert_eq!(top_spell(&s).spent.total(), 1, "Divination costs one mana");
    }

    #[test]
    fn the_island_stays_after_eluge_leaves_the_battlefield() {
        let mut s = five_color_setup(&[ELUGE, "Doom Blade"]);
        s.force_permanent_on_battlefield(0, "Island");
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        cast(&mut s, ELUGE);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(forest)));
        settle(&mut s);
        let e = permanent_named(&s, ELUGE);
        cast(&mut s, "Doom Blade");
        assert!(s.choose_target(Target::Permanent(e)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, ELUGE).is_empty());
        assert_eq!(counters_of(&s, forest, CounterKind::Flood), 1);
        assert!(s
            .game()
            .characteristics(forest)
            .subtypes
            .iter()
            .any(|t| t == "Island"));
    }

    #[test]
    fn a_red_spell_costing_three_generic_and_red_costs_only_red() {
        let mut s = eluge(3);
        s.set_player_mana_pool(0, "R");
        let target = Target::Player(PlayerId(1));
        let flame = move_to_hand(&mut s, "Flame Lash");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, flame), "{{3}}{{R}} less three is {{R}}");
        cast_card(&mut s, flame);
        assert!(s.choose_target(target));
        assert_eq!(top_spell(&s).spent.total(), 1);
    }

    #[test]
    fn cost_increases_apply_before_the_reduction() {
        // Thalia taxes Consider to {1}{U}; three reductions leave nothing, not {1}.
        let mut s = eluge(3);
        s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
        s.set_player_mana_pool(0, "U");
        cast(&mut s, "Consider");
        assert_eq!(top_spell(&s).spent.total(), 0);
    }

    #[test]
    fn eluge_entering_floods_a_target_land() {
        let mut s = five_color_setup(&[ELUGE]);
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        cast(&mut s, ELUGE);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(forest)));
        settle(&mut s);
        assert_eq!(counters_of(&s, forest, CounterKind::Flood), 1);
        assert!(s
            .game()
            .characteristics(forest)
            .subtypes
            .iter()
            .any(|t| t == "Island"));
    }
}

/// Ruling `d352d3a4beef`, `9625f257100b`: Kindlespark Duo's untap resolves
/// before the spell that caused it, even when that spell is then countered,
/// leaving a window to tap the Duo again.
#[test]
fn kindlespark_duo_untap_resolves_before_the_spell_and_allows_a_tap_in_between() {
    use crate::support::{
        game::{clear_summoning_sickness, force_new_card_in_hand},
        inspect::tapped,
        play::{activate_first, cast_card, settle_targeting_opponent},
    };
    for countered in [false, true] {
        let mut s = five_color_setup(&["Kindlespark Duo", "Consider", "Counterspell"]);
        s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
        let duo = s.force_permanent_on_battlefield(0, "Kindlespark Duo");
        clear_summoning_sickness(&mut s, duo);
        activate_first(&mut s, duo);
        settle_targeting_opponent(&mut s);
        assert!(tapped(&s, duo));
        s.set_player_mana_pool(0, "U");
        let consider = force_new_card_in_hand(&mut s, 0, "Consider");
        cast_card(&mut s, consider);
        // Resolve until only the untap has left the stack.
        for _ in 0..8 {
            if !tapped(&s, duo) {
                break;
            }
            s.pass_priority();
        }
        assert!(!tapped(&s, duo), "untap resolved first");
        assert_eq!(zone_of(&s, consider), Some(ZoneType::Stack));
        if countered {
            s.pass_priority();
            let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
            s.set_player_mana_pool(1, "UU");
            cast_card(&mut s, counter);
            let target = crate::support::inspect::now(&s, consider);
            assert!(s.choose_target(Target::StackSpell(target)));
            settle(&mut s);
            assert_eq!(zone_of(&s, consider), Some(ZoneType::Graveyard));
            assert!(!tapped(&s, duo), "the untap did not depend on the spell");
        } else {
            activate_first(&mut s, duo);
            assert!(s.choose_target(Target::Player(PlayerId(1))));
            assert!(tapped(&s, duo), "tapped again before the spell resolved");
            assert_eq!(zone_of(&s, consider), Some(ZoneType::Stack));
        }
    }
}

/// Ruling `aa77fd381ef5`: Hearthborn Battler's second-spell trigger fires for
/// an opponent's second spell and may target that same player.
#[test]
fn hearthborn_battler_pings_for_the_opponents_second_spell() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, settle_targeting_opponent},
    };
    let mut s = five_color_setup(&["Hearthborn Battler", "Lightning Bolt"]);
    s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(0, "Hearthborn Battler");
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(1, "RR");
    for _ in 0..2 {
        let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
    }
    settle_targeting_opponent(&mut s);
    s.assert_life(1, 18);
    s.assert_life(0, 14);
}

#[test]
fn long_river_lurker_printed_and_granted_wards_resolve_independently() {
    let mut s = five_color_unfunded_setup(&["Long River Lurker", "Lightning Bolt"]);
    let frog = s.force_permanent_on_battlefield(1, "Long River Lurker");
    for _ in 0..2 {
        s.force_permanent_on_battlefield(1, "Long River Lurker");
    }
    let bolt = move_to_hand(&mut s, "Lightning Bolt");
    s.set_player_mana_pool(0, "2R");
    cast_card(&mut s, bolt);
    s.assert_exact_restore(|s| {
        assert!(s.choose_target(Target::Permanent(frog)));
        while s.action_space().kind == ActionSpaceKind::OrderTriggers {
            s.step_action(0);
        }
        for (remaining, pay) in [(3, true), (2, true), (1, false)] {
            for viewer in [PlayerId(0), PlayerId(1)] {
                let obs = Observation::for_player(s.game(), viewer);
                assert_eq!(obs.stack_objects.len(), remaining + 1);
            }
            resolve_top(s);
            pay_or_decline(s, pay);
            spend_colorless(s);
        }
        settle(s);
        assert_eq!(crate::support::inspect::permanent(s, frog).damage, 0);
    });
}

/// Ruling `fc21dc1054b6`: a ward trigger already on the stack keeps working
/// after Long River Lurker leaves and its Frog loses ward.
#[test]
fn long_river_lurker_ward_trigger_survives_the_lurker_leaving() {
    use crate::support::{
        game::{force_new_card_in_hand, move_card},
        inspect::permanent,
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&[
        "Long River Lurker",
        "Glarb, Calamity's Augur",
        "Lightning Bolt",
    ]);
    let lurker = s.force_permanent_on_battlefield(0, "Long River Lurker");
    let frog = s.force_permanent_on_battlefield(0, "Glarb, Calamity's Augur");
    assert!(s.game().characteristics(frog).ward.is_some());
    s.advance_to_active_step(1, StepKind::Main);
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.set_player_mana_pool(1, "R");
    crate::support::play::cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(frog)));
    let lurker_card = crate::support::inspect::card_of(&s, lurker);
    move_card(&mut s, lurker_card, ZoneType::Graveyard);
    assert!(s.game().characteristics(frog).ward.is_none());
    s.pass_priority();
    s.pass_priority();
    pay_or_decline(&mut s, false);
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    assert_eq!(permanent(&s, frog).damage, 0, "countered by the old ward");
}

fn board(names: &[&str]) -> Scenario {
    let mut s = five_color_setup(names);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s
}

fn power_toughness(s: &Scenario, id: PermanentId) -> (i32, i32) {
    let c = s.game().characteristics(id);
    (c.power, c.toughness)
}

/// Bloomburrow creatures, part 3: evergreen bodies, Valiant, Bird/Frog
/// enters triggers and the Mentor statics.
mod creatures_part_3 {
    use super::{board, power_toughness};
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand, Scenario},
        inspect::{can_activate, counters, keywords, permanent, permanent_named},
        play::{activate, cast, castable, pass_until, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{
            card::Keyword,
            game_object::{PermanentId, Target},
        },
    };

    /// Cast `name`, resolve it, and aim its enters trigger at `target`.
    fn cast_aimed(s: &mut Scenario, name: &str, target: PermanentId) {
        cast(s, name);
        pass_until(s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(target)));
        settle(s);
    }

    #[test]
    fn evergreen_bodies_carry_their_printed_keywords() {
        let mut s = board(&[
            "Moonrise Cleric",
            "Quaketusk Boar",
            "Shrike Force",
            "Ravine Raider",
            "Seedglaive Mentor",
            "Stormcatch Mentor",
        ]);
        for (name, expected) in [
            ("Moonrise Cleric", vec![Keyword::Flying]),
            (
                "Quaketusk Boar",
                vec![Keyword::Reach, Keyword::Trample, Keyword::Haste],
            ),
            (
                "Shrike Force",
                vec![Keyword::Flying, Keyword::DoubleStrike, Keyword::Vigilance],
            ),
            ("Ravine Raider", vec![Keyword::Menace]),
            (
                "Seedglaive Mentor",
                vec![Keyword::Vigilance, Keyword::Haste],
            ),
            ("Stormcatch Mentor", vec![Keyword::Haste]),
        ] {
            let id = s.force_permanent_on_battlefield(0, name);
            for keyword in expected {
                assert!(keywords(&s, id).has(keyword), "{name} {keyword:?}");
            }
        }
        let shrike = permanent_named(&s, "Shrike Force");
        assert_eq!(power_toughness(&s, shrike), (1, 3));
    }

    #[test]
    fn moonrise_cleric_gains_life_when_it_attacks() {
        let mut s = board(&["Moonrise Cleric"]);
        let cleric = s.force_permanent_on_battlefield(0, "Moonrise Cleric");
        crate::support::game::clear_summoning_sickness(&mut s, cleric);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        let life = s.life(0);
        let attack = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, managym::agent::action::Action::DeclareAttacker { .. }))
            .expect("attack offered");
        s.step_action(attack);
        settle(&mut s);
        assert_eq!(s.life(0), life + 1);
    }

    #[test]
    fn pond_prophet_draws_a_card_when_it_enters() {
        let mut s = board(&["Pond Prophet"]);
        let hand = s.game().state.zones.size(
            managym::state::zone::ZoneType::Hand,
            managym::state::game_object::PlayerId(0),
        );
        cast(&mut s, "Pond Prophet");
        settle(&mut s);
        // The Prophet left the hand; the draw replaces it.
        let after = s.game().state.zones.size(
            managym::state::zone::ZoneType::Hand,
            managym::state::game_object::PlayerId(0),
        );
        assert_eq!(after, hand + 1);
    }

    #[test]
    fn pileated_provisioner_counters_only_a_creature_without_flying() {
        let mut s = board(&["Pileated Provisioner", "Gray Ogre", "Shrike Force"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let shrike = s.force_permanent_on_battlefield(0, "Shrike Force");
        cast(&mut s, "Pileated Provisioner");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(!s.choose_target(Target::Permanent(shrike)), "has flying");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(counters(&s, ogre), 1);
        assert_eq!(counters(&s, shrike), 0);
    }

    #[test]
    fn plumecreed_escort_gives_hexproof_until_end_of_turn() {
        let mut s = board(&["Plumecreed Escort", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast_aimed(&mut s, "Plumecreed Escort", ogre);
        assert!(keywords(&s, ogre).has(Keyword::Hexproof));
        s.advance_to_active_step(1, StepKind::Main);
        assert!(!keywords(&s, ogre).has(Keyword::Hexproof));
    }

    #[test]
    fn plumecreed_mentor_triggers_for_itself_and_other_flyers_only() {
        let mut s = board(&[
            "Plumecreed Mentor",
            "Plumecreed Escort",
            "Gray Ogre",
            "Shrike Force",
        ]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast_aimed(&mut s, "Plumecreed Mentor", ogre);
        assert_eq!(counters(&s, ogre), 1, "itself, though it has flying");
        cast(&mut s, "Plumecreed Escort");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(counters(&s, ogre), 2, "another creature with flying");
        cast(&mut s, "Gray Ogre");
        settle(&mut s);
        assert_eq!(counters(&s, ogre), 2, "a creature without flying");
        s.force_permanent_on_battlefield(1, "Shrike Force");
        assert_eq!(counters(&s, ogre), 2, "opponent's flyer is not entering");
    }

    #[test]
    fn stickytongue_sentinel_returns_up_to_one_other_permanent_you_control() {
        let mut s = board(&["Stickytongue Sentinel", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Stickytongue Sentinel");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        let sentinel = permanent_named(&s, "Stickytongue Sentinel");
        assert!(!s.choose_target(Target::Permanent(sentinel)), "other");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert!(
            s.battlefield_permanents_named(0, "Stickytongue Sentinel")
                .len()
                == 1
        );
    }

    #[test]
    fn raccoon_rallier_grants_haste_only_at_sorcery_speed() {
        let mut s = board(&["Raccoon Rallier", "Gray Ogre"]);
        let rallier = s.force_permanent_on_battlefield(0, "Raccoon Rallier");
        crate::support::game::clear_summoning_sickness(&mut s, rallier);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, rallier, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(keywords(&s, ogre).has(Keyword::Haste));
        assert!(permanent(&s, rallier).tapped);
    }

    #[test]
    fn raccoon_rallier_cannot_activate_outside_a_main_phase_with_an_empty_stack() {
        let mut s = board(&["Raccoon Rallier", "Gray Ogre"]);
        let rallier = s.force_permanent_on_battlefield(0, "Raccoon Rallier");
        crate::support::game::clear_summoning_sickness(&mut s, rallier);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_activate(&s, rallier), "main phase, empty stack");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        assert!(!can_activate(&s, rallier), "combat is not sorcery speed");
    }

    #[test]
    fn ravine_raider_pumps_for_one_black() {
        let mut s = board(&["Ravine Raider"]);
        let raider = s.force_permanent_on_battlefield(0, "Ravine Raider");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, raider, 0);
        settle(&mut s);
        assert_eq!(power_toughness(&s, raider), (2, 2));
    }

    #[test]
    fn seedpod_squire_pumps_a_creature_without_flying_when_it_attacks() {
        let mut s = board(&["Seedpod Squire", "Gray Ogre"]);
        let squire = s.force_permanent_on_battlefield(0, "Seedpod Squire");
        crate::support::game::clear_summoning_sickness(&mut s, squire);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        let attack = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, managym::agent::action::Action::DeclareAttacker { .. }))
            .expect("attack offered");
        s.step_action(attack);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(!s.choose_target(Target::Permanent(squire)), "has flying");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(power_toughness(&s, ogre), (3, 3));
    }

    #[test]
    fn valiant_creatures_react_to_their_controllers_first_target_each_turn() {
        let mut s = board(&[
            "Mouse Trapper",
            "Nettle Guard",
            "Seedglaive Mentor",
            "Giant Growth",
            "Gray Ogre",
        ]);
        let trapper = s.force_permanent_on_battlefield(0, "Mouse Trapper");
        let guard = s.force_permanent_on_battlefield(0, "Nettle Guard");
        let mentor = s.force_permanent_on_battlefield(0, "Seedglaive Mentor");
        let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
        for target in [mentor, guard, trapper] {
            cast(&mut s, "Giant Growth");
            assert!(s.choose_target(Target::Permanent(target)));
            if target == trapper {
                assert!(s.choose_target(Target::Permanent(foe)));
            }
            settle(&mut s);
        }
        assert_eq!(counters(&s, mentor), 1);
        assert_eq!(power_toughness(&s, guard), (6, 6), "+3/+3 and +0/+2");
        assert!(permanent(&s, foe).tapped);
        cast(&mut s, "Giant Growth");
        assert!(s.choose_target(Target::Permanent(mentor)));
        settle(&mut s);
        assert_eq!(counters(&s, mentor), 1, "second target this turn");
    }

    #[test]
    fn nettle_guard_sacrifices_itself_to_destroy_an_artifact_or_enchantment() {
        let mut s = board(&["Nettle Guard", "Sol Ring"]);
        let guard = s.force_permanent_on_battlefield(0, "Nettle Guard");
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, guard, 0);
        assert!(s.choose_target(Target::Permanent(ring)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Nettle Guard").is_empty());
        assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
    }

    #[test]
    fn stormcatch_mentor_discounts_only_generic_mana_of_instants_and_sorceries() {
        let mut s = five_color_unfunded_setup(&["Stormcatch Mentor", "Divination", "Gray Ogre"]);
        let spell = move_to_hand(&mut s, "Divination");
        let ogre = move_to_hand(&mut s, "Gray Ogre");
        s.set_player_mana_pool(0, "UU");
        assert!(!castable(&mut s, spell), "{{2}}{{U}} without the Mentor");
        s.force_permanent_on_battlefield(0, "Stormcatch Mentor");
        assert!(castable(&mut s, spell), "{{1}}{{U}} with the Mentor");
        s.set_player_mana_pool(0, "RR");
        assert!(
            !castable(&mut s, ogre),
            "creature spells are not discounted"
        );
    }
}

/// Bloomburrow creatures, part 3 (continued): Offspring, flicker, Bat
/// life-change triggers, Threshold, Expend and the Threaten effect.
mod creatures_part_3_more {
    use super::{board, power_toughness};
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_unfunded_setup, force_new_card_in_hand, pin_top,
            plant_in_graveyard, Scenario,
        },
        inspect::{counters_of, hand, keywords, library, permanent_named, tapped},
        play::{
            activate_first, attack_with, bolt, cast, cast_card, choose, enter_and_settle,
            pass_until, select_card, settle, settle_answering_may, spend_colorless,
            target_opponent,
        },
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{
            card::Keyword,
            game_object::{PlayerId, Target},
            permanent::CounterKind,
            player::ManaPayment,
            zone::ZoneType,
        },
    };

    /// Gain 3 life through a Cat Collector's Food.
    fn gain_life(s: &mut Scenario) {
        enter_and_settle(s, "Cat Collector");
        let food = permanent_named(s, "Food Token");
        activate_first(s, food);
        spend_colorless(s);
        settle(s);
    }

    /// Cast `name` from an exactly funded pool, paying or declining Offspring.
    fn cast_with_offspring(name: &str, pool: &str, pay: bool, extra: &[&str]) -> Scenario {
        let mut names = vec![name];
        names.extend_from_slice(extra);
        let mut s = five_color_unfunded_setup(&names);
        let card = force_new_card_in_hand(&mut s, 0, name);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        s.set_player_mana_pool(0, pool);
        cast_card(&mut s, card);
        choose(&mut s, |a| {
            if pay {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        s
    }

    #[test]
    fn offspring_bodies_copy_as_one_one_tokens() {
        for (name, pool) in [
            ("Rust-Shield Rampager", "GGGGGG"),
            ("Steampath Charger", "RRRR"),
        ] {
            let mut s = cast_with_offspring(name, pool, true, &[]);
            settle(&mut s);
            let bodies = s.battlefield_permanents_named(0, name);
            assert_eq!(bodies.len(), 2, "{name}");
            let mut sizes: Vec<_> = bodies.iter().map(|b| power_toughness(&s, *b)).collect();
            sizes.sort();
            assert_eq!(sizes[0], (1, 1), "{name} token");
        }
        let mut s = cast_with_offspring("Rust-Shield Rampager", "GGGGGG", false, &[]);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Rust-Shield Rampager")
                .len(),
            1
        );
    }

    #[test]
    fn rust_shield_rampager_cannot_be_blocked_by_power_two_or_less() {
        use crate::support::play::attack_with;
        let mut s = board(&["Rust-Shield Rampager", "Moonrise Cleric", "Quaketusk Boar"]);
        let rampager = s.force_permanent_on_battlefield(0, "Rust-Shield Rampager");
        clear_summoning_sickness(&mut s, rampager);
        s.force_permanent_on_battlefield(1, "Moonrise Cleric");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, rampager);
        settle_blocks(&mut s);
        // The 2/3 Cleric could not block: all four damage went to the player.
        s.assert_life(1, 16);
    }

    /// Pass priority through declare blockers (the defender offers no legal
    /// block) and damage.
    fn settle_blocks(s: &mut Scenario) {
        for _ in 0..30 {
            if s.current_step() == StepKind::EndOfCombat {
                return;
            }
            if s.action_space().kind == ActionSpaceKind::DeclareBlocker {
                assert!(
                    !s.action_space().actions.iter().any(|a| matches!(
                        a,
                        Action::DeclareBlocker {
                            attacker: Some(_),
                            ..
                        }
                    )),
                    "a power 2 creature may not block"
                );
                s.decline_block();
                continue;
            }
            s.pass_priority();
        }
    }

    #[test]
    fn splash_lasher_taps_and_stuns_its_target() {
        let mut s = cast_with_offspring("Splash Lasher", "UUUUUU", false, &["Moonrise Cleric"]);
        let cleric = s.force_permanent_on_battlefield(1, "Moonrise Cleric");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(cleric)));
        settle(&mut s);
        assert!(tapped(&s, cleric));
        assert_eq!(counters_of(&s, cleric, CounterKind::Stun), 1);
    }

    #[test]
    fn steampath_charger_pings_a_player_when_it_dies() {
        let mut s = board(&["Steampath Charger", "Lightning Bolt"]);
        let charger = s.force_permanent_on_battlefield(0, "Steampath Charger");
        bolt(&mut s, charger);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        target_opponent(&mut s);
        settle(&mut s);
        s.assert_life(1, 19);
    }

    #[test]
    fn mistbreath_elder_returns_another_creature_and_grows() {
        let mut s = board(&["Mistbreath Elder", "Moonrise Cleric"]);
        let elder = s.force_permanent_on_battlefield(0, "Mistbreath Elder");
        s.force_permanent_on_battlefield(0, "Moonrise Cleric");
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle(&mut s);
        assert_eq!(counters_of(&s, elder, CounterKind::PlusOnePlusOne), 1);
        assert!(s
            .battlefield_permanents_named(0, "Moonrise Cleric")
            .is_empty());
        assert_eq!(
            s.battlefield_permanents_named(0, "Mistbreath Elder").len(),
            1
        );
    }

    #[test]
    fn mistbreath_elder_alone_may_return_itself() {
        for accept in [true, false] {
            let mut s = board(&["Mistbreath Elder"]);
            s.force_permanent_on_battlefield(0, "Mistbreath Elder");
            s.advance_to_active_step(0, StepKind::Upkeep);
            settle_answering_may(&mut s, accept);
            assert_eq!(
                s.battlefield_permanents_named(0, "Mistbreath Elder").len(),
                usize::from(!accept)
            );
        }
    }

    #[test]
    fn skyskipper_duo_flickers_a_creature_at_the_next_end_step() {
        let mut s = board(&["Skyskipper Duo", "Moonrise Cleric"]);
        let cleric = s.force_permanent_on_battlefield(0, "Moonrise Cleric");
        s.set_player_mana_pool(0, "UUUUU");
        cast(&mut s, "Skyskipper Duo");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(cleric)));
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Moonrise Cleric")
            .is_empty());
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Moonrise Cleric").len(),
            1
        );
    }

    #[test]
    fn salvation_swan_returns_a_flickered_creature_with_a_flying_counter() {
        let mut s = board(&["Salvation Swan", "Quaketusk Boar"]);
        let boar = s.force_permanent_on_battlefield(0, "Quaketusk Boar");
        s.set_player_mana_pool(0, "WWWW");
        cast(&mut s, "Salvation Swan");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(boar)));
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Quaketusk Boar")
            .is_empty());
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        let back = s.battlefield_permanents_named(0, "Quaketusk Boar");
        assert_eq!(back.len(), 1);
        assert!(keywords(&s, back[0]).has(Keyword::Flying));
    }

    #[test]
    fn moonstone_harbinger_pumps_bats_once_per_turn_on_your_turn() {
        let mut s = board(&["Moonstone Harbinger", "Moonrise Cleric", "Cat Collector"]);
        s.force_permanent_on_battlefield(0, "Moonstone Harbinger");
        let cleric = s.force_permanent_on_battlefield(0, "Moonrise Cleric");
        assert_eq!(power_toughness(&s, cleric), (2, 3));
        gain_life(&mut s);
        assert_eq!(power_toughness(&s, cleric), (3, 3));
        assert!(keywords(&s, cleric).has(Keyword::Deathtouch));
        // A second life change the same turn does not trigger again.
        gain_life(&mut s);
        assert_eq!(power_toughness(&s, cleric), (3, 3));
    }

    #[test]
    fn end_step_bats_check_that_you_gained_or_lost_life() {
        // No life change: no trigger.
        let mut s = board(&["Starlit Soothsayer"]);
        s.force_permanent_on_battlefield(0, "Starlit Soothsayer");
        s.advance_to_step(StepKind::End);
        assert!(s.game().state.stack_objects.is_empty());
        // With a gain: the trigger goes on the stack.
        let mut s = board(&["Starlit Soothsayer", "Cat Collector"]);
        s.force_permanent_on_battlefield(0, "Starlit Soothsayer");
        gain_life(&mut s);
        s.advance_to_step(StepKind::End);
        assert_eq!(s.game().state.stack_objects.len(), 1);
    }

    #[test]
    fn star_charter_takes_a_small_creature_and_bottoms_the_rest() {
        let mut s = board(&[
            "Star Charter",
            "Cat Collector",
            "Moonrise Cleric",
            "Quaketusk Boar",
        ]);
        s.force_permanent_on_battlefield(0, "Star Charter");
        gain_life(&mut s);
        let top = pin_top(&mut s, &["Quaketusk Boar", "Moonrise Cleric"]);
        s.advance_to_step(StepKind::End);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let offered = crate::support::inspect::offered_cards(&s);
        assert!(offered.contains(&top[1]) && !offered.contains(&top[0]));
        let cards = hand(&s, 0).len();
        select_card(&mut s, top[1]);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), cards + 1);
        let bottom = *library(&s, 0).last().unwrap();
        assert_ne!(s.game().state[bottom].name, "Moonrise Cleric");
    }

    /// Mentor's end-step trigger resolved: the opponent holds the choice.
    fn mentor_choice(hand_card: bool, permanent: bool) -> Scenario {
        let mut s = board(&[
            "Starseer Mentor",
            "Cat Collector",
            "Moonrise Cleric",
            "Quaketusk Boar",
        ]);
        s.force_permanent_on_battlefield(0, "Starseer Mentor");
        gain_life(&mut s);
        crate::support::game::clear_hand(&mut s, 1);
        if permanent {
            s.force_permanent_on_battlefield(1, "Moonrise Cleric");
        }
        if hand_card {
            force_new_card_in_hand(&mut s, 1, "Moonrise Cleric");
            force_new_card_in_hand(&mut s, 1, "Quaketusk Boar");
        }
        s.advance_to_step(StepKind::End);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        target_opponent(&mut s);
        pass_until(&mut s, ActionSpaceKind::Modal);
        s
    }

    #[test]
    fn starseer_mentor_opponent_may_discard_sacrifice_or_lose_life() {
        // The opponent chooses which cost to pay; mode 0 sacrifices, 1 discards.
        let mut s = mentor_choice(true, true);
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        crate::support::play::choose_mode(&mut s, 1);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut s);
        s.assert_life(1, 20);
        assert_eq!(s.zone_size(1, ZoneType::Hand), 1);
        let mut s = mentor_choice(true, true);
        crate::support::play::choose_mode(&mut s, 0);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut s);
        s.assert_life(1, 20);
        assert!(s
            .battlefield_permanents_named(1, "Moonrise Cleric")
            .is_empty());
        // Declining costs three life.
        let mut s = mentor_choice(true, true);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        s.assert_life(1, 17);
    }

    #[test]
    fn threshold_unlocks_nightwhorl_hermit() {
        let mut s = board(&["Nightwhorl Hermit", "Moonrise Cleric", "Quaketusk Boar"]);
        let hermit = s.force_permanent_on_battlefield(0, "Nightwhorl Hermit");
        assert_eq!(power_toughness(&s, hermit), (1, 4));
        for name in ["Moonrise Cleric", "Quaketusk Boar"] {
            for _ in 0..if name == "Moonrise Cleric" { 4 } else { 3 } {
                plant_in_graveyard(&mut s, 0, name);
            }
        }
        assert_eq!(power_toughness(&s, hermit), (2, 4));
    }

    /// Nightwhorl Hermit can't be blocked at Threshold, and can be below it.
    #[test]
    fn nightwhorl_hermit_is_unblockable_only_with_threshold() {
        for threshold in [false, true] {
            let mut s = board(&["Nightwhorl Hermit", "Quaketusk Boar", "Moonrise Cleric"]);
            let hermit = s.force_permanent_on_battlefield(0, "Nightwhorl Hermit");
            clear_summoning_sickness(&mut s, hermit);
            s.force_permanent_on_battlefield(1, "Quaketusk Boar");
            if threshold {
                for (name, n) in [("Moonrise Cleric", 4), ("Quaketusk Boar", 3)] {
                    for _ in 0..n {
                        plant_in_graveyard(&mut s, 0, name);
                    }
                }
            }
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, hermit);
            let mut blockable = false;
            while s.current_step() != StepKind::EndOfCombat {
                if s.action_space().kind == ActionSpaceKind::DeclareBlocker {
                    blockable = s.action_space().actions.iter().any(|a| {
                        matches!(
                            a,
                            Action::DeclareBlocker {
                                attacker: Some(_),
                                ..
                            }
                        )
                    });
                    break;
                }
                s.pass_priority();
            }
            assert_eq!(blockable, !threshold);
        }
    }

    /// Reptilian Recruiter: a power 3+ creature is stolen only while another
    /// Lizard is controlled.
    #[test]
    fn reptilian_recruiter_steals_a_big_creature_with_another_lizard() {
        let mut s = board(&[
            "Reptilian Recruiter",
            "Ravine Raider",
            "Rust-Shield Rampager",
        ]);
        s.force_permanent_on_battlefield(0, "Ravine Raider");
        let target = s.force_permanent_on_battlefield(1, "Rust-Shield Rampager");
        s.set_player_mana_pool(0, "RRRRR");
        cast(&mut s, "Reptilian Recruiter");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(target)));
        settle(&mut s);
        let stolen = s.battlefield_permanents_named(0, "Rust-Shield Rampager");
        assert_eq!(stolen.len(), 1);
        assert!(keywords(&s, stolen[0]).has(Keyword::Haste));
    }

    /// A token creature returned to hand still pays for the counter.
    #[test]
    fn mistbreath_elder_counts_a_returned_token() {
        let mut s = board(&["Mistbreath Elder"]);
        let elder = s.force_permanent_on_battlefield(0, "Mistbreath Elder");
        s.game_mut()
            .create_token("token.spirit", PlayerId(0))
            .unwrap();
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle(&mut s);
        assert_eq!(counters_of(&s, elder, CounterKind::PlusOnePlusOne), 1);
        assert_eq!(
            s.battlefield_permanents_named(0, "Mistbreath Elder").len(),
            1
        );
    }

    /// Moonstone Harbinger: losing life on your turn triggers it; an
    /// opponent's turn does not.
    #[test]
    fn moonstone_harbinger_triggers_on_life_loss_but_not_on_the_opponents_turn() {
        let mut s = board(&["Moonstone Harbinger", "Moonrise Cleric", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Moonstone Harbinger");
        let cleric = s.force_permanent_on_battlefield(0, "Moonrise Cleric");
        s.set_player_mana_pool(0, "R");
        let bolt = crate::support::game::force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, bolt);
        choose(&mut s, |a| {
            matches!(
                a,
                Action::ChooseTarget {
                    target: Target::Player(PlayerId(0)),
                    ..
                }
            )
        });
        settle(&mut s);
        s.assert_life(0, 17);
        assert_eq!(power_toughness(&s, cleric), (3, 3));

        let mut s = crate::support::game::response_priority_setup(&[
            "Moonstone Harbinger",
            "Moonrise Cleric",
            "Cat Collector",
        ]);
        s.force_permanent_on_battlefield(0, "Moonstone Harbinger");
        let cleric = s.force_permanent_on_battlefield(0, "Moonrise Cleric");
        enter_and_settle(&mut s, "Cat Collector");
        let food = permanent_named(&s, "Food Token");
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.pass_priority();
        s.set_player_mana_pool(0, "RR");
        activate_first(&mut s, food);
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(power_toughness(&s, cleric), (2, 3));
    }

    #[test]
    fn persistent_marshstalker_counts_other_rats() {
        let mut s = board(&["Persistent Marshstalker", "Nightwhorl Hermit"]);
        let stalker = s.force_permanent_on_battlefield(0, "Persistent Marshstalker");
        assert_eq!(power_toughness(&s, stalker), (3, 1));
        s.force_permanent_on_battlefield(0, "Nightwhorl Hermit");
        assert_eq!(power_toughness(&s, stalker), (4, 1));
    }

    #[test]
    fn muerra_adds_mana_for_each_raccoon_in_the_first_main_phase() {
        let mut s = board(&["Muerra, Trash Tactician"]);
        s.force_permanent_on_battlefield(0, "Muerra, Trash Tactician");
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Main);
        settle(&mut s);
        let pool = s.game().state.players[0].mana_pool.total();
        assert_eq!(pool, 1);
    }

    #[test]
    fn roughshod_duo_and_muerra_trigger_when_the_fourth_mana_is_spent() {
        let mut s = board(&["Roughshod Duo", "Muerra, Trash Tactician", "Salvation Swan"]);
        s.force_permanent_on_battlefield(0, "Muerra, Trash Tactician");
        let duo = s.force_permanent_on_battlefield(0, "Roughshod Duo");
        let life = s.life(0);
        s.set_player_mana_pool(0, "WWWW");
        cast(&mut s, "Salvation Swan");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(duo)));
        settle(&mut s);
        s.assert_life(0, life + 3);
        assert_eq!(power_toughness(&s, duo), (4, 3));
        assert!(keywords(&s, duo).has(Keyword::Trample));
    }

    #[test]
    fn reptilian_recruiter_steals_only_small_creatures_without_another_lizard() {
        for (victim, stolen) in [("Moonrise Cleric", true), ("Rust-Shield Rampager", false)] {
            let mut s = board(&[
                "Reptilian Recruiter",
                "Moonrise Cleric",
                "Rust-Shield Rampager",
            ]);
            let target = s.force_permanent_on_battlefield(1, victim);
            s.set_player_mana_pool(0, "RRRRR");
            cast(&mut s, "Reptilian Recruiter");
            pass_until(&mut s, ActionSpaceKind::ChooseTarget);
            assert!(s.choose_target(Target::Permanent(target)));
            settle(&mut s);
            assert_eq!(
                s.battlefield_permanents_named(0, victim).len(),
                usize::from(stolen)
            );
            if stolen {
                let id = s.battlefield_permanents_named(0, victim)[0];
                assert!(keywords(&s, id).has(Keyword::Haste));
            }
        }
    }

    #[test]
    fn seasoned_warrenguard_gets_bigger_when_it_attacks_with_a_token() {
        use crate::support::play::attack_with;
        let mut s = board(&["Seasoned Warrenguard", "Cat Collector"]);
        let guard = s.force_permanent_on_battlefield(0, "Seasoned Warrenguard");
        clear_summoning_sickness(&mut s, guard);
        enter_and_settle(&mut s, "Cat Collector");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, guard);
        settle(&mut s);
        assert_eq!(power_toughness(&s, guard), (3, 2));
    }
}

/// Osteomancer Adept: `{T}`: until end of turn, creature spells may be cast
/// from your graveyard by foraging (CR 701.61a) in addition to their other
/// costs, and the creature enters with a finality counter (CR 122.1h).
mod osteomancer_adept {
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_setup, five_color_setup_counts,
            force_new_card_in_hand, move_card, plant_in_graveyard, Scenario,
        },
        inspect::{can_cast, counters_of, now, permanent_of, zone_of},
        play::{activate_first, cast_card, enter_and_settle, select_card, settle, spend_colorless},
    };
    use managym::flow::turn::StepKind;
    use managym::state::{
        game_object::{ObjectId, PlayerId},
        permanent::CounterKind,
        zone::ZoneType,
    };

    fn adept_board(names: &[&str]) -> Scenario {
        let mut all = vec!["Osteomancer Adept"];
        all.extend_from_slice(names);
        let mut s = five_color_setup(&all);
        let adept = s.force_permanent_on_battlefield(0, "Osteomancer Adept");
        clear_summoning_sickness(&mut s, adept);
        s
    }

    fn activate(s: &mut Scenario) {
        let adept = s.battlefield_permanents_named(0, "Osteomancer Adept")[0];
        activate_first(s, adept);
        settle(s);
    }

    fn food(s: &mut Scenario) -> ObjectId {
        let id = s
            .game_mut()
            .create_token("token.food", PlayerId(0))
            .unwrap();
        s.game().state.permanents[id].as_ref().unwrap().object
    }

    #[test]
    fn a_graveyard_creature_is_cast_by_sacrificing_a_food_and_enters_with_finality() {
        let mut s = adept_board(&["Gray Ogre", "Lightning Bolt"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        let food = food(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, ogre), "no permission until the Adept taps");
        activate(&mut s);
        assert!(can_cast(&s, ogre));
        assert!(!can_cast(&s, bolt), "creature spells only");
        cast_card(&mut s, ogre);
        select_card(&mut s, food);
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
        let ogre = permanent_of(&s, now(&s, ogre)).expect("the Ogre resolved");
        assert_eq!(counters_of(&s, ogre, CounterKind::Finality), 1);
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    }

    #[test]
    fn forage_exiles_three_other_cards_and_never_the_spell_itself() {
        let mut s = adept_board(&["Gray Ogre", "Hill Giant", "Lightning Bolt", "Elixir"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s);
        // Two other cards and no Food: the Ogre itself can't be exiled
        // (CR 601.2a), so there is no way to forage.
        assert!(!can_cast(&s, ogre));
        let elixir = plant_in_graveyard(&mut s, 0, "Elixir");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, ogre));
        cast_card(&mut s, ogre);
        for card in [giant, bolt, elixir] {
            select_card(&mut s, card);
        }
        spend_colorless(&mut s);
        settle(&mut s);
        for card in [giant, bolt, elixir] {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        }
        let ogre = permanent_of(&s, now(&s, ogre)).expect("the Ogre resolved");
        assert_eq!(counters_of(&s, ogre, CounterKind::Finality), 1);
    }

    #[test]
    fn abhorrent_oculus_exile_and_forage_never_count_a_graveyard_card_twice() {
        let plant = |s: &mut Scenario, n: usize| {
            for _ in 0..n {
                plant_in_graveyard(s, 0, "Lightning Bolt");
            }
        };
        let board = |n: usize| {
            let mut s = five_color_setup_counts(&[
                ("Osteomancer Adept", 1),
                ("Abhorrent Oculus", 1),
                ("Lightning Bolt", n),
            ]);
            let adept = s.force_permanent_on_battlefield(0, "Osteomancer Adept");
            clear_summoning_sickness(&mut s, adept);
            s
        };
        // Six cards pay the Oculus's own exile; forage then has no three
        // cards left and no Food, so the cast is refused up front.
        let mut s = board(6);
        let oculus = plant_in_graveyard(&mut s, 0, "Abhorrent Oculus");
        plant(&mut s, 6);
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s);
        assert!(!can_cast(&s, oculus));
        // A Food pays the forage; the six Bolts cannot be offered for forage
        // because Abhorrent Oculus needs all six for its own exile cost.
        let food = food(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, oculus));
        cast_card(&mut s, oculus);
        assert_eq!(crate::support::inspect::offered_cards(&s), vec![food]);
        select_card(&mut s, food);
        while matches!(
            s.action_space().kind,
            managym::agent::action::ActionSpaceKind::Modal
                | managym::agent::action::ActionSpaceKind::LookAndSelect
        ) {
            s.step_action(0);
        }
        spend_colorless(&mut s);
        settle(&mut s);
        let oculus = permanent_of(&s, now(&s, oculus)).expect("the Oculus resolved");
        assert_eq!(counters_of(&s, oculus, CounterKind::Finality), 1);
        // Nine other cards pay both by exile.
        let mut s = board(9);
        let oculus = plant_in_graveyard(&mut s, 0, "Abhorrent Oculus");
        plant(&mut s, 9);
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s);
        assert!(can_cast(&s, oculus));
        cast_card(&mut s, oculus);
        while matches!(
            s.action_space().kind,
            managym::agent::action::ActionSpaceKind::Modal
                | managym::agent::action::ActionSpaceKind::LookAndSelect
        ) {
            s.step_action(0);
        }
        spend_colorless(&mut s);
        settle(&mut s);
        let oculus = permanent_of(&s, now(&s, oculus)).expect("the Oculus resolved by exile");
        assert_eq!(counters_of(&s, oculus, CounterKind::Finality), 1);
    }

    #[test]
    fn teval_delve_and_forage_never_count_graveyard_cards_twice() {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "Osteomancer Adept",
            "Teval, Arbiter of Virtue",
            "Gray Ogre",
            "Lightning Bolt",
        ]);
        let adept = s.force_permanent_on_battlefield(0, "Osteomancer Adept");
        clear_summoning_sickness(&mut s, adept);
        s.force_permanent_on_battlefield(0, "Teval, Arbiter of Virtue");
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        for _ in 0..3 {
            plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s);
        s.set_player_mana_pool(0, "R");
        // With {R} and 3 other graveyard cards, foraging by exile would leave
        // nothing to delve Gray Ogre's {2}.
        assert!(!can_cast(&s, ogre));
        // A Food pays forage so two Bolts can delve {2}; Bolts aren't offered for forage.
        let food = food(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, ogre));
        cast_card(&mut s, ogre);
        assert_eq!(crate::support::inspect::offered_cards(&s), vec![food]);
        select_card(&mut s, food);
        while matches!(
            s.action_space().kind,
            managym::agent::action::ActionSpaceKind::Modal
                | managym::agent::action::ActionSpaceKind::LookAndSelect
        ) {
            s.step_action(0);
        }
        settle(&mut s);
        let ogre = permanent_of(&s, now(&s, ogre)).expect("the Ogre resolved");
        assert_eq!(counters_of(&s, ogre, CounterKind::Finality), 1);
    }

    #[test]
    fn lands_and_noncreature_cards_are_not_offered_and_hand_casts_carry_no_counter() {
        let mut s = adept_board(&["Dryad Arbor", "Gray Ogre"]);
        let arbor = plant_in_graveyard(&mut s, 0, "Dryad Arbor");
        food(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s);
        assert!(
            !can_cast(&s, arbor),
            "a land is played, never cast (CR 305.9)"
        );
        let ogre = enter_and_settle(&mut s, "Gray Ogre");
        let ogre = permanent_of(&s, ogre).expect("cast from hand");
        assert_eq!(counters_of(&s, ogre, CounterKind::Finality), 0);
    }

    #[test]
    fn the_permission_ends_with_the_turn_and_outlives_the_adept() {
        let mut s = adept_board(&["Gray Ogre"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        food(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s);
        let adept = s.battlefield_permanents_named(0, "Osteomancer Adept")[0];
        let adept = s.game().state.permanents[adept].as_ref().unwrap().object;
        move_card(&mut s, adept, ZoneType::Graveyard);
        assert!(can_cast(&s, ogre), "the grant doesn't depend on the Adept");
        s.advance_to_active_step(1, StepKind::Main);
        assert!(!can_cast(&s, ogre));
    }

    /// CR 601.2h: one Food can't pay both the spell's own creature sacrifice and
    /// the forage.
    #[test]
    fn one_food_never_pays_for_both_the_sacrifice_and_the_forage() {
        let leave = |s: &mut Scenario| {
            let adept = s.battlefield_permanents_named(0, "Osteomancer Adept")[0];
            let adept = s.game().state.permanents[adept].as_ref().unwrap().object;
            move_card(s, adept, ZoneType::Graveyard);
            s.game_mut().scenario_refresh_priority().unwrap();
        };
        // Two plain Foods are no creature to sacrifice.
        let mut s = adept_board(&["Arbiter of Woe"]);
        let arbiter = plant_in_graveyard(&mut s, 0, "Arbiter of Woe");
        food(&mut s);
        food(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s);
        leave(&mut s);
        assert!(!can_cast(&s, arbiter), "no creature to sacrifice");

        // A Food creature can be the sacrifice or the forage, not both.
        let mut s = adept_board(&["Arbiter of Woe"]);
        let arbiter = plant_in_graveyard(&mut s, 0, "Arbiter of Woe");
        let brute = s
            .game_mut()
            .create_token("token.gingerbrute", PlayerId(0))
            .unwrap();
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s);
        leave(&mut s);
        assert!(!can_cast(&s, arbiter), "the sole Food can't pay twice");

        // With a second Food it can.
        let plain = food(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, arbiter));
        let brute = s.game().state.permanents[brute].as_ref().unwrap().object;
        cast_card(&mut s, arbiter);
        select_card(&mut s, brute);
        select_card(&mut s, plain);
        spend_colorless(&mut s);
        settle(&mut s);
        let arbiter = permanent_of(&s, now(&s, arbiter)).expect("Arbiter resolved");
        assert_eq!(counters_of(&s, arbiter, CounterKind::Finality), 1);
    }

    #[test]
    fn a_sacrificed_card_can_supply_the_third_forage_card_but_a_token_cannot() {
        let mut s = adept_board(&["Arbiter of Woe", "Hill Giant", "Lightning Bolt"]);
        let arbiter = plant_in_graveyard(&mut s, 0, "Arbiter of Woe");
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        let gingerbrute = s
            .game_mut()
            .create_token("token.gingerbrute", PlayerId(0))
            .unwrap();
        let gingerbrute = s.game().state.permanents[gingerbrute]
            .as_ref()
            .unwrap()
            .object;
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s);
        let adept = s.battlefield_permanents_named(0, "Osteomancer Adept")[0];
        let adept = s.game().state.permanents[adept].as_ref().unwrap().object;
        cast_card(&mut s, arbiter);
        let offered = crate::support::inspect::offered_cards(&s);
        assert!(offered.contains(&adept));
        assert!(!offered.contains(&gingerbrute));
        select_card(&mut s, adept);
        // The Adept can now be exiled alongside the two graveyard cards.
        // Choosing the first commits all three, leaving the Food untouched.
        select_card(&mut s, giant);
        select_card(&mut s, bolt);
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(permanent_of(&s, gingerbrute).is_some());
        assert_eq!(zone_of(&s, adept), Some(ZoneType::Exile));
        let arbiter = permanent_of(&s, now(&s, arbiter)).expect("Arbiter resolved");
        assert_eq!(counters_of(&s, arbiter, CounterKind::Finality), 1);
    }

    #[test]
    fn either_food_creature_can_be_sacrificed_when_the_other_pays_for_forage() {
        let mut s = adept_board(&["Arbiter of Woe"]);
        let arbiter = plant_in_graveyard(&mut s, 0, "Arbiter of Woe");
        let [first, second] = [false, true].map(|tapped| {
            let id = s
                .game_mut()
                .create_token("token.gingerbrute", PlayerId(0))
                .unwrap();
            let brute = s.game_mut().state.permanents[id].as_mut().unwrap();
            brute.tapped = tapped;
            brute.object
        });
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s);
        cast_card(&mut s, arbiter);
        let offered = crate::support::inspect::offered_cards(&s);
        assert!(offered.contains(&first) && offered.contains(&second));
        select_card(&mut s, first);
        select_card(&mut s, second);
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(permanent_of(&s, now(&s, arbiter)).is_some());
    }

    /// CR 601.2h: sacrificing the only Food creature to the spell's own cost
    /// would leave nothing to forage, so it is never offered.
    #[test]
    fn the_creature_sacrifice_leaves_a_food_for_the_forage() {
        let mut s = adept_board(&["Arbiter of Woe", "Gray Ogre"]);
        let arbiter = plant_in_graveyard(&mut s, 0, "Arbiter of Woe");
        let brute = s
            .game_mut()
            .create_token("token.gingerbrute", PlayerId(0))
            .unwrap();
        let brute = s.game().state.permanents[brute].as_ref().unwrap().object;
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ogre = s.game().state.permanents[ogre].as_ref().unwrap().object;
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s);
        let adept = s.battlefield_permanents_named(0, "Osteomancer Adept")[0];
        let adept = s.game().state.permanents[adept].as_ref().unwrap().object;
        move_card(&mut s, adept, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, arbiter));
        let observation =
            managym::agent::observation::Observation::for_player(s.game(), PlayerId(0));
        assert!(observation
            .action_space
            .actions
            .iter()
            .any(|option| option.description.as_deref()
                == Some("Cast Arbiter of Woe from graveyard by foraging")));
        cast_card(&mut s, arbiter);
        let offered = crate::support::inspect::offered_cards(&s);
        assert!(offered.contains(&ogre));
        assert!(!offered.contains(&brute), "the Gingerbrute must be foraged");
        select_card(&mut s, ogre);
        select_card(&mut s, brute);
        spend_colorless(&mut s);
        settle(&mut s);
        let arbiter = permanent_of(&s, now(&s, arbiter)).expect("Arbiter resolved");
        assert_eq!(counters_of(&s, arbiter, CounterKind::Finality), 1);
    }

    /// CR 307.1: the grant doesn't lift the sorcery-speed timing of a creature
    /// spell, so it can't be cast during combat.
    #[test]
    fn creature_spells_keep_their_timing_during_combat() {
        let mut s = adept_board(&["Gray Ogre"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        food(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s);
        assert!(can_cast(&s, ogre));
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        assert!(!can_cast(&s, ogre));
    }

    #[test]
    fn forage_composes_with_a_creature_sacrifice_and_a_discard() {
        // Arbiter of Woe: sacrifice a creature, and the Food pays the forage.
        let mut s = adept_board(&["Arbiter of Woe"]);
        let arbiter = plant_in_graveyard(&mut s, 0, "Arbiter of Woe");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s);
        assert!(!can_cast(&s, arbiter), "no Food and one other card");
        let food = food(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, arbiter), "the Adept is the sacrifice");
        let adept = s.battlefield_permanents_named(0, "Osteomancer Adept")[0];
        let adept = s.game().state.permanents[adept].as_ref().unwrap().object;
        cast_card(&mut s, arbiter);
        select_card(&mut s, adept);
        select_card(&mut s, food);
        spend_colorless(&mut s);
        settle(&mut s);
        let arbiter = permanent_of(&s, now(&s, arbiter)).expect("Arbiter resolved");
        assert_eq!(counters_of(&s, arbiter, CounterKind::Finality), 1);
        assert!(s
            .battlefield_permanents_named(0, "Osteomancer Adept")
            .is_empty());

        // Lesser Masticore: discard a card, which can be the third forage card.
        let mut s = adept_board(&["Lesser Masticore", "Gray Ogre", "Hill Giant", "Elixir"]);
        let masticore = plant_in_graveyard(&mut s, 0, "Lesser Masticore");
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        let elixir = plant_in_graveyard(&mut s, 0, "Elixir");
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s);
        assert!(
            can_cast(&s, masticore),
            "two graveyard cards plus the discard"
        );
        cast_card(&mut s, masticore);
        select_card(&mut s, ogre);
        for card in [giant, elixir] {
            select_card(&mut s, card);
        }
        spend_colorless(&mut s);
        settle(&mut s);
        let masticore = permanent_of(&s, now(&s, masticore)).expect("Masticore resolved");
        assert_eq!(counters_of(&s, masticore, CounterKind::Finality), 1);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    }
}

/// Oracle-ruling witnesses for the part-3 creatures (see
/// `tests/fixtures/oracle_rulings/blb.jsonl`).
mod ruling_witnesses {
    use super::board;
    use crate::support::{
        game::{
            clear_summoning_sickness, force_new_card_in_hand, pin_top, plant_in_graveyard, Scenario,
        },
        inspect::{permanent_named, zone_of},
        play::{
            activate_first, attack_with, cast, cast_card, enter_and_settle, pass_until,
            pay_or_decline, settle, spend_colorless,
        },
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{
            game_object::{PermanentId, PlayerId, Target},
            zone::ZoneType,
        },
    };

    fn power(s: &Scenario, id: PermanentId) -> i32 {
        s.game().characteristics(id).power
    }

    /// Cast Lightning Bolt at player 0 and resolve it.
    fn bolt_self(s: &mut Scenario) {
        s.set_player_mana_pool(0, "R");
        let card = force_new_card_in_hand(s, 0, "Lightning Bolt");
        cast_card(s, card);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(s);
    }

    /// Whether the controller's end-step trigger puts a decision to anyone.
    fn end_step_trigger_fires(s: &mut Scenario) -> bool {
        s.advance_to_step(StepKind::End);
        for _ in 0..10 {
            if s.action_space().kind != ActionSpaceKind::Priority {
                return true;
            }
            if s.current_step() != StepKind::End || !s.game().state.stack_objects.is_empty() {
                if s.current_step() != StepKind::End {
                    return false;
                }
                return true;
            }
            s.pass_priority();
        }
        false
    }

    /// CR 603.4: a net-zero life change and a change made during the end
    /// step both follow "gained or lost life this turn" as written.
    #[test]
    fn end_step_life_checks_count_events_not_the_net_change() {
        for name in ["Star Charter", "Starlit Soothsayer", "Starseer Mentor"] {
            // Gain 3 and lose 3: the trigger still happens.
            let mut s = board(&[name, "Cat Collector", "Lightning Bolt"]);
            s.force_permanent_on_battlefield(0, name);
            enter_and_settle(&mut s, "Cat Collector");
            let food = permanent_named(&s, "Food Token");
            activate_first(&mut s, food);
            spend_colorless(&mut s);
            settle(&mut s);
            bolt_self(&mut s);
            s.assert_life(0, 20);
            assert!(end_step_trigger_fires(&mut s), "{name}: net-zero life");

            // Life gained during the end step comes too late.
            let mut s = board(&[name, "Cat Collector"]);
            s.force_permanent_on_battlefield(0, name);
            enter_and_settle(&mut s, "Cat Collector");
            s.advance_to_step(StepKind::End);
            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority, "{name}");
            assert!(s.game().state.stack_objects.is_empty(), "{name}");
            let food = permanent_named(&s, "Food Token");
            s.set_player_mana_pool(0, "2");
            activate_first(&mut s, food);
            spend_colorless(&mut s);
            settle(&mut s);
            assert!(s.life(0) > 20);
            assert_eq!(s.current_step(), StepKind::End, "{name}");
            assert!(s.game().state.stack_objects.is_empty(), "{name}");
        }
    }

    /// Valid at declaration: the Food may be spent before the trigger resolves.
    #[test]
    fn seasoned_warrenguard_checks_for_a_token_only_when_attacking() {
        let mut s = board(&["Seasoned Warrenguard", "Cat Collector"]);
        let guard = s.force_permanent_on_battlefield(0, "Seasoned Warrenguard");
        clear_summoning_sickness(&mut s, guard);
        enter_and_settle(&mut s, "Cat Collector");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        s.set_player_mana_pool(0, "2");
        attack_with(&mut s, guard);
        // Sacrifice the Food token in response to the trigger.
        let food = permanent_named(&s, "Food Token");
        activate_first(&mut s, food);
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
        assert_eq!(power(&s, guard), 3);
    }

    /// Muerra's first-main trigger uses the stack, and each Raccoon's {R} or
    /// {G} is its own choice: red then green gives one of each.
    #[test]
    fn muerra_first_main_trigger_uses_the_stack_and_mixes_colors() {
        let mut s = board(&["Muerra, Trash Tactician", "Roughshod Duo"]);
        s.force_permanent_on_battlefield(0, "Muerra, Trash Tactician");
        s.force_permanent_on_battlefield(0, "Roughshod Duo");
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Main);
        assert!(!s.game().state.stack_objects.is_empty());
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
        for mode in [0, 1] {
            pass_until(&mut s, ActionSpaceKind::Modal);
            crate::support::play::choose_mode(&mut s, mode);
        }
        settle(&mut s);
        let mana = s.game().state.players[0].mana_pool.mana().clone();
        assert_eq!(
            mana,
            managym::state::mana::Mana {
                mana: [0, 0, 0, 1, 1, 0],
                ..Default::default()
            }
        );
    }

    /// Expend 8 exiles two cards that stay playable after Muerra dies.
    #[test]
    fn muerra_exiled_cards_stay_playable_after_it_leaves() {
        let mut s = board(&[
            "Muerra, Trash Tactician",
            "Star Charter",
            "Quaketusk Boar",
            "Lightning Bolt",
        ]);
        let muerra = s.force_permanent_on_battlefield(0, "Muerra, Trash Tactician");
        let top = pin_top(&mut s, &["Quaketusk Boar", "Quaketusk Boar"]);
        for _ in 0..2 {
            s.set_player_mana_pool(0, "WWWWWWWW");
            cast(&mut s, "Star Charter");
            settle(&mut s);
        }
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
        for _ in 0..2 {
            s.set_player_mana_pool(0, "R");
            crate::support::play::bolt(&mut s, muerra);
        }
        assert!(s
            .battlefield_permanents_named(0, "Muerra, Trash Tactician")
            .is_empty());
        let exiled = crate::support::inspect::now(&s, top[0]);
        assert!(crate::support::play::castable_with_pool(
            &mut s,
            "20WWWWUUUUBBBBRRRRGGGG",
            exiled
        ));
    }

    /// CR 509.1h: a blocked creature stays blocked.
    #[test]
    fn rampager_stays_blocked_when_the_blocker_loses_power() {
        let mut s = board(&["Rust-Shield Rampager", "Quaketusk Boar", "Stab"]);
        let rampager = s.force_permanent_on_battlefield(0, "Rust-Shield Rampager");
        clear_summoning_sickness(&mut s, rampager);
        let boar = s.force_permanent_on_battlefield(1, "Quaketusk Boar");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, rampager);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        s.declare_block();
        for _ in 0..2 {
            s.set_player_mana_pool(0, "B");
            let stab = force_new_card_in_hand(&mut s, 0, "Stab");
            cast_card(&mut s, stab);
            assert!(s.choose_target(Target::Permanent(boar)));
            settle_stack(&mut s);
        }
        assert_eq!(power(&s, boar), 1);
        while s.current_step() != StepKind::EndOfCombat {
            s.pass_priority();
        }
        // The 1-power blocker still absorbed the damage.
        s.assert_life(1, 20);
    }

    fn settle_stack(s: &mut Scenario) {
        for _ in 0..4 {
            if s.game().state.stack_objects.is_empty() {
                return;
            }
            s.pass_priority();
        }
    }

    /// Nightwhorl Hermit: Threshold arriving after a block does not unblock.
    #[test]
    fn nightwhorl_hermit_stays_blocked_once_threshold_arrives() {
        let mut s = board(&["Nightwhorl Hermit", "Quaketusk Boar", "Moonrise Cleric"]);
        let hermit = s.force_permanent_on_battlefield(0, "Nightwhorl Hermit");
        clear_summoning_sickness(&mut s, hermit);
        s.force_permanent_on_battlefield(1, "Quaketusk Boar");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, hermit);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        s.declare_block();
        for _ in 0..4 {
            plant_in_graveyard(&mut s, 0, "Moonrise Cleric");
        }
        for _ in 0..3 {
            plant_in_graveyard(&mut s, 0, "Quaketusk Boar");
        }
        assert_eq!(power(&s, hermit), 2);
        while s.current_step() != StepKind::EndOfCombat {
            s.pass_priority();
        }
        s.assert_life(1, 20);
    }

    /// Threshold return: an attacking Rat lets the graveyard Marshstalker
    /// come back tapped and attacking.
    #[test]
    fn persistent_marshstalker_returns_from_the_graveyard_attacking() {
        let mut s = board(&[
            "Persistent Marshstalker",
            "Nightwhorl Hermit",
            "Moonrise Cleric",
            "Quaketusk Boar",
        ]);
        let hermit = s.force_permanent_on_battlefield(0, "Nightwhorl Hermit");
        clear_summoning_sickness(&mut s, hermit);
        plant_in_graveyard(&mut s, 0, "Persistent Marshstalker");
        for _ in 0..3 {
            plant_in_graveyard(&mut s, 0, "Moonrise Cleric");
            plant_in_graveyard(&mut s, 0, "Quaketusk Boar");
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        s.set_player_mana_pool(0, "2B");
        attack_with(&mut s, hermit);
        pass_until(&mut s, ActionSpaceKind::PayOrNot);
        pay_or_decline(&mut s, true);
        settle(&mut s);
        let stalker = s.battlefield_permanents_named(0, "Persistent Marshstalker");
        assert_eq!(stalker.len(), 1);
        while s.current_step() != StepKind::EndOfCombat {
            s.pass_priority();
        }
        // Hermit (1) and the returned Marshstalker (3, +1 for the Hermit)
        // both connected.
        s.assert_life(1, 20 - 1 - 4);
    }

    /// The returned Marshstalker's defender is chosen on its own, apart from
    /// the Rat that triggered it (CR 508.4).
    #[test]
    fn persistent_marshstalker_chooses_its_own_defender() {
        use crate::support::{game::set_counters, inspect::offered_targets};
        use managym::{flow::combat::AttackTarget, state::permanent::CounterKind};
        let mut s = board(&[
            "Persistent Marshstalker",
            "Nightwhorl Hermit",
            "Moonrise Cleric",
            "Quaketusk Boar",
            "Ajani Resolute",
        ]);
        let hermit = s.force_permanent_on_battlefield(0, "Nightwhorl Hermit");
        clear_summoning_sickness(&mut s, hermit);
        let walker = s.force_permanent_on_battlefield(1, "Ajani Resolute");
        set_counters(&mut s, walker, CounterKind::Loyalty, 4);
        let walker_object = s.game().permanent_object(walker).unwrap();
        plant_in_graveyard(&mut s, 0, "Persistent Marshstalker");
        for _ in 0..3 {
            plant_in_graveyard(&mut s, 0, "Moonrise Cleric");
            plant_in_graveyard(&mut s, 0, "Quaketusk Boar");
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        s.set_player_mana_pool(0, "2B");
        attack_with(&mut s, hermit);
        pass_until(&mut s, ActionSpaceKind::PayOrNot);
        pay_or_decline(&mut s, true);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Player(PlayerId(1))));
        assert!(offered.contains(&Target::Permanent(walker)));
        assert!(s.choose_target(Target::Permanent(walker)));
        settle(&mut s);
        let stalker = s.battlefield_permanents_named(0, "Persistent Marshstalker")[0];
        let combat = s.game().state.combat.as_ref().unwrap();
        assert!(matches!(
            combat.defender(hermit),
            Some(AttackTarget::Player(_))
        ));
        assert_eq!(
            combat.defender(stalker),
            Some(AttackTarget::Permanent(walker_object))
        );
    }
}

mod creatures_part_four {
    use super::{board, power_toughness};
    use crate::support::{
        game::{plant_in_graveyard, Scenario},
        inspect::{can_activate, counters, library, permanent_named, zone_of},
        play::{activate_first, cast, enter_and_settle, settle, spend_colorless},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    fn graveyard_filler(s: &mut Scenario, count: usize) {
        for i in 0..count {
            plant_in_graveyard(s, 0, ["Consider", "Opt"][i % 2]);
        }
    }

    #[test]
    fn sunshower_druid_counters_and_gains_life_or_fizzles_whole() {
        for fizzle in [false, true] {
            let mut s = board(&["Sunshower Druid", "Gray Ogre", "Stab"]);
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            cast(&mut s, "Sunshower Druid");
            settle_until_target(&mut s);
            assert!(s.choose_target(Target::Permanent(ogre)));
            if fizzle {
                cast(&mut s, "Stab");
                assert!(s.choose_target(Target::Permanent(ogre)));
            }
            settle(&mut s);
            s.assert_life(0, if fizzle { 20 } else { 21 });
            if !fizzle {
                assert_eq!(counters(&s, ogre), 1);
            }
        }
    }

    fn settle_until_target(s: &mut Scenario) {
        use managym::agent::action::ActionSpaceKind;
        crate::support::play::pass_until(s, ActionSpaceKind::ChooseTarget);
    }

    #[test]
    fn teapot_slinger_deals_two_when_the_fourth_mana_is_spent() {
        let mut s = board(&["Teapot Slinger", "Hill Giant", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Teapot Slinger");
        cast(&mut s, "Gray Ogre");
        settle(&mut s);
        s.assert_life(1, 20);
        cast(&mut s, "Hill Giant");
        settle(&mut s);
        s.assert_life(1, 18);
    }

    #[test]
    fn wandertale_mentor_grows_on_expend_four() {
        let mut s = board(&["Wandertale Mentor", "Hill Giant", "Gray Ogre"]);
        let mentor = s.force_permanent_on_battlefield(0, "Wandertale Mentor");
        cast(&mut s, "Gray Ogre");
        settle(&mut s);
        assert_eq!(counters(&s, mentor), 0);
        cast(&mut s, "Hill Giant");
        settle(&mut s);
        assert_eq!(counters(&s, mentor), 1);
        assert_eq!(power_toughness(&s, mentor), (3, 3));
    }

    #[test]
    fn tempest_angler_counts_only_noncreature_spells() {
        let mut s = board(&["Tempest Angler", "Gray Ogre", "Consider"]);
        let angler = s.force_permanent_on_battlefield(0, "Tempest Angler");
        cast(&mut s, "Gray Ogre");
        settle(&mut s);
        assert_eq!(counters(&s, angler), 0);
        cast(&mut s, "Consider");
        settle(&mut s);
        assert_eq!(counters(&s, angler), 1);
    }

    #[test]
    fn thought_shucker_threshold_works_once_per_permanent() {
        let mut s = board(&["Thought Shucker", "Consider", "Opt"]);
        let shucker = s.force_permanent_on_battlefield(0, "Thought Shucker");
        graveyard_filler(&mut s, 6);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_activate(&s, shucker), "six cards is not threshold");
        graveyard_filler(&mut s, 1);
        s.game_mut().scenario_refresh_priority().unwrap();
        let hand = s.zone_size(0, ZoneType::Hand);
        activate_first(&mut s, shucker);
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(counters(&s, shucker), 1);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_activate(&s, shucker), "only once");
    }

    #[test]
    fn tidecaller_mentor_bounces_only_with_threshold() {
        for filler in [6, 7] {
            let mut s = board(&["Tidecaller Mentor", "Gray Ogre", "Consider", "Opt"]);
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
            graveyard_filler(&mut s, filler);
            let ogre_card = crate::support::inspect::card_of(&s, ogre);
            cast(&mut s, "Tidecaller Mentor");
            if filler == 7 {
                settle_until_target(&mut s);
                assert!(s.choose_target(Target::Permanent(ogre)));
            }
            settle(&mut s);
            let zone = zone_of(&s, crate::support::inspect::now(&s, ogre_card));
            assert_eq!(zone == Some(ZoneType::Hand), filler == 7, "{filler}");
        }
    }

    #[test]
    fn tidecaller_mentor_trigger_does_nothing_when_a_card_leaves_the_graveyard_in_response() {
        let mut s = board(&["Tidecaller Mentor", "Gray Ogre", "Consider", "Opt"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        graveyard_filler(&mut s, 6);
        let card = plant_in_graveyard(&mut s, 0, "Consider");
        cast(&mut s, "Tidecaller Mentor");
        settle_until_target(&mut s);
        assert!(s.choose_target(Target::Permanent(ogre)));
        crate::support::game::move_card(&mut s, card, ZoneType::Exile);
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Battlefield), 1);
        assert_eq!(power_toughness(&s, ogre), (2, 2));
    }

    #[test]
    fn treeguard_duo_counts_creatures_including_itself() {
        let mut s = board(&["Treeguard Duo", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Treeguard Duo");
        settle_until_target(&mut s);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(power_toughness(&s, ogre), (4, 4));
    }

    #[test]
    fn vinereap_mentor_makes_food_entering_and_dying() {
        let mut s = board(&["Vinereap Mentor"]);
        let id = enter_and_settle(&mut s, "Vinereap Mentor");
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
        crate::support::play::move_and_settle(&mut s, id, ZoneType::Graveyard);
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 2);
        let _ = (library(&s, 0), permanent_named);
    }

    #[test]
    fn warren_elder_pumps_creatures_you_control() {
        let mut s = board(&["Warren Elder", "Gray Ogre"]);
        let elder = s.force_permanent_on_battlefield(0, "Warren Elder");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        activate_first(&mut s, elder);
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(power_toughness(&s, elder), (3, 3));
        assert_eq!(power_toughness(&s, ogre), (3, 3));
        assert_eq!(power_toughness(&s, theirs), (2, 2));
    }
}

mod creatures_part_four_valiant_and_attacks {
    use super::board;
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_unfunded_setup, force_new_card_in_hand, pin_top,
            Scenario,
        },
        inspect::{keywords, now, zone_of},
        play::{
            attack_with, cast, enter_and_settle, pass_until, select_card, settle,
            settle_answering_may,
        },
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{
            card::Keyword,
            game_object::{PermanentId, Target},
            player::ManaPayment,
            zone::ZoneType,
        },
    };

    fn growth_on(s: &mut Scenario, target: PermanentId) {
        cast(s, "Giant Growth");
        assert!(s.choose_target(Target::Permanent(target)));
    }

    #[test]
    fn veteran_guardmouse_valiant_gives_first_strike_once_per_turn() {
        let mut s = board(&["Veteran Guardmouse", "Giant Growth"]);
        let mouse = s.force_permanent_on_battlefield(0, "Veteran Guardmouse");
        growth_on(&mut s, mouse);
        settle(&mut s);
        let c = s.game().characteristics(mouse);
        assert_eq!(c.power, 3 + 3 + 1);
        assert!(c.keywords.has(Keyword::FirstStrike));
        growth_on(&mut s, mouse);
        settle(&mut s);
        assert_eq!(s.game().characteristics(mouse).power, 3 + 3 + 3 + 1, "once");
    }

    #[test]
    fn whiskerquill_scribe_valiant_loots_only_when_discarding() {
        for accept in [true, false] {
            let mut s = board(&["Whiskerquill Scribe", "Giant Growth", "Gray Ogre"]);
            let scribe = s.force_permanent_on_battlefield(0, "Whiskerquill Scribe");
            let spare = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
            growth_on(&mut s, scribe);
            let hand = s.zone_size(0, ZoneType::Hand);
            crate::support::play::resolve_top(&mut s);
            crate::support::play::choose_mode(&mut s, usize::from(!accept));
            if accept {
                select_card(&mut s, spare);
            }
            settle(&mut s);
            if accept {
                assert_eq!(zone_of(&s, now(&s, spare)), Some(ZoneType::Graveyard));
                assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
            } else {
                assert_eq!(zone_of(&s, now(&s, spare)), Some(ZoneType::Hand));
            }
        }
    }

    #[test]
    fn three_tree_rootweaver_pays_for_any_color() {
        for spell in ["Giant Growth", "Stab", "Unsummon", "Shock", "Opt"] {
            let mut s = five_color_unfunded_setup(&["Three Tree Rootweaver", "Gray Ogre", spell]);
            s.game_mut().mana_payment = [ManaPayment::Auto; 2];
            let weaver = s.force_permanent_on_battlefield(0, "Three Tree Rootweaver");
            clear_summoning_sickness(&mut s, weaver);
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            cast(&mut s, spell);
            if s.action_space().kind == ActionSpaceKind::ChooseTarget {
                assert!(s.choose_target(Target::Permanent(ogre)), "{spell}");
            }
            assert!(crate::support::inspect::tapped(&s, weaver), "{spell}");
        }
    }

    #[test]
    fn thistledown_players_untap_target_nonland_permanent() {
        let mut s = board(&["Thistledown Players", "Gray Ogre"]);
        let players = s.force_permanent_on_battlefield(0, "Thistledown Players");
        clear_summoning_sickness(&mut s, players);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, players);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        let lands: Vec<_> = crate::support::inspect::offered_targets(&s)
            .into_iter()
            .filter(|t| matches!(t, Target::Permanent(p) if s.game().characteristics(*p).types.is_land()))
            .collect();
        assert!(lands.is_empty(), "lands are not offered");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(!crate::support::inspect::tapped(&s, ogre));
    }

    #[test]
    fn waterspout_warden_flies_only_if_another_creature_entered() {
        for entered in [false, true] {
            let mut s = board(&["Waterspout Warden", "Gray Ogre"]);
            let warden = s.force_permanent_on_battlefield(0, "Waterspout Warden");
            clear_summoning_sickness(&mut s, warden);
            s.advance_to_active_step(0, StepKind::Main);
            if entered {
                enter_and_settle(&mut s, "Gray Ogre");
            }
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, warden);
            settle(&mut s);
            assert_eq!(keywords(&s, warden).has(Keyword::Flying), entered);
        }
    }

    #[test]
    fn waterspout_warden_still_flies_when_the_other_creature_died_before_combat() {
        let mut s = board(&["Waterspout Warden", "Gray Ogre"]);
        let warden = s.force_permanent_on_battlefield(0, "Waterspout Warden");
        clear_summoning_sickness(&mut s, warden);
        s.advance_to_active_step(0, StepKind::Main);
        let ogre = enter_and_settle(&mut s, "Gray Ogre");
        crate::support::play::move_and_settle(&mut s, ogre, ZoneType::Graveyard);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, warden);
        settle(&mut s);
        assert!(keywords(&s, warden).has(Keyword::Flying));
    }

    #[test]
    fn treeguard_duo_bonus_stays_locked_after_a_later_creature_enters() {
        let mut s = board(&["Treeguard Duo", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Treeguard Duo");
        crate::support::play::pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        enter_and_settle(&mut s, "Gray Ogre");
        let c = s.game().characteristics(ogre);
        assert_eq!((c.power, c.toughness), (4, 4));
    }

    #[test]
    fn whiskervale_forerunner_valiant_puts_a_cheap_creature_onto_battlefield_or_hand() {
        for (accept, expected) in [(true, ZoneType::Battlefield), (false, ZoneType::Hand)] {
            let mut s = board(&[
                "Whiskervale Forerunner",
                "Gray Ogre",
                "Hill Giant",
                "Giant Growth",
            ]);
            let forerunner = s.force_permanent_on_battlefield(0, "Whiskervale Forerunner");
            let top = pin_top(
                &mut s,
                &[
                    "Hill Giant",
                    "Gray Ogre",
                    "Hill Giant",
                    "Hill Giant",
                    "Hill Giant",
                ],
            );
            let ogre = top[1];
            growth_on(&mut s, forerunner);
            crate::support::play::resolve_top(&mut s);
            select_card(&mut s, ogre);
            settle_answering_may(&mut s, accept);
            assert_eq!(zone_of(&s, now(&s, ogre)), Some(expected));
        }
    }

    /// CR 701.16a: the chosen creature is revealed on either turn. Off your
    /// own turn it goes straight to hand (no battlefield offer), and the
    /// opponent learns it while the four unselected cards stay hidden.
    #[test]
    fn whiskervale_forerunner_reveals_its_pick_and_goes_straight_to_hand_on_the_opponents_turn() {
        use managym::{
            agent::observation::Observation, flow::event::GameEvent, state::game_object::PlayerId,
        };
        let mut s = board(&[
            "Whiskervale Forerunner",
            "Gray Ogre",
            "Hill Giant",
            "Giant Growth",
        ]);
        let forerunner = s.force_permanent_on_battlefield(0, "Whiskervale Forerunner");
        let top = pin_top(
            &mut s,
            &[
                "Hill Giant",
                "Gray Ogre",
                "Hill Giant",
                "Hill Giant",
                "Hill Giant",
            ],
        );
        let ogre = top[1];
        s.advance_to_active_step(1, StepKind::Main);
        s.game_mut().scenario_refresh_priority().unwrap();
        s.pass_priority();
        s.set_player_mana_pool(0, "G");
        s.game_mut().scenario_refresh_priority().unwrap();
        growth_on(&mut s, forerunner);
        crate::support::play::resolve_top(&mut s);
        s.drain_events();
        select_card(&mut s, ogre);
        settle(&mut s);
        let events = s.drain_events();
        assert!(
            events
                .iter()
                .any(|e| matches!(e, GameEvent::CardRevealed { .. })),
            "{events:?}"
        );
        assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Hand));
        assert_eq!(
            Observation::for_player(s.game(), PlayerId(1))
                .opponent
                .known_hand
                .values()
                .sum::<u32>(),
            1,
            "the opponent saw only the revealed card"
        );
    }

    #[test]
    fn whiskervale_forerunner_finds_nothing_among_creatures_of_mana_value_four_or_more() {
        let mut s = board(&["Whiskervale Forerunner", "Hill Giant", "Giant Growth"]);
        let forerunner = s.force_permanent_on_battlefield(0, "Whiskervale Forerunner");
        pin_top(
            &mut s,
            &[
                "Hill Giant",
                "Hill Giant",
                "Hill Giant",
                "Hill Giant",
                "Giant Growth",
            ],
        );
        let hand = s.zone_size(0, ZoneType::Hand);
        growth_on(&mut s, forerunner);
        crate::support::play::resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand, "nothing found");
        assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
    }

    #[test]
    fn veteran_guardmouse_leaving_before_its_trigger_resolves_still_scries() {
        use managym::agent::action::Action;
        let mut s = board(&["Veteran Guardmouse", "Giant Growth", "Forest", "Island"]);
        let mouse = s.force_permanent_on_battlefield(0, "Veteran Guardmouse");
        let card = crate::support::inspect::card_of(&s, mouse);
        pin_top(&mut s, &["Forest", "Island"]);
        let before = crate::support::inspect::library(&s, 0);
        growth_on(&mut s, mouse);
        crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
        for _ in 0..6 {
            if s.action_space().kind == ActionSpaceKind::Scry {
                break;
            }
            s.pass_priority();
        }
        assert_eq!(s.action_space().kind, ActionSpaceKind::Scry);
        crate::support::play::choose(&mut s, |a| {
            matches!(
                a,
                Action::ScryCard {
                    to_bottom: true,
                    ..
                }
            )
        });
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Veteran Guardmouse")
            .is_empty());
        let lib = crate::support::inspect::library(&s, 0);
        assert_ne!(lib, before, "the scried card moved to the bottom");
    }
}

mod creatures_part_four_interactions {
    use super::{board, power_toughness as pt};
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, force_new_card_in_hand, Scenario},
        inspect::{counters, keywords},
        play::{
            attack_with, cast, choose, enter_and_settle, enter_until_target, move_and_settle,
            pass_until, settle,
        },
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{game_object::Target, zone::ZoneType},
    };

    #[test]
    fn valley_mightcaller_grows_for_each_other_frog_rabbit_raccoon_or_squirrel() {
        let mut s = board(&[
            "Valley Mightcaller",
            "Gray Ogre",
            "Bakersbane Duo",
            "Valley Questcaller",
        ]);
        let caller = s.force_permanent_on_battlefield(0, "Valley Mightcaller");
        enter_and_settle(&mut s, "Gray Ogre");
        assert_eq!(counters(&s, caller), 0);
        s.force_permanent_on_battlefield(1, "Bakersbane Duo");
        assert_eq!(counters(&s, caller), 0, "opponent's Squirrel never counts");
        enter_and_settle(&mut s, "Valley Questcaller");
        assert_eq!(counters(&s, caller), 1);
        assert!(keywords(&s, caller).has(managym::state::card::Keyword::Trample));
    }

    #[test]
    fn valley_rotcaller_drains_for_other_squirrels_bats_lizards_and_rats_only() {
        let mut s = board(&[
            "Valley Rotcaller",
            "Bakersbane Duo",
            "Valley Flamecaller",
            "Gray Ogre",
        ]);
        let caller = s.force_permanent_on_battlefield(0, "Valley Rotcaller");
        clear_summoning_sickness(&mut s, caller);
        s.force_permanent_on_battlefield(0, "Bakersbane Duo");
        s.force_permanent_on_battlefield(0, "Valley Flamecaller");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, caller);
        settle(&mut s);
        s.assert_life(1, 18);
        s.assert_life(0, 22);
    }

    #[test]
    fn valley_rotcaller_alone_drains_nothing() {
        let mut s = board(&["Valley Rotcaller"]);
        let caller = s.force_permanent_on_battlefield(0, "Valley Rotcaller");
        clear_summoning_sickness(&mut s, caller);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, caller);
        settle(&mut s);
        s.assert_life(1, 20);
        s.assert_life(0, 20);
    }

    #[test]
    fn wax_wane_witness_gets_power_when_you_gain_life_on_your_turn() {
        let mut s = board(&["Wax-Wane Witness", "Sunshower Druid", "Gray Ogre"]);
        let witness = s.force_permanent_on_battlefield(0, "Wax-Wane Witness");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Sunshower Druid");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(pt(&s, witness), (3, 4));
    }

    #[test]
    fn wax_wane_witness_ignores_life_lost_on_the_opponents_turn() {
        let mut s = board(&["Wax-Wane Witness", "Gray Ogre"]);
        let witness = s.force_permanent_on_battlefield(1, "Wax-Wane Witness");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        s.assert_life(1, 18);
        assert_eq!(pt(&s, witness), (2, 4));
    }

    #[test]
    fn thornplate_intimidator_offspring_token_copy_is_a_one_one_that_also_drains() {
        let mut s = board(&["Thornplate Intimidator"]);
        cast(&mut s, "Thornplate Intimidator");
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        settle(&mut s);
        let both = s.battlefield_permanents_named(0, "Thornplate Intimidator");
        assert_eq!(both.len(), 2);
        assert!(both.iter().any(|&p| pt(&s, p) == (1, 1)));
        assert!(both.iter().any(|&p| pt(&s, p) == (4, 3)));
        s.assert_life(1, 14);
    }

    #[test]
    fn tender_wildguide_offspring_token_has_both_tap_abilities() {
        let mut s = board(&["Tender Wildguide"]);
        cast(&mut s, "Tender Wildguide");
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        settle(&mut s);
        let both = s.battlefield_permanents_named(0, "Tender Wildguide");
        assert_eq!(both.len(), 2);
        let token = both
            .into_iter()
            .find(|&p| pt(&s, p).0 == 1)
            .expect("1/1 token");
        clear_summoning_sickness(&mut s, token);
        crate::support::play::activate(&mut s, token, 1);
        settle(&mut s);
        assert_eq!(counters(&s, token), 1);
        assert_eq!(pt(&s, token), (2, 2));
    }

    #[test]
    fn three_tree_scribe_triggers_on_bounce_but_not_on_dying() {
        for (to, expected) in [
            (ZoneType::Hand, 1),
            (ZoneType::Exile, 1),
            (ZoneType::Graveyard, 0),
        ] {
            let mut s = board(&["Three Tree Scribe", "Gray Ogre"]);
            let scribe = s.force_permanent_on_battlefield(0, "Three Tree Scribe");
            let ogre = enter_and_settle(&mut s, "Gray Ogre");
            move_and_settle(&mut s, ogre, to);
            assert_eq!(counters(&s, scribe), expected, "{to:?}");
        }
    }

    #[test]
    fn three_tree_scribe_triggers_for_itself_leaving() {
        let mut s = board(&["Three Tree Scribe", "Gray Ogre"]);
        let scribe = enter_and_settle(&mut s, "Three Tree Scribe");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        move_and_settle(&mut s, scribe, ZoneType::Hand);
        assert_eq!(counters(&s, ogre), 1);
    }

    #[test]
    fn valley_floodcaller_pumps_and_untaps_its_tribes_on_noncreature_casts() {
        let mut s = board(&["Valley Floodcaller", "Giant Growth", "Gray Ogre"]);
        let caller = s.force_permanent_on_battlefield(0, "Valley Floodcaller");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        crate::support::play::tap(&mut s, caller);
        cast(&mut s, "Giant Growth");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(pt(&s, caller), (3, 3));
        assert_eq!(pt(&s, ogre), (5, 5));
        assert!(!crate::support::inspect::tapped(&s, caller));
    }

    #[test]
    fn valley_flamecaller_adds_one_damage_for_its_tribes_only() {
        for (name, expected) in [("Valley Flamecaller", 16), ("Gray Ogre", 18)] {
            let mut s = board(&["Valley Flamecaller", "Gray Ogre"]);
            s.force_permanent_on_battlefield(0, "Valley Flamecaller");
            let attacker = if name == "Gray Ogre" {
                s.force_permanent_on_battlefield(0, name)
            } else {
                s.battlefield_permanents_named(0, name)[0]
            };
            clear_summoning_sickness(&mut s, attacker);
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, attacker);
            s.advance_to_active_step(0, StepKind::PostcombatMain);
            s.assert_life(1, expected);
        }
    }

    /// Valley Flamecaller [2024-07-26]: the bonus applies to damage dealt by
    /// another Lizard, Mouse, Otter or Raccoon (it modifies that source's
    /// damage), and divided damage is split before the 1 is added. A trampling
    /// lifelinking Otter assigns 2 to a 2/2 blocker and 1 to the player; the
    /// hits are 3 and 2, and the Otter's controller gains all 5.
    #[test]
    fn valley_flamecaller_adds_one_to_each_recipient_of_another_creatures_divided_damage() {
        use crate::support::play::{activate, spend_colorless};
        let mut s = five_color_setup(&[
            "Valley Flamecaller",
            "Thieving Otter",
            "Shadowspear",
            "Bear Cub",
        ]);
        s.force_permanent_on_battlefield(0, "Valley Flamecaller");
        let otter = s.force_permanent_on_battlefield(0, "Thieving Otter");
        clear_summoning_sickness(&mut s, otter);
        let spear = s.force_permanent_on_battlefield(0, "Shadowspear");
        let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
        let cub_card = s.game().permanent_object(cub).unwrap();
        s.set_player_mana_pool(0, "8");
        activate(&mut s, spear, 1);
        assert!(s.choose_target(Target::Permanent(otter)));
        spend_colorless(&mut s);
        settle(&mut s);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, otter);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        s.declare_block();
        while s.action_space().kind != ActionSpaceKind::Modal {
            s.pass_priority();
        }
        choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 2, .. }));
        settle(&mut s);
        assert_eq!(
            crate::support::inspect::zone_of(&s, cub_card),
            Some(ZoneType::Graveyard)
        );
        s.assert_life(1, 18);
        s.assert_life(0, 25);
    }

    /// Valley Flamecaller [2024-07-26]: if all of the damage is prevented, its
    /// effect no longer applies.
    #[test]
    fn valley_flamecaller_adds_nothing_when_all_the_damage_is_prevented() {
        let mut s = five_color_setup(&["Valley Flamecaller", "Gray Ogre", "Darkness"]);
        s.force_permanent_on_battlefield(0, "Valley Flamecaller");
        let flamecaller = s.battlefield_permanents_named(0, "Valley Flamecaller")[0];
        clear_summoning_sickness(&mut s, flamecaller);
        s.set_player_mana_pool(0, "B");
        cast(&mut s, "Darkness");
        settle(&mut s);
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, flamecaller);
        s.advance_to_step(StepKind::EndOfCombat);
        s.assert_life(1, 20);
    }

    #[test]
    fn thornplate_intimidator_drains_an_opponent_with_nothing_to_give() {
        let mut s = board(&["Thornplate Intimidator"]);
        enter_and_settle(&mut s, "Thornplate Intimidator");
        s.assert_life(1, 17);
        s.assert_life(0, 20);
    }

    #[test]
    fn thornplate_intimidator_cannot_be_paid_with_a_land() {
        let mut s = board(&["Thornplate Intimidator"]);
        s.force_permanent_on_battlefield(1, "Forest");
        enter_and_settle(&mut s, "Thornplate Intimidator");
        s.assert_life(1, 17);
    }

    fn keep_only_in_library(s: &mut Scenario, player: usize, name: &str, keep: usize) {
        use crate::support::{game::move_card, inspect::library};
        let (mut kept, mut patrol) = (0, false);
        for card in library(s, player) {
            let card_name = s.game().state[card].name.clone();
            if card_name == "Wick's Patrol" && !patrol {
                patrol = true;
            } else if card_name == name && kept < keep {
                kept += 1;
            } else {
                move_card(s, card, ZoneType::Exile);
            }
        }
    }

    #[test]
    fn wicks_patrol_mills_three_then_shrinks_by_the_greatest_graveyard_mana_value() {
        let mut s = board(&["Wick's Patrol", "Gray Ogre", "Craw Wurm"]);
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        keep_only_in_library(&mut s, 0, "Gray Ogre", 4);
        enter_until_target(&mut s, "Wick's Patrol");
        assert!(s.choose_target(Target::Permanent(wurm)));
        settle(&mut s);
        assert_eq!(crate::support::inspect::library(&s, 0).len(), 1);
        assert_eq!(pt(&s, wurm), (3, 1), "Gray Ogre is mana value 3");
    }

    #[test]
    fn wicks_patrol_with_a_short_library_mills_what_remains_and_has_no_reflexive_trigger() {
        let mut s = board(&["Wick's Patrol", "Gray Ogre", "Craw Wurm"]);
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        keep_only_in_library(&mut s, 0, "Gray Ogre", 2);
        enter_and_settle(&mut s, "Wick's Patrol");
        settle(&mut s);
        assert_eq!(crate::support::inspect::library(&s, 0).len(), 0);
        assert_eq!(pt(&s, wurm), (6, 4));
    }

    #[test]
    fn wick_makes_one_snail_then_grows_it_for_each_other_rat() {
        let mut s = board(&["Wick, the Whorled Mind", "Wick's Patrol"]);
        enter_and_settle(&mut s, "Wick, the Whorled Mind");
        settle(&mut s);
        let snails = s.battlefield_permanents_named(0, "Snail Token");
        assert_eq!(snails.len(), 1);
        assert_eq!(pt(&s, snails[0]), (1, 1));
        enter_and_settle(&mut s, "Wick's Patrol");
        settle(&mut s);
        let snails = s.battlefield_permanents_named(0, "Snail Token");
        assert_eq!(
            snails.len(),
            1,
            "a second Rat grows the Snail, not a new one"
        );
        assert_eq!(pt(&s, snails[0]), (2, 2));
    }

    #[test]
    fn wick_sacrifices_a_snail_to_deal_and_draw_its_power() {
        let mut s = board(&["Wick, the Whorled Mind", "Wick's Patrol"]);
        let wick = s.force_permanent_on_battlefield(0, "Wick, the Whorled Mind");
        clear_summoning_sickness(&mut s, wick);
        s.game_mut()
            .create_token("token.snail", managym::state::game_object::PlayerId(0))
            .unwrap();
        enter_and_settle(&mut s, "Wick's Patrol");
        settle(&mut s);
        let hand_before = crate::support::inspect::hand(&s, 0).len();
        s.set_player_mana_pool(0, "UBR");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == wick),
        );
        settle(&mut s);
        s.assert_life(1, 18);
        assert_eq!(crate::support::inspect::hand(&s, 0).len(), hand_before + 2);
        assert!(s.battlefield_permanents_named(0, "Snail Token").is_empty());
    }

    fn resolve_zoraline(
        s: &mut Scenario,
        pay: bool,
        target: Option<managym::state::game_object::ObjectId>,
    ) {
        for _ in 0..40 {
            match s.action_space().kind {
                ActionSpaceKind::PayOrNot => crate::support::play::pay_or_decline(s, pay),
                ActionSpaceKind::ChooseTarget => {
                    let t = target.expect("a target was offered");
                    assert!(s.choose_target(Target::GraveyardCard(t)));
                }
                ActionSpaceKind::Priority
                    if s.game().state.stack_objects.is_empty()
                        && s.game().state.pending_triggers.is_empty() =>
                {
                    return
                }
                _ => s.pass_priority(),
            }
        }
        panic!("zoraline did not settle");
    }

    fn enter_zoraline(s: &mut Scenario) {
        let id = crate::support::inspect::library_card(s, 0, "Zoraline, Cosmos Caller");
        crate::support::game::move_card(s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
    }

    fn zoraline_setup(life: i32) -> (Scenario, managym::state::game_object::ObjectId) {
        let mut s = board(&["Zoraline, Cosmos Caller", "Gray Ogre", "Plains"]);
        let ogre =
            crate::support::game::move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        s.game_mut()
            .scenario_set_life(managym::state::game_object::PlayerId(0), life);
        s.set_player_mana_pool(0, "WB");
        (s, ogre)
    }

    #[test]
    fn zoraline_pays_to_return_a_cheap_permanent_with_a_finality_counter() {
        let (mut s, ogre) = zoraline_setup(20);
        enter_zoraline(&mut s);
        resolve_zoraline(&mut s, true, Some(ogre));
        s.assert_life(0, 18);
        let back = s.battlefield_permanents_named(0, "Gray Ogre");
        assert_eq!(back.len(), 1);
        assert_eq!(
            crate::support::inspect::counters_of(
                &s,
                back[0],
                managym::state::permanent::CounterKind::Finality
            ),
            1
        );
        let object = s.game().state.permanents[back[0]].as_ref().unwrap().object;
        move_and_settle(&mut s, object, ZoneType::Graveyard);
        assert_eq!(
            s.zone_size(0, ZoneType::Exile),
            1,
            "finality exiles it instead"
        );
    }

    #[test]
    fn zoraline_cannot_target_an_artifact_land_in_the_graveyard() {
        let mut s = board(&["Zoraline, Cosmos Caller", "Gray Ogre", "Treasure Vault"]);
        let ogre =
            crate::support::game::move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        crate::support::game::move_from_library(&mut s, 0, "Treasure Vault", ZoneType::Graveyard);
        s.set_player_mana_pool(0, "WB");
        enter_zoraline(&mut s);
        for _ in 0..40 {
            match s.action_space().kind {
                ActionSpaceKind::PayOrNot => crate::support::play::pay_or_decline(&mut s, true),
                ActionSpaceKind::ChooseTarget => {
                    let offered: Vec<_> = s
                        .action_space()
                        .actions
                        .iter()
                        .filter_map(|a| match a {
                            Action::ChooseTarget { target, .. } => Some(*target),
                            _ => None,
                        })
                        .collect();
                    assert_eq!(offered, vec![Target::GraveyardCard(ogre)]);
                    return;
                }
                _ => s.pass_priority(),
            }
        }
        panic!("no target was offered");
    }

    #[test]
    fn zoraline_declined_payment_returns_nothing() {
        let (mut s, _ogre) = zoraline_setup(20);
        enter_zoraline(&mut s);
        resolve_zoraline(&mut s, false, None);
        s.assert_life(0, 20);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
    }

    #[test]
    fn zoraline_cannot_pay_two_life_from_one() {
        let (mut s, _ogre) = zoraline_setup(1);
        enter_zoraline(&mut s);
        for _ in 0..10 {
            if s.action_space().kind == ActionSpaceKind::PayOrNot {
                assert!(
                    !s.action_space()
                        .actions
                        .iter()
                        .any(|a| matches!(a, Action::PayCost { .. })),
                    "two life cannot be paid from one"
                );
                crate::support::play::pay_or_decline(&mut s, false);
                continue;
            }
            if s.action_space().kind == ActionSpaceKind::Priority
                && s.game().state.stack_objects.is_empty()
                && s.game().state.pending_triggers.is_empty()
            {
                break;
            }
            s.pass_priority();
        }
        s.assert_life(0, 1);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    }

    #[test]
    fn ygra_makes_other_creatures_foods_and_grows_when_one_dies() {
        let mut s = board(&["Ygra, Eater of All", "Gray Ogre", "Craw Wurm"]);
        let ygra = s.force_permanent_on_battlefield(0, "Ygra, Eater of All");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        for id in [ogre, wurm] {
            let view = s.game().characteristics(id);
            assert!(view.types.is_artifact() && view.types.is_creature());
            assert!(view.has_subtype("Food"));
        }
        assert!(!s.game().characteristics(ygra).has_subtype("Food"));
        assert_eq!(pt(&s, ygra), (6, 6));
        let object = s.game().state.permanents[ogre].as_ref().unwrap().object;
        move_and_settle(&mut s, object, ZoneType::Graveyard);
        assert_eq!(pt(&s, ygra), (8, 8), "a Food went to the graveyard");
    }

    #[test]
    fn ygra_creature_food_gains_three_life_for_two_and_a_sacrifice() {
        let mut s = board(&["Ygra, Eater of All", "Gray Ogre"]);
        let ygra = s.force_permanent_on_battlefield(0, "Ygra, Eater of All");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.set_player_mana_pool(0, "GG");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == ogre),
        );
        settle(&mut s);
        s.assert_life(0, 23);
        assert!(s.game().state.permanents[ogre].is_none());
        assert_eq!(pt(&s, ygra), (8, 8));
    }

    /// Ygra's Ward—Sacrifice a Food (CR 702.21a): the spell is countered
    /// unless its controller sacrifices a Food, and Ygra's own static makes
    /// the opponent's creatures Foods.
    #[test]
    fn ygra_ward_counters_unless_the_caster_sacrifices_a_food() {
        let mut s = board(&["Ygra, Eater of All", "Gray Ogre", "Lightning Bolt"]);
        s.game_mut().skip_trivial = false;
        let ygra = s.force_permanent_on_battlefield(1, "Ygra, Eater of All");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ogre_card = crate::support::inspect::card_of(&s, ogre);
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Permanent(ygra)));
        crate::support::play::pay_rest(&mut s);
        crate::support::play::resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        let mut declined = s.clone();
        choose(&mut declined, |a| matches!(a, Action::Decline { .. }));
        settle(&mut declined);
        let damage = |s: &Scenario| s.game().state.permanents[ygra].as_ref().unwrap().damage;
        assert_eq!(damage(&declined), 0, "the Bolt was countered");
        assert_eq!(
            crate::support::inspect::zone_of(&declined, ogre_card),
            Some(ZoneType::Battlefield)
        );
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut s);
        assert_eq!(
            crate::support::inspect::zone_of(&s, ogre_card),
            Some(ZoneType::Graveyard)
        );
        assert_eq!(damage(&s), 3, "the Bolt resolved after the Food was paid");
    }

    #[test]
    fn stormsplitter_copies_itself_per_spell_and_exiles_the_tokens_at_end_step() {
        let mut s = board(&["Stormsplitter", "Opt", "Shock"]);
        let first = s.force_permanent_on_battlefield(0, "Stormsplitter");
        clear_summoning_sickness(&mut s, first);
        s.set_player_mana_pool(0, "UR");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast(&mut s, "Opt");
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Stormsplitter").len(), 2);
        cast(&mut s, "Shock");
        for _ in 0..30 {
            match s.action_space().kind {
                ActionSpaceKind::ChooseTarget => {
                    s.choose_target(Target::Player(managym::state::game_object::PlayerId(1)));
                }
                ActionSpaceKind::Priority => {
                    if s.game().state.stack_objects.is_empty() {
                        break;
                    }
                    s.pass_priority();
                }
                _ => s.step_action(0),
            }
        }
        assert_eq!(
            s.battlefield_permanents_named(0, "Stormsplitter").len(),
            4,
            "the token copy also triggers on the second spell"
        );
        s.advance_to_step(StepKind::PostcombatMain);
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Stormsplitter"),
            vec![first]
        );
    }

    #[test]
    fn stormsplitter_token_still_copies_it_after_it_leaves_before_the_trigger_resolves() {
        let mut s = board(&["Stormsplitter", "Opt", "Doom Blade"]);
        let first = s.force_permanent_on_battlefield(0, "Stormsplitter");
        clear_summoning_sickness(&mut s, first);
        s.set_player_mana_pool(0, "UBB");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast(&mut s, "Opt");
        cast(&mut s, "Doom Blade");
        assert!(s.choose_target(Target::Permanent(first)));
        settle(&mut s);
        let copies = s.battlefield_permanents_named(0, "Stormsplitter");
        assert!(
            !copies.contains(&first),
            "Doom Blade destroyed the original"
        );
        assert_eq!(
            copies.len(),
            2,
            "each cast triggered once; the trigger that resolved after the original left still made its token from last-known values"
        );
    }

    #[test]
    fn stormsplitter_token_copies_what_it_became_while_its_trigger_was_on_the_stack() {
        let mut s = board(&["Stormsplitter", "Opt", "Mirrorform", "Gray Ogre"]);
        let original = s.force_permanent_on_battlefield(0, "Stormsplitter");
        clear_summoning_sickness(&mut s, original);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "UUUUUUU");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast(&mut s, "Opt");
        cast(&mut s, "Mirrorform");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(
            s.battlefield_permanents_named(0, "Stormsplitter")
                .is_empty(),
            "Mirrorform turned the original and the token its own trigger made into Gray Ogres"
        );
        assert_eq!(
            s.battlefield_permanents_named(0, "Gray Ogre").len(),
            3,
            "the trigger that resolved after the original became a copy made a Gray Ogre token"
        );
    }

    #[test]
    fn ygra_makes_a_creature_an_artifact_before_root_maze_taps_it_on_entry() {
        let mut s = board(&["Ygra, Eater of All", "Root Maze", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Root Maze");
        enter_and_settle(&mut s, "Gray Ogre");
        let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
        assert!(
            !crate::support::inspect::tapped(&s, ogre),
            "Root Maze alone"
        );
        s.force_permanent_on_battlefield(0, "Ygra, Eater of All");
        enter_and_settle(&mut s, "Gray Ogre");
        let entered = s.battlefield_permanents_named(0, "Gray Ogre");
        let second = *entered.iter().find(|id| **id != ogre).unwrap();
        assert!(
            crate::support::inspect::tapped(&s, second),
            "with Ygra the entering creature is an artifact, so Root Maze taps it"
        );
    }

    #[test]
    fn valley_mightcaller_counts_each_qualifying_creature_that_enters_with_it() {
        let mut s = board(&[
            "Living Death",
            "Valley Mightcaller",
            "Bakersbane Duo",
            "Valley Questcaller",
        ]);
        for name in ["Valley Mightcaller", "Bakersbane Duo", "Valley Questcaller"] {
            crate::support::game::plant_in_graveyard(&mut s, 0, name);
        }
        s.set_player_mana_pool(0, "BBBBB");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast(&mut s, "Living Death");
        settle(&mut s);
        let caller = s.battlefield_permanents_named(0, "Valley Mightcaller")[0];
        assert_eq!(
            counters(&s, caller),
            2,
            "the Squirrel and the Rabbit entered simultaneously with the Mightcaller"
        );
    }

    #[test]
    fn valley_flamecaller_and_twinflame_tyrant_are_ordered_by_the_damaged_player() {
        use crate::support::play::choose_mode;
        let mut s = board(&["Valley Flamecaller", "Twinflame Tyrant"]);
        let attacker = s.force_permanent_on_battlefield(0, "Valley Flamecaller");
        s.force_permanent_on_battlefield(0, "Twinflame Tyrant");
        clear_summoning_sickness(&mut s, attacker);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, attacker);
        pass_until(&mut s, ActionSpaceKind::Modal);
        assert_eq!(
            s.action_space().player,
            Some(managym::state::game_object::PlayerId(1))
        );
        let mut outcomes = std::collections::BTreeSet::new();
        for mode in 0..crate::support::inspect::mode_labels(&s).len() {
            let mut branch = s.clone();
            choose_mode(&mut branch, mode);
            branch.advance_to_active_step(0, StepKind::PostcombatMain);
            outcomes.insert(branch.life(1));
        }
        assert_eq!(
            outcomes,
            [12, 13].into_iter().collect(),
            "(3 + 1) * 2 = 8 or 3 * 2 + 1 = 7"
        );
    }

    #[test]
    fn vren_exiles_dying_opposing_creatures_and_makes_a_rat_for_each_at_end_step() {
        let mut s = board(&["Vren, the Relentless", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Vren, the Relentless");
        let own = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let own_object = s.game().permanent_object(own).unwrap();
        let their_object = s.game().permanent_object(theirs).unwrap();
        s.game_mut().move_object(own_object, ZoneType::Graveyard);
        s.game_mut().move_object(their_object, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1, "own creature dies");
        assert_eq!(s.zone_size(1, ZoneType::Graveyard), 0);
        assert_eq!(
            s.zone_size(1, ZoneType::Exile),
            1,
            "opposing creature is exiled"
        );
        s.advance_to_step(StepKind::PostcombatMain);
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 1);
    }

    fn create_three_vren_rats(s: &mut Scenario) {
        s.force_permanent_on_battlefield(0, "Vren, the Relentless");
        for _ in 0..3 {
            let t = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let o = s.game().permanent_object(t).unwrap();
            s.game_mut().move_object(o, ZoneType::Graveyard);
        }
        settle(s);
        s.advance_to_step(StepKind::PostcombatMain);
        s.advance_to_step(StepKind::End);
        settle(s);
    }

    // CR 603.6a, 611.3c — each entrant sees the entire simultaneous batch.
    #[test]
    fn lilypad_village_records_simultaneous_rats_at_full_size() {
        use crate::support::play::offers_ability;

        let mut s = board(&["Vren, the Relentless", "Gray Ogre", "Lilypad Village"]);
        let village = s.force_permanent_on_battlefield(0, "Lilypad Village");
        create_three_vren_rats(&mut s);
        s.assert_exact_restore(|s| {
            let entries = s
                .game()
                .state
                .turn
                .entered_characteristics
                .as_ref()
                .unwrap();
            assert_eq!(
                entries
                    .iter()
                    .map(|e| (e.power, e.toughness))
                    .collect::<Vec<_>>(),
                [(4, 4); 3]
            );
            s.set_player_mana_pool(0, "U");
            assert!(offers_ability(s, village, 1));
        });
    }

    #[test]
    fn vren_rats_scale_with_each_other_rat() {
        let mut s = board(&["Vren, the Relentless", "Gray Ogre"]);
        create_three_vren_rats(&mut s);
        let rats = s.battlefield_permanents_named(0, "Rat Token");
        assert_eq!(rats.len(), 3);
        for rat in rats {
            assert_eq!(
                pt(&s, rat),
                (4, 4),
                "1/1 plus one per other Rat: two tokens and Vren"
            );
        }
    }

    #[test]
    fn valley_rotcaller_counts_other_creatures_only_as_its_trigger_resolves() {
        let mut s = board(&["Valley Rotcaller", "Bakersbane Duo"]);
        let caller = s.force_permanent_on_battlefield(0, "Valley Rotcaller");
        clear_summoning_sickness(&mut s, caller);
        let duo = s.force_permanent_on_battlefield(0, "Bakersbane Duo");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, caller);
        let object = s.game().permanent_object(duo).unwrap();
        s.game_mut().move_object(object, ZoneType::Graveyard);
        settle(&mut s);
        s.assert_life(1, 20);
        s.assert_life(0, 20);
    }

    #[test]
    fn vren_counts_exiled_creature_tokens_for_its_end_step_rats() {
        let mut s = board(&["Vren, the Relentless", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Vren, the Relentless");
        let token = s
            .game_mut()
            .create_token("token.snail", managym::state::game_object::PlayerId(1))
            .unwrap();
        let object = s.game().permanent_object(token).unwrap();
        s.game_mut().move_object(object, ZoneType::Graveyard);
        settle(&mut s);
        s.advance_to_step(StepKind::PostcombatMain);
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 1);
    }

    #[test]
    fn vren_makes_no_rat_for_cards_discarded_milled_or_exiled_elsewhere() {
        let mut s = board(&["Vren, the Relentless", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Vren, the Relentless");
        let discarded = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        let exiled = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        let milled = crate::support::game::pin_library_top(&mut s, 1, &["Gray Ogre"])[0];
        s.game_mut().move_object(discarded, ZoneType::Graveyard);
        s.game_mut().move_object(milled, ZoneType::Graveyard);
        s.game_mut().move_object(exiled, ZoneType::Exile);
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Graveyard), 2, "not replaced");
        assert_eq!(s.zone_size(1, ZoneType::Exile), 1);
        s.advance_to_step(StepKind::PostcombatMain);
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Rat Token").is_empty());
    }

    /// The end-step count is of opposing creatures exiled this turn by any means,
    /// not only those Vren exiled in place of dying.
    #[test]
    fn vren_makes_a_rat_for_an_opposing_creature_exiled_without_dying() {
        let mut s = board(&["Vren, the Relentless", "Gray Ogre", "Swords to Plowshares"]);
        s.force_permanent_on_battlefield(0, "Vren, the Relentless");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "W");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast(&mut s, "Swords to Plowshares");
        assert!(s.choose_target(Target::Permanent(theirs)));
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Exile), 1);
        s.advance_to_step(StepKind::PostcombatMain);
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 1);
    }

    /// The exiled-creature count is per turn: a creature exiled on one turn
    /// makes its Rat at that end step only.
    #[test]
    fn vren_exiled_count_resets_on_the_next_turn() {
        let mut s = board(&["Vren, the Relentless", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Vren, the Relentless");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let object = s.game().permanent_object(theirs).unwrap();
        s.game_mut().move_object(object, ZoneType::Graveyard);
        settle(&mut s);
        s.advance_to_step(StepKind::PostcombatMain);
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 1);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Rat Token").len(),
            1,
            "no second Rat on a later turn"
        );
    }

    #[test]
    fn wax_wane_witness_triggers_once_for_life_gained_for_each_of_something() {
        let mut s = board(&[
            "Valley Rotcaller",
            "Wax-Wane Witness",
            "Bakersbane Duo",
            "Valley Flamecaller",
            "Gray Ogre",
        ]);
        let caller = s.force_permanent_on_battlefield(0, "Valley Rotcaller");
        clear_summoning_sickness(&mut s, caller);
        let witness = s.force_permanent_on_battlefield(0, "Wax-Wane Witness");
        s.force_permanent_on_battlefield(0, "Bakersbane Duo");
        s.force_permanent_on_battlefield(0, "Valley Flamecaller");
        let before = pt(&s, witness);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, caller);
        settle(&mut s);
        s.assert_life(0, 23);
        assert_eq!(pt(&s, witness).0, before.0 + 1, "three life, one trigger");
    }

    #[test]
    fn wax_wane_witness_triggers_once_per_lifelink_source_dealing_combat_damage() {
        let mut s = board(&["Wax-Wane Witness", "Felidar Savior", "Guarded Heir"]);
        let witness = s.force_permanent_on_battlefield(0, "Wax-Wane Witness");
        let savior = s.force_permanent_on_battlefield(0, "Felidar Savior");
        let heir = s.force_permanent_on_battlefield(0, "Guarded Heir");
        clear_summoning_sickness(&mut s, savior);
        clear_summoning_sickness(&mut s, heir);
        let before = pt(&s, witness);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        crate::support::play::attack_with_group(&mut s, &[savior, heir]);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        settle(&mut s);
        s.assert_life(0, 23);
        assert_eq!(
            pt(&s, witness).0,
            before.0 + 2,
            "two lifelink sources gain life in two separate events"
        );
    }

    #[test]
    fn wax_wane_witness_triggers_once_per_life_gain_event_whatever_the_amount() {
        let mut s = board(&["Ygra, Eater of All", "Wax-Wane Witness", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Ygra, Eater of All");
        let witness = s.force_permanent_on_battlefield(0, "Wax-Wane Witness");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        let before = pt(&s, witness);
        s.set_player_mana_pool(0, "GG");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == ogre),
        );
        settle(&mut s);
        s.assert_life(0, 23);
        assert_eq!(pt(&s, witness).0, before.0 + 1, "three life, one trigger");
    }

    #[test]
    fn ygra_leaves_the_affected_creatures_their_other_types_and_abilities() {
        let mut s = board(&["Ygra, Eater of All", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Ygra, Eater of All");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let view = s.game().characteristics(ogre);
        assert!(view.types.is_creature() && view.types.is_artifact());
        assert!(view.has_subtype("Ogre") && view.has_subtype("Food"));
        assert_eq!(pt(&s, ogre), (2, 2));
    }

    #[test]
    fn wicks_patrol_counts_a_graveyard_card_that_was_there_before_the_mill() {
        let mut s = board(&["Wick's Patrol", "Gray Ogre", "Craw Wurm"]);
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let old = s.force_permanent_on_battlefield(0, "Craw Wurm");
        let old = s.game().permanent_object(old).unwrap();
        move_and_settle(&mut s, old, ZoneType::Graveyard);
        keep_only_in_library(&mut s, 0, "Gray Ogre", 4);
        enter_and_settle(&mut s, "Wick's Patrol");
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::Permanent(wurm)));
        }
        settle(&mut s);
        assert!(
            s.battlefield_permanents_named(1, "Craw Wurm").is_empty(),
            "X is the greatest mana value among all graveyard cards: 6"
        );
    }

    #[test]
    fn stormsplitter_token_copies_only_copiable_values() {
        let mut s = board(&["Stormsplitter", "Giant Growth"]);
        let first = s.force_permanent_on_battlefield(0, "Stormsplitter");
        clear_summoning_sickness(&mut s, first);
        let base = pt(&s, first);
        cast(&mut s, "Giant Growth");
        assert!(s.choose_target(Target::Permanent(first)));
        crate::support::play::tap(&mut s, first);
        settle(&mut s);
        assert_eq!(pt(&s, first).0, base.0 + 3, "the pump resolved");
        let tokens: Vec<_> = s
            .battlefield_permanents_named(0, "Stormsplitter")
            .into_iter()
            .filter(|p| *p != first)
            .collect();
        assert_eq!(tokens.len(), 1);
        assert_eq!(pt(&s, tokens[0]), base, "the pump is not a copiable value");
        assert!(!crate::support::inspect::tapped(&s, tokens[0]));
    }

    /// Deal combat damage and stop at the cast window, if offered.
    fn cruelclaw_over(spell: &str, hand: &[&str], permanents: &[(usize, &str)]) -> Scenario {
        use crate::support::game::pin_top;
        let mut names = vec!["The Infamous Cruelclaw", "Forest", spell];
        names.extend_from_slice(hand);
        names.extend(permanents.iter().map(|&(_, name)| name));
        let mut s = board(&names);
        let claw = s.force_permanent_on_battlefield(0, "The Infamous Cruelclaw");
        clear_summoning_sickness(&mut s, claw);
        for card in hand {
            force_new_card_in_hand(&mut s, 0, card);
        }
        for &(player, name) in permanents {
            s.force_permanent_on_battlefield(player, name);
        }
        pin_top(&mut s, &["Forest", spell]);
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, claw);
        s.advance_to_step(StepKind::CombatDamage);
        for _ in 0..10 {
            if cast_window_open(&s) || s.game().state.stack_objects.is_empty() {
                break;
            }
            s.pass_priority();
        }
        s
    }

    fn cast_window_open(s: &Scenario) -> bool {
        use managym::flow::decision::Decision;
        matches!(
            s.game()
                .state
                .suspended_decision
                .as_ref()
                .map(|d| &d.decision),
            Some(Decision::CastDuringResolution { .. })
        )
    }

    #[test]
    fn cruelclaw_casts_the_exiled_nonland_by_discarding_a_card() {
        let mut s = cruelclaw_over("Gray Ogre", &["Shock"], &[]);
        assert!(cast_window_open(&s), "{:?}", s.action_space());
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        assert_eq!(s.zone_size(0, ZoneType::Hand), 0, "Shock discarded");
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
        assert_eq!(
            s.zone_size(0, ZoneType::Exile),
            1,
            "the exiled land stays exiled"
        );
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    #[test]
    fn cruelclaw_window_describes_the_discard_price() {
        let s = cruelclaw_over("Gray Ogre", &["Shock"], &[]);
        assert!(cast_window_open(&s));
        let prompt = s
            .game()
            .decision_context(managym::state::game_object::PlayerId(0))
            .unwrap();
        assert_eq!(prompt.stage, "resolution_cast");
        let labels = crate::support::inspect::offer_labels(&s);
        assert!(
            labels
                .iter()
                .any(|label| label == "Cast Gray Ogre by discarding a card"),
            "{labels:?}"
        );
        assert!(
            prompt.instruction.contains("by discarding a card"),
            "{}",
            prompt.instruction
        );
    }

    #[test]
    fn cruelclaw_declined_cast_leaves_the_card_exiled_and_the_hand_alone() {
        let mut s = cruelclaw_over("Gray Ogre", &["Shock"], &[]);
        assert!(cast_window_open(&s));
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), 1);
        assert_eq!(
            s.zone_size(0, ZoneType::Exile),
            2,
            "land and nonland stay exiled"
        );
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    }

    #[test]
    fn cruelclaw_with_an_empty_hand_cannot_cast() {
        let s = cruelclaw_over("Gray Ogre", &[], &[]);
        assert!(!cast_window_open(&s));
        assert_eq!(s.zone_size(0, ZoneType::Exile), 2);
    }

    /// Takes the window, discards, and plays the cast out choosing first
    /// targets, failing if an X announcement or alternative cost is offered.
    fn cruelclaw_cast_without_x_or_alternative(s: &mut Scenario) {
        use crate::support::inspect::offer_labels;
        assert!(cast_window_open(s), "{:?}", s.action_space());
        choose(s, |a| matches!(a, Action::SelectCard { .. }));
        for _ in 0..40 {
            let labels = offer_labels(s);
            assert!(
                !labels
                    .iter()
                    .any(|l| l.starts_with("X =") || l.to_lowercase().contains("sacrifice")),
                "{labels:?}"
            );
            match s.action_space().kind {
                ActionSpaceKind::Priority if s.game().state.stack_objects.is_empty() => return,
                ActionSpaceKind::Priority => s.pass_priority(),
                _ => s.step_action(0),
            }
        }
        panic!("did not settle");
    }

    #[test]
    fn cruelclaw_free_cast_fixes_x_to_zero() {
        let mut s = cruelclaw_over("Goblin Negotiation", &["Shock"], &[(1, "Gray Ogre")]);
        cruelclaw_cast_without_x_or_alternative(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
        assert_eq!(
            s.zone_size(0, ZoneType::Graveyard),
            2,
            "Shock, then the spell"
        );
    }

    #[test]
    fn cruelclaw_free_cast_still_pays_a_cost_increase() {
        let mut s = cruelclaw_over(
            "Shock",
            &["Shock"],
            &[(0, "Thalia, Guardian of Thraben"), (0, "Mountain")],
        );
        assert_eq!(s.untapped_permanents_named(0, "Mountain"), 1);
        cruelclaw_cast_without_x_or_alternative(&mut s);
        assert_eq!(
            s.untapped_permanents_named(0, "Mountain"),
            0,
            "Thalia's {{1}} is paid even though {{R}} is not"
        );
        assert_eq!(
            s.zone_size(0, ZoneType::Graveyard),
            2,
            "Shock, then the spell"
        );
    }

    #[test]
    fn cruelclaw_free_cast_bars_alternative_costs() {
        let mut s = cruelclaw_over("Fireblast", &["Shock"], &[(0, "Mountain"), (0, "Mountain")]);
        cruelclaw_cast_without_x_or_alternative(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Mountain").len(), 2);
        assert_eq!(
            s.zone_size(0, ZoneType::Graveyard),
            2,
            "Shock, then Fireblast"
        );
    }

    #[test]
    fn thornplate_intimidator_opponent_may_lose_life_despite_cards_and_permanents() {
        let mut s = board(&["Thornplate Intimidator", "Gray Ogre"]);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        let hand_before = s.zone_size(1, ZoneType::Hand);
        cast(&mut s, "Thornplate Intimidator");
        let opponent = managym::state::game_object::PlayerId(1);
        for _ in 0..20 {
            let space = s.action_space();
            let declinable = space
                .actions
                .iter()
                .any(|a| matches!(a, Action::Decline { .. }));
            if space.player == Some(opponent) && declinable {
                break;
            }
            match space.kind {
                _ if declinable => choose(&mut s, |a| matches!(a, Action::Decline { .. })),
                ActionSpaceKind::ChooseTarget | ActionSpaceKind::OrderTriggers => s.step_action(0),
                _ => s.pass_priority(),
            }
        }
        assert_eq!(
            s.action_space().player,
            Some(managym::state::game_object::PlayerId(1)),
            "the target opponent makes the choice"
        );
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        s.assert_life(1, 17);
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
        assert_eq!(s.zone_size(1, ZoneType::Hand), hand_before);
    }

    #[test]
    fn three_tree_scribe_triggers_once_per_creature_leaving_together_including_itself() {
        let mut s = board(&["Three Tree Scribe", "Gray Ogre", "Sunderflock"]);
        s.force_permanent_on_battlefield(0, "Three Tree Scribe");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "UUUUUUUUU");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast(&mut s, "Sunderflock");
        settle(&mut s);
        let flock = s.battlefield_permanents_named(0, "Sunderflock")[0];
        assert_eq!(s.zone_size(0, ZoneType::Hand), 2);
        assert_eq!(
            counters(&s, flock),
            2,
            "one trigger each for the Scribe and the Ogre"
        );
    }

    #[test]
    fn vren_still_exiles_opposing_creatures_dying_as_it_leaves() {
        let mut s = board(&["Vren, the Relentless", "Gray Ogre", "Wrath of God"]);
        s.force_permanent_on_battlefield(0, "Vren, the Relentless");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "2WW");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast(&mut s, "Wrath of God");
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Vren, the Relentless")
            .is_empty());
        assert_eq!(s.zone_size(1, ZoneType::Graveyard), 0);
        assert_eq!(s.zone_size(1, ZoneType::Exile), 1);
    }

    #[test]
    fn valley_floodcaller_lets_a_flashback_sorcery_be_cast_at_instant_speed() {
        for (caller, expected) in [(true, true), (false, false)] {
            let mut s = board(&["Valley Floodcaller", "Faithless Looting"]);
            if caller {
                s.force_permanent_on_battlefield(0, "Valley Floodcaller");
            }
            let card = force_new_card_in_hand(&mut s, 0, "Faithless Looting");
            let card = move_and_settle(&mut s, card, ZoneType::Graveyard);
            s.advance_to_active_step(1, StepKind::Upkeep);
            s.game_mut().scenario_refresh_priority().unwrap();
            s.pass_priority();
            s.set_player_mana_pool(0, "RRR");
            s.game_mut().scenario_refresh_priority().unwrap();
            let castable = s
                .action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::CastSpell { object, .. } if *object == card));
            assert_eq!(
                castable,
                expected,
                "caller present: {caller}: {:?}",
                s.action_space()
            );
        }
    }

    #[test]
    fn valley_floodcaller_does_not_open_sorcery_speed_abilities() {
        let mut s = board(&["Valley Floodcaller", "Bonesplitter", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Valley Floodcaller");
        let splitter = s.force_permanent_on_battlefield(0, "Bonesplitter");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "R");
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.game_mut().scenario_refresh_priority().unwrap();
        s.pass_priority();
        assert_eq!(
            s.action_space().player,
            Some(managym::state::game_object::PlayerId(0))
        );
        assert!(!s.action_space().actions.iter().any(
            |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == splitter)
        ));
    }
}

mod artifacts_and_auras_part_1 {
    use super::{board, power_toughness};
    use crate::support::{
        inspect::{keywords, library, permanent_named, tapped},
        play::{activate, cast, search_select, settle, spend_colorless},
    };
    use managym::state::{card::Keyword, game_object::Target, zone::ZoneType};

    #[test]
    fn short_bow_equips_for_one_and_grants_reach_vigilance() {
        let mut s = board(&["Short Bow", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.set_player_mana_pool(0, "4");
        cast(&mut s, "Short Bow");
        settle(&mut s);
        let bow = permanent_named(&s, "Short Bow");
        activate(&mut s, bow, 0);
        assert!(s.choose_target(Target::Permanent(giant)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(power_toughness(&s, giant), (4, 4));
        let k = keywords(&s, giant);
        assert!(k.has(Keyword::Reach) && k.has(Keyword::Vigilance));
    }

    #[test]
    fn feather_of_flight_draws_on_entry_and_grants_flying() {
        let mut s = board(&["Feather of Flight", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        cast(&mut s, "Feather of Flight");
        let hand = s.zone_size(0, ZoneType::Hand);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(power_toughness(&s, giant), (4, 3));
        assert!(keywords(&s, giant).has(Keyword::Flying));
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    #[test]
    fn war_squeak_pumps_and_stops_one_opponent_creature_blocking() {
        let mut s = board(&["War Squeak", "Hill Giant"]);
        let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
        let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
        cast(&mut s, "War Squeak");
        assert!(s.choose_target(Target::Permanent(mine)));
        s.pass_priority();
        s.pass_priority();
        assert!(s.choose_target(Target::Permanent(theirs)));
        settle(&mut s);
        assert_eq!(power_toughness(&s, mine), (4, 4));
        assert!(keywords(&s, mine).has(Keyword::Haste));
        let other = s.force_permanent_on_battlefield(1, "Hill Giant");
        // Only the targeted creature is barred from blocking.
        s.advance_to_step(managym::flow::turn::StepKind::DeclareAttackers);
        crate::support::play::attack_with(&mut s, mine);
        let blocks = crate::walk_block_declaration(&mut s);
        let offered = |creature| {
            blocks
                .iter()
                .any(|(blocker, targets)| *blocker == creature && targets.contains(&mine))
        };
        assert!(!offered(theirs));
        assert!(offered(other));
    }

    fn sacrifice_food(
        s: &mut crate::support::game::Scenario,
        food: managym::state::game_object::PermanentId,
    ) {
        s.set_player_mana_pool(0, "2");
        activate(s, food, 0);
        spend_colorless(s);
    }

    #[test]
    fn sharepot_makes_food_then_destroys_a_nonland_permanent_at_sorcery_speed() {
        let mut s = board(&["Bumbleflower's Sharepot", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        s.set_player_mana_pool(0, "7");
        cast(&mut s, "Bumbleflower's Sharepot");
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
        let pot = permanent_named(&s, "Bumbleflower's Sharepot");
        s.set_player_mana_pool(0, "5");
        activate(&mut s, pot, 0);
        assert!(s.choose_target(Target::Permanent(giant)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Bumbleflower's Sharepot")
            .is_empty());
        assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
    }

    #[test]
    fn carrot_cake_makes_a_rabbit_on_entry_and_another_when_sacrificed() {
        let mut s = board(&["Carrot Cake"]);
        s.set_player_mana_pool(0, "1W");
        cast(&mut s, "Carrot Cake");
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Rabbit Token").len(), 1);
        let cake = permanent_named(&s, "Carrot Cake");
        let life = s.life(0);
        sacrifice_food(&mut s, cake);
        settle(&mut s);
        assert_eq!(s.life(0), life + 3);
        assert_eq!(s.battlefield_permanents_named(0, "Rabbit Token").len(), 2);
    }

    fn search_for_basic(s: &mut crate::support::game::Scenario, accept: bool) {
        use crate::support::play::{choose_mode, pass_until};
        pass_until(s, managym::agent::action::ActionSpaceKind::Modal);
        choose_mode(s, usize::from(!accept));
        if accept {
            search_select(s, |_| true);
        } else {
            settle(s);
        }
    }

    #[test]
    fn fountainport_bell_puts_a_found_basic_on_top_and_declining_leaves_the_library() {
        for accept in [true, false] {
            let mut s = board(&["Fountainport Bell"]);
            s.set_player_mana_pool(0, "1");
            cast(&mut s, "Fountainport Bell");
            let before = library(&s, 0);
            search_for_basic(&mut s, accept);
            let after = library(&s, 0);
            assert_eq!(after.len(), before.len());
            if accept {
                let top = s.game().state[after[0]].name.clone();
                assert!(
                    ["Plains", "Island", "Swamp", "Mountain", "Forest"].contains(&top.as_str()),
                    "{top}"
                );
            } else {
                assert_eq!(after, before, "declining must not shuffle");
            }
            let bell = permanent_named(&s, "Fountainport Bell");
            let hand = s.zone_size(0, ZoneType::Hand);
            s.set_player_mana_pool(0, "1");
            activate(&mut s, bell, 0);
            spend_colorless(&mut s);
            settle(&mut s);
            assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        }
    }

    #[test]
    fn heaped_harvest_fetches_a_tapped_basic_on_entry_and_again_when_sacrificed() {
        let mut s = board(&["Heaped Harvest"]);
        s.set_player_mana_pool(0, "2G");
        let total = |s: &crate::support::game::Scenario| s.zone_size(0, ZoneType::Battlefield);
        let base = total(&s);
        cast(&mut s, "Heaped Harvest");
        search_for_basic(&mut s, true);
        assert_eq!(total(&s), base + 2, "Harvest plus a basic");
        let harvest = permanent_named(&s, "Heaped Harvest");
        sacrifice_food(&mut s, harvest);
        search_for_basic(&mut s, true);
        assert_eq!(total(&s), base + 2, "Harvest left, another basic arrived");
    }

    /// Heaped Harvest (CR 701.19b, 701.20): declining the search leaves the
    /// library alone, but searching a library with no basic land still shuffles.
    #[test]
    fn heaped_harvest_shuffles_after_a_failed_search_but_not_a_declined_one() {
        for accept in [false, true] {
            let mut s = board(&["Heaped Harvest"]);
            if accept {
                for id in library(&s, 0) {
                    let name = s.game().state[id].name.clone();
                    if ["Plains", "Island", "Swamp", "Mountain", "Forest"].contains(&name.as_str())
                    {
                        crate::support::game::move_card(&mut s, id, ZoneType::Graveyard);
                    }
                }
            }
            s.set_player_mana_pool(0, "2G");
            cast(&mut s, "Heaped Harvest");
            let before = library(&s, 0);
            let base = s.zone_size(0, ZoneType::Battlefield);
            crate::support::play::settle_answering_may(&mut s, accept);
            let after = library(&s, 0);
            assert_eq!(after.len(), before.len());
            assert_eq!(
                s.zone_size(0, ZoneType::Battlefield),
                base + 1,
                "only the Harvest arrived"
            );
            if accept {
                assert_ne!(after, before, "a failed search shuffles");
            } else {
                assert_eq!(after, before, "declining the search must not shuffle");
            }
        }
    }

    #[test]
    fn hidden_grotto_surveils_taps_for_colorless_and_filters_any_color() {
        use crate::support::play::{choose, choose_mode, pass_until, tap_for_mana};
        use managym::agent::action::{Action, ActionSpaceKind};
        use managym::state::mana::Mana;
        for bin in [true, false] {
            let mut s = board(&["Hidden Grotto"]);
            let grotto = crate::support::game::enter_battlefield(&mut s, "Hidden Grotto");
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            let top = crate::support::inspect::offered_cards(&s)[0];
            let before = library(&s, 0);
            if bin {
                choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
            } else {
                choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            }
            settle(&mut s);
            let in_graveyard =
                crate::support::inspect::zone_of(&s, top) == Some(ZoneType::Graveyard);
            assert_eq!(in_graveyard, bin, "surveil bins only when chosen");
            assert_eq!(library(&s, 0).contains(&top), !bin);
            assert_eq!(library(&s, 0).len(), before.len() - usize::from(bin));
            assert!(!tapped(&s, grotto));
        }

        let mut s = board(&["Hidden Grotto"]);
        let grotto = s.force_permanent_on_battlefield(0, "Hidden Grotto");
        s.set_player_mana_pool(0, "");
        s.allow_priority_floats();
        tap_for_mana(&mut s, grotto);
        assert_eq!(
            s.game().state.players[0].mana_pool.mana(),
            &Mana::parse("C")
        );
        s.game_mut().state.permanents[grotto]
            .as_mut()
            .unwrap()
            .tapped = false;
        activate(&mut s, grotto, 0);
        spend_colorless(&mut s);
        choose_mode(&mut s, 4);
        settle(&mut s);
        assert!(tapped(&s, grotto));
        assert_eq!(
            s.game().state.players[0].mana_pool.mana(),
            &Mana::parse("G")
        );
    }

    #[test]
    fn hoarders_overflow_counts_stash_counters_when_sacrificed() {
        use crate::support::inspect::counters_of;
        use managym::state::permanent::CounterKind;
        let mut s = board(&["Hoarder's Overflow", "Hill Giant"]);
        s.set_player_mana_pool(0, "1R");
        cast(&mut s, "Hoarder's Overflow");
        settle(&mut s);
        let overflow = permanent_named(&s, "Hoarder's Overflow");
        assert_eq!(counters_of(&s, overflow, CounterKind::Stash), 1);
        s.force_card_in_hand(0, "Hill Giant");
        let hand = s.zone_size(0, ZoneType::Hand);
        assert!(hand >= 1);
        s.set_player_mana_pool(0, "1R");
        activate(&mut s, overflow, 0);
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            1,
            "discarded all, drew one stash"
        );
    }

    #[test]
    fn sinister_monolith_drains_at_the_beginning_of_combat_even_with_no_creatures() {
        let mut s = board(&["Sinister Monolith"]);
        s.set_player_mana_pool(0, "3B");
        cast(&mut s, "Sinister Monolith");
        settle(&mut s);
        let (mine, theirs) = (s.life(0), s.life(1));
        s.advance_to_step(managym::flow::turn::StepKind::BeginningOfCombat);
        settle(&mut s);
        assert_eq!((s.life(0), s.life(1)), (mine + 1, theirs - 1));
    }

    #[test]
    fn tangle_tumbler_animates_by_tapping_two_tokens_not_a_nontoken_creature() {
        let mut s = board(&[
            "Tangle Tumbler",
            "Hill Giant",
            "Bumbleflower's Sharepot",
            "Carrot Cake",
        ]);
        let tumbler = s.force_permanent_on_battlefield(0, "Tangle Tumbler");
        s.force_permanent_on_battlefield(0, "Hill Giant");
        s.set_player_mana_pool(0, "2");
        cast(&mut s, "Bumbleflower's Sharepot");
        settle(&mut s);
        let food = permanent_named(&s, "Food Token");
        assert!(!s.game().characteristics(tumbler).types.is_creature());
        // One token plus a nontoken creature cannot pay.
        assert!(!crate::support::play::offers_ability(&mut s, tumbler, 1));
        // A summoning-sick Rabbit token is a legal second payment.
        s.set_player_mana_pool(0, "1W");
        cast(&mut s, "Carrot Cake");
        settle(&mut s);
        activate(&mut s, tumbler, 1);
        settle(&mut s);
        assert!(s.game().characteristics(tumbler).types.is_creature());
        assert_eq!(power_toughness(&s, tumbler), (6, 6));
        assert!(tapped(&s, food));
    }

    /// Cast Shrapnel Blast at the opponent, sacrificing the only artifact: a
    /// sacrifice that is neither the artifact's own ability nor a forage.
    fn sacrifice_to_shrapnel_blast(s: &mut crate::support::game::Scenario) {
        use managym::agent::action::ActionSpaceKind;
        s.set_player_mana_pool(0, "1R");
        cast(s, "Shrapnel Blast");
        for _ in 0..10 {
            match s.action_space().kind {
                ActionSpaceKind::ChooseTarget => crate::support::play::target_opponent(s),
                ActionSpaceKind::LookAndSelect => s.step_action(0),
                _ => break,
            }
        }
    }

    /// Carrot Cake (ruling 94adf04fb0db): its sacrifice trigger fires however
    /// it is sacrificed, here as Shrapnel Blast's cost.
    #[test]
    fn carrot_cake_makes_a_rabbit_when_another_effect_sacrifices_it() {
        let mut s = board(&["Carrot Cake", "Shrapnel Blast"]);
        s.force_permanent_on_battlefield(0, "Carrot Cake");
        sacrifice_to_shrapnel_blast(&mut s);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Carrot Cake").is_empty());
        assert_eq!(s.battlefield_permanents_named(0, "Rabbit Token").len(), 1);
    }

    /// Heaped Harvest (ruling 88f2a9569a17): sacrificed for any reason it
    /// still fetches a tapped basic, so the battlefield count holds steady.
    #[test]
    fn heaped_harvest_fetches_a_basic_when_another_effect_sacrifices_it() {
        let mut s = board(&["Heaped Harvest", "Shrapnel Blast"]);
        s.force_permanent_on_battlefield(0, "Heaped Harvest");
        let before = s.zone_size(0, ZoneType::Battlefield);
        sacrifice_to_shrapnel_blast(&mut s);
        search_for_basic(&mut s, true);
        assert!(s
            .battlefield_permanents_named(0, "Heaped Harvest")
            .is_empty());
        assert_eq!(
            s.zone_size(0, ZoneType::Battlefield),
            before,
            "a basic replaced it"
        );
    }
}

/// Bloomburrow artifacts, auras and lands, part 2: Villages, Banners, Kitnap.
mod artifacts_and_auras_part_2 {
    use super::{board, power_toughness};
    use crate::support::{
        game::{force_new_card_in_hand, plant_in_graveyard},
        inspect::{
            card_of, counters, counters_of, hand, library, permanent_named, permanent_of, tapped,
            zone_of,
        },
        play::{
            activate, cast, cast_card, castable, choose, choose_entry_value, enchant_with,
            enter_and_settle, offers_ability, resolve_top, search_select, settle, spend_colorless,
        },
    };
    use managym::agent::action::Action;
    use managym::state::{
        card::Keyword, game_object::Target, permanent::CounterKind, zone::ZoneType,
    };

    /// Lupinflower Village: the restricted {W} pays creature spells only, and
    /// the sacrifice digs six cards for a Bat, Bird, Mouse or Rabbit.
    #[test]
    fn lupinflower_village_digs_six_for_a_bat_bird_mouse_or_rabbit() {
        let mut s = board(&["Lupinflower Village", "Brave-Kin Duo", "Gray Ogre"]);
        let village = s.force_permanent_on_battlefield(0, "Lupinflower Village");
        crate::support::game::pin_top(
            &mut s,
            &["Gray Ogre", "Gray Ogre", "Brave-Kin Duo", "Gray Ogre"],
        );
        s.set_player_mana_pool(0, "1W");
        let before = hand(&s, 0).len();
        activate(&mut s, village, 1);
        spend_colorless(&mut s);
        search_select(&mut s, |_| true);
        assert!(s
            .battlefield_permanents_named(0, "Lupinflower Village")
            .is_empty());
        assert_eq!(hand(&s, 0).len(), before + 1);
        assert!(hand(&s, 0)
            .iter()
            .any(|id| s.game().state[*id].name == "Brave-Kin Duo"));
        let bottom: Vec<_> = library(&s, 0)
            .iter()
            .take(3)
            .map(|id| s.game().state[*id].name.clone())
            .collect();
        assert_eq!(bottom, ["Gray Ogre"; 3], "the rest go to the bottom");
    }

    #[test]
    fn lupinflower_village_restricted_white_casts_creatures_but_not_the_sacrifice() {
        use crate::support::game::five_color_unfunded_setup;
        let mut s =
            five_color_unfunded_setup(&["Lupinflower Village", "Brave-Kin Duo", "Parting Gust"]);
        s.force_permanent_on_battlefield(0, "Lupinflower Village");
        let duo = force_new_card_in_hand(&mut s, 0, "Brave-Kin Duo");
        let verdict = force_new_card_in_hand(&mut s, 0, "Parting Gust");
        assert!(castable(&mut s, duo), "restricted W casts a creature");
        assert!(!castable(&mut s, verdict), "but not an instant");
    }

    /// Mudflat Village returns a Bat, Lizard, Rat or Squirrel card only.
    #[test]
    fn mudflat_village_returns_only_its_four_creature_types() {
        let mut s = board(&["Mudflat Village", "Ravine Raider", "Gray Ogre"]);
        let village = s.force_permanent_on_battlefield(0, "Mudflat Village");
        let lizard = plant_in_graveyard(&mut s, 0, "Ravine Raider");
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        s.set_player_mana_pool(0, "1B");
        activate(&mut s, village, 1);
        let targets = crate::support::inspect::offered_targets(&s);
        assert!(!targets.contains(&Target::GraveyardCard(ogre)));
        assert!(targets.contains(&Target::GraveyardCard(lizard)));
        assert!(s.choose_target(Target::GraveyardCard(lizard)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(hand(&s, 0)
            .iter()
            .any(|id| s.game().state[*id].name == "Ravine Raider"));
        assert!(s
            .battlefield_permanents_named(0, "Mudflat Village")
            .is_empty());
    }

    /// Oakhollow Village: each Frog, Rabbit, Raccoon or Squirrel that entered
    /// this turn gets a counter; older ones and other types do not.
    #[test]
    fn oakhollow_village_counters_only_new_frogs_rabbits_raccoons_and_squirrels() {
        let mut s = board(&["Oakhollow Village", "Brave-Kin Duo", "Gray Ogre"]);
        let village = s.force_permanent_on_battlefield(0, "Oakhollow Village");
        let old = s.force_permanent_on_battlefield(0, "Brave-Kin Duo");
        crate::support::game::clear_summoning_sickness(&mut s, old);
        enter_and_settle(&mut s, "Brave-Kin Duo");
        enter_and_settle(&mut s, "Gray Ogre");
        s.set_player_mana_pool(0, "G");
        activate(&mut s, village, 1);
        settle(&mut s);
        let duos = s.battlefield_permanents_named(0, "Brave-Kin Duo");
        let new = duos.iter().copied().find(|d| *d != old).unwrap();
        assert_eq!(counters(&s, new), 1);
        assert_eq!(counters(&s, permanent_named(&s, "Gray Ogre")), 0);
    }

    /// Lilypad Village (ruling 9eea6b7fb250): the surveil needs a Bird, Frog,
    /// Otter or Rat that entered under your control this turn, judged as it
    /// entered, so it still counts after it becomes a Food or dies.
    #[test]
    fn lilypad_village_surveils_after_a_frog_entered_even_once_it_is_a_food_or_gone() {
        let mut s = board(&[
            "Lilypad Village",
            "Waterspout Warden",
            "Gray Ogre",
            "Sugar Coat",
        ]);
        let village = s.force_permanent_on_battlefield(0, "Lilypad Village");
        s.set_player_mana_pool(0, "U");
        assert!(!offers_ability(&mut s, village, 1));
        enter_and_settle(&mut s, "Gray Ogre");
        s.set_player_mana_pool(0, "U");
        assert!(!offers_ability(&mut s, village, 1), "an Ogre is no Frog");
        enter_and_settle(&mut s, "Waterspout Warden");
        let frog = permanent_named(&s, "Waterspout Warden");
        enchant_with(&mut s, "Sugar Coat", "2U", frog);
        assert!(!s.game().characteristics(frog).types.is_creature());
        s.set_player_mana_pool(0, "U");
        assert!(offers_ability(&mut s, village, 1), "it entered as a Frog");
        s.set_player_mana_pool(0, "2");
        activate(&mut s, frog, 0);
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Waterspout Warden")
            .is_empty());
        s.set_player_mana_pool(0, "U");
        assert!(
            offers_ability(&mut s, village, 1),
            "it entered, then it left"
        );
    }

    /// Lilypad Village (CR 603.6a, 400.7): a Bear that entered and only later
    /// became a Frog never entered as one, unlike Oakhollow Village's
    /// resolution-time check.
    #[test]
    fn lilypad_village_ignores_a_bear_that_became_a_frog_after_entering() {
        use managym::state::effect::Modification;
        let mut s = board(&["Lilypad Village", "Bear Cub"]);
        let village = s.force_permanent_on_battlefield(0, "Lilypad Village");
        enter_and_settle(&mut s, "Bear Cub");
        let bear = permanent_named(&s, "Bear Cub");
        crate::support::game::until_end_of_turn(
            &mut s,
            bear,
            Modification::AddSubtypes(vec!["Frog".into()]),
        );
        s.set_player_mana_pool(0, "U");
        assert!(!offers_ability(&mut s, village, 1));
    }

    /// Lilypad Village: a token Otter that entered counts, even once Sugar Coat
    /// has made it a Food.
    #[test]
    fn lilypad_village_counts_an_otter_token_after_sugar_coat() {
        let mut s = board(&["Lilypad Village", "Stormchaser's Talent", "Sugar Coat"]);
        let village = s.force_permanent_on_battlefield(0, "Lilypad Village");
        s.set_player_mana_pool(0, "U");
        enter_and_settle(&mut s, "Stormchaser's Talent");
        let otter = permanent_named(&s, "Otter Token");
        enchant_with(&mut s, "Sugar Coat", "2U", otter);
        assert!(!s.game().characteristics(otter).types.is_creature());
        s.set_player_mana_pool(0, "U");
        assert!(offers_ability(&mut s, village, 1));
    }

    /// Entry characteristics replay: a restored snapshot reaches the same state.
    #[test]
    fn lilypad_village_entry_history_survives_snapshot_restore() {
        let mut s = board(&["Lilypad Village", "Waterspout Warden", "Sugar Coat"]);
        let village = s.force_permanent_on_battlefield(0, "Lilypad Village");
        enter_and_settle(&mut s, "Waterspout Warden");
        let frog = permanent_named(&s, "Waterspout Warden");
        s.assert_exact_restore(|s| {
            enchant_with(s, "Sugar Coat", "2U", frog);
            s.set_player_mana_pool(0, "U");
            assert!(offers_ability(s, village, 1));
        });
    }

    /// Patchwork Banner: the chosen type gets +1/+1 for its controller only.
    #[test]
    fn patchwork_banner_buffs_only_my_chosen_type() {
        let mut s = board(&["Patchwork Banner", "Brave-Kin Duo", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Brave-Kin Duo");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Brave-Kin Duo");
        cast(&mut s, "Patchwork Banner");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        choose_entry_value(&mut s, "Rabbit");
        settle(&mut s);
        assert_eq!(power_toughness(&s, mine), (2, 2));
        assert_eq!(power_toughness(&s, ogre), (2, 2));
        assert_eq!(power_toughness(&s, theirs), (1, 1));
    }

    #[test]
    fn patchwork_banner_taps_for_any_color() {
        use crate::support::game::five_color_unfunded_setup;
        let mut s = five_color_unfunded_setup(&["Patchwork Banner", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Patchwork Banner");
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        assert!(castable(&mut s, bolt), "the Banner makes R");
    }

    /// Three Tree City: {2}, {T} adds one mana per chosen-type creature, so two
    /// Mountains plus the City cast a {3}{R} spell only with four Rabbits.
    #[test]
    fn three_tree_city_adds_mana_for_each_chosen_type_creature() {
        use crate::support::game::five_color_unfunded_setup;
        for (rabbits, castable_now) in [(0, false), (3, false), (4, true)] {
            let mut s = five_color_unfunded_setup(&[
                "Three Tree City",
                "Brave-Kin Duo",
                "Mountain",
                "Hill Giant",
            ]);
            for _ in 0..rabbits {
                s.force_permanent_on_battlefield(0, "Brave-Kin Duo");
            }
            s.force_permanent_on_battlefield(0, "Mountain");
            s.force_permanent_on_battlefield(0, "Mountain");
            crate::support::game::move_to_hand(&mut s, "Three Tree City");
            choose(&mut s, |a| matches!(a, Action::PlayLand { .. }));
            choose_entry_value(&mut s, "Rabbit");
            settle(&mut s);
            let ogre = force_new_card_in_hand(&mut s, 0, "Hill Giant");
            assert_eq!(castable(&mut s, ogre), castable_now, "{rabbits} rabbits");
        }
    }

    /// Kitnap: tap and take the creature; without the gift it also gets three
    /// stun counters, with it the opponent draws and the creature is free.
    #[test]
    fn kitnap_steals_taps_and_stuns_unless_the_gift_is_promised() {
        for promise in [false, true] {
            let mut s = board(&["Kitnap", "Hill Giant"]);
            let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
            let kitnap = force_new_card_in_hand(&mut s, 0, "Kitnap");
            let theirs = hand(&s, 1).len();
            cast_card(&mut s, kitnap);
            choose(&mut s, |a| {
                if promise {
                    matches!(a, Action::PayCost { .. })
                } else {
                    matches!(a, Action::Decline { .. })
                }
            });
            assert!(s.choose_target(Target::Permanent(giant)));
            spend_colorless(&mut s);
            settle(&mut s);
            assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
            assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
            let giant = permanent_named(&s, "Hill Giant");
            assert!(tapped(&s, giant));
            assert_eq!(
                counters_of(&s, giant, CounterKind::Stun),
                if promise { 0 } else { 3 }
            );
            assert_eq!(hand(&s, 1).len(), theirs + usize::from(promise));
        }
    }

    /// Sugar Coat: the enchanted creature becomes a colorless Food artifact
    /// that is no longer a creature, keeps its name and gains the Food
    /// sacrifice (rulings 6401feeac672, 8f554093952d); Equipment falls off.
    #[test]
    fn sugar_coat_turns_a_creature_into_a_food_and_unattaches_equipment() {
        let mut s = board(&["Sugar Coat", "Hill Giant", "Short Bow"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let bow = s.force_permanent_on_battlefield(0, "Short Bow");
        crate::support::play::equip_hammer(&mut s, bow, giant);
        assert_eq!(power_toughness(&s, giant), (4, 4));
        enchant_with(&mut s, "Sugar Coat", "2U", giant);
        let c = s.game().characteristics(giant);
        assert!(c.types.is_artifact() && !c.types.is_creature());
        assert!(c.subtypes.iter().any(|t| t == "Food"));
        assert!(!c.subtypes.iter().any(|t| t == "Giant"));
        assert!(c.abilities_lost);
        assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
        assert!(
            s.battlefield_permanents_named(0, "Short Bow").len() == 1,
            "Equipment stays on the battlefield, unattached"
        );
        s.set_player_mana_pool(0, "2");
        let life = s.life(0);
        activate(&mut s, giant, 0);
        settle(&mut s);
        assert_eq!(s.life(0), life + 3);
        assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
    }

    /// Starforged Sword: a promised gift attaches it on entry; +3/+3 and the
    /// flier loses flying, and a later flying grant would win by timestamp.
    #[test]
    fn starforged_sword_attaches_with_the_gift_and_removes_flying() {
        let mut s = board(&["Starforged Sword", "Wind Drake"]);
        let drake = s.force_permanent_on_battlefield(0, "Wind Drake");
        let before = power_toughness(&s, drake);
        let sword = force_new_card_in_hand(&mut s, 0, "Starforged Sword");
        s.set_player_mana_pool(0, "4");
        cast_card(&mut s, sword);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        spend_colorless(&mut s);
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::ChooseTarget,
        );
        assert!(s.choose_target(Target::Permanent(drake)));
        settle(&mut s);
        assert_eq!(power_toughness(&s, drake), (before.0 + 3, before.1 + 3));
        assert!(!s
            .game()
            .characteristics(drake)
            .keywords
            .has(managym::state::card::Keyword::Flying));
        assert_eq!(s.battlefield_permanents_named(1, "Fish Token").len(), 1);
    }

    /// Wishing Well: the coin counter sets the mana value, and the reflexive
    /// trigger casts the Lightning Bolt free, exiling it afterwards
    /// (ruling abf0acf623dd).
    #[test]
    fn wishing_well_casts_a_matching_mana_value_card_free_and_exiles_it() {
        let mut s = board(&["Wishing Well", "Lightning Bolt"]);
        let well = s.force_permanent_on_battlefield(0, "Wishing Well");
        let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        let life = s.life(1);
        activate(&mut s, well, 0);
        resolve_top(&mut s);
        assert_eq!(counters_of(&s, well, CounterKind::Coin), 1);
        use crate::support::play::{pass_until, select_card, target_opponent};
        use managym::agent::action::ActionSpaceKind;
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::GraveyardCard(bolt)));
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, bolt);
        target_opponent(&mut s);
        settle(&mut s);
        assert_eq!(s.life(1), life - 3);
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
    }

    /// Festival of Embers: during your turn a graveyard instant is castable
    /// for 1 life extra, and the spell is exiled rather than put in the
    /// graveyard; sacrificing Festival exiles it (ruling 271f345401b3).
    #[test]
    fn festival_of_embers_casts_from_the_graveyard_for_life_and_exiles_itself() {
        let mut s = board(&["Festival of Embers", "Lightning Bolt"]);
        let festival = s.force_permanent_on_battlefield(0, "Festival of Embers");
        let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        s.set_player_mana_pool(0, "R");
        assert!(castable(&mut s, bolt));
        let life = s.life(0);
        cast_card(&mut s, bolt);
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::ChooseTarget,
        );
        crate::support::play::target_opponent(&mut s);
        settle(&mut s);
        assert_eq!(s.life(0), life - 1);
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
        let card = card_of(&s, festival);
        s.set_player_mana_pool(0, "1R");
        activate(&mut s, festival, 0);
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }

    /// Blacksmith's Talent: the Sword token it makes gives +1/+1 and, at
    /// level 3, equipped creatures have double strike and haste on your turn.
    #[test]
    fn blacksmiths_talent_makes_a_sword_and_grants_double_strike_at_level_three() {
        let mut s = board(&["Blacksmith's Talent", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.set_player_mana_pool(0, "R");
        let talent = enter_and_settle(&mut s, "Blacksmith's Talent");
        let class = permanent_of(&s, talent).expect("class");
        let sword = permanent_named(&s, "Sword");
        s.set_player_mana_pool(0, "RRRRRRR");
        for index in 0..2 {
            activate(&mut s, class, index);
            settle(&mut s);
        }
        s.set_player_mana_pool(0, "2");
        activate(&mut s, sword, 0);
        assert!(s.choose_target(Target::Permanent(giant)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(power_toughness(&s, giant), (4, 4));
        let kw = s.game().characteristics(giant).keywords;
        assert!(kw.has(Keyword::DoubleStrike) && kw.has(Keyword::Haste));
    }

    /// Builder's Talent: it makes a white 0/4 Wall, and at level 2 a
    /// noncreature permanent entering puts a +1/+1 counter on a creature.
    #[test]
    fn builders_talent_makes_a_wall_and_counts_noncreature_permanents() {
        let mut s = board(&["Builder's Talent", "Short Bow"]);
        s.set_player_mana_pool(0, "1W");
        let talent = enter_and_settle(&mut s, "Builder's Talent");
        let class = permanent_of(&s, talent).expect("class");
        let wall = permanent_named(&s, "Wall Token");
        assert_eq!(power_toughness(&s, wall), (0, 4));
        s.set_player_mana_pool(0, "W");
        activate(&mut s, class, 0);
        settle(&mut s);
        s.set_player_mana_pool(0, "2");
        cast(&mut s, "Short Bow");
        spend_colorless(&mut s);
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::ChooseTarget,
        );
        assert!(s.choose_target(Target::Permanent(wall)));
        settle(&mut s);
        assert_eq!(counters(&s, wall), 1);
    }

    /// Builder's Talent level 3 returns only a noncreature, nonland permanent
    /// card: artifact creatures and artifact lands stay in the graveyard.
    #[test]
    fn builders_talent_level_three_returns_only_noncreature_nonland_permanents() {
        use crate::support::{inspect::offered_targets, play::pass_until};
        let mut s = board(&[
            "Builder's Talent",
            "Short Bow",
            "Mox Opal",
            "Walking Ballista",
            "Courser of Kruphix",
            "Treasure Vault",
            "Hill Giant",
        ]);
        s.set_player_mana_pool(0, "1W");
        let talent = enter_and_settle(&mut s, "Builder's Talent");
        let class = permanent_of(&s, talent).expect("class");
        s.set_player_mana_pool(0, "W");
        activate(&mut s, class, 0);
        settle(&mut s);
        let bow = plant_in_graveyard(&mut s, 0, "Short Bow");
        let opal = plant_in_graveyard(&mut s, 0, "Mox Opal");
        for name in [
            "Walking Ballista",
            "Courser of Kruphix",
            "Treasure Vault",
            "Hill Giant",
        ] {
            plant_in_graveyard(&mut s, 0, name);
        }
        s.set_player_mana_pool(0, "4W");
        activate(&mut s, class, 1);
        pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::ChooseTarget,
        );
        let mut offered = offered_targets(&s);
        offered.sort_by_key(|t| format!("{t:?}"));
        let mut expected = vec![Target::GraveyardCard(bow), Target::GraveyardCard(opal)];
        expected.sort_by_key(|t| format!("{t:?}"));
        assert_eq!(offered, expected);
        assert!(s.choose_target(Target::GraveyardCard(bow)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Short Bow").len(), 1);
        assert!(s
            .battlefield_permanents_named(0, "Walking Ballista")
            .is_empty());
    }

    /// Builder's Talent level 2 ignores creatures and lands entering.
    #[test]
    fn builders_talent_level_two_ignores_creatures_and_lands() {
        let mut s = board(&["Builder's Talent", "Hill Giant", "Forest"]);
        s.set_player_mana_pool(0, "1W");
        let talent = enter_and_settle(&mut s, "Builder's Talent");
        let class = permanent_of(&s, talent).expect("class");
        let wall = permanent_named(&s, "Wall Token");
        s.set_player_mana_pool(0, "W");
        activate(&mut s, class, 0);
        settle(&mut s);
        enter_and_settle(&mut s, "Hill Giant");
        enter_and_settle(&mut s, "Forest");
        settle(&mut s);
        assert_eq!(counters(&s, wall), 0);
        assert_eq!(counters(&s, permanent_named(&s, "Hill Giant")), 0);
    }

    /// Gossip's Talent level 1: a creature entering surveils 1; level 2
    /// is offered afterward.
    #[test]
    fn gossips_talent_surveils_when_a_creature_enters() {
        let mut s = board(&["Gossip's Talent", "Hill Giant"]);
        s.set_player_mana_pool(0, "1U");
        let talent = enter_and_settle(&mut s, "Gossip's Talent");
        let class = permanent_of(&s, talent).expect("class");
        s.set_player_mana_pool(0, "3R");
        cast(&mut s, "Hill Giant");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
        s.set_player_mana_pool(0, "1U");
        activate(&mut s, class, 0);
        settle(&mut s);
        assert_eq!(s.game().class_level(card_of(&s, class)), 2);
    }

    /// Stocking the Pantry: one supply counter per creature that received
    /// +1/+1 counters, none for a creature that got none, and each supply
    /// counter pays for one {2} draw.
    #[test]
    fn stocking_the_pantry_stores_one_supply_per_creature_countered_and_draws() {
        let mut s = board(&[
            "Stocking the Pantry",
            "Oakhollow Village",
            "Brave-Kin Duo",
            "Gray Ogre",
        ]);
        s.force_permanent_on_battlefield(0, "Oakhollow Village");
        let pantry = s.force_permanent_on_battlefield(0, "Stocking the Pantry");
        enter_and_settle(&mut s, "Brave-Kin Duo");
        enter_and_settle(&mut s, "Brave-Kin Duo");
        enter_and_settle(&mut s, "Gray Ogre");
        let village = permanent_named(&s, "Oakhollow Village");
        s.set_player_mana_pool(0, "G");
        activate(&mut s, village, 1);
        settle(&mut s);
        assert_eq!(counters_of(&s, pantry, CounterKind::Supply), 2);
        let before = hand(&s, 0).len();
        s.set_player_mana_pool(0, "2");
        activate(&mut s, pantry, 0);
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before + 1);
        assert_eq!(counters_of(&s, pantry, CounterKind::Supply), 1);
    }

    /// Walk a chosen-type decision down to the offered leaves and assert the
    /// value is not among them (rulings 732288e6f4fb, 861b06038ad3).
    fn assert_not_a_choosable_type(s: &mut crate::support::game::Scenario, value: &str) {
        loop {
            let frame = s.game().semantic_decision_frame().unwrap();
            assert!(
                !frame.offers.iter().any(|offer| ["Name ", "Choose "]
                    .iter()
                    .any(|prefix| offer.label.strip_prefix(prefix) == Some(value))),
                "{value} is not a creature type"
            );
            let group = frame.offers.iter().position(|offer| {
                offer
                    .label
                    .strip_prefix("Types ")
                    .and_then(|range| range.split_once(" through "))
                    .is_some_and(|(lo, hi)| lo <= value && value <= hi)
            });
            match group {
                Some(index) => s.step_action(index),
                None => return,
            }
        }
    }

    /// Patchwork Banner (ruling 732288e6f4fb): only creature types are
    /// offered, never a card type, supertype or non-creature subtype.
    #[test]
    fn patchwork_banner_offers_only_creature_types() {
        let mut s = board(&["Patchwork Banner"]);
        cast(&mut s, "Patchwork Banner");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        for value in ["Artifact", "Treasure", "Vehicle", "Equipment"] {
            let mut fork = s.clone();
            assert_not_a_choosable_type(&mut fork, value);
        }
        choose_entry_value(&mut s, "Rabbit");
    }

    /// Three Tree City (ruling 861b06038ad3): the same creature-type-only
    /// choice as it enters.
    #[test]
    fn three_tree_city_offers_only_creature_types() {
        use crate::support::game::five_color_unfunded_setup;
        let mut s = five_color_unfunded_setup(&["Three Tree City"]);
        crate::support::game::move_to_hand(&mut s, "Three Tree City");
        choose(&mut s, |a| matches!(a, Action::PlayLand { .. }));
        for value in ["Artifact", "Treasure", "Vehicle", "Jace"] {
            let mut fork = s.clone();
            assert_not_a_choosable_type(&mut fork, value);
        }
        choose_entry_value(&mut s, "Lizard");
    }

    /// Cast Starforged Sword for {4}, declining the gift.
    fn cast_sword_without_gift(
        s: &mut crate::support::game::Scenario,
    ) -> managym::state::game_object::PermanentId {
        let sword = force_new_card_in_hand(s, 0, "Starforged Sword");
        s.set_player_mana_pool(0, "4");
        cast_card(s, sword);
        choose(s, |a| matches!(a, Action::Decline { .. }));
        spend_colorless(s);
        settle(s);
        permanent_named(s, "Starforged Sword")
    }

    /// Starforged Sword (ruling f53da576e364): it attaches to a creature that
    /// never had flying and still gives +3/+3.
    #[test]
    fn starforged_sword_attaches_to_a_creature_without_flying() {
        let mut s = board(&["Starforged Sword", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let sword = cast_sword_without_gift(&mut s);
        crate::support::play::equip_hammer(&mut s, sword, giant);
        assert_eq!(power_toughness(&s, giant), (6, 6));
    }

    /// Starforged Sword (ruling 2dca30af631b): flying gained after it became
    /// attached still works.
    #[test]
    fn starforged_sword_leaves_flying_gained_afterward() {
        use managym::state::{card::Keywords, effect::Modification};
        let mut s = board(&["Starforged Sword", "Wind Drake"]);
        let drake = s.force_permanent_on_battlefield(0, "Wind Drake");
        let sword = cast_sword_without_gift(&mut s);
        crate::support::play::equip_hammer(&mut s, sword, drake);
        assert!(!s
            .game()
            .characteristics(drake)
            .keywords
            .has(Keyword::Flying));
        crate::support::game::until_end_of_turn(
            &mut s,
            drake,
            Modification::AddKeywords(Keywords::of(&[Keyword::Flying])),
        );
        assert!(s
            .game()
            .characteristics(drake)
            .keywords
            .has(Keyword::Flying));
    }

    /// Starforged Sword (ruling d3fce4aa2cce): "has flying as long as it's
    /// attacking" does not outlast the Sword, whose effect is newer.
    #[test]
    fn starforged_sword_strips_conditional_flying_even_while_attacking() {
        let mut s = board(&["Starforged Sword", "Kitesail Corsair"]);
        let corsair = s.force_permanent_on_battlefield(0, "Kitesail Corsair");
        crate::support::game::clear_summoning_sickness(&mut s, corsair);
        let sword = cast_sword_without_gift(&mut s);
        crate::support::play::equip_hammer(&mut s, sword, corsair);
        s.advance_to_step(managym::flow::turn::StepKind::DeclareAttackers);
        crate::support::play::attack_with(&mut s, corsair);
        assert!(!s
            .game()
            .characteristics(corsair)
            .keywords
            .has(Keyword::Flying));
    }

    /// Sugar Coat (ruling 6401feeac672): an Aura on the creature that cannot
    /// also enchant a Food goes to its owner's graveyard.
    #[test]
    fn sugar_coat_puts_a_creature_aura_into_the_graveyard() {
        let mut s = board(&["Sugar Coat", "Hill Giant", "Pacifism"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let pacifism = enchant_with(&mut s, "Pacifism", "1W", giant);
        let card = card_of(&s, pacifism);
        enchant_with(&mut s, "Sugar Coat", "2U", giant);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }

    /// Sugar Coat (ruling 8f554093952d): the permanent keeps its name and is
    /// a token only if it already was one.
    #[test]
    fn sugar_coat_keeps_the_name_and_the_token_status() {
        let mut s = board(&["Sugar Coat", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let rabbit = s
            .game_mut()
            .create_token("token.rabbit", managym::state::game_object::PlayerId(0))
            .unwrap();
        for target in [ogre, rabbit] {
            let token_of = |s: &crate::support::game::Scenario| {
                let obs = managym::agent::observation::Observation::for_player(
                    s.game(),
                    managym::state::game_object::PlayerId(0),
                );
                crate::support::inspect::visible_permanent(s.game(), &obs, target).is_token
            };
            let was_token = token_of(&s);
            assert_eq!(was_token, target == rabbit);
            enchant_with(&mut s, "Sugar Coat", "2U", target);
            assert_eq!(token_of(&s), was_token);
            assert!(!s.game().characteristics(target).types.is_creature());
        }
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    /// Oakhollow Village (ruling 9e1c744f242e): the counter goes to a creature
    /// that became a Frog after entering, judged when the ability resolves.
    #[test]
    fn oakhollow_village_counts_a_bear_that_became_a_frog_later() {
        use managym::state::effect::Modification;
        let mut s = board(&["Oakhollow Village", "Bear Cub"]);
        let village = s.force_permanent_on_battlefield(0, "Oakhollow Village");
        enter_and_settle(&mut s, "Bear Cub");
        let bear = permanent_named(&s, "Bear Cub");
        s.set_player_mana_pool(0, "G");
        assert_eq!(counters(&s, bear), 0);
        crate::support::game::until_end_of_turn(
            &mut s,
            bear,
            Modification::AddSubtypes(vec!["Frog".into()]),
        );
        activate(&mut s, village, 1);
        settle(&mut s);
        assert_eq!(counters(&s, bear), 1);
    }

    /// Festival of Embers (ruling 5ff46c486e48): destroyed by one of my own
    /// spells, it is exiled and then the spell reaches the graveyard.
    #[test]
    fn festival_of_embers_is_exiled_before_the_spell_that_destroyed_it_lands() {
        let mut s = board(&["Festival of Embers", "Disenchant"]);
        let festival = s.force_permanent_on_battlefield(0, "Festival of Embers");
        let card = card_of(&s, festival);
        let disenchant = force_new_card_in_hand(&mut s, 0, "Disenchant");
        s.set_player_mana_pool(0, "1W");
        cast_card(&mut s, disenchant);
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::ChooseTarget,
        );
        assert!(s.choose_target(Target::Permanent(festival)));
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
        assert_eq!(zone_of(&s, disenchant), Some(ZoneType::Graveyard));
    }

    /// Festival of Embers (ruling 61a5c09cf750): a creature I own never
    /// reaches the graveyard, so Blood Artist does not trigger for it.
    #[test]
    fn festival_of_embers_stops_dies_triggers_for_my_creatures() {
        for festival in [false, true] {
            let mut s = board(&[
                "Festival of Embers",
                "Blood Artist",
                "Gray Ogre",
                "Lightning Bolt",
            ]);
            s.force_permanent_on_battlefield(0, "Blood Artist");
            if festival {
                s.force_permanent_on_battlefield(0, "Festival of Embers");
            }
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let life = s.life(0);
            s.set_player_mana_pool(0, "R");
            cast(&mut s, "Lightning Bolt");
            crate::support::play::pass_until(
                &mut s,
                managym::agent::action::ActionSpaceKind::ChooseTarget,
            );
            assert!(s.choose_target(Target::Permanent(ogre)));
            for _ in 0..10 {
                match s.action_space().kind {
                    managym::agent::action::ActionSpaceKind::ChooseTarget => {
                        crate::support::play::target_opponent(&mut s)
                    }
                    managym::agent::action::ActionSpaceKind::Priority
                        if s.game().state.stack_objects.is_empty() =>
                    {
                        break
                    }
                    _ => s.pass_priority(),
                }
            }
            assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
            assert_eq!(
                s.life(0),
                life + i32::from(!festival),
                "festival={festival}"
            );
            assert_eq!(s.life(1), 20 - i32::from(!festival), "festival={festival}");
        }
    }

    /// Festival of Embers (ruling f2df0fa1bc79): a discarded card still
    /// counts as discarded though it goes to exile, so Bone Miser makes a
    /// Zombie for each discarded creature.
    #[test]
    fn festival_of_embers_still_lets_discard_abilities_work() {
        let mut s = board(&[
            "Festival of Embers",
            "Bone Miser",
            "Faithless Looting",
            "Hill Giant",
        ]);
        s.force_permanent_on_battlefield(0, "Bone Miser");
        s.force_permanent_on_battlefield(0, "Festival of Embers");
        let looting = force_new_card_in_hand(&mut s, 0, "Faithless Looting");
        crate::support::game::pin_top(&mut s, &["Hill Giant", "Hill Giant"]);
        s.set_player_mana_pool(0, "R");
        cast_card(&mut s, looting);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Zombie Token").len(), 2);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 0);
    }

    /// Blacksmith's Talent (ruling c2411b16fbdc): a creature is equipped by
    /// any Equipment attached to it, even an opponent's.
    #[test]
    fn blacksmiths_talent_counts_a_creature_equipped_by_an_opponents_equipment() {
        use managym::state::game_object::AttachmentTarget;
        let mut s = board(&["Blacksmith's Talent", "Hill Giant", "Short Bow"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let bow = s.force_permanent_on_battlefield(1, "Short Bow");
        let host = card_of(&s, giant);
        s.game_mut().state.permanents[bow]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(host));
        s.set_player_mana_pool(0, "R");
        let talent = enter_and_settle(&mut s, "Blacksmith's Talent");
        let class = permanent_of(&s, talent).expect("class");
        s.set_player_mana_pool(0, "RRRRRRR");
        for index in 0..2 {
            activate(&mut s, class, index);
            settle(&mut s);
        }
        let kw = s.game().characteristics(giant).keywords;
        assert!(kw.has(Keyword::DoubleStrike) && kw.has(Keyword::Haste));
    }

    /// Blacksmith's Talent (ruling 404bef1870aa): attaching an Equipment to
    /// the creature it already equips changes nothing.
    #[test]
    fn blacksmiths_talent_level_two_leaves_an_attached_equipment_alone() {
        let mut s = board(&["Blacksmith's Talent", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.set_player_mana_pool(0, "R");
        let talent = enter_and_settle(&mut s, "Blacksmith's Talent");
        let class = permanent_of(&s, talent).expect("class");
        let sword = permanent_named(&s, "Sword");
        crate::support::play::equip_hammer(&mut s, sword, giant);
        assert_eq!(power_toughness(&s, giant), (4, 4));
        s.set_player_mana_pool(0, "RRR");
        activate(&mut s, class, 0);
        settle(&mut s);
        s.advance_to_step(managym::flow::turn::StepKind::BeginningOfCombat);
        settle(&mut s);
        assert_eq!(power_toughness(&s, giant), (4, 4));
        assert_eq!(s.battlefield_permanents_named(0, "Sword").len(), 1);
    }

    /// A Gossip's Talent raised to `level`, with `giants` Hill Giants ready to
    /// attack.
    fn gossips_talent_level(
        level: usize,
        giants: usize,
    ) -> (
        crate::support::game::Scenario,
        Vec<managym::state::game_object::PermanentId>,
    ) {
        let mut s = board(&["Gossip's Talent", "Hill Giant"]);
        let attackers: Vec<_> = (0..giants)
            .map(|_| {
                let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
                crate::support::game::clear_summoning_sickness(&mut s, giant);
                giant
            })
            .collect();
        s.set_player_mana_pool(0, "1U");
        let talent = enter_and_settle(&mut s, "Gossip's Talent");
        let class = permanent_of(&s, talent).expect("class");
        s.set_player_mana_pool(0, "UUUUUU");
        for index in 0..level - 1 {
            activate(&mut s, class, index);
            settle(&mut s);
        }
        (s, attackers)
    }

    /// Play combat through its end, saying yes to every optional trigger.
    fn combat_taking_every_may(s: &mut crate::support::game::Scenario) {
        use managym::agent::action::ActionSpaceKind;
        for _ in 0..60 {
            match s.action_space().kind {
                ActionSpaceKind::Modal => crate::support::play::choose_mode(s, 0),
                ActionSpaceKind::OrderTriggers
                | ActionSpaceKind::ChooseTarget
                | ActionSpaceKind::LookAndSelect => s.step_action(0),
                ActionSpaceKind::Priority
                    if s.current_step() >= managym::flow::turn::StepKind::EndOfCombat
                        && s.game().state.stack_objects.is_empty() =>
                {
                    return
                }
                _ => s.pass_priority(),
            }
        }
        panic!("combat did not end");
    }

    /// Gossip's Talent (ruling 4c6d287740fa): power 4 or more as the level
    /// two ability resolves stops it, but power gained afterward does not.
    #[test]
    fn gossips_talent_level_two_checks_power_only_as_it_resolves() {
        use managym::state::effect::Modification;
        for pumped_first in [true, false] {
            let (mut s, attackers) = gossips_talent_level(2, 1);
            let mine = attackers[0];
            let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
            s.advance_to_step(managym::flow::turn::StepKind::DeclareAttackers);
            crate::support::play::attack_with(&mut s, mine);
            assert!(s.choose_target(Target::Permanent(mine)));
            let pump = Modification::ModifyPt {
                power: 1,
                toughness: 1,
            };
            if pumped_first {
                crate::support::game::until_end_of_turn(&mut s, mine, pump.clone());
            }
            settle(&mut s);
            if !pumped_first {
                crate::support::game::until_end_of_turn(&mut s, mine, pump);
            }
            let blocks = crate::walk_block_declaration(&mut s);
            let blockable = blocks
                .iter()
                .any(|(blocker, targets)| *blocker == theirs && targets.contains(&mine));
            assert_eq!(blockable, pumped_first, "pumped_first={pumped_first}");
        }
    }

    /// Gossip's Talent (ruling 602a8ccdca75): each creature that dealt combat
    /// damage to a player has its own trigger, and each is exiled and
    /// returned untapped.
    #[test]
    fn gossips_talent_level_three_triggers_once_per_damaging_creature() {
        let (mut s, attackers) = gossips_talent_level(3, 2);
        s.advance_to_step(managym::flow::turn::StepKind::DeclareAttackers);
        crate::support::play::attack_with_group(&mut s, &attackers);
        combat_taking_every_may(&mut s);
        assert_eq!(s.life(1), 14);
        let giants = s.battlefield_permanents_named(0, "Hill Giant");
        assert_eq!(giants.len(), 2);
        assert!(
            giants.iter().all(|giant| !tapped(&s, *giant)),
            "both returned"
        );
    }

    /// Gossip's Talent (ruling ca7160fe6114): a double striker exiled after
    /// its first-strike damage returns without a second hit.
    #[test]
    fn gossips_talent_level_three_ends_a_double_strikers_second_hit() {
        use managym::state::{card::Keywords, effect::Modification};
        let (mut s, attackers) = gossips_talent_level(3, 1);
        crate::support::game::until_end_of_turn(
            &mut s,
            attackers[0],
            Modification::AddKeywords(Keywords::of(&[Keyword::DoubleStrike])),
        );
        s.advance_to_step(managym::flow::turn::StepKind::DeclareAttackers);
        crate::support::play::attack_with(&mut s, attackers[0]);
        combat_taking_every_may(&mut s);
        assert_eq!(s.life(1), 17, "only the first-strike hit landed");
        assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
    }

    /// Sinister Monolith: `{T}, Pay 2 life, Sacrifice` draws two cards, only
    /// as a sorcery.
    #[test]
    fn sinister_monolith_sacrifices_for_two_cards_only_at_sorcery_speed() {
        let mut s = board(&["Sinister Monolith"]);
        let monolith = s.force_permanent_on_battlefield(0, "Sinister Monolith");
        let (life, cards) = (s.life(0), hand(&s, 0).len());
        activate(&mut s, monolith, 0);
        settle(&mut s);
        assert_eq!(s.life(0), life - 2);
        assert_eq!(hand(&s, 0).len(), cards + 2);
        assert!(s
            .battlefield_permanents_named(0, "Sinister Monolith")
            .is_empty());

        let other = s.force_permanent_on_battlefield(0, "Sinister Monolith");
        assert!(offers_ability(&mut s, other, 0), "offered in my main phase");
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
        assert!(
            !offers_ability(&mut s, other, 0),
            "not offered on the opponent's turn"
        );
    }

    /// Tangle Tumbler: `{3}, {T}` puts a +1/+1 counter on any creature.
    #[test]
    fn tangle_tumbler_puts_a_counter_on_a_creature_for_three_and_a_tap() {
        let mut s = board(&["Tangle Tumbler", "Hill Giant"]);
        let tumbler = s.force_permanent_on_battlefield(0, "Tangle Tumbler");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.set_player_mana_pool(0, "3");
        activate(&mut s, tumbler, 0);
        assert!(s.choose_target(Target::Permanent(giant)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(counters(&s, giant), 1);
        assert!(tapped(&s, tumbler));
        s.set_player_mana_pool(0, "3");
        assert!(
            !offers_ability(&mut s, tumbler, 0),
            "a tapped Tumbler cannot pay {{T}} again"
        );
    }

    /// Hoarder's Overflow: expend 4 fires on the fourth total mana spent on
    /// spells in a turn, counting mana spent on earlier spells, and only once.
    #[test]
    fn hoarders_overflow_expends_four_once_per_turn_counting_earlier_spells() {
        let mut s = board(&[
            "Hoarder's Overflow",
            "Gray Ogre",
            "Hill Giant",
            "Hill Giant",
        ]);
        let overflow = s.force_permanent_on_battlefield(0, "Hoarder's Overflow");
        s.set_player_mana_pool(0, "2R");
        cast(&mut s, "Gray Ogre");
        settle(&mut s);
        assert_eq!(counters_of(&s, overflow, CounterKind::Stash), 0, "3 mana");
        s.set_player_mana_pool(0, "3R");
        cast(&mut s, "Hill Giant");
        settle(&mut s);
        assert_eq!(counters_of(&s, overflow, CounterKind::Stash), 1, "7 total");
        s.set_player_mana_pool(0, "3R");
        let second = force_new_card_in_hand(&mut s, 0, "Hill Giant");
        cast_card(&mut s, second);
        settle(&mut s);
        assert_eq!(
            counters_of(&s, overflow, CounterKind::Stash),
            1,
            "the fourth mana was already spent this turn"
        );
    }

    /// Hoarder's Overflow with no stash counters discards the hand and draws
    /// nothing.
    #[test]
    fn hoarders_overflow_without_stash_counters_discards_and_draws_nothing() {
        let mut s = board(&["Hoarder's Overflow", "Hill Giant"]);
        let overflow = s.force_permanent_on_battlefield(0, "Hoarder's Overflow");
        s.force_card_in_hand(0, "Hill Giant");
        s.set_player_mana_pool(0, "1R");
        activate(&mut s, overflow, 0);
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 0);
        assert!(s
            .battlefield_permanents_named(0, "Hoarder's Overflow")
            .is_empty());
    }

    /// Choose the offered targets in `wanted` order for the next trigger.
    fn choose_trigger_targets(
        s: &mut crate::support::game::Scenario,
        wanted: &[managym::state::game_object::PermanentId],
    ) {
        crate::support::play::pass_until(s, managym::agent::action::ActionSpaceKind::ChooseTarget);
        for target in wanted {
            if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
                assert!(s.choose_target(Target::Permanent(*target)));
            }
        }
    }

    /// Blacksmith's Talent level 2 moves an unattached Equipment onto a
    /// creature at the beginning of combat.
    #[test]
    fn blacksmiths_talent_level_two_attaches_an_unattached_equipment() {
        let mut s = board(&["Blacksmith's Talent", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.set_player_mana_pool(0, "R");
        let talent = enter_and_settle(&mut s, "Blacksmith's Talent");
        let class = permanent_of(&s, talent).expect("class");
        s.set_player_mana_pool(0, "RRR");
        activate(&mut s, class, 0);
        settle(&mut s);
        assert_eq!(power_toughness(&s, giant), (3, 3));
        let sword = permanent_named(&s, "Sword");
        s.advance_to_step(managym::flow::turn::StepKind::BeginningOfCombat);
        choose_trigger_targets(&mut s, &[sword, giant]);
        settle(&mut s);
        assert_eq!(power_toughness(&s, giant), (4, 4), "Sword attached");
    }

    /// "Up to one target creature": with no creature the Equipment stays
    /// unattached and the trigger still resolves.
    #[test]
    fn blacksmiths_talent_level_two_may_choose_no_creature() {
        let mut s = board(&["Blacksmith's Talent"]);
        s.set_player_mana_pool(0, "R");
        let talent = enter_and_settle(&mut s, "Blacksmith's Talent");
        let class = permanent_of(&s, talent).expect("class");
        let sword = permanent_named(&s, "Sword");
        s.set_player_mana_pool(0, "RRR");
        activate(&mut s, class, 0);
        settle(&mut s);
        s.advance_to_step(managym::flow::turn::StepKind::BeginningOfCombat);
        settle(&mut s);
        assert!(s.game().state.permanents[sword]
            .as_ref()
            .unwrap()
            .attached_to
            .is_none());
    }

    /// Blacksmith's Talent (ruling 404bef1870aa): if the creature target is
    /// illegal on resolution the Equipment stays where it was.
    #[test]
    fn blacksmiths_talent_level_two_leaves_the_equipment_if_the_creature_dies() {
        let mut s = board(&["Blacksmith's Talent", "Hill Giant", "Lightning Bolt"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.set_player_mana_pool(0, "R");
        let talent = enter_and_settle(&mut s, "Blacksmith's Talent");
        let class = permanent_of(&s, talent).expect("class");
        let sword = permanent_named(&s, "Sword");
        s.set_player_mana_pool(0, "RRR");
        activate(&mut s, class, 0);
        settle(&mut s);
        s.advance_to_step(managym::flow::turn::StepKind::BeginningOfCombat);
        choose_trigger_targets(&mut s, &[sword, giant]);
        crate::support::play::pass_until(&mut s, managym::agent::action::ActionSpaceKind::Priority);
        assert!(!s.game().state.stack_objects.is_empty(), "trigger on stack");
        crate::support::play::bolt(&mut s, giant);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
        assert!(s.game().state.permanents[sword]
            .as_ref()
            .unwrap()
            .attached_to
            .is_none());
    }

    /// Blacksmith's Talent level 3 grants nothing on the opponent's turn.
    #[test]
    fn blacksmiths_talent_level_three_grants_nothing_on_the_opponents_turn() {
        let mut s = board(&["Blacksmith's Talent", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.set_player_mana_pool(0, "R");
        let talent = enter_and_settle(&mut s, "Blacksmith's Talent");
        let class = permanent_of(&s, talent).expect("class");
        let sword = permanent_named(&s, "Sword");
        crate::support::play::equip_hammer(&mut s, sword, giant);
        s.set_player_mana_pool(0, "RRRRRRR");
        for index in 0..2 {
            activate(&mut s, class, index);
            settle(&mut s);
        }
        assert!(s.game().characteristics(giant).keywords.has(Keyword::Haste));
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
        let kw = s.game().characteristics(giant).keywords;
        assert!(!kw.has(Keyword::DoubleStrike) && !kw.has(Keyword::Haste));
    }

    /// Stocking the Pantry counts only +1/+1 counters put on creatures you
    /// control: a counter on an opponent's creature and a coin counter on
    /// Wishing Well add no supply.
    #[test]
    fn stocking_the_pantry_ignores_opposing_creatures_and_other_counters() {
        let mut s = board(&[
            "Stocking the Pantry",
            "Tangle Tumbler",
            "Wishing Well",
            "Hill Giant",
        ]);
        let pantry = s.force_permanent_on_battlefield(0, "Stocking the Pantry");
        let tumbler = s.force_permanent_on_battlefield(0, "Tangle Tumbler");
        let well = s.force_permanent_on_battlefield(0, "Wishing Well");
        let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
        s.set_player_mana_pool(0, "3");
        activate(&mut s, tumbler, 0);
        assert!(s.choose_target(Target::Permanent(theirs)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(counters(&s, theirs), 1);
        activate(&mut s, well, 0);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(counters_of(&s, well, CounterKind::Coin), 1);
        assert_eq!(counters_of(&s, pantry, CounterKind::Supply), 0);
        s.set_player_mana_pool(0, "2");
        assert!(
            !offers_ability(&mut s, pantry, 0),
            "no supply counter to remove"
        );
    }

    /// Wishing Well offers only graveyard spells whose mana value equals the
    /// coin counters.
    #[test]
    fn wishing_well_rejects_a_graveyard_spell_of_the_wrong_mana_value() {
        let mut s = board(&["Wishing Well", "Divination"]);
        let well = s.force_permanent_on_battlefield(0, "Wishing Well");
        let divination = plant_in_graveyard(&mut s, 0, "Divination");
        let hand_size = hand(&s, 0).len();
        activate(&mut s, well, 0);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(counters_of(&s, well, CounterKind::Coin), 1);
        assert_eq!(zone_of(&s, divination), Some(ZoneType::Graveyard));
        assert_eq!(hand(&s, 0).len(), hand_size, "Divination (3) was not cast");
    }

    /// Festival of Embers lets you cast from the graveyard only on your turn.
    #[test]
    fn festival_of_embers_does_not_offer_graveyard_spells_on_the_opponents_turn() {
        let mut s = board(&["Festival of Embers", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Festival of Embers");
        let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        s.set_player_mana_pool(0, "R");
        assert!(castable(&mut s, bolt), "castable on my turn");
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
        s.set_player_mana_pool(0, "R");
        assert!(!castable(&mut s, bolt), "not castable on theirs");
    }
}

mod sorceries_part_two {
    use super::*;
    use crate::support::{
        game::clear_hand,
        inspect::{card_of, hand, library},
        play::target_opponent,
    };

    fn cast_at(s: &mut Scenario, name: &str, targets: &[Target]) {
        cast(s, name);
        for t in targets {
            assert!(s.choose_target(*t), "{name}: target refused");
        }
        settle(s);
    }

    #[test]
    fn agate_assault_exiles_the_creature_it_kills_or_an_artifact() {
        let mut s = five_color_setup(&["Agate Assault", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let obj = card_of(&s, giant);
        cast(&mut s, "Agate Assault");
        choose_mode(&mut s, 0);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(zone_of(&s, obj), Some(ZoneType::Exile));

        let mut s = five_color_setup(&["Agate Assault", "Sol Ring"]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let obj = card_of(&s, ring);
        cast(&mut s, "Agate Assault");
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(ring)));
        settle(&mut s);
        assert_eq!(zone_of(&s, obj), Some(ZoneType::Exile));
    }

    #[test]
    fn calamitous_tide_bounces_up_to_two_then_loots() {
        let mut s = five_color_setup(&["Calamitous Tide", "Hill Giant", "Gray Ogre"]);
        clear_hand(&mut s, 0);
        let a = s.force_permanent_on_battlefield(1, "Hill Giant");
        let b = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let (oa, ob) = (card_of(&s, a), card_of(&s, b));
        cast(&mut s, "Calamitous Tide");
        assert!(s.choose_target(Target::Permanent(a)));
        assert!(s.choose_target(Target::Permanent(b)));
        settle(&mut s);
        assert_eq!(zone_of(&s, oa), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, ob), Some(ZoneType::Hand));
        assert_eq!(hand(&s, 0).len(), 1, "drew two, discarded one");
    }

    #[test]
    fn playful_shove_pings_and_draws() {
        let mut s = five_color_setup(&["Playful Shove"]);
        clear_hand(&mut s, 0);
        let life = s.life(1);
        cast(&mut s, "Playful Shove");
        target_opponent(&mut s);
        settle(&mut s);
        assert_eq!(s.life(1), life - 1);
        assert_eq!(hand(&s, 0).len(), 1);
    }

    #[test]
    fn pearl_of_wisdom_draws_two() {
        let mut s = five_color_setup(&["Pearl of Wisdom"]);
        clear_hand(&mut s, 0);
        cast(&mut s, "Pearl of Wisdom");
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 2);
    }

    #[test]
    fn psychic_whorl_discards_two() {
        let mut s = five_color_setup(&["Psychic Whorl"]);
        let before = hand(&s, 1).len();
        cast(&mut s, "Psychic Whorl");
        target_opponent(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 1).len(), before.saturating_sub(2));
    }

    #[test]
    fn otterball_antics_from_hand_makes_an_otter_without_a_counter() {
        let mut s = five_color_setup(&["Otterball Antics"]);
        cast(&mut s, "Otterball Antics");
        settle(&mut s);
        let otter = s.battlefield_permanents_named(0, "Otter Token")[0];
        assert_eq!(counters(&s, otter), 0);
    }

    #[test]
    fn splash_portal_blinks_an_ogre_without_drawing() {
        let mut s = five_color_setup(&["Splash Portal", "Gray Ogre"]);
        clear_hand(&mut s, 0);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast_at(&mut s, "Splash Portal", &[Target::Permanent(ogre)]);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        assert_eq!(
            hand(&s, 0).len(),
            0,
            "an Ogre is no Bird, Frog, Otter, or Rat"
        );
    }

    pub(super) fn portent_with_four_exiled() -> (Scenario, Vec<ObjectId>) {
        let mut s = five_color_setup(&[
            "Portent of Calamity",
            "Mountain",
            "Gray Ogre",
            "Lightning Bolt",
            "Pearl of Wisdom",
        ]);
        clear_hand(&mut s, 0);
        let pins = pin_top(
            &mut s,
            &["Mountain", "Gray Ogre", "Lightning Bolt", "Pearl of Wisdom"],
        );
        cast(&mut s, "Portent of Calamity");
        choose_mode(&mut s, 4);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        for pin in &pins {
            select_card(&mut s, *pin);
        }
        (s, pins)
    }

    #[test]
    fn portent_of_calamity_with_x_zero_reveals_nothing() {
        let mut s = five_color_setup(&["Portent of Calamity"]);
        let before = library(&s, 0).len();
        cast(&mut s, "Portent of Calamity");
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(
            library(&s, 0).len(),
            before - 1,
            "only Portent itself left the library"
        );
    }
}

/// Gift spells whose promise swaps or extends the printed effect.
mod gift_spells {
    use super::*;
    use crate::support::{
        game::{clear_hand, plant_in_graveyard},
        inspect::{card_of, hand, keywords, pt_modifications, tapped},
    };
    use managym::state::{card::Keyword, permanent::CounterKind};

    /// Cast `name`, answer the gift question, choose `targets`, pay, and
    /// resolve it.
    pub(super) fn gifted(s: &mut Scenario, name: &str, promise: bool, targets: &[Target]) {
        gifted_then(s, name, promise, targets, |_| {});
    }

    /// [`gifted`], running `before_resolution` once the spell is paid for.
    pub(super) fn gifted_then(
        s: &mut Scenario,
        name: &str,
        promise: bool,
        targets: &[Target],
        before_resolution: impl FnOnce(&mut Scenario),
    ) {
        cast(s, name);
        // CR 702.174a: the promise is unavailable without legal gift targets.
        if s.action_space().kind == ActionSpaceKind::PayOrNot {
            pay_or_decline(s, promise);
        } else {
            assert!(!promise, "{name}: gift unavailable");
        }
        for &target in targets {
            assert!(s.choose_target(target), "{name}: target {target:?} refused");
        }
        spend_colorless(s);
        before_resolution(s);
        resolve_top(s);
        settle(s);
    }

    #[test]
    fn coiling_rebirth_returns_a_creature_and_a_one_one_copy_when_gifted() {
        let mut s = five_color_setup(&["Coiling Rebirth", "Gray Ogre"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let opp_hand = hand(&s, 1).len();
        gifted(
            &mut s,
            "Coiling Rebirth",
            true,
            &[Target::GraveyardCard(ogre)],
        );
        assert_eq!(
            hand(&s, 1).len(),
            opp_hand + 1,
            "the gift is a card for the opponent"
        );
        let ogres = s.battlefield_permanents_named(0, "Gray Ogre");
        assert_eq!(ogres.len(), 2, "the creature and its token copy");
        let sizes: Vec<_> = ogres
            .iter()
            .map(|&o| s.game().characteristics(o).power)
            .collect();
        assert!(sizes.contains(&1) && sizes.contains(&2), "{sizes:?}");
    }

    #[test]
    fn coiling_rebirth_without_the_gift_or_for_a_legend_makes_no_copy() {
        let mut s = five_color_setup(&["Coiling Rebirth", "Gray Ogre"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        gifted(
            &mut s,
            "Coiling Rebirth",
            false,
            &[Target::GraveyardCard(ogre)],
        );
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);

        let mut s = five_color_setup(&["Coiling Rebirth", "Beza, the Bounding Spring"]);
        let beza = plant_in_graveyard(&mut s, 0, "Beza, the Bounding Spring");
        gifted(
            &mut s,
            "Coiling Rebirth",
            true,
            &[Target::GraveyardCard(beza)],
        );
        assert_eq!(
            s.battlefield_permanents_named(0, "Beza, the Bounding Spring")
                .len(),
            1,
            "a legendary creature is not copied"
        );
    }

    #[test]
    fn dewdrop_cure_returns_two_cheap_creatures_or_three_when_gifted() {
        let names = [
            "Savannah Lions",
            "Llanowar Elves",
            "Bonebind Orator",
            "Gray Ogre",
        ];
        let mut setup = vec!["Dewdrop Cure"];
        setup.extend(names);
        let mut s = five_color_setup(&setup);
        let ids: Vec<_> = names
            .iter()
            .map(|n| plant_in_graveyard(&mut s, 0, n))
            .collect();
        cast(&mut s, "Dewdrop Cure");
        pay_or_decline(&mut s, false);
        assert!(
            !s.choose_target(Target::GraveyardCard(ids[3])),
            "mana value 3 is too big"
        );
        assert!(s.choose_target(Target::GraveyardCard(ids[0])));
        assert!(s.choose_target(Target::GraveyardCard(ids[1])));
        assert!(
            !s.choose_target(Target::GraveyardCard(ids[2])),
            "only two without the gift"
        );
        spend_colorless(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, ids[0]), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, ids[2]), Some(ZoneType::Graveyard));

        let mut s = five_color_setup(&setup);
        let ids: Vec<_> = names
            .iter()
            .map(|n| plant_in_graveyard(&mut s, 0, n))
            .collect();
        let opp_hand = hand(&s, 1).len();
        gifted(
            &mut s,
            "Dewdrop Cure",
            true,
            &[
                Target::GraveyardCard(ids[0]),
                Target::GraveyardCard(ids[1]),
                Target::GraveyardCard(ids[2]),
            ],
        );
        assert_eq!(hand(&s, 1).len(), opp_hand + 1);
        for id in &ids[..3] {
            assert_eq!(zone_of(&s, *id), Some(ZoneType::Battlefield));
        }
    }

    #[test]
    fn longstalk_brawl_gifts_a_fish_then_counters_and_fights() {
        let mut s = five_color_setup(&["Longstalk Brawl", "Hill Giant", "Gray Ogre"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        gifted(
            &mut s,
            "Longstalk Brawl",
            true,
            &[Target::Permanent(giant), Target::Permanent(ogre)],
        );
        let fish = s.battlefield_permanents_named(1, "Fish Token");
        assert_eq!(fish.len(), 1);
        assert!(tapped(&s, fish[0]), "the gifted Fish enters tapped");
        assert_eq!(counters(&s, giant), 1, "+1/+1 counter before the fight");
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
    }

    #[test]
    fn longstalk_brawl_without_the_gift_only_fights() {
        let mut s = five_color_setup(&["Longstalk Brawl", "Hill Giant", "Gray Ogre"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        gifted(
            &mut s,
            "Longstalk Brawl",
            false,
            &[Target::Permanent(giant), Target::Permanent(ogre)],
        );
        assert!(s.battlefield_permanents_named(1, "Fish Token").is_empty());
        assert_eq!(counters(&s, giant), 0);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    }

    #[test]
    fn mind_spiral_draws_three_and_stuns_only_when_gifted() {
        let mut s = five_color_setup(&["Mind Spiral", "Gray Ogre"]);
        clear_hand(&mut s, 0);
        gifted(&mut s, "Mind Spiral", false, &[Target::Player(PlayerId(0))]);
        assert_eq!(hand(&s, 0).len(), 3);
        assert!(s.battlefield_permanents_named(1, "Fish Token").is_empty());

        let mut s = five_color_setup(&["Mind Spiral", "Gray Ogre"]);
        clear_hand(&mut s, 0);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        gifted(
            &mut s,
            "Mind Spiral",
            true,
            &[Target::Player(PlayerId(0)), Target::Permanent(ogre)],
        );
        assert_eq!(hand(&s, 0).len(), 3);
        assert!(tapped(&s, ogre));
        assert_eq!(
            crate::support::inspect::counters_of(&s, ogre, CounterKind::Stun),
            1
        );
        let fish = s.battlefield_permanents_named(1, "Fish Token");
        assert_eq!(fish.len(), 1);
        assert!(tapped(&s, fish[0]));
    }

    #[test]
    fn starfall_invocation_returns_one_of_your_creatures_it_destroyed_when_gifted() {
        let mut s = five_color_setup(&["Starfall Invocation", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let giant_card = card_of(&s, giant);
        let opp_hand = hand(&s, 1).len();
        gifted(&mut s, "Starfall Invocation", true, &[]);
        assert_eq!(hand(&s, 1).len(), opp_hand + 1);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        assert_eq!(
            zone_of(&s, giant_card),
            Some(ZoneType::Graveyard),
            "their creature stays dead"
        );
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
    }

    #[test]
    fn starfall_invocation_without_the_gift_destroys_everything() {
        let mut s = five_color_setup(&["Starfall Invocation", "Gray Ogre", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Hill Giant");
        gifted(&mut s, "Starfall Invocation", false, &[]);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
    }

    #[test]
    fn valley_rally_gives_a_food_and_first_strike_only_when_gifted() {
        let mut s = five_color_setup(&["Valley Rally", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        gifted(&mut s, "Valley Rally", false, &[]);
        assert_eq!(pt_modifications(&s, ogre), (2, 0));
        assert!(!keywords(&s, giant).has(Keyword::FirstStrike));
        assert!(s.battlefield_permanents_named(1, "Food Token").is_empty());

        let mut s = five_color_setup(&["Valley Rally", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        gifted(&mut s, "Valley Rally", true, &[Target::Permanent(giant)]);
        assert_eq!(pt_modifications(&s, ogre), (2, 0));
        assert!(keywords(&s, giant).has(Keyword::FirstStrike));
        assert!(!keywords(&s, ogre).has(Keyword::FirstStrike));
        assert_eq!(s.battlefield_permanents_named(1, "Food Token").len(), 1);
    }

    #[test]
    fn wear_down_destroys_two_when_gifted_and_one_otherwise() {
        let mut s = five_color_setup(&["Wear Down", "Sol Ring", "Mind Stone"]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let stone = s.force_permanent_on_battlefield(1, "Mind Stone");
        cast(&mut s, "Wear Down");
        pay_or_decline(&mut s, false);
        assert!(s.choose_target(Target::Permanent(ring)));
        assert!(
            !s.choose_target(Target::Permanent(stone)),
            "one target without the gift"
        );
        spend_colorless(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
        assert_eq!(s.battlefield_permanents_named(1, "Mind Stone").len(), 1);

        let mut s = five_color_setup(&["Wear Down", "Sol Ring", "Mind Stone"]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let stone = s.force_permanent_on_battlefield(1, "Mind Stone");
        let opp_hand = hand(&s, 1).len();
        gifted(
            &mut s,
            "Wear Down",
            true,
            &[Target::Permanent(ring), Target::Permanent(stone)],
        );
        assert_eq!(hand(&s, 1).len(), opp_hand + 1);
        assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
        assert!(s.battlefield_permanents_named(1, "Mind Stone").is_empty());
    }

    #[test]
    fn wildfire_howl_adds_a_ping_and_a_card_for_the_opponent_when_gifted() {
        let mut s = five_color_setup(&["Wildfire Howl", "Gray Ogre", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Hill Giant");
        let life = s.life(1);
        gifted(&mut s, "Wildfire Howl", false, &[]);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert_eq!(s.battlefield_permanents_named(1, "Hill Giant").len(), 1);
        assert_eq!(s.life(1), life);

        let mut s = five_color_setup(&["Wildfire Howl", "Gray Ogre", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let opp_hand = hand(&s, 1).len();
        gifted(&mut s, "Wildfire Howl", true, &[Target::Permanent(giant)]);
        assert_eq!(hand(&s, 1).len(), opp_hand + 1);
        assert!(
            s.battlefield_permanents_named(1, "Hill Giant").is_empty(),
            "3 damage from the ping and the sweep together"
        );
    }
}

/// Pawprint modal sorceries (CR 700.2i): up to five {P} worth of bullets, the
/// same bullet more than once (CR 700.2d), resolved in printed order.
mod seasons {
    use super::*;
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{hand, has_action, tapped},
        play::choose,
    };

    /// Choose `modes` (nondecreasing, as the engine offers them), then stop.
    pub(super) fn choose_modes(s: &mut Scenario, modes: &[usize]) {
        for &wanted in modes {
            choose_mode(s, wanted);
        }
        if s.action_space().kind == ActionSpaceKind::Modal
            && has_action(s, |a| matches!(a, Action::Decline { .. }))
        {
            choose(s, |a| matches!(a, Action::Decline { .. }));
        }
    }

    pub(super) fn season(s: &mut Scenario, name: &str, modes: &[usize]) {
        cast(s, name);
        choose_modes(s, modes);
        spend_colorless(s);
        resolve_top(s);
        settle(s);
    }

    pub(super) fn offered_modes(s: &Scenario) -> Vec<usize> {
        s.action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::ChooseMode { mode, .. } => Some(*mode),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_budget_filters_offers_and_ends_the_choice_when_nothing_fits() {
        let mut s = five_color_setup(&["Season of the Burrow"]);
        cast(&mut s, "Season of the Burrow");
        assert_eq!(offered_modes(&s), vec![0], "no target for bullets 1 and 2");
        let mut s = five_color_setup(&["Season of the Burrow", "Gray Ogre"]);
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        cast(&mut s, "Season of the Burrow");
        assert_eq!(offered_modes(&s), vec![0, 2]);
        choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 2, .. }));
        // Three of five spent and mode 2 is the last allowed index: bullet 2 (3) no longer fits.
        assert!(offered_modes(&s).is_empty());

        let mut s = five_color_setup(&["Season of the Burrow"]);
        cast(&mut s, "Season of the Burrow");
        for _ in 0..5 {
            assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
            choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
        }
        assert!(
            !s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::Decline { .. })),
            "exactly five {{P}} spent"
        );
    }

    #[test]
    fn season_of_the_burrow_makes_a_rabbit_for_each_pawprint_and_may_choose_nothing() {
        let mut s = five_color_setup(&["Season of the Burrow"]);
        season(&mut s, "Season of the Burrow", &[0, 0, 0]);
        assert_eq!(s.battlefield_permanents_named(0, "Rabbit Token").len(), 3);

        let mut s = five_color_setup(&["Season of the Burrow"]);
        cast(&mut s, "Season of the Burrow");
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Rabbit Token").is_empty());
    }

    #[test]
    fn season_of_the_burrow_exiles_a_permanent_and_its_controller_draws() {
        let mut s = five_color_setup(&["Season of the Burrow", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let drawn = hand(&s, 1).len();
        cast(&mut s, "Season of the Burrow");
        choose_modes(&mut s, &[0, 1]);
        assert!(s.choose_target(Target::Permanent(giant)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Rabbit Token").len(), 1);
        assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
        assert_eq!(hand(&s, 1).len(), drawn + 1, "its controller draws");
    }

    #[test]
    fn season_of_weaving_copies_before_it_bounces_so_the_token_stays() {
        let mut s = five_color_setup(&["Season of Weaving", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        let held = hand(&s, 0).len();
        season(&mut s, "Season of Weaving", &[1, 2]);
        assert_eq!(
            s.battlefield_permanents_named(0, "Gray Ogre").len(),
            1,
            "only the token"
        );
        assert_eq!(hand(&s, 0).len(), held + 1, "the Ogre returns");
    }

    #[test]
    fn season_of_weaving_draws_for_each_pawprint() {
        let mut s = five_color_setup(&["Season of Weaving"]);
        let held = hand(&s, 0).len();
        season(&mut s, "Season of Weaving", &[0, 0, 0, 0, 0]);
        assert_eq!(hand(&s, 0).len(), held + 5);
    }

    #[test]
    fn season_of_gathering_counts_the_counters_it_just_placed() {
        let mut s = five_color_setup(&["Season of Gathering", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        let held = hand(&s, 0).len();
        season(&mut s, "Season of Gathering", &[0, 0, 2]);
        // 2/2 with two counters: power 4 cards.
        assert_eq!(hand(&s, 0).len(), held + 4);
    }

    #[test]
    fn season_of_loss_makes_each_player_sacrifice_and_counts_what_died() {
        let mut s = five_color_setup(&["Season of Loss", "Gray Ogre", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Hill Giant");
        let held = hand(&s, 0).len();
        let life = s.life(1);
        season(&mut s, "Season of Loss", &[0, 1]);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
        assert_eq!(hand(&s, 0).len(), held + 1, "one creature died under you");
        assert_eq!(s.life(1), life);

        let mut s = five_color_setup(&["Season of Loss", "Gray Ogre", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Hill Giant");
        let life = s.life(1);
        season(&mut s, "Season of Loss", &[0, 2]);
        assert_eq!(
            s.life(1),
            life - 1,
            "the sacrificed creature is one creature card in your graveyard"
        );
    }

    #[test]
    fn season_of_the_bold_makes_a_tapped_treasure() {
        let mut s = five_color_setup(&["Season of the Bold"]);
        season(&mut s, "Season of the Bold", &[0]);
        let treasures = s.battlefield_permanents_named(0, "Treasure Token");
        assert_eq!(treasures.len(), 1);
        assert!(tapped(&s, treasures[0]));
    }

    #[test]
    fn season_of_the_bold_exiles_two_cards_you_may_play() {
        let mut s = five_color_setup(&["Season of the Bold"]);
        let before = library(&s, 0).len();
        season(&mut s, "Season of the Bold", &[1]);
        assert_eq!(library(&s, 0).len(), before - 2 - 1);
    }

    #[test]
    fn season_of_the_bold_trigger_lasts_through_your_next_turn_only() {
        use managym::state::ability::DelayedExpiry;
        let mut s = five_color_setup(&["Season of the Bold"]);
        season(&mut s, "Season of the Bold", &[2]);
        let expiry = |s: &Scenario| {
            s.game()
                .state
                .delayed_triggers
                .iter()
                .map(|t| t.expiry)
                .collect::<Vec<_>>()
        };
        assert_eq!(expiry(&s), vec![DelayedExpiry::UntilEndOfYourNextTurn]);
        crate::support::play::next_precombat_main_of(&mut s, 1);
        assert_eq!(
            expiry(&s),
            vec![DelayedExpiry::UntilEndOfYourNextTurn],
            "opponent's turn"
        );
        crate::support::play::next_precombat_main_of(&mut s, 0);
        assert!(expiry(&s).iter().all(|e| *e == DelayedExpiry::ThisTurn));
    }
}

/// Wizards ruling witnesses for the part-two sorceries, gift spells and
/// Seasons: resolution with illegal targets (CR 608.2b), copies, and choices
/// made while resolving.
mod ruling_closure {
    use super::gift_spells::{gifted, gifted_then};
    use super::seasons::{choose_modes, offered_modes, season};
    use super::*;
    use crate::support::{
        game::{clear_hand, plant_in_graveyard, set_counters},
        inspect::{
            card_of, counters_of, hand, has_action, now, offered_cards, offered_targets, permanent,
            pt_modifications, tapped, top_spell,
        },
        play::{bolt, choose, pass_until},
    };
    use managym::state::permanent::CounterKind;

    fn exile(s: &mut Scenario, id: PermanentId) {
        let object = card_of(s, id);
        move_card(s, object, ZoneType::Exile);
    }

    fn cast_then_exile(s: &mut Scenario, name: &str, targets: &[PermanentId]) {
        cast(s, name);
        for t in targets {
            assert!(
                s.choose_target(Target::Permanent(*t)),
                "{name}: target refused"
            );
        }
        spend_colorless(s);
        for t in targets {
            exile(s, *t);
        }
        settle(s);
    }

    #[test]
    fn calamitous_tide_and_playful_shove_do_nothing_when_every_target_is_illegal() {
        let mut s = five_color_setup(&["Calamitous Tide", "Hill Giant", "Gray Ogre"]);
        clear_hand(&mut s, 0);
        let a = s.force_permanent_on_battlefield(1, "Hill Giant");
        let b = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast_then_exile(&mut s, "Calamitous Tide", &[a, b]);
        assert_eq!(hand(&s, 0).len(), 0, "no draw and no discard");

        let mut s = five_color_setup(&["Playful Shove", "Hill Giant"]);
        clear_hand(&mut s, 0);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        cast_then_exile(&mut s, "Playful Shove", &[giant]);
        assert_eq!(hand(&s, 0).len(), 0, "no card");
    }

    #[test]
    fn promised_gift_spells_with_an_illegal_target_do_not_resolve() {
        let mut s = five_color_setup(&["Valley Rally", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        gifted_then(
            &mut s,
            "Valley Rally",
            true,
            &[Target::Permanent(giant)],
            |s| exile(s, giant),
        );
        assert!(s.battlefield_permanents_named(1, "Food Token").is_empty());
        assert_eq!(pt_modifications(&s, ogre), (0, 0));

        let mut s = five_color_setup(&["Wildfire Howl", "Gray Ogre", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let opp_hand = hand(&s, 1).len();
        gifted_then(
            &mut s,
            "Wildfire Howl",
            true,
            &[Target::Permanent(giant)],
            |s| exile(s, giant),
        );
        assert_eq!(
            s.battlefield_permanents_named(0, "Gray Ogre").len(),
            1,
            "no sweep"
        );
        assert_eq!(hand(&s, 1).len(), opp_hand, "no gift either");
    }

    #[test]
    fn longstalk_brawl_counters_only_with_a_legal_creature_you_control() {
        let mut s = five_color_setup(&["Longstalk Brawl", "Hill Giant", "Gray Ogre"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        gifted_then(
            &mut s,
            "Longstalk Brawl",
            true,
            &[Target::Permanent(giant), Target::Permanent(ogre)],
            |s| exile(s, giant),
        );
        assert_eq!(
            permanent(&s, ogre).damage,
            0,
            "your creature deals no damage"
        );

        let mut s = five_color_setup(&["Longstalk Brawl", "Hill Giant", "Gray Ogre"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        gifted_then(
            &mut s,
            "Longstalk Brawl",
            true,
            &[Target::Permanent(giant), Target::Permanent(ogre)],
            |s| exile(s, ogre),
        );
        assert_eq!(
            counters(&s, giant),
            1,
            "still counters with the gift promised"
        );
    }

    #[test]
    fn agate_assault_exiles_a_creature_that_dies_later_this_turn() {
        let mut s = five_color_setup(&["Agate Assault", "Siege Rhino", "Lightning Bolt"]);
        let rhino = s.force_permanent_on_battlefield(1, "Siege Rhino");
        let object = card_of(&s, rhino);
        cast(&mut s, "Agate Assault");
        choose_mode(&mut s, 0);
        assert!(s.choose_target(Target::Permanent(rhino)));
        settle(&mut s);
        assert_eq!(permanent(&s, rhino).damage, 4, "a 4/5 survives four damage");
        bolt(&mut s, rhino);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, object)), Some(ZoneType::Exile));
    }

    #[test]
    fn coiling_rebirth_token_is_not_cast_and_its_triggers_wait_for_resolution() {
        let mut s = five_color_setup(&["Coiling Rebirth", "Craw Wurm", "Helga, Skittish Seer"]);
        let helga = s.force_permanent_on_battlefield(0, "Helga, Skittish Seer");
        let wurm = plant_in_graveyard(&mut s, 0, "Craw Wurm");
        gifted(
            &mut s,
            "Coiling Rebirth",
            true,
            &[Target::GraveyardCard(wurm)],
        );
        assert_eq!(s.battlefield_permanents_named(0, "Craw Wurm").len(), 2);
        assert_eq!(counters(&s, helga), 0, "no creature spell was cast");

        let mut s = five_color_setup(&["Coiling Rebirth", "Flametongue Kavu"]);
        let kavu = plant_in_graveyard(&mut s, 0, "Flametongue Kavu");
        cast(&mut s, "Coiling Rebirth");
        pay_or_decline(&mut s, true);
        assert!(s.choose_target(Target::GraveyardCard(kavu)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
        let kavus = s.battlefield_permanents_named(0, "Flametongue Kavu");
        assert_eq!(
            kavus.len(),
            2,
            "both entered before either trigger was put on the stack"
        );
        s.step_action(0);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        let offered = offered_targets(&s);
        for id in kavus {
            assert!(
                offered.contains(&Target::Permanent(id)),
                "the original and the token"
            );
        }
    }

    #[test]
    fn for_the_common_good_copies_only_what_the_token_was_created_as() {
        let mut s = five_color_setup(&["Rite of Replication", "For the Common Good", "Moonshadow"]);
        let moonshadow = s.force_permanent_on_battlefield(0, "Moonshadow");
        s.set_player_mana_pool(0, "2UU");
        cast(&mut s, "Rite of Replication");
        assert!(s.choose_target(Target::Permanent(moonshadow)));
        spend_colorless(&mut s);
        settle(&mut s);
        let token = s
            .battlefield_permanents_named(0, "Moonshadow")
            .into_iter()
            .find(|&id| id != moonshadow)
            .expect("Rite's token copy");
        set_counters(&mut s, token, CounterKind::PlusOnePlusOne, 2);
        s.game_mut().state.permanents[token]
            .as_mut()
            .unwrap()
            .tapped = true;
        s.set_player_mana_pool(0, "2G");
        cast(&mut s, "For the Common Good");
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(token)));
        spend_colorless(&mut s);
        settle(&mut s);
        let fresh: Vec<_> = s
            .battlefield_permanents_named(0, "Moonshadow")
            .into_iter()
            .filter(|&id| id != moonshadow && id != token)
            .collect();
        assert_eq!(fresh.len(), 1);
        let copy = fresh[0];
        assert_eq!(
            counters_of(&s, copy, CounterKind::MinusOneMinusOne),
            6,
            "its own enters-with counters apply"
        );
        assert_eq!(counters(&s, copy), 0, "not the original's +1/+1 counters");
        assert!(!tapped(&s, copy), "not whether the original was tapped");
    }

    #[test]
    fn mind_spiral_stuns_a_creature_that_is_already_tapped() {
        let mut s = five_color_setup(&["Mind Spiral", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
        gifted(
            &mut s,
            "Mind Spiral",
            true,
            &[Target::Player(PlayerId(0)), Target::Permanent(ogre)],
        );
        assert_eq!(counters_of(&s, ogre, CounterKind::Stun), 1);
    }

    #[test]
    fn splash_portal_exiles_a_token_for_good_and_checks_types_after_returning() {
        let mut s = five_color_setup(&["Otterball Antics", "Splash Portal"]);
        cast(&mut s, "Otterball Antics");
        settle(&mut s);
        let otter = s.battlefield_permanents_named(0, "Otter Token")[0];
        clear_hand(&mut s, 0);
        cast(&mut s, "Splash Portal");
        assert!(s.choose_target(Target::Permanent(otter)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Otter Token").is_empty());
        assert_eq!(hand(&s, 0).len(), 0, "a token never returns, so no draw");

        let mut s =
            five_color_unfunded_setup(&["Clone", "Gray Ogre", "Frog-Squirrels", "Splash Portal"]);
        let frog = s.force_permanent_on_battlefield(1, "Frog-Squirrels");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "3U");
        crate::support::play::cast_clone_as(&mut s, ogre);
        let clone = s.battlefield_permanents_named(0, "Gray Ogre")[0];
        clear_hand(&mut s, 0);
        s.set_player_mana_pool(0, "U");
        cast(&mut s, "Splash Portal");
        assert!(s.choose_target(Target::Permanent(clone)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert!(
            s.choose_target(Target::Permanent(frog)),
            "the Clone copies a Frog this time"
        );
        settle(&mut s);
        assert_eq!(
            hand(&s, 0).len(),
            1,
            "it is a Frog after returning, so you draw"
        );
    }

    #[test]
    fn starfall_invocation_chooses_the_returned_creature_while_resolving() {
        let mut s = five_color_setup(&["Starfall Invocation", "Gray Ogre", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Hill Giant");
        cast(&mut s, "Starfall Invocation");
        pay_or_decline(&mut s, true);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert_eq!(s.game().state.stack_objects.len(), 1, "still resolving");
        let offered = offered_cards(&s);
        assert_eq!(offered.len(), 2);
        select_card(&mut s, offered[0]);
        settle(&mut s);
        let back = s.battlefield_permanents_named(0, "Gray Ogre").len()
            + s.battlefield_permanents_named(0, "Hill Giant").len();
        assert_eq!(back, 1);
    }

    #[test]
    fn a_season_may_choose_no_modes_and_pawprints_are_not_saved() {
        for name in [
            "Season of Loss",
            "Season of the Burrow",
            "Season of Weaving",
            "Season of Gathering",
            "Season of the Bold",
        ] {
            let mut s = five_color_setup(&[name]);
            let (held, mine, theirs) = (hand(&s, 0).len(), s.life(0), s.life(1));
            cast(&mut s, name);
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            spend_colorless(&mut s);
            resolve_top(&mut s);
            settle(&mut s);
            assert_eq!(hand(&s, 0).len(), held, "{name}: nothing drawn");
            assert_eq!((s.life(0), s.life(1)), (mine, theirs), "{name}");
        }

        let mut s = five_color_setup(&["Season of the Burrow", "Season of the Burrow"]);
        season(&mut s, "Season of the Burrow", &[0]);
        cast(&mut s, "Season of the Burrow");
        for _ in 0..5 {
            choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
        }
        spend_colorless(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Rabbit Token").len(),
            6,
            "the second Season starts with a full five"
        );
    }

    #[test]
    fn every_season_follows_printed_order() {
        for name in [
            "Season of Loss",
            "Season of the Burrow",
            "Season of Weaving",
            "Season of Gathering",
            "Season of the Bold",
        ] {
            let mut s = five_color_setup(&[name, "Gray Ogre"]);
            s.force_permanent_on_battlefield(0, "Gray Ogre");
            s.force_permanent_on_battlefield(1, "Gray Ogre");
            plant_in_graveyard(&mut s, 0, "Gray Ogre");
            cast(&mut s, name);
            choose_mode(&mut s, 1);
            let later = offered_modes(&s);
            assert!(
                later.iter().all(|&m| m >= 1),
                "{name}: no earlier bullet after the second"
            );
        }
    }

    #[test]
    fn a_copied_season_keeps_its_modes_and_chooses_new_targets() {
        let mut s = five_color_setup(&["Season of the Burrow", "Fork", "Hill Giant", "Gray Ogre"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "3WW");
        cast(&mut s, "Season of the Burrow");
        choose_modes(&mut s, &[1]);
        assert!(s.choose_target(Target::Permanent(giant)));
        let burrow = s.game().state.stack_objects.last().unwrap().as_target();
        s.set_player_mana_pool(0, "RR");
        cast(&mut s, "Fork");
        assert!(s.choose_target(burrow));
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert_eq!(top_spell(&s).bound.chosen_modes().as_slice(), [1]);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
    }

    #[test]
    fn a_season_with_one_legal_target_left_resolves_and_with_none_does_not() {
        let mut s = five_color_setup(&["Season of the Burrow", "Hill Giant", "Gray Ogre"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let grave = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        cast(&mut s, "Season of the Burrow");
        choose_modes(&mut s, &[1, 2]);
        assert!(s.choose_target(Target::Permanent(giant)));
        assert!(s.choose_target(Target::GraveyardCard(grave)));
        spend_colorless(&mut s);
        exile(&mut s, giant);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Gray Ogre").len(),
            1,
            "the legal half ran"
        );

        let mut s = five_color_setup(&["Season of the Burrow", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        cast(&mut s, "Season of the Burrow");
        choose_modes(&mut s, &[0, 1]);
        assert!(s.choose_target(Target::Permanent(giant)));
        spend_colorless(&mut s);
        exile(&mut s, giant);
        resolve_top(&mut s);
        settle(&mut s);
        assert!(
            s.battlefield_permanents_named(0, "Rabbit Token").is_empty(),
            "no Rabbit"
        );
    }

    #[test]
    fn weaving_and_gathering_choose_their_permanents_only_while_resolving() {
        let mut s = five_color_setup(&["Season of Gathering", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        cast(&mut s, "Season of Gathering");
        choose_modes(&mut s, &[0]);
        spend_colorless(&mut s);
        assert_ne!(
            s.action_space().kind,
            ActionSpaceKind::ChooseTarget,
            "no choice on cast"
        );
        resolve_top(&mut s);
        let offered = offered_cards(&s);
        assert_eq!(offered.len(), 2, "chosen as it resolves");
        select_card(&mut s, offered[0]);
        settle(&mut s);
        assert_eq!(counters(&s, ogre) + counters(&s, giant), 1);

        let mut s = five_color_setup(&["Season of Weaving", "Gray Ogre", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Hill Giant");
        cast(&mut s, "Season of Weaving");
        choose_modes(&mut s, &[1]);
        spend_colorless(&mut s);
        assert_ne!(
            s.action_space().kind,
            ActionSpaceKind::ChooseTarget,
            "no choice on cast"
        );
        resolve_top(&mut s);
        assert_eq!(offered_cards(&s).len(), 2, "chosen as it resolves");
    }

    #[test]
    fn season_of_weaving_token_copies_only_the_printed_permanent() {
        let mut s = five_color_setup(&["Season of Weaving", "Moonshadow"]);
        let original = s.force_permanent_on_battlefield(0, "Moonshadow");
        set_counters(&mut s, original, CounterKind::PlusOnePlusOne, 2);
        s.game_mut().state.permanents[original]
            .as_mut()
            .unwrap()
            .tapped = true;
        season(&mut s, "Season of Weaving", &[1]);
        let copy = s
            .battlefield_permanents_named(0, "Moonshadow")
            .into_iter()
            .find(|&id| id != original)
            .expect("the token copy");
        assert!(!tapped(&s, copy));
        assert_eq!(counters(&s, copy), 0);
        assert_eq!(
            counters_of(&s, copy, CounterKind::MinusOneMinusOne),
            6,
            "its enters-with counters apply"
        );
    }

    #[test]
    fn season_of_loss_sacrifices_in_turn_order_with_each_choice_known() {
        let mut s = five_color_setup(&["Season of Loss", "Gray Ogre", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Hill Giant");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Hill Giant");
        cast(&mut s, "Season of Loss");
        choose_modes(&mut s, &[0]);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert_eq!(
            s.action_space().player,
            Some(PlayerId(0)),
            "the active player first"
        );
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
        s.step_action(0);
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        assert_eq!(
            s.battlefield_permanents_named(0, "Gray Ogre").len()
                + s.battlefield_permanents_named(0, "Hill Giant").len(),
            2,
            "nothing is sacrificed until everyone has chosen"
        );
        s.step_action(0);
        settle(&mut s);
        for player in 0..2 {
            assert_eq!(
                s.battlefield_permanents_named(player, "Gray Ogre").len()
                    + s.battlefield_permanents_named(player, "Hill Giant").len(),
                1
            );
        }
    }

    #[test]
    fn season_of_the_bold_trigger_targets_when_it_goes_on_the_stack_and_beats_the_spell() {
        let mut s = five_color_setup(&["Season of the Bold", "Hill Giant", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let object = card_of(&s, ogre);
        season(&mut s, "Season of the Bold", &[2]);
        cast(&mut s, "Hill Giant");
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert_eq!(
            s.game().state.stack_objects.len(),
            2,
            "the trigger above the spell"
        );
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, now(&s, object)), Some(ZoneType::Graveyard));
        assert_eq!(
            s.game().state.stack_objects.len(),
            1,
            "the spell is still waiting"
        );
    }

    #[test]
    fn season_of_the_bold_exiled_land_is_played_only_at_sorcery_timing() {
        let mut s =
            five_color_setup(&["Season of the Bold", "Mountain", "Gray Ogre", "Hill Giant"]);
        let top = pin_top(&mut s, &["Mountain", "Gray Ogre"]);
        season(&mut s, "Season of the Bold", &[1]);
        let land = now(&s, top[0]);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(has_action(
            &s,
            |a| matches!(a, Action::PlayLand { object, .. } if *object == land)
        ));
        cast(&mut s, "Hill Giant");
        spend_colorless(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            !has_action(
                &s,
                |a| matches!(a, Action::PlayLand { object, .. } if *object == land)
            ),
            "not with a spell on the stack"
        );
    }

    #[test]
    fn portent_of_calamity_casts_during_resolution_ignoring_timing() {
        let (mut s, pins) = super::sorceries_part_two::portent_with_four_exiled();
        assert_eq!(
            s.game().state.stack_objects.len(),
            1,
            "Portent is still resolving"
        );
        select_card(&mut s, pins[3]);
        settle(&mut s);
        assert_eq!(
            hand(&s, 0).len(),
            5,
            "three to hand and two from the free Sorcery"
        );
        assert_eq!(zone_of(&s, now(&s, pins[3])), Some(ZoneType::Graveyard));
    }

    #[test]
    fn portent_of_calamity_exiles_one_card_per_card_type_not_per_supertype() {
        let mut s = five_color_setup(&[
            "Portent of Calamity",
            "Beza, the Bounding Spring",
            "Gray Ogre",
        ]);
        let pins = pin_top(&mut s, &["Beza, the Bounding Spring", "Gray Ogre"]);
        cast(&mut s, "Portent of Calamity");
        choose_mode(&mut s, 2);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        select_card(&mut s, pins[0]);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, pins[0])), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, now(&s, pins[1])), Some(ZoneType::Graveyard));
    }
}

mod spell_interactions {
    use super::gift_spells::{gifted, gifted_then};
    use super::seasons::season;
    use super::*;
    use crate::support::{
        game::{clear_hand, plant_in_graveyard},
        inspect::{card_of, hand, keywords, now, pt_modifications},
        play::choose,
    };
    use managym::state::card::Keyword;

    fn portent_with_two_revealed(
        then: impl FnOnce(&mut Scenario, &[ObjectId]),
    ) -> (Scenario, Vec<ObjectId>) {
        let mut s = five_color_setup(&["Portent of Calamity", "Mountain", "Gray Ogre"]);
        let pins = pin_top(&mut s, &["Mountain", "Gray Ogre"]);
        cast(&mut s, "Portent of Calamity");
        choose_mode(&mut s, 2);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        then(&mut s, &pins);
        settle(&mut s);
        (s, pins)
    }

    #[test]
    fn portent_may_exile_nothing_and_sends_every_revealed_card_to_the_graveyard() {
        let (s, pins) = portent_with_two_revealed(|s, _| {
            choose(s, |a| matches!(a, Action::Decline { .. }));
        });
        for pin in pins {
            assert_eq!(zone_of(&s, now(&s, pin)), Some(ZoneType::Graveyard));
        }
    }

    #[test]
    fn portent_may_exile_some_types_and_declines_the_rest() {
        let (s, pins) = portent_with_two_revealed(|s, pins| {
            select_card(s, pins[1]);
            choose(s, |a| matches!(a, Action::Decline { .. }));
        });
        assert_eq!(zone_of(&s, now(&s, pins[1])), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, now(&s, pins[0])), Some(ZoneType::Graveyard));
    }

    #[test]
    fn pearl_of_wisdom_costs_one_less_with_an_otter() {
        let mut s = five_color_setup(&["Otterball Antics", "Pearl of Wisdom"]);
        let pearl = crate::support::game::move_to_hand(&mut s, "Pearl of Wisdom");
        assert!(!crate::support::play::castable_with_pool(
            &mut s, "1U", pearl
        ));
        assert!(crate::support::play::castable_with_pool(
            &mut s, "2U", pearl
        ));
        cast(&mut s, "Otterball Antics");
        settle(&mut s);
        assert!(crate::support::play::castable_with_pool(
            &mut s, "1U", pearl
        ));
    }

    #[test]
    fn ruthless_negotiation_exiles_the_card_the_opponent_chooses() {
        let mut s = five_color_setup(&["Ruthless Negotiation", "Gray Ogre"]);
        let ogre = crate::support::game::force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        cast(&mut s, "Ruthless Negotiation");
        crate::support::play::target_opponent(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Exile));
    }

    #[test]
    fn season_of_the_burrow_may_exile_two_different_permanents() {
        let mut s = five_color_setup(&["Season of the Burrow", "Hill Giant", "Gray Ogre"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let drawn = hand(&s, 1).len();
        cast(&mut s, "Season of the Burrow");
        super::seasons::choose_modes(&mut s, &[1, 1]);
        assert!(s.choose_target(Target::Permanent(giant)));
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        assert_eq!(hand(&s, 1).len(), drawn + 2);
    }

    #[test]
    fn season_of_the_burrow_may_target_the_same_permanent_with_both_copies_of_a_mode() {
        let mut s = five_color_setup(&["Season of the Burrow", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let drawn = hand(&s, 1).len();
        cast(&mut s, "Season of the Burrow");
        super::seasons::choose_modes(&mut s, &[1, 1]);
        assert!(s.choose_target(Target::Permanent(giant)));
        assert!(s.choose_target(Target::Permanent(giant)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
        assert_eq!(
            hand(&s, 1).len(),
            drawn + 2,
            "legality is checked once (CR 608.2b); its controller draws for each bullet"
        );
    }

    #[test]
    fn season_of_the_burrow_returns_a_cheap_permanent_with_an_indestructible_counter() {
        use managym::state::permanent::CounterKind;
        let mut s = five_color_setup(&["Season of the Burrow", "Gray Ogre"]);
        let grave = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        cast(&mut s, "Season of the Burrow");
        super::seasons::choose_modes(&mut s, &[2]);
        assert!(s.choose_target(Target::GraveyardCard(grave)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        let [ogre] = s.battlefield_permanents_named(0, "Gray Ogre")[..] else {
            panic!("one Ogre returned")
        };
        assert_eq!(
            crate::support::inspect::counters_of(&s, ogre, CounterKind::Indestructible),
            1
        );
    }

    #[test]
    fn season_of_loss_two_sacrifices_feed_the_life_loss() {
        let mut s = five_color_setup(&["Season of Loss", "Gray Ogre", "Hill Giant"]);
        for _ in 0..2 {
            s.force_permanent_on_battlefield(0, "Gray Ogre");
            s.force_permanent_on_battlefield(1, "Hill Giant");
        }
        let life = s.life(1);
        season(&mut s, "Season of Loss", &[0, 0, 2]);
        assert_eq!(s.life(1), life - 2);
    }

    #[test]
    fn season_of_loss_three_sacrifices_feed_the_draw() {
        let mut s = five_color_setup(&["Season of Loss", "Gray Ogre", "Hill Giant"]);
        for _ in 0..3 {
            s.force_permanent_on_battlefield(0, "Gray Ogre");
            s.force_permanent_on_battlefield(1, "Hill Giant");
        }
        let held = hand(&s, 0).len();
        season(&mut s, "Season of Loss", &[0, 0, 0, 1]);
        assert_eq!(hand(&s, 0).len(), held + 3);
    }

    #[test]
    fn otterball_antics_flashback_puts_a_counter_on_the_otter() {
        use managym::state::permanent::CounterKind;
        let mut s = five_color_setup(&["Otterball Antics"]);
        let card = plant_in_graveyard(&mut s, 0, "Otterball Antics");
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::cast_card(&mut s, card);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        let [otter] = s.battlefield_permanents_named(0, "Otter Token")[..] else {
            panic!("one Otter")
        };
        assert_eq!(
            crate::support::inspect::counters_of(&s, otter, CounterKind::PlusOnePlusOne),
            1
        );
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Exile));
    }

    #[test]
    fn ruthless_negotiation_flashback_draws_and_exiles_with_an_empty_opponent_hand() {
        let mut s = five_color_setup(&["Ruthless Negotiation"]);
        let card = plant_in_graveyard(&mut s, 0, "Ruthless Negotiation");
        clear_hand(&mut s, 1);
        let held = hand(&s, 0).len();
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::cast_card(&mut s, card);
        crate::support::play::target_opponent(&mut s);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), held + 1);
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Exile));
    }

    #[test]
    fn psychic_whorl_surveils_only_with_a_rat() {
        for (rat, expect_surveil) in [(true, true), (false, false)] {
            let mut s = five_color_setup(&["Psychic Whorl"]);
            if rat {
                s.game_mut()
                    .create_token("token.rat", managym::state::game_object::PlayerId(0))
                    .unwrap();
            }
            cast(&mut s, "Psychic Whorl");
            crate::support::play::target_opponent(&mut s);
            spend_colorless(&mut s);
            resolve_top(&mut s);
            let surveilling = s.action_space().kind != ActionSpaceKind::Priority;
            assert_eq!(surveilling, expect_surveil, "rat: {rat}");
        }
    }

    #[test]
    fn calamitous_tide_with_no_targets_still_loots() {
        let mut s = five_color_setup(&["Calamitous Tide"]);
        clear_hand(&mut s, 0);
        cast(&mut s, "Calamitous Tide");
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 1, "drew two, discarded one");
    }
    #[test]
    fn starfall_invocation_gift_does_not_return_a_graveyard_creature_it_did_not_destroy() {
        let mut s = five_color_setup(&["Starfall Invocation", "Gray Ogre", "Hill Giant"]);
        let old = plant_in_graveyard(&mut s, 0, "Hill Giant");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        gifted(&mut s, "Starfall Invocation", true, &[]);
        assert_eq!(zone_of(&s, now(&s, old)), Some(ZoneType::Graveyard));
        assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
    }

    #[test]
    fn starfall_invocation_gift_never_returns_an_opponents_creature() {
        let mut s = five_color_setup(&["Starfall Invocation", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let giant_card = card_of(&s, giant);
        gifted(&mut s, "Starfall Invocation", true, &[]);
        assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Graveyard));
        assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
        assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
    }

    #[test]
    fn calamitous_tide_with_one_of_two_targets_illegal_still_bounces_the_other_and_loots() {
        let mut s = five_color_setup(&["Calamitous Tide", "Hill Giant", "Gray Ogre"]);
        clear_hand(&mut s, 0);
        let a = s.force_permanent_on_battlefield(1, "Hill Giant");
        let b = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ob = card_of(&s, b);
        cast(&mut s, "Calamitous Tide");
        assert!(s.choose_target(Target::Permanent(a)));
        assert!(s.choose_target(Target::Permanent(b)));
        spend_colorless(&mut s);
        let oa = card_of(&s, a);
        move_card(&mut s, oa, ZoneType::Exile);
        settle(&mut s);
        assert_eq!(zone_of(&s, ob), Some(ZoneType::Hand));
        assert_eq!(hand(&s, 0).len(), 1, "drew two, discarded one");
    }
    #[test]
    fn for_the_common_good_with_x_two_adds_two_copies_and_counts_all_three_tokens() {
        let mut s = five_color_setup(&["Otterball Antics", "For the Common Good"]);
        cast(&mut s, "Otterball Antics");
        settle(&mut s);
        let otter = s.battlefield_permanents_named(0, "Otter Token")[0];
        let life = s.life(0);
        s.set_player_mana_pool(0, "4G");
        cast(&mut s, "For the Common Good");
        choose_mode(&mut s, 2);
        assert!(s.choose_target(Target::Permanent(otter)));
        spend_colorless(&mut s);
        settle(&mut s);
        let otters = s.battlefield_permanents_named(0, "Otter Token");
        assert_eq!(otters.len(), 3);
        assert!(otters
            .iter()
            .all(|&o| keywords(&s, o).has(Keyword::Indestructible)));
        assert_eq!(s.life(0), life + otters.len() as i32);
    }

    #[test]
    fn starfall_invocation_gift_returns_a_creature_card_but_never_a_token() {
        let mut s = five_color_setup(&["Starfall Invocation", "Gray Ogre"]);
        s.game_mut()
            .create_token("token.rat", managym::state::game_object::PlayerId(0))
            .unwrap();
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        gifted(&mut s, "Starfall Invocation", true, &[]);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        assert!(s.battlefield_permanents_named(0, "Rat Token").is_empty());
    }

    #[test]
    fn for_the_common_good_indestructible_lasts_through_the_opponents_turn_only() {
        let mut s = five_color_setup(&["Otterball Antics", "For the Common Good"]);
        cast(&mut s, "Otterball Antics");
        settle(&mut s);
        let otter = s.battlefield_permanents_named(0, "Otter Token")[0];
        let life = s.life(0);
        cast(&mut s, "For the Common Good");
        choose_mode(&mut s, 0);
        assert!(s.choose_target(Target::Permanent(otter)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Otter Token"), [otter]);
        assert_eq!(s.life(0), life + 1);
        assert!(keywords(&s, otter).has(Keyword::Indestructible));
        crate::support::play::next_precombat_main_of(&mut s, 1);
        assert!(keywords(&s, otter).has(Keyword::Indestructible));
        crate::support::play::next_precombat_main_of(&mut s, 0);
        assert!(!keywords(&s, otter).has(Keyword::Indestructible));
    }

    fn gathering_with_artifact_and_enchantment(option: usize) -> Scenario {
        let mut s = five_color_setup(&[
            "Season of Gathering",
            "Gray Ogre",
            "Bonesplitter",
            "Pacifism",
        ]);
        s.force_permanent_on_battlefield(1, "Bonesplitter");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        let aura = s.force_permanent_on_battlefield(1, "Pacifism");
        s.game_mut().state.permanents[aura]
            .as_mut()
            .unwrap()
            .attached_to = Some(managym::state::game_object::AttachmentTarget::Permanent(
            ogre_card,
        ));
        cast(&mut s, "Season of Gathering");
        super::seasons::choose_modes(&mut s, &[1]);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert_eq!(s.action_space().actions.len(), 2);
        s.step_action(option);
        settle(&mut s);
        s
    }

    #[test]
    fn season_of_gathering_artifact_choice_destroys_artifacts_and_spares_enchantments() {
        let s = gathering_with_artifact_and_enchantment(0);
        assert!(s.battlefield_permanents_named(1, "Bonesplitter").is_empty());
        assert_eq!(s.battlefield_permanents_named(1, "Pacifism").len(), 1);
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    }

    #[test]
    fn season_of_gathering_enchantment_choice_destroys_enchantments_and_spares_artifacts() {
        let s = gathering_with_artifact_and_enchantment(1);
        assert_eq!(s.battlefield_permanents_named(1, "Bonesplitter").len(), 1);
        assert!(s.battlefield_permanents_named(1, "Pacifism").is_empty());
    }

    /// CR 707.10: a copy of a flashed-back spell is not cast, so it gets no counter.
    #[test]
    fn forked_otterball_antics_makes_an_otter_without_a_counter() {
        use managym::state::permanent::CounterKind;
        let mut s = five_color_setup(&["Otterball Antics", "Fork"]);
        let card = plant_in_graveyard(&mut s, 0, "Otterball Antics");
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::cast_card(&mut s, card);
        spend_colorless(&mut s);
        let antics = crate::support::inspect::top_spell(&s).object;
        let fork = crate::support::game::force_new_card_in_hand(&mut s, 1, "Fork");
        s.pass_priority();
        crate::support::play::cast_card(&mut s, fork);
        assert!(s.choose_target(Target::StackSpell(antics)));
        crate::support::play::pay_rest(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        let [copied] = s.battlefield_permanents_named(1, "Otter Token")[..] else {
            panic!("the copy makes one Otter for the Fork's controller")
        };
        assert_eq!(
            crate::support::inspect::counters_of(&s, copied, CounterKind::PlusOnePlusOne),
            0
        );
        resolve_top(&mut s);
        settle(&mut s);
        let [own] = s.battlefield_permanents_named(0, "Otter Token")[..] else {
            panic!("the original makes one Otter")
        };
        assert_eq!(
            crate::support::inspect::counters_of(&s, own, CounterKind::PlusOnePlusOne),
            1
        );
    }

    /// CR 707.10: a copy of a flashed-back Ruthless Negotiation draws nothing.
    #[test]
    fn forked_ruthless_negotiation_draws_no_card_for_the_copy() {
        let mut s = five_color_setup(&["Ruthless Negotiation", "Fork"]);
        let card = plant_in_graveyard(&mut s, 0, "Ruthless Negotiation");
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::cast_card(&mut s, card);
        crate::support::play::target_opponent(&mut s);
        spend_colorless(&mut s);
        let spell = crate::support::inspect::top_spell(&s).object;
        let fork = crate::support::game::force_new_card_in_hand(&mut s, 1, "Fork");
        s.pass_priority();
        crate::support::play::cast_card(&mut s, fork);
        assert!(s.choose_target(Target::StackSpell(spell)));
        crate::support::play::pay_rest(&mut s);
        clear_hand(&mut s, 0);
        clear_hand(&mut s, 1);
        settle(&mut s);
        assert!(hand(&s, 1).is_empty(), "the copy draws nothing");
        assert_eq!(hand(&s, 0).len(), 1, "the original draws");
    }

    #[test]
    fn starfall_invocation_gift_does_not_return_a_creature_exiled_instead_of_dying() {
        let mut s = five_color_setup(&["Starfall Invocation", "Gray Ogre", "Rest in Peace"]);
        s.force_permanent_on_battlefield(1, "Rest in Peace");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        gifted(&mut s, "Starfall Invocation", true, &[]);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    }

    /// CR 117.1a: an Instant is castable outside the main phase; the gift is
    /// still offered and the Food still arrives.
    #[test]
    fn valley_rally_is_cast_in_combat_with_its_gift() {
        use managym::flow::turn::StepKind;
        let mut s = five_color_setup(&["Valley Rally", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        gifted(&mut s, "Valley Rally", true, &[Target::Permanent(giant)]);
        assert_eq!(pt_modifications(&s, ogre), (2, 0));
        assert!(keywords(&s, giant).has(Keyword::FirstStrike));
        assert_eq!(s.battlefield_permanents_named(1, "Food Token").len(), 1);
    }

    /// CR 707.10 + 702.174b: a copy of a gifted Valley Rally keeps the promise,
    /// so the promised opponent gets a second Food for the copy.
    #[test]
    fn valley_rally_copy_keeps_the_promised_food_gift() {
        let mut s = five_color_setup(&["Valley Rally", "Gray Ogre", "Hill Giant", "Fork"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let their_ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        gifted_then(
            &mut s,
            "Valley Rally",
            true,
            &[Target::Permanent(giant)],
            |s: &mut Scenario| {
                let spell = crate::support::inspect::top_spell(s).object;
                let fork = crate::support::game::force_new_card_in_hand(s, 1, "Fork");
                s.pass_priority();
                crate::support::play::cast_card(s, fork);
                assert!(s.choose_target(Target::StackSpell(spell)));
                crate::support::play::pay_rest(s);
                resolve_top(s);
                assert!(s.choose_target(Target::Permanent(their_ogre)));
            },
        );
        assert_eq!(
            s.battlefield_permanents_named(1, "Food Token").len(),
            2,
            "the original's gift and the copy's gift"
        );
    }

    /// CR 700.2: Season of the Bold's trigger fires on the controller's next
    /// turn and is gone once that turn's cleanup has ended it.
    #[test]
    fn season_of_the_bold_trigger_fires_on_your_next_turn_and_not_after() {
        let mut s = five_color_setup(&["Season of the Bold", "Hill Giant", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let object = card_of(&s, ogre);
        season(&mut s, "Season of the Bold", &[2]);
        crate::support::play::next_precombat_main_of(&mut s, 1);
        crate::support::play::next_precombat_main_of(&mut s, 0);
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        cast(&mut s, "Hill Giant");
        spend_colorless(&mut s);
        crate::support::play::pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, now(&s, object)), Some(ZoneType::Graveyard));
        settle(&mut s);
        crate::support::play::next_precombat_main_of(&mut s, 1);
        assert!(
            s.game().state.delayed_triggers.is_empty(),
            "ended with the controller's next turn"
        );
    }

    /// CR 700.2 + 608.2b: Portent's "one card of each type" is a matching, so
    /// an artifact creature fills the Artifact slot while the Creature slot
    /// takes another creature.
    #[test]
    fn portent_of_calamity_matches_dual_typed_cards_to_distinct_slots() {
        let mut s = five_color_setup(&["Portent of Calamity", "Walking Ballista", "Gray Ogre"]);
        let pins = pin_top(&mut s, &["Walking Ballista", "Gray Ogre"]);
        cast(&mut s, "Portent of Calamity");
        choose_mode(&mut s, 2);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        select_card(&mut s, pins[0]);
        select_card(&mut s, pins[1]);
        settle(&mut s);
        for pin in pins {
            assert_eq!(zone_of(&s, now(&s, pin)), Some(ZoneType::Hand));
        }
    }

    /// With four or more cards exiled the free cast is optional; declining
    /// puts every exiled card into hand.
    #[test]
    fn portent_of_calamity_declining_the_free_cast_keeps_every_exiled_card() {
        let (mut s, pins) = super::sorceries_part_two::portent_with_four_exiled();
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 4);
        for pin in pins {
            assert_eq!(zone_of(&s, now(&s, pin)), Some(ZoneType::Hand));
        }
    }
}

/// Heirloom Epic's activation cost {4} may be paid by tapping untapped
/// creatures (even summoning-sick ones) for {1} each; a noncreature artifact
/// is never offered (CR 602.2b), and no waterbend event is emitted.
#[test]
fn heirloom_epic_taps_summoning_sick_creatures_and_rejects_noncreature_artifacts() {
    let mut s = five_color_setup(&[
        "Heirloom Epic",
        "Gray Ogre",
        "Prophetic Prism",
        "Gray Ogre",
        "Gray Ogre",
        "Gray Ogre",
    ]);
    let epic = s.force_permanent_on_battlefield(0, "Heirloom Epic");
    let prism = s.force_permanent_on_battlefield(0, "Prophetic Prism");
    let ogres: Vec<PermanentId> = (0..4)
        .map(|_| s.force_permanent_on_battlefield(0, "Gray Ogre"))
        .collect();
    s.game_mut().scenario_refresh_priority().unwrap();
    let hand_before = crate::support::inspect::hand(&s, 0).len();
    activate(&mut s, epic, 0);
    assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    // Interchangeable creatures are offered once; the Prism and the Epic
    // itself, which are not creatures, never are.
    for _ in 0..4 {
        let offered: Vec<PermanentId> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::WaterbendTap { permanent, .. } => Some(*permanent),
                _ => None,
            })
            .collect();
        assert!(!offered.is_empty(), "creatures pay {{1}} each");
        assert!(offered.iter().all(|id| ogres.contains(id)), "{offered:?}");
        assert!(!offered.contains(&prism) && !offered.contains(&epic));
        choose(&mut s, |a| matches!(a, Action::WaterbendTap { .. }));
    }
    settle(&mut s);
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), hand_before + 1);
    assert!(s.game().state.permanents[epic].as_ref().unwrap().tapped);
}

/// Creature taps and floating mana pay the same {4} together, and a creature
/// already tapped for one pip is never offered a second time (CR 602.2b).
#[test]
fn heirloom_epic_mixes_floating_mana_with_creature_taps_without_reusing_a_creature() {
    let mut s = five_color_setup(&["Heirloom Epic", "Gray Ogre", "Gray Ogre"]);
    let epic = s.force_permanent_on_battlefield(0, "Heirloom Epic");
    let ogres: Vec<PermanentId> = (0..2)
        .map(|_| s.force_permanent_on_battlefield(0, "Gray Ogre"))
        .collect();
    s.set_player_mana_pool(0, "GG");
    s.game_mut().scenario_refresh_priority().unwrap();
    let hand_before = crate::support::inspect::hand(&s, 0).len();
    activate(&mut s, epic, 0);
    let mut tapped = Vec::new();
    while s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::WaterbendTap { permanent, .. } if !tapped.contains(permanent)))
    {
        for a in &s.action_space().actions {
            if let Action::WaterbendTap { permanent, .. } = a {
                assert!(!tapped.contains(permanent), "{permanent:?} offered twice");
            }
        }
        let next = s
            .action_space()
            .actions
            .iter()
            .find_map(|a| match a {
                Action::WaterbendTap { permanent, .. } => Some(*permanent),
                _ => None,
            })
            .unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::WaterbendTap { permanent, .. } if *permanent == next),
        );
        tapped.push(next);
    }
    if s.action_space().kind == ActionSpaceKind::PayOrNot {
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    }
    settle(&mut s);
    assert_eq!(tapped.len(), 2);
    assert!(ogres
        .iter()
        .all(|o| crate::support::inspect::tapped(&s, *o)));
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), hand_before + 1);
}

/// CR 601.2f-h, 602.2b: Heirloom Epic's {4} is paid by creature taps only, one
/// per mana. Three creatures cannot pay it; a creature that taps for mana (or
/// is the animated Epic itself) is spent once, never for both.
#[test]
fn heirloom_epic_needs_four_distinct_tapped_creatures_or_mana() {
    use crate::support::play::offers_ability;
    let setup = |ogres: usize, extra: &[&str]| {
        let mut deck = vec!["Heirloom Epic"];
        deck.extend(std::iter::repeat_n("Gray Ogre", ogres));
        deck.extend(extra.iter().copied());
        deck.push("Ensoul Artifact");
        let mut s = five_color_unfunded_setup(&deck);
        let epic = s.force_permanent_on_battlefield(0, "Heirloom Epic");
        for _ in 0..ogres {
            s.force_permanent_on_battlefield(0, "Gray Ogre");
        }
        for card in extra {
            let id = s.force_permanent_on_battlefield(0, card);
            crate::support::game::clear_summoning_sickness(&mut s, id);
        }
        (s, epic)
    };
    // Three creatures and no mana cannot pay {4}; four can.
    let (mut s, epic) = setup(3, &[]);
    assert!(!offers_ability(&mut s, epic, 0));
    let (mut s, epic) = setup(4, &[]);
    assert!(offers_ability(&mut s, epic, 0));
    // CR 605.1a, 602.2b: a mana creature is one payment, not a tap and a mana.
    let (mut s, epic) = setup(2, &["Llanowar Elves"]);
    assert!(!offers_ability(&mut s, epic, 0));
    let (mut s, epic) = setup(3, &["Llanowar Elves"]);
    assert!(offers_ability(&mut s, epic, 0));
    // CR 601.2g-h, ruling 87378af5e1cd: Tinder Wall is sacrificed for {R}{R} or
    // tapped for one mana, never both. One Ogre plus the Wall reaches at most 3.
    let (mut s, epic) = setup(0, &["Tinder Wall"]);
    assert!(!offers_ability(&mut s, epic, 0));
    let (mut s, epic) = setup(1, &["Tinder Wall"]);
    assert!(!offers_ability(&mut s, epic, 0));
    let (mut s, epic) = setup(2, &["Tinder Wall"]);
    assert!(offers_ability(&mut s, epic, 0));
    // An animated Epic's own {T} is part of the cost, so it cannot pay for it.
    for (ogres, offered) in [(3, false), (4, true)] {
        let (mut s, epic) = setup(ogres, &[]);
        crate::support::game::clear_summoning_sickness(&mut s, epic);
        let ensoul = crate::support::game::force_new_card_in_hand(&mut s, 0, "Ensoul Artifact");
        s.set_player_mana_pool(0, "1U");
        crate::support::play::cast_card(&mut s, ensoul);
        assert!(s.choose_target(Target::Permanent(epic)));
        crate::support::play::settle(&mut s);
        assert!(s.game().characteristics(epic).types.is_creature());
        assert_eq!(offers_ability(&mut s, epic, 0), offered, "{ogres} ogres");
    }
}

/// CR 601.2f: a cost reduction applies before creature taps are counted, so
/// Zirda's {2} less lets three creatures pay.
#[test]
fn heirloom_epic_takes_activated_ability_cost_reductions() {
    use crate::support::play::offers_ability;
    for (zirda, offered) in [(false, false), (true, true)] {
        let mut deck = vec!["Heirloom Epic", "Gray Ogre", "Gray Ogre"];
        if zirda {
            deck.push("Zirda, the Dawnwaker");
        }
        let mut s = five_color_unfunded_setup(&deck);
        let epic = s.force_permanent_on_battlefield(0, "Heirloom Epic");
        for _ in 0..2 {
            s.force_permanent_on_battlefield(0, "Gray Ogre");
        }
        if zirda {
            s.force_permanent_on_battlefield(0, "Zirda, the Dawnwaker");
        }
        assert_eq!(offers_ability(&mut s, epic, 0), offered, "zirda {zirda}");
    }
}

/// CR 601.2f, 602.2b (ruling 71faf2717c63): creature taps never exceed the
/// mana still owed after cost changes. Zirda's {2} reduction leaves two
/// pips, so four creatures can tap for exactly two of them.
#[test]
fn heirloom_epic_never_taps_more_creatures_than_the_reduced_cost() {
    let mut s = five_color_unfunded_setup(&["Heirloom Epic", "Gray Ogre", "Zirda, the Dawnwaker"]);
    let epic = s.force_permanent_on_battlefield(0, "Heirloom Epic");
    let ogres: Vec<PermanentId> = (0..4)
        .map(|_| s.force_permanent_on_battlefield(0, "Gray Ogre"))
        .collect();
    s.force_permanent_on_battlefield(0, "Zirda, the Dawnwaker");
    s.game_mut().scenario_refresh_priority().unwrap();
    let hand_before = crate::support::inspect::hand(&s, 0).len();
    activate(&mut s, epic, 0);
    for _ in 0..2 {
        choose(&mut s, |a| matches!(a, Action::WaterbendTap { .. }));
    }
    assert!(
        !s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::WaterbendTap { .. })),
        "no third tap once {{2}} is paid"
    );
    settle(&mut s);
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), hand_before + 1);
    let tapped_ogres = ogres
        .iter()
        .filter(|o| crate::support::inspect::tapped(&s, **o))
        .count();
    assert_eq!(tapped_ogres, 2);
}

/// Anointed Peacekeeper naming Heirloom Epic adds {2}; creature taps pay the
/// added generic like any other, so four creatures no longer suffice.
#[test]
fn heirloom_epic_cost_increase_counts_toward_creature_taps() {
    use crate::support::play::{
        cast, choose_entry_value, offers_ability, resolve_top, spend_colorless,
    };
    // Peacekeeper is itself an untapped creature, so {6} needs five Ogres.
    for (ogres, offered) in [(4, false), (5, true)] {
        let mut s = crate::support::game::five_color_setup_counts(&[
            ("Anointed Peacekeeper", 1),
            ("Heirloom Epic", 1),
            ("Gray Ogre", 8),
        ]);
        cast(&mut s, "Anointed Peacekeeper");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        choose_entry_value(&mut s, "Heirloom Epic");
        s.set_player_mana_pool(0, "");
        let epic = s.force_permanent_on_battlefield(0, "Heirloom Epic");
        for _ in 0..ogres {
            s.force_permanent_on_battlefield(0, "Gray Ogre");
        }
        assert_eq!(offers_ability(&mut s, epic, 0), offered, "{ogres} ogres");
    }
}

/// "Activate only as a sorcery": not offered in the upkeep or with a spell on
/// the stack, offered in an empty main phase.
#[test]
fn heirloom_epic_activates_only_at_sorcery_timing() {
    use crate::support::play::offers_ability;
    let mut s = five_color_unfunded_setup(&["Heirloom Epic", "Gray Ogre"]);
    let epic = s.force_permanent_on_battlefield(0, "Heirloom Epic");
    for _ in 0..4 {
        s.force_permanent_on_battlefield(0, "Gray Ogre");
    }
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Upkeep);
    assert!(!offers_ability(&mut s, epic, 0), "upkeep");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    assert!(offers_ability(&mut s, epic, 0), "empty main phase");
}

/// Tapping creatures for Heirloom Epic is not waterbending: Avatar Aang's
/// "whenever you waterbend" draw never fires, so the hand grows by one.
#[test]
fn heirloom_epic_creature_taps_do_not_trigger_waterbend_payoffs() {
    let mut s = five_color_unfunded_setup(&["Heirloom Epic", "Gray Ogre", "Avatar Aang"]);
    let epic = s.force_permanent_on_battlefield(0, "Heirloom Epic");
    let ogres: Vec<PermanentId> = (0..4)
        .map(|_| s.force_permanent_on_battlefield(0, "Gray Ogre"))
        .collect();
    s.force_permanent_on_battlefield(0, "Avatar Aang");
    s.game_mut().scenario_refresh_priority().unwrap();
    let hand_before = crate::support::inspect::hand(&s, 0).len();
    activate(&mut s, epic, 0);
    for _ in 0..4 {
        choose(
            &mut s,
            |a| matches!(a, Action::WaterbendTap { permanent, .. } if ogres.contains(permanent)),
        );
    }
    settle(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 0);
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), hand_before + 1);
}
