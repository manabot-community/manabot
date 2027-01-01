use super::{
    actions, advance_to, follow,
    msh::{choose, permanent},
    Action, ActionSpaceKind, CounterKind, Env, Recipe, Seat, State,
};
use managym::state::player::ManaPayment;

const KCI: &str = "Krark-Clan Ironworks";
const OPAL: &str = "Mox Opal";
const FODDER: [&str; 2] = ["Campus Guide", "Juggernaut"];
const TARGETS: [&str; 16] = [
    "Sol Ring",
    "Expedition Map",
    "Dawn-Blessed Pennant",
    "Feldon's Cane",
    "The Rack",
    "Barrels of Blasting Jelly",
    "Adventuring Gear",
    "Nutrient Block",
    "Thaumaton Torpedo",
    "Eye of Jace",
    "Soul-Guide Lantern",
    "Elixir",
    "Lunatic Pandora",
    "World Map",
    "Giant's Boulder",
    "Key to the Side-Door",
];

pub(super) const STATES: &[State] = &[
    State::new("kci-artifacts", "Ironworks pays for Chromatic Sphere among N artifacts"),
    State::new("kci-opal-metalcraft", "Tap Mox Opal before choosing among N artifacts for Ironworks"),
    State::new("trawler-triggers", "Sacrifice N artifacts during one payment beside Scrap Trawler with N one-mana artifacts in the graveyard"),
    State::new("ordinary-land-cast", "Pay for Sol Ring from N Islands"),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let seat = &mut seats[0];
    if name == "ordinary-land-cast" {
        seat.add("Island", n);
        seat.hand.push("Sol Ring".into());
        return;
    }
    seat.add(KCI, 1);
    seat.cycle(&FODDER, n);
    seat.hand.push("Chromatic Sphere".into());
    match name {
        "kci-opal-metalcraft" => seat.add(OPAL, 1),
        "trawler-triggers" => {
            seat.add("Scrap Trawler", 1);
            seat.graveyard = TARGETS
                .iter()
                .cycle()
                .take(n)
                .map(|name| name.to_string())
                .collect();
        }
        _ => {}
    }
}

pub(super) fn prepare(_: &Recipe, env: &mut Env) {
    let game = env.fixture_game_mut();
    game.mana_payment[0] = ManaPayment::Manual;
    // Keep sacrifices distinct without adding activated abilities to the board.
    let state = &mut *game.state;
    for (i, permanent) in state.permanents.iter_mut().flatten().enumerate() {
        if FODDER.contains(&state.objects[permanent.object.slot()].name.as_str()) {
            permanent.change_counters(CounterKind::Charge, i as i32);
        }
    }
}

fn activate(env: &mut Env, name: &str) {
    let id = permanent(env, name);
    choose(
        env,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } | Action::TapForMana { permanent, .. } if *permanent == id),
    );
}

pub(super) fn checkpoints(root: &Env, recipe: &Recipe) -> Vec<(String, Env)> {
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    let mut env = follow(root, &[("cast", 0)]);
    if recipe.state == "ordinary-land-cast" {
        assert_eq!(
            env.fixture_game_mut()
                .state
                .permanents
                .iter()
                .flatten()
                .count(),
            recipe.size + 1
        );
        return points;
    }
    if recipe.state == "kci-opal-metalcraft" {
        activate(&mut env, OPAL);
        choose(&mut env, |a| {
            matches!(a, Action::ChooseMode { mode: 0, .. })
        });
        assert!(actions(&mut env)
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. })));
    }

    for i in 0..recipe.size {
        // With only Ironworks available, trivial skipping already activated it.
        if !matches!(actions(&mut env).first(), Some(Action::SelectCard { .. })) {
            if i == 0 {
                points.push(("payment".into(), env.fork().unwrap()));
            }
            activate(&mut env, KCI);
        }
        if i == 0 {
            assert!(env.action_count().unwrap() > recipe.size);
            points.push(("sacrifice".into(), env.fork().unwrap()));
        }
        if recipe.state != "trawler-triggers" {
            return points;
        }
        let id = permanent(&mut env, FODDER[i % FODDER.len()]);
        let target = env.fixture_game_mut().permanent_object(id).unwrap();
        choose(
            &mut env,
            |a| matches!(a, Action::SelectCard { object, .. } if *object == target),
        );
    }
    if recipe.size == 1 {
        return points;
    }
    choose(&mut env, |a| matches!(a, Action::PayCost { .. }));
    let order = advance_to(env, ActionSpaceKind::OrderTriggers);
    assert_eq!(order.action_count().unwrap(), recipe.size);
    let targets = advance_to(order.fork().unwrap(), ActionSpaceKind::ChooseTarget);
    assert!(targets.action_count().unwrap() >= recipe.size.min(TARGETS.len()));
    points.push(("order".into(), order));
    points.push(("target".into(), targets));
    points
}
