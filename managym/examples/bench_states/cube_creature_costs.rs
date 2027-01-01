use super::{
    actions, before_resolution, follow, msh::permanent, until, Action, ActionSpaceKind,
    CounterKind, Env, PlayerId, Recipe, Seat, State, ZoneType,
};
use managym::state::{card::Keyword, mana::Mana, permanent::ValueChoice, player::ManaPayment};
use std::sync::Arc;

pub(super) const STATES: &[State] = &[
    State::new("anger-control", "Two graveyards of 3N lands, a Mountain and four Ogres"),
    State::new("anger-single", "One Anger among 6N graveyard cards"),
    State::new("anger-four", "Four Angers among 6N graveyard cards"),
    State::new("viper-count", "Rottenmouth Viper with four floating mana, N Citizens and a Treasure as the only black source"),
    State::new("viper-blight", "N blight counters against N creatures and N cards in hand"),
    State::new("regent-delve", "Murktide Regent with N instants and one sorcery available for delve"),
    State::new("regent-exile", "Lantern of the Lost exiles N instants beside two Murktide Regents"),
    State::new("artist-guardian", "Day of Judgment kills N Hill Giants, two Blood Artists and two Caldaia Guardians"),
    State::new("peacekeeper-tax", "Two Peacekeepers name Timeless Dragon with N copies in hand and graveyard and N Scrap Compactors"),
    State::new("witch-storm", "Empty the Warrens after N spells beside Sedgemoor Witch"),
    State::new("elf-cascade", "Bloodbraid Elf cascades through N Forests to Gray Ogre"),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let [s, opp] = seats;
    opp.add("Mountain", 1);
    opp.hand.push("Lightning Bolt".into());
    // Keep an active-player priority checkpoint after the stack empties.
    if matches!(
        name,
        "artist-guardian" | "regent-exile" | "witch-storm" | "viper-blight"
    ) {
        s.hand.push("Island".into());
    }
    match name {
        "anger-control" | "anger-single" | "anger-four" => {
            s.add("Mountain", 1);
            s.add("Gray Ogre", 4);
            s.graveyard = vec!["Forest".into(); 3 * n];
            opp.graveyard = s.graveyard.clone();
            let count = match name {
                "anger-four" => 4,
                "anger-single" => 1,
                _ => 0,
            };
            s.graveyard.truncate(3 * n - count);
            s.hand = vec!["Anger".into(); count];
        }
        "viper-count" => {
            s.hand.push("Rottenmouth Viper".into());
            s.tokens = vec!["token.citizen_1_1_gw".into(); n];
            s.tokens.push("token.treasure".into());
        }
        "viper-blight" => {
            s.hand.push("Rottenmouth Viper".into());
            opp.battlefield.extend(super::hob::vanilla_creatures(n));
            opp.hand.extend(std::iter::repeat_n("Forest".into(), n - 1));
        }
        "regent-delve" => {
            s.hand.push("Murktide Regent".into());
            s.graveyard = vec!["Lightning Bolt".into(); n];
            s.graveyard.push("Crash Through".into());
        }
        "regent-exile" => {
            s.add("Murktide Regent", 2);
            s.add("Lantern of the Lost", 1);
            s.graveyard = vec!["Lightning Bolt".into(); n];
        }
        "artist-guardian" => {
            s.add("Blood Artist", 2);
            s.add("Caldaia Guardian", 2);
            s.add("Hill Giant", n);
            s.hand.push("Day of Judgment".into());
        }
        "peacekeeper-tax" => {
            s.add("Anointed Peacekeeper", 2);
            s.add("Scrap Compactor", n);
            s.hand = vec!["Timeless Dragon".into(); n];
            s.graveyard = s.hand.clone();
        }
        "witch-storm" => {
            s.add("Sedgemoor Witch", 1);
            s.hand.push("Empty the Warrens".into());
        }
        "elf-cascade" => {
            s.hand.push("Bloodbraid Elf".into());
            s.library_top.push("Gray Ogre".into());
            s.library_top
                .extend(std::iter::repeat_n("Forest".into(), n));
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(recipe: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let pool = match recipe.state.as_str() {
        "anger-single" | "anger-four" => {
            // A direct zone insertion would skip the static's entry timestamp.
            for card in g
                .state
                .zones
                .zone_objects(ZoneType::Hand, PlayerId(0))
                .to_vec()
            {
                g.move_object(card, ZoneType::Graveyard);
            }
            return;
        }
        "viper-count" => "4",
        "viper-blight" => "5B",
        "regent-delve" => "UU",
        "regent-exile" => "1",
        "artist-guardian" => {
            for player in g.state.players.iter_mut() {
                player.life = 100 + 4 * recipe.size as i32;
            }
            "2WW"
        }
        "peacekeeper-tax" => {
            for p in g.state.permanents.iter_mut().flatten().take(2) {
                p.chosen = Some(Arc::new(ValueChoice::CardName("Timeless Dragon".into())));
            }
            "8WW"
        }
        "witch-storm" => {
            Arc::make_mut(&mut g.state.turn.casts).unidentified[0] = recipe.size as u32;
            "3R"
        }
        "elf-cascade" => "2RG",
        _ => return,
    };
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    let name = r.state.as_str();
    if name.starts_with("anger-") {
        let env = &mut points[0].1;
        let id = permanent(env, "Gray Ogre");
        assert_eq!(
            env.fixture_game_mut()
                .characteristics(id)
                .keywords
                .has(Keyword::Haste),
            name != "anger-control"
        );
        return points;
    }
    if name == "peacekeeper-tax" {
        return points;
    }
    let kind = if name == "regent-exile" {
        "activate"
    } else {
        "cast"
    };
    let mut cast = follow(root, &[(kind, 0)]);
    match name {
        "viper-count" => {
            assert_eq!(actions(&mut cast).len(), r.size);
            points.push(("counts".into(), cast));
        }
        "regent-delve" => points.push(("delve".into(), cast)),
        "witch-storm" | "elf-cascade" => {
            let depth = if name == "witch-storm" { 3 } else { 2 };
            let trigger = until(cast, "trigger pass", |e| {
                let g = e.fixture_game_mut();
                g.state.stack_objects.len() == depth && g.state.priority.consecutive_passes == 1
            });
            let label = if name == "witch-storm" {
                "resolve-batch"
            } else {
                "resolution-trigger"
            };
            points.push((label.into(), trigger));
        }
        "viper-blight" => {
            let spell = before_resolution(cast, false);
            let mut trigger = before_resolution(follow(&spell, &[("resolve", 0)]), false);
            let id = permanent(&mut trigger, "Rottenmouth Viper");
            trigger.fixture_game_mut().state.permanents[id]
                .as_mut()
                .unwrap()
                .change_counters(CounterKind::Blight, r.size as i32 - 1);
            let mut pick = follow(&trigger, &[("resolve", 0)]);
            assert_eq!(
                pick.action_space_kind(),
                Some(ActionSpaceKind::LookAndSelect)
            );
            points.push(("resolve-batch".into(), trigger.fork().unwrap()));
            points.push(("resolution-trigger".into(), trigger));
            points.push(("first".into(), pick.fork().unwrap()));
            for _ in 1..r.size {
                let index = actions(&mut pick)
                    .iter()
                    .position(|a| matches!(a, Action::SelectCard { .. }))
                    .unwrap();
                pick.step(index as i64).unwrap();
            }
            points.push(("last".into(), pick));
        }
        _ => {
            let resolution = before_resolution(cast, false);
            let order = follow(&resolution, &[("resolve", 0)]);
            points.push(("resolve-batch".into(), resolution.fork().unwrap()));
            points.push(("resolution".into(), resolution));
            points.push(("order".into(), order));
        }
    }
    points
}
