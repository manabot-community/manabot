//! Tests for cards filed in `src/mkm.rs`, in card order.

use crate::support::game::{
    five_color_setup, inject_ability, move_card, move_from_library, set_counters,
    until_end_of_turn, Scenario,
};
use crate::support::inspect::{permanent_of, zone_of};
use crate::support::{
    game::{put_onto_battlefield, ur_lessons_setup},
    inspect::{card_of, counters, now, offered_cards, visible_permanent},
    play::{activate, cast_owned, choose, pass_until, pay_rest, resolve_top, select_card, settle},
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::StepKind,
    state::{
        ability::{
            Ability, Effect, Modes, ObjectSelector, Program, TriggerCondition, TriggerSubject,
        },
        effect::Modification,
        game_object::{ObjectId, PlayerId, Target},
        permanent::CounterKind,
        player::ManaPayment,
        zone::ZoneType,
    },
};

#[test]
fn proft_etb_draw_and_combat_counts_at_resolution() {
    let mut s = ur_lessons_setup();
    put_onto_battlefield(&mut s, 0, "Island");
    put_onto_battlefield(&mut s, 0, "Island");
    let gran = put_onto_battlefield(&mut s, 0, "Gran-Gran");
    s.game_mut().draw_cards(PlayerId(0), 1);
    let object = cast_owned(&mut s, "Proft's Eidetic Memory");
    let before = s.zone_size(0, ZoneType::Hand);
    resolve_top(&mut s); // permanent enters, ETB on stack
    assert_eq!(zone_of(&s, object), Some(ZoneType::Battlefield));
    resolve_top(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(gran)));
    // Further draws in response count when the ability resolves (CR 608.2h).
    s.game_mut().draw_cards(PlayerId(0), 2);
    resolve_top(&mut s);
    assert_eq!(counters(&s, gran), 3);
    s.game_mut().draw_cards(PlayerId(0), 1);
    assert_eq!(
        counters(&s, gran),
        3,
        "the count does not track later draws"
    );
}

#[test]
fn proft_combat_requires_two_draws_and_own_turn() {
    for draws in [0, 1] {
        let mut s = ur_lessons_setup();
        put_onto_battlefield(&mut s, 0, "Proft's Eidetic Memory");
        put_onto_battlefield(&mut s, 0, "Gran-Gran");
        s.pass_priority();
        resolve_top(&mut s); // ETB
        s.game_mut().state.turn.history[0].cards_drawn = draws;
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert!(s.game().state.stack_objects.is_empty());
    }
    let mut s = ur_lessons_setup();
    put_onto_battlefield(&mut s, 1, "Proft's Eidetic Memory");
    put_onto_battlefield(&mut s, 1, "Gran-Gran");
    s.pass_priority();
    resolve_top(&mut s);
    s.game_mut().state.turn.history[1].cards_drawn = 3;
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    assert!(s.game().state.stack_objects.is_empty());
}

#[test]
fn proft_hand_limit_only_while_controlled_and_legend_rule_for_both_card_types() {
    for name in ["Gran-Gran", "Proft's Eidetic Memory"] {
        let mut s = ur_lessons_setup();
        let first = put_onto_battlefield(&mut s, 0, name);
        let second = put_onto_battlefield(&mut s, 0, name);
        let first_card = card_of(&s, first);
        let second_card = card_of(&s, second);
        s.pass_priority();
        assert_eq!(s.action_space().kind, ActionSpaceKind::LegendRule);
        let index = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::SelectCard { object, .. } if *object == second_card))
            .unwrap();
        s.step_action(index);
        assert_eq!(zone_of(&s, first_card), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, second_card), Some(ZoneType::Battlefield));
    }
    let mut s = ur_lessons_setup();
    let proft = put_onto_battlefield(&mut s, 0, "Proft's Eidetic Memory");
    s.pass_priority();
    resolve_top(&mut s);
    s.game_mut().draw_cards(PlayerId(0), 5);
    let before = s.zone_size(0, ZoneType::Hand);
    assert!(before > 7);
    s.advance_to_active_step(0, StepKind::End);
    resolve_top(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), before);
    let object = card_of(&s, proft);
    move_card(&mut s, object, ZoneType::Hand);
    s.advance_to_active_step(0, StepKind::End);
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Discard);
    while s.action_space().kind == ActionSpaceKind::Discard {
        s.step_action(0);
    }
    assert_eq!(s.zone_size(0, ZoneType::Hand), 7);
}

#[test]
fn proft_has_no_effect_if_its_only_target_leaves() {
    let mut s = ur_lessons_setup();
    put_onto_battlefield(&mut s, 0, "Proft's Eidetic Memory");
    let gran = put_onto_battlefield(&mut s, 0, "Gran-Gran");
    s.pass_priority();
    resolve_top(&mut s);
    s.game_mut().state.turn.history[0].cards_drawn = 3;
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    assert!(s.choose_target(Target::Permanent(gran)));
    let object = card_of(&s, gran);
    let object = move_card(&mut s, object, ZoneType::Hand);
    let object = move_card(&mut s, object, ZoneType::Battlefield);
    let new = permanent_of(&s, object).unwrap();
    resolve_top(&mut s);
    assert_eq!(counters(&s, new), 0);
}

#[test]
fn foundations_spell_make_your_move() {
    use managym::state::zone::ZoneType;
    crate::check_targeted_removal(
        "Make Your Move",
        "Craw Wurm",
        "Gray Ogre",
        ZoneType::Graveyard,
    );
}

/// Warleader's Call pumps your creatures and pings each opponent once per
/// creature of yours that enters; an opponent's creature entering does not.
#[test]
fn warleaders_call_pumps_and_pings_once_per_entering_creature() {
    use crate::support::{
        game::five_color_setup,
        play::{enter_and_settle, settle},
    };
    let mut s = five_color_setup(&["Warleader's Call", "Gray Ogre", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Warleader's Call");
    let ogre = enter_and_settle(&mut s, "Gray Ogre");
    settle(&mut s);
    s.assert_life(1, 19);
    let ogre = permanent_of(&s, ogre).unwrap();
    assert_eq!(s.game().characteristics(ogre).pt(), (3, 3));
    s.advance_to_active_step(1, StepKind::Main);
    let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
    assert_eq!(s.game().characteristics(theirs).pt(), (3, 3));
    s.assert_life(0, 20);
    s.assert_life(1, 19);
}

/// Warleader's Call pings once for each creature of yours that enters, even
/// simultaneously (Dragon Fodder's two Goblins), and an opposing creature
/// entering through the real zone-change path does not.
#[test]
fn warleaders_call_counts_simultaneous_entries_and_ignores_opposing_ones() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, move_and_settle, settle, spend_colorless},
    };
    let mut s = five_color_setup(&["Warleader's Call", "Dragon Fodder", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Warleader's Call");
    let fodder = force_new_card_in_hand(&mut s, 0, "Dragon Fodder");
    s.set_player_mana_pool(0, "1R");
    cast_card(&mut s, fodder);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Goblin Token").len(), 2);
    s.assert_life(1, 18);
    s.assert_life(0, 20);

    let giant = force_new_card_in_hand(&mut s, 1, "Hill Giant");
    move_and_settle(&mut s, giant, ZoneType::Battlefield);
    s.assert_life(0, 20);
    s.assert_life(1, 18);
}

/// Escape Tunnel's first ability fetches a basic land onto the battlefield
/// tapped, at the cost of the Tunnel itself.
#[test]
fn escape_tunnel_fetches_a_tapped_basic_land() {
    let mut s = five_color_setup(&["Escape Tunnel"]);
    let tunnel = s.force_permanent_on_battlefield(0, "Escape Tunnel");
    let before = s.battlefield_permanents_named(0, "Forest").len();
    activate(&mut s, tunnel, 0);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    settle(&mut s);
    assert!(s.game().state.permanents[tunnel].is_none(), "sacrificed");
    let lands = s
        .game()
        .state
        .permanents
        .iter()
        .flatten()
        .filter(|p| p.controller == PlayerId(0) && p.tapped)
        .count();
    assert!(lands >= 1, "the fetched land entered tapped");
    assert!(s.battlefield_permanents_named(0, "Forest").len() >= before);
}

/// Escape Tunnel's second ability needs power 2 or less on resolution: a
/// target pumped past 2 in response is not made unblockable.
#[test]
fn escape_tunnel_unblockable_checks_power_on_resolution() {
    for pump in [false, true] {
        let mut s = five_color_setup(&["Escape Tunnel", "Gray Ogre"]);
        let tunnel = s.force_permanent_on_battlefield(0, "Escape Tunnel");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        activate(&mut s, tunnel, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        if pump {
            set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
        }
        settle(&mut s);
        let blockable = !s.game().cant_be_blocked(ogre);
        assert_eq!(blockable, pump, "pumped {pump}");
    }
}

#[test]
fn undercity_sewers_enters_tapped_surveils_and_taps_for_blue_or_black() {
    use crate::support::{inspect::tapped, play::play_and_settle};
    let mut s = five_color_setup(&["Undercity Sewers"]);
    play_and_settle(&mut s, "Undercity Sewers");
    let sewers = crate::support::inspect::permanent_named(&s, "Undercity Sewers");
    assert!(tapped(&s, sewers), "This land enters tapped");
    crate::assert_surveil_one(&mut s);
    crate::support::play::tapped_dual_land_pays_either_color("Undercity Sewers", "UB", |s, _| {
        crate::support::play::settle(s)
    });
}

#[test]
fn deduce_draws_then_investigates() {
    let mut s = five_color_setup(&["Deduce"]);
    let before = s.zone_size(0, ZoneType::Hand);
    cast_owned(&mut s, "Deduce");
    crate::support::play::spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
}

#[test]
fn pick_your_poison_flying_mode_only_takes_a_flyer() {
    use crate::support::play::{choose_mode, spend_colorless};
    let mut s = five_color_setup(&["Pick Your Poison", "Gray Ogre", "Wind Drake"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Wind Drake");
    cast_owned(&mut s, "Pick Your Poison");
    choose_mode(&mut s, 2);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Wind Drake").is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

#[test]
fn leyline_of_the_guildpact_adds_basic_types_without_replacing_land_characteristics() {
    let leyline = "Leyline of the Guildpact";
    let land_name = "Minamo, School at Water's Edge";
    let mut s = crate::support::game::five_color_unfunded_setup(&[
        leyline,
        land_name,
        "Gray Ogre",
        "Lightning Bolt",
    ]);
    let land = s.force_permanent_on_battlefield(0, land_name);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let other_land = s.force_permanent_on_battlefield(1, land_name);
    let before = s.game().characteristics(land);
    let before_activations = before.activated_abilities.len();
    assert!(before.subtypes.is_empty());
    s.force_permanent_on_battlefield(0, leyline);
    let after = s.game().characteristics(land);
    for subtype in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
        assert!(after.subtypes.iter().any(|value| value == subtype));
    }
    assert_eq!(after.activated_abilities.len(), before_activations + 1);
    assert_eq!(after.name, land_name);
    assert!(after.is_legendary);
    assert_eq!(
        s.game().state[card_of(&s, land)].supertypes,
        s.game().state[card_of(&s, other_land)].supertypes
    );
    assert!(s.game().characteristics(other_land).subtypes.is_empty());
    assert_eq!(s.game().characteristics(ogre).colors.len(), 5);

    s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
    cast_owned(&mut s, "Lightning Bolt");
    crate::support::play::target_opponent(&mut s);
    settle(&mut s);
    assert_eq!(s.life(1), 17);
    assert!(crate::support::inspect::tapped(&s, land));
}

/// Magus of the Moon has the same land-type setting ability as Blood Moon.
#[test]
fn guildpact_basic_land_types_follow_same_layer_timestamp_order() {
    let leyline = "Leyline of the Guildpact";
    let magus = "Magus of the Moon";
    let land_name = "Minamo, School at Water's Edge";
    for guildpact_first in [true, false] {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            leyline,
            magus,
            land_name,
            "Lightning Bolt",
            "Giant Growth",
        ]);
        let land = s.force_permanent_on_battlefield(0, land_name);
        if guildpact_first {
            s.force_permanent_on_battlefield(0, leyline);
            s.force_permanent_on_battlefield(1, magus);
        } else {
            s.force_permanent_on_battlefield(1, magus);
            s.force_permanent_on_battlefield(0, leyline);
        }
        let view = s.game().characteristics(land);
        assert!(view.abilities_lost);
        assert!(view.subtypes.iter().any(|subtype| subtype == "Mountain"));
        for subtype in ["Plains", "Island", "Swamp", "Forest"] {
            assert_eq!(
                view.subtypes.iter().any(|value| value == subtype),
                !guildpact_first
            );
        }
        let green_spell = crate::support::game::move_to_hand(&mut s, "Giant Growth");
        assert_eq!(
            crate::support::inspect::can_cast(&s, green_spell),
            !guildpact_first
        );
        s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
        cast_owned(&mut s, "Lightning Bolt");
        crate::support::play::target_opponent(&mut s);
        settle(&mut s);
        assert_eq!(s.life(1), 17);
        assert!(crate::support::inspect::tapped(&s, land));
    }
}

#[test]
fn krenko_triggers_for_artifacts_that_die_with_him_including_opponents_tokens() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{keywords, now},
        play::{cast_card, choose_mode},
    };
    use managym::state::card::Keyword;
    let mut s = five_color_unfunded_setup(&[
        "Krenko, Baron of Tin Street",
        "Walking Ballista",
        "Brotherhood's End",
        "Marionette Apprentice",
    ]);
    s.advance_to_active_step(1, StepKind::Main);
    let apprentice = force_new_card_in_hand(&mut s, 1, "Marionette Apprentice");
    s.set_player_mana_pool(1, "1B");
    cast_card(&mut s, apprentice);
    resolve_top(&mut s);
    resolve_top(&mut s);
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Servo Token").len(), 1);

    s.advance_to_active_step(0, StepKind::Main);
    let krenko = s.force_permanent_on_battlefield(0, "Krenko, Baron of Tin Street");
    let krenko = card_of(&s, krenko);
    let ballista = s.force_permanent_on_battlefield(0, "Walking Ballista");
    set_counters(&mut s, ballista, CounterKind::PlusOnePlusOne, 1);
    let wipe = force_new_card_in_hand(&mut s, 0, "Brotherhood's End");
    s.set_player_mana_pool(0, "1RR");
    cast_card(&mut s, wipe);
    choose_mode(&mut s, 0);
    s.set_player_mana_pool(0, "RR");
    resolve_top(&mut s);
    while s.action_space().kind == ActionSpaceKind::OrderTriggers {
        choose(&mut s, |action| {
            matches!(action, Action::ChooseTrigger { .. })
        });
    }
    if s.action_space().player == Some(PlayerId(1)) {
        s.pass_priority();
    }
    let mut paid = 0;
    s.advance_until(
        |s| s.action_space().kind == ActionSpaceKind::PayOrNot,
        "Krenko's first artifact trigger".into(),
    );
    while !s.game().state.stack_objects.is_empty()
        || s.action_space().kind == ActionSpaceKind::PayOrNot
    {
        if s.action_space().kind == ActionSpaceKind::PayOrNot {
            choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
            paid += 1;
        } else {
            s.pass_priority();
        }
    }
    assert_eq!(paid, 2);
    assert_eq!(zone_of(&s, now(&s, krenko)), Some(ZoneType::Graveyard));
    let goblins = s.battlefield_permanents_named(0, "Goblin Token");
    assert_eq!(goblins.len(), 2);
    assert!(goblins
        .iter()
        .all(|goblin| keywords(&s, *goblin).has(Keyword::Haste)));
}

#[test]
fn crucible_long_goodbye_ignores_ward_but_cannot_target_a_large_creature() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, offered_targets, zone_of},
        play::{cast, choose, pay_rest, resolve_top, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Long Goodbye", "Nashi, Moon's Legacy", "Hill Giant"]);
    let ward = s.force_permanent_on_battlefield(1, "Nashi, Moon's Legacy");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let card = card_of(&s, ward);
    cast(&mut s, "Long Goodbye");
    assert!(!offered_targets(&s).contains(&Target::Permanent(giant)));
    assert!(s.choose_target(Target::Permanent(ward)));
    pay_rest(&mut s);
    resolve_top(&mut s);
    if s.action_space().kind != ActionSpaceKind::Priority {
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    }
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// CR 614.1a, 121.4: with an empty library the draw is skipped, so nothing
/// is lost; with cards left the draw happens, and the 10/10 turns off.
#[test]
fn living_conundrum_skips_draws_from_an_empty_library_and_grows() {
    use crate::support::game::{five_color_setup, shorten_library};
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Living Conundrum"]);
    let bird = crate::support::game::put_onto_battlefield(&mut s, 0, "Living Conundrum");
    shorten_library(&mut s, 0, 1);
    assert_eq!(s.game().characteristics(bird).pt(), (2, 5));
    // Drawing two with one card left: the second draw is skipped (CR 121.4).
    s.game_mut().draw_cards(PlayerId(0), 2);
    settle(&mut s);
    assert!(!s.game().is_game_over());
    assert_eq!(s.zone_size(0, ZoneType::Library), 0);
    let view = s.game().characteristics(bird);
    assert_eq!(view.pt(), (10, 10));
    assert!(view.keywords.has(Keyword::Flying));
    assert!(view.keywords.has(Keyword::Vigilance));
    // Further draws are skipped too.
    s.game_mut().draw_cards(PlayerId(0), 1);
    settle(&mut s);
    assert!(!s.game().is_game_over());
}

/// Delney doubles the triggers of power-2-or-less creatures you control
/// (CR 603.2d), yet a creature with power 3 or more gets none.
#[test]
fn delney_doubles_entry_triggers_of_small_creatures_only() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&[
        "Delney, Streetwise Lookout",
        "Weftstalker Ardent",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Delney, Streetwise Lookout");
    let ardent = s.force_permanent_on_battlefield(0, "Weftstalker Ardent");
    enter_and_settle(&mut s, "Gray Ogre");
    s.assert_life(1, 18);
    crate::support::game::until_end_of_turn(
        &mut s,
        ardent,
        managym::state::effect::Modification::pump(1, 0),
    );
    enter_and_settle(&mut s, "Gray Ogre");
    s.assert_life(1, 17);
}

/// A noncreature land has no power (CR 208.3), so its surveil trigger fires once.
#[test]
fn delney_does_not_double_noncreature_triggers() {
    let mut s = five_color_setup(&["Delney, Streetwise Lookout", "Elegant Parlor"]);
    s.force_permanent_on_battlefield(0, "Delney, Streetwise Lookout");
    crate::support::play::play_land(&mut s, "Elegant Parlor");
    pass_until(&mut s, ActionSpaceKind::Priority);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
}

/// Delney's extra instance is a separate triggered ability (CR 603.2d, 603.3c):
/// a modal creature chooses its modes for each instance independently, so one
/// can gain life while the other scries, or both can gain life.
#[test]
fn delney_lets_each_modal_instance_choose_its_own_mode() {
    use crate::support::{
        game::enters_battlefield_with_triggers,
        play::{choose_mode, pass_until, settle},
    };
    use managym::agent::action::ActionSpaceKind;
    for (second, life) in [(0, 23), (1, 26)] {
        let mut s = five_color_setup(&["Delney, Streetwise Lookout", "Charming Prince"]);
        s.force_permanent_on_battlefield(0, "Delney, Streetwise Lookout");
        enters_battlefield_with_triggers(&mut s, 0, "Charming Prince");
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 1);
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, second);
        if second == 0 {
            pass_until(&mut s, ActionSpaceKind::Scry);
        }
        settle(&mut s);
        s.assert_life(0, life);
    }
}

/// Manifesting a card triggers the small Ardent twice regardless of the
/// manifested card's printed power (CR 603.2d).
#[test]
fn delney_doubles_ardents_trigger_when_a_manifest_enters() {
    use crate::support::{
        game::pin_top,
        play::{cast, select_card},
    };
    let mut s = five_color_setup(&[
        "Delney, Streetwise Lookout",
        "Weftstalker Ardent",
        "Manifest Dread",
        "Hill Giant",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Delney, Streetwise Lookout");
    s.force_permanent_on_battlefield(0, "Weftstalker Ardent");
    cast(&mut s, "Manifest Dread");
    let giant = pin_top(&mut s, &["Hill Giant", "Forest"])[0];
    resolve_top(&mut s);
    select_card(&mut s, giant);
    settle(&mut s);
    s.assert_life(1, 18);
}

fn face_up_trigger(subject: TriggerSubject, program: impl Into<Program>) -> Ability {
    Ability::Triggered {
        condition: TriggerCondition::TurnedFaceUp { subject },
        intervening_if: None,
        program: program.into(),
    }
}

fn manifest_with_trigger(name: &str, program: impl Into<Program>) -> (Scenario, ObjectId) {
    use crate::support::{
        game::pin_top,
        inspect::now,
        play::{cast, select_card},
    };
    let mut s = five_color_setup(&[
        "Delney, Streetwise Lookout",
        "Manifest Dread",
        name,
        "Gray Ogre",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    cast(&mut s, "Manifest Dread");
    let card = pin_top(&mut s, &[name, "Forest"])[0];
    // Supply the missing printed trigger before manifest conceals it (CR 708.2).
    inject_ability(&mut s, card, face_up_trigger(TriggerSubject::This, program));
    resolve_top(&mut s);
    select_card(&mut s, card);
    settle(&mut s);
    let object = now(&s, card);
    let hidden = &s.game().state[object];
    assert!(hidden.is_face_down());
    assert!(hidden.abilities.is_empty());
    (s, object)
}

fn turn_manifest_up(s: &mut Scenario, object: ObjectId, cost: &str) {
    use managym::agent::observation::Observation;
    let permanent = permanent_of(s, object).unwrap();
    let view = Observation::for_player(s.game(), PlayerId(1));
    let hidden = visible_permanent(s.game(), &view, permanent);
    assert_eq!(hidden.registry_key, -1);
    assert!(hidden.characteristics.name.is_empty());
    s.set_player_mana_pool(0, cost);
    s.game_mut().scenario_refresh_priority().unwrap();
    let turns: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::TurnFaceUp { object, .. } => Some(*object),
            _ => None,
        })
        .collect();
    assert_eq!(turns, [object]);
    choose(s, |a| matches!(a, Action::TurnFaceUp { .. }));
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    assert_eq!(s.game().permanent_object(permanent), Some(object));
    assert!(s.game().state[object].abilities.iter().any(|a| matches!(
        a,
        Ability::Triggered {
            condition: TriggerCondition::TurnedFaceUp { .. },
            ..
        }
    )));
}

/// CR 708.8, 603.2d. Only the power at the event matters, including any
/// continuous effect that still applies to the same permanent.
#[test]
fn delney_checks_power_after_turning_face_up() {
    for (name, cost, before, after, instances) in [
        ("Llanowar Elves", "G", 3, 2, 2),
        ("Hill Giant", "3R", 2, 3, 1),
    ] {
        let (mut s, object) = manifest_with_trigger(name, vec![Effect::gain_life(1)]);
        s.force_permanent_on_battlefield(0, "Delney, Streetwise Lookout");
        let id = permanent_of(&s, object).unwrap();
        if before == 3 {
            until_end_of_turn(&mut s, id, Modification::pump(1, 0));
        }
        assert_eq!(s.game().characteristics(id).pt().0, before);
        turn_manifest_up(&mut s, object, cost);
        pass_until(&mut s, ActionSpaceKind::Priority);
        assert_eq!(s.game().characteristics(id).pt().0, after);
        assert_eq!(s.game().state.stack_objects.len(), instances);
        until_end_of_turn(&mut s, id, Modification::pump(before - after, 0));
        assert_eq!(s.game().characteristics(id).pt().0, before);
        settle(&mut s);
        s.assert_life(0, 20 + instances as i32);
    }
}

/// CR 603.3b. The nonactive player's two triggers resolve first, both
/// referring to the active player's newly revealed creature.
#[test]
fn delney_doubles_only_its_controllers_face_up_watcher() {
    use managym::{
        flow::event::GameEvent,
        state::{predicate::CardPredicate, stack_object::StackObject},
    };
    let (mut s, object) = manifest_with_trigger("Llanowar Elves", vec![Effect::gain_life(1)]);
    s.force_permanent_on_battlefield(1, "Delney, Streetwise Lookout");
    let watcher = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let source = card_of(&s, watcher);
    inject_ability(
        &mut s,
        source,
        face_up_trigger(
            TriggerSubject::any(CardPredicate::creature()),
            vec![Effect::put_counters(
                ObjectSelector::Triggering,
                CounterKind::PlusOnePlusOne,
                1,
            )],
        ),
    );
    let id = permanent_of(&s, object).unwrap();
    s.drain_events();
    turn_manifest_up(&mut s, object, "G");
    pass_until(&mut s, ActionSpaceKind::Priority);
    assert_eq!(s.game().state.stack_objects.len(), 3);
    let fired: Vec<_> = s
        .drain_events()
        .into_iter()
        .filter_map(|event| match event {
            GameEvent::AbilityTriggered {
                source_object,
                controller,
                ..
            } => Some((source_object, controller)),
            _ => None,
        })
        .collect();
    assert_eq!(
        fired,
        [
            (Some(object), PlayerId(0)),
            (Some(source), PlayerId(1)),
            (Some(source), PlayerId(1))
        ]
    );
    for count in 1..=2 {
        assert!(matches!(
            s.game().state.stack_objects.last(),
            Some(StackObject::TriggeredAbility(trigger))
                if trigger.player == Some(PlayerId(0))
        ));
        resolve_top(&mut s);
        assert_eq!(counters(&s, id), count);
        s.assert_life(0, 20);
    }
    settle(&mut s);
    s.assert_life(0, 21);
    s.assert_life(1, 20);
}

/// CR 603.2d, 603.3c. Each Delney adds one independently chosen instance.
#[test]
fn delney_turn_face_up_multiplicity_independent_choices_and_replay() {
    use crate::support::play::choose_mode;
    let (mut s, object) = manifest_with_trigger(
        "Llanowar Elves",
        Modes {
            modes: [1, 2, 4].map(|n| vec![Effect::gain_life(n)]).into(),
            ..Default::default()
        },
    );
    let first = s.force_permanent_on_battlefield(0, "Delney, Streetwise Lookout");
    until_end_of_turn(&mut s, first, Modification::Nonlegendary);
    s.force_permanent_on_battlefield(0, "Delney, Streetwise Lookout");
    let start = s.snapshot();
    let play = |s: &mut Scenario| {
        turn_manifest_up(s, object, "G");
        for mode in [2, 0, 1] {
            pass_until(s, ActionSpaceKind::Modal);
            assert_eq!(s.action_space().actions.len(), 3);
            choose_mode(s, mode);
        }
        pass_until(s, ActionSpaceKind::Priority);
        assert_eq!(s.game().state.stack_objects.len(), 3);
        for life in [22, 23, 27] {
            resolve_top(s);
            s.assert_life(0, life);
        }
        s.snapshot().state_digest().to_owned()
    };
    let digest = play(&mut s);
    s.restore(&start);
    assert_eq!(play(&mut s), digest);
}

/// A second Delney adds one more instance to each trigger: a power-2
/// creature entering under Ardent triggers three times (CR 603.2d).
#[test]
fn two_delneys_trigger_small_creature_abilities_three_times() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&[
        "Delney, Streetwise Lookout",
        "Delney, Streetwise Lookout",
        "Weftstalker Ardent",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Delney, Streetwise Lookout");
    s.force_permanent_on_battlefield(0, "Delney, Streetwise Lookout");
    s.force_permanent_on_battlefield(0, "Weftstalker Ardent");
    enter_and_settle(&mut s, "Gray Ogre");
    s.assert_life(1, 17);
}

/// A board wipe kills Delney and a Summit Sentinel together; the Sentinel's
/// dies trigger still triggers an additional time from its last known
/// information (CR 603.10a).
#[test]
fn delney_doubles_dies_trigger_in_a_simultaneous_wipe() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::library,
        play::{cast_card, settle, spend_colorless},
    };
    let mut s = five_color_setup(&[
        "Delney, Streetwise Lookout",
        "Summit Sentinel",
        "Day of Judgment",
    ]);
    s.force_permanent_on_battlefield(0, "Delney, Streetwise Lookout");
    s.force_permanent_on_battlefield(0, "Summit Sentinel");
    let wipe = force_new_card_in_hand(&mut s, 0, "Day of Judgment");
    s.set_player_mana_pool(0, "2WW");
    let size = library(&s, 0).len();
    cast_card(&mut s, wipe);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    settle(&mut s);
    assert_eq!(library(&s, 0).len(), size - 2);
}

/// Doorkeeper Thrull stops creature and artifact entry triggers, including
/// its own entry, while a noncreature permanent entering still triggers.
#[test]
fn doorkeeper_thrull_suppresses_creature_entry_triggers() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Doorkeeper Thrull", "Weftstalker Ardent", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Weftstalker Ardent");
    enter_and_settle(&mut s, "Gray Ogre");
    s.assert_life(1, 19);
    enter_and_settle(&mut s, "Doorkeeper Thrull");
    s.assert_life(1, 19);
    enter_and_settle(&mut s, "Gray Ogre");
    s.assert_life(1, 19);
}

/// Delney only adds trigger instances: a replacement effect such as an
/// entering counter is not doubled (CR 603.2d, 614.1c).
#[test]
fn delney_does_not_double_enter_with_counter_replacements() {
    use crate::support::{inspect::counters_of, play::enter_and_settle};
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Delney, Streetwise Lookout", "Mossborn Hydra"]);
    s.force_permanent_on_battlefield(0, "Delney, Streetwise Lookout");
    enter_and_settle(&mut s, "Mossborn Hydra");
    let hydra = s.battlefield_permanents_named(0, "Mossborn Hydra")[0];
    assert_eq!(counters_of(&s, hydra, CounterKind::PlusOnePlusOne), 1);
}

/// Ward—Sacrifice a creature (CR 702.21a): an opponent targeting Vein Ripper
/// has its spell countered unless they sacrifice a creature as the ward
/// trigger resolves.
#[test]
fn vein_ripper_ward_counters_unless_the_caster_sacrifices_a_creature() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{cast, choose, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Vein Ripper", "Gray Ogre", "Lightning Bolt"]);
    s.game_mut().skip_trivial = false;
    let ripper = s.force_permanent_on_battlefield(1, "Vein Ripper");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let (ripper_card, ogre_card) = (card_of(&s, ripper), card_of(&s, ogre));
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(ripper)));
    crate::support::play::pay_rest(&mut s);
    crate::support::play::resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    let mut declined = s.clone();
    choose(&mut declined, |a| matches!(a, Action::Decline { .. }));
    settle(&mut declined);
    assert_eq!(zone_of(&declined, ripper_card), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&declined, ogre_card), Some(ZoneType::Battlefield));
    let damage = |s: &crate::support::game::Scenario| {
        s.game().state.permanents[ripper].as_ref().unwrap().damage
    };
    assert_eq!(damage(&declined), 0, "the Bolt was countered");
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, ripper_card), Some(ZoneType::Battlefield));
    assert_eq!(damage(&s), 3, "the Bolt resolved after the ward was paid");
}

/// "Whenever a creature dies" counts creatures of either player (CR 700.4):
/// each death drains target opponent for 2.
#[test]
fn vein_ripper_drains_when_any_creature_dies() {
    use crate::support::{
        game::five_color_setup,
        play::{bolt, settle_targeting_opponent},
    };
    let mut s = five_color_setup(&["Vein Ripper", "Gray Ogre", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Vein Ripper");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    bolt(&mut s, ogre);
    settle_targeting_opponent(&mut s);
    s.assert_life(0, 22);
    s.assert_life(1, 18);
}

/// 2024-02-02 ruling: creatures dying simultaneously (Vein Ripper included)
/// each trigger it, so a wrath with two other creatures drains three times.
#[test]
fn vein_ripper_triggers_for_each_creature_in_a_wrath_including_itself() {
    use crate::support::{
        game::five_color_setup,
        play::{settle_targeting_opponent, spend_colorless},
    };
    let mut s = five_color_setup(&["Vein Ripper", "Gray Ogre", "Day of Judgment"]);
    s.force_permanent_on_battlefield(0, "Vein Ripper");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "2WW");
    crate::support::play::cast(&mut s, "Day of Judgment");
    spend_colorless(&mut s);
    settle_targeting_opponent(&mut s);
    s.assert_life(0, 26);
    s.assert_life(1, 14);
}

mod surveil_lands {
    //! Surveil lands enter tapped and trigger surveil 1 (CR 614.1c, 603.6a, 701.25).
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, shorten_library},
        inspect::{card_of, counters, library_top, permanent_named, tapped, zone_of},
        play::{
            choose, pass_until, play_and_settle, play_land, select_card, settle,
            tapped_dual_land_pays_either_color,
        },
    };
    use managym::{
        agent::{
            action::{Action, ActionSpaceKind},
            observation::Observation,
        },
        state::{game_object::PlayerId, zone::ZoneType},
    };

    const LANDS: [(&str, [&str; 2], &str); 9] = [
        ("Commercial District", ["Mountain", "Forest"], "RG"),
        ("Elegant Parlor", ["Mountain", "Plains"], "RW"),
        ("Hedge Maze", ["Forest", "Island"], "GU"),
        ("Lush Portico", ["Forest", "Plains"], "GW"),
        ("Meticulous Archive", ["Plains", "Island"], "WU"),
        ("Raucous Theater", ["Swamp", "Mountain"], "BR"),
        ("Shadowy Backstreet", ["Plains", "Swamp"], "WB"),
        ("Thundering Falls", ["Island", "Mountain"], "UR"),
        ("Underground Mortuary", ["Swamp", "Forest"], "BG"),
    ];

    #[test]
    fn enter_tapped_surveil_and_tap_for_either_color() {
        for (name, types, colors) in LANDS {
            let mut s = five_color_setup(&[name]);
            play_and_settle(&mut s, name);
            let land = permanent_named(&s, name);
            assert!(tapped(&s, land), "{name} enters tapped");
            let characteristics = s.game().characteristics(land);
            assert!(
                types.iter().all(|t| characteristics.has_subtype(t)),
                "{name}"
            );
            assert!(s.game().state[card_of(&s, land)].supertypes.is_empty());
            crate::assert_surveil_one(&mut s);
            tapped_dual_land_pays_either_color(name, colors, |s, _| settle(s));
        }
    }

    #[test]
    fn magus_of_the_moon_makes_it_an_untapped_mountain_without_surveilling() {
        let mut s = five_color_setup(&["Hedge Maze", "Magus of the Moon"]);
        s.force_permanent_on_battlefield(0, "Magus of the Moon");
        settle(&mut s);
        let land = play_land(&mut s, "Hedge Maze");
        settle(&mut s);
        assert!(!tapped(&s, land));
        assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        let characteristics = s.game().characteristics(land);
        assert!(characteristics.has_subtype("Mountain"));
        assert!(!characteristics.has_subtype("Island"));
    }

    /// CR 701.25d: surveilling with an empty library still counts as having surveilled, so
    /// "whenever you surveil" abilities trigger (Phase `scry_surveil_empty_library`).
    #[test]
    fn surveil_with_an_empty_library_still_triggers_whenever_you_surveil() {
        let mut s = five_color_setup(&["Hedge Maze", "Denzilore Fatehold"]);
        let denzilore = s.force_permanent_on_battlefield(0, "Denzilore Fatehold");
        let maze = force_new_card_in_hand(&mut s, 0, "Hedge Maze");
        shorten_library(&mut s, 0, 0);
        choose(
            &mut s,
            |a| matches!(a, Action::PlayLand { object, .. } if *object == maze),
        );
        settle(&mut s);
        assert!(tapped(&s, permanent_named(&s, "Hedge Maze")));
        assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        assert_eq!(counters(&s, denzilore), 1);
    }

    /// The land is already on the battlefield, tapped, when the surveil trigger goes on the
    /// stack; both players get priority before the controller looks at the top card
    /// (CR 603.6a, 117.4).
    #[test]
    fn the_surveil_trigger_waits_on_the_stack_after_the_land_enters_tapped() {
        let mut s = five_color_setup(&["Hedge Maze"]);
        let land = play_land(&mut s, "Hedge Maze");
        assert!(tapped(&s, land), "the land is already tapped");
        assert_eq!(
            s.game().state.stack_objects.len(),
            1,
            "the trigger is stacked"
        );
        assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        s.pass_priority();
        assert_eq!(
            s.action_space().player,
            Some(PlayerId(1)),
            "the opponent gets priority"
        );
        assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        s.pass_priority();
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
    }

    /// Keeping the top card teaches only its controller where it is; binning it makes it public
    /// in the graveyard and leaves nothing known about the library.
    #[test]
    fn the_kept_top_card_is_known_to_its_controller_only() {
        let mut s = five_color_setup(&["Hedge Maze"]);
        play_and_settle(&mut s, "Hedge Maze");
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let top = library_top(&s, 0);
        let mut binned = s.clone();
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(library_top(&s, 0), top);
        let mine = Observation::for_player(s.game(), PlayerId(0));
        assert!(
            mine.agent.known_library.contains_key(&0),
            "the controller knows the top card"
        );
        let theirs = Observation::for_player(s.game(), PlayerId(1));
        assert!(
            theirs.opponent.known_library.is_empty(),
            "the opponent learns nothing"
        );

        select_card(&mut binned, top);
        settle(&mut binned);
        assert_eq!(zone_of(&binned, top), Some(ZoneType::Graveyard));
        let theirs = Observation::for_player(binned.game(), PlayerId(1));
        assert!(theirs.opponent.known_library.is_empty());
        let mine = Observation::for_player(binned.game(), PlayerId(0));
        assert!(
            !mine.agent.known_library.contains_key(&0),
            "the binned card left the library"
        );
    }
}

/// Hard-Hitting Question: the chosen creature deals damage equal to its power
/// (CR 120.3); if that creature is gone on resolution no damage is dealt
/// (CR 608.2b), and the other target is untouched.
#[test]
fn hard_hitting_question_uses_the_creatures_power_and_needs_it_on_resolution() {
    use crate::support::game::force_new_card_in_hand;
    use crate::support::play::cast_card;
    for removed in [false, true] {
        let mut s = five_color_setup(&["Hard-Hitting Question", "Hill Giant", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        let spell = force_new_card_in_hand(&mut s, 0, "Hard-Hitting Question");
        cast_card(&mut s, spell);
        s.choose_target_named("Hill Giant");
        s.choose_target_named("Gray Ogre");
        if removed {
            let giant_card = card_of(&s, giant);
            move_card(&mut s, giant_card, ZoneType::Exile);
        }
        settle(&mut s);
        let expected = if removed {
            ZoneType::Battlefield
        } else {
            ZoneType::Graveyard
        };
        assert_eq!(
            zone_of(&s, ogre_card),
            Some(expected),
            "removed = {removed}"
        );
    }
}

/// Steamcore Scholar draws two, then the discard is two cards unless one
/// instant, sorcery or flying creature card is discarded instead. The
/// optional discard offers only qualifying cards and may be declined.
#[test]
fn steamcore_scholar_discards_one_qualifying_card_or_two_cards() {
    use crate::support::game::force_new_card_in_hand;
    use crate::support::play::cast_card;
    for pay in [true, false] {
        let mut s = five_color_setup(&["Steamcore Scholar", "Lightning Bolt", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        let scholar = force_new_card_in_hand(&mut s, 0, "Steamcore Scholar");
        cast_card(&mut s, scholar);
        resolve_top(&mut s);
        resolve_top(&mut s);
        let before = s.zone_size(0, ZoneType::Graveyard);
        let actions = s.action_space().actions.clone();
        assert!(
            matches!(actions.last(), Some(Action::Decline { .. })),
            "{actions:?}"
        );
        assert!(
            actions.len() < s.zone_size(0, ZoneType::Hand) + 1,
            "non-qualifying cards are not offered: {actions:?}"
        );
        if pay {
            s.step_action(0);
            assert_eq!(s.zone_size(0, ZoneType::Graveyard), before + 1);
        } else {
            s.step_action(actions.len() - 1);
            s.step_action(0);
            s.step_action(0);
            assert_eq!(s.zone_size(0, ZoneType::Graveyard), before + 2);
        }
        let _ = bolt;
    }
}

/// No More Lies exiles the spell it counters, and a controller who pays {3}
/// keeps the spell on the stack to resolve normally.
#[test]
fn no_more_lies_exiles_the_spell_unless_its_controller_pays() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::stack_spell_card,
        play::{cast, cast_card},
    };
    for pays in [false, true] {
        let mut s = five_color_unfunded_setup(&["No More Lies", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let ogre = crate::support::game::move_to_hand(&mut s, "Gray Ogre");
        s.set_player_mana_pool(0, "2R");
        cast_card(&mut s, ogre);
        let ogre = stack_spell_card(&s, "Gray Ogre");
        s.set_player_mana_pool(0, if pays { "WU3" } else { "WU" });
        cast(&mut s, "No More Lies");
        assert!(s.choose_target(Target::StackSpell(ogre)));
        resolve_top(&mut s);
        if pays {
            assert!(matches!(
                s.action_space().actions[0],
                Action::PayCost { .. }
            ));
            s.step_action(0);
        }
        settle(&mut s);
        let expected = if pays {
            ZoneType::Battlefield
        } else {
            ZoneType::Exile
        };
        assert_eq!(zone_of(&s, ogre), Some(expected), "pays = {pays}");
    }
}

/// Casts Deadly Cover-Up from a funded hand; the caster's graveyard and the
/// opponent's cards are set by the caller beforehand.
fn cast_deadly_cover_up(s: &mut Scenario) -> ObjectId {
    use crate::support::{game::force_new_card_in_hand, play::cast_card};
    s.set_player_mana_pool(0, "3BB");
    let spell = force_new_card_in_hand(s, 0, "Deadly Cover-Up");
    cast_card(s, spell);
    spell
}

fn evidence_setup() -> Scenario {
    crate::support::game::five_color_unfunded_setup(&[
        "Deadly Cover-Up",
        "Hill Giant",
        "Gray Ogre",
        "Forest",
        "Savannah Lions",
    ])
}

/// CR 701.59b: evidence 6 cannot be collected from a graveyard worth less, so
/// the cast offers no choice and the spell still destroys every creature.
#[test]
fn deadly_cover_up_offers_no_evidence_below_the_total() {
    use crate::support::{game::plant_in_graveyard, inspect::top_spell};
    let mut s = evidence_setup();
    plant_in_graveyard(&mut s, 0, "Gray Ogre"); // mana value 3
    plant_in_graveyard(&mut s, 0, "Forest"); // mana value 0
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let giant_card = crate::support::inspect::card_of(&s, giant);
    cast_deadly_cover_up(&mut s);
    assert!(!top_spell(&s).announced_costs.was_evidence_collected());
    settle(&mut s);
    assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Graveyard));
    assert_eq!(s.zone_size(0, ZoneType::Exile), 0);
}

/// CR 701.59a: cards are chosen until their total mana value reaches 6, the
/// choice may overshoot, and finishing early is refused. Declining the
/// optional cost leaves the graveyard alone and skips the exile and search.
#[test]
fn deadly_cover_up_collects_evidence_with_overshoot_or_not_at_all() {
    use crate::support::{game::plant_in_graveyard, inspect::has_action};
    let mut s = evidence_setup();
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre"); // 3
    let giant = plant_in_graveyard(&mut s, 0, "Hill Giant"); // 4
    plant_in_graveyard(&mut s, 0, "Forest"); // 0
    cast_deadly_cover_up(&mut s);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    assert!(!has_action(&s, |a| matches!(a, Action::PayCost { .. })));
    select_card(&mut s, giant); // 4 so far: still short of 6
    assert!(!has_action(&s, |a| matches!(a, Action::PayCost { .. })));
    select_card(&mut s, ogre); // 7: overshoot is legal
    assert!(has_action(&s, |a| matches!(a, Action::PayCost { .. })));
    assert!(
        offered_cards(&s).len() == 1,
        "the 0-value Forest may be added"
    );
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pay_rest(&mut s);
    let ogre = now(&s, ogre);
    let giant = now(&s, giant);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Exile));
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);

    let mut s = evidence_setup();
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    plant_in_graveyard(&mut s, 0, "Hill Giant");
    cast_deadly_cover_up(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 3); // the spell joins the two
    assert_eq!(s.zone_size(0, ZoneType::Exile), 0);
}

/// Evidence collected: destroy all creatures, exile a card from an opponent's
/// graveyard, then the owner's hand, library and graveyard copies are exiled
/// as the caster chooses, and the owner draws one card per hand copy exiled.
#[test]
fn deadly_cover_up_exiles_a_named_card_and_draws_for_the_hand_exiled() {
    use crate::support::game::plant_in_graveyard;
    let mut s = evidence_setup();
    let a = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let b = plant_in_graveyard(&mut s, 0, "Hill Giant");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let ogre_ally = s.force_permanent_on_battlefield(0, "Savannah Lions");
    let giant_card = crate::support::inspect::card_of(&s, giant);
    let ally_card = crate::support::inspect::card_of(&s, ogre_ally);
    let in_hand_a = move_from_library(&mut s, 1, "Hill Giant", ZoneType::Hand);
    let in_hand_b = move_from_library(&mut s, 1, "Hill Giant", ZoneType::Hand);
    let in_library = crate::support::inspect::library_card(&s, 1, "Hill Giant");
    let hand_before = s.zone_size(1, ZoneType::Hand);
    cast_deadly_cover_up(&mut s);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    select_card(&mut s, a);
    select_card(&mut s, b);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pay_rest(&mut s);
    resolve_top(&mut s);
    // Every creature died; the opponent's graveyard holds the only card.
    assert_eq!(zone_of(&s, now(&s, ally_card)), Some(ZoneType::Graveyard));
    let exiled_target = now(&s, giant_card);
    select_card(&mut s, exiled_target);
    // Exile both hand copies and the library copy, then stop.
    select_card(&mut s, in_hand_a);
    select_card(&mut s, in_hand_b);
    select_card(&mut s, in_library);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    for card in [in_hand_a, in_hand_b, in_library, giant_card] {
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Exile));
    }
    // Two hand copies left the hand; two cards were drawn.
    assert_eq!(s.zone_size(1, ZoneType::Hand), hand_before - 2 + 2);
}

/// The owner draws one card per card exiled from hand: exiling only the
/// library copy draws none.
#[test]
fn deadly_cover_up_library_only_exile_draws_nothing() {
    use crate::support::game::plant_in_graveyard;
    let mut s = evidence_setup();
    let a = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let b = plant_in_graveyard(&mut s, 0, "Hill Giant");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let giant_card = crate::support::inspect::card_of(&s, giant);
    let in_library = crate::support::inspect::library_card(&s, 1, "Hill Giant");
    let hand_before = s.zone_size(1, ZoneType::Hand);
    cast_deadly_cover_up(&mut s);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    select_card(&mut s, a);
    select_card(&mut s, b);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pay_rest(&mut s);
    resolve_top(&mut s);
    let exiled_target = now(&s, giant_card);
    select_card(&mut s, exiled_target);
    select_card(&mut s, in_library);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, in_library)), Some(ZoneType::Exile));
    assert_eq!(s.zone_size(1, ZoneType::Hand), hand_before);
}

/// An opponent with no graveyard card after the board wipe has nothing to
/// name: the exile, search, shuffle and draw are all skipped.
#[test]
fn deadly_cover_up_with_an_empty_opponent_graveyard_does_nothing_more() {
    use crate::support::game::plant_in_graveyard;
    let mut s = evidence_setup();
    let a = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let b = plant_in_graveyard(&mut s, 0, "Hill Giant");
    move_from_library(&mut s, 1, "Hill Giant", ZoneType::Hand);
    let hand_before = s.zone_size(1, ZoneType::Hand);
    let library_before = s.zone_size(1, ZoneType::Library);
    cast_deadly_cover_up(&mut s);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    select_card(&mut s, a);
    select_card(&mut s, b);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pay_rest(&mut s);
    settle(&mut s);
    assert!(!s.game().is_game_over());
    assert_eq!(s.zone_size(1, ZoneType::Exile), 0);
    assert_eq!(s.zone_size(1, ZoneType::Hand), hand_before);
    assert_eq!(s.zone_size(1, ZoneType::Library), library_before);
}

/// The hand-exile draws happen inside resolution: an owner with an empty
/// library who loses a hand copy draws from it and loses (CR 704.5b).
#[test]
fn deadly_cover_up_draw_from_an_empty_library_loses() {
    use crate::support::game::{plant_in_graveyard, shorten_library};
    let mut s = evidence_setup();
    let a = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let b = plant_in_graveyard(&mut s, 0, "Hill Giant");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let giant_card = crate::support::inspect::card_of(&s, giant);
    let in_hand = move_from_library(&mut s, 1, "Hill Giant", ZoneType::Hand);
    shorten_library(&mut s, 1, 0);
    cast_deadly_cover_up(&mut s);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    select_card(&mut s, a);
    select_card(&mut s, b);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pay_rest(&mut s);
    resolve_top(&mut s);
    let exiled_target = now(&s, giant_card);
    select_card(&mut s, exiled_target);
    select_card(&mut s, in_hand);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, in_hand)), Some(ZoneType::Exile));
    s.assert_winner(0);
}

/// Exiling two cards from your graveyard to collect evidence is one batch:
/// Kheru Goldkeeper makes a single Treasure during your turn.
#[test]
fn deadly_cover_up_evidence_is_one_leave_graveyard_batch() {
    use crate::support::game::plant_in_graveyard;
    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Deadly Cover-Up",
        "Hill Giant",
        "Gray Ogre",
        "Kheru Goldkeeper",
    ]);
    s.force_permanent_on_battlefield(0, "Kheru Goldkeeper");
    let a = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let b = plant_in_graveyard(&mut s, 0, "Hill Giant");
    cast_deadly_cover_up(&mut s);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    select_card(&mut s, a);
    select_card(&mut s, b);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// CR 707.10 + 701.59: a Forked Deadly Cover-Up is a copy of a spell whose
/// evidence was collected, so the copy exiles a card from its own controller's
/// opponent's graveyard without anyone collecting evidence again.
#[test]
fn deadly_cover_up_copy_keeps_the_collected_evidence() {
    use crate::support::{
        game::{force_new_card_in_hand, plant_in_graveyard},
        inspect::{top_spell, zone_of},
        play::cast_card,
    };
    use managym::state::target::Target;

    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Deadly Cover-Up",
        "Hill Giant",
        "Gray Ogre",
        "Forest",
        "Fork",
    ]);
    let a = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let b = plant_in_graveyard(&mut s, 0, "Hill Giant");
    let forest = plant_in_graveyard(&mut s, 0, "Forest");
    let original = cast_deadly_cover_up(&mut s);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    select_card(&mut s, a);
    select_card(&mut s, b);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pay_rest(&mut s);
    let cover_up = top_spell(&s).object;
    let fork = force_new_card_in_hand(&mut s, 1, "Fork");
    s.set_player_mana_pool(1, "RR");
    s.pass_priority();
    cast_card(&mut s, fork);
    assert!(s.choose_target(Target::StackSpell(cover_up)));
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(top_spell(&s).announced_costs.was_evidence_collected());
    // The copy resolves first: the Fork's caster exiles from the opponent's
    // graveyard while the original is still on the stack.
    resolve_top(&mut s);
    let target = now(&s, forest);
    select_card(&mut s, target);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert_eq!(zone_of(&s, now(&s, forest)), Some(ZoneType::Exile));
    let _ = original;
}

/// CR 601.2a: a Cover-Up cast from the graveyard is already on the stack, so
/// it cannot be exiled to pay for its own evidence.
#[test]
fn deadly_cover_up_cast_from_the_graveyard_cannot_exile_itself() {
    use crate::support::{
        game::{force_new_card_in_hand, plant_in_graveyard},
        inspect::top_spell,
        play::cast_card,
    };
    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Deadly Cover-Up",
        "Gray Ogre",
        "Snapcaster Mage",
    ]);
    plant_in_graveyard(&mut s, 0, "Gray Ogre"); // 3, below evidence 6 alone
    let cover_up = plant_in_graveyard(&mut s, 0, "Deadly Cover-Up"); // 5
    let snap = force_new_card_in_hand(&mut s, 0, "Snapcaster Mage");
    s.set_player_mana_pool(0, "1U");
    cast_card(&mut s, snap);
    settle(&mut s);
    s.set_player_mana_pool(0, "3BB");
    cast_card(&mut s, cover_up);
    assert!(
        !top_spell(&s).announced_costs.was_evidence_collected(),
        "Ogre (3) is all the graveyard holds; the spell itself is not a candidate"
    );
}

/// Deadly Cover-Up lets its controller exile a basic land, unlike effects
/// that name a nonland card.
#[test]
fn deadly_cover_up_may_name_a_basic_land() {
    use crate::support::game::plant_in_graveyard;
    let mut s = evidence_setup();
    let a = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let b = plant_in_graveyard(&mut s, 0, "Hill Giant");
    let forest = plant_in_graveyard(&mut s, 1, "Forest");
    cast_deadly_cover_up(&mut s);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    select_card(&mut s, a);
    select_card(&mut s, b);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pay_rest(&mut s);
    resolve_top(&mut s);
    let target = now(&s, forest);
    select_card(&mut s, target);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, forest)), Some(ZoneType::Exile));
}

/// The two-card discard may take qualifying cards: Steamcore Scholar's
/// controller can discard two instants instead of one.
#[test]
fn steamcore_scholar_may_discard_two_qualifying_cards() {
    use crate::support::game::{clear_hand, force_new_card_in_hand};
    use crate::support::play::cast_card;
    let mut s = five_color_setup(&["Steamcore Scholar", "Lightning Bolt"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    clear_hand(&mut s, 0);
    let first = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    let second = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    let scholar = force_new_card_in_hand(&mut s, 0, "Steamcore Scholar");
    cast_card(&mut s, scholar);
    resolve_top(&mut s);
    resolve_top(&mut s);
    let actions = s.action_space().actions.clone();
    s.step_action(actions.len() - 1); // decline the single qualifying discard
    select_card(&mut s, first);
    select_card(&mut s, second);
    assert_eq!(zone_of(&s, now(&s, first)), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, now(&s, second)), Some(ZoneType::Graveyard));
}
