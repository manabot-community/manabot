use managym::{
    state::{card::Keyword, game_object::PlayerId, player::StartingCommandCard, zone::ZoneType},
    Game, PlayerConfig,
};

#[test]
fn hidden_agendas_are_physical_cards_that_stay_in_command() {
    let agendas = [
        "Brago's Favor",
        "Immediate Action",
        "Muzzio's Preparations",
        "Unexpected Potential",
    ];
    let seat = |name| PlayerConfig::new(name, [("Mountain".into(), 10)].into());
    let owner = seat("first").with_command(
        agendas
            .map(|name| StartingCommandCard {
                name: name.into(),
                chosen_name: Some("Gray Ogre".into()),
                face_down: true,
            })
            .into(),
    );
    let mut game = Game::new(vec![owner, seat("second")], 7, false);
    let objects: Vec<_> = game
        .state
        .zones
        .zone_objects(ZoneType::Command, PlayerId(0))
        .iter()
        .copied()
        .collect();
    assert_eq!(objects.len(), agendas.len());
    assert_eq!(
        game.state.zones.size(ZoneType::Library, PlayerId(0))
            + game.state.zones.size(ZoneType::Hand, PlayerId(0)),
        10
    );
    assert_eq!(game.state.zones.size(ZoneType::Command, PlayerId(1)), 0);
    for (id, name) in objects.into_iter().zip(agendas) {
        let card = game.state.objects.card_id(id).unwrap();
        assert_eq!(game.state.object_of(card), id);
        assert_eq!(game.state[id].owner, PlayerId(0));
        assert!(game.state[id].is_face_down());
        assert!(game.state[id].name.is_empty());
        let printed = game.state[id].retained_base().1;
        assert_eq!(printed.name, name);
        assert!(printed.keywords.has(Keyword::HiddenAgenda));
        assert!(printed.types.is_conspiracy());
        assert!(!printed.types.is_castable());
        assert_eq!(printed.color_bits(), 0);
        assert!(printed.mana_cost.is_none());
        assert!(!printed.types.is_permanent());
        for zone in [ZoneType::Hand, ZoneType::Battlefield, ZoneType::Exile] {
            game.move_object(id, zone);
            assert_eq!(game.state.zones.zone_of(id), Some(ZoneType::Command));
        }
    }
}

#[test]
fn conspiracies_are_neither_deck_entries_nor_recorded_type_choices() {
    use managym::state::card::{CardType, ValueChoiceKind};

    for kind in [
        ValueChoiceKind::CardType,
        ValueChoiceKind::NoncreatureCardType,
    ] {
        assert!(!kind.card_types().contains(&CardType::Conspiracy));
    }
    let plains = || PlayerConfig::new("first", [("Plains".into(), 60)].into());
    let submit = |player: PlayerConfig| {
        managym::Env::new(7, true, false).reset(vec![
            player.submit_to_world(),
            PlayerConfig::new("second", [("Island".into(), 60)].into()),
        ])
    };
    submit(plains()).unwrap();
    for player in [
        PlayerConfig::new(
            "first",
            [("Plains".into(), 59), ("Immediate Action".into(), 1)].into(),
        ),
        plains().with_sideboard([("Immediate Action".into(), 1)].into()),
    ] {
        assert!(submit(player).is_err());
    }
}

#[test]
fn named_spells_and_creatures_only_benefit_from_matching_face_up_agendas() {
    use crate::support::{
        game::{deck, move_to_hand, Scenario},
        inspect::{counters, keywords, permanent_named},
        play::{cast_card, castable_with_pool, settle},
    };
    use managym::flow::turn::StepKind;

    for (chosen, face_down, applies) in [
        ("Gray Ogre", false, true),
        ("Bonecrusher Giant", false, false),
        ("Gray Ogre", true, false),
    ] {
        let command = [
            "Brago's Favor",
            "Unexpected Potential",
            "Immediate Action",
            "Muzzio's Preparations",
            "Muzzio's Preparations",
        ]
        .map(|name| StartingCommandCard {
            name: name.into(),
            chosen_name: Some(chosen.into()),
            face_down,
        });
        let first = PlayerConfig::new("first", deck(&[("Gray Ogre", 12), ("Island", 12)]))
            .with_command(command.into());
        let second = PlayerConfig::new("second", deck(&[("Island", 24)]));
        let mut s = Scenario::opening_with_players([first, second], 7);
        s.keep_opening_hands();
        s.advance_to_active_step(0, StepKind::Main);
        let ogre = move_to_hand(&mut s, "Gray Ogre");
        assert!(castable_with_pool(&mut s, "2R", ogre));
        assert_eq!(castable_with_pool(&mut s, "1R", ogre), applies);
        assert_eq!(castable_with_pool(&mut s, "UUU", ogre), applies);
        assert_eq!(castable_with_pool(&mut s, "UU", ogre), applies);
        assert!(!castable_with_pool(&mut s, "U", ogre));

        s.set_player_mana_pool(0, if applies { "UU" } else { "2R" });
        cast_card(&mut s, ogre);
        settle(&mut s);
        let creature = permanent_named(&s, "Gray Ogre");
        assert_eq!(keywords(&s, creature).has(Keyword::Haste), applies);
        assert_eq!(counters(&s, creature), if applies { 2 } else { 0 });
    }
}

#[test]
fn secret_names_belong_to_each_card_and_are_revealed_without_using_the_stack() {
    use managym::{agent::decision_surface::PublicCommitment, state::permanent::ValueChoice};

    let seat = |name| PlayerConfig::new(name, [("Plains".into(), 7)].into());
    let setup = |names: [&str; 2]| {
        let cards = names.map(|name| StartingCommandCard {
            name: "Immediate Action".into(),
            chosen_name: Some(name.into()),
            face_down: true,
        });
        vec![seat("first").with_command(cards.into()), seat("second")]
    };
    let mut env = managym::Env::new(7, true, false);
    assert!(env.reset(setup(["Goblin Token", "Plains"])).is_err());
    let mut bluff = setup(["Mountain", "Plains"]);
    bluff[0].command[0].name = "Mountain".into();
    assert!(env.reset(bluff).is_err());

    for names in [["Mountain", "Plains"], ["Island", "Forest"]] {
        env.reset(setup(names)).unwrap();
        let other = env.observation_for_player(1).unwrap();
        assert_eq!(other.opponent.zone_counts[ZoneType::Command as usize], 2);
        assert!(!other
            .opponent_cards
            .iter()
            .any(|c| c.zone == ZoneType::Command));
        let owner = env.observation_for_player(0).unwrap();
        let own: Vec<_> = owner
            .agent_cards
            .iter()
            .filter(|c| c.zone == ZoneType::Command)
            .collect();
        assert_eq!(own.len(), 2);
        for (card, name) in own.iter().zip(names) {
            assert!(card.face_down);
            assert_eq!(card.chosen, Some(ValueChoice::CardName(name.into())));
        }
        env.step(0).unwrap();
        env.step(0).unwrap();
        let label = format!("Turn Immediate Action ({}) face up", names[1]);
        let reveal = env
            .semantic_decision_frame()
            .unwrap()
            .offers
            .iter()
            .position(|o| o.label == label)
            .unwrap();
        env.step(reveal as i64).unwrap();
        let public = env.observation_for_player(1).unwrap();
        assert!(public.stack_objects.is_empty());
        let visible: Vec<_> = public
            .opponent_cards
            .iter()
            .filter(|c| c.zone == ZoneType::Command)
            .collect();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].characteristics.name, "Immediate Action");
        assert_eq!(
            visible[0].chosen,
            Some(ValueChoice::CardName(names[1].into()))
        );
        // Seven cards leave the next draw empty. Keep the first agenda hidden.
        for _ in 0..64 {
            if env.is_game_over() {
                break;
            }
            let pass = env
                .semantic_decision_frame()
                .unwrap()
                .offers
                .iter()
                .position(|o| o.public_commitment == Some(PublicCommitment::PassPriority))
                .unwrap();
            env.step(pass as i64).unwrap();
        }
        assert!(env.is_game_over());
        let end = env.observation_for_player(1).unwrap();
        let remaining = end
            .opponent_cards
            .iter()
            .find(|c| c.zone == ZoneType::Command && c.face_down)
            .unwrap();
        assert_eq!(
            remaining.chosen,
            Some(ValueChoice::CardName(names[0].into()))
        );
    }
}

#[test]
fn bragos_favor_reduces_overload_and_kicker_but_preserves_colored_mana() {
    use crate::support::{
        game::{deck, move_to_hand, Scenario},
        inspect::top_spell,
        play::{cast_card, castable_with_pool, choose},
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{game_object::Target, player::ManaPayment},
    };

    let names = ["Cyclonic Rift", "Burst Lightning"];
    let command = names.map(|name| StartingCommandCard {
        name: "Brago's Favor".into(),
        chosen_name: Some(name.into()),
        face_down: false,
    });
    let first = PlayerConfig::new("first", deck(&[(names[0], 12), (names[1], 12)]))
        .with_command(command.into());
    let second = PlayerConfig::new("second", deck(&[("Island", 24)]));
    let mut s = Scenario::opening_with_players([first, second], 7);
    s.keep_opening_hands();
    s.advance_to_active_step(0, StepKind::Main);
    // With no legal target, only the {6}{U} overload profile is available.
    let rift = move_to_hand(&mut s, names[0]);
    assert!(!castable_with_pool(&mut s, "4U", rift));
    assert!(!castable_with_pool(&mut s, "6", rift));
    assert!(castable_with_pool(&mut s, "5U", rift));

    let burst = move_to_hand(&mut s, names[1]);
    assert!(!castable_with_pool(&mut s, "1", burst));
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "3R");
    cast_card(&mut s, burst);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let spell = top_spell(&s);
    assert!(spell.announced_costs.was_kicked());
    assert_eq!(spell.spent.total(), 4);
}
