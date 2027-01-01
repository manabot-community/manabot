use super::{
    actions, before_resolution, combat, follow, msh::choose, settle, until, Action,
    ActionSpaceKind, CounterKind, Env, PlayerId, Recipe, Seat, State, StepKind, ZoneType,
};
use managym::{
    flow::cast_permission::PlayGrant,
    state::permission::{PlayDuration, PlayTerms},
};

pub(super) const STATES: &[State] = &[
    State::new(
        "calix-copy",
        "Calix connects beside 2N Glimmers and Doubling Season, copying an enchantment",
    ),
    State::new(
        "moon-everywhere",
        "N Everywhere lands under Dryad, Harbinger and Blood Moon beside Hauntwoods",
    ),
    State::new(
        "fires-hand",
        "Fires of Invention with N spells in hand and N in exile beside four tapped lands",
    ),
    State::new(
        "fires-lands",
        "Fires of Invention with N spells in hand and N in exile beside N tapped lands",
    ),
    State::new(
        "occupation-attack",
        "N firebending Soldiers attack beside Fire Nation Occupation",
    ),
    State::new(
        "garenbrig-upkeep",
        "Court of Garenbrig doubles counters on N creatures on successive upkeeps",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    match name {
        "calix-copy" => {
            a.add("Calix, Guided by Fate", 1);
            a.add("Doubling Season", 1);
            a.cycle(&["token.glimmer"], n);
        }
        "moon-everywhere" => {
            a.add("Overlord of the Hauntwoods", 1);
            a.add("Dryad of the Ilysian Grove", 1);
            a.add("Harbinger of the Seas", 1);
            a.add("Blood Moon", 1);
            a.cycle(&["token.everywhere"], n);
        }
        "fires-hand" | "fires-lands" => {
            a.add("Fires of Invention", 1);
            a.add("Plains", if name == "fires-hand" { 4 } else { n });
            a.hand = super::hob::distinct_cards(n, |c| {
                c.types.is_creature()
                    && c.inset.is_none()
                    && c.alternative_costs.is_empty()
                    && c.activated_abilities.is_empty()
                    && c.mana_cost
                        .as_ref()
                        .is_some_and(|m| m.x == 0 && m.mana_value == 1)
            });
            a.hand.extend_from_within(..);
            // Keep a land in the seeded opener so trivial skipping stops on our main phase.
            a.library_top = vec!["Plains".into(); 2 * n];
        }
        "occupation-attack" => {
            a.add("Fire Nation Occupation", 1);
            a.cycle(&["token.soldier"], n);
        }
        "garenbrig-upkeep" => {
            a.add("Court of Garenbrig", 1);
            a.add("Gray Ogre", n);
            b.add("Mountain", 1);
            b.hand.push("Lightning Bolt".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    match r.state.as_str() {
        "calix-copy" => {
            // Keep doubled Constellation counters from making combat lethal.
            g.state.players[1].life = 1000;
            let state = &mut *g.state;
            // Distinguish the otherwise equivalent Glimmer choices.
            for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
                if state.objects[p.object.slot()].name == "Glimmer Token" {
                    p.change_counters(CounterKind::PlusOnePlusOne, (10 * i) as i32);
                }
            }
        }
        "fires-hand" | "fires-lands" => {
            let player = PlayerId(0);
            let hand = g.state.zones.zone_objects(ZoneType::Hand, player).to_vec();
            for id in hand.into_iter().take(r.size) {
                let object = g.move_object(id, ZoneType::Exile);
                g.state.cast_permissions.grant(PlayGrant::new(
                    object,
                    player,
                    PlayDuration::ThisTurn,
                    PlayTerms::default(),
                ));
            }
            let state = &mut *g.state;
            for p in state.permanents.iter_mut().flatten() {
                if state.objects[p.object.slot()].types.is_land() {
                    p.tapped = true;
                }
            }
        }
        "garenbrig-upkeep" => {
            let state = &mut *g.state;
            state.monarch = Some(PlayerId(0));
            for p in state.permanents.iter_mut().flatten() {
                if state.objects[p.object.slot()].name == "Gray Ogre" {
                    p.change_counters(CounterKind::PlusOnePlusOne, 1 << 29);
                }
            }
        }
        _ => {}
    }
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut env = root.fork().unwrap();
    match r.state.as_str() {
        "calix-copy" => {
            let attack = until(env, "Calix attack", |e| {
                e.action_space_kind() == Some(ActionSpaceKind::DeclareAttacker)
                    && actions(e).iter().any(|a| matches!(a,
                        Action::DeclareAttacker { permanent, attack: Some(_), .. }
                        if e.fixture_game_mut().characteristics(*permanent).name == "Calix, Guided by Fate"))
            });
            let mut pay = until(follow(&attack, &[("attack", 0)]), "Calix copy", |e| {
                e.action_space_kind() == Some(ActionSpaceKind::PayOrNot)
            });
            let offer = pay.fork().unwrap();
            choose(&mut pay, |a| matches!(a, Action::PayCost { .. }));
            assert_eq!(
                pay.action_count().unwrap(),
                2 * r.size + 1,
                "{:?}",
                actions(&mut pay)
            );
            vec![("offer".into(), offer), ("copy".into(), pay)]
        }
        "occupation-attack" => {
            env = combat(root, false).unwrap();
            for _ in 1..r.size {
                choose(&mut env, |a| {
                    matches!(
                        a,
                        Action::DeclareAttacker {
                            attack: Some(_),
                            ..
                        }
                    )
                });
            }
            let order = follow(&env, &[("attack", 0)]);
            assert_eq!(
                order.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            vec![("last".into(), env), ("order".into(), order)]
        }
        "garenbrig-upkeep" => {
            let mut rows = Vec::new();
            for (checkpoint, expected) in
                [("resolution", 1 << 30), ("resolution-trigger", i32::MAX)]
            {
                env = until(env, "Court targets", |e| {
                    e.action_space_kind() == Some(ActionSpaceKind::ChooseTarget)
                        && e.fixture_game_mut().state.turn.current_step_kind() == StepKind::Upkeep
                });
                choose(&mut env, |a| matches!(a, Action::Decline { .. }));
                let pass = before_resolution(env, false);
                env = settle(pass.fork().unwrap());
                assert_eq!(
                    env.fixture_game_mut()
                        .state
                        .permanents
                        .iter()
                        .flatten()
                        .filter(|p| p.counter_count(CounterKind::PlusOnePlusOne) == expected)
                        .count(),
                    r.size
                );
                rows.push((checkpoint.into(), pass));
            }
            rows
        }
        "fires-hand" | "fires-lands" => {
            assert_eq!(
                actions(&mut env)
                    .iter()
                    .filter(|a| matches!(a, Action::CastSpell { .. }))
                    .count(),
                2 * r.size,
                "{:?} {:?}",
                actions(&mut env),
                env.fixture_game_mut().state.turn.current_step_kind()
            );
            vec![("priority".into(), env)]
        }
        "moon-everywhere" => vec![("priority".into(), env)],
        _ => unreachable!(),
    }
}
