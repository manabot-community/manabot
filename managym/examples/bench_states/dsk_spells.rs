use super::{
    actions, advance_to, before_resolution, follow,
    hob::distinct_cards,
    msh::{choose, permanent},
    settle, Action, ActionSpaceKind, CounterKind, Env, PlayerId, Recipe, Seat, State, Target,
    ZoneType,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new("delirium-modes", "Let's Play a Game with four types across N graveyard cards (N >= 4)"),
    State::new("parting-targets", "Cathartic Parting picks four of N distinct graveyard cards (N >= 4)"),
    State::new("clobbering-targets", "Coordinated Clobbering picks two of N untapped creatures and one of N opponents' creatures"),
    State::new("agony-targets", "Trial of Agony picks two of N opposing creatures"),
    State::new("malfunction-targets", "Untimely Malfunction's third mode picks two of N creatures"),
    State::new("waltz-deaths", "Waltz of Rage kills N friendly Gremlins. Ordering the triggers and resolving all N play grants together costs more than linear time"),
    State::new("emergence-payment", "Monstrous Emergence chooses among N creatures or reveals one of N creature cards"),
    State::new("say-its-name", "Four copies of Say Its Name beside N other graveyard cards"),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    // Keep main-phase priority visible even when there is just one spell.
    a.hand.push("Plains".into());
    let spell = match name {
        "delirium-modes" => {
            a.graveyard = ["Gray Ogre", "Forest", "Lightning Bolt", "Sol Ring"]
                .into_iter()
                .cycle()
                .take(n)
                .map(String::from)
                .collect();
            "Let's Play a Game"
        }
        "parting-targets" => {
            b.add("Sol Ring", 2);
            a.graveyard = distinct_cards(n, |c| c.types.is_land() && c.inset.is_none());
            "Cathartic Parting"
        }
        "clobbering-targets" => {
            a.add("Gray Ogre", n);
            b.add("Hill Giant", n);
            "Coordinated Clobbering"
        }
        "agony-targets" => {
            b.add("Gray Ogre", n);
            "Trial of Agony"
        }
        "malfunction-targets" => {
            b.add("Sol Ring", 1);
            b.add("Gray Ogre", n);
            "Untimely Malfunction"
        }
        "waltz-deaths" => {
            a.add("Craw Wurm", 1);
            a.cycle(&["token.gremlin"], n);
            a.library_top = vec!["Forest".into(); n];
            b.add("Mountain", 1);
            b.hand.push("Lightning Bolt".into());
            "Waltz of Rage"
        }
        "emergence-payment" => {
            a.add("Gray Ogre", n);
            a.hand.extend(distinct_cards(n, |c| {
                c.types.is_creature()
                    && c.inset.is_none()
                    && c.activated_abilities.is_empty()
                    && c.statics.is_empty()
                    && c.mana_cost.as_ref().is_some_and(|m| m.mana_value > 2)
            }));
            "Monstrous Emergence"
        }
        "say-its-name" => {
            a.graveyard = vec!["Forest".into(); n];
            a.graveyard.extend(["Say Its Name"; 4].map(String::from));
            return;
        }
        _ => unreachable!(),
    };
    a.hand.push(spell.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let pool = match r.state.as_str() {
        "delirium-modes" => "3B",
        "parting-targets" | "emergence-payment" => "1G",
        "clobbering-targets" => "G",
        "agony-targets" => "R",
        "malfunction-targets" => "1R",
        "waltz-deaths" => "3RR",
        "say-its-name" => return,
        _ => unreachable!(),
    };
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
    // Distinguish equivalent targets without changing combat stats.
    for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
        p.change_counters(CounterKind::Quest, i as i32 + 1);
    }
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let n = r.size;
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    if r.state == "say-its-name" {
        // Trivial skipping pays the two interchangeable copies automatically.
        let mut e = follow(root, &[("activate", 0)]);
        assert_eq!(
            e.fixture_game_mut()
                .state
                .zones
                .size(ZoneType::Exile, PlayerId(0)),
            3
        );
        points.push(("paid".into(), e));
        return points;
    }
    let mut e = follow(root, &[("cast", 0)]);
    let target = |a: &Action| matches!(a, Action::ChooseTarget { .. });
    match r.state.as_str() {
        "delirium-modes" => {
            for mode in 0..3 {
                points.push((format!("mode-{mode}"), e.fork().unwrap()));
                choose(
                    &mut e,
                    |a| matches!(a, Action::ChooseMode { mode: m, .. } if *m == mode),
                );
            }
        }
        "waltz-deaths" => {
            let wurm = permanent(&mut e, "Craw Wurm");
            choose(
                &mut e,
                |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == wurm),
            );
            let resolve = before_resolution(e, false);
            let order = follow(&resolve, &[("resolve", 0)]);
            assert_eq!(
                order.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            assert_eq!(order.action_count().unwrap(), n);
            let mut stack = advance_to(order.fork().unwrap(), ActionSpaceKind::Priority);
            assert_eq!(stack.fixture_game_mut().state.stack_objects.len(), n);
            let last = before_resolution(stack.fork().unwrap(), false);
            let mut granted = settle(last.fork().unwrap());
            let state = &granted.fixture_game_mut().state;
            assert_eq!(state.zones.size(ZoneType::Exile, PlayerId(0)), n);
            assert_eq!(state.cast_permissions.grants.len(), n);
            points.push(("resolution".into(), resolve.fork().unwrap()));
            points.push(("resolve-batch".into(), resolve));
            points.push(("order".into(), order));
            points.push(("stack".into(), stack));
            points.push(("resolution-trigger".into(), last));
            points.push(("granted".into(), granted));
        }
        "emergence-payment" => {
            for (mode, label, zone) in [
                (0, "choose", ZoneType::Battlefield),
                (1, "reveal", ZoneType::Hand),
            ] {
                let mut payment = e.fork().unwrap();
                choose(
                    &mut payment,
                    |a| matches!(a, Action::ChooseMode { mode: m, .. } if *m == mode),
                );
                choose(&mut payment, target);
                let offers = actions(&mut payment);
                let zones = &payment.fixture_game_mut().state.zones;
                assert_eq!(
                    offers
                        .iter()
                        .filter(|a| matches!(a, Action::SelectCard { object, .. } if zones.zone_of(*object) == Some(zone)))
                        .count(),
                    n,
                    "{label}: {offers:?}"
                );
                points.push((label.into(), payment));
            }
            points.push(("alternative".into(), e));
        }
        name => {
            let counts = match name {
                "parting-targets" => {
                    choose(&mut e, target);
                    vec![n, n - 1, n - 2, n - 3]
                }
                "clobbering-targets" => vec![n, n - 1, n],
                "malfunction-targets" => {
                    choose(&mut e, |a| matches!(a, Action::ChooseMode { mode: 2, .. }));
                    vec![n, n - 1]
                }
                "agony-targets" => vec![n, n - 1],
                _ => unreachable!(),
            };
            for (i, count) in counts.into_iter().enumerate() {
                assert_eq!(
                    actions(&mut e).iter().filter(|a| target(a)).count(),
                    count,
                    "{name} target {i}"
                );
                points.push((format!("target-{i}"), e.fork().unwrap()));
                choose(&mut e, target);
            }
        }
    }
    points
}

#[test]
fn spell_choices_at_each_size() {
    for state in STATES {
        for &size in state.sizes {
            let recipe = super::recipe(state.name, size);
            for (label, env) in checkpoints(&super::build(&recipe), &recipe) {
                assert!(
                    env.action_count().unwrap() > 1,
                    "{} {label} at {size}",
                    state.name
                );
            }
        }
    }
}
