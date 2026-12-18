use super::{
    advance_to, before_resolution, follow, msh::choose, Action, ActionSpaceKind, Env, Recipe, Seat,
    State,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "horizon-mana",
        "Cosmic Spider-Man with N Horizon lands and one Mountain",
    ),
    State::new(
        "fastlands-two",
        "Splendid Reclamation returns N fastlands beside two Forests",
    ),
    State::new(
        "fastlands-three",
        "Splendid Reclamation returns N fastlands beside three Forests",
    ),
    State::new(
        "landscape-cycling",
        "N Landscapes in hand with WUBRG and a land play",
    ),
    State::new(
        "landscape-search",
        "Bountiful Landscape finds N basics among N misses and fixed Plains",
    ),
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

const LANDSCAPES: &[&str] = &[
    "Bountiful Landscape",
    "Deceptive Landscape",
    "Foreboding Landscape",
    "Sheltering Landscape",
    "Tranquil Landscape",
    "Twisted Landscape",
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
        "horizon-mana" => {
            seat.add("Mountain", 1); // Keep WUBRG payable even at N=4.
            seat.cycle(
                &[
                    "Horizon Canopy",
                    "Fiery Islet",
                    "Nurturing Peatland",
                    "Silent Clearing",
                    "Waterlogged Grove",
                ],
                n,
            );
            seat.hand.push("Cosmic Spider-Man".into());
        }
        "fastlands-two" | "fastlands-three" => {
            seat.add("Forest", if name == "fastlands-two" { 2 } else { 3 });
            seat.hand.push("Splendid Reclamation".into());
            seat.graveyard = [
                "Blackcleave Cliffs",
                "Copperline Gorge",
                "Darkslick Shores",
                "Razorverge Thicket",
                "Seachrome Coast",
                "Botanical Sanctum",
            ]
            .into_iter()
            .cycle()
            .take(n)
            .map(String::from)
            .collect();
        }
        "landscape-cycling" => {
            seat.cycle(&["Plains", "Island", "Swamp", "Mountain", "Forest"], 5);
            seat.hand = LANDSCAPES
                .iter()
                .cycle()
                .take(n)
                .map(|s| s.to_string())
                .collect();
        }
        "landscape-search" => {
            seat.add("Bountiful Landscape", 1);
            for i in 0..n {
                seat.library_top.extend([
                    ["Forest", "Island", "Mountain"][i % 3].into(),
                    ["Savannah", "Ketria Triome", "Plains", "Swamp"][i % 4].into(),
                ]);
            }
        }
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
    if matches!(
        name,
        "landscape-search"
            | "fastlands-two"
            | "fastlands-three"
            | "fetch-typed-library"
            | "fetch-surveil-triggers"
    ) {
        seats[1].add("Mountain", 1);
        seats[1].hand.push("Lightning Bolt".into());
    }
}

pub(super) fn prepare(recipe: &Recipe, env: &mut Env) {
    let game = env.fixture_game_mut();
    game.mana_payment[0] = ManaPayment::Auto;
    let pool = match recipe.state.as_str() {
        "fastlands-two" => "GG",
        "fastlands-three" => "G",
        _ => return,
    };
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, recipe: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    match recipe.state.as_str() {
        "horizon-mana" | "triome-dual-mana" => {
            let mut manual = root.fork().unwrap();
            manual.fixture_game_mut().mana_payment[0] = ManaPayment::Manual;
            rows.push(("payment".into(), follow(&manual, &[("cast", 0)])));
        }
        "landscape-search"
        | "fastlands-two"
        | "fastlands-three"
        | "fetch-typed-library"
        | "fetch-surveil-triggers" => {
            let search = matches!(
                recipe.state.as_str(),
                "fetch-typed-library" | "landscape-search"
            );
            let start = if search { "activate" } else { "cast" };
            let resolution = before_resolution(follow(root, &[(start, 0)]), false);
            rows.push(("resolution".into(), resolution.fork().unwrap()));
            if search {
                rows.push((
                    "search".into(),
                    advance_to(resolution, ActionSpaceKind::LookAndSelect),
                ));
            } else if recipe.state == "fetch-surveil-triggers" {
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
        "landscape-cycling" | "triome-cycling-hand" => {}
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
                    ("landscape-cycling" | "triome-cycling-hand", "priority") => {
                        let lands = if state.name == "landscape-cycling" {
                            LANDSCAPES
                        } else {
                            TRIOMES
                        };
                        let raw = super::benchmark_layers::actions(
                            env.fixture_game_mut(),
                            super::PlayerId(0),
                        );
                        for (choices, count) in [(&raw, n), (&offers, n.min(lands.len()))] {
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
                    ("triome-dual-mana", "payment") => {
                        assert_eq!(offers.len(), n.min(TRIOMES.len()) + n.min(6) + 1)
                    }
                    _ => {}
                }
            }
        }
    }
}

#[test]
fn horizon_draw_offers_replay_after_the_fixed_payer_is_spent() {
    use managym::agent::RestoreOptions;
    let mut live = follow(
        &super::build(&super::recipe("horizon-mana", 8)),
        &[("activate", 0)],
    );
    let mut replay = live
        .snapshot()
        .unwrap()
        .restore(RestoreOptions::exact(None))
        .unwrap();
    let offers = super::actions(&mut live);
    assert_eq!(offers, super::actions(&mut replay));
    assert_eq!(
        super::benchmark_layers::actions(live.fixture_game_mut(), super::PlayerId(0))
            .iter()
            .filter(|action| matches!(action, Action::ActivateAbility { .. }))
            .count(),
        7
    );
    #[cfg(feature = "python")]
    for viewer in 0..2 {
        for frames in [false, true] {
            assert_eq!(
                live.policy_input_for_player(viewer, 512, frames).unwrap(),
                replay.policy_input_for_player(viewer, 512, frames).unwrap()
            );
        }
    }
    let index = super::first_action(&mut live, "activate").unwrap() as i64;
    live.step(index).unwrap();
    replay.step(index).unwrap();
    assert_eq!(live.state_digest().unwrap(), replay.state_digest().unwrap());
}
