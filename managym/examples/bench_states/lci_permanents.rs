use super::{
    actions, advance_to, before_resolution, float_everything, follow,
    msh::{choose, permanent},
    settle, until, Action, ActionSpaceKind, CounterKind, Env, ManaFloats, PlayerId, Recipe, Seat,
    State, StepKind,
};
use managym::{
    flow::zones::TransformCause,
    state::{
        effect::{EffectDuration, Modification},
        mana::Mana,
        player::ManaPayment,
    },
};

const JEWEL: &str = "The Enigma Jewel";
const GRINDER: &str = "Brass's Tunnel-Grinder";
const WELL: &str = "The Everflowing Well";
const JOURNAL: &str = "Tarrian's Journal";
const VEHICLE: &str = "The Belligerent";
const OGRE: &str = "Gray Ogre";

// Distinct names keep graveyard offers separate. All have activated abilities
// and can be cast with Mountains under the Tomb's permission.
const DONORS: [&str; 16] = [
    "Gingerbrute",
    "Raccoon Rallier",
    "Kindlespark Duo",
    "Shivan Dragon",
    "Zookeeper Mechan",
    "Three Tree Mascot",
    "Hired Claw",
    "Pit Automaton",
    "Flamecache Gecko",
    "Camera Launcher",
    "Ragged Playmate",
    "Ripchain Razorkin",
    "Haywire Mite",
    "Barkform Harvester",
    "Aetherjacket",
    "Pacesetter Paragon",
];

pub(super) const STATES: &[State] = &[
    State::new("jewel-craft", "The Enigma Jewel picks among N tapped Llanowar Elves and N graveyard cards with activated abilities (4..16)"),
    State::new("locus-copy", "Locus of Enlightenment crafted from N Zookeeper Mechans, each donating a mana ability and a targeted ability (N >= 4)"),
    State::new("calendar-untap", "The Millennium Calendar at the turn boundary with N tapped lands and creatures, every fourth stunned"),
    State::new("twists-explore", "Two Maps make a Gray Ogre explore under N Twists and Turns, ordering replacements and scrying once each (N >= 2)"),
    State::new("cave-producers", "Tecutlan, the Searing Rift and The Myriad Pools float alongside N distinct basic lands for Sol Ring"),
    State::new("basic-producers", "Same Sol Ring payment with basics in place of both mana-source readers"),
    State::new("tomb-permissions", "The Belligerent attacks, then The Tomb of Aclazotz grants three casts among N graveyard creatures (4..16)"),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    match name {
        "jewel-craft" => {
            a.add(JEWEL, 1);
            a.add("Llanowar Elves", n);
            a.graveyard = DONORS[..n].iter().map(|&name| name.into()).collect();
        }
        "locus-copy" => {
            a.add(JEWEL, 1);
            a.add(OGRE, 1);
            a.add("Hill Giant", 1);
            a.add("Mountain", 7);
            a.graveyard = vec!["Zookeeper Mechan".into(); n];
            b.add("Mountain", 1);
            b.hand.push("Lightning Bolt".into());
        }
        "calendar-untap" => {
            a.add("Mountain", 1);
            a.hand.push("Lightning Bolt".into());
            b.add("Mountain", 1);
            b.hand.push("Lightning Bolt".into());
            b.add("The Millennium Calendar", 1);
            b.cycle(&["Island", OGRE], n);
        }
        "twists-explore" => {
            a.add("Twists and Turns", n);
            a.add(OGRE, 1);
            a.cycle(&["token.map"], 2);
            a.library_top.push("Craw Wurm".into());
            b.add("Mountain", 1);
            b.hand.push("Lightning Bolt".into());
        }
        "cave-producers" | "basic-producers" => {
            if name == "cave-producers" {
                a.add(GRINDER, 1);
                a.add(WELL, 1);
            } else {
                a.add("Mountain", 1);
                a.add("Island", 1);
            }
            a.cycle(&["Mountain", "Island"], n);
            a.hand.push("Sol Ring".into());
        }
        "tomb-permissions" => {
            a.add(JOURNAL, 1);
            a.add(VEHICLE, 1);
            a.add("Mountain", 9);
            a.library_top.push("Forest".into());
            a.graveyard = DONORS[..n].iter().map(|&name| name.into()).collect();
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    match r.state.as_str() {
        "jewel-craft" | "locus-copy" => {
            let g = env.fixture_game_mut();
            g.mana_payment[0] = ManaPayment::Auto;
            g.state.players[0].mana_pool.add(&Mana::parse("8U"), None);
            if r.state == "jewel-craft" {
                for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
                    p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
                    p.tapped = true;
                }
            }
        }
        "calendar-untap" => {
            let g = env.fixture_game_mut();
            // Only the Islands and Ogres are part of the untap batch.
            let batch: Vec<_> = g
                .state
                .permanents
                .iter()
                .flatten()
                .filter(|p| matches!(g.state[p.object].name.as_str(), "Island" | OGRE))
                .map(|p| g.state.permanent_of(p.object).unwrap())
                .collect();
            for (i, id) in batch.into_iter().enumerate() {
                let p = g.state.permanents[id].as_mut().unwrap();
                p.tapped = true;
                if i % 4 == 3 {
                    p.change_counters(CounterKind::Stun, 1);
                }
            }
        }
        "twists-explore" => {
            env.fixture_game_mut().state.players[0]
                .mana_pool
                .add(&Mana::parse("2"), None);
        }
        "cave-producers" | "basic-producers" => {
            if r.state == "cave-producers" {
                for name in [GRINDER, WELL] {
                    let id = permanent(env, name);
                    env.fixture_game_mut()
                        .transform_permanent(id, TransformCause::Instruction);
                }
            }
            let g = env.fixture_game_mut();
            g.mana_floats[0] = ManaFloats::All;
            g.mana_payment[0] = ManaPayment::Manual;
            for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
                p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
            }
        }
        "tomb-permissions" => {
            let tomb = permanent(env, JOURNAL);
            let vehicle = permanent(env, VEHICLE);
            let g = env.fixture_game_mut();
            g.transform_permanent(tomb, TransformCause::Instruction);
            let affected = g.affected_permanent(vehicle).unwrap();
            g.apply_continuous(
                None,
                PlayerId(0),
                [affected],
                Modification::BecomeCreature,
                EffectDuration::EndOfTurn,
            );
        }
        _ => unreachable!(),
    }
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    let n = r.size;
    match r.state.as_str() {
        "jewel-craft" | "locus-copy" => {
            choose(&mut e, |a| {
                matches!(
                    a,
                    Action::ActivateAbility {
                        ability_index: 1,
                        ..
                    }
                )
            });
            if r.state == "jewel-craft" {
                let mut points = vec![("priority".into(), root.fork().unwrap())];
                for i in 0..2 * n {
                    assert_eq!(
                        actions(&mut e)
                            .iter()
                            .filter(|a| matches!(a, Action::SelectCard { .. }))
                            .count(),
                        2 * n - i
                    );
                    if i == 0 || i == n || i == 2 * n - 1 {
                        points.push((format!("pick-{}", i + 1), e.fork().unwrap()));
                    }
                    choose(&mut e, |a| matches!(a, Action::SelectCard { .. }));
                }
                return points;
            }
            // The first four identical materials are forced. Keep selecting
            // after the minimum until all optional materials are exiled.
            for _ in 4..n {
                choose(&mut e, |a| matches!(a, Action::SelectCard { .. }));
            }
            let pass = before_resolution(e, false);
            let mut locus = settle(pass.fork().unwrap());
            let id = permanent(&mut locus, "Locus of Enlightenment");
            assert_eq!(
                locus
                    .fixture_game_mut()
                    .characteristics(id)
                    .activated_abilities
                    .len(),
                2 * n
            );
            let mut target = follow(&locus, &[("activate", 0)]);
            choose(&mut target, |a| matches!(a, Action::ChooseTarget { .. }));
            let mut copy = advance_to(target, ActionSpaceKind::ChooseTarget);
            assert!(actions(&mut copy)
                .iter()
                .any(|a| matches!(a, Action::Decline { .. })));
            vec![
                ("resolution".into(), pass),
                ("priority".into(), locus),
                ("retarget".into(), copy),
            ]
        }
        "calendar-untap" => {
            let pass = until(e, "last end-step pass", |e| {
                let state = &e.fixture_game_mut().state;
                state.turn.current_step_kind() == StepKind::End
                    && state.priority.consecutive_passes == 1
            });
            let mut upkeep = follow(&pass, &[("resolve", 0)]);
            let state = &upkeep.fixture_game_mut().state;
            assert_eq!(state.turn.current_step_kind(), StepKind::Upkeep);
            assert_eq!(state.stack_objects.len(), 1);
            let mut resolved = settle(upkeep.fork().unwrap());
            let calendar = permanent(&mut resolved, "The Millennium Calendar");
            assert_eq!(
                resolved.fixture_game_mut().state.permanents[calendar]
                    .as_ref()
                    .unwrap()
                    .counter_count(CounterKind::Time),
                (n - n / 4) as i32
            );
            vec![("resolution".into(), pass), ("upkeep".into(), upkeep)]
        }
        "twists-explore" => {
            let pass = before_resolution(follow(root, &[("activate", 0)]), false);
            let mut order = follow(&pass, &[("resolve", 0)]);
            assert_eq!(order.action_space_kind(), Some(ActionSpaceKind::Modal));
            assert_eq!(actions(&mut order).len(), n);
            let scry = follow(&order, &[("choice", 0)]);
            assert_eq!(scry.action_space_kind(), Some(ActionSpaceKind::Scry));
            let mut last = scry.fork().unwrap();
            for _ in 1..n {
                choose(&mut last, |a| {
                    matches!(
                        a,
                        Action::ScryCard {
                            to_bottom: false,
                            ..
                        }
                    )
                });
                if last.action_space_kind() == Some(ActionSpaceKind::Modal) {
                    choose(&mut last, |a| {
                        matches!(a, Action::ChooseMode { mode: 0, .. })
                    });
                }
            }
            assert_eq!(last.action_space_kind(), Some(ActionSpaceKind::Scry));
            let settled = settle(last.fork().unwrap());
            let mut again =
                advance_to(follow(&settled, &[("activate", 0)]), ActionSpaceKind::Modal);
            assert_eq!(actions(&mut again).len(), n);
            vec![
                ("second-explore".into(), again),
                ("resolution".into(), pass),
                ("order".into(), order),
                ("first".into(), scry),
                ("last".into(), last),
            ]
        }
        "cave-producers" | "basic-producers" => {
            let pool = float_everything(root);
            let mut pay = follow(&pool, &[("cast", 0)]);
            let expected = if r.state == "cave-producers" {
                n + 2
            } else {
                2
            };
            assert_eq!(actions(&mut pay).len(), expected);
            vec![("pool".into(), pool), ("spend".into(), pay)]
        }
        "tomb-permissions" => {
            let attacker = advance_to(e, ActionSpaceKind::DeclareAttacker);
            e = until(
                follow(&attacker, &[("attack", 0)]),
                "postcombat main",
                |e| e.fixture_game_mut().state.turn.current_step_kind() == StepKind::PostcombatMain,
            );
            let tomb = permanent(&mut e, "The Tomb of Aclazotz");
            let mut points = Vec::new();
            for grants in 1..=3 {
                if grants > 1 {
                    e.fixture_game_mut().state.permanents[tomb]
                        .as_mut()
                        .unwrap()
                        .tapped = false;
                    e.scenario_refresh().unwrap();
                }
                choose(
                    &mut e,
                    |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == tomb),
                );
                e = settle(e);
                let offered = actions(&mut e);
                assert!(offered.iter().any(|a| matches!(a, Action::PlayLand { .. })));
                assert_eq!(
                    offered
                        .iter()
                        .filter_map(|a| match a {
                            Action::CastSpell { object, .. } => Some(*object),
                            _ => None,
                        })
                        .collect::<std::collections::BTreeSet<_>>()
                        .len(),
                    n
                );
                points.push((format!("grants-{grants}"), e.fork().unwrap()));
            }
            // A shared offer must still spend just one grant at a time.
            for name in &DONORS[..3] {
                let state = &e.fixture_game_mut().state;
                let card = state
                    .zones
                    .zone_objects(super::ZoneType::Graveyard, PlayerId(0))
                    .iter()
                    .copied()
                    .find(|&id| state[id].name == *name)
                    .unwrap();
                choose(
                    &mut e,
                    |a| matches!(a, Action::CastSpell {object, ..} if *object == card),
                );
                e = settle(e);
            }
            assert!(!actions(&mut e)
                .iter()
                .any(|a| matches!(a, Action::CastSpell { .. })));
            points
        }
        _ => unreachable!(),
    }
}
