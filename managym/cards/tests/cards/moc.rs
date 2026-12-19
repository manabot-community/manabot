use crate::support::{
    game::{
        five_color_setup, move_card, move_to_hand, plant_in_graveyard, until_end_of_turn, Scenario,
    },
    inspect::{counters, keywords, permanent_of, zone_of},
    play::{activate_card, cast, cast_card, choose, pay_rest, resolve_top, settle},
};
use managym::{
    agent::action::Action,
    flow::turn::StepKind,
    state::{
        card::{Keyword, Keywords},
        effect::Modification,
        game_object::{ObjectId, PlayerId, Target},
        zone::ZoneType,
    },
};

#[test]
fn crucible_backup_grants_double_strike_after_champion_leaves() {
    let mut s = five_color_setup(&["Death-Greeter's Champion", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let champion = cast(&mut s, "Death-Greeter's Champion");
    pay_rest(&mut s);
    resolve_top(&mut s);
    let permanent = permanent_of(&s, champion).unwrap();
    until_end_of_turn(
        &mut s,
        permanent,
        Modification::AddKeywords(Keywords::of(&[Keyword::Lifelink])),
    );
    assert!(s.choose_target(Target::Permanent(ogre)));
    move_card(&mut s, champion, ZoneType::Graveyard);
    settle(&mut s);
    assert!(keywords(&s, ogre).has(Keyword::DoubleStrike));
    assert!(!keywords(&s, ogre).has(Keyword::Lifelink));
    assert_eq!(s.game().characteristics(ogre).pt(), (3, 3));
}

fn activate_slimefoot() -> (Scenario, ObjectId, ObjectId) {
    let mut s = five_color_setup(&["Slimefoot and Squee", "Gray Ogre"]);
    let source = plant_in_graveyard(&mut s, 0, "Slimefoot and Squee");
    let other = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.game_mut()
        .create_token("token.saproling", PlayerId(0))
        .unwrap();
    activate_card(&mut s, source, 0);
    assert!(s.choose_target(Target::GraveyardCard(other)));
    pay_rest(&mut s);
    (s, source, other)
}

#[test]
fn crucible_slimefoot_returns_itself_and_the_chosen_creature() {
    let (mut s, source, other) = activate_slimefoot();
    settle(&mut s);
    assert_eq!(zone_of(&s, source), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, other), Some(ZoneType::Battlefield));
    assert_eq!(
        s.battlefield_permanents_named(0, "Saproling Token").len(),
        1
    );
}

#[test]
fn crucible_slimefoot_stays_in_graveyard_if_its_target_leaves() {
    let (mut s, source, other) = activate_slimefoot();
    move_card(&mut s, other, ZoneType::Exile);
    settle(&mut s);
    assert_eq!(zone_of(&s, source), Some(ZoneType::Graveyard));
    assert!(s
        .battlefield_permanents_named(0, "Saproling Token")
        .is_empty());
}

#[test]
fn crucible_champion_can_dash_and_back_up_itself() {
    let mut s = five_color_setup(&["Death-Greeter's Champion", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = move_to_hand(&mut s, "Death-Greeter's Champion");
    cast_card(&mut s, card);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pay_rest(&mut s);
    resolve_top(&mut s);
    let champion = permanent_of(&s, card).unwrap();
    assert!(s.choose_target(Target::Permanent(champion)));
    settle(&mut s);
    assert_eq!(counters(&s, champion), 1);
    assert!(keywords(&s, champion).has(Keyword::Haste));
    assert!(keywords(&s, champion).has(Keyword::DoubleStrike));
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
}

#[test]
fn crucible_champion_copy_backs_up_another_creature_with_printed_double_strike() {
    let mut s = five_color_setup(&["Death-Greeter's Champion", "Clone", "Gray Ogre"]);
    let champion = s.force_permanent_on_battlefield(0, "Death-Greeter's Champion");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    until_end_of_turn(
        &mut s,
        champion,
        Modification::AddKeywords(Keywords::of(&[Keyword::Lifelink])),
    );
    let copy = cast(&mut s, "Clone");
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(champion)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    let copy = permanent_of(&s, copy).unwrap();
    assert_eq!(counters(&s, ogre), 1);
    assert!(keywords(&s, ogre).has(Keyword::DoubleStrike));
    assert!(keywords(&s, copy).has(Keyword::DoubleStrike));
    assert!(!keywords(&s, ogre).has(Keyword::Lifelink));
}

/// Goro-Goro and Satoru: a creature that entered this turn connecting in
/// combat makes a Dragon Spirit, and `{1}{R}` gives haste only to creatures on
/// the battlefield when it resolves.
#[test]
fn goro_goro_and_satoru_dragon_and_haste() {
    use crate::support::play::{activate, attack_with, settle};

    let mut s = five_color_setup(&["Goro-Goro and Satoru", "Gray Ogre", "Gray Ogre"]);
    let goro = crate::support::game::put_onto_battlefield(&mut s, 0, "Goro-Goro and Satoru");
    let early = s.force_permanent_on_battlefield(0, "Gray Ogre");
    activate(&mut s, goro, 0);
    pay_rest(&mut s);
    resolve_top(&mut s);
    let late = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert!(keywords(&s, early).has(Keyword::Haste));
    assert!(keywords(&s, goro).has(Keyword::Haste));
    assert!(!keywords(&s, late).has(Keyword::Haste));

    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, goro);
    s.advance_to_active_step(0, StepKind::Main);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Dragon Spirit Token")
            .len(),
        1
    );
}

/// A creature that entered on an earlier turn connecting does not make a Dragon.
#[test]
fn goro_goro_and_satoru_ignores_creatures_that_entered_earlier() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with, settle},
    };

    let mut s = five_color_setup(&["Goro-Goro and Satoru", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Goro-Goro and Satoru");
    let veteran = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, veteran);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, veteran);
    s.advance_to_active_step(0, StepKind::Main);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Dragon Spirit Token")
        .is_empty());
}

/// Guardian Scalelord: backup on itself only adds the counter.
#[test]
fn guardian_scalelord_backup_on_itself_adds_only_the_counter() {
    use crate::support::{game::five_color_setup, inspect::counters_of};
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Guardian Scalelord"]);
    cast(&mut s, "Guardian Scalelord");
    settle(&mut s);
    let lord = s.battlefield_permanents_named(0, "Guardian Scalelord")[0];
    assert_eq!(counters_of(&s, lord, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(s.game().characteristics(lord).pt(), (4, 5));
}

/// Backup on another creature: it gets the counter and, this turn, the
/// attack trigger that returns a nonland permanent card with mana value up
/// to its power (4 after the counter) from the graveyard.
#[test]
fn guardian_scalelord_backup_on_another_creature_grants_the_attack_return() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard},
        inspect::counters_of,
        play::attack_with,
    };
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Guardian Scalelord", "Gray Ogre", "Forest"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let fallen = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let land = plant_in_graveyard(&mut s, 0, "Forest");
    cast(&mut s, "Guardian Scalelord");
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 1);
    assert!(keywords(&s, ogre).has(Keyword::Flying));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    assert!(
        !s.choose_target(Target::GraveyardCard(land)),
        "lands are not permanent cards of the listed types"
    );
    assert!(s.choose_target(Target::GraveyardCard(fallen)));
    settle(&mut s);
    assert_eq!(zone_of(&s, fallen), Some(ZoneType::Battlefield));
}

/// The attack return takes only nonland permanent cards: a graveyard Dryad
/// Arbor (a land creature) and a card whose mana value exceeds the attacker's
/// power are both illegal targets, and the grant survives Scalelord leaving.
#[test]
fn guardian_scalelord_attack_return_rejects_land_creatures_and_too_costly_cards() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard},
        play::attack_with,
    };

    let mut s = five_color_setup(&[
        "Guardian Scalelord",
        "Gray Ogre",
        "Dryad Arbor",
        "Serra Angel",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let arbor = plant_in_graveyard(&mut s, 0, "Dryad Arbor");
    let angel = plant_in_graveyard(&mut s, 0, "Serra Angel");
    let fallen = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let lord = cast(&mut s, "Guardian Scalelord");
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    move_card(&mut s, lord, ZoneType::Graveyard);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    assert!(
        !s.choose_target(Target::GraveyardCard(arbor)),
        "Dryad Arbor is a land"
    );
    assert!(
        !s.choose_target(Target::GraveyardCard(angel)),
        "MV 5 > power 4"
    );
    assert!(s.choose_target(Target::GraveyardCard(fallen)));
    settle(&mut s);
    assert_eq!(zone_of(&s, fallen), Some(ZoneType::Battlefield));
}
