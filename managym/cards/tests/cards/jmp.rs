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

fn witch_end_step(
    gain_life: bool,
) -> (
    crate::support::game::Scenario,
    managym::state::game_object::ObjectId,
) {
    witch_end_step_with_graveyard(gain_life, true)
}

fn witch_end_step_with_graveyard(
    gain_life: bool,
    creature_in_graveyard: bool,
) -> (
    crate::support::game::Scenario,
    managym::state::game_object::ObjectId,
) {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{library_card, permanent_named},
        play::{activate_first, enter_and_settle, settle, spend_colorless},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};

    let mut s = five_color_setup(&["Witch of the Moors", "Gray Ogre", "Cat Collector"]);
    s.force_permanent_on_battlefield(0, "Witch of the Moors");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre = library_card(&s, 0, "Gray Ogre");
    let ogre = move_card(&mut s, ogre, ZoneType::Graveyard);
    if !creature_in_graveyard {
        move_card(&mut s, ogre, ZoneType::Exile);
    }
    if gain_life {
        enter_and_settle(&mut s, "Cat Collector");
        let food = permanent_named(&s, "Food Token");
        activate_first(&mut s, food);
        spend_colorless(&mut s);
        settle(&mut s);
    }
    s.advance_to_step(StepKind::End);
    (s, ogre)
}

#[test]
fn witch_of_the_moors_sacrifices_and_raises_only_after_life_was_gained() {
    use crate::support::play::settle;
    use managym::agent::action::ActionSpaceKind;
    use managym::state::zone::ZoneType;

    let (mut s, ogre) = witch_end_step(true);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(managym::state::game_object::Target::GraveyardCard(ogre)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 0);
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), 1);
    assert_eq!(s.zone_size(0, ZoneType::Hand) > 0, true);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 0);
}

#[test]
fn witch_of_the_moors_does_nothing_without_life_gain() {
    use managym::state::zone::ZoneType;

    let (s, _) = witch_end_step(false);
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
}

/// "Up to one" target: with no creature card to choose, the opponent still
/// sacrifices a creature and nothing returns.
#[test]
fn witch_of_the_moors_still_makes_opponents_sacrifice_with_no_target() {
    use crate::support::play::settle;
    use managym::state::zone::ZoneType;

    let (mut s, _) = witch_end_step_with_graveyard(true, false);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 0);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 0);
}

/// Oracle ruling: if the chosen graveyard target is illegal as the ability
/// resolves, the ability does not resolve and opponents sacrifice nothing.
#[test]
fn witch_of_the_moors_fizzles_entirely_when_its_target_is_gone() {
    use crate::support::{game::move_card, play::settle};
    use managym::state::{game_object::Target, zone::ZoneType};

    let (mut s, ogre) = witch_end_step(true);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    move_card(&mut s, ogre, ZoneType::Exile);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}
