use super::{
    before_resolution, fin_history::unblocked_damage, follow, hob, msh::choose, msh_connive::cast,
    settle, Action, ActionSpaceKind, Env, Recipe, Seat, State,
};
use managym::state::{mana::Mana, permanent::CounterKind, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new("otj-vault", "Betrayal at the Vault among N creatures"),
    State::new(
        "otj-trash",
        "Trash the Town with all three modes among N creatures",
    ),
    State::new("otj-shot", "Trick Shot among N creature tokens"),
    State::new("otj-reflection", "Fleeting Reflection among N creatures"),
    State::new(
        "otj-surprise",
        "Smuggler's Surprise chooses two of N creatures beside N Prosperous Innkeepers",
    ),
    State::new("otj-draw", "N Trash the Town draw triggers on one attacker"),
    State::new(
        "otj-heist",
        "N Great Train Heists grant extra combats and Treasure triggers to N attackers",
    ),
    State::new("otj-heist-one", "N Great Train Heists with one attacker"),
    State::new(
        "otj-slick",
        "Slick Sequence after N prior casts with an immediate match",
    ),
    State::new("otj-salvo", "Thunder Salvo after N prior casts"),
    State::new(
        "otj-round",
        "Another Round flickers N Hamlet Gluttons five times",
    ),
    State::new("otj-carnage", "Pitiless Carnage sacrifices N Ox tokens"),
    State::new(
        "otj-job",
        "One Last Job returns Pacifism among N creatures including Tourach",
    ),
    State::new(
        "otj-grift",
        "Shifting Grift announces all modes among N targets of each type",
    ),
    State::new(
        "otj-round-plain",
        "Another Round flickers N Gray Ogres five times without triggers",
    ),
];

fn spell(name: &str) -> (&'static str, &'static str, &'static [usize]) {
    match name {
        "otj-round" | "otj-round-plain" => ("Another Round", "W10", &[4]),
        "otj-carnage" => ("Pitiless Carnage", "B3", &[]),
        "otj-job" => ("One Last Job", "W3", &[]),
        "otj-grift" => ("Shifting Grift", "UU4", &[0, 1, 2]),
        "otj-vault" => ("Betrayal at the Vault", "GG4", &[]),
        "otj-trash" => ("Trash the Town", "G4", &[0, 1, 2]),
        "otj-shot" => ("Trick Shot", "R4", &[]),
        "otj-reflection" => ("Fleeting Reflection", "U1", &[]),
        "otj-surprise" => ("Smuggler's Surprise", "GG7", &[1]),
        "otj-draw" => ("Trash the Town", "GG", &[2]),
        "otj-heist" | "otj-heist-one" => ("Great Train Heist", "RRRRR", &[0, 2]),
        "otj-slick" => ("Slick Sequence", "UR", &[]),
        "otj-salvo" => ("Thunder Salvo", "RR", &[]),
        _ => unreachable!(),
    }
}

pub(super) fn seats(name: &str, n: usize, [us, them]: &mut [Seat; 2]) {
    let copies = match name {
        "otj-heist" | "otj-heist-one" | "otj-draw" => {
            us.add("Gray Ogre", if name == "otj-heist" { n } else { 1 });
            us.add("Mountain", 2);
            us.hand.push("Lightning Bolt".into());
            us.library_top = vec!["Island".into(); 2 * n];
            n
        }
        "otj-surprise" => {
            us.add("Prosperous Innkeeper", n);
            us.hand = hob::vanilla_creatures(n);
            1
        }
        "otj-round" => {
            us.add("Hamlet Glutton", n);
            1
        }
        "otj-job" => {
            us.graveyard.push("Pacifism".into());
            us.add("Tourach, Dread Cantor", 1);
            us.cycle(&["Gray Ogre", "Craw Wurm"], n - 1);
            1
        }
        "otj-grift" => {
            for card in ["Gray Ogre", "Bonesplitter", "Impact Tremors"] {
                us.add(card, n / 2);
                them.add(card, n - n / 2);
            }
            1
        }
        "otj-shot" | "otj-carnage" => {
            if name == "otj-carnage" {
                us.library_top = vec!["Island".into(); n];
            }
            us.cycle(&["token.ox_2_2_w"], n);
            1
        }
        "otj-slick" => {
            us.library_top = vec!["Island".into(); n + 1];
            n + 1
        }
        "otj-salvo" => {
            us.add("Gray Ogre", 1);
            n + 1
        }
        _ => {
            us.add("Gray Ogre", n);
            1
        }
    };
    us.hand
        .splice(..0, std::iter::repeat_n(spell(name).0.to_string(), copies));
    them.add("Mountain", 1);
    them.hand.push("Lightning Bolt".into());
}

pub(super) fn prepare(r: &Recipe, e: &mut Env) {
    let g = e.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    g.state.players[0].life = 1000;
    g.state.players[1].life = 1000;
    if r.state.starts_with("otj-heist") {
        return;
    }
    let (card, cost, _) = spell(&r.state);
    for _ in r.seats[0].hand.iter().filter(|s| *s == card) {
        g.state.players[0].mana_pool.add(&Mana::parse(cost), None);
    }
    // Keep target choices distinct, and keep the Salvo target alive through setup.
    let state = &mut *g.state;
    for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
        if state.objects[p.object.slot()].name == "Mountain" {
            continue;
        }
        p.change_counters(
            CounterKind::PlusOnePlusOne,
            if r.state == "otj-salvo" {
                5000
            } else {
                i as i32
            },
        );
    }
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    let (card, pool, modes) = spell(&r.state);
    if r.state.starts_with("otj-heist") {
        e = super::until(e, "combat priority", |e| {
            e.fixture_game_mut().state.turn.current_step_kind()
                == super::StepKind::BeginningOfCombat
                && e.fixture_game_mut().state.priority.consecutive_passes == 0
        });
        for _ in 0..r.size {
            e.fixture_game_mut().state.players[0]
                .mana_pool
                .add(&Mana::parse(pool), None);
        }
        e.scenario_refresh().unwrap();
    }
    if matches!(r.state.as_str(), "otj-salvo" | "otj-slick") {
        for _ in 0..r.size {
            cast(&mut e, card);
            e = settle(e);
        }
        assert_eq!(
            e.fixture_game_mut().state.turn.casts.this_turn[0].len(),
            r.size
        );
    }
    let mut points = vec![("priority".into(), e.fork().unwrap())];
    let combat = matches!(r.state.as_str(), "otj-heist" | "otj-heist-one" | "otj-draw");
    for i in 0..if combat { r.size } else { 1 } {
        cast(&mut e, card);
        for &wanted in modes {
            if i == 0 {
                points.push((format!("mode-{wanted}"), e.fork().unwrap()));
            }
            choose(
                &mut e,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == wanted),
            );
        }
        if e.action_space_kind() == Some(ActionSpaceKind::Modal) {
            choose(&mut e, |a| matches!(a, Action::Decline { .. }));
        }
        let mut index = 0;
        while e.action_space_kind() == Some(ActionSpaceKind::ChooseTarget) {
            if i == 0 {
                points.push((format!("target-{index}"), e.fork().unwrap()));
            }
            choose(&mut e, |a| matches!(a, Action::ChooseTarget { .. }));
            index += 1;
        }
        if r.state == "otj-grift" {
            assert_eq!(index, 6);
        }
        let pass = before_resolution(e, false);
        match r.state.as_str() {
            "otj-round" | "otj-round-plain" | "otj-carnage" => {
                points.push(("first-pick".into(), follow(&pass, &[("resolve", 0)])));
                points.push(("resolve-batch".into(), pass.fork().unwrap()));
            }
            "otj-job" => {
                let hosts = follow(&pass, &[("resolve", 0)]);
                assert_eq!(hosts.action_count().unwrap(), r.size - 1);
                points.push(("host".into(), hosts));
            }
            _ => {}
        }
        if combat {
            e = settle(pass);
            continue;
        }
        if r.state == "otj-surprise" {
            let mut pick = follow(&pass, &[("resolve", 0)]);
            for j in 0..2 {
                assert_eq!(pick.action_count().unwrap(), r.size + 1 - j);
                points.push((format!("pick-{j}"), pick.fork().unwrap()));
                choose(&mut pick, |a| matches!(a, Action::SelectCard { .. }));
            }
            assert_eq!(pick.action_count().unwrap(), 2 * r.size);
            points.push(("entry".into(), pick));
        }
        points.push(("resolution".into(), pass));
        return points;
    }
    if r.state.starts_with("otj-heist") {
        assert_eq!(
            e.fixture_game_mut().state.turn.additional_combats().count(),
            r.size
        );
    }
    let damage = unblocked_damage(&e);
    let triggers = follow(&damage, &[("damage", 0)]);
    let attackers = if r.state == "otj-heist" { r.size } else { 1 };
    assert_eq!(triggers.action_count().unwrap(), attackers * r.size);
    points.push(("triggers".into(), triggers));
    points.push(("damage".into(), damage));
    points
}

pub(super) fn selection_path(env: &mut Env, pass: usize, recipe: &Recipe) -> Vec<i64> {
    let passes = if recipe.state == "otj-carnage" { 1 } else { 5 };
    let picks = passes * recipe.size;
    let mut path = vec![pass as i64];
    env.step(pass as i64).unwrap();
    for _ in 0..picks {
        let pick = super::actions(env)
            .iter()
            .position(|a| matches!(a, Action::SelectCard { .. }))
            .unwrap() as i64;
        path.push(pick);
        env.step(pick).unwrap();
    }
    if recipe.state == "otj-round" {
        assert_eq!(
            env.action_space_kind(),
            Some(ActionSpaceKind::OrderTriggers)
        );
        assert_eq!(env.action_count().unwrap(), picks);
        for _ in 1..picks {
            assert_eq!(
                env.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            path.push(0);
            env.step(0).unwrap();
        }
    }
    path
}
