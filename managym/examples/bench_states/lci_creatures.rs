use super::{
    actions, before_resolution, combat, follow, hob,
    msh::{choose, permanent},
    msh_connive::cast,
    settle, Action, ActionSpaceKind, CounterKind, Env, PlayerId, Recipe, Seat, State, ZoneType,
};
use managym::{
    flow::trigger::{ExileLink, ExileReturn},
    state::{ability::AbilitySet, mana::Mana, player::ManaPayment},
};

pub(super) const STATES: &[State] = &[
    State::new("lci-guardian", "Guardian of the Great Door with two Plains and N more Plains and Gnomes competing for four taps and WW (N >= 4)"),
    State::new("lci-strider", "Goldfury Strider targets and taps among N Gnomes with distinct counters"),
    State::new("lci-ghalta", "Ghalta, Stampede Tyrant puts one Earthshaker Dreadmaw and N-1 Ironpaw Aspirants from hand onto the battlefield. Each Aspirant targets the growing team, and batch allocation grows faster than N"),
    State::new("lci-gishath", "Gishath deals N combat damage, puts N-2 Hulking Raptors onto the battlefield and randomly bottoms two other cards (N >= 4). Repeated selections and batch entry allocate superlinearly"),
    State::new("lci-spelunker", "Jadelight Spelunker explores N times, milling a nonland each time"),
    State::new("lci-seedstones", "Jade Seedstones divides counters among N creatures then crafts among those and N graveyard creatures"),
    State::new("lci-paleontologists", "N Intrepid Paleontologists each linked to one exiled Hulking Raptor. Priority checks every source against every card and scans the links again"),
    State::new("lci-paleontologist", "One Intrepid Paleontologist linked to N exiled Hulking Raptors"),
    State::new("lci-digsite", "Digsite Conservator chooses up to four targets from N distinct cards split across two graveyards"),
];

const PALEONTOLOGIST: &str = "Intrepid Paleontologist";
const RAPTOR: &str = "Hulking Raptor";
const GHALTA: &str = "Ghalta, Stampede Tyrant";
const GISHATH: &str = "Gishath, Sun's Avatar";

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let [own, other] = seats;
    match name {
        "lci-guardian" => {
            assert!(n >= 4);
            own.hand.push("Guardian of the Great Door".into());
            own.add("Plains", 2);
            own.cycle(&["token.gnome_1_1_c_artifact", "Plains"], n);
        }
        "lci-strider" => {
            own.add("Goldfury Strider", 1);
            own.cycle(&["token.gnome_1_1_c_artifact"], n);
        }
        "lci-ghalta" => {
            own.hand.push(GHALTA.into());
            // One Dreadmaw keeps the batch from drawing a quadratic number of cards.
            own.hand.push("Earthshaker Dreadmaw".into());
            own.hand
                .extend(std::iter::repeat_n("Ironpaw Aspirant".into(), n - 1));
        }
        "lci-gishath" => {
            assert!(n >= 4);
            own.add(GISHATH, 1);
            own.add("Mountain", 1);
            own.hand.push("Lightning Bolt".into());
            own.library_top = vec![RAPTOR.into(); n - 2];
            own.library_top.extend(["Plains".into(), "Forest".into()]);
        }
        "lci-spelunker" => {
            own.hand.push("Jadelight Spelunker".into());
            own.library_top = vec!["Gray Ogre".into(); n];
        }
        "lci-seedstones" => {
            assert!(n >= 3);
            own.hand.push("Jade Seedstones".into());
            own.battlefield = hob::vanilla_creatures(n);
            own.graveyard = own.battlefield.clone();
        }
        "lci-paleontologists" | "lci-paleontologist" => {
            own.add(
                PALEONTOLOGIST,
                if name == "lci-paleontologists" { n } else { 1 },
            );
            own.graveyard = vec![RAPTOR.into(); n];
        }
        "lci-digsite" => {
            assert!(n >= 4);
            own.add("Digsite Conservator", 1);
            own.graveyard = hob::vanilla_creatures(n);
            other.graveyard = own.graveyard.split_off(n.div_ceil(2));
        }
        _ => unreachable!(),
    }
    // On large creature-heavy decks, keep lands in the opening seven so
    // trivial skipping stops at our first main phase before fixture setup.
    own.library_top
        .splice(..0, std::iter::repeat_n("Plains".into(), n));
    if matches!(
        name,
        "lci-ghalta"
            | "lci-gishath"
            | "lci-spelunker"
            | "lci-seedstones"
            | "lci-guardian"
            | "lci-strider"
    ) {
        // Keep the last pass before each resolution visible.
        other.add("Mountain", 1);
        other.hand.push("Lightning Bolt".into());
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let game = env.fixture_game_mut();
    let mana = match r.state.as_str() {
        "lci-guardian" | "lci-strider" => {
            game.mana_payment[0] = ManaPayment::Manual;
            // Preserve separate choices even for otherwise interchangeable taps.
            for (i, p) in game.state.permanents.iter_mut().flatten().enumerate() {
                p.change_counters(CounterKind::Charge, i as i32);
            }
            return;
        }
        "lci-ghalta" => "5GGG".to_string(),
        "lci-gishath" => {
            game.state.players[1].life = 100;
            let id = permanent(env, GISHATH);
            let delta = r.size as i32 - 7;
            env.fixture_game_mut().state.permanents[id]
                .as_mut()
                .unwrap()
                .change_counters(
                    if delta < 0 {
                        CounterKind::MinusOneMinusOne
                    } else {
                        CounterKind::PlusOnePlusOne
                    },
                    delta.abs(),
                );
            return;
        }
        "lci-spelunker" => format!("{}G", r.size),
        "lci-seedstones" => "G".repeat(11),
        "lci-paleontologists" | "lci-paleontologist" => {
            let sources = game.state.zones.battlefield_objects(PlayerId(0)).to_vec();
            let cards = game
                .state
                .zones
                .zone_objects(ZoneType::Graveyard, PlayerId(0))
                .to_vec();
            let turn = game.state.turn.turn_number;
            for (source, card) in sources.into_iter().cycle().zip(cards) {
                let ability_set = AbilitySet::Printed(game.state[source].definition_id);
                let exiled_object = game.move_object(card, ZoneType::Exile);
                game.state.exile_links.push(ExileLink {
                    source,
                    ability_set,
                    exiled_object,
                    turn,
                    returns: ExileReturn::Never,
                });
            }
            "2GG".to_string()
        }
        "lci-digsite" => return,
        _ => unreachable!(),
    };
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse(&mana), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    let mut env = root.fork().unwrap();
    match r.state.as_str() {
        "lci-guardian" | "lci-strider" => {
            if r.state == "lci-strider" {
                env = follow(root, &[("activate", 0)]);
                points.push(("targets".into(), env.fork().unwrap()));
                choose(&mut env, |a| matches!(a, Action::ChooseTarget { .. }));
            } else {
                env = follow(root, &[("cast", 0)]);
            }
            assert!(actions(&mut env)
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. })));
            for i in 0..6 {
                let offers = actions(&mut env);
                if !offers
                    .iter()
                    .any(|a| matches!(a, Action::SelectCard { .. } | Action::TapForMana { .. }))
                {
                    break;
                }
                points.push((format!("payment-{i}"), env.fork().unwrap()));
                let pick = offers
                    .iter()
                    .position(|a| matches!(a, Action::SelectCard { .. }))
                    .unwrap_or(0);
                env.step(pick as i64).unwrap();
            }
            assert_eq!(env.action_space_kind(), Some(ActionSpaceKind::Priority));
        }
        "lci-ghalta" | "lci-spelunker" | "lci-gishath" => {
            if r.state == "lci-gishath" {
                env = follow(&combat(root, false).unwrap(), &[("attack", 0)]);
            } else {
                if r.state == "lci-ghalta" {
                    cast(&mut env, GHALTA);
                } else {
                    env = follow(root, &[("cast", 0)]);
                    points.push(("x".into(), env.fork().unwrap()));
                    choose(
                        &mut env,
                        |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == r.size),
                    );
                }
                let spell = before_resolution(env, false);
                env = follow(&spell, &[("resolve", 0)]);
            }
            let batch = before_resolution(env, false);
            let select = follow(&batch, &[("resolve", 0)]);
            assert_eq!(
                select.action_space_kind(),
                Some(ActionSpaceKind::LookAndSelect)
            );
            points.push(("resolve-batch".into(), batch));
            points.push(("first".into(), select));
        }
        "lci-seedstones" => {
            let spell = before_resolution(follow(root, &[("cast", 0)]), false);
            env = follow(&spell, &[("resolve", 0)]);
            points.push(("resolution-entry".into(), spell));
            assert_eq!(env.action_space_kind(), Some(ActionSpaceKind::ChooseTarget));
            points.push(("targets".into(), env.fork().unwrap()));
            for _ in 0..2 {
                choose(&mut env, |a| matches!(a, Action::ChooseTarget { .. }));
            }
            choose(&mut env, |a| matches!(a, Action::Decline { .. }));
            assert_eq!(env.action_space_kind(), Some(ActionSpaceKind::Modal));
            points.push(("division".into(), env.fork().unwrap()));
            env = settle(env);
            points.push(("craft".into(), env.fork().unwrap()));
            hob::choose_named(&mut env, "Jade Seedstones");
            assert_eq!(
                actions(&mut env)
                    .iter()
                    .filter(|a| matches!(a, Action::SelectCard { .. }))
                    .count(),
                2 * r.size
            );
            points.push(("material".into(), env));
        }
        "lci-paleontologists" | "lci-paleontologist" => {
            assert_eq!(
                actions(&mut env)
                    .iter()
                    .filter(|a| matches!(a, Action::CastSpell { .. }))
                    .count(),
                r.size
            );
        }
        "lci-digsite" => {
            env = follow(root, &[("activate", 0)]);
            assert_eq!(
                actions(&mut env)
                    .iter()
                    .filter(|a| matches!(a, Action::ChooseTarget { .. }))
                    .count(),
                r.size
            );
            points.push(("targets".into(), env.fork().unwrap()));
            choose(&mut env, |a| matches!(a, Action::ChooseTarget { .. }));
            assert!(
                actions(&mut env)
                    .iter()
                    .filter(|a| matches!(a, Action::ChooseTarget { .. }))
                    .count()
                    < r.size.div_ceil(2)
            );
            points.push(("same-graveyard".into(), env));
        }
        _ => unreachable!(),
    }
    points
}

#[test]
fn lci_creature_decisions_and_complete_batches() {
    for state in STATES {
        for &n in state.sizes {
            let recipe = super::recipe(state.name, n);
            for (label, mut env) in checkpoints(&super::build(&recipe), &recipe) {
                assert!(
                    env.action_count().unwrap() > 1,
                    "{} {label} {n}",
                    state.name
                );
                if label != "resolve-batch" {
                    continue;
                }
                super::cube_wheels::resolution_path(&mut env, |_| {});
                match state.name {
                    "lci-ghalta" => {
                        let enters = hob::battlefield_named(&mut env, 0, "Earthshaker Dreadmaw")
                            + hob::battlefield_named(&mut env, 0, "Ironpaw Aspirant");
                        assert_eq!(enters, n);
                    }
                    "lci-gishath" => assert_eq!(hob::battlefield_named(&mut env, 0, RAPTOR), n - 2),
                    "lci-spelunker" => assert_eq!(
                        env.fixture_game_mut()
                            .state
                            .zones
                            .size(ZoneType::Graveyard, PlayerId(0)),
                        n
                    ),
                    _ => unreachable!(),
                }
            }
        }
    }
}
