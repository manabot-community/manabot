use super::{
    advance_to, first_action, follow, msh::choose, Action, ActionSpaceKind, CounterKind, Env,
    PlayerId, Recipe, Seat, State, Target, ZoneType,
};
use managym::{
    flow::trigger::{ExileLink, ExileReturn},
    state::{ability::AbilitySet, mana::Mana, player::ManaPayment},
};

pub(super) const STATES: &[State] = &[
    State::new(
        "tendrils-storm",
        "Tendrils of Agony after N spells, draining the opponent",
    ),
    State::new(
        "grindstone-mill",
        "Grindstone mills N red cards followed by two Plains",
    ),
    State::new("frantic-untap", "Frantic Search among N tapped lands"),
    State::new(
        "spiral-untap",
        "Time Spiral among N tapped lands and N graveyard cards",
    ),
    State::new(
        "epiphany-discard",
        "Occult Epiphany for N with N cards in hand",
    ),
    State::new("pillage-look", "Pillage the Bog looks at twice N lands"),
    State::new("oracle-look", "Thassa's Oracle beside N blue pips"),
    State::new(
        "vacuum-return",
        "Ghost Vacuum returns N linked Helpful Hunters",
    ),
    State::new("upheaval-bounce", "Upheaval returns N creatures"),
    State::new(
        "twister-shuffle",
        "Timetwister with N cards each in hand and graveyard",
    ),
    State::new("wheel-discard", "Wheel of Fortune discards N cards"),
    State::new(
        "identity-copy",
        "Fractured Identity copies a Helpful Hunter under Anthem of Champions among N creatures with distinct counter counts",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.hand.push("Lightning Bolt".into());
    b.add("Mountain", 1);
    let spell = match name {
        "tendrils-storm" => "Tendrils of Agony",
        "grindstone-mill" => {
            a.add("Grindstone", 1);
            b.library_top = vec!["Gray Ogre".into(); n];
            return;
        }
        "frantic-untap" | "spiral-untap" | "pillage-look" => {
            a.add("Island", n);
            match name {
                "frantic-untap" => {
                    a.library_top = vec!["Island".into(); 2];
                    "Frantic Search"
                }
                "spiral-untap" => {
                    a.fill_graveyard(n);
                    "Time Spiral"
                }
                _ => {
                    a.library_top = vec!["Gray Ogre".into(); 2 * n];
                    "Pillage the Bog"
                }
            }
        }
        "oracle-look" => {
            a.add("Wind Drake", n);
            a.library_top = vec!["Forest".into(); n];
            "Thassa's Oracle"
        }
        "vacuum-return" => {
            a.add("Ghost Vacuum", 1);
            a.graveyard = vec!["Helpful Hunter".into(); n];
            a.library_top = vec!["Forest".into(); n];
            return;
        }
        "upheaval-bounce" => {
            a.add("Gray Ogre", n);
            "Upheaval"
        }
        "identity-copy" => {
            b.add("Helpful Hunter", n);
            b.add("Anthem of Champions", 1);
            "Fractured Identity"
        }
        "twister-shuffle" | "wheel-discard" | "epiphany-discard" => {
            a.hand = super::GRAVEYARD
                .iter()
                .cycle()
                .take(n)
                .map(|s| s.to_string())
                .collect();
            match name {
                "twister-shuffle" => {
                    a.fill_graveyard(n);
                    "Timetwister"
                }
                "wheel-discard" => "Wheel of Fortune",
                _ => {
                    a.library_top = vec!["Island".into(); n];
                    "Occult Epiphany"
                }
            }
        }
        _ => unreachable!(),
    };
    a.hand.insert(0, spell.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment = [ManaPayment::Auto; 2];
    let n = r.size;
    let me = PlayerId(0);
    let pool = match r.state.as_str() {
        "tendrils-storm" => {
            std::sync::Arc::make_mut(&mut g.state.turn.casts).unidentified[0] = n as u32;
            g.state.players[1].life = 20 + 2 * n as i32;
            "2BB"
        }
        "grindstone-mill" => "3",
        "vacuum-return" => {
            let source = g.state.zones.battlefield_objects(me)[0];
            let ability_set = AbilitySet::Printed(g.state[source].definition_id);
            let turn = g.state.turn.turn_number;
            for card in g.state.zones.zone_objects(ZoneType::Graveyard, me).to_vec() {
                let exiled_object = g.move_object(card, ZoneType::Exile);
                g.state.exile_links.push(ExileLink {
                    source,
                    ability_set,
                    exiled_object,
                    turn,
                    returns: ExileReturn::Never,
                });
            }
            "6"
        }
        "epiphany-discard" => &format!("{n}U"),
        "oracle-look" => "UU",
        "pillage-look" => "BG",
        "wheel-discard" => "2R",
        "twister-shuffle" => "2U",
        "upheaval-bounce" => "4UU",
        "identity-copy" => "3WU",
        "frantic-untap" => "2U",
        "spiral-untap" => "4UU",
        _ => unreachable!(),
    };
    for (i, p) in g.state.permanents.iter_mut().flatten().enumerate() {
        if p.controller == me
            && matches!(
                r.state.as_str(),
                "frantic-untap" | "spiral-untap" | "pillage-look"
            )
        {
            p.tapped = true;
            p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
        } else if r.state == "identity-copy" && p.controller != me {
            p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
        }
    }
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let name = r.state.as_str();
    let mut e = follow(
        root,
        &[(
            if matches!(name, "vacuum-return" | "grindstone-mill") {
                "activate"
            } else {
                "cast"
            },
            0,
        )],
    );
    match name {
        "epiphany-discard" => choose(
            &mut e,
            |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == r.size),
        ),
        "grindstone-mill" | "tendrils-storm" => choose(&mut e, |a| {
            matches!(
                a,
                Action::ChooseTarget {
                    target: Target::Player(PlayerId(1)),
                    ..
                }
            )
        }),
        "identity-copy" => choose(&mut e, |a| {
            matches!(
                a,
                Action::ChooseTarget {
                    target: Target::Permanent(_),
                    ..
                }
            )
        }),
        _ => (),
    }
    let mut e = advance_to(e, ActionSpaceKind::Priority);
    assert!(
        !e.fixture_game_mut().state.stack_objects.is_empty(),
        "{name}"
    );
    let mut rows = vec![("resolve-batch".into(), e.fork().unwrap())];
    resolution_path(&mut e, |e| rows.push(("choice".into(), e.fork().unwrap())));
    let state = &e.fixture_game_mut().state;
    match name {
        "grindstone-mill" => assert_eq!(
            state
                .zones
                .zone_objects(ZoneType::Graveyard, PlayerId(1))
                .len(),
            r.size + 2
        ),
        "vacuum-return" => assert_eq!(state.zones.battlefield_objects(PlayerId(0)).len(), r.size),
        "tendrils-storm" => assert_eq!(state.players[1].life, 18),
        "identity-copy" => assert_eq!(state.zones.battlefield_objects(PlayerId(0)).len(), 1),
        "frantic-untap" | "spiral-untap" => {
            let limit = if name == "frantic-untap" { 3 } else { 6 };
            assert_eq!(
                state
                    .permanents
                    .iter()
                    .flatten()
                    .filter(|p| p.controller == PlayerId(0) && !p.tapped)
                    .count(),
                r.size.min(limit)
            );
        }
        "upheaval-bounce" => assert!(state.zones.battlefield_objects(PlayerId(0)).is_empty()),
        _ => (),
    }
    rows
}

// Record passes and picks before timing so discovery doesn't count as engine work.
pub(super) fn resolution_path(e: &mut Env, first_choice: impl FnOnce(&Env)) -> Vec<i64> {
    let mut path = Vec::new();
    let mut choice = Some(first_choice);
    for _ in 0..1024 {
        let index = if e.action_space_kind() == Some(ActionSpaceKind::Priority) {
            if e.fixture_game_mut().state.stack_objects.is_empty() {
                return path;
            }
            first_action(e, "resolve").unwrap()
        } else {
            if let Some(save) = choice.take() {
                save(e);
            }
            let offered = super::actions(e);
            // Keep the original storm target and take available land or library picks.
            offered
                .iter()
                .position(|a| matches!(a, Action::SelectCard { .. }))
                .or_else(|| {
                    offered
                        .iter()
                        .position(|a| matches!(a, Action::Decline { .. }))
                })
                .unwrap_or(0)
        };
        path.push(index as i64);
        e.step(index as i64).unwrap();
    }
    panic!("unresolved batch");
}
