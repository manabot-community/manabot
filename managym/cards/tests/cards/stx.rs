//! Tests for cards filed in `src/stx.rs`, in card order.

use crate::support::game::move_card;
use crate::support::inspect::{now, permanent_of, zone_of};
use crate::support::{
    game::{clear_hand, deck, five_color_setup, force_lands, Scenario},
    inspect::{hand, library, library_card, permanent, stack_spell_card},
    play::{cast, cast_and_resolve, cast_only, pass_until, settle, spend_colorless},
};
use managym::state::{card::Keyword, permanent::CounterKind};
use managym::{
    agent::{
        action::{Action, ActionSpaceKind, ActionType},
        decision_surface::PublicCommitment,
        observation::Observation,
    },
    decision::Command,
    flow::turn::StepKind,
    possible_worlds::{viewer_observation, MaterializeMode, PossibleWorldSpace},
    state::{
        game_object::{PermanentId, PlayerId, Target},
        stack_object::StackObject,
        zone::ZoneType,
    },
};
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn divide_by_zero_bounces_spell_from_stack() {
    let mut s = Scenario::new(
        deck(&[("Island", 24), ("Divide by Zero", 16)]),
        deck(&[("Mountain", 24), ("Gray Ogre", 16)]),
        61,
    );
    force_lands(&mut s, 0, "Island", 3);
    force_lands(&mut s, 1, "Mountain", 3);
    clear_hand(&mut s, 0);
    clear_hand(&mut s, 1);
    s.force_card_in_hand(0, "Divide by Zero");
    s.force_card_in_hand(1, "Gray Ogre");
    s.advance_to_active_step(1, StepKind::Main);
    cast_only(&mut s); // P1 casts Gray Ogre
    s.pass_priority();
    cast_only(&mut s); // P0 responds with Divide by Zero
    let ogre = stack_spell_card(&s, "Gray Ogre");
    assert!(s.choose_target(Target::StackSpell(now(&s, ogre))));
    s.pass_priority();
    s.pass_priority();

    // The Ogre spell was bounced to its owner's hand, not countered.
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), 0);
    // Learn rider.
    assert_eq!(s.action_space().kind, ActionSpaceKind::Learn);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    assert_eq!(s.game().state.stack_objects.len(), 0);
}

#[test]
fn divide_by_zero_returns_a_spell_copy_that_then_ceases_to_exist() {
    use crate::support::{game::response_priority_setup, inspect::top_spell, play::resolve_top};
    use managym::{flow::event::GameEvent, state::game_object::ObjectKind};

    let mut s = response_priority_setup(&["Lightning Bolt", "Fork", "Divide by Zero"]);
    s.game_mut().skip_trivial = false;
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let original = top_spell(&s).object;
    cast(&mut s, "Fork");
    assert!(s.choose_target(Target::StackSpell(original)));
    resolve_top(&mut s);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    let copy = top_spell(&s).object;
    assert_eq!(s.game().state[copy].kind(), ObjectKind::Copy);

    cast(&mut s, "Divide by Zero");
    assert!(s.choose_target(Target::StackSpell(copy)));
    resolve_top(&mut s);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    assert!(s.game().state.events.iter().any(|event| matches!(
        event,
        GameEvent::CardMoved { departed: Some(departed), to: ZoneType::Hand, .. }
            if *departed == copy
    )));
    assert_eq!(zone_of(&s, copy), None);
    assert_eq!(top_spell(&s).object, original);
}

#[test]
fn divide_by_zero_bounces_permanent_but_not_lands() {
    let mut s = Scenario::new(
        deck(&[("Island", 24), ("Divide by Zero", 16)]),
        deck(&[("Mountain", 24), ("Gray Ogre", 16)]),
        62,
    );
    force_lands(&mut s, 0, "Island", 3);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_hand(&mut s, 0);
    clear_hand(&mut s, 1);
    s.force_card_in_hand(0, "Divide by Zero");
    s.advance_to_active_step(0, StepKind::Main);
    cast_only(&mut s);

    // Lands (mana value 0) are not legal targets; the Ogre is.
    let space = s.action_space().clone();
    assert_eq!(space.kind, ActionSpaceKind::ChooseTarget);
    assert_eq!(space.actions.len(), 1, "only the Gray Ogre is targetable");
    assert!(s.choose_target(Target::Permanent(ogre)));
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 0);
    assert_eq!(s.zone_size(1, ZoneType::Hand), 1);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
}

#[test]
fn targeted_combat_tricks_apply_through_play() {
    for name in ["Enthusiastic Study", "Octopus Form", "Fists of Flame"] {
        let mut s = five_color_setup(&[name, "Gnarled Professor"]);
        let target = s.force_permanent_on_battlefield(0, "Gnarled Professor");
        cast(&mut s, name);
        assert!(s.choose_target(Target::Permanent(target)));
        settle(&mut s);
        let data = Observation::for_player(s.game(), PlayerId(0));
        let p = data
            .agent_permanents
            .iter()
            .find(|p| p.id == s.game().state.permanents[target].as_ref().unwrap().id.0 as i32)
            .unwrap();
        if name == "Octopus Form" {
            assert!(p.keywords.has(Keyword::Hexproof));
            assert_eq!(s.game().characteristics(target).power, 6);
        } else {
            assert!(p.keywords.has(Keyword::Trample));
            assert!(s.game().characteristics(target).power > 5);
        }
        if name == "Enthusiastic Study" {
            assert_eq!(s.game().characteristics(target).power, 8);
        }
    }
}

#[test]
fn eyetwitch_and_poxbearer_deaths_keep_their_different_rewards() {
    for name in ["Eyetwitch", "Pretending Poxbearers", "Knowledge Seeker"] {
        let mut s = five_color_setup(&[name, "Lightning Strike"]);
        let target = s.force_permanent_on_battlefield(0, name);
        cast(&mut s, "Lightning Strike");
        assert!(s.choose_target(Target::Permanent(target)));
        settle(&mut s);
        assert!(s.game().state.permanents[target].is_none());
        match name {
            "Pretending Poxbearers" => {
                assert_eq!(s.battlefield_permanents_named(0, "Ally Token").len(), 1)
            }
            "Knowledge Seeker" => {
                assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1)
            }
            _ => assert_eq!(s.battlefield_permanents_named(0, "Ally Token").len(), 0),
        }
    }
}

#[test]
fn library_search_is_private_enters_tapped_and_continues_to_learn() {
    for (name, forest) in [("Field Trip", true), ("Shared Roots", false)] {
        let mut s = five_color_setup(&[name]);
        cast(&mut s, name);
        spend_colorless(&mut s);
        s.pass_priority();
        s.pass_priority();
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        let owner = Observation::for_player(s.game(), PlayerId(0));
        let other = Observation::for_player(s.game(), PlayerId(1));
        assert!(owner
            .agent_cards
            .iter()
            .any(|c| c.zone == ZoneType::Library));
        assert!(other
            .opponent_cards
            .iter()
            .all(|c| c.zone != ZoneType::Library));
        let selected = s
            .action_space()
            .actions
            .iter()
            .find_map(|a| {
                if let Action::SelectCard { object, .. } = a {
                    Some(*object)
                } else {
                    None
                }
            })
            .unwrap();
        if forest {
            assert_eq!(s.game().state[selected].name, "Forest");
        }
        let index = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a,Action::SelectCard {object,..} if *object==selected))
            .unwrap();
        s.step_action(index);
        let id = permanent_of(&s, selected).unwrap();
        assert!(s.game().state.permanents[id].as_ref().unwrap().tapped);
        assert_eq!(
            s.action_space().kind,
            if forest {
                ActionSpaceKind::Learn
            } else {
                ActionSpaceKind::Priority
            }
        );
        settle(&mut s);
    }
}

#[test]
fn search_selection_or_decline_and_shuffle_restore_exactly_from_fork() {
    use managym::search_state::witness;
    let mut s = five_color_setup(&["Field Trip"]);
    cast(&mut s, "Field Trip");
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    for select in [false, true] {
        let root = witness(s.game());
        let mut branch = s.game().clone();
        let mark = branch.clone();
        let index = branch
            .action_space()
            .unwrap()
            .actions
            .iter()
            .position(|a| {
                if select {
                    matches!(a, Action::SelectCard { .. })
                } else {
                    matches!(a, Action::Decline { .. })
                }
            })
            .unwrap();
        branch.step(index).unwrap();
        assert_ne!(witness(&branch), root);
        branch = mark;
        assert_eq!(witness(&branch), root);
        assert_eq!(witness(s.game()), root);
    }
}

#[test]
fn resampled_private_search_choices_still_name_library_cards() {
    let mut s = five_color_setup(&["Field Trip"]);
    cast(&mut s, "Field Trip");
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    for viewer in [PlayerId(0), PlayerId(1)] {
        for seed in 0..5 {
            let mut branch = s.game().clone();
            branch.determinize(viewer, seed).unwrap();
            let expected: BTreeSet<_> = branch
                .state
                .zones
                .zone_objects(ZoneType::Library, PlayerId(0))
                .iter()
                .filter(|object| branch.state[**object].name == "Forest")
                .map(|object| branch.state[*object].id.0 as i32)
                .collect();
            let offered: BTreeSet<_> = branch
                .action_space()
                .unwrap()
                .actions
                .iter()
                .filter_map(|action| match action {
                    Action::SelectCard { object, .. } => Some(branch.state[*object].id.0 as i32),
                    _ => None,
                })
                .collect();
            assert_eq!(offered, expected);
            let owner = Observation::for_player(&branch, PlayerId(0));
            let visible = owner
                .agent_cards
                .iter()
                .filter(|object| object.zone == ZoneType::Library)
                .map(|object| object.id)
                .collect::<BTreeSet<_>>();
            let inspected = branch
                .state
                .zones
                .zone_objects(ZoneType::Library, PlayerId(0))
                .iter()
                .map(|object| branch.state[*object].id.0 as i32)
                .collect::<BTreeSet<_>>();
            assert_eq!(
                visible, inspected,
                "a search may inspect nonmatching library cards too"
            );
        }
    }
}

#[test]
fn library_search_semantic_command_replays_and_rejects_reuse_without_mutation() {
    use managym::decision::Command;
    use managym::search_state::witness;
    let mut s = five_color_setup(&["Field Trip"]);
    cast(&mut s, "Field Trip");
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    let mut replay = s.game().clone();
    let frame = s.game().semantic_decision_frame().unwrap();
    let command = Command {
        command_id: "elemental-search".into(),
        expected_revision: frame.revision,
        offer_id: frame.offers[0].id.0,
        object_preconditions: vec![],
    };
    s.game_mut().execute_semantic_command(&command).unwrap();
    replay.execute_semantic_command(&command).unwrap();
    assert_eq!(witness(s.game()), witness(&replay));
    let after = witness(s.game());
    assert!(s.game_mut().execute_semantic_command(&command).is_err());
    assert_eq!(witness(s.game()), after);
}

#[test]
fn search_possible_worlds_refresh_private_candidates_without_exposing_library_cards() {
    use managym::possible_worlds::{MaterializeMode, PossibleWorldSpace};
    let mut s = five_color_setup(&["Field Trip"]);
    let hand = library_card(&s, 0, "Forest");
    move_card(&mut s, hand, ZoneType::Hand);
    cast(&mut s, "Field Trip");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let space = PossibleWorldSpace::for_viewer(s.game(), PlayerId(1));
    for index in 0..space.worlds().len() {
        let branch = space
            .materialize_index(
                s.game(),
                index,
                161,
                MaterializeMode::RefreshOpponentCommitment,
            )
            .unwrap();
        let observed = Observation::for_player(&branch, PlayerId(1));
        assert!(observed
            .opponent_cards
            .iter()
            .all(|object| object.zone != ZoneType::Library && object.zone != ZoneType::Hand));
        for action in &branch.action_space().unwrap().actions {
            if let Action::SelectCard { object, .. } = action {
                assert_eq!(branch.state.zones.zone_of(*object), Some(ZoneType::Library));
                assert_eq!(branch.state[*object].name, "Forest");
            }
        }
    }
}

#[test]
fn igneous_inspiration_deals_three_then_learns() {
    let mut s = Scenario::new(
        deck(&[("Mountain", 24), ("Igneous Inspiration", 16)]),
        deck(&[("Plains", 40)]),
        53,
    );
    force_lands(&mut s, 0, "Mountain", 3);
    clear_hand(&mut s, 0);
    s.force_card_in_hand(0, "Igneous Inspiration");
    s.advance_to_active_step(0, StepKind::Main);
    cast_only(&mut s);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    s.pass_priority();
    s.pass_priority();
    s.assert_life(1, 17);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Learn);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
}

#[test]
fn pop_quiz_learn_folds_the_drawn_duplicate() {
    let mut s = Scenario::new(
        deck(&[("Island", 24), ("Pop Quiz", 16)]),
        deck(&[("Plains", 40)]),
        51,
    );
    force_lands(&mut s, 0, "Island", 3);
    clear_hand(&mut s, 0);
    for name in ["Island", "Pop Quiz", "Pop Quiz"] {
        let card = library_card(&s, 0, name);
        move_card(&mut s, card, ZoneType::Hand);
    }
    s.advance_to_active_step(0, StepKind::Main);
    cast_and_resolve(&mut s);

    // Either draw duplicates a card already in hand.
    assert_eq!(hand(&s, 0).len(), 3);
    let space = s.action_space();
    assert_eq!(space.kind, ActionSpaceKind::Learn);
    assert_eq!(
        space
            .actions
            .iter()
            .map(Action::action_type)
            .collect::<Vec<_>>(),
        [
            ActionType::LearnDiscard,
            ActionType::LearnDiscard,
            ActionType::DeclineChoice,
        ]
    );
}

#[test]
fn pop_quiz_draws_then_learn_discard_draws() {
    let mut s = Scenario::new(
        deck(&[("Island", 24), ("Pop Quiz", 16)]),
        deck(&[("Plains", 40)]),
        51,
    );
    force_lands(&mut s, 0, "Island", 3);
    clear_hand(&mut s, 0);
    s.force_card_in_hand(0, "Pop Quiz");
    s.advance_to_active_step(0, StepKind::Main);
    cast_and_resolve(&mut s);

    // "Draw a card" resolved, then the learn decision surfaces.
    let space = s.action_space();
    assert_eq!(space.kind, ActionSpaceKind::Learn);
    assert_eq!(space.player, Some(PlayerId(0)));
    // One action per hand card plus a decline.
    let hand_size = hand(&s, 0).len();
    assert_eq!(space.actions.len(), hand_size + 1);
    assert_eq!(
        space.actions.last().map(Action::action_type),
        Some(ActionType::DeclineChoice)
    );

    assert!(s.take_action_by_type(ActionType::LearnDiscard));
    // Discarded one, drew one: hand size unchanged; graveyard has the
    // discarded card + Pop Quiz.
    assert_eq!(hand(&s, 0).len(), hand_size);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
}

#[test]
fn pop_quiz_learn_can_be_declined_with_both_options_available() {
    let mut s = Scenario::with_sideboards(
        deck(&[("Island", 24), ("Pop Quiz", 16)]),
        deck(&[("Plains", 40)]),
        deck(&[("Yip Yip!", 1)]),
        BTreeMap::new(),
        52,
    );
    force_lands(&mut s, 0, "Island", 3);
    clear_hand(&mut s, 0);
    s.force_card_in_hand(0, "Pop Quiz");
    s.advance_to_active_step(0, StepKind::Main);
    cast_and_resolve(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Learn);
    for choice in [ActionType::LearnDiscard, ActionType::LearnTakeLesson] {
        assert!(s
            .action_space()
            .actions
            .iter()
            .any(|a| a.action_type() == choice));
    }
    let before = (hand(&s, 0), library(&s, 0));
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    assert_eq!((hand(&s, 0), library(&s, 0)), before);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1); // just Pop Quiz
}

#[test]
fn discard_then_draw_public_commitment_is_viewer_safe_and_authoritative() {
    let mut s = Scenario::new(
        deck(&[("Island", 24), ("Pop Quiz", 16)]),
        deck(&[("Plains", 40)]),
        52,
    );
    force_lands(&mut s, 0, "Island", 3);
    clear_hand(&mut s, 0);
    s.force_card_in_hand(0, "Pop Quiz");
    s.advance_to_active_step(0, StepKind::Main);
    cast_and_resolve(&mut s);

    let root = s.game().clone();
    let frame = root.semantic_decision_frame().expect("discard frame");
    let non_actor = root
        .semantic_observation(PlayerId(1))
        .expect("non-actor Observation");
    assert!(non_actor.decision.is_none());
    assert!(non_actor.viewer_state["opponent_cards"]
        .as_array()
        .expect("opponent cards")
        .iter()
        .all(|object| object["zone"].as_i64() != Some(ZoneType::Hand as i64)));

    let (discard_id, discarded_card) = frame
        .offers
        .iter()
        .find_map(|offer| match &offer.public_commitment {
            Some(PublicCommitment::Discard { card: object }) => Some((offer.id.0, object.clone())),
            _ => None,
        })
        .expect("one hand card has a discard commitment");
    let decline_id = frame
        .offers
        .iter()
        .find(|offer| offer.public_commitment == Some(PublicCommitment::DeclineLearn))
        .expect("decline commitment")
        .id
        .0;

    let mut discard_branch = root.clone();
    let discard = discard_branch
        .execute_semantic_command(&Command {
            command_id: "public-commitment-discard".to_string(),
            expected_revision: frame.revision,
            offer_id: discard_id,
            object_preconditions: Vec::new(),
        })
        .expect("discard command executes");
    assert_eq!(
        discard.receipt.public_commitment,
        Some(PublicCommitment::Discard {
            card: discarded_card
        })
    );

    let mut decline_branch = root;
    let decline = decline_branch
        .execute_semantic_command(&Command {
            command_id: "public-commitment-decline".to_string(),
            expected_revision: frame.revision,
            offer_id: decline_id,
            object_preconditions: Vec::new(),
        })
        .expect("decline command executes");
    assert_eq!(
        decline.receipt.public_commitment,
        Some(PublicCommitment::DeclineLearn)
    );
}

#[test]
fn discard_public_commitment_materialization_rebuilds_hypothetical_hand() {
    let mut s = Scenario::new(
        deck(&[("Island", 24), ("Pop Quiz", 16)]),
        deck(&[("Plains", 40)]),
        53,
    );
    force_lands(&mut s, 0, "Island", 3);
    clear_hand(&mut s, 0);
    s.force_card_in_hand(0, "Pop Quiz");
    s.advance_to_active_step(0, StepKind::Main);
    cast_and_resolve(&mut s);

    let root = s.game().clone();
    let root_witness = root.state.deterministic_hash();
    let root_cursor = root.semantic_event_cursor();
    let root_observation = viewer_observation(&root, PlayerId(1));
    let space = PossibleWorldSpace::for_viewer(&root, PlayerId(1));
    let world_index = space
        .worlds()
        .iter()
        .position(|world| world.hand.get("Island").copied().unwrap_or(0) > 0)
        .expect("one hypothesis contains Island");
    let world = &space.worlds()[world_index];
    let mut branch = space
        .materialize_index(
            &root,
            world_index,
            907,
            MaterializeMode::RefreshOpponentCommitment,
        )
        .expect("discard prompt materializes");
    let frame = branch.semantic_decision_frame().expect("refreshed frame");
    let mut commitments = BTreeMap::new();
    for offer in &frame.offers {
        if let Some(PublicCommitment::Discard { card: object }) = &offer.public_commitment {
            *commitments.entry(object.clone()).or_insert(0_u32) += 1;
        }
    }
    assert_eq!(commitments, world.hand);

    let island = frame
        .offers
        .iter()
        .find(|offer| {
            offer.public_commitment
                == Some(PublicCommitment::Discard {
                    card: "Island".to_string(),
                })
        })
        .expect("hypothetical Island offer");
    let transition = branch
        .execute_semantic_command(&Command {
            command_id: "materialized-public-commitment-discard".to_string(),
            expected_revision: frame.revision,
            offer_id: island.id.0,
            object_preconditions: Vec::new(),
        })
        .expect("hypothetical discard executes");
    assert_eq!(
        transition.receipt.public_commitment,
        Some(PublicCommitment::Discard {
            card: "Island".to_string()
        })
    );
    assert_eq!(root.state.deterministic_hash(), root_witness);
    assert_eq!(root.semantic_event_cursor(), root_cursor);
    assert_eq!(viewer_observation(&root, PlayerId(1)), root_observation);
}

#[test]
fn pop_quiz_learn_retrieves_owned_lesson_and_finalizes_once() {
    for lesson in [
        "Firebending Lesson",
        "It'll Quench Ya!",
        "Accumulate Wisdom",
        "Yip Yip!",
        "Fancy Footwork",
    ] {
        let mut s = Scenario::with_sideboards(
            deck(&[("Island", 24), ("Pop Quiz", 16)]),
            deck(&[("Plains", 40)]),
            deck(&[(lesson, 1)]),
            BTreeMap::new(),
            51,
        );
        force_lands(&mut s, 0, "Island", 3);
        clear_hand(&mut s, 0);
        s.force_card_in_hand(0, "Pop Quiz");
        s.advance_to_active_step(0, StepKind::Main);
        cast_and_resolve(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Learn);
        let card = s.game().state.players[0].sideboard[0];
        let library_before = library(&s, 0);
        let hand_before = hand(&s, 0).len();
        s.drain_events();
        assert!(s.take_action_by_type(ActionType::LearnTakeLesson));
        assert!(hand(&s, 0).contains(&s.game().state.object_of(card)));
        assert_eq!(hand(&s, 0).len(), hand_before + 1);
        assert_eq!(library(&s, 0), library_before);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
        assert!(s.game().state.stack_objects.is_empty());
        let events = s.drain_events();
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(
                    event,
                    managym::flow::event::GameEvent::SpellResolved { .. }
                ))
                .count(),
            1
        );
        assert!(!events
            .iter()
            .any(|event| matches!(event, managym::flow::event::GameEvent::CardDrawn { .. })));
    }
}

#[test]
fn a_spent_lesson_is_still_in_the_game_and_not_offered_by_learn_again() {
    use crate::support::play::cast_card;

    let mut s = Scenario::with_sideboards(
        deck(&[
            ("Island", 20),
            ("Plains", 10),
            ("Pop Quiz", 8),
            ("Gray Ogre", 2),
        ]),
        deck(&[("Plains", 40)]),
        deck(&[("Yip Yip!", 1)]),
        BTreeMap::new(),
        52,
    );
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::Main);
    clear_hand(&mut s, 0);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.set_player_mana_pool(0, "2U");
    let lesson = s
        .game()
        .state
        .object_of(s.game().state.players[0].sideboard[0]);
    cast(&mut s, "Pop Quiz");
    crate::support::play::resolve_top(&mut s);
    assert!(s.take_action_by_type(ActionType::LearnTakeLesson));
    let in_hand = now(&s, lesson);
    s.set_player_mana_pool(0, "W");
    cast_card(&mut s, in_hand);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, lesson), Some(ZoneType::Graveyard));
    s.set_player_mana_pool(0, "2U");
    cast(&mut s, "Pop Quiz");
    crate::support::play::resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Learn);
    assert!(s
        .action_space()
        .actions
        .iter()
        .all(|a| a.action_type() != ActionType::LearnTakeLesson));
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    assert_eq!(zone_of(&s, lesson), Some(ZoneType::Graveyard));
}

#[test]
fn professors_enter_and_offer_learn_before_priority_returns() {
    for name in ["Professor of Symbology", "Gnarled Professor"] {
        let mut s = five_color_setup(&[name]);
        cast(&mut s, name);
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::Learn);
        assert_eq!(s.battlefield_permanents_named(0, name).len(), 1);
        settle(&mut s);
    }
}

/// Waterfall Aerialist with ward on player 0's battlefield; player 1 casts
/// Lightning Bolt at it and the ward trigger resolves to its pay-or-not.
fn ward_setup(seed: u64, p1_mountains: usize) -> (Scenario, PermanentId) {
    let mut s = Scenario::new(
        deck(&[
            ("Island", 12),
            ("Mountain", 12),
            ("Waterfall Aerialist", 8),
            ("Lightning Bolt", 8),
        ]),
        deck(&[("Mountain", 24), ("Lightning Bolt", 16)]),
        seed,
    );
    let aerialist = s.force_permanent_on_battlefield(0, "Waterfall Aerialist");
    force_lands(&mut s, 1, "Mountain", p1_mountains);
    clear_hand(&mut s, 0);
    clear_hand(&mut s, 1);
    s.force_card_in_hand(1, "Lightning Bolt");
    s.advance_to_active_step(1, StepKind::Main);
    cast_only(&mut s); // P1 casts Lightning Bolt
    s.choose_target_named("Waterfall Aerialist");
    // Ward trigger goes on the stack above the bolt; let it resolve.
    s.pass_priority();
    s.pass_priority();
    (s, aerialist)
}

#[test]
fn ward_asks_spell_controller_and_counters_on_decline() {
    let (mut s, aerialist) = ward_setup(101, 3);
    let space = s.action_space().clone();
    assert_eq!(space.kind, ActionSpaceKind::PayOrNot);
    assert_eq!(
        space.player,
        Some(PlayerId(1)),
        "the bolt's controller pays"
    );
    assert!(s.take_action_by_type(ActionType::DeclineChoice));

    // The bolt was countered.
    assert_eq!(s.game().state.stack_objects.len(), 0);
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), 1);
    assert_eq!(permanent(&s, aerialist).damage, 0);
}

#[test]
fn ward_paid_lets_the_spell_resolve() {
    let (mut s, _aerialist) = ward_setup(102, 3);
    assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    assert!(s.take_action_by_type(ActionType::PayCost));
    s.pass_priority();
    s.pass_priority();
    // Bolt resolved: 3 damage kills the 3/1 Aerialist (lethal SBA).
    assert_eq!(
        s.battlefield_permanents_named(0, "Waterfall Aerialist")
            .len(),
        0
    );
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
}

#[test]
fn each_targeted_aerialist_demands_its_own_ward_payment() {
    use managym::state::player::ManaPayment;

    for pay_both in [false, true] {
        let mut s = five_color_setup(&["Arc Trail", "Waterfall Aerialist"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let aerialists = [0, 1].map(|_| s.force_permanent_on_battlefield(1, "Waterfall Aerialist"));
        s.set_player_mana_pool(0, "5R");
        cast(&mut s, "Arc Trail");
        for target in aerialists {
            assert!(s.choose_target(Target::Permanent(target)));
        }
        pass_until(&mut s, ActionSpaceKind::PayOrNot);
        assert!(s.take_action_by_type(ActionType::PayCost));
        assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
        pass_until(&mut s, ActionSpaceKind::PayOrNot);
        assert!(s.take_action_by_type(if pay_both {
            ActionType::PayCost
        } else {
            ActionType::DeclineChoice
        }));
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(1, "Waterfall Aerialist")
                .len(),
            if pay_both { 0 } else { 2 }
        );
        assert_eq!(
            s.game().state.players[0].mana_pool.total(),
            if pay_both { 0 } else { 2 }
        );
    }
}

#[test]
fn ward_does_not_trigger_for_controllers_own_spell() {
    let mut s = Scenario::new(
        deck(&[
            ("Island", 12),
            ("Mountain", 12),
            ("Waterfall Aerialist", 8),
            ("Lightning Bolt", 8),
        ]),
        deck(&[("Plains", 40)]),
        103,
    );
    let _aerialist = s.force_permanent_on_battlefield(0, "Waterfall Aerialist");
    force_lands(&mut s, 0, "Mountain", 1);
    clear_hand(&mut s, 0);
    s.force_card_in_hand(0, "Lightning Bolt");
    s.advance_to_active_step(0, StepKind::Main);
    cast_only(&mut s);
    s.choose_target_named("Waterfall Aerialist");
    s.pass_priority();
    s.pass_priority();
    // No ward pay-or-not; the bolt resolved directly and killed the 3/1.
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(
        s.battlefield_permanents_named(0, "Waterfall Aerialist")
            .len(),
        0
    );
}

#[test]
fn foundations_5f_burrog_befuddler() {
    use crate::support::game::five_color_setup;
    use managym::flow::turn::StepKind;
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Burrog Befuddler", "Gray Ogre"]);
    let ours = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    crate::enter_choosing(
        &mut s,
        "Burrog Befuddler",
        &[Target::Permanent(theirs)],
        Target::Permanent(theirs),
    );
    assert_eq!(s.game().characteristics(theirs).pt(), (1, 2));
    assert_eq!(s.game().characteristics(ours).pt(), (2, 2));
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(s.game().characteristics(theirs).pt(), (2, 2));
}

/// "When this creature enters, you may search your library for a basic land
/// card, reveal it, then shuffle and put that card on top": only basic lands
/// are offered; the revealed card ends on top, publicly known there; declining
/// the search leaves the library alone, and finding nothing still shuffles.
#[test]
fn foundations_5f_campus_guide() {
    use crate::support::{
        game::{five_color_setup, put_onto_battlefield},
        inspect::{library, library_top, offered_cards},
        play::{choose_mode, fork_selecting, pass_until, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind, flow::event::GameEvent, state::game_object::PlayerId,
    };
    let mut s = five_color_setup(&["Campus Guide", "Gray Ogre"]);
    put_onto_battlefield(&mut s, 0, "Campus Guide");
    pass_until(&mut s, ActionSpaceKind::Modal);
    let order = library(&s, 0);
    let mut decline = s.clone();
    choose_mode(&mut decline, 1);
    settle(&mut decline);
    assert_eq!(library(&decline, 0), order);

    choose_mode(&mut s, 0);
    let offered = offered_cards(&s);
    assert!(!offered.is_empty());
    assert!(offered
        .iter()
        .all(|id| s.game().state[*id].types.is_land() && s.game().state[*id].name != "Gray Ogre"));
    let mut fail = s.clone();
    settle(&mut fail);
    assert_ne!(library(&fail, 0), order, "finding nothing still shuffles");
    assert!(fail.game().state.fixture_library(0).public.is_empty());

    let forest = *offered
        .iter()
        .find(|id| s.game().state[**id].name == "Forest")
        .unwrap();
    let definition = s.game().state[forest].definition_id;
    let cursor = s.game().state.events.len();
    let mut fork = fork_selecting(&s, forest);
    settle(&mut fork);
    let top = library_top(&fork, 0);
    assert_eq!(top, crate::support::inspect::now(&fork, forest));
    assert_ne!(
        top, forest,
        "the revealed Forest moved to the top (CR 701.20d)"
    );
    assert!(fork.game().state.events.iter().skip(cursor).any(|event| matches!(
        event,
        GameEvent::CardRevealed { owner: PlayerId(0), definition: shown } if *shown == definition
    )));
    let known = fork.game().state.fixture_library(0);
    assert_eq!(known.public.get(&0), Some(&definition));
    assert_eq!(known.own.get(&0), Some(&definition));
}

/// Campus Guide's search under Melek, Izzet Paragon (CR 701.24b): the
/// revealed Forest is the only card either instruction shows, whether it was
/// buried (a new object on top) or already on top (the same object, with no
/// second reveal from Melek).
#[test]
fn cr_701_24b_campus_guide_never_shows_melek_the_shuffled_top() {
    use crate::support::{
        game::{pin_top, put_onto_battlefield},
        inspect::library_top,
        play::{choose_mode, fork_selecting},
    };
    use managym::{flow::event::GameEvent, state::game_object::PlayerId};
    let reveals = |s: &Scenario, cursor: usize| -> Vec<_> {
        s.game()
            .state
            .events
            .iter()
            .skip(cursor)
            .filter_map(|event| match *event {
                GameEvent::CardRevealed {
                    owner: PlayerId(0),
                    definition,
                } => Some(definition),
                _ => None,
            })
            .collect()
    };
    let trigger = |on_top: bool| {
        let mut s = five_color_setup(&["Campus Guide", "Melek, Izzet Paragon", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Melek, Izzet Paragon");
        let [top] = pin_top(&mut s, &[if on_top { "Forest" } else { "Gray Ogre" }])
            .try_into()
            .unwrap();
        s.game_mut().scenario_refresh_priority().unwrap();
        put_onto_battlefield(&mut s, 0, "Campus Guide");
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 0);
        (s, top)
    };

    let (s, top) = trigger(true);
    let definition = s.game().state[top].definition_id;
    let cursor = s.game().state.events.len();
    let mut same = fork_selecting(&s, top);
    settle(&mut same);
    assert_eq!(library_top(&same, 0), top);
    assert_eq!(reveals(&same, cursor), [definition]);

    let (s, ogre) = trigger(false);
    let forest = library_card(&s, 0, "Forest");
    let definition = s.game().state[forest].definition_id;
    let cursor = s.game().state.events.len();
    let mut found = fork_selecting(&s, forest);
    settle(&mut found);
    let placed = library_top(&found, 0);
    assert_eq!(placed, now(&found, forest));
    assert_ne!(placed, forest, "the revealed Forest changed rank");
    assert_ne!(now(&found, ogre), ogre, "the revealed Ogre was shuffled");
    assert!(reveals(&found, cursor)
        .iter()
        .all(|shown| *shown == definition));
}

#[test]
fn foundations_stack_copy_teach_waits_for_the_next_instant_or_sorcery() {
    use crate::support::play::resolve_top;
    use managym::state::player::ManaPayment;
    let mut s = five_color_setup(&["Teach by Example", "Gray Ogre", "Lightning Bolt"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let teach = cast(&mut s, "Teach by Example");
    let teach_definition = s.game().state[teach].definition_id.0;
    settle(&mut s);
    cast(&mut s, "Gray Ogre");
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    resolve_top(&mut s);
    // Only the chooser sees the suspended resolution frame.
    let resolution = |viewer| {
        s.game()
            .continuation_frames(viewer)
            .into_iter()
            .find(|frame| frame.kind == 5)
    };
    let source = resolution(PlayerId(0))
        .expect("resolving copy trigger")
        .source;
    assert_eq!(source.definition, Some(teach_definition));
    assert!(source.object.is_none());
    assert!(resolution(PlayerId(1)).is_none());
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    assert_eq!((s.life(0), s.life(1)), (17, 17));
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(s.life(1), 14);
}

#[test]
fn foundations_stack_copy_retained_ward_target_can_counter_the_copy() {
    use managym::state::player::ManaPayment;
    let mut s = five_color_setup(&["Teach by Example", "Lightning Bolt", "Waterfall Aerialist"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let aerialist = s.force_permanent_on_battlefield(1, "Waterfall Aerialist");
    cast(&mut s, "Teach by Example");
    settle(&mut s);
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(aerialist)));
    // Opponent's ward goes above the active player's delayed copy trigger.
    pass_until(&mut s, ActionSpaceKind::PayOrNot);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    pass_until(&mut s, ActionSpaceKind::PayOrNot);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(1, "Waterfall Aerialist"),
        [aerialist]
    );
}

#[test]
fn ward_keeps_the_original_mana_receipt_when_its_trigger_finishes() {
    use crate::support::inspect::top_spell;
    use managym::state::player::ManaPayment;

    let mut s = five_color_setup(&["Lightning Bolt", "Waterfall Aerialist"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let aerialist = s.force_permanent_on_battlefield(1, "Waterfall Aerialist");
    let bolt = cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(aerialist)));
    let spell = top_spell(&s).object;
    pass_until(&mut s, ActionSpaceKind::PayOrNot);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));

    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    let lki = &s.game().state.spell_lki[&spell];
    assert_eq!(lki.spent.total(), 1);
}

#[test]
fn ward_counter_preserves_the_copy_and_groups_later_forest_payments() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::top_spell,
        play::{activate, choose_mode, resolve_top},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_unfunded_setup(&[
        "Teach by Example",
        "Giant Growth",
        "Emerald Charm",
        "Gray Ogre",
        "Sundial of the Infinite",
        "Waterfall Aerialist",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let aerialist = s.force_permanent_on_battlefield(1, "Waterfall Aerialist");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "UU");
    cast(&mut s, "Teach by Example");
    settle(&mut s);

    let forests: [_; 3] = std::array::from_fn(|_| s.force_permanent_on_battlefield(0, "Forest"));
    let growth = cast(&mut s, "Giant Growth");
    assert!(s.choose_target(Target::Permanent(aerialist)));
    let spell = top_spell(&s).object;
    let paid_forest = forests
        .into_iter()
        .find(|&forest| permanent(&s, forest).tapped)
        .expect("Giant Growth was paid for with a Forest");
    pass_until(&mut s, ActionSpaceKind::PayOrNot);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    assert_eq!(zone_of(&s, growth), Some(ZoneType::Graveyard));
    let [StackObject::TriggeredAbility(teach)] = s.game().state.stack_objects.as_slice() else {
        panic!("only Teach by Example's delayed trigger remains");
    };
    let copy = teach.departed.as_ref().expect("trigger retains the copy");
    let copied = copy.spell().expect("trigger retains a spell copy");
    assert_eq!(copied.spell.object, spell);
    assert_eq!(copied.spell.answers.chosen, [Target::Permanent(aerialist)]);
    assert!(copied.spell.spent.mana().is_empty());
    assert_eq!(s.game().state.spell_lki[&spell].spent.total(), 1);
    let copy = std::sync::Arc::downgrade(copy);

    let mut ended = s.clone();
    assert_eq!(copy.strong_count(), 2, "each fork owns the waiting copy");
    let sundial = ended.force_permanent_on_battlefield(0, "Sundial of the Infinite");
    activate(&mut ended, sundial, 0);
    resolve_top(&mut ended);
    assert!(ended.game().state.stack_objects.is_empty());
    assert_eq!(ended.game().state.spell_lki[&spell].spent.total(), 1);
    assert_eq!(
        copy.strong_count(),
        1,
        "ending the turn drops the fork's copy"
    );

    // Untap the original mana source while the first Growth's copy trigger waits.
    cast(&mut s, "Emerald Charm");
    choose_mode(&mut s, 0);
    assert!(s.choose_target(Target::Permanent(paid_forest)));
    resolve_top(&mut s);
    assert!(!permanent(&s, paid_forest).tapped);
    assert_eq!(s.untapped_permanents_named(0, "Forest"), 2);

    s.game_mut().mana_payment[0] = ManaPayment::Manual;
    cast(&mut s, "Giant Growth");
    assert!(s.choose_target(Target::Permanent(ogre)));
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    resolve_top(&mut s);

    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (8, 8));
    assert_eq!(
        copy.strong_count(),
        0,
        "finishing the trigger drops the copy"
    );
}

#[test]
fn foundations_stack_copy_teach_and_storm_do_not_count_their_copies_as_casts() {
    use managym::state::player::ManaPayment;
    let mut s = five_color_setup(&["Teach by Example", "Thousand-Year Storm", "Lightning Bolt"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Thousand-Year Storm");
    cast(&mut s, "Teach by Example");
    settle(&mut s);
    // The first Bolt has one copy from each trigger. The second has two
    // from Storm, counting only Teach and the first Bolt as earlier casts.
    for life in [11, 2] {
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        assert_eq!(s.life(1), life);
    }
}

#[test]
fn deadly_brew_both_players_choose_before_sacrificing_and_only_another_card_returns() {
    use crate::support::{
        game::move_from_library,
        inspect::{card_of, offered_cards},
        play::select_card,
    };
    let mut s = five_color_setup(&["Deadly Brew", "Gray Ogre", "Craw Wurm"]);
    let land = move_from_library(&mut s, 0, "Forest", ZoneType::Graveyard);
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let theirs = card_of(&s, theirs);
    let root = s.snapshot();
    // Only the opponent sacrifices: a permanent card already in our graveyard stays there.
    cast(&mut s, "Deadly Brew");
    crate::support::play::resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(zone_of(&s, theirs), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, land), Some(ZoneType::Graveyard));

    s.restore(&root);
    let ours = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::make_planeswalker(&mut s, ours);
    crate::support::game::set_counters(
        &mut s,
        ours,
        managym::state::permanent::CounterKind::Loyalty,
        3,
    );
    let ours = card_of(&s, ours);
    let ours_kept = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let theirs_kept = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let (ours_kept, theirs_kept) = (card_of(&s, ours_kept), card_of(&s, theirs_kept));
    cast(&mut s, "Deadly Brew");
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    assert_eq!(offered_cards(&s), [ours, ours_kept]);
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::Decline { .. })));
    select_card(&mut s, ours);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert_eq!(zone_of(&s, ours), Some(ZoneType::Battlefield));
    assert_eq!(offered_cards(&s), [theirs, theirs_kept]);
    select_card(&mut s, theirs);
    assert_eq!(zone_of(&s, ours), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, theirs), Some(ZoneType::Graveyard));
    assert_eq!(offered_cards(&s), [land]);
    assert!(s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::Decline { .. })));
    select_card(&mut s, land);
    settle(&mut s);
    assert_eq!(zone_of(&s, land), Some(ZoneType::Hand));
}

#[test]
fn teach_by_example_copies_a_targetless_spell() {
    use crate::support::{inspect::hand, play::resolve_top};
    use managym::state::player::ManaPayment;

    let mut s = five_color_setup(&["Teach by Example", "Divination"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    cast(&mut s, "Teach by Example");
    settle(&mut s);
    cast(&mut s, "Divination");
    let before = hand(&s, 0).len();
    resolve_top(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    resolve_top(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 2);
    resolve_top(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 4);
}

#[test]
fn codie_forbids_permanent_spells_and_cascades_from_the_next_cast() {
    use crate::support::game::{
        clear_summoning_sickness, five_color_setup, force_new_card_in_hand, pin_top,
    };
    use crate::support::inspect::zone_of;
    use crate::support::play::{cast, castable, settle, spend_colorless, tap_for_mana};
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };

    let mut s = five_color_setup(&[
        "Codie, Vociferous Codex",
        "Gray Ogre",
        "Think Twice",
        "Lightning Bolt",
        "Craw Wurm",
    ]);
    let codie = s.force_permanent_on_battlefield(0, "Codie, Vociferous Codex");
    clear_summoning_sickness(&mut s, codie);
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    assert!(!castable(&mut s, ogre));
    // Top down: a creature, an instant with equal mana value, then a cheaper one.
    let pinned = pin_top(&mut s, &["Craw Wurm", "Think Twice", "Lightning Bolt"]);
    s.allow_priority_floats();
    tap_for_mana(&mut s, codie);
    spend_colorless(&mut s);
    // The mana ability has one way to produce its mana.
    s.step_action(0);
    spend_colorless(&mut s);
    cast(&mut s, "Think Twice");
    spend_colorless(&mut s);
    settle(&mut s);
    // Mana value 3 finds only the Bolt; the others go to the bottom.
    assert_eq!(zone_of(&s, pinned[2]), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, pinned[1]), Some(ZoneType::Library));
    let bolt = crate::support::inspect::now(&s, pinned[2]);
    crate::support::play::cast_card(&mut s, bolt);
    s.choose_target(Target::Player(PlayerId(1)));
    settle(&mut s);
    s.assert_life(1, 17);
}

/// Codie ready on an empty hand, its mana ability already activated unless
/// `activate` is false.
fn codie_table(
    extra: &[&str],
) -> (
    crate::support::game::Scenario,
    managym::state::game_object::PermanentId,
) {
    use crate::support::game::{clear_hand, clear_summoning_sickness, five_color_setup};
    let mut names = vec!["Codie, Vociferous Codex"];
    names.extend_from_slice(extra);
    let mut s = five_color_setup(&names);
    clear_hand(&mut s, 0);
    let codie = s.force_permanent_on_battlefield(0, "Codie, Vociferous Codex");
    clear_summoning_sickness(&mut s, codie);
    s.allow_priority_floats();
    (s, codie)
}

fn activate_codie(
    s: &mut crate::support::game::Scenario,
    codie: managym::state::game_object::PermanentId,
) {
    use crate::support::play::{spend_colorless, tap_for_mana};
    tap_for_mana(s, codie);
    spend_colorless(s);
    s.step_action(0);
    spend_colorless(s);
}

#[test]
fn codie_forbids_every_permanent_spell_but_not_lands_or_instants() {
    use crate::support::game::force_new_card_in_hand;
    use crate::support::inspect::can_play_land;
    use crate::support::play::castable;

    let (mut s, _) = codie_table(&[
        "Gray Ogre",
        "Sol Ring",
        "Pacifism",
        "Lightning Bolt",
        "Forest",
    ]);
    for permanent in ["Gray Ogre", "Sol Ring", "Pacifism"] {
        let card = force_new_card_in_hand(&mut s, 0, permanent);
        assert!(!castable(&mut s, card), "{permanent}");
    }
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(castable(&mut s, bolt));
    let forest = force_new_card_in_hand(&mut s, 0, "Forest");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_play_land(&s, forest));
}

#[test]
fn codie_mana_ability_uses_no_stack_and_its_trigger_resolves_before_the_spell() {
    use crate::support::game::pin_top;
    use crate::support::inspect::zone_of;
    use crate::support::play::{cast, spend_colorless};
    use managym::state::zone::ZoneType;

    let (mut s, codie) = codie_table(&["Think Twice", "Lightning Bolt"]);
    let pinned = pin_top(&mut s, &["Lightning Bolt"]);
    activate_codie(&mut s, codie);
    assert!(s.game().state.stack_objects.is_empty());
    cast(&mut s, "Think Twice");
    spend_colorless(&mut s);
    // The spell and Codie's trigger above it.
    assert_eq!(s.game().state.stack_objects.len(), 2);
    s.pass_priority();
    s.pass_priority();
    assert_eq!(zone_of(&s, pinned[0]), Some(ZoneType::Exile));
    assert_eq!(s.game().state.stack_objects.len(), 1);
}

#[test]
fn codie_reads_the_mana_cost_not_the_cost_paid() {
    use crate::support::game::pin_top;
    use crate::support::inspect::zone_of;
    use crate::support::play::{cast, settle, spend_colorless};
    use managym::state::zone::ZoneType;

    let (mut s, codie) = codie_table(&[
        "Think Twice",
        "Lightning Bolt",
        "Thalia, Guardian of Thraben",
    ]);
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    activate_codie(&mut s, codie);
    let pinned = pin_top(&mut s, &["Think Twice", "Lightning Bolt"]);
    // Four mana is paid for a spell whose mana value is three.
    cast(&mut s, "Think Twice");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_ne!(zone_of(&s, pinned[0]), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, pinned[1]), Some(ZoneType::Exile));
}

#[test]
fn codie_finding_nothing_leaves_the_whole_library() {
    use crate::support::play::{cast, settle, spend_colorless};
    use managym::state::game_object::{PlayerId, Target};
    use managym::state::zone::ZoneType;

    let (mut s, codie) = codie_table(&["Lightning Bolt"]);
    activate_codie(&mut s, codie);
    let before = s.game().state.zones.size(ZoneType::Library, PlayerId(0));
    cast(&mut s, "Lightning Bolt");
    s.choose_target(Target::Player(PlayerId(1)));
    spend_colorless(&mut s);
    // The cast took the only Bolt out of the library.
    let after_cast = s.game().state.zones.size(ZoneType::Library, PlayerId(0));
    settle(&mut s);
    assert!(after_cast <= before);
    assert_eq!(
        s.game().state.zones.size(ZoneType::Library, PlayerId(0)),
        after_cast
    );
    assert_eq!(s.game().state.zones.size(ZoneType::Exile, PlayerId(0)), 0);
}

#[test]
fn codie_found_card_left_uncast_stays_in_exile() {
    use crate::support::game::pin_top;
    use crate::support::inspect::zone_of;
    use crate::support::play::{cast, settle, spend_colorless};
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;

    let (mut s, codie) = codie_table(&["Think Twice", "Lightning Bolt"]);
    activate_codie(&mut s, codie);
    let pinned = pin_top(&mut s, &["Lightning Bolt"]);
    cast(&mut s, "Think Twice");
    spend_colorless(&mut s);
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(zone_of(&s, pinned[0]), Some(ZoneType::Exile));
}

#[test]
fn codie_search_uses_split_total_and_double_faced_front_mana_values() {
    use crate::support::{
        game::pin_top,
        inspect::zone_of,
        play::{cast, resolve_top, spend_colorless},
    };
    use managym::state::zone::ZoneType;

    let (mut s, codie) = codie_table(&[
        "Fact or Fiction",
        "Consign // Oblivion",
        "Sink into Stupor",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let pinned = pin_top(&mut s, &["Consign // Oblivion", "Sink into Stupor"]);
    activate_codie(&mut s, codie);
    cast(&mut s, "Fact or Fiction");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    // Consign costs two on the stack, but its card has mana value seven.
    // Sink's front has mana value three, and its back is a land.
    assert_eq!(zone_of(&s, pinned[0]), Some(ZoneType::Library));
    assert_eq!(zone_of(&s, pinned[1]), Some(ZoneType::Exile));
}

#[test]
fn archmage_emeritus_draws_for_a_cast_and_for_each_storm_copy() {
    use crate::support::game::five_color_setup;
    use crate::support::play::{cast, settle, spend_colorless};
    use managym::state::game_object::{PlayerId, Target};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Archmage Emeritus", "Brain Freeze", "Dark Ritual"]);
    s.force_permanent_on_battlefield(0, "Archmage Emeritus");
    let hand =
        |s: &crate::support::game::Scenario| s.game().state.zones.size(ZoneType::Hand, PlayerId(0));
    let start = hand(&s);
    cast(&mut s, "Dark Ritual");
    settle(&mut s);
    // The cast card came into the hand and left it; magecraft drew one.
    assert_eq!(hand(&s), start + 1);
    cast(&mut s, "Dark Ritual");
    settle(&mut s);
    assert_eq!(hand(&s), start + 2);
    cast(&mut s, "Brain Freeze");
    s.choose_target(Target::Player(PlayerId(1)));
    spend_colorless(&mut s);
    settle(&mut s);
    // One for casting Brain Freeze and one for each of its two storm copies.
    assert_eq!(hand(&s), start + 5);
}

#[test]
fn archmage_emeritus_draws_for_casting_a_card_copy_but_not_for_making_it() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand};
    use crate::support::play::{cast_card, spend_colorless};
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::game_object::PlayerId;
    use managym::state::zone::ZoneType;

    for cast_the_copy in [false, true] {
        let mut s = five_color_setup(&["Archmage Emeritus", "Uldaros Theorix", "Dark Ritual"]);
        s.force_permanent_on_battlefield(0, "Archmage Emeritus");
        crate::support::game::plant_in_graveyard(&mut s, 0, "Dark Ritual");
        let uldaros = force_new_card_in_hand(&mut s, 0, "Uldaros Theorix");
        let library = |s: &crate::support::game::Scenario| {
            s.game().state.zones.size(ZoneType::Library, PlayerId(0))
        };
        let start = library(&s);
        cast_card(&mut s, uldaros);
        spend_colorless(&mut s);
        for _ in 0..40 {
            let actions = &s.action_space().actions;
            if s.action_space().kind == ActionSpaceKind::Priority
                && s.game().state.stack_objects.is_empty()
            {
                break;
            }
            let cast = actions
                .iter()
                .position(|a| matches!(a, Action::CastSpell { .. }));
            let decline = actions
                .iter()
                .position(|a| matches!(a, Action::Decline { .. }));
            let choice = match s.action_space().kind {
                ActionSpaceKind::Priority => actions.len() - 1,
                _ if cast_the_copy => cast.unwrap_or(0),
                _ => decline.unwrap_or(0),
            };
            s.step_action(choice);
        }
        assert_eq!(start - library(&s), usize::from(cast_the_copy));
    }
}

#[test]
fn fracture_destroys_artifact_enchantment_or_planeswalker_but_not_a_creature() {
    use crate::support::play::{cast, settle, spend_colorless};
    let mut s = five_color_setup(&["Fracture", "Gray Ogre", "Sol Ring"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Sol Ring");
    cast(&mut s, "Fracture");
    let offered = crate::support::inspect::offered_targets(&s);
    assert_eq!(offered.len(), 1, "{offered:?}");
    assert!(s.choose_target(offered[0].clone()));
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

#[test]
fn culling_ritual_destroys_cheap_nonland_permanents_only() {
    use crate::support::play::{cast_owned, spend_colorless};
    let mut s = five_color_setup(&["Culling Ritual", "Llanowar Elves", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Llanowar Elves");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let lands = s.zone_size(1, managym::state::zone::ZoneType::Battlefield);
    cast_owned(&mut s, "Culling Ritual");
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(1, "Llanowar Elves")
        .is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    assert_eq!(
        s.zone_size(1, managym::state::zone::ZoneType::Battlefield),
        lands - 1
    );
}

#[test]
fn expressive_iteration_keeps_one_bottoms_one_and_exiles_one_playable() {
    use crate::support::{
        game::pin_top,
        play::{cast_owned, select_card, spend_colorless},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&[
        "Expressive Iteration",
        "Craw Wurm",
        "Gray Ogre",
        "Llanowar Elves",
    ]);
    let top = pin_top(&mut s, &["Craw Wurm", "Gray Ogre", "Llanowar Elves"]);
    cast_owned(&mut s, "Expressive Iteration");
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    select_card(&mut s, top[0]);
    select_card(&mut s, top[1]);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Library));
    assert_eq!(zone_of(&s, top[2]), Some(ZoneType::Exile));
}

#[test]
fn crackle_with_power_deals_five_times_x_to_each_chosen_target() {
    use crate::support::play::{cast_owned, choose_mode, spend_colorless};
    let mut s = five_color_setup(&["Crackle with Power"]);
    s.set_player_mana_pool(0, "RRRRR");
    cast_owned(&mut s, "Crackle with Power");
    choose_mode(&mut s, 1);
    assert!(s.choose_target(managym::state::game_object::Target::Player(
        managym::state::game_object::PlayerId(1)
    )));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.life(1), 15);
}

const STADIUM: &str = "Strixhaven Stadium";

fn stadium_attack(counters: i32) -> (Scenario, PermanentId) {
    let mut s = crate::support::game::combat_priority_setup(&[STADIUM, "Serra Angel"]);
    let stadium = s.force_permanent_on_battlefield(0, STADIUM);
    crate::support::game::set_counters(&mut s, stadium, CounterKind::Point, counters);
    let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
    crate::support::game::clear_summoning_sickness(&mut s, angel);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    crate::support::play::attack_with(&mut s, angel);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    settle(&mut s);
    (s, stadium)
}

/// Ruling 2021-04-16: a creature dealing combat damage to an opponent adds one
/// point counter.
#[test]
fn strixhaven_stadium_counts_combat_damage_to_an_opponent() {
    let (s, stadium) = stadium_attack(2);
    assert_eq!(
        crate::support::inspect::counters_of(&s, stadium, CounterKind::Point),
        3
    );
}

/// Ruling 2021-04-16: the tenth counter from combat damage removes them all and
/// the damaged opponent loses the game.
#[test]
fn strixhaven_stadium_tenth_counter_from_combat_damage_wins() {
    let (s, stadium) = stadium_attack(9);
    assert_eq!(
        crate::support::inspect::counters_of(&s, stadium, CounterKind::Point),
        0
    );
    s.assert_winner(0);
}

/// Ruling 2021-04-16: tapping for mana puts a counter but never checks for ten.
#[test]
fn strixhaven_stadium_mana_ability_never_wins() {
    let mut s = crate::support::game::combat_priority_setup(&[STADIUM]);
    let stadium = s.force_permanent_on_battlefield(0, STADIUM);
    crate::support::game::set_counters(&mut s, stadium, CounterKind::Point, 9);
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::choose(
        &mut s,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == stadium),
    );
    settle(&mut s);
    assert_eq!(
        crate::support::inspect::counters_of(&s, stadium, CounterKind::Point),
        10
    );
    assert!(!s.game().is_game_over());
}

/// A creature dealing combat damage to you removes a point counter.
#[test]
fn strixhaven_stadium_loses_a_counter_per_creature_that_hits_you() {
    let mut s = crate::support::game::combat_priority_setup(&[STADIUM, "Serra Angel"]);
    let stadium = s.force_permanent_on_battlefield(0, STADIUM);
    crate::support::game::set_counters(&mut s, stadium, CounterKind::Point, 4);
    let angel = s.force_permanent_on_battlefield(1, "Serra Angel");
    crate::support::game::clear_summoning_sickness(&mut s, angel);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    crate::support::play::attack_with(&mut s, angel);
    s.advance_to_active_step(1, StepKind::CombatDamage);
    settle(&mut s);
    assert_eq!(
        crate::support::inspect::counters_of(&s, stadium, CounterKind::Point),
        3
    );
}

#[test]
fn galazeth_prismari_artifacts_tap_for_mana_only_for_instants_and_sorceries() {
    use crate::support::play::castable_with_pool;
    let mut s = five_color_setup(&[
        "Galazeth Prismari",
        "Swiftfoot Boots",
        "Lightning Bolt",
        "Llanowar Elves",
    ]);
    let bolt = crate::support::game::force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    let elves = crate::support::game::force_new_card_in_hand(&mut s, 0, "Llanowar Elves");
    s.force_permanent_on_battlefield(0, "Swiftfoot Boots");
    assert!(!castable_with_pool(&mut s, "", bolt));
    s.force_permanent_on_battlefield(0, "Galazeth Prismari");
    assert!(castable_with_pool(&mut s, "", bolt));
    assert!(!castable_with_pool(&mut s, "", elves));
}

/// Elite Spellbinder exiles a nonland card from the opponent's hand; its owner
/// may cast it, paying {2} more, and only that exiled card carries the tax.
#[test]
fn elite_spellbinder_taxes_the_exiled_card_by_two() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{castable, enter_until_target, select_card},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Elite Spellbinder", "Hill Giant", "Forest"]);
    s.force_card_in_hand(1, "Forest");
    let giant = force_new_card_in_hand(&mut s, 1, "Hill Giant");
    enter_until_target(&mut s, "Elite Spellbinder");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    for _ in 0..20 {
        if s.action_space().kind != ActionSpaceKind::Priority {
            break;
        }
        s.pass_priority();
    }
    select_card(&mut s, giant);
    settle(&mut s);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Exile));
    s.advance_to_active_step(1, StepKind::Main);
    let exiled = now(&s, giant);
    s.set_player_mana_pool(1, "RRRRR");
    assert!(!castable(&mut s, exiled), "{{3}}{{R}} plus {{2}}");
    s.set_player_mana_pool(1, "RRRRRR");
    assert!(castable(&mut s, exiled));
    let fresh = force_new_card_in_hand(&mut s, 1, "Hill Giant");
    s.set_player_mana_pool(1, "RRRR");
    assert!(castable(&mut s, fresh), "only this cast costs more");
}

/// A modal double-faced card whose back face is a land is a nonland card in
/// hand, so Elite Spellbinder can exile it, and its owner may then play it
/// as that land (CR 712.8b).
#[test]
fn elite_spellbinder_exiled_modal_card_can_be_played_as_its_land_back() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::can_play_land,
        play::{enter_until_target, select_card},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Elite Spellbinder", "Sink into Stupor"]);
    let sink = force_new_card_in_hand(&mut s, 1, "Sink into Stupor");
    enter_until_target(&mut s, "Elite Spellbinder");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    for _ in 0..20 {
        if s.action_space().kind != ActionSpaceKind::Priority {
            break;
        }
        s.pass_priority();
    }
    select_card(&mut s, sink);
    settle(&mut s);
    assert_eq!(zone_of(&s, sink), Some(ZoneType::Exile));
    s.advance_to_active_step(1, StepKind::Main);
    assert!(can_play_land(&s, now(&s, sink)));
    crate::support::play::choose(&mut s, |a| matches!(a, Action::PlayLand { .. }));
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(1, "Soporific Springs").len(),
        1
    );
}

#[test]
fn magma_opus_divides_damage_taps_two_permanents_and_makes_a_token_and_draws() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::permanent_named,
        play::{cast_card, choose},
    };
    let mut s = five_color_setup(&["Magma Opus", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let hand_before = hand(&s, 0).len();
    let opus = force_new_card_in_hand(&mut s, 0, "Magma Opus");
    cast_card(&mut s, opus);
    // Divided damage: 3 to the opponent, 1 to the Giant (which is also tapped below).
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Permanent(giant)));
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 3, .. }));
    assert!(s.choose_target(Target::Permanent(giant)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    crate::support::play::pay_rest(&mut s);
    settle(&mut s);
    assert!(
        crate::support::inspect::tapped(&s, ogre) && crate::support::inspect::tapped(&s, giant)
    );
    let token = permanent_named(&s, "Elemental Token");
    let c = s.game().characteristics(token);
    assert_eq!(c.pt(), (4, 4));
    assert_eq!(c.colors.len(), 2);
    assert_eq!(hand(&s, 0).len(), hand_before + 2);
    s.assert_life(1, 17);
    assert_eq!(s.game().state.permanents[giant].as_ref().unwrap().damage, 1);
}

#[test]
fn magma_opus_discards_from_hand_for_a_treasure() {
    use crate::support::{
        game::force_new_card_in_hand, inspect::permanent_named, play::activate_card,
    };
    let mut s = five_color_setup(&["Magma Opus"]);
    let opus = force_new_card_in_hand(&mut s, 0, "Magma Opus");
    activate_card(&mut s, opus, 0);
    crate::support::play::spend_named(&mut s, |l| l.starts_with("Spend {U}"));
    crate::support::play::spend_named(&mut s, |l| l.starts_with("Spend {U}"));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, opus)), Some(ZoneType::Graveyard));
    permanent_named(&s, "Treasure Token");
}

/// Magma Opus rulings: the tap mode's two targets must be different permanents,
/// while one permanent may be both a damage target and a tap target.
#[test]
fn magma_opus_taps_two_different_permanents() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, choose},
    };
    let mut s = five_color_setup(&["Magma Opus", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let opus = force_new_card_in_hand(&mut s, 0, "Magma Opus");
    cast_card(&mut s, opus);
    assert!(s.choose_target(Target::Permanent(giant)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 3, .. }));
    assert!(s.choose_target(Target::Permanent(giant)));
    assert!(
        !s.choose_target(Target::Permanent(giant)),
        "the same permanent is not offered for the second tap target"
    );
    assert!(s.choose_target(Target::Permanent(ogre)));
}

/// Magma Opus ruling: if every target is illegal on resolution it fizzles, so
/// no Elemental token is made and no card is drawn.
#[test]
fn magma_opus_fizzles_when_every_target_is_illegal() {
    use crate::support::{
        game::{force_new_card_in_hand, move_card},
        play::{cast_card, choose},
    };
    let mut s = five_color_setup(&["Magma Opus", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let opus = force_new_card_in_hand(&mut s, 0, "Magma Opus");
    cast_card(&mut s, opus);
    assert!(s.choose_target(Target::Permanent(giant)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 3, .. }));
    assert!(s.choose_target(Target::Permanent(giant)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    crate::support::play::pay_rest(&mut s);
    let hand_before = hand(&s, 0).len();
    for p in [ogre, giant] {
        let object = s.game().permanent_object(p).unwrap();
        move_card(&mut s, object, ZoneType::Graveyard);
    }
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), hand_before, "no draw");
    assert!(s
        .battlefield_permanents_named(0, "Elemental Token")
        .is_empty());
}

/// Academic Dispute: the targeted creature must block if able, and the caster may
/// give it reach so a flier can be blocked (CR 509.1c).
#[test]
fn academic_dispute_forces_a_block_and_optional_reach_enables_it() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with, cast, choose},
    };
    for give_reach in [true, false] {
        let mut s = five_color_setup(&["Academic Dispute", "Wind Drake", "Gray Ogre"]);
        let drake = s.force_permanent_on_battlefield(0, "Wind Drake");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, drake);
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Academic Dispute");
        assert!(s.choose_target(Target::Permanent(ogre)));
        s.pass_priority();
        s.pass_priority();
        assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
        if give_reach {
            choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
        } else {
            choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
        }
        assert_eq!(s.action_space().kind, ActionSpaceKind::Learn);
        assert!(s.take_action_by_type(ActionType::DeclineChoice));
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, drake);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::DeclareBlocker,
            "blockers".into(),
        );
        let can_decline = s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::DeclareBlocker { attacker: None, .. }));
        let can_block = s.action_space().actions.iter().any(|a| {
            matches!(
                a,
                Action::DeclareBlocker {
                    attacker: Some(_),
                    ..
                }
            )
        });
        assert_eq!((can_block, can_decline), (give_reach, !give_reach));
    }
}

/// The forced creature's controller picks which attacker it blocks, and a
/// creature that cannot block (tapped) is not forced to (CR 509.1c).
#[test]
fn academic_dispute_lets_the_controller_choose_the_attacker_and_skips_tapped_blockers() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with_group, cast, choose},
    };
    for tapped in [false, true] {
        let mut s = five_color_setup(&["Academic Dispute", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let blocker = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        clear_summoning_sickness(&mut s, giant);
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Academic Dispute");
        assert!(s.choose_target(Target::Permanent(blocker)));
        s.pass_priority();
        s.pass_priority();
        choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
        assert!(s.take_action_by_type(ActionType::DeclineChoice));
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[ogre, giant]);
        if tapped {
            s.game_mut().state.permanents[blocker]
                .as_mut()
                .unwrap()
                .tapped = true;
        }
        if tapped {
            // Nothing can block, so the forced block is simply not made.
            let life = s.life(1);
            s.advance_to_active_step(0, StepKind::End);
            assert!(s.life(1) < life, "both attackers connect");
            continue;
        }
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::DeclareBlocker,
            "blockers".into(),
        );
        let offers = |s: &Scenario, who| {
            s.action_space().actions.iter().any(
                |a| matches!(a, Action::DeclareBlocker { attacker: Some(at), .. } if *at == who),
            )
        };
        let can_decline = s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::DeclareBlocker { attacker: None, .. }));
        assert!(
            offers(&s, ogre) && offers(&s, giant),
            "controller picks either attacker"
        );
        assert!(!can_decline, "the block is forced");
    }
}

/// Arcane Subtraction applies -4/-0 until end of turn, then offers Learn.
#[test]
fn arcane_subtraction_shrinks_power_then_offers_learn() {
    let mut s = five_color_setup(&["Arcane Subtraction", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let before = s.game().characteristics(wurm);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::cast_owned(&mut s, "Arcane Subtraction");
    assert!(s.choose_target(Target::Permanent(wurm)));
    s.pass_priority();
    s.pass_priority();
    let after = s.game().characteristics(wurm);
    assert_eq!(after.power, before.power - 4);
    assert_eq!(after.toughness, before.toughness);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Learn);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
}

/// Mascot Exhibition creates three distinct tokens; only the Inkling flies.
#[test]
fn mascot_exhibition_creates_inkling_spirit_and_elemental() {
    let mut s = five_color_setup(&["Mascot Exhibition"]);
    force_lands(&mut s, 0, "Mountain", 7);
    crate::support::play::cast_owned(&mut s, "Mascot Exhibition");
    settle(&mut s);
    let mut seen = Vec::new();
    for name in ["Inkling Token", "Spirit Token", "Elemental Token"] {
        for id in s.battlefield_permanents_named(0, name) {
            let view = s.game().characteristics(id);
            seen.push((
                view.power,
                view.toughness,
                view.keywords.has(Keyword::Flying),
            ));
        }
    }
    seen.retain(|t| matches!(t, (2, 1, _) | (3, 2, _) | (4, 4, _)));
    seen.sort();
    assert_eq!(seen, vec![(2, 1, true), (3, 2, false), (4, 4, false)]);
}

/// Poet's Quill learns on entering, and its bonus applies only once attached.
#[test]
fn poets_quill_learns_then_equips_for_plus_one_and_lifelink() {
    let mut s = five_color_setup(&["Poet's Quill", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::cast_owned(&mut s, "Poet's Quill");
    s.pass_priority();
    s.pass_priority();
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.action_space().kind, ActionSpaceKind::Learn);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    let base = s.game().characteristics(wurm);
    assert!(!base.keywords.has(Keyword::Lifelink));
    let quill = crate::support::inspect::permanent_named(&s, "Poet's Quill");
    crate::support::play::activate(&mut s, quill, 0);
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    let view = s.game().characteristics(wurm);
    assert_eq!(
        (view.power, view.toughness),
        (base.power + 1, base.toughness + 1)
    );
    assert!(view.keywords.has(Keyword::Lifelink));
}

/// Sparring Regimen learns on entering; attacking counters and untaps the
/// attacker, which stays in combat.
#[test]
fn sparring_regimen_counters_and_untaps_an_attacker_that_stays_attacking() {
    let mut s = five_color_setup(&["Sparring Regimen", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Sparring Regimen");
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    crate::support::game::clear_summoning_sickness(&mut s, wurm);
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    crate::support::play::attack_with(&mut s, wurm);
    crate::support::play::settle(&mut s);
    let p = permanent(&s, wurm);
    assert!(!p.tapped, "untapped by Regimen");
    assert!(p.attacking, "still attacking");
    assert_eq!(crate::support::inspect::counters(&s, wurm), 1);
}

mod lorehold_command {
    use crate::support::{
        game::five_color_setup,
        inspect::pt_modifications,
        play::{cast, choose_mode, select_card, settle, spend_colorless},
    };

    #[test]
    fn modes_resolve_in_printed_order_so_the_new_spirit_gets_the_buff() {
        let mut s = five_color_setup(&["Lorehold Command"]);
        cast(&mut s, "Lorehold Command");
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 1);
        settle(&mut s);
        let spirit = s.battlefield_permanents_named(0, "Spirit Token");
        assert_eq!(spirit.len(), 1);
        assert_eq!(pt_modifications(&s, spirit[0]), (1, 0));
    }

    /// Ruling 2021-04-16: modes one and four resolve in order, so the Spirit the
    /// first mode creates can be the permanent the fourth mode sacrifices.
    #[test]
    fn the_new_spirit_can_be_the_sacrificed_permanent() {
        let mut s = five_color_setup(&["Lorehold Command", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let hand = s.zone_size(0, managym::state::zone::ZoneType::Hand);
        cast(&mut s, "Lorehold Command");
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 3);
        spend_colorless(&mut s);
        s.pass_priority();
        s.pass_priority();
        let spirit = s.battlefield_permanents_named(0, "Spirit Token")[0];
        let spirit_object = s.game().state.permanents[spirit].as_ref().unwrap().object;
        select_card(&mut s, spirit_object);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Spirit Token").is_empty());
        assert!(s.game().state.permanents[ogre].is_some(), "the Ogre stays");
        assert_eq!(
            s.zone_size(0, managym::state::zone::ZoneType::Hand),
            hand + 2
        );
    }

    /// Ruling 2021-04-16: when every target of the third mode is illegal on
    /// resolution, the whole spell does nothing, including its other mode.
    #[test]
    fn it_does_nothing_when_the_damage_and_life_targets_are_both_illegal() {
        use managym::state::game_object::{PlayerId, Target};
        let mut s = five_color_setup(&["Lorehold Command", "Teferi's Protection"]);
        let protection =
            crate::support::game::force_new_card_in_hand(&mut s, 1, "Teferi's Protection");
        cast(&mut s, "Lorehold Command");
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 2);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        spend_colorless(&mut s);
        let mut legal = s.clone();
        settle(&mut legal);
        assert_eq!(
            legal.battlefield_permanents_named(0, "Spirit Token").len(),
            1
        );
        s.set_player_mana_pool(1, "2W");
        s.pass_priority();
        crate::support::play::cast_card(&mut s, protection);
        settle(&mut s);
        s.assert_life(1, 20);
        assert!(
            s.battlefield_permanents_named(0, "Spirit Token").is_empty(),
            "the whole spell is removed from the stack without effect"
        );
    }
}

mod rise_of_extus {
    use crate::support::{
        game::five_color_setup,
        inspect::zone_of,
        play::{cast, settle},
    };
    use managym::state::zone::ZoneType;

    #[test]
    fn exiles_the_target_creature() {
        let mut s = five_color_setup(&["Rise of Extus", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = crate::support::inspect::card_of(&s, ogre);
        cast(&mut s, "Rise of Extus");
        settle(&mut s);
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, card)),
            Some(ZoneType::Exile)
        );
    }

    /// Drive the cast to the point where Rise of Extus is on the stack, with
    /// the creature target and `graveyard_target` (if any) chosen.
    fn cast_targeting(
        s: &mut crate::support::game::Scenario,
        ogre: managym::state::game_object::PermanentId,
        graveyard_target: Option<managym::state::game_object::ObjectId>,
    ) {
        use crate::support::play::pass_until;
        use managym::{agent::action::ActionSpaceKind, state::game_object::Target};
        cast(s, "Rise of Extus");
        pass_until(s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        // With no instant or sorcery card in a graveyard there is nothing to ask.
        if let Some(card) = graveyard_target {
            pass_until(s, ActionSpaceKind::ChooseTarget);
            assert!(s.choose_target(Target::GraveyardCard(card)));
        }
        // Pay each hybrid {W/B} with the first offered color.
        while s.action_space().kind == ActionSpaceKind::Modal && s.action_space().focus.is_empty() {
            crate::support::play::choose_mode(s, 0);
        }
    }

    /// The optional second target takes instant and sorcery cards only.
    #[test]
    fn exiles_an_instant_from_a_graveyard_but_never_a_creature_card() {
        use crate::support::{game::plant_in_graveyard, play::pass_until};
        use managym::{agent::action::ActionSpaceKind, state::game_object::Target};
        let mut s =
            five_color_setup(&["Rise of Extus", "Gray Ogre", "Lightning Bolt", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let bolt = plant_in_graveyard(&mut s, 1, "Lightning Bolt");
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        cast(&mut s, "Rise of Extus");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(!s.choose_target(Target::GraveyardCard(giant)));
        assert!(s.choose_target(Target::GraveyardCard(bolt)));
        settle(&mut s);
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, bolt)),
            Some(ZoneType::Exile)
        );
        assert_eq!(zone_of(&s, giant), Some(ZoneType::Graveyard));
    }

    /// Learn follows the exiles: the Learn decision is offered.
    #[test]
    fn learns_after_exiling() {
        use crate::support::play::pass_until;
        use managym::agent::action::ActionSpaceKind;
        let mut s = five_color_setup(&["Rise of Extus", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast_targeting(&mut s, ogre, None);
        pass_until(&mut s, ActionSpaceKind::Learn);
    }

    /// With its only creature target gone and no graveyard target chosen, the
    /// spell has no legal target on resolution and does nothing, Learn included
    /// (CR 608.2b).
    #[test]
    fn fizzles_without_learning_when_the_creature_leaves() {
        use crate::support::{game::move_card, inspect::card_of};
        use managym::agent::action::ActionSpaceKind;
        let mut s = five_color_setup(&["Rise of Extus", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = card_of(&s, ogre);
        cast_targeting(&mut s, ogre, None);
        move_card(&mut s, card, ZoneType::Hand);
        for _ in 0..8 {
            assert_ne!(s.action_space().kind, ActionSpaceKind::Learn);
            if s.action_space().kind == ActionSpaceKind::Priority
                && s.game().state.stack_objects.is_empty()
            {
                break;
            }
            s.pass_priority();
        }
        assert!(s.game().state.stack_objects.is_empty());
    }
}

/// Witherbloom Apprentice drains one whenever its controller casts an instant
/// or sorcery, and not for a creature spell or the opponent's spell.
#[test]
fn witherbloom_apprentice_drains_on_your_instants_and_sorceries() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, resolve_everything, settle_targeting_opponent},
    };

    let mut s = five_color_setup(&["Witherbloom Apprentice", "Lightning Bolt", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Witherbloom Apprentice");
    cast(&mut s, "Gray Ogre");
    resolve_everything(&mut s);
    s.assert_life(0, 20);
    s.assert_life(1, 20);
    cast(&mut s, "Lightning Bolt");
    settle_targeting_opponent(&mut s);
    resolve_everything(&mut s);
    s.assert_life(0, 21);
    s.assert_life(1, 16);
}

mod baleful_mastery {
    use super::*;
    use crate::support::{
        game::{
            five_color_unfunded_setup, planeswalker_with_loyalty, plant_in_graveyard, player_effect,
        },
        inspect::{card_of, top_spell},
        play::{cast_card, pay_or_decline, pay_rest, resolve_top},
    };
    use managym::state::{
        ability::{Actor, PaymentCost},
        card::{AlternativeCost, StaticAbility},
        cost_modification::{CostModification, CostSubject},
        effect::{EffectDuration, Modification},
        mana::ManaCost,
        permission::PlayKeyword,
        player::ManaPayment,
    };

    const SPELL: &str = "Baleful Mastery";
    const WALKER: &str = "Jace, the Mind Sculptor";

    #[test]
    fn draw_depends_on_choice_even_at_equal_prices() {
        for mode in [ManaPayment::Auto, ManaPayment::Manual] {
            for (adjustment, pool, choice, paid, draw) in [
                (0, "3B", Some(false), 4, false),
                (0, "3B", Some(true), 2, true),
                (0, "1B", None, 2, true),
                (-2, "1B", Some(false), 2, false),
                (-2, "B", None, 1, true),
                (2, "3B", None, 4, true),
            ] {
                let mut s = five_color_unfunded_setup(&[SPELL, WALKER, "Gray Ogre"]);
                s.game_mut().mana_payment[0] = mode;
                let walker = planeswalker_with_loyalty(&mut s, WALKER, 3);
                let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
                let target = if draw { walker } else { ogre };
                let card = card_of(&s, target);
                if adjustment != 0 {
                    let spells = CostSubject::spells(Default::default());
                    let change = if adjustment > 0 {
                        CostModification::increase(spells, adjustment)
                    } else {
                        CostModification::reduce(spells, -adjustment)
                    };
                    player_effect(
                        &mut s,
                        0,
                        Modification::NextSpellCost(change.into()),
                        EffectDuration::EndOfTurn,
                    );
                }
                s.set_player_mana_pool(0, pool);
                cast(&mut s, SPELL);
                if let Some(yes) = choice {
                    pay_or_decline(&mut s, yes);
                }
                assert!(s.choose_target(Target::Permanent(target)));
                pay_rest(&mut s);
                let spell = top_spell(&s);
                assert_eq!(spell.spent.total(), paid);
                assert_eq!(
                    spell.spent.cast_keyword(),
                    draw.then_some(PlayKeyword::AlternativeCost)
                );
                assert!(!spell.announced_costs.was_kicked());
                assert_eq!(s.game().state[spell.object].mana_value_with_x(spell.x), 4);
                assert!(hand(&s, 1).is_empty());
                s.drain_events();
                settle(&mut s);
                assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
                assert_eq!(hand(&s, 1).len(), usize::from(draw));
                if draw {
                    use managym::flow::event::GameEvent;
                    let events = s.drain_events();
                    assert!(events
                        .iter()
                        .take_while(|e| !matches!(
                            e,
                            GameEvent::CardMoved {
                                to: ZoneType::Exile,
                                ..
                            }
                        ))
                        .any(|e| matches!(
                            e,
                            GameEvent::CardDrawn {
                                player: PlayerId(1),
                                ..
                            }
                        )));
                }
            }
        }
    }

    #[test]
    fn granted_alternative_stays_distinct_even_at_the_same_price() {
        for (price, pool, draw) in [
            ("{0}", "W", false),
            ("{1}{B}", "1B", false),
            ("{1}{B}", "1B", true),
        ] {
            let mut s = five_color_unfunded_setup(&[SPELL, "Gray Ogre"]);
            let source = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let object = card_of(&s, source);
            s.game_mut().state[object]
                .statics
                .push(StaticAbility::SpellsHaveAlternative {
                    who: Actor::You,
                    predicate: Default::default(),
                    cost: Box::new(AlternativeCost::Pay {
                        cast_with: None,
                        cost: PaymentCost::Mana(ManaCost::parse(price)).into(),
                        condition: None,
                    }),
                    origin: managym::state::cost_modification::CastOrigin::Any,
                    once_each_turn: false,
                });
            s.set_player_mana_pool(0, pool);
            cast(&mut s, SPELL);
            if price == "{1}{B}" {
                assert!(crate::support::inspect::offer_labels(&s)
                    .iter()
                    .any(|label| label == "Pay the printed alternative cost {1}{B}"));
                pay_or_decline(&mut s, draw);
            }
            assert!(s.choose_target(Target::Permanent(source)));
            pay_rest(&mut s);
            assert_eq!(
                top_spell(&s).spent.cast_keyword(),
                draw.then_some(PlayKeyword::AlternativeCost)
            );
            settle(&mut s);
            assert_eq!(hand(&s, 1).len(), usize::from(draw));
        }
    }

    #[test]
    fn free_and_flashback_casts_do_not_draw() {
        use managym::{
            flow::cast_permission::PlayGrant,
            state::permission::{PlayCost, PlayDuration, PlayTerms},
        };
        for flashback in [false, true] {
            let mut s = five_color_unfunded_setup(&[SPELL, "Gray Ogre"]);
            let target = s.force_permanent_on_battlefield(1, "Gray Ogre");
            s.set_player_mana_pool(0, "1B");
            if flashback {
                let card = plant_in_graveyard(&mut s, 0, SPELL);
                let mut grant = PlayGrant::new(
                    card,
                    PlayerId(0),
                    PlayDuration::ThisTurn,
                    PlayTerms {
                        cost: PlayCost::Mana(ManaCost::parse("{1}{B}")),
                        ..Default::default()
                    },
                );
                grant.keyword = Some(PlayKeyword::Flashback);
                s.game_mut().state.cast_permissions.grant(grant);
                cast_card(&mut s, card);
            } else {
                player_effect(
                    &mut s,
                    0,
                    Modification::NextSpellFree(Box::default()),
                    EffectDuration::EndOfTurn,
                );
                cast(&mut s, SPELL);
                assert!(s.take_action_by_type(ActionType::PayCost));
            }
            assert!(s.choose_target(Target::Permanent(target)));
            pay_rest(&mut s);
            assert_eq!(
                top_spell(&s).spent.cast_keyword(),
                flashback.then_some(PlayKeyword::Flashback)
            );
            assert_eq!(top_spell(&s).spent.total(), if flashback { 2 } else { 0 });
            settle(&mut s);
            assert!(hand(&s, 1).is_empty());
        }
    }

    #[test]
    fn copies_keep_the_choice_without_spending_mana() {
        for alternative in [true, false] {
            let mut s = five_color_setup(&[SPELL, "Teach by Example", "Gray Ogre", WALKER]);
            s.game_mut().mana_payment[0] = ManaPayment::Auto;
            let walker = planeswalker_with_loyalty(&mut s, WALKER, 3);
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
            cast(&mut s, "Teach by Example");
            settle(&mut s);
            s.set_player_mana_pool(0, "3B");
            cast(&mut s, SPELL);
            pay_or_decline(&mut s, alternative);
            assert!(s.choose_target(Target::Permanent(ogre)));
            resolve_top(&mut s);
            assert!(s.choose_target(Target::Permanent(walker)));
            let copy = top_spell(&s);
            assert_eq!(copy.spent.total(), 0);
            assert_eq!(
                copy.spent.cast_keyword(),
                alternative.then_some(PlayKeyword::AlternativeCost)
            );
            settle(&mut s);
            assert_eq!(hand(&s, 1).len(), if alternative { 2 } else { 0 });
        }
    }

    #[test]
    fn mastery_draw_ignores_hexproof_and_each_cast_chooses_its_own_cost() {
        let mut s = five_color_unfunded_setup(&[SPELL, "Crystal Barricade", "Gray Ogre"]);
        s.force_permanent_on_battlefield(1, "Crystal Barricade");
        let first = crate::support::game::force_new_card_in_hand(&mut s, 0, SPELL);
        let second = crate::support::game::force_new_card_in_hand(&mut s, 0, SPELL);
        let exile = |s: &mut Scenario, spell, alternative| {
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let target = card_of(s, ogre);
            s.set_player_mana_pool(0, "3B");
            cast_card(s, spell);
            pay_or_decline(s, alternative);
            assert!(s.choose_target(Target::Permanent(ogre)));
            pay_rest(s);
            settle(s);
            assert_eq!(zone_of(s, target), Some(ZoneType::Exile));
            assert_eq!(hand(s, 1).len(), 1);
        };
        exile(&mut s, first, true);
        exile(&mut s, second, false);
        let returned = move_card(&mut s, first, ZoneType::Hand);
        exile(&mut s, returned, false);
    }

    #[test]
    fn illegal_target_stops_the_draw_and_recasting_starts_fresh() {
        let mut s = five_color_unfunded_setup(&[SPELL, "Gray Ogre", WALKER]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let walker = planeswalker_with_loyalty(&mut s, WALKER, 3);
        let creature = card_of(&s, ogre);
        s.set_player_mana_pool(0, "1B");
        let spell = cast(&mut s, SPELL);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_rest(&mut s);
        assert_eq!(
            top_spell(&s).spent.cast_keyword(),
            Some(PlayKeyword::AlternativeCost)
        );
        move_card(&mut s, creature, ZoneType::Hand);
        settle(&mut s);
        assert_eq!(zone_of(&s, spell), Some(ZoneType::Graveyard));
        assert_eq!(hand(&s, 1).len(), 1);

        let returned = move_card(&mut s, spell, ZoneType::Hand);
        s.set_player_mana_pool(0, "3B");
        cast_card(&mut s, returned);
        assert!(s.take_action_by_type(ActionType::DeclineChoice));
        assert!(s.choose_target(Target::Permanent(walker)));
        pay_rest(&mut s);
        assert_eq!(top_spell(&s).spent.cast_keyword(), None);
        settle(&mut s);
        assert_eq!(hand(&s, 1).len(), 1);
    }
}

mod witherbloom_command {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, choose_mode, pay_rest, resolve_top},
    };
    use managym::state::game_object::PlayerId;

    /// Modes 3 and 4 together: -3/-1 kills a 3/1-or-smaller creature and the
    /// drain resolves in printed order (CR 700.2d).
    #[test]
    fn drains_two_and_shrinks_a_creature() {
        let mut s = five_color_setup(&["Witherbloom Command", "Savannah Lions"]);
        let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
        let lions_card = crate::support::inspect::card_of(&s, lions);
        let spell = force_new_card_in_hand(&mut s, 0, "Witherbloom Command");
        cast_card(&mut s, spell);
        choose_mode(&mut s, 2);
        choose_mode(&mut s, 3);
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(lions)));
        assert!(s.choose_target(managym::state::game_object::Target::Player(PlayerId(1))));
        pay_rest(&mut s);
        resolve_top(&mut s);
        s.assert_life(1, 18);
        s.assert_life(0, 22);
        assert_eq!(
            crate::support::inspect::zone_of(&s, lions_card),
            Some(managym::state::zone::ZoneType::Graveyard)
        );
    }

    fn cast_with_modes(s: &mut crate::support::game::Scenario, modes: [usize; 2]) {
        let spell = force_new_card_in_hand(s, 0, "Witherbloom Command");
        cast_card(s, spell);
        choose_mode(s, modes[0]);
        choose_mode(s, modes[1]);
    }

    /// CR 608.2b: if every target is illegal on resolution, nothing happens.
    #[test]
    fn does_nothing_when_all_targets_are_illegal() {
        use crate::support::{game::move_card, inspect::card_of};
        use managym::state::{game_object::Target, zone::ZoneType};
        let mut s = five_color_setup(&["Witherbloom Command", "Sol Ring", "Savannah Lions"]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
        let (ring_card, lions_card) = (card_of(&s, ring), card_of(&s, lions));
        cast_with_modes(&mut s, [1, 2]);
        assert!(s.choose_target(Target::Permanent(ring)));
        assert!(s.choose_target(Target::Permanent(lions)));
        pay_rest(&mut s);
        move_card(&mut s, ring_card, ZoneType::Hand);
        move_card(&mut s, lions_card, ZoneType::Hand);
        resolve_top(&mut s);
        s.assert_life(0, 20);
        s.assert_life(1, 20);
    }

    /// CR 608.2b: one legal target is enough; the spell does what it can.
    #[test]
    fn resolves_for_the_targets_that_are_still_legal() {
        use crate::support::{game::move_card, inspect::card_of};
        use managym::state::{game_object::Target, zone::ZoneType};
        let mut s = five_color_setup(&["Witherbloom Command", "Savannah Lions"]);
        let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
        let lions_card = card_of(&s, lions);
        cast_with_modes(&mut s, [2, 3]);
        assert!(s.choose_target(Target::Permanent(lions)));
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pay_rest(&mut s);
        move_card(&mut s, lions_card, ZoneType::Hand);
        resolve_top(&mut s);
        s.assert_life(1, 18);
        s.assert_life(0, 22);
    }

    /// Targeting yourself with the mill mode lets the land you return be one
    /// just milled.
    #[test]
    fn returns_a_land_it_just_milled() {
        use crate::support::{game::pin_library_top, inspect::zone_of, play::select_card};
        use managym::state::{game_object::Target, zone::ZoneType};
        let mut s = five_color_setup(&["Witherbloom Command", "Forest"]);
        let milled = pin_library_top(&mut s, 0, &["Forest", "Forest", "Forest"]);
        cast_with_modes(&mut s, [0, 3]);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pay_rest(&mut s);
        resolve_top(&mut s);
        let land = crate::support::inspect::now(&s, milled[0]);
        select_card(&mut s, land);
        assert_eq!(zone_of(&s, land), Some(ZoneType::Hand));
    }
}

mod sedgemoor_witch {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, settle},
    };
    use managym::state::player::ManaPayment;

    #[test]
    fn magecraft_makes_a_pest_for_each_instant_or_sorcery_cast_only() {
        let mut s = five_color_setup(&["Sedgemoor Witch", "Lightning Bolt", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.force_permanent_on_battlefield(0, "Sedgemoor Witch");
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        cast_card(&mut s, ogre);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Pest Token").is_empty());
        let spell = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, spell);
        assert!(s.choose_target(managym::state::game_object::Target::Player(
            managym::state::game_object::PlayerId(1)
        )));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Pest Token").len(), 1);
    }

    #[test]
    fn a_pest_gains_one_life_when_it_dies() {
        let mut s = five_color_setup(&["Sedgemoor Witch", "Lightning Bolt"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.force_permanent_on_battlefield(0, "Sedgemoor Witch");
        let spell = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, spell);
        assert!(s.choose_target(managym::state::game_object::Target::Player(
            managym::state::game_object::PlayerId(1)
        )));
        settle(&mut s);
        let pest = s.battlefield_permanents_named(0, "Pest Token")[0];
        crate::support::play::bolt(&mut s, pest);
        settle(&mut s);
        s.assert_life(0, 21);
    }
}

mod leonin_lightscribe {
    use crate::support::{
        game::five_color_setup,
        inspect::permanent_named,
        play::{cast, pay_rest, resolve_top, settle},
    };
    use managym::state::game_object::PermanentId;

    fn pt(s: &crate::support::game::Scenario, id: PermanentId) -> (i32, i32) {
        s.game().characteristics(id).pt()
    }

    /// Casting a sorcery pumps every creature the controller has, and only
    /// until end of turn; the opponent's creatures are untouched.
    #[test]
    fn instant_or_sorcery_pumps_only_my_creatures() {
        let mut s = five_color_setup(&["Leonin Lightscribe", "Hill Giant", "Divination"]);
        let lightscribe = s.force_permanent_on_battlefield(0, "Leonin Lightscribe");
        let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
        let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
        cast(&mut s, "Divination");
        pay_rest(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(pt(&s, lightscribe), (3, 3));
        assert_eq!(pt(&s, mine), (4, 4));
        assert_eq!(pt(&s, theirs), (3, 3));
    }

    /// A creature spell is neither an instant nor a sorcery.
    #[test]
    fn creature_spells_do_not_trigger_magecraft() {
        let mut s = five_color_setup(&["Leonin Lightscribe", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Leonin Lightscribe");
        cast(&mut s, "Gray Ogre");
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(pt(&s, permanent_named(&s, "Leonin Lightscribe")), (2, 2));
    }
}

mod quandrix_apprentice {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::{hand, zone_of},
        play::{cast, pay_rest, resolve_top, select_card, settle},
    };
    use managym::state::zone::ZoneType;

    /// Take the land from among the top three; the rest go to the bottom.
    #[test]
    fn takes_the_land_and_bottoms_the_rest() {
        let mut s = five_color_setup(&[
            "Quandrix Apprentice",
            "Divination",
            "Gray Ogre",
            "Forest",
            "Sol Ring",
        ]);
        s.force_permanent_on_battlefield(0, "Quandrix Apprentice");
        let top = pin_top(&mut s, &["Gray Ogre", "Forest", "Sol Ring"]);
        cast(&mut s, "Divination");
        pay_rest(&mut s);
        resolve_top(&mut s);
        select_card(&mut s, top[1]);
        settle(&mut s);
        assert!(hand(&s, 0).contains(&crate::support::inspect::now(&s, top[1])));
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, top[0])),
            Some(ZoneType::Library)
        );
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, top[2])),
            Some(ZoneType::Library)
        );
    }
}

mod quandrix_command {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, move_card, plant_in_graveyard, Scenario},
        inspect::{card_of, library, now, offered_targets, zone_of},
        play::{cast_card, choose_mode, pay_rest, resolve_top, settle},
    };
    use managym::{
        agent::observation::Observation,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    fn cast_with_modes(s: &mut Scenario, modes: [usize; 2]) {
        let spell = force_new_card_in_hand(s, 0, "Quandrix Command");
        cast_card(s, spell);
        choose_mode(s, modes[0]);
        choose_mode(s, modes[1]);
    }

    /// CR 700.2, 115.1: the shuffle mode's graveyard clause follows the bounce
    /// mode's target but still belongs to the player chosen in its own mode.
    #[test]
    fn bounces_a_creature_and_offers_only_the_chosen_players_graveyard() {
        let mut s = five_color_setup(&["Quandrix Command", "Savannah Lions", "Island", "Plains"]);
        let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
        let lions_card = card_of(&s, lions);
        let ours = plant_in_graveyard(&mut s, 0, "Island");
        let theirs = plant_in_graveyard(&mut s, 1, "Plains");
        let before = library(&s, 1);
        cast_with_modes(&mut s, [0, 3]);
        assert!(s.choose_target(Target::Permanent(lions)));
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        assert!(!offered_targets(&s).contains(&Target::GraveyardCard(ours)));
        assert!(s.choose_target(Target::GraveyardCard(theirs)));
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, lions_card), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, theirs), Some(ZoneType::Library));
        assert_eq!(library(&s, 1).len(), before.len() + 1);
        assert_eq!(zone_of(&s, ours), Some(ZoneType::Graveyard));
    }

    /// Mode 3 + 4: the counters land on the creature, not the player, and the
    /// graveyard cards go to the library of the player named by mode 4.
    #[test]
    fn puts_counters_and_shuffles_graveyard_cards() {
        let mut s = five_color_setup(&["Quandrix Command", "Savannah Lions", "Plains"]);
        let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
        let theirs = plant_in_graveyard(&mut s, 1, "Plains");
        cast_with_modes(&mut s, [2, 3]);
        assert!(s.choose_target(Target::Permanent(lions)));
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        assert!(s.choose_target(Target::GraveyardCard(theirs)));
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert_eq!(crate::support::inspect::counters(&s, lions), 2);
        assert_eq!(zone_of(&s, theirs), Some(ZoneType::Library));
    }

    /// CR 701.24d, ruling: the target player shuffles even when every
    /// targeted graveyard card became illegal.
    #[test]
    fn shuffles_the_player_when_every_graveyard_target_is_gone() {
        let mut s = five_color_setup(&["Quandrix Command", "Savannah Lions", "Plains"]);
        let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
        let theirs = plant_in_graveyard(&mut s, 1, "Plains");
        let before = library(&s, 1);
        cast_with_modes(&mut s, [2, 3]);
        assert!(s.choose_target(Target::Permanent(lions)));
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        assert!(s.choose_target(Target::GraveyardCard(theirs)));
        pay_rest(&mut s);
        move_card(&mut s, theirs, ZoneType::Exile);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(crate::support::inspect::counters(&s, lions), 2);
        assert_eq!(library(&s, 1).len(), before.len());
        assert_ne!(library(&s, 1), before);
    }

    /// CR 700.2: each chosen mode numbers its own clauses, so the stack text
    /// reads the shuffle mode's player and cards as clauses 1 and 2.
    #[test]
    fn the_stack_text_numbers_each_modes_clauses_from_one() {
        let mut s = five_color_setup(&["Quandrix Command", "Savannah Lions", "Plains"]);
        let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
        let theirs = plant_in_graveyard(&mut s, 1, "Plains");
        cast_with_modes(&mut s, [0, 3]);
        assert!(s.choose_target(Target::Permanent(lions)));
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        assert!(s.choose_target(Target::GraveyardCard(theirs)));
        pay_rest(&mut s);
        let observation = Observation::for_player(s.game(), PlayerId(0));
        let text = observation.stack_objects[0].description.as_deref().unwrap();
        assert!(text.contains("the targets of clause 2"), "{text}");
        assert!(!text.contains("clause 3"), "{text}");
        assert!(text.contains("clause 1"), "{text}");
    }

    /// CR 608.2b, ruling: with every target illegal the spell is countered on
    /// resolution and none of its modes happens.
    #[test]
    fn fizzles_when_every_target_of_both_modes_is_gone() {
        let mut s = five_color_setup(&["Quandrix Command", "Savannah Lions", "Plains"]);
        let theirs_lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
        let theirs_card = card_of(&s, theirs_lions);
        let ours = s.force_permanent_on_battlefield(0, "Savannah Lions");
        let ours_card = card_of(&s, ours);
        cast_with_modes(&mut s, [0, 2]);
        assert!(s.choose_target(Target::Permanent(theirs_lions)));
        assert!(s.choose_target(Target::Permanent(ours)));
        pay_rest(&mut s);
        move_card(&mut s, theirs_card, ZoneType::Exile);
        move_card(&mut s, ours_card, ZoneType::Exile);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, theirs_card), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, ours_card), Some(ZoneType::Exile));
    }

    /// Mode 2 counters only an artifact or enchantment spell, and a 0-card
    /// shuffle mode still shuffles its target player.
    #[test]
    fn counters_an_artifact_spell_but_never_offers_a_creature_spell() {
        let mut s = five_color_setup(&["Quandrix Command", "Brineborn Cutthroat", "Sol Ring"]);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
        s.set_player_mana_pool(0, "WWWGGUU");
        let ring = force_new_card_in_hand(&mut s, 0, "Sol Ring");
        cast_card(&mut s, ring);
        pay_rest(&mut s);
        let cutthroat = force_new_card_in_hand(&mut s, 0, "Brineborn Cutthroat");
        cast_card(&mut s, cutthroat);
        pay_rest(&mut s);
        let before = library(&s, 1);
        cast_with_modes(&mut s, [1, 3]);
        let target = Target::StackSpell(now(&s, ring));
        assert!(!offered_targets(&s).contains(&Target::StackSpell(now(&s, cutthroat))));
        assert!(s.choose_target(target));
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, ring), Some(ZoneType::Graveyard));
        assert_eq!(library(&s, 1).len(), before.len());
    }

    /// CR 608.2b: when the creature target is illegal the other mode still
    /// resolves for its legal targets.
    #[test]
    fn the_shuffle_still_resolves_when_the_creature_target_is_gone() {
        let mut s = five_color_setup(&["Quandrix Command", "Savannah Lions", "Plains"]);
        let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
        let lions_card = card_of(&s, lions);
        let theirs = plant_in_graveyard(&mut s, 1, "Plains");
        cast_with_modes(&mut s, [0, 3]);
        assert!(s.choose_target(Target::Permanent(lions)));
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        assert!(s.choose_target(Target::GraveyardCard(theirs)));
        pay_rest(&mut s);
        move_card(&mut s, lions_card, ZoneType::Exile);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, theirs), Some(ZoneType::Library));
        assert_eq!(zone_of(&s, lions_card), Some(ZoneType::Exile));
    }
}

mod quandrix_cultivator {
    use crate::support::{
        game::{enter_battlefield, five_color_setup},
        inspect::{library_card, offered_cards, permanent_of, tapped},
        play::{choose_mode, pass_until, select_card, settle},
    };
    use managym::agent::action::ActionSpaceKind;

    /// The search offers basic Forests and Islands only, and the land enters untapped.
    #[test]
    fn fetches_a_basic_forest_or_island_untapped() {
        let mut s = five_color_setup(&["Quandrix Cultivator", "Forest", "Island", "Plains"]);
        enter_battlefield(&mut s, "Quandrix Cultivator");
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 0);
        let (forest, island, plains) = (
            library_card(&s, 0, "Forest"),
            library_card(&s, 0, "Island"),
            library_card(&s, 0, "Plains"),
        );
        let offered = offered_cards(&s);
        assert!(offered.contains(&forest) && offered.contains(&island));
        assert!(!offered.contains(&plains));
        select_card(&mut s, island);
        settle(&mut s);
        let land = permanent_of(&s, crate::support::inspect::now(&s, island)).expect("fetched");
        assert!(!tapped(&s, land));
    }
}

mod killian_ink_duelist {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        play::castable_with_pool,
    };
    use managym::state::game_object::Target;

    const KILLIAN: &str = "Killian, Ink Duelist";

    #[test]
    fn spells_that_target_a_creature_cost_two_less() {
        for (killian, pacifism_with_w, divination_with_u) in
            [(false, false, false), (true, true, false)]
        {
            let mut s = five_color_setup(&[KILLIAN, "Pacifism", "Divination", "Gray Ogre"]);
            s.force_permanent_on_battlefield(1, "Gray Ogre");
            if killian {
                s.force_permanent_on_battlefield(0, KILLIAN);
            }
            let pacifism = move_to_hand(&mut s, "Pacifism");
            let divination = move_to_hand(&mut s, "Divination");
            assert_eq!(
                castable_with_pool(&mut s, "W", pacifism),
                pacifism_with_w,
                "killian={killian}"
            );
            assert_eq!(
                castable_with_pool(&mut s, "U", divination),
                divination_with_u,
                "killian={killian}: a spell without a creature target is not reduced"
            );
        }
    }

    #[test]
    fn the_reduction_never_removes_a_colored_requirement() {
        let mut s = five_color_setup(&[KILLIAN, "Pacifism", "Gray Ogre"]);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(0, KILLIAN);
        let pacifism = move_to_hand(&mut s, "Pacifism");
        assert!(!castable_with_pool(&mut s, "2", pacifism));
    }

    #[test]
    fn the_reduction_applies_to_the_alternative_cost() {
        for (killian, castable) in [(false, false), (true, true)] {
            let mut s = five_color_setup(&[KILLIAN, "Baleful Mastery", "Gray Ogre"]);
            s.force_permanent_on_battlefield(1, "Gray Ogre");
            if killian {
                s.force_permanent_on_battlefield(0, KILLIAN);
            }
            let mastery = move_to_hand(&mut s, "Baleful Mastery");
            assert_eq!(
                castable_with_pool(&mut s, "B", mastery),
                castable,
                "killian={killian}"
            );
        }
    }

    #[test]
    fn cost_increases_apply_before_the_reduction() {
        let mut s = five_color_setup(&[
            KILLIAN,
            "Pacifism",
            "Gray Ogre",
            "Thalia, Guardian of Thraben",
        ]);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(0, KILLIAN);
        s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
        let pacifism = move_to_hand(&mut s, "Pacifism");
        // {1}{W} + {1} (Thalia) - {2} (Killian) = {W}; reducing first would leave {1}{W}.
        assert!(castable_with_pool(&mut s, "W", pacifism));
    }

    /// An any-target spell is reduced by a creature target only: `{R}` pays
    /// for Lightning Strike under Killian, `{1}{R}` is needed without, and
    /// the reduced cast offers creature targets while a player target would
    /// not have been reduced.
    #[test]
    fn an_any_target_spell_is_reduced_when_it_can_target_a_creature() {
        use crate::support::{inspect::offered_targets, play::cast_card};
        for (killian, with_r) in [(false, false), (true, true)] {
            let mut s = five_color_setup(&[KILLIAN, "Lightning Strike", "Gray Ogre"]);
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
            if killian {
                s.force_permanent_on_battlefield(0, KILLIAN);
            }
            let strike = move_to_hand(&mut s, "Lightning Strike");
            assert_eq!(castable_with_pool(&mut s, "R", strike), with_r);
            assert!(castable_with_pool(&mut s, "RR", strike));
            if killian {
                s.set_player_mana_pool(0, "R");
                cast_card(&mut s, strike);
                let targets = offered_targets(&s);
                assert!(targets.contains(&Target::Permanent(ogre)));
                assert!(
                    targets.iter().all(|t| matches!(t, Target::Permanent(_))),
                    "only creature targets are offered at the reduced price: {targets:?}"
                );
            }
        }
    }

    /// Two creature targets reduce the cost by {2} once (the multi-target
    /// spell has {3} generic, so a doubled reduction would leave {W}).
    #[test]
    fn two_creature_targets_reduce_the_cost_by_only_two() {
        use crate::support::play::{cast_card, settle};
        let mut s = five_color_setup(&[KILLIAN, "Morningtide's Light", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, KILLIAN);
        let first = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let second = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let light = move_to_hand(&mut s, "Morningtide's Light");
        assert!(castable_with_pool(&mut s, "1W", light));
        assert!(!castable_with_pool(&mut s, "W", light));
        s.set_player_mana_pool(0, "1W");
        cast_card(&mut s, light);
        assert!(s.choose_target(Target::Permanent(first)));
        assert!(s.choose_target(Target::Permanent(second)));
        settle(&mut s);
        assert_eq!(
            s.game().state.players[0].mana_pool.total(),
            0,
            "both targets together cost {{1}}{{W}}, not {{W}}"
        );
    }
}

mod blade_historian {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{card_of, keywords},
        play::attack_with,
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, zone::ZoneType},
    };

    /// Only attacking creatures you control have double strike; it ends
    /// with the Historian.
    #[test]
    fn attacking_creatures_you_control_have_double_strike() {
        let mut s = five_color_setup(&["Blade Historian", "Hill Giant", "Gray Ogre"]);
        let historian = s.force_permanent_on_battlefield(0, "Blade Historian");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        for p in [historian, giant, ogre] {
            clear_summoning_sickness(&mut s, p);
        }
        assert!(!keywords(&s, giant).has(Keyword::DoubleStrike));
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, giant);
        assert!(keywords(&s, giant).has(Keyword::DoubleStrike));
        assert!(
            !keywords(&s, ogre).has(Keyword::DoubleStrike),
            "not attacking"
        );
        assert!(!keywords(&s, historian).has(Keyword::DoubleStrike));
        let card = card_of(&s, historian);
        crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
        assert!(!keywords(&s, giant).has(Keyword::DoubleStrike));
    }

    /// CR 506.4: a blocking creature is "in combat" but not "attacking", so
    /// it does not gain double strike.
    #[test]
    fn blocking_creatures_you_control_do_not_have_double_strike() {
        let mut s = five_color_setup(&["Blade Historian", "Gray Ogre", "Hill Giant"]);
        let historian = s.force_permanent_on_battlefield(0, "Blade Historian");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        for p in [historian, ogre, giant] {
            clear_summoning_sickness(&mut s, p);
        }
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        attack_with(&mut s, giant);
        s.advance_to_active_step(1, StepKind::DeclareBlockers);
        s.declare_block();
        assert!(
            !keywords(&s, ogre).has(Keyword::DoubleStrike),
            "blocking is not attacking"
        );
        assert!(!keywords(&s, giant).has(Keyword::DoubleStrike));
    }

    /// CR 510.4: an attacker that already dealt first-strike damage and then
    /// loses double strike deals no regular combat damage.
    #[test]
    fn leaving_after_first_strike_damage_means_no_regular_damage() {
        let mut s = five_color_setup(&["Blade Historian", "Hill Giant"]);
        let historian = s.force_permanent_on_battlefield(0, "Blade Historian");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        for p in [historian, giant] {
            clear_summoning_sickness(&mut s, p);
        }
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, giant);
        s.advance_to_active_step(0, StepKind::CombatDamage);
        assert_eq!(s.life(1), 17, "first-strike damage dealt");
        let card = card_of(&s, historian);
        crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
        s.advance_to_step(StepKind::EndOfCombat);
        assert_eq!(
            s.life(1),
            17,
            "no regular damage after losing double strike"
        );
    }
}

mod bookwurm {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard, shorten_library},
        inspect::{library, now, zone_of},
        play::{activate_card, enter_and_settle, settle},
    };
    use managym::state::zone::ZoneType;

    /// Entering gains 3 life and draws a card.
    #[test]
    fn entering_gains_three_and_draws_one() {
        let mut s = five_color_setup(&["Bookwurm"]);
        let hand = s.zone_size(0, ZoneType::Hand);
        enter_and_settle(&mut s, "Bookwurm");
        assert_eq!(s.life(0), 23);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    /// From the graveyard it goes third from the top of the library.
    #[test]
    fn graveyard_ability_puts_it_third_from_the_top() {
        let mut s = five_color_setup(&["Bookwurm"]);
        let wurm = plant_in_graveyard(&mut s, 0, "Bookwurm");
        s.set_player_mana_pool(0, "2G");
        activate_card(&mut s, wurm, 0);
        settle(&mut s);
        let wurm = now(&s, wurm);
        let lib = library(&s, 0);
        assert_eq!(lib.iter().position(|o| *o == wurm), Some(lib.len() - 3));
    }

    /// 2021-04-16: if it is removed from the graveyard in response, it is
    /// not put into the library.
    #[test]
    fn removed_in_response_is_not_put_into_the_library() {
        let mut s = five_color_setup(&["Bookwurm"]);
        let wurm = plant_in_graveyard(&mut s, 0, "Bookwurm");
        s.set_player_mana_pool(0, "2G");
        activate_card(&mut s, wurm, 0);
        let exiled = crate::support::game::move_card(&mut s, wurm, ZoneType::Exile);
        settle(&mut s);
        assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
        assert!(!library(&s, 0).contains(&now(&s, exiled)));
    }

    /// With fewer than two cards in the library it goes on the bottom.
    #[test]
    fn a_short_library_takes_it_on_the_bottom() {
        let mut s = five_color_setup(&["Bookwurm"]);
        let wurm = plant_in_graveyard(&mut s, 0, "Bookwurm");
        shorten_library(&mut s, 0, 1);
        s.set_player_mana_pool(0, "2G");
        activate_card(&mut s, wurm, 0);
        settle(&mut s);
        let wurm = now(&s, wurm);
        assert_eq!(zone_of(&s, wurm), Some(ZoneType::Library));
        assert_eq!(library(&s, 0).first(), Some(&wurm), "bottom of the library");
    }
}

mod dragonsguard_elite {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, set_counters},
        inspect::{counters_of, permanent_named},
        play::{activate, bolt, enter_and_settle, settle},
    };
    use managym::state::permanent::CounterKind;

    /// Magecraft: casting an instant puts a +1/+1 counter on it.
    #[test]
    fn casting_an_instant_adds_a_counter() {
        let mut s = five_color_setup(&["Dragonsguard Elite", "Hill Giant", "Lightning Bolt"]);
        let elite = s.force_permanent_on_battlefield(0, "Dragonsguard Elite");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        bolt(&mut s, giant);
        settle(&mut s);
        assert_eq!(counters_of(&s, elite, CounterKind::PlusOnePlusOne), 1);
    }

    /// Casting a creature spell is not an instant or sorcery.
    #[test]
    fn a_creature_spell_adds_nothing() {
        let mut s = five_color_setup(&["Dragonsguard Elite", "Hill Giant"]);
        let elite = s.force_permanent_on_battlefield(0, "Dragonsguard Elite");
        enter_and_settle(&mut s, "Hill Giant");
        assert_eq!(counters_of(&s, elite, CounterKind::PlusOnePlusOne), 0);
        let _ = permanent_named(&s, "Hill Giant");
    }

    /// {4}{G}{G} doubles the +1/+1 counters; with none it adds none.
    #[test]
    fn doubling_doubles_the_counters() {
        let mut s = five_color_setup(&["Dragonsguard Elite"]);
        let elite = s.force_permanent_on_battlefield(0, "Dragonsguard Elite");
        clear_summoning_sickness(&mut s, elite);
        s.set_player_mana_pool(0, "4GG");
        activate(&mut s, elite, 0);
        settle(&mut s);
        assert_eq!(counters_of(&s, elite, CounterKind::PlusOnePlusOne), 0);
        set_counters(&mut s, elite, CounterKind::PlusOnePlusOne, 3);
        s.set_player_mana_pool(0, "4GG");
        activate(&mut s, elite, 0);
        settle(&mut s);
        assert_eq!(counters_of(&s, elite, CounterKind::PlusOnePlusOne), 6);
    }
}

mod velomachus_lorehold {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, pin_top},
        inspect::{now, zone_of},
        play::{attack_with, choose, pass_until},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{game_object::PlayerId, zone::ZoneType},
    };

    /// Attacking looks at seven; only instants and sorceries with mana value
    /// at most Velomachus's power (5) are offered, and it is cast for free.
    #[test]
    fn attack_offers_only_cheap_instants_and_sorceries() {
        let mut s = five_color_setup(&[
            "Velomachus Lorehold",
            "Lightning Bolt",
            "Gray Ogre",
            "Forest",
        ]);
        let v = s.force_permanent_on_battlefield(0, "Velomachus Lorehold");
        clear_summoning_sickness(&mut s, v);
        let top = pin_top(&mut s, &["Gray Ogre", "Lightning Bolt", "Forest"]);
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, v);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let offered: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::SelectCard { object, .. } => Some(*object),
                _ => None,
            })
            .collect();
        let bolt = top[1];
        assert!(offered.contains(&bolt));
        assert!(!offered.contains(&top[0]), "creatures are not offered");
        assert!(!offered.contains(&top[2]), "lands are not offered");
        choose(
            &mut s,
            |a| matches!(a, Action::SelectCard { object, .. } if *object == bolt),
        );
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Stack));
    }

    /// Declining the cast puts every revealed card on the bottom, and none
    /// can be cast later.
    #[test]
    fn declining_puts_all_cards_on_the_bottom() {
        let mut s = five_color_setup(&[
            "Velomachus Lorehold",
            "Lightning Bolt",
            "Gray Ogre",
            "Forest",
        ]);
        let v = s.force_permanent_on_battlefield(0, "Velomachus Lorehold");
        clear_summoning_sickness(&mut s, v);
        let top = pin_top(&mut s, &["Gray Ogre", "Lightning Bolt", "Forest"]);
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, v);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        for o in &top {
            assert_eq!(zone_of(&s, *o), Some(ZoneType::Library));
        }
        let lib = s
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Library, PlayerId(0));
        let bottom: Vec<_> = lib.iter().take(7).copied().collect();
        for o in &top {
            assert!(
                bottom.contains(&now(&s, *o)),
                "revealed cards go to the bottom"
            );
        }
    }

    /// A free-cast `{X}` spell has X = 0 (ruling c53f4a43): Mind Twist makes
    /// the opponent discard nothing. Only the immediate cast is offered, so
    /// the revealed cards left on the stack/bottom are never castable later
    /// (ruling 7830308a).
    #[test]
    fn a_free_cast_x_spell_uses_zero_and_is_cast_immediately() {
        use crate::support::game::force_new_card_in_hand;
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&["Velomachus Lorehold", "Mind Twist", "Gray Ogre", "Forest"]);
        let v = s.force_permanent_on_battlefield(0, "Velomachus Lorehold");
        clear_summoning_sickness(&mut s, v);
        force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        let hand_before = s
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Hand, PlayerId(1))
            .len();
        let top = pin_top(&mut s, &["Gray Ogre", "Mind Twist", "Forest"]);
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, v);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let twist = top[1];
        choose(
            &mut s,
            |a| matches!(a, Action::SelectCard { object, .. } if *object == twist),
        );
        assert_eq!(zone_of(&s, twist), Some(ZoneType::Stack), "cast at once");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        crate::support::play::settle(&mut s);
        let hand_after = s
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Hand, PlayerId(1))
            .len();
        assert_eq!(hand_after, hand_before, "X was 0, nothing discarded");
        assert_eq!(zone_of(&s, now(&s, twist)), Some(ZoneType::Graveyard));
    }
}

#[test]
fn elite_spellbinder_tax_does_not_follow_the_cascade_hit() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, pin_library_top},
        play::{cast_card, castable, enter_until_target, select_card},
    };
    use managym::state::{game_object::Target, player::ManaPayment};
    let mut s =
        five_color_unfunded_setup(&["Elite Spellbinder", "Bloodbraid Elf", "Lightning Bolt"]);
    let elf = force_new_card_in_hand(&mut s, 1, "Bloodbraid Elf");
    enter_until_target(&mut s, "Elite Spellbinder");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, elf);
    settle(&mut s);
    assert_eq!(zone_of(&s, elf), Some(ZoneType::Exile));
    s.advance_to_active_step(1, StepKind::Main);
    let bolt = pin_library_top(&mut s, 1, &["Lightning Bolt"])[0];
    s.game_mut().mana_payment[1] = ManaPayment::Auto;
    let exiled = now(&s, elf);
    s.set_player_mana_pool(1, "3RG");
    assert!(!castable(&mut s, exiled));
    s.set_player_mana_pool(1, "4RG");
    cast_card(&mut s, exiled);
    assert_eq!(s.game().state.players[1].mana_pool.total(), 0);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    assert_eq!(s.life(0), 17);
    assert_eq!(zone_of(&s, elf), Some(ZoneType::Battlefield));
}

/// Prismari Command: choose two of four modes.
mod prismari_command {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, choose, pay_rest, settle},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::game_object::{PlayerId, Target};

    #[test]
    fn deals_two_damage_and_makes_a_treasure() {
        let mut s = five_color_setup(&["Prismari Command"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Prismari Command");
        cast_card(&mut s, spell);
        for wanted in [0usize, 2] {
            assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
            choose(
                &mut s,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == wanted),
            );
        }
        while s.action_space().kind == ActionSpaceKind::ChooseTarget {
            let who = if s.choose_target(Target::Player(PlayerId(1))) {
                1
            } else {
                0
            };
            let _ = who;
        }
        pay_rest(&mut s);
        settle(&mut s);
        s.assert_life(1, 18);
        assert_eq!(
            s.battlefield_permanents_named(1, "Treasure Token").len()
                + s.battlefield_permanents_named(0, "Treasure Token").len(),
            1
        );
    }

    fn illegal_target_setup() -> (
        crate::support::game::Scenario,
        managym::state::game_object::PermanentId,
        managym::state::game_object::PermanentId,
    ) {
        let mut s = five_color_setup(&["Prismari Command", "Sol Ring", "Savannah Lions"]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
        let spell = force_new_card_in_hand(&mut s, 0, "Prismari Command");
        cast_card(&mut s, spell);
        choose(
            &mut s,
            |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == 0),
        );
        choose(
            &mut s,
            |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == 3),
        );
        assert!(s.choose_target(Target::Permanent(lions)));
        assert!(s.choose_target(Target::Permanent(ring)));
        pay_rest(&mut s);
        (s, lions, ring)
    }

    /// Ruling 2021-04-16 (CR 608.2b): with every target illegal it does nothing.
    #[test]
    fn does_nothing_when_every_target_is_illegal() {
        use crate::support::{game::move_card, inspect::card_of, play::resolve_top};
        use managym::state::zone::ZoneType;
        let (mut s, lions, ring) = illegal_target_setup();
        let (lions_card, ring_card) = (card_of(&s, lions), card_of(&s, ring));
        move_card(&mut s, lions_card, ZoneType::Hand);
        move_card(&mut s, ring_card, ZoneType::Hand);
        resolve_top(&mut s);
        assert!(s.game().state.stack_objects.is_empty());
        s.assert_life(1, 20);
    }

    /// Ruling 2021-04-16: one legal target is enough; the rest still happens.
    #[test]
    fn resolves_for_the_target_that_is_still_legal() {
        use crate::support::{
            game::move_card,
            inspect::{card_of, zone_of},
            play::resolve_top,
        };
        use managym::state::zone::ZoneType;
        let (mut s, lions, ring) = illegal_target_setup();
        let (lions_card, ring_card) = (card_of(&s, lions), card_of(&s, ring));
        move_card(&mut s, lions_card, ZoneType::Hand);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, ring_card), Some(ZoneType::Graveyard));
    }
}

/// Vanishing Verse exiles monocolored permanents only.
#[test]
fn vanishing_verse_rejects_colorless_and_multicolored_permanents() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Vanishing Verse", "Gray Ogre", "Sol Ring", "Dryad Militant"]);
    let multicolored = s.force_permanent_on_battlefield(1, "Dryad Militant");
    let colorless = s.force_permanent_on_battlefield(1, "Sol Ring");
    let mono = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&s, mono);
    cast(&mut s, "Vanishing Verse");
    assert!(!s.choose_target(Target::Permanent(colorless)));
    assert!(!s.choose_target(Target::Permanent(multicolored)));
    assert!(s.choose_target(Target::Permanent(mono)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
}

#[test]
fn go_blank_discards_two_then_exiles_the_whole_graveyard() {
    use crate::support::{game::*, inspect::*, play::*};
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Go Blank", "Gray Ogre", "Wall of Stone", "Serra Angel"]);
    s.force_card_in_hand(1, "Gray Ogre");
    s.force_card_in_hand(1, "Wall of Stone");
    let old = plant_in_graveyard(&mut s, 1, "Serra Angel");
    cast(&mut s, "Go Blank");
    assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
    settle(&mut s);
    assert_eq!(zone_of(&s, old), Some(ZoneType::Exile));
}
