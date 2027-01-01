use super::{
    actions, advance_to, combat, cube_wheels::resolution_path, follow, msh::choose, Action,
    ActionSpaceKind as Kind, Env, PlayerId, Recipe, Seat, State,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "phoenix-evidence",
        "Bestow Detective's Phoenix from a graveyard with N evidence candidates",
    ),
    State::new(
        "rabblemaster-attack",
        "Goblin Rabblemaster attacks alongside N forced Goblins and its new token",
    ),
    State::new(
        "hullbreacher-draw",
        "Mind into Matter for N against one Hullbreacher and N creatures",
    ),
    State::new(
        "hullbreacher-pair",
        "Mind into Matter for N against two Hullbreachers and N creatures",
    ),
    State::new(
        "hullbreacher-order",
        "Mind into Matter for N against four Hullbreachers and N creatures",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.hand.push("Lightning Bolt".into());
    b.add("Mountain", 1);
    match name {
        "phoenix-evidence" => {
            a.add("Bear Cub", 1);
            a.graveyard.push("Detective's Phoenix".into());
            a.graveyard.extend(
                ["Gray Ogre", "Bear Cub", "Raging Goblin"]
                    .into_iter()
                    .cycle()
                    .take(n)
                    .map(String::from),
            );
        }
        "rabblemaster-attack" => {
            a.add("Goblin Rabblemaster", 1);
            a.add("Raging Goblin", n);
        }
        "hullbreacher-draw" | "hullbreacher-pair" | "hullbreacher-order" => {
            a.hand.push("Mind into Matter".into());
            a.library_top = vec!["Forest".into(); n];
            a.add("Gray Ogre", n);
            b.add(
                "Hullbreacher",
                match name {
                    "hullbreacher-draw" => 1,
                    "hullbreacher-pair" => 2,
                    _ => 4,
                },
            );
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let pool = match r.state.as_str() {
        "phoenix-evidence" => "R".into(),
        "rabblemaster-attack" => return,
        _ => format!("{}UG", r.size),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(&pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    let mut e = match r.state.as_str() {
        "phoenix-evidence" => {
            let mut e = follow(root, &[("cast", 0)]);
            if actions(&mut e)
                .iter()
                .any(|a| matches!(a, Action::ChooseTarget { .. }))
            {
                choose(&mut e, |a| matches!(a, Action::ChooseTarget { .. }));
            }
            assert!(actions(&mut e)
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. })));
            rows.push(("payment".into(), e));
            return rows;
        }
        "rabblemaster-attack" => {
            let mut e = combat(root, false).unwrap();
            rows.push(("attack".into(), e.fork().unwrap()));
            while e.action_space_kind() == Some(Kind::DeclareAttacker) {
                e = follow(&e, &[("attack", 0)]);
            }
            e
        }
        _ => {
            let mut e = follow(root, &[("cast", 0)]);
            choose(
                &mut e,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == r.size),
            );
            advance_to(e, Kind::Priority)
        }
    };
    assert!(!e.fixture_game_mut().state.stack_objects.is_empty());
    rows.push(("resolve-batch".into(), e.fork().unwrap()));
    resolution_path(&mut e, |e| rows.push(("choice".into(), e.fork().unwrap())));
    if r.state == "rabblemaster-attack" {
        assert_eq!(
            e.fixture_game_mut()
                .state
                .combat
                .as_ref()
                .unwrap()
                .attackers()
                .len(),
            r.size + 2
        );
    } else {
        let defenders = e
            .fixture_game_mut()
            .state
            .zones
            .battlefield_objects(PlayerId(1))
            .len();
        assert_eq!(defenders, r.size + r.seats[1].battlefield.len());
    }
    rows
}
