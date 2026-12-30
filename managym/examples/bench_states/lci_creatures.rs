use super::{
    actions, before_resolution, combat, follow,
    hob::battlefield_named,
    msh::{choose, permanent},
    msh_connive::cast,
    settle, Action, ActionSpaceKind as Kind, CounterKind, Env, PlayerId, Recipe, Seat, State,
    ZoneType,
};
use managym::{
    flow::zones::TransformCause,
    state::{mana::Mana, permanent::ValueChoice, player::ManaPayment},
};

const SAKASHIMA: &str = "Sakashima of a Thousand Faces";
const TAQ: &str = "Ojer Taq, Deepest Foundation";
const KASLEM: &str = "Ojer Kaslem, Deepest Growth";
const EPOCH: &str = "Ojer Pakpatiq, Deepest Epoch";
const SAHEELI: &str = "Saheeli, the Sun's Brilliance";
const PIRATE: &str = "Plundering Pirate";
const HATCHER: &str = "Palani's Hatcher";
const GNOME: &str = "Market Gnome";
const LEYLINE: &str = "Leyline of Transformation";
const SCOUT: &str = "River Herald Scout";
const OGRE: &str = "Gray Ogre";

pub(super) const STATES: &[State] = &[
    State::sized("taq-eggs", "Palani's Hatcher creates 2 × 3^N Eggs under N Ojer Taq (1..3)", &[1, 2, 3]),
    State::sized("taq-mixed", "Pirate creates Treasure under Chatterfang, Anointed Procession and N Ojer Taq (1..3)", &[1, 2, 3]),
    State::new("taq-treasure", "Plundering Pirate creates one Treasure under N Ojer Taq"),
    State::new("divers-land", "River Herald Scout explores a land beside N Cave-Divers and N Nicanzils"),
    State::new("divers-spell", "Order triggers after River Herald Scout explores a spell beside N Cave-Divers and N Nicanzils"),
    State::new("divers-empty", "River Herald Scout explores an empty library beside N Cave-Divers and N Nicanzils"),
    State::new("divers-control", "Gray Ogre enters without exploring beside N Cave-Divers and N Nicanzils"),
    State::sized("kaslem-reveal", "Ojer Kaslem deals N combat damage and selects among creatures, lands, Dryad Arbor and spells (N >= 6)", &[6, 12, 20]),
    State::new("raptor-craft", "Saheeli's Lattice crafts with N Dinosaurs across two zones including Souls of the Lost (N >= 2)"),
    State::new("saheeli-copies", "Saheeli targets among N permanents, copies Zealous Conscripts N times and sacrifices the copies at end step (N >= 2)"),
    State::new("gnome-wipe", "Day of Judgment destroys N Market Gnomes and N Gray Ogres"),
    State::new("gnome-craft", "Oteclan Landmark exiles one of N Market Gnomes"),
    State::new("gnome-ironworks", "Ironworks sacrifices one of N Market Gnomes under Rest in Peace during craft"),
    State::new("ironworks-control", "Same craft payment with N Campus Guides in place of Market Gnomes"),
    State::new("epoch-islands", "Time Warp with N + 1 Islands and a Swamp"),
    State::new("epoch-time", "Time Warp with N Temples of Cyclical Time at three counters plus an Island and a Swamp"),
    State::new("epoch-empty", "Time Warp with N Temples of Cyclical Time at zero counters plus an Island and a Swamp"),
];

fn material(name: &str) -> &'static str {
    if name == "ironworks-control" {
        "Campus Guide"
    } else {
        GNOME
    }
}

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    // Keep the final pass before resolution visible.
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "taq-eggs" | "taq-mixed" | "taq-treasure" => {
            assert!(name == "taq-treasure" || n <= 3);
            a.add(SAKASHIMA, 1);
            a.add(TAQ, n);
            if name == "taq-mixed" {
                a.add("Chatterfang, Squirrel General", 1);
                a.add("Anointed Procession", 1);
            }
            a.hand
                .push(if name == "taq-eggs" { HATCHER } else { PIRATE }.into());
        }
        "divers-land" | "divers-spell" | "divers-empty" | "divers-control" => {
            a.add(SAKASHIMA, 1);
            a.add("Merfolk Cave-Diver", n);
            a.add("Nicanzil, Current Conductor", n);
            a.hand.push(
                if name == "divers-control" {
                    OGRE
                } else {
                    SCOUT
                }
                .into(),
            );
            if name == "divers-spell" {
                a.library_top.push("Craw Wurm".into());
            }
        }
        "kaslem-reveal" => {
            assert!(n >= 6);
            a.add(KASLEM, 1);
            a.library_top = [OGRE, "Forest", "Dryad Arbor", "Lightning Bolt"]
                .into_iter()
                .cycle()
                .take(n)
                .map(String::from)
                .collect();
        }
        "raptor-craft" => {
            assert!(n >= 2);
            a.add("Saheeli's Lattice", 1);
            a.add(LEYLINE, 1);
            a.add("Pathfinding Axejaw", n / 2);
            a.graveyard = vec!["Rampaging Spiketail".into(); n - n / 2 - 1];
            a.graveyard
                .extend(["Souls of the Lost".into(), "Island".into()]);
        }
        "saheeli-copies" => {
            assert!(n >= 2);
            a.add(SAHEELI, 1);
            a.add("Zealous Conscripts", 1);
            a.cycle(&[OGRE, "Howling Mine"], n - 1);
        }
        "gnome-wipe" | "gnome-craft" | "gnome-ironworks" | "ironworks-control" => {
            a.add(material(name), n);
            match name {
                "gnome-wipe" => {
                    a.add(OGRE, n);
                    a.hand.push("Day of Judgment".into());
                }
                "gnome-craft" => a.add("Oteclan Landmark", 1),
                _ => {
                    a.add("Idol of the Deep King", 1);
                    a.add("Krark-Clan Ironworks", 1);
                    a.graveyard.push("Mox Jet".into());
                    b.add("Rest in Peace", 1);
                }
            }
        }
        "epoch-islands" | "epoch-time" | "epoch-empty" => {
            a.add(
                if name == "epoch-islands" {
                    "Island"
                } else {
                    EPOCH
                },
                n,
            );
            a.add("Island", 1);
            a.add("Swamp", 1);
            a.hand.push("Time Warp".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let mana = match r.state.as_str() {
        "epoch-islands" | "epoch-time" | "epoch-empty" => {
            g.mana_payment[0] = ManaPayment::Manual;
            if r.state == "epoch-islands" {
                return;
            }
            for _ in 0..r.size {
                let id = permanent(env, EPOCH);
                let g = env.fixture_game_mut();
                g.transform_permanent(id, TransformCause::Instruction);
                if r.state == "epoch-time" {
                    g.state.permanents[id]
                        .as_mut()
                        .unwrap()
                        .change_counters(CounterKind::Time, 3);
                }
            }
            return;
        }
        "kaslem-reveal" => {
            g.state.players[1].life = 100;
            let id = permanent(env, KASLEM);
            env.fixture_game_mut().state.permanents[id]
                .as_mut()
                .unwrap()
                .change_counters(CounterKind::PlusOnePlusOne, r.size as i32 - 6);
            return;
        }
        "divers-empty" => {
            while let Some(&id) = g
                .state
                .zones
                .zone_objects(ZoneType::Library, PlayerId(0))
                .last()
            {
                g.move_object(id, ZoneType::Exile);
            }
            "1U"
        }
        "divers-land" | "divers-spell" => "1U",
        "taq-eggs" => "3RG",
        "taq-mixed" | "taq-treasure" | "divers-control" => "2R",
        "gnome-wipe" => "2WW",
        "raptor-craft" => {
            let leyline = permanent(env, LEYLINE);
            env.fixture_game_mut().state.permanents[leyline]
                .as_mut()
                .unwrap()
                .chosen = Some(ValueChoice::CreatureType("Dinosaur".into()).into());
            "4R"
        }
        "gnome-craft" | "gnome-ironworks" | "ironworks-control" | "saheeli-copies" => {
            // Keep otherwise interchangeable targets and materials distinct.
            for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
                p.change_counters(CounterKind::Charge, i as i32);
            }
            match r.state.as_str() {
                "gnome-craft" => "2W",
                "gnome-ironworks" | "ironworks-control" => {
                    g.mana_payment[0] = ManaPayment::Manual;
                    "R"
                }
                _ => {
                    g.state.players[0]
                        .mana_pool
                        .add(&Mana::parse(&"UR".repeat(r.size)), None);
                    return;
                }
            }
        }
        _ => unreachable!(),
    };
    env.fixture_game_mut().state.players[0]
        .mana_pool
        .add(&Mana::parse(mana), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    let mut rows = Vec::new();
    let n = r.size;
    let name = r.state.as_str();
    match name {
        "taq-eggs" | "taq-mixed" | "taq-treasure" | "divers-land" | "divers-spell"
        | "divers-empty" | "divers-control" | "gnome-wipe" => {
            cast(&mut e, &r.seats[0].hand[0]);
            let pass = before_resolution(e, false);
            let mut next = follow(&pass, &[("resolve", 0)]);
            if name == "divers-control" || name == "gnome-wipe" {
                rows.push(("resolution".into(), pass));
                if name == "gnome-wipe" {
                    assert_eq!(next.action_space_kind(), Some(Kind::OrderTriggers));
                    assert_eq!(next.action_count().unwrap(), n);
                    rows.push(("order".into(), next));
                } else {
                    assert!(next.fixture_game_mut().state.stack_objects.is_empty());
                }
                return rows;
            }
            let trigger = before_resolution(next, false);
            let result = if name == "divers-spell" {
                // Prepare the nonland choice through Game so this checkpoint
                // measures ordering after the optional graveyard move.
                let mut pending = trigger;
                let pass = super::first_action(&mut pending, "resolve").unwrap();
                pending.fixture_game_mut().step(pass).unwrap();
                assert_eq!(pending.action_space_kind(), Some(Kind::LookAndSelect));
                follow(&pending, &[("choice", 0)])
            } else {
                let result = follow(&trigger, &[("resolve", 0)]);
                rows.push(("resolution-trigger".into(), trigger));
                result
            };
            if name.starts_with("divers-") {
                assert_eq!(result.action_space_kind(), Some(Kind::OrderTriggers));
                assert_eq!(
                    result.action_count().unwrap(),
                    if name == "divers-empty" { n } else { 2 * n }
                );
                rows.push(("order".into(), result));
            } else {
                let mut result = result;
                if result.action_space_kind() == Some(Kind::Modal) {
                    let mut choices = Vec::new();
                    while result.action_space_kind() == Some(Kind::Modal) {
                        choices.push(result.fork().unwrap());
                        result.step(0).unwrap();
                    }
                    let last = choices.pop().unwrap();
                    if let Some(first) = choices.into_iter().next() {
                        rows.push(("replacement".into(), first));
                    }
                    rows.push(("last".into(), last));
                }
                let mut end = settle(result);
                match name {
                    "taq-eggs" => assert_eq!(
                        battlefield_named(&mut end, 0, "Egg"),
                        2 * 3usize.pow(n as u32)
                    ),
                    "taq-treasure" => assert_eq!(battlefield_named(&mut end, 0, "Treasure"), 1),
                    _ => {
                        assert_eq!(battlefield_named(&mut end, 0, "Treasure"), 2);
                        assert_eq!(
                            battlefield_named(&mut end, 0, "Squirrel Token"),
                            2 * 3usize.pow(n as u32)
                        );
                    }
                }
            }
        }
        "kaslem-reveal" => {
            let attack = combat(root, false).unwrap();
            let pass = before_resolution(follow(&attack, &[("attack", 0)]), false);
            let mut pick = follow(&pass, &[("resolve", 0)]);
            assert_eq!(pick.action_space_kind(), Some(Kind::LookAndSelect));
            assert_eq!(
                actions(&mut pick)
                    .iter()
                    .filter(|a| matches!(a, Action::SelectCard { .. }))
                    .count(),
                n - n / 4
            );
            let mut second = pick.fork().unwrap();
            choose(&mut second, |a| matches!(a, Action::SelectCard { .. }));
            assert_eq!(second.action_space_kind(), Some(Kind::LookAndSelect));
            rows.extend([
                ("resolution".into(), pass),
                ("first".into(), pick),
                ("second".into(), second),
            ]);
        }
        "raptor-craft" => {
            rows.push(("priority".into(), e));
            e = follow(root, &[("activate", 0)]);
            rows.push(("materials".into(), e.fork().unwrap()));
            for _ in 0..n {
                choose(&mut e, |a| matches!(a, Action::SelectCard { .. }));
            }
            let pass = before_resolution(e, false);
            let mut end = settle(pass.fork().unwrap());
            let raptor = permanent(&mut end, "Mastercraft Raptor");
            let power = 4 * (n / 2) + 5 * (n - n / 2 - 1) + 1;
            assert_eq!(
                end.fixture_game_mut().characteristics(raptor).power,
                power as i32
            );
            rows.extend([("resolution".into(), pass), ("linked".into(), end)]);
        }
        "saheeli-copies" => return super::cube_copies::checkpoints(root, r),
        "gnome-craft" | "gnome-ironworks" | "ironworks-control" => {
            rows.push(("priority".into(), e));
            e = follow(root, &[("activate", 0)]);
            if name != "gnome-craft" {
                let mox = e
                    .fixture_game_mut()
                    .state
                    .zones
                    .zone_objects(ZoneType::Graveyard, PlayerId(0))[0];
                choose(
                    &mut e,
                    |a| matches!(a, Action::SelectCard {object, ..} if *object == mox),
                );
                // Ironworks is the only way to fund the remaining generic mana.
                assert_eq!(e.action_space_kind(), Some(Kind::LookAndSelect));
            }
            rows.push(("exile".into(), e.fork().unwrap()));
            let id = permanent(&mut e, material(name));
            let object = e.fixture_game_mut().permanent_object(id).unwrap();
            choose(
                &mut e,
                |a| matches!(a, Action::SelectCard {object: id, ..} if *id == object),
            );
            if name != "gnome-craft" {
                rows.push(("payment".into(), e.fork().unwrap()));
                choose(&mut e, |a| matches!(a, Action::PayCost { .. }));
            }
            let control = name == "ironworks-control";
            assert_eq!(
                e.fixture_game_mut().state.stack_objects.len(),
                if control { 1 } else { 2 }
            );
            if !control {
                rows.push(("resolution-trigger".into(), e));
            }
        }
        "epoch-islands" | "epoch-time" | "epoch-empty" => {
            rows.push(("priority".into(), e.fork().unwrap()));
            cast(&mut e, "Time Warp");
            choose(&mut e, |a| matches!(a, Action::ChooseTarget { .. }));
            assert!(actions(&mut e).iter().any(|a| matches!(
                a,
                Action::TapForMana { .. } | Action::ActivateAbility { .. }
            )));
            rows.push(("payment".into(), e));
        }
        _ => unreachable!(),
    }
    rows
}

#[test]
fn lci_creature_decisions() {
    for state in STATES {
        let r = super::recipe(state.name, state.sizes[0]);
        let points = checkpoints(&super::build(&r), &r);
        assert!(!points.is_empty(), "{}", state.name);
        for (label, env) in points {
            assert!(env.action_count().unwrap() > 1, "{} {label}", state.name);
        }
    }
}
