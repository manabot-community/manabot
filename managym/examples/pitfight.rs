use managym::{
    agent::{heuristic::Heuristic, GameSnapshot, RestoreOptions},
    pitfight::{self, BasicLand::*, UpgradeKind},
    state::zone::ZoneType,
    Env,
};

const USAGE: &str = "usage: pitfight [--scenario carryover]";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let carry = match args.as_slice() {
        [] => false,
        [arg, name] if arg == "--scenario" && name == "carryover" => true,
        [arg] if arg == "--help" || arg == "-h" => {
            println!("Play a headless 1v1 Pitfight and verify its replay.\n{USAGE}");
            return Ok(());
        }
        _ => return Err(USAGE.into()),
    };
    run(carry)
}

fn run(carry: bool) -> Result<(), Box<dyn std::error::Error>> {
    let mut builds = [
        pitfight::SeatBuild {
            hand: [
                "Bonecrusher Giant",
                "Lightning Bolt",
                "Captain Lannery Storm",
            ]
            .map(String::from)
            .into(),
            basics: [Mountain; 3],
            sideboard: vec!["Boros Charm".into()],
            treasures: 0,
            poison: 0,
            upgrades: vec![],
        },
        pitfight::SeatBuild {
            hand: ["Mantis Rider", "Mother of Runes", "Voice of Victory"]
                .map(String::from)
                .into(),
            basics: [Plains, Island, Mountain],
            sideboard: vec!["Dovin's Veto".into()],
            treasures: 0,
            poison: 0,
            upgrades: vec![],
        },
    ];
    if carry {
        builds[0].hand.push("Goldspan Dragon".into());
        builds[0].upgrades.push(pitfight::Upgrade {
            kind: UpgradeKind::MuzziosPreparations,
            chosen_name: "Goldspan Dragon".into(),
            revealed: true,
        });
        builds[0].poison = 3;
        builds[0].treasures = 2;
        builds[1] = pitfight::SeatBuild {
            hand: [
                "Great Sable Stag",
                "Kitchen Finks",
                "Pugnacious Hammerskull",
                "Prosperous Innkeeper",
            ]
            .map(String::from)
            .into(),
            basics: [Forest; 3],
            sideboard: vec!["Living Wish".into()],
            poison: 1,
            upgrades: vec![pitfight::Upgrade {
                kind: UpgradeKind::ImmediateAction,
                chosen_name: "Great Sable Stag".into(),
                revealed: false,
            }],
            treasures: 1,
        };
    }
    let fight = pitfight::Fight {
        stage: if carry { 4 } else { 3 },
        builds,
    };
    let mut env = Env::new(7, true, false);
    env.reset(fight.setup()?)?;
    println!(
        "pitfight: {} (stage={})",
        if carry { "carryover" } else { "round1" },
        fight.stage
    );
    for seat in 0..2 {
        let board = env.observation_for_player(seat)?;
        let hand = ZoneType::Hand as usize;
        println!(
            "seat {seat} view: life={} poison={} hand={} opp_hand={} (hidden)",
            board.agent.life,
            board.agent.counters.get("poison").unwrap_or(&0),
            board.agent.zone_counts[hand],
            board.opponent.zone_counts[hand]
        );
    }
    let mut bots = [Heuristic::default(), Heuristic::default()];
    for _ in 0..512 {
        if env.is_game_over() {
            break;
        }
        let seat = env.current_agent_index().ok_or("missing chooser")?;
        let index = bots[seat].select_action(&env.decision_view(seat)?, None)?;
        env.step(index as i64)?;
    }
    let Some(result) = pitfight::FightResult::read(&env) else {
        let view = env.decision_view(0)?;
        let board = &view.board;
        let permanents = [&board.agent_permanents, &board.opponent_permanents].map(|side| {
            side.iter()
                .map(|p| p.characteristics.name.as_str())
                .collect::<Vec<_>>()
        });
        return Err(format!(
            "512 decisions reached at turn {} ({:?}), life {:?}, battlefield {permanents:?}",
            board.turn.turn_number,
            board.turn.step,
            [board.agent.life, board.opponent.life]
        )
        .into());
    };
    let json = env.snapshot()?.to_replay_json()?;
    let replay = GameSnapshot::from_replay_json(&json)?;
    assert_eq!(replay.state_digest(), env.state_digest()?);
    let restored = replay.restore(RestoreOptions::exact(None))?;
    assert_eq!(
        pitfight::FightResult::read(&restored).as_ref(),
        Some(&result)
    );
    println!(
        "terminal: {:?}\nloss_reasons: {:?}\nsurviving_treasures: {:?}\nfinal_poison: {:?}",
        result.outcome, result.loss_reasons, result.surviving_treasures, result.final_poison
    );
    println!("revealed_upgrades: {:?}", result.revealed_upgrades);
    println!("replay: ok (state_digest matched live)");
    Ok(())
}

#[test]
fn both_scenarios_replay_to_the_same_result() {
    run(false).unwrap();
    run(true).unwrap();
}
