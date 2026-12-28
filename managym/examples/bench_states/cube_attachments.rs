use super::{
    actions, before_resolution, combat, follow,
    msh::{choose, permanent},
    until, Action, ActionSpaceKind, AttachmentTarget, CounterKind, Env, PlayerId, Recipe, Seat,
    State, Target, ZoneType,
};
use managym::{
    flow::{
        decision::Decision,
        trigger::{ExileLink, ExileReturn},
    },
    state::{ability::AbilitySet, player::ManaPayment},
};

const ANDURIL: &str = "Andúril, Flame of the West";
const HOST: &str = "Yargle, Goliath of Otaria";
const AEGIS: &str = "Assimilation Aegis";

pub(super) const STATES: &[State] = &[
    State::new(
        "anduril-defenders",
        "Andúril on Yargle makes two attacking Spirits facing N Jace tokens",
    ),
    State::new(
        "meek-entry",
        "Rise of the Dark Realms returns N 1/1s beside N Swords of the Meek in the graveyard",
    ),
    State::new(
        "meek-single",
        "One Sword of the Meek watching N 1/1s return",
    ),
    State::new(
        "dagger-single",
        "One Cloak and Dagger watching N Rogues return",
    ),
    State::new(
        "dagger-entry",
        "Rise of the Dark Realms returns N Rogues beside N Cloak and Daggers",
    ),
    State::new(
        "aegis-swap",
        "Move Assimilation Aegis between two creatures with N linked cards",
    ),
    State::new(
        "cloak-turn-up",
        "Cryptic Coat and Dissection Tools beside N cloaked or manifested creatures and N Mountains",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "anduril-defenders" => {
            a.add(HOST, 1);
            a.add(ANDURIL, 1);
            b.cycle(&["token.jace"], n);
        }
        "meek-entry" | "dagger-entry" | "meek-single" | "dagger-single" => {
            a.add("Swamp", 9);
            a.hand.push("Rise of the Dark Realms".into());
            a.graveyard = vec!["Pulse Tracker".into(); n];
            let copies = if name.ends_with("-single") { 1 } else { n };
            if name.starts_with("meek-") {
                a.graveyard
                    .extend(std::iter::repeat_n("Sword of the Meek".into(), copies));
            } else {
                a.add("Cloak and Dagger", copies);
            }
        }
        "aegis-swap" => {
            a.add(AEGIS, 1);
            a.add("Hill Giant", 1);
            a.add("Craw Wurm", 1);
            a.add("Plains", 4);
            a.graveyard = vec!["Gray Ogre".into(); n];
        }
        "cloak-turn-up" => {
            a.add("Cryptic Coat", 1);
            a.add("Dissection Tools", 1);
            a.add("Mountain", n);
            a.library_top = ["Gray Ogre", "Hill Giant"]
                .into_iter()
                .cycle()
                .take(n)
                .map(String::from)
                .collect();
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    env.fixture_game_mut().mana_payment = [ManaPayment::Auto; 2];
    match r.state.as_str() {
        "anduril-defenders" => {
            let host = permanent(env, HOST);
            let sword = permanent(env, ANDURIL);
            let game = env.fixture_game_mut();
            let target = game
                .state
                .live(game.state.permanents[host].as_ref().unwrap().object)
                .unwrap();
            game.state.permanents[sword].as_mut().unwrap().attached_to =
                Some(AttachmentTarget::Permanent(target));
            // Distinct loyalty keeps each defender selectable.
            for (i, object) in game
                .state
                .zones
                .battlefield_objects(PlayerId(1))
                .to_vec()
                .into_iter()
                .enumerate()
            {
                if game.state[object].loyalty.is_some() {
                    let id = game.state.permanent_of(object).unwrap();
                    game.state.permanents[id]
                        .as_mut()
                        .unwrap()
                        .change_counters(CounterKind::Loyalty, i as i32 + 1);
                }
            }
        }
        "aegis-swap" => {
            let game = env.fixture_game_mut();
            let source = game.state.zones.battlefield_objects(PlayerId(0))[0];
            let ability_set = AbilitySet::Printed(game.state[source].definition_id);
            let turn = game.state.turn.turn_number;
            for card in game
                .state
                .zones
                .zone_objects(ZoneType::Graveyard, PlayerId(0))
                .to_vec()
            {
                let exiled_object = game.move_object(card, ZoneType::Exile);
                game.state.exile_links.push(ExileLink {
                    source,
                    ability_set,
                    exiled_object,
                    turn,
                    returns: ExileReturn::Never,
                });
            }
        }
        "cloak-turn-up" => {
            let game = env.fixture_game_mut();
            let player = PlayerId(0);
            for i in 0..r.size {
                let top = *game
                    .state
                    .zones
                    .zone_objects(ZoneType::Library, player)
                    .last()
                    .unwrap();
                if i % 2 == 0 {
                    game.cloak(top, player);
                } else {
                    game.manifest(top, player);
                }
            }
        }
        _ => {}
    }
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut result = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "anduril-defenders" => {
            let attack = combat(root, false).unwrap();
            let resolve = before_resolution(follow(&attack, &[("attack", 0)]), false);
            let mut env = follow(&resolve, &[("resolve", 0)]);
            result.push(("resolution".into(), resolve));
            for i in 1..=2 {
                assert!(matches!(
                    env.fixture_game_mut()
                        .state
                        .suspended_decision
                        .as_ref()
                        .map(|d| &d.decision),
                    Some(Decision::EnterAttacking { .. })
                ));
                assert_eq!(actions(&mut env).len(), r.size + 1);
                result.push((format!("defender-{i}"), env.fork().unwrap()));
                env.step(0).unwrap();
            }
        }
        "meek-entry" | "dagger-entry" | "meek-single" | "dagger-single" => {
            let resolve = before_resolution(follow(root, &[("cast", 0)]), false);
            let mut order = follow(&resolve, &[("resolve", 0)]);
            assert_eq!(
                order.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            assert_eq!(
                actions(&mut order).len(),
                if r.state.ends_with("-single") {
                    r.size
                } else {
                    r.size * r.size
                }
            );
            result.push(("resolution".into(), resolve));
            result.push(("order".into(), order.fork().unwrap()));
            let attach = until(order, "optional attachment", |env| {
                !matches!(
                    env.action_space_kind(),
                    Some(ActionSpaceKind::OrderTriggers | ActionSpaceKind::Priority)
                )
            });
            result.push(("attach".into(), attach));
        }
        "aegis-swap" => {
            let mut env = root.fork().unwrap();
            for (host, label) in [
                ("Hill Giant", "resolution"),
                ("Craw Wurm", "resolution-trigger"),
            ] {
                let id = permanent(&mut env, host);
                let mut activation = follow(&env, &[("activate", 0)]);
                choose(
                    &mut activation,
                    |a| matches!(a,Action::ChooseTarget{target:Target::Permanent(p),..} if *p==id),
                );
                let equip = before_resolution(activation, false);
                let mut choice = until(follow(&equip, &[("resolve", 0)]), "copy choice", |env| {
                    actions(env)
                        .iter()
                        .any(|a| matches!(a, Action::SelectCard { .. }))
                });
                assert_eq!(
                    actions(&mut choice)
                        .iter()
                        .filter(|a| matches!(a, Action::SelectCard { .. }))
                        .count(),
                    r.size
                );
                env = until(follow(&choice, &[("choice", 0)]), "next priority", |env| {
                    env.action_space_kind() == Some(ActionSpaceKind::Priority)
                        && env.current_agent_index() == Some(0)
                });
                result.push((label.into(), equip));
                result.push((format!("copy-{host}"), choice));
            }
        }
        "cloak-turn-up" => {
            assert_eq!(
                actions(&mut result[0].1)
                    .iter()
                    .filter(|a| matches!(a, Action::TurnFaceUp { .. }))
                    .count(),
                r.size
            );
        }
        _ => unreachable!(),
    }
    result
}
