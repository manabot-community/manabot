use super::{
    advance_to, before_resolution, follow, msh::choose, Action, ActionSpaceKind, Env, Recipe, Seat,
    State,
};
use managym::state::player::ManaPayment;

pub(super) const STATES: &[State] = &[
    State::new(
        "triome-dual-mana",
        "Cosmic Spider-Man with N untapped tri-lands and N original duals",
    ),
    State::new(
        "fetch-typed-library",
        "Bloodstained Mire finds N typed nonbasics among N misses and the fixed Plains",
    ),
    State::new(
        "fetch-surveil-triggers",
        "Splendid Reclamation returns N surveil lands together",
    ),
    State::new(
        "triome-cycling-hand",
        "N tri-lands with cycling mana and a land play available",
    ),
];

const TRIOMES: &[&str] = &[
    "Indatha Triome",
    "Ketria Triome",
    "Raugrin Triome",
    "Savai Triome",
    "Zagoth Triome",
    "Jetmir's Garden",
    "Raffine's Tower",
    "Spara's Headquarters",
    "Xander's Lounge",
    "Ziatora's Proving Ground",
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let seat = &mut seats[0];
    match name {
        "triome-dual-mana" => {
            seat.cycle(TRIOMES, n);
            seat.cycle(
                &[
                    "Badlands",
                    "Bayou",
                    "Plateau",
                    "Savannah",
                    "Scrubland",
                    "Underground Sea",
                ],
                n,
            );
            seat.hand.push("Cosmic Spider-Man".into());
        }
        "triome-cycling-hand" => {
            seat.add("Plains", 3);
            seat.hand = TRIOMES
                .iter()
                .cycle()
                .take(n)
                .map(|s| s.to_string())
                .collect();
        }
        "fetch-typed-library" => {
            seat.add("Bloodstained Mire", 1);
            for hit in [
                "Bayou",
                "Plateau",
                "Underground Mortuary",
                "Thundering Falls",
                "Savai Triome",
                "Ketria Triome",
            ]
            .iter()
            .cycle()
            .take(n)
            {
                seat.library_top
                    .extend([hit.to_string(), "Savannah".into()]);
            }
        }
        "fetch-surveil-triggers" => {
            seat.add("Forest", 4);
            seat.hand.push("Splendid Reclamation".into());
            seat.graveyard = [
                "Commercial District",
                "Hedge Maze",
                "Meticulous Archive",
                "Raucous Theater",
                "Thundering Falls",
                "Underground Mortuary",
            ]
            .iter()
            .cycle()
            .take(n)
            .map(|s| s.to_string())
            .collect();
        }
        _ => unreachable!(),
    }
    if matches!(name, "fetch-typed-library" | "fetch-surveil-triggers") {
        seats[1].add("Mountain", 1);
        seats[1].hand.push("Lightning Bolt".into());
    }
}

pub(super) fn prepare(_: &Recipe, env: &mut Env) {
    env.fixture_game_mut().mana_payment[0] = ManaPayment::Auto;
}

pub(super) fn checkpoints(root: &Env, recipe: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    match recipe.state.as_str() {
        "triome-dual-mana" => {
            let mut manual = root.fork().unwrap();
            manual.fixture_game_mut().mana_payment[0] = ManaPayment::Manual;
            rows.push(("payment".into(), follow(&manual, &[("cast", 0)])));
        }
        "fetch-typed-library" | "fetch-surveil-triggers" => {
            let search = recipe.state == "fetch-typed-library";
            let start = if search { "activate" } else { "cast" };
            let resolution = before_resolution(follow(root, &[(start, 0)]), false);
            rows.push(("resolution".into(), resolution.fork().unwrap()));
            if search {
                rows.push((
                    "search".into(),
                    advance_to(resolution, ActionSpaceKind::LookAndSelect),
                ));
            } else {
                let order = advance_to(resolution, ActionSpaceKind::OrderTriggers);
                rows.push(("order".into(), order.fork().unwrap()));
                let mut look = advance_to(order, ActionSpaceKind::LookAndSelect);
                rows.push(("first-surveil".into(), look.fork().unwrap()));
                for _ in 1..recipe.size {
                    choose(&mut look, |a| matches!(a, Action::Decline { .. }));
                    look = advance_to(look, ActionSpaceKind::LookAndSelect);
                }
                rows.push(("last-surveil".into(), look));
            }
        }
        "triome-cycling-hand" => {}
        _ => unreachable!(),
    }
    rows
}

#[test]
fn land_choices_track_copies_and_distinct_sources() {
    for state in STATES {
        for &n in state.sizes {
            let recipe = super::recipe(state.name, n);
            for (label, mut env) in checkpoints(&super::build(&recipe), &recipe) {
                let offers = super::actions(&mut env);
                match (state.name, label.as_str()) {
                    ("triome-cycling-hand", "priority") => {
                        let raw = super::benchmark_layers::actions(
                            env.fixture_game_mut(),
                            super::PlayerId(0),
                        );
                        for (choices, count) in [(&raw, n), (&offers, n.min(TRIOMES.len()))] {
                            assert_eq!(
                                choices
                                    .iter()
                                    .filter(|a| matches!(a, Action::PlayLand { .. }))
                                    .count(),
                                count
                            );
                            assert_eq!(
                                choices
                                    .iter()
                                    .filter(|a| matches!(a, Action::ActivateCardAbility { .. }))
                                    .count(),
                                count
                            );
                        }
                    }
                    (_, "search") => assert_eq!(
                        offers
                            .iter()
                            .filter(|a| matches!(a, Action::SelectCard { .. }))
                            .count(),
                        n
                    ),
                    (_, "order") => assert_eq!(offers.len(), n),
                    (_, "first-surveil" | "last-surveil") => assert_eq!(offers.len(), 2),
                    (_, "payment") => assert_eq!(offers.len(), n.min(TRIOMES.len()) + n.min(6) + 1),
                    _ => {}
                }
            }
        }
    }
}
