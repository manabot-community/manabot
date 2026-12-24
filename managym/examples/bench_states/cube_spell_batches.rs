use super::{
    actions, before_resolution, follow, msh::choose, Action, Env, PlayerId, Recipe, Seat, State,
    Target,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "replenish-auras",
        "Replenish returns N enchantments, half Pacifisms with N legal hosts",
    ),
    State::new(
        "wrath-energy",
        "Wrath of the Skies spends N energy to destroy N permanents including Blood Artist",
    ),
    State::new(
        "turnabout-tap",
        "Turnabout taps the lands among N opposing permanents",
    ),
    State::new(
        "quandrix-shuffle",
        "Quandrix Command bounces a creature and shuffles three of N graveyard cards",
    ),
    State::new(
        "rage-lands",
        "Worldsoul's Rage puts N lands from hand and graveyard beside Tireless Tracker",
    ),
];

// Distinct names keep equivalent actions from collapsing during target selection.
fn lands(n: usize) -> Vec<String> {
    [
        "Forest",
        "Plains",
        "Island",
        "Mountain",
        "Swamp",
        "Wastes",
        "Badlands",
        "Bayou",
        "Plateau",
        "Savannah",
        "Scrubland",
        "Taiga",
        "Tropical Island",
        "Tundra",
        "Underground Sea",
        "Volcanic Island",
    ]
    .into_iter()
    .cycle()
    .take(n)
    .map(String::from)
    .collect()
}

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.hand.push("Lightning Bolt".into());
    b.add("Mountain", 1);
    let spell = match name {
        "replenish-auras" => {
            b.add("Gray Ogre", n);
            a.graveyard = ["Pacifism", "Honor of the Pure"]
                .into_iter()
                .cycle()
                .take(n)
                .map(String::from)
                .collect();
            "Replenish"
        }
        "wrath-energy" => {
            b.add("Blood Artist", 1);
            b.cycle(
                &[
                    "Tormod's Crypt",
                    "Gray Ogre",
                    "Honor of the Pure",
                    "Hill Giant",
                ],
                n - 1,
            );
            "Wrath of the Skies"
        }
        "turnabout-tap" => {
            b.cycle(&["Gray Ogre", "Sol Ring", "Forest"], n - 1);
            "Turnabout"
        }
        "quandrix-shuffle" => {
            b.cycle(&["Gray Ogre", "Hill Giant"], 2);
            b.graveyard = lands(n);
            "Quandrix Command"
        }
        "rage-lands" => {
            a.add("Tireless Tracker", 1);
            a.hand = lands(n);
            a.graveyard = a.hand.split_off(n / 2);
            "Worldsoul's Rage"
        }
        _ => unreachable!(),
    };
    a.hand.push(spell.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let pool = match r.state.as_str() {
        "replenish-auras" => "3W".into(),
        "wrath-energy" => format!("{}WW", r.size),
        "turnabout-tap" => "2UU".into(),
        "quandrix-shuffle" => "1GU".into(),
        "rage-lands" => format!("{}RG", r.size),
        _ => unreachable!(),
    };
    let g = env.fixture_game_mut();
    g.mana_payment = [ManaPayment::Auto; 2];
    g.state.players[0].mana_pool.add(&Mana::parse(&pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    let mut e = follow(root, &[("cast", 0)]);
    let mode =
        |e: &mut Env, m: usize| choose(e, |a| matches!(a,Action::ChooseMode{mode,..} if *mode==m));
    let opponent = |e: &mut Env| {
        choose(e, |a| {
            matches!(
                a,
                Action::ChooseTarget {
                    target: Target::Player(PlayerId(1)),
                    ..
                }
            )
        })
    };
    match r.state.as_str() {
        "wrath-energy" => mode(&mut e, r.size),
        "rage-lands" => {
            mode(&mut e, r.size);
            opponent(&mut e);
        }
        "turnabout-tap" => opponent(&mut e),
        "quandrix-shuffle" => {
            mode(&mut e, 0);
            points.push(("second-mode".into(), e.fork().unwrap()));
            mode(&mut e, 3);
            choose(&mut e, |a| {
                matches!(
                    a,
                    Action::ChooseTarget {
                        target: Target::Permanent(_),
                        ..
                    }
                )
            });
            points.push(("owner".into(), e.fork().unwrap()));
            opponent(&mut e);
            for i in 0..3 {
                points.push((format!("grave-{i}"), e.fork().unwrap()));
                choose(&mut e, |a| {
                    matches!(
                        a,
                        Action::ChooseTarget {
                            target: Target::GraveyardCard(_),
                            ..
                        }
                    )
                });
            }
        }
        _ => (),
    }
    let resolution = before_resolution(e, false);
    let mut choice = follow(&resolution, &[("resolve", 0)]);
    if matches!(r.state.as_str(), "replenish-auras" | "rage-lands") {
        points.push(("resolve-batch".into(), resolution.fork().unwrap()));
    }
    points.push(("resolution".into(), resolution));
    match r.state.as_str() {
        "wrath-energy" => {
            assert_eq!(actions(&mut choice).len(), r.size + 1);
            points.push(("payment".into(), choice));
        }
        "turnabout-tap" => {
            mode(&mut choice, 2);
            points.push(("tap".into(), choice));
        }
        "replenish-auras" => {
            for _ in 1..r.size / 2 {
                choice.step(0).unwrap();
            }
            assert_eq!(actions(&mut choice).len(), r.size);
            points.push(("last-aura".into(), choice));
        }
        "rage-lands" => {
            for _ in 1..r.size {
                choose(&mut choice, |a| matches!(a, Action::SelectCard { .. }));
            }
            points.push(("last-land".into(), choice));
        }
        _ => (),
    }
    points
}
