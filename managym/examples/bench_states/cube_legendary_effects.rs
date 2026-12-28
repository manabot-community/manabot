use super::{
    actions, before_resolution, follow, msh::choose, settle, until, Action, ActionSpaceKind,
    CounterKind, Env, Recipe, Seat, State, StepKind,
};
use managym::state::{
    mana::Mana,
    player::{ManaFloats, ManaPayment},
};

pub(super) const STATES: &[State] = &[
    State::sized(
        "selvala-power",
        "Selvala with N Ogres, one power N, casting a Hill Giant or splitting mana",
        &[4, 6, 8],
    ),
    State::new(
        "valgavoth-wipe",
        "Pyroclasm sends N opposing Lions into Valgavoth exile",
    ),
    State::new(
        "rakdos-grants",
        "Carrion Feeder sacrifices N Lions for N Rakdos grants",
    ),
    State::new(
        "vorinclex-team",
        "Steel Overseer with N Dreadnoughts, mirrored Vorinclex and Doubling Season",
    ),
    State::new(
        "trostani-control",
        "Trostani returns N Ogres to their owners over four end steps",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "selvala-power" => {
            a.add("Selvala, Heart of the Wilds", 1);
            a.add("Gray Ogre", n);
            a.hand.push("Hill Giant".into());
        }
        "valgavoth-wipe" => {
            a.add("Valgavoth, Terror Eater", 1);
            b.add("Savannah Lions", n);
            a.hand.push("Pyroclasm".into());
        }
        "rakdos-grants" => {
            a.add("Savannah Lions", n);
            a.add("Carrion Feeder", 1);
            a.add("Rakdos, the Muscle", 1);
            a.add("Mountain", 1);
            a.library_top = vec!["Savannah Lions".into(); n];
            b.library_top = a.library_top.clone();
        }
        "vorinclex-team" => {
            a.add("Steel Overseer", 1);
            a.add("Phyrexian Dreadnought", n);
            a.add("Vorinclex, Monstrous Raider", 1);
            a.add("Doubling Season", 1);
            b.add("Vorinclex, Monstrous Raider", 1);
        }
        "trostani-control" => {
            a.add("Trostani Discordant", 1);
            a.add("Gray Ogre", n);
            a.add("Mountain", 1);
            a.hand.push("Lightning Bolt".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment = [ManaPayment::Auto; 2];
    let pool = match r.state.as_str() {
        "selvala-power" => {
            g.mana_floats[0] = ManaFloats::All;
            g.state
                .permanents
                .iter_mut()
                .flatten()
                .nth(1)
                .unwrap()
                .change_counters(CounterKind::PlusOnePlusOne, r.size as i32 - 2);
            "G"
        }
        "valgavoth-wipe" => "1R",
        _ => return,
    };
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "selvala-power" => {
            choose(&mut e, |a| {
                matches!(
                    a,
                    Action::TapForMana { .. } | Action::ActivateAbility { .. }
                )
            });
            assert!(e.action_count().unwrap() > 1);
            rows.push(("split".into(), e));
            let entry = before_resolution(follow(root, &[("cast", 0)]), false);
            rows.push(("resolution-entry".into(), entry.fork().unwrap()));
            rows.push((
                "resolution-trigger".into(),
                before_resolution(follow(&entry, &[("resolve", 0)]), false),
            ));
            return rows;
        }
        "rakdos-grants" => {
            for _ in 0..r.size {
                e = settle(follow(&e, &[("activate", 0)]));
            }
        }
        "valgavoth-wipe" | "vorinclex-team" => {
            let cast = r.state == "valgavoth-wipe";
            let pending = before_resolution(
                follow(root, &[(if cast { "cast" } else { "activate" }, 0)]),
                false,
            );
            let label = if cast { "resolution" } else { "resolve-batch" };
            rows.push((label.into(), pending.fork().unwrap()));
            e = follow(&pending, &[("resolve", 0)]);
            if !cast {
                assert_eq!(e.action_space_kind(), Some(ActionSpaceKind::Modal));
                rows.push(("replacement".into(), e));
                return rows;
            }
        }
        "trostani-control" => {
            for i in 0..4 {
                e = until(e, "Trostani trigger", |e| {
                    let g = e.fixture_game_mut();
                    g.state.turn.current_step_kind() == StepKind::End
                        && g.state.stack_objects.len() == 1
                        && g.state.priority.consecutive_passes == 1
                });
                if i == 0 || i == 3 {
                    rows.push((
                        if i == 0 {
                            "resolution-entry"
                        } else {
                            "resolution-trigger"
                        }
                        .into(),
                        e.fork().unwrap(),
                    ));
                }
                e = follow(&e, &[("resolve", 0)]);
            }
            return rows;
        }
        _ => unreachable!(),
    }
    assert_eq!(
        actions(&mut e)
            .iter()
            .filter(|a| matches!(a, Action::CastSpell { .. }))
            .count(),
        r.size
    );
    rows.push(("grants".into(), e));
    rows
}
