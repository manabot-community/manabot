use super::{
    before_resolution, follow,
    msh::{choose, permanent},
    settle, Action, CounterKind, Env, PlayerId, Recipe, Seat, State, Target, ZoneType,
};
use managym::{flow::zones::TransformCause, state::mana::Mana};

const GRIST: &str = "Grist, the Hunger Tide";
const FABLE: &str = "Fable of the Mirror-Breaker";
const KITTEN: &str = "Displacer Kitten";
const BOLT: &str = "Lightning Bolt";

pub(super) const STATES: &[State] = &[
    State::new("grist-chain", "Grist mills N Insects then a land"),
    State::new("sunfall-wide", "Sunfall exiles N creatures and incubates"),
    State::new("veil-piles", "Liliana splits N permanents into two piles"),
    State::new(
        "etali-lands",
        "Etali exiles N lands and a creature per library",
    ),
    State::new(
        "oculus-cost",
        "Oculus beside N manifests with N + 6 graveyard cards",
    ),
    State::new("wrenn-retrace", "Wrenn emblem with N Bolts and four lands"),
    State::new(
        "reflection-copies",
        "N Reflections copy Displacer Kitten beside Saheeli",
    ),
    State::new("walker-locks", "Narset, Tamiyo and Teferi facing N spells"),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.hand.push(BOLT.into());
    match name {
        "grist-chain" => {
            a.add(GRIST, 1);
            a.library_top = vec![GRIST.into(); n];
        }
        "sunfall-wide" => {
            a.hand.push("Sunfall".into());
            b.add("Gray Ogre", n);
        }
        "veil-piles" => {
            a.add("Liliana of the Veil", 1);
            b.add("Gray Ogre", n);
        }
        "etali-lands" => {
            a.hand.push("Etali, Primal Conqueror".into());
            for seat in [a, b] {
                seat.library_top.push("Gray Ogre".into());
                seat.library_top.extend(vec!["Forest".into(); n]);
            }
        }
        "oculus-cost" => {
            a.hand.push("Abhorrent Oculus".into());
            // Distinct payment choices survive interchangeable-card grouping.
            a.graveyard = super::GRAVEYARD
                .iter()
                .chain(super::CASCADE)
                .chain(super::CASCADE_ENGINES)
                .chain(&["Mountain", "Swamp", "Plains", "Sol Ring"])
                .cycle()
                .take(n + 6)
                .map(|s| s.to_string())
                .collect();
            a.manifests = n;
        }
        "wrenn-retrace" => {
            a.add("Wrenn and Six", 1);
            a.graveyard = vec![BOLT.into(); n];
            a.hand = vec!["Mountain".into(); 4];
        }
        "reflection-copies" => {
            a.add(FABLE, n);
            a.add(KITTEN, 1);
            a.add("Saheeli, Sublime Artificer", 1);
            a.hand.push("Sol Ring".into());
        }
        "walker-locks" => {
            for walker in [
                "Narset, Parter of Veils",
                "Tamiyo, Collector of Tales",
                "Teferi, Time Raveler",
            ] {
                b.add(walker, 1);
            }
            a.add("Liliana of the Veil", 1);
            a.hand = vec![BOLT.into(); n];
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.state.players[1].mana_pool.add(&Mana::parse("R"), None);
    let mana = match r.state.as_str() {
        "sunfall-wide" => "3WW".into(),
        "etali-lands" => "5RR".into(),
        "oculus-cost" => "2U".into(),
        "reflection-copies" => {
            let ids: Vec<_> = g
                .state
                .permanents
                .iter()
                .flatten()
                .filter(|p| g.state[p.object].name == FABLE)
                .map(|p| g.state.permanent_of(p.object).unwrap())
                .collect();
            for id in ids {
                g.transform_permanent(id, TransformCause::Instruction);
            }
            let saheeli = g.state.permanents.iter_mut().flatten().last().unwrap();
            saheeli.change_counters(CounterKind::Loyalty, 5);
            format!("{}R", r.size)
        }
        "walker-locks" => {
            for p in g.state.permanents.iter_mut().flatten() {
                p.change_counters(CounterKind::Loyalty, 5);
            }
            "R".into()
        }
        _ => {
            let walker = g.state.permanents.iter_mut().flatten().next().unwrap();
            walker.change_counters(CounterKind::Loyalty, 9);
            "R".into()
        }
    };
    g.state.players[0].mana_pool.add(&Mana::parse(&mana), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    let mut e = root.fork().unwrap();
    match r.state.as_str() {
        "oculus-cost" => {
            rows.push(("payment".into(), follow(root, &[("cast", 0)])));
            return rows;
        }
        "sunfall-wide" | "etali-lands" => {
            e = before_resolution(follow(root, &[("cast", 0)]), false);
            if r.state == "etali-lands" {
                e = before_resolution(follow(&e, &[("resolve", 0)]), false);
            }
        }
        "reflection-copies" => {
            let kitten = permanent(&mut e, KITTEN);
            for i in 0..r.size {
                e = follow(&e, &[("activate", 0)]);
                choose(
                    &mut e,
                    |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == kitten),
                );
                e = before_resolution(e, false);
                if i + 1 < r.size {
                    e = settle(e);
                }
            }
        }
        _ => {
            let index = if matches!(r.state.as_str(), "grist-chain" | "walker-locks") {
                0
            } else {
                2
            };
            choose(
                &mut e,
                |a| matches!(a, Action::ActivateAbility { ability_index, .. } if *ability_index == index),
            );
            if r.state == "veil-piles" {
                choose(&mut e, |a| {
                    matches!(
                        a,
                        Action::ChooseTarget {
                            target: Target::Player(PlayerId(1)),
                            ..
                        }
                    )
                });
            }
            e = before_resolution(e, false);
        }
    }
    rows.push(("resolution".into(), e.fork().unwrap()));
    match r.state.as_str() {
        "veil-piles" => {
            e = follow(&e, &[("resolve", 0)]);
            rows.push(("partition".into(), e.fork().unwrap()));
            for i in 0..r.size {
                e = follow(&e, &[("choice", i % 2)]);
            }
            rows.push(("sacrifice".into(), e));
        }
        "walker-locks" => rows.push(("discard".into(), follow(&e, &[("resolve", 0)]))),
        "reflection-copies" => {
            let settled = settle(e);
            let triggers = follow(&settled, &[("cast", 0)]);
            rows.push(("settled".into(), settled));
            rows.push(("blink-triggers".into(), triggers));
        }
        "etali-lands" => rows.push(("free-cast".into(), follow(&e, &[("resolve", 0)]))),
        _ => {
            e = settle(e);
            if r.state == "grist-chain" {
                assert_eq!(
                    e.fixture_game_mut()
                        .state
                        .zones
                        .zone_objects(ZoneType::Graveyard, PlayerId(0))
                        .len(),
                    r.size + 1
                );
            }
            rows.push(("settled".into(), e));
        }
    }
    rows
}
