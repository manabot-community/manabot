//! Tests for cards filed in `src/c15.rs`, in card order.

use crate::support::{
    game::{five_color_setup, pin_top, until_end_of_turn, Scenario},
    inspect::tapped,
    play::{cast, choose_mode, settle},
};
use managym::{
    agent::{
        action::{Action, ActionSpaceKind},
        observation::Observation,
    },
    state::{
        effect::Modification,
        game_object::{ObjectId, PlayerId, Target},
        zone::ZoneType,
    },
};

/// Dread Summons has each player mill X cards as one move, and its caster
/// creates a tapped Zombie for each creature card among them, whoever's
/// graveyard it went to.
#[test]
fn dread_summons_makes_a_zombie_for_each_creature_card_milled() {
    let mut s = five_color_setup(&["Dread Summons", "Gray Ogre"]);
    pin_top(&mut s, &["Gray Ogre", "Plains", "Gray Ogre"]);
    let opponent_creatures = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Library, PlayerId(1))
        .iter()
        .rev()
        .take(3)
        .filter(|object| s.game().state[**object].name == "Gray Ogre")
        .count();
    cast(&mut s, "Dread Summons");
    choose_mode(&mut s, 3);
    settle(&mut s);
    for player in [0, 1] {
        assert_eq!(
            s.game()
                .state
                .zones
                .size(ZoneType::Graveyard, PlayerId(player)),
            3 + usize::from(player == 0),
            "player {player} milled three; the spell is in its owner's graveyard"
        );
    }
    let zombies = s.battlefield_permanents_named(0, "Zombie Token");
    assert_eq!(zombies.len(), 2 + opponent_creatures);
    assert!(zombies.iter().all(|zombie| tapped(&s, *zombie)));
    assert!(s.battlefield_permanents_named(1, "Zombie Token").is_empty());
}

#[test]
fn dread_summons_counts_a_graveyard_trigger_but_not_a_replaced_mill() {
    use crate::support::{
        game::pin_library_top,
        inspect::zone_of,
        play::{resolve_top, spend_colorless},
    };

    let mut s = five_color_setup(&[
        "Dread Summons",
        "Disa the Restless",
        "Tarmogoyf",
        "Progenitus",
    ]);
    s.force_permanent_on_battlefield(0, "Disa the Restless");
    let goyf = pin_top(&mut s, &["Tarmogoyf"])[0];
    let progenitus = pin_library_top(&mut s, 1, &["Progenitus"])[0];
    cast(&mut s, "Dread Summons");
    choose_mode(&mut s, 1);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, goyf), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, progenitus), Some(ZoneType::Library));
    let zombies = s.battlefield_permanents_named(0, "Zombie Token");
    assert_eq!(zombies.len(), 1);
    assert!(tapped(&s, zombies[0]));
    settle(&mut s);
    assert_eq!(zone_of(&s, goyf), Some(ZoneType::Battlefield));
}

#[test]
fn command_beacon_sacrifice_ability_does_nothing_without_a_commander() {
    use crate::support::{
        game::five_color_setup,
        play::{activate, settle},
    };
    let mut s = five_color_setup(&["Command Beacon"]);
    let beacon = s.force_permanent_on_battlefield(0, "Command Beacon");
    activate(&mut s, beacon, 0);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Battlefield, 0);
}

fn mastery_offer(s: &mut Scenario, name: &str) -> (ObjectId, ObjectId, ObjectId) {
    use crate::support::game::{force_new_card_in_hand, plant_in_graveyard};
    use crate::support::play::{cast_card, pass_until};

    let original = plant_in_graveyard(s, 0, name);
    let mastery = force_new_card_in_hand(s, 0, "Mizzix's Mastery");
    s.set_player_mana_pool(0, "3R");
    cast_card(s, mastery);
    assert!(s.choose_target(Target::GraveyardCard(original)));
    pass_until(s, ActionSpaceKind::LookAndSelect);
    let space = s.action_space();
    assert_eq!(space.player, Some(PlayerId(0)));
    let [Action::SelectCard { object, .. }, Action::Decline { .. }] = space.actions.as_slice()
    else {
        panic!("expected a free {name} cast and decline");
    };
    assert_eq!(s.game().state[*object].name, name);
    assert!(!s.game().state[*object].is_card());
    assert_eq!(s.game().state.zones.zone_of(*object), Some(ZoneType::Exile));
    (original, mastery, *object)
}

fn cast_bolt_copy(s: &mut Scenario, copy: ObjectId) {
    use crate::support::{
        inspect::top_spell,
        play::{pass_until, select_card},
    };
    select_card(s, copy);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pass_until(s, ActionSpaceKind::Priority);
    assert_eq!(top_spell(s).cast_from, Some(ZoneType::Exile));
}

/// Mizzix's Mastery exiles an instant or sorcery from the graveyard, offers
/// a free cast of its copy, and exiles itself instead of going to the
/// graveyard.
#[test]
fn mizzixs_mastery_casts_a_copy_of_the_exiled_card_and_exiles_itself() {
    let mut s = five_color_setup(&["Mizzix's Mastery", "Lightning Bolt"]);
    let (bolt, mastery, copy) = mastery_offer(&mut s, "Lightning Bolt");
    s.assert_exact_restore(|s| {
        cast_bolt_copy(s, copy);
        settle(s);
    });
    for card in [bolt, mastery] {
        assert_eq!(
            crate::support::inspect::zone_of(&s, card),
            Some(ZoneType::Exile)
        );
    }
    assert_eq!(s.life(1), 17);
}

#[test]
fn prosper_ignores_the_copy_cast_by_mizzixs_mastery() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{counters_of, keywords, now, visible_permanent, zone_of},
        play::{activate_first, cast_card, choose, enter_and_settle},
    };
    use managym::state::{card::Keyword, permanent::CounterKind};

    let mut s = five_color_setup(&[
        "Mizzix's Mastery",
        "Lightning Bolt",
        "Prosper, Tome-Bound",
        "Gwen Stacy",
        "Shadow of the Goblin",
        "Appa, Steadfast Guardian",
        "Gray Ogre",
    ]);
    let top = pin_top(&mut s, &["Gray Ogre", "Forest"]);
    enter_and_settle(&mut s, "Gwen Stacy");
    let ghost = s.battlefield_permanents_named(0, "Gwen Stacy")[0];
    s.set_player_mana_pool(0, "2URW");
    activate_first(&mut s, ghost);
    settle(&mut s);
    let face = s.game().characteristics(ghost);
    assert_eq!((face.power, face.toughness), (4, 4));
    for keyword in [Keyword::Flying, Keyword::Vigilance, Keyword::Haste] {
        assert!(keywords(&s, ghost).has(keyword));
    }

    let prosper = s.force_permanent_on_battlefield(0, "Prosper, Tome-Bound");
    s.force_permanent_on_battlefield(0, "Appa, Steadfast Guardian");
    s.force_permanent_on_battlefield(0, "Shadow of the Goblin");
    let hand = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let (bolt, mastery, copy) = mastery_offer(&mut s, "Lightning Bolt");
    let chooser = Observation::for_player(s.game(), PlayerId(0));
    assert!(chooser
        .action_space
        .actions
        .iter()
        .map(|a| a.action_type)
        .eq(s.action_space().actions.iter().map(Action::action_type)));
    let opponent = Observation::for_player(s.game(), PlayerId(1));
    assert!(opponent.action_space.actions.is_empty());
    assert!(opponent
        .opponent_cards
        .iter()
        .all(|card| !matches!(card.zone, ZoneType::Hand | ZoneType::Library)));

    let check_rewards = |s: &Scenario, counters, treasures| {
        assert_eq!(counters_of(s, ghost, CounterKind::PlusOnePlusOne), counters);
        assert_eq!(
            s.battlefield_permanents_named(0, "Treasure Token").len(),
            treasures
        );
    };
    let check_exile = |s: &Scenario| {
        s.assert_zone_size(0, ZoneType::Exile, 3);
        for card in [bolt, mastery, top[0]] {
            assert_eq!(zone_of(s, card), Some(ZoneType::Exile));
        }
    };

    let offer = s.snapshot();
    s.assert_exact_restore(|s| {
        choose(s, |a| matches!(a, Action::Decline { .. }));
        settle(s);
        check_exile(s);
        check_rewards(s, 0, 0);
        assert_eq!(s.life(1), 20);
        assert!(s.battlefield_permanents_named(0, "Ally Token").is_empty());
    });

    // CR 707.12 and 108.2: the copy is cast from exile but isn't a card.
    s.restore(&offer);
    s.assert_exact_restore(|s| {
        cast_bolt_copy(s, copy);
        let view = Observation::for_player(s.game(), PlayerId(0));
        assert!(view
            .stack_objects
            .iter()
            .any(|o| o.spell.as_ref().is_some_and(|spell| spell.is_copy)));
        let triggered = |id| {
            view.stack_objects
                .iter()
                .any(|o| o.source_permanent_id == Some(visible_permanent(s.game(), &view, id).id))
        };
        assert!(triggered(ghost));
        assert!(!triggered(prosper));
        settle(s);
        check_exile(s);
        check_rewards(s, 1, 0);
        let face = s.game().characteristics(ghost);
        assert_eq!((face.power, face.toughness), (5, 5));
        assert_eq!(s.life(1), 16, "Lightning Bolt plus Shadow of the Goblin");
        assert_eq!(s.battlefield_permanents_named(0, "Ally Token").len(), 1);
    });

    // Gwen's play permission survives transformation. Compare identical spells.
    for (ogre, counters, treasures) in [(hand, 1, 0), (top[0], 2, 1)] {
        s.set_player_mana_pool(0, "2R");
        cast_card(&mut s, ogre);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Battlefield));
        check_rewards(&s, counters, treasures);
    }

    activate_first(&mut s, ghost);
    settle(&mut s);
    check_rewards(&s, 0, 1);
    let forest = now(&s, top[1]);
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Exile));
    choose(
        &mut s,
        |a| matches!(a, Action::PlayLand { object, .. } if *object == forest),
    );
    settle(&mut s);
    check_rewards(&s, 1, 2);
}

/// Mizzix's Mastery overloaded exiles every instant and sorcery in the
/// graveyard and offers a free copy of each.
#[test]
fn mizzixs_mastery_overload_copies_every_exiled_card() {
    use crate::support::game::{force_new_card_in_hand, plant_in_graveyard};
    use crate::support::inspect::{now, offered_cards, zone_of};
    use crate::support::play::{cast_profile, select_card, spend_colorless};
    use managym::state::card::{SpellProfile, TextSwap};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Mizzix's Mastery", "Lightning Bolt"]);
    let bolts = [
        plant_in_graveyard(&mut s, 0, "Lightning Bolt"),
        plant_in_graveyard(&mut s, 0, "Lightning Bolt"),
    ];
    let mastery = force_new_card_in_hand(&mut s, 0, "Mizzix's Mastery");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(0, "5RRR");
    cast_profile(&mut s, mastery, SpellProfile::Swapped(TextSwap::Overload));
    spend_colorless(&mut s);
    for _ in 0..6 {
        if !offered_cards(&s).is_empty() {
            break;
        }
        s.pass_priority();
    }
    let mut cast_copies = 0;
    while !offered_cards(&s).is_empty() && cast_copies < 2 {
        let offered = offered_cards(&s);
        select_card(&mut s, offered[0]);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        cast_copies += 1;
    }
    settle(&mut s);
    assert_eq!(cast_copies, 2, "both exiled Bolts are copied");
    assert_eq!(s.life(1), 14, "two copies of Lightning Bolt dealt 3 each");
    for bolt in bolts {
        assert_eq!(zone_of(&s, now(&s, bolt)), Some(ZoneType::Exile));
    }
    assert_eq!(zone_of(&s, now(&s, mastery)), Some(ZoneType::Exile));
}

/// Pathbreaker Ibex: attackers gain trample and +X/+X for the greatest power.
#[test]
fn pathbreaker_ibex_pumps_creatures_by_the_greatest_power_and_grants_trample() {
    use crate::support::{game::clear_summoning_sickness, inspect::keywords, play::attack_with};
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Pathbreaker Ibex", "Gray Ogre"]);
    let ibex = s.force_permanent_on_battlefield(0, "Pathbreaker Ibex");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ibex);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, ibex);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ibex).power, 6, "3 + X(3)");
    assert_eq!(s.game().characteristics(ogre).power, 5, "2 + X(3)");
    assert!(keywords(&s, ogre).has(Keyword::Trample));
}

/// Pathbreaker Ibex: a negative greatest power adds nothing (CR 107.1b).
#[test]
fn pathbreaker_ibex_with_negative_greatest_power_adds_nothing() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    let mut s = five_color_setup(&["Pathbreaker Ibex"]);
    let ibex = s.force_permanent_on_battlefield(0, "Pathbreaker Ibex");
    clear_summoning_sickness(&mut s, ibex);
    until_end_of_turn(&mut s, ibex, Modification::pump(-5, 0));
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, ibex);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ibex).power, -2, "3 - 5, no bonus");
}

/// CR 707.12: a copy of a card that is not cast ceases to exist, leaving the
/// exiled original and Mizzix's Mastery as the only cards in exile.
#[test]
fn mizzixs_mastery_copy_that_is_not_cast_ceases_to_exist() {
    let mut s = five_color_setup(&["Mizzix's Mastery", "Lightning Bolt"]);
    mastery_offer(&mut s, "Lightning Bolt");
    settle(&mut s); // declines the offered cast
    assert_eq!(s.life(1), 20, "no copy was cast");
    s.assert_zone_size(0, ZoneType::Exile, 2);
    s.assert_zone_size(0, ZoneType::Stack, 0);
    s.assert_zone_size(0, ZoneType::Graveyard, 0);
}

/// Overloaded Mizzix's Mastery lets its controller cast the copies in either
/// order; here the copy offered second is cast first, aimed at a different
/// target than the other.
#[test]
fn mizzixs_mastery_copies_may_be_cast_in_either_order() {
    use crate::support::game::{force_new_card_in_hand, plant_in_graveyard};
    use crate::support::inspect::offered_cards;
    use crate::support::play::{cast_profile, select_card, spend_colorless};
    use managym::state::card::{SpellProfile, TextSwap};

    let mut s = five_color_setup(&["Mizzix's Mastery", "Lightning Bolt", "Shock"]);
    plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    plant_in_graveyard(&mut s, 0, "Shock");
    let mastery = force_new_card_in_hand(&mut s, 0, "Mizzix's Mastery");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(0, "5RRR");
    cast_profile(&mut s, mastery, SpellProfile::Swapped(TextSwap::Overload));
    spend_colorless(&mut s);
    for _ in 0..6 {
        if !offered_cards(&s).is_empty() {
            break;
        }
        s.pass_priority();
    }
    let offered = offered_cards(&s);
    assert_eq!(offered.len(), 2);
    select_card(&mut s, offered[1]);
    assert!(s.choose_target(managym::state::game_object::Target::Player(PlayerId(1))));
    let remaining = offered_cards(&s);
    assert_eq!(remaining.len(), 1, "the other copy is still offered");
    select_card(&mut s, remaining[0]);
    assert!(s.choose_target(managym::state::game_object::Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(
        s.life(1),
        20 - 3 - 2,
        "Lightning Bolt and Shock both resolved"
    );
}

/// Arachnogenesis counts only creatures attacking you, not ones attacking
/// your planeswalker (CR 508.1b), and prevents combat damage from non-Spider
/// creatures on both sides.
#[test]
fn arachnogenesis_counts_attackers_of_you_and_prevents_non_spider_combat_damage() {
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_unfunded_setup, put_onto_battlefield, set_counters,
        },
        inspect::{counters_of, keywords},
        play::{cast_owned, choose, settle},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::flow::turn::StepKind;
    use managym::state::{card::Keyword, game_object::AttackTarget, permanent::CounterKind};

    let mut s = five_color_unfunded_setup(&["Arachnogenesis", "Vivien Reid", "Gray Ogre"]);
    let vivien = put_onto_battlefield(&mut s, 0, "Vivien Reid");
    set_counters(&mut s, vivien, CounterKind::Loyalty, 5);
    let vivien_object = s.game().permanent_object(vivien).unwrap();
    let ogre_at_you = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_at_vivien = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre_at_you);
    clear_summoning_sickness(&mut s, ogre_at_vivien);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
        choose(&mut s, |a| match a {
            Action::DeclareAttacker {
                permanent,
                attack: Some(AttackTarget::Permanent(obj)),
                ..
            } => *permanent == ogre_at_vivien && *obj == vivien_object,
            Action::DeclareAttacker {
                permanent,
                attack: Some(AttackTarget::Player(_)),
                ..
            } => *permanent == ogre_at_you,
            _ => false,
        });
    }
    // The attacker passes priority first; the defender then casts.
    s.pass_priority();
    s.set_player_mana_pool(0, "CCG");
    cast_owned(&mut s, "Arachnogenesis");
    settle(&mut s);
    let spiders = s.battlefield_permanents_named(0, "Spider Token");
    assert_eq!(spiders.len(), 1);
    let spider = spiders[0];
    assert!(keywords(&s, spider).has(Keyword::Reach));
    s.advance_to_active_step(1, StepKind::DeclareBlockers);
    choose(&mut s, |action| {
        matches!(action, Action::DeclareBlocker { blocker, attacker: Some(attacker), .. }
            if *blocker == spider && *attacker == ogre_at_you)
    });
    s.advance_to_active_step(1, StepKind::EndOfCombat);
    assert_eq!(
        s.game().state.permanents[ogre_at_you]
            .as_ref()
            .unwrap()
            .damage,
        1
    );
    assert_eq!(
        s.game().state.permanents[spider].as_ref().unwrap().damage,
        0
    );
    s.assert_life(0, 20);
    assert_eq!(counters_of(&s, vivien, CounterKind::Loyalty), 5);
}

#[test]
fn mystic_confluence_repeats_modes_and_draws_only_if_a_target_survives() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_mode, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Mystic Confluence", "Gray Ogre", "Badgermole Cub"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let bear = s.force_permanent_on_battlefield(1, "Badgermole Cub");
    s.set_player_mana_pool(0, "3UU");
    cast(&mut s, "Mystic Confluence");
    choose_mode(&mut s, 1);
    choose_mode(&mut s, 1);
    choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(bear)));
    let mut all_illegal = s.clone();
    for (game, targets, expected_draws) in [
        (&mut s, vec![ogre], 1),
        (&mut all_illegal, vec![ogre, bear], 0),
    ] {
        for id in targets {
            let object = game.game().permanent_object(id).unwrap();
            crate::support::game::move_card(game, object, ZoneType::Exile);
        }
        settle(game);
        game.assert_zone_size(0, ZoneType::Hand, expected_draws);
        game.assert_zone_size(1, ZoneType::Hand, expected_draws);
    }
}

#[test]
fn mystic_confluence_copy_keeps_modes_and_resolves_targets_before_drawing() {
    use crate::support::{
        game::five_color_setup,
        inspect::top_spell,
        play::{cast, choose_mode, resolve_top},
    };
    use managym::{
        flow::event::GameEvent,
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&[
        "Mystic Confluence",
        "Fork",
        "Gray Ogre",
        "Runeclaw Bear",
        "Serra Angel",
    ]);
    let original = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let first = s.force_permanent_on_battlefield(1, "Serra Angel");
    let second = s.force_permanent_on_battlefield(1, "Runeclaw Bear");
    s.set_player_mana_pool(0, "3UU");
    cast(&mut s, "Mystic Confluence");
    for mode in [1, 1, 2] {
        choose_mode(&mut s, mode);
    }
    for _ in 0..2 {
        assert!(s.choose_target(Target::Permanent(original)));
    }
    let confluence = s.game().state.stack_objects.last().unwrap().as_target();
    s.set_player_mana_pool(0, "RR");
    cast(&mut s, "Fork");
    assert!(s.choose_target(confluence));
    resolve_top(&mut s);
    for target in [first, second] {
        assert!(s.choose_target(Target::Permanent(target)));
    }
    assert_eq!(top_spell(&s).bound.chosen_modes().as_slice(), [1, 1, 2]);
    s.drain_events();
    resolve_top(&mut s);
    let hand_moves: Vec<_> = s
        .drain_events()
        .into_iter()
        .filter_map(|event| match event {
            GameEvent::CardMoved {
                from,
                to: ZoneType::Hand,
                object_id,
                ..
            } => Some((from, s.game().state[object_id].name.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(hand_moves.len(), 3);
    assert_eq!(
        hand_moves[..2],
        [
            (Some(ZoneType::Battlefield), "Serra Angel"),
            (Some(ZoneType::Battlefield), "Runeclaw Bear")
        ]
    );
    assert_eq!(hand_moves[2].0, Some(ZoneType::Library));
    assert_eq!(s.game().state.stack_objects.len(), 1);
}

/// Fiery Confluence ruling: a copy keeps the chosen modes and only offers new targets.
#[test]
fn fiery_confluence_copy_keeps_modes_and_chooses_new_targets() {
    use crate::support::{
        game::five_color_setup,
        inspect::top_spell,
        play::{cast, choose_mode, resolve_top, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Fiery Confluence", "Fork", "Sol Ring"]);
    let a = s.force_permanent_on_battlefield(1, "Sol Ring");
    let b = s.force_permanent_on_battlefield(1, "Sol Ring");
    let c = s.force_permanent_on_battlefield(1, "Sol Ring");
    s.set_player_mana_pool(0, "2RR");
    cast(&mut s, "Fiery Confluence");
    for mode in [1, 2, 2] {
        choose_mode(&mut s, mode);
    }
    for target in [a, b] {
        assert!(s.choose_target(Target::Permanent(target)));
    }
    let confluence = s.game().state.stack_objects.last().unwrap().as_target();
    s.set_player_mana_pool(0, "RR");
    cast(&mut s, "Fork");
    assert!(s.choose_target(confluence));
    resolve_top(&mut s);
    for target in [b, c] {
        assert!(s.choose_target(Target::Permanent(target)));
    }
    assert_eq!(top_spell(&s).bound.chosen_modes().as_slice(), [1, 2, 2]);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
    s.assert_life(1, 16);
}

/// Fiery Confluence repeats modes: two 1-damage sweeps and one 2-damage hit
/// resolve in sequence, and a repeated artifact mode takes a target each time.
#[test]
fn fiery_confluence_repeats_modes_and_targets_each_artifact_mode() {
    use crate::support::game::five_color_unfunded_setup;
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Fiery Confluence", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "2RR");
    cast(&mut s, "Fiery Confluence");
    for mode in [0, 0, 1] {
        choose_mode(&mut s, mode);
    }
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    s.assert_life(1, 18);

    let mut s = five_color_unfunded_setup(&["Fiery Confluence", "Sol Ring"]);
    let first = s.force_permanent_on_battlefield(1, "Sol Ring");
    let second = s.force_permanent_on_battlefield(1, "Sol Ring");
    s.set_player_mana_pool(0, "2RR");
    cast(&mut s, "Fiery Confluence");
    for mode in [1, 2, 2] {
        choose_mode(&mut s, mode);
    }
    assert!(s.choose_target(Target::Permanent(first)));
    assert!(s.choose_target(Target::Permanent(second)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
    s.assert_life(1, 18);
}

/// CR 700.2d / Fiery Confluence ruling: modes resolve in printed order (the offer
/// only advances through them), and a repeated mode is a separate damage event each time.
#[test]
fn fiery_confluence_follows_printed_order_with_one_damage_event_per_repeat() {
    use crate::support::game::five_color_unfunded_setup;
    use managym::flow::event::{DamageTarget, GameEvent};
    let mut s = five_color_unfunded_setup(&["Fiery Confluence", "Gray Ogre"]);
    s.set_player_mana_pool(0, "2RR");
    cast(&mut s, "Fiery Confluence");
    choose_mode(&mut s, 1);
    assert!(
        !s.action_space().actions.iter().any(|a| matches!(
            a,
            managym::agent::action::Action::ChooseMode { mode: 0, .. }
        )),
        "a repeated or later mode may follow, but an earlier printed mode may not"
    );
    for mode in [1, 1] {
        choose_mode(&mut s, mode);
    }
    settle(&mut s);
    let hits: Vec<_> = s
        .game()
        .state
        .events
        .iter()
        .filter_map(|event| match event {
            GameEvent::DamageDealt { target, amount, .. } => Some((target.clone(), *amount)),
            _ => None,
        })
        .collect();
    let player_hits: Vec<_> = hits
        .iter()
        .filter(|hit| matches!(hit.0, DamageTarget::Player(_)))
        .collect();
    assert_eq!(player_hits.len(), 3);
    assert!(player_hits.iter().all(|hit| hit.1 == 2));
    s.assert_life(1, 14);
}

/// Fiery Confluence resolves against its remaining legal targets, and with
/// none left it does nothing at all, including its untargeted modes.
#[test]
fn fiery_confluence_with_every_target_illegal_does_not_resolve() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_card},
        inspect::card_of,
    };
    use managym::state::game_object::Target;
    for gone in [1, 2] {
        let mut s = five_color_unfunded_setup(&["Fiery Confluence", "Sol Ring"]);
        let rings = [
            s.force_permanent_on_battlefield(1, "Sol Ring"),
            s.force_permanent_on_battlefield(1, "Sol Ring"),
        ];
        s.set_player_mana_pool(0, "2RR");
        cast(&mut s, "Fiery Confluence");
        for mode in [1, 2, 2] {
            choose_mode(&mut s, mode);
        }
        for ring in rings {
            assert!(s.choose_target(Target::Permanent(ring)));
        }
        for ring in &rings[..gone] {
            let card = card_of(&s, *ring);
            move_card(&mut s, card, ZoneType::Graveyard);
        }
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
        s.assert_life(1, if gone == 2 { 20 } else { 18 });
    }
}

#[test]
fn mastery_fireball_copy_is_cast_from_exile_for_five_damage() {
    let name = "Delayed Blast Fireball";
    let mut s = five_color_setup(&["Mizzix's Mastery", name]);
    let (original, mastery, copy) = mastery_offer(&mut s, name);
    crate::support::play::select_card(&mut s, copy);
    settle(&mut s);
    assert_eq!(s.life(1), 15);
    for card in [original, mastery] {
        assert_eq!(
            crate::support::inspect::zone_of(&s, card),
            Some(ZoneType::Exile)
        );
    }
}
