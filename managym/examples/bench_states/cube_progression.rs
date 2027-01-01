use super::{
    actions, follow, settle, until, Action, ActionSpaceKind, CounterKind, Env, Recipe, Seat, State,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "ob-casualty",
        "Cast Ob Nixilis with N sacrifices up to power N",
    ),
    State::new(
        "comet-roll",
        "Roll six N times then choose a creature among N Squirrels",
    ),
    State::new(
        "innkeeper-lore",
        "Resolve The Huntsman's Redemption under N level-three Innkeeper's Talents",
    ),
    State::new(
        "mog-copies",
        "Chapter II copies one of N tokens beside level-two Caretaker's Talent",
    ),
    State::new(
        "chandra-loyalty",
        "Chandra at N loyalty with N potential creature targets",
    ),
    State::new(
        "wanderer-survivors",
        "The Eternal Wanderer's -4 with N creatures per player",
    ),
    State::new(
        "valefor-return",
        "Valefor chapter I with N creatures per player",
    ),
    State::new(
        "esper-graves",
        "Esper Valigarmanda chapter I with N instants per graveyard",
    ),
    State::new(
        "yojimbo-attacks",
        "N attackers facing Yojimbo and The Akroan War chapter II and a planeswalker",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "ob-casualty" => {
            a.cycle(&["token.squirrel_1_1_g"], n);
            a.hand.push("Ob Nixilis, the Adversary".into());
        }
        "comet-roll" => {
            a.add("Comet, Stellar Pup", 1);
            a.cycle(&["token.squirrel_1_1_g"], n);
        }
        "innkeeper-lore" => {
            a.add("Innkeeper's Talent", n);
            a.hand.push("The Huntsman's Redemption".into());
        }
        "mog-copies" => {
            a.add("Summon: Good King Mog XII", 1);
            a.add("Caretaker's Talent", 1);
            a.cycle(&["token.moogle"], n);
            a.add("Mountain", 1);
            a.hand.push("Crash Through".into());
        }
        "chandra-loyalty" => {
            a.add("Chandra, Hope's Beacon", 1);
            b.add("Gray Ogre", n);
            a.hand.push("Crash Through".into());
            a.library_top = vec!["Lightning Bolt".into(); 5];
        }
        "wanderer-survivors" | "valefor-return" => {
            if name == "wanderer-survivors" {
                a.add("The Eternal Wanderer", 1);
            } else {
                a.hand.push("Summon: Valefor".into());
            }
            a.add("Gray Ogre", n);
            b.add("Gray Ogre", n);
        }
        "esper-graves" => {
            a.hand.push("Summon: Esper Valigarmanda".into());
            for s in [a, b] {
                s.graveyard = super::hob::distinct_cards(n, |c| c.types.is_instant());
            }
        }
        "yojimbo-attacks" => {
            a.add("Summon: Yojimbo", 1);
            a.add("The Akroan War", 1);
            a.add("Garruk Wildspeaker", 1);
            b.add("Gray Ogre", n);
            b.add("Forest", 1);
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let state = &mut *g.state;
    let pool = match r.state.as_str() {
        "ob-casualty" => "BRR",
        "innkeeper-lore" => "GGG",
        "valefor-return" => "UUUUU",
        "esper-graves" => "RRRR",
        "chandra-loyalty" => "R",
        _ => "",
    };
    if !pool.is_empty() {
        state.players[0].mana_pool.add(&Mana::parse(pool), None);
    }
    for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
        match state.objects[p.object.slot()].name.as_str() {
            "Squirrel Token" | "Moogle Token" | "Gray Ogre" => {
                p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
            }
            "Innkeeper's Talent" => {
                p.set_class_level(3);
            }
            "Caretaker's Talent" => {
                p.set_class_level(2);
            }
            "Summon: Good King Mog XII" | "Summon: Yojimbo" | "The Akroan War" => {
                p.change_counters(CounterKind::Lore, 1);
            }
            "Comet, Stellar Pup" | "The Eternal Wanderer" | "Garruk Wildspeaker" => {
                p.change_counters(CounterKind::Loyalty, 5);
            }
            "Chandra, Hope's Beacon" => {
                p.change_counters(CounterKind::Loyalty, r.size as i32);
            }
            _ => {}
        }
    }
}

fn last_pass(env: Env) -> Env {
    until(env, "resolution", |e| {
        let g = e.fixture_game_mut();
        !g.state.stack_objects.is_empty()
            && g.state.priority.consecutive_passes == 1
            && e.action_space_kind() == Some(ActionSpaceKind::Priority)
    })
}
pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    let mut add = |label: &str, e: &Env| {
        if matches!(
            label,
            "sacrifice" | "creature" | "token" | "first" | "second"
        ) {
            assert_eq!(e.action_space_kind(), Some(ActionSpaceKind::LookAndSelect));
            assert_eq!(e.action_count().unwrap(), r.size);
        }
        rows.push((label.into(), e.fork().unwrap()))
    };
    let activate = |e: &Env, i| follow(e, &[("activate", i)]);
    let cast = |e: &Env| follow(e, &[("cast", 0)]);
    let pass = |e: &Env| follow(e, &[("resolve", 0)]);
    let choose = |e: &Env| follow(e, &[("choice", 0)]);
    match r.state.as_str() {
        "ob-casualty" => {
            let mut cost = cast(root);
            add("casualty", &cost);
            let index = actions(&mut cost)
                .iter()
                .position(|a| matches!(a, Action::PayCost { .. }))
                .unwrap();
            cost.step(index as i64).unwrap();
            let x = cost;
            add("x", &x);
            let payment = follow(&x, &[("choice", 1)]);
            add("sacrifice", &payment);
            add("resolution-trigger", &last_pass(payment));
        }
        "comet-roll" => {
            // The first d6 for seed 4 is six, and for seed 0 it is four.
            let mut e = root.fork().unwrap();
            for _ in 0..r.size {
                e.fixture_game_mut().reseed(4);
                e = settle(activate(&e, 0));
            }
            e.fixture_game_mut().reseed(0);
            add("extra", &e);
            let roll = last_pass(activate(&e, 0));
            add("resolution", &roll);
            let targets = choose(&pass(&roll));
            add("creature", &targets);
        }
        "innkeeper-lore" => {
            let entry = last_pass(cast(root));
            add("resolution-entry", &entry);
            let order = pass(&entry);
            add("order", &order);
            add("resolution-trigger", &last_pass(order));
        }
        "mog-copies" | "yojimbo-attacks" => {
            // Token setup can put a Caretaker trigger on the stack before chapter II.
            let chapter = until(root.fork().unwrap(), "chapter II", |e| {
                e.fixture_game_mut()
                    .state
                    .permanents
                    .iter()
                    .flatten()
                    .any(|p| p.counter_count(CounterKind::Lore) == 2)
                    && !e.fixture_game_mut().state.stack_objects.is_empty()
            });
            let active = settle(chapter);
            if r.state == "mog-copies" {
                let trigger = last_pass(cast(&active));
                add("resolution-trigger", &trigger);
                let tokens = pass(&trigger);
                add("token", &tokens);
            } else {
                let attackers = until(active, "attacks", |e| {
                    e.current_agent_index() == Some(1)
                        && e.action_space_kind() == Some(ActionSpaceKind::DeclareAttacker)
                });
                add("attackers", &attackers);
            }
        }
        "chandra-loyalty" => {
            add("colors", &pass(&last_pass(activate(root, 0))));
            add("grant", &settle(activate(root, 1)));
            let x = activate(root, 2);
            add("x", &x);
            add("targets", &choose(&x));
            add("resolution-trigger", &last_pass(cast(root)));
        }
        _ => {
            let trigger = if r.state == "wanderer-survivors" {
                activate(root, 2)
            } else {
                pass(&last_pass(cast(root)))
            };
            let resolution = last_pass(trigger);
            add("resolution", &resolution);
            let first = pass(&resolution);
            add("first", &first);
            if r.state != "valefor-return" {
                add("second", &choose(&first));
            }
        }
    }
    rows
}
