use super::{
    actions, advance_to, before_resolution, follow, msh::permanent, settle, until, Action,
    ActionSpaceKind, Env, PlayerId, Recipe, Seat, State, StepKind,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "analyst-lands",
        "Aftermath Analyst returns N Forests beside Tireless Tracker",
    ),
    State::new(
        "sleeper-layers",
        "Evolved Sleeper after N alternating activations on successive controller turns",
    ),
    State::new(
        "carnosaur-discover",
        "Trumpeting Carnosaur discovers through N lands to a Gray Ogre",
    ),
    State::new(
        "shredder-connive",
        "N Ledger Shredders see a second Crash Through",
    ),
    State::new(
        "apprentice-magecraft",
        "N Witherbloom Apprentices see Crash Through",
    ),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let [s, opponent] = seats;
    opponent.add("Mountain", 1);
    opponent.hand.push("Lightning Bolt".into());
    match name {
        "analyst-lands" => {
            s.add("Aftermath Analyst", 1);
            s.add("Tireless Tracker", 1);
            s.graveyard = vec!["Forest".into(); n];
        }
        "sleeper-layers" => {
            s.add("Evolved Sleeper", 1);
            s.add("Swamp", 2);
        }
        "carnosaur-discover" => {
            s.hand.push("Trumpeting Carnosaur".into());
            s.library_top.push("Gray Ogre".into());
            s.library_top
                .extend(std::iter::repeat_n("Forest".into(), n));
        }
        "shredder-connive" => {
            s.add("Ledger Shredder", n);
            s.hand = vec!["Crash Through".into(); 2];
        }
        "apprentice-magecraft" => {
            s.add("Witherbloom Apprentice", n);
            s.hand.push("Crash Through".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(recipe: &Recipe, env: &mut Env) {
    let game = env.fixture_game_mut();
    game.mana_payment[0] = ManaPayment::Auto;
    let pool = match recipe.state.as_str() {
        "analyst-lands" => "GGGG",
        "carnosaur-discover" => "RRRRRR",
        "sleeper-layers" => return,
        _ => "RR",
    };
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, recipe: &Recipe) -> Vec<(String, Env)> {
    let mut env = root.fork().unwrap();
    match recipe.state.as_str() {
        "sleeper-layers" => {
            let id = permanent(&mut env, "Evolved Sleeper");
            for i in 0..recipe.size {
                let turn = env.fixture_game_mut().state.turn.turn_number;
                env = settle(follow(&env, &[("activate", i % 2)]));
                assert_eq!(
                    env.fixture_game_mut().characteristics(id).pt(),
                    if i % 2 == 0 { (2, 2) } else { (3, 3) }
                );
                env = until(env, "next Sleeper main phase", |e| {
                    e.current_agent_index() == Some(0)
                        && e.fixture_game_mut().active_player() == PlayerId(0)
                        && e.fixture_game_mut().state.turn.turn_number > turn
                        && e.fixture_game_mut().state.turn.current_step_kind() == StepKind::Main
                });
            }
            vec![("priority".into(), env)]
        }
        "analyst-lands" => {
            let resolution = before_resolution(follow(root, &[("activate", 0)]), false);
            let mut order = follow(&resolution, &[("resolve", 0)]);
            if recipe.size > 1 {
                assert_eq!(
                    order.action_space_kind(),
                    Some(ActionSpaceKind::OrderTriggers)
                );
                assert_eq!(actions(&mut order).len(), recipe.size);
            }
            vec![("resolution".into(), resolution)]
        }
        "carnosaur-discover" => {
            let cast = before_resolution(follow(root, &[("cast", 0)]), false);
            let trigger = before_resolution(follow(&cast, &[("resolve", 0)]), false);
            let mut hit = follow(&trigger, &[("resolve", 0)]);
            assert!(actions(&mut hit)
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. })));
            vec![
                ("resolution-trigger".into(), trigger),
                ("discover".into(), hit),
            ]
        }
        _ => {
            if recipe.state == "shredder-connive" {
                env = settle(follow(root, &[("cast", 0)]));
            }
            let mut points = vec![("priority".into(), env.fork().unwrap())];
            if recipe.size > 1 {
                let mut order =
                    advance_to(follow(&env, &[("cast", 0)]), ActionSpaceKind::OrderTriggers);
                assert_eq!(actions(&mut order).len(), recipe.size);
                points.push(("order".into(), order));
            }
            points
        }
    }
}
