use super::{
    actions, advance_to, before_resolution, cube_wheels::resolution_path, damage, follow,
    msh::choose, msh_connive::cast, settle, Action, ActionSpaceKind, Env, PlayerId, Recipe, Seat,
    State, ZoneType,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "woe-end",
        "The End searches N Hill Giants in each of hand, graveyard and library",
    ),
    State::new(
        "woe-eerie",
        "Eerie Interference prevents damage to N blocked Ogres",
    ),
    State::new(
        "woe-crescendo",
        "Gnawing Crescendo triggers for N dying Ogres",
    ),
    State::new(
        "woe-ice",
        "Ice Out with N bargain candidates including the only two Treasures",
    ),
    State::new(
        "woe-farsight",
        "Bargained Farsight Ritual over N extra library cards",
    ),
    State::new(
        "woe-rowan",
        "Bargained Rowan's Grim Search over N extra library cards",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    let spell = match name {
        "woe-end" => {
            b.add("Hill Giant", 1);
            b.graveyard = vec!["Hill Giant".into(); n];
            b.hand.extend_from_slice(&b.graveyard);
            b.library_top.clone_from(&b.graveyard);
            "The End"
        }
        "woe-eerie" | "woe-crescendo" => {
            a.add("Gray Ogre", n);
            b.add("Hill Giant", n);
            a.add("Mountain", 1);
            a.hand.push("Lightning Bolt".into());
            if name == "woe-eerie" {
                "Eerie Interference"
            } else {
                "Gnawing Crescendo"
            }
        }
        "woe-ice" => {
            a.hand.push("Opt".into());
            a.cycle(&["token.treasure"], 2);
            a.cycle(&["token.food"], n.saturating_sub(2));
            "Ice Out"
        }
        "woe-farsight" | "woe-rowan" => {
            a.cycle(&["token.food"], 1);
            a.library_top = [
                "Island",
                "Swamp",
                "Mountain",
                "Forest",
                "Gray Ogre",
                "Hill Giant",
                "Opt",
                "Plains",
            ]
            .into_iter()
            .cycle()
            .take(n + 8)
            .map(String::from)
            .collect();
            if name == "woe-farsight" {
                "Farsight Ritual"
            } else {
                "Rowan's Grim Search"
            }
        }
        _ => unreachable!(),
    };
    a.hand.insert(0, spell.into());
    a.hand.push("Plains".into());
}

pub(super) fn prepare(r: &Recipe, e: &mut Env) {
    let g = e.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let pool = match r.state.as_str() {
        "woe-end" => "2BB",
        "woe-eerie" => "2W",
        "woe-crescendo" => "2R",
        "woe-ice" => "U",
        "woe-farsight" => "2UU",
        "woe-rowan" => "2B",
        _ => unreachable!(),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    if r.state == "woe-ice" {
        cast(&mut e, "Opt");
        assert_eq!(e.current_agent_index().unwrap(), 0);
        let priority = e.fork().unwrap();
        cast(&mut e, "Ice Out");
        assert_eq!(e.fixture_game_mut().state.stack_objects.len(), 2);
        return vec![("priority".into(), priority)];
    }
    cast(&mut e, &r.seats[0].hand[0]);
    if matches!(r.state.as_str(), "woe-eerie" | "woe-crescendo") {
        let hit = damage(&settle(e)).expect("blocked combat");
        let mut rows = vec![("damage".into(), hit.fork().unwrap())];
        if r.state == "woe-crescendo" {
            let mut deaths = follow(&hit, &[("damage", 0)]);
            deaths = advance_to(deaths, ActionSpaceKind::Priority);
            assert_eq!(deaths.fixture_game_mut().state.stack_objects.len(), r.size);
            rows.push(("resolve-batch".into(), deaths));
        }
        return rows;
    }
    if r.state != "woe-end" {
        choose(&mut e, |a| matches!(a, Action::PayCost { .. }));
    }
    let start = before_resolution(e, false);
    let mut pick = follow(&start, &[("resolve", 0)]);
    if r.state == "woe-end" {
        // Interchangeable copies can share an offer. Count the actual exiles.
        let mut end = pick.fork().unwrap();
        resolution_path(&mut end, |_| {});
        assert_eq!(
            end.fixture_game_mut()
                .state
                .zones
                .zone_objects(ZoneType::Exile, PlayerId(1))
                .len(),
            3 * r.size + 1
        );
    } else {
        let count = actions(&mut pick)
            .iter()
            .filter(|a| matches!(a, Action::SelectCard { .. }))
            .count();
        assert_eq!(count, if r.state == "woe-farsight" { 8 } else { 4 });
    }
    let mut rows = vec![
        ("resolve-batch".into(), start),
        ("pick".into(), pick.fork().unwrap()),
    ];
    if r.state == "woe-rowan" {
        for _ in 0..2 {
            choose(&mut pick, |a| matches!(a, Action::SelectCard { .. }));
        }
        assert_eq!(
            pick.action_space_kind(),
            Some(ActionSpaceKind::LookAndSelect)
        );
        rows.push(("order".into(), pick));
    }
    rows
}
