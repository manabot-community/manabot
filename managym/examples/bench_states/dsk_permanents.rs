use super::{
    actions, before_resolution, follow,
    msh::{choose, permanent},
    reach, settle, Action, Env, PlayerId, Recipe, Seat, State, Target, ZoneType,
};
use managym::{
    flow::cast_permission::PlayGrant,
    state::{
        card::PrintedCharacteristics,
        mana::Mana,
        permanent::{Designation, ValueChoice},
        permission::{PlayDuration, PlayTerms},
        player::ManaPayment,
    },
};

const FOYER: &str = "Charred Foyer // Warped Space";
const ELEVATOR: &str = "Central Elevator // Promising Stairs";
const POOL: &str = "Bottomless Pool // Locker Room";
const LEYLINE: &str = "Leyline of Transformation";

pub(super) const STATES: &[State] = &[
    State::new("transformation-zones", "Leyline naming Ally beside Hakoda with N creatures each in hand, graveyard and library"),
    State::new("warped-exile", "N unlocked Warped Spaces, N playable exiled spells and N cleave spells beside Leyline of Mutation. Compare one unlocked Warped Space"),
    State::new("elevator-search", "Central Elevator searches N pairs of Rooms beside N partially unlocked Rooms and Keys"),
    State::new("footage-manifests", "Found Footage facing N opposing manifests beside Growing Dread and Threats Around Every Corner"),
    State::new("shredder-mill", "Traumatize mills N lands at once beside Hedge Shredder"),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    a.hand.push("Plains".into());
    // Leave the opponent a response so the final pass is measurable.
    if matches!(name, "shredder-mill" | "elevator-search") {
        b.add("Mountain", 1);
        b.hand.push("Lightning Bolt".into());
    }
    match name {
        "transformation-zones" => {
            a.add(LEYLINE, 1);
            a.add("Hakoda, Selfless Commander", 1);
            a.hand.extend(vec!["Gray Ogre".into(); n]);
            a.graveyard = vec!["Hill Giant".into(); n];
            a.library_top = vec!["Craw Wurm".into(); n];
        }
        "warped-exile" => {
            a.add(FOYER, n);
            a.add("Leyline of Mutation", 1);
            a.hand.extend(vec!["Gray Ogre".into(); n]);
            a.hand.extend(vec!["Fierce Retribution".into(); n]);
            b.add("Hill Giant", 1);
        }
        "elevator-search" => {
            a.add(FOYER, n);
            a.add("Keys to the House", 2);
            a.add(ELEVATOR, 1);
            a.hand.push(ELEVATOR.into());
            a.library_top = [POOL, FOYER]
                .into_iter()
                .cycle()
                .take(2 * n)
                .map(String::from)
                .collect();
        }
        "footage-manifests" => {
            a.add("Found Footage", 1);
            b.add("Growing Dread", 1);
            b.add("Threats Around Every Corner", 1);
            b.add("Gray Ogre", n);
        }
        "shredder-mill" => {
            a.add("Hedge Shredder", 1);
            a.hand.push("Traumatize".into());
            a.library_top = vec!["Forest".into(); 2 * n];
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let player = PlayerId(0);
    let pool = match r.state.as_str() {
        "transformation-zones" => {
            let id = permanent(env, LEYLINE);
            env.fixture_game_mut().state.permanents[id]
                .as_mut()
                .unwrap()
                .chosen = Some(ValueChoice::CreatureType("Ally".into()).into());
            "4GGR"
        }
        "elevator-search" | "warped-exile" => {
            let warped = r.state == "warped-exile";
            let g = env.fixture_game_mut();
            // Rooms enter locked when injected. Set the designations and their visible face together.
            let state = &mut *g.state;
            for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
                let obj = &mut state.objects[p.object.slot()];
                if !obj.retained_definition().1.is_room_card() {
                    continue;
                }
                let left = warped;
                let right = warped || obj.retained_definition().1.name == ELEVATOR || i % 2 == 0;
                p.set_designation(Designation::LeftDoorUnlocked, left);
                p.set_designation(Designation::RightDoorUnlocked, right);
                obj.show_room_doors(left, right);
            }
            if warped {
                for id in g.state.zones.zone_objects(ZoneType::Hand, player).to_vec() {
                    if g.state[id].name == "Gray Ogre" {
                        let exiled = g.move_object(id, ZoneType::Exile);
                        g.state.cast_permissions.grant(PlayGrant::new(
                            exiled,
                            player,
                            PlayDuration::ThroughYourNextTurn,
                            PlayTerms::default(),
                        ));
                    }
                }
                "5WWUBRG"
            } else {
                "8UU"
            }
        }
        "footage-manifests" => {
            let state = &mut *env.fixture_game_mut().state;
            for p in state.permanents.iter_mut().flatten() {
                let obj = &mut state.objects[p.object.slot()];
                if obj.name == "Gray Ogre" {
                    p.entered_face_down = true;
                    obj.turn_face_down(PrintedCharacteristics::face_down().clone());
                }
            }
            "2"
        }
        "shredder-mill" => {
            let g = env.fixture_game_mut();
            let lib = g.state.zones.zone_objects(ZoneType::Library, player);
            let excess = lib.len() - 2 * r.size;
            for id in lib.to_vec().into_iter().take(excess) {
                g.move_object(id, ZoneType::Exile);
            }
            "3UU"
        }
        _ => unreachable!(),
    };
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "warped-exile" => {
            // Same spells, Rooms and play permissions. One red mana keeps
            // the locked {4}{R}{R} doors out of the action list.
            let mut one = root.fork().unwrap();
            let state = &mut *one.fixture_game_mut().state;
            let rooms = state
                .permanents
                .iter_mut()
                .flatten()
                .filter(|p| p.has_designation(Designation::RightDoorUnlocked));
            for p in rooms.skip(1) {
                p.set_designation(Designation::RightDoorUnlocked, false);
                state.objects[p.object.slot()].show_room_doors(true, false);
            }
            one.scenario_refresh().unwrap();
            assert_eq!(one.action_count().unwrap(), root.action_count().unwrap());
            points.push(("one-grant".into(), one));
        }
        "shredder-mill" => {
            let mut cast = follow(root, &[("cast", 0)]);
            choose(&mut cast, |a| {
                matches!(
                    a,
                    Action::ChooseTarget {
                        target: Target::Player(PlayerId(0)),
                        ..
                    }
                )
            });
            let mill = before_resolution(cast, false);
            let trigger = before_resolution(follow(&mill, &[("resolve", 0)]), false);
            let mut result = settle(trigger.fork().unwrap());
            assert_eq!(
                result
                    .fixture_game_mut()
                    .state
                    .permanents
                    .iter()
                    .flatten()
                    .filter(|p| p.tapped)
                    .count(),
                r.size
            );
            points.push(("resolution".into(), mill));
            points.push(("resolution-trigger".into(), trigger));
        }
        "elevator-search" => {
            let cast = before_resolution(follow(root, &[("cast", 0)]), false);
            let search = before_resolution(follow(&cast, &[("resolve", 0)]), false);
            let mut picks = follow(&search, &[("resolve", 0)]);
            assert!(actions(&mut picks)
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. })));
            points.push(("resolution".into(), search));
            points.push(("pick".into(), picks));
            let upkeep = before_resolution(reach(root, "upkeep-triggers"), false);
            points.push(("surveil".into(), follow(&upkeep, &[("resolve", 0)])));
        }
        _ => {}
    }
    points
}

#[test]
fn transformation_makes_the_library_top_castable() {
    let mut env = super::build(&super::recipe("transformation-zones", 4));
    let offers = actions(&mut env);
    let state = &env.fixture_game_mut().state;
    assert!(offers
        .iter()
        .any(|a| matches!(a, Action::CastSpell { object, .. }
        if state.zones.zone_of(*object) == Some(ZoneType::Library))));
}
