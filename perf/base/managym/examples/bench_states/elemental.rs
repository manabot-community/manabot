use super::{
    advance_to, before_resolution, combat, follow, msh::choose, settle, Action, ActionSpaceKind,
    CounterKind, Env, PlayerId, Recipe, Seat, State, ZoneType,
};
use managym::{
    flow::cast_permission::PlayGrant,
    state::{
        mana::Mana,
        permission::{PlayDuration, PlayFace, PlayKeyword, PlayTerms},
        player::ManaPayment,
    },
};

pub(super) const STATES: &[State] = &[
    State::new(
        "clover-division",
        "Stolen Goodies divided two ways among N creatures under 2–4 Lucky Clovers",
    ),
    State::new(
        "beluna-offers",
        "Beluna and Edgewall Innkeeper with N adventurers in hand and exile, then Seek Thrills",
    ),
    State::new("otter-division", "Grove's Bounty for X=N among N creatures"),
    State::new(
        "scale-overload",
        "Overload Scale Up beside Pollen-Shield Hare and N creatures with counters",
    ),
    State::sized(
        "taste-exile",
        "Expensive Taste and copies exile N opposing cards face down",
        &[2, 4, 6],
    ),
    State::sized(
        "granted-wish",
        "Granted among N sideboard cards including revealed Jegantha",
        &[4, 8, 15],
    ),
    State::new(
        "food-returns",
        "Cauldron Familiar and Feasting Troll King in the graveyard beside N Foods",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    let spell = match name {
        "clover-division" | "otter-division" => {
            a.add("Gray Ogre", n);
            if name == "clover-division" {
                a.add("Lucky Clover", (n / 4 + 1).min(4));
                "Picnic Ruiner"
            } else {
                a.add("Forest", n + 1);
                "Elusive Otter"
            }
        }
        "beluna-offers" => {
            a.add("Beluna Grandsquall", 1);
            a.add("Edgewall Innkeeper", 1);
            a.add("Faerie Guidemother", 1);
            a.graveyard.push("Beanstalk Giant".into());
            a.hand.extend(
                ["Questing Druid", "Bonecrusher Giant"]
                    .iter()
                    .cycle()
                    .take(n)
                    .map(|s| s.to_string()),
            );
            a.library_top.extend(
                ["Forest", "Questing Druid"]
                    .iter()
                    .cycle()
                    .take(7)
                    .map(|s| s.to_string()),
            );
            "Beluna Grandsquall"
        }
        "scale-overload" => {
            a.add("Pollen-Shield Hare", 1);
            a.cycle(&["Gray Ogre", "Three Tree Mascot"], n);
            "Scale Up"
        }
        "taste-exile" => {
            assert!(n >= 2 && n.is_multiple_of(2));
            a.add("Lucky Clover", n / 2 - 1);
            b.library_top.extend(
                ["Island", "Opt"]
                    .iter()
                    .cycle()
                    .take(2 * n)
                    .map(|s| s.to_string()),
            );
            "Decadent Dragon"
        }
        "granted-wish" => {
            assert!((3..=15).contains(&n), "Granted needs 3–15 sideboard cards");
            a.sideboard.push("Jegantha, the Wellspring".into());
            a.sideboard.extend(
                [
                    "Opt",
                    "Gray Ogre",
                    "Lightning Bolt",
                    "Counterspell",
                    "Island",
                    "Scale Up",
                    "Bear Cub",
                    "Forest",
                    "Dispatch",
                    "Plains",
                    "Fog Bank",
                    "Mountain",
                    "Swamp",
                    "Lightning Strike",
                ]
                .iter()
                .take(n - 1)
                .map(|s| s.to_string()),
            );
            "Fae of Wishes"
        }
        "food-returns" => {
            a.cycle(&["token.food"], n);
            a.graveyard
                .extend(["Cauldron Familiar".into(), "Feasting Troll King".into()]);
            return;
        }
        _ => unreachable!(),
    };
    a.hand.insert(0, spell.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    // Otherwise the interchangeable-target rule folds the whole board to one Ogre.
    if matches!(r.state.as_str(), "clover-division" | "otter-division") {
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
    }
    let pool = match r.state.as_str() {
        "clover-division" => "3G",
        "otter-division" => return,
        "beluna-offers" => {
            let p = PlayerId(0);
            for id in g.state.zones.zone_objects(ZoneType::Hand, p).to_vec() {
                if g.state[id].name == "Bonecrusher Giant" {
                    let object = g.move_object(id, ZoneType::Exile);
                    let mut grant = PlayGrant::new(
                        object,
                        p,
                        PlayDuration::WhileInZone,
                        PlayTerms {
                            face: PlayFace::FrontOnly,
                            ..Default::default()
                        },
                    );
                    grant.keyword = Some(PlayKeyword::Adventure);
                    g.state.cast_permissions.grant(grant);
                }
            }
            "2URG"
        }
        "scale-overload" => {
            for p in g.state.permanents.iter_mut().flatten().take(r.size + 1) {
                p.change_counters(CounterKind::PlusOnePlusOne, 1);
            }
            "4GG"
        }
        "taste-exile" => "2B",
        "granted-wish" => "3U",
        "food-returns" => return,
        _ => unreachable!(),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "clover-division" | "otter-division" => {
            let mut e = follow(root, &[("adventure", 0)]);
            let clover = r.state == "clover-division";
            if !clover {
                rows.push(("choose-x".into(), e.fork().unwrap()));
                choose(
                    &mut e,
                    |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == r.size),
                );
            }
            assert_eq!(e.action_count().unwrap(), r.size + 1);
            rows.push(("first-target".into(), e.fork().unwrap()));
            for _ in 0..if clover { 2 } else { r.size / 2 } {
                choose(&mut e, |a| matches!(a, Action::ChooseTarget { .. }));
            }
            rows.push(("finish-targets".into(), e.fork().unwrap()));
            choose(&mut e, |a| matches!(a, Action::Decline { .. }));
            assert_eq!(e.action_space_kind(), Some(ActionSpaceKind::Modal));
            rows.push(("divide".into(), e.fork().unwrap()));
            if clover {
                let copy = advance_to(e, ActionSpaceKind::ChooseTarget);
                assert!(copy.action_count().unwrap() >= r.size);
                rows.push(("retarget".into(), copy));
            }
        }
        "food-returns" => {
            for i in 0..2 {
                rows.push((format!("sacrifice-{i}"), follow(root, &[("activate", i)])));
            }
        }
        "scale-overload" => {
            let cast = follow(root, &[("cast", 1)]);
            let end = before_resolution(cast, false);
            let after = follow(&end, &[("resolve", 0)]);
            rows.push(("resolution".into(), end));
            rows.push(("combat".into(), combat(&after, false).unwrap()));
        }
        "beluna-offers" | "granted-wish" | "taste-exile" => {
            let end = before_resolution(follow(root, &[("adventure", 0)]), false);
            let next = follow(&end, &[("resolve", 0)]);
            rows.push(("resolution".into(), end));
            if r.state == "granted-wish" {
                let mut e = next;
                assert!(e.fixture_game_mut().state.players[0].companion.is_some());
                assert_eq!(e.action_space_kind(), Some(ActionSpaceKind::LookAndSelect));
                rows.push(("outside-game".into(), e));
            } else {
                let mut e = settle(next);
                if r.state == "taste-exile" {
                    assert_eq!(
                        e.fixture_game_mut()
                            .state
                            .zones
                            .zone_objects(ZoneType::Exile, PlayerId(1))
                            .len(),
                        r.size
                    );
                }
                rows.push(("settled".into(), e));
            }
        }
        _ => unreachable!(),
    }
    rows
}
