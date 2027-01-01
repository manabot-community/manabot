use super::*;
use crate::state::ability::Actor;
use crate::state::ability::TriggerCondition;
use crate::state::ability::TurnStep;
use crate::state::permission::{PlayDuration, PlayTerms};

use crate::state::ability::{PlayerQuantity, PlayerSelector};
use crate::state::zone::ZoneType;
use crate::{
    agent::action::Action,
    cards::{deck_admission::deck_definition, world_pool},
    flow::{
        cast_permission::FaceDownViewer,
        decision::{
            CastOffer, Decision, Frame, Leftover, OfferedCards, SelectionDomain, SelectionOrigin,
        },
        event::GameEvent,
        proposed_event::{EntryFace, EventBinding, ZoneEntry},
        scenario::exile_card,
        turn::{PhaseKind, PlayerControl},
    },
    state::{
        ability::{
            CastFrom, CastWindow, DelayedEvent, DelayedExpiry, DelayedFrequency, Effect,
            EffectValue, LibraryEnd, ObjectSelector, PlayerControlDuration,
        },
        binding::ZoneSelection,
        card::CardType,
        player::{DecklistDisclosure, GameSetup, PlayerConfig},
        predicate::CardPredicate,
    },
};

const VIEWER: PlayerId = PlayerId(0);
const OWNER: PlayerId = PlayerId(1);

fn counts(entries: &[(&str, usize)]) -> BTreeMap<String, usize> {
    entries
        .iter()
        .map(|&(name, count)| (name.into(), count))
        .collect()
}

fn game(main: &[(&str, usize)], sideboard: &[(&str, usize)]) -> Game {
    let mut setup = GameSetup::from(vec![
        PlayerConfig::new("viewer", counts(&[("Forest", 30)])),
        PlayerConfig::new("owner", counts(main)).with_sideboard(counts(sideboard)),
    ]);
    setup.decklists = DecklistDisclosure::Closed.into();
    let mut game = Game::new(setup, 7, false);
    game.keep_opening_hands();
    game
}

#[test]
fn invalid_viewer_cannot_project_a_board_or_read_knowledge() {
    let game = game(&[("Island", 30)], &[]);
    for viewer in [PlayerId(2), PlayerId(usize::MAX)] {
        assert!(game.view(viewer).is_err());
        assert!(game.try_decision_view(viewer).is_err());
        assert!(game.try_decision_context(viewer).is_err());
        assert!(
            matches!(game.capture_decision(viewer, 0), Err(crate::decision::SemanticError::ViewerOutOfBounds(index)) if index == viewer.0)
        );
        for frames in [false, true] {
            assert!(crate::policy_input::project_for_player(&game, viewer, 1, frames).is_err());
        }
        assert!(crate::agent::observation::Observation::try_for_player(&game, viewer).is_err());
    }
}

fn choose(game: &mut Game, matches: impl Fn(&Action) -> bool) {
    let index = game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .position(matches)
        .expect("the action is legal");
    game.step(index).unwrap();
}

fn main(game: &Game) -> BTreeMap<String, usize> {
    game.known_decklist(VIEWER).unwrap().known_main
}

#[test]
fn face_down_departure_to_hand_uses_the_owner_and_leaves_only_a_minimum() {
    let mut game = game(&[("Gray Ogre", 4), ("Island", 26)], &[]);
    game.scenario_clear_hand(OWNER);
    let backing = game
        .library_from_top(OWNER)
        .filter(|&object| game.state[object].name == "Gray Ogre")
        .max_by_key(|object| object.slot())
        .unwrap();
    // The viewer controls the manifest but loses permission to identify it
    // as a physical card when it goes back to the opponent's hand.
    let definition = game.state[backing].definition_id;
    let manifest = game.manifest(backing, VIEWER);
    let card = game.state.card_of(manifest).unwrap();
    game.take_observation_events();
    let arrival = game.move_object(manifest, ZoneType::Hand);
    let events = game.take_observation_events();
    assert!(matches!(
        events.as_slice(),
        [GameEvent::CardRevealed { owner: OWNER, definition: revealed },
         GameEvent::CardMoved { controller: VIEWER, object_id, .. }]
        if *revealed == definition && *object_id == arrival
    ));
    assert_eq!(game.view(VIEWER).unwrap().known_hand(OWNER)[&definition], 1);
    assert!(game.view(VIEWER).unwrap().known_hand(VIEWER).is_empty());
    assert_eq!(main(&game), counts(&[("Gray Ogre", 1)]));
    assert!(game.view_for_seat(VIEWER).opponent_hand().is_empty());

    game.state.disclosure = DecklistDisclosure::Open;
    game.scenario_refresh_priority().unwrap();
    game.determinize(VIEWER, 31).unwrap();
    assert!(game.hand_knowledge_holds(OWNER));
    assert_eq!(
        game.state.zones.zone_of(game.state.object_of(card)),
        Some(ZoneType::Library)
    );
}

#[test]
fn pile_choices_expose_the_whole_prefix_only_to_permitted_viewers() {
    for public in [false, true] {
        let mut game = game(&[("Island", 30)], &[]);
        let looked: Vec<_> = game.library_from_top(OWNER).take(3).collect();
        let face_up = vec![looked[0]];
        game.suspend_rule_decision(Decision::ChoosePile {
            player: VIEWER,
            owner: OWNER,
            looked: looked.clone(),
            face_up: face_up.clone(),
            public,
            outcome: Default::default(),
        });
        let mut prefix = looked;
        prefix.sort_unstable();
        assert_eq!(game.view_for_seat(OWNER).library(OWNER), prefix);
        let expected = if public { prefix } else { face_up };
        assert_eq!(game.view_for_seat(VIEWER).library(OWNER), expected);
    }
}

#[test]
fn known_decklist_keeps_reveal_distinct_from_another_copy_at_a_known_rank() {
    let mut game = game(&[("Island", 30)], &[]);
    let top = game.reveal_library_top(OWNER).unwrap();
    game.remember_decklist(OWNER, &[top]);
    assert_eq!(main(&game), counts(&[("Island", 1)]));

    let second = game.library_from_top(OWNER).nth(1).unwrap();
    game.remember_decklist(OWNER, &[second]);
    assert_eq!(main(&game), counts(&[("Island", 2)]));
}

#[test]
fn face_down_departure_to_library_keeps_the_placed_rank() {
    let mut root = game(&[("Island", 30)], &[]);
    let card = root.library_from_top(OWNER).next().unwrap();
    let definition = root.state[card].definition_id;
    let manifest = root.manifest(card, OWNER);
    root.take_observation_events();
    let bottom = root.library_from_top(OWNER).count();
    for (end, rank) in [
        (LibraryEnd::Top, 0),
        (LibraryEnd::Bottom, bottom),
        (LibraryEnd::FromTop(3), 2),
    ] {
        let mut game = root.clone();
        let proposal = game.zone_move_proposal(
            manifest,
            ZoneType::Library,
            ZoneEntry {
                library_end: Some(end),
                ..Default::default()
            },
        );
        assert!(game.apply_immediate_event(proposal).unwrap());
        for viewer in [OWNER, VIEWER] {
            assert_eq!(
                game.view_for_seat(viewer).library_facts(OWNER),
                BTreeMap::from([(rank, definition)])
            );
        }
        assert!(matches!(
            game.take_observation_events().as_slice(),
            [GameEvent::CardRevealed { owner: OWNER, definition: shown },
             GameEvent::CardMoved { to: ZoneType::Library, .. }] if *shown == definition
        ));
    }
}

#[test]
fn face_down_departure_to_graveyard_uses_the_replaced_destination() {
    use crate::state::card::{GraveyardMover, ReplacementEffect, ReplacementZone};

    for redirect in [
        None,
        Some(ReplacementZone::Exile),
        Some(ReplacementZone::OwnerLibrary {
            end: Some(LibraryEnd::Bottom),
            reveal: false,
        }),
        Some(ReplacementZone::OwnerLibrary {
            end: None,
            reveal: false,
        }),
        Some(ReplacementZone::OwnerLibrary {
            end: None,
            reveal: true,
        }),
    ] {
        let mut game = game(&[("Island", 30)], &[]);
        if let Some(to) = redirect {
            let emblem = game.create_emblem("emblem.chandra_torch_of_defiance", VIEWER);
            game.state[emblem].replacement_effects = vec![ReplacementEffect::GraveyardInstead {
                what: GraveyardMover::all_cards(CardPredicate::creature()),
                to,
                counter: None,
                linked: false,
            }];
        }
        let card = game.library_from_top(OWNER).next().unwrap();
        let definition = game.state[card].definition_id;
        let manifest = game.manifest(card, OWNER);
        game.take_observation_events();
        let arrival = game.move_object(manifest, ZoneType::Graveyard);
        let expected_zone = match redirect {
            None => ZoneType::Graveyard,
            Some(ReplacementZone::Exile) => ZoneType::Exile,
            Some(ReplacementZone::OwnerLibrary { .. }) => ZoneType::Library,
        };
        assert_eq!(
            game.state.zones.zone_of(arrival),
            Some(expected_zone),
            "{redirect:?}"
        );
        let events = game.take_observation_events();
        let reveals = events
            .iter()
            .filter_map(|event| match event {
                GameEvent::CardRevealed { owner, definition } => Some((*owner, *definition)),
                _ => None,
            })
            .collect::<Vec<_>>();
        if expected_zone == ZoneType::Library {
            assert_eq!(reveals, [(OWNER, definition)], "{redirect:?}");
        } else {
            assert!(reveals.is_empty(), "{redirect:?}");
            assert_eq!(game.state[arrival].definition_id, definition);
            assert!(events.iter().any(|event| matches!(event,
                GameEvent::CardMoved { object_id, face_down: false, .. } if *object_id == arrival
            )));
        }
        let facts = if matches!(
            redirect,
            Some(ReplacementZone::OwnerLibrary {
                end: Some(LibraryEnd::Bottom),
                ..
            })
        ) {
            BTreeMap::from([(game.library_from_top(OWNER).count() - 1, definition)])
        } else {
            BTreeMap::new()
        };
        assert_eq!(game.view_for_seat(VIEWER).library_facts(OWNER), facts);
        assert_eq!(game.view_for_seat(OWNER).library_facts(OWNER), facts);
        assert!(game.view(VIEWER).unwrap().known_hand(OWNER).is_empty());
        assert_eq!(main(&game), counts(&[("Island", 1)]));
    }
}

#[test]
fn simultaneous_face_down_departures_keep_copy_counts_after_order_or_visibility_is_lost() {
    use crate::agent::observation::{EventEntityKind, EventType, Observation};

    for (zone, count) in [
        (ZoneType::Exile, 1),
        (ZoneType::Exile, 2),
        (ZoneType::Library, 2),
    ] {
        let mut game = game(&[("Island", 30)], &[]);
        let cards: Vec<_> = game.library_from_top(OWNER).take(count).collect();
        let definition = game.state[cards[0]].definition_id;
        let manifests: Vec<_> = cards
            .into_iter()
            .map(|card| game.manifest(card, OWNER))
            .collect();
        game.take_observation_events();
        let proposals = manifests.into_iter().map(|object| {
            game.zone_move_proposal(
                object,
                zone,
                ZoneEntry {
                    face_down: zone == ZoneType::Exile,
                    library_end: (zone == ZoneType::Library).then_some(LibraryEnd::BottomRandom),
                    ..Default::default()
                },
            )
        });
        let batch = game.event_batch(EventBinding::None, proposals);
        game.complete_immediate_batch(batch).unwrap();
        assert_eq!(main(&game), counts(&[("Island", count)]));
        assert!(game.view_for_seat(VIEWER).library_facts(OWNER).is_empty());
        assert!(game.view_for_seat(OWNER).library_facts(OWNER).is_empty());
        let events = game.take_observation_events();
        let moves: Vec<_> = events
            .iter()
            .flat_map(|event| Observation::event_data(&game.view(VIEWER).unwrap(), event))
            .filter(|row| {
                [EventType::CardMoved as i32, EventType::CardRevealed as i32]
                    .contains(&row.event_type)
            })
            .collect();
        assert_eq!(moves.len(), count * 2);
        for pair in moves.chunks_exact(2) {
            let reveal = &pair[0];
            let moved = &pair[1];
            assert_eq!(reveal.event_type, EventType::CardRevealed as i32);
            assert_eq!(
                (
                    reveal.source_kind,
                    reveal.source_id,
                    reveal.source_incarnation
                ),
                (EventEntityKind::Definition as i32, definition.0 as i32, -1)
            );
            assert_eq!(moved.event_type, EventType::CardMoved as i32);
            assert_eq!(
                (moved.source_kind, moved.source_id, moved.source_incarnation),
                (EventEntityKind::None as i32, -1, -1)
            );
        }
    }
}

#[test]
fn known_decklist_keeps_a_land_played_then_shuffled() {
    let mut game = game(&[("Island", 30)], &[]);
    assert!(main(&game).is_empty());
    let land = (0..50)
        .find_map(|_| {
            let play = game
                .action_space()
                .unwrap()
                .actions
                .iter()
                .find_map(|act| match act {
                    Action::PlayLand { player, object, .. } if *player == OWNER => {
                        game.state.card_of(*object)
                    }
                    _ => None,
                });
            if play.is_none() {
                choose(&mut game, |act| matches!(act, Action::PassPriority { .. }));
            }
            play
        })
        .expect("the opponent gets a main phase");
    choose(&mut game, |act| matches!(act, Action::PlayLand { .. }));
    assert_eq!(main(&game), counts(&[("Island", 1)]));

    let object = game.state.object_of(land);
    game.move_object(object, ZoneType::Library);
    game.shuffle_library(OWNER);
    assert!(game.view_for_seat(VIEWER).library_facts(OWNER).is_empty());
    assert_eq!(main(&game), counts(&[("Island", 1)]));

    // Seeing that same card again proves no second copy.
    let object = game.state.object_of(land);
    game.move_object(object, ZoneType::Graveyard);
    assert_eq!(main(&game), counts(&[("Island", 1)]));
}

#[test]
fn known_decklist_deduplicates_a_revealed_hand_departure() {
    let mut game = game(&[("Island", 30)], &[]);
    let hand = game
        .state
        .zones
        .zone_objects(ZoneType::Hand, OWNER)
        .to_vec();
    game.reveal_hand(OWNER);
    assert_eq!(main(&game), counts(&[("Island", hand.len())]));
    for &object in &hand {
        game.move_object(object, ZoneType::Graveyard);
        assert_eq!(main(&game), counts(&[("Island", hand.len())]));
    }
    game.run_execution(Frame::new(OWNER, vec![Effect::ShuffleGraveyardIntoLibrary]))
        .unwrap();
    assert!(game.view(VIEWER).unwrap().known_hand(OWNER).is_empty());
    assert!(game.view_for_seat(VIEWER).library_facts(OWNER).is_empty());
    assert_eq!(main(&game), counts(&[("Island", hand.len())]));
}

#[test]
fn telepathy_keeps_deck_evidence_after_the_hand_closes() {
    use crate::agent::observation::Observation;

    let mut setup = GameSetup::from(vec![
        PlayerConfig::new("viewer", counts(&[("Forest", 29), ("Telepathy", 1)])),
        PlayerConfig::new("owner", counts(&[("Island", 30)])),
    ]);
    setup.decklists = DecklistDisclosure::Closed.into();
    let mut game = Game::new(setup, 7, false);
    game.keep_opening_hands();
    assert!(game.view_for_seat(VIEWER).opponent_hand().is_empty());
    assert!(main(&game).is_empty());
    let telepathy = game
        .scenario_force_battlefield(VIEWER, "Telepathy", true)
        .unwrap();
    game.scenario_refresh_priority().unwrap();
    let seven = game.view_for_seat(VIEWER).opponent_hand().to_vec();
    assert_eq!(seven.len(), 7);
    assert!(game.view_for_seat(OWNER).opponent_hand().is_empty());
    assert_eq!(
        Observation::for_player(&game, VIEWER)
            .opponent_cards
            .iter()
            .filter(|card| card.zone == ZoneType::Hand)
            .count(),
        seven.len()
    );
    assert_eq!(main(&game), counts(&[("Island", 7)]));

    game.draw_cards(OWNER, 1);
    let eight = game.view_for_seat(VIEWER).opponent_hand().to_vec();
    assert_eq!(eight.len(), 8);
    assert!(seven.iter().all(|object| eight.contains(object)));
    let known = game.known_decklist(VIEWER).unwrap();
    let hypothesis = Deck::new(counts(&[("Island", 8), ("Forest", 22)]), counts(&[]));
    let sampled = game.hypothesize_decklist(&known, &hypothesis, 19).unwrap();
    assert_eq!(sampled.view_for_seat(VIEWER).opponent_hand(), eight);
    let constraints = crate::possible_worlds::HiddenHandConstraints::for_viewer(&sampled, VIEWER);
    assert_eq!(constraints.known_hand.get("Island"), Some(&8));
    let world = constraints
        .materialize_hand(&sampled, &constraints.known_hand, 20)
        .unwrap();
    assert_eq!(world.view_for_seat(VIEWER).opponent_hand(), eight);

    game.move_object(
        game.permanent_object(telepathy).unwrap(),
        ZoneType::Graveyard,
    );
    assert!(game.view_for_seat(VIEWER).opponent_hand().is_empty());
    let known = game.known_decklist(VIEWER).unwrap();
    assert_eq!(known.known_main, counts(&[("Island", 8)]));
    let forest_only = Deck::new(counts(&[("Forest", 30)]), counts(&[]));
    assert!(matches!(
        game.hypothesize_decklist(&known, &forest_only, 19),
        Err(HypothesisError::InvalidDeck(_))
    ));
}

#[test]
fn known_decklist_keeps_selected_cards_revealed_then_shuffled_in_one_resolution() {
    let mut game = game(&[("Island", 30)], &[]);
    let top = game.reveal_library_top(OWNER).unwrap();
    assert_eq!(main(&game), counts(&[("Island", 1)]));
    let old = game.known_decklist(VIEWER).unwrap();
    let deck = Deck::new(counts(&[("Island", 30)]), counts(&[]));

    game.run_execution(Frame::new(
        OWNER,
        vec![Effect::SelectObjects {
            may: false,
            distinct_names: false,
            distinct_powers: false,
            random: false,
            from: ObjectSelector::LibraryTop(Box::new(2.into())),
            predicate: Box::new(CardPredicate::default()),
            max_total_mana_value: None,
            exact_mana_value: None,
            slots: Vec::new(),
            max_mana_value: None,
            min: 2,
            max: 2.into(),
            effects: vec![
                Effect::Reveal {
                    what: ObjectSelector::Selected,
                },
                Effect::ShuffleLibrary,
            ],
            if_declined: Vec::new(),
            slot_per_color: false,
        }],
    ))
    .unwrap();
    game.tick().unwrap();
    choose(&mut game, |act| matches!(act, Action::SelectCard { .. }));
    choose(&mut game, |act| matches!(act, Action::SelectCard { .. }));
    assert!(game.view_for_seat(VIEWER).library_facts(OWNER).is_empty());
    // Shuffling ends the revealed appearance (CR 701.20d); the card stays.
    let card = game.state.object_of(game.state.card_id(top).unwrap());
    assert_ne!(card, top);
    assert!(game.state.zones.contains(card, ZoneType::Library, OWNER));
    assert_eq!(main(&game), counts(&[("Island", 2)]));
    assert!(matches!(
        game.hypothesize_decklist(&old, &deck, 3),
        Err(HypothesisError::StaleSource)
    ));
    let known = game.known_decklist(VIEWER).unwrap();
    let impossible = Deck::new(counts(&[("Island", 1), ("Forest", 29)]), counts(&[]));
    assert!(matches!(
        game.hypothesize_decklist(&known, &impossible, 3),
        Err(HypothesisError::InvalidDeck(_))
    ));
}

#[test]
fn known_decklist_keeps_reveal_until_cards_put_back_in_random_order() {
    let mut game = game(&[("Island", 30)], &[]);
    let library_size = game.library_from_top(OWNER).count();
    game.run_execution(Frame::new(
        OWNER,
        vec![Effect::reveal_until_to(
            CardPredicate::default().with(|fields| fields.named = Some("Forest".into())),
            ZoneType::Hand,
        )],
    ))
    .unwrap();
    assert!(game.view_for_seat(VIEWER).library_facts(OWNER).is_empty());
    assert_eq!(main(&game), counts(&[("Island", library_size)]));
}

#[test]
fn known_decklist_keeps_a_viewers_temporary_opponent_library_inspection() {
    let mut game = game(&[("Island", 30)], &[]);
    let library: Vec<_> = game.library_from_top(OWNER).collect();
    assert!(main(&game).is_empty());
    game.suspend_rule_decision(Decision::SelectObjects {
        look: None,
        origin: SelectionOrigin::Library,
        may: false,
        distinct_names: false,
        distinct_powers: false,
        player: VIEWER,
        from: Some(SelectionDomain::Zone(std::sync::Arc::new(ZoneSelection {
            owner: OWNER,
            zone: ZoneType::Library,
            predicate: CardPredicate::default(),
        }))),
        pool: library.clone(),
        candidates: library.clone(),
        selected: Vec::new(),
        max_total_mana_value: None,
        slots: None,
        min: 0,
        max: 1,
        effects: Vec::new(),
        if_declined: Vec::new(),
        walk: None,
    });
    game.tick().unwrap();
    assert_eq!(main(&game), counts(&[("Island", library.len())]));
    let visible = game.view_for_seat(VIEWER);
    assert!(visible.library(VIEWER).is_empty());
    assert_eq!(visible.library(OWNER).len(), library.len());
    assert!(library
        .iter()
        .all(|&card| visible.reference(card).object.is_some()));
    assert!(game.view_for_seat(OWNER).library(OWNER).is_empty());
    choose(&mut game, |act| matches!(act, Action::Decline { .. }));
    assert!(game.state.suspended_decision.is_none());
    assert!(game.view_for_seat(VIEWER).library(OWNER).is_empty());
    assert!(game.view_for_seat(VIEWER).library_facts(OWNER).is_empty());
    assert_eq!(main(&game), counts(&[("Island", library.len())]));
}

#[test]
fn hypothesize_decklist_keeps_revealed_distinct_search_results_in_the_library() {
    let mut game = game(&[("Island", 15), ("Mountain", 15)], &[]);
    game.run_execution(Frame::new(
        OWNER,
        vec![Effect::search_distinct_names(
            CardPredicate::card_type(CardType::Land),
            EffectValue::Fixed(2),
            vec![Effect::OpponentChoosesRevealed {
                from: ObjectSelector::Selected,
                count: 1,
                effects: vec![
                    Effect::move_to(ObjectSelector::Selected, ZoneType::Graveyard),
                    Effect::put_onto_battlefield(ObjectSelector::Unselected, true),
                ],
            }],
        )],
    ))
    .unwrap();
    game.tick().unwrap();
    choose(&mut game, |act| matches!(act, Action::SelectCard { .. }));

    // The selection is private until the opponent's choice reveals it.
    assert!(game.known_decklist(VIEWER).unwrap().known_main.is_empty());
    let deck = Deck::new(
        counts(&[("Island", 1), ("Mountain", 1), ("Swamp", 28)]),
        counts(&[]),
    );

    choose(&mut game, |act| matches!(act, Action::SelectCard { .. }));
    let known = game.known_decklist(VIEWER).unwrap();
    assert_eq!(known.known_main, counts(&[("Island", 1), ("Mountain", 1)]));
    let visible = game.view_for_seat(VIEWER);
    let exact = visible.library(OWNER);
    assert_eq!(exact.len(), 2);
    let frame = game.semantic_decision_frame().unwrap();
    for seed in 0..8 {
        let mut branch = game.hypothesize_decklist(&known, &deck, seed).unwrap();
        assert_eq!(branch.view_for_seat(VIEWER).library(OWNER), exact);
        assert_eq!(
            branch.semantic_decision_frame().unwrap().fingerprint,
            frame.fingerprint
        );
        assert!(exact.iter().all(|&object| branch
            .view_for_seat(VIEWER)
            .reference(object)
            .object
            .is_some()));
        assert!(branch
            .state
            .zones
            .zone_objects(ZoneType::Hand, OWNER)
            .iter()
            .all(|&object| branch.state[object].name == "Swamp"));
        choose(&mut branch, |act| matches!(act, Action::SelectCard { .. }));
    }
}

#[test]
fn hypothesize_decklist_keeps_the_visible_top_of_a_controlled_players_library() {
    let mut game = game(&[("Island", 29), ("Hakoda, Selfless Commander", 1)], &[]);
    game.scenario_force_battlefield(OWNER, "Hakoda, Selfless Commander", true)
        .unwrap();
    game.state.turn.player_controls.push(PlayerControl {
        player: OWNER,
        controller: VIEWER,
        duration: PlayerControlDuration::NextTurn,
        active: true,
        extra_turn_after: false,
    });
    game.refresh_priority_actions(VIEWER);
    assert!(game.state.suspended_decision.is_none());
    let top = game.library_from_top(OWNER).next().unwrap();
    assert_eq!(game.state[top].name, "Island");
    let view = game.view(VIEWER).unwrap();
    assert!(view.shares(OWNER));
    assert!(view.sees_entire_hand(OWNER));
    assert_eq!(
        view.reference(top),
        game.view(OWNER).unwrap().reference(top)
    );
    assert!(view.reference(top).object.is_some());
    assert!(!view.decklist_known(OWNER));
    assert!(!game.view(OWNER).unwrap().shares(VIEWER));
    let known = game.known_decklist(VIEWER).unwrap();
    let islands = game.state.zones.size(ZoneType::Hand, OWNER) + 1;
    assert_eq!(
        known.known_main,
        counts(&[("Island", islands), ("Hakoda, Selfless Commander", 1)])
    );
    let deck = Deck::new(
        counts(&[
            ("Island", islands),
            ("Hakoda, Selfless Commander", 1),
            ("Swamp", 29 - islands),
        ]),
        counts(&[]),
    );
    let branch = game.hypothesize_decklist(&known, &deck, 3).unwrap();
    assert_eq!(branch.library_from_top(OWNER).next(), Some(top));
    assert_eq!(branch.state[top].name, "Island");
    assert_eq!(branch.known_decklist(VIEWER).unwrap(), known);
}

#[test]
fn known_decklist_keeps_control_evidence_after_early_cleanup() {
    let mut game = game(&[("Island", 30)], &[]);
    let top = game.library_from_top(OWNER).next().unwrap();
    let manifest = game.manifest(top, OWNER);
    game.state.turn.active_player = OWNER;
    game.state.turn.current_phase = PhaseKind::Combat as usize;
    game.state.turn.current_step = 0;
    game.state.turn.player_controls.push(PlayerControl {
        player: OWNER,
        controller: VIEWER,
        duration: PlayerControlDuration::NextCombat,
        active: true,
        extra_turn_after: false,
    });
    game.refresh_priority_actions(OWNER);
    let hand_size = game.state.zones.size(ZoneType::Hand, OWNER);
    assert_eq!(main(&game), counts(&[("Island", hand_size + 1)]));

    // No decision is published between the second manifest and early cleanup.
    let top = game.library_from_top(OWNER).next().unwrap();
    game.manifest(top, OWNER);
    game.end_step_for_cleanup();
    assert_eq!(game.decision_controller(OWNER), OWNER);
    assert!(!game.view_for_seat(VIEWER).sees_printing(manifest));
    assert_eq!(main(&game), counts(&[("Island", hand_size + 2)]));
}

#[test]
fn known_decklist_keeps_a_printing_after_its_capture_expires() {
    let mut game = game(&[("Island", 30)], &[]);
    let top = game.library_from_top(OWNER).next().unwrap();
    let source = game.library_from_top(VIEWER).next().unwrap();
    let manifest = game.manifest(top, OWNER);
    game.state.turn.player_controls.push(PlayerControl {
        player: OWNER,
        controller: VIEWER,
        duration: PlayerControlDuration::NextTurn,
        active: true,
        extra_turn_after: false,
    });
    let mut frame = Frame::new(
        OWNER,
        vec![Effect::CreateDelayedTrigger {
            intervening_if: None,
            x: None,
            event: DelayedEvent::Whenever(Box::new(TriggerCondition::beginning_of(
                TurnStep::Upkeep,
                Actor::AnyPlayer,
            ))),
            frequency: DelayedFrequency::Once,
            expiry: DelayedExpiry::ThisTurn,
            remember: Some(ObjectSelector::Moved),
            program: vec![Effect::exile(ObjectSelector::Remembered)].into(),
        }],
    );
    frame.bind_source(Some(source), Some(source));
    frame.results_mut().moved.push(manifest);
    game.run_execution(frame).unwrap();
    game.state.turn.player_controls.clear();
    assert!(!game.view_for_seat(VIEWER).sees_printing(manifest));
    assert_eq!(
        game.view_for_seat(VIEWER)
            .known_captures()
            .collect::<Vec<_>>(),
        [manifest]
    );
    game.refresh_priority_actions(VIEWER);
    assert!(game.state.suspended_decision.is_none());
    assert_eq!(main(&game), counts(&[("Island", 1)]));

    game.end_turn_modifiers();
    game.refresh_priority_actions(VIEWER);
    assert!(game.view_for_seat(VIEWER).known_captures().next().is_none());
    assert_eq!(main(&game), counts(&[("Island", 1)]));
}

#[test]
fn simultaneous_cloaks_keep_evidence_learned_between_arrivals() {
    for (holder, permanent, visible) in [
        (OWNER, None, false),
        (VIEWER, None, true),
        (OWNER, Some("Found Footage"), true),
        (OWNER, Some("Authority of the Consuls"), false),
    ] {
        let mut setup = GameSetup::from(vec![
            PlayerConfig::new(
                "viewer",
                counts(&[
                    ("Forest", 28),
                    ("Found Footage", 1),
                    ("Authority of the Consuls", 1),
                ]),
            ),
            PlayerConfig::new("owner", counts(&[("Island", 30)])),
        ]);
        setup.decklists = DecklistDisclosure::Closed.into();
        let mut game = Game::new(setup, 7, false);
        game.keep_opening_hands();
        if let Some(name) = permanent {
            game.scenario_force_battlefield(VIEWER, name, true).unwrap();
            game.scenario_refresh_priority().unwrap();
        }
        let cards = [(); 2].map(|_| {
            let top = game.library_from_top(OWNER).next().unwrap();
            exile_card(&mut game, top, true)
        });
        assert!(main(&game).is_empty());
        let mut single = game.clone();
        for card in cards {
            single.cloak(card, holder);
        }
        let moves = cards.map(|card| {
            game.zone_move_proposal(
                card,
                ZoneType::Battlefield,
                ZoneEntry {
                    controller: Some(holder),
                    face: EntryFace::Cloaked,
                    ..Default::default()
                },
            )
        });
        let batch = game.event_batch(EventBinding::None, moves);
        game.complete_immediate_batch(batch).unwrap();

        // Before refresh only the second departure can have recorded the first
        // cloak. A live view alone would conceal a missing ledger update.
        for seat in [OWNER, VIEWER] {
            let seen = |g: &Game| {
                g.seen
                    .as_ref()
                    .map(|ledger| ledger[seat.0].main.clone())
                    .unwrap_or_default()
            };
            assert_eq!(seen(&game), seen(&single), "{holder:?} {permanent:?}");
        }
        assert_eq!(
            main(&game),
            if visible {
                counts(&[("Island", 2)])
            } else {
                counts(&[])
            }
        );
        if permanent == Some("Authority of the Consuls") {
            assert_eq!(
                game.state
                    .permanents
                    .iter()
                    .flatten()
                    .filter(|p| p.controller == OWNER && p.tapped)
                    .count(),
                2
            );
        }
    }
}

#[test]
fn exile_returns_preserve_seen_copies_across_public_moves_and_shuffles() {
    for telepathy in [false, true] {
        let mut setup = GameSetup::from(vec![
            PlayerConfig::new("viewer", counts(&[("Forest", 29), ("Telepathy", 1)])),
            PlayerConfig::new("owner", counts(&[("Island", 30)])),
        ]);
        setup.decklists = DecklistDisclosure::Closed.into();
        let mut game = Game::new(setup, 7, false);
        game.keep_opening_hands();
        if telepathy {
            game.scenario_force_battlefield(VIEWER, "Telepathy", true)
                .unwrap();
            game.scenario_refresh_priority().unwrap();
        }
        let mut moves = Vec::new();
        for i in 0..20 {
            let top = game.library_from_top(OWNER).next().unwrap();
            let exiled = exile_card(&mut game, top, true);
            if i == 0 {
                game.let_look_at_face_down(
                    exiled,
                    FaceDownViewer::Player(VIEWER),
                    None,
                    Default::default(),
                );
            }
            moves.push((exiled, ZoneType::Hand));
        }
        // A newly public copy must count together with the inspectable
        // copy before it disappears into the hidden hand.
        moves.swap(0, 12);
        let top = game.library_from_top(OWNER).next().unwrap();
        moves.insert(10, (top, ZoneType::Graveyard));
        let mut single = game.clone();
        for &(object, to) in &moves {
            let _ = single
                .move_object_with_entry(
                    single.latest_appearance(object).unwrap(),
                    to,
                    ZoneEntry::default(),
                )
                .unwrap();
        }
        let proposals = moves
            .into_iter()
            .map(|(object, to)| game.zone_move_proposal(object, to, ZoneEntry::default()));
        let batch = game.event_batch(EventBinding::None, proposals);
        game.complete_immediate_batch(batch).unwrap();
        // Match the pre-publication ledger. Telepathy sees the last
        // arrival at refresh, after the final departure scan.
        let seen = |g: &Game| g.seen.as_ref().unwrap()[VIEWER.0].main.clone();
        assert_eq!(seen(&game), seen(&single));
        for branch in [&mut game, &mut single] {
            branch.refresh_visible_cards();
            branch.shuffle_library(OWNER);
        }
        assert_eq!(seen(&game), seen(&single));
        assert_eq!(main(&game), main(&single));
        assert_eq!(
            main(&game),
            counts(&[("Island", if telepathy { 28 } else { 2 })])
        );
    }
}

#[test]
fn random_bottom_remembers_new_evidence_between_exile_returns() {
    let mut game = game(&[("Island", 30)], &[]);
    let mut moves = Vec::new();
    for _ in 0..4 {
        let top = game.library_from_top(OWNER).next().unwrap();
        moves.push((exile_card(&mut game, top, false), ZoneType::Library));
    }
    let public = game.reveal_library_top(OWNER).unwrap();
    // Until the final random ordering the first return is still public.
    // Two new graveyard copies raise the minimum from five to seven.
    let hand = game.state.zones.zone_objects(ZoneType::Hand, OWNER);
    for &card in hand.iter().take(2) {
        moves.insert(1, (card, ZoneType::Graveyard));
    }
    let proposal = |g: &Game, object, to, end| {
        g.zone_move_proposal(
            object,
            to,
            ZoneEntry {
                library_end: (to == ZoneType::Library).then_some(end),
                ..Default::default()
            },
        )
    };
    // Capture each departure separately, keeping positions until the whole
    // group has arrived, just as the batch does before randomizing.
    let mut single = game.clone();
    for &(object, to) in &moves {
        let event = proposal(&single, object, to, LibraryEnd::Bottom);
        let batch = single.event_batch(EventBinding::None, [event]);
        single.complete_immediate_batch(batch).unwrap();
    }
    single.forget_library_order(OWNER);
    let proposals = moves
        .into_iter()
        .map(|(object, to)| proposal(&game, object, to, LibraryEnd::BottomRandom));
    let batch = game.event_batch(EventBinding::None, proposals);
    game.complete_immediate_batch(batch).unwrap();
    let deck = Deck::new(counts(&[("Island", 7), ("Forest", 23)]), counts(&[]));
    for branch in [&mut game, &mut single] {
        branch.refresh_visible_cards();
        assert_eq!(branch.library_from_top(OWNER).next(), Some(public));
        let known = branch.known_decklist(VIEWER).unwrap();
        assert_eq!(known.known_main, counts(&[("Island", 7)]));
        let sampled = branch.hypothesize_decklist(&known, &deck, 19).unwrap();
        assert_eq!(sampled.known_decklist(VIEWER).unwrap(), known);
    }
}

#[test]
fn large_exile_capture_preserves_order_and_separates_memory_from_look_permission() {
    let mut game = game(&[("Island", 30)], &[]);
    let mut frame = Frame::new(OWNER, vec![]);
    for _ in 0..20 {
        let top = game.library_from_top(OWNER).next().unwrap();
        let object = exile_card(&mut game, top, true);
        frame.results_mut().moved.push(object);
    }
    frame.scope_mut().remembered = game.capture_bindings(&ObjectSelector::Moved, &frame).into();
    assert!(frame
        .scope()
        .remembered
        .iter()
        .all(|binding| binding.known_to == [false; 2]));
    frame.scope_mut().remembered.edit()[0].known_to[OWNER.0] = true;
    let remembered = frame.results().moved[0];
    let exposed = frame.results().moved[17];
    game.let_look_at_face_down(
        exposed,
        FaceDownViewer::Player(VIEWER),
        None,
        Default::default(),
    );
    frame.results_mut().moved.reverse();
    let bindings = game.capture_bindings(&ObjectSelector::Moved, &frame);
    assert_eq!(bindings.len(), frame.results().moved.len());
    for (binding, &object) in bindings.iter().zip(&frame.results().moved) {
        assert_eq!(binding.object, object);
        assert_eq!(binding.known_to, [object == exposed, object == remembered]);
    }
    for viewer in [VIEWER, OWNER] {
        let visible = game.view_for_seat(viewer);
        let mut board = Vec::new();
        visible.visit_visible_cards(|object, zone| {
            if zone == ZoneType::Exile {
                board.push(object);
            }
        });
        assert_eq!(
            board,
            if viewer == VIEWER {
                vec![exposed]
            } else {
                vec![]
            }
        );
        let references = visible.remembered_references(&bindings);
        assert_eq!(references.len(), bindings.len());
        for (reference, &object) in references.iter().zip(&frame.results().moved) {
            assert_eq!(*reference, visible.reference(object));
            assert_eq!(reference.definition.is_some(), board.contains(&object));
        }
    }
}

#[test]
fn exile_evidence_tracks_only_inspectable_copies_for_each_viewer() {
    let mut game = game(&[("Island", 30)], &[]);
    for owner in [OWNER, VIEWER] {
        let viewer = PlayerId(1 - owner.0);
        let mut visible = BTreeSet::new();
        for i in 0..20 {
            let top = game.library_from_top(owner).next().unwrap();
            let object = exile_card(&mut game, top, i != 0);
            if i == 18 {
                let indexed = game.view_for_seat(viewer);
                assert!(indexed.hides_exiled_card(object));
                assert!(!indexed.hides_exiled_card(top));
            }
            match i {
                0 => {}
                1 | 19 => game.let_look_at_face_down(
                    object,
                    FaceDownViewer::Player(viewer),
                    None,
                    Default::default(),
                ),
                _ => continue,
            }
            visible.insert(object);
        }
        assert_eq!(
            DeckEvidence::read(&game.view(viewer).unwrap(), &[]).exact_objects,
            visible
        );
        assert_eq!(
            game.known_decklist(viewer)
                .unwrap()
                .known_main
                .values()
                .sum::<usize>(),
            3
        );
    }
    game.state.disclosure = DecklistDisclosure::Open;
    game.scenario_refresh_priority().unwrap();
    for viewer in [VIEWER, OWNER] {
        let before = DeckEvidence::read(&game.view(viewer).unwrap(), &[]).exact_objects;
        let mut branch = game.clone();
        branch.determinize(viewer, 31).unwrap();
        assert_eq!(
            DeckEvidence::read(&branch.view(viewer).unwrap(), &[]).exact_objects,
            before
        );
    }
}

#[test]
fn known_decklist_keeps_a_printing_after_a_conditioned_look_stops_showing_it() {
    use crate::state::ability::Condition;

    let mut game = game(&[("Island", 30)], &[]);
    let top = game.library_from_top(OWNER).next().unwrap();
    let exiled = exile_card(&mut game, top, true);
    game.let_look_at_face_down(
        exiled,
        FaceDownViewer::Player(VIEWER),
        Some(Condition::at_least(
            EffectValue::player(PlayerSelector::You, PlayerQuantity::LifeTotal),
            20,
        )),
        Default::default(),
    );
    game.refresh_priority_actions(VIEWER);
    assert!(game.state.suspended_decision.is_none());
    assert!(game.view_for_seat(VIEWER).sees_printing(exiled));
    assert_eq!(main(&game), counts(&[("Island", 1)]));

    game.change_life(VIEWER, -1).unwrap();
    game.refresh_priority_actions(VIEWER);
    assert!(game.view_for_seat(VIEWER).hides_exiled_card(exiled));
    assert_eq!(main(&game), counts(&[("Island", 1)]));
}

#[test]
fn hypothesize_decklist_keeps_known_captures_without_revealing_unknown_backings() {
    let mut game = game(&[("Gray Ogre", 2), ("Island", 28)], &[]);
    let ogres: Vec<_> = game.state.players[OWNER.0]
        .deck
        .iter()
        .map(|&card| game.state.object_of(card))
        .filter(|&object| game.state[object].name == "Gray Ogre")
        .collect();
    let manifest = game.manifest(ogres[0], OWNER);
    game.move_object(ogres[1], ZoneType::Graveyard);
    let capture = |game: &mut Game| {
        let source = game.library_from_top(VIEWER).next().unwrap();
        let mut frame = Frame::new(
            OWNER,
            vec![Effect::CreateDelayedTrigger {
                intervening_if: None,
                x: None,
                event: DelayedEvent::Whenever(Box::new(TriggerCondition::beginning_of(
                    TurnStep::Upkeep,
                    Actor::AnyPlayer,
                ))),
                frequency: DelayedFrequency::Once,
                expiry: DelayedExpiry::Never,
                remember: Some(ObjectSelector::Moved),
                program: vec![Effect::exile(ObjectSelector::Remembered)].into(),
            }],
        );
        frame.bind_source(Some(source), Some(source));
        frame.results_mut().moved.push(manifest);
        game.run_execution(frame).unwrap();
    };
    capture(&mut game);
    assert!(game
        .view_for_seat(VIEWER)
        .reference(manifest)
        .object
        .is_some());
    assert_eq!(main(&game), counts(&[("Gray Ogre", 1)]));
    let deck = Deck::new(counts(&[("Gray Ogre", 1), ("Swamp", 29)]), counts(&[]));
    let known = game.known_decklist(VIEWER).unwrap();
    let branch = game.hypothesize_decklist(&known, &deck, 7).unwrap();
    assert_eq!(branch.state[manifest].retained_base().1.name, "Swamp");
    assert_eq!(
        branch.state.delayed_triggers[0].remembered[0].object,
        manifest
    );

    game.state.turn.player_controls.push(PlayerControl {
        player: OWNER,
        controller: VIEWER,
        duration: PlayerControlDuration::NextTurn,
        active: true,
        extra_turn_after: false,
    });
    capture(&mut game);
    // Isolate retained capture evidence from the control interval's ledger.
    game.state.turn.player_controls.clear();
    assert!(!game.view_for_seat(VIEWER).sees_printing(manifest));
    let known = game.known_decklist(VIEWER).unwrap();
    assert_eq!(known.known_main, counts(&[("Gray Ogre", 2)]));
    assert!(matches!(
        game.hypothesize_decklist(&known, &deck, 7),
        Err(HypothesisError::InvalidDeck(_))
    ));

    // A pending private selection exercises the feasibility matcher, where
    // the captured manifest must be excluded from both pool and fill slots.
    game.run_execution(Frame::new(
        OWNER,
        vec![Effect::SelectObjects {
            may: false,
            distinct_names: false,
            distinct_powers: false,
            random: false,
            from: ObjectSelector::Zone(ZoneType::Library),
            predicate: Box::new(CardPredicate::default()),
            max_total_mana_value: None,
            exact_mana_value: None,
            slots: Vec::new(),
            max_mana_value: None,
            min: 1,
            max: 1.into(),
            effects: Vec::new(),
            if_declined: Vec::new(),
            slot_per_color: false,
        }],
    ))
    .unwrap();
    game.tick().unwrap();
    let known = game.known_decklist(VIEWER).unwrap();
    let deck = Deck::new(counts(&[("Gray Ogre", 2), ("Swamp", 28)]), counts(&[]));
    let branch = game.hypothesize_decklist(&known, &deck, 7).unwrap();
    assert_eq!(branch.state[manifest].retained_base().1.name, "Gray Ogre");
    assert_eq!(
        branch.state.delayed_triggers[1].remembered[0].object,
        manifest
    );
    use crate::possible_worlds::{MaterializeMode, PossibleWorldSpace};
    let space = PossibleWorldSpace::for_viewer(&branch, VIEWER);
    let exact = space
        .materialize_index(&branch, 0, 7, MaterializeMode::RefreshOpponentCommitment)
        .unwrap();
    assert_eq!(exact.state[manifest].retained_base().1.name, "Gray Ogre");
}

#[test]
fn hypothesize_decklist_rebinds_an_opponents_private_library_top_cast() {
    let mut game = game(&[("Gray Ogre", 30)], &[]);
    let old_top = game.library_from_top(OWNER).next().unwrap();
    game.run_execution(Frame::new(
        OWNER,
        vec![Effect::MayCast(Box::new(
            CastWindow::new(CastFrom::LibraryTop).free(),
        ))],
    ))
    .unwrap();
    game.tick().unwrap();
    let known = game.known_decklist(VIEWER).unwrap();
    assert!(known.known_main.is_empty());
    let deck = Deck::new(counts(&[("Hill Giant", 30)]), counts(&[]));

    let mut moved = false;
    for seed in 0..8 {
        let mut branch = game.hypothesize_decklist(&known, &deck, seed).unwrap();
        let top = branch.library_from_top(OWNER).next().unwrap();
        moved |= top != old_top;
        let suspended = branch.state.suspended_decision.as_ref().unwrap();
        assert!(matches!(
            suspended.decision,
            Decision::CastDuringResolution {
                offer: CastOffer {
                    cards: OfferedCards::Library(ref objects),
                    ..
                },
                ..
            } if objects.as_slice() == [top]
        ));
        assert_eq!(branch.state[top].name, "Hill Giant");
        choose(
            &mut branch,
            |act| matches!(act, Action::SelectCard { object, .. } if *object == top),
        );
    }
    assert!(moved, "the fixture must replace the inspected object");
}

#[test]
fn hypothesize_decklist_rebinds_the_bottom_leftover_of_a_looked_library_cast() {
    let mut game = game(&[("Gray Ogre", 30)], &[]);
    game.run_execution(Frame::new(
        OWNER,
        vec![Effect::MayCast(Box::new(
            CastWindow::new(CastFrom::LookLibraryTop(Box::new(3.into()))).free(),
        ))],
    ))
    .unwrap();
    game.tick().unwrap();
    let known = game.known_decklist(VIEWER).unwrap();
    let deck = Deck::new(counts(&[("Hill Giant", 30)]), counts(&[]));

    for seed in 0..4 {
        let mut branch = game.hypothesize_decklist(&known, &deck, seed).unwrap();
        let looked: Vec<_> = branch.library_from_top(OWNER).take(3).collect();
        let suspended = branch.state.suspended_decision.as_ref().unwrap();
        let Decision::CastDuringResolution { offer, .. } = &suspended.decision else {
            panic!("the look-at cast offer stays suspended");
        };
        assert!(matches!(&offer.cards, OfferedCards::Library(o) if *o == looked));
        assert!(matches!(&offer.leftover, Leftover::Bottom(b) if *b == looked));

        choose(&mut branch, |act| matches!(act, Action::Decline { .. }));
        let library: Vec<_> = branch.library_from_top(OWNER).collect();
        let bottom: Vec<_> = library[library.len() - 3..].to_vec();
        let mut expected = looked.clone();
        expected.sort();
        let mut actual = bottom;
        actual.sort();
        assert_eq!(actual, expected, "uncast cards go to the bottom");
    }
}

#[test]
fn hypothesize_decklist_keeps_the_exact_offers_over_an_exposed_opponent_hand() {
    let deck = Deck::new(counts(&[("Island", 23), ("Gray Ogre", 7)]), counts(&[]));
    for discard in [false, true] {
        let mut game = game(&[("Island", 23), ("Gray Ogre", 7)], &[]);
        let hand = game.selection_zone_objects(OWNER, ZoneType::Hand);
        assert!(hand
            .iter()
            .any(|&object| game.state[object].name == "Gray Ogre"));
        let decision = if discard {
            game.reveal_hand(OWNER);
            Decision::DiscardFromRevealedHand {
                player: VIEWER,
                owner: OWNER,
                predicate: CardPredicate::creature(),
                optional: false,
            }
        } else {
            Decision::SelectObjects {
                look: None,
                origin: SelectionOrigin::Hand,
                may: false,
                distinct_names: false,
                distinct_powers: false,
                player: VIEWER,
                from: Some(SelectionDomain::Zone(std::sync::Arc::new(ZoneSelection {
                    owner: OWNER,
                    zone: ZoneType::Hand,
                    predicate: CardPredicate::default(),
                }))),
                pool: hand.clone(),
                candidates: hand.clone(),
                selected: Vec::new(),
                max_total_mana_value: None,
                slots: None,
                min: 0,
                max: 1,
                effects: Vec::new(),
                if_declined: Vec::new(),
                walk: None,
            }
        };
        game.suspend_rule_decision(decision);
        game.tick().unwrap();

        let mut expected = BTreeMap::new();
        for &object in &hand {
            *expected
                .entry(game.state[object].name.to_string())
                .or_default() += 1;
        }
        let known = game.known_decklist(VIEWER).unwrap();
        assert_eq!(known.known_main, expected);
        let exposed = game.view_for_seat(VIEWER).opponent_hand().to_vec();
        assert!(!exposed.is_empty());
        assert!(exposed.iter().all(|&object| game
            .view_for_seat(VIEWER)
            .reference(object)
            .object
            .is_some()));

        let branch = game.hypothesize_decklist(&known, &deck, 3).unwrap();
        assert_eq!(branch.known_decklist(VIEWER).unwrap(), known);
        assert_eq!(
            branch.semantic_decision_frame().unwrap().fingerprint,
            game.semantic_decision_frame().unwrap().fingerprint,
        );
        assert_eq!(branch.view_for_seat(VIEWER).opponent_hand(), exposed);
    }
}

#[test]
fn known_decklist_separates_learned_copies_from_the_same_name_in_main() {
    const LESSON: &str = "Firebending Lesson";
    let mut game = game(&[("Island", 29), (LESSON, 1)], &[(LESSON, 1)]);
    let side = game.state.players[OWNER.0].sideboard[0];
    let card = game.state.players[OWNER.0]
        .deck
        .iter()
        .copied()
        .find(|&card| game.state[game.state.object_of(card)].name == LESSON)
        .unwrap();
    let object = game.state.object_of(card);
    if game.state.zones.contains(object, ZoneType::Hand, OWNER) {
        game.move_object(object, ZoneType::Library);
    }
    assert!(main(&game).is_empty());
    game.run_execution(Frame::new(OWNER, vec![Effect::Learn]))
        .unwrap();
    game.tick().unwrap();
    choose(&mut game, |act| {
        matches!(act, Action::LearnTakeLesson { .. })
    });
    let known = game.known_decklist(VIEWER).unwrap();
    assert!(known.known_main.is_empty());
    assert_eq!(known.known_sideboard, counts(&[(LESSON, 1)]));

    let public = game.move_object(game.state.object_of(card), ZoneType::Graveyard);
    assert_eq!(main(&game), counts(&[(LESSON, 1)]));
    game.move_object(public, ZoneType::Library);
    game.move_object(game.state.object_of(side), ZoneType::Library);
    game.shuffle_library(OWNER);
    let known = game.known_decklist(VIEWER).unwrap();
    assert_eq!(known.known_main, counts(&[(LESSON, 1)]));
    assert_eq!(known.known_sideboard, counts(&[(LESSON, 1)]));
}

#[test]
fn known_decklist_preserves_rosters_when_manifest_backings_cross_them() {
    const LESSON: &str = "Firebending Lesson";
    let mut source = game(&[("Island", 15)], &[(LESSON, 1)]);
    source.state.disclosure = DecklistDisclosure::Open;
    source
        .run_execution(Frame::new(OWNER, vec![Effect::Learn]))
        .unwrap();
    source.tick().unwrap();
    choose(&mut source, |act| {
        matches!(act, Action::LearnTakeLesson { .. })
    });

    let player = &source.state.players[OWNER.0];
    let lesson = source.state.object_of(player.sideboard[0]);
    let cards: BTreeSet<_> = player
        .deck
        .iter()
        .chain(player.sideboard.iter())
        .copied()
        .collect();
    source.manifest(lesson, OWNER);
    for _ in 0..3 {
        let top = source.library_from_top(OWNER).next().unwrap();
        source.manifest(top, OWNER);
    }
    let mut changed = false;
    for seed in 0..16 {
        let mut branch = source.clone();
        branch.determinize(VIEWER, seed).unwrap();
        let player = &branch.state.players[OWNER.0];
        let side = player.sideboard[0];
        changed |= branch.state.object_of(side) != lesson;
        assert_eq!(
            branch.state[branch.state.object_of(side)]
                .retained_base()
                .1
                .name,
            LESSON
        );
        assert_eq!(
            player
                .deck
                .iter()
                .chain(player.sideboard.iter())
                .copied()
                .collect::<BTreeSet<_>>(),
            cards
        );
    }
    assert!(changed, "the redraw exercised a cross-roster exchange");
}

#[test]
fn known_decklist_skips_tokens_spell_copies_and_hidden_cards() {
    let mut game = game(&[("Sozin's Comet", 30)], &[]);
    let hand = game.state.zones.zone_objects(ZoneType::Hand, OWNER)[0];
    let top = game.library_from_top(OWNER).next().unwrap();
    let card = game.state.card_of(hand).unwrap();
    game.create_token("token.spirit", OWNER).unwrap();
    game.create_emblem("emblem.chandra_torch_of_defiance", OWNER);
    let id = game.state.id_gen.next_id();
    game.create_spell_copy(game.state[hand].clone(), id, OWNER, ZoneType::Stack);
    let manifested = game.manifest(top, OWNER);
    assert!(game.state[manifested].is_face_down());
    game.complete_foretell(OWNER, card);
    assert!(game.is_foretold(game.state.object_of(card)));
    game.remember_decklist(OWNER, &[]);
    assert!(main(&game).is_empty());
}

#[test]
fn known_decklist_counts_the_printing_of_a_copy_of_a_nameless_permanent() {
    let mut game = game(&[("Island", 29), ("Clone", 1)], &[]);
    let top = game.library_from_top(VIEWER).next().unwrap();
    game.manifest(top, VIEWER);
    let card = game.state.players[OWNER.0]
        .deck
        .iter()
        .copied()
        .find(|&card| game.state[game.state.object_of(card)].name == "Clone")
        .unwrap();
    let mut frame = Frame::new(OWNER, Vec::new());
    frame.batch = Some(game.event_batch(
        EventBinding::None,
        [game.zone_move_proposal(
            game.state.object_of(card),
            ZoneType::Battlefield,
            ZoneEntry::default(),
        )],
    ));
    game.run_execution(frame).unwrap();
    game.tick().unwrap();
    choose(&mut game, |act| matches!(act, Action::ChooseTarget { .. }));
    let object = game.state.object_of(card);
    assert!(game.state[object].name.is_empty());
    assert!(!game.state[object].is_face_down());
    assert_eq!(main(&game), counts(&[("Clone", 1)]));

    game.take_observation_events();
    game.move_object(object, ZoneType::Hand);
    assert!(game.view(VIEWER).unwrap().known_hand(OWNER).is_empty());
    assert_eq!(main(&game), counts(&[("Clone", 1)]));
    assert!(!game
        .take_observation_events()
        .iter()
        .any(|event| matches!(event, GameEvent::CardRevealed { .. })));
}

#[test]
fn known_decklist_counts_both_physical_cards_in_a_meld() {
    const FIRST: &str = "Vanille, Cheerful l'Cie";
    const SECOND: &str = "Fang, Fearless l'Cie";
    let mut game = game(&[("Island", 28), (FIRST, 1), (SECOND, 1)], &[]);
    let mut exile = |name| {
        let object = game.state.players[OWNER.0]
            .deck
            .iter()
            .find_map(|&card| {
                let object = game.state.object_of(card);
                (game.state[object].name == name).then_some(object)
            })
            .unwrap();
        game.move_object(object, ZoneType::Exile)
    };
    let first = exile(FIRST);
    let second = exile(SECOND);
    let partner = game.state.card_of(second).unwrap();
    let result = default_content_pack()
        .definition_id("Ragnarok, Divine Deliverance")
        .unwrap();
    let melded = game
        .move_object_with_entry(
            game.latest_appearance(first).unwrap(),
            ZoneType::Battlefield,
            ZoneEntry {
                face: EntryFace::Melded { partner, result },
                ..Default::default()
            },
        )
        .unwrap()
        .arrival
        .into_id();
    assert_eq!(game.state.object_of(partner), melded);
    assert_eq!(main(&game), counts(&[(FIRST, 1), (SECOND, 1)]));
    let mut frame = Frame::new(OWNER, Vec::new());
    frame.batch = Some(game.event_batch(
        EventBinding::None,
        [game.zone_move_proposal(melded, ZoneType::Library, ZoneEntry::default())],
    ));
    game.run_execution(frame).unwrap();
    game.tick().unwrap();
    choose(&mut game, |act| {
        matches!(act, Action::ChooseMode { mode: 0, .. })
    });
    game.shuffle_library(OWNER);
    assert_eq!(main(&game), counts(&[(FIRST, 1), (SECOND, 1)]));
}

#[test]
fn closed_decklist_sampling_depends_only_on_the_view_and_foretold_slot() {
    use crate::policy_input::tests::assert_same_view;

    let [islands, plains] = ["Island", "Plains"].map(|land| {
        let mut game = game(&[("Sozin's Comet", 1), (land, 29)], &[]);
        game.scenario_clear_hand(OWNER);
        game.scenario_force_card_in_hand(OWNER, "Sozin's Comet")
            .unwrap();
        let comet = game.state.zones.zone_objects(ZoneType::Hand, OWNER)[0];
        game.complete_foretell(OWNER, game.state.card_id(comet).unwrap());
        game.scenario_force_card_in_hand(OWNER, land).unwrap();
        game.refresh_priority_actions(VIEWER);
        game
    });
    assert_same_view(&islands, &plains, VIEWER);
    let known = islands.known_decklist(VIEWER).unwrap();
    assert_eq!(plains.known_decklist(VIEWER).unwrap(), known);
    assert!(known.known_main.is_empty());
    let classes = islands.hidden_slot_classes(VIEWER).unwrap();
    assert_eq!(plains.hidden_slot_classes(VIEWER).unwrap(), classes);
    assert_eq!(classes.len(), 1);
    assert_eq!(classes[0].kind, "foretold");
    assert_eq!(classes[0].count, 1);

    let proposed = Deck::new(
        counts(&[("Sozin's Comet", 1), ("Swamp", 29)]),
        BTreeMap::new(),
    );
    let no_foretell = Deck::new(counts(&[("Swamp", 30)]), BTreeMap::new());
    let [first, second] = [&islands, &plains].map(|source| {
        assert!(matches!(
            source.hypothesize_decklist(&known, &no_foretell, 17),
            Err(HypothesisError::InfeasibleHypothesis)
        ));
        let branch = source.hypothesize_decklist(&known, &proposed, 17).unwrap();
        assert_same_view(source, &branch, VIEWER);
        let exiled = branch.state.zones.zone_objects(ZoneType::Exile, OWNER)[0];
        assert_eq!(branch.state[exiled].name, "Sozin's Comet");
        let hand = branch.state.zones.zone_objects(ZoneType::Hand, OWNER)[0];
        assert_eq!(branch.state[hand].name, "Swamp");
        branch
    });
    for viewer in [VIEWER, OWNER] {
        assert_same_view(&first, &second, viewer);
    }
}

#[test]
fn hidden_slot_classes_reports_foretold_and_ignores_other_face_down_exile() {
    use crate::flow::cast_permission::PlayGrant;

    let mut game = game(&[("Sozin's Comet", 15), ("Island", 15)], &[]);
    let top = game.library_from_top(OWNER).next().unwrap();
    let exiled = exile_card(&mut game, top, true);
    game.let_look_at_face_down(
        exiled,
        FaceDownViewer::Player(OWNER),
        None,
        Default::default(),
    );
    game.state.cast_permissions.grants.push(PlayGrant::new(
        exiled,
        OWNER,
        PlayDuration::WhileInZone,
        PlayTerms::default(),
    ));
    assert!(game.view_for_seat(VIEWER).hides_exiled_card(exiled));
    assert!(!game.is_foretold(exiled));
    assert!(game.hidden_slot_classes(VIEWER).unwrap().is_empty());

    let comet = game.state.players[OWNER.0]
        .deck
        .iter()
        .copied()
        .find(|&card| {
            let object = game.state.object_of(card);
            game.state[object].name == "Sozin's Comet"
                && game.state.zones.zone_of(object) != Some(ZoneType::Exile)
        })
        .unwrap();
    let comet_object = game.state.object_of(comet);
    if game.state.zones.zone_of(comet_object) != Some(ZoneType::Hand) {
        game.move_object(comet_object, ZoneType::Hand);
    }
    game.complete_foretell(OWNER, comet);
    let classes = game.hidden_slot_classes(VIEWER).unwrap();
    assert_eq!(classes.len(), 1);
    assert_eq!(classes[0].kind, "foretold");
    assert_eq!(classes[0].count, 1);
    assert!(classes[0].candidates.contains(&"Sozin's Comet".to_string()));
    for candidate in &classes[0].candidates {
        let row = deck_definition(world_pool(), candidate).unwrap();
        assert!(is_foretell_bearer(row.card_def_id));
    }
    assert!(classes[0]
        .candidates
        .windows(2)
        .all(|pair| pair[0] < pair[1]));
    assert!(game.hidden_slot_classes(PlayerId(2)).is_err());
}

#[test]
fn hidden_slot_classes_credits_unlocated_seen_foretell_bearer() {
    let mut game = game(&[("Sozin's Comet", 1), ("Island", 29)], &[]);
    let comet = game.state.players[OWNER.0]
        .deck
        .iter()
        .copied()
        .find(|&card| game.state[game.state.object_of(card)].name == "Sozin's Comet")
        .unwrap();
    let comet_object = game.state.object_of(comet);
    game.remember_decklist(OWNER, &[comet_object]);
    if game.state.zones.zone_of(comet_object) != Some(ZoneType::Hand) {
        game.move_object(comet_object, ZoneType::Hand);
    }
    game.complete_foretell(OWNER, comet);
    let known = game.known_decklist(VIEWER).unwrap();
    assert_eq!(known.known_main, counts(&[("Sozin's Comet", 1)]));
    assert!(game.hidden_slot_classes(VIEWER).unwrap().is_empty());

    let one_copy = Deck::new(
        counts(&[("Sozin's Comet", 1), ("Island", 29)]),
        BTreeMap::new(),
    );
    game.hypothesize_decklist(&known, &one_copy, 1).unwrap();
}

#[test]
fn hidden_slot_classes_requires_extra_copy_when_seen_bearer_is_located() {
    let mut game = game(&[("Sozin's Comet", 2), ("Island", 28)], &[]);
    let comets: Vec<_> = game.state.players[OWNER.0]
        .deck
        .iter()
        .copied()
        .filter(|&card| game.state[game.state.object_of(card)].name == "Sozin's Comet")
        .collect();
    assert_eq!(comets.len(), 2);
    game.move_object(game.state.object_of(comets[0]), ZoneType::Graveyard);
    let second_object = game.state.object_of(comets[1]);
    if game.state.zones.zone_of(second_object) != Some(ZoneType::Hand) {
        game.move_object(second_object, ZoneType::Hand);
    }
    game.complete_foretell(OWNER, comets[1]);
    assert_eq!(main(&game), counts(&[("Sozin's Comet", 1)]));
    let classes = game.hidden_slot_classes(VIEWER).unwrap();
    assert_eq!(classes.len(), 1);
    assert_eq!(classes[0].kind, "foretold");
    assert_eq!(classes[0].count, 1);
}

#[test]
fn companion_admission_uses_the_declaration_after_hidden_resampling() {
    let name = "Kaheera, the Orphanguard";
    let mut game = game(&[("Forest", 30)], &[(name, 1)]);
    let definition = default_content_pack().definition_id(name).unwrap();
    let card = game.state.players[OWNER.0].sideboard[0];
    game.state.players[OWNER.0].companion =
        Some(crate::state::player::Companion { card, definition });
    let forest = game.state.zones.zone_objects(ZoneType::Hand, OWNER)[0];
    let companion = game.move_object(game.state.object_of(card), ZoneType::Hand);
    game.remember_sideboard_card(OWNER, definition);
    let known = game.known_decklist(VIEWER).unwrap();

    // Swap the two hidden printings while preserving the known hand contents.
    let content = default_content_pack();
    let forest_id = game.state[forest].definition_id;
    for (slot, id) in [(forest, definition), (companion, forest_id)] {
        game.assign_sampled_printing(slot, id, content.definition(id).unwrap().printed.clone());
    }
    let mut deck = Deck::new(counts(&[("Forest", 30)]), counts(&[(name, 1)]));
    known.admit(&game, &deck).unwrap();
    deck.main = counts(&[("Forest", 29), ("Gray Ogre", 1)]);
    assert!(
        matches!(known.admit(&game, &deck), Err(HypothesisError::InvalidDeck(reason))
        if reason.contains("companion"))
    );
}

/// Judge Q&A 3870#q2: a Limited game's forty-card minimum makes sixty main-deck
/// cards enough for Yorion, so a possible world is checked against the game's
/// own floor rather than the Constructed one.
#[test]
fn companion_admission_uses_the_games_minimum_deck_size() {
    let name = "Yorion, Sky Nomad";
    let mut game = game(&[("Forest", 60)], &[(name, 1)]);
    let definition = default_content_pack().definition_id(name).unwrap();
    let card = game.state.players[OWNER.0].sideboard[0];
    game.state.players[OWNER.0].companion =
        Some(crate::state::player::Companion { card, definition });
    game.move_object(game.state.object_of(card), ZoneType::Hand);
    game.remember_sideboard_card(OWNER, definition);
    let known = game.known_decklist(VIEWER).unwrap();
    let deck = Deck::new(counts(&[("Forest", 60)]), counts(&[(name, 1)]));

    game.state.minimum_deck_size = 40;
    known.admit(&game, &deck).unwrap();
    game.state.minimum_deck_size = 60;
    assert!(
        matches!(known.admit(&game, &deck), Err(HypothesisError::InvalidDeck(reason))
        if reason.contains("companion"))
    );
}

/// CR 113.6b + CR 205.1b: a sampled printing assigned to a library slot shows
/// Grist's off-battlefield face (a 1/1 Insect creature), not its battlefield one.
#[test]
fn sampled_grist_in_library_shows_its_off_battlefield_face() {
    let mut game = game(&[("Forest", 30)], &[]);
    let content = default_content_pack();
    let id = content.definition_id("Grist, the Hunger Tide").unwrap();
    let slot = game.state.zones.zone_objects(ZoneType::Library, OWNER)[0];
    game.assign_sampled_printing(slot, id, content.definition(id).unwrap().printed.clone());
    let card = &game.state[slot];
    assert!(card.types.types.contains(&CardType::Creature));
    assert_eq!((card.power, card.toughness), (Some(1), Some(1)));
    assert!(card.subtypes.iter().any(|t| t == "Insect"));
}

#[test]
fn shuffled_booster_pick_survives_sampling_without_changing_companion_eligibility() {
    use crate::possible_worlds::{MaterializeMode, PossibleWorldSpace};
    use crate::state::player::SealedPacks;

    let companion = "Kaheera, the Orphanguard";
    let sideboard = counts(&[(companion, 1)]);
    let mut setup = GameSetup::from(vec![
        PlayerConfig::new("viewer", counts(&[("Forest", 30)])),
        PlayerConfig::new("owner", counts(&[("Forest", 30)])).with_sideboard(sideboard.clone()),
    ])
    .with_sealed_packs(SealedPacks::Cube {
        pool: vec!["Gray Ogre".into(), "Opt".into()],
    });
    setup.decklists = DecklistDisclosure::Closed.into();
    let mut game = Game::new(setup, 7, false);
    choose(&mut game, |act| matches!(act, Action::SelectCard { .. }));
    game.keep_opening_hands();
    assert!(game.state.players[OWNER.0].companion.is_some());
    game.run_execution(Frame::new(OWNER, vec![Effect::OpenSealedPack]))
        .unwrap();
    game.tick().unwrap();
    let pick = game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .find_map(|action| match action {
            Action::SelectCard { object, .. } if game.state[*object].name == "Gray Ogre" => {
                Some(*object)
            }
            _ => None,
        })
        .unwrap();
    let card = game.state.card_id(pick).unwrap();
    choose(
        &mut game,
        |act| matches!(act, Action::SelectCard { object, .. } if *object == pick),
    );
    game.move_object(game.state.object_of(card), ZoneType::Library);
    game.shuffle_library(OWNER);

    let known = game.known_decklist(VIEWER).unwrap();
    assert_eq!(known.known_main, counts(&[("Gray Ogre", 1)]));
    let deck = Deck::new(
        counts(&[("Forest", 30), ("Gray Ogre", 1)]),
        sideboard.clone(),
    );
    let invalid = Deck::new(counts(&[("Forest", 29), ("Gray Ogre", 2)]), sideboard);
    assert!(
        matches!(known.admit(&game, &invalid), Err(HypothesisError::InvalidDeck(reason)) if reason.contains("companion"))
    );
    let closed = game.hypothesize_decklist(&known, &deck, 19).unwrap();
    game.state.disclosure = DecklistDisclosure::Open;
    for mut branch in [closed, game] {
        branch.determinize(VIEWER, 17).unwrap();
        let space = PossibleWorldSpace::for_viewer(&branch, VIEWER);
        let exact = space
            .materialize_index(&branch, 0, 7, MaterializeMode::RefreshOpponentCommitment)
            .unwrap();
        for sample in [&branch, &exact] {
            assert_eq!(sample.roster_deck(OWNER), deck);
            sample
                .known_decklist(VIEWER)
                .unwrap()
                .admit(sample, &deck)
                .unwrap();
            let hidden = [ZoneType::Hand, ZoneType::Library]
                .into_iter()
                .flat_map(|zone| sample.state.zones.zone_objects(zone, OWNER).iter());
            assert_eq!(
                hidden
                    .filter(|&&id| sample.state[id].name == "Gray Ogre")
                    .count(),
                1
            );
        }
    }
}

/// CR 108.2: conjuring is public, so the opponent learns every conjured card
/// exists. Admission subtracts them from the candidate deck without applying
/// the four-copy limit or the companion condition to them.
#[test]
fn conjured_cards_are_known_to_the_opponent_and_exempt_from_deckbuilding_limits() {
    let name = "Kaheera, the Orphanguard";
    let mut game = game(&[("Forest", 30)], &[(name, 1)]);
    let definition = default_content_pack().definition_id(name).unwrap();
    let card = game.state.players[OWNER.0].sideboard[0];
    game.state.players[OWNER.0].companion =
        Some(crate::state::player::Companion { card, definition });
    game.move_object(game.state.object_of(card), ZoneType::Hand);
    game.remember_sideboard_card(OWNER, definition);

    let mut cards: Vec<String> = [
        "Black Lotus",
        "Ancestral Recall",
        "Time Walk",
        "Timetwister",
        "Mox Pearl",
        "Mox Sapphire",
        "Mox Jet",
        "Mox Ruby",
        "Mox Emerald",
    ]
    .map(String::from)
    .into();
    cards.extend(std::iter::repeat_n("Black Lotus".to_string(), 4));
    game.run_execution(Frame::new(
        OWNER,
        vec![Effect::Conjure {
            cards: cards.clone(),
            zone: crate::state::zone::ZoneType::Library,
        }],
    ))
    .unwrap();
    game.tick().unwrap();

    let known = game.known_decklist(VIEWER).unwrap();
    let conjured = |name: &str| cards.iter().filter(|c| *c == name).count();
    assert_eq!(
        known.known_main.get("Black Lotus"),
        Some(&conjured("Black Lotus"))
    );
    for power in ["Ancestral Recall", "Time Walk", "Mox Jet"] {
        assert_eq!(known.known_main.get(power), Some(&1), "{power}");
    }

    let mut main = counts(&[("Forest", 30)]);
    for card in &cards {
        *main.entry(card.clone()).or_default() += 1;
    }
    let deck = Deck::new(main, counts(&[(name, 1)]));
    known.admit(&game, &deck).unwrap();
}

fn conjure_power_nine(game: &mut Game, extra: &[&str]) -> Vec<String> {
    let mut cards: Vec<String> = ["Black Lotus", "Ancestral Recall", "Time Walk"]
        .into_iter()
        .chain(extra.iter().copied())
        .map(String::from)
        .collect();
    cards.extend(std::iter::repeat_n("Black Lotus".to_string(), 4));
    game.run_execution(Frame::new(
        OWNER,
        vec![Effect::Conjure {
            cards: cards.clone(),
            zone: crate::state::zone::ZoneType::Library,
        }],
    ))
    .unwrap();
    game.tick().unwrap();
    cards
}

/// Sampling a closed world after conjuring keeps every conjured copy (even
/// beyond four) and the viewer's re-admission succeeds.
#[test]
fn conjured_cards_survive_sampling_with_more_than_four_copies() {
    use crate::possible_worlds::{MaterializeMode, PossibleWorldSpace};

    let mut game = game(&[("Forest", 30)], &[]);
    let cards = conjure_power_nine(&mut game, &[]);
    let known = game.known_decklist(VIEWER).unwrap();
    let mut main = counts(&[("Forest", 30)]);
    for card in &cards {
        *main.entry(card.clone()).or_default() += 1;
    }
    let deck = Deck::new(main, counts(&[]));
    known.admit(&game, &deck).unwrap();
    let mut branch = game.hypothesize_decklist(&known, &deck, 19).unwrap();
    branch.determinize(VIEWER, 17).unwrap();
    let space = PossibleWorldSpace::for_viewer(&branch, VIEWER);
    let exact = space
        .materialize_index(&branch, 0, 7, MaterializeMode::RefreshOpponentCommitment)
        .unwrap();
    for sample in [&branch, &exact] {
        assert_eq!(sample.roster_deck(OWNER), deck);
        sample
            .known_decklist(VIEWER)
            .unwrap()
            .admit(sample, &deck)
            .unwrap();
    }
}

/// Each conjure adds to what the viewer knows; a second conjure of the same
/// card raises the known count.
#[test]
fn conjuring_again_raises_the_known_count() {
    let mut game = game(&[("Forest", 30)], &[]);
    for expected in [1, 2] {
        game.run_execution(Frame::new(
            OWNER,
            vec![Effect::Conjure {
                cards: vec!["Time Walk".into()],
                zone: crate::state::zone::ZoneType::Library,
            }],
        ))
        .unwrap();
        game.tick().unwrap();
        let known = game.known_decklist(VIEWER).unwrap();
        assert_eq!(known.known_main.get("Time Walk"), Some(&expected));
    }
}
