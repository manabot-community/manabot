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
