use super::{
    actions, before_resolution, first_action, follow, msh::choose, Action, Env, Recipe, Seat, State,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "common-good",
        "For the Common Good for N with 2N flying tokens and Doubling Season",
    ),
    State::new(
        "portent-slots",
        "Portent of Calamity over N overlapping card types",
    ),
    State::new(
        "burrow-modes",
        "Season of the Burrow with N permanents and N graveyard candidates",
    ),
    State::new("weaving-modes", "Season of Weaving with N creatures"),
    State::new("loss-modes", "Season of Loss with N creatures"),
    State::new("gathering-modes", "Season of Gathering with N creatures"),
    State::new(
        "bold-modes",
        "Season of the Bold with N delayed triggers across three turns",
    ),
    State::new(
        "starfall-gift",
        "Starfall Invocation with 2N creatures, N tokens and opposing deaths exiled",
    ),
    State::new(
        "wildfire-gift",
        "Wildfire Howl with 2N creatures, N tokens and opposing deaths exiled",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    a.hand.push("Plains".into());
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    let spell = match name {
        "common-good" => {
            a.add("Doubling Season", 1);
            a.cycle(&["token.bird_1_1_w_flying"], n);
            "For the Common Good"
        }
        "portent-slots" => {
            a.library_top = [
                "Walking Ballista",
                "Courser of Kruphix",
                "Urza's Saga",
                "Nameless Inversion",
            ]
            .into_iter()
            .cycle()
            .take(n)
            .map(String::from)
            .collect();
            "Portent of Calamity"
        }
        "starfall-gift" | "wildfire-gift" => {
            a.add("Leyline of the Void", 1);
            a.add("Wind Drake", n);
            b.add("Wind Drake", n);
            b.cycle(&["token.goblin_1_1_r"], n);
            if name == "starfall-gift" {
                "Starfall Invocation"
            } else {
                "Wildfire Howl"
            }
        }
        _ => {
            a.add("Gray Ogre", n);
            match name {
                "burrow-modes" => {
                    a.graveyard = super::hob::distinct_cards(n, |c| {
                        c.types.is_creature()
                            && c.inset.is_none()
                            && c.mana_cost.as_ref().is_some_and(|m| m.mana_value <= 3)
                    });
                    "Season of the Burrow"
                }
                "bold-modes" => {
                    a.add("Island", 1);
                    a.library_top.push("Opt".into());
                    "Season of the Bold"
                }
                "weaving-modes" => "Season of Weaving",
                "loss-modes" => "Season of Loss",
                "gathering-modes" => "Season of Gathering",
                _ => unreachable!(),
            }
        }
    };
    a.hand.push(spell.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
        p.change_counters(super::CounterKind::Quest, i as i32 + 1);
    }
    let pool = match r.state.as_str() {
        "common-good" => format!("{}G", 2 * r.size),
        "portent-slots" => format!("{}U", r.size),
        _ => "6WWUUBBRRGG".into(),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(&pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    let mut e = follow(root, &[("cast", 0)]);
    match r.state.as_str() {
        "common-good" | "portent-slots" => choose(
            &mut e,
            |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == r.size),
        ),
        "starfall-gift" | "wildfire-gift" => {
            choose(&mut e, |a| matches!(a, Action::PayCost { .. }))
        }
        _ => {
            for i in 1..=5 {
                points.push((format!("mode-{i}"), e.fork().unwrap()));
                choose(&mut e, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
            }
            if r.state == "burrow-modes" {
                let mut targets = follow(root, &[("cast", 0)]);
                for m in [1, 2] {
                    choose(
                        &mut targets,
                        |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == m),
                    );
                }
                assert_eq!(actions(&mut targets).len(), r.size);
                points.push(("exile".into(), targets.fork().unwrap()));
                targets.step(0).unwrap();
                assert_eq!(actions(&mut targets).len(), r.size);
                points.push(("return".into(), targets));
            }
            if r.state == "bold-modes" {
                let mut bold = follow(root, &[("cast", 0)]);
                choose(&mut bold, |a| {
                    matches!(a, Action::ChooseMode { mode: 2, .. })
                });
                let mut active = follow(&before_resolution(bold, false), &[("resolve", 0)]);
                active.scenario_force_card_in_hand(0, "Opt").unwrap();
                // Replicate the resolved ability without paying for N setup spells.
                let triggers = &mut active.fixture_game_mut().state.delayed_triggers;
                assert_eq!(triggers.len(), 1);
                triggers.resize(r.size, triggers[0].clone());
                let start = active.fixture_game_mut().state.turn.turn_number;
                for delta in 0..3 {
                    active = super::until(active, "Opt with Season of the Bold", |env| {
                        env.fixture_game_mut().state.turn.turn_number == start + delta
                            && env.current_agent_index() == Some(0)
                            && first_action(env, "cast").is_some()
                    });
                    assert_eq!(
                        active.fixture_game_mut().state.delayed_triggers.len(),
                        r.size
                    );
                    points.push((format!("cast-{delta}"), active.fork().unwrap()));
                }
            }
            return points;
        }
    }
    let resolution = before_resolution(e, false);
    let mut after = follow(&resolution, &[("resolve", 0)]);
    points.push(("resolution".into(), resolution));
    if r.state == "portent-slots" {
        for i in 0..r.size.min(4) {
            points.push((format!("slot-{i}"), after.fork().unwrap()));
            choose(&mut after, |a| matches!(a, Action::SelectCard { .. }));
        }
    } else {
        if r.state == "starfall-gift" {
            assert_eq!(
                actions(&mut after)
                    .iter()
                    .filter(|a| matches!(a, Action::SelectCard { .. }))
                    .count(),
                r.size
            );
        }
        points.push(("after".into(), after));
    }
    points
}
