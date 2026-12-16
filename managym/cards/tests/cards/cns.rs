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
