use super::{
    advance_to, before_resolution, combat, follow, msh::choose, until, Action, ActionSpaceKind,
    Env, Recipe, Seat, State,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "terror-single",
        "Lightning Bolt at two life facing one Terror among 2N creatures",
    ),
    State::new(
        "terror-many",
        "Lightning Bolt at two life facing N Terrors among 2N creatures",
    ),
    State::new("guide-control", "N Lightning Helixes without hand mana"),
    State::new(
        "guide-hand",
        "N Lightning Helixes and up to four Simian Spirit Guides at priority",
    ),
    State::new(
        "terror-bolt",
        "Lightning Bolt at two life facing N Ogres and up to four Terrors",
    ),
    State::new(
        "terror-trail",
        "Arc Trail at three life facing N Ogres and up to four Terrors",
    ),
    State::new(
        "warren-attack",
        "Declare the last attacker among N Warren Warleaders and resolve an attack trigger",
    ),
    State::new(
        "warren-offspring",
        "Cast Warren Warleader with offspring beside N Ogres",
    ),
    State::new(
        "skyturtle-entry",
        "Return N enchantment creatures beside one Terror and one Setessan Champion",
    ),
    State::new(
        "skyturtle-batch",
        "Return N enchantment creatures beside N Terrors and N Setessan Champions",
    ),
    State::new(
        "precursor-sacrifice",
        "Living Death sacrifices N Ogres alongside Skittering Precursor",
    ),
    State::new(
        "precursor-spawn",
        "N Eldrazi Spawn beside Skittering Precursor fund a spell",
    ),
    State::new(
        "soulherder-exile",
        "Beyond the Quiet exiles N Ogres alongside Soulherder",
    ),
    State::new(
        "voice-pyromancer",
        "Cast a sweeper beside N Young Pyromancers facing N Voices of Resurgence",
    ),
    State::new(
        "frillback-modes",
        "Tranquil Frillback with N Forests and N artifact targets",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    let spell = match name {
        "guide-control" | "guide-hand" => {
            a.hand = vec!["Lightning Helix".into(); n];
            if name == "guide-hand" {
                a.hand
                    .extend(vec!["Simian Spirit Guide".into(); n.div_ceil(4).min(4)]);
            }
            a.add("Mountain", 1);
            a.add("Plains", 1);
            return;
        }
        "terror-single" | "terror-many" => {
            let k = if name == "terror-single" { 1 } else { n };
            b.add("Terror of the Peaks", k);
            b.add("Gray Ogre", 2 * n - k);
            "Lightning Bolt"
        }
        "terror-bolt" | "terror-trail" => {
            b.add("Terror of the Peaks", n.div_ceil(4).min(4));
            b.add("Gray Ogre", n);
            if name == "terror-bolt" {
                "Lightning Bolt"
            } else {
                "Arc Trail"
            }
        }
        "warren-attack" => return a.add("Warren Warleader", n),
        "warren-offspring" => {
            a.add("Gray Ogre", n);
            "Warren Warleader"
        }
        "skyturtle-entry" | "skyturtle-batch" => {
            let sources = if name == "skyturtle-entry" { 1 } else { n };
            a.add("Terror of the Peaks", sources);
            a.add("Setessan Champion", sources);
            a.graveyard = vec!["Colossal Skyturtle".into(); n];
            "Rise of the Dark Realms"
        }
        "precursor-sacrifice" => {
            a.add("Skittering Precursor", 1);
            a.add("Gray Ogre", n);
            "Living Death"
        }
        "precursor-spawn" => {
            a.add("Skittering Precursor", 1);
            a.tokens = vec!["token.eldrazi_spawn".into(); n];
            "Howling Mine"
        }
        "soulherder-exile" => {
            a.add("Soulherder", 1);
            a.add("Gray Ogre", n);
            "Beyond the Quiet"
        }
        "voice-pyromancer" => {
            a.add("Young Pyromancer", n);
            b.add("Voice of Resurgence", n);
            "Wrath of God"
        }
        "frillback-modes" => {
            a.add("Forest", n);
            b.add("Howling Mine", n);
            "Tranquil Frillback"
        }
        _ => unreachable!(),
    };
    a.hand.push(spell.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let game = env.fixture_game_mut();
    game.mana_payment[0] = ManaPayment::Auto;
    let p = &mut game.state.players[0];
    let pool = match r.state.as_str() {
        "terror-bolt" | "terror-single" | "terror-many" => {
            p.life = 2;
            "R"
        }
        "terror-trail" => {
            p.life = 3;
            "1R"
        }
        "warren-offspring" => "4WW",
        "skyturtle-entry" | "skyturtle-batch" => "7BB",
        "precursor-sacrifice" => "3BB",
        "soulherder-exile" => "3WW",
        "voice-pyromancer" => "2WW",
        "frillback-modes" => "2G",
        _ => return,
    };
    p.mana_pool.add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "guide-control" | "guide-hand" | "precursor-spawn" => {}
        "terror-bolt" | "terror-trail" | "terror-single" | "terror-many" => {
            let targets = advance_to(follow(root, &[("cast", 0)]), ActionSpaceKind::ChooseTarget);
            rows.push(("targets".into(), targets));
        }
        "warren-attack" => {
            let mut e = combat(root, false).unwrap();
            for _ in 1..r.size {
                e = follow(&e, &[("attack", 0)]);
            }
            rows.push(("last-attack".into(), e.fork().unwrap()));
            let mut modes = advance_to(follow(&e, &[("attack", 0)]), ActionSpaceKind::Modal);
            // Choose the mode of the topmost trigger last.
            for _ in 1..r.size {
                choose(&mut modes, |a| {
                    matches!(a, Action::ChooseMode { mode: 0, .. })
                });
                modes = advance_to(modes, ActionSpaceKind::Modal);
            }
            rows.push(("modes".into(), modes.fork().unwrap()));
            for (mode, label) in [(0, "resolution-rabbit"), (1, "resolution-anthem")] {
                let mut e = modes.fork().unwrap();
                choose(
                    &mut e,
                    |a| matches!(a, Action::ChooseMode { mode: m, .. } if *m == mode),
                );
                let resolve = until(e, label, |e| {
                    e.action_space_kind() == Some(ActionSpaceKind::Priority)
                        && e.fixture_game_mut().state.priority.consecutive_passes == 1
                });
                rows.push((label.into(), resolve));
            }
        }
        "frillback-modes" => {
            let spell = before_resolution(follow(root, &[("cast", 0)]), false);
            let trigger = before_resolution(follow(&spell, &[("resolve", 0)]), false);
            let mut payment = follow(&trigger, &[("resolve", 0)]);
            rows.push(("resolution-trigger".into(), trigger));
            rows.push(("payment".into(), payment.fork().unwrap()));
            choose(&mut payment, |a| {
                matches!(a, Action::ChooseMode { mode: 2, .. })
            });
            rows.push(("modes".into(), payment.fork().unwrap()));
            choose(&mut payment, |a| {
                matches!(a, Action::ChooseMode { mode: 0, .. })
            });
            rows.push((
                "targets".into(),
                advance_to(payment, ActionSpaceKind::ChooseTarget),
            ));
        }
        "warren-offspring" => {
            let mut cast = follow(root, &[("cast", 0)]);
            choose(&mut cast, |a| matches!(a, Action::PayCost { .. }));
            let spell = before_resolution(cast, false);
            rows.push((
                "resolution-trigger".into(),
                before_resolution(follow(&spell, &[("resolve", 0)]), false),
            ));
        }
        "voice-pyromancer" => {
            let wipe = until(follow(root, &[("cast", 0)]), "sweeper", |e| {
                if e.action_space_kind() != Some(ActionSpaceKind::Priority) {
                    return false;
                }
                let g = e.fixture_game_mut();
                g.state.stack_objects.len() == 1 && g.state.priority.consecutive_passes == 1
            });
            rows.push(("resolution-wipe".into(), wipe));
        }
        _ => rows.push((
            "resolution".into(),
            before_resolution(follow(root, &[("cast", 0)]), false),
        )),
    }
    rows
}
