use super::{
    actions, advance_to, before_resolution, fin_history::unblocked_damage, first_action, follow,
    until, Action, ActionSpaceKind, CounterKind, Env, Recipe, Seat, State, StepKind,
};
use managym::state::{mana::Mana, permanent::ValueChoice, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "city-rabbits",
        "Three Tree City funds Hill Giant with N Rabbits",
    ),
    State::sized(
        "city-no-rabbits",
        "Three Tree City cannot fund Hill Giant with no Rabbits",
        &[1],
    ),
    State::new(
        "lilypad-rats",
        "Vren creates N Rats and enables Lilypad Village",
    ),
    State::new(
        "festival-spells",
        "Festival of Embers grants graveyard casts to N spells",
    ),
    State::new(
        "tumbler-tokens",
        "Tangle Tumbler taps two of N identical tokens",
    ),
    State::new(
        "tumbler-distinct",
        "Tangle Tumbler taps two of N distinguishable tokens",
    ),
    State::new(
        "gossip-hits",
        "Level three Gossip's Talent sees N unblocked attackers",
    ),
    State::new(
        "pantry-counters",
        "Abandoned Air Temple triggers Stocking the Pantry N times",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    a.hand.push("Plains".into());
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "city-rabbits" | "city-no-rabbits" => {
            a.add("Three Tree City", 1);
            a.add("Mountain", 2);
            if name == "city-rabbits" {
                a.add("Brave-Kin Duo", n);
            }
            a.hand.push("Hill Giant".into());
        }
        "lilypad-rats" => {
            a.add("Lilypad Village", 1);
            a.add("Island", 1);
            a.add("Vren, the Relentless", 1);
        }
        "festival-spells" => {
            a.add("Festival of Embers", 1);
            a.graveyard = [
                "Opt",
                "Crash Through",
                "Consider",
                "Shock",
                "Brainstorm",
                "Lightning Bolt",
                "Ponder",
                "Chain Lightning",
                "Preordain",
                "Burst Lightning",
                "Sleight of Hand",
                "Chart a Course",
                "Divination",
                "Ancestral Recall",
                "Time Walk",
                "Faithless Looting",
            ]
            .into_iter()
            .cycle()
            .take(n)
            .map(String::from)
            .collect();
        }
        "tumbler-tokens" | "tumbler-distinct" => {
            a.add("Tangle Tumbler", 1);
            a.cycle(&["token.squirrel_1_1_g"], n);
        }
        "gossip-hits" => {
            a.add("Gossip's Talent", 1);
            a.add("Hill Giant", n);
        }
        "pantry-counters" => {
            a.add("Stocking the Pantry", 1);
            a.add("Abandoned Air Temple", 1);
            a.add("Gray Ogre", n);
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, e: &mut Env) {
    let g = e.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let s = &mut *g.state;
    match r.state.as_str() {
        "lilypad-rats" => s.turn.history[1].creatures_exiled = r.size as u16,
        "festival-spells" => s.players[0].mana_pool.add(&Mana::parse("UUURRR"), None),
        "pantry-counters" => s.players[0].mana_pool.add(&Mana::parse("WWWW"), None),
        "gossip-hits" => s.players[1].life = 500,
        _ => {}
    }
    for (i, p) in s.permanents.iter_mut().flatten().enumerate() {
        match s.objects[p.object.slot()].name.as_str() {
            "Three Tree City" => p.chosen = Some(ValueChoice::CreatureType("Rabbit".into()).into()),
            "Gossip's Talent" => {
                p.set_class_level(3);
            }
            _ if r.state == "tumbler-distinct" => {
                p.change_counters(CounterKind::Quest, i as i32 + 1);
            }
            _ => {}
        }
    }
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "city-rabbits" | "city-no-rabbits" => assert_eq!(
            first_action(&mut e, "cast").is_some(),
            r.state == "city-rabbits" && r.size >= 4
        ),
        "festival-spells" => assert!(
            actions(&mut e)
                .iter()
                .filter(|a| matches!(a, Action::CastSpell { .. }))
                .count()
                >= r.size
        ),
        "tumbler-tokens" | "tumbler-distinct" => {
            points.push(("payment".into(), follow(root, &[("activate", 0)])))
        }
        "lilypad-rats" => {
            let end = until(e, "Vren trigger", |e| {
                e.fixture_game_mut().state.turn.current_step_kind() == StepKind::End
            });
            let trigger = before_resolution(end, false);
            let mut rats = follow(&trigger, &[("resolve", 0)]);
            assert!(first_action(&mut rats, "activate").is_some());
            points.push(("resolution-trigger".into(), trigger));
            points.push(("rats".into(), rats));
        }
        "pantry-counters" => {
            let cast = before_resolution(follow(root, &[("activate", 0)]), false);
            points.push((
                "order".into(),
                advance_to(cast.fork().unwrap(), ActionSpaceKind::OrderTriggers),
            ));
            points.push(("resolution".into(), cast));
        }
        "gossip-hits" => {
            let damage = unblocked_damage(root);
            let order = follow(&damage, &[("damage", 0)]);
            assert_eq!(
                order.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            assert_eq!(order.action_count().unwrap(), r.size);
            points.push(("damage".into(), damage));
            points.push(("order".into(), order));
        }
        _ => unreachable!(),
    }
    points
}
