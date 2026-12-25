use super::{
    actions, advance_to, before_resolution, first_action, follow, msh::choose, reach, settle,
    until, Action, ActionSpaceKind, Env, PlayerId, Recipe, Seat, State, ZoneType,
};
use managym::{
    flow::trigger::{ExileLink, ExileReturn},
    state::{
        ability::AbilitySet,
        mana::{Color, Mana},
        permanent::ValueChoice,
        player::ManaPayment,
    },
};

pub(super) const STATES: &[State] = &[
    State::new(
        "helm-maps",
        "Transmutation Font makes a Blood under N Worldwalker Helms and Doubling Season",
    ),
    State::new(
        "duplicator-clues",
        "Sacrifice N Clues, pay Esoteric Duplicator each time and order the end step copies",
    ),
    State::sized(
        "vessel-grants",
        "N Memory Vessels grant both seats seven cards each until the next turn",
        &[1, 2, 4],
    ),
    State::new(
        "font-names",
        "Transmutation Font sacrifices three differently named tokens among N artifacts while a Treasure must pay the last mana",
    ),
    State::new(
        "abolisher-sources",
        "Grand Abolisher faces N mixed permanents and Lightning Bolt",
    ),
    State::new(
        "vista-colors",
        "Tarnation Vista funds Progenitus beside N extra colored permanents",
    ),
    State::new(
        "journey-lands",
        "Omenpath Journey searches among N extra lands with repeated names and N creatures",
    ),
    State::new(
        "forge-links",
        "N Territory Forges each inherit a different Fomori Vault's abilities",
    ),
];

const BASICS: &[&str] = &["Plains", "Island", "Swamp", "Mountain", "Forest"];

pub(super) fn seats(name: &str, n: usize, [s, opp]: &mut [Seat; 2]) {
    opp.add("Mountain", 1);
    opp.hand.push("Lightning Bolt".into());
    s.hand.push("Forest".into());
    match name {
        "helm-maps" => {
            s.add("Transmutation Font", 1);
            s.add("Worldwalker Helm", n);
            s.add("Doubling Season", 1);
        }
        "duplicator-clues" => {
            s.add("Esoteric Duplicator", 1);
            s.cycle(&["token.clue"], n);
        }
        "vessel-grants" => {
            s.add("Memory Vessel", n);
            for seat in [s, opp] {
                seat.library_top.extend(
                    ["Forest", "Mountain", "Lightning Bolt"]
                        .into_iter()
                        .cycle()
                        .take(7 * n)
                        .map(String::from),
                );
            }
        }
        "font-names" => {
            s.add("Transmutation Font", 1);
            s.cycle(&["token.clue", "token.food", "token.blood", "token.map"], n);
            s.cycle(&["token.treasure"], 1);
        }
        "abolisher-sources" => {
            s.add("Grand Abolisher", 1);
            // A land activation keeps opposing priority visible through the spell ban.
            opp.add("Fomori Vault", 1);
            opp.add("Mountain", 2);
            opp.cycle(
                &["Sol Ring", "Llanowar Elves", "Forest", "Doubling Season"],
                n,
            );
        }
        "vista-colors" => {
            s.add("Tarnation Vista", 1);
            s.cycle(BASICS, 6);
            s.cycle(
                &[
                    "Serra Angel",
                    "Fog Bank",
                    "Vampire Nighthawk",
                    "Gray Ogre",
                    "Craw Wurm",
                ],
                5,
            );
            s.cycle(&["Gray Ogre", "Craw Wurm", "Badgermole Cub"], n);
            s.hand.push("Progenitus".into());
        }
        "journey-lands" => {
            s.hand.push("Omenpath Journey".into());
            s.library_top
                .extend(BASICS.iter().cycle().take(n).map(|c| c.to_string()));
            s.library_top
                .extend(std::iter::repeat_n("Gray Ogre".into(), n));
        }
        "forge-links" => {
            s.add("Territory Forge", n);
            s.graveyard
                .extend(std::iter::repeat_n("Fomori Vault".into(), n));
            s.hand.push("Prophetic Prism".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(recipe: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    let p = PlayerId(0);
    g.mana_payment[0] = ManaPayment::Auto;
    match recipe.state.as_str() {
        "forge-links" => {
            let sources = g.state.zones.battlefield_objects(p).to_vec();
            let donors = g.state.zones.zone_objects(ZoneType::Graveyard, p).to_vec();
            for (source, donor) in sources.into_iter().zip(donors) {
                let ability_set = AbilitySet::Printed(g.state[source].definition_id);
                let exiled_object = g.move_object(donor, ZoneType::Exile);
                let turn = g.state.turn.turn_number;
                g.state.exile_links.push(ExileLink {
                    source,
                    ability_set,
                    exiled_object,
                    turn,
                    returns: ExileReturn::Never,
                });
            }
        }
        "vista-colors" => {
            let id = g
                .lookup_current_permanent(g.state.zones.battlefield_objects(p)[0])
                .unwrap();
            g.state.permanents[id].as_mut().unwrap().chosen =
                Some(ValueChoice::Color(Color::Red).into());
        }
        "duplicator-clues" | "font-names" | "journey-lands" => {
            let mana = match recipe.state.as_str() {
                "duplicator-clues" => (4 * recipe.size).to_string(),
                "font-names" => "2".into(),
                _ => "3G".into(),
            };
            g.state.players[0].mana_pool.add(&Mana::parse(&mana), None);
        }
        _ => {}
    }
}

pub(super) fn checkpoints(root: &Env, recipe: &Recipe) -> Vec<(String, Env)> {
    let mut env = root.fork().unwrap();
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    let n = recipe.size;
    match recipe.state.as_str() {
        "helm-maps" => {
            env = follow(root, &[("activate", 0)]);
            let resolution = before_resolution(env, false);
            env = follow(&resolution, &[("resolve", 0), ("choice", 0)]);
            rows.push(("resolution".into(), resolution));
            assert_eq!(actions(&mut env).len(), n + 1);
            rows.push(("order".into(), env.fork().unwrap()));
            for _ in 1..n {
                env.step(0).unwrap();
            }
            assert_eq!(actions(&mut env).len(), 2);
            rows.push(("last".into(), env));
        }
        "duplicator-clues" => {
            for i in 0..n {
                let pay = advance_to(follow(&env, &[("activate", 1)]), ActionSpaceKind::PayOrNot);
                env = pay.fork().unwrap();
                choose(&mut env, |a| matches!(a, Action::PayCost { .. }));
                env = settle(env);
                assert_eq!(env.fixture_game_mut().state.delayed_triggers.len(), i + 1);
                if i + 1 == n {
                    rows.push(("pay".into(), pay));
                }
            }
            let order = reach(&env, "order");
            rows.push(("stored".into(), env));
            rows.push(("order".into(), order.fork().unwrap()));
            let first = until(order, "first copy", |e| {
                e.fixture_game_mut().state.stack_objects.len() == n
                    && e.fixture_game_mut().state.priority.consecutive_passes == 1
            });
            rows.push(("resolve-batch".into(), first.fork().unwrap()));
            rows.push(("resolution".into(), first));
        }
        "vessel-grants" => {
            for _ in 0..n {
                env = settle(follow(&env, &[("activate", 0)]));
            }
            assert_eq!(
                env.fixture_game_mut().state.cast_permissions.grants.len(),
                14 * n
            );
            rows.push(("granted".into(), env.fork().unwrap()));
            for _ in 0..128 {
                let previous = env.fork().unwrap();
                let pass = first_action(&mut env, "resolve").unwrap();
                env.step(pass as i64).unwrap();
                if env
                    .fixture_game_mut()
                    .state
                    .cast_permissions
                    .grants
                    .is_empty()
                {
                    rows.push(("before-expiry".into(), previous));
                    return rows;
                }
            }
            panic!("grants never expired")
        }
        "font-names" => {
            env = follow(root, &[("activate", 1)]);
            for label in ["first", "second", "third"] {
                assert!(actions(&mut env)
                    .iter()
                    .any(|a| matches!(a, Action::SelectCard { .. })));
                rows.push((label.into(), env.fork().unwrap()));
                choose(&mut env, |a| matches!(a, Action::SelectCard { .. }));
            }
        }
        "abolisher-sources" => {
            env = follow(root, &[("resolve", 0)]);
            assert_eq!(env.current_agent_index().unwrap(), 1);
            rows.push(("opponent".into(), env));
        }
        "vista-colors" | "forge-links" => {
            assert!(first_action(&mut env, "cast").is_some());
            env.fixture_game_mut().mana_payment[0] = ManaPayment::Manual;
            env.scenario_refresh().unwrap();
            rows.push(("manual".into(), follow(&env, &[("cast", 0)])));
        }
        "journey-lands" => {
            let entry = before_resolution(follow(root, &[("cast", 0)]), false);
            let trigger = before_resolution(follow(&entry, &[("resolve", 0)]), false);
            let pick = follow(&trigger, &[("resolve", 0)]);
            assert_ne!(pick.action_space_kind(), Some(ActionSpaceKind::Priority));
            rows.push(("resolution".into(), trigger));
            rows.push(("pick".into(), pick));
        }
        _ => unreachable!(),
    }
    rows
}
