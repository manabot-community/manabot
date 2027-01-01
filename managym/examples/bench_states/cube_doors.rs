use super::{
    actions, before_resolution, combat, follow, msh::choose, settle, Action, CounterKind, Env,
    Recipe, Seat, State,
};
use managym::state::{
    card::SpellProfile,
    mana::{Mana, ManaExpiry},
    permanent::Designation,
    player::ManaPayment,
};

const ROOM: &str = "Spiked Corridor // Torture Pit";
const BIRGI: &str = "Birgi, God of Storytelling";
const BOLT: &str = "Lightning Bolt";

pub(super) const STATES: &[State] = &[
    State::new(
        "locked-rooms",
        "N Rooms with both doors locked and mana for either door",
    ),
    State::new(
        "siege-targets",
        "N attackers facing N Sieges and a planeswalker",
    ),
    State::new(
        "harnfel-grants",
        "N Harnfel discards with Birgi and both red mana durations",
    ),
    State::new(
        "tibalt-grants",
        "Tibalt exiles N split cards per graveyard with his emblem",
    ),
    State::sized(
        "corridor-devils",
        "Day of Judgment kills 3N Devils beside Torture Pit",
        &[2, 4, 8],
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.hand.push(BOLT.into());
    match name {
        "locked-rooms" => a.cycle(&[ROOM, "Unholy Annex // Ritual Chamber"], n),
        "siege-targets" => {
            a.add("Invasion of Gobakhan", n);
            a.add("Gray Ogre", n);
            b.add("Liliana of the Veil", 1);
        }
        "harnfel-grants" => {
            a.add(BIRGI, 1);
            a.hand.push(BIRGI.into());
            a.hand.extend(vec!["Forest".into(); n]);
            a.library_top = vec![BOLT.into(); 2 * n];
        }
        "tibalt-grants" => {
            a.hand.push("Valki, God of Lies".into());
            a.graveyard = vec!["Fire // Ice".into(); n];
            b.graveyard = a.graveyard.clone();
        }
        "corridor-devils" => {
            a.add(ROOM, 1);
            a.cycle(&["token.devil_1_1_r_dies_damage"], 3 * n);
            a.hand.push("Day of Judgment".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    g.state.players[1].mana_pool.add(&Mana::parse("R"), None);
    let mana = match r.state.as_str() {
        "locked-rooms" => "BBBBBRRRRR",
        "siege-targets" => {
            for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
                if i < r.size {
                    p.change_counters(CounterKind::Defense, 3);
                }
                if p.controller.0 == 1 {
                    p.change_counters(CounterKind::Loyalty, 3);
                }
            }
            return;
        }
        "harnfel-grants" => {
            // Seed the mana retained from N earlier Birgi triggers.
            g.state.players[0].mana_pool.add(
                &Mana::parse(&"R".repeat(r.size)).with_expiry(ManaExpiry::EndOfTurn),
                None,
            );
            "RRRRRRRRRR"
        }
        "tibalt-grants" => "5BRWWWW",
        "corridor-devils" => {
            g.state
                .permanents
                .iter_mut()
                .flatten()
                .next()
                .unwrap()
                .set_designation(Designation::RightDoorUnlocked, true);
            "2WW"
        }
        _ => unreachable!(),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(mana), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    let mut rows = vec![];
    match r.state.as_str() {
        "locked-rooms" => assert_eq!(
            actions(&mut e)
                .iter()
                .filter(|a| matches!(a, Action::UnlockDoor { .. }))
                .count(),
            2 * r.size
        ),
        "siege-targets" => {
            let mut attack = combat(root, false).unwrap();
            // Player, planeswalker, N Sieges, and declining to attack.
            assert_eq!(actions(&mut attack).len(), r.size + 3);
            return vec![("attack".into(), attack)];
        }
        "corridor-devils" => {
            return vec![(
                "resolution-wipe".into(),
                before_resolution(follow(root, &[("cast", 0)]), false),
            )]
        }
        "harnfel-grants" | "tibalt-grants" => {
            choose(&mut e, |a| {
                matches!(
                    a,
                    Action::CastSpell {
                        profile: SpellProfile::BackFace,
                        ..
                    }
                )
            });
            e = settle(e);
            if r.state == "tibalt-grants" {
                e.fixture_game_mut()
                    .state
                    .permanents
                    .iter_mut()
                    .flatten()
                    .next()
                    .unwrap()
                    .change_counters(CounterKind::Loyalty, 8);
                e.scenario_refresh().unwrap();
                choose(&mut e, |a| {
                    matches!(
                        a,
                        Action::ActivateAbility {
                            ability_index: 2,
                            ..
                        }
                    )
                });
                let pass = before_resolution(e, false);
                rows.push(("resolution".into(), pass.fork().unwrap()));
                e = settle(pass);
            } else {
                for _ in 0..r.size {
                    e = settle(follow(&e, &[("activate", 0)]));
                }
            }
            let casts = actions(&mut e)
                .iter()
                .filter(|a| matches!(a, Action::CastSpell { .. }))
                .count();
            if r.state == "tibalt-grants" {
                assert_eq!(casts, 4 * r.size);
            } else {
                assert_eq!(casts, 2 * r.size);
                let pool = &e.fixture_game_mut().state.players[0].mana_pool;
                assert!(pool.expiry_total(ManaExpiry::Step) > 0);
                assert!(pool.expiry_total(ManaExpiry::EndOfTurn) > 0);
            }
        }
        _ => unreachable!(),
    }
    rows.push(("priority".into(), e));
    rows
}
