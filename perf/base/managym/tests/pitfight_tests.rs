use managym::{
    agent::{
        action::ActionSpaceKind,
        decision_surface::{DecisionOption, DecisionVerb, PublicCommitment as Commit},
        heuristic::Heuristic,
        observation::PermanentData,
        GameSnapshot, RestoreOptions,
    },
    flow::turn::StepKind,
    pitfight::{self, BasicLand::*, UpgradeKind},
    state::{card::Keyword, game_object::PlayerId, permanent::ValueChoice, zone::ZoneType},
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
            "seat 0: duplicate card: Bonecrusher Giant",
        ),
        ("Black Lotus", "seat 0: unknown Pitfight card: Black Lotus"),
        ("", "seat 0: unknown Pitfight card: "),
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
    let restored = snapshot.restore(RestoreOptions::exact(None)).unwrap();
    for seat in 0..2 {
        assert_eq!(
            restored.observation_for_player(seat).unwrap(),
            env.observation_for_player(seat).unwrap()
        );
    }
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
fn hidden_command_zone_in_an_ordinary_game_is_revealed_at_end_without_turning_face_up() {
    use managym::state::player::StartingCommandCard;
    let mut env = Env::new(7, true, false);
    let seat = |name| PlayerConfig::new(name, [("Plains".into(), 7)].into());
    let setup = |card: &str, name: Option<&str>| {
        vec![
            seat("first").with_command(vec![StartingCommandCard {
                name: card.into(),
                chosen_name: name.map(String::from),
                face_down: true,
            }]),
            seat("second"),
        ]
    };
    for (card, name) in [
        ("Plains", Some("Plains")),
        ("Unknown", Some("Plains")),
        ("Immediate Action", None),
        ("Immediate Action", Some("Invalid name")),
    ] {
        assert!(env.reset(setup(card, name)).is_err());
    }
    // Adventure, split and transforming back faces retain their own names.
    for name in ["Stomp", "Oblivion", "Insectile Aberration"] {
        env.reset(setup("Immediate Action", Some(name))).unwrap();
        env.step(0).unwrap();
        env.step(0).unwrap();
        reveal_agenda(&mut env, &format!("Immediate Action ({name})"));
        replay(&env);
    }
    env.reset(setup("Immediate Action", Some("Plains")))
        .unwrap();
    check_agenda(&env, "Immediate Action (Plains)", false);
    check_sampling_refused(&mut env, 1, HIDDEN_COMMAND);
    env.step(0).unwrap();
    env.step(0).unwrap();
    for _ in 0..64 {
        if env.is_game_over() {
            break;
        }
        pass(&mut env);
    }
    assert!(env.is_game_over());
    let other = env.observation_for_player(1).unwrap();
    let card = other
        .opponent_cards
        .iter()
        .find(|c| c.zone == ZoneType::Command)
        .unwrap();
    assert!(card.face_down);
    assert_eq!(card.characteristics.name, "Immediate Action");
    assert_eq!(card.chosen, Some(ValueChoice::CardName("Plains".into())));
    replay(&env);
    env.determinize(1, 42).unwrap();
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
    let name = "Immediate Action (Stomp)";
    check_agenda(&env, name, false);
    reveal_agenda(&mut env, name);
    replay(&env);
}

const GIANT: &str = "Bonecrusher Giant";

fn cast_giant(kind: UpgradeKind) -> Env {
    let mut f = fight();
    let [caster, opponent] = &mut f.builds;
    caster.hand = [GIANT, "Carnage Tyrant", "Wurmcoil Engine"]
        .map(String::from)
        .into();
    caster.basics = [Mountain; 3];
    caster.treasures = 0;
    caster.upgrades = vec![agenda(kind, GIANT)];
    opponent.hand = ["Carnage Tyrant", "Wurmcoil Engine", "Living Conundrum"]
        .map(String::from)
        .into();
    opponent.basics = [Plains; 3];
    let mut env = start(&f);
    for _ in 0..2 {
        if env.decision_view(0).unwrap().board.turn.step == StepKind::Main {
            break;
        }
        pass(&mut env);
    }
    choose(&mut env, |o| {
        o.public_commitment == Some(Commit::Cast { card: GIANT.into() })
    });
    let board = env.observation_for_player(0).unwrap();
    assert_eq!(board.stack_objects.len(), 1);
    env
}

fn check_agenda(env: &Env, name: &str, revealed: bool) {
    let owner = env.observation_for_player(0).unwrap();
    let other = env.observation_for_player(1).unwrap();
    let card = owner
        .agent_cards
        .iter()
        .find(|c| c.zone == ZoneType::Command)
        .unwrap();
    let (name, choice) = name.strip_suffix(')').unwrap().split_once(" (").unwrap();
    assert_eq!(card.characteristics.name, name);
    assert_eq!(card.chosen, Some(ValueChoice::CardName(choice.into())));
    assert!(card.characteristics.card_types.is_conspiracy);
    assert!(!card.is_token);
    assert_eq!(card.face_down, !revealed);
    let public = other
        .opponent_cards
        .iter()
        .find(|c| c.zone == ZoneType::Command);
    assert_eq!(
        public.map(|c| (
            c.characteristics.name.as_str(),
            c.face_down,
            c.chosen.as_ref()
        )),
        revealed.then_some((name, false, card.chosen.as_ref()))
    );
}

fn reveal_agenda(env: &mut Env, name: &str) {
    let label = format!("Turn {name} face up");
    choose(env, |o| o.label == label);
    check_agenda(env, name, true);
}

// CR 116.2j, 905.4a — the chooser can reveal at priority or leave the agenda hidden.
fn agenda_priority(env: &Env, name: &str, step: StepKind) {
    check_agenda(env, name, false);
    let view = env.decision_view(0).unwrap();
    assert_eq!(
        (view.board.turn.turn_number, view.board.turn.step),
        (1, step)
    );
    assert_eq!(view.space, ActionSpaceKind::Priority);
    let label = format!("Turn {name} face up");
    assert!(
        view.offers
            .iter()
            .any(|o| o.description.as_ref() == Some(&label)),
        "{:?}",
        view.offers
    );
    let frame = env.semantic_decision_frame().unwrap();
    assert_eq!(frame.actor, 0);
    assert_eq!(frame.offers.len(), 2, "{:?}", frame.offers);
    assert!(frame.offers.iter().any(|o| o.label == label));
    assert!(frame
        .offers
        .iter()
        .any(|o| o.public_commitment == Some(Commit::PassPriority)));
}

fn giant(env: &Env) -> PermanentData {
    env.observation_for_player(1)
        .unwrap()
        .opponent_permanents
        .into_iter()
        .find(|p| p.characteristics.name == GIANT)
        .unwrap()
}

fn check_giant_stats(p: &PermanentData, counters: i32, power: i32, toughness: i32) {
    assert_eq!(p.plus1_counters, counters);
    assert_eq!(p.characteristics.power, power);
    assert_eq!(p.characteristics.toughness, toughness);
}

#[test]
fn muzzios_preparations_timing_requires_reveal_before_entry() {
    // CR 614.1c, 614.12 — the replacement must apply as the Giant enters.
    let name = "Muzzio's Preparations (Bonecrusher Giant)";
    let mut early = cast_giant(UpgradeKind::MuzziosPreparations);
    agenda_priority(&early, name, StepKind::Main);
    reveal_agenda(&mut early, name);
    check_giant_stats(&giant(&early), 1, 5, 4);
    replay(&early);

    for reveal in [true, false] {
        let mut env = cast_giant(UpgradeKind::MuzziosPreparations);
        pass(&mut env);
        agenda_priority(&env, name, StepKind::Main);
        assert_eq!(giant(&env).plus1_counters, 0);
        if reveal {
            reveal_agenda(&mut env, name);
            assert_ne!(env.state_digest().unwrap(), early.state_digest().unwrap());
        } else {
            pass(&mut env);
            check_agenda(&env, name, false);
        }
        check_giant_stats(&giant(&env), 0, 4, 3);
        replay(&env);
    }
}

#[test]
fn immediate_action_reveal_after_entry_enables_same_turn_attack() {
    // CR 302.6, 507.2, 508.1a, 508.2, 702.10b — haste must precede declaration.
    let name = "Immediate Action (Bonecrusher Giant)";
    let combat = || {
        let mut env = cast_giant(UpgradeKind::ImmediateAction);
        pass(&mut env);
        agenda_priority(&env, name, StepKind::Main);
        let p = giant(&env);
        check_giant_stats(&p, 0, 4, 3);
        assert!(p.is_summoning_sick);
        assert!(!p.characteristics.keywords.has(Keyword::Haste));
        pass(&mut env);
        agenda_priority(&env, name, StepKind::BeginningOfCombat);
        env
    };
    for (reveal_step, first_attack_turn) in [
        (StepKind::BeginningOfCombat, 1),
        (StepKind::DeclareAttackers, 3),
    ] {
        let mut env = combat();
        if reveal_step == StepKind::DeclareAttackers {
            pass(&mut env);
            agenda_priority(&env, name, StepKind::DeclareAttackers);
        }
        reveal_agenda(&mut env, name);
        let attacker = giant(&env);
        assert!(attacker.characteristics.keywords.has(Keyword::Haste));
        let view = env.decision_view(0).unwrap();
        assert_eq!(view.board.turn.turn_number, first_attack_turn);
        assert_eq!(view.board.turn.step, StepKind::DeclareAttackers);
        assert_eq!(view.board.opponent.life, 10);
        assert_eq!(view.space, ActionSpaceKind::DeclareAttacker);
        let frame = env.semantic_decision_frame().unwrap();
        let attack = frame
            .offers
            .iter()
            .zip(&view.offers)
            .find(|(o, action)| {
                o.verb == DecisionVerb::DeclareAttacker
                    && action.focus.first() == Some(&attacker.id)
                    && action.declared == Some(true)
            })
            .expect("Giant may attack")
            .0
            .id;
        replay(&env);
        if first_attack_turn == 1 {
            choose(&mut env, |o| o.id == attack);
            assert_eq!(env.observation_for_player(0).unwrap().opponent.life, 6);
            replay(&env);
        }
    }

    let mut hidden = combat();
    for _ in 0..8 {
        let view = hidden.decision_view(0).unwrap();
        if view.board.turn.turn_number == 2 {
            break;
        }
        assert_eq!(view.space, ActionSpaceKind::Priority);
        pass(&mut hidden);
    }
    let board = hidden.observation_for_player(0).unwrap();
    assert_eq!(board.turn.turn_number, 2);
    assert_eq!(board.opponent.life, 10);
    assert!(!giant(&hidden).characteristics.keywords.has(Keyword::Haste));
    check_agenda(&hidden, name, false);
    replay(&hidden);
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

// Captured at ee2a5f308 with start(&fight()), then with Immediate Action naming Stomp.
#[test]
fn legacy_pitfight_snapshots_replay_plain_builds_and_reject_synthetic_emblems() {
    let mut inputs = include_str!("fixtures/pitfight_legacy.jsonl").lines();
    let plain = GameSnapshot::from_replay_json(inputs.next().unwrap()).unwrap();
    assert_eq!(
        plain.state_digest(),
        start(&fight()).state_digest().unwrap()
    );

    let hidden = inputs.next().unwrap();
    // Main 776c884c9, example pitfight --scenario carryover, seed 7.
    let carryover = inputs.next().unwrap();
    for raw in [hidden, carryover] {
        let error = GameSnapshot::from_replay_json(raw).err().unwrap();
        assert!(
            error.to_string().contains("unknown field `command`"),
            "{error}"
        );
    }

    // The same choices still play, but the physical cards change state identity.
    let saved: serde_json::Value = serde_json::from_str(carryover).unwrap();
    let mut env = start(&pitfight::preset("carryover").unwrap());
    for index in saved["actions"].as_array().unwrap() {
        env.step(index.as_i64().unwrap()).unwrap();
    }
    let result = pitfight::FightResult::read(&env).unwrap();
    assert_eq!(
        result.revealed_upgrades[0][0].chosen_name,
        "Goldspan Dragon"
    );
    assert!(result.revealed_upgrades[1].is_empty());
    assert_ne!(
        replay(&env).state_digest(),
        saved["state_digest"].as_str().unwrap()
    );
}

const HIDDEN_COMMAND: &str = "cannot sample while an opponent has a hidden command-zone card";

fn sampled_restore(viewer: usize) -> RestoreOptions {
    RestoreOptions {
        mode: managym::agent::BranchMode::Determinize { viewer, seed: 42 },
        ..RestoreOptions::exact(None)
    }
}

fn check_sampling_refused(env: &mut Env, viewer: usize, expected: &str) {
    #[track_caller]
    fn refused<T>(result: Result<T, managym::agent::action::AgentError>, expected: &str) {
        assert_eq!(result.err().expect("sampling succeeded").0, expected);
    }
    let before = env.state_digest().unwrap();
    refused(env.determinize(viewer, 42), expected);
    refused(
        env.snapshot().unwrap().restore(sampled_restore(viewer)),
        expected,
    );
    refused(env.hidden_hand_constraints(viewer), expected);
    refused(env.possible_world_space(viewer), expected);
    refused(
        env.materialize_possible_world(viewer, "unavailable", 0, 42, false),
        expected,
    );
    refused(
        env.prepare_possible_world_materializer(viewer, "unavailable", 1),
        expected,
    );
    refused(
        env.materialize_sampled_hand(viewer, "unavailable", &Default::default(), 42),
        expected,
    );
    if env.current_agent_index() == Some(viewer) {
        refused(env.flat_mc_scores(1, 1, 42, 20), expected);
        refused(env.flat_mc_scores_fixed_world(1, 42, 20), expected);
        refused(
            env.flat_mc_scores_for_worlds(viewer, "unavailable", &[0], &[42], 1, 20),
            expected,
        );
        refused(env.rollout_pool(1, 1, 42, 20), expected);
    }
    assert_eq!(env.state_digest().unwrap(), before);
}

#[test]
fn hidden_command_zone_blocks_search_on_identical_viewer_evidence() {
    use managym::{known_decklist::HypothesisError, state::player::DecklistMode};
    for mode in [DecklistMode::Open, DecklistMode::Closed] {
        let expected = if mode == DecklistMode::Open {
            HIDDEN_COMMAND
        } else {
            "decklist closed: player 0 cannot sample the opponent's hidden cards"
        };
        let mut variants = [
            agenda(UpgradeKind::ImmediateAction, "Great Sable Stag"),
            agenda(UpgradeKind::BragosFavor, "Mantis Rider"),
        ]
        .map(|upgrade| {
            let mut f = pitfight::preset("carryover").unwrap();
            f.builds[1].upgrades = vec![upgrade];
            let mut setup = f.setup().unwrap();
            setup.decklists = mode;
            let game = Game::new(setup.clone(), 7, true);
            assert!(!game.may_sample(PlayerId(0)));
            assert_eq!(game.may_sample(PlayerId(1)), mode == DecklistMode::Open);
            let mut env = Env::new(7, true, false);
            env.reset(setup.clone()).unwrap();
            assert_eq!(env.current_agent_index(), Some(0));
            let known = env.known_decklist(0).unwrap();
            assert!(
                matches!(env.hypothesize_decklist(&known, &setup.players[1].deck, 42),
                Err(HypothesisError::Agent(error)) if error.0 == HIDDEN_COMMAND)
            );
            env
        });
        let [a, b] = &variants;
        assert_ne!(a.state_digest().unwrap(), b.state_digest().unwrap());
        assert_eq!(
            a.observation_for_player(0).unwrap(),
            b.observation_for_player(0).unwrap()
        );
        assert_eq!(
            format!("{:?}", a.decision_view(0).unwrap()),
            format!("{:?}", b.decision_view(0).unwrap())
        );
        assert_eq!(a.known_decklist(0).unwrap(), b.known_decklist(0).unwrap());
        assert_eq!(
            a.hidden_slot_classes(0).unwrap(),
            b.hidden_slot_classes(0).unwrap()
        );
        for env in &mut variants {
            check_sampling_refused(env, 0, expected);
            pass(env);
            assert_eq!(env.current_agent_index(), Some(1));
            check_sampling_refused(env, 0, expected);
            play(env);
            check_sampling_refused(env, 0, expected);
            replay(env);
        }
    }
}

fn check_sampling_allowed(env: &Env, viewer: usize) {
    assert_eq!(env.current_agent_index(), Some(viewer));
    let snapshot = replay(env);
    let mut branch = snapshot.restore(RestoreOptions::exact(None)).unwrap();
    branch.determinize(viewer, 42).unwrap();
    let restored = snapshot.restore(sampled_restore(viewer)).unwrap();
    assert_eq!(
        branch.state_digest().unwrap(),
        restored.state_digest().unwrap()
    );
    let space = env.possible_world_space(viewer).unwrap();
    env.materialize_possible_world(viewer, &space.identity, 0, 42, false)
        .unwrap();
    env.prepare_possible_world_materializer(viewer, &space.identity, 1)
        .unwrap();
    let constraints = env.hidden_hand_constraints(viewer).unwrap();
    env.materialize_sampled_hand(
        viewer,
        &serde_json::to_string(&constraints).unwrap(),
        &space.worlds[0].hand,
        42,
    )
    .unwrap();
    assert_eq!(
        env.semantic_decision_frame().unwrap().offers,
        branch.semantic_decision_frame().unwrap().offers
    );
    let scores = || env.flat_mc_scores(1, 1, 42, 20).unwrap().scores;
    assert_eq!(scores(), scores());
    env.flat_mc_scores_fixed_world(1, 42, 20).unwrap();
    env.flat_mc_scores_for_worlds(viewer, &space.identity, &[0], &[42], 1, 20)
        .unwrap();
    env.rollout_pool(1, 1, 42, 20).unwrap();
}

#[test]
fn hidden_command_zone_owner_can_sample_and_last_reveal_unlocks_opponent() {
    let mut f = fight();
    // Keep opponent priority nontrivial after the final reveal.
    f.builds[1].hand[0] = "Lightning Bolt".into();
    f.builds[0].upgrades = vec![
        agenda(UpgradeKind::ImmediateAction, GIANT),
        agenda(UpgradeKind::BragosFavor, "Stomp"),
    ];
    let mut setup = f.setup().unwrap();
    setup.decklists = managym::state::player::DecklistMode::Open;
    let mut env = Env::new(7, true, false);
    env.reset(setup.clone()).unwrap();
    check_sampling_allowed(&env, 0);
    let mut branch = env
        .hypothesize_decklist(&env.known_decklist(0).unwrap(), &setup.players[1].deck, 42)
        .unwrap();
    reveal_agenda(&mut branch, "Immediate Action (Bonecrusher Giant)");
    check_sampling_refused(&mut env, 1, HIDDEN_COMMAND);
    reveal_agenda(&mut env, "Immediate Action (Bonecrusher Giant)");
    check_sampling_refused(&mut env, 1, HIDDEN_COMMAND);
    choose(&mut env, |o| {
        o.label == "Turn Brago's Favor (Stomp) face up"
    });
    pass(&mut env);
    check_sampling_allowed(&env, 1);
    env.hypothesize_decklist(&env.known_decklist(1).unwrap(), &setup.players[0].deck, 42)
        .unwrap();
}

#[test]
fn hidden_command_zone_sampling_control_without_command_cards() {
    let mut env = Env::new(7, true, false);
    let players = ["first", "second"]
        .map(|name| PlayerConfig::new(name, [("Plains".into(), 10)].into()))
        .to_vec();
    env.reset(players).unwrap();
    let viewer = env.current_agent_index().unwrap();
    check_sampling_allowed(&env, viewer);
}

#[test]
fn custom_pool_checks_both_seats_and_single_face_names() {
    use pitfight::{catalog_card, CardPool, FightOptions};
    assert!(CardPool::new(Vec::<String>::new()).is_err());
    for invalid in [
        "Nonexistent Test Card",
        "Immediate Action",
        "Stomp",
        "Insectile Aberration",
        "00000000-0000-0000-0000-000000000000",
    ] {
        assert!(CardPool::new(["Shock", invalid]).is_err(), "{invalid}");
    }
    let delver = catalog_card("Delver of Secrets").unwrap();
    let combined = "Delver of Secrets // Insectile Aberration";
    let pool = CardPool::new([
        combined,
        delver.oracle_id,
        "Shock",
        "Giant Growth",
        "Bloomvine Regent",
    ])
    .unwrap();
    assert_eq!(pool.len(), 4);
    assert_eq!(pool.resolve(delver.name), Some(delver));
    assert_eq!(
        delver.faces().collect::<Vec<_>>(),
        ["Delver of Secrets", "Insectile Aberration"]
    );
    let mut f = fight();
    for build in &mut f.builds {
        build.hand = [delver.oracle_id, "Shock", "Giant Growth"]
            .map(String::from)
            .into();
        build.sideboard = vec!["Bloomvine Regent".into()];
        build.upgrades = vec![agenda(UpgradeKind::ImmediateAction, "Claim Territory")];
        assert!(build.admit(3).is_err());
        build.admit_with(3, &pool).unwrap();
    }
    let options = FightOptions {
        pool,
        ..Default::default()
    };
    let mut env = Env::new(7, true, false);
    env.reset(f.setup_with(&options).unwrap()).unwrap();
    for seat in 0..2 {
        for name in [combined, "Stomp"] {
            let mut bad = f.clone();
            bad.builds[seat].upgrades[0].chosen_name = name.into();
            assert!(bad.setup_with(&options).is_err());
        }
        for name in [combined, "Lightning Bolt"] {
            let mut bad = f.clone();
            bad.builds[seat].sideboard[0] = name.into();
            assert!(bad.setup_with(&options).is_err());
        }
        let mut bad = f.clone();
        bad.builds[seat].hand[1] = "Lightning Bolt".into();
        assert!(bad.setup_with(&options).is_err());
    }
}

#[test]
fn custom_pool_replays_disclosure_and_distinguishes_a_basic_in_hand() {
    use pitfight::{
        build_list, submitted_slots, CardPool, DecklistDisclosure, FightOptions, Section,
    };
    let mut f = fight();
    for build in &mut f.builds {
        build.hand = ["Mountain", "Shock", "Delver of Secrets"]
            .map(String::from)
            .into();
        build.basics = [Mountain; 3];
        build.sideboard = vec!["Llanowar Elves".into()];
        build.upgrades = vec![agenda(UpgradeKind::ImmediateAction, "Insectile Aberration")];
    }
    for decklists in [DecklistDisclosure::Closed, DecklistDisclosure::Open] {
        let options = FightOptions {
            pool: CardPool::new(["Mountain", "Shock", "Delver of Secrets", "Llanowar Elves"])
                .unwrap(),
            decklists,
        };
        let mut env = Env::new(7, true, false);
        env.reset(f.setup_with(&options).unwrap()).unwrap();
        let restored = replay(&env).restore(RestoreOptions::exact(None)).unwrap();
        assert!(build_list(&env, 2, 0).is_none());
        assert!(build_list(&env, 0, 2).is_none());
        for seat in 0..2 {
            let own = build_list(&env, seat, seat).unwrap();
            assert_eq!(
                own.main
                    .iter()
                    .map(|e| (e.name, e.count))
                    .collect::<Vec<_>>(),
                [("Delver of Secrets", 1), ("Mountain", 4), ("Shock", 1)]
            );
            assert_eq!(own.sideboard[0].name, "Llanowar Elves");
            let shown = build_list(&env, seat, 1 - seat);
            assert_eq!(shown.as_ref(), decklists.is_open().then_some(&own));
            assert_eq!(shown, build_list(&restored, seat, 1 - seat));
            let board = env.observation_for_player(seat).unwrap();
            assert_eq!(board.opponent.main_counts.is_some(), decklists.is_open());
            let slots = submitted_slots(&env, seat);
            for card in board
                .agent_cards
                .iter()
                .filter(|c| c.zone == ZoneType::Hand)
            {
                let slot = slots[&card.id];
                assert_eq!(slot.section, Section::Hand);
                assert_eq!(f.builds[seat].hand[slot.index], card.characteristics.name);
            }
            assert!(slots
                .values()
                .all(|slot| slot.seat == seat || slot.section == Section::Basic));
        }
    }
}

#[test]
fn catalog_aliases_identify_one_card() {
    for &card in pitfight::CardPool::catalog().cards() {
        let combined = card.faces().collect::<Vec<_>>().join(" // ");
        for entry in [card.oracle_id, card.name, &combined] {
            assert_eq!(pitfight::catalog_card(entry), Some(card), "{entry}");
        }
    }
}

#[test]
fn booster_tutor_uses_the_fight_pool_only_when_submitted() {
    use managym::state::player::SealedPacks;
    use pitfight::{CardPool, FightOptions};
    let mut f = fight();
    let mut options = FightOptions {
        pool: CardPool::catalog(),
        ..Default::default()
    };
    assert!(f.setup_with(&options).unwrap().sealed_packs.is_none());
    f.builds[1].sideboard.push("Booster Tutor".into());
    options.pool = CardPool::new(
        f.builds
            .iter()
            .flat_map(|b| b.hand.iter().chain(&b.sideboard)),
    )
    .unwrap();
    let setup = f.setup_with(&options).unwrap();
    let Some(SealedPacks::Cube { pool }) = setup.sealed_packs.as_deref() else {
        panic!("missing cube")
    };
    assert_eq!(
        *pool,
        options
            .pool
            .cards()
            .iter()
            .map(|card| card.name)
            .collect::<Vec<_>>()
    );
    Env::new(7, true, false).reset(setup).unwrap();
}
