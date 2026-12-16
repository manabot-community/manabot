use super::{
    actions, before_resolution,
    crucible::last_pass,
    follow,
    msh::{choose, permanent},
    msh_connive::cast,
    settle, until, Action, ActionSpaceKind, CounterKind, Env, Recipe, Seat, State, StepKind,
};
use managym::state::{mana::Mana, player::ManaPayment, stack_object::StackObject};

const RAL: &str = "Ral, Crackling Wit";
const AMALIA: &str = "Amalia Benavides Aguirre";
const OVERLORD: &str = "Overlord of the Balemurk";

pub(super) const STATES: &[State] = &[
    State::new("ral-storm", "Opt after N Raging Goblins with one Ral emblem"),
    State::new("ral-double-storm", "Opt after N Raging Goblins with two Ral emblems"),
    State::new("amalia-explore", "A creature enters under Case of the Uneaten Feast, Amalia and N Starscape Clerics. Explore reaches power 20"),
    State::new("lively-dirge", "Lively Dirge returns up to two of N creatures with a total mana value of at most four"),
    State::new("impending-overlords", "N Overlords of the Balemurk cast for impending lose a time counter at end of turn. Spending the last response on Lightning Bolt lets trivial skipping run N resolutions, each rebuilding the N-permanent board"),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    match name {
        "ral-storm" | "ral-double-storm" => {
            a.graveyard.push(RAL.into());
            a.hand
                .extend(std::iter::repeat_n("Raging Goblin".into(), n));
            a.hand.push("Opt".into());
            a.library_top
                .extend(std::iter::repeat_n("Plains".into(), n));
        }
        "amalia-explore" => {
            a.add("Case of the Uneaten Feast", 1);
            a.add("Starscape Cleric", n);
            a.add(AMALIA, 1);
            a.hand.push("Savannah Lions".into());
            a.library_top.push("Gray Ogre".into());
        }
        "lively-dirge" => {
            let creatures = [
                "Gray Ogre",
                "Savannah Lions",
                "Runeclaw Bear",
                "Hill Giant",
                "Wind Drake",
                "Llanowar Elves",
                "Fog Bank",
                "Giant Spider",
                "Goblin Boarders",
                "Raging Goblin",
                "Hungry Ghoul",
                "War Mammoth",
                "Goblin Smuggler",
                "Spectral Sailor",
                "Strix Lookout",
                "Squad Rallier",
            ];
            a.graveyard
                .extend(creatures.into_iter().cycle().take(n).map(String::from));
            a.hand.push("Lively Dirge".into());
        }
        "impending-overlords" => {
            a.hand.extend(std::iter::repeat_n(OVERLORD.into(), n));
            a.library_top
                .extend(std::iter::repeat_n("Plains".into(), 4 * n));
            a.hand.push("Plains".into());
        }
        _ => unreachable!(),
    }
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let pool = match r.state.as_str() {
        "ral-storm" | "ral-double-storm" => "R".repeat(r.size) + "U",
        "amalia-explore" => {
            let id = permanent(env, AMALIA);
            env.fixture_game_mut().state.permanents[id]
                .as_mut()
                .unwrap()
                .change_counters(CounterKind::PlusOnePlusOne, 17);
            "W".into()
        }
        "lively-dirge" => "3B".into(),
        "impending-overlords" => "BB".repeat(r.size),
        _ => unreachable!(),
    };
    let game = env.fixture_game_mut();
    game.mana_payment[0] = ManaPayment::Auto;
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse(&pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    let mut points = vec![];
    let n = r.size;
    match r.state.as_str() {
        "ral-storm" | "ral-double-storm" => {
            for _ in 0..n {
                cast(&mut e, "Raging Goblin");
                e = settle(e);
            }
            let emblems = if r.state == "ral-storm" { 1 } else { 2 };
            for _ in 0..emblems {
                e.scenario_force_battlefield(0, RAL, true).unwrap();
                let id = permanent(&mut e, RAL);
                let ral = e.fixture_game_mut().state.permanents[id].as_mut().unwrap();
                ral.change_counters(
                    CounterKind::Loyalty,
                    10 - ral.counter_count(CounterKind::Loyalty),
                );
                e.scenario_refresh().unwrap();
                choose(&mut e, |a| {
                    matches!(
                        a,
                        Action::ActivateAbility {
                            ability_index: 2,
                            ..
                        }
                    )
                });
                e = settle(e);
            }
            points.push(("priority".into(), e.fork().unwrap()));
            cast(&mut e, "Opt");
            let trigger = last_pass(e, 1 + emblems);
            let mut copies = follow(&trigger, &[("resolve", 0)]);
            assert_eq!(
                copies.fixture_game_mut().state.stack_objects.len(),
                n + emblems
            );
            points.push(("resolution".into(), trigger));
            // The first wave of Opt copies resolves above the second trigger.
            if emblems == 2 {
                let second = last_pass(copies.fork().unwrap(), 2);
                let mut wave = follow(&second, &[("resolve", 0)]);
                assert_eq!(wave.fixture_game_mut().state.stack_objects.len(), n + 1);
                points.push(("resolution-trigger".into(), second));
            }
            points.push(("copies".into(), copies));
        }
        "amalia-explore" => {
            let entry = before_resolution(follow(root, &[("cast", 0)]), false);
            let gain = before_resolution(follow(&entry, &[("resolve", 0)]), false);
            let order = follow(&gain, &[("resolve", 0)]);
            assert_eq!(
                order.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            assert_eq!(order.action_count().unwrap(), n + 1);
            let explore = until(order.fork().unwrap(), "Amalia trigger", |e| {
                let state = &e.fixture_game_mut().state;
                state.priority.consecutive_passes == 1
                    && state
                        .stack_objects
                        .last()
                        .and_then(StackObject::source_object)
                        .is_some_and(|id| state[id].name == AMALIA)
            });
            let choice = follow(&explore, &[("resolve", 0)]);
            assert_eq!(
                choice.action_space_kind(),
                Some(ActionSpaceKind::LookAndSelect)
            );
            points.push(("resolution-entry".into(), entry));
            points.push(("resolution-trigger".into(), gain));
            points.push(("order".into(), order));
            points.push(("resolution".into(), explore));
            points.push(("power-20".into(), choice));
        }
        "lively-dirge" => {
            cast(&mut e, "Lively Dirge");
            choose(&mut e, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
            let pass = before_resolution(e, false);
            let mut first = follow(&pass, &[("resolve", 0)]);
            assert_eq!(first.action_count().unwrap(), n + 1);
            points.push(("resolution".into(), pass));
            points.push(("first".into(), first.fork().unwrap()));
            if n > 1 {
                let offered = actions(&mut first);
                let game = first.fixture_game_mut();
                let ogre = offered
                    .iter()
                    .position(|a| match a {
                        Action::SelectCard { object, .. } => {
                            game.state[*object].name == "Gray Ogre"
                        }
                        _ => false,
                    })
                    .unwrap();
                first.step(ogre as i64).unwrap();
                points.push(("second".into(), first));
            }
        }
        "impending-overlords" => {
            for _ in 0..n {
                cast(&mut e, OVERLORD);
                if e.action_space_kind() == Some(ActionSpaceKind::PayOrNot) {
                    choose(&mut e, |a| matches!(a, Action::PayCost { .. }));
                }
                e = settle(e);
            }
            let pass = until(e, "end of postcombat main", |e| {
                let state = &e.fixture_game_mut().state;
                state.turn.current_step_kind() == StepKind::PostcombatMain
                    && state.priority.consecutive_passes == 1
            });
            let order = follow(&pass, &[("resolve", 0)]);
            let trigger = last_pass(order.fork().unwrap(), n);
            let bolt = follow(&trigger, &[("cast", 0)]);
            assert_eq!(
                bolt.action_space_kind(),
                Some(ActionSpaceKind::ChooseTarget)
            );
            points.push(("resolution-entry".into(), pass));
            points.push(("order".into(), order));
            points.push(("resolution".into(), trigger));
            points.push(("last-response".into(), bolt));
        }
        _ => unreachable!(),
    }
    points
}

#[test]
fn staples_reach_their_choices() {
    for state in STATES {
        for &n in state.sizes {
            let r = super::recipe(state.name, n);
            for (label, e) in checkpoints(&super::build(&r), &r) {
                let count = e.action_count().unwrap();
                assert!(count > 1, "{} {label} at {n}", state.name);
                match (state.name, label.as_str()) {
                    ("amalia-explore", "power-20") => {
                        let mut wiped = follow(&e, &[("choice", 0)]);
                        // Only Amalia, Case and the opponent's Mountain survive.
                        assert_eq!(
                            wiped
                                .fixture_game_mut()
                                .state
                                .permanents
                                .iter()
                                .flatten()
                                .count(),
                            3
                        );
                    }
                    ("lively-dirge", "second") => assert_eq!(count, n / 4 + 1),
                    ("impending-overlords", "order") => assert_eq!(count, n),
                    ("impending-overlords", "resolution" | "last-response") => {
                        let (action, removed) = if label == "resolution" {
                            ("resolve", 1)
                        } else {
                            ("choice", n)
                        };
                        let mut after = follow(&e, &[(action, 0)]);
                        let board = after.fixture_game_mut().state.permanents.iter().flatten();
                        assert_eq!(
                            board
                                .filter(|p| p.counter_count(CounterKind::Time) == 4)
                                .count(),
                            removed
                        );
                    }
                    _ => {}
                }
            }
        }
    }
}
