//! Tests for cards filed in `data/woc.json`, in card order.

use crate::support::{
    game::{five_color_setup, set_counters, Scenario},
    inspect::counters,
    play::{choose, settle},
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::StepKind,
    state::{
        game_object::{PermanentId, PlayerId, Target},
        permanent::CounterKind,
    },
};

const COURT: &str = "Court of Garenbrig";

/// Player 0 holds the Court, a Gray Ogre and a Hill Giant at their upkeep.
fn at_upkeep(monarch: bool) -> (Scenario, PermanentId, PermanentId) {
    let mut s = five_color_setup(&[COURT, "Gray Ogre", "Hill Giant", "Wind Drake"]);
    s.force_permanent_on_battlefield(0, COURT);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    s.game_mut().state.monarch = monarch.then_some(PlayerId(0));
    s.advance_to_active_step(0, StepKind::Upkeep);
    (s, ogre, giant)
}

fn target(s: &mut Scenario, id: PermanentId) {
    choose(
        s,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == id),
    );
}

fn finish_targets(s: &mut Scenario) {
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        choose(s, |a| matches!(a, Action::Decline { .. }));
    }
    settle(s);
}

/// XMage `CourtOfGarenbrigTest`: the monarch doubles existing counters even
/// when the trigger has no targets.
#[test]
fn court_of_garenbrig_doubles_counters_with_no_targets_while_monarch() {
    let mut s = five_color_setup(&[COURT, "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, COURT);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 3);
    s.game_mut().state.monarch = Some(PlayerId(0));
    s.advance_to_active_step(0, StepKind::Upkeep);
    finish_targets(&mut s);
    assert_eq!(counters(&s, ogre), 6);
}

#[test]
fn court_of_garenbrig_one_target_gets_two_then_doubles() {
    let (mut s, ogre, giant) = at_upkeep(true);
    set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 1);
    target(&mut s, ogre);
    finish_targets(&mut s);
    assert_eq!(counters(&s, ogre), 4);
    assert_eq!(counters(&s, giant), 2);
}

#[test]
fn court_of_garenbrig_two_targets_get_one_each_then_double() {
    let (mut s, ogre, giant) = at_upkeep(true);
    target(&mut s, ogre);
    target(&mut s, giant);
    finish_targets(&mut s);
    assert_eq!((counters(&s, ogre), counters(&s, giant)), (2, 2));
}

#[test]
fn court_of_garenbrig_without_the_crown_only_distributes() {
    let (mut s, ogre, giant) = at_upkeep(false);
    set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 1);
    target(&mut s, ogre);
    finish_targets(&mut s);
    assert_eq!((counters(&s, ogre), counters(&s, giant)), (2, 1));
}

/// "Target creatures" is not limited to your own: an opponent's creature
/// takes counters, and only creatures you control double.
#[test]
fn court_of_garenbrig_may_target_an_opponents_creature() {
    let mut s = five_color_setup(&[COURT, "Gray Ogre", "Wind Drake"]);
    s.force_permanent_on_battlefield(0, COURT);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Wind Drake");
    s.game_mut().state.monarch = Some(PlayerId(0));
    s.advance_to_active_step(0, StepKind::Upkeep);
    target(&mut s, theirs);
    finish_targets(&mut s);
    assert_eq!(counters(&s, theirs), 2);
    assert_eq!(counters(&s, ogre), 0);
}

/// Oracle ruling (2023-09-01): the game starts with no monarch, and a new
/// monarch replaces the old one (CR 724.1, 724.2).
#[test]
fn the_game_starts_without_a_monarch_and_the_crown_moves() {
    let mut s = five_color_setup(&[COURT]);
    assert_eq!(s.game().state.monarch, None);
    s.game_mut().state.monarch = Some(PlayerId(1));
    crate::support::play::enter_and_settle(&mut s, COURT);
    assert_eq!(s.game().state.monarch, Some(PlayerId(0)));
}

/// Oracle ruling (2023-09-01): a target that is illegal on resolution loses
/// its share; the others keep theirs.
#[test]
fn court_of_garenbrig_illegal_target_loses_its_share() {
    use crate::support::{game::move_card, inspect::card_of};
    use managym::state::zone::ZoneType;
    let (mut s, ogre, giant) = at_upkeep(false);
    target(&mut s, ogre);
    target(&mut s, giant);
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    }
    let giant_card = card_of(&s, giant);
    move_card(&mut s, giant_card, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(counters(&s, ogre), 1);
}
