use super::{
    actions, advance_to, combat, first_action, follow,
    msh::{choose, permanent},
    settle, until, Action, ActionSpaceKind as Kind, CounterKind, Env, Recipe, Seat, State,
    StepKind,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "reeds-combat",
        "N Councils after Crash Through, entering combat and resolving the first copy",
    ),
    State::new(
        "squirrel-order",
        "Chatterfang beside N Squirrels, Quina and Doubling Season as Otharri attacks",
    ),
    State::new("otharri-rebels", "Otharri attacks for N Rebels"),
    State::new(
        "toby-blocks",
        "Toby and N Beasts face N attackers including a Boggart Brute",
    ),
    State::new("gyre-sacrifice", "Ulamog annihilates four of N permanents"),
    State::new(
        "gyre-shuffle",
        "Discard Ulamog to Faithless Looting over N graveyard cards",
    ),
    State::new(
        "satya-walls",
        "Satya makes N Walls of Omens under token doublers, then pays energy",
    ),
    State::new(
        "ring-blocks",
        "Four Samwise temptations among N Ogres, then N blockers on the bearer",
    ),
];
const GYRE: &str = "Ulamog, the Infinite Gyre";
const OTHARRI: &str = "Otharri, Suns' Glory";
pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "reeds-combat" => {
            a.add("Council of Reeds", n);
            a.hand.push("Crash Through".into());
        }
        "squirrel-order" => {
            a.add(OTHARRI, 1);
            a.add("Chatterfang, Squirrel General", 1);
            a.add("Quina, Qu Gourmet", 1);
            a.add("Doubling Season", 1);
            a.add("Bakersbane Duo", n);
            a.add("Swamp", 1);
        }
        "otharri-rebels" => a.add(OTHARRI, 1),
        "toby-blocks" => {
            a.add("Boggart Brute", 1);
            a.add("Gray Ogre", n - 1);
            b.add("Toby, Beastie Befriender", 1);
            b.cycle(&["token.beast_4_4_w_cant_attack_or_block_alone"], n);
        }
        "gyre-sacrifice" => {
            a.add(GYRE, 1);
            b.add("Gray Ogre", n - 1);
        }
        "gyre-shuffle" => {
            a.hand = vec!["Faithless Looting".into(), GYRE.into()];
            a.fill_graveyard(n);
        }
        "satya-walls" => {
            assert!(n.is_power_of_two());
            a.add("Satya, Aetherflux Genius", 1);
            a.add("Wall of Omens", 1);
            a.add("Doubling Season", n.ilog2() as usize);
            a.library_top = vec!["Plains".into(); n];
        }
        "ring-blocks" => {
            a.add("Gray Ogre", n);
            b.add("Llanowar Elves", n);
            a.hand = vec!["Samwise the Stouthearted".into(); 4];
        }
        _ => unreachable!(),
    }
}
pub(super) fn prepare(r: &Recipe, e: &mut Env) {
    let g = e.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    // Keep individual selections distinct even when equivalent offers collapse.
    if matches!(
        r.state.as_str(),
        "ring-blocks" | "gyre-sacrifice" | "squirrel-order"
    ) {
        for (i, permanent) in g.state.permanents.iter_mut().flatten().enumerate() {
            let kind = if r.state == "ring-blocks" && i < r.size {
                CounterKind::PlusOnePlusOne
            } else {
                CounterKind::Quest
            };
            permanent.change_counters(kind, i as i32);
        }
    }
    let p = &mut g.state.players[0];
    match r.state.as_str() {
        "otharri-rebels" => {
            p.counters
                .change(CounterKind::Experience, r.size as i32 - 1);
        }
        "satya-walls" => {
            p.counters.change(CounterKind::Energy, 2 * r.size as i32);
        }
        "ring-blocks" => p.mana_pool.add(&Mana::parse("WWWWWWWW"), None),
        "gyre-shuffle" | "reeds-combat" => p.mana_pool.add(&Mana::parse("R"), None),
        _ => {}
    }
}
fn attack(mut e: Env, name: &str) -> Env {
    let id = permanent(&mut e, name);
    let attacks = |a: &Action| matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == id);
    e = until(e, name, |e| actions(e).iter().any(attacks));
    choose(&mut e, attacks);
    e
}

fn resolution(e: Env) -> Env {
    until(e, "trigger resolution", |e| {
        let g = e.fixture_game_mut();
        !g.state.stack_objects.is_empty()
            && g.state.priority.consecutive_passes == 1
            && e.action_space_kind() == Some(Kind::Priority)
    })
}
pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![];
    let mut e = root.fork().unwrap();
    match r.state.as_str() {
        "toby-blocks" => return vec![("block".into(), combat(root, true).unwrap())],
        "ring-blocks" => {
            for _ in 0..3 {
                e = settle(follow(&e, &[("cast", 0)]));
            }
            let id = permanent(&mut e, "Gray Ogre");
            let obj = e.fixture_game_mut().state.permanents[id]
                .as_ref()
                .unwrap()
                .object;
            let bearer =
                |a: &Action| matches!(a, Action::SelectCard { object, .. } if *object == obj);
            e = until(follow(&e, &[("cast", 0)]), "bearer", |e| {
                actions(e).iter().any(bearer)
            });
            rows.push(("bearer".into(), e.fork().unwrap()));
            choose(&mut e, bearer);
            e = settle(e);
            e = combat(&e, false).unwrap();
            e = attack(e, "Gray Ogre");
            e = until(e, "blocks", |e| {
                e.action_space_kind() == Some(Kind::DeclareBlocker)
            });
            rows.push(("block".into(), e.fork().unwrap()));
            while let Some(i) = first_action(&mut e, "block") {
                e.step(i as i64).unwrap();
            }
            e = until(e, "delayed sacrifices", |e| {
                e.fixture_game_mut().state.turn.current_step_kind() == StepKind::EndOfCombat
            });
            rows.push(("resolution".into(), resolution(e)));
            return rows;
        }
        "reeds-combat" => {
            e = settle(follow(root, &[("cast", 0)]));
            rows.push(("resolution-trigger".into(), e.fork().unwrap()));
        }
        "gyre-shuffle" => {
            e = advance_to(follow(root, &[("cast", 0)]), Kind::Discard);
            let offered = actions(&mut e);
            let g = e.fixture_game_mut();
            let i = offered
                .iter()
                .position(
                    |a| matches!(a, Action::SelectCard { object, .. } if g.state[*object].name == GYRE),
                )
                .unwrap();
            e.step(i as i64).unwrap();
        }
        _ => {
            if r.state == "squirrel-order" {
                rows.push(("announce".into(), follow(root, &[("activate", 0)])));
            }
            rows.push(("priority".into(), e));
            e = combat(root, false).unwrap();
            if r.state == "squirrel-order" {
                e = attack(e, OTHARRI);
            } else {
                e = follow(&e, &[("attack", 0)]);
            }
            if r.state == "satya-walls" {
                e = advance_to(e, Kind::ChooseTarget);
                choose(&mut e, |a| matches!(a, Action::ChooseTarget { .. }));
            }
        }
    }
    e = resolution(e);
    rows.push(("resolution".into(), e.fork().unwrap()));
    e = follow(&e, &[("resolve", 0)]);
    rows.push(("after".into(), e.fork().unwrap()));
    if r.state == "gyre-sacrifice" {
        rows.push(("fourth".into(), follow(&e, &[("choice", 0); 3])));
    }
    if r.state == "satya-walls" {
        e = until(e, "end", |e| {
            e.fixture_game_mut().state.turn.current_step_kind() == StepKind::End
        });
        let pay = resolution(e);
        let payment = follow(&pay, &[("resolve", 0)]);
        assert_eq!(payment.action_space_kind(), Some(Kind::PayOrNot));
        rows.push(("energy".into(), payment));
    }
    rows
}
