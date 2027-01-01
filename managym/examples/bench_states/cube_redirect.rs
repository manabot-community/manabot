use super::{
    advance_to, combat, follow,
    hob::vanilla_creatures,
    msh::{choose, permanent},
    settle, Action, ActionSpaceKind, CounterKind, Env, Recipe, Seat, State, Target,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "nomads-shields",
        "Blasphemous Act hits Nomads en-Kor with N shields pointing at one creature",
    ),
    State::new(
        "nomads-destinations",
        "Blasphemous Act hits Nomads en-Kor with shields pointing at N distinct creatures",
    ),
    State::new(
        "alpha-library",
        "Resolve the Nth Oracle of the Alpha and sample the enlarged library",
    ),
    State::new(
        "beastcaller-division",
        "Quirion Beastcaller dies with N counters among N distinct creatures",
    ),
    State::new(
        "flytrap-division",
        "Omnivorous Flytrap enters at six card types among N distinct creatures",
    ),
    State::new(
        "pyrosurfer-attack",
        "Reckless Pyrosurfer attacks alongside N creatures after N landfalls",
    ),
    State::new(
        "matterweaver-copy",
        "Oltec Matterweaver copies a Treasure on the Nth creature cast",
    ),
    State::new(
        "magecraft-chain",
        "Tendrils of Agony with storm count N beside Leonin Lightscribe, Quandrix Apprentice and N Gray Ogres",
    ),
    State::new(
        "engineer-type",
        "Plague Engineer enters facing N Gangly Stomplings with changeling",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    // Keep resolution observable even when all mana has been spent.
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    if !name.starts_with("nomads-") {
        a.add("Carrion Feeder", 1);
    }
    match name {
        "nomads-shields" | "nomads-destinations" => {
            a.add("Nomads en-Kor", 1);
            a.battlefield
                .extend(vanilla_creatures(if name == "nomads-shields" {
                    1
                } else {
                    n
                }));
            a.hand.push("Blasphemous Act".into());
        }
        "alpha-library" => a.hand = vec!["Oracle of the Alpha".into(); n],
        "beastcaller-division" => {
            a.add("Quirion Beastcaller", 1);
            a.battlefield.extend(vanilla_creatures(n));
            a.hand.push("Infernal Grasp".into());
        }
        "flytrap-division" => {
            a.battlefield.extend(vanilla_creatures(n));
            a.graveyard = [
                "Forest",
                "Gray Ogre",
                "Sol Ring",
                "Lightning Bolt",
                "Divination",
                "Pacifism",
            ]
            .map(String::from)
            .to_vec();
            a.hand.push("Omnivorous Flytrap".into());
        }
        "pyrosurfer-attack" => {
            a.add("Reckless Pyrosurfer", 1);
            a.add("Gray Ogre", n - 1);
            a.hand = vec!["Plains".into(); n];
        }
        "matterweaver-copy" => {
            a.add("Oltec Matterweaver", 1);
            a.tokens.push("token.treasure".into());
            a.hand = vec!["Gray Ogre".into(); n];
        }
        "magecraft-chain" => {
            a.add("Leonin Lightscribe", 1);
            a.add("Quandrix Apprentice", 1);
            a.add("Gray Ogre", n);
            a.hand.push("Tendrils of Agony".into());
        }
        "engineer-type" => {
            a.hand.push("Plague Engineer".into());
            b.add("Gangly Stompling", n);
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, e: &mut Env) {
    let pool = match r.state.as_str() {
        "alpha-library" => "U".repeat(3 * r.size),
        "beastcaller-division" => {
            let id = permanent(e, "Quirion Beastcaller");
            e.fixture_game_mut().state.permanents[id]
                .as_mut()
                .unwrap()
                .change_counters(CounterKind::PlusOnePlusOne, r.size as i32);
            "BB".into()
        }
        "matterweaver-copy" => "RRR".repeat(r.size),
        "engineer-type" => "BBB".into(),
        "magecraft-chain" => {
            let g = e.fixture_game_mut();
            std::sync::Arc::make_mut(&mut g.state.turn.casts).unidentified[0] = r.size as u32;
            g.state.players[1].life = 20 + 2 * r.size as i32;
            "2BB".into()
        }
        "flytrap-division" => "GGG".into(),
        "pyrosurfer-attack" => return,
        _ => "RRRRRRRRR".into(),
    };
    let g = e.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    g.state.players[0].mana_pool.add(&Mana::parse(&pool), None);
}

fn target(e: &mut Env, name: &str) {
    let id = permanent(e, name);
    choose(
        e,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == id),
    );
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    let mut rows = vec![];
    match r.state.as_str() {
        "nomads-shields" | "nomads-destinations" => {
            for i in 0..r.size {
                e = follow(&e, &[("activate", 0)]);
                target(
                    &mut e,
                    &r.seats[0].battlefield[if r.state == "nomads-shields" {
                        1
                    } else {
                        i + 1
                    }],
                );
                e = settle(e);
            }
            e = follow(&e, &[("cast", 0), ("resolve", 0)]);
            rows.push(("damage".into(), e.fork().unwrap()));
            if r.state == "nomads-destinations" {
                rows.push(("resolve-batch".into(), e.fork().unwrap()));
            }
            e = follow(&e, &[("resolve", 0)]);
        }
        "alpha-library" => {
            for _ in 1..r.size {
                e = settle(follow(&e, &[("cast", 0)]));
            }
            e = follow(
                &e,
                &[("cast", 0), ("resolve", 0), ("resolve", 0), ("resolve", 0)],
            );
            rows.push(("resolution".into(), e.fork().unwrap()));
            e = settle(e);
        }
        "beastcaller-division" | "flytrap-division" => {
            e = follow(&e, &[("cast", 0)]);
            if r.state == "beastcaller-division" {
                target(&mut e, "Quirion Beastcaller");
            }
            e = advance_to(e, ActionSpaceKind::ChooseTarget);
            rows.push(("targets".into(), e.fork().unwrap()));
            for _ in 0..2 {
                choose(&mut e, |a| matches!(a, Action::ChooseTarget { .. }));
            }
            if e.action_space_kind() == Some(ActionSpaceKind::ChooseTarget) {
                choose(&mut e, |a| matches!(a, Action::Decline { .. }));
            }
        }
        "pyrosurfer-attack" => {
            for _ in 0..r.size {
                e.fixture_game_mut().state.turn.lands_played = 0;
                e.scenario_refresh().unwrap();
                e = settle(follow(&e, &[("land", 0)]));
            }
            e = combat(&e, false).unwrap();
            for _ in 0..r.size {
                e = follow(&e, &[("attack", 0)]);
            }
            rows.push(("last-attacker".into(), e.fork().unwrap()));
            e = follow(&e, &[("attack", 0)]);
        }
        "matterweaver-copy" => {
            for i in 0..r.size {
                e = advance_to(follow(&e, &[("cast", 0)]), ActionSpaceKind::Modal);
                choose(&mut e, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
                if i + 1 < r.size {
                    e = settle(e);
                }
            }
        }
        "magecraft-chain" => {
            e = follow(&e, &[("cast", 0)]);
            choose(&mut e, |a| {
                matches!(
                    a,
                    Action::ChooseTarget {
                        target: Target::Player(super::PlayerId(1)),
                        ..
                    }
                )
            });
        }
        "engineer-type" => {
            e = follow(&e, &[("cast", 0), ("resolve", 0), ("resolve", 0)]);
            rows.push(("choose-type".into(), e.fork().unwrap()));
            // Every type matches the opposing changelings.
            e = settle(e);
            let id = permanent(&mut e, "Gangly Stompling");
            assert_eq!(e.fixture_game_mut().characteristics(id).pt(), (3, 1));
        }
        _ => unreachable!(),
    }
    if matches!(r.state.as_str(), "magecraft-chain" | "pyrosurfer-attack") {
        rows.push(("order".into(), e.fork().unwrap()));
        e = advance_to(e, ActionSpaceKind::Priority);
    }
    if r.state == "matterweaver-copy"
        && e.action_space_kind() == Some(ActionSpaceKind::ChooseTarget)
    {
        rows.push(("copy-target".into(), e.fork().unwrap()));
        choose(&mut e, |a| matches!(a, Action::ChooseTarget { .. }));
    }
    let label = match r.state.as_str() {
        "magecraft-chain" | "pyrosurfer-attack" | "matterweaver-copy" | "flytrap-division" => {
            assert_eq!(e.action_space_kind(), Some(ActionSpaceKind::Priority));
            rows.push(("resolution".into(), follow(&e, &[("resolve", 0)])));
            "resolve-batch"
        }
        _ => "result",
    };
    rows.push((label.into(), e));
    rows
}
