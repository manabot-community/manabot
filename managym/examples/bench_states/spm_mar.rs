//! Spider-Man bonus sheet. Keep a live response on each side of resolution.
use super::{
    actions, advance_to, before_resolution, combat, follow, hob,
    msh::{choose, permanent},
    msh_connive::cast,
    settle, until, Action, ActionSpaceKind, Env, PlayerId, Recipe, Seat, State, StepKind, Target,
};
use managym::state::{mana::Mana, player::ManaPayment};

const BOLT: &str = "Lightning Bolt";
const SHIELD: &str = "Comeuppance";
const CLONE: &str = "Clever Impersonator";
const WALL: &str = "Wall of Omens";
const LORTHOS: &str = "Lorthos, the Tidemaker";
const TRAP: &str = "Mindbreak Trap";
const MODAL: &str = "Mystic Confluence";

pub(super) const STATES: &[State] = &[
    State::new(
        "spm-spiders",
        "Arachnogenesis under two Parallel Lives facing N attackers makes 4N Spiders",
    ),
    State::new(
        "spm-retaliate",
        "Comeuppance returns combat damage to N attackers",
    ),
    State::new(
        "spm-incarnation",
        "Nine Lives prevents N simultaneous hits",
    ),
    State::new(
        "spm-loop",
        "Opposing Comeuppances reflect a Bolt beside N creatures",
    ),
    State::new(
        "spm-search",
        "Opposition Agent controls Steelshaper's Gift with N distinct Equipment among the library's lands",
    ),
    State::new(
        "spm-hex",
        "Hex chooses six targets among N+6 creatures",
    ),
    State::new(
        "spm-lorthos",
        "Lorthos attacks facing N creatures",
    ),
    State::new(
        "spm-trap",
        "Mindbreak Trap targets N stacked Dark Rituals",
    ),
    State::new(
        "spm-confluence",
        "Mystic Confluence repeats bounce beside N creatures and N spells",
    ),
    State::new(
        "spm-clone",
        "Clever Impersonator copies Wall of Omens among N creatures then Saw in Half copies it twice",
    ),
    State::new(
        "spm-rings",
        "Winds of Change with N cards left in hand and N creatures beside two opposing Wedding Rings",
    ),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let [own, opp] = seats;
    match name {
        "spm-spiders" | "spm-incarnation" | "spm-retaliate" => {
            own.add("Gray Ogre", n);
            match name {
                "spm-spiders" => {
                    opp.add("Parallel Lives", 2);
                    opp.add("Forest", 3);
                    opp.hand.push("Arachnogenesis".into());
                }
                "spm-retaliate" => {
                    opp.add("Plains", 4);
                    opp.hand.push(SHIELD.into());
                }
                _ => opp.add("Nine Lives", 1),
            }
        }
        "spm-loop" => {
            own.add("Gray Ogre", n);
            for seat in seats.iter_mut() {
                seat.hand.push(SHIELD.into());
                seat.add("Plains", 4);
            }
        }
        "spm-search" => {
            own.library_top =
                hob::distinct_cards(n, |c| c.subtypes.iter().any(|s| s == "Equipment"));
            own.add("Plains", 1);
            own.hand.push("Steelshaper's Gift".into());
            opp.add("Opposition Agent", 1);
        }
        "spm-hex" => {
            opp.battlefield.extend(hob::vanilla_creatures(n + 6));
            own.hand.push("Hex".into());
        }
        "spm-lorthos" => {
            own.add(LORTHOS, 1);
            own.add("Island", 8);
            opp.add("Gray Ogre", n);
        }
        "spm-trap" | "spm-confluence" => {
            own.hand
                .push(if name == "spm-trap" { TRAP } else { MODAL }.into());
            own.hand
                .extend(std::iter::repeat_n("Dark Ritual".into(), n));
            if name == "spm-confluence" {
                opp.battlefield.extend(hob::vanilla_creatures(n));
                own.hand.push("Fork".into());
            }
        }
        "spm-clone" => {
            own.add(WALL, 1);
            opp.add("Gray Ogre", n);
            own.hand.extend([CLONE, "Saw in Half"].map(String::from));
        }
        "spm-rings" => {
            opp.add("Wedding Ring", 1);
            own.add("Gray Ogre", n);
            own.add("Wedding Ring", 1);
            own.hand.push("Winds of Change".into());
            own.hand.extend(std::iter::repeat_n("Forest".into(), n - 1));
            own.library_top = vec!["Forest".into(); n];
            opp.library_top = vec!["Forest".into(); n];
        }
        _ => unreachable!(),
    }
    for seat in seats {
        seat.add("Mountain", 1);
        seat.hand.push(BOLT.into());
    }
}

pub(super) fn prepare(recipe: &Recipe, env: &mut Env) {
    let game = env.fixture_game_mut();
    game.mana_payment = [ManaPayment::Auto; 2];
    let mana = match recipe.state.as_str() {
        "spm-trap" | "spm-confluence" => format!("CCCUURRRRR{}", "B".repeat(recipe.size)),
        "spm-hex" => "CCCCBB".into(),
        "spm-clone" => "CCCCUUBBB".into(),
        _ => return,
    };
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse(&mana), None);
}

fn target(env: &mut Env, t: Target) {
    choose(
        env,
        |a| matches!(a, Action::ChooseTarget { target, .. } if *target == t),
    );
}

fn defend(env: &mut Env, name: &str) {
    assert_eq!(env.current_agent_index(), Some(1));
    let offered = actions(env);
    let game = env.fixture_game_mut();
    let i = offered
        .iter()
        .position(
            |a| matches!(a, Action::CastSpell { object, .. } if game.state[*object].name == name),
        )
        .unwrap();
    env.step(i as i64).unwrap();
}

pub(super) fn checkpoints(root: &Env, recipe: &Recipe) -> Vec<(String, Env)> {
    let mut env = root.fork().unwrap();
    let mut points = vec![];
    let n = recipe.size;
    let name = recipe.state.as_str();
    match name {
        "spm-spiders" | "spm-retaliate" | "spm-incarnation" => {
            env = combat(root, false).unwrap();
            for _ in 0..n {
                choose(&mut env, |a| {
                    matches!(
                        a,
                        Action::DeclareAttacker {
                            attack: Some(_),
                            ..
                        }
                    )
                });
            }
            env = until(env, "defense", |e| {
                e.fixture_game_mut().state.turn.current_step_kind() == StepKind::DeclareBlockers
                    && e.current_agent_index() == Some(1)
            });
            if name != "spm-incarnation" {
                defend(
                    &mut env,
                    if name == "spm-spiders" {
                        "Arachnogenesis"
                    } else {
                        SHIELD
                    },
                );
                env = before_resolution(env, false);
                if name == "spm-spiders" {
                    let mut resolved = follow(&env, &[("resolve", 0)]);
                    assert_eq!(
                        resolved
                            .fixture_game_mut()
                            .state
                            .zones
                            .battlefield_objects(PlayerId(1))
                            .len(),
                        6 + 4 * n
                    );
                    return vec![("resolution".into(), env)];
                }
                env = follow(&env, &[("resolve", 0), ("resolve", 0)]);
            }
            assert_eq!(env.fixture_game_mut().state.priority.consecutive_passes, 1);
            return vec![("damage".into(), env)];
        }
        "spm-loop" => {
            cast(&mut env, SHIELD);
            env = follow(&settle(env), &[("resolve", 0)]);
            defend(&mut env, SHIELD);
            env = settle(env);
            cast(&mut env, BOLT);
            target(&mut env, Target::Player(PlayerId(1)));
        }
        "spm-search" => {
            env = until(env, "searcher's main phase", |e| {
                e.current_agent_index() == Some(0)
                    && e.fixture_game_mut().active_player() == PlayerId(0)
                    && e.fixture_game_mut().state.turn.current_step_kind() == StepKind::Main
            });
            cast(&mut env, "Steelshaper's Gift");
            env = before_resolution(env, false);
            let mut search = follow(&env, &[("resolve", 0)]);
            assert_eq!(
                actions(&mut search)
                    .iter()
                    .filter(|a| matches!(a, Action::SelectCard { .. }))
                    .count(),
                n
            );
            assert_eq!(search.current_agent_index(), Some(1));
            return vec![("resolution".into(), env), ("search".into(), search)];
        }
        "spm-hex" => {
            cast(&mut env, "Hex");
        }
        "spm-lorthos" => {
            env = follow(&combat(root, false).unwrap(), &[("attack", 0)]);
            env = advance_to(env, ActionSpaceKind::ChooseTarget);
        }
        "spm-trap" | "spm-confluence" => {
            for _ in 0..n {
                cast(&mut env, "Dark Ritual");
                if env.current_agent_index() == Some(1) {
                    env = follow(&env, &[("resolve", 0)]);
                }
            }
            assert_eq!(env.fixture_game_mut().state.stack_objects.len(), n);
            if name == "spm-trap" {
                cast(&mut env, TRAP);
            } else {
                cast(&mut env, MODAL);
                points.push(("modes".into(), env.fork().unwrap()));
                for mode in [0, 1, 1] {
                    choose(
                        &mut env,
                        |a| matches!(a, Action::ChooseMode { mode: m, .. } if *m == mode),
                    );
                }
            }
        }
        "spm-clone" => {
            let wall = permanent(&mut env, WALL);
            cast(&mut env, CLONE);
            env = follow(&before_resolution(env, false), &[("resolve", 0)]);
            points.push(("copy".into(), env.fork().unwrap()));
            target(&mut env, Target::Permanent(wall));
            env = settle(env);
            let game = env.fixture_game_mut();
            let copy = game
                .state
                .zones
                .battlefield_objects(PlayerId(0))
                .iter()
                .find_map(|&id| {
                    game.state
                        .permanent_of(id)
                        .filter(|&p| p != wall && game.state[id].name == WALL)
                })
                .unwrap();
            cast(&mut env, "Saw in Half");
            target(&mut env, Target::Permanent(copy));
        }
        "spm-rings" => cast(&mut env, "Winds of Change"),
        _ => unreachable!(),
    }
    if matches!(
        name,
        "spm-hex" | "spm-lorthos" | "spm-trap" | "spm-confluence"
    ) {
        points.push(("targets".into(), env.fork().unwrap()));
        let count = match name {
            "spm-hex" => 6,
            "spm-lorthos" => 8,
            "spm-trap" => n,
            _ => 3,
        };
        for i in 0..count {
            if i == count - 1 {
                points.push(("last-target".into(), env.fork().unwrap()));
            }
            choose(&mut env, |a| matches!(a, Action::ChooseTarget { .. }));
        }
        if name == "spm-confluence" {
            let confluence = env
                .fixture_game_mut()
                .state
                .stack_objects
                .last()
                .unwrap()
                .as_target();
            cast(&mut env, "Fork");
            target(&mut env, confluence);
            points.push(("retarget".into(), super::reach(&env, "retarget")));
        }
    } else {
        env = before_resolution(env, false);
        if name == "spm-loop" {
            let end = follow(&env, &[("resolve", 0)]);
            assert!(end.is_game_over() && end.winner_index().is_none());
        }
        if name == "spm-rings" {
            let mut end = settle(follow(&env, &[("resolve", 0)]));
            assert_eq!(
                end.fixture_game_mut()
                    .state
                    .zones
                    .zone_objects(managym::state::zone::ZoneType::Hand, PlayerId(1))
                    .len(),
                n + 1
            );
        }
        points.push(("resolution".into(), env));
    }
    points
}
