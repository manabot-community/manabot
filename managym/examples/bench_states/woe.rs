use super::{
    advance_to, before_resolution, follow, msh::choose, settle, Action, ActionSpaceKind,
    CounterKind, Env, PlayerId, Recipe, Seat, State, Target, ZoneType,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new("knowledge-entry", "Spellscorn Coven enters beside two Virtues of Knowledge and N Hinterland Sanctifiers"),
    State::new("strength-x", "Genesis Wave with Virtue of Strength, Heartbeat of Spring and N mixed lands"),
    State::new("heartbeat-x", "Genesis Wave control with Heartbeat of Spring and the same N lands without Virtue of Strength"),
    State::new("courage-exile", "Chandra's Ignition deals N via Hinterland Sanctifier, exiling N Adventures with Virtue of Courage"),
    State::new("visions-stack", "Vantress Visions copies one of N Goblin Bombardment activations with N surviving targets"),
    State::new("woe-roles", "Croaking Curse replaces one of N Wicked Roles under Doubling Season"),
    State::new("free-the-fae", "Free the Fae mills four eligible cards through Rest in Peace beside N earlier cards"),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    // Keep the final pass before resolution observable with trivial skipping.
    seats[1].add("Mountain", 1);
    seats[1].hand.push("Lightning Bolt".into());
    let s = &mut seats[0];
    let spell = match name {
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
    s.hand.push(spell.into());
}

pub(super) fn prepare(recipe: &Recipe, env: &mut Env) {
    let game = env.fixture_game_mut();
    game.mana_payment[0] = ManaPayment::Auto;
    let n = recipe.size;
    let player = PlayerId(0);
    let pool = match recipe.state.as_str() {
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
