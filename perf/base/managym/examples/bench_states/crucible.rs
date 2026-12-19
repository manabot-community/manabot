use super::{
    actions, advance_to, before_resolution, follow,
    msh::{choose, permanent},
    settle, until, Action, ActionSpaceKind, Env, PlayerId, Recipe, Seat, State, StepKind, Target,
    ZoneType,
};
use managym::{
    flow::{trigger::ExileLink, zones::TransformCause},
    state::{ability::AbilitySet, mana::Mana, permanent::CounterKind, player::ManaPayment},
};

const AJANI: &str = "Ajani, Nacatl Pariah";
const BOLT: &str = "Lightning Bolt";
const FLESH: &str = "Phyrexian Fleshgorger";
const IMAGE: &str = "Phantasmal Image";
const VAROLZ: &str = "Varolz, the Scar-Striped";
const EMPEROR: &str = "Emperor of Bones";
const STORM: &str = "Sea Gate Stormcaller";
const SPLIT: &str = "Consign // Oblivion";
const SQUEE: &str = "Squee, the Immortal";

pub(super) const STATES: &[State] = &[
    State::new(
        "precursor-storm",
        "Two Precursor Golems and N Golem tokens, order copies of Lightning Bolt",
    ),
    State::new(
        "varolz-grave",
        "Varolz grants scavenge across N mixed creature cards",
    ),
    State::new(
        "varolz-control",
        "Same graveyard with Gray Ogre instead of Varolz",
    ),
    State::new(
        "plot-control",
        "4N Gray Ogres in hand without Plot, at sorcery speed",
    ),
    State::new(
        "crucible-profiles",
        "N sets of split, prototype, Adventure, plot, graveyard and exile spells under Aven Interrupter",
    ),
    State::new(
        "image-chain",
        "N Images successively copy a prototype, then the opponent targets the last",
    ),
    State::new(
        "image-control",
        "N Images copying the original prototype directly, opponent targets the last",
    ),
    State::new(
        "stormcaller-targets",
        "Kicked Stormcaller copies a Bolt twice among N creatures",
    ),
    State::new(
        "emperor-links",
        "Emperor adapts beside N linked cards alternating creatures and lands",
    ),
    State::new(
        "counterflux-stack",
        "Overload against N instants interleaved with Guttersnipe triggers",
    ),
    State::new(
        "fury-division",
        "Evoked Fury divides four damage among N creatures",
    ),
    State::new(
        "ajani-cats",
        "Ajani creates N Cats under Parallel Lives with a red permanent (powers of two)",
    ),
    State::new(
        "ajani-keep",
        "Ajani leaves one permanent per type among N mixed nonlands and two planeswalkers",
    ),
    State::new(
        "grave-auras",
        "Animate Dead and Necromancy with flash and N creatures in each graveyard",
    ),
];

fn cycle(cards: &[&str], n: usize) -> Vec<String> {
    cards
        .iter()
        .cycle()
        .take(n)
        .map(|s| s.to_string())
        .collect()
}

pub(super) fn seats(name: &str, n: usize, [s, o]: &mut [Seat; 2]) {
    match name {
        "precursor-storm" => {
            s.add("Precursor Golem", 2);
            s.tokens = vec!["token.golem_3_3".into(); n];
            s.hand.push(BOLT.into());
        }
        "varolz-grave" | "varolz-control" => {
            s.add(
                if name == "varolz-grave" {
                    VAROLZ
                } else {
                    "Gray Ogre"
                },
                1,
            );
            s.graveyard = cycle(&["Gray Ogre", "Marketback Walker", "Dryad Arbor"], n);
        }
        "plot-control" => s.hand = vec!["Gray Ogre".into(); 4 * n],
        "crucible-profiles" => {
            s.hand = cycle(
                &[
                    SPLIT,
                    FLESH,
                    "Bonecrusher Giant",
                    "Slickshot Show-Off",
                    SQUEE,
                ],
                5 * n,
            );
            s.graveyard = cycle(
                &[SPLIT, "Gravecrawler", "Kroxa, Titan of Death's Hunger"],
                3 * n,
            );
            s.add("Gravecrawler", 1);
            o.add("Aven Interrupter", 1);
        }
        "image-chain" | "image-control" => {
            s.hand.push("Opt".into());
            s.hand.push(FLESH.into());
            s.hand.extend(vec![IMAGE.into(); n]);
        }
        "stormcaller-targets" => {
            s.hand.extend([STORM, BOLT].map(String::from));
            o.battlefield = super::hob::vanilla_creatures(n);
        }
        "emperor-links" => {
            s.add(EMPEROR, 1);
            s.graveyard = cycle(&["Gray Ogre", "Island"], n);
        }
        "counterflux-stack" => {
            s.add("Guttersnipe", 1);
            s.hand = vec!["Opt".into(); n + 1];
            o.hand.push("Counterflux".into());
        }
        "fury-division" => {
            s.hand.extend(["Fury", "Hill Giant"].map(String::from));
            o.battlefield = super::hob::vanilla_creatures(n);
        }
        "ajani-cats" => {
            assert!(n.is_power_of_two());
            s.add(AJANI, 1);
            s.add("Parallel Lives", n.ilog2() as usize);
            s.add("Hill Giant", 1);
        }
        "ajani-keep" => {
            s.add(AJANI, 1);
            o.add("Chandra, Torch of Defiance", 1);
            o.add("The Theorist, Jace Beleren", 1);
            o.cycle(
                &[
                    "Solemn Simulacrum",
                    "Gray Ogre",
                    "Howling Mine",
                    "Goblin Oriflamme",
                ],
                n,
            );
        }
        "grave-auras" => {
            s.add("High Fae Trickster", 1);
            s.add("Swamp", 4);
            s.hand
                .extend(["Animate Dead", "Necromancy"].map(String::from));
            s.graveyard =
                super::hob::distinct_cards(n, |c| c.types.is_creature() && c.supertypes.is_empty());
            o.graveyard = s.graveyard.clone();
        }
        _ => unreachable!(),
    }
    o.add("Mountain", 1);
    o.hand.push(BOLT.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let name = r.state.as_str();
    if name.starts_with("ajani-") {
        let id = permanent(env, AJANI);
        let g = env.fixture_game_mut();
        g.transform_permanent(id, TransformCause::Instruction);
        g.state.permanents[id]
            .as_mut()
            .unwrap()
            .change_counters(CounterKind::Loyalty, 5);
    }
    if name == "ajani-keep" {
        for walker in ["Chandra, Torch of Defiance", "The Theorist, Jace Beleren"] {
            let id = permanent(env, walker);
            env.fixture_game_mut().state.permanents[id]
                .as_mut()
                .unwrap()
                .change_counters(CounterKind::Loyalty, 4);
        }
    }
    let g = env.fixture_game_mut();
    g.mana_payment = [ManaPayment::Auto; 2];
    if name == "emperor-links" || name == "crucible-profiles" {
        let source = g.state.zones.battlefield_objects(PlayerId(0))[0];
        let ability_set = AbilitySet::Printed(g.state[source].definition_id);
        let zone = if name == "emperor-links" {
            ZoneType::Graveyard
        } else {
            ZoneType::Hand
        };
        for card in g.state.zones.zone_objects(zone, PlayerId(0)).to_vec() {
            if name == "crucible-profiles" && g.state[card].name != SQUEE {
                continue;
            }
            let exiled_object = g.move_object(card, ZoneType::Exile);
            if name == "emperor-links" {
                let turn = g.state.turn.turn_number;
                g.state.exile_links.push(ExileLink {
                    source,
                    ability_set,
                    exiled_object,
                    turn,
                    returns: managym::flow::trigger::ExileReturn::Never,
                });
            }
        }
    }
    let pool = match name {
        "fury-division" | "grave-auras" => return,
        "counterflux-stack" => {
            g.state.players[1].mana_pool.add(&Mana::parse("CUUR"), None);
            "U".repeat(r.size + 1)
        }
        "image-chain" | "image-control" => format!("CBB{}", "UU".repeat(r.size + 1)),
        _ => "CCCCCCUUUUBBBBRRRRGG".into(),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(&pool), None);
}

fn cast(env: &mut Env, name: &str, front: bool) {
    let offered = actions(env);
    let g = env.fixture_game_mut();
    let i = offered
        .iter()
        .position(|a| {
            matches!(a, Action::CastSpell { object, profile, .. }
        if g.state[*object].name == name && profile.is_front() == front)
        })
        .unwrap_or_else(|| panic!("{name}: {offered:?}"));
    env.step(i as i64).unwrap();
}

fn target(env: &mut Env, t: Target) {
    choose(
        env,
        |a| matches!(a, Action::ChooseTarget { target, .. } if *target == t),
    );
}

fn last_pass(env: Env, depth: usize) -> Env {
    until(env, "resolution pass", |e| {
        let g = e.fixture_game_mut();
        g.state.stack_objects.len() == depth
            && g.state.priority.consecutive_passes == 1
            && e.action_space_kind() == Some(ActionSpaceKind::Priority)
    })
}

pub(super) fn image_choice(e: &mut Env, r: &Recipe, checkpoint: &str) -> usize {
    let g = e.fixture_game_mut();
    let board = g.state.zones.battlefield_objects(PlayerId(0));
    let object = if checkpoint == "copy" && r.state == "image-control" {
        board[0]
    } else {
        *board.last().unwrap()
    };
    let source = g.state.permanent_of(object).unwrap();
    actions(e)
        .iter()
        .position(|a| {
            matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == source)
        })
        .expect("the selected copy source or last Image must be targetable")
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    let n = r.size;
    let mut points = vec![];
    match r.state.as_str() {
        "varolz-grave" | "varolz-control" | "plot-control" | "crucible-profiles" => {
            points.push(("priority".into(), e));
        }
        "grave-auras" => {
            e = until(e, "end step", |e| {
                e.fixture_game_mut().state.turn.current_step_kind() == StepKind::End
                    && e.current_agent_index() == Some(0)
            });
            assert!(
                actions(&mut e)
                    .iter()
                    .filter(|a| matches!(a, Action::CastSpell { .. }))
                    .count()
                    >= 2
            );
            points.push(("end".into(), e.fork().unwrap()));
            cast(&mut e, "Animate Dead", true);
            assert_eq!(actions(&mut e).len(), 2 * n);
            points.push(("targets".into(), e.fork().unwrap()));
            e.step(0).unwrap();
            points.push(("resolution".into(), before_resolution(e, false)));
        }
        "ajani-cats" | "ajani-keep" | "emperor-links" => {
            let index = match r.state.as_str() {
                "ajani-cats" => 1,
                "ajani-keep" => 2,
                _ => 0,
            };
            choose(
                &mut e,
                |a| matches!(a, Action::ActivateAbility { ability_index, .. } if *ability_index == index),
            );
            e = before_resolution(e, false);
            points.push(("resolution".into(), e.fork().unwrap()));
            e = follow(&e, &[("resolve", 0)]);
            if r.state == "emperor-links" {
                e = before_resolution(e, false);
                points.push(("resolution-trigger".into(), e.fork().unwrap()));
                e = follow(&e, &[("resolve", 0)]);
                assert_eq!(actions(&mut e).len(), n.div_ceil(2));
            }
            points.push(("selection".into(), e.fork().unwrap()));
            if r.state == "ajani-cats" {
                e = advance_to(e, ActionSpaceKind::ChooseTarget);
                assert_eq!(
                    e.fixture_game_mut()
                        .state
                        .zones
                        .battlefield_objects(PlayerId(0))
                        .len(),
                    n + 2 + n.ilog2() as usize
                );
                points.push(("cat-target".into(), e.fork().unwrap()));
            }
            if r.state == "ajani-keep" {
                for i in 1..4 {
                    if e.action_space_kind() == Some(ActionSpaceKind::Priority) {
                        break;
                    }
                    e.step(0).unwrap();
                    if e.action_space_kind() != Some(ActionSpaceKind::Priority) {
                        points.push((format!("keep-{i}"), e.fork().unwrap()));
                    }
                }
            }
        }
        "counterflux-stack" => {
            for _ in 0..n {
                cast(&mut e, "Opt", true);
            }
            e = advance_to(e, ActionSpaceKind::Priority);
            if e.current_agent_index() == Some(0) {
                e = follow(&e, &[("resolve", 0)]);
            }
            cast(&mut e, "Counterflux", false);
            points.push(("resolution".into(), last_pass(e, 2 * n + 1)));
        }
        "image-chain" | "image-control" => {
            cast(&mut e, FLESH, false);
            e = settle(e);
            for i in 0..n {
                cast(&mut e, IMAGE, true);
                e = advance_to(e, ActionSpaceKind::ChooseTarget);
                if i + 1 == n {
                    points.push(("copy".into(), e.fork().unwrap()));
                }
                let pick = image_choice(&mut e, r, "copy");
                e.step(pick as i64).unwrap();
                e = settle(e);
            }
            if e.current_agent_index() == Some(0) {
                e = follow(&e, &[("resolve", 0)]);
            }
            cast(&mut e, BOLT, true);
            points.push(("target".into(), e.fork().unwrap()));
            let pick = image_choice(&mut e, r, "target");
            e.step(pick as i64).unwrap();
            points.push(("triggers".into(), e));
        }
        "fury-division" => {
            cast(&mut e, "Fury", true);
            e = advance_to(e, ActionSpaceKind::ChooseTarget);
            assert_eq!(actions(&mut e).len(), n + 2); // Fury itself and decline.
            points.push(("divide".into(), e));
        }
        "precursor-storm" | "stormcaller-targets" => {
            let storm = r.state == "stormcaller-targets";
            if storm {
                cast(&mut e, STORM, true);
                choose(&mut e, |a| matches!(a, Action::PayCost { .. }));
                e = settle(e);
            }
            cast(&mut e, BOLT, true);
            let p = permanent(&mut e, if storm { STORM } else { "Precursor Golem" });
            target(&mut e, Target::Permanent(p));
            e = last_pass(e, if storm { 2 } else { 3 });
            points.push(("resolution".into(), e.fork().unwrap()));
            e = follow(&e, &[("resolve", 0)]);
            if storm {
                e = advance_to(e, ActionSpaceKind::ChooseTarget);
                points.push(("first-copy".into(), e.fork().unwrap()));
                target(&mut e, Target::Player(PlayerId(1)));
                e = advance_to(e, ActionSpaceKind::ChooseTarget);
            } else {
                assert_eq!(actions(&mut e).len(), n + 1);
            }
            points.push(("copies".into(), e));
        }
        _ => unreachable!(),
    }
    points
}

#[test]
fn image_chain_inherits_each_sacrifice_trigger() {
    for (name, count) in [("image-chain", 8), ("image-control", 1)] {
        let recipe = super::recipe(name, 8);
        let mut points = checkpoints(&super::build(&recipe), &recipe);
        let (label, mut e) = points.pop().unwrap();
        assert_eq!(label, "triggers");
        let observation = e.observation_for_player(0).unwrap();
        let images = observation
            .agent_permanents
            .iter()
            .filter_map(|p| p.copy.as_ref().map(|copy| (p.timestamp(), copy)));
        let mut seen = 0;
        for (timestamp, copy) in images {
            seen += 1;
            let repetitions = if name == "image-chain" { seen } else { 1 };
            assert_eq!(copy.exceptions.len(), 2 * repetitions);
            for pair in copy.exceptions.chunks_exact(2) {
                assert_eq!(pair[0].subtypes, ["Illusion"]);
                assert_eq!(pair[1].modification, "GrantTriggered");
                assert!(!pair[1].program.is_empty());
                assert!(pair[1]
                    .description
                    .as_ref()
                    .unwrap()
                    .contains("Sacrifice this"));
                for row in pair {
                    assert_eq!(row.timestamp, timestamp);
                    assert_eq!(row.source_name.as_deref(), Some(FLESH));
                    assert_eq!(row.source_registry_key, Some(copy.registry_key));
                }
            }
        }
        assert_eq!(seen, 8);
        let g = e.fixture_game_mut();
        let last = *g
            .state
            .zones
            .battlefield_objects(PlayerId(0))
            .last()
            .unwrap();
        assert_eq!(g.state[last].abilities.len(), count);
        assert_eq!(g.state[last].mana_cost.as_ref().unwrap().mana_value, 3);
    }
}
