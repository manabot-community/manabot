use super::{actions, follow, settle, Action, CounterKind, Env, Recipe, Seat, State};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new("deluge-life", "Toxic Deluge with N life and three Swamps"),
    State::new(
        "arena-exert",
        "Gray Ogre with N Arenas of Glory and two Mountains",
    ),
    State::new(
        "woodland-targets",
        "Shifting Woodland with N distinct permanents and delirium",
    ),
    State::new(
        "woodland-copies",
        "N Shifting Woodlands become copies of graveyard permanents",
    ),
    State::new(
        "frog-costs",
        "Psychic Frog with N cards in hand and N in the graveyard",
    ),
    State::new(
        "lavamancer-costs",
        "Grim Lavamancer with N cards in the graveyard",
    ),
    State::new(
        "halfling-legend",
        "Cosmic Spider-Man with N Delighted Halflings and N Birds of Paradise",
    ),
    State::new(
        "halfling-ordinary",
        "Dreadwing Scavenger with N Delighted Halflings and N Birds of Paradise",
    ),
];

// Distinct names keep target and discard choices from collapsing.
fn permanents(n: usize) -> Vec<String> {
    [
        "Gray Ogre",
        "Birds of Paradise",
        "Elvish Mystic",
        "Llanowar Elves",
        "Psychic Frog",
        "Grim Lavamancer",
        "Sylvan Safekeeper",
        "Delighted Halfling",
        "Deathrite Shaman",
        "Badgermole Cub",
        "Tiger-Seal",
        "Fog Bank",
        "Helpful Hunter",
        "Kyoshi Warriors",
        "Hinterland Sanctifier",
        "Felidar Savior",
    ]
    .into_iter()
    .cycle()
    .take(n)
    .map(String::from)
    .collect()
}

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let s = &mut seats[0];
    match name {
        "deluge-life" => {
            s.add("Swamp", 3);
            s.hand.push("Toxic Deluge".into());
        }
        "arena-exert" => {
            s.add("Mountain", 2);
            s.add("Arena of Glory", n);
            s.hand.push("Gray Ogre".into());
        }
        "woodland-targets" | "woodland-copies" => {
            let copies = name == "woodland-copies";
            // Keep priority after the last copy resolves with trivial skipping enabled.
            if copies {
                s.hand.push("Forest".into());
            }
            s.add("Shifting Woodland", if copies { n } else { 1 });
            s.graveyard = permanents(if copies { 1 } else { n });
            s.graveyard
                .extend(["Sol Ring", "Lightning Bolt", "Mountain"].map(String::from));
        }
        "frog-costs" => {
            s.add("Psychic Frog", 1);
            s.hand = permanents(n);
            s.graveyard = permanents(n);
        }
        "lavamancer-costs" => {
            s.add("Grim Lavamancer", 1);
            s.graveyard = permanents(n);
        }
        "halfling-legend" | "halfling-ordinary" => {
            s.add("Delighted Halfling", n);
            s.add("Birds of Paradise", n);
            s.hand.push(
                if name == "halfling-legend" {
                    "Cosmic Spider-Man"
                } else {
                    "Dreadwing Scavenger"
                }
                .into(),
            );
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    let p = &mut g.state.players[0];
    match r.state.as_str() {
        "deluge-life" => p.life = r.size as i32,
        "woodland-targets" | "woodland-copies" => {
            g.mana_payment[0] = ManaPayment::Auto;
            let count = if r.state == "woodland-copies" {
                r.size
            } else {
                1
            };
            p.mana_pool.add(&Mana::parse(&"GGGG".repeat(count)), None);
        }
        "lavamancer-costs" => p.mana_pool.add(&Mana::parse("R"), None),
        "arena-exert" | "halfling-legend" | "halfling-ordinary" => {
            g.mana_payment[0] = ManaPayment::Manual;
            // Keep payment offers distinct even for identical mana sources.
            for (i, source) in g.state.permanents.iter_mut().flatten().enumerate() {
                source.change_counters(CounterKind::PlusOnePlusOne, i as i32);
            }
        }
        _ => {}
    }
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "deluge-life" => {
            let mut x = follow(root, &[("cast", 0)]);
            assert_eq!(actions(&mut x).len(), r.size + 1);
            rows.push(("choose-x".into(), x));
        }
        "arena-exert" => {
            let payment = follow(root, &[("cast", 0)]);
            rows.push(("upfront".into(), follow(&payment, &[("activate", 0)])));
            rows.push(("payment".into(), payment));
        }
        "halfling-legend" | "halfling-ordinary" => {
            rows.push(("payment".into(), follow(root, &[("cast", 0)])));
        }
        "woodland-targets" => rows.push(("target".into(), follow(root, &[("activate", 0)]))),
        "woodland-copies" => {
            let mut env = root.fork().unwrap();
            for _ in 0..r.size {
                env = settle(follow(&env, &[("activate", 0), ("choice", 0)]));
            }
            rows.push(("copied".into(), env));
        }
        "frog-costs" | "lavamancer-costs" => {
            let frog = r.state == "frog-costs";
            let mut env = if frog {
                rows.push(("discard".into(), follow(root, &[("activate", 0)])));
                follow(root, &[("activate", 1)])
            } else {
                follow(root, &[("activate", 0), ("choice", 0)])
            };
            for i in 1..=if frog { 3 } else { 2 } {
                assert!(matches!(actions(&mut env)[0], Action::SelectCard { .. }));
                rows.push((format!("exile-{i}"), env.fork().unwrap()));
                env.step(0).unwrap();
            }
        }
        _ => unreachable!(),
    }
    rows
}
