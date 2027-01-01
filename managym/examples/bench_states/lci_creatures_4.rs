use super::{
    actions, before_resolution, combat, follow,
    hob::battlefield_named,
    msh::{choose, permanent},
    msh_connive::cast,
    settle, until, Action, ActionSpaceKind as Kind, CounterKind, Env, Recipe, Seat, State,
};
use managym::{
    flow::zones::TransformCause,
    state::{mana::Mana, player::ManaPayment},
};

const HULK: &str = "Threefold Thunderhulk";
const TYRANT: &str = "The Mycotyrant";
const KING: &str = "Sovereign Okinec Ahau";
const BRIDGE: &str = "Unstable Glyphbridge";
const OGRE: &str = "Gray Ogre";
const MINSC: &str = "Minsc, Beloved Ranger";

pub(super) const STATES: &[State] = &[
    State::new("thunderhulk-attack", "Threefold Thunderhulk attacks for N and makes N Gnomes"),
    State::new("mycotyrant-end", "The Mycotyrant makes N Fungi at end step and counts them"),
    State::new("okinec-attack", "Sovereign Okinec Ahau attacks beside N pumped Ogres"),
    State::new("sunbird-craft", "Craft Sunbird Standard with N colored cards across two zones and pay for Minsc (N >= 4)"),
    State::new("throne-craft", "Craft Throne of the Grim Captain among N creatures including Changelings across two zones (N >= 4)"),
    State::new("glyphbridge-sweep", "Unstable Glyphbridge chooses among N creatures per seat"),
    State::new("wanderglyph-attack", "After a spell, N Ogres face Sandswirl Wanderglyph, Jace and two battles"),
    State::new("wanderglyph-control", "Same defenders with an Ogre instead of Sandswirl Wanderglyph"),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    // Keep a land in the opening seven so trivial skipping stops on our main phase.
    a.library_top = vec!["Plains".into(); n.saturating_sub(24)];
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "thunderhulk-attack" => {
            a.add(HULK, 1);
            a.add("Wastes", 2);
        }
        "mycotyrant-end" => a.add(TYRANT, 1),
        "okinec-attack" => {
            a.add(KING, 1);
            a.add(OGRE, n);
        }
        "sunbird-craft" | "throne-craft" => {
            assert!(n >= 4);
            let materials = if name == "sunbird-craft" {
                a.add("Sunbird Standard", 1);
                a.hand.push(MINSC.into());
                [
                    OGRE,
                    "Savannah Lions",
                    "Craw Wurm",
                    "Vampire Interloper",
                    "Hullbreacher",
                ]
            } else {
                a.add("Throne of the Grim Captain", 1);
                [
                    "Three Tree Mascot",
                    "Hullbreacher",
                    "Kitesail Corsair",
                    "Vampire Interloper",
                    "Rampaging Ceratops",
                ]
            };
            for (i, card) in materials.into_iter().cycle().take(n).enumerate() {
                if i % 2 == 0 {
                    a.add(card, 1);
                } else {
                    a.graveyard.push(card.into());
                }
            }
        }
        "glyphbridge-sweep" => {
            a.hand.push(BRIDGE.into());
            a.add(OGRE, n);
            b.add("Savannah Lions", n);
        }
        "wanderglyph-attack" | "wanderglyph-control" => {
            a.hand.push("Crash Through".into());
            a.add(OGRE, n);
            a.add("Invasion of Gobakhan", 2);
            b.add("Jace, the Mind Sculptor", 1);
            b.add(
                if name == "wanderglyph-attack" {
                    BRIDGE
                } else {
                    OGRE
                },
                1,
            );
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    if r.state == "wanderglyph-attack" {
        let id = permanent(env, BRIDGE);
        env.fixture_game_mut()
            .transform_permanent(id, TransformCause::Instruction);
    }
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    if r.state == "mycotyrant-end" {
        g.state.turn.history[0].descended = r.size as u16;
    }
    let state = &mut *g.state;
    for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
        // Make Craft the first activation measured by step:activate.
        if p.controller.0 == 0 && matches!(r.state.as_str(), "throne-craft" | "sunbird-craft") {
            p.tapped = true;
        }
        match state.objects[p.object.slot()].name.as_str() {
            HULK => p.change_counters(CounterKind::PlusOnePlusOne, r.size as i32),
            OGRE if r.state == "okinec-attack" => p.change_counters(CounterKind::PlusOnePlusOne, 1),
            "Invasion of Gobakhan" => p.change_counters(CounterKind::Defense, 3),
            "Jace, the Mind Sculptor" => p.change_counters(CounterKind::Loyalty, 3),
            _ if matches!(
                r.state.as_str(),
                "glyphbridge-sweep" | "throne-craft" | "sunbird-craft"
            ) =>
            {
                p.change_counters(CounterKind::Charge, i as i32)
            }
            _ => continue,
        };
    }
    let mana = match r.state.as_str() {
        "sunbird-craft" => "5",
        "throne-craft" => "4",
        "glyphbridge-sweep" => "3WW",
        "wanderglyph-attack" | "wanderglyph-control" => "R",
        _ => return,
    };
    g.state.players[0].mana_pool.add(&Mana::parse(mana), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    let mut rows = Vec::new();
    let n = r.size;
    match r.state.as_str() {
        "sunbird-craft" | "throne-craft" => {
            let sun = r.state == "sunbird-craft";
            rows.push(("priority".into(), root.fork().unwrap()));
            e = follow(root, &[("activate", 0)]);
            // Identical graveyard cards can share an offer.
            let offers = actions(&mut e)
                .iter()
                .filter(|a| matches!(a, Action::SelectCard { .. }))
                .count();
            assert!(offers >= n / 2);
            for i in 0..if sun { n } else { 4 } {
                if e.action_space_kind() != Some(Kind::LookAndSelect) {
                    break;
                }
                if i < 2 || (sun && i == n / 2) {
                    let pick = if i < 2 {
                        format!("material-{}", i + 1)
                    } else {
                        "midpoint".into()
                    };
                    rows.push((pick, e.fork().unwrap()));
                }
                choose(&mut e, |a| matches!(a, Action::SelectCard { .. }));
            }
            let pass = before_resolution(e, false);
            let mut end = settle(pass.fork().unwrap());
            rows.push(("resolution".into(), pass));
            if sun {
                let id = permanent(&mut end, "Sunbird Effigy");
                let g = end.fixture_game_mut();
                assert_eq!(g.characteristics(id).power, n.min(5) as i32);
                g.state.permanents[id].as_mut().unwrap().entry_turn = 0;
                end.scenario_refresh().unwrap();
                cast(&mut end.fork().unwrap(), MINSC);
                rows.push(("linked".into(), end));
            } else {
                permanent(&mut end, "The Grim Captain");
            }
        }
        "glyphbridge-sweep" => {
            cast(&mut e, BRIDGE);
            let pass = before_resolution(e, false);
            let trigger = before_resolution(follow(&pass, &[("resolve", 0)]), false);
            let mut first = follow(&trigger, &[("resolve", 0)]);
            assert_eq!(first.action_space_kind(), Some(Kind::LookAndSelect));
            rows.push(("resolution-trigger".into(), trigger));
            rows.push(("first".into(), first.fork().unwrap()));
            choose(&mut first, |a| matches!(a, Action::SelectCard { .. }));
            assert_eq!(first.action_space_kind(), Some(Kind::LookAndSelect));
            rows.push(("second".into(), first));
        }
        "wanderglyph-attack" | "wanderglyph-control" => {
            cast(&mut e, "Crash Through");
            let mut attack = combat(&settle(e), false).unwrap();
            let count = actions(&mut attack)
                .iter()
                .filter(|a| {
                    matches!(
                        a,
                        Action::DeclareAttacker {
                            attack: Some(_),
                            ..
                        }
                    )
                })
                .count();
            assert_eq!(
                count,
                if r.state == "wanderglyph-attack" {
                    2
                } else {
                    4
                }
            );
            rows.push(("attack".into(), attack.fork().unwrap()));
            for _ in 1..n {
                choose(&mut attack, |a| {
                    matches!(
                        a,
                        Action::DeclareAttacker {
                            attack: Some(_),
                            ..
                        }
                    )
                });
            }
            rows.push(("last-attack".into(), attack));
        }
        _ => {
            if r.state != "mycotyrant-end" {
                let mut attack = combat(root, false).unwrap();
                let source = permanent(
                    &mut attack,
                    if r.state == "okinec-attack" {
                        KING
                    } else {
                        HULK
                    },
                );
                let attack = until(attack, "triggering attacker", |e| {
                    actions(e).iter().any(|a| matches!(a,Action::DeclareAttacker{permanent,attack:Some(_),..} if *permanent==source))
                });
                e = follow(&attack, &[("attack", 0)]);
                rows.push(("attack".into(), attack));
            }
            let stacked = until(e, "trigger", |e| {
                !e.fixture_game_mut().state.stack_objects.is_empty()
            });
            let pass = before_resolution(stacked, false);
            let mut end = follow(&pass, &[("resolve", 0)]);
            match r.state.as_str() {
                "thunderhulk-attack" => {
                    assert_eq!(battlefield_named(&mut end, 0, "Gnome Token"), n)
                }
                "mycotyrant-end" => {
                    let id = permanent(&mut end, TYRANT);
                    assert_eq!(
                        end.fixture_game_mut().characteristics(id).power,
                        n as i32 + 1
                    );
                }
                "okinec-attack" => assert_eq!(
                    end.fixture_game_mut()
                        .state
                        .permanents
                        .iter()
                        .flatten()
                        .filter(|p| p.counter_count(CounterKind::PlusOnePlusOne) == 2)
                        .count(),
                    n
                ),
                _ => unreachable!(),
            }
            rows.push(("resolution-trigger".into(), pass));
            rows.push(("after".into(), end));
        }
    }
    rows
}
