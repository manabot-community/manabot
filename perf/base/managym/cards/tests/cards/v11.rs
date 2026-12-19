//! Tests for cards filed in `data/v11.json`, in card order.

use crate::support::{
    game::{clear_summoning_sickness, five_color_setup, set_counters},
    inspect::counters,
    play::{activate, settle},
};
use managym::state::permanent::CounterKind::PlusOnePlusOne;

#[test]
fn mikaeus_enters_with_the_chosen_number_of_counters() {
    use crate::support::{
        inspect::permanent_of,
        play::{cast, choose_mode},
    };

    let mut s = five_color_setup(&["Mikaeus, the Lunarch"]);
    s.set_player_mana_pool(0, "WWWWW");
    let card = cast(&mut s, "Mikaeus, the Lunarch");
    choose_mode(&mut s, 4);
    settle(&mut s);
    assert_eq!(counters(&s, permanent_of(&s, card).unwrap()), 4);
}

/// Mikaeus, the Lunarch rulings [2011-09-22]: removing the last counter as a
/// cost still puts a counter on each other creature you control, though
/// Mikaeus dies as a state-based action.
#[test]
fn mikaeus_tap_adds_counter_and_removal_boosts_others() {
    let mut s = five_color_setup(&["Mikaeus, the Lunarch", "Gray Ogre"]);
    let mikaeus = s.force_permanent_on_battlefield(0, "Mikaeus, the Lunarch");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, mikaeus);
    set_counters(&mut s, mikaeus, PlusOnePlusOne, 1);

    activate(&mut s, mikaeus, 0);
    settle(&mut s);
    assert_eq!(counters(&s, mikaeus), 2);
    assert_eq!(counters(&s, ogre), 0);
}

#[test]
fn mikaeus_removing_last_counter_still_boosts_others() {
    let mut s = five_color_setup(&["Mikaeus, the Lunarch", "Gray Ogre"]);
    let mikaeus = s.force_permanent_on_battlefield(0, "Mikaeus, the Lunarch");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, mikaeus);
    set_counters(&mut s, mikaeus, PlusOnePlusOne, 1);

    activate(&mut s, mikaeus, 1);
    settle(&mut s);
    assert_eq!(counters(&s, ogre), 1);
    assert!(s
        .battlefield_permanents_named(0, "Mikaeus, the Lunarch")
        .is_empty());
}
