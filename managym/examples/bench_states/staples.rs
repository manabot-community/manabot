use super::{
    actions, advance_to, before_resolution, follow,
    hob::vanilla_creatures,
    msh::{choose, permanent},
    msh_connive::cast,
    settle, Action, ActionSpaceKind, CounterKind, Env, PlayerId, Recipe, Seat, State, Target,
};
use managym::{
    flow::zones::TransformCause,
    state::{mana::Mana, player::ManaPayment},
};

// Survive every doubling in the default replacement sweep.
const LIFE: i32 = 1_000_000;
const OJER: &str = "Ojer Axonil, Deepest Might";
const PING: &str = "End the Festivities";
const MOUSE: &str = "Manifold Mouse";

pub(super) const STATES: &[State] = &[
    State::new(
        "leyline-retarget",
        "N copies of Leyline of Resonance each copy Giant Growth among N distinct creatures. N choices per copy including keep",
    ),
    State::new(
        "ojer-history",
        "Temple of Power after N End the Festivities casts under Ojer Axonil and Torbran",
    ),
    State::new(
        "ojer-order",
        "Ojer Axonil and N Twinflame Tyrants replace one End the Festivities ping. Search repeats the doubling chain for each ordering offer",
    ),
    State::new(
        "tyrant-doublers",
        "N Twinflame Tyrants double one End the Festivities ping without Ojer Axonil. Automatic resolution rescans replacements after each doubling",
    ),
    State::new(
        "valiant-history",
        "Lavaspur Boots equip Emberheart Challenger and N-1 other creatures this turn",
    ),
    State::new(
        "manifold-combat",
        "N Manifold Mouse triggers including offspring at beginning of combat, each with 2N targets including N copies of Cheeky House-Mouse",
    ),
    State::new(
        "sunspine-entry",
        "Sunspine Lynx enters with N nonbasic lands per seat",
    ),
    State::new(
        "get-out-targets",
        "Get Out returns two of N distinct owned creatures",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "leyline-retarget" => {
            a.add("Leyline of Resonance", n);
            a.battlefield.extend(vanilla_creatures(n));
            a.hand.push("Giant Growth".into());
        }
        "ojer-history" => {
            a.add(OJER, 2);
            a.add("Torbran, Thane of Red Fell", 1);
            a.hand = vec![PING.into(); n];
        }
        "ojer-order" | "tyrant-doublers" => {
            if name == "ojer-order" {
                a.add(OJER, 1);
            }
            a.add("Twinflame Tyrant", n);
            a.hand.push(PING.into());
            a.hand.push("Lightning Bolt".into());
        }
        "valiant-history" => {
            a.add("Emberheart Challenger", 1);
            a.battlefield.extend(vanilla_creatures(n - 1));
            a.add("Lavaspur Boots", 1);
        }
        "manifold-combat" => {
            a.add("Cheeky House-Mouse", n);
            a.add(MOUSE, n % 2);
            a.hand = vec![MOUSE.into(); n / 2];
            a.hand.push("Lightning Bolt".into());
        }
        "sunspine-entry" => {
            a.add("Breeding Pool", n);
            b.add("Breeding Pool", n);
            a.hand = vec!["Sunspine Lynx".into(), "Lightning Bolt".into()];
        }
        "get-out-targets" => {
            a.battlefield.extend(vanilla_creatures(n));
            a.hand.push("Get Out".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let n = r.size;
    let mana = match r.state.as_str() {
        "leyline-retarget" => "G".into(),
        "ojer-history" => {
            let id = permanent(env, OJER);
            env.fixture_game_mut()
                .transform_permanent(id, TransformCause::Instruction);
            "R".repeat(n + 3)
        }
        "ojer-order" | "tyrant-doublers" => "RR".into(),
        "valiant-history" => (n + 1).to_string(),
        "manifold-combat" => "R".repeat(4 * (n / 2) + 1),
        "sunspine-entry" => "2RRR".into(),
        "get-out-targets" => "UU".into(),
        _ => unreachable!(),
    };
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    g.state.players[0].mana_pool.add(&Mana::parse(&mana), None);
    for p in &mut g.state.players {
        p.life = LIFE;
    }
}

fn creature(a: &Action) -> bool {
    matches!(
        a,
        Action::ChooseTarget {
            target: Target::Permanent(_),
            ..
        }
    )
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let n = r.size;
    let mut e = root.fork().unwrap();
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "leyline-retarget" => {
            cast(&mut e, "Giant Growth");
            rows.push(("target".into(), e.fork().unwrap()));
            choose(&mut e, creature);
            for i in 0..n {
                e = advance_to(e, ActionSpaceKind::ChooseTarget);
                // Keeping the original target is the decline action.
                assert_eq!(e.action_count().unwrap(), n);
                assert_eq!(
                    actions(&mut e).iter().filter(|a| creature(a)).count(),
                    n - 1
                );
                if i == 0 {
                    rows.push(("retarget".into(), e.fork().unwrap()));
                }
                choose(&mut e, creature);
            }
        }
        "tyrant-doublers" => {
            cast(&mut e, PING);
            let pass = before_resolution(e, false);
            let end = follow(&pass, &[("resolve", 0)]);
            assert_eq!(end.action_space_kind(), Some(ActionSpaceKind::Priority));
            rows.push(("resolution".into(), pass));
        }
        "ojer-history" | "ojer-order" => {
            let history = r.state == "ojer-history";
            let pings = if history { n } else { 1 };
            for i in 0..pings {
                cast(&mut e, PING);
                e = before_resolution(e, false);
                if i + 1 == pings {
                    rows.push(("resolution".into(), e.fork().unwrap()));
                }
                e = follow(&e, &[("resolve", 0)]);
                assert_eq!(e.action_space_kind(), Some(ActionSpaceKind::Modal));
                assert!(e.action_count().unwrap() >= 2);
                if i + 1 == pings {
                    rows.push(("order".into(), e.fork().unwrap()));
                }
                if history {
                    e = settle(e);
                }
            }
            if history {
                assert_eq!(
                    e.fixture_game_mut().state.turn.damage_dealt_this_turn.len(),
                    n
                );
                assert!(actions(&mut e).iter().any(|a| matches!(
                    a,
                    Action::ActivateAbility {
                        ability_index: 1,
                        ..
                    }
                )));
                rows.push(("temple".into(), e));
            }
        }
        "valiant-history" => {
            for i in 0..n {
                e = follow(&e, &[("activate", 0)]);
                let target = permanent(&mut e, &r.seats[0].battlefield[i]);
                choose(
                    &mut e,
                    |a| matches!(a, Action::ChooseTarget {target: Target::Permanent(id), ..} if *id == target),
                );
                e = settle(e);
            }
            assert_eq!(e.fixture_game_mut().state.turn.targeted_this_turn.len(), n);
            rows.push(("equipped".into(), e));
        }
        "manifold-combat" => {
            for _ in 0..n / 2 {
                cast(&mut e, MOUSE);
                choose(&mut e, |a| matches!(a, Action::PayCost { .. }));
                e = settle(e);
            }
            // Keep offspring and originals individually selectable.
            let g = e.fixture_game_mut();
            for (i, p) in g
                .state
                .permanents
                .iter_mut()
                .flatten()
                .filter(|p| p.controller == PlayerId(0))
                .enumerate()
            {
                p.change_counters(CounterKind::PlusOnePlusOne, i as i32 + 1);
            }
            e.scenario_refresh().unwrap();
            for i in 0..n {
                e = advance_to(e, ActionSpaceKind::ChooseTarget);
                assert_eq!(e.action_count().unwrap(), 2 * n);
                if i == 0 {
                    rows.push(("target".into(), e.fork().unwrap()));
                }
                choose(&mut e, creature);
            }
            for i in 0..n {
                e = advance_to(e, ActionSpaceKind::Modal);
                assert_eq!(e.action_count().unwrap(), 2);
                if i == 0 {
                    rows.push(("keyword".into(), e.fork().unwrap()));
                }
                e.step(0).unwrap();
            }
        }
        "sunspine-entry" => {
            cast(&mut e, "Sunspine Lynx");
            let entry = before_resolution(e, false);
            let trigger = before_resolution(follow(&entry, &[("resolve", 0)]), false);
            let mut end = follow(&trigger, &[("resolve", 0)]);
            for p in &end.fixture_game_mut().state.players {
                assert_eq!(p.life, LIFE - n as i32);
            }
            rows.push(("resolution-entry".into(), entry));
            rows.push(("resolution-trigger".into(), trigger));
        }
        "get-out-targets" => {
            cast(&mut e, "Get Out");
            if e.action_space_kind() == Some(ActionSpaceKind::Modal) {
                choose(&mut e, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
            }
            for (i, label) in ["first-target", "second-target"].into_iter().enumerate() {
                assert_eq!(
                    actions(&mut e).iter().filter(|a| creature(a)).count(),
                    n - i
                );
                rows.push((label.into(), e.fork().unwrap()));
                choose(&mut e, creature);
            }
        }
        _ => unreachable!(),
    }
    rows
}

#[test]
fn staples_reach_each_decision_at_size() {
    for state in STATES {
        for &n in state.sizes {
            let r = super::recipe(state.name, n);
            for (label, e) in checkpoints(&super::build(&r), &r) {
                assert!(
                    e.action_count().unwrap() > 1,
                    "{} {label} at {n}",
                    state.name
                );
            }
        }
    }
}
