//! Tests for cards filed in `src/mkm.rs`, in card order.

use crate::support::game::{
    five_color_setup, inject_ability, move_card, set_counters, until_end_of_turn, Scenario,
};
use crate::support::inspect::{permanent_of, zone_of};
use crate::support::{
    game::{put_onto_battlefield, ur_lessons_setup},
    inspect::{card_of, counters, visible_permanent},
    play::{
        activate, cast_owned, choose, offers_ability, pass_until, resolve_everything, resolve_top,
        select_card, settle,
    },
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::StepKind,
    state::{
        ability::{
            Actor, Effect, KeywordAction, Modes, ObjectSelector, Program, TriggerCondition,
            TriggerSubject, TriggeredAbility,
        },
        effect::Modification,
        game_object::{ObjectId, PermanentId, PlayerId, Target},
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

    let giant = crate::support::game::force_new_card_in_hand(&mut s, 1, "Hill Giant");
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
    let apprentice =
        crate::support::game::force_new_card_in_hand(&mut s, 1, "Marionette Apprentice");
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

fn face_up_trigger(subject: TriggerSubject, program: impl Into<Program>) -> TriggeredAbility {
    TriggeredAbility {
        condition: TriggerCondition::TurnedFaceUp {
            subject,
            by: Default::default(),
        },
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
        TriggeredAbility {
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

/// No More Lies counters a spell unless its controller pays {3} (CR 118.12a):
/// declining counters it into exile; paying lets it resolve; one short leaves only declining.
#[test]
fn no_more_lies_counters_unless_three_is_paid() {
    use crate::support::{
        game::{five_color_unfunded_setup, Scenario},
        inspect::{stack_spell_card, zone_of},
        play::{cast, settle, spend_colorless, target_opponent},
    };
    use managym::{
        agent::action::{ActionSpaceKind, ActionType},
        state::{game_object::Target, zone::ZoneType},
    };
    let against = |spare: usize| -> (Scenario, managym::state::game_object::ObjectId) {
        let mut s = five_color_unfunded_setup(&["No More Lies", "Lightning Bolt"]);
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        let bolt = stack_spell_card(&s, "Lightning Bolt");
        s.set_player_mana_pool(0, "WU");
        cast(&mut s, "No More Lies");
        assert!(s.choose_target(Target::StackSpell(bolt)));
        s.set_player_mana_pool(0, &spare.to_string());
        s.pass_priority();
        s.pass_priority();
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        (s, bolt)
    };
    let (mut s, bolt) = against(3);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
    s.assert_life(1, 20);

    let (mut s, bolt) = against(3);
    assert!(s.take_action_by_type(ActionType::PayCost));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    s.assert_life(1, 17);

    let (s, _) = against(2);
    assert_eq!(s.action_space().actions.len(), 1);
    assert_eq!(
        s.action_space().actions[0].action_type(),
        ActionType::DeclineChoice
    );
}

fn scholar_discard<const N: usize>(hand: [&str; N]) -> (Scenario, [ObjectId; N]) {
    use crate::support::game::{clear_hand, force_new_card_in_hand, pin_top};
    use crate::support::play::cast_card;

    let mut deck = vec!["Steamcore Scholar", "Gray Ogre"];
    deck.extend(hand);
    let mut s = five_color_setup(&deck);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    clear_hand(&mut s, 0);
    let cards = hand.map(|name| force_new_card_in_hand(&mut s, 0, name));
    let scholar = force_new_card_in_hand(&mut s, 0, "Steamcore Scholar");
    pin_top(&mut s, &["Gray Ogre", "Gray Ogre"]);
    cast_card(&mut s, scholar);
    resolve_top(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), N + 2);
    (s, cards)
}

#[test]
fn steamcore_scholar_may_discard_one_qualifying_card() {
    for name in ["Lightning Bolt", "Serra Angel", "Divination"] {
        let (mut s, [card]) = scholar_discard([name]);
        assert!(
            matches!(
                s.action_space().actions.as_slice(),
                [Action::SelectCard { object, .. }, Action::Decline { .. }] if *object == card
            ),
            "{name}: {:?}",
            s.action_space()
        );
        select_card(&mut s, card);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        assert_eq!(s.zone_size(0, ZoneType::Hand), 2);
    }
}

#[test]
fn steamcore_scholar_may_discard_two_qualifying_cards() {
    let (mut s, [first, second]) = scholar_discard(["Lightning Bolt", "Lightning Bolt"]);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    select_card(&mut s, first);
    select_card(&mut s, second);
    assert_eq!(zone_of(&s, first), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, second), Some(ZoneType::Graveyard));
}

#[test]
fn steamcore_scholar_must_discard_both_draws_without_a_qualifying_card() {
    let (mut s, []) = scholar_discard([]);
    assert!(matches!(
        s.action_space().actions.as_slice(),
        [Action::Decline { .. }]
    ));
    s.step_action(0);
    s.step_action(0);
    s.step_action(0);
    assert_eq!(s.zone_size(0, ZoneType::Hand), 0);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2);
}

/// Forensic Gadgeteer: casting an artifact spell investigates, and artifact
/// activations cost {1} less but never drop below one mana.
#[test]
fn forensic_gadgeteer_investigates_and_discounts_artifact_abilities() {
    use crate::support::{
        game::five_color_setup,
        play::{activate, cast, settle, spend_colorless},
    };

    let mut s = five_color_setup(&["Forensic Gadgeteer", "Skullclamp", "Manifold Key"]);
    let gadgeteer = s.force_permanent_on_battlefield(0, "Forensic Gadgeteer");
    s.set_player_mana_pool(0, "1");
    cast(&mut s, "Skullclamp");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    // Manifold Key's {3} ability now costs {2}.
    let key = s.force_permanent_on_battlefield(0, "Manifold Key");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, key, 1);
    assert!(s.choose_target(Target::Permanent(gadgeteer)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
}

/// Forensic Gadgeteer ruling 2024-02-02: only abilities of artifacts on the
/// battlefield are discounted; an artifact card's cycling in hand still costs
/// its full {2}.
#[test]
fn forensic_gadgeteer_does_not_discount_cycling_from_hand() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::zone_of,
        play::{choose, settle},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};
    let mut s = five_color_setup(&["Forensic Gadgeteer", "Skybox Ferry"]);
    s.force_permanent_on_battlefield(0, "Forensic Gadgeteer");
    let ferry = force_new_card_in_hand(&mut s, 0, "Skybox Ferry");
    s.set_player_mana_pool(0, "1");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == ferry)));
    s.set_player_mana_pool(0, "2");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == ferry),
    );
    settle(&mut s);
    assert_eq!(zone_of(&s, ferry), Some(ZoneType::Graveyard));
}

/// Forensic Gadgeteer: the discount never drops an ability below one mana, and
/// it only removes generic mana: {1} stays {1}, {2} with two Gadgeteers floors
/// at {1}, and {1}{B} becomes {B}.
#[test]
fn forensic_gadgeteer_floors_at_one_mana_and_keeps_colored_mana() {
    use crate::support::play::spend_colorless;
    // One Gadgeteer: Manifold Key's {1} untap ability still costs {1}.
    let mut s = five_color_setup(&["Forensic Gadgeteer", "Manifold Key", "Skullclamp"]);
    s.force_permanent_on_battlefield(0, "Forensic Gadgeteer");
    let key = s.force_permanent_on_battlefield(0, "Manifold Key");
    let target = s.force_permanent_on_battlefield(0, "Skullclamp");
    s.set_player_mana_pool(0, "1");
    assert!(offers_ability(&mut s, key, 0));
    activate(&mut s, key, 0);
    assert!(s.choose_target(Target::Permanent(target)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);

    // Two Gadgeteers: a Clue's {2} floors at {1}.
    let mut s = five_color_setup(&["Forensic Gadgeteer", "Skullclamp", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Forensic Gadgeteer");
    s.force_permanent_on_battlefield(0, "Forensic Gadgeteer");
    s.set_player_mana_pool(0, "1");
    crate::support::play::cast(&mut s, "Skullclamp");
    spend_colorless(&mut s);
    settle(&mut s);
    let clues = s.battlefield_permanents_named(0, "Clue Token");
    assert_eq!(clues.len(), 2, "each Gadgeteer investigates");
    let clue = clues[0];
    s.set_player_mana_pool(0, "1");
    assert!(offers_ability(&mut s, clue, 0));
    s.set_player_mana_pool(0, "0");
    assert!(!offers_ability(&mut s, clue, 0));

    // Pay with Sol Ring alone. Only one of its two mana is needed.
    s.force_permanent_on_battlefield(0, "Sol Ring");
    activate(&mut s, clue, 0);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token"), [clues[1]]);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 1);

    // Colored mana is untouched: Eerie Gravestone's {1}{B} costs {B}.
    let mut s = five_color_setup(&["Forensic Gadgeteer", "Eerie Gravestone"]);
    s.force_permanent_on_battlefield(0, "Forensic Gadgeteer");
    let stone = s.force_permanent_on_battlefield(0, "Eerie Gravestone");
    s.set_player_mana_pool(0, "1");
    assert!(!offers_ability(&mut s, stone, 0));
    s.set_player_mana_pool(0, "B");
    assert!(offers_ability(&mut s, stone, 0));
}

/// Forensic Gadgeteer only affects artifacts its controller controls: an
/// opponent's Gadgeteer leaves Manifold Key's {3} at full price.
#[test]
fn forensic_gadgeteer_does_not_discount_opponents_artifacts() {
    let mut s = five_color_setup(&["Forensic Gadgeteer", "Manifold Key"]);
    s.force_permanent_on_battlefield(1, "Forensic Gadgeteer");
    let key = s.force_permanent_on_battlefield(0, "Manifold Key");
    s.set_player_mana_pool(0, "2");
    assert!(!offers_ability(&mut s, key, 1));
    s.set_player_mana_pool(0, "3");
    assert!(offers_ability(&mut s, key, 1));
}

/// Novice Inspector investigates when it enters.
#[test]
fn novice_inspector_investigates() {
    use crate::support::game::enter_battlefield;

    let mut s = five_color_setup(&["Novice Inspector"]);
    enter_battlefield(&mut s, "Novice Inspector");
    crate::support::play::resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
}

/// Aftermath Analyst mills three on entering, and sacrificing it returns every
/// land card in its owner's graveyard tapped (never a nonland card or the
/// opponent's lands).
#[test]
fn aftermath_analyst_returns_only_your_land_cards_tapped() {
    use crate::support::{
        game::{enter_battlefield, pin_top, plant_in_graveyard},
        inspect::{tapped, zone_of},
        play::{activate, resolve_everything},
    };

    let mut s = five_color_setup(&["Aftermath Analyst", "Lightning Bolt"]);
    pin_top(&mut s, &["Forest", "Forest", "Mountain"]);
    let analyst = enter_battlefield(&mut s, "Aftermath Analyst");
    resolve_everything(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 3);
    let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    let theirs = plant_in_graveyard(&mut s, 1, "Island");
    activate(&mut s, analyst, 0);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Forest").len(), 2);
    assert_eq!(s.battlefield_permanents_named(0, "Mountain").len(), 1);
    for land in s
        .battlefield_permanents_named(0, "Forest")
        .into_iter()
        .chain(s.battlefield_permanents_named(0, "Mountain"))
    {
        assert!(tapped(&s, land));
    }
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, theirs), Some(ZoneType::Graveyard));
    assert!(s
        .battlefield_permanents_named(0, "Aftermath Analyst")
        .is_empty());
}

/// Analyze the Pollen: collect evidence 8 (CR 701.59a) is an optional
/// additional cost that widens the search; it never marks the cast kicked.
mod analyze_the_pollen {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard, Scenario},
        inspect::{library_card, offer_labels, offered_cards, top_spell, zone_of},
        play::{cast_card, choose, pay_rest, resolve_top, select_card},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::zone::ZoneType,
    };

    /// Player 0 casts Analyze the Pollen with `graveyard` already in their
    /// graveyard; returns the spell and the graveyard cards.
    fn setup(graveyard: &[&str]) -> (Scenario, Vec<managym::state::game_object::ObjectId>) {
        let mut s = five_color_setup(&[
            "Analyze the Pollen",
            "Serra Angel",
            "Gray Ogre",
            "Lightning Bolt",
            "Savannah Lions",
        ]);
        let cards: Vec<_> = graveyard
            .iter()
            .map(|name| plant_in_graveyard(&mut s, 0, name))
            .collect();
        let spell = force_new_card_in_hand(&mut s, 0, "Analyze the Pollen");
        cast_card(&mut s, spell);
        (s, cards)
    }

    fn collect(s: &mut Scenario, evidence: bool) {
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        choose(s, |action| match action {
            Action::PayCost { .. } => evidence,
            Action::Decline { .. } => !evidence,
            _ => false,
        });
    }

    fn offered_names(s: &Scenario) -> Vec<String> {
        let mut names: Vec<String> = offer_labels(s)
            .iter()
            .filter_map(|label| label.strip_prefix("Select ").map(str::to_string))
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// Without evidence only a basic land card can be found.
    #[test]
    fn without_evidence_the_search_finds_only_a_basic_land() {
        let (mut s, _) = setup(&["Serra Angel", "Gray Ogre"]);
        collect(&mut s, false);
        pay_rest(&mut s);
        assert!(!top_spell(&s).announced_costs.was_evidence_collected());
        resolve_top(&mut s);
        let names = offered_names(&s);
        assert!(!names.is_empty());
        assert!(
            names
                .iter()
                .all(|name| ["Forest", "Island", "Mountain", "Plains", "Swamp"]
                    .contains(&name.as_str())),
            "{names:?}"
        );
    }

    /// Collecting evidence exiles graveyard cards worth 8 or more and widens
    /// the search to a creature or land card; it is not kicker (CR 701.59c).
    #[test]
    fn collecting_evidence_exiles_the_graveyard_and_widens_the_search() {
        let (mut s, grave) = setup(&["Serra Angel", "Gray Ogre"]);
        collect(&mut s, true);
        if s.action_space().kind != ActionSpaceKind::PayOrNot {
            for &card in &grave {
                select_card(&mut s, card);
            }
        }
        pay_rest(&mut s);
        let spell = top_spell(&s);
        assert!(spell.announced_costs.was_evidence_collected());
        assert!(!spell.announced_costs.has_optional_additional_cost());
        resolve_top(&mut s);
        for card in grave {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        }
        let names = offered_names(&s);
        assert!(names.contains(&"Serra Angel".to_string()), "{names:?}");
        assert!(names.contains(&"Forest".to_string()), "{names:?}");
        assert!(!names.contains(&"Lightning Bolt".to_string()), "{names:?}");
        let found = library_card(&s, 0, "Serra Angel");
        assert!(offered_cards(&s).contains(&found));
        select_card(&mut s, found);
        assert_eq!(zone_of(&s, found), Some(ZoneType::Hand));
    }

    /// A graveyard worth less than 8 offers no evidence to collect.
    #[test]
    fn evidence_is_not_offered_below_its_threshold() {
        let (s, _) = setup(&["Gray Ogre", "Savannah Lions"]);
        assert_ne!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    }

    /// "The collect evidence ability allows you to find a nonbasic land."
    #[test]
    fn collecting_evidence_can_find_a_nonbasic_land() {
        let mut s = five_color_setup(&[
            "Analyze the Pollen",
            "Serra Angel",
            "Gray Ogre",
            "Shadowy Backstreet",
        ]);
        let grave: Vec<_> = ["Serra Angel", "Gray Ogre"]
            .iter()
            .map(|name| plant_in_graveyard(&mut s, 0, name))
            .collect();
        let spell = force_new_card_in_hand(&mut s, 0, "Analyze the Pollen");
        cast_card(&mut s, spell);
        collect(&mut s, true);
        if s.action_space().kind != ActionSpaceKind::PayOrNot {
            for &card in &grave {
                select_card(&mut s, card);
            }
        }
        pay_rest(&mut s);
        resolve_top(&mut s);
        let land = library_card(&s, 0, "Shadowy Backstreet");
        assert!(offered_cards(&s).contains(&land), "{:?}", offer_labels(&s));
        select_card(&mut s, land);
        assert_eq!(zone_of(&s, land), Some(ZoneType::Hand));
    }
}

mod repulsive_mutation {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::counters,
        play::{cast_card, choose_mode, pay_rest, resolve_top},
    };
    use managym::state::game_object::Target;

    /// Counters land first, so the greatest power the spell reads includes
    /// them (CR 608.2c); with no spell target the counters are still put.
    #[test]
    fn puts_x_counters_on_the_creature() {
        let mut s = five_color_setup(&["Repulsive Mutation", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let spell = force_new_card_in_hand(&mut s, 0, "Repulsive Mutation");
        cast_card(&mut s, spell);
        choose_mode(&mut s, 2);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert_eq!(counters(&s, ogre), 2);
    }

    /// With no creature left on resolution the unless-payment is {0}, which
    /// the spell's controller may still decline, and then it is countered.
    #[test]
    fn a_zero_payment_may_still_be_declined() {
        use crate::support::{
            game::move_card,
            inspect::{card_of, top_spell},
        };
        use managym::{
            agent::action::{ActionSpaceKind, ActionType},
            state::{game_object::PlayerId, zone::ZoneType},
        };
        let mut s = five_color_setup(&["Repulsive Mutation", "Gray Ogre", "Lightning Bolt"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pay_rest(&mut s);
        let bolt_spell = top_spell(&s).object;
        let spell = force_new_card_in_hand(&mut s, 0, "Repulsive Mutation");
        cast_card(&mut s, spell);
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::StackSpell(bolt_spell)));
        pay_rest(&mut s);
        move_card(&mut s, ogre_card, ZoneType::Graveyard);
        resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        assert!(s.take_action_by_type(ActionType::DeclineChoice));
        crate::support::play::settle(&mut s);
        s.assert_life(1, 20);
    }
}

const CASE: &str = "Case of the Gateway Express";

/// Each creature you control is its own damage source (CR 120.3): two Ogres
/// kill a 2/2, one does not.
#[test]
fn case_of_the_gateway_express_has_each_creature_deal_one_damage_to_the_target() {
    use crate::support::{game::clear_summoning_sickness, play::enter_until_target};
    for (ours, dies) in [(0, false), (1, false), (2, true)] {
        let mut s = five_color_setup(&[CASE, "Gray Ogre"]);
        for _ in 0..ours {
            let id = s.force_permanent_on_battlefield(0, "Gray Ogre");
            clear_summoning_sickness(&mut s, id);
        }
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        enter_until_target(&mut s, CASE);
        assert!(s.choose_target(Target::Permanent(theirs)));
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(1, "Gray Ogre").is_empty(),
            dies,
            "{ours} creatures"
        );
    }
}

fn solved(s: &Scenario, case: PermanentId) -> bool {
    use managym::state::permanent::Designation;
    s.game().state.permanents[case]
        .as_ref()
        .unwrap()
        .has_designation(Designation::Solved)
}

fn attack_with_ogres(s: &mut Scenario, attackers: usize) {
    use crate::support::{game::clear_summoning_sickness, play::attack_with_group};
    let ogres: Vec<_> = (0..attackers)
        .map(|_| {
            let id = s.force_permanent_on_battlefield(0, "Gray Ogre");
            clear_summoning_sickness(s, id);
            id
        })
        .collect();
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(s, &ogres);
    settle(s);
}

fn attack_then_end_step(attackers: usize) -> (Scenario, PermanentId) {
    let mut s = five_color_setup(&[CASE, "Gray Ogre", "Clever Impersonator"]);
    let case = s.force_permanent_on_battlefield(0, CASE);
    attack_with_ogres(&mut s, attackers);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    (s, case)
}

/// CR 720.3a: "To solve" is an intervening-if end-step trigger counting
/// attackers declared this turn; CR 720.3b: solved is a designation and the
/// static ability reads it.
#[test]
fn case_of_the_gateway_express_solves_with_three_attackers_and_pumps_the_team() {
    let (s, case) = attack_then_end_step(2);
    assert!(!solved(&s, case), "two attackers do not solve it");
    let (s, case) = attack_then_end_step(3);
    assert!(solved(&s, case));
    let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
    assert_eq!(s.game().characteristics(ogre).pt(), (3, 2));
}

/// Attackers that died in combat were still declared as attackers.
#[test]
fn case_of_the_gateway_express_counts_attackers_that_have_since_left() {
    let mut s = five_color_setup(&[CASE, "Gray Ogre"]);
    let case = s.force_permanent_on_battlefield(0, CASE);
    attack_with_ogres(&mut s, 3);
    let object = card_of(&s, s.battlefield_permanents_named(0, "Gray Ogre")[0]);
    move_card(&mut s, object, ZoneType::Graveyard);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert!(solved(&s, case));
}

/// Solved ends when the Case changes zones (CR 720.3b, 400.7).
#[test]
fn case_of_the_gateway_express_is_unsolved_after_leaving_the_battlefield() {
    let (mut s, case) = attack_then_end_step(3);
    assert!(solved(&s, case));
    let object = card_of(&s, case);
    move_card(&mut s, object, ZoneType::Hand);
    move_card(&mut s, object, ZoneType::Battlefield);
    let again = permanent_of(&s, object).expect("it re-entered");
    assert!(!solved(&s, again));
}

/// Solving removes nothing: the solved Case keeps its abilities and still
/// has its solved static pump active.
#[test]
fn case_of_the_gateway_express_keeps_its_abilities_when_solved() {
    let (s, case) = attack_then_end_step(3);
    assert!(solved(&s, case));
    assert!(!s.game().characteristics(case).abilities_lost);
    let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
    assert_eq!(s.game().characteristics(ogre).pt(), (3, 2));
}

/// Solved is a designation, not a copiable value (CR 707.2, 720.3b).
#[test]
fn case_of_the_gateway_express_copied_enters_unsolved_and_solves_on_its_own() {
    let (mut s, case) = attack_then_end_step(3);
    assert!(solved(&s, case), "the original solves first");

    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.set_player_mana_pool(0, "2UU");
    let spell = crate::support::play::cast(&mut s, "Clever Impersonator");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(case)));
    settle(&mut s);
    let copy = permanent_of(&s, spell).expect("the copy entered");
    assert_eq!(s.game().characteristics(copy).name, CASE);
    assert!(!solved(&s, copy), "solved is not copied");
    assert!(solved(&s, case));
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert!(!solved(&s, copy), "no creatures attacked this turn");
}

mod axebane_ferox {
    use super::*;
    use crate::support::{
        game::{clear_hand, five_color_unfunded_setup, force_lands, plant_in_graveyard},
        inspect::permanent,
        play::cast_only,
    };
    use managym::{agent::action::ActionType, state::game_object::PermanentId};

    fn resolve_ward(graveyard: &[&str]) -> (Scenario, PermanentId, Vec<ObjectId>) {
        let mut s = five_color_unfunded_setup(&[
            "Axebane Ferox",
            "Lightning Strike",
            "Bear Cub",
            "Hill Giant",
            "Dredger's Insight",
        ]);
        let ferox = s.force_permanent_on_battlefield(0, "Axebane Ferox");
        s.force_permanent_on_battlefield(1, "Dredger's Insight");
        force_lands(&mut s, 1, "Mountain", 4);
        clear_hand(&mut s, 0);
        clear_hand(&mut s, 1);
        s.force_card_in_hand(1, "Lightning Strike");
        let cards = graveyard
            .iter()
            .map(|name| plant_in_graveyard(&mut s, 1, name))
            .collect();
        s.advance_to_active_step(1, StepKind::Main);
        cast_only(&mut s);
        s.choose_target_named("Axebane Ferox");
        s.pass_priority();
        s.pass_priority();
        (s, ferox, cards)
    }

    #[test]
    fn insufficient_evidence_counters_without_asking() {
        let (mut s, ferox, _) = resolve_ward(&["Bear Cub"]);
        assert_ne!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        settle(&mut s);
        assert_eq!(permanent(&s, ferox).damage, 0);
    }

    #[test]
    fn declining_ward_counters_the_spell() {
        let (mut s, ferox, cards) = resolve_ward(&["Hill Giant"]);
        assert!(s.take_action_by_type(ActionType::DeclineChoice));
        settle(&mut s);
        assert_eq!(zone_of(&s, cards[0]), Some(ZoneType::Graveyard));
        assert_eq!(permanent(&s, ferox).damage, 0);
    }

    #[test]
    fn evidence_rejects_reserved_and_opponents_cards_after_many_picks() {
        let mut graveyard = ["Island", "Forest", "Swamp", "Plains"]
            .into_iter()
            .flat_map(|land| [land; 16])
            .collect::<Vec<_>>();
        graveyard.extend(["Bear Cub", "Hill Giant"]);
        let (mut s, _, cards) = resolve_ward(&graveyard);
        let opponent = plant_in_graveyard(&mut s, 0, "Hill Giant");
        // Identical lands share one offer. Reserve the actual representative each time.
        for _ in 0..64 {
            choose(
                &mut s,
                |a| matches!(a, Action::SelectCard { object, .. } if cards[..64].contains(object)),
            );
        }
        select_card(&mut s, cards[64]);
        for object in [cards[0], cards[64], opponent] {
            let mut game = s.game().clone();
            let actions = &mut game.action_space_mut().unwrap().actions;
            let index = actions.len();
            actions.push(Action::SelectCard {
                player: PlayerId(1),
                object,
            });
            assert_eq!(
                game.step(index).unwrap_err().0,
                "object cannot pay this cost"
            );
        }
        select_card(&mut s, cards[65]);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        assert!(cards
            .iter()
            .all(|&card| zone_of(&s, card) == Some(ZoneType::Exile)));
        assert_eq!(zone_of(&s, opponent), Some(ZoneType::Graveyard));
    }

    #[test]
    fn evidence_preserves_order_and_allows_extra_cards_after_four() {
        let (mut s, _, cards) = resolve_ward(&["Bear Cub", "Hill Giant", "Island"]);
        let check = |s: &Scenario, remaining: &[ObjectId], can_finish: bool| {
            let actions = &s.action_space().actions;
            let picks = actions.iter().filter_map(|action| match action {
                Action::SelectCard { object, .. } => Some(*object),
                _ => None,
            });
            assert_eq!(picks.collect::<Vec<_>>(), remaining);
            assert_eq!(
                actions.iter().any(|a| matches!(a, Action::PayCost { .. })),
                can_finish
            );
        };
        check(&s, &cards, false);
        select_card(&mut s, cards[1]);
        check(&s, &[cards[0], cards[2]], true);
        select_card(&mut s, cards[0]);
        check(&s, &cards[2..], true);
        select_card(&mut s, cards[2]);
        check(&s, &[], true);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        for card in cards {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        }
    }

    /// CR 701.59a: the cards leave together, so Dredger's Insight triggers once.
    #[test]
    fn collecting_four_mana_value_exiles_together_and_lets_the_spell_resolve() {
        for graveyard in [&["Hill Giant"][..], &["Bear Cub", "Bear Cub"]] {
            let (mut s, ferox, cards) = resolve_ward(graveyard);
            let life = s.life(1);
            assert_eq!(s.action_space().player, Some(PlayerId(1)));
            for &card in &cards {
                select_card(&mut s, card);
                assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
            }
            let prompt = s.game().decision_context(PlayerId(1)).unwrap();
            assert!(
                prompt.instruction.contains("exiled together")
                    && !prompt.instruction.contains("Submitted costs remain"),
                "{}",
                prompt.instruction
            );
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
            for &card in &cards {
                assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
            }
            settle(&mut s);
            assert_eq!(permanent(&s, ferox).damage, 3);
            assert_eq!(s.life(1), life + 1);
        }
    }
}

#[test]
fn cryptic_coat_cloaks_the_top_card_and_attaches_to_it() {
    use crate::support::{
        game::pin_top,
        inspect::{now, permanent},
        play::cast,
    };
    use managym::agent::observation::Observation;

    let mut s = five_color_setup(&["Cryptic Coat", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let card = pin_top(&mut s, &["Gray Ogre"])[0];
    cast(&mut s, "Cryptic Coat");
    settle(&mut s);

    let object = now(&s, card);
    let cloaked = s.game().lookup_current_permanent(object).unwrap();
    assert!(s.game().state[object].is_face_down());
    let view = s.game().characteristics(cloaked);
    assert_eq!((view.power, view.toughness), (3, 2));
    assert!(s.game().state[object].name.is_empty());
    let coat = crate::support::inspect::permanent_named(&s, "Cryptic Coat");
    assert_eq!(permanent(&s, coat).attached_object(), Some(object));
    // CR 701.58a: ward {2} is public, the identity is not.
    let opponent = Observation::for_player(s.game(), PlayerId(1));
    let seen = opponent
        .opponent_permanents
        .iter()
        .find(|p| p.face_down)
        .expect("cloaked permanent is visible face down");
    assert_eq!(seen.ward_cost, 2);
}

/// Cryptic Coat leaving before its entry trigger resolves still cloaks.
#[test]
fn cryptic_coat_leaving_before_its_trigger_resolves_still_cloaks() {
    use crate::support::{
        game::{move_card, pin_top},
        inspect::{now, permanent_named},
        play::{cast, resolve_top},
    };
    let mut s = five_color_setup(&["Cryptic Coat", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let card = pin_top(&mut s, &["Gray Ogre"])[0];
    cast(&mut s, "Cryptic Coat");
    resolve_top(&mut s);
    let coat = permanent_named(&s, "Cryptic Coat");
    let object = s.game().permanent_object(coat).expect("coat object");
    move_card(&mut s, object, ZoneType::Graveyard);
    resolve_top(&mut s);
    settle(&mut s);
    let object = now(&s, card);
    assert!(s.game().lookup_current_permanent(object).is_ok());
    assert!(s.game().state[object].is_face_down());
}

/// CR 701.58a vs 701.40a: a cloaked permanent has ward {2}, a manifested one
/// does not, so otherwise identical games hash apart.
#[test]
fn cloaked_and_manifested_permanents_hash_apart() {
    use crate::support::game::pin_top;
    let digest = |cloak: bool| {
        let mut s = five_color_setup(&["Gray Ogre"]);
        let card = pin_top(&mut s, &["Gray Ogre"])[0];
        if cloak {
            s.game_mut().cloak(card, PlayerId(0));
        } else {
            s.game_mut().manifest(card, PlayerId(0));
        }
        s.snapshot().state_digest().to_owned()
    };
    assert_eq!(digest(true), digest(true));
    assert_ne!(digest(true), digest(false));
}

/// CR 701.58a: cloaking from an empty library moves nothing, so the "attach
/// to it" clause has no object and Cryptic Coat stays unattached.
#[test]
fn cryptic_coat_with_an_empty_library_cloaks_nothing_and_stays_unattached() {
    use crate::support::{
        game::move_to_hand,
        inspect::{permanent, permanent_named},
        play::cast_card,
    };
    let mut s = five_color_setup(&["Cryptic Coat"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let coat_card = move_to_hand(&mut s, "Cryptic Coat");
    let library: Vec<_> = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Library, PlayerId(0))
        .to_vec();
    for object in library {
        s.game_mut()
            .state
            .place_object(object, PlayerId(0), ZoneType::Graveyard);
    }
    cast_card(&mut s, coat_card);
    settle(&mut s);
    let coat = permanent_named(&s, "Cryptic Coat");
    assert_eq!(permanent(&s, coat).attached_object(), None);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
}

/// Cryptic Coat rulings: a cloaked creature card turns face up by paying its
/// mana cost, still can after losing its abilities, and the Coat stays attached.
#[test]
fn a_cloaked_creature_turns_face_up_for_its_mana_cost_even_without_abilities() {
    use crate::support::{
        game::pin_top,
        inspect::{now, permanent, permanent_named},
        play::{cast, resolve_top},
    };
    for protected in [false, true] {
        let mut s = five_color_setup(&["Cryptic Coat", "Gray Ogre", "Witness Protection"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let card = pin_top(&mut s, &["Gray Ogre"])[0];
        cast(&mut s, "Cryptic Coat");
        settle(&mut s);
        let object = now(&s, card);
        let id = s.game().lookup_current_permanent(object).unwrap();
        if protected {
            s.set_player_mana_pool(0, "2WU");
            cast(&mut s, "Witness Protection");
            assert!(s.choose_target(managym::state::game_object::Target::Permanent(id)));
            resolve_top(&mut s);
            settle(&mut s);
            assert!(s.game().characteristics(id).abilities_lost);
        }
        s.set_player_mana_pool(0, "2R");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::TurnFaceUp { object: o, .. } if *o == object),
        );
        assert!(!s.game().state[object].is_face_down());
        assert_eq!(s.game().state[object].name, "Gray Ogre");
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
        let coat = permanent_named(&s, "Cryptic Coat");
        assert_eq!(permanent(&s, coat).attached_object(), Some(object));
    }
}

mod insidious_roots {
    use crate::support::{
        game::{five_color_setup, five_color_unfunded_setup, plant_in_graveyard},
        inspect::{counters, permanent_of},
        play::{activate, choose_mode, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    const ROOTS: &str = "Insidious Roots";

    fn plants(s: &crate::support::game::Scenario) -> Vec<managym::state::game_object::PermanentId> {
        s.battlefield_permanents_named(0, "Plant Token")
    }

    /// One or more creature cards leaving your graveyard create one Plant
    /// and put a +1/+1 counter on each Plant you control, once per batch.
    #[test]
    fn creature_cards_leaving_the_graveyard_grow_the_plants() {
        let mut s = five_color_setup(&[ROOTS, "Gray Ogre", "Craw Wurm", "Zombify", "Zombify"]);
        s.force_permanent_on_battlefield(0, ROOTS);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        crate::support::play::cast(&mut s, "Zombify");
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        settle(&mut s);
        assert_eq!(plants(&s).len(), 1);
        assert_eq!(counters(&s, plants(&s)[0]), 1);
        // A second departure makes a second Plant; both get a counter.
        let wurm = plant_in_graveyard(&mut s, 0, "Craw Wurm");
        crate::support::play::cast(&mut s, "Zombify");
        assert!(s.choose_target(Target::GraveyardCard(wurm)));
        settle(&mut s);
        let now = plants(&s);
        assert_eq!(now.len(), 2);
        let mut c: Vec<_> = now.iter().map(|&p| counters(&s, p)).collect();
        c.sort();
        assert_eq!(c, vec![1, 2]);
        let _ = (choose_mode, activate, permanent_of, ZoneType::Hand);
    }

    /// Several creature cards leaving the graveyard together (a delve cost
    /// exiling three) trigger once: one Plant, one counter.
    #[test]
    fn several_creature_cards_leaving_at_once_trigger_once() {
        use crate::support::{
            game::{force_new_card_in_hand, plant_in_graveyard},
            play::{cast_card, resolve_everything},
        };
        let mut s = five_color_unfunded_setup(&[ROOTS, "Murderous Cut", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, ROOTS);
        let target = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let cut = force_new_card_in_hand(&mut s, 0, "Murderous Cut");
        for _ in 0..3 {
            plant_in_graveyard(&mut s, 0, "Gray Ogre");
        }
        s.set_player_mana_pool(0, "1B");
        cast_card(&mut s, cut);
        assert!(s.choose_target(Target::Permanent(target)));
        resolve_everything(&mut s);
        assert_eq!(plants(&s).len(), 1, "one trigger for the whole batch");
        assert_eq!(counters(&s, plants(&s)[0]), 1);
    }

    /// Creature tokens you control (the Plant included) tap for one mana of
    /// any color; here the Plant alone pays for a {1} spell.
    #[test]
    fn creature_tokens_tap_for_any_color() {
        let mut s = five_color_unfunded_setup(&[ROOTS, "Gray Ogre", "Zombify", "Sol Ring"]);
        s.force_permanent_on_battlefield(0, ROOTS);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        s.set_player_mana_pool(0, "3B");
        crate::support::play::cast(&mut s, "Zombify");
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        settle(&mut s);
        let plant = plants(&s)[0];
        crate::support::game::ready(&mut s, "Plant Token");
        assert!(!crate::support::inspect::tapped(&s, plant));
        let ring = crate::support::game::force_new_card_in_hand(&mut s, 0, "Sol Ring");
        crate::support::play::cast_card(&mut s, ring);
        settle(&mut s);
        assert!(crate::support::inspect::tapped(&s, plant));
        assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
        let _ = (choose_mode, activate, permanent_of, ZoneType::Hand);
    }
}

/// Whenever Lazav attacks, it exiles a card from a graveyard and investigates.
#[test]
fn lazav_wearer_of_faces_attack_exiles_a_graveyard_card_and_investigates() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard},
        inspect::zone_of,
        play::{attack_with, resolve_everything},
    };
    use managym::{flow::turn::StepKind, state::game_object::Target, state::zone::ZoneType};
    const LAZAV: &str = "Lazav, Wearer of Faces";
    let mut s = five_color_setup(&[LAZAV, "Gray Ogre"]);
    let lazav = s.force_permanent_on_battlefield(0, LAZAV);
    clear_summoning_sickness(&mut s, lazav);
    let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, lazav);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
}

/// A Lazav attack trigger whose graveyard target is gone does nothing, so no Clue is made.
#[test]
fn lazav_wearer_of_faces_with_a_vanished_target_does_not_investigate() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, move_card, plant_in_graveyard},
        play::{attack_with, resolve_everything},
    };
    use managym::{flow::turn::StepKind, state::game_object::Target, state::zone::ZoneType};
    const LAZAV: &str = "Lazav, Wearer of Faces";
    let mut s = five_color_setup(&[LAZAV, "Gray Ogre"]);
    let lazav = s.force_permanent_on_battlefield(0, LAZAV);
    clear_summoning_sickness(&mut s, lazav);
    let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, lazav);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    move_card(&mut s, ogre, ZoneType::Exile);
    resolve_everything(&mut s);
    assert!(s.battlefield_permanents_named(0, "Clue Token").is_empty());
}

/// Lazav copies a creature card it exiled (linked ability), and ignores
/// noncreature cards exiled with it.
#[test]
fn lazav_wearer_of_faces_copies_only_a_creature_card_it_exiled() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard},
        inspect::offer_labels,
        play::{activate_first, attack_with, resolve_everything},
    };
    use managym::{flow::turn::StepKind, state::game_object::Target};
    const LAZAV: &str = "Lazav, Wearer of Faces";
    let mut s = five_color_setup(&[LAZAV, "Gray Ogre"]);
    let lazav = s.force_permanent_on_battlefield(0, LAZAV);
    clear_summoning_sickness(&mut s, lazav);
    let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, lazav);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    resolve_everything(&mut s);
    let clue = crate::support::inspect::permanent_named(&s, "Clue Token");
    s.set_player_mana_pool(0, "2");
    activate_first(&mut s, clue);
    resolve_everything(&mut s);
    let labels = offer_labels(&s);
    assert!(!labels.is_empty(), "May offer after the Clue is sacrificed");
    s.step_action(0);
    resolve_everything(&mut s);
    assert_eq!(
        s.game().characteristics(lazav).pt(),
        (2, 2),
        "Gray Ogre copy"
    );
}

/// Lazav's "you may" copy can be declined; it stays a 1/4.
#[test]
fn lazav_wearer_of_faces_may_decline_to_become_a_copy() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard},
        inspect::offer_labels,
        play::{activate_first, attack_with, resolve_everything},
    };
    use managym::{flow::turn::StepKind, state::game_object::Target};
    const LAZAV: &str = "Lazav, Wearer of Faces";
    let mut s = five_color_setup(&[LAZAV, "Gray Ogre"]);
    let lazav = s.force_permanent_on_battlefield(0, LAZAV);
    clear_summoning_sickness(&mut s, lazav);
    let before = s.game().characteristics(lazav).pt();
    let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, lazav);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    resolve_everything(&mut s);
    let clue = crate::support::inspect::permanent_named(&s, "Clue Token");
    s.set_player_mana_pool(0, "2");
    activate_first(&mut s, clue);
    for _ in 0..6 {
        if offer_labels(&s).len() > 1 {
            break;
        }
        s.pass_priority();
    }
    let labels = offer_labels(&s);
    let decline = labels
        .iter()
        .position(|l| l.to_lowercase().contains("no") || l.to_lowercase().contains("decline"))
        .unwrap_or_else(|| panic!("no decline offer: {labels:?}"));
    s.step_action(decline);
    resolve_everything(&mut s);
    assert_eq!(s.game().characteristics(lazav).pt(), before);
}

mod teysa_opulent_oligarch {
    use crate::support::{
        game::five_color_setup,
        play::{activate, cast, settle, settle_targeting_opponent},
    };
    use managym::flow::turn::StepKind;

    fn end_step_with(life_lost: bool) -> crate::support::game::Scenario {
        let mut s = five_color_setup(&["Teysa, Opulent Oligarch", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Teysa, Opulent Oligarch");
        if life_lost {
            s.set_player_mana_pool(0, "R");
            cast(&mut s, "Lightning Bolt");
            settle_targeting_opponent(&mut s);
            assert_eq!(s.life(1), 17);
        }
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        s
    }

    #[test]
    fn investigates_at_end_step_when_an_opponent_lost_life() {
        let s = end_step_with(true);
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    }

    #[test]
    fn does_not_investigate_when_no_opponent_lost_life() {
        let s = end_step_with(false);
        assert!(s.battlefield_permanents_named(0, "Clue Token").is_empty());
    }

    #[test]
    fn a_sacrificed_clue_makes_one_spirit_each_turn() {
        let mut s = end_step_with(true);
        let clue = s.battlefield_permanents_named(0, "Clue Token")[0];
        s.set_player_mana_pool(0, "2");
        activate(&mut s, clue, 0);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Spirit Token").len(), 1);
    }
}

#[test]
fn cryptic_coat_stays_attached_when_its_cloak_turns_up_after_ward_payment() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, pin_top},
        inspect::permanent,
        play::{cast, cast_card},
    };
    use managym::agent::action::ActionType;
    let mut s = five_color_unfunded_setup(&["Serra Angel", "Cryptic Coat", "Lightning Bolt"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let angel = pin_top(&mut s, &["Serra Angel"])[0];
    s.set_player_mana_pool(0, "2U");
    cast(&mut s, "Cryptic Coat");
    settle(&mut s);
    let creature = permanent_of(&s, angel).unwrap();
    let view = s.game().characteristics(creature);
    assert_eq!((view.power, view.toughness), (3, 2));
    s.advance_to_active_step(1, StepKind::Main);
    let bolt = crate::support::game::force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.set_player_mana_pool(1, "2R");
    s.set_player_mana_pool(0, "3WW");
    let start = s.snapshot();
    let play = |s: &mut Scenario| {
        cast_card(s, bolt);
        assert!(s.choose_target(Target::Permanent(creature)));
        pass_until(s, ActionSpaceKind::PayOrNot);
        assert!(s.take_action_by_type(ActionType::PayCost));
        assert_eq!(s.game().state.players[1].mana_pool.total(), 0);
        s.pass_priority();
        choose(s, |a| matches!(a, Action::TurnFaceUp { .. }));
        settle(s);
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
        let view = s.game().characteristics(creature);
        assert_eq!((view.power, view.toughness), (5, 4));
        assert_eq!(permanent(s, creature).damage, 3);
        s.snapshot().state_digest().to_owned()
    };
    let digest = play(&mut s);
    s.restore(&start);
    assert_eq!(play(&mut s), digest);
}

/// Ill-Timed Explosion: draw two, then you may discard two; when you do, X damage
/// to each creature, X the greatest mana value among the discarded cards.
mod ill_timed_explosion {
    use crate::support::{
        game::{clear_hand, five_color_setup, force_new_card_in_hand},
        inspect::hand,
        play::{cast_card, pay_rest, select_cost_cards, settle},
    };
    use managym::agent::action::ActionSpaceKind;

    fn run(pay: bool) -> (bool, bool, usize) {
        run_with(pay, ["Gray Ogre", "Llanowar Elves"])
    }

    fn run_with(pay: bool, top: [&str; 2]) -> (bool, bool, usize) {
        let mut deck = vec![
            "Ill-Timed Explosion",
            "Gray Ogre",
            "Bear Cub",
            "Llanowar Elves",
        ];
        let extra: Vec<&str> = top
            .into_iter()
            .filter(|name| !deck.contains(name))
            .collect();
        deck.extend(extra);
        let mut s = five_color_setup(&deck);
        clear_hand(&mut s, 0);
        crate::support::game::pin_library_top(&mut s, 0, &top);
        let foe = s.force_permanent_on_battlefield(1, "Bear Cub");
        let own = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let spell = force_new_card_in_hand(&mut s, 0, "Ill-Timed Explosion");
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        while s.action_space().kind == ActionSpaceKind::Priority {
            s.pass_priority();
        }
        if pay {
            select_cost_cards(&mut s);
        } else {
            crate::support::play::choose(&mut s, |a| {
                matches!(a, managym::agent::action::Action::Decline { .. })
            });
        }
        settle(&mut s);
        (
            s.game().state.permanents[foe].is_none(),
            s.game().state.permanents[own].is_none(),
            hand(&s, 0).len(),
        )
    }

    #[test]
    fn discarding_two_deals_the_greatest_mana_value_to_each_creature() {
        // Discarded Gray Ogre (MV 3) and Llanowar Elves (MV 1): X = 3 kills both 2/2s.
        assert_eq!(run(true), (true, true, 0));
    }

    #[test]
    fn declining_keeps_the_drawn_cards_and_deals_no_damage() {
        assert_eq!(run(false), (false, false, 2));
    }

    /// Ruling 2024-02-02: a discarded card with {X} in its cost has X = 0, so
    /// two Walking Ballistas deal no damage.
    #[test]
    fn a_discarded_x_card_counts_x_as_zero() {
        assert_eq!(
            run_with(true, ["Walking Ballista", "Walking Ballista"]),
            (false, false, 0)
        );
    }
}

/// Intrude on the Mind: the controller separates the revealed top five and an
/// opponent chooses the pile (CR 700.3); the Thopter grows by the graveyard pile.
mod intrude_on_the_mind {
    use super::*;
    use crate::support::{
        game::pin_library_top,
        inspect::{hand, library},
        play::{cast, choose_mode},
    };

    /// Split the top five `face_up` / rest, let the opponent take the first
    /// pile when `take_first`, and return (hand size, graveyard cards, counters).
    fn run(face_up: usize, take_first: bool) -> (usize, usize, i32) {
        const TOP: [&str; 5] = ["Gray Ogre", "Bear Cub", "Llanowar Elves", "Opt", "Shock"];
        let mut s = five_color_setup(&[
            "Intrude on the Mind",
            "Gray Ogre",
            "Bear Cub",
            "Llanowar Elves",
            "Opt",
            "Shock",
        ]);
        s.set_player_mana_pool(0, "3UU");
        pin_library_top(&mut s, 0, &TOP);
        let top: Vec<_> = library(&s, 0).into_iter().rev().take(5).collect();
        let hand_before = hand(&s, 0).len();
        cast(&mut s, "Intrude on the Mind");
        resolve_top(&mut s);
        // The controller splits; the opponent then chooses.
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        for i in 0..5 {
            choose_mode(&mut s, usize::from(i >= face_up));
        }
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        choose_mode(&mut s, usize::from(!take_first));
        settle(&mut s);
        let grave = top
            .iter()
            .filter(|&&c| zone_of(&s, c) == Some(ZoneType::Graveyard))
            .count();
        let thopter = s.battlefield_permanents_named(0, "Thopter Token");
        let counters = thopter.first().map_or(0, |&t| counters(&s, t));
        (hand(&s, 0).len() - hand_before, grave, counters)
    }

    #[test]
    fn opponent_takes_one_pile_and_the_other_grows_the_thopter() {
        assert_eq!(run(3, true), (3, 2, 2));
        assert_eq!(run(3, false), (2, 3, 3));
    }

    #[test]
    fn an_empty_pile_is_a_legal_split() {
        // Taking all five leaves a 0/0 Thopter that dies; taking none grows it to 5/5.
        assert_eq!(run(5, true), (5, 0, 0));
        assert_eq!(run(5, false), (0, 5, 5));
    }

    /// CR 700.3 / 701.20a: once the controller has separated the piles, the
    /// whole top five is public to both viewers, on the live game and a clone.
    #[test]
    fn the_separated_piles_are_visible_to_both_viewers() {
        use managym::agent::observation::Observation;
        let mut s = five_color_setup(&["Intrude on the Mind"]);
        s.set_player_mana_pool(0, "3UU");
        let top: Vec<_> = library(&s, 0).into_iter().rev().take(5).collect();
        cast(&mut s, "Intrude on the Mind");
        resolve_top(&mut s);
        for i in 0..5 {
            choose_mode(&mut s, usize::from(i >= 3));
        }
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        let mut sampled = s.game().clone();
        sampled.determinize(PlayerId(1), 4013).unwrap();
        for game in [s.game(), &sampled] {
            let revealed = game
                .state
                .suspended_decision
                .as_ref()
                .unwrap()
                .decision
                .publicly_revealed();
            assert_eq!(revealed.len(), 5);
            assert!(top.iter().all(|c| revealed.contains(c)));
            for viewer in [PlayerId(0), PlayerId(1)] {
                let seen = Observation::for_player(game, viewer);
                let library_cards = seen
                    .agent_cards
                    .iter()
                    .chain(seen.opponent_cards.iter())
                    .filter(|c| c.zone == ZoneType::Library)
                    .count();
                assert_eq!(library_cards, 5, "viewer {viewer:?}");
            }
        }
    }

    /// Rest in Peace: the face-down pile's graveyard cards are exiled instead.
    #[test]
    fn rest_in_peace_exiles_the_piles_that_would_go_to_the_graveyard() {
        let mut s = five_color_setup(&["Intrude on the Mind", "Rest in Peace"]);
        s.force_permanent_on_battlefield(1, "Rest in Peace");
        s.set_player_mana_pool(0, "3UU");
        let top: Vec<_> = library(&s, 0).into_iter().rev().take(5).collect();
        cast(&mut s, "Intrude on the Mind");
        resolve_top(&mut s);
        for i in 0..5 {
            choose_mode(&mut s, usize::from(i >= 3));
        }
        choose_mode(&mut s, 0);
        settle(&mut s);
        let exiled = top
            .iter()
            .filter(|&&c| zone_of(&s, c) == Some(ZoneType::Exile))
            .count();
        let grave = top
            .iter()
            .filter(|&&c| zone_of(&s, c) == Some(ZoneType::Graveyard))
            .count();
        assert_eq!((exiled, grave), (2, 0));
        // CR 614.6: exiled cards add no +1/+1 counters, so the 0/0 Thopter dies.
        assert!(s
            .battlefield_permanents_named(0, "Thopter Token")
            .is_empty());
    }

    /// CR 701.20 (look at fewer cards than asked): a short library splits
    /// whatever is there.
    #[test]
    fn a_short_library_splits_the_cards_that_remain() {
        let mut s = five_color_setup(&["Intrude on the Mind"]);
        let all = library(&s, 0);
        for &c in all.iter().skip(3) {
            s.game_mut().move_object(c, ZoneType::Exile);
        }
        s.set_player_mana_pool(0, "3UU");
        let hand_before = hand(&s, 0).len();
        cast(&mut s, "Intrude on the Mind");
        assert_eq!(library(&s, 0).len(), 2);
        resolve_top(&mut s);
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 1);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len() - hand_before, 1);
        assert!(library(&s, 0).is_empty());
    }
}

/// Worldsoul's Rage deals X damage and puts up to X lands from hand and
/// graveyard onto the battlefield tapped.
#[test]
fn worldsouls_rage_deals_x_and_drops_lands_from_hand_and_graveyard() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{offered_cards, tapped},
        play::{cast, choose_mode, pass_until, select_card, settle, spend_colorless},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::game_object::{PlayerId, Target},
    };
    let mut s = five_color_setup(&["Worldsoul's Rage", "Forest", "Plains"]);
    let hand_land = force_new_card_in_hand(&mut s, 0, "Forest");
    let grave_land = plant_in_graveyard(&mut s, 0, "Plains");
    cast(&mut s, "Worldsoul's Rage");
    choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let offered = offered_cards(&s);
    assert!(offered.contains(&hand_land) && offered.contains(&grave_land));
    select_card(&mut s, hand_land);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, grave_land);
    settle(&mut s);
    s.assert_life(1, 18);
    let plains = s.battlefield_permanents_named(0, "Plains");
    assert!(tapped(&s, *plains.last().unwrap()));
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

const FEAST: &str = "Case of the Uneaten Feast";

/// Put `count` creatures onto the battlefield, resolving each Case trigger.
fn enter_creatures(s: &mut Scenario, count: usize) {
    use crate::support::play::enter_and_settle;
    for i in 0..count {
        enter_and_settle(
            s,
            if i % 2 == 0 {
                "Gray Ogre"
            } else {
                "Hill Giant"
            },
        );
    }
}

fn mark_solved(s: &mut Scenario, case: PermanentId) {
    s.game_mut().state.permanents[case]
        .as_mut()
        .unwrap()
        .set_designation(managym::state::permanent::Designation::Solved, true);
}

/// CR 720.3a: "To solve" is checked at the beginning of your end step, and
/// the Case solves only when five life was gained this turn; the solved
/// Case then stays solved on later turns (CR 720.3b).
#[test]
fn case_of_the_uneaten_feast_solves_at_the_end_step_after_five_life() {
    for (creatures, solves) in [(4, false), (5, true)] {
        let mut s = five_color_setup(&[FEAST, "Gray Ogre", "Hill Giant"]);
        let case = s.force_permanent_on_battlefield(0, FEAST);
        enter_creatures(&mut s, creatures);
        assert_eq!(s.life(0), 20 + creatures as i32);
        assert!(!solved(&s, case));
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(solved(&s, case), solves, "{creatures} creatures");
        if solves {
            s.advance_to_active_step(0, StepKind::Upkeep);
            s.advance_to_active_step(0, StepKind::End);
            settle(&mut s);
            assert!(solved(&s, case), "stays solved with no life gained");
        }
    }
}

/// CR 720.3a: the opponent's end step does not solve the Case.
#[test]
fn case_of_the_uneaten_feast_does_not_solve_on_the_opponents_turn() {
    let mut s = five_color_setup(&[FEAST, "Gray Ogre", "Hill Giant"]);
    let case = s.force_permanent_on_battlefield(0, FEAST);
    s.advance_to_active_step(1, StepKind::Upkeep);
    enter_creatures(&mut s, 5);
    s.advance_to_active_step(1, StepKind::End);
    settle(&mut s);
    assert!(!solved(&s, case));
}

/// CR 702.169: the Solved ability is offered only once solved, and gives
/// creature cards already in the graveyard a cast permission until end of
/// turn (CR 611.2c): one that arrives afterwards gets none.
#[test]
fn case_of_the_uneaten_feast_grants_casting_to_the_creature_cards_present() {
    use crate::support::play::{castable, offers_ability};
    let mut s = five_color_setup(&[FEAST, "Gray Ogre", "Hill Giant"]);
    let case = s.force_permanent_on_battlefield(0, FEAST);
    s.force_permanent_on_battlefield(0, "Plains");
    let early = crate::support::game::plant_in_graveyard(&mut s, 0, "Gray Ogre");
    assert!(!offers_ability(&mut s, case, 0), "unsolved Case");
    mark_solved(&mut s, case);
    assert!(offers_ability(&mut s, case, 0), "solved Case");
    assert!(!castable(&mut s, early), "no permission before activation");
    activate(&mut s, case, 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, early), Some(ZoneType::Graveyard));
    assert!(castable(&mut s, early), "present creature card");
    let late = crate::support::game::plant_in_graveyard(&mut s, 0, "Hill Giant");
    assert!(!castable(&mut s, late), "arrived after resolution");
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!castable(&mut s, early), "expires at end of turn");
}

/// A solved Case keeps its other abilities, and a permanent that becomes a
/// copy of a solved Case is not solved (CR 720.3).
#[test]
fn case_of_the_uneaten_feast_keeps_its_abilities_and_solved_is_not_copiable() {
    use crate::support::play::{cast, spend_colorless};
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&[FEAST, "Gray Ogre", "Clever Impersonator"]);
    let case = s.force_permanent_on_battlefield(0, FEAST);
    mark_solved(&mut s, case);
    let life = s.life(0);
    enter_creatures(&mut s, 1);
    assert_eq!(s.life(0), life + 1, "the lifegain trigger survives solving");
    let copier = cast(&mut s, "Clever Impersonator");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(case)));
    settle(&mut s);
    let copy = permanent_of(&s, copier).unwrap();
    assert_eq!(s.game().characteristics(copy).name, FEAST);
    assert!(solved(&s, case));
    assert!(!solved(&s, copy));
}

/// CR 720.3: a static ability conditioned on the Case being solved applies
/// once it is solved, and stops applying when the Case is not.
#[test]
fn a_static_gated_on_a_solved_case_applies_only_while_solved() {
    use managym::state::{
        ability::Condition,
        card::{StaticAbility, StaticScope},
        predicate::CardPredicate,
    };
    let mut s = five_color_setup(&[FEAST, "Gray Ogre", "Hill Giant"]);
    let case = s.force_permanent_on_battlefield(0, FEAST);
    let case_object = card_of(&s, case);
    s.game_mut().state[case_object]
        .statics
        .push(StaticAbility::continuous(
            StaticScope::you_control(CardPredicate::creature()),
            Some(Condition::SourceMatches(CardPredicate::default().with(
                |fields| fields.designation = Some(managym::state::permanent::Designation::Solved),
            ))),
            vec![Modification::pump(1, 1)],
        ));
    enter_creatures(&mut s, 5);
    let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
    assert_eq!(s.game().characteristics(ogre).power, 2, "unsolved");
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert!(solved(&s, case), "the real Solve effect ran");
    assert_eq!(s.game().characteristics(ogre).power, 3, "solved");
}

/// CR 720.3b + CR 400.7: the Solved designation is a permanent's status, so
/// a Case that leaves the battlefield returns unsolved.
#[test]
fn a_solved_case_that_leaves_the_battlefield_returns_unsolved() {
    let mut s = five_color_setup(&[FEAST]);
    let case = s.force_permanent_on_battlefield(0, FEAST);
    mark_solved(&mut s, case);
    let case_object = card_of(&s, case);
    let in_hand = move_card(&mut s, case_object, ZoneType::Hand);
    assert_eq!(zone_of(&s, in_hand), Some(ZoneType::Hand));
    let back = move_card(&mut s, in_hand, ZoneType::Battlefield);
    let again = permanent_of(&s, back).expect("the Case returned");
    assert!(!solved(&s, again));
}

/// Deadly Cover-Up: collect evidence 6 (CR 701.59), then any-number named
/// search with a draw per card exiled from the searched hand (CR 701.23b).
mod deadly_cover_up {
    use crate::support::{
        game::{move_from_library, plant_in_graveyard, Scenario},
        inspect::{card_of, offered_cards, zone_of},
        play::{choose, pay_rest, resolve_top, select_card, settle},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::PlayerId, zone::ZoneType},
    };

    /// Casts Deadly Cover-Up from a funded hand; the caster's graveyard and the
    /// opponent's cards are set by the caller beforehand.
    fn cast_deadly_cover_up(s: &mut Scenario) {
        use crate::support::{game::force_new_card_in_hand, play::cast_card};
        s.set_player_mana_pool(0, "3BB");
        let spell = force_new_card_in_hand(s, 0, "Deadly Cover-Up");
        cast_card(s, spell);
    }

    fn cast_cover_up_with_evidence(s: &mut Scenario) {
        let ogre = plant_in_graveyard(s, 0, "Gray Ogre");
        let giant = plant_in_graveyard(s, 0, "Hill Giant");
        cast_deadly_cover_up(s);
        choose(s, |a| matches!(a, Action::PayCost { .. }));
        select_card(s, ogre);
        select_card(s, giant);
        choose(s, |a| matches!(a, Action::PayCost { .. }));
        pay_rest(s);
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
        use crate::support::inspect::top_spell;
        let mut s = evidence_setup();
        plant_in_graveyard(&mut s, 0, "Gray Ogre"); // mana value 3
        plant_in_graveyard(&mut s, 0, "Forest"); // mana value 0
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let giant_card = card_of(&s, giant);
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
        use crate::support::inspect::has_action;
        let mut s = evidence_setup();
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre"); // 3
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant"); // 4
        let forest = plant_in_graveyard(&mut s, 0, "Forest"); // 0
        cast_deadly_cover_up(&mut s);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        assert!(!has_action(&s, |a| matches!(a, Action::PayCost { .. })));
        select_card(&mut s, giant); // 4 so far: still short of 6
        assert!(!has_action(&s, |a| matches!(a, Action::PayCost { .. })));
        select_card(&mut s, ogre); // 7: overshoot is legal
        assert!(has_action(&s, |a| matches!(a, Action::PayCost { .. })));
        assert_eq!(
            offered_cards(&s),
            [forest],
            "the 0-value Forest may be added"
        );
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        pay_rest(&mut s);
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
        use managym::cards::tokens::{name_value, TokenKind};

        let mut s = evidence_setup();
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let ogre_ally = s.force_permanent_on_battlefield(0, "Savannah Lions");
        let giant_card = card_of(&s, giant);
        let ally_card = card_of(&s, ogre_ally);
        let in_hand_a = move_from_library(&mut s, 1, "Hill Giant", ZoneType::Hand);
        let in_hand_b = move_from_library(&mut s, 1, "Hill Giant", ZoneType::Hand);
        let in_library = crate::support::inspect::library_card(&s, 1, "Hill Giant");
        let hand_before = s.zone_size(1, ZoneType::Hand);
        cast_cover_up_with_evidence(&mut s);
        resolve_top(&mut s);
        // Every creature died; the opponent's graveyard holds the only card.
        assert_eq!(zone_of(&s, ally_card), Some(ZoneType::Graveyard));
        select_card(&mut s, giant_card);
        // The pending draw count changes only for copies taken from hand.
        for (count, card) in [(0, in_hand_a), (1, in_library), (1, in_hand_b)] {
            let field = (TokenKind::Text as u16, name_value("exiled from hand"));
            for viewer in [PlayerId(0), PlayerId(1)] {
                let projected = s
                    .game()
                    .continuation_frames(viewer)
                    .iter()
                    .find_map(|frame| {
                        frame
                            .effect_execution
                            .windows(2)
                            .find(|pair| pair[0] == field)
                            .map(|pair| pair[1])
                    });
                assert_eq!(
                    projected,
                    (viewer == PlayerId(0)).then_some((TokenKind::Integer as u16, count))
                );
            }
            select_card(&mut s, card);
        }
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        for card in [in_hand_a, in_hand_b, in_library, giant_card] {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        }
        // Two hand copies left the hand; two cards were drawn.
        assert_eq!(s.zone_size(1, ZoneType::Hand), hand_before);
    }

    /// The owner draws one card per card exiled from hand: exiling only the
    /// library copy draws none.
    #[test]
    fn deadly_cover_up_library_only_exile_draws_nothing() {
        let mut s = evidence_setup();
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let giant_card = card_of(&s, giant);
        let in_library = crate::support::inspect::library_card(&s, 1, "Hill Giant");
        let hand_before = s.zone_size(1, ZoneType::Hand);
        cast_cover_up_with_evidence(&mut s);
        resolve_top(&mut s);
        select_card(&mut s, giant_card);
        select_card(&mut s, in_library);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, in_library), Some(ZoneType::Exile));
        assert_eq!(s.zone_size(1, ZoneType::Hand), hand_before);
    }

    /// An opponent with no graveyard card after the board wipe has nothing to
    /// name: the exile, search, shuffle and draw are all skipped.
    #[test]
    fn deadly_cover_up_with_an_empty_opponent_graveyard_does_nothing_more() {
        let mut s = evidence_setup();
        move_from_library(&mut s, 1, "Hill Giant", ZoneType::Hand);
        let hand_before = s.zone_size(1, ZoneType::Hand);
        let library_before = s.zone_size(1, ZoneType::Library);
        cast_cover_up_with_evidence(&mut s);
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
        use crate::support::game::shorten_library;
        let mut s = evidence_setup();
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let giant_card = card_of(&s, giant);
        let in_hand = move_from_library(&mut s, 1, "Hill Giant", ZoneType::Hand);
        shorten_library(&mut s, 1, 0);
        cast_cover_up_with_evidence(&mut s);
        resolve_top(&mut s);
        select_card(&mut s, giant_card);
        select_card(&mut s, in_hand);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, in_hand), Some(ZoneType::Exile));
        s.assert_winner(0);
    }

    /// Exiling two cards from your graveyard to collect evidence is one batch:
    /// Kheru Goldkeeper makes a single Treasure during your turn.
    #[test]
    fn deadly_cover_up_evidence_is_one_leave_graveyard_batch() {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "Deadly Cover-Up",
            "Hill Giant",
            "Gray Ogre",
            "Kheru Goldkeeper",
        ]);
        s.force_permanent_on_battlefield(0, "Kheru Goldkeeper");
        cast_cover_up_with_evidence(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    }

    /// CR 707.10 + 701.59: a Forked Deadly Cover-Up is a copy of a spell whose
    /// evidence was collected, so the copy exiles a card from its own controller's
    /// opponent's graveyard without anyone collecting evidence again.
    #[test]
    fn deadly_cover_up_copy_keeps_the_collected_evidence() {
        use crate::support::{
            game::force_new_card_in_hand,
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
        let forest = plant_in_graveyard(&mut s, 0, "Forest");
        cast_cover_up_with_evidence(&mut s);
        let cover_up = top_spell(&s).object;
        let fork = crate::support::game::force_new_card_in_hand(&mut s, 1, "Fork");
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
        select_card(&mut s, forest);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        assert_eq!(zone_of(&s, forest), Some(ZoneType::Exile));
    }

    /// CR 601.2a: a Cover-Up cast from the graveyard is already on the stack, so
    /// it cannot be exiled to pay for its own evidence.
    #[test]
    fn deadly_cover_up_cast_from_the_graveyard_cannot_exile_itself() {
        use crate::support::{game::force_new_card_in_hand, inspect::top_spell, play::cast_card};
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
        let mut s = evidence_setup();
        let forest = plant_in_graveyard(&mut s, 1, "Forest");
        cast_cover_up_with_evidence(&mut s);
        resolve_top(&mut s);
        select_card(&mut s, forest);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, forest), Some(ZoneType::Exile));
    }
}

fn board(names: &[&str]) -> Scenario {
    let mut s = five_color_setup(names);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s
}

fn pt(s: &Scenario, id: PermanentId) -> (i32, i32) {
    s.game().characteristics(id).pt()
}

fn enchant(s: &mut Scenario, aura: &str, target: PermanentId) {
    crate::support::play::cast(s, aura);
    assert!(s.choose_target(Target::Permanent(target)));
    settle(s);
}

fn end_step(s: &mut Scenario) {
    s.advance_to_active_step(0, StepKind::End);
    settle(s);
}

mod auras_and_lands_part_2 {
    use super::{board, enchant, pt};
    use crate::support::{
        game::{clear_summoning_sickness, move_card},
        inspect::{card_of, keywords, permanent, permanent_named, tapped, zone_of},
        play::{activate, attack_with_group, cast, pass_until, play_land, resolve_top, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{
            card::Keyword,
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    #[test]
    fn fae_flight_grants_hexproof_only_until_end_of_turn() {
        let mut s = board(&["Fae Flight", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        enchant(&mut s, "Fae Flight", giant);
        assert_eq!(pt(&s, giant), (4, 3));
        let k = keywords(&s, giant);
        assert!(k.has(Keyword::Flying) && k.has(Keyword::Hexproof));
        s.advance_to_active_step(1, StepKind::Main);
        let k = keywords(&s, giant);
        assert!(k.has(Keyword::Flying) && !k.has(Keyword::Hexproof));
        assert_eq!(pt(&s, giant), (4, 3));
    }

    #[test]
    fn coerced_to_kill_takes_the_creature_as_a_one_one_assassin_with_deathtouch() {
        let mut s = board(&["Coerced to Kill", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        enchant(&mut s, "Coerced to Kill", giant);
        assert_eq!(permanent(&s, giant).controller, PlayerId(0));
        assert_eq!(pt(&s, giant), (1, 1));
        assert!(keywords(&s, giant).has(Keyword::Deathtouch));
        assert!(s
            .game()
            .characteristics(giant)
            .subtypes
            .iter()
            .any(|x| x == "Assassin"));
        assert!(s
            .game()
            .characteristics(giant)
            .subtypes
            .iter()
            .any(|x| x == "Giant"));
    }

    #[test]
    fn convenient_target_suspects_pumps_and_returns_from_the_graveyard() {
        let mut s = board(&["Convenient Target", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        enchant(&mut s, "Convenient Target", giant);
        assert_eq!(pt(&s, giant), (4, 4));
        assert!(keywords(&s, giant).has(Keyword::Menace));
        let aura = card_of(&s, permanent_named(&s, "Convenient Target"));
        // The Aura leaving does not unsuspect the creature.
        move_card(&mut s, aura, ZoneType::Graveyard);
        assert_eq!(pt(&s, giant), (3, 3));
        assert!(keywords(&s, giant).has(Keyword::Menace));
        let card = crate::support::inspect::now(&s, aura);
        crate::support::play::activate_card(&mut s, card, 0);
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
    }

    #[test]
    fn dramatic_accusation_taps_holds_down_and_shuffles_the_creature_away() {
        let mut s = board(&["Dramatic Accusation", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        enchant(&mut s, "Dramatic Accusation", giant);
        assert!(tapped(&s, giant));
        assert!(s.game().doesnt_untap(giant));
        let aura = permanent_named(&s, "Dramatic Accusation");
        let opponent_library = s.zone_size(1, ZoneType::Library);
        activate(&mut s, aura, 0);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
        assert_eq!(s.zone_size(1, ZoneType::Library), opponent_library + 1);
    }

    #[test]
    fn burden_of_proof_rewards_your_detectives_and_shrinks_everything_else() {
        let mut s = board(&["Burden of Proof", "Novice Inspector", "Hill Giant"]);
        let detective = s.force_permanent_on_battlefield(0, "Novice Inspector");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let theirs = s.force_permanent_on_battlefield(1, "Novice Inspector");
        enchant(&mut s, "Burden of Proof", detective);
        assert_eq!(pt(&s, detective), (3, 4));
        let mut s2 = board(&["Burden of Proof", "Novice Inspector", "Hill Giant"]);
        let giant2 = s2.force_permanent_on_battlefield(0, "Hill Giant");
        enchant(&mut s2, "Burden of Proof", giant2);
        assert_eq!(pt(&s2, giant2), (1, 1));
        let _ = (giant, theirs);
        let mut s3 = board(&["Burden of Proof", "Novice Inspector"]);
        let theirs3 = s3.force_permanent_on_battlefield(1, "Novice Inspector");
        enchant(&mut s3, "Burden of Proof", theirs3);
        assert_eq!(
            pt(&s3, theirs3),
            (1, 1),
            "an opposing Detective is base 1/1"
        );
    }

    #[test]
    fn due_diligence_pumps_a_different_creature_until_end_of_turn() {
        let mut s = board(&["Due Diligence", "Hill Giant"]);
        let host = s.force_permanent_on_battlefield(0, "Hill Giant");
        let other = s.force_permanent_on_battlefield(0, "Hill Giant");
        cast(&mut s, "Due Diligence");
        assert!(s.choose_target(Target::Permanent(host)));
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(
            !s.choose_target(Target::Permanent(host)),
            "the enchanted creature is not a legal second target"
        );
        assert!(s.choose_target(Target::Permanent(other)));
        settle(&mut s);
        assert_eq!(pt(&s, host), (5, 5));
        assert_eq!(pt(&s, other), (5, 5));
        assert!(keywords(&s, other).has(Keyword::Vigilance));
        s.advance_to_active_step(1, StepKind::Main);
        assert_eq!(pt(&s, other), (3, 3));
        assert_eq!(pt(&s, host), (5, 5));
    }

    #[test]
    fn curious_inquiry_investigates_on_combat_damage_to_a_player() {
        let mut s = board(&["Curious Inquiry", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        clear_summoning_sickness(&mut s, giant);
        enchant(&mut s, "Curious Inquiry", giant);
        assert_eq!(pt(&s, giant), (4, 4));
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[giant]);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    }

    #[test]
    fn public_thoroughfare_is_sacrificed_unless_you_tap_an_artifact_or_land() {
        let mut s = board(&["Public Thoroughfare", "Forest"]);
        s.force_permanent_on_battlefield(0, "Forest");
        let land = play_land(&mut s, "Public Thoroughfare");
        resolve_top(&mut s);
        assert!(
            s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. }))
                && s.action_space()
                    .actions
                    .iter()
                    .any(|a| matches!(a, Action::Decline { .. })),
            "the tap-or-sacrifice choice is offered"
        );
        crate::support::play::choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut s);
        assert!(s.game().state.permanents[land].is_some());
        assert!(tapped(&s, s.battlefield_permanents_named(0, "Forest")[0]));
        assert!(tapped(&s, land), "enters tapped");
    }

    #[test]
    fn public_thoroughfare_is_sacrificed_when_the_cost_is_declined() {
        let mut s = board(&["Public Thoroughfare", "Forest"]);
        s.force_permanent_on_battlefield(0, "Forest");
        let land = play_land(&mut s, "Public Thoroughfare");
        resolve_top(&mut s);
        crate::support::play::choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert!(s.game().state.permanents[land].is_none());
    }

    #[test]
    fn undergrowth_recon_returns_a_land_card_tapped_each_upkeep() {
        let mut s = board(&["Undergrowth Recon", "Forest"]);
        s.force_permanent_on_battlefield(0, "Undergrowth Recon");
        let forest = crate::support::game::force_new_card_in_hand(&mut s, 0, "Forest");
        let forest = move_card(&mut s, forest, ZoneType::Graveyard);
        s.advance_to_active_step(0, StepKind::Upkeep);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::GraveyardCard(forest)));
        settle(&mut s);
        let back = s.battlefield_permanents_named(0, "Forest");
        assert!(back.iter().any(|&p| tapped(&s, p)));
    }
}

mod cases_part_2 {
    use super::{board, end_step, mark_solved, pt, solved};
    use crate::support::{
        game::{
            clear_hand, clear_summoning_sickness, five_color_unfunded_setup, force_lands,
            force_new_card_in_hand, move_card, pin_library_top,
        },
        inspect::{
            can_cast, can_play_land, card_of, counters, hand, keywords, permanent_named,
            stack_text, tapped,
        },
        play::{activate, attack_with_group, cast, play_land, resolve_top, select_card, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{card::Keyword, game_object::Target, zone::ZoneType},
    };

    const PULSE: &str = "Case of the Crimson Pulse";
    const FALCON: &str = "Case of the Filched Falcon";
    const HOTHOUSE: &str = "Case of the Locked Hothouse";
    const PROOF: &str = "Case of the Pilfered Proof";
    const PACT: &str = "Case of the Shattered Pact";
    const SKELETON: &str = "Case of the Stashed Skeleton";
    const GARDEN: &str = "Case of the Trampled Garden";

    #[test]
    fn crimson_pulse_discards_one_card_then_draws_two() {
        let mut s = board(&[PULSE, "Gray Ogre"]);
        clear_hand(&mut s, 0);
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        cast(&mut s, PULSE);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 2);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
    }

    #[test]
    fn crimson_pulse_with_an_empty_hand_discards_nothing_and_still_draws_two() {
        let mut s = board(&[PULSE]);
        clear_hand(&mut s, 0);
        cast(&mut s, PULSE);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 2);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 0);
    }

    #[test]
    fn crimson_pulse_solves_only_with_no_cards_in_hand() {
        for (cards, solves) in [(1, false), (0, true)] {
            let mut s = board(&[PULSE, "Gray Ogre"]);
            let case = s.force_permanent_on_battlefield(0, PULSE);
            clear_hand(&mut s, 0);
            for _ in 0..cards {
                force_new_card_in_hand(&mut s, 0, "Gray Ogre");
            }
            end_step(&mut s);
            assert_eq!(solved(&s, case), solves, "{cards} cards in hand");
        }
    }

    /// The to-solve condition is checked again on resolution: a card that
    /// reaches the hand while the trigger waits keeps the Case unsolved.
    #[test]
    fn crimson_pulse_rechecks_its_condition_on_resolution() {
        let mut s = board(&[PULSE, "Gray Ogre"]);
        let case = s.force_permanent_on_battlefield(0, PULSE);
        clear_hand(&mut s, 0);
        s.advance_to_active_step(0, StepKind::End);
        assert!(
            !stack_text(&s).is_empty(),
            "the to-solve trigger is waiting"
        );
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        settle(&mut s);
        assert!(!solved(&s, case));
    }

    #[test]
    fn crimson_pulse_solved_discards_the_hand_and_draws_two_each_upkeep() {
        let mut s = board(&[PULSE, "Gray Ogre"]);
        let case = s.force_permanent_on_battlefield(0, PULSE);
        clear_hand(&mut s, 0);
        for _ in 0..3 {
            force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        }
        mark_solved(&mut s, case);
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle(&mut s);
        assert!(hand(&s, 0).len() <= 3, "the old hand was discarded");
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 3);
    }

    #[test]
    fn filched_falcon_investigates_and_solves_with_three_artifacts() {
        for (artifacts, solves) in [(2, false), (3, true)] {
            let mut s = five_color_unfunded_setup(&[FALCON, "Sol Ring"]);
            let case = s.force_permanent_on_battlefield(0, FALCON);
            force_lands(&mut s, 0, "Sol Ring", artifacts);
            end_step(&mut s);
            assert_eq!(solved(&s, case), solves, "{artifacts} artifacts");
        }
        let mut s = board(&[FALCON]);
        cast(&mut s, FALCON);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    }

    #[test]
    fn filched_falcon_sacrifice_makes_a_noncreature_artifact_a_flying_bird() {
        let mut s = board(&[FALCON, "Sol Ring"]);
        let case = s.force_permanent_on_battlefield(0, FALCON);
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        assert!(!crate::support::play::offers_ability(&mut s, case, 0));
        mark_solved(&mut s, case);
        activate(&mut s, case, 0);
        assert!(s.choose_target(Target::Permanent(ring)));
        settle(&mut s);
        assert!(s.game().state.permanents[case].is_none(), "sacrificed");
        assert_eq!(counters(&s, ring), 4);
        assert_eq!(pt(&s, ring), (4, 4));
        assert!(keywords(&s, ring).has(Keyword::Flying));
        let c = s.game().characteristics(ring);
        assert!(c.subtypes.iter().any(|x| x == "Bird"));
        assert!(c.types.types.iter().any(|x| format!("{x:?}") == "Artifact"));
    }

    #[test]
    fn locked_hothouse_solves_at_seven_lands() {
        for (lands, solves) in [(6, false), (7, true)] {
            let mut s = five_color_unfunded_setup(&[HOTHOUSE, "Forest", "Plains"]);
            let case = s.force_permanent_on_battlefield(0, HOTHOUSE);
            force_lands(&mut s, 0, "Forest", lands.min(4));
            force_lands(&mut s, 0, "Plains", lands - lands.min(4));
            end_step(&mut s);
            assert_eq!(solved(&s, case), solves, "{lands} lands");
        }
    }

    #[test]
    fn locked_hothouse_grants_an_additional_land_play() {
        let mut s = board(&[HOTHOUSE, "Forest"]);
        s.force_permanent_on_battlefield(0, HOTHOUSE);
        s.advance_to_active_step(0, StepKind::Main);
        play_land(&mut s, "Forest");
        play_land(&mut s, "Forest");
    }

    #[test]
    fn locked_hothouse_solved_plays_from_the_top_of_the_library_by_type() {
        let mut s = board(&[
            HOTHOUSE,
            "Forest",
            "Plains",
            "Mountain",
            "Gray Ogre",
            "Lightning Bolt",
        ]);
        let case = s.force_permanent_on_battlefield(0, HOTHOUSE);
        force_lands(&mut s, 0, "Forest", 4);
        force_lands(&mut s, 0, "Plains", 4);
        s.advance_to_active_step(0, StepKind::Main);
        let top = pin_library_top(&mut s, 0, &["Mountain"])[0];
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_play_land(&s, top), "unsolved Case grants nothing");
        end_step(&mut s);
        assert!(solved(&s, case));
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        for (name, castable, land) in [
            ("Gray Ogre", true, false),
            ("Lightning Bolt", false, false),
            ("Mountain", false, true),
        ] {
            let top = pin_library_top(&mut s, 0, &[name])[0];
            s.set_player_mana_pool(0, "RRRRR");
            s.game_mut().scenario_refresh_priority().unwrap();
            assert_eq!(can_cast(&s, top), castable, "{name} cast");
            assert_eq!(can_play_land(&s, top), land, "{name} land");
        }
    }

    #[test]
    fn pilfered_proof_counters_the_detective_and_a_solved_case_adds_a_clue() {
        for (is_solved, clues) in [(false, 1), (true, 2)] {
            let mut s = board(&[PROOF, "Novice Inspector"]);
            let case = s.force_permanent_on_battlefield(0, PROOF);
            if is_solved {
                mark_solved(&mut s, case);
            }
            cast(&mut s, "Novice Inspector");
            settle(&mut s);
            let inspector = permanent_named(&s, "Novice Inspector");
            assert_eq!(counters(&s, inspector), 1);
            assert_eq!(
                s.battlefield_permanents_named(0, "Clue Token").len(),
                clues,
                "solved: {is_solved}"
            );
        }
    }

    #[test]
    fn pilfered_proof_solves_with_three_detectives() {
        for (detectives, solves) in [(2, false), (3, true)] {
            let mut s = board(&[PROOF, "Novice Inspector"]);
            let case = s.force_permanent_on_battlefield(0, PROOF);
            for _ in 0..detectives {
                s.force_permanent_on_battlefield(0, "Novice Inspector");
            }
            end_step(&mut s);
            assert_eq!(solved(&s, case), solves, "{detectives} detectives");
        }
    }

    #[test]
    fn shattered_pact_fetches_a_basic_land_and_grants_combat_keywords_when_solved() {
        let mut s = board(&[PACT, "Forest", "Gray Ogre"]);
        cast(&mut s, PACT);
        resolve_top(&mut s);
        resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        let before = hand(&s, 0).len();
        let forest = crate::support::inspect::library_card(&s, 0, "Forest");
        select_card(&mut s, forest);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before + 1);
        let case = permanent_named(&s, PACT);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        mark_solved(&mut s, case);
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        settle(&mut s);
        let k = keywords(&s, ogre);
        assert!(
            k.has(Keyword::Flying) && k.has(Keyword::DoubleStrike) && k.has(Keyword::Vigilance)
        );
    }

    #[test]
    fn shattered_pact_solves_with_five_colors_among_permanents() {
        let colored = [
            "Serra Angel",
            "Lord of Atlantis",
            "Hypnotic Specter",
            "Giant Spider",
            "Hill Giant",
        ];
        for (count, solves) in [(4, false), (5, true)] {
            let mut s = board(&[&[PACT][..], &colored[..]].concat());
            let case = s.force_permanent_on_battlefield(0, PACT);
            for name in &colored[..count] {
                s.force_permanent_on_battlefield(0, name);
            }
            end_step(&mut s);
            assert_eq!(solved(&s, case), solves, "{count} colors");
        }
    }

    #[test]
    fn stashed_skeleton_makes_a_suspected_skeleton_and_solves_when_it_is_gone() {
        let mut s = board(&[SKELETON]);
        let case = cast(&mut s, SKELETON);
        let _ = case;
        settle(&mut s);
        let case = permanent_named(&s, SKELETON);
        let token = permanent_named(&s, "Skeleton Token");
        assert_eq!(pt(&s, token), (2, 1));
        assert!(keywords(&s, token).has(Keyword::Menace));
        end_step(&mut s);
        assert!(!solved(&s, case), "a suspected Skeleton remains");
        let object = card_of(&s, token);
        move_card(&mut s, object, ZoneType::Graveyard);
        s.advance_to_active_step(1, StepKind::Upkeep);
        end_step(&mut s);
        assert!(solved(&s, case));
    }

    #[test]
    fn stashed_skeleton_solved_sacrifice_tutors_any_card() {
        let mut s = board(&[SKELETON, "Hill Giant"]);
        let case = s.force_permanent_on_battlefield(0, SKELETON);
        s.advance_to_active_step(0, StepKind::Main);
        assert!(!crate::support::play::offers_ability(&mut s, case, 0));
        mark_solved(&mut s, case);
        let before = hand(&s, 0).len();
        activate(&mut s, case, 0);
        resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        let giant = crate::support::inspect::library_card(&s, 0, "Hill Giant");
        select_card(&mut s, giant);
        settle(&mut s);
        assert!(s.game().state.permanents[case].is_none());
        assert_eq!(hand(&s, 0).len(), before + 1);
    }

    #[test]
    fn trampled_garden_puts_two_counters_on_a_creature_and_solves_at_eight_power() {
        let mut s = board(&[GARDEN, "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        crate::support::play::enter_until_target(&mut s, GARDEN);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(counters(&s, giant), 2);
        for (giants, solves) in [(2, false), (3, true)] {
            let mut s = board(&[GARDEN, "Hill Giant"]);
            let case = s.force_permanent_on_battlefield(0, GARDEN);
            for _ in 0..giants {
                s.force_permanent_on_battlefield(0, "Hill Giant");
            }
            end_step(&mut s);
            assert_eq!(solved(&s, case), solves, "{giants} giants");
        }
    }

    #[test]
    fn trampled_garden_solved_pumps_an_attacker_with_trample() {
        let mut s = board(&[GARDEN, "Hill Giant"]);
        let case = s.force_permanent_on_battlefield(0, GARDEN);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        clear_summoning_sickness(&mut s, giant);
        mark_solved(&mut s, case);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[giant]);
        settle(&mut s);
        assert_eq!(counters(&s, giant), 1);
        assert!(keywords(&s, giant).has(Keyword::Trample));
        let _ = tapped(&s, giant);
    }
}

mod suspect_and_mana_auras {
    use super::{board, enchant};
    use crate::support::{
        game::{five_color_unfunded_setup, move_card, Scenario},
        inspect::{card_of, keywords, permanent, permanent_named},
        play::{cast, choose, choose_mode, resolve_top, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{
            card::Keyword,
            game_object::{AttachmentTarget, PermanentId, Target},
            mana::Mana,
            permanent::Designation,
            player::ManaFloats,
            zone::ZoneType,
        },
    };

    const ALIBI: &str = "Airtight Alibi";
    const TARGET: &str = "Convenient Target";

    fn suspected(s: &Scenario, id: PermanentId) -> bool {
        permanent(s, id).has_designation(Designation::Suspected)
    }

    fn cant_block(s: &Scenario, id: PermanentId) -> bool {
        !crate::support::cards::cant_block_sources(s, id).is_empty()
    }

    #[test]
    fn airtight_alibi_unsuspects_untaps_and_grants_hexproof_until_end_of_turn() {
        let mut s = board(&[ALIBI, TARGET, "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        enchant(&mut s, TARGET, giant);
        assert!(suspected(&s, giant) && cant_block(&s, giant));
        assert!(keywords(&s, giant).has(Keyword::Menace));
        s.game_mut().state.permanents[giant]
            .as_mut()
            .unwrap()
            .tapped = true;
        enchant(&mut s, ALIBI, giant);
        assert!(!suspected(&s, giant));
        assert!(!cant_block(&s, giant));
        assert!(!keywords(&s, giant).has(Keyword::Menace));
        assert!(!permanent(&s, giant).tapped);
        assert!(keywords(&s, giant).has(Keyword::Hexproof));
        let c = s.game().characteristics(giant);
        assert_eq!((c.power, c.toughness), (6, 6));
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
        assert!(!keywords(&s, giant).has(Keyword::Hexproof));
    }

    #[test]
    fn airtight_alibi_on_an_unsuspected_creature_only_pumps_and_protects() {
        let mut s = board(&[ALIBI, "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        enchant(&mut s, ALIBI, giant);
        assert!(!suspected(&s, giant));
        assert!(keywords(&s, giant).has(Keyword::Hexproof));
        let c = s.game().characteristics(giant);
        assert_eq!((c.power, c.toughness), (5, 5));
    }

    #[test]
    fn a_creature_with_airtight_alibi_cannot_become_suspected_until_it_leaves() {
        let mut s = board(&[ALIBI, TARGET, TARGET, "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        enchant(&mut s, ALIBI, giant);
        enchant(&mut s, TARGET, giant);
        assert!(!suspected(&s, giant));
        assert!(!keywords(&s, giant).has(Keyword::Menace));
        let alibi = card_of(&s, permanent_named(&s, ALIBI));
        move_card(&mut s, alibi, ZoneType::Graveyard);
        enchant(&mut s, TARGET, giant);
        assert!(suspected(&s, giant) && cant_block(&s, giant));
        assert!(keywords(&s, giant).has(Keyword::Menace));
    }

    #[test]
    fn unsuspecting_keeps_menace_and_cant_block_from_other_sources() {
        let mut s = board(&[ALIBI, TARGET, "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        enchant(&mut s, TARGET, giant);
        let object = permanent(&s, giant).object;
        s.game_mut().apply_continuous(
            None,
            managym::state::game_object::PlayerId(0),
            [managym::state::effect::Affected::Object(object)],
            managym::state::effect::Modification::AddKeywords(managym::state::card::Keywords::of(
                &[Keyword::Menace],
            )),
            managym::state::effect::EffectDuration::Indefinite,
        );
        enchant(&mut s, ALIBI, giant);
        assert!(!suspected(&s, giant));
        assert!(
            keywords(&s, giant).has(Keyword::Menace),
            "an unrelated menace stays"
        );
        assert!(!cant_block(&s, giant));
    }

    /// Buried in the Garden on `forest`, with the Forest untapped and mana
    /// floating so a tap produces mana at priority.
    fn buried_forest(s: &mut Scenario, auras: usize) -> PermanentId {
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        let host = permanent(s, forest).object;
        for _ in 0..auras {
            let aura = s.force_permanent_on_battlefield(0, "Buried in the Garden");
            s.game_mut().state.permanents[aura]
                .as_mut()
                .unwrap()
                .attached_to = Some(AttachmentTarget::Permanent(host));
        }
        s.game_mut().mana_floats[0] = ManaFloats::All;
        s.allow_priority_floats();
        forest
    }

    fn tap(s: &mut Scenario, forest: PermanentId) {
        choose(
            s,
            |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == forest),
        );
    }

    #[test]
    fn buried_in_the_garden_adds_one_mana_of_the_chosen_color_when_the_land_taps() {
        for (mode, extra) in [(0, "GW"), (1, "GU"), (2, "GB"), (3, "GR"), (4, "GG")] {
            let mut s = five_color_unfunded_setup(&["Buried in the Garden"]);
            let forest = buried_forest(&mut s, 1);
            tap(&mut s, forest);
            assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
            choose_mode(&mut s, mode);
            assert_eq!(
                s.game().state.players[0].mana_pool,
                Mana::parse(extra),
                "mode {mode}"
            );
        }
    }

    #[test]
    fn two_buried_in_the_gardens_each_add_their_own_chosen_mana() {
        let mut s = five_color_unfunded_setup(&["Buried in the Garden"]);
        let forest = buried_forest(&mut s, 2);
        tap(&mut s, forest);
        choose_mode(&mut s, 1);
        choose_mode(&mut s, 3);
        assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("GUR"));
    }

    /// The land's controller, not the Aura's, gets the bonus mana.
    #[test]
    fn buried_in_the_garden_on_an_opponents_land_adds_mana_for_that_player() {
        let mut s = five_color_unfunded_setup(&["Buried in the Garden", "Lightning Bolt"]);
        let forest = s.force_permanent_on_battlefield(1, "Forest");
        let host = permanent(&s, forest).object;
        let aura = s.force_permanent_on_battlefield(0, "Buried in the Garden");
        s.game_mut().state.permanents[aura]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(host));
        s.game_mut().mana_floats[1] = ManaFloats::All;
        s.allow_priority_floats();
        // Seat 0 holds a Bolt on the stack so seat 1 gets priority.
        s.set_player_mana_pool(0, "R");
        let spell = crate::support::game::force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        crate::support::play::cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
        s.pass_priority();
        tap(&mut s, forest);
        choose_mode(&mut s, 2);
        assert_eq!(s.game().state.players[1].mana_pool, Mana::parse("GB"));
        assert_eq!(s.game().state.players[0].mana_pool, Mana::parse(""));
    }

    #[test]
    fn buried_in_the_garden_exiles_a_nonland_permanent_until_it_leaves() {
        let mut s = board(&["Buried in the Garden", "Forest", "Hill Giant"]);
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let card = card_of(&s, giant);
        cast(&mut s, "Buried in the Garden");
        assert!(s.choose_target(Target::Permanent(forest)));
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(
            crate::support::inspect::zone_of(&s, card),
            Some(ZoneType::Exile)
        );
        let aura = card_of(&s, permanent_named(&s, "Buried in the Garden"));
        move_card(&mut s, aura, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(
            crate::support::inspect::zone_of(&s, card),
            Some(ZoneType::Battlefield)
        );
    }
}

// Disguise (CR 702.168) and end-of-turn mana (CR 106.4) through Branch of Vitu-Ghazi.
mod branch_of_vitu_ghazi {
    use crate::support::{
        game::{five_color_setup, move_to_hand, Scenario},
        inspect::now,
        play::{cast_profile, cast_profiles, settle, spend_colorless},
    };
    use managym::{
        agent::{action::Action, action::ActionSpaceKind},
        state::{
            card::SpellProfile,
            game_object::{ObjectId, PermanentId},
        },
    };

    const BRANCH: &str = "Branch of Vitu-Ghazi";

    fn disguised(s: &mut Scenario) -> (ObjectId, PermanentId) {
        let card = move_to_hand(s, BRANCH);
        s.set_player_mana_pool(0, "3");
        cast_profile(s, card, SpellProfile::FaceDown);
        spend_colorless(s);
        settle(s);
        let object = now(s, card);
        let permanent = s.game().state.permanent_of(object).expect("entered");
        (object, permanent)
    }

    fn turn_face_up(s: &mut Scenario) {
        s.set_player_mana_pool(0, "3");
        s.game_mut().scenario_refresh_priority().unwrap();
        let index = s
            .game()
            .action_space()
            .unwrap()
            .actions
            .iter()
            .position(|a| matches!(a, Action::TurnFaceUp { .. }))
            .expect("turn face up offered");
        s.step_action(index);
        while s.action_space().kind == ActionSpaceKind::PayOrNot {
            let pay = s
                .action_space()
                .actions
                .iter()
                .position(|a| matches!(a, Action::PayCost { .. }))
                .expect("a payment");
            s.step_action(pay);
        }
        spend_colorless(s);
    }

    #[test]
    fn a_land_card_in_hand_is_castable_face_down() {
        let mut s = five_color_setup(&[BRANCH]);
        let card = move_to_hand(&mut s, BRANCH);
        s.set_player_mana_pool(0, "3");
        assert!(cast_profiles(&mut s, card).contains(&SpellProfile::FaceDown));
    }

    #[test]
    fn face_down_it_is_a_nameless_two_two_creature_with_ward_two() {
        let mut s = five_color_setup(&[BRANCH]);
        let (object, permanent) = disguised(&mut s);
        assert_eq!(s.game().state[object].name, "");
        let view = s.game().characteristics(permanent);
        assert_eq!((view.power, view.toughness), (2, 2));
        assert!(view.types.is_creature() && !view.types.is_land());
        assert!(view.colors.is_empty());
        assert!(s.game().state[object].is_cloaked(), "ward 2 face");
    }

    #[test]
    fn turning_up_is_a_special_action_that_adds_two_mana_through_the_turn() {
        let mut s = five_color_setup(&[BRANCH]);
        let (_, permanent) = disguised(&mut s);
        turn_face_up(&mut s);
        settle(&mut s);
        let view = s.game().characteristics(permanent);
        assert_eq!(view.name, BRANCH);
        assert!(view.types.is_land() && !view.types.is_creature());
        let pool = |s: &Scenario| s.game().state.players[0].mana_pool.mana().total();
        assert_eq!(pool(&s), 2);
        s.pass_priority();
        assert_eq!(pool(&s), 2, "survives the step change");
    }

    /// Casting face down is not playing a land: the land drop stays available.
    #[test]
    fn face_down_cast_does_not_use_the_land_drop() {
        let mut s = five_color_setup(&[BRANCH, "Plains"]);
        let _ = disguised(&mut s);
        let plains = move_to_hand(&mut s, "Plains");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PlayLand { object, .. } if *object == plains)));
    }

    /// The `EndOfTurn` mana persists through the turn and empties at cleanup.
    #[test]
    fn turn_up_mana_empties_at_cleanup() {
        let mut s = five_color_setup(&[BRANCH]);
        let _ = disguised(&mut s);
        turn_face_up(&mut s);
        settle(&mut s);
        let pool = |s: &Scenario| s.game().state.players[0].mana_pool.mana().total();
        s.advance_to_active_step(0, managym::flow::turn::StepKind::BeginningOfCombat);
        assert_eq!(pool(&s), 2, "survives into combat");
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
        assert_eq!(pool(&s), 0, "gone after cleanup");
    }

    /// No longer a creature once face up, it taps for {C} the turn it entered.
    #[test]
    fn face_up_land_taps_for_mana_the_turn_it_entered() {
        let mut s = five_color_setup(&[BRANCH]);
        let (_, permanent) = disguised(&mut s);
        turn_face_up(&mut s);
        settle(&mut s);
        s.allow_priority_floats();
        assert!(s.action_space().actions.iter().any(|a| matches!(
            a,
            Action::TapForMana { permanent: p, .. } | Action::ActivateAbility { permanent: p, .. }
                if *p == permanent
        )));
    }
}

/// Karlov Manor Clue Equipment, Food Equipment, and library-leaving enchantments.
mod part_1_compositions {
    use super::{board, pt};
    use crate::support::{
        game::{five_color_setup, move_card, plant_in_graveyard, put_onto_battlefield, Scenario},
        inspect::{keywords, permanent_named, zone_of},
        play::{activate, cast, resolve_top, settle, spend_colorless},
    };
    use managym::state::{
        card::Keyword,
        game_object::{PermanentId, Target},
        player::ManaPayment,
        zone::ZoneType,
    };

    fn equip(s: &mut Scenario, gear: PermanentId, index: usize, to: PermanentId) {
        activate(s, gear, index);
        assert!(s.choose_target(Target::Permanent(to)));
        settle(s);
    }

    fn deploy(name: &str) -> (Scenario, PermanentId, PermanentId) {
        let mut s = board(&[name, "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        cast(&mut s, name);
        settle(&mut s);
        let gear = permanent_named(&s, name);
        (s, gear, giant)
    }

    #[test]
    fn clue_equipment_sacrifices_itself_to_draw() {
        for name in ["Candlestick", "Knife", "Lead Pipe", "Rope", "Wrench"] {
            let (mut s, gear, _) = deploy(name);
            let hand = s.zone_size(0, ZoneType::Hand);
            activate(&mut s, gear, 0);
            settle(&mut s);
            assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1, "{name}");
            assert_eq!(
                s.zone_size(0, ZoneType::Battlefield),
                1,
                "{name} is sacrificed, leaving only the giant"
            );
        }
    }

    #[test]
    fn equipment_grants_its_printed_bonuses() {
        let (mut s, gear, giant) = deploy("Lead Pipe");
        equip(&mut s, gear, 1, giant);
        assert_eq!(pt(&s, giant), (5, 3));
        let (mut s, gear, giant) = deploy("Rope");
        equip(&mut s, gear, 1, giant);
        assert_eq!(pt(&s, giant), (4, 5));
        assert!(keywords(&s, giant).has(Keyword::Reach));
        let (mut s, gear, giant) = deploy("Wrench");
        equip(&mut s, gear, 1, giant);
        assert_eq!(pt(&s, giant), (4, 4));
        assert!(keywords(&s, giant).has(Keyword::Vigilance));
        let (mut s, gear, giant) = deploy("Krovod Haunch");
        equip(&mut s, gear, 1, giant);
        assert_eq!(pt(&s, giant), (5, 3));
    }

    #[test]
    fn knife_bonus_applies_only_on_its_controllers_turn() {
        let (mut s, gear, giant) = deploy("Knife");
        equip(&mut s, gear, 1, giant);
        assert_eq!(pt(&s, giant), (4, 3));
        assert!(keywords(&s, giant).has(Keyword::FirstStrike));
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
        assert_eq!(pt(&s, giant), (3, 3));
        assert!(!keywords(&s, giant).has(Keyword::FirstStrike));
    }

    #[test]
    fn thinking_cap_equips_detectives_for_one_and_others_for_three() {
        let mut s = board(&["Thinking Cap", "Novice Inspector", "Hill Giant"]);
        let inspector = s.force_permanent_on_battlefield(0, "Novice Inspector");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.set_player_mana_pool(0, "1");
        cast(&mut s, "Thinking Cap");
        settle(&mut s);
        let cap = permanent_named(&s, "Thinking Cap");
        s.set_player_mana_pool(0, "1");
        activate(&mut s, cap, 0);
        assert!(
            !s.choose_target(Target::Permanent(giant)),
            "not a Detective"
        );
        assert!(s.choose_target(Target::Permanent(inspector)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(pt(&s, inspector), (2, 4));
    }

    #[test]
    fn thinking_cap_equip_three_attaches_to_a_non_detective() {
        let mut s = board(&["Thinking Cap", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.set_player_mana_pool(0, "1");
        cast(&mut s, "Thinking Cap");
        settle(&mut s);
        let cap = permanent_named(&s, "Thinking Cap");
        s.set_player_mana_pool(0, "3");
        equip(&mut s, cap, 1, giant);
        assert_eq!(pt(&s, giant), (4, 5));
    }

    #[test]
    fn candlestick_gives_plus_one_and_surveils_two_when_the_creature_attacks() {
        use crate::support::{
            game::clear_summoning_sickness,
            play::{attack_with, resolve_everything},
        };
        use managym::flow::{event::GameEvent, turn::StepKind};
        let (mut s, gear, giant) = deploy("Candlestick");
        equip(&mut s, gear, 1, giant);
        assert_eq!(pt(&s, giant), (4, 4));
        clear_summoning_sickness(&mut s, giant);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        let _ = s.drain_events();
        attack_with(&mut s, giant);
        resolve_everything(&mut s);
        let surveils = s
            .drain_events()
            .iter()
            .filter(|event| matches!(event, GameEvent::Surveilled { .. }))
            .count();
        assert_eq!(surveils, 1);
    }

    #[test]
    fn lead_pipe_drains_the_opponent_when_the_equipped_creature_dies() {
        let mut s = board(&["Lead Pipe", "Hill Giant", "Lightning Bolt"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        cast(&mut s, "Lead Pipe");
        settle(&mut s);
        let gear = permanent_named(&s, "Lead Pipe");
        equip(&mut s, gear, 1, giant);
        s.assert_life(1, 20);
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(
            s.zone_size(0, ZoneType::Battlefield),
            1,
            "only the Pipe remains"
        );
        s.assert_life(1, 19);
        s.assert_life(0, 20);
    }

    #[test]
    fn soul_enervation_gives_a_creature_minus_four_minus_four_when_it_enters() {
        let mut s = board(&["Soul Enervation", "Hill Giant"]);
        let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
        let object = s.game().permanent_object(theirs).unwrap();
        cast(&mut s, "Soul Enervation");
        resolve_top(&mut s);
        let _ = s.choose_target(Target::Permanent(theirs)); // lone legal target is chosen for you
        settle(&mut s);
        assert_eq!(zone_of(&s, object), Some(ZoneType::Graveyard));
        s.assert_life(1, 20);
    }

    #[test]
    fn lost_in_the_maze_with_x_zero_taps_nothing_and_untapped_creatures_lose_hexproof() {
        use crate::support::inspect::tapped;
        let mut s = board(&["Lost in the Maze", "Hill Giant"]);
        let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.game_mut().state.permanents[mine].as_mut().unwrap().tapped = false;
        s.set_player_mana_pool(0, "UU");
        cast(&mut s, "Lost in the Maze");
        crate::support::play::choose_mode(&mut s, 0);
        resolve_top(&mut s);
        settle(&mut s);
        let _ = permanent_named(&s, "Lost in the Maze");
        assert!(!tapped(&s, mine));
        assert!(!keywords(&s, mine).has(Keyword::Hexproof), "untapped");
        s.game_mut().state.permanents[mine].as_mut().unwrap().tapped = true;
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(keywords(&s, mine).has(Keyword::Hexproof), "tapped");
        s.game_mut().state.permanents[mine].as_mut().unwrap().tapped = false;
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!keywords(&s, mine).has(Keyword::Hexproof), "untapped again");
    }

    #[test]
    fn krovod_haunch_sacrifices_itself_for_three_life_and_counts_as_a_food() {
        use crate::support::play::settle_answering_may;
        let mut s = board(&["Krovod Haunch"]);
        let haunch = put_onto_battlefield(&mut s, 0, "Krovod Haunch");
        s.game_mut().state.permanents[haunch]
            .as_mut()
            .unwrap()
            .tapped = false;
        s.set_player_mana_pool(0, "2");
        activate(&mut s, haunch, 0);
        spend_colorless(&mut s);
        settle_answering_may(&mut s, false);
        s.assert_life(0, 23);
        let history = &s.game().state.turn.history[0];
        assert_eq!(history.permanents_sacrificed, 1);
        assert_eq!(history.foods_sacrificed, 1);
        assert_eq!(history.artifacts_sacrificed, 1);
        assert_eq!(s.zone_size(0, ZoneType::Battlefield), 0);
        assert_eq!(s.battlefield_permanents_named(0, "Dog Token").len(), 0);
    }

    #[test]
    fn makeshift_binding_exiles_until_it_leaves_and_gains_two() {
        let mut s = board(&["Makeshift Binding", "Hill Giant"]);
        let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
        let object = s.game().permanent_object(theirs).unwrap();
        cast(&mut s, "Makeshift Binding");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(theirs)));
        settle(&mut s);
        assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
        assert_eq!(s.game().state.players[0].life, 22);
        let binding = permanent_named(&s, "Makeshift Binding");
        let binding_card = s.game().permanent_object(binding).unwrap();
        move_card(&mut s, binding_card, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Battlefield), 1);
    }

    fn leave_graveyard_with_regrowth(enchantment: &str) -> Scenario {
        let mut s = board(&[enchantment, "Regrowth", "Hill Giant", "Lightning Bolt"]);
        put_onto_battlefield(&mut s, 0, enchantment);
        let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        cast(&mut s, "Regrowth");
        assert!(s.choose_target(Target::GraveyardCard(bolt)));
        settle(&mut s);
        s
    }

    #[test]
    fn chalk_outline_ignores_noncreature_cards_leaving_and_triggers_for_creatures() {
        let s = leave_graveyard_with_regrowth("Chalk Outline");
        assert_eq!(
            s.zone_size(0, ZoneType::Battlefield),
            1,
            "noncreature: no token"
        );
        let mut s = board(&["Chalk Outline", "Regrowth", "Hill Giant"]);
        put_onto_battlefield(&mut s, 0, "Chalk Outline");
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        cast(&mut s, "Regrowth");
        assert!(s.choose_target(Target::GraveyardCard(giant)));
        settle(&mut s);
        let _ = permanent_named(&s, "Detective Token");
        let _ = permanent_named(&s, "Clue Token");
    }

    #[test]
    fn soul_enervation_drains_when_a_creature_card_leaves_your_graveyard() {
        let mut s = board(&["Soul Enervation", "Regrowth", "Hill Giant"]);
        put_onto_battlefield(&mut s, 0, "Soul Enervation");
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        cast(&mut s, "Regrowth");
        assert!(s.choose_target(Target::GraveyardCard(giant)));
        settle(&mut s);
        assert_eq!(s.game().state.players[1].life, 19);
        assert_eq!(s.game().state.players[0].life, 21);
    }

    #[test]
    fn scene_of_the_crime_enters_tapped_and_taps_a_creature_for_any_color() {
        let mut s = board(&["Scene of the Crime", "Hill Giant", "Lightning Bolt"]);
        let scene = put_onto_battlefield(&mut s, 0, "Scene of the Crime");
        assert!(crate::support::inspect::tapped(&s, scene), "enters tapped");
        // Only the creature-tapping ability yields colored mana.
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.game_mut().state.permanents[giant]
            .as_mut()
            .unwrap()
            .tapped = false;
        s.game_mut().state.permanents[scene]
            .as_mut()
            .unwrap()
            .tapped = false;
        let hand = s.zone_size(0, ZoneType::Hand);
        activate(&mut s, scene, 2);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1, "Clue land draws");
        assert!(!crate::support::inspect::tapped(&s, giant));
    }

    fn setup_top(
        enchantment: &str,
        top: &[&str],
    ) -> (Scenario, Vec<managym::state::game_object::ObjectId>) {
        let mut s = board(&[
            enchantment,
            "Savannah Lions",
            "Hill Giant",
            "Lightning Bolt",
        ]);
        put_onto_battlefield(&mut s, 0, enchantment);
        let cards = crate::support::game::pin_top(&mut s, top);
        s.game_mut().scenario_refresh_priority().unwrap();
        (s, cards)
    }

    #[test]
    fn assemble_the_players_casts_one_small_creature_from_the_top_each_turn() {
        use crate::support::{inspect::can_cast, play::cast_card};
        let (s, cards) = setup_top("Assemble the Players", &["Hill Giant"]);
        assert!(!can_cast(&s, cards[0]), "power 3 is too large");
        let (mut s, cards) = setup_top(
            "Assemble the Players",
            &["Savannah Lions", "Savannah Lions"],
        );
        assert!(can_cast(&s, cards[0]));
        cast_card(&mut s, cards[0]);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Savannah Lions").len(), 1);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            !can_cast(&s, cards[1]),
            "once each turn, even for another power 2 creature"
        );
    }

    #[test]
    fn expedited_inheritance_lets_the_damaged_creatures_controller_exile_that_many() {
        use crate::support::{
            inspect::library,
            play::{bolt, settle_answering_may},
        };
        let mut s = board(&["Expedited Inheritance", "Hill Giant", "Lightning Bolt"]);
        put_onto_battlefield(&mut s, 0, "Expedited Inheritance");
        let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
        let before_library = library(&s, 1).len();
        let before_exile = s.zone_size(1, ZoneType::Exile);
        bolt(&mut s, theirs);
        settle_answering_may(&mut s, true);
        assert_eq!(library(&s, 1).len(), before_library - 3);
        assert_eq!(s.zone_size(1, ZoneType::Exile), before_exile + 3);
    }

    #[test]
    fn expedited_inheritance_may_be_declined() {
        use crate::support::play::{bolt, settle_answering_may};
        let mut s = board(&["Expedited Inheritance", "Hill Giant", "Lightning Bolt"]);
        put_onto_battlefield(&mut s, 0, "Expedited Inheritance");
        let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
        bolt(&mut s, mine);
        settle_answering_may(&mut s, false);
        assert_eq!(
            s.zone_size(0, ZoneType::Exile),
            0,
            "declined: nothing exiled"
        );
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2, "giant and bolt");
    }

    #[test]
    fn connecting_the_dots_exiles_face_down_on_attack_and_returns_them_for_a_price() {
        use crate::support::{game::clear_summoning_sickness, inspect::library, play::attack_with};
        let mut s = board(&["Connecting the Dots", "Hill Giant"]);
        let dots = put_onto_battlefield(&mut s, 0, "Connecting the Dots");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        clear_summoning_sickness(&mut s, giant);
        let before_library = library(&s, 0).len();
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with(&mut s, giant);
        settle(&mut s);
        assert_eq!(library(&s, 0).len(), before_library - 1);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::PostcombatMain);
        s.set_player_mana_pool(0, "1R");
        activate(&mut s, dots, 0);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 0);
        assert!(s.zone_size(0, ZoneType::Hand) >= 1);
        assert_eq!(
            s.battlefield_permanents_named(0, "Connecting the Dots")
                .len(),
            0
        );
    }

    #[test]
    fn lost_in_the_maze_taps_x_creatures_and_stuns_only_opposing_ones() {
        use crate::support::inspect::{counters_of, tapped};
        use managym::state::permanent::CounterKind;
        let mut s = board(&["Lost in the Maze", "Hill Giant"]);
        let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
        let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
        s.set_player_mana_pool(0, "2UU");
        cast(&mut s, "Lost in the Maze");
        crate::support::play::choose_mode(&mut s, 2);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(mine)));
        assert!(s.choose_target(Target::Permanent(theirs)));
        settle(&mut s);
        assert!(tapped(&s, mine) && tapped(&s, theirs));
        assert_eq!(counters_of(&s, theirs, CounterKind::Stun), 1);
        assert_eq!(counters_of(&s, mine, CounterKind::Stun), 0);
    }

    #[test]
    fn polygraph_orb_takes_two_of_the_top_four_and_costs_two_life() {
        use crate::support::game::pin_top;
        let mut s = board(&["Polygraph Orb", "Hill Giant", "Lightning Bolt"]);
        pin_top(
            &mut s,
            &[
                "Hill Giant",
                "Hill Giant",
                "Lightning Bolt",
                "Lightning Bolt",
            ],
        );
        let hand = s.zone_size(0, ZoneType::Hand);
        s.set_player_mana_pool(0, "4B");
        cast(&mut s, "Polygraph Orb");
        resolve_top(&mut s);
        crate::support::play::select_cost_cards(&mut s);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2);
        s.assert_life(0, 18);
    }

    /// Polygraph Orb's evidence activation (ruling 01d41c7a6672): the opponent,
    /// holding cards and a creature, may discard, sacrifice, or decline and
    /// lose 3 life.
    #[test]
    fn polygraph_orb_evidence_activation_lets_the_opponent_pay_or_lose_three() {
        use crate::support::play::{choose, select_cost_cards};
        use managym::{agent::action::Action, state::game_object::PlayerId};
        let setup = || {
            let mut s = board(&["Polygraph Orb", "Hill Giant"]);
            let orb = s.force_permanent_on_battlefield(0, "Polygraph Orb");
            plant_in_graveyard(&mut s, 0, "Hill Giant");
            let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
            crate::support::game::force_new_card_in_hand(&mut s, 1, "Hill Giant");
            s.set_player_mana_pool(0, "2");
            activate(&mut s, orb, 0);
            select_cost_cards(&mut s);
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
            resolve_top(&mut s);
            (s, giant)
        };
        let (mut s, giant) = setup();
        let hand = s.zone_size(1, ZoneType::Hand);
        assert!(hand > 0, "the opponent holds cards to discard");
        let offered = s.action_space().actions.clone();
        assert!(offered.contains(&Action::ChooseMode {
            player: PlayerId(1),
            mode: 0
        }));
        assert!(offered.contains(&Action::ChooseMode {
            player: PlayerId(1),
            mode: 1
        }));
        assert!(offered.contains(&Action::Decline {
            player: PlayerId(1)
        }));
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        s.assert_life(1, 17);
        assert_eq!(s.zone_size(1, ZoneType::Hand), hand);
        assert!(s.game().state.permanents[giant].is_some());

        let (mut s, giant) = setup();
        choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut s);
        s.assert_life(1, 20);
        assert_eq!(s.zone_size(1, ZoneType::Hand), hand - 1, "discarded");
        assert!(s.game().state.permanents[giant].is_some());

        let (mut s, giant) = setup();
        choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut s);
        s.assert_life(1, 20);
        assert!(s.game().state.permanents[giant].is_none(), "sacrificed");
        assert_eq!(s.zone_size(1, ZoneType::Hand), hand);
    }

    fn krovod_dies(accept: bool) -> Scenario {
        use crate::support::play::settle_answering_may;
        let mut s = board(&["Krovod Haunch", "Hill Giant"]);
        let haunch = put_onto_battlefield(&mut s, 0, "Krovod Haunch");
        s.set_player_mana_pool(0, "1W");
        let object = s.game().permanent_object(haunch).unwrap();
        move_card(&mut s, object, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        settle_answering_may(&mut s, accept);
        s
    }

    #[test]
    fn krovod_haunch_pays_one_white_for_two_dogs_or_declines() {
        let s = krovod_dies(true);
        assert_eq!(s.battlefield_permanents_named(0, "Dog Token").len(), 2);
        let s = krovod_dies(false);
        assert_eq!(s.battlefield_permanents_named(0, "Dog Token").len(), 0);
    }

    #[test]
    fn lost_in_the_maze_gives_tapped_creatures_you_control_hexproof() {
        let mut s = board(&["Lost in the Maze", "Hill Giant"]);
        put_onto_battlefield(&mut s, 0, "Lost in the Maze");
        let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
        assert!(!keywords(&s, mine).has(Keyword::Hexproof));
        s.game_mut().state.permanents[mine].as_mut().unwrap().tapped = true;
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(keywords(&s, mine).has(Keyword::Hexproof));
    }

    #[test]
    fn wrench_grants_equipped_creature_a_tap_ability() {
        let (mut s, gear, giant) = deploy("Wrench");
        equip(&mut s, gear, 1, giant);
        let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
        crate::support::game::clear_summoning_sickness(&mut s, giant);
        s.set_player_mana_pool(0, "3");
        activate(&mut s, giant, 0);
        assert!(s.choose_target(Target::Permanent(theirs)));
        settle(&mut s);
        assert!(crate::support::inspect::tapped(&s, theirs));
    }

    #[test]
    fn scene_of_the_crime_pays_a_colored_cost_only_by_tapping_a_creature() {
        use crate::support::{
            game::{five_color_unfunded_setup, force_new_card_in_hand},
            inspect::{can_cast, tapped},
            play::{cast_card, resolve_everything},
        };
        // No lands and no floating mana: only Scene can produce {R}.
        let mut s =
            five_color_unfunded_setup(&["Scene of the Crime", "Hill Giant", "Lightning Bolt"]);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        let scene = put_onto_battlefield(&mut s, 0, "Scene of the Crime");
        s.game_mut().state.permanents[scene]
            .as_mut()
            .unwrap()
            .tapped = false;
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, bolt), "{{T}}: Add {{C}} cannot pay {{R}}");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, bolt), "tapping the giant makes any color");
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
        resolve_everything(&mut s);
        s.assert_life(1, 17);
        assert!(tapped(&s, scene) && tapped(&s, giant));
    }

    #[test]
    fn two_creature_cards_leaving_one_graveyard_together_trigger_once() {
        use crate::support::game::{five_color_unfunded_setup, force_new_card_in_hand};
        use crate::support::play::{cast_card, resolve_everything};
        for (name, check) in [("Chalk Outline", true), ("Soul Enervation", false)] {
            let mut s = five_color_unfunded_setup(&[name, "Murderous Cut", "Gray Ogre"]);
            s.game_mut().mana_payment = [ManaPayment::Auto; 2];
            put_onto_battlefield(&mut s, 0, name);
            let target = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let cut = force_new_card_in_hand(&mut s, 0, "Murderous Cut");
            for _ in 0..3 {
                plant_in_graveyard(&mut s, 0, "Gray Ogre");
            }
            s.set_player_mana_pool(0, "1B");
            cast_card(&mut s, cut);
            assert!(s.choose_target(Target::Permanent(target)));
            resolve_everything(&mut s);
            if check {
                assert_eq!(
                    s.battlefield_permanents_named(0, "Detective Token").len(),
                    1
                );
                assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
            } else {
                s.assert_life(1, 19);
                s.assert_life(0, 21);
            }
        }
    }

    #[test]
    fn makeshift_binding_fizzles_without_its_target_and_still_gains_if_it_left_first() {
        // Target gone before the ETB resolves: the trigger fizzles, no life.
        let mut s = board(&["Makeshift Binding", "Hill Giant"]);
        let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
        let giant = s.game().permanent_object(theirs).unwrap();
        cast(&mut s, "Makeshift Binding");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(theirs)));
        move_card(&mut s, giant, ZoneType::Graveyard);
        settle(&mut s);
        s.assert_life(0, 20);
        // Binding gone before the ETB resolves: nothing stays exiled, life is gained.
        let mut s = board(&["Makeshift Binding", "Hill Giant"]);
        let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
        let giant = s.game().permanent_object(theirs).unwrap();
        cast(&mut s, "Makeshift Binding");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(theirs)));
        let binding = permanent_named(&s, "Makeshift Binding");
        let card = s.game().permanent_object(binding).unwrap();
        move_card(&mut s, card, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(zone_of(&s, giant), Some(ZoneType::Battlefield));
        s.assert_life(0, 22);
    }

    #[test]
    fn assemble_the_players_casts_a_morph_face_down_but_never_a_land_creature() {
        use crate::support::{game::pin_top, inspect::can_cast, play::cast_profiles};
        use managym::state::card::SpellProfile;
        let mut s = board(&["Assemble the Players", "Grim Haruspex"]);
        put_onto_battlefield(&mut s, 0, "Assemble the Players");
        let cards = pin_top(&mut s, &["Grim Haruspex"]);
        s.set_player_mana_pool(0, "3B");
        let profiles = cast_profiles(&mut s, cards[0]);
        assert!(profiles.contains(&SpellProfile::FaceDown), "{profiles:?}");
        assert!(!profiles.contains(&SpellProfile::Front), "{profiles:?}");
        let mut s = board(&["Assemble the Players", "Dryad Arbor"]);
        put_onto_battlefield(&mut s, 0, "Assemble the Players");
        let [arbor] = pin_top(&mut s, &["Dryad Arbor"]).try_into().unwrap();
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, arbor));
    }

    #[test]
    fn connecting_the_dots_leaving_unlinks_its_exiled_cards() {
        use crate::support::{game::clear_summoning_sickness, play::attack_with};
        let mut s = board(&["Connecting the Dots", "Hill Giant"]);
        let dots = put_onto_battlefield(&mut s, 0, "Connecting the Dots");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        clear_summoning_sickness(&mut s, giant);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with(&mut s, giant);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
        let card = s.game().permanent_object(dots).unwrap();
        move_card(&mut s, card, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1, "stays exiled for good");
        assert_eq!(s.zone_size(0, ZoneType::Hand), 0);
    }

    /// Rope on a creature that already has menace: no pair of blockers can
    /// satisfy both "two or more" and "no more than one" (ruling ddd0e0b1b785).
    #[test]
    fn rope_on_a_menace_creature_leaves_it_unblockable() {
        use crate::support::{game::clear_summoning_sickness, play::attack_with};
        use managym::{
            agent::action::{Action, ActionSpaceKind},
            flow::turn::StepKind,
        };
        for rope in [false, true] {
            let mut s = board(&["Rope", "Glint-Sleeve Siphoner", "Gray Ogre"]);
            let siphoner = s.force_permanent_on_battlefield(0, "Glint-Sleeve Siphoner");
            let blockers = [
                s.force_permanent_on_battlefield(1, "Gray Ogre"),
                s.force_permanent_on_battlefield(1, "Gray Ogre"),
            ];
            if rope {
                cast(&mut s, "Rope");
                settle(&mut s);
                let gear = permanent_named(&s, "Rope");
                equip(&mut s, gear, 1, siphoner);
            }
            clear_summoning_sickness(&mut s, siphoner);
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, siphoner);
            let siphoner_id = siphoner;
            let mut blockable = false;
            for _ in 0..12 {
                if s.action_space().kind == ActionSpaceKind::DeclareBlocker {
                    blockable |= s.action_space().actions.iter().any(|a| {
                        matches!(a, Action::DeclareBlocker { blocker, attacker: Some(at), .. }
                            if blockers.contains(blocker) && *at == siphoner_id)
                    });
                    break;
                }
                if s.action_space().kind != ActionSpaceKind::Priority {
                    break;
                }
                s.step_action(0);
            }
            assert_eq!(blockable, !rope, "rope {rope}");
        }
    }

    /// A nontoken Food artifact is "a Food": Krovod Haunch alone pays forage
    /// for Feed the Cycle with only two lands (ruling 69ddca486ff1).
    #[test]
    fn krovod_haunch_is_a_food_that_forage_can_sacrifice() {
        use crate::support::{
            game::{five_color_unfunded_setup, force_new_card_in_hand},
            inspect::can_cast,
        };
        for haunch in [false, true] {
            let mut s =
                five_color_unfunded_setup(&["Feed the Cycle", "Krovod Haunch", "Gray Ogre"]);
            s.force_permanent_on_battlefield(1, "Gray Ogre");
            s.force_permanent_on_battlefield(0, "Swamp");
            s.force_permanent_on_battlefield(0, "Mountain");
            if haunch {
                s.force_permanent_on_battlefield(0, "Krovod Haunch");
            }
            let feed = force_new_card_in_hand(&mut s, 0, "Feed the Cycle");
            s.game_mut().scenario_refresh_priority().unwrap();
            assert_eq!(can_cast(&s, feed), haunch, "haunch {haunch}");
        }
    }

    /// Two Assemble the Players each grant their own once-per-turn casting
    /// permission, so two power-2 creatures may be cast from the top in a turn
    /// (ruling b09240c3010f).
    #[test]
    fn each_assemble_the_players_grants_its_own_cast_each_turn() {
        use crate::support::{game::pin_top, inspect::can_cast, play::cast_card};
        let mut s = board(&["Assemble the Players", "Savannah Lions"]);
        put_onto_battlefield(&mut s, 0, "Assemble the Players");
        put_onto_battlefield(&mut s, 0, "Assemble the Players");
        let cards = pin_top(
            &mut s,
            &["Savannah Lions", "Savannah Lions", "Savannah Lions"],
        );
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, cards[0]);
        settle(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, cards[1]), "second permission is unused");
        cast_card(&mut s, cards[1]);
        settle(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, cards[2]), "both permissions are spent");
    }

    /// Blood Spatter Analysis is sacrificed at five counters only while its
    /// own ability resolves; counters from elsewhere leave it in play
    /// (ruling f207509f19ae).
    #[test]
    fn blood_spatter_analysis_survives_a_fifth_counter_from_another_source() {
        use crate::support::{game::set_counters, inspect::counters_of};
        use managym::state::permanent::CounterKind;
        let mut s = board(&["Blood Spatter Analysis"]);
        let spatter = put_onto_battlefield(&mut s, 0, "Blood Spatter Analysis");
        set_counters(&mut s, spatter, CounterKind::Bloodstain, 5);
        s.game_mut().scenario_refresh_priority().unwrap();
        settle(&mut s);
        assert_eq!(counters_of(&s, spatter, CounterKind::Bloodstain), 5);
        assert_eq!(
            zone_of(&s, s.game().permanent_object(spatter).unwrap()),
            Some(ZoneType::Battlefield)
        );
    }

    /// Connecting the Dots returns only the cards it exiled itself
    /// (ruling 267434ad4d71).
    #[test]
    fn each_connecting_the_dots_returns_only_its_own_exiled_cards() {
        use crate::support::{game::clear_summoning_sickness, play::attack_with};
        let mut s = board(&["Connecting the Dots", "Hill Giant"]);
        let first = put_onto_battlefield(&mut s, 0, "Connecting the Dots");
        let _second = put_onto_battlefield(&mut s, 0, "Connecting the Dots");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        clear_summoning_sickness(&mut s, giant);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with(&mut s, giant);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 2, "one per enchantment");
        s.advance_to_active_step(0, managym::flow::turn::StepKind::PostcombatMain);
        s.set_player_mana_pool(0, "1R");
        activate(&mut s, first, 0);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1, "the other's card stays");
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            1,
            "only its own card returns"
        );
    }

    /// Cards exiled with Expedited Inheritance are played with ordinary
    /// timing: a land only in a main phase with an empty stack
    /// (ruling 67ca8c5fce24).
    #[test]
    fn expedited_inheritance_exiled_land_follows_land_timing() {
        use crate::support::{
            game::{force_new_card_in_hand, pin_top},
            inspect::can_play_land,
            play::{bolt, cast_card, settle_answering_may},
        };
        use managym::state::game_object::PlayerId;
        let mut s = board(&[
            "Expedited Inheritance",
            "Hill Giant",
            "Lightning Bolt",
            "Forest",
        ]);
        put_onto_battlefield(&mut s, 0, "Expedited Inheritance");
        let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
        let tops = pin_top(&mut s, &["Forest", "Forest", "Forest"]);
        bolt(&mut s, mine);
        settle_answering_may(&mut s, true);
        for &card in &tops {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_play_land(&s, tops[0]), "main phase, empty stack");
        let spell = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        s.set_player_mana_pool(0, "R");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        assert!(!can_play_land(&s, tops[0]), "spell on the stack");
    }

    /// The grant lasts until the end of the damaged creature's controller's next
    /// turn, so an opponent plays the exiled land on their turn and loses it after.
    #[test]
    fn expedited_inheritance_opponent_plays_exiled_land_on_their_turn_then_loses_it() {
        use crate::support::{
            game::pin_library_top,
            inspect::can_play_land,
            play::{bolt, settle_answering_may},
        };
        use managym::flow::turn::StepKind;
        let mut s = board(&[
            "Expedited Inheritance",
            "Hill Giant",
            "Lightning Bolt",
            "Forest",
        ]);
        put_onto_battlefield(&mut s, 0, "Expedited Inheritance");
        let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
        let tops = pin_library_top(&mut s, 1, &["Forest", "Forest", "Forest"]);
        bolt(&mut s, theirs);
        settle_answering_may(&mut s, true);
        let exiled = tops;
        assert_eq!(zone_of(&s, exiled[0]), Some(ZoneType::Exile));
        s.advance_to_active_step(1, StepKind::Main);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_play_land(&s, exiled[0]), "their next turn");
        s.advance_to_active_step(0, StepKind::Main);
        s.advance_to_active_step(1, StepKind::Main);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_play_land(&s, exiled[0]), "expired after that turn");
    }

    fn face_down_weapon(
        giants: usize,
    ) -> (
        Scenario,
        managym::state::game_object::ObjectId,
        Vec<PermanentId>,
    ) {
        use crate::support::{
            game::move_to_hand,
            inspect::now,
            play::{cast_profile, spend_colorless},
        };
        use managym::state::card::SpellProfile;
        let mut s = five_color_setup(&["Concealed Weapon", "Hill Giant"]);
        let giants: Vec<_> = (0..giants)
            .map(|_| s.force_permanent_on_battlefield(0, "Hill Giant"))
            .collect();
        let card = move_to_hand(&mut s, "Concealed Weapon");
        s.set_player_mana_pool(0, "3");
        cast_profile(&mut s, card, SpellProfile::FaceDown);
        spend_colorless(&mut s);
        settle(&mut s);
        let object = now(&s, card);
        (s, object, giants)
    }

    fn turn_weapon_up(s: &mut Scenario) {
        use managym::agent::action::{Action, ActionSpaceKind};
        s.set_player_mana_pool(0, "RRR");
        s.game_mut().scenario_refresh_priority().unwrap();
        let index = s
            .game_mut()
            .action_space()
            .unwrap()
            .actions
            .iter()
            .position(|a| matches!(a, Action::TurnFaceUp { .. }))
            .expect("turn face up offered");
        s.step_action(index);
        while s.action_space().kind == ActionSpaceKind::PayOrNot {
            let pay = s
                .action_space()
                .actions
                .iter()
                .position(|a| matches!(a, Action::PayCost { .. }))
                .expect("a payment");
            s.step_action(pay);
        }
    }

    /// Turning Concealed Weapon up is a special action that never uses the
    /// stack and is legal with no creature to attach to; a face-down spell
    /// cannot be turned up (rulings 270315166e4f, d5d545cb95b8).
    #[test]
    fn concealed_weapon_turns_up_as_a_special_action_without_creatures() {
        use crate::support::{
            game::move_to_hand,
            play::{cast_profile, spend_colorless},
        };
        use managym::{agent::action::Action, state::card::SpellProfile};
        let mut s = five_color_setup(&["Concealed Weapon"]);
        let card = move_to_hand(&mut s, "Concealed Weapon");
        s.set_player_mana_pool(0, "3");
        cast_profile(&mut s, card, SpellProfile::FaceDown);
        spend_colorless(&mut s);
        s.set_player_mana_pool(0, "RRR");
        s.game_mut().scenario_refresh_priority().unwrap();
        let offered = s
            .game_mut()
            .action_space()
            .unwrap()
            .actions
            .iter()
            .any(|a| matches!(a, Action::TurnFaceUp { .. }));
        assert!(!offered, "a face-down spell cannot be turned up");
        settle(&mut s);

        let object = crate::support::inspect::now(&s, card);
        turn_weapon_up(&mut s);
        assert!(!s.game().state[object].is_face_down());
        assert!(
            s.game().state.stack_objects.is_empty(),
            "no stack object for the special action, and no target for the trigger"
        );
        assert!(s.game().state.permanent_of(object).is_some());
    }

    /// The turn-up trigger attaches without equip's mana or sorcery timing
    /// (ruling f765b419f3e4), and a target that becomes illegal leaves the
    /// Equipment unattached on the battlefield (ruling fa50267d1a60).
    #[test]
    fn concealed_weapon_attaches_at_instant_speed_and_stays_if_its_target_is_gone() {
        let (mut s, object, giants) = face_down_weapon(1);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::BeginningOfCombat);
        turn_weapon_up(&mut s);
        assert!(s.choose_target(Target::Permanent(giants[0])));
        settle(&mut s);
        assert_eq!(
            pt(&s, giants[0]).0,
            6,
            "attached outside a main phase for no mana"
        );
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
        let _ = object;

        let (mut s, object, giants) = face_down_weapon(1);
        turn_weapon_up(&mut s);
        assert!(s.choose_target(Target::Permanent(giants[0])));
        let giant_object = s.game().permanent_object(giants[0]).unwrap();
        move_card(&mut s, giant_object, ZoneType::Graveyard);
        settle(&mut s);
        let weapon = s.game().state.permanent_of(object).expect("weapon stays");
        assert_eq!(s.game().characteristics(weapon).name, "Concealed Weapon");
    }
}

/// Detective's Satchel investigates twice, and its Thopter ability is offered
/// only once you have sacrificed an artifact this turn (a Clue counts).
#[test]
fn detectives_satchel_makes_a_thopter_only_after_you_sacrifice_an_artifact() {
    use crate::support::{
        game::enter_battlefield,
        play::{activate, resolve_everything},
    };

    let mut s = five_color_setup(&["Detective's Satchel"]);
    let satchel = enter_battlefield(&mut s, "Detective's Satchel");
    resolve_everything(&mut s);
    let clues = s.battlefield_permanents_named(0, "Clue Token");
    assert_eq!(clues.len(), 2, "investigates twice");
    assert!(
        !offers_ability(&mut s, satchel, 0),
        "nothing sacrificed yet"
    );

    s.set_player_mana_pool(0, "2");
    activate(&mut s, clues[0], 0);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    assert_eq!(s.game().state.turn.history[0].foods_sacrificed, 0);
    assert!(offers_ability(&mut s, satchel, 0), "a Clue was sacrificed");
    activate(&mut s, satchel, 0);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Thopter Token").len(), 1);
}

/// Sacrificing a nonartifact does not unlock the Satchel.
#[test]
fn detectives_satchel_ignores_nonartifact_sacrifices() {
    use crate::support::game::enter_battlefield;

    let mut s = five_color_setup(&["Detective's Satchel", "Aftermath Analyst"]);
    let satchel = enter_battlefield(&mut s, "Detective's Satchel");
    crate::support::play::resolve_everything(&mut s);
    let analyst = s.force_permanent_on_battlefield(0, "Aftermath Analyst");
    activate(&mut s, analyst, 0);
    crate::support::play::resolve_everything(&mut s);
    assert_eq!(s.game().state.turn.history[0].permanents_sacrificed, 1);
    assert_eq!(s.game().state.turn.history[0].artifacts_sacrificed, 0);
    assert!(!offers_ability(&mut s, satchel, 0));
}

/// Blood Spatter Analysis: the enters trigger kills an opposing creature, the
/// death mills a card and adds a bloodstain counter; at five counters it
/// sacrifices itself and returns a creature card from the graveyard.
#[test]
fn blood_spatter_analysis_counts_deaths_and_returns_a_creature_at_five() {
    use crate::support::{
        game::{enter_battlefield, pin_top},
        inspect::counters_of,
        play::resolve_everything,
    };

    let mut s = five_color_setup(&["Blood Spatter Analysis", "Hill Giant"]);
    pin_top(&mut s, &["Forest", "Forest", "Forest"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let first = enter_battlefield(&mut s, "Blood Spatter Analysis");
    let _ = s.choose_target(Target::Permanent(giant)); // lone legal target is chosen for you
    resolve_everything(&mut s);
    assert_eq!(counters_of(&s, first, CounterKind::Bloodstain), 1);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1, "milled one card");

    // A second creature dying with four counters on the first copy reaches five.
    set_counters(&mut s, first, CounterKind::Bloodstain, 4);
    let recruit = crate::support::game::plant_in_graveyard(&mut s, 0, "Hill Giant");
    let giant_two = s.force_permanent_on_battlefield(1, "Hill Giant");
    enter_battlefield(&mut s, "Blood Spatter Analysis");
    let _ = s.choose_target(Target::Permanent(giant_two)); // lone legal target is chosen for you
    resolve_everything(&mut s);
    assert_eq!(zone_of_permanent(&s, first), None, "sacrificed at five");
    let _ = s.choose_target(Target::GraveyardCard(recruit));
    resolve_everything(&mut s);
    assert_eq!(
        zone_of(&s, recruit),
        Some(ZoneType::Hand),
        "creature returned"
    );
}

/// Blood Spatter Analysis leaving play while its death trigger is on the stack
/// (CR 603.12): the trigger still mills a card, but the enchantment is gone, so
/// it is not sacrificed by its own ability and no reflexive return trigger
/// fires (ruling 418e87304f46).
#[test]
fn blood_spatter_analysis_removed_before_its_trigger_resolves_returns_nothing() {
    use crate::support::{
        game::{enter_battlefield, move_card, pin_top, plant_in_graveyard},
        inspect::card_of,
        play::resolve_everything,
    };

    let mut s = five_color_setup(&["Blood Spatter Analysis", "Hill Giant"]);
    pin_top(&mut s, &["Forest", "Forest", "Forest"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let spatter = enter_battlefield(&mut s, "Blood Spatter Analysis");
    set_counters(&mut s, spatter, CounterKind::Bloodstain, 5);
    let recruit = plant_in_graveyard(&mut s, 0, "Hill Giant");
    s.pass_priority(); // put the enters trigger on the stack
    let _ = s.choose_target(Target::Permanent(giant));
    s.pass_priority(); // the enters trigger resolves
    s.pass_priority(); // the giant dies; its death trigger is next
    assert!(s.game().state.permanents[giant].is_none(), "the giant died");
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "the death trigger is on the stack"
    );
    let graveyard = s.zone_size(0, ZoneType::Graveyard);
    let spatter_card = card_of(&s, spatter);
    move_card(&mut s, spatter_card, ZoneType::Graveyard);
    resolve_everything(&mut s);
    assert_eq!(
        s.zone_size(0, ZoneType::Graveyard),
        graveyard + 2,
        "the enchantment and one milled card"
    );
    assert_ne!(
        zone_of(&s, recruit),
        Some(ZoneType::Hand),
        "no reflexive return"
    );
}

fn zone_of_permanent(s: &Scenario, id: PermanentId) -> Option<ZoneType> {
    s.game().state.permanents[id]
        .as_ref()
        .map(|_| ZoneType::Battlefield)
}

/// Concealed Weapon cast face down (CR 702.168a) is a nameless 2/2 creature
/// spell with ward {2}; turning it face up for its disguise cost (CR 702.168b)
/// reveals the Equipment, which attaches itself to a creature you control.
#[test]
fn concealed_weapon_disguise_casts_as_nameless_ward_two_creature() {
    use crate::support::{
        game::move_to_hand,
        inspect::now,
        play::{cast_profile, cast_profiles, spend_colorless},
    };
    use managym::{agent::observation::Observation, state::card::SpellProfile};

    let mut s = five_color_setup(&["Concealed Weapon", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let card = move_to_hand(&mut s, "Concealed Weapon");
    s.set_player_mana_pool(0, "3");
    assert!(cast_profiles(&mut s, card).contains(&SpellProfile::FaceDown));
    cast_profile(&mut s, card, SpellProfile::FaceDown);
    spend_colorless(&mut s);

    let spell = s
        .game()
        .state
        .stack_objects
        .last()
        .and_then(|item| item.source_object())
        .unwrap();
    assert_eq!(s.game().state[spell].name, "");
    let observed = Observation::new(s.game(), &[]);
    let row = observed.stack_objects[0].spell.as_ref().unwrap();
    assert_eq!(row.effective_mana_value, 0);

    settle(&mut s);
    let object = now(&s, spell);
    let permanent = s.game().state.permanent_of(object).expect("entered");
    let view = s.game().characteristics(permanent);
    assert_eq!((view.power, view.toughness), (2, 2));
    assert!(view.name.is_empty());
    assert!(s.game().state[object].is_cloaked(), "ward {{2}} face");

    s.set_player_mana_pool(0, "RRR");
    s.game_mut().scenario_refresh_priority().unwrap();
    let index = s
        .game_mut()
        .action_space()
        .unwrap()
        .actions
        .iter()
        .position(|a| matches!(a, Action::TurnFaceUp { .. }))
        .expect("turn face up offered");
    s.step_action(index);
    while s.action_space().kind == ActionSpaceKind::PayOrNot {
        let pay = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::PayCost { .. }))
            .expect("a payment");
        s.step_action(pay);
    }
    assert!(!s.game().state[object].is_face_down());
    let _ = s.choose_target(Target::Permanent(giant));
    crate::support::play::resolve_everything(&mut s);
    let weapon = s.game().state.permanent_of(object).unwrap();
    let giant_view = s.game().characteristics(giant);
    assert_eq!(giant_view.power, 6, "equipped creature gets +3/+0");
    assert_eq!(s.game().characteristics(weapon).name, "Concealed Weapon");
}

/// CR 708.2/708.5: the opponent's `Observation` of a face-down Concealed Weapon
/// shows no name, printing, mana cost or disguise cost, on the stack and on the
/// battlefield; only the controller's view carries the printing.
#[test]
fn concealed_weapon_face_down_visible_only_to_controller() {
    use crate::support::{
        game::move_to_hand,
        play::{cast_profile, spend_colorless},
    };
    use managym::{agent::observation::Observation, state::card::SpellProfile};

    let mut s = five_color_setup(&["Concealed Weapon"]);
    let card = move_to_hand(&mut s, "Concealed Weapon");
    let printing = s.game().state[card].definition_id.0 as i32;
    s.set_player_mana_pool(0, "3");
    cast_profile(&mut s, card, SpellProfile::FaceDown);
    spend_colorless(&mut s);

    let theirs = Observation::for_player(s.game(), PlayerId(1));
    let spell = theirs.stack_objects[0].spell.as_ref().expect("spell row");
    assert_eq!(spell.registry_key, -1);
    assert!(spell.characteristics.name.is_empty());
    assert_eq!(spell.effective_mana_value, 0);
    assert_eq!(spell.characteristics.mana_cost.mana_value, 0);
    let mine = Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(
        mine.stack_objects[0].spell.as_ref().unwrap().registry_key,
        printing
    );

    settle(&mut s);
    let theirs = Observation::for_player(s.game(), PlayerId(1));
    let row = &theirs.opponent_permanents[0];
    assert_eq!(row.registry_key, -1);
    assert!(row.characteristics.name.is_empty());
    assert_eq!(row.characteristics.mana_cost.mana_value, 0);
    assert_eq!(row.characteristics.ward_cost, 2, "ward {{2}} is public");
    let mine = Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(mine.agent_permanents[0].registry_key, printing);
}

/// A face-down Concealed Weapon that lost all abilities cannot turn up for its
/// disguise cost (CR 702.168e); a cloaked one can (CR 701.58b, ruling 68f0e811c54a).
#[test]
fn concealed_weapon_without_abilities_cannot_turn_up_but_cloaked_one_can() {
    use crate::support::{
        game::{move_to_hand, pin_top},
        inspect::now,
        play::{cast, cast_profile, resolve_top, spend_colorless},
    };
    use managym::{state::card::SpellProfile, state::game_object::Target};

    let mut s = five_color_setup(&["Concealed Weapon", "Witness Protection"]);
    let card = move_to_hand(&mut s, "Concealed Weapon");
    s.set_player_mana_pool(0, "3");
    cast_profile(&mut s, card, SpellProfile::FaceDown);
    spend_colorless(&mut s);
    settle(&mut s);
    let object = now(&s, card);
    let id = s.game().state.permanent_of(object).expect("entered");
    s.set_player_mana_pool(0, "2WU");
    cast(&mut s, "Witness Protection");
    assert!(s.choose_target(Target::Permanent(id)));
    resolve_top(&mut s);
    settle(&mut s);
    assert!(s.game().characteristics(id).abilities_lost);
    s.set_player_mana_pool(0, "RRR");
    s.game_mut().scenario_refresh_priority().unwrap();
    let offered = s
        .game_mut()
        .action_space()
        .unwrap()
        .actions
        .iter()
        .any(|a| matches!(a, Action::TurnFaceUp { .. }));
    assert!(!offered, "disguise ability lost with all abilities");

    let mut s = five_color_setup(&["Cryptic Coat", "Concealed Weapon"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let card = pin_top(&mut s, &["Concealed Weapon"])[0];
    cast(&mut s, "Cryptic Coat");
    settle(&mut s);
    let object = now(&s, card);
    s.set_player_mana_pool(0, "RRR");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::TurnFaceUp { object: o, .. } if *o == object),
    );
    assert!(!s.game().state[object].is_face_down());
}

/// Creature-only ability loss (Dress Down) judges the face-up object: a
/// face-down Concealed Weapon, a noncreature, still turns up (CR 702.168e,
/// 708.8) while a face-down Morph creature cannot (CR 702.37e).
#[test]
fn dress_down_stops_face_down_creatures_but_not_a_face_down_noncreature_turning_up() {
    use crate::support::{
        game::move_to_hand,
        inspect::now,
        play::{cast, cast_profile, resolve_top, spend_colorless},
    };
    use managym::state::{card::SpellProfile, game_object::Target};

    let mut s = five_color_setup(&[
        "Concealed Weapon",
        "Grim Haruspex",
        "Dress Down",
        "Witness Protection",
    ]);
    let [first, creature, last] =
        ["Concealed Weapon", "Grim Haruspex", "Concealed Weapon"].map(|name| {
            let card = move_to_hand(&mut s, name);
            s.set_player_mana_pool(0, "3");
            cast_profile(&mut s, card, SpellProfile::FaceDown);
            spend_colorless(&mut s);
            settle(&mut s);
            now(&s, card)
        });
    let offers = |s: &mut crate::support::game::Scenario| {
        // Pay for either disguise or morph so loss of the ability decides legality.
        s.set_player_mana_pool(0, "RRRB");
        s.game_mut().scenario_refresh_priority().unwrap();
        s.game_mut()
            .action_space()
            .unwrap()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::TurnFaceUp { object, .. } => Some(*object),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(offers(&mut s), [first, creature, last]);
    s.set_player_mana_pool(0, "1U");
    cast(&mut s, "Dress Down");
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(offers(&mut s), [first, last]);

    // The Aura still strips the first Equipment when previewed face up.
    let id = s.game().state.permanent_of(first).unwrap();
    s.set_player_mana_pool(0, "2WU");
    cast(&mut s, "Witness Protection");
    assert!(s.choose_target(Target::Permanent(id)));
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(offers(&mut s), [last]);
}

/// A manifested Concealed Weapon is a plain 2/2 (CR 701.40a); only a card cast
/// face down for its disguise cost carries ward {2} (CR 702.168a).
#[test]
fn manifested_concealed_weapon_is_a_plain_two_two_without_ward() {
    use crate::support::{
        game::pin_top,
        inspect::now,
        play::{cast, select_card},
    };
    let mut s = five_color_setup(&["Manifest Dread", "Concealed Weapon", "Hill Giant"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    cast(&mut s, "Manifest Dread");
    let card = pin_top(&mut s, &["Concealed Weapon", "Forest"])[0];
    resolve_top(&mut s);
    select_card(&mut s, card);
    settle(&mut s);
    let object = now(&s, card);
    assert!(s.game().state[object].is_face_down());
    assert!(!s.game().state[object].is_cloaked(), "no ward {{2}} face");
    let permanent = s.game().state.permanent_of(object).unwrap();
    let view = s.game().characteristics(permanent);
    assert_eq!((view.power, view.toughness), (2, 2));
}

/// Collect evidence 6 links every card it exiles to this Vehicle (CR 701.59a,
/// 607.2a); attacking offers only the instant or sorcery among them, and the
/// spell cast that way goes to the bottom of its owner's library instead of
/// the graveyard (CR 614.1a).
#[test]
fn kylox_s_voltstrider_casts_exiled_spell_during_trigger_and_bottoms_it() {
    use crate::support::{
        game::{clear_summoning_sickness, plant_in_graveyard},
        inspect::{library, offered_cards},
        play::attack_with,
    };
    let mut s = five_color_setup(&[
        "Kylox's Voltstrider",
        "Lightning Bolt",
        "Hill Giant",
        "Bear Cub",
        "Mountain",
    ]);
    let voltstrider = s.force_permanent_on_battlefield(0, "Kylox's Voltstrider");
    clear_summoning_sickness(&mut s, voltstrider);
    let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
    let cub = plant_in_graveyard(&mut s, 0, "Bear Cub");
    s.game_mut().scenario_refresh_priority().unwrap();
    // Ability 0 is collect evidence; below 6 total mana value it can't finish.
    activate(&mut s, voltstrider, 0);
    for card in [giant, cub, bolt] {
        select_card(&mut s, card);
    }
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    for card in [bolt, giant, cub] {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }
    assert_eq!(s.game().state.exile_links.len(), 3);
    assert!(s.game().state.exile_links.iter().all(|link| link.source
        == s.game().state.permanents[voltstrider]
            .as_ref()
            .unwrap()
            .object));

    s.advance_to_step(StepKind::DeclareAttackers);
    attack_with(&mut s, voltstrider);
    s.set_player_mana_pool(0, "R");
    s.advance_until(
        |s| s.action_space().kind == ActionSpaceKind::LookAndSelect,
        "the Voltstrider's cast offer".into(),
    );
    assert_eq!(
        offered_cards(&s).len(),
        1,
        "only the instant is offered, not the creatures"
    );
    let offered = offered_cards(&s)[0];
    select_card(&mut s, offered);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    resolve_top(&mut s);
    assert_eq!(s.game().state.players[1].life, 17);
    let bottom = library(&s, 0)[0];
    assert_eq!(s.game().state[bottom].name, "Lightning Bolt");
    assert!(s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Graveyard, PlayerId(0))
        .iter()
        .all(|&o| s.game().state[o].name != "Lightning Bolt"));
}

/// Collect evidence 6 with a Sorcery and a creature, then attack: returns the
/// scenario at the Voltstrider's cast offer.
fn voltstrider_cast_offer(extra: &[&str]) -> (Scenario, ObjectId) {
    use crate::support::{
        game::{clear_summoning_sickness, plant_in_graveyard},
        inspect::offered_cards,
        play::attack_with,
    };
    let mut names = vec!["Kylox's Voltstrider", "Divination", "Hill Giant"];
    names.extend_from_slice(extra);
    let mut s = five_color_setup(&names);
    let voltstrider = s.force_permanent_on_battlefield(0, "Kylox's Voltstrider");
    clear_summoning_sickness(&mut s, voltstrider);
    let divination = plant_in_graveyard(&mut s, 0, "Divination");
    let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, voltstrider, 0);
    for card in [divination, giant] {
        select_card(&mut s, card);
    }
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    s.advance_to_step(StepKind::DeclareAttackers);
    attack_with(&mut s, voltstrider);
    s.set_player_mana_pool(0, "2UUU");
    s.advance_until(
        |s| s.action_space().kind == ActionSpaceKind::LookAndSelect,
        "the Voltstrider's cast offer".into(),
    );
    let offered = offered_cards(&s);
    assert_eq!(offered.len(), 1, "only the sorcery is offered");
    (s, offered[0])
}

/// The Voltstrider casts a Sorcery during its attack trigger, ignoring sorcery
/// timing (ruling 9a19a1ee7081), and the spell goes to the bottom of the
/// library (CR 614.1a).
#[test]
fn kylox_s_voltstrider_casts_a_sorcery_from_exile_during_combat() {
    use crate::support::inspect::library;
    let (mut s, offered) = voltstrider_cast_offer(&[]);
    let hand = s.zone_size(0, ZoneType::Hand);
    select_card(&mut s, offered);
    settle(&mut s);
    assert_eq!(
        s.zone_size(0, ZoneType::Hand),
        hand + 2,
        "Divination drew two"
    );
    let bottom = library(&s, 0)[0];
    assert_eq!(s.game().state[bottom].name, "Divination");
}

/// A spell cast this way that is countered still goes to the bottom of its
/// owner's library instead of the graveyard (CR 614.1a).
#[test]
fn kylox_s_voltstrider_countered_spell_goes_to_the_bottom_of_the_library() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{library, top_spell},
        play::{cast_card, spend_colorless},
    };
    let (mut s, offered) = voltstrider_cast_offer(&["Counterspell"]);
    let hand = s.zone_size(0, ZoneType::Hand);
    select_card(&mut s, offered);
    spend_colorless(&mut s);
    let spell = top_spell(&s).object;
    let counter = force_new_card_in_hand(&mut s, 0, "Counterspell");
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(spell)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        s.zone_size(0, ZoneType::Hand),
        hand,
        "Divination never drew"
    );
    let bottom = library(&s, 0)[0];
    assert_eq!(s.game().state[bottom].name, "Divination");
}

/// Collect evidence 6 needs chosen graveyard cards totalling at least 6 mana
/// value (CR 701.59a): Gray Ogre (3) and Bear Cub (2), five in all, cannot finish the cost,
/// adding Lightning Bolt (6) can.
#[test]
fn kylox_s_voltstrider_collect_evidence_6_requires_mv6() {
    use crate::support::game::{clear_summoning_sickness, plant_in_graveyard};
    let mut s = five_color_setup(&[
        "Kylox's Voltstrider",
        "Gray Ogre",
        "Bear Cub",
        "Lightning Bolt",
    ]);
    let voltstrider = s.force_permanent_on_battlefield(0, "Kylox's Voltstrider");
    clear_summoning_sickness(&mut s, voltstrider);
    let giant = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let cub = plant_in_graveyard(&mut s, 0, "Bear Cub");
    let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    s.game_mut().scenario_refresh_priority().unwrap();
    let can_finish = |s: &mut Scenario| {
        s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. }))
    };
    activate(&mut s, voltstrider, 0);
    select_card(&mut s, giant);
    select_card(&mut s, cub);
    assert!(!can_finish(&mut s), "mana value 5 < 6");
    select_card(&mut s, bolt);
    assert!(can_finish(&mut s), "mana value 6 suffices");
}

fn impostor_ogre() -> (Scenario, PermanentId, ObjectId) {
    use crate::support::game::{enter_battlefield, plant_in_graveyard};
    let mut s = five_color_setup(&[
        "Illicit Masquerade",
        "Gray Ogre",
        "Hill Giant",
        "Bear Cub",
        "Lightning Bolt",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
    enter_battlefield(&mut s, "Illicit Masquerade");
    crate::support::play::resolve_everything(&mut s);
    (s, ogre, giant)
}

/// Illicit Masquerade puts an impostor counter on each creature you control as
/// it enters; a creature with one dying is exiled and returns another creature
/// card from your graveyard (ruling 3fb6bf1849e7).
#[test]
fn illicit_masquerade_exiles_the_dying_creature_and_returns_another_card() {
    use crate::support::{
        inspect::counters_of,
        play::{bolt, resolve_everything},
    };
    let (mut s, ogre, giant) = impostor_ogre();
    assert_eq!(counters_of(&s, ogre, CounterKind::Impostor), 1);
    let ogre_card = s.game().state.permanents[ogre].as_ref().unwrap().object;
    bolt(&mut s, ogre);
    resolve_everything(&mut s);
    let _ = s.choose_target(Target::GraveyardCard(giant)); // a lone legal target may be chosen for you
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
}

/// The dying creature is never a legal target for its own trigger, so with no
/// other creature card the trigger has no target and the creature is exiled.
#[test]
fn illicit_masquerade_cannot_return_the_dying_creature() {
    use crate::support::play::{bolt, resolve_everything};
    let (mut s, ogre, giant) = impostor_ogre();
    let ogre_card = s.game().state.permanents[ogre].as_ref().unwrap().object;
    move_card(&mut s, giant, ZoneType::Exile);
    bolt(&mut s, ogre);
    resolve_everything(&mut s);
    assert_ne!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
}

/// A creature that entered after Illicit Masquerade and got its impostor
/// counter from elsewhere triggers it just the same (ruling 3fb6bf1849e7).
#[test]
fn illicit_masquerade_triggers_for_a_counter_placed_by_another_source() {
    use crate::support::play::{bolt, resolve_everything};
    let (mut s, _ogre, giant) = impostor_ogre();
    let late = s.force_permanent_on_battlefield(0, "Bear Cub");
    s.game_mut().state.permanents[late]
        .as_mut()
        .unwrap()
        .change_counters(CounterKind::Impostor, 1);
    let late_card = s.game().state.permanents[late].as_ref().unwrap().object;
    bolt(&mut s, late);
    resolve_everything(&mut s);
    let _ = s.choose_target(Target::GraveyardCard(giant));
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, late_card), Some(ZoneType::Exile));
}

/// A creature without an impostor counter just dies; nothing is exiled or returned.
#[test]
fn illicit_masquerade_ignores_creatures_without_an_impostor_counter() {
    use crate::support::play::{bolt, resolve_everything};
    let (mut s, _ogre, giant) = impostor_ogre();
    let plain = s.force_permanent_on_battlefield(0, "Bear Cub");
    let plain_card = s.game().state.permanents[plain].as_ref().unwrap().object;
    bolt(&mut s, plain);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, plain_card), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Graveyard));
}

/// A token with an impostor counter dies: it cannot be exiled (CR 111.7), but
/// the trigger still returns another creature card (ruling 3fb6bf1849e7).
#[test]
fn illicit_masquerade_token_with_an_impostor_counter_still_returns_another_card() {
    use crate::support::play::{bolt, resolve_everything};
    let (mut s, _ogre, giant) = impostor_ogre();
    let token = s
        .game_mut()
        .create_token("token.ally", PlayerId(0))
        .unwrap();
    s.game_mut().state.permanents[token]
        .as_mut()
        .unwrap()
        .change_counters(CounterKind::Impostor, 1);
    bolt(&mut s, token);
    resolve_everything(&mut s);
    let _ = s.choose_target(Target::GraveyardCard(giant));
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Battlefield));
}

/// Blood Spatter Analysis adds one bloodstain counter for a batch of creatures
/// dying together, however many die (CR 603.2c).
#[test]
fn blood_spatter_analysis_batched_deaths_add_one_counter() {
    use crate::support::{
        game::{enter_battlefield, pin_top},
        inspect::counters_of,
        play::{cast, resolve_everything, spend_colorless},
    };
    let mut s = five_color_setup(&["Blood Spatter Analysis", "Hill Giant", "Day of Judgment"]);
    pin_top(&mut s, &["Forest", "Forest", "Forest", "Forest"]);
    let victim = s.force_permanent_on_battlefield(1, "Hill Giant");
    let spatter = enter_battlefield(&mut s, "Blood Spatter Analysis");
    let _ = s.choose_target(Target::Permanent(victim));
    resolve_everything(&mut s);
    assert_eq!(counters_of(&s, spatter, CounterKind::Bloodstain), 1);
    s.force_permanent_on_battlefield(0, "Hill Giant");
    s.force_permanent_on_battlefield(1, "Hill Giant");
    s.force_permanent_on_battlefield(1, "Hill Giant");
    s.set_player_mana_pool(0, "2WW");
    cast(&mut s, "Day of Judgment");
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(counters_of(&s, spatter, CounterKind::Bloodstain), 2);
}

/// Connecting the Dots exiles face down: the opponent's `Observation` shows no
/// card in the exile row, and neither does the owner's ("You can't look at it", CR 406.3).
#[test]
fn connecting_the_dots_face_down_exile_is_hidden_from_the_opponent() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    use managym::agent::observation::Observation;
    let mut s = five_color_setup(&["Connecting the Dots", "Hill Giant"]);
    put_onto_battlefield(&mut s, 0, "Connecting the Dots");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    clear_summoning_sickness(&mut s, giant);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, giant);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
    let theirs = Observation::for_player(s.game(), PlayerId(1));
    let mine = Observation::for_player(s.game(), PlayerId(0));
    let in_exile = |cards: &[managym::agent::observation::CardData]| {
        cards.iter().filter(|c| c.zone == ZoneType::Exile).count()
    };
    assert_eq!(
        in_exile(&theirs.opponent_cards),
        0,
        "hidden from the opponent"
    );
    assert_eq!(in_exile(&mine.agent_cards), 0, "nobody may look at it");
}

/// "Discard your hand" is payable with an empty hand (ruling 3a941c527ad8).
#[test]
fn connecting_the_dots_discard_hand_cost_is_payable_with_an_empty_hand() {
    use crate::support::{inspect::hand, play::activate};
    let mut s = five_color_setup(&["Connecting the Dots"]);
    let dots = put_onto_battlefield(&mut s, 0, "Connecting the Dots");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::PostcombatMain);
    for card in hand(&s, 0) {
        move_card(&mut s, card, ZoneType::Graveyard);
    }
    s.set_player_mana_pool(0, "1R");
    activate(&mut s, dots, 0);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Connecting the Dots")
        .is_empty());
}

/// CR 616.1: Rest in Peace and the Voltstrider both replace the cast spell
/// going to the graveyard, so its owner chooses library bottom or exile.
#[test]
fn kylox_s_voltstrider_and_rest_in_peace_follow_the_owners_chosen_order() {
    use crate::support::{
        inspect::library,
        play::{choose_replacement, resolve_top, spend_colorless},
    };
    let mut outcomes = Vec::new();
    for pick in 0..2 {
        let (mut s, offered) = voltstrider_cast_offer(&["Rest in Peace"]);
        s.force_permanent_on_battlefield(1, "Rest in Peace");
        select_card(&mut s, offered);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        choose_replacement(&mut s, pick);
        settle(&mut s);
        s.assert_zone_size(0, ZoneType::Graveyard, 0);
        let bottom = library(&s, 0)[0];
        let in_library = s.game().state[bottom].name == "Divination";
        let exiled = zone_of(&s, offered) == Some(ZoneType::Exile);
        assert!(in_library != exiled, "exactly one replacement applies");
        outcomes.push((in_library, exiled));
    }
    assert_ne!(outcomes[0], outcomes[1], "the two picks differ");
}

/// Turn-history Cases: Burning Masks, Gorgon's Kiss and Ransacked Lab.
mod turn_history_cases {
    use super::{end_step, mark_solved, solved};
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, move_card, pin_library_top},
        inspect::zone_of,
        play::{
            activate, bolt, enter_and_settle, enter_until_target, resolve_top, select_card, settle,
        },
    };
    use managym::{state::game_object::Target, state::zone::ZoneType};

    const MASKS: &str = "Case of the Burning Masks";
    const KISS: &str = "Case of the Gorgon's Kiss";
    const LAB: &str = "Case of the Ransacked Lab";

    /// CR 120.2, 608.2h: sources, not damage events, are counted: the Case's own
    /// enters trigger and two Bolts are three sources; two are not enough.
    #[test]
    fn burning_masks_counts_distinct_damage_sources() {
        for (bolts, solves) in [(1, false), (2, true)] {
            let mut s = five_color_setup(&[MASKS, "Lightning Bolt", "Gray Ogre", "Hill Giant"]);
            let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
            let ogres: Vec<_> = (0..2)
                .map(|_| s.force_permanent_on_battlefield(1, "Gray Ogre"))
                .collect();
            let case = {
                enter_until_target(&mut s, MASKS);
                assert!(s.choose_target(Target::Permanent(theirs)));
                settle(&mut s);
                assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
                s.battlefield_permanents_named(0, MASKS)[0]
            };
            for ogre in &ogres[..bolts] {
                bolt(&mut s, *ogre);
            }
            end_step(&mut s);
            assert_eq!(solved(&s, case), solves, "{bolts} bolts");
        }
    }

    /// Solved: sacrifice, exile the top three, choose one and play it this turn.
    #[test]
    fn burning_masks_solved_plays_one_of_the_top_three() {
        use crate::support::play::castable;
        let mut s = five_color_setup(&[MASKS, "Gray Ogre", "Hill Giant", "Lightning Bolt"]);
        let case = s.force_permanent_on_battlefield(0, MASKS);
        mark_solved(&mut s, case);
        let top = pin_library_top(&mut s, 0, &["Gray Ogre", "Hill Giant", "Lightning Bolt"]);
        activate(&mut s, case, 0);
        resolve_top(&mut s);
        select_card(&mut s, top[0]);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, MASKS).is_empty());
        for card in &top {
            assert_eq!(zone_of(&s, *card), Some(ZoneType::Exile));
        }
        assert!(castable(&mut s, top[0]), "the chosen card");
        assert!(!castable(&mut s, top[1]), "the others stay exiled");
    }

    /// CR 111.7: three creature cards, wherever they came from, solve it;
    /// two do not.
    #[test]
    fn gorgons_kiss_counts_creature_cards_put_into_graveyards() {
        for (cards, solves) in [(2, false), (3, true)] {
            let mut s = five_color_setup(&[KISS, "Gray Ogre", "Lightning Bolt"]);
            let case = s.force_permanent_on_battlefield(0, KISS);
            for _ in 0..cards {
                let card = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
                move_card(&mut s, card, ZoneType::Graveyard);
            }
            let spell = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
            move_card(&mut s, spell, ZoneType::Graveyard);
            end_step(&mut s);
            assert_eq!(solved(&s, case), solves, "{cards} creature cards");
        }
    }

    /// Cards count from every graveyard (CR 700.4-style "from anywhere"),
    /// but a creature token that dies is not a card: two cards plus a token
    /// do not solve it, a third card does.
    #[test]
    fn gorgons_kiss_counts_opponent_cards_but_not_tokens() {
        for (third_card, solves) in [(false, false), (true, true)] {
            let mut s = five_color_setup(&[KISS, "Gray Ogre"]);
            let case = s.force_permanent_on_battlefield(0, KISS);
            for owner in [0, 1] {
                let card = force_new_card_in_hand(&mut s, owner, "Gray Ogre");
                move_card(&mut s, card, ZoneType::Graveyard);
            }
            let token = s
                .game_mut()
                .create_token(
                    "token.spirit_1_1_wb_flying",
                    managym::state::game_object::PlayerId(0),
                )
                .unwrap();
            let object = s.game().state.permanents[token].as_ref().unwrap().object;
            move_card(&mut s, object, ZoneType::Graveyard);
            if third_card {
                let card = crate::support::game::force_new_card_in_hand(&mut s, 1, "Gray Ogre");
                move_card(&mut s, card, ZoneType::Graveyard);
            }
            end_step(&mut s);
            assert_eq!(solved(&s, case), solves, "third card: {third_card}");
        }
    }

    /// When it enters, destroy up to one creature that was dealt damage this turn.
    #[test]
    fn gorgons_kiss_destroys_only_a_creature_dealt_damage_this_turn() {
        let mut s = five_color_setup(&[KISS, "Craw Wurm", "Lightning Bolt"]);
        let hurt = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let whole = s.force_permanent_on_battlefield(1, "Craw Wurm");
        bolt(&mut s, hurt);
        enter_until_target(&mut s, KISS);
        assert!(!s.choose_target(Target::Permanent(whole)), "undamaged");
        assert!(s.choose_target(Target::Permanent(hurt)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Craw Wurm").len(), 1);
    }

    /// Solved, the Case is a 4/4 Gorgon creature with deathtouch and lifelink
    /// in addition to its other types.
    #[test]
    fn gorgons_kiss_solved_is_a_4_4_gorgon_creature() {
        let mut s = five_color_setup(&[KISS]);
        let case = s.force_permanent_on_battlefield(0, KISS);
        let before = s.game().characteristics(case);
        assert!(!before.types.is_creature());
        mark_solved(&mut s, case);
        let after = s.game().characteristics(case);
        assert!(after.types.is_creature() && after.types.is_enchantment());
        assert_eq!(after.pt(), (4, 4));
    }

    /// CR 601.2i: four instant and sorcery casts solve it; creature spells and
    /// three casts do not.
    #[test]
    fn ransacked_lab_counts_instant_and_sorcery_casts() {
        for (bolts, creature, solves) in [(3, true, false), (4, false, true)] {
            let mut s = five_color_setup(&[LAB, "Lightning Bolt", "Craw Wurm", "Gray Ogre"]);
            let case = s.force_permanent_on_battlefield(0, LAB);
            let targets: Vec<_> = (0..bolts)
                .map(|_| s.force_permanent_on_battlefield(1, "Craw Wurm"))
                .collect();
            if creature {
                enter_and_settle(&mut s, "Gray Ogre");
            }
            for target in targets {
                bolt(&mut s, target);
            }
            end_step(&mut s);
            assert_eq!(solved(&s, case), solves, "{bolts} bolts");
        }
    }

    /// Instant and sorcery spells cost {1} less, before and after solving; a
    /// creature spell does not.
    #[test]
    fn ransacked_lab_reduces_instant_and_sorcery_costs_by_one() {
        use crate::support::{game::five_color_unfunded_setup, play::castable_with_pool};
        let mut s = five_color_unfunded_setup(&[LAB, "Divination", "Gray Ogre"]);
        let divination = force_new_card_in_hand(&mut s, 0, "Divination");
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        assert!(
            !castable_with_pool(&mut s, "1U", divination),
            "full cost 2U"
        );
        let case = s.force_permanent_on_battlefield(0, LAB);
        assert!(
            castable_with_pool(&mut s, "1U", divination),
            "unsolved: {{1}} less"
        );
        assert!(
            !castable_with_pool(&mut s, "U", divination),
            "only {{1}} less"
        );
        assert!(
            !castable_with_pool(&mut s, "2", ogre),
            "creatures: no reduction"
        );
        mark_solved(&mut s, case);
        assert!(
            castable_with_pool(&mut s, "1U", divination),
            "solved: still reduced"
        );
    }

    /// Solved, each instant or sorcery you cast draws a card.
    #[test]
    fn ransacked_lab_solved_draws_on_each_cast() {
        let mut s = five_color_setup(&[LAB, "Lightning Bolt", "Craw Wurm"]);
        let case = s.force_permanent_on_battlefield(0, LAB);
        let target = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let hand = s.zone_size(0, ZoneType::Hand);
        bolt(&mut s, target);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand, "unsolved: no draw");
        mark_solved(&mut s, case);
        let other = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let hand = s.zone_size(0, ZoneType::Hand);
        bolt(&mut s, other);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    /// CR 707.10: a copy of a spell is not cast, so two Bolts, Fork and its
    /// copy are three casts, not four.
    #[test]
    fn ransacked_lab_does_not_count_a_spell_copy() {
        use crate::support::play::{cast, cast_card};
        let mut s = five_color_setup(&[LAB, "Lightning Bolt", "Fork", "Craw Wurm"]);
        let case = s.force_permanent_on_battlefield(0, LAB);
        let wurms: Vec<_> = (0..3)
            .map(|_| s.force_permanent_on_battlefield(1, "Craw Wurm"))
            .collect();
        bolt(&mut s, wurms[0]);
        settle(&mut s);
        let second = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, second);
        assert!(s.choose_target(Target::Permanent(wurms[1])));
        let stacked = crate::support::inspect::top_spell(&s).object;
        cast(&mut s, "Fork");
        if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::StackSpell(stacked)));
        }
        settle(&mut s);
        assert!(!solved(&s, case), "the Fork copy is not a cast");
    }
}

/// Kaya, Spirits' Justice: the filtered, token-inclusive exile batch (CR 603.10a).
mod kaya_exile_batch {
    use super::pt;
    use crate::support::{
        game::{
            five_color_setup, force_new_card_in_hand, move_card, pin_library_top,
            planeswalker_with_loyalty, Scenario,
        },
        inspect::{keywords, now, stack_text, zone_of},
        play::{activate, choose, resolve_top, select_card, settle},
    };
    use managym::agent::action::Action;
    use managym::state::{
        card::Keyword,
        game_object::{PermanentId, PlayerId, Target},
        zone::ZoneType,
    };

    const KAYA: &str = "Kaya, Spirits' Justice";

    fn token(s: &mut Scenario) -> PermanentId {
        s.game_mut()
            .create_token("token.spirit_1_1_wb_flying", PlayerId(0))
            .unwrap()
    }

    /// Kaya's -2 exiles my Ogre and their Giant; only mine triggers, the token
    /// becomes a copy of the exiled card with flying, and it reverts at end of turn.
    #[test]
    fn exiled_creature_becomes_a_flying_copy_until_end_of_turn() {
        let mut s = five_color_setup(&[KAYA, "Gray Ogre", "Hill Giant"]);
        let kaya = planeswalker_with_loyalty(&mut s, KAYA, 3);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let spirit = token(&mut s);
        let ogre_object = s.game().state.permanents[ogre].as_ref().unwrap().object;
        activate(&mut s, kaya, 2);
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(giant)));
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(spirit)));
        resolve_top(&mut s);
        select_card(&mut s, ogre_object);
        settle(&mut s);
        assert_eq!(pt(&s, spirit), (2, 2), "a Gray Ogre copy");
        assert!(keywords(&s, spirit).has(Keyword::Flying));
        s.advance_to_active_step(0, managym::flow::turn::StepKind::End);
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
        assert_eq!(pt(&s, spirit), (1, 1), "reverts to the Spirit");
    }

    /// The copy outlives Kaya and the copied card leaving exile (XMage
    /// `test_CopiesOutliveKaya`); it reverts only at cleanup.
    #[test]
    fn copy_outlives_kaya_and_the_exiled_card() {
        use crate::support::game::set_counters;
        use managym::state::permanent::CounterKind;
        let mut s = five_color_setup(&[KAYA, "Gray Ogre"]);
        let kaya = planeswalker_with_loyalty(&mut s, KAYA, 3);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let spirit = token(&mut s);
        let ogre_object = s.game().state.permanents[ogre].as_ref().unwrap().object;
        activate(&mut s, kaya, 2);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(spirit)));
        resolve_top(&mut s);
        select_card(&mut s, ogre_object);
        settle(&mut s);
        assert_eq!(pt(&s, spirit), (2, 2));
        set_counters(&mut s, kaya, CounterKind::Loyalty, 0);
        settle(&mut s);
        assert_eq!(pt(&s, spirit), (2, 2), "Kaya left; copy stays");
        let exiled = now(&s, ogre_object);
        move_card(&mut s, exiled, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(pt(&s, spirit), (2, 2), "copied card left exile; copy stays");
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
        assert_eq!(pt(&s, spirit), (1, 1));
    }

    /// A batch made only of my token still triggers: a token is put into
    /// exile before it ceases to exist (CR 111.7).
    #[test]
    fn token_only_exile_triggers_for_my_token() {
        let mut s = five_color_setup(&[KAYA, "Hill Giant"]);
        let kaya = planeswalker_with_loyalty(&mut s, KAYA, 3);
        let victim = token(&mut s);
        let other = token(&mut s);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        activate(&mut s, kaya, 2);
        assert!(s.choose_target(Target::Permanent(victim)));
        assert!(s.choose_target(Target::Permanent(giant)));
        resolve_top(&mut s);
        assert!(
            s.choose_target(Target::Permanent(other)),
            "{}",
            stack_text(&s)
        );
    }

    /// CR 603.10a: a creature card leaves my graveyard face down or face up;
    /// the trigger reads the face-up card it was, not the nameless object.
    #[test]
    fn graveyard_creature_exiled_face_down_still_triggers() {
        for face_down in [false, true] {
            let mut s = five_color_setup(&[KAYA, "Gray Ogre"]);
            let _kaya = planeswalker_with_loyalty(&mut s, KAYA, 3);
            let spirit = token(&mut s);
            let card = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
            let card = move_card(&mut s, card, ZoneType::Graveyard);
            if face_down {
                s.game_mut().scenario_exile_face_down(card).expect("moved");
            } else {
                move_card(&mut s, card, ZoneType::Exile);
            }
            s.pass_priority();
            assert!(
                s.choose_target(Target::Permanent(spirit)),
                "face_down={face_down}: {:?} {}",
                s.action_space().kind,
                stack_text(&s)
            );
        }
    }

    /// +2: a creature card of mine exiled from a graveyard triggers; theirs does not.
    #[test]
    fn graveyard_exile_triggers_only_for_my_creature_cards() {
        for (owner, triggers) in [(0usize, true), (1, false)] {
            let mut s = five_color_setup(&[KAYA, "Gray Ogre", "Plains", "Forest"]);
            let kaya = planeswalker_with_loyalty(&mut s, KAYA, 3);
            let spirit = token(&mut s);
            let card = force_new_card_in_hand(&mut s, owner, "Gray Ogre");
            move_card(&mut s, card, ZoneType::Graveyard);
            pin_library_top(&mut s, 0, &["Plains", "Forest"]);
            activate(&mut s, kaya, 0);
            resolve_top(&mut s);
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            // Order the two kept cards, then pick the graveyard card to exile.
            s.step_action(0);
            s.step_action(0);
            select_card(&mut s, card);
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
            // A trigger asks for its token before it is put on the stack.
            let asked = s.choose_target(Target::Permanent(spirit));
            assert_eq!(asked, triggers, "owner {owner}: {}", stack_text(&s));
            if triggers {
                resolve_top(&mut s);
                select_card(&mut s, card);
                settle(&mut s);
                assert_eq!(pt(&s, spirit), (2, 2), "copy of the exiled Gray Ogre");
            }
        }
    }
}

/// Review witnesses for rulings on MKM Auras, Cases, lands and Kaya.
mod ruling_witnesses {
    use super::{board, end_step, mark_solved, pt, solved};
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_setup, five_color_unfunded_setup,
            force_new_card_in_hand, move_card, planeswalker_with_loyalty,
        },
        inspect::{can_play_land, card_of, now, permanent_named, stack_text, tapped, zone_of},
        play::{
            activate, attack_with_group, bolt, cast, enchant_with, flicker_permanent, pass_until,
            play_land, resolve_top, select_card, settle,
        },
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{
            game_object::{AttachmentTarget, PlayerId, Target},
            player::ManaPayment,
            zone::ZoneType,
        },
    };

    /// Two Locked Hothouses stack: three land plays in one turn, not four.
    #[test]
    fn locked_hothouse_land_plays_are_cumulative() {
        let mut s = board(&["Case of the Locked Hothouse", "Forest"]);
        s.force_permanent_on_battlefield(0, "Case of the Locked Hothouse");
        s.force_permanent_on_battlefield(0, "Case of the Locked Hothouse");
        s.advance_to_active_step(0, StepKind::Main);
        for _ in 0..3 {
            play_land(&mut s, "Forest");
        }
        let fourth = force_new_card_in_hand(&mut s, 0, "Forest");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_play_land(&s, fourth));
    }

    /// Base 0/0 plus four counters stays 4/4 after a Vehicle is crewed.
    #[test]
    fn filched_falcon_vehicle_stays_base_zero_after_crew() {
        let mut s = board(&[
            "Case of the Filched Falcon",
            "Air Response Unit",
            "Llanowar Elves",
        ]);
        let case = s.force_permanent_on_battlefield(0, "Case of the Filched Falcon");
        let unit = s.force_permanent_on_battlefield(0, "Air Response Unit");
        let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
        clear_summoning_sickness(&mut s, elves);
        mark_solved(&mut s, case);
        activate(&mut s, case, 0);
        assert!(s.choose_target(Target::Permanent(unit)));
        settle(&mut s);
        assert_eq!(pt(&s, unit), (4, 4));
        activate(&mut s, unit, 0);
        settle(&mut s);
        assert!(s.game().characteristics(unit).is_creature());
        assert_eq!(pt(&s, unit), (4, 4), "crewing leaves the 0/0 base alone");
    }

    /// Counters apply on top of Coerced to Kill's base 1/1; a later base-P/T
    /// effect overwrites it, and it overwrites an earlier one.
    #[test]
    fn coerced_to_kill_base_pt_follows_timestamps_and_counters_apply() {
        use crate::support::game::set_counters;
        use managym::state::permanent::CounterKind;
        let mut s = board(&["Coerced to Kill", "Unable to Scream", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        enchant_with(&mut s, "Coerced to Kill", "3UB", giant);
        set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 1);
        assert_eq!(pt(&s, giant), (2, 2), "counter on top of 1/1");
        enchant_with(&mut s, "Unable to Scream", "U", giant);
        assert_eq!(
            pt(&s, giant),
            (1, 3),
            "later setter 0/2 wins, counter stays"
        );

        let mut s = board(&["Coerced to Kill", "Unable to Scream", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        enchant_with(&mut s, "Unable to Scream", "U", giant);
        enchant_with(&mut s, "Coerced to Kill", "3UB", giant);
        assert_eq!(pt(&s, giant), (1, 1), "Coerced to Kill is the later setter");
    }

    /// Only the Aura's controller may activate it, even on the opponent's creature.
    #[test]
    fn dramatic_accusation_is_not_offered_to_the_creatures_controller() {
        let mut s =
            five_color_unfunded_setup(&["Dramatic Accusation", "Hill Giant", "Lightning Bolt"]);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let aura = enchant_with(&mut s, "Dramatic Accusation", "5UU", giant);
        s.set_player_mana_pool(1, "UU");
        s.set_player_mana_pool(0, "R");
        let spell = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        crate::support::play::cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        s.pass_priority();
        assert!(
            !s.action_space().actions.iter().any(|a| matches!(
                a,
                Action::ActivateAbility { permanent, .. } if *permanent == aura
            )),
            "seat 1 holds priority without the Aura's ability"
        );
    }

    /// CR 608.2b: if Due Diligence moves onto its own trigger's target, the
    /// target is no longer "other than enchanted creature" and the trigger fizzles.
    #[test]
    fn due_diligence_trigger_fizzles_when_it_attaches_to_its_target() {
        let mut s = board(&["Due Diligence", "Hill Giant"]);
        let host = s.force_permanent_on_battlefield(0, "Hill Giant");
        let other = s.force_permanent_on_battlefield(0, "Hill Giant");
        cast(&mut s, "Due Diligence");
        assert!(s.choose_target(Target::Permanent(host)));
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(other)));
        let aura = permanent_named(&s, "Due Diligence");
        let object = s.game().state.permanents[other].as_ref().unwrap().object;
        s.game_mut().state.permanents[aura]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(object));
        settle(&mut s);
        assert_eq!(pt(&s, other), (5, 5), "only the Aura's +2/+2");
    }

    /// An untapped Public Thoroughfare may pay its own trigger.
    #[test]
    fn public_thoroughfare_may_tap_itself_for_its_own_trigger() {
        let mut s = board(&["Public Thoroughfare"]);
        let land = play_land(&mut s, "Public Thoroughfare");
        s.game_mut().state.permanents[land].as_mut().unwrap().tapped = false;
        resolve_top(&mut s);
        let card = card_of(&s, land);
        select_card(&mut s, card);
        settle(&mut s);
        assert!(s.game().state.permanents[land].is_some());
        assert!(tapped(&s, land));
    }

    /// CR 603.4: if Buried in the Garden leaves first, its trigger exiles nothing.
    #[test]
    fn buried_in_the_garden_leaving_before_its_trigger_exiles_nothing() {
        let mut s = board(&["Buried in the Garden", "Forest", "Hill Giant"]);
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        cast(&mut s, "Buried in the Garden");
        assert!(s.choose_target(Target::Permanent(forest)));
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(giant)));
        let aura = card_of(&s, permanent_named(&s, "Buried in the Garden"));
        move_card(&mut s, aura, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Hill Giant").len(), 1);
    }

    /// CR 106.12a: a non-mana {T} ability adds nothing extra.
    #[test]
    fn buried_in_the_garden_ignores_a_tap_that_is_not_a_mana_ability() {
        let mut s = board(&["Buried in the Garden", "Bazaar of Baghdad"]);
        let bazaar = s.force_permanent_on_battlefield(0, "Bazaar of Baghdad");
        let before = s.game().state.players[0].mana_pool.total();
        let aura = s.force_permanent_on_battlefield(0, "Buried in the Garden");
        let host = s.game().state.permanents[bazaar].as_ref().unwrap().object;
        s.game_mut().state.permanents[aura]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(host));
        activate(&mut s, bazaar, 0);
        assert!(tapped(&s, bazaar));
        assert!(!stack_text(&s).contains("Buried"), "{}", stack_text(&s));
        assert_eq!(s.game().state.players[0].mana_pool.total(), before);
    }

    fn masks_with_pinger(extra_bolts: usize, flicker: bool) -> bool {
        let mut s = board(&[
            "Case of the Burning Masks",
            "Goblin Sharpshooter",
            "Gray Ogre",
            "Lightning Bolt",
            "Unsummon",
        ]);
        let case = s.force_permanent_on_battlefield(0, "Case of the Burning Masks");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let mut pinger = s.force_permanent_on_battlefield(0, "Goblin Sharpshooter");
        clear_summoning_sickness(&mut s, pinger);
        activate(&mut s, pinger, 0);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        if flicker {
            flicker_permanent(&mut s, pinger);
            pinger = s.battlefield_permanents_named(0, "Goblin Sharpshooter")[0];
            clear_summoning_sickness(&mut s, pinger);
            activate(&mut s, pinger, 0);
            assert!(s.choose_target(Target::Player(PlayerId(1))));
            settle(&mut s);
        }
        for _ in 0..extra_bolts {
            bolt(&mut s, ogre);
        }
        end_step(&mut s);
        solved(&s, case)
    }

    /// Ability damage credits its source; a flickered pinger is a new source (CR 400.7).
    #[test]
    fn burning_masks_counts_ability_sources_and_a_flickered_source_twice() {
        assert!(!masks_with_pinger(1, false), "pinger + bolt = 2");
        assert!(masks_with_pinger(1, true), "pinger, new pinger, bolt = 3");
    }

    /// A double striker's two damage events are one source.
    #[test]
    fn burning_masks_counts_a_double_striker_once() {
        for (bolts, solves) in [(1, false), (2, true)] {
            let mut s = board(&[
                "Case of the Burning Masks",
                "Shrike Force",
                "Gray Ogre",
                "Lightning Bolt",
            ]);
            let case = s.force_permanent_on_battlefield(0, "Case of the Burning Masks");
            let striker = s.force_permanent_on_battlefield(0, "Shrike Force");
            clear_summoning_sickness(&mut s, striker);
            for _ in 0..bolts {
                let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
                bolt(&mut s, ogre);
            }
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with_group(&mut s, &[striker]);
            end_step(&mut s);
            assert_eq!(solved(&s, case), solves, "{bolts} bolts");
        }
    }

    /// An animated Vehicle dying is an artifact card, not a creature card.
    #[test]
    fn gorgons_kiss_ignores_an_animated_vehicle() {
        let mut s = board(&[
            "Case of the Gorgon's Kiss",
            "Air Response Unit",
            "Llanowar Elves",
            "Gray Ogre",
        ]);
        let case = s.force_permanent_on_battlefield(0, "Case of the Gorgon's Kiss");
        let unit = s.force_permanent_on_battlefield(0, "Air Response Unit");
        let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
        clear_summoning_sickness(&mut s, elves);
        activate(&mut s, unit, 0);
        settle(&mut s);
        assert!(s.game().characteristics(unit).is_creature());
        let unit_card = card_of(&s, unit);
        move_card(&mut s, unit_card, ZoneType::Graveyard);
        for _ in 0..2 {
            let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
            move_card(&mut s, ogre, ZoneType::Graveyard);
        }
        end_step(&mut s);
        assert!(!solved(&s, case), "two creature cards and a Vehicle");
    }

    /// A creature card that left exile before the trigger resolves cannot be chosen.
    #[test]
    fn kaya_cannot_choose_a_card_that_left_exile() {
        let mut s = five_color_setup(&["Kaya, Spirits' Justice", "Gray Ogre"]);
        let kaya = planeswalker_with_loyalty(&mut s, "Kaya, Spirits' Justice", 3);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let spirit = s
            .game_mut()
            .create_token("token.spirit_1_1_wb_flying", PlayerId(0))
            .unwrap();
        let object = s.game().state.permanents[ogre].as_ref().unwrap().object;
        activate(&mut s, kaya, 2);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(spirit)));
        let exiled = now(&s, object);
        move_card(&mut s, exiled, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(pt(&s, spirit), (1, 1), "nothing left to copy");
        assert_eq!(zone_of(&s, now(&s, object)), Some(ZoneType::Graveyard));
    }

    /// The token copies Clone's printed 0/0, not the creature Clone copied, so it dies.
    #[test]
    fn kaya_token_copies_the_printed_clone_not_what_it_copied() {
        let mut s = five_color_setup(&["Kaya, Spirits' Justice", "Clone", "Hill Giant"]);
        let kaya = planeswalker_with_loyalty(&mut s, "Kaya, Spirits' Justice", 3);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        crate::support::play::cast_clone_as(&mut s, giant);
        let clone = s.battlefield_permanents_named(0, "Hill Giant")[0];
        let spirit = s
            .game_mut()
            .create_token("token.spirit_1_1_wb_flying", PlayerId(0))
            .unwrap();
        let object = s.game().state.permanents[clone].as_ref().unwrap().object;
        activate(&mut s, kaya, 2);
        assert!(s.choose_target(Target::Permanent(clone)));
        assert!(s.choose_target(Target::Permanent(giant)));
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(spirit)));
        resolve_top(&mut s);
        select_card(&mut s, object);
        settle(&mut s);
        assert!(
            s.game().state.permanents[spirit].is_none(),
            "a printed 0/0 Clone copy dies"
        );
    }
    /// Attaching Burden of Proof to a blocker does not unblock the Detective.
    #[test]
    fn burden_of_proof_on_a_blocker_leaves_the_detective_blocked() {
        let mut s = board(&["Burden of Proof", "Novice Inspector", "Hill Giant"]);
        let detective = s.force_permanent_on_battlefield(0, "Novice Inspector");
        clear_summoning_sickness(&mut s, detective);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let life = s.life(1);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[detective]);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        s.declare_block();
        s.set_player_mana_pool(0, "5UU");
        cast(&mut s, "Burden of Proof");
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(pt(&s, giant), (1, 1), "base 1/1 blocker");
        s.advance_to_active_step(0, StepKind::End);
        assert_eq!(s.life(1), life, "still blocked, no damage to the player");
    }
}

// ---------------------------------------------------------------------------
// Murders at Karlov Manor instants (part 1)
// ---------------------------------------------------------------------------

/// Casts `spell` with `mana` at the player's own `Hill Giant` (3/3) and
/// resolves it, returning the scenario and the giant.
fn pump_hill_giant(spell: &str, mana: &str) -> (Scenario, PermanentId) {
    let mut s = five_color_setup(&[spell, "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    s.set_player_mana_pool(0, mana);
    cast_owned(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    (s, giant)
}

fn clues(s: &Scenario) -> usize {
    s.battlefield_permanents_named(0, "Clue Token").len()
}

#[test]
fn fanatical_strength_pumps_three_and_tramples() {
    use crate::support::inspect::keywords;
    use managym::state::card::Keyword;
    let (s, giant) = pump_hill_giant("Fanatical Strength", "1G");
    assert_eq!(s.game().characteristics(giant).pt(), (6, 6));
    assert!(keywords(&s, giant).has(Keyword::Trample));
}

#[test]
fn the_chase_is_on_gives_first_strike_and_investigates() {
    use crate::support::inspect::keywords;
    use managym::state::card::Keyword;
    let (s, giant) = pump_hill_giant("The Chase Is On", "2R");
    assert_eq!(s.game().characteristics(giant).pt(), (6, 3));
    assert!(keywords(&s, giant).has(Keyword::FirstStrike));
    assert_eq!(clues(&s), 1);
}

#[test]
fn toxin_analysis_gives_deathtouch_lifelink_and_investigates() {
    use crate::support::inspect::keywords;
    use managym::state::card::Keyword;
    let (s, giant) = pump_hill_giant("Toxin Analysis", "B");
    assert!(keywords(&s, giant).has(Keyword::Deathtouch));
    assert!(keywords(&s, giant).has(Keyword::Lifelink));
    assert_eq!(clues(&s), 1);
}

#[test]
fn auspicious_arrival_pumps_two_and_investigates() {
    let (s, giant) = pump_hill_giant("Auspicious Arrival", "1W");
    assert_eq!(s.game().characteristics(giant).pt(), (5, 5));
    assert_eq!(clues(&s), 1);
}

#[test]
fn get_a_leg_up_counts_creatures_at_resolution_and_grants_reach() {
    use crate::support::inspect::keywords;
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Get a Leg Up", "Hill Giant", "Gray Ogre"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "G");
    cast_owned(&mut s, "Get a Leg Up");
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    // Two creatures you control, not the opponent's.
    assert_eq!(s.game().characteristics(giant).pt(), (5, 5));
    assert!(keywords(&s, giant).has(Keyword::Reach));
}

#[test]
fn on_the_job_pumps_only_your_creatures_and_investigates() {
    let mut s = five_color_setup(&["On the Job", "Hill Giant", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "2WW");
    cast_owned(&mut s, "On the Job");
    settle(&mut s);
    assert_eq!(s.game().characteristics(mine).pt(), (5, 4));
    assert_eq!(s.game().characteristics(theirs).pt(), (2, 2));
    assert_eq!(clues(&s), 1);
}

#[test]
fn galvanize_deals_five_after_two_draws_this_turn() {
    for draws in [0, 2] {
        let mut s = five_color_setup(&["Galvanize", "Hill Giant", "Serra Angel"]);
        let target = s.force_permanent_on_battlefield(1, "Serra Angel");
        let angel = card_of(&s, target);
        s.game_mut().draw_cards(PlayerId(0), draws);
        s.set_player_mana_pool(0, "1R");
        cast_owned(&mut s, "Galvanize");
        assert!(s.choose_target(Target::Permanent(target)));
        settle(&mut s);
        // Serra Angel has toughness 4: only the five-damage mode kills it.
        assert_eq!(permanent_of(&s, angel).is_none(), draws >= 2);
    }
}

fn suspected(s: &Scenario, id: PermanentId) -> bool {
    use managym::state::permanent::Designation;
    s.game().state.permanents[id]
        .as_ref()
        .unwrap()
        .has_designation(Designation::Suspected)
}

fn controller_of(s: &Scenario, id: PermanentId) -> PlayerId {
    s.game().state.permanents[id].as_ref().unwrap().controller
}

#[test]
fn archdruids_charm_puts_lands_onto_the_battlefield_tapped_and_creatures_in_hand() {
    use crate::support::inspect::{library, offered_cards, tapped};
    use crate::support::play::choose_mode;

    for (name, destination) in [
        ("Forest", ZoneType::Battlefield),
        ("Hill Giant", ZoneType::Hand),
    ] {
        let mut s = five_color_setup(&["Archdruid's Charm", "Hill Giant"]);
        s.set_player_mana_pool(0, "GGG");
        cast_owned(&mut s, "Archdruid's Charm");
        choose_mode(&mut s, 0);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let card = offered_cards(&s)
            .into_iter()
            .find(|c| s.game().state[*c].name.as_str() == name)
            .expect("search offers the card");
        let before = library(&s, 0).len();
        select_card(&mut s, card);
        settle(&mut s);
        assert_eq!(library(&s, 0).len(), before - 1);
        assert_eq!(zone_of(&s, card), Some(destination));
        if destination == ZoneType::Battlefield {
            assert!(tapped(&s, permanent_of(&s, card).unwrap()));
        }
    }
}

#[test]
fn archdruids_charm_exiles_an_artifact() {
    use crate::support::play::choose_mode;
    let mut s = five_color_setup(&["Archdruid's Charm", "Sol Ring"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let ring_card = card_of(&s, ring);
    s.set_player_mana_pool(0, "GGG");
    cast_owned(&mut s, "Archdruid's Charm");
    choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Permanent(ring)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ring_card), Some(ZoneType::Exile));
}

#[test]
fn behind_the_mask_makes_an_artifact_creature_four_three_or_one_one_with_evidence() {
    use crate::support::game::plant_in_graveyard;
    use crate::support::play::pay_rest;
    // No evidence collected: base 4/3.
    let mut s = five_color_setup(&["Behind the Mask", "Hill Giant", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "U");
    cast_owned(&mut s, "Behind the Mask");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 3));

    // Evidence collected (mana value 7 from the graveyard): base 1/1.
    let mut s = five_color_setup(&["Behind the Mask", "Hill Giant", "Gray Ogre"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let a = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let b = plant_in_graveyard(&mut s, 0, "Hill Giant");
    s.set_player_mana_pool(0, "U");
    cast_owned(&mut s, "Behind the Mask");
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    assert!(s.choose_target(Target::Permanent(giant)));
    select_card(&mut s, a);
    select_card(&mut s, b);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(giant).pt(), (1, 1));
}

#[test]
fn caught_red_handed_steals_untaps_and_suspects_until_end_of_turn() {
    use crate::support::inspect::{keywords, tapped};
    use crate::support::play::tap;
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Caught Red-Handed", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    tap(&mut s, giant);
    s.set_player_mana_pool(0, "4R");
    cast_owned(&mut s, "Caught Red-Handed");
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(controller_of(&s, giant), PlayerId(0));
    assert!(!tapped(&s, giant));
    assert!(keywords(&s, giant).has(Keyword::Haste));
    assert!(suspected(&s, giant));
}

#[test]
fn demand_answers_draws_two_after_discarding_a_card() {
    use crate::support::inspect::hand;
    use crate::support::play::select_cost_cards;
    let mut s = five_color_setup(&["Demand Answers", "Hill Giant"]);
    s.force_card_in_hand(0, "Hill Giant");
    s.set_player_mana_pool(0, "1R");
    let before = hand(&s, 0).len();
    cast_owned(&mut s, "Demand Answers");
    select_cost_cards(&mut s);
    settle(&mut s);
    // The discarded card leaves the hand; two are drawn.
    assert_eq!(hand(&s, 0).len(), before + 1);
}

#[test]
fn drag_the_canal_makes_a_detective_and_rewards_a_death_this_turn() {
    use crate::support::play::bolt;
    let mut quiet = five_color_setup(&["Drag the Canal"]);
    quiet.set_player_mana_pool(0, "UB");
    cast_owned(&mut quiet, "Drag the Canal");
    settle(&mut quiet);
    assert_eq!(
        quiet
            .battlefield_permanents_named(0, "Detective Token")
            .len(),
        1
    );
    assert_eq!(clues(&quiet), 0);
    quiet.assert_life(0, 20);

    let mut s = five_color_setup(&["Drag the Canal", "Gray Ogre", "Lightning Bolt"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    bolt(&mut s, ogre);
    settle(&mut s);
    s.set_player_mana_pool(0, "UB");
    cast_owned(&mut s, "Drag the Canal");
    settle(&mut s);
    assert_eq!(clues(&s), 1);
    s.assert_life(0, 22);
}

#[test]
fn felonious_rage_pumps_hastes_and_leaves_a_detective_when_it_dies() {
    use crate::support::inspect::keywords;
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&[
        "Felonious Rage",
        "Hill Giant",
        "Gray Ogre",
        "Lightning Bolt",
    ]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    s.set_player_mana_pool(0, "R");
    cast_owned(&mut s, "Felonious Rage");
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(giant).pt(), (5, 3));
    assert!(keywords(&s, giant).has(Keyword::Haste));
    crate::support::play::bolt(&mut s, giant);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Detective Token").len(),
        1
    );
}

#[test]
fn it_doesnt_add_up_returns_a_creature_suspected() {
    use crate::support::game::plant_in_graveyard;
    let mut s = five_color_setup(&["It Doesn't Add Up", "Hill Giant"]);
    let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
    s.set_player_mana_pool(0, "3BB");
    cast_owned(&mut s, "It Doesn't Add Up");
    assert!(s.choose_target(Target::GraveyardCard(giant)));
    settle(&mut s);
    let permanent = permanent_of(&s, giant).expect("returned");
    assert!(suspected(&s, permanent));
}

#[test]
fn not_on_my_watch_exiles_only_attacking_creatures() {
    use crate::support::play::attack_with;
    let mut s = five_color_setup(&["Not on My Watch", "Hill Giant", "Gray Ogre"]);
    let attacker = s.force_permanent_on_battlefield(1, "Hill Giant");
    let idle = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let attacker_card = card_of(&s, attacker);
    crate::support::game::clear_summoning_sickness(&mut s, attacker);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    attack_with(&mut s, attacker);
    s.pass_priority();
    s.set_player_mana_pool(0, "1W");
    cast_owned(&mut s, "Not on My Watch");
    let offered = crate::support::inspect::offered_targets(&s);
    assert!(offered.contains(&Target::Permanent(attacker)));
    assert!(!offered.contains(&Target::Permanent(idle)));
    assert!(s.choose_target(Target::Permanent(attacker)));
    settle(&mut s);
    assert_eq!(zone_of(&s, attacker_card), Some(ZoneType::Exile));
}

#[test]
fn out_cold_taps_two_creatures_with_stun_counters_and_investigates() {
    use crate::support::inspect::{counters_of, tapped};
    let mut s = five_color_setup(&["Out Cold", "Hill Giant", "Gray Ogre"]);
    let a = s.force_permanent_on_battlefield(1, "Hill Giant");
    let b = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "3U");
    cast_owned(&mut s, "Out Cold");
    assert!(s.choose_target(Target::Permanent(a)));
    assert!(s.choose_target(Target::Permanent(b)));
    settle(&mut s);
    for id in [a, b] {
        assert!(tapped(&s, id));
        assert_eq!(counters_of(&s, id, CounterKind::Stun), 1);
    }
    assert_eq!(clues(&s), 1);
}

#[test]
fn presumed_dead_returns_the_creature_suspected_when_it_dies() {
    let mut s = five_color_setup(&["Presumed Dead", "Hill Giant", "Lightning Bolt"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let card = card_of(&s, giant);
    s.set_player_mana_pool(0, "1B");
    cast_owned(&mut s, "Presumed Dead");
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(giant).pt(), (5, 3));
    crate::support::play::bolt(&mut s, giant);
    settle(&mut s);
    let back = permanent_of(&s, card).expect("returned to the battlefield");
    assert!(suspected(&s, back));
    assert_eq!(controller_of(&s, back), PlayerId(0));
}

#[test]
fn reasonable_doubt_counters_unless_its_controller_pays_two_and_suspects() {
    use crate::support::inspect::{now, stack_spell_card};
    let mut s = five_color_setup(&["Reasonable Doubt", "Hill Giant", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "3R");
    let giant = cast_owned(&mut s, "Hill Giant");
    s.set_player_mana_pool(0, "1U");
    cast_owned(&mut s, "Reasonable Doubt");
    let spell = stack_spell_card(&s, "Hill Giant");
    assert!(s.choose_target(Target::StackSpell(now(&s, spell))));
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    // The caster has no mana left to pay {2}: the Giant is countered.
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Graveyard));
    assert!(suspected(&s, ogre));
}

#[test]
fn slice_from_the_shadows_gives_minus_x_and_cannot_be_countered() {
    let mut s = five_color_setup(&["Slice from the Shadows", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.set_player_mana_pool(0, "2B");
    cast_owned(&mut s, "Slice from the Shadows");
    crate::support::play::choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(giant).pt(), (1, 1));
}

#[test]
fn sudden_setback_puts_a_nonland_permanent_on_top_of_its_owners_library() {
    use crate::support::inspect::library_top;
    let mut s = five_color_setup(&["Sudden Setback", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let card = card_of(&s, giant);
    s.set_player_mana_pool(0, "2UU");
    cast_owned(&mut s, "Sudden Setback");
    assert!(s.choose_target(Target::Permanent(giant)));
    settle_choosing_top(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Library));
    assert_eq!(library_top(&s, 1), crate::support::inspect::now(&s, card));
}

fn settle_choosing_top(s: &mut Scenario) {
    for _ in 0..20 {
        if s.action_space().kind == ActionSpaceKind::Modal {
            crate::support::play::choose_mode(s, 0);
        } else if s.action_space().kind == ActionSpaceKind::Priority
            && s.game().state.stack_objects.is_empty()
        {
            return;
        } else {
            s.pass_priority();
        }
    }
}

#[test]
fn reenact_the_crime_casts_a_free_copy_of_a_card_put_into_a_graveyard_this_turn() {
    use crate::support::game::force_new_card_in_hand;
    let mut s = five_color_setup(&["Reenact the Crime", "Lightning Bolt"]);
    let bolt = crate::support::game::force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    move_card(&mut s, bolt, ZoneType::Graveyard);
    let reenact = force_new_card_in_hand(&mut s, 0, "Reenact the Crime");
    s.set_player_mana_pool(0, "1UUU");
    crate::support::play::cast_card(&mut s, reenact);
    assert!(
        s.choose_target(Target::GraveyardCard(crate::support::inspect::now(
            &s, bolt
        )))
    );
    crate::support::play::pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let copy = match s.action_space().actions.as_slice() {
        [Action::SelectCard { object, .. }, Action::Decline { .. }] => *object,
        other => panic!("expected a free cast offer, got {other:?}"),
    };
    select_card(&mut s, copy);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    assert_eq!(s.life(0), 17, "the free copy resolved");
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
}

#[test]
fn reenact_the_crime_cannot_target_a_land_card() {
    use crate::support::game::force_new_card_in_hand;
    let mut s = five_color_setup(&["Reenact the Crime", "Forest"]);
    let forest = crate::support::game::force_new_card_in_hand(&mut s, 1, "Forest");
    move_card(&mut s, forest, ZoneType::Graveyard);
    let reenact = force_new_card_in_hand(&mut s, 0, "Reenact the Crime");
    s.set_player_mana_pool(0, "1UUU");
    let _ = forest;
    assert!(
        !crate::support::play::castable(&mut s, reenact),
        "a land card is no legal target"
    );
}

#[test]
fn outrageous_robbery_exiles_x_face_down_and_lets_any_mana_cast_or_land_play() {
    use crate::support::{
        game::{force_new_card_in_hand, pin_library_top},
        inspect::can_play_land,
        play::{cast_card, castable},
    };
    use managym::agent::observation::Observation;
    let mut s = five_color_setup(&["Outrageous Robbery", "Hill Giant", "Forest"]);
    let top = pin_library_top(&mut s, 1, &["Hill Giant", "Forest", "Forest", "Forest"]);
    let robbery = force_new_card_in_hand(&mut s, 0, "Outrageous Robbery");
    s.set_player_mana_pool(0, "2BB");
    cast_card(&mut s, robbery);
    crate::support::play::choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, top[2]), Some(ZoneType::Library));
    let opponent = format!("{:?}", Observation::for_player(s.game(), PlayerId(1)));
    assert!(
        !opponent.contains("Hill Giant"),
        "face down to its owner's viewer"
    );
    assert!(can_play_land(&s, top[1]));
    s.set_player_mana_pool(0, "UUUU");
    assert!(castable(&mut s, top[0]), "any type of mana pays for it");
}

#[test]
fn eliminate_the_impossible_shrinks_opposing_creatures_and_unsuspects_them() {
    use crate::support::{
        cards::cant_block_sources,
        inspect::{keywords, permanent, pt_modifications},
    };
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["J. Jonah Jameson", "Gray Ogre", "Eliminate the Impossible"]);
    let suspected_ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let plain_ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let own_ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    jonah_suspects(&mut s, suspected_ogre);
    jonah_suspects(&mut s, own_ogre);
    jonah_suspects(&mut s, second);
    assert!(keywords(&s, suspected_ogre).has(Keyword::Menace));
    assert_eq!(cant_block_sources(&s, suspected_ogre).len(), 1);

    let original = s.clone();
    let own_object = permanent(&s, own_ogre).object;
    eliminate_the_impossible(&mut s);

    for id in [suspected_ogre, second] {
        assert!(suspected(&original, id));
        assert_eq!(cant_block_sources(&original, id).len(), 1);
        assert!(!suspected(&s, id));
        assert!(!keywords(&s, id).has(Keyword::Menace));
        assert!(cant_block_sources(&s, id).is_empty());
        assert_eq!(pt_modifications(&s, id), (-2, 0));
        let object = permanent(&s, id).object;
        assert_eq!(s.game().state.effects.on(object).count(), 1);
    }
    assert!(s
        .game()
        .state
        .effects
        .on(own_object)
        .eq(original.game().state.effects.on(own_object)));
    assert_eq!(pt_modifications(&s, plain_ogre), (-2, 0));
    assert_eq!(pt_modifications(&s, own_ogre), (0, 0));
    assert!(suspected(&s, own_ogre), "only opponents' creatures");
    assert!(keywords(&s, own_ogre).has(Keyword::Menace));

    // A creature they control only after resolution is untouched.
    let later = s.force_permanent_on_battlefield(1, "Gray Ogre");
    assert_eq!(pt_modifications(&s, later), (0, 0));
}

#[test]
fn officious_interrogation_charges_per_extra_target_and_counts_both_players_creatures() {
    use crate::support::{game::force_new_card_in_hand, play::cast_card};
    let mut s = five_color_setup(&["Officious Interrogation", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let spell = force_new_card_in_hand(&mut s, 0, "Officious Interrogation");
    // {W}{U} + {W}{U} for the second target (CR 601.2f).
    s.set_player_mana_pool(0, "WUWU");
    cast_card(&mut s, spell);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 3);
}

#[test]
fn officious_interrogation_with_one_target_costs_only_its_printed_cost() {
    use crate::support::{game::force_new_card_in_hand, play::cast_card};
    let mut s = five_color_setup(&["Officious Interrogation", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let spell = force_new_card_in_hand(&mut s, 0, "Officious Interrogation");
    s.set_player_mana_pool(0, "WU");
    cast_card(&mut s, spell);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(
        !s.choose_target(Target::Player(PlayerId(0))),
        "a second target would cost {{W}}{{U}} more"
    );
}

fn face_down_permanents(s: &Scenario) -> Vec<PermanentId> {
    let state = &s.game().state;
    (0..state.permanents.len())
        .map(PermanentId)
        .filter(|&id| {
            state.permanents[id]
                .as_ref()
                .is_some_and(|p| state[p.object].is_face_down())
        })
        .collect()
}

fn cast_expose_cloak_mode(s: &mut Scenario) {
    s.set_player_mana_pool(0, "1R");
    cast_owned(s, "Expose the Culprit");
    crate::support::play::choose_mode(s, 1);
}

fn select_for_cloak(s: &mut Scenario, cards: &[ObjectId]) {
    pass_until(s, ActionSpaceKind::LookAndSelect);
    for &card in cards {
        select_card(s, card);
    }
    settle(s);
}

fn give_disguise(s: &mut Scenario, id: PermanentId) -> ObjectId {
    use managym::state::{card::StaticAbility, mana::ManaCost};
    let object = card_of(s, id);
    s.game_mut().state[object]
        .statics
        .push(StaticAbility::Disguise(ManaCost::parse("{1}")));
    s.game_mut().scenario_refresh_priority().unwrap();
    object
}

#[test]
fn expose_the_culprit_cloaks_only_the_face_up_disguise_creatures_you_choose() {
    let mut s = five_color_setup(&["Expose the Culprit", "Gray Ogre"]);
    let first_id = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let first = give_disguise(&mut s, first_id);
    let second_id = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let second = give_disguise(&mut s, second_id);
    let plain = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let plain = card_of(&s, plain);
    cast_expose_cloak_mode(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let offered = crate::support::inspect::offered_cards(&s);
    assert!(offered.contains(&first) && offered.contains(&second));
    assert!(!offered.contains(&plain), "a creature without disguise");
    select_card(&mut s, first);
    select_card(&mut s, second);
    settle(&mut s);
    let cloaked = face_down_permanents(&s);
    assert_eq!(cloaked.len(), 2);
    assert!(cloaked
        .iter()
        .all(|&id| controller_of(&s, id) == PlayerId(0)));
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}

#[test]
fn expose_the_culprit_mode_two_with_no_disguise_creatures_does_nothing() {
    let mut s = five_color_setup(&["Expose the Culprit", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast_expose_cloak_mode(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}

#[test]
fn expose_the_culprit_mode_one_turns_a_face_down_creature_face_up() {
    use crate::support::play::choose_mode;
    let mut s = five_color_setup(&["Expose the Culprit", "Gray Ogre"]);
    let top = crate::support::game::pin_top(&mut s, &["Gray Ogre"])[0];
    let object = s.game_mut().manifest(top, PlayerId(1));
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(s.game().state[object].is_face_down());
    s.set_player_mana_pool(0, "1R");
    cast_owned(&mut s, "Expose the Culprit");
    choose_mode(&mut s, 0);
    // The lone face-down creature is the only legal target and is chosen for us.
    settle(&mut s);
    assert!(!s.game().state[object].is_face_down());
}

/// Replace the permanent with a new object of the same card, so spells that
/// targeted the old one see an illegal target (CR 400.7, 608.2b).
fn replace_with_new_object(s: &mut Scenario, id: PermanentId) {
    let object = card_of(s, id);
    let object = move_card(s, object, ZoneType::Hand);
    move_card(s, object, ZoneType::Battlefield);
}

fn cast_archdruids_damage_mode() -> (Scenario, PermanentId, PermanentId) {
    use crate::support::play::choose_mode;
    let mut s = five_color_setup(&["Archdruid's Charm", "Hill Giant", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "GGG");
    cast_owned(&mut s, "Archdruid's Charm");
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::Permanent(mine)));
    assert!(s.choose_target(Target::Permanent(theirs)));
    (s, mine, theirs)
}

#[test]
fn archdruids_charm_adds_a_counter_and_only_your_creature_deals_damage() {
    let (mut s, mine, theirs) = cast_archdruids_damage_mode();
    let target = card_of(&s, theirs);
    settle(&mut s);
    assert_eq!(counters(&s, mine), 1);
    assert_eq!(crate::support::inspect::permanent(&s, mine).damage, 0);
    assert_eq!(zone_of(&s, target), Some(ZoneType::Graveyard));
}

#[test]
fn archdruids_charm_damage_mode_needs_a_creature_on_each_side() {
    let mut s = five_color_setup(&["Archdruid's Charm", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Hill Giant");
    s.set_player_mana_pool(0, "GGG");
    cast_owned(&mut s, "Archdruid's Charm");
    let offers_damage = s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::ChooseMode { mode: 1, .. }));
    assert!(!offers_damage, "no creature you don't control to target");
}

#[test]
fn archdruids_charm_deals_no_damage_when_your_creature_is_no_longer_a_legal_target() {
    let (mut s, mine, theirs) = cast_archdruids_damage_mode();
    let target = card_of(&s, theirs);
    replace_with_new_object(&mut s, mine);
    settle(&mut s);
    assert_eq!(zone_of(&s, target), Some(ZoneType::Battlefield));
}

#[test]
fn archdruids_charm_still_adds_the_counter_when_the_other_creature_is_illegal() {
    let (mut s, mine, theirs) = cast_archdruids_damage_mode();
    let target = card_of(&s, theirs);
    replace_with_new_object(&mut s, theirs);
    settle(&mut s);
    assert_eq!(counters(&s, mine), 1);
    assert_eq!(zone_of(&s, target), Some(ZoneType::Battlefield));
}

#[test]
fn get_a_leg_up_bonus_is_locked_when_it_resolves() {
    let (mut s, giant) = pump_hill_giant("Get a Leg Up", "G");
    assert_eq!(s.game().characteristics(giant).pt(), (4, 4));
    s.force_permanent_on_battlefield(0, "Hill Giant");
    assert_eq!(s.game().characteristics(giant).pt(), (4, 4));
}

#[test]
fn out_cold_may_have_no_targets_and_fizzles_when_every_target_is_illegal() {
    let mut s = five_color_setup(&["Out Cold", "Hill Giant"]);
    s.force_permanent_on_battlefield(1, "Hill Giant");
    s.set_player_mana_pool(0, "3U");
    cast_owned(&mut s, "Out Cold");
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(clues(&s), 1, "zero targets still investigates");

    let mut s = five_color_setup(&["Out Cold", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.set_player_mana_pool(0, "3U");
    cast_owned(&mut s, "Out Cold");
    assert!(s.choose_target(Target::Permanent(giant)));
    replace_with_new_object(&mut s, giant);
    settle(&mut s);
    assert_eq!(clues(&s), 0, "all targets illegal: no effect, no Clue");
}

#[test]
fn officious_interrogation_may_have_no_targets_and_never_repeats_a_target() {
    use crate::support::{game::force_new_card_in_hand, play::cast_card};
    let mut s = five_color_setup(&["Officious Interrogation", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let spell = force_new_card_in_hand(&mut s, 0, "Officious Interrogation");
    s.set_player_mana_pool(0, "WUWU");
    cast_card(&mut s, spell);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(
        !s.choose_target(Target::Player(PlayerId(1))),
        "CR 115.3: the same player cannot be chosen twice"
    );

    let mut s = five_color_setup(&["Officious Interrogation", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let spell = force_new_card_in_hand(&mut s, 0, "Officious Interrogation");
    s.set_player_mana_pool(0, "WU");
    cast_card(&mut s, spell);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 0);
}

#[test]
fn officious_interrogation_keeps_its_mana_value_with_extra_targets() {
    use crate::support::{game::force_new_card_in_hand, play::cast_card};
    let mut s = five_color_setup(&["Officious Interrogation"]);
    let spell = force_new_card_in_hand(&mut s, 0, "Officious Interrogation");
    s.set_player_mana_pool(0, "WUWU");
    cast_card(&mut s, spell);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let on_stack = crate::support::inspect::now(&s, spell);
    assert_eq!(
        s.game().state[on_stack]
            .mana_cost
            .as_ref()
            .unwrap()
            .mana_value,
        2
    );
}

#[test]
fn reasonable_doubt_cannot_be_cast_without_a_spell_to_target() {
    use crate::support::{game::force_new_card_in_hand, play::castable};
    let mut s = five_color_setup(&["Reasonable Doubt"]);
    let spell = force_new_card_in_hand(&mut s, 0, "Reasonable Doubt");
    s.set_player_mana_pool(0, "1U");
    assert!(!castable(&mut s, spell));
}

#[test]
fn sudden_setback_lets_the_owner_choose_top_or_bottom() {
    let mut s = five_color_setup(&["Sudden Setback", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.set_player_mana_pool(0, "2UU");
    cast_owned(&mut s, "Sudden Setback");
    assert!(s.choose_target(Target::Permanent(giant)));
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert!(matches!(
        s.action_space().actions[0],
        Action::ChooseMode {
            player: PlayerId(1),
            ..
        }
    ));
}

/// Slice from the Shadows and Out Cold cannot be countered, so declining to
/// pay a target's ward cost leaves them on the stack to resolve.
fn ward_declined_still_resolves(
    spell: &str,
    mana: &str,
    mode: Option<usize>,
) -> (Scenario, PermanentId) {
    let mut s = five_color_setup(&[spell, "Vein Ripper", "Gray Ogre"]);
    s.game_mut().skip_trivial = false;
    let ripper = s.force_permanent_on_battlefield(1, "Vein Ripper");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, mana);
    cast_owned(&mut s, spell);
    if let Some(mode) = mode {
        crate::support::play::choose_mode(&mut s, mode);
    }
    assert!(s.choose_target(Target::Permanent(ripper)));
    crate::support::play::pay_rest(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    (s, ripper)
}

#[test]
fn slice_from_the_shadows_is_not_countered_when_ward_is_declined() {
    let (s, ripper) = ward_declined_still_resolves("Slice from the Shadows", "2B", Some(2));
    assert_eq!(s.game().characteristics(ripper).pt(), (4, 3));
}

#[test]
fn out_cold_is_not_countered_when_ward_is_declined() {
    let (s, ripper) = ward_declined_still_resolves("Out Cold", "3U", None);
    assert_eq!(clues(&s), 1);
    assert!(crate::support::inspect::tapped(&s, ripper));
}

#[test]
fn behind_the_mask_overwrites_earlier_base_stats_but_keeps_counters() {
    use crate::support::play::pay_rest;
    let mut s = five_color_setup(&["Behind the Mask", "Gray Ogre", "Hill Giant"]);
    s.game_mut().skip_trivial = false;
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 1);
    // First cast without evidence (base 4/3), then a later cast with
    // evidence (base 1/1) overwrites it; the counter applies throughout.
    s.set_player_mana_pool(0, "UU");
    cast_owned(&mut s, "Behind the Mask");
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(giant).pt(), (5, 4));

    let a = crate::support::game::plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let b = crate::support::game::plant_in_graveyard(&mut s, 0, "Hill Giant");
    cast_owned(&mut s, "Behind the Mask");
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    assert!(s.choose_target(Target::Permanent(giant)));
    select_card(&mut s, a);
    select_card(&mut s, b);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(giant).pt(), (2, 2));
}

#[test]
fn officious_interrogation_ignores_a_target_player_that_became_illegal() {
    use crate::support::{game::force_new_card_in_hand, play::cast_card};
    let mut s = five_color_setup(&["Officious Interrogation", "Gray Ogre", "Crystal Barricade"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let spell = force_new_card_in_hand(&mut s, 0, "Officious Interrogation");
    s.set_player_mana_pool(0, "WUWU");
    cast_card(&mut s, spell);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    // CR 608.2b: the opponent gains hexproof, so that target is illegal.
    s.force_permanent_on_battlefield(1, "Crystal Barricade");
    s.game_mut().scenario_refresh_priority().unwrap();
    settle(&mut s);
    // Only your own creature counts: one Clue, not three.
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
}

#[test]
fn reenact_the_crime_free_cast_of_officious_interrogation_still_pays_for_extra_targets() {
    use crate::support::game::force_new_card_in_hand;
    let mut s = five_color_setup(&["Reenact the Crime", "Officious Interrogation"]);
    let spell = crate::support::game::force_new_card_in_hand(&mut s, 1, "Officious Interrogation");
    move_card(&mut s, spell, ZoneType::Graveyard);
    let reenact = force_new_card_in_hand(&mut s, 0, "Reenact the Crime");
    s.set_player_mana_pool(0, "1UUU");
    crate::support::play::cast_card(&mut s, reenact);
    assert!(
        s.choose_target(Target::GraveyardCard(crate::support::inspect::now(
            &s, spell
        )))
    );
    crate::support::play::pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let copy = match s.action_space().actions.as_slice() {
        [Action::SelectCard { object, .. }, Action::Decline { .. }] => *object,
        other => panic!("expected a free cast offer, got {other:?}"),
    };
    select_card(&mut s, copy);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    assert!(
        !s.choose_target(Target::Player(PlayerId(1))),
        "the second target's {{W}}{{U}} is still owed with no mana cost"
    );
}

#[test]
fn reenact_the_crime_free_cast_of_demand_answers_still_pays_its_discard() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::hand,
        play::{cast_card, select_cost_cards},
    };
    let mut s = five_color_setup(&["Reenact the Crime", "Demand Answers", "Hill Giant"]);
    s.force_card_in_hand(0, "Hill Giant");
    let answers = crate::support::game::force_new_card_in_hand(&mut s, 1, "Demand Answers");
    move_card(&mut s, answers, ZoneType::Graveyard);
    let reenact = force_new_card_in_hand(&mut s, 0, "Reenact the Crime");
    s.set_player_mana_pool(0, "1UUU");
    cast_card(&mut s, reenact);
    assert!(
        s.choose_target(Target::GraveyardCard(crate::support::inspect::now(
            &s, answers
        )))
    );
    let before = hand(&s, 0).len();
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let copy = match s.action_space().actions.as_slice() {
        [Action::SelectCard { object, .. }, Action::Decline { .. }] => *object,
        other => panic!("expected a free cast offer, got {other:?}"),
    };
    select_card(&mut s, copy);
    select_cost_cards(&mut s);
    settle(&mut s);
    // One discarded for the mandatory additional cost, two drawn.
    assert_eq!(hand(&s, 0).len(), before + 1);
}

#[test]
fn expose_the_culprit_cloaks_hide_which_creature_is_which_from_opponents() {
    use crate::support::inspect::library;
    use managym::agent::observation::Observation;

    fn run() -> [Observation; 2] {
        let mut s = five_color_setup(&["Expose the Culprit", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let cards = [ogre, giant].map(|id| give_disguise(&mut s, id));
        let mut expected = cards.map(|object| s.game().state[object].definition_id.0 as i32);
        cast_expose_cloak_mode(&mut s);
        let before = [0, 1].map(|seat| library(&s, seat));
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, cards[0]);
        let last = crate::support::play::selection_command(&s, cards[1]);
        s.assert_exact_restore(|s| {
            s.game_mut().execute_semantic_command(&last).unwrap();
            settle(s);
        });
        assert_eq!([0, 1].map(|seat| library(&s, seat)), before);

        let views = [0, 1].map(|seat| Observation::for_player(s.game(), PlayerId(seat)));
        let mut own: Vec<_> = views[0]
            .agent_permanents
            .iter()
            .filter(|p| p.face_down)
            .map(|p| p.registry_key)
            .collect();
        own.sort_unstable();
        expected.sort_unstable();
        assert_eq!(own, expected);
        let hidden: Vec<_> = views[1]
            .opponent_permanents
            .iter()
            .filter(|p| p.face_down)
            .collect();
        assert_eq!(hidden.len(), 2);
        assert!(hidden
            .iter()
            .all(|p| p.registry_key == -1 && p.characteristics.name.is_empty()));
        let fork = s.game().clone();
        assert_eq!(views[1], Observation::for_player(&fork, PlayerId(1)));
        views
    }

    assert_eq!(run(), run(), "same choices reproduce both players' views");
}

#[test]
fn officious_interrogation_copy_keeps_its_target_count() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::top_spell,
        play::{cast, cast_card},
    };
    let mut s = five_color_setup(&["Officious Interrogation", "Fork", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let spell = force_new_card_in_hand(&mut s, 0, "Officious Interrogation");
    s.set_player_mana_pool(0, "WUWURR");
    cast_card(&mut s, spell);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let original = top_spell(&s).object;
    cast(&mut s, "Fork");
    assert!(s.choose_target(Target::StackSpell(original)));
    s.pass_priority();
    s.pass_priority();
    let copy = top_spell(&s).object;
    assert_ne!(copy, original);
    assert_eq!(
        s.game().state[copy]
            .mana_cost
            .as_ref()
            .map(|c| c.mana_value),
        Some(2)
    );
    // The copy re-offers one slot per original target, never more.
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    settle(&mut s);
    // Both targets carry over: 1 Clue per creature across both players, twice.
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 2);
}

/// Officious Interrogation is an instant: it is cast during the opponent's turn.
#[test]
fn officious_interrogation_is_cast_at_instant_speed_on_the_opponents_turn() {
    use crate::support::{game::force_new_card_in_hand, play::cast_card};
    let mut s = five_color_setup(&["Officious Interrogation", "Gray Ogre"]);
    let spell = force_new_card_in_hand(&mut s, 0, "Officious Interrogation");
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.pass_priority();
    s.set_player_mana_pool(0, "WU");
    cast_card(&mut s, spell);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 0);
}

/// Cranial Insertion 4365#q4: Behind the Mask animates a Leyline Axe that
/// began the game on the battlefield, so it attacks on turn 1 as a plain 4/3
/// (CR 103.6, 302.6, 301.5c): Leyline Axe's equipped bonuses stay with its
/// equipped creature.
#[test]
fn behind_the_mask_animates_leyline_axe_to_attack_on_turn_one_as_a_plain_four_three() {
    use crate::support::play::attack_with;
    let mut s = five_color_setup(&["Behind the Mask", "Leyline Axe"]);
    let axe = s.force_permanent_on_battlefield(0, "Leyline Axe");
    s.set_player_mana_pool(0, "U");
    cast_owned(&mut s, "Behind the Mask");
    assert!(s.choose_target(Target::Permanent(axe)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(axe).pt(), (4, 3));
    {
        use crate::support::inspect::keywords;
        use managym::state::card::Keyword;
        let kws = keywords(&s, axe);
        assert!(!kws.has(Keyword::DoubleStrike) && !kws.has(Keyword::Trample));
    }
    // The opening-hand Axe has been under its controller's control since the
    // turn began, so it has no summoning sickness.
    crate::support::game::clear_summoning_sickness(&mut s, axe);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, axe);
}

/// Cast J. Jonah Jameson at `target` (suspecting it), then return Jonah to hand.
fn jonah_suspects(s: &mut Scenario, target: PermanentId) {
    use crate::support::play::{cast, pay_rest};
    s.set_player_mana_pool(0, "2R");
    cast(s, "J. Jonah Jameson");
    pay_rest(s);
    pass_until(s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(target)));
    settle(s);
    let jonah = s.battlefield_permanents_named(0, "J. Jonah Jameson")[0];
    let object = card_of(s, jonah);
    move_card(s, object, ZoneType::Hand);
}

fn eliminate_the_impossible(s: &mut Scenario) {
    use crate::support::{game::force_new_card_in_hand, play::cast_card};
    let eliminate = force_new_card_in_hand(s, 0, "Eliminate the Impossible");
    s.set_player_mana_pool(0, "1U");
    cast_card(s, eliminate);
    settle(s);
}

#[test]
fn unsuspecting_keeps_a_printed_menace() {
    use crate::support::inspect::keywords;
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&[
        "J. Jonah Jameson",
        "Glint-Sleeve Siphoner",
        "Eliminate the Impossible",
    ]);
    let siphoner = s.force_permanent_on_battlefield(1, "Glint-Sleeve Siphoner");
    jonah_suspects(&mut s, siphoner);
    assert!(suspected(&s, siphoner));
    eliminate_the_impossible(&mut s);
    assert!(!suspected(&s, siphoner));
    assert!(
        keywords(&s, siphoner).has(Keyword::Menace),
        "the printed menace is not the suspected one"
    );
}

#[test]
fn resuspecting_after_losing_all_abilities_restores_menace_by_timestamp() {
    use crate::support::{game::until_end_of_turn, inspect::keywords};
    use managym::state::{card::Keyword, effect::Modification};
    let mut s = five_color_setup(&["J. Jonah Jameson", "Gray Ogre", "Eliminate the Impossible"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    jonah_suspects(&mut s, ogre);
    until_end_of_turn(&mut s, ogre, Modification::LoseAllAbilities);
    // CR 613.7d: the later ability-loss outranks the earlier suspected grant.
    assert!(suspected(&s, ogre));
    assert!(!keywords(&s, ogre).has(Keyword::Menace));
    eliminate_the_impossible(&mut s);
    assert!(!suspected(&s, ogre));
    jonah_suspects(&mut s, ogre);
    // Re-suspecting creates fresh grants that postdate the ability loss.
    assert!(suspected(&s, ogre));
    assert!(keywords(&s, ogre).has(Keyword::Menace));
}

#[test]
fn a_suspected_creature_phased_back_in_keeps_menace_and_cant_block() {
    use crate::support::{cards::cant_block_sources, inspect::keywords};
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["J. Jonah Jameson", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    jonah_suspects(&mut s, ogre);
    s.game_mut().phase_out([ogre]);
    assert!(suspected(&s, ogre));
    assert_eq!(s.game().effects_on(ogre).count(), 2);
    // Phasing in happens in its controller's untap step (CR 502.1).
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
    assert!(suspected(&s, ogre));
    assert!(keywords(&s, ogre).has(Keyword::Menace));
    assert_eq!(cant_block_sources(&s, ogre).len(), 1);
}

#[test]
fn sudden_setback_counters_a_spell_and_rejects_a_land() {
    use crate::support::inspect::{now, stack_spell_card};
    let mut s = five_color_setup(&["Sudden Setback", "Hill Giant", "Forest"]);
    let land = s.force_permanent_on_battlefield(1, "Forest");
    s.set_player_mana_pool(0, "3R");
    let giant = cast_owned(&mut s, "Hill Giant");
    s.set_player_mana_pool(0, "2UU");
    cast_owned(&mut s, "Sudden Setback");
    assert!(
        !s.choose_target(Target::Permanent(land)),
        "a land is not a nonland permanent"
    );
    let spell = stack_spell_card(&s, "Hill Giant");
    assert!(s.choose_target(Target::StackSpell(now(&s, spell))));
    settle_choosing_top(&mut s);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Library));
}

#[test]
fn expose_the_culprit_cloaks_the_creature_without_its_counters() {
    use crate::support::inspect::counters_of;
    let mut s = five_color_setup(&["Expose the Culprit", "Gray Ogre"]);
    let ogre_id = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre = give_disguise(&mut s, ogre_id);
    set_counters(&mut s, ogre_id, CounterKind::PlusOnePlusOne, 2);
    cast_expose_cloak_mode(&mut s);
    select_for_cloak(&mut s, &[ogre]);
    // CR 400.7: the cloaked creature is a new object with no memory of the old one.
    let [cloaked]: [_; 1] = face_down_permanents(&s)
        .try_into()
        .expect("one cloaked creature");
    assert_eq!(counters_of(&s, cloaked, CounterKind::PlusOnePlusOne), 0);
}

#[test]
fn expose_the_culprit_does_not_offer_a_disguise_creature_that_lost_its_abilities() {
    let mut s = five_color_setup(&["Expose the Culprit", "Gray Ogre"]);
    let ogre_id = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre = give_disguise(&mut s, ogre_id);
    until_end_of_turn(&mut s, ogre_id, Modification::LoseAllAbilities);
    cast_expose_cloak_mode(&mut s);
    settle(&mut s);
    // Without disguise it is not a creature "with disguise", so nothing happens.
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert!(!s.game().state[ogre].is_face_down());
}

#[test]
fn expose_the_culprit_dual_mode_turns_face_up_then_cloaks_a_disguise_creature() {
    use crate::support::play::choose_mode;
    let mut s = five_color_setup(&["Expose the Culprit", "Gray Ogre"]);
    let top = crate::support::game::pin_top(&mut s, &["Gray Ogre"])[0];
    let manifested = s.game_mut().manifest(top, PlayerId(1));
    let mine_id = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let mine = give_disguise(&mut s, mine_id);
    s.game_mut().scenario_refresh_priority().unwrap();
    s.set_player_mana_pool(0, "1R");
    cast_owned(&mut s, "Expose the Culprit");
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 1);
    let manifest_id = permanent_of(&s, manifested).unwrap();
    assert!(s.choose_target(Target::Permanent(manifest_id)));
    select_for_cloak(&mut s, &[mine]);
    // Mode one resolves first: the opposing manifest is face up again (CR 701.40).
    assert!(!s.game().state[manifested].is_face_down());
    // Mode two then cloaks my disguise creature as a new face-down object.
    let cloaked = face_down_permanents(&s);
    assert_eq!(cloaked.len(), 1);
    assert!(cloaked
        .iter()
        .all(|&id| controller_of(&s, id) == PlayerId(0)));
}

#[test]
fn expose_the_culprit_cannot_cloak_a_token_that_has_disguise() {
    let mut s = five_color_setup(&["Expose the Culprit", "Gray Ogre"]);
    let token = s
        .game_mut()
        .create_token("token.ally", PlayerId(0))
        .expect("the token enters");
    let object = give_disguise(&mut s, token);
    cast_expose_cloak_mode(&mut s);
    select_for_cloak(&mut s, &[object]);
    // CR 111.8: a token that leaves the battlefield ceases to exist, so there
    // is nothing to return face down.
    assert!(face_down_permanents(&s).is_empty());
    assert!(s.game().state.permanents[token].is_none());
}

#[test]
fn reasonable_doubt_lets_the_spell_resolve_when_its_controller_pays_two() {
    use crate::support::inspect::{now, stack_spell_card};
    let mut s = five_color_setup(&["Reasonable Doubt", "Hill Giant", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "3R");
    let giant = cast_owned(&mut s, "Hill Giant");
    s.set_player_mana_pool(0, "3U");
    cast_owned(&mut s, "Reasonable Doubt");
    let spell = stack_spell_card(&s, "Hill Giant");
    assert!(s.choose_target(Target::StackSpell(now(&s, spell))));
    assert!(s.choose_target(Target::Permanent(ogre)));
    pass_until(&mut s, ActionSpaceKind::PayOrNot);
    crate::support::play::pay_or_decline(&mut s, true);
    settle(&mut s);
    // The two mana left over pay the tax, so the Giant is not countered.
    assert_ne!(zone_of(&s, giant), Some(ZoneType::Graveyard));
    assert!(suspected(&s, ogre), "the suspect clause happens either way");
}

#[test]
fn outrageous_robbery_with_x_zero_exiles_nothing() {
    use crate::support::{
        game::{force_new_card_in_hand, pin_library_top},
        play::cast_card,
    };
    let mut s = five_color_setup(&["Outrageous Robbery", "Hill Giant", "Forest"]);
    let top = pin_library_top(&mut s, 1, &["Hill Giant", "Forest"]);
    let robbery = force_new_card_in_hand(&mut s, 0, "Outrageous Robbery");
    s.set_player_mana_pool(0, "BB");
    cast_card(&mut s, robbery);
    crate::support::play::choose_mode(&mut s, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Library));
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Library));
}

#[test]
fn reenact_the_crime_can_target_a_nonland_permanent_card() {
    use crate::support::game::force_new_card_in_hand;
    let mut s = five_color_setup(&["Reenact the Crime", "Hill Giant"]);
    let giant = crate::support::game::force_new_card_in_hand(&mut s, 1, "Hill Giant");
    move_card(&mut s, giant, ZoneType::Graveyard);
    let reenact = force_new_card_in_hand(&mut s, 0, "Reenact the Crime");
    s.set_player_mana_pool(0, "1UUU");
    crate::support::play::cast_card(&mut s, reenact);
    assert!(
        s.choose_target(Target::GraveyardCard(crate::support::inspect::now(
            &s, giant
        )))
    );
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let copy = match s.action_space().actions.as_slice() {
        [Action::SelectCard { object, .. }, Action::Decline { .. }] => *object,
        other => panic!("expected a free cast offer, got {other:?}"),
    };
    select_card(&mut s, copy);
    settle(&mut s);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Exile));
    let giants = s.battlefield_permanents_named(0, "Hill Giant");
    assert_eq!(
        giants.len(),
        1,
        "the free copy resolved under the caster's control"
    );
    let giant_copy = s.game().state.permanents[giants[0]]
        .as_ref()
        .unwrap()
        .object;
    assert!(
        !s.game().state[giant_copy].is_card(),
        "CR 111.12: a copy of a permanent spell enters as a token, not a card"
    );
}

#[test]
fn expose_the_culprit_cloaks_a_stolen_disguise_creature_under_the_cloakers_control() {
    let mut s = five_color_setup(&["Expose the Culprit", "Caught Red-Handed", "Gray Ogre"]);
    let id = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let object = give_disguise(&mut s, id);
    s.set_player_mana_pool(0, "4R");
    cast_owned(&mut s, "Caught Red-Handed");
    assert!(s.choose_target(Target::Permanent(id)));
    settle(&mut s);
    assert_eq!(controller_of(&s, id), PlayerId(0));
    cast_expose_cloak_mode(&mut s);
    select_for_cloak(&mut s, &[object]);
    // CR 110.2a: the cloaked card enters under the control of the player who
    // puts it onto the battlefield, not its owner.
    let cloaked = face_down_permanents(&s);
    assert_eq!(cloaked.len(), 1);
    assert!(cloaked
        .iter()
        .all(|&id| controller_of(&s, id) == PlayerId(0)));
}

#[test]
fn sudden_setback_on_a_stolen_permanent_is_chosen_by_its_owner() {
    let mut s = five_color_setup(&["Sudden Setback", "Caught Red-Handed", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.set_player_mana_pool(0, "4R");
    cast_owned(&mut s, "Caught Red-Handed");
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(controller_of(&s, giant), PlayerId(0));
    s.set_player_mana_pool(0, "2UU");
    cast_owned(&mut s, "Sudden Setback");
    assert!(s.choose_target(Target::Permanent(giant)));
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert!(matches!(
        s.action_space().actions[0],
        Action::ChooseMode {
            player: PlayerId(1),
            ..
        }
    ));
}

#[test]
fn reenact_the_crime_token_in_a_graveyard_is_not_a_card() {
    let mut s = five_color_setup(&["Reenact the Crime"]);
    let token = s
        .game_mut()
        .create_token("token.ally", PlayerId(0))
        .expect("the token enters");
    let object = s.game().state.permanents[token].as_ref().unwrap().object;
    // CR 111.12: a token is not a card, so Reenact the Crime cannot name it.
    assert!(!s.game().state[object].is_card());
}

mod karlov_creatures_combat_suspect_clues {
    use super::board;
    use crate::support::{
        game::{clear_summoning_sickness, move_card, Scenario},
        inspect::{card_of, keywords, permanent, zone_of},
        play::{attack_with_group, enter_and_settle, enter_until_target, settle},
    };
    use managym::flow::turn::StepKind;
    use managym::state::{
        card::Keyword,
        game_object::{PermanentId, Target},
        permanent::Designation,
        zone::ZoneType,
    };

    fn clues(s: &Scenario) -> usize {
        s.battlefield_permanents_named(0, "Clue Token").len()
    }

    fn suspect(s: &mut Scenario, id: PermanentId) {
        s.game_mut().state.permanents[id]
            .as_mut()
            .unwrap()
            .set_designation(Designation::Suspected, true);
    }

    /// Ruling 5b63788aec49: the life gain belongs to the ability that targets, so
    /// an illegal target at resolution means no life; a legal one gives both.
    #[test]
    fn absolving_lammasu_gains_life_only_if_its_chosen_target_is_still_legal() {
        use crate::support::play::{bolt, pass_until};
        use managym::agent::action::ActionSpaceKind;
        for legal in [true, false] {
            let mut s = board(&["Absolving Lammasu", "Hill Giant", "Lightning Bolt"]);
            enter_and_settle(&mut s, "Absolving Lammasu");
            let lammasu = s.battlefield_permanents_named(0, "Absolving Lammasu")[0];
            let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
            bolt(&mut s, lammasu);
            pass_until(&mut s, ActionSpaceKind::ChooseTarget);
            assert!(s.choose_target(Target::Permanent(giant)));
            if !legal {
                let card = card_of(&s, giant);
                crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
            }
            settle(&mut s);
            s.assert_life(0, if legal { 23 } else { 20 });
        }
    }

    /// Ruling 5b63788aec49: choosing no target still gains the life.
    #[test]
    fn absolving_lammasu_gains_life_with_no_target_chosen() {
        use crate::support::play::{bolt, choose, pass_until};
        use managym::agent::action::{Action, ActionSpaceKind};
        let mut s = board(&["Absolving Lammasu", "Hill Giant", "Lightning Bolt"]);
        enter_and_settle(&mut s, "Absolving Lammasu");
        let lammasu = s.battlefield_permanents_named(0, "Absolving Lammasu")[0];
        s.force_permanent_on_battlefield(1, "Hill Giant");
        bolt(&mut s, lammasu);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        s.assert_life(0, 23);
    }

    /// Ruling e5ee4ba32a3d: damage past toughness still counts for the trigger.
    #[test]
    fn barbed_servitor_drains_the_full_damage_dealt_to_it() {
        use crate::support::play::{bolt, settle_targeting_opponent};
        let mut s = board(&["Barbed Servitor", "Lightning Bolt"]);
        enter_and_settle(&mut s, "Barbed Servitor");
        let id = s.battlefield_permanents_named(0, "Barbed Servitor")[0];
        bolt(&mut s, id);
        settle_targeting_opponent(&mut s);
        s.assert_life(1, 17);
    }

    /// Ruling e27fafbe5cbc: losing the game at the same moment as the damage
    /// means the trigger never goes on the stack.
    #[test]
    fn barbed_servitor_does_not_trigger_if_you_lose_at_the_same_time() {
        let mut s = board(&["Barbed Servitor", "Hill Giant"]);
        let servitor = s.force_permanent_on_battlefield(0, "Barbed Servitor");
        let first = s.force_permanent_on_battlefield(1, "Hill Giant");
        let second = s.force_permanent_on_battlefield(1, "Hill Giant");
        clear_summoning_sickness(&mut s, first);
        clear_summoning_sickness(&mut s, second);
        s.game_mut().state.players[0].life = 3;
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[first, second]);
        s.advance_until(
            |s| s.action_space().kind == managym::agent::action::ActionSpaceKind::DeclareBlocker,
            "blockers".into(),
        );
        let _ = servitor;
        crate::support::play::choose(&mut s, |a| {
            matches!(
                a,
                managym::agent::action::Action::DeclareBlocker {
                    attacker: Some(_),
                    ..
                }
            )
        });
        s.advance_to_step(StepKind::CombatDamage);
        settle(&mut s);
        s.assert_game_over();
        s.assert_life(1, 20);
    }

    #[test]
    fn alquist_proft_investigates_when_it_enters() {
        let mut s = board(&["Alquist Proft, Master Sleuth"]);
        enter_and_settle(&mut s, "Alquist Proft, Master Sleuth");
        assert_eq!(clues(&s), 1);
    }

    #[test]
    fn ezrim_investigates_twice_when_it_enters() {
        let mut s = board(&["Ezrim, Agency Chief"]);
        enter_and_settle(&mut s, "Ezrim, Agency Chief");
        assert_eq!(clues(&s), 2);
    }

    #[test]
    fn ezrim_sacrifices_an_artifact_to_gain_the_chosen_keyword() {
        use crate::support::inspect::keywords;
        use managym::state::card::Keyword;
        let mut s = board(&["Ezrim, Agency Chief"]);
        let ezrim = s.force_permanent_on_battlefield(0, "Ezrim, Agency Chief");
        let token = clue(&mut s);
        s.set_player_mana_pool(0, "1");
        assert!(!keywords(&s, ezrim).has(Keyword::Lifelink));
        crate::support::play::activate(&mut s, ezrim, 0);
        let clue_object = s.game().state.permanents[token].as_ref().unwrap().object;
        crate::support::play::select_card(&mut s, clue_object);
        crate::support::play::pass_until(&mut s, managym::agent::action::ActionSpaceKind::Modal);
        crate::support::play::choose_mode(&mut s, 1); // lifelink
        settle(&mut s);
        assert!(
            s.game().state.permanents[token].is_none(),
            "the Clue was sacrificed"
        );
        assert!(keywords(&s, ezrim).has(Keyword::Lifelink));
        assert!(!keywords(&s, ezrim).has(Keyword::Hexproof));
    }

    #[test]
    fn alquist_proft_draws_and_gains_life_equal_to_x() {
        let mut s = board(&["Alquist Proft, Master Sleuth"]);
        let alquist = s.force_permanent_on_battlefield(0, "Alquist Proft, Master Sleuth");
        clear_summoning_sickness(&mut s, alquist);
        clue(&mut s);
        s.set_player_mana_pool(0, "2WUU");
        let hand = s.zone_size(0, ZoneType::Hand);
        crate::support::play::activate(&mut s, alquist, 0);
        if s.action_space().kind == managym::agent::action::ActionSpaceKind::Modal {
            crate::support::play::choose_mode(&mut s, 2);
        }
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
        s.assert_life(0, 22);
        assert_eq!(clues(&s), 0);
    }

    #[test]
    fn cold_case_cracker_investigates_when_it_dies() {
        let mut s = board(&["Cold Case Cracker", "Lightning Bolt"]);
        enter_and_settle(&mut s, "Cold Case Cracker");
        let cracker = s.battlefield_permanents_named(0, "Cold Case Cracker")[0];
        assert_eq!(clues(&s), 0);
        crate::support::play::bolt(&mut s, cracker);
        settle(&mut s);
        assert_eq!(clues(&s), 1);
    }

    #[test]
    fn barbed_servitor_suspects_itself_and_is_indestructible() {
        let mut s = board(&["Barbed Servitor"]);
        enter_and_settle(&mut s, "Barbed Servitor");
        let id = s.battlefield_permanents_named(0, "Barbed Servitor")[0];
        assert!(permanent(&s, id).has_designation(Designation::Suspected));
        assert!(keywords(&s, id).has(Keyword::Menace));
        assert!(keywords(&s, id).has(Keyword::Indestructible));
    }

    #[test]
    fn absolving_lammasu_unsuspects_every_suspected_creature_when_it_enters() {
        let mut s = board(&["Absolving Lammasu", "Hill Giant"]);
        let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
        let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
        suspect(&mut s, mine);
        suspect(&mut s, theirs);
        enter_and_settle(&mut s, "Absolving Lammasu");
        assert!(!permanent(&s, mine).has_designation(Designation::Suspected));
        assert!(!permanent(&s, theirs).has_designation(Designation::Suspected));
    }

    #[test]
    fn agrus_kos_suspects_an_unsuspected_creature_then_exiles_it() {
        let mut s = board(&["Agrus Kos, Spirit of Justice", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        enter_until_target(&mut s, "Agrus Kos, Spirit of Justice");
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert!(permanent(&s, giant).has_designation(Designation::Suspected));
        let giant_card = card_of(&s, giant);
        let agrus = s.battlefield_permanents_named(0, "Agrus Kos, Spirit of Justice")[0];
        clear_summoning_sickness(&mut s, agrus);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[agrus]);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Exile));
    }

    #[test]
    fn aurelia_draws_when_a_player_attacks_with_three_creatures() {
        let mut s = board(&["Aurelia, the Law Above", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Aurelia, the Law Above");
        let giants: Vec<_> = (0..3)
            .map(|_| s.force_permanent_on_battlefield(0, "Hill Giant"))
            .collect();
        for &g in &giants {
            clear_summoning_sickness(&mut s, g);
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        let before = s.zone_size(0, ZoneType::Hand);
        attack_with_group(&mut s, &giants);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
    }

    #[test]
    fn aurelia_draws_when_an_opponent_attacks_with_three_creatures() {
        let mut s = board(&["Aurelia, the Law Above", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Aurelia, the Law Above");
        let giants: Vec<_> = (0..3)
            .map(|_| s.force_permanent_on_battlefield(1, "Hill Giant"))
            .collect();
        for &g in &giants {
            clear_summoning_sickness(&mut s, g);
        }
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        let before = s.zone_size(0, ZoneType::Hand);
        attack_with_group(&mut s, &giants);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
    }

    /// Five or more attackers also trigger the second ability: three damage to
    /// each opponent and three life for Aurelia's controller.
    #[test]
    fn aurelia_drains_when_a_player_attacks_with_five_creatures() {
        let mut s = board(&["Aurelia, the Law Above", "Hill Giant"]);
        let aurelia = s.force_permanent_on_battlefield(0, "Aurelia, the Law Above");
        let mut giants: Vec<_> = (0..4)
            .map(|_| s.force_permanent_on_battlefield(0, "Hill Giant"))
            .collect();
        giants.push(aurelia);
        for &g in &giants {
            clear_summoning_sickness(&mut s, g);
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        let before = s.zone_size(0, ZoneType::Hand);
        attack_with_group(&mut s, &giants);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
        s.assert_life(1, 17);
        s.assert_life(0, 23);
    }

    fn clue(s: &mut Scenario) -> PermanentId {
        s.game_mut()
            .create_token("token.clue", managym::state::game_object::PlayerId(0))
            .expect("the Clue enters")
    }

    #[test]
    fn crime_novelist_grows_and_adds_red_when_you_sacrifice_an_artifact() {
        let mut s = board(&["Crime Novelist"]);
        let novelist = s.force_permanent_on_battlefield(0, "Crime Novelist");
        let token = clue(&mut s);
        s.set_player_mana_pool(0, "2");
        crate::support::play::activate(&mut s, token, 0);
        settle(&mut s);
        assert_eq!(crate::support::inspect::counters(&s, novelist), 1);
        assert!(s.game().state.players[0].mana_pool.total() >= 1);
    }

    #[test]
    fn curious_cadaver_returns_to_hand_when_you_sacrifice_a_clue() {
        let mut s = board(&["Curious Cadaver"]);
        let id = crate::support::inspect::library_card(&s, 0, "Curious Cadaver");
        let id = move_card(&mut s, id, ZoneType::Graveyard);
        let token = clue(&mut s);
        s.set_player_mana_pool(0, "2");
        crate::support::play::activate(&mut s, token, 0);
        settle(&mut s);
        assert_eq!(zone_of(&s, id), Some(ZoneType::Hand));
    }

    #[test]
    fn benthic_criminologists_may_sacrifice_an_artifact_to_draw() {
        let mut s = board(&["Benthic Criminologists"]);
        let token = clue(&mut s);
        let before = s.zone_size(0, ZoneType::Hand);
        let id = crate::support::inspect::library_card(&s, 0, "Benthic Criminologists");
        move_card(&mut s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::LookAndSelect,
        );
        let object = card_of(&s, token);
        crate::support::play::select_card(&mut s, object);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
        assert_eq!(clues(&s), 0);
    }

    #[test]
    fn cornered_crook_sacrifices_an_artifact_then_deals_three_damage() {
        let mut s = board(&["Cornered Crook", "Hill Giant"]);
        clue(&mut s);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let giant_card = card_of(&s, giant);
        let id = crate::support::inspect::library_card(&s, 0, "Cornered Crook");
        move_card(&mut s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::LookAndSelect,
        );
        crate::support::play::choose(&mut s, |a| {
            matches!(a, managym::agent::action::Action::SelectCard { .. })
        });
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::ChooseTarget,
        );
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(clues(&s), 0);
        assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Graveyard));
    }

    #[test]
    fn clandestine_meddler_suspects_another_creature_you_control() {
        let mut s = board(&["Clandestine Meddler", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        enter_until_target(&mut s, "Clandestine Meddler");
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert!(permanent(&s, giant).has_designation(Designation::Suspected));
    }

    #[test]
    fn clandestine_meddler_surveils_when_a_suspected_creature_attacks() {
        let mut s = board(&["Clandestine Meddler", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Clandestine Meddler");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        clear_summoning_sickness(&mut s, giant);
        suspect(&mut s, giant);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[giant]);
        crate::assert_surveil_one(&mut s);
    }

    #[test]
    fn clandestine_meddler_ignores_an_unsuspected_attacker() {
        let mut s = board(&["Clandestine Meddler", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Clandestine Meddler");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        clear_summoning_sickness(&mut s, giant);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[giant]);
        settle(&mut s);
        assert_ne!(
            s.action_space().kind,
            managym::agent::action::ActionSpaceKind::LookAndSelect
        );
    }

    #[test]
    fn agency_outfitter_puts_magnifying_glass_and_thinking_cap_onto_the_battlefield() {
        let mut s = board(&["Agency Outfitter", "Magnifying Glass", "Thinking Cap"]);
        let id = crate::support::inspect::library_card(&s, 0, "Agency Outfitter");
        move_card(&mut s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::pass_until(&mut s, managym::agent::action::ActionSpaceKind::Modal);
        crate::support::play::choose_mode(&mut s, 0); // you may
        crate::support::play::choose_mode(&mut s, 1); // graveyard, hand and library
        for name in ["Magnifying Glass", "Thinking Cap"] {
            let card = crate::support::inspect::library_card(&s, 0, name);
            if s.action_space().kind == managym::agent::action::ActionSpaceKind::LookAndSelect {
                crate::support::play::select_card(&mut s, card);
            }
        }
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Magnifying Glass").len(),
            1
        );
        assert_eq!(s.battlefield_permanents_named(0, "Thinking Cap").len(), 1);
    }

    #[test]
    fn agency_outfitter_finds_the_pair_in_graveyard_and_hand_without_the_library() {
        let mut s = board(&["Agency Outfitter", "Magnifying Glass", "Thinking Cap"]);
        let glass = crate::support::inspect::library_card(&s, 0, "Magnifying Glass");
        let cap = crate::support::inspect::library_card(&s, 0, "Thinking Cap");
        move_card(&mut s, glass, ZoneType::Hand);
        move_card(&mut s, cap, ZoneType::Graveyard);
        let id = crate::support::inspect::library_card(&s, 0, "Agency Outfitter");
        move_card(&mut s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::pass_until(&mut s, managym::agent::action::ActionSpaceKind::Modal);
        crate::support::play::choose_mode(&mut s, 0); // you may
        crate::support::play::choose_mode(&mut s, 0); // graveyard and hand only
        for card in [glass, cap] {
            if s.action_space().kind == managym::agent::action::ActionSpaceKind::LookAndSelect {
                crate::support::play::select_card(&mut s, card);
            }
        }
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Magnifying Glass").len(),
            1
        );
        assert_eq!(s.battlefield_permanents_named(0, "Thinking Cap").len(), 1);
    }

    #[test]
    fn anzrag_untaps_your_creatures_and_adds_a_combat_phase_when_blocked() {
        let mut s = board(&["Anzrag, the Quake-Mole", "Hill Giant"]);
        let anzrag = s.force_permanent_on_battlefield(0, "Anzrag, the Quake-Mole");
        s.force_permanent_on_battlefield(1, "Hill Giant");
        clear_summoning_sickness(&mut s, anzrag);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[anzrag]);
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::DeclareBlocker,
        );
        s.declare_block();
        settle(&mut s);
        assert_eq!(s.game().state.turn.additional_combats().count(), 1);
        assert!(!permanent(&s, anzrag).tapped);
    }
}

/// Disguise creatures of Murders at Karlov Manor composed from existing parts.
mod karlov_creatures_disguise_compositions {
    use super::{board, pt};
    use crate::support::{
        game::{clear_summoning_sickness, move_to_hand, Scenario},
        inspect::{counters_of, keywords, permanent, tapped},
        play::{
            attack_with_group, cast_profile, choose, enter_and_settle, enter_until_target, settle,
            settle_targeting_opponent, spend_colorless,
        },
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{
            card::{Keyword, SpellProfile},
            game_object::{PermanentId, PlayerId, Target},
            permanent::CounterKind,
            zone::ZoneType,
        },
    };

    /// Casts `name` face down for {3} (CR 702.168a) and returns its permanent.
    pub(super) fn face_down(s: &mut Scenario, name: &str) -> PermanentId {
        let card = move_to_hand(s, name);
        s.set_player_mana_pool(0, "3");
        cast_profile(s, card, SpellProfile::FaceDown);
        spend_colorless(s);
        settle(s);
        let id = s
            .battlefield_permanents_named(0, "")
            .pop()
            .expect("face-down permanent");
        assert_eq!(pt(s, id), (2, 2));
        id
    }

    /// Turns it up for `cost` (CR 702.168b): a special action, then the trigger.
    pub(super) fn unmask(s: &mut Scenario, cost: &str) {
        s.set_player_mana_pool(0, cost);
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(s, |a| matches!(a, Action::TurnFaceUp { .. }));
    }

    #[test]
    fn alley_assailant_enters_tapped_and_drains_three_when_turned_up() {
        let mut s = board(&["Alley Assailant"]);
        enter_and_settle(&mut s, "Alley Assailant");
        let id = s.battlefield_permanents_named(0, "Alley Assailant")[0];
        assert!(tapped(&s, id), "enters tapped");
        let mut s = board(&["Alley Assailant"]);
        face_down(&mut s, "Alley Assailant");
        unmask(&mut s, "4BB");
        settle_targeting_opponent(&mut s);
        s.assert_life(1, 17);
        s.assert_life(0, 23);
    }

    /// CR 608.2b: the trigger is on the stack targeting the opponent; Crystal
    /// Barricade then gives the player hexproof, the target is illegal, and the
    /// trigger fizzles with no drain and no life gain.
    #[test]
    fn alley_assailant_trigger_fizzles_when_the_opponent_gains_hexproof() {
        let mut s = board(&["Alley Assailant", "Crystal Barricade"]);
        face_down(&mut s, "Alley Assailant");
        unmask(&mut s, "4BB");
        while s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
            crate::support::play::target_opponent(&mut s);
        }
        assert!(!s.game().state.stack_objects.is_empty());
        s.force_permanent_on_battlefield(1, "Crystal Barricade");
        settle(&mut s);
        s.assert_life(1, 20);
        s.assert_life(0, 20);
    }

    #[test]
    fn basilica_stalker_flies_and_gains_life_when_it_connects() {
        let mut s = board(&["Basilica Stalker"]);
        enter_and_settle(&mut s, "Basilica Stalker");
        let id = s.battlefield_permanents_named(0, "Basilica Stalker")[0];
        assert!(keywords(&s, id).has(Keyword::Flying));
        clear_summoning_sickness(&mut s, id);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[id]);
        s.advance_to_step(StepKind::CombatDamage);
        settle(&mut s);
        s.assert_life(1, 17);
        s.assert_life(0, 21);
    }

    #[test]
    fn bolrac_clan_basher_has_double_strike_and_trample() {
        let mut s = board(&["Bolrac-Clan Basher"]);
        enter_and_settle(&mut s, "Bolrac-Clan Basher");
        let id = s.battlefield_permanents_named(0, "Bolrac-Clan Basher")[0];
        assert!(keywords(&s, id).has(Keyword::DoubleStrike));
        assert!(keywords(&s, id).has(Keyword::Trample));
    }

    #[test]
    fn defenestrated_phantom_flies() {
        let mut s = board(&["Defenestrated Phantom"]);
        enter_and_settle(&mut s, "Defenestrated Phantom");
        let id = s.battlefield_permanents_named(0, "Defenestrated Phantom")[0];
        assert!(keywords(&s, id).has(Keyword::Flying));
        assert_eq!(pt(&s, id), (4, 3));
    }

    #[test]
    fn dog_walker_makes_two_tapped_dogs_when_turned_up() {
        let mut s = board(&["Dog Walker"]);
        face_down(&mut s, "Dog Walker");
        unmask(&mut s, "RW");
        settle(&mut s);
        let dogs = s.battlefield_permanents_named(0, "Dog Token");
        assert_eq!(dogs.len(), 2);
        assert!(dogs.iter().all(|&d| tapped(&s, d)));
    }

    #[test]
    fn essence_of_antiquity_untaps_and_shields_your_creatures_when_turned_up() {
        let mut s = board(&["Essence of Antiquity", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.game_mut().state.permanents[giant]
            .as_mut()
            .unwrap()
            .tapped = true;
        face_down(&mut s, "Essence of Antiquity");
        unmask(&mut s, "2W");
        settle(&mut s);
        assert!(!tapped(&s, giant));
        assert!(keywords(&s, giant).has(Keyword::Hexproof));
        let essence = s.battlefield_permanents_named(0, "Essence of Antiquity")[0];
        assert!(keywords(&s, essence).has(Keyword::Hexproof));
        assert_eq!(pt(&s, essence), (1, 10));
    }

    #[test]
    fn exit_specialist_bounces_another_creature_when_turned_up() {
        let mut s = board(&["Exit Specialist", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let card = crate::support::inspect::card_of(&s, giant);
        face_down(&mut s, "Exit Specialist");
        unmask(&mut s, "1U");
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(
            crate::support::inspect::zone_of(&s, card),
            Some(ZoneType::Hand)
        );
    }

    /// Attacks with a fresh Gray Ogre and returns whether `blocker` may decline to block
    /// plus the blockers offered.
    fn blockers_offered(s: &mut Scenario, attacker: PermanentId) -> (bool, Vec<PermanentId>) {
        use managym::agent::action::ActionSpaceKind;
        clear_summoning_sickness(s, attacker);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(s, &[attacker]);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::DeclareBlocker,
            "blockers".into(),
        );
        let actions = &s.action_space().actions;
        let decline = actions
            .iter()
            .any(|a| matches!(a, Action::DeclareBlocker { attacker: None, .. }));
        let blockers = actions
            .iter()
            .filter_map(|a| match a {
                Action::DeclareBlocker {
                    blocker,
                    attacker: Some(_),
                    ..
                } => Some(*blocker),
                _ => None,
            })
            .collect();
        (decline, blockers)
    }

    #[test]
    fn exit_specialist_cannot_be_blocked_by_power_three_or_more() {
        let mut s = board(&["Exit Specialist", "Hill Giant", "Gray Ogre"]);
        let spec = s.force_permanent_on_battlefield(0, "Exit Specialist");
        let big = s.force_permanent_on_battlefield(1, "Hill Giant");
        let small = s.force_permanent_on_battlefield(1, "Gray Ogre");
        assert_eq!(pt(&s, big).0, 3);
        let (_, blockers) = blockers_offered(&mut s, spec);
        assert!(blockers.contains(&small));
        assert!(!blockers.contains(&big));
    }

    #[test]
    fn culvert_ambusher_forces_a_block_when_it_enters() {
        let mut s = board(&["Culvert Ambusher", "Hill Giant", "Gray Ogre"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        enter_until_target(&mut s, "Culvert Ambusher");
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        let (decline, blockers) = blockers_offered(&mut s, ogre);
        assert!(!decline, "the targeted creature must block if able");
        assert_eq!(blockers, [giant]);
    }

    #[test]
    fn culvert_ambusher_forces_a_block_when_turned_up() {
        let mut s = board(&["Culvert Ambusher", "Hill Giant", "Gray Ogre"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        face_down(&mut s, "Culvert Ambusher");
        unmask(&mut s, "4G");
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        let (decline, _) = blockers_offered(&mut s, ogre);
        assert!(!decline);
    }

    #[test]
    fn crimestopper_sprite_taps_its_target_when_it_enters() {
        let mut s = board(&["Crimestopper Sprite", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        enter_until_target(&mut s, "Crimestopper Sprite");
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert!(tapped(&s, giant));
        assert_eq!(
            counters_of(&s, giant, CounterKind::Stun),
            0,
            "no evidence collected"
        );
    }

    /// CR 603.3d: the trigger's target is mandatory, so a lone Sprite taps itself.
    #[test]
    fn crimestopper_sprite_alone_must_tap_itself() {
        let mut s = board(&["Crimestopper Sprite"]);
        enter_and_settle(&mut s, "Crimestopper Sprite");
        let id = s.battlefield_permanents_named(0, "Crimestopper Sprite")[0];
        assert!(tapped(&s, id));
    }

    /// Ruling 44c138f2a402: a tapped target does not block, and nothing forces it to.
    #[test]
    fn culvert_ambusher_does_not_force_a_tapped_creature_to_block() {
        let mut s = board(&["Culvert Ambusher", "Hill Giant", "Gray Ogre"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        enter_until_target(&mut s, "Culvert Ambusher");
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        crate::support::play::tap(&mut s, giant);
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[ogre]);
        s.advance_to_step(StepKind::CombatDamage);
        settle(&mut s);
        s.assert_life(1, 18);
    }

    /// Ruling 188cb7cf3eaa: turning a blocked Exit Specialist face up does not unblock it.
    #[test]
    fn exit_specialist_stays_blocked_when_turned_up_after_blockers() {
        let mut s = board(&["Exit Specialist", "Hill Giant"]);
        s.force_permanent_on_battlefield(1, "Hill Giant");
        let spec = face_down(&mut s, "Exit Specialist");
        let (_, blockers) = blockers_offered(&mut s, spec);
        assert_eq!(blockers.len(), 1, "a 3-power creature may block a 2/2");
        choose(&mut s, |a| {
            matches!(
                a,
                Action::DeclareBlocker {
                    attacker: Some(_),
                    ..
                }
            )
        });
        unmask(&mut s, "1U");
        assert!(s.choose_target(Target::Permanent(blockers[0])));
        settle(&mut s);
        s.advance_to_step(StepKind::CombatDamage);
        settle(&mut s);
        s.assert_life(1, 20);
    }

    /// Fixture: Anzrag attacks and the opponent's blockers each block per `plan`
    /// (one entry per combat); returns the extra combats that followed.
    fn anzrag_combats(s: &mut Scenario, anzrag: PermanentId, plan: &[usize]) -> usize {
        use managym::agent::action::ActionSpaceKind;
        fn block(s: &mut Scenario, count: usize) {
            let mut made = 0;
            while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
                let pick = s.action_space().actions.iter().position(|a| match a {
                    Action::DeclareBlocker { attacker, .. } => attacker.is_some() == (made < count),
                    _ => false,
                });
                made += 1;
                s.step_action(pick.expect("blocker action"));
            }
        }
        blockers_offered(s, anzrag);
        block(s, plan[0]);
        let mut extra = 0;
        loop {
            s.advance_until(
                |s| {
                    s.action_space().kind == ActionSpaceKind::DeclareAttacker
                        || s.current_step() == StepKind::PostcombatMain
                },
                "next combat".into(),
            );
            if s.current_step() == StepKind::PostcombatMain {
                return extra;
            }
            extra += 1;
            match plan.get(extra) {
                Some(&count) => {
                    attack_with_group(s, &[anzrag]);
                    s.advance_until(
                        |s| s.action_space().kind == ActionSpaceKind::DeclareBlocker,
                        "blockers".into(),
                    );
                    block(s, count);
                }
                None => s.decline_attack(),
            }
        }
    }

    fn anzrag_board(blockers: usize) -> (Scenario, PermanentId) {
        let mut s = board(&["Anzrag, the Quake-Mole", "Wall of Omens"]);
        let anzrag = s.force_permanent_on_battlefield(0, "Anzrag, the Quake-Mole");
        for _ in 0..blockers {
            s.force_permanent_on_battlefield(1, "Wall of Omens");
        }
        (s, anzrag)
    }

    /// Ruling 1e4e439adaa8: each block is a new trigger and a new combat phase.
    #[test]
    fn anzrag_adds_a_combat_each_time_it_becomes_blocked() {
        let (mut s, anzrag) = anzrag_board(2);
        assert_eq!(anzrag_combats(&mut s, anzrag, &[1, 1]), 2);
    }

    /// Ruling 4b96b593676b: several blockers are one block, so one trigger.
    #[test]
    fn anzrag_triggers_once_when_several_creatures_block_it() {
        let (mut s, anzrag) = anzrag_board(2);
        assert_eq!(anzrag_combats(&mut s, anzrag, &[2]), 1);
    }

    /// Ruling 4a995ec45e38: only one creature must block; others may decline.
    #[test]
    fn anzrag_made_to_be_blocked_needs_only_one_blocker() {
        use crate::support::play::activate;
        let (mut s, anzrag) = anzrag_board(2);
        s.set_player_mana_pool(0, "3RRGG");
        activate(&mut s, anzrag, 0);
        settle(&mut s);
        let (decline, blockers) = blockers_offered(&mut s, anzrag);
        assert!(!decline, "someone must block");
        assert_eq!(blockers.len(), 1);
        choose(&mut s, |a| {
            matches!(
                a,
                Action::DeclareBlocker {
                    attacker: Some(_),
                    ..
                }
            )
        });
        assert!(
            s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::DeclareBlocker { attacker: None, .. })),
            "the other creature may decline"
        );
    }

    /// Ruling e8cab6fdba68: if nothing can block, Anzrag simply isn't blocked.
    #[test]
    fn anzrag_made_to_be_blocked_connects_when_no_creature_can_block() {
        use crate::support::play::activate;
        let (mut s, anzrag) = anzrag_board(1);
        let wall = s.battlefield_permanents_named(1, "Wall of Omens")[0];
        crate::support::play::tap(&mut s, wall);
        s.set_player_mana_pool(0, "3RRGG");
        activate(&mut s, anzrag, 0);
        settle(&mut s);
        clear_summoning_sickness(&mut s, anzrag);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[anzrag]);
        s.advance_to_step(StepKind::CombatDamage);
        settle(&mut s);
        s.assert_life(1, 12);
    }

    /// Ruling 1324a88f8004: the batch size is fixed when attackers are declared.
    #[test]
    fn aurelia_draws_even_if_attackers_leave_in_response() {
        let mut s = board(&["Aurelia, the Law Above", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Aurelia, the Law Above");
        let giants: Vec<_> = (0..3)
            .map(|_| {
                let id = s.force_permanent_on_battlefield(0, "Hill Giant");
                clear_summoning_sickness(&mut s, id);
                id
            })
            .collect();
        let before = s.zone_size(0, ZoneType::Hand);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &giants);
        for &giant in &giants[1..] {
            let card = crate::support::inspect::card_of(&s, giant);
            crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
        }
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
    }

    /// Ruling ed5f9a8225d4: raising the blocker's power after the block doesn't unblock.
    #[test]
    fn exit_specialist_stays_blocked_when_the_blocker_gains_power() {
        use crate::support::{game::force_new_card_in_hand, play::cast_card};
        let mut s = board(&["Exit Specialist", "Gray Ogre", "Giant Growth"]);
        let spec = s.force_permanent_on_battlefield(0, "Exit Specialist");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let (_, blockers) = blockers_offered(&mut s, spec);
        assert_eq!(blockers, [ogre]);
        choose(&mut s, |a| {
            matches!(
                a,
                Action::DeclareBlocker {
                    attacker: Some(_),
                    ..
                }
            )
        });
        s.set_player_mana_pool(0, "G");
        let growth = force_new_card_in_hand(&mut s, 0, "Giant Growth");
        cast_card(&mut s, growth);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(pt(&s, ogre).0, 5);
        s.advance_to_step(StepKind::CombatDamage);
        settle(&mut s);
        s.assert_life(1, 20);
    }

    #[test]
    fn coveted_falcon_takes_back_a_permanent_you_own_when_it_attacks() {
        use crate::support::{
            game::force_new_card_in_hand,
            play::{cast_card, pass_until},
        };
        use managym::agent::action::ActionSpaceKind;
        let mut s = board(&["Coveted Falcon", "Hill Giant", "Control Magic"]);
        let falcon = s.force_permanent_on_battlefield(0, "Coveted Falcon");
        clear_summoning_sickness(&mut s, falcon);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.advance_to_active_step(1, StepKind::Main);
        let magic = crate::support::game::force_new_card_in_hand(&mut s, 1, "Control Magic");
        s.set_player_mana_pool(1, "2UU");
        cast_card(&mut s, magic);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(permanent(&s, giant).controller, PlayerId(1));
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[falcon]);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(permanent(&s, giant).controller, PlayerId(0));
    }

    #[test]
    fn coveted_falcon_gives_permanents_away_and_draws_for_each_when_turned_up() {
        let mut s = board(&["Coveted Falcon", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        face_down(&mut s, "Coveted Falcon");
        let before = s.zone_size(0, ZoneType::Hand);
        unmask(&mut s, "1U");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        assert!(s.choose_target(Target::Permanent(giant)));
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(permanent(&s, giant).controller, PlayerId(1));
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
    }

    /// Turns Coveted Falcon up targeting `giant`, leaving the trigger on the stack.
    fn falcon_trigger_targeting(s: &mut Scenario, giant: PermanentId) {
        face_down(s, "Coveted Falcon");
        unmask(s, "1U");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        assert!(s.choose_target(Target::Permanent(giant)));
        choose(s, |a| matches!(a, Action::Decline { .. }));
    }

    /// XMage `test_TargetChangesControllerInResponse`: the opponent already
    /// controls the target when the trigger resolves, so nothing is gained
    /// and nothing is drawn (CR 701.12 / 608.2b).
    #[test]
    fn coveted_falcon_draws_nothing_when_the_target_changes_controller_in_response() {
        use crate::support::{game::force_new_card_in_hand, play::cast_card};
        let mut s = board(&["Coveted Falcon", "Hill Giant", "Caught Red-Handed"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let before = s.zone_size(0, ZoneType::Hand);
        falcon_trigger_targeting(&mut s, giant);
        s.pass_priority();
        let theft = crate::support::game::force_new_card_in_hand(&mut s, 1, "Caught Red-Handed");
        s.set_player_mana_pool(1, "4R");
        cast_card(&mut s, theft);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(permanent(&s, giant).controller, PlayerId(1));
        assert_eq!(s.zone_size(0, ZoneType::Hand), before);
    }

    /// XMage `test_TargetLeavesAndReturnsUnderYourControlInResponse`: a
    /// persisting target is a new object, so the trigger's target is gone.
    #[test]
    fn coveted_falcon_loses_a_target_that_persists_back_in_response() {
        let mut s = board(&["Coveted Falcon", "Kitchen Finks"]);
        let finks = s.force_permanent_on_battlefield(0, "Kitchen Finks");
        let before = s.zone_size(0, ZoneType::Hand);
        falcon_trigger_targeting(&mut s, finks);
        let card = crate::support::inspect::card_of(&s, finks);
        crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(1, "Kitchen Finks")
            .is_empty());
        assert_eq!(s.battlefield_permanents_named(0, "Kitchen Finks").len(), 1);
        assert_eq!(s.zone_size(0, ZoneType::Hand), before);
    }
}

mod karlov_creatures_paid_sacrifice_lki {
    use super::board;
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::card_of,
        play::{activate, select_card, settle},
    };
    use managym::state::{permanent::Designation, zone::ZoneType};

    /// Sacrifice `victim` to Agency Coroner and return the cards drawn.
    fn coroner_sacrifices(suspect: bool) -> usize {
        let mut s = board(&["Agency Coroner", "Hill Giant"]);
        let coroner = s.force_permanent_on_battlefield(0, "Agency Coroner");
        clear_summoning_sickness(&mut s, coroner);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.game_mut().state.permanents[giant]
            .as_mut()
            .unwrap()
            .set_designation(Designation::Suspected, suspect);
        s.set_player_mana_pool(0, "2B");
        let before = s.zone_size(0, ZoneType::Hand);
        activate(&mut s, coroner, 0);
        let victim = card_of(&s, giant);
        select_card(&mut s, victim);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
        s.zone_size(0, ZoneType::Hand) - before
    }

    /// The sacrificed creature is read as it last existed (CR 608.2h).
    #[test]
    fn agency_coroner_draws_two_for_a_suspected_sacrifice() {
        assert_eq!(coroner_sacrifices(true), 2);
    }

    #[test]
    fn agency_coroner_draws_one_for_an_unsuspected_sacrifice() {
        assert_eq!(coroner_sacrifices(false), 1);
    }
}

/// Collect evidence (CR 701.59) and solving a Case (CR 720.3b) are keyword
/// actions other permanents trigger on.
mod karlov_creatures_evidence_and_case_events {
    use super::{board, FEAST};
    use crate::support::{
        game::{force_new_card_in_hand, pin_top, plant_in_graveyard},
        inspect::{offered_cards, zone_of},
        play::{cast_card, choose, pass_until, pay_rest, select_card, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::zone::ZoneType,
    };

    const COVER_UP: &str = "Deadly Cover-Up";

    /// Cast Deadly Cover-Up exiling a Gray Ogre and a Hill Giant as evidence 6.
    fn cast_cover_up_with_evidence(s: &mut crate::support::game::Scenario) {
        let ogre = plant_in_graveyard(s, 0, "Gray Ogre");
        let giant = plant_in_graveyard(s, 0, "Hill Giant");
        s.set_player_mana_pool(0, "3BB");
        let spell = force_new_card_in_hand(s, 0, COVER_UP);
        cast_card(s, spell);
        choose(s, |a| matches!(a, Action::PayCost { .. }));
        select_card(s, ogre);
        select_card(s, giant);
        choose(s, |a| matches!(a, Action::PayCost { .. }));
        pay_rest(s);
    }

    /// CR 701.59a: collecting evidence as a spell's additional cost is a
    /// collect-evidence event, not just the beginning-of-combat option.
    #[test]
    fn evidence_examiner_investigates_for_any_collected_evidence() {
        let mut s = board(&["Evidence Examiner", COVER_UP, "Gray Ogre", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Evidence Examiner");
        cast_cover_up_with_evidence(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    }

    #[test]
    fn evidence_examiner_does_not_investigate_when_no_evidence_is_collected() {
        let mut s = board(&["Evidence Examiner", COVER_UP]);
        s.force_permanent_on_battlefield(0, "Evidence Examiner");
        s.set_player_mana_pool(0, "3BB");
        let spell = force_new_card_in_hand(&mut s, 0, COVER_UP);
        cast_card(&mut s, spell);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Clue Token").is_empty());
    }

    /// An opponent's evidence does not trigger "whenever you collect evidence".
    #[test]
    fn evidence_examiner_ignores_the_opponents_evidence() {
        let mut s = board(&["Evidence Examiner", COVER_UP, "Gray Ogre", "Hill Giant"]);
        s.force_permanent_on_battlefield(1, "Evidence Examiner");
        cast_cover_up_with_evidence(&mut s);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Clue Token").is_empty());
        assert!(s.battlefield_permanents_named(0, "Clue Token").is_empty());
    }

    #[test]
    fn evidence_examiner_collects_evidence_at_the_beginning_of_combat() {
        let mut s = board(&["Evidence Examiner", "Gray Ogre", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Evidence Examiner");
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        s.advance_to_active_step(0, managym::flow::turn::StepKind::BeginningOfCombat);
        for _ in 0..2 {
            choose(&mut s, |a| matches!(a, Action::PassPriority { .. }));
        }
        select_card(&mut s, ogre);
        select_card(&mut s, giant);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, giant), Some(ZoneType::Exile));
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    }

    fn can_cast_crimson_pulse_with_white_mana(auditor: bool) -> bool {
        let mut s = board(&["Case File Auditor", "Case of the Crimson Pulse"]);
        if auditor {
            s.force_permanent_on_battlefield(0, "Case File Auditor");
        }
        let case = force_new_card_in_hand(&mut s, 0, "Case of the Crimson Pulse");
        s.set_player_mana_pool(0, "WWW");
        s.game_mut().scenario_refresh_priority().unwrap();
        s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::CastSpell { object, .. } if *object == case))
    }

    /// Case File Auditor lets any color pay for Case spells and nothing else.
    #[test]
    fn case_file_auditor_lets_white_mana_cast_a_red_case() {
        assert!(!can_cast_crimson_pulse_with_white_mana(false));
        assert!(can_cast_crimson_pulse_with_white_mana(true));
    }

    /// Ruling 79c2efc1a0cf: a target already tapped still gets the stun counter.
    #[test]
    fn crimestopper_sprite_stuns_a_target_that_is_already_tapped() {
        use crate::support::{inspect::counters_of, play::tap};
        use managym::state::{game_object::Target, permanent::CounterKind};
        let mut s = board(&["Crimestopper Sprite", "Gray Ogre", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        tap(&mut s, giant);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let fodder = plant_in_graveyard(&mut s, 0, "Hill Giant");
        s.set_player_mana_pool(0, "2U");
        let spell = force_new_card_in_hand(&mut s, 0, "Crimestopper Sprite");
        cast_card(&mut s, spell);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        select_card(&mut s, ogre);
        select_card(&mut s, fodder);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        pay_rest(&mut s);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(counters_of(&s, giant, CounterKind::Stun), 1);
    }

    /// Ruling c1ee38726696: Unraveler's alternative evidence is not the
    /// additional cost, so "if evidence was collected" stays false.
    #[test]
    fn conspiracy_unraveler_evidence_does_not_count_as_the_additional_cost() {
        use crate::support::inspect::counters_of;
        use managym::state::{game_object::Target, permanent::CounterKind};
        let mut s = board(&["Conspiracy Unraveler", "Crimestopper Sprite", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Conspiracy Unraveler");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let fodder: Vec<_> = (0..4)
            .map(|_| plant_in_graveyard(&mut s, 0, "Hill Giant"))
            .collect();
        let spell = force_new_card_in_hand(&mut s, 0, "Crimestopper Sprite");
        cast_card(&mut s, spell);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        for &f in &fodder {
            select_card(&mut s, f);
        }
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(counters_of(&s, giant, CounterKind::Stun), 0);
    }

    /// Ruling 0d47872d91b7: a spell cast from the graveyard (flashback) can't
    /// also use the evidence alternative cost.
    #[test]
    fn conspiracy_unraveler_does_not_apply_to_a_flashback_cast() {
        let mut s = board(&["Conspiracy Unraveler", "Faithless Looting", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Conspiracy Unraveler");
        let fodder: Vec<_> = (0..4)
            .map(|_| plant_in_graveyard(&mut s, 0, "Hill Giant"))
            .collect();
        let looting = plant_in_graveyard(&mut s, 0, "Faithless Looting");
        s.set_player_mana_pool(0, "2R");
        cast_card(&mut s, looting);
        let asked = s
            .game()
            .decision_context(managym::state::game_object::PlayerId(0))
            .map(|c| c.instruction);
        assert!(
            !asked
                .as_ref()
                .is_some_and(|i| i.contains("collect evidence")),
            "no evidence offer: {asked:?}"
        );
        pay_rest(&mut s);
        for f in fodder {
            assert_eq!(zone_of(&s, f), Some(ZoneType::Graveyard));
        }
    }

    /// Ruling 0d47872d91b7: a spell cast from the graveyard under a plain
    /// permission (Muldrotha) can't exile itself as evidence, so two Hill Giants
    /// (8) plus the cast Craw Wurm (6) never offer the 10-evidence alternative.
    #[test]
    fn conspiracy_unraveler_cannot_exile_the_spell_it_is_casting_as_evidence() {
        let mut s = board(&[
            "Conspiracy Unraveler",
            "Muldrotha, the Gravetide",
            "Craw Wurm",
            "Hill Giant",
        ]);
        s.force_permanent_on_battlefield(0, "Conspiracy Unraveler");
        s.force_permanent_on_battlefield(0, "Muldrotha, the Gravetide");
        let fodder: Vec<_> = (0..2)
            .map(|_| plant_in_graveyard(&mut s, 0, "Hill Giant"))
            .collect();
        let wurm = plant_in_graveyard(&mut s, 0, "Craw Wurm");
        s.set_player_mana_pool(0, "4GG");
        cast_card(&mut s, wurm);
        let asked = s
            .game()
            .decision_context(managym::state::game_object::PlayerId(0))
            .map(|c| c.instruction);
        assert!(
            !asked
                .as_ref()
                .is_some_and(|i| i.contains("collect evidence")),
            "no evidence offer: {asked:?}"
        );
        pay_rest(&mut s);
        settle(&mut s);
        for f in fodder {
            assert_eq!(zone_of(&s, f), Some(ZoneType::Graveyard));
        }
        assert_eq!(s.battlefield_permanents_named(0, "Craw Wurm").len(), 1);
    }

    /// Ruling be8119accf86: a mandatory additional cost is still paid with the
    /// evidence alternative (Demand Answers' discard or sacrifice).
    #[test]
    fn conspiracy_unraveler_still_requires_the_spells_additional_cost() {
        let mut s = board(&[
            "Conspiracy Unraveler",
            "Demand Answers",
            "Hill Giant",
            "Gray Ogre",
        ]);
        s.force_permanent_on_battlefield(0, "Conspiracy Unraveler");
        let fodder: Vec<_> = (0..4)
            .map(|_| plant_in_graveyard(&mut s, 0, "Hill Giant"))
            .collect();
        let spell = force_new_card_in_hand(&mut s, 0, "Demand Answers");
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        cast_card(&mut s, spell);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        assert_eq!(s.action_space().kind, ActionSpaceKind::Discard);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        for &f in &fodder {
            select_card(&mut s, f);
        }
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2);
    }

    /// Case File Auditor's enters trigger looks at six and may take an enchantment.
    #[test]
    fn case_file_auditor_takes_an_enchantment_from_the_top_six() {
        let mut s = board(&[
            "Case File Auditor",
            FEAST,
            "Forest",
            "Island",
            "Swamp",
            "Mountain",
        ]);
        let pinned = pin_top(
            &mut s,
            &["Forest", "Island", FEAST, "Swamp", "Mountain", "Forest"],
        );
        let id = crate::support::inspect::library_card(&s, 0, "Case File Auditor");
        crate::support::game::move_card(&mut s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        s.pass_priority();
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        assert_eq!(offered_cards(&s), vec![pinned[2]]);
        select_card(&mut s, pinned[2]);
        settle(&mut s);
        assert_eq!(zone_of(&s, pinned[2]), Some(ZoneType::Hand));
        for &rest in pinned.iter().filter(|&&o| o != pinned[2]) {
            assert_eq!(zone_of(&s, rest), Some(ZoneType::Library));
        }
    }

    /// CR 720.3b: solving a Case triggers it; a Case that was already solved
    /// at the end step does not.
    #[test]
    fn case_file_auditor_triggers_when_you_solve_a_case_but_not_an_opponents() {
        for (mine, triggers) in [(true, true), (false, false)] {
            let mut s = board(&[
                "Case File Auditor",
                FEAST,
                "Gray Ogre",
                "Hill Giant",
                "Forest",
                "Island",
                "Swamp",
                "Mountain",
            ]);
            s.force_permanent_on_battlefield(0, "Case File Auditor");
            s.force_permanent_on_battlefield(if mine { 0 } else { 1 }, FEAST);
            super::enter_creatures(&mut s, 5);
            let _ = pin_top(
                &mut s,
                &["Forest", FEAST, "Island", "Swamp", "Mountain", "Forest"],
            );
            s.advance_to_active_step(0, managym::flow::turn::StepKind::End);
            for _ in 0..4 {
                if s.action_space().kind != ActionSpaceKind::Priority
                    || (s.game().state.stack_objects.is_empty()
                        && s.game().state.pending_triggers.is_empty())
                {
                    break;
                }
                s.pass_priority();
            }
            let looking = s.action_space().kind == ActionSpaceKind::LookAndSelect;
            assert_eq!(
                looking,
                triggers,
                "Case controlled by {}",
                if mine { "you" } else { "opponent" }
            );
        }
    }

    /// CR 118.9: Conspiracy Unraveler offers collect evidence 10 in place of a
    /// spell's mana cost; no mana is spent and the evidence is exiled.
    #[test]
    fn conspiracy_unraveler_casts_a_spell_by_collecting_evidence_10() {
        let mut s = board(&["Conspiracy Unraveler", "Gray Ogre", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Conspiracy Unraveler");
        let fodder: Vec<_> = (0..4)
            .map(|_| plant_in_graveyard(&mut s, 0, "Hill Giant"))
            .collect();
        let spell = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        cast_card(&mut s, spell);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        for &f in &fodder {
            select_card(&mut s, f);
        }
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        for f in fodder {
            assert_eq!(zone_of(&s, f), Some(ZoneType::Exile));
        }
    }

    /// Ruling 9c02558d71f4: collecting evidence for the alternative cost and for
    /// the additional cost are two collections, so Evidence Examiner investigates
    /// twice and Chalk Outline sees two batches leave the graveyard.
    #[test]
    fn conspiracy_unraveler_alternative_and_additional_evidence_collect_twice() {
        let mut s = board(&[
            "Conspiracy Unraveler",
            "Evidence Examiner",
            "Chalk Outline",
            "Crimestopper Sprite",
            "Hill Giant",
            "Gray Ogre",
        ]);
        s.force_permanent_on_battlefield(0, "Conspiracy Unraveler");
        s.force_permanent_on_battlefield(0, "Evidence Examiner");
        s.force_permanent_on_battlefield(0, "Chalk Outline");
        let fodder: Vec<_> = (0..6)
            .map(|i| plant_in_graveyard(&mut s, 0, if i < 3 { "Hill Giant" } else { "Gray Ogre" }))
            .collect();
        let spell = force_new_card_in_hand(&mut s, 0, "Crimestopper Sprite");
        cast_card(&mut s, spell);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        for &f in &fodder[..4] {
            select_card(&mut s, f);
        }
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        for &f in &fodder[4..] {
            select_card(&mut s, f);
        }
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        settle(&mut s);
        // Each collection is its own exile event: Evidence Examiner and
        // Chalk Outline both trigger twice.
        assert_eq!(
            s.battlefield_permanents_named(0, "Detective Token").len(),
            2
        );
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 4);
    }

    /// Ruling 6241b69a09d3: evidence that cannot be met is not offered, even when
    /// each cost alone could be. A graveyard worth 15 pays evidence 10 or 6 but not
    /// both; one worth 16 pays both.
    #[test]
    fn conspiracy_unraveler_offers_both_evidence_costs_only_when_the_graveyard_holds_both() {
        for (lions, both) in [(3, false), (4, true)] {
            let mut s = board(&[
                "Conspiracy Unraveler",
                "Crimestopper Sprite",
                "Gray Ogre",
                "Savannah Lions",
            ]);
            s.force_permanent_on_battlefield(0, "Conspiracy Unraveler");
            for _ in 0..4 {
                plant_in_graveyard(&mut s, 0, "Gray Ogre");
            }
            for _ in 0..lions {
                plant_in_graveyard(&mut s, 0, "Savannah Lions");
            }
            let spell = force_new_card_in_hand(&mut s, 0, "Crimestopper Sprite");
            cast_card(&mut s, spell);
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
            let asked = s
                .game()
                .decision_context(managym::state::game_object::PlayerId(0))
                .map(|c| c.instruction);
            let asks_evidence_6 = asked.is_some_and(|i| i.contains("collect evidence 6"));
            assert_eq!(asks_evidence_6, both, "{lions} Lions");
        }
    }
}

/// As-turned-face-up counters (CR 614.1c, 708.8, 122.6) and a turn-up that
/// reports whether it happened (CR 701.40g).
mod karlov_creatures_turn_face_up_counters {
    use super::{board, pt};
    use crate::support::{
        game::{force_new_card_in_hand, move_to_hand, Scenario},
        inspect::counters_of,
        play::{cast_profile, choose, enter_and_settle, settle, spend_colorless},
    };
    use managym::{
        agent::action::Action,
        state::{card::SpellProfile, game_object::PermanentId, permanent::CounterKind},
    };

    fn face_down(s: &mut Scenario, name: &str) -> PermanentId {
        let card = move_to_hand(s, name);
        s.set_player_mana_pool(0, "3");
        cast_profile(s, card, SpellProfile::FaceDown);
        spend_colorless(s);
        settle(s);
        s.battlefield_permanents_named(0, "")
            .pop()
            .expect("face-down permanent")
    }

    fn unmask(s: &mut Scenario, cost: &str) {
        s.set_player_mana_pool(0, cost);
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(s, |a| matches!(a, Action::TurnFaceUp { .. }));
    }

    #[test]
    fn bubble_smuggler_gets_four_counters_as_it_is_turned_face_up() {
        let mut s = board(&["Bubble Smuggler"]);
        let id = face_down(&mut s, "Bubble Smuggler");
        unmask(&mut s, "5U");
        let id = s
            .battlefield_permanents_named(0, "Bubble Smuggler")
            .first()
            .copied()
            .unwrap_or(id);
        assert_eq!(counters_of(&s, id, CounterKind::PlusOnePlusOne), 4);
        assert_eq!(pt(&s, id), (6, 5));
    }

    #[test]
    fn bubble_smuggler_cast_face_up_gets_no_counters() {
        let mut s = board(&["Bubble Smuggler"]);
        enter_and_settle(&mut s, "Bubble Smuggler");
        let id = s.battlefield_permanents_named(0, "Bubble Smuggler")[0];
        assert_eq!(counters_of(&s, id, CounterKind::PlusOnePlusOne), 0);
        assert_eq!(pt(&s, id), (2, 1));
    }

    /// CR 616.1, 122.6: two counter doublers both apply to the as-turned-face-up
    /// counters; the batch is routed through the frame, never dropped.
    #[test]
    fn bubble_smuggler_turned_up_under_two_doublers_gets_sixteen_counters() {
        let mut s = board(&["Bubble Smuggler", "Doubling Season"]);
        s.force_permanent_on_battlefield(0, "Doubling Season");
        s.force_permanent_on_battlefield(0, "Doubling Season");
        let id = face_down(&mut s, "Bubble Smuggler");
        unmask(&mut s, "5U");
        settle(&mut s);
        let id = s
            .battlefield_permanents_named(0, "Bubble Smuggler")
            .first()
            .copied()
            .unwrap_or(id);
        assert_eq!(counters_of(&s, id, CounterKind::PlusOnePlusOne), 16);
    }

    /// CR 616.1: Doubling Season and Conclave Mentor both modify the
    /// as-turned-face-up counters, so the controller orders them: doubling
    /// first gives 9, the extra counter first gives 10.
    #[test]
    fn competing_counter_modifiers_ask_for_an_order_when_turning_up() {
        let mut s = board(&["Bubble Smuggler", "Doubling Season", "Conclave Mentor"]);
        s.force_permanent_on_battlefield(0, "Doubling Season");
        s.force_permanent_on_battlefield(0, "Conclave Mentor");
        face_down(&mut s, "Bubble Smuggler");
        unmask(&mut s, "5U");
        assert!(matches!(
            s.game()
                .state
                .suspended_decision
                .as_ref()
                .map(|d| &d.decision),
            Some(managym::flow::decision::Decision::OrderReplacement { .. })
        ));
        // CR 614.1c/708.8: turn-up triggers wait for the counters to commit.
        assert_eq!(s.game().state.turn.history[0].permanents_turned_face_up, 0);
        let mut totals = Vec::new();
        for pick in 0..2 {
            let mut branch = crate::support::play::fork_stepping(&s, pick);
            settle(&mut branch);
            assert_eq!(
                branch.game().state.turn.history[0].permanents_turned_face_up,
                1
            );
            let id = branch.battlefield_permanents_named(0, "Bubble Smuggler")[0];
            totals.push(counters_of(&branch, id, CounterKind::PlusOnePlusOne));
        }
        totals.sort();
        assert_eq!(totals, [9, 10]);
    }

    /// CR 614.12: a cloaked creature that has lost its abilities (Dress Down)
    /// turns face up without its as-turned-face-up counters.
    #[test]
    fn cloaked_bubble_smuggler_under_dress_down_gets_no_counters() {
        let mut s = board(&["Bubble Smuggler", "Dress Down"]);
        s.force_permanent_on_battlefield(0, "Dress Down");
        let card = crate::support::inspect::library_card(&s, 0, "Bubble Smuggler");
        let object = s
            .game_mut()
            .cloak(card, managym::state::game_object::PlayerId(0));
        s.set_player_mana_pool(0, "5UUUU");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::TurnFaceUp { object: o, .. } if *o == object),
        );
        settle(&mut s);
        assert!(!s.game().state[object].is_face_down());
        let id = s.game().state.permanent_of(object).expect("permanent");
        assert_eq!(counters_of(&s, id, CounterKind::PlusOnePlusOne), 0);
    }

    #[test]
    fn crowd_control_warden_counts_other_creatures_on_entering_and_on_turning_up() {
        let mut s = board(&["Crowd-Control Warden", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Hill Giant");
        s.force_permanent_on_battlefield(0, "Hill Giant");
        enter_and_settle(&mut s, "Crowd-Control Warden");
        let id = s.battlefield_permanents_named(0, "Crowd-Control Warden")[0];
        assert_eq!(counters_of(&s, id, CounterKind::PlusOnePlusOne), 2);
        assert_eq!(pt(&s, id), (6, 6));

        let mut s = board(&["Crowd-Control Warden", "Hill Giant"]);
        let down = face_down(&mut s, "Crowd-Control Warden");
        assert_eq!(counters_of(&s, down, CounterKind::PlusOnePlusOne), 0);
        s.force_permanent_on_battlefield(0, "Hill Giant");
        unmask(&mut s, "3GW");
        let id = s.battlefield_permanents_named(0, "Crowd-Control Warden")[0];
        // The face-down creature itself never counts as "other".
        assert_eq!(counters_of(&s, id, CounterKind::PlusOnePlusOne), 1);
        let _ = force_new_card_in_hand;
    }

    /// Ruling 89596856e543: creatures entering at the same time as the Warden
    /// are not already on the battlefield, so Living Death returning two
    /// Wardens together gives each zero counters.
    #[test]
    fn crowd_control_warden_does_not_count_creatures_entering_with_it() {
        use crate::support::{
            game::plant_in_graveyard,
            play::{cast_card, pay_rest},
        };
        let mut s = board(&["Living Death", "Crowd-Control Warden"]);
        plant_in_graveyard(&mut s, 0, "Crowd-Control Warden");
        plant_in_graveyard(&mut s, 0, "Crowd-Control Warden");
        let spell = force_new_card_in_hand(&mut s, 0, "Living Death");
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        settle(&mut s);
        let wardens = s.battlefield_permanents_named(0, "Crowd-Control Warden");
        assert_eq!(wardens.len(), 2);
        for w in wardens {
            assert_eq!(counters_of(&s, w, CounterKind::PlusOnePlusOne), 0);
        }
    }

    /// Cloak the top library card named `name` for seat 0 and return its permanent.
    fn cloak(s: &mut Scenario, name: &str) -> (managym::state::game_object::ObjectId, PermanentId) {
        let card = crate::support::inspect::library_card(s, 0, name);
        let object = s
            .game_mut()
            .cloak(card, managym::state::game_object::PlayerId(0));
        let id = s
            .game()
            .state
            .permanent_of(object)
            .expect("cloaked permanent");
        (object, id)
    }

    fn turn_up_with_etrata(s: &mut Scenario, id: PermanentId) {
        s.set_player_mana_pool(0, "2UB");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            s,
            |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == id),
        );
    }

    /// Ruling 98548842886e / CR 701.40g: an instant can't be turned face up, so
    /// Etrata's granted ability exiles it and offers a free cast.
    #[test]
    fn etrata_exiles_a_cloaked_instant_that_cannot_turn_face_up() {
        let mut s = board(&["Etrata, Deadly Fugitive", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Etrata, Deadly Fugitive");
        let (object, id) = cloak(&mut s, "Lightning Bolt");
        turn_up_with_etrata(&mut s, id);
        settle(&mut s);
        assert!(s.game().state.permanent_of(object).is_none());
        assert_eq!(
            crate::support::inspect::zone_of(&s, object),
            Some(managym::state::zone::ZoneType::Exile)
        );
    }

    /// The same ruling's second half: the exiled instant is actually cast for free.
    #[test]
    fn etrata_lets_you_cast_the_exiled_instant_for_free() {
        let mut s = board(&["Etrata, Deadly Fugitive", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Etrata, Deadly Fugitive");
        let (object, id) = cloak(&mut s, "Lightning Bolt");
        let before = s.life(1);
        turn_up_with_etrata(&mut s, id);
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::LookAndSelect,
        );
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        assert!(s.choose_target(managym::state::game_object::Target::Player(
            managym::state::game_object::PlayerId(1)
        )));
        settle(&mut s);
        assert_eq!(s.life(1), before - 3);
        assert_eq!(
            crate::support::inspect::zone_of(&s, object),
            Some(managym::state::zone::ZoneType::Graveyard)
        );
    }

    /// Ruling 96810f6eb193: even the owner of a cloaked card can't see it.
    #[test]
    fn a_cloaked_card_is_hidden_from_its_owner() {
        use managym::{agent::observation::Observation, state::game_object::PlayerId};
        let mut s = board(&["Etrata, Deadly Fugitive", "Hill Giant"]);
        let card = crate::support::inspect::library_card(&s, 1, "Hill Giant");
        s.game_mut().cloak(card, PlayerId(0));
        let theirs = Observation::for_player(s.game(), PlayerId(1));
        let row = &theirs.opponent_permanents[0];
        assert_eq!(row.registry_key, -1);
        assert!(row.characteristics.name.is_empty());
        assert!(theirs
            .agent_cards
            .iter()
            .all(|c| c.zone != managym::state::zone::ZoneType::Battlefield));
    }

    /// Etrata's trigger: an Assassin dealing combat damage to an opponent cloaks
    /// the top card of that player's library under Etrata's controller.
    #[test]
    fn etrata_cloaks_the_top_card_when_an_assassin_connects() {
        let mut s = board(&["Etrata, Deadly Fugitive", "Hill Giant"]);
        let etrata = s.force_permanent_on_battlefield(0, "Etrata, Deadly Fugitive");
        crate::support::game::clear_summoning_sickness(&mut s, etrata);
        let library = s.zone_size(1, managym::state::zone::ZoneType::Library);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        crate::support::play::attack_with_group(&mut s, &[etrata]);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::End);
        crate::support::play::settle(&mut s);
        assert_eq!(
            s.zone_size(1, managym::state::zone::ZoneType::Library),
            library - 1
        );
        assert_eq!(s.battlefield_permanents_named(0, "").len(), 1);
    }

    /// Unable to Scream on the cloaked creature stops it turning face up
    /// (CR 101.2); Etrata, entering later, still grants the exile-and-cast
    /// ability (CR 613.7), which exiles the creature and offers a free cast.
    #[test]
    fn etrata_exiles_a_cloaked_creature_under_unable_to_scream() {
        let mut s = board(&["Etrata, Deadly Fugitive", "Unable to Scream", "Hill Giant"]);
        let (object, id) = cloak(&mut s, "Hill Giant");
        crate::support::play::enchant_with(&mut s, "Unable to Scream", "U", id);
        s.force_permanent_on_battlefield(0, "Etrata, Deadly Fugitive");
        turn_up_with_etrata(&mut s, id);
        settle(&mut s);
        assert!(s.game().state.permanent_of(object).is_none());
        assert_eq!(
            crate::support::inspect::zone_of(&s, object),
            Some(managym::state::zone::ZoneType::Exile)
        );
    }

    /// CR 616.1 through the resolving-effect path: Etrata's granted ability turns
    /// the cloaked Bubble Smuggler up with `Effect::TurnFaceUp`, and the competing
    /// counter modifiers still ask for an order (9 vs 10).
    #[test]
    fn etrata_turn_up_effect_asks_for_an_order_between_counter_modifiers() {
        let mut s = board(&[
            "Etrata, Deadly Fugitive",
            "Bubble Smuggler",
            "Doubling Season",
            "Conclave Mentor",
        ]);
        s.force_permanent_on_battlefield(0, "Etrata, Deadly Fugitive");
        s.force_permanent_on_battlefield(0, "Doubling Season");
        s.force_permanent_on_battlefield(0, "Conclave Mentor");
        let (_, id) = cloak(&mut s, "Bubble Smuggler");
        turn_up_with_etrata(&mut s, id);
        crate::support::play::pass_until(&mut s, managym::agent::action::ActionSpaceKind::Modal);
        assert!(matches!(
            s.game()
                .state
                .suspended_decision
                .as_ref()
                .map(|d| &d.decision),
            Some(managym::flow::decision::Decision::OrderReplacement { .. })
        ));
        let mut totals = Vec::new();
        for pick in 0..2 {
            let mut branch = crate::support::play::fork_stepping(&s, pick);
            settle(&mut branch);
            let id = branch.battlefield_permanents_named(0, "Bubble Smuggler")[0];
            totals.push(counters_of(&branch, id, CounterKind::PlusOnePlusOne));
        }
        totals.sort();
        assert_eq!(totals, [9, 10]);
    }

    /// A cloaked creature turns face up normally and is not exiled.
    #[test]
    fn etrata_turns_a_cloaked_creature_face_up_without_exiling_it() {
        let mut s = board(&["Etrata, Deadly Fugitive", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Etrata, Deadly Fugitive");
        let (_, id) = cloak(&mut s, "Hill Giant");
        turn_up_with_etrata(&mut s, id);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
    }
}

mod karlov_creatures_disguise_x {
    use super::board;
    use crate::support::{
        game::{force_new_card_in_hand, move_card, move_to_hand, plant_in_graveyard, Scenario},
        inspect::zone_of,
        play::{cast_profile, choose, choose_mode, settle, spend_colorless},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{
            card::SpellProfile, game_object::ObjectId, game_object::PermanentId,
            game_object::Target, zone::ZoneType,
        },
    };

    fn face_down(s: &mut Scenario) -> PermanentId {
        let card = move_to_hand(s, "Aurelia's Vindicator");
        s.set_player_mana_pool(0, "3");
        cast_profile(s, card, SpellProfile::FaceDown);
        spend_colorless(s);
        settle(s);
        s.battlefield_permanents_named(0, "")
            .pop()
            .expect("face-down permanent")
    }

    fn start_turn_up(s: &mut Scenario, mana: &str) {
        s.set_player_mana_pool(0, mana);
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(s, |a| matches!(a, Action::TurnFaceUp { .. }));
    }

    fn x_offers(s: &Scenario) -> Vec<usize> {
        s.action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::ChooseMode { mode, .. } => Some(*mode),
                _ => None,
            })
            .collect()
    }

    /// CR 107.3, 702.37e: X is announced as the special action begins, and
    /// only values the player can pay are offered.
    #[test]
    fn turning_up_announces_x_and_offers_only_payable_values() {
        let mut s = board(&["Aurelia's Vindicator"]);
        face_down(&mut s);
        start_turn_up(&mut s, "W6");
        assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
        // {X}{3}{W} with seven mana: X = 0 through 3.
        assert_eq!(x_offers(&s), vec![0, 1, 2, 3]);
    }

    /// X = 2 exiles up to two other creatures from the battlefield and/or
    /// graveyards; the leave trigger returns the exiled cards (CR 603.10a).
    #[test]
    fn turned_up_with_x_exiles_battlefield_and_graveyard_creatures() {
        let mut s = board(&["Aurelia's Vindicator", "Hill Giant", "Gray Ogre"]);
        let vindicator = face_down(&mut s);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        let _ = force_new_card_in_hand;
        start_turn_up(&mut s, "WW6");
        choose_mode(&mut s, 2);
        let giant_object = s.game().state.permanents[giant].as_ref().unwrap().object;
        assert!(s.choose_target(Target::Permanent(giant)));
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        if let Some(done) = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::Decline { .. } | Action::PassPriority { .. }))
        {
            s.step_action(done);
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, giant_object), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));

        // CR 603.10a: when the Vindicator leaves, the exiled cards go to
        // their owners' hands.
        let vindicator = s.game().state.permanents[vindicator]
            .as_ref()
            .unwrap()
            .object;
        move_card(&mut s, vindicator, ZoneType::Graveyard);
        crate::support::play::resolve_everything(&mut s);
        assert_eq!(zone_of(&s, giant_object), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
    }

    /// Turn up with X = 1 targeting the Hill Giant; the trigger is left on
    /// the stack. Returns (vindicator permanent, giant object).
    fn turn_up_targeting_giant(s: &mut Scenario) -> (PermanentId, ObjectId) {
        let vindicator = face_down(s);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        start_turn_up(s, "W5");
        choose_mode(s, 1);
        let giant_object = s.game().state.permanents[giant].as_ref().unwrap().object;
        assert!(s.choose_target(Target::Permanent(giant)));
        if let Some(done) = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::Decline { .. } | Action::PassPriority { .. }))
        {
            s.step_action(done);
        }
        (vindicator, giant_object)
    }

    /// Ruling 85f4ca947fbb (CR 400.7, 608.2b): a targeted battlefield creature
    /// that dies before the trigger resolves is a new object, so the target is
    /// illegal even though a creature card in a graveyard is also allowed.
    #[test]
    fn target_that_dies_before_the_turn_up_trigger_resolves_is_not_exiled() {
        let mut s = board(&["Aurelia's Vindicator", "Hill Giant"]);
        let (_, giant_object) = turn_up_targeting_giant(&mut s);
        move_card(&mut s, giant_object, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(zone_of(&s, giant_object), Some(ZoneType::Graveyard));
    }

    /// CR 701.58, 107.3b: a cloaked Vindicator turns up with X = 0 and
    /// exiles nothing.
    #[test]
    fn cloaked_vindicator_turns_up_with_x_zero() {
        let mut s = board(&["Aurelia's Vindicator"]);
        let card = crate::support::inspect::library_card(&s, 0, "Aurelia's Vindicator");
        let object = s
            .game_mut()
            .cloak(card, managym::state::game_object::PlayerId(0));
        s.set_player_mana_pool(0, "2WW");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::TurnFaceUp { object: o, .. } if *o == object),
        );
        // {X}{3}{W} and {2}{W}{W} (the mana cost with X = 0) are both
        // payable with exactly four mana, so only X = 0 is offered.
        if s.action_space().kind == ActionSpaceKind::Modal {
            assert_eq!(x_offers(&s), vec![0]);
            choose_mode(&mut s, 0);
        }
        settle(&mut s);
        assert!(!s.game().state[object].is_face_down());
    }

    /// CR 107.3b, 702.37e: a cloaked Vindicator announcing X = 2 owes
    /// {2}{3}{W}; four mana offers only X = 0, six offers X = 0..=2, and
    /// choosing 2 drains all six.
    #[test]
    fn cloaked_vindicator_with_x_two_owes_five_plus_white() {
        let mut s = board(&["Aurelia's Vindicator"]);
        let card = crate::support::inspect::library_card(&s, 0, "Aurelia's Vindicator");
        let object = s
            .game_mut()
            .cloak(card, managym::state::game_object::PlayerId(0));
        s.set_player_mana_pool(0, "5W");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::TurnFaceUp { object: o, .. } if *o == object),
        );
        assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
        assert_eq!(x_offers(&s), vec![0, 1, 2]);
        choose_mode(&mut s, 2);
        settle(&mut s);
        assert!(!s.game().state[object].is_face_down());
        assert_eq!(s.game().state.players[0].mana_pool.mana().total(), 0);
    }

    /// Ruling f4a95b04a4da: if the Vindicator leaves before the turn-up
    /// trigger resolves, its leave trigger finds nothing, so the exiled card
    /// stays exiled.
    #[test]
    fn leaving_before_the_turn_up_trigger_resolves_exiles_indefinitely() {
        let mut s = board(&["Aurelia's Vindicator", "Hill Giant"]);
        let (vindicator, giant_object) = turn_up_targeting_giant(&mut s);
        let vindicator = s.game().state.permanents[vindicator]
            .as_ref()
            .unwrap()
            .object;
        move_card(&mut s, vindicator, ZoneType::Graveyard);
        crate::support::play::resolve_everything(&mut s);
        assert_eq!(zone_of(&s, giant_object), Some(ZoneType::Exile));
    }
}

mod murders_part_two {
    use crate::support::game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard};
    use crate::support::inspect::zone_of;
    use crate::support::play::{
        cast_card, cast_profile, choose_mode, pass_until, resolve_top, settle,
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{card::SpellProfile, game_object::Target, zone::ZoneType},
    };

    /// Unauthorized Exit bounces the target and then surveils 1; a land is not
    /// a legal target.
    #[test]
    fn unauthorized_exit_bounces_a_nonland_permanent_then_surveils() {
        let mut s = five_color_setup(&["Unauthorized Exit", "Gray Ogre", "Forest"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let forest = s.force_permanent_on_battlefield(1, "Forest");
        let card = crate::support::inspect::card_of(&s, ogre);
        s.set_player_mana_pool(0, "1U");
        let spell = force_new_card_in_hand(&mut s, 0, "Unauthorized Exit");
        cast_card(&mut s, spell);
        assert!(!s.choose_target(Target::Permanent(forest)));
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
        crate::assert_surveil_one(&mut s);
    }

    /// Hide in Plain Sight cloaks the two chosen cards of the top five: they
    /// enter face down, and the other three go to the bottom of the library.
    #[test]
    fn hide_in_plain_sight_cloaks_two_of_the_top_five() {
        use crate::support::{game::pin_library_top, inspect::now, play::select_card};
        let mut s = five_color_setup(&["Hide in Plain Sight", "Gray Ogre"]);
        let top = pin_library_top(
            &mut s,
            0,
            &["Gray Ogre", "Forest", "Island", "Swamp", "Mountain"],
        );
        s.set_player_mana_pool(0, "3G");
        let spell = force_new_card_in_hand(&mut s, 0, "Hide in Plain Sight");
        let library = s.zone_size(0, ZoneType::Library);
        let battlefield = s.zone_size(0, ZoneType::Battlefield);
        cast_card(&mut s, spell);
        resolve_top(&mut s);
        select_card(&mut s, top[0]);
        select_card(&mut s, top[3]);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Battlefield), battlefield + 2);
        assert_eq!(s.zone_size(0, ZoneType::Library), library - 2);
        for card in [top[0], top[3]] {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
            assert!(s.game().state[now(&s, card)].is_face_down());
        }
        let library_cards = s
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Library, managym::state::game_object::PlayerId(0))
            .to_vec();
        let bottom: Vec<_> = library_cards.iter().take(3).copied().collect();
        for card in [top[1], top[2], top[4]] {
            assert!(bottom.contains(&now(&s, card)));
        }
    }

    /// They Went This Way fetches a basic tapped, then investigates; declining
    /// the search still investigates.
    #[test]
    fn they_went_this_way_fetches_tapped_and_investigates() {
        let mut s = five_color_setup(&["They Went This Way"]);
        let lands = s.zone_size(0, ZoneType::Battlefield);
        s.set_player_mana_pool(0, "2G");
        let spell = force_new_card_in_hand(&mut s, 0, "They Went This Way");
        cast_card(&mut s, spell);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        crate::support::play::choose(&mut s, |a| {
            matches!(a, managym::agent::action::Action::SelectCard { .. })
        });
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Battlefield), lands + 2);
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    }

    /// Torch the Witness deals twice X: investigate only on excess damage.
    #[test]
    fn torch_the_witness_investigates_only_on_excess_damage() {
        for (x, clues) in [(1, 0), (2, 1), (3, 1)] {
            let mut s = five_color_setup(&["Torch the Witness", "Gray Ogre"]);
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre"); // 2/2
            s.set_player_mana_pool(0, &format!("{x}R"));
            let spell = force_new_card_in_hand(&mut s, 0, "Torch the Witness");
            cast_card(&mut s, spell);
            choose_mode(&mut s, x);
            assert!(s.choose_target(Target::Permanent(ogre)));
            settle(&mut s);
            assert_eq!(
                s.battlefield_permanents_named(0, "Clue Token").len(),
                clues,
                "X = {x}"
            );
        }
    }

    #[test]
    fn suspicious_detonation_costs_three_less_after_an_artifact_sacrifice() {
        for (sacrificed, mana) in [(0, "4R"), (1, "1R")] {
            let mut s = five_color_setup(&["Suspicious Detonation", "Craw Wurm"]);
            let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
            s.game_mut().state.turn.history[0].artifacts_sacrificed = sacrificed;
            s.set_player_mana_pool(0, mana);
            let spell = force_new_card_in_hand(&mut s, 0, "Suspicious Detonation");
            cast_card(&mut s, spell);
            assert!(s.choose_target(Target::Permanent(wurm)));
            settle(&mut s);
            assert!(s.game().state.permanents[wurm].is_none());
        }
    }

    /// Treacherous Greed needs a creature that dealt damage this turn.
    #[test]
    fn treacherous_greed_requires_a_creature_that_dealt_damage() {
        let mut s = five_color_setup(&["Treacherous Greed", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "1WB");
        let spell = force_new_card_in_hand(&mut s, 0, "Treacherous Greed");
        assert!(!crate::support::play::castable(&mut s, spell));
    }

    /// Treacherous Greed sacrifices a creature that dealt damage, then draws
    /// three and drains three.
    #[test]
    fn treacherous_greed_sacrifices_a_damage_dealer_and_drains() {
        let mut s = five_color_setup(&[
            "Treacherous Greed",
            "Gray Ogre",
            "Craw Wurm",
            "Rocky Rebuke",
        ]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        s.set_player_mana_pool(0, "1G");
        let bite = force_new_card_in_hand(&mut s, 0, "Rocky Rebuke");
        cast_card(&mut s, bite);
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(wurm)));
        settle(&mut s);
        let hand = s.zone_size(0, ZoneType::Hand);
        s.set_player_mana_pool(0, "1WB");
        let spell = force_new_card_in_hand(&mut s, 0, "Treacherous Greed");
        cast_card(&mut s, spell);
        crate::support::play::choose(&mut s, |_| true);
        settle(&mut s);
        assert!(s.game().state.permanents[ogre].is_none(), "ogre sacrificed");
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 3);
        s.assert_life(0, 23);
        s.assert_life(1, 17);
    }

    /// Soul Search exiles the chosen nonland card; a 1-or-less mana value
    /// makes a Spirit, a larger one does not.
    #[test]
    fn soul_search_makes_a_spirit_only_for_mana_value_one_or_less() {
        // Living End has no mana cost, so its mana value is 0 (ruling c757b0188d08).
        for (card, spirits) in [("Giant Growth", 1), ("Living End", 1), ("Gray Ogre", 0)] {
            let mut s = five_color_setup(&["Soul Search", card]);
            s.set_player_mana_pool(0, "WB");
            let target = crate::support::game::force_new_card_in_hand(&mut s, 1, card);
            let spell = force_new_card_in_hand(&mut s, 0, "Soul Search");
            cast_card(&mut s, spell);
            crate::support::play::target_opponent(&mut s);
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            crate::support::play::select_card(&mut s, target);
            settle(&mut s);
            assert_eq!(zone_of(&s, target), Some(ZoneType::Exile), "{card}");
            assert_eq!(
                s.battlefield_permanents_named(0, "Spirit Token").len(),
                spirits,
                "{card}"
            );
        }
    }

    /// Cerebral Confiscation's first mode makes the opponent discard two.
    #[test]
    fn cerebral_confiscation_discard_two_mode() {
        let mut s = five_color_setup(&["Cerebral Confiscation", "Gray Ogre"]);
        s.set_player_mana_pool(0, "2B");
        for _ in 0..3 {
            force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        }
        let before = s.zone_size(1, ZoneType::Hand);
        let spell = force_new_card_in_hand(&mut s, 0, "Cerebral Confiscation");
        cast_card(&mut s, spell);
        choose_mode(&mut s, 0);
        crate::support::play::target_opponent(&mut s);
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Hand), before - 2);
    }

    /// Bite Down on Crime: collecting evidence 6 makes it cost {2} less; the
    /// creature gets +2/+0 and bites for its new power.
    #[test]
    fn bite_down_on_crime_with_evidence_costs_two_less_and_bites() {
        let mut s = five_color_setup(&[
            "Bite Down on Crime",
            "Gray Ogre",
            "Craw Wurm",
            "Serra Angel",
        ]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let wurm_card = crate::support::inspect::card_of(&s, wurm);
        let grave: Vec<_> = ["Serra Angel", "Gray Ogre"]
            .iter()
            .map(|name| plant_in_graveyard(&mut s, 0, name))
            .collect();
        s.set_player_mana_pool(0, "1G");
        let spell = force_new_card_in_hand(&mut s, 0, "Bite Down on Crime");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(wurm)));
        for &card in &grave {
            crate::support::play::select_card(&mut s, card);
        }
        settle(&mut s);
        // 2 + 2 = 4 damage kills the 6/4.
        assert_ne!(zone_of(&s, wurm_card), Some(ZoneType::Battlefield));
    }

    /// Without evidence Bite Down on Crime still costs {3}{G}.
    #[test]
    fn bite_down_on_crime_without_evidence_is_not_castable_for_two() {
        let mut s = five_color_setup(&["Bite Down on Crime", "Gray Ogre", "Craw Wurm"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Craw Wurm");
        s.set_player_mana_pool(0, "1G");
        let spell = force_new_card_in_hand(&mut s, 0, "Bite Down on Crime");
        assert!(!crate::support::play::castable(&mut s, spell));
    }

    /// Break Out puts a cheap revealed creature onto the battlefield with
    /// haste, and a costly one into hand; the rest go to the bottom.
    #[test]
    fn break_out_cheap_creature_enters_hasty_and_costly_goes_to_hand() {
        use crate::support::game::pin_top;
        use crate::support::play::select_card;
        for (card, on_battlefield) in [("Savannah Lions", true), ("Hill Giant", false)] {
            let mut s = five_color_setup(&["Break Out", card]);
            let top = pin_top(
                &mut s,
                &[card, "Forest", "Forest", "Forest", "Forest", "Forest"],
            );
            s.set_player_mana_pool(0, "RG");
            let spell = force_new_card_in_hand(&mut s, 0, "Break Out");
            cast_card(&mut s, spell);
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            select_card(&mut s, top[0]);
            if on_battlefield {
                choose_mode(&mut s, 0);
            }
            settle(&mut s);
            let now = crate::support::inspect::now(&s, top[0]);
            let want = if on_battlefield {
                ZoneType::Battlefield
            } else {
                ZoneType::Hand
            };
            assert_eq!(zone_of(&s, now), Some(want), "{card}");
            for &rest in &top[1..] {
                let rest = crate::support::inspect::now(&s, rest);
                assert_eq!(zone_of(&s, rest), Some(ZoneType::Library), "{card}");
            }
        }
    }

    /// Doppelgang makes X copies of each of X targets.
    #[test]
    fn doppelgang_makes_x_copies_of_each_of_x_targets() {
        let mut s = five_color_setup(&["Doppelgang", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        s.set_player_mana_pool(0, "6UG");
        let spell = force_new_card_in_hand(&mut s, 0, "Doppelgang");
        cast_card(&mut s, spell);
        choose_mode(&mut s, 2);
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 2);
        assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 2);
    }

    /// Extract a Confession: the opponent picks which creature to sacrifice,
    /// but with evidence collected it must be the greatest-power one.
    #[test]
    fn extract_a_confession_evidence_forces_the_greatest_power_sacrifice() {
        use crate::support::play::{choose, pay_rest, select_card};
        use managym::agent::action::Action;
        for evidence in [false, true] {
            let mut s = five_color_setup(&[
                "Extract a Confession",
                "Gray Ogre",
                "Craw Wurm",
                "Serra Angel",
            ]);
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
            let ogre_card = crate::support::inspect::card_of(&s, ogre);
            let wurm_card = crate::support::inspect::card_of(&s, wurm);
            let grave: Vec<_> = ["Serra Angel", "Gray Ogre"]
                .iter()
                .map(|name| plant_in_graveyard(&mut s, 0, name))
                .collect();
            s.set_player_mana_pool(0, "1B");
            let spell = force_new_card_in_hand(&mut s, 0, "Extract a Confession");
            cast_card(&mut s, spell);
            choose(&mut s, |a| match a {
                Action::PayCost { .. } => evidence,
                Action::Decline { .. } => !evidence,
                _ => false,
            });
            if evidence && s.action_space().kind != ActionSpaceKind::PayOrNot {
                for &card in &grave {
                    select_card(&mut s, card);
                }
            }
            pay_rest(&mut s);
            crate::support::play::resolve_top(&mut s);
            if !evidence {
                // The opponent chooses; take the small one.
                select_card(&mut s, ogre_card);
            }
            settle(&mut s);
            let (gone, kept) = if evidence {
                (wurm_card, ogre_card)
            } else {
                (ogre_card, wurm_card)
            };
            assert_ne!(
                zone_of(&s, gone),
                Some(ZoneType::Battlefield),
                "evidence {evidence}"
            );
            assert_eq!(
                zone_of(&s, kept),
                Some(ZoneType::Battlefield),
                "evidence {evidence}"
            );
        }
    }

    /// Relive the Past returns an artifact, a land and a non-Aura enchantment
    /// as 5/5 Elemental creatures in addition to their other types.
    #[test]
    fn relive_the_past_returns_three_cards_as_five_five_elementals() {
        let mut s = five_color_setup(&["Relive the Past", "Sol Ring", "Forest", "Fastbond"]);
        let artifact = plant_in_graveyard(&mut s, 0, "Sol Ring");
        let land = plant_in_graveyard(&mut s, 0, "Forest");
        let enchantment = plant_in_graveyard(&mut s, 0, "Fastbond");
        s.set_player_mana_pool(0, "5WG");
        let spell = force_new_card_in_hand(&mut s, 0, "Relive the Past");
        cast_card(&mut s, spell);
        for card in [artifact, land, enchantment] {
            assert!(s.choose_target(Target::GraveyardCard(card)));
        }
        settle(&mut s);
        for name in ["Sol Ring", "Forest", "Fastbond"] {
            let id = s.battlefield_permanents_named(0, name)[0];
            let c = s.game().characteristics(id);
            assert!(c.has_subtype("Elemental"), "{name}");
            assert_eq!((c.power, c.toughness), (5, 5), "{name}");
        }
    }

    /// Slime Against Humanity counts your own Slime copies in graveyard and
    /// exile (not the opponent's, not itself while resolving).
    #[test]
    fn slime_against_humanity_counts_only_your_slimes_in_graveyard_and_exile() {
        use crate::support::game::move_card;
        let mut s = five_color_setup(&["Slime Against Humanity"]);
        plant_in_graveyard(&mut s, 0, "Slime Against Humanity");
        let other = plant_in_graveyard(&mut s, 0, "Slime Against Humanity");
        move_card(&mut s, other, ZoneType::Exile);
        plant_in_graveyard(&mut s, 1, "Slime Against Humanity");
        s.set_player_mana_pool(0, "2G");
        let spell = force_new_card_in_hand(&mut s, 0, "Slime Against Humanity");
        cast_card(&mut s, spell);
        settle(&mut s);
        let ooze = s.battlefield_permanents_named(0, "Ooze Token")[0];
        // 2 + two own copies; the opponent's copy and the resolving spell don't count.
        assert_eq!(crate::support::inspect::counters(&s, ooze), 4);
    }

    /// A face-down exiled card has no characteristics, so it is not a Slime
    /// Against Humanity and does not count toward X (ruling c2c6791cb8a0).
    #[test]
    fn slime_against_humanity_ignores_a_face_down_exiled_slime() {
        use crate::support::game::move_card;
        let mut s = five_color_setup(&["Slime Against Humanity"]);
        let hidden = plant_in_graveyard(&mut s, 0, "Slime Against Humanity");
        let hidden = move_card(&mut s, hidden, ZoneType::Exile);
        s.game_mut().state[hidden]
            .turn_face_down(managym::state::card::PrintedCharacteristics::face_down().clone());
        s.set_player_mana_pool(0, "2G");
        let spell = force_new_card_in_hand(&mut s, 0, "Slime Against Humanity");
        cast_card(&mut s, spell);
        settle(&mut s);
        let ooze = s.battlefield_permanents_named(0, "Ooze Token")[0];
        assert_eq!(crate::support::inspect::counters(&s, ooze), 2);
    }

    /// A Constructed deck may hold more than four Slime Against Humanity
    /// (ruling abcfc86b3b6f); the format's other limits still apply.
    #[test]
    fn slime_against_humanity_is_admitted_in_any_number_in_constructed() {
        use managym::{format::constructed::Constructed, state::deck::Deck};
        let name = "Slime Against Humanity".to_owned();
        let format =
            Constructed::new(std::slice::from_ref(&name), 60, 4, Some(15), &[], true).unwrap();
        let deck = Deck::new(
            [(name, 6), ("Island".into(), 54)].into(),
            Default::default(),
        );
        assert_eq!(format.issues(&deck), [], "6 copies admitted");
    }

    /// Cease exiles up to two cards from a single graveyard, then the target
    /// player gains 2 life and draws a card.
    #[test]
    fn cease_exiles_from_one_graveyard_and_helps_a_player() {
        use crate::support::{inspect::hand, play::choose};
        use managym::state::game_object::PlayerId;
        let mut s = five_color_setup(&["Cease // Desist", "Gray Ogre"]);
        let mine = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let theirs = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        let spell = force_new_card_in_hand(&mut s, 0, "Cease // Desist");
        s.set_player_mana_pool(0, "1B");
        let (life, cards) = (s.life(0), hand(&s, 0).len());
        cast_profile(&mut s, spell, SpellProfile::SplitLeft);
        assert!(s.choose_target(Target::GraveyardCard(mine)));
        assert!(!s.choose_target(Target::GraveyardCard(theirs)));
        choose(&mut s, |a| {
            matches!(
                a,
                managym::agent::action::Action::ChooseTarget {
                    target: Target::Player(PlayerId(0)),
                    ..
                }
            )
        });
        settle(&mut s);
        assert_eq!(zone_of(&s, mine), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, theirs), Some(ZoneType::Graveyard));
        assert_eq!(s.life(0), life + 2);
        assert_eq!(hand(&s, 0).len(), cards, "the spell left, one card drawn");
    }

    /// Desist destroys every artifact and enchantment, both players'.
    #[test]
    fn desist_destroys_artifacts_and_enchantments_of_both_players() {
        use crate::support::inspect::card_of;
        let mut s = five_color_setup(&["Cease // Desist", "Sol Ring", "Gray Ogre"]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let (ring_card, ogre_card) = (card_of(&s, ring), card_of(&s, ogre));
        let spell = force_new_card_in_hand(&mut s, 0, "Cease // Desist");
        s.set_player_mana_pool(0, "4GG");
        cast_profile(&mut s, spell, SpellProfile::SplitRight);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, ring_card), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
    }

    /// Flotsam mills three and investigates.
    #[test]
    fn flotsam_mills_three_and_investigates() {
        let mut s = five_color_setup(&["Flotsam // Jetsam"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Flotsam // Jetsam");
        s.set_player_mana_pool(0, "1G");
        let graveyard = s.zone_size(0, ZoneType::Graveyard);
        cast_profile(&mut s, spell, SpellProfile::SplitLeft);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), graveyard + 4);
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    }

    /// Jetsam mills the opponent three, then casts a spell from their
    /// graveyard for free; a permanent spell stays on the battlefield.
    #[test]
    fn jetsam_mills_then_casts_from_the_opponents_graveyard() {
        let mut s = five_color_setup(&["Flotsam // Jetsam"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Flotsam // Jetsam");
        s.set_player_mana_pool(0, "4UU");
        let graveyard = s.zone_size(1, ZoneType::Graveyard);
        cast_profile(&mut s, spell, SpellProfile::SplitRight);
        resolve_top(&mut s);
        assert!(s.zone_size(1, ZoneType::Graveyard) >= graveyard + 3);
    }

    /// Fuss puts a counter on each attacking creature, not on the others.
    #[test]
    fn fuss_counts_only_attackers() {
        use crate::support::{
            game::clear_summoning_sickness,
            inspect::{card_of, counters},
            play::attack_with,
        };
        let mut s = five_color_setup(&["Cease // Desist", "Fuss // Bother", "Gray Ogre"]);
        let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, attacker);
        let _ = card_of(&s, attacker);
        let spell = force_new_card_in_hand(&mut s, 0, "Fuss // Bother");
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with(&mut s, attacker);
        s.set_player_mana_pool(0, "2R");
        cast_profile(&mut s, spell, SpellProfile::SplitLeft);
        resolve_top(&mut s);
        assert_eq!(counters(&s, attacker), 1);
    }

    /// Bother makes three flying Thopters, then surveils 2.
    #[test]
    fn bother_creates_three_thopters_and_surveils() {
        let mut s = five_color_setup(&["Fuss // Bother"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Fuss // Bother");
        s.set_player_mana_pool(0, "4WW");
        cast_profile(&mut s, spell, SpellProfile::SplitRight);
        resolve_top(&mut s);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        assert_eq!(s.battlefield_permanents_named(0, "Thopter Token").len(), 3);
    }

    /// Push destroys a tapped creature.
    #[test]
    fn push_destroys_a_tapped_creature() {
        use crate::support::inspect::card_of;
        let mut s = five_color_setup(&["Push // Pull", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = card_of(&s, ogre);
        s.game_mut().state.permanents[ogre].as_mut().unwrap().tap();
        let spell = force_new_card_in_hand(&mut s, 0, "Push // Pull");
        s.set_player_mana_pool(0, "1W");
        cast_profile(&mut s, spell, SpellProfile::SplitLeft);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }

    /// Deadly Complication destroys a creature and/or counters and unsuspects
    /// a suspected creature you control.
    #[test]
    fn deadly_complication_does_both_modes() {
        use crate::support::inspect::{card_of, counters};
        let mut s = five_color_setup(&[
            "J. Jonah Jameson",
            "Gray Ogre",
            "Glint-Sleeve Siphoner",
            "Deadly Complication",
        ]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let victim = s.force_permanent_on_battlefield(1, "Glint-Sleeve Siphoner");
        let victim_card = card_of(&s, victim);
        super::jonah_suspects(&mut s, mine);
        assert!(super::suspected(&s, mine));
        let spell = force_new_card_in_hand(&mut s, 0, "Deadly Complication");
        s.set_player_mana_pool(0, "1BR");
        cast_card(&mut s, spell);
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(victim)));
        assert!(s.choose_target(Target::Permanent(mine)));
        crate::support::play::settle_answering_may(&mut s, true);
        assert_eq!(zone_of(&s, victim_card), Some(ZoneType::Graveyard));
        assert_eq!(counters(&s, mine), 1);
        assert!(!super::suspected(&s, mine));
    }

    /// Hustle forces the target creature to attack this turn.
    #[test]
    fn hustle_forces_the_creature_to_attack() {
        use crate::support::{game::clear_summoning_sickness, play::attack_requirements};
        let mut s = five_color_setup(&["Hustle // Bustle", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        let spell = force_new_card_in_hand(&mut s, 0, "Hustle // Bustle");
        s.set_player_mana_pool(0, "U");
        cast_profile(&mut s, spell, SpellProfile::SplitLeft);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_top(&mut s);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        let (forced, optional) = attack_requirements(&mut s);
        assert_eq!((forced, optional), (vec![ogre], vec![]));
    }

    /// Bustle gives your creatures +2/+2 and trample.
    #[test]
    fn bustle_pumps_and_grants_trample() {
        use crate::support::inspect::{keywords, pt_modifications};
        use managym::state::card::Keyword;
        let mut s = five_color_setup(&["Hustle // Bustle", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let spell = force_new_card_in_hand(&mut s, 0, "Hustle // Bustle");
        s.set_player_mana_pool(0, "4RR");
        cast_profile(&mut s, spell, SpellProfile::SplitRight);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(pt_modifications(&s, ogre), (2, 2));
        assert!(keywords(&s, ogre).has(Keyword::Trample));
        assert_eq!(pt_modifications(&s, theirs), (0, 0));
        assert!(!keywords(&s, theirs).has(Keyword::Trample));
    }

    /// Bustle may turn a cloaked creature you control face up for free;
    /// declining leaves it face down.
    #[test]
    fn bustle_turns_a_cloaked_creature_face_up_or_declines() {
        use crate::support::{
            game::pin_top,
            inspect::now,
            play::{cast, choose, select_card},
        };
        use managym::{agent::action::Action, state::player::ManaPayment};
        for turn_up in [true, false] {
            let mut s = five_color_setup(&["Cryptic Coat", "Hustle // Bustle", "Gray Ogre"]);
            s.game_mut().mana_payment[0] = ManaPayment::Auto;
            let card = pin_top(&mut s, &["Gray Ogre"])[0];
            cast(&mut s, "Cryptic Coat");
            settle(&mut s);
            let object = now(&s, card);
            assert!(s.game().state[object].is_face_down());
            let spell = force_new_card_in_hand(&mut s, 0, "Hustle // Bustle");
            s.set_player_mana_pool(0, "4RR");
            s.game_mut().scenario_refresh_priority().unwrap();
            cast_profile(&mut s, spell, SpellProfile::SplitRight);
            resolve_top(&mut s);
            if turn_up {
                select_card(&mut s, object);
            } else {
                choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            }
            settle(&mut s);
            assert_eq!(!s.game().state[object].is_face_down(), turn_up);
        }
    }

    /// Anzrag's Rampage counts every artifact that went to a graveyard this
    /// turn, including one already sacrificed, and may put a creature card
    /// exiled this way onto the battlefield with haste.
    #[test]
    fn anzrags_rampage_counts_artifacts_that_died_this_turn_and_cheats_a_creature() {
        use crate::support::{
            game::{move_card, pin_library_top},
            inspect::keywords,
            play::select_card,
        };
        use managym::state::card::Keyword;
        let mut s = five_color_setup(&["Anzrag's Rampage", "Sol Ring", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Sol Ring");
        let mine_card = s.game().permanent_object(mine).unwrap();
        s.force_permanent_on_battlefield(1, "Sol Ring");
        move_card(&mut s, mine_card, ZoneType::Graveyard);
        assert_eq!(s.game().state.turn.history[0].artifacts_died, 1);
        let top = pin_library_top(&mut s, 0, &["Gray Ogre", "Forest", "Island"]);
        s.set_player_mana_pool(0, "3RR");
        let spell = force_new_card_in_hand(&mut s, 0, "Anzrag's Rampage");
        cast_card(&mut s, spell);
        resolve_top(&mut s);
        // One earlier death plus the opponent's Sol Ring: X = 2.
        select_card(&mut s, top[0]);
        settle(&mut s);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, top[2]), Some(ZoneType::Library));
        let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
        assert!(keywords(&s, ogre).has(Keyword::Haste));
        s.advance_to_active_step(0, managym::flow::turn::StepKind::End);
        settle(&mut s);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Hand));
    }

    /// Macabre Reconstruction costs {2} less once a creature card, but not a
    /// creature token or a noncreature card, went to your graveyard.
    #[test]
    fn macabre_reconstruction_discounts_only_for_a_creature_card() {
        use crate::support::{
            game::move_card,
            play::{castable, castable_with_pool},
        };
        let mut s = five_color_setup(&["Macabre Reconstruction", "Gray Ogre", "Forest"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Macabre Reconstruction");
        assert!(!castable_with_pool(&mut s, "1B", spell));
        let forest = s.force_permanent_on_battlefield(1, "Forest");
        let forest_card = s.game().permanent_object(forest).unwrap();
        move_card(&mut s, forest_card, ZoneType::Graveyard);
        s.set_player_mana_pool(0, "1B");
        assert!(
            !castable(&mut s, spell),
            "a land card is not a creature card"
        );
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ogre_card = s.game().permanent_object(ogre).unwrap();
        move_card(&mut s, ogre_card, ZoneType::Graveyard);
        assert_eq!(
            s.game().state.turn.history[0].creature_cards_put_into_graveyard,
            1
        );
        assert!(castable_with_pool(&mut s, "1B", spell));
    }

    /// A creature token dying and an opponent's creature card reaching their
    /// own graveyard are not "a creature card put into your graveyard".
    #[test]
    fn macabre_reconstruction_ignores_tokens_and_opponents_creature_cards() {
        use crate::support::{
            game::move_card,
            play::{castable, castable_with_pool},
        };
        let mut s = five_color_setup(&["Macabre Reconstruction", "Gray Ogre"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Macabre Reconstruction");
        let token = s
            .game_mut()
            .create_token("token.ally", managym::state::game_object::PlayerId(0))
            .unwrap();
        let token_obj = s.game().permanent_object(token).unwrap();
        move_card(&mut s, token_obj, ZoneType::Graveyard);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre_card = s.game().permanent_object(ogre).unwrap();
        move_card(&mut s, ogre_card, ZoneType::Graveyard);
        assert_eq!(
            s.game().state.turn.history[0].creature_cards_put_into_graveyard,
            0
        );
        s.set_player_mana_pool(0, "1B");
        assert!(!castable(&mut s, spell));
        assert!(!castable_with_pool(&mut s, "1B", spell));
    }

    #[test]
    fn no_witnesses_investigates_for_each_player_with_the_most_creatures() {
        for (creatures, clues) in [
            ([0, 0], [1, 1]),
            ([1, 1], [1, 1]),
            ([1, 2], [0, 1]),
            ([2, 1], [1, 0]),
        ] {
            let mut s = five_color_setup(&["No Witnesses", "Gray Ogre"]);
            for (player, count) in creatures.into_iter().enumerate() {
                for _ in 0..count {
                    s.force_permanent_on_battlefield(player, "Gray Ogre");
                }
            }
            let spell = force_new_card_in_hand(&mut s, 0, "No Witnesses");
            s.set_player_mana_pool(0, "2WW");
            cast_card(&mut s, spell);
            resolve_top(&mut s);
            settle(&mut s);
            for (player, expected) in clues.into_iter().enumerate() {
                assert_eq!(
                    s.battlefield_permanents_named(player, "Clue Token").len(),
                    expected,
                    "creatures {creatures:?}, player {player}"
                );
                assert!(s
                    .battlefield_permanents_named(player, "Gray Ogre")
                    .is_empty());
            }
        }
    }

    /// Pull puts up to two creature cards from one graveyard onto the
    /// battlefield under your control with haste and sacrifices them at the
    /// next end step; cards from two graveyards cannot be targeted together.
    #[test]
    fn pull_reanimates_from_one_graveyard_with_haste_and_sacrifices_them() {
        let mut s = five_color_setup(&["Push // Pull", "Gray Ogre", "Craw Wurm"]);
        let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        let wurm = plant_in_graveyard(&mut s, 1, "Craw Wurm");
        let mine = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let spell = force_new_card_in_hand(&mut s, 0, "Push // Pull");
        s.set_player_mana_pool(0, "4BB");
        cast_profile(&mut s, spell, SpellProfile::SplitRight);
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        assert!(
            !s.choose_target(Target::GraveyardCard(mine)),
            "a second graveyard is not offered"
        );
        assert!(s.choose_target(Target::GraveyardCard(wurm)));
        settle(&mut s);
        let back = s.battlefield_permanents_named(0, "Craw Wurm")[0];
        assert!(
            crate::support::inspect::keywords(&s, back).has(managym::state::card::Keyword::Haste)
        );
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Craw Wurm").len(), 0);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 0);
        let _ = pass_until;
    }

    /// Cerebral Confiscation's second mode reveals the hand, and the chooser
    /// picks a nonland card for the opponent to discard.
    #[test]
    fn cerebral_confiscation_reveal_mode_discards_a_chosen_nonland_card() {
        let mut s = five_color_setup(&["Cerebral Confiscation", "Gray Ogre", "Forest"]);
        s.set_player_mana_pool(0, "2B");
        crate::support::game::clear_hand(&mut s, 1);
        let land = crate::support::game::force_new_card_in_hand(&mut s, 1, "Forest");
        let ogre = crate::support::game::force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        let spell = force_new_card_in_hand(&mut s, 0, "Cerebral Confiscation");
        cast_card(&mut s, spell);
        choose_mode(&mut s, 1);
        crate::support::play::target_opponent(&mut s);
        resolve_top(&mut s);
        crate::support::play::select_card(&mut s, ogre);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, land), Some(ZoneType::Hand));
    }

    /// Call a Surprise Witness puts a flying counter on the returned creature
    /// and cannot target a creature card with mana value 4.
    #[test]
    fn call_a_surprise_witness_returns_a_flying_spirit_and_rejects_mana_value_four() {
        let mut s = five_color_setup(&[
            "Call a Surprise Witness",
            "Gray Ogre",
            "Hill Giant",
            "Serra Angel",
        ]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        let big = plant_in_graveyard(&mut s, 0, "Serra Angel");
        s.set_player_mana_pool(0, "1W");
        let spell = force_new_card_in_hand(&mut s, 0, "Call a Surprise Witness");
        cast_card(&mut s, spell);
        assert!(!s.choose_target(Target::GraveyardCard(giant)));
        assert!(!s.choose_target(Target::GraveyardCard(big)));
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        settle(&mut s);
        let back = s.battlefield_permanents_named(0, "Gray Ogre")[0];
        assert_eq!(crate::support::inspect::counters(&s, back), 0);
        assert!(s.game().characteristics(back).has_subtype("Spirit"));
        assert!(
            crate::support::inspect::keywords(&s, back).has(managym::state::card::Keyword::Flying)
        );
    }

    /// Macabre Reconstruction returns up to two creature cards to hand.
    #[test]
    fn macabre_reconstruction_returns_two_creature_cards_to_hand() {
        let mut s = five_color_setup(&["Macabre Reconstruction", "Gray Ogre", "Craw Wurm"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let wurm = plant_in_graveyard(&mut s, 0, "Craw Wurm");
        s.set_player_mana_pool(0, "3B");
        let spell = force_new_card_in_hand(&mut s, 0, "Macabre Reconstruction");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        assert!(s.choose_target(Target::GraveyardCard(wurm)));
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, wurm), Some(ZoneType::Hand));
    }

    /// Hide in Plain Sight shows the opponent two face-down permanents, and a
    /// library of one or zero cards cloaks what is there.
    #[test]
    fn hide_in_plain_sight_is_face_down_to_the_opponent_and_survives_short_libraries() {
        use crate::support::{game::pin_library_top, inspect::now, play::select_card};
        use managym::agent::observation::Observation;
        use managym::state::game_object::PlayerId;
        let mut s = five_color_setup(&["Hide in Plain Sight", "Gray Ogre"]);
        let top = pin_library_top(
            &mut s,
            0,
            &["Gray Ogre", "Forest", "Island", "Swamp", "Mountain"],
        );
        s.set_player_mana_pool(0, "3G");
        let spell = force_new_card_in_hand(&mut s, 0, "Hide in Plain Sight");
        cast_card(&mut s, spell);
        resolve_top(&mut s);
        select_card(&mut s, top[0]);
        select_card(&mut s, top[3]);
        settle(&mut s);
        let opponent = Observation::for_player(s.game(), PlayerId(1));
        let hidden = opponent
            .opponent_permanents
            .iter()
            .filter(|p| p.face_down)
            .count();
        assert_eq!(hidden, 2);
        for p in opponent.opponent_permanents.iter().filter(|p| p.face_down) {
            assert_eq!(p.registry_key, -1);
            assert!(p.characteristics.name.is_empty());
            assert_eq!(p.characteristics.mana_cost.mana_value, 0);
        }

        for remaining in [1usize, 0] {
            let mut s = five_color_setup(&["Hide in Plain Sight", "Gray Ogre"]);
            let spell = force_new_card_in_hand(&mut s, 0, "Hide in Plain Sight");
            let ids = s
                .game()
                .state
                .zones
                .zone_objects(ZoneType::Library, PlayerId(0))
                .to_vec();
            for id in ids.iter().skip(remaining) {
                crate::support::game::move_card(&mut s, *id, ZoneType::Graveyard);
            }
            assert_eq!(s.zone_size(0, ZoneType::Library), remaining);
            s.set_player_mana_pool(0, "3G");
            let before = s.zone_size(0, ZoneType::Battlefield);
            cast_card(&mut s, spell);
            settle(&mut s);
            assert_eq!(s.zone_size(0, ZoneType::Battlefield), before + remaining);
            let _ = now;
        }
    }

    /// Declining the optional "no longer suspected" leaves the creature
    /// suspected but still adds the counter.
    #[test]
    fn deadly_complication_declining_keeps_the_creature_suspected() {
        use crate::support::inspect::{card_of, counters};
        let mut s = five_color_setup(&["J. Jonah Jameson", "Gray Ogre", "Deadly Complication"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let _ = card_of;
        super::jonah_suspects(&mut s, mine);
        let spell = force_new_card_in_hand(&mut s, 0, "Deadly Complication");
        s.set_player_mana_pool(0, "1BR");
        cast_card(&mut s, spell);
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(mine)));
        crate::support::play::settle_answering_may(&mut s, false);
        assert_eq!(counters(&s, mine), 1);
        assert!(super::suspected(&s, mine));
    }

    /// Urgent Necropsy: evidence X is the targets' total mana value, fixed
    /// once targets are chosen (CR 601.2c, f); a target the graveyard cannot
    /// cover is not offered.
    #[test]
    fn urgent_necropsy_collects_evidence_equal_to_the_targets_mana_value() {
        let mut s = five_color_setup(&["Urgent Necropsy", "Gray Ogre", "Serra Angel"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre_card = crate::support::inspect::card_of(&s, ogre);
        let angel = plant_in_graveyard(&mut s, 0, "Serra Angel");
        s.set_player_mana_pool(0, "2BG");
        let spell = force_new_card_in_hand(&mut s, 0, "Urgent Necropsy");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(ogre)));
        crate::support::play::select_card(&mut s, angel);
        settle(&mut s);
        let angel = crate::support::inspect::now(&s, angel);
        assert_eq!(zone_of(&s, angel), Some(ZoneType::Exile));
        assert_ne!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
    }

    #[test]
    fn urgent_necropsy_prices_equal_mana_values_with_and_without_a_life_tax() {
        use crate::support::inspect::offered_targets;
        use managym::state::game_object::PlayerId;

        for other in ["Cloudblazer", "Terror of the Peaks"] {
            let mut s = five_color_setup(&["Urgent Necropsy", "Serra Angel", other, "Craw Wurm"]);
            let angel = s.force_permanent_on_battlefield(1, "Serra Angel");
            let second = s.force_permanent_on_battlefield(1, other);
            s.force_permanent_on_battlefield(1, "Craw Wurm");
            let evidence = plant_in_graveyard(&mut s, 0, "Serra Angel");
            s.game_mut().scenario_set_life(PlayerId(0), 2);
            s.set_player_mana_pool(0, "2BG");
            let spell = force_new_card_in_hand(&mut s, 0, "Urgent Necropsy");
            cast_card(&mut s, spell);
            let mut expected = vec![Target::Permanent(angel)];
            if other == "Cloudblazer" {
                expected.push(Target::Permanent(second));
            }
            assert_eq!(offered_targets(&s), expected, "{other}");
            assert!(s.choose_target(Target::Permanent(angel)));
            crate::support::play::select_card(&mut s, evidence);
            settle(&mut s);
            s.assert_life(0, 2);
            assert_eq!(
                zone_of(&s, crate::support::inspect::now(&s, evidence)),
                Some(ZoneType::Exile)
            );
        }
    }

    #[test]
    fn urgent_necropsy_does_not_offer_a_target_the_graveyard_cannot_cover() {
        let mut s = five_color_setup(&["Urgent Necropsy", "Craw Wurm"]);
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        s.set_player_mana_pool(0, "2BG");
        let spell = force_new_card_in_hand(&mut s, 0, "Urgent Necropsy");
        cast_card(&mut s, spell);
        assert!(!s.choose_target(Target::Permanent(wurm)));
    }

    /// X is the total mana value of the chosen targets, so X = 0 with no
    /// targets collects no evidence and the spell resolves (CR 107.3a, 701.59a).
    #[test]
    fn urgent_necropsy_with_no_targets_collects_no_evidence() {
        use managym::agent::action::ActionType;
        let mut s = five_color_setup(&["Urgent Necropsy"]);
        s.set_player_mana_pool(0, "2BG");
        let spell = force_new_card_in_hand(&mut s, 0, "Urgent Necropsy");
        cast_card(&mut s, spell);
        for _ in 0..4 {
            if !s.take_action_by_type(ActionType::DeclineChoice) {
                break;
            }
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, spell), Some(ZoneType::Graveyard));
    }

    /// X = 0 with cards in the graveyard still collects nothing: no card is
    /// exiled and the spell resolves (CR 701.59a).
    #[test]
    fn urgent_necropsy_with_x_zero_leaves_a_nonempty_graveyard_alone() {
        use managym::agent::action::ActionType;
        let mut s = five_color_setup(&["Urgent Necropsy", "Serra Angel"]);
        let angel = plant_in_graveyard(&mut s, 0, "Serra Angel");
        s.set_player_mana_pool(0, "2BG");
        let spell = force_new_card_in_hand(&mut s, 0, "Urgent Necropsy");
        cast_card(&mut s, spell);
        // X = 0: no card is needed, so the evidence is paid with nothing selected.
        assert!(s.take_action_by_type(ActionType::PayCost));
        settle(&mut s);
        assert_eq!(zone_of(&s, spell), Some(ZoneType::Graveyard));
        let angel = crate::support::inspect::now(&s, angel);
        assert_eq!(zone_of(&s, angel), Some(ZoneType::Graveyard));
    }

    /// CR 601.2f: X is locked in from the targets chosen at announcement; a
    /// graveyard card too small to cover it cannot pay the evidence, a large
    /// enough one can (ruling 34f1e6f7b65a).
    #[test]
    fn urgent_necropsy_locks_x_from_the_chosen_targets() {
        let mut s = five_color_setup(&[
            "Urgent Necropsy",
            "Gray Ogre",
            "Giant Growth",
            "Serra Angel",
        ]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre_card = crate::support::inspect::card_of(&s, ogre);
        let growth = plant_in_graveyard(&mut s, 0, "Giant Growth");
        let angel = plant_in_graveyard(&mut s, 0, "Serra Angel");
        s.set_player_mana_pool(0, "2BG");
        let spell = force_new_card_in_hand(&mut s, 0, "Urgent Necropsy");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(ogre)));
        crate::support::play::select_card(&mut s, growth);
        // Giant Growth alone (MV 1) is below X = 3: the evidence is still owed.
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
        crate::support::play::select_card(&mut s, angel);
        settle(&mut s);
        assert_ne!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
    }

    /// Every target is destroyed in one batch (CR 701.8a): an artifact
    /// creature and an enchantment both leave together.
    #[test]
    fn urgent_necropsy_destroys_all_targets_simultaneously() {
        let mut s = five_color_setup(&[
            "Urgent Necropsy",
            "Burnished Hart",
            "Pacifism",
            "Serra Angel",
        ]);
        let hart = s.force_permanent_on_battlefield(1, "Burnished Hart");
        let hart_card = crate::support::inspect::card_of(&s, hart);
        let aura = s.force_permanent_on_battlefield(1, "Pacifism");
        let aura_card = crate::support::inspect::card_of(&s, aura);
        let angel = plant_in_graveyard(&mut s, 0, "Serra Angel");
        s.set_player_mana_pool(0, "2BG");
        let spell = force_new_card_in_hand(&mut s, 0, "Urgent Necropsy");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(hart)));
        assert!(s.choose_target(Target::Permanent(hart)));
        assert!(s.choose_target(Target::Permanent(aura)));
        crate::support::play::select_card(&mut s, angel);
        settle(&mut s);
        assert_ne!(zone_of(&s, hart_card), Some(ZoneType::Battlefield));
        assert_ne!(zone_of(&s, aura_card), Some(ZoneType::Battlefield));
    }

    /// An artifact creature targeted by two clauses counts once toward the
    /// evidence total (CR 115.3), so a graveyard that covers it once suffices.
    #[test]
    fn urgent_necropsy_counts_an_overlapping_target_once() {
        let mut s = five_color_setup(&["Urgent Necropsy", "Burnished Hart", "Serra Angel"]);
        let hart = s.force_permanent_on_battlefield(1, "Burnished Hart");
        let hart_card = crate::support::inspect::card_of(&s, hart);
        let angel = plant_in_graveyard(&mut s, 0, "Serra Angel");
        s.set_player_mana_pool(0, "2BG");
        let spell = force_new_card_in_hand(&mut s, 0, "Urgent Necropsy");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(hart)));
        assert!(s.choose_target(Target::Permanent(hart)));
        crate::support::play::select_card(&mut s, angel);
        settle(&mut s);
        assert_ne!(zone_of(&s, hart_card), Some(ZoneType::Battlefield));
    }

    /// CR 608.2b: a spell whose only target became illegal does not resolve,
    /// so Unauthorized Exit's surveil never happens (ruling e90b4196b93e).
    #[test]
    fn unauthorized_exit_with_an_illegal_target_does_not_surveil() {
        let mut s = five_color_setup(&["Unauthorized Exit", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre_card = crate::support::inspect::card_of(&s, ogre);
        s.set_player_mana_pool(0, "1U");
        let spell = force_new_card_in_hand(&mut s, 0, "Unauthorized Exit");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(ogre)));
        crate::support::game::move_card(&mut s, ogre_card, ZoneType::Graveyard);
        let library = s.zone_size(0, ZoneType::Library);
        resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert_eq!(s.zone_size(0, ZoneType::Library), library);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
    }

    /// CR 608.2b: with either target illegal, Bite Down on Crime's creature
    /// deals no damage (ruling 1d24954c7cc4).
    #[test]
    fn bite_down_on_crime_deals_no_damage_when_a_target_is_illegal() {
        let mut s = five_color_setup(&[
            "Bite Down on Crime",
            "Gray Ogre",
            "Craw Wurm",
            "Serra Angel",
        ]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ogre_card = crate::support::inspect::card_of(&s, ogre);
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let grave: Vec<_> = ["Serra Angel", "Gray Ogre"]
            .iter()
            .map(|name| plant_in_graveyard(&mut s, 0, name))
            .collect();
        s.set_player_mana_pool(0, "1G");
        let spell = force_new_card_in_hand(&mut s, 0, "Bite Down on Crime");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(wurm)));
        for &card in &grave {
            crate::support::play::select_card(&mut s, card);
        }
        crate::support::game::move_card(&mut s, ogre_card, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(crate::support::inspect::permanent(&s, wurm).damage, 0);
    }

    /// Distinct English token names count once each: a second Plant token adds
    /// nothing, a differently named Ooze token does (rulings 8dd71da2dc0e,
    /// afe20a317d92).
    #[test]
    fn audience_with_trostani_counts_each_distinct_token_name_once() {
        let mut s = five_color_setup(&["Audience with Trostani", "Slime Against Humanity"]);
        let audience = |s: &mut crate::support::game::Scenario, plants: usize, draws: usize| {
            let hand = s.zone_size(0, ZoneType::Hand);
            s.set_player_mana_pool(0, "2G");
            let spell = force_new_card_in_hand(s, 0, "Audience with Trostani");
            cast_card(s, spell);
            settle(s);
            assert_eq!(
                s.battlefield_permanents_named(0, "Plant Token").len(),
                plants
            );
            assert_eq!(s.zone_size(0, ZoneType::Hand), hand + draws);
        };
        audience(&mut s, 1, 1);
        audience(&mut s, 2, 1);

        s.set_player_mana_pool(0, "2G");
        let slime = force_new_card_in_hand(&mut s, 0, "Slime Against Humanity");
        cast_card(&mut s, slime);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Ooze Token").len(), 1);
        audience(&mut s, 3, 2);
    }

    /// A tapped creature is not forced to attack by Hustle (ruling 2bfa7a4bff8c).
    #[test]
    fn hustle_does_not_force_a_tapped_creature_to_attack() {
        use crate::support::{game::clear_summoning_sickness, play::attack_requirements};
        let mut s = five_color_setup(&["Hustle // Bustle", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        let spell = force_new_card_in_hand(&mut s, 0, "Hustle // Bustle");
        s.set_player_mana_pool(0, "U");
        cast_profile(&mut s, spell, SpellProfile::SplitLeft);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_top(&mut s);
        crate::support::play::tap(&mut s, ogre);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        let (forced, optional) = attack_requirements(&mut s);
        assert_eq!((forced, optional), (vec![], vec![]));
    }

    /// Excess damage is measured against the damage still needed: a creature
    /// already carrying 2 damage is dealt excess by a 4-damage Torch, while a
    /// fresh one is dealt exactly lethal (ruling d6d4a85bf61c).
    #[test]
    fn torch_the_witness_counts_prior_damage_toward_excess() {
        let mut s = five_color_setup(&["Torch the Witness", "Craw Wurm"]);
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm"); // 6/4
        for (x, clues) in [(1, 0), (2, 1)] {
            s.set_player_mana_pool(0, &format!("{x}R"));
            let spell = force_new_card_in_hand(&mut s, 0, "Torch the Witness");
            cast_card(&mut s, spell);
            choose_mode(&mut s, x);
            assert!(s.choose_target(Target::Permanent(wurm)));
            settle(&mut s);
            assert_eq!(
                s.battlefield_permanents_named(0, "Clue Token").len(),
                clues,
                "X = {x}"
            );
        }
    }

    /// Suspicious Detonation can't be countered, including by ward: declining
    /// the ward payment still deals the damage (ruling e280d219939f).
    #[test]
    fn suspicious_detonation_ignores_ward() {
        use managym::agent::action::ActionType;
        let mut s = five_color_setup(&["Suspicious Detonation", "Tolarian Terror"]);
        let terror = s.force_permanent_on_battlefield(1, "Tolarian Terror");
        s.set_player_mana_pool(0, "4R");
        let spell = force_new_card_in_hand(&mut s, 0, "Suspicious Detonation");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(terror)));
        s.pass_priority();
        s.pass_priority();
        if s.action_space().kind == ActionSpaceKind::PayOrNot {
            assert!(s.take_action_by_type(ActionType::DeclineChoice));
            s.pass_priority();
            s.pass_priority();
        }
        assert_eq!(crate::support::inspect::permanent(&s, terror).damage, 4);
    }

    /// Doppelgang's copies take only the printed values: not tapped state or
    /// counters; enters-the-battlefield triggers fire for each token; a copy
    /// of a copy is what the first copied (rulings 50c738a0af27,
    /// 7d931a935f3f, 83e84614faf9).
    #[test]
    fn doppelgang_copies_printed_values_and_triggers_etb_for_each_token() {
        use crate::support::{
            game::set_counters,
            inspect::{counters, tapped},
        };
        use managym::state::permanent::CounterKind;
        let mut s = five_color_setup(&["Doppelgang", "Gray Ogre", "Novice Inspector"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
        crate::support::play::tap(&mut s, ogre);
        s.force_permanent_on_battlefield(1, "Novice Inspector");
        s.set_player_mana_pool(0, "6UG");
        let spell = force_new_card_in_hand(&mut s, 0, "Doppelgang");
        cast_card(&mut s, spell);
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        let copy = s.battlefield_permanents_named(0, "Gray Ogre")[0];
        assert!(!tapped(&s, copy));
        assert_eq!(counters(&s, copy), 0);
        assert_eq!(s.game().characteristics(copy).power, 2);

        // Copying a copy yields the original, and its ETB trigger fires.
        let inspector = s.battlefield_permanents_named(1, "Novice Inspector")[0];
        s.set_player_mana_pool(0, "6UG");
        let spell = force_new_card_in_hand(&mut s, 0, "Doppelgang");
        cast_card(&mut s, spell);
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(inspector)));
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Novice Inspector").len(),
            1
        );
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
        let token_copy = s.battlefield_permanents_named(0, "Novice Inspector")[0];
        s.set_player_mana_pool(0, "6UG");
        let spell = force_new_card_in_hand(&mut s, 0, "Doppelgang");
        cast_card(&mut s, spell);
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(token_copy)));
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Novice Inspector").len(),
            2
        );
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 2);
    }

    /// With evidence collected and two creatures tied for the greatest power,
    /// the opponent chooses which one to sacrifice (ruling f79d97b23d0a).
    #[test]
    fn extract_a_confession_lets_the_opponent_pick_among_tied_greatest_power() {
        use crate::support::play::{choose, pay_rest, select_card};
        use managym::agent::action::Action;
        let mut s = five_color_setup(&[
            "Extract a Confession",
            "Gray Ogre",
            "Runeclaw Bear",
            "Serra Angel",
        ]);
        let first = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let second = s.force_permanent_on_battlefield(1, "Runeclaw Bear");
        let smaller = s.force_permanent_on_battlefield(1, "Gray Ogre");
        crate::support::game::set_counters(
            &mut s,
            smaller,
            managym::state::permanent::CounterKind::MinusOneMinusOne,
            1,
        );
        let second_card = crate::support::inspect::card_of(&s, second);
        let grave: Vec<_> = ["Serra Angel", "Gray Ogre"]
            .iter()
            .map(|name| plant_in_graveyard(&mut s, 0, name))
            .collect();
        s.set_player_mana_pool(0, "1B");
        let spell = force_new_card_in_hand(&mut s, 0, "Extract a Confession");
        cast_card(&mut s, spell);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        if s.action_space().kind != ActionSpaceKind::PayOrNot {
            for &card in &grave {
                select_card(&mut s, card);
            }
        }
        pay_rest(&mut s);
        resolve_top(&mut s);
        // Only the two full-power Ogres are offered; take the second.
        select_card(&mut s, second_card);
        settle(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert_ne!(zone_of(&s, second_card), Some(ZoneType::Battlefield));
        assert!(s.game().state.permanents[first].is_some());
        assert!(s.game().state.permanents[smaller].is_some());
    }

    /// Anzrag's Rampage counts artifact tokens that went to a graveyard this
    /// turn, such as a Clue (ruling db230ee29d32).
    #[test]
    fn anzrags_rampage_counts_a_token_artifact_that_died_this_turn() {
        use crate::support::game::{move_card, pin_library_top};
        let mut s = five_color_setup(&["Anzrag's Rampage", "Novice Inspector"]);
        s.set_player_mana_pool(0, "W");
        let inspector = force_new_card_in_hand(&mut s, 0, "Novice Inspector");
        cast_card(&mut s, inspector);
        settle(&mut s);
        let clue = s.battlefield_permanents_named(0, "Clue Token")[0];
        let clue_card = s.game().permanent_object(clue).unwrap();
        move_card(&mut s, clue_card, ZoneType::Graveyard);
        assert_eq!(s.game().state.turn.history[0].artifacts_died, 1);
        let top = pin_library_top(&mut s, 0, &["Forest", "Island", "Swamp"]);
        s.set_player_mana_pool(0, "3RR");
        let spell = force_new_card_in_hand(&mut s, 0, "Anzrag's Rampage");
        cast_card(&mut s, spell);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
        assert_ne!(zone_of(&s, top[1]), Some(ZoneType::Exile));
    }

    /// An artifact creature returned by Relive the Past is a 5/5 Elemental in
    /// addition to its other types; an Equipment turned creature cannot
    /// attach; crewing a Vehicle leaves the 5/5 intact (rulings
    /// ae5c44e0c41b, 4913b82df76f, 080b0edc9a26).
    #[test]
    fn relive_the_past_returns_artifact_creatures_equipment_and_vehicles_as_five_five() {
        use crate::support::{
            inspect::{card_of, tapped},
            play::{activate, select_card},
        };
        let mut s = five_color_setup(&[
            "Relive the Past",
            "Burnished Hart",
            "Bonesplitter",
            "Smuggler's Copter",
            "Gray Ogre",
        ]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let hart = plant_in_graveyard(&mut s, 0, "Burnished Hart");
        let sword = plant_in_graveyard(&mut s, 0, "Bonesplitter");
        let copter = plant_in_graveyard(&mut s, 0, "Smuggler's Copter");
        for card in [hart, sword, copter] {
            s.set_player_mana_pool(0, "5WG");
            let spell = force_new_card_in_hand(&mut s, 0, "Relive the Past");
            cast_card(&mut s, spell);
            assert!(s.choose_target(Target::GraveyardCard(card)));
            settle(&mut s);
        }
        let hart = s.battlefield_permanents_named(0, "Burnished Hart")[0];
        let c = s.game().characteristics(hart);
        assert_eq!((c.power, c.toughness), (5, 5));
        assert!(c.has_subtype("Elemental") && c.has_subtype("Elk"));

        let sword = s.battlefield_permanents_named(0, "Bonesplitter")[0];
        assert!(s.game().characteristics(sword).is_creature());
        s.set_player_mana_pool(0, "1");
        activate(&mut s, sword, 0);
        let _ = s.choose_target(Target::Permanent(ogre));
        settle(&mut s);
        assert_eq!(s.game().characteristics(ogre).power, 2, "not attached");

        let copter = s.battlefield_permanents_named(0, "Smuggler's Copter")[0];
        activate(&mut s, copter, 0);
        let ogre_card = card_of(&s, ogre);
        select_card(&mut s, ogre_card);
        settle(&mut s);
        assert!(tapped(&s, ogre));
        assert_eq!(s.game().characteristics(copter).pt(), (5, 5));
    }

    /// Jetsam casts a spell from an opponent's graveyard during its own
    /// resolution without paying its mana cost, ignoring sorcery timing, but
    /// still pays the card's mandatory additional cost (rulings
    /// d265f5ae8361, 4fd0b52f5b63); the spell is exiled afterwards.
    #[test]
    fn jetsam_casts_an_instant_but_still_pays_its_additional_cost() {
        let mut s = five_color_setup(&[
            "Flotsam // Jetsam",
            "Treacherous Greed",
            "Gray Ogre",
            "Rocky Rebuke",
        ]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let _ = victim;
        s.set_player_mana_pool(0, "1G");
        let rebuke = force_new_card_in_hand(&mut s, 0, "Rocky Rebuke");
        cast_card(&mut s, rebuke);
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(victim)));
        settle(&mut s);
        let greed = plant_in_graveyard(&mut s, 1, "Treacherous Greed");
        let hand = s.zone_size(0, ZoneType::Hand);
        let spell = force_new_card_in_hand(&mut s, 0, "Flotsam // Jetsam");
        s.set_player_mana_pool(0, "4UU");
        cast_profile(&mut s, spell, SpellProfile::SplitRight);
        resolve_top(&mut s);
        crate::support::play::select_card(&mut s, greed);
        settle(&mut s);
        assert!(
            s.game().state.permanents[ogre].is_none(),
            "paid the sacrifice"
        );
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 3, "drew three");
        assert_eq!(zone_of(&s, greed), Some(ZoneType::Exile));
    }

    /// A sorcery cast during Jetsam's resolution ignores timing (ruling
    /// d265f5ae8361) while the stack is occupied by Jetsam itself.
    #[test]
    fn jetsam_casts_an_opponents_sorcery_during_resolution() {
        use crate::support::play::select_card;
        let mut s = five_color_setup(&["Flotsam // Jetsam", "Divination"]);
        let divination = plant_in_graveyard(&mut s, 1, "Divination");
        let hand = s.zone_size(0, ZoneType::Hand);
        let spell = force_new_card_in_hand(&mut s, 0, "Flotsam // Jetsam");
        s.set_player_mana_pool(0, "4UU");
        cast_profile(&mut s, spell, SpellProfile::SplitRight);
        resolve_top(&mut s);
        select_card(&mut s, divination);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2, "drew two");
        assert_eq!(zone_of(&s, divination), Some(ZoneType::Exile));
    }
    /// Soul Search reveals the hand and exiling a nonland card is mandatory
    /// (CR 701.20a); an all-land hand exiles nothing and makes no Spirit.
    #[test]
    fn soul_search_exile_is_mandatory_and_a_land_hand_does_nothing() {
        use crate::support::play::target_opponent;
        use managym::agent::action::ActionType;
        let mut s = five_color_setup(&["Soul Search", "Giant Growth"]);
        s.set_player_mana_pool(0, "WB");
        force_new_card_in_hand(&mut s, 1, "Giant Growth");
        let spell = force_new_card_in_hand(&mut s, 0, "Soul Search");
        cast_card(&mut s, spell);
        target_opponent(&mut s);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        assert!(
            !s.take_action_by_type(ActionType::DeclineChoice),
            "no decline"
        );

        let mut s = five_color_setup(&["Soul Search", "Forest"]);
        s.set_player_mana_pool(0, "WB");
        crate::support::game::clear_hand(&mut s, 1);
        force_new_card_in_hand(&mut s, 1, "Forest");
        let hand = s.zone_size(1, ZoneType::Hand);
        let spell = force_new_card_in_hand(&mut s, 0, "Soul Search");
        cast_card(&mut s, spell);
        target_opponent(&mut s);
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Hand), hand);
        assert_eq!(s.battlefield_permanents_named(0, "Spirit Token").len(), 0);
    }

    /// Doppelgang's X is exactly the number of targets (CR 115.1a, 107.3a):
    /// X = 0 needs none, X = 2 cannot be announced with one permanent.
    #[test]
    fn doppelgang_targets_exactly_x_permanents() {
        let mut s = five_color_setup(&["Doppelgang", "Gray Ogre"]);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "6UG");
        let spell = force_new_card_in_hand(&mut s, 0, "Doppelgang");
        cast_card(&mut s, spell);
        let offered = |s: &crate::support::game::Scenario, x: usize| {
            s.action_space().actions.iter().any(
                |a| matches!(a, managym::agent::action::Action::ChooseMode { mode, .. } if mode == &x),
            )
        };
        assert!(offered(&s, 0), "X=0 needs no targets");
        assert!(offered(&s, 1), "X=1 has its one target");
        assert!(!offered(&s, 2), "X=2 lacks a second permanent");
    }
}

fn count(s: &Scenario, player: usize, name: &str) -> usize {
    s.battlefield_permanents_named(player, name).len()
}

fn on_battlefield(s: &mut Scenario, name: &str) -> PermanentId {
    let id = s.force_permanent_on_battlefield(0, name);
    crate::support::game::clear_summoning_sickness(s, id);
    id
}

/// Murders at Karlov Manor creatures part 3: abilities composed from existing parts.
mod karlov_creatures_part3_core {
    use super::karlov_creatures_disguise_compositions::{face_down, unmask};
    use super::{board, count, on_battlefield, pt};
    use crate::support::{
        game::{move_card, until_end_of_turn, Scenario},
        inspect::{
            counters_of, keywords, library_card, offered_targets, permanent, permanent_of, tapped,
            zone_of,
        },
        play::{
            activate, activate_card, attack_with_group, bolt, enter_and_settle, enter_until_target,
            resolve_top, settle, settle_answering_may, spend_colorless, target_opponent,
        },
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            card::Keyword,
            effect::Modification,
            game_object::{PlayerId, Target},
            permanent::{CounterKind, Designation},
            zone::ZoneType,
        },
    };

    /// Draws one card by cracking a Clue, so draw triggers see a real resolution.
    fn crack_clue(s: &mut Scenario) {
        let clue = s
            .game_mut()
            .create_token("token.clue", PlayerId(0))
            .expect("Clue");
        s.set_player_mana_pool(0, "2");
        activate(s, clue, 0);
    }

    /// Direct fixture writes leave triggers and state-based actions pending until priority refreshes.
    fn refresh(s: &mut Scenario) {
        s.game_mut().scenario_refresh_priority().unwrap();
    }

    fn poison(s: &Scenario, player: usize) -> i32 {
        s.game().state.players[player]
            .counters
            .get(CounterKind::Poison)
    }

    #[test]
    fn leering_onlooker_returns_two_tapped_bats_from_the_graveyard() {
        let mut s = board(&["Leering Onlooker"]);
        let card = library_card(&s, 0, "Leering Onlooker");
        let card = move_card(&mut s, card, ZoneType::Graveyard);
        s.set_player_mana_pool(0, "2BB");
        activate_card(&mut s, card, 0);
        settle(&mut s);
        let bats = s.battlefield_permanents_named(0, "Bat Token");
        assert_eq!(bats.len(), 2);
        assert!(bats.iter().all(|&b| tapped(&s, b)));
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }

    /// CR 121.2: the trigger counts cards drawn this turn, so only the second one pumps.
    #[test]
    fn loxodon_eavesdropper_investigates_then_pumps_on_the_second_draw() {
        let mut s = board(&["Loxodon Eavesdropper"]);
        s.game_mut().state.turn.history[0].cards_drawn = 0;
        let id = enter_and_settle(&mut s, "Loxodon Eavesdropper");
        assert_eq!(count(&s, 0, "Clue Token"), 1);
        let id = permanent_of(&s, id).unwrap();
        crack_clue(&mut s);
        settle(&mut s);
        assert_eq!(pt(&s, id), (3, 3));
        crack_clue(&mut s);
        settle(&mut s);
        assert_eq!(pt(&s, id), (4, 4));
        assert!(keywords(&s, id).has(Keyword::Vigilance));
    }

    /// Ruling 145de032c17c: power is read as the creature enters.
    #[test]
    fn marketwatch_phantom_flies_for_small_entrants_only() {
        let mut s = board(&["Marketwatch Phantom", "Gray Ogre", "Hill Giant"]);
        let phantom = on_battlefield(&mut s, "Marketwatch Phantom");
        enter_and_settle(&mut s, "Hill Giant");
        assert!(!keywords(&s, phantom).has(Keyword::Flying));
        enter_and_settle(&mut s, "Gray Ogre");
        assert!(keywords(&s, phantom).has(Keyword::Flying));
    }

    #[test]
    fn neighborhood_guardian_pumps_a_creature_when_a_small_one_enters() {
        let mut s = board(&["Neighborhood Guardian", "Gray Ogre"]);
        let guardian = on_battlefield(&mut s, "Neighborhood Guardian");
        enter_until_target(&mut s, "Gray Ogre");
        assert!(s.choose_target(Target::Permanent(guardian)));
        settle(&mut s);
        assert_eq!(pt(&s, guardian), (3, 3));
    }

    /// Ruling f0f93b7bf146: your creatures have wither.
    #[test]
    fn massacre_girl_gives_your_creatures_wither() {
        let mut s = board(&["Massacre Girl, Known Killer", "Gray Ogre"]);
        on_battlefield(&mut s, "Massacre Girl, Known Killer");
        let ogre = on_battlefield(&mut s, "Gray Ogre");
        assert!(keywords(&s, ogre).has(Keyword::Wither));
    }

    /// CR 702.80a, ruling f0f93b7bf146: damage a creature you control deals to a creature is
    /// dealt as -1/-1 counters, and damage to a player stays ordinary life loss.
    #[test]
    fn massacre_girl_gives_wither_damage_to_blocked_and_unblocked_attackers() {
        use crate::support::play::{attack_with, pass_until};
        use managym::agent::action::ActionSpaceKind;
        for blocked in [true, false] {
            let mut s = board(&["Massacre Girl, Known Killer", "Gray Ogre", "Gigantosaurus"]);
            on_battlefield(&mut s, "Massacre Girl, Known Killer");
            let attacker = on_battlefield(&mut s, "Gray Ogre");
            let blocker = blocked.then(|| s.force_permanent_on_battlefield(1, "Gigantosaurus"));
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, attacker);
            if blocked {
                pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
                s.declare_block();
            }
            s.advance_to_active_step(0, StepKind::PostcombatMain);
            match blocker {
                Some(blocker) => {
                    let permanent = s.game().state.permanents[blocker].as_ref().unwrap();
                    assert_eq!(permanent.damage, 0, "wither marks no damage");
                    assert_eq!(counters_of(&s, blocker, CounterKind::MinusOneMinusOne), 2);
                }
                None => s.assert_life(1, 18),
            }
        }
    }

    /// Ruling c7f3a2d80866: only an opponent's creature with toughness below 1 draws.
    #[test]
    fn massacre_girl_draws_when_an_opposing_creature_dies_with_no_toughness() {
        for (shrink, draws) in [(-2, 1), (0, 0)] {
            let mut s = board(&["Massacre Girl, Known Killer", "Gray Ogre", "Lightning Bolt"]);
            on_battlefield(&mut s, "Massacre Girl, Known Killer");
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let hand = s.zone_size(0, ZoneType::Hand);
            if shrink != 0 {
                until_end_of_turn(
                    &mut s,
                    ogre,
                    Modification::ModifyPt {
                        power: shrink,
                        toughness: shrink,
                    },
                );
                refresh(&mut s);
                s.pass_priority();
                s.pass_priority();
            } else {
                bolt(&mut s, ogre);
            }
            settle(&mut s);
            assert_eq!(count(&s, 1, "Gray Ogre"), 0, "shrink {shrink}");
            assert_eq!(
                s.zone_size(0, ZoneType::Hand),
                hand + draws,
                "shrink {shrink}"
            );
        }
    }

    /// Ruling c3cc12dabc1d: the trigger is not tied to the attackers staying around.
    #[test]
    fn meddling_youths_investigates_even_if_the_attackers_leave_in_response() {
        let mut s = board(&["Meddling Youths", "Gray Ogre"]);
        let youths = on_battlefield(&mut s, "Meddling Youths");
        let a = on_battlefield(&mut s, "Gray Ogre");
        let b = on_battlefield(&mut s, "Gray Ogre");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[youths, a, b]);
        for id in [youths, a, b] {
            let object = s.game().permanent_object(id).unwrap();
            move_card(&mut s, object, ZoneType::Graveyard);
        }
        settle(&mut s);
        assert_eq!(count(&s, 0, "Clue Token"), 1);
    }

    #[test]
    fn meddling_youths_investigates_when_you_attack_with_three_creatures() {
        for (ogres, clues) in [(1, 0), (2, 1)] {
            let mut s = board(&["Meddling Youths", "Gray Ogre"]);
            let mut group = vec![on_battlefield(&mut s, "Meddling Youths")];
            for _ in 0..ogres {
                group.push(on_battlefield(&mut s, "Gray Ogre"));
            }
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with_group(&mut s, &group);
            settle(&mut s);
            assert_eq!(
                count(&s, 0, "Clue Token"),
                clues,
                "{} attackers",
                group.len()
            );
        }
    }

    /// Face down, the printed dies ability is not there.
    #[test]
    fn museum_nightwatch_leaves_a_detective_only_when_face_up() {
        let mut s = board(&["Museum Nightwatch", "Lightning Bolt"]);
        let up = on_battlefield(&mut s, "Museum Nightwatch");
        bolt(&mut s, up);
        settle(&mut s);
        assert_eq!(count(&s, 0, "Detective Token"), 1);
        let mut s = board(&["Museum Nightwatch", "Lightning Bolt"]);
        let down = face_down(&mut s, "Museum Nightwatch");
        bolt(&mut s, down);
        settle(&mut s);
        assert_eq!(count(&s, 0, "Detective Token"), 0);
    }

    #[test]
    fn nightdrinker_moroii_costs_three_life_only_when_it_enters_face_up() {
        let mut s = board(&["Nightdrinker Moroii"]);
        enter_and_settle(&mut s, "Nightdrinker Moroii");
        s.assert_life(0, 17);
        let mut s = board(&["Nightdrinker Moroii"]);
        face_down(&mut s, "Nightdrinker Moroii");
        unmask(&mut s, "BB");
        settle(&mut s);
        s.assert_life(0, 20);
    }

    /// Ruling 891c36371979: the suspect and the token are independent.
    #[test]
    fn person_of_interest_suspects_itself_and_makes_a_detective() {
        let mut s = board(&["Person of Interest"]);
        let id = enter_and_settle(&mut s, "Person of Interest");
        let id = permanent_of(&s, id).unwrap();
        assert!(permanent(&s, id).has_designation(Designation::Suspected));
        assert_eq!(count(&s, 0, "Detective Token"), 1);
    }

    /// Ruling 891c36371979: the Detective token does not depend on Person of Interest staying.
    #[test]
    fn person_of_interest_still_makes_a_detective_after_leaving_the_battlefield() {
        let mut s = board(&["Person of Interest"]);
        let card = library_card(&s, 0, "Person of Interest");
        move_card(&mut s, card, ZoneType::Battlefield);
        refresh(&mut s);
        s.pass_priority();
        assert_eq!(s.game().state.stack_objects.len(), 1);
        let card = crate::support::inspect::now(&s, card);
        move_card(&mut s, card, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(count(&s, 0, "Detective Token"), 1);
    }

    /// Ruling e7d708099dc1: a tapped Red Herring is not forced into combat.
    #[test]
    fn a_tapped_red_herring_is_not_forced_to_attack() {
        let mut s = board(&["Red Herring"]);
        let herring = on_battlefield(&mut s, "Red Herring");
        s.game_mut().state.permanents[herring]
            .as_mut()
            .unwrap()
            .tapped = true;
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        let asked = crate::walk_attack_declaration(&mut s, &[]);
        assert!(asked.iter().all(|(id, _)| *id != herring));
        assert!(tapped(&s, herring));
    }

    #[test]
    fn persuasive_interrogators_poison_the_opponent_for_each_clue_sacrificed() {
        let mut s = board(&["Persuasive Interrogators", "Red Herring"]);
        on_battlefield(&mut s, "Persuasive Interrogators");
        let clue = s
            .game_mut()
            .create_token("token.clue", PlayerId(0))
            .expect("Clue");
        s.set_player_mana_pool(0, "2");
        activate(&mut s, clue, 0);
        target_opponent(&mut s);
        settle(&mut s);
        assert_eq!(poison(&s, 1), 2);
        let herring = on_battlefield(&mut s, "Red Herring");
        s.set_player_mana_pool(0, "2");
        activate(&mut s, herring, 0);
        target_opponent(&mut s);
        settle(&mut s);
        assert_eq!(poison(&s, 1), 4, "a nontoken Clue counts too");
    }

    #[test]
    fn private_eye_buffs_other_detectives_and_targets_any_detective_on_the_second_draw() {
        let mut s = board(&["Private Eye", "Marketwatch Phantom"]);
        s.game_mut().state.turn.history[0].cards_drawn = 0;
        let eye = on_battlefield(&mut s, "Private Eye");
        let spy = s.force_permanent_on_battlefield(1, "Marketwatch Phantom");
        let ally = on_battlefield(&mut s, "Marketwatch Phantom");
        assert_eq!(pt(&s, eye), (3, 3));
        assert_eq!(pt(&s, ally), (3, 3));
        assert_eq!(pt(&s, spy), (2, 2));
        crack_clue(&mut s);
        settle(&mut s);
        crack_clue(&mut s);
        resolve_top(&mut s);
        assert!(offered_targets(&s).contains(&Target::Permanent(spy)));
    }

    #[test]
    fn red_herring_cashes_in_for_a_card() {
        let mut s = board(&["Red Herring"]);
        let herring = on_battlefield(&mut s, "Red Herring");
        let hand = s.zone_size(0, ZoneType::Hand);
        s.set_player_mana_pool(0, "2");
        activate(&mut s, herring, 0);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        assert_eq!(count(&s, 0, "Red Herring"), 0);
    }

    #[test]
    fn repeat_offender_suspects_then_grows() {
        let mut s = board(&["Repeat Offender"]);
        let id = on_battlefield(&mut s, "Repeat Offender");
        s.set_player_mana_pool(0, "2B");
        activate(&mut s, id, 0);
        settle(&mut s);
        assert!(permanent(&s, id).has_designation(Designation::Suspected));
        s.set_player_mana_pool(0, "2B");
        activate(&mut s, id, 0);
        settle(&mut s);
        assert_eq!(counters_of(&s, id, CounterKind::PlusOnePlusOne), 1);
    }

    /// Ruling 7caabe4a5a10: a creature card and a land leaving together trigger once;
    /// a land card alone does not.
    #[test]
    fn rot_farm_mortipede_triggers_once_for_a_batch_with_a_creature_card() {
        for (cards, bonus) in [
            (&["Island"][..], 0),
            (&["Gray Ogre", "Island", "Gray Ogre"][..], 1),
        ] {
            let mut s = board(&[
                "Rot Farm Mortipede",
                "Gray Ogre",
                "Island",
                "Lantern of the Lost",
            ]);
            let id = on_battlefield(&mut s, "Rot Farm Mortipede");
            for name in cards {
                let card = library_card(&s, 0, name);
                move_card(&mut s, card, ZoneType::Graveyard);
            }
            let lantern = on_battlefield(&mut s, "Lantern of the Lost");
            activate(&mut s, lantern, 0);
            spend_colorless(&mut s);
            settle(&mut s);
            assert_eq!(pt(&s, id), (3 + bonus, 4), "{cards:?}");
            let kw = keywords(&s, id);
            assert_eq!(
                kw.has(Keyword::Menace) && kw.has(Keyword::Lifelink),
                bonus == 1
            );
        }
    }

    #[test]
    fn rubblebelt_braggart_may_suspect_itself_when_it_attacks_unsuspected() {
        let mut s = board(&["Rubblebelt Braggart"]);
        let id = on_battlefield(&mut s, "Rubblebelt Braggart");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[id]);
        settle_answering_may(&mut s, true);
        assert!(permanent(&s, id).has_designation(Designation::Suspected));
    }
}

/// Murders at Karlov Manor creatures part 3: face-up triggers and optional choices.
mod karlov_creatures_part3_choices {
    use super::karlov_creatures_disguise_compositions::{face_down, unmask};
    use super::{board, count, on_battlefield, pt};
    use crate::support::{
        game::{move_card, pin_top, Scenario},
        inspect::{keywords, library_card, permanent_of, zone_of},
        play::{
            attack_with_group, choose, choose_mode, enter_and_settle, enter_until_target,
            pass_until, resolve_top, select_card, settle, target_opponent,
        },
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{
            card::Keyword,
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    /// Drives the stack to rest, paying or declining each cost and taking the first card offered.
    fn settle_paying(s: &mut Scenario, pay: bool) {
        for _ in 0..60 {
            let space = s.action_space();
            match space.kind {
                ActionSpaceKind::Priority
                    if s.game().state.stack_objects.is_empty()
                        && s.game().state.pending_triggers.is_empty() =>
                {
                    return
                }
                ActionSpaceKind::ChooseTarget => target_opponent(s),
                ActionSpaceKind::OrderTriggers => s.step_action(0),
                ActionSpaceKind::Priority => s.pass_priority(),
                _ => {
                    // Optional costs can offer modes or cards alongside Decline.
                    let only_decline = space
                        .actions
                        .iter()
                        .all(|a| matches!(a, Action::Decline { .. }));
                    choose(s, |a| match a {
                        Action::PayCost { .. }
                        | Action::ChooseMode { .. }
                        | Action::SelectCard { .. } => pay,
                        Action::Decline { .. } => !pay || only_decline,
                        _ => false,
                    });
                }
            }
        }
        panic!("did not settle");
    }

    #[test]
    fn riftburst_hellion_turns_up_for_either_hybrid_color() {
        let mut s = board(&["Riftburst Hellion"]);
        let id = face_down(&mut s, "Riftburst Hellion");
        unmask(&mut s, "4RG");
        settle(&mut s);
        assert_eq!(pt(&s, id), (6, 7));
        assert!(keywords(&s, id).has(Keyword::Reach));
    }

    #[test]
    fn offender_at_large_pumps_when_it_enters_and_when_turned_up() {
        let mut s = board(&["Offender at Large", "Gray Ogre"]);
        let ogre = on_battlefield(&mut s, "Gray Ogre");
        enter_until_target(&mut s, "Offender at Large");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(pt(&s, ogre), (4, 2));
        let mut s = board(&["Offender at Large", "Gray Ogre"]);
        let ogre = on_battlefield(&mut s, "Gray Ogre");
        face_down(&mut s, "Offender at Large");
        unmask(&mut s, "4R");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(pt(&s, ogre), (4, 2));
    }

    #[test]
    fn rakish_scoundrel_grants_indestructible_on_entry() {
        let mut s = board(&["Rakish Scoundrel", "Gray Ogre"]);
        let ogre = on_battlefield(&mut s, "Gray Ogre");
        enter_until_target(&mut s, "Rakish Scoundrel");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(keywords(&s, ogre).has(Keyword::Indestructible));
    }

    /// Ruling: no trigger for its own face-up entry, but it does when another Detective arrives
    /// or when a face-down Detective turns up.
    #[test]
    fn perimeter_enforcer_grows_for_other_detectives_not_itself() {
        let mut s = board(&["Perimeter Enforcer", "Exit Specialist"]);
        let id = enter_and_settle(&mut s, "Perimeter Enforcer");
        let id = permanent_of(&s, id).unwrap();
        assert_eq!(pt(&s, id), (1, 1));
        enter_and_settle(&mut s, "Exit Specialist");
        assert_eq!(pt(&s, id), (2, 2));
        let mut s = board(&["Perimeter Enforcer", "Exit Specialist", "Gray Ogre"]);
        let id = on_battlefield(&mut s, "Perimeter Enforcer");
        let ogre = on_battlefield(&mut s, "Gray Ogre");
        face_down(&mut s, "Exit Specialist");
        assert_eq!(
            pt(&s, id),
            (1, 1),
            "a face-down creature has no Detective type"
        );
        unmask(&mut s, "1U");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(pt(&s, id), (2, 2));
    }

    #[test]
    fn projektor_inspector_loots_on_its_own_entry_and_may_decline() {
        for accept in [true, false] {
            let mut s = board(&["Projektor Inspector"]);
            let hand = s.zone_size(0, ZoneType::Hand);
            let card = library_card(&s, 0, "Projektor Inspector");
            move_card(&mut s, card, ZoneType::Battlefield);
            s.game_mut().scenario_refresh_priority().unwrap();
            pass_until(&mut s, ActionSpaceKind::Modal);
            if accept {
                choose_mode(&mut s, 0);
                crate::support::play::select_cost_cards(&mut s);
            } else {
                choose_mode(&mut s, 1);
            }
            settle(&mut s);
            assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
            assert_eq!(
                s.zone_size(0, ZoneType::Graveyard),
                usize::from(accept),
                "accept={accept}"
            );
        }
    }

    /// XMage `ProjektorInspectorTest.test_Trigger_FaceUp`: a Detective turned face up loots.
    #[test]
    fn projektor_inspector_loots_when_a_face_down_detective_turns_up() {
        let mut s = board(&["Projektor Inspector", "Exit Specialist", "Gray Ogre"]);
        on_battlefield(&mut s, "Projektor Inspector");
        let ogre = on_battlefield(&mut s, "Gray Ogre");
        face_down(&mut s, "Exit Specialist");
        let hand = s.zone_size(0, ZoneType::Hand);
        let graveyard = s.zone_size(0, ZoneType::Graveyard);
        unmask(&mut s, "1U");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle_paying(&mut s, true);
        // Exit Specialist bounces the Ogre (+1 hand); the loot draws one and discards one.
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), graveyard + 1);
    }

    /// Ruling 5e7ff7b1de3b: the turned-up creature is the damage source and its power counts.
    #[test]
    fn pyrotechnic_performer_deals_the_turned_up_creatures_power() {
        let mut s = board(&["Pyrotechnic Performer", "Riftburst Hellion"]);
        on_battlefield(&mut s, "Pyrotechnic Performer");
        face_down(&mut s, "Riftburst Hellion");
        unmask(&mut s, "4RG");
        settle(&mut s);
        s.assert_life(1, 14);
        let mut s = board(&["Pyrotechnic Performer"]);
        face_down(&mut s, "Pyrotechnic Performer");
        unmask(&mut s, "R");
        settle(&mut s);
        s.assert_life(1, 17);
    }

    /// Ruling 5e7ff7b1de3b: a turned-up creature that dies in response still deals its last-known power.
    #[test]
    fn pyrotechnic_performer_uses_the_last_known_power_of_a_creature_killed_in_response() {
        let mut s = board(&["Pyrotechnic Performer", "Riftburst Hellion"]);
        on_battlefield(&mut s, "Pyrotechnic Performer");
        face_down(&mut s, "Riftburst Hellion");
        unmask(&mut s, "4RG");
        let hellion = s.battlefield_permanents_named(0, "Riftburst Hellion")[0];
        let object = s.game().permanent_object(hellion).unwrap();
        move_card(&mut s, object, ZoneType::Graveyard);
        settle(&mut s);
        s.assert_life(1, 14);
    }

    /// Ruling: investigates once for each creature that deals combat damage this turn.
    #[test]
    fn mistway_spy_investigates_for_each_creature_dealing_combat_damage() {
        let mut s = board(&["Mistway Spy", "Gray Ogre"]);
        face_down(&mut s, "Mistway Spy");
        unmask(&mut s, "1U");
        settle(&mut s);
        let a = on_battlefield(&mut s, "Gray Ogre");
        let b = on_battlefield(&mut s, "Gray Ogre");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[a, b]);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(count(&s, 0, "Clue Token"), 2);
    }

    #[test]
    fn nervous_gardener_finds_only_lands_with_a_basic_land_type() {
        let mut s = board(&["Nervous Gardener", "Mana Confluence", "Watery Grave"]);
        face_down(&mut s, "Nervous Gardener");
        unmask(&mut s, "G");
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let offered: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::SelectCard { object, .. } => Some(s.game().state[*object].name.clone()),
                _ => None,
            })
            .collect();
        assert!(!offered.is_empty());
        assert!(
            offered.iter().all(|n| n != "Mana Confluence"),
            "{offered:?}"
        );
        assert!(offered.iter().any(|n| n == "Watery Grave"));
        let grave = library_card(&s, 0, "Watery Grave");
        select_card(&mut s, grave);
        settle(&mut s);
        assert_eq!(zone_of(&s, grave), Some(ZoneType::Hand));
    }

    #[test]
    fn reckless_detective_pays_with_an_artifact_or_a_discard() {
        for (clue, pays) in [(true, true), (false, true), (true, false)] {
            let mut s = board(&["Reckless Detective", "Gray Ogre"]);
            let id = on_battlefield(&mut s, "Reckless Detective");
            if clue {
                s.game_mut()
                    .create_token("token.clue", PlayerId(0))
                    .unwrap();
            } else {
                s.force_card_in_hand(0, "Gray Ogre");
            }
            let hand = s.zone_size(0, ZoneType::Hand);
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with_group(&mut s, &[id]);
            settle_paying(&mut s, pays);
            assert_eq!(pt(&s, id), if pays { (2, 3) } else { (0, 3) });
            let drawn = usize::from(pays);
            let spent = usize::from(pays && !clue);
            assert_eq!(s.zone_size(0, ZoneType::Hand), hand + drawn - spent);
        }
    }

    /// Opponent with two nonland, nontoken permanents may sacrifice both to stop the draw.
    #[test]
    fn rakdos_patron_of_chaos_draws_unless_the_opponent_sacrifices_two() {
        for (ogres, sacrifice) in [(2, true), (2, false), (1, false)] {
            let mut s = board(&["Rakdos, Patron of Chaos", "Gray Ogre"]);
            on_battlefield(&mut s, "Rakdos, Patron of Chaos");
            for _ in 0..ogres {
                s.force_permanent_on_battlefield(1, "Gray Ogre");
            }
            let hand = s.zone_size(0, ZoneType::Hand);
            s.advance_to_active_step(0, StepKind::End);
            target_opponent(&mut s);
            settle_paying(&mut s, sacrifice);
            let drew = if sacrifice { 0 } else { 2 };
            assert_eq!(
                s.zone_size(0, ZoneType::Hand),
                hand + drew,
                "{ogres} {sacrifice}"
            );
            assert_eq!(count(&s, 1, "Gray Ogre"), if sacrifice { 0 } else { ogres });
        }
    }

    /// Lands are not nonland permanents: an opponent with one Ogre and two lands cannot pay.
    #[test]
    fn rakdos_patron_of_chaos_does_not_count_lands_toward_the_sacrifice() {
        let mut s = board(&["Rakdos, Patron of Chaos", "Gray Ogre", "Mountain"]);
        on_battlefield(&mut s, "Rakdos, Patron of Chaos");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Mountain");
        s.force_permanent_on_battlefield(1, "Mountain");
        s.game_mut()
            .create_token("token.clue", PlayerId(1))
            .unwrap();
        let hand = s.zone_size(0, ZoneType::Hand);
        s.advance_to_active_step(0, StepKind::End);
        target_opponent(&mut s);
        settle_paying(&mut s, true);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
        assert_eq!(count(&s, 1, "Gray Ogre"), 1);
    }

    /// Sacrificing zero creatures exiles zero cards and casts nothing.
    #[test]
    fn kylox_sacrificing_nothing_exiles_nothing() {
        let mut s = board(&["Kylox, Visionary Inventor", "Gray Ogre"]);
        let kylox = on_battlefield(&mut s, "Kylox, Visionary Inventor");
        on_battlefield(&mut s, "Gray Ogre");
        let library = s.zone_size(0, ZoneType::Library);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[kylox]);
        settle_paying(&mut s, false);
        assert_eq!(count(&s, 0, "Gray Ogre"), 1);
        assert_eq!(s.zone_size(0, ZoneType::Library), library);
    }

    /// Ruling: power of the sacrificed creatures sets how many cards are exiled.
    #[test]
    fn kylox_exiles_cards_equal_to_the_sacrificed_power_and_casts_spells_free() {
        let mut s = board(&["Kylox, Visionary Inventor", "Gray Ogre", "Lightning Bolt"]);
        let kylox = on_battlefield(&mut s, "Kylox, Visionary Inventor");
        on_battlefield(&mut s, "Gray Ogre");
        let top = pin_top(&mut s, &["Lightning Bolt", "Gray Ogre"]);
        let library = s.zone_size(0, ZoneType::Library);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[kylox]);
        settle_paying(&mut s, true);
        assert_eq!(count(&s, 0, "Gray Ogre"), 0);
        assert_eq!(s.zone_size(0, ZoneType::Library), library - 2);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Exile));
        s.assert_life(1, 17);
    }

    /// Ruling 921fb3dcecae: the sacrificed creature's last-known power, buffs included, sets the
    /// count; ruling dce50049d946: a Sorcery cast from the exiled cards ignores timing.
    #[test]
    fn kylox_uses_buffed_last_known_power_and_casts_a_sorcery_at_declare_attackers() {
        let mut s = board(&["Kylox, Visionary Inventor", "Gray Ogre", "Divination"]);
        let kylox = on_battlefield(&mut s, "Kylox, Visionary Inventor");
        let ogre = on_battlefield(&mut s, "Gray Ogre");
        crate::support::game::until_end_of_turn(
            &mut s,
            ogre,
            managym::state::effect::Modification::ModifyPt {
                power: 2,
                toughness: 0,
            },
        );
        let top = pin_top(
            &mut s,
            &["Divination", "Gray Ogre", "Gray Ogre", "Gray Ogre"],
        );
        let library = s.zone_size(0, ZoneType::Library);
        let hand = s.zone_size(0, ZoneType::Hand);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[kylox]);
        settle_paying(&mut s, true);
        assert_eq!(count(&s, 0, "Gray Ogre"), 0);
        // Four exiled (buffed power 4), then Divination draws two more.
        assert_eq!(s.zone_size(0, ZoneType::Library), library - 4 - 2);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, top[3]), Some(ZoneType::Exile));
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
    }

    /// "Sacrifice any number of other creatures": noncreature permanents are not offered.
    #[test]
    fn kylox_offers_only_other_creatures_for_sacrifice() {
        let mut s = board(&["Kylox, Visionary Inventor", "Gray Ogre", "Bonesplitter"]);
        let kylox = on_battlefield(&mut s, "Kylox, Visionary Inventor");
        let ogre = on_battlefield(&mut s, "Gray Ogre");
        let sword = on_battlefield(&mut s, "Bonesplitter");
        let ogre = s.game().permanent_object(ogre).unwrap();
        let sword = s.game().permanent_object(sword).unwrap();
        let kylox_object = s.game().permanent_object(kylox).unwrap();
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[kylox]);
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
        assert!(offered.contains(&ogre), "{offered:?}");
        assert!(!offered.contains(&sword), "{offered:?}");
        assert!(!offered.contains(&kylox_object), "{offered:?}");
    }
}

/// Pompous Gadabout: "This creature can't be blocked by creatures that don't
/// have a name" (CR 201.2a, 708.2a); rulings 98107a40936b, 157ffc32ba05.
mod pompous_gadabout {
    use super::board;
    use crate::support::{
        game::clear_summoning_sickness, inspect::library_card, play::attack_with,
    };
    use managym::flow::turn::StepKind;
    use managym::state::{card::Keyword, game_object::PlayerId};

    #[test]
    fn a_face_down_creature_cannot_block_it_but_a_named_one_can() {
        let mut s = board(&["Pompous Gadabout", "Gray Ogre", "Gray Ogre"]);
        let gadabout = s.force_permanent_on_battlefield(0, "Pompous Gadabout");
        let named = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let hidden_card = library_card(&s, 1, "Gray Ogre");
        let hidden = s.game_mut().manifest(hidden_card, PlayerId(1));
        let hidden = s.game().lookup_current_permanent(hidden).unwrap();
        clear_summoning_sickness(&mut s, gadabout);
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, gadabout);
        let blocks = crate::walk_block_declaration(&mut s);
        assert!(blocks
            .iter()
            .any(|(id, targets)| *id == named && targets.contains(&gadabout)));
        assert!(blocks
            .iter()
            .all(|(id, targets)| *id != hidden || !targets.contains(&gadabout)));
    }

    #[test]
    fn it_has_hexproof_only_during_its_controllers_turn() {
        let mut s = board(&["Pompous Gadabout"]);
        let gadabout = s.force_permanent_on_battlefield(0, "Pompous Gadabout");
        s.advance_to_active_step(0, StepKind::Upkeep);
        assert!(s
            .game()
            .characteristics(gadabout)
            .keywords
            .has(Keyword::Hexproof));
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert!(!s
            .game()
            .characteristics(gadabout)
            .keywords
            .has(Keyword::Hexproof));
    }
}

/// Niv-Mizzet, Guildpact: X is the number of different color pairs among
/// permanents you control that are exactly two colors (CR 105.2, 608.2h);
/// rulings f8c806029642, 2ef65dbd192d.
mod niv_mizzet_guildpact {
    use super::board;
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with, settle},
    };
    use managym::flow::turn::StepKind;
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };

    #[test]
    fn combat_damage_deals_draws_and_gains_the_number_of_exact_two_color_pairs() {
        let mut s = board(&[
            "Niv-Mizzet, Guildpact",
            "Swiftblade Vindicator",
            "Swiftblade Vindicator",
            "Likeness Looter",
            "Gray Ogre",
        ]);
        let niv = s.force_permanent_on_battlefield(0, "Niv-Mizzet, Guildpact");
        for name in [
            "Swiftblade Vindicator",
            "Swiftblade Vindicator",
            "Likeness Looter",
            "Gray Ogre",
        ] {
            s.force_permanent_on_battlefield(0, name);
        }
        clear_summoning_sickness(&mut s, niv);
        let hand = s.zone_size(0, ZoneType::Hand);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, niv);
        s.advance_to_active_step(0, StepKind::CombatDamage);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(&mut s);
        // Two {W}{R} creatures count once, {U}{B} once; the five-color and
        // mono-colored permanents count none: X = 2.
        s.assert_life(1, 20 - 6 - 2);
        s.assert_life(0, 22);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
    }

    /// Niv-Mizzet itself is five colors and the three-color Ogre is excluded, so X is 0; recolored
    /// to exactly two colors (layer 5) the Ogre makes X = 1.
    #[test]
    fn x_ignores_three_colors_and_follows_a_layer_five_color_change() {
        use managym::state::{
            effect::Modification,
            mana::Color::{Blue, Green, Red},
        };
        for (colors, x) in [(vec![Blue, Red, Green], 0), (vec![Blue, Red], 1)] {
            let mut s = board(&["Niv-Mizzet, Guildpact", "Gray Ogre"]);
            let niv = s.force_permanent_on_battlefield(0, "Niv-Mizzet, Guildpact");
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            crate::support::game::until_end_of_turn(
                &mut s,
                ogre,
                Modification::SetColors(colors.iter().copied().collect()),
            );
            let hand = s.zone_size(0, ZoneType::Hand);
            clear_summoning_sickness(&mut s, niv);
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, niv);
            s.advance_to_active_step(0, StepKind::CombatDamage);
            assert!(s.choose_target(Target::Player(PlayerId(1))));
            assert!(s.choose_target(Target::Player(PlayerId(0))));
            settle(&mut s);
            s.assert_life(1, 20 - 6 - x);
            s.assert_life(0, 20 + x);
            assert_eq!(s.zone_size(0, ZoneType::Hand), hand + x as usize);
        }
    }

    /// Hexproof from multicolored: a mono-colored spell may target it, a multicolored one may not.
    #[test]
    fn hexproof_from_multicolored_stops_only_multicolored_sources() {
        use crate::support::{inspect::offered_targets, play::cast};
        for (spell, targetable) in [("Lightning Bolt", true), ("Lightning Helix", false)] {
            let mut s = board(&["Niv-Mizzet, Guildpact", spell]);
            let niv = s.force_permanent_on_battlefield(1, "Niv-Mizzet, Guildpact");
            s.set_player_mana_pool(0, "RW");
            cast(&mut s, spell);
            assert_eq!(
                offered_targets(&s).contains(&Target::Permanent(niv)),
                targetable,
                "{spell}"
            );
        }
    }
}

/// Lumbering Laundry: "{2}: Until end of turn, you may look at face-down
/// creatures you don't control any time" (CR 708.5, 611.2c).
mod lumbering_laundry {
    use super::board;
    use crate::support::{game::pin_top, play::activate, play::settle};
    use managym::{
        agent::observation::Observation,
        flow::turn::StepKind,
        state::{game_object::PlayerId, zone::ZoneType},
    };

    fn opponent_row_keys(s: &crate::support::game::Scenario, seat: usize) -> Vec<i32> {
        Observation::for_player(s.game(), PlayerId(seat))
            .opponent_permanents
            .iter()
            .filter(|row| row.characteristics.name.is_empty())
            .map(|row| row.registry_key)
            .collect()
    }

    /// Ruling 163e30873272: a face-down spell on the stack is not a permanent, so it stays hidden.
    #[test]
    fn it_does_not_reveal_a_face_down_spell_on_the_stack() {
        use crate::support::{
            game::move_to_hand,
            play::{cast_profile, spend_colorless},
        };
        use managym::state::card::SpellProfile;
        let mut s = board(&["Lumbering Laundry", "Grim Haruspex"]);
        let laundry = s.force_permanent_on_battlefield(1, "Lumbering Laundry");
        let card = move_to_hand(&mut s, "Grim Haruspex");
        s.set_player_mana_pool(0, "3");
        cast_profile(&mut s, card, SpellProfile::FaceDown);
        spend_colorless(&mut s);
        s.pass_priority();
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        s.set_player_mana_pool(1, "2");
        activate(&mut s, laundry, 0);
        let looker = Observation::for_player(s.game(), PlayerId(1));
        let row = looker.stack_objects.last().unwrap().spell.as_ref();
        assert!(row.is_none_or(|row| row.registry_key == -1));
        assert!(!looker.to_json().contains("Grim Haruspex"));
    }

    #[test]
    fn activation_reveals_opponent_face_down_creatures_until_end_of_turn_only_to_the_activator() {
        let mut s = board(&["Lumbering Laundry", "Gray Ogre"]);
        let laundry = s.force_permanent_on_battlefield(0, "Lumbering Laundry");
        let theirs = pin_top(&mut s, &["Gray Ogre"]);
        let printing = s.game().state[theirs[0]].definition_id;
        let mine = pin_top(&mut s, &["Gray Ogre"]);
        s.game_mut().manifest(theirs[0], PlayerId(1));
        s.game_mut().manifest(mine[0], PlayerId(0));
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(
            opponent_row_keys(&s, 0),
            vec![-1],
            "hidden before activating"
        );

        s.set_player_mana_pool(0, "2");
        activate(&mut s, laundry, 0);
        settle(&mut s);
        assert_eq!(opponent_row_keys(&s, 0), vec![printing.0 as i32]);
        assert_eq!(
            opponent_row_keys(&s, 1),
            vec![-1],
            "the look is not symmetric"
        );

        // CR 611.2c: the effect covers a face-down creature entering later this turn.
        let later = pin_top(&mut s, &["Gray Ogre"]);
        s.game_mut().manifest(later[0], PlayerId(1));
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(opponent_row_keys(&s, 0).iter().all(|key| *key >= 0));

        // The effect outlives its source, then ends with the turn (ruling 2023-02-04).
        let object = s.game().state.permanents[laundry].as_ref().unwrap().object;
        s.game_mut().move_object(object, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(opponent_row_keys(&s, 0).iter().all(|key| *key >= 0));

        s.advance_to_active_step(1, StepKind::Upkeep);
        assert!(opponent_row_keys(&s, 0).iter().all(|key| *key == -1));
    }
}

/// Krenko's Buzzcrusher: "for each player, destroy up to one nonbasic land
/// that player controls. For each land destroyed this way, its controller may
/// search their library for a basic land card, put it onto the battlefield
/// tapped, then shuffle." The choice is the controller's and is not a target
/// (ruling 0b6c221bea0d).
mod krenko_s_buzzcrusher {
    use super::board;
    use crate::support::{
        game::{pin_library_top, until_end_of_turn},
        inspect::{tapped, zone_of},
        play::{cast, choose, choose_mode, resolve_top, select_card, settle},
    };
    use managym::{
        agent::action::Action,
        state::{
            card::{Keyword, Keywords},
            effect::Modification,
            zone::ZoneType,
        },
    };

    #[test]
    fn only_the_chosen_land_dies_and_only_its_controller_searches() {
        let mut s = board(&[
            "Krenko's Buzzcrusher",
            "Thundering Falls",
            "Thundering Falls",
        ]);
        let mine = s.force_permanent_on_battlefield(0, "Thundering Falls");
        let theirs = s.force_permanent_on_battlefield(1, "Thundering Falls");
        let mine_card = s.game().permanent_object(mine).unwrap();
        let their_card = s.game().permanent_object(theirs).unwrap();
        let mountain = pin_library_top(&mut s, 1, &["Mountain"])[0];
        let forest = pin_library_top(&mut s, 0, &["Forest"])[0];
        buzzcrusher_trigger(&mut s);
        // Seat 0 chooses for itself first (none), then for the opponent.
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        select_card(&mut s, their_card);
        assert_eq!(s.action_space().player.map(|p| p.0), Some(1));
        choose_mode(&mut s, 0);
        select_card(&mut s, mountain);
        settle(&mut s);
        assert_eq!(zone_of(&s, their_card), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, mine_card), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, mountain), Some(ZoneType::Battlefield));
        assert!(tapped(&s, s.battlefield_permanents_named(1, "Mountain")[0]));
        assert_eq!(zone_of(&s, forest), Some(ZoneType::Library));
    }

    /// Casts the Buzzcrusher and resolves its trigger down to the first choice.
    fn buzzcrusher_trigger(s: &mut crate::support::game::Scenario) {
        cast(s, "Krenko's Buzzcrusher");
        resolve_top(s);
        resolve_top(s);
    }

    /// Ruling 0b6c221bea0d: the land is chosen, not targeted, so hexproof does not save it.
    #[test]
    fn a_hexproof_nonbasic_land_is_still_destroyed() {
        let mut s = board(&["Krenko's Buzzcrusher", "Thundering Falls"]);
        let theirs = s.force_permanent_on_battlefield(1, "Thundering Falls");
        until_end_of_turn(
            &mut s,
            theirs,
            Modification::AddKeywords(Keywords::of(&[Keyword::Hexproof])),
        );
        let their_card = s.game().permanent_object(theirs).unwrap();
        let mountain = pin_library_top(&mut s, 1, &["Mountain"])[0];
        buzzcrusher_trigger(&mut s);
        select_card(&mut s, their_card);
        choose_mode(&mut s, 0);
        select_card(&mut s, mountain);
        settle(&mut s);
        assert_eq!(zone_of(&s, their_card), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, mountain), Some(ZoneType::Battlefield));
    }

    /// An indestructible land survives, so no land was destroyed and nobody searches.
    #[test]
    fn an_indestructible_nonbasic_land_grants_no_search() {
        let mut s = board(&["Krenko's Buzzcrusher", "Thundering Falls"]);
        let theirs = s.force_permanent_on_battlefield(1, "Thundering Falls");
        until_end_of_turn(
            &mut s,
            theirs,
            Modification::AddKeywords(Keywords::of(&[Keyword::Indestructible])),
        );
        let their_card = s.game().permanent_object(theirs).unwrap();
        let mountain = pin_library_top(&mut s, 1, &["Mountain"])[0];
        buzzcrusher_trigger(&mut s);
        select_card(&mut s, their_card);
        settle(&mut s);
        assert_eq!(zone_of(&s, their_card), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, mountain), Some(ZoneType::Library));
    }

    /// "Its controller" searches: the thief of a stolen land, not its owner.
    #[test]
    fn a_stolen_lands_controller_searches_not_its_owner() {
        let mut s = board(&["Krenko's Buzzcrusher", "Thundering Falls"]);
        let stolen = s.force_permanent_on_battlefield(1, "Thundering Falls");
        until_end_of_turn(&mut s, stolen, Modification::Control);
        let stolen_card = s.game().permanent_object(stolen).unwrap();
        let mine = pin_library_top(&mut s, 0, &["Forest"])[0];
        let owners = pin_library_top(&mut s, 1, &["Mountain"])[0];
        buzzcrusher_trigger(&mut s);
        select_card(&mut s, stolen_card);
        choose_mode(&mut s, 0);
        select_card(&mut s, mine);
        settle(&mut s);
        assert_eq!(zone_of(&s, stolen_card), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, mine), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, owners), Some(ZoneType::Library));
    }

    /// Rest in Peace exiles the destroyed land instead; it was still destroyed, so its
    /// controller still searches.
    #[test]
    fn a_destroyed_land_replaced_into_exile_still_grants_a_search() {
        let mut s = board(&["Krenko's Buzzcrusher", "Thundering Falls", "Rest in Peace"]);
        s.force_permanent_on_battlefield(1, "Rest in Peace");
        let theirs = s.force_permanent_on_battlefield(1, "Thundering Falls");
        let their_card = s.game().permanent_object(theirs).unwrap();
        let mountain = pin_library_top(&mut s, 1, &["Mountain"])[0];
        buzzcrusher_trigger(&mut s);
        select_card(&mut s, their_card);
        choose_mode(&mut s, 0);
        select_card(&mut s, mountain);
        settle(&mut s);
        assert_eq!(zone_of(&s, their_card), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, mountain), Some(ZoneType::Battlefield));
    }

    #[test]
    fn each_destroyed_lands_controller_may_decline_to_search() {
        let mut s = board(&[
            "Krenko's Buzzcrusher",
            "Thundering Falls",
            "Thundering Falls",
        ]);
        let mine = s.force_permanent_on_battlefield(0, "Thundering Falls");
        let theirs = s.force_permanent_on_battlefield(1, "Thundering Falls");
        let mine_card = s.game().permanent_object(mine).unwrap();
        let their_card = s.game().permanent_object(theirs).unwrap();
        let mountain = pin_library_top(&mut s, 1, &["Mountain"])[0];
        let forest = pin_library_top(&mut s, 0, &["Forest"])[0];
        buzzcrusher_trigger(&mut s);
        select_card(&mut s, mine_card);
        select_card(&mut s, their_card);
        choose_mode(&mut s, 0);
        select_card(&mut s, forest);
        choose_mode(&mut s, 1);
        settle(&mut s);
        assert_eq!(zone_of(&s, mine_card), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, their_card), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, forest), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, mountain), Some(ZoneType::Library));
    }
}

mod magnetic_snuffler {
    use super::{board, pt};
    use crate::support::{
        game::plant_in_graveyard,
        inspect::zone_of,
        play::{activate, cast, resolve_top, settle},
    };
    use managym::state::{
        card::{CardType, SourceQuality, StaticAbility},
        effect::Modification,
        game_object::{AttachmentTarget, PlayerId, Target},
        zone::ZoneType,
    };

    fn snuffler_with_trigger(
        s: &mut crate::support::game::Scenario,
        equipment: managym::state::game_object::ObjectId,
    ) -> managym::state::game_object::ObjectId {
        let snuffler = cast(s, "Magnetic Snuffler");
        resolve_top(s);
        assert!(s.choose_target(Target::GraveyardCard(equipment)));
        snuffler
    }

    #[test]
    fn the_equipment_returns_attached_and_its_bonus_applies() {
        let mut s = board(&["Magnetic Snuffler", "Bonesplitter"]);
        let sword = plant_in_graveyard(&mut s, 0, "Bonesplitter");
        snuffler_with_trigger(&mut s, sword);
        settle(&mut s);
        assert_eq!(zone_of(&s, sword), Some(ZoneType::Battlefield));
        let host = s.battlefield_permanents_named(0, "Magnetic Snuffler")[0];
        let sword_perm = s.battlefield_permanents_named(0, "Bonesplitter")[0];
        assert_eq!(
            s.game().state.permanents[sword_perm]
                .as_ref()
                .unwrap()
                .attached_to,
            Some(AttachmentTarget::Permanent(
                s.game().permanent_object(host).unwrap()
            ))
        );
        assert_eq!(pt(&s, host), (6, 4));
    }

    /// CR 301.5c: with the host gone the Equipment still returns, unattached.
    #[test]
    fn the_equipment_enters_unattached_when_the_snuffler_has_left() {
        let mut s = board(&["Magnetic Snuffler", "Bonesplitter"]);
        let sword = plant_in_graveyard(&mut s, 0, "Bonesplitter");
        let snuffler = snuffler_with_trigger(&mut s, sword);
        crate::support::game::move_card(&mut s, snuffler, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(zone_of(&s, sword), Some(ZoneType::Battlefield));
        let sword_perm = s.battlefield_permanents_named(0, "Bonesplitter")[0];
        assert_eq!(
            s.game().state.permanents[sword_perm]
                .as_ref()
                .unwrap()
                .attached_to,
            None
        );
    }

    /// CR 303.4g: the same return aimed at an Aura whose host is gone leaves
    /// the Aura in the graveyard, where an Equipment would enter unattached.
    #[test]
    fn an_aura_with_no_host_stays_in_the_graveyard() {
        use managym::state::{
            ability::{Effect, Program, TargetSpec},
            predicate::CardPredicate,
        };
        let mut s = board(&["Magnetic Snuffler", "Pacifism"]);
        let aura = plant_in_graveyard(&mut s, 0, "Pacifism");
        let snuffler = cast(&mut s, "Magnetic Snuffler");
        for ability in &mut s.game_mut().state[snuffler].abilities {
            let Program::Effects(effects) = &mut ability.program else {
                continue;
            };
            for effect in effects {
                if let Effect::TargetClause { requirement, .. } = effect {
                    requirement.spec =
                        TargetSpec::graveyard_card_you_own(CardPredicate::subtype("Aura"));
                }
            }
        }
        resolve_top(&mut s);
        assert!(s.choose_target(Target::GraveyardCard(aura)));
        crate::support::game::move_card(&mut s, snuffler, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(zone_of(&s, aura), Some(ZoneType::Graveyard));
    }

    /// Ruling 81428825cfa9, CR 702.16d: protection from artifacts keeps the
    /// returning Equipment off the Snuffler, but it still enters.
    #[test]
    fn protection_from_artifacts_keeps_the_returning_equipment_unattached() {
        let mut s = board(&["Magnetic Snuffler", "Bonesplitter"]);
        let sword = plant_in_graveyard(&mut s, 0, "Bonesplitter");
        snuffler_with_trigger(&mut s, sword);
        let host = s.battlefield_permanents_named(0, "Magnetic Snuffler")[0];
        crate::support::game::until_end_of_turn(
            &mut s,
            host,
            Modification::GrantStatic(Box::new(StaticAbility::Protection(
                SourceQuality::CardType(CardType::Artifact),
            ))),
        );
        settle(&mut s);
        assert_eq!(zone_of(&s, sword), Some(ZoneType::Battlefield));
        let sword_perm = s.battlefield_permanents_named(0, "Bonesplitter")[0];
        assert_eq!(
            s.game().state.permanents[sword_perm]
                .as_ref()
                .unwrap()
                .attached_to,
            None
        );
        assert_eq!(pt(&s, host), (4, 4));
    }

    /// Sacrificing an artifact (a cracked Clue) puts a +1/+1 counter on it.
    #[test]
    fn sacrificing_an_artifact_grows_it() {
        let mut s = board(&["Magnetic Snuffler"]);
        let snuffler = s.force_permanent_on_battlefield(0, "Magnetic Snuffler");
        let before = pt(&s, snuffler);
        let clue = s
            .game_mut()
            .create_token("token.clue", PlayerId(0))
            .expect("Clue");
        s.set_player_mana_pool(0, "2");
        activate(&mut s, clue, 0);
        settle(&mut s);
        assert_eq!(pt(&s, snuffler), (before.0 + 1, before.1 + 1));
    }
}

mod lamplight_phoenix {
    use super::board;
    use crate::support::{
        game::{move_card, plant_in_graveyard, Scenario},
        inspect::zone_of,
        play::{choose, select_card, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{game_object::ObjectId, zone::ZoneType},
    };

    /// Lamplight Phoenix dies with `others` already in the graveyard.
    fn phoenix_dies(others: &[&str]) -> (Scenario, ObjectId, Vec<ObjectId>) {
        let mut deck = vec!["Lamplight Phoenix"];
        deck.extend_from_slice(others);
        let mut s = board(&deck);
        let cards = others
            .iter()
            .map(|name| plant_in_graveyard(&mut s, 0, name))
            .collect();
        let perm = s.force_permanent_on_battlefield(0, "Lamplight Phoenix");
        let phoenix = s.game().permanent_object(perm).unwrap();
        move_card(&mut s, phoenix, ZoneType::Graveyard);
        // Both seats pass to resolve the dies trigger, which stops at its payment.
        let mut seen = false;
        for _ in 0..6 {
            seen |= !s.game().state.stack_objects.is_empty();
            if s.action_space().kind != ActionSpaceKind::Priority
                || (seen && s.game().state.stack_objects.is_empty())
            {
                break;
            }
            s.pass_priority();
        }
        (s, phoenix, cards)
    }

    fn offers_payment(s: &Scenario) -> bool {
        s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::Decline { .. }))
    }

    #[test]
    fn evidence_returns_it_tapped_and_exiles_both_costs() {
        let (mut s, phoenix, cards) = phoenix_dies(&["Hill Giant", "Mountain"]);
        assert!(offers_payment(&s));
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        select_card(&mut s, cards[0]);
        settle(&mut s);
        assert_eq!(zone_of(&s, cards[0]), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, cards[1]), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, phoenix), Some(ZoneType::Battlefield));
        let perm = s.battlefield_permanents_named(0, "Lamplight Phoenix")[0];
        assert!(s.game().state.permanents[perm].as_ref().unwrap().tapped);
    }

    #[test]
    fn declining_leaves_everything_in_the_graveyard() {
        let (mut s, phoenix, cards) = phoenix_dies(&["Hill Giant"]);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, phoenix), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, cards[0]), Some(ZoneType::Graveyard));
    }

    /// Ruling: if Phoenix leaves the graveyard while its trigger is on the stack, the cost
    /// cannot be paid (CR 118.3), so nothing is offered and it stays exiled.
    #[test]
    fn exiled_in_response_it_cannot_return() {
        let mut s = board(&["Lamplight Phoenix", "Hill Giant"]);
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        let perm = s.force_permanent_on_battlefield(0, "Lamplight Phoenix");
        let phoenix = s.game().permanent_object(perm).unwrap();
        move_card(&mut s, phoenix, ZoneType::Graveyard);
        for _ in 0..4 {
            if !s.game().state.stack_objects.is_empty() {
                break;
            }
            s.pass_priority();
        }
        assert!(
            !s.game().state.stack_objects.is_empty(),
            "dies trigger on stack"
        );
        move_card(&mut s, phoenix, ZoneType::Exile);
        settle(&mut s);
        assert!(!offers_payment(&s));
        assert_eq!(zone_of(&s, phoenix), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, giant), Some(ZoneType::Graveyard));
        assert!(s
            .battlefield_permanents_named(0, "Lamplight Phoenix")
            .is_empty());
    }

    /// Ruling 4c2a8dff1249 / CR 701.59a: Phoenix is exiled as part of the same cost, so it
    /// cannot count toward its own evidence.
    #[test]
    fn it_cannot_exile_itself_as_evidence() {
        let (mut s, phoenix, cards) = phoenix_dies(&["Bear Cub"]);
        assert!(s
            .action_space()
            .actions
            .iter()
            .all(|a| matches!(a, Action::Decline { .. })));
        settle(&mut s);
        assert_eq!(zone_of(&s, phoenix), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, cards[0]), Some(ZoneType::Graveyard));
    }
}

/// Festerleech's pump is limited to once each turn (CR 602.5b "activate only
/// once each turn"), and a pumped body mills two only on combat damage to a
/// player.
#[test]
fn festerleech_pumps_once_each_turn() {
    use crate::support::{
        game::{clear_summoning_sickness, enter_battlefield},
        inspect::{can_activate, pt_modifications},
    };

    let mut s = five_color_setup(&["Festerleech"]);
    let leech = enter_battlefield(&mut s, "Festerleech");
    clear_summoning_sickness(&mut s, leech);
    activate(&mut s, leech, 0);
    resolve_everything(&mut s);
    assert_eq!(pt_modifications(&s, leech), (2, 2));
    assert!(
        !can_activate(&s, leech),
        "second pump in one turn is illegal"
    );
}

/// Forensic Researcher untaps only *another* permanent, and its evidence
/// ability taps an opposing creature only after exiling mana value 3.
#[test]
fn forensic_researcher_untaps_others_and_taps_with_evidence() {
    use crate::support::{
        game::{clear_summoning_sickness, plant_in_graveyard},
        inspect::{offered_targets, tapped},
        play::tap,
    };

    let mut s = five_color_setup(&["Forensic Researcher", "Novice Inspector", "Lightning Bolt"]);
    let researcher = put_onto_battlefield(&mut s, 0, "Forensic Researcher");
    clear_summoning_sickness(&mut s, researcher);
    let ally = put_onto_battlefield(&mut s, 0, "Novice Inspector");
    tap(&mut s, ally);
    activate(&mut s, researcher, 0);
    assert!(!offered_targets(&s).contains(&Target::Permanent(researcher)));
    assert!(s.choose_target(Target::Permanent(ally)));
    resolve_everything(&mut s);
    assert!(!tapped(&s, ally));
    assert!(tapped(&s, researcher));

    // Evidence ability: untap the researcher with another copy of the effect
    // is not needed; use a fresh scenario for the evidence cost.
    let mut s = five_color_setup(&["Forensic Researcher", "Novice Inspector", "Lightning Bolt"]);
    let researcher = put_onto_battlefield(&mut s, 0, "Forensic Researcher");
    clear_summoning_sickness(&mut s, researcher);
    let bear = put_onto_battlefield(&mut s, 1, "Novice Inspector");
    assert!(!crate::support::play::offers_ability(&mut s, researcher, 1));
    plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    assert!(
        !crate::support::play::offers_ability(&mut s, researcher, 1),
        "mana value 1 is below the evidence threshold"
    );
    let card = plant_in_graveyard(&mut s, 0, "Forensic Researcher");
    assert!(crate::support::play::offers_ability(&mut s, researcher, 1));
    activate(&mut s, researcher, 1);
    assert!(s.choose_target(Target::Permanent(bear)));
    select_card(&mut s, card);
    resolve_everything(&mut s);
    assert!(tapped(&s, bear));
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
}

/// CR 701.59a: paying an announced activation's collect evidence cost is
/// collecting evidence, so "whenever you collect evidence" triggers on it.
#[test]
fn announced_collect_evidence_cost_fires_collect_evidence_triggers() {
    use crate::support::{
        game::{clear_summoning_sickness, plant_in_graveyard},
        inspect::card_of,
    };

    let mut s = five_color_setup(&["Forensic Researcher", "Novice Inspector", "Gray Ogre"]);
    let researcher = put_onto_battlefield(&mut s, 0, "Forensic Researcher");
    clear_summoning_sickness(&mut s, researcher);
    let watcher = put_onto_battlefield(&mut s, 0, "Gray Ogre");
    let source = card_of(&s, watcher);
    inject_ability(
        &mut s,
        source,
        TriggeredAbility {
            condition: TriggerCondition::Performs {
                who: Actor::You,
                any_of: vec![KeywordAction::CollectEvidence],
            },
            intervening_if: None,
            program: vec![Effect::gain_life(1)].into(),
        },
    );
    let bear = put_onto_battlefield(&mut s, 1, "Novice Inspector");
    let card = plant_in_graveyard(&mut s, 0, "Forensic Researcher");
    let life = s.life(0);
    activate(&mut s, researcher, 1);
    assert!(s.choose_target(Target::Permanent(bear)));
    select_card(&mut s, card);
    resolve_everything(&mut s);
    assert_eq!(s.life(0), life + 1);
}

/// Kraul Whipcracker destroys only a token an opponent controls: neither its
/// controller's token nor an opponent's nontoken permanent is a legal target.
#[test]
fn kraul_whipcracker_targets_only_opposing_tokens() {
    use crate::support::{inspect::offered_targets, play::enter_until_target};

    let mut s = five_color_setup(&["Kraul Whipcracker", "Novice Inspector"]);
    put_onto_battlefield(&mut s, 1, "Novice Inspector");
    s.game_mut()
        .create_token("token.clue", PlayerId(0))
        .unwrap();
    let theirs = s
        .game_mut()
        .create_token("token.clue", PlayerId(1))
        .unwrap();
    enter_until_target(&mut s, "Kraul Whipcracker");
    assert_eq!(offered_targets(&s), vec![Target::Permanent(theirs)]);
}

/// Inside Source makes a 2/2 white and blue Detective on entering.
#[test]
fn inside_source_creates_a_detective() {
    use crate::support::play::enter_and_settle;

    let mut s = five_color_setup(&["Inside Source"]);
    enter_and_settle(&mut s, "Inside Source");
    assert_eq!(
        s.battlefield_permanents_named(0, "Detective Token").len(),
        1
    );
}

/// Haazda Vigilante offers only your creatures with power 2 or less, on entering
/// and on attacking alike.
#[test]
fn haazda_vigilante_puts_a_counter_on_a_small_creature() {
    use crate::support::{inspect::offered_targets, play::enter_until_target};

    let mut s = five_color_setup(&["Haazda Vigilante", "Novice Inspector", "Furtive Courier"]);
    let small = put_onto_battlefield(&mut s, 0, "Novice Inspector");
    put_onto_battlefield(&mut s, 0, "Furtive Courier");
    put_onto_battlefield(&mut s, 1, "Novice Inspector");
    enter_until_target(&mut s, "Haazda Vigilante");
    assert_eq!(offered_targets(&s), vec![Target::Permanent(small)]);
    assert!(s.choose_target(Target::Permanent(small)));
    resolve_everything(&mut s);
    assert_eq!(counters(&s, small), 1);
}

/// Hotshot Investigators investigates only when it bounced a creature its
/// controller controlled.
#[test]
fn hotshot_investigators_investigates_only_for_your_own_creature() {
    use crate::support::play::enter_until_target;

    for (owner, clues) in [(1usize, 0usize), (0, 1)] {
        let mut s = five_color_setup(&["Hotshot Investigators", "Novice Inspector"]);
        let target = put_onto_battlefield(&mut s, owner, "Novice Inspector");
        let object = card_of(&s, target);
        resolve_everything(&mut s); // the Inspector's own entry Clue is the baseline
        let baseline = s.battlefield_permanents_named(owner, "Clue Token").len();
        enter_until_target(&mut s, "Hotshot Investigators");
        assert!(s.choose_target(Target::Permanent(target)));
        resolve_everything(&mut s);
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, object)),
            Some(ZoneType::Hand)
        );
        assert_eq!(
            s.battlefield_permanents_named(0, "Clue Token").len(),
            if owner == 0 { baseline + clues } else { clues }
        );
    }
}

/// Griffnaut Tracker's targets must share one graveyard (CR 115.3).
#[test]
fn griffnaut_tracker_exiles_cards_from_a_single_graveyard() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{offered_targets, zone_of},
        play::enter_until_target,
    };

    let mut s = five_color_setup(&["Griffnaut Tracker", "Lightning Bolt"]);
    let mine_a = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    let mine_b = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    let theirs = plant_in_graveyard(&mut s, 1, "Lightning Bolt");
    enter_until_target(&mut s, "Griffnaut Tracker");
    assert!(s.choose_target(Target::GraveyardCard(mine_a)));
    let remaining = offered_targets(&s);
    assert!(remaining.contains(&Target::GraveyardCard(mine_b)));
    assert!(!remaining.contains(&Target::GraveyardCard(theirs)));
    assert!(s.choose_target(Target::GraveyardCard(mine_b)));
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, mine_a), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, mine_b), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, theirs), Some(ZoneType::Graveyard));
}

/// Gleaming Geardrake investigates on entering and grows whenever you sacrifice
/// an artifact, a Clue included.
#[test]
fn gleaming_geardrake_grows_when_you_sacrifice_an_artifact() {
    use crate::support::play::enter_and_settle;

    let mut s = five_color_setup(&["Gleaming Geardrake"]);
    let drake = enter_and_settle(&mut s, "Gleaming Geardrake");
    let drake = permanent_of(&s, drake).unwrap();
    let clue = s.battlefield_permanents_named(0, "Clue Token")[0];
    activate(&mut s, clue, 0);
    resolve_everything(&mut s);
    assert_eq!(counters(&s, drake), 1);
}

/// Jaded Analyst loses defender and gains vigilance on the second draw only.
#[test]
fn jaded_analyst_wakes_up_on_the_second_draw() {
    use crate::support::inspect::keywords;
    use managym::state::card::Keyword;

    let mut s = five_color_setup(&["Jaded Analyst"]);
    let analyst = put_onto_battlefield(&mut s, 0, "Jaded Analyst");
    s.game_mut().draw_cards(PlayerId(0), 1);
    resolve_everything(&mut s);
    assert!(keywords(&s, analyst).has(Keyword::Defender));
    s.game_mut().draw_cards(PlayerId(0), 1);
    resolve_everything(&mut s);
    assert!(!keywords(&s, analyst).has(Keyword::Defender));
    assert!(keywords(&s, analyst).has(Keyword::Vigilance));
}

/// Harried Dronesmith's hasty Thopter is sacrificed at your next end step.
#[test]
fn harried_dronesmith_thopter_is_sacrificed_at_end_step() {
    use crate::support::inspect::keywords;
    use managym::state::card::Keyword;

    let mut s = five_color_setup(&["Harried Dronesmith"]);
    put_onto_battlefield(&mut s, 0, "Harried Dronesmith");
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    resolve_everything(&mut s);
    let thopter = s.battlefield_permanents_named(0, "Thopter Token")[0];
    assert!(keywords(&s, thopter).has(Keyword::Haste));
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Thopter Token")
        .is_empty());
}

/// Furtive Courier loots when it attacks and is unblockable only after an
/// artifact was sacrificed this turn.
#[test]
fn furtive_courier_loots_on_attack() {
    use crate::support::{game::clear_summoning_sickness, inspect::hand, play::attack_with};

    let mut s = five_color_setup(&["Furtive Courier", "Gray Ogre"]);
    let courier = put_onto_battlefield(&mut s, 0, "Furtive Courier");
    clear_summoning_sickness(&mut s, courier);
    s.advance_to_step(StepKind::DeclareAttackers);
    let cards = hand(&s, 0).len();
    let graveyard = s.zone_size(0, ZoneType::Graveyard);
    attack_with(&mut s, courier);
    resolve_everything(&mut s);
    assert_eq!(hand(&s, 0).len(), cards);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), graveyard + 1);
}

/// Gearbane Orangutan's modes: destroy an artifact, or sacrifice one for two
/// counters.
#[test]
fn gearbane_orangutan_destroys_or_sacrifices_an_artifact() {
    use crate::support::play::choose_mode;

    let mut s = five_color_setup(&["Gearbane Orangutan", "Gravestone Strider"]);
    let theirs = put_onto_battlefield(&mut s, 1, "Gravestone Strider");
    let ape = put_onto_battlefield(&mut s, 0, "Gearbane Orangutan");
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    assert!(s.choose_target(Target::Permanent(theirs)));
    resolve_everything(&mut s);
    assert!(s
        .battlefield_permanents_named(1, "Gravestone Strider")
        .is_empty());
    assert_eq!(counters(&s, ape), 0);

    let mut s = five_color_setup(&["Gearbane Orangutan", "Gravestone Strider"]);
    put_onto_battlefield(&mut s, 0, "Gravestone Strider");
    let ape = put_onto_battlefield(&mut s, 0, "Gearbane Orangutan");
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 1);
    resolve_everything(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Gravestone Strider")
        .is_empty());
    assert_eq!(counters(&s, ape), 2);
}

/// Gravestone Strider's mana ability is once each turn; from the graveyard it
/// exiles a card from a graveyard.
#[test]
fn gravestone_strider_mana_once_and_graveyard_exile() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{can_cast, owned_card},
        play::{activate_card, choose_mode},
    };

    let mut s = five_color_setup(&["Gravestone Strider", "Lightning Bolt"]);
    let strider = put_onto_battlefield(&mut s, 0, "Gravestone Strider");
    s.set_player_mana_pool(0, "1");
    cast_owned(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    crate::support::play::choose(&mut s, |a| {
        matches!(a, Action::ActivateAbility { permanent, .. } | Action::TapForMana { permanent, .. }
            if *permanent == strider)
    });
    choose_mode(&mut s, 3);
    settle(&mut s);
    s.assert_life(1, 17);
    s.set_player_mana_pool(0, "1");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, owned_card(&s, 0, "Lightning Bolt")));

    let mut s = five_color_setup(&["Gravestone Strider", "Lightning Bolt"]);
    let dead = plant_in_graveyard(&mut s, 0, "Gravestone Strider");
    let bolt = plant_in_graveyard(&mut s, 1, "Lightning Bolt");
    s.set_player_mana_pool(0, "2");
    activate_card(&mut s, dead, 1);
    assert!(s.choose_target(Target::GraveyardCard(bolt)));
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, dead), Some(ZoneType::Exile));
}

/// Homicide Investigator investigates once per turn, and only for nontoken
/// creatures.
#[test]
fn homicide_investigator_investigates_once_each_turn_for_nontoken_deaths() {
    use crate::support::play::{bolt, settle_targeting_opponent};

    let mut s = five_color_setup(&[
        "Homicide Investigator",
        "Gray Ogre",
        "Lightning Bolt",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Homicide Investigator");
    let token = s
        .game_mut()
        .create_token("token.spirit_1_1_wb_flying", PlayerId(0));
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre2 = s.force_permanent_on_battlefield(0, "Gray Ogre");
    bolt(&mut s, token.expect("token"));
    settle_targeting_opponent(&mut s);
    assert!(s.battlefield_permanents_named(0, "Clue Token").is_empty());
    bolt(&mut s, ogre);
    settle_targeting_opponent(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    bolt(&mut s, ogre2);
    settle_targeting_opponent(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
}

/// Kellan attacks: destroys an artifact and draws only if its controller
/// controlled it.
#[test]
fn kellan_destroys_an_artifact_and_draws_only_for_its_own() {
    use crate::support::{game::clear_summoning_sickness, inspect::hand, play::attack_with};

    for (owner, draws) in [(1usize, 0usize), (0, 1)] {
        let mut s = five_color_setup(&["Kellan, Inquisitive Prodigy", "Novice Inspector"]);
        let kellan = put_onto_battlefield(&mut s, 0, "Kellan, Inquisitive Prodigy");
        clear_summoning_sickness(&mut s, kellan);
        let clue = {
            let c = put_onto_battlefield(&mut s, owner, "Novice Inspector");
            resolve_everything(&mut s);
            let _ = c;
            s.battlefield_permanents_named(owner, "Clue Token")[0]
        };
        s.advance_to_step(StepKind::DeclareAttackers);
        let cards = hand(&s, 0).len();
        attack_with(&mut s, kellan);
        assert!(s.choose_target(Target::Permanent(clue)));
        resolve_everything(&mut s);
        assert!(s
            .battlefield_permanents_named(owner, "Clue Token")
            .is_empty());
        assert_eq!(hand(&s, 0).len(), cards + draws);
    }
}

/// Hedge Whisperer's evidence ability turns a land into a 5/5 green Plant Boar
/// haste creature that is still a land.
#[test]
fn hedge_whisperer_animates_a_land_while_tapped() {
    use crate::support::{
        game::{clear_summoning_sickness, plant_in_graveyard},
        inspect::{keywords, tapped},
    };
    use managym::state::card::Keyword;

    let mut s = five_color_setup(&["Hedge Whisperer", "Forest", "Glint Weaver"]);
    let whisperer = put_onto_battlefield(&mut s, 0, "Hedge Whisperer");
    clear_summoning_sickness(&mut s, whisperer);
    let forest = put_onto_battlefield(&mut s, 0, "Forest");
    let fuel = plant_in_graveyard(&mut s, 0, "Glint Weaver");
    s.set_player_mana_pool(0, "3G");
    activate(&mut s, whisperer, 0);
    assert!(s.choose_target(Target::Permanent(forest)));
    select_card(&mut s, fuel);
    crate::support::play::pay_rest(&mut s);
    resolve_everything(&mut s);
    let c = s.game().characteristics(forest);
    assert!(c.types.is_creature() && c.types.is_land());
    assert_eq!((c.power, c.toughness), (5, 5));
    assert!(keywords(&s, forest).has(Keyword::Haste));
    assert!(tapped(&s, whisperer));
    assert_eq!(zone_of(&s, fuel), Some(ZoneType::Exile));
}

/// Judith gives the spell deathtouch and lifelink, or makes an Imp whose death
/// costs each opponent 2.
#[test]
fn judith_grants_the_spell_keywords_or_makes_an_imp() {
    use crate::support::play::choose_mode;

    let mut s = five_color_setup(&[
        "Judith, Carnage Connoisseur",
        "Izoni, Center of the Web",
        "Lightning Bolt",
    ]);
    put_onto_battlefield(&mut s, 0, "Judith, Carnage Connoisseur");
    let big = put_onto_battlefield(&mut s, 1, "Izoni, Center of the Web");
    s.set_player_mana_pool(0, "R");
    let life = s.life(0);
    cast_owned(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(big)));
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(1, "Izoni, Center of the Web")
        .is_empty());
    assert_eq!(s.life(0), life + 3);

    let mut s = five_color_setup(&["Judith, Carnage Connoisseur", "Lightning Bolt"]);
    put_onto_battlefield(&mut s, 0, "Judith, Carnage Connoisseur");
    s.set_player_mana_pool(0, "R");
    cast_owned(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 1);
    settle(&mut s);
    let imp = s.battlefield_permanents_named(0, "Imp Token")[0];
    let opp = s.life(1);
    s.set_player_mana_pool(0, "R");
    cast_owned(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(imp)));
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Imp Token").is_empty());
    assert_eq!(s.life(1), opp - 2);
}

/// Glint Weaver splits three counters across its targets, then gains life
/// equal to the greatest toughness among creatures its controller controls.
#[test]
fn glint_weaver_distributes_counters_then_gains_life() {
    use crate::support::play::enter_until_target;

    let mut s = five_color_setup(&[
        "Glint Weaver",
        "Izoni, Center of the Web",
        "Novice Inspector",
    ]);
    let big = put_onto_battlefield(&mut s, 0, "Izoni, Center of the Web");
    let small = put_onto_battlefield(&mut s, 0, "Novice Inspector");
    let life = s.life(0);
    enter_until_target(&mut s, "Glint Weaver");
    assert!(s.choose_target(Target::Permanent(big)));
    assert!(s.choose_target(Target::Permanent(small)));
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    resolve_everything(&mut s);
    assert_eq!(counters(&s, big) + counters(&s, small), 3);
    assert!(counters(&s, big) >= 1 && counters(&s, small) >= 1);
    assert_eq!(s.life(0), life + 4 + counters(&s, big));
}

/// Izoni makes two Spiders for evidence 4 and turns four tokens into cards.
#[test]
fn izoni_collects_evidence_for_spiders_and_sacrifices_four_tokens() {
    use crate::support::{
        game::{clear_summoning_sickness, plant_in_graveyard},
        inspect::hand,
    };

    let mut s = five_color_setup(&[
        "Izoni, Center of the Web",
        "Glint Weaver",
        "Novice Inspector",
    ]);
    let fuel = plant_in_graveyard(&mut s, 0, "Glint Weaver");
    let izoni = put_onto_battlefield(&mut s, 0, "Izoni, Center of the Web");
    clear_summoning_sickness(&mut s, izoni);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, fuel);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, fuel), Some(ZoneType::Exile));
    assert_eq!(s.battlefield_permanents_named(0, "Spider Token").len(), 2);

    // Four tokens: two Spiders and two Clues.
    s.game_mut().create_token("token.clue", PlayerId(0));
    s.game_mut().create_token("token.clue", PlayerId(0));
    let (cards, life) = (hand(&s, 0).len(), s.life(0));
    activate(&mut s, izoni, 0);
    crate::support::play::select_cost_cards(&mut s);
    resolve_everything(&mut s);
    assert!(s.battlefield_permanents_named(0, "Spider Token").is_empty());
    assert_eq!(hand(&s, 0).len(), cards + 2);
    assert_eq!(s.life(0), life + 2);
}

/// Murders at Karlov Manor Disguise creatures: each is cast face down for {3}
/// (CR 702.168a) and its "turned face up" ability fires when the special
/// action turns it up (CR 708.8).
mod disguise_creatures {
    use crate::support::{
        game::{five_color_setup, move_to_hand, pin_library_top, put_onto_battlefield, Scenario},
        inspect::{counters, hand, now},
        play::{cast_profile, choose, resolve_everything, settle, spend_colorless},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{
            card::SpellProfile,
            game_object::{ObjectId, PermanentId, Target},
            zone::ZoneType,
        },
    };

    fn face_down(s: &mut Scenario, name: &str) -> (ObjectId, PermanentId) {
        let card = move_to_hand(s, name);
        s.set_player_mana_pool(0, "3");
        cast_profile(s, card, SpellProfile::FaceDown);
        spend_colorless(s);
        settle(s);
        let object = now(s, card);
        let permanent = s.game().state.permanent_of(object).expect("entered");
        (object, permanent)
    }

    fn turn_up(s: &mut Scenario, pool: &str) {
        s.set_player_mana_pool(0, pool);
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(s, |a| matches!(a, Action::TurnFaceUp { .. }));
        while s.action_space().kind == ActionSpaceKind::PayOrNot {
            choose(s, |a| matches!(a, Action::PayCost { .. }));
        }
    }

    #[test]
    fn codebreaker_copies_reprice_at_each_priority_and_charge_the_selected_copy() {
        use crate::support::game::plant_in_graveyard;
        let name = "Fugitive Codebreaker";
        let mut s = five_color_setup(&[name, "Lightning Bolt", "Hill Giant", "Forest"]);
        let (first, _) = face_down(&mut s, name);
        let (second, _) = face_down(&mut s, name);
        plant_in_graveyard(&mut s, 1, "Lightning Bolt");
        plant_in_graveyard(&mut s, 0, "Hill Giant");
        s.set_player_mana_pool(0, "4R");
        let offers = |s: &mut Scenario| {
            s.game_mut().scenario_refresh_priority().unwrap();
            s.game_mut()
                .action_space()
                .unwrap()
                .actions
                .iter()
                .filter_map(|a| match a {
                    Action::TurnFaceUp { object, .. } => Some(*object),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert!(offers(&mut s).is_empty());
        plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        assert_eq!(offers(&mut s), [first, second]);
        s.game_mut().mana_payment[0] = super::ManaPayment::Auto;
        choose(
            &mut s,
            |a| matches!(a, Action::TurnFaceUp { object, .. } if *object == second),
        );
        assert!(s.game().state[first].is_face_down());
        assert!(!s.game().state[second].is_face_down());
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    }

    #[test]
    fn codebreaker_with_an_empty_hand_still_draws_three() {
        let mut s = five_color_setup(&["Fugitive Codebreaker", "Forest", "Forest", "Forest"]);
        let (object, _) = face_down(&mut s, "Fugitive Codebreaker");
        assert!(s.game().state[object].is_face_down());
        for card in hand(&s, 0) {
            crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
        }
        turn_up(&mut s, "5R");
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 3);
    }

    #[test]
    fn forum_familiar_bounces_another_permanent_and_grows() {
        let mut s = five_color_setup(&["Forum Familiar", "Gray Ogre"]);
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        let (_, familiar) = face_down(&mut s, "Forum Familiar");
        turn_up(&mut s, "1W");
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_everything(&mut s);
        assert_eq!(counters(&s, familiar), 1);
        assert_eq!(s.game().characteristics(familiar).power, 2);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    }

    #[test]
    fn gadget_technician_makes_a_thopter_entering_and_turning_up() {
        let mut s = five_color_setup(&["Gadget Technician"]);
        let _ = face_down(&mut s, "Gadget Technician");
        assert!(s
            .battlefield_permanents_named(0, "Thopter Token")
            .is_empty());
        turn_up(&mut s, "UU");
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Thopter Token").len(), 1);

        let mut s = five_color_setup(&["Gadget Technician"]);
        let card = move_to_hand(&mut s, "Gadget Technician");
        s.set_player_mana_pool(0, "2UR");
        cast_profile(&mut s, card, SpellProfile::Front);
        settle(&mut s);
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Thopter Token").len(), 1);
    }

    #[test]
    fn granite_witness_taps_or_untaps_a_creature_when_turned_up() {
        let mut s = five_color_setup(&["Granite Witness", "Gray Ogre"]);
        let ogre = put_onto_battlefield(&mut s, 1, "Gray Ogre");
        let (_, _) = face_down(&mut s, "Granite Witness");
        turn_up(&mut s, "WW");
        assert!(s.choose_target(Target::Permanent(ogre)));
        crate::support::play::pass_until(&mut s, ActionSpaceKind::Modal);
        crate::support::play::choose_mode(&mut s, 0);
        resolve_everything(&mut s);
        assert!(s.game().state.permanents[ogre].as_ref().unwrap().tapped);
    }

    #[test]
    fn greenbelt_radical_counters_every_creature_and_grants_trample() {
        let mut s = five_color_setup(&["Greenbelt Radical", "Gray Ogre"]);
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        let (_, radical) = face_down(&mut s, "Greenbelt Radical");
        turn_up(&mut s, "5GG");
        resolve_everything(&mut s);
        assert_eq!(counters(&s, ogre), 1);
        assert_eq!(counters(&s, radical), 1);
        assert!(
            crate::support::inspect::keywords(&s, ogre).has(managym::state::card::Keyword::Trample)
        );
    }

    #[test]
    fn faerie_snoop_keeps_one_of_the_top_two_and_bins_the_other() {
        let mut s = five_color_setup(&["Faerie Snoop", "Forest", "Island"]);
        let (_, _) = face_down(&mut s, "Faerie Snoop");
        let pinned = pin_library_top(&mut s, 0, &["Forest", "Island"]);
        let cards = hand(&s, 0).len();
        let yard = s.zone_size(0, ZoneType::Graveyard);
        turn_up(&mut s, "1UU");
        crate::support::play::pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        crate::support::play::select_card(&mut s, pinned[0]);
        resolve_everything(&mut s);
        assert_eq!(hand(&s, 0).len(), cards + 1);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), yard + 1);
        assert_eq!(
            crate::support::inspect::zone_of(&s, pinned[1]),
            Some(ZoneType::Graveyard)
        );
    }

    #[test]
    fn flourishing_bloom_kin_fetches_two_forests_one_tapped_one_to_hand() {
        let mut s = five_color_setup(&["Flourishing Bloom-Kin", "Forest"]);
        // A 0/0 face up, it needs a Forest already in play to survive turning up.
        put_onto_battlefield(&mut s, 0, "Forest");
        let (_, kin) = face_down(&mut s, "Flourishing Bloom-Kin");
        let pinned = pin_library_top(&mut s, 0, &["Forest", "Forest"]);
        let forests = s.battlefield_permanents_named(0, "Forest").len();
        let cards = hand(&s, 0).len();
        turn_up(&mut s, "4G");
        crate::support::play::pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        crate::support::play::select_card(&mut s, pinned[0]);
        crate::support::play::pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        crate::support::play::select_card(&mut s, pinned[1]);
        resolve_everything(&mut s);
        let on_field = s.battlefield_permanents_named(0, "Forest");
        assert_eq!(on_field.len(), forests + 1);
        assert_eq!(hand(&s, 0).len(), cards + 1);
        assert_eq!(s.game().characteristics(kin).power, on_field.len() as i32);
    }

    /// Bloom-Kin finding only one Forest puts it onto the battlefield tapped
    /// and leaves nothing for the hand.
    #[test]
    fn flourishing_bloom_kin_with_a_single_forest_taps_it_and_adds_no_hand_card() {
        let mut s = five_color_setup(&["Flourishing Bloom-Kin", "Forest", "Gray Ogre"]);
        put_onto_battlefield(&mut s, 0, "Forest");
        let (_, _kin) = face_down(&mut s, "Flourishing Bloom-Kin");
        let pinned = pin_library_top(&mut s, 0, &["Forest", "Gray Ogre"]);
        let forests = s.battlefield_permanents_named(0, "Forest").len();
        let cards = hand(&s, 0).len();
        turn_up(&mut s, "4G");
        crate::support::play::pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        crate::support::play::select_card(&mut s, pinned[0]);
        resolve_everything(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Forest").len(),
            forests + 1
        );
        assert_eq!(hand(&s, 0).len(), cards);
    }

    /// Forum Familiar's ability does nothing when its target is illegal on resolution.
    #[test]
    fn forum_familiar_does_nothing_when_its_target_is_gone_on_resolution() {
        let mut s = five_color_setup(&["Forum Familiar", "Gray Ogre", "Unauthorized Exit"]);
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        let (_, familiar) = face_down(&mut s, "Forum Familiar");
        turn_up(&mut s, "1W");
        assert!(s.choose_target(Target::Permanent(ogre)));
        let exit = crate::support::game::force_new_card_in_hand(&mut s, 0, "Unauthorized Exit");
        s.set_player_mana_pool(0, "1U");
        crate::support::play::cast_card(&mut s, exit);
        assert!(s.choose_target(Target::Permanent(ogre)));
        crate::support::play::resolve_top(&mut s);
        crate::assert_surveil_one(&mut s);
        resolve_everything(&mut s);
        assert_eq!(counters(&s, familiar), 0);
    }

    #[test]
    fn hunted_bonebrute_gives_dogs_and_drains_three_on_death() {
        let mut s = five_color_setup(&["Hunted Bonebrute", "Lightning Bolt"]);
        crate::support::play::enter_until_target(&mut s, "Hunted Bonebrute");
        assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Dog Token").len(), 2);
        let brute = s.battlefield_permanents_named(0, "Hunted Bonebrute")[0];
        let life = s.life(1);
        s.set_player_mana_pool(0, "R");
        crate::support::play::cast_owned(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Permanent(brute)));
        resolve_everything(&mut s);
        assert_eq!(s.life(1), life - 3);
    }

    #[test]
    fn karlov_watchdog_pumps_a_three_creature_attack() {
        use crate::support::{game::clear_summoning_sickness, play::attack_with_group};
        let mut s = five_color_setup(&["Karlov Watchdog", "Gray Ogre"]);
        let dog = put_onto_battlefield(&mut s, 0, "Karlov Watchdog");
        let a = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        let b = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        for p in [dog, a, b] {
            clear_summoning_sickness(&mut s, p);
        }
        s.advance_to_step(managym::flow::turn::StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[dog, a, b]);
        resolve_everything(&mut s);
        assert_eq!(s.game().characteristics(dog).power, 4);
        assert_eq!(s.game().characteristics(a).power, 3);
    }

    #[test]
    fn karlov_watchdog_stops_opponents_turning_up_on_its_controllers_turn() {
        let mut t = five_color_setup(&["Karlov Watchdog", "Forum Familiar"]);
        let _ = put_onto_battlefield(&mut t, 1, "Karlov Watchdog");
        let (_, _) = face_down(&mut t, "Forum Familiar");
        t.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
        t.set_player_mana_pool(0, "1W");
        t.game_mut().scenario_refresh_priority().unwrap();
        // Watchdog's controller holds priority on their own turn; pass to seat 0.
        t.pass_priority();
        assert!(!t
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::TurnFaceUp { .. })));
        // On seat 0's own turn the restriction is gone.
        t.advance_to_active_step(0, managym::flow::turn::StepKind::Upkeep);
        t.set_player_mana_pool(0, "1W");
        t.game_mut().scenario_refresh_priority().unwrap();
        assert!(t
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::TurnFaceUp { .. })));
    }
}

mod damage_threshold_creatures {
    use super::*;

    fn clues(s: &Scenario) -> usize {
        s.battlefield_permanents_named(0, "Clue Token").len()
    }

    fn burn(s: &mut Scenario, spell: &str, target: PermanentId) {
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        cast_owned(s, spell);
        assert!(s.choose_target(Target::Permanent(target)));
        resolve_everything(s);
    }

    #[test]
    fn innocent_bystander_investigates_when_dealt_three_at_once() {
        let mut s = five_color_setup(&["Innocent Bystander", "Lightning Bolt"]);
        let bystander = put_onto_battlefield(&mut s, 0, "Innocent Bystander");
        burn(&mut s, "Lightning Bolt", bystander);
        assert_eq!(clues(&s), 1);
    }

    #[test]
    fn innocent_bystander_ignores_damage_split_across_events() {
        let mut s = five_color_setup(&["Innocent Bystander", "Shock", "Shock"]);
        let bystander = put_onto_battlefield(&mut s, 0, "Innocent Bystander");
        set_counters(&mut s, bystander, CounterKind::PlusOnePlusOne, 4);
        burn(&mut s, "Shock", bystander);
        burn(&mut s, "Shock", bystander);
        assert_eq!(clues(&s), 0, "2 + 2 in separate events is not 3 at once");
    }
}

mod suspect_swap_creatures {
    use super::*;
    use crate::support::inspect::permanent;
    use managym::state::permanent::Designation;

    fn suspected(s: &Scenario, id: PermanentId) -> bool {
        permanent(s, id).has_designation(Designation::Suspected)
    }

    #[test]
    fn frantic_scapegoat_suspects_itself_when_it_enters() {
        let mut s = five_color_setup(&["Frantic Scapegoat"]);
        let goat = put_onto_battlefield(&mut s, 0, "Frantic Scapegoat");
        resolve_everything(&mut s);
        assert!(suspected(&s, goat));
    }

    #[test]
    fn frantic_scapegoat_passes_suspicion_to_a_creature_that_enters() {
        let mut s = five_color_setup(&["Frantic Scapegoat", "Hill Giant"]);
        let goat = put_onto_battlefield(&mut s, 0, "Frantic Scapegoat");
        resolve_everything(&mut s);
        let giant = put_onto_battlefield(&mut s, 0, "Hill Giant");
        crate::support::play::pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        {
            let o = permanent(&s, giant).object;
            crate::support::play::select_card(&mut s, o);
        }
        resolve_everything(&mut s);
        assert!(suspected(&s, giant));
        assert!(!suspected(&s, goat), "the Scapegoat is no longer suspected");
    }

    #[test]
    fn frantic_scapegoat_does_nothing_once_it_is_no_longer_suspected() {
        let mut s = five_color_setup(&["Frantic Scapegoat", "Hill Giant", "Hill Giant"]);
        let goat = put_onto_battlefield(&mut s, 0, "Frantic Scapegoat");
        resolve_everything(&mut s);
        let first = put_onto_battlefield(&mut s, 0, "Hill Giant");
        crate::support::play::pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        {
            let o = permanent(&s, first).object;
            crate::support::play::select_card(&mut s, o);
        }
        resolve_everything(&mut s);
        let second = put_onto_battlefield(&mut s, 0, "Hill Giant");
        resolve_everything(&mut s);
        assert!(!suspected(&s, goat) && !suspected(&s, second));
    }

    /// CR 701.60b, 608.2c: suspecting a creature already suspected does
    /// nothing, so "if you do" is false and the Scapegoat stays suspected.
    #[test]
    fn frantic_scapegoat_stays_suspected_when_the_entrant_already_was() {
        let mut s = five_color_setup(&["Frantic Scapegoat", "Hill Giant"]);
        let goat = put_onto_battlefield(&mut s, 0, "Frantic Scapegoat");
        resolve_everything(&mut s);
        let giant = put_onto_battlefield(&mut s, 0, "Hill Giant");
        s.game_mut().state.permanents[giant]
            .as_mut()
            .unwrap()
            .set_designation(Designation::Suspected, true);
        crate::support::play::pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        {
            let o = permanent(&s, giant).object;
            crate::support::play::select_card(&mut s, o);
        }
        resolve_everything(&mut s);
        assert!(suspected(&s, giant));
        assert!(suspected(&s, goat), "nothing became suspected this way");
    }

    /// Two creatures entering together are one batch (CR 603.2c): the Scapegoat
    /// triggers once, suspects only the one chosen, and stops being suspected.
    #[test]
    fn frantic_scapegoat_suspects_only_one_of_two_simultaneous_entrants() {
        use crate::support::play::cast;
        let mut s = five_color_setup(&["Frantic Scapegoat", "Lingering Souls"]);
        let goat = put_onto_battlefield(&mut s, 0, "Frantic Scapegoat");
        resolve_everything(&mut s);
        s.set_player_mana_pool(0, "2W");
        cast(&mut s, "Lingering Souls");
        crate::support::play::pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let spirits = s.battlefield_permanents_named(0, "Spirit Token");
        assert_eq!(spirits.len(), 2, "both Spirit tokens entered together");
        let chosen = permanent(&s, spirits[0]).object;
        crate::support::play::select_card(&mut s, chosen);
        resolve_everything(&mut s);
        assert!(suspected(&s, spirits[0]));
        assert!(!suspected(&s, spirits[1]));
        assert!(!suspected(&s, goat));
    }

    /// CR 608.2b: an entrant gone before resolution leaves nothing to
    /// suspect, so the Scapegoat stays suspected.
    #[test]
    fn frantic_scapegoat_stays_suspected_when_the_entrant_left_first() {
        let mut s = five_color_setup(&["Frantic Scapegoat", "Hill Giant"]);
        let goat = put_onto_battlefield(&mut s, 0, "Frantic Scapegoat");
        resolve_everything(&mut s);
        let giant = put_onto_battlefield(&mut s, 0, "Hill Giant");
        let object = permanent(&s, giant).object;
        crate::support::game::move_card(&mut s, object, managym::state::zone::ZoneType::Graveyard);
        resolve_everything(&mut s);
        assert!(suspected(&s, goat));
    }
}

mod face_down_spell_discount {
    use super::*;
    use crate::support::{
        game::{clear_summoning_sickness, move_to_hand},
        play::{attack_with_group, cast_profiles},
    };
    use managym::state::card::SpellProfile;

    const MASKMAKER: &str = "Goblin Maskmaker";
    const BRANCH: &str = "Branch of Vitu-Ghazi";

    fn attack_with_maskmakers(s: &mut Scenario, count: usize) {
        let makers: Vec<_> = (0..count)
            .map(|_| {
                let id = s.force_permanent_on_battlefield(0, MASKMAKER);
                clear_summoning_sickness(s, id);
                id
            })
            .collect();
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(s, &makers);
        settle(s);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
    }

    fn face_down_castable(s: &mut Scenario, pool: &str) -> bool {
        let card = move_to_hand(s, BRANCH);
        s.set_player_mana_pool(0, pool);
        cast_profiles(s, card).contains(&SpellProfile::FaceDown)
    }

    /// CR 708.2, 601.2f: the face-down cast costs {3}; one Maskmaker makes it {2}.
    #[test]
    fn goblin_maskmaker_attack_discounts_a_face_down_cast_by_one() {
        let mut s = five_color_setup(&[MASKMAKER, BRANCH]);
        s.advance_to_active_step(0, StepKind::Main);
        assert!(
            !face_down_castable(&mut s, "2"),
            "no discount before attacking"
        );
        let mut s = five_color_setup(&[MASKMAKER, BRANCH]);
        attack_with_maskmakers(&mut s, 1);
        assert!(face_down_castable(&mut s, "2"));
        assert!(!face_down_castable(&mut s, "1"));
    }

    #[test]
    fn goblin_maskmaker_discounts_stack_per_attacking_maskmaker() {
        let mut s = five_color_setup(&[MASKMAKER, BRANCH]);
        attack_with_maskmakers(&mut s, 2);
        assert!(face_down_castable(&mut s, "1"));
    }

    /// CR 514.2: the discount lasts until end of turn, so it is gone next turn.
    #[test]
    fn goblin_maskmaker_discount_ends_at_cleanup() {
        let mut s = five_color_setup(&[MASKMAKER, BRANCH]);
        attack_with_maskmakers(&mut s, 1);
        assert!(face_down_castable(&mut s, "2"));
        crate::support::play::next_precombat_main_of(&mut s, 0);
        assert!(!face_down_castable(&mut s, "2"));
    }

    #[test]
    fn goblin_maskmaker_does_not_discount_the_face_up_cast() {
        let mut s = five_color_setup(&[MASKMAKER, "Hill Giant"]);
        attack_with_maskmakers(&mut s, 1);
        let giant = move_to_hand(&mut s, "Hill Giant");
        s.set_player_mana_pool(0, "2R");
        assert!(!cast_profiles(&mut s, giant).contains(&SpellProfile::Front));
        s.set_player_mana_pool(0, "3R");
        assert!(cast_profiles(&mut s, giant).contains(&SpellProfile::Front));
    }

    #[test]
    fn maskmakers_stack_with_a_one_shot_spent_only_on_the_face_down_cast() {
        use crate::support::play::cast_profile;
        use managym::state::{
            cost_modification::{CostModification, CostSubject},
            effect::{Affected, EffectDuration},
            predicate::CardPredicate,
        };

        let mut s = five_color_setup(&[MASKMAKER, BRANCH, "Hill Giant"]);
        attack_with_maskmakers(&mut s, 2);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let spells = CostSubject::spells(CardPredicate::default().with(|p| p.face_down = true));
        s.game_mut().apply_continuous(
            None,
            PlayerId(0),
            [Affected::Player(PlayerId(0))],
            Modification::NextSpellCost(CostModification::reduce(spells, 1).into()),
            EffectDuration::EndOfTurn,
        );

        let giant = move_to_hand(&mut s, "Hill Giant");
        s.set_player_mana_pool(0, "3R");
        cast_profile(&mut s, giant, SpellProfile::Front);
        settle(&mut s);
        let branch = move_to_hand(&mut s, BRANCH);
        cast_profile(&mut s, branch, SpellProfile::FaceDown);
        settle(&mut s);
        let second = move_to_hand(&mut s, BRANCH);
        assert!(!cast_profiles(&mut s, second).contains(&SpellProfile::FaceDown));
        s.set_player_mana_pool(0, "1");
        assert!(cast_profiles(&mut s, second).contains(&SpellProfile::FaceDown));
    }
}

// Fugitive Codebreaker: its disguise cost is reduced per instant and sorcery
// in its controller's graveyard (CR 702.168e, 601.2f).
mod fugitive_codebreaker_disguise_cost {
    use super::*;
    use crate::support::{
        game::{move_to_hand, plant_in_graveyard},
        inspect::now,
        play::{cast_profile, settle, spend_colorless},
    };
    use managym::state::card::SpellProfile;

    const CODEBREAKER: &str = "Fugitive Codebreaker";

    /// Cast Codebreaker face down, bury `own` instants/sorceries for seat 0 and
    /// `theirs` for seat 1, then report whether turning up is offered for `pool`.
    fn turn_up_offered(own: usize, theirs: usize, creatures: usize, pool: &str) -> bool {
        let mut s = five_color_setup(&[CODEBREAKER, "Lightning Bolt", "Shock", "Hill Giant"]);
        let card = move_to_hand(&mut s, CODEBREAKER);
        s.set_player_mana_pool(0, "3");
        cast_profile(&mut s, card, SpellProfile::FaceDown);
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(s.game().state[now(&s, card)].is_face_down());
        for n in 0..own {
            plant_in_graveyard(&mut s, 0, ["Lightning Bolt", "Shock"][n % 2]);
        }
        for n in 0..theirs {
            plant_in_graveyard(&mut s, 1, ["Lightning Bolt", "Shock"][n % 2]);
        }
        for _ in 0..creatures {
            plant_in_graveyard(&mut s, 0, "Hill Giant");
        }
        s.set_player_mana_pool(0, pool);
        s.game_mut().scenario_refresh_priority().unwrap();
        s.game_mut()
            .action_space()
            .unwrap()
            .actions
            .iter()
            .any(|a| matches!(a, Action::TurnFaceUp { .. }))
    }

    /// XMage DisguiseTest::testCostAdjuster: three instants make {5}{R} cost {2}{R}.
    #[test]
    fn three_instants_reduce_the_disguise_cost_by_three() {
        assert!(turn_up_offered(3, 0, 0, "2R"));
        assert!(!turn_up_offered(3, 0, 0, "1R"));
    }

    #[test]
    fn the_reduction_cannot_remove_the_colored_mana() {
        assert!(turn_up_offered(8, 0, 0, "R"));
    }

    /// Cloaked Codebreaker turns up for its {1}{R} mana cost (CR 701.58b), not
    /// the disguise cost, so graveyard instants never reduce it; Dress Down
    /// strips the face-down ward without taking the turn-up away.
    #[test]
    fn a_cloaked_codebreaker_turns_up_for_its_unreduced_mana_cost_even_after_dress_down() {
        use crate::support::{
            game::pin_top,
            play::{cast, resolve_top},
        };
        let mut s = five_color_setup(&[
            CODEBREAKER,
            "Cryptic Coat",
            "Dress Down",
            "Lightning Bolt",
            "Shock",
        ]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let card = pin_top(&mut s, &[CODEBREAKER])[0];
        cast(&mut s, "Cryptic Coat");
        settle(&mut s);
        let object = now(&s, card);
        assert!(s.game().state[object].is_cloaked());
        for name in ["Lightning Bolt", "Shock", "Lightning Bolt"] {
            plant_in_graveyard(&mut s, 0, name);
        }
        let offered = |s: &mut Scenario, pool: &str| {
            s.set_player_mana_pool(0, pool);
            s.game_mut().scenario_refresh_priority().unwrap();
            s.game_mut()
                .action_space()
                .unwrap()
                .actions
                .iter()
                .any(|a| matches!(a, Action::TurnFaceUp { object: o, .. } if *o == object))
        };
        assert!(
            !offered(&mut s, "R"),
            "three instants do not discount {{1}}{{R}}"
        );
        assert!(offered(&mut s, "1R"));

        s.set_player_mana_pool(0, "1U");
        cast(&mut s, "Dress Down");
        resolve_top(&mut s);
        settle(&mut s);
        assert!(!offered(&mut s, "R"));
        assert!(offered(&mut s, "1R"), "cloak turn-up is not an ability");
    }

    #[test]
    fn only_own_instants_and_sorceries_count() {
        assert!(!turn_up_offered(0, 3, 0, "2R"));
        assert!(!turn_up_offered(0, 0, 3, "2R"));
        assert!(!turn_up_offered(0, 0, 0, "4R"));
        assert!(turn_up_offered(0, 0, 0, "5R"));
    }
}

/// Incinerator of the Guilty: collect evidence X at resolution (CR 701.59a),
/// then a reflexive trigger deals X damage (CR 603.12, 107.3d).
mod incinerator_of_the_guilty {
    use super::*;
    use crate::support::{
        game::{clear_summoning_sickness, plant_in_graveyard},
        inspect::zone_of,
        play::{attack_with, choose, choose_mode, resolve_everything, select_card, settle},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};

    const INCINERATOR: &str = "Incinerator of the Guilty";

    struct Board {
        s: Scenario,
        graveyard: Vec<ObjectId>,
    }

    /// Incinerator connects against `Hill Giant` and `Savannah Lions`, with
    /// `graveyard` already in its controller's graveyard, stopping at the
    /// "collect evidence X" offer.
    fn connect(graveyard: &[&str]) -> Board {
        connect_with(graveyard, |_, _| {})
    }

    fn connect_with(graveyard: &[&str], setup: impl FnOnce(&mut Scenario, ObjectId)) -> Board {
        let mut s = five_color_setup(&[
            INCINERATOR,
            "Hill Giant",
            "Savannah Lions",
            "Gray Ogre",
            "Lightning Bolt",
            "Kaya, Spirits' Justice",
        ]);
        let dragon = put_onto_battlefield(&mut s, 0, INCINERATOR);
        clear_summoning_sickness(&mut s, dragon);
        put_onto_battlefield(&mut s, 1, "Hill Giant");
        put_onto_battlefield(&mut s, 1, "Savannah Lions");
        put_onto_battlefield(&mut s, 0, "Hill Giant");
        let graveyard = graveyard
            .iter()
            .map(|name| plant_in_graveyard(&mut s, 0, name))
            .collect();
        let dragon_object = card_of(&s, dragon);
        setup(&mut s, dragon_object);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, dragon);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::Modal,
            "no evidence offer".into(),
        );
        Board { s, graveyard }
    }

    fn offered_x(s: &Scenario) -> Vec<usize> {
        s.action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::ChooseMode { mode, .. } => Some(*mode),
                _ => None,
            })
            .collect()
    }

    fn on_battlefield(b: &Board, seat: usize, name: &str) -> bool {
        !b.s.battlefield_permanents_named(seat, name).is_empty()
    }

    /// X ranges over 0..=the graveyard's total mana value, and the opponent's
    /// board takes X damage only after the exile.
    #[test]
    fn evidence_x_deals_x_to_the_damaged_players_creatures_only() {
        let mut b = connect(&["Gray Ogre", "Lightning Bolt"]);
        assert_eq!(offered_x(&b.s), vec![0, 1, 2, 3, 4]);
        choose_mode(&mut b.s, 2);
        // X = 2 may be paid with the Ogre alone (overpaying) or the Bolt and more.
        select_card(&mut b.s, b.graveyard[0]);
        choose(&mut b.s, |a| matches!(a, Action::PayCost { .. }));
        assert_eq!(zone_of(&b.s, b.graveyard[0]), Some(ZoneType::Exile));
        settle(&mut b.s);
        assert!(
            on_battlefield(&b, 1, "Hill Giant"),
            "2 damage doesn't kill a 3/3"
        );
        assert!(
            !on_battlefield(&b, 1, "Savannah Lions"),
            "2 damage kills the 2/1"
        );
        assert!(
            on_battlefield(&b, 0, "Hill Giant"),
            "your own creatures are untouched"
        );
        assert_eq!(zone_of(&b.s, b.graveyard[1]), Some(ZoneType::Graveyard));
    }

    #[test]
    fn evidence_x_kills_the_three_toughness_creature_at_three() {
        let mut b = connect(&["Gray Ogre"]);
        choose_mode(&mut b.s, 3);
        select_card(&mut b.s, b.graveyard[0]);
        choose(&mut b.s, |a| matches!(a, Action::PayCost { .. }));
        settle(&mut b.s);
        assert!(!on_battlefield(&b, 1, "Hill Giant"));
        assert!(!on_battlefield(&b, 1, "Savannah Lions"));
        assert!(on_battlefield(&b, 0, "Hill Giant"));
    }

    /// Ruling: X may be 0; evidence is collected from nothing and the
    /// reflexive trigger still happens, dealing 0 damage.
    #[test]
    fn evidence_x_of_zero_exiles_nothing_and_deals_no_damage() {
        let mut b = connect(&[]);
        assert_eq!(offered_x(&b.s), vec![0]);
        choose_mode(&mut b.s, 0);
        resolve_everything(&mut b.s);
        assert!(on_battlefield(&b, 1, "Hill Giant") && on_battlefield(&b, 1, "Savannah Lions"));
    }

    /// "Whenever you collect evidence" probe on the Dragon.
    fn watch_evidence(s: &mut Scenario, dragon: ObjectId) {
        inject_ability(
            s,
            dragon,
            TriggeredAbility {
                condition: TriggerCondition::Performs {
                    who: Actor::You,
                    any_of: vec![KeywordAction::CollectEvidence],
                },
                intervening_if: None,
                program: vec![Effect::gain_life(1)].into(),
            },
        );
    }

    /// CR 701.59a, ruling 73c7c8350f95: collecting evidence 0 still counts,
    /// whether or not the graveyard has cards; declining does not.
    #[test]
    fn collecting_zero_evidence_fires_collect_evidence_triggers() {
        for graveyard in [&[][..], &["Gray Ogre"][..]] {
            let mut b = connect_with(graveyard, watch_evidence);
            let life = b.s.life(0);
            choose_mode(&mut b.s, 0);
            resolve_everything(&mut b.s);
            assert_eq!(b.s.life(0), life + 1, "graveyard {graveyard:?}");
            assert!(graveyard
                .iter()
                .all(|_| zone_of(&b.s, b.graveyard[0]) == Some(ZoneType::Graveyard)));
        }
    }

    #[test]
    fn declining_evidence_fires_no_collect_evidence_trigger() {
        let mut b = connect_with(&["Gray Ogre"], watch_evidence);
        let life = b.s.life(0);
        choose(&mut b.s, |a| matches!(a, Action::Decline { .. }));
        resolve_everything(&mut b.s);
        assert_eq!(b.s.life(0), life);
    }

    /// The reflexive damage goes to each creature and planeswalker the
    /// damaged player controls.
    #[test]
    fn evidence_x_damages_the_damaged_players_planeswalkers() {
        let mut walker = None;
        let mut b = connect_with(&["Gray Ogre"], |s, _| {
            let kaya = s.force_permanent_on_battlefield(1, "Kaya, Spirits' Justice");
            crate::support::game::set_counters(s, kaya, CounterKind::Loyalty, 5);
            walker = Some(kaya);
        });
        let walker = walker.unwrap();
        choose_mode(&mut b.s, 3);
        select_card(&mut b.s, b.graveyard[0]);
        choose(&mut b.s, |a| matches!(a, Action::PayCost { .. }));
        settle(&mut b.s);
        assert_eq!(
            crate::support::inspect::counters_of(&b.s, walker, CounterKind::Loyalty),
            2
        );
    }

    #[test]
    fn declining_collects_no_evidence() {
        let mut b = connect(&["Gray Ogre"]);
        choose(&mut b.s, |a| matches!(a, Action::Decline { .. }));
        resolve_everything(&mut b.s);
        assert_eq!(zone_of(&b.s, b.graveyard[0]), Some(ZoneType::Graveyard));
        assert!(on_battlefield(&b, 1, "Hill Giant") && on_battlefield(&b, 1, "Savannah Lions"));
    }
}

/// Open witnesses for the part-two creatures: Courier evasion, Tail the
/// Suspect's extra land and Incinerator's last-known-information damage.
mod part_two_witnesses {
    use super::*;
    use crate::support::{
        game::{
            clear_summoning_sickness, force_new_card_in_hand, move_to_hand, plant_in_graveyard,
        },
        inspect::{can_play_land, zone_of},
        play::{
            attack_with, cast_card, cast_profile, choose, choose_mode, play_land,
            resolve_everything, select_card, settle,
        },
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::SpellProfile, zone::ZoneType},
    };

    /// Courier attacks into an untapped Hill Giant; report whether the
    /// defender is offered a block, optionally after sacrificing an artifact.
    fn courier_is_blockable(sacrificed_artifact: bool) -> bool {
        let mut s = five_color_setup(&[
            "Furtive Courier",
            "Hill Giant",
            "Gearbane Orangutan",
            "Gravestone Strider",
        ]);
        let courier = put_onto_battlefield(&mut s, 0, "Furtive Courier");
        clear_summoning_sickness(&mut s, courier);
        put_onto_battlefield(&mut s, 1, "Hill Giant");
        if sacrificed_artifact {
            put_onto_battlefield(&mut s, 0, "Gravestone Strider");
            put_onto_battlefield(&mut s, 0, "Gearbane Orangutan");
            pass_until(&mut s, ActionSpaceKind::Modal);
            choose_mode(&mut s, 1);
            resolve_everything(&mut s);
            assert!(s
                .battlefield_permanents_named(0, "Gravestone Strider")
                .is_empty());
        }
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, courier);
        s.advance_until(
            |s| {
                s.action_space().kind == ActionSpaceKind::DeclareBlocker
                    || s.action_space().kind == ActionSpaceKind::LookAndSelect
                    || s.life(1) < 20
            },
            "no block offer or damage".into(),
        );
        if s.action_space().kind == ActionSpaceKind::LookAndSelect {
            choose(&mut s, |_| true);
            s.advance_until(
                |s| s.action_space().kind == ActionSpaceKind::DeclareBlocker || s.life(1) < 20,
                "no block offer or damage".into(),
            );
        }
        s.action_space().kind == ActionSpaceKind::DeclareBlocker
            && s.action_space().actions.iter().any(|a| {
                matches!(
                    a,
                    Action::DeclareBlocker {
                        attacker: Some(_),
                        ..
                    }
                )
            })
    }

    /// CR 509.1b: with an artifact sacrificed this turn Courier can't be
    /// blocked; without one it can.
    #[test]
    fn furtive_courier_is_unblockable_only_after_an_artifact_sacrifice() {
        assert!(courier_is_blockable(false));
        assert!(!courier_is_blockable(true));
    }

    /// Sacrificing an artifact after Courier is blocked does not unblock it.
    #[test]
    fn furtive_courier_stays_blocked_after_a_later_artifact_sacrifice() {
        let mut s = five_color_setup(&[
            "Furtive Courier",
            "Hill Giant",
            "Gearbane Orangutan",
            "Gravestone Strider",
        ]);
        let courier = put_onto_battlefield(&mut s, 0, "Furtive Courier");
        clear_summoning_sickness(&mut s, courier);
        put_onto_battlefield(&mut s, 1, "Hill Giant");
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, courier);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::DeclareBlocker,
            "no block offer".into(),
        );
        choose(&mut s, |a| {
            matches!(
                a,
                Action::DeclareBlocker {
                    attacker: Some(_),
                    ..
                }
            )
        });
        s.advance_until(
            |s| s.action_space().kind != ActionSpaceKind::DeclareBlocker,
            "blocks not finished".into(),
        );
        put_onto_battlefield(&mut s, 0, "Gravestone Strider");
        put_onto_battlefield(&mut s, 0, "Gearbane Orangutan");
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 1);
        resolve_everything(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Gravestone Strider")
            .is_empty());
        s.advance_to_step(StepKind::EndOfCombat);
        assert_eq!(
            s.life(1),
            20,
            "the blocked Courier deals no damage to the player"
        );
    }

    /// Tail the Suspect investigates and allows a second land play this turn;
    /// the third is still refused, and Kellan can be cast from exile later.
    #[test]
    fn tail_the_suspect_investigates_and_adds_one_land_play() {
        let mut s = five_color_setup(&["Kellan, Inquisitive Prodigy", "Forest"]);
        let kellan = move_to_hand(&mut s, "Kellan, Inquisitive Prodigy");
        s.set_player_mana_pool(0, "UG");
        cast_profile(&mut s, kellan, SpellProfile::Adventure);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
        assert_eq!(zone_of(&s, kellan), Some(ZoneType::Exile));
        play_land(&mut s, "Forest");
        play_land(&mut s, "Forest");
        let third = force_new_card_in_hand(&mut s, 0, "Forest");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_play_land(&s, third));
    }

    /// Homicide Investigator's own nontoken death investigates for its controller.
    #[test]
    fn homicide_investigator_triggers_on_its_own_death() {
        use crate::support::play::{bolt, settle_targeting_opponent};
        let mut s = five_color_setup(&["Homicide Investigator", "Lightning Bolt"]);
        let me = s.force_permanent_on_battlefield(0, "Homicide Investigator");
        bolt(&mut s, me);
        settle_targeting_opponent(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Homicide Investigator")
            .is_empty());
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    }

    /// CR 608.2h: the reflexive damage uses X from the resolution even when
    /// Incinerator has already left the battlefield.
    #[test]
    fn evidence_x_damage_survives_incinerator_leaving_the_battlefield() {
        let mut s = five_color_setup(&[
            "Incinerator of the Guilty",
            "Savannah Lions",
            "Gray Ogre",
            "Unauthorized Exit",
        ]);
        let dragon = put_onto_battlefield(&mut s, 0, "Incinerator of the Guilty");
        clear_summoning_sickness(&mut s, dragon);
        put_onto_battlefield(&mut s, 1, "Savannah Lions");
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, dragon);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::Modal,
            "no evidence offer".into(),
        );
        choose_mode(&mut s, 2);
        select_card(&mut s, ogre);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        // Bounce the Incinerator with the reflexive trigger on the stack.
        let exit = force_new_card_in_hand(&mut s, 0, "Unauthorized Exit");
        s.set_player_mana_pool(0, "1U");
        cast_card(&mut s, exit);
        assert!(s.choose_target(Target::Permanent(dragon)));
        crate::support::play::resolve_top(&mut s);
        crate::assert_surveil_one(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Incinerator of the Guilty")
            .is_empty());
        settle(&mut s);
        assert!(
            s.battlefield_permanents_named(1, "Savannah Lions")
                .is_empty(),
            "the reflexive trigger still deals 2"
        );
    }

    /// CR 603.2c: "one or more" nontoken creatures dying at once is a single
    /// event, so Investigator triggers once for the simultaneous deaths (the
    /// 2024-04-12 ruling's "for each of them" is superseded by the CR); one
    /// Clue is made.
    #[test]
    fn homicide_investigator_simultaneous_deaths_make_one_clue() {
        let mut s = five_color_setup(&["Homicide Investigator", "Gray Ogre", "Day of Judgment"]);
        s.force_permanent_on_battlefield(0, "Homicide Investigator");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "2WW");
        crate::support::play::cast_owned(&mut s, "Day of Judgment");
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Homicide Investigator")
            .is_empty());
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    }

    /// Kellan's draw depends on who controlled the artifact, not on whether
    /// destruction happened: an indestructible artifact still draws.
    #[test]
    fn kellan_draws_when_the_artifact_is_indestructible() {
        use crate::support::inspect::hand;
        let mut s = five_color_setup(&["Kellan, Inquisitive Prodigy", "Darksteel Colossus"]);
        let kellan = put_onto_battlefield(&mut s, 0, "Kellan, Inquisitive Prodigy");
        clear_summoning_sickness(&mut s, kellan);
        let colossus = put_onto_battlefield(&mut s, 0, "Darksteel Colossus");
        s.advance_to_step(StepKind::DeclareAttackers);
        let cards = hand(&s, 0).len();
        attack_with(&mut s, kellan);
        assert!(s.choose_target(Target::Permanent(colossus)));
        resolve_everything(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Darksteel Colossus")
                .len(),
            1
        );
        assert_eq!(hand(&s, 0).len(), cards + 1);
    }

    /// Two Tail the Suspects stack: three land plays in the turn in total.
    #[test]
    fn stacked_tail_the_suspects_add_land_plays_cumulatively() {
        let mut s = five_color_setup(&["Kellan, Inquisitive Prodigy", "Forest"]);
        for _ in 0..2 {
            let k = force_new_card_in_hand(&mut s, 0, "Kellan, Inquisitive Prodigy");
            s.game_mut().scenario_refresh_priority().unwrap();
            s.set_player_mana_pool(0, "UG");
            cast_profile(&mut s, k, SpellProfile::Adventure);
            settle(&mut s);
        }
        play_land(&mut s, "Forest");
        play_land(&mut s, "Forest");
        play_land(&mut s, "Forest");
        let fourth = force_new_card_in_hand(&mut s, 0, "Forest");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_play_land(&s, fourth));
    }

    /// CR 120.3: a bite spell makes the creature, not the spell, deal damage,
    /// so Judith's deathtouch and lifelink (granted to the spell) do not apply.
    #[test]
    fn judith_keywords_need_the_spell_to_deal_damage() {
        let mut s = five_color_setup(&[
            "Judith, Carnage Connoisseur",
            "Hard-Hitting Question",
            "Novice Inspector",
            "Izoni, Center of the Web",
        ]);
        put_onto_battlefield(&mut s, 0, "Judith, Carnage Connoisseur");
        let small = put_onto_battlefield(&mut s, 0, "Novice Inspector");
        let big = put_onto_battlefield(&mut s, 1, "Izoni, Center of the Web");
        s.set_player_mana_pool(0, "G");
        let life = s.life(0);
        crate::support::play::cast_owned(&mut s, "Hard-Hitting Question");
        assert!(s.choose_target(Target::Permanent(small)));
        assert!(s.choose_target(Target::Permanent(big)));
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(s.life(0), life, "no lifelink from a creature's damage");
        assert_eq!(
            s.battlefield_permanents_named(1, "Izoni, Center of the Web")
                .len(),
            1,
            "no deathtouch from a creature's damage"
        );
    }

    /// CR 120.4a/702.2b: with Judith's deathtouch, 1 damage is lethal, so
    /// Torch the Witness at X = 1 deals 2 and 1 of it is excess.
    #[test]
    fn torch_the_witness_counts_deathtouch_damage_as_lethal() {
        let mut s = five_color_setup(&[
            "Judith, Carnage Connoisseur",
            "Torch the Witness",
            "Gray Ogre",
        ]);
        put_onto_battlefield(&mut s, 0, "Judith, Carnage Connoisseur");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "1R");
        let spell = force_new_card_in_hand(&mut s, 0, "Torch the Witness");
        cast_card(&mut s, spell);
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    }

    /// Judith's trigger goes above the spell: the Imp exists while the
    /// spell is still on the stack.
    #[test]
    fn judith_trigger_resolves_before_the_spell() {
        let mut s = five_color_setup(&["Judith, Carnage Connoisseur", "Lightning Bolt"]);
        put_onto_battlefield(&mut s, 0, "Judith, Carnage Connoisseur");
        s.set_player_mana_pool(0, "R");
        let opp = s.life(1);
        crate::support::play::cast_owned(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 1);
        crate::support::play::resolve_top(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Imp Token").len(), 1);
        assert_eq!(s.life(1), opp, "the spell has not resolved yet");
    }

    /// Judith's trigger is independent of the spell: countering Lightning
    /// Bolt while the trigger is still on the stack leaves the Imp created.
    #[test]
    fn judith_imp_survives_the_spell_being_countered() {
        use crate::support::{
            inspect::top_spell,
            play::{cast_card, spend_colorless},
        };
        let mut s = five_color_setup(&[
            "Judith, Carnage Connoisseur",
            "Lightning Bolt",
            "Counterspell",
        ]);
        put_onto_battlefield(&mut s, 0, "Judith, Carnage Connoisseur");
        s.set_player_mana_pool(0, "R");
        let opp = s.life(1);
        crate::support::play::cast_owned(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 1);
        let spell = top_spell(&s).object;
        s.set_player_mana_pool(0, "UU");
        let counter = force_new_card_in_hand(&mut s, 0, "Counterspell");
        cast_card(&mut s, counter);
        assert!(s.choose_target(Target::StackSpell(spell)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Imp Token").len(), 1);
        assert_eq!(s.life(1), opp, "the countered Bolt dealt no damage");
    }

    /// CR 608.2b: a target that became illegal gets none of the counters;
    /// the other target keeps only the share assigned to it.
    #[test]
    fn glint_weaver_loses_counters_assigned_to_an_illegal_target() {
        use crate::support::{game::move_card, inspect::card_of, play::enter_until_target};
        let mut s = five_color_setup(&[
            "Glint Weaver",
            "Izoni, Center of the Web",
            "Novice Inspector",
        ]);
        let big = put_onto_battlefield(&mut s, 0, "Izoni, Center of the Web");
        let small = put_onto_battlefield(&mut s, 0, "Novice Inspector");
        let small_card = card_of(&s, small);
        enter_until_target(&mut s, "Glint Weaver");
        assert!(s.choose_target(Target::Permanent(big)));
        assert!(s.choose_target(Target::Permanent(small)));
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        move_card(&mut s, small_card, ZoneType::Graveyard);
        resolve_everything(&mut s);
        let kept = counters(&s, big);
        assert!(
            (1..=2).contains(&kept),
            "only the Izoni share lands: {kept}"
        );
    }

    /// CR 608.2b: with both targets illegal the ability fizzles; the Weaver's
    /// controller gains no life and no counters land.
    #[test]
    fn glint_weaver_fizzles_when_both_targets_become_illegal() {
        use crate::support::{game::move_card, inspect::card_of, play::enter_until_target};
        let mut s = five_color_setup(&[
            "Glint Weaver",
            "Izoni, Center of the Web",
            "Novice Inspector",
        ]);
        let big = put_onto_battlefield(&mut s, 0, "Izoni, Center of the Web");
        let small = put_onto_battlefield(&mut s, 0, "Novice Inspector");
        let (big_card, small_card) = (card_of(&s, big), card_of(&s, small));
        let life = s.life(0);
        enter_until_target(&mut s, "Glint Weaver");
        assert!(s.choose_target(Target::Permanent(big)));
        assert!(s.choose_target(Target::Permanent(small)));
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        move_card(&mut s, big_card, ZoneType::Graveyard);
        move_card(&mut s, small_card, ZoneType::Graveyard);
        resolve_everything(&mut s);
        assert_eq!(s.life(0), life, "a fizzled ability gains no life");
    }

    /// Ruling 2050bc65b821: if Hedge Whisperer leaves before its ability
    /// resolves, the land does not become a creature.
    #[test]
    fn hedge_whisperer_leaving_before_resolution_animates_nothing() {
        use crate::support::game::move_card;
        let mut s = five_color_setup(&["Hedge Whisperer", "Forest", "Glint Weaver"]);
        let whisperer = put_onto_battlefield(&mut s, 0, "Hedge Whisperer");
        clear_summoning_sickness(&mut s, whisperer);
        let whisperer_card = crate::support::inspect::card_of(&s, whisperer);
        let forest = put_onto_battlefield(&mut s, 0, "Forest");
        let fuel = plant_in_graveyard(&mut s, 0, "Glint Weaver");
        s.set_player_mana_pool(0, "3G");
        activate(&mut s, whisperer, 0);
        assert!(s.choose_target(Target::Permanent(forest)));
        select_card(&mut s, fuel);
        crate::support::play::pay_rest(&mut s);
        move_card(&mut s, whisperer_card, ZoneType::Graveyard);
        resolve_everything(&mut s);
        let c = s.game().characteristics(forest);
        assert!(!c.types.is_creature(), "the land stays a plain land");
    }

    /// Hedge Whisperer's land stays a creature only while Whisperer is tapped:
    /// once Whisperer untaps it is a plain land again.
    #[test]
    fn hedge_whisperer_land_reverts_when_whisperer_untaps() {
        use crate::support::inspect::tapped;
        let mut s = five_color_setup(&["Hedge Whisperer", "Forest", "Glint Weaver"]);
        let whisperer = put_onto_battlefield(&mut s, 0, "Hedge Whisperer");
        clear_summoning_sickness(&mut s, whisperer);
        let forest = put_onto_battlefield(&mut s, 0, "Forest");
        let fuel = plant_in_graveyard(&mut s, 0, "Glint Weaver");
        s.set_player_mana_pool(0, "3G");
        activate(&mut s, whisperer, 0);
        assert!(s.choose_target(Target::Permanent(forest)));
        select_card(&mut s, fuel);
        crate::support::play::pay_rest(&mut s);
        resolve_everything(&mut s);
        assert!(s.game().characteristics(forest).types.is_creature());
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert!(s.game().characteristics(forest).types.is_creature());
        // MayNotUntap: staying tapped keeps the land a creature; untapping ends it.
        s.advance_until(
            |s| {
                s.active_player() == 0
                    && s.current_step() == StepKind::Untap
                    && s.action_space().kind == ActionSpaceKind::Modal
            },
            "Whisperer's untap question".into(),
        );
        choose_mode(&mut s, 0);
        s.advance_to_active_step(0, StepKind::Main);
        assert!(tapped(&s, whisperer));
        assert!(s.game().characteristics(forest).types.is_creature());
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_until(
            |s| {
                s.active_player() == 0
                    && s.current_step() == StepKind::Untap
                    && s.action_space().kind == ActionSpaceKind::Modal
            },
            "Whisperer's untap question".into(),
        );
        choose_mode(&mut s, 1);
        s.advance_to_active_step(0, StepKind::Main);
        assert!(!tapped(&s, whisperer));
        let c = s.game().characteristics(forest);
        assert!(!c.types.is_creature() && c.types.is_land());
    }
}

/// CR 604.3: Melek's power and toughness are twice your graveyard's instants
/// and sorceries in every zone; the first instant or sorcery each turn costs
/// {3} less, and only generic mana.
#[test]
fn melek_counts_twice_your_instants_and_sorceries_and_discounts_the_first() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard},
        play::castable_with_pool,
    };
    let mut s = five_color_unfunded_setup(&[
        "Melek, Reforged Researcher",
        "Divination",
        "Lightning Bolt",
        "Gray Ogre",
    ]);
    let melek = s.force_permanent_on_battlefield(0, "Melek, Reforged Researcher");
    assert_eq!(s.game().characteristics(melek).pt(), (0, 0));
    plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    plant_in_graveyard(&mut s, 1, "Lightning Bolt");
    assert_eq!(s.game().characteristics(melek).pt(), (2, 2));
    let in_hand = force_new_card_in_hand(&mut s, 0, "Melek, Reforged Researcher");
    assert_eq!(s.game().object_pt(in_hand), (2, 2));
    let divination = force_new_card_in_hand(&mut s, 0, "Divination");
    assert!(castable_with_pool(&mut s, "U", divination));
    assert!(!castable_with_pool(&mut s, "2", divination), "pips stay");
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    assert!(!castable_with_pool(&mut s, "R", ogre), "creatures pay full");
}

/// The discount ends once an instant or sorcery has been cast this turn.
#[test]
fn melek_discounts_only_the_first_instant_or_sorcery_each_turn() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard},
        play::{cast_card, castable_with_pool},
    };
    let mut s =
        five_color_unfunded_setup(&["Melek, Reforged Researcher", "Divination", "Lightning Bolt"]);
    plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    let melek = s.force_permanent_on_battlefield(0, "Melek, Reforged Researcher");
    let first = force_new_card_in_hand(&mut s, 0, "Divination");
    let second = force_new_card_in_hand(&mut s, 0, "Divination");
    s.set_player_mana_pool(0, "U");
    cast_card(&mut s, first);
    settle(&mut s);
    assert_eq!(s.game().characteristics(melek).pt(), (4, 4));
    assert!(!castable_with_pool(&mut s, "U", second));
    assert!(castable_with_pool(&mut s, "2U", second));
}

#[test]
fn melek_discount_survives_a_creature_but_not_an_earlier_sorcery() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard},
        play::{cast_card, castable_with_pool},
    };
    let mut s = five_color_unfunded_setup(&[
        "Melek, Reforged Researcher",
        "Divination",
        "Gray Ogre",
        "Lightning Bolt",
    ]);
    plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    s.force_permanent_on_battlefield(0, "Melek, Reforged Researcher");
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let divination = force_new_card_in_hand(&mut s, 0, "Divination");
    s.set_player_mana_pool(0, "RRR");
    cast_card(&mut s, ogre);
    settle(&mut s);
    assert!(castable_with_pool(&mut s, "U", divination));

    let mut s = five_color_unfunded_setup(&["Melek, Reforged Researcher", "Divination"]);
    let first = force_new_card_in_hand(&mut s, 0, "Divination");
    s.set_player_mana_pool(0, "UUU");
    cast_card(&mut s, first);
    settle(&mut s);
    s.force_permanent_on_battlefield(0, "Melek, Reforged Researcher");
    let second = force_new_card_in_hand(&mut s, 0, "Divination");
    assert!(!castable_with_pool(&mut s, "U", second));
}

#[test]
fn tomik_drains_and_draws_once_for_two_attackers_at_you_or_your_planeswalkers() {
    use crate::support::cards::{declare_ogres, OgreTarget::*};
    for (targets, triggers) in [
        (&[Player, Ajani][..], 1),
        (&[Ajani, Ajani], 1),
        (&[Player, Player, Ajani], 1),
        (&[Player], 0),
        (&[Ajani], 0),
        (&[Player, Siege], 0),
        (&[Siege, Player, Ajani], 1),
    ] {
        let (mut s, _) = declare_ogres("Tomik, Wielder of Law", targets);
        let hand = s.zone_size(0, ZoneType::Hand);
        let life = s.game().state.players[1].life;
        settle(&mut s);
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            hand + triggers,
            "{targets:?}"
        );
        assert_eq!(
            s.game().state.players[1].life,
            life - 3 * triggers as i32,
            "{targets:?}"
        );
    }
}

/// CR 603.4: attackers that die with the trigger on the stack still count,
/// but one removed from combat while still on the battlefield does not.
#[test]
fn tomik_rechecks_attackers_when_the_trigger_resolves() {
    use crate::support::cards::{declare_ogres, OgreTarget::*};

    let (mut s, ogres) = declare_ogres("Tomik, Wielder of Law", &[Player, Ajani]);
    let hand = s.zone_size(0, ZoneType::Hand);
    for ogre in ogres {
        let card = card_of(&s, ogre);
        move_card(&mut s, card, ZoneType::Graveyard);
    }
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);

    for (targets, removed, draws) in [
        (&[Player, Ajani][..], 2, 0),
        (&[Player, Ajani], 1, 0),
        (&[Player, Ajani, Player], 1, 1),
    ] {
        let (mut s, ogres) = declare_ogres("Tomik, Wielder of Law", targets);
        let hand = s.zone_size(0, ZoneType::Hand);
        let combat = s.game_mut().state.combat.as_mut().unwrap();
        for ogre in ogres.into_iter().take(removed) {
            combat.remove_from_combat(ogre);
        }
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + draws);
    }
}

#[test]
fn tomik_rechecks_the_attacked_planeswalkers_controller() {
    use crate::support::cards::{declare_ogres, OgreTarget::*};
    use managym::state::effect::EffectDuration;

    let (mut s, _) = declare_ogres("Tomik, Wielder of Law", &[Player, Ajani]);
    let hand = s.zone_size(0, ZoneType::Hand);
    let ajani = crate::support::inspect::permanent_named(&s, "Ajani, Caller of the Pride");
    let affected = s.game().affected_permanent(ajani).unwrap();
    s.game_mut().apply_continuous(
        None,
        PlayerId(1),
        [affected],
        Modification::Control,
        EffectDuration::EndOfTurn,
    );
    assert_eq!(
        crate::support::inspect::permanent(&s, ajani).controller,
        PlayerId(1)
    );
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
}

/// Affinity for planeswalkers reduces only generic mana.
#[test]
fn tomik_costs_one_less_per_planeswalker_without_reducing_colors() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::castable_with_pool,
    };
    let mut s = five_color_unfunded_setup(&["Tomik, Wielder of Law", "Ajani, Caller of the Pride"]);
    let tomik = force_new_card_in_hand(&mut s, 0, "Tomik, Wielder of Law");
    assert!(!castable_with_pool(&mut s, "WB", tomik));
    s.force_permanent_on_battlefield(0, "Ajani, Caller of the Pride");
    assert!(castable_with_pool(&mut s, "WB", tomik));
    assert!(!castable_with_pool(&mut s, "W", tomik));
}

/// Voja counts itself as a Wolf and a changeling as both Elf and Wolf.
#[test]
fn voja_counters_each_creature_by_elves_and_draws_per_wolf() {
    use crate::support::play::attack_with;
    for (companions, elves, wolves) in [
        (&["Gray Ogre"][..], 0, 1),
        (
            &["Druid of the Cowl", "Druid of the Cowl", "Gray Ogre"],
            2,
            1,
        ),
        (&["Changeling Wayfinder"], 1, 2),
    ] {
        let mut s = five_color_setup(&[
            "Voja, Jaws of the Conclave",
            "Druid of the Cowl",
            "Gray Ogre",
            "Changeling Wayfinder",
        ]);
        let voja = s.force_permanent_on_battlefield(0, "Voja, Jaws of the Conclave");
        crate::support::game::clear_summoning_sickness(&mut s, voja);
        let mut creatures = vec![voja];
        for name in companions {
            creatures.push(s.force_permanent_on_battlefield(0, name));
        }
        let hand = s.zone_size(0, ZoneType::Hand);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, voja);
        settle(&mut s);
        for id in creatures {
            assert_eq!(counters(&s, id), elves, "{companions:?}");
        }
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            hand + wolves,
            "{companions:?}"
        );
    }
}

/// Ward {3} (CR 702.21a): an opponent's spell aimed at Voja is countered
/// unless that player pays {3}.
#[test]
fn voja_ward_counters_a_spell_unless_three_is_paid() {
    use crate::support::{
        game::{clear_hand, five_color_unfunded_setup, force_lands},
        inspect::permanent,
        play::cast_only,
    };
    use managym::agent::action::ActionType;
    for pay in [false, true] {
        let mut s = five_color_unfunded_setup(&["Voja, Jaws of the Conclave", "Lightning Strike"]);
        let voja = s.force_permanent_on_battlefield(0, "Voja, Jaws of the Conclave");
        force_lands(&mut s, 1, "Mountain", 5);
        clear_hand(&mut s, 0);
        clear_hand(&mut s, 1);
        s.force_card_in_hand(1, "Lightning Strike");
        s.advance_to_active_step(1, StepKind::Main);
        cast_only(&mut s);
        s.choose_target_named("Voja, Jaws of the Conclave");
        resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        assert!(s.take_action_by_type(if pay {
            ActionType::PayCost
        } else {
            ActionType::DeclineChoice
        }));
        resolve_top(&mut s);
        assert_eq!(permanent(&s, voja).damage, if pay { 3 } else { 0 });
    }
}

/// Creatures part 4 of 4 (slice 1): printed stats and the simplest enter,
/// attack and death triggers.
mod creatures_part_four {
    use super::*;
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with_group, bolt, choose, pass_until, pay_rest},
    };
    use managym::state::card::SpellProfile;

    #[test]
    fn slice_one_creatures_have_their_printed_stats() {
        let cards: [(&str, i32, i32); 18] = [
            ("Rubblebelt Maverick", 1, 1),
            ("Rune-Brand Juggler", 2, 2),
            ("Sample Collector", 2, 3),
            ("Sanctuary Wall", 0, 4),
            ("Sanguine Savior", 2, 1),
            ("Sanitation Automaton", 2, 1),
            ("Seasoned Consultant", 1, 3),
            ("Shady Informant", 4, 2),
            ("Slimy Dualleech", 2, 4),
            ("Snarling Gorehound", 1, 1),
            ("Topiary Panther", 6, 5),
            ("Trostani, Three Whispers", 4, 4),
            ("Undercity Eliminator", 3, 3),
            ("Undercover Crocodelf", 5, 5),
            ("Unscrupulous Agent", 1, 1),
            ("Vengeful Creeper", 5, 5),
            ("Vengeful Tracker", 2, 2),
            ("Vitu-Ghazi Inspector", 1, 3),
        ];
        let names: Vec<&str> = cards.iter().map(|c| c.0).collect();
        let mut s = five_color_setup(&names);
        for (name, power, toughness) in cards {
            let id = s.force_permanent_on_battlefield(0, name);
            assert_eq!(
                s.game().characteristics(id).pt(),
                (power, toughness),
                "{name}"
            );
        }
    }

    #[test]
    fn sanitation_automaton_surveils_one_on_entry() {
        let mut s = five_color_setup(&["Sanitation Automaton"]);
        let id = crate::support::inspect::library_card(&s, 0, "Sanitation Automaton");
        move_card(&mut s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    }

    /// Seasoned Consultant gets +2/+0 only when three or more creatures attack.
    #[test]
    fn seasoned_consultant_needs_three_attackers() {
        for (extra, expected) in [(1usize, (1, 3)), (2, (3, 3))] {
            let mut s = five_color_setup(&["Seasoned Consultant", "Gray Ogre", "Hill Giant"]);
            let consultant = s.force_permanent_on_battlefield(0, "Seasoned Consultant");
            let mut attackers = vec![consultant];
            for name in ["Gray Ogre", "Hill Giant"].into_iter().take(extra) {
                attackers.push(s.force_permanent_on_battlefield(0, name));
            }
            for &a in &attackers {
                clear_summoning_sickness(&mut s, a);
            }
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with_group(&mut s, &attackers);
            settle(&mut s);
            assert_eq!(
                s.game().characteristics(consultant).pt(),
                expected,
                "{extra}"
            );
        }
    }

    /// Seasoned Consultant's trigger still resolves for +2/+0 when an
    /// attacker dies in response (ruling 883adba3c49b).
    #[test]
    fn seasoned_consultant_still_pumps_when_an_attacker_dies_in_response() {
        let mut s = five_color_setup(&[
            "Seasoned Consultant",
            "Gray Ogre",
            "Hill Giant",
            "Lightning Bolt",
        ]);
        let consultant = s.force_permanent_on_battlefield(0, "Seasoned Consultant");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let attackers = [consultant, ogre, giant];
        for a in attackers {
            clear_summoning_sickness(&mut s, a);
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &attackers);
        bolt(&mut s, ogre);
        assert!(s.game().state.permanents[ogre].is_none());
        settle(&mut s);
        assert_eq!(s.game().characteristics(consultant).pt(), (3, 3));
    }

    /// Shady Informant deals 2 damage to any target when it dies.
    #[test]
    fn shady_informant_deals_two_when_it_dies() {
        let mut s = five_color_setup(&["Shady Informant", "Lightning Bolt"]);
        let informant = s.force_permanent_on_battlefield(0, "Shady Informant");
        bolt(&mut s, informant);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        s.assert_life(1, 18);
    }
    /// Vengeful Tracker deals 2 damage to an opponent who sacrifices an
    /// artifact, and ignores artifacts its own controller sacrifices.
    #[test]
    fn vengeful_tracker_punishes_only_opponents_artifact_sacrifices() {
        for (seat, life) in [(1usize, (20, 18)), (0usize, (20, 20))] {
            let mut s = five_color_setup(&["Vengeful Tracker"]);
            s.force_permanent_on_battlefield(0, "Vengeful Tracker");
            s.advance_to_active_step(seat, StepKind::Main);
            let clue = s
                .game_mut()
                .create_token("token.clue", PlayerId(seat))
                .unwrap();
            s.set_player_mana_pool(seat, "2");
            activate(&mut s, clue, 0);
            settle(&mut s);
            assert_eq!((s.life(0), s.life(1)), life, "seat {seat}");
        }
    }
    /// Rune-Brand Juggler can sacrifice itself (suspected) to pay for its own
    /// ability; the cost is paid, so -5/-5 still resolves.
    #[test]
    fn rune_brand_juggler_sacrifices_itself_to_pay_its_own_ability() {
        let mut s = five_color_setup(&["Rune-Brand Juggler", "Hill Giant"]);
        let juggler = s.force_permanent_on_battlefield(0, "Rune-Brand Juggler");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        s.game_mut().state.permanents[juggler]
            .as_mut()
            .unwrap()
            .set_designation(managym::state::permanent::Designation::Suspected, true);
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "3BR");
        activate(&mut s, juggler, 0);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert!(s.game().state.permanents[juggler].is_none(), "sacrificed");
        assert!(s.game().state.permanents[giant].is_none(), "-5/-5 kills it");
    }

    /// Sanctuary Wall taps the target and, if the stun counter is accepted,
    /// stuns both the target and itself.
    #[test]
    fn sanctuary_wall_stuns_target_and_itself_when_accepted() {
        use crate::support::inspect::{counters_of, tapped};
        let mut s = five_color_setup(&["Sanctuary Wall", "Hill Giant"]);
        let wall = s.force_permanent_on_battlefield(0, "Sanctuary Wall");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        clear_summoning_sickness(&mut s, wall);
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "2W");
        activate(&mut s, wall, 0);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert!(tapped(&s, giant));
        assert_eq!(counters_of(&s, giant, CounterKind::Stun), 1);
        assert_eq!(counters_of(&s, wall, CounterKind::Stun), 1);
    }

    /// Trostani grants vigilance for a hybrid mana.
    #[test]
    fn trostani_grants_vigilance_until_end_of_turn() {
        let mut s = five_color_setup(&["Trostani, Three Whispers", "Hill Giant"]);
        let trostani = s.force_permanent_on_battlefield(0, "Trostani, Three Whispers");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "G");
        activate(&mut s, trostani, 1);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert!(s
            .game()
            .characteristics(giant)
            .keywords
            .has(managym::state::card::Keyword::Vigilance));
    }
    /// Snarling Gorehound surveils when another creature with power 2 or less
    /// enters under its controller, and ignores bigger ones.
    #[test]
    fn snarling_gorehound_surveils_only_for_small_creatures() {
        for (name, surveils) in [("Hill Giant", false), ("Gray Ogre", true)] {
            let mut s = five_color_setup(&["Snarling Gorehound", name]);
            s.force_permanent_on_battlefield(0, "Snarling Gorehound");
            let id = crate::support::inspect::library_card(&s, 0, name);
            crate::support::game::move_card(&mut s, id, ZoneType::Battlefield);
            s.game_mut().scenario_refresh_priority().unwrap();
            if surveils {
                crate::support::play::pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            } else {
                settle(&mut s);
            }
        }
    }

    /// Sample Collector's reflexive trigger only exists once evidence is
    /// collected; the counter goes on a creature its controller controls.
    #[test]
    fn sample_collector_collects_evidence_then_puts_a_counter() {
        use crate::support::{game::plant_in_graveyard, play::pass_until};
        let mut s = five_color_setup(&["Sample Collector", "Serra Angel"]);
        let fuel = plant_in_graveyard(&mut s, 0, "Serra Angel");
        let collector = s.force_permanent_on_battlefield(0, "Sample Collector");
        clear_summoning_sickness(&mut s, collector);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        crate::support::play::attack_with(&mut s, collector);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        crate::support::play::select_card(&mut s, fuel);
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::Permanent(collector)));
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, fuel), Some(ZoneType::Exile));
        assert_eq!(counters(&s, collector), 1);
    }

    /// Declining the collect-evidence payment leaves the graveyard alone.
    #[test]
    fn sample_collector_declined_does_nothing() {
        use crate::support::{game::plant_in_graveyard, play::pass_until};
        let mut s = five_color_setup(&["Sample Collector", "Serra Angel"]);
        let fuel = plant_in_graveyard(&mut s, 0, "Serra Angel");
        let collector = s.force_permanent_on_battlefield(0, "Sample Collector");
        clear_summoning_sickness(&mut s, collector);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        crate::support::play::attack_with(&mut s, collector);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        crate::support::play::choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, fuel), Some(ZoneType::Graveyard));
        assert_eq!(counters(&s, collector), 0);
    }

    /// Undercity Eliminator: sacrificing is optional; when you do, exile an
    /// opposing creature.
    #[test]
    fn undercity_eliminator_sacrifices_then_exiles() {
        for sacrifice in [true, false] {
            let mut s = five_color_setup(&["Undercity Eliminator", "Gray Ogre", "Hill Giant"]);
            let fodder = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
            let id = crate::support::inspect::library_card(&s, 0, "Undercity Eliminator");
            crate::support::game::move_card(&mut s, id, ZoneType::Battlefield);
            s.game_mut().scenario_refresh_priority().unwrap();
            let mut seen = Vec::new();
            for _ in 0..30 {
                let kind = s.action_space().kind;
                seen.push(kind);
                match kind {
                    ActionSpaceKind::Priority
                        if s.game().state.stack_objects.is_empty()
                            && s.game().state.pending_triggers.is_empty() =>
                    {
                        break
                    }
                    ActionSpaceKind::ChooseTarget => {
                        if !s.choose_target(Target::Permanent(giant)) {
                            s.step_action(0)
                        }
                    }
                    ActionSpaceKind::PayOrNot | ActionSpaceKind::LookAndSelect => {
                        crate::support::play::choose(&mut s, |a| {
                            if sacrifice {
                                !matches!(a, Action::Decline { .. })
                            } else {
                                matches!(a, Action::Decline { .. })
                            }
                        })
                    }
                    _ => s.pass_priority(),
                }
            }
            assert_eq!(
                s.game().state.permanents[giant].is_none(),
                sacrifice,
                "{seen:?}"
            );
            assert_eq!(
                s.game().state.permanents[fodder].is_none(),
                sacrifice,
                "{seen:?}"
            );
        }
    }

    /// Vitu-Ghazi Inspector's trigger fizzles when its target dies in
    /// response (ruling 42274ed987bc): no counter, no life gained.
    #[test]
    fn vitu_ghazi_inspector_fizzles_when_its_target_dies_in_response() {
        use crate::support::{
            game::{force_new_card_in_hand, plant_in_graveyard},
            play::{cast_card, choose, pass_until, pay_rest, select_card},
        };
        let mut s = five_color_setup(&[
            "Vitu-Ghazi Inspector",
            "Gray Ogre",
            "Hill Giant",
            "Lightning Bolt",
        ]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let fuel = plant_in_graveyard(&mut s, 0, "Hill Giant");
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "1GR");
        let spell = force_new_card_in_hand(&mut s, 0, "Vitu-Ghazi Inspector");
        cast_card(&mut s, spell);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
        select_card(&mut s, ogre);
        select_card(&mut s, fuel);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        pay_rest(&mut s);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(giant)));
        s.set_player_mana_pool(0, "R");
        let bolt_card = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, bolt_card);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert!(s.game().state.permanents[giant].is_none());
        assert_eq!(s.life(0), 20);
    }

    #[test]
    fn rubblebelt_maverick_surveils_two_on_entry() {
        let mut s = five_color_setup(&["Rubblebelt Maverick"]);
        let id = crate::support::inspect::library_card(&s, 0, "Rubblebelt Maverick");
        move_card(&mut s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    }

    #[test]
    fn unscrupulous_agent_makes_the_opponent_exile_from_hand() {
        let mut s = five_color_setup(&["Unscrupulous Agent", "Gray Ogre", "Hill Giant"]);
        let ogre = crate::support::game::force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        let other = crate::support::game::force_new_card_in_hand(&mut s, 1, "Hill Giant");
        enters(&mut s, 0, "Unscrupulous Agent");
        while s.action_space().kind != ActionSpaceKind::Priority {
            choose(&mut s, |_| true);
        }
        settle(&mut s);
        let exiled = [ogre, other]
            .iter()
            .filter(|c| zone_of(&s, **c) == Some(ZoneType::Exile))
            .count();
        assert_eq!(exiled, 1);
    }

    #[test]
    fn slimy_dualleech_gives_a_small_creature_deathtouch_and_power() {
        let mut s = five_color_setup(&["Slimy Dualleech", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Slimy Dualleech");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::Permanent(ogre)));
        }
        settle(&mut s);
        assert_eq!(s.game().characteristics(ogre).pt(), (3, 2));
        assert!(s
            .game()
            .characteristics(ogre)
            .keywords
            .has(managym::state::card::Keyword::Deathtouch));
    }

    #[test]
    fn topiary_panther_landcycles_for_a_basic_land() {
        let mut s = five_color_setup(&["Topiary Panther"]);
        s.set_player_mana_pool(0, "1G");
        let card = crate::support::game::move_to_hand(&mut s, "Topiary Panther");
        let index = s.game().state[card]
            .activated_abilities
            .iter()
            .position(|a| a.discards_source())
            .unwrap();
        crate::support::play::activate_card(&mut s, card, index);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    }

    #[test]
    fn sanguine_savior_turned_up_grants_another_creature_lifelink() {
        let mut s = five_color_setup(&["Sanguine Savior", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        cast_face_down(&mut s, "Sanguine Savior");
        turn_up(&mut s, "WB");
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::Permanent(giant)));
        }
        settle(&mut s);
        assert!(s
            .game()
            .characteristics(giant)
            .keywords
            .has(managym::state::card::Keyword::Lifelink));
    }

    #[test]
    fn vengeful_creeper_turned_up_destroys_an_opposing_enchantment() {
        let mut s = five_color_setup(&["Vengeful Creeper", "Control Magic"]);
        let magic = s.force_permanent_on_battlefield(1, "Control Magic");
        cast_face_down(&mut s, "Vengeful Creeper");
        turn_up(&mut s, "5G");
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::Permanent(magic)));
        }
        settle(&mut s);
        assert!(s.game().state.permanents[magic].is_none());
    }

    fn enters(s: &mut Scenario, seat: usize, name: &str) {
        let id = crate::support::inspect::library_card(s, seat, name);
        crate::support::play::move_and_settle(s, id, ZoneType::Battlefield);
    }

    fn clues(s: &Scenario) -> usize {
        s.battlefield_permanents_named(0, "Clue Token").len()
    }

    /// Casts `name` face down for {3} and lets it resolve (CR 702.168a).
    fn cast_face_down(s: &mut Scenario, name: &str) -> ObjectId {
        use crate::support::{
            game::move_to_hand,
            play::{cast_profile, spend_colorless},
        };
        let card = move_to_hand(s, name);
        s.set_player_mana_pool(0, "3");
        cast_profile(s, card, SpellProfile::FaceDown);
        spend_colorless(s);
        settle(s);
        crate::support::inspect::now(s, card)
    }

    /// Turns the face-down `object` up for `cost`, leaving its trigger on
    /// the stack for the caller.
    fn turn_up(s: &mut Scenario, cost: &str) {
        s.set_player_mana_pool(0, cost);
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(s, |a| matches!(a, Action::TurnFaceUp { .. }));
        while s.action_space().kind == ActionSpaceKind::PayOrNot {
            choose(s, |a| matches!(a, Action::PayCost { .. }));
        }
        pay_rest(s);
    }

    #[test]
    fn slice_two_creatures_have_their_printed_stats() {
        let cards: [(&str, i32, i32); 9] = [
            ("Sharp-Eyed Rookie", 2, 2),
            ("Sumala Sentry", 1, 3),
            ("Surveillance Monitor", 3, 3),
            ("Tenth District Hero", 2, 3),
            ("The Pride of Hull Clade", 2, 15),
            ("Tunnel Tipster", 1, 1),
            ("Unyielding Gatekeeper", 3, 2),
            ("Wispdrinker Vampire", 2, 4),
            ("Wojek Investigator", 2, 4),
        ];
        let names: Vec<&str> = cards.iter().map(|c| c.0).collect();
        let mut s = five_color_setup(&names);
        for (name, power, toughness) in cards {
            let id = s.force_permanent_on_battlefield(0, name);
            assert_eq!(
                s.game().characteristics(id).pt(),
                (power, toughness),
                "{name}"
            );
        }
    }

    /// Wojek Investigator investigates only when an opponent has more cards
    /// in hand than its controller.
    #[test]
    fn wojek_investigator_investigates_only_behind_in_hand_size() {
        use crate::support::game::{clear_hand, force_new_card_in_hand};
        for (mine, theirs, expected) in [(0usize, 1usize, 1usize), (1, 1, 0), (1, 0, 0)] {
            let mut s = five_color_setup(&["Wojek Investigator", "Hill Giant"]);
            s.force_permanent_on_battlefield(0, "Wojek Investigator");
            s.advance_to_active_step(1, StepKind::Main);
            clear_hand(&mut s, 0);
            clear_hand(&mut s, 1);
            for (seat, cards) in [(0, mine), (1, theirs)] {
                for _ in 0..cards {
                    force_new_card_in_hand(&mut s, seat, "Hill Giant");
                }
            }
            s.advance_to_active_step(0, StepKind::Upkeep);
            settle(&mut s);
            assert_eq!(clues(&s), expected, "hands {mine} vs {theirs}");
        }
    }

    /// Wispdrinker Vampire drains for entering creatures with power 2 or
    /// less only.
    #[test]
    fn wispdrinker_vampire_drains_for_small_entrants_only() {
        for (name, drained) in [("Hill Giant", false), ("Gray Ogre", true)] {
            let mut s = five_color_setup(&["Wispdrinker Vampire", name]);
            s.force_permanent_on_battlefield(0, "Wispdrinker Vampire");
            enters(&mut s, 0, name);
            let (mine, theirs) = if drained { (21, 19) } else { (20, 20) };
            assert_eq!((s.life(0), s.life(1)), (mine, theirs), "{name}");
        }
    }

    /// Wispdrinker Vampire's activated ability affects only creatures with
    /// power 2 or less that you control as it resolves.
    #[test]
    fn wispdrinker_vampire_grants_deathtouch_and_lifelink_to_small_creatures() {
        use managym::state::card::Keyword;
        let mut s = five_color_setup(&["Wispdrinker Vampire", "Gray Ogre", "Hill Giant"]);
        let vampire = s.force_permanent_on_battlefield(0, "Wispdrinker Vampire");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "5WB");
        activate(&mut s, vampire, 0);
        settle(&mut s);
        for (id, granted) in [(vampire, true), (ogre, true), (giant, false)] {
            let k = s.game().characteristics(id).keywords;
            assert_eq!(k.has(Keyword::Deathtouch), granted);
            assert_eq!(k.has(Keyword::Lifelink), granted);
        }
    }

    /// Wispdrinker Vampire's grant locks in the creatures present as it
    /// resolves; later entrants gain nothing (ruling 7fdc903844c0).
    #[test]
    fn wispdrinker_vampire_grant_skips_later_entrants() {
        use managym::state::card::Keyword;
        let mut s = five_color_setup(&["Wispdrinker Vampire", "Gray Ogre"]);
        let vampire = s.force_permanent_on_battlefield(0, "Wispdrinker Vampire");
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "5WB");
        activate(&mut s, vampire, 0);
        settle(&mut s);
        enters(&mut s, 0, "Gray Ogre");
        let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
        let k = s.game().characteristics(ogre).keywords;
        assert!(!k.has(Keyword::Deathtouch));
        assert!(!k.has(Keyword::Lifelink));
    }

    /// Sharp-Eyed Rookie counts a creature with greater power or toughness
    /// only (rulings: neither stat greater means no trigger).
    #[test]
    fn sharp_eyed_rookie_grows_only_for_bigger_creatures() {
        for (name, grows) in [("Gray Ogre", false), ("Hill Giant", true)] {
            let mut s = five_color_setup(&["Sharp-Eyed Rookie", name]);
            let rookie = s.force_permanent_on_battlefield(0, "Sharp-Eyed Rookie");
            enters(&mut s, 0, name);
            assert_eq!(counters(&s, rookie), i32::from(grows), "{name}");
            assert_eq!(clues(&s), usize::from(grows), "{name}");
        }
    }

    /// Sharp-Eyed Rookie, Snarling Gorehound and Wispdrinker Vampire read an
    /// entrant's stats as it enters, counting counters it enters with (rulings
    /// 5f105ac73695, 44ffd5205edd, 6874109b9579). Ascendant Packleader is
    /// 2/1 and enters as 3/2 while its controller has a mana value 4+ permanent.
    fn packleader_enters(watcher: &str, angel: bool) -> Scenario {
        let mut s = five_color_setup(&[watcher, "Ascendant Packleader", "Serra Angel"]);
        if angel {
            s.force_permanent_on_battlefield(0, "Serra Angel");
        }
        s.force_permanent_on_battlefield(0, watcher);
        enters(&mut s, 0, "Ascendant Packleader");
        s
    }

    #[test]
    fn sharp_eyed_rookie_counts_counters_an_entrant_enters_with() {
        for angel in [false, true] {
            let s = packleader_enters("Sharp-Eyed Rookie", angel);
            let rookie = s.battlefield_permanents_named(0, "Sharp-Eyed Rookie")[0];
            assert_eq!(counters(&s, rookie), i32::from(angel), "angel={angel}");
        }
    }

    #[test]
    fn wispdrinker_vampire_counts_counters_an_entrant_enters_with() {
        // Wispdrinker itself has mana value 4, so Packleader enters as 3/2.
        let s = packleader_enters("Wispdrinker Vampire", false);
        assert_eq!((s.life(0), s.life(1)), (20, 20));
    }

    #[test]
    fn snarling_gorehound_counts_counters_an_entrant_enters_with() {
        for angel in [true, false] {
            let mut s =
                five_color_setup(&["Snarling Gorehound", "Ascendant Packleader", "Serra Angel"]);
            if angel {
                s.force_permanent_on_battlefield(0, "Serra Angel");
            }
            s.force_permanent_on_battlefield(0, "Snarling Gorehound");
            let id = crate::support::inspect::library_card(&s, 0, "Ascendant Packleader");
            crate::support::game::move_card(&mut s, id, ZoneType::Battlefield);
            s.game_mut().scenario_refresh_priority().unwrap();
            if angel {
                settle(&mut s);
            } else {
                crate::support::play::pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            }
        }
    }

    /// Sharp-Eyed Rookie rechecks on resolution with the entrant's last
    /// known information when it left in response (ruling d839ce49b1a7).
    #[test]
    fn sharp_eyed_rookie_uses_last_known_information_when_entrant_dies() {
        use crate::support::{
            game::{force_new_card_in_hand, move_card},
            play::cast_card,
        };
        let mut s = five_color_setup(&["Sharp-Eyed Rookie", "Hill Giant", "Lightning Bolt"]);
        let rookie = s.force_permanent_on_battlefield(0, "Sharp-Eyed Rookie");
        s.advance_to_active_step(0, StepKind::Main);
        let giant = crate::support::inspect::library_card(&mut s, 0, "Hill Giant");
        move_card(&mut s, giant, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        let entrant = s.battlefield_permanents_named(0, "Hill Giant")[0];
        s.set_player_mana_pool(0, "R");
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Permanent(entrant)));
        settle(&mut s);
        assert!(s.game().state.permanents[entrant].is_none());
        assert_eq!(counters(&s, rookie), 1);
        assert_eq!(clues(&s), 1);
    }

    /// Two 3/3s entering together on a 2/2 Rookie: the first trigger grows it
    /// to 3/3 and the second then fails its intervening-if (ruling
    /// b82323af4b8d).
    #[test]
    fn sharp_eyed_rookie_second_simultaneous_entrant_fizzles() {
        use crate::support::game::move_card;
        let mut s = five_color_setup(&["Sharp-Eyed Rookie", "Hill Giant"]);
        let rookie = s.force_permanent_on_battlefield(0, "Sharp-Eyed Rookie");
        s.advance_to_active_step(0, StepKind::Main);
        for _ in 0..2 {
            let giant = crate::support::inspect::library_card(&mut s, 0, "Hill Giant");
            move_card(&mut s, giant, ZoneType::Battlefield);
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(s.game().state.pending_triggers.len(), 2);
        s.pass_priority();
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 2);
        assert_eq!(counters(&s, rookie), 1);
        assert_eq!(clues(&s), 1);
    }

    /// Only toughness is greater when a 0/8 enters; pumping it in response
    /// changes which stat qualifies, and the trigger still resolves (ruling
    /// c139ad1ee113).
    #[test]
    fn sharp_eyed_rookie_still_resolves_when_the_greater_stat_changes() {
        use crate::support::{
            game::{force_new_card_in_hand, move_card},
            play::cast_card,
        };
        let mut s = five_color_setup(&["Sharp-Eyed Rookie", "Wall of Stone", "Giant Growth"]);
        let rookie = s.force_permanent_on_battlefield(0, "Sharp-Eyed Rookie");
        s.advance_to_active_step(0, StepKind::Main);
        let wall = crate::support::inspect::library_card(&mut s, 0, "Wall of Stone");
        move_card(&mut s, wall, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        let entrant = s.battlefield_permanents_named(0, "Wall of Stone")[0];
        s.set_player_mana_pool(0, "G");
        let growth = force_new_card_in_hand(&mut s, 0, "Giant Growth");
        cast_card(&mut s, growth);
        assert!(s.choose_target(Target::Permanent(entrant)));
        settle(&mut s);
        assert_eq!(counters(&s, rookie), 1);
        assert_eq!(clues(&s), 1);
    }

    /// A 2/3 entrant triggers on toughness; in response it becomes 3/2, so
    /// power is now the greater stat and the ability still resolves
    /// (ruling c139ad1ee113).
    #[test]
    fn sharp_eyed_rookie_resolves_when_the_greater_stat_flips() {
        use crate::support::{
            game::{force_new_card_in_hand, move_card},
            play::cast_card,
        };
        let mut s = five_color_setup(&[
            "Sharp-Eyed Rookie",
            "Sample Collector",
            "Desperate Measures",
        ]);
        let rookie = s.force_permanent_on_battlefield(0, "Sharp-Eyed Rookie");
        s.advance_to_active_step(0, StepKind::Main);
        let entrant_card = crate::support::inspect::library_card(&mut s, 0, "Sample Collector");
        move_card(&mut s, entrant_card, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        let entrant = s.battlefield_permanents_named(0, "Sample Collector")[0];
        s.set_player_mana_pool(0, "B");
        let measures = force_new_card_in_hand(&mut s, 0, "Desperate Measures");
        cast_card(&mut s, measures);
        assert!(s.choose_target(Target::Permanent(entrant)));
        settle(&mut s);
        assert_eq!(counters(&s, rookie), 1);
        assert_eq!(clues(&s), 1);
    }

    /// Tunnel Tipster grows at the end step only if a face-down creature
    /// entered under its controller this turn (ruling 495d5d7f7e24).
    #[test]
    fn tunnel_tipster_needs_a_face_down_entrant() {
        for face_down in [false, true] {
            let mut s = five_color_setup(&["Tunnel Tipster", "Gray Ogre", "Unyielding Gatekeeper"]);
            let tipster = s.force_permanent_on_battlefield(0, "Tunnel Tipster");
            s.advance_to_active_step(0, StepKind::Main);
            if face_down {
                cast_face_down(&mut s, "Unyielding Gatekeeper");
            } else {
                enters(&mut s, 0, "Gray Ogre");
            }
            s.advance_to_active_step(0, StepKind::End);
            settle(&mut s);
            assert_eq!(counters(&s, tipster), i32::from(face_down), "{face_down}");
        }
    }

    /// A face-down entrant that turned face up before the end step still
    /// makes Tunnel Tipster grow (ruling 495d5d7f7e24).
    #[test]
    fn tunnel_tipster_counts_an_entrant_that_has_since_turned_face_up() {
        let mut s = five_color_setup(&["Tunnel Tipster", "Undercover Crocodelf"]);
        let tipster = s.force_permanent_on_battlefield(0, "Tunnel Tipster");
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        cast_face_down(&mut s, "Undercover Crocodelf");
        turn_up(&mut s, "3GG");
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(counters(&s, tipster), 1);
    }

    /// Sumala Sentry puts a counter on the permanent turned face up and on
    /// itself.
    #[test]
    fn sumala_sentry_counts_both_permanents_when_one_is_turned_up() {
        let mut s = five_color_setup(&["Sumala Sentry", "Undercover Crocodelf"]);
        let sentry = s.force_permanent_on_battlefield(0, "Sumala Sentry");
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let object = cast_face_down(&mut s, "Undercover Crocodelf");
        turn_up(&mut s, "3GG");
        settle(&mut s);
        let crocodelf = s.game().state.permanent_of(object).unwrap();
        assert_eq!(counters(&s, crocodelf), 1);
        assert_eq!(counters(&s, sentry), 1);
    }

    /// Whichever of Sumala Sentry and the turned-up permanent is gone when
    /// the trigger resolves, the other still gets its counter (ruling
    /// 151bef70a390).
    #[test]
    fn sumala_sentry_counter_survives_either_permanent_leaving() {
        use crate::support::{game::force_new_card_in_hand, play::cast_card};
        for sentry_dies in [false, true] {
            let mut s =
                five_color_setup(&["Sumala Sentry", "Undercover Crocodelf", "Lightning Bolt"]);
            let sentry = s.force_permanent_on_battlefield(0, "Sumala Sentry");
            s.advance_to_active_step(0, StepKind::Main);
            s.game_mut().mana_payment[0] = ManaPayment::Auto;
            let object = cast_face_down(&mut s, "Undercover Crocodelf");
            let crocodelf = s.game().state.permanent_of(object).unwrap();
            turn_up(&mut s, "3GG");
            let victim = if sentry_dies { sentry } else { crocodelf };
            let survivor = if sentry_dies { crocodelf } else { sentry };
            // The 5/5 Crocodelf needs two bolts; the 1/3 Sentry one.
            for _ in 0..if sentry_dies { 1 } else { 2 } {
                s.set_player_mana_pool(0, "R");
                let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
                cast_card(&mut s, bolt);
                assert!(s.choose_target(Target::Permanent(victim)));
            }
            settle(&mut s);
            assert!(s.game().state.permanents[victim].is_none(), "{sentry_dies}");
            assert_eq!(counters(&s, survivor), 1, "{sentry_dies}");
        }
    }

    /// Pays an activated ability's collect-evidence cost with `fuel`, then
    /// its mana, and resolves it.
    fn pay_evidence_ability(s: &mut Scenario, fuel: &[ObjectId]) {
        use crate::support::play::select_card;
        let mut fuel = fuel.iter();
        for _ in 0..20 {
            match s.action_space().kind {
                ActionSpaceKind::LookAndSelect => match fuel.next() {
                    Some(card) => select_card(s, *card),
                    None => choose(s, |a| matches!(a, Action::PayCost { .. })),
                },
                ActionSpaceKind::PayOrNot => choose(s, |a| matches!(a, Action::PayCost { .. })),
                _ => break,
            }
        }
        pay_rest(s);
        settle(s);
    }

    /// Tenth District Hero: the second ability does nothing until the first
    /// has made it a 4/4 vigilant Human Detective; then it becomes Mileva,
    /// 5/5 and legendary, granting other creatures indestructible, and
    /// re-activating the first keeps the name (ruling ba36d6263932).
    #[test]
    fn tenth_district_hero_becomes_mileva_in_stages() {
        use crate::support::game::plant_in_graveyard;
        use managym::state::card::Keyword;
        let mut s = five_color_setup(&[
            "Tenth District Hero",
            "Serra Angel",
            "Hill Giant",
            "Gray Ogre",
            "Hill Giant",
            "Serra Angel",
        ]);
        let hero = s.force_permanent_on_battlefield(0, "Tenth District Hero");
        let ally = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let angel = plant_in_graveyard(&mut s, 0, "Serra Angel");
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        let second_angel = plant_in_graveyard(&mut s, 0, "Serra Angel");
        let second_giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;

        s.set_player_mana_pool(0, "2W");
        activate(&mut s, hero, 1);
        pay_evidence_ability(&mut s, &[angel]);
        assert_eq!(s.game().characteristics(hero).pt(), (2, 3));
        assert!(!s
            .game()
            .characteristics(ally)
            .keywords
            .has(Keyword::Indestructible));

        s.set_player_mana_pool(0, "1W");
        activate(&mut s, hero, 0);
        pay_evidence_ability(&mut s, &[giant]);
        let view = s.game().characteristics(hero);
        assert_eq!(view.pt(), (4, 4));
        assert!(view.keywords.has(Keyword::Vigilance));

        s.set_player_mana_pool(0, "2W");
        activate(&mut s, hero, 1);
        pay_evidence_ability(&mut s, &[second_angel]);
        let view = s.game().characteristics(hero);
        assert_eq!(view.pt(), (5, 5));
        assert_eq!(view.name, "Mileva, the Stalwart");
        assert!(view.is_legendary);
        assert!(s
            .game()
            .characteristics(ally)
            .keywords
            .has(Keyword::Indestructible));
        assert!(
            !view.keywords.has(Keyword::Indestructible),
            "other creatures only"
        );

        s.set_player_mana_pool(0, "1W");
        activate(&mut s, hero, 0);
        pay_evidence_ability(&mut s, &[second_giant]);
        let view = s.game().characteristics(hero);
        assert_eq!(view.pt(), (4, 4), "the later base-stat setter wins");
        assert_eq!(view.name, "Mileva, the Stalwart");
        assert!(view.is_legendary);
        assert!(s
            .game()
            .characteristics(ally)
            .keywords
            .has(Keyword::Indestructible));
    }

    /// Unyielding Gatekeeper returns a permanent you controlled tapped, and
    /// gives an opponent's permanent's controller a Detective (rulings).
    #[test]
    fn unyielding_gatekeeper_returns_yours_tapped_or_pays_the_opponent_a_detective() {
        use crate::support::inspect::tapped;
        for mine in [true, false] {
            let mut s = five_color_setup(&["Unyielding Gatekeeper", "Hill Giant"]);
            let giant = s.force_permanent_on_battlefield(usize::from(!mine), "Hill Giant");
            s.advance_to_active_step(0, StepKind::Main);
            s.game_mut().mana_payment[0] = ManaPayment::Auto;
            cast_face_down(&mut s, "Unyielding Gatekeeper");
            turn_up(&mut s, "1W");
            pass_until(&mut s, ActionSpaceKind::ChooseTarget);
            assert!(s.choose_target(Target::Permanent(giant)));
            settle(&mut s);
            assert!(s.game().state.permanents[giant].is_none(), "exiled");
            let back = s.battlefield_permanents_named(0, "Hill Giant");
            let detectives = s.battlefield_permanents_named(1, "Detective Token").len();
            if mine {
                assert_eq!(back.len(), 1);
                assert!(tapped(&s, back[0]), "returns tapped");
                assert_eq!(detectives, 0);
            } else {
                assert!(back.is_empty());
                assert_eq!(detectives, 1);
            }
        }
    }

    /// Exiling your own token ends it: nothing returns and no Detective is
    /// made (ruling ca3d268dfeab).
    #[test]
    fn unyielding_gatekeeper_exiling_your_token_makes_no_detective() {
        let mut s = five_color_setup(&["Unyielding Gatekeeper", "Sharp-Eyed Rookie", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Sharp-Eyed Rookie");
        enters(&mut s, 0, "Hill Giant");
        let clue = s.battlefield_permanents_named(0, "Clue Token")[0];
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        cast_face_down(&mut s, "Unyielding Gatekeeper");
        turn_up(&mut s, "1W");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(clue)));
        settle(&mut s);
        assert_eq!(clues(&s), 0);
        for seat in [0, 1] {
            assert!(s
                .battlefield_permanents_named(seat, "Detective Token")
                .is_empty());
        }
    }

    /// Surveillance Monitor makes a Thopter when its own enter trigger
    /// collects evidence, and not when the payment is declined.
    #[test]
    fn surveillance_monitor_makes_a_thopter_for_collected_evidence() {
        use crate::support::game::plant_in_graveyard;
        for collect in [true, false] {
            let mut s = five_color_setup(&["Surveillance Monitor", "Serra Angel"]);
            let fuel = plant_in_graveyard(&mut s, 0, "Serra Angel");
            let id = crate::support::inspect::library_card(&s, 0, "Surveillance Monitor");
            crate::support::game::move_card(&mut s, id, ZoneType::Battlefield);
            s.game_mut().scenario_refresh_priority().unwrap();
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            if collect {
                pay_evidence_ability(&mut s, &[fuel]);
            } else {
                choose(&mut s, |a| matches!(a, Action::Decline { .. }));
                settle(&mut s);
            }
            let thopters = s.battlefield_permanents_named(0, "Thopter Token").len();
            assert_eq!(thopters, usize::from(collect), "{collect}");
            let expected = if collect {
                ZoneType::Exile
            } else {
                ZoneType::Graveyard
            };
            assert_eq!(zone_of(&s, fuel), Some(expected));
        }
    }

    /// Surveillance Monitor triggers for any evidence collected, here the
    /// cost of Tenth District Hero's ability (ruling d6bce79b78dd).
    #[test]
    fn surveillance_monitor_triggers_on_evidence_collected_for_any_reason() {
        use crate::support::game::plant_in_graveyard;
        let mut s =
            five_color_setup(&["Surveillance Monitor", "Tenth District Hero", "Serra Angel"]);
        s.force_permanent_on_battlefield(0, "Surveillance Monitor");
        let hero = s.force_permanent_on_battlefield(0, "Tenth District Hero");
        let fuel = plant_in_graveyard(&mut s, 0, "Serra Angel");
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "2W");
        activate(&mut s, hero, 1);
        pay_evidence_ability(&mut s, &[fuel]);
        assert_eq!(s.battlefield_permanents_named(0, "Thopter Token").len(), 1);
    }

    /// A pump from before the second ability resolves is not overwritten:
    /// only base-setting effects are (ruling 077a17bbe6e9).
    #[test]
    fn tenth_district_hero_keeps_a_pump_that_predates_its_base_setting() {
        use crate::support::{
            game::{force_new_card_in_hand, plant_in_graveyard},
            play::cast_card,
        };
        let mut s = five_color_setup(&["Tenth District Hero", "Desperate Measures", "Hill Giant"]);
        let hero = s.force_permanent_on_battlefield(0, "Tenth District Hero");
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "B");
        let measures = force_new_card_in_hand(&mut s, 0, "Desperate Measures");
        cast_card(&mut s, measures);
        assert!(s.choose_target(Target::Permanent(hero)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(hero).pt(), (3, 2));
        s.set_player_mana_pool(0, "1W");
        activate(&mut s, hero, 0);
        pay_evidence_ability(&mut s, &[giant]);
        assert_eq!(
            s.game().characteristics(hero).pt(),
            (5, 3),
            "4/4 base, +1/-1"
        );
    }

    /// The cost reduction cannot take the price below {G}, however much
    /// toughness you control (ruling d0ae351ff2d7).
    #[test]
    fn the_pride_of_hull_clade_never_costs_less_than_one_green() {
        use crate::support::{game::move_to_hand, play::cast_card};
        let mut s = five_color_setup(&["The Pride of Hull Clade", "Hill Giant"]);
        for _ in 0..4 {
            s.force_permanent_on_battlefield(0, "Hill Giant");
        }
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let card = move_to_hand(&mut s, "The Pride of Hull Clade");
        s.set_player_mana_pool(0, "G");
        cast_card(&mut s, card);
        pay_rest(&mut s);
        settle(&mut s);
        let pride = crate::support::inspect::now(&s, card);
        assert!(
            s.game().state.permanent_of(pride).is_some(),
            "{{G}} suffices"
        );
    }

    /// The Pride's mana value is its printed one on the stack and on the
    /// battlefield, however much toughness you control (ruling
    /// 646124b6ca61).
    #[test]
    fn the_pride_of_hull_clade_keeps_its_mana_value() {
        use crate::support::game::move_to_hand;
        let mana_value = |giants: usize| {
            let mut s = five_color_setup(&["The Pride of Hull Clade", "Hill Giant"]);
            for _ in 0..giants {
                s.force_permanent_on_battlefield(0, "Hill Giant");
            }
            s.advance_to_active_step(0, StepKind::Main);
            s.game_mut().mana_payment[0] = ManaPayment::Auto;
            let card = move_to_hand(&mut s, "The Pride of Hull Clade");
            let object = crate::support::inspect::now(&s, card);
            s.game().state[object].mana_value_with_x(0)
        };
        assert_eq!(mana_value(0), mana_value(4));
    }

    /// Tenth District Hero's second ability asks only whether it is a
    /// Detective, however it became one: Glamer Gifter gives it every
    /// creature type (ruling 41464a4e1cbd).
    #[test]
    fn tenth_district_hero_becomes_mileva_as_a_detective_by_any_other_means() {
        use crate::support::{game::plant_in_graveyard, play::enter_until_target};
        let mut s = five_color_setup(&["Tenth District Hero", "Glamer Gifter", "Serra Angel"]);
        let hero = s.force_permanent_on_battlefield(0, "Tenth District Hero");
        let angel = plant_in_graveyard(&mut s, 0, "Serra Angel");
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "2W");
        activate(&mut s, hero, 1);
        pay_evidence_ability(&mut s, &[angel]);
        assert_eq!(
            s.game().characteristics(hero).name,
            "Tenth District Hero",
            "not a Detective yet, so nothing happens"
        );
        let angel = plant_in_graveyard(&mut s, 0, "Serra Angel");
        enter_until_target(&mut s, "Glamer Gifter");
        assert!(s.choose_target(Target::Permanent(hero)));
        settle(&mut s);
        s.set_player_mana_pool(0, "2W");
        activate(&mut s, hero, 1);
        pay_evidence_ability(&mut s, &[angel]);
        assert_eq!(s.game().characteristics(hero).name, "Mileva, the Stalwart");
    }

    /// The reduction is read once the spell is on the stack, so a card
    /// whose toughness counts your hand shrinks as the Pride leaves it
    /// (ruling bbfc7f00b9d2): with Maro out and `n` cards in hand, the
    /// Pride costs `12 - n`.
    #[test]
    fn the_pride_of_hull_clade_reads_toughness_after_moving_to_the_stack() {
        use crate::support::{
            game::move_to_hand,
            inspect::hand,
            play::{castable_with_pool, pay_rest},
        };
        let mut s = five_color_setup(&["The Pride of Hull Clade", "Maro"]);
        s.force_permanent_on_battlefield(0, "Maro");
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let card = move_to_hand(&mut s, "The Pride of Hull Clade");
        let n = hand(&s, 0).len();
        let pool = |total: usize| format!("{}G", total - 1);
        assert!(!castable_with_pool(&mut s, &pool(11 - n), card));
        assert!(castable_with_pool(&mut s, &pool(12 - n), card));
        crate::support::play::cast_card(&mut s, card);
        pay_rest(&mut s);
        settle(&mut s);
        assert!(s
            .game()
            .state
            .permanent_of(crate::support::inspect::now(&s, card))
            .is_some());
    }

    /// The total cost is fixed before mana abilities are paid: sacrificing
    /// a creature to Phyrexian Tower mid-payment does not raise it
    /// (ruling 3158ea6db89d), and only the payer acts meanwhile (ruling
    /// bafa51773ad6).
    #[test]
    fn the_pride_of_hull_clade_cost_ignores_toughness_lost_to_mana_abilities() {
        use crate::support::{
            game::move_to_hand,
            play::{cast_card, pay_rest},
        };
        let mut s = five_color_setup(&["The Pride of Hull Clade", "Hill Giant", "Phyrexian Tower"]);
        for _ in 0..2 {
            s.force_permanent_on_battlefield(0, "Hill Giant");
        }
        let tower = s.force_permanent_on_battlefield(0, "Phyrexian Tower");
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Manual;
        let card = move_to_hand(&mut s, "The Pride of Hull Clade");
        s.set_player_mana_pool(0, "2G");
        cast_card(&mut s, card);
        // 6 toughness leaves {4}{G}: {2}{G} from the pool, {B}{B} from the Tower.
        crate::support::play::activate(&mut s, tower, 0);
        for _ in 0..8 {
            assert_eq!(
                s.action_space().player,
                Some(PlayerId(0)),
                "only the payer acts"
            );
            let pick = s.action_space().actions.iter().position(|a| {
                matches!(
                    a,
                    Action::SelectCard { .. } | Action::ChooseMode { mode: 1, .. }
                )
            });
            match pick {
                Some(i) => s.step_action(i),
                None => break,
            }
        }
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
        assert_eq!(
            s.battlefield_permanents_named(0, "The Pride of Hull Clade")
                .len(),
            1
        );
    }

    /// Unyielding Gatekeeper returns nothing, and its former controller
    /// gets the Detective, if you lost control before the ability resolves
    /// (ruling 0c31608c97d2).
    #[test]
    fn unyielding_gatekeeper_pays_the_current_controller_when_control_was_lost() {
        use crate::support::{game::force_new_card_in_hand, play::cast_card};
        let mut s = five_color_setup(&[
            "Unyielding Gatekeeper",
            "Hill Giant",
            "Control Magic",
            "Disenchant",
        ]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "2UU");
        let magic = force_new_card_in_hand(&mut s, 0, "Control Magic");
        cast_card(&mut s, magic);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        let aura = s.battlefield_permanents_named(0, "Control Magic")[0];
        cast_face_down(&mut s, "Unyielding Gatekeeper");
        turn_up(&mut s, "1W");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(giant)));
        s.set_player_mana_pool(0, "1W");
        let disenchant = force_new_card_in_hand(&mut s, 0, "Disenchant");
        cast_card(&mut s, disenchant);
        assert!(s.choose_target(Target::Permanent(aura)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
        assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
        assert_eq!(
            s.battlefield_permanents_named(1, "Detective Token").len(),
            1
        );
    }

    /// The Pride of Hull Clade costs {X} less, X being the total toughness
    /// of your creatures.
    #[test]
    fn the_pride_of_hull_clade_costs_less_by_total_toughness() {
        use crate::support::{game::move_to_hand, play::cast_card};
        let mut s = five_color_setup(&["The Pride of Hull Clade", "Hill Giant", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Hill Giant");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let card = move_to_hand(&mut s, "The Pride of Hull Clade");
        s.set_player_mana_pool(0, "5G");
        cast_card(&mut s, card);
        pay_rest(&mut s);
        settle(&mut s);
        let pride = crate::support::inspect::now(&s, card);
        assert!(
            s.game().state.permanent_of(pride).is_some(),
            "5 toughness leaves {{5}}{{G}}"
        );
    }

    /// A defender Pride can attack the turn it is activated on (ruling
    /// 6), and the granted draw trigger counts the toughness the creature
    /// last had if it dies before the trigger resolves (ruling cfdeab6e1291).
    #[test]
    fn the_pride_of_hull_clade_grants_attack_and_draws_by_last_known_toughness() {
        use crate::support::play::activate;
        let mut s = five_color_setup(&["The Pride of Hull Clade", "Hill Giant", "Lightning Bolt"]);
        let pride = s.force_permanent_on_battlefield(0, "The Pride of Hull Clade");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        clear_summoning_sickness(&mut s, pride);
        clear_summoning_sickness(&mut s, giant);
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "2UU");
        activate(&mut s, pride, 0);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[giant]);
        let before = s.zone_size(0, ZoneType::Hand);
        for _ in 0..8 {
            if !s.game().state.stack_objects.is_empty() {
                break;
            }
            s.pass_priority();
        }
        assert_eq!(s.game().state.stack_objects.len(), 1, "draw trigger waits");
        bolt(&mut s, giant);
        settle(&mut s);
        assert!(s.game().state.permanents[giant].is_none(), "giant died");
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 3);
    }

    /// A target creature with defender can attack this turn (ruling 6).
    #[test]
    fn the_pride_of_hull_clade_lets_a_defender_attack() {
        use crate::support::{inspect::tapped, play::activate};
        let mut s = five_color_setup(&["The Pride of Hull Clade"]);
        let pride = s.force_permanent_on_battlefield(0, "The Pride of Hull Clade");
        clear_summoning_sickness(&mut s, pride);
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "2UU");
        activate(&mut s, pride, 0);
        assert!(s.choose_target(Target::Permanent(pride)));
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[pride]);
        assert!(tapped(&s, pride), "defender attacked");
    }

    /// Exiling an opponent's creature you stole returns it tapped under your
    /// control (ruling ca3d268dfeab).
    #[test]
    fn unyielding_gatekeeper_returns_a_stolen_permanent_under_your_control() {
        use crate::support::{game::force_new_card_in_hand, inspect::tapped, play::cast_card};
        let mut s = five_color_setup(&["Unyielding Gatekeeper", "Hill Giant", "Control Magic"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "2UU");
        let magic = force_new_card_in_hand(&mut s, 0, "Control Magic");
        cast_card(&mut s, magic);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(
            s.game().state.permanents[giant]
                .as_ref()
                .unwrap()
                .controller,
            PlayerId(0)
        );
        cast_face_down(&mut s, "Unyielding Gatekeeper");
        turn_up(&mut s, "1W");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        let back = s.battlefield_permanents_named(0, "Hill Giant");
        assert_eq!(back.len(), 1, "returns under your control");
        assert!(tapped(&s, back[0]));
        assert!(s
            .battlefield_permanents_named(1, "Detective Token")
            .is_empty());
    }

    /// CR 106.6 and ruling bb7ab3076a14: Tin Street Gossip's mana pays for a
    /// face-down spell, and for nothing else.
    #[test]
    fn tin_street_gossip_mana_pays_only_for_face_down_spells() {
        use crate::support::{
            game::{clear_summoning_sickness, five_color_unfunded_setup, move_to_hand},
            inspect::tapped,
            play::{cast_profile, castable, tap_for_mana},
        };
        use managym::{
            agent::observation::Observation,
            state::{card::SpellProfile, mana::ManaCost},
        };
        let mut s =
            five_color_unfunded_setup(&["Tin Street Gossip", "Concealed Weapon", "Lightning Bolt"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let gossip = s.force_permanent_on_battlefield(0, "Tin Street Gossip");
        clear_summoning_sickness(&mut s, gossip);
        s.allow_priority_floats();
        let bolt = move_to_hand(&mut s, "Lightning Bolt");
        let weapon = move_to_hand(&mut s, "Concealed Weapon");
        s.game_mut().scenario_refresh_priority().unwrap();
        tap_for_mana(&mut s, gossip);
        let view = Observation::for_player(s.game(), PlayerId(0));
        let restriction = view.agent.pooled_mana_classes[0]
            .restriction
            .as_deref()
            .unwrap();
        for purpose in ["face-down spells", "turning a creature face up"] {
            assert!(restriction.contains(purpose), "{restriction}");
        }
        assert!(!castable(&mut s, bolt));
        assert!(!s
            .game()
            .can_pay_mana_cost(PlayerId(0), &ManaCost::parse("1")));
        let mountain = s.force_permanent_on_battlefield(0, "Mountain");
        cast_profile(&mut s, weapon, SpellProfile::FaceDown);
        settle(&mut s);
        assert!(tapped(&s, gossip));
        assert!(tapped(&s, mountain));
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
        let object = crate::support::inspect::now(&s, weapon);
        assert!(s.game().state[object].is_face_down());
    }

    /// CR 116.2b, 708.2: the same mana turns a face-down creature face up.
    #[test]
    fn tin_street_gossip_mana_turns_a_creature_face_up() {
        use crate::support::{
            game::{clear_summoning_sickness, five_color_unfunded_setup},
            inspect::tapped,
        };
        let mut s = five_color_unfunded_setup(&["Tin Street Gossip", "Concealed Weapon"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let object = cast_face_down(&mut s, "Concealed Weapon");
        let gossip = s.force_permanent_on_battlefield(0, "Tin Street Gossip");
        clear_summoning_sickness(&mut s, gossip);
        let mountain = s.force_permanent_on_battlefield(0, "Mountain");
        s.allow_priority_floats();
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::TurnFaceUp { object: o, .. } if *o == object),
        );
        pay_rest(&mut s);
        assert!(tapped(&s, gossip));
        assert!(tapped(&s, mountain));
        assert!(!s.game().state[object].is_face_down());
    }

    /// Attack with the listed creatures, aim every Tolsimir trigger at
    /// `blocker`, and stop at the first block declaration.
    fn attack_and_reach_blocks(s: &mut Scenario, attackers: &[PermanentId], blocker: PermanentId) {
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(s, attackers);
        for _ in 0..60 {
            match s.action_space().kind {
                ActionSpaceKind::DeclareBlocker => return,
                ActionSpaceKind::ChooseTarget => {
                    assert!(s.choose_target(Target::Permanent(blocker)));
                }
                ActionSpaceKind::Priority => s.pass_priority(),
                _ => s.step_action(0),
            }
        }
        panic!("never reached blocks: {:?}", s.action_space());
    }

    fn block_choices(s: &Scenario) -> Vec<Option<PermanentId>> {
        s.action_space()
            .actions
            .iter()
            .map(|action| match action {
                Action::DeclareBlocker { attacker, .. } => *attacker,
                other => panic!("unexpected {other:?}"),
            })
            .collect()
    }

    fn tolsimir_board(
        extra_wolf: bool,
    ) -> (
        Scenario,
        PermanentId,
        PermanentId,
        Option<PermanentId>,
        PermanentId,
    ) {
        let mut s =
            five_color_setup(&["Tolsimir, Midnight's Light", "Hill Giant", "Lightning Bolt"]);
        let tolsimir = s.force_permanent_on_battlefield(0, "Tolsimir, Midnight's Light");
        let voja = s
            .game_mut()
            .create_token("token.voja_fenstalker", PlayerId(0))
            .unwrap();
        let wolf = extra_wolf.then(|| {
            s.game_mut()
                .create_token("token.wolf_2_2_g", PlayerId(0))
                .unwrap()
        });
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        for id in [tolsimir, voja].into_iter().chain(wolf) {
            clear_summoning_sickness(&mut s, id);
        }
        (s, tolsimir, voja, wolf, giant)
    }

    /// Tolsimir enters with Voja Fenstalker, a legendary 5/5 green and white
    /// Wolf with trample.
    #[test]
    fn tolsimir_creates_voja_fenstalker() {
        use crate::support::{game::move_to_hand, play::cast_card};
        use managym::state::{card::Keyword, mana::Color};
        let mut s = five_color_setup(&["Tolsimir, Midnight's Light"]);
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let card = move_to_hand(&mut s, "Tolsimir, Midnight's Light");
        s.set_player_mana_pool(0, "2WWG");
        cast_card(&mut s, card);
        crate::support::play::resolve_top(&mut s);
        settle(&mut s);
        let tokens = s.battlefield_permanents_named(0, "Voja Fenstalker");
        assert_eq!(tokens.len(), 1);
        let face = s.game().characteristics(tokens[0]);
        assert_eq!(face.pt(), (5, 5));
        assert_eq!(face.creature_types.listed(), ["Wolf"]);
        assert_eq!(
            face.colors,
            managym::state::mana::Colors::from_iter([Color::White, Color::Green])
        );
        assert!(face.keywords.has(Keyword::Trample));
    }

    /// The Wolf trigger forces the targeted creature to block that Wolf: it
    /// can neither decline nor block Tolsimir (CR 509.1c).
    #[test]
    fn tolsimir_forces_the_targeted_creature_to_block_that_wolf() {
        let (mut s, tolsimir, voja, _, giant) = tolsimir_board(false);
        attack_and_reach_blocks(&mut s, &[tolsimir, voja], giant);
        assert_eq!(block_choices(&s), vec![Some(voja)]);
    }

    /// Without Tolsimir attacking, the intervening "if" stops the trigger.
    #[test]
    fn tolsimir_trigger_needs_tolsimir_to_have_attacked() {
        let (mut s, _, voja, _, giant) = tolsimir_board(false);
        attack_and_reach_blocks(&mut s, &[voja], giant);
        assert_eq!(block_choices(&s).len(), 2);
        assert!(block_choices(&s).contains(&None));
    }

    /// Tolsimir dying with the trigger on the stack does not matter: it
    /// attacked this combat (CR 508.1a, 603.4).
    #[test]
    fn tolsimir_trigger_resolves_after_tolsimir_dies() {
        let (mut s, tolsimir, voja, _, giant) = tolsimir_board(false);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[tolsimir, voja]);
        assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(giant)));
        bolt(&mut s, tolsimir);
        assert!(
            s.game().state.permanents[tolsimir].is_none(),
            "Tolsimir died"
        );
        for _ in 0..60 {
            match s.action_space().kind {
                ActionSpaceKind::DeclareBlocker => break,
                ActionSpaceKind::Priority => s.pass_priority(),
                _ => s.step_action(0),
            }
        }
        assert_eq!(block_choices(&s), vec![Some(voja)]);
    }

    /// Two Wolves aimed at one creature: it must block one of them, not
    /// decline, and may pick either (both meet one requirement).
    #[test]
    fn tolsimir_with_two_wolves_requires_blocking_one_of_them() {
        let (mut s, tolsimir, voja, wolf, giant) = tolsimir_board(true);
        let wolf = wolf.unwrap();
        attack_and_reach_blocks(&mut s, &[tolsimir, voja, wolf], giant);
        let mut choices = block_choices(&s);
        choices.sort();
        assert_eq!(choices, {
            let mut expected = vec![Some(voja), Some(wolf)];
            expected.sort();
            expected
        });
    }

    /// The pending block requirement is public: both seats see the blocker's
    /// `BlockRequirement` effect and its description (CR 509.1c).
    #[test]
    fn tolsimir_block_requirement_is_projected_to_both_seats() {
        use managym::agent::observation::Observation;
        let (mut s, tolsimir, voja, _, giant) = tolsimir_board(false);
        attack_and_reach_blocks(&mut s, &[tolsimir, voja], giant);
        for seat in [PlayerId(0), PlayerId(1)] {
            let view = Observation::for_player(s.game(), seat);
            let required: Vec<_> = view
                .agent_permanents
                .iter()
                .chain(&view.opponent_permanents)
                .flat_map(|row| &row.effects)
                .filter(|effect| effect.modification == "BlockRequirement")
                .collect();
            assert_eq!(required.len(), 1, "seat {seat:?}");
            assert!(
                required[0]
                    .description
                    .as_deref()
                    .is_some_and(|d| d.contains("block")),
                "{:?}",
                required[0].description
            );
        }
    }

    /// A tapped creature stays unable to block: the block requirement
    /// yields to the restriction (CR 509.1c), so no block is offered.
    #[test]
    fn tolsimir_block_requirement_yields_to_a_block_restriction() {
        let (mut s, tolsimir, voja, _, giant) = tolsimir_board(false);
        s.game_mut().state.permanents[giant]
            .as_mut()
            .unwrap()
            .tapped = true;
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[tolsimir, voja]);
        for _ in 0..60 {
            match s.action_space().kind {
                ActionSpaceKind::DeclareBlocker => panic!("a tapped creature was offered a block"),
                ActionSpaceKind::ChooseTarget => {
                    assert!(s.choose_target(Target::Permanent(giant)));
                }
                ActionSpaceKind::Priority => s.pass_priority(),
                _ => s.step_action(0),
            }
            if s.life(1) < 20 {
                break;
            }
        }
        assert!(s.life(1) < 20, "both attackers connected");
    }
}

mod yarus_and_vannifar {
    use super::{board, pt};
    use crate::support::{
        game::{move_to_hand, Scenario},
        inspect::{counters_of, keywords},
        play::{bolt, castable, choose, pass_until, settle},
    };
    use managym::{
        agent::{
            action::{Action, ActionSpaceKind},
            observation::Observation,
        },
        flow::turn::StepKind,
        state::{
            card::Keyword,
            game_object::{ObjectId, PermanentId, PlayerId, Target},
            permanent::CounterKind,
            zone::ZoneType,
        },
    };

    /// Cloak the top library card named `name` for seat 0 (CR 701.58a).
    pub(super) fn cloak(s: &mut Scenario, name: &str) -> (ObjectId, PermanentId) {
        let card = crate::support::inspect::library_card(s, 0, name);
        let object = s.game_mut().cloak(card, PlayerId(0));
        let id = s.game().state.permanent_of(object).expect("cloaked");
        (object, id)
    }

    /// CR 708.8 and Yarus's rulings: a dying face-down creature returns face
    /// down and turns face up at once, so Sumala Sentry sees it turn up.
    #[test]
    fn yarus_returns_a_dying_face_down_creature_face_up() {
        let mut s = board(&[
            "Yarus, Roar of the Old Gods",
            "Sumala Sentry",
            "Hill Giant",
            "Lightning Bolt",
        ]);
        s.force_permanent_on_battlefield(0, "Yarus, Roar of the Old Gods");
        let sentry = s.force_permanent_on_battlefield(0, "Sumala Sentry");
        let (object, id) = cloak(&mut s, "Hill Giant");
        assert!(s.game().state[object].is_face_down());
        bolt(&mut s, id);
        settle(&mut s);
        let giants = s.battlefield_permanents_named(0, "Hill Giant");
        assert_eq!(giants.len(), 1, "returned face up");
        assert_eq!(counters_of(&s, giants[0], CounterKind::PlusOnePlusOne), 1);
        assert_eq!(pt(&s, giants[0]), (4, 4));
        assert_eq!(counters_of(&s, sentry, CounterKind::PlusOnePlusOne), 1);
    }

    /// Ruling 77130bb0d87a: Yarus dying with face-down creatures triggers once
    /// for each of them, so both return face up.
    #[test]
    fn yarus_dying_with_face_down_creatures_returns_each() {
        let mut s = board(&[
            "Yarus, Roar of the Old Gods",
            "Hill Giant",
            "Gray Ogre",
            "Day of Judgment",
        ]);
        s.force_permanent_on_battlefield(0, "Yarus, Roar of the Old Gods");
        cloak(&mut s, "Hill Giant");
        cloak(&mut s, "Gray Ogre");
        s.set_player_mana_pool(0, "2WW");
        crate::support::play::cast_owned(&mut s, "Day of Judgment");
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Yarus, Roar of the Old Gods")
            .is_empty());
        assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    /// Two face-down creatures dealing combat damage to the same player draw
    /// once (ruling 893f2097ab3d).
    #[test]
    fn yarus_draws_once_per_player_damaged_by_several_face_down_creatures() {
        let mut s = board(&["Yarus, Roar of the Old Gods", "Hill Giant", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Yarus, Roar of the Old Gods");
        let (_, first) = cloak(&mut s, "Hill Giant");
        let (_, second) = cloak(&mut s, "Gray Ogre");
        for id in [first, second] {
            crate::support::game::clear_summoning_sickness(&mut s, id);
        }
        let hand = s.zone_size(0, ZoneType::Hand);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        crate::support::play::attack_with_group(&mut s, &[first, second]);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    /// A dead face-down creature's card that leaves the graveyard before the
    /// trigger resolves does not return (ruling 96ab15470416).
    #[test]
    fn yarus_returns_nothing_if_the_card_leaves_the_graveyard_first() {
        let mut s = board(&[
            "Yarus, Roar of the Old Gods",
            "Hill Giant",
            "Lightning Bolt",
            "Tormod's Crypt",
        ]);
        s.force_permanent_on_battlefield(0, "Yarus, Roar of the Old Gods");
        let crypt = s.force_permanent_on_battlefield(0, "Tormod's Crypt");
        let (_, id) = cloak(&mut s, "Hill Giant");
        bolt(&mut s, id);
        assert_eq!(s.game().state.stack_objects.len(), 1, "Yarus trigger waits");
        crate::support::play::activate(&mut s, crypt, 0);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
        assert!(s.battlefield_permanents_named(0, "").is_empty());
    }

    /// A permanent that can't be turned face up still returns face down, as
    /// a 2/2 without ward (ruling da58c28e45a8): Karlov Watchdog stops
    /// opponents turning permanents up during its controller's turn.
    #[test]
    fn yarus_returns_a_creature_face_down_when_it_cannot_turn_up() {
        let mut s = board(&[
            "Yarus, Roar of the Old Gods",
            "Karlov Watchdog",
            "Hill Giant",
            "Lightning Bolt",
        ]);
        s.force_permanent_on_battlefield(0, "Yarus, Roar of the Old Gods");
        s.force_permanent_on_battlefield(1, "Karlov Watchdog");
        let (_, id) = cloak(&mut s, "Hill Giant");
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.game_mut().scenario_refresh_priority().unwrap();
        s.pass_priority();
        bolt(&mut s, id);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
        let back = s.battlefield_permanents_named(0, "");
        assert_eq!(back.len(), 1, "back face down");
        assert_eq!(pt(&s, back[0]), (2, 2));
    }

    /// A cloaked instant is not a permanent card: it stays in the graveyard.
    #[test]
    fn yarus_leaves_a_non_permanent_card_in_the_graveyard() {
        let mut s = board(&["Yarus, Roar of the Old Gods", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Yarus, Roar of the Old Gods");
        let (object, id) = cloak(&mut s, "Lightning Bolt");
        bolt(&mut s, id);
        settle(&mut s);
        assert_eq!(
            crate::support::inspect::zone_of(&s, crate::support::inspect::now(&s, object)),
            Some(ZoneType::Graveyard)
        );
        assert!(s
            .battlefield_permanents_named(0, "Lightning Bolt")
            .is_empty());
    }

    /// Yarus draws once when face-down creatures connect, and gives every
    /// other creature haste.
    #[test]
    fn yarus_draws_for_face_down_combat_damage_and_grants_haste() {
        let mut s = board(&["Yarus, Roar of the Old Gods", "Hill Giant", "Gray Ogre"]);
        let yarus = s.force_permanent_on_battlefield(0, "Yarus, Roar of the Old Gods");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        assert!(keywords(&s, ogre).has(Keyword::Haste));
        assert!(!keywords(&s, yarus).has(Keyword::Haste));
        let (_, face_down) = cloak(&mut s, "Hill Giant");
        crate::support::game::clear_summoning_sickness(&mut s, face_down);
        let hand = s.zone_size(0, ZoneType::Hand);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        crate::support::play::attack_with_group(&mut s, &[face_down]);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    fn reach_vannifar_mode(s: &mut Scenario, mode: usize) {
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        pass_until(s, ActionSpaceKind::Modal);
        choose(
            s,
            |a| matches!(a, Action::ChooseMode { mode: m, .. } if usize::from(*m) == mode),
        );
    }

    /// Vannifar cloaks a chosen card from hand: a 2/2 with ward {2} the
    /// opponent cannot identify, which its controller can still turn up.
    #[test]
    fn vannifar_cloaks_a_card_from_hand_without_revealing_it() {
        let mut s = board(&["Vannifar, Evolved Enigma", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Vannifar, Evolved Enigma");
        let giant = move_to_hand(&mut s, "Hill Giant");
        let ours = format!("{:?}", Observation::for_player(s.game(), PlayerId(0)));
        assert!(ours.contains("Hill Giant"), "owner sees the card in hand");
        reach_vannifar_mode(&mut s, 0);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut s);
        let object = crate::support::inspect::now(&s, giant);
        assert!(s.game().state[object].is_face_down());
        let id = s.game().state.permanent_of(object).expect("on battlefield");
        assert_eq!(pt(&s, id), (2, 2));
        assert!(s.game().state.permanents[id]
            .as_ref()
            .is_some_and(|p| !p.plain_face_down_entry));
        let theirs = format!("{:?}", Observation::for_player(s.game(), PlayerId(1)));
        assert!(
            !theirs.contains("Hill Giant"),
            "opponent view leaks the cloaked card"
        );
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "3R");
        s.game_mut().scenario_refresh_priority().unwrap();
        let space = s.game_mut().action_space().unwrap();
        assert!(
            space
                .actions
                .iter()
                .any(|a| matches!(a, Action::TurnFaceUp { .. })),
            "{space:?}"
        );
    }

    /// Choosing the hand mode with an empty hand is legal and does nothing.
    #[test]
    fn vannifar_cloak_mode_with_an_empty_hand_does_nothing() {
        let mut s = board(&["Vannifar, Evolved Enigma"]);
        s.force_permanent_on_battlefield(0, "Vannifar, Evolved Enigma");
        crate::support::game::clear_hand(&mut s, 0);
        reach_vannifar_mode(&mut s, 0);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "").is_empty());
        assert!(s.game().state.stack_objects.is_empty());
    }

    /// The counter mode reaches colorless creatures, face-down ones included,
    /// and skips colored creatures.
    #[test]
    fn vannifar_counters_go_on_colorless_creatures_only() {
        let mut s = board(&["Vannifar, Evolved Enigma", "Hill Giant", "Gray Ogre"]);
        let vannifar = s.force_permanent_on_battlefield(0, "Vannifar, Evolved Enigma");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let (_, face_down) = cloak(&mut s, "Hill Giant");
        reach_vannifar_mode(&mut s, 1);
        settle(&mut s);
        assert_eq!(counters_of(&s, face_down, CounterKind::PlusOnePlusOne), 1);
        assert_eq!(counters_of(&s, vannifar, CounterKind::PlusOnePlusOne), 0);
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 0);
    }

    /// While Vannifar's controller picks the card to cloak, the waiting seat
    /// cannot see the hand, and forks of the pending choice reach the same
    /// cloak without disturbing the original.
    #[test]
    fn vannifar_cloak_choice_is_private_and_forks_replay() {
        let mut s = board(&["Vannifar, Evolved Enigma", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Vannifar, Evolved Enigma");
        let giant = move_to_hand(&mut s, "Hill Giant");
        reach_vannifar_mode(&mut s, 0);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let waiting = format!("{:?}", Observation::for_player(s.game(), PlayerId(1)));
        assert!(
            !waiting.contains("Hill Giant"),
            "waiting seat sees the hand"
        );
        let root = s.game().state.deterministic_hash();
        let mut fork =
            crate::support::play::fork_choosing(&s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut fork);
        let cloaked = crate::support::inspect::now(&fork, giant);
        assert!(fork.game().state[cloaked].is_face_down());
        assert_eq!(s.game().state.deterministic_hash(), root);
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    }

    /// Ruling bb7ab3076a14: Tin Street Gossip's mana can't cast a spell that
    /// cloaks cards, because that spell is not cast face down.
    #[test]
    fn tin_street_gossip_mana_cannot_cast_a_cloaking_creature_spell() {
        use crate::support::{
            game::{clear_summoning_sickness, five_color_unfunded_setup},
            play::tap_for_mana,
        };
        let mut s = five_color_unfunded_setup(&["Tin Street Gossip", "Vannifar, Evolved Enigma"]);
        let gossip = s.force_permanent_on_battlefield(0, "Tin Street Gossip");
        clear_summoning_sickness(&mut s, gossip);
        s.allow_priority_floats();
        let vannifar = move_to_hand(&mut s, "Vannifar, Evolved Enigma");
        s.game_mut().scenario_refresh_priority().unwrap();
        tap_for_mana(&mut s, gossip);
        assert!(!castable(&mut s, vannifar));
    }
}

mod crocodelf_and_maverick_witnesses {
    use super::board;
    use crate::support::{
        game::{clear_summoning_sickness, move_card},
        inspect::counters_of,
        play::{activate_card, attack_with_group, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{game_object::Target, permanent::CounterKind, zone::ZoneType},
    };

    /// Undercover Crocodelf investigates when it deals combat damage to a
    /// player (CR 510.2); face down it has no abilities, so it does not.
    #[test]
    fn undercover_crocodelf_investigates_on_combat_damage_to_a_player() {
        let mut s = board(&["Undercover Crocodelf"]);
        let crocodelf = s.force_permanent_on_battlefield(0, "Undercover Crocodelf");
        clear_summoning_sickness(&mut s, crocodelf);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[crocodelf]);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.life(1), 15);
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    }

    /// Rubblebelt Maverick's graveyard ability puts a +1/+1 counter on a
    /// target creature, exiles itself as a cost, and is sorcery-speed only.
    #[test]
    fn rubblebelt_maverick_exiles_itself_from_the_graveyard_for_a_counter() {
        for (step, offered) in [(StepKind::DeclareAttackers, false), (StepKind::Main, true)] {
            let mut s = board(&["Rubblebelt Maverick", "Gray Ogre"]);
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let card = crate::support::inspect::library_card(&s, 0, "Rubblebelt Maverick");
            let card = move_card(&mut s, card, ZoneType::Graveyard);
            s.advance_to_active_step(0, step);
            s.game_mut().scenario_refresh_priority().unwrap();
            let listed = s.action_space().actions.iter().any(
                |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == card),
            );
            assert_eq!(listed, offered, "{step:?}");
            if !offered {
                continue;
            }
            activate_card(&mut s, card, 0);
            if s.action_space().kind == ActionSpaceKind::ChooseTarget {
                assert!(s.choose_target(Target::Permanent(ogre)));
            }
            settle(&mut s);
            assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 1);
            assert_eq!(
                crate::support::inspect::zone_of(&s, crate::support::inspect::now(&s, card)),
                Some(ZoneType::Exile)
            );
        }
    }
}

mod gossip_and_yarus_witnesses {
    use super::board;
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup, move_to_hand},
        inspect::{now, tapped},
        play::{attack_with_group, cast_card, choose, pay_rest, settle},
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{
            game_object::{PlayerId, Target},
            player::ManaPayment,
            zone::ZoneType,
        },
    };

    /// CR 701.40c, 708.2 and ruling e4476042d40b: a cloaked creature card
    /// still turns up for its mana cost after Swift Reconfiguration made it a
    /// noncreature Vehicle, but Tin Street Gossip's mana only turns up
    /// creatures, so it cannot help pay (CR 106.6).
    #[test]
    fn tin_street_gossip_mana_cannot_turn_up_a_creature_card_made_a_vehicle() {
        let mut s = five_color_unfunded_setup(&[
            "Tin Street Gossip",
            "Hill Giant",
            "Swift Reconfiguration",
        ]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let (object, id) = super::yarus_and_vannifar::cloak(&mut s, "Hill Giant");
        let aura = move_to_hand(&mut s, "Swift Reconfiguration");
        s.set_player_mana_pool(0, "W");
        cast_card(&mut s, aura);
        assert!(s.choose_target(Target::Permanent(id)));
        settle(&mut s);
        assert!(!s.game().characteristics(id).types.is_creature());
        let gossip = s.force_permanent_on_battlefield(0, "Tin Street Gossip");
        clear_summoning_sickness(&mut s, gossip);
        let mut lands: Vec<_> = (0..3)
            .map(|_| s.force_permanent_on_battlefield(0, "Mountain"))
            .collect();
        s.allow_priority_floats();
        s.game_mut().scenario_refresh_priority().unwrap();
        let turn_up =
            |a: &Action| matches!(a, Action::TurnFaceUp { object: o, .. } if *o == object);
        assert!(
            !s.action_space().actions.iter().any(turn_up),
            "Gossip mana plus three lands cannot pay {{3}}{{R}} for a Vehicle"
        );
        lands.push(s.force_permanent_on_battlefield(0, "Mountain"));
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(&mut s, turn_up);
        pay_rest(&mut s);
        assert!(lands.iter().all(|&land| tapped(&s, land)));
        assert!(!s.game().state[object].is_face_down());
    }

    /// Yarus triggers for a face-down creature its controller stole, and
    /// the card returns under its owner's control (CR 110.2, 400.3).
    #[test]
    fn yarus_returns_a_stolen_face_down_creature_to_its_owner() {
        let mut s = board(&[
            "Yarus, Roar of the Old Gods",
            "Hill Giant",
            "Act of Treason",
            "Lightning Bolt",
        ]);
        s.force_permanent_on_battlefield(0, "Yarus, Roar of the Old Gods");
        let card = crate::support::inspect::library_card(&s, 1, "Hill Giant");
        let object = s.game_mut().manifest(card, PlayerId(1));
        let id = s.game().state.permanent_of(object).expect("manifested");
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "2R");
        let treason = move_to_hand(&mut s, "Act of Treason");
        cast_card(&mut s, treason);
        assert!(s.choose_target(Target::Permanent(id)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "").len(), 1, "stolen");
        crate::support::play::bolt(&mut s, id);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
        let back = s.battlefield_permanents_named(1, "Hill Giant");
        assert_eq!(back.len(), 1, "returned face up under its owner");
        assert!(!s.game().state[now(&s, card)].is_face_down());
    }

    /// A first-strike face-down creature and a regular one connect in
    /// different damage steps, so Yarus draws twice (CR 510.4).
    #[test]
    fn yarus_draws_in_both_the_first_strike_and_regular_damage_steps() {
        let mut s = board(&[
            "Yarus, Roar of the Old Gods",
            "Hill Giant",
            "Gray Ogre",
            "The Chase Is On",
        ]);
        s.force_permanent_on_battlefield(0, "Yarus, Roar of the Old Gods");
        let (_, first) = super::yarus_and_vannifar::cloak(&mut s, "Hill Giant");
        let (_, second) = super::yarus_and_vannifar::cloak(&mut s, "Gray Ogre");
        for id in [first, second] {
            clear_summoning_sickness(&mut s, id);
        }
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "2R");
        let chase = move_to_hand(&mut s, "The Chase Is On");
        cast_card(&mut s, chase);
        assert!(s.choose_target(Target::Permanent(first)));
        settle(&mut s);
        let hand = s.zone_size(0, ZoneType::Hand);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[first, second]);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
    }
}

mod cryptex {
    use super::*;
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_unfunded_setup, force_new_card_in_hand, pin_top,
            plant_in_graveyard,
        },
        inspect::{can_cast, counters_of, hand, has_action, now},
        play::{cast_card, choose_mode, pay_rest},
    };
    use managym::state::stack_object::StackObject;

    fn board() -> (Scenario, PermanentId) {
        let mut s = five_color_unfunded_setup(&[
            "Cryptex",
            "Gray Ogre",
            "Runeclaw Bear",
            "Raging Goblin",
            "Craw Wurm",
            "Surveillance Monitor",
            "Chalk Outline",
            "Release to Memory",
            "Molt Tender",
        ]);
        let source = s.force_permanent_on_battlefield(0, "Cryptex");
        (s, source)
    }

    fn selectable(s: &Scenario, id: ObjectId) -> bool {
        has_action(
            s,
            |a| matches!(a, Action::SelectCard { object, .. } if *object == id),
        )
    }

    #[test]
    fn needs_three_mana_value_in_your_own_graveyard() {
        let (mut s, source) = board();
        s.allow_priority_floats();
        plant_in_graveyard(&mut s, 1, "Gray Ogre");
        assert!(!offers_ability(&mut s, source, 0));
        plant_in_graveyard(&mut s, 0, "Forest");
        assert!(!offers_ability(&mut s, source, 0));
        plant_in_graveyard(&mut s, 0, "Runeclaw Bear");
        assert!(!offers_ability(&mut s, source, 0));
        plant_in_graveyard(&mut s, 0, "Raging Goblin");
        assert!(offers_ability(&mut s, source, 0));
    }

    #[test]
    fn mana_and_unlock_counter_resolve_without_the_stack() {
        for color in 0..5 {
            let (mut s, source) = board();
            s.allow_priority_floats();
            let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
            let extra = plant_in_graveyard(&mut s, 0, "Runeclaw Bear");
            activate(&mut s, source, 0);
            select_card(&mut s, ogre);
            assert!(has_action(&s, |a| matches!(a, Action::PayCost { .. })));
            select_card(&mut s, extra);
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
            choose_mode(&mut s, color);
            assert!(s.game().state.stack_objects.is_empty());
            assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
            assert_eq!(zone_of(&s, extra), Some(ZoneType::Exile));
            assert_eq!(counters_of(&s, source, CounterKind::Unlock), 1);
            let pool = &s.game().state.players[0].mana_pool;
            assert_eq!(pool.total(), 1);
            assert_eq!(pool.unit_color(0), color as u8);
        }
    }

    #[test]
    fn opponent_cannot_remove_evidence_during_casting() {
        for payment in [ManaPayment::Manual, ManaPayment::Auto] {
            let (mut s, source) = board();
            s.game_mut().mana_payment = [payment; 2];
            s.force_permanent_on_battlefield(0, "Surveillance Monitor");
            s.force_permanent_on_battlefield(0, "Chalk Outline");
            let hate = force_new_card_in_hand(&mut s, 1, "Release to Memory");
            s.set_player_mana_pool(1, "3W");
            let bear = plant_in_graveyard(&mut s, 0, "Runeclaw Bear");
            let goblin = plant_in_graveyard(&mut s, 0, "Raging Goblin");
            let spell = force_new_card_in_hand(&mut s, 0, "Raging Goblin");
            cast_card(&mut s, spell);
            if payment == ManaPayment::Manual {
                activate(&mut s, source, 0);
            }
            for card in [bear, goblin] {
                assert_eq!(s.action_space().player, Some(PlayerId(0)));
                assert_eq!(s.game().state.stack_objects.len(), 1);
                assert_eq!(zone_of(&s, bear), Some(ZoneType::Graveyard));
                select_card(&mut s, card);
            }
            if payment == ManaPayment::Manual {
                choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
                assert_eq!(s.game().state.stack_objects.len(), 1);
                choose_mode(&mut s, 3);
            }
            assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
            while s.action_space().kind == ActionSpaceKind::OrderTriggers {
                s.step_action(0);
            }
            let stack = &s.game().state.stack_objects;
            assert_eq!(stack.len(), 3);
            assert!(matches!(stack[0], StackObject::Spell(_)));
            s.pass_priority();
            assert!(can_cast(&s, hate));
            for card in [bear, goblin] {
                assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
            }
            settle(&mut s);
            for token in ["Detective Token", "Clue Token", "Thopter Token"] {
                assert_eq!(s.battlefield_permanents_named(0, token).len(), 1);
            }
        }
    }

    #[test]
    fn two_cryptexes_need_disjoint_evidence() {
        for cards in [
            &["Runeclaw Bear"; 3][..],
            &["Craw Wurm"],
            &["Gray Ogre", "Runeclaw Bear", "Raging Goblin"],
        ] {
            let (mut s, first) = board();
            let second = s.force_permanent_on_battlefield(0, "Cryptex");
            let fuel: Vec<_> = cards
                .iter()
                .map(|name| plant_in_graveyard(&mut s, 0, name))
                .collect();
            let spell = force_new_card_in_hand(&mut s, 0, "Runeclaw Bear");
            s.game_mut().scenario_refresh_priority().unwrap();
            if cards[0] != "Gray Ogre" {
                assert!(!can_cast(&s, spell));
                continue;
            }
            cast_card(&mut s, spell);
            activate(&mut s, first, 0);
            select_card(&mut s, fuel[1]);
            assert!(!selectable(&s, fuel[0]));
            select_card(&mut s, fuel[2]);
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
            choose_mode(&mut s, 4);
            activate(&mut s, second, 0);
            pay_rest(&mut s);
            for source in [first, second] {
                assert_eq!(counters_of(&s, source, CounterKind::Unlock), 1);
            }
            assert!(fuel
                .iter()
                .all(|id| zone_of(&s, *id) == Some(ZoneType::Exile)));
        }
    }

    #[test]
    fn molt_tender_and_cryptex_preserve_each_others_payment() {
        for tender_first in [true, false] {
            let (mut s, source) = board();
            let tender = s.force_permanent_on_battlefield(0, "Molt Tender");
            clear_summoning_sickness(&mut s, tender);
            let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
            let forest = plant_in_graveyard(&mut s, 0, "Forest");
            let spell = force_new_card_in_hand(&mut s, 0, "Runeclaw Bear");
            cast_card(&mut s, spell);
            if tender_first {
                activate(&mut s, tender, 1);
                assert!(!selectable(&s, ogre));
            } else {
                activate(&mut s, source, 0);
                assert!(!selectable(&s, forest));
            }
            pay_rest(&mut s);
            assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
            assert_eq!(zone_of(&s, forest), Some(ZoneType::Exile));
            assert_eq!(counters_of(&s, source, CounterKind::Unlock), 1);
        }
    }

    #[test]
    fn delve_and_outer_evidence_need_separate_cards() {
        let mut s = five_color_unfunded_setup(&[
            "Cryptex",
            "Polygraph Orb",
            "Treasure Cruise",
            "Gray Ogre",
        ]);
        s.force_permanent_on_battlefield(0, "Cryptex");
        let orb = s.force_permanent_on_battlefield(0, "Polygraph Orb");
        let cruise = force_new_card_in_hand(&mut s, 0, "Treasure Cruise");
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        s.set_player_mana_pool(0, "6");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, cruise));
        plant_in_graveyard(&mut s, 0, "Forest");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, cruise));
        s.set_player_mana_pool(0, "1");
        assert!(!offers_ability(&mut s, orb, 0));
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        assert!(offers_ability(&mut s, orb, 0));
    }

    #[test]
    fn five_unlock_counters_allow_sacrifice_to_surveil_then_draw() {
        let (mut s, source) = board();
        let artifact = card_of(&s, source);
        set_counters(&mut s, source, CounterKind::Unlock, 4);
        assert!(!offers_ability(&mut s, source, 1));
        set_counters(&mut s, source, CounterKind::Unlock, 5);
        let top = pin_top(&mut s, &["Forest", "Island", "Mountain", "Swamp"]);
        activate(&mut s, source, 1);
        assert_eq!(zone_of(&s, artifact), Some(ZoneType::Graveyard));
        resolve_top(&mut s);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        assert!(top[..3].iter().all(|&id| selectable(&s, id)));
        assert!(!selectable(&s, top[3]));
        select_card(&mut s, top[1]);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        select_card(&mut s, top[2]);
        settle(&mut s);
        assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Graveyard));
        assert_eq!(hand(&s, 0), [2, 0, 3].map(|i| now(&s, top[i])));
    }
}

mod a_killer_among_us {
    use super::*;
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::{keywords, now, permanent_named},
        play::{attack_with_group, choose_entry_value, spend_colorless},
    };
    use managym::{
        agent::{env::GameSnapshot, observation::Observation},
        state::{card::Keyword, effect::EffectDuration, permanent::ValueChoice},
    };

    const KILLER: &str = "A Killer Among Us";

    fn enter(s: &mut Scenario, name: &str) -> PermanentId {
        let card = cast_owned(s, KILLER);
        spend_colorless(s);
        resolve_top(s);
        let id = permanent_of(s, now(s, card)).unwrap();
        resolve_top(s);
        choose_entry_value(s, name);
        settle(s);
        id
    }

    fn attacking(choice: &str) -> (Scenario, PermanentId, PermanentId) {
        let mut s = five_color_setup(&[KILLER, "Gray Ogre", "Peter Parker's Camera"]);
        let killer = enter(&mut s, choice);
        for token in ["Human Token", "Goblin Token", "Merfolk Token"] {
            assert_eq!(s.battlefield_permanents_named(0, token).len(), 1);
        }
        let human = permanent_named(&s, "Human Token");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        for id in [human, ogre] {
            clear_summoning_sickness(&mut s, id);
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[human, ogre]);
        settle(&mut s);
        (s, killer, human)
    }

    #[test]
    fn replay_preserves_the_secret_and_public_reveal_on_an_unrelated_token() {
        use crate::support::game::deck;
        use managym::{
            agent::{action::ActionType, env::Env},
            flow::state_edit::{CardDestination, GameStateEdit},
            state::player::{GameSetup, PlayerConfig},
        };

        let mut live = Env::new(487, false, false);
        let mut setup = GameSetup::from(vec![
            PlayerConfig::new("chooser", deck(&[("Forest", 39), (KILLER, 1)])),
            PlayerConfig::new("other", deck(&[("Island", 40)])),
        ]);
        setup.mana_payment = [ManaPayment::Auto; 2];
        live.reset(setup).unwrap();
        live.step(0).unwrap();
        live.step(0).unwrap();
        live.edit_game_state([
            GameStateEdit::ClearHand { player: 0 },
            GameStateEdit::ClearHand { player: 1 },
        ])
        .unwrap();
        let mut edits = vec![
            GameStateEdit::MoveToBattlefield {
                player: 0,
                name: "Forest".into(),
                zone: None,
                controller: None,
                ready: true,
                tapped: false,
                attached_to: None,
            };
            5
        ];
        edits.extend([
            GameStateEdit::MoveCard {
                player: 0,
                name: KILLER.into(),
                zone: None,
                to: CardDestination::Hand,
            },
            GameStateEdit::CreateToken {
                key: "token.human".into(),
                controller: 0,
                ready: true,
                tapped: false,
            },
        ]);
        live.edit_game_state(edits).unwrap();
        let step = |env: &mut Env, kind| {
            let obs = env.decision_observation().unwrap();
            let index = obs
                .action_space
                .actions
                .iter()
                .position(|a| a.action_type == kind && a.declared != Some(false))
                .unwrap_or_else(|| panic!("missing {kind:?} in {:?}", obs.action_space.actions));
            env.step(index as i64).unwrap();
        };
        let restore = |env: &Env| {
            let snapshot = env.snapshot().unwrap();
            let cold = GameSnapshot::from_replay_json(&snapshot.to_replay_json().unwrap())
                .unwrap()
                .restore(Default::default())
                .unwrap();
            assert_eq!(env.state_digest().unwrap(), cold.state_digest().unwrap());
            cold
        };
        while live.decision_observation().unwrap().turn.step != StepKind::Main {
            step(&mut live, ActionType::PriorityPassPriority);
        }
        step(&mut live, ActionType::PriorityCastSpell);
        for _ in 0..4 {
            step(&mut live, ActionType::PriorityPassPriority);
        }
        step(&mut live, ActionType::ChooseMode);
        let mut cold = restore(&live);
        while cold.decision_observation().unwrap().turn.step != StepKind::DeclareAttackers {
            step(&mut cold, ActionType::PriorityPassPriority);
        }
        step(&mut cold, ActionType::DeclareAttacker);
        step(&mut cold, ActionType::PriorityActivateAbility);
        step(&mut cold, ActionType::ChooseTarget);
        let revealed = restore(&cold).decision_observation().unwrap();
        assert_eq!(
            revealed
                .stack_objects
                .last()
                .unwrap()
                .chosen_creature_type
                .as_deref(),
            Some("Human")
        );
    }

    #[test]
    fn reveals_on_payment_and_checks_the_type_only_at_resolution() {
        for (choice, matches) in [("Human", true), ("Goblin", false)] {
            let (mut s, killer, human) = attacking(choice);
            for seat in [0, 1] {
                let view = Observation::for_player(s.game(), PlayerId(seat));
                assert_eq!(
                    visible_permanent(s.game(), &view, killer).chosen,
                    (seat == 0).then(|| ValueChoice::CreatureType(choice.into()))
                );
            }
            let ogre = permanent_named(&s, "Gray Ogre");
            let goblin = permanent_named(&s, "Goblin Token");
            activate(&mut s, killer, 0);
            assert!(!s.choose_target(Target::Permanent(ogre)));
            assert!(!s.choose_target(Target::Permanent(goblin)));
            assert!(s.choose_target(Target::Permanent(human)));
            assert!(s.battlefield_permanents_named(0, KILLER).is_empty());
            for seat in [0, 1] {
                let view = Observation::for_player(s.game(), PlayerId(seat));
                assert_eq!(
                    view.stack_objects
                        .last()
                        .unwrap()
                        .chosen_creature_type
                        .as_deref(),
                    Some(choice)
                );
            }
            resolve_top(&mut s);
            assert_eq!(counters(&s, human), if matches { 3 } else { 0 });
            assert_eq!(keywords(&s, human).has(Keyword::Deathtouch), matches);
            s.advance_to_active_step(1, StepKind::Main);
            assert!(!keywords(&s, human).has(Keyword::Deathtouch));
        }
    }

    #[test]
    fn copy_reads_the_sacrificed_sources_choice() {
        let (mut s, killer, human) = attacking("Human");
        let camera = s.force_permanent_on_battlefield(0, "Peter Parker's Camera");
        set_counters(&mut s, camera, CounterKind::Film, 3);
        activate(&mut s, killer, 0);
        assert!(s.choose_target(Target::Permanent(human)));
        let ability = s.game().state.stack_objects.last().unwrap().id();
        s.set_player_mana_pool(0, "CC");
        activate(&mut s, camera, 0);
        assert!(s.choose_target(Target::StackAbility(ability)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(counters(&s, human), 6);
    }

    #[test]
    fn only_the_chooser_can_reveal_even_after_control_changes() {
        let (mut s, killer, _) = attacking("Merfolk");
        let no_trigger = s.force_permanent_on_battlefield(0, KILLER);
        assert!(!offers_ability(&mut s, no_trigger, 0));
        assert!(offers_ability(&mut s, killer, 0));
        let affected = s.game().affected_permanent(killer).unwrap();
        s.game_mut().apply_continuous(
            None,
            PlayerId(1),
            [affected],
            Modification::Control,
            EffectDuration::EndOfTurn,
        );
        s.pass_priority();
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        assert!(!offers_ability(&mut s, killer, 0));
        let view = Observation::for_player(s.game(), PlayerId(1));
        assert_eq!(visible_permanent(s.game(), &view, killer).chosen, None);
        until_end_of_turn(&mut s, killer, Modification::Control);
        s.pass_priority();
        assert!(offers_ability(&mut s, killer, 0));
    }

    #[test]
    fn can_target_an_opponents_attacking_token() {
        let mut s = five_color_setup(&[KILLER]);
        let killer = enter(&mut s, "Merfolk");
        let merfolk = permanent_named(&s, "Merfolk Token");
        let affected = s.game().affected_permanent(merfolk).unwrap();
        s.game_mut().apply_continuous(
            None,
            PlayerId(1),
            [affected],
            Modification::Control,
            EffectDuration::Indefinite,
        );
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[merfolk]);
        s.pass_priority();
        activate(&mut s, killer, 0);
        assert!(s.choose_target(Target::Permanent(merfolk)));
        resolve_top(&mut s);
        assert_eq!(counters(&s, merfolk), 3);
    }

    #[test]
    fn gaining_the_chosen_type_in_response_counts() {
        let (mut s, killer, human) = attacking("Goblin");
        activate(&mut s, killer, 0);
        assert!(s.choose_target(Target::Permanent(human)));
        until_end_of_turn(&mut s, human, Modification::AllCreatureTypes);
        resolve_top(&mut s);
        assert_eq!(counters(&s, human), 3);
    }

    #[test]
    fn returning_starts_without_a_choice_and_departure_does_not_stop_the_trigger() {
        let (mut s, killer, _) = attacking("Goblin");
        let old = card_of(&s, killer);
        let exiled = move_card(&mut s, old, ZoneType::Exile);
        let returned = move_card(&mut s, exiled, ZoneType::Battlefield);
        let fresh = permanent_of(&s, returned).unwrap();
        assert!(!offers_ability(&mut s, fresh, 0));
        let view = Observation::for_player(s.game(), PlayerId(0));
        assert_eq!(visible_permanent(s.game(), &view, fresh).chosen, None);
        move_card(&mut s, returned, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        if !s.game().state.pending_triggers.is_empty() {
            s.pass_priority();
        }
        settle(&mut s);
        for token in ["Human Token", "Merfolk Token", "Goblin Token"] {
            assert_eq!(s.battlefield_permanents_named(0, token).len(), 2);
        }
    }

    #[test]
    fn copies_never_fold_whether_the_choices_match_or_differ() {
        for name in ["Human", "Goblin"] {
            let mut s = five_color_setup(&[KILLER]);
            let a = enter(&mut s, "Human");
            let b = enter(&mut s, name);
            assert!(!s.game().interchangeable(card_of(&s, a), card_of(&s, b)));
        }
    }
}
