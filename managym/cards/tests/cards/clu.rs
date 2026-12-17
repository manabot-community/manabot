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
