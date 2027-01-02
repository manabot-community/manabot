use super::{
    actions, before_resolution, follow, hob::battlefield_named, msh::choose, msh_connive::cast,
    until, Action, ActionSpaceKind, Env, PlayerId, Recipe, Seat, State, Target, ZoneType,
};
use managym::{flow::cast_permission::FaceDownExile, state::player::ManaPayment};

const FADE: &str = "bro-fade";
const HURKYL: &str = "bro-hurkyl";
const LEGIONS: &str = "bro-legions";
const KAYLA: &str = "bro-kayla";
const WAKE: &str = "bro-wake";
pub(super) const HOSTILE: &str = "bro-hostile";

pub(super) const STATES: &[State] = &[
    State::new(
        FADE,
        "Fade from History destroys N artifacts and enchantments beside Marionette Apprentice",
    ),
    State::new(
        HURKYL,
        "Hurkyl's Final Meditation bounces a mixed board over Opt and N Impact Tremors triggers",
    ),
    State::new(
        LEGIONS,
        "Legions to Ashes selects among N opposing tokens beside N friendly Soldiers",
    ),
    State::sized(
        KAYLA,
        "Kayla's Reconstruction picks all N eligible cards in the top seven",
        &[2, 4, 7],
    ),
    State::new(
        WAKE,
        "Calamity's Wake exiles N graveyard cards and restricts N hand spells",
    ),
    State::new(
        HOSTILE,
        "Both Hostile Negotiations choices beside N other face-down exiles",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    let spell = match name {
        FADE => {
            a.add("Forest", 4);
            a.add("Marionette Apprentice", 1);
            a.cycle(&["token.clue", "Impact Tremors"], n / 2);
            b.cycle(&["token.treasure", "token.construct_2_2_c"], n - n / 2);
            "Fade from History"
        }
        HURKYL => {
            a.add("Island", 8);
            a.add("Forest", 1);
            a.add("Impact Tremors", n);
            a.hand.extend(["Llanowar Elves".into(), "Opt".into()]);
            b.cycle(&["Bonesplitter", "token.soldier"], n);
            "Hurkyl's Final Meditation"
        }
        LEGIONS => {
            a.add("Plains", 2);
            a.add("Swamp", 1);
            a.cycle(&["token.soldier"], n);
            b.cycle(&["token.soldier", "token.treasure"], n);
            "Legions to Ashes"
        }
        KAYLA => {
            a.add("Plains", n + 3);
            a.library_top.extend(
                [
                    "Wall of Omens",
                    "Spirited Companion",
                    "Thraben Inspector",
                    "Novice Inspector",
                    "Prophetic Prism",
                    "Gray Ogre",
                    "Savannah Lions",
                ]
                .into_iter()
                .take(n)
                .map(String::from),
            );
            "Kayla's Reconstruction"
        }
        WAKE => {
            a.add("Plains", 3);
            a.fill_graveyard(n / 2);
            b.fill_graveyard(n - n / 2);
            a.hand = vec!["Disfigure".into(); n];
            a.hand.push("Savannah Lions".into());
            a.add("Swamp", 1);
            a.add("Gray Ogre", 1);
            "Calamity's Wake"
        }
        HOSTILE => {
            a.add("Swamp", 4);
            a.library_top.extend(
                ["Forest", "Island", "Mountain"]
                    .into_iter()
                    .cycle()
                    .take(n + 6)
                    .map(String::from),
            );
            "Hostile Negotiations"
        }
        _ => unreachable!(),
    };
    a.hand.push(spell.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let game = env.fixture_game_mut();
    game.mana_payment[0] = ManaPayment::Auto;
    if r.state == HOSTILE {
        for _ in 0..r.size {
            let id = game
                .state
                .zones
                .zone_objects(ZoneType::Library, PlayerId(0))[0];
            let object = game.move_object(id, ZoneType::Exile);
            game.state
                .fixture_face_down_exile_mut()
                .push(FaceDownExile {
                    object,
                    viewer: None,
                    ends_this_turn: false,
                    condition: None,
                });
        }
    }
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut env = root.fork().unwrap();
    let n = r.size;
    if r.state == HURKYL {
        cast(&mut env, "Llanowar Elves");
        env = until(env, "Tremors on stack", |e| {
            e.action_space_kind() == Some(ActionSpaceKind::Priority)
                && e.fixture_game_mut().state.stack_objects.len() == n
                && e.current_agent_index().unwrap() == 0
        });
        cast(&mut env, "Opt");
        env = until(env, "respond to Opt", |e| {
            e.action_space_kind() == Some(ActionSpaceKind::Priority)
                && e.current_agent_index().unwrap() == 0
        });
        cast(&mut env, "Hurkyl's Final Meditation");
        let resolution = until(env, "end turn", |e| {
            let state = &e.fixture_game_mut().state;
            state.stack_objects.len() == n + 2 && state.priority.consecutive_passes == 1
        });
        return vec![("resolution".into(), resolution)];
    }
    if matches!(r.state.as_str(), FADE | WAKE) {
        // A landless opening hand can skip the first main phase before setup.
        env = until(env, "caster's main phase", |e| {
            let turn = &e.fixture_game_mut().state.turn;
            turn.active_player == PlayerId(0) && turn.current_step_kind() == super::StepKind::Main
        });
        cast(&mut env, r.seats[0].hand.last().unwrap());
    } else {
        env = follow(&env, &[("cast", 0)]);
    }
    if r.state == LEGIONS {
        let game = env.fixture_game_mut();
        let soldier = game
            .state
            .zones
            .battlefield_objects(PlayerId(1))
            .iter()
            .find(|&&id| game.state[id].name == "Soldier Token")
            .unwrap();
        let target = Target::Permanent(game.state.permanent_of(*soldier).unwrap());
        choose(
            &mut env,
            |a| matches!(a, Action::ChooseTarget { target: t, .. } if *t == target),
        );
    }
    if r.state == KAYLA {
        choose(
            &mut env,
            |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == n),
        );
    }
    let resolution = before_resolution(env, false);
    let mut result = follow(&resolution, &[("resolve", 0)]);
    let mut points = vec![("resolution".into(), resolution)];
    match r.state.as_str() {
        LEGIONS => {
            assert_eq!(battlefield_named(&mut result, 1, "Soldier Token"), 0);
            assert_eq!(battlefield_named(&mut result, 0, "Soldier Token"), n);
        }
        WAKE => {
            assert_eq!(result.action_space_kind(), Some(ActionSpaceKind::Priority));
            let offered = actions(&mut result);
            let game = result.fixture_game_mut();
            for player in [PlayerId(0), PlayerId(1)] {
                assert!(game
                    .state
                    .zones
                    .zone_objects(ZoneType::Graveyard, player)
                    .is_empty());
            }
            let casts: Vec<_> = offered
                .iter()
                .filter_map(|a| match a {
                    Action::CastSpell { object, .. } => Some(game.state[*object].name.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(casts, ["Savannah Lions"]);
            points.push(("locked".into(), result));
        }
        KAYLA => {
            for i in 0..n {
                if i == 0 || i + 1 == n {
                    points.push((format!("pick-{i}"), result.fork().unwrap()));
                }
                choose(&mut result, |a| matches!(a, Action::SelectCard { .. }));
            }
        }
        HOSTILE => {
            assert_eq!(
                result
                    .fixture_game_mut()
                    .state
                    .fixture_face_down_exile()
                    .len(),
                n + 6
            );
            let opponent = follow(&result, &[("choice", 0)]);
            assert_eq!(opponent.current_agent_index().unwrap(), 1);
            points.push(("reveal".into(), result));
            points.push(("take".into(), opponent));
        }
        FADE => assert_eq!(battlefield_named(&mut result, 0, "Impact Tremors"), 0),
        _ => unreachable!(),
    }
    points
}
