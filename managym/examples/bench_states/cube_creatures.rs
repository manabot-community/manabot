use super::{
    advance_to, before_resolution, combat, follow, settle, until, ActionSpaceKind as Kind,
    CounterKind, Env, Recipe, Seat, State, StepKind,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "mentor-monks",
        "Monastery Mentor and N prowess Monks see Crash Through",
    ),
    State::new(
        "adversary-payments",
        "Intrepid Adversary with N pairs of spare white mana",
    ),
    State::new(
        "nethergoyf-escape",
        "Escape Nethergoyf among N graveyard cards plus four distinct types",
    ),
    State::sized(
        "relic-charges",
        "Coalition Relic converts N charges on the next first main phase. Choose white at every step to keep all five colors available",
        &[4, 8, 16, 28],
    ),
    State::new(
        "jar-hands",
        "Memory Jar replaces and restores N cards per seat",
    ),
    State::new("magda-dwarves", "Magda with N Dwarves and N + 5 Treasures"),
    State::new(
        "paragon-graveyard",
        "Serra Paragon with N graveyard permanents before and after playing a land",
    ),
    State::new(
        "nettle-artifacts",
        "Nettlecyst creates a Germ beside N Treasures",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "mentor-monks" => {
            a.add("Monastery Mentor", 1);
            a.cycle(&["token.monk_1_1_w_prowess"], n);
            a.hand.push("Crash Through".into());
        }
        "adversary-payments" => a.hand.push("Intrepid Adversary".into()),
        "nethergoyf-escape" => {
            a.graveyard = [
                "Nethergoyf",
                "Forest",
                "Gray Ogre",
                "Lightning Bolt",
                "Divination",
            ]
            .into_iter()
            .map(String::from)
            .collect();
            a.graveyard.extend(vec!["Juggernaut".into(); n]);
        }
        "relic-charges" => a.add("Coalition Relic", 1),
        "jar-hands" => {
            a.add("Memory Jar", 1);
            for seat in [a, b] {
                seat.add("Mountain", 1);
                seat.hand.resize(n, "Forest".into());
                seat.library_top.push("Lightning Bolt".into());
            }
        }
        "magda-dwarves" => {
            a.add("Magda, Brazen Outlaw", 1);
            a.library_top.push("Sol Ring".into());
            a.cycle(&["token.dwarf_2_2_r"], n);
            a.cycle(&["token.treasure"], n + 5);
        }
        "paragon-graveyard" => {
            a.add("Serra Paragon", 1);
            // Keep priority with the same seat after spending the permission.
            a.hand.push("Lightning Bolt".into());
            a.graveyard = ["Forest", "Gray Ogre"]
                .into_iter()
                .cycle()
                .take(n)
                .map(String::from)
                .collect();
        }
        "nettle-artifacts" => {
            a.add("Gray Ogre", 1);
            a.hand.push("Nettlecyst".into());
            a.cycle(&["token.treasure"], n);
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let mana = match r.state.as_str() {
        "mentor-monks" => "R".into(),
        "adversary-payments" => "W".repeat(2 * r.size + 2),
        "nethergoyf-escape" => "2B".into(),
        "paragon-graveyard" => "2R".into(),
        "nettle-artifacts" => "3".into(),
        "relic-charges" => {
            g.state
                .permanents
                .iter_mut()
                .flatten()
                .next()
                .unwrap()
                .change_counters(CounterKind::Charge, r.size as i32);
            return;
        }
        _ => return,
    };
    g.state.players[0].mana_pool.add(&Mana::parse(&mana), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    let cast = || follow(root, &[("cast", 0)]);
    match r.state.as_str() {
        "mentor-monks" => {
            let order = advance_to(cast(), Kind::OrderTriggers);
            rows.push((
                "attack".into(),
                combat(&settle(order.fork().unwrap()), false).unwrap(),
            ));
            rows.push(("order".into(), order));
        }
        "relic-charges" => {
            let resolution = until(root.fork().unwrap(), "first main trigger", |e| {
                let g = e.fixture_game_mut();
                !g.state.stack_objects.is_empty() && g.state.priority.consecutive_passes == 1
            });
            let colors = follow(&resolution, &[("resolve", 0)]);
            assert_eq!(colors.action_space_kind(), Some(Kind::Modal));
            let mut last = colors.fork().unwrap();
            for _ in 1..r.size {
                assert_eq!(super::actions(&mut last).len(), 5);
                last.step(0).unwrap();
            }
            assert_eq!(super::actions(&mut last).len(), 5);
            let mut done = follow(&last, &[("choice", 0)]);
            assert_eq!(
                done.fixture_game_mut().state.players[0].mana_pool.mana(),
                &Mana::parse(&"W".repeat(r.size))
            );
            rows.push(("last".into(), last));
            rows.push(("resolution".into(), resolution));
            rows.push(("colors".into(), colors));
        }
        "adversary-payments" => {
            let mut choice = advance_to(cast(), Kind::PayOrNot);
            rows.push(("first".into(), choice.fork().unwrap()));
            for _ in 1..r.size {
                choice = follow(&choice, &[("choice", 0)]);
                assert_eq!(choice.action_space_kind(), Some(Kind::PayOrNot));
            }
            rows.push(("last".into(), choice));
        }
        "nethergoyf-escape" => rows.push(("exile".into(), cast())),
        "jar-hands" => {
            let resolution = before_resolution(follow(root, &[("activate", 0)]), false);
            let hidden = follow(&resolution, &[("resolve", 0)]);
            let end = until(hidden.fork().unwrap(), "end", |e| {
                let g = e.fixture_game_mut();
                g.state.turn.current_step_kind() == StepKind::End
                    && !g.state.stack_objects.is_empty()
                    && g.state.priority.consecutive_passes == 1
            });
            rows.push(("resolution".into(), resolution));
            rows.push(("settled".into(), hidden));
            rows.push(("resolution-trigger".into(), end));
        }
        "magda-dwarves" => {
            let attack = combat(root, false).unwrap();
            let mut next = attack.fork().unwrap();
            for _ in 0..r.size {
                next = follow(&next, &[("attack", 0)]);
            }
            rows.push(("attack".into(), attack));
            let order = advance_to(follow(&next, &[("attack", 0)]), Kind::OrderTriggers);
            rows.push(("last-attack".into(), next));
            rows.push(("order".into(), order));
        }
        "paragon-graveyard" => {
            let spent = follow(root, &[("land", 0)]);
            assert_eq!(spent.current_agent_index().unwrap(), 0);
            rows.push(("spent".into(), spent));
        }
        "nettle-artifacts" => {
            let equip = settle(cast());
            rows.push(("attack".into(), combat(&equip, false).unwrap()));
            rows.push(("equipped".into(), equip));
        }
        _ => unreachable!(),
    }
    rows
}
