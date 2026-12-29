use super::{
    actions, advance_to, before_resolution, combat, follow, hob, msh::choose, settle, Action,
    ActionSpaceKind, CounterKind, Env, Recipe, Seat, State, Target,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new("otj-double-down", "N Double Downs copy Forsaken Miner under At Knifepoint and Rakish Crew"),
    State::new("otj-locomotive", "N Gray Ogres crew Luxurious Locomotive for N Treasures on attack"),
    State::new("otj-boom-box", "Boom Box targets among N each of Miners, Gingerbrutes and Treasure Vaults beside Rakish Crew"),
    State::new("otj-crime", "N Mercenaries and N Ogres beside At Knifepoint, Intimidation Campaign and N Bandit's Hauls when Abraded Bluffs enters"),
];

pub(super) fn seats(name: &str, n: usize, [us, them]: &mut [Seat; 2]) {
    match name {
        "otj-double-down" => {
            us.add("Double Down", n);
            us.add("At Knifepoint", 1);
            us.add("Rakish Crew", 1);
            us.hand.push("Forsaken Miner".into());
        }
        "otj-locomotive" => {
            us.add("Luxurious Locomotive", 1);
            us.add("Gray Ogre", n);
        }
        "otj-boom-box" => {
            us.add("Boom Box", 1);
            us.add("Rakish Crew", 1);
            us.add("Forsaken Miner", n);
            them.add("Gingerbrute", n);
            them.add("Treasure Vault", n);
        }
        "otj-crime" => {
            us.add("At Knifepoint", 1);
            us.add("Intimidation Campaign", 1);
            us.add("Bandit's Haul", n);
            us.cycle(&["token.mercenary_1_1_r"], n);
            us.add("Gray Ogre", n);
            us.hand.push("Abraded Bluffs".into());
        }
        _ => unreachable!(),
    }
    // Keep both passes visible, including after the last trigger resolves.
    for seat in [us, them] {
        seat.add("Mountain", 1);
        seat.hand.push("Lightning Bolt".into());
    }
}

pub(super) fn prepare(recipe: &Recipe, env: &mut Env) {
    let game = env.fixture_game_mut();
    game.mana_payment[0] = ManaPayment::Auto;
    // Distinguish repeated choices so trivial skipping preserves the full width.
    let state = &mut *game.state;
    for (i, permanent) in state.permanents.iter_mut().flatten().enumerate() {
        let kind = match state.objects[permanent.object.slot()].name.as_str() {
            "Gray Ogre" | "Mercenary Token" | "Gingerbrute" | "Forsaken Miner" => {
                CounterKind::PlusOnePlusOne
            }
            "Treasure Vault" | "Bandit's Haul" | "Double Down" => CounterKind::Charge,
            _ => continue,
        };
        permanent.change_counters(kind, i as i32);
    }
    let pool = match recipe.state.as_str() {
        "otj-double-down" => "B",
        "otj-boom-box" => "6",
        _ => return,
    };
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, recipe: &Recipe) -> Vec<(String, Env)> {
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    match recipe.state.as_str() {
        "otj-double-down" => {
            let cast = follow(root, &[("cast", 0)]);
            let mut stack = advance_to(cast, ActionSpaceKind::Priority);
            assert_eq!(
                stack.fixture_game_mut().state.stack_objects.len(),
                recipe.size + 1
            );
            let trigger = follow(&stack, &[("resolve", 0)]);
            let entry = follow(&trigger, &[("resolve", 0), ("resolve", 0)]);
            points.push(("resolution-trigger".into(), trigger));
            points.push(("resolution-entry".into(), entry));
            let mut settled = settle(stack);
            assert_eq!(
                hob::battlefield_named(&mut settled, 0, "Forsaken Miner"),
                recipe.size + 1
            );
            points.push(("settled".into(), settled));
        }
        "otj-locomotive" => {
            let mut crew = follow(root, &[("activate", 0)]);
            points.push(("crew".into(), crew.fork().unwrap()));
            for _ in 0..recipe.size {
                choose(&mut crew, |a| matches!(a, Action::SelectCard { .. }));
            }
            if crew.action_space_kind() == Some(ActionSpaceKind::LookAndSelect) {
                choose(&mut crew, |a| matches!(a, Action::PayCost { .. }));
            }
            let ready = settle(crew);
            let attack = combat(&ready, false).unwrap();
            points.push(("crewed".into(), ready));
            let trigger = before_resolution(follow(&attack, &[("attack", 0)]), false);
            points.push(("resolution".into(), trigger.fork().unwrap()));
            let mut settled = settle(trigger);
            assert_eq!(
                hob::battlefield_named(&mut settled, 0, "Treasure"),
                recipe.size
            );
            points.push(("settled".into(), settled));
        }
        "otj-boom-box" => {
            let mut targets = follow(root, &[("activate", 0)]);
            for (label, name) in [
                ("artifact", "Gingerbrute"),
                ("creature", "Forsaken Miner"),
                ("land", "Treasure Vault"),
            ] {
                points.push((label.into(), targets.fork().unwrap()));
                let offered = actions(&mut targets);
                let game = targets.fixture_game_mut();
                let index = offered
                    .iter()
                    .position(|a| match a {
                        Action::ChooseTarget {
                            target: Target::Permanent(id),
                            ..
                        } => game.characteristics(*id).name == name,
                        _ => false,
                    })
                    .unwrap_or_else(|| panic!("missing {label} target {name}"));
                targets.step(index as i64).unwrap();
            }
            points.push(("resolution".into(), before_resolution(targets, false)));
        }
        "otj-crime" => {
            let order = advance_to(follow(root, &[("land", 0)]), ActionSpaceKind::OrderTriggers);
            points.push(("order".into(), order));
            let mut target = root.fork().unwrap();
            hob::choose_named(&mut target, "Mercenary Token");
            assert_eq!(
                target.action_space_kind(),
                Some(ActionSpaceKind::ChooseTarget)
            );
            points.push(("mercenary".into(), target));
        }
        _ => unreachable!(),
    }
    points
}
