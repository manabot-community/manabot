use super::{
    actions, before_resolution, default_content_pack, follow,
    msh::{choose, permanent},
    Action, ActionSpaceKind, AttachmentTarget, Env, PlayerId, Recipe, Seat, State, Target,
    ZoneType,
};
use managym::{
    flow::trigger::{ExileLink, ExileReturn},
    state::{ability::AbilitySet, mana::Mana, player::ManaPayment},
};

pub(super) const STATES: &[State] = &[
    State::sized(
        "refinery-wipe",
        "Ruinous Ultimatum destroys N Slagstone Refineries and N Juggernauts (2N² triggers)",
        &[2, 4, 8],
    ),
    State::sized(
        "sylex-lands",
        "Urza's Sylex leaves six of N lands per player and destroys N creatures",
        &[8, 16, 32],
    ),
    State::new(
        "brain-search",
        "The Stone Brain names Forest with N matches across three zones",
    ),
    State::sized(
        "altar-auto",
        "Wurmcoil Engine with N Transmogrant Altars, Swamps and Ogres, auto payment",
        &[2, 3, 4],
    ),
    State::sized(
        "altar-manual",
        "Wurmcoil Engine with N Transmogrant Altars, Swamps and Ogres, manual payment",
        &[2, 3, 4],
    ),
    State::sized(
        "wastes-payment",
        "Midnight Reaper with N Llanowar Wastes as the painland control",
        &[8, 16, 32],
    ),
    State::sized(
        "river-payment",
        "Midnight Reaper with N Underground Rivers",
        &[8, 16, 32],
    ),
    State::new(
        "suit-layers",
        "N Thran Power Suits and N Colossus Hammers on one Gray Ogre",
    ),
    State::sized(
        "matrix-goblins",
        "Krenko creates N Goblins beside N Symmetry Matrices and N Tocasia's Welcomes",
        &[2, 4, 8],
    ),
    State::new(
        "vigil-crypt",
        "Tormod's Crypt exiles N creatures beside N Thran Vigils",
    ),
    State::new(
        "anchor-offers",
        "The Temporal Anchor grants plays of N linked lands and spells",
    ),
    State::new(
        "saheeli-emblems",
        "N Saheeli, Filigree Master emblems with N Juggernauts and Wurmcoil Engine",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    if name != "sylex-lands" {
        b.add("Mountain", 1);
    }
    b.hand.push("Lightning Bolt".into());
    match name {
        "refinery-wipe" => {
            b.add("Slagstone Refinery", n);
            b.add("Juggernaut", n);
            a.hand.push("Ruinous Ultimatum".into());
        }
        "sylex-lands" => {
            a.add("Urza's Sylex", 1);
            a.add("Forest", n);
            b.add("Mountain", n);
            a.add("Gray Ogre", n);
        }
        "brain-search" => {
            a.add("The Stone Brain", 1);
            b.hand.extend(vec!["Forest".into(); n / 3]);
            b.graveyard = vec!["Forest".into(); n / 3];
            b.library_top = vec!["Forest".into(); n - 2 * (n / 3)];
        }
        "altar-auto" | "altar-manual" => {
            a.add("Transmogrant Altar", n);
            a.add("Swamp", n);
            a.add("Gray Ogre", n);
            a.hand.push("Wurmcoil Engine".into());
        }
        "river-payment" | "wastes-payment" => {
            a.add(
                if name == "river-payment" {
                    "Underground River"
                } else {
                    "Llanowar Wastes"
                },
                n,
            );
            a.hand.push("Midnight Reaper".into());
        }
        "suit-layers" => {
            a.add("Gray Ogre", 1);
            a.add("Thran Power Suit", n);
            a.add("Colossus Hammer", n);
        }
        "matrix-goblins" => {
            a.add("Krenko, Mob Boss", 1);
            a.add("Goblin Bushwhacker", n - 1);
            a.add("Symmetry Matrix", n);
            a.add("Tocasia's Welcome", n);
        }
        "vigil-crypt" => {
            a.add("Tormod's Crypt", 1);
            a.add("Thran Vigil", n);
            a.add("Gray Ogre", 1);
            a.graveyard = vec!["Gray Ogre".into(); n];
        }
        "anchor-offers" => {
            a.add("The Temporal Anchor", 1);
            a.graveyard = ["Forest", "Gray Ogre"]
                .into_iter()
                .cycle()
                .take(n)
                .map(String::from)
                .collect();
        }
        "saheeli-emblems" => {
            a.add("Juggernaut", n);
            a.graveyard = vec!["Saheeli, Filigree Master".into(); n];
            a.hand.push("Wurmcoil Engine".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, e: &mut Env) {
    let g = e.fixture_game_mut();
    let p = PlayerId(0);
    g.mana_payment[0] = if r.state == "altar-manual" {
        ManaPayment::Manual
    } else {
        ManaPayment::Auto
    };
    let pool = match r.state.as_str() {
        "refinery-wipe" => "RRWWWBB",
        "sylex-lands" => {
            // Give each land a distinct choice even with trivial skipping enabled.
            for (i, permanent) in g.state.permanents.iter_mut().flatten().enumerate() {
                permanent.change_counters(super::CounterKind::Charge, i as i32);
            }
            "2WW"
        }
        "brain-search" => "2",
        "suit-layers" => {
            let host = g.state.zones.battlefield_objects(p)[0];
            for id in g
                .state
                .zones
                .battlefield_objects(p)
                .to_vec()
                .into_iter()
                .skip(1)
            {
                let item = g.state.permanent_of(id).unwrap();
                g.state.permanents[item].as_mut().unwrap().attached_to =
                    Some(AttachmentTarget::Permanent(host));
            }
            return;
        }
        "anchor-offers" => {
            let source = g.state.zones.battlefield_objects(p)[0];
            let ability_set = AbilitySet::Printed(g.state[source].definition_id);
            let turn = g.state.turn.turn_number;
            for id in g.state.zones.zone_objects(ZoneType::Graveyard, p).to_vec() {
                let exiled_object = g.move_object(id, ZoneType::Exile);
                g.state.exile_links.push(ExileLink {
                    source,
                    ability_set,
                    turn,
                    exiled_object,
                    returns: ExileReturn::Never,
                });
            }
            "2R"
        }
        "saheeli-emblems" => {
            // Reuse the fixture's object slots and public IDs for command-zone emblems.
            for id in g.state.zones.zone_objects(ZoneType::Graveyard, p).to_vec() {
                let object = g.move_object(id, ZoneType::Command);
                g.state[object] = default_content_pack()
                    .instantiate_emblem("emblem.saheeli_filigree_master", p, g.state[object].id)
                    .unwrap();
            }
            "2"
        }
        _ => return,
    };
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    let name = r.state.as_str();
    match name {
        "suit-layers" => {
            let host = permanent(&mut e, "Gray Ogre");
            let n = r.size as i32;
            assert_eq!(
                e.fixture_game_mut().characteristics(host).power,
                2 + 10 * n + 2 * n * n
            );
            return rows;
        }
        "anchor-offers" => {
            assert_eq!(
                actions(&mut e)
                    .iter()
                    .filter(|a| matches!(a, Action::CastSpell { .. } | Action::PlayLand { .. }))
                    .count(),
                r.size
            );
            return rows;
        }
        "altar-auto" | "altar-manual" | "river-payment" | "wastes-payment" | "saheeli-emblems" => {
            if name == "saheeli-emblems" {
                let juggernaut = permanent(&mut e, "Juggernaut");
                assert_eq!(
                    e.fixture_game_mut().characteristics(juggernaut).power,
                    5 + r.size as i32
                );
            }
            let next = follow(root, &[("cast", 0)]);
            if name == "altar-manual" {
                rows.push(("payment".into(), next));
            }
            return rows;
        }
        "refinery-wipe" => e = follow(root, &[("cast", 0)]),
        _ => {
            let source = permanent(&mut e, &r.seats[0].battlefield[0]);
            choose(
                &mut e,
                |a| matches!(a,Action::ActivateAbility{permanent,..} if *permanent==source),
            );
            if name == "vigil-crypt" {
                let victim = PlayerId(0);
                choose(
                    &mut e,
                    |a| matches!(a,Action::ChooseTarget{target:Target::Player(p),..} if *p==victim),
                );
            }
        }
    }
    let pass = before_resolution(e, false);
    let mut next = follow(&pass, &[("resolve", 0)]);
    rows.push(("resolution".into(), pass));
    match name {
        "brain-search" => {
            rows.push(("name".into(), next.fork().unwrap()));
            for _ in 0..8 {
                let frame = next.semantic_decision_frame().unwrap();
                let i = frame
                    .offers
                    .iter()
                    .position(|o| {
                        o.label == "Name Forest"
                            || o.label
                                .strip_prefix("Names ")
                                .and_then(|s| s.split_once(" through "))
                                .is_some_and(|(lo, hi)| lo <= "Forest" && "Forest" <= hi)
                    })
                    .unwrap();
                let leaf = frame.offers[i].label == "Name Forest";
                next.step(i as i64).unwrap();
                if leaf {
                    break;
                }
            }
            for i in 0..4 {
                rows.push((format!("search-{i}"), next.fork().unwrap()));
                choose(&mut next, |a| matches!(a, Action::SelectCard { .. }));
            }
        }
        "sylex-lands" => {
            for i in 0..12 {
                if matches!(i, 0 | 6 | 11) {
                    rows.push((format!("keep-{i}"), next.fork().unwrap()));
                }
                assert_eq!(
                    next.action_count().unwrap(),
                    r.size - i % 6,
                    "{:?}",
                    actions(&mut next)
                );
                next.step(0).unwrap();
            }
        }
        _ => {
            assert_eq!(
                next.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            let n = r.size;
            assert_eq!(
                next.action_count().unwrap(),
                match name {
                    "refinery-wipe" => 2 * n * n,
                    "matrix-goblins" => n * n + n,
                    _ => n,
                }
            );
            rows.push(("order".into(), next));
        }
    }
    rows
}

#[test]
fn bro_artifacts_reach_their_decisions() {
    for state in STATES {
        let recipe = super::recipe(state.name, super::default_sizes(state.name)[0]);
        checkpoints(&super::build(&recipe), &recipe);
    }
}
