use managym::{
    state::{card::Keyword, game_object::PlayerId, player::StartingCommandCard, zone::ZoneType},
    Game, PlayerConfig,
};

#[test]
fn hidden_agendas_are_physical_cards_that_stay_in_command() {
    let agendas = [
        ("cns.bragos_favor", "Brago's Favor"),
        ("cns.immediate_action", "Immediate Action"),
        ("cns.muzzios_preparations", "Muzzio's Preparations"),
        ("cns.unexpected_potential", "Unexpected Potential"),
    ];
    let seat = |name| PlayerConfig::new(name, [("Mountain".into(), 10)].into());
    let owner = seat("first").with_command(
        agendas
            .map(|(key, _)| StartingCommandCard {
                key: key.into(),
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
    for (id, (_, name)) in objects.into_iter().zip(agendas) {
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
            "cns.bragos_favor",
            "cns.unexpected_potential",
            "cns.immediate_action",
            "cns.muzzios_preparations",
            "cns.muzzios_preparations",
        ]
        .map(|key| StartingCommandCard {
            key: key.into(),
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
