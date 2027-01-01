//! Conflux.
use crate::support::{
    game::{clear_summoning_sickness, five_color_setup},
    inspect::{card_of, offered_targets, permanent, zone_of},
    play::{attack_with, cast, settle},
};
use managym::{
    agent::action::Action,
    flow::turn::StepKind,
    state::{game_object::Target, zone::ZoneType},
};

#[test]
fn progenitus_protection_covers_targets_blocks_damage_and_attachments() {
    let mut s = five_color_setup(&[
        "Progenitus",
        "Hill Giant",
        "Pyroclasm",
        "Fumigate",
        "Confiscate",
        "Kyoshi Battle Fan",
    ]);
    let hydra = s.force_permanent_on_battlefield(0, "Progenitus");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let mut target = s.clone();
    cast(&mut target, "Confiscate");
    assert!(!offered_targets(&target).contains(&Target::Permanent(hydra)));
    assert!(offered_targets(&target).contains(&Target::Permanent(giant)));

    let mut attached = s.clone();
    let aura = attached.force_permanent_on_battlefield(1, "Confiscate");
    let equipment = attached.force_permanent_on_battlefield(1, "Kyoshi Battle Fan");
    let object = card_of(&attached, hydra);
    let aura_card = card_of(&attached, aura);
    for id in [aura, equipment] {
        attached.game_mut().state.permanents[id]
            .as_mut()
            .unwrap()
            .attached_to = Some(managym::state::game_object::AttachmentTarget::Permanent(
            object,
        ));
    }
    attached.game_mut().scenario_refresh_priority().unwrap();
    attached.pass_priority();
    assert_eq!(zone_of(&attached, aura_card), Some(ZoneType::Graveyard));
    assert!(permanent(&attached, equipment).attached_object().is_none());

    cast(&mut s, "Pyroclasm");
    settle(&mut s);
    assert_eq!(permanent(&s, hydra).damage, 0);
    assert_eq!(permanent(&s, giant).damage, 2);
    let mut wrath = s.clone();
    cast(&mut wrath, "Fumigate");
    settle(&mut wrath);
    assert!(wrath.game().state.permanents[hydra].is_none());
    assert_eq!(zone_of(&wrath, object), Some(ZoneType::Library));
    clear_summoning_sickness(&mut s, hydra);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, hydra);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    assert!(s.action_space().actions.iter().all(|a| !matches!(
        a,
        Action::DeclareBlocker {
            attacker: Some(_),
            ..
        }
    )));
}

#[test]
fn finality_competes_with_progenitus_own_replacement() {
    use crate::support::{
        game::set_counters,
        inspect::offer_labels,
        play::{choose_mode, pass_until, spend_colorless},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::PlayerId, permanent::CounterKind},
    };
    let mut s = five_color_setup(&["Progenitus", "Fumigate"]);
    let hydra = s.force_permanent_on_battlefield(1, "Progenitus");
    let card = card_of(&s, hydra);
    set_counters(&mut s, hydra, CounterKind::Finality, 1);
    cast(&mut s, "Fumigate");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    let labels = offer_labels(&s);
    assert_eq!(labels.len(), 2);
    for (word, zone) in [
        ("Exile instead", ZoneType::Exile),
        ("Reveal and shuffle", ZoneType::Library),
    ] {
        let mut branch = s.clone();
        let mode = labels
            .iter()
            .position(|label| label.contains(word))
            .unwrap();
        choose_mode(&mut branch, mode);
        settle(&mut branch);
        assert_eq!(zone_of(&branch, card), Some(zone));
    }
}

#[test]
fn progenitus_ignores_confiscate_and_required_blocks_and_shuffles_past_militant() {
    let mut s = five_color_setup(&[
        "Progenitus",
        "Confiscate",
        "Joraga Invocation",
        "Dryad Militant",
        "Fumigate",
    ]);
    let hydra = s.force_permanent_on_battlefield(0, "Progenitus");
    let card = card_of(&s, hydra);
    s.force_permanent_on_battlefield(1, "Dryad Militant");
    let land = s.force_permanent_on_battlefield(1, "Island");
    cast(&mut s, "Confiscate");
    assert!(!offered_targets(&s).contains(&Target::Permanent(hydra)));
    assert!(s.choose_target(Target::Permanent(land)));
    settle(&mut s);

    let invocation = cast(&mut s, "Joraga Invocation");
    settle(&mut s);
    assert_eq!(zone_of(&s, invocation), Some(ZoneType::Exile));
    assert_eq!(s.game().characteristics(hydra).pt(), (13, 13));
    clear_summoning_sickness(&mut s, hydra);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, hydra);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    assert!(!s.action_space().actions.iter().any(|action| matches!(
        action, Action::DeclareBlocker { attacker: Some(id), .. } if *id == hydra
    )));
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(1, 7);

    s.set_player_mana_pool(0, "3WW");
    cast(&mut s, "Fumigate");
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Library));
}

/// Path to Exile exiles the target and its controller may fetch a basic
/// land tapped; declining leaves their library unshuffled. A target that is
/// illegal on resolution (hexproof-style recheck) fizzles with no search.
#[test]
fn path_to_exile_exiles_and_lets_its_controller_fetch_a_tapped_basic() {
    use crate::support::{
        game::five_color_setup,
        inspect::{library, permanent_of, tapped},
        play::{choose_mode, pass_until, select_card},
    };
    use managym::{agent::action::ActionSpaceKind, state::game_object::PlayerId};
    let mut s = five_color_setup(&["Path to Exile", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let giant_card = card_of(&s, giant);
    s.set_player_mana_pool(0, "W");
    cast(&mut s, "Path to Exile");
    assert!(s.choose_target(Target::Permanent(giant)));
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Exile));

    let order = library(&s, 1);
    let mut decline = s.clone();
    choose_mode(&mut decline, 1);
    settle(&mut decline);
    assert_eq!(library(&decline, 1), order, "declining does not shuffle");

    choose_mode(&mut s, 0);
    let found = crate::support::inspect::offered_cards(&s)[0];
    select_card(&mut s, found);
    settle(&mut s);
    let land = permanent_of(&s, found).expect("on the battlefield");
    assert!(tapped(&s, land));
    assert_eq!(
        s.game().state.permanents[land].as_ref().unwrap().controller,
        PlayerId(1)
    );
    assert_eq!(library(&s, 1).len(), order.len() - 1);
}

/// A target that gained hexproof before resolution is illegal: Path to Exile
/// does nothing and its controller is never offered a search.
#[test]
fn path_to_exile_fizzles_against_a_target_that_became_illegal() {
    use crate::support::{
        game::{five_color_setup, until_end_of_turn},
        inspect::{library, permanent_of},
        play::resolve_everything,
    };
    use managym::state::{
        card::{Keyword, Keywords},
        effect::Modification,
    };
    let mut s = five_color_setup(&["Path to Exile", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.set_player_mana_pool(0, "W");
    cast(&mut s, "Path to Exile");
    assert!(s.choose_target(Target::Permanent(giant)));
    let order = library(&s, 1);
    until_end_of_turn(
        &mut s,
        giant,
        Modification::AddKeywords(Keywords::of(&[Keyword::Hexproof])),
    );
    resolve_everything(&mut s);
    assert!(permanent_of(&s, card_of(&s, giant)).is_some());
    assert_eq!(library(&s, 1), order);
}

#[test]
fn crucible_rotting_rats_unearths_with_haste_and_exiles_at_end_step() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::inspect::{keywords, permanent_of, zone_of};
    use crate::support::play::{activate_card, attack_with, pay_rest, settle};
    use managym::flow::turn::StepKind;
    use managym::state::card::Keyword;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Rotting Rats"]);
    let card = plant_in_graveyard(&mut s, 0, "Rotting Rats");
    activate_card(&mut s, card, 0);
    pay_rest(&mut s);
    settle(&mut s);
    let rat = permanent_of(&s, card).unwrap();
    assert!(keywords(&s, rat).has(Keyword::Haste));
    let life = s.life(1);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, rat);
    s.advance_to_active_step(0, StepKind::End);
    assert_eq!(s.life(1), life - 1);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
}

#[test]
fn crucible_rotting_rats_selects_both_discards_before_moving_either_card() {
    use crate::support::game::force_new_card_in_hand;
    use crate::support::play::{pay_rest, resolve_top, select_card};
    use managym::state::game_object::PlayerId;

    let mut s = five_color_setup(&["Rotting Rats"]);
    let first = force_new_card_in_hand(&mut s, 0, "Forest");
    force_new_card_in_hand(&mut s, 0, "Island");
    let second = force_new_card_in_hand(&mut s, 1, "Mountain");
    force_new_card_in_hand(&mut s, 1, "Swamp");
    cast(&mut s, "Rotting Rats");
    pay_rest(&mut s);
    resolve_top(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    select_card(&mut s, first);
    assert_eq!(zone_of(&s, first), Some(ZoneType::Hand));
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    select_card(&mut s, second);
    settle(&mut s);
    assert_eq!(zone_of(&s, first), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, second), Some(ZoneType::Graveyard));
}

#[test]
fn crucible_rotting_rats_unearth_replaces_bounce_but_allows_an_exile_and_return() {
    use crate::support::game::{move_from_library, plant_in_graveyard};
    use crate::support::inspect::permanent_of;
    use crate::support::play::{activate_card, cast_card, pay_rest};

    let mut s = five_color_setup(&["Rotting Rats", "Unsummon", "Ephemerate"]);
    let rat = plant_in_graveyard(&mut s, 0, "Rotting Rats");
    activate_card(&mut s, rat, 0);
    pay_rest(&mut s);
    settle(&mut s);
    let unearthed = permanent_of(&s, rat).unwrap();

    let mut bounce = s.clone();
    let unsummon = cast(&mut bounce, "Unsummon");
    assert!(bounce.choose_target(Target::Permanent(unearthed)));
    pay_rest(&mut bounce);
    settle(&mut bounce);
    assert_eq!(zone_of(&bounce, rat), Some(ZoneType::Exile));
    assert_eq!(zone_of(&bounce, unsummon), Some(ZoneType::Graveyard));

    let ephemerate = move_from_library(&mut s, 0, "Ephemerate", ZoneType::Hand);
    cast_card(&mut s, ephemerate);
    assert!(s.choose_target(Target::Permanent(unearthed)));
    pay_rest(&mut s);
    settle(&mut s);
    let returned = permanent_of(&s, rat).unwrap();
    assert_ne!(returned, unearthed);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(permanent_of(&s, rat), Some(returned));
}

/// Noble Hierarch (CR 702.83a): exalted gives a lone attacker +1/+1 for each instance
/// and taps for any of GWU, and no other color.
mod noble_hierarch {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, move_to_hand},
        play::{attack_with, attack_with_group, castable, pass_until, settle},
    };
    use managym::agent::action::ActionSpaceKind;

    #[test]
    fn a_lone_attacker_gets_plus_one_plus_one_per_instance() {
        for (attackers, hierarchs, expected) in [(1, 1, (3, 3)), (2, 1, (2, 2)), (1, 2, (4, 4))] {
            let mut s = five_color_setup(&["Noble Hierarch", "Gray Ogre", "Hill Giant"]);
            for _ in 0..hierarchs {
                s.force_permanent_on_battlefield(0, "Noble Hierarch");
            }
            let ogres =
                ["Gray Ogre", "Hill Giant"].map(|name| s.force_permanent_on_battlefield(0, name));
            for ogre in ogres {
                clear_summoning_sickness(&mut s, ogre);
            }
            pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
            if attackers == 1 {
                attack_with(&mut s, ogres[0]);
            } else {
                attack_with_group(&mut s, &ogres);
            }
            settle(&mut s);
            assert_eq!(s.game().characteristics(ogres[0]).pt(), expected);
        }
    }

    #[test]
    fn counts_declared_attackers_only() {
        crate::support::cards::exalted_counts_declared_attackers("Noble Hierarch");
    }

    #[test]
    fn taps_for_exactly_its_three_colors() {
        for (color, spell) in [
            ('W', "Healer's Hawk"),
            ('U', "Wind Drake"),
            ('B', "Typhoid Rats"),
            ('R', "Raging Goblin"),
            ('G', "Llanowar Elves"),
        ] {
            let mut s = five_color_setup(&["Noble Hierarch", spell]);
            let hierarch = s.force_permanent_on_battlefield(0, "Noble Hierarch");
            clear_summoning_sickness(&mut s, hierarch);
            // Wind Drake is {2}{U}: the pool pays its generic part.
            s.set_player_mana_pool(0, if color == 'U' { "2" } else { "0" });
            let id = move_to_hand(&mut s, spell);
            assert_eq!(castable(&mut s, id), "GWU".contains(color), "{color}");
        }
    }
}

/// Knight of the Reliquary counts land cards in its owner's graveyard, and
/// sacrifices only a Forest or Plains to fetch any land untapped.
#[test]
fn knight_of_the_reliquary_grows_and_sacrifices_only_forest_or_plains() {
    use crate::support::{
        game::{clear_summoning_sickness, plant_in_graveyard},
        inspect::{library_card, offered_cards, tapped},
        play::{activate, resolve_everything, select_card},
    };

    let mut s = five_color_setup(&["Knight of the Reliquary"]);
    let knight = s.force_permanent_on_battlefield(0, "Knight of the Reliquary");
    clear_summoning_sickness(&mut s, knight);
    assert_eq!(s.game().characteristics(knight).pt(), (2, 2));
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    let mountain = s.force_permanent_on_battlefield(0, "Mountain");
    plant_in_graveyard(&mut s, 0, "Forest");
    plant_in_graveyard(&mut s, 0, "Mountain");
    plant_in_graveyard(&mut s, 1, "Island");
    assert_eq!(s.game().characteristics(knight).pt(), (4, 4));

    let forest_object = s.game().permanent_object(forest).unwrap();
    let mountain_object = s.game().permanent_object(mountain).unwrap();
    let swamp = library_card(&s, 0, "Swamp");
    activate(&mut s, knight, 0);
    let offered = offered_cards(&s);
    assert!(offered.contains(&forest_object));
    assert!(!offered.contains(&mountain_object));
    select_card(&mut s, forest_object);
    s.advance_until(
        |s| offered_cards(s).contains(&swamp),
        "land search".to_string(),
    );
    select_card(&mut s, swamp);
    resolve_everything(&mut s);
    let fetched = s.battlefield_permanents_named(0, "Swamp");
    assert_eq!(fetched.len(), 1);
    assert!(!tapped(&s, fetched[0]));
    assert_eq!(s.game().characteristics(knight).pt(), (5, 5));
}

/// Knight of the Reliquary's +1/+1 per graveyard land applies only on the
/// battlefield; in hand or the graveyard it stays its printed 2/2.
#[test]
fn knight_of_the_reliquary_is_two_by_two_off_the_battlefield_until_lands_are_in_the_graveyard() {
    use crate::support::game::{force_new_card_in_hand, plant_in_graveyard};

    let mut s = five_color_setup(&["Knight of the Reliquary"]);
    let in_hand = force_new_card_in_hand(&mut s, 0, "Knight of the Reliquary");
    let in_graveyard = plant_in_graveyard(&mut s, 0, "Knight of the Reliquary");
    plant_in_graveyard(&mut s, 0, "Forest");
    plant_in_graveyard(&mut s, 0, "Mountain");
    assert_eq!(s.game().object_pt(in_hand), (2, 2));
    assert_eq!(s.game().object_pt(in_graveyard), (2, 2));
    let on_board = s.force_permanent_on_battlefield(0, "Knight of the Reliquary");
    assert_eq!(s.game().characteristics(on_board).pt(), (4, 4));
}

#[test]
fn celestial_purge_exiles_by_current_color_without_triggering_dies() {
    use crate::support::game::{planeswalker_with_loyalty, until_end_of_turn};
    use managym::state::{effect::Modification, mana::Color};

    let mut s = five_color_setup(&[
        "Celestial Purge",
        "Doomed Dissenter",
        "Blood Moon",
        "Oni-Cult Anvil",
        "Chandra, Torch of Defiance",
        "Savannah Lions",
        "Snapcaster Mage",
        "Bear Cub",
        "Sol Ring",
    ]);
    let dissenter = s.force_permanent_on_battlefield(1, "Doomed Dissenter");
    let moon = s.force_permanent_on_battlefield(0, "Blood Moon");
    let anvil = s.force_permanent_on_battlefield(1, "Oni-Cult Anvil");
    let walker = planeswalker_with_loyalty(&mut s, "Chandra, Torch of Defiance", 4);
    let land = s.force_permanent_on_battlefield(1, "Plains");
    until_end_of_turn(&mut s, land, Modification::SetColors([Color::Black].into()));
    for name in [
        "Savannah Lions",
        "Snapcaster Mage",
        "Bear Cub",
        "Sol Ring",
        "Mountain",
    ] {
        s.force_permanent_on_battlefield(1, name);
    }
    s.set_player_mana_pool(0, "CW");
    cast(&mut s, "Celestial Purge");
    let targets = offered_targets(&s);
    assert_eq!(targets.len(), 5);
    for target in [dissenter, moon, anvil, walker, land] {
        let mut line = s.clone();
        let object = card_of(&line, target);
        assert!(line.choose_target(Target::Permanent(target)));
        settle(&mut line);
        assert_eq!(zone_of(&line, object), Some(ZoneType::Exile));
        assert!(line.battlefield_permanents_named(1, "Zombie").is_empty());
    }
}

#[test]
fn celestial_purge_rechecks_color_at_resolution() {
    use crate::support::game::until_end_of_turn;
    use managym::state::{effect::Modification, mana::Color};

    let mut s = five_color_setup(&["Celestial Purge", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let object = card_of(&s, ogre);
    s.set_player_mana_pool(0, "CW");
    cast(&mut s, "Celestial Purge");
    assert!(s.choose_target(Target::Permanent(ogre)));
    until_end_of_turn(&mut s, ogre, Modification::SetColors([Color::Blue].into()));
    settle(&mut s);
    assert_eq!(zone_of(&s, object), Some(ZoneType::Battlefield));
}
