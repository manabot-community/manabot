use crate::support::{
    game::{five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard},
    inspect::{card_of, now, zone_of},
    play::{cast_card, castable, settle},
};
use managym::state::{
    game_object::{PlayerId, Target},
    zone::ZoneType,
};

#[test]
fn lava_dart_flashback_sacrifices_a_mountain_and_exiles_on_stack_departure() {
    for countered in [false, true] {
        let mut s = five_color_unfunded_setup(&["Lava Dart", "Mountain", "Counterspell"]);
        let dart = plant_in_graveyard(&mut s, 0, "Lava Dart");
        assert!(!castable(&mut s, dart));
        let mountain = s.force_permanent_on_battlefield(0, "Mountain");
        let land = card_of(&s, mountain);
        cast_card(&mut s, dart);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        crate::support::play::choose(&mut s, |action| {
            matches!(action, managym::agent::action::Action::SelectCard { .. })
        });
        assert_eq!(zone_of(&s, land), Some(ZoneType::Graveyard));
        assert_eq!(s.game().state[now(&s, dart)].mana_value_with_x(0), 1);
        if countered {
            let counter = force_new_card_in_hand(&mut s, 0, "Counterspell");
            s.set_player_mana_pool(0, "UU");
            cast_card(&mut s, counter);
            assert!(s.choose_target(Target::StackSpell(now(&s, dart))));
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, dart)), Some(ZoneType::Exile));
        assert_eq!(s.life(1), if countered { 20 } else { 19 });
    }
}

#[test]
fn lava_dart_flashback_includes_a_tax_without_changing_mana_value() {
    let mut s = five_color_unfunded_setup(&["Lava Dart", "Thalia, Guardian of Thraben"]);
    let dart = plant_in_graveyard(&mut s, 0, "Lava Dart");
    let mountain = s.force_permanent_on_battlefield(0, "Mountain");
    let land = card_of(&s, mountain);
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    assert!(
        castable(&mut s, dart),
        "the Mountain can make mana before it is sacrificed"
    );
    s.allow_priority_floats();
    crate::support::play::tap_for_mana(&mut s, mountain);
    s.set_player_mana_pool(0, "");
    assert!(
        !castable(&mut s, dart),
        "a tapped Mountain cannot fund the tax"
    );
    s.set_player_mana_pool(0, "1");
    cast_card(&mut s, dart);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    crate::support::play::select_card(&mut s, land);
    assert_eq!(crate::support::inspect::top_spell(&s).spent.total(), 1);
    assert_eq!(s.game().state[now(&s, dart)].mana_value_with_x(0), 1);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, dart)), Some(ZoneType::Exile));
}

mod wishes {
    use crate::support::{
        game::{deck, force_new_card_in_hand, Scenario},
        inspect::{hand, offered_cards, zone_of},
        play::{cast_card, choose, resolve_top, select_card, settle},
    };
    use managym::{
        agent::{action::Action, observation::Observation},
        flow::turn::StepKind,
        state::{
            game_object::PlayerId,
            player::{DecklistDisclosure, ManaPayment},
            zone::ZoneType,
        },
    };

    /// Casts `wish` for player 0 with `sideboard` outside the game; stops at the selection.
    fn cast_wish(wish: &str, pool: &str, sideboard: &[(&str, usize)]) -> Scenario {
        let mut s = Scenario::with_sideboards(
            deck(&[("Island", 35), (wish, 4)]),
            deck(&[("Island", 40)]),
            deck(sideboard),
            deck(&[]),
            71,
        );
        s.game_mut().state.disclosure = DecklistDisclosure::Closed;
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, pool);
        let spell = force_new_card_in_hand(&mut s, 0, wish);
        cast_card(&mut s, spell);
        resolve_top(&mut s);
        s
    }

    fn offered_names(s: &Scenario) -> Vec<String> {
        let mut names: Vec<_> = offered_cards(s)
            .into_iter()
            .map(|card| s.game().state[card].name.clone())
            .collect();
        names.sort();
        names
    }

    fn exiled(s: &Scenario, wish: &str) -> bool {
        crate::support::inspect::zone_of(s, wish_object(s, wish)) == Some(ZoneType::Exile)
    }

    fn wish_object(s: &Scenario, wish: &str) -> managym::state::game_object::ObjectId {
        s.game()
            .state
            .zones
            .zone_objects(ZoneType::Exile, PlayerId(0))
            .iter()
            .copied()
            .find(|&card| s.game().state[card].name == wish)
            .unwrap_or_else(|| panic!("{wish} is not in exile"))
    }

    #[test]
    fn cunning_wish_offers_only_outside_game_instants_and_exiles_itself() {
        let mut s = cast_wish(
            "Cunning Wish",
            "2U",
            &[("Opt", 1), ("Gray Ogre", 1), ("Bear Cub", 1)],
        );
        assert_eq!(offered_names(&s), ["Opt"]);
        assert!(Observation::for_player(s.game(), PlayerId(1))
            .agent_sideboard
            .is_empty());
        let opt = offered_cards(&s)[0];
        select_card(&mut s, opt);
        settle(&mut s);
        assert_eq!(zone_of(&s, opt), Some(ZoneType::Hand));
        assert!(hand(&s, 0)
            .iter()
            .any(|&card| s.game().state[card].name == "Opt"));
        assert!(exiled(&s, "Cunning Wish"));
    }

    #[test]
    fn declining_a_wish_still_exiles_it() {
        let mut s = cast_wish("Cunning Wish", "2U", &[("Opt", 1)]);
        choose(&mut s, |action| {
            !matches!(action, Action::SelectCard { .. })
        });
        settle(&mut s);
        assert!(hand(&s, 0)
            .iter()
            .all(|&card| s.game().state[card].name != "Opt"));
        assert!(exiled(&s, "Cunning Wish"));
    }

    #[test]
    fn living_wish_offers_creatures_and_lands_not_other_cards() {
        let mut s = cast_wish(
            "Living Wish",
            "1G",
            &[("Opt", 1), ("Gray Ogre", 1), ("Forest", 1)],
        );
        assert_eq!(offered_names(&s), ["Forest", "Gray Ogre"]);
        let forest = offered_cards(&s)
            .into_iter()
            .find(|&card| s.game().state[card].name == "Forest")
            .unwrap();
        select_card(&mut s, forest);
        settle(&mut s);
        assert_eq!(zone_of(&s, forest), Some(ZoneType::Hand));
        assert!(exiled(&s, "Living Wish"));
    }

    #[test]
    fn living_wish_removes_the_fetched_card_from_the_sideboard_in_both_views() {
        let mut s = cast_wish("Living Wish", "1G", &[("Gray Ogre", 1)]);
        let ogre = offered_cards(&s)[0];
        select_card(&mut s, ogre);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
        assert!(Observation::for_player(s.game(), PlayerId(0))
            .agent_sideboard
            .is_empty());
        for player in [PlayerId(0), PlayerId(1)] {
            assert!(Observation::for_player(s.game(), player).validate());
        }
    }

    #[test]
    fn a_wish_with_no_matching_sideboard_card_still_exiles_itself() {
        let mut s = Scenario::with_sideboards(
            deck(&[("Island", 35), ("Cunning Wish", 4)]),
            deck(&[("Island", 40)]),
            deck(&[("Gray Ogre", 1)]),
            deck(&[]),
            71,
        );
        s.game_mut().state.disclosure = DecklistDisclosure::Closed;
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "2U");
        let spell = force_new_card_in_hand(&mut s, 0, "Cunning Wish");
        cast_card(&mut s, spell);
        resolve_top(&mut s);
        settle(&mut s);
        assert!(exiled(&s, "Cunning Wish"));
        assert!(hand(&s, 0)
            .iter()
            .all(|&card| s.game().state[card].name != "Gray Ogre"));
    }

    /// CR 103.2b + CR 400.11: a revealed companion is an outside-game card, so
    /// Living Wish fetches it, and the fetch retires the {3} special action.
    #[test]
    fn living_wish_fetches_a_revealed_companion_and_retires_the_special_action() {
        let mut s = Scenario::opening_with_sideboards(
            deck(&[("Forest", 36), ("Living Wish", 4)]),
            deck(&[("Island", 40)]),
            deck(&[("Kaheera, the Orphanguard", 1), ("Gray Ogre", 1)]),
            deck(&[]),
            71,
        );
        s.game_mut().state.disclosure = DecklistDisclosure::Closed;
        choose(&mut s, |action| matches!(action, Action::SelectCard { .. }));
        s.keep_opening_hands();
        let declared = s.game().state.players[0].companion.unwrap();
        assert!(
            Observation::for_player(s.game(), PlayerId(1))
                .opponent
                .companion
                .unwrap()
                .available
        );

        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "1G");
        let spell = force_new_card_in_hand(&mut s, 0, "Living Wish");
        cast_card(&mut s, spell);
        resolve_top(&mut s);
        assert_eq!(offered_names(&s), ["Gray Ogre", "Kaheera, the Orphanguard"]);
        let kaheera = offered_cards(&s)
            .into_iter()
            .find(|&card| s.game().state[card].name == "Kaheera, the Orphanguard")
            .unwrap();
        select_card(&mut s, kaheera);
        settle(&mut s);

        assert_eq!(zone_of(&s, kaheera), Some(ZoneType::Hand));
        assert!(exiled(&s, "Living Wish"));
        assert_eq!(s.game().state.players[0].companion, Some(declared));
        s.set_player_mana_pool(0, "3");
        let space = s.game().action_space().unwrap();
        assert!(!space
            .actions
            .iter()
            .any(|action| matches!(action, Action::TakeCompanion { .. })));
        for viewer in [PlayerId(0), PlayerId(1)] {
            let observation = Observation::for_player(s.game(), viewer);
            assert!(observation.validate());
            let public = if viewer == PlayerId(0) {
                observation.agent.companion
            } else {
                observation.opponent.companion
            }
            .unwrap();
            assert_eq!(public.definition_id, declared.definition.0);
            assert!(!public.available);
        }
        assert!(Observation::for_player(s.game(), PlayerId(0))
            .agent_sideboard
            .iter()
            .all(|card| card.name != "Kaheera, the Orphanguard"));
        let known = s.game().known_decklist(PlayerId(1)).unwrap();
        assert_eq!(known.known_main["Kaheera, the Orphanguard"], 1);
        assert!(!known
            .known_sideboard
            .contains_key("Kaheera, the Orphanguard"));
    }

    /// A revealed companion creature is still not an instant for Cunning Wish.
    #[test]
    fn cunning_wish_does_not_offer_a_revealed_creature_companion() {
        let mut s = Scenario::opening_with_sideboards(
            deck(&[("Island", 36), ("Cunning Wish", 4)]),
            deck(&[("Island", 40)]),
            deck(&[("Kaheera, the Orphanguard", 1), ("Opt", 1)]),
            deck(&[]),
            71,
        );
        s.game_mut().state.disclosure = DecklistDisclosure::Closed;
        choose(&mut s, |action| matches!(action, Action::SelectCard { .. }));
        s.keep_opening_hands();
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "2U");
        let spell = force_new_card_in_hand(&mut s, 0, "Cunning Wish");
        cast_card(&mut s, spell);
        resolve_top(&mut s);
        assert_eq!(offered_names(&s), ["Opt"]);
    }

    /// Casts a second Living Wish after `leave` moved the first fetched Gray
    /// Ogre away from the hand; the card is no longer outside the game.
    fn second_living_wish_finds_nothing(
        leave: impl FnOnce(&mut Scenario, managym::state::game_object::ObjectId),
    ) {
        let mut s = cast_wish("Living Wish", "1G", &[("Gray Ogre", 1)]);
        let ogre = offered_cards(&s)[0];
        select_card(&mut s, ogre);
        settle(&mut s);
        let ogre = hand(&s, 0)
            .into_iter()
            .find(|&card| s.game().state[card].name == "Gray Ogre")
            .unwrap();
        leave(&mut s, ogre);
        s.set_player_mana_pool(0, "1G");
        let spell = force_new_card_in_hand(&mut s, 0, "Living Wish");
        cast_card(&mut s, spell);
        resolve_top(&mut s);
        settle(&mut s);
        assert!(offered_cards(&s).is_empty());
        assert!(hand(&s, 0)
            .iter()
            .all(|&card| s.game().state[card].name != "Gray Ogre"));
        let wishes = s
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Exile, PlayerId(0))
            .iter()
            .filter(|&&card| s.game().state[card].name == "Living Wish")
            .count();
        assert_eq!(wishes, 2);
    }

    /// CR 400.11: a fetched card that was exiled is in the game, not outside it.
    #[test]
    fn a_wish_does_not_offer_a_fetched_card_that_was_exiled() {
        second_living_wish_finds_nothing(|s, ogre| {
            crate::support::game::move_card(s, ogre, ZoneType::Exile);
        });
    }

    /// CR 702.26b + CR 400.11: a phased-out permanent is still in the game.
    #[test]
    fn a_wish_does_not_offer_a_fetched_card_that_is_phased_out() {
        second_living_wish_finds_nothing(|s, ogre| {
            let permanent = {
                let object = crate::support::game::move_card(s, ogre, ZoneType::Battlefield);
                s.game().state.permanent_of(object).unwrap()
            };
            s.game_mut().phase_out([permanent]);
            assert!(
                s.game().state.permanents[permanent]
                    .as_ref()
                    .unwrap()
                    .phased_out
            );
        });
    }

    /// CR 724.4: controlling a player gives no access to the cards that player
    /// owns outside the game.
    #[test]
    fn a_controlled_player_offers_no_outside_game_card_to_their_controller() {
        use managym::{flow::turn::PlayerControl, state::ability::PlayerControlDuration};
        let mut s = Scenario::with_sideboards(
            deck(&[("Island", 35), ("Living Wish", 4)]),
            deck(&[("Island", 40)]),
            deck(&[("Gray Ogre", 1)]),
            deck(&[]),
            71,
        );
        s.game_mut().state.disclosure = DecklistDisclosure::Closed;
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "1G");
        let spell = force_new_card_in_hand(&mut s, 0, "Living Wish");
        cast_card(&mut s, spell);
        s.game_mut().state.turn.player_controls.push(PlayerControl {
            player: PlayerId(0),
            controller: PlayerId(1),
            duration: PlayerControlDuration::NextTurn,
            active: true,
            extra_turn_after: false,
        });
        resolve_top(&mut s);
        assert!(offered_cards(&s).is_empty());
        assert!(Observation::for_player(s.game(), PlayerId(1))
            .agent_sideboard
            .is_empty());
    }
}

/// Sylvan Safekeeper's shroud stops even its controller's targeting
/// (CR 702.18a), and a spell already targeting the creature is countered on
/// resolution (CR 608.2b).
#[test]
fn sylvan_safekeeper_shroud_stops_all_targeting() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{keywords, zone_of},
        play::{activate, cast_card, resolve_top, select_cost_cards, settle},
    };
    use managym::state::{card::Keyword, game_object::Target, zone::ZoneType};
    let mut s = five_color_unfunded_setup(&["Sylvan Safekeeper", "Lightning Bolt", "Gray Ogre"]);
    let keeper = s.force_permanent_on_battlefield(0, "Sylvan Safekeeper");
    clear_summoning_sickness(&mut s, keeper);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Forest");
    s.set_player_mana_pool(0, "R");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(ogre)));
    activate(&mut s, keeper, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    select_cost_cards(&mut s);
    resolve_top(&mut s);
    assert!(keywords(&s, ogre).has(Keyword::Shroud));
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    let again = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.set_player_mana_pool(0, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, again);
    assert!(
        !s.choose_target(Target::Permanent(ogre)),
        "own spells cannot target it either"
    );
}

mod mental_note {
    use crate::support::{
        game::five_color_setup,
        play::{cast_owned, resolve_top, settle, spend_colorless},
    };
    use managym::state::zone::ZoneType;

    #[test]
    fn mills_two_then_draws_one() {
        let mut s = five_color_setup(&["Mental Note"]);
        cast_owned(&mut s, "Mental Note");
        spend_colorless(&mut s);
        let library = s.zone_size(0, ZoneType::Library);
        let hand = s.zone_size(0, ZoneType::Hand);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Library), library - 3);
        assert_eq!(
            s.zone_size(0, ZoneType::Graveyard),
            3,
            "spell plus two milled"
        );
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }
}

mod battle_screech {
    use crate::support::{
        game::{move_to_hand, response_priority_setup},
        inspect::{now, permanent, zone_of},
        play::{cast_card, castable, resolve_top, select_card},
    };
    use managym::state::zone::ZoneType;

    /// Flashback taps three untapped white creatures, including the Birds
    /// the front half just made while summoning sick; a red creature does
    /// not count.
    #[test]
    fn flashback_taps_three_white_creatures_including_new_birds() {
        let mut s = response_priority_setup(&["Battle Screech", "Gray Ogre", "Savannah Lions"]);
        let screech = move_to_hand(&mut s, "Battle Screech");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "CCWW");
        cast_card(&mut s, screech);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, screech), Some(ZoneType::Graveyard));
        let birds = s.battlefield_permanents_named(0, "Bird Token");
        assert_eq!(birds.len(), 2);
        let screech = now(&s, screech);

        s.set_player_mana_pool(0, "");
        assert!(
            !castable(&mut s, screech),
            "two white Birds and a red Ogre are not three white creatures"
        );
        let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
        assert!(castable(&mut s, screech));
        s.game_mut().skip_trivial = false;
        cast_card(&mut s, screech);
        for helper in [birds[0], birds[1], lions] {
            let object = s.game().permanent_object(helper).unwrap();
            select_card(&mut s, object);
        }
        assert!([birds[0], birds[1], lions]
            .iter()
            .all(|&p| permanent(&s, p).tapped));
        assert!(!permanent(&s, ogre).tapped);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, screech), Some(ZoneType::Exile));
        assert_eq!(s.battlefield_permanents_named(0, "Bird Token").len(), 4);
    }
}
