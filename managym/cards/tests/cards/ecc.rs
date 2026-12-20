//! The Reaper, King No More.

use crate::support::{
    game::{five_color_setup, force_new_card_in_hand, Scenario},
    play::{cast_card, choose, enter_until_target, pay_or_decline, settle},
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    state::{
        game_object::{PermanentId, Target},
        permanent::CounterKind,
    },
};

#[test]
fn the_reaper_king_no_more_ignores_creatures_without_a_counter() {
    let mut s = five_color_setup(&["The Reaper, King No More", "Gray Ogre", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "The Reaper, King No More");
    let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
    assert!(!bolt_until_may(&mut s, victim));
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
}

/// The Reaper's enter trigger puts a -1/-1 counter on each of up to two
/// target creatures; declining after the first target counters only that one.
#[test]
fn the_reaper_king_no_more_enters_with_up_to_two_counter_targets() {
    use crate::support::inspect::counters_of;
    for picks in 0..=2 {
        let mut s = five_color_setup(&["The Reaper, King No More", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        enter_until_target(&mut s, "The Reaper, King No More");
        for target in [ogre, giant].into_iter().take(picks) {
            assert!(s.choose_target(Target::Permanent(target)));
        }
        if picks < 2 {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        settle(&mut s);
        for (index, target) in [ogre, giant].into_iter().enumerate() {
            assert_eq!(
                counters_of(&s, target, CounterKind::MinusOneMinusOne),
                i32::from(index < picks)
            );
        }
    }
}

/// Cast Lightning Bolt at `victim` and pass priority until the Reaper's
/// "you may" is asked or the stack is empty; returns whether it was asked.
fn bolt_until_may(s: &mut Scenario, victim: PermanentId) -> bool {
    s.set_player_mana_pool(0, "R");
    let bolt = force_new_card_in_hand(s, 0, "Lightning Bolt");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(s, bolt);
    assert!(s.choose_target(Target::Permanent(victim)));
    for _ in 0..20 {
        if s.action_space().kind == ActionSpaceKind::PayOrNot {
            return true;
        }
        if s.game().state.stack_objects.is_empty() && s.game().state.pending_triggers.is_empty() {
            return false;
        }
        s.pass_priority();
    }
    panic!("stack never settled");
}

/// Two opposing creatures with -1/-1 counters die in one turn.
fn reaper_board() -> (Scenario, PermanentId, PermanentId) {
    let mut s = five_color_setup(&["The Reaper, King No More", "Gray Ogre", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "The Reaper, King No More");
    let first = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(1, "Gray Ogre");
    for id in [first, second] {
        crate::support::game::set_counters(&mut s, id, CounterKind::MinusOneMinusOne, 1);
    }
    (s, first, second)
}

/// "Do this only once each turn": declining the first death leaves the
/// allowance unused, so a second death the same turn is still offered.
#[test]
fn the_reaper_king_no_more_declining_keeps_the_once_each_turn_allowance() {
    let (mut s, first, second) = reaper_board();
    assert!(bolt_until_may(&mut s, first));
    pay_or_decline(&mut s, false);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert!(bolt_until_may(&mut s, second), "second death is offered");
    pay_or_decline(&mut s, true);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}

/// Accepting uses the allowance: a second death that turn is not offered.
#[test]
fn the_reaper_king_no_more_accepting_locks_out_a_second_death_that_turn() {
    let (mut s, first, second) = reaper_board();
    assert!(bolt_until_may(&mut s, first));
    pay_or_decline(&mut s, true);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert!(!bolt_until_may(&mut s, second), "no second offer this turn");
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}
