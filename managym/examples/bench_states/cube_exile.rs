use super::{
    actions, before_resolution, combat, follow,
    msh::{choose, permanent},
    settle, Action, Env, PlayerId, Recipe, Seat, State, ZoneType,
};
use managym::{
    flow::{
        cast_permission::FaceDownExile,
        trigger::{ExileLink, ExileReturn},
    },
    state::{ability::AbilitySet, mana::Mana, player::ManaPayment},
};

pub(super) const STATES: &[State] = &[
    State::new(
        "squad-entries",
        "Securitron Squadron creates N copies beside one other Squadron",
    ),
    State::new("chalice-count", "Everflowing Chalice with 2N lands"),
    State::new("infiltrator-count", "Sicarian Infiltrator with 2N+3 lands"),
    State::new(
        "foundry-sacrifice",
        "Thopter Foundry beside N artifacts and N Thopter tokens",
    ),
    State::new(
        "hearse-exile",
        "Unlicensed Hearse with N linked cards and N cards in each graveyard",
    ),
    State::new(
        "ginger-blocks",
        "N Gingerbrute tokens activate their evasion before attacking",
    ),
    State::new("courier-return", "Bomat Courier returns N face-down cards"),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let [s, o] = seats;
    o.add("Mountain", 1);
    o.hand.push("Lightning Bolt".into());
    match name {
        "squad-entries" => {
            s.add("Securitron Squadron", 1);
            s.hand.push("Securitron Squadron".into());
        }
        "chalice-count" => {
            s.add("Forest", 2 * n);
            s.hand.push("Everflowing Chalice".into());
        }
        "infiltrator-count" => {
            s.add("Island", 2 * n + 3);
            s.hand.push("Sicarian Infiltrator".into());
        }
        "foundry-sacrifice" => {
            s.add("Thopter Foundry", 1);
            s.add("Triplicate Titan", n);
            s.cycle(&["token.thopter_1_1_u_flying"], n);
        }
        "hearse-exile" => {
            s.add("Unlicensed Hearse", 1);
            s.fill_graveyard(n);
            o.fill_graveyard(n);
        }
        "ginger-blocks" => {
            s.add("Ginger, Queen of Sweets", 1);
            s.cycle(&["token.gingerbrute"], n);
            o.add("Gingerbrute", 1);
            o.add("Gray Ogre", 1);
        }
        "courier-return" => s.add("Bomat Courier", 1),
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    env.fixture_game_mut().mana_payment[0] = ManaPayment::Auto;
    let pool = match r.state.as_str() {
        "squad-entries" => format!("{}W", 3 * r.size + 1),
        "ginger-blocks" => "C".repeat(r.size),
        "foundry-sacrifice" => "C".into(),
        "hearse-exile" | "courier-return" => {
            let hidden = r.state == "courier-return";
            // Seed previous activations or attacks outside the timed decision.
            let id = permanent(
                env,
                if hidden {
                    "Bomat Courier"
                } else {
                    "Unlicensed Hearse"
                },
            );
            let g = env.fixture_game_mut();
            let source = g.state.permanents[id].as_ref().unwrap().object;
            let ability_set = AbilitySet::Printed(g.state[source].definition_id);
            let turn = g.state.turn.turn_number;
            for _ in 0..r.size {
                let id = g.state.zones.zone_objects(ZoneType::Library, PlayerId(0))[0];
                let object = g.move_object(id, ZoneType::Exile);
                g.state.exile_links.push(ExileLink {
                    source,
                    ability_set,
                    exiled_object: object,
                    turn,
                    returns: ExileReturn::Never,
                });
                if hidden {
                    g.state.fixture_face_down_exile_mut().push(FaceDownExile {
                        object,
                        viewer: None,
                        ends_this_turn: false,
                        condition: None,
                    });
                }
            }
            "R".into()
        }
        _ => return,
    };
    env.fixture_game_mut().state.players[0]
        .mana_pool
        .add(&Mana::parse(&pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "squad-entries" | "chalice-count" | "infiltrator-count" => {
            let mut e = follow(root, &[("cast", 0)]);
            rows.push(("count".into(), e.fork().unwrap()));
            choose(
                &mut e,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == r.size),
            );
            if r.state == "squad-entries" {
                let spell = before_resolution(e, false);
                let trigger = before_resolution(follow(&spell, &[("resolve", 0)]), false);
                let mut order = follow(&trigger, &[("resolve", 0)]);
                assert_eq!(actions(&mut order).len(), (r.size + 2) * r.size);
                rows.push(("resolution".into(), trigger));
                rows.push(("order".into(), order));
            }
        }
        "ginger-blocks" => {
            let mut e = root.fork().unwrap();
            let ids: Vec<_> = {
                let g = e.fixture_game_mut();
                g.state
                    .permanents
                    .iter()
                    .flatten()
                    .filter(|p| {
                        g.state[p.object].name == "Gingerbrute" && p.controller == PlayerId(0)
                    })
                    .map(|p| g.state.permanent_of(p.object).unwrap())
                    .collect()
            };
            assert_eq!(ids.len(), r.size);
            for id in ids {
                choose(
                    &mut e,
                    |a| matches!(a, Action::ActivateAbility { permanent, ability_index: 0, .. } if *permanent == id),
                );
                e = settle(e);
            }
            rows.push(("blocks".into(), combat(&e, true).unwrap()));
        }
        "foundry-sacrifice" => rows.push(("sacrifice".into(), follow(root, &[("activate", 0)]))),
        "courier-return" | "hearse-exile" => {
            let mut e = follow(root, &[("activate", 0)]);
            if r.state == "hearse-exile" {
                rows.push(("targets".into(), e.fork().unwrap()));
                for _ in 0..2 {
                    choose(&mut e, |a| matches!(a, Action::ChooseTarget { .. }));
                }
            }
            let resolution = before_resolution(e, false);
            let mut after = follow(&resolution, &[("resolve", 0)]);
            if r.state == "courier-return" {
                assert_eq!(
                    after
                        .fixture_game_mut()
                        .state
                        .zones
                        .zone_objects(ZoneType::Hand, PlayerId(0))
                        .len(),
                    r.size
                );
            } else {
                let id = permanent(&mut after, "Unlicensed Hearse");
                assert_eq!(
                    after.fixture_game_mut().characteristics(id).pt().0,
                    r.size as i32 + 2
                );
            }
            rows.push(("resolution".into(), resolution));
        }
        _ => unreachable!(),
    }
    rows
}
