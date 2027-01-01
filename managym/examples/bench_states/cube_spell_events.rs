use super::{
    actions, advance_to, before_resolution, follow, hob::vanilla_creatures, msh::choose, Action,
    ActionSpaceKind, Env, PlayerId, Recipe, Seat, State, Target,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "grapeshot-storm",
        "Grapeshot after N spells facing N distinct creatures",
    ),
    State::new(
        "loam-draw",
        "Divination with N copies of Life from the Loam in the graveyard",
    ),
    State::new(
        "ordinary-draw",
        "Divination with N Forests in the graveyard",
    ),
    State::new(
        "harms-way",
        "One Harm's Way splits Pyroclasm damage across N distinct creatures",
    ),
    State::new(
        "harms-way-stack",
        "N Harm's Way shields against Pyroclasm hitting N Gray Ogres",
    ),
    State::new(
        "living-death",
        "Living Death trades N creatures including Blood Artist for N including Guide of Souls",
    ),
    State::new("perish-sweep", "Perish destroys N Craw Wurms"),
    State::new(
        "deluge-tax",
        "Memory Deluge spends N mana under N-4 Lodestone Golems",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    let spell = match name {
        "grapeshot-storm" => {
            b.battlefield.extend(vanilla_creatures(n));
            "Grapeshot"
        }
        "ordinary-draw" | "loam-draw" => {
            let card = if name == "loam-draw" {
                "Life from the Loam"
            } else {
                "Forest"
            };
            a.graveyard = vec![card.into(); n];
            "Divination"
        }
        "harms-way" | "harms-way-stack" => {
            if name == "harms-way" {
                b.battlefield.extend(vanilla_creatures(n));
                b.hand.push("Harm's Way".into());
            } else {
                b.add("Gray Ogre", n);
                b.hand.extend(vec!["Harm's Way".into(); n]);
            }
            "Pyroclasm"
        }
        "living-death" => {
            a.add("Blood Artist", 1);
            a.add("Gray Ogre", n - 1);
            a.graveyard = vec!["Hill Giant".into(); n - 1];
            a.graveyard.push("Guide of Souls".into());
            "Living Death"
        }
        "perish-sweep" => {
            b.add("Craw Wurm", n);
            "Perish"
        }
        "deluge-tax" => {
            b.add("Lodestone Golem", n - 4);
            a.library_top = vanilla_creatures(n);
            "Memory Deluge"
        }
        _ => unreachable!(),
    };
    a.hand.push(spell.into());
}

pub(super) fn prepare(r: &Recipe, e: &mut Env) {
    let g = e.fixture_game_mut();
    g.mana_payment = [ManaPayment::Auto; 2];
    let pool = match r.state.as_str() {
        "grapeshot-storm" => {
            std::sync::Arc::make_mut(&mut g.state.turn.casts).unidentified[0] = r.size as u32;
            "1R".into()
        }
        "ordinary-draw" | "loam-draw" => "2U".into(),
        "harms-way" | "harms-way-stack" => {
            g.state.players[1]
                .mana_pool
                .add(&Mana::parse(&"W".repeat(r.seats[1].hand.len() - 1)), None);
            "1R".into()
        }
        "living-death" => "3BB".into(),
        "perish-sweep" => "2B".into(),
        "deluge-tax" => {
            // Keep Lightning Bolt payable so priority stops before Deluge resolves.
            g.state.players[1]
                .mana_pool
                .add(&Mana::parse(&"R".repeat(r.size)), None);
            format!("{}UU", r.size - 2)
        }
        _ => unreachable!(),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(&pool), None);
}

fn aim(e: &mut Env, player: PlayerId) {
    choose(
        e,
        |a| matches!(a, Action::ChooseTarget { target: Target::Player(p), .. } if *p == player),
    );
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = follow(root, &[("cast", 0)]);
    if r.state == "grapeshot-storm" {
        aim(&mut e, PlayerId(1));
        let mut copy = follow(&e, &[("resolve", 0)]);
        assert_eq!(
            copy.action_space_kind(),
            Some(ActionSpaceKind::ChooseTarget)
        );
        assert!(actions(&mut copy).len() >= r.size);
        let mut points = vec![
            ("resolution-trigger".into(), e),
            ("retarget".into(), copy.fork().unwrap()),
        ];
        for _ in 0..r.size {
            choose(&mut copy, |a| matches!(a, Action::Decline { .. }));
        }
        points.push(("resolution".into(), copy));
        return points;
    }
    if r.state.starts_with("harms-way") {
        for _ in 1..r.seats[1].hand.len() {
            e = before_resolution(e, false);
            let cast = actions(&mut e)
                .iter()
                .position(|a| {
                    matches!(a, Action::CastSpell { object, .. }
                    if e.fixture_game_mut().state[*object].name == "Harm's Way")
                })
                .unwrap();
            e.step(cast as i64).unwrap();
            aim(&mut e, PlayerId(0));
            e = advance_to(e, ActionSpaceKind::LookAndSelect);
            let source = actions(&mut e)
                .iter()
                .position(|a| {
                    matches!(a, Action::SelectCard { object, .. }
                    if e.fixture_game_mut().state[*object].name == "Pyroclasm")
                })
                .unwrap();
            e.step(source as i64).unwrap();
        }
    }
    let resolution = before_resolution(e, false);
    let mut next = follow(&resolution, &[("resolve", 0)]);
    let mut points = vec![("resolution".into(), resolution)];
    match r.state.as_str() {
        "deluge-tax" => {
            assert_eq!(actions(&mut next).len(), r.size);
            points.push(("pick-two".into(), next));
        }
        "loam-draw" | "harms-way" | "harms-way-stack" => {
            assert_eq!(next.action_space_kind(), Some(ActionSpaceKind::Modal));
            points.push(("replacement".into(), next));
        }
        _ => (),
    }
    points
}
