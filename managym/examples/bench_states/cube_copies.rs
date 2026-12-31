use super::{
    advance_to, before_resolution, follow, msh::choose, settle, until, Action,
    ActionSpaceKind as Kind, CounterKind, Env, Recipe, Seat, State, StepKind, Target,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new("kiki-conscripts", "Kiki-Jiki copies Zealous Conscripts N times, untapping itself each time, then sacrifices the copies at end step"),
    State::new("balloon-conscripts", "The Jolly Balloon Man copies the latest Zealous Conscripts N times before end-step sacrifices"),
    State::new("kitsa-retarget", "Kitsa copies Pyrokinesis divided between two targets among N distinct Ogres (N >= 2)"),
    State::new("batroc-targets", "Batroc kicked N times chooses among 2N distinct Ogres"),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "kiki-conscripts" | "balloon-conscripts" => {
            a.add(
                if name == "kiki-conscripts" {
                    "Kiki-Jiki, Mirror Breaker"
                } else {
                    "The Jolly Balloon Man"
                },
                1,
            );
            a.add("Zealous Conscripts", 1);
        }
        "kitsa-retarget" => {
            a.add("Kitsa, Otterball Elite", 1);
            a.hand.push("Pyrokinesis".into());
            b.add("Gray Ogre", n);
        }
        "batroc-targets" => {
            a.hand.push("Batroc the Leaper".into());
            b.add("Gray Ogre", 2 * n);
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment = [ManaPayment::Auto; 2];
    let mana = match r.state.as_str() {
        "balloon-conscripts" => {
            g.state.players[0]
                .mana_pool
                .add(&Mana::parse(&r.size.to_string()), None);
            return;
        }
        "kiki-conscripts" => return,
        "kitsa-retarget" => "6RR".into(),
        "batroc-targets" => format!("{}R", 1 + 2 * r.size),
        _ => unreachable!(),
    };
    for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
        p.change_counters(CounterKind::PlusOnePlusOne, i as i32 + 1);
    }
    g.state.players[0].mana_pool.add(&Mana::parse(&mana), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    let mut e = root.fork().unwrap();
    match r.state.as_str() {
        "kiki-conscripts" | "balloon-conscripts" | "saheeli-copies" => {
            let mut ids = e
                .fixture_game_mut()
                .state
                .permanents
                .iter()
                .enumerate()
                .filter_map(|(i, p)| {
                    p.as_ref()
                        .map(|_| managym::state::game_object::PermanentId(i))
                });
            let copier = ids.next().unwrap();
            let mut conscripts = ids.next().unwrap();
            for i in 0..r.size {
                e = follow(&e, &[("activate", 0)]);
                if i == 0 && r.state == "saheeli-copies" {
                    assert_eq!(e.action_count().unwrap(), r.size);
                    rows.push(("targets".into(), e.fork().unwrap()));
                }
                if e.action_space_kind() == Some(Kind::ChooseTarget) {
                    choose(
                        &mut e,
                        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == conscripts),
                    );
                }
                e = before_resolution(e, false);
                if i + 1 == r.size {
                    rows.push(("resolution".into(), e.fork().unwrap()));
                }
                e = advance_to(e, Kind::ChooseTarget);
                choose(
                    &mut e,
                    |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == copier),
                );
                e = settle(e);
                if r.state == "balloon-conscripts" {
                    let last = e.fixture_game_mut().state.permanents.len() - 1;
                    conscripts = managym::state::game_object::PermanentId(last);
                }
            }
            let placement = until(e, "postcombat main", |env| {
                let g = env.fixture_game_mut();
                g.state.turn.current_step_kind() == StepKind::PostcombatMain
                    && g.state.priority.consecutive_passes == 1
            });
            let end = until(placement.fork().unwrap(), "end step", |env| {
                let g = env.fixture_game_mut();
                g.state.turn.current_step_kind() == StepKind::End
                    && g.state.stack_objects.len() == r.size
                    && g.state.priority.consecutive_passes == 1
            });
            rows.push(("resolution-entry".into(), placement));
            rows.push(("resolution-trigger".into(), end));
        }
        "kitsa-retarget" => {
            e = follow(root, &[("cast", 0), ("choice", 0), ("choice", 0)]);
            choose(&mut e, |a| matches!(a, Action::Decline { .. }));
            let copy = |a: &Action| {
                matches!(
                    a,
                    Action::ActivateAbility {
                        ability_index: 1,
                        ..
                    }
                )
            };
            e = until(e, "copy ability", |env| {
                super::actions(env).iter().any(copy)
            });
            choose(&mut e, copy);
            if e.action_space_kind() == Some(Kind::ChooseTarget) {
                choose(&mut e, |a| {
                    matches!(
                        a,
                        Action::ChooseTarget {
                            target: Target::StackSpell(_),
                            ..
                        }
                    )
                });
            }
            e = advance_to(e, Kind::ChooseTarget);
            rows.push(("retarget".into(), e));
        }
        "batroc-targets" => {
            e = follow(root, &[("cast", 0)]);
            choose(
                &mut e,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == r.size),
            );
            e = before_resolution(e, false);
            rows.push(("resolution".into(), e.fork().unwrap()));
            e = advance_to(e, Kind::ChooseTarget);
            rows.push(("first-target".into(), e.fork().unwrap()));
            for _ in 1..r.size {
                choose(&mut e, |a| {
                    matches!(
                        a,
                        Action::ChooseTarget {
                            target: Target::Permanent(_),
                            ..
                        }
                    )
                });
            }
            rows.push(("last-target".into(), e));
        }
        _ => unreachable!(),
    }
    rows
}
