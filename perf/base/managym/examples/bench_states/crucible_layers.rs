use super::{
    actions, before_resolution, combat, first_action, follow, msh::permanent, until, Action,
    ActionSpaceKind, CounterKind, Env, Recipe, Seat, State,
};
use managym::state::permanent::ValueChoice;

const WALKER: &str = "Ajani, Caller of the Pride";
const FLUTE: &str = "Disruptor Flute";

pub(super) const STATES: &[State] = &[
    State::new(
        "bloodcaster-wipe",
        "Day of Judgment destroys Delney, Harmonic Prodigy, Voldaren Bloodcaster and N Ogres",
    ),
    State::new(
        "ghyrson-pings",
        "End the Festivities hits N Gray Ogres and their controller beside Ghyrson",
    ),
    State::new(
        "greeters-entry",
        "Rise of the Dark Realms returns N creatures beside Gala Greeters",
    ),
    State::new(
        "myr-taps",
        "Myr Battlesphere attacks alone beside N untapped Myr facing Ajani",
    ),
    State::new(
        "dragon-treasures",
        "Pay for Divination with N Treasures under Goldspan and Galazeth",
    ),
    State::new(
        "ghalta-attack",
        "Ghalta and Mavren, Geist, Sanguine Evangelist and N Ogres attack facing Ajani",
    ),
    State::new(
        "ferox-offers",
        "Nullhide Ferox among N opposing creatures with two mana available",
    ),
    State::new(
        "ferox-control",
        "N opposing Gray Ogres with two mana available",
    ),
    State::new(
        "flute-locks",
        "N Flutes name a battlefield, hand and graveyard card among unrelated names",
    ),
    State::new(
        "priest-entry",
        "Containment Priest replaces Rise of the Dark Realms returning N creatures",
    ),
    State::new(
        "thrull-entry",
        "Doorkeeper Thrull and Hushwing Gryff suppress N Walls of Omens entering together",
    ),
];

pub(super) fn seats(name: &str, n: usize, [s, o]: &mut [Seat; 2]) {
    match name {
        "ferox-offers" | "ferox-control" => {
            s.add("Island", 2);
            s.hand.push("Island".into());
            let count = usize::from(name == "ferox-offers");
            o.add("Nullhide Ferox", count);
            o.add("Gray Ogre", n - count);
            return;
        }
        "flute-locks" => {
            o.add(FLUTE, n);
            s.add("Mountain", 4);
            s.add("Giant Koi", 1);
            s.hand.push("Lightning Bolt".into());
            s.graveyard.push("Lingering Souls".into());
            s.add("Swamp", 2);
            return;
        }
        "dragon-treasures" => {
            s.add("Goldspan Dragon", 1);
            s.add("Galazeth Prismari", 1);
            s.cycle(&["token.treasure"], n);
            s.hand.push("Divination".into());
            return;
        }
        "bloodcaster-wipe" => {
            for card in [
                "Delney, Streetwise Lookout",
                "Harmonic Prodigy",
                "Voldaren Bloodcaster",
            ] {
                s.add(card, 1);
            }
            s.add("Gray Ogre", n);
            s.add("Plains", 4);
            s.hand.push("Day of Judgment".into());
        }
        "ghyrson-pings" => {
            s.add("Ghyrson Starn, Kelermorph", 1);
            o.add("Gray Ogre", n);
            s.add("Mountain", 1);
            s.hand.push("End the Festivities".into());
        }
        "greeters-entry" | "priest-entry" | "thrull-entry" => {
            let card = match name {
                "greeters-entry" => "Gala Greeters",
                "priest-entry" => "Containment Priest",
                _ => {
                    s.add("Hushwing Gryff", 1);
                    "Doorkeeper Thrull"
                }
            };
            s.add(card, 1);
            s.add("Swamp", 9);
            s.hand.push("Rise of the Dark Realms".into());
            s.graveyard = vec![
                if name == "thrull-entry" {
                    "Wall of Omens"
                } else {
                    "Gray Ogre"
                }
                .into();
                n
            ];
        }
        "myr-taps" => {
            o.add(WALKER, 1);
            s.add("Myr Battlesphere", 1);
            s.cycle(&["token.myr_1_1"], n);
        }
        "ghalta-attack" => {
            o.add(WALKER, 1);
            for card in [
                "Ghalta and Mavren",
                "Geist of Saint Traft",
                "Sanguine Evangelist",
            ] {
                s.add(card, 1);
            }
            s.add("Gray Ogre", n);
        }
        _ => unreachable!(),
    }
    o.add("Mountain", 1);
    o.hand.push("Lightning Bolt".into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    match r.state.as_str() {
        "ghalta-attack" | "myr-taps" => {
            if r.state == "myr-taps" {
                // Keep each tap decision distinct under trivial skipping.
                let state = &mut *env.fixture_game_mut().state;
                for (index, p) in state.permanents.iter_mut().flatten().enumerate() {
                    if state.objects[p.object.slot()].name == "Myr Token" {
                        p.change_counters(CounterKind::PlusOnePlusOne, index as i32);
                    }
                }
            }
            let id = permanent(env, WALKER);
            env.fixture_game_mut().state.permanents[id]
                .as_mut()
                .unwrap()
                .change_counters(CounterKind::Loyalty, 4);
        }
        "flute-locks" => {
            let state = &mut *env.fixture_game_mut().state;
            let mut names = ["Giant Koi", "Lightning Bolt", "Lingering Souls"].into_iter();
            for p in state.permanents.iter_mut().flatten() {
                if state.objects[p.object.slot()].name == FLUTE {
                    p.chosen = Some(
                        ValueChoice::CardName(names.next().unwrap_or("Gray Ogre").into()).into(),
                    );
                }
            }
        }
        _ => {}
    }
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut result = Vec::new();
    match r.state.as_str() {
        "ferox-offers" | "ferox-control" | "flute-locks" | "dragon-treasures" => {
            result.push(("priority".into(), root.fork().unwrap()));
            if r.state == "dragon-treasures" {
                result.push(("payment".into(), follow(root, &[("cast", 0)])));
            }
        }
        "myr-taps" | "ghalta-attack" => {
            let mut env = combat(root, false).unwrap();
            let sphere = (r.state == "myr-taps").then(|| permanent(&mut env, "Myr Battlesphere"));
            let mut attacks = 0;
            while env.action_space_kind() == Some(ActionSpaceKind::DeclareAttacker) {
                let choices = actions(&mut env);
                let attack = choices.iter().position(|a| {
                    matches!(a,
                        Action::DeclareAttacker{permanent,attack:Some(_),..}
                        if sphere.is_none_or(|id|id==*permanent)
                    )
                });
                let i = if let Some(i) = attack {
                    attacks += 1;
                    if sphere.is_some() || attacks == r.size + 3 {
                        result.push(("last-attack".into(), env.fork().unwrap()));
                    }
                    i
                } else {
                    choices
                        .iter()
                        .position(|a| matches!(a, Action::DeclareAttacker { attack: None, .. }))
                        .unwrap()
                };
                env.step(i as i64).unwrap();
            }
            assert_eq!(attacks, if sphere.is_some() { 1 } else { r.size + 3 });
            if sphere.is_some() {
                let mut pick = until(env, "tap Myr", |e| {
                    actions(e)
                        .iter()
                        .any(|a| matches!(a, Action::SelectCard { .. }))
                });
                assert_eq!(
                    actions(&mut pick)
                        .iter()
                        .filter(|a| matches!(a, Action::SelectCard { .. }))
                        .count(),
                    r.size
                );
                result.push(("tap".into(), pick));
            } else {
                let env = until(env, "attack triggers", |e| {
                    e.action_space_kind() == Some(ActionSpaceKind::OrderTriggers)
                });
                result.push(("order".into(), env.fork().unwrap()));
                let env = until(env, "attacking token", |e| {
                    e.action_space_kind() == Some(ActionSpaceKind::ChooseTarget)
                });
                result.push(("defender".into(), env));
            }
        }
        _ => {
            let mut env = before_resolution(follow(root, &[("cast", 0)]), false);
            result.push(("resolution".into(), env.fork().unwrap()));
            if matches!(
                r.state.as_str(),
                "bloodcaster-wipe" | "ghyrson-pings" | "greeters-entry"
            ) {
                let i = first_action(&mut env, "resolve").unwrap();
                env.step(i as i64).unwrap();
                result.push(("order".into(), env.fork().unwrap()));
                if r.state == "greeters-entry" {
                    let first = until(env, "first mode", |e| {
                        e.action_space_kind() == Some(ActionSpaceKind::Modal)
                    });
                    let second = until(follow(&first, &[("choice", 0)]), "second mode", |e| {
                        e.action_space_kind() == Some(ActionSpaceKind::Modal)
                    });
                    result.push(("second-mode".into(), second));
                } else if r.state == "ghyrson-pings" {
                    let first = until(env, "Ghyrson trigger", |e| {
                        e.action_space_kind() == Some(ActionSpaceKind::Priority)
                            && e.fixture_game_mut().state.priority.consecutive_passes == 1
                    });
                    result.push(("resolution-trigger".into(), first));
                }
            }
        }
    }
    result
}

#[test]
fn layers_choices_grow_with_the_board() {
    for state in STATES {
        for &n in state.sizes {
            let recipe = super::recipe(state.name, n);
            for (label, mut env) in checkpoints(&super::build(&recipe), &recipe) {
                let count = env.action_count().unwrap();
                match (state.name, label.as_str()) {
                    ("bloodcaster-wipe", "order") => assert_eq!(count, 3 * (n + 3)),
                    ("ghyrson-pings", "order") => assert_eq!(count, n + 1),
                    ("greeters-entry", "order") => assert_eq!(count, n),
                    ("greeters-entry", "second-mode") | ("ghalta-attack", "defender") => {
                        assert_eq!(count, 2)
                    }
                    ("ferox-offers" | "ferox-control", "priority") => assert_eq!(
                        first_action(&mut env, "activate").is_some(),
                        state.name == "ferox-offers"
                    ),
                    ("flute-locks", "priority") => {
                        assert!(first_action(&mut env, "activate").is_none());
                        assert!(first_action(&mut env, "cast").is_some());
                    }
                    _ => assert!(count > 1, "{} {n} {label}", state.name),
                }
            }
        }
    }
}
