use super::{
    actions, advance_to, before_resolution, follow,
    msh::{choose, permanent},
    msh_connive::cast,
    settle, Action, ActionSpaceKind, CounterKind, Env, PlayerId, Recipe, Seat, State, Target,
    ZoneType,
};
use managym::state::{mana::Mana, player::ManaPayment};

const OGRE: &str = "Gray Ogre";
const ROAR: &str = "Relic's Roar";
const SAILOR: &str = "Spectral Sailor";

pub(super) const STATES: &[State] = &[
    State::new(
        "lci-whirlpool",
        "Quicksand Whirlpool prices N creatures, alternating tapped and untapped",
    ),
    State::new(
        "lci-air",
        "Out of Air prices N spells alternating Spectral Sailor and Opt",
    ),
    State::new(
        "lci-bite",
        "Huatli's Final Strike chooses one creature on each of two N-wide boards",
    ),
    State::new(
        "lci-slumber",
        "Disturbed Slumber and N Relic's Roars on a Forest attacking into N blockers",
    ),
    State::new(
        "lci-chance",
        "Another Chance mills lands and chooses up to two of N creatures",
    ),
    State::new(
        "lci-justice",
        "Zoyowa's Justice shuffles an Ogre token into a land-only library with N extra lands",
    ),
    State::new(
        "lci-hurl",
        "Hurl into History counters Craw Wurm and discovers past N lands",
    ),
    State::new("lci-reunion", "Family Reunion pumps N attacking creatures"),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    // Keep priority visible for the final pass on either side.
    for seat in [&mut *a, &mut *b] {
        seat.hand.push("Consider".into());
    }
    let spell = match name {
        "lci-whirlpool" => {
            b.add(OGRE, n);
            "Quicksand Whirlpool"
        }
        "lci-air" => {
            a.hand.extend(
                [SAILOR, "Opt"]
                    .into_iter()
                    .cycle()
                    .take(n)
                    .map(String::from),
            );
            "Out of Air"
        }
        "lci-bite" => {
            a.add(OGRE, n);
            b.add(OGRE, n);
            "Huatli's Final Strike"
        }
        "lci-slumber" => {
            a.add("Forest", 1);
            a.hand.extend(vec![ROAR.into(); n]);
            b.add(OGRE, n);
            "Disturbed Slumber"
        }
        "lci-chance" => {
            a.graveyard = super::hob::vanilla_creatures(n);
            "Another Chance"
        }
        "lci-justice" => {
            a.add(OGRE, 1);
            a.hand.push("Rite of Replication".into());
            a.library_top = vec!["Forest".into(); n];
            "Zoyowa's Justice"
        }
        "lci-hurl" => {
            a.hand.push("Craw Wurm".into());
            a.library_top.push(OGRE.into());
            a.library_top.extend(vec!["Forest".into(); n]);
            "Hurl into History"
        }
        "lci-reunion" => {
            a.add(OGRE, n);
            "Family Reunion"
        }
        _ => unreachable!(),
    };
    a.hand.insert(0, spell.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    for i in 0..2 {
        g.mana_payment[i] = ManaPayment::Auto;
        g.state.players[i].mana_pool.add(
            &Mana::parse(&format!("12WWBBRRGG{}", "U".repeat(r.size.max(16) + 4))),
            None,
        );
    }
    // Distinguish otherwise interchangeable targets and blockers.
    for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
        if r.state == "lci-whirlpool" {
            p.tapped = i % 2 == 0;
        }
        p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
    }
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    let mut points = Vec::new();
    let n = r.size;
    match r.state.as_str() {
        "lci-air" => {
            for name in [SAILOR, "Opt"].into_iter().cycle().take(n) {
                cast(&mut e, name);
            }
            assert_eq!(e.fixture_game_mut().state.stack_objects.len(), n);
        }
        "lci-justice" => {
            cast(&mut e, "Rite of Replication");
            choose(&mut e, |a| matches!(a, Action::Decline { .. }));
            e = settle(e);
        }
        "lci-hurl" => cast(&mut e, "Craw Wurm"),
        _ => {}
    }
    points.push(("priority".into(), e.fork().unwrap()));
    let original = (r.state == "lci-justice").then(|| permanent(&mut e, OGRE));
    cast(&mut e, &r.seats[0].hand[0]);
    if let Some(original) = original {
        choose(
            &mut e,
            |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id != original),
        );
    }
    match r.state.as_str() {
        "lci-air" | "lci-whirlpool" | "lci-bite" => {
            assert_eq!(e.action_space_kind(), Some(ActionSpaceKind::ChooseTarget));
            assert_eq!(actions(&mut e).len(), n);
            if r.state == "lci-bite" {
                let mut second = follow(&e, &[("choice", 0)]);
                assert_eq!(actions(&mut second).len(), n);
                points.push(("second".into(), second));
            }
            points.push(("targets".into(), e));
        }
        "lci-slumber" => {
            e = settle(e);
            let forest = permanent(&mut e, "Forest");
            for _ in 0..n {
                cast(&mut e, ROAR);
                if e.action_space_kind() == Some(ActionSpaceKind::ChooseTarget) {
                    choose(
                        &mut e,
                        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == forest),
                    );
                }
                e = settle(e);
            }
            let attack = advance_to(e, ActionSpaceKind::DeclareAttacker);
            let block = advance_to(
                follow(&attack, &[("attack", 0)]),
                ActionSpaceKind::DeclareBlocker,
            );
            points.push(("attack".into(), attack));
            points.push(("block".into(), block));
        }
        _ => {
            let pass = if r.state == "lci-hurl" {
                let mut pass = advance_to(e, ActionSpaceKind::Priority);
                assert_eq!(pass.fixture_game_mut().state.stack_objects.len(), 2);
                choose(&mut pass, |a| matches!(a, Action::PassPriority { .. }));
                pass
            } else {
                before_resolution(e, false)
            };
            let mut after = follow(&pass, &[("resolve", 0)]);
            points.push(("resolution".into(), pass));
            match r.state.as_str() {
                "lci-chance" => {
                    points.push(("mill".into(), after.fork().unwrap()));
                    choose(&mut after, |a| {
                        matches!(a, Action::ChooseMode { mode: 0, .. })
                    });
                    assert_eq!(
                        after.action_space_kind(),
                        Some(ActionSpaceKind::LookAndSelect)
                    );
                    assert_eq!(actions(&mut after).len(), n + 1);
                    points.push(("pick".into(), after));
                }
                "lci-reunion" => points.push((
                    "attack".into(),
                    advance_to(after, ActionSpaceKind::DeclareAttacker),
                )),
                "lci-hurl" => {
                    let zones = &after.fixture_game_mut().state.zones;
                    assert_eq!(zones.size(ZoneType::Exile, PlayerId(0)), n + 1);
                    points.push(("discover".into(), after));
                }
                "lci-justice" => {
                    let state = &after.fixture_game_mut().state;
                    assert_eq!(state.permanents.iter().flatten().count(), 1);
                    assert!(state
                        .zones
                        .zone_objects(ZoneType::Library, PlayerId(0))
                        .iter()
                        .all(|&id| state[id].name == "Plains" || state[id].name == "Forest"));
                    points.push(("settled".into(), after));
                }
                _ => unreachable!(),
            }
        }
    }
    points
}
