use super::{before_resolution, follow, settle, Env, Recipe, Seat, State};
use managym::state::{
    mana::{Color, Mana},
    player::ManaPayment,
};

pub(super) const STATES: &[State] = &[
    State::new(
        "halls-discards",
        "Dream Halls with Thrill of Possibility and N red creatures competing for two distinct discards",
    ),
    State::new(
        "roots-plants",
        "Reanimate a Gray Ogre beside Insidious Roots and N ready Plants",
    ),
    State::new(
        "opposition-taps",
        "Opposition with N creatures facing N opposing creatures",
    ),
    State::new(
        "weaver-enchantments",
        "Sanctum Weaver beside N enchantments with Craw Wurm in hand",
    ),
    State::new(
        "necro-exile",
        "Necropotence after N activations with N end-step triggers pending",
    ),
    State::new(
        "shark-cycling",
        "Cycle Shark Typhoon with N mana beside Sharks sized 1 through N",
    ),
    State::new(
        "shigeki-channel",
        "Channel Shigeki with N graveyard targets and mana for X up to N",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    match name {
        "halls-discards" => {
            a.add("Dream Halls", 1);
            a.hand.push("Thrill of Possibility".into());
            a.hand.extend(super::hob::distinct_cards(n, |c| {
                c.types.is_creature() && c.colors().contains(&Color::Red)
            }));
        }
        "roots-plants" => {
            a.add("Insidious Roots", 1);
            a.cycle(&["token.plant_0_1_g"], n);
            a.graveyard.push("Gray Ogre".into());
            a.hand.push("Reanimate".into());
            a.hand.push("Craw Wurm".into());
            b.add("Mountain", 1);
            b.hand.push("Lightning Bolt".into());
        }
        "opposition-taps" => {
            a.add("Opposition", 1);
            a.add("Gray Ogre", n);
            b.add("Gray Ogre", n);
        }
        "weaver-enchantments" => {
            a.add("Sanctum Weaver", 1);
            a.add("Forest", 1);
            a.add("Journey to Nowhere", n);
            a.hand.push("Craw Wurm".into());
        }
        "necro-exile" => a.add("Necropotence", 1),
        "shark-cycling" => {
            a.cycle(&["token.shark_x_u_flying"], n);
            a.hand.push("Shark Typhoon".into());
        }
        "shigeki-channel" => {
            a.hand.push("Shigeki, Jukai Visionary".into());
            a.graveyard = super::hob::distinct_cards(n, |c| {
                c.types.is_creature() && c.supertypes.is_empty() && c.activated_abilities.is_empty()
            });
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = if r.state == "halls-discards" {
        ManaPayment::Manual
    } else {
        ManaPayment::Auto
    };
    let pool = match r.state.as_str() {
        "roots-plants" => "B".into(),
        "shigeki-channel" => "GG".repeat(r.size + 1),
        "shark-cycling" => {
            let sharks: Vec<_> = g
                .state
                .permanents
                .iter()
                .flatten()
                .map(|p| p.object)
                .collect();
            for (size, id) in (1..).zip(sharks) {
                g.state[id].define_base_pt(size, size);
            }
            "U".repeat(r.size)
        }
        _ => return,
    };
    g.state.players[0].mana_pool.add(&Mana::parse(&pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    let activate = |e: &Env| follow(e, &[("activate", 0)]);
    match r.state.as_str() {
        "halls-discards" => {
            let discard = follow(root, &[("cast", 0)]);
            assert_eq!(
                discard.action_space_kind(),
                Some(super::ActionSpaceKind::Discard)
            );
            assert_eq!(discard.action_count().unwrap(), r.size);
            rows.push(("discard".into(), discard));
        }
        "roots-plants" => {
            let spell = before_resolution(follow(root, &[("cast", 0)]), false);
            let trigger = before_resolution(follow(&spell, &[("resolve", 0)]), false);
            rows.push(("resolution".into(), trigger));
        }
        "opposition-taps" => {
            let targets = activate(root);
            let cost = follow(&targets, &[("choice", 0)]);
            rows.push(("target".into(), targets));
            rows.push(("tap".into(), cost));
        }
        "necro-exile" => {
            let mut e = root.fork().unwrap();
            for _ in 0..r.size {
                e = settle(activate(&e));
            }
            rows.push(("delayed".into(), e));
        }
        "shark-cycling" | "shigeki-channel" => {
            let x = activate(root);
            if r.state == "shigeki-channel" {
                rows.push(("target".into(), follow(&x, &[("choice", r.size)])));
            }
            rows.push(("x".into(), x));
        }
        "weaver-enchantments" => {}
        _ => unreachable!(),
    }
    rows
}
