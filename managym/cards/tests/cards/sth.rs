//! Tests for cards filed in `src/sth.rs`, in card order.

use crate::support::{
    game::five_color_setup,
    inspect::{card_of, permanent, permanent_named, tapped, zone_of},
    play::{activate, cast, enter_and_settle, select_card, settle, spend_colorless},
};
use managym::{
    flow::turn::StepKind,
    state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    },
};

#[test]
fn fling_deals_the_sacrificed_creatures_last_known_power() {
    let mut s = five_color_setup(&["Fling", "Giant Growth", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let fodder = card_of(&s, giant);
    cast(&mut s, "Giant Growth");
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);

    cast(&mut s, "Fling");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    select_card(&mut s, fodder);
    spend_colorless(&mut s);
    assert_eq!(zone_of(&s, fodder), Some(ZoneType::Graveyard));
    assert!(s.game().state.permanents[ogre].is_some());
    s.assert_life(1, 20);
    settle(&mut s);
    s.assert_life(1, 14);
}

#[test]
fn intruder_alarm_stops_untapping_until_a_creature_enters() {
    let mut s = five_color_setup(&["Intruder Alarm", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Intruder Alarm");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let island = s.force_permanent_on_battlefield(1, "Island");
    for id in [ogre, island] {
        s.game_mut().state.permanents[id].as_mut().unwrap().tapped = true;
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    s.advance_to_active_step(1, StepKind::Main);
    assert!(tapped(&s, ogre), "creatures don't untap");
    assert!(!tapped(&s, island), "lands still untap");
    s.advance_to_active_step(0, StepKind::Main);
    enter_and_settle(&mut s, "Gray Ogre");
    settle(&mut s);
    assert!(!tapped(&s, ogre));
}

#[test]
fn intruder_alarm_triggers_for_each_creature_in_the_same_entry_batch() {
    use crate::support::{
        inspect::card_of,
        play::{cast, resolve_top, spend_colorless},
    };

    let mut s = five_color_setup(&["Intruder Alarm", "Dragon Fodder"]);
    let alarm = s.force_permanent_on_battlefield(0, "Intruder Alarm");
    cast(&mut s, "Dragon Fodder");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    while s.action_space().kind == managym::agent::action::ActionSpaceKind::OrderTriggers {
        s.step_action(0);
    }
    let stack = &s.game().state.stack_objects;
    assert_eq!(stack.len(), 2);
    assert!(stack
        .iter()
        .all(|trigger| trigger.source_object() == Some(card_of(&s, alarm))));
}

#[test]
fn cr_608_2k_wall_of_tears_returns_a_blocked_noncreature() {
    use crate::support::{
        game::{clear_summoning_sickness, until_end_of_turn},
        inspect::{card_of, zone_of},
        play::resolve_top,
    };
    use managym::state::{card::CardType, effect::Modification, zone::ZoneType};

    let mut s = five_color_setup(&["Wall of Tears", "Bear Cub"]);
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    let card = card_of(&s, cub);
    s.force_permanent_on_battlefield(1, "Wall of Tears");
    clear_summoning_sickness(&mut s, cub);
    s.advance_to_step(StepKind::DeclareAttackers);
    s.declare_attack();
    s.advance_to_step(StepKind::DeclareBlockers);
    s.declare_block();
    assert_eq!(s.game().state.stack_objects.len(), 1);
    until_end_of_turn(
        &mut s,
        cub,
        Modification::SetTypes {
            types: vec![CardType::Artifact],
            subtypes: vec![],
        },
    );
    assert!(!s.game().characteristics(cub).is_creature());
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
    s.advance_to_step(StepKind::EndOfCombat);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
}

#[test]
fn cr_707_10_fling_copy_uses_the_original_sacrifice() {
    use crate::support::{
        game::{five_color_setup, until_end_of_turn},
        inspect::{card_of, top_spell, zone_of},
        play::{cast, choose, resolve_top, select_card, settle, spend_colorless, target_opponent},
    };
    use managym::{
        agent::action::Action,
        state::{effect::Modification, game_object::Target, zone::ZoneType},
    };

    for copier in ["Teach by Example", "Fork"] {
        let mut s = five_color_setup(&["Fling", copier, "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let sacrifice = card_of(&s, ogre);
        until_end_of_turn(&mut s, ogre, Modification::pump(3, 0));
        if copier == "Teach by Example" {
            s.set_player_mana_pool(0, "UU");
            cast(&mut s, copier);
            settle(&mut s);
        }
        s.set_player_mana_pool(0, "1R");
        cast(&mut s, "Fling");
        target_opponent(&mut s);
        if zone_of(&s, sacrifice) != Some(ZoneType::Graveyard) {
            select_card(&mut s, sacrifice);
        }
        spend_colorless(&mut s);
        assert_eq!(zone_of(&s, sacrifice), Some(ZoneType::Graveyard));
        if copier == "Fork" {
            let fling = top_spell(&s).object;
            s.set_player_mana_pool(0, "RR");
            cast(&mut s, copier);
            assert!(s.choose_target(Target::StackSpell(fling)));
        }
        resolve_top(&mut s);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        assert_eq!(s.game().state.stack_objects.len(), 2);
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
        resolve_top(&mut s);
        s.assert_life(1, 15);
        resolve_top(&mut s);
        s.assert_life(1, 10);
    }
}

/// Mulch puts the revealed lands into the hand and the rest into the
/// graveyard.
#[test]
fn mulch_keeps_the_lands_of_the_top_four() {
    use crate::support::{
        game::pin_top,
        inspect::{now, zone_of},
        play::{cast, spend_colorless},
    };
    use managym::state::zone::ZoneType::{Graveyard, Hand};
    for top in [
        ["Forest", "Gray Ogre", "Island", "Hill Giant"],
        ["Gray Ogre", "Hill Giant", "Gray Ogre", "Hill Giant"],
    ] {
        let mut s = five_color_setup(&["Mulch", "Gray Ogre", "Hill Giant"]);
        let cards = pin_top(&mut s, &top);
        cast(&mut s, "Mulch");
        spend_colorless(&mut s);
        settle(&mut s);
        for (name, card) in top.iter().zip(cards) {
            let expected = if ["Forest", "Island"].contains(name) {
                Hand
            } else {
                Graveyard
            };
            assert_eq!(zone_of(&s, now(&s, card)), Some(expected), "{name}");
        }
    }
}

/// Youthful Knight is a 2/1 first striker.
#[test]
fn youthful_knight_attacks_with_first_strike() {
    crate::printed_creature_combat(
        "Youthful Knight",
        2,
        1,
        &[managym::state::card::Keyword::FirstStrike],
    );
}

#[test]
fn shock_deals_two_damage_to_any_target() {
    let mut s = five_color_setup(&["Shock"]);
    cast(&mut s, "Shock");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    settle(&mut s);
    s.assert_life(1, 18);
}

/// 2004-10-04 ruling: playing a land triggers Burgeoning; putting one onto the
/// battlefield does not.
#[test]
fn burgeoning_answers_a_land_play_but_not_a_put_land() {
    use crate::support::{
        game::{clear_hand, five_color_setup, force_new_card_in_hand, move_from_library},
        play::{pass_until, play_land_as, select_card, settle},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind, state::zone::ZoneType};

    let mut s = five_color_setup(&["Burgeoning"]);
    clear_hand(&mut s, 0);
    s.force_permanent_on_battlefield(0, "Burgeoning");
    let forest = force_new_card_in_hand(&mut s, 0, "Forest");
    s.advance_to_active_step(1, StepKind::Main);
    move_from_library(&mut s, 1, "Island", ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(s.game().state.pending_triggers.is_empty());
    assert!(s.game().state.stack_objects.is_empty());

    play_land_as(&mut s, 1, "Island");
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, forest);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Forest").len(), 1);
}

/// Horn of Greed: whichever player plays a land draws a card; a land put onto
/// the battlefield by an effect does not count as playing it.
#[test]
fn horn_of_greed_draws_for_the_player_who_plays_a_land() {
    use crate::support::play::play_land;

    let mut s = five_color_setup(&["Horn of Greed", "Forest"]);
    s.force_permanent_on_battlefield(0, "Horn of Greed");
    let hand = s.zone_size(0, ZoneType::Hand);
    play_land(&mut s, "Forest");
    settle(&mut s);
    // The land left the hand and a card was drawn.
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);

    let hand = s.zone_size(0, ZoneType::Hand);
    enter_and_settle(&mut s, "Forest");
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
}

/// Mana Leak: counter unless its controller pays {3} (CR 118.12a).
mod mana_leak {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, move_to_hand, Scenario},
        inspect::top_spell,
        play::{cast_card, pay_rest, settle, spend_colorless},
    };
    use managym::{
        agent::action::{ActionSpaceKind, ActionType},
        state::game_object::Target,
    };

    /// Player 0's Gray Ogre is on the stack, answered by Mana Leak; player 0
    /// keeps `spare` mana and faces the payment decision.
    fn leak(spare: &str) -> Scenario {
        let mut s = five_color_unfunded_setup(&["Gray Ogre", "Mana Leak"]);
        s.set_player_mana_pool(0, "2R");
        s.set_player_mana_pool(1, "1U");
        let ogre = move_to_hand(&mut s, "Gray Ogre");
        let answer = force_new_card_in_hand(&mut s, 1, "Mana Leak");
        cast_card(&mut s, ogre);
        pay_rest(&mut s);
        let target = top_spell(&s).object;
        s.pass_priority();
        cast_card(&mut s, answer);
        assert!(s.choose_target(Target::StackSpell(target)));
        pay_rest(&mut s);
        s.set_player_mana_pool(0, spare);
        s.pass_priority();
        s.pass_priority();
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        s
    }

    #[test]
    fn declining_the_payment_counters_the_spell() {
        let mut s = leak("3");
        assert!(s.take_action_by_type(ActionType::DeclineChoice));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    }

    #[test]
    fn paying_three_lets_the_spell_resolve() {
        let mut s = leak("3");
        assert!(s.take_action_by_type(ActionType::PayCost));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    #[test]
    fn two_mana_is_not_enough() {
        let s = leak("2");
        assert_eq!(s.action_space().actions.len(), 1);
        assert_eq!(
            s.action_space().actions[0].action_type(),
            ActionType::DeclineChoice
        );
    }
}

/// CR 614.1a, 614.6: Mox Diamond enters only by discarding a land card; an
/// uncommitted entry puts it into the graveyard, never onto the battlefield
/// (ruling 2008-05-01).
fn cast_mox_diamond(
    s: &mut crate::support::game::Scenario,
) -> managym::state::game_object::ObjectId {
    let mox = cast(s, "Mox Diamond");
    crate::support::play::resolve_top(s);
    mox
}

#[test]
fn mox_diamond_discards_a_land_to_enter_or_goes_to_the_graveyard() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{now, permanent_of},
        play::choose,
    };
    use managym::agent::action::Action;

    // Discarding a land: the Diamond enters, the land is discarded.
    let mut s = five_color_setup(&["Mox Diamond", "Mountain"]);
    let land = force_new_card_in_hand(&mut s, 0, "Mountain");
    let mox = cast_mox_diamond(&mut s);
    choose(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == land),
    );
    settle(&mut s);
    assert!(permanent_of(&s, mox).is_some());
    assert_eq!(zone_of(&s, now(&s, land)), Some(ZoneType::Graveyard));

    // Declining with a land in hand: the Diamond goes to the graveyard and
    // the land stays in hand.
    let mut s = five_color_setup(&["Mox Diamond", "Mountain"]);
    let land = force_new_card_in_hand(&mut s, 0, "Mountain");
    let mox = cast_mox_diamond(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert!(permanent_of(&s, mox).is_none());
    assert_eq!(zone_of(&s, now(&s, mox)), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, now(&s, land)), Some(ZoneType::Hand));

    // No land in hand: no choice, straight to the graveyard.
    let mut s = five_color_setup(&["Mox Diamond"]);
    crate::support::game::clear_hand(&mut s, 0);
    let mox = cast_mox_diamond(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, mox)), Some(ZoneType::Graveyard));
}

/// Once on the battlefield, Mox Diamond taps for one mana of any color.
#[test]
fn mox_diamond_taps_for_any_one_color() {
    use crate::support::{game::force_new_card_in_hand, inspect::permanent_of, play::choose};
    use managym::agent::action::Action;

    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Mox Diamond",
        "Mountain",
        "Feldon's Cane",
    ]);
    let land = force_new_card_in_hand(&mut s, 0, "Mountain");
    let mox = cast_mox_diamond(&mut s);
    choose(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == land),
    );
    settle(&mut s);
    let permanent = permanent_of(&s, mox).expect("entered");
    let cane = force_new_card_in_hand(&mut s, 0, "Feldon's Cane");
    crate::support::play::cast_card(&mut s, cane);
    settle(&mut s);
    assert!(
        tapped(&s, permanent),
        "the Diamond paid for the {{1}} spell"
    );
}

/// CR 614.6, 616.1: a declined Mox Diamond is put into the graveyard and
/// Rest in Peace exiles it instead; no artifact entered, so nothing triggers.
#[test]
fn mox_diamond_declined_under_rest_in_peace_is_exiled() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{now, permanent_of},
        play::choose,
    };
    use managym::agent::action::Action;

    let mut s = five_color_setup(&["Mox Diamond", "Mountain", "Rest in Peace"]);
    s.force_permanent_on_battlefield(0, "Rest in Peace");
    let land = force_new_card_in_hand(&mut s, 0, "Mountain");
    let mox = cast_mox_diamond(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert!(permanent_of(&s, mox).is_none());
    assert_eq!(zone_of(&s, now(&s, mox)), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, now(&s, land)), Some(ZoneType::Hand));
}

/// CR 614.12, 707.9: a Phyrexian Metamorph copying Mox Diamond enters as the
/// Diamond, so the copy's own replacement asks for a land discard and
/// otherwise goes to the graveyard.
#[test]
fn metamorph_copying_mox_diamond_discards_a_land_or_goes_to_the_graveyard() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{now, permanent_of},
        play::{choose, pay_rest, resolve_top},
    };
    use managym::agent::action::Action;

    for accept in [true, false] {
        let mut s = five_color_setup(&["Mox Diamond", "Phyrexian Metamorph", "Mountain"]);
        let diamond = s.force_permanent_on_battlefield(0, "Mox Diamond");
        let land = force_new_card_in_hand(&mut s, 0, "Mountain");
        let copy = cast(&mut s, "Phyrexian Metamorph");
        spend_colorless(&mut s);
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(diamond)));
        if accept {
            choose(
                &mut s,
                |a| matches!(a, Action::SelectCard { object, .. } if *object == land),
            );
        } else {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        settle(&mut s);
        assert_eq!(permanent_of(&s, copy).is_some(), accept);
        let gone = if accept { land } else { copy };
        assert_eq!(zone_of(&s, now(&s, gone)), Some(ZoneType::Graveyard));
    }
}

/// CR 614.6: an artifact-enters watcher triggers when Mox Diamond enters, not
/// when it is declined; the Diamond taps for each of the five colors.
#[test]
fn mox_diamond_entry_trigger_and_five_colors() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::permanent_of,
        play::{activate, choose, choose_mode},
    };
    use managym::{agent::action::Action, state::mana::Mana};

    for accept in [true, false] {
        let mut s = five_color_setup(&["Mox Diamond", "Mountain", "Oreplate Pangolin"]);
        s.force_permanent_on_battlefield(0, "Oreplate Pangolin");
        let land = force_new_card_in_hand(&mut s, 0, "Mountain");
        let mox = cast_mox_diamond(&mut s);
        if accept {
            choose(
                &mut s,
                |a| matches!(a, Action::SelectCard { object, .. } if *object == land),
            );
        } else {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        assert_eq!(permanent_of(&s, mox).is_some(), accept);
        assert_eq!(!s.game().state.stack_objects.is_empty(), accept);
    }

    for (mode, color) in "WUBRG".chars().enumerate() {
        let mut s = crate::support::game::five_color_unfunded_setup(&["Mox Diamond"]);
        s.allow_priority_floats();
        let diamond = s.force_permanent_on_battlefield(0, "Mox Diamond");
        s.set_player_mana_pool(0, "");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, diamond, 0);
        choose_mode(&mut s, mode);
        assert_eq!(
            s.game().state.players[0].mana_pool,
            Mana::parse(&color.to_string())
        );
    }
}

#[test]
fn bandage_prevents_one_damage_to_a_player_once_and_draws_at_resolution() {
    use crate::support::inspect::hand;

    let mut s = five_color_setup(&["Bandage", "Lightning Bolt", "Lightning Bolt"]);
    let hand_before = hand(&s, 0).len();
    cast(&mut s, "Bandage");
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    // The draw is part of resolution, not a reaction to prevented damage.
    assert_eq!(hand(&s, 0).len(), hand_before + 1);

    for expected_life in [18, 15] {
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(&mut s);
        s.assert_life(0, expected_life);
    }
}

#[test]
fn bandage_shields_a_creature_but_only_for_one_point() {
    use crate::support::inspect::permanent;

    let mut s = five_color_setup(&["Bandage", "Lightning Bolt", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast(&mut s, "Bandage");
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(permanent(&s, giant).damage, 2);
    s.assert_life(1, 20);
}

#[test]
fn bandage_is_one_record_and_a_spent_shield_leaves_none() {
    let mut s = five_color_setup(&["Bandage", "Lightning Bolt"]);
    cast(&mut s, "Bandage");
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    assert!(s.game().state.effects.has_replacement());
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    s.assert_life(0, 18);
    // Spending the whole shield ends its record (CR 615.7).
    assert!(!s.game().state.effects.has_replacement());
}

#[test]
fn a_shielded_creature_does_not_shield_its_controller() {
    let mut s = five_color_setup(&["Bandage", "Lightning Bolt", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    cast(&mut s, "Bandage");
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    s.assert_life(0, 17);
    assert!(s.game().state.effects.has_replacement());
}

#[test]
fn bandage_expires_at_end_of_turn() {
    let mut s = five_color_setup(&["Bandage", "Lightning Bolt"]);
    cast(&mut s, "Bandage");
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Main);
    assert!(!s.game().state.effects.has_replacement());
}

/// Preventing damage can't happen while damage can't be prevented (CR
/// 615.12): the shield is not spent and the damage is dealt.
#[test]
fn bandage_does_not_prevent_unpreventable_damage() {
    use managym::state::{
        ability::DamageKind,
        effect::{Affected, EffectDuration, Modification},
    };

    let mut s = five_color_setup(&["Bandage", "Lightning Bolt"]);
    s.game_mut().apply_continuous(
        None,
        PlayerId(1),
        [Affected::Player(PlayerId(0))],
        Modification::DamageCantBePrevented(DamageKind::Any),
        EffectDuration::EndOfTurn,
    );
    cast(&mut s, "Bandage");
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    s.assert_life(0, 17);
    assert!(s.game().state.effects.has_replacement());
}

/// A damage doubler and a Bandage shield both replace the same event
/// (CR 616.1); whichever order is applied, the shield is spent on it.
#[test]
fn bandage_and_a_damage_multiplier_both_apply_to_one_event() {
    let mut s = five_color_setup(&["Bandage", "Fiery Emancipation", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Fiery Emancipation");
    cast(&mut s, "Bandage");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    let life = s.life(1);
    assert!(life == 20 - 8 || life == 20 - 6, "life {life}");
    assert!(!s.game().state.effects.has_replacement());
}

/// Hermit Druid reveals to the first *basic* land: a nonbasic land with
/// basic land types is milled with the rest, and with no basic in the
/// library the whole library is revealed and milled.
#[test]
fn hermit_druid_reveals_to_the_first_basic_land() {
    use crate::support::{
        game::{clear_summoning_sickness, move_card, pin_top},
        inspect::{hand, library, now, zone_of},
        play::{activate, resolve_top},
    };
    use managym::state::zone::ZoneType::{Exile, Graveyard, Hand, Library};

    let mut s = five_color_setup(&["Hermit Druid", "Steam Vents", "Gray Ogre"]);
    let druid = s.force_permanent_on_battlefield(0, "Hermit Druid");
    clear_summoning_sickness(&mut s, druid);
    let cards = pin_top(&mut s, &["Gray Ogre", "Steam Vents", "Island", "Gray Ogre"]);
    let mut empty = s.clone();
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, druid, 0);
    resolve_top(&mut s);
    settle(&mut s);
    let zones: Vec<_> = cards.iter().map(|c| zone_of(&s, now(&s, *c))).collect();
    assert_eq!(
        zones,
        [Some(Graveyard), Some(Graveyard), Some(Hand), Some(Library)]
    );

    for land in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
        let named: Vec<_> = library(&empty, 0)
            .into_iter()
            .filter(|c| empty.game().state[*c].name == land)
            .collect();
        for card in named {
            move_card(&mut empty, card, Exile);
        }
    }
    empty.game_mut().scenario_refresh_priority().unwrap();
    let before = empty.zone_size(0, Library);
    let graveyard = empty.zone_size(0, Graveyard);
    activate(&mut empty, druid, 0);
    resolve_top(&mut empty);
    settle(&mut empty);
    assert_eq!(empty.zone_size(0, Library), 0);
    assert_eq!(empty.zone_size(0, Graveyard), graveyard + before);
    assert!(hand(&empty, 0).is_empty());
}

mod nomads_en_kor {
    use super::*;
    use crate::support::game::Scenario;
    use crate::support::play::{choose, pass_until};
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::game_object::PermanentId;

    fn nomads_and_wall(extra: &[&str]) -> (Scenario, PermanentId, PermanentId) {
        let mut cards = vec!["Nomads en-Kor", "Wall of Tears"];
        cards.extend_from_slice(extra);
        let mut s = five_color_setup(&cards);
        enter_and_settle(&mut s, "Nomads en-Kor");
        enter_and_settle(&mut s, "Wall of Tears");
        let nomads = permanent_named(&s, "Nomads en-Kor");
        let wall = permanent_named(&s, "Wall of Tears");
        (s, nomads, wall)
    }

    fn redirect(s: &mut Scenario, nomads: PermanentId, to: PermanentId) {
        activate(s, nomads, 0);
        assert!(s.choose_target(Target::Permanent(to)));
        settle(s);
    }

    /// Nomads en-Kor and Wall of Tears (0/4) in play; the shield is armed
    /// at `to` and Shock then hits Nomads.
    fn shocked(
        arm: impl Fn(PermanentId, PermanentId) -> Vec<PermanentId>,
    ) -> (Scenario, PermanentId, PermanentId) {
        let (mut s, nomads, wall) = nomads_and_wall(&["Shock", "Shock"]);
        for to in arm(nomads, wall) {
            redirect(&mut s, nomads, to);
        }
        cast(&mut s, "Shock");
        assert!(s.choose_target(Target::Permanent(nomads)));
        spend_colorless(&mut s);
        settle(&mut s);
        (s, nomads, wall)
    }

    #[test]
    fn redirects_one_damage_and_keeps_the_rest() {
        let (s, _, wall) = shocked(|_, wall| vec![wall]);
        assert_eq!(permanent(&s, wall).damage, 1);
        assert_eq!(s.battlefield_permanents_named(0, "Nomads en-Kor").len(), 0);
    }

    #[test]
    fn two_shields_redirect_both_points() {
        let (s, _, wall) = shocked(|_, wall| vec![wall, wall]);
        assert_eq!(permanent(&s, wall).damage, 2);
        assert_eq!(s.battlefield_permanents_named(0, "Nomads en-Kor").len(), 1);
    }

    /// 2004-10-04 ruling: redirecting to itself consumes the shield without looping.
    #[test]
    fn redirecting_to_itself_does_not_loop() {
        let (s, ..) = shocked(|nomads, _| vec![nomads]);
        assert_eq!(s.battlefield_permanents_named(0, "Nomads en-Kor").len(), 0);
    }

    /// CR 120.1a, 614.9: a destination that stopped being a creature,
    /// planeswalker or battle is not damageable; the damage stays on Nomads.
    #[test]
    fn a_destination_that_is_no_longer_a_creature_receives_nothing() {
        let (mut s, nomads, wall) = nomads_and_wall(&["Imprisoned in the Moon", "Shock"]);
        redirect(&mut s, nomads, wall);
        cast(&mut s, "Imprisoned in the Moon");
        assert!(s.choose_target(Target::Permanent(wall)));
        settle(&mut s);
        cast(&mut s, "Shock");
        assert!(s.choose_target(Target::Permanent(nomads)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(permanent(&s, wall).damage, 0);
        assert_eq!(s.battlefield_permanents_named(0, "Nomads en-Kor").len(), 0);
    }

    /// Combat damage dealt to the shielded creature is redirected too: one
    /// point of the blocker's 3 lands on the Wall, the rest kills Nomads.
    #[test]
    fn redirects_combat_damage_from_a_blocker() {
        let (mut s, nomads, wall) = nomads_and_wall(&["Hill Giant"]);
        crate::support::game::clear_summoning_sickness(&mut s, nomads);
        redirect(&mut s, nomads, wall);
        s.force_permanent_on_battlefield(1, "Hill Giant");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        crate::support::play::attack_with(&mut s, nomads);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        choose(&mut s, |a| {
            matches!(
                a,
                Action::DeclareBlocker {
                    attacker: Some(_),
                    ..
                }
            )
        });
        s.advance_to_step(StepKind::EndOfCombat);
        assert_eq!(permanent(&s, wall).damage, 1);
        assert_eq!(s.battlefield_permanents_named(0, "Nomads en-Kor").len(), 0);
    }

    /// 2004-10-04 ruling: more damage may be redirected to a creature than
    /// its toughness; both shields land on the 1/1 and it dies, Nomads lives.
    #[test]
    fn redirects_more_damage_than_the_destinations_toughness() {
        let mut s = five_color_setup(&["Nomads en-Kor", "Llanowar Elves", "Shock", "Shock"]);
        enter_and_settle(&mut s, "Nomads en-Kor");
        enter_and_settle(&mut s, "Llanowar Elves");
        let nomads = permanent_named(&s, "Nomads en-Kor");
        let elves = permanent_named(&s, "Llanowar Elves");
        for _ in 0..2 {
            activate(&mut s, nomads, 0);
            assert!(s.choose_target(Target::Permanent(elves)));
            settle(&mut s);
        }
        cast(&mut s, "Shock");
        assert!(s.choose_target(Target::Permanent(nomads)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Nomads en-Kor").len(), 1);
        assert_eq!(s.battlefield_permanents_named(0, "Llanowar Elves").len(), 0);
    }

    /// 2004-10-04 ruling: the shield does not stop trample damage from being
    /// assigned to the defending player. Nomads (1/1) blocks a 4/4 trampler,
    /// the lethal 1 is fully redirected to the Wall, and 3 still tramples over.
    #[test]
    fn does_not_stop_trample_damage_to_the_defending_player() {
        let (mut s, nomads, wall) = nomads_and_wall(&["Ulvenwald Oddity"]);
        s.force_permanent_on_battlefield(1, "Ulvenwald Oddity");
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
            choose(&mut s, |a| {
                matches!(
                    a,
                    Action::DeclareAttacker {
                        attack: Some(_),
                        ..
                    }
                )
            });
        }
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
            let blocks = s.action_space().actions.iter().any(|a| {
                matches!(a, Action::DeclareBlocker { blocker, attacker: Some(_), .. } if *blocker == nomads)
            });
            choose(&mut s, |a| match a {
                Action::DeclareBlocker {
                    blocker, attacker, ..
                } => attacker.is_some() == (blocks && *blocker == nomads),
                _ => false,
            });
        }
        if s.action_space().player == Some(PlayerId(1)) {
            s.step_action(0);
        }
        redirect(&mut s, nomads, wall);
        s.advance_to_active_step(1, StepKind::EndOfCombat);
        assert_eq!(permanent(&s, wall).damage, 1);
        assert_eq!(s.battlefield_permanents_named(0, "Nomads en-Kor").len(), 1);
        assert_eq!(s.life(0), 17);
    }

    /// 2013-07-01 ruling: redirected combat damage is still combat damage.
    /// Umezawa's Jitte on the blocker triggers only if the 1 damage that
    /// lands on the Wall is combat damage dealt by the equipped creature.
    #[test]
    fn redirected_combat_damage_is_still_combat_damage() {
        use managym::state::game_object::AttachmentTarget;
        use managym::state::permanent::CounterKind;
        let (mut s, nomads, wall) = nomads_and_wall(&["Llanowar Elves", "Umezawa's Jitte"]);
        crate::support::game::clear_summoning_sickness(&mut s, nomads);
        let elves = s.force_permanent_on_battlefield(1, "Llanowar Elves");
        let jitte = s.force_permanent_on_battlefield(1, "Umezawa's Jitte");
        let donor = card_of(&s, elves);
        s.game_mut().state.permanents[jitte]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(donor));
        redirect(&mut s, nomads, wall);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        crate::support::play::attack_with(&mut s, nomads);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        s.declare_block();
        s.advance_to_active_step(0, StepKind::EndOfCombat);
        assert_eq!(permanent(&s, wall).damage, 1);
        assert_eq!(s.battlefield_permanents_named(0, "Nomads en-Kor").len(), 1);
        assert_eq!(
            crate::support::inspect::counters_of(&s, jitte, CounterKind::Charge),
            2
        );
    }

    /// CR 614.5/616.1: Gratuitous Violence doubles the blocker's 3 combat
    /// damage and the shield moves 1. Doubler first: 5 stays + 1 moved (the
    /// doubler is not applied again to the moved portion). Shield first: the
    /// doubler applies to both portions, 4 + 2.
    #[test]
    fn a_damage_doubler_applies_once_to_each_portion_in_either_order() {
        use crate::support::play::fork_stepping;
        let (mut s, nomads, wall) = nomads_and_wall(&["Hill Giant", "Gratuitous Violence"]);
        crate::support::game::clear_summoning_sickness(&mut s, nomads);
        redirect(&mut s, nomads, wall);
        s.force_permanent_on_battlefield(1, "Hill Giant");
        s.force_permanent_on_battlefield(1, "Gratuitous Violence");
        s.game_mut().scenario_refresh_priority().unwrap();
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        crate::support::play::attack_with(&mut s, nomads);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        choose(&mut s, |a| {
            matches!(
                a,
                Action::DeclareBlocker {
                    attacker: Some(_),
                    ..
                }
            )
        });
        while !matches!(
            s.game()
                .state
                .suspended_decision
                .as_ref()
                .map(|d| &d.decision),
            Some(managym::flow::decision::Decision::OrderReplacement { .. })
        ) {
            s.advance_default_action();
        }
        let mut walls = Vec::new();
        for pick in 0..2 {
            let mut branch = fork_stepping(&s, pick);
            branch.advance_to_step(StepKind::EndOfCombat);
            walls.push(permanent(&branch, wall).damage);
        }
        walls.sort();
        assert_eq!(walls, [1, 2]);
    }

    /// CR 615.12: redirection is not prevention, so Stomp's "damage can't be
    /// prevented" does not stop the shield: 1 of 2 lands on the Wall.
    #[test]
    fn redirects_damage_that_cant_be_prevented() {
        use crate::support::game::move_to_hand;
        use crate::support::play::{cast_profile, pay_rest};
        use managym::state::card::SpellProfile;
        let (mut s, nomads, wall) = nomads_and_wall(&["Bonecrusher Giant"]);
        redirect(&mut s, nomads, wall);
        let stomp = move_to_hand(&mut s, "Bonecrusher Giant");
        cast_profile(&mut s, stomp, SpellProfile::Adventure);
        assert!(s.choose_target(Target::Permanent(nomads)));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(permanent(&s, wall).damage, 1);
        assert_eq!(s.battlefield_permanents_named(0, "Nomads en-Kor").len(), 0);
    }

    /// CR 614.9: a destination that left the battlefield fails closed and
    /// the shield stays unspent.
    #[test]
    fn departed_destination_leaves_the_damage_on_the_source() {
        let (mut s, nomads, wall) = nomads_and_wall(&["Shock"]);
        redirect(&mut s, nomads, wall);
        let wall = permanent(&s, wall).object;
        crate::support::game::move_card(&mut s, wall, ZoneType::Graveyard);
        cast(&mut s, "Shock");
        assert!(s.choose_target(Target::Permanent(nomads)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Nomads en-Kor").len(), 0);
    }
}

/// Dream Halls (CR 118.9): without mana a spell is cast by discarding another
/// card that shares a color with it; other colors and colorless cards don't
/// qualify, and a lone card can't pay for itself.
#[test]
fn dream_halls_discards_a_card_sharing_a_color_with_the_spell() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{find_owned_card, has_action},
        play::{choose, target_opponent},
    };
    use managym::agent::action::Action;
    let casts = |object| move |action: &Action| matches!(action, Action::CastSpell { object: c, .. } if *c == object);
    let mut s = five_color_unfunded_setup(&[
        "Dream Halls",
        "Lightning Bolt",
        "Shock",
        "Giant Growth",
        "Sol Ring",
    ]);
    s.force_permanent_on_battlefield(0, "Dream Halls");
    for card in ["Lightning Bolt", "Giant Growth", "Sol Ring"] {
        s.force_card_in_hand(0, card);
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    let bolt = find_owned_card(&s, 0, "Lightning Bolt");
    let growth = find_owned_card(&s, 0, "Giant Growth");
    let ring = find_owned_card(&s, 0, "Sol Ring");
    // Bolt (red) shares no color with Giant Growth or Sol Ring; colorless Sol
    // Ring has no color to share.
    assert!(!has_action(&s, casts(bolt)));
    assert!(!has_action(&s, casts(growth)));
    assert!(!has_action(&s, casts(ring)));

    s.force_card_in_hand(0, "Shock");
    s.game_mut().scenario_refresh_priority().unwrap();
    let axe = find_owned_card(&s, 0, "Shock");
    assert!(has_action(&s, casts(bolt)));
    assert!(!has_action(&s, casts(growth)));
    choose(&mut s, casts(bolt));
    target_opponent(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, axe), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, growth), Some(ZoneType::Hand));
    s.assert_life(1, 17);
}

/// CR 118.9 + CR 202.2: a split card in hand has both halves' colors, but the
/// half being cast has only its own, so Dream Halls offers Fire (red) for a
/// red discard and withholds Ice (blue).
#[test]
fn dream_halls_reads_the_cast_halfs_colors_for_split_cards() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_profiles, castable},
    };
    use managym::state::card::SpellProfile;
    let mut s = five_color_unfunded_setup(&["Dream Halls", "Fire // Ice", "Shock"]);
    s.force_permanent_on_battlefield(0, "Dream Halls");
    let split = force_new_card_in_hand(&mut s, 0, "Fire // Ice");
    assert!(
        !castable(&mut s, split),
        "a lone card cannot discard itself"
    );
    let shock = force_new_card_in_hand(&mut s, 0, "Shock");
    let profiles = cast_profiles(&mut s, split);
    assert!(profiles.contains(&SpellProfile::SplitLeft), "{profiles:?}");
    assert!(
        !profiles.contains(&SpellProfile::SplitRight),
        "{profiles:?}"
    );
    // The split card carries red in hand, so it can pay for the red Shock.
    assert!(castable(&mut s, shock));
}

/// CR 118.9 + CR 601.2b: the discard for the Adventure half is paid from the
/// remaining hand, and the creature half is offered on the same terms.
#[test]
fn dream_halls_offers_both_faces_of_an_adventure_card() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::cast_profiles,
    };
    use managym::state::card::SpellProfile;
    let mut s = five_color_unfunded_setup(&["Dream Halls", "Lovestruck Beast", "Giant Growth"]);
    s.force_permanent_on_battlefield(0, "Dream Halls");
    let beast = force_new_card_in_hand(&mut s, 0, "Lovestruck Beast");
    force_new_card_in_hand(&mut s, 0, "Giant Growth");
    let profiles = cast_profiles(&mut s, beast);
    assert!(profiles.contains(&SpellProfile::Adventure), "{profiles:?}");
    assert!(profiles.len() >= 2, "{profiles:?}");
}

/// CR 118.9a + CR 601.2h: Dream Halls' discard and the spell's own discard
/// additional cost compete for the hand. Thrill of Possibility needs two
/// cards, one of them red; each slot must be left fillable.
#[test]
fn dream_halls_and_a_plain_discard_cost_compete_for_the_hand() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, castable, select_cost_cards},
    };
    let mut s = five_color_unfunded_setup(&[
        "Dream Halls",
        "Thrill of Possibility",
        "Shock",
        "Giant Growth",
    ]);
    s.force_permanent_on_battlefield(0, "Dream Halls");
    let thrill = force_new_card_in_hand(&mut s, 0, "Thrill of Possibility");
    let shock = force_new_card_in_hand(&mut s, 0, "Shock");
    assert!(
        !castable(&mut s, thrill),
        "one red card cannot fill both discard slots"
    );
    let growth = force_new_card_in_hand(&mut s, 0, "Giant Growth");
    assert!(castable(&mut s, thrill));
    cast_card(&mut s, thrill);
    select_cost_cards(&mut s);
    assert_eq!(zone_of(&s, shock), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, growth), Some(ZoneType::Graveyard));
    settle(&mut s);
}

/// CR 118.9d: Dream Halls replaces only the mana cost, so a cost increase
/// (Thalia) is still owed.
#[test]
fn dream_halls_still_owes_cost_increases() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, castable, castable_with_pool, select_cost_cards},
    };
    let mut s = five_color_unfunded_setup(&[
        "Dream Halls",
        "Thalia, Guardian of Thraben",
        "Lightning Bolt",
        "Shock",
    ]);
    s.force_permanent_on_battlefield(0, "Dream Halls");
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    force_new_card_in_hand(&mut s, 0, "Shock");
    assert!(!castable(&mut s, bolt), "Thalia's {{1}} is still owed");
    assert!(castable_with_pool(&mut s, "1", bolt));
    cast_card(&mut s, bolt);
    select_cost_cards(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Stack));
}

/// CR 107.3b: an {X} spell cast for Dream Halls' alternative cost has X = 0,
/// even when no mana could pay its normal cost.
#[test]
fn dream_halls_fixes_x_at_zero_when_only_the_alternative_is_payable() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::top_spell,
        play::{cast_card, castable_with_pool, select_cost_cards},
    };
    let mut s = five_color_unfunded_setup(&["Dream Halls", "Subterranean Tremors", "Shock"]);
    s.force_permanent_on_battlefield(0, "Dream Halls");
    let tremors = force_new_card_in_hand(&mut s, 0, "Subterranean Tremors");
    force_new_card_in_hand(&mut s, 0, "Shock");
    assert!(castable_with_pool(&mut s, "5", tremors));
    cast_card(&mut s, tremors);
    select_cost_cards(&mut s);
    let spell = top_spell(&s);
    assert_eq!(spell.x, 0);
    assert_eq!(spell.spent.total(), 0);
}

/// CR 601.2b/107.3b: the alternative cost is settled before X. Taking Dream
/// Halls never announces X, and declining it still announces X afterward.
#[test]
fn dream_halls_is_offered_before_x_is_announced() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{has_action, top_spell},
        play::{cast_card, choose, select_cost_cards},
    };
    use managym::agent::action::Action;
    let setup = || {
        let mut s = five_color_setup(&["Dream Halls", "Subterranean Tremors", "Shock"]);
        s.force_permanent_on_battlefield(0, "Dream Halls");
        let tremors = force_new_card_in_hand(&mut s, 0, "Subterranean Tremors");
        force_new_card_in_hand(&mut s, 0, "Shock");
        cast_card(&mut s, tremors);
        s
    };
    let mut taken = setup();
    assert!(has_action(&taken, |a| matches!(a, Action::PayCost { .. })));
    assert!(!has_action(&taken, |a| matches!(
        a,
        Action::ChooseMode { .. }
    )));
    choose(&mut taken, |a| matches!(a, Action::PayCost { .. }));
    select_cost_cards(&mut taken);
    assert_eq!(top_spell(&taken).x, 0);

    let mut declined = setup();
    choose(&mut declined, |a| matches!(a, Action::Decline { .. }));
    assert!(has_action(&declined, |a| matches!(
        a,
        Action::ChooseMode { .. }
    )));
}

/// Two Dream Halls grant the same alternative cost, which is offered once.
#[test]
fn two_dream_halls_offer_one_alternative_cost() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::has_action,
    };
    use managym::agent::action::Action;
    let mut s = five_color_unfunded_setup(&["Dream Halls", "Lightning Bolt", "Shock"]);
    s.force_permanent_on_battlefield(0, "Dream Halls");
    s.force_permanent_on_battlefield(1, "Dream Halls");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    force_new_card_in_hand(&mut s, 0, "Shock");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(has_action(
        &s,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == bolt)
    ));
    let offers = s
        .action_space()
        .actions
        .iter()
        .filter(|a| matches!(a, Action::CastSpell { object, .. } if *object == bolt))
        .count();
    assert_eq!(offers, 1);
}

mod tortured_existence {
    use crate::support::{
        game::{clear_hand, five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{now, zone_of},
        play::{activate, offers_ability, pay_rest, select_card, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    /// Targets are chosen before the discard cost is paid (CR 602.2b), so the
    /// discarded creature card is never a candidate; the graveyard card returns.
    #[test]
    fn discards_a_creature_card_to_return_another_from_the_graveyard() {
        let mut s = five_color_setup(&["Tortured Existence", "Gray Ogre", "Craw Wurm"]);
        let te = s.force_permanent_on_battlefield(0, "Tortured Existence");
        clear_hand(&mut s, 0);
        let discarded = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let wurm = plant_in_graveyard(&mut s, 0, "Craw Wurm");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, te, 0);
        assert!(!s.choose_target(Target::GraveyardCard(discarded)));
        assert!(s.choose_target(Target::GraveyardCard(wurm)));
        pay_rest(&mut s);
        if s.game().pending_choice.is_some() {
            select_card(&mut s, discarded);
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, discarded), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, wurm), Some(ZoneType::Hand));
        let _ = now;
    }

    /// With no creature card in hand the cost cannot be paid.
    #[test]
    fn needs_a_creature_card_to_discard_and_one_to_return() {
        let mut s = five_color_setup(&["Tortured Existence", "Craw Wurm"]);
        let te = s.force_permanent_on_battlefield(0, "Tortured Existence");
        clear_hand(&mut s, 0);
        plant_in_graveyard(&mut s, 0, "Craw Wurm");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!offers_ability(&mut s, te, 0));
        force_new_card_in_hand(&mut s, 0, "Craw Wurm");
        assert!(offers_ability(&mut s, te, 0));
    }
}

#[test]
fn wall_of_blossoms_draws_on_entering_and_cannot_attack() {
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Wall of Blossoms"]);
    let hand = s.zone_size(0, ZoneType::Hand);
    let wall = enter_and_settle(&mut s, "Wall of Blossoms");
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    let wall = crate::support::inspect::permanent_of(&s, wall).unwrap();
    assert!(s
        .game()
        .characteristics(wall)
        .keywords
        .has(Keyword::Defender));
}
