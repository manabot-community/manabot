use super::{advance_to, combat, follow, settle, Action, CounterKind, Env, Recipe, Seat, State};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "chain-volley",
        "Chain Lightning with N pairs of red mana on each side",
    ),
    State::new(
        "nantuko-landfall",
        "N bestowed Springheart Nantukos see a Forest enter",
    ),
    State::new(
        "focus-replicate",
        "Lose Focus replicates N times over Lightning Bolt",
    ),
    State::new(
        "covenant-divide",
        "Fire Covenant divides N damage among N creatures",
    ),
    State::new(
        "pyrokinesis-divide",
        "Pyrokinesis divides four damage among N creatures",
    ),
    State::new(
        "confluence-artifacts",
        "Fiery Confluence repeats artifact destruction among N artifacts",
    ),
    State::new(
        "confluence-damage",
        "Fiery Confluence deals three rounds of damage to N creatures",
    ),
    State::new(
        "chariot-copy",
        "Esika's Chariot attacks beside N Cat tokens",
    ),
    State::new(
        "pest-batch",
        "Pest Infestation creates 2N Pests, with superlinear batch entry cost",
    ),
    State::new(
        "pest-deaths",
        "Pyroclasm kills 2N Pests, with superlinear mass death cost",
    ),
    State::new(
        "six-retrace",
        "Six grants retrace to N permanents with four lands in hand",
    ),
    State::new(
        "kappa-improvise",
        "Kappa Cannoneer with N artifacts, with superlinear payment offer cost",
    ),
    State::new(
        "cruise-delve",
        "Treasure Cruise with N cards in the graveyard",
    ),
    State::new("crab-emerge", "Crabomination with N artifacts to sacrifice"),
    State::new(
        "discharge-energy",
        "Galvanic Discharge with N stored energy",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.hand.push("Lightning Bolt".into());
    b.add("Mountain", 1);
    // Repeated names collapse to one cast or delve offer.
    if matches!(name, "six-retrace" | "cruise-delve") {
        a.graveyard.extend(
            [
                "Gray Ogre",
                "Bonecrusher Giant",
                "Llanowar Elves",
                "Sol Ring",
                "Scavenging Ooze",
                "Monastery Swiftspear",
                "Tough Cookie",
                "Runeclaw Bear",
                "Raging Goblin",
                "Pawpatch Recruit",
                "Prophetic Prism",
                "Badgermole Cub",
                "Springleaf Drum",
                "Elsewhere Flask",
                "Helpful Hunter",
                "Hinterland Sanctifier",
            ]
            .iter()
            .cycle()
            .take(n)
            .map(|s| s.to_string()),
        );
    }
    let spell = match name {
        "chain-volley" => "Chain Lightning",
        "nantuko-landfall" => {
            a.add("Gray Ogre", 1);
            a.hand
                .extend(std::iter::repeat_n("Springheart Nantuko".into(), n));
            "Forest"
        }
        "focus-replicate" => {
            a.hand.push("Lightning Bolt".into());
            "Lose Focus"
        }
        "covenant-divide" | "pyrokinesis-divide" | "confluence-damage" => {
            b.add("Gray Ogre", n);
            match name {
                "covenant-divide" => "Fire Covenant",
                "pyrokinesis-divide" => "Pyrokinesis",
                _ => "Fiery Confluence",
            }
        }
        "confluence-artifacts" => {
            b.add("Springleaf Drum", n);
            "Fiery Confluence"
        }
        "chariot-copy" => {
            a.add("Esika's Chariot", 1);
            a.cycle(&["token.cat_2_2_g"], n);
            return;
        }
        "pest-batch" => "Pest Infestation",
        "pest-deaths" => {
            a.cycle(&["token.pest_1_1_bg"], 2 * n);
            "Pyroclasm"
        }
        "six-retrace" => {
            a.add("Six", 1);
            a.hand
                .extend(["Forest", "Island", "Swamp", "Mountain"].map(String::from));
            return;
        }
        "kappa-improvise" => {
            a.add("Springleaf Drum", n);
            "Kappa Cannoneer"
        }
        "cruise-delve" => "Treasure Cruise",
        "crab-emerge" => {
            a.cycle(
                &["Springleaf Drum", "Elsewhere Flask", "Solemn Simulacrum"],
                n,
            );
            "Crabomination"
        }
        "discharge-energy" => {
            b.add("Gray Ogre", 2);
            "Galvanic Discharge"
        }
        _ => unreachable!(),
    };
    a.hand.push(spell.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    let n = r.size;
    g.mana_payment = [ManaPayment::Auto; 2];
    // Distinguish copies so equivalent choices aren't collapsed.
    if matches!(
        r.state.as_str(),
        "covenant-divide"
            | "pyrokinesis-divide"
            | "confluence-artifacts"
            | "kappa-improvise"
            | "crab-emerge"
            | "discharge-energy"
    ) {
        for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
            p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
        }
    }
    let mana = match r.state.as_str() {
        "chain-volley" => {
            for i in 0..2 {
                g.state.players[i].life = 3 * n as i32 + 20;
            }
            g.state.players[1]
                .mana_pool
                .add(&Mana::parse(&"R".repeat(2 * n)), None);
            "R".repeat(2 * n + 1)
        }
        "nantuko-landfall" => "GG".repeat(n + 1),
        "focus-replicate" => format!("R{}{}", 2 * n + 1, "U".repeat(n + 1)),
        "covenant-divide" => "1BR".into(),
        "pyrokinesis-divide" => "4RR".into(),
        "confluence-artifacts" | "confluence-damage" => "2RR".into(),
        "chariot-copy" => {
            // Only the first two Cats can crew. The rest remain distinct copy targets.
            for (i, p) in g
                .state
                .permanents
                .iter_mut()
                .flatten()
                .filter(|p| p.controller == super::PlayerId(0))
                .skip(3)
                .enumerate()
            {
                p.tapped = true;
                p.change_counters(CounterKind::PlusOnePlusOne, i as i32 + 1);
            }
            return;
        }
        "pest-batch" => format!("{}G", 2 * n),
        "pest-deaths" => "1R".into(),
        "six-retrace" => "3RGW".into(),
        "kappa-improvise" | "cruise-delve" => {
            g.mana_payment[0] = ManaPayment::Manual;
            "3U".into()
        }
        "crab-emerge" => "5BB".into(),
        "discharge-energy" => {
            g.state.players[0]
                .counters
                .change(CounterKind::Energy, n as i32);
            "R".into()
        }
        _ => unreachable!(),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(&mana), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    use super::{before_resolution, msh::choose, ActionSpaceKind as Kind, Target};
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    let cast = || follow(root, &[("cast", 0)]);
    let amount = |e: &mut Env| {
        choose(
            e,
            |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == r.size),
        )
    };
    let shape = r.state.as_str();
    match shape {
        "chain-volley" | "discharge-energy" => {
            let mut e = cast();
            choose(&mut e, |a| {
                matches!(
                    (shape, a),
                    (
                        "chain-volley",
                        Action::ChooseTarget {
                            target: Target::Player(_),
                            ..
                        }
                    ) | (
                        "discharge-energy",
                        Action::ChooseTarget {
                            target: Target::Permanent(_),
                            ..
                        }
                    )
                )
            });
            let resolution = before_resolution(e, false);
            let payment = follow(&resolution, &[("resolve", 0)]);
            if shape == "chain-volley" {
                let mut last = payment.fork().unwrap();
                for _ in 1..r.size {
                    // Pay, copy, and redirect the copy to the other player.
                    last = follow(
                        &last,
                        &[("choice", 0), ("choice", 0), ("choice", 0), ("resolve", 0)],
                    );
                }
                assert_eq!(last.action_space_kind(), Some(Kind::PayOrNot));
                rows.push(("last-payment".into(), last));
            }
            rows.push(("resolution".into(), resolution));
            rows.push(("payment".into(), payment));
        }
        "nantuko-landfall" => {
            let mut e = root.fork().unwrap();
            for _ in 0..r.size {
                e = settle(follow(&e, &[("cast", 1)]));
            }
            let land = follow(&e, &[("land", 0)]);
            rows.push(("bestowed".into(), e));

            let payment = advance_to(land.fork().unwrap(), Kind::PayOrNot);
            rows.push(("landfall".into(), land));
            rows.push(("payment".into(), payment));
        }
        "focus-replicate" => {
            let mut e = follow(root, &[("cast", 0), ("choice", 0), ("cast", 0)]);
            amount(&mut e);
            let first = follow(&e, &[("resolve", 0)]);
            let mut last = first.fork().unwrap();
            for _ in 1..r.size {
                choose(&mut last, |a| matches!(a, Action::Decline { .. }));
            }
            assert_eq!(last.action_space_kind(), Some(Kind::ChooseTarget));
            let tax = advance_to(follow(&last, &[("choice", 0)]), Kind::PayOrNot);
            rows.push(("resolution-trigger".into(), e));
            rows.push(("first-copy".into(), first));
            rows.push(("last-copy".into(), last));
            rows.push(("tax".into(), tax));
        }
        "covenant-divide" | "pyrokinesis-divide" => {
            let mut e = cast();
            if shape == "covenant-divide" {
                amount(&mut e);
            }
            let target = follow(&e, &[("choice", 0)]);
            let mut shares = follow(&target, &[("choice", 0)]);
            choose(&mut shares, |a| matches!(a, Action::Decline { .. }));
            rows.push(("shares".into(), shares));
            rows.push(("target".into(), e));
            rows.push(("next-target".into(), target));
        }
        "confluence-artifacts" | "confluence-damage" => {
            let mode = if shape == "confluence-artifacts" {
                2
            } else {
                0
            };
            let mut e = cast();
            while e.action_space_kind() == Some(Kind::Modal) {
                choose(
                    &mut e,
                    |a| matches!(a, Action::ChooseMode { mode: m, .. } if *m == mode),
                );
            }
            if mode == 2 {
                rows.push(("target".into(), e))
            } else {
                rows.push(("resolution".into(), before_resolution(e, false)))
            }
        }
        "chariot-copy" => {
            let crew = settle(follow(root, &[("activate", 0)]));
            let attack = combat(&crew, false).unwrap();
            let target = advance_to(follow(&attack, &[("attack", 0)]), Kind::ChooseTarget);
            let resolution = before_resolution(follow(&target, &[("choice", 0)]), false);
            rows.push(("attack".into(), attack));
            rows.push(("target".into(), target));
            rows.push(("resolution".into(), resolution));
        }
        "pest-batch" | "pest-deaths" => {
            let mut e = cast();
            if shape == "pest-batch" {
                amount(&mut e);
            }
            rows.push(("resolution".into(), before_resolution(e, false)));
        }
        "six-retrace" | "kappa-improvise" | "cruise-delve" | "crab-emerge" => {
            let mut e = cast();
            if shape == "crab-emerge" {
                let sacrifice = follow(&e, &[("choice", 0)]);
                rows.push(("emerge".into(), e));
                e = sacrifice;
            }
            assert_ne!(e.action_space_kind(), Some(Kind::Priority));
            rows.push(("payment".into(), e));
        }
        _ => unreachable!(),
    }
    rows
}

#[test]
fn spell_choices_widen_with_the_fixture() {
    for state in STATES {
        for &n in state.sizes {
            let r = super::recipe(state.name, n);
            for (point, mut e) in checkpoints(&super::build(&r), &r) {
                let width = match (state.name, point.as_str()) {
                    ("nantuko-landfall", "landfall")
                    | ("confluence-artifacts", "target")
                    | ("cruise-delve" | "kappa-improvise" | "crab-emerge", "payment") => n,
                    ("focus-replicate", "last-copy")
                    | ("covenant-divide" | "pyrokinesis-divide", "target") => n + 1,
                    ("covenant-divide", "shares") => n - 1,
                    ("pyrokinesis-divide", "shares") => 3,
                    ("six-retrace", "priority") => n + 5,
                    ("discharge-energy", "payment") => n + 4,
                    ("pest-deaths", "resolution") => {
                        e = follow(&e, &[("resolve", 0)]);
                        2 * n
                    }
                    _ => continue,
                };
                assert_eq!(
                    super::actions(&mut e).len(),
                    width,
                    "{} {point} at {n}",
                    state.name
                );
            }
        }
    }
}
