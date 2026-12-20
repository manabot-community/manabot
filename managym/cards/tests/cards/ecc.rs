//! Edge of Eternities Commander card behavior.

use crate::support::game::{
    clear_summoning_sickness, five_color_setup, force_new_card_in_hand, Scenario,
};
use crate::support::play::{cast_card, settle};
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
