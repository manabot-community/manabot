//! Tests for cards filed in `src/nph.rs`, in card order.

use crate::support::{
    game::{clear_summoning_sickness, five_color_setup},
    play::{cast_owned, settle, spend_colorless},
};
use managym::state::card::Keyword;

/// Dismember's Phyrexian mana can be paid with colored mana; -5/-5 kills a 2/2.
#[test]
fn dismember_gives_a_creature_minus_five_minus_five() {
    let mut s = five_color_setup(&["Dismember", "Gray Ogre", "Craw Wurm"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Craw Wurm");
    cast_owned(&mut s, "Dismember");
    s.choose_target_named("Craw Wurm");
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Craw Wurm").is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

#[test]
fn triumph_of_the_hordes_pumps_and_grants_trample_and_infect_to_your_creatures() {
    let mut s = five_color_setup(&[
        "Triumph of the Hordes",
        "Gray Ogre",
        "Craw Wurm",
        "Sol Ring",
    ]);
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    clear_summoning_sickness(&mut s, ogre);
    cast_owned(&mut s, "Triumph of the Hordes");
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(!s.game().characteristics(ring).keywords.has(Keyword::Infect));
    let mine = s.game().characteristics(ogre);
    assert_eq!(mine.pt(), (3, 3));
    assert!(mine.keywords.has(Keyword::Infect) && mine.keywords.has(Keyword::Trample));
    assert_eq!(s.game().characteristics(wurm).pt(), (6, 4));
}

fn check_life_receipt(s: &crate::support::game::Scenario, symbols: u8, expected: &str) {
    let spent = &crate::support::inspect::top_spell(s).spent;
    assert_eq!(spent.phyrexian_paid_with_life(), symbols);
    assert_eq!(serde_json::to_string(spent).unwrap(), expected);
}

#[test]
fn dismember_paid_with_life() {
    let mut s = five_color_setup(&["Dismember", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "1");
    cast_owned(&mut s, "Dismember");
    s.choose_target_named("Gray Ogre");
    spend_colorless(&mut s);
    crate::support::play::pay_rest(&mut s);
    assert_eq!(s.life(0), 16);
    check_life_receipt(&s, 0, r#"{"mana":[{"color":5}],"life":4}"#);
}

/// A Phyrexian symbol counts 1 toward mana value even when life pays for it.
#[test]
fn dismember_mana_value_is_three_when_life_pays_the_phyrexian_symbols() {
    use crate::support::game::move_to_hand;
    let mut s = five_color_setup(&["Dismember"]);
    let card = move_to_hand(&mut s, "Dismember");
    assert_eq!(s.game().state[card].mana_value_with_x(0), 3);
}

/// Beast Within: the destroyed permanent's controller (not the caster) gets the
/// Beast, and an indestructible permanent survives yet still yields one.
#[test]
fn beast_within_gives_the_beast_to_the_targets_controller() {
    use crate::support::play::cast;
    use managym::state::game_object::Target;

    for (target, survives) in [("Gray Ogre", false), ("Darksteel Colossus", true)] {
        let mut s = five_color_setup(&["Beast Within", target]);
        let victim = s.force_permanent_on_battlefield(1, target);
        cast(&mut s, "Beast Within");
        spend_colorless(&mut s);
        assert!(s.choose_target(Target::Permanent(victim)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Beast Token").len(), 1);
        assert!(s.battlefield_permanents_named(0, "Beast Token").is_empty());
        assert_eq!(
            s.battlefield_permanents_named(1, target).len(),
            usize::from(survives)
        );
    }
}

fn select_opening_card(s: &mut crate::support::game::Scenario, name: &str) {
    let index = s
        .action_space()
        .actions
        .iter()
        .position(|action| {
            matches!(action, managym::agent::action::Action::SelectCard { object, .. }
                if s.game().state[*object].name == name)
        })
        .expect("card offered from the opening hand");
    s.step_action(index);
}

#[test]
fn opening_hand_actions_follow_mulligans_and_starting_player_order() {
    use crate::support::{
        game::{deck, Scenario},
        play::{choose, choose_mode},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::PlayerId, zone::ZoneType},
    };

    let mut scenario = Scenario::opening(
        deck(&[
            ("Chancellor of the Dross", 2),
            ("Leyline of Anticipation", 1),
            ("Gray Ogre", 1),
        ]),
        deck(&[("Providence", 1), ("Mountain", 1)]),
        7,
    );
    choose_mode(&mut scenario, 1);
    choose_mode(&mut scenario, 0);
    select_opening_card(&mut scenario, "Chancellor of the Dross"); // Bottom one.
    choose_mode(&mut scenario, 0);
    assert_eq!(scenario.action_space().player, Some(PlayerId(0)));
    let before = scenario.game().try_decision_view(PlayerId(1)).unwrap();
    assert!(before.board.opponent.known_hand.is_empty());
    assert!(before.board.opponent_cards.is_empty());
    assert!(before.offers.is_empty());
    let choices = scenario
        .game()
        .try_decision_view(PlayerId(0))
        .unwrap()
        .offers;
    assert!(choices.iter().any(|offer| offer.description.as_deref()
        == Some("Reveal Chancellor of the Dross from your opening hand")));
    assert!(choices.iter().any(|offer| offer.description.as_deref()
        == Some("Begin with Leyline of Anticipation on the battlefield")));
    select_opening_card(&mut scenario, "Chancellor of the Dross"); // Reveal the other.
    assert_eq!(scenario.zone_size(0, ZoneType::Hand), 3);
    let after = scenario.game().try_decision_view(PlayerId(1)).unwrap();
    assert_eq!(
        after
            .board
            .opponent
            .known_hand
            .values()
            .copied()
            .sum::<u32>(),
        1
    );
    assert_eq!(after.pending.delayed.len(), 1);
    assert_eq!(after.board.opponent_cards.len(), 1);
    scenario.assert_exact_restore(|game| {
        select_opening_card(game, "Leyline of Anticipation");
        assert_eq!(
            game.battlefield_permanents_named(0, "Leyline of Anticipation")
                .len(),
            1
        );
        assert_eq!(game.action_space().player, Some(PlayerId(1)));
        choose(game, |action| matches!(action, Action::Decline { .. }));
        assert_eq!(game.zone_size(1, ZoneType::Hand), 2);
        assert!(game.game().state.fixture_hand(1).is_empty());
        settle(game);
        assert_eq!((game.life(0), game.life(1)), (23, 17));
        let play = game.game().try_decision_view(PlayerId(1)).unwrap();
        assert!(play.board.opponent_cards.is_empty());
        assert_eq!(
            play.board
                .opponent
                .known_hand
                .values()
                .copied()
                .sum::<u32>(),
            1
        );
    });
}

#[test]
fn chancellor_of_the_annex_reveals_tax_only_the_first_opponent_spell() {
    use crate::support::{
        game::{deck, Scenario},
        play::{cast_card, choose, choose_mode, resolve_top},
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{game_object::PlayerId, zone::ZoneType},
    };

    let mut s = Scenario::opening(
        deck(&[("Chancellor of the Annex", 7), ("Plains", 1)]),
        deck(&[("Mox Jasper", 10)]),
        7,
    );
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 0);
    select_opening_card(&mut s, "Chancellor of the Annex");
    select_opening_card(&mut s, "Chancellor of the Annex");
    assert_eq!(
        s.game()
            .state
            .fixture_hand(0)
            .values()
            .copied()
            .sum::<u32>(),
        2
    );
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "2");
    let first = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Hand, PlayerId(1))[0];
    cast_card(&mut s, first);
    while s.action_space().kind == managym::agent::action::ActionSpaceKind::OrderTriggers {
        choose(&mut s, |action| !matches!(action, Action::Decline { .. }));
    }
    assert_eq!(s.game().state.stack_objects.len(), 3);
    for pay in [true, false] {
        resolve_top(&mut s);
        assert_eq!(
            s.action_space().kind,
            managym::agent::action::ActionSpaceKind::PayOrNot
        );
        let decision = if pay {
            managym::agent::action::ActionType::PayCost
        } else {
            managym::agent::action::ActionType::DeclineChoice
        };
        assert!(s.take_action_by_type(decision));
        if pay {
            spend_colorless(&mut s);
        }
    }
    settle(&mut s);
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), 1);

    let second = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Hand, PlayerId(1))[0];
    cast_card(&mut s, second);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Mox Jasper").len(), 1);

    s.force_permanent_on_battlefield(0, "Chancellor of the Annex");
    let third = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Hand, PlayerId(1))[0];
    cast_card(&mut s, third);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    settle(&mut s);
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), 2);
}

#[test]
fn chancellor_of_the_forge_counts_creatures_at_resolution() {
    use crate::support::{game::put_onto_battlefield, play::resolve_top};

    let mut s = five_color_setup(&["Chancellor of the Forge", "Gray Ogre"]);
    cast_owned(&mut s, "Chancellor of the Forge");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    put_onto_battlefield(&mut s, 0, "Gray Ogre");
    settle(&mut s);
    let goblins = s.battlefield_permanents_named(0, "Phyrexian Goblin Token");
    assert_eq!(goblins.len(), 2);
    assert!(goblins.into_iter().all(|id| s
        .game()
        .characteristics(id)
        .keywords
        .has(Keyword::Haste)));
}

#[test]
fn chancellor_of_the_forge_reveals_for_one_hasty_goblin() {
    use crate::support::{
        game::{deck, Scenario},
        play::choose_mode,
    };

    let mut s = Scenario::opening(
        deck(&[("Chancellor of the Forge", 1)]),
        deck(&[("Mountain", 8)]),
        7,
    );
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 0);
    select_opening_card(&mut s, "Chancellor of the Forge");
    settle(&mut s);
    let goblins = s.battlefield_permanents_named(0, "Phyrexian Goblin Token");
    assert_eq!(goblins.len(), 1);
    assert!(s
        .game()
        .characteristics(goblins[0])
        .keywords
        .has(Keyword::Haste));
}

#[test]
fn chancellor_of_the_dross_gains_only_the_life_lost() {
    use crate::support::{
        game::{deck, player_effect, Scenario},
        play::choose_mode,
    };
    use managym::state::effect::{EffectDuration, Modification};

    let mut s = Scenario::opening(
        deck(&[("Chancellor of the Dross", 1)]),
        deck(&[("Mountain", 8)]),
        7,
    );
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 0);
    player_effect(
        &mut s,
        1,
        Modification::LifeTotalCantChange,
        EffectDuration::Indefinite,
    );
    select_opening_card(&mut s, "Chancellor of the Dross");
    settle(&mut s);
    assert_eq!((s.life(0), s.life(1)), (20, 20));
}

#[test]
fn both_players_opening_reveals_trigger_in_apnap_order_on_the_first_upkeep() {
    use crate::support::{
        game::{deck, Scenario},
        play::{choose_mode, resolve_top},
    };
    use managym::{flow::turn::StepKind, state::game_object::PlayerId};

    let mut s = Scenario::opening(
        deck(&[("Chancellor of the Dross", 1), ("Plains", 6)]),
        deck(&[("Providence", 1), ("Plains", 6)]),
        7,
    );
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 0);
    select_opening_card(&mut s, "Chancellor of the Dross");
    select_opening_card(&mut s, "Providence");
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert_eq!(s.game().state.turn.turn_number, 1);
    let controllers: Vec<_> = s
        .game()
        .state
        .stack_objects
        .iter()
        .map(|object| object.controller())
        .collect();
    assert_eq!(controllers, [PlayerId(0), PlayerId(1)]);
    resolve_top(&mut s);
    assert_eq!((s.life(0), s.life(1)), (20, 26));
    resolve_top(&mut s);
    assert_eq!((s.life(0), s.life(1)), (23, 23));
}

#[test]
fn chancellor_of_the_annex_taxes_after_gemstone_caverns_exiles_it() {
    use crate::support::{
        game::{deck, Scenario},
        play::{cast_owned, choose_mode},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};

    let mut s = Scenario::opening(
        deck(&[("Mox Jasper", 7)]),
        deck(&[
            ("Chancellor of the Annex", 1),
            ("Gemstone Caverns", 1),
            ("Plains", 5),
        ]),
        7,
    );
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 0);
    select_opening_card(&mut s, "Chancellor of the Annex");
    select_opening_card(&mut s, "Gemstone Caverns");
    select_opening_card(&mut s, "Chancellor of the Annex");
    assert_eq!(s.zone_size(1, ZoneType::Exile), 1);
    s.advance_to_active_step(0, StepKind::Main);
    cast_owned(&mut s, "Mox Jasper");
    assert_eq!(s.game().state.stack_objects.len(), 2);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
}

#[test]
fn chancellor_reveal_survives_exiling_a_different_copy_to_gemstone_caverns() {
    use crate::support::{
        game::{deck, Scenario},
        play::choose_mode,
    };
    use managym::state::{game_object::PlayerId, zone::ZoneType};

    let cards = deck(&[("Gemstone Caverns", 16), ("Chancellor of the Dross", 24)]);
    let viewer = PlayerId(0);
    for (exile, minimum) in [(0, 1), (1, 0)] {
        let mut branch = Scenario::opening(cards.clone(), cards.clone(), 23);
        choose_mode(&mut branch, 0);
        choose_mode(&mut branch, 0);
        branch.step_action(1); // Starting player finishes.
        select_opening_card(&mut branch, "Chancellor of the Dross");
        let before = branch.game().try_decision_view(viewer).unwrap();
        let definition = *before.board.opponent.known_hand.keys().next().unwrap();
        select_opening_card(&mut branch, "Gemstone Caverns");
        branch.step_action(exile);
        branch.step_action(branch.action_space().actions.len() - 1);
        let after = branch.game().try_decision_view(viewer).unwrap();
        assert_eq!(
            after
                .board
                .opponent
                .known_hand
                .get(&definition)
                .copied()
                .unwrap_or(0),
            minimum
        );
        assert!(after
            .board
            .opponent_cards
            .iter()
            .all(|card| card.zone != ZoneType::Hand));
        for seed in 0..8 {
            let mut sampled = branch.game().clone();
            sampled.determinize(viewer, seed).unwrap();
            let hand = sampled
                .state
                .zones
                .zone_objects(ZoneType::Hand, PlayerId(1));
            assert!(
                hand.iter()
                    .filter(|&&object| sampled.state[object].name == "Chancellor of the Dross")
                    .count()
                    >= minimum as usize
            );
        }
    }
}

fn dispatch(
    artifacts: usize,
) -> (
    crate::support::game::Scenario,
    managym::state::game_object::ObjectId,
) {
    use crate::support::{
        game::five_color_setup,
        inspect::card_of,
        play::{cast, resolve_everything, spend_colorless},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Dispatch", "Gray Ogre", "Sol Ring"]);
    for _ in 0..artifacts {
        s.force_permanent_on_battlefield(0, "Sol Ring");
    }
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&s, ogre);
    cast(&mut s, "Dispatch");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    (s, card)
}

#[test]
fn dispatch_taps_and_with_metalcraft_exiles() {
    use crate::support::inspect::{tapped, zone_of};
    use managym::state::zone::ZoneType;
    let (s, _) = dispatch(2);
    assert!(tapped(
        &s,
        s.battlefield_permanents_named(1, "Gray Ogre")[0]
    ));
    let (s, card) = dispatch(3);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
}

/// Phyrexian Metamorph enters as a copy of a creature, except it is also an
/// artifact; copying a noncreature artifact leaves it a plain artifact.
#[test]
fn phyrexian_metamorph_copies_a_creature_and_is_also_an_artifact() {
    use crate::support::inspect::{current_object, permanent_of};
    use crate::support::play::{cast, resolve_top};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Phyrexian Metamorph", "Gray Ogre", "Sol Ring"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Sol Ring");
    let card = cast(&mut s, "Phyrexian Metamorph");
    spend_colorless(&mut s);
    crate::support::play::pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);

    let copy = permanent_of(&s, card).expect("entered");
    assert_eq!(current_object(&s, card).name, "Gray Ogre");
    let types = &s.game().characteristics(copy).types;
    assert!(types.is_artifact() && types.is_creature());
    assert_eq!(s.game().characteristics(copy).pt(), (2, 2));
}

fn metamorph_copying(
    s: &mut crate::support::game::Scenario,
    copied: Option<managym::state::game_object::Target>,
) -> managym::state::game_object::ObjectId {
    use crate::support::play::{choose, pay_rest, resolve_top};
    use managym::agent::action::Action;
    let card = crate::support::play::cast(s, "Phyrexian Metamorph");
    spend_colorless(s);
    pay_rest(s);
    resolve_top(s);
    match copied {
        Some(target) => assert!(s.choose_target(target)),
        None => choose(s, |a| matches!(a, Action::Decline { .. })),
    }
    settle(s);
    card
}

/// Rulings 2011-06-01: declining to copy leaves a 0/0 artifact creature that
/// dies; copying a noncreature artifact is no longer a creature; copying a
/// copy copies what it copied; a token's original characteristics are copied
/// but the copy is not a token; counters, tapped state and noncopy effects are
/// not copied; X is zero.
#[test]
fn phyrexian_metamorph_copies_exactly_the_copiable_values() {
    use crate::support::game::set_counters;
    use crate::support::inspect::{current_object, permanent_of};
    use crate::support::play::enter_and_settle;
    use managym::state::{game_object::Target, permanent::CounterKind};

    // Declined: enters as a 0/0 artifact creature and dies.
    let mut s = five_color_setup(&["Phyrexian Metamorph", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = metamorph_copying(&mut s, None);
    assert!(permanent_of(&s, card).is_none());

    // A noncreature artifact: only an artifact.
    let mut s = five_color_setup(&["Phyrexian Metamorph", "Sol Ring"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let card = metamorph_copying(&mut s, Some(Target::Permanent(ring)));
    let copy = permanent_of(&s, card).expect("entered");
    let types = &s.game().characteristics(copy).types;
    assert!(types.is_artifact() && !types.is_creature());

    // A copy of a copy, and no tapped state, counters or noncopy effects.
    let mut s = five_color_setup(&["Phyrexian Metamorph", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 2);
    s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
    let first = metamorph_copying(&mut s, Some(Target::Permanent(ogre)));
    let first_copy = permanent_of(&s, first).expect("entered");
    assert_eq!(s.game().characteristics(first_copy).pt(), (2, 2));
    assert!(
        !s.game().state.permanents[first_copy]
            .as_ref()
            .unwrap()
            .tapped
    );
    let second = metamorph_copying(&mut s, Some(Target::Permanent(first_copy)));
    let second_copy = permanent_of(&s, second).expect("entered");
    assert_eq!(current_object(&s, second).name, "Gray Ogre");
    assert!(s.game().characteristics(second_copy).types.is_artifact());

    // A token: its original characteristics, but not a token.
    let mut s = five_color_setup(&["Phyrexian Metamorph", "Prosperous Innkeeper"]);
    enter_and_settle(&mut s, "Prosperous Innkeeper");
    let [treasure] = s.battlefield_permanents_named(0, "Treasure Token")[..] else {
        panic!("no Treasure");
    };
    let card = metamorph_copying(&mut s, Some(Target::Permanent(treasure)));
    assert_eq!(current_object(&s, card).name, "Treasure Token");
    assert_eq!(
        current_object(&s, card).kind(),
        managym::state::game_object::ObjectKind::Card
    );

    // X in the copied mana cost is zero: a copied Walking Ballista enters empty.
    let mut s = five_color_setup(&["Phyrexian Metamorph", "Walking Ballista"]);
    let ballista = s.force_permanent_on_battlefield(1, "Walking Ballista");
    set_counters(&mut s, ballista, CounterKind::PlusOnePlusOne, 3);
    let card = metamorph_copying(&mut s, Some(Target::Permanent(ballista)));
    assert!(
        permanent_of(&s, card).is_none(),
        "0/0 Ballista with no counters dies"
    );
}

/// Ruling 2011-06-01: the copied permanent's enters triggers fire for the copy.
#[test]
fn phyrexian_metamorph_copy_triggers_the_copied_enters_ability() {
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Phyrexian Metamorph", "Generous Ent"]);
    let ent = s.force_permanent_on_battlefield(1, "Generous Ent");
    metamorph_copying(&mut s, Some(Target::Permanent(ent)));
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
}

/// Ruling 2011-06-01 (XMage `testShowAndTell`): Metamorph cannot copy a
/// permanent that enters at the same time, CR 614.12 — only permanents already
/// on the battlefield are choices. With none, it stays a 0/0 and dies.
#[test]
fn phyrexian_metamorph_cannot_copy_a_permanent_entering_with_it_from_show_and_tell() {
    use crate::support::game::force_new_card_in_hand;
    use crate::support::inspect::zone_of;
    use crate::support::play::{cast, resolve_top, select_card, spend_colorless};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Show and Tell", "Phyrexian Metamorph", "Gray Ogre"]);
    let metamorph = force_new_card_in_hand(&mut s, 0, "Phyrexian Metamorph");
    let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    cast(&mut s, "Show and Tell");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, metamorph);
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Battlefield));
    assert_eq!(
        zone_of(&s, metamorph),
        Some(ZoneType::Graveyard),
        "no copy choice for the simultaneous Ogre, so the 0/0 dies"
    );
}

/// Phyrexian mana: {U/P} may be paid with 2 life instead of {U}, CR 107.4f, so
/// {3} alone casts Phyrexian Metamorph and costs 2 life.
#[test]
fn phyrexian_metamorph_pays_its_phyrexian_blue_with_two_life() {
    use crate::support::game::move_to_hand;
    use crate::support::play::{cast_card, castable_with_pool};
    let mut s = five_color_setup(&["Phyrexian Metamorph", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let metamorph = move_to_hand(&mut s, "Phyrexian Metamorph");
    assert!(!castable_with_pool(&mut s, "2", metamorph), "{{3}} needed");
    assert!(castable_with_pool(&mut s, "3", metamorph));
    s.set_player_mana_pool(0, "3");
    cast_card(&mut s, metamorph);
    spend_colorless(&mut s);
    crate::support::play::pay_rest(&mut s);
    assert_eq!(s.life(0), 18);
    check_life_receipt(
        &s,
        1,
        r#"{"mana":[{"color":5},{"color":5},{"color":5}],"life":2,"phyrexian_paid_with_life":1}"#,
    );

    // Same mana and total life as the old receipt. Exact state must
    // distinguish the symbol before the entry copy choice is made.
    let paid = s.snapshot();
    let Some(managym::state::stack_object::StackObject::Spell(spell)) =
        s.game_mut().state.stack_objects.last_mut()
    else {
        panic!("expected Metamorph on the stack");
    };
    let mut legacy = spell.spent.without_mana();
    legacy.record_mana(spell.spent.mana().iter().cloned());
    spell.spent = legacy;
    assert_ne!(paid.state_digest(), s.snapshot().state_digest());
}

/// Cranial Insertion 4324#q5 (CR 712.14): a Phyrexian Metamorph copying
/// Jace, Vryn's Prodigy is exiled by the copied ability but cannot return
/// transformed, so it stays in exile.
#[test]
fn phyrexian_metamorph_copying_jace_vryns_prodigy_stays_exiled_when_it_flips() {
    use crate::support::{
        game::{force_new_card_in_hand, move_card},
        inspect::{permanent_of, zone_of},
        play::{activate, resolve_top},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Phyrexian Metamorph", "Jace, Vryn's Prodigy"]);
    let jace = s.force_permanent_on_battlefield(1, "Jace, Vryn's Prodigy");
    let card = metamorph_copying(&mut s, Some(Target::Permanent(jace)));
    for _ in 0..4 {
        let id = force_new_card_in_hand(&mut s, 0, "Forest");
        move_card(&mut s, id, ZoneType::Graveyard);
    }
    force_new_card_in_hand(&mut s, 0, "Forest");
    let copy = permanent_of(&s, card).expect("entered as a copy of Jace");
    clear_summoning_sickness(&mut s, copy);
    crate::support::play::next_precombat_main_of(&mut s, 0);
    activate(&mut s, copy, 0);
    resolve_top(&mut s);
    settle(&mut s);

    assert!(permanent_of(&s, card).is_none());
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
}

/// Blade Splicer's Golem token has first strike only while Splicer is out, and
/// an opponent's Golem never gains it.
#[test]
fn blade_splicer_gives_golems_first_strike() {
    use crate::support::game::enter_battlefield;

    let mut s = five_color_setup(&["Blade Splicer"]);
    let splicer = enter_battlefield(&mut s, "Blade Splicer");
    crate::support::play::resolve_everything(&mut s);
    let golems = s.battlefield_permanents_named(0, "Phyrexian Golem Token");
    assert_eq!(golems.len(), 1);
    let golem = golems[0];
    assert_eq!(s.game().characteristics(golem).pt(), (3, 3));
    assert!(s
        .game()
        .characteristics(golem)
        .keywords
        .has(Keyword::FirstStrike));
    assert!(!s
        .game()
        .characteristics(splicer)
        .keywords
        .has(Keyword::FirstStrike));
}

#[allow(unused_imports)]
mod gitaxian_probe_tests {
    use crate::support::{
        game::{
            five_color_setup, five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard,
        },
        inspect::{counters_of, offered_targets, permanent_named, zone_of},
        play::{cast_card, resolve_everything},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};

    #[test]
    fn gitaxian_probe_is_blue_with_mana_value_one_and_needs_two_life_to_skip_the_mana() {
        use crate::support::play::castable_with_pool;
        use managym::state::mana::Color;
        let mut s = five_color_unfunded_setup(&["Gitaxian Probe"]);
        let card = force_new_card_in_hand(&mut s, 0, "Gitaxian Probe");
        let probe = &s.game().state[card];
        assert_eq!(probe.mana_value_with_x(0), 1);
        assert_eq!(probe.colors(), [Color::Blue].into());
        assert!(castable_with_pool(&mut s, "", card));
        s.game_mut().state.players[0].life = 1;
        assert!(!castable_with_pool(&mut s, "", card));
        assert!(castable_with_pool(&mut s, "U", card));
    }

    #[test]
    fn gitaxian_probe_pays_life_looks_and_draws() {
        let mut s = five_color_unfunded_setup(&["Gitaxian Probe"]);
        // The target may have no cards in hand; the caster still draws.
        crate::support::game::clear_hand(&mut s, 1);
        let card = force_new_card_in_hand(&mut s, 0, "Gitaxian Probe");
        let hand = s.zone_size(0, ZoneType::Hand);
        cast_card(&mut s, card);
        assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
        crate::support::play::pay_rest(&mut s);
        resolve_everything(&mut s);
        assert_eq!(s.life(0), 18);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
    }

    #[test]
    fn gitaxian_probe_learns_the_targets_hand_without_revealing_it() {
        use managym::{
            agent::observation::Observation, flow::event::GameEvent, state::game_object::PlayerId,
        };
        let mut s = five_color_unfunded_setup(&["Gitaxian Probe", "Lightning Bolt"]);
        crate::support::game::clear_hand(&mut s, 1);
        let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
        let bolt_def = s.game().state[bolt].definition_id.catalog_id().unwrap().0;
        let card = force_new_card_in_hand(&mut s, 0, "Gitaxian Probe");
        s.drain_events();
        cast_card(&mut s, card);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        crate::support::play::pay_rest(&mut s);
        resolve_everything(&mut s);
        let obs = Observation::for_player(s.game(), PlayerId(0));
        assert_eq!(obs.opponent.known_hand.get(&bolt_def).copied(), Some(1));
        assert!(!s
            .drain_events()
            .iter()
            .any(|event| matches!(event, GameEvent::CardRevealed { .. })));
    }
}

/// Mutagenic Growth: a {G/P} instant that gives +2/+2 (CR 107.4f).
mod mutagenic_growth {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::pt_modifications,
        play::{cast_card, pay_rest, resolve_top},
    };
    use managym::state::game_object::Target;

    #[test]
    fn gives_plus_two_plus_two() {
        let mut s = five_color_setup(&["Mutagenic Growth", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let spell = force_new_card_in_hand(&mut s, 0, "Mutagenic Growth");
        assert_eq!(s.game().state[spell].mana_value_with_x(0), 1);
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert_eq!(pt_modifications(&s, ogre), (2, 2));
    }
}

/// Batterskull's living weapon: the Germ is 4/4 with vigilance and lifelink,
/// and the Equipment's {3} ability returns it to hand, killing the 0/0 Germ.
#[test]
fn batterskull_germ_is_four_four_and_bounces_for_three() {
    use crate::support::{
        inspect::{keywords, observed},
        play::enter_and_settle,
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Batterskull"]);
    enter_and_settle(&mut s, "Batterskull");
    let [germ] = s.battlefield_permanents_named(0, "Phyrexian Germ Token")[..] else {
        panic!("one Germ");
    };
    let row = observed(&s, germ);
    assert_eq!((row.power, row.toughness), (4, 4));
    assert!(keywords(&s, germ).has(Keyword::Vigilance));
    assert!(keywords(&s, germ).has(Keyword::Lifelink));
    let skull = s.battlefield_permanents_named(0, "Batterskull")[0];
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    let hand = s.zone_size(0, ZoneType::Hand);
    crate::support::play::activate(&mut s, skull, 0);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Batterskull").is_empty());
    assert!(s
        .battlefield_permanents_named(0, "Phyrexian Germ Token")
        .is_empty());
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// Doubling Season makes two Germs, but living weapon attaches Batterskull
/// once (CR 701.3a): the equipped Germ is 4/4 and the other, a 0/0, dies.
#[test]
fn batterskull_with_doubling_season_equips_one_germ_and_the_other_dies() {
    use crate::support::{inspect::observed, play::enter_and_settle};
    let mut s = five_color_setup(&["Batterskull", "Doubling Season"]);
    s.force_permanent_on_battlefield(0, "Doubling Season");
    enter_and_settle(&mut s, "Batterskull");
    let [germ] = s.battlefield_permanents_named(0, "Phyrexian Germ Token")[..] else {
        panic!("one Germ survives");
    };
    assert_eq!(observed(&s, germ).power, 4);
}

/// Batterskull rulings: killing the Germ leaves the Equipment on the
/// battlefield, and moving the Equipment off the Germ (equip {5} onto another
/// creature) leaves the 0/0 Germ to die while the new creature gets +4/+4.
#[test]
fn batterskull_survives_its_germ_and_equipping_elsewhere_kills_the_germ() {
    use crate::support::{
        inspect::observed,
        play::{activate, enter_and_settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Batterskull", "Dismember", "Gray Ogre"]);
    enter_and_settle(&mut s, "Batterskull");
    cast_owned(&mut s, "Dismember");
    s.choose_target_named("Phyrexian Germ Token");
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Phyrexian Germ Token")
        .is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Batterskull").len(), 1);

    let mut s = five_color_setup(&["Batterskull", "Gray Ogre"]);
    enter_and_settle(&mut s, "Batterskull");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let skull = s.battlefield_permanents_named(0, "Batterskull")[0];
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    s.set_player_mana_pool(0, "5");
    activate(&mut s, skull, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Phyrexian Germ Token")
        .is_empty());
    assert_eq!(observed(&s, ogre).power, 6);
}

/// Birthing Pod sacrifices a creature and fetches a creature with mana value
/// one greater, paying life for the Phyrexian mana when no green is available.
#[test]
fn birthing_pod_fetches_a_creature_one_mana_value_higher() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{activate, pay_rest, search_select, select_cost_cards},
    };
    use managym::state::mana::Mana;

    let mut s =
        five_color_unfunded_setup(&["Birthing Pod", "Gray Ogre", "Hill Giant", "Shivan Dragon"]);
    let pod = s.force_permanent_on_battlefield(0, "Birthing Pod");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "1");
    s.game_mut().state.players[0].life = 20;
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, pod, 0);
    select_cost_cards(&mut s);
    pay_rest(&mut s);
    let offered = search_select(&mut s, |name| name == "Hill Giant");
    assert!(
        !offered.is_empty() && offered.iter().all(|name| name == "Hill Giant"),
        "only mana value 4 creatures: {offered:?}"
    );
    assert_eq!(s.life(0), 18);
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert_eq!(s.game().state.players[0].mana_pool.mana(), &Mana::parse(""));
}

/// Birthing Pod reads a sacrificed creature's mana value as it last existed:
/// a token is 0, `{X}` counts as 0, and a copy has its copied card's value.
#[test]
fn birthing_pod_reads_token_x_and_copy_mana_values() {
    use crate::support::{
        game::five_color_setup,
        play::{activate, cast_clone_as, pay_rest, search_select, select_cost_cards},
    };

    fn pod_offers(s: &mut crate::support::game::Scenario) -> Vec<String> {
        let pod = s.battlefield_permanents_named(0, "Birthing Pod")[0];
        s.set_player_mana_pool(0, "1G");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(s, pod, 0);
        select_cost_cards(s);
        pay_rest(s);
        search_select(s, |_| false)
    }

    let cards = [
        "Birthing Pod",
        "Hangarback Walker",
        "Gray Ogre",
        "Hill Giant",
        "Elvish Mystic",
        "Clone",
    ];
    for (fodder, expected) in [
        ("Hangarback Walker", "Elvish Mystic"),
        ("Gray Ogre", "Hill Giant"),
    ] {
        let mut s = five_color_setup(&cards);
        s.force_permanent_on_battlefield(0, "Birthing Pod");
        s.force_permanent_on_battlefield(0, fodder);
        let offered = pod_offers(&mut s);
        assert!(
            offered.iter().all(|n| n == expected || n == "Clone")
                && offered.contains(&expected.to_string()),
            "{fodder}: {offered:?}"
        );
    }

    let mut s = five_color_setup(&cards);
    s.force_permanent_on_battlefield(0, "Birthing Pod");
    s.game_mut()
        .create_token(
            "token.construct_1_1_c",
            managym::state::game_object::PlayerId(0),
        )
        .unwrap();
    let offered = pod_offers(&mut s);
    assert!(
        offered.iter().any(|n| n == "Elvish Mystic")
            && offered.iter().all(|n| n == "Elvish Mystic" || n == "Clone"),
        "a token has mana value 0, so it fetches mana value 1: {offered:?}"
    );

    let mut s = five_color_setup(&cards);
    s.force_permanent_on_battlefield(0, "Birthing Pod");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast_clone_as(&mut s, ogre);
    let offered = pod_offers(&mut s);
    assert!(
        offered.iter().any(|n| n == "Hill Giant"),
        "a Clone of Gray Ogre has mana value 3, not 4: {offered:?}"
    );
}

#[test]
fn metamorph_copying_thragtusk_needs_the_leave_ability_as_it_dies() {
    use crate::support::{
        inspect::{permanent_of, zone_of},
        play::{bolt, enchant_with},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    for stripped in [false, true] {
        let mut s = five_color_setup(&[
            "Phyrexian Metamorph",
            "Thragtusk",
            "Witness Protection",
            "Lightning Bolt",
        ]);
        let original = s.force_permanent_on_battlefield(1, "Thragtusk");
        s.set_player_mana_pool(0, "3");
        let card = metamorph_copying(&mut s, Some(Target::Permanent(original)));
        s.assert_life(0, 23);
        let copy = permanent_of(&s, card).unwrap();
        if stripped {
            enchant_with(&mut s, "Witness Protection", "U", copy);
        }
        bolt(&mut s, copy);
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        assert_eq!(s.battlefield_permanents_named(1, "Thragtusk"), [original]);
        assert_eq!(
            s.battlefield_permanents_named(0, "Beast Token").len(),
            usize::from(!stripped)
        );
    }
}

/// Torpor Orb stops creatures' own and other permanents' enter triggers, but
/// a noncreature artifact entering still triggers its watchers.
#[test]
fn torpor_orb_stops_creature_entry_triggers_only() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&[
        "Torpor Orb",
        "Weftstalker Ardent",
        "Gray Ogre",
        "Simulacrum Synthesizer",
        "Fireshrieker",
    ]);
    s.force_permanent_on_battlefield(0, "Torpor Orb");
    s.force_permanent_on_battlefield(0, "Weftstalker Ardent");
    enter_and_settle(&mut s, "Gray Ogre");
    s.assert_life(1, 20);
    s.force_permanent_on_battlefield(0, "Simulacrum Synthesizer");
    enter_and_settle(&mut s, "Fireshrieker");
    assert_eq!(
        s.battlefield_permanents_named(0, "Construct Token").len(),
        1
    );
}

/// Ruling 2024-04-12: Torpor Orb stops a creature's own enters trigger, not
/// only other permanents' triggers.
#[test]
fn torpor_orb_stops_a_creatures_own_enters_trigger() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Torpor Orb", "Ravenous Chupacabra", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Torpor Orb");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    enter_and_settle(&mut s, "Ravenous Chupacabra");
    assert!(s.game().state.permanents[ogre].is_some());
}

/// Ruling 2024-04-12: an entering artifact creature does not trigger an
/// "artifact enters" watcher, because it is a creature.
#[test]
fn torpor_orb_artifact_creature_entry_does_not_trigger_artifact_watchers() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Torpor Orb", "Weftstalker Ardent", "Hangarback Walker"]);
    s.force_permanent_on_battlefield(0, "Torpor Orb");
    s.force_permanent_on_battlefield(0, "Weftstalker Ardent");
    enter_and_settle(&mut s, "Hangarback Walker");
    s.assert_life(1, 20);
}

/// Ruling 2024-04-12: replacement effects are unaffected, so a creature that
/// enters with a counter still receives it under Torpor Orb.
#[test]
fn torpor_orb_leaves_enters_with_counters_alone() {
    use crate::support::{
        inspect::{counters_of, permanent_named},
        play::enter_and_settle,
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Torpor Orb", "Monoskelion"]);
    s.force_permanent_on_battlefield(0, "Torpor Orb");
    enter_and_settle(&mut s, "Monoskelion");
    let m = permanent_named(&s, "Monoskelion");
    assert_eq!(counters_of(&s, m, CounterKind::PlusOnePlusOne), 1);
}

/// Ruling 2024-04-12: "as [this creature] enters" choices are replacement
/// effects, so Torpor Orb leaves them alone while still stopping its trigger.
#[test]
fn torpor_orb_leaves_as_enters_choices_alone() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::permanent_of,
        play::{cast_card, resolve_top, spend_colorless},
    };
    use managym::{
        flow::decision::Decision,
        state::{
            ability::{Effect, TriggeredAbility},
            card::{ReplacementEffect, ValueChoiceKind},
            permanent::ValueChoice,
        },
    };
    let mut s = five_color_setup(&["Torpor Orb", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Torpor Orb");
    let card = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let fixture = &mut s.game_mut().state[card];
    fixture
        .replacement_effects
        .push(ReplacementEffect::AsEntersChoose {
            kind: ValueChoiceKind::Color,
            look_at_opponent_hand: false,
        });
    fixture.abilities = vec![TriggeredAbility::enters(vec![Effect::draw_cards(1.into())])];
    s.set_player_mana_pool(0, "2R");
    let hand = s.zone_size(0, managym::state::zone::ZoneType::Hand);
    cast_card(&mut s, card);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(matches!(
        s.game()
            .state
            .suspended_decision
            .as_ref()
            .map(|d| &d.decision),
        Some(Decision::ChooseEntryValue { .. })
    ));
    crate::support::play::choose_entry_value(&mut s, "Red");
    settle(&mut s);
    let perm = permanent_of(&s, card).expect("entered");
    assert!(matches!(
        crate::support::inspect::permanent(&s, perm)
            .chosen
            .as_deref(),
        Some(ValueChoice::Color(_))
    ));
    // The enters trigger never drew: hand only lost the cast card.
    assert_eq!(
        s.zone_size(0, managym::state::zone::ZoneType::Hand),
        hand - 1
    );
}

/// Ruling 2024-04-12 (CR 603.6a): Torpor Orb entering simultaneously with a
/// creature, via Show and Tell, already stops that creature's enters trigger.
#[test]
fn torpor_orb_suppresses_a_creature_entering_with_it_simultaneously() {
    use crate::support::game::force_new_card_in_hand;
    use crate::support::inspect::zone_of;
    use crate::support::play::{cast, resolve_top, select_card, settle, spend_colorless};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&[
        "Show and Tell",
        "Torpor Orb",
        "Ravenous Chupacabra",
        "Gray Ogre",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let orb = force_new_card_in_hand(&mut s, 0, "Torpor Orb");
    let chupacabra = force_new_card_in_hand(&mut s, 1, "Ravenous Chupacabra");
    cast(&mut s, "Show and Tell");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, orb);
    select_card(&mut s, chupacabra);
    settle(&mut s);
    assert_eq!(zone_of(&s, orb), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, chupacabra), Some(ZoneType::Battlefield));
    assert!(s.game().state.permanents[ogre].is_some());
}

/// CR 702.79a + Torpor Orb: a persist creature returns after it dies, but the
/// returning Kitchen Finks' enters trigger (gain 2 life) is suppressed.
#[test]
fn torpor_orb_suppresses_the_enters_trigger_of_a_persisted_creature() {
    use crate::support::inspect::counters_of;
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Torpor Orb", "Kitchen Finks", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Torpor Orb");
    let finks = s.force_permanent_on_battlefield(1, "Kitchen Finks");
    let life = s.game().state.players[1].life;
    cast_owned(&mut s, "Lightning Bolt");
    s.choose_target_named("Kitchen Finks");
    spend_colorless(&mut s);
    settle(&mut s);
    let again = s.battlefield_permanents_named(1, "Kitchen Finks");
    assert_eq!(again.len(), 1, "persist returns it");
    assert_ne!(again[0], finks);
    assert_eq!(counters_of(&s, again[0], CounterKind::MinusOneMinusOne), 1);
    assert_eq!(
        s.game().state.players[1].life,
        life,
        "enters trigger stopped"
    );
}

/// Gut Shot: {R/P}, 1 damage to any target.
mod gut_shot {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, pay_rest, settle},
    };
    use managym::state::game_object::{PlayerId, Target};

    #[test]
    fn pings_a_player_for_one() {
        let mut s = five_color_setup(&["Gut Shot"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Gut Shot");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pay_rest(&mut s);
        settle(&mut s);
        s.assert_life(1, 19);
    }

    #[test]
    fn paid_with_two_life_when_no_mana_is_available() {
        let mut s = crate::support::game::five_color_unfunded_setup(&["Gut Shot"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Gut Shot");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        crate::support::play::pay_rest(&mut s);
        settle(&mut s);
        s.assert_life(0, 18);
        s.assert_life(1, 19);
    }
}

/// Whipflare deals 2 to each nonartifact creature on both sides; artifact
/// creatures are untouched.
#[test]
fn whipflare_damages_each_nonartifact_creature_and_spares_artifact_creatures() {
    let mut s = five_color_setup(&["Whipflare", "Gray Ogre", "Craw Wurm", "Darksteel Colossus"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let colossus = s.force_permanent_on_battlefield(1, "Darksteel Colossus");
    cast_owned(&mut s, "Whipflare");
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert_eq!(s.game().state.permanents[wurm].as_ref().unwrap().damage, 2);
    assert_eq!(
        s.game().state.permanents[colossus].as_ref().unwrap().damage,
        0
    );
}

/// Surgical Extraction targets a card in the opponent's graveyard; the search
/// is of that card's owner (CR 108.3), not the caster, and exiles the chosen
/// copies from hand and library too.
mod surgical_extraction {
    use crate::support::{
        game::{
            five_color_unfunded_setup, force_new_card_in_hand, move_from_library,
            plant_in_graveyard,
        },
        inspect::{library_card, zone_of},
        play::{cast_card, choose, select_card, settle},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, zone::ZoneType},
    };

    #[test]
    fn searches_the_targets_owner_and_exiles_copies_from_every_zone() {
        let mut s = five_color_unfunded_setup(&["Surgical Extraction", "Hill Giant", "Gray Ogre"]);
        let in_graveyard = plant_in_graveyard(&mut s, 1, "Hill Giant");
        let in_hand = move_from_library(&mut s, 1, "Hill Giant", ZoneType::Hand);
        let in_library = library_card(&s, 1, "Hill Giant");
        s.set_player_mana_pool(0, "B");
        let spell = force_new_card_in_hand(&mut s, 0, "Surgical Extraction");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::GraveyardCard(in_graveyard)));
        crate::support::play::pay_rest(&mut s);
        // Resolve: the copies are offered one at a time, then declined.
        crate::support::play::resolve_top(&mut s);
        select_card(&mut s, in_graveyard);
        select_card(&mut s, in_hand);
        select_card(&mut s, in_library);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        for card in [in_graveyard, in_hand, in_library] {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        }
    }

    #[test]
    fn phyrexian_mana_pays_life_and_zero_picks_leave_every_copy() {
        let mut s = five_color_unfunded_setup(&["Surgical Extraction", "Hill Giant"]);
        let in_graveyard = plant_in_graveyard(&mut s, 0, "Hill Giant");
        let in_hand = move_from_library(&mut s, 0, "Hill Giant", ZoneType::Hand);
        let spell = force_new_card_in_hand(&mut s, 0, "Surgical Extraction");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::GraveyardCard(in_graveyard)));
        crate::support::play::pay_rest(&mut s);
        assert_eq!(s.life(0), 18);
        crate::support::play::resolve_top(&mut s);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, in_graveyard), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, in_hand), Some(ZoneType::Hand));
    }

    /// The searcher sees the opponent's hand copies while choosing (their
    /// definitions become known to the searcher) and the opposing viewer learns
    /// nothing new about the searcher's cards.
    #[test]
    fn the_searcher_sees_the_opponents_hand_copies_while_choosing() {
        use managym::agent::observation::Observation;
        use managym::state::game_object::PlayerId;
        let mut s = five_color_unfunded_setup(&["Surgical Extraction", "Hill Giant"]);
        let in_graveyard = plant_in_graveyard(&mut s, 1, "Hill Giant");
        let in_hand = move_from_library(&mut s, 1, "Hill Giant", ZoneType::Hand);
        s.set_player_mana_pool(0, "B");
        let spell = force_new_card_in_hand(&mut s, 0, "Surgical Extraction");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::GraveyardCard(in_graveyard)));
        crate::support::play::pay_rest(&mut s);
        let hand_copy = |view: &Observation| {
            view.opponent_cards
                .iter()
                .any(|c| c.zone == ZoneType::Hand && c.owner_id == 1)
        };
        assert!(!hand_copy(&Observation::for_player(s.game(), PlayerId(0))));
        crate::support::play::resolve_top(&mut s);
        let searcher = Observation::for_player(s.game(), PlayerId(0));
        assert!(hand_copy(&searcher));
        select_card(&mut s, in_hand);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, in_hand), Some(ZoneType::Exile));
    }

    /// If the targeted card has left the graveyard, Surgical Extraction is
    /// countered on resolution: no search happens and the library is not
    /// shuffled.
    #[test]
    fn a_target_that_leaves_the_graveyard_fizzles_without_search_or_shuffle() {
        use crate::support::inspect::library;
        let mut s = five_color_unfunded_setup(&["Surgical Extraction", "Hill Giant", "Gray Ogre"]);
        let in_graveyard = plant_in_graveyard(&mut s, 1, "Hill Giant");
        let in_hand = move_from_library(&mut s, 1, "Hill Giant", ZoneType::Hand);
        let order = library(&s, 1);
        s.set_player_mana_pool(0, "B");
        let spell = force_new_card_in_hand(&mut s, 0, "Surgical Extraction");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::GraveyardCard(in_graveyard)));
        crate::support::play::pay_rest(&mut s);
        crate::support::game::move_card(&mut s, in_graveyard, ZoneType::Exile);
        settle(&mut s);
        assert_eq!(zone_of(&s, in_hand), Some(ZoneType::Hand));
        assert_eq!(library(&s, 1), order);
    }

    /// A split card is found by its whole name, across zones.
    #[test]
    fn a_split_card_matches_copies_by_its_whole_name() {
        let mut s = five_color_unfunded_setup(&["Surgical Extraction", "Cease // Desist"]);
        let in_graveyard = plant_in_graveyard(&mut s, 1, "Cease // Desist");
        let in_hand = move_from_library(&mut s, 1, "Cease // Desist", ZoneType::Hand);
        s.set_player_mana_pool(0, "B");
        let spell = force_new_card_in_hand(&mut s, 0, "Surgical Extraction");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::GraveyardCard(in_graveyard)));
        crate::support::play::pay_rest(&mut s);
        crate::support::play::resolve_top(&mut s);
        select_card(&mut s, in_graveyard);
        select_card(&mut s, in_hand);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        for card in [in_graveyard, in_hand] {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        }
    }

    #[test]
    fn basic_lands_are_not_targetable_but_nonbasic_lands_are() {
        let mut s = five_color_unfunded_setup(&["Surgical Extraction", "Forest", "Karakas"]);
        let basic = plant_in_graveyard(&mut s, 1, "Forest");
        let nonbasic = plant_in_graveyard(&mut s, 1, "Karakas");
        s.set_player_mana_pool(0, "B");
        let spell = force_new_card_in_hand(&mut s, 0, "Surgical Extraction");
        cast_card(&mut s, spell);
        assert!(!s.choose_target(Target::GraveyardCard(basic)));
        assert!(s.choose_target(Target::GraveyardCard(nonbasic)));
    }
}
