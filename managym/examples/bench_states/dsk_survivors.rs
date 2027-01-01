use super::{
    actions, advance_to, before_resolution,
    fin::activate,
    follow,
    msh::{choose, permanent},
    settle, until, Action, ActionSpaceKind, AttachmentTarget, CounterKind, Env, PlayerId, Recipe,
    Seat, State, StepKind,
};
use managym::state::{
    effect::{Affected, EffectDuration, Modification},
    mana::Mana,
    player::ManaPayment,
};

const MARVIN: &str = "Marvin, Murderous Mimic";
const NIKO: &str = "Niko, Light of Hope";
const RIP: &str = "Rip, Spawn Hunter";

pub(super) const STATES: &[State] = &[
    State::new(
        "marvin-donors",
        "Marvin inherits from N Elves and a Fanatical Firebrand",
    ),
    State::new(
        "marvin-dependencies",
        "Four differently named Marvins inherit from N Elves with one Elf under Unable to Scream",
    ),
    State::new(
        "niko-shards",
        "N Shards become Fanatical Firebrands until the next end step",
    ),
    State::new(
        "rip-powers",
        "Rip reveals N creatures and Vehicles including Tarmogoyf and duplicate powers (N >= 4)",
    ),
    State::new(
        "analyst-dread",
        "N Paranormal Analysts watch two consecutive Manifest Dread casts",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    // Keep both priority passes observable, including the one that ends the main phase.
    a.add("Fanatical Firebrand", 1);
    b.add("Fanatical Firebrand", 1);
    match name {
        "marvin-donors" | "marvin-dependencies" => {
            let multiple = name == "marvin-dependencies";
            a.add(MARVIN, if multiple { 4 } else { 1 });
            a.add("Llanowar Elves", n);
            if multiple {
                a.add("Unable to Scream", 1);
            }
        }
        "niko-shards" => {
            a.add(NIKO, 1);
            a.cycle(&["token.shard"], n);
        }
        "rip-powers" => {
            assert!(n >= 4);
            a.add(RIP, 1);
            a.library_top = [
                "Gray Ogre",
                "Hill Giant",
                "Smuggler's Copter",
                "Tarmogoyf",
                "Llanowar Elves",
                "Serra Angel",
                "Shivan Dragon",
                "Craw Wurm",
            ]
            .into_iter()
            .cycle()
            // Allow for a draw when the opening hand skipped the first turn.
            .take(n + 1)
            .map(String::from)
            .collect();
        }
        "analyst-dread" => {
            a.add("Paranormal Analyst", n);
            a.add("Forest", 4);
            a.hand = vec!["Manifest Dread".into(); 2];
            a.library_top = ["Forest", "Island", "Forest", "Island"]
                .map(String::from)
                .into();
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    if r.state == "marvin-dependencies" {
        let elf = permanent(env, "Llanowar Elves");
        let aura = permanent(env, "Unable to Scream");
        let g = env.fixture_game_mut();
        let elf = g.state.permanents[elf].as_ref().unwrap().object;
        g.state.permanents[aura].as_mut().unwrap().attached_to =
            Some(AttachmentTarget::Permanent(elf));
        let hosts: Vec<_> = g
            .state
            .permanents
            .iter()
            .flatten()
            .map(|p| p.object)
            .filter(|&o| g.state[o].name == MARVIN)
            .collect();
        assert_eq!(hosts.len(), 4);
        for (object, name) in hosts
            .into_iter()
            .zip(["Gray Ogre", "Hill Giant", "Serra Angel"])
        {
            g.apply_continuous(
                None,
                PlayerId(0),
                [Affected::Object(object)],
                Modification::SetName(name.into()),
                EffectDuration::Indefinite,
            );
        }
    }
    // A landless opening hand can skip straight to the opponent's turn.
    if env.fixture_game_mut().state.turn.active_player != PlayerId(0) {
        env.scenario_refresh().unwrap();
        *env = until(env.fork().unwrap(), "first player's main phase", |e| {
            let turn = &e.fixture_game_mut().state.turn;
            turn.active_player == PlayerId(0) && turn.current_step_kind() == StepKind::Main
        });
    }
    env.fixture_game_mut().mana_payment[0] = ManaPayment::Auto;
    match r.state.as_str() {
        "marvin-donors" | "marvin-dependencies" | "analyst-dread" => (),
        "rip-powers" => {
            let id = permanent(env, RIP);
            let p = env.fixture_game_mut().state.permanents[id]
                .as_mut()
                .unwrap();
            p.tapped = true;
            p.change_counters(CounterKind::PlusOnePlusOne, r.size as i32 - 4);
        }
        "niko-shards" => {
            env.fixture_game_mut().state.players[0]
                .mana_pool
                .add(&Mana::parse("2"), None);
        }
        _ => unreachable!(),
    }
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "marvin-donors" | "marvin-dependencies" => {
            let mut targets = root.fork().unwrap();
            let host = permanent(&mut targets, MARVIN);
            choose(
                &mut targets,
                |a| matches!(a,Action::ActivateAbility{permanent,..} if *permanent==host),
            );
            points.push(("targets".into(), targets));
        }
        "niko-shards" => {
            let resolution = before_resolution(activate(root, NIKO, 0), false);
            let mut copies = follow(&resolution, &[("resolve", 0)]);
            let active_copies = |env: &mut Env| {
                env.fixture_game_mut()
                    .state
                    .effects
                    .iter()
                    .filter(|e| e.duration == EffectDuration::UntilNextEndStep)
                    .count()
            };
            assert_eq!(active_copies(&mut copies), r.size);
            let expiry = until(copies.fork().unwrap(), "end of second main", |e| {
                let g = e.fixture_game_mut();
                g.state.turn.current_step_kind() == StepKind::PostcombatMain
                    && g.state.priority.consecutive_passes == 1
            });
            let mut end = follow(&expiry, &[("resolve", 0)]);
            assert_eq!(active_copies(&mut end), 0);
            assert_eq!(
                end.fixture_game_mut().state.turn.current_step_kind(),
                StepKind::End
            );
            points.extend([
                ("resolution".into(), resolution),
                ("copies".into(), copies),
                ("before-expiry".into(), expiry),
                ("end".into(), end),
            ]);
        }
        "rip-powers" => {
            let select = |a: &Action| matches!(a, Action::SelectCard { .. });
            let mut pick = until(root.fork().unwrap(), "Rip reveal", |e| {
                actions(e).iter().any(select)
            });
            assert_eq!(
                actions(&mut pick).iter().filter(|a| select(a)).count()
                    + pick.fixture_game_mut().action_aliases().len(),
                r.size
            );
            let mut i = 0;
            while actions(&mut pick).iter().any(select) {
                points.push((format!("pick-{i}"), pick.fork().unwrap()));
                choose(&mut pick, select);
                i += 1;
            }
            assert!(i >= 3);
        }
        "analyst-dread" => {
            let mut env = root.fork().unwrap();
            for i in 0..2 {
                let pick = advance_to(follow(&env, &[("cast", 0)]), ActionSpaceKind::LookAndSelect);
                let order = follow(&pick, &[("choice", 0)]);
                assert_eq!(
                    order.action_space_kind(),
                    Some(ActionSpaceKind::OrderTriggers)
                );
                assert_eq!(order.action_count().unwrap(), r.size);
                let resolution = until(order.fork().unwrap(), "last Analyst", |e| {
                    let g = e.fixture_game_mut();
                    g.state.stack_objects.len() == 1 && g.state.priority.consecutive_passes == 1
                });
                env = settle(resolution.fork().unwrap());
                points.extend([
                    (format!("manifest-{i}"), pick),
                    (format!("order-{i}"), order),
                    (
                        if i == 0 {
                            "resolution"
                        } else {
                            "resolution-trigger"
                        }
                        .into(),
                        resolution,
                    ),
                ]);
            }
        }
        _ => unreachable!(),
    }
    points
}
