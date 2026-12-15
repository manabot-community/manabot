//! Tests for cards filed in `src/exo.rs`, in card order.

use crate::support::{
    game::five_color_setup,
    play::{cast_owned, settle},
};

/// The sacrifice is an additional cost, so the creature is gone before the mana is added.
#[test]
fn culling_the_weak_sacrifices_a_creature_for_four_black_mana() {
    let mut s = five_color_setup(&["Culling the Weak", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "B");
    cast_owned(&mut s, "Culling the Weak");
    crate::support::play::spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert_eq!(s.game().state.players[0].mana_pool.total(), 4);
}

/// CR 305.1: the trigger watches land plays by this player, never itself.
#[test]
fn city_of_traitors_survives_its_own_play() {
    use crate::support::play::play_land;
    let mut s = five_color_setup(&["City of Traitors"]);
    play_land(&mut s, "City of Traitors");
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "City of Traitors").len(),
        1
    );
}

/// 2008-style ruling: playing another land sacrifices it; the land stays played.
#[test]
fn city_of_traitors_is_sacrificed_when_you_play_another_land() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["City of Traitors", "Forest"]);
    enter_and_settle(&mut s, "City of Traitors");
    crate::support::play::play_land(&mut s, "Forest");
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "City of Traitors")
        .is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Forest").len(), 1);
}

/// Ruling: lands put onto the battlefield without being played do not trigger
/// City of Traitors.
#[test]
fn city_of_traitors_ignores_a_land_put_onto_the_battlefield_without_playing_it() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["City of Traitors", "Forest"]);
    enter_and_settle(&mut s, "City of Traitors");
    enter_and_settle(&mut s, "Forest");
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "City of Traitors").len(),
        1
    );
    assert_eq!(s.battlefield_permanents_named(0, "Forest").len(), 1);
}
