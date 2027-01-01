use super::{
    actions, advance_to, before_resolution, combat, fin_history::unblocked_damage, follow, hob,
    msh::choose, settle, Action, ActionSpaceKind, AttachmentTarget, CounterKind, Env, PlayerId,
    Recipe, Seat, State, Target,
};
use managym::state::{
    mana::{Color, Mana},
    permanent::ValueChoice,
    player::ManaPayment,
};

pub(super) const STATES: &[State] = &[
    State::new("otj-oko", "Oko copies N Gray Ogres and Doubling Season"),
    State::new(
        "otj-annie",
        "Two Tinybones hit under N Annie Joins Up and Sakashima for 2(N+1) targeted triggers",
    ),
    State::new(
        "otj-jace",
        "N Jace ultimates under Sakashima copy Lightning Bolt",
    ),
    State::new(
        "otj-key",
        "The Key to the Vault reveals a choice among N nonlands after N damage",
    ),
    State::new(
        "otj-lands",
        "N mixed Ranch, Pylons, Mesa and ping Deserts paying for a Mount or a non-Mount",
    ),
    State::new("otj-lands-auto", "Same OTJ lands with automatic payment"),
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
        _ => return other_seats(name, n, [us, them]),
    }
    // Keep both passes visible, including after the last trigger resolves.
    for seat in [us, them] {
        seat.add("Mountain", 1);
        seat.hand.push("Lightning Bolt".into());
    }
}

pub(super) fn prepare(recipe: &Recipe, env: &mut Env) {
    if !matches!(
        recipe.state.as_str(),
        "otj-double-down" | "otj-locomotive" | "otj-boom-box" | "otj-crime"
    ) {
        return prepare_other(recipe, env);
    }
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
    if !matches!(
        recipe.state.as_str(),
        "otj-double-down" | "otj-locomotive" | "otj-boom-box" | "otj-crime"
    ) {
        return other_checkpoints(root, recipe);
    }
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

fn other_seats(name: &str, size: usize, [seat, opponent]: [&mut Seat; 2]) {
    if name.starts_with("otj-lands") {
        seat.cycle(
            &[
                "Bucolic Ranch",
                "Conduit Pylons",
                "Mirage Mesa",
                "Eroded Canyon",
                "Festering Gulch",
                "Forlorn Flats",
                "Jagged Barrens",
                "Lonely Arroyo",
                "Lush Oasis",
                "Soured Springs",
                "Bristling Backwoods",
                "Creosote Heath",
            ],
            size,
        );
        seat.hand
            .extend(["Caustic Bronco".into(), "Divination".into()]);
        return;
    }
    for player in [&mut *seat, &mut *opponent] {
        player.add("Mountain", 1);
        player.hand.push("Lightning Bolt".into());
    }
    match name {
        "otj-oko" => {
            seat.add("Oko, the Ringleader", 1);
            seat.add("Doubling Season", 1);
            seat.add("Gray Ogre", size);
        }
        "otj-annie" => {
            seat.add("Sakashima of a Thousand Faces", 1);
            seat.add("Annie Joins Up", size);
            seat.add("Tinybones, the Pickpocket", 2);
            opponent.graveyard = vec!["Gray Ogre".into(), "Bear Cub".into()];
        }
        "otj-jace" => {
            seat.add("Sakashima of a Thousand Faces", 1);
            seat.add("Jace Reawakened", size);
        }
        "otj-key" => {
            seat.add("The Key to the Vault", 1);
            seat.add("Bear Cub", 1);
            seat.library_top = vec!["Gray Ogre".into(); size];
        }
        _ => unreachable!(),
    }
}

fn prepare_other(recipe: &Recipe, env: &mut Env) {
    let game = env.fixture_game_mut();
    game.state.players[1].life = 1000;
    let mut key = None;
    let mut cub = None;
    for id in game.state.zones.battlefield_objects(PlayerId(0)).to_vec() {
        let pid = game.state.permanent_of(id).unwrap();
        let name = game.state[id].name.to_string();
        let permanent = game.state.permanents[pid].as_mut().unwrap();
        match name.as_str() {
            "Jace Reawakened" => {
                permanent.change_counters(CounterKind::Loyalty, 6);
            }
            "Oko, the Ringleader" => {
                permanent.change_counters(CounterKind::Loyalty, 5);
            }
            "Mirage Mesa" => permanent.chosen = Some(ValueChoice::Color(Color::Blue).into()),
            "The Key to the Vault" => key = Some(pid),
            "Bear Cub" => {
                permanent.change_counters(CounterKind::PlusOnePlusOne, recipe.size as i32 - 2);
                cub = Some(id);
            }
            _ => {}
        }
    }
    if let Some(key) = key {
        game.state.permanents[key].as_mut().unwrap().attached_to =
            Some(AttachmentTarget::Permanent(cub.unwrap()));
    }
}

fn ultimate(mut env: Env) -> Env {
    let index = actions(&mut env)
        .iter()
        .position(|a| {
            matches!(
                a,
                Action::ActivateAbility {
                    ability_index: 2,
                    ..
                }
            )
        })
        .unwrap();
    env.step(index as i64).unwrap();
    env
}

fn other_checkpoints(root: &Env, recipe: &Recipe) -> Vec<(String, Env)> {
    match recipe.state.as_str() {
        "otj-oko" => vec![(
            "resolution".into(),
            before_resolution(ultimate(root.fork().unwrap()), false),
        )],
        "otj-annie" => {
            let damage = unblocked_damage(root);
            let order = advance_to(
                follow(&damage, &[("damage", 0)]),
                ActionSpaceKind::OrderTriggers,
            );
            assert_eq!(order.action_count().unwrap(), 2 * (recipe.size + 1));
            let target = advance_to(order.fork().unwrap(), ActionSpaceKind::ChooseTarget);
            vec![
                ("damage".into(), damage),
                ("order".into(), order),
                ("target".into(), target),
            ]
        }
        "otj-jace" => {
            let mut cast = root.fork().unwrap();
            for _ in 0..recipe.size {
                cast = settle(ultimate(cast));
            }
            let order = advance_to(
                follow(&cast, &[("cast", 0)]),
                ActionSpaceKind::OrderTriggers,
            );
            assert_eq!(order.action_count().unwrap(), recipe.size);
            let retarget = advance_to(order.fork().unwrap(), ActionSpaceKind::ChooseTarget);
            vec![
                ("priority".into(), cast),
                ("order".into(), order),
                ("retarget".into(), retarget),
            ]
        }
        "otj-key" => {
            let damage = unblocked_damage(root);
            let resolution = before_resolution(follow(&damage, &[("damage", 0)]), false);
            let mut select = follow(&resolution, &[("resolve", 0)]);
            assert_eq!(
                select.action_space_kind(),
                Some(ActionSpaceKind::LookAndSelect)
            );
            assert!(actions(&mut select).len() >= recipe.size);
            vec![("resolution".into(), resolution), ("select".into(), select)]
        }
        "otj-lands" | "otj-lands-auto" => vec![
            ("priority".into(), root.fork().unwrap()),
            ("payment".into(), follow(root, &[("cast", 0)])),
        ],
        _ => unreachable!(),
    }
}
