#[test]
fn token_producer_release_the_dogs() {
    use crate::support::{game::five_color_setup, play::play_and_settle};
    let mut s = five_color_setup(&["Release the Dogs"]);
    play_and_settle(&mut s, "Release the Dogs");
    crate::assert_creature_tokens(
        &s,
        "Dog",
        4,
        (1, 1),
        &[managym::state::mana::Color::White],
        &[],
    );
}

#[test]
fn token_producer_corsair_captain() {
    use crate::support::{game::five_color_setup, play::enter_and_settle};
    let mut s = five_color_setup(&["Corsair Captain", "Swab Goblin"]);
    let pirate = s.force_permanent_on_battlefield(0, "Swab Goblin");
    enter_and_settle(&mut s, "Corsair Captain");
    assert_eq!(s.game().characteristics(pirate).pt(), (3, 3));
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

#[test]
fn corsair_captain_leaving_makes_marked_damage_lethal() {
    crate::support::cards::lord_departure_makes_marked_damage_lethal(
        "Corsair Captain",
        "Swab Goblin",
    );
}

/// Bruvac the Grandiloquent rulings [2020-07-17]: an opponent's mill amount is
/// doubled; your own mills are unchanged.
#[test]
fn bruvac_doubles_opponent_mill_but_not_your_own() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle, spend_colorless},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };

    let mut s = five_color_setup(&["Bruvac the Grandiloquent", "Brain Freeze"]);
    s.force_permanent_on_battlefield(0, "Bruvac the Grandiloquent");
    s.set_player_mana_pool(0, "1U");
    cast(&mut s, "Brain Freeze");
    spend_colorless(&mut s);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let before = s.zone_size(1, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), before + 6);

    let mut s = five_color_setup(&["Bruvac the Grandiloquent", "Brain Freeze"]);
    s.force_permanent_on_battlefield(0, "Bruvac the Grandiloquent");
    s.set_player_mana_pool(0, "1U");
    cast(&mut s, "Brain Freeze");
    spend_colorless(&mut s);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    let before = s.zone_size(0, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(
        s.zone_size(0, ZoneType::Graveyard),
        before + 4,
        "3 milled plus the spell"
    );
}

/// Bruvac the Grandiloquent [2020-06-23]: with two Bruvacs each opponent mills
/// four times as many cards.
#[test]
fn two_bruvacs_quadruple_opponent_mill() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle, spend_colorless},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };

    let mut s = five_color_setup(&[
        "Bruvac the Grandiloquent",
        "Sakashima of a Thousand Faces",
        "Brain Freeze",
    ]);
    s.force_permanent_on_battlefield(0, "Sakashima of a Thousand Faces");
    s.force_permanent_on_battlefield(0, "Bruvac the Grandiloquent");
    s.force_permanent_on_battlefield(0, "Bruvac the Grandiloquent");
    s.set_player_mana_pool(0, "1U");
    cast(&mut s, "Brain Freeze");
    spend_colorless(&mut s);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let before = s.zone_size(1, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), before + 12);
}
