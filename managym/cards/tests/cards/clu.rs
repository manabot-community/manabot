//! Tests for cards filed in `src/clu.rs`, in card order.

use crate::support::{
    game::five_color_setup_counts,
    inspect::{keywords, observed},
    play::enter_and_settle,
};
use managym::state::card::Keyword;

/// Carnage Interpreter discards the hand, investigates four times, and is a
/// 5/5 with menace while its controller holds one or fewer cards.
#[test]
fn carnage_interpreter_discards_hand_investigates_four_times_and_grows() {
    let mut s = five_color_setup_counts(&[("Carnage Interpreter", 1), ("Gray Ogre", 8)]);
    for _ in 0..3 {
        crate::support::game::force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    }
    let id = enter_and_settle(&mut s, "Carnage Interpreter");
    let id = crate::support::inspect::permanent_of(&s, id).expect("entered");
    assert_eq!(s.zone_size(0, managym::state::zone::ZoneType::Hand), 0);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 4);
    assert_eq!(observed(&s, id).power, 5);
    assert!(keywords(&s, id).has(Keyword::Menace));
    // Two cards in hand turn the bonus off.
    crate::support::game::force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    crate::support::game::force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    assert_eq!(observed(&s, id).power, 3);
    assert!(!keywords(&s, id).has(Keyword::Menace));
}

/// Ruling: once Carnage Interpreter is blocked, gaining menace by emptying the
/// hand does not undo the block (CR 509.1h): it still deals combat damage to
/// its blocker and none to the player.
#[test]
fn carnage_interpreter_stays_blocked_after_gaining_menace() {
    use crate::support::{
        game::{force_new_card_in_hand, move_card},
        inspect::{card_of, zone_of},
        play::attack_with,
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind, state::zone::ZoneType};

    let mut s = five_color_setup_counts(&[("Carnage Interpreter", 1), ("Gray Ogre", 8)]);
    let carnage = s.force_permanent_on_battlefield(0, "Carnage Interpreter");
    crate::support::game::clear_summoning_sickness(&mut s, carnage);
    let cards: Vec<_> = (0..3)
        .map(|_| force_new_card_in_hand(&mut s, 0, "Gray Ogre"))
        .collect();
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre = card_of(&s, ogre);
    assert!(!keywords(&s, carnage).has(Keyword::Menace));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, carnage);
    s.advance_until(
        |s| s.action_space().kind == ActionSpaceKind::DeclareBlocker,
        "blockers".into(),
    );
    assert_eq!(s.action_space().kind, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    for card in cards {
        move_card(&mut s, card, ZoneType::Graveyard);
    }
    assert!(keywords(&s, carnage).has(Keyword::Menace));
    s.advance_to_step(StepKind::EndOfCombat);
    s.assert_life(1, 20);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
}

fn scarlett_upkeep() -> (
    crate::support::game::Scenario,
    managym::state::game_object::PermanentId,
) {
    use crate::support::play::settle;
    let mut s = five_color_setup_counts(&[("Headliner Scarlett", 1), ("Gray Ogre", 20)]);
    let scarlett = s.force_permanent_on_battlefield(0, "Headliner Scarlett");
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Upkeep);
    settle(&mut s);
    (s, scarlett)
}

/// Headliner Scarlett's upkeep exile is face down; for this turn only, its
/// controller sees it and may play it. After cleanup neither player may look
/// at it or play it, and it stays in exile face down (CR 406.3, 514.2).
#[test]
fn headliner_scarlett_look_and_play_permission_end_with_the_turn() {
    use managym::{
        agent::observation::Observation,
        state::{game_object::PlayerId, zone::ZoneType},
    };

    let (mut s, _) = scarlett_upkeep();
    let exiled = |s: &managym_test_support::game::Scenario, viewer: usize| {
        let view = Observation::for_player(s.game(), PlayerId(viewer));
        view.agent_cards
            .iter()
            .chain(&view.opponent_cards)
            .filter(|c| c.zone == ZoneType::Exile)
            .map(|c| (c.face_down, !c.cast_permissions.is_empty(), c.registry_key))
            .collect::<Vec<_>>()
    };
    let mine = exiled(&s, 0);
    assert_eq!(mine.len(), 1, "one card exiled: {mine:?}");
    assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
    assert!(
        exiled(&s, 1).is_empty(),
        "the opponent sees no identity or permission for a face-down exile"
    );
    assert!(mine[0].0 && mine[0].1, "owner looks at it and may play it");

    s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
    assert_eq!(s.zone_size(0, ZoneType::Exile), 1, "stays in exile");
    for viewer in 0..2 {
        let after = exiled(&s, viewer);
        assert!(
            after.is_empty(),
            "after cleanup nobody sees or plays the exiled card (viewer {viewer}): {after:?}"
        );
    }
}

/// Scarlett's enters trigger stops every creature the targeted player controls
/// from blocking this turn, including one that arrives afterward (CR 611.2c);
/// it does not stop the other player's creatures.
#[test]
fn headliner_scarlett_stops_present_and_later_creatures_of_the_target_player_blocking() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::has_action,
        play::{attack_with, enter_until_target, pass_until, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{game_object::PlayerId, target::Target},
    };

    for (target, opponent_blocks) in [(1, false), (0, true)] {
        let mut s = five_color_setup_counts(&[
            ("Headliner Scarlett", 1),
            ("Gray Ogre", 4),
            ("Savannah Lions", 4),
        ]);
        s.force_permanent_on_battlefield(1, "Savannah Lions");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        enter_until_target(&mut s, "Headliner Scarlett");
        assert!(s.choose_target(Target::Player(PlayerId(target))));
        settle(&mut s);
        s.force_permanent_on_battlefield(1, "Savannah Lions");
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, ogre);
        let may_block = |s: &_| {
            has_action(s, |a| {
                matches!(
                    a,
                    Action::DeclareBlocker {
                        attacker: Some(_),
                        ..
                    }
                )
            })
        };
        if opponent_blocks {
            pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
            assert!(may_block(&s), "untargeted player's creatures may block");
        } else {
            for _ in 0..30 {
                assert!(
                    !may_block(&s),
                    "no creature of the targeted player may block"
                );
                if s.game().state.players[1].life < 20 {
                    break;
                }
                s.pass_priority();
            }
            s.assert_life(1, 18);
        }
    }
}

/// Ruling: if Headliner Scarlett leaves the battlefield, the exiled card may
/// still be looked at and played for the rest of the turn.
#[test]
fn headliner_scarlett_leaving_play_keeps_the_exiled_card_playable_this_turn() {
    use crate::support::game::move_card;
    use managym::{
        agent::observation::Observation,
        state::{game_object::PlayerId, zone::ZoneType},
    };

    let (mut s, scarlett) = scarlett_upkeep();
    let card = crate::support::inspect::card_of(&s, scarlett);
    move_card(&mut s, card, ZoneType::Graveyard);
    let view = Observation::for_player(s.game(), PlayerId(0));
    let exiled: Vec<_> = view
        .agent_cards
        .iter()
        .filter(|c| c.zone == ZoneType::Exile)
        .collect();
    assert_eq!(exiled.len(), 1);
    assert!(exiled[0].face_down && !exiled[0].cast_permissions.is_empty());
}

/// The restriction Scarlett's enters trigger puts on the targeted player
/// ends at cleanup (CR 514.2).
#[test]
fn headliner_scarlett_block_restriction_expires_at_end_of_turn() {
    use crate::support::play::{enter_until_target, settle};
    use managym::{
        agent::observation::Observation,
        state::{game_object::PlayerId, target::Target},
    };

    let mut s = five_color_setup_counts(&[("Headliner Scarlett", 1), ("Gray Ogre", 20)]);
    enter_until_target(&mut s, "Headliner Scarlett");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    let restrictions = |s: &managym_test_support::game::Scenario| {
        Observation::for_player(s.game(), PlayerId(1))
            .agent
            .effects
            .iter()
            .filter(|effect| effect.modification == "CantBlock")
            .map(|effect| effect.duration.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(restrictions(&s), ["EndOfTurn"]);
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
    assert!(restrictions(&s).is_empty(), "expires at cleanup");
}

/// The trigger targets another creature; X is Krasis's power as it resolves.
#[test]
fn unruly_krasis_sets_another_creatures_base_pt_to_its_power() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        play::{attack_with, settle},
    };
    use managym::flow::turn::StepKind;
    let mut s = combat_priority_setup(&["Unruly Krasis", "Gray Ogre"]);
    let krasis = s.force_permanent_on_battlefield(0, "Unruly Krasis");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, krasis);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, krasis);
    settle(&mut s);
    let c = s.game().characteristics(ogre);
    assert_eq!((c.power, c.toughness), (4, 4));
}

/// X is fixed as the ability resolves, and +1/+1 counters still apply on top of the new base.
#[test]
fn unruly_krasis_fixes_x_once_and_keeps_counters_on_the_new_base() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, set_counters},
        play::{attack_with, settle},
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};
    let pt = |s: &crate::support::game::Scenario, id| {
        let c = s.game().characteristics(id);
        (c.power, c.toughness)
    };
    let mut s = combat_priority_setup(&["Unruly Krasis", "Gray Ogre", "Eaten by Piranhas"]);
    let krasis = s.force_permanent_on_battlefield(0, "Unruly Krasis");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    // An earlier base-P/T setter (1/1) is overwritten by the later one (CR 613.7).
    crate::support::play::cast(&mut s, "Eaten by Piranhas");
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(pt(&s, ogre), (1, 1), "Piranhas sets the base to 1/1");
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
    clear_summoning_sickness(&mut s, krasis);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, krasis);
    settle(&mut s);
    assert_eq!(pt(&s, ogre), (5, 5), "base 4/4 plus one counter");
    set_counters(&mut s, krasis, CounterKind::PlusOnePlusOne, 2);
    assert_eq!(pt(&s, krasis), (6, 6));
    assert_eq!(pt(&s, ogre), (5, 5), "X was not re-evaluated");
}

/// Adapt 3 (CR 701.46a): counters only while it has none, again once they are gone.
#[test]
fn unruly_krasis_adapts_only_without_counters() {
    use crate::support::{
        game::five_color_setup,
        inspect::counters_of,
        play::{activate, settle, spend_colorless},
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Unruly Krasis"]);
    let krasis = s.force_permanent_on_battlefield(0, "Unruly Krasis");
    for expected in [3, 3] {
        s.set_player_mana_pool(0, "3GU");
        activate(&mut s, krasis, 0);
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(
            counters_of(&s, krasis, CounterKind::PlusOnePlusOne),
            expected
        );
    }
    crate::support::game::set_counters(&mut s, krasis, CounterKind::PlusOnePlusOne, 0);
    s.set_player_mana_pool(0, "3GU");
    activate(&mut s, krasis, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(counters_of(&s, krasis, CounterKind::PlusOnePlusOne), 3);
}
