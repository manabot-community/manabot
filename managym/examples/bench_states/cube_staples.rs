use super::{
    actions, advance_to, follow, msh::choose, settle, Action, ActionSpaceKind, CounterKind, Env,
    Recipe, Seat, State, Target,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "valiant-history",
        "Lavaspur Boots targets N different creatures including Emberheart Challenger",
    ),
    State::new(
        "manifold-combat",
        "N Manifold Mouse triggers target among 2N Mice at beginning of combat",
    ),
    State::new(
        "map-targets",
        "N Maps from Get Lost beside N distinguishable creatures",
    ),
    State::new(
        "verge-fastland-mana",
        "Five Verges beside N basics cast Genesis Wave for N Kaladesh fastlands",
    ),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let seat = &mut seats[0];
    match name {
        "valiant-history" => {
            seat.add("Lavaspur Boots", 1);
            seat.add("Emberheart Challenger", 1);
            seat.add("Gray Ogre", n - 1);
        }
        "manifold-combat" => {
            seat.add("Manifold Mouse", n);
            seat.add("Emberheart Challenger", n);
        }
        "map-targets" => {
            seat.cycle(&["token.map"], n);
            seat.add("Gray Ogre", n);
        }
        "verge-fastland-mana" => {
            seat.cycle(
                &[
                    "Blazemire Verge",
                    "Thornspire Verge",
                    "Floodfarm Verge",
                    "Gloomlake Verge",
                    "Hushwood Verge",
                ],
                5,
            );
            seat.cycle(&["Forest", "Island", "Swamp", "Mountain", "Plains"], n);
            seat.hand.push("Genesis Wave".into());
            seat.library_top = [
                "Blooming Marsh",
                "Concealed Courtyard",
                "Inspiring Vantage",
                "Spirebluff Canal",
            ]
            .into_iter()
            .cycle()
            .take(n)
            .map(String::from)
            .collect();
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(recipe: &Recipe, env: &mut Env) {
    let game = env.fixture_game_mut();
    game.mana_payment[0] = ManaPayment::Auto;
    if recipe.state == "verge-fastland-mana" {
        return;
    }
    // Distinct counters keep otherwise interchangeable targets visible.
    let state = &mut *game.state;
    for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
        if matches!(
            state.objects[p.object.slot()].name.as_str(),
            "Gray Ogre" | "Emberheart Challenger" | "Manifold Mouse"
        ) {
            p.change_counters(CounterKind::Charge, i as i32);
        }
    }
    state.players[0]
        .mana_pool
        .add(&Mana::parse(&(recipe.size + 1).to_string()), None);
}

pub(super) fn checkpoints(root: &Env, recipe: &Recipe) -> Vec<(String, Env)> {
    let n = recipe.size;
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    match recipe.state.as_str() {
        "valiant-history" => {
            let mut env = root.fork().unwrap();
            let mut used = Vec::new();
            for _ in 0..n {
                let mut targets = follow(&env, &[("activate", 0)]);
                let id = actions(&mut targets)
                    .into_iter()
                    .find_map(|a| match a {
                        Action::ChooseTarget {
                            target: Target::Permanent(id),
                            ..
                        } if !used.contains(&id) => Some(id),
                        _ => None,
                    })
                    .unwrap();
                used.push(id);
                choose(
                    &mut targets,
                    |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == id),
                );
                env = settle(targets);
            }
            assert_eq!(
                env.fixture_game_mut().state.turn.targeted_this_turn.len(),
                n
            );
            rows.push(("repeat-equip".into(), follow(&env, &[("activate", 0)])));
            rows.push(("history".into(), env));
        }
        "manifold-combat" => {
            let targets = advance_to(root.fork().unwrap(), ActionSpaceKind::ChooseTarget);
            rows.push(("target".into(), targets.fork().unwrap()));
            rows.push((
                "keyword".into(),
                advance_to(targets, ActionSpaceKind::Modal),
            ));
        }
        "map-targets" => rows.push(("target".into(), follow(root, &[("activate", 0)]))),
        "verge-fastland-mana" => {
            let mut env = follow(root, &[("cast", 0)]);
            choose(
                &mut env,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == n),
            );
            let mut env = advance_to(env, ActionSpaceKind::LookAndSelect);
            for _ in 1..n {
                choose(&mut env, |a| matches!(a, Action::SelectCard { .. }));
            }
            rows.push(("last-land".into(), env));
        }
        _ => unreachable!(),
    }
    rows
}

#[test]
fn choices_reach_every_target_and_simultaneous_land() {
    let n = 4;
    for state in STATES {
        let recipe = super::recipe(state.name, n);
        for (label, mut env) in checkpoints(&super::build(&recipe), &recipe) {
            match label.as_str() {
                "target" | "repeat-equip" => {
                    let count = actions(&mut env)
                        .iter()
                        .filter(|a| matches!(a, Action::ChooseTarget { .. }))
                        .count();
                    assert_eq!(
                        count,
                        if state.name == "manifold-combat" {
                            2 * n
                        } else {
                            n
                        }
                    );
                }
                "last-land" => {
                    choose(&mut env, |a| matches!(a, Action::SelectCard { .. }));
                    let mut env = settle(env);
                    assert_eq!(
                        env.fixture_game_mut()
                            .state
                            .permanents
                            .iter()
                            .flatten()
                            .count(),
                        5 + 2 * n
                    );
                }
                _ => {}
            }
        }
    }
}
