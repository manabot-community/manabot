use super::{
    actions, advance_to, before_resolution, follow, settle, Action, ActionSpaceKind, Env, Recipe,
    Seat, State,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "treachery-lands",
        "Treachery chooses among N distinct lands split between seats and a Mountain",
    ),
    State::new(
        "meathook-deaths",
        "The Meathook Massacre with N+2 mana and N Heartfire Heroes across both seats",
    ),
    State::new(
        "meathook-lions",
        "Meathook control with N Savannah Lions instead of Heartfire Heroes",
    ),
    State::new(
        "unrestricted-mana",
        "Ouphe control with a Gray Ogre instead of the restriction",
    ),
    State::new(
        "ouphe-mana",
        "Collector Ouphe among N Islands and N Mox Sapphires",
    ),
    State::new(
        "fantasticar-fourth",
        "Fourth Dark Ritual with The Fantasticar beside N Gray Ogres",
    ),
    State::new(
        "deathclaw-monstrous",
        "Alpha Deathclaw becomes monstrous with N opposing Gray Ogres",
    ),
    State::new(
        "ritual-threshold",
        "Cabal Ritual with N cards in the graveyard",
    ),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    seats[1].add("Mountain", 1);
    seats[1].hand.push("Lightning Bolt".into());
    match name {
        "treachery-lands" => {
            let lands = [
                "Island",
                "Plains",
                "Swamp",
                "Forest",
                "Wastes",
                "Bloodfell Caves",
                "Dismal Backwater",
                "Jungle Hollow",
            ];
            seats[0].cycle(&lands, n / 2);
            seats[1].cycle(&lands, n - n / 2);
            seats[1].add("Gray Ogre", 1);
            seats[0].hand.push("Treachery".into());
        }
        "meathook-deaths" | "meathook-lions" => {
            let victim = if name == "meathook-deaths" {
                "Heartfire Hero"
            } else {
                "Savannah Lions"
            };
            seats[0].add(victim, n / 2);
            seats[1].add(victim, n - n / 2);
            seats[0].hand.push("The Meathook Massacre".into());
        }
        "ouphe-mana" | "unrestricted-mana" => {
            seats[0].add(
                if name == "ouphe-mana" {
                    "Collector Ouphe"
                } else {
                    "Gray Ogre"
                },
                1,
            );
            seats[0].add("Island", n);
            seats[0].add("Mox Sapphire", n);
            seats[0].hand.push("Divination".into());
        }
        "fantasticar-fourth" => {
            seats[0].add("The Fantasticar", 1);
            seats[0].add("Gray Ogre", n);
            seats[0].hand = vec!["Dark Ritual".into(); 4];
        }
        "deathclaw-monstrous" => {
            seats[0].add("Alpha Deathclaw", 1);
            seats[1].add("Gray Ogre", n);
        }
        "ritual-threshold" => {
            seats[0].graveyard = vec!["Swamp".into(); n];
            seats[0].hand.push("Cabal Ritual".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let game = env.fixture_game_mut();
    game.mana_payment[0] = ManaPayment::Auto;
    let pool = match r.state.as_str() {
        "treachery-lands" => "UUUUU".into(),
        "meathook-deaths" | "meathook-lions" => "B".repeat(r.size + 2),
        "ouphe-mana" | "unrestricted-mana" => return,
        "fantasticar-fourth" => "B".into(),
        "deathclaw-monstrous" => "5BG".into(),
        "ritual-threshold" => "BB".into(),
        _ => unreachable!(),
    };
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse(&pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "ouphe-mana" | "unrestricted-mana" => {}
        "fantasticar-fourth" => {
            let mut env = root.fork().unwrap();
            for _ in 0..3 {
                let first = advance_to(follow(&env, &[("cast", 0)]), ActionSpaceKind::Modal);
                env = settle(follow(&first, &[("choice", 1)]));
            }
            let first = advance_to(follow(&env, &[("cast", 0)]), ActionSpaceKind::Modal);
            rows.push(("fourth".into(), env));
            let second = advance_to(follow(&first, &[("choice", 0)]), ActionSpaceKind::Modal);
            rows.push(("first-mode".into(), first));
            rows.push(("second-mode".into(), second));
        }
        "deathclaw-monstrous" => rows.push((
            "resolution".into(),
            before_resolution(follow(root, &[("activate", 0)]), false),
        )),
        "ritual-threshold" => rows.push((
            "resolution".into(),
            before_resolution(follow(root, &[("cast", 0)]), false),
        )),
        name => {
            let mut cast = follow(root, &[("cast", 0)]);
            if name.starts_with("meathook-") {
                let x = actions(&mut cast)
                    .iter()
                    .position(|a| matches!(a, Action::ChooseMode { mode: 1, .. }))
                    .unwrap();
                rows.push(("choose-x".into(), cast.fork().unwrap()));
                cast.step(x as i64).unwrap();
            }
            let spell = before_resolution(cast, false);
            let trigger = before_resolution(follow(&spell, &[("resolve", 0)]), false);
            let mut choice = follow(&trigger, &[("resolve", 0)]);
            if name == "treachery-lands" {
                assert_eq!(
                    actions(&mut choice)
                        .iter()
                        .filter(|a| matches!(a, Action::SelectCard { .. }))
                        .count(),
                    r.size.min(16) + 1
                );
            } else if r.size >= 4 {
                assert_eq!(
                    choice.action_space_kind(),
                    Some(ActionSpaceKind::OrderTriggers)
                );
            }
            rows.push(("resolution-entry".into(), trigger));
            rows.push(("selection".into(), choice));
        }
    }
    rows
}
