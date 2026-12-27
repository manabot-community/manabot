//! Tests for cards filed in `src/rna.rs`, in card order.

use crate::support::{
    game::{clear_summoning_sickness, five_color_setup},
    inspect::hand,
    play::{attack_with, enter_and_settle, pass_until},
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::StepKind,
};

/// Gateway Sneak's two triggers are separate: a Gate entering under its
/// controller's control makes it unblockable this turn, and combat damage to
/// a player draws a card whether or not a Gate entered. A blocked Sneak
/// deals no damage to a player and draws nothing.
#[test]
fn gateway_sneak_slips_past_blockers_after_a_gate_and_draws_on_combat_damage() {
    for (gate, block) in [(false, true), (false, false), (true, true)] {
        let mut s = five_color_setup(&["Gateway Sneak", "Azorius Guildgate", "Hill Giant"]);
        let sneak = s.force_permanent_on_battlefield(0, "Gateway Sneak");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        clear_summoning_sickness(&mut s, sneak);
        if gate {
            enter_and_settle(&mut s, "Azorius Guildgate");
        }
        let cards = hand(&s, 0).len();
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, sneak);
        let mut offered = false;
        s.advance_until(
            |s| {
                s.action_space().kind == ActionSpaceKind::DeclareBlocker
                    || s.current_step() == StepKind::PostcombatMain
            },
            "blocks or the second main phase".into(),
        );
        if s.action_space().kind == ActionSpaceKind::DeclareBlocker {
            offered = s.action_space().actions.iter().any(|action| {
                matches!(action, Action::DeclareBlocker { blocker, attacker: Some(attacker), .. }
                    if *blocker == giant && *attacker == sneak)
            });
            if offered && block {
                let index = s
                    .action_space()
                    .actions
                    .iter()
                    .position(|action| {
                        matches!(
                            action,
                            Action::DeclareBlocker {
                                attacker: Some(_),
                                ..
                            }
                        )
                    })
                    .unwrap();
                s.step_action(index);
            }
        }
        assert_eq!(offered, !gate, "gate {gate}");
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        let unblocked = gate || !block;
        s.assert_life(1, if unblocked { 19 } else { 20 });
        assert_eq!(
            hand(&s, 0).len(),
            cards + usize::from(unblocked),
            "gate {gate}, block {block}"
        );
    }
}

/// Archway Angel gains two life for each Gate as one life gain (CR 119.9):
/// three Gates make one gain of six.
#[test]
fn archway_angel_gains_two_life_per_gate_in_one_event() {
    use crate::support::game::force_lands;
    let mut s = five_color_setup(&["Archway Angel", "Azorius Guildgate"]);
    force_lands(&mut s, 0, "Azorius Guildgate", 3);
    force_lands(&mut s, 1, "Azorius Guildgate", 1);
    enter_and_settle(&mut s, "Archway Angel");
    s.assert_life(0, 26);
    assert_eq!(s.game().state.turn.history[0].life_gains, 1);
}

#[test]
fn biogenic_upgrade_announces_shares_and_loses_only_an_illegal_targets_share() {
    use crate::support::{
        game::{move_card, set_counters},
        inspect::{card_of, counters, mode_labels, top_spell},
        play::{cast, choose_mode, settle},
    };
    use managym::{
        agent::action::ActionType,
        state::{game_object::Target, permanent::CounterKind, player::ManaPayment, zone::ZoneType},
    };
    for (shares, remove) in [
        (&[3][..], false),
        (&[2, 1], false),
        (&[1, 2], true),
        (&[1, 1, 1], false),
    ] {
        let mut s = five_color_setup(&["Gray Ogre", "Hill Giant", "Biogenic Upgrade"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let creatures = [
            s.force_permanent_on_battlefield(0, "Gray Ogre"),
            s.force_permanent_on_battlefield(1, "Hill Giant"),
            s.force_permanent_on_battlefield(0, "Hill Giant"),
        ];
        for (i, &id) in creatures.iter().enumerate() {
            set_counters(&mut s, id, CounterKind::PlusOnePlusOne, i as i32 + 1);
        }
        cast(&mut s, "Biogenic Upgrade");
        for id in &creatures[..shares.len()] {
            assert!(s.choose_target(Target::Permanent(*id)));
        }
        if shares.len() < 3 {
            assert!(s.take_action_by_type(ActionType::DeclineChoice));
        }
        if shares.len() == 2 {
            let labels = mode_labels(&s);
            assert_eq!(labels.len(), 2);
            for share in [1, 2] {
                assert!(labels.iter().any(
                    |label| label.contains(&format!("Assign {share} to Gray Ogre (target 1,"))
                ));
            }
            choose_mode(&mut s, shares[0] as usize);
        }
        assert_eq!(
            s.action_space().kind,
            ActionSpaceKind::Priority,
            "forced amounts need no offer"
        );
        for viewer in [0, 1] {
            let observation = managym::agent::observation::Observation::for_player(
                s.game(),
                managym::state::game_object::PlayerId(viewer),
            );
            let label = observation.stack_objects[0].description.as_deref().unwrap();
            for (i, share) in shares.iter().enumerate() {
                let name = if i == 0 { "Gray Ogre" } else { "Hill Giant" };
                assert!(label.contains(&format!("{share} assigned to {name}")));
            }
        }
        assert_eq!(top_spell(&s).answers.divisions, shares);
        if remove {
            let gone = card_of(&s, creatures[0]);
            move_card(&mut s, gone, ZoneType::Hand);
        }
        settle(&mut s);
        for (i, share) in shares.iter().enumerate().skip(usize::from(remove)) {
            assert_eq!(counters(&s, creatures[i]), 2 * (*share + i as i32 + 1));
        }
    }
}

#[test]
fn biogenic_upgrade_copy_keeps_the_division_when_retargeted() {
    use crate::support::{
        inspect::{counters, top_spell},
        play::{cast, choose_mode, settle},
    };
    use managym::{
        agent::action::ActionType,
        state::{game_object::Target, player::ManaPayment},
    };
    let mut s = five_color_setup(&[
        "Gray Ogre",
        "Hill Giant",
        "Biogenic Upgrade",
        "Teach by Example",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let a = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let b = s.force_permanent_on_battlefield(0, "Hill Giant");
    let c = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Teach by Example");
    settle(&mut s);
    cast(&mut s, "Biogenic Upgrade");
    for id in [a, b] {
        assert!(s.choose_target(Target::Permanent(id)));
    }
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    choose_mode(&mut s, 2);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(c)));
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    assert_eq!(top_spell(&s).answers.divisions, [2, 1]);
    settle(&mut s);
    assert_eq!([a, b, c].map(|id| counters(&s, id)), [4, 6, 4]);
}

#[test]
fn retarget_projects_earlier_chosen_targets_before_final_commit() {
    use crate::support::{
        inspect::top_spell,
        play::{cast, choose_mode, settle},
    };
    use managym::{
        agent::{action::ActionType, observation::Observation},
        state::{
            game_object::{PlayerId, Target},
            player::ManaPayment,
        },
    };
    let mut s = five_color_setup(&[
        "Gray Ogre",
        "Hill Giant",
        "Wind Drake",
        "Biogenic Upgrade",
        "Teach by Example",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let a = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let b = s.force_permanent_on_battlefield(0, "Hill Giant");
    let c = s.force_permanent_on_battlefield(1, "Wind Drake");
    let d = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Teach by Example");
    settle(&mut s);
    cast(&mut s, "Biogenic Upgrade");
    for id in [a, b] {
        assert!(s.choose_target(Target::Permanent(id)));
    }
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    choose_mode(&mut s, 2);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);

    let mut fork_c = s.clone();
    let mut fork_d = s.clone();
    assert!(fork_c.choose_target(Target::Permanent(c)));
    assert!(fork_d.choose_target(Target::Permanent(d)));

    // Whole-assignment retargeting keeps the stack object's original targets until slot 1 commits.
    let expected_original = vec![Target::Permanent(a), Target::Permanent(b)];
    assert_eq!(top_spell(&fork_c).answers.chosen, expected_original);
    assert_eq!(top_spell(&fork_d).answers.chosen, expected_original);

    let obs_c = Observation::for_player(fork_c.game(), PlayerId(0));
    let obs_d = Observation::for_player(fork_d.game(), PlayerId(0));
    assert_ne!(
        obs_c.continuation, obs_d.continuation,
        "the next slot retains the earlier retarget choice"
    );

    let ctx_c = fork_c.game().decision_context(PlayerId(0)).unwrap();
    let ctx_d = fork_d.game().decision_context(PlayerId(0)).unwrap();
    assert!(
        ctx_c.pending.iter().any(|line| line.contains("Wind Drake")),
        "expected slot-0 new target in pending summary: {:?}",
        ctx_c.pending
    );
    assert!(
        ctx_d.pending.iter().any(|line| line.contains("Gray Ogre")),
        "expected slot-0 new target in pending summary: {:?}",
        ctx_d.pending
    );
    assert_ne!(ctx_c.pending, ctx_d.pending);

    let capture_c = fork_c.game().capture_decision(PlayerId(0), 0).unwrap();
    assert!(
        capture_c.frames.iter().any(|frame| frame
            .effect_execution_description
            .as_deref()
            .is_some_and(|desc| desc.contains("new target:"))),
        "expected 'new target:' in effect_execution_description: {:?}",
        capture_c
            .frames
            .iter()
            .filter_map(|frame| frame.effect_execution_description.as_deref())
            .collect::<Vec<_>>()
    );
}

#[test]
fn gate_colossus_affinity_evasion_and_graveyard_gate_trigger() {
    use crate::support::{
        game::{force_lands, plant_in_graveyard},
        inspect::{library_top, now, top_spell, zone_of},
        play::{cast, choose, settle},
    };
    use managym::state::{player::ManaPayment, zone::ZoneType};

    // Affinity for Gates + evasion against power <= 2.
    let mut s = five_color_setup(&[
        "Gate Colossus",
        "Azorius Guildgate",
        "Gray Ogre",
        "Hill Giant",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    force_lands(&mut s, 0, "Azorius Guildgate", 2);
    cast(&mut s, "Gate Colossus");
    assert_eq!(top_spell(&s).spent.total(), 6);
    settle(&mut s);

    let colossus = s.battlefield_permanents_named(0, "Gate Colossus")[0];
    let small = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let big = s.force_permanent_on_battlefield(1, "Hill Giant");
    clear_summoning_sickness(&mut s, colossus);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, colossus);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    let can_block = |blocker| {
        s.action_space().actions.iter().any(|a| {
            matches!(a, Action::DeclareBlocker { blocker: b, attacker: Some(atk), .. } if *b == blocker && *atk == colossus)
        })
    };
    assert!(!can_block(small));
    assert!(can_block(big));
    s.declare_block();
    crate::support::game::until_end_of_turn(
        &mut s,
        big,
        managym::state::effect::Modification::pump(-1, 0),
    );
    assert_eq!(s.game().characteristics(big).power, 2);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    s.assert_life(1, 20);
    assert!(s.game().state.permanents[big].is_none());

    // Graveyard trigger on Gate entry puts Gate Colossus on top of library.
    let mut s = five_color_setup(&["Gate Colossus", "Azorius Guildgate"]);
    let colossus = plant_in_graveyard(&mut s, 0, "Gate Colossus");
    crate::support::game::enters_battlefield_with_triggers(&mut s, 0, "Azorius Guildgate");
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, colossus), Some(ZoneType::Library));
    assert_eq!(library_top(&s, 0), now(&s, colossus));
}

#[test]
fn biogenic_upgrade_doubles_by_placing_another_batch_of_counters() {
    use crate::support::{
        game::set_counters,
        inspect::counters,
        play::{cast, settle},
    };
    use managym::{
        agent::action::ActionType,
        state::{game_object::Target, permanent::CounterKind, player::ManaPayment},
    };

    let mut s = five_color_setup(&["Biogenic Upgrade", "Gray Ogre", "Doubling Season"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Doubling Season");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
    cast(&mut s, "Biogenic Upgrade");
    assert!(s.choose_target(Target::Permanent(ogre)));
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        assert!(s.take_action_by_type(ActionType::DeclineChoice));
    }
    settle(&mut s);
    // The first placement adds six to one. The second adds fourteen to seven.
    assert_eq!(counters(&s, ogre), 21);
}

/// CR 702.136a: a nontoken creature entering under Rhythm of the Wild chooses
/// a +1/+1 counter or haste; the choice is asked as it enters, and the
/// creature spell cannot be countered.
#[test]
fn rhythm_of_the_wild_gives_nontoken_creatures_riot() {
    use crate::support::{
        inspect::{counters, keywords, permanent_named},
        play::{cast, choose_mode, settle},
    };
    use managym::state::{card::Keyword, player::ManaPayment};

    for (choice, expect_counter) in [(0, true), (1, false)] {
        let mut s = five_color_setup(&["Rhythm of the Wild", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.force_permanent_on_battlefield(0, "Rhythm of the Wild");
        cast(&mut s, "Gray Ogre");
        s.pass_priority();
        s.pass_priority();
        choose_mode(&mut s, choice);
        settle(&mut s);
        let ogre = permanent_named(&s, "Gray Ogre");
        assert_eq!(counters(&s, ogre), i32::from(expect_counter));
        assert_eq!(keywords(&s, ogre).has(Keyword::Haste), !expect_counter);
    }
}

/// Riot looks at the characteristics the permanent has as it enters: Copy
/// Artifact (an artifact card) entering as a copy of an artifact creature is a
/// creature, so Rhythm's riot offers the counter-or-haste choice.
#[test]
fn rhythm_of_the_wild_riot_applies_to_a_copy_artifact_entering_as_a_creature() {
    use crate::support::{
        inspect::{counters, keywords, permanent_of},
        play::{cast, choose_mode, resolve_top, settle, spend_colorless},
    };
    use managym::state::{card::Keyword, game_object::Target, player::ManaPayment};

    for (choice, expect_counter) in [(0, true), (1, false)] {
        let mut s = five_color_setup(&["Rhythm of the Wild", "Copy Artifact", "Juggernaut"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.force_permanent_on_battlefield(0, "Rhythm of the Wild");
        let juggernaut = s.force_permanent_on_battlefield(1, "Juggernaut");
        let copy = cast(&mut s, "Copy Artifact");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(juggernaut)));
        choose_mode(&mut s, choice);
        settle(&mut s);
        let copy = permanent_of(&s, copy).unwrap();
        assert_eq!(s.game().characteristics(copy).name, "Juggernaut");
        assert_eq!(counters(&s, copy), i32::from(expect_counter));
        assert_eq!(keywords(&s, copy).has(Keyword::Haste), !expect_counter);
    }
}

/// Each Riot instance is its own choice (XMage RiotRhythmOfTheWildDoubleBoost):
/// two Rhythms allow two counters, one counter and haste, or double haste.
#[test]
fn two_rhythms_of_the_wild_offer_two_riot_choices() {
    use crate::support::{
        inspect::{counters, keywords, permanent_named},
        play::{cast, choose_mode, settle},
    };
    use managym::state::{card::Keyword, player::ManaPayment};

    for expected in 0..=2 {
        let mut s = five_color_setup(&["Rhythm of the Wild", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.force_permanent_on_battlefield(0, "Rhythm of the Wild");
        s.force_permanent_on_battlefield(0, "Rhythm of the Wild");
        cast(&mut s, "Gray Ogre");
        s.pass_priority();
        s.pass_priority();
        for instance in 0..2 {
            choose_mode(&mut s, usize::from(instance >= expected));
        }
        settle(&mut s);
        let ogre = permanent_named(&s, "Gray Ogre");
        assert_eq!(counters(&s, ogre), expected);
        assert_eq!(keywords(&s, ogre).has(Keyword::Haste), expected < 2);
    }
}

/// CR 702.136a + 614.1: Riot's counter is part of the entry, so Doubling
/// Season doubles it (ruling: the +1/+1 counter is placed as the creature enters).
#[test]
fn doubling_season_doubles_the_riot_counter() {
    use crate::support::{
        inspect::{counters, keywords, permanent_named},
        play::{cast, choose_mode, settle},
    };
    use managym::state::{card::Keyword, player::ManaPayment};

    for (choice, expected) in [(0, 2), (1, 0)] {
        let mut s = five_color_setup(&["Rhythm of the Wild", "Doubling Season", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.force_permanent_on_battlefield(0, "Rhythm of the Wild");
        s.force_permanent_on_battlefield(0, "Doubling Season");
        cast(&mut s, "Gray Ogre");
        s.pass_priority();
        s.pass_priority();
        choose_mode(&mut s, choice);
        settle(&mut s);
        let ogre = permanent_named(&s, "Gray Ogre");
        assert_eq!(counters(&s, ogre), expected);
        assert_eq!(keywords(&s, ogre).has(Keyword::Haste), expected == 0);
    }
}

/// Riot's counter or haste is permanent once chosen: it survives the end of
/// the turn and Rhythm of the Wild leaving the battlefield.
#[test]
fn rhythm_of_the_wild_riot_results_persist_after_riot_is_lost() {
    use crate::support::{
        game::move_card,
        inspect::{card_of, counters, keywords, permanent_named},
        play::{cast, choose_mode, settle},
    };
    use managym::state::{card::Keyword, player::ManaPayment, zone::ZoneType};

    for (choice, expect_counter) in [(0, true), (1, false)] {
        let mut s = five_color_setup(&["Rhythm of the Wild", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let rhythm = s.force_permanent_on_battlefield(0, "Rhythm of the Wild");
        cast(&mut s, "Gray Ogre");
        s.pass_priority();
        s.pass_priority();
        choose_mode(&mut s, choice);
        settle(&mut s);
        let ogre = permanent_named(&s, "Gray Ogre");

        let rhythm_card = card_of(&s, rhythm);
        move_card(&mut s, rhythm_card, ZoneType::Graveyard);
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Upkeep);

        assert_eq!(counters(&s, ogre), i32::from(expect_counter));
        assert_eq!(keywords(&s, ogre).has(Keyword::Haste), !expect_counter);
    }
}

/// Riot reads the permanent as it enters (CR 702.136a): a Vehicle that is
/// crewed into a creature afterward entered as a noncreature and missed it.
#[test]
fn rhythm_of_the_wild_riot_misses_a_vehicle_crewed_after_it_entered() {
    use crate::support::{
        inspect::{card_of, counters, keywords, permanent_named},
        play::{activate, cast, select_card, settle},
    };
    use managym::state::{card::Keyword, player::ManaPayment};

    let mut s = five_color_setup(&["Rhythm of the Wild", "Cultivator's Caravan", "Hill Giant"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Rhythm of the Wild");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    cast(&mut s, "Cultivator's Caravan");
    settle(&mut s);
    let caravan = permanent_named(&s, "Cultivator's Caravan");
    activate(&mut s, caravan, 1);
    let giant_card = card_of(&s, giant);
    select_card(&mut s, giant_card);
    settle(&mut s);
    assert!(crate::support::inspect::tapped(&s, giant), "crewed");
    assert_eq!(counters(&s, caravan), 0);
    assert!(!keywords(&s, caravan).has(Keyword::Haste));
}

/// A counterspell may target a creature spell that can't be countered; its
/// other instructions still happen (CR 701.6b).
#[test]
fn rhythm_of_the_wild_protected_creature_spell_can_still_be_targeted_by_a_counterspell() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{hand, permanent_named, top_spell},
        play::{cast, cast_card, choose_mode, settle},
    };
    use managym::state::{game_object::Target, player::ManaPayment};

    let mut s = five_color_setup(&["Rhythm of the Wild", "Gray Ogre", "School Daze"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Rhythm of the Wild");
    cast(&mut s, "Gray Ogre");
    let ogre_spell = top_spell(&s).object;
    let daze = force_new_card_in_hand(&mut s, 0, "School Daze");
    s.set_player_mana_pool(0, "3UU");
    cast_card(&mut s, daze);
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::StackSpell(ogre_spell)));
    let cards = hand(&s, 0).len();
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), cards + 1, "Fight Crime still draws");
    permanent_named(&s, "Gray Ogre");
}

/// Light Up the Stage exiles two cards and lets you play them.
#[test]
fn light_up_the_stage_exiles_the_top_two_cards_and_grants_play() {
    use crate::support::{
        game::{five_color_setup, pin_library_top},
        inspect::{can_play_land, zone_of},
        play::{cast, settle, spend_colorless},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Light Up the Stage", "Forest"]);
    let top = pin_library_top(&mut s, 0, &["Forest", "Forest"]);
    cast(&mut s, "Light Up the Stage");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Exile));
    assert!(can_play_land(&s, top[0]));
}

/// Spectacle (CR 702.137a): Light Up the Stage costs {R} once an opponent
/// lost life this turn, and not before.
#[test]
fn light_up_the_stage_spectacle_needs_an_opponent_to_have_lost_life() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, castable, settle},
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_unfunded_setup(&["Light Up the Stage", "Lightning Bolt"]);
    let light = force_new_card_in_hand(&mut s, 0, "Light Up the Stage");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(0, "R");
    assert!(
        !castable(&mut s, light),
        "{{R}} alone is not enough before the Bolt"
    );
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(s.life(1), 17);
    s.set_player_mana_pool(0, "R");
    assert!(
        castable(&mut s, light),
        "spectacle {{R}} after the opponent lost life"
    );
}

/// CR 601.2f: the total cost starts from the spectacle cost, then adds cost
/// increases (Thalia taxes noncreature spells {1}). Spectacle also leaves the
/// timing alone: Light Up the Stage is a sorcery even once an opponent lost life.
#[test]
fn light_up_the_stage_spectacle_total_cost_and_timing() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, castable, castable_with_pool, settle},
    };
    use managym::flow::turn::StepKind;
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_unfunded_setup(&[
        "Light Up the Stage",
        "Lightning Bolt",
        "Thalia, Guardian of Thraben",
    ]);
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    let light = force_new_card_in_hand(&mut s, 0, "Light Up the Stage");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "1R");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(s.life(1), 17);
    assert!(
        !castable_with_pool(&mut s, "R", light),
        "spectacle {{R}} plus Thalia's {{1}} is {{1}}{{R}}"
    );
    assert!(castable_with_pool(&mut s, "1R", light));
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    s.set_player_mana_pool(0, "1R");
    assert!(
        !castable(&mut s, light),
        "a sorcery stays sorcery-speed with spectacle"
    );
}

/// Growth-Chamber Guardian: Adapt only works with no +1/+1 counters, and any
/// +1/+1 counters put on it fetch a copy (declining is allowed).
#[test]
fn growth_chamber_guardian_adapts_once_and_searches() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::counters,
        play::{activate, settle},
    };
    let mut s = five_color_setup(&["Growth-Chamber Guardian"]);
    let g = s.force_permanent_on_battlefield(0, "Growth-Chamber Guardian");
    clear_summoning_sickness(&mut s, g);
    s.game_mut().scenario_refresh_priority().unwrap();
    let hand_before = hand(&s, 0).len();
    s.set_player_mana_pool(0, "2G");
    activate(&mut s, g, 0);
    crate::support::play::resolve_top(&mut s);
    assert_eq!(counters(&s, g), 2);
    // Search offered for the copy in the library; take it.
    crate::support::play::resolve_top(&mut s);
    crate::support::play::choose_mode(&mut s, 0);
    let copy = crate::support::inspect::library_card(&s, 0, "Growth-Chamber Guardian");
    let known_to_opponent = |s: &crate::support::game::Scenario| {
        s.game()
            .known_decklist(managym::state::game_object::PlayerId(1))
            .unwrap()
            .known_main
            .get("Growth-Chamber Guardian")
            .copied()
            .unwrap_or(0)
    };
    // The battlefield copy is public; the hand copy is not until revealed.
    assert_eq!(known_to_opponent(&s), 1);
    crate::support::play::select_card(&mut s, copy);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), hand_before + 1);
    assert_eq!(
        known_to_opponent(&s),
        2,
        "the fetched card is revealed to the opponent"
    );
    // Second Adapt does nothing: no more counters.
    s.set_player_mana_pool(0, "2G");
    activate(&mut s, g, 0);
    settle(&mut s);
    assert_eq!(counters(&s, g), 2);
}

/// Growth-Chamber Guardian's search is a "may": declining leaves the library
/// unshuffled and the copy in it, and taking it reveals the card first.
#[test]
fn growth_chamber_guardian_search_is_optional_and_reveals() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{activate, resolve_top},
    };
    let mut s = five_color_setup(&["Growth-Chamber Guardian"]);
    let g = s.force_permanent_on_battlefield(0, "Growth-Chamber Guardian");
    clear_summoning_sickness(&mut s, g);
    s.game_mut().scenario_refresh_priority().unwrap();
    let hand_before = hand(&s, 0).len();
    let library_before = crate::support::inspect::library(&s, 0);
    s.set_player_mana_pool(0, "2G");
    activate(&mut s, g, 0);
    resolve_top(&mut s);
    resolve_top(&mut s);
    // Decline the "may": nothing is fetched and nothing is shuffled.
    crate::support::play::choose_mode(&mut s, 1);
    crate::support::play::settle(&mut s);
    assert_eq!(hand(&s, 0).len(), hand_before);
    assert_eq!(crate::support::inspect::library(&s, 0), library_before);
}

/// Biogenic Ooze makes an Ooze on entering, grows every Ooze at your end step
/// (the token included), and its activation makes another 2/2.
#[test]
fn biogenic_ooze_makes_tokens_and_grows_every_ooze_at_end_step() {
    let mut s = five_color_setup(&["Biogenic Ooze"]);
    enter_and_settle(&mut s, "Biogenic Ooze");
    let oozes = |s: &crate::support::game::Scenario| -> Vec<(i32, i32)> {
        let mut v: Vec<_> = ["Biogenic Ooze", "Ooze Token"]
            .iter()
            .flat_map(|n| s.battlefield_permanents_named(0, n))
            .map(|id| s.game().characteristics(id))
            .map(|c| (c.power, c.toughness))
            .collect();
        v.sort();
        v
    };
    assert_eq!(oozes(&s), vec![(2, 2), (2, 2)]);
    s.advance_to_active_step(0, StepKind::End);
    crate::support::play::settle(&mut s);
    assert_eq!(oozes(&s), vec![(3, 3), (3, 3)]);
}

/// Wilderness Reclamation untaps only its controller's lands at their end step.
#[test]
fn wilderness_reclamation_untaps_your_lands_at_your_end_step() {
    let mut s = five_color_setup(&["Wilderness Reclamation", "Forest"]);
    s.force_permanent_on_battlefield(0, "Wilderness Reclamation");
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    let theirs = s.force_permanent_on_battlefield(1, "Forest");
    for id in [forest, theirs] {
        s.game_mut().state.permanents[id].as_mut().unwrap().tapped = true;
    }
    s.advance_to_active_step(0, StepKind::End);
    crate::support::play::settle(&mut s);
    assert!(!crate::support::inspect::permanent(&s, forest).tapped);
    assert!(crate::support::inspect::permanent(&s, theirs).tapped);
}

mod priest_of_forgotten_gods {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{card_of, hand, zone_of},
        play::{activate, settle},
    };
    use managym::state::zone::ZoneType;

    #[test]
    fn it_sacrifices_two_others_draws_and_drains_an_opponent_creature() {
        let mut s = five_color_setup(&[
            "Priest of Forgotten Gods",
            "Gray Ogre",
            "Hill Giant",
            "Craw Wurm",
        ]);
        let priest = s.force_permanent_on_battlefield(0, "Priest of Forgotten Gods");
        clear_summoning_sickness(&mut s, priest);
        let fodder = [
            s.force_permanent_on_battlefield(0, "Gray Ogre"),
            s.force_permanent_on_battlefield(0, "Hill Giant"),
        ];
        let fodder_cards = fodder.map(|p| card_of(&s, p));
        let victim = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let victim_card = card_of(&s, victim);
        let life = s.game().state.players[1].life;
        let cards = hand(&s, 0).len();
        activate(&mut s, priest, 0);
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::ChooseTarget,
        );
        assert!(s.choose_target(managym::state::game_object::Target::Player(
            managym::state::game_object::PlayerId(1)
        )));
        settle(&mut s);
        for card in fodder_cards {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        }
        assert_eq!(zone_of(&s, victim_card), Some(ZoneType::Graveyard));
        assert_eq!(s.game().state.players[1].life, life - 2);
        assert_eq!(hand(&s, 0).len(), cards + 1);
    }

    fn priest_with_fodder() -> crate::support::game::Scenario {
        let mut s = five_color_setup(&["Priest of Forgotten Gods", "Gray Ogre", "Hill Giant"]);
        let priest = s.force_permanent_on_battlefield(0, "Priest of Forgotten Gods");
        clear_summoning_sickness(&mut s, priest);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Hill Giant");
        s.set_player_mana_pool(0, "");
        s
    }

    /// Ruling 2019-01-25: with no targets chosen the ability still resolves for
    /// {B}{B} and a card; because it can have targets it is not a mana ability, so
    /// the mana arrives only after it resolves off the stack.
    #[test]
    fn it_can_be_activated_without_targets_and_uses_the_stack() {
        let mut s = priest_with_fodder();
        let priest = s.battlefield_permanents_named(0, "Priest of Forgotten Gods")[0];
        let cards = hand(&s, 0).len();
        activate(&mut s, priest, 0);
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::ChooseTarget,
        );
        crate::support::play::choose(&mut s, |a| {
            matches!(a, managym::agent::action::Action::Decline { .. })
        });
        crate::support::play::select_cost_cards(&mut s);
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
        assert_eq!(
            managym::agent::observation::Observation::for_player(
                s.game(),
                managym::state::game_object::PlayerId(0)
            )
            .stack_objects
            .len(),
            1,
            "the ability is on the stack"
        );
        settle(&mut s);
        assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
        assert_eq!(hand(&s, 0).len(), cards + 1);
    }

    /// Ruling 2019-01-25: a targeted player with no creature to sacrifice still
    /// loses 2 life.
    #[test]
    fn a_target_without_creatures_still_loses_two_life() {
        let mut s = priest_with_fodder();
        let priest = s.battlefield_permanents_named(0, "Priest of Forgotten Gods")[0];
        let life = s.game().state.players[1].life;
        activate(&mut s, priest, 0);
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::ChooseTarget,
        );
        assert!(s.choose_target(managym::state::game_object::Target::Player(
            managym::state::game_object::PlayerId(1)
        )));
        settle(&mut s);
        assert_eq!(s.game().state.players[1].life, life - 2);
    }
}

mod judith {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle},
    };
    use managym::state::game_object::Target;

    const JUDITH: &str = "Judith, the Scourge Diva";

    #[test]
    fn other_creatures_get_plus_one_power_only() {
        let mut s = five_color_setup(&[JUDITH, "Gray Ogre"]);
        let judith = s.force_permanent_on_battlefield(0, JUDITH);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let rival = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let pt = |s: &crate::support::game::Scenario, id| {
            let view = s.game().characteristics(id);
            (view.power, view.toughness)
        };
        assert_eq!(pt(&s, judith), (2, 2));
        assert_eq!(pt(&s, ogre), (3, 2));
        assert_eq!(pt(&s, rival), (2, 2));
    }

    #[test]
    fn a_nontoken_creature_dying_pings_any_target() {
        let mut s = five_color_setup(&[JUDITH, "Gray Ogre", "Explosive Shot"]);
        s.force_permanent_on_battlefield(0, JUDITH);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Explosive Shot");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert_eq!(
            s.life(0) + s.life(1),
            39,
            "one point of damage reached a player"
        );
    }

    #[test]
    fn judith_dying_with_another_nontoken_creature_triggers_for_each() {
        let mut s = five_color_setup(&[JUDITH, "Gray Ogre", "Wrath of God"]);
        s.force_permanent_on_battlefield(0, JUDITH);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Wrath of God");
        crate::support::play::spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(
            s.life(0) + s.life(1),
            38,
            "one ping each for Judith and the Ogre"
        );
    }
    /// CR 704.3: state-based actions are checked together before any trigger is
    /// put on the stack, so the player at 0 life loses before Judith triggers.
    #[test]
    fn losing_at_zero_life_happens_before_judiths_trigger_goes_on_the_stack() {
        let mut s = five_color_setup(&[JUDITH, "Gray Ogre", "Arc Trail"]);
        s.force_permanent_on_battlefield(0, JUDITH);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.game_mut().state.players[0].life = 1;
        cast(&mut s, "Arc Trail");
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(0))));
        settle(&mut s);
        assert!(s.game().is_game_over());
        assert_eq!(s.life(1), 20, "Judith's ping never happened");
    }
}

fn bolt_castable_by_seat_1(s: &mut crate::support::game::Scenario, pool: &str) -> bool {
    use crate::support::{game::force_new_card_in_hand, play::castable};
    let bolt = force_new_card_in_hand(s, 1, "Lightning Bolt");
    s.set_player_mana_pool(1, pool);
    castable(s, bolt)
}

/// During its controller's turn an opponent's spell costs {1} more (CR 601.2f);
/// on the opponent's own turn it does not.
#[test]
fn tithe_taker_taxes_opponent_spells_only_during_its_controllers_turn() {
    use crate::support::game::{clear_summoning_sickness, five_color_unfunded_setup};
    let mut s = five_color_unfunded_setup(&["Tithe Taker", "Lightning Bolt"]);
    assert!(bolt_castable_by_seat_1_with_priority(&mut s, "R"));
    let taker = s.force_permanent_on_battlefield(0, "Tithe Taker");
    clear_summoning_sickness(&mut s, taker);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!bolt_castable_by_seat_1_with_priority(&mut s, "R"));
    assert!(bolt_castable_by_seat_1_with_priority(&mut s, "1R"));
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
    assert!(bolt_castable_by_seat_1(&mut s, "R"), "own turn is untaxed");
}

/// Oracle ruling: the tax is part of the total cost (CR 601.2f) and never
/// changes the spell's mana value.
#[test]
fn tithe_taker_tax_does_not_change_the_spells_mana_value() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup, force_new_card_in_hand},
        inspect::stack_spell_card,
        play::cast_card,
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_unfunded_setup(&["Tithe Taker", "Lightning Bolt"]);
    let taker = s.force_permanent_on_battlefield(0, "Tithe Taker");
    clear_summoning_sickness(&mut s, taker);
    s.game_mut().mana_payment[1] = managym::state::player::ManaPayment::Auto;
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.set_player_mana_pool(1, "1R");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    let card = stack_spell_card(&s, "Lightning Bolt");
    assert_eq!(s.game().state[card].mana_value_with_x(0), 1);
}

fn bolt_castable_by_seat_1_with_priority(
    s: &mut crate::support::game::Scenario,
    pool: &str,
) -> bool {
    s.pass_priority();
    let result = bolt_castable_by_seat_1(s, pool);
    result
}

/// Afterlife 1 (CR 702.135a): dying leaves a 1/1 white and black flying Spirit.
#[test]
fn tithe_taker_leaves_a_flying_spirit_when_it_dies() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, settle, spend_colorless},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Tithe Taker", "Lightning Bolt"]);
    let taker = s.force_permanent_on_battlefield(0, "Tithe Taker");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(taker)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Tithe Taker").is_empty());
    let spirits = s.battlefield_permanents_named(0, "Spirit Token");
    assert_eq!(spirits.len(), 1);
    let c = s.game().characteristics(spirits[0]);
    assert_eq!((c.power, c.toughness), (1, 1));
}

/// Blockers are declared simultaneously (CR 509.1), so a Spirit made by
/// afterlife when the Taker dies after blocks cannot block: no second
/// declare-blockers step opens, the Taker's attacker stays blocked (CR 506.4),
/// and the other attacker deals its damage to the defender unblocked.
#[test]
fn tithe_taker_dying_in_combat_leaves_a_spirit_that_is_not_blocking() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, force_new_card_in_hand},
        play::{attack_with_group, cast_card, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind, flow::turn::StepKind, state::game_object::Target,
    };
    let mut s = five_color_setup(&["Tithe Taker", "Gray Ogre", "Lightning Bolt"]);
    s.game_mut().skip_trivial = true;
    s.allow_priority_floats();
    let taker = s.force_permanent_on_battlefield(0, "Tithe Taker");
    let ogres = [
        s.force_permanent_on_battlefield(1, "Gray Ogre"),
        s.force_permanent_on_battlefield(1, "Gray Ogre"),
    ];
    for ogre in ogres {
        clear_summoning_sickness(&mut s, ogre);
    }
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &ogres);
    s.advance_to_active_step(1, StepKind::DeclareBlockers);
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.set_player_mana_pool(1, "R");
    let life = s.game().state.players[0].life;
    s.declare_block();
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(taker)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Tithe Taker").is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Spirit Token").len(), 1);
    assert_ne!(
        s.action_space().kind,
        ActionSpaceKind::DeclareBlocker,
        "no second declare-blockers step opens"
    );
    s.advance_to_active_step(1, StepKind::EndOfCombat);
    assert_eq!(
        s.game().state.players[0].life,
        life - 2,
        "the blocked Ogre stays blocked; only the unblocked Ogre connects"
    );
}

/// Tithe Taker taxes activated abilities an opponent activates during its
/// controller's turn, even ones that cost no mana (2019 ruling: {1} plus
/// non-mana costs), but never mana abilities (CR 605.1a) and never
/// triggered abilities (CR 603.2).
mod tithe_taker_ability_tax {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        play::{offers_ability, settle},
    };
    use managym::state::{game_object::PlayerId, mana::Mana, player::ManaPayment};

    #[test]
    fn a_free_activated_ability_costs_one_during_its_controllers_turn() {
        let mut s = five_color_unfunded_setup(&["Tithe Taker", "Mother of Runes"]);
        let taker = s.force_permanent_on_battlefield(0, "Tithe Taker");
        clear_summoning_sickness(&mut s, taker);
        let mother = s.force_permanent_on_battlefield(1, "Mother of Runes");
        clear_summoning_sickness(&mut s, mother);
        s.game_mut().mana_payment[1] = ManaPayment::Auto;
        s.pass_priority();
        s.set_player_mana_pool(1, "");
        assert!(!offers_ability(&mut s, mother, 0), "{{T}} alone is taxed");
        s.set_player_mana_pool(1, "1");
        assert!(offers_ability(&mut s, mother, 0), "{{1}} plus {{T}} pays");
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
        s.set_player_mana_pool(1, "");
        assert!(offers_ability(&mut s, mother, 0), "own turn is untaxed");
    }

    #[test]
    fn mana_abilities_stay_free() {
        let mut s = five_color_unfunded_setup(&["Tithe Taker", "Llanowar Elves"]);
        let taker = s.force_permanent_on_battlefield(0, "Tithe Taker");
        clear_summoning_sickness(&mut s, taker);
        let elves = s.force_permanent_on_battlefield(1, "Llanowar Elves");
        clear_summoning_sickness(&mut s, elves);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(s.game().producible_mana(PlayerId(1)), Mana::parse("G"));
    }

    #[test]
    fn an_opponents_triggered_ability_is_not_taxed() {
        use crate::support::game::{five_color_setup, force_new_card_in_hand};
        use crate::support::play::{cast_card, spend_colorless};
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&["Tithe Taker", "Lightning Bolt"]);
        let mine = s.force_permanent_on_battlefield(0, "Tithe Taker");
        let theirs = s.force_permanent_on_battlefield(1, "Tithe Taker");
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Permanent(theirs)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Tithe Taker").is_empty());
        assert_eq!(
            s.battlefield_permanents_named(1, "Spirit Token").len(),
            1,
            "afterlife triggered with no payment"
        );
        let _ = mine;
    }
}

/// Growth Spiral: draw a card, then may put a land from hand onto the battlefield.
mod growth_spiral {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, pay_rest, settle},
    };

    #[test]
    fn puts_a_land_from_hand_onto_the_battlefield() {
        let mut s = five_color_setup(&["Growth Spiral", "Forest"]);
        let before = s.battlefield_permanents_named(0, "Forest").len();
        let land = force_new_card_in_hand(&mut s, 0, "Forest");
        let spell = force_new_card_in_hand(&mut s, 0, "Growth Spiral");
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        crate::support::play::resolve_top(&mut s);
        crate::support::play::select_card(&mut s, land);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Forest").len(),
            before + 1
        );
    }

    /// Ruling 2019-01-25: it isn't a land play, so the turn's land drop stays.
    #[test]
    fn does_not_use_the_land_play() {
        let mut s = five_color_setup(&["Growth Spiral", "Forest"]);
        let land = force_new_card_in_hand(&mut s, 0, "Forest");
        let spell = force_new_card_in_hand(&mut s, 0, "Growth Spiral");
        let played = s.game().state.turn.lands_played;
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        crate::support::play::resolve_top(&mut s);
        crate::support::play::select_card(&mut s, land);
        settle(&mut s);
        assert_eq!(s.game().state.turn.lands_played, played);
    }
}

/// Frilled Mystic has flash and may counter a spell when it enters.
mod frilled_mystic {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, resolve_everything},
    };

    #[test]
    fn flashed_in_response_it_counters_the_spell() {
        let mut s = five_color_setup(&["Frilled Mystic", "Lightning Bolt"]);
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, bolt);
        crate::support::play::target_opponent(&mut s);
        let mystic = force_new_card_in_hand(&mut s, 0, "Frilled Mystic");
        cast_card(&mut s, mystic);
        resolve_everything(&mut s);
        assert_eq!(s.life(1), 20, "Lightning Bolt was countered");
    }
}

mod hydroid_krasis {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters, hand, permanent_named},
        play::{cast, choose_mode, settle, spend_colorless},
    };

    /// Ruling 2019-01-25: the cast trigger resolves before the spell, even
    /// if the spell is countered.
    #[test]
    fn cast_trigger_resolves_when_the_spell_is_countered() {
        use crate::support::{
            game::force_new_card_in_hand,
            inspect::{stack_spell_card, zone_of},
            play::pay_rest,
        };
        use managym::state::{game_object::Target, zone::ZoneType};
        let mut s = five_color_setup(&["Hydroid Krasis", "Counterspell"]);
        let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
        let krasis = cast(&mut s, "Hydroid Krasis");
        choose_mode(&mut s, 4);
        spend_colorless(&mut s);
        s.pass_priority();
        crate::support::play::cast_card(&mut s, counter);
        assert!(s.choose_target(Target::StackSpell(stack_spell_card(&s, "Hydroid Krasis"))));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, krasis), Some(ZoneType::Graveyard));
        s.assert_life(0, 22);
    }

    /// The cast trigger gains and draws half X rounded down, and the creature
    /// enters with X counters.
    #[test]
    fn cast_trigger_halves_x_rounding_down() {
        for (x, half) in [(4, 2), (5, 2)] {
            let mut s = five_color_setup(&["Hydroid Krasis"]);
            cast(&mut s, "Hydroid Krasis");
            choose_mode(&mut s, x);
            spend_colorless(&mut s);
            let before = hand(&s, 0).len();
            settle(&mut s);
            s.assert_life(0, 20 + half);
            assert_eq!(hand(&s, 0).len(), before + half as usize, "X={x}");
            assert_eq!(
                counters(&s, permanent_named(&s, "Hydroid Krasis")),
                x as i32
            );
        }
    }
}
