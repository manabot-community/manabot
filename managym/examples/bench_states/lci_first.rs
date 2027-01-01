use super::{
    actions, before_resolution, combat, follow, hob, msh::choose, until, Action, ActionSpaceKind,
    CounterKind, Env, Recipe, Seat, State, StepKind,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "lci-dismantler",
        "Dauntless Dismantler announces X with N Plains opposite N Clues",
    ),
    State::new(
        "lci-entry",
        "Mox Sapphire enters beside N Clues opposite Dauntless Dismantler",
    ),
    State::new(
        "lci-gemguard",
        "Adaptive Gemguard taps two among N distinct creatures",
    ),
    State::new(
        "lci-gemguard-tokens",
        "Adaptive Gemguard taps among N identical Gnomes",
    ),
    State::new(
        "lci-caparocti",
        "Caparocti Sunborn attacks and taps two of N distinct Clues",
    ),
    State::new(
        "lci-breeches",
        "Breeches and N-1 Skeleton Pirates attack opposite N creatures",
    ),
    State::new(
        "lci-bringer",
        "Bringer of the Last Gift exchanges N creatures for N graveyard cards per seat",
    ),
    State::new(
        "lci-gorestalker",
        "Abyssal Gorestalker makes each seat sacrifice two among N distinct creatures",
    ),
    State::new(
        "lci-bartolome",
        "Bartolomé del Presidio sacrifices among N distinct creatures",
    ),
    State::new(
        "lci-bartolome-tokens",
        "Bartolomé del Presidio sacrifices among N identical Gnomes",
    ),
    State::new(
        "lci-curator",
        "Hit the Mother Lode discovers past N Ghaltas with N Curators",
    ),
    State::new("lci-unblocked", "N unblocked Ogres without replacements"),
    State::new(
        "lci-unrelated",
        "N unblocked Ogres with N unrelated Dismantlers",
    ),
    State::new("lci-bloodletter", "N unblocked Ogres with one Bloodletter"),
    State::new("lci-bloodletters", "N unblocked Ogres with N Bloodletters"),
];
const BLOOD: &str = "Bloodletter of Aclazotz";
const DISMANTLER: &str = "Dauntless Dismantler";

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let [a, b] = seats;
    a.library_top = vec!["Plains".into(); 2 * n];
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "lci-dismantler" => {
            a.add(DISMANTLER, 1);
            a.add("Plains", n);
            b.cycle(&["token.clue"], n);
        }
        "lci-entry" => {
            b.add(DISMANTLER, 1);
            a.cycle(&["token.clue"], n);
            a.hand.push("Mox Sapphire".into());
        }
        "lci-gemguard" | "lci-gemguard-tokens" | "lci-bartolome" | "lci-bartolome-tokens" => {
            if name.ends_with("tokens") {
                a.cycle(&["token.gnome_1_1_c_artifact"], n);
            } else {
                a.battlefield = hob::vanilla_creatures(n);
            }
            a.add(
                if name.contains("gemguard") {
                    "Adaptive Gemguard"
                } else {
                    "Bartolomé del Presidio"
                },
                1,
            );
        }
        "lci-caparocti" => {
            a.add("Caparocti Sunborn", 1);
            a.cycle(&["token.clue"], n);
        }
        "lci-breeches" => {
            a.add("Breeches, Eager Pillager", 1);
            a.cycle(&["token.skeleton_pirate_2_2_b"], n - 1);
            b.add("Gray Ogre", n);
        }
        "lci-bringer" => {
            a.hand.push("Bringer of the Last Gift".into());
            for s in [a, b] {
                s.add("Gray Ogre", n);
                s.graveyard = vec!["Craw Wurm".into(); n];
            }
        }
        "lci-gorestalker" => {
            a.hand.push("Abyssal Gorestalker".into());
            a.battlefield = hob::vanilla_creatures(n);
            b.battlefield.extend(a.battlefield.clone());
        }
        "lci-curator" => {
            a.hand.push("Hit the Mother Lode".into());
            a.add("Curator of Sun's Creation", n);
            a.library_top.push("Mox Sapphire".into());
            a.library_top
                .extend(vec!["Ghalta, Primal Hunger".into(); n]);
        }
        "lci-unblocked" | "lci-unrelated" | "lci-bloodletter" | "lci-bloodletters" => {
            a.add("Gray Ogre", n);
            match name {
                "lci-unrelated" => a.add(DISMANTLER, n),
                "lci-bloodletter" => a.add(BLOOD, 1),
                "lci-bloodletters" => a.add(BLOOD, n),
                _ => {}
            }
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.state.players[1].life = 100_000_000;
    g.mana_payment[0] = ManaPayment::Auto;
    match r.state.as_str() {
        "lci-bringer" | "lci-gorestalker" | "lci-curator" => {
            let mana = match r.state.as_str() {
                "lci-bringer" => "6BB",
                "lci-gorestalker" => "4BB",
                _ => "4RRR",
            };
            g.state.players[0].mana_pool.add(&Mana::parse(mana), None);
        }
        "lci-caparocti" => {
            for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
                p.change_counters(CounterKind::Charge, i as i32);
            }
        }
        "lci-bloodletter" | "lci-bloodletters" | "lci-unrelated" => {
            let ids: Vec<_> = g
                .state
                .permanents
                .iter()
                .flatten()
                .filter(|p| matches!(g.state[p.object].name.as_str(), BLOOD | DISMANTLER))
                .map(|p| g.state.permanent_of(p.object).unwrap())
                .collect();
            for id in ids {
                g.state.permanents[id].as_mut().unwrap().tapped = true;
            }
        }
        _ => {}
    }
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let name = r.state.as_str();
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    match name {
        "lci-dismantler"
        | "lci-gemguard"
        | "lci-gemguard-tokens"
        | "lci-bartolome"
        | "lci-bartolome-tokens" => {
            let mut e = follow(root, &[("activate", 0)]);
            if name == "lci-dismantler" {
                assert_eq!(e.action_space_kind(), Some(ActionSpaceKind::Modal));
                points.push(("x".into(), e));
            } else if e.action_space_kind() != Some(ActionSpaceKind::Priority) {
                points.push(("first".into(), e.fork().unwrap()));
                if name == "lci-gemguard" {
                    choose(&mut e, |a| matches!(a, Action::SelectCard { .. }));
                    points.push(("second".into(), e));
                }
            }
        }
        "lci-entry" | "lci-curator" | "lci-bringer" | "lci-gorestalker" => {
            let pass = before_resolution(follow(root, &[("cast", 0)]), false);
            let mut e = follow(&pass, &[("resolve", 0)]);
            points.push(("resolution".into(), pass));
            if name == "lci-curator" {
                assert!(actions(&mut e)
                    .iter()
                    .any(|a| matches!(a, Action::SelectCard { .. })));
                points.push(("discover".into(), e));
            } else if name != "lci-entry" {
                let trigger = before_resolution(e, false);
                if name == "lci-gorestalker" {
                    let mut pick = follow(&trigger, &[("resolve", 0)]);
                    for i in 0..4 {
                        points.push((format!("sacrifice-{i}"), pick.fork().unwrap()));
                        choose(&mut pick, |a| matches!(a, Action::SelectCard { .. }));
                    }
                }
                points.push(("resolution-trigger".into(), trigger));
            }
        }
        _ => {
            let mut e = combat(root, false).unwrap();
            let mut count = 0;
            while e.action_space_kind() == Some(ActionSpaceKind::DeclareAttacker) {
                count += 1;
                if count == r.size || name == "lci-caparocti" {
                    points.push(("last-attack".into(), e.fork().unwrap()));
                }
                choose(&mut e, |a| {
                    matches!(
                        a,
                        Action::DeclareAttacker {
                            attack: Some(_),
                            ..
                        }
                    )
                });
            }
            match name {
                "lci-caparocti" => {
                    let pass = before_resolution(e, false);
                    let mut pick = follow(&pass, &[("resolve", 0)]);
                    points.push(("resolution-trigger".into(), pass));
                    points.push(("first".into(), pick.fork().unwrap()));
                    choose(&mut pick, |a| matches!(a, Action::SelectCard { .. }));
                    points.push(("second".into(), pick));
                }
                "lci-breeches" => {
                    assert_eq!(count, r.size);
                    for i in 0..32 + r.size {
                        if e.action_space_kind() == Some(ActionSpaceKind::Priority) {
                            assert_eq!(e.fixture_game_mut().state.stack_objects.len(), 3);
                            break;
                        }
                        points.push((format!("trigger-{i}"), e.fork().unwrap()));
                        e.step(0).unwrap();
                    }
                }
                _ => {
                    assert_eq!(count, r.size);
                    let mut pass = until(e, "unblocked damage", |e| {
                        let s = &e.fixture_game_mut().state;
                        s.turn.current_step_kind() == StepKind::DeclareBlockers
                            && s.priority.consecutive_passes == 1
                    });
                    let before = pass.fixture_game_mut().state.players[1].life;
                    let mut after = follow(&pass, &[("damage", 0)]);
                    let k = match name {
                        "lci-bloodletter" => 1,
                        "lci-bloodletters" => r.size,
                        _ => 0,
                    };
                    assert_eq!(
                        before - after.fixture_game_mut().state.players[1].life,
                        (2 * r.size as i32) << k
                    );
                    points.push(("damage".into(), pass));
                }
            }
        }
    }
    points
}
