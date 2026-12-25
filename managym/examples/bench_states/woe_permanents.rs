use super::{
    actions, advance_to, before_resolution, follow, msh::choose, settle, until, Action,
    ActionSpaceKind, CounterKind, Env, PlayerId, Recipe, Seat, State, StepKind, Target, ZoneType,
};
use managym::state::{
    game_object::ObjectKind,
    mana::Mana,
    player::{ManaFloats, ManaPayment},
};

pub(super) const STATES: &[State] = &[
    State::new(
        "woe-mice",
        "Three Blind Mice and N token copies advance to chapter II together",
    ),
    State::new(
        "woe-sweets",
        "Night of the Sweets' Revenge grants mana abilities to N Foods funding a creature",
    ),
    State::new(
        "woe-fight",
        "Two Food Fights grant activations to N Howling Mines facing N creatures",
    ),
    State::new(
        "woe-journey",
        "Extraordinary Journey exiles N creatures split across owners, then one returns from exile",
    ),
    State::new(
        "woe-folly",
        "The Apprentice's Folly checks N creatures against N Mouse tokens",
    ),
    State::new(
        "woe-sanctuary",
        "Cryptic Command taps N creatures opposite Solitary Sanctuary and N creatures",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "woe-mice" => {
            a.add("Three Blind Mice", 1);
            a.cycle(&["token.mouse_1_1_w"], n);
            a.hand.push("Plains".into());
        }
        "woe-sweets" => {
            a.add("Night of the Sweets' Revenge", 1);
            a.cycle(&["token.food"], n);
            a.hand.push("Runeclaw Bear".into());
        }
        "woe-fight" => {
            a.add("Food Fight", 2);
            a.add("Howling Mine", n);
            b.add("Gray Ogre", n);
        }
        "woe-journey" => {
            a.add("Gray Ogre", n.div_ceil(2));
            a.add("Mountain", 1);
            b.add("Hill Giant", n / 2);
            a.hand.push("Extraordinary Journey".into());
        }
        "woe-folly" => {
            a.add("Gray Ogre", n);
            a.cycle(&["token.mouse_1_1_w"], n);
            a.hand.push("The Apprentice's Folly".into());
        }
        "woe-sanctuary" => {
            a.add("Solitary Sanctuary", 1);
            a.add("Gray Ogre", n);
            b.add("Hill Giant", n);
            a.hand.push("Cryptic Command".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, e: &mut Env) {
    let g = e.fixture_game_mut();
    // Keep duplicate sources and targets distinct through trivial skipping.
    let state = &mut *g.state;
    for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
        if matches!(
            state.objects[p.object.slot()].name.as_str(),
            "Gray Ogre" | "Hill Giant" | "Howling Mine" | "Food Token"
        ) {
            p.change_counters(CounterKind::Charge, i as i32 + 1);
        }
    }
    let mana = match r.state.as_str() {
        "woe-mice" => {
            let state = &mut *g.state;
            let saga = state.zones.battlefield_objects(PlayerId(0))[0];
            let original = state[saga].clone();
            for p in state.permanents.iter_mut().flatten() {
                let obj = &mut state.objects[p.object.slot()];
                if obj.kind() == ObjectKind::Token {
                    obj.become_copy_of(&original, &[]);
                } else if p.object != saga {
                    continue;
                }
                p.change_counters(CounterKind::Lore, 1);
            }
            return;
        }
        "woe-sweets" => {
            g.mana_payment[0] = ManaPayment::Manual;
            g.mana_floats[0] = ManaFloats::All;
            return;
        }
        "woe-fight" => "2".into(),
        "woe-journey" => format!("{}UU", 2 * r.size + 2),
        "woe-folly" => "2UR".into(),
        "woe-sanctuary" => "1UUU".into(),
        _ => unreachable!(),
    };
    g.mana_payment[0] = ManaPayment::Auto;
    g.state.players[0].mana_pool.add(&Mana::parse(&mana), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let n = r.size;
    let mut points = vec![];
    let mut e = root.fork().unwrap();
    match r.state.as_str() {
        "woe-sweets" => {
            assert!(actions(&mut e)
                .iter()
                .any(|a| matches!(a, Action::TapForMana { .. })));
            return vec![("priority".into(), e)];
        }
        "woe-fight" => {
            let targets = advance_to(
                follow(root, &[("activate", 0)]),
                ActionSpaceKind::ChooseTarget,
            );
            return vec![("priority".into(), e), ("targets".into(), targets)];
        }
        "woe-mice" => {
            e = until(e, "draw before chapter II", |e| {
                let g = e.fixture_game_mut();
                g.state.turn.active_player == PlayerId(0)
                    && g.state.turn.current_step_kind() == StepKind::Draw
                    && g.state.priority.consecutive_passes == 1
            });
        }
        _ => {
            e = follow(root, &[("cast", 0)]);
            match r.state.as_str() {
                "woe-journey" => choose(
                    &mut e,
                    |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == n),
                ),
                "woe-sanctuary" => {
                    for m in [2, 3] {
                        if e.action_space_kind() == Some(ActionSpaceKind::Priority) {
                            break;
                        }
                        choose(
                            &mut e,
                            |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == m),
                        );
                    }
                }
                "woe-folly" => {}
                _ => unreachable!(),
            }
            e = before_resolution(e, false);
        }
    }
    points.push(("resolution".into(), e.fork().unwrap()));
    if r.state == "woe-sanctuary" {
        points.push(("resolve-batch".into(), e.fork().unwrap()));
    }
    e = follow(&e, &[("resolve", 0)]);
    if e.action_space_kind() == Some(ActionSpaceKind::OrderTriggers) {
        points.push(("order".into(), e.fork().unwrap()));
    }
    e = advance_to(e, ActionSpaceKind::ChooseTarget);
    let target = |a: &Action| {
        matches!(
            a,
            Action::ChooseTarget {
                target: Target::Permanent(_),
                ..
            }
        )
    };
    assert_eq!(actions(&mut e).iter().filter(|a| target(a)).count(), n);
    points.push(("targets".into(), e.fork().unwrap()));
    if matches!(r.state.as_str(), "woe-folly" | "woe-journey") {
        let journey = r.state == "woe-journey";
        for _ in 0..if journey { n } else { 1 } {
            choose(&mut e, target);
        }
        e = before_resolution(e, false);
        points.push(("resolution-trigger".into(), e.fork().unwrap()));
        if journey {
            e = settle(e);
            for seat in 0..2 {
                assert_eq!(
                    e.fixture_game_mut()
                        .state
                        .zones
                        .zone_objects(ZoneType::Exile, PlayerId(seat))
                        .len(),
                    (n + 1 - seat) / 2
                );
            }
            points.push(("replay".into(), e.fork().unwrap()));
            points.push((
                "resolution-entry".into(),
                before_resolution(follow(&e, &[("cast", 0)]), false),
            ));
        }
    }
    points
}
