use super::{actions, before_resolution, follow, hob, Action, Env, Recipe, Seat, State};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "smog-copies",
        "Chain of Smog after N copies targeting an empty hand",
    ),
    State::new("scheme-convoke", "Lethal Scheme with N potential convokers"),
    State::new(
        "dance-buyback",
        "Nth Corpse Dance with buyback through N noncreature cards",
    ),
    State::new("exhume-picks", "Exhume with N creatures in each graveyard"),
    State::new(
        "mirror-search",
        "Bargained Beseech the Mirror with N additional library cards",
    ),
    State::new(
        "glamer-targets",
        "Both Getaway Glamer modes among N creatures",
    ),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let spell = match name {
        "smog-copies" => "Chain of Smog",
        "scheme-convoke" => {
            seats[0].cycle(&["Gravecrawler", "Baleful Strix"], n);
            seats[1].add("Gray Ogre", 1);
            "Lethal Scheme"
        }
        "dance-buyback" => {
            seats[0].graveyard = vec!["Gray Ogre".into(); n];
            seats[0].graveyard.extend(vec!["Swamp".into(); n]);
            "Corpse Dance"
        }
        "exhume-picks" => {
            for s in seats.iter_mut() {
                s.graveyard = hob::vanilla_creatures(n);
            }
            "Exhume"
        }
        "mirror-search" => {
            seats[0].add("Prophetic Prism", 1);
            seats[0].library_top = hob::vanilla_creatures(n);
            "Beseech the Mirror"
        }
        "glamer-targets" => {
            seats[1].cycle(&["Gray Ogre", "Hill Giant", "token.soldier"], n);
            "Getaway Glamer"
        }
        _ => unreachable!(),
    };
    seats[0].hand.push(spell.into());
    seats[1].add("Mountain", 1);
    seats[1].hand.push("Lightning Bolt".into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let game = env.fixture_game_mut();
    game.mana_payment[0] = ManaPayment::Auto;
    let pool = match r.state.as_str() {
        "scheme-convoke" => return,
        "dance-buyback" => "B".repeat(5 * r.size),
        "glamer-targets" => "WWWW".into(),
        "mirror-search" => "BBBB".into(),
        _ => "BB".into(),
    };
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse(&pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut result = vec![("priority".into(), root.fork().unwrap())];
    let mut env = follow(root, &[("cast", 0)]);
    let name = r.state.as_str();
    match name {
        "smog-copies" => {
            env = follow(&env, &[("choice", 0)]);
            for _ in 0..r.size {
                let copy = follow(
                    &before_resolution(env, false),
                    &[("resolve", 0), ("choice", 0)],
                );
                // Keep targeting the caster, leaving the opposing response available.
                env = follow(&copy, &[("choice", 1)]);
            }
        }
        "scheme-convoke" => {
            env = follow(&env, &[("choice", 0)]);
            assert!(actions(&mut env)
                .iter()
                .any(|a| matches!(a, Action::WaterbendTap { .. })));
            result.push(("tap".into(), env.fork().unwrap()));
        }
        "dance-buyback" => {
            for _ in 1..r.size {
                let paid = follow(&env, &[("choice", 0)]);
                env = follow(
                    &before_resolution(paid, false),
                    &[("resolve", 0), ("cast", 0)],
                );
            }
            env = follow(&env, &[("choice", 0)]);
        }
        "glamer-targets" => {
            env = follow(&env, &[("choice", 0), ("choice", 0)]);
            result.push(("exile".into(), env.fork().unwrap()));
            env = follow(&env, &[("choice", 0)]);
            result.push(("destroy".into(), env.fork().unwrap()));
            env = follow(&env, &[("choice", 1)]);
        }
        "mirror-search" => env = follow(&env, &[("choice", 0)]),
        "exhume-picks" => {}
        _ => unreachable!(),
    }
    let resolution = before_resolution(env, false);
    if !matches!(name, "dance-buyback" | "glamer-targets") {
        let first = follow(&resolution, &[("resolve", 0)]);
        let (label, next) = match name {
            "smog-copies" => ("copy", Some("redirect")),
            "scheme-convoke" => {
                assert_eq!(first.action_count().unwrap(), 4);
                ("conniver", None)
            }
            "exhume-picks" => ("active", Some("nonactive")),
            "mirror-search" => ("library", Some("cast-found")),
            _ => unreachable!(),
        };
        if let Some(next) = next {
            result.push((next.into(), follow(&first, &[("choice", 0)])));
        }
        result.push((label.into(), first));
    }
    result.push(("resolution".into(), resolution));
    result
}
