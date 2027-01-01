use super::{
    actions, before_resolution, follow, hob::distinct_cards, msh::choose, Action, CounterKind, Env,
    Recipe, Seat, State,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "daring-targets",
        "Daring Discovery picks three of N creatures and discovers past N lands",
    ),
    State::new(
        "confluence-modes",
        "Cosmium Confluence repeats destruction among N enchantments or animation among N Caves",
    ),
    State::new(
        "eclipse-deaths",
        "Malicious Eclipse exiles N opposing creatures dying together",
    ),
    State::new(
        "emergence-targets",
        "Squirming Emergence targets one of N distinct cheap graveyard creatures",
    ),
    State::new(
        "tide-descend",
        "Terror Tide counts N graveyard permanents against four creatures",
    ),
    State::new(
        "wail-descend",
        "Wail of the Forgotten chooses modes with N graveyard permanents",
    ),
    State::new(
        "lode-discover",
        "Hit the Mother Lode discovers Mox Sapphire past N lands and creates ten Treasures",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    a.hand.push("Plains".into());
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    let spell = match name {
        "daring-targets" | "lode-discover" => {
            a.library_top.push("Mox Sapphire".into());
            a.library_top
                .extend(std::iter::repeat_n("Forest".into(), n));
            if name == "daring-targets" {
                b.add("Gray Ogre", n);
                "Daring Discovery"
            } else {
                "Hit the Mother Lode"
            }
        }
        "confluence-modes" => {
            a.add("Hidden Volcano", n);
            b.add("Anointed Procession", n);
            "Cosmium Confluence"
        }
        "eclipse-deaths" => {
            b.add("Gray Ogre", n);
            "Malicious Eclipse"
        }
        "emergence-targets" => {
            a.graveyard = distinct_cards(n, |c| {
                c.types.is_creature()
                    && c.inset.is_none()
                    && c.mana_cost.as_ref().is_some_and(|m| m.mana_value <= 3)
            });
            "Squirming Emergence"
        }
        "tide-descend" | "wail-descend" => {
            a.graveyard = vec!["Forest".into(); n];
            b.add("Gray Ogre", 4);
            if name == "tide-descend" {
                "Terror Tide"
            } else {
                "Wail of the Forgotten"
            }
        }
        _ => unreachable!(),
    };
    a.hand.push(spell.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    g.state.players[0]
        .mana_pool
        .add(&Mana::parse("7UBBRRRG"), None);
    if matches!(r.state.as_str(), "daring-targets" | "confluence-modes") {
        for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
            if p.controller.0 == 0 {
                p.tapped = true;
            }
            p.change_counters(CounterKind::Quest, i as i32 + 1);
        }
    }
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    let mut e = follow(root, &[("cast", 0)]);
    let name = r.state.as_str();
    if name == "confluence-modes" {
        let mut animate = e.fork().unwrap();
        // Repeating the last mode leaves only one legal continuation.
        choose(&mut e, |a| matches!(a, Action::ChooseMode { mode: 2, .. }));
        for i in 1..=3 {
            points.push((format!("mode-{i}"), animate.fork().unwrap()));
            choose(&mut animate, |a| {
                matches!(a, Action::ChooseMode { mode: 1, .. })
            });
        }
        let pass = before_resolution(animate, false);
        let mut cave = follow(&pass, &[("resolve", 0)]);
        points.push(("resolution".into(), pass));
        for i in 1..=3 {
            assert_eq!(
                actions(&mut cave)
                    .iter()
                    .filter(|a| matches!(a, Action::SelectCard { .. }))
                    .count(),
                r.size
            );
            points.push((format!("cave-{i}"), cave.fork().unwrap()));
            cave.step(i - 1).unwrap();
        }
    }
    if matches!(name, "confluence-modes" | "daring-targets") {
        for i in 0..3 {
            points.push((format!("target-{}", i + 1), e.fork().unwrap()));
            if name == "confluence-modes" {
                assert_eq!(actions(&mut e).len(), r.size);
                e.step(i).unwrap();
            } else {
                choose(&mut e, |a| matches!(a, Action::ChooseTarget { .. }));
            }
        }
    } else if name == "emergence-targets" {
        assert_eq!(actions(&mut e).len(), r.size);
        points.push(("target".into(), e.fork().unwrap()));
    } else if name == "wail-descend" {
        points.push(("modes".into(), e.fork().unwrap()));
        choose(&mut e, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
        if r.size >= 8 {
            points.push(("extra-mode".into(), e.fork().unwrap()));
        }
    }
    let pass = before_resolution(e, false);
    if matches!(name, "daring-targets" | "lode-discover") {
        let mut discover = follow(&pass, &[("resolve", 0)]);
        assert!(actions(&mut discover)
            .iter()
            .any(|a| matches!(a, Action::SelectCard { .. })));
        points.push(("discover".into(), discover));
    }
    let resolution = if name == "confluence-modes" {
        "resolution-wipe"
    } else {
        "resolution"
    };
    points.push((resolution.into(), pass));
    points
}
