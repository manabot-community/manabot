use super::{actions, before_resolution, follow, msh::choose, Action, Env, Recipe, Seat, State};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "conduct-targets",
        "Conduct Electricity with N creatures and N creature tokens",
    ),
    State::new(
        "mettle-targets",
        "Mabel's Mettle chooses distinct creatures across two teams of N",
    ),
    State::new(
        "polliwallop-frogs",
        "Polliwallop with only G and N Frogs facing N creatures",
    ),
    State::new(
        "gnaw-targets",
        "Rabid Gnaw pairs creatures across two teams of N",
    ),
    State::new(
        "peerless-gift",
        "Gifted Peerless Recycling chooses two of N permanent cards",
    ),
    State::new(
        "nocturne-targets",
        "Hazel's Nocturne chooses up to two of N creature cards",
    ),
    State::new(
        "truce-gift",
        "Gifted Dawn's Truce protects N permanents from Lightning Bolt",
    ),
    State::new(
        "rabbit-team",
        "Rabbit Response boosts N creatures before Lightning Bolt",
    ),
    State::new(
        "greed-ties",
        "Consumed by Greed leaves N greatest-power choices",
    ),
    State::new("shale-lizards", "Scales of Shale with only B and N Lizards"),
    State::new(
        "downdraft-tapped",
        "Dire Downdraft with only 2U and N tapped creatures",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    a.hand.push("Plains".into());
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    let spell = match name {
        "conduct-targets" | "mettle-targets" | "gnaw-targets" | "polliwallop-frogs" => {
            a.add(
                if name == "polliwallop-frogs" {
                    "Frog-Squirrels"
                } else {
                    "Gray Ogre"
                },
                n,
            );
            b.cycle(&["token.goblin_1_1_r"], n);
            match name {
                "conduct-targets" => "Conduct Electricity",
                "mettle-targets" => "Mabel's Mettle",
                "gnaw-targets" => "Rabid Gnaw",
                _ => "Polliwallop",
            }
        }
        "peerless-gift" | "nocturne-targets" => {
            a.graveyard =
                super::hob::distinct_cards(n, |c| c.types.is_creature() && c.inset.is_none());
            if name == "peerless-gift" {
                "Peerless Recycling"
            } else {
                "Hazel's Nocturne"
            }
        }
        "truce-gift" | "rabbit-team" => {
            a.add("Gray Ogre", n);
            if name == "truce-gift" {
                "Dawn's Truce"
            } else {
                "Rabbit Response"
            }
        }
        "greed-ties" => {
            b.add("Gray Ogre", n);
            "Consumed by Greed"
        }
        "shale-lizards" => {
            a.add("Gilacorn", n);
            "Scales of Shale"
        }
        "downdraft-tapped" => {
            b.add("Gray Ogre", n);
            "Dire Downdraft"
        }
        _ => unreachable!(),
    };
    a.hand.push(spell.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    // Keep otherwise identical permanents separate without changing power.
    for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
        p.change_counters(super::CounterKind::Quest, i as i32 + 1);
    }
    let pool = match r.state.as_str() {
        "polliwallop-frogs" => "G",
        "shale-lizards" => "B",
        "downdraft-tapped" => {
            for p in g.state.permanents.iter_mut().flatten() {
                p.tapped = true;
            }
            "2U"
        }
        _ => "WWBBRRGGGG",
    };
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    let mut e = follow(root, &[("cast", 0)]);
    if matches!(r.state.as_str(), "peerless-gift" | "truce-gift") {
        points.push(("gift".into(), e.fork().unwrap()));
        choose(&mut e, |a| matches!(a, Action::PayCost { .. }));
    }
    match r.state.as_str() {
        "truce-gift" | "rabbit-team" | "greed-ties" => {
            let resolve = before_resolution(e, false);
            let mut after = follow(&resolve, &[("resolve", 0)]);
            points.push(("resolution".into(), resolve));
            if r.state == "greed-ties" {
                assert_eq!(
                    actions(&mut after)
                        .iter()
                        .filter(|a| matches!(a, Action::SelectCard { .. }))
                        .count(),
                    r.size
                );
                points.push(("ties".into(), after));
            } else {
                if after.current_agent_index() == Some(0) {
                    after = follow(&after, &[("resolve", 0)]);
                }
                assert_eq!(after.current_agent_index(), Some(1));
                points.push(("bolt".into(), after));
            }
        }
        _ => {
            let target = |a: &Action| matches!(a, Action::ChooseTarget { .. });
            assert!(
                actions(&mut e).iter().filter(|a| target(a)).count() >= r.size,
                "{} {:?}",
                r.state,
                actions(&mut e)
            );
            points.push(("first".into(), e.fork().unwrap()));
            if !matches!(r.state.as_str(), "shale-lizards" | "downdraft-tapped") {
                choose(&mut e, target);
                assert!(
                    actions(&mut e).iter().filter(|a| target(a)).count() >= r.size - 1,
                    "{} {:?}",
                    r.state,
                    actions(&mut e)
                );
                points.push(("second".into(), e));
            }
        }
    }
    points
}
