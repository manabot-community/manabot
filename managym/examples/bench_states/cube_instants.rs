use super::{
    actions, before_resolution, first_action, follow, hob, msh::choose, until, Action,
    ActionSpaceKind, Env, PlayerId, Recipe, Seat, State, StepKind, Target,
};
use managym::state::{
    mana::Mana,
    player::{ManaFloats, ManaPayment},
};
use std::sync::Arc;

const APPROACH: &str = "Approach of the Second Sun";

pub(super) const STATES: &[State] = &[
    State::new(
        "pact-singletons",
        "Decline N distinct Tainted Pact exiles before a duplicate",
    ),
    State::new(
        "onslaught-dread",
        "Valgavoth's Onslaught for X=N beside Impact Tremors",
    ),
    State::new(
        "bandage-combat",
        "N attackers hit a player protected by Bandage",
    ),
    State::new("unshielded-combat", "N attackers hit an unprotected player"),
    State::new(
        "filth-lands",
        "Rain of Filth grants sacrifice abilities to N Swamps, half tapped",
    ),
    State::new(
        "disappear-casualty",
        "Make Disappear with N eligible sacrifices",
    ),
    State::new(
        "approach-history",
        "Approach after N distinct spell names per seat, one watched",
    ),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let [s, opp] = seats;
    opp.add("Mountain", 1);
    opp.hand.push("Lightning Bolt".into());
    s.hand.push("Island".into());
    let spell = match name {
        "pact-singletons" => {
            // Keep a land in the opening hand so trivial skipping stops on seat zero.
            let mut cards = hob::distinct_cards(n, |c| c.types.is_land() && c.inset.is_none());
            cards.insert(0, cards[0].clone());
            s.library_top = cards;
            "Tainted Pact"
        }
        "onslaught-dread" => {
            s.add("Impact Tremors", 1);
            s.library_top = vec!["Gray Ogre".into(); 2 * n];
            "Valgavoth's Onslaught"
        }
        "bandage-combat" | "unshielded-combat" => {
            s.cycle(&["Gray Ogre", "Savannah Lions"], n);
            if name == "unshielded-combat" {
                return;
            }
            "Bandage"
        }
        "filth-lands" => {
            s.add("Swamp", n);
            "Rain of Filth"
        }
        "disappear-casualty" => {
            opp.battlefield.extend(hob::distinct_cards(n, |c| {
                c.types.is_creature()
                    && c.power.unwrap_or(0) > 0
                    && c.toughness.unwrap_or(0) > 0
                    && c.supertypes.is_empty()
                    && c.abilities.is_empty()
                    && c.activated_abilities.is_empty()
                    && c.statics.is_empty()
                    && c.replacement_effects.is_empty()
                    && c.keywords.iter().next().is_none()
            }));
            opp.hand = vec!["Make Disappear".into()];
            "Hill Giant"
        }
        "approach-history" => APPROACH,
        _ => unreachable!(),
    };
    s.hand.push(spell.into());
    if name == "filth-lands" {
        s.hand.push("Hypnotic Specter".into());
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    g.state.players[1].life = 500;
    let pool = match r.state.as_str() {
        "pact-singletons" => "1B".into(),
        "onslaught-dread" => format!("{}G", 2 * r.size),
        "bandage-combat" => "W".into(),
        "unshielded-combat" => return,
        "filth-lands" => {
            g.mana_floats[0] = ManaFloats::All;
            for p in g
                .state
                .permanents
                .iter_mut()
                .flatten()
                .take(r.size)
                .step_by(2)
            {
                p.tapped = true;
            }
            "B".into()
        }
        "disappear-casualty" => {
            g.mana_payment[1] = ManaPayment::Auto;
            g.state.players[1].mana_pool.add(&Mana::parse("1U"), None);
            "3R".into()
        }
        "approach-history" => {
            g.state.turn.turn_number = r.size as u32 + 1;
            let casts = Arc::make_mut(&mut g.state.turn.casts);
            for seat in [PlayerId(0), PlayerId(1)] {
                casts.record_name(seat, APPROACH);
                for name in
                    hob::distinct_cards(r.size - 1, |c| c.types.is_instant() && c.inset.is_none())
                {
                    if managym::cards::content_pack::default_content_pack().watches_cast_name(&name)
                    {
                        casts.record_name(seat, &name);
                    }
                }
            }
            "6W".into()
        }
        _ => unreachable!(),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(&pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    let name = r.state.as_str();
    let mut e = if name == "unshielded-combat" {
        root.fork().unwrap()
    } else {
        follow(root, &[("cast", 0)])
    };
    match name {
        "bandage-combat" | "unshielded-combat" => {
            if name == "bandage-combat" {
                choose(&mut e, |a| {
                    matches!(
                        a,
                        Action::ChooseTarget {
                            target: Target::Player(PlayerId(1)),
                            ..
                        }
                    )
                });
            }
            for _ in 0..r.size {
                e = until(e, "attack", |e| first_action(e, "attack").is_some());
                e = follow(&e, &[("attack", 0)]);
            }
            let damage = until(e, "unblocked damage", |e| {
                let s = &e.fixture_game_mut().state;
                s.turn.current_step_kind() == StepKind::DeclareBlockers
                    && s.priority.consecutive_passes == 1
            });
            let mut result = follow(&damage, &[("damage", 0)]);
            assert_eq!(
                result.fixture_game_mut().state.players[1].life,
                500 - 2 * r.size as i32 + i32::from(name == "bandage-combat")
            );
            points.push(("damage".into(), damage));
        }
        "disappear-casualty" => {
            e = until(e, "response", |e| first_action(e, "cast").is_some());
            e = follow(&e, &[("cast", 0)]);
            choose(&mut e, |a| matches!(a, Action::PayCost { .. }));
            if e.action_space_kind() == Some(ActionSpaceKind::ChooseTarget) {
                choose(&mut e, |a| matches!(a, Action::ChooseTarget { .. }));
            }
            assert_eq!(actions(&mut e).len(), r.size, "{:?}", actions(&mut e));
            points.push(("sacrifice".into(), e.fork().unwrap()));
            choose(&mut e, |a| matches!(a, Action::SelectCard { .. }));
            points.push((
                "retarget".into(),
                until(e, "copy", |e| {
                    actions(e)
                        .iter()
                        .any(|a| matches!(a, Action::Decline { .. }))
                }),
            ));
        }
        "onslaught-dread" | "pact-singletons" => {
            if name == "onslaught-dread" {
                choose(
                    &mut e,
                    |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == r.size),
                );
            }
            let resolution = before_resolution(e, false);
            let mut pick = follow(&resolution, &[("resolve", 0)]);
            points.push(("resolve-batch".into(), resolution));
            points.push(("first".into(), pick.fork().unwrap()));
            for _ in 1..r.size {
                if name == "pact-singletons" {
                    assert_eq!(pick.action_space_kind(), Some(ActionSpaceKind::Modal));
                    pick.step(1).unwrap();
                } else {
                    choose(&mut pick, |a| matches!(a, Action::SelectCard { .. }));
                }
            }
            if name == "pact-singletons" {
                assert_eq!(pick.action_space_kind(), Some(ActionSpaceKind::Modal));
                let mut end = pick.fork().unwrap();
                end.step(1).unwrap();
                assert_eq!(
                    end.fixture_game_mut()
                        .state
                        .zones
                        .zone_objects(super::ZoneType::Exile, PlayerId(0))
                        .len(),
                    r.size + 1
                );
            }
            points.push(("last".into(), pick));
        }
        "filth-lands" => {
            let resolution = before_resolution(e, false);
            points.push(("granted".into(), follow(&resolution, &[("resolve", 0)])));
            points.push(("resolution".into(), resolution));
        }
        "approach-history" => points.push(("resolution".into(), before_resolution(e, false))),
        _ => unreachable!(),
    }
    points
}
