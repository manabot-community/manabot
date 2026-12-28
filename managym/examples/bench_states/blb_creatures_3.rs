use super::{
    actions, advance_to, before_resolution, combat, follow, msh::choose, settle, until, Action,
    ActionSpaceKind, CounterKind, Env, Recipe, Seat, State,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new("adept-forage", "Osteomancer Adept grants N graveyard creatures including Rottenmouth Viper a cast beside N Foods"),
    State::new("adept-sacrifice", "Arbiter of Woe requires a sacrifice among N creatures before foraging from N graveyard cards"),
    State::new("muerra-mana", "Muerra makes N mana with other Raccoons before a four-mana cast"),
    State::new("mentor-birds", "A Hawk enters beside N Plumecreed Mentors and N nonflyers"),
    State::new("marshstalker-attack", "N Rats attack with four Persistent Marshstalkers in a seven-card graveyard"),
    State::new("charger-wipe", "Day of Judgment destroys N Steampath Chargers including offspring"),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    a.hand.push("Plains".into());
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "adept-sacrifice" => {
            a.add("Osteomancer Adept", 1);
            a.add("Gray Ogre", n - 1);
            a.graveyard = vec!["Plains".into(); n];
            a.graveyard.push("Arbiter of Woe".into());
        }
        "adept-forage" => {
            a.add("Osteomancer Adept", 1);
            a.cycle(&["token.food"], n);
            a.graveyard = [
                "Gray Ogre",
                "Rottenmouth Viper",
                "Wind Drake",
                "Hill Giant",
                "Llanowar Elves",
                "Typhoid Rats",
                "Burglar Rat",
                "Healer's Hawk",
                "Elvish Mystic",
                "Runeclaw Bear",
                "Birds of Paradise",
                "Craw Wurm",
                "Giant Spider",
                "Savannah Lions",
                "Serra Angel",
                "Shivan Dragon",
            ]
            .into_iter()
            .take(n)
            .map(String::from)
            .collect();
        }
        "muerra-mana" => {
            a.add("Muerra, Trash Tactician", 1);
            a.add("Raccoon Rallier", n - 1);
            a.hand.push("Hill Giant".into());
        }
        "mentor-birds" => {
            a.add("Plumecreed Mentor", n);
            a.add("Gray Ogre", n);
            a.hand.push("Healer's Hawk".into());
        }
        "marshstalker-attack" => {
            a.add("Persistent Marshstalker", 1);
            a.add("Typhoid Rats", n - 1);
            a.add("Swamp", 3);
            a.graveyard = vec!["Persistent Marshstalker".into(); 4];
            a.graveyard.extend(vec!["Plains".into(); 3]);
        }
        "charger-wipe" => {
            a.hand.extend(vec!["Steampath Charger".into(); n / 2]);
            a.hand.push("Day of Judgment".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.state.players[1].life = 500;
    g.mana_payment[0] = ManaPayment::Auto;
    // Distinguish otherwise interchangeable targets without changing power.
    for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
        p.change_counters(CounterKind::Quest, i as i32 + 1);
    }
    let mana = if r.state == "charger-wipe" {
        "R".repeat(2 * r.size)
    } else if r.state.starts_with("adept-") {
        "WWUUBBRRGG".into()
    } else {
        "WWWWUUGGGB".into()
    };
    g.state.players[0].mana_pool.add(&Mana::parse(&mana), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let n = r.size;
    let mut e = root.fork().unwrap();
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "adept-forage" | "adept-sacrifice" => {
            let sacrifice = r.state == "adept-sacrifice";
            let mut granted = settle(follow(root, &[("activate", 0)]));
            assert_eq!(
                actions(&mut granted)
                    .iter()
                    .filter(|a| matches!(a, Action::CastSpell { .. }))
                    .count(),
                if sacrifice { 1 } else { n }
            );
            let payment = follow(&granted, &[("cast", 0)]);
            assert_eq!(
                payment.action_count().unwrap(),
                if sacrifice { n } else { 2 * n - 1 }
            );
            points.push(("granted".into(), granted));
            points.push(("payment".into(), payment));
        }
        "muerra-mana" => {
            let resolution = until(e, "Muerra trigger", |e| {
                let g = e.fixture_game_mut();
                !g.state.stack_objects.is_empty() && g.state.priority.consecutive_passes == 1
            });
            e = follow(&resolution, &[("resolve", 0)]);
            points.push(("resolution".into(), resolution));
            points.push(("colors".into(), e.fork().unwrap()));
            for _ in 0..n {
                assert_eq!(e.action_space_kind(), Some(ActionSpaceKind::Modal));
                assert_eq!(e.action_count().unwrap(), 2);
                e.step(0).unwrap();
            }
            assert_eq!(
                e.fixture_game_mut().state.players[0].mana_pool.total() as usize,
                n
            );
            assert!(actions(&mut e)
                .iter()
                .any(|a| matches!(a, Action::CastSpell { .. })));
            points.push(("expend".into(), e));
        }
        "marshstalker-attack" => {
            e = combat(root, false).unwrap();
            for _ in 1..n {
                e = follow(&e, &[("attack", 0)]);
            }
            let order = follow(&e, &[("attack", 0)]);
            assert_eq!(
                order.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            assert_eq!(order.action_count().unwrap(), 4);
            points.push(("attack".into(), e));
            points.push(("order".into(), order));
        }
        "charger-wipe" => {
            for _ in 0..n / 2 {
                e = follow(&e, &[("cast", 0)]);
                choose(&mut e, |a| matches!(a, Action::PayCost { .. }));
                e = settle(e);
            }
            e.fixture_game_mut().state.players[0]
                .mana_pool
                .add(&Mana::parse("WWWW"), None);
            e.scenario_refresh().unwrap();
            let resolution = before_resolution(follow(&e, &[("cast", 0)]), false);
            let order = follow(&resolution, &[("resolve", 0)]);
            assert_eq!(
                order.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            assert_eq!(order.action_count().unwrap(), n);
            points.push(("offspring".into(), e));
            points.push(("resolution".into(), resolution));
            points.push(("order".into(), order));
        }
        "mentor-birds" => {
            let resolve = before_resolution(follow(root, &[("cast", 0)]), false);
            e = follow(&resolve, &[("resolve", 0)]);
            points.push(("resolution".into(), resolve));
            assert_eq!(e.action_space_kind(), Some(ActionSpaceKind::OrderTriggers));
            assert!(e.action_count().unwrap() >= n);
            points.push(("order".into(), e.fork().unwrap()));
            e = advance_to(e, ActionSpaceKind::ChooseTarget);
            assert!(e.action_count().unwrap() >= n);
            points.push(("targets".into(), e));
        }
        _ => unreachable!(),
    }
    points
}
