use super::{
    actions, advance_to, follow,
    hob::{distinct_cards, vanilla_creatures},
    msh::{choose, permanent},
    Action, ActionSpaceKind, CounterKind, Env, Recipe, Seat, State, Target,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "cryptbreaker-army",
        "Cryptbreaker taps three among N distinct Zombies and itself",
    ),
    State::new(
        "cryptbreaker-tokens",
        "Cryptbreaker beside N interchangeable Zombie tokens",
    ),
    State::new(
        "adversary-copies",
        "Bloodthirsty Adversary pays N times for N distinct cheap spells",
    ),
    State::new(
        "free-outlets",
        "Carrion Feeder and Woe Strider beside N distinct creatures",
    ),
    State::new(
        "ferox-evidence",
        "Lightning Bolt targets Axebane Ferox with a Hill Giant and N-1 distinct lands available as evidence",
    ),
    State::new(
        "augur-coven",
        "Augur of Autumn beside N creatures with a castable Gray Ogre on top",
    ),
    State::new(
        "mentor-counters",
        "Dragonsguard Elite doubles one counter under Doubling Season and N Conclave Mentors",
    ),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let [s, opp] = seats;
    opp.add("Mountain", 1);
    opp.hand.push("Lightning Bolt".into());
    match name {
        "cryptbreaker-army" => {
            s.add("Cryptbreaker", 1);
            s.battlefield.extend(distinct_cards(n, |c| {
                c.types.is_creature()
                    && c.subtypes.iter().any(|t| t == "Zombie")
                    && c.activated_abilities.is_empty()
                    && c.statics.is_empty()
                    && c.toughness.unwrap_or(0) > 0
            }));
        }
        "cryptbreaker-tokens" => {
            s.add("Cryptbreaker", 1);
            s.tokens = vec!["token.zombie_2_2_b".into(); n];
        }
        "adversary-copies" => {
            s.hand.push("Bloodthirsty Adversary".into());
            // Each copy has legal casts even with only the Adversary in play.
            s.graveyard = [
                "Shock",
                "Lightning Bolt",
                "Lightning Strike",
                "Consider",
                "Opt",
                "Brainstorm",
                "Ponder",
                "Preordain",
                "Crash Through",
                "Ancestral Recall",
                "Sleight of Hand",
                "Chain Lightning",
                "Burst Lightning",
                "Lava Dart",
                "Divination",
                "Faithless Looting",
            ][..n]
                .iter()
                .map(|s| s.to_string())
                .collect();
        }
        "free-outlets" => {
            s.add("Woe Strider", 1);
            s.add("Carrion Feeder", 1);
            s.battlefield.extend(vanilla_creatures(n));
        }
        "ferox-evidence" => {
            opp.add("Axebane Ferox", 1);
            s.hand.push("Lightning Bolt".into());
            s.graveyard = distinct_cards(n - 1, |c| c.types.is_land() && c.inset.is_none());
            s.graveyard.push("Hill Giant".into());
        }
        "augur-coven" => {
            s.add("Augur of Autumn", 1);
            s.battlefield.extend(vanilla_creatures(n));
            s.library_top.push("Gray Ogre".into());
        }
        "mentor-counters" => {
            s.add("Dragonsguard Elite", 1);
            s.add("Doubling Season", 1);
            s.add("Conclave Mentor", n);
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let pool = match r.state.as_str() {
        "ferox-evidence" => "R".into(),
        "adversary-copies" => "R".repeat(2 + 3 * r.size),
        "augur-coven" => "2R".into(),
        "mentor-counters" => {
            let id = permanent(env, "Dragonsguard Elite");
            env.fixture_game_mut().state.permanents[id]
                .as_mut()
                .unwrap()
                .change_counters(CounterKind::PlusOnePlusOne, 1);
            "4GG".into()
        }
        _ => return,
    };
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    g.state.players[0].mana_pool.add(&Mana::parse(&pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    use ActionSpaceKind::*;
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "cryptbreaker-army" | "cryptbreaker-tokens" | "free-outlets" => {
            let outlets = if r.state == "free-outlets" { 2 } else { 1 };
            for i in 0..outlets {
                let env = follow(root, &[("activate", i)]);
                assert_ne!(env.action_space_kind(), Some(Priority));
                points.push((format!("cost-{i}"), env));
            }
        }
        "augur-coven" => assert!(super::first_action(&mut points[0].1, "cast").is_some()),
        "mentor-counters" => {
            let env = advance_to(follow(root, &[("activate", 0)]), Modal);
            points.push(("replacement".into(), env));
        }
        "ferox-evidence" => {
            let mut env = follow(root, &[("cast", 0)]);
            let id = permanent(&mut env, "Axebane Ferox");
            choose(
                &mut env,
                |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == id),
            );
            let mut env = advance_to(env, LookAndSelect);
            points.push(("evidence".into(), env.fork().unwrap()));
            for _ in 0..r.size / 2 {
                // Leave the threshold unmet while the reserved set grows.
                let offers = actions(&mut env);
                let game = env.fixture_game_mut();
                let land = offers.iter().position(|a| matches!(a, Action::SelectCard { object, .. } if game.state[*object].types.is_land())).unwrap();
                env.step(land as i64).unwrap();
            }
            points.push(("half-reserved".into(), env));
        }
        "adversary-copies" => {
            let mut env = advance_to(follow(root, &[("cast", 0)]), Modal);
            points.push(("payments".into(), env.fork().unwrap()));
            choose(
                &mut env,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == r.size),
            );
            let mut env = advance_to(env, ChooseTarget);
            points.push(("targets".into(), env.fork().unwrap()));
            for _ in 0..r.size {
                choose(&mut env, |a| {
                    matches!(
                        a,
                        Action::ChooseTarget {
                            target: Target::GraveyardCard(_),
                            ..
                        }
                    )
                });
            }
            let mut env = advance_to(env, LookAndSelect);
            assert_eq!(
                actions(&mut env)
                    .iter()
                    .filter(|a| matches!(a, Action::SelectCard { .. }))
                    .count(),
                r.size
            );
            points.push(("copies".into(), env));
        }
        _ => unreachable!(),
    }
    points
}
