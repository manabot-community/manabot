use super::{
    actions, before_resolution, follow,
    msh::{choose, permanent},
    msh_connive::cast,
    settle, Action, CounterKind, Env, ManaFloats, Recipe, Seat, State,
};
use managym::state::{
    mana::{Color, Mana},
    player::ManaPayment,
};

pub(super) const STATES: &[State] = &[
    State::sized("channel-ballista-x", "Walking Ballista after Channel with a Treasure Vault and 2N+12 life", &[4, 8, 12]),
    State::new("flash-hybrid-payment", "Flash selecting Karn, Gilded Guardian with N lands"),
    State::new("food-chain-wide", "Food Chain funds Shivan Dragon from N creatures of mixed mana values"),
    State::new("improvise-treasures", "Two improvise spells beside N artifacts, alternating Treasures and Equipment"),
    State::new("guildpact-lands", "N nonbasic lands under Magus of the Moon and Leyline of the Guildpact"),
    State::new("independent-kicker-prices", "Vodalian Mindsinger with both kicker colors and N generic sources"),
    State::new("escalate-brutality", "Collective Brutality with N discards and N opposing creatures"),
    State::new("alternative-cast-costs", "Bushwhacker and Invigorate after Opt with N Forests"),
    State::new("summons-land-x", "Devastating Summons with N lands and a floating red mana"),
    State::new("counter-discount", "Lumbering Megasloth beside N creatures with counters"),
    State::new("chancellor-swarm", "Chancellor of the Forge doubles a board of N creatures plus three listeners before Fumigate"),
    State::new("nongeneric-payment", "Jegantha and N lands fund Karn's monocolored hybrid cost"),
    State::new("pooled-producer-choice", "Devour Intellect with N Swamps and a sacrificed Treasure floating black"),
    State::sized("companion-setup", "Both players choose among six companions with N basic lands", &[15, 30, 60]),
];

const LANDS: &[&str] = &["Island", "Mountain", "Plains", "Swamp", "Forest"];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let [a, b] = seats;
    let hand: &[&str] = match name {
        "channel-ballista-x" => {
            a.add("Treasure Vault", 1);
            &["Channel", "Walking Ballista"]
        }
        "flash-hybrid-payment" => {
            a.cycle(LANDS, n);
            &["Flash", "Karn, Gilded Guardian"]
        }
        "food-chain-wide" => {
            a.add("Food Chain", 1);
            a.cycle(
                &[
                    "Llanowar Elves",
                    "Gray Ogre",
                    "Hill Giant",
                    "token.goblin_1_1_r",
                ],
                n,
            );
            &["Shivan Dragon"]
        }
        "improvise-treasures" => {
            a.cycle(&["token.treasure", "Kyoshi Battle Fan"], n);
            a.add("Island", 1);
            a.add("Swamp", 2);
            &["Bastion Inventor", "Herald of Anguish"]
        }
        "guildpact-lands" => {
            a.add("Magus of the Moon", 1);
            a.add("Leyline of the Guildpact", 1);
            a.cycle(&["Treasure Vault", "Ancient Tomb"], n);
            &["Gray Ogre"]
        }
        "independent-kicker-prices" => {
            a.add("Plains", n);
            a.cycle(&["Island", "Island", "Forest", "Mountain"], 4);
            &["Vodalian Mindsinger"]
        }
        "escalate-brutality" => {
            a.hand.extend(std::iter::repeat_n("Hill Giant".into(), n));
            b.add("Gray Ogre", n);
            &["Collective Brutality"]
        }
        "alternative-cast-costs" => {
            a.add("Forest", n);
            a.add("Gray Ogre", 1);
            &["Opt", "Reckless Bushwhacker", "Invigorate"]
        }
        "summons-land-x" => {
            a.cycle(LANDS, n);
            &["Devastating Summons"]
        }
        "counter-discount" => {
            a.add("Gray Ogre", n);
            &["Lumbering Megasloth"]
        }
        "chancellor-swarm" => {
            a.add("Gray Ogre", n);
            a.cycle(
                &[
                    "Krenko, Baron of Tin Street",
                    "Marionette Apprentice",
                    "Warren Soultrader",
                ],
                3,
            );
            &["Chancellor of the Forge", "Fumigate"]
        }
        "nongeneric-payment" => {
            a.add("Jegantha, the Wellspring", 1);
            a.cycle(LANDS, n);
            &["Karn, Gilded Guardian"]
        }
        "pooled-producer-choice" => {
            a.add("Swamp", n);
            a.cycle(&["token.treasure"], 1);
            b.hand.extend(["Gray Ogre".into(), "Hill Giant".into()]);
            &["Devour Intellect"]
        }
        "companion-setup" => {
            let sideboard = [
                "Jegantha, the Wellspring",
                "Kaheera, the Orphanguard",
                "Lurrus of the Dream-Den",
                "Obosh, the Preypiercer",
                "Umori, the Collector",
                "Zirda, the Dawnwaker",
            ];
            for seat in [a, b] {
                seat.sideboard = sideboard.map(String::from).into();
                seat.library_top = vec!["Forest".into(); n];
            }
            return;
        }
        _ => unreachable!(),
    };
    a.hand.extend(hand.iter().map(|s| s.to_string()));
    if matches!(
        name,
        "flash-hybrid-payment" | "chancellor-swarm" | "independent-kicker-prices"
    ) {
        b.add("Mountain", 1);
        b.hand.push("Lightning Bolt".into());
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_floats[0] = ManaFloats::All;
    let pool = match r.state.as_str() {
        "channel-ballista-x" => {
            g.state.players[0].life = (2 * r.size + 12) as i32;
            "GG"
        }
        "counter-discount" => {
            for p in g.state.permanents.iter_mut().flatten() {
                p.change_counters(CounterKind::PlusOnePlusOne, 1);
            }
            "10GG"
        }
        "escalate-brutality" => "1B",
        "alternative-cast-costs" => "URR",
        "summons-land-x" => "R",
        "chancellor-swarm" => "RRRWWWWWWWWW",
        "flash-hybrid-payment" => "1U",
        _ => return,
    };
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    let name = r.state.as_str();
    match name {
        "companion-setup" => {
            assert!(actions(&mut e)
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. })));
            let next = follow(&e, &[("choice", 0)]);
            return vec![("declaration".into(), e), ("second-seat".into(), next)];
        }
        "channel-ballista-x" | "alternative-cast-costs" => {
            e.fixture_game_mut().mana_payment[0] = ManaPayment::Auto;
            cast(
                &mut e,
                if name == "channel-ballista-x" {
                    "Channel"
                } else {
                    "Opt"
                },
            );
            e = settle(e);
            e.fixture_game_mut().mana_payment[0] = ManaPayment::Manual;
        }
        "pooled-producer-choice" => {
            for _ in 0..r.size {
                choose(&mut e, |a| matches!(a, Action::TapForMana { .. }));
            }
            let id = permanent(&mut e, "Treasure Token");
            choose(
                &mut e,
                |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == id),
            );
            choose(
                &mut e,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == Color::Black as usize),
            );
        }
        "nongeneric-payment" => {
            let id = permanent(&mut e, "Jegantha, the Wellspring");
            choose(
                &mut e,
                |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == id),
            );
        }
        _ => {}
    }
    let mut rows = vec![("priority".into(), e.fork().unwrap())];
    if name == "chancellor-swarm" || name == "flash-hybrid-payment" {
        e.fixture_game_mut().mana_payment[0] = ManaPayment::Auto;
        cast(
            &mut e,
            if name == "chancellor-swarm" {
                "Chancellor of the Forge"
            } else {
                "Flash"
            },
        );
        e = before_resolution(e, false);
        rows.push(("resolution".into(), e.fork().unwrap()));
        if name == "chancellor-swarm" {
            e = before_resolution(follow(&e, &[("resolve", 0)]), false);
            rows.push(("resolution-trigger".into(), e.fork().unwrap()));
            e = settle(e);
            cast(&mut e, "Fumigate");
            rows.push(("resolution-wipe".into(), before_resolution(e, false)));
        } else {
            let mut selection = follow(&e, &[("resolve", 0)]);
            rows.push(("select-creature".into(), selection.fork().unwrap()));
            choose(&mut selection, |a| matches!(a, Action::SelectCard { .. }));
            rows.push(("hybrid".into(), selection));
        }
    } else {
        if name == "alternative-cast-costs" {
            let mut invigorate = e.fork().unwrap();
            cast(&mut invigorate, "Invigorate");
            rows.push(("invigorate".into(), invigorate));
            cast(&mut e, "Reckless Bushwhacker");
            rows.push(("surge".into(), e));
            return rows;
        }
        if name == "independent-kicker-prices" {
            e.fixture_game_mut().mana_payment[0] = ManaPayment::Auto;
        }
        let mut paid = follow(&e, &[("cast", 0)]);
        if matches!(name, "summons-land-x" | "channel-ballista-x") {
            let mut payment = paid.fork().unwrap();
            choose(
                &mut payment,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == r.size / 2),
            );
            rows.push(("pay-x".into(), payment));
        }
        if name == "independent-kicker-prices" {
            let mut both = paid.fork().unwrap();
            choose(&mut both, |a| matches!(a, Action::PayCost { .. }));
            rows.push(("second-kicker".into(), both.fork().unwrap()));
            choose(&mut both, |a| matches!(a, Action::PayCost { .. }));
            rows.push(("resolution-entry".into(), before_resolution(both, false)));
        }
        if name == "pooled-producer-choice" {
            if actions(&mut paid)
                .iter()
                .any(|a| matches!(a, Action::PayCost { .. }))
            {
                choose(&mut paid, |a| matches!(a, Action::PayCost { .. }));
            }
            assert_eq!(actions(&mut paid).len(), 2);
        }
        rows.push(("cast".into(), paid));
    }
    rows
}

#[test]
fn crucible_reaches_each_decision() {
    for state in STATES {
        for &size in state.sizes {
            let recipe = super::recipe(state.name, size);
            for (label, env) in checkpoints(&super::build(&recipe), &recipe) {
                assert!(
                    env.action_count().unwrap() > 1,
                    "{} {label} at {size}",
                    state.name
                );
            }
        }
    }
}
