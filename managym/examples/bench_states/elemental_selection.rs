use super::{
    actions, advance_to, follow, msh::choose, until, Action, ActionSpaceKind as Kind, CounterKind,
    Env, ManaFloats, PlayerId, Recipe, Seat, State, ZoneType,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "rockets-split",
        "Wizard's Rockets filters N Mountains for Thrasios, then announces X=N and splits colors",
    ),
    State::sized(
        "shared-taps",
        "Convoke, Water Whip and Warden of the Inner Sky share N creatures and artifacts with Gilded Goose and filters. Use --layers actions,step for larger boards due to rollout growth",
        &[4, 5, 6],
    ),
    State::new(
        "gearhulk-keeps",
        "Cataclysmic Gearhulk among N permanents per player",
    ),
    State::new(
        "sage-proliferate",
        "Evolution Sage with N different counter totals",
    ),
    State::new(
        "ao-seven",
        "Ao, the Dawn Sky selects from seven cheap permanents beside N creatures",
    ),
    State::new(
        "rankle-modes",
        "Rankle, Master of Pranks hits a player with N Rats",
    ),
    State::new(
        "priest-fodder",
        "Priest of Forgotten Gods can sacrifice two of N Rats",
    ),
    State::new(
        "lorehold-modes",
        "Lorehold Command with N creatures",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "rockets-split" => {
            a.add("Wizard's Rockets", 1);
            a.add("Mountain", n);
            a.hand.push("Thrasios, Triton Hero".into());
        }
        "shared-taps" => {
            for card in [
                "Warden of the Inner Sky",
                "Retrofitter Foundry",
                "Gilded Goose",
                "Chromatic Star",
                "Wizard's Rockets",
                "Mountain",
            ] {
                a.add(card, 1);
            }
            a.add("Island", 2);
            a.cycle(
                &[
                    "Mantis Rider",
                    "token.food",
                    "Three Tree Mascot",
                    "Baleful Strix",
                ],
                n,
            );
            a.hand.extend(
                [
                    "Conclave Tribunal",
                    "Pile On",
                    "Stoke the Flames",
                    "Water Whip",
                ]
                .map(String::from),
            );
        }
        "gearhulk-keeps" => {
            for seat in [&mut *a, b] {
                seat.add("Karn, Scion of Urza", 1);
                seat.cycle(
                    &[
                        "Three Tree Mascot",
                        "Gray Ogre",
                        "Trail of Crumbs",
                        "Chromatic Star",
                    ],
                    n,
                );
            }
            a.entered.push("Cataclysmic Gearhulk".into());
        }
        "sage-proliferate" => {
            a.add("Gray Ogre", n);
            a.add("Evolution Sage", 1);
            a.hand.push("Forest".into());
        }
        "ao-seven" => {
            a.add("Ao, the Dawn Sky", 1);
            a.add("Gray Ogre", n);
            a.library_top.extend(
                [
                    "Mishra's Bauble",
                    "Chromatic Star",
                    "Spyglass Siren",
                    "Mox Opal",
                    "Gilded Goose",
                    "Witch's Oven",
                    "Wizard's Rockets",
                ]
                .map(String::from),
            );
        }
        "rankle-modes" => {
            a.add("Rankle, Master of Pranks", 1);
            b.cycle(&["token.rat"], n);
        }
        "priest-fodder" => {
            a.add("Priest of Forgotten Gods", 1);
            a.cycle(&["token.rat"], n);
        }
        "lorehold-modes" => {
            a.add("Gray Ogre", n);
            a.hand.push("Lorehold Command".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    match r.state.as_str() {
        "rockets-split" => {
            g.mana_floats[0] = ManaFloats::All;
            g.mana_payment[0] = ManaPayment::Manual;
        }
        "ao-seven" => {
            let ao = g.state.zones.battlefield_objects(PlayerId(0))[0];
            g.move_object(ao, ZoneType::Graveyard);
        }
        "lorehold-modes" => g.state.players[0].mana_pool.add(&Mana::parse("3RW"), None),
        // Distinguish otherwise interchangeable creatures at selection time.
        "sage-proliferate" | "priest-fodder" => {
            for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
                p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
            }
        }
        _ => {}
    }
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    let (label, env) = match r.state.as_str() {
        "rockets-split" => {
            let mut e = follow(root, &[("activate", 0)]);
            assert_eq!(e.action_count().unwrap(), r.size + 1);
            rows.push(("announce".into(), e.fork().unwrap()));
            choose(
                &mut e,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == r.size),
            );
            choose(&mut e, |a| matches!(a, Action::PayCost { .. }));
            assert_eq!(e.action_count().unwrap(), 5);
            rows.push(("colors".into(), e.fork().unwrap()));
            for _ in 1..r.size {
                choose(&mut e, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
            }
            ("last-color", e)
        }
        "shared-taps" => {
            let mut e = root.fork().unwrap();
            assert_eq!(
                actions(&mut e)
                    .iter()
                    .filter(|a| matches!(a, Action::CastSpell { .. }))
                    .count(),
                4
            );
            let mut payment = follow(root, &[("cast", 0)]);
            // Both step:activate and vector must exercise Goose during convoke.
            assert!(matches!(actions(&mut payment).first(),
                Some(Action::ActivateAbility { permanent, ability_index: 1, .. })
                    if payment.fixture_game_mut().characteristics(*permanent).name == "Gilded Goose"
            ));
            ("payment", payment)
        }
        "gearhulk-keeps" => (
            "keep",
            until(root.fork().unwrap(), "keep", |e| {
                actions(e)
                    .iter()
                    .any(|a| matches!(a, Action::SelectCard { .. }))
            }),
        ),
        "sage-proliferate" => (
            "proliferate",
            advance_to(follow(root, &[("land", 0)]), Kind::ChooseTarget),
        ),
        "ao-seven" => {
            let mut e = advance_to(root.fork().unwrap(), Kind::Modal);
            choose(&mut e, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
            ("select", advance_to(e, Kind::LookAndSelect))
        }
        "rankle-modes" => {
            let attack = advance_to(root.fork().unwrap(), Kind::DeclareAttacker);
            (
                "modes",
                advance_to(follow(&attack, &[("attack", 0)]), Kind::Modal),
            )
        }
        "priest-fodder" => ("activate", follow(root, &[("activate", 0)])),
        "lorehold-modes" => (
            "modes",
            advance_to(follow(root, &[("cast", 0)]), Kind::Modal),
        ),
        _ => unreachable!(),
    };
    assert!(env.action_count().unwrap() > 1);
    rows.push((label.into(), env));
    rows
}

#[test]
fn selection_checkpoints_reach_wide_boards() {
    for state in STATES {
        for size in [4, 8, 16] {
            let recipe = super::recipe(state.name, size);
            let root = super::build(&recipe);
            checkpoints(&root, &recipe);
        }
    }
}
