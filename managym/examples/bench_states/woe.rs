use super::{
    actions, advance_to, before_resolution, cube_wheels::resolution_path, damage, follow,
    msh::{choose, permanent},
    msh_connive::cast,
    settle, Action, ActionSpaceKind, AttachmentTarget, CounterKind, Env, ManaFloats, PlayerId,
    Recipe, Seat, State, Target, ZoneType,
};
use managym::state::{mana::Mana, player::ManaPayment};

const AGATHA: &str = "Agatha of the Vile Cauldron";
const ASHIOK: &str = "Ashiok, Wicked Manipulator";
const KCI: &str = "Krark-Clan Ironworks";
const CHANDRA: &str = "Chandra, Torch of Defiance";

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
    State::new("woe-agatha", "Boosted Agatha prices N Steel Hellkites"),
    State::new("woe-auras", "Archon and Eriette with N mixed Roles, Control Magic and an opposing planeswalker"),
    State::new("woe-auras-control", "Same Roles and Control Magic with Gray Ogres replacing Archon and Eriette"),
    State::new("woe-ashiok", "Channel with Ashiok, K'rrik, Mana Confluence, Dismember and N extra library cards"),
    State::new("woe-food", "Sacrifice N Foods to Ironworks with Experimental Confectioner and Elvish Archivist"),
];

pub(super) fn seats(name: &str, n: usize, [s, opponent]: &mut [Seat; 2]) {
    // Keep the final pass before resolution observable with trivial skipping.
    opponent.add("Mountain", 1);
    opponent.hand.push("Lightning Bolt".into());
    if matches!(name, "woe-auras" | "woe-auras-control") {
        s.add("Gray Ogre", n);
        s.add("Control Magic", 1);
        opponent.add("Wind Drake", 1);
        opponent.add(CHANDRA, 1);
        if name == "woe-auras" {
            s.add("Archon of the Wild Rose", 1);
            opponent.add("Eriette of the Charmed Apple", 1);
        } else {
            s.add("Gray Ogre", 1);
            opponent.add("Gray Ogre", 1);
        }
        return;
    }
    let spell = match name {
        "woe-agatha" => {
            s.add(AGATHA, 1);
            s.add("Steel Hellkite", n);
            return;
        }
        "woe-ashiok" => {
            s.add(ASHIOK, 1);
            s.add("K'rrik, Son of Yawgmoth", 1);
            s.add("Mana Confluence", 1);
            s.library_top = vec!["Island".into(); n];
            s.hand
                .extend(["Dismember".into(), "Walking Ballista".into()]);
            "Channel"
        }
        "woe-food" => {
            s.add(KCI, 1);
            s.add("Experimental Confectioner", 1);
            s.add("Elvish Archivist", 1);
            s.cycle(&["token.food"], n);
            "Chromatic Sphere"
        }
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
    let name = recipe.state.as_str();
    if matches!(name, "woe-auras" | "woe-auras-control") {
        let aura = permanent(env, "Control Magic");
        let host = permanent(env, "Wind Drake");
        let walker = permanent(env, CHANDRA);
        let game = env.fixture_game_mut();
        let object = game.permanent_object(host).unwrap();
        game.state.permanents[aura].as_mut().unwrap().attached_to =
            Some(AttachmentTarget::Permanent(object));
        game.state.permanents[walker]
            .as_mut()
            .unwrap()
            .change_counters(CounterKind::Loyalty, 4);
        let bodies = game.state.zones.battlefield_objects(PlayerId(0)).to_vec();
        for (i, &object) in bodies.iter().take(recipe.size).enumerate() {
            let host = game.state.permanent_of(object).unwrap();
            let (role, owner) = if i % 2 == 0 {
                ("token.wicked_role", PlayerId(0))
            } else {
                ("token.cursed_role", PlayerId(1))
            };
            game.create_token_attached(role, owner, host).unwrap();
        }
        return;
    }
    let game = env.fixture_game_mut();
    game.mana_payment[0] = ManaPayment::Auto;
    let n = recipe.size;
    let player = PlayerId(0);
    let pool = match name {
        "woe-agatha" | "woe-ashiok" => {
            let agatha = name == "woe-agatha";
            let id = permanent(env, if agatha { AGATHA } else { ASHIOK });
            let game = env.fixture_game_mut();
            let (kind, amount, mana) = if agatha {
                (CounterKind::PlusOnePlusOne, 2, "1")
            } else {
                game.mana_floats[0] = ManaFloats::All;
                (CounterKind::Loyalty, 5, "GG")
            };
            game.state.permanents[id]
                .as_mut()
                .unwrap()
                .change_counters(kind, amount);
            game.state.players[0]
                .mana_pool
                .add(&Mana::parse(mana), None);
            return;
        }
        "woe-food" => {
            game.mana_payment[0] = ManaPayment::Manual;
            let state = &mut *game.state;
            for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
                if state.objects[p.object.slot()].name == "Food Token" {
                    p.change_counters(CounterKind::Charge, i as i32);
                }
            }
            return;
        }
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
        "woe-agatha" => {}
        "woe-auras" | "woe-auras-control" => {
            rows.push((
                "attack".into(),
                advance_to(root.fork().unwrap(), ActionSpaceKind::DeclareAttacker),
            ));
        }
        "woe-ashiok" => {
            let mut e = root.fork().unwrap();
            cast(&mut e, "Channel");
            e = settle(e);
            e.fixture_game_mut().mana_payment[0] = ManaPayment::Manual;
            rows.push(("channel".into(), e.fork().unwrap()));
            let mut phyrexian = e.fork().unwrap();
            cast(&mut phyrexian, "Dismember");
            rows.push(("phyrexian".into(), phyrexian));
            cast(&mut e, "Walking Ballista");
            choose(
                &mut e,
                |a| matches!(a, Action::ChooseMode {mode, ..} if *mode == recipe.size.div_ceil(2)),
            );
            rows.push(("payment".into(), e.fork().unwrap()));
            for _ in 0..recipe.size {
                choose(&mut e, |a| matches!(a, Action::PayLifeToAddMana { .. }));
            }
            assert_eq!(
                e.fixture_game_mut()
                    .state
                    .zones
                    .zone_objects(ZoneType::Exile, PlayerId(0))
                    .len(),
                recipe.size
            );
        }
        "woe-food" => {
            let mut e = follow(root, &[("cast", 0)]);
            let kci = permanent(&mut e, KCI);
            for i in 0..recipe.size {
                if !matches!(
                    super::actions(&mut e).first(),
                    Some(Action::SelectCard { .. })
                ) {
                    choose(
                        &mut e,
                        |a| matches!(a, Action::ActivateAbility { permanent, .. } | Action::TapForMana { permanent, .. } if *permanent == kci),
                    );
                }
                if i == 0 {
                    rows.push(("sacrifice".into(), e.fork().unwrap()));
                }
                let food = permanent(&mut e, "Food Token");
                let target = e.fixture_game_mut().permanent_object(food).unwrap();
                choose(
                    &mut e,
                    |a| matches!(a, Action::SelectCard { object, .. } if *object == target),
                );
            }
            rows.push(("payment".into(), e.fork().unwrap()));
            choose(&mut e, |a| matches!(a, Action::PayCost { .. }));
            // One Archivist trigger for the Food entries plus one per sacrifice.
            {
                let order = advance_to(e.fork().unwrap(), ActionSpaceKind::OrderTriggers);
                assert_eq!(order.action_count().unwrap(), recipe.size + 1);
                rows.push(("order".into(), order));
            }
            let mut rats = settle(e);
            let state = &rats.fixture_game_mut().state;
            assert_eq!(
                state
                    .zones
                    .battlefield_objects(PlayerId(0))
                    .iter()
                    .filter(|&&object| state[object].name == "Rat Token")
                    .count(),
                recipe.size
            );
            rows.push(("rats".into(), rats));
        }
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
