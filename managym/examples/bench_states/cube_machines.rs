use super::{
    actions, before_resolution, fin::activate, follow, msh::choose, until, Action, CounterKind,
    Env, Recipe, Seat, State, StepKind,
};
use managym::state::{
    mana::Mana,
    player::{ManaFloats, ManaPayment},
};

pub(super) const STATES: &[State] = &[
    State::new("rodney-squad", "Roadkill Rodney with N Squad payments"),
    State::new(
        "rodney-damage",
        "N+1 unblocked Roadkill Rodneys make Mutagens",
    ),
    State::new(
        "orb-untap",
        "Winter Orb over N tapped lands including a stunned land and Dryad Arbor",
    ),
    State::new(
        "titan-lands",
        "Sundering Titan chooses among N overlapping typed lands",
    ),
    State::new(
        "overseer-team",
        "Steel Overseer among N artifact creatures, Voltaic Key and four Talismans",
    ),
    State::new(
        "doll-spiders",
        "Twitching Doll with N nest counters among N artifact creatures and mana rocks",
    ),
    State::new("pilot-crew", "N Pilots crew Shorikai, Genesis Engine"),
    State::new(
        "relic-graves",
        "Relic of Progenitus targets one graveyard or empties both with N cards each",
    ),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let s = &mut seats[0];
    match name {
        "rodney-squad" => s.hand.push("Roadkill Rodney".into()),
        "rodney-damage" => {
            s.add("Roadkill Rodney", n + 1);
            s.add("Mountain", 1);
            s.hand.push("Lightning Bolt".into());
        }
        "orb-untap" => {
            s.add("Winter Orb", 1);
            s.add("Mountain", 1);
            s.hand.push("Lightning Bolt".into());
            seats[1].cycle(&["Dryad Arbor", "Tundra", "Forest", "Island", "Bayou"], n);
            return;
        }
        "titan-lands" => {
            s.hand.push("Sundering Titan".into());
            s.cycle(
                &[
                    "Zagoth Triome",
                    "Raugrin Triome",
                    "Bayou",
                    "Plateau",
                    "Tundra",
                    "Savannah",
                    "Taiga",
                    "Badlands",
                ],
                n,
            );
        }
        "overseer-team" | "doll-spiders" => {
            let mut engines = ["Steel Overseer", "Twitching Doll"];
            if name == "doll-spiders" {
                engines.reverse();
            }
            s.cycle(&engines, 2);
            s.add("Roadkill Rodney", n.saturating_sub(2));
            for card in [
                "Voltaic Key",
                "Talisman of Hierarchy",
                "Talisman of Impulse",
                "Talisman of Resilience",
                "Talisman of Unity",
            ] {
                s.add(card, 1);
            }
        }
        "pilot-crew" => {
            s.add("Shorikai, Genesis Engine", 1);
            s.cycle(&["token.pilot_1_1_c_crew"], n);
            return;
        }
        "relic-graves" => {
            s.add("Relic of Progenitus", 1);
            for seat in seats.iter_mut() {
                seat.fill_graveyard(n);
            }
        }
        _ => unreachable!(),
    }
    seats[1].add("Mountain", 1);
    seats[1].hand.push("Lightning Bolt".into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let mana = match r.state.as_str() {
        "rodney-squad" => 2 + 3 * r.size,
        "rodney-damage" => {
            g.state.players[1].life = 200;
            return;
        }
        "orb-untap" | "titan-lands" => {
            let orb = r.state == "orb-untap";
            let ids = g
                .state
                .zones
                .battlefield_objects(super::PlayerId(usize::from(orb)))
                .to_vec();
            for (i, id) in ids.into_iter().enumerate() {
                let id = g.lookup_current_permanent(id).unwrap();
                let p = g.state.permanents[id].as_mut().unwrap();
                p.tapped = orb;
                p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
                if orb && i == 1 {
                    p.change_counters(CounterKind::Stun, 1);
                }
            }
            if orb {
                return;
            }
            8
        }
        "doll-spiders" => {
            g.mana_floats[0] = ManaFloats::All;
            let doll = g.state.zones.battlefield_objects(super::PlayerId(0))[0];
            let id = g.lookup_current_permanent(doll).unwrap();
            g.state.permanents[id]
                .as_mut()
                .unwrap()
                .change_counters(CounterKind::Nest, r.size as i32);
            return;
        }
        "relic-graves" => 1,
        _ => return,
    };
    g.state.players[0]
        .mana_pool
        .add(&Mana::parse(&"C".repeat(mana)), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "rodney-squad" | "titan-lands" => {
            let mut cast = follow(root, &[("cast", 0)]);
            if r.state == "rodney-squad" {
                choose(
                    &mut cast,
                    |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == r.size),
                );
            }
            let spell = before_resolution(cast, false);
            let trigger = before_resolution(follow(&spell, &[("resolve", 0)]), false);
            rows.push(("resolution-entry".into(), spell));
            if r.state == "titan-lands" {
                rows.push(("resolve-batch".into(), trigger.fork().unwrap()));
            }
            rows.push(("resolution-trigger".into(), trigger));
        }
        "rodney-damage" => {
            let mut e = root.fork().unwrap();
            for _ in 0..=r.size {
                e = until(e, "attack", |e| super::first_action(e, "attack").is_some());
                e = follow(&e, &[("attack", 0)]);
            }
            let damage = until(e, "unblocked damage", |e| {
                let state = &e.fixture_game_mut().state;
                state.turn.current_step_kind() == StepKind::DeclareBlockers
                    && state.priority.consecutive_passes == 1
            });
            let order = follow(&damage, &[("damage", 0)]);
            let mut stack = until(order.fork().unwrap(), "Mutagen triggers", |e| {
                e.action_space_kind() == Some(super::ActionSpaceKind::Priority)
            });
            assert_eq!(
                stack.fixture_game_mut().state.stack_objects.len(),
                r.size + 1
            );
            rows.push(("order".into(), order));
            rows.push(("resolve-batch".into(), stack));
            rows.push(("damage".into(), damage));
        }
        "orb-untap" => {
            let end = until(root.fork().unwrap(), "end", |e| {
                e.fixture_game_mut().state.turn.current_step_kind() == StepKind::End
            });
            let mut pick = follow(&end, &[("resolve", 0)]);
            assert!(actions(&mut pick)
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. })));
            rows.push(("before-expiry".into(), end));
            rows.push(("untap".into(), pick));
        }
        "overseer-team" | "doll-spiders" => {
            let activated = if r.state == "doll-spiders" {
                // Float a color through the Doll's mana ability, then spend it on Key.
                let mut mana = activate(root, "Twitching Doll", 0);
                rows.push(("color".into(), mana.fork().unwrap()));
                mana.step(0).unwrap();
                let key = activate(&mana, "Voltaic Key", 0);
                rows.push(("resolution-trigger".into(), before_resolution(key, false)));
                activate(root, "Twitching Doll", 1)
            } else {
                activate(root, "Steel Overseer", 0)
            };
            rows.push(("resolution".into(), before_resolution(activated, false)));
            rows.push(("key".into(), activate(root, "Voltaic Key", 0)));
        }
        "relic-graves" => {
            let targeted = before_resolution(follow(root, &[("activate", 0)]), false);
            rows.push(("graveyard".into(), follow(&targeted, &[("resolve", 0)])));
            rows.push((
                "resolution".into(),
                before_resolution(follow(root, &[("activate", 1)]), false),
            ));
        }
        "pilot-crew" => rows.push(("crew".into(), follow(root, &[("activate", 0)]))),
        _ => unreachable!(),
    }
    rows
}
