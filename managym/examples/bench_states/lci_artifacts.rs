use super::{
    actions, advance_to, before_resolution, follow,
    hob::battlefield_named,
    msh::{choose, permanent},
    settle, Action, ActionSpaceKind, AttachmentTarget, CounterKind, Env, Recipe, Seat, State,
    Target,
};
use managym::{
    flow::zones::TransformCause,
    state::{mana::Mana, player::ManaPayment, stack_object::StackObject},
};

pub(super) const STATES: &[State] = &[
    State::new("lci-foundry", "Fabrication Foundry announces X then starts paying the maximum among N mixed artifacts plus Ring and Retriever, with N graveyard targets (minimum two)"),
    State::new("lci-craft", "Four Craft sources with N Treasures and Gnomes and N graveyard materials"),
    State::new("lci-colony", "Manual Bat Colony payment from N alternating Pit of Offerings and Wastes (minimum two) beside two Plains"),
    State::new("lci-galleon", "Blasphemous Act hits N countered creatures per side beside Magmatic Galleon and Explorer's Cache"),
    State::new("lci-device", "Tinker's Tote enters beside Dowsing Device, Master's Manufactory, Cosmium Kiln, attached Equipment and N artifact creatures under a Braided Net lock"),
];

const NET: &str = "Braided Net";
const MURAL: &str = "Master's Guide-Mural";
const BRICKS: &str = "Clay-Fired Bricks";
const EQUIPMENT: [&str; 3] = ["Swashbuckler's Whip", "Glowcap Lantern", "Dire Flail"];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let [own, other] = seats;
    match name {
        "lci-foundry" => {
            own.add("Fabrication Foundry", 1);
            own.add("Sol Ring", 1);
            own.add("Myr Retriever", 1);
            own.cycle(
                &[
                    "token.treasure",
                    "Tinker's Tote",
                    "Juggernaut",
                    "token.gnome_1_1_c_artifact",
                    "Magmatic Galleon",
                    "Wurmcoil Engine",
                    "Myr Retriever",
                    "Chromatic Sphere",
                ],
                n,
            );
        }
        "lci-craft" => {
            for card in [BRICKS, NET, "Spring-Loaded Sawblades", MURAL] {
                own.add(card, 1);
            }
            own.cycle(&["token.treasure", "token.gnome_1_1_c_artifact"], n);
        }
        "lci-colony" => {
            own.add("Plains", 2);
            own.cycle(&["Pit of Offerings", "Wastes"], n.max(2));
            own.hand.push("Bat Colony".into());
        }
        "lci-galleon" => {
            own.add("Magmatic Galleon", 1);
            own.add("Explorer's Cache", 1);
            own.add("Savannah Lions", n);
            other.add("Savannah Lions", n);
            own.hand.push("Blasphemous Act".into());
        }
        "lci-device" => {
            for card in ["Dowsing Device", MURAL, BRICKS, NET, "Plains"]
                .into_iter()
                .chain(EQUIPMENT)
            {
                own.add(card, 1);
            }
            own.add("Campus Guide", n);
            own.hand.push("Tinker's Tote".into());
        }
        _ => unreachable!(),
    }
    // Identical graveyard copies collapse to one target or material.
    if matches!(name, "lci-foundry" | "lci-craft") {
        // A sole Foundry target would be chosen automatically.
        let count = if name == "lci-foundry" { n.max(2) } else { n };
        own.graveyard = super::hob::distinct_cards(count, |c| {
            c.types.is_artifact()
                && c.mana_cost
                    .as_ref()
                    .is_some_and(|m| m.mana_value <= 3 && m.x == 0)
        });
    }
    if matches!(name, "lci-galleon" | "lci-device") {
        other.add("Mountain", 1);
        other.hand.push("Lightning Bolt".into());
    }
}

pub(super) fn prepare(recipe: &Recipe, env: &mut Env) {
    let mana = match recipe.state.as_str() {
        "lci-foundry" => "2",
        "lci-craft" => "5WW",
        "lci-colony" => {
            env.fixture_game_mut().mana_payment[0] = ManaPayment::Manual;
            return;
        }
        "lci-galleon" => {
            let state = &mut *env.fixture_game_mut().state;
            for p in state.permanents.iter_mut().flatten() {
                if state.objects[p.object.slot()].name == "Savannah Lions" {
                    p.change_counters(CounterKind::PlusOnePlusOne, 1);
                }
            }
            "8R"
        }
        "lci-device" => {
            // Make each creature a distinct Dowsing Device target.
            let state = &mut *env.fixture_game_mut().state;
            for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
                if state.objects[p.object.slot()].name == "Campus Guide" {
                    p.change_counters(CounterKind::Charge, i as i32);
                }
            }
            for card in [MURAL, BRICKS, "Dire Flail"] {
                let id = permanent(env, card);
                env.fixture_game_mut()
                    .transform_permanent(id, TransformCause::Instruction);
            }
            let host = permanent(env, "Campus Guide");
            let host = env.fixture_game_mut().permanent_object(host).unwrap();
            for card in ["Swashbuckler's Whip", "Glowcap Lantern", "Dire Blunderbuss"] {
                let id = permanent(env, card);
                env.fixture_game_mut().state.permanents[id]
                    .as_mut()
                    .unwrap()
                    .attached_to = Some(AttachmentTarget::Permanent(host));
            }
            let net = permanent(env, NET);
            env.fixture_game_mut().state.permanents[net]
                .as_mut()
                .unwrap()
                .change_counters(CounterKind::Net, 3);
            "2"
        }
        _ => unreachable!(),
    };
    env.fixture_game_mut().state.players[0]
        .mana_pool
        .add(&Mana::parse(mana), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut env = root.fork().unwrap();
    if r.state == "lci-device" {
        let net = permanent(&mut env, NET);
        let host = permanent(&mut env, "Campus Guide");
        choose(
            &mut env,
            |a| matches!(a, Action::ActivateAbility { permanent, ability_index: 0, .. } if *permanent == net),
        );
        choose(
            &mut env,
            |a| matches!(a, Action::ChooseTarget {target: Target::Permanent(id), ..} if *id == host),
        );
        env = settle(env);
        assert!(
            env.fixture_game_mut().state.permanents[host]
                .as_ref()
                .unwrap()
                .tapped
        );
    }
    let mut points = vec![("priority".into(), env.fork().unwrap())];
    match r.state.as_str() {
        "lci-foundry" => {
            let id = permanent(&mut env, "Fabrication Foundry");
            choose(
                &mut env,
                |a| matches!(a, Action::ActivateAbility { permanent, ability_index: 1, .. } if *permanent == id),
            );
            points.push(("x".into(), env.fork().unwrap()));
            let max = actions(&mut env)
                .iter()
                .filter_map(|a| match a {
                    Action::ChooseMode { mode, .. } => Some(*mode),
                    _ => None,
                })
                .max()
                .unwrap();
            choose(
                &mut env,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == max),
            );
            points.push(("target".into(), env.fork().unwrap()));
            choose(&mut env, |a| matches!(a, Action::ChooseTarget { .. }));
            assert!(actions(&mut env)
                .iter()
                .all(|a| matches!(a, Action::SelectCard { .. })));
            points.push(("exile".into(), env));
        }
        "lci-craft" => {
            let id = permanent(&mut env, BRICKS);
            choose(
                &mut env,
                |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == id),
            );
            assert_eq!(
                actions(&mut env)
                    .iter()
                    .filter(|a| matches!(a, Action::SelectCard { .. }))
                    .count(),
                // N graveyard cards, three other Craft artifacts and one
                // representative for each interchangeable token kind.
                r.size + 3 + r.size.min(2)
            );
            points.push(("material".into(), env));
        }
        "lci-colony" => {
            let mut payment = follow(&env, &[("cast", 0)]);
            assert!(actions(&mut payment)
                .iter()
                .any(|a| matches!(a, Action::TapForMana { .. })));
            points.push(("payment".into(), payment));
        }
        "lci-galleon" => {
            let pass = before_resolution(follow(&env, &[("cast", 0)]), false);
            let order = follow(&pass, &[("resolve", 0)]);
            assert_eq!(
                order.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            assert_eq!(order.action_count().unwrap(), r.size + 1);
            points.push(("resolution".into(), pass));
            points.push(("order".into(), order));
        }
        "lci-device" => {
            let pass = before_resolution(follow(&env, &[("cast", 0)]), false);
            let target = advance_to(
                follow(&pass, &[("resolve", 0)]),
                ActionSpaceKind::ChooseTarget,
            );
            assert_eq!(target.action_count().unwrap(), r.size + 1);
            let tokens = super::until(target.fork().unwrap(), "Tote trigger", |env| {
                let state = &env.fixture_game_mut().state;
                state.priority.consecutive_passes == 1
                    && matches!(state.stack_objects.last(), Some(StackObject::TriggeredAbility(trigger))
                        if trigger.source_object().is_some_and(|id| state[id].name == "Tinker's Tote"))
            });
            let mut end = settle(tokens.fork().unwrap());
            assert_eq!(battlefield_named(&mut end, 0, "Gnome"), 2);
            points.push(("resolution".into(), pass));
            points.push(("target".into(), target));
            points.push(("resolution-trigger".into(), tokens));
            points.push(("settled".into(), end));
        }
        _ => unreachable!(),
    }
    points
}

#[test]
fn lci_checkpoints_preserve_the_scaling_choices() {
    for state in STATES {
        for &size in [1].iter().chain(state.sizes) {
            let recipe = super::recipe(state.name, size);
            for (label, mut env) in checkpoints(&super::build(&recipe), &recipe) {
                match (state.name, label.as_str()) {
                    ("lci-foundry", "target") => {
                        assert_eq!(env.action_count().unwrap(), size.max(2))
                    }
                    ("lci-colony", "payment") => {
                        let taps = actions(&mut env);
                        for name in ["Pit of Offerings", "Wastes", "Plains"] {
                            let id = permanent(&mut env, name);
                            assert!(taps.iter().any(|a| {
                                matches!(a, Action::TapForMana { permanent, .. } if *permanent == id)
                            }), "{name}");
                        }
                    }
                    ("lci-galleon", "order") => {
                        let mut end = settle(env);
                        assert_eq!(battlefield_named(&mut end, 0, "Treasure"), 1);
                    }
                    _ => {}
                }
            }
        }
    }
}
