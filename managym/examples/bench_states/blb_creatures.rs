use super::{
    actions, advance_to, before_resolution, combat, first_action, follow, msh::choose, reach,
    Action, ActionSpaceKind, CounterKind, Env, Recipe, Seat, State,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "baylen-tokens",
        "Baylen pays for Sol Ring with two of N mixed tokens",
    ),
    State::new(
        "bria-prowess-board",
        "Bria grants prowess to N creatures, half already have it",
    ),
    State::new(
        "eluge-flooded-lands",
        "Eluge discounts Bewildering Blizzard with N flooded Forests",
    ),
    State::new(
        "camellia-forage-foods",
        "Camellia with N Foods, Squirrels and graveyard cards",
    ),
    State::new(
        "byrke-counter-attackers",
        "Byrke doubles counters on N attackers",
    ),
    State::new(
        "clement-frog-mana",
        "N Frogs pay for Giant Spider and become bounce targets",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    a.hand.push("Plains".into());
    match name {
        "baylen-tokens" => {
            a.add("Baylen, the Haymaker", 1);
            a.cycle(&["token.food", "token.squirrel_1_1_g"], n);
            a.hand.push("Sol Ring".into());
        }
        "bria-prowess-board" => {
            a.add("Bria, Riptide Rogue", 1);
            a.cycle(&["Monastery Swiftspear", "Gray Ogre"], n);
            a.hand.push("Opt".into());
        }
        "eluge-flooded-lands" => {
            a.add("Eluge, the Shoreless Sea", 1);
            a.add("Forest", n);
            a.hand.push("Bewildering Blizzard".into());
        }
        "camellia-forage-foods" => {
            a.add("Camellia, the Seedmiser", 1);
            a.add("Scavenger's Talent", 1);
            a.cycle(&["token.food"], n);
            a.cycle(&["token.squirrel_1_1_g"], n);
            a.graveyard = vec!["Hill Giant".into(); n];
        }
        "byrke-counter-attackers" => {
            a.add("Byrke, Long Ear of the Law", 1);
            a.add("Gray Ogre", n);
        }
        "clement-frog-mana" => {
            a.add("Clement, the Worrywort", 1);
            a.add("Frog-Squirrels", n);
            a.hand.push("Giant Spider".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let state = &mut *g.state;
    let pool = match r.state.as_str() {
        "bria-prowess-board" => "U",
        "camellia-forage-foods" => "2",
        _ => "",
    };
    if !pool.is_empty() {
        state.players[0].mana_pool.add(&Mana::parse(pool), None);
    }
    for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
        // Keep individual payment and target choices distinguishable.
        p.change_counters(CounterKind::Quest, i as i32 + 1);
        match state.objects[p.object.slot()].name.as_str() {
            "Forest" => {
                p.change_counters(CounterKind::Flood, 1);
            }
            "Gray Ogre" if r.state == "byrke-counter-attackers" => {
                p.change_counters(CounterKind::PlusOnePlusOne, 1);
            }
            "Scavenger's Talent" => {
                p.set_class_level(3);
            }
            _ => {}
        }
    }
}

pub(super) fn food(env: &mut Env) -> usize {
    let offered = actions(env);
    let game = env.fixture_game_mut();
    offered.iter().position(|a| matches!(a, Action::SelectCard { object, .. } if game.state[*object].name == "Food Token")).expect("sacrifice a Food")
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "baylen-tokens" => {
            let mut manual = root.fork().unwrap();
            manual.fixture_game_mut().mana_payment[0] = ManaPayment::Manual;
            points.push(("payment".into(), follow(&manual, &[("cast", 0)])));
            points.push(("manual".into(), manual));
        }
        "bria-prowess-board" => {
            let cast = follow(root, &[("cast", 0)]);
            points.push((
                "order".into(),
                advance_to(cast, ActionSpaceKind::OrderTriggers),
            ));
        }
        "eluge-flooded-lands" => {
            let _ = follow(root, &[("cast", 0)]);
        }
        "camellia-forage-foods" => {
            points.push(("forage".into(), follow(root, &[("activate", 0)])));
            // Scavenger's Talent sacrifices three Foods in one batch.
            let mut batch = before_resolution(reach(root, "end-step-trigger"), false);
            choose(&mut batch, |a| matches!(a, Action::PassPriority { .. }));
            choose(&mut batch, |a| {
                matches!(a, Action::ChooseMode { mode: 0, .. })
            });
            for _ in 0..2 {
                let pick = food(&mut batch);
                batch.step(pick as i64).unwrap();
            }
            points.push(("third-food".into(), batch));
        }
        "byrke-counter-attackers" => {
            let mut attack = combat(root, false).unwrap();
            while attack.action_space_kind() == Some(ActionSpaceKind::DeclareAttacker) {
                let i = first_action(&mut attack, "attack").unwrap();
                let last = attack.fork().unwrap();
                attack.step(i as i64).unwrap();
                if attack.action_space_kind() != Some(ActionSpaceKind::DeclareAttacker) {
                    points.push(("commit".into(), last));
                }
            }
            let mut stacked = advance_to(attack, ActionSpaceKind::Priority);
            assert_eq!(stacked.fixture_game_mut().state.stack_objects.len(), r.size);
            points.push(("resolution".into(), follow(&stacked, &[("resolve", 0)])));
        }
        "clement-frog-mana" => {
            let resolve = before_resolution(follow(root, &[("cast", 0)]), false);
            let mut targets = follow(&resolve, &[("resolve", 0)]);
            assert!(actions(&mut targets).len() >= r.size);
            points.push(("resolution".into(), resolve));
        }
        _ => unreachable!(),
    }
    points
}
