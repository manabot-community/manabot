//! Tests for cards filed in `src/tor.rs`, in card order.

use crate::support::{
    game::{clear_summoning_sickness, five_color_unfunded_setup, plant_in_graveyard},
    inspect::{can_activate, zone_of},
    play::{activate, resolve_top, select_cost_cards, settle},
};
use managym::state::{game_object::PlayerId, game_object::Target, zone::ZoneType};

/// Ruling 2004-10-04: the two graveyard cards are exiled as a cost, before
/// the opponent can respond, and need two cards to be there at all.
#[test]
fn grim_lavamancer_exiles_cards_as_cost() {
    let mut s = five_color_unfunded_setup(&["Grim Lavamancer", "Gray Ogre"]);
    let lavamancer = s.force_permanent_on_battlefield(0, "Grim Lavamancer");
    clear_summoning_sickness(&mut s, lavamancer);
    s.set_player_mana_pool(0, "R");
    let first = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !can_activate(&s, lavamancer),
        "one graveyard card is not enough"
    );
    let second = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate(&s, lavamancer));
    activate(&mut s, lavamancer, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    select_cost_cards(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    assert_eq!(zone_of(&s, first), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, second), Some(ZoneType::Exile));
    s.assert_life(1, 20);
    resolve_top(&mut s);
    settle(&mut s);
    s.assert_life(1, 18);
}
