//! Tests for cards filed in `src/ons.rs`, in card order.

use crate::support::{
    game::five_color_setup,
    inspect::{keywords, permanent, tapped},
    play::{cast_owned, settle},
};
use managym::{
    flow::turn::StepKind,
    state::{card::Keyword, game_object::PlayerId},
};

#[test]
fn goblin_sharpshooter_untaps_when_a_creature_dies_but_skips_its_untap_step() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{activate, bolt},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Goblin Sharpshooter", "Gray Ogre", "Lightning Bolt"]);
    let shooter = s.force_permanent_on_battlefield(0, "Goblin Sharpshooter");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, shooter);
    activate(&mut s, shooter, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, 19);
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(tapped(&s, shooter));

    bolt(&mut s, ogre);
    settle(&mut s);
    assert!(!tapped(&s, shooter));
    activate(&mut s, shooter, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, 18);
}

#[test]
fn insurrection_untaps_and_steals_every_creature_with_haste_this_turn() {
    let mut s = five_color_setup(&["Insurrection", "Gray Ogre"]);
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.game_mut().state.permanents[theirs]
        .as_mut()
        .unwrap()
        .tapped = true;
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_owned(&mut s, "Insurrection");
    settle(&mut s);
    assert!(!tapped(&s, theirs));
    assert_eq!(permanent(&s, theirs).controller, PlayerId(0));
    assert_eq!(permanent(&s, mine).controller, PlayerId(0));
    assert!(keywords(&s, theirs).has(Keyword::Haste));
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(permanent(&s, theirs).controller, PlayerId(1));
}

#[test]
fn gratuitous_violence_checks_the_departed_firebrands_effective_type_and_controller() {
    use crate::support::{
        game::{move_card, until_end_of_turn},
        inspect::card_of,
        play::{activate, fork_choosing},
    };
    use managym::{
        agent::action::Action,
        state::{card::CardType, effect::Modification, game_object::Target, zone::ZoneType},
    };

    for (controller, creature, damage) in [(0, true, 2), (0, false, 1), (1, true, 1)] {
        let mut s = five_color_setup(&["Gratuitous Violence", "Fanatical Firebrand"]);
        s.force_permanent_on_battlefield(0, "Gratuitous Violence");
        s.advance_to_active_step(controller, StepKind::Main);
        let firebrand = s.force_permanent_on_battlefield(controller, "Fanatical Firebrand");
        let source = card_of(&s, firebrand);
        let artifact = Modification::SetTypes {
            types: vec![CardType::Artifact],
            subtypes: vec![],
        };
        if !creature {
            until_end_of_turn(&mut s, firebrand, artifact.clone());
        }
        activate(&mut s, firebrand, 0);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        assert_eq!(
            s.game()
                .object_lki(source)
                .unwrap()
                .battlefield
                .types
                .is_creature(),
            creature
        );
        let mut returned = fork_choosing(&s, |a| matches!(a, Action::PassPriority { .. }));
        let new_source = move_card(&mut returned, source, ZoneType::Battlefield);
        assert_ne!(source, new_source);
        let new_permanent = returned
            .game()
            .lookup_current_permanent(new_source)
            .unwrap();
        if creature {
            until_end_of_turn(&mut returned, new_permanent, artifact);
        }
        assert_ne!(
            returned.game().characteristics(new_permanent).is_creature(),
            creature
        );
        for branch in [&mut s, &mut returned] {
            settle(branch);
            branch.assert_life(0, 20 - damage);
        }
    }
}

#[test]
fn gratuitous_violence_leaves_a_friendly_lightning_bolt_at_three_damage() {
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Gratuitous Violence", "Lightning Bolt", "Wall of Stone"]);
    s.force_permanent_on_battlefield(0, "Gratuitous Violence");
    let wall = s.force_permanent_on_battlefield(0, "Wall of Stone");
    cast_owned(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(wall)));
    settle(&mut s);
    assert_eq!(permanent(&s, wall).damage, 3);
}

#[test]
fn gratuitous_violence_doubles_a_creatures_entry_damage_to_a_friendly_permanent() {
    use crate::support::play::{cast, pass_until, spend_colorless};
    use managym::{agent::action::ActionSpaceKind, state::game_object::Target};

    let mut s = five_color_setup(&["Gratuitous Violence", "Mongoose Lizard", "Wall of Stone"]);
    s.force_permanent_on_battlefield(0, "Gratuitous Violence");
    let wall = s.force_permanent_on_battlefield(0, "Wall of Stone");
    cast(&mut s, "Mongoose Lizard");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(wall)));
    settle(&mut s);
    assert_eq!(permanent(&s, wall).damage, 2);
}

#[test]
fn foundations_permanent_arcanis_the_omnipotent() {
    use crate::support::game::{five_color_setup, ready};
    use crate::support::inspect::{card_of, zone_of};
    use crate::support::play::{activate, settle};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Arcanis the Omnipotent"]);
    let source = s.force_permanent_on_battlefield(0, "Arcanis the Omnipotent");
    ready(&mut s, "Arcanis the Omnipotent");
    let card = card_of(&s, source);
    let hand = s.zone_size(0, ZoneType::Hand);
    activate(&mut s, source, 0);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 3);
    s.set_player_mana_pool(0, "2UU");
    activate(&mut s, source, 1);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    let mut removed = s.clone();
    crate::support::game::move_card(&mut removed, card, ZoneType::Graveyard);
    let mut returned = removed.clone();
    let new_card = crate::support::game::move_card(&mut returned, card, ZoneType::Battlefield);
    assert_ne!(new_card, card);
    settle(&mut returned);
    assert!(returned.game().lookup_current_permanent(new_card).is_ok());
    settle(&mut removed);
    assert_eq!(zone_of(&removed, card), Some(ZoneType::Graveyard));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
    for zone in [ZoneType::Hand, ZoneType::Graveyard, ZoneType::Exile] {
        let mut off_board = s.clone();
        let object = crate::support::game::move_card(&mut off_board, card, zone);
        off_board.set_player_mana_pool(0, "2UU");
        off_board.game_mut().scenario_refresh_priority().unwrap();
        assert!(!crate::support::inspect::has_action(
            &off_board,
            |a| matches!(
                a, managym::agent::action::Action::ActivateCardAbility { object: source, .. } if *source == object
            )
        ));
    }
}

#[test]
fn cr_615_10_daunting_defender_prevents_damage_to_its_own_clerics() {
    use crate::support::{
        game::five_color_setup,
        inspect::permanent,
        play::{cast, settle, spend_colorless},
    };

    let mut s = five_color_setup(&[
        "Daunting Defender",
        "Pyroclasm",
        "Ayli, Eternal Pilgrim",
        "Hill Giant",
    ]);
    let defender = s.force_permanent_on_battlefield(0, "Daunting Defender");
    let ours = s.force_permanent_on_battlefield(0, "Ayli, Eternal Pilgrim");
    let theirs = s.force_permanent_on_battlefield(1, "Ayli, Eternal Pilgrim");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    cast(&mut s, "Pyroclasm");
    spend_colorless(&mut s);
    settle(&mut s);
    for id in [defender, ours] {
        assert_eq!(permanent(&s, id).damage, 1);
    }
    for id in [theirs, giant] {
        assert_eq!(permanent(&s, id).damage, 2);
    }
}

/// Gratuitous Violence doubles combat damage a creature you control deals to
/// a player.
#[test]
fn gratuitous_violence_doubles_combat_damage_to_a_player() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with, pass_until},
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&["Gratuitous Violence", "Runeclaw Bear"]);
    s.force_permanent_on_battlefield(0, "Gratuitous Violence");
    let bear = s.force_permanent_on_battlefield(0, "Runeclaw Bear");
    clear_summoning_sickness(&mut s, bear);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, bear);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(1, 16);
}

/// Glory Seeker is a vanilla 2/2.
#[test]
fn glory_seeker_is_a_vanilla_two_two() {
    crate::printed_creature_combat("Glory Seeker", 2, 2, &[]);
}

/// Steely Resolve: creatures of the chosen type on both sides have shroud;
/// other creatures stay targetable.
#[test]
fn steely_resolve_gives_shroud_to_the_chosen_type_on_both_sides() {
    use crate::support::play::choose_entry_value;

    let mut s = five_color_setup(&["Steely Resolve", "Gray Ogre", "Goblin Sharpshooter"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let bears = s.force_permanent_on_battlefield(1, "Goblin Sharpshooter");
    crate::support::play::cast(&mut s, "Steely Resolve");
    crate::support::play::spend_colorless(&mut s);
    crate::support::play::resolve_top(&mut s);
    choose_entry_value(&mut s, "Ogre");
    settle(&mut s);
    assert!(keywords(&s, ogre).has(Keyword::Shroud));
    assert!(keywords(&s, theirs).has(Keyword::Shroud));
    assert!(!keywords(&s, bears).has(Keyword::Shroud));
}

/// Blackmail: the target player picks three cards to reveal, the caster picks
/// one of those, and only that card is discarded; the fourth card was never
/// offered.
#[test]
fn blackmail_discards_the_casters_pick_among_three_cards_the_target_revealed() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{hand, offered_cards, zone_of},
        play::{cast, select_card},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let sorted = |mut v: Vec<managym::state::game_object::ObjectId>| {
        v.sort();
        v
    };
    let mut s = five_color_setup(&["Blackmail", "Gray Ogre", "Savannah Lions", "Llanowar Elves"]);
    let cards: Vec<_> = ["Gray Ogre", "Savannah Lions", "Llanowar Elves", "Island"]
        .iter()
        .map(|name| force_new_card_in_hand(&mut s, 1, name))
        .collect();
    cast(&mut s, "Blackmail");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    crate::support::play::resolve_top(&mut s);
    // The target chooses which three of their four cards to reveal.
    assert_eq!(sorted(offered_cards(&s)), sorted(cards.clone()));
    for &card in &cards[..3] {
        select_card(&mut s, card);
    }
    // The caster chooses among exactly the revealed three.
    assert_eq!(sorted(offered_cards(&s)), sorted(cards[..3].to_vec()));
    select_card(&mut s, cards[1]);
    settle(&mut s);
    assert_eq!(zone_of(&s, cards[1]), Some(ZoneType::Graveyard));
    assert_eq!(hand(&s, 1).len(), 3);
}

/// Blackmail: the card the target keeps back is never revealed to the caster,
/// so neither the caster's `Observation` nor their `known_decklist` names it.
#[test]
fn blackmail_keeps_the_unrevealed_fourth_card_hidden_from_the_caster() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::offered_cards,
        play::{cast, select_card},
    };
    use managym::{agent::observation::Observation, state::game_object::Target};

    let mut s = five_color_setup(&["Blackmail", "Gray Ogre", "Savannah Lions", "Llanowar Elves"]);
    let cards: Vec<_> = ["Gray Ogre", "Savannah Lions", "Island", "Llanowar Elves"]
        .iter()
        .map(|name| force_new_card_in_hand(&mut s, 1, name))
        .collect();
    cast(&mut s, "Blackmail");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    crate::support::play::resolve_top(&mut s);
    for &card in &cards[..3] {
        select_card(&mut s, card);
    }
    assert!(!offered_cards(&s).contains(&cards[3]));

    let caster = Observation::for_player(s.game(), PlayerId(0));
    assert!(caster.validate());
    assert!(
        caster
            .opponent_cards
            .iter()
            .all(|card| card.characteristics.name != "Llanowar Elves"),
        "caster's observation named the unrevealed card"
    );
    let known = s.game().known_decklist(PlayerId(0)).unwrap();
    assert!(!known.known_main.contains_key("Llanowar Elves"));
    assert!(!known.known_sideboard.contains_key("Llanowar Elves"));
}

/// Blackmail with fewer than three cards in hand reveals all of them.
#[test]
fn blackmail_with_two_cards_in_hand_reveals_both_without_a_choice() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{hand, offered_cards, zone_of},
        play::{cast, select_card},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let sorted = |mut v: Vec<managym::state::game_object::ObjectId>| {
        v.sort();
        v
    };
    let mut s = five_color_setup(&["Blackmail", "Gray Ogre"]);
    let a = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    let b = force_new_card_in_hand(&mut s, 1, "Island");
    cast(&mut s, "Blackmail");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    crate::support::play::resolve_top(&mut s);
    assert_eq!(sorted(offered_cards(&s)), sorted(vec![a, b]));
    select_card(&mut s, b);
    settle(&mut s);
    assert_eq!(zone_of(&s, b), Some(ZoneType::Graveyard));
    assert_eq!(hand(&s, 1), [a]);
}

mod fetchlands {
    //! The five allied fetchlands: `{T}`, pay 1 life, sacrifice: search for either printed
    //! land type, then shuffle (CR 602.2, 119.4, 701.23, 701.24).
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, library_card, offered_cards, permanent_named, tapped, zone_of},
        play::{activate_first, choose, counter_stacked_ability, resolve_top, select_card, settle},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};

    /// (fetch, a land it finds, whether the found land enters tapped, a land it must not offer)
    const FETCHES: [(&str, &str, bool, &str); 5] = [
        ("Bloodstained Mire", "Badlands", false, "Savannah"),
        ("Flooded Strand", "Meticulous Archive", true, "Badlands"),
        ("Polluted Delta", "Underground Sea", false, "Plateau"),
        ("Windswept Heath", "Savannah", false, "Underground Sea"),
        ("Wooded Foothills", "Commercial District", true, "Scrubland"),
    ];

    #[test]
    fn fetch_a_typed_nonbasic_and_skip_the_wrong_types() {
        for (fetch, found, enters_tapped, wrong) in FETCHES {
            let mut s = five_color_setup(&[fetch, found, wrong]);
            let land = s.force_permanent_on_battlefield(0, fetch);
            let card = card_of(&s, land);
            let target = library_card(&s, 0, found);
            activate_first(&mut s, land);
            assert_eq!(s.life(0), 19, "{fetch} pays life as a cost");
            assert_eq!(
                zone_of(&s, card),
                Some(ZoneType::Graveyard),
                "{fetch} sacrificed as a cost"
            );
            resolve_top(&mut s);
            let offered = offered_cards(&s);
            assert!(offered.contains(&target), "{fetch} offers {found}");
            assert!(
                !offered.contains(&library_card(&s, 0, wrong)),
                "{fetch} skips {wrong}"
            );
            select_card(&mut s, target);
            settle(&mut s);
            let entered = permanent_named(&s, found);
            assert_eq!(
                tapped(&s, entered),
                enters_tapped,
                "{fetch} fetching {found}"
            );
        }
    }

    #[test]
    fn declining_still_shuffles_and_keeps_the_land_in_the_library() {
        let mut s = five_color_setup(&["Bloodstained Mire", "Badlands"]);
        let land = s.force_permanent_on_battlefield(0, "Bloodstained Mire");
        let card = card_of(&s, land);
        let badlands = library_card(&s, 0, "Badlands");
        let top = crate::support::inspect::library_top(&s, 0);
        let definition = s.game().state[top].definition_id;
        s.game_mut()
            .state
            .fixture_library_mut(0)
            .own
            .insert(0, definition);
        activate_first(&mut s, land);
        resolve_top(&mut s);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        assert!(s.battlefield_permanents_named(0, "Badlands").is_empty());
        assert!(
            s.game().state.fixture_library(0).is_empty(),
            "the shuffle forgets library order (CR 701.24a)"
        );
        assert_eq!(zone_of(&s, badlands), Some(ZoneType::Library));
    }

    #[test]
    fn countering_the_ability_keeps_the_life_and_the_sacrifice() {
        let mut s = five_color_setup(&["Flooded Strand", "Meticulous Archive", "Gray Ogre"]);
        let land = s.force_permanent_on_battlefield(0, "Flooded Strand");
        let card = card_of(&s, land);
        activate_first(&mut s, land);
        counter_stacked_ability(&mut s);
        assert_eq!(s.life(0), 19);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        assert!(s
            .battlefield_permanents_named(0, "Meticulous Archive")
            .is_empty());
    }

    const FETCH_TYPES: [(&str, [&str; 2]); 5] = [
        ("Bloodstained Mire", ["Swamp", "Mountain"]),
        ("Flooded Strand", ["Plains", "Island"]),
        ("Polluted Delta", ["Island", "Swamp"]),
        ("Windswept Heath", ["Forest", "Plains"]),
        ("Wooded Foothills", ["Mountain", "Forest"]),
    ];

    /// Each basic matches just one type or neither (CR 701.23a).
    #[test]
    fn find_a_land_of_only_either_type_and_nothing_else() {
        use std::collections::BTreeSet;
        for (fetch, types) in FETCH_TYPES {
            let mut s = five_color_setup(&[fetch]);
            let land = s.force_permanent_on_battlefield(0, fetch);
            activate_first(&mut s, land);
            resolve_top(&mut s);
            let names: BTreeSet<_> = offered_cards(&s)
                .iter()
                .map(|&o| s.game().state[o].name.as_str())
                .collect();
            assert_eq!(names, BTreeSet::from(types), "{fetch}");
        }
    }

    /// Every nonbasic land in `lands` that has a type the fetch names is offered, whatever set it
    /// comes from, and no other is.
    fn assert_fetch_offers_by_land_type(fetch: &str, types: [&str; 2], lands: &[&str]) {
        let mut names = vec![fetch];
        names.extend_from_slice(lands);
        let mut s = five_color_setup(&names);
        let land = s.force_permanent_on_battlefield(0, fetch);
        activate_first(&mut s, land);
        resolve_top(&mut s);
        let offered = offered_cards(&s);
        let state = &s.game().state;
        let mut found = false;
        for &name in lands {
            let candidate = library_card(&s, 0, name);
            let matches = state[candidate]
                .subtypes
                .iter()
                .any(|t| types.contains(&t.as_str()));
            found |= matches;
            assert_eq!(offered.contains(&candidate), matches, "{fetch} and {name}");
        }
        assert!(found, "{fetch} finds at least one of {lands:?}");
    }

    const ZEN_FETCHES: [(&str, [&str; 2]); 5] = [
        ("Arid Mesa", ["Mountain", "Plains"]),
        ("Marsh Flats", ["Plains", "Swamp"]),
        ("Misty Rainforest", ["Forest", "Island"]),
        ("Scalding Tarn", ["Island", "Mountain"]),
        ("Verdant Catacombs", ["Swamp", "Forest"]),
    ];

    /// Zendikar fetches find the new original duals, surveil lands and triomes by land type.
    #[test]
    fn zendikar_fetches_find_the_new_typed_lands() {
        let lands = [
            "Badlands",
            "Bayou",
            "Plateau",
            "Savannah",
            "Scrubland",
            "Underground Sea",
            "Commercial District",
            "Undercity Sewers",
            "Indatha Triome",
            "Ketria Triome",
            "Raugrin Triome",
            "Savai Triome",
            "Zagoth Triome",
            "Jetmir's Garden",
            "Raffine's Tower",
            "Spara's Headquarters",
            "Xander's Lounge",
            "Ziatora's Proving Ground",
        ];
        for (fetch, types) in ZEN_FETCHES {
            assert_fetch_offers_by_land_type(fetch, types, &lands);
        }
    }

    /// Onslaught fetches find the earlier shocklands, a surveil land and the triomes.
    #[test]
    fn onslaught_fetches_find_shocklands_surveil_lands_and_triomes() {
        let lands = [
            "Blood Crypt",
            "Hallowed Fountain",
            "Undercity Sewers",
            "Meticulous Archive",
            "Indatha Triome",
            "Spara's Headquarters",
        ];
        for (fetch, types) in FETCH_TYPES {
            assert_fetch_offers_by_land_type(fetch, types, &lands);
        }
    }

    /// Paying 1 life needs 1 life (CR 119.4): at 0 life (kept alive by Herald of Eternal Dawn) the
    /// fetch is not offered; at 1 life it is, and the player stays at 0.
    #[test]
    fn paying_life_needs_the_life_to_pay() {
        use crate::support::play::offers_ability;
        let mut s = five_color_setup(&["Bloodstained Mire", "Herald of Eternal Dawn"]);
        s.force_permanent_on_battlefield(0, "Herald of Eternal Dawn");
        let land = s.force_permanent_on_battlefield(0, "Bloodstained Mire");
        s.game_mut().state.players[0].life = 0;
        assert!(!offers_ability(&mut s, land, 0), "no life to pay at 0");
        s.game_mut().state.players[0].life = 1;
        assert!(offers_ability(&mut s, land, 0), "1 life pays 1 life");
        activate_first(&mut s, land);
        assert_eq!(s.life(0), 0);
        assert!(
            !s.game().is_game_over(),
            "Herald keeps its controller in the game"
        );
    }

    /// Without it, paying the last life loses the game as state-based actions run (CR 704.5a).
    #[test]
    fn paying_the_last_life_loses_the_game() {
        let mut s = five_color_setup(&["Bloodstained Mire"]);
        let land = s.force_permanent_on_battlefield(0, "Bloodstained Mire");
        s.game_mut().state.players[0].life = 1;
        activate_first(&mut s, land);
        settle(&mut s);
        s.assert_game_over();
        s.assert_winner(1);
    }

    /// The search is private: only the searching player is offered the library cards.
    #[test]
    fn the_search_choice_is_visible_only_to_the_searcher() {
        use managym::{
            agent::{action::ActionType, observation::Observation},
            state::game_object::PlayerId,
        };
        let mut s = five_color_setup(&["Flooded Strand", "Meticulous Archive"]);
        let land = s.force_permanent_on_battlefield(0, "Flooded Strand");
        activate_first(&mut s, land);
        resolve_top(&mut s);
        let offered = offered_cards(&s).len();
        assert!(offered > 0);
        let searcher = Observation::for_player(s.game(), PlayerId(0));
        let selects = searcher
            .action_space
            .actions
            .iter()
            .filter(|a| a.action_type == ActionType::SelectCard)
            .count();
        assert_eq!(selects, offered);
        let opponent = Observation::for_player(s.game(), PlayerId(1));
        assert!(opponent.action_space.actions.is_empty());
        assert!(opponent
            .opponent_cards
            .iter()
            .all(|c| { c.characteristics.name != "Meticulous Archive" }));
    }
}

/// Chain of Smog: the target discards two, then (as the controller of the
/// copy) copies it back at the caster, who may copy it again; a target with
/// fewer than two cards still gets the copy offer.
#[test]
fn chain_of_smog_volleys_between_players_and_offers_the_copy_with_an_empty_hand() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{hand, zone_of},
        play::{cast, choose_mode, resolve_top, select_card},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Chain of Smog", "Gray Ogre", "Savannah Lions", "Island"]);
    let theirs: Vec<_> = ["Gray Ogre", "Savannah Lions"]
        .iter()
        .map(|name| force_new_card_in_hand(&mut s, 1, name))
        .collect();
    force_new_card_in_hand(&mut s, 0, "Island");
    cast(&mut s, "Chain of Smog");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    while s.action_space().kind == managym::agent::action::ActionSpaceKind::Modal {
        s.step_action(0); // spend the pool for the generic part
    }
    resolve_top(&mut s);
    // Two cards in hand, discard two: no choice to make.
    for &card in &theirs {
        if zone_of(&s, card) == Some(ZoneType::Hand) {
            select_card(&mut s, card);
        }
    }
    // The opponent copies it, aiming it back at the caster.
    choose_mode(&mut s, 0);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    resolve_top(&mut s);
    assert_eq!(
        s.action_space().player,
        Some(PlayerId(0)),
        "the caster discards"
    );
    assert_eq!(hand(&s, 1).len(), 0);
    // The caster has one card (Island, plus perhaps others): discard to empty.
    for card in hand(&s, 0).into_iter().take(2) {
        if s.action_space().player == Some(PlayerId(0)) {
            select_card(&mut s, card);
        }
    }
    // The caster, with an empty hand, may still copy it back at the opponent.
    choose_mode(&mut s, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    resolve_top(&mut s);
    // The opponent's hand is empty: nothing to discard, yet the copy is offered.
    choose_mode(&mut s, 1);
    crate::support::play::settle(&mut s);
    assert!(s.game().state.stack_objects.is_empty());
}
