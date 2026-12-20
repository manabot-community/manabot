//! Tests for cards filed in `src/arn.rs`, in card order.

use crate::support::game::{
    clear_hand, clear_summoning_sickness, five_color_setup, force_new_card_in_hand,
};

#[test]
fn library_of_alexandria_draws_only_with_exactly_seven_cards_in_hand() {
    let mut s = five_color_setup(&["Library of Alexandria", "Gray Ogre", "Craw Wurm"]);
    let library = s.force_permanent_on_battlefield(0, "Library of Alexandria");
    clear_summoning_sickness(&mut s, library);
    clear_hand(&mut s, 0);
    let drawable = |s: &crate::support::game::Scenario| {
        crate::support::inspect::offer_labels(s)
            .iter()
            .filter(|label| *label == "PriorityActivateAbility")
            .count()
    };
    for name in ["Gray Ogre", "Craw Wurm"] {
        for _ in 0..3 {
            force_new_card_in_hand(&mut s, 0, name);
        }
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    let mana_only = drawable(&s);
    force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(drawable(&s) > mana_only);
}

#[test]
fn library_of_alexandria_ability_can_be_answered_by_a_second_library_at_seven_cards() {
    use crate::support::play::{activate, settle};
    let mut s = five_color_setup(&["Library of Alexandria", "Gray Ogre", "Craw Wurm"]);
    let first = s.force_permanent_on_battlefield(0, "Library of Alexandria");
    clear_summoning_sickness(&mut s, first);
    let second = s.force_permanent_on_battlefield(0, "Library of Alexandria");
    clear_summoning_sickness(&mut s, second);
    assert_ne!(first, second);
    clear_hand(&mut s, 0);
    for name in ["Gray Ogre", "Craw Wurm"] {
        for _ in 0..3 {
            force_new_card_in_hand(&mut s, 0, name);
        }
    }
    force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let hand = s.zone_size(0, managym::state::zone::ZoneType::Hand);
    assert_eq!(hand, 7);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, first, 0);
    activate(&mut s, second, 0);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    settle(&mut s);
    assert_eq!(
        s.zone_size(0, managym::state::zone::ZoneType::Hand),
        hand + 2
    );
}

/// CR 603.2: City of Brass's trigger goes on the stack when it becomes tapped
/// for mana; the player may respond with the floating mana (ruling
/// 2008-10-01), and the damage then resolves.
#[test]
fn city_of_brass_deals_one_damage_through_the_stack_when_tapped() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{activate, choose_mode, settle},
    };
    use managym::state::mana::Mana;

    let mut s = five_color_unfunded_setup(&["City of Brass", "Lightning Bolt"]);
    s.allow_priority_floats();
    let city = s.force_permanent_on_battlefield(0, "City of Brass");
    clear_summoning_sickness(&mut s, city);
    let bolt = crate::support::game::move_to_hand(&mut s, "Lightning Bolt");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, city, 0);
    choose_mode(&mut s, 3);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("R"));
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "trigger on the stack"
    );
    s.assert_life(0, 20);
    // Respond with the mana already produced: the Bolt resolves first.
    crate::support::play::cast_card(&mut s, bolt);
    assert!(s.choose_target(managym::state::game_object::Target::Player(
        managym::state::game_object::PlayerId(1)
    )));
    s.pass_priority();
    s.pass_priority();
    s.assert_life(1, 17);
    s.assert_life(0, 20);
    assert_eq!(s.game().state.stack_objects.len(), 1, "trigger still waits");
    settle(&mut s);
    s.assert_life(0, 19);
}

/// CR 603.2: City of Brass's trigger fires however it becomes tapped (ruling
/// 2004-10-04), here by Rishadan Port's "tap target land" effect.
#[test]
fn city_of_brass_triggers_when_tapped_by_an_effect() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::tapped,
        play::{activate, settle},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_unfunded_setup(&["City of Brass", "Rishadan Port"]);
    let port = s.force_permanent_on_battlefield(0, "Rishadan Port");
    let city = s.force_permanent_on_battlefield(0, "City of Brass");
    s.set_player_mana_pool(0, "1");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, port, 0);
    assert!(s.choose_target(Target::Permanent(city)));
    s.assert_life(0, 20);
    settle(&mut s);
    assert!(tapped(&s, city));
    s.assert_life(0, 19);
}

/// CR 603.3b, 601.2h (ruling 2004-10-04): tapping City of Brass to pay for a
/// spell triggers it mid-cast; the trigger waits until the spell is cast, then
/// goes on the stack above it and resolves first.
#[test]
fn city_of_brass_mid_cast_trigger_resolves_above_the_spell() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        play::{cast_card, settle, target_opponent},
    };
    let mut s = five_color_unfunded_setup(&["City of Brass", "Lightning Bolt"]);
    let city = s.force_permanent_on_battlefield(0, "City of Brass");
    clear_summoning_sickness(&mut s, city);
    s.allow_priority_floats();
    let bolt = move_to_hand(&mut s, "Lightning Bolt");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, bolt);
    target_opponent(&mut s);
    assert!(s.take_action_by_type(managym::agent::action::ActionType::PayCost));
    assert_eq!(s.game().state.stack_objects.len(), 2, "spell and trigger");
    s.assert_life(0, 20);
    s.pass_priority();
    s.pass_priority();
    s.assert_life(0, 19);
    s.assert_life(1, 20);
    assert_eq!(s.game().state.stack_objects.len(), 1, "the spell remains");
    settle(&mut s);
    s.assert_life(1, 17);
}

/// CR 608.2c: Bazaar draws two, then discards three; with an empty hand the
/// drawn cards are discarded and the missing discard does nothing.
#[test]
fn bazaar_of_baghdad_draws_two_then_discards_three() {
    use crate::support::{
        game::{five_color_unfunded_setup, pin_top},
        inspect::hand,
        play::{activate, settle},
    };
    let mut s = five_color_unfunded_setup(&["Bazaar of Baghdad", "Gray Ogre", "Elixir"]);
    let bazaar = s.force_permanent_on_battlefield(0, "Bazaar of Baghdad");
    clear_summoning_sickness(&mut s, bazaar);
    pin_top(&mut s, &["Gray Ogre", "Elixir"]);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, bazaar, 0);
    settle(&mut s);
    assert!(hand(&s, 0).is_empty(), "both drawn cards were discarded");
    s.assert_zone_size(0, managym::state::zone::ZoneType::Graveyard, 2);
}

/// CR 608.2c: with two cards already in hand Bazaar draws two, then the
/// controller chooses three of the four to discard, keeping one.
#[test]
fn bazaar_of_baghdad_with_cards_in_hand_discards_three_of_four() {
    use crate::support::{
        game::{five_color_unfunded_setup, pin_top},
        inspect::hand,
        play::{activate, settle},
    };
    let mut s = five_color_unfunded_setup(&["Bazaar of Baghdad", "Gray Ogre", "Elixir"]);
    let bazaar = s.force_permanent_on_battlefield(0, "Bazaar of Baghdad");
    clear_summoning_sickness(&mut s, bazaar);
    clear_hand(&mut s, 0);
    let held = [
        force_new_card_in_hand(&mut s, 0, "Gray Ogre"),
        force_new_card_in_hand(&mut s, 0, "Gray Ogre"),
    ];
    pin_top(&mut s, &["Gray Ogre", "Elixir"]);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, bazaar, 0);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), 1, "one card kept");
    s.assert_zone_size(0, managym::state::zone::ZoneType::Graveyard, 3);
    let _ = held;
}
