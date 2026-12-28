use super::{
    actions, before_resolution, follow, msh::choose, until, Action, ActionSpaceKind, CounterKind,
    Env, Recipe, Seat, State, StepKind,
};
use managym::state::{
    mana::{Mana, ManaRestriction, SpendPredicate},
    permanent::Designation,
    player::ManaPayment,
    predicate::CardPredicate,
};
const THEATER: &str = "Dazzling Theater // Prop Room";
const GALLERY: &str = "Dollmaker's Shop // Porcelain Gallery";
const MIRROR: &str = "Mirror Room // Fractured Realm";
const HALL: &str = "Funeral Room // Awakening Hall";
const LOUNGE: &str = "Smoky Lounge // Misty Salon";
const TALE: &str = "The Tale of Tamiyo";
pub(super) const STATES: &[State] = &[
    State::new("theater-convoke", "Death Baron with N untapped black creatures and Dazzling Theater"),
    State::new("prop-untap", "N Prop Rooms untap N creatures in the opposing untap step"),
    State::new("prop-single", "One active Prop Room on the same board as prop-untap"),
    State::new("gallery-layers", "Porcelain Gallery sets N creatures beside Urborg and N Anthems"),
    State::new("gallery-locked", "Same creatures and Anthems with Porcelain Gallery locked"),
    State::new("realm-entry", "Mirror Room copies Helpful Hunter beside N Impact Tremors and one to three Fractured Realms"),
    State::new("lounge-doors", "Smoky Lounge mana beside N locked Rooms and N pairs of Room and creature spells"),
    State::new("massacre-sacrifice", "Meathook Massacre II for half of N creatures per player"),
    State::new("massacre-deaths", "Day of Judgment kills N opposing creatures beside Meathook Massacre II"),
    State::new("ride-targets", "The Rollercrusher Ride targets up to ten of N creatures"),
    State::sized("tale-repeat", "The Tale of Tamiyo mills N creatures in pairs with intervening draws", &[10, 20, 40]),
    State::new("tale-copies", "Chapter IV targets N spells with N Islands available"),
    State::new("hall-return", "Awakening Hall returns N Helpful Hunters together"),
];
pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    a.hand.push("Plains".into());
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "theater-convoke" => {
            a.add(THEATER, 1);
            a.add("Diregraf Ghoul", n);
            a.hand.push("Death Baron".into());
        }
        "prop-untap" | "prop-single" => {
            a.add(THEATER, n);
            a.add("Gray Ogre", n);
            a.add("Mountain", 1);
            a.hand.push("Lightning Bolt".into());
        }
        "gallery-layers" | "gallery-locked" => {
            a.add(GALLERY, 1);
            a.add("Gray Ogre", n);
            a.add("Urborg, Tomb of Yawgmoth", 1);
            a.add("Anthem of Champions", n);
        }
        "realm-entry" => {
            a.add(MIRROR, (n.max(4).ilog2() as usize - 1).min(3));
            a.add("Impact Tremors", n);
            a.add("Helpful Hunter", 1);
        }
        "lounge-doors" => {
            a.add(LOUNGE, 1);
            a.add(HALL, n);
            a.add("Swamp", 8);
            a.hand.extend(
                [LOUNGE, "Gray Ogre"]
                    .into_iter()
                    .cycle()
                    .take(2 * n)
                    .map(String::from),
            );
        }
        "massacre-sacrifice" => {
            a.add("Gray Ogre", n);
            b.add("Hill Giant", n);
            a.hand.push("Meathook Massacre II".into());
        }
        "massacre-deaths" => {
            a.add("Meathook Massacre II", 1);
            b.add("Hill Giant", n);
            a.hand.push("Day of Judgment".into());
        }
        "ride-targets" => {
            b.add("Gray Ogre", n);
            a.hand.push("The Rollercrusher Ride".into());
        }
        "tale-repeat" => {
            a.hand.push(TALE.into());
            a.library_top = vec!["Forest".into(), "Hill Giant".into()];
            a.library_top.extend(vec!["Gray Ogre".into(); 3 * n / 2]);
        }
        "tale-copies" => {
            a.add(TALE, 1);
            a.add("Island", n);
            a.graveyard = [
                "Divination",
                "Opt",
                "Consider",
                "Brainstorm",
                "Preordain",
                "Ponder",
                "Think Twice",
                "Sleight of Hand",
                "Chart a Course",
                "Frantic Search",
                "Quick Study",
                "Treasure Cruise",
                "Ancestral Recall",
                "Deduce",
                "Fading Hope",
                "Unsummon",
            ]
            .into_iter()
            .cycle()
            .take(n)
            .map(String::from)
            .collect();
        }
        "hall-return" => {
            a.add(HALL, 1);
            a.graveyard = vec!["Helpful Hunter".into(); n];
        }
        _ => unreachable!(),
    }
}
pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    let name = r.state.as_str();
    let state = &mut *g.state;
    let mut rooms = 0;
    for p in state.permanents.iter_mut().flatten() {
        let obj = &mut state.objects[p.object.slot()];
        match obj.name.as_str() {
            THEATER | GALLERY | MIRROR | HALL | LOUNGE => {
                let left = matches!(name, "theater-convoke" | "lounge-doors" | "hall-return");
                let right =
                    !left && name != "gallery-locked" && (name != "prop-single" || rooms == 0);
                p.set_designation(Designation::LeftDoorUnlocked, left);
                p.set_designation(Designation::RightDoorUnlocked, right);
                obj.show_room_doors(left, right);
                rooms += 1;
            }
            TALE => {
                p.change_counters(CounterKind::Lore, 3);
            }
            _ => {}
        }
    }
    if matches!(name, "massacre-sacrifice" | "ride-targets") {
        // Distinguish the candidates under trivial choice skipping.
        for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
            p.change_counters(CounterKind::Quest, i as i32 + 1);
        }
    }
    let pool = match name {
        "theater-convoke" | "prop-untap" | "prop-single" | "gallery-layers" | "gallery-locked"
        | "tale-copies" => return,
        "realm-entry" => "2U",
        "hall-return" => "6BB",
        "massacre-sacrifice" => "16BBBB",
        "massacre-deaths" => "2WW",
        "ride-targets" => "12R",
        "tale-repeat" => "2U",
        "lounge-doors" => {
            let restriction = ManaRestriction::only_predicates(
                [
                    SpendPredicate::Spell(CardPredicate::subtype("Room")),
                    SpendPredicate::UnlockDoor,
                ]
                .into(),
            );
            let mana = Mana::restricted_to(restriction, Mana::parse("RR").unrestricted_colors());
            state.players[0].mana_pool.add(&mana, None);
            return;
        }
        _ => unreachable!(),
    };
    g.mana_payment[0] = ManaPayment::Auto;
    state.players[0].mana_pool.add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let name = r.state.as_str();
    let mut env = root.fork().unwrap();
    match name {
        "theater-convoke" | "gallery-layers" | "gallery-locked" | "lounge-doors" => {
            return vec![("priority".into(), env)]
        }
        "prop-single" | "prop-untap" => {
            let mut end = until(env, "last end step pass", |e| {
                let g = e.fixture_game_mut();
                g.state.turn.active_player.0 == 0
                    && g.state.turn.current_step_kind() == StepKind::End
                    && g.state.priority.consecutive_passes == 1
            });
            // With a large deck the first kept hand can skip directly to turn two.
            // Tap the creatures only after reaching their controller's end step.
            let state = &mut *end.fixture_game_mut().state;
            for p in state.permanents.iter_mut().flatten() {
                p.tapped = state.objects[p.object.slot()].name == "Gray Ogre";
            }
            end.scenario_refresh().unwrap();
            let mut result = follow(&end, &[("resolve", 0)]);
            assert!(result
                .fixture_game_mut()
                .state
                .permanents
                .iter()
                .flatten()
                .all(|p| !p.tapped));
            return vec![("resolution".into(), end)];
        }
        "realm-entry" | "hall-return" => {
            choose(&mut env, |a| matches!(a, Action::UnlockDoor { .. }));
            if name == "realm-entry" {
                // The Realms also duplicate Mirror Room's own unlock trigger.
                let copy = until(env, "first copy resolution", |e| {
                    let g = e.fixture_game_mut();
                    !g.state.stack_objects.is_empty()
                        && g.state.priority.consecutive_passes == 1
                        && e.action_space_kind() == Some(ActionSpaceKind::Priority)
                });
                return vec![("resolution".into(), copy)];
            }
            return vec![("resolution".into(), before_resolution(env, false))];
        }
        "tale-copies" => {
            env = until(env, "chapter IV", |e| {
                actions(e)
                    .iter()
                    .any(|a| matches!(a, Action::ChooseTarget { .. }))
            });
            let targets = env.fork().unwrap();
            for _ in 0..r.size {
                choose(&mut env, |a| matches!(a, Action::ChooseTarget { .. }));
            }
            let chapter = before_resolution(env, false);
            let copies = follow(&chapter, &[("resolve", 0)]);
            return vec![
                ("targets".into(), targets),
                ("resolution".into(), chapter),
                ("copies".into(), copies),
            ];
        }
        _ => {}
    }
    env = follow(&env, &[("cast", 0)]);
    if matches!(name, "massacre-sacrifice" | "ride-targets") {
        let x = if name == "ride-targets" {
            r.size.min(10)
        } else {
            r.size / 2
        };
        choose(
            &mut env,
            |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == x),
        );
    }
    let spell = before_resolution(env, false);
    let after = follow(&spell, &[("resolve", 0)]);
    if name == "massacre-deaths" {
        let payment = until(after, "opponent payment", |e| {
            e.action_space_kind() == Some(ActionSpaceKind::PayOrNot)
        });
        assert_eq!(payment.current_agent_index().unwrap(), 1);
        return vec![("resolution".into(), spell), ("payment".into(), payment)];
    }
    if name == "ride-targets" {
        let targets = until(after, "damage targets", |e| {
            actions(e)
                .iter()
                .any(|a| matches!(a, Action::ChooseTarget { .. }))
        });
        let mut last = targets.fork().unwrap();
        for _ in 1..r.size.min(10) {
            choose(&mut last, |a| matches!(a, Action::ChooseTarget { .. }));
        }
        return vec![
            ("resolution".into(), spell),
            ("targets".into(), targets),
            ("last".into(), last),
        ];
    }
    let trigger = before_resolution(after, false);
    let mut points = vec![];
    if name == "massacre-sacrifice" {
        let mut picks = follow(&trigger, &[("resolve", 0)]);
        points.push(("first".into(), picks.fork().unwrap()));
        loop {
            let previous = picks.fork().unwrap();
            choose(&mut picks, |a| matches!(a, Action::SelectCard { .. }));
            if !actions(&mut picks)
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. }))
            {
                points.push(("last".into(), previous));
                break;
            }
        }
        let payment = until(picks, "death payment", |e| {
            e.action_space_kind() == Some(ActionSpaceKind::PayOrNot)
        });
        points.push(("payment".into(), payment));
    }
    points.push(("resolution-trigger".into(), trigger));
    points
}
