//! Tests for cards filed in `data/otc.json`, in card order.

use crate::support::{
    game::{five_color_setup, pin_top},
    inspect::{can_play_land, now},
    play::{cast, settle},
};
use managym::{
    flow::turn::StepKind,
    state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    },
};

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

/// Spells cast before Stella Lee entered count toward "second spell", and the
/// exiled land follows normal timing: main phase, empty stack, land drop.
#[test]
fn stella_lee_counts_earlier_spells_and_keeps_land_timing() {
    let mut s = five_color_setup(&["Stella Lee, Wild Card", "Shock", "Shock"]);
    s.set_player_mana_pool(0, "RR");
    cast(&mut s, "Shock");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.force_permanent_on_battlefield(0, "Stella Lee, Wild Card");
    let top = pin_top(&mut s, &["Forest"])[0];
    cast(&mut s, "Shock");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(!can_play_land(&s, top), "still in the library");
    settle(&mut s);
    let land = now(&s, top);
    assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
    assert!(can_play_land(&s, land));
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    assert!(!can_play_land(&s, land), "only during a main phase");
}
