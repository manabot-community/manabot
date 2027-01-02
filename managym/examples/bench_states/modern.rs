use super::{
    actions, advance_to, before_resolution, follow, msh::choose, settle, until, Action,
    ActionSpaceKind as Kind, CounterKind, Env, PlayerId, Recipe, Seat, State, Target,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "flames-grants",
        "Past in Flames grants flashback to N spells including split cards and printed flashback",
    ),
    State::new(
        "wish-routes",
        "Two Wishes with N sideboard cards including lands and modal double-faced cards",
    ),
    State::new(
        "ray-stun",
        "Suppression Ray with N energy facing N untapped creatures and one tapped creature",
    ),
    State::new(
        "blaze-pairs",
        "Searing Blaze facing N creatures and N planeswalkers per side",
    ),
    State::new(
        "forager-x",
        "Halo Forager with N spare mana and N spells across both graveyards",
    ),
    State::new(
        "outburst-depth",
        "Violent Outburst with N creatures and N misses before Opt",
    ),
    State::new(
        "extraction-zones",
        "Surgical Extraction finds four copies among N extra cards in each opposing zone",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Island", 1);
    b.hand.push("Opt".into());
    let spell = match name {
        "flames-grants" => {
            a.graveyard = [
                "Fire // Ice",
                "Think Twice",
                "Lightning Bolt",
                "Faithless Looting",
                "Opt",
                "Ponder",
                "Consider",
                "Crash Through",
                "Brainstorm",
                "Preordain",
                "Shock",
                "Firebolt",
                "Lightning Strike",
                "Wrenn's Resolve",
                "Sleight of Hand",
                "Duress",
            ]
            .into_iter()
            .cycle()
            .take(n)
            .map(String::from)
            .collect();
            "Past in Flames"
        }
        "wish-routes" => {
            a.sideboard = [
                "Forest",
                "Boggart Trawler",
                "Opt",
                "Gray Ogre",
                "Island",
                "Sea Gate Restoration",
                "Ponder",
                "Shock",
                "Mountain",
                "Waterlogged Teachings",
                "Consider",
                "Lightning Bolt",
                "Swamp",
                "Razorgrass Ambush",
                "Brainstorm",
                "Sol Ring",
            ]
            .into_iter()
            .cycle()
            .take(n)
            .map(String::from)
            .collect();
            a.hand.push("Wish".into());
            "Wish"
        }
        "ray-stun" => {
            b.add("Gray Ogre", n + 1);
            "Suppression Ray"
        }
        "blaze-pairs" => {
            for seat in [&mut *a, b] {
                seat.add("Gray Ogre", n);
                seat.cycle(
                    &[
                        "Garruk Wildspeaker",
                        "Jace, the Mind Sculptor",
                        "Wrenn and Six",
                        "Liliana of the Veil",
                        "Karn, Scion of Urza",
                        "Chandra, Torch of Defiance",
                        "The Royal Scions",
                        "Elspeth, Knight-Errant",
                        "Vivien Reid",
                        "Dack Fayden",
                        "Teferi, Hero of Dominaria",
                        "Gideon, Ally of Zendikar",
                        "Sorin the Mirthless",
                        "Ajani, Caller of the Pride",
                        "Oko, Thief of Crowns",
                        "The Wandering Emperor",
                    ],
                    n,
                );
            }
            "Searing Blaze"
        }
        "forager-x" => {
            for (i, card) in [
                "Opt",
                "Shock",
                "Living End",
                "Lightning Strike",
                "Brainstorm",
                "Day of Judgment",
                "Time Warp",
                "Treasure Cruise",
            ]
            .into_iter()
            .cycle()
            .take(n)
            .enumerate()
            {
                (if i % 2 == 0 {
                    &mut a.graveyard
                } else {
                    &mut b.graveyard
                })
                .push(card.into());
            }
            "Halo Forager"
        }
        "outburst-depth" => {
            a.add("Gray Ogre", n);
            a.library_top.push("Opt".into());
            a.library_top.extend(
                ["Forest", "Gray Ogre", "Sea Gate Restoration", "Fire // Ice"]
                    .into_iter()
                    .cycle()
                    .take(n)
                    .map(String::from),
            );
            "Violent Outburst"
        }
        "extraction-zones" => {
            b.hand.push("Lightning Bolt".into());
            b.graveyard.push("Lightning Bolt".into());
            b.library_top
                .extend(["Lightning Bolt".into(), "Lightning Bolt".into()]);
            for zone in [&mut b.hand, &mut b.graveyard, &mut b.library_top] {
                zone.extend(std::iter::repeat_n("Gray Ogre".into(), n));
            }
            "Surgical Extraction"
        }
        _ => unreachable!(),
    };
    a.hand.push(spell.into());
    // Keep main phase priority visible even when the last spell spends all mana.
    a.hand.push("Plains".into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment = [ManaPayment::Auto; 2];
    let pool = match r.state.as_str() {
        "flames-grants" => "3R",
        "wish-routes" => "RRRRRR",
        "ray-stun" => {
            g.state.players[0]
                .counters
                .change(CounterKind::Energy, r.size as i32);
            "3WW"
        }
        "blaze-pairs" => "RR",
        "forager-x" => &format!("{}UB", r.size + 1),
        "outburst-depth" => "1RG",
        "extraction-zones" => "B",
        _ => unreachable!(),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
    let s = &mut *g.state;
    let mut ogres = 0;
    for p in s.permanents.iter_mut().flatten() {
        match s.objects[p.object.slot()].name.as_str() {
            "Gray Ogre" => {
                if ogres == 0 && r.state == "ray-stun" {
                    p.tap();
                }
                ogres += 1;
                p.change_counters(CounterKind::PlusOnePlusOne, ogres);
            }
            "Island" => (),
            _ => {
                p.change_counters(CounterKind::Loyalty, 4);
            }
        }
    }
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut cast = follow(root, &[("cast", 0)]);
    match r.state.as_str() {
        "wish-routes" | "flames-grants" => {
            let mut e = settle(cast);
            if r.state == "wish-routes" {
                let wish = e
                    .fixture_game_mut()
                    .state
                    .zones
                    .zone_objects(super::ZoneType::Hand, PlayerId(0))[0];
                choose(
                    &mut e,
                    |a| matches!(a, Action::CastSpell { object, .. } if *object == wish),
                );
                e = settle(e);
            }
            e.fixture_game_mut().state.players[0]
                .mana_pool
                .add(&Mana::parse("8UURRBBWW"), None);
            e.scenario_refresh().unwrap();
            assert!(actions(&mut e).len() >= r.size, "{:?}", actions(&mut e));
            vec![("granted".into(), e)]
        }
        "blaze-pairs" => {
            let mut first = advance_to(cast, Kind::ChooseTarget);
            assert_eq!(actions(&mut first).len(), 2 * r.size + 2);
            let mut second = follow(&first, &[("choice", 0)]);
            assert_eq!(actions(&mut second).len(), r.size);
            vec![
                ("priority".into(), root.fork().unwrap()),
                ("primary".into(), first),
                ("dependent".into(), second),
            ]
        }
        "ray-stun" => {
            choose(&mut cast, |a| {
                matches!(
                    a,
                    Action::ChooseTarget {
                        target: Target::Player(PlayerId(1)),
                        ..
                    }
                )
            });
            let pass = before_resolution(cast, false);
            let energy = follow(&pass, &[("resolve", 0)]);
            let mut picks = energy.fork().unwrap();
            pay_all_energy(&mut picks, |_| {});
            assert_eq!(
                actions(&mut picks)
                    .iter()
                    .filter(|a| matches!(a, Action::SelectCard { .. }))
                    .count(),
                r.size
            );
            let mut last = picks.fork().unwrap();
            for _ in 1..r.size {
                choose(&mut last, |a| matches!(a, Action::SelectCard { .. }));
            }
            vec![
                ("resolve-batch".into(), pass.fork().unwrap()),
                ("resolution".into(), pass),
                ("energy".into(), energy),
                ("first".into(), picks),
                ("last".into(), last),
            ]
        }
        "forager-x" => {
            let mut x = advance_to(cast, Kind::Modal);
            assert_eq!(actions(&mut x).len(), r.size + 2);
            let targets = advance_to(follow(&x, &[("choice", 1)]), Kind::ChooseTarget);
            vec![("payment".into(), x), ("targets".into(), targets)]
        }
        "outburst-depth" => {
            let trigger = until(cast, "cascade", |e| {
                let s = &e.fixture_game_mut().state;
                s.stack_objects.len() == 2 && s.priority.consecutive_passes == 1
            });
            let mut offer = follow(&trigger, &[("resolve", 0)]);
            let bottom = offer.fork().unwrap();
            choose(&mut offer, |a| matches!(a, Action::Decline { .. }));
            let anthem = before_resolution(offer, false);
            vec![
                ("resolution-trigger".into(), trigger),
                ("bottom".into(), bottom),
                ("resolution-anthem".into(), anthem),
            ]
        }
        "extraction-zones" => {
            let mut target = advance_to(cast, Kind::ChooseTarget);
            let bolt = target
                .fixture_game_mut()
                .state
                .zones
                .zone_objects(super::ZoneType::Graveyard, PlayerId(1))[0];
            choose(
                &mut target,
                |a| matches!(a, Action::ChooseTarget { target: Target::GraveyardCard(id), .. } if *id == bolt),
            );
            let pass = before_resolution(target, false);
            let pick = follow(&pass, &[("resolve", 0)]);
            let mut finish = pick.fork().unwrap();
            choose(&mut finish, |a| matches!(a, Action::SelectCard { .. }));
            assert_eq!(
                actions(&mut finish).len(),
                4,
                "three remaining copies and decline"
            );
            vec![
                ("resolution".into(), pass),
                ("pick".into(), pick),
                ("finish".into(), finish),
            ]
        }
        _ => unreachable!(),
    }
}

// Large payment ranges are grouped. The last option at every level pays all energy.
fn pay_all_energy(e: &mut Env, mut record: impl FnMut(i64)) {
    while e.action_space_kind() == Some(Kind::Modal) {
        let index = (actions(e).len() - 1) as i64;
        record(index);
        e.step(index).unwrap();
    }
    assert_eq!(e.action_space_kind(), Some(Kind::LookAndSelect));
}

pub(super) fn stun_path(e: &mut Env, n: usize) -> Vec<i64> {
    let pass = super::first_action(e, "resolve").unwrap() as i64;
    let mut path = vec![pass];
    e.step(pass).unwrap();
    pay_all_energy(e, |index| path.push(index));
    for _ in 0..n {
        let index = actions(e)
            .iter()
            .position(|a| matches!(a, Action::SelectCard { .. }))
            .unwrap() as i64;
        e.step(index).unwrap();
        path.push(index);
    }
    assert_eq!(e.action_space_kind(), Some(Kind::Priority));
    path
}
