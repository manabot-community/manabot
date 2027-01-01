use super::{
    actions, follow, msh::choose, Action, ActionSpaceKind as Kind, CounterKind, Env, Recipe, Seat,
    State,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "candelabra-lands",
        "Candelabra of Tawnos targets N-1 of N distinct Forests to keep payment choices open",
    ),
    State::new(
        "gadgeteer-clues",
        "Forensic Gadgeteer discounts N Clues with one mana available",
    ),
    State::new(
        "undiscounted-clues",
        "Gray Ogre beside N Clues with two mana available",
    ),
    State::new(
        "incubator-cast",
        "Chrome Host Seedshark and Sorin of House Markov trigger on Sol Ring beside N Incubators",
    ),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let s = &mut seats[0];
    match name {
        "candelabra-lands" => {
            s.add("Candelabra of Tawnos", 1);
            s.add("Forest", n);
        }
        "gadgeteer-clues" | "undiscounted-clues" => {
            s.add(
                if name == "gadgeteer-clues" {
                    "Forensic Gadgeteer"
                } else {
                    "Gray Ogre"
                },
                1,
            );
            s.cycle(&["token.clue"], n);
        }
        "incubator-cast" => {
            s.add("Chrome Host Seedshark", 1);
            s.add("Sorin of House Markov", 1);
            s.cycle(&["token.incubator"], n);
            s.hand.push("Sol Ring".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = if r.state == "candelabra-lands" {
        ManaPayment::Manual
    } else {
        let mana = if r.state == "undiscounted-clues" {
            "CC"
        } else if r.state == "gadgeteer-clues" {
            "C"
        } else {
            "CCB"
        };
        g.state.players[0].mana_pool.add(&Mana::parse(mana), None);
        ManaPayment::Auto
    };
    // Distinguish otherwise interchangeable targets, mana sources and tokens.
    for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
        p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
    }
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "candelabra-lands" => {
            let mut e = follow(root, &[("activate", 0)]);
            rows.push(("choose-x".into(), e.fork().unwrap()));
            let x = r.size.saturating_sub(1).max(1);
            choose(
                &mut e,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == x),
            );
            for i in 0..x {
                if e.action_space_kind() != Some(Kind::ChooseTarget) {
                    assert_eq!(i + 1, x);
                    break;
                }
                rows.push((format!("target-{i}"), e.fork().unwrap()));
                choose(&mut e, |a| matches!(a, Action::ChooseTarget { .. }));
            }
            if r.size > 1 {
                assert!(actions(&mut e)
                    .iter()
                    .any(|a| matches!(a, Action::TapForMana { .. })));
                rows.push(("payment".into(), e));
            }
        }
        "gadgeteer-clues" | "undiscounted-clues" => {
            let mut e = root.fork().unwrap();
            assert_eq!(
                actions(&mut e)
                    .iter()
                    .filter(|a| matches!(a, Action::ActivateAbility { .. }))
                    .count(),
                r.size
            );
        }
        "incubator-cast" => {
            let e = follow(root, &[("cast", 0)]);
            assert_eq!(e.action_space_kind(), Some(Kind::OrderTriggers));
            rows.push(("order-triggers".into(), e));
        }
        _ => unreachable!(),
    }
    rows
}
