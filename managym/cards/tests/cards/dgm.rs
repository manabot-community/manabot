//! Dragon's Maze card interactions.
use crate::support::{
    game::{five_color_setup, five_color_unfunded_setup, force_new_card_in_hand},
    inspect::{card_of, library_card, tapped, zone_of},
    play::{activate, cast_card, command, pay_rest, play_land, resolve_top, tap_for_mana},
};
use managym::state::card::TextSwap;
use managym::{
    agent::action::Action,
    flow::turn::StepKind,
    state::{
        mana::Mana,
        player::{ManaFloats, ManaPayment},
        zone::ZoneType,
    },
};

#[test]
fn mazes_end_enters_tapped_and_produces_colorless_after_untapping() {
    let mut s = five_color_unfunded_setup(&["Maze's End"]);
    s.game_mut().mana_floats[0] = ManaFloats::All;
    let maze = play_land(&mut s, "Maze's End");
    assert!(tapped(&s, maze));
    s.advance_to_active_step(0, StepKind::Upkeep);
    tap_for_mana(&mut s, maze);
    assert!(tapped(&s, maze));
    assert_eq!(
        s.game().state.players[0].mana_pool.mana(),
        &Mana::parse("C")
    );
}

// Release notes: fdn/gates #1 (CR 205.3i)
#[test]
fn mazes_end_counts_distinct_gate_names_after_the_search() {
    let gates = [
        "Azorius Guildgate",
        "Boros Guildgate",
        "Dimir Guildgate",
        "Golgari Guildgate",
        "Gruul Guildgate",
        "Izzet Guildgate",
        "Orzhov Guildgate",
        "Rakdos Guildgate",
        "Selesnya Guildgate",
        "Simic Guildgate",
    ];
    let mut cards = gates.to_vec();
    cards.extend(["Maze's End", "Herald of Eternal Dawn"]);
    for (distinct, find, protected, wins) in [
        (8, true, false, false),
        (9, false, false, false),
        (9, true, false, true),
        (10, false, false, true),
        (10, false, true, false),
    ] {
        let mut s = five_color_setup(&cards);
        for name in gates[..distinct].iter().chain([&gates[0]]) {
            s.force_permanent_on_battlefield(0, name);
        }
        let herald = protected.then(|| force_new_card_in_hand(&mut s, 1, "Herald of Eternal Dawn"));
        let maze = s.force_permanent_on_battlefield(0, "Maze's End");
        let source = card_of(&s, maze);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "3");
        activate(&mut s, maze, 1);
        pay_rest(&mut s);
        assert_eq!(zone_of(&s, source), Some(ZoneType::Hand));
        if let Some(herald) = herald {
            s.pass_priority();
            cast_card(&mut s, herald);
            pay_rest(&mut s);
            assert_eq!(s.game().state.stack_objects.len(), 2);
            resolve_top(&mut s);
            assert_eq!(zone_of(&s, herald), Some(ZoneType::Battlefield));
        }
        resolve_top(&mut s);
        if find {
            let selected = library_card(&s, 0, gates[9]);
            command(
                &mut s,
                |action| matches!(action, Action::SelectCard { object, .. } if *object == selected),
            );
            assert_eq!(zone_of(&s, selected), Some(ZoneType::Battlefield));
        } else {
            command(&mut s, |action| matches!(action, Action::Decline { .. }));
        }
        if find && !wins {
            assert!(crate::support::inspect::can_play_land(
                &s,
                crate::support::inspect::now(&s, source)
            ));
            let replayed = play_land(&mut s, "Maze's End");
            assert!(tapped(&s, replayed));
        }
        assert_eq!(s.game().is_game_over(), wins);
        assert_eq!(s.game().winner_index(), wins.then_some(0));
    }
}

#[test]
fn foundations_grant_unflinching_courage() {
    use managym::state::card::Keyword;
    crate::check_attachment_grant(
        "Unflinching Courage",
        None,
        (4, 4),
        &[Keyword::Trample, Keyword::Lifelink],
    );
}

#[test]
fn cr_601_3e_melek_and_garruks_horde_adventure_faces() {
    use crate::support::{
        game::pin_top,
        inspect::{has_action, library_top, top_spell},
        play::{choose, spend_colorless},
    };
    use managym::{
        agent::observation::Observation,
        state::{
            card::SpellProfile,
            game_object::{PlayerId, Target},
        },
    };

    for (source, allowed) in [
        ("Melek, Izzet Paragon", SpellProfile::Adventure),
        ("Garruk's Horde", SpellProfile::Front),
    ] {
        let mut s = five_color_setup(&[source, "Giant Killer", "Bear Cub", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, source);
        let tops = pin_top(&mut s, &["Giant Killer", "Bear Cub"]);
        let big = s.force_permanent_on_battlefield(1, "Hill Giant");
        crate::support::game::until_end_of_turn(
            &mut s,
            big,
            managym::state::effect::Modification::pump(1, 0),
        );
        s.game_mut().scenario_refresh_priority().unwrap();
        for viewer in [PlayerId(0), PlayerId(1)] {
            let obs = Observation::for_player(s.game(), viewer);
            let visible: Vec<_> = obs
                .agent_cards
                .iter()
                .chain(&obs.opponent_cards)
                .filter(|card| card.zone == ZoneType::Library)
                .map(|card| card.characteristics.name.as_str())
                .collect();
            assert_eq!(visible, ["Giant Killer"]);
        }
        let mut hypothesis = s.game().clone();
        hypothesis.determinize(PlayerId(1), 987).unwrap();
        assert_eq!(
            hypothesis.state.zones.top(ZoneType::Library, PlayerId(0)),
            Some(tops[0])
        );
        assert!(has_action(
            &s,
            |action| matches!(action, Action::CastSpell { object, profile, .. } if *object == tops[0] && *profile == allowed)
        ));
        assert!(!has_action(
            &s,
            |action| matches!(action, Action::CastSpell { object, profile, .. } if *object == tops[0] && *profile != allowed)
        ));
        choose(
            &mut s,
            |action| matches!(action, Action::CastSpell { object, profile, .. } if *object == tops[0] && *profile == allowed),
        );
        if allowed == SpellProfile::Adventure {
            assert!(s.choose_target(Target::Permanent(big)));
            spend_colorless(&mut s);
            assert_eq!(s.game().state.stack_objects.len(), 2, "Melek also triggers");
        }
        pay_rest(&mut s);
        let spell = top_spell(&s);
        assert_eq!(spell.cast_from, Some(ZoneType::Library));
        assert_eq!(spell.profile, allowed);
        assert_eq!(spell.object.slot(), tops[0].slot());
        assert_eq!(
            s.game().state[spell.object].name,
            if allowed == SpellProfile::Adventure {
                "Chop Down"
            } else {
                "Giant Killer"
            },
        );
        assert_eq!(library_top(&s, 0), tops[1]);
        let obs = Observation::for_player(s.game(), PlayerId(1));
        assert_eq!(
            obs.opponent_cards
                .iter()
                .filter(|card| card.zone == ZoneType::Library)
                .map(|card| card.characteristics.name.as_str())
                .collect::<Vec<_>>(),
            ["Bear Cub"],
        );
    }
}

#[test]
fn cr_401_6_melek_renews_a_reexposed_library_top() {
    use crate::support::{
        game::{move_card, pin_top},
        inspect::{has_action, library_top},
    };
    use managym::{agent::observation::Observation, state::game_object::PlayerId};

    let mut s = five_color_setup(&["Melek, Izzet Paragon", "Garruk's Horde", "Lightning Bolt"]);
    let melek = s.force_permanent_on_battlefield(0, "Melek, Izzet Paragon");
    let melek = card_of(&s, melek);
    let horde = s.force_permanent_on_battlefield(0, "Garruk's Horde");
    let horde = card_of(&s, horde);
    let [top] = pin_top(&mut s, &["Lightning Bolt"]).try_into().unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    let view = |s: &crate::support::game::Scenario| Observation::for_player(s.game(), PlayerId(1));
    let shown_id = |obs: Observation| {
        obs.opponent_cards
            .into_iter()
            .find(|card| card.zone == ZoneType::Library)
            .map(|card| card.id)
    };
    let public_id = shown_id(view(&s)).expect("continuously revealed top");
    let definition = s.game().state[top].definition_id.0;
    let physical = s.game().state.card_of(top).unwrap();

    move_card(&mut s, horde, ZoneType::Hand);
    assert_eq!(library_top(&s, 0), top);
    assert_eq!(shown_id(view(&s)), Some(public_id));

    let melek = move_card(&mut s, melek, ZoneType::Hand);
    let concealed = view(&s);
    assert_eq!(concealed.opponent.known_library.get(&0), Some(&definition));
    assert_eq!(shown_id(concealed), None);

    // Both the live game and an exact fork must renew the same appearance,
    // including when no decision was published during the concealed interval.
    let mut fork = s.clone();
    let reveal = |s: &mut crate::support::game::Scenario| {
        move_card(s, melek, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        let renewed = library_top(s, 0);
        let id = shown_id(view(s)).expect("revealed again");
        assert_ne!(id, public_id);
        assert_eq!(s.game().state.object_of(physical), renewed);
        assert_eq!(renewed.slot(), top.slot());
        assert_eq!(renewed.generation(), top.generation() + 1);
        assert!(s.game().state.object(top).is_err());
        assert!(has_action(
            s,
            |action| matches!(action, Action::CastSpell { object, .. } if *object == renewed)
        ));
        assert!(!has_action(
            s,
            |action| matches!(action, Action::CastSpell { object, .. } if *object == top)
        ));
        let mut hypothesis = s.game().clone();
        hypothesis.determinize(PlayerId(1), 987).unwrap();
        assert_eq!(
            hypothesis.state.zones.top(ZoneType::Library, PlayerId(0)),
            Some(renewed)
        );
        (renewed, id)
    };
    assert_eq!(reveal(&mut s), reveal(&mut fork));
}

fn reveals_since(
    s: &crate::support::game::Scenario,
    cursor: usize,
    owner: managym::state::game_object::PlayerId,
) -> Vec<managym::state::card::CardDefId> {
    use managym::flow::event::GameEvent;

    s.game()
        .state
        .events
        .iter()
        .skip(cursor)
        .filter_map(|event| match *event {
            GameEvent::CardRevealed {
                owner: seat,
                definition,
            } if seat == owner => Some(definition),
            _ => None,
        })
        .collect()
}

#[test]
fn cr_701_20d_bribery_retires_the_revealed_top_even_when_it_returns() {
    use crate::support::{
        game::move_card,
        inspect::{has_action, library, library_top},
        play::{cast, spend_colorless, target_opponent},
    };
    use managym::{
        agent::observation::Observation, decision::SemanticError, search_state::witness,
        state::game_object::PlayerId,
    };

    let owner = PlayerId(1);
    let names = ["Bear Cub", "Opt", "Island", "Mountain", "Lightning Bolt"];
    let mut search = five_color_setup(&[
        "Bribery",
        "Melek, Izzet Paragon",
        "Bear Cub",
        "Lightning Bolt",
        "Opt",
    ]);
    let remaining = names.map(|name| library_card(&search, owner.0, name));
    for object in library(&search, owner.0) {
        if !remaining.contains(&object) {
            move_card(&mut search, object, ZoneType::Graveyard);
        }
    }
    for object in remaining {
        search
            .game_mut()
            .state
            .zones
            .reposition(ZoneType::Library, owner, object, usize::MAX);
    }
    search.force_permanent_on_battlefield(owner.0, "Melek, Izzet Paragon");
    cast(&mut search, "Bribery");
    target_opponent(&mut search);
    spend_colorless(&mut search);
    resolve_top(&mut search);

    let old = remaining[4];
    let physical = search.game().state.card_of(old).unwrap();
    let old_viewer_id = search.game().state[old].id;
    let cursor = search.game().state.events.len();
    let before = witness(search.game());
    let mut sampled = search.game().clone();
    sampled.shuffle_unseen_libraries(7);
    sampled.determinize(PlayerId(0), 7).unwrap();
    assert_eq!(
        sampled
            .state
            .zones
            .zone_objects(ZoneType::Library, owner)
            .to_vec(),
        remaining
    );
    assert_eq!(sampled.state[old].id, old_viewer_id);
    assert_eq!(sampled.state.events.len(), cursor);
    assert_eq!(witness(search.game()), before);

    for (seed, same_card) in [(2, true), (3, false)] {
        let mut s = search.clone();
        s.game_mut().reseed(seed);
        let snapshot = s.snapshot();
        let (fork, spent) = command(&mut s, |action| matches!(action, Action::Decline { .. }));
        let renewed = s.game().state.object_of(physical);
        let top = library_top(&s, owner.0);
        assert_eq!(top == renewed, same_card);
        assert_eq!(renewed.slot(), old.slot());
        assert_eq!(renewed.generation(), old.generation() + 1);
        assert_ne!(s.game().state[renewed].id, old_viewer_id);
        assert!(s.game().state.object(old).is_err());
        let definition = s.game().state[top].definition_id;
        assert_eq!(reveals_since(&s, cursor, owner), [definition]);
        assert_eq!(reveals_since(&fork, cursor, owner), [definition]);
        for viewer in [PlayerId(0), owner] {
            let view = Observation::for_player(s.game(), viewer);
            let (player, cards) = if viewer == owner {
                (view.agent, view.agent_cards)
            } else {
                (view.opponent, view.opponent_cards)
            };
            assert_eq!(player.known_library.get(&0), Some(&definition.0));
            assert_eq!(
                cards
                    .iter()
                    .filter(|card| card.zone == ZoneType::Library)
                    .map(|card| card.id)
                    .collect::<Vec<_>>(),
                [s.game().state[top].id.0 as i32]
            );
        }
        assert!(matches!(
            s.game_mut().execute_semantic_command(&spent),
            Err(SemanticError::StaleRevision { .. })
        ));
        if same_card {
            s.pass_priority();
            assert!(!has_action(
                &s,
                |action| matches!(action, Action::CastSpell { object, .. } if *object == old)
            ));
            command(
                &mut s,
                |action| matches!(action, Action::CastSpell { object, .. } if *object == renewed),
            );
        }
        s.restore(&snapshot);
        assert_eq!(s.game().state.object_of(physical), old);
        assert_eq!(s.game().state[old].id, old_viewer_id);
        assert_eq!(
            s.game().state.fixture_library(owner.0).public.get(&0),
            Some(&search.game().state[old].definition_id)
        );
        s.game_mut().execute_semantic_command(&spent).unwrap();
        assert_eq!(witness(s.game()), witness(fork.game()));
        assert_eq!(reveals_since(&s, cursor, owner), [definition]);
    }
}

#[test]
fn cr_701_20d_melek_scry_and_surveil_retire_the_reordered_top() {
    use crate::support::{
        game::pin_top,
        inspect::library,
        play::{cast, choose, spend_colorless},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        experience::ObjectRenderId,
        flow::{decision::Decision, decision_group::DecisionChoice},
        search_state::witness,
        state::game_object::PlayerId,
    };

    let owner = PlayerId(0);
    for spell in ["Gather the White Lotus", "Esper Origins"] {
        let mut s = five_color_setup(&[spell, "Melek, Izzet Paragon", "Lightning Bolt", "Opt"]);
        s.force_permanent_on_battlefield(0, "Melek, Izzet Paragon");
        let [old, next] = pin_top(&mut s, &["Lightning Bolt", "Opt"])
            .try_into()
            .unwrap();
        let physical = s.game().state.card_of(old).unwrap();
        let old_id = s.game().state[old].id;
        cast(&mut s, spell);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        s.game_mut().skip_trivial = false;
        let surveil = spell == "Esper Origins";
        if surveil {
            assert!(matches!(
                s.game().state.suspended_decision.as_ref().unwrap().decision,
                Decision::Surveil { .. }
            ));
            choose(&mut s, |action| matches!(action, Action::Decline { .. }));
        } else {
            assert_eq!(s.action_space().kind, ActionSpaceKind::Scry);
        }
        let lib = library(&s, 0);
        let card = |object: managym::state::game_object::ObjectId| ObjectRenderId {
            entity: s.game().state[object].id.0,
            incarnation: object.generation(),
        };
        let choice = if surveil {
            DecisionChoice::OrderLibrary {
                order: vec![card(next), card(old)],
            }
        } else {
            DecisionChoice::Scry {
                top: vec![card(next)],
                bottom: vec![card(old)],
            }
        };
        let cursor = s.game().state.events.len();
        let before = witness(s.game());
        let plan = s.game().preview(None, &choice).unwrap();
        assert!(plan.complete && plan.refused.is_none());
        assert_eq!(plan.steps.len(), 2);
        assert_eq!(witness(s.game()), before);
        let mut grouped = s.clone();
        grouped.game_mut().submit(None, &choice).unwrap();
        s.step_action(plan.steps[0].action_index);
        assert_eq!(library(&s, 0), lib);
        assert!(reveals_since(&s, cursor, owner).is_empty());
        s.step_action(plan.steps[1].action_index);
        assert_eq!(witness(s.game()), witness(grouped.game()));

        let renewed = s.game().state.object_of(physical);
        let lib = library(&s, 0);
        assert_eq!(lib.last(), Some(&next));
        assert_eq!(lib[if surveil { lib.len() - 2 } else { 0 }], renewed);
        assert_ne!(s.game().state[renewed].id, old_id);
        assert!(s.game().state.object(old).is_err());
        assert_eq!(
            reveals_since(&s, cursor, owner),
            [s.game().state[next].definition_id]
        );
    }
}

#[test]
fn cr_401_5_controller_only_look_keeps_the_library_top_private() {
    use crate::support::game::pin_top;
    use managym::{agent::observation::Observation, state::game_object::PlayerId};

    let mut s = five_color_setup(&["Vizier of the Menagerie", "Bear Cub"]);
    s.force_permanent_on_battlefield(0, "Vizier of the Menagerie");
    let [top] = pin_top(&mut s, &["Bear Cub"]).try_into().unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    let own = Observation::for_player(s.game(), PlayerId(0));
    let other = Observation::for_player(s.game(), PlayerId(1));
    assert!(own.agent_cards.iter().any(|card| {
        card.zone == ZoneType::Library && card.id == s.game().state[top].id.0 as i32
    }));
    assert!(!other
        .opponent_cards
        .iter()
        .any(|card| card.zone == ZoneType::Library));
    assert!(other.opponent.known_library.is_empty());
}

fn sacrifice_colossus_for_mana(
    s: &mut crate::support::game::Scenario,
) -> managym::state::game_object::PermanentId {
    use managym::state::{
        ability::{Effect, EffectValue, PaymentCost},
        card::ActivatedAbilityDefinition,
        payment::How,
    };

    let colossus = s.force_permanent_on_battlefield(0, "Darksteel Colossus");
    let object = card_of(s, colossus);
    // The printed replacement shuffles the source into the library as the
    // sacrifice cost is paid, before the activating player names a color.
    s.game_mut().state[object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Sacrificed)],
        effects: vec![Effect::AddOneColorManaValue {
            expiry: Default::default(),
            spend_effect: None,
            amount: EffectValue::Fixed(1),
            chosen_color: false,
            restriction: None,
        }]
        .into(),
        ..Default::default()
    }];
    colossus
}

fn assert_library_top_visibility(s: &crate::support::game::Scenario, visible: bool) {
    use crate::support::inspect::library_top;
    use managym::{
        agent::observation::Observation, possible_worlds::PossibleWorldSpace,
        state::game_object::PlayerId,
    };

    let owner = PlayerId(0);
    let top = library_top(s, owner.0);
    let id = s.game().state[top].id.0 as i32;
    let definition = s.game().state[top].definition_id.0;
    for viewer in [PlayerId(0), PlayerId(1)] {
        let view = Observation::for_player(s.game(), viewer);
        let (cards, known) = if owner == viewer {
            (&view.agent_cards, &view.agent.known_library)
        } else {
            (&view.opponent_cards, &view.opponent.known_library)
        };
        assert_eq!(
            cards
                .iter()
                .filter(|card| card.zone == ZoneType::Library)
                .map(|card| card.id)
                .collect::<Vec<_>>(),
            visible.then_some(id).as_slice(),
        );
        assert_eq!(known.get(&0).copied(), visible.then_some(definition));
    }

    // The payer may sample at all these boundaries, including their own
    // in-flight spell. Both samplers use the same viewer evidence.
    let space = PossibleWorldSpace::for_viewer(s.game(), owner);
    let mut sampled_top = false;
    let mut materialized_top = false;
    for seed in [19, 41, 69] {
        let mut sampled = s.game().clone();
        sampled.determinize(owner, seed).unwrap();
        let exact = space
            .materialize(s.game(), &space.worlds()[0], seed)
            .unwrap();
        let keeps_top = |game: &managym::flow::game::Game| {
            game.state.zones.top(ZoneType::Library, owner) == Some(top)
        };
        if visible {
            assert!(keeps_top(&sampled));
            assert!(keeps_top(&exact));
        }
        sampled_top |= !keeps_top(&sampled);
        materialized_top |= !keeps_top(&exact);
    }
    if !visible {
        assert!(sampled_top);
        assert!(materialized_top);
    }
}

#[test]
fn cr_401_5_melek_reveals_a_new_top_when_mana_activation_costs_are_paid() {
    use crate::support::{
        game::pin_top,
        inspect::library_top,
        play::{choose, choose_mode},
    };
    use managym::search_state::witness;

    for nested in [false, true] {
        let mut s = five_color_unfunded_setup(&[
            "Melek, Izzet Paragon",
            "Darksteel Colossus",
            "Bear Cub",
            "Prophetic Prism",
        ]);
        s.force_permanent_on_battlefield(0, "Melek, Izzet Paragon");
        let colossus = sacrifice_colossus_for_mana(&mut s);
        let prism = nested.then(|| s.force_permanent_on_battlefield(0, "Prophetic Prism"));
        let [old_top] = pin_top(&mut s, &["Bear Cub"]).try_into().unwrap();
        s.allow_priority_floats();
        if let Some(prism) = prism {
            activate(&mut s, prism, 0);
        }
        choose(
            &mut s,
            |action| matches!(action, Action::ActivateAbility { permanent, ability_index: 0, .. } if *permanent == colossus),
        );
        let new_top = library_top(&s, 0);
        assert_ne!(new_top, old_top);
        assert_library_top_visibility(&s, !nested);
        let mut fork = s.clone();
        fork.restore(&s.snapshot());
        assert_eq!(witness(s.game()), witness(fork.game()));
        for s in [&mut s, &mut fork] {
            // Pick the Colossus's output. If the Prism was activated, this
            // pays its fee and the next prompt is the Prism's own output.
            choose_mode(s, 2);
            assert_library_top_visibility(s, true);
            if nested {
                choose_mode(s, 2);
                assert_library_top_visibility(s, true);
            }
        }
        assert_eq!(witness(s.game()), witness(fork.game()));
    }
}

#[test]
fn cr_401_5_mana_activation_during_cast_leaves_its_new_top_hidden() {
    use crate::support::{
        game::{move_to_hand, pin_top},
        inspect::{has_action, library_top},
        play::{choose, choose_mode, pay_rest},
    };
    use managym::state::game_object::{PlayerId, Target};

    let mut s = five_color_unfunded_setup(&[
        "Melek, Izzet Paragon",
        "Darksteel Colossus",
        "Bear Cub",
        "Sorin's Thirst",
    ]);
    s.force_permanent_on_battlefield(0, "Melek, Izzet Paragon");
    let colossus = sacrifice_colossus_for_mana(&mut s);
    assert!(s
        .game_mut()
        .create_token("token.treasure", PlayerId(0))
        .is_some());
    let target = s.force_permanent_on_battlefield(1, "Bear Cub");
    let spell = move_to_hand(&mut s, "Sorin's Thirst");
    let old_top = pin_top(&mut s, &["Bear Cub"])[0];

    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(target)));
    let cursor = s.game().state.events.len();
    let colossus_def = s.game().state[card_of(&s, colossus)].definition_id;
    choose(
        &mut s,
        |action| matches!(action, Action::ActivateAbility { permanent, .. } if *permanent == colossus),
    );
    let new_top = library_top(&s, 0);
    assert_ne!(new_top, old_top);
    assert!(s.game().state.object(old_top).is_err());
    assert_eq!(reveals_since(&s, cursor, PlayerId(0)), [colossus_def]);
    assert_library_top_visibility(&s, false);

    let snapshot = s.snapshot();
    let witness = managym::search_state::witness(s.game());
    let canonical: serde_json::Value = serde_json::from_slice(&witness.authority.bytes).unwrap();
    assert_eq!(canonical["match_state"]["library_top_announcement"], 1);
    let mut fork = s.clone();
    fork.restore(&snapshot);
    let cursor = s.game().state.events.len();
    for s in [&mut s, &mut fork] {
        choose_mode(s, 2);
        assert_library_top_visibility(s, false);
        assert!(has_action(s, |action| matches!(
            action,
            Action::ActivateAbility { .. }
        )));
        pay_rest(s);
        assert_eq!(library_top(s, 0).slot(), new_top.slot());
        assert_eq!(
            reveals_since(s, cursor, PlayerId(0)),
            [s.game().state[new_top].definition_id]
        );
        assert_library_top_visibility(s, true);
    }
    assert_eq!(
        managym::search_state::witness(s.game()),
        managym::search_state::witness(fork.game())
    );
}

#[test]
fn revealed_library_top_is_updated_after_each_individual_draw() {
    use crate::support::game::pin_top;
    use managym::{agent::observation::Observation, state::game_object::PlayerId};

    for source in [None, Some("Melek, Izzet Paragon"), Some("Garruk's Horde")] {
        let mut s = five_color_setup(&["Melek, Izzet Paragon", "Garruk's Horde"]);
        if let Some(name) = source {
            s.force_permanent_on_battlefield(0, name);
        }
        let [first, second, third] = pin_top(&mut s, &["Island", "Forest", "Plains"])
            .try_into()
            .unwrap();
        let definitions = [first, second, third].map(|id| s.game().state[id].definition_id);
        let next_id = s.game().state[third].id.0 as i32;
        s.game_mut().scenario_refresh_priority().unwrap();
        let cursor = s.game().state.events.len();
        s.game_mut().draw_cards(PlayerId(0), 2);

        let observation = Observation::for_player(s.game(), PlayerId(1));
        assert_eq!(
            reveals_since(&s, cursor, PlayerId(0)),
            if source.is_some() {
                &definitions[1..]
            } else {
                &[]
            },
        );
        for definition in &definitions[..2] {
            assert_eq!(
                observation.opponent.known_hand.get(&definition.0).copied(),
                source.map(|_| 1),
            );
        }
        assert_eq!(
            observation
                .opponent_cards
                .iter()
                .find(|card| card.zone == ZoneType::Library)
                .map(|card| card.id),
            source.map(|_| next_id),
        );
    }
}

#[test]
fn melek_copies_a_targetless_sorcery_at_normal_cast_timing() {
    use crate::support::{
        game::{move_to_hand, pin_top},
        inspect::{can_cast, top_spell},
        play::{cast, target_opponent},
    };
    use managym::state::game_object::{ObjectKind, PlayerId, Target};

    let mut s = five_color_setup(&[
        "Melek, Izzet Paragon",
        "Divination",
        "Lightning Bolt",
        "Cancel",
    ]);
    s.force_permanent_on_battlefield(0, "Melek, Izzet Paragon");
    let divination = pin_top(&mut s, &["Divination"])[0];
    s.game_mut().scenario_refresh_priority().unwrap();
    let mut combat = s.clone();
    combat.advance_to_step(StepKind::BeginningOfCombat);
    combat.set_player_mana_pool(0, "2U");
    combat.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&combat, divination));
    let mut response = s.clone();
    cast(&mut response, "Lightning Bolt");
    target_opponent(&mut response);
    assert!(!can_cast(&response, divination));

    let cancel = force_new_card_in_hand(&mut s, 1, "Cancel");
    s.set_player_mana_pool(0, "2U");
    cast_card(&mut s, divination);
    pay_rest(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    resolve_top(&mut s);
    let copy = top_spell(&s);
    assert_eq!(copy.controller, PlayerId(0));
    assert_eq!(s.game().state[copy.object].kind(), ObjectKind::Copy);
    assert!(copy.answers.chosen.is_empty());
    assert_eq!(s.game().state.turn.casts.this_turn[0].len(), 1);
    s.assert_zone_size(0, ZoneType::Hand, 0);
    let target = Target::StackSpell(copy.object);
    let mut unopposed = s.clone();
    resolve_top(&mut unopposed);
    unopposed.assert_zone_size(0, ZoneType::Hand, 2);

    s.pass_priority();
    cast_card(&mut s, cancel);
    assert!(s.choose_target(target));
    pay_rest(&mut s);
    resolve_top(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, 0);
    resolve_top(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, 2);
    s.set_player_mana_pool(0, "2U");
    let from_hand = move_to_hand(&mut s, "Divination");
    cast_card(&mut s, from_hand);
    pay_rest(&mut s);
    assert_eq!(top_spell(&s).cast_from, Some(ZoneType::Hand));
    assert_eq!(s.game().state.stack_objects.len(), 1);
}

#[test]
fn melek_waits_for_fling_payment_then_copies_the_original_sacrifice() {
    use crate::support::{
        game::{pin_top, until_end_of_turn},
        inspect::zone_of,
        play::{choose, select_card, target_opponent},
    };
    use managym::{agent::action::ActionSpaceKind, state::effect::Modification};

    let mut s = five_color_unfunded_setup(&["Melek, Izzet Paragon", "Fling", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Melek, Izzet Paragon");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let creature = card_of(&s, giant);
    until_end_of_turn(&mut s, giant, Modification::pump(3, 0));
    let [fling, _] = pin_top(&mut s, &["Fling", "Forest"]).try_into().unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_library_top_visibility(&s, true);
    s.set_player_mana_pool(0, "1R");
    cast_card(&mut s, fling);
    assert_library_top_visibility(&s, false);
    target_opponent(&mut s);
    assert_library_top_visibility(&s, false);
    select_card(&mut s, creature);
    pay_rest(&mut s);
    assert_eq!(zone_of(&s, creature), Some(ZoneType::Graveyard));
    assert_library_top_visibility(&s, true);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    resolve_top(&mut s);
    choose(&mut s, |action| matches!(action, Action::Decline { .. }));
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    resolve_top(&mut s);
    s.assert_life(1, 14);
    resolve_top(&mut s);
    s.assert_life(1, 8);
}

#[test]
fn melek_copies_the_paid_cleave_profile() {
    use crate::support::{
        game::pin_top,
        inspect::{can_cast, top_spell},
        play::{cast_profile, choose, choose_mode, settle},
    };
    use managym::state::{card::SpellProfile, game_object::Target};

    let mut s = five_color_unfunded_setup(&["Melek, Izzet Paragon", "Lantern Flare", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Melek, Izzet Paragon");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let flare = pin_top(&mut s, &["Lantern Flare"])[0];
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, flare));
    s.set_player_mana_pool(0, "4RW");
    cast_profile(&mut s, flare, SpellProfile::Swapped(TextSwap::Cleave));
    choose_mode(&mut s, 4);
    assert!(s.choose_target(Target::Permanent(giant)));
    pay_rest(&mut s);
    resolve_top(&mut s);
    choose(&mut s, |action| matches!(action, Action::Decline { .. }));
    assert_eq!(
        (top_spell(&s).profile, top_spell(&s).x),
        (SpellProfile::Swapped(TextSwap::Cleave), 4)
    );
    assert!(top_spell(&s).spent.is_empty());
    resolve_top(&mut s);
    assert!(s.game().permanent_object(giant).is_none());
    s.assert_life(0, 24);
    settle(&mut s);
}

/// CR 707.10: Melek's copy of a spell cast from the library top keeps the
/// value chosen for X. Mind Twist stands in for Red Sun's Zenith.
#[test]
fn melek_copies_an_x_spell_with_the_same_x() {
    use crate::support::{
        game::pin_top,
        play::{choose, choose_mode, settle, spend_colorless, target_opponent},
    };
    use managym::agent::action::ActionSpaceKind;

    let mut s = five_color_setup(&["Melek, Izzet Paragon", "Mind Twist", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Melek, Izzet Paragon");
    for name in ["Hill Giant", "Forest"] {
        for _ in 0..4 {
            force_new_card_in_hand(&mut s, 1, name);
        }
    }
    let top = pin_top(&mut s, &["Mind Twist"])[0];
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |action| matches!(action, Action::CastSpell { object, .. } if *object == top),
    );
    choose_mode(&mut s, 3);
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        target_opponent(&mut s);
    }
    spend_colorless(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 2, "Melek triggers");
    settle(&mut s);
    assert_eq!(s.zone_size(1, ZoneType::Hand), 2);
}

#[test]
fn unflinching_courage_does_not_duplicate_lifelink() {
    let mut s = crate::support::game::five_color_setup(&["Unflinching Courage", "Healer's Hawk"]);
    let attacker = s.force_permanent_on_battlefield(0, "Healer's Hawk");
    crate::support::play::cast(&mut s, "Unflinching Courage");
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(attacker)));
    crate::support::play::spend_colorless(&mut s);
    crate::support::play::settle(&mut s);
    crate::support::cards::assert_one_lifelink_gain(&mut s, attacker, 3);
}

const VAROLZ: &str = "Varolz, the Scar-Striped";

fn scavenge_offer(action: &Action, source: managym::state::game_object::ObjectId) -> bool {
    matches!(action, Action::ActivateCardAbility { object, .. } if *object == source)
}

#[test]
fn varolz_scavenge_pays_and_uses_graveyard_power() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{counters, offer_labels},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_unfunded_setup(&[
        "Varolz, the Scar-Striped",
        "Tarmogoyf",
        "Savannah Lions",
        "Lightning Bolt",
    ]);
    let varolz = s.force_permanent_on_battlefield(0, VAROLZ);
    let varolz_card = card_of(&s, varolz);
    let lion = s.force_permanent_on_battlefield(0, "Savannah Lions");
    let goyf = plant_in_graveyard(&mut s, 0, "Tarmogoyf");
    let second = plant_in_graveyard(&mut s, 0, "Savannah Lions");
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    // Tarmogoyf and the Lions supply one card type in the graveyard.
    assert_eq!(s.game().object_pt(goyf).0, 1);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.game_mut().mana_payment[1] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "2W");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| scavenge_offer(a, goyf)));
    s.set_player_mana_pool(0, "1GW");
    s.set_player_mana_pool(1, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    let labels = offer_labels(&s);
    for label in ["Scavenge Tarmogoyf ({1}{G}", "Scavenge Savannah Lions ({W}"] {
        assert!(
            labels.iter().any(|offer| offer.contains(label)),
            "{labels:?}"
        );
    }
    let snapshot = s.snapshot();
    let (mut fork, recorded) = command(&mut s, |action| scavenge_offer(action, goyf));
    fork.restore(&snapshot);
    fork.game_mut().execute_semantic_command(&recorded).unwrap();
    assert_eq!(
        managym::search_state::witness(s.game()),
        managym::search_state::witness(fork.game())
    );
    assert!(s.choose_target(Target::Permanent(lion)));
    assert_eq!(zone_of(&s, goyf), Some(ZoneType::Exile));
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|action| scavenge_offer(action, second)));

    s.pass_priority();
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(varolz)));
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, varolz_card), Some(ZoneType::Graveyard));
    resolve_top(&mut s);
    assert_eq!(
        counters(&s, lion),
        1,
        "the Bolt added a card type after the exile"
    );
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|action| scavenge_offer(action, second)));
}

#[test]
fn varolz_sets_x_to_zero_and_excludes_cards_without_mana_costs() {
    use crate::support::{game::plant_in_graveyard, inspect::counters};
    use managym::state::game_object::Target;

    let asmo = "Asmoranomardicadaistinaculdacar";
    let mut s = five_color_unfunded_setup(&[VAROLZ, "Wildwood Scourge", "Dryad Arbor", asmo]);
    let asmo = plant_in_graveyard(&mut s, 0, asmo);
    let varolz = s.force_permanent_on_battlefield(0, VAROLZ);
    let hydra = plant_in_graveyard(&mut s, 0, "Wildwood Scourge");
    s.game_mut().state[hydra].power = Some(-2);
    let arbor = plant_in_graveyard(&mut s, 0, "Dryad Arbor");
    let opponent = plant_in_graveyard(&mut s, 1, "Wildwood Scourge");
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "G");
    s.game_mut().scenario_refresh_priority().unwrap();
    for excluded in [arbor, asmo, opponent] {
        assert!(!s
            .action_space()
            .actions
            .iter()
            .any(|action| scavenge_offer(action, excluded)));
    }
    command(&mut s, |action| scavenge_offer(action, hydra));
    if zone_of(&s, hydra) == Some(ZoneType::Graveyard) {
        assert!(s.choose_target(Target::Permanent(varolz)));
    }
    assert_eq!(zone_of(&s, hydra), Some(ZoneType::Exile));
    resolve_top(&mut s);
    assert_eq!(counters(&s, varolz), 0);
}

#[test]
fn varolz_regenerates_by_sacrificing_another_creature() {
    use managym::state::game_object::Target;

    let mut s = five_color_unfunded_setup(&[VAROLZ, "Savannah Lions", "Lightning Bolt"]);
    let varolz = s.force_permanent_on_battlefield(0, VAROLZ);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == varolz)));
    let lion = s.force_permanent_on_battlefield(0, "Savannah Lions");
    let sacrificed = card_of(&s, lion);
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.game_mut().mana_payment[1] = ManaPayment::Auto;
    s.set_player_mana_pool(1, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, varolz, 0);
    crate::support::play::select_card(&mut s, sacrificed);
    assert_eq!(zone_of(&s, sacrificed), Some(ZoneType::Graveyard));
    resolve_top(&mut s);
    s.pass_priority();
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(varolz)));
    resolve_top(&mut s);
    assert_eq!(
        zone_of(&s, card_of(&s, varolz)),
        Some(ZoneType::Battlefield)
    );
    assert!(tapped(&s, varolz));
}

#[test]
fn varolz_scavenge_respects_activation_reductions_and_keeps_both_costs() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{counters, offer_labels},
    };
    use managym::state::{
        card::{ActivatedAbilityDefinition, StaticAbility},
        cost_modification::{CostModification, CostSubject},
        mana::ManaCost,
        predicate::CardPredicate,
    };

    let mut s = five_color_unfunded_setup(&[VAROLZ, "Tarmogoyf", "Training Grounds"]);
    let varolz = s.force_permanent_on_battlefield(0, VAROLZ);
    let modifier = s.force_permanent_on_battlefield(0, "Training Grounds");
    let modifier_object = card_of(&s, modifier);
    let goyf = plant_in_graveyard(&mut s, 0, "Tarmogoyf");
    s.game_mut().state[goyf].activated_abilities = vec![ActivatedAbilityDefinition::scavenge(
        ManaCost::parse("{2}{G}"),
    )];

    let mut spell_discount =
        CostModification::reduce(CostSubject::spells(CardPredicate::creature()), 1);
    s.game_mut().state[modifier_object]
        .statics
        .push(spell_discount.clone().into());
    s.set_player_mana_pool(0, "G");
    s.game_mut().scenario_refresh_priority().unwrap();
    // Neither the creature spell discount nor Training Grounds reaches the graveyard.
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|action| scavenge_offer(action, goyf)));

    spell_discount = CostModification::reduce(CostSubject::activated(CardPredicate::default()), 1);
    spell_discount.activation_zone = Some(ZoneType::Graveyard);
    s.game_mut().state[modifier_object]
        .statics
        .push(StaticAbility::from(spell_discount));
    s.game_mut().scenario_refresh_priority().unwrap();
    let offered = |s: &crate::support::game::Scenario| {
        s.action_space()
            .actions
            .iter()
            .filter_map(|action| match action {
                Action::ActivateCardAbility {
                    object,
                    ability_index,
                    ..
                } if *object == goyf => Some(*ability_index),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(offered(&s), [1]);
    s.set_player_mana_pool(0, "1G");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(offered(&s), [0, 1]);
    let labels = offer_labels(&s);
    assert!(labels
        .iter()
        .any(|label| label.contains("Scavenge Tarmogoyf ({1}{G}")));
    assert!(labels
        .iter()
        .any(|label| label.contains("Scavenge Tarmogoyf ({G}")));
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    command(
        &mut s,
        |action| matches!(action, Action::ActivateCardAbility { object, ability_index: 0, .. } if *object == goyf),
    );
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(varolz)));
    assert_eq!(zone_of(&s, goyf), Some(ZoneType::Exile));
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    resolve_top(&mut s);
    assert_eq!(
        counters(&s, varolz),
        1,
        "the printed ability kept graveyard power"
    );
    assert!(offered(&s).is_empty());
}

#[test]
fn varolz_scavenge_printed_alone_requires_a_legal_target_through_resolution() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{counters, has_action},
    };
    use managym::state::{card::ActivatedAbilityDefinition, game_object::Target, mana::ManaCost};

    let mut s = five_color_unfunded_setup(&[
        "Gray Ogre",
        "Slippery Bogle",
        "Savannah Lions",
        "Lightning Bolt",
    ]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.game_mut().state[ogre].activated_abilities =
        vec![ActivatedAbilityDefinition::scavenge(ManaCost::parse("{R}"))];
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.set_player_mana_pool(0, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!has_action(&s, |a| scavenge_offer(a, ogre)));
    let bogle = s.force_permanent_on_battlefield(1, "Slippery Bogle");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!has_action(&s, |a| scavenge_offer(a, ogre)));

    let lion = s.force_permanent_on_battlefield(0, "Savannah Lions");
    let lion_card = card_of(&s, lion);
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.set_player_mana_pool(1, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    command(&mut s, |a| scavenge_offer(a, ogre));
    assert!(s.choose_target(Target::Permanent(lion)));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    let mut unopposed = s.clone();
    resolve_top(&mut unopposed);
    assert_eq!(counters(&unopposed, lion), 2);

    s.pass_priority();
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(lion)));
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, lion_card), Some(ZoneType::Graveyard));
    resolve_top(&mut s);
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    assert_eq!(counters(&s, bogle), 0);
}

#[test]
fn voice_of_resurgence_leaves_a_token_sized_by_your_creatures_when_it_dies() {
    use crate::support::play::{cast, settle};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Voice of Resurgence", "Gray Ogre", "Lightning Bolt"]);
    let voice = s.force_permanent_on_battlefield(0, "Voice of Resurgence");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(voice)));
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Voice of Resurgence")
            .len(),
        0
    );
    let token = s.battlefield_permanents_named(0, "Elemental Token")[0];
    let stats = s.game().characteristics(token);
    assert_eq!(
        (stats.power, stats.toughness),
        (2, 2),
        "Ogre plus the token itself"
    );
}

mod wear_tear {
    use super::*;
    use crate::support::{
        game::{
            move_card, move_from_library, move_to_hand, pin_top, plant_in_graveyard,
            until_end_of_turn, Scenario,
        },
        inspect::{now, offered_targets, top_spell},
        play::{cast, cast_profile, cast_profiles, select_card, settle},
    };
    use managym::{
        agent::observation::Observation,
        flow::{cast_permission::PlayGrant, event::GameEvent},
        state::{
            card::{
                CardType,
                SpellProfile::{SplitFused, SplitLeft, SplitRight},
                StaticAbility,
            },
            effect::Modification,
            game_object::{ObjectId, PermanentId, PlayerId, Target},
            mana::Color,
            permission::{PlayDuration, PlayFace, PlayTerms},
        },
    };

    const CARD: &str = "Wear // Tear";
    const RING: &str = "Sol Ring";
    const MOON: &str = "Blood Moon";

    fn position(extra: &[&str]) -> (Scenario, ObjectId, PermanentId, PermanentId) {
        let mut cards = vec![CARD, RING, MOON];
        cards.extend_from_slice(extra);
        let mut s = five_color_setup(&cards);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        let ring = s.force_permanent_on_battlefield(1, RING);
        let moon = s.force_permanent_on_battlefield(1, MOON);
        let card = move_to_hand(&mut s, CARD);
        (s, card, ring, moon)
    }

    #[test]
    fn each_offer_pays_and_shows_only_the_chosen_text() {
        for (profile, name, cost, mv, code) in [
            (SplitLeft, "Wear", "1R", 2, 7),
            (SplitRight, "Tear", "W", 1, 6),
            (SplitFused, CARD, "1RW", 3, 9),
        ] {
            let (mut s, card, ring, moon) = position(&[]);
            for color in [Color::Red, Color::White] {
                assert!(s.game().state[card].colors().contains(&color));
            }
            assert_eq!(
                cast_profiles(&mut s, card),
                [SplitLeft, SplitRight, SplitFused]
            );
            let obs = Observation::for_player(s.game(), PlayerId(0));
            let offer = obs
                .action_space
                .actions
                .iter()
                .find(|a| a.spell_profile == code)
                .unwrap();
            let suffix = if profile == SplitFused {
                " (fused)"
            } else {
                ""
            };
            assert_eq!(
                offer.description.as_ref().unwrap(),
                &format!("Cast {name}{suffix}")
            );
            s.set_player_mana_pool(0, cost);
            cast_profile(&mut s, card, profile);
            for (enabled, target) in [(profile != SplitRight, ring), (profile != SplitLeft, moon)] {
                if enabled {
                    assert_eq!(offered_targets(&s), [Target::Permanent(target)]);
                    assert!(s.choose_target(Target::Permanent(target)));
                }
            }
            assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
            let spell = top_spell(&s);
            assert_eq!(spell.profile, profile);
            let face = &s.game().state[spell.object];
            assert_eq!(face.name.as_str(), name);
            for (half, color, present) in [
                ("Wear", Color::Red, profile != SplitRight),
                ("Tear", Color::White, profile != SplitLeft),
            ] {
                assert_eq!(face.matches_name(|n| n.as_str() == half), present);
                assert_eq!(face.colors().contains(&color), present);
            }
            for seat in [PlayerId(0), PlayerId(1)] {
                let obs = Observation::for_player(s.game(), seat);
                assert_eq!(obs.stack_objects[0].effective_mana_value(), Some(mv));
            }
            resolve_top(&mut s);
            assert_eq!(
                s.game().permanent_object(ring).is_none(),
                profile != SplitRight
            );
            assert_eq!(
                s.game().permanent_object(moon).is_none(),
                profile != SplitLeft
            );
        }
    }

    #[test]
    fn lorehold_miracle_pays_two_once_for_both_halves() {
        use crate::support::play::{cast_owned, choose};
        use managym::agent::action::ActionType;

        let mut s =
            five_color_unfunded_setup(&[CARD, RING, MOON, "Lorehold, the Historian", "Divination"]);
        s.force_permanent_on_battlefield(0, "Lorehold, the Historian");
        let ring = s.force_permanent_on_battlefield(1, RING);
        let moon = s.force_permanent_on_battlefield(1, MOON);
        s.set_player_mana_pool(0, "UCCCC");
        pin_top(&mut s, &[CARD]);
        cast_owned(&mut s, "Divination");
        resolve_top(&mut s);
        assert!(s.take_action_by_type(ActionType::PayCost));
        resolve_top(&mut s);
        choose(&mut s, |a| {
            matches!(
                a,
                Action::CastSpell {
                    profile: SplitFused,
                    ..
                }
            )
        });
        for target in [ring, moon] {
            assert!(s.choose_target(Target::Permanent(target)));
        }
        assert_eq!(top_spell(&s).spent.total(), 2);
        settle(&mut s);
        for target in [ring, moon] {
            assert!(s.game().permanent_object(target).is_none());
        }
    }

    #[test]
    fn fused_command_replays_from_a_cold_snapshot() {
        let (mut s, _, ring, moon) = position(&[]);
        s.set_player_mana_pool(0, "1RW");
        s.game_mut().scenario_refresh_priority().unwrap();
        let snapshot = s.snapshot();
        // The two targets are separate decisions after announcing the spell.
        let (_, announce) = command(&mut s, |action| {
            matches!(
                action,
                Action::CastSpell {
                    profile: SplitFused,
                    ..
                }
            )
        });
        let targets = [ring, moon].map(Target::Permanent);
        let [wear, tear] = targets.map(|target| {
            command(&mut s, |action| {
                matches!(action, Action::ChooseTarget { target: chosen, .. } if *chosen == target)
            }).1
        });
        let mut cold = snapshot.restore(Default::default()).unwrap();
        for choice in [announce, wear, tear] {
            let recorded = serde_json::to_string(&choice).unwrap();
            cold.execute_semantic_command(&serde_json::from_str(&recorded).unwrap())
                .unwrap();
        }
        assert_eq!(cold.state_digest().unwrap(), s.snapshot().state_digest());
        assert_eq!(top_spell(&s).profile, SplitFused);
        assert_eq!(top_spell(&s).answers.chosen, targets);
    }

    #[test]
    fn commit_is_still_an_instant_without_a_combined_program() {
        let name = "Commit // Memory";
        let (mut s, card, _, moon) = position(&[name]);
        let commit = move_to_hand(&mut s, name);
        assert!(s.game().state[commit].spell_effects.is_empty());
        assert!(s.game().state[commit].front_or_inset(SplitFused).is_none());
        s.set_player_mana_pool(0, "3UW");
        cast_profile(&mut s, card, SplitRight);
        assert!(s.choose_target(Target::Permanent(moon)));
        assert_eq!(cast_profiles(&mut s, commit), [SplitLeft]);
    }

    #[test]
    fn thalia_taxes_once_and_wear_resolves_before_tear() {
        let thalia = "Thalia, Guardian of Thraben";
        let (mut s, card, ring, _) = position(&[thalia, "Rest in Peace"]);
        let artifact = card_of(&s, ring);
        s.force_permanent_on_battlefield(1, thalia);
        let rest = s.force_permanent_on_battlefield(1, "Rest in Peace");
        s.set_player_mana_pool(0, "1RW");
        assert!(!cast_profiles(&mut s, card).contains(&SplitFused));
        s.set_player_mana_pool(0, "2RW");
        cast_profile(&mut s, card, SplitFused);
        assert!(s.choose_target(Target::Permanent(ring)));
        assert!(s.choose_target(Target::Permanent(rest)));
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, artifact), Some(ZoneType::Exile));
        assert!(s.game().permanent_object(rest).is_none());
    }

    #[test]
    fn one_artifact_enchantment_can_be_both_targets() {
        let (mut s, card, ring, moon) = position(&[]);
        let enchantment = card_of(&s, moon);
        move_card(&mut s, enchantment, ZoneType::Hand);
        assert_eq!(cast_profiles(&mut s, card), [SplitLeft]);
        until_end_of_turn(
            &mut s,
            ring,
            Modification::AddTypes(vec![CardType::Enchantment]),
        );
        cast_profile(&mut s, card, SplitFused);
        let target = Target::Permanent(ring);
        assert!(s.choose_target(target));
        assert!(s.choose_target(target));
        assert_eq!(top_spell(&s).answers.chosen, [target, target]);
        resolve_top(&mut s);
        assert!(s.game().permanent_object(ring).is_none());
    }

    #[test]
    fn only_fizzles_when_both_targets_leave() {
        let (mut s, card, ring, moon) = position(&["Counterspell"]);
        let targets = [ring, moon].map(|id| card_of(&s, id));
        s.set_player_mana_pool(0, "1RW");
        cast_profile(&mut s, card, SplitFused);
        for id in [ring, moon] {
            assert!(s.choose_target(Target::Permanent(id)));
        }
        let mut countered = s.clone();
        crate::counter_pending_spell(&mut countered, card, 1);
        for object in targets {
            assert_eq!(zone_of(&countered, object), Some(ZoneType::Battlefield));
        }
        for gone in [[true, false], [false, true], [true, true]] {
            let mut branch = s.clone();
            let spell = now(&branch, card);
            for (object, left) in targets.into_iter().zip(gone) {
                if left {
                    move_card(&mut branch, object, ZoneType::Hand);
                }
            }
            branch.drain_events();
            settle(&mut branch);
            let resolved = branch.drain_events().iter().any(|event| matches!(event, GameEvent::SpellResolved { object_id } if *object_id == spell));
            assert_eq!(resolved, gone != [true, true]);
            for (object, left) in targets.into_iter().zip(gone) {
                assert_eq!(
                    zone_of(&branch, object),
                    Some(if left {
                        ZoneType::Hand
                    } else {
                        ZoneType::Graveyard
                    })
                );
            }
        }
    }

    #[test]
    fn fork_retargets_both_halves_of_one_spell() {
        let (mut s, card, ring, moon) = position(&["Fork", "Juggernaut", "Omniscience"]);
        let new =
            ["Juggernaut", "Omniscience"].map(|name| s.force_permanent_on_battlefield(1, name));
        s.set_player_mana_pool(0, "1RW");
        cast_profile(&mut s, card, SplitFused);
        for id in [ring, moon] {
            assert!(s.choose_target(Target::Permanent(id)));
        }
        let original = top_spell(&s).object;
        s.set_player_mana_pool(0, "RR");
        cast(&mut s, "Fork");
        assert!(s.choose_target(Target::StackSpell(original)));
        resolve_top(&mut s);
        for id in new {
            assert!(s.choose_target(Target::Permanent(id)));
        }
        assert_eq!(top_spell(&s).profile, SplitFused);
        assert_eq!(top_spell(&s).answers.chosen, new.map(Target::Permanent));
        resolve_top(&mut s);
        assert!(new
            .iter()
            .all(|id| s.game().permanent_object(*id).is_none()));
        assert_eq!(top_spell(&s).object, original);
        for id in [ring, moon] {
            assert!(s.game().permanent_object(id).is_some());
        }
        resolve_top(&mut s);
        for id in [ring, moon] {
            assert!(s.game().permanent_object(id).is_none());
        }
    }

    #[test]
    fn only_own_hand_permissions_can_fuse() {
        for zone in [ZoneType::Graveyard, ZoneType::Exile] {
            let mut s = five_color_setup(&[CARD, RING, MOON]);
            s.force_permanent_on_battlefield(1, RING);
            s.force_permanent_on_battlefield(1, MOON);
            let card = move_from_library(&mut s, 0, CARD, zone);
            s.game_mut().state.cast_permissions.grant(PlayGrant::new(
                card,
                PlayerId(0),
                PlayDuration::WhileInZone,
                PlayTerms {
                    face: PlayFace::FrontOnly,
                    ..Default::default()
                },
            ));
            assert_eq!(
                cast_profiles(&mut s, card),
                [SplitLeft, SplitRight],
                "{zone:?}"
            );
        }
        let (mut s, card, _, _) = position(&["Melek, Izzet Paragon", "Omniscience"]);
        s.force_permanent_on_battlefield(0, "Melek, Izzet Paragon");
        let top = pin_top(&mut s, &[CARD])[0];
        assert_eq!(cast_profiles(&mut s, top), [SplitLeft, SplitRight]);
        s.force_permanent_on_battlefield(0, "Omniscience");
        s.set_player_mana_pool(0, "0");
        assert!(cast_profiles(&mut s, card).contains(&SplitFused));
    }

    #[test]
    fn sen_triplets_can_only_cast_one_half_from_the_opponents_hand() {
        let (mut s, own, _, _) = position(&["Sen Triplets"]);
        s.force_permanent_on_battlefield(0, "Sen Triplets");
        let theirs = move_from_library(&mut s, 1, CARD, ZoneType::Hand);
        s.advance_to_active_step(0, StepKind::Upkeep);
        s.choose_target(Target::Player(PlayerId(1)));
        settle(&mut s);
        s.set_player_mana_pool(0, "1RW");
        assert_eq!(
            cast_profiles(&mut s, own),
            [SplitLeft, SplitRight, SplitFused]
        );
        assert_eq!(cast_profiles(&mut s, theirs), [SplitLeft, SplitRight]);
    }

    #[test]
    fn splice_appends_a_third_independent_target() {
        let legend = "Azusa, Lost but Seeking";
        let thalia = "Thalia, Guardian of Thraben";
        let (mut s, card, ring, moon) = position(&["Goryo's Vengeance", legend, thalia]);
        s.force_permanent_on_battlefield(1, thalia);
        let dead = plant_in_graveyard(&mut s, 0, legend);
        let splice = move_to_hand(&mut s, "Goryo's Vengeance");
        // The catalog has only splice onto Arcane. Allow this splice onto any spell.
        for ability in &mut s.game_mut().state[splice].statics {
            if let StaticAbility::Splice { onto, .. } = ability {
                *onto = Default::default();
            }
        }
        s.set_player_mana_pool(0, "4RWB");
        cast_profile(&mut s, card, SplitFused);
        select_card(&mut s, splice);
        for target in [
            Target::Permanent(ring),
            Target::Permanent(moon),
            Target::GraveyardCard(dead),
        ] {
            assert!(s.choose_target(target));
        }
        assert_eq!(
            top_spell(&s).spent.total(),
            7,
            "one Thalia tax including splice"
        );
        assert_eq!(top_spell(&s).bound.segments().len(), 2);
        resolve_top(&mut s);
        for id in [ring, moon] {
            assert!(s.game().permanent_object(id).is_none());
        }
        assert_eq!(zone_of(&s, dead), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, splice), Some(ZoneType::Hand));
    }
}
