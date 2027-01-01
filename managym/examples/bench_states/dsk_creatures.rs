use super::{
    actions, advance_to, before_resolution, combat, follow,
    msh::{choose, permanent},
    settle, until, Action, ActionSpaceKind, CounterKind, Env, PlayerId, Recipe, Seat, State,
    Target, ZoneType,
};
use managym::state::{mana::Mana, permanent::RoomDoor, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new("orphans-taps", "Orphans of the Wheat attacks alone and taps N other creatures"),
    State::new("miasma-discard", "Miasma Demon discards N cards and targets N creatures"),
    State::new("nashi-mill", "Nashi deals N combat damage and takes N enchantments"),
    State::new("role-model-wipe", "Day of Judgment kills Reluctant Role Model and N Ogres with four counter kinds beside an indestructible survivor"),
    State::new("egotist-sacrifice", "Living Death sacrifices Popular Egotist and N Ogres"),
    State::new("mindskinner-mill", "N attackers including The Mindskinner mill in one combat damage batch"),
    State::new("mindskinner-order", "Twinflame Tyrant competes with The Mindskinner for each of N attackers"),
    State::new("rescuer-convoke", "N white creatures can help cast The Wandering Rescuer"),
    State::new("sprinter-wipe", "Day of Judgment kills N creatures, enabling Undead Sprinter in the graveyard"),
    State::new("winter-cleanup", "Winter sets the opponent's hand limit from N graveyard cards over Proft's Eidetic Memory"),
    State::new("swarmweaver-insects", "Aatchik creates N Insects beside The Swarmweaver with delirium and Vicious Clown"),
    State::new("peeper-payment", "N Creeping Peepers and N basics (N >= 4) for spells, locked Rooms and manifested Turtles, with manual and automatic payment"),
    State::new("doomsday-exile", "Doomsday Excruciator leaves six cards in each library of 24 + 2N, with both players sampling the hidden exiles"),
    State::new("abduction-elves", "Fear of Abduction exiles one of N creatures, alternating Llanowar Elves and Gray Ogres (N >= 4)"),
    State::new("abduction-scions", "As abduction-elves with Eldrazi Scions instead of Ogres, competing for sacrifice and exile"),
    State::new("abduction-cradle", "As abduction-scions with Gaea's Cradle reading the number of surviving creatures during payment"),
    State::new("broodspinner-combat", "One Broodspinner per four blockers, each making six Insects under Enduring Courage, then attack with Arabella, Clammy Prowler, Fear of Being Hunted, Cynical Loner and Bedhead Beastie into N blockers"),
    State::new("inspector-manifests", "N Cryptid Inspectors (N >= 2) watching a Bashful Beastie turn up and Defiant Survivor manifest dread beside N manifests"),
    State::new("exposure-tap-mana", "N alternating Elves and Forests paying for Fear of Exposure alongside two fixed Forests (N >= 4)"),
    State::new("exposure-cradle", "As exposure-tap-mana plus Gaea's Cradle"),
    State::new("isolation-bounce-mana", "N Islands, Treasures and Eldrazi Scions competing to pay and return for Fear of Isolation"),
    State::new("glimmer-unlocks", "N Inquisitive Glimmers pricing both doors of N Rooms beside N Creeping Peepers (N >= 4)"),
    State::new("glimmer-control", "Gray Ogres replace the Glimmers on the same funded Room board"),
    State::new("shrieker-manifests", "Hauntwoods Shrieker targets one of N manifests across both seats and attacks beside N Cryptid Inspectors (N >= 4)"),
    State::new("eerie-graveyard-chain", "N each of Fear of Infinity, Gremlin Tamer and Infernal Phantom see an enchantment enter or the second door unlock"),
    State::new("gremlin-token-etb", "N Irreverent Gremlins see N Insects enter together, ordering N squared triggers with at most N loots"),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    // Keep hand and mill choices distinct through N=16.
    let enchantments = || {
        [
            "Appendage Amalgam",
            "Clammy Prowler",
            "Cracked Skull",
            "Disturbing Mirth",
            "Duskmourn's Domination",
            "Enduring Courage",
            "Enduring Curiosity",
            "Enduring Innocence",
            "Enduring Tenacity",
            "Enduring Vitality",
            "Fear of Abduction",
            "Fear of Being Hunted",
            "Fear of Burning Alive",
            "Fear of Missing Out",
            "Frantic Strength",
            "Growing Dread",
        ]
        .into_iter()
        .cycle()
        .take(n)
        .map(String::from)
        .collect::<Vec<_>>()
    };
    a.hand.push("Plains".into());
    match name {
        "orphans-taps" => {
            a.add("Orphans of the Wheat", 1);
            a.add("Gray Ogre", n);
        }
        "miasma-discard" => {
            a.hand = vec!["Miasma Demon".into()];
            a.hand.extend(enchantments());
            b.add("Hill Giant", n);
        }
        "nashi-mill" => {
            a.add("Nashi, Searcher in the Dark", 1);
            a.library_top = enchantments();
        }
        "role-model-wipe" => {
            a.add("Reluctant Role Model", 1);
            a.add("Gray Ogre", n);
            a.add("Hill Giant", 1);
            a.hand.push("Day of Judgment".into());
        }
        "egotist-sacrifice" => {
            a.add("Popular Egotist", 1);
            a.add("Gray Ogre", n);
            a.hand.push("Living Death".into());
        }
        "mindskinner-mill" | "mindskinner-order" => {
            a.add("The Mindskinner", 1);
            let order = name == "mindskinner-order";
            if order {
                a.add("Twinflame Tyrant", 1);
            }
            a.cycle(&["token.glimmer"], n - 1 - usize::from(order));
            b.library_top = vec!["Island".into(); 32 + 2 * n];
        }
        "rescuer-convoke" => {
            a.add("Savannah Lions", n);
            a.add("Plains", 1);
            a.hand.push("The Wandering Rescuer".into());
        }
        "sprinter-wipe" => {
            a.hand.push("Day of Judgment".into());
            a.add("Swamp", 1);
            a.add("Mountain", 1);
            a.graveyard.push("Undead Sprinter".into());
            b.add("Gray Ogre", n);
        }
        "winter-cleanup" => {
            a.add("Proft's Eidetic Memory", 1);
            a.hand
                .extend(["Forest", "Island", "Swamp", "Mountain"].map(String::from));
            b.add("Winter, Misanthropic Guide", 1);
            b.graveyard = ["Forest", "Gray Ogre", "Lightning Bolt", "Divination"]
                .into_iter()
                .cycle()
                .take(n)
                .map(String::from)
                .collect();
        }
        "swarmweaver-insects" => {
            a.add("The Swarmweaver", 1);
            a.add("Vicious Clown", 1);
            a.hand.push("Aatchik, Emerald Radian".into());
            a.graveyard = vec!["Gray Ogre".into(); n];
            a.graveyard
                .extend(["Forest", "Lightning Bolt", "Divination"].map(String::from));
        }
        "peeper-payment" => {
            a.add("Creeping Peeper", n);
            a.cycle(&["Island", "Mountain"], n);
            a.add("Roaring Furnace // Steaming Sauna", n.div_ceil(2));
            a.manifests = n.div_ceil(2);
            a.library_top = vec!["Aegis Turtle".into(); a.manifests];
            a.hand.extend(
                [
                    "Enduring Courage",
                    "Control Magic",
                    "Divination",
                    "Gray Ogre",
                ]
                .map(String::from),
            );
        }
        "abduction-elves" | "abduction-scions" | "abduction-cradle" => {
            a.hand.push("Fear of Abduction".into());
            a.add("Plains", 2);
            a.add("Forest", 1);
            a.add(
                if name == "abduction-cradle" {
                    "Gaea's Cradle"
                } else {
                    "Forest"
                },
                1,
            );
            let other = if name == "abduction-elves" {
                "Gray Ogre"
            } else {
                "token.eldrazi_scion"
            };
            a.cycle(&["Llanowar Elves", other], n);
            b.add("Hill Giant", 1);
        }
        "doomsday-exile" => {
            a.hand.push("Doomsday Excruciator".into());
            a.library_top = vec!["Gray Ogre".into(); 2 * n];
            b.library_top = vec!["Hill Giant".into(); 2 * n];
        }
        "broodspinner-combat" => {
            a.add("Broodspinner", n.div_ceil(4));
            for name in [
                "Enduring Courage",
                "Arabella, Abandoned Doll",
                "Fear of Being Hunted",
                "Cynical Loner",
                "Clammy Prowler",
                "Bedhead Beastie",
            ] {
                a.add(name, 1);
            }
            a.graveyard = [
                "Forest",
                "Prophetic Prism",
                "Lightning Bolt",
                "Divination",
                "Phyrexian Arena",
            ]
            .map(String::from)
            .into();
            b.cycle(&["Gray Ogre", "token.glimmer", "Giant Spider"], n);
        }
        "exposure-tap-mana" | "exposure-cradle" => {
            a.hand.push("Fear of Exposure".into());
            a.cycle(&["Llanowar Elves", "Forest"], n);
            // Three mana, two other taps and a spare source for manual payment at N = 4.
            a.add("Forest", 2);
            if name == "exposure-cradle" {
                a.add("Gaea's Cradle", 1);
            }
        }
        "isolation-bounce-mana" => {
            a.hand.push("Fear of Isolation".into());
            a.cycle(
                &["Island", "token.treasure", "Island", "token.eldrazi_scion"],
                n,
            );
        }
        "glimmer-unlocks" | "glimmer-control" => {
            a.add(
                if name == "glimmer-unlocks" {
                    "Inquisitive Glimmer"
                } else {
                    "Gray Ogre"
                },
                n,
            );
            a.add("Roaring Furnace // Steaming Sauna", n);
            a.add("Creeping Peeper", n);
            a.add("Island", 1);
        }
        "shrieker-manifests" => {
            a.add("Hauntwoods Shrieker", 1);
            a.hand.extend(vec!["Cryptid Inspector".into(); n]);
            a.manifests = n.div_ceil(2);
            b.manifests = n / 2;
            for seat in [&mut *a, &mut *b] {
                seat.library_top = ["Gray Ogre", "Lightning Bolt"]
                    .into_iter()
                    .cycle()
                    .take(seat.manifests)
                    .map(String::from)
                    .collect();
            }
        }
        "eerie-graveyard-chain" => {
            a.graveyard = vec!["Fear of Infinity".into(); n];
            a.add("Gremlin Tamer", n);
            a.add("Infernal Phantom", n);
            a.add("Roaring Furnace // Steaming Sauna", 1);
            a.hand.push("Phyrexian Arena".into());
        }
        "gremlin-token-etb" => {
            a.add("Irreverent Gremlin", n);
            a.hand.push("Aatchik, Emerald Radian".into());
            a.graveyard = vec!["Gray Ogre".into(); n];
        }
        "inspector-manifests" => {
            a.hand.extend(vec!["Cryptid Inspector".into(); n]);
            a.add("Defiant Survivor", 2);
            a.library_top = vec!["Bashful Beastie".into(); n + 2];
            a.manifests = n;
        }
        _ => unreachable!(),
    }
    if matches!(
        name,
        "orphans-taps"
            | "nashi-mill"
            | "miasma-discard"
            | "role-model-wipe"
            | "egotist-sacrifice"
            | "doomsday-exile"
            | "broodspinner-combat"
            | "mindskinner-mill"
            | "mindskinner-order"
            | "winter-cleanup"
            | "exposure-tap-mana"
            | "exposure-cradle"
            | "isolation-bounce-mana"
            | "shrieker-manifests"
            | "eerie-graveyard-chain"
            | "gremlin-token-etb"
            | "swarmweaver-insects"
            | "sprinter-wipe"
    ) {
        b.add("Mountain", 1);
        b.hand.push("Lightning Bolt".into());
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    if matches!(
        r.state.as_str(),
        "inspector-manifests" | "shrieker-manifests"
    ) {
        // Seed the manifests before any Inspector can see them enter.
        for _ in 0..r.size {
            env.scenario_force_battlefield(0, "Cryptid Inspector", true)
                .unwrap();
        }
    }
    if r.state == "inspector-manifests" {
        let survivor = permanent(env, "Defiant Survivor");
        env.fixture_game_mut().state.permanents[survivor]
            .as_mut()
            .unwrap()
            .tapped = true;
    }
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let mana = match r.state.as_str() {
        "orphans-taps" | "miasma-discard" => {
            for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
                p.change_counters(CounterKind::Quest, i as i32 + 1);
            }
            if r.state == "orphans-taps" {
                return;
            }
            "4BB"
        }
        "egotist-sacrifice" => "3BB",
        "nashi-mill" => {
            g.state.players[1].life = 100;
            let id = permanent(env, "Nashi, Searcher in the Dark");
            env.fixture_game_mut().state.permanents[id]
                .as_mut()
                .unwrap()
                .change_counters(CounterKind::PlusOnePlusOne, r.size as i32 - 2);
            return;
        }
        "role-model-wipe" => {
            let state = &mut *g.state;
            for p in state.permanents.iter_mut().flatten() {
                match state.objects[p.object.slot()].name.as_str() {
                    "Hill Giant" => {
                        p.change_counters(CounterKind::Indestructible, 1);
                    }
                    "Gray Ogre" => {
                        for kind in [
                            CounterKind::PlusOnePlusOne,
                            CounterKind::Flying,
                            CounterKind::Lifelink,
                            CounterKind::Stun,
                        ] {
                            p.change_counters(kind, 1);
                        }
                    }
                    _ => {}
                }
            }
            "2WW"
        }
        "sprinter-wipe" => "2WW",
        "mindskinner-mill" | "mindskinner-order" | "winter-cleanup" => return,
        "swarmweaver-insects" | "gremlin-token-etb" => "3BBG",
        "shrieker-manifests" => "1G",
        "eerie-graveyard-chain" => "5BBRUU",
        "glimmer-unlocks" | "glimmer-control" => {
            g.mana_payment[0] = ManaPayment::Manual;
            "3RUU"
        }
        "exposure-tap-mana"
        | "exposure-cradle"
        | "isolation-bounce-mana"
        | "abduction-elves"
        | "abduction-scions"
        | "abduction-cradle" => {
            // Distinguish each possible tap, return or exile.
            for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
                p.change_counters(CounterKind::Quest, i as i32 + 1);
            }
            if matches!(
                r.state.as_str(),
                "exposure-tap-mana" | "exposure-cradle" | "isolation-bounce-mana"
            ) {
                g.mana_payment[0] = ManaPayment::Manual;
            }
            return;
        }
        "rescuer-convoke" | "peeper-payment" => {
            g.mana_payment[0] = ManaPayment::Manual;
            return;
        }
        "broodspinner-combat" => {
            g.state.players[1].life = 200;
            "4BG"
        }
        "doomsday-exile" => "BBBBBB",
        "inspector-manifests" => "4G",
        _ => unreachable!(),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(mana), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    let mut points = vec![];
    match r.state.as_str() {
        "role-model-wipe" | "egotist-sacrifice" => {
            let spell = before_resolution(follow(root, &[("cast", 0)]), false);
            let order = follow(&spell, &[("resolve", 0)]);
            assert_eq!(
                order.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            assert_eq!(
                order.action_count().unwrap(),
                r.size + usize::from(r.state == "egotist-sacrifice")
            );
            return vec![("resolve-batch".into(), spell), ("order".into(), order)];
        }
        "orphans-taps" | "nashi-mill" | "miasma-discard" => {
            let start = if r.state == "miasma-discard" {
                let mut cast = root.fork().unwrap();
                let g = cast.fixture_game_mut();
                let demon = *g
                    .state
                    .zones
                    .zone_objects(ZoneType::Hand, PlayerId(0))
                    .iter()
                    .find(|id| g.state[**id].name == "Miasma Demon")
                    .unwrap();
                choose(
                    &mut cast,
                    |a| matches!(a, Action::CastSpell {object,..} if *object == demon),
                );
                follow(&before_resolution(cast, false), &[("resolve", 0)])
            } else {
                let mut attack = combat(root, false).unwrap();
                let attacker = permanent(
                    &mut attack,
                    if r.state == "orphans-taps" {
                        "Orphans of the Wheat"
                    } else {
                        "Nashi, Searcher in the Dark"
                    },
                );
                while attack.action_space_kind() == Some(ActionSpaceKind::DeclareAttacker) {
                    let offered = actions(&mut attack);
                    let index = offered.iter().position(|a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == attacker))
                        .or_else(|| offered.iter().position(|a| matches!(a, Action::DeclareAttacker { attack: None, .. }))).unwrap();
                    attack.step(index as i64).unwrap();
                }
                attack
            };
            let trigger = until(start, "trigger", |e| {
                let g = e.fixture_game_mut();
                g.state.stack_objects.len() == 1 && g.state.priority.consecutive_passes == 1
            });
            let mut pick = follow(&trigger, &[("resolve", 0)]);
            assert_eq!(
                actions(&mut pick)
                    .iter()
                    .filter(|a| matches!(a, Action::SelectCard { .. }))
                    .count(),
                r.size
            );
            points.push(("resolve-batch".into(), trigger));
            points.push(("pick".into(), pick.fork().unwrap()));
            if r.state == "miasma-discard" {
                for _ in 0..r.size {
                    choose(&mut pick, |a| matches!(a, Action::SelectCard { .. }));
                }
                assert_eq!(
                    actions(&mut pick)
                        .iter()
                        .filter(|a| matches!(a, Action::ChooseTarget { .. }))
                        .count(),
                    r.size + 1
                );
                points.push(("targets".into(), pick));
            }
            return points;
        }
        "mindskinner-mill" | "mindskinner-order" => {
            let mut attack = combat(root, false).unwrap();
            while attack.action_space_kind() == Some(ActionSpaceKind::DeclareAttacker) {
                choose(&mut attack, |a| {
                    matches!(
                        a,
                        Action::DeclareAttacker {
                            attack: Some(_),
                            ..
                        }
                    )
                });
            }
            let damage = until(attack, "damage", |env| {
                let g = env.fixture_game_mut();
                g.state.turn.current_step_kind() == super::StepKind::DeclareBlockers
                    && g.state.priority.consecutive_passes == 1
            });
            let mut after = follow(&damage, &[("damage", 0)]);
            points.push(("damage".into(), damage.fork().unwrap()));
            if r.state == "mindskinner-order" {
                points.push(("resolve-batch".into(), damage));
                for i in 0..r.size {
                    if i == 0 || i + 1 == r.size {
                        points.push((format!("order-{i}"), after.fork().unwrap()));
                    }
                    choose(&mut after, |a| matches!(a, Action::ChooseMode { .. }));
                }
            }
            let game = after.fixture_game_mut();
            assert_eq!(game.state.players[1].life, 20);
            assert!(
                game.state
                    .zones
                    .zone_objects(ZoneType::Graveyard, PlayerId(1))
                    .len()
                    >= r.size + 9
            );
        }
        "rescuer-convoke" => {
            let mut pay = follow(root, &[("cast", 0)]);
            assert!(actions(&mut pay)
                .iter()
                .any(|a| matches!(a, Action::WaterbendTap { .. })));
            points.push(("payment".into(), pay));
        }
        "sprinter-wipe" => {
            let wipe = before_resolution(follow(root, &[("cast", 0)]), false);
            let mut after = follow(&wipe, &[("resolve", 0)]);
            assert_eq!(
                after
                    .fixture_game_mut()
                    .state
                    .turn
                    .died_this_turn
                    .as_ref()
                    .unwrap()
                    .len(),
                r.size
            );
            assert!(actions(&mut after)
                .iter()
                .any(|a| matches!(a, Action::CastSpell { .. })));
            points.push(("resolution-wipe".into(), wipe));
            points.push(("graveyard".into(), after));
        }
        "winter-cleanup" => {
            assert_eq!(e.fixture_game_mut().maximum_hand_size(PlayerId(0)), Some(3));
            let end = until(root.fork().unwrap(), "cleanup", |env| {
                let g = env.fixture_game_mut();
                g.state.turn.current_step_kind() == super::StepKind::End
                    && g.state.priority.consecutive_passes == 1
            });
            points.push(("before-expiry".into(), end));
        }
        "swarmweaver-insects" => {
            let cast = before_resolution(follow(root, &[("cast", 0)]), false);
            let entry = before_resolution(follow(&cast, &[("resolve", 0)]), false);
            let order = follow(&entry, &[("resolve", 0)]);
            assert_eq!(
                order.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            assert_eq!(order.action_count().unwrap(), r.size);
            points.push(("resolution-entry".into(), entry));
            points.push(("order".into(), order));
        }
        "peeper-payment" => {
            let peeper = permanent(&mut e, "Creeping Peeper");
            assert_eq!(
                actions(&mut e)
                    .iter()
                    .filter(|a| matches!(a, Action::CastSpell { .. }))
                    .count(),
                4
            );
            for (label, unlock) in [("unlock", true), ("turn-up", false)] {
                let mut pay = root.fork().unwrap();
                choose(&mut pay, |a| match a {
                    Action::UnlockDoor { .. } => unlock,
                    Action::TurnFaceUp { .. } => !unlock,
                    _ => false,
                });
                assert!(actions(&mut pay).iter().any(
                    |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == peeper)
                ));
                points.push((label.into(), pay));
            }
            let mut auto = root.fork().unwrap();
            auto.fixture_game_mut().mana_payment[0] = ManaPayment::Auto;
            auto.scenario_refresh().unwrap();
            points.push(("auto".into(), auto));
        }
        "abduction-elves" | "abduction-scions" | "abduction-cradle" => {
            let exile = follow(root, &[("cast", 0)]);
            assert_eq!(exile.action_count().unwrap(), r.size);
            let mut paid = follow(&exile, &[("choice", 0)]);
            assert_eq!(
                paid.fixture_game_mut()
                    .state
                    .zones
                    .zone_objects(ZoneType::Exile, PlayerId(0))
                    .len(),
                1
            );
            points.push(("exile".into(), exile));
        }
        "doomsday-exile" => {
            let spell = before_resolution(follow(root, &[("cast", 0)]), false);
            let etb = before_resolution(follow(&spell, &[("resolve", 0)]), false);
            let mut result = follow(&etb, &[("resolve", 0)]);
            let state = &result.fixture_game_mut().state;
            for player in [PlayerId(0), PlayerId(1)] {
                assert_eq!(state.zones.zone_objects(ZoneType::Library, player).len(), 6);
            }
            assert_eq!(state.fixture_face_down_exile().len(), 36 + 4 * r.size);
            return vec![("resolution".into(), etb), ("settled".into(), result)];
        }
        "broodspinner-combat" => {
            // The number of types is bounded. Grow the board by resolving
            // successive batches before measuring the last one.
            for _ in 1..r.size.div_ceil(4) {
                e = settle(follow(&e, &[("activate", 0)]));
                // Supply each activation separately so generic spending
                // cannot use up a later activation's colored mana.
                e.fixture_game_mut().state.players[0]
                    .mana_pool
                    .add(&Mana::parse("4BG"), None);
                e.scenario_refresh().unwrap();
            }
            let activation = before_resolution(follow(&e, &[("activate", 0)]), false);
            let order = follow(&activation, &[("resolve", 0)]);
            assert_eq!(
                order.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            assert_eq!(order.action_count().unwrap(), 6);
            let board = settle(order.fork().unwrap());
            let attack = combat(&board, false).unwrap();
            let mut all = attack.fork().unwrap();
            while all.action_space_kind() == Some(ActionSpaceKind::DeclareAttacker) {
                choose(&mut all, |a| {
                    matches!(
                        a,
                        Action::DeclareAttacker {
                            attack: Some(_),
                            ..
                        }
                    )
                });
            }
            let mut block = advance_to(all, ActionSpaceKind::DeclareBlocker);
            let combat = block.fixture_game_mut().state.combat.as_ref().unwrap();
            assert_eq!(combat.attackers().count(), 6 + 6 * r.size.div_ceil(4));
            return vec![
                ("resolution".into(), activation),
                ("order".into(), order),
                ("buffed".into(), board),
                ("attack".into(), attack),
                ("block".into(), block),
            ];
        }
        "exposure-tap-mana" | "exposure-cradle" | "isolation-bounce-mana" => {
            let mut pick = follow(root, &[("cast", 0)]);
            assert_eq!(
                pick.action_count().unwrap(),
                r.size
                    + match r.state.as_str() {
                        "exposure-tap-mana" => 2,
                        "exposure-cradle" => 3,
                        _ => 0,
                    }
            );
            if r.state != "isolation-bounce-mana" {
                points.push(("first-tap".into(), pick.fork().unwrap()));
                choose(&mut pick, |a| matches!(a, Action::SelectCard { .. }));
            }
            let mut pay = follow(&pick, &[("choice", 0)]);
            assert!(actions(&mut pay)
                .iter()
                .any(|a| matches!(a, Action::TapForMana { .. })));
            points.push(("payment".into(), pay));
            let mut auto = pick.fork().unwrap();
            auto.fixture_game_mut().mana_payment[0] = ManaPayment::Auto;
            let mut paid = follow(&auto, &[("choice", 0)]);
            assert_eq!(paid.fixture_game_mut().state.stack_objects.len(), 1);
            points.push(("auto".into(), auto));
            points.push(("manual".into(), pick));
        }
        "glimmer-unlocks" | "glimmer-control" => {
            let doors = |env: &mut Env| {
                actions(env)
                    .into_iter()
                    .filter_map(|a| match a {
                        Action::UnlockDoor { object, door, .. } => Some((object, door)),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            let mut funded = doors(&mut e);
            assert_eq!(funded.len(), 2 * r.size);
            if r.state == "glimmer-unlocks" {
                let mut peepers = root.fork().unwrap();
                peepers.fixture_game_mut().state.players[0].mana_pool = Default::default();
                peepers.scenario_refresh().unwrap();
                // Peeper mana can pay for Steaming Sauna, but never the red pip.
                funded.retain(|(_, door)| *door == RoomDoor::Right);
                assert_eq!(funded.len(), r.size);
                assert_eq!(doors(&mut peepers), funded);
                let mut pay = peepers.fork().unwrap();
                choose(&mut pay, |a| {
                    matches!(
                        a,
                        Action::UnlockDoor {
                            door: RoomDoor::Right,
                            ..
                        }
                    )
                });
                assert!(actions(&mut pay)
                    .iter()
                    .any(|a| matches!(a, Action::TapForMana { .. })));
                points.push(("peepers".into(), peepers));
                points.push(("payment".into(), pay));
            }
            let mut auto = root.fork().unwrap();
            auto.fixture_game_mut().mana_payment[0] = ManaPayment::Auto;
            auto.scenario_refresh().unwrap();
            points.push(("auto".into(), auto));
        }
        "shrieker-manifests" => {
            let mut targets = follow(root, &[("activate", 0)]);
            assert_eq!(targets.action_count().unwrap(), r.size);
            let g = targets.fixture_game_mut();
            let ogre = g
                .state
                .permanents
                .iter()
                .flatten()
                .find(|p| {
                    p.controller == PlayerId(0)
                        && g.state[p.object].retained_definition().1.name == "Gray Ogre"
                })
                .unwrap()
                .object;
            let id = g.state.permanent_of(ogre).unwrap();
            let mut chosen = targets.fork().unwrap();
            choose(
                &mut chosen,
                |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == id),
            );
            let reveal = before_resolution(chosen, false);
            let flip = follow(&reveal, &[("resolve", 0)]);
            let mut order = follow(&flip, &[("choice", 0)]);
            assert!(!order.fixture_game_mut().state[ogre].is_face_down());
            assert_eq!(
                order.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            assert_eq!(order.action_count().unwrap(), r.size);
            let shrieker = permanent(&mut e, "Hauntwoods Shrieker");
            let attacks = |a: &Action| matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == shrieker);
            let mut attack = until(root.fork().unwrap(), "Shrieker attack", |e| {
                actions(e).iter().any(attacks)
            });
            choose(&mut attack, attacks);
            let manifest = until(attack, "manifest dread", |e| {
                e.action_space_kind() == Some(ActionSpaceKind::LookAndSelect)
            });
            let watchers = follow(&manifest, &[("choice", 0)]);
            assert_eq!(
                watchers.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            assert_eq!(watchers.action_count().unwrap(), r.size);
            points.extend([
                ("targets".into(), targets),
                ("resolution".into(), reveal),
                ("turn-up".into(), flip),
                ("order".into(), order),
                ("manifest".into(), manifest),
            ]);
        }
        "eerie-graveyard-chain" => {
            let entry = before_resolution(follow(root, &[("cast", 0)]), false);
            let order = follow(&entry, &[("resolve", 0)]);
            assert_eq!(
                order.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            assert_eq!(order.action_count().unwrap(), 3 * r.size);
            let mut door = root.fork().unwrap();
            let state = &mut *door.fixture_game_mut().state;
            let room = state
                .permanents
                .iter_mut()
                .flatten()
                .find(|p| {
                    state.objects[p.object.slot()]
                        .retained_definition()
                        .1
                        .is_room_card()
                })
                .unwrap();
            room.set_designation(RoomDoor::Left.designation(), true);
            state.objects[room.object.slot()].show_room_doors(true, false);
            door.scenario_refresh().unwrap();
            let mut unlocked = door.fork().unwrap();
            choose(&mut unlocked, |a| {
                matches!(
                    a,
                    Action::UnlockDoor {
                        door: RoomDoor::Right,
                        ..
                    }
                )
            });
            assert_eq!(
                unlocked.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            assert_eq!(unlocked.action_count().unwrap(), 3 * r.size);
            let resolve = until(unlocked, "Eerie resolution", |e| {
                let g = e.fixture_game_mut();
                g.state.stack_objects.len() == 3 * r.size
                    && g.state.priority.consecutive_passes == 1
            });
            points.extend([
                ("resolution-entry".into(), entry),
                ("order".into(), order),
                ("second-door".into(), door),
                ("resolution-trigger".into(), resolve),
            ]);
        }
        "gremlin-token-etb" => {
            let cast = before_resolution(follow(root, &[("cast", 0)]), false);
            let entry = before_resolution(follow(&cast, &[("resolve", 0)]), false);
            let order = follow(&entry, &[("resolve", 0)]);
            assert_eq!(
                order.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            assert_eq!(order.action_count().unwrap(), r.size * r.size);
            let loot = until(order.fork().unwrap(), "first loot", |e| {
                e.action_space_kind() == Some(ActionSpaceKind::PayOrNot)
            });
            let mut accepted = loot.fork().unwrap();
            choose(&mut accepted, |a| matches!(a, Action::PayCost { .. }));
            // Accept each source's first loot. Its other queued triggers still resolve.
            let last = until(accepted, "last Gremlin trigger", |e| {
                let g = e.fixture_game_mut();
                g.state.stack_objects.len() == 1
                    && g.state.priority.consecutive_passes == 1
                    && e.action_space_kind() == Some(ActionSpaceKind::Priority)
            });
            let mut done = follow(&last, &[("resolve", 0)]);
            assert_eq!(done.action_space_kind(), Some(ActionSpaceKind::Priority));
            let state = &done.fixture_game_mut().state;
            assert!(state.stack_objects.is_empty());
            assert_eq!(
                state
                    .zones
                    .zone_objects(ZoneType::Graveyard, PlayerId(0))
                    .len(),
                2 * r.size
            );
            points.extend([
                ("resolution-entry".into(), entry),
                ("order".into(), order),
                ("loot".into(), loot),
                ("resolution-trigger".into(), last),
            ]);
        }
        "inspector-manifests" => {
            let pick = until(root.fork().unwrap(), "survival", |e| {
                e.action_space_kind() == Some(ActionSpaceKind::LookAndSelect)
            });
            for point in [&e, &pick] {
                let order = follow(point, &[("choice", 0)]);
                assert_eq!(
                    order.action_space_kind(),
                    Some(ActionSpaceKind::OrderTriggers)
                );
                assert_eq!(order.action_count().unwrap(), r.size);
            }
            points.push(("manifest".into(), pick));
        }
        _ => unreachable!(),
    }
    points.push(("priority".into(), e));
    points
}

// Both abilities allow zero targets. Exercise every transfer and debuff.
pub(super) fn target_path(root: &Env, n: usize) -> Vec<i64> {
    let mut env = root.fork().unwrap();
    let mut path = vec![];
    let mut targets = 0;
    for _ in 0..5 * n + 8 {
        let offered = actions(&mut env);
        let index = if env.action_space_kind() == Some(ActionSpaceKind::Priority) {
            if env.fixture_game_mut().state.stack_objects.is_empty() {
                assert_eq!(targets, n);
                return path;
            }
            super::first_action(&mut env, "resolve").unwrap()
        } else {
            let i = offered
                .iter()
                .position(|a| matches!(a, Action::SelectCard { .. } | Action::ChooseTarget { .. }))
                .unwrap_or(0);
            targets += usize::from(matches!(offered[i], Action::ChooseTarget { .. }));
            i
        };
        path.push(index as i64);
        env.step(index as i64).unwrap();
    }
    panic!("targeted triggers did not settle")
}

#[test]
fn exposure_after_both_elves_attack() {
    let mut root = super::build(&super::recipe("exposure-tap-mana", 4));
    root.determinize(0, managym::flow::search::mix_seed(23, 0))
        .unwrap();
    let mut post = follow(&root, &[("resolve", 0), ("attack", 0), ("attack", 0)]);
    let g = post.fixture_game_mut();
    let untapped = g
        .state
        .permanents
        .iter()
        .flatten()
        .filter(|p| p.controller == PlayerId(0) && !p.tapped)
        .count();
    assert_eq!(untapped, 4);
    assert_eq!(g.state.players[0].mana_pool, Mana::default());
    assert!(
        !actions(&mut post)
            .iter()
            .any(|a| matches!(a, Action::CastSpell { .. })),
        "Four untapped Forests cannot supply 2G and two additional taps"
    );
    // Floating {1} supplies the missing fifth resource on the exact same board.
    post.fixture_game_mut().state.players[0]
        .mana_pool
        .add(&Mana::parse("1"), None);
    post.scenario_refresh().unwrap();
    assert!(
        actions(&mut post)
            .iter()
            .any(|a| matches!(a, Action::CastSpell { .. })),
        "Four untapped Forests plus 1 floating should cast Fear of Exposure"
    );
}

#[test]
fn role_model_replays_pending_and_stacked_counter_transfers() {
    let r = super::recipe("role-model-wipe", 4);
    let (_, mut live) = checkpoints(&super::build(&r), &r).remove(0);
    let path = target_path(&live, r.size);
    live.step(path[0]).unwrap();
    assert_eq!(
        live.action_space_kind(),
        Some(ActionSpaceKind::OrderTriggers)
    );
    let snapshot = live.snapshot().unwrap();
    let mut replay = snapshot.restore(Default::default()).unwrap();
    let mut transfers = 0;
    for &index in &path[1..] {
        let offers = actions(&mut live);
        assert_eq!(offers, actions(&mut replay));
        if matches!(offers[index as usize], Action::ChooseTarget { .. }) {
            assert!(offers.iter().any(|a| matches!(a, Action::Decline { .. })));
            transfers += 1;
        }
        #[cfg(feature = "python")]
        for viewer in 0..2 {
            for frames in [false, true] {
                assert_eq!(
                    live.policy_input_for_player(viewer, 512, frames).unwrap(),
                    replay.policy_input_for_player(viewer, 512, frames).unwrap()
                );
            }
        }
        assert_eq!(live.step(index).unwrap().0, replay.step(index).unwrap().0);
        assert_eq!(live.state_digest().unwrap(), replay.state_digest().unwrap());
    }
    assert_eq!(transfers, r.size);
    assert_eq!(live.action_space_kind(), Some(ActionSpaceKind::Priority));
    let state = &live.fixture_game_mut().state;
    let giant = state
        .permanents
        .iter()
        .flatten()
        .find(|p| state[p.object].name == "Hill Giant")
        .unwrap();
    for kind in [
        CounterKind::PlusOnePlusOne,
        CounterKind::Flying,
        CounterKind::Lifelink,
        CounterKind::Stun,
    ] {
        assert_eq!(giant.counter_count(kind), r.size as i32);
    }
}
