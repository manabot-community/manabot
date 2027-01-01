use super::{
    actions, before_resolution, first_action, follow, msh::choose, msh_connive::cast, settle,
    Action, ActionSpaceKind, CounterKind, Env, Recipe, Seat, State,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "eureka-rounds",
        "Eureka puts N Walls of Omens per seat, then resolves the draws",
    ),
    State::new(
        "dread-sacrifice",
        "Flash back Dread Return with N creatures for the three sacrifices",
    ),
    State::new(
        "command-stack",
        "Dromoka's Command above N Opts beside N creatures and enchantments",
    ),
    State::new(
        "command-sweep",
        "Pyroclasm hits N creatures under N Dromoka's Command shields",
    ),
    State::new(
        "borg-entry",
        "Deliver from Chaos exiles a Hill Giant under token doublers for N Borg",
    ),
    State::new("explore-lands", "Land offers after N Explore resolutions"),
];
const COMMAND: &str = "Dromoka's Command";

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "eureka-rounds" => {
            a.hand.push("Eureka".into());
            for seat in [a, b] {
                seat.hand.extend(vec!["Wall of Omens".into(); n]);
                seat.library_top = vec!["Plains".into(); n];
            }
        }
        "dread-sacrifice" => {
            a.graveyard = vec![
                "Dread Return".into(),
                "Hill Giant".into(),
                "Gray Ogre".into(),
            ];
            a.cycle(&["Gray Ogre", "token.goblin_1_1_r"], n);
        }
        "command-stack" => {
            a.hand = vec!["Opt".into(); n];
            a.hand.push(COMMAND.into());
            a.add("Gray Ogre", n);
            b.add("Hill Giant", n);
            b.add("Doubling Season", n);
        }
        "command-sweep" => {
            a.hand = vec![COMMAND.into(); n];
            a.hand.push("Pyroclasm".into());
            a.hand.push("Plains".into());
            b.add("Gray Ogre", n);
        }
        "borg-entry" => {
            assert!(n >= 4 && n.is_power_of_two());
            a.hand.push("Deliver from Chaos".into());
            a.add("Doubling Season", n.ilog2() as usize - 2);
            b.add("Hill Giant", 1);
            b.add("Authority of the Consuls", 1);
        }
        "explore-lands" => {
            a.hand = vec!["Explore".into(); n];
            a.library_top = vec!["Forest".into(); n];
        }
        _ => unreachable!(),
    }
}
pub(super) fn prepare(r: &Recipe, e: &mut Env) {
    let g = e.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let n = r.size;
    let pool = match r.state.as_str() {
        "eureka-rounds" => "GGGG".into(),
        "dread-sacrifice" => {
            for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
                if i < n / 2 {
                    p.change_counters(CounterKind::Quest, i as i32 + 1);
                }
            }
            return;
        }
        "command-stack" => format!("{}WG", "U".repeat(n)),
        "command-sweep" => format!("1RWG{}", "WG".repeat(n)),
        "borg-entry" => "WWWWB".into(),
        "explore-lands" => "GG".repeat(n),
        _ => unreachable!(),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(&pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    let n = r.size;
    match r.state.as_str() {
        "eureka-rounds" => {
            cast(&mut e, "Eureka");
            let start = before_resolution(e, false);
            let mut pick = follow(&start, &[("resolve", 0)]);
            let first = pick.fork().unwrap();
            for _ in 0..n {
                choose(&mut pick, |a| matches!(a, Action::SelectCard { .. }));
            }
            assert!(actions(&mut pick)
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. })));
            vec![
                ("first".into(), first),
                ("middle".into(), pick),
                ("resolve-batch".into(), start),
            ]
        }
        "dread-sacrifice" => vec![
            ("priority".into(), e),
            (
                "sacrifice".into(),
                follow(root, &[("cast", 0), ("choice", 0)]),
            ),
        ],
        "command-stack" => {
            for _ in 0..n {
                cast(&mut e, "Opt");
            }
            assert_eq!(e.fixture_game_mut().state.stack_objects.len(), n);
            let priority = e.fork().unwrap();
            cast(&mut e, COMMAND);
            choose(&mut e, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
            vec![("priority".into(), priority), ("second-mode".into(), e)]
        }
        "command-sweep" => {
            cast(&mut e, "Pyroclasm");
            for _ in 0..n {
                cast(&mut e, COMMAND);
                for mode in [0, 2] {
                    choose(
                        &mut e,
                        |a| matches!(a, Action::ChooseMode { mode: m, .. } if *m == mode),
                    );
                }
                while e.action_space_kind() != Some(ActionSpaceKind::Priority) {
                    choose(&mut e, |a| matches!(a, Action::ChooseTarget { .. }));
                }
                while e.fixture_game_mut().state.stack_objects.len() > 1 {
                    let pass = first_action(&mut e, "resolve").unwrap();
                    e.step(pass as i64).unwrap();
                }
            }
            vec![("resolve-batch".into(), before_resolution(e, false))]
        }
        "borg-entry" => {
            cast(&mut e, "Deliver from Chaos");
            vec![("resolution".into(), before_resolution(e, false))]
        }
        "explore-lands" => {
            for _ in 0..n {
                cast(&mut e, "Explore");
                e = settle(e);
            }
            assert!(first_action(&mut e, "land").is_some());
            vec![("priority".into(), e)]
        }
        _ => unreachable!(),
    }
}
