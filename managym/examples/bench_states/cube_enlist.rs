use super::{
    actions, advance_to, before_resolution, combat, follow, msh::choose, settle, Action,
    ActionSpaceKind, Env, Recipe, Seat, State,
};
use managym::{
    flow::trigger::{ExileLink, ExileReturn},
    state::{
        ability::AbilitySet, game_object::PlayerId, mana::Mana, permanent::CounterKind,
        player::ManaPayment, zone::ZoneType,
    },
};

pub(super) const STATES: &[State] = &[
    State::new(
        "triplets-entry",
        "Gruff Triplets creates two copies beside N Triplets",
    ),
    State::new(
        "dancers-eerie",
        "Ghostly Dancers creates a Spirit beside N locked Rooms as Phyrexian Arena enters",
    ),
    State::new(
        "guardian-enlist",
        "N Guardians attack with N Gray Ogres available to enlist",
    ),
    State::new(
        "guardian-tax",
        "N Guardians attack through Dáin with N Llanowar Elves and a spare Forest",
    ),
    State::new(
        "brewmaster-food",
        "N Foods each gain firebreathing from N linked Shivan Dragons",
    ),
    State::new(
        "fleshraker-spawn",
        "N Fleshrakers and N Spawn when Sol Ring is cast",
    ),
    State::new(
        "larcenist-targets",
        "Kitesail Larcenist enters with N other creatures on each side",
    ),
    State::new("triplets-death", "Doom Blade kills one of N Gruff Triplets"),
    State::new(
        "dancers-rooms",
        "Ghostly Dancers enters with N fully locked Rooms",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.hand.push("Lightning Bolt".into());
    match name {
        "guardian-enlist" | "guardian-tax" => {
            a.add("Guardian of New Benalia", n);
            if name == "guardian-tax" {
                a.add("Llanowar Elves", n);
                a.add("Forest", 1);
                b.add("Dáin, Lord of the Iron Hills", 1);
            } else {
                a.add("Gray Ogre", n);
            }
        }
        "brewmaster-food" => {
            a.add("Hazel's Brewmaster", 1);
            a.cycle(&["token.food"], n);
            a.graveyard = vec!["Shivan Dragon".into(); n];
        }
        "fleshraker-spawn" => {
            a.add("Glaring Fleshraker", n);
            a.cycle(&["token.eldrazi_spawn"], n);
            a.hand.push("Sol Ring".into());
        }
        "larcenist-targets" => {
            a.add("Gray Ogre", n);
            b.add("Gray Ogre", n);
            a.hand.push("Kitesail Larcenist".into());
            a.hand.push("Lightning Bolt".into());
        }
        "triplets-entry" => {
            a.add("Gruff Triplets", n);
            a.hand.push("Gruff Triplets".into());
        }
        "dancers-eerie" => {
            a.add("Ghostly Dancers", 1);
            a.add("Unholy Annex // Ritual Chamber", n);
            a.hand.push("Phyrexian Arena".into());
        }
        "triplets-death" => {
            a.add("Gruff Triplets", n);
            a.hand.push("Doom Blade".into());
        }
        "dancers-rooms" => {
            a.add("Unholy Annex // Ritual Chamber", n);
            a.hand.push("Ghostly Dancers".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    g.state.players[1].mana_pool.add(&Mana::parse("R"), None);
    // Keep each candidate distinct under interchangeable-action pruning.
    for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
        p.change_counters(CounterKind::Charge, i as i32);
    }
    if r.state == "fleshraker-spawn" {
        // The Spawn predate the Fleshrakers in this position.
        g.state.pending_triggers.clear();
    }
    if r.state == "guardian-tax" {
        g.state.players[1].enduring_story = true;
    }
    if r.state == "brewmaster-food" {
        let source = g.state.zones.battlefield_objects(PlayerId(0))[0];
        let ability_set = AbilitySet::Printed(g.state[source].definition_id);
        let turn = g.state.turn.turn_number;
        for card in g
            .state
            .zones
            .zone_objects(ZoneType::Graveyard, PlayerId(0))
            .to_vec()
        {
            let exiled_object = g.move_object(card, ZoneType::Exile);
            g.state.exile_links.push(ExileLink {
                source,
                ability_set,
                exiled_object,
                turn,
                returns: ExileReturn::Never,
            });
        }
    }
    if !matches!(
        r.state.as_str(),
        "guardian-enlist" | "guardian-tax" | "fleshraker-spawn"
    ) {
        g.state.players[0]
            .mana_pool
            .add(&Mana::parse("WWWWUUBBRRGGG"), None);
    }
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = Vec::new();
    let n = r.size;
    match r.state.as_str() {
        "guardian-enlist" | "guardian-tax" => {
            let mut e = combat(root, false).unwrap();
            while e.action_space_kind() == Some(ActionSpaceKind::DeclareAttacker) {
                let Action::DeclareAttacker { permanent, .. } = actions(&mut e)[0] else {
                    unreachable!()
                };
                let g = e.fixture_game_mut();
                let object = g.state.permanents[permanent].as_ref().unwrap().object;
                let guardian = g.state[object].name == "Guardian of New Benalia";
                choose(
                    &mut e,
                    |a| matches!(a, Action::DeclareAttacker { attack, .. } if attack.is_some() == guardian),
                );
            }
            for i in 0..n {
                assert_eq!(
                    actions(&mut e)
                        .iter()
                        .filter(|a| matches!(a, Action::SelectCard { .. }))
                        .count(),
                    n
                );
                if i == 0 {
                    rows.push(("first".into(), e.fork().unwrap()));
                }
                if i + 1 == n {
                    rows.push(("last".into(), e));
                    break;
                }
                choose(&mut e, |a| matches!(a, Action::Decline { .. }));
            }
        }
        "brewmaster-food" => {
            let mut e = root.fork().unwrap();
            assert_eq!(
                actions(&mut e)
                    .iter()
                    .filter(|a| matches!(a, Action::ActivateAbility { .. }))
                    .count(),
                n * (n + 1)
            );
            rows.push(("priority".into(), e));
        }
        "fleshraker-spawn" => {
            rows.push(("priority".into(), root.fork().unwrap()));
            let mut e = follow(root, &[("cast", 0)]);
            for _ in 0..n {
                if e.action_space_kind() != Some(ActionSpaceKind::OrderTriggers) {
                    break;
                }
                e.step(0).unwrap();
            }
            assert_eq!(e.fixture_game_mut().state.stack_objects.len(), n + 1);
            if e.fixture_game_mut().state.priority.consecutive_passes == 0 {
                choose(&mut e, |a| matches!(a, Action::PassPriority { .. }));
            }
            rows.push(("resolution".into(), e));
        }
        "larcenist-targets" => {
            let mut e = advance_to(follow(root, &[("cast", 0)]), ActionSpaceKind::ChooseTarget);
            for label in ["own", "opponent"] {
                assert_eq!(
                    actions(&mut e)
                        .iter()
                        .filter(|a| matches!(a, Action::ChooseTarget { .. }))
                        .count(),
                    n
                );
                rows.push((label.into(), e.fork().unwrap()));
                choose(&mut e, |a| matches!(a, Action::ChooseTarget { .. }));
            }
            rows.push(("treasures".into(), settle(e)));
        }
        "triplets-entry" | "dancers-eerie" | "triplets-death" => {
            let e = before_resolution(follow(root, &[("cast", 0)]), false);
            rows.push(("resolution".into(), e.fork().unwrap()));
            rows.push((
                "resolution-trigger".into(),
                before_resolution(follow(&e, &[("resolve", 0)]), false),
            ));
        }
        "dancers-rooms" => {
            let mut e = advance_to(follow(root, &[("cast", 0)]), ActionSpaceKind::LookAndSelect);
            assert_eq!(
                actions(&mut e)
                    .iter()
                    .filter(|a| matches!(a, Action::SelectCard { .. }))
                    .count(),
                n
            );
            rows.push(("rooms".into(), e.fork().unwrap()));
            choose(&mut e, |a| matches!(a, Action::SelectCard { .. }));
            assert_eq!(
                actions(&mut e)
                    .iter()
                    .filter(|a| matches!(a, Action::UnlockDoor { .. }))
                    .count(),
                2
            );
            rows.push(("doors".into(), e));
        }
        _ => unreachable!(),
    }
    rows
}
