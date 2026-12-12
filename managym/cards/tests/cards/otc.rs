//! Tests for cards filed in `data/otc.json`, in card order.

use crate::support::{
    game::five_color_setup,
    play::{cast, settle},
};
use managym::state::{game_object::{PlayerId, Target}, zone::ZoneType};

/// Stella Lee, Wild Card: casting your second spell each turn exiles the top
/// card of your library.
#[test]
fn stella_lee_exiles_the_top_card_on_the_second_spell() {
    let mut s = five_color_setup(&["Stella Lee, Wild Card", "Shock", "Shock"]);
    s.force_permanent_on_battlefield(0, "Stella Lee, Wild Card");
    s.set_player_mana_pool(0, "RR");
    cast(&mut s, "Shock");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Exile), 0);
    cast(&mut s, "Shock");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
}
