use super::{
    actions, advance_to, before_resolution, combat, fin_history::unblocked_damage, follow,
    hob::distinct_cards, msh::choose, settle, until, Action, ActionSpaceKind, CounterKind, Env,
    PlayerId, Recipe, Seat, State, ZoneType,
};
use managym::{
    flow::{cast_permission::FaceDownExile, turn::StepKind},
    state::{mana::Mana, player::ManaPayment},
};

pub(super) const STATES: &[State] = &[
    State::new(
        "offspring-birds",
        "Finch Formation with offspring enters beside N Knightfishers and N Lifecreed Duos",
    ),
    State::new(
        "homestead-hosts",
        "Head of the Homestead enters beside N Harvestrite Hosts and makes two Rabbits",
    ),
    State::new(
        "dreyleader-entry",
        "Honored Dreyleader enters beside N Frog-Squirrels and N other Dreyleaders",
    ),
    State::new(
        "helga-auto",
        "Helga at N+1 power, four lands, Glarb over Walking Ballista and Hugs in hand, auto payment",
    ),
    State::new(
        "helga-manual",
        "Same Helga and Glarb X choices with manual payment",
    ),
    State::new(
        "kastral-birds",
        "Kastral chooses among N distinct Birds across hand and graveyard",
    ),
    State::new(
        "swarm-price",
        "Huskburster Swarm counts N creatures across graveyard and mixed face-up and face-down exile",
    ),
    State::new(
        "jackdaw-wipe",
        "Day of Judgment destroys Jackdaw and N flyers beside N distinct small graveyard creatures",
    ),
    State::new(
        "finneas-rabbits",
        "Finneas attacks with N Rabbit tokens",
    ),
    State::new(
        "lurker-ward",
        "N Long River Lurkers beside N Gray Ogres without entry or delayed triggers",
    ),
    State::new(
        "lurker-damage",
        "N Gray Ogres hit with Long River Lurker delayed triggers",
    ),
    State::new(
        "mindwhisker-threshold",
        "A seventh graveyard card under Mindwhisker with N Frogs, Mice and opposing creatures",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    a.hand.push("Plains".into());
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "offspring-birds" => {
            a.add("Knightfisher", n);
            a.add("Lifecreed Duo", n);
            a.hand.push("Finch Formation".into());
        }
        "homestead-hosts" => {
            a.add("Harvestrite Host", n);
            a.hand.push("Head of the Homestead".into());
        }
        "dreyleader-entry" => {
            a.add("Frog-Squirrels", n);
            a.add("Honored Dreyleader", n);
            a.hand.push("Honored Dreyleader".into());
        }
        "helga-auto" | "helga-manual" => {
            a.add("Helga, Skittish Seer", 1);
            a.add("Glarb, Calamity's Augur", 1);
            a.add("Mountain", 2);
            a.add("Forest", 2);
            a.hand.push("Hugs, Grisly Guardian".into());
            a.library_top.push("Walking Ballista".into());
        }
        "kastral-birds" => {
            a.add("Kastral, the Windcrested", 1);
            let mut birds = distinct_cards(n, |c| {
                c.types.is_creature() && c.subtypes.iter().any(|s| s == "Bird") && c.inset.is_none()
            });
            a.graveyard = birds.split_off(n / 2);
            a.hand.extend(birds);
        }
        "swarm-price" => {
            a.graveyard = vec!["Gray Ogre".into(); n];
            a.hand.push("Huskburster Swarm".into());
        }
        "jackdaw-wipe" => {
            a.add("Jackdaw Savior", 1);
            a.add("Finch Formation", n);
            a.graveyard = distinct_cards(n, |c| {
                c.types.is_creature()
                    && c.inset.is_none()
                    && c.mana_cost
                        .as_ref()
                        .is_some_and(|cost| cost.mana_value_at(0) < 3)
            });
            a.hand.push("Day of Judgment".into());
        }
        "finneas-rabbits" => {
            a.add("Finneas, Ace Archer", 1);
            a.cycle(&["token.rabbit"], n);
        }
        "lurker-ward" => {
            a.add("Gray Ogre", n);
            a.add("Long River Lurker", n);
        }
        "lurker-damage" => {
            a.add("Gray Ogre", n);
            a.hand.extend(vec!["Long River Lurker".into(); n]);
        }
        "mindwhisker-threshold" => {
            a.cycle(
                &[
                    "Mindwhisker",
                    "Long River Lurker",
                    "Mabel, Heir to Cragflame",
                    "Gev, Scaled Scorch",
                ],
                4,
            );
            a.add("Frog-Squirrels", n);
            a.cycle(&["token.mouse_1_1_w"], n);
            b.add("Gray Ogre", n);
            a.graveyard = vec!["Plains".into(); 6];
            a.hand.push("Divination".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    // With no playable opening hand, trivial skipping can reach the
    // opponent's turn. Float mana only once the Lurkers can be cast.
    if r.state == "lurker-damage" {
        env.scenario_refresh().unwrap();
        *env = until(env.fork().unwrap(), "Lurker main phase", |e| {
            let turn = &e.fixture_game_mut().state.turn;
            turn.active_player == PlayerId(0) && turn.current_step_kind() == StepKind::Main
        });
    }
    let g = env.fixture_game_mut();
    g.state.players[1].life = 500;
    g.mana_payment[0] = if r.state == "helga-manual" {
        ManaPayment::Manual
    } else {
        ManaPayment::Auto
    };
    if r.state.starts_with("helga-") {
        g.state
            .permanents
            .iter_mut()
            .flatten()
            .next()
            .unwrap()
            .change_counters(CounterKind::PlusOnePlusOne, r.size as i32);
        return;
    }
    if r.state == "swarm-price" {
        let cards = g
            .state
            .zones
            .zone_objects(ZoneType::Graveyard, PlayerId(0))
            .to_vec();
        for (i, id) in cards.into_iter().enumerate() {
            if i % 3 == 0 {
                continue;
            }
            let object = g.move_object(id, ZoneType::Exile);
            if i % 3 == 2 {
                g.state.fixture_face_down_exile_mut().push(FaceDownExile {
                    object,
                    viewer: None,
                    condition: None,
                    ends_this_turn: false,
                });
            }
        }
    }
    // Distinguish otherwise interchangeable targets without changing power.
    for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
        p.change_counters(CounterKind::Quest, i as i32 + 1);
    }
    let mana = if r.state == "lurker-damage" {
        "U".repeat(3 * r.size)
    } else {
        "WWWWUUGGGB".into()
    };
    g.state.players[0].mana_pool.add(&Mana::parse(&mana), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let n = r.size;
    let mut e = root.fork().unwrap();
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "helga-auto" | "helga-manual" => {
            assert_eq!(
                actions(&mut e)
                    .iter()
                    .filter(|a| matches!(a, Action::CastSpell { .. }))
                    .count(),
                2
            );
            for (i, label) in ["hand", "library"].into_iter().enumerate() {
                let mut menu = follow(root, &[("cast", i)]);
                let xs: Vec<_> = actions(&mut menu)
                    .into_iter()
                    .filter_map(|a| match a {
                        Action::ChooseMode { mode, .. } => Some(mode),
                        _ => None,
                    })
                    .collect();
                // Glarb admits Ballista only at 2X >= 4.
                let legal = if i == 0 { 0..=n + 1 } else { 2..=(n + 5) / 2 };
                assert_eq!(xs, legal.collect::<Vec<_>>());
                points.push((label.into(), menu));
            }
        }
        "lurker-ward" => {}
        "swarm-price" => assert!(actions(&mut e)
            .iter()
            .any(|a| matches!(a, Action::CastSpell { .. }))),
        "kastral-birds" | "finneas-rabbits" | "lurker-damage" => {
            if r.state == "lurker-damage" {
                for i in 0..n {
                    e = advance_to(follow(&e, &[("cast", 0)]), ActionSpaceKind::ChooseTarget);
                    e = settle(follow(&e, &[("choice", i)]));
                }
                assert_eq!(e.fixture_game_mut().state.delayed_triggers.len(), n);
            }
            let mut attack = combat(&e, false).unwrap();
            points.push(("attack".into(), attack.fork().unwrap()));
            if r.state == "finneas-rabbits" {
                while attack.action_space_kind() == Some(ActionSpaceKind::DeclareAttacker) {
                    choose(&mut attack, |a| {
                        matches!(
                            a,
                            Action::DeclareAttacker {
                                attack: Some(_),
                                ..
                            }
                        )
                    });
                }
                points.push(("resolution".into(), before_resolution(attack, false)));
            } else {
                let damage = unblocked_damage(&e);
                e = follow(&damage, &[("resolve", 0)]);
                points.push(("damage".into(), damage));
                if r.state == "kastral-birds" {
                    choose(&mut e, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
                    e = advance_to(e, ActionSpaceKind::LookAndSelect);
                    assert_eq!(
                        actions(&mut e)
                            .iter()
                            .filter(|a| matches!(a, Action::SelectCard { .. }))
                            .count(),
                        n
                    );
                    points.push(("pick".into(), e));
                } else {
                    assert_eq!(e.action_space_kind(), Some(ActionSpaceKind::OrderTriggers));
                    assert_eq!(e.action_count().unwrap(), n);
                    points.push(("order".into(), e.fork().unwrap()));
                    let resolve = advance_to(e, ActionSpaceKind::Priority);
                    let resolve = super::until(resolve, "first flicker", |e| {
                        e.fixture_game_mut().state.priority.consecutive_passes == 1
                    });
                    let flicker = follow(&resolve, &[("resolve", 0)]);
                    assert_eq!(flicker.action_space_kind(), Some(ActionSpaceKind::Modal));
                    points.push(("resolution".into(), resolve));
                    points.push(("flicker".into(), flicker));
                }
            }
        }
        _ => {
            e = follow(root, &[("cast", 0)]);
            if r.state == "offspring-birds" {
                choose(&mut e, |a| matches!(a, Action::PayCost { .. }));
            }
            let resolve = before_resolution(e, false);
            e = follow(&resolve, &[("resolve", 0)]);
            points.push(("resolution".into(), resolve));
            if r.state == "mindwhisker-threshold" {
                assert_eq!(
                    e.fixture_game_mut()
                        .state
                        .zones
                        .size(ZoneType::Graveyard, PlayerId(0)),
                    7
                );
                points.push(("threshold".into(), e));
            } else {
                assert_eq!(e.action_space_kind(), Some(ActionSpaceKind::OrderTriggers));
                assert!(e.action_count().unwrap() >= n);
                points.push(("order".into(), e.fork().unwrap()));
                if matches!(r.state.as_str(), "homestead-hosts" | "jackdaw-wipe") {
                    e = advance_to(e, ActionSpaceKind::ChooseTarget);
                    assert!(e.action_count().unwrap() >= n);
                    points.push(("targets".into(), e.fork().unwrap()));
                    if r.state == "homestead-hosts" {
                        // Resolve the Head's token trigger among the Host pumps.
                        let batch = super::until(e, "two Rabbit entries", |e| {
                            e.action_space_kind() == Some(ActionSpaceKind::OrderTriggers)
                                && e.action_count().unwrap() == 2 * n
                        });
                        points.push(("rabbits".into(), batch));
                    }
                }
            }
        }
    }
    points
}
