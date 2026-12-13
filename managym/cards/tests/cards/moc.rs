#[test]
fn crucible_backup_grants_double_strike_after_champion_leaves() {
    use crate::support::{
        game::{five_color_setup, move_card, until_end_of_turn},
        inspect::{keywords, permanent_of},
        play::{cast, pay_rest, resolve_top, settle},
    };
    use managym::state::{
        card::{Keyword, Keywords},
        effect::Modification,
        game_object::Target,
        zone::ZoneType,
    };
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

#[test]
fn crucible_slimefoot_returns_itself_and_the_chosen_creature() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::zone_of,
        play::{activate_card, pay_rest, settle},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };
    let mut s = five_color_setup(&["Slimefoot and Squee", "Gray Ogre"]);
    let source = plant_in_graveyard(&mut s, 0, "Slimefoot and Squee");
    let other = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.game_mut()
        .create_token("token.saproling", PlayerId(0))
        .unwrap();
    activate_card(&mut s, source, 0);
    assert!(s.choose_target(Target::GraveyardCard(other)));
    pay_rest(&mut s);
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
    use crate::support::{
        game::{five_color_setup, move_card, plant_in_graveyard},
        inspect::zone_of,
        play::{activate_card, pay_rest, settle},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };

    let mut s = five_color_setup(&["Slimefoot and Squee", "Gray Ogre"]);
    let source = plant_in_graveyard(&mut s, 0, "Slimefoot and Squee");
    let other = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.game_mut()
        .create_token("token.saproling", PlayerId(0))
        .unwrap();
    activate_card(&mut s, source, 0);
    assert!(s.choose_target(Target::GraveyardCard(other)));
    pay_rest(&mut s);
    move_card(&mut s, other, ZoneType::Exile);
    settle(&mut s);
    assert_eq!(zone_of(&s, source), Some(ZoneType::Graveyard));
    assert!(s
        .battlefield_permanents_named(0, "Saproling Token")
        .is_empty());
}

#[test]
fn crucible_champion_can_dash_and_back_up_itself() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::{counters, keywords, permanent_of, zone_of},
        play::{cast_card, choose, pay_rest, resolve_top, settle},
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{card::Keyword, game_object::Target, zone::ZoneType},
    };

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
    use crate::support::{
        game::{five_color_setup, until_end_of_turn},
        inspect::{counters, keywords, permanent_of},
        play::{cast, pay_rest, resolve_top, settle},
    };
    use managym::state::{
        card::{Keyword, Keywords},
        effect::Modification,
        game_object::Target,
    };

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
