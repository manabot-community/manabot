use super::{
    actions, advance_to, before_resolution, follow,
    hob::distinct_cards,
    msh::{choose, permanent},
    msh_connive::cast,
    settle, until, Action, ActionSpaceKind, CounterKind, Env, PlayerId, Recipe, Seat, State,
};
use managym::{
    flow::zones::TransformCause,
    state::{mana::Mana, player::ManaPayment},
};

const OJER: &str = "Ojer Axonil, Deepest Might";
const PING: &str = "End the Festivities";
const RAL: &str = "Ral, Crackling Wit";
const AMALIA: &str = "Amalia Benavides Aguirre";

pub(super) const STATES: &[State] = &[
    State::new(
        "leyline-retarget",
        "N Leylines of Resonance copy Giant Growth among N creatures",
    ),
    State::new(
        "torbran-order",
        "Torbran and N Twinflame Tyrants replace one damage",
    ),
    State::new(
        "ojer-order",
        "Ojer and N Twinflame Tyrants replace one damage",
    ),
    State::new(
        "ping-control",
        "Same N red damage events with Mountain in place of Temple of Power",
    ),
    State::new(
        "ojer-history",
        "Temple of Power after N red noncombat damage events",
    ),
    State::new(
        "ral-double-storm",
        "Two Ral emblems copy Giant Growth after N spells",
    ),
    State::new(
        "sunspine-entry",
        "Sunspine Lynx counts N nonbasics per seat",
    ),
    State::new("get-out-targets", "Get Out targets two among N creatures"),
    State::new(
        "lively-dirge-graveyard",
        "Lively Dirge returns creatures among N within four mana",
    ),
    State::new(
        "deadly-cover-up",
        "Search N Hill Giants across hand, library and graveyard",
    ),
    State::new(
        "amalia-explore-chain",
        "N Cases trigger Amalia N times up to power twenty",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    let spell = match name {
        "leyline-retarget" | "get-out-targets" => {
            a.battlefield = distinct_cards(n, |c| {
                c.types.is_creature()
                    && c.supertypes.is_empty()
                    && c.toughness.unwrap_or_default() > 0
                    && c.statics.is_empty()
                    && c.abilities.is_empty()
                    && c.keywords == Default::default()
            });
            if name == "leyline-retarget" {
                a.add("Leyline of Resonance", n);
                "Giant Growth"
            } else {
                "Get Out"
            }
        }
        "ojer-order" | "torbran-order" => {
            let source = if name == "ojer-order" {
                OJER
            } else {
                "Torbran, Thane of Red Fell"
            };
            a.add(source, 1);
            a.add("Twinflame Tyrant", n);
            PING
        }
        "ojer-history" | "ping-control" => {
            a.add(
                if name == "ojer-history" {
                    OJER
                } else {
                    "Mountain"
                },
                1,
            );
            a.hand = vec![PING.into(); n];
            return;
        }
        "ral-double-storm" => {
            a.add(RAL, 1);
            a.add("Gray Ogre", 1);
            a.add("Hill Giant", 1);
            a.hand.push(RAL.into());
            "Giant Growth"
        }
        "sunspine-entry" => {
            a.add("Restless Reef", n);
            b.add("Restless Reef", n);
            "Sunspine Lynx"
        }
        "lively-dirge-graveyard" => {
            a.graveyard = distinct_cards(n, |c| {
                c.types.is_creature() && c.mana_cost.as_ref().is_some_and(|m| m.mana_value <= 3)
            });
            "Lively Dirge"
        }
        "deadly-cover-up" => {
            a.graveyard = vec!["Gray Ogre".into(), "Hill Giant".into()];
            b.graveyard = vec!["Hill Giant".into(); 1 + n / 4];
            b.hand
                .extend(std::iter::repeat_n("Hill Giant".into(), n / 4));
            b.library_top = vec!["Hill Giant".into(); n - 2 * (n / 4)];
            "Deadly Cover-Up"
        }
        "amalia-explore-chain" => {
            a.add(AMALIA, 1);
            a.add("Case of the Uneaten Feast", n);
            b.add("Gray Ogre", n);
            a.library_top.push("Hill Giant".into());
            "Savannah Lions"
        }
        _ => unreachable!(),
    };
    a.hand.push(spell.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    env.fixture_game_mut().mana_payment = [ManaPayment::Auto; 2];
    let mana = match r.state.as_str() {
        "ojer-history" | "ping-control" => {
            if r.state == "ojer-history" {
                let id = permanent(env, OJER);
                env.fixture_game_mut()
                    .transform_permanent(id, TransformCause::Instruction);
            }
            &format!("3{}", "R".repeat(r.size + 1))
        }
        "ojer-order" | "torbran-order" => "R",
        "ral-double-storm" => "2URGGG",
        "leyline-retarget" => "G",
        "get-out-targets" => "UU",
        "sunspine-entry" => "2RR",
        "deadly-cover-up" => "3BB",
        "lively-dirge-graveyard" => "3B",
        "amalia-explore-chain" => {
            let id = permanent(env, AMALIA);
            env.fixture_game_mut().state.permanents[id]
                .as_mut()
                .unwrap()
                .change_counters(CounterKind::PlusOnePlusOne, 18 - r.size as i32);
            "W"
        }
        _ => unreachable!(),
    };
    env.fixture_game_mut().state.players[0]
        .mana_pool
        .add(&Mana::parse(mana), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let n = r.size;
    let mut e = root.fork().unwrap();
    let mut rows = Vec::new();
    match r.state.as_str() {
        "ojer-history" | "ping-control" => {
            for _ in 1..n {
                e = settle(follow(&e, &[("cast", 0)]));
            }
            let pass = before_resolution(follow(&e, &[("cast", 0)]), false);
            e = settle(pass.fork().unwrap());
            rows.push(("resolution".into(), pass));
            let temple = r.state == "ojer-history";
            assert_eq!(
                e.fixture_game_mut()
                    .state
                    .turn
                    .damage_dealt_this_turn
                    .as_deref()
                    .map_or(0, Vec::len),
                if temple { n } else { 0 }
            );
            if temple {
                assert!(super::first_action(&mut e, "activate").is_some());
                rows.push(("history".into(), e));
            }
        }
        "leyline-retarget" | "ral-double-storm" => {
            let storm = r.state == "ral-double-storm";
            if storm {
                for i in 0..2 {
                    if i == 1 {
                        cast(&mut e, RAL);
                        e = settle(e);
                    }
                    let id = permanent(&mut e, RAL);
                    let p = e.fixture_game_mut().state.permanents[id].as_mut().unwrap();
                    p.change_counters(
                        CounterKind::Loyalty,
                        10 - p.counter_count(CounterKind::Loyalty),
                    );
                    e.scenario_refresh().unwrap();
                    choose(&mut e, |a| {
                        matches!(
                            a,
                            Action::ActivateAbility {
                                ability_index: 2,
                                ..
                            }
                        )
                    });
                    e = settle(e);
                }
                // The second Ral accounts for one of the N earlier spells.
                let turn = &mut e.fixture_game_mut().state.turn;
                std::sync::Arc::make_mut(&mut turn.casts).unidentified[0] = (n - 1) as u32;
                assert_eq!(turn.spells_cast_so_far() as usize, n);
                e.scenario_refresh().unwrap();
            }
            rows.push(("priority".into(), e.fork().unwrap()));
            cast(&mut e, "Giant Growth");
            rows.push(("original-target".into(), e.fork().unwrap()));
            choose(&mut e, |a| matches!(a, Action::ChooseTarget { .. }));
            let copies = if storm { 2 * n } else { n };
            for i in 0..copies {
                e = until(e, "copy targets", |e| {
                    actions(e)
                        .iter()
                        .any(|a| matches!(a, Action::ChooseTarget { .. }))
                });
                if i == 0 || i + 1 == copies {
                    rows.push((format!("copy-{}", i + 1), e.fork().unwrap()));
                }
                choose(&mut e, |a| matches!(a, Action::Decline { .. }));
            }
        }
        "ojer-order" | "torbran-order" | "sunspine-entry" => {
            let mut pass = before_resolution(follow(root, &[("cast", 0)]), false);
            if r.state == "sunspine-entry" {
                pass = before_resolution(follow(&pass, &[("resolve", 0)]), false);
            } else {
                let order = advance_to(follow(&pass, &[("resolve", 0)]), ActionSpaceKind::Modal);
                assert_eq!(order.action_count().unwrap(), 2);
                rows.push(("order".into(), order));
            }
            rows.push(("resolution".into(), pass));
        }
        "get-out-targets" | "lively-dirge-graveyard" => {
            e = follow(root, &[("cast", 0)]);
            if e.action_space_kind() == Some(ActionSpaceKind::Modal) {
                choose(&mut e, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
            }
            if r.state == "lively-dirge-graveyard" {
                e = until(e, "graveyard selection", |e| {
                    actions(e)
                        .iter()
                        .any(|a| matches!(a, Action::SelectCard { .. }))
                });
            }
            assert!(e.action_count().unwrap() >= n);
            rows.push(("first".into(), e));
        }
        "deadly-cover-up" => {
            cast(&mut e, "Deadly Cover-Up");
            choose(&mut e, |a| matches!(a, Action::PayCost { .. }));
            choose(&mut e, |a| matches!(a, Action::SelectCard { .. }));
            // Trivial skipping collects the only remaining evidence.
            e = until(e, "name", |e| {
                actions(e)
                    .iter()
                    .any(|a| matches!(a, Action::SelectCard { .. }))
            });
            rows.push(("name".into(), e.fork().unwrap()));
            choose(&mut e, |a| matches!(a, Action::SelectCard { .. }));
            assert!(actions(&mut e)
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. })));
            rows.push(("search".into(), e));
        }
        "amalia-explore-chain" => {
            cast(&mut e, "Savannah Lions");
            for i in 0..n {
                e = advance_to(e, ActionSpaceKind::LookAndSelect);
                if i == 0 || i + 1 == n {
                    rows.push((format!("explore-{}", i + 1), e.fork().unwrap()));
                }
                choose(&mut e, |a| matches!(a, Action::Decline { .. }));
            }
            assert_eq!(
                e.fixture_game_mut()
                    .state
                    .zones
                    .battlefield_objects(PlayerId(1))
                    .len(),
                1
            );
        }
        _ => unreachable!(),
    }
    rows
}
