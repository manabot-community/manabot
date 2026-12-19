//! Tests for Torment cards, in card order.

use crate::support::{
    game::{
        clear_summoning_sickness, five_color_unfunded_setup, force_new_card_in_hand,
        plant_in_graveyard, Scenario,
    },
    inspect::{
        can_activate, now, offer_labels, permanent_of, stack_spell_card, top_spell, zone_of,
    },
    play::{
        activate, cast, castable, choose, choose_mode, resolve_top, select_card, select_cost_cards,
        settle, spend_colorless,
    },
};
use managym::{
    agent::action::Action,
    state::{
        game_object::{ObjectId, PlayerId, Target},
        mana::Mana,
        zone::ZoneType,
    },
};

/// Ruling 2004-10-04: the two graveyard cards are exiled as a cost, before
/// the opponent can respond, and need two cards to be there at all.
#[test]
fn grim_lavamancer_exiles_cards_as_cost() {
    let mut s = five_color_unfunded_setup(&["Grim Lavamancer", "Gray Ogre"]);
    let lavamancer = s.force_permanent_on_battlefield(0, "Grim Lavamancer");
    clear_summoning_sickness(&mut s, lavamancer);
    s.set_player_mana_pool(0, "R");
    let first = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !can_activate(&s, lavamancer),
        "one graveyard card is not enough"
    );
    let second = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate(&s, lavamancer));
    activate(&mut s, lavamancer, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    select_cost_cards(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    assert_eq!(zone_of(&s, first), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, second), Some(ZoneType::Exile));
    s.assert_life(1, 20);
    resolve_top(&mut s);
    settle(&mut s);
    s.assert_life(1, 18);
}

#[test]
fn basking_rootwalla_waits_for_the_discard_effect_and_pumps_once_across_controllers() {
    let mut s =
        five_color_unfunded_setup(&["Basking Rootwalla", "Mind Roots", "Harmless Offering"]);
    let card = force_new_card_in_hand(&mut s, 0, "Basking Rootwalla");
    let land = force_new_card_in_hand(&mut s, 0, "Forest");
    assert!(!castable(&mut s, card));
    s.set_player_mana_pool(0, "1BG");
    let roots = cast(&mut s, "Mind Roots");
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    resolve_top(&mut s);
    select_card(&mut s, card);
    select_card(&mut s, land);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, roots), Some(ZoneType::Stack));
    assert_eq!(s.game().state.stack_objects.len(), 1);
    select_card(&mut s, land);
    assert!(permanent_of(&s, land).is_some());
    assert_eq!(zone_of(&s, roots), Some(ZoneType::Graveyard));
    assert_eq!(s.game().state.stack_objects.len(), 1);
    resolve_top(&mut s);
    select_card(&mut s, card);
    assert_eq!(stack_spell_card(&s, "Basking Rootwalla"), now(&s, card));
    settle(&mut s);
    let lizard = permanent_of(&s, card).unwrap();
    s.set_player_mana_pool(0, "1G");
    activate(&mut s, lizard, 0);
    settle(&mut s);
    let c = s.game().characteristics(lizard);
    assert_eq!((c.power, c.toughness), (3, 3));
    s.set_player_mana_pool(0, "2R");
    cast(&mut s, "Harmless Offering");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Permanent(lizard)));
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(1, "Basking Rootwalla"),
        [lizard]
    );
    s.set_player_mana_pool(1, "1G");
    s.pass_priority();
    assert!(!can_activate(&s, lizard));
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(1, "1G");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate(&s, lizard));
}

fn discard_temper(extra: &str, pool: &str) -> (Scenario, ObjectId) {
    let mut s =
        five_color_unfunded_setup(&["Fiery Temper", "Thrill of Possibility", "Stifle", extra]);
    s.force_permanent_on_battlefield(1, extra);
    let card = force_new_card_in_hand(&mut s, 0, "Fiery Temper");
    s.set_player_mana_pool(0, pool);
    cast(&mut s, "Thrill of Possibility");
    select_card(&mut s, card);
    spend_colorless(&mut s);
    if extra == "Dryad Militant" {
        let labels = offer_labels(&s);
        assert_eq!(labels.len(), 2);
        assert!(labels.iter().any(|l| l.starts_with("Dryad Militant")));
        let madness = labels
            .iter()
            .position(|l| l.contains("Exile with madness"))
            .expect("Madness replacement offer");
        s.step_action(madness);
    }
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile), "{extra}");
    assert_eq!(s.game().state.stack_objects.len(), 2);
    (s, card)
}

#[test]
fn fiery_temper_targets_above_thrill_and_pays_madness_plus_tax() {
    for (extra, pool, price) in [
        ("Gray Ogre", "1RR", "R"),
        ("Thalia, Guardian of Thraben", "3RR", "1R"),
    ] {
        let (mut s, card) = discard_temper(extra, pool);
        resolve_top(&mut s);
        assert!(offer_labels(&s).contains(&"Cast Fiery Temper with madness for {R}".into()));
        select_card(&mut s, card);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        let spell = top_spell(&s);
        assert_eq!(spell.object, now(&s, card));
        assert_eq!(spell.spent.amounts(), Mana::parse(price).mana);
        assert_eq!(s.game().state[spell.object].mana_value_with_x(spell.x), 3);
        resolve_top(&mut s);
        s.assert_life(1, 17);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        s.assert_zone_size(0, ZoneType::Hand, 0);
        settle(&mut s);
        s.assert_zone_size(0, ZoneType::Hand, 2);
    }
}

#[test]
fn fiery_temper_unpayable_prohibited_or_declined_falls_back_once() {
    for (extra, pool, decline, zone) in [
        ("Gray Ogre", "1R", false, ZoneType::Graveyard),
        ("Drannith Magistrate", "1RR", false, ZoneType::Graveyard),
        ("Gray Ogre", "1RR", true, ZoneType::Graveyard),
        ("Dryad Militant", "1RR", true, ZoneType::Exile),
    ] {
        let (mut s, card) = discard_temper(extra, pool);
        resolve_top(&mut s);
        if decline {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        assert_eq!(zone_of(&s, card), Some(zone));
        settle(&mut s);
        s.set_player_mana_pool(0, "1RR");
        assert!(!castable(&mut s, card));
    }
}

#[test]
fn fiery_temper_stifled_madness_leaves_no_permission() {
    let (mut s, card) = discard_temper("Island", "1RR");
    let ability = Target::StackAbility(s.game().state.stack_objects.last().unwrap().id());
    s.set_player_mana_pool(0, "U");
    cast(&mut s, "Stifle");
    assert!(s.choose_target(ability));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    s.set_player_mana_pool(0, "1RR");
    assert!(!castable(&mut s, card));
}

#[test]
fn fiery_temper_converter_finds_declined_discard_in_graveyard() {
    let mut s = five_color_unfunded_setup(&[
        "Currency Converter",
        "Fiery Temper",
        "Thrill of Possibility",
    ]);
    s.force_permanent_on_battlefield(0, "Currency Converter");
    let card = force_new_card_in_hand(&mut s, 0, "Fiery Temper");
    s.set_player_mana_pool(0, "1RR");
    cast(&mut s, "Thrill of Possibility");
    select_card(&mut s, card);
    spend_colorless(&mut s);
    let labels = offer_labels(&s);
    assert_eq!(labels.len(), 2);
    let converter = labels
        .iter()
        .position(|l| l.contains("Currency Converter"))
        .unwrap();
    s.step_action(converter);
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    resolve_top(&mut s);
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
}

#[test]
fn madness_does_not_apply_to_mill() {
    use crate::support::game::{five_color_setup, pin_library_top};
    let mut s = five_color_setup(&[
        "Brain Freeze",
        "Blazing Rootwalla",
        "Basking Rootwalla",
        "Fiery Temper",
    ]);
    let cards = pin_library_top(
        &mut s,
        0,
        &["Blazing Rootwalla", "Basking Rootwalla", "Fiery Temper"],
    );
    cast(&mut s, "Brain Freeze");
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    spend_colorless(&mut s);
    resolve_top(&mut s); // Storm makes zero copies.
    resolve_top(&mut s);
    assert!(s.game().state.stack_objects.is_empty());
    for card in cards {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }
}

/// CR 400.7k, 702.35c, 702.187b: declining Madness puts the card into its
/// owner's graveyard where Green Goblin's Mayhem still finds it as discarded
/// this turn, whereas casting it with Madness first (whether it resolves or is
/// countered) makes a separate object through the stack that Mayhem cannot cast.
#[test]
fn fiery_temper_green_goblin_mayhem_allows_declined_not_cast_or_countered() {
    use crate::support::play::cast_card;
    use managym::{
        agent::observation::Observation, flow::zones::TransformCause,
        state::permission::PlayKeyword,
    };

    let setup = |pool: &str| {
        let mut s = five_color_unfunded_setup(&[
            "Norman Osborn",
            "Fiery Temper",
            "Thrill of Possibility",
            "Counterspell",
        ]);
        let norman = s.force_permanent_on_battlefield(0, "Norman Osborn");
        s.game_mut()
            .transform_permanent(norman, TransformCause::Instruction);
        s.game_mut().scenario_refresh_priority().unwrap();
        let card = force_new_card_in_hand(&mut s, 0, "Fiery Temper");
        s.set_player_mana_pool(0, pool);
        cast(&mut s, "Thrill of Possibility");
        select_card(&mut s, card);
        spend_colorless(&mut s);
        (s, card)
    };
    let observed_discarded = |s: &Scenario| {
        Observation::for_player(s.game(), PlayerId(0))
            .agent_cards
            .iter()
            .find(|c| c.zone == ZoneType::Graveyard && c.characteristics.name == "Fiery Temper")
            .expect("Fiery Temper in graveyard")
            .discarded_this_turn
    };

    // 1. Declined Madness -> graveyard fallback counts as discarded this turn.
    let (mut s, card) = setup("1RRR");
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    settle(&mut s);
    assert!(observed_discarded(&s));
    assert!(castable(&mut s, card));
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let spell = top_spell(&s);
    assert!(spell.spent.was_cast_with(PlayKeyword::Mayhem));
    assert_eq!(spell.spent.amounts(), Mana::parse("RR").mana);
    settle(&mut s);
    s.assert_life(1, 17);
    s.set_player_mana_pool(0, "RR");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!observed_discarded(&s));
    assert!(!castable(&mut s, card));

    // 2. Cast with Madness, then resolved -> separate object from the stack.
    let (mut s, card) = setup("1RR");
    resolve_top(&mut s);
    select_card(&mut s, card);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, 17);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    s.set_player_mana_pool(0, "RR");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!observed_discarded(&s));
    assert!(!castable(&mut s, card));

    // 3. Cast with Madness, then countered -> separate object from the stack.
    let (mut s, card) = setup("1RRUU");
    resolve_top(&mut s);
    select_card(&mut s, card);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let temper_spell = Target::StackSpell(now(&s, card));
    cast(&mut s, "Counterspell");
    assert!(s.choose_target(temper_spell));
    settle(&mut s);
    s.assert_life(1, 20);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    s.set_player_mana_pool(0, "RR");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!observed_discarded(&s));
    assert!(!castable(&mut s, card));
}

/// Threshold is read as Cabal Ritual resolves, while it is still on the
/// stack, so the spell never counts itself; exiling a card in response can
/// turn the bigger mana back into the smaller (CR 608.2c, CR 702.29a).
#[test]
fn cabal_ritual_adds_five_only_with_seven_other_cards_in_the_graveyard_at_resolution() {
    use crate::support::{
        game::{five_color_setup, move_card, plant_in_graveyard},
        play::{cast, settle},
    };
    for (cards, exile_in_response, expected) in [
        (0, false, "BBB"),
        (6, false, "BBB"),
        (7, false, "BBBBB"),
        (9, false, "BBBBB"),
        (7, true, "BBB"),
    ] {
        let mut s = five_color_setup(&["Cabal Ritual", "Gray Ogre", "Hill Giant", "Craw Wurm"]);
        let fodder = ["Gray Ogre", "Hill Giant", "Craw Wurm"];
        let planted: Vec<ObjectId> = (0..cards)
            .map(|i| plant_in_graveyard(&mut s, 0, fodder[i % 3]))
            .collect();
        s.set_player_mana_pool(0, "1B");
        cast(&mut s, "Cabal Ritual");
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
        if exile_in_response {
            move_card(&mut s, planted[0], ZoneType::Exile);
        }
        settle(&mut s);
        assert_eq!(
            s.game().state.players[0].mana_pool.mana(),
            &Mana::parse(expected),
            "{cards} graveyard cards, exiled in response: {exile_in_response}"
        );
    }
}
