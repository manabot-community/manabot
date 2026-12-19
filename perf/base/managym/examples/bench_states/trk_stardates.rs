use super::{
    actions, advance_to, before_resolution, hob,
    msh::{choose, permanent},
    msh_connive::cast,
    until, Action, ActionSpaceKind, Env, PlayerId, Recipe, Seat, State,
};
use managym::state::{game_object::Target, mana::Mana, permanent::CounterKind};

pub(super) const STATES: &[State] = &[
    State::new(
        "sds-rishkar",
        "N counter-bearing creatures can pay for Craw Wurm",
    ),
    State::new(
        "sds-triplets",
        "Sen Triplets unlocks N cards in the opposing hand",
    ),
    State::new(
        "sds-drivnod",
        "Decree of Pain destroys N creatures with dies triggers beside Drivnod",
    ),
    State::new(
        "sds-riku",
        "Riku observes repeated modes chosen against N legal targets",
    ),
    State::new(
        "sds-bill",
        "Bristly Bill doubles counters across N creatures",
    ),
    State::new("sds-sisay", "Sisay searches beside N legendary permanents"),
    State::new(
        "sds-stella",
        "Stella copies a spell with N possible new creature targets",
    ),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let [own, opp] = seats;
    match name {
        "sds-rishkar" => {
            own.add("Rishkar, Peema Renegade", 1);
            own.add("Gray Ogre", n);
            own.add("Forest", 3);
            own.hand.push("Craw Wurm".into());
            opp.add("Bear Cub", n);
        }
        "sds-triplets" => {
            own.add("Sen Triplets", 1);
            own.add("Mountain", 4);
            own.hand = vec!["Forest".into(); 7];
            opp.hand = ["Forest", "Shock", "Bear Cub", "Decree of Pain"]
                .iter()
                .cycle()
                .take(n)
                .map(|s| s.to_string())
                .collect();
        }
        "sds-drivnod" => {
            own.add("Drivnod, Carnage Dominus", 1);
            own.add("Doomed Dissenter", n);
            own.hand.push("Decree of Pain".into());
        }
        "sds-riku" => {
            own.add("Riku of Many Paths", 1);
            own.hand.push("Moment of Reckoning".into());
            opp.add("Gray Ogre", n);
        }
        "sds-bill" => {
            own.add("Bristly Bill, Spine Sower", 1);
            own.add("Doubling Season", 1);
            own.add("Gray Ogre", n);
            own.hand.push("Forest".into());
        }
        "sds-sisay" => {
            own.add("Sisay, Weatherlight Captain", 1);
            for land in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
                own.add(land, 1);
            }
            own.battlefield.extend(hob::distinct_cards(n, |c| {
                c.types.is_creature()
                    && c.supertypes.iter().any(|s| s == "Legendary")
                    && c.mana_cost
                        .as_ref()
                        .is_some_and(|cost| cost.color_bits().count_ones() >= 2)
                    && c.name != "Sisay, Weatherlight Captain"
                    && c.power.unwrap_or(0) > 0
                    && c.toughness.unwrap_or(0) > 0
                    && c.statics.is_empty()
            }));
            own.library_top = ["Sol Ring", "Rhys the Redeemed"]
                .iter()
                .cycle()
                .take(40)
                .map(|s| s.to_string())
                .collect();
        }
        "sds-stella" => {
            own.add("Stella Lee, Wild Card", 1);
            own.add("Mountain", n + 1);
            own.hand = vec!["Shock".into(); n];
            opp.add("Gray Ogre", n);
        }
        _ => unreachable!(),
    }
    opp.add("Mountain", 1);
    if name != "sds-triplets" {
        opp.hand.push("Lightning Bolt".into());
    }
}

pub(super) fn prepare(recipe: &Recipe, env: &mut Env) {
    if recipe.state == "sds-rishkar" {
        env.fixture_game_mut().mana_payment[0] = managym::state::player::ManaPayment::Manual;
    }
    let state = &mut *env.fixture_game_mut().state;
    let mana = match recipe.state.as_str() {
        "sds-bill" => "3GG",
        "sds-drivnod" => "6BB",
        "sds-sisay" => "WUBRG",
        "sds-riku" => "3WWBB",
        _ => "",
    };
    state.players[0].mana_pool.add(&Mana::parse(mana), None);
    for permanent in state.permanents.iter_mut().flatten() {
        permanent.without_continuous_control = false;
        if matches!(recipe.state.as_str(), "sds-bill" | "sds-rishkar")
            && state.objects[permanent.object.slot()].name == "Gray Ogre"
        {
            permanent.change_counters(CounterKind::PlusOnePlusOne, 1);
            permanent.change_counters(CounterKind::Quest, 1);
        }
    }
}

pub(super) fn checkpoints(root: &Env, recipe: &Recipe) -> Vec<(String, Env)> {
    let mut env = root.fork().unwrap();
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    match recipe.state.as_str() {
        "sds-triplets" => {
            env = until(env, "opposing hand open", |e| {
                let offered = actions(e);
                let game = e.fixture_game_mut();
                game.active_player() == PlayerId(0) && offered.iter().any(|a| matches!(a, Action::PlayLand {object,..} if game.state[*object].owner == PlayerId(1)))
            });
            // The intervening cleanup can trim the larger hands. Restore both
            // seats at the priority window where the permission actually applies.
            for (seat, setup) in recipe.seats.iter().enumerate() {
                env.scenario_clear_hand(seat).unwrap();
                for card in &setup.hand {
                    env.scenario_force_card_in_hand(seat, card).unwrap();
                }
            }
            env.scenario_refresh().unwrap();
        }
        "sds-rishkar" => cast(&mut env, "Craw Wurm"),
        "sds-drivnod" => {
            cast(&mut env, "Decree of Pain");
            env = before_resolution(env, false);
        }
        "sds-riku" => {
            cast(&mut env, "Moment of Reckoning");
            for _ in 0..4 {
                choose(&mut env, |a| {
                    matches!(a, Action::ChooseMode { mode: 0, .. })
                });
            }
            for _ in 0..4 {
                choose(&mut env, |a| {
                    matches!(
                        a,
                        Action::ChooseTarget {
                            target: Target::Permanent(_),
                            ..
                        }
                    )
                });
            }
            assert_eq!(env.action_space_kind(), Some(ActionSpaceKind::Modal));
        }
        "sds-bill" | "sds-sisay" => {
            let name = if recipe.state == "sds-bill" {
                "Bristly Bill, Spine Sower"
            } else {
                "Sisay, Weatherlight Captain"
            };
            let id = permanent(&mut env, name);
            env = until(env, "controller activation", |e| {
                actions(e).iter().any(
                    |a| matches!(a, Action::ActivateAbility {permanent,..} if *permanent == id),
                )
            });
            if recipe.state == "sds-bill" {
                let mut landfall = env.fork().unwrap();
                choose(&mut landfall, |a| matches!(a, Action::PlayLand { .. }));
                points.push((
                    "landfall-target".into(),
                    advance_to(landfall, ActionSpaceKind::ChooseTarget),
                ));
            }
            choose(
                &mut env,
                |a| matches!(a, Action::ActivateAbility {permanent,..} if *permanent == id),
            );
            env = before_resolution(env, false);
        }
        "sds-stella" => {
            let id = permanent(&mut env, "Stella Lee, Wild Card");
            for _ in 0..recipe.size {
                env = until(env, "next Shock", |e| {
                    e.current_agent_index().unwrap() == 0
                        && actions(e)
                            .iter()
                            .any(|a| matches!(a, Action::CastSpell { .. }))
                });
                cast(&mut env, "Shock");
                choose(&mut env, |a| {
                    matches!(
                        a,
                        Action::ChooseTarget {
                            target: Target::Player(PlayerId(1)),
                            ..
                        }
                    )
                });
            }
            env = until(env, "Stella copy activation", |e| {
                actions(e).iter().any(
                    |a| matches!(a, Action::ActivateAbility {permanent,..} if *permanent == id),
                )
            });
            choose(
                &mut env,
                |a| matches!(a, Action::ActivateAbility {permanent,..} if *permanent == id),
            );
            env = advance_to(env, ActionSpaceKind::ChooseTarget);
            let spells = actions(&mut env)
                .iter()
                .filter(|a| {
                    matches!(
                        a,
                        Action::ChooseTarget {
                            target: Target::StackSpell(_),
                            ..
                        }
                    )
                })
                .count();
            assert_eq!(spells, recipe.size);
            points.push(("copy-target".into(), env.fork().unwrap()));
            choose(&mut env, |a| {
                matches!(
                    a,
                    Action::ChooseTarget {
                        target: Target::StackSpell(_),
                        ..
                    }
                )
            });
            env = until(env, "new targets for the copy", |e| {
                actions(e).iter().any(|a| {
                    matches!(
                        a,
                        Action::ChooseTarget {
                            target: Target::Permanent(_),
                            ..
                        }
                    )
                })
            });
        }
        _ => unreachable!(),
    }
    let label = match recipe.state.as_str() {
        "sds-drivnod" | "sds-bill" | "sds-sisay" => "resolution",
        "sds-triplets" => "opposing-hand",
        "sds-rishkar" => "payment",
        "sds-riku" => "trigger-modes",
        "sds-stella" => "retarget",
        _ => unreachable!(),
    };
    points.push((label.into(), env));
    points
}
