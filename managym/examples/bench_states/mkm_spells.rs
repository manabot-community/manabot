use super::{
    actions, before_resolution, follow, msh::choose, settle, Action, CounterKind, Env, PlayerId,
    Recipe, Seat, State, ZoneType,
};
use managym::{
    flow::cast_permission::FaceDownExile,
    state::{mana::Mana, player::ManaPayment},
};

const SLIME: &str = "Slime Against Humanity";
const KAYA: &str = "Kaya, Spirits' Justice";

pub(super) const STATES: &[State] = &[
    State::sized(
        "mkm-doppelgang",
        "Doppelgang copies N targets N times including Novice Inspector",
        &[2, 3, 4],
    ),
    State::new(
        "mkm-necropsy",
        "Urgent Necropsy prices four targets among 3N+1 permanents with 2N+4 graveyard cards",
    ),
    State::new(
        "mkm-hide",
        "Hide in Plain Sight adds two cloaks beside N cloaks and N extra library cards",
    ),
    State::new(
        "mkm-rampage",
        "Anzrag's Rampage destroys N artifacts and offers N creatures",
    ),
    State::new(
        "mkm-audience",
        "Audience with Trostani counts names among N creature tokens",
    ),
    State::new(
        "mkm-slime",
        "Slime Against Humanity with N copies in the graveyard and N in exile, half hidden",
    ),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let [a, b] = seats;
    b.hand.push("Lightning Bolt".into());
    b.add("Mountain", 1);
    let spell = match name {
        "mkm-doppelgang" => {
            a.add("Novice Inspector", 1);
            a.cycle(&["Goblin Oriflamme", "Forest", "Gray Ogre"], n - 1);
            "Doppelgang"
        }
        "mkm-necropsy" => {
            b.cycle(&["Sol Ring", "Gray Ogre", "Goblin Oriflamme"], 3 * n);
            b.add(KAYA, 1);
            // Make the evidence probe cross zero-value cards and keep their offers distinct.
            a.graveyard =
                super::hob::distinct_cards(2 * n, |c| c.types.is_land() && c.inset.is_none());
            a.graveyard.extend(vec!["Serra Angel".into(); 4]);
            "Urgent Necropsy"
        }
        "mkm-hide" => {
            a.library_top = vec!["Gray Ogre".into(); 2 * n + 5];
            "Hide in Plain Sight"
        }
        "mkm-rampage" => {
            b.cycle(&["token.clue", "token.treasure"], n);
            a.library_top = vec!["Gray Ogre".into(); n];
            "Anzrag's Rampage"
        }
        "mkm-audience" => {
            a.cycle(&["token.soldier", "token.goblin_1_1_r"], n);
            "Audience with Trostani"
        }
        "mkm-slime" => {
            a.graveyard = vec![SLIME.into(); 2 * n];
            SLIME
        }
        _ => unreachable!(),
    };
    a.hand.push(spell.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let p = PlayerId(0);
    let pool = match r.state.as_str() {
        "mkm-doppelgang" => "12UG",
        "mkm-necropsy" => {
            let state = &mut *g.state;
            for perm in state.permanents.iter_mut().flatten() {
                if state.objects[perm.object.slot()].name == KAYA {
                    perm.change_counters(CounterKind::Loyalty, 3);
                }
            }
            "2BG"
        }
        "mkm-hide" => {
            for _ in 0..r.size {
                let top = *g
                    .state
                    .zones
                    .zone_objects(ZoneType::Library, p)
                    .last()
                    .unwrap();
                g.cloak(top, p);
            }
            "3G"
        }
        "mkm-rampage" => "3RR",
        "mkm-audience" => "2G",
        "mkm-slime" => {
            for i in 0..r.size {
                let id = g.state.zones.zone_objects(ZoneType::Graveyard, p)[0];
                let object = g.move_object(id, ZoneType::Exile);
                if i % 2 == 1 {
                    g.state.fixture_face_down_exile_mut().push(FaceDownExile {
                        object,
                        viewer: None,
                        ends_this_turn: false,
                        condition: None,
                    });
                }
            }
            "2G"
        }
        _ => unreachable!(),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let n = r.size;
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    let mut cast = follow(root, &[("cast", 0)]);
    match r.state.as_str() {
        "mkm-doppelgang" => {
            rows.push(("x".into(), cast.fork().unwrap()));
            choose(
                &mut cast,
                |a| matches!(a,Action::ChooseMode{mode,..} if *mode==n),
            );
            rows.push(("targets".into(), cast.fork().unwrap()));
            for _ in 0..n {
                choose(&mut cast, |a| matches!(a, Action::ChooseTarget { .. }));
            }
        }
        "mkm-necropsy" => {
            for clause in ["artifact", "creature", "enchantment", "planeswalker"] {
                rows.push((format!("target-{clause}"), cast.fork().unwrap()));
                choose(&mut cast, |a| matches!(a, Action::ChooseTarget { .. }));
            }
            assert!(
                actions(&mut cast)
                    .iter()
                    .filter(|a| matches!(a, Action::SelectCard { .. }))
                    .count()
                    > 2 * n
            );
            rows.push(("evidence".into(), cast.fork().unwrap()));
            return rows;
        }
        _ => {}
    }
    let resolution = before_resolution(cast, false);
    let mut after = follow(&resolution, &[("resolve", 0)]);
    rows.push(("resolution".into(), resolution));
    match r.state.as_str() {
        "mkm-hide" => {
            for label in ["first", "second"] {
                rows.push((label.into(), after.fork().unwrap()));
                choose(&mut after, |a| matches!(a, Action::SelectCard { .. }));
            }
            let mut end = settle(after);
            assert_eq!(
                end.fixture_game_mut()
                    .state
                    .zones
                    .battlefield_objects(PlayerId(0))
                    .len(),
                n + 2
            );
            rows.push(("settled".into(), end));
        }
        "mkm-rampage" => {
            assert_eq!(
                after
                    .fixture_game_mut()
                    .state
                    .zones
                    .size(ZoneType::Exile, PlayerId(0)),
                n
            );
            rows.push(("pick".into(), after));
        }
        "mkm-doppelgang" => {
            assert_eq!(
                after
                    .fixture_game_mut()
                    .state
                    .zones
                    .battlefield_objects(PlayerId(0))
                    .len(),
                n + n * n
            );
            rows.push(("triggers".into(), after));
        }
        "mkm-audience" => assert_eq!(
            after
                .fixture_game_mut()
                .state
                .zones
                .size(ZoneType::Hand, PlayerId(0)),
            n.min(2) + 1
        ),
        "mkm-slime" => {
            let state = &after.fixture_game_mut().state;
            let ooze = state.zones.battlefield_objects(PlayerId(0))[0];
            assert_eq!(
                state.permanents[state.permanent_of(ooze).unwrap()]
                    .as_ref()
                    .unwrap()
                    .counter_count(CounterKind::PlusOnePlusOne),
                (2 + n + n.div_ceil(2)) as i32
            );
        }
        _ => unreachable!(),
    }
    rows
}
