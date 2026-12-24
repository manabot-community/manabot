use super::{
    actions, advance_to, before_resolution, cube_wheels::resolution_path, damage, follow,
    msh::choose, msh_connive::cast, settle, Action, ActionSpaceKind, CounterKind, Env, PlayerId,
    Recipe, Seat, State, Target, ZoneType,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "woe-end",
        "The End searches N Hill Giants in each of hand, graveyard and library",
    ),
    State::new(
        "woe-eerie",
        "Eerie Interference prevents damage to N blocked Ogres",
    ),
    State::new(
        "woe-crescendo",
        "Gnawing Crescendo triggers for N dying Ogres",
    ),
    State::new(
        "woe-ice",
        "Ice Out with N bargain candidates including the only two Treasures",
    ),
    State::new(
        "woe-farsight",
        "Bargained Farsight Ritual over N extra library cards",
    ),
    State::new(
        "woe-rowan",
        "Bargained Rowan's Grim Search over N extra library cards",
    ),
    State::new("knowledge-entry", "Spellscorn Coven enters beside two Virtues of Knowledge and N Hinterland Sanctifiers"),
    State::new("strength-x", "Genesis Wave with Virtue of Strength, Heartbeat of Spring and N mixed lands"),
    State::new("heartbeat-x", "Genesis Wave control with Heartbeat of Spring and the same N lands without Virtue of Strength"),
    State::new("courage-exile", "Chandra's Ignition deals N via Hinterland Sanctifier, exiling N Adventures with Virtue of Courage"),
    State::new("visions-stack", "Vantress Visions copies one of N Goblin Bombardment activations with N surviving targets"),
    State::new("woe-roles", "Croaking Curse replaces one of N Wicked Roles under Doubling Season"),
    State::new("free-the-fae", "Free the Fae mills four eligible cards through Rest in Peace beside N earlier cards"),
];

pub(super) fn seats(name: &str, n: usize, [s, opponent]: &mut [Seat; 2]) {
    // Keep the final pass before resolution observable with trivial skipping.
    opponent.add("Mountain", 1);
    opponent.hand.push("Lightning Bolt".into());
    let spell = match name {
        "woe-end" => {
            opponent.add("Hill Giant", 1);
            opponent.graveyard = vec!["Hill Giant".into(); n];
            opponent.hand.extend_from_slice(&opponent.graveyard);
            opponent.library_top.clone_from(&opponent.graveyard);
            "The End"
        }
        "woe-eerie" | "woe-crescendo" => {
            s.add("Gray Ogre", n);
            opponent.add("Hill Giant", n);
            s.add("Mountain", 1);
            s.hand.push("Lightning Bolt".into());
            if name == "woe-eerie" {
                "Eerie Interference"
            } else {
                "Gnawing Crescendo"
            }
        }
        "woe-ice" => {
            s.hand.push("Opt".into());
            s.cycle(&["token.treasure"], 2);
            s.cycle(&["token.food"], n.saturating_sub(2));
            "Ice Out"
        }
        "woe-farsight" | "woe-rowan" => {
            s.cycle(&["token.food"], 1);
            s.library_top = [
                "Island",
                "Swamp",
                "Mountain",
                "Forest",
                "Gray Ogre",
                "Hill Giant",
                "Opt",
                "Plains",
            ]
            .into_iter()
            .cycle()
            .take(n + 8)
            .map(String::from)
            .collect();
            if name == "woe-farsight" {
                "Farsight Ritual"
            } else {
                "Rowan's Grim Search"
            }
        }
        "knowledge-entry" => {
            s.add("Virtue of Knowledge", 2);
            s.add("Hinterland Sanctifier", n);
            "Spellscorn Coven"
        }
        "strength-x" | "heartbeat-x" => {
            if name == "strength-x" {
                s.add("Virtue of Strength", 1);
            }
            s.add("Heartbeat of Spring", 1);
            s.cycle(&["Forest", "Breeding Pool", "Island", "Forest"], n);
            "Genesis Wave"
        }
        "courage-exile" => {
            s.add("Hinterland Sanctifier", 1);
            s.add("Virtue of Courage", 1);
            s.library_top = [
                "Virtue of Courage",
                "Picklock Prankster",
                "Minecart Daredevil",
                "Vantress Transmuter",
            ]
            .into_iter()
            .cycle()
            .take(n)
            .map(String::from)
            .collect();
            "Chandra's Ignition"
        }
        "visions-stack" => {
            s.add("Goblin Bombardment", 1);
            s.add("Gray Ogre", 2 * n);
            "Virtue of Knowledge"
        }
        "woe-roles" => {
            s.add("Gray Ogre", n);
            s.hand.push("Doubling Season".into());
            "Vantress Transmuter"
        }
        "free-the-fae" => {
            s.add("Rest in Peace", 1);
            s.hand = vec!["Shock".into(); n];
            s.library_top = [
                "Lightning Bolt",
                "Shock",
                "Picklock Prankster",
                "Spellscorn Coven",
            ]
            .map(String::from)
            .into();
            "Picklock Prankster"
        }
        _ => unreachable!(),
    };
    if is_instant_state(name) {
        s.hand.insert(0, spell.into());
        s.hand.push("Plains".into());
    } else {
        s.hand.push(spell.into());
    }
}

pub(super) fn prepare(recipe: &Recipe, env: &mut Env) {
    let game = env.fixture_game_mut();
    game.mana_payment[0] = ManaPayment::Auto;
    let n = recipe.size;
    let player = PlayerId(0);
    let pool = match recipe.state.as_str() {
        "woe-end" => "2BB",
        "woe-eerie" => "2W",
        "woe-crescendo" => "2R",
        "woe-ice" => "U",
        "woe-farsight" => "2UU",
        "woe-rowan" => "2B",
        "knowledge-entry" => "3B",
        "strength-x" | "heartbeat-x" => return,
        "courage-exile" => {
            let state = &mut *game.state;
            state.players[1].life = 80;
            let source = state.zones.battlefield_objects(player)[0];
            let id = state.permanent_of(source).unwrap();
            state.permanents[id]
                .as_mut()
                .unwrap()
                .change_counters(CounterKind::PlusOnePlusOne, n as i32 - 1);
            "10RRRRUU"
        }
        "visions-stack" => {
            for (i, permanent) in game
                .state
                .permanents
                .iter_mut()
                .flatten()
                .skip(1)
                .take(2 * n)
                .enumerate()
            {
                permanent.change_counters(CounterKind::Charge, i as i32);
            }
            "1U"
        }
        "woe-roles" => {
            // Put the existing Roles on before the doubler enters.
            for host in game.state.zones.battlefield_objects(player).to_vec() {
                let id = game.state.permanent_of(host).unwrap();
                game.create_token_attached("token.wicked_role", player, id)
                    .unwrap();
            }
            let season = game.state.zones.zone_objects(ZoneType::Hand, player)[0];
            game.move_object(season, ZoneType::Battlefield);
            "2U"
        }
        "free-the-fae" => {
            for id in game
                .state
                .zones
                .zone_objects(ZoneType::Hand, player)
                .to_vec()
            {
                if game.state[id].name == "Shock" {
                    game.move_object(id, ZoneType::Exile);
                }
            }
            "1U"
        }
        _ => unreachable!(),
    };
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, recipe: &Recipe) -> Vec<(String, Env)> {
    if is_instant_state(&recipe.state) {
        return instant_checkpoints(root, recipe);
    }
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    match recipe.state.as_str() {
        "knowledge-entry" => {
            let entry = before_resolution(follow(root, &[("cast", 0)]), false);
            let order = advance_to(entry.fork().unwrap(), ActionSpaceKind::OrderTriggers);
            rows.push(("resolution".into(), entry));
            rows.push(("order".into(), order));
        }
        "strength-x" | "heartbeat-x" => {
            let x = follow(root, &[("cast", 0)]);
            let mut manual = x.fork().unwrap();
            manual.fixture_game_mut().mana_payment[0] = ManaPayment::Manual;
            choose(
                &mut manual,
                |a| matches!(a, Action::ChooseMode {mode, ..} if *mode == recipe.size),
            );
            rows.push(("x".into(), x));
            rows.push(("payment".into(), manual));
        }
        "courage-exile" => {
            let trigger = advance_to(follow(root, &[("cast", 0)]), ActionSpaceKind::Modal);
            let mut exile = settle(trigger.fork().unwrap());
            assert_eq!(
                exile
                    .fixture_game_mut()
                    .state
                    .zones
                    .zone_objects(ZoneType::Exile, PlayerId(0))
                    .len(),
                recipe.size
            );
            rows.push(("trigger".into(), trigger));
            rows.push(("exile".into(), exile));
        }
        "visions-stack" => {
            let mut env = root.fork().unwrap();
            for _ in 0..recipe.size {
                env = follow(&env, &[("activate", 0)]);
                choose(&mut env, |a| {
                    matches!(
                        a,
                        Action::ChooseTarget {
                            target: Target::Player(PlayerId(1)),
                            ..
                        }
                    )
                });
                env = advance_to(env, ActionSpaceKind::Priority);
            }
            let abilities = follow(&env, &[("adventure", 0)]);
            assert!(abilities.action_count().unwrap() >= recipe.size);
            let targets = advance_to(
                follow(&abilities, &[("choice", 0)]),
                ActionSpaceKind::ChooseTarget,
            );
            rows.push(("abilities".into(), abilities));
            rows.push(("retarget".into(), targets));
        }
        "woe-roles" | "free-the-fae" => {
            let resolution = before_resolution(follow(root, &[("adventure", 0)]), false);
            let choice = follow(&resolution, &[("resolve", 0)]);
            rows.push(("resolution".into(), resolution));
            rows.push(("choice".into(), choice));
        }
        _ => unreachable!(),
    }
    rows
}

fn is_instant_state(name: &str) -> bool {
    matches!(
        name,
        "woe-end" | "woe-eerie" | "woe-crescendo" | "woe-ice" | "woe-farsight" | "woe-rowan"
    )
}

fn instant_checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    if r.state == "woe-ice" {
        cast(&mut e, "Opt");
        assert_eq!(e.current_agent_index().unwrap(), 0);
        let priority = e.fork().unwrap();
        cast(&mut e, "Ice Out");
        assert_eq!(e.fixture_game_mut().state.stack_objects.len(), 2);
        return vec![("priority".into(), priority)];
    }
    cast(&mut e, &r.seats[0].hand[0]);
    if matches!(r.state.as_str(), "woe-eerie" | "woe-crescendo") {
        let hit = damage(&settle(e)).expect("blocked combat");
        let mut rows = vec![("damage".into(), hit.fork().unwrap())];
        if r.state == "woe-crescendo" {
            let mut deaths = follow(&hit, &[("damage", 0)]);
            deaths = advance_to(deaths, ActionSpaceKind::Priority);
            assert_eq!(deaths.fixture_game_mut().state.stack_objects.len(), r.size);
            rows.push(("resolve-batch".into(), deaths));
        }
        return rows;
    }
    if r.state != "woe-end" {
        choose(&mut e, |a| matches!(a, Action::PayCost { .. }));
    }
    let start = before_resolution(e, false);
    let mut pick = follow(&start, &[("resolve", 0)]);
    if r.state == "woe-end" {
        // Interchangeable copies can share an offer. Count the actual exiles.
        let mut end = pick.fork().unwrap();
        resolution_path(&mut end, |_| {});
        assert_eq!(
            end.fixture_game_mut()
                .state
                .zones
                .zone_objects(ZoneType::Exile, PlayerId(1))
                .len(),
            3 * r.size + 1
        );
    } else {
        let count = actions(&mut pick)
            .iter()
            .filter(|a| matches!(a, Action::SelectCard { .. }))
            .count();
        assert_eq!(count, if r.state == "woe-farsight" { 8 } else { 4 });
    }
    let mut rows = vec![
        ("resolve-batch".into(), start),
        ("pick".into(), pick.fork().unwrap()),
    ];
    if r.state == "woe-rowan" {
        for _ in 0..2 {
            choose(&mut pick, |a| matches!(a, Action::SelectCard { .. }));
        }
        assert_eq!(
            pick.action_space_kind(),
            Some(ActionSpaceKind::LookAndSelect)
        );
        rows.push(("order".into(), pick));
    }
    rows
}
