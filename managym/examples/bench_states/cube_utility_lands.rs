use super::{
    advance_to, combat, follow, msh::choose, settle, until, Action, ActionSpaceKind, CounterKind,
    Env, PlayerId, Recipe, Seat, State,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new("field-wave", "Genesis Wave puts N basics beside two Fields of the Dead and six distinct basics, producing 2N Zombies"),
    State::new("land-types", "Urborg and Yavimaya grant mana abilities to N nonbasics"),
    State::new("land-magus", "Magus of the Moon beside Urborg, Yavimaya and N nonbasics"),
    State::sized("ruins-mine", "N alternating Sunken Ruins and last-counter Gemstone Mines plus mixed lands for Mimeoplasm's XUBG (larger sizes are expensive)", &[2, 4, 6]),
    State::new("den-attack", "Den of the Bugbear activated N times before attacking"),
];

pub(super) fn seats(name: &str, size: usize, seats: &mut [Seat; 2]) {
    let seat = &mut seats[0];
    match name {
        "field-wave" => {
            seat.add("Field of the Dead", 2);
            seat.cycle(
                &["Forest", "Island", "Swamp", "Mountain", "Plains", "Wastes"],
                6,
            );
            seat.hand.push("Genesis Wave".into());
            seat.library_top = vec!["Forest".into(); size];
            seats[1].add("Mountain", 1);
            seats[1].hand.push("Lightning Bolt".into());
        }
        "land-types" | "land-magus" => {
            seat.add("Urborg, Tomb of Yawgmoth", 1);
            seat.add("Yavimaya, Cradle of Growth", 1);
            seat.add("Tundra", size);
            seat.hand.push("Llanowar Elves".into());
            seat.hand.push("Gray Ogre".into());
            if name == "land-magus" {
                seats[1].add("Magus of the Moon", 1);
            }
        }
        "ruins-mine" => {
            seat.cycle(&["Sunken Ruins", "Gemstone Mine"], size);
            seat.cycle(&["Forest", "Island", "Swamp", "Underground Sea"], 4);
            seat.hand.push("Mimeoplasm, Revered One".into());
        }
        "den-attack" => {
            seat.add("Den of the Bugbear", 1);
            seat.hand.push("Plains".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(recipe: &Recipe, env: &mut Env) {
    let game = env.fixture_game_mut();
    game.mana_payment[0] = ManaPayment::Auto;
    let state = &mut *game.state;
    match recipe.state.as_str() {
        "den-attack" => state.players[0]
            .mana_pool
            .add(&Mana::parse(&"R".repeat(4 * recipe.size)), None),
        "field-wave" => state.players[0]
            .mana_pool
            .add(&Mana::parse(&"G".repeat(recipe.size + 3)), None),
        "ruins-mine" => {
            game.mana_payment[0] = ManaPayment::Manual;
            for p in state.permanents.iter_mut().flatten() {
                if state.objects[p.object.slot()].name == "Gemstone Mine" {
                    p.change_counters(CounterKind::Mining, 1);
                }
            }
        }
        _ => {}
    }
}

pub(super) fn checkpoints(root: &Env, recipe: &Recipe) -> Vec<(String, Env)> {
    let mut result = vec![("priority".into(), root.fork().unwrap())];
    match recipe.state.as_str() {
        "field-wave" => {
            let mut wave = follow(root, &[("cast", 0)]);
            choose(
                &mut wave,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == recipe.size),
            );
            wave = advance_to(wave, ActionSpaceKind::LookAndSelect);
            for _ in 1..recipe.size {
                choose(&mut wave, |a| matches!(a, Action::SelectCard { .. }));
            }
            result.push(("last-land".into(), wave.fork().unwrap()));
            choose(&mut wave, |a| matches!(a, Action::SelectCard { .. }));
            wave = advance_to(wave, ActionSpaceKind::Priority);
            assert_eq!(
                wave.fixture_game_mut().state.stack_objects.len(),
                2 * recipe.size
            );
            if wave.fixture_game_mut().state.priority.consecutive_passes == 0 {
                wave = follow(&wave, &[("resolve", 0)]);
            }
            result.push(("resolution-trigger".into(), wave.fork().unwrap()));
            let mut board = settle(wave);
            assert_eq!(
                board
                    .fixture_game_mut()
                    .state
                    .zones
                    .battlefield_objects(PlayerId(0))
                    .len(),
                8 + 3 * recipe.size
            );
            let attack = until(board, "Zombie attack", |env| {
                env.action_space_kind() == Some(ActionSpaceKind::DeclareAttacker)
            });
            result.push(("attack".into(), attack));
        }
        "den-attack" => {
            let mut den = root.fork().unwrap();
            for _ in 0..recipe.size {
                den = settle(follow(&den, &[("activate", 0)]));
            }
            result.push(("animated".into(), den.fork().unwrap()));
            result.push(("attack".into(), combat(&den, false).unwrap()));
        }
        "ruins-mine" => {
            let mut cast = follow(root, &[("cast", 0)]);
            result.push(("x".into(), cast.fork().unwrap()));
            choose(
                &mut cast,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == recipe.size + 1),
            );
            result.push(("payment".into(), cast));
        }
        _ => {}
    }
    result
}
