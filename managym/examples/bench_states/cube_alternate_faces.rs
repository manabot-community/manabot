use super::{
    actions, before_resolution, damage, follow,
    msh::{choose, permanent},
    settle, until, Action, CounterKind, Env, PlayerId, Recipe, Seat, State,
};
use managym::{
    flow::zones::TransformCause,
    state::{card::SpellProfile, mana::Mana, player::ManaPayment},
};

const OGRE: &str = "Gray Ogre";
const BOLT: &str = "Lightning Bolt";
const SMITHY: &str = "Thousand Moons Smithy";
const HELIOD: &str = "Heliod, the Radiant Dawn";
const SAGA: &str = "Vorinclex";

pub(super) const STATES: &[State] = &[
    State::new(
        "barracks-gnomes",
        "Barracks of the Thousand and N Plains pay for an artifact beside N Gnome Soldiers",
    ),
    State::new(
        "heliod-flash",
        "Heliod offers N creatures on the opponent's turn after N opposing draws",
    ),
    State::new(
        "zilortha-damage",
        "N blocked Ogres under Zilortha choose whether to assign as unblocked",
    ),
    State::new(
        "shatterskull-shares",
        "Shatterskull Smashing at X=N divides damage between two of N creatures",
    ),
    State::new(
        "evolution-counters",
        "The Grand Evolution divides seven counters among creatures chosen from N",
    ),
    State::new(
        "evolution-fights",
        "The Grand Evolution grants N fight activations facing N targets",
    ),
    State::new(
        "cellar-wrath",
        "Forgotten Cellar permits N graveyard spells and exiles N creatures dying together",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.hand.push(BOLT.into());
    match name {
        "barracks-gnomes" => {
            a.add(SMITHY, 1);
            a.add("Plains", n);
            a.cycle(&["token.gnome_soldier_star_star_w_artifact"], n);
            a.hand.push("Sol Ring".into());
        }
        "heliod-flash" => {
            b.add(HELIOD, 1);
            b.hand = vec![OGRE.into(); n];
            a.hand.push(BOLT.into());
            a.library_top = vec!["Plains".into(); n];
        }
        "zilortha-damage" => {
            a.add("Zilortha, Apex of Ikoria", 1);
            a.add(OGRE, n);
            b.add(OGRE, n);
            a.add("Mountain", 1);
            b.add("Mountain", 1);
            a.hand.push(BOLT.into());
        }
        "shatterskull-shares" => {
            a.hand.push("Shatterskull Smashing".into());
            b.add(OGRE, n);
        }
        "evolution-counters" | "evolution-fights" => {
            a.add(SAGA, 1);
            a.add(OGRE, n);
            a.add("Mountain", 1);
            a.hand.push(BOLT.into());
            if name == "evolution-fights" {
                b.add(OGRE, n);
            }
        }
        "cellar-wrath" => {
            a.hand = vec![
                "Walk-In Closet // Forgotten Cellar".into(),
                "Day of Judgment".into(),
            ];
            a.graveyard = vec![BOLT.into(); n];
            a.add(OGRE, n);
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let name = r.state.as_str();
    let front = match name {
        "barracks-gnomes" => Some(SMITHY),
        "heliod-flash" => Some(HELIOD),
        "evolution-counters" | "evolution-fights" => Some(SAGA),
        _ => None,
    };
    if let Some(card) = front {
        let id = permanent(env, card);
        let g = env.fixture_game_mut();
        g.transform_permanent(id, TransformCause::Instruction);
        if card == SAGA {
            g.state.permanents[id].as_mut().unwrap().change_counters(
                CounterKind::Lore,
                if name == "evolution-fights" { 2 } else { 1 },
            );
        }
    }
    if name == "zilortha-damage" {
        let id = permanent(env, "Zilortha, Apex of Ikoria");
        env.fixture_game_mut().state.permanents[id]
            .as_mut()
            .unwrap()
            .tapped = true;
    }
    let g = env.fixture_game_mut();
    g.state.players[1].mana_pool.add(&Mana::parse("R"), None);
    if name == "heliod-flash" {
        g.draw_cards(PlayerId(0), r.size);
    }
    if matches!(
        name,
        "shatterskull-shares" | "evolution-counters" | "evolution-fights" | "zilortha-damage"
    ) {
        // Keep distinct target, activation and block choices.
        for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
            p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
        }
    }
    let pool = match name {
        "shatterskull-shares" => "R".repeat(r.size + 2),
        "cellar-wrath" => "GGWWWWWWWRRR".into(),
        "heliod-flash" => "R".into(),
        _ => return,
    };
    g.mana_payment[0] = ManaPayment::Auto;
    g.state.players[0].mana_pool.add(&Mana::parse(&pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    match r.state.as_str() {
        "barracks-gnomes" => vec![
            ("priority".into(), e),
            ("payment".into(), follow(root, &[("cast", 0)])),
        ],
        "heliod-flash" => vec![("flash".into(), follow(root, &[("resolve", 0)]))],
        "zilortha-damage" => {
            let pass = damage(root).unwrap();
            let first = follow(&pass, &[("damage", 0)]);
            // Separate replaying earlier assignments from dealing damage.
            let late = follow(&first, &vec![("choice", 0); r.size - 2]);
            let last = follow(&late, &[("choice", 0)]);
            vec![
                ("damage".into(), pass),
                ("first".into(), first),
                ("penultimate".into(), late),
                ("last".into(), last),
            ]
        }
        "shatterskull-shares" | "evolution-counters" => {
            let saga = r.state == "evolution-counters";
            if saga {
                e = until(e, "chapter II", |env| {
                    actions(env)
                        .iter()
                        .any(|a| matches!(a, Action::ChooseTarget { .. }))
                });
            } else {
                e = follow(root, &[("cast", 0)]);
                choose(
                    &mut e,
                    |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == r.size),
                );
            }
            let mut shares = e.fork().unwrap();
            for _ in 0..2 {
                choose(&mut shares, |a| matches!(a, Action::ChooseTarget { .. }));
            }
            if saga {
                choose(&mut shares, |a| matches!(a, Action::Decline { .. }));
            }
            vec![("targets".into(), e), ("shares".into(), shares)]
        }
        "evolution-fights" => {
            let fights = until(e, "chapter III", |env| {
                actions(env)
                    .iter()
                    .any(|a| matches!(a, Action::ActivateAbility { .. }))
            });
            let targets = follow(&fights, &[("activate", 0)]);
            vec![("fights".into(), fights), ("targets".into(), targets)]
        }
        "cellar-wrath" => {
            choose(&mut e, |a| {
                matches!(
                    a,
                    Action::CastSpell {
                        profile: SpellProfile::SplitRight,
                        ..
                    }
                )
            });
            let mut grave = settle(e);
            let mut cast = grave.fork().unwrap();
            let game = grave.fixture_game_mut();
            choose(
                &mut cast,
                |a| matches!(a, Action::CastSpell { object, .. } if game.state[*object].name == "Day of Judgment"),
            );
            let wrath = before_resolution(cast, false);
            vec![("graveyard".into(), grave), ("resolution".into(), wrath)]
        }
        _ => unreachable!(),
    }
}

#[test]
fn alternate_faces_reach_their_decisions() {
    for state in STATES {
        for &n in state.sizes {
            let recipe = super::recipe(state.name, n);
            for (point, mut env) in checkpoints(&super::build(&recipe), &recipe) {
                let width = match (state.name, point.as_str()) {
                    ("zilortha-damage", "first" | "penultimate" | "last") => 2,
                    ("shatterskull-shares", "targets") => n + 1,
                    ("shatterskull-shares", "shares") => {
                        if n < 6 {
                            n - 1
                        } else {
                            2 * n - 1
                        }
                    }
                    ("evolution-counters", "shares") => 6,
                    ("evolution-counters" | "evolution-fights", "targets") => n,
                    ("cellar-wrath", "resolution") => {
                        let mut after = follow(&env, &[("resolve", 0)]);
                        // Creatures and the resolving spell all go to exile.
                        assert_eq!(
                            after
                                .fixture_game_mut()
                                .state
                                .zones
                                .size(super::ZoneType::Exile, PlayerId(0)),
                            n + 1
                        );
                        continue;
                    }
                    ("evolution-fights", "fights") => {
                        assert_eq!(
                            actions(&mut env)
                                .iter()
                                .filter(|a| matches!(a, Action::ActivateAbility { .. }))
                                .count(),
                            n
                        );
                        continue;
                    }
                    _ => {
                        assert!(actions(&mut env).len() > 1);
                        continue;
                    }
                };
                assert_eq!(
                    actions(&mut env).len(),
                    width,
                    "{} {point} at {n}",
                    state.name
                );
            }
        }
    }
}
