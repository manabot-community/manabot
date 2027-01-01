use super::{actions, before_resolution, follow, msh::choose, Action, Env, Recipe, Seat, State};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "woe-hylda",
        "Ultimecia taps N opposing Ogres beside Hylda and Icewrought Sentry",
    ),
    State::new(
        "woe-witchkite",
        "Malevolent Witchkite sacrifices N Anthems beside Neva and Knight of Doves",
    ),
    State::new(
        "woe-looter",
        "Likeness Looter with N graveyard creatures across mana values and N mana",
    ),
    State::new("woe-goddric", "Goddric pumps N Dragons for the Nth time"),
    State::new("woe-moonshaker", "Moonshaker Cavalry pumps N Birds"),
    State::new(
        "woe-johann",
        "Johann offers Lightning Bolt atop N library spells",
    ),
    State::new(
        "woe-imodane",
        "Pyroclasm hits Imodane and N surviving Hill Giants",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    a.hand.push("Plains".into());
    let spell = match name {
        "woe-hylda" => {
            a.add("Hylda of the Icy Crown", 1);
            a.add("Icewrought Sentry", 1);
            b.add("Gray Ogre", n);
            "Ultimecia, Temporal Threat"
        }
        "woe-witchkite" => {
            a.add("Neva, Stalked by Nightmares", 1);
            a.add("Knight of Doves", 1);
            a.add("Anthem of Champions", n);
            a.library_top = vec!["Plains".into(); n];
            "Malevolent Witchkite"
        }
        "woe-looter" => {
            a.add("Likeness Looter", 1);
            a.graveyard = [
                "Savannah Lions",
                "Bear Cub",
                "Gray Ogre",
                "Hill Giant",
                "Fire Elemental",
                "Craw Wurm",
                "Pelakka Wurm",
                "Gate Colossus",
                "Triplicate Titan",
                "Ulamog, the Ceaseless Hunger",
                "Darksteel Colossus",
                "Blightsteel Colossus",
                "Emrakul, the Promised End",
                "Worldspine Wurm",
                "Emrakul, the Aeons Torn",
                "Glory Seeker",
            ]
            .into_iter()
            .cycle()
            .take(n)
            .map(String::from)
            .collect();
            return;
        }
        "woe-goddric" => {
            a.entered.push("Goddric, Cloaked Reveler".into());
            a.entered.push("Gray Ogre".into());
            a.cycle(&["token.dragon_4_4_r_flying"], n);
            return;
        }
        "woe-moonshaker" => {
            a.cycle(&["token.bird_1_1_w_flying"], n);
            "Moonshaker Cavalry"
        }
        "woe-johann" => {
            a.add("Johann, Apprentice Sorcerer", 1);
            a.library_top = vec!["Lightning Bolt".into(); n];
            return;
        }
        "woe-imodane" => {
            a.add("Imodane, the Pyrohammer", 1);
            b.add("Hill Giant", n);
            "Pyroclasm"
        }
        _ => unreachable!(),
    };
    a.hand.push(spell.into());
}

pub(super) fn prepare(r: &Recipe, e: &mut Env) {
    let mana = match r.state.as_str() {
        "woe-hylda" => format!("{}UU", 4 + r.size),
        "woe-witchkite" => "4BB".into(),
        "woe-looter" => r.size.to_string(),
        "woe-goddric" => "R".repeat(r.size),
        "woe-moonshaker" => "5WWW".into(),
        "woe-johann" => "R".into(),
        "woe-imodane" => "1R".into(),
        _ => unreachable!(),
    };
    let g = e.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    g.state.players[0].mana_pool.add(&Mana::parse(&mana), None);
}

pub(super) fn copy_ability(action: &Action) -> bool {
    matches!(
        action,
        Action::ActivateAbility {
            ability_index: 1,
            ..
        }
    )
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "woe-johann" => points.push(("target".into(), follow(root, &[("cast", 0)]))),
        "woe-looter" => {
            choose(&mut e, copy_ability);
            points.push(("x".into(), e.fork().unwrap()));
            points.push(("resolution".into(), before_resolution(e, false)));
        }
        "woe-goddric" => {
            for _ in 1..r.size {
                let pass = before_resolution(follow(&e, &[("activate", 0)]), false);
                e = follow(&pass, &[("resolve", 0)]);
            }
            points.push((
                "resolution".into(),
                before_resolution(follow(&e, &[("activate", 0)]), false),
            ));
        }
        _ => {
            let spell = before_resolution(follow(root, &[("cast", 0)]), false);
            if r.state == "woe-imodane" {
                points.push(("damage".into(), spell));
            } else {
                let trigger = before_resolution(follow(&spell, &[("resolve", 0)]), false);
                if r.state == "woe-witchkite" {
                    let mut picks = follow(&trigger, &[("resolve", 0)]);
                    assert_eq!(
                        actions(&mut picks)
                            .iter()
                            .filter(|a| matches!(a, Action::SelectCard { .. }))
                            .count(),
                        r.size
                    );
                    points.push(("first".into(), picks));
                }
                if r.state != "woe-moonshaker" {
                    points.push(("resolve-batch".into(), trigger.fork().unwrap()));
                }
                points.push(("resolution-trigger".into(), trigger));
            }
        }
    }
    points
}

// Pay every Hylda trigger. Alternate making Elementals and growing the team.
pub(super) fn hylda_path(e: &mut Env, n: usize) -> Vec<i64> {
    let mut path = Vec::new();
    let mut modes = 0;
    while modes < n || !e.fixture_game_mut().state.stack_objects.is_empty() {
        let offered = actions(e);
        let index = offered
            .iter()
            .position(|a| matches!(a, Action::PassPriority { .. } | Action::PayCost { .. }))
            .or_else(|| {
                offered
                    .iter()
                    .position(|a| matches!(a,Action::ChooseMode {mode,..} if *mode == modes % 2))
            })
            .unwrap_or(0);
        if matches!(offered[index], Action::ChooseMode { .. }) {
            modes += 1;
        }
        path.push(index as i64);
        assert!(path.len() <= 20 * n, "Hylda batch did not settle");
        e.step(index as i64).unwrap();
    }
    assert_eq!(modes, n);
    path
}
