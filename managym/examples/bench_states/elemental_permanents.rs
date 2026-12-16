use super::{
    advance_to, before_resolution, follow, msh::choose, settle, until, Action, ActionSpaceKind,
    CounterKind, Env, PlayerId, Recipe, Seat, State, Target,
};
use managym::state::{mana::Mana, player::ManaPayment, stack_object::StackObject};

pub(super) const STATES: &[State] = &[
    State::sized(
        "manufactor-batch",
        "Tough Cookie creates 3^N tokens with N Academy Manufactors (size 4 token search exceeds 20k payment calls)",
        &[1, 2, 3],
    ),
    State::new(
        "flask-lands",
        "Elsewhere Flask changes N lands under Dryad of the Ilysian Grove",
    ),
    State::new(
        "nowhere-ward",
        "Nowhere to Run against N ward and hexproof creatures",
    ),
    State::new(
        "gearhulk-divide",
        "Verdurous Gearhulk divides counters among N creatures and itself",
    ),
    State::new(
        "opus-divide",
        "Magma Opus divides damage and taps two of N creatures",
    ),
    State::new(
        "recruit-targets",
        "Twin Bolt targets two of N Pawpatch Recruits",
    ),
    State::new(
        "talent-otters",
        "N level-three Stormchaser's Talents and The Mirari Conjecture copy chain",
    ),
    State::new(
        "maha-layers",
        "Maha sets base toughness on N creatures with counters and an anthem",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    let spell = match name {
        "manufactor-batch" => {
            assert!(n <= 4, "3^N tokens, use at most four Manufactors");
            a.add("Academy Manufactor", n);
            "Tough Cookie"
        }
        "flask-lands" => {
            a.add("Elsewhere Flask", 1);
            a.add("Dryad of the Ilysian Grove", 1);
            a.cycle(&["Forest", "Breeding Pool", "Mutavault", "Island"], n);
            "Divination"
        }
        "nowhere-ward" => {
            a.add("Nowhere to Run", 1);
            b.cycle(&["Cackling Prowler", "Slippery Bogle"], n);
            "Savor"
        }
        "gearhulk-divide" => {
            a.add("Gray Ogre", n);
            "Verdurous Gearhulk"
        }
        "opus-divide" => {
            b.add("Gray Ogre", n);
            "Magma Opus"
        }
        "recruit-targets" => {
            b.add("Pawpatch Recruit", n);
            "Twin Bolt"
        }
        "talent-otters" => {
            a.add("Stormchaser's Talent", n);
            a.add("The Mirari Conjecture", 1);
            a.add("Island", 4);
            a.hand.push("Think Twice".into());
            "Think Twice"
        }
        "maha-layers" => {
            b.add("Gray Ogre", n);
            b.add("Warleader's Call", 1);
            "Maha, Its Feathers Night"
        }
        _ => unreachable!(),
    };
    a.hand.push(spell.into());
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let pool = match r.state.as_str() {
        "manufactor-batch" => "1G",
        "flask-lands" => return,
        "talent-otters" => {
            let mut board = g.state.permanents.iter_mut().flatten();
            for p in board.by_ref().take(r.size) {
                p.set_class_level(3);
            }
            board.next().unwrap().change_counters(CounterKind::Lore, 2);
            return;
        }
        shape => {
            // Distinct creatures keep interchangeable-target pruning out of the sweep.
            let owner = PlayerId(usize::from(shape != "gearhulk-divide"));
            for (i, p) in g
                .state
                .permanents
                .iter_mut()
                .flatten()
                .filter(|p| p.controller == owner)
                .take(r.size)
                .enumerate()
            {
                p.change_counters(CounterKind::PlusOnePlusOne, i as i32 + 1);
            }
            match shape {
                "gearhulk-divide" => "3GG",
                "opus-divide" => "6UR",
                "nowhere-ward" => "1B",
                "recruit-targets" => "1R",
                "maha-layers" => "3BB",
                _ => unreachable!(),
            }
        }
    };
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    let shape = r.state.as_str();
    let cast = || follow(root, &[("cast", 0)]);
    let creature = |a: &Action| {
        matches!(
            a,
            Action::ChooseTarget {
                target: Target::Permanent(_),
                ..
            }
        )
    };
    match shape {
        "manufactor-batch" => {
            let entry = before_resolution(cast(), false);
            let trigger = before_resolution(follow(&entry, &[("resolve", 0)]), false);
            let mut e = follow(&trigger, &[("resolve", 0)]);
            rows.push(("resolution-trigger".into(), trigger));
            for k in (2..=r.size).rev() {
                assert_eq!(e.action_count().unwrap(), k);
                rows.push((format!("replace-{k}"), e.fork().unwrap()));
                e.step(0).unwrap();
            }
            let board = e
                .fixture_game_mut()
                .state
                .permanents
                .iter()
                .flatten()
                .count();
            assert_eq!(board, r.size + 2 + 3usize.pow(r.size as u32));
            rows.push(("tokens".into(), e));
        }
        "flask-lands" | "maha-layers" => {
            let start = if shape == "flask-lands" {
                follow(root, &[("activate", 0)])
            } else {
                cast()
            };
            let pass = before_resolution(start, false);
            let e = follow(&pass, &[("resolve", 0)]);
            rows.push(("resolution".into(), pass));
            if shape == "flask-lands" {
                assert_eq!(e.action_count().unwrap(), 5);
                rows.push(("land-type".into(), e.fork().unwrap()));
            }
            rows.push(("settled".into(), settle(e)));
        }
        "nowhere-ward" => {
            let mut e = cast();
            assert_eq!(e.action_count().unwrap(), r.size);
            rows.push(("target".into(), e.fork().unwrap()));
            choose(&mut e, creature);
            assert_eq!(e.fixture_game_mut().state.stack_objects.len(), 1);
            rows.push(("cast".into(), e));
        }
        "gearhulk-divide" | "opus-divide" => {
            let mut e = advance_to(cast(), ActionSpaceKind::ChooseTarget);
            assert!(e.action_count().unwrap() >= r.size);
            rows.push(("first-target".into(), e.fork().unwrap()));
            choose(&mut e, creature);
            choose(&mut e, creature);
            choose(&mut e, |a| matches!(a, Action::Decline { .. }));
            assert_eq!(e.action_space_kind(), Some(ActionSpaceKind::Modal));
            rows.push(("divide".into(), e.fork().unwrap()));
            if shape == "opus-divide" {
                choose(&mut e, |a| matches!(a, Action::ChooseMode { mode: 3, .. }));
                rows.push(("tap".into(), e));
            }
        }
        "recruit-targets" => {
            let mut e = cast();
            choose(&mut e, creature);
            rows.push(("second-target".into(), e.fork().unwrap()));
            choose(&mut e, creature);
            e = advance_to(e, ActionSpaceKind::OrderTriggers);
            assert_eq!(e.action_count().unwrap(), 2 * r.size);
            rows.push(("order".into(), e.fork().unwrap()));
            e = advance_to(e, ActionSpaceKind::ChooseTarget);
            assert_eq!(e.action_count().unwrap(), r.size - 1);
            rows.push(("other".into(), e));
        }
        "talent-otters" => {
            let chapter = until(root.fork().unwrap(), "chapter III", |env| {
                !env.fixture_game_mut().state.stack_objects.is_empty()
            });
            let active = settle(chapter);
            let first = follow(&active, &[("cast", 0)]);
            rows.push(("first-cast".into(), active));
            rows.push((
                "order".into(),
                advance_to(first.fork().unwrap(), ActionSpaceKind::OrderTriggers),
            ));
            // The original Think Twice is still below the copy.
            let copy = until(first, "Mirari copy", |env| {
                let state = &env.fixture_game_mut().state;
                state.priority.consecutive_passes == 1
                    && state.stack_objects.len() > 1
                    && matches!(state.stack_objects.last(), Some(StackObject::Spell(_)))
            });
            rows.push(("resolution".into(), copy.fork().unwrap()));
            let mut second = settle(copy);
            let game = second.fixture_game_mut();
            let otters = game
                .state
                .permanents
                .iter()
                .flatten()
                .filter(|p| game.state[p.object].name == "Otter Token")
                .count();
            assert_eq!(otters, r.size);
            let next = follow(&second, &[("cast", 0)]);
            rows.push(("second-cast".into(), second));
            rows.push((
                "prowess".into(),
                advance_to(next, ActionSpaceKind::OrderTriggers),
            ));
        }
        _ => unreachable!(),
    }
    rows
}
