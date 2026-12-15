use super::{
    advance_to, before_resolution,
    fin_history::unblocked_damage,
    follow,
    msh::{choose, permanent},
    msh_connive::cast,
    until, Action, ActionSpaceKind, AttachmentTarget, Env, PlayerId, Recipe, Seat, State, StepKind,
    Target,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "dreadnought-power",
        "Phyrexian Dreadnought with N one-power sacrifices",
    ),
    State::new(
        "balance-disparity",
        "Balance with N versus one land, hand card and creature",
    ),
    State::new("blackmail-hand", "Blackmail reveals three of N cards"),
    State::new(
        "dismissal-equipment",
        "Kicked Galadriel's Dismissal on N equipped creatures",
    ),
    State::new(
        "mariner-targets",
        "Arc Trail targets a player and one of N creatures beside Unsettled Mariner",
    ),
    State::new(
        "death-fanout",
        "Day of Judgment kills N creatures opposite Vein Ripper and Sarulf",
    ),
    State::new(
        "mage-party",
        "Three lifelink attackers with N changelings and The Destined White Mage",
    ),
    State::new(
        "kolaghan-modes",
        "Kolaghan's Command with N artifacts, creatures and graveyard cards",
    ),
    State::new(
        "verdant-modes",
        "Verdant Command responding to a loyalty ability with N creatures and graveyard cards",
    ),
    State::sized(
        "living-wish",
        "Living Wish with N sideboard cards including declared Kaheera",
        &[4, 8, 15],
    ),
    State::sized(
        "cunning-wish",
        "Cunning Wish with N sideboard cards including declared Kaheera",
        &[4, 8, 15],
    ),
];

const CREATURES: &[&str] = &[
    "Gray Ogre",
    "Hill Giant",
    "Healer's Hawk",
    "Savannah Lions",
    "Bear Cub",
    "Llanowar Elves",
    "Helpful Hunter",
    "Fog Bank",
    "Hinterland Sanctifier",
    "Felidar Savior",
    "Jewel Thief",
    "Mantis Rider",
    "Eternal Witness",
    "Mystic Snake",
    "Siege Rhino",
    "Rotting Regisaur",
];
const INSTANTS: &[&str] = &[
    "Opt",
    "Lightning Bolt",
    "Counterspell",
    "Lightning Strike",
    "Dispatch",
    "Cunning Wish",
    "Anoint with Affliction",
    "Bring the Ending",
    "Cosmic Rebirth",
    "Depths of Desire",
    "Gold Rush",
    "Hornswoggle",
    "Selesnya Charm",
    "Verdant Command",
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    let spell = match name {
        "dreadnought-power" => {
            a.add("Healer's Hawk", n);
            "Phyrexian Dreadnought"
        }
        "balance-disparity" => {
            a.add("Plains", n);
            a.add("Gray Ogre", n);
            a.hand = CREATURES
                .iter()
                .cycle()
                .take(n)
                .map(|s| s.to_string())
                .collect();
            b.add("Gray Ogre", 1);
            "Balance"
        }
        "blackmail-hand" => {
            b.hand = CREATURES
                .iter()
                .copied()
                .cycle()
                .take(n - 1)
                .map(String::from)
                .collect();
            "Blackmail"
        }
        "dismissal-equipment" => {
            b.add("Gray Ogre", n);
            b.add("Kyoshi Battle Fan", n);
            "Galadriel's Dismissal"
        }
        "mariner-targets" => {
            b.add("Unsettled Mariner", 1);
            b.add("Gray Ogre", n);
            "Arc Trail"
        }
        "death-fanout" => {
            a.add("Vein Ripper", 1);
            a.add("Sarulf, Realm Eater", 1);
            b.add("Gray Ogre", n);
            "Day of Judgment"
        }
        "mage-party" => {
            b.add("Mountain", 1);
            b.hand.push("Lightning Bolt".into());
            a.add("The Destined White Mage", 1);
            a.add("Healer's Hawk", 2);
            a.add("Unsettled Mariner", n);
            return;
        }
        "kolaghan-modes" | "verdant-modes" => {
            a.cycle(&["Gray Ogre", "Hill Giant"], n);
            a.graveyard = CREATURES
                .iter()
                .cycle()
                .take(n)
                .map(|s| s.to_string())
                .collect();
            if name == "verdant-modes" {
                a.add("Chandra, Flameshaper", 1);
                "Verdant Command"
            } else {
                b.add("Kyoshi Battle Fan", n);
                "Kolaghan's Command"
            }
        }
        "living-wish" | "cunning-wish" => {
            let living = name == "living-wish";
            a.sideboard.push("Kaheera, the Orphanguard".into());
            let hits = if living { CREATURES } else { INSTANTS };
            a.sideboard
                .extend(hits.iter().cycle().take(n - 1).map(|s| s.to_string()));
            if living {
                "Living Wish"
            } else {
                "Cunning Wish"
            }
        }
        _ => unreachable!(),
    };
    // Keep the final priority pass visible with trivial skipping enabled.
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    a.hand.insert(0, spell.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    // Distinct counters prevent equivalent copies collapsing to a single offer.
    if matches!(
        r.state.as_str(),
        "balance-disparity" | "dreadnought-power" | "mariner-targets"
    ) {
        for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
            p.change_counters(super::CounterKind::Fire, i as i32);
        }
    }
    let pool = match r.state.as_str() {
        "dreadnought-power" => "1",
        "balance-disparity" => "1W",
        "blackmail-hand" => "B",
        "dismissal-equipment" => {
            let board = g.state.zones.battlefield_objects(PlayerId(1)).to_vec();
            for (&host, &fan) in board.iter().zip(&board[r.size..2 * r.size]) {
                let id = g.state.permanent_of(fan).unwrap();
                g.state.permanents[id].as_mut().unwrap().attached_to =
                    Some(AttachmentTarget::Permanent(host));
            }
            "2WW"
        }
        "mariner-targets" => "1R",
        "death-fanout" => "2WW",
        "mage-party" => {
            g.state.players[1].life = 200;
            return;
        }
        "kolaghan-modes" => "1BR",
        "verdant-modes" | "living-wish" => "1G",
        "cunning-wish" => "2U",
        _ => unreachable!(),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
}

fn target(e: &mut Env, t: Target) {
    choose(
        e,
        |a| matches!(a, Action::ChooseTarget { target, .. } if *target == t),
    );
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let name = r.state.as_str();
    let mut e = root.fork().unwrap();
    if name == "mage-party" {
        let damage = unblocked_damage(root);
        let order = follow(&damage, &[("damage", 0)]);
        let trigger = before_resolution(order.fork().unwrap(), false);
        return vec![
            ("damage".into(), damage),
            ("order".into(), order),
            ("resolution-trigger".into(), trigger),
        ];
    }
    if name == "verdant-modes" {
        choose(&mut e, |a| {
            matches!(
                a,
                Action::ActivateAbility {
                    ability_index: 1,
                    ..
                }
            )
        });
        let id = permanent(&mut e, "Gray Ogre");
        target(&mut e, Target::Permanent(id));
    }
    let mut rows = vec![("priority".into(), e.fork().unwrap())];
    cast(&mut e, &r.seats[0].hand[0]);
    match name {
        "kolaghan-modes" | "verdant-modes" => {
            let second = follow(&e, &[("choice", 0)]);
            rows.extend([("first-mode".into(), e), ("second-mode".into(), second)]);
            return rows;
        }
        "dismissal-equipment" => choose(&mut e, |a| matches!(a, Action::PayCost { .. })),
        "mariner-targets" => {
            let id = permanent(&mut e, "Gray Ogre");
            target(&mut e, Target::Permanent(id));
            rows.push(("second-target".into(), e.fork().unwrap()));
            target(&mut e, Target::Player(PlayerId(1)));
            assert_eq!(e.action_space_kind(), Some(ActionSpaceKind::OrderTriggers));
            rows.push(("order".into(), e));
            return rows;
        }
        _ => {}
    }
    if matches!(name, "dismissal-equipment" | "blackmail-hand") {
        target(&mut e, Target::Player(PlayerId(1)))
    }
    let resolution = before_resolution(e, false);
    let mut next = follow(&resolution, &[("resolve", 0)]);
    rows.push(("resolution".into(), resolution));
    match name {
        "dismissal-equipment" => {
            next = until(next, "end step", |e| {
                let g = e.fixture_game_mut();
                g.state.turn.current_step_kind() == StepKind::End
                    && g.state.priority.consecutive_passes == 1
            });
            rows.push(("before-expiry".into(), next));
        }
        "death-fanout" => {
            assert_eq!(
                next.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            rows.push(("order".into(), next));
        }
        "dreadnought-power" => {
            let mut picks = advance_to(next, ActionSpaceKind::LookAndSelect);
            rows.push(("first-pick".into(), picks.fork().unwrap()));
            let hawks = picks
                .fixture_game_mut()
                .state
                .zones
                .battlefield_objects(PlayerId(0))[..r.size / 2]
                .to_vec();
            for hawk in hawks {
                choose(
                    &mut picks,
                    |a| matches!(a, Action::SelectCard { object, .. } if *object == hawk),
                );
            }
            rows.push(("half-paid".into(), picks));
        }
        "balance-disparity" | "blackmail-hand" => {
            let labels: &[&str] = if name == "balance-disparity" {
                &["lands", "hand", "creatures"]
            } else {
                &["first-reveal", "second-reveal", "third-reveal", "discard"]
            };
            for label in labels {
                rows.push((label.to_string(), next.fork().unwrap()));
                choose(&mut next, |a| matches!(a, Action::SelectCard { .. }));
            }
        }
        _ => {
            assert!(next.fixture_game_mut().state.players[0].companion.is_some());
            rows.push(("outside-game".into(), next));
        }
    }
    rows
}

#[test]
fn selection_checkpoints_track_the_growing_choices() {
    for state in STATES {
        for &size in state.sizes {
            let r = super::recipe(state.name, size);
            for (label, mut env) in checkpoints(&super::build(&r), &r) {
                let count = env.action_count().unwrap();
                match (state.name, label.as_str()) {
                    ("blackmail-hand", "first-reveal")
                    | ("balance-disparity", "lands" | "hand" | "creatures") => {
                        assert_eq!(count, size)
                    }
                    ("blackmail-hand", "discard") => assert_eq!(count, 3),
                    ("mariner-targets", "order") => assert_eq!(count, 2),
                    ("living-wish", "outside-game") => assert_eq!(count, size + 1),
                    ("cunning-wish", "outside-game") => assert_eq!(count, size),
                    ("mage-party", "order") => assert_eq!(count, 3),
                    ("death-fanout", "order") => assert_eq!(count, 2 * size + 2),
                    ("dismissal-equipment", "before-expiry") => {
                        let phased = |e: &mut Env| {
                            e.fixture_game_mut()
                                .state
                                .permanents
                                .iter()
                                .flatten()
                                .filter(|p| p.phased_out)
                                .count()
                        };
                        assert_eq!(phased(&mut env), 2 * size);
                        let mut untap = follow(&env, &[("resolve", 0)]);
                        assert_eq!(phased(&mut untap), 0);
                    }
                    ("dreadnought-power", "half-paid") => assert_eq!(count, 1 + size / 2),
                    (_, "first-mode") => assert_eq!(count, 3),
                    _ => assert!(count > 1, "{} {size} {label}", state.name),
                }
            }
        }
    }
}
