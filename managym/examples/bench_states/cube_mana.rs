use super::{
    actions, before_resolution, follow, msh::choose, settle, Action, AttachmentTarget, Env,
    PlayerId, Recipe, Seat, State,
};
use managym::state::{
    mana::{Color, Mana},
    permanent::ValueChoice,
    player::{ManaFloats, ManaPayment},
};
use std::sync::Arc;

pub(super) const STATES: &[State] = &[
    State::new("tide-filter", "N resolved High Tides, N Islands including Breeding Pools and a Prophetic Prism funding Gray Ogre"),
    State::new("tide-filter-single", "One High Tide on the same N Island and Prophetic Prism board as tide-filter"),
    State::new("sprawl-forests", "N dual Forests each with a Utopia Sprawl alternating chosen colors for Cosmic Spider-Man"),
    State::new("basalt-untap", "Basalt Monolith with Nyxbloom Ancient after N tap and untap cycles"),
    State::new("survival-search", "Survival of the Fittest searches among N creatures"),
    State::new("oswald-search", "Oswald Fiddlebender sacrifices Sol Ring to search among N two-mana artifacts"),
];

pub(super) fn seats(name: &str, size: usize, seats: &mut [Seat; 2]) {
    let seat = &mut seats[0];
    match name {
        "tide-filter" | "tide-filter-single" => {
            seat.cycle(&["Island", "Breeding Pool"], size);
            seat.add("Prophetic Prism", 1);
            seat.hand = vec!["High Tide".into(); if name == "tide-filter" { size } else { 1 }];
            seat.hand.push("Gray Ogre".into());
        }
        "sprawl-forests" => {
            seat.cycle(&["Breeding Pool", "Stomping Ground"], size);
            seat.add("Utopia Sprawl", size);
            seat.hand.push("Cosmic Spider-Man".into());
        }
        "basalt-untap" => {
            seat.add("Basalt Monolith", 1);
            seat.add("Nyxbloom Ancient", 1);
        }
        "survival-search" => {
            seat.add("Survival of the Fittest", 1);
            seat.add("Forest", 1);
            seat.hand.push("Gray Ogre".into());
            seat.library_top = vec!["Fyndhorn Elves".into(); size];
        }
        "oswald-search" => {
            seat.add("Oswald Fiddlebender", 1);
            seat.add("Plains", 1);
            seat.add("Sol Ring", 1);
            seat.library_top = vec!["Dolmen Gate".into(); size];
        }
        _ => unreachable!(),
    }
    seats[1].add("Mountain", 1);
    seats[1].hand.push("Lightning Bolt".into());
}

fn tides(recipe: &Recipe) -> usize {
    recipe.seats[0]
        .hand
        .iter()
        .filter(|name| *name == "High Tide")
        .count()
}

pub(super) fn prepare(recipe: &Recipe, env: &mut Env) {
    let game = env.fixture_game_mut();
    game.mana_payment[0] = ManaPayment::Auto;
    match recipe.state.as_str() {
        "tide-filter" | "tide-filter-single" => game.state.players[0]
            .mana_pool
            .add(&Mana::parse(&"U".repeat(tides(recipe))), None),
        "basalt-untap" => game.mana_floats[0] = ManaFloats::All,
        "sprawl-forests" => {
            let state = &mut *game.state;
            let objects = state.zones.battlefield_objects(PlayerId(0)).to_vec();
            let (lands, auras) = objects.split_at(recipe.size);
            for (i, (&land, &aura)) in lands.iter().zip(auras).enumerate() {
                let host = state.live(land).unwrap();
                let id = state.permanent_of(aura).unwrap();
                let aura = state.permanents[id].as_mut().unwrap();
                aura.attached_to = Some(AttachmentTarget::Permanent(host));
                aura.chosen = Some(Arc::new(ValueChoice::Color(
                    [Color::White, Color::Black][i % 2],
                )));
            }
        }
        _ => {}
    }
}

pub(super) fn checkpoints(root: &Env, recipe: &Recipe) -> Vec<(String, Env)> {
    let mut env = root.fork().unwrap();
    match recipe.state.as_str() {
        "tide-filter" | "tide-filter-single" | "sprawl-forests" => {
            if recipe.state != "sprawl-forests" {
                for _ in 0..tides(recipe) {
                    env = settle(follow(&env, &[("cast", 0)]));
                }
                assert_eq!(
                    env.fixture_game_mut().state.delayed_triggers.len(),
                    tides(recipe)
                );
            }
            let mut manual = env.fork().unwrap();
            manual.fixture_game_mut().mana_payment[0] = ManaPayment::Manual;
            let mut payment = follow(&manual, &[("cast", 0)]);
            assert!(actions(&mut payment).iter().any(|a| matches!(
                a,
                Action::TapForMana { .. } | Action::ActivateAbility { .. }
            )));
            vec![("priority".into(), env), ("payment".into(), payment)]
        }
        "basalt-untap" => {
            for _ in 0..recipe.size {
                choose(&mut env, |a| matches!(a, Action::TapForMana { .. }));
                env = settle(follow(&env, &[("activate", 0)]));
            }
            assert_eq!(
                env.fixture_game_mut().state.players[0].mana_pool.mana(),
                &Mana::parse(&"C".repeat(6 * recipe.size))
            );
            vec![("priority".into(), env)]
        }
        _ => {
            let resolution = before_resolution(follow(&env, &[("activate", 0)]), false);
            let mut search = follow(&resolution, &[("resolve", 0)]);
            assert_eq!(
                actions(&mut search)
                    .iter()
                    .filter(|a| matches!(a, Action::SelectCard { .. }))
                    .count(),
                recipe.size
            );
            vec![("resolution".into(), resolution), ("search".into(), search)]
        }
    }
}
