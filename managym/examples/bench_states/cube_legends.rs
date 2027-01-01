use super::{
    combat, first_action, follow, until, ActionSpaceKind, CounterKind, Env, PlayerId, Recipe, Seat,
    State, StepKind,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new("anim-gnomes", "Anim Pakal creates N attacking Gnomes"),
    State::new("brimaz-attack", "Brimaz attacks alongside N Ogres"),
    State::new("brimaz-block", "Brimaz blocks one of N attacking Ogres"),
    State::new("celes-discard", "Celes enters with N cards left in hand"),
    State::new(
        "celes-counters",
        "Reanimate an Ogre beside Celes and N Ogres",
    ),
    State::new(
        "dragonhawk-exile",
        "Dragonhawk exiles N spells until the next end step",
    ),
    State::sized(
        "niv-pairs",
        "N distinct color pairs among ten revealed cards",
        &[4, 8, 10],
    ),
    State::new(
        "fantastic-copies",
        "Mister Fantastic copies a Kavu trigger twice among N Ogres",
    ),
    State::new(
        "feather-returns",
        "Feather exiles N Giant Growths for return",
    ),
    State::new("kutzil-power", "Kutzil beside N creatures above base power"),
    State::new(
        "lumra-lands",
        "Lumra returns N lands after milling four creatures",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    let spell = match name {
        "anim-gnomes" => return a.add("Anim Pakal, Thousandth Moon", 1),
        "brimaz-block" => {
            b.add("Brimaz, King of Oreskos", 1);
            return a.add("Gray Ogre", n);
        }
        "brimaz-attack" => {
            a.add("Brimaz, King of Oreskos", 1);
            return a.add("Gray Ogre", n);
        }
        "celes-discard" => {
            a.hand = vec!["Gray Ogre".into(); n];
            "Celes, Rune Knight"
        }
        "celes-counters" => {
            a.add("Celes, Rune Knight", 1);
            a.add("Gray Ogre", n);
            a.graveyard.push("Gray Ogre".into());
            "Reanimate"
        }
        "dragonhawk-exile" => {
            a.add("Serra Angel", n - 1);
            a.library_top = vec!["Lightning Bolt".into(); n];
            a.add("Mountain", 1);
            "Dragonhawk, Fate's Tempest"
        }
        "niv-pairs" => {
            a.library_top = [
                "Dovin's Veto",
                "Soul Manipulation",
                "Fight to the Death",
                "Mortify",
                "Terminate",
                "Abrupt Decay",
                "Kitchen Finks",
                "Bloodbraid Elf",
                "Expressive Iteration",
                "Trygon Predator",
            ]
            .into_iter()
            .take(n)
            .map(String::from)
            .collect();
            "Niv-Mizzet Reborn"
        }
        "fantastic-copies" => {
            a.add("Mister Fantastic", 1);
            for land in ["Plains", "Island", "Mountain", "Forest"] {
                a.add(land, 1);
            }
            a.add("Gray Ogre", n);
            "Flametongue Kavu"
        }
        "feather-returns" => {
            a.add("Feather, the Redeemed", 1);
            a.add("Forest", n);
            a.hand = vec!["Giant Growth".into(); n];
            return;
        }
        "kutzil-power" => {
            a.add("Kutzil, Malamet Exemplar", 1);
            return a.add("Gray Ogre", n);
        }
        "lumra-lands" => {
            a.graveyard = vec!["Forest".into(); n];
            a.library_top = vec!["Gray Ogre".into(); 4];
            "Lumra, Bellow of the Woods"
        }
        _ => unreachable!(),
    };
    a.hand.insert(0, spell.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let pool = match r.state.as_str() {
        "anim-gnomes" | "kutzil-power" => {
            for p in g
                .state
                .permanents
                .iter_mut()
                .flatten()
                .filter(|p| p.controller == PlayerId(0))
            {
                p.change_counters(
                    CounterKind::PlusOnePlusOne,
                    if r.state == "anim-gnomes" {
                        r.size as i32 - 1
                    } else {
                        1
                    },
                );
            }
            return;
        }
        "brimaz-attack" | "brimaz-block" | "feather-returns" => return,
        "celes-discard" => "1RWB",
        "celes-counters" => "B",
        "dragonhawk-exile" => "3RR",
        "niv-pairs" => "WUBRG",
        "fantastic-copies" => "3R",
        "lumra-lands" => "4GG",
        _ => unreachable!(),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
}

fn resolution(env: Env) -> Env {
    until(env, "last pass", |e| {
        let g = e.fixture_game_mut();
        !g.state.stack_objects.is_empty()
            && g.state.priority.consecutive_passes == 1
            && e.action_space_kind() == Some(ActionSpaceKind::Priority)
    })
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![];
    let mut env = match r.state.as_str() {
        "kutzil-power" => return vec![("priority".into(), root.fork().unwrap())],
        "brimaz-block" => {
            let block = combat(root, true).unwrap();
            let blocking = follow(&block, &[("block", 0)]);
            rows.push(("block".into(), block));
            resolution(blocking)
        }
        "anim-gnomes" | "brimaz-attack" => {
            let mut attack = combat(root, false).unwrap();
            while let Some(i) = first_action(&mut attack, "attack") {
                attack.step(i as i64).unwrap();
            }
            resolution(attack)
        }
        "feather-returns" => {
            let mut env = root.fork().unwrap();
            for i in 0..r.size {
                let cast = follow(&env, &[("cast", 0)]);
                let trigger = resolution(cast);
                let spell = resolution(follow(&trigger, &[("resolve", 0)]));
                if i + 1 == r.size {
                    rows.push(("resolution".into(), spell.fork().unwrap()));
                }
                env = follow(&spell, &[("resolve", 0)]);
            }
            rows.push((
                "end".into(),
                until(env, "end", |e| {
                    e.fixture_game_mut().state.turn.current_step_kind() == StepKind::End
                }),
            ));
            return rows;
        }
        name => {
            let entry = resolution(follow(root, &[("cast", 0)]));
            rows.push(("resolution-entry".into(), entry.fork().unwrap()));
            let trigger = follow(&entry, &[("resolve", 0)]);
            if name == "fantastic-copies" {
                let activate = until(trigger, "copy ability", |e| {
                    first_action(e, "activate").is_some()
                });
                resolution(follow(&activate, &[("activate", 0)]))
            } else {
                resolution(trigger)
            }
        }
    };
    rows.push(("resolution-trigger".into(), env.fork().unwrap()));
    if matches!(
        r.state.as_str(),
        "niv-pairs" | "celes-discard" | "fantastic-copies" | "dragonhawk-exile"
    ) {
        env = follow(&env, &[("resolve", 0)]);
        if r.state == "dragonhawk-exile" {
            rows.push(("grants".into(), env.fork().unwrap()));
            env = resolution(env);
            rows.push(("resolution".into(), env));
        } else {
            rows.push(("choice".into(), env));
        }
    }
    rows
}
