use super::{
    advance_to, before_resolution, follow, msh::choose, settle, Action, ActionSpaceKind::*, Env,
    PlayerId, Recipe, Seat, State, ZoneType,
};
use managym::state::mana::Mana;

pub(super) const STATES: &[State] = &[
    State::new(
        "break-ice",
        "Break the Ice and overload facing N mixed lands including Reflecting Pool and snow",
    ),
    State::new(
        "shoal-pitch",
        "Disrupting Shoal under Thalia with N blue cards responding to Gray Ogre",
    ),
    State::new(
        "commandeer-pitch",
        "Commandeer with N blue cards retargets Kozilek's Command with N graveyard targets",
    ),
    State::new(
        "kozilek-spawn",
        "Kozilek's Command with X=N creates N Spawn and exiles N graveyard cards",
    ),
    State::new(
        "march-grants",
        "Two March of Reckless Joy batches of N alongside N red cards",
    ),
    State::new(
        "rebuke-improvise",
        "Metallic Rebuke responds to Gray Ogre beside N artifacts including mana sources",
    ),
    State::sized(
        "ritual-splice",
        "Lava Spike with N copies of Desperate Ritual",
        &[2, 3, 4],
    ),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let [a, b] = seats;
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "break-ice" => {
            a.hand.push("Break the Ice".into());
            b.entered.push("Dark Depths".into());
            b.cycle(
                &[
                    "Wastes",
                    "Reflecting Pool",
                    "Hallowed Fountain",
                    "Ancient Tomb",
                    "City of Brass",
                ],
                n - 1,
            );
        }
        "shoal-pitch" => {
            a.add("Thalia, Guardian of Thraben", 1);
            a.hand
                .extend(["Gray Ogre".into(), "Disrupting Shoal".into()]);
        }
        "commandeer-pitch" | "kozilek-spawn" => {
            a.hand.push("Kozilek's Command".into());
            a.fill_graveyard(n);
            if name == "commandeer-pitch" {
                b.hand = vec!["Commandeer".into()];
            }
        }
        "march-grants" => {
            b.hand.clear();
            a.hand.extend([
                "March of Reckless Joy".into(),
                "March of Reckless Joy".into(),
            ]);
            a.hand
                .extend(std::iter::repeat_n("Shivan Dragon".into(), n));
            a.library_top = vec!["Lava Spike".into(); 2 * n];
        }
        "rebuke-improvise" => {
            a.add("Island", 1);
            a.hand
                .extend(["Gray Ogre".into(), "Metallic Rebuke".into()]);
            a.cycle(
                &[
                    "Bonesplitter",
                    "Mox Pearl",
                    "Mishra's Bauble",
                    "Relic of Progenitus",
                ],
                n,
            );
        }
        "ritual-splice" => {
            a.hand.push("Lava Spike".into());
            a.hand
                .extend(std::iter::repeat_n("Desperate Ritual".into(), n));
        }
        _ => unreachable!(),
    }
    if matches!(name, "shoal-pitch" | "commandeer-pitch") {
        let hand = if name == "commandeer-pitch" {
            &mut b.hand
        } else {
            &mut a.hand
        };
        hand.extend(
            [
                "Divination",
                "Time Warp",
                "Torrential Gearhulk",
                "Omniscience",
                "Murktide Regent",
                "Treasure Cruise",
                "Ponder",
                "Counterspell",
                "Cryptic Command",
                "Brainstorm",
                "Preordain",
                "Consider",
                "Mana Drain",
                "Dig Through Time",
                "Fact or Fiction",
                "Jace, the Mind Sculptor",
            ]
            .into_iter()
            .cycle()
            .take(n)
            .map(String::from),
        );
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let pool = match r.state.as_str() {
        "break-ice" => "4BB".into(),
        "shoal-pitch" => "3R".into(),
        "commandeer-pitch" | "kozilek-spawn" => "C".repeat(r.size + 2),
        "march-grants" => "R".repeat(2 * r.size + 3),
        "rebuke-improvise" => "2R".into(),
        "ritual-splice" => "R".repeat(2 * r.size + 1),
        _ => unreachable!(),
    };
    env.fixture_game_mut().state.players[0]
        .mana_pool
        .add(&Mana::parse(&pool), None);
}

fn mode(env: &mut Env, x: usize) {
    choose(
        env,
        |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == x),
    );
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let n = r.size;
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    let mut env = follow(root, &[("cast", 0)]);
    match r.state.as_str() {
        "break-ice" => {
            assert_eq!(env.action_space_kind(), Some(ChooseTarget));
            rows.push(("targets".into(), env));
            rows.push((
                "resolution".into(),
                before_resolution(follow(root, &[("cast", 1)]), false),
            ));
        }
        "shoal-pitch" | "rebuke-improvise" => {
            let response = advance_to(env, Priority);
            let pay = follow(&response, &[("cast", 0)]);
            if r.state == "shoal-pitch" {
                assert_eq!(pay.action_space_kind(), Some(Modal));
            } else {
                assert_eq!(pay.action_space_kind(), Some(PayOrNot));
            }
            rows.push(("response".into(), response));
            rows.push(("payment".into(), pay));
        }
        "commandeer-pitch" | "kozilek-spawn" => {
            rows.push(("announce".into(), env.fork().unwrap()));
            mode(&mut env, n);
            mode(&mut env, 0);
            mode(&mut env, 3);
            choose(&mut env, |a| {
                matches!(
                    a,
                    Action::ChooseTarget {
                        target: super::Target::Player(_),
                        ..
                    }
                )
            });
            rows.push(("graveyard".into(), env.fork().unwrap()));
            for _ in 0..n {
                choose(&mut env, |a| {
                    matches!(
                        a,
                        Action::ChooseTarget {
                            target: super::Target::GraveyardCard(_),
                            ..
                        }
                    )
                });
            }
            if r.state == "kozilek-spawn" {
                rows.push(("resolution".into(), before_resolution(env, false)));
            } else {
                let response = before_resolution(env, false);
                let first = advance_to(follow(&response, &[("cast", 0)]), LookAndSelect);
                let second = follow(&first, &[("choice", 0)]);
                let mut retarget = advance_to(follow(&second, &[("choice", 0)]), ChooseTarget);
                choose(&mut retarget, |a| matches!(a, Action::Decline { .. }));
                assert_eq!(retarget.action_space_kind(), Some(ChooseTarget));
                rows.extend([
                    ("response".into(), response),
                    ("first".into(), first),
                    ("second".into(), second),
                    ("retarget".into(), retarget),
                ]);
            }
        }
        "march-grants" => {
            rows.push(("announce".into(), env.fork().unwrap()));
            mode(&mut env, n);
            mode(&mut env, 0);
            let once = settle(env);
            assert_eq!(once.current_agent_index().unwrap(), 0);
            let mut again = follow(&once, &[("cast", 0)]);
            mode(&mut again, n);
            mode(&mut again, 0);
            let mut twice = settle(again);
            assert_eq!(
                twice
                    .fixture_game_mut()
                    .state
                    .zones
                    .zone_objects(ZoneType::Exile, PlayerId(0))
                    .len(),
                2 * n
            );
            rows.extend([("one".into(), once), ("two".into(), twice)]);
        }
        "ritual-splice" => {
            assert_eq!(env.action_space_kind(), Some(PayOrNot));
            rows.push(("splice".into(), env));
        }
        _ => unreachable!(),
    }
    rows
}
