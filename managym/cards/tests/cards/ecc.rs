//! Edge of Eternities Commander card behavior.

use crate::support::game::{
    clear_summoning_sickness, five_color_setup, force_new_card_in_hand, Scenario,
};
use crate::support::play::cast_card;
use managym::state::game_object::{PermanentId, Target};

/// Lightning Bolt `victim` from player 0 and settle.
fn bolt(s: &mut Scenario, victim: PermanentId) {
    s.set_player_mana_pool(0, "R");
    let bolt = force_new_card_in_hand(s, 0, "Lightning Bolt");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(s, bolt);
    assert!(s.choose_target(Target::Permanent(victim)));
    for _ in 0..20 {
        let idle =
            s.game().state.stack_objects.is_empty() && s.game().state.pending_triggers.is_empty();
        if s.action_space().kind == managym::agent::action::ActionSpaceKind::Priority {
            if idle {
                break;
            }
            s.pass_priority();
        } else {
            s.step_action(0);
        }
    }
}

/// The Reaper, King No More takes an opposing creature that died with a -1/-1
/// counter, once each turn.
#[test]
fn the_reaper_king_no_more_steals_an_opposing_creature_that_dies_with_a_counter() {
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["The Reaper, King No More", "Gray Ogre", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "The Reaper, King No More");
    let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, victim);
    crate::support::game::set_counters(&mut s, victim, CounterKind::MinusOneMinusOne, 1);
    bolt(&mut s, victim);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}

#[test]
fn the_reaper_king_no_more_ignores_creatures_without_a_counter() {
    let mut s = five_color_setup(&["The Reaper, King No More", "Gray Ogre", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "The Reaper, King No More");
    let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
    bolt(&mut s, victim);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
}

/// The Reaper's enter trigger puts a -1/-1 counter on each of up to two
/// target creatures; declining after the first target counters only that one.
#[test]
fn the_reaper_king_no_more_enters_with_up_to_two_counter_targets() {
    use crate::support::inspect::counters_of;
    use crate::support::play::{enter_until_target, settle};
    use managym::agent::action::Action;
    use managym::state::permanent::CounterKind;

    for picks in [2usize, 1] {
        let mut s = five_color_setup(&["The Reaper, King No More", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        enter_until_target(&mut s, "The Reaper, King No More");
        assert!(s.choose_target(Target::Permanent(ogre)));
        if picks == 2 {
            assert!(s.choose_target(Target::Permanent(giant)));
        } else {
            let decline = s
                .action_space()
                .actions
                .iter()
                .position(|a| matches!(a, Action::Decline { .. }))
                .expect("a second target is optional");
            s.step_action(decline);
        }
        settle(&mut s);
        assert_eq!(counters_of(&s, ogre, CounterKind::MinusOneMinusOne), 1);
        assert_eq!(
            counters_of(&s, giant, CounterKind::MinusOneMinusOne),
            i32::from(picks == 2)
        );
    }
}

/// Zero targets is legal: the trigger resolves and nothing gets a counter.
#[test]
fn the_reaper_king_no_more_may_enter_without_choosing_any_target() {
    use crate::support::inspect::counters_of;
    use crate::support::play::{enter_until_target, settle};
    use managym::agent::action::Action;
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["The Reaper, King No More", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    enter_until_target(&mut s, "The Reaper, King No More");
    let decline = s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::Decline { .. }))
        .expect("targets are optional");
    s.step_action(decline);
    settle(&mut s);
    assert_eq!(counters_of(&s, ogre, CounterKind::MinusOneMinusOne), 0);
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
        if s.action_space().kind != managym::agent::action::ActionSpaceKind::Priority {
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
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["The Reaper, King No More", "Gray Ogre", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "The Reaper, King No More");
    let first = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(1, "Gray Ogre");
    for id in [first, second] {
        crate::support::game::set_counters(&mut s, id, CounterKind::MinusOneMinusOne, 1);
    }
    (s, first, second)
}

fn answer_reaper(s: &mut Scenario, take: bool) {
    use managym::agent::action::Action;
    let index = s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::PayCost { .. }) == take)
        .expect("the Reaper's may offers pay and decline");
    s.step_action(index);
}

/// "Do this only once each turn": declining the first death leaves the
/// allowance unused, so a second death the same turn is still offered.
#[test]
fn the_reaper_king_no_more_declining_keeps_the_once_each_turn_allowance() {
    let (mut s, first, second) = reaper_board();
    assert!(bolt_until_may(&mut s, first));
    answer_reaper(&mut s, false);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert!(bolt_until_may(&mut s, second), "second death is offered");
    answer_reaper(&mut s, true);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}

/// Accepting uses the allowance: a second death that turn is not offered.
#[test]
fn the_reaper_king_no_more_accepting_locks_out_a_second_death_that_turn() {
    let (mut s, first, second) = reaper_board();
    assert!(bolt_until_may(&mut s, first));
    answer_reaper(&mut s, true);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert!(!bolt_until_may(&mut s, second), "no second offer this turn");
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}
