use super::{
    actions, advance_to, before_resolution, fin_history::unblocked_damage, follow, settle, Action,
    ActionSpaceKind, AttachmentTarget, CounterKind, Env, PlayerId, Recipe, Seat, State,
};
use managym::state::{mana::Color, permanent::ValueChoice};

pub(super) const STATES: &[State] = &[
    State::new("otj-oko", "Oko copies N Gray Ogres and Doubling Season"),
    State::new(
        "otj-annie",
        "Two Tinybones hit under N Annie Joins Up and Sakashima for 2(N+1) targeted triggers",
    ),
    State::new(
        "otj-jace",
        "N Jace ultimates under Sakashima copy Lightning Bolt",
    ),
    State::new(
        "otj-key",
        "The Key to the Vault reveals a choice among N nonlands after N damage",
    ),
    State::new(
        "otj-lands",
        "N mixed Ranch, Pylons, Mesa and ping Deserts paying for a Mount or a non-Mount",
    ),
    State::new("otj-lands-auto", "Same OTJ lands with automatic payment"),
];

pub(super) fn seats(name: &str, size: usize, seats: &mut [Seat; 2]) {
    let [seat, opponent] = seats;
    if name.starts_with("otj-lands") {
        seat.cycle(
            &[
                "Bucolic Ranch",
                "Conduit Pylons",
                "Mirage Mesa",
                "Eroded Canyon",
                "Festering Gulch",
                "Forlorn Flats",
                "Jagged Barrens",
                "Lonely Arroyo",
                "Lush Oasis",
                "Soured Springs",
                "Bristling Backwoods",
                "Creosote Heath",
            ],
            size,
        );
        seat.hand
            .extend(["Caustic Bronco".into(), "Divination".into()]);
        return;
    }
    for player in [&mut *seat, &mut *opponent] {
        player.add("Mountain", 1);
        player.hand.push("Lightning Bolt".into());
    }
    match name {
        "otj-oko" => {
            seat.add("Oko, the Ringleader", 1);
            seat.add("Doubling Season", 1);
            seat.add("Gray Ogre", size);
        }
        "otj-annie" => {
            seat.add("Sakashima of a Thousand Faces", 1);
            seat.add("Annie Joins Up", size);
            seat.add("Tinybones, the Pickpocket", 2);
            opponent.graveyard = vec!["Gray Ogre".into(), "Bear Cub".into()];
        }
        "otj-jace" => {
            seat.add("Sakashima of a Thousand Faces", 1);
            seat.add("Jace Reawakened", size);
        }
        "otj-key" => {
            seat.add("The Key to the Vault", 1);
            seat.add("Bear Cub", 1);
            seat.library_top = vec!["Gray Ogre".into(); size];
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(recipe: &Recipe, env: &mut Env) {
    let game = env.fixture_game_mut();
    game.state.players[1].life = 1000;
    let mut key = None;
    let mut cub = None;
    for id in game.state.zones.battlefield_objects(PlayerId(0)).to_vec() {
        let pid = game.state.permanent_of(id).unwrap();
        let name = game.state[id].name.to_string();
        let permanent = game.state.permanents[pid].as_mut().unwrap();
        match name.as_str() {
            "Jace Reawakened" => {
                permanent.change_counters(CounterKind::Loyalty, 6);
            }
            "Oko, the Ringleader" => {
                permanent.change_counters(CounterKind::Loyalty, 5);
            }
            "Mirage Mesa" => permanent.chosen = Some(ValueChoice::Color(Color::Blue).into()),
            "The Key to the Vault" => key = Some(pid),
            "Bear Cub" => {
                permanent.change_counters(CounterKind::PlusOnePlusOne, recipe.size as i32 - 2);
                cub = Some(id);
            }
            _ => {}
        }
    }
    if let Some(key) = key {
        game.state.permanents[key].as_mut().unwrap().attached_to =
            Some(AttachmentTarget::Permanent(cub.unwrap()));
    }
}

fn ultimate(mut env: Env) -> Env {
    let index = actions(&mut env)
        .iter()
        .position(|a| {
            matches!(
                a,
                Action::ActivateAbility {
                    ability_index: 2,
                    ..
                }
            )
        })
        .unwrap();
    env.step(index as i64).unwrap();
    env
}

pub(super) fn checkpoints(root: &Env, recipe: &Recipe) -> Vec<(String, Env)> {
    match recipe.state.as_str() {
        "otj-oko" => vec![(
            "resolution".into(),
            before_resolution(ultimate(root.fork().unwrap()), false),
        )],
        "otj-annie" => {
            let damage = unblocked_damage(root);
            let order = advance_to(
                follow(&damage, &[("damage", 0)]),
                ActionSpaceKind::OrderTriggers,
            );
            assert_eq!(order.action_count().unwrap(), 2 * (recipe.size + 1));
            let target = advance_to(order.fork().unwrap(), ActionSpaceKind::ChooseTarget);
            vec![
                ("damage".into(), damage),
                ("order".into(), order),
                ("target".into(), target),
            ]
        }
        "otj-jace" => {
            let mut cast = root.fork().unwrap();
            for _ in 0..recipe.size {
                cast = settle(ultimate(cast));
            }
            let order = advance_to(
                follow(&cast, &[("cast", 0)]),
                ActionSpaceKind::OrderTriggers,
            );
            assert_eq!(order.action_count().unwrap(), recipe.size);
            let retarget = advance_to(order.fork().unwrap(), ActionSpaceKind::ChooseTarget);
            vec![
                ("priority".into(), cast),
                ("order".into(), order),
                ("retarget".into(), retarget),
            ]
        }
        "otj-key" => {
            let damage = unblocked_damage(root);
            let resolution = before_resolution(follow(&damage, &[("damage", 0)]), false);
            let mut select = follow(&resolution, &[("resolve", 0)]);
            assert_eq!(
                select.action_space_kind(),
                Some(ActionSpaceKind::LookAndSelect)
            );
            assert!(actions(&mut select).len() >= recipe.size);
            vec![("resolution".into(), resolution), ("select".into(), select)]
        }
        "otj-lands" | "otj-lands-auto" => vec![
            ("priority".into(), root.fork().unwrap()),
            ("payment".into(), follow(root, &[("cast", 0)])),
        ],
        _ => unreachable!(),
    }
}
