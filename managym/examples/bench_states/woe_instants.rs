use super::{
    actions, before_resolution, follow, msh::choose, Action, ActionSpaceKind, AttachmentTarget,
    CounterKind, Env, PlayerId, Recipe, Seat, State,
};
use managym::state::{mana::Mana, player::ManaPayment};

// Distinct names keep graveyard choices separate. Debut uses the same pool.
const CREATURES: &[&str] = &[
    "Gray Ogre",
    "Hill Giant",
    "Savannah Lions",
    "Bear Cub",
    "Craw Wurm",
    "Fire Elemental",
    "Runeclaw Bear",
    "Glory Seeker",
    "Highborn Vampire",
    "Gigantosaurus",
    "Aegis Turtle",
    "Quakestrider Ceratops",
    "Swab Goblin",
    "Capital Guard",
    "Kyoshi Warrior Guard",
    "Warship Scout",
    "Ordinary Bear",
    "Yargle, Glutton of Urborg",
    "Yargle, Goliath of Otaria",
    "Jibbirik Omnivore",
];

pub(super) const STATES: &[State] = &[
    State::new(
        "asinine-roles",
        "Asinine Antics attaches a Cursed Role to each of N opposing creatures",
    ),
    State::new(
        "asinine-doubled",
        "Doubling Season gives N opposing creatures two Roles each before state-based actions",
    ),
    State::new(
        "graceful-targets",
        "Graceful Takedown targets N enchanted creatures beside N plain creatures",
    ),
    State::new(
        "conquest-batch",
        "Lich-Knights' Conquest sacrifices N tokens and returns N of N+1 creatures",
    ),
    State::new(
        "debut-library",
        "Thunderous Debut sees up to N creatures among the top twenty",
    ),
    State::new(
        "expel-power",
        "Expel the Interlopers chooses a power across N creatures",
    ),
    State::new(
        "stopgap-treasures",
        "Johann's Stopgap can bargain or pay with N Treasures",
    ),
    State::new(
        "torch-treasures",
        "Torch the Tower bargains with N Treasures without a cost reduction",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    a.hand.push("Plains".into());
    let spell = match name {
        "asinine-roles" | "asinine-doubled" => {
            b.add("Gray Ogre", n);
            if name == "asinine-doubled" {
                a.add("Doubling Season", 1);
            }
            "Asinine Antics"
        }
        "graceful-targets" => {
            a.add("Gray Ogre", n);
            a.add("Hill Giant", n);
            a.add("Pacifism", n);
            // Keep a playable land in the seeded opening before scenario injection.
            a.library_top = vec!["Plains".into(); 3 * n];
            b.add("Craw Wurm", 1);
            "Graceful Takedown"
        }
        "conquest-batch" => {
            a.cycle(&["token.goblin_1_1_r"], n);
            a.graveyard = CREATURES
                .iter()
                .cycle()
                .take(n + 1)
                .map(|&name| name.into())
                .collect();
            "Lich-Knights' Conquest"
        }
        "debut-library" => {
            a.library_top = CREATURES.iter().take(n).map(|&name| name.into()).collect();
            a.library_top.resize(20, "Forest".into());
            "Thunderous Debut"
        }
        "expel-power" => {
            a.cycle(
                &["Gray Ogre", "Hill Giant", "Craw Wurm", "Shivan Dragon"],
                n,
            );
            "Expel the Interlopers"
        }
        "stopgap-treasures" | "torch-treasures" => {
            a.cycle(&["token.treasure"], n);
            b.add("Gray Ogre", 1);
            b.add("Hill Giant", 1);
            if name == "torch-treasures" {
                "Torch the Tower"
            } else {
                "Johann's Stopgap"
            }
        }
        _ => unreachable!(),
    };
    a.hand.push(spell.into());
}

pub(super) fn prepare(r: &Recipe, e: &mut Env) {
    let g = e.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    if r.state == "graceful-targets" {
        let state = &mut *g.state;
        let objects = state.zones.battlefield_objects(PlayerId(0)).to_vec();
        let (hosts, auras) = objects.split_at(2 * r.size);
        for (&host, &aura) in hosts.iter().zip(auras) {
            let target = state.live(host).unwrap();
            let id = state.permanent_of(aura).unwrap();
            state.permanents[id].as_mut().unwrap().attached_to =
                Some(AttachmentTarget::Permanent(target));
        }
    }
    if matches!(
        r.state.as_str(),
        "conquest-batch" | "stopgap-treasures" | "torch-treasures"
    ) {
        // Keep each token available as a separate sacrifice choice.
        for (i, p) in g
            .state
            .permanents
            .iter_mut()
            .flatten()
            .take(r.size)
            .enumerate()
        {
            p.change_counters(CounterKind::Quest, i as i32 + 1);
        }
    }
    if !matches!(r.state.as_str(), "stopgap-treasures" | "torch-treasures") {
        g.state.players[0]
            .mana_pool
            .add(&Mana::parse("WWUUBBGGGG"), None);
    }
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    assert_eq!(
        root.current_agent_index(),
        Some(0),
        "expected caster priority"
    );
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    let mut e = follow(root, &[("cast", 0)]);
    match r.state.as_str() {
        "graceful-targets" => {
            for i in 0..r.size {
                if i == 0 || i == r.size / 2 {
                    points.push((
                        if i == 0 { "first" } else { "middle" }.into(),
                        e.fork().unwrap(),
                    ));
                }
                choose(&mut e, |a| matches!(a, Action::ChooseTarget { .. }));
            }
            points.push(("other".into(), e));
        }
        "stopgap-treasures" | "torch-treasures" => {
            assert_eq!(e.action_space_kind(), Some(ActionSpaceKind::PayOrNot));
            points.push(("bargain".into(), e.fork().unwrap()));
            choose(&mut e, |a| matches!(a, Action::PayCost { .. }));
            assert_eq!(e.action_space_kind(), Some(ActionSpaceKind::ChooseTarget));
            points.push(("bargained".into(), e));
        }
        _ => {
            let start = before_resolution(e, false);
            if matches!(r.state.as_str(), "debut-library" | "conquest-batch") {
                let count = if r.state == "debut-library" {
                    r.size.min(20)
                } else {
                    r.size
                };
                let mut picks = follow(&start, &[("resolve", 0)]);
                assert_eq!(
                    actions(&mut picks)
                        .iter()
                        .filter(|a| matches!(a, Action::SelectCard { .. }))
                        .count(),
                    count
                );
                points.push(("first".into(), picks));
            }
            points.push(("resolve-batch".into(), start));
        }
    }
    points
}
