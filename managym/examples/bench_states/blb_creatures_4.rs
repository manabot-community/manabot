use super::{
    advance_to, before_resolution, follow,
    msh::{choose, permanent},
    settle, until, Action, ActionSpaceKind, Env, PlayerId, Recipe, Seat, State, StepKind, Target,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "stormsplitter-copies",
        "N Stormsplitters copy themselves and exile the copies at end step",
    ),
    State::new(
        "ygra-food",
        "Ygra turns N creatures into Foods before Day of Judgment",
    ),
    State::new(
        "ygra-ward",
        "Lightning Bolt targets Ygra facing N creature Foods",
    ),
    State::new("vren-rats", "Vren creates N Rats that count each other"),
    State::new(
        "floodcaller-flash",
        "Valley Floodcaller grants flash to a sorcery and untaps N Rats",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    a.hand.push("Plains".into());
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "stormsplitter-copies" => {
            a.add("Stormsplitter", n);
            a.hand.push("Crash Through".into());
        }
        "ygra-food" => {
            a.add("Ygra, Eater of All", 1);
            a.add("Gray Ogre", n.div_ceil(2));
            b.add("Gray Ogre", n / 2);
            a.hand.push("Day of Judgment".into());
        }
        "ygra-ward" => {
            b.add("Ygra, Eater of All", 1);
            a.add("Gray Ogre", n);
            a.hand.push("Lightning Bolt".into());
        }
        "vren-rats" => {
            a.add("Vren, the Relentless", 1);
            a.add("Mountain", 1);
            a.hand.push("Lightning Bolt".into());
        }
        "floodcaller-flash" => {
            b.add("Valley Floodcaller", 1);
            b.add("Typhoid Rats", n);
            b.hand = vec!["Crash Through".into()];
            b.graveyard.push("Faithless Looting".into());
            a.add("Mountain", 1);
            a.hand.push("Lightning Bolt".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, e: &mut Env) {
    let g = e.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    g.mana_payment[1] = ManaPayment::Auto;
    match r.state.as_str() {
        "vren-rats" => g.state.turn.history[1].creatures_exiled = r.size as u16,
        "floodcaller-flash" => {
            let rats: Vec<_> = g
                .state
                .zones
                .battlefield_objects(PlayerId(1))
                .iter()
                .copied()
                .filter(|id| g.state[*id].name == "Typhoid Rats")
                .map(|id| g.state.permanent_of(id).unwrap())
                .collect();
            for id in rats {
                g.state.permanents[id].as_mut().unwrap().tap();
            }
        }
        _ => g.state.players[0]
            .mana_pool
            .add(&Mana::parse("WWWWRR"), None),
    }
}

fn trigger_pass(e: Env, depth: usize) -> Env {
    until(e, "trigger resolution", |e| {
        let g = e.fixture_game_mut();
        g.state.stack_objects.len() == depth && g.state.priority.consecutive_passes == 1
    })
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    let mut e = root.fork().unwrap();
    match r.state.as_str() {
        "stormsplitter-copies" => {
            let cast = follow(root, &[("cast", 0)]);
            let first = trigger_pass(cast, r.size + 1);
            let mut copied = settle(first.fork().unwrap());
            assert_eq!(
                copied
                    .fixture_game_mut()
                    .state
                    .zones
                    .battlefield_objects(PlayerId(0))
                    .len(),
                2 * r.size
            );
            let end = until(copied.fork().unwrap(), "delayed exile", |e| {
                e.fixture_game_mut().state.turn.current_step_kind() == StepKind::End
            });
            let exile = trigger_pass(end, r.size);
            points.push(("resolution-entry".into(), first));
            points.push(("doubled".into(), copied));
            points.push(("resolve-batch".into(), exile));
        }
        "ygra-food" => {
            let wipe = before_resolution(follow(root, &[("cast", 0)]), false);
            points.push(("resolution-wipe".into(), wipe));
        }
        "ygra-ward" => {
            let id = permanent(&mut e, "Ygra, Eater of All");
            e = follow(root, &[("cast", 0)]);
            choose(
                &mut e,
                |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == id),
            );
            e = advance_to(e, ActionSpaceKind::LookAndSelect);
            points.push(("ward".into(), e));
        }
        "vren-rats" => {
            e = until(e, "Vren trigger", |e| {
                e.fixture_game_mut().state.turn.current_step_kind() == StepKind::End
            });
            let trigger = before_resolution(e, false);
            let mut rats = follow(&trigger, &[("resolve", 0)]);
            assert_eq!(
                rats.fixture_game_mut()
                    .state
                    .zones
                    .battlefield_objects(PlayerId(0))
                    .len(),
                r.size + 2
            );
            points.push(("resolution-trigger".into(), trigger));
            points.push(("rats".into(), rats));
        }
        "floodcaller-flash" => {
            let flash = follow(root, &[("resolve", 0)]);
            let cast = follow(&flash, &[("cast", 0)]);
            points.push(("flash".into(), flash));
            points.push(("resolution-anthem".into(), trigger_pass(cast, 2)));
        }
        _ => unreachable!(),
    }
    points
}
