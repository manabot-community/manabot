use super::{
    actions, combat, follow, msh::choose, settle, until, Action, CounterKind, Env, PlayerId,
    Recipe, Seat, State, ZoneType,
};
use managym::{
    flow::combat::AttackTarget,
    state::{mana::Mana, permanent::Designation, player::ManaPayment},
};

const ROOM: &str = "Spiked Corridor // Torture Pit";
const BOLT: &str = "Lightning Bolt";
const SIZES: &[usize] = &[4, 8, 16];

pub(super) const STATES: &[State] = &[
    State::sized(
        "mox-prisms",
        "N off-color Moxen and paid Prism filters funding Gray Ogre",
        SIZES,
    ),
    State::sized(
        "will-recasts",
        "Yawgmoth's Will opens Dark Ritual and N free artifacts",
        &[2, 4, 8],
    ),
    State::sized(
        "saga-construct",
        "Urza's Saga makes a Construct beside N artifacts and N Rooms",
        SIZES,
    ),
    State::sized(
        "moon-shortfall",
        "Magus of the Moon cuts Vindicate off N Scrublands",
        SIZES,
    ),
    State::sized(
        "ring-crown",
        "Samwise chooses a Ring-bearer from N Ogres to attack the monarch",
        SIZES,
    ),
    State::sized(
        "room-sieges",
        "Unlock a Room before attacking one of N Sieges",
        SIZES,
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push(BOLT.into());
    match name {
        "mox-prisms" => {
            a.cycle(&["Mox Jet", "Mox Pearl", "Mox Sapphire"], n);
            a.add("Prophetic Prism", 2);
            a.hand.push("Gray Ogre".into());
        }
        "will-recasts" => {
            // Distinct spells keep the graveyard choices from folding together.
            a.graveyard.extend(
                [
                    "Mox Jet",
                    "Mox Ruby",
                    "Mox Sapphire",
                    "Mox Pearl",
                    "Mox Emerald",
                    "Black Lotus",
                    "Lotus Petal",
                    "Mana Crypt",
                ]
                .into_iter()
                .take(n)
                .map(String::from),
            );
            a.graveyard.push("Dark Ritual".into());
            a.hand.push("Yawgmoth's Will".into());
        }
        "saga-construct" => {
            a.add("Mox Jet", n);
            a.add(ROOM, n);
            a.hand.push("Urza's Saga".into());
        }
        "moon-shortfall" => {
            a.add("Scrubland", n);
            a.hand
                .extend(["Magus of the Moon".into(), "Vindicate".into()]);
        }
        "ring-crown" => {
            a.add("Gray Ogre", n);
            a.hand.extend(vec!["Samwise the Stouthearted".into(); 2]);
            a.library_top.push("Plains".into());
        }
        "room-sieges" => {
            a.add("Invasion of Gobakhan", n);
            a.add(ROOM, n);
            a.add("Gray Ogre", 1);
        }
        _ => unreachable!(),
    }
    if name != "mox-prisms" {
        a.add("Mountain", 1);
    }
    a.hand.push(BOLT.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let mana = match r.state.as_str() {
        "will-recasts" => "BBBB",
        "moon-shortfall" => "RRR",
        "ring-crown" => {
            for (i, p) in g
                .state
                .permanents
                .iter_mut()
                .flatten()
                .take(r.size)
                .enumerate()
            {
                p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
            }
            g.state.monarch = Some(PlayerId(1));
            "WWWW"
        }
        "room-sieges" => {
            for p in g.state.permanents.iter_mut().flatten().take(r.size) {
                p.change_counters(CounterKind::Defense, 3);
            }
            "RRRRRRRR"
        }
        _ => return,
    };
    g.state.players[0].mana_pool.add(&Mana::parse(mana), None);
}

fn cast(e: &mut Env, name: &str) {
    let offered = actions(e);
    let g = e.fixture_game_mut();
    let i = offered
        .iter()
        .position(
            |a| matches!(a, Action::CastSpell { object, .. } if g.state[*object].name == name),
        )
        .unwrap();
    e.step(i as i64).unwrap();
}

fn spells(e: &mut Env) -> Vec<String> {
    let offered = actions(e);
    let g = e.fixture_game_mut();
    offered
        .iter()
        .filter_map(|a| match a {
            Action::CastSpell { object, .. } => Some(g.state[*object].name.to_string()),
            _ => None,
        })
        .collect()
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let n = r.size;
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    let mut e = root.fork().unwrap();
    match r.state.as_str() {
        "mox-prisms" => {
            cast(&mut e, "Gray Ogre");
            e = settle(e);
            let g = e.fixture_game_mut();
            assert!(g
                .state
                .permanents
                .iter()
                .flatten()
                .any(|p| p.tapped && g.state[p.object].name == "Prophetic Prism"));
        }
        "will-recasts" => {
            assert_eq!(spells(&mut e).len(), 2);
            cast(&mut e, "Yawgmoth's Will");
            e = settle(e);
            assert_eq!(spells(&mut e).len(), n + 2);
            rows.push(("graveyard".into(), e.fork().unwrap()));
            cast(&mut e, "Dark Ritual");
            e = settle(e);
            assert_eq!(
                e.fixture_game_mut()
                    .state
                    .zones
                    .size(ZoneType::Exile, PlayerId(0)),
                2
            );
            assert_eq!(spells(&mut e).len(), n + 1);
        }
        "moon-shortfall" => {
            assert!(spells(&mut e).iter().any(|s| s == "Vindicate"));
            cast(&mut e, "Magus of the Moon");
            e = settle(e);
            assert_eq!(spells(&mut e), [BOLT]);
        }
        "saga-construct" => {
            e = settle(follow(root, &[("land", 0)]));
            e = until(e, "chapter II", |env| {
                super::first_action(env, "activate").is_some()
            });
            rows.push(("chapter-two".into(), e.fork().unwrap()));
            e = settle(follow(&e, &[("activate", 0)]));
            let id = super::msh::permanent(&mut e, "Construct Token");
            let power = n as i32 + 1;
            assert_eq!(
                e.fixture_game_mut().characteristics(id).pt(),
                (power, power)
            );
        }
        "ring-crown" => {
            cast(&mut e, "Samwise the Stouthearted");
            e = settle(e);
            cast(&mut e, "Samwise the Stouthearted");
            e = until(e, "bearer", |env| {
                actions(env)
                    .iter()
                    .filter(|a| matches!(a, Action::SelectCard { .. }))
                    .count()
                    == n + 1
            });
            rows.push(("bearer".into(), e.fork().unwrap()));
            let bearer = super::msh::permanent(&mut e, "Gray Ogre");
            let object = e.fixture_game_mut().state.permanents[bearer]
                .as_ref()
                .unwrap()
                .object;
            choose(
                &mut e,
                |a| matches!(a, Action::SelectCard { object: id, .. } if *id == object),
            );
            e = settle(e);
            assert!(e.fixture_game_mut().state.permanents[bearer]
                .as_ref()
                .unwrap()
                .has_designation(Designation::RingBearer));
            let attack = |a: &Action| {
                matches!(a, Action::DeclareAttacker {
                    permanent, attack: Some(AttackTarget::Player(_)), ..
                } if *permanent == bearer)
            };
            e = until(e, "bearer attacks", |env| actions(env).iter().any(attack));
            choose(&mut e, attack);
            // Decline the remaining attacks so only the bearer hits the monarch.
            e = until(e, "Ring trigger", |env| {
                !env.fixture_game_mut().state.stack_objects.is_empty()
            });
            e = super::advance_to(e, super::ActionSpaceKind::Discard);
            rows.push(("ring-discard".into(), e.fork().unwrap()));
            let offered = actions(&mut e);
            let g = e.fixture_game_mut();
            let i = offered.iter().position(|a| {
                matches!(a, Action::SelectCard { object, .. } if g.state[*object].name == "Plains")
            }).unwrap();
            e.step(i as i64).unwrap();
            e = settle(e);
            e = until(e, "monarch trigger", |env| {
                !env.fixture_game_mut().state.stack_objects.is_empty()
            });
            rows.push(("crown".into(), e.fork().unwrap()));
            e = settle(e);
            assert_eq!(e.fixture_game_mut().state.monarch, Some(PlayerId(0)));
        }
        "room-sieges" => {
            assert_eq!(
                actions(&mut e)
                    .iter()
                    .filter(|a| matches!(a, Action::UnlockDoor { .. }))
                    .count(),
                2 * n
            );
            choose(&mut e, |a| matches!(a, Action::UnlockDoor { .. }));
            e = combat(&settle(e), false).unwrap();
            let siege = |a: &Action| {
                matches!(
                    a,
                    Action::DeclareAttacker {
                        attack: Some(AttackTarget::Permanent(_)),
                        ..
                    }
                )
            };
            assert_eq!(actions(&mut e).iter().filter(|a| siege(a)).count(), n);
            rows.push(("sieges".into(), e.fork().unwrap()));
            choose(&mut e, siege);
            e = until(e, "battle damage", |env| {
                env.fixture_game_mut()
                    .state
                    .permanents
                    .iter()
                    .flatten()
                    .take(n)
                    .any(|p| p.counter_count(CounterKind::Defense) == 1)
            });
        }
        _ => unreachable!(),
    }
    rows.push(("after".into(), e));
    rows
}
