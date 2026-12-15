use managym::{
    agent::{
        decision_surface::{DecisionOption, DecisionVerb, PublicCommitment as Commit},
        heuristic::Heuristic,
        GameSnapshot,
    },
    pitfight::{self, BasicLand::*, UpgradeKind},
    state::{game_object::PlayerId, zone::ZoneType},
    Env, Game, PlayerConfig,
};

fn fight() -> pitfight::Fight {
    pitfight::Fight {
        stage: 3,
        builds: [
            pitfight::SeatBuild {
                hand: ["Bonecrusher Giant", "Lightning Bolt", "Boros Charm"]
                    .map(String::from)
                    .into(),
                basics: [Mountain, Mountain, Plains],
                sideboard: vec!["Living Wish".into()],
                treasures: 2,
                poison: 3,
                upgrades: vec![],
            },
            pitfight::SeatBuild {
                hand: ["Mantis Rider", "Voice of Victory", "Mother of Runes"]
                    .map(String::from)
                    .into(),
                basics: [Plains, Island, Mountain],
                sideboard: vec!["Counterspell".into()],
                treasures: 0,
                poison: 0,
                upgrades: vec![],
            },
        ],
    }
}

#[test]
fn pinned_oracle_ids_and_printed_names_resolve_to_the_same_250_cards() {
    let pinned = include_str!("../../.lf/wave/coverage/targets/crucible.tsv");
    assert_eq!(pinned, include_str!("../src/pitfight/pool.tsv"));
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
    let mut f = fight();
    f.stage = 2;
    assert_eq!(
        f.setup().unwrap_err().to_string(),
        "Pitfight stage must be 3 through 7"
    );

    for (entry, expected) in [
        (
            "Bonecrusher Giant // Stomp",
            "duplicate card for seat 0: Bonecrusher Giant",
        ),
        ("Black Lotus", "unknown Pitfight card: Black Lotus"),
        ("", "unknown Pitfight card: "),
    ] {
        let mut f = fight();
        f.builds[0].sideboard.push(entry.into());
        assert_eq!(f.setup().unwrap_err().to_string(), expected);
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
    let mut env = start(&f);
    assert!(pitfight::FightResult::read(&env).is_none());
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
    let result = pitfight::FightResult::read(&env).unwrap();
    assert_eq!(result.final_poison, [3, 0]);
    assert!(result.loss_reasons.contains(&Some("life_total")));
    replay(&env);
}

fn start(fight: &pitfight::Fight) -> Env {
    let mut env = Env::new(7, true, false);
    env.reset(fight.setup().unwrap()).unwrap();
    env
}

fn replay(env: &Env) -> GameSnapshot {
    let json = env.snapshot().unwrap().to_replay_json().unwrap();
    let snapshot = GameSnapshot::from_replay_json(&json).unwrap();
    assert_eq!(snapshot.state_digest(), env.state_digest().unwrap());
    snapshot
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
    assert!(pitfight::FightResult::read(&env).is_none());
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
        let mut env = start(&f);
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

#[test]
fn first_upkeep_reveals_apply_to_the_format_life_total() {
    for seat in 0..2 {
        for (name, life) in [
            ("Chancellor of the Dross", [13, 7]),
            ("Providence", [26, 10]),
        ] {
            let mut f = fight();
            f.builds[seat].hand[0] = name.into();
            let mut env = start(&f);
            assert_eq!(env.current_agent_index(), Some(seat));
            env.step(0).unwrap();
            for _ in 0..4 {
                let board = env.observation_for_player(seat).unwrap();
                if board.stack_objects.is_empty() {
                    break;
                }
                pass(&mut env);
            }
            let board = env.observation_for_player(seat).unwrap();
            assert_eq!(board.turn.turn_number, 1);
            assert_eq!([board.agent.life, board.opponent.life], life, "{name}");
        }
    }
}

fn pass(env: &mut Env) {
    choose(env, |o| o.public_commitment == Some(Commit::PassPriority));
}

fn choose(env: &mut Env, matches: impl Fn(&DecisionOption) -> bool) {
    let frame = env.semantic_decision_frame().unwrap();
    let offer = frame
        .offers
        .iter()
        .find(|o| matches(o))
        .unwrap_or_else(|| panic!("no match in {:?}", frame.offers));
    env.execute_semantic_command(&managym::decision::Command {
        command_id: format!("fight-{}", frame.revision),
        expected_revision: frame.revision,
        offer_id: offer.id.0,
        object_preconditions: vec![],
    })
    .unwrap();
}

#[test]
fn wishes_take_only_eligible_sideboard_cards_and_replay() {
    for (wish, target, other) in [
        ("Living Wish", "Living Conundrum", "Counterspell"),
        ("Cunning Wish", "Counterspell", "Living Conundrum"),
    ] {
        let mut f = fight();
        f.builds[0].hand = [wish, "Carnage Tyrant", "Wurmcoil Engine"]
            .map(String::from)
            .into();
        f.builds[0].sideboard = vec![target.into(), other.into()];
        f.builds[0].basics = [Island, Forest, Forest];
        f.builds[0].treasures = 0;
        let mut env = start(&f);
        choose(&mut env, |o| {
            o.public_commitment == Some(Commit::Cast { card: wish.into() })
        });
        if env
            .semantic_decision_frame()
            .unwrap()
            .offers
            .iter()
            .any(|o| o.verb == DecisionVerb::PayCost)
        {
            choose(&mut env, |o| o.verb == DecisionVerb::PayCost);
        }
        let frame = env.semantic_decision_frame().unwrap();
        assert_eq!(frame.actor, 0);
        assert_eq!(frame.offers.len(), 2, "{:?}", frame.offers);
        assert!(
            frame.offers.iter().any(|o| o.verb == DecisionVerb::Decline),
            "{:?}",
            frame.offers
        );
        choose(&mut env, |o| o.verb == DecisionVerb::SelectCard);
        let board = env.observation_for_player(0).unwrap();
        let slots = pitfight::submitted_slots(&env, 0);
        let selected = board
            .agent_cards
            .iter()
            .find(|c| c.characteristics.name == target)
            .unwrap();
        assert_eq!(
            slots[&selected.id],
            pitfight::Slot {
                seat: 0,
                section: pitfight::Section::Sideboard,
                index: usize::from(target > other)
            }
        );
        assert_eq!(board.agent_sideboard.len(), 1);
        assert_eq!(board.agent_sideboard[0].name, other);
        for (name, zone) in [(target, ZoneType::Hand), (wish, ZoneType::Exile)] {
            assert!(
                board
                    .agent_cards
                    .iter()
                    .any(|c| c.zone == zone && c.characteristics.name == name),
                "{name}"
            );
        }
        replay(&env);
    }
}

#[test]
fn taking_a_companion_requires_discarding_back_to_stage_size() {
    let mut f = fight();
    f.builds[0].sideboard = vec!["Jegantha, the Wellspring".into()];
    f.builds[0].treasures = 0;
    let mut env = start(&f);
    env.step(0).unwrap();
    pass(&mut env);
    choose(&mut env, |o| o.label.contains("Jegantha"));
    let board = env.observation_for_player(0).unwrap();
    assert_eq!(board.agent.zone_counts[ZoneType::Hand as usize], 4);
    assert!(board.agent_sideboard.is_empty());
    assert_eq!(env.action_count().unwrap(), 4);
    choose(&mut env, |o| {
        o.public_commitment
            == Some(Commit::Discard {
                card: "Boros Charm".into(),
            })
    });
    let board = env.observation_for_player(0).unwrap();
    assert_eq!(board.agent.zone_counts[ZoneType::Hand as usize], 3);
    assert_eq!(board.agent.zone_counts[ZoneType::Graveyard as usize], 1);
}

#[test]
fn draws_the_actual_card_returned_to_an_empty_library() {
    let mut game = Game::new(fight().setup().unwrap(), 7, true);
    let seat = PlayerId(0);
    let hand = game.state.zones.zone_objects(ZoneType::Hand, seat);
    let object = hand[0];
    let before = game
        .state
        .zone_cards(ZoneType::Hand, seat)
        .collect::<Vec<_>>();
    game.move_object(object, ZoneType::Library);
    assert_eq!(game.state.zone_cards(ZoneType::Library, seat).count(), 1);
    game.draw_cards(seat, 2);
    assert_eq!(game.state.zone_cards(ZoneType::Library, seat).count(), 0);
    let after = game
        .state
        .zone_cards(ZoneType::Hand, seat)
        .collect::<Vec<_>>();
    assert_eq!(after.len(), 3);
    assert!(before.iter().all(|card| after.contains(card)));
}

fn agenda(kind: UpgradeKind, name: &str) -> pitfight::Upgrade {
    pitfight::Upgrade {
        kind,
        chosen_name: name.into(),
        revealed: false,
    }
}

#[test]
fn agenda_privacy_and_reveal_survive_semantic_replay() {
    let mut f = fight();
    let with_agenda = |name| {
        let mut f = fight();
        f.builds[0].upgrades = vec![agenda(UpgradeKind::ImmediateAction, name)];
        start(&f)
    };
    for bad in ["Bonecrusher Giant // Stomp", "Black Lotus", ""] {
        f.builds[0].upgrades = vec![agenda(UpgradeKind::BragosFavor, bad)];
        assert!(f.setup().is_err());
    }
    let mut env = with_agenda("Stomp");
    let other = with_agenda("Oblivion");
    assert_ne!(env.state_digest().unwrap(), other.state_digest().unwrap());
    assert_eq!(
        env.observation_for_player(1).unwrap(),
        other.observation_for_player(1).unwrap()
    );
    assert_eq!(
        format!("{:?}", env.decision_view(1).unwrap()),
        format!("{:?}", other.decision_view(1).unwrap())
    );
    let board = env.observation_for_player(0).unwrap();
    assert!(board
        .agent_cards
        .iter()
        .any(|card| card.zone == ZoneType::Command
            && card.face_down
            && card.characteristics.name.contains("Stomp")));
    assert!(!env
        .observation_for_player(1)
        .unwrap()
        .opponent_cards
        .iter()
        .any(|c| c.zone == ZoneType::Command));
    choose(&mut env, |o| o.label.contains("Immediate Action (Stomp)"));
    let board = env.observation_for_player(1).unwrap();
    assert!(board
        .opponent_cards
        .iter()
        .any(|card| card.zone == ZoneType::Command
            && !card.face_down
            && card.characteristics.name.contains("Stomp")));
    replay(&env);
}

#[test]
fn agendas_enable_and_modify_only_the_named_creature() {
    use UpgradeKind::*;
    let mut f = fight();
    let name = "Living Conundrum";
    let build = &mut f.builds[0];
    build.hand = [name, "Carnage Tyrant", "Wurmcoil Engine"]
        .map(String::from)
        .into();
    build.basics = [Mountain; 3];
    build.treasures = 0;
    build.upgrades = vec![
        agenda(BragosFavor, name),
        agenda(BragosFavor, name),
        agenda(UnexpectedPotential, name),
        agenda(ImmediateAction, name),
        agenda(MuzziosPreparations, name),
        pitfight::Upgrade {
            revealed: true,
            ..agenda(MuzziosPreparations, "Carnage Tyrant")
        },
        agenda(MuzziosPreparations, name),
    ];
    build.upgrades[0].revealed = true;
    let mut env = start(&f);
    for label in [
        "Brago's Favor",
        "Unexpected Potential",
        "Immediate Action",
        "Muzzio's Preparations",
    ] {
        choose(&mut env, |o| o.label.contains(&format!("{label} ({name})")));
        assert_eq!(env.current_agent_index(), Some(0));
        assert!(env
            .observation_for_player(0)
            .unwrap()
            .stack_objects
            .is_empty());
    }
    let cast = |o: &DecisionOption| o.public_commitment == Some(Commit::Cast { card: name.into() });
    for _ in 0..6 {
        if env
            .semantic_decision_frame()
            .unwrap()
            .offers
            .iter()
            .any(cast)
        {
            break;
        }
        pass(&mut env);
    }
    choose(&mut env, cast);
    for _ in 0..8 {
        let board = env.observation_for_player(0).unwrap();
        if let Some(permanent) = board
            .agent_permanents
            .iter()
            .find(|p| p.characteristics.name == name)
        {
            let c = &permanent.characteristics;
            assert_eq!(
                pitfight::submitted_slots(&env, 1)[&permanent.id],
                pitfight::Slot {
                    seat: 0,
                    section: pitfight::Section::Hand,
                    index: 0
                }
            );
            assert_eq!((c.power, c.toughness), (11, 11));
            assert!(c.keywords.has(managym::state::card::Keyword::Haste));
            return;
        }
        if env
            .semantic_decision_frame()
            .unwrap()
            .offers
            .iter()
            .any(|o| o.verb == DecisionVerb::PayCost)
        {
            choose(&mut env, |o| o.verb == DecisionVerb::PayCost);
        } else {
            pass(&mut env);
        }
    }
    panic!("creature did not resolve");
}

#[test]
fn carryover_reports_only_public_upgrades_after_replay() {
    use managym::agent::RestoreOptions;
    use UpgradeKind::*;
    let mut f = fight();
    let carried = pitfight::Upgrade {
        revealed: true,
        ..agenda(MuzziosPreparations, "Mantis Rider")
    };
    f.builds[1].upgrades = vec![agenda(BragosFavor, "Oblivion"), carried];
    f.builds[0].upgrades = vec![
        agenda(ImmediateAction, "Bonecrusher Giant"),
        agenda(UnexpectedPotential, "Stomp"),
    ];
    let mut env = start(&f);
    choose(&mut env, |o| {
        o.label.contains("Immediate Action (Bonecrusher Giant)")
    });
    play(&mut env);
    let result = pitfight::FightResult::read(&env).unwrap();
    assert_eq!(
        result.revealed_upgrades,
        [
            vec![pitfight::RevealedUpgrade {
                slot: pitfight::Slot {
                    seat: 0,
                    section: pitfight::Section::Upgrade,
                    index: 0
                },
                kind: ImmediateAction,
                chosen_name: "Bonecrusher Giant".into()
            }],
            vec![pitfight::RevealedUpgrade {
                slot: pitfight::Slot {
                    seat: 1,
                    section: pitfight::Section::Upgrade,
                    index: 1
                },
                kind: MuzziosPreparations,
                chosen_name: "Mantis Rider".into()
            }],
        ]
    );
    let restored = replay(&env).restore(RestoreOptions::exact(None)).unwrap();
    assert_eq!(pitfight::FightResult::read(&restored), Some(result));
}

#[test]
fn carryover_poison_controls_bring_the_ending_payment() {
    use managym::agent::action::ActionSpaceKind;
    for poison in [2, 3] {
        let mut f = fight();
        // Leave exactly two lands to pay. Only the spell controller's poison counts.
        f.builds[0].hand = ["Mother of Runes", "Carnage Tyrant", "Wurmcoil Engine"]
            .map(String::from)
            .into();
        f.builds[0].treasures = 0;
        f.builds[0].poison = poison;
        f.builds[1].poison = 3;
        f.builds[1].hand[0] = "Bring the Ending".into();
        f.builds[1].basics = [Island; 3];
        let mut env = start(&f);
        let mother = pitfight::Slot {
            seat: 0,
            section: pitfight::Section::Hand,
            index: 0,
        };
        for name in ["Mother of Runes", "Bring the Ending"] {
            if name == "Bring the Ending" {
                let board = env.observation_for_player(1).unwrap();
                let spell = board.stack_objects[0].spell.as_ref().unwrap();
                assert_eq!(pitfight::submitted_slots(&env, 1)[&spell.object_id], mother);
            }
            choose(&mut env, |o| {
                o.public_commitment == Some(Commit::Cast { card: name.into() })
            });
        }
        if env.current_agent_index() == Some(1)
            && env.action_space_kind() == Some(ActionSpaceKind::PayOrNot)
        {
            choose(&mut env, |o| o.verb == DecisionVerb::PayCost);
        }
        assert_eq!(
            env.action_space_kind() == Some(ActionSpaceKind::PayOrNot),
            poison == 2
        );
        if poison == 2 {
            assert_eq!(env.current_agent_index(), Some(0));
            choose(&mut env, |o| o.verb == DecisionVerb::PayCost);
        }
        if poison == 3 {
            // Countering the only castable card strands both seats. The
            // host can still journal a pass and regain control on step.
            assert_eq!(env.semantic_decision_frame().unwrap().offers.len(), 1);
            let turn = env.observation_for_player(0).unwrap().turn.turn_number;
            assert_eq!(turn, 5);
            pass(&mut env);
            assert_eq!(
                env.observation_for_player(0).unwrap().turn.turn_number,
                turn + 4
            );
            assert_eq!(pitfight::FightResult::read(&env), None);
            replay(&env);
        }
        let board = env.observation_for_player(0).unwrap();
        let id = if poison == 2 {
            board
                .agent_permanents
                .iter()
                .find(|p| p.characteristics.name == "Mother of Runes")
                .unwrap()
                .id
        } else {
            board
                .agent_cards
                .iter()
                .find(|c| {
                    c.zone == ZoneType::Graveyard && c.characteristics.name == "Mother of Runes"
                })
                .unwrap()
                .id
        };
        assert_eq!(pitfight::submitted_slots(&env, 1)[&id], mother);
    }
}

#[test]
fn submitted_slots_follow_viewer_visibility_and_distinguish_copies() {
    use pitfight::{submitted_slots, Section::*, Slot};
    let mut f = fight();
    let build = &mut f.builds[0];
    build.basics = [Mountain; 3];
    build.sideboard = vec!["Living Wish".into(), "Counterspell".into()];
    build.upgrades = vec![agenda(UpgradeKind::ImmediateAction, "Stomp"); 2];
    let mut env = start(&f);
    let board = env.observation_for_player(0).unwrap();
    let own = submitted_slots(&env, 0);
    let opponent = submitted_slots(&env, 1);
    let slot = |section, index| Slot {
        seat: 0,
        section,
        index,
    };
    assert!(submitted_slots(&env, 2).is_empty());
    for card in &board.agent_cards {
        assert!(!opponent.contains_key(&card.id));
        if card.zone == ZoneType::Hand {
            let index = f.builds[0]
                .hand
                .iter()
                .position(|name| *name == card.characteristics.name)
                .unwrap();
            assert_eq!(own[&card.id], slot(Hand, index));
        }
    }
    for card in &board.agent_sideboard {
        assert!(!opponent.contains_key(&card.candidate_id));
        assert_eq!(
            own[&card.candidate_id],
            slot(Sideboard, usize::from(card.name == "Living Wish"))
        );
    }
    for (index, permanent) in board.agent_permanents.iter().enumerate() {
        if index < 3 {
            assert_eq!(own[&permanent.id], slot(Basic, index));
            assert_eq!(opponent[&permanent.id], slot(Basic, index));
        } else {
            assert!(!own.contains_key(&permanent.id));
        }
    }
    let commands: Vec<_> = board
        .agent_cards
        .iter()
        .filter(|c| c.zone == ZoneType::Command)
        .collect();
    assert_eq!(commands.len(), 2);
    for (index, card) in commands.iter().enumerate() {
        assert_eq!(own[&card.id], slot(Upgrade, index));
    }
    choose(&mut env, |o| o.label.contains("Immediate Action (Stomp)"));
    let shown = submitted_slots(&env, 1);
    assert_eq!(shown.values().filter(|s| s.section == Upgrade).count(), 1);
    let restored = replay(&env)
        .restore(managym::agent::RestoreOptions::exact(None))
        .unwrap();
    assert_eq!(shown, submitted_slots(&restored, 1));
}
