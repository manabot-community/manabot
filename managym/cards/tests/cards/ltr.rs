//! Tests for cards filed in `src/ltr.rs`, in card order.

use crate::support::{
    game::five_color_setup,
    inspect::zone_of,
    play::{cast, cast_only, settle, spend_colorless},
};
use managym::state::{game_object::Target, zone::ZoneType};

/// Reprieve removes the spell from the stack, so it never resolves, and draws.
#[test]
fn reprieve_returns_the_spell_to_its_owners_hand_and_draws() {
    let mut s = five_color_setup(&["Craw Wurm", "Reprieve"]);
    let wurm = cast(&mut s, "Craw Wurm");
    spend_colorless(&mut s);
    s.force_card_in_hand(1, "Reprieve");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    let hand = s.zone_size(1, ZoneType::Hand);
    cast_only(&mut s);
    assert!(s.choose_target(Target::StackSpell(wurm)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, wurm), Some(ZoneType::Hand));
    assert!(s.battlefield_permanents_named(0, "Craw Wurm").is_empty());
    assert_eq!(s.zone_size(1, ZoneType::Hand), hand);
}

/// Lotho triggers on either player's second spell each turn, not the first.
#[test]
fn lotho_pays_off_on_the_second_spell_of_the_turn() {
    use crate::support::play::cast_owned;

    let mut s = five_color_setup(&["Lotho, Corrupt Shirriff", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Lotho, Corrupt Shirriff");
    let life = s.life(0);
    cast_owned(&mut s, "Gray Ogre");
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
    cast_owned(&mut s, "Gray Ogre");
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    s.assert_life(0, life - 1);
}

/// Stern Scolding counters a creature spell with power or toughness 2 or
/// less: a 0/8 qualifies by power, a 3/3 by neither.
#[test]
fn stern_scolding_checks_power_or_toughness_of_creature_spells() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{can_cast, offered_targets, zone_of},
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_unfunded_setup(&["Stern Scolding", "Hill Giant"]);
    s.set_player_mana_pool(0, "3R");
    cast(&mut s, "Hill Giant");
    s.set_player_mana_pool(0, "U");
    let scolding = force_new_card_in_hand(&mut s, 0, "Stern Scolding");
    assert!(!can_cast(&s, scolding));

    let mut s = five_color_unfunded_setup(&["Stern Scolding", "Wall of Stone"]);
    s.set_player_mana_pool(0, "1RR");
    let wall = cast(&mut s, "Wall of Stone");
    s.set_player_mana_pool(0, "U");
    cast(&mut s, "Stern Scolding");
    assert_eq!(offered_targets(&s), vec![Target::StackSpell(wall)]);
    assert!(s.choose_target(Target::StackSpell(wall)));
    settle(&mut s);
    assert_eq!(zone_of(&s, wall), Some(ZoneType::Graveyard));
}
