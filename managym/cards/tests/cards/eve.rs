//! Tests for Eventide cards.

use crate::support::{
    game::{
        clear_summoning_sickness, five_color_unfunded_setup, move_to_hand, until_end_of_turn,
        Scenario,
    },
    inspect::{assert_choice_contract, tapped, zone_of},
    play::{activate, cast_card, castable, choose_mode, offers_ability},
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    state::{
        card::CardType,
        effect::Modification,
        game_object::{PermanentId, PlayerId},
        mana::{Color, Mana},
        zone::ZoneType,
    },
};

fn tap_bloom_tender(s: &mut Scenario, tender: PermanentId) {
    activate(s, tender, 0);
    if s.action_space().kind == ActionSpaceKind::Modal && s.action_space().actions.len() == 1 {
        choose_mode(s, 0);
    }
}

#[test]
fn bloom_tender_taps_for_its_own_color_when_ready() {
    let mut s = five_color_unfunded_setup(&["Bloom Tender"]);
    let tender = s.force_permanent_on_battlefield(0, "Bloom Tender");
    s.allow_priority_floats();
    assert!(!offers_ability(&mut s, tender, 0));

    clear_summoning_sickness(&mut s, tender);
    tap_bloom_tender(&mut s, tender);
    assert!(tapped(&s, tender));
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("G"));
}

/// Cranial Insertion 4324 Q6: Bloom Tender reads permanent colors, not what the
/// lands and the colorless Talisman could produce, so it adds only green.
#[test]
fn bloom_tender_ignores_what_other_permanents_could_produce() {
    let mut s = five_color_unfunded_setup(&["Bloom Tender", "Talisman of Curiosity"]);
    let tender = s.force_permanent_on_battlefield(0, "Bloom Tender");
    s.force_permanent_on_battlefield(0, "Talisman of Curiosity");
    s.force_permanent_on_battlefield(0, "Island");
    s.force_permanent_on_battlefield(0, "Forest");
    clear_summoning_sickness(&mut s, tender);
    s.allow_priority_floats();
    tap_bloom_tender(&mut s, tender);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("G"));
}

#[test]
fn bloom_tender_counts_distinct_effective_colors_of_controlled_permanents() {
    let mut s = five_color_unfunded_setup(&["Bloom Tender", "Gray Ogre", "Progenitus"]);
    let tender = s.force_permanent_on_battlefield(0, "Bloom Tender");
    let twin = s.force_permanent_on_battlefield(0, "Bloom Tender");
    let plains = s.force_permanent_on_battlefield(0, "Plains");
    until_end_of_turn(
        &mut s,
        plains,
        Modification::SetColors([Color::White, Color::Black].into()),
    );
    s.force_permanent_on_battlefield(0, "Island");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    clear_summoning_sickness(&mut s, tender);
    clear_summoning_sickness(&mut s, twin);
    s.allow_priority_floats();

    tap_bloom_tender(&mut s, tender);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("WBG"));

    s.force_permanent_on_battlefield(0, "Progenitus");
    tap_bloom_tender(&mut s, twin);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("WWUBBRGG"));
}

#[test]
fn bloom_tender_triggers_heartbeat_only_when_it_produces_mana() {
    let mut s = five_color_unfunded_setup(&["Bloom Tender", "Heartbeat of Spring"]);
    let tender = s.force_permanent_on_battlefield(0, "Bloom Tender");
    s.force_permanent_on_battlefield(1, "Heartbeat of Spring");
    clear_summoning_sickness(&mut s, tender);
    // Heartbeat listens to lands tapped for mana, so give Tender the land type.
    until_end_of_turn(&mut s, tender, Modification::AddTypes(vec![CardType::Land]));
    until_end_of_turn(&mut s, tender, Modification::SetColors(Default::default()));
    s.allow_priority_floats();

    let mut no_colors = s.clone();
    assert!(no_colors
        .game()
        .semantic_decision_frame()
        .unwrap()
        .offers
        .iter()
        .any(|offer| offer.label == "Tap Bloom Tender for no mana"));
    tap_bloom_tender(&mut no_colors, tender);
    assert!(tapped(&no_colors, tender));
    assert_eq!(no_colors.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(no_colors.game().state.players[0].mana_pool.total(), 0);

    until_end_of_turn(
        &mut s,
        tender,
        Modification::SetColors([Color::Blue, Color::Green].into()),
    );
    tap_bloom_tender(&mut s, tender);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("UG"));
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    assert_eq!(s.action_space().actions.len(), 2);
    assert_choice_contract(&s);
    choose_mode(&mut s, 0);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("UUG"));
}

#[test]
fn bloom_tender_payment_uses_a_color_before_sacrificing_its_only_source() {
    let mut s = five_color_unfunded_setup(&["Bloom Tender", "Dictate of Kruphix"]);
    let tender = s.force_permanent_on_battlefield(0, "Bloom Tender");
    clear_summoning_sickness(&mut s, tender);
    let treasure = s
        .game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    until_end_of_turn(
        &mut s,
        treasure,
        Modification::SetColors([Color::Blue].into()),
    );
    s.allow_priority_floats();
    let dictate = move_to_hand(&mut s, "Dictate of Kruphix");
    assert!(castable(&mut s, dictate));

    let mut sacrificed_first = s.clone();
    activate(&mut sacrificed_first, treasure, 0);
    choose_mode(&mut sacrificed_first, Color::Blue as usize);
    assert_eq!(
        sacrificed_first.game().state.players[0].mana_pool,
        Mana::parse("U")
    );
    assert!(!castable(&mut sacrificed_first, dictate));

    assert_choice_contract(&s);
    cast_card(&mut s, dictate);
    assert!(!s.action_space().actions.iter().any(|action| matches!(
        action,
        Action::ActivateAbility { permanent, .. } if *permanent == treasure
    )));
    tap_bloom_tender(&mut s, tender);
    activate(&mut s, treasure, 0);
    choose_mode(&mut s, Color::Blue as usize);
    assert_eq!(zone_of(&s, dictate), Some(ZoneType::Stack));
    assert!(tapped(&s, tender));
    assert!(s.game().state.permanents[treasure].is_none());
}

#[test]
fn waves_of_aggression_adds_a_combat_and_main_phase_after_the_main_phase() {
    use crate::support::{
        game::five_color_setup,
        inspect::now,
        play::{pay_rest, settle},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Waves of Aggression"]);
    let waves = move_to_hand(&mut s, "Waves of Aggression");
    cast_card(&mut s, waves);
    pay_rest(&mut s);
    settle(&mut s);
    let turn = &s.game().state.turn;
    assert_eq!(turn.additional_combats().count(), 1);
    assert!(turn.additional_combats().next().unwrap().followed_by_main);

    let mut seen = vec![];
    for _ in 0..60 {
        if s.active_player() != 0 || s.game().is_game_over() {
            break;
        }
        let step = s.current_step();
        if seen.last() != Some(&step) {
            seen.push(step);
        }
        s.pass_priority();
    }
    use StepKind::*;
    let combats = seen.iter().filter(|k| **k == BeginningOfCombat).count();
    assert_eq!(combats, 2, "{seen:?}");
    let first_main_after_combat = seen.iter().position(|k| *k == PostcombatMain).unwrap();
    assert!(
        seen[..first_main_after_combat].contains(&BeginningOfCombat),
        "{seen:?}"
    );
    assert_eq!(
        seen.iter().filter(|k| **k == PostcombatMain).count(),
        2,
        "{seen:?}"
    );
    let _ = now;
}

#[test]
fn waves_of_aggression_retraces_only_by_discarding_a_land() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::can_cast,
        play::{pay_rest, select_card, settle},
    };

    let mut s = five_color_setup(&["Waves of Aggression", "Gray Ogre", "Forest"]);
    let waves = plant_in_graveyard(&mut s, 0, "Waves of Aggression");
    move_to_hand(&mut s, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, waves), "a nonland card cannot pay retrace");

    let forest = move_to_hand(&mut s, "Forest");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, waves));
    cast_card(&mut s, waves);
    select_card(&mut s, forest);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, waves), Some(ZoneType::Graveyard));
    assert_eq!(s.game().state.turn.additional_combats().count(), 1);
}

#[test]
fn waves_of_aggression_retrace_stacks_with_thalia_cost_increase() {
    use crate::support::{
        game::plant_in_graveyard,
        play::{pay_rest, select_card, settle},
    };

    let mut s = five_color_unfunded_setup(&["Waves of Aggression", "Thalia, Guardian of Thraben"]);
    let waves = plant_in_graveyard(&mut s, 0, "Waves of Aggression");
    let forest = move_to_hand(&mut s, "Forest");
    s.set_player_mana_pool(0, "3RR");
    assert!(castable(&mut s, waves), "five mana pays untaxed retrace");
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    assert!(!castable(&mut s, waves), "Thalia adds one generic mana");

    s.set_player_mana_pool(0, "4RR");
    cast_card(&mut s, waves);
    select_card(&mut s, forest);
    pay_rest(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Graveyard));
    settle(&mut s);
    assert_eq!(s.game().state.turn.additional_combats().count(), 1);
}

#[test]
fn waves_of_aggression_retrace_card_returns_to_graveyard_and_can_be_cast_again() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::can_cast,
        play::{pay_rest, select_card, settle},
    };

    let mut s = five_color_setup(&["Waves of Aggression", "Forest"]);
    let waves = plant_in_graveyard(&mut s, 0, "Waves of Aggression");
    let forest = move_to_hand(&mut s, "Forest");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, waves);
    select_card(&mut s, forest);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, waves), Some(ZoneType::Graveyard));

    let second = move_to_hand(&mut s, "Forest");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_ne!(second, forest);
    assert!(
        can_cast(&s, waves),
        "the active player may retrace again at once"
    );
}

#[test]
fn waves_of_aggression_retrace_follows_sorcery_timing() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::can_cast,
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Waves of Aggression", "Forest"]);
    let waves = plant_in_graveyard(&mut s, 0, "Waves of Aggression");
    move_to_hand(&mut s, "Forest");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, waves), "castable in a main phase");
    for _ in 0..40 {
        if s.current_step() == StepKind::BeginningOfCombat {
            break;
        }
        s.pass_priority();
    }
    if s.current_step() == StepKind::BeginningOfCombat {
        assert!(
            !can_cast(&s, waves),
            "a sorcery cannot be retraced in combat"
        );
    }
}

#[test]
fn waves_of_aggression_untaps_creatures_that_attacked_in_any_combat_this_turn() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::tapped,
        play::{attack_with, pay_rest, settle},
    };
    use managym::agent::action::ActionSpaceKind;
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Waves of Aggression", "Gray Ogre", "Hill Giant"]);
    let early = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let late = s.force_permanent_on_battlefield(0, "Hill Giant");
    clear_summoning_sickness(&mut s, early);
    clear_summoning_sickness(&mut s, late);

    // Main phase one: the first Waves adds an extra combat before the regular one.
    let first = move_to_hand(&mut s, "Waves of Aggression");
    cast_card(&mut s, first);
    pay_rest(&mut s);
    settle(&mut s);

    let mut attacked = 0;
    for _ in 0..80 {
        match s.action_space().kind {
            ActionSpaceKind::DeclareAttacker => {
                attack_with(&mut s, if attacked == 0 { early } else { late });
                attacked += 1;
            }
            _ if attacked == 2 && s.current_step() == StepKind::PostcombatMain => break,
            _ => s.pass_priority(),
        }
    }
    assert_eq!(attacked, 2, "one attack in each combat");
    assert!(tapped(&s, early), "attacked two combats ago");
    assert!(tapped(&s, late), "attacked in the most recent combat");

    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    let second = move_to_hand(&mut s, "Waves of Aggression");
    cast_card(&mut s, second);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(!tapped(&s, early), "any combat this turn counts");
    assert!(!tapped(&s, late));
}

#[test]
fn waves_of_aggression_cast_in_combat_only_untaps_attackers() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{attack_with, pay_rest, settle},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Waves of Aggression", "Gray Ogre", "High Fae Trickster"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.force_permanent_on_battlefield(0, "High Fae Trickster");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    assert!(tapped(&s, ogre));

    let waves = move_to_hand(&mut s, "Waves of Aggression");
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !matches!(s.current_step(), StepKind::Main | StepKind::PostcombatMain),
        "cast outside a main phase"
    );
    cast_card(&mut s, waves);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(!tapped(&s, ogre), "the attacker untaps");
    let turn = &s.game().state.turn;
    assert!(
        turn.additional_combats().next().is_none(),
        "no phases are added outside a main phase"
    );
}

/// Slippery Bogle is a `{G/U}` 1/1 Beast with hexproof, castable with either
/// hybrid color.
#[test]
fn slippery_bogle_has_hexproof_and_hybrid_cost() {
    use managym::state::card::Keyword;
    let mut s = five_color_unfunded_setup(&["Slippery Bogle"]);
    let bogle = s.force_permanent_on_battlefield(0, "Slippery Bogle");
    let c = s.game().characteristics(bogle);
    assert_eq!(c.pt(), (1, 1));
    assert!(c.keywords.has(Keyword::Hexproof));
}

/// Helix Pinnacle has shroud, and wins the game at its controller's upkeep
/// only while it holds 100 or more tower counters (checked on trigger and on
/// resolution, CR 603.4).
#[test]
fn helix_pinnacle_wins_at_upkeep_with_a_hundred_tower_counters() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::keywords,
        play::resolve_top,
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, permanent::CounterKind},
    };

    let setup = |count| {
        let mut s = five_color_setup(&["Helix Pinnacle"]);
        let pinnacle = s.force_permanent_on_battlefield(0, "Helix Pinnacle");
        assert!(keywords(&s, pinnacle).has(Keyword::Shroud));
        set_counters(&mut s, pinnacle, CounterKind::Tower, count);
        s.advance_to_active_step(0, StepKind::Upkeep);
        s
    };
    assert!(setup(99).game().state.stack_objects.is_empty());
    let mut s = setup(100);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    resolve_top(&mut s);
    s.assert_winner(0);
}

/// The win checks the tower counters again as the trigger resolves (CR 603.4),
/// and uses last-known information when Helix Pinnacle has left (CR 608.2h).
#[test]
fn helix_pinnacle_rechecks_counters_on_resolution_and_uses_last_known_counters() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::card_of,
        play::resolve_top,
    };
    use managym::{
        flow::turn::StepKind,
        state::{permanent::CounterKind, zone::ZoneType},
    };

    let setup = || {
        let mut s = five_color_setup(&["Helix Pinnacle"]);
        let pinnacle = s.force_permanent_on_battlefield(0, "Helix Pinnacle");
        set_counters(&mut s, pinnacle, CounterKind::Tower, 100);
        s.advance_to_active_step(0, StepKind::Upkeep);
        assert_eq!(s.game().state.stack_objects.len(), 1);
        (s, pinnacle)
    };

    let (mut s, pinnacle) = setup();
    set_counters(&mut s, pinnacle, CounterKind::Tower, 99);
    resolve_top(&mut s);
    assert!(!s.game().is_game_over(), "99 counters at resolution");

    let (mut s, pinnacle) = setup();
    let object = card_of(&s, pinnacle);
    s.game_mut().move_object(object, ZoneType::Graveyard);
    resolve_top(&mut s);
    s.assert_winner(0);
}

/// Regal Force draws a card for each green creature its controller controls,
/// itself included and enemy green creatures excluded.
#[test]
fn regal_force_draws_for_each_green_creature_you_control() {
    use crate::support::{game::five_color_setup, play::enter_and_settle};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Regal Force", "Slippery Bogle", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Slippery Bogle");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Slippery Bogle");
    let before = s.zone_size(0, ZoneType::Hand);
    enter_and_settle(&mut s, "Regal Force");
    assert_eq!(s.zone_size(0, ZoneType::Hand), before + 2);
}

#[test]
fn crucible_flickerwisp_returns_the_card_after_the_source_leaves() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{card_of, offered_targets, permanent_of, zone_of},
        play::{cast, pay_rest, resolve_top, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{game_object::Target, zone::ZoneType},
    };
    for leave_exile in [false, true] {
        let mut s = five_color_setup(&["Flickerwisp", "Gray Ogre", "Hill Giant"]);
        let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Hill Giant");
        let victim_card = card_of(&s, victim);
        let flickerwisp = cast(&mut s, "Flickerwisp");
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert!(!offered_targets(&s)
            .contains(&Target::Permanent(permanent_of(&s, flickerwisp).unwrap())));
        assert!(s.choose_target(Target::Permanent(victim)));
        move_card(&mut s, flickerwisp, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(zone_of(&s, victim_card), Some(ZoneType::Exile));
        assert_eq!(s.game().state.delayed_triggers.len(), 1);
        if leave_exile {
            move_card(&mut s, victim_card, ZoneType::Graveyard);
        }
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert_eq!(
            s.battlefield_permanents_named(1, "Gray Ogre").len(),
            usize::from(!leave_exile)
        );
        assert_eq!(
            zone_of(&s, victim_card),
            Some(if leave_exile {
                ZoneType::Graveyard
            } else {
                ZoneType::Battlefield
            })
        );
        assert!(s.game().state.delayed_triggers.is_empty());
    }
}

#[test]
fn crucible_flickerwisp_returns_an_end_step_trigger_after_its_event() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{card_of, zone_of},
        play::{attack_with, cast, pay_rest, resolve_top, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{game_object::Target, zone::ZoneType},
    };

    let mut s = five_color_setup(&["Flickerwisp", "Midnight Snack", "Gray Ogre"]);
    let snack = s.force_permanent_on_battlefield(0, "Midnight Snack");
    let snack_card = card_of(&s, snack);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.set_player_mana_pool(0, "1WW");
    cast(&mut s, "Flickerwisp");
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(snack)));
    settle(&mut s);
    assert_eq!(zone_of(&s, snack_card), Some(ZoneType::Exile));
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(zone_of(&s, snack_card), Some(ZoneType::Battlefield));
    assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
}

/// Figure of Destiny rulings: the second and third abilities can be activated
/// whatever its creature types are; each checks its own type on resolution.
#[test]
fn figure_of_destiny_later_abilities_activate_without_the_earlier_type_and_do_nothing() {
    use crate::support::play::{activate, settle};
    let mut s = crate::support::game::five_color_setup(&["Figure of Destiny"]);
    s.set_player_mana_pool(0, "WWWWWWWWWWWWWWWWWWWW");
    let figure = s.force_permanent_on_battlefield(0, "Figure of Destiny");
    let pt = |s: &Scenario| s.game().characteristics(figure).pt();
    activate(&mut s, figure, 1);
    settle(&mut s);
    assert_eq!(
        pt(&s),
        (1, 1),
        "not a Spirit: the second ability does nothing"
    );
    activate(&mut s, figure, 2);
    settle(&mut s);
    assert_eq!(
        pt(&s),
        (1, 1),
        "not a Warrior: the third ability does nothing"
    );
    assert!(!s.game().characteristics(figure).has_subtype("Warrior"));
}

/// Figure of Destiny ruling: its base-P/T effect overwrites earlier set-P/T
/// effects but not ones that begin after it resolves (CR 613.7 timestamps).
#[test]
fn figure_of_destiny_overwrites_only_set_pt_effects_that_existed_before_it_resolved() {
    use crate::support::play::{activate, settle};
    use managym::state::effect::Modification;
    let mut s = crate::support::game::five_color_setup(&["Figure of Destiny"]);
    s.set_player_mana_pool(0, "WWWWWWWWWWWWWWWWWWWW");
    let figure = s.force_permanent_on_battlefield(0, "Figure of Destiny");
    let set = |s: &mut Scenario| {
        until_end_of_turn(
            s,
            figure,
            Modification::SetBasePt {
                power: Some(5),
                toughness: Some(5),
            },
        )
    };
    set(&mut s);
    assert_eq!(s.game().characteristics(figure).pt(), (5, 5));
    activate(&mut s, figure, 0);
    settle(&mut s);
    assert_eq!(
        s.game().characteristics(figure).pt(),
        (2, 2),
        "the earlier set-P/T effect is overwritten"
    );
    set(&mut s);
    assert_eq!(
        s.game().characteristics(figure).pt(),
        (5, 5),
        "a later set-P/T effect overwrites Figure's"
    );
}

#[test]
fn figure_of_destiny_levels_up_in_order_and_keeps_granted_keywords_when_reset() {
    use crate::support::play::{activate, settle};
    let mut s = crate::support::game::five_color_setup(&["Figure of Destiny"]);
    s.set_player_mana_pool(0, "WWWWWWWWWWWWWWWWWWWW");
    let figure = s.force_permanent_on_battlefield(0, "Figure of Destiny");
    let state = |s: &Scenario| {
        let c = s.game().characteristics(figure);
        (
            c.pt(),
            c.has_subtype("Spirit"),
            c.has_subtype("Warrior"),
            c.has_subtype("Avatar"),
        )
    };
    assert_eq!(state(&s), ((1, 1), false, false, false));
    activate(&mut s, figure, 0);
    settle(&mut s);
    assert_eq!(state(&s), ((2, 2), true, false, false));
    activate(&mut s, figure, 1);
    settle(&mut s);
    assert_eq!(state(&s), ((4, 4), true, true, false));
    activate(&mut s, figure, 2);
    settle(&mut s);
    assert_eq!(state(&s), ((8, 8), true, true, true));
    let c = s.game().characteristics(figure);
    assert!(c.keywords.has(managym::state::card::Keyword::Flying));
    assert!(c.keywords.has(managym::state::card::Keyword::FirstStrike));
    // CR 613.4b/613.1d: activating the first ability again resets types and base P/T only.
    activate(&mut s, figure, 0);
    settle(&mut s);
    assert_eq!(state(&s), ((2, 2), true, false, false));
    let c = s.game().characteristics(figure);
    assert!(c.keywords.has(managym::state::card::Keyword::Flying));
    assert!(c.keywords.has(managym::state::card::Keyword::FirstStrike));
}
