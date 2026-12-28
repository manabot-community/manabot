use super::{
    actions, advance_to, before_resolution, combat, follow, reach, settle, until, Action,
    ActionSpaceKind, Env, Recipe, Seat, State, Target,
};
use managym::state::{mana::Mana, player::ManaPayment};

const NADAAR: &str = "Nadaar, Selfless Paladin";
pub(super) const STATES: &[State] = &[
    State::new(
        "gandalf-deaths",
        "Day of Judgment destroys N Solemn Simulacrums alongside Gandalf the White",
    ),
    State::new("simulacrum-deaths", "Same wrath without Gandalf"),
    State::new(
        "yorion-blink",
        "Yorion selects and returns N Thragtusks at end step",
    ),
    State::new(
        "spirit-blocks",
        "N Spirits on each side, menace, a decayed Zombie and Academic Dispute",
    ),
    State::new(
        "spirit-blocks-optional",
        "Same Spirit combat without Academic Dispute",
    ),
    State::new(
        "ooze-end",
        "Biogenic Ooze and Wilderness Reclamation beside N Ooze tokens",
    ),
    State::new(
        "nadaar-venture",
        "N Ephemerates blink Nadaar under Gandalf, stacking two ventures per blink",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    match name {
        "gandalf-deaths" | "simulacrum-deaths" => {
            if name == "gandalf-deaths" {
                a.add("Gandalf the White", 1);
            }
            a.add("Solemn Simulacrum", n);
            a.hand.push("Day of Judgment".into());
        }
        "yorion-blink" => {
            a.add("Thragtusk", n);
            a.hand.push("Yorion, Sky Nomad".into());
        }
        "spirit-blocks" | "spirit-blocks-optional" => {
            a.add("Thought-Stalker Warlock", 1);
            a.cycle(&["token.zombie_2_2_b_decayed"], 1);
            a.cycle(&["token.spirit"], n);
            b.cycle(&["token.spirit"], n);
            b.add("Gray Ogre", 2);
            a.hand.push("Academic Dispute".into());
        }
        "ooze-end" => {
            a.add("Biogenic Ooze", 1);
            a.add("Wilderness Reclamation", 1);
            a.cycle(&["token.ooze_2_2_g"], n);
            a.add("Forest", 4);
            a.add("Mountain", 1);
            a.hand.push("Lightning Bolt".into());
        }
        "nadaar-venture" => {
            a.add(NADAAR, 1);
            a.add("Gandalf the White", 1);
            a.hand.extend(std::iter::repeat_n("Ephemerate".into(), n));
        }
        _ => unreachable!(),
    }
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let mana = match r.state.as_str() {
        "gandalf-deaths" | "simulacrum-deaths" => "2WW".into(),
        "yorion-blink" => "3WW".into(),
        "spirit-blocks" | "spirit-blocks-optional" => "R".into(),
        "ooze-end" => return,
        "nadaar-venture" => "W".repeat(r.size),
        _ => unreachable!(),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(&mana), None);
}

fn cast_at(root: &Env, name: &str) -> Env {
    let mut e = advance_to(follow(root, &[("cast", 0)]), ActionSpaceKind::ChooseTarget);
    let i = actions(&mut e)
        .iter()
        .position(|a| {
            let Action::ChooseTarget {
                target: Target::Permanent(id),
                ..
            } = a
            else {
                return false;
            };
            let s = &e.fixture_game_mut().state;
            s[s.permanents[*id].as_ref().unwrap().object].name == name
        })
        .unwrap();
    e.step(i as i64).unwrap();
    e
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let cast = || follow(root, &[("cast", 0)]);
    match r.state.as_str() {
        "gandalf-deaths" | "simulacrum-deaths" => {
            vec![("resolution-wipe".into(), before_resolution(cast(), false))]
        }
        "yorion-blink" => {
            let mut e = until(cast(), "blink selection", |e| {
                actions(e)
                    .iter()
                    .any(|a| matches!(a, Action::SelectCard { .. }))
            });
            let mut rows = vec![("first".into(), e.fork().unwrap())];
            for i in 0..r.size {
                if i + 1 == r.size {
                    rows.push(("last".into(), e.fork().unwrap()));
                }
                let pick = actions(&mut e)
                    .iter()
                    .position(|a| matches!(a, Action::SelectCard { .. }))
                    .unwrap();
                e.step(pick as i64).unwrap();
            }
            rows.push((
                "resolution-entry".into(),
                before_resolution(reach(&e, "end-step-trigger"), false),
            ));
            rows
        }
        "spirit-blocks" | "spirit-blocks-optional" => {
            let e = if r.state == "spirit-blocks" {
                settle(cast_at(root, "Gray Ogre"))
            } else {
                root.fork().unwrap()
            };
            vec![("blocks".into(), combat(&e, true).unwrap())]
        }
        "ooze-end" => {
            let e = until(
                reach(root, "end-step-trigger"),
                "first end step pass",
                |e| e.fixture_game_mut().state.priority.consecutive_passes == 1,
            );
            vec![
                ("resolution-trigger".into(), e.fork().unwrap()),
                ("resolution".into(), before_resolution(e, false)),
            ]
        }
        "nadaar-venture" => {
            let mut e = root.fork().unwrap();
            for i in 1..=r.size {
                e = until(cast_at(&e, NADAAR), "doubled venture", |e| {
                    e.action_space_kind() == Some(ActionSpaceKind::Priority)
                        && e.fixture_game_mut().state.stack_objects.len() == 2 * i
                });
            }
            let first = advance_to(e, ActionSpaceKind::Modal);
            // Take the first route through each dungeon, then repeat the Mine.
            let mut done = first.fork().unwrap();
            for mode in 0..3 {
                if done.action_space_kind() != Some(ActionSpaceKind::Modal) {
                    break;
                }
                done.step(mode).unwrap();
                done = until(done, "next dungeon or empty stack", |e| {
                    let kind = e.action_space_kind();
                    let state = &e.fixture_game_mut().state;
                    (kind == Some(ActionSpaceKind::Modal)
                        && state.players[0].dungeon.current.is_none())
                        || (kind == Some(ActionSpaceKind::Priority)
                            && state.stack_objects.is_empty())
                });
            }
            let mut done = settle(done);
            if r.size >= 8 {
                assert_eq!(
                    done.fixture_game_mut().state.players[0]
                        .dungeon
                        .completed
                        .count_ones(),
                    3
                );
            }
            vec![("dungeon".into(), first), ("completed".into(), done)]
        }
        _ => unreachable!(),
    }
}
