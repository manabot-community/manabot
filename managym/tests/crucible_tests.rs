use managym::{
    agent::{heuristic::Heuristic, GameSnapshot},
    crucible::{BasicLand::*, CrucibleFight, CrucibleFightResult, CrucibleSeatBuild},
    state::{game_object::PlayerId, zone::ZoneType},
    Env, Game, PlayerConfig,
};

fn fight() -> CrucibleFight {
    CrucibleFight {
        stage: 3,
        builds: [
            CrucibleSeatBuild {
                hand: ["Bonecrusher Giant", "Lightning Bolt", "Boros Charm"]
                    .map(String::from)
                    .into(),
                basics: [Mountain, Mountain, Plains],
                sideboard: vec!["Living Wish".into()],
                treasures: 2,
                poison: 3,
            },
            CrucibleSeatBuild {
                hand: ["Mantis Rider", "Voice of Victory", "Mother of Runes"]
                    .map(String::from)
                    .into(),
                basics: [Plains, Island, Mountain],
                sideboard: vec!["Counterspell".into()],
                treasures: 0,
                poison: 0,
            },
        ],
    }
}

#[test]
fn pinned_oracle_ids_and_printed_names_resolve_to_the_same_250_cards() {
    let pinned = include_str!("../../.lf/wave/coverage/targets/crucible.tsv");
    assert_eq!(pinned, include_str!("../src/crucible/pool.tsv"));
    let mut fight = fight();
    let (ids, names): (Vec<_>, Vec<_>) = pinned
        .lines()
        .skip(1)
        .map(|line| {
            let (id, name) = line.split_once("\t1\t").unwrap();
            (id.to_owned(), name.to_owned())
        })
        .unzip();
    assert_eq!(ids.len(), 250);
    let mut setup = |mut pool: Vec<String>| {
        fight.builds[0].sideboard = pool.split_off(3);
        fight.builds[0].hand = pool;
        fight.setup().unwrap()
    };
    let resolved = setup(ids);
    assert_eq!(resolved, setup(names));
    Env::new(7, true, false).reset(resolved).unwrap();
}

#[test]
fn rejects_invalid_builds_before_dealing() {
    for bad in ["Bonecrusher Giant // Stomp", "Black Lotus", ""] {
        let mut f = fight();
        f.builds[0].sideboard.push(bad.into());
        assert!(f.setup().is_err(), "{bad}");
    }
    let mut f = fight();
    f.stage = 4;
    assert!(f.setup().is_err());
    f.stage = 3;
    f.builds[1].poison = 10;
    assert!(f.setup().is_err());
}

#[test]
fn fixed_deal_is_private_and_replays_through_empty_draws() {
    let f = fight();
    let game = Game::new(f.setup().unwrap(), 7, true);
    assert_eq!(game.maximum_hand_size(PlayerId(0)), Some(3));
    let mut env = Env::new(7, true, false);
    env.reset(f.setup().unwrap()).unwrap();
    assert!(CrucibleFightResult::read(&env).is_none());
    for (seat, build) in f.builds.iter().enumerate() {
        let board = env.observation_for_player(seat).unwrap();
        assert!(board.decklists_closed);
        assert_eq!(board.turn.turn_number, 1);
        assert_eq!(board.agent.life, 10);
        assert_eq!(board.agent.zone_counts[ZoneType::Library as usize], 0);
        assert_eq!(
            board.agent_permanents.len(),
            3 + usize::from(build.treasures)
        );
        assert_eq!(board.agent_sideboard[0].name, build.sideboard[0]);
        assert!(!board
            .opponent_cards
            .iter()
            .any(|c| c.zone == ZoneType::Hand));
        for name in &build.hand {
            assert!(board
                .agent_cards
                .iter()
                .any(|c| c.zone == ZoneType::Hand && &c.characteristics.name == name));
        }
    }
    play(&mut env);
    let result = CrucibleFightResult::read(&env).unwrap();
    assert_eq!(result.final_poison, [3, 0]);
    assert!(result.loss_reasons.contains(&Some("life_total")));
    let json = env.snapshot().unwrap().to_replay_json().unwrap();
    assert_eq!(
        GameSnapshot::from_replay_json(&json)
            .unwrap()
            .state_digest(),
        env.state_digest().unwrap()
    );
}

fn play(env: &mut Env) {
    let mut bots = [Heuristic::default(), Heuristic::default()];
    for _ in 0..256 {
        if env.is_game_over() {
            return;
        }
        let seat = env.current_agent_index().unwrap();
        let action = bots[seat]
            .select_action(&env.decision_view(seat).unwrap(), None)
            .unwrap();
        env.step(action as i64).unwrap();
    }
    panic!("no terminal result in 256 decisions");
}

#[test]
fn ordinary_game_keeps_mulligans_and_loses_on_empty_draw() {
    let mut env = Env::new(7, true, false);
    let players = ["first", "second"]
        .map(|name| PlayerConfig::new(name, [("Plains".into(), 7)].into()))
        .to_vec();
    env.reset(players).unwrap();
    let board = env.observation_for_player(0).unwrap();
    assert_eq!(board.turn.turn_number, 0);
    assert_eq!(board.agent.life, 20);
    env.step(0).unwrap();
    env.step(0).unwrap();
    play(&mut env);
    assert_eq!(env.winner_index(), Some(0));
    assert!(CrucibleFightResult::read(&env).is_none());
    let json = env.snapshot().unwrap().to_replay_json().unwrap();
    assert!(!json.contains("\"format\""));
    assert_eq!(
        GameSnapshot::from_replay_json(&json)
            .unwrap()
            .to_replay_json()
            .unwrap(),
        json
    );
}

#[test]
fn companion_selection_precedes_fixed_deal_and_the_other_seats_leyline() {
    for seat in 0..2 {
        let mut f = fight();
        f.builds[0].sideboard = vec!["Jegantha, the Wellspring".into()];
        f.builds[1].hand[0] = "Leyline of Anticipation".into();
        f.builds.swap(0, seat);
        let mut env = Env::new(7, true, false);
        env.reset(f.setup().unwrap()).unwrap();
        assert_eq!(env.current_agent_index(), Some(seat));
        let before = env.decision_view(seat).unwrap();
        assert_eq!(before.board.agent.zone_counts[ZoneType::Hand as usize], 0);
        assert_eq!(before.offers.len(), 2);
        env.step(0).unwrap();
        assert_eq!(env.current_agent_index(), Some(1 - seat));
        let after = env.decision_view(1 - seat).unwrap();
        assert!(after.board.opponent.companion.is_some());
        assert_eq!(after.board.agent.zone_counts[ZoneType::Hand as usize], 3);
        assert_eq!(after.offers.len(), 2);
        env.step(0).unwrap();
        let board = env.observation_for_player(1 - seat).unwrap();
        assert_eq!(board.agent.zone_counts[ZoneType::Hand as usize], 2);
        assert_eq!(board.agent_permanents.len(), 4);
        assert_eq!(board.turn.turn_number, 1);
    }
}
