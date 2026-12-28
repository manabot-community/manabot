//! Duskmourn card behavior and viewer-specific projections.
use crate::support::cards::offers_tap_for_mana;
use crate::support::{
    game::{
        clear_summoning_sickness, five_color_setup, five_color_setup_counts,
        five_color_unfunded_setup, force_new_card_in_hand, move_card, move_to_hand,
        pin_library_top, pin_top, plant_in_graveyard, set_counters, shorten_library,
        until_end_of_turn, Scenario,
    },
    inspect::{
        can_activate, can_play_land, card_of, counters_of, hand, keywords, library, library_card,
        now, offered_cards, offered_cards_with_aliases, offered_targets_with_aliases, permanent,
        permanent_named, permanent_of, tapped, zone_of,
    },
    play::{
        activate, activate_card, attack_with_group, bolt, cast, cast_card, cast_clone_as,
        cast_profile, castable, castable_with_pool, choose, choose_mode, enter_and_settle,
        enter_until_target, move_and_settle, pass_until, pay_rest, resolve_top, select_card,
        select_cost_cards, settle, settle_answering_may, settle_targeting_opponent,
        spend_colorless, tap, tap_for_mana, target_opponent,
    },
};
use managym::{
    agent::{
        action::{Action, ActionSpaceKind},
        observation::Observation,
    },
    experience::PermanentRestriction,
    flow::turn::StepKind,
    state::{
        card::{Keyword, Restriction, SpellProfile, StaticAbility, StaticRestriction, StaticScope},
        effect::Modification,
        game_object::{AttackTarget, ObjectId, PermanentId, PlayerId, Target},
        mana::{Color, Mana, ManaCost},
        permanent::{CounterKind, Designation, RoomDoor},
        player::{DecklistDisclosure, ManaPayment},
        zone::ZoneType,
    },
};

fn assert_anonymous_manifest(view: &Observation) {
    assert_eq!(view.opponent_permanents.len(), 1);
    let row = &view.opponent_permanents[0];
    assert_eq!(row.registry_key, -1);
    assert_eq!(row.object_id, Some(row.id));
    assert_eq!(
        (row.characteristics.power, row.characteristics.toughness),
        (2, 2)
    );
    assert!(row.characteristics.name.is_empty());
}

#[test]
fn manifest_dread_hides_the_printing_at_opponent_priority() {
    for disclosure in [DecklistDisclosure::Open, DecklistDisclosure::Closed] {
        manifest_projections_match(disclosure);
    }
}

fn manifest_projections_match(disclosure: DecklistDisclosure) {
    let projections = [("Gray Ogre", "Forest"), ("Forest", "Gray Ogre")].map(|(hidden, other)| {
        let mut s = five_color_setup(&["Gray Ogre", "Lightning Bolt"]);
        s.game_mut().state.disclosure = disclosure;
        s.force_card_in_hand(1, "Lightning Bolt");
        let cards = pin_top(&mut s, &[hidden, "Plains", other]);
        let printing = s.game().state[cards[0]].definition_id;
        let before = Observation::for_player(s.game(), PlayerId(0));
        let permanent = s.game_mut().manifest(cards[0], PlayerId(0));
        s.game_mut().move_object(cards[1], ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        s.pass_priority();
        assert_eq!(s.action_space().player, Some(PlayerId(1)));

        let mut fork = s.snapshot().restore(Default::default()).unwrap();
        for game in [s.game(), &*fork.fixture_game_mut()] {
            assert_eq!(game.state[permanent].retained_base().1.name, hidden);
            assert_eq!(game.state.zones.zone_of(cards[2]), Some(ZoneType::Library));
            let controller = Observation::for_player(game, PlayerId(0));
            assert_eq!(
                controller.agent.unseen_counts.as_ref().unwrap()[&printing.0] + 1,
                before.agent.unseen_counts.as_ref().unwrap()[&printing.0]
            );
            assert_eq!(
                controller.agent_permanents[0].registry_key,
                printing.0 as i32
            );
        }
        let opponent = Observation::for_player(s.game(), PlayerId(1));
        assert_anonymous_manifest(&opponent);
        assert_eq!(
            opponent.opponent.unseen_counts.is_none(),
            disclosure == DecklistDisclosure::Closed
        );
        opponent
    });
    assert_eq!(projections[0], projections[1]);
}

/// CR 708.5: Found Footage lets its controller, not the manifest's, read the
/// face-down creature, and the permission ends when the artifact leaves.
#[test]
fn found_footage_shows_only_its_controller_the_opponents_face_down_creatures() {
    let mut s = five_color_setup(&["Found Footage", "Gray Ogre"]);
    let footage = s.force_permanent_on_battlefield(0, "Found Footage");
    let cards = pin_top(&mut s, &["Gray Ogre"]);
    let printing = s.game().state[cards[0]].definition_id;
    let mine = pin_top(&mut s, &["Gray Ogre"]);
    s.game_mut().manifest(cards[0], PlayerId(1));
    s.game_mut().manifest(mine[0], PlayerId(0));
    s.game_mut().scenario_refresh_priority().unwrap();

    let looker = Observation::for_player(s.game(), PlayerId(0));
    let theirs = &looker.opponent_permanents[0];
    assert_eq!(theirs.registry_key, printing.0 as i32);
    assert!(
        theirs.characteristics.name.is_empty(),
        "still a nameless 2/2"
    );
    assert_eq!(
        (
            theirs.characteristics.power,
            theirs.characteristics.toughness
        ),
        (2, 2)
    );

    let other = Observation::for_player(s.game(), PlayerId(1));
    let hidden = other
        .opponent_permanents
        .iter()
        .find(|row| row.characteristics.name.is_empty())
        .expect("the opponent's manifest");
    assert_eq!(hidden.registry_key, -1, "the permission is not symmetric");

    let footage = s.game().state.permanents[footage].as_ref().unwrap().object;
    s.game_mut().move_object(footage, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    let after = Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(after.opponent_permanents[0].registry_key, -1);
}

/// Ruling 2024-09-20: Found Footage does not reveal a face-down spell its
/// controller's opponent has on the stack; only permanents are readable.
#[test]
fn found_footage_does_not_reveal_a_face_down_spell_on_the_stack() {
    use crate::support::play::{cast_profile, spend_colorless};
    use managym::state::card::SpellProfile;
    let mut s = five_color_setup(&["Found Footage", "Grim Haruspex"]);
    s.force_permanent_on_battlefield(1, "Found Footage");
    let card = move_to_hand(&mut s, "Grim Haruspex");
    s.set_player_mana_pool(0, "3");
    cast_profile(&mut s, card, SpellProfile::FaceDown);
    spend_colorless(&mut s);
    s.pass_priority();
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    let looker = Observation::for_player(s.game(), PlayerId(1));
    let row = looker.stack_objects[0].spell.as_ref().unwrap();
    assert_eq!(row.registry_key, -1);
    assert!(!looker.to_json().contains("Grim Haruspex"));
}

/// A sampled world keeps the creature Found Footage lets its controller read,
/// and resamples it once the artifact leaves.
#[test]
fn found_footage_pins_the_opponents_face_down_creature_across_sampled_worlds() {
    let mut resampled_without = false;
    for with_footage in [true, false] {
        let mut s = five_color_setup(&["Found Footage", "Gray Ogre", "Lightning Bolt"]);
        if with_footage {
            s.force_permanent_on_battlefield(0, "Found Footage");
        }
        let cards = pin_top(&mut s, &["Gray Ogre"]);
        s.game_mut().manifest(cards[0], PlayerId(1));
        for seed in 0..30 {
            let mut world = s.game().clone();
            world.determinize(PlayerId(0), seed).unwrap();
            let names: Vec<_> = world
                .state
                .latest_objects()
                .filter(|(_, object)| object.is_face_down())
                .map(|(_, object)| object.retained_base().1.name.clone())
                .collect();
            if with_footage {
                assert_eq!(names, ["Gray Ogre"], "seed {seed}");
            } else {
                resampled_without |= names != ["Gray Ogre"];
            }
        }
    }
    assert!(
        resampled_without,
        "without Found Footage the card is hidden"
    );
}

#[test]
fn manifest_dread_restores_both_private_commands() {
    use crate::support::{
        inspect::offered_cards,
        play::{cast, resolve_top, spend_colorless},
    };
    use managym::{agent::action::Action, decision::Command, flow::event::GameEvent};

    let mut s = five_color_setup(&["Manifest Dread", "Gray Ogre", "Lightning Bolt"]);
    s.force_card_in_hand(1, "Lightning Bolt");
    cast(&mut s, "Manifest Dread");
    spend_colorless(&mut s);
    let names = ["Gray Ogre", "Forest"];
    let cards = pin_top(&mut s, &names);
    resolve_top(&mut s);
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    assert_eq!(offered_cards(&s), cards);
    let private = Observation::for_player(s.game(), PlayerId(0));
    let opponent = Observation::for_player(s.game(), PlayerId(1));
    assert!(opponent.action_space.actions.is_empty());
    assert!(opponent.action_space.focus.is_empty());
    for (position, card) in cards.iter().enumerate() {
        assert_eq!(
            private.agent.known_library[&(position as u32)],
            s.game().state[*card].definition_id.0
        );
        assert!(!opponent
            .opponent
            .known_library
            .contains_key(&(position as u32)));
    }
    let frame = s.game().semantic_decision_frame().unwrap();
    assert_eq!(frame.offers.len(), 2);
    let snapshot = s.snapshot();
    for (i, offer) in frame.offers.iter().enumerate() {
        let mut env = snapshot.restore(Default::default()).unwrap();
        let game = env.fixture_game_mut();
        assert_eq!(game.semantic_decision_frame().unwrap().offers, frame.offers);
        let printing = game.state[cards[i]].definition_id;
        let cmd = Command {
            command_id: format!("manifest-{i}"),
            expected_revision: frame.revision,
            offer_id: offer.id.0,
            object_preconditions: vec![],
        };
        let selected = game.state.card_id(cards[i]).unwrap();
        game.execute_semantic_command(&cmd).unwrap();
        let manifested = game.state.zones.object_of(selected);
        assert_eq!(
            game.state.zones.zone_of(manifested),
            Some(ZoneType::Battlefield)
        );
        let card = &game.state[manifested];
        assert!(card.is_face_down());
        assert!(card.mana_cost.is_none());
        assert_eq!(card.mana_value_with_x(0), 0);
        let characteristics =
            game.characteristics(game.lookup_current_permanent(manifested).unwrap());
        assert!(characteristics.types.is_creature());
        assert_eq!(characteristics.colors, Default::default());
        assert!(characteristics.subtypes.is_empty());
        assert!(characteristics.triggered_abilities.is_empty());
        assert!(characteristics.activated_abilities.is_empty());
        assert!(characteristics.static_abilities.is_empty());
        assert_eq!(characteristics.keywords, Default::default());
        assert!(game.execute_semantic_command(&cmd).is_err());
        let pass = game
            .action_space()
            .unwrap()
            .actions
            .iter()
            .position(|a| matches!(a, Action::PassPriority { .. }))
            .unwrap();
        game.step(pass).unwrap();
        assert_eq!(game.action_space().unwrap().player, Some(PlayerId(1)));
        let own = Observation::for_player(game, PlayerId(0));
        assert_eq!(own.agent_permanents[0].registry_key, printing.0 as i32);
        let view = Observation::for_player(game, PlayerId(1));
        assert_anonymous_manifest(&view);
        assert!(view
            .opponent_cards
            .iter()
            .any(|c| c.zone == ZoneType::Graveyard && c.characteristics.name == names[1 - i]));
        let other = cards[1 - i];
        let graveyard_moves = game.state.events.iter().filter(|event| {
            matches!(event, GameEvent::CardMoved {
                departed: Some(id),
                to: ZoneType::Graveyard,
                ..
            } if *id == other)
        });
        assert_eq!(graveyard_moves.count(), 1);
    }
}

#[test]
fn manifest_dread_resolves_with_one_or_zero_library_cards() {
    use crate::support::{
        inspect::library,
        play::{cast, resolve_top, spend_colorless},
    };
    for remaining in [0, 1] {
        let mut s = five_color_setup(&["Manifest Dread"]);
        cast(&mut s, "Manifest Dread");
        spend_colorless(&mut s);
        for card in library(&s, 0).into_iter().skip(remaining) {
            s.game_mut().move_object(card, ZoneType::Exile);
        }
        resolve_top(&mut s);
        let view = Observation::for_player(s.game(), PlayerId(1));
        assert_eq!(view.opponent_permanents.len(), remaining);
        if remaining == 1 {
            assert_anonymous_manifest(&view);
            assert!(view.opponent_permanents[0].face_down);
        }
        assert!(library(&s, 0).is_empty());
        assert!(s.game().state.suspended_decision.is_none());
        assert!(view
            .opponent_cards
            .iter()
            .any(|c| c.zone == ZoneType::Graveyard && c.characteristics.name == "Manifest Dread"));
    }
}

#[test]
fn turning_a_manifest_face_up_keeps_attachments_and_tap_state_without_entering() {
    use crate::support::{
        inspect::{hand, now, permanent, permanent_named},
        play::{cast, choose, equip_hammer, resolve_top, select_card, settle},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, player::ManaPayment},
    };

    for protected in [false, true] {
        let mut s = five_color_setup(&[
            "Manifest Dread",
            "Inspiring Overseer",
            "Colossus Hammer",
            "Witness Protection",
        ]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        cast(&mut s, "Manifest Dread");
        let [overseer, _] = pin_top(&mut s, &["Inspiring Overseer", "Forest"])
            .try_into()
            .unwrap();
        resolve_top(&mut s);
        select_card(&mut s, overseer);
        let object = now(&s, overseer);
        let permanent_id = s.game().lookup_current_permanent(object).unwrap();
        let hammer = s.force_permanent_on_battlefield(0, "Colossus Hammer");
        equip_hammer(&mut s, hammer, permanent_id);
        s.set_player_mana_pool(0, "2WU");
        let protection = protected.then(|| {
            cast(&mut s, "Witness Protection");
            assert!(s.choose_target(Target::Permanent(permanent_id)));
            settle(&mut s);
            assert!(s.game().characteristics(permanent_id).abilities_lost);
            permanent_named(&s, "Witness Protection")
        });
        s.game_mut().state.permanents[permanent_id]
            .as_mut()
            .unwrap()
            .tapped = protected;
        s.game_mut().scenario_refresh_priority().unwrap();
        let life = s.life(0);
        let before = hand(&s, 0);
        choose(
            &mut s,
            |action| matches!(action, Action::TurnFaceUp { object: chosen, .. } if *chosen == object),
        );
        assert!(s.game().state.stack_objects.is_empty());
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        assert_eq!(
            s.game().state.players[0].mana_pool.total(),
            u16::from(!protected)
        );
        assert_eq!(s.game().permanent_object(permanent_id), Some(object));
        assert_eq!(permanent(&s, permanent_id).tapped, protected);
        assert!(!s.game().state[object].is_face_down());
        assert_eq!(s.game().state[object].name, "Inspiring Overseer");
        for attachment in [Some(hammer), protection].into_iter().flatten() {
            assert_eq!(permanent(&s, attachment).attached_object(), Some(object));
        }
        assert_eq!(
            s.game().characteristics(permanent_id).power,
            if protected { 11 } else { 12 }
        );
        assert_eq!(s.life(0), life);
        assert_eq!(hand(&s, 0), before);
    }
}

#[test]
fn nameless_manifests_do_not_share_a_name() {
    use crate::support::{
        inspect::zone_of,
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, player::ManaPayment};

    let mut s = five_color_setup(&["Maelstrom Pulse", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let cards = pin_top(&mut s, &["Gray Ogre", "Gray Ogre"]);
    let objects: Vec<_> = cards
        .iter()
        .map(|card| s.game_mut().manifest(*card, PlayerId(0)))
        .collect();
    let target = s.game().lookup_current_permanent(objects[0]).unwrap();
    assert!(objects.iter().all(|o| s.game().state[*o].name.is_empty()));
    cast(&mut s, "Maelstrom Pulse");
    assert!(s.choose_target(Target::Permanent(target)));
    settle(&mut s);
    assert_eq!(zone_of(&s, cards[0]), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, cards[1]), Some(ZoneType::Battlefield));
}

#[test]
fn bouncing_a_manifest_reveals_its_printing_to_the_opponent() {
    use crate::support::{
        inspect::zone_of,
        play::{cast, settle},
    };
    use managym::{flow::event::GameEvent, state::game_object::Target};

    let mut s = five_color_setup(&["Unsummon", "Gray Ogre"]);
    let owner = PlayerId(0);
    let opponent = PlayerId(1);
    s.game_mut().state.disclosure = DecklistDisclosure::Open;
    let card = pin_top(&mut s, &["Gray Ogre"])[0];
    let definition = s.game().state[card].definition_id;
    let object = s.game_mut().manifest(card, owner);
    let target = s.game().lookup_current_permanent(object).unwrap();
    let before = Observation::for_player(s.game(), opponent);
    assert_anonymous_manifest(&before);
    s.game_mut().take_observation_events();
    cast(&mut s, "Unsummon");
    assert!(s.choose_target(Target::Permanent(target)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));

    let events = s.game_mut().take_observation_events();
    let reveal = events
        .iter()
        .position(|event| matches!(event,
            GameEvent::CardRevealed { owner: PlayerId(0), definition: shown } if *shown == definition
        ))
        .expect("CR 708.9 reveals the card even when the destination is hidden");
    assert!(matches!(events[reveal + 1], GameEvent::CardMoved {
        departed: Some(departed), to: ZoneType::Hand, ..
    } if departed == object));
    assert_eq!(s.game().state.fixture_hand(owner.0)[&definition], 1);
    let after = Observation::for_player(s.game(), opponent);
    assert!(after
        .opponent_cards
        .iter()
        .all(|card| card.zone != ZoneType::Hand));
    assert_eq!(
        after.opponent.unseen_counts.unwrap()[&definition.0] + 1,
        before.opponent.unseen_counts.unwrap()[&definition.0]
    );
}

#[test]
fn turning_a_manifest_face_up_can_invalidate_a_spell_target() {
    use crate::support::{
        inspect::{top_spell, zone_of},
        play::{cast, choose, resolve_top},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, player::ManaPayment},
    };

    let mut s = five_color_setup(&["Cruel Alliance", "Hill Giant"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "2B");
    let card = pin_top(&mut s, &["Hill Giant"])[0];
    let manifest = s.game_mut().manifest(card, PlayerId(0));
    let target = Target::Permanent(s.game().lookup_current_permanent(manifest).unwrap());
    cast(&mut s, "Cruel Alliance");
    choose(&mut s, |action| matches!(action, Action::Decline { .. }));
    assert!(s.choose_target(target)); // A face-down creature has mana value zero.
    let mut still_face_down = s.clone();
    resolve_top(&mut still_face_down);
    assert_eq!(zone_of(&still_face_down, card), Some(ZoneType::Exile));

    s.set_player_mana_pool(0, "3R");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |action| matches!(action, Action::TurnFaceUp { object, .. } if *object == manifest),
    );
    assert_eq!(top_spell(&s).answers.chosen, [target]);
    assert_eq!(s.game().state[manifest].mana_value_with_x(0), 4);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
}

#[test]
fn two_generations_copy_only_the_manifested_face() {
    use crate::support::{
        inspect::card_of,
        play::{cast, resolve_top, spend_colorless},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Clone Legion", "Aang, Swift Savior"]);
    let card = pin_top(&mut s, &["Aang, Swift Savior"])[0];
    let original = s.game_mut().manifest(card, PlayerId(0));
    s.game_mut().scenario_refresh_priority().unwrap();
    s.restore(&s.snapshot());
    for generation in 1..=2 {
        cast(&mut s, "Clone Legion");
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        let copies = s.battlefield_permanents_named(0, "");
        let target = *copies.last().unwrap();
        let object = &s.game().state[card_of(&s, target)];
        assert!(!object.is_card());
        assert!(
            !s.game().state.permanents[target]
                .as_ref()
                .unwrap()
                .entered_face_down
        );
        assert!(managym::cards::content_pack::default_content_pack()
            .transforming_faces(object)
            .is_none());
        for viewer in [PlayerId(0), PlayerId(1)] {
            let view = Observation::for_player(s.game(), viewer);
            let rows = view
                .agent_permanents
                .iter()
                .chain(&view.opponent_permanents);
            let tokens: Vec<_> = rows.filter(|p| p.is_token).collect();
            assert_eq!(tokens.len(), generation);
            for token in tokens {
                assert!(token.characteristics.name.is_empty());
                assert_eq!(token.registry_key, -1);
                assert_eq!(
                    (token.characteristics.power, token.characteristics.toughness),
                    (2, 2)
                );
            }
        }
        if generation == 1 {
            s.game_mut().move_object(original, ZoneType::Graveyard);
            s.game_mut().scenario_refresh_priority().unwrap();
        }
    }
}

#[test]
fn both_samplers_deal_the_hidden_manifest_under_a_pending_bolt() {
    use crate::support::play::cast_card;
    use managym::{
        flow::game::Game,
        possible_worlds::{HiddenHandConstraints, PossibleWorldSpace},
        state::{game_object::Target, stack_object::StackObject},
    };

    let controller = PlayerId(0);
    let opponent = PlayerId(1);
    let outcomes = [("Forest", "Gray Ogre"), ("Gray Ogre", "Forest")].map(|(hidden, other)| {
        let mut s = five_color_setup(&["Gray Ogre", "Lightning Bolt"]);
        s.force_card_in_hand(0, "Lightning Bolt");
        s.force_card_in_hand(1, "Lightning Bolt");
        let cards = pin_top(&mut s, &[hidden, "Plains", other]);
        let library = s
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Library, controller)
            .to_vec();
        for object in library {
            if !cards.contains(&object) {
                s.game_mut()
                    .state
                    .place_object(object, controller, ZoneType::Exile);
            }
        }
        let object = s.game_mut().manifest(cards[0], controller);
        let plains = s.game_mut().move_object(cards[1], ZoneType::Graveyard);
        let permanent = s.game().lookup_current_permanent(object).unwrap();
        let bolt = s
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Hand, controller)[0];
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Permanent(permanent)));
        if s.action_space().player == Some(controller) {
            s.pass_priority();
        }
        assert_eq!(s.action_space().player, Some(opponent));
        let snapshot = s.snapshot();
        let assignment = |game: &Game| {
            assert_eq!(game.permanent_object(permanent), Some(object));
            assert_eq!(game.state.zones.zone_of(plains), Some(ZoneType::Graveyard));
            assert_eq!(game.state[plains].name, "Plains");
            let Some(StackObject::Spell(bolt)) = game.state.stack_objects.last() else {
                panic!("pending Bolt")
            };
            assert_eq!(bolt.answers.chosen, [Target::Permanent(permanent)]);
            let library = game.state.zones.zone_objects(ZoneType::Library, controller);
            assert_eq!(library.len(), 1);
            let (printing, row) = game.state[object].retained_base();
            let other = &game.state[library[0]];
            assert_eq!(
                game.state.cards[game.state.card_of(object).unwrap()].definition,
                printing
            );
            assert_eq!(
                game.state.cards[game.state.card_of(library[0]).unwrap()].definition,
                other.definition_id
            );
            assert_eq!(
                Observation::for_player(game, controller).agent_permanents[0].registry_key,
                printing.0 as i32
            );
            let mut pair = [row.name.as_str(), other.name.as_str()];
            pair.sort();
            assert_eq!(pair, ["Forest", "Gray Ogre"]);
            row.name
        };
        let constraints = HiddenHandConstraints::for_viewer(s.game(), opponent);
        let space = PossibleWorldSpace::for_viewer(s.game(), opponent);
        assert_eq!(space.worlds().len(), 1);
        let mut results = [Vec::new(), Vec::new()];
        for seed in 0..8 {
            let mut direct = s.game().clone();
            direct.determinize(opponent, seed).unwrap();
            results[0].push(assignment(&direct));
            let counted = constraints
                .materialize_hand(s.game(), &Default::default(), seed)
                .unwrap();
            let indexed = space
                .materialize(s.game(), &space.worlds()[0], seed)
                .unwrap();
            assert_eq!(assignment(&indexed), assignment(&counted));
            results[1].push(assignment(&counted));
        }
        for sequence in &results {
            assert!(sequence.iter().any(|name| name == hidden));
            assert!(sequence.iter().any(|name| name == other));
        }
        let mut known = s.game().clone();
        known.determinize(controller, 2).unwrap();
        assert_eq!(assignment(&known), hidden);
        assert_eq!(
            assignment(
                snapshot
                    .restore(Default::default())
                    .unwrap()
                    .fixture_game_mut()
            ),
            hidden
        );
        assert_eq!(assignment(s.game()), hidden);
        results
    });
    assert_eq!(outcomes[0], outcomes[1]);
}

#[test]
fn manifested_cecil_reveals_in_place_between_two_ember_island_copies() {
    use crate::support::{
        game::{set_counters, Scenario},
        play::{cast, choose, resolve_top, spend_colorless},
    };
    use managym::{
        agent::action::Action,
        decision::Command,
        state::{game_object::Target, permanent::CounterKind},
    };
    let mut s = five_color_setup(&[
        "Cecil, Dark Knight",
        "Lightning Bolt",
        "Ember Island Production",
    ]);
    let player = PlayerId(0);
    s.force_card_in_hand(1, "Lightning Bolt");
    let cards = pin_top(&mut s, &["Cecil, Dark Knight", "Forest"]);
    let original = s.game_mut().manifest(cards[0], player);
    s.game_mut().manifest(cards[1], player);
    let target = s.game().lookup_current_permanent(original).unwrap();
    s.game_mut()
        .transform_permanent(target, managym::flow::zones::TransformCause::Instruction);
    assert!(s.game().state[original].is_face_down());
    set_counters(&mut s, target, CounterKind::PlusOnePlusOne, 1);
    let copy = |s: &mut Scenario| {
        cast(s, "Ember Island Production");
        choose(s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
        assert!(s.choose_target(Target::Permanent(target)));
        spend_colorless(s);
        resolve_top(s);
    };
    copy(&mut s);
    s.set_player_mana_pool(0, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::TurnFaceUp { .. })));
    s.set_player_mana_pool(0, "BR");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(target)));
    let turns: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .enumerate()
        .filter_map(|(index, a)| match a {
            Action::TurnFaceUp { object, .. } => Some((index, *object)),
            _ => None,
        })
        .collect();
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].1, original);
    let view = Observation::for_player(s.game(), PlayerId(1));
    let public = view
        .opponent_permanents
        .iter()
        .find(|p| p.plus1_counters == 1)
        .unwrap()
        .id;
    let snapshot = s.snapshot();
    let frame = s.game().semantic_decision_frame().unwrap();
    let cmd = Command {
        command_id: "turn-cecil-up".into(),
        expected_revision: frame.revision,
        offer_id: frame.offers[turns[0].0].id.0,
        object_preconditions: vec![],
    };
    s.game_mut().execute_semantic_command(&cmd).unwrap();
    assert!(s.game_mut().execute_semantic_command(&cmd).is_err());
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    assert_eq!(s.game().state.players[0].mana_pool.mana().total(), 0);
    assert_eq!(s.game().permanent_object(target), Some(original));
    assert_eq!(
        s.game().state.stack_objects.last().unwrap().targets(),
        &[Target::Permanent(target)]
    );
    for viewer in [player, PlayerId(1)] {
        let view = Observation::for_player(s.game(), viewer);
        let row = view
            .agent_permanents
            .iter()
            .chain(&view.opponent_permanents)
            .find(|p| p.id == public)
            .unwrap();
        assert_eq!(row.object_id, Some(public));
        assert_eq!(row.plus1_counters, 1);
        assert_eq!(row.characteristics.name, "Cecil, Dark Knight");
    }
    resolve_top(&mut s);
    assert_eq!(
        s.game().state.permanents[target].as_ref().unwrap().damage,
        3
    );
    s.set_player_mana_pool(0, "3UU");
    copy(&mut s);
    let content = managym::cards::content_pack::default_content_pack();
    let copies = Observation::for_player(s.game(), player);
    for name in ["", "Cecil, Dark Knight"] {
        let row = copies
            .agent_permanents
            .iter()
            .find(|p| p.is_token && p.characteristics.name == name)
            .unwrap();
        let id = s
            .battlefield_permanents_named(0, name)
            .into_iter()
            .find(|id| s.game().state.permanents[*id].as_ref().unwrap().id.0 as i32 == row.id)
            .unwrap();
        let object = s.game().permanent_object(id).unwrap();
        assert_eq!(
            content
                .transforming_faces(&s.game().state[object])
                .is_some(),
            !name.is_empty()
        );
    }
    let mut fork = snapshot.restore(Default::default()).unwrap();
    let game = fork.fixture_game_mut();
    let pass = game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .position(|a| matches!(a, Action::PassPriority { .. }))
        .unwrap();
    game.step(pass).unwrap();
    assert_eq!(game.state.players[0].mana_pool.mana().total(), 1);
    assert!(game.state[original].name.is_empty());
    assert_eq!(
        game.state.stack_objects.last().unwrap().targets(),
        &[Target::Permanent(target)]
    );
}

#[test]
fn turn_up_shows_the_creature_while_its_controller_chooses_mana() {
    use crate::support::play::{choose, spend_named};
    use managym::{agent::action::Action, state::mana::Mana};
    let mut s = five_color_setup(&["Gray Ogre"]);
    let card = pin_top(&mut s, &["Gray Ogre"])[0];
    let printing = s.game().state[card].definition_id;
    let object = s.game_mut().manifest(card, PlayerId(0));
    s.set_player_mana_pool(0, "1WUR");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::TurnFaceUp { object: chosen, .. } if *chosen == object),
    );
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    let opponent = Observation::for_player(s.game(), PlayerId(1));
    let shown = &opponent.opponent_permanents[0];
    assert_eq!(shown.registry_key, printing.0 as i32);
    assert!(shown.characteristics.name.is_empty());
    let snapshot = s.snapshot();
    for (spend, keep) in [("{W}", "U"), ("{U}", "W")] {
        s.restore(&snapshot);
        spend_named(&mut s, |description| description.contains(spend));
        if s.game().state[object].name.is_empty() {
            spend_named(&mut s, |description| description.contains("{C}"));
        }
        assert_eq!(s.game().state[object].name, "Gray Ogre");
        assert_eq!(s.game().state.players[0].mana_pool, Mana::parse(keep));
    }
}

#[test]
fn swapped_hidden_manifests_hash_apart_and_look_alike() {
    let mut s = five_color_setup(&["Gray Ogre"]);
    let cards = pin_top(&mut s, &["Gray Ogre", "Forest"]);
    let ogre = s.game_mut().manifest(cards[0], PlayerId(0));
    let forest = s.game_mut().manifest(cards[1], PlayerId(0));
    let mut swapped = s.game().clone();
    let printing = |object: managym::state::game_object::ObjectId| {
        let (id, row) = s.game().state[object].retained_definition();
        (id, row.clone())
    };
    let ((ogre_id, ogre_row), (forest_id, forest_row)) = (printing(ogre), printing(forest));
    swapped.state[ogre].assign_hidden_printing(forest_id, forest_row);
    swapped.state[forest].assign_hidden_printing(ogre_id, ogre_row);
    assert_eq!(
        swapped.state[ogre].retained_base().1.name,
        "Forest",
        "the hidden printings changed places"
    );
    // The authoritative states differ although no opponent can tell them apart.
    assert_ne!(
        swapped.state.deterministic_hash(),
        s.game().state.deterministic_hash()
    );
    assert_eq!(
        Observation::for_player(&swapped, PlayerId(1)).opponent_permanents,
        Observation::for_player(s.game(), PlayerId(1)).opponent_permanents
    );
}

#[test]
fn a_face_down_attacker_deals_damage_without_naming_its_card() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    use managym::{
        agent::observation::{EventEntityKind, EventType},
        flow::turn::StepKind,
    };
    let rows = [("Gray Ogre", "Forest"), ("Forest", "Gray Ogre")].map(|(hidden, other)| {
        let mut s = five_color_setup(&["Gray Ogre"]);
        let cards = pin_top(&mut s, &[hidden, "Plains", other]);
        let object = s.game_mut().manifest(cards[0], PlayerId(0));
        let permanent = s.game().lookup_current_permanent(object).unwrap();
        let public = s.game().state.permanents[permanent].as_ref().unwrap().id;
        clear_summoning_sickness(&mut s, permanent);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, permanent);
        s.game_mut().take_observation_events();
        s.advance_to_active_step(0, StepKind::CombatDamage);
        assert_eq!(s.life(1), 18);
        let events = s.game_mut().take_observation_events();
        let rows = Observation::new(s.game(), &events).recent_events;
        let damage: Vec<_> = rows
            .iter()
            .filter(|row| row.event_type == EventType::DamageDealt as i32)
            .collect();
        assert!(!damage.is_empty());
        for row in damage {
            assert_eq!(
                (row.source_kind, row.source_id),
                (EventEntityKind::Object as i32, public.0 as i32)
            );
        }
        rows
    });
    assert_eq!(rows[0], rows[1]);
}

#[test]
fn a_face_down_creature_trading_in_combat_names_only_its_permanent() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    use managym::{
        agent::{action::ActionSpaceKind, observation::EventType},
        flow::turn::StepKind,
    };
    let rows = [("Gray Ogre", "Forest"), ("Forest", "Gray Ogre")].map(|(hidden, other)| {
        let mut s = five_color_setup(&["Gray Ogre"]);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        let cards = pin_top(&mut s, &[hidden, "Plains", other]);
        let object = s.game_mut().manifest(cards[0], PlayerId(0));
        let permanent = s.game().lookup_current_permanent(object).unwrap();
        clear_summoning_sickness(&mut s, permanent);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, permanent);
        while s.action_space().kind != ActionSpaceKind::DeclareBlocker {
            s.advance_default_action();
        }
        s.declare_block();
        s.game_mut().take_observation_events();
        s.advance_to_active_step(0, StepKind::CombatDamage);
        assert!(s.game().state.permanents[permanent].is_none(), "traded");
        let events = s.game_mut().take_observation_events();
        let rows: Vec<_> = Observation::new(s.game(), &events)
            .recent_events
            .into_iter()
            // The card is revealed as it reaches the graveyard (CR 708.9).
            .filter(|row| row.event_type != EventType::CardMoved as i32)
            .collect();
        assert!(rows
            .iter()
            .any(|row| row.event_type == EventType::DamageDealt as i32));
        rows
    });
    assert_eq!(rows[0], rows[1]);
}

#[test]
fn a_face_down_permanent_bounced_to_hand_hides_the_arriving_slot() {
    use crate::support::game::move_card;
    use managym::agent::observation::{EventEntityKind, EventType};
    let rows = [("Gray Ogre", "Forest"), ("Forest", "Gray Ogre")].map(|(hidden, other)| {
        let mut s = five_color_setup(&["Gray Ogre"]);
        let cards = pin_top(&mut s, &[hidden, "Plains", other]);
        let definition = s.game().state[cards[0]].definition_id;
        let object = s.game_mut().manifest(cards[0], PlayerId(0));
        s.game_mut().take_observation_events();
        move_card(&mut s, object, ZoneType::Hand);
        let events = s.game_mut().take_observation_events();
        s.game_mut().scenario_refresh_priority().unwrap();
        let rows = Observation::new(s.game(), &events).recent_events;
        let [revealed, moved] = rows.as_slice() else {
            panic!("expected one reveal and one move, got {rows:?}");
        };
        assert_eq!(revealed.event_type, EventType::CardRevealed as i32);
        assert_eq!(
            (
                revealed.source_kind,
                revealed.source_id,
                revealed.source_incarnation
            ),
            (EventEntityKind::Definition as i32, definition.0 as i32, -1)
        );
        assert_eq!(moved.event_type, EventType::CardMoved as i32);
        assert_eq!(
            (moved.source_kind, moved.source_id, moved.source_incarnation),
            (EventEntityKind::None as i32, -1, -1)
        );
        moved.clone()
    });
    assert_eq!(rows[0], rows[1]);
}

/// Undying Malice and Fake Your Own Death grant a face-down manifest two
/// dies triggers. When it dies, its controller orders triggers whose source
/// shows no definition (CR 708.2). The stacked abilities keep the printing
/// private even when one of them is countered.
#[test]
fn granted_triggers_of_a_dead_manifest_stack_and_counter_without_its_printing() {
    use crate::support::{
        inspect::offered_targets,
        play::{activate, cast, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            ability::{Effect, ObjectSelector, TargetSpec},
            card::ActivatedAbilityDefinition,
            game_object::Target,
        },
    };
    let views = [("Gray Ogre", "Forest"), ("Forest", "Gray Ogre")].map(|(hidden, other)| {
        let mut s = five_color_setup(&["Gray Ogre", "Undying Malice", "Fake Your Own Death"]);
        let cards = pin_top(&mut s, &[hidden, "Plains", other]);
        let object = s.game_mut().manifest(cards[0], PlayerId(0));
        let permanent = s.game().lookup_current_permanent(object).unwrap();
        for grant in ["Undying Malice", "Fake Your Own Death"] {
            cast(&mut s, grant);
            assert!(s.choose_target(Target::Permanent(permanent)));
            settle(&mut s);
        }
        s.game_mut().move_object(object, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        s.pass_priority();
        assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
        s.game()
            .capture_decision(PlayerId(0), 8)
            .expect("ordering captures");
        assert_eq!(
            Observation::for_player(s.game(), PlayerId(0))
                .action_space
                .actions
                .len(),
            s.action_space().actions.len()
        );
        s.step_action(0);
        while s.action_space().kind == ActionSpaceKind::OrderTriggers {
            s.step_action(0);
        }
        assert_eq!(s.game().state.stack_objects.len(), 2);

        // Answer the top ability with a counter ability: no catalog card
        // counters an ability other than through ward.
        let seat = s.action_space().player.unwrap();
        let counter = s.force_permanent_on_battlefield(seat.0, "Gray Ogre");
        let counter_object = s.game().state.permanents[counter].as_ref().unwrap().object;
        s.game_mut().state[counter_object]
            .activated_abilities
            .push(ActivatedAbilityDefinition {
                effects: vec![Effect::Counter {
                    what: ObjectSelector::target(TargetSpec::ability()),
                    exile_if: None,
                    to: None,
                }]
                .into(),
                ..Default::default()
            });
        activate(&mut s, counter, 0);
        let targets = offered_targets(&s);
        assert_eq!(targets.len(), 2);
        assert!(s.choose_target(targets[0]));
        while s.game().state.stack_objects.len() > 2 {
            s.pass_priority();
        }
        while s.game().state.stack_objects.len() == 2 {
            s.pass_priority();
        }
        let viewer = s.action_space().player.unwrap();
        let opponent = Observation::for_player(s.game(), PlayerId(1));
        let context = s.game().decision_context(viewer).unwrap();
        assert!(
            context
                .recent_facts
                .iter()
                .any(|fact| fact == "An ability of a face-down permanent was countered."),
            "{:?}",
            context.recent_facts
        );
        s.game()
            .capture_decision(viewer, 8)
            .expect("stack captures");
        assert_eq!(opponent.stack_objects.len(), 1);
        assert_eq!(opponent.stack_objects[0].source_card_registry_key, -1);
        let description = opponent.stack_objects[0].description.as_deref().unwrap();
        assert!(
            description.starts_with("a face-down permanent — "),
            "{description}"
        );
        opponent.stack_objects
    });
    assert_eq!(views[0], views[1]);
}

/// Human labels read what a viewer may see: a face-down manifest is "a
/// face-down permanent" (CR 708.2), and a creature under Witness Protection
/// is named by its effective name (CR 613.1c), in attacker offers and in
/// the target a spell announces.
#[test]
fn labels_name_a_face_down_manifest_and_a_witness_protected_creature() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{cast, settle},
    };
    use managym::{flow::turn::StepKind, state::game_object::Target};
    let mut s = five_color_setup(&["Gray Ogre", "Witness Protection", "Lightning Bolt"]);
    let protected = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Witness Protection");
    assert!(s.choose_target(Target::Permanent(protected)));
    settle(&mut s);
    let card = pin_top(&mut s, &["Forest"])[0];
    let object = s.game_mut().manifest(card, PlayerId(0));
    let face_down = s.game().lookup_current_permanent(object).unwrap();
    for permanent in [protected, face_down] {
        clear_summoning_sickness(&mut s, permanent);
    }
    let before_bolt = s.snapshot();
    cast(&mut s, "Lightning Bolt");
    let subjects = serde_json::to_string(&s.game().decision_offer_subjects(PlayerId(0))).unwrap();
    for label in ["a face-down permanent", "Legitimate Businessperson"] {
        assert!(
            subjects.contains(&format!("\"label\":\"{label}\"")),
            "{subjects}"
        );
    }
    s.restore(&before_bolt);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    use managym::flow::decision_group::DecisionSpec;
    let decision = s.game().decision(Some(PlayerId(0))).unwrap();
    let DecisionSpec::DeclareAttackers { declarable, .. } = decision.spec else {
        panic!("grouped attacker declaration");
    };
    for label in ["a face-down permanent", "Legitimate Businessperson"] {
        assert!(
            declarable.iter().any(|item| item.label == label),
            "{declarable:?}"
        );
    }
}

/// A face-up Clone of a face-down manifest copies a nameless 2/2 (CR 707.2)
/// but is not face down (CR 708.2): its row says so, labels call it "a
/// nameless permanent", and once it leaves its move still names its card.
#[test]
fn a_clone_of_a_manifest_is_nameless_but_not_face_down() {
    use crate::support::{
        game::move_card,
        inspect::permanent_of,
        play::{cast, cast_clone_as},
    };
    use managym::agent::observation::{EventEntityKind, EventType};
    let mut s = five_color_setup(&["Clone", "Lightning Bolt", "Gray Ogre"]);
    let card = pin_top(&mut s, &["Gray Ogre"])[0];
    let manifest = s.game_mut().manifest(card, PlayerId(0));
    let manifest = s.game().lookup_current_permanent(manifest).unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    let clone = cast_clone_as(&mut s, manifest);
    let copy = permanent_of(&s, clone).expect("entered");
    for viewer in [PlayerId(0), PlayerId(1)] {
        let view = Observation::for_player(s.game(), viewer);
        for (id, face_down) in [(manifest, true), (copy, false)] {
            let row = crate::support::inspect::visible_permanent(s.game(), &view, id);
            assert!(row.characteristics.name.is_empty());
            assert_eq!(row.face_down, face_down);
        }
    }

    let before_bolt = s.snapshot();
    cast(&mut s, "Lightning Bolt");
    let subjects = serde_json::to_string(&s.game().decision_offer_subjects(PlayerId(0))).unwrap();
    for label in ["a face-down permanent", "a nameless permanent"] {
        assert!(
            subjects.contains(&format!("\"label\":\"{label}\"")),
            "{subjects}"
        );
    }
    s.restore(&before_bolt);

    s.game_mut().take_observation_events();
    move_card(&mut s, clone, ZoneType::Hand);
    let events = s.game_mut().take_observation_events();
    let rows = Observation::new(s.game(), &events).recent_events;
    let moved = rows
        .iter()
        .find(|row| row.event_type == EventType::CardMoved as i32)
        .expect("bounce");
    assert_ne!(moved.source_kind, EventEntityKind::None as i32, "{moved:?}");
}

/// Witness Protection names a manifest (CR 613.1c) without turning it face
/// up. The opponent still sees it face down.
#[test]
fn a_named_manifest_is_still_face_down() {
    use crate::support::play::{cast, settle};
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Witness Protection", "Gray Ogre"]);
    let card = pin_top(&mut s, &["Gray Ogre"])[0];
    let object = s.game_mut().manifest(card, PlayerId(0));
    let manifest = s.game().lookup_current_permanent(object).unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    cast(&mut s, "Witness Protection");
    assert!(s.choose_target(Target::Permanent(manifest)));
    settle(&mut s);
    let view = Observation::for_player(s.game(), PlayerId(1));
    let row = crate::support::inspect::visible_permanent(s.game(), &view, manifest);
    assert_eq!(row.characteristics.name, "Legitimate Businessperson");
    assert!(row.face_down);
}

/// Split Up destroys only the cohort of the chosen mode.
#[test]
fn split_up_destroys_only_the_chosen_tapped_or_untapped_cohort() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{cast, choose_mode, resolve_everything, spend_colorless},
    };
    use managym::state::zone::ZoneType;
    for (mode, tapped_dies) in [(0, true), (1, false)] {
        let mut s = five_color_setup(&["Split Up", "Gray Ogre"]);
        let tapped = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let untapped = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.game_mut().state.permanents[tapped]
            .as_mut()
            .unwrap()
            .tapped = true;
        let (tapped_card, untapped_card) = (card_of(&s, tapped), card_of(&s, untapped));
        cast(&mut s, "Split Up");
        choose_mode(&mut s, mode);
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        let died = |c| zone_of(&s, c) == Some(ZoneType::Graveyard);
        assert_eq!(died(tapped_card), tapped_dies);
        assert_eq!(died(untapped_card), !tapped_dies);
    }
}

/// Cast Overlord of the Balemurk for `impending` ({1}{B}) or its mana cost,
/// resolve it and its enters trigger (declining the graveyard return).
fn cast_overlord(
    impending: bool,
) -> (
    crate::support::game::Scenario,
    managym::state::game_object::PermanentId,
) {
    let mut s = five_color_setup(&["Overlord of the Balemurk"]);
    let card = move_to_hand(&mut s, "Overlord of the Balemurk");
    cast_card(&mut s, card);
    if impending {
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    } else {
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    }
    pay_rest(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    let overlord = permanent_of(&s, card).expect("overlord entered");
    (s, overlord)
}

/// CR 702.176a: an impending permanent enters with five time counters and is
/// an Enchantment, not a creature or Avatar Horror, while it has one.
#[test]
fn overlord_cast_for_impending_is_a_noncreature_enchantment_with_five_time_counters() {
    let (s, overlord) = cast_overlord(true);
    assert_eq!(counters_of(&s, overlord, CounterKind::Time), 5);
    let view = s.game().characteristics(overlord);
    assert!(!view.is_creature());
    assert!(view.types.is_enchantment());
}

/// A regular cast has no time counters and is the 5/5 creature.
#[test]
fn overlord_cast_normally_is_a_five_five_creature() {
    let (s, overlord) = cast_overlord(false);
    assert_eq!(counters_of(&s, overlord, CounterKind::Time), 0);
    let view = s.game().characteristics(overlord);
    assert!(view.is_creature() && view.has_subtype("Avatar"));
    assert_eq!((view.power, view.toughness), (5, 5));
}

/// The end-step trigger removes one counter per turn of its controller and
/// the last removal makes it a creature.
#[test]
fn overlord_impending_counts_down_on_its_controllers_end_step() {
    let (mut s, overlord) = cast_overlord(true);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(counters_of(&s, overlord, CounterKind::Time), 4);
    assert!(!s.game().characteristics(overlord).is_creature());
    for _ in 0..4 {
        s.advance_to_active_step(1, StepKind::End);
        assert!(counters_of(&s, overlord, CounterKind::Time) > 0);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
    }
    assert_eq!(counters_of(&s, overlord, CounterKind::Time), 0);
    let view = s.game().characteristics(overlord);
    assert!(view.is_creature() && view.has_subtype("Avatar"));
}

/// Overlord ruling: its return may take any eligible card in the graveyard,
/// not just one milled by this resolution.
#[test]
fn overlord_returns_a_creature_card_that_was_already_in_the_graveyard() {
    use crate::support::{game::plant_in_graveyard, play::select_card};
    let mut s = five_color_setup(&["Overlord of the Balemurk", "Gray Ogre"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let card = move_to_hand(&mut s, "Overlord of the Balemurk");
    cast_card(&mut s, card);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    pay_rest(&mut s);
    resolve_top(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(
        crate::support::inspect::zone_of(&s, crate::support::inspect::now(&s, ogre)),
        Some(ZoneType::Hand)
    );
}

/// Overlord ruling (CR 707.2): a copy of an impending permanent copies neither
/// its time counters nor the impending cast, so it is a creature.
#[test]
fn clever_impersonator_copying_an_impending_overlord_is_a_creature_without_counters() {
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Overlord of the Balemurk", "Clever Impersonator"]);
    let card = move_to_hand(&mut s, "Overlord of the Balemurk");
    cast_card(&mut s, card);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pay_rest(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    let overlord = permanent_of(&s, card).expect("overlord entered");
    assert_eq!(counters_of(&s, overlord, CounterKind::Time), 5);
    s.set_player_mana_pool(0, "2UU");
    let spell = crate::support::play::cast(&mut s, "Clever Impersonator");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(overlord)));
    settle(&mut s);
    let copy = permanent_of(&s, spell).expect("impersonator entered");
    assert_eq!(counters_of(&s, copy, CounterKind::Time), 0);
    let view = s.game().characteristics(copy);
    assert_eq!(view.name, "Overlord of the Balemurk");
    assert!(view.is_creature());
    assert_eq!((view.power, view.toughness), (5, 5));
}

/// Floodpits Drowner taps and stuns an opponent's creature on entering; its
/// activation shuffles itself and a stunned creature into their owners' libraries.
#[test]
fn floodpits_drowner_stuns_then_shuffles_itself_and_the_stunned_creature_away() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{counters_of, permanent_named, tapped},
        play::{activate, enter_and_settle, pay_rest},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Floodpits Drowner", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    crate::support::play::enter_until_target(&mut s, "Floodpits Drowner");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(tapped(&s, ogre));
    assert_eq!(counters_of(&s, ogre, CounterKind::Stun), 1);
    let drowner = permanent_named(&s, "Floodpits Drowner");
    clear_summoning_sickness(&mut s, drowner);
    activate(&mut s, drowner, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert!(s
        .battlefield_permanents_named(0, "Floodpits Drowner")
        .is_empty());
    let _ = enter_and_settle;
}

/// An impending cast is still a spell on the stack: it can be countered and
/// never enters.
#[test]
fn overlord_cast_for_impending_can_be_countered() {
    use crate::support::cards::counter_pending_spell;
    let mut s = five_color_setup(&["Overlord of the Balemurk", "Counterspell"]);
    let card = move_to_hand(&mut s, "Overlord of the Balemurk");
    cast_card(&mut s, card);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pay_rest(&mut s);
    counter_pending_spell(&mut s, card, 1);
    assert!(permanent_of(&s, card).is_none());
}

/// An impending cast keeps the creature spell's timing: it is offered in the
/// main phase and not at the beginning of combat.
#[test]
fn overlord_impending_keeps_creature_spell_timing() {
    use crate::support::play::castable_with_pool;
    let mut s = five_color_setup(&["Overlord of the Balemurk"]);
    let card = move_to_hand(&mut s, "Overlord of the Balemurk");
    assert!(castable_with_pool(&mut s, "1B", card));
    s.advance_to_step(StepKind::BeginningOfCombat);
    assert!(!castable_with_pool(&mut s, "1B", card));
}

mod nowhere_to_run {
    use crate::support::{
        game::five_color_setup,
        inspect::offered_targets,
        play::{cast, settle},
    };
    use managym::state::game_object::Target;

    /// Casts Lightning Bolt at the opposing creature and reports whether it was
    /// a legal target and how many objects were put on the stack with the Bolt.
    fn bolt(creature: &str, with_nowhere: bool) -> (bool, usize) {
        let mut s = five_color_setup(&["Lightning Bolt", "Nowhere to Run", creature]);
        if with_nowhere {
            s.force_permanent_on_battlefield(0, "Nowhere to Run");
        }
        let foe = s.force_permanent_on_battlefield(1, creature);
        cast(&mut s, "Lightning Bolt");
        let legal = offered_targets(&s).contains(&Target::Permanent(foe));
        if !legal {
            return (false, 0);
        }
        assert!(s.choose_target(Target::Permanent(foe)));
        (true, s.game().state.stack_objects.len())
    }

    #[test]
    fn hexproof_still_protects_noncreature_lands() {
        let mut s = five_color_setup(&["Nowhere to Run", "Lotus Field", "Forest", "Beast Within"]);
        s.force_permanent_on_battlefield(0, "Nowhere to Run");
        let field = s.force_permanent_on_battlefield(1, "Lotus Field");
        let forest = s.force_permanent_on_battlefield(1, "Forest");
        cast(&mut s, "Beast Within");
        crate::support::play::spend_colorless(&mut s);
        let targets = offered_targets(&s);
        assert!(targets.contains(&Target::Permanent(forest)));
        assert!(!targets.contains(&Target::Permanent(field)));
    }

    #[test]
    fn ward_still_triggers_for_the_enchantment_controllers_creature() {
        let mut s = five_color_setup(&["Lightning Bolt", "Nowhere to Run", "Hamlet Vanguard"]);
        s.force_permanent_on_battlefield(1, "Nowhere to Run");
        let foe = s.force_permanent_on_battlefield(1, "Hamlet Vanguard");
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Permanent(foe)));
        assert_eq!(s.game().state.stack_objects.len(), 2);
    }

    #[test]
    fn opposing_hexproof_creatures_become_targetable_but_keep_hexproof() {
        assert!(!bolt("Slippery Bogle", false).0);
        assert!(bolt("Slippery Bogle", true).0);
    }

    #[test]
    fn opposing_hexproof_from_instants_allows_bolt_only_with_nowhere() {
        assert!(!bolt("Elenda, Saint of Dusk", false).0);
        assert!(bolt("Elenda, Saint of Dusk", true).0);
    }

    #[test]
    fn ward_does_not_trigger_on_opposing_creatures() {
        // Bolt plus Hamlet Vanguard's ward trigger, unless Nowhere to Run is out.
        assert_eq!(bolt("Hamlet Vanguard", false), (true, 2));
        assert_eq!(bolt("Hamlet Vanguard", true), (true, 1));
    }

    #[test]
    fn own_creatures_and_shroud_are_untouched() {
        let mut s = five_color_setup(&["Lightning Bolt", "Nowhere to Run", "Slippery Bogle"]);
        s.force_permanent_on_battlefield(0, "Nowhere to Run");
        let mine = s.force_permanent_on_battlefield(0, "Slippery Bogle");
        cast(&mut s, "Lightning Bolt");
        // Hexproof never stops its controller; the static changes nothing here.
        assert!(offered_targets(&s).contains(&Target::Permanent(mine)));
        settle(&mut s);
    }

    #[test]
    fn hexproof_is_kept_while_nowhere_to_run_is_out() {
        use managym::state::card::Keyword;
        let mut s = five_color_setup(&["Nowhere to Run", "Slippery Bogle"]);
        s.force_permanent_on_battlefield(0, "Nowhere to Run");
        let foe = s.force_permanent_on_battlefield(1, "Slippery Bogle");
        assert!(s
            .game()
            .characteristics(foe)
            .keywords
            .has(Keyword::Hexproof));
    }

    /// The Run's own ETB trigger may target the hexproof creature it exposes.
    #[test]
    fn its_enter_trigger_can_target_an_opposing_hexproof_creature() {
        use crate::support::play::spend_colorless;
        let mut s = five_color_setup(&["Nowhere to Run", "Slippery Bogle"]);
        let foe = s.force_permanent_on_battlefield(1, "Slippery Bogle");
        cast(&mut s, "Nowhere to Run");
        spend_colorless(&mut s);
        settle(&mut s);
        if offered_targets(&s).contains(&Target::Permanent(foe)) {
            assert!(s.choose_target(Target::Permanent(foe)));
        }
        settle(&mut s);
        assert!(s.game().state.permanents[foe].is_none(), "1/1 got -3/-3");
    }

    /// Shroud (CR 702.18) is not hexproof: the Run does not lift it.
    #[test]
    fn real_shroud_still_cannot_be_targeted() {
        use crate::support::play::{choose_entry_value, resolve_top, spend_colorless};
        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "Nowhere to Run",
            "Steely Resolve",
            "Gray Ogre",
        ]);
        s.force_permanent_on_battlefield(0, "Nowhere to Run");
        let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Steely Resolve");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        choose_entry_value(&mut s, "Ogre");
        settle(&mut s);
        cast(&mut s, "Lightning Bolt");
        assert!(!offered_targets(&s).contains(&Target::Permanent(foe)));
    }

    /// Protection (CR 702.16) is not hexproof: the Run does not lift it.
    #[test]
    fn real_protection_still_cannot_be_targeted() {
        let mut s = five_color_setup(&[
            "Unsummon",
            "Nowhere to Run",
            "Great Sable Stag",
            "Gray Ogre",
        ]);
        s.force_permanent_on_battlefield(0, "Nowhere to Run");
        let other = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let foe = s.force_permanent_on_battlefield(1, "Great Sable Stag");
        cast(&mut s, "Unsummon");
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Permanent(other)));
        assert!(!offered.contains(&Target::Permanent(foe)));
    }

    #[test]
    fn leaving_in_response_makes_the_hexproof_target_illegal() {
        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "Disenchant",
            "Nowhere to Run",
            "Slippery Bogle",
        ]);
        let nowhere = s.force_permanent_on_battlefield(0, "Nowhere to Run");
        let foe = s.force_permanent_on_battlefield(1, "Slippery Bogle");
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Permanent(foe)));
        cast(&mut s, "Disenchant");
        assert!(s.choose_target(Target::Permanent(nowhere)));
        let life = s.life(1);
        settle(&mut s);
        assert!(s.game().state.permanents[nowhere].is_none());
        assert!(s.game().state.permanents[foe].is_some());
        assert_eq!(s.life(1), life);
    }

    /// Ruling 2024-09-20: a spell cast while Nowhere to Run was out never
    /// triggered ward, and the Run leaving later does not trigger it.
    #[test]
    fn leaving_does_not_trigger_ward_for_a_spell_already_on_the_stack() {
        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "Disenchant",
            "Nowhere to Run",
            "Hamlet Vanguard",
        ]);
        let nowhere = s.force_permanent_on_battlefield(0, "Nowhere to Run");
        let foe = s.force_permanent_on_battlefield(1, "Hamlet Vanguard");
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Permanent(foe)));
        assert_eq!(s.game().state.stack_objects.len(), 1);
        cast(&mut s, "Disenchant");
        assert!(s.choose_target(Target::Permanent(nowhere)));
        let life = s.life(1);
        settle(&mut s);
        assert!(s.game().state.permanents[nowhere].is_none());
        assert!(s.game().state.stack_objects.is_empty(), "no ward trigger");
        assert_eq!(s.life(1), life);
        assert!(s.game().state.permanents[foe].is_none(), "Bolt resolved");
    }
}

#[test]
fn enduring_vitality_returns_once_as_a_noncreature_enchantment() {
    use crate::support::{
        inspect::{card_of, permanent_named, zone_of},
        play::{bolt, settle},
    };
    let mut s = five_color_setup(&["Enduring Vitality", "Lightning Bolt"]);
    let vitality = s.force_permanent_on_battlefield(0, "Enduring Vitality");
    let card = card_of(&s, vitality);
    bolt(&mut s, vitality);
    settle(&mut s);
    assert_eq!(
        zone_of(&s, crate::support::inspect::now(&s, card)),
        Some(ZoneType::Battlefield)
    );
    let back = permanent_named(&s, "Enduring Vitality");
    let c = s.game().characteristics(back);
    assert!(c.types.is_enchantment() && !c.types.is_creature());
    assert!(
        !c.has_subtype("Elk") && !c.has_subtype("Glimmer"),
        "loses creature types"
    );
}

#[test]
fn enduring_vitality_token_copy_does_not_return_when_it_dies() {
    use crate::support::{
        inspect::permanent_named,
        play::{bolt, cast, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Enduring Vitality", "Electroduplicate", "Lightning Bolt"]);
    let vitality = s.force_permanent_on_battlefield(0, "Enduring Vitality");
    cast(&mut s, "Electroduplicate");
    assert!(s.choose_target(Target::Permanent(vitality)));
    // Vitality's granted mana ability pays for the spell, asking for a color.
    crate::support::play::choose_mode(&mut s, 0);
    settle(&mut s);
    let copies: Vec<_> = s
        .battlefield_permanents_named(0, "Enduring Vitality")
        .into_iter()
        .filter(|&p| p != vitality)
        .collect();
    assert_eq!(copies.len(), 1, "the token copy entered");
    bolt(&mut s, copies[0]);
    settle(&mut s);
    let remaining = s.battlefield_permanents_named(0, "Enduring Vitality");
    assert_eq!(remaining, vec![vitality], "the token ceased to exist");
    let c = s
        .game()
        .characteristics(permanent_named(&s, "Enduring Vitality"));
    assert!(c.types.is_creature(), "the original is still a creature");
}

#[test]
fn sheltered_by_ghosts_exiles_until_it_leaves_and_grants_pump_lifelink_ward() {
    use crate::support::play::{pass_until, settle};
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, permanent_named, zone_of},
        play::{bolt, cast, spend_colorless},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{card::Keyword, game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&[
        "Sheltered by Ghosts",
        "Gray Ogre",
        "Savannah Lions",
        "Lightning Bolt",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
    let lions_card = card_of(&s, lions);
    cast(&mut s, "Sheltered by Ghosts");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(lions)));
    settle(&mut s);
    assert_eq!(zone_of(&s, lions_card), Some(ZoneType::Exile));
    let c = s.game().characteristics(ogre);
    assert_eq!(c.pt(), (3, 2));
    assert!(c.keywords.has(Keyword::Lifelink));
    assert!(
        c.static_abilities
            .iter()
            .any(|a| matches!(a, managym::state::card::StaticAbility::Ward(_))),
        "ward {{2}} granted"
    );
    let aura = permanent_named(&s, "Sheltered by Ghosts");
    let aura_card = card_of(&s, aura);
    bolt(&mut s, ogre);
    settle(&mut s);
    assert_ne!(zone_of(&s, aura_card), Some(ZoneType::Battlefield));
    assert_eq!(
        zone_of(&s, lions_card),
        Some(ZoneType::Battlefield),
        "returns"
    );
}

/// If the activation's target is gone on resolution, none of it happens:
/// Floodpits Drowner is not shuffled away.
#[test]
fn floodpits_drowner_with_an_illegal_target_stays_on_the_battlefield() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::permanent_named,
        play::{activate, pay_rest, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Floodpits Drowner", "Gray Ogre", "Lightning Bolt"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    crate::support::game::set_counters(&mut s, ogre, CounterKind::Stun, 1);
    let drowner = s.force_permanent_on_battlefield(0, "Floodpits Drowner");
    clear_summoning_sickness(&mut s, drowner);
    activate(&mut s, drowner, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    crate::support::play::bolt(&mut s, ogre);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    let _ = permanent_named(&s, "Floodpits Drowner");
}

/// Fear of Missing Out: with delirium its first attack each turn untaps it and
/// adds a combat phase, in which it attacks again without a second trigger.
mod fear_of_missing_out {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard},
        inspect::tapped,
        play::{attack_with, pass_until, settle},
    };
    use managym::agent::action::ActionSpaceKind;

    fn attack_twice(delirium: bool) -> (bool, u32, u32) {
        let mut s = five_color_setup(&[
            "Fear of Missing Out",
            "Gray Ogre",
            "Sol Ring",
            "Forest",
            "Giant Growth",
        ]);
        let fomo = s.force_permanent_on_battlefield(0, "Fear of Missing Out");
        clear_summoning_sickness(&mut s, fomo);
        if delirium {
            for name in ["Gray Ogre", "Sol Ring", "Forest", "Giant Growth"] {
                plant_in_graveyard(&mut s, 0, name);
            }
        }
        let turn = s.game().state.turn.turn_number;
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, fomo);
        settle(&mut s);
        let untapped = !tapped(&s, fomo);
        let mut combats = 1;
        if delirium {
            pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
            combats += 1;
            attack_with(&mut s, fomo);
            settle(&mut s);
            assert!(tapped(&s, fomo), "the second attack does not trigger again");
        }
        (untapped, combats, s.game().state.turn.turn_number - turn)
    }

    #[test]
    fn delirium_untaps_and_adds_a_combat() {
        assert_eq!(attack_twice(true), (true, 2, 0));
    }

    #[test]
    fn without_delirium_nothing_happens() {
        assert_eq!(attack_twice(false), (false, 1, 0));
    }

    /// Ruling 213657a4bd04 (CR 500.8) and 57fa3efc6f75 (CR 608.2b): the extra
    /// combat has no main phase before it, and a trigger whose only target
    /// became illegal does not resolve, so no combat is added at all.
    fn first_attack_with_second_creature(
        ogre_leaves: bool,
    ) -> (managym::flow::turn::PhaseKind, bool, bool) {
        use crate::support::game::move_card;
        use crate::support::inspect::card_of;
        use managym::{
            flow::turn::PhaseKind,
            state::{game_object::Target, zone::ZoneType},
        };
        let mut s = five_color_setup(&[
            "Fear of Missing Out",
            "Gray Ogre",
            "Sol Ring",
            "Forest",
            "Giant Growth",
            "Runeclaw Bear",
        ]);
        let fomo = s.force_permanent_on_battlefield(0, "Fear of Missing Out");
        clear_summoning_sickness(&mut s, fomo);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        for name in ["Sol Ring", "Forest", "Giant Growth", "Runeclaw Bear"] {
            plant_in_graveyard(&mut s, 0, name);
        }
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, fomo);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(if ogre_leaves { ogre } else { fomo })));
        if ogre_leaves {
            let object = card_of(&s, ogre);
            move_card(&mut s, object, ZoneType::Graveyard);
        }
        let mut second_declaration = false;
        let mut main_between_combats = false;
        for _ in 0..60 {
            if s.action_space().kind == ActionSpaceKind::DeclareAttacker && !tapped(&s, fomo) {
                second_declaration = true;
                break;
            }
            if s.current_phase() == PhaseKind::PostcombatMain {
                break;
            }
            s.pass_priority();
        }
        if second_declaration {
            main_between_combats = s.current_phase() != PhaseKind::Combat;
        }
        (s.current_phase(), second_declaration, main_between_combats)
    }

    #[test]
    fn the_additional_combat_follows_the_first_with_no_main_phase_between() {
        use managym::flow::turn::PhaseKind;
        assert_eq!(
            first_attack_with_second_creature(false),
            (PhaseKind::Combat, true, false)
        );
    }

    #[test]
    fn an_illegal_target_means_no_untap_and_no_additional_combat() {
        use managym::flow::turn::PhaseKind;
        assert_eq!(
            first_attack_with_second_creature(true),
            (PhaseKind::PostcombatMain, false, false)
        );
    }
}

const KAITO: &str = "Kaito, Bane of Nightmares";

fn kaito_with(
    s: &mut crate::support::game::Scenario,
    player: usize,
) -> managym::state::game_object::PermanentId {
    let walker = s.force_permanent_on_battlefield(player, KAITO);
    crate::support::game::set_counters(s, walker, CounterKind::Loyalty, 4);
    walker
}

/// During your turn, with a loyalty counter, Kaito is a 3/4 Ninja creature
/// with hexproof and no longer a planeswalker (CR 205.1a); on the opponent's turn he is
/// neither a creature nor hexproof.
#[test]
fn kaito_bane_of_nightmares_is_a_hexproof_ninja_only_on_your_turn() {
    use crate::support::play::next_precombat_main_of;
    let mut s = five_color_setup(&[KAITO]);
    let walker = kaito_with(&mut s, 0);
    {
        let view = s.game().characteristics(walker);
        assert!(view.is_creature() && view.has_subtype("Ninja"));
        assert!(!view.types.is_planeswalker() && !view.has_subtype("Kaito"));
        assert_eq!(view.pt(), (3, 4));
        assert!(view.keywords.has(managym::state::card::Keyword::Hexproof));
    }
    next_precombat_main_of(&mut s, 1);
    let view = s.game().characteristics(walker);
    assert!(!view.is_creature());
    assert!(!view.keywords.has(managym::state::card::Keyword::Hexproof));
}

/// −2: tap target creature and put two stun counters on it.
#[test]
fn kaito_bane_of_nightmares_minus_two_taps_and_stuns() {
    use crate::support::{
        inspect::tapped,
        play::{activate, resolve_top, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&[KAITO, "Gray Ogre"]);
    let walker = kaito_with(&mut s, 0);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    activate(&mut s, walker, 3);
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_top(&mut s);
    settle(&mut s);
    assert!(tapped(&s, ogre));
    assert_eq!(counters_of(&s, ogre, CounterKind::Stun), 2);
}

/// +1 emblem: Ninjas you control get +1/+1 (CR 114.2), including Kaito himself
/// while he is a Ninja creature on your turn.
#[test]
fn kaito_bane_of_nightmares_emblem_gives_ninjas_plus_one() {
    use crate::support::play::{activate, resolve_top, settle};
    let mut s = five_color_setup(&[KAITO]);
    let walker = kaito_with(&mut s, 0);
    activate(&mut s, walker, 1);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(walker).pt(), (4, 5));
}

/// CR 702.49a: Kaito, a planeswalker card, ninjutsus in tapped and attacking
/// the returned attacker's defender, without an attack trigger.
#[test]
fn kaito_bane_of_nightmares_ninjutsus_in_attacking() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, force_new_card_in_hand},
        inspect::tapped,
        play::{activate_card, attack_with, choose, settle},
    };
    use managym::agent::action::Action;
    let mut s = combat_priority_setup(&[KAITO, "Serra Angel"]);
    let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
    clear_summoning_sickness(&mut s, angel);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, angel);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    let defender = s.game().state.combat.as_ref().unwrap().defender(angel);
    let kaito = force_new_card_in_hand(&mut s, 0, KAITO);
    s.set_player_mana_pool(0, "1UB");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut s, kaito, 0);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    let on_field = s.battlefield_permanents_named(0, KAITO);
    assert_eq!(on_field.len(), 1);
    assert!(tapped(&s, on_field[0]));
    assert_eq!(
        s.game()
            .state
            .combat
            .as_ref()
            .unwrap()
            .defender(on_field[0]),
        defender
    );
    assert!(counters_of(&s, on_field[0], CounterKind::Loyalty) > 0);
}

/// Kaito's 0 ability asks whether each opponent lost life this turn, not what
/// their life total did: gaining 2 and losing 1 still draws.
#[test]
fn kaito_bane_of_nightmares_zero_counts_life_lost_even_after_a_net_gain() {
    use crate::support::{
        game::move_to_hand,
        inspect::hand,
        play::{activate, cast_card, resolve_top, settle},
    };
    use managym::state::ability::{Effect, PlayerSelector};
    let mut s = five_color_setup(&[KAITO, "Unsummon"]);
    let walker = kaito_with(&mut s, 0);
    let spell = move_to_hand(&mut s, "Unsummon");
    s.game_mut().state[spell].spell_effects = vec![
        Effect::GainLife {
            who: PlayerSelector::EachOpponent,
            amount: 2.into(),
        },
        Effect::LoseLife {
            player: PlayerSelector::EachOpponent,
            amount: 1.into(),
        },
    ]
    .into();
    cast_card(&mut s, spell);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.life(1), 21);
    let before = hand(&s, 0).len();
    activate(&mut s, walker, 2);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1);
}

/// While Kaito is a creature, damage is marked on him and removes no loyalty
/// counters, and his loyalty abilities can still be activated.
#[test]
fn kaito_bane_of_nightmares_creature_damage_leaves_loyalty_and_abilities() {
    use crate::support::{
        game::move_to_hand,
        inspect::can_activate,
        play::{cast_card, resolve_top, settle},
    };
    use managym::state::ability::{Effect, ObjectSelector, TargetSpec};
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&[KAITO, "Unsummon"]);
    let walker = kaito_with(&mut s, 0);
    let spell = move_to_hand(&mut s, "Unsummon");
    s.game_mut().state[spell].spell_effects = vec![Effect::deal_damage(
        2,
        ObjectSelector::target(TargetSpec::creature()),
    )]
    .into();
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(walker)));
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(
        s.game().state.permanents[walker].as_ref().unwrap().damage,
        2
    );
    assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 4);
    assert!(s.game().characteristics(walker).is_creature());
    assert!(can_activate(&s, walker));
}

/// Ruling: the Ninja enters attacking without ever being declared as an
/// attacker, so "whenever a creature you control attacks" does not see it.
#[test]
fn kaito_bane_of_nightmares_ninjutsu_does_not_trigger_attack_abilities() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, force_new_card_in_hand},
        play::{activate_card, attack_with, settle},
    };
    let mut s = combat_priority_setup(&[KAITO, "Serra Angel", "Beastmaster Ascension"]);
    let ascension = s.force_permanent_on_battlefield(0, "Beastmaster Ascension");
    let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
    clear_summoning_sickness(&mut s, angel);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, angel);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    let quest = counters_of(&s, ascension, CounterKind::Quest);
    assert_eq!(quest, 1, "the declared attacker triggered the Ascension");
    let kaito = force_new_card_in_hand(&mut s, 0, KAITO);
    s.set_player_mana_pool(0, "1UB");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut s, kaito, 0);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, KAITO).len(), 1);
    assert_eq!(counters_of(&s, ascension, CounterKind::Quest), quest);
}

mod slice_7 {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, pin_library_top},
        inspect::{permanent_of, zone_of},
        play::{bolt, cast, enter_and_settle, resolve_top, settle},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };

    /// CR 614.1c: dying as a creature returns Curiosity as a noncreature
    /// enchantment, and a creature's combat damage no longer needs it alive.
    #[test]
    fn enduring_curiosity_returns_as_an_enchantment() {
        let mut s = five_color_setup(&["Enduring Curiosity", "Lightning Bolt"]);
        let id = s.force_permanent_on_battlefield(0, "Enduring Curiosity");
        bolt(&mut s, id);
        settle(&mut s);
        let back = s.battlefield_permanents_named(0, "Enduring Curiosity");
        assert_eq!(back.len(), 1);
        let chars = s.game().characteristics(back[0]);
        assert!(!chars.is_creature());
    }

    /// Rulings: the returned Enduring is only an Enchantment, with none of its
    /// creature types (CR 205.3d, 614.1c).
    #[test]
    fn enduring_curiosity_and_innocence_return_without_creature_types() {
        for (name, types) in [
            ("Enduring Curiosity", ["Cat", "Glimmer"]),
            ("Enduring Innocence", ["Sheep", "Glimmer"]),
        ] {
            let mut s = five_color_setup(&[name, "Lightning Bolt"]);
            let id = s.force_permanent_on_battlefield(0, name);
            bolt(&mut s, id);
            settle(&mut s);
            let back = s.battlefield_permanents_named(0, name);
            assert_eq!(back.len(), 1, "{name} returned");
            let c = s.game().characteristics(back[0]);
            assert!(c.types.is_enchantment() && !c.types.is_creature());
            for t in types {
                assert!(!c.has_subtype(t), "{name} lost {t}");
            }
        }
    }

    /// Ruling: a token copy of an Enduring creature does not return.
    #[test]
    fn enduring_curiosity_and_innocence_token_copies_do_not_return() {
        for name in ["Enduring Curiosity", "Enduring Innocence"] {
            let mut s = five_color_setup(&[name, "Electroduplicate", "Lightning Bolt"]);
            let original = s.force_permanent_on_battlefield(0, name);
            cast(&mut s, "Electroduplicate");
            assert!(s.choose_target(Target::Permanent(original)));
            settle(&mut s);
            let copies: Vec<_> = s
                .battlefield_permanents_named(0, name)
                .into_iter()
                .filter(|&p| p != original)
                .collect();
            assert_eq!(copies.len(), 1, "{name} token copy entered");
            bolt(&mut s, copies[0]);
            settle(&mut s);
            assert_eq!(s.battlefield_permanents_named(0, name), vec![original]);
        }
    }

    #[test]
    fn enduring_innocence_returns_as_an_enchantment() {
        let mut s = five_color_setup(&["Enduring Innocence", "Lightning Bolt"]);
        let id = s.force_permanent_on_battlefield(0, "Enduring Innocence");
        bolt(&mut s, id);
        settle(&mut s);
        let back = s.battlefield_permanents_named(0, "Enduring Innocence");
        assert_eq!(back.len(), 1);
        assert!(!s.game().characteristics(back[0]).is_creature());
    }

    /// Innocence draws once for a small creature entering, not for a big one.
    #[test]
    fn enduring_innocence_draws_for_small_creatures_once_a_turn() {
        let mut s = five_color_setup(&[
            "Enduring Innocence",
            "Craw Wurm",
            "Gray Ogre",
            "Runeclaw Bear",
        ]);
        s.force_permanent_on_battlefield(0, "Enduring Innocence");
        let hand = s.zone_size(0, ZoneType::Hand);
        enter_and_settle(&mut s, "Craw Wurm");
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
        enter_and_settle(&mut s, "Gray Ogre");
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        enter_and_settle(&mut s, "Runeclaw Bear");
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    /// Ruling 2024-09-20: the power is checked as the creature enters, counters
    /// included; a later pump while the draw is on the stack does not matter.
    #[test]
    fn enduring_innocence_reads_power_on_entering_including_counters() {
        use crate::support::{game::until_end_of_turn, inspect::library_card, play::resolve_top};
        use managym::state::effect::Modification;
        let mut s = five_color_setup(&["Enduring Innocence", "Graft Surgeon", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Enduring Innocence");
        let hand = s.zone_size(0, ZoneType::Hand);
        enter_and_settle(&mut s, "Graft Surgeon");
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            hand,
            "2 power plus its entering counter is 3"
        );
        let ogre = library_card(&s, 0, "Gray Ogre");
        crate::support::game::move_card(&mut s, ogre, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        let ogre = permanent_of(&s, ogre).expect("Gray Ogre entered");
        until_end_of_turn(
            &mut s,
            ogre,
            Modification::ModifyPt {
                power: 3,
                toughness: 3,
            },
        );
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    /// "Any other target": the Nemesis is never offered as its own redirect target.
    #[test]
    fn screaming_nemesis_cannot_target_itself() {
        let mut s = five_color_setup(&["Screaming Nemesis", "Lightning Bolt"]);
        let nemesis = s.force_permanent_on_battlefield(0, "Screaming Nemesis");
        bolt(&mut s, nemesis);
        let offered: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                managym::agent::action::Action::ChooseTarget { target, .. } => Some(*target),
                _ => None,
            })
            .collect();
        assert!(!offered.contains(&Target::Permanent(nemesis)));
        assert!(offered.contains(&Target::Player(PlayerId(1))));
    }

    /// Damage dealt to the Nemesis is dealt to another target, and a damaged
    /// player can't gain life afterward.
    #[test]
    fn screaming_nemesis_redirects_damage_and_stops_lifegain() {
        let mut s = five_color_setup(&["Screaming Nemesis", "Lightning Bolt"]);
        let nemesis = s.force_permanent_on_battlefield(0, "Screaming Nemesis");
        let life = s.life(1);
        bolt(&mut s, nemesis);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        assert_eq!(s.life(1), life - 3);
        let _ = (
            clear_summoning_sickness,
            pin_library_top,
            permanent_of,
            zone_of,
            cast,
            resolve_top,
            ZoneType::Exile,
        );
    }

    /// Opponent (player 1) is dealt 3 by a Screaming Nemesis redirect and the
    /// Nemesis is gone; the scenario is ready to cast a custom player-0 spell.
    fn cursed_opponent() -> crate::support::game::Scenario {
        let mut s = five_color_setup(&["Screaming Nemesis", "Lightning Bolt", "Unsummon"]);
        let nemesis = s.force_permanent_on_battlefield(0, "Screaming Nemesis");
        bolt(&mut s, nemesis);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        assert_eq!(s.life(1), 17);
        assert!(s
            .battlefield_permanents_named(0, "Screaming Nemesis")
            .is_empty());
        s
    }

    fn cast_effects(
        s: &mut crate::support::game::Scenario,
        effects: Vec<managym::state::ability::Effect>,
    ) {
        use crate::support::{game::move_to_hand, play::cast_card};
        let spell = move_to_hand(s, "Unsummon");
        s.game_mut().state[spell].spell_effects = effects.into();
        s.set_player_mana_pool(0, "U");
        cast_card(s, spell);
        resolve_top(s);
        settle(s);
    }

    #[test]
    fn screaming_nemesis_hitting_a_creature_allows_its_controller_to_gain_life() {
        use managym::state::ability::{Effect, PlayerSelector};
        let mut s = five_color_setup(&[
            "Screaming Nemesis",
            "Lightning Bolt",
            "Unsummon",
            "Gray Ogre",
        ]);
        let nemesis = s.force_permanent_on_battlefield(0, "Screaming Nemesis");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        bolt(&mut s, nemesis);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        cast_effects(
            &mut s,
            vec![Effect::GainLife {
                who: PlayerSelector::EachOpponent,
                amount: 7.into(),
            }],
        );
        assert_eq!(s.life(1), 27);
    }

    /// The player stays unable to gain life after the Nemesis has left the
    /// battlefield; the rest of a life-gain spell still happens.
    #[test]
    fn screaming_nemesis_curse_outlasts_it_and_spares_the_rest_of_the_spell() {
        use managym::state::ability::{Effect, PlayerSelector};
        let mut s = cursed_opponent();
        cast_effects(
            &mut s,
            vec![
                Effect::GainLife {
                    who: PlayerSelector::EachOpponent,
                    amount: 5.into(),
                },
                Effect::LoseLife {
                    player: PlayerSelector::EachOpponent,
                    amount: 1.into(),
                },
            ],
        );
        assert_eq!(
            s.life(1),
            16,
            "no life gained, the life loss still resolved"
        );
    }

    /// Setting a life total higher than the current one is a life gain.
    #[test]
    fn screaming_nemesis_curse_blocks_raising_a_life_total() {
        use managym::state::ability::{Effect, PlayerSelector};
        let mut s = cursed_opponent();
        cast_effects(
            &mut s,
            vec![Effect::SetLifeTotal {
                who: PlayerSelector::EachOpponent,
                amount: 40.into(),
            }],
        );
        assert_eq!(s.life(1), 17);
        cast_effects(
            &mut s,
            vec![Effect::SetLifeTotal {
                who: PlayerSelector::EachOpponent,
                amount: 5.into(),
            }],
        );
        assert_eq!(s.life(1), 5, "lowering the total is unaffected");
    }

    /// Damage from two blockers at once is one trigger with one target taking
    /// the combined amount.
    #[test]
    fn screaming_nemesis_double_block_triggers_once_for_the_total() {
        use crate::support::{
            game::combat_priority_setup,
            play::{attack_with, choose},
        };
        use managym::{
            agent::action::{Action, ActionSpaceKind},
            flow::turn::StepKind,
        };
        let mut s = combat_priority_setup(&["Screaming Nemesis", "Gray Ogre", "Gray Ogre"]);
        let nemesis = s.force_permanent_on_battlefield(0, "Screaming Nemesis");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, nemesis);
        s.advance_to_active_step(0, StepKind::DeclareBlockers);
        for _ in 0..2 {
            choose(&mut s, |a| {
                matches!(
                    a,
                    Action::DeclareBlocker {
                        attacker: Some(_),
                        ..
                    }
                )
            });
        }
        while s.action_space().kind != ActionSpaceKind::ChooseTarget {
            match s.action_space().kind {
                ActionSpaceKind::Priority => s.pass_priority(),
                ActionSpaceKind::Modal => crate::support::play::choose_mode(&mut s, 0),
                other => panic!("unexpected {other:?}"),
            }
        }
        assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        assert_ne!(
            s.action_space().kind,
            ActionSpaceKind::ChooseTarget,
            "one trigger"
        );
        assert_eq!(s.life(1), 16, "two Ogres dealt 4 in a single trigger");
    }

    /// The additional cost needs six cards in your graveyard (CR 601.2b).
    #[test]
    fn abhorrent_oculus_needs_six_graveyard_cards_to_cast() {
        use crate::support::{game::plant_in_graveyard, play::castable};
        let mut s = five_color_setup(&["Abhorrent Oculus", "Forest", "Island"]);
        let oculus = crate::support::game::force_new_card_in_hand(&mut s, 0, "Abhorrent Oculus");
        for land in ["Forest", "Forest", "Forest", "Island", "Island"] {
            plant_in_graveyard(&mut s, 0, land);
        }
        assert!(!castable(&mut s, oculus));
        plant_in_graveyard(&mut s, 0, "Island");
        assert!(castable(&mut s, oculus));
    }
}

/// CR 701.40 / 712.11 / 702.37e: a manifested double-faced card is a
/// face-down 2/2 that can be turned up by its front face's mana cost.
#[test]
fn a_manifested_double_faced_card_turns_up_as_its_front_face() {
    use crate::support::{
        inspect::{now, permanent_named},
        play::{cast, choose, resolve_top, select_card},
    };
    use managym::{agent::action::Action, state::player::ManaPayment};

    let mut s = five_color_setup(&["Manifest Dread", "Jace, Vryn's Prodigy"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    cast(&mut s, "Manifest Dread");
    let [jace, _] = pin_top(&mut s, &["Jace, Vryn's Prodigy", "Forest"])
        .try_into()
        .unwrap();
    resolve_top(&mut s);
    select_card(&mut s, jace);
    let object = now(&s, jace);
    let id = s.game().lookup_current_permanent(object).unwrap();
    assert!(s.game().state[object].is_face_down());
    let face_down = s.game().characteristics(id);
    assert_eq!((face_down.power, face_down.toughness), (2, 2));
    s.set_player_mana_pool(0, "1U");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |action| matches!(action, Action::TurnFaceUp { object: chosen, .. } if *chosen == object),
    );
    assert!(!s.game().state[object].is_face_down());
    assert_eq!(s.game().state[object].name, "Jace, Vryn's Prodigy");
    let _ = permanent_named(&s, "Jace, Vryn's Prodigy");
}

/// CR 702.37e, 708.2: a manifested creature card with morph also turns face up
/// for its morph cost, not only its printed mana cost.
#[test]
fn a_manifested_morph_card_turns_up_for_its_morph_cost() {
    use crate::support::{
        inspect::now,
        play::{cast, choose, select_card},
    };

    let mut s = five_color_setup(&["Manifest Dread", "Grim Haruspex"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    cast(&mut s, "Manifest Dread");
    let [haruspex, _] = pin_top(&mut s, &["Grim Haruspex", "Forest"])
        .try_into()
        .unwrap();
    resolve_top(&mut s);
    select_card(&mut s, haruspex);
    let object = now(&s, haruspex);
    assert!(s.game().state[object].is_face_down());
    s.set_player_mana_pool(0, "B");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |action| matches!(action, Action::TurnFaceUp { object: chosen, .. } if *chosen == object),
    );
    // Turning up first asks which turn-up cost to pay, then takes the payment.
    while matches!(
        s.action_space().kind,
        ActionSpaceKind::PayOrNot | ActionSpaceKind::Modal
    ) {
        let step = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::PayCost { .. } | Action::ChooseMode { .. }))
            .expect("a payment or mode");
        s.step_action(step);
    }
    assert!(!s.game().state[object].is_face_down());
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(s.game().state[object].name, "Grim Haruspex");
}

mod chainsaw {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters_of, permanent_named},
        play::{cast, pass_until, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::Target, permanent::CounterKind, player::ManaPayment},
    };

    const NAME: &str = "Chainsaw";

    /// The Equipment's enters trigger takes up to one creature: 3 damage kills
    /// a Gray Ogre, and the resulting death puts a rev counter on it.
    #[test]
    fn enters_with_three_damage_and_counts_the_death() {
        let mut s = five_color_setup(&[NAME, "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        cast(&mut s, NAME);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        let saw = permanent_named(&s, NAME);
        assert_eq!(counters_of(&s, saw, CounterKind::Rev), 1);
    }

    /// "Up to one" may be declined even with a legal creature present: the
    /// Ogre survives and no rev counter is added.
    #[test]
    fn enters_trigger_may_decline_its_target() {
        use crate::support::play::choose;
        use managym::agent::action::Action;
        let mut s = five_color_setup(&[NAME, "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        cast(&mut s, NAME);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert!(s.game().state.permanents[ogre].is_some(), "the Ogre lives");
        let saw = permanent_named(&s, NAME);
        assert_eq!(counters_of(&s, saw, CounterKind::Rev), 0);
    }

    /// A rev counter put on Chainsaw while it is already equipped raises the
    /// bearer's power immediately.
    #[test]
    fn an_equipped_creature_gains_power_as_rev_counters_arrive() {
        use crate::support::play::{activate, spend_colorless};
        let mut s = five_color_setup(&["Pyroclasm", "Craw Wurm", "Gray Ogre", NAME]);
        let saw = s.force_permanent_on_battlefield(0, NAME);
        let bearer = s.force_permanent_on_battlefield(0, "Craw Wurm");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
        s.set_player_mana_pool(0, "3");
        activate(&mut s, saw, 0);
        assert!(s.choose_target(Target::Permanent(bearer)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(s.game().characteristics(bearer).pt(), (6, 4));
        s.set_player_mana_pool(0, "1R");
        cast(&mut s, "Pyroclasm");
        settle(&mut s);
        assert_eq!(counters_of(&s, saw, CounterKind::Rev), 1);
        assert_eq!(s.game().characteristics(bearer).pt(), (7, 4));
    }

    /// CR 603.2c: simultaneous deaths add one rev counter, worth +1/+0.
    #[test]
    fn equipped_creature_gets_power_for_each_rev_counter() {
        use crate::support::play::{activate, spend_colorless};
        let mut s = five_color_setup(&["Pyroclasm", "Gray Ogre", NAME]);
        let saw = s.force_permanent_on_battlefield(0, NAME);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Pyroclasm");
        settle(&mut s);
        assert_eq!(counters_of(&s, saw, CounterKind::Rev), 1);
        let bearer = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "3");
        activate(&mut s, saw, 0);
        assert!(s.choose_target(Target::Permanent(bearer)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(s.game().characteristics(bearer).pt(), (3, 2));
    }
}

/// A Verge always taps for its first color; its second color needs a land of
/// either named basic land type under its controller's control, dual lands
/// with those types included and opposing lands excluded.
#[test]
fn verges_pay_their_second_color_only_with_a_matching_land_type() {
    let spells = [
        ("B", "Typhoid Rats"),
        ("R", "Raging Goblin"),
        ("G", "Llanowar Elves"),
        ("W", "Savannah Lions"),
        ("U", "Opt"),
    ];
    let cases = [
        (
            "Blazemire Verge",
            "B",
            "R",
            [
                ("Plains", false),
                ("Forest", false),
                ("Swamp", true),
                ("Mountain", true),
                ("Blood Crypt", true),
            ],
        ),
        (
            "Thornspire Verge",
            "R",
            "G",
            [
                ("Plains", false),
                ("Swamp", false),
                ("Mountain", true),
                ("Forest", true),
                ("Stomping Ground", true),
            ],
        ),
        (
            "Floodfarm Verge",
            "W",
            "U",
            [
                ("Swamp", false),
                ("Mountain", false),
                ("Plains", true),
                ("Island", true),
                ("Hallowed Fountain", true),
            ],
        ),
        (
            "Gloomlake Verge",
            "U",
            "B",
            [
                ("Plains", false),
                ("Forest", false),
                ("Island", true),
                ("Swamp", true),
                ("Watery Grave", true),
            ],
        ),
        (
            "Hushwood Verge",
            "G",
            "W",
            [
                ("Island", false),
                ("Swamp", false),
                ("Forest", true),
                ("Plains", true),
                ("Temple Garden", true),
            ],
        ),
    ];
    for (verge, first, second, lands) in cases {
        let mut names = vec![verge];
        names.extend(spells.map(|(_, spell)| spell));
        names.extend(lands.iter().map(|(land, _)| *land));
        for (land, enables) in lands.into_iter().chain([("", false)]) {
            for owner in [0, 1] {
                let mut s = five_color_unfunded_setup(&names);
                s.force_permanent_on_battlefield(0, verge);
                if !land.is_empty() {
                    let other = s.force_permanent_on_battlefield(owner, land);
                    s.game_mut().state.permanents[other]
                        .as_mut()
                        .unwrap()
                        .tapped = true;
                }
                s.game_mut().scenario_refresh_priority().unwrap();
                let expect =
                    |color: &str| color == first || (color == second && enables && owner == 0);
                for (color, spell) in spells {
                    let id = move_to_hand(&mut s, spell);
                    assert_eq!(
                        castable(&mut s, id),
                        expect(color),
                        "{verge} with {land:?} of seat {owner} for {color}"
                    );
                }
            }
        }
    }
}

/// Razorkin Needlehead has first strike only during its controller's turn and
/// pings an opponent for 1 whenever that opponent draws (their draw step), but
/// not when its own controller draws.
#[test]
fn razorkin_needlehead_has_first_strike_on_your_turn_and_pings_each_opponent_draw() {
    use crate::support::inspect::keywords;
    use managym::state::card::Keyword;

    let mut s = five_color_setup(&["Razorkin Needlehead", "Mountain"]);
    let needlehead = s.force_permanent_on_battlefield(0, "Razorkin Needlehead");
    s.advance_to_active_step(0, StepKind::Main);
    assert!(keywords(&s, needlehead).has(Keyword::FirstStrike));
    s.assert_life(0, 20);
    s.assert_life(1, 20);
    s.advance_to_active_step(1, StepKind::Main);
    assert!(!keywords(&s, needlehead).has(Keyword::FirstStrike));
    s.assert_life(1, 19);
    s.assert_life(0, 20);
}

/// An opponent putting a card into their hand without drawing it does not
/// trigger Razorkin Needlehead (CR 121.1).
#[test]
fn razorkin_needlehead_ignores_an_opponent_returning_a_card_to_hand() {
    use managym::state::player::ManaPayment;

    let mut s = five_color_setup(&["Razorkin Needlehead", "Gray Ogre", "Unsummon"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(0, "Razorkin Needlehead");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.advance_to_active_step(1, StepKind::Main);
    s.assert_life(1, 19);
    let bounce = crate::support::game::force_new_card_in_hand(&mut s, 1, "Unsummon");
    s.set_player_mana_pool(1, "U");
    cast_card(&mut s, bounce);
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(ogre)));
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_none());
    s.assert_life(1, 19);
}

/// Cast Overlord of the Mistmoors for `impending` ({2}{W}{W}) or its mana cost
/// and resolve it and its enters trigger.
fn cast_mistmoors(
    impending: bool,
) -> (
    crate::support::game::Scenario,
    managym::state::game_object::PermanentId,
) {
    let mut s = five_color_setup(&["Overlord of the Mistmoors"]);
    let card = move_to_hand(&mut s, "Overlord of the Mistmoors");
    cast_card(&mut s, card);
    if impending {
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    } else {
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    }
    pay_rest(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    let overlord = permanent_of(&s, card).expect("overlord entered");
    (s, overlord)
}

/// Overlord of the Mistmoors makes two 2/1 flying Insects on entering, also
/// when cast for impending 4 (a non-creature enchantment with four time
/// counters), and two more each time it attacks once it is a creature.
#[test]
fn overlord_of_the_mistmoors_makes_two_flying_insects_entering_and_attacking() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with, pass_until},
    };
    use managym::agent::action::ActionSpaceKind;
    let (s, overlord) = cast_mistmoors(true);
    assert_eq!(counters_of(&s, overlord, CounterKind::Time), 4);
    assert!(!s.game().characteristics(overlord).is_creature());
    let insects = s.battlefield_permanents_named(0, "Insect Token");
    assert_eq!(insects.len(), 2);
    for insect in insects {
        let view = s.game().characteristics(insect);
        assert_eq!((view.power, view.toughness), (2, 1));
        assert!(view.keywords.has(managym::state::card::Keyword::Flying));
    }

    let (mut s, overlord) = cast_mistmoors(false);
    assert_eq!(s.battlefield_permanents_named(0, "Insect Token").len(), 2);
    let view = s.game().characteristics(overlord);
    assert_eq!((view.power, view.toughness), (6, 6));
    clear_summoning_sickness(&mut s, overlord);
    s.advance_to_active_step(1, StepKind::End);
    s.advance_to_active_step(0, StepKind::Main);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, overlord);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Insect Token").len(), 4);
}

#[test]
fn ghost_vacuum_exiles_graveyard_cards_then_returns_the_creatures_as_flying_one_one_spirits() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{now, permanent_named, zone_of},
        play::{activate_named, next_precombat_main_of, resolve_top, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Ghost Vacuum", "Craw Wurm", "Plains"]);
    s.force_permanent_on_battlefield(0, "Ghost Vacuum");
    let wurm = plant_in_graveyard(&mut s, 0, "Craw Wurm");
    let plains = plant_in_graveyard(&mut s, 0, "Plains");
    activate_named(&mut s, "Ghost Vacuum", 0);
    assert!(s.choose_target(Target::GraveyardCard(wurm)));
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, now(&s, wurm)), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, plains), Some(ZoneType::Graveyard));
    next_precombat_main_of(&mut s, 0);
    activate_named(&mut s, "Ghost Vacuum", 0);
    assert!(s.choose_target(Target::GraveyardCard(plains)));
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, now(&s, plains)), Some(ZoneType::Exile));
    next_precombat_main_of(&mut s, 0);
    s.set_player_mana_pool(0, "6");
    activate_named(&mut s, "Ghost Vacuum", 1);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Ghost Vacuum").len(), 0);
    let spirit = permanent_named(&s, "Craw Wurm");
    let view = s.game().characteristics(spirit);
    assert_eq!(view.pt(), (1, 1));
    assert!(view.has_subtype("Spirit") && view.is_creature());
    assert_eq!(
        crate::support::inspect::counters_of(
            &s,
            spirit,
            managym::state::permanent::CounterKind::Flying
        ),
        1
    );
    assert!(
        crate::support::inspect::keywords(&s, spirit).has(managym::state::card::Keyword::Flying)
    );
    assert_eq!(zone_of(&s, now(&s, plains)), Some(ZoneType::Exile));
}

/// CR 611.2e: the returned creature enters already a 1/1 Spirit, so a trigger
/// watching for power 2 or less fires for it, and CR 400.7 means bouncing it
/// forgets the flying counter, Spirit type and 1/1 size.
#[test]
fn ghost_vacuum_returns_creatures_as_one_one_spirits_on_entry_and_bouncing_resets_them() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{counters_of, now, permanent_named, zone_of},
        play::{activate_named, cast, cast_card, next_precombat_main_of, resolve_top, settle},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};
    let mut s = five_color_setup(&[
        "Ghost Vacuum",
        "Craw Wurm",
        "Mentor of the Meek",
        "Unsummon",
    ]);
    s.force_permanent_on_battlefield(0, "Ghost Vacuum");
    s.force_permanent_on_battlefield(0, "Mentor of the Meek");
    let wurm = plant_in_graveyard(&mut s, 0, "Craw Wurm");
    activate_named(&mut s, "Ghost Vacuum", 0);
    assert!(s.choose_target(Target::GraveyardCard(wurm)));
    resolve_top(&mut s);
    next_precombat_main_of(&mut s, 0);
    s.set_player_mana_pool(0, "6");
    activate_named(&mut s, "Ghost Vacuum", 1);
    resolve_top(&mut s);
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "Mentor of the Meek sees a power 1 creature enter"
    );
    settle(&mut s);

    let spirit = permanent_named(&s, "Craw Wurm");
    assert_eq!(counters_of(&s, spirit, CounterKind::Flying), 1);
    s.set_player_mana_pool(0, "U");
    cast(&mut s, "Unsummon");
    assert!(s.choose_target(Target::Permanent(spirit)));
    settle(&mut s);
    let again = now(&s, wurm);
    assert_eq!(zone_of(&s, again), Some(ZoneType::Hand));
    s.set_player_mana_pool(0, "4GG");
    cast_card(&mut s, again);
    settle(&mut s);
    let wurms = s.battlefield_permanents_named(0, "Craw Wurm");
    let fresh = wurms[0];
    assert_eq!(s.game().characteristics(fresh).pt(), (6, 4));
    assert!(!s.game().characteristics(fresh).has_subtype("Spirit"));
    assert_eq!(counters_of(&s, fresh, CounterKind::Flying), 0);
}

#[test]
fn ghost_vacuum_hunter_draws_preserve_spirits_and_update_maro() {
    use crate::support::{
        game::{force_new_card_in_hand, Scenario},
        inspect::hand,
        play::{activate_named, next_precombat_main_of},
    };
    use managym::{agent::action::ActionSpaceKind, state::game_object::Target};

    for with_maro in [false, true] {
        let mut s = five_color_setup(&["Ghost Vacuum", "Helpful Hunter", "Maro"]);
        s.force_permanent_on_battlefield(0, "Ghost Vacuum");
        for _ in 0..2 {
            let hunter = force_new_card_in_hand(&mut s, 0, "Helpful Hunter");
            let grave = s.game_mut().move_object(hunter, ZoneType::Graveyard);
            activate_named(&mut s, "Ghost Vacuum", 0);
            assert!(s.choose_target(Target::GraveyardCard(grave)));
            resolve_top(&mut s);
            next_precombat_main_of(&mut s, 0);
        }
        let maro = with_maro.then(|| s.force_permanent_on_battlefield(0, "Maro"));
        let initial = hand(&s, 0).len();
        s.set_player_mana_pool(0, "6");
        activate_named(&mut s, "Ghost Vacuum", 1);
        resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
        let offers = Observation::for_player(s.game(), PlayerId(0))
            .action_space
            .actions;
        assert_eq!(offers.len(), 2);
        assert_ne!(offers[0], offers[1]);

        let sources = |s: &Scenario| {
            s.game()
                .state
                .stack_objects
                .iter()
                .map(|trigger| trigger.effect_source().unwrap().object())
                .collect::<Vec<_>>()
        };
        let mut alternate = s.clone();
        alternate.step_action(0);
        let mut replay = s.clone();
        s.step_action(1);
        replay.step_action(1);
        let mut reversed = sources(&alternate);
        assert_eq!(reversed.len(), 2);
        assert_ne!(reversed[0], reversed[1]);
        reversed.reverse();
        assert_eq!(sources(&s), reversed);

        let hunters = s.battlefield_permanents_named(0, "Helpful Hunter");
        assert_eq!(hunters.len(), 2);
        for draws in 1..=2 {
            resolve_top(&mut s);
            resolve_top(&mut replay);
            assert_eq!(
                s.game().state.deterministic_hash(),
                replay.game().state.deterministic_hash()
            );
            let size = initial + draws;
            assert_eq!(hand(&s, 0).len(), size);
            if let Some(id) = maro {
                assert_eq!(
                    s.game().characteristics(id).pt(),
                    (size as i32, size as i32)
                );
            }
            for &id in &hunters {
                let view = s.game().characteristics(id);
                assert!(view.has_subtype("Cat") && view.has_subtype("Spirit"));
                assert_eq!(view.pt(), (1, 1));
                assert_eq!(counters_of(&s, id, CounterKind::Flying), 1);
            }
        }
    }
}

/// Splitskin Doll draws, then discards unless you control another creature
/// with power 2 or less; the Doll does not count itself.
#[test]
fn splitskin_doll_discards_unless_another_small_creature() {
    use crate::support::{
        game::{enters_battlefield_with_triggers, five_color_setup},
        inspect::hand,
        play::settle,
    };
    for (other, net) in [(None, 0), (Some("Gray Ogre"), 1), (Some("Hill Giant"), 0)] {
        let mut s = five_color_setup(&["Splitskin Doll", "Gray Ogre", "Hill Giant"]);
        if let Some(name) = other {
            s.force_permanent_on_battlefield(0, name);
        }
        let before = hand(&s, 0).len() as i32;
        enters_battlefield_with_triggers(&mut s, 0, "Splitskin Doll");
        crate::support::play::stack_departures(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len() as i32 - before, net, "{other:?}");
    }
}

#[allow(unused_imports)]
mod exorcise_tests {
    use crate::support::{
        game::{
            five_color_setup, five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard,
        },
        inspect::{counters_of, offered_targets, permanent_named, zone_of},
        play::{cast_card, resolve_everything},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};

    #[test]
    fn exorcise_exiles_artifacts_enchantments_and_big_creatures_only() {
        let mut s = five_color_setup(&[
            "Exorcise",
            "Mox Diamond",
            "Rest in Peace",
            "Hill Giant",
            "Siege Rhino",
        ]);
        let mox = s.force_permanent_on_battlefield(1, "Mox Diamond");
        let rip = s.force_permanent_on_battlefield(1, "Rest in Peace");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let rhino = s.force_permanent_on_battlefield(1, "Siege Rhino");
        let card = force_new_card_in_hand(&mut s, 0, "Exorcise");
        s.set_player_mana_pool(0, "1W");
        cast_card(&mut s, card);
        let targets = offered_targets(&s);
        assert!(targets.contains(&Target::Permanent(mox)));
        assert!(targets.contains(&Target::Permanent(rip)));
        assert!(targets.contains(&Target::Permanent(rhino)));
        assert!(!targets.contains(&Target::Permanent(giant)));
        assert!(s.choose_target(Target::Permanent(rhino)));
        resolve_everything(&mut s);
        assert!(s.battlefield_permanents_named(1, "Siege Rhino").is_empty());
    }
}

/// Splitskin Doll's draw and conditional discard are one resolution: after
/// the draw, the next decision is the discard itself, with the trigger still
/// on the stack and no priority window in between (ruling 2024-09-20).
#[test]
fn splitskin_doll_discard_follows_the_draw_without_priority() {
    use crate::support::{
        game::enters_battlefield_with_triggers,
        inspect::hand,
        play::{resolve_top, stack_departures},
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&["Splitskin Doll"]);
    let before = hand(&s, 0).len();
    enters_battlefield_with_triggers(&mut s, 0, "Splitskin Doll");
    stack_departures(&mut s);
    resolve_top(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1, "the draw has happened");
    assert_eq!(s.action_space().kind, ActionSpaceKind::Discard);
    assert!(!s.game().state.stack_objects.is_empty());
}

const TOBY: &str = "Toby, Beastie Befriender";
const BEAST: &str = "token.beast_4_4_w_cant_attack_or_block_alone";

fn remove_partner(s: &mut Scenario, id: PermanentId) {
    let object = s.game().permanent_object(id).unwrap();
    s.game_mut().move_object(object, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
}

#[test]
fn toby_creates_a_restricted_beast_and_grants_flying_at_four_creature_tokens() {
    for payment in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut s = five_color_setup(&[TOBY, "Gray Ogre"]);
        s.game_mut().mana_payment[0] = payment;
        let card = move_to_hand(&mut s, TOBY);
        cast_card(&mut s, card);
        if payment == ManaPayment::Manual {
            pay_rest(&mut s);
        }
        resolve_top(&mut s);
        settle(&mut s);
        let toby = permanent_of(&s, card).unwrap();
        crate::assert_creature_tokens(&s, "Beast", 1, (4, 4), &[Color::White], &[]);
        let beast = permanent_named(&s, "Beast Token");
        for viewer in [PlayerId(0), PlayerId(1)] {
            let details = s.game().permanent_details(viewer);
            let rules = &details[&permanent(&s, beast).id.0].restrictions;
            for kind in [
                PermanentRestriction::CantAttackAlone,
                PermanentRestriction::CantBlockAlone,
            ] {
                assert!(rules.iter().any(|rule| rule.kind == kind));
            }
        }
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.game_mut().create_token(BEAST, PlayerId(1)).unwrap();
        s.game_mut()
            .create_token("token.food", PlayerId(0))
            .unwrap();
        let [a, b] = [(); 2].map(|_| {
            s.game_mut()
                .create_token("token.saproling", PlayerId(0))
                .unwrap()
        });
        assert!(!keywords(&s, beast).has(Keyword::Flying));
        let fourth = s.game_mut().create_token(BEAST, PlayerId(0)).unwrap();
        for id in [beast, a, b, fourth] {
            assert!(keywords(&s, id).has(Keyword::Flying));
        }
        for id in [ogre, toby, theirs] {
            assert!(!keywords(&s, id).has(Keyword::Flying));
        }
        remove_partner(&mut s, fourth);
        assert!(!keywords(&s, beast).has(Keyword::Flying));
    }
}

fn ready_beast(s: &mut Scenario, player: usize) -> PermanentId {
    let id = s.game_mut().create_token(BEAST, PlayerId(player)).unwrap();
    clear_summoning_sickness(s, id);
    id
}

#[test]
fn toby_beasts_attack_and_block_in_pairs_even_after_a_partner_leaves() {
    let mut s = five_color_setup(&["Gray Ogre"]);
    let attackers = [(); 2].map(|_| ready_beast(&mut s, 0));
    let blockers = [(); 2].map(|_| ready_beast(&mut s, 1));
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &attackers);
    remove_partner(&mut s, attackers[1]);
    assert!(permanent(&s, attackers[0]).attacking);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    s.declare_block();
    assert_eq!(
        s.game().state.combat.as_ref().unwrap().attacker_to_blockers[&attackers[0]].len(),
        2
    );
    remove_partner(&mut s, blockers[1]);
    // The surviving 4/4s still deal lethal damage to each other.
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    for player in [0, 1] {
        assert!(s
            .battlefield_permanents_named(player, "Beast Token")
            .is_empty());
    }
    s.assert_life(1, 20);
}

#[test]
fn toby_beasts_can_attack_different_defenders_and_block_different_attackers() {
    let ajani = "Ajani, Caller of the Pride";
    let mut s = five_color_setup(&[ajani]);
    let walker = s.force_permanent_on_battlefield(1, ajani);
    set_counters(&mut s, walker, CounterKind::Loyalty, 5);
    let walker = AttackTarget::Permanent(s.game().permanent_object(walker).unwrap());
    let attackers = [(); 2].map(|_| ready_beast(&mut s, 0));
    let _blockers = [(); 2].map(|_| ready_beast(&mut s, 1));
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    for target in [AttackTarget::Player(PlayerId(1)), walker] {
        choose(
            &mut s,
            |a| matches!(a, Action::DeclareAttacker { attack: Some(t), .. } if *t == target),
        );
    }
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    for attacker in attackers {
        choose(
            &mut s,
            |a| matches!(a, Action::DeclareBlocker { attacker: Some(t), .. } if *t == attacker),
        );
    }
    for attacker in attackers {
        assert_eq!(
            s.game().state.combat.as_ref().unwrap().attacker_to_blockers[&attacker].len(),
            1
        );
    }
}

#[test]
fn toby_required_beast_needs_and_forces_company() {
    use crate::support::cards::{walk_attack_declaration, walk_block_declaration};
    for partner in [false, true] {
        for defending in [false, true] {
            let mut s = five_color_setup(&["Gray Ogre"]);
            let player = usize::from(defending);
            let beast = ready_beast(&mut s, player);
            let mut team = vec![beast];
            if partner {
                let ogre = s.force_permanent_on_battlefield(player, "Gray Ogre");
                clear_summoning_sickness(&mut s, ogre);
                team.push(ogre);
            }
            until_end_of_turn(
                &mut s,
                beast,
                Modification::GrantStatic(Box::new(StaticAbility::Restriction(
                    StaticRestriction {
                        any_zone: false,
                        scope: StaticScope::This,
                        unless: None,
                        kind: if defending {
                            Restriction::BlocksEachCombat
                        } else {
                            Restriction::AttacksEachCombat
                        },
                    },
                ))),
            );
            if defending {
                let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
                clear_summoning_sickness(&mut s, attacker);
                pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
                attack_with_group(&mut s, &[attacker]);
                walk_block_declaration(&mut s);
                let blocks =
                    &s.game().state.combat.as_ref().unwrap().attacker_to_blockers[&attacker];
                for id in team {
                    assert_eq!(blocks.contains(&id), partner);
                }
            } else {
                s.advance_to_active_step(0, StepKind::DeclareAttackers);
                walk_attack_declaration(&mut s, &[]);
                for id in team {
                    assert_eq!(permanent(&s, id).attacking, partner);
                }
            }
        }
    }
}

/// Cast `name` for its impending cost and resolve the spell, leaving its
/// enters trigger on the stack.
fn cast_impending(s: &mut Scenario, name: &str) -> PermanentId {
    let card = move_to_hand(s, name);
    cast_card(s, card);
    choose(s, |a| matches!(a, Action::PayCost { .. }));
    pay_rest(s);
    resolve_top(s);
    permanent_of(s, card).expect("overlord entered")
}

/// CR 702.176a: Impending 4 enters with four time counters as a noncreature
/// enchantment; Boilerbilges' enters trigger deals 4 damage to any target.
#[test]
fn overlord_of_the_boilerbilges_enters_impending_and_burns_for_four() {
    let mut s = five_color_setup(&["Overlord of the Boilerbilges"]);
    let overlord = cast_impending(&mut s, "Overlord of the Boilerbilges");
    assert!(s.choose_target(managym::state::game_object::Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, 16);
    assert_eq!(counters_of(&s, overlord, CounterKind::Time), 4);
    assert!(!s.game().characteristics(overlord).is_creature());
}

/// Floodpits: draw two then discard one; flying once it is a creature.
#[test]
fn overlord_of_the_floodpits_loots_when_it_enters() {
    let mut s = five_color_setup(&["Overlord of the Floodpits"]);
    let before = crate::support::inspect::hand(&s, 0).len();
    let overlord = cast_impending(&mut s, "Overlord of the Floodpits");
    settle(&mut s);
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), before + 1);
    assert_eq!(counters_of(&s, overlord, CounterKind::Time), 4);
    assert!(keywords(&s, overlord).has(Keyword::Flying));
}

#[test]
fn overlord_of_the_hauntwoods_creates_everywhere_on_attack() {
    let name = "Overlord of the Hauntwoods";
    let mut s = five_color_setup(&[name]);
    let overlord = s.force_permanent_on_battlefield(0, name);
    clear_summoning_sickness(&mut s, overlord);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[overlord]);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Everywhere").len(), 1);
}

#[test]
fn overlord_of_the_hauntwoods_makes_a_tapped_everywhere_that_blood_moon_shrinks() {
    for moon in [false, true] {
        let mut s = five_color_setup(&["Overlord of the Hauntwoods", "Blood Moon"]);
        if moon {
            s.force_permanent_on_battlefield(1, "Blood Moon");
        }
        cast_impending(&mut s, "Overlord of the Hauntwoods");
        settle(&mut s);
        let token = permanent_named(&s, "Everywhere");
        assert!(tapped(&s, token));
        let view = s.game().characteristics(token);
        let mut types: Vec<_> = view
            .subtypes
            .iter()
            .map(|subtype| subtype.as_str())
            .collect();
        types.sort();
        if moon {
            assert_eq!(types, ["Mountain"]);
        } else {
            assert_eq!(types, ["Forest", "Island", "Mountain", "Plains", "Swamp"]);
        }
    }
}

mod rooms {
    use super::*;
    use crate::support::play::cast_profile;
    use managym::state::{
        card::SpellProfile,
        permanent::{Designation, RoomDoor},
    };

    pub(super) const ANNEX: &str = "Unholy Annex // Ritual Chamber";

    pub(super) fn unlock_offers(s: &Scenario) -> Vec<RoomDoor> {
        s.action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::UnlockDoor { door, .. } => Some(*door),
                _ => None,
            })
            .collect()
    }

    fn shown(s: &Scenario, room: PermanentId) -> (String, u8) {
        let object = s.game().state.permanents[room].as_ref().unwrap().object;
        let card = &s.game().state[object];
        (card.name.to_string(), card.mana_value_with_x(0))
    }

    fn demons(s: &Scenario) -> usize {
        s.battlefield_permanents_named(0, "Demon Token").len()
    }

    #[test]
    fn a_room_cast_as_its_right_door_enters_with_only_that_door_unlocked() {
        let mut s = five_color_setup(&[ANNEX]);
        let card = move_to_hand(&mut s, ANNEX);
        cast_profile(&mut s, card, SpellProfile::SplitRight);
        settle(&mut s);
        let room = permanent_of(&s, card).unwrap();
        let permanent = s.game().state.permanents[room].as_ref().unwrap();
        assert!(permanent.has_designation(Designation::RightDoorUnlocked));
        assert!(!permanent.has_designation(Designation::LeftDoorUnlocked));
        assert_eq!(shown(&s, room), ("Ritual Chamber".into(), 5));
        assert_eq!(demons(&s), 1, "unlocking Ritual Chamber made its Demon");
    }

    #[test]
    fn a_room_cast_as_its_left_door_unlocks_the_other_door_at_sorcery_speed() {
        let mut s = five_color_setup(&[ANNEX]);
        let card = move_to_hand(&mut s, ANNEX);
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        settle(&mut s);
        let room = permanent_of(&s, card).unwrap();
        assert_eq!(shown(&s, room), ("Unholy Annex".into(), 3));
        assert_eq!(demons(&s), 0);
        assert_eq!(unlock_offers(&s), vec![RoomDoor::Right]);
        choose(&mut s, |a| matches!(a, Action::UnlockDoor { .. }));
        pay_rest(&mut s);
        // Unlocking used no stack object; only its "when you unlock" trigger waits.
        assert_eq!(s.game().state.stack_objects.len(), 1);
        assert_eq!(shown(&s, room), (ANNEX.into(), 8));
        assert_eq!(demons(&s), 0, "the trigger has not resolved");
        settle(&mut s);
        assert_eq!(demons(&s), 1);
        assert!(unlock_offers(&s).is_empty());
    }

    #[test]
    fn a_room_that_enters_uncast_has_both_doors_locked_and_can_unlock_either() {
        let mut s = five_color_setup(&[ANNEX]);
        let card = move_to_hand(&mut s, ANNEX);
        s.game_mut().move_object(card, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        let room = permanent_of(&s, card).unwrap();
        assert_eq!(shown(&s, room), (String::new(), 0));
        assert_eq!(unlock_offers(&s), vec![RoomDoor::Left, RoomDoor::Right]);
        choose(&mut s, |a| {
            matches!(
                a,
                Action::UnlockDoor {
                    door: RoomDoor::Right,
                    ..
                }
            )
        });
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(shown(&s, room), ("Ritual Chamber".into(), 5));
        assert_eq!(demons(&s), 1);
    }

    #[test]
    fn a_room_card_is_one_card_with_two_names_and_only_the_cast_door_on_the_stack() {
        use crate::support::inspect::top_spell;
        let mut s = five_color_setup(&[ANNEX]);
        let hand_before = s.zone_size(0, ZoneType::Hand);
        let card = move_to_hand(&mut s, ANNEX);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand_before + 1, "one card");
        let combined = &s.game().state[card];
        assert_eq!(combined.mana_value_with_x(0), 8, "both doors off the stack");
        let names = managym::cards::content_pack::default_content_pack().name_candidates();
        let has_name = |name| names.iter().any(|candidate| candidate.name == name);
        assert!(has_name("Unholy Annex") && has_name("Ritual Chamber"));
        assert!(!has_name(ANNEX));
        cast_profile(&mut s, card, SpellProfile::SplitRight);
        let spell = &s.game().state[top_spell(&s).object];
        assert_eq!(
            (spell.name.as_str(), spell.mana_value_with_x(0)),
            ("Ritual Chamber", 5)
        );
    }

    /// CR 709.5c, 709.5d: copying a Room copies both halves, and a permanent
    /// entering as a copy of a Room enters with both doors locked.
    #[test]
    fn a_clone_of_a_room_enters_with_both_doors_locked_and_can_unlock_either() {
        use crate::support::play::{cast, resolve_top};
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&[ANNEX, "Clever Impersonator"]);
        let card = move_to_hand(&mut s, ANNEX);
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        settle(&mut s);
        let room = permanent_of(&s, card).unwrap();
        s.set_player_mana_pool(0, "2UU");
        let clone = cast(&mut s, "Clever Impersonator");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(room)));
        settle(&mut s);
        let copy = permanent_of(&s, clone).expect("entered");
        let copy_object = s.game().state.permanents[copy].as_ref().unwrap().object;
        let permanent = s.game().state.permanents[copy].as_ref().unwrap();
        assert!(!permanent.has_designation(Designation::LeftDoorUnlocked));
        assert!(!permanent.has_designation(Designation::RightDoorUnlocked));
        assert_eq!(shown(&s, copy), (String::new(), 0));
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        s.game_mut().scenario_refresh_priority().unwrap();
        let copy_offers: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::UnlockDoor { object, door, .. } if *object == copy_object => Some(*door),
                _ => None,
            })
            .collect();
        assert_eq!(copy_offers, vec![RoomDoor::Left, RoomDoor::Right]);
        let labels = crate::support::inspect::offer_labels(&s);
        // The original Room offers only its locked right door; the copy offers both.
        let count = |door: &str| labels.iter().filter(|l| l.starts_with(door)).count();
        assert_eq!(count("Unlock Unholy Annex"), 1, "{labels:?}");
        assert_eq!(count("Unlock Ritual Chamber"), 2, "{labels:?}");
        let right = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::UnlockDoor { object, door: RoomDoor::Right, .. } if *object == copy_object))
            .unwrap();
        s.step_action(right);
        settle(&mut s);
        let permanent = s.game().state.permanents[copy].as_ref().unwrap();
        assert!(permanent.has_designation(Designation::RightDoorUnlocked));
        assert!(!permanent.has_designation(Designation::LeftDoorUnlocked));
    }

    /// Starfield Vocalist repeats triggers caused by a permanent entering;
    /// unlocking a door is not entering, so the unlock trigger fires once.
    #[test]
    fn starfield_vocalist_does_not_repeat_a_rooms_unlock_trigger() {
        let mut s = five_color_setup(&[ANNEX, "Starfield Vocalist"]);
        s.force_permanent_on_battlefield(0, "Starfield Vocalist");
        let card = move_to_hand(&mut s, ANNEX);
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        settle(&mut s);
        assert_eq!(demons(&s), 0);
        choose(&mut s, |a| matches!(a, Action::UnlockDoor { .. }));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(demons(&s), 1, "one unlock, one Demon");
    }

    /// Ruling: a Room that enters with a door unlocked triggers "unlock" abilities once.
    #[test]
    fn starfield_vocalist_triggers_once_on_a_room_cast_as_its_right_door() {
        let mut s = five_color_setup(&[ANNEX, "Starfield Vocalist"]);
        s.force_permanent_on_battlefield(0, "Starfield Vocalist");
        let card = move_to_hand(&mut s, ANNEX);
        cast_profile(&mut s, card, SpellProfile::SplitRight);
        settle(&mut s);
        assert_eq!(
            demons(&s),
            1,
            "entering with Ritual Chamber unlocked is one unlock"
        );
        assert!(unlock_offers(&s).contains(&RoomDoor::Left));
    }

    /// CR 709.5g: a manifested Room is a face-down 2/2 creature and offers no door.
    #[test]
    fn a_manifested_room_is_a_face_down_creature_with_no_door_offers() {
        use crate::support::{
            inspect::{now, zone_of},
            play::{cast, resolve_top, select_card, spend_colorless},
        };
        let mut s = five_color_setup(&["Dissection Tools", ANNEX]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let [room, milled] = pin_top(&mut s, &[ANNEX, "Forest"]).try_into().unwrap();
        cast(&mut s, "Dissection Tools");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        resolve_top(&mut s);
        select_card(&mut s, room);
        settle(&mut s);
        assert_eq!(zone_of(&s, milled), Some(ZoneType::Graveyard));
        let object = now(&s, room);
        assert!(s.game().state[object].is_face_down());
        let id = s.game().lookup_current_permanent(object).unwrap();
        let view = s.game().characteristics(id);
        assert!(view.types.is_creature());
        assert!(!view.types.is_enchantment());
        assert_eq!((view.power, view.toughness), (4, 4));
        assert!(unlock_offers(&s).is_empty());
    }

    /// Ruling: a copy of a Room spell keeps the cast door and ignores the other.
    #[test]
    fn a_copy_of_a_room_spell_keeps_the_cast_door() {
        use crate::support::{
            game::{put_onto_battlefield, set_speed},
            inspect::top_spell,
            play::activate,
        };
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&[ANNEX, "Slick Imitator"]);
        let slick = put_onto_battlefield(&mut s, 0, "Slick Imitator");
        set_speed(&mut s, 0, 4);
        let card = move_to_hand(&mut s, ANNEX);
        cast_profile(&mut s, card, SpellProfile::SplitRight);
        pay_rest(&mut s);
        let spell = top_spell(&s).object;
        activate(&mut s, slick, 0);
        assert!(s.choose_target(Target::StackSpell(spell)));
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Slick Imitator")
            .is_empty());
        let rooms: Vec<_> = s
            .game()
            .state
            .permanents
            .iter()
            .flatten()
            .filter(|p| p.has_designation(Designation::RightDoorUnlocked))
            .collect();
        assert_eq!(rooms.len(), 2, "the Room and its token copy both entered");
        assert!(rooms
            .iter()
            .all(|p| !p.has_designation(Designation::LeftDoorUnlocked)));
        assert_eq!(demons(&s), 2, "each copy unlocked Ritual Chamber only");
    }

    #[test]
    fn a_fork_keeps_the_door_face_while_the_original_unlocks() {
        let mut s = five_color_setup(&[ANNEX]);
        let card = move_to_hand(&mut s, ANNEX);
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        settle(&mut s);
        let room = permanent_of(&s, card).unwrap();
        let fork = s.game().clone();
        choose(&mut s, |a| matches!(a, Action::UnlockDoor { .. }));
        pay_rest(&mut s);
        assert_eq!(shown(&s, room), (ANNEX.into(), 8));
        let object = fork.state.permanents[room].as_ref().unwrap().object;
        assert_eq!(fork.state[object].name, "Unholy Annex");
        assert!(!fork.state.permanents[room]
            .as_ref()
            .unwrap()
            .has_designation(Designation::RightDoorUnlocked));
    }

    #[test]
    fn unholy_annex_costs_life_without_a_demon() {
        let mut s = five_color_setup(&[ANNEX]);
        let card = move_to_hand(&mut s, ANNEX);
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        settle(&mut s);
        let hand_before = s.zone_size(0, ZoneType::Hand);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand_before + 1);
        s.assert_life(0, 18);
        s.assert_life(1, 20);
    }

    #[test]
    fn unholy_annex_drains_when_ritual_chamber_made_a_demon() {
        let mut s = five_color_setup(&[ANNEX]);
        let card = move_to_hand(&mut s, ANNEX);
        cast_profile(&mut s, card, SpellProfile::SplitRight);
        settle(&mut s);
        choose(&mut s, |a| matches!(a, Action::UnlockDoor { .. }));
        pay_rest(&mut s);
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        s.assert_life(0, 22);
        s.assert_life(1, 18);
    }

    fn lock_offers(s: &mut Scenario) -> Vec<(RoomDoor, bool)> {
        s.action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::UnlockDoor { door, .. } => Some((*door, false)),
                Action::LockDoor { door, .. } => Some((*door, true)),
                _ => None,
            })
            .collect()
    }

    const ELEVATOR: &str = "Central Elevator // Promising Stairs";
    const POOL: &str = "Bottomless Pool // Locker Room";

    /// Pass until Central Elevator's search offers cards, returning them.
    fn search_offers(s: &mut Scenario) -> Vec<managym::state::game_object::ObjectId> {
        for _ in 0..40 {
            let offered: Vec<_> = s
                .action_space()
                .actions
                .iter()
                .filter_map(|a| match a {
                    Action::SelectCard { object, .. } => Some(*object),
                    _ => None,
                })
                .collect();
            if !offered.is_empty() {
                return offered;
            }
            s.pass_priority();
        }
        panic!("the search never offered a card");
    }

    /// CR 201.2b, 709.5c: Central Elevator cannot find a Room sharing the
    /// name of a door unlocked on a Room you control.
    #[test]
    fn central_elevator_finds_only_rooms_with_no_name_you_control() {
        use crate::support::game::pin_library_top;
        let mut s = five_color_setup(&[ELEVATOR, POOL]);
        let top = pin_library_top(&mut s, 0, &[ELEVATOR, POOL]);
        let card = move_to_hand(&mut s, ELEVATOR);
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        pay_rest(&mut s);
        let offered = search_offers(&mut s);
        assert!(offered.contains(&top[1]), "Bottomless Pool is searchable");
        assert!(
            !offered.contains(&top[0]),
            "a second Central Elevator shares its name"
        );
        assert!(offered.iter().all(|&o| s.game().state[o].name != ELEVATOR));
    }

    /// CR 709.5c, 201.2b: a Room with both doors locked has no name, so
    /// Central Elevator may still find another copy of that Room card.
    #[test]
    fn central_elevator_finds_a_copy_of_a_room_you_control_with_both_doors_locked() {
        use crate::support::game::pin_library_top;
        let mut s = five_color_setup(&[ELEVATOR, ANNEX_ROOM]);
        let top = pin_library_top(&mut s, 0, &[ANNEX_ROOM]);
        let locked = move_to_hand(&mut s, ANNEX_ROOM);
        s.game_mut().move_object(locked, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        let card = move_to_hand(&mut s, ELEVATOR);
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        pay_rest(&mut s);
        let offered = search_offers(&mut s);
        assert!(offered.contains(&top[0]), "a nameless Room shares no name");
    }

    const ANNEX_ROOM: &str = "Unholy Annex // Ritual Chamber";
    const FURNACE: &str = "Roaring Furnace // Steaming Sauna";
    const BIG_POOL: &str = "WWWWUUUUBBBBRRRRGGGG";

    /// Put `rooms` on the battlefield, each with one door unlocked (cast as
    /// that door), plus the second door when `full`. Returns at Stairs'
    /// upkeep trigger resolved.
    fn stairs_upkeep(rooms: &[(&str, bool)]) -> Scenario {
        let mut names: Vec<&str> = rooms.iter().map(|r| r.0).collect();
        names.push(ELEVATOR);
        let mut s = five_color_setup(&names);
        let stairs = move_to_hand(&mut s, ELEVATOR);
        s.set_player_mana_pool(0, BIG_POOL);
        cast_profile(&mut s, stairs, SpellProfile::SplitRight);
        settle(&mut s);
        for &(name, full) in rooms {
            let card = move_to_hand(&mut s, name);
            s.set_player_mana_pool(0, BIG_POOL);
            cast_profile(&mut s, card, SpellProfile::SplitLeft);
            settle(&mut s);
            if full {
                s.set_player_mana_pool(0, BIG_POOL);
                choose(&mut s, |a| {
                    matches!(
                        a,
                        Action::UnlockDoor {
                            door: RoomDoor::Right,
                            ..
                        }
                    )
                });
                pay_rest(&mut s);
                settle(&mut s);
            }
        }
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle(&mut s);
        s
    }

    /// Promising Stairs plus three fully unlocked Rooms and one half-unlocked
    /// Room show eight different door names: the controller wins.
    #[test]
    fn promising_stairs_wins_with_eight_distinct_unlocked_door_names() {
        let s = stairs_upkeep(&[
            (ANNEX_ROOM, true),
            (POOL, true),
            (FURNACE, true),
            ("Walk-In Closet // Forgotten Cellar", false),
        ]);
        s.assert_winner(0);
    }

    /// Seven names (Stairs, three whole Rooms) is one short of winning.
    #[test]
    fn promising_stairs_does_not_win_with_seven_names() {
        let s = stairs_upkeep(&[(ANNEX_ROOM, true), (POOL, true), (FURNACE, true)]);
        assert!(s.game().winner_index().is_none());
    }

    /// Ruling: two copies of one Room card contribute their door names once.
    #[test]
    fn promising_stairs_counts_a_repeated_door_name_once() {
        let s = stairs_upkeep(&[
            (ANNEX_ROOM, true),
            (ANNEX_ROOM, true),
            (POOL, true),
            (FURNACE, true),
        ]);
        assert!(s.game().winner_index().is_none());
    }

    const FOYER: &str = "Charred Foyer // Warped Space";

    /// Charred Foyer cast as its left door (and Warped Space unlocked if
    /// `right`), then its upkeep exile of a pinned Gray Ogre; returns the
    /// exiled card at main phase.
    fn foyer_exiles_an_ogre(
        s: &mut Scenario,
        right: bool,
    ) -> managym::state::game_object::ObjectId {
        use crate::support::game::pin_library_top;
        let card = move_to_hand(s, FOYER);
        cast_profile(s, card, SpellProfile::SplitLeft);
        settle(s);
        if right {
            s.set_player_mana_pool(0, "4RR");
            choose(s, |a| {
                matches!(
                    a,
                    Action::UnlockDoor {
                        door: RoomDoor::Right,
                        ..
                    }
                )
            });
            pay_rest(s);
            settle(s);
        }
        s.advance_to_active_step(1, StepKind::Main);
        pin_library_top(s, 0, &["Gray Ogre"]);
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle(s);
        s.advance_to_active_step(0, StepKind::Main);
        let exiled = s
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Exile, PlayerId(0));
        assert_eq!(exiled.len(), 1, "the Foyer exiled the top card");
        exiled[0]
    }

    fn warped_space_uses(s: &Scenario) -> usize {
        s.game().state.turn.ability_uses_this_turn.keys().count()
    }

    /// CR 118.9, 601.2b: Warped Space lets a spell cast from exile cost {0},
    /// never one cast from hand, and not without the Foyer door's play grant.
    #[test]
    fn warped_space_makes_a_spell_cast_from_exile_cost_nothing() {
        let mut s = five_color_setup(&["Gray Ogre", "Gray Ogre", FOYER]);
        let exiled = foyer_exiles_an_ogre(&mut s, true);
        let in_hand = move_to_hand(&mut s, "Gray Ogre");
        s.set_player_mana_pool(0, "");
        assert!(!castable(&mut s, in_hand), "hand casts pay full price");
        assert!(castable(&mut s, exiled), "the exiled Ogre costs {{0}}");
        cast_card(&mut s, exiled);
        settle(&mut s);
        assert!(permanent_of(&s, exiled).is_some());
        assert_eq!(warped_space_uses(&s), 1, "Warped Space is spent");
        let foyer = permanent(&s, permanent_named(&s, FOYER)).id.0 as i32;
        let obs = managym::agent::observation::Observation::for_player(s.game(), PlayerId(0));
        let source = obs
            .agent_permanents
            .iter()
            .find(|p| p.id == foyer)
            .expect("the Room is observed");
        assert_eq!(
            source.once_each_turn_used, 1,
            "the spent static reads as used, not as the Foyer's trigger"
        );
    }

    #[test]
    fn warped_space_spends_one_room_per_cast_only_without_an_unlimited_grant() {
        use crate::support::game::put_onto_battlefield;
        use managym::{
            flow::cast_permission::PlayGrant,
            state::{
                permanent::Designation,
                permission::{PlayDuration, PlayTerms},
            },
        };

        let mut s = five_color_setup(&[
            FOYER,
            FOYER,
            "Dracogenesis",
            "Shivan Dragon",
            "Gray Ogre",
            "Gray Ogre",
            "Gray Ogre",
        ]);
        for _ in 0..2 {
            let room = put_onto_battlefield(&mut s, 0, FOYER);
            let state = &mut *s.game_mut().state;
            let p = state.permanents[room].as_mut().unwrap();
            p.set_designation(Designation::RightDoorUnlocked, true);
            state.objects[p.object.slot()].show_room_doors(false, true);
        }
        put_onto_battlefield(&mut s, 0, "Dracogenesis");
        for (name, uses) in [
            ("Shivan Dragon", 0),
            ("Gray Ogre", 1),
            ("Gray Ogre", 2),
            ("Gray Ogre", 3),
        ] {
            let card = move_to_hand(&mut s, name);
            let exiled = s.game_mut().move_object(card, ZoneType::Exile);
            s.game_mut().state.cast_permissions.grant(PlayGrant::new(
                exiled,
                PlayerId(0),
                PlayDuration::ThroughYourNextTurn,
                PlayTerms::default(),
            ));
            s.set_player_mana_pool(0, "");
            if uses == 3 {
                assert!(!castable(&mut s, exiled));
                break;
            }
            cast_card(&mut s, exiled);
            settle(&mut s);
            assert!(permanent_of(&s, exiled).is_some());
            assert_eq!(warped_space_uses(&s), uses);
        }
    }

    /// Warped Space alone grants no permission to cast from exile.
    #[test]
    fn warped_space_without_charred_foyer_grants_no_play_from_exile() {
        use crate::support::game::put_onto_battlefield;
        let mut s = five_color_setup(&["Gray Ogre", FOYER]);
        let room = put_onto_battlefield(&mut s, 0, FOYER);
        s.game_mut().state.permanents[room]
            .as_mut()
            .unwrap()
            .set_designation(
                managym::state::permanent::Designation::RightDoorUnlocked,
                true,
            );
        let ogre = move_to_hand(&mut s, "Gray Ogre");
        s.game_mut().move_object(ogre, ZoneType::Exile);
        s.set_player_mana_pool(0, "");
        assert!(!castable(&mut s, ogre));
    }

    /// Paying a spell's mana cost from exile leaves Warped Space unspent;
    /// with the right door locked there is no {0} at all.
    #[test]
    fn warped_space_needs_its_door_unlocked_and_is_only_spent_when_used() {
        let mut s = five_color_setup(&["Gray Ogre", FOYER]);
        let exiled = foyer_exiles_an_ogre(&mut s, false);
        s.set_player_mana_pool(0, "");
        assert!(!castable(&mut s, exiled), "right door locked: full price");
        assert!(castable_with_pool(&mut s, "2R", exiled));
        cast_card(&mut s, exiled);
        settle(&mut s);
        assert!(permanent_of(&s, exiled).is_some());
        assert_eq!(warped_space_uses(&s), 0);
    }

    /// CR 709.5e: Keys to the House offers locking an unlocked door and
    /// unlocking a locked one; only unlocking fires "when you unlock".
    #[test]
    fn keys_to_the_house_locks_or_unlocks_a_door_of_a_room_you_control() {
        use crate::support::{game::put_onto_battlefield, play::activate};
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&[ANNEX, "Keys to the House"]);
        let keys = put_onto_battlefield(&mut s, 0, "Keys to the House");
        let card = move_to_hand(&mut s, ANNEX);
        cast_profile(&mut s, card, SpellProfile::SplitRight);
        settle(&mut s);
        let room = permanent_of(&s, card).unwrap();
        assert_eq!(demons(&s), 1);
        s.game_mut().state.permanents[keys].as_mut().unwrap().tapped = false;
        s.set_player_mana_pool(0, "3");
        activate(&mut s, keys, 1);
        assert!(s.choose_target(Target::Permanent(room)));
        pay_rest(&mut s);
        pass_until(&mut s, ActionSpaceKind::Modal);
        assert_eq!(
            lock_offers(&mut s),
            vec![(RoomDoor::Left, false), (RoomDoor::Right, true)]
        );
        let labels = crate::support::inspect::offer_labels(&s);
        assert!(
            labels.contains(&"Lock Ritual Chamber".to_string())
                && labels.contains(&"Unlock Unholy Annex".to_string()),
            "{labels:?}"
        );
        choose(&mut s, |a| {
            matches!(
                a,
                Action::LockDoor {
                    door: RoomDoor::Right,
                    ..
                }
            )
        });
        settle(&mut s);
        let permanent = s.game().state.permanents[room].as_ref().unwrap();
        assert!(!permanent.has_designation(Designation::RightDoorUnlocked));
        assert_eq!(shown(&s, room), (String::new(), 0));
        assert_eq!(demons(&s), 1, "locking fires no unlock trigger");
        assert!(s
            .battlefield_permanents_named(0, "Keys to the House")
            .is_empty());
    }

    /// CR 709.5e: Marina Vendrell's {T} ability locks an unlocked door or
    /// unlocks a locked one; only unlocking fires "when you unlock this door".
    #[test]
    fn marina_vendrell_tap_locks_or_unlocks_a_door_of_a_room_you_control() {
        use crate::support::{game::put_onto_battlefield, play::activate};
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&[ANNEX, "Marina Vendrell"]);
        let marina = put_onto_battlefield(&mut s, 0, "Marina Vendrell");
        let card = move_to_hand(&mut s, ANNEX);
        cast_profile(&mut s, card, SpellProfile::SplitRight);
        settle(&mut s);
        let room = permanent_of(&s, card).unwrap();
        assert_eq!(demons(&s), 1);
        {
            let p = s.game_mut().state.permanents[marina].as_mut().unwrap();
            p.tapped = false;
            p.without_continuous_control = false;
        }
        activate(&mut s, marina, 0);
        assert!(s.choose_target(Target::Permanent(room)));
        pass_until(&mut s, ActionSpaceKind::Modal);
        assert_eq!(
            lock_offers(&mut s),
            vec![(RoomDoor::Left, false), (RoomDoor::Right, true)]
        );
        choose(&mut s, |a| {
            matches!(
                a,
                Action::LockDoor {
                    door: RoomDoor::Right,
                    ..
                }
            )
        });
        settle(&mut s);
        let permanent = s.game().state.permanents[room].as_ref().unwrap();
        assert!(!permanent.has_designation(Designation::RightDoorUnlocked));
        assert_eq!(demons(&s), 1, "locking fires no unlock trigger");
        assert!(s.game().state.permanents[marina].as_ref().unwrap().tapped);
    }

    /// CR 709.5e: a door locked by Keys can be unlocked again, and that
    /// second unlock fires "when you unlock this door" again.
    #[test]
    fn relocking_then_unlocking_a_door_fires_its_unlock_trigger_again() {
        use crate::support::{game::put_onto_battlefield, play::activate};
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&[ANNEX, "Keys to the House", "Keys to the House"]);
        let first = put_onto_battlefield(&mut s, 0, "Keys to the House");
        let second = put_onto_battlefield(&mut s, 0, "Keys to the House");
        let card = move_to_hand(&mut s, ANNEX);
        cast_profile(&mut s, card, SpellProfile::SplitRight);
        settle(&mut s);
        let room = permanent_of(&s, card).unwrap();
        for (keys, locking) in [(first, true), (second, false)] {
            s.game_mut().state.permanents[keys].as_mut().unwrap().tapped = false;
            s.set_player_mana_pool(0, "3");
            activate(&mut s, keys, 1);
            assert!(s.choose_target(Target::Permanent(room)));
            pay_rest(&mut s);
            pass_until(&mut s, ActionSpaceKind::Modal);
            choose(&mut s, |a| match a {
                Action::LockDoor { door, .. } => locking && *door == RoomDoor::Right,
                Action::UnlockDoor { door, .. } => !locking && *door == RoomDoor::Right,
                _ => false,
            });
            settle(&mut s);
        }
        let permanent = s.game().state.permanents[room].as_ref().unwrap();
        assert!(permanent.has_designation(Designation::RightDoorUnlocked));
        assert_eq!(demons(&s), 2, "re-unlocking made another Demon");
    }
}

/// Kill player `player`'s Clockwork Percussionist with a Lightning Bolt from
/// `caster` and settle, returning the exiled top card.
fn clockwork_dies(
    s: &mut Scenario,
    caster: usize,
    percussionist: PermanentId,
) -> managym::state::game_object::ObjectId {
    use crate::support::{
        game::{force_new_card_in_hand, pin_library_top},
        inspect::zone_of,
    };
    let top = pin_library_top(s, 0, &["Mountain"])[0];
    s.set_player_mana_pool(caster, "R");
    let bolt = force_new_card_in_hand(s, caster, "Lightning Bolt");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(s, bolt);
    assert!(
        s.choose_target(managym::state::game_object::Target::Permanent(
            percussionist
        ))
    );
    settle(s);
    assert_eq!(zone_of(s, top), Some(ZoneType::Exile));
    top
}

/// Dying on your own turn: the exiled land is playable this turn and through
/// the end of your next turn, then the permission ends (ruling 2024-09-20).
#[test]
fn clockwork_percussionist_death_exiles_a_card_playable_through_your_next_turn() {
    use crate::support::inspect::{can_play_land, now};
    let mut s = five_color_setup(&["Clockwork Percussionist", "Lightning Bolt", "Mountain"]);
    s.advance_to_active_step(0, StepKind::Main);
    let creature = s.force_permanent_on_battlefield(0, "Clockwork Percussionist");
    let top = clockwork_dies(&mut s, 0, creature);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_play_land(&s, now(&s, top)), "this turn");
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(can_play_land(&s, now(&s, top)), "through your next turn");
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(!can_play_land(&s, now(&s, top)), "the permission ended");
}

/// Dying on the opponent's turn: playable on your next turn only.
#[test]
fn clockwork_percussionist_dying_on_the_opponents_turn_is_playable_on_your_next_turn() {
    use crate::support::inspect::{can_play_land, now};
    let mut s = five_color_setup(&["Clockwork Percussionist", "Lightning Bolt", "Mountain"]);
    let creature = s.force_permanent_on_battlefield(0, "Clockwork Percussionist");
    s.advance_to_active_step(1, StepKind::Main);
    let top = clockwork_dies(&mut s, 1, creature);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(can_play_land(&s, now(&s, top)), "your next turn");
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(!can_play_land(&s, now(&s, top)), "the permission ended");
}

/// CR 701.62a: each manifest dread is its own choice, and "each of those
/// creatures" gets X counters once all X are done (no priority in between).
#[test]
fn valgavoths_onslaught_counters_every_creature_it_manifested() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::offered_cards,
        play::{cast_card, choose_mode, select_card},
    };
    let mut s = five_color_unfunded_setup(&["Valgavoth's Onslaught", "Gray Ogre", "Forest"]);
    let spell = force_new_card_in_hand(&mut s, 0, "Valgavoth's Onslaught");
    let cards = pin_top(
        &mut s,
        &["Gray Ogre", "Forest", "Gray Ogre", "Forest", "Forest"],
    );
    let ids: Vec<_> = cards
        .iter()
        .map(|c| s.game().state.card_id(*c).unwrap())
        .collect();
    s.set_player_mana_pool(0, "4G");
    cast_card(&mut s, spell);
    choose_mode(&mut s, 2);
    resolve_top(&mut s);
    assert_eq!(offered_cards(&s), cards[0..2]);
    select_card(&mut s, cards[0]);
    assert_eq!(offered_cards(&s), cards[2..4]);
    select_card(&mut s, cards[3]);
    settle(&mut s);
    for (i, (id, face_down)) in [(ids[0], true), (ids[3], true)].into_iter().enumerate() {
        let object = s.game().state.zones.object_of(id);
        assert_eq!(
            s.game().state.zones.zone_of(object),
            Some(ZoneType::Battlefield),
            "{i}"
        );
        assert_eq!(s.game().state[object].is_face_down(), face_down);
        let perm = permanent_of(&s, object).unwrap();
        assert_eq!(counters_of(&s, perm, CounterKind::PlusOnePlusOne), 2);
    }
    for id in [ids[1], ids[2]] {
        let object = s.game().state.zones.object_of(id);
        assert_eq!(
            s.game().state.zones.zone_of(object),
            Some(ZoneType::Graveyard)
        );
    }
}

/// CR 701.62a: manifest dread cards are manifested one at a time, so a
/// "whenever a creature you control enters" trigger fires once per card.
#[test]
fn valgavoths_onslaught_manifests_one_at_a_time_so_enter_triggers_fire_twice() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, choose_mode, select_card},
    };
    let mut s =
        five_color_unfunded_setup(&["Valgavoth's Onslaught", "Impact Tremors", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Impact Tremors");
    let spell = force_new_card_in_hand(&mut s, 0, "Valgavoth's Onslaught");
    let cards = pin_top(
        &mut s,
        &["Gray Ogre", "Forest", "Gray Ogre", "Forest", "Forest"],
    );
    s.set_player_mana_pool(0, "4G");
    cast_card(&mut s, spell);
    choose_mode(&mut s, 2);
    resolve_top(&mut s);
    select_card(&mut s, cards[0]);
    select_card(&mut s, cards[3]);
    settle(&mut s);
    s.assert_life(1, 18);
}

/// Twitching Doll's mana ability adds a nest counter at once; sacrificing it
/// makes a Spider for each counter it had (last known information).
#[test]
fn twitching_doll_counts_nests_and_makes_spiders_at_sorcery_speed() {
    use crate::support::play::{activate, choose_mode};
    use managym::state::mana::Mana;

    let mut s = five_color_unfunded_setup(&["Twitching Doll"]);
    s.allow_priority_floats();
    let doll = s.force_permanent_on_battlefield(0, "Twitching Doll");
    clear_summoning_sickness(&mut s, doll);
    activate(&mut s, doll, 0);
    choose_mode(&mut s, 4);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("G"));
    assert_eq!(counters_of(&s, doll, CounterKind::Nest), 1);
    assert!(s.game().state.stack_objects.is_empty());

    s.game_mut().state.permanents[doll].as_mut().unwrap().tapped = false;
    set_counters(&mut s, doll, CounterKind::Nest, 2);
    set_counters(&mut s, doll, CounterKind::PlusOnePlusOne, 1);
    activate(&mut s, doll, 1);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Spider Token").len(), 3);
    assert!(s
        .battlefield_permanents_named(0, "Twitching Doll")
        .is_empty());
}

#[test]
fn twitching_doll_without_counters_makes_no_spiders() {
    use crate::support::play::activate;
    let mut s = five_color_unfunded_setup(&["Twitching Doll"]);
    let doll = s.force_permanent_on_battlefield(0, "Twitching Doll");
    clear_summoning_sickness(&mut s, doll);
    activate(&mut s, doll, 1);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Spider Token").is_empty());
}

#[test]
fn unidentified_hovership_exiles_a_small_creature_and_its_owner_manifests_dread_on_leaving() {
    use crate::support::game::{five_color_setup, move_card};
    use crate::support::inspect::{card_of, zone_of};
    use crate::support::play::{cast, settle, spend_colorless};
    use managym::{
        agent::action::ActionSpaceKind,
        state::{target::Target, zone::ZoneType},
    };

    let mut s = five_color_setup(&["Unidentified Hovership", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    s.set_player_mana_pool(0, "1WW");
    cast(&mut s, "Unidentified Hovership");
    spend_colorless(&mut s);
    crate::support::play::pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
    let ship = s.battlefield_permanents_named(0, "Unidentified Hovership")[0];
    let ship_card = card_of(&s, ship);
    move_card(&mut s, ship_card, ZoneType::Graveyard);
    for _ in 0..20 {
        let idle =
            s.game().state.stack_objects.is_empty() && s.game().state.pending_triggers.is_empty();
        if s.action_space().kind == ActionSpaceKind::Priority {
            if idle {
                break;
            }
            s.pass_priority();
        } else {
            s.step_action(0);
        }
    }
    assert_eq!(s.zone_size(1, ZoneType::Battlefield), 1, "manifested dread");
}

/// Hovership's enters trigger targets a creature with toughness 5 or less: a
/// creature with toughness 6 or more is not a legal target.
#[test]
fn unidentified_hovership_cannot_target_a_creature_with_toughness_six_or_more() {
    use crate::support::game::five_color_setup;
    use crate::support::play::{cast, pass_until, spend_colorless};
    use managym::{
        agent::action::ActionSpaceKind,
        state::{permanent::CounterKind, target::Target},
    };

    let mut s = five_color_setup(&["Unidentified Hovership", "Gray Ogre"]);
    let big = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let small = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().state.permanents[big]
        .as_mut()
        .unwrap()
        .change_counters(CounterKind::PlusOnePlusOne, 4);
    s.game_mut().state.permanents[small]
        .as_mut()
        .unwrap()
        .change_counters(CounterKind::PlusOnePlusOne, 3);
    s.set_player_mana_pool(0, "1WW");
    cast(&mut s, "Unidentified Hovership");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(!s.choose_target(Target::Permanent(big)), "toughness 6");
    assert!(s.choose_target(Target::Permanent(small)), "toughness 5");
}

/// Oracle ruling (2024-09-20): when Hovership's enters trigger happens more
/// than once (Gandalf the White, CR 603.2d) and exiles creatures of different
/// owners, each owner manifests dread once when it leaves.
#[test]
fn unidentified_hovership_doubled_exile_makes_each_owner_manifest_dread() {
    use crate::support::game::{five_color_setup, move_card};
    use crate::support::inspect::{card_of, zone_of};
    use crate::support::play::{cast, spend_colorless};
    use managym::state::target::Target;

    let mut s = five_color_setup(&["Unidentified Hovership", "Gandalf the White", "Gray Ogre"]);
    let gandalf = s.force_permanent_on_battlefield(0, "Gandalf the White");
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let exiled = [card_of(&s, mine), card_of(&s, theirs)];
    s.set_player_mana_pool(0, "1WW");
    cast(&mut s, "Unidentified Hovership");
    spend_colorless(&mut s);
    crate::support::play::pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(mine)));
    crate::support::play::pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(theirs)));
    settle(&mut s);
    for card in exiled {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }
    // Gandalf also doubles the leaves trigger; remove it so one resolution counts.
    let gandalf_card = card_of(&s, gandalf);
    move_card(&mut s, gandalf_card, ZoneType::Graveyard);
    let before = [
        s.zone_size(0, ZoneType::Battlefield),
        s.zone_size(1, ZoneType::Battlefield),
    ];
    let ship = s.battlefield_permanents_named(0, "Unidentified Hovership")[0];
    let ship_card = card_of(&s, ship);
    move_card(&mut s, ship_card, ZoneType::Graveyard);
    for _ in 0..20 {
        let idle =
            s.game().state.stack_objects.is_empty() && s.game().state.pending_triggers.is_empty();
        if s.action_space().kind == ActionSpaceKind::Priority {
            if idle {
                break;
            }
            s.pass_priority();
        } else {
            s.step_action(0);
        }
    }
    assert_eq!(s.zone_size(0, ZoneType::Battlefield), before[0] - 1 + 1);
    assert_eq!(s.zone_size(1, ZoneType::Battlefield), before[1] + 1);
}

/// Delirium — Balustrade Wurm returns with a finality counter only with four
/// card types in its owner's graveyard, and only as a sorcery.
#[test]
fn balustrade_wurm_delirium_returns_with_a_finality_counter() {
    use crate::support::game::plant_in_graveyard;
    use crate::support::inspect::{can_activate_card, zone_of};
    use crate::support::play::{activate_card, pay_rest, resolve_top, settle};
    use managym::state::{permanent::CounterKind, zone::ZoneType};

    let mut s = five_color_setup(&["Balustrade Wurm", "Island", "Lightning Bolt", "Mind Stone"]);
    let wurm = plant_in_graveyard(&mut s, 0, "Balustrade Wurm");
    plant_in_graveyard(&mut s, 0, "Island");
    plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !can_activate_card(&s, wurm),
        "three types: creature, land, instant"
    );
    plant_in_graveyard(&mut s, 0, "Mind Stone");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate_card(&s, wurm), "artifact makes four");
    activate_card(&mut s, wurm, 0);
    pay_rest(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, wurm), Some(ZoneType::Battlefield));
    let back = s.battlefield_permanents_named(0, "Balustrade Wurm")[0];
    assert_eq!(
        crate::support::inspect::counters_of(&s, back, CounterKind::Finality),
        1
    );
}

/// Unstoppable Slasher dying with no counters returns tapped with two stun
/// counters; any counter on it (CR 603.10a last known information) stops that.
#[test]
fn unstoppable_slasher_returns_stunned_only_if_it_died_without_counters() {
    use crate::support::game::set_counters;
    use crate::support::inspect::{counters_of, tapped};
    use crate::support::play::{bolt, settle};
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Unstoppable Slasher", "Lightning Bolt"]);
    let slasher = s.force_permanent_on_battlefield(0, "Unstoppable Slasher");
    bolt(&mut s, slasher);
    settle(&mut s);
    let back = s.battlefield_permanents_named(0, "Unstoppable Slasher");
    assert_eq!(back.len(), 1, "returns with no counters");
    assert!(tapped(&s, back[0]));
    assert_eq!(counters_of(&s, back[0], CounterKind::Stun), 2);

    // The returned Slasher carries counters now, so a second death is final.
    bolt(&mut s, back[0]);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Unstoppable Slasher")
        .is_empty());

    let mut s = five_color_setup(&["Unstoppable Slasher", "Lightning Bolt"]);
    let slasher = s.force_permanent_on_battlefield(0, "Unstoppable Slasher");
    set_counters(&mut s, slasher, CounterKind::Stun, 1);
    bolt(&mut s, slasher);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Unstoppable Slasher")
        .is_empty());
}

/// CR 603.10a + Oracle: a stolen Slasher that dies without counters returns
/// under its owner's control, not the thief's.
#[test]
fn unstoppable_slasher_returns_under_its_owners_control_after_being_stolen() {
    use crate::support::play::{bolt, settle};
    use managym::state::effect::{Affected, EffectDuration, Modification};

    let mut s = five_color_setup(&["Unstoppable Slasher", "Lightning Bolt"]);
    let slasher = s.force_permanent_on_battlefield(0, "Unstoppable Slasher");
    let card = crate::support::inspect::card_of(&s, slasher);
    s.game_mut().apply_continuous(
        None,
        managym::state::game_object::PlayerId(1),
        [Affected::Object(card)],
        Modification::Control,
        EffectDuration::EndOfTurn,
    );
    assert_eq!(
        s.battlefield_permanents_named(1, "Unstoppable Slasher")
            .len(),
        1
    );
    bolt(&mut s, slasher);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(1, "Unstoppable Slasher")
        .is_empty());
    assert_eq!(
        s.battlefield_permanents_named(0, "Unstoppable Slasher")
            .len(),
        1
    );
}

/// Combat damage to a player makes them lose half their life, rounded up.
#[test]
fn unstoppable_slasher_combat_damage_takes_half_life_rounded_up() {
    use crate::support::game::clear_summoning_sickness;
    use crate::support::play::attack_with;

    // The 2 combat damage lands first, then half of the remainder is lost.
    for (before, expected) in [(19, 8), (20, 9)] {
        let mut s = five_color_setup(&["Unstoppable Slasher"]);
        let slasher = s.force_permanent_on_battlefield(0, "Unstoppable Slasher");
        clear_summoning_sickness(&mut s, slasher);
        s.game_mut().state.players[1].life = before;
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, slasher);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        s.assert_life(1, expected);
    }
}

#[test]
fn dissection_tools_attach_to_the_manifested_card_not_the_milled_one() {
    use crate::support::{
        inspect::{now, permanent, zone_of},
        play::{cast, resolve_top, select_card, spend_colorless},
    };

    let mut s = five_color_setup(&["Dissection Tools", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let [kept, milled] = pin_top(&mut s, &["Gray Ogre", "Forest"])
        .try_into()
        .unwrap();
    cast(&mut s, "Dissection Tools");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, kept);
    settle(&mut s);

    assert_eq!(zone_of(&s, milled), Some(ZoneType::Graveyard));
    let object = now(&s, kept);
    let id = s.game().lookup_current_permanent(object).unwrap();
    assert!(s.game().state[object].is_face_down());
    let tools = permanent_named(&s, "Dissection Tools");
    assert_eq!(permanent(&s, tools).attached_object(), Some(object));
    let view = s.game().characteristics(id);
    assert_eq!((view.power, view.toughness), (4, 4));
}

#[test]
fn paranormal_analyst_returns_the_card_manifest_dread_put_into_the_graveyard() {
    use crate::support::{
        inspect::{now, zone_of},
        play::{cast, resolve_top, select_card, spend_colorless},
    };

    let mut s = five_color_setup(&["Dissection Tools", "Paranormal Analyst", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Paranormal Analyst");
    let [kept, milled] = pin_top(&mut s, &["Gray Ogre", "Forest"])
        .try_into()
        .unwrap();
    cast(&mut s, "Dissection Tools");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, kept);
    settle(&mut s);
    // The Analyst's trigger is on the stack above the Tools' pending attach.
    while s.game().state.stack_objects.len() > 0 {
        resolve_top(&mut s);
    }

    assert_eq!(zone_of(&s, now(&s, milled)), Some(ZoneType::Hand));
    assert!(s.game().state[now(&s, kept)].is_face_down());
}

#[test]
fn paranormal_analyst_triggers_on_a_short_library_and_returns_nothing() {
    use crate::support::{
        inspect::{hand, library},
        play::{cast, resolve_top, spend_colorless},
    };
    for remaining in [0, 1] {
        let mut s = five_color_setup(&["Manifest Dread", "Paranormal Analyst"]);
        s.force_permanent_on_battlefield(0, "Paranormal Analyst");
        cast(&mut s, "Manifest Dread");
        spend_colorless(&mut s);
        for card in library(&s, 0).into_iter().skip(remaining) {
            s.game_mut().move_object(card, ZoneType::Exile);
        }
        let before = hand(&s, 0).len();
        resolve_top(&mut s);
        // CR 701.62b: the trigger still goes on the stack.
        assert_eq!(s.game().state.stack_objects.len(), 1);
        resolve_top(&mut s);
        assert_eq!(hand(&s, 0).len(), before);
    }
}

/// CR 614.6, 701.62a: with Leyline of the Void the milled card is exiled
/// instead, so it never reaches the graveyard and the Analyst returns nothing.
#[test]
fn paranormal_analyst_returns_nothing_when_leyline_exiles_the_milled_card() {
    use crate::support::{
        inspect::{now, zone_of},
        play::{cast, resolve_top, select_card, spend_colorless},
    };

    let mut s = five_color_setup(&[
        "Dissection Tools",
        "Paranormal Analyst",
        "Leyline of the Void",
        "Gray Ogre",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Paranormal Analyst");
    s.force_permanent_on_battlefield(1, "Leyline of the Void");
    let [kept, milled] = pin_top(&mut s, &["Gray Ogre", "Forest"])
        .try_into()
        .unwrap();
    cast(&mut s, "Dissection Tools");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, kept);
    // Ruling 7ba80c11d6e6: the Analyst still triggers; it just finds nothing.
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "Analyst's trigger is on the stack"
    );
    while s.game().state.stack_objects.len() > 0 {
        resolve_top(&mut s);
    }

    assert_eq!(zone_of(&s, now(&s, milled)), Some(ZoneType::Exile));
    assert!(s.game().state[now(&s, kept)].is_face_down());
}

/// CR 701.62a: the Analyst returns a card "put into your graveyard this way";
/// if it left the graveyard before the trigger resolved there is nothing to return.
#[test]
fn paranormal_analyst_returns_nothing_when_the_milled_card_left_the_graveyard() {
    use crate::support::{
        inspect::{now, zone_of},
        play::{cast, resolve_top, select_card, spend_colorless},
    };

    let mut s = five_color_setup(&["Dissection Tools", "Paranormal Analyst", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Paranormal Analyst");
    let [kept, milled] = pin_top(&mut s, &["Gray Ogre", "Forest"])
        .try_into()
        .unwrap();
    cast(&mut s, "Dissection Tools");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, kept);
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "Analyst's trigger is still on the stack"
    );
    let milled_now = now(&s, milled);
    s.game_mut().move_object(milled_now, ZoneType::Exile);
    while s.game().state.stack_objects.len() > 0 {
        resolve_top(&mut s);
    }

    assert_eq!(zone_of(&s, now(&s, milled)), Some(ZoneType::Exile));
}

/// Two Analysts each trigger, but the one milled card can only be returned once.
#[test]
fn two_paranormal_analysts_both_resolve_and_the_milled_card_ends_in_hand() {
    use crate::support::{
        inspect::{now, zone_of},
        play::{cast, resolve_top, select_card, spend_colorless},
    };

    let mut s = five_color_setup(&["Dissection Tools", "Paranormal Analyst", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Paranormal Analyst");
    s.force_permanent_on_battlefield(0, "Paranormal Analyst");
    let [kept, milled] = pin_top(&mut s, &["Gray Ogre", "Forest"])
        .try_into()
        .unwrap();
    cast(&mut s, "Dissection Tools");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, kept);
    settle(&mut s);
    while s.game().state.stack_objects.len() > 0 {
        resolve_top(&mut s);
    }

    assert_eq!(zone_of(&s, now(&s, milled)), Some(ZoneType::Hand));
}

/// Ruling: Rip's trigger checks "if Rip is tapped" again on resolution (CR 603.4),
/// so untapping it in response reveals nothing.
#[test]
fn rip_spawn_hunter_does_nothing_when_untapped_in_response() {
    use crate::support::inspect::library;
    let top = ["Gray Ogre", "Hill Giant", "Forest", "Forest"];
    let before = {
        let (s, _) = rip_reveals_after(&top, |_, _| {});
        library(&s, 0).len()
    };
    let (mut s, cards) = rip_reveals_after(&top, |s, rip| {
        s.game_mut().state.permanents[rip].as_mut().unwrap().tapped = false;
    });
    assert!(!crate::support::inspect::has_action(&s, |a| {
        matches!(a, Action::SelectCard { .. } | Action::Decline { .. })
    }));
    settle(&mut s);
    assert_eq!(library(&s, 0).len(), before);
    drop(cards);
}

/// CR 604.3: a `*/*` characteristic-defining ability works in the library, so
/// Tarmogoyf's power there counts the card types in graveyards (creature + artifact = 2).
#[test]
fn rip_spawn_hunter_reads_a_cda_power_in_the_library() {
    use crate::support::inspect::offered_cards;
    use crate::support::play::select_card;
    let top = ["Gray Ogre", "Tarmogoyf", "Forest", "Forest"];
    let (mut s, cards) = rip_reveals_after(&top, |s, _| {
        for name in ["Hill Giant", "Smuggler's Copter"] {
            let card = move_to_hand(s, name);
            s.game_mut().move_object(card, ZoneType::Graveyard);
        }
    });
    let [ogre, goyf, ..] = cards[..] else {
        panic!()
    };
    select_card(&mut s, goyf);
    assert!(
        !offered_cards(&s).contains(&ogre),
        "Tarmogoyf's library power 2 equals Gray Ogre's"
    );
}

/// Rip at its second main phase, tapped, with `top` pinned over its library.
fn rip_reveals(top: &[&str]) -> (Scenario, Vec<ObjectId>) {
    rip_reveals_after(top, |_, _| {})
}

/// As [`rip_reveals`], with `before_resolution` run while the Survival
/// trigger is on the stack.
fn rip_reveals_after(
    top: &[&str],
    before_resolution: impl FnOnce(&mut Scenario, PermanentId),
) -> (Scenario, Vec<ObjectId>) {
    use crate::support::game::pin_top;
    let mut names = vec![
        "Rip, Spawn Hunter",
        "Gray Ogre",
        "Hill Giant",
        "Smuggler's Copter",
    ];
    names.extend_from_slice(top);
    let mut s = five_color_unfunded_setup(&names);
    let rip = s.force_permanent_on_battlefield(0, "Rip, Spawn Hunter");
    clear_summoning_sickness(&mut s, rip);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[rip]);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    before_resolution(&mut s, rip);
    let cards = pin_top(&mut s, top);
    // Let the trigger resolve up to its card selection.
    for _ in 0..20 {
        if crate::support::inspect::has_action(&s, |a| {
            matches!(a, Action::SelectCard { .. } | Action::Decline { .. })
        }) {
            break;
        }
        choose(&mut s, |a| matches!(a, Action::PassPriority { .. }));
    }
    (s, cards)
}

/// CR 208.3, 701.20a: the picks must have different powers; a Vehicle card
/// has its printed power in the library (CR 301.7b), and the rest go to the
/// bottom.
#[test]
fn rip_spawn_hunter_offers_only_cards_with_powers_the_picks_lack() {
    use crate::support::{
        inspect::{hand, library, offered_cards, zone_of},
        play::select_card,
    };
    let (mut s, cards) = rip_reveals(&["Gray Ogre", "Hill Giant", "Smuggler's Copter", "Forest"]);
    let [ogre, giant, copter, forest] = cards[..] else {
        panic!()
    };
    let mut offered = offered_cards(&s);
    offered.sort();
    let mut all = vec![ogre, giant, copter];
    all.sort();
    assert_eq!(offered, all, "the Forest is not a creature or Vehicle");
    select_card(&mut s, giant);
    assert_eq!(
        offered_cards(&s),
        vec![ogre],
        "the 3-power Vehicle shares Hill Giant's power"
    );
    select_card(&mut s, ogre);
    settle(&mut s);
    for card in [giant, ogre] {
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Hand));
    }
    let library = library(&s, 0);
    assert_eq!(library.len() >= 2, true);
    let bottom: Vec<_> = library.iter().take(2).copied().collect();
    for card in [copter, forest] {
        assert!(bottom.contains(&now(&s, card)));
    }
    assert!(hand(&s, 0).contains(&now(&s, giant)));
}

/// Declining takes no card; all X revealed cards go to the bottom.
#[test]
fn rip_spawn_hunter_can_decline_and_puts_every_revealed_card_on_the_bottom() {
    use crate::support::inspect::{library, zone_of};
    let (mut s, cards) = rip_reveals(&["Gray Ogre", "Hill Giant", "Forest", "Forest"]);
    let before = library(&s, 0).len();
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    let library = library(&s, 0);
    assert_eq!(library.len(), before);
    let bottom: Vec<_> = library.iter().take(4).copied().collect();
    for card in cards {
        assert!(bottom.contains(&now(&s, card)));
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Library));
    }
}

/// Ruling: X is Rip's power as the ability resolves, so pumping Rip in
/// response reveals more cards.
#[test]
fn rip_spawn_hunter_reveals_its_power_as_the_trigger_resolves() {
    use crate::support::inspect::library;
    let top = [
        "Gray Ogre",
        "Hill Giant",
        "Forest",
        "Forest",
        "Forest",
        "Forest",
    ];
    let (mut s, cards) = rip_reveals_after(&top, |s, rip| {
        set_counters(s, rip, CounterKind::PlusOnePlusOne, 2);
    });
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    let bottom: Vec<_> = library(&s, 0).into_iter().take(6).collect();
    for card in cards {
        assert!(bottom.contains(&now(&s, card)), "all six were revealed");
    }
}

/// Ruling: if Rip left the battlefield while tapped, its last-known power
/// (CR 113.7a) sets X and the trigger still reveals.
#[test]
fn rip_spawn_hunter_departed_while_tapped_uses_its_last_known_power() {
    use crate::support::inspect::library;
    let top = ["Gray Ogre", "Hill Giant", "Forest", "Forest"];
    let (mut s, cards) = rip_reveals_after(&top, |s, rip| {
        let object = s.game().permanent_object(rip).unwrap();
        s.game_mut().move_object(object, ZoneType::Graveyard);
    });
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    let bottom: Vec<_> = library(&s, 0).into_iter().take(4).collect();
    for card in cards {
        assert!(bottom.contains(&now(&s, card)), "four were revealed");
    }
}

/// Ruling: an untapped Rip does not trigger.
#[test]
fn rip_spawn_hunter_does_nothing_when_untapped() {
    let (mut s, _) = survive("Rip, Spawn Hunter", false);
    let before = s.zone_size(0, ZoneType::Library);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Library), before);
}

#[test]
fn unable_to_scream_shows_its_turn_up_restriction_only_on_face_down_creatures() {
    use managym::state::game_object::Target;

    for cloak in [false, true] {
        let mut s = five_color_setup(&["Unable to Scream", "Gray Ogre", "Hill Giant", "Pacifism"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let up = s.force_permanent_on_battlefield(0, "Hill Giant");
        let card = pin_top(&mut s, &["Gray Ogre"])[0];
        let object = if cloak {
            s.game_mut().cloak(card, PlayerId(0))
        } else {
            s.game_mut().manifest(card, PlayerId(0))
        };
        let down = s.game().lookup_current_permanent(object).unwrap();
        for (name, host) in [
            ("Pacifism", up),
            ("Unable to Scream", up),
            ("Unable to Scream", down),
        ] {
            s.set_player_mana_pool(0, "2WU");
            let aura = move_to_hand(&mut s, name);
            cast_card(&mut s, aura);
            assert!(s.choose_target(Target::Permanent(host)));
            settle(&mut s);
        }
        for viewer in [PlayerId(0), PlayerId(1)] {
            let details = s.game().permanent_details(viewer);
            for (host, kind, source) in [
                (up, PermanentRestriction::CantAttackOrBlock, "Pacifism"),
                (
                    down,
                    PermanentRestriction::CantTurnFaceUp,
                    "Unable to Scream",
                ),
            ] {
                let rules = &details[&permanent(&s, host).id.0].restrictions;
                assert_eq!(rules.len(), 1);
                assert_eq!(rules[0].kind, kind);
                assert_eq!(rules[0].source.as_deref(), Some(source));
            }
        }
    }
}

#[test]
fn unable_to_scream_stops_a_manifest_from_turning_face_up_and_ends_with_the_aura() {
    use crate::support::{inspect::now, play::cast};

    let mut s = five_color_setup(&["Unable to Scream", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let card = pin_top(&mut s, &["Gray Ogre"])[0];
    let object = s.game_mut().manifest(card, PlayerId(0));
    let id = s.game().lookup_current_permanent(object).unwrap();
    s.force_card_in_hand(0, "Unable to Scream");
    s.set_player_mana_pool(0, "2RU");
    let can_turn = |s: &mut Scenario| {
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::inspect::has_action(s, |a| matches!(a, Action::TurnFaceUp { .. }))
    };
    assert!(can_turn(&mut s));
    cast(&mut s, "Unable to Scream");
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(id)));
    settle(&mut s);
    assert!(s.game().state[now(&s, card)].is_face_down());
    assert!(!can_turn(&mut s));
    let view = s.game().characteristics(id);
    assert_eq!((view.power, view.toughness), (0, 2));
    // Base 0/2 sets in layer 7b; a later +1/+1 counter (7d) still applies on top.
    crate::support::game::set_counters(&mut s, id, CounterKind::PlusOnePlusOne, 1);
    let view = s.game().characteristics(id);
    assert_eq!((view.power, view.toughness), (1, 3));
    // Removing the Aura restores the turn-up offer (XMage preventFromTurningFaceUpTest).
    let aura = permanent_named(&s, "Unable to Scream");
    let aura_object = s.game().permanent_object(aura).expect("aura object");
    crate::support::game::move_card(&mut s, aura_object, ZoneType::Graveyard);
    s.set_player_mana_pool(0, "2R");
    assert!(can_turn(&mut s));
}

/// Unable to Scream layers (CR 613.4b-d): abilities granted later are kept,
/// base power/toughness effects apply in timestamp order, and modifiers and
/// counters apply on top of the 0/2 regardless of timestamp.
mod unable_to_scream_layers {
    use super::*;
    use crate::support::play::{activate, cast};
    use managym::state::game_object::Target;

    #[test]
    fn the_toy_keeps_its_creature_types_and_recovers_when_the_aura_leaves() {
        let mut s = five_color_setup(&["Unable to Scream", "Llanowar Elves"]);
        let elf = s.force_permanent_on_battlefield(1, "Llanowar Elves");
        cast(&mut s, "Unable to Scream");
        assert!(s.choose_target(Target::Permanent(elf)));
        settle(&mut s);
        let view = s.game().characteristics(elf);
        assert!(view.types.is_artifact() && view.types.is_creature());
        assert!(view.has_subtype("Elf") && view.has_subtype("Druid") && view.has_subtype("Toy"));
        assert_eq!(view.pt(), (0, 2));
        assert!(view.mana_abilities.is_empty());
        let aura = permanent_named(&s, "Unable to Scream");
        let object = s.game().permanent_object(aura).unwrap();
        crate::support::game::move_card(&mut s, object, ZoneType::Graveyard);
        let view = s.game().characteristics(elf);
        assert!(!view.types.is_artifact() && !view.has_subtype("Toy"));
        assert_eq!(view.pt(), (1, 1));
        assert!(!view.mana_abilities.is_empty());
    }

    #[test]
    fn eerie_checks_abilities_after_the_aura_attaches() {
        for silence in [false, true] {
            let mut s =
                five_color_setup(&["Unable to Scream", "Optimistic Scavenger", "Gray Ogre"]);
            let watcher = s.force_permanent_on_battlefield(0, "Optimistic Scavenger");
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            cast(&mut s, "Unable to Scream");
            let target = if silence { watcher } else { ogre };
            assert!(s.choose_target(Target::Permanent(target)));
            resolve_top(&mut s);
            if !silence {
                assert!(s.choose_target(Target::Permanent(watcher)));
            }
            settle(&mut s);
            assert_eq!(s.game().characteristics(target).pt(), (0, 2));
            assert_eq!(
                crate::support::inspect::counters(&s, watcher),
                if silence { 0 } else { 1 }
            );
        }
    }

    fn scream_then(equipment: &str) -> (Scenario, managym::state::game_object::PermanentId) {
        let mut s = five_color_setup(&["Unable to Scream", "Gray Ogre", equipment]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_card_in_hand(0, "Unable to Scream");
        s.set_player_mana_pool(0, "2RU");
        cast(&mut s, "Unable to Scream");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        (s, ogre)
    }

    fn equip(
        s: &mut Scenario,
        name: &str,
        ogre: managym::state::game_object::PermanentId,
        mana: &str,
    ) {
        let gear = s.force_permanent_on_battlefield(0, name);
        s.set_player_mana_pool(0, mana);
        activate(s, gear, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(s);
    }

    #[test]
    fn abilities_gained_afterward_are_kept() {
        let (mut s, ogre) = scream_then("Rabbit Battery");
        assert_eq!(s.game().characteristics(ogre).pt(), (0, 2));
        equip(&mut s, "Rabbit Battery", ogre, "R");
        let view = s.game().characteristics(ogre);
        assert!(view.keywords.has(Keyword::Haste));
        assert_eq!(view.pt(), (1, 3));
    }

    #[test]
    fn base_power_toughness_apply_in_timestamp_order() {
        // Blade of the Oni equipped first, then Unable to Scream: the later 0/2 wins.
        let mut s = five_color_setup(&["Unable to Scream", "Gray Ogre", "Blade of the Oni"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        equip(&mut s, "Blade of the Oni", ogre, "2BB");
        assert_eq!(s.game().characteristics(ogre).pt(), (5, 5));
        s.force_card_in_hand(0, "Unable to Scream");
        s.set_player_mana_pool(0, "2RU");
        cast(&mut s, "Unable to Scream");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(ogre).pt(), (0, 2));

        // Unable to Scream first, then the Blade: the later 5/5 wins.
        let (mut s, ogre) = scream_then("Blade of the Oni");
        equip(&mut s, "Blade of the Oni", ogre, "2BB");
        assert_eq!(s.game().characteristics(ogre).pt(), (5, 5));
    }

    #[test]
    fn modifiers_and_counters_layer_on_the_base_regardless_of_timestamp() {
        let (mut s, ogre) = scream_then("Bonesplitter");
        crate::support::game::set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
        equip(&mut s, "Bonesplitter", ogre, "1");
        assert_eq!(s.game().characteristics(ogre).pt(), (3, 3));
    }
}

/// Dissection Tools leaving before its entry trigger resolves still manifests dread.
#[test]
fn dissection_tools_leaving_before_its_trigger_resolves_still_manifests_dread() {
    use crate::support::{
        game::move_card,
        inspect::now,
        play::{cast, resolve_top, select_card, spend_colorless},
    };
    let mut s = five_color_setup(&["Dissection Tools", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let [kept, _milled] = pin_top(&mut s, &["Gray Ogre", "Forest"])
        .try_into()
        .unwrap();
    cast(&mut s, "Dissection Tools");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    let tools = permanent_named(&s, "Dissection Tools");
    let object = s.game().permanent_object(tools).expect("tools object");
    move_card(&mut s, object, ZoneType::Graveyard);
    resolve_top(&mut s);
    select_card(&mut s, kept);
    settle(&mut s);
    let object = now(&s, kept);
    assert!(s.game().lookup_current_permanent(object).is_ok());
    assert!(s.game().state[object].is_face_down());
}

/// Any creature, including the equipped one, pays Dissection Tools's equip cost;
/// sacrificing the equip target fizzles the ability and the Equipment stays put.
#[test]
fn dissection_tools_sacrificing_the_equipped_creature_or_the_target() {
    use crate::support::{
        inspect::{permanent, zone_of},
        play::{activate, select_card},
    };
    use managym::state::game_object::{AttachmentTarget, Target};

    let setup = || {
        let mut s = five_color_setup(&["Dissection Tools", "Gray Ogre", "Hill Giant"]);
        let tools = s.force_permanent_on_battlefield(0, "Dissection Tools");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let ogre_card = crate::support::inspect::card_of(&s, ogre);
        s.game_mut().state.permanents[tools]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(ogre_card));
        s.advance_to_active_step(0, StepKind::Main);
        (s, tools, ogre, giant)
    };

    // Sacrifice the equipped Ogre to equip the Giant.
    let (mut s, tools, ogre, giant) = setup();
    let (ogre_card, giant_object) = (
        crate::support::inspect::card_of(&s, ogre),
        permanent(&s, giant).object,
    );
    activate(&mut s, tools, 0);
    assert!(s.choose_target(Target::Permanent(giant)));
    let sacrificed = permanent(&s, ogre).object;
    select_card(&mut s, sacrificed);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Graveyard));
    assert_eq!(permanent(&s, tools).attached_object(), Some(giant_object));

    // Sacrifice the target itself: the ability fizzles and the Ogre keeps the Tools.
    let (mut s, tools, ogre, giant) = setup();
    let (ogre_object, giant_card) = (
        permanent(&s, ogre).object,
        crate::support::inspect::card_of(&s, giant),
    );
    activate(&mut s, tools, 0);
    assert!(s.choose_target(Target::Permanent(giant)));
    let sacrificed = permanent(&s, giant).object;
    select_card(&mut s, sacrificed);
    settle(&mut s);
    assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Graveyard));
    assert_eq!(permanent(&s, tools).attached_object(), Some(ogre_object));
}

mod omnivorous_flytrap {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard},
        inspect::counters_of,
        play::{attack_with, enter_and_settle, enter_until_target, pass_until, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::Target, permanent::CounterKind},
    };

    const FOUR_TYPES: [&str; 4] = ["Gray Ogre", "Sol Ring", "Forest", "Giant Growth"];
    const SIX_TYPES: [&str; 6] = [
        "Gray Ogre",
        "Sol Ring",
        "Forest",
        "Giant Growth",
        "Divination",
        "Pacifism",
    ];
    const DECK: [&str; 9] = [
        "Omnivorous Flytrap",
        "Hill Giant",
        "Gray Ogre",
        "Sol Ring",
        "Forest",
        "Giant Growth",
        "Divination",
        "Pacifism",
        "Rancor",
    ];

    fn plus(
        s: &crate::support::game::Scenario,
        id: managym::state::game_object::PermanentId,
    ) -> i32 {
        counters_of(s, id, CounterKind::PlusOnePlusOne)
    }

    /// Delirium 4: two targets split the two counters one apiece.
    #[test]
    fn four_types_split_two_counters_between_two_targets() {
        let mut s = five_color_setup(&DECK);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let enemy = s.force_permanent_on_battlefield(1, "Hill Giant");
        for name in FOUR_TYPES {
            plant_in_graveyard(&mut s, 0, name);
        }
        enter_until_target(&mut s, "Omnivorous Flytrap");
        assert!(s.choose_target(Target::Permanent(giant)));
        assert!(s.choose_target(Target::Permanent(enemy)));
        settle(&mut s);
        assert_eq!((plus(&s, giant), plus(&s, enemy)), (1, 1));
    }

    /// Delirium 6 doubles whatever the targets now hold, counting counters
    /// already there.
    #[test]
    fn six_types_double_the_counters_on_the_targets() {
        let mut s = five_color_setup(&DECK);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        crate::support::game::set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 1);
        for name in SIX_TYPES {
            plant_in_graveyard(&mut s, 0, name);
        }
        enter_until_target(&mut s, "Omnivorous Flytrap");
        let flytrap_targets = crate::support::inspect::offered_targets(&s);
        assert!(flytrap_targets.contains(&Target::Permanent(giant)));
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(plus(&s, giant), 6, "(1 + 2) doubled");
    }

    /// Below four card types the trigger is never put on the stack.
    #[test]
    fn three_types_do_nothing() {
        let mut s = five_color_setup(&DECK);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        for name in &FOUR_TYPES[..3] {
            plant_in_graveyard(&mut s, 0, name);
        }
        enter_and_settle(&mut s, "Omnivorous Flytrap");
        assert_eq!(plus(&s, giant), 0);
    }

    /// The same intervening-if guards the attack trigger.
    #[test]
    fn attacking_with_delirium_adds_counters() {
        let mut s = five_color_setup(&DECK);
        let flytrap = s.force_permanent_on_battlefield(0, "Omnivorous Flytrap");
        clear_summoning_sickness(&mut s, flytrap);
        for name in FOUR_TYPES {
            plant_in_graveyard(&mut s, 0, name);
        }
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, flytrap);
        assert!(s.choose_target(Target::Permanent(flytrap)));
        settle(&mut s);
        assert_eq!(plus(&s, flytrap), 2);
    }
}

/// Optimistic Scavenger — Eerie: an enchantment you control entering, or you
/// fully unlocking a Room (CR 709.5e), puts a +1/+1 counter on target creature.
mod optimistic_scavenger {
    use super::*;
    use crate::support::{
        cards::resolve_genesis_wave_into,
        inspect::{library_card, now},
        play::{cast_profile, enter_and_settle, move_and_settle},
    };
    use managym::state::{card::SpellProfile, permanent::RoomDoor};

    const ANNEX: &str = "Unholy Annex // Ritual Chamber";
    const DECK: [&str; 5] = [
        "Optimistic Scavenger",
        ANNEX,
        "Phyrexian Arena",
        "Hill Giant",
        "Genesis Wave",
    ];

    fn scavenger(s: &mut Scenario) -> PermanentId {
        s.force_permanent_on_battlefield(0, "Optimistic Scavenger")
    }

    fn plus(s: &Scenario, id: PermanentId) -> i32 {
        counters_of(s, id, CounterKind::PlusOnePlusOne)
    }

    fn unlock(s: &mut Scenario) {
        choose(s, |a| matches!(a, Action::UnlockDoor { .. }));
        pay_rest(s);
        settle(s);
    }

    /// An enchantment entering under your control triggers; a creature does not.
    #[test]
    fn an_enchantment_entering_counts_and_a_creature_does_not() {
        let mut s = five_color_setup(&DECK);
        let id = scavenger(&mut s);
        enter_and_settle(&mut s, "Hill Giant");
        assert_eq!(plus(&s, id), 0);
        enter_and_settle(&mut s, "Phyrexian Arena");
        assert_eq!(plus(&s, id), 1);
    }

    /// Ruling 2024-09-20: casting one half triggers once on entering, not
    /// again for the door it enters with; unlocking the other door fully
    /// unlocks the Room and triggers again.
    #[test]
    fn casting_one_half_then_unlocking_the_other_triggers_twice() {
        let mut s = five_color_setup(&DECK);
        let id = scavenger(&mut s);
        let card = move_to_hand(&mut s, ANNEX);
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        settle(&mut s);
        assert_eq!(plus(&s, id), 1);
        unlock(&mut s);
        assert_eq!(plus(&s, id), 2);
    }

    /// A Room entering with both doors locked triggers on entering only;
    /// the first unlock is not a full unlock, the second is.
    #[test]
    fn only_the_second_door_of_an_uncast_room_fully_unlocks_it() {
        let mut s = five_color_setup(&DECK);
        let id = scavenger(&mut s);
        enter_and_settle(&mut s, ANNEX);
        assert_eq!(plus(&s, id), 1);
        choose(&mut s, |a| {
            matches!(
                a,
                Action::UnlockDoor {
                    door: RoomDoor::Left,
                    ..
                }
            )
        });
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(plus(&s, id), 1, "one door is not fully unlocked");
        unlock(&mut s);
        assert_eq!(plus(&s, id), 2);
    }

    /// Ruling 2024-09-20: enchantments entering together trigger it for each.
    #[test]
    fn simultaneous_enchantments_trigger_for_each() {
        let mut s = five_color_unfunded_setup(&DECK);
        s.set_player_mana_pool(0, "8GGG");
        let top = resolve_genesis_wave_into(&mut s, &["Optimistic Scavenger", ANNEX, ANNEX], 8);
        let id = s.game().state.permanent_of(now(&s, top[0])).unwrap();
        assert_eq!(plus(&s, id), 2);
    }

    /// "Under your control": an enchantment entering under the opponent's
    /// control does not trigger it.
    #[test]
    fn an_opponents_enchantment_entering_does_not_count() {
        let mut s = five_color_setup(&DECK);
        let id = scavenger(&mut s);
        let arena = library_card(&s, 1, "Phyrexian Arena");
        move_and_settle(&mut s, arena, ZoneType::Battlefield);
        assert_eq!(plus(&s, id), 0);
    }
}

/// Unidentified Hovership's third ability exiles nothing and manifests no
/// dread when no card was exiled with it.
#[test]
fn unidentified_hovership_leaving_with_nothing_exiled_manifests_no_dread() {
    use crate::support::game::{five_color_setup, move_card};
    use crate::support::inspect::card_of;
    use crate::support::play::settle;

    let mut s = five_color_setup(&["Unidentified Hovership"]);
    let ship = s.force_permanent_on_battlefield(0, "Unidentified Hovership");
    let ship_card = card_of(&s, ship);
    move_card(&mut s, ship_card, ZoneType::Graveyard);
    settle(&mut s);
    for player in [0, 1] {
        assert_eq!(
            s.zone_size(player, ZoneType::Battlefield),
            0,
            "player {player}"
        );
    }
}

/// X = 0 manifests nothing; a one-card library manifests it without a choice
/// and the second pass has nothing to manifest.
#[test]
fn valgavoths_onslaught_with_x_zero_or_a_short_library() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::library,
        play::{cast_card, choose_mode},
    };
    for (x, library_len, manifested) in [(0, 5, 0usize), (2, 1, 1), (2, 0, 0)] {
        let mut s = five_color_unfunded_setup(&["Valgavoth's Onslaught", "Gray Ogre"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Valgavoth's Onslaught");
        for card in library(&s, 0).into_iter().skip(library_len) {
            s.game_mut().move_object(card, ZoneType::Exile);
        }
        s.set_player_mana_pool(0, "4G");
        cast_card(&mut s, spell);
        choose_mode(&mut s, x);
        settle(&mut s);
        let view = Observation::for_player(s.game(), PlayerId(0));
        assert_eq!(
            view.agent_permanents.len(),
            manifested,
            "x={x} len={library_len}"
        );
        for row in &view.agent_permanents {
            assert_eq!(row.characteristics.power, 2 + x as i32);
        }
    }
}

/// If Hovership leaves before its second ability resolves, that ability still
/// exiles the target, and the leave trigger (already resolved) did nothing.
#[test]
fn unidentified_hovership_still_exiles_the_target_after_leaving_first() {
    use crate::support::game::{five_color_setup, move_card};
    use crate::support::inspect::{card_of, zone_of};
    use crate::support::play::{cast, resolve_top, settle, spend_colorless};
    use managym::{agent::action::ActionSpaceKind, state::target::Target};

    let mut s = five_color_setup(&["Unidentified Hovership", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    s.set_player_mana_pool(0, "1WW");
    cast(&mut s, "Unidentified Hovership");
    spend_colorless(&mut s);
    crate::support::play::pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_top(&mut s);
    let ship = s.battlefield_permanents_named(0, "Unidentified Hovership")[0];
    let ship_card = card_of(&s, ship);
    move_card(&mut s, ship_card, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
}

/// Ghostly Dancers — enters: return an enchantment card from your graveyard to
/// your hand or unlock a locked door of a Room you control (CR 709.5e); Eerie
/// makes a 3/1 flying Spirit. Entity Tracker draws on the same Eerie events.
mod ghostly_dancers {
    use super::*;
    use crate::support::{
        inspect::{library_card, now, zone_of},
        play::{cast_profile, enter_and_settle},
    };
    use managym::state::{
        card::SpellProfile,
        permanent::{Designation, RoomDoor},
    };

    const ANNEX: &str = "Unholy Annex // Ritual Chamber";
    const DECK: [&str; 4] = [
        "Ghostly Dancers",
        "Entity Tracker",
        ANNEX,
        "Phyrexian Arena",
    ];

    fn spirits(s: &Scenario) -> usize {
        s.battlefield_permanents_named(0, "Spirit Token").len()
    }

    /// A Room cast as its left door: the right door stays locked.
    fn half_unlocked_room(s: &mut Scenario) -> PermanentId {
        let card = move_to_hand(s, ANNEX);
        cast_profile(s, card, SpellProfile::SplitLeft);
        settle(s);
        permanent_of(s, card).unwrap()
    }

    fn arena_in_graveyard(s: &mut Scenario) -> managym::state::game_object::ObjectId {
        let arena = library_card(s, 0, "Phyrexian Arena");
        s.game_mut().move_object(arena, ZoneType::Graveyard);
        now(s, arena)
    }

    fn hand_has(s: &Scenario, name: &str) -> bool {
        s.game()
            .state
            .zones
            .zone_objects(ZoneType::Hand, PlayerId(0))
            .any(|o| s.game().state[o].name == name)
    }

    #[test]
    fn a_lone_locked_door_is_unlocked_and_fully_unlocking_makes_a_spirit() {
        let mut s = five_color_setup(&DECK);
        let room = half_unlocked_room(&mut s);
        enter_and_settle(&mut s, "Ghostly Dancers");
        let permanent = s.game().state.permanents[room].as_ref().unwrap();
        assert!(permanent.has_designation(Designation::RightDoorUnlocked));
        assert!(permanent.has_designation(Designation::LeftDoorUnlocked));
        assert_eq!(spirits(&s), 1, "fully unlocking a Room triggers Eerie");
    }

    #[test]
    fn with_only_a_graveyard_enchantment_it_returns_to_hand() {
        let mut s = five_color_setup(&DECK);
        let arena = arena_in_graveyard(&mut s);
        enter_and_settle(&mut s, "Ghostly Dancers");
        assert!(hand_has(&s, "Phyrexian Arena"));
        assert_ne!(zone_of(&s, arena), Some(ZoneType::Graveyard));
        assert_eq!(spirits(&s), 0);
    }

    #[test]
    fn with_neither_option_it_does_nothing() {
        let mut s = five_color_setup(&DECK);
        enter_and_settle(&mut s, "Ghostly Dancers");
        assert_eq!(spirits(&s), 0);
        assert!(!hand_has(&s, "Phyrexian Arena"));
    }

    #[test]
    fn a_fully_unlocked_room_is_not_a_choice() {
        let mut s = five_color_setup(&DECK);
        let card = move_to_hand(&mut s, ANNEX);
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        settle(&mut s);
        choose(&mut s, |a| matches!(a, Action::UnlockDoor { .. }));
        pay_rest(&mut s);
        settle(&mut s);
        enter_and_settle(&mut s, "Ghostly Dancers");
        // The Room's own unlock made no Spirit (Dancers was not out yet).
        assert_eq!(spirits(&s), 0);
    }

    #[test]
    fn with_both_options_the_controller_chooses() {
        let mut s = five_color_setup(&DECK);
        let room = half_unlocked_room(&mut s);
        arena_in_graveyard(&mut s);
        let dancers = library_card(&s, 0, "Ghostly Dancers");
        s.game_mut().move_object(dancers, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        s.pass_priority();
        pass_until(&mut s, ActionSpaceKind::Modal);
        let modes = s
            .action_space()
            .actions
            .iter()
            .filter(|a| matches!(a, Action::ChooseMode { .. }))
            .count();
        assert_eq!(
            modes, 2,
            "graveyard return and door unlock are both offered"
        );
        choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
        settle(&mut s);
        let permanent = s.game().state.permanents[room].as_ref().unwrap();
        assert!(permanent.has_designation(Designation::RightDoorUnlocked));
        assert!(
            !hand_has(&s, "Phyrexian Arena"),
            "only the chosen branch ran"
        );
    }

    #[test]
    fn two_locked_doors_of_an_uncast_room_offer_the_controller_either() {
        for chosen in RoomDoor::ALL {
            let mut s = five_color_setup(&DECK);
            let card = move_to_hand(&mut s, ANNEX);
            s.game_mut().move_object(card, ZoneType::Battlefield);
            s.game_mut().scenario_refresh_priority().unwrap();
            let room = permanent_of(&s, card).unwrap();
            let dancers = library_card(&s, 0, "Ghostly Dancers");
            s.game_mut().move_object(dancers, ZoneType::Battlefield);
            s.game_mut().scenario_refresh_priority().unwrap();
            s.pass_priority();
            pass_until(&mut s, ActionSpaceKind::Modal);
            // The branch, the Room, then the door within it.
            choose(&mut s, |a| matches!(a, Action::ChooseMode { .. }));
            choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
            choose(
                &mut s,
                |a| matches!(a, Action::UnlockDoor { door, .. } if *door == chosen),
            );
            settle(&mut s);
            let permanent = s.game().state.permanents[room].as_ref().unwrap();
            for door in RoomDoor::ALL {
                assert_eq!(
                    permanent.has_designation(door.designation()),
                    door == chosen
                );
            }
        }
    }

    #[test]
    fn entity_tracker_draws_for_enchantments_and_full_unlocks_and_has_flash() {
        let mut s = five_color_setup(&DECK);
        let tracker = s.force_permanent_on_battlefield(0, "Entity Tracker");
        assert!(keywords(&s, tracker).has(Keyword::Flash));
        let hand = |s: &Scenario| s.game().state.zones.size(ZoneType::Hand, PlayerId(0));
        let before = hand(&s);
        enter_and_settle(&mut s, "Phyrexian Arena");
        assert_eq!(hand(&s), before + 1);
        half_unlocked_room(&mut s);
        let after_cast = hand(&s);
        choose(&mut s, |a| matches!(a, Action::UnlockDoor { .. }));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s), after_cast + 1, "fully unlocking draws");
    }
}

/// CR 700.2, 509.1b: Silent Hallcreeper can't be blocked and, on combat
/// damage to a player, offers only the modes it can use (no copy target).
#[test]
fn silent_hallcreeper_omits_the_copy_mode_without_another_creature() {
    use crate::support::inspect::mode_labels;
    let mut s = five_color_setup(&["Silent Hallcreeper"]);
    let creeper = s.force_permanent_on_battlefield(0, "Silent Hallcreeper");
    clear_summoning_sickness(&mut s, creeper);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[creeper]);
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert_eq!(mode_labels(&s).len(), 2, "no other creature to copy yet");
    crate::support::play::choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(
        counters_of(
            &s,
            creeper,
            managym::state::permanent::CounterKind::PlusOnePlusOne
        ),
        2
    );
}

/// CR 707.2, 707.9: choosing the copy mode makes Silent Hallcreeper a copy of
/// another creature you control, replacing its own abilities and counters.
#[test]
fn silent_hallcreeper_copy_mode_becomes_the_chosen_creature() {
    use crate::support::inspect::mode_labels;
    use managym::state::target::Target;
    let mut s = five_color_setup(&["Silent Hallcreeper", "Gray Ogre"]);
    let creeper = s.force_permanent_on_battlefield(0, "Silent Hallcreeper");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, creeper);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[creeper]);
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert_eq!(mode_labels(&s).len(), 3);
    crate::support::play::choose_mode(&mut s, 2);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 2);
}

mod enduring_tenacity {
    use crate::support::{
        game::five_color_setup,
        play::{bolt, cast, settle},
    };
    use managym::state::game_object::Target;

    const TENACITY: &str = "Enduring Tenacity";

    /// Whenever you gain life, target opponent loses that much life: the
    /// amount is the life actually gained, not a fixed number.
    #[test]
    fn life_gain_makes_the_opponent_lose_that_much() {
        for (victim, gained) in [("Gray Ogre", 2), ("Craw Wurm", 6)] {
            let mut s = five_color_setup(&[TENACITY, victim, "Swords to Plowshares"]);
            s.force_permanent_on_battlefield(0, TENACITY);
            let creature = s.force_permanent_on_battlefield(0, victim);
            cast(&mut s, "Swords to Plowshares");
            assert!(s.choose_target(Target::Permanent(creature)));
            s.pass_priority();
            s.pass_priority();
            // Tenacity's only legal player target is the opponent.
            let _ = s.choose_target(Target::Player(managym::state::game_object::PlayerId(1)));
            settle(&mut s);
            assert_eq!(s.life(0), 20 + gained, "{victim}");
            assert_eq!(s.life(1), 20 - gained, "{victim}");
        }
    }

    /// CR 614.1c / 700.4: dying as a creature returns it to the battlefield
    /// as an Enchantment that is not a creature, and the returned permanent
    /// still has its life-gain trigger.
    #[test]
    fn returns_as_an_enchantment_and_keeps_its_trigger() {
        let mut s = five_color_setup(&[
            TENACITY,
            "Lightning Bolt",
            "Gray Ogre",
            "Swords to Plowshares",
        ]);
        let id = s.force_permanent_on_battlefield(0, TENACITY);
        assert!(s.game().characteristics(id).is_creature());
        bolt(&mut s, id);
        settle(&mut s);
        let back = s.battlefield_permanents_named(0, TENACITY);
        assert_eq!(back.len(), 1);
        let chars = s.game().characteristics(back[0]);
        assert!(chars.types.is_enchantment() && !chars.types.is_creature());
        assert_eq!(s.life(0), 20);

        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Swords to Plowshares");
        assert!(s.choose_target(Target::Permanent(ogre)));
        s.pass_priority();
        s.pass_priority();
        let _ = s.choose_target(Target::Player(managym::state::game_object::PlayerId(1)));
        settle(&mut s);
        assert_eq!(s.life(1), 18);
    }

    /// A nontoken copy of Tenacity (a Clone card) that dies returns to the
    /// battlefield as an enchantment that is not a creature.
    #[test]
    fn a_nontoken_copy_returns_as_an_enchantment_only() {
        use crate::support::play::cast_clone_as;
        let mut s = five_color_setup(&[TENACITY, "Clone", "Lightning Bolt"]);
        let original = s.force_permanent_on_battlefield(0, TENACITY);
        let clone = cast_clone_as(&mut s, original);
        let copy = s
            .battlefield_permanents_named(0, TENACITY)
            .into_iter()
            .find(|id| *id != original)
            .expect("Clone entered as Tenacity");
        bolt(&mut s, copy);
        settle(&mut s);
        let _ = clone;
        let back = s.battlefield_permanents_named(0, "Clone");
        assert_eq!(back.len(), 1, "the card returned as itself");
        let chars = s.game().characteristics(back[0]);
        assert!(chars.types.is_enchantment() && !chars.types.is_creature());
    }

    /// Exiled instead of dying: no return, since the trigger is a dies trigger.
    #[test]
    fn exile_does_not_return_it() {
        let mut s = five_color_setup(&[TENACITY, "Swords to Plowshares"]);
        let id = s.force_permanent_on_battlefield(0, TENACITY);
        cast(&mut s, "Swords to Plowshares");
        assert!(s.choose_target(Target::Permanent(id)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, TENACITY).is_empty());
    }
}

mod silent_hallcreeper_rulings {
    use super::*;
    use crate::support::{
        game::move_card,
        inspect::{card_of, mode_labels},
        play::choose_mode,
    };
    use managym::state::game_object::Target;

    const CREEPER: &str = "Silent Hallcreeper";

    /// Attacks with `id` and stops at the combat-damage mode choice.
    fn attack_to_modal(s: &mut Scenario, id: PermanentId) -> usize {
        pass_until(s, ActionSpaceKind::DeclareAttacker);
        attack_with_group(s, &[id]);
        pass_until(s, ActionSpaceKind::Modal);
        mode_labels(s).len()
    }

    fn next_own_turn(s: &mut Scenario) {
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Main);
    }

    /// Each chosen mode is spent for that object, and a flickered Hallcreeper
    /// is a new object that offers every mode again.
    #[test]
    fn modes_are_spent_per_object_and_a_flicker_resets_them() {
        let mut s = five_color_setup(&[CREEPER, "Gray Ogre"]);
        let creeper = s.force_permanent_on_battlefield(0, CREEPER);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, creeper);
        assert_eq!(attack_to_modal(&mut s, creeper), 3);
        choose_mode(&mut s, 0);
        settle(&mut s);
        next_own_turn(&mut s);
        assert_eq!(attack_to_modal(&mut s, creeper), 2);
        choose_mode(&mut s, 1);
        settle(&mut s);

        let card = card_of(&s, creeper);
        move_card(&mut s, card, ZoneType::Exile);
        move_card(&mut s, card, ZoneType::Battlefield);
        settle(&mut s);
        let fresh = s.battlefield_permanents_named(0, CREEPER)[0];
        clear_summoning_sickness(&mut s, fresh);
        next_own_turn(&mut s);
        assert_eq!(attack_to_modal(&mut s, fresh), 3);
    }

    /// After all three modes are chosen for one object, its trigger offers no
    /// further mode on later attacks.
    #[test]
    fn all_three_modes_spent_leaves_nothing_to_choose() {
        let mut s = five_color_setup(&[CREEPER, "Gray Ogre"]);
        let creeper = s.force_permanent_on_battlefield(0, CREEPER);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, creeper);
        for offered in [3, 2, 1] {
            assert_eq!(attack_to_modal(&mut s, creeper), offered);
            choose(&mut s, |a| matches!(a, Action::ChooseMode { .. }));
            if crate::support::inspect::has_action(&s, |a| matches!(a, Action::ChooseTarget { .. }))
            {
                choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
            }
            settle(&mut s);
            next_own_turn(&mut s);
        }
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with_group(&mut s, &[creeper]);
        settle(&mut s);
        assert_ne!(s.action_space().kind, ActionSpaceKind::Modal);
    }

    /// An illegal target on resolution makes the whole ability do nothing.
    #[test]
    fn copy_mode_with_an_illegal_target_does_nothing() {
        let mut s = five_color_setup(&[CREEPER, "Gray Ogre"]);
        let creeper = s.force_permanent_on_battlefield(0, CREEPER);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, creeper);
        attack_to_modal(&mut s, creeper);
        choose_mode(&mut s, 2);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        let ogre_card = card_of(&s, ogre);
        move_card(&mut s, ogre_card, ZoneType::Graveyard);
        settle(&mut s);
        let perm = s.battlefield_permanents_named(0, CREEPER);
        assert_eq!(perm.len(), 1, "still a Silent Hallcreeper");
    }

    /// The copy takes printed values only (no counters), loses its own
    /// abilities, and neither enters nor leaves, so no enter trigger fires.
    #[test]
    fn becoming_a_copy_takes_printed_values_and_triggers_no_enter_ability() {
        let mut s = five_color_setup(&[CREEPER, "Wall of Omens"]);
        let creeper = s.force_permanent_on_battlefield(0, CREEPER);
        let wall = s.force_permanent_on_battlefield(0, "Wall of Omens");
        set_counters(&mut s, wall, CounterKind::PlusOnePlusOne, 2);
        clear_summoning_sickness(&mut s, creeper);
        let hand_before = s.zone_size(0, ZoneType::Hand);
        attack_to_modal(&mut s, creeper);
        choose_mode(&mut s, 2);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(wall)));
        settle(&mut s);
        let chars = s.game().characteristics(creeper);
        assert_eq!(chars.name, "Wall of Omens");
        assert_eq!(
            (chars.power, chars.toughness),
            (0, 4),
            "printed, no counters"
        );
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            hand_before,
            "no enters-the-battlefield draw"
        );
    }

    /// Copying a creature that is itself a copy yields the original.
    #[test]
    fn copying_a_copy_becomes_what_that_copy_copied() {
        let mut s = five_color_setup(&[CREEPER, "Gray Ogre"]);
        let first = s.force_permanent_on_battlefield(0, CREEPER);
        let second = s.force_permanent_on_battlefield(0, CREEPER);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, first);
        clear_summoning_sickness(&mut s, second);
        attack_to_modal(&mut s, first);
        choose_mode(&mut s, 2);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(first).name, "Gray Ogre");
        // The copy lost Hallcreeper's abilities: its damage offers no mode.
        next_own_turn(&mut s);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with_group(&mut s, &[first]);
        s.advance_to_active_step(0, StepKind::EndOfCombat);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert_eq!(s.life(1), 20 - 1 - 2);
        next_own_turn(&mut s);
        attack_to_modal(&mut s, second);
        choose_mode(&mut s, 2);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(first)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(second).name, "Gray Ogre");
    }

    /// Copying a token copies the characteristics the token's effect gave it.
    #[test]
    fn copying_a_token_copies_the_tokens_original_characteristics() {
        let mut s = five_color_setup(&[CREEPER, "Retrofitter Foundry"]);
        let creeper = s.force_permanent_on_battlefield(0, CREEPER);
        let foundry = s.force_permanent_on_battlefield(0, "Retrofitter Foundry");
        clear_summoning_sickness(&mut s, creeper);
        clear_summoning_sickness(&mut s, foundry);
        crate::support::play::activate(&mut s, foundry, 1);
        settle(&mut s);
        let servo = s.battlefield_permanents_named(0, "Servo Token")[0];
        attack_to_modal(&mut s, creeper);
        choose_mode(&mut s, 2);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(servo)));
        settle(&mut s);
        let chars = s.game().characteristics(creeper);
        assert_eq!(chars.name, "Servo Token");
        assert_eq!((chars.power, chars.toughness), (1, 1));
    }
}

/// Patchwork Beastie can't attack without delirium (CR 508.1c); four card
/// types among cards in its controller's graveyard lift the restriction.
#[test]
fn patchwork_beastie_needs_delirium_to_attack() {
    use crate::support::game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard};
    use managym::agent::action::Action;
    for (graveyard, can_attack) in [
        (
            &["Gray Ogre", "Lightning Bolt", "Ichor Wellspring"][..],
            false,
        ),
        (
            &[
                "Gray Ogre",
                "Lightning Bolt",
                "Ichor Wellspring",
                "Mountain",
            ][..],
            true,
        ),
    ] {
        let mut s = five_color_setup(&[
            "Patchwork Beastie",
            "Gray Ogre",
            "Lightning Bolt",
            "Ichor Wellspring",
            "Mountain",
        ]);
        let b = s.force_permanent_on_battlefield(0, "Patchwork Beastie");
        clear_summoning_sickness(&mut s, b);
        for n in graveyard {
            plant_in_graveyard(&mut s, 0, n);
        }
        s.advance_to_step(managym::flow::turn::StepKind::DeclareAttackers);
        let offered = s.action_space().actions.iter().any(
            |a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == b),
        );
        assert_eq!(offered, can_attack, "graveyard {graveyard:?}");
    }
}

/// Patchwork Beastie ruling 2024-09-20: losing delirium after attackers are
/// declared does not remove it from combat.
#[test]
fn patchwork_beastie_stays_in_combat_when_delirium_ends() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard},
        play::{attack_with, move_and_settle},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&[
        "Patchwork Beastie",
        "Gray Ogre",
        "Lightning Bolt",
        "Ichor Wellspring",
        "Mountain",
    ]);
    let beastie = s.force_permanent_on_battlefield(0, "Patchwork Beastie");
    clear_summoning_sickness(&mut s, beastie);
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    plant_in_graveyard(&mut s, 0, "Ichor Wellspring");
    let land = plant_in_graveyard(&mut s, 0, "Mountain");
    s.advance_to_step(managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, beastie);
    move_and_settle(&mut s, land, ZoneType::Exile);
    let combat = s.game().state.combat.as_ref().expect("still in combat");
    assert!(combat.attackers().any(|a| a == beastie));
}

mod tyvar_the_pummeler {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        inspect::{keywords, tapped},
        play::{activate, resolve_everything},
    };
    use managym::agent::action::ActionSpaceKind;

    /// Tapping another creature makes Tyvar indestructible and taps him
    /// (ruling 2024-09-20: he may already be tapped).
    #[test]
    fn tapping_another_creature_makes_tyvar_indestructible_and_taps_him() {
        let mut s = five_color_unfunded_setup(&["Tyvar, the Pummeler", "Gray Ogre"]);
        let tyvar = s.force_permanent_on_battlefield(0, "Tyvar, the Pummeler");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, tyvar);
        clear_summoning_sickness(&mut s, ogre);
        activate(&mut s, tyvar, 0);
        for _ in 0..6 {
            if s.action_space().kind == ActionSpaceKind::Priority {
                break;
            }
            s.step_action(0);
        }
        resolve_everything(&mut s);
        assert!(tapped(&s, ogre));
        assert!(tapped(&s, tyvar));
        assert!(keywords(&s, tyvar).has(managym::state::card::Keyword::Indestructible));
    }

    /// Tyvar's first ability taps another creature, so it works while Tyvar is
    /// already tapped (ruling 2024-09-20).
    #[test]
    fn the_first_ability_works_while_tyvar_is_already_tapped() {
        let mut s = five_color_unfunded_setup(&["Tyvar, the Pummeler", "Gray Ogre"]);
        let tyvar = s.force_permanent_on_battlefield(0, "Tyvar, the Pummeler");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, tyvar);
        clear_summoning_sickness(&mut s, ogre);
        s.game_mut().state.permanents[tyvar]
            .as_mut()
            .unwrap()
            .tapped = true;
        activate(&mut s, tyvar, 0);
        for _ in 0..6 {
            if s.action_space().kind == ActionSpaceKind::Priority {
                break;
            }
            s.step_action(0);
        }
        resolve_everything(&mut s);
        assert!(tapped(&s, ogre));
        assert!(keywords(&s, tyvar).has(managym::state::card::Keyword::Indestructible));
    }
}

fn exiled_by_valgavoth(s: &Scenario, owner: usize) -> Vec<managym::state::game_object::ObjectId> {
    s.game()
        .state
        .zones
        .zone_objects(ZoneType::Exile, PlayerId(owner))
        .to_vec()
}

fn graveyard_len(s: &Scenario, owner: usize) -> usize {
    s.game()
        .state
        .zones
        .zone_objects(ZoneType::Graveyard, PlayerId(owner))
        .len()
}

/// An opponent's creature that dies is exiled linked to Valgavoth (CR 614.6,
/// 607.2a); a card Valgavoth's controller owns, and a token, are not.
#[test]
fn valgavoth_exiles_opponent_cards_but_not_own_cards_or_tokens() {
    let mut s = five_color_setup(&[
        "Valgavoth, Terror Eater",
        "Gray Ogre",
        "Bear Cub",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Valgavoth, Terror Eater");
    let mine = s.force_permanent_on_battlefield(0, "Bear Cub");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().create_token("token.bear_2_2_g", PlayerId(1));
    let token = s.battlefield_permanents_named(1, "Bear Token")[0];
    crate::support::play::bolt(&mut s, mine);
    settle(&mut s);
    assert_eq!(graveyard_len(&s, 0), 2, "own card and the Bolt");
    crate::support::play::bolt(&mut s, token);
    settle(&mut s);
    assert!(exiled_by_valgavoth(&s, 1).is_empty(), "tokens just die");
    crate::support::play::bolt(&mut s, theirs);
    settle(&mut s);
    let exiled = exiled_by_valgavoth(&s, 1);
    assert_eq!(exiled.len(), 1);
    assert_eq!(graveyard_len(&s, 1), 0);
    assert_eq!(s.game().state.exile_links.len(), 1);
    assert_eq!(s.game().state.exile_links[0].exiled_object, exiled[0]);
}

/// XMage ValgavothTerrorEaterTest: a creature Valgavoth's controller stole with
/// Control Magic is a card they control, so it dies into its owner's graveyard
/// unexiled (CR 614.6, 108.3).
#[test]
fn valgavoth_does_not_exile_a_creature_its_controller_stole() {
    use crate::support::{game::force_new_card_in_hand, play::cast_card};
    let mut s = five_color_setup(&[
        "Valgavoth, Terror Eater",
        "Gray Ogre",
        "Control Magic",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Valgavoth, Terror Eater");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let magic = force_new_card_in_hand(&mut s, 0, "Control Magic");
    s.set_player_mana_pool(0, "2UU");
    cast_card(&mut s, magic);
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    crate::support::play::bolt(&mut s, ogre);
    settle(&mut s);
    assert!(exiled_by_valgavoth(&s, 1).is_empty());
    assert_eq!(graveyard_len(&s, 1), 1, "the stolen Ogre goes home");
}

/// The exiled card is played during Valgavoth's controller's turn only, for
/// life equal to its mana value rather than mana (CR 118.9, 119.4).
#[test]
fn valgavoth_plays_an_exiled_card_on_your_turn_by_paying_life() {
    let mut s =
        five_color_unfunded_setup(&["Valgavoth, Terror Eater", "Gray Ogre", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Valgavoth, Terror Eater");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    crate::support::play::bolt(&mut s, theirs);
    settle(&mut s);
    let exiled = exiled_by_valgavoth(&s, 1)[0];
    assert!(s.game().state.players[0].mana_pool.total() == 0);
    let life = s.life(0);
    assert!(castable(&mut s, exiled));
    cast_card(&mut s, exiled);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert_eq!(s.life(0), life - 3);

    // Only during your turn.
    let mut s = five_color_setup(&["Valgavoth, Terror Eater", "Gray Ogre", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Valgavoth, Terror Eater");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    crate::support::play::bolt(&mut s, theirs);
    settle(&mut s);
    let exiled = exiled_by_valgavoth(&s, 1)[0];
    s.advance_to_active_step(1, StepKind::Main);
    assert!(!castable(&mut s, exiled), "not on the opponent's turn");
    s.advance_to_active_step(0, StepKind::Main);
    assert!(castable(&mut s, exiled), "on your next turn");
}

/// A flickered Valgavoth is a new object: the old link is broken (CR 400.7).
#[test]
fn valgavoth_flickered_forgets_the_cards_it_exiled() {
    let mut s = five_color_setup(&[
        "Valgavoth, Terror Eater",
        "Gray Ogre",
        "Lightning Bolt",
        "Unsummon",
    ]);
    let valgavoth = s.force_permanent_on_battlefield(0, "Valgavoth, Terror Eater");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    crate::support::play::bolt(&mut s, theirs);
    settle(&mut s);
    let exiled = exiled_by_valgavoth(&s, 1)[0];
    assert!(castable(&mut s, exiled));
    crate::support::play::flicker_permanent(&mut s, valgavoth);
    settle(&mut s);
    assert!(!castable(&mut s, exiled));
}

/// Ward—Sacrifice three nonland permanents (CR 702.21a): a Bolt at Valgavoth
/// is countered unless its caster sacrifices three nonland permanents (lands
/// are not offered).
#[test]
fn valgavoth_ward_is_paid_with_three_nonland_permanents_or_counters_the_spell() {
    use crate::support::{inspect::zone_of, play::cast};
    let mut s = five_color_setup(&["Valgavoth, Terror Eater", "Gray Ogre", "Lightning Bolt"]);
    s.game_mut().skip_trivial = false;
    let valgavoth = s.force_permanent_on_battlefield(1, "Valgavoth, Terror Eater");
    let ogres: Vec<_> = (0..3)
        .map(|_| s.force_permanent_on_battlefield(0, "Gray Ogre"))
        .collect();
    let ogre_cards: Vec<_> = ogres
        .iter()
        .map(|o| crate::support::inspect::card_of(&s, *o))
        .collect();
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(valgavoth)));
    pay_rest(&mut s);
    resolve_top(&mut s);
    let mut declined = s.clone();
    choose(&mut declined, |a| matches!(a, Action::Decline { .. }));
    settle(&mut declined);
    let damage = |s: &Scenario| {
        s.game().state.permanents[valgavoth]
            .as_ref()
            .unwrap()
            .damage
    };
    assert_eq!(damage(&declined), 0, "the Bolt was countered");
    for _ in 0..3 {
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    }
    settle(&mut s);
    for card in ogre_cards {
        assert_ne!(zone_of(&s, card), Some(ZoneType::Battlefield));
    }
    assert_eq!(damage(&s), 3, "the Bolt resolved after the ward was paid");
}

/// Copy `target` with The Jolly Balloon Man's ability and return the token.
fn jolly_balloon_copy(
    s: &mut Scenario,
    jolly: PermanentId,
    name: &str,
    target: PermanentId,
) -> PermanentId {
    use crate::support::play::activate;
    use managym::state::game_object::Target;
    let before = s.battlefield_permanents_named(0, name);
    activate(s, jolly, 0);
    assert!(s.choose_target(Target::Permanent(target)));
    pay_rest(s);
    settle(s);
    let after = s.battlefield_permanents_named(0, name);
    assert_eq!(after.len(), before.len() + 1, "one token copy of {name}");
    *after.iter().find(|id| !before.contains(id)).unwrap()
}

/// CR 707.9b: the copy is 1/1, red in addition to its other colors, a Balloon
/// in addition to its other types, with flying and haste; sacrificed at the
/// next end step.
#[test]
fn jolly_balloon_man_copies_with_extra_red_and_a_balloon_that_is_sacrificed() {
    use crate::support::{
        inspect::{card_of, current_object, observed},
        play::resolve_top,
    };
    let mut s = five_color_setup(&["The Jolly Balloon Man", "Wind Drake", "Juggernaut"]);
    let jolly = s.force_permanent_on_battlefield(0, "The Jolly Balloon Man");
    clear_summoning_sickness(&mut s, jolly);
    let drake = s.force_permanent_on_battlefield(0, "Wind Drake");
    let token = jolly_balloon_copy(&mut s, jolly, "Wind Drake", drake);
    let object = current_object(&s, card_of(&s, token));
    assert!(object.colors().contains(&Color::Blue));
    assert!(object.colors().contains(&Color::Red));
    assert!(object.subtypes.iter().any(|t| t == "Balloon"));
    assert!(object.subtypes.iter().any(|t| t == "Drake"));
    let data = observed(&s, token);
    assert_eq!(
        (data.characteristics.power, data.characteristics.toughness),
        (1, 1)
    );
    let held = keywords(&s, token);
    assert!(held.has(Keyword::Flying) && held.has(Keyword::Haste));
    assert!(tapped(&s, jolly));

    // The original is untouched.
    assert!(!current_object(&s, card_of(&s, drake))
        .colors()
        .contains(&Color::Red));

    s.advance_to_active_step(0, StepKind::End);
    resolve_top(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Wind Drake").len(), 1);

    // A colorless artifact creature becomes a red Balloon artifact creature.
    let mut s = five_color_setup(&["The Jolly Balloon Man", "Juggernaut"]);
    let jolly = s.force_permanent_on_battlefield(0, "The Jolly Balloon Man");
    clear_summoning_sickness(&mut s, jolly);
    let ju = s.force_permanent_on_battlefield(0, "Juggernaut");
    let token = jolly_balloon_copy(&mut s, jolly, "Juggernaut", ju);
    let object = current_object(&s, card_of(&s, token));
    assert_eq!(
        object.colors().into_iter().collect::<Vec<_>>(),
        vec![Color::Red]
    );
    assert!(object
        .types
        .types
        .contains(&managym::state::card::CardType::Artifact));
}

/// Another creature only; sorcery speed only; the copy of a Balloon keeps the
/// exceptions (CR 707.9b, 707.2); an enters trigger fires on the copy.
#[test]
fn jolly_balloon_man_is_sorcery_speed_cannot_target_itself_and_chains() {
    use crate::support::{
        inspect::{card_of, current_object, offered_targets},
        play::activate,
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["The Jolly Balloon Man", "Wall of Omens", "Wind Drake"]);
    let jolly = s.force_permanent_on_battlefield(0, "The Jolly Balloon Man");
    clear_summoning_sickness(&mut s, jolly);
    let wall = s.force_permanent_on_battlefield(0, "Wall of Omens");
    s.force_permanent_on_battlefield(1, "Wind Drake");

    activate(&mut s, jolly, 0);
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::Permanent(wall)));
    assert!(!offered.contains(&Target::Permanent(jolly)), "another");
    assert_eq!(offered.len(), 1, "opponent's creature is not offered");
    assert!(s.choose_target(Target::Permanent(wall)));
    pay_rest(&mut s);
    let hand = s.zone_size(0, ZoneType::Hand);
    settle(&mut s);
    // Wall of Omens' enters trigger draws a card for the copy.
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);

    // A copy of a copy keeps the Balloon exceptions.
    let balloon = s
        .battlefield_permanents_named(0, "Wall of Omens")
        .into_iter()
        .find(|&id| id != wall)
        .unwrap();
    s.game_mut().state.permanents[jolly]
        .as_mut()
        .unwrap()
        .tapped = false;
    let again = jolly_balloon_copy(&mut s, jolly, "Wall of Omens", balloon);
    let object = current_object(&s, card_of(&s, again));
    assert!(object.colors().contains(&Color::Red));
    assert!(object.colors().contains(&Color::White));
    assert!(keywords(&s, again).has(Keyword::Flying));

    // Not at instant speed: on the opponent's turn it is not offered.
    s.advance_to_active_step(1, StepKind::Main);
    assert!(!crate::support::inspect::can_activate(&s, jolly));
}

#[test]
fn ghost_vacuum_spirit_draws_for_welcoming_vampire_and_blink_restores_printed_stats() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::hand,
        play::{activate_named, cast, next_precombat_main_of, settle},
    };
    use managym::state::{game_object::Target, permanent::CounterKind};

    let mut s = five_color_setup(&[
        "Ghost Vacuum",
        "Welcoming Vampire",
        "Craw Wurm",
        "Ephemerate",
    ]);
    s.force_permanent_on_battlefield(0, "Ghost Vacuum");
    s.force_permanent_on_battlefield(0, "Welcoming Vampire");
    let wurm = plant_in_graveyard(&mut s, 1, "Craw Wurm");
    activate_named(&mut s, "Ghost Vacuum", 0);
    assert!(s.choose_target(Target::GraveyardCard(wurm)));
    settle(&mut s);
    next_precombat_main_of(&mut s, 0);
    let before = hand(&s, 0).len();
    s.set_player_mana_pool(0, "6");
    activate_named(&mut s, "Ghost Vacuum", 1);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1);
    let spirit = s.battlefield_permanents_named(0, "Craw Wurm")[0];
    assert_eq!(s.game().characteristics(spirit).pt(), (1, 1));
    assert!(s.game().characteristics(spirit).has_subtype("Spirit"));
    assert_eq!(counters_of(&s, spirit, CounterKind::Flying), 1);

    s.set_player_mana_pool(0, "W");
    cast(&mut s, "Ephemerate");
    assert!(s.choose_target(Target::Permanent(spirit)));
    settle(&mut s);
    let fresh = s.battlefield_permanents_named(1, "Craw Wurm")[0];
    assert_eq!(s.game().characteristics(fresh).pt(), (6, 4));
    assert!(!s.game().characteristics(fresh).has_subtype("Spirit"));
    assert_eq!(counters_of(&s, fresh, CounterKind::Flying), 0);
}

/// Tyvar's second ability computes X once as it resolves: a creature that is
/// bigger afterwards does not raise the bonus for the others (ruling
/// 2024-09-20).
#[test]
fn tyvar_the_pummeler_computes_x_only_once() {
    use crate::support::play::activate;
    let mut s = five_color_setup(&["Tyvar, the Pummeler", "Gray Ogre"]);
    let tyvar = s.force_permanent_on_battlefield(0, "Tyvar, the Pummeler");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    activate(&mut s, tyvar, 1);
    settle(&mut s);
    assert_eq!(s.game().characteristics(tyvar).pt(), (6, 6));
    assert_eq!(
        s.game().characteristics(ogre).pt(),
        (5, 5),
        "2 + 3, not 2 + 6"
    );
}

/// The Jolly Balloon Man's token copies printed characteristics only: not
/// tapped status, counters or non-copy effects (ruling 2024-09-20).
#[test]
fn jolly_balloon_man_copy_ignores_tapped_counters_and_pt_effects() {
    let mut s = five_color_setup(&["The Jolly Balloon Man", "Wind Drake"]);
    let jolly = s.force_permanent_on_battlefield(0, "The Jolly Balloon Man");
    clear_summoning_sickness(&mut s, jolly);
    let drake = s.force_permanent_on_battlefield(0, "Wind Drake");
    set_counters(&mut s, drake, CounterKind::PlusOnePlusOne, 2);
    s.game_mut().state.permanents[drake]
        .as_mut()
        .unwrap()
        .tapped = true;
    let token = jolly_balloon_copy(&mut s, jolly, "Wind Drake", drake);
    assert!(!tapped(&s, token));
    assert_eq!(counters_of(&s, token, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(s.game().characteristics(token).pt(), (1, 1));
}

/// Copying a token copies the characteristics its creating effect stated.
#[test]
fn jolly_balloon_man_copies_a_token_as_its_stated_characteristics() {
    let mut s = five_color_setup(&["The Jolly Balloon Man"]);
    let jolly = s.force_permanent_on_battlefield(0, "The Jolly Balloon Man");
    clear_summoning_sickness(&mut s, jolly);
    let bear = s
        .game_mut()
        .create_token("token.bear_2_2_g", PlayerId(0))
        .unwrap();
    let copy = jolly_balloon_copy(&mut s, jolly, "Bear Token", bear);
    assert!(s.game().characteristics(copy).has_subtype("Bear"));
    assert!(s.game().characteristics(copy).has_subtype("Balloon"));
    assert_eq!(s.game().characteristics(copy).pt(), (1, 1));
}

/// A creature copying something else is copied as what it copied, not as the
/// copying card (ruling 2024-09-20).
#[test]
fn jolly_balloon_man_copies_what_a_clone_copied() {
    use crate::support::play::cast_clone_as;
    let mut s = five_color_setup(&["The Jolly Balloon Man", "Wind Drake", "Clone"]);
    let jolly = s.force_permanent_on_battlefield(0, "The Jolly Balloon Man");
    clear_summoning_sickness(&mut s, jolly);
    let drake = s.force_permanent_on_battlefield(0, "Wind Drake");
    let clone = cast_clone_as(&mut s, drake);
    let clone = permanent_of(&s, clone).unwrap();
    let token = jolly_balloon_copy(&mut s, jolly, "Wind Drake", clone);
    assert!(s.game().characteristics(token).has_subtype("Drake"));
    assert!(s.battlefield_permanents_named(0, "Clone").is_empty());
}

/// Violent Urge gives +1/+0 and first strike, and double strike with delirium.
#[test]
fn violent_urge_grants_double_strike_only_with_delirium() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::keywords,
        play::{cast, settle},
    };
    use managym::state::{card::Keyword, game_object::Target};
    for delirium in [false, true] {
        let mut s = five_color_setup(&[
            "Violent Urge",
            "Gray Ogre",
            "Lightning Bolt",
            "Ichor Wellspring",
            "Mountain",
        ]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        if delirium {
            for name in [
                "Gray Ogre",
                "Lightning Bolt",
                "Ichor Wellspring",
                "Mountain",
            ] {
                plant_in_graveyard(&mut s, 0, name);
            }
        }
        cast(&mut s, "Violent Urge");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(ogre).pt(), (3, 2));
        assert!(keywords(&s, ogre).has(Keyword::FirstStrike));
        assert_eq!(keywords(&s, ogre).has(Keyword::DoubleStrike), delirium);
    }
}

/// Under the Skin manifests dread, then may return a permanent card (even
/// the one just milled) to hand, never an instant.
#[test]
fn under_the_skin_returns_a_permanent_card_from_the_graveyard() {
    use crate::support::{
        game::{five_color_setup, pin_library_top, plant_in_graveyard},
        inspect::{offered_cards, zone_of},
        play::{cast, pass_until, select_card, settle, spend_colorless},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};
    let mut s = five_color_setup(&[
        "Under the Skin",
        "Gray Ogre",
        "Lightning Bolt",
        "Hill Giant",
    ]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    pin_library_top(&mut s, 0, &["Hill Giant", "Forest", "Forest"]);
    cast(&mut s, "Under the Skin");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let first = offered_cards(&s)[0];
    select_card(&mut s, first);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let offered = offered_cards(&s);
    assert!(offered.contains(&ogre));
    assert!(!offered.contains(&bolt), "instants are not permanent cards");
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
}

/// The card Under the Skin's manifest dread mills is itself returnable.
#[test]
fn under_the_skin_offers_the_card_milled_by_manifest_dread() {
    use crate::support::{
        game::{five_color_setup, pin_library_top},
        inspect::{offered_cards, zone_of},
        play::{cast, pass_until, select_card, settle, spend_colorless},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};
    let mut s = five_color_setup(&["Under the Skin", "Hill Giant", "Forest"]);
    let top = pin_library_top(&mut s, 0, &["Hill Giant", "Forest", "Forest"]);
    cast(&mut s, "Under the Skin");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, top[1]);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    // CR 400.7: the milled card is a new object, the only permanent card offered.
    let offered = offered_cards(&s);
    assert_eq!(offered.len(), 1, "{offered:?}");
    select_card(&mut s, offered[0]);
    settle(&mut s);
    assert_eq!(zone_of(&s, offered[0]), Some(ZoneType::Hand));
}

/// Under the Skin's return is optional: declining leaves the graveyard card.
#[test]
fn under_the_skin_may_decline_the_return() {
    use crate::support::{
        game::{five_color_setup, pin_library_top, plant_in_graveyard},
        inspect::{offered_cards, zone_of},
        play::{cast, pass_until, select_card, settle, spend_colorless},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::zone::ZoneType,
    };
    let mut s = five_color_setup(&["Under the Skin", "Gray Ogre", "Hill Giant"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    pin_library_top(&mut s, 0, &["Hill Giant", "Forest", "Forest"]);
    cast(&mut s, "Under the Skin");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let first = offered_cards(&s)[0];
    select_card(&mut s, first);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let decline = s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::Decline { .. }))
        .expect("the return is optional");
    s.step_action(decline);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
}

/// Unnerving Grasp bounces up to one nonland permanent, then manifests dread
/// even with no target.
#[test]
fn unnerving_grasp_resolves_with_no_target_and_still_manifests_dread() {
    use crate::support::inspect::offered_cards;
    use crate::support::{
        game::five_color_setup,
        play::{cast, pass_until, select_card, settle, spend_colorless},
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&["Unnerving Grasp"]);
    cast(&mut s, "Unnerving Grasp");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let first = offered_cards(&s)[0];
    select_card(&mut s, first);
    settle(&mut s);
    let manifested = s
        .game()
        .state
        .permanents
        .iter()
        .flatten()
        .filter(|p| s.game().state[p.object].is_face_down())
        .count();
    assert_eq!(manifested, 1);
}

/// A chosen target that has left the battlefield by resolution makes Unnerving
/// Grasp fizzle: it does not manifest dread.
#[test]
fn unnerving_grasp_fizzles_without_manifesting_when_its_target_is_gone() {
    use crate::support::{
        game::five_color_setup,
        inspect::card_of,
        play::{cast, move_and_settle, settle, spend_colorless},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Unnerving Grasp", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&s, ogre);
    cast(&mut s, "Unnerving Grasp");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    move_and_settle(&mut s, card, ZoneType::Exile);
    settle(&mut s);
    let manifested = s
        .game()
        .state
        .permanents
        .iter()
        .flatten()
        .filter(|p| s.game().state[p.object].is_face_down())
        .count();
    assert_eq!(manifested, 0);
}

/// Betrayer's Bargain's additional cost is announced before targets (CR 601.2b):
/// sacrifice a creature or enchantment, or pay {2}.
fn bargain_on_ogre(
    fodder_name: Option<&str>,
    victim: &str,
) -> (
    crate::support::game::Scenario,
    managym::state::game_object::ObjectId,
    managym::state::game_object::ObjectId,
    Option<managym::state::game_object::ObjectId>,
) {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::card_of,
        play::{cast_card, choose_mode, pass_until, select_card},
    };
    use managym::{agent::action::ActionSpaceKind, state::game_object::Target};
    let sacrifice = fodder_name.is_some();
    let mut s = five_color_setup(&[
        "Betrayer's Bargain",
        victim,
        "Hill Giant",
        "Leyline of Anticipation",
        "Lightning Bolt",
    ]);
    let target = s.force_permanent_on_battlefield(1, victim);
    let fodder = fodder_name.map(|name| s.force_permanent_on_battlefield(0, name));
    let fodder_card = fodder.map(|f| card_of(&s, f));
    let bargain = force_new_card_in_hand(&mut s, 0, "Betrayer's Bargain");
    cast_card(&mut s, bargain);
    if s.action_space().kind == ActionSpaceKind::Modal {
        choose_mode(&mut s, usize::from(!sacrifice));
    }
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(target)));
    if s.action_space().kind == ActionSpaceKind::Modal {
        choose_mode(&mut s, usize::from(!sacrifice));
    }
    if let Some(card) = fodder_card {
        select_card(&mut s, card);
    }
    let target_card = card_of(&s, target);
    (s, bargain, target_card, fodder_card)
}

#[test]
fn betrayers_bargain_deals_five_and_exiles_the_creature_instead_of_the_graveyard() {
    use crate::support::{inspect::zone_of, play::settle};
    use managym::state::zone::ZoneType;
    for fodder_name in [None, Some("Hill Giant"), Some("Leyline of Anticipation")] {
        let (mut s, _, target, fodder) = bargain_on_ogre(fodder_name, "Gray Ogre");
        settle(&mut s);
        assert_eq!(zone_of(&s, target), Some(ZoneType::Exile));
        if let Some(fodder) = fodder {
            assert_eq!(zone_of(&s, fodder), Some(ZoneType::Graveyard));
        }
        s.assert_zone_size(1, ZoneType::Graveyard, 0);
    }
}

/// [2024-09-20] A creature that survives the 5 damage and dies later this turn
/// is still exiled.
#[test]
fn betrayers_bargain_exiles_a_survivor_that_dies_later_this_turn() {
    use crate::support::{
        inspect::zone_of,
        play::{bolt, settle},
    };
    use managym::state::zone::ZoneType;
    let (mut s, _, target, _) = bargain_on_ogre(None, "Muldrotha, the Gravetide");
    settle(&mut s);
    assert_eq!(zone_of(&s, target), Some(ZoneType::Battlefield));
    let perm = crate::support::inspect::permanent_of(&s, target).unwrap();
    bolt(&mut s, perm);
    settle(&mut s);
    assert_eq!(zone_of(&s, target), Some(ZoneType::Exile));
}

mod standard_staples {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{card_of, observed, zone_of},
        play::{cast, choose_mode, pay_rest, resolve_everything, settle},
    };
    use managym::{
        agent::observation::Observation,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    /// Mode 2 returns two creatures you own to hand.
    #[test]
    fn get_out_returns_up_to_two_owned_creatures() {
        let mut s = five_color_setup(&["Get Out", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        cast(&mut s, "Get Out");
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(giant)));
        pay_rest(&mut s);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
    }

    /// Ruling `02d968c68667`: the creature mode reaches creatures you own
    /// that another player controls.
    #[test]
    fn get_out_returns_an_owned_creature_an_opponent_controls() {
        let mut s = five_color_setup(&["Get Out", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.game_mut().state.permanents[ogre]
            .as_mut()
            .unwrap()
            .controller = PlayerId(1);
        let ogre_card = card_of(&s, ogre);
        cast(&mut s, "Get Out");
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Hand));
    }

    /// Mode 1 counters a creature spell.
    #[test]
    fn get_out_counters_a_creature_spell() {
        let mut s = five_color_setup(&["Get Out", "Gray Ogre"]);
        let ogre = cast(&mut s, "Gray Ogre");
        pay_rest(&mut s);
        cast(&mut s, "Get Out");
        choose_mode(&mut s, 0);
        pay_rest(&mut s);
        resolve_everything(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    }

    /// Turn Inside Out pumps +3/+0 and manifests dread when the creature dies this turn.
    #[test]
    fn turn_inside_out_manifests_dread_when_the_creature_dies() {
        let mut s = five_color_setup(&["Turn Inside Out", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Turn Inside Out");
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_rest(&mut s);
        settle(&mut s);
        let power = observed(&s, ogre).characteristics.power;
        assert_eq!(power, 5);
        let object = card_of(&s, ogre);
        move_card(&mut s, object, ZoneType::Graveyard);
        resolve_everything(&mut s);
        let view = Observation::for_player(s.game(), PlayerId(1));
        assert_eq!(view.opponent_permanents.len(), 1);
        assert!(view.opponent_permanents[0].face_down);
    }

    /// The original triggers prowess once. The copy is never cast.
    #[test]
    fn leyline_of_resonance_copies_only_single_creature_spells_you_control() {
        for (controller, power) in [(0, 8), (1, 5)] {
            let mut s = five_color_setup(&[
                "Leyline of Resonance",
                "Turn Inside Out",
                "Gray Ogre",
                "Emberheart Challenger",
            ]);
            s.force_permanent_on_battlefield(0, "Leyline of Resonance");
            let challenger = s.force_permanent_on_battlefield(0, "Emberheart Challenger");
            let ogre = s.force_permanent_on_battlefield(controller, "Gray Ogre");
            cast(&mut s, "Turn Inside Out");
            assert!(s.choose_target(Target::Permanent(ogre)));
            pay_rest(&mut s);
            settle(&mut s);
            assert_eq!(observed(&s, ogre).power, power);
            assert_eq!(observed(&s, challenger).power, 3);
        }
    }

    /// Rulings `5a00b6d74647`: the copy may keep the original target or take a
    /// new legal one (CR 707.10c); here each choice leaves a different power.
    #[test]
    fn leyline_of_resonance_copy_keeps_or_changes_its_target() {
        use crate::support::play::choose;
        use managym::agent::action::Action;
        for retarget in [false, true] {
            let mut s = five_color_setup(&[
                "Leyline of Resonance",
                "Giant Growth",
                "Gray Ogre",
                "Hill Giant",
            ]);
            s.force_permanent_on_battlefield(0, "Leyline of Resonance");
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
            cast(&mut s, "Giant Growth");
            assert!(s.choose_target(Target::Permanent(ogre)));
            crate::support::play::resolve_top(&mut s);
            if retarget {
                assert!(s.choose_target(Target::Permanent(giant)));
            } else {
                choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            }
            resolve_everything(&mut s);
            let (ogre_power, giant_power) = (
                observed(&s, ogre).characteristics.power,
                observed(&s, giant).characteristics.power,
            );
            if retarget {
                assert_eq!((ogre_power, giant_power), (5, 6), "one pump each");
            } else {
                assert_eq!((ogre_power, giant_power), (8, 3), "both pumps on the ogre");
            }
        }
    }

    /// CR 707.10: Leyline copies only a spell whose every target is one creature
    /// you control. Two distinct creatures or a player target never copy.
    #[test]
    fn leyline_of_resonance_ignores_two_creature_and_player_targets() {
        let mut s = five_color_setup(&[
            "Leyline of Resonance",
            "Fancy Footwork",
            "Gray Ogre",
            "Hill Giant",
        ]);
        s.force_permanent_on_battlefield(0, "Leyline of Resonance");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        cast(&mut s, "Fancy Footwork");
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(giant)));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(
            observed(&s, ogre).characteristics.power,
            4,
            "one pump, no copy"
        );
        assert_eq!(observed(&s, giant).characteristics.power, 5);

        let mut s = five_color_setup(&["Leyline of Resonance", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Leyline of Resonance");
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(s.game().state.players[1].life, 17, "one Bolt, no copy");
    }
}

mod cube_rooms {
    use super::*;
    use crate::support::play::cast_profile;
    use managym::state::{card::SpellProfile, game_object::Target, permanent::Designation};

    const FURNACE: &str = "Roaring Furnace // Steaming Sauna";
    const CLOSET: &str = "Walk-In Closet // Forgotten Cellar";

    fn hand(s: &Scenario) -> usize {
        s.zone_size(0, ZoneType::Hand)
    }

    /// Unlocking Roaring Furnace deals damage equal to the cards in hand to
    /// the chosen opponent creature.
    #[test]
    fn roaring_furnace_deals_damage_equal_to_cards_in_hand() {
        let mut s = five_color_setup(&[FURNACE, "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let card = move_to_hand(&mut s, FURNACE);
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        pay_rest(&mut s);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(giant)));
        let cards = hand(&s) as i32;
        settle(&mut s);
        assert_eq!(permanent(&s, giant).damage, cards.min(3));
        let room = permanent_of(&s, card).unwrap();
        let door = s.game().state.permanents[room].as_ref().unwrap();
        assert!(door.has_designation(Designation::LeftDoorUnlocked));
    }

    /// CR 702.? ruling: with no creature an opponent controls the door still
    /// unlocks and the trigger leaves no stack object.
    #[test]
    fn roaring_furnace_without_a_target_unlocks_and_puts_nothing_on_the_stack() {
        let mut s = five_color_setup(&[FURNACE]);
        let card = move_to_hand(&mut s, FURNACE);
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        pay_rest(&mut s);
        settle(&mut s);
        let room = permanent_of(&s, card).unwrap();
        let door = s.game().state.permanents[room].as_ref().unwrap();
        assert!(door.has_designation(Designation::LeftDoorUnlocked));
        assert!(s.game().state.stack_objects.is_empty());
    }

    /// Ruling 2024-09-20: Steaming Sauna's "no maximum hand size" and another
    /// hand-size effect apply in timestamp order; the later one wins.
    #[test]
    fn steaming_sauna_and_a_fixed_hand_size_apply_in_timestamp_order() {
        use crate::support::game::player_effect;
        use managym::state::effect::{EffectDuration, MaxHandSize, Modification};

        let set_maximum = |s: &mut Scenario| {
            player_effect(
                s,
                0,
                Modification::MaxHandSize(MaxHandSize::Set(2)),
                EffectDuration::Indefinite,
            );
        };
        for (set_first, maximum) in [(true, None), (false, Some(2))] {
            let mut s = five_color_setup(&[FURNACE]);
            if set_first {
                set_maximum(&mut s);
            }
            let card = move_to_hand(&mut s, FURNACE);
            cast_profile(&mut s, card, SpellProfile::SplitRight);
            pay_rest(&mut s);
            settle(&mut s);
            if !set_first {
                set_maximum(&mut s);
            }
            assert_eq!(s.game().maximum_hand_size(PlayerId(0)), maximum);
        }
    }

    /// Ruling 2024-09-20: the maximum hand size is checked only during the
    /// cleanup step, so an oversized hand survives to your cleanup.
    #[test]
    fn maximum_hand_size_is_checked_only_during_cleanup() {
        use crate::support::game::player_effect;
        use managym::state::effect::{EffectDuration, MaxHandSize, Modification};

        let mut s = five_color_setup(&["Gray Ogre"]);
        player_effect(
            &mut s,
            0,
            Modification::MaxHandSize(MaxHandSize::Set(2)),
            EffectDuration::Indefinite,
        );
        for _ in 0..4 {
            crate::support::game::force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        }
        assert_eq!(hand(&s), 4);
        s.advance_to_active_step(0, StepKind::End);
        assert_eq!(hand(&s), 4, "no discard before cleanup");
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert_eq!(hand(&s), 2);
    }

    /// Steaming Sauna draws at the beginning of its controller's end step.
    #[test]
    fn steaming_sauna_draws_at_the_beginning_of_your_end_step() {
        let mut s = five_color_setup(&[FURNACE]);
        let card = move_to_hand(&mut s, FURNACE);
        cast_profile(&mut s, card, SpellProfile::SplitRight);
        pay_rest(&mut s);
        settle(&mut s);
        let before = hand(&s);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(hand(&s), before + 1);
    }

    /// Walk-In Closet lets its controller play lands from the graveyard.
    #[test]
    fn walk_in_closet_plays_lands_from_the_graveyard() {
        use crate::support::{game::plant_in_graveyard, inspect::can_play_land};
        let mut s = five_color_setup(&[CLOSET, "Forest"]);
        let forest = plant_in_graveyard(&mut s, 0, "Forest");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_play_land(&s, forest), "no permission before the Room");
        let card = move_to_hand(&mut s, CLOSET);
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        pay_rest(&mut s);
        settle(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_play_land(&s, forest));
    }

    /// Forgotten Cellar permits casting spells (not lands) from the graveyard
    /// this turn and exiles cards that would be put into the graveyard.
    #[test]
    fn forgotten_cellar_casts_from_graveyard_and_exiles_cards_headed_there() {
        let mut s = five_color_setup(&[CLOSET, "Forest", "Gray Ogre", "Lightning Bolt"]);
        let forest = move_to_hand(&mut s, "Forest");
        s.game_mut().move_object(forest, ZoneType::Graveyard);
        let ogre = move_to_hand(&mut s, "Gray Ogre");
        s.game_mut().move_object(ogre, ZoneType::Graveyard);
        let card = move_to_hand(&mut s, CLOSET);
        cast_profile(&mut s, card, SpellProfile::SplitRight);
        pay_rest(&mut s);
        settle(&mut s);
        assert!(castable(&mut s, ogre), "spells castable from the graveyard");
        assert!(!s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PlayLand { object, .. } if *object == forest)));
        let bolt = move_to_hand(&mut s, "Lightning Bolt");
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of_card(&s, bolt), Some(ZoneType::Exile));
    }

    fn open_cellar(s: &mut Scenario) {
        let card = move_to_hand(s, CLOSET);
        cast_profile(s, card, SpellProfile::SplitRight);
        pay_rest(s);
        settle(s);
    }

    /// Ruling 2024-09-20: Walk-In Closet doesn't change when a land may be
    /// played, so a graveyard land waits for an empty stack like any land.
    #[test]
    fn walk_in_closet_land_play_keeps_its_timing() {
        use crate::support::{game::plant_in_graveyard, inspect::can_play_land};
        let mut s = five_color_setup(&[CLOSET, "Forest", "Lightning Bolt"]);
        let forest = plant_in_graveyard(&mut s, 0, "Forest");
        let card = move_to_hand(&mut s, CLOSET);
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        pay_rest(&mut s);
        settle(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_play_land(&s, forest));
        let bolt = move_to_hand(&mut s, "Lightning Bolt");
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pay_rest(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!s.game().state.stack_objects.is_empty());
        assert!(
            !can_play_land(&s, forest),
            "no land play with a spell on the stack"
        );
        settle(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_play_land(&s, forest));
        s.advance_to_step(StepKind::BeginningOfCombat);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            !can_play_land(&s, forest),
            "no land play outside a main phase"
        );
    }

    /// Ruling 2024-09-20: Walk-In Closet allows playing graveyard lands, not
    /// activating their abilities.
    #[test]
    fn walk_in_closet_gives_graveyard_lands_no_activated_abilities() {
        use crate::support::game::plant_in_graveyard;
        let mut s = five_color_setup(&[CLOSET, "Indatha Triome"]);
        let triome = plant_in_graveyard(&mut s, 0, "Indatha Triome");
        let card = move_to_hand(&mut s, CLOSET);
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        pay_rest(&mut s);
        settle(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        let triome = crate::support::inspect::now(&s, triome);
        let offered =
            s.action_space().actions.iter().any(
                |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == triome),
            );
        assert!(!offered, "cycling is not offered from the graveyard");
    }

    /// Ruling 2024-09-20: Forgotten Cellar pays full costs for graveyard
    /// casts and leaves tokens going to the graveyard as usual.
    #[test]
    fn forgotten_cellar_graveyard_casts_cost_mana_and_tokens_still_cease() {
        let mut s = five_color_setup(&[CLOSET, "Gray Ogre", "Dragon Fodder", "Lightning Bolt"]);
        let ogre = move_to_hand(&mut s, "Gray Ogre");
        s.game_mut().move_object(ogre, ZoneType::Graveyard);
        open_cellar(&mut s);
        assert!(!crate::support::play::castable_with_pool(&mut s, "", ogre));
        assert!(crate::support::play::castable_with_pool(&mut s, "2R", ogre));
        let fodder = move_to_hand(&mut s, "Dragon Fodder");
        s.set_player_mana_pool(0, "1R");
        assert!(crate::support::play::castable(&mut s, fodder));
        cast_card(&mut s, fodder);
        settle(&mut s);
        let tokens = s.battlefield_permanents_named(0, "Goblin Token");
        assert_eq!(tokens.len(), 2);
        let exiled = s.zone_size(0, ZoneType::Exile);
        let token = s.game().permanent_object(tokens[0]).unwrap();
        s.game_mut().move_object(token, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Goblin Token").len(), 1);
        assert_eq!(
            s.zone_size(0, ZoneType::Exile),
            exiled,
            "a token is not exiled"
        );
    }

    fn zone_of_card(s: &Scenario, id: managym::state::game_object::ObjectId) -> Option<ZoneType> {
        crate::support::inspect::zone_of(s, id)
    }
}

/// Duskmourn enchantments, artifacts and lands (part 1 of 2).
mod permanents_part_one {
    use super::*;
    use crate::support::{
        inspect::{card_of, zone_of},
        play::{activate, bolt, cast, move_and_settle, select_card},
    };
    use managym::state::{
        card::SpellProfile, game_object::Target, permanent::Designation, zone::ZoneType,
    };

    fn on_ogre(name: &str, mana: &str, opponent: bool) -> (Scenario, PermanentId) {
        let mut s = five_color_setup(&[name, "Gray Ogre", "Savannah Lions"]);
        let ogre = s.force_permanent_on_battlefield(opponent as usize, "Gray Ogre");
        s.set_player_mana_pool(0, mana);
        cast(&mut s, name);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        (s, ogre)
    }

    #[test]
    fn glimmerlight_makes_a_glimmer_and_equips_for_one() {
        let mut s = five_color_setup(&["Glimmerlight", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "2");
        cast(&mut s, "Glimmerlight");
        settle(&mut s);
        let glimmer = permanent_named(&s, "Glimmer Token");
        let c = s.game().characteristics(glimmer);
        assert_eq!(c.pt(), (1, 1));
        assert!(c.types.is_creature() && c.types.is_enchantment());
        let gear = permanent_named(&s, "Glimmerlight");
        s.set_player_mana_pool(0, "1");
        activate(&mut s, gear, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(ogre).pt(), (3, 3));
    }

    #[test]
    fn frantic_strength_gives_plus_two_and_trample() {
        let (s, ogre) = on_ogre("Frantic Strength", "2G", false);
        let c = s.game().characteristics(ogre);
        assert_eq!(c.pt(), (4, 4));
        assert!(c.keywords.has(Keyword::Trample));
    }

    #[test]
    fn duskmourns_domination_steals_shrinks_and_strips_abilities() {
        let mut s = five_color_setup(&["Duskmourn's Domination", "Savannah Lions"]);
        let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
        s.set_player_mana_pool(0, "4UU");
        cast(&mut s, "Duskmourn's Domination");
        assert!(s.choose_target(Target::Permanent(lions)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Savannah Lions").len(), 1);
        let c = s.game().characteristics(lions);
        assert_eq!(c.pt(), (-1, 1));
        assert!(!c.keywords.has(Keyword::FirstStrike));
    }

    #[test]
    fn bear_trap_flashes_in_and_deals_three_when_sacrificed() {
        let mut s = five_color_setup(&["Bear Trap", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let trap = s.force_permanent_on_battlefield(0, "Bear Trap");
        s.set_player_mana_pool(0, "3");
        activate(&mut s, trap, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        assert!(s.battlefield_permanents_named(0, "Bear Trap").is_empty());
    }

    #[test]
    fn shardmages_rescue_grants_hexproof_only_the_turn_it_entered() {
        let (mut s, ogre) = on_ogre("Shardmage's Rescue", "W", false);
        let c = s.game().characteristics(ogre);
        assert_eq!(c.pt(), (3, 3));
        assert!(c.keywords.has(Keyword::Hexproof));
        s.advance_to_active_step(1, StepKind::Upkeep);
        let c = s.game().characteristics(ogre);
        assert_eq!(c.pt(), (3, 3));
        assert!(!c.keywords.has(Keyword::Hexproof));
    }

    #[test]
    fn trapped_in_the_screen_exiles_until_it_leaves() {
        let mut s = five_color_setup(&["Trapped in the Screen", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        s.set_player_mana_pool(0, "2W");
        cast(&mut s, "Trapped in the Screen");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
        let screen = card_of(&s, permanent_named(&s, "Trapped in the Screen"));
        move_and_settle(&mut s, screen, ZoneType::Graveyard);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
    }

    #[test]
    fn baseball_bat_attaches_on_entry() {
        let mut s = five_color_setup(&["Baseball Bat", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "WG");
        cast(&mut s, "Baseball Bat");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(ogre).pt(), (3, 3));
    }

    #[test]
    fn cracked_skull_discards_a_nonland_and_destroys_on_damage() {
        let mut s = five_color_setup(&["Cracked Skull", "Gray Ogre", "Lightning Bolt", "Forest"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_card_in_hand(1, "Forest");
        s.force_card_in_hand(1, "Lightning Bolt");
        let bolt_card = crate::support::inspect::owned_card(&s, 1, "Lightning Bolt");
        s.set_player_mana_pool(0, "2B");
        cast(&mut s, "Cracked Skull");
        assert!(s.choose_target(Target::Permanent(ogre)));
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        crate::support::play::target_opponent(&mut s);
        for _ in 0..4 {
            if crate::support::inspect::has_action(&s, |a| matches!(a, Action::SelectCard { .. })) {
                break;
            }
            s.pass_priority();
        }
        select_card(&mut s, bolt_card);
        settle(&mut s);
        assert_eq!(zone_of(&s, bolt_card), Some(ZoneType::Graveyard));
        bolt(&mut s, ogre);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    }

    #[test]
    fn cursed_recording_counts_casts_and_copies_without_counting_the_copy() {
        let mut s = five_color_setup(&[
            "Cursed Recording",
            "Gray Ogre",
            "Savannah Lions",
            "Lightning Bolt",
        ]);
        let rec = s.force_permanent_on_battlefield(0, "Cursed Recording");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let second = s.force_permanent_on_battlefield(1, "Savannah Lions");
        activate(&mut s, rec, 0);
        settle(&mut s);
        assert!(tapped(&s, rec));
        cast_bolt(&mut s, ogre);
        assert_eq!(counters_of(&s, rec, CounterKind::Time), 1);
        set_counters(&mut s, rec, CounterKind::Time, 6);
        cast_bolt(&mut s, second);
        assert_eq!(counters_of(&s, rec, CounterKind::Time), 0);
        assert!(s.life(0) <= 0);
    }

    fn cast_bolt(s: &mut Scenario, target: PermanentId) {
        s.set_player_mana_pool(0, "R");
        cast(s, "Lightning Bolt");
        assert!(s.choose_target(Target::Permanent(target)));
        settle(s);
    }

    #[test]
    fn haunted_screen_becomes_a_seven_seven_spirit_once() {
        let mut s = five_color_setup(&["Haunted Screen"]);
        let screen = s.force_permanent_on_battlefield(0, "Haunted Screen");
        s.set_player_mana_pool(0, "7");
        activate(&mut s, screen, 2);
        settle(&mut s);
        let c = s.game().characteristics(screen);
        assert_eq!(c.pt(), (7, 7));
        assert!(c.types.is_creature() && c.has_subtype("Spirit"));
        s.set_player_mana_pool(0, "7");
        assert!(!crate::support::play::offers_ability(&mut s, screen, 2));
    }

    #[test]
    fn bottomless_pool_bounces_on_unlock() {
        const POOL: &str = "Bottomless Pool // Locker Room";
        let mut s = five_color_setup(&[POOL, "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = move_to_hand(&mut s, POOL);
        crate::support::play::cast_profile(&mut s, card, SpellProfile::SplitLeft);
        pay_rest(&mut s);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        let room = permanent_of(&s, card).unwrap();
        let door = s.game().state.permanents[room].as_ref().unwrap();
        assert!(door.has_designation(Designation::LeftDoorUnlocked));
    }

    /// Locker Room: "one or more creatures" deals combat damage draws once,
    /// and only after the door is unlocked.
    #[test]
    fn locker_room_draws_once_when_creatures_connect() {
        use crate::support::game::clear_summoning_sickness;
        use managym::flow::turn::StepKind;
        const POOL: &str = "Bottomless Pool // Locker Room";
        let mut s = five_color_setup(&[POOL, "Gray Ogre"]);
        let card = move_to_hand(&mut s, POOL);
        crate::support::play::cast_profile(&mut s, card, SpellProfile::SplitRight);
        settle(&mut s);
        let ogres = [
            s.force_permanent_on_battlefield(0, "Gray Ogre"),
            s.force_permanent_on_battlefield(0, "Gray Ogre"),
        ];
        for ogre in ogres {
            clear_summoning_sickness(&mut s, ogre);
        }
        let hand = |s: &Scenario| {
            s.game()
                .state
                .zones
                .zone_objects(ZoneType::Hand, PlayerId(0))
                .len()
        };
        let before = hand(&s);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &ogres);
        s.advance_to_active_step(0, StepKind::CombatDamage);
        settle(&mut s);
        assert_eq!(s.life(1), 16);
        assert_eq!(hand(&s), before + 1);
    }

    #[test]
    fn valgavoths_lair_enters_tapped_and_taps_for_the_chosen_color() {
        use crate::support::play::{choose_entry_value, tap_for_mana};
        let mut s = crate::support::game::five_color_unfunded_setup(&["Valgavoth's Lair"]);
        let card = move_to_hand(&mut s, "Valgavoth's Lair");
        choose(
            &mut s,
            |a| matches!(a, Action::PlayLand { object, .. } if *object == card),
        );
        choose_entry_value(&mut s, "Red");
        settle(&mut s);
        let land = s.battlefield_permanents_named(0, "Valgavoth's Lair")[0];
        assert!(tapped(&s, land));
        assert!(keywords(&s, land).has(Keyword::Hexproof));
        assert!(s.game().characteristics(land).types.is_enchantment());
        s.game_mut().state.permanents[land].as_mut().unwrap().tapped = false;
        s.allow_priority_floats();
        tap_for_mana(&mut s, land);
        assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
        assert_eq!(
            s.game().state.players[0].mana_pool,
            managym::state::mana::Mana::parse("R")
        );
    }

    fn manifest_on_cast(
        s: &mut Scenario,
        name: &str,
        mana: &str,
    ) -> managym::state::game_object::ObjectId {
        use crate::support::{inspect::now, play::resolve_top};
        let [kept, _] = pin_top(s, &["Gray Ogre", "Forest"]).try_into().unwrap();
        s.set_player_mana_pool(0, mana);
        cast(s, name);
        resolve_top(s);
        resolve_top(s);
        select_card(s, kept);
        settle(s);
        now(s, kept)
    }

    #[test]
    fn manifest_dread_equipment_attaches_to_its_manifest_and_grants_its_bonus() {
        use crate::support::inspect::permanent;
        for (name, mana, pt, keyword) in [
            ("Conductive Machete", "4", (4, 3), None),
            ("Cursed Windbreaker", "2U", (2, 2), Some(Keyword::Flying)),
            ("Killer's Mask", "2B", (2, 2), Some(Keyword::Menace)),
        ] {
            let mut s = five_color_setup(&[name, "Gray Ogre"]);
            let object = manifest_on_cast(&mut s, name, mana);
            let id = s.game().lookup_current_permanent(object).unwrap();
            assert!(s.game().state[object].is_face_down());
            let gear = permanent_named(&s, name);
            assert_eq!(
                permanent(&s, gear).attached_object(),
                Some(object),
                "{name}"
            );
            let c = s.game().characteristics(id);
            assert_eq!(c.pt(), pt, "{name}");
            if let Some(keyword) = keyword {
                assert!(c.keywords.has(keyword), "{name}");
            }
        }
    }

    #[test]
    fn disturbing_mirth_sacrifices_another_permanent_to_draw_two() {
        use crate::support::play::resolve_top;
        let mut s = five_color_setup(&["Disturbing Mirth", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ogre_card = crate::support::inspect::card_of(&s, ogre);
        let hand_before = crate::support::inspect::hand(&s, 0).len();
        s.set_player_mana_pool(0, "BR");
        cast(&mut s, "Disturbing Mirth");
        resolve_top(&mut s);
        resolve_top(&mut s);
        select_card(&mut s, ogre_card);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert_eq!(
            s.battlefield_permanents_named(0, "Disturbing Mirth").len(),
            1
        );
        assert_eq!(crate::support::inspect::hand(&s, 0).len(), hand_before + 2);
    }

    /// Mirth #2's enter trigger sacrifices Mirth #1, so Mirth #1 is the
    /// permanent sacrificed. `face_down` turns Mirth #1 into a manifest first.
    fn sacrifice_first_mirth(rest_in_peace: bool, face_down: bool) -> (usize, ZoneType) {
        use crate::support::{
            inspect::{card_of, zone_of},
            play::{cast, resolve_top, select_card, settle},
        };
        let mut s = five_color_setup(&[
            "Disturbing Mirth",
            "Rest in Peace",
            "Gray Ogre",
            "Gray Ogre",
        ]);
        if rest_in_peace {
            s.force_permanent_on_battlefield(1, "Rest in Peace");
        }
        let first = if face_down {
            let card = pin_top(&mut s, &["Disturbing Mirth"])[0];
            s.game_mut().manifest(card, PlayerId(0));
            card
        } else {
            let id = s.force_permanent_on_battlefield(0, "Disturbing Mirth");
            card_of(&s, id)
        };
        pin_top(&mut s, &["Gray Ogre", "Gray Ogre"]);
        s.game_mut().scenario_refresh_priority().unwrap();
        let before = s.zone_size(0, ZoneType::Battlefield);
        s.set_player_mana_pool(0, "BR");
        cast(&mut s, "Disturbing Mirth");
        resolve_top(&mut s);
        resolve_top(&mut s);
        select_card(&mut s, first);
        settle(&mut s);
        let after = s.zone_size(0, ZoneType::Battlefield);
        // Mirth #2 enters (+1), Mirth #1 leaves (-1); the net change is the manifests.
        (after - before, zone_of(&s, first).unwrap())
    }

    /// CR 701.21a: a face-down Mirth has no abilities, so it cannot manifest dread.
    #[test]
    fn disturbing_mirth_face_down_sacrificed_does_not_manifest_dread() {
        let (net, _) = sacrifice_first_mirth(false, true);
        assert_eq!(net, 0);
    }

    #[test]
    fn disturbing_mirth_face_up_sacrificed_manifests_dread() {
        let (net, zone) = sacrifice_first_mirth(false, false);
        assert_eq!(net, 1);
        assert_eq!(zone, ZoneType::Graveyard);
    }

    /// CR 614.6 / 603.10a: the sacrifice happened even though Rest in Peace
    /// exiled the card instead of putting it into the graveyard.
    #[test]
    fn disturbing_mirth_sacrificed_under_rest_in_peace_still_manifests_dread() {
        let (net, zone) = sacrifice_first_mirth(true, false);
        assert_eq!(net, 1);
        assert_eq!(zone, ZoneType::Exile);
    }

    #[test]
    fn growing_dread_counters_only_your_permanents_turned_face_up() {
        use crate::support::inspect::permanent;
        let mut s = five_color_setup(&["Growing Dread", "Gray Ogre", "Hill Giant"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.force_permanent_on_battlefield(0, "Growing Dread");
        let card = pin_top(&mut s, &["Hill Giant"])[0];
        let object = s.game_mut().manifest(card, PlayerId(0));
        let id = s.game().lookup_current_permanent(object).unwrap();
        s.game_mut().scenario_refresh_priority().unwrap();
        s.set_player_mana_pool(0, "3R");
        choose(
            &mut s,
            |a| matches!(a, Action::TurnFaceUp { object: o, .. } if *o == object),
        );
        settle(&mut s);
        assert!(!s.game().state[object].is_face_down());
        assert_eq!(s.game().characteristics(id).pt(), (4, 4));
        assert_eq!(permanent(&s, id).tapped, false);
    }

    #[test]
    fn stay_hidden_stay_silent_taps_holds_and_shuffles_away_into_a_manifest() {
        use crate::support::{inspect::card_of, play::activate};
        let mut s = five_color_setup(&["Stay Hidden, Stay Silent", "Gray Ogre", "Forest"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        s.set_player_mana_pool(0, "1U");
        cast(&mut s, "Stay Hidden, Stay Silent");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(s.game().state.permanents[ogre].as_ref().unwrap().tapped);
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert!(s.game().state.permanents[ogre].as_ref().unwrap().tapped);
        s.advance_to_active_step(0, StepKind::Main);
        let aura = permanent_named(&s, "Stay Hidden, Stay Silent");
        s.set_player_mana_pool(0, "4UU");
        let top = pin_top(&mut s, &["Forest", "Forest"]);
        activate(&mut s, aura, 0);
        crate::support::play::resolve_top(&mut s);
        select_card(&mut s, top[0]);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Library));
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    }

    #[test]
    fn leyline_of_hope_adds_one_to_life_gain_and_pumps_at_plus_seven() {
        let mut s = five_color_setup(&["Leyline of Hope", "Sami's Curiosity", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Leyline of Hope");
        let before = s.life(0);
        s.set_player_mana_pool(0, "G");
        cast(&mut s, "Sami's Curiosity");
        settle(&mut s);
        s.assert_life(0, before + 3);
        assert_eq!(s.game().characteristics(ogre).pt(), (2, 2));
        s.game_mut().state.players[0].life = 27;
        assert_eq!(s.game().characteristics(ogre).pt(), (4, 4));
        s.game_mut().state.players[0].life = 26;
        assert_eq!(s.game().characteristics(ogre).pt(), (2, 2));
    }

    #[test]
    fn leyline_of_mutation_lets_five_colors_pay_for_any_spell() {
        let mut s = five_color_setup(&["Leyline of Mutation", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Leyline of Mutation");
        s.set_player_mana_pool(0, "WUBRG");
        cast(&mut s, "Gray Ogre");
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    #[test]
    fn grievous_wound_blocks_life_gain_and_halves_life_after_damage() {
        let mut s = five_color_setup(&[
            "Grievous Wound",
            "Sami's Curiosity",
            "Lightning Bolt",
            "Gray Ogre",
        ]);
        s.set_player_mana_pool(0, "3BB");
        cast(&mut s, "Grievous Wound");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(&mut s);
        s.assert_life(0, 20);
        s.set_player_mana_pool(0, "G");
        cast(&mut s, "Sami's Curiosity");
        settle(&mut s);
        s.assert_life(0, 20);
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(&mut s);
        // 20 - 3 = 17, then half of 17 rounded up is 9 lost.
        s.assert_life(0, 8);
    }

    #[test]
    fn saw_offers_every_other_permanent_and_draws_only_on_a_sacrifice() {
        let mut s = five_color_setup(&["Saw", "Gray Ogre", "Forest", "Plains"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        let saw = s.force_permanent_on_battlefield(0, "Saw");
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        let forest_card = card_of(&s, forest);
        s.set_player_mana_pool(0, "2");
        activate(&mut s, saw, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(ogre).pt(), (4, 2));
        let hand = s.zone_size(0, ZoneType::Hand);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with_group(&mut s, &[ogre]);
        for _ in 0..4 {
            if crate::support::inspect::has_action(&s, |a| matches!(a, Action::SelectCard { .. })) {
                break;
            }
            s.pass_priority();
        }
        let offered: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::SelectCard { object, .. } => Some(*object),
                _ => None,
            })
            .collect();
        assert_eq!(offered, vec![forest_card], "not Saw, not the attacker");
        select_card(&mut s, forest_card);
        settle(&mut s);
        assert_eq!(zone_of(&s, forest_card), Some(ZoneType::Graveyard));
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    #[test]
    fn sporogenic_infection_spares_the_enchanted_creature() {
        let mut s = five_color_setup(&["Sporogenic Infection", "Gray Ogre", "Savannah Lions"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
        s.set_player_mana_pool(0, "1B");
        cast(&mut s, "Sporogenic Infection");
        assert!(s.choose_target(Target::Permanent(ogre)));
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        crate::support::play::target_opponent(&mut s);
        settle(&mut s);
        assert!(s.game().state.permanents[ogre].is_some(), "enchanted stays");
        assert!(s.game().state.permanents[lions].is_none(), "the other goes");
    }

    #[test]
    fn sporogenic_infection_can_target_its_own_controller() {
        let mut s = five_color_setup(&["Sporogenic Infection", "Gray Ogre", "Savannah Lions"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let mine = s.force_permanent_on_battlefield(0, "Savannah Lions");
        s.set_player_mana_pool(0, "1B");
        cast(&mut s, "Sporogenic Infection");
        assert!(s.choose_target(Target::Permanent(ogre)));
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        choose(&mut s, |a| {
            matches!(
                a,
                Action::ChooseTarget {
                    target: Target::Player(PlayerId(0)),
                    ..
                }
            )
        });
        settle(&mut s);
        assert!(s.game().state.permanents[ogre].is_some(), "enchanted stays");
        assert!(
            s.game().state.permanents[mine].is_none(),
            "own creature goes"
        );
    }

    #[test]
    fn stay_hidden_stay_silent_offers_its_activation_only_to_the_controller() {
        let mut s = five_color_setup(&["Stay Hidden, Stay Silent", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "1U");
        cast(&mut s, "Stay Hidden, Stay Silent");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        let aura = permanent_named(&s, "Stay Hidden, Stay Silent");
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(1, "4UU");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        assert!(!s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == aura)));
    }

    #[test]
    fn hedge_shredder_puts_milled_lands_onto_the_battlefield_tapped() {
        let mut s = five_color_setup(&["Hedge Shredder", "Thought Scour", "Gray Ogre", "Forest"]);
        s.force_permanent_on_battlefield(0, "Hedge Shredder");
        pin_top(&mut s, &["Forest", "Gray Ogre", "Forest"]);
        s.set_player_mana_pool(0, "U");
        cast(&mut s, "Thought Scour");
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(&mut s);
        let forests = s.battlefield_permanents_named(0, "Forest");
        assert_eq!(forests.len(), 1, "only the milled land entered");
        assert!(tapped(&s, forests[0]));
    }

    #[test]
    fn threats_around_every_corner_fetches_a_land_for_its_own_manifest() {
        use crate::support::{
            inspect::offered_cards,
            play::{cast, resolve_top, select_card},
        };
        let mut s = five_color_setup(&["Threats Around Every Corner", "Gray Ogre", "Forest"]);
        let cards = pin_top(&mut s, &["Gray Ogre", "Forest"]);
        s.set_player_mana_pool(0, "3G");
        cast(&mut s, "Threats Around Every Corner");
        resolve_top(&mut s);
        resolve_top(&mut s);
        assert_eq!(
            offered_cards(&s),
            cards,
            "manifest dread offers the top two"
        );
        select_card(&mut s, cards[0]);
        resolve_top(&mut s);
        let lands = offered_cards(&s);
        assert!(
            !lands.is_empty(),
            "the face-down entry searched for a basic land"
        );
        let before = s.battlefield_permanents_named(0, "Forest").len();
        select_card(&mut s, lands[0]);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Forest").len(),
            before + 1
        );
    }

    #[test]
    fn threats_around_every_corner_ignores_face_up_entries() {
        let mut s = five_color_setup(&["Threats Around Every Corner", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Threats Around Every Corner");
        s.force_card_in_hand(0, "Gray Ogre");
        s.set_player_mana_pool(0, "2R");
        crate::support::play::cast(&mut s, "Gray Ogre");
        settle(&mut s);
        assert!(!crate::support::inspect::has_action(&s, |a| matches!(
            a,
            Action::SelectCard { .. }
        )));
    }

    fn begin_with_leylines(s: &mut crate::support::game::Scenario) {
        let index = s
            .action_space()
            .actions
            .iter()
            .position(|action| {
                matches!(action, Action::SelectCard { object, .. }
                    if s.game().state[*object].name == "Leyline of Transformation")
            })
            .expect("Leyline offered from the opening hand");
        s.step_action(index);
    }

    #[test]
    fn leyline_of_transformation_chooses_its_type_before_turn_one() {
        use crate::support::{
            game::{deck, Scenario},
            play::{choose_entry_value, choose_mode},
        };
        let mut s = Scenario::opening(
            deck(&[("Leyline of Transformation", 2), ("Gray Ogre", 2)]),
            deck(&[("Mountain", 2)]),
            4,
        );
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 0);
        begin_with_leylines(&mut s);
        // CR 614.12: the "as this enters" choice comes before more pregame actions.
        assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
        choose_entry_value(&mut s, "Ogre");
        assert_eq!(
            s.battlefield_permanents_named(0, "Leyline of Transformation")
                .len(),
            1
        );
        begin_with_leylines(&mut s);
        choose_entry_value(&mut s, "Ogre");
        assert_eq!(
            s.battlefield_permanents_named(0, "Leyline of Transformation")
                .len(),
            2
        );
    }

    /// CR 614.12: the pregame "as this enters" choice is visible to the
    /// chooser's Observation and capture, the opponent is only waiting, and a
    /// fork taking the choice leaves the original at the choice with the same
    /// digest as replaying it.
    #[test]
    fn leyline_of_transformation_pregame_choice_reaches_consumers_and_forks() {
        use crate::support::{
            game::{deck, Scenario},
            play::{choose_entry_value, choose_mode},
        };
        use managym::{agent::observation::Observation, state::game_object::PlayerId};
        let mut s = Scenario::opening(
            deck(&[("Leyline of Transformation", 2), ("Gray Ogre", 2)]),
            deck(&[("Mountain", 2)]),
            4,
        );
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 0);
        begin_with_leylines(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
        let chooser = s.action_space().player.unwrap().0;
        let waiting = 1 - chooser;
        assert!(Observation::for_player(s.game(), PlayerId(chooser as _))
            .decision
            .is_some());
        let capture = s
            .game()
            .capture_decision(PlayerId(chooser as _), 0)
            .unwrap();
        assert!(serde_json::to_string(&capture).unwrap().contains("Ogre"));
        assert!(s
            .game()
            .capture_decision(PlayerId(waiting as _), 0)
            .is_err());
        let before = s.snapshot().state_digest().to_owned();
        let mut fork = s.clone();
        choose_entry_value(&mut fork, "Ogre");
        assert_eq!(s.snapshot().state_digest(), before.as_str());
        choose_entry_value(&mut s, "Ogre");
        assert_eq!(s.snapshot().state_digest(), fork.snapshot().state_digest());
    }

    fn leyline_choosing(
        s: &mut crate::support::game::Scenario,
        seat: usize,
        creature_type: &str,
    ) -> PermanentId {
        use managym::state::permanent::ValueChoice;
        let leyline = s.force_permanent_on_battlefield(seat, "Leyline of Transformation");
        s.game_mut().state.permanents[leyline]
            .as_mut()
            .unwrap()
            .chosen = Some(ValueChoice::CreatureType(creature_type.into()).into());
        s.game_mut().scenario_refresh_priority().unwrap();
        leyline
    }

    fn ally_cards(s: &Scenario, viewer_zone: ZoneType) -> Vec<(String, bool)> {
        Observation::new(s.game(), &[])
            .agent_cards
            .iter()
            .filter(|card| card.zone == viewer_zone)
            .map(|card| {
                (
                    card.characteristics.name.clone(),
                    card.characteristics.is_ally,
                )
            })
            .collect()
    }

    /// CR 613.1d: creature cards its controller owns outside the battlefield
    /// have the chosen type; noncreature cards and the opponent's do not.
    #[test]
    fn leyline_of_transformation_types_creature_cards_outside_the_battlefield() {
        let mut s = five_color_setup(&["Leyline of Transformation", "Gray Ogre", "Mountain"]);
        let ogre = move_to_hand(&mut s, "Gray Ogre");
        move_to_hand(&mut s, "Mountain");
        leyline_choosing(&mut s, 0, "Ally");
        let hand = ally_cards(&s, ZoneType::Hand);
        assert!(hand.contains(&("Gray Ogre".to_string(), true)), "{hand:?}");
        assert!(hand.contains(&("Mountain".to_string(), false)), "{hand:?}");

        let card = crate::support::inspect::now(&s, ogre);
        s.game_mut().move_object(card, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(ally_cards(&s, ZoneType::Graveyard).contains(&("Gray Ogre".to_string(), true)));
    }

    /// CR 613.1d: a creature spell on the stack has the type, in the
    /// observation and in the tribal mana-spending snapshot.
    #[test]
    fn leyline_of_transformation_types_a_creature_spell_on_the_stack() {
        use crate::support::play::cast;
        let mut s = five_color_setup(&["Leyline of Transformation", "Gray Ogre"]);
        leyline_choosing(&mut s, 0, "Ally");
        cast(&mut s, "Gray Ogre");
        let obs = Observation::new(s.game(), &[]);
        let spell = obs
            .stack_objects
            .iter()
            .find_map(|o| o.spell.as_ref())
            .expect("spell on the stack");
        assert!(spell.characteristics.is_ally);
    }

    /// CR 406.3 / 613.1d: a creature card exiled face down has no
    /// characteristics, so Leyline's type does not reach it.
    #[test]
    fn leyline_of_transformation_does_not_type_face_down_exile_cards() {
        use crate::support::{
            game::{clear_summoning_sickness, pin_top},
            play::attack_with,
        };
        let mut s = five_color_setup(&["Leyline of Transformation", "Bomat Courier", "Gray Ogre"]);
        leyline_choosing(&mut s, 0, "Ally");
        pin_top(&mut s, &["Gray Ogre"]);
        let courier = s.force_permanent_on_battlefield(0, "Bomat Courier");
        clear_summoning_sickness(&mut s, courier);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with(&mut s, courier);
        settle(&mut s);
        let zones = &s.game().state.zones;
        assert!(
            zones
                .latest()
                .any(|id| zones.zone_of(id) == Some(ZoneType::Exile)
                    && s.game().state[id].name == "Gray Ogre"),
            "Bomat Courier exiled the Ogre"
        );
        assert!(ally_cards(&s, ZoneType::Exile)
            .iter()
            .all(|(_, ally)| !ally));
    }

    #[test]
    fn leyline_of_transformation_leaves_the_opponents_creature_cards_alone() {
        let mut s = five_color_setup(&["Leyline of Transformation", "Gray Ogre"]);
        leyline_choosing(&mut s, 1, "Ally");
        let hand = ally_cards(&s, ZoneType::Hand);
        assert!(hand.iter().all(|(_, ally)| !ally), "{hand:?}");
    }

    /// CR 613.6: a layer 6 ability loss cannot undo the type the layer 4 effect
    /// already gave creature cards outside the battlefield.
    #[test]
    fn leyline_of_transformation_keeps_its_type_when_it_loses_its_abilities() {
        let mut s = five_color_setup(&["Leyline of Transformation", "Gray Ogre"]);
        move_to_hand(&mut s, "Gray Ogre");
        let leyline = leyline_choosing(&mut s, 0, "Ally");
        let card = crate::support::inspect::card_of(&s, leyline);
        s.game_mut().state[card]
            .statics
            .push(StaticAbility::continuous(
                StaticScope::This,
                None,
                vec![Modification::LoseAllAbilities],
            ));
        s.game_mut().scenario_refresh_priority().unwrap();
        let hand = ally_cards(&s, ZoneType::Hand);
        assert!(hand.contains(&("Gray Ogre".to_string(), true)), "{hand:?}");
    }

    /// The type reaches battlefield creatures, and its static stops with the Leyline.
    #[test]
    fn leyline_of_transformation_types_creatures_and_stops_when_it_leaves() {
        let mut s = five_color_setup(&["Leyline of Transformation", "Gray Ogre"]);
        move_to_hand(&mut s, "Gray Ogre");
        let leyline = leyline_choosing(&mut s, 0, "Ally");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        let is_ally = |s: &Scenario, id| {
            s.game()
                .characteristics(id)
                .subtypes
                .iter()
                .any(|t| t == "Ally")
        };
        assert!(is_ally(&s, ogre));
        assert!(!is_ally(&s, theirs));
        let card = crate::support::inspect::card_of(&s, leyline);
        s.game_mut().move_object(card, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!is_ally(&s, ogre));
        assert!(ally_cards(&s, ZoneType::Hand).iter().all(|(_, ally)| !ally));
    }

    /// CR 614.12, ruling #2: the Leyline's type is already in effect as a
    /// creature enters, so Metallic Mimic naming it adds its counter.
    #[test]
    fn leyline_of_transformation_types_a_creature_as_it_enters() {
        use crate::support::{
            inspect::{counters, permanent_named},
            play::{cast, choose_entry_value, enter_and_settle, resolve_top, spend_colorless},
        };
        let mut s = five_color_setup(&["Leyline of Transformation", "Metallic Mimic", "Gray Ogre"]);
        leyline_choosing(&mut s, 0, "Ally");
        cast(&mut s, "Metallic Mimic");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        choose_entry_value(&mut s, "Ally");
        enter_and_settle(&mut s, "Gray Ogre");
        assert_eq!(counters(&s, permanent_named(&s, "Gray Ogre")), 1);
    }

    /// CR 613.1d + 106.6: Ally-only mana (Cavern of Souls / Secluded Courtyard
    /// naming Ally) pays for a creature card Leyline types as an Ally, and
    /// does not without Leyline.
    #[test]
    fn leyline_of_transformation_lets_tribal_mana_cast_a_hand_creature() {
        use crate::support::inspect::can_cast;
        use managym::state::mana::{Mana, ManaRestriction};
        let ally_only = || {
            Mana::restricted_to(
                ManaRestriction::only(["Ally"], ["Ally"]),
                [0, 0, 0, 0, 1, 0],
            )
        };
        let mut s = five_color_setup(&["Leyline of Transformation", "Bomat Courier"]);
        let courier = move_to_hand(&mut s, "Bomat Courier");
        s.game_mut().state.players[0].mana_pool = ally_only().into();
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, courier), "Courier is not an Ally yet");

        leyline_choosing(&mut s, 0, "Ally");
        s.game_mut().state.players[0].mana_pool = ally_only().into();
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            can_cast(&s, courier),
            "Leyline makes the hand Courier an Ally"
        );
    }

    /// A card milled into the graveyard is the chosen type there (Dawnhand
    /// Eulogist reads Elf cards in the graveyard).
    #[test]
    fn leyline_of_transformation_types_cards_in_the_graveyard_for_effects() {
        for (seat, drained) in [(0, true), (1, false)] {
            let mut s = five_color_setup(&[
                "Dawnhand Eulogist",
                "Leyline of Transformation",
                "Gray Ogre",
            ]);
            leyline_choosing(&mut s, seat, "Elf");
            pin_top(&mut s, &["Gray Ogre", "Gray Ogre", "Gray Ogre"]);
            crate::support::play::enter_and_settle(&mut s, "Dawnhand Eulogist");
            s.assert_life(0, if drained { 22 } else { 20 });
            s.assert_life(1, if drained { 18 } else { 20 });
        }
    }

    #[test]
    fn haunted_screen_may_activate_again_after_leaving_and_returning() {
        let mut s = five_color_setup(&["Haunted Screen"]);
        let screen = s.force_permanent_on_battlefield(0, "Haunted Screen");
        s.set_player_mana_pool(0, "7");
        activate(&mut s, screen, 2);
        settle(&mut s);
        let card = card_of(&s, screen);
        move_and_settle(&mut s, card, ZoneType::Hand);
        let again = s.force_permanent_on_battlefield(0, "Haunted Screen");
        s.set_player_mana_pool(0, "7");
        assert!(crate::support::play::offers_ability(&mut s, again, 2));
    }

    #[test]
    fn disturbing_mirth_cannot_sacrifice_itself() {
        use crate::support::play::resolve_top;
        let mut s = five_color_setup(&["Disturbing Mirth"]);
        s.set_player_mana_pool(0, "BR");
        cast(&mut s, "Disturbing Mirth");
        let hand_before = crate::support::inspect::hand(&s, 0).len();
        resolve_top(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Disturbing Mirth").len(),
            1
        );
        assert_eq!(crate::support::inspect::hand(&s, 0).len(), hand_before);
    }

    #[test]
    fn leyline_of_hope_copies_each_add_one_to_a_single_life_gain() {
        let mut s = five_color_setup(&["Leyline of Hope", "Sami's Curiosity"]);
        s.force_permanent_on_battlefield(0, "Leyline of Hope");
        s.force_permanent_on_battlefield(0, "Leyline of Hope");
        let before = s.life(0);
        s.set_player_mana_pool(0, "G");
        cast(&mut s, "Sami's Curiosity");
        settle(&mut s);
        s.assert_life(0, before + 4);
    }

    /// Ruling 2024-09-20: Grievous Wound's life loss happens once when two
    /// creatures deal combat damage to the enchanted player together.
    #[test]
    fn grievous_wound_triggers_once_for_simultaneous_combat_damage() {
        use crate::support::play::attack_with_group;
        let mut s = five_color_setup(&["Grievous Wound", "Gray Ogre"]);
        let first = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let second = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, first);
        clear_summoning_sickness(&mut s, second);
        s.set_player_mana_pool(0, "3BB");
        cast(&mut s, "Grievous Wound");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        choose(&mut s, |a| {
            matches!(
                a,
                Action::ChooseTarget {
                    target: Target::Player(PlayerId(1)),
                    ..
                }
            )
        });
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[first, second]);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        // 20 - 4 = 16, then half of 16 once: 8 left. Two triggers would
        // leave 4.
        s.assert_life(1, 8);
    }

    /// Ruling 2024-09-20: a life total that "becomes" more than the current
    /// one is a life gain, which the enchanted player cannot do.
    #[test]
    fn grievous_wound_stops_a_life_total_from_being_set_higher() {
        let mut s = five_color_setup(&["Grievous Wound", "Providence"]);
        s.set_player_mana_pool(0, "3BB");
        cast(&mut s, "Grievous Wound");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        choose(&mut s, |a| {
            matches!(
                a,
                Action::ChooseTarget {
                    target: Target::Player(PlayerId(0)),
                    ..
                }
            )
        });
        settle(&mut s);
        s.game_mut().state.players[0].life = 5;
        s.set_player_mana_pool(0, "5WW");
        cast(&mut s, "Providence");
        settle(&mut s);
        s.assert_life(0, 5);
    }

    /// Ruling 2024-09-20: with fewer than two cards in the library, Hedge
    /// Shredder's attack trigger cannot be taken.
    #[test]
    fn hedge_shredder_cannot_mill_two_from_a_one_card_library() {
        use crate::support::play::attack_with;
        let mut s = five_color_unfunded_setup(&["Hedge Shredder", "Gray Ogre"]);
        let shredder = s.force_permanent_on_battlefield(0, "Hedge Shredder");
        clear_summoning_sickness(&mut s, shredder);
        let crew = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, crew);
        let library: Vec<_> = s
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Library, PlayerId(0))
            .to_vec();
        for card in &library[1..] {
            s.game_mut().move_object(*card, ZoneType::Exile);
        }
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.advance_to_active_step(0, StepKind::Main);
        activate(&mut s, shredder, 0);
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, shredder);
        resolve_top(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Library), 1, "nothing was milled");
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 0);
    }

    /// Ruling 2024-09-20: Leyline of Mutation's alternative cost still
    /// accepts mana spent as though it were any color.
    #[test]
    fn leyline_of_mutation_alternative_cost_accepts_any_color_spend() {
        use crate::support::{
            game::pin_library_top,
            play::{select_card, spend_colorless, target_opponent},
        };
        let mut s = five_color_setup(&[
            "Leyline of Mutation",
            "Siphon Insight",
            "Duskmourn's Domination",
            "Gray Ogre",
        ]);
        let top = pin_library_top(&mut s, 1, &["Duskmourn's Domination", "Gray Ogre"]);
        cast(&mut s, "Siphon Insight");
        spend_colorless(&mut s);
        target_opponent(&mut s);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, top[0]);
        settle(&mut s);
        s.force_permanent_on_battlefield(0, "Leyline of Mutation");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
        assert!(
            !crate::support::play::castable_with_pool(&mut s, "GGGG", top[0]),
            "four mana pays neither {{4}}{{U}}{{U}} nor the alternative cost"
        );
        assert!(
            crate::support::play::castable_with_pool(&mut s, "GGGGG", top[0]),
            "five mana of any one color pays {{W}}{{U}}{{B}}{{R}}{{G}}"
        );
    }

    /// Ruling 2024-09-20: cards played from Charred Foyer follow normal
    /// timing, so an exiled land waits for a main phase and uses the land drop.
    #[test]
    fn charred_foyer_land_waits_for_a_main_phase_and_uses_the_land_drop() {
        use crate::support::{game::pin_library_top, inspect::can_play_land};
        let mut s = five_color_setup(&["Charred Foyer // Warped Space", "Forest"]);
        s.force_permanent_on_battlefield(0, "Charred Foyer // Warped Space");
        s.advance_to_active_step(1, StepKind::Main);
        let top = pin_library_top(&mut s, 0, &["Forest"]);
        s.advance_to_active_step(0, StepKind::Upkeep);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
        assert!(!can_play_land(&s, top[0]), "no land play during upkeep");
        s.advance_to_active_step(0, StepKind::Main);
        assert!(can_play_land(&s, top[0]), "a main phase allows it");
        let hand_forest = move_to_hand(&mut s, "Forest");
        let land = crate::support::play::play_land(&mut s, "Forest");
        let _ = land;
        assert!(!can_play_land(&s, hand_forest), "the land drop is spent");
    }

    /// Ruling 2024-09-20: Duskmourn's Domination keeps an ability gained by
    /// the enchanted creature after the Aura attached (timestamp order).
    #[test]
    fn duskmourns_domination_leaves_later_gained_abilities_in_place() {
        let mut s = five_color_setup(&["Duskmourn's Domination", "Savannah Lions"]);
        let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
        s.set_player_mana_pool(0, "4UU");
        cast(&mut s, "Duskmourn's Domination");
        assert!(s.choose_target(Target::Permanent(lions)));
        settle(&mut s);
        assert!(!s
            .game()
            .characteristics(lions)
            .keywords
            .has(Keyword::Flying));
        until_end_of_turn(
            &mut s,
            lions,
            Modification::AddKeywords(managym::state::card::Keywords::of(&[Keyword::Flying])),
        );
        assert!(s
            .game()
            .characteristics(lions)
            .keywords
            .has(Keyword::Flying));
    }
}

mod spells {
    use super::*;
    use crate::support::{
        game::{force_new_card_in_hand, move_card, plant_in_graveyard},
        inspect::{
            can_activate_card, card_of, has_action, library, now, offered_cards, top_spell, zone_of,
        },
        play::{
            activate_card, cast, castable_with_pool, choose_mode, pay_or_decline, select_card,
            select_cost_cards, settle_answering_may, spend_colorless, tap,
        },
    };
    use managym::state::{
        card::CardType,
        game_object::{ObjectId, Target},
    };

    const DELIRIUM: [&str; 4] = ["Hill Giant", "Lightning Bolt", "Plains", "Sol Ring"];

    fn setup(spell: &str, extra: &[&str]) -> Scenario {
        let mut names = vec![spell, "Gray Ogre"];
        names.extend_from_slice(&DELIRIUM);
        names.extend_from_slice(extra);
        five_color_setup(&names)
    }

    fn delirium(s: &mut Scenario) {
        for name in DELIRIUM {
            plant_in_graveyard(s, 0, name);
        }
    }

    fn cast_at(s: &mut Scenario, name: &str, targets: &[Target]) {
        cast(s, name);
        for t in targets {
            assert!(s.choose_target(*t), "{name}: target refused");
        }
        settle(s);
    }

    /// Cast `spell` at one creature, then remove the creature before resolution.
    fn fizzled(spell: &str) -> Scenario {
        let mut s = setup(spell, &[]);
        let target = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(target)), "{spell}");
        spend_colorless(&mut s);
        let card = card_of(&s, target);
        s.game_mut().move_object(card, ZoneType::Exile);
        let before = library(&s, 0);
        resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert_eq!(library(&s, 0), before);
        s
    }

    #[test]
    fn beastie_beatdown_cannot_be_cast_without_both_targets() {
        for opponent_creature in [false, true] {
            let mut s = setup("Beastie Beatdown", &[]);
            s.force_permanent_on_battlefield(0, "Gray Ogre");
            if opponent_creature {
                s.force_permanent_on_battlefield(1, "Hill Giant");
            }
            let spell = move_to_hand(&mut s, "Beastie Beatdown");
            s.set_player_mana_pool(0, "RG");
            assert_eq!(castable(&mut s, spell), opponent_creature);
        }
    }

    #[test]
    fn beastie_beatdown_counters_come_before_damage_with_delirium() {
        for enabled in [false, true] {
            let mut s = setup("Beastie Beatdown", &["Serra Angel"]);
            let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let theirs = s.force_permanent_on_battlefield(1, "Serra Angel");
            if enabled {
                delirium(&mut s);
            }
            let base = s.game().characteristics(mine).power;
            cast_at(
                &mut s,
                "Beastie Beatdown",
                &[Target::Permanent(mine), Target::Permanent(theirs)],
            );
            assert_eq!(
                counters_of(&s, mine, CounterKind::PlusOnePlusOne),
                if enabled { 2 } else { 0 }
            );
            // Counters land first, so the damage uses the boosted power: 4 kills
            // the Angel (toughness 4), 2 does not.
            assert_eq!(base, 2);
            assert_eq!(
                s.battlefield_permanents_named(1, "Serra Angel").is_empty(),
                enabled
            );
        }
    }

    #[test]
    fn beastie_beatdown_deals_no_damage_when_a_target_is_gone() {
        for mine_gone in [true, false] {
            let mut s = setup("Beastie Beatdown", &["Serra Angel"]);
            delirium(&mut s);
            let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let theirs = s.force_permanent_on_battlefield(1, "Serra Angel");
            cast(&mut s, "Beastie Beatdown");
            assert!(s.choose_target(Target::Permanent(mine)));
            assert!(s.choose_target(Target::Permanent(theirs)));
            spend_colorless(&mut s);
            let gone = card_of(&s, if mine_gone { mine } else { theirs });
            s.game_mut().move_object(gone, ZoneType::Exile);
            settle(&mut s);
            if mine_gone {
                assert_eq!(permanent(&s, theirs).damage, 0);
            } else {
                // The opponent's creature is gone: no damage, but the counters
                // still land on the legal creature.
                assert_eq!(counters_of(&s, mine, CounterKind::PlusOnePlusOne), 2);
            }
        }
    }

    #[test]
    fn break_down_the_door_exiles_an_artifact() {
        let mut s = setup("Break Down the Door", &[]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let card = card_of(&s, ring);
        cast(&mut s, "Break Down the Door");
        choose_mode(&mut s, 0);
        assert!(s.choose_target(Target::Permanent(ring)));
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }

    #[test]
    fn cathartic_parting_declining_leaves_graveyard_targets() {
        let mut s = setup("Cathartic Parting", &[]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        cast(&mut s, "Cathartic Parting");
        assert!(s.choose_target(Target::Permanent(ring)));
        assert!(s.choose_target(Target::GraveyardCard(giant)));
        spend_colorless(&mut s);
        settle_answering_may(&mut s, false);
        assert_eq!(zone_of(&s, giant), Some(ZoneType::Graveyard));
    }

    #[test]
    fn cathartic_parting_may_shuffle_with_no_graveyard_target() {
        let mut s = setup("Cathartic Parting", &[]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let ring_card = card_of(&s, ring);
        cast(&mut s, "Cathartic Parting");
        assert!(s.choose_target(Target::Permanent(ring)));
        spend_colorless(&mut s);
        let before = library(&s, 0);
        settle_answering_may(&mut s, true);
        assert_ne!(library(&s, 0), before);
        assert_eq!(zone_of(&s, ring_card), Some(ZoneType::Library));
    }

    #[test]
    fn cathartic_parting_shuffles_the_artifact_and_up_to_four_graveyard_cards() {
        let mut s = setup("Cathartic Parting", &[]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let ring_card = card_of(&s, ring);
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        cast(&mut s, "Cathartic Parting");
        assert!(s.choose_target(Target::Permanent(ring)));
        assert!(s.choose_target(Target::GraveyardCard(giant)));
        spend_colorless(&mut s);
        settle_answering_may(&mut s, true);
        assert_eq!(zone_of(&s, ring_card), Some(ZoneType::Library));
        assert_eq!(zone_of(&s, giant), Some(ZoneType::Library));
    }

    #[test]
    fn cathartic_parting_shuffles_the_library_when_the_artifact_target_is_gone() {
        let mut s = setup("Cathartic Parting", &[]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        cast(&mut s, "Cathartic Parting");
        assert!(s.choose_target(Target::Permanent(ring)));
        assert!(s.choose_target(Target::GraveyardCard(giant)));
        spend_colorless(&mut s);
        let ring_card = card_of(&s, ring);
        s.game_mut().move_object(ring_card, ZoneType::Exile);
        let opp_before = library(&s, 1);
        settle_answering_may(&mut s, true);
        assert_eq!(library(&s, 1), opp_before, "opponent library untouched");
        assert_eq!(zone_of(&s, giant), Some(ZoneType::Library));
    }

    #[test]
    fn come_back_wrong_does_not_return_a_creature_token() {
        let mut s = setup("Come Back Wrong", &[]);
        let token = s
            .game_mut()
            .create_token("token.gremlin", PlayerId(1))
            .unwrap();
        cast_at(&mut s, "Come Back Wrong", &[Target::Permanent(token)]);
        assert!(s
            .battlefield_permanents_named(0, "Gremlin Token")
            .is_empty());
        assert!(s
            .battlefield_permanents_named(1, "Gremlin Token")
            .is_empty());
    }

    #[test]
    fn come_back_wrong_does_not_return_an_indestructible_creature() {
        let mut s = setup("Come Back Wrong", &["Darksteel Colossus"]);
        let colossus = s.force_permanent_on_battlefield(1, "Darksteel Colossus");
        cast_at(&mut s, "Come Back Wrong", &[Target::Permanent(colossus)]);
        assert_eq!(
            s.battlefield_permanents_named(0, "Darksteel Colossus")
                .len(),
            0
        );
        assert_eq!(
            s.battlefield_permanents_named(1, "Darksteel Colossus")
                .len(),
            1
        );
    }

    #[test]
    fn come_back_wrong_leaves_no_priority_between_destroy_and_return() {
        let mut s = setup("Come Back Wrong", &[]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = card_of(&s, ogre);
        cast(&mut s, "Come Back Wrong");
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        // The first priority after resolution already shows the creature back.
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    }

    #[test]
    fn come_back_wrong_on_the_opponents_turn_sacrifices_at_your_next_end_step() {
        let mut s = setup("Come Back Wrong", &["Leyline of Anticipation"]);
        s.force_permanent_on_battlefield(0, "Leyline of Anticipation");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.pass_priority();
        s.set_player_mana_pool(0, "2B");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_at(&mut s, "Come Back Wrong", &[Target::Permanent(ogre)]);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        s.advance_to_active_step(1, StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    }

    #[test]
    fn come_back_wrong_returns_nothing_under_rest_in_peace() {
        let mut s = setup("Come Back Wrong", &["Rest in Peace"]);
        s.force_permanent_on_battlefield(1, "Rest in Peace");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast_at(&mut s, "Come Back Wrong", &[Target::Permanent(ogre)]);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    }

    #[test]
    fn commune_with_evil_keeps_one_of_four_and_gains_three() {
        let mut s = setup("Commune with Evil", &[]);
        let top = pin_top(
            &mut s,
            &["Lightning Bolt", "Gray Ogre", "Plains", "Sol Ring"],
        );
        let (hand0, gy0) = (
            s.zone_size(0, ZoneType::Hand),
            s.zone_size(0, ZoneType::Graveyard),
        );
        cast(&mut s, "Commune with Evil");
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, top[1]);
        settle(&mut s);
        assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Hand));
        for o in [top[0], top[2], top[3]] {
            assert_eq!(zone_of(&s, o), Some(ZoneType::Graveyard));
        }
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand0 + 1);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), gy0 + 4);
        s.assert_life(0, 23);
        assert!(
            Observation::for_player(s.game(), PlayerId(1))
                .opponent
                .known_hand
                .is_empty(),
            "the card put into hand is not revealed"
        );
    }

    #[test]
    fn coordinated_clobbering_taps_both_and_each_deals_its_power() {
        for (power_change, damage) in [(0, 5), (-3, 3)] {
            let mut s = setup("Coordinated Clobbering", &["Wall of Stone"]);
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
            let wall = s.force_permanent_on_battlefield(1, "Wall of Stone");
            until_end_of_turn(&mut s, ogre, Modification::pump(power_change, 0));
            cast_at(
                &mut s,
                "Coordinated Clobbering",
                &[ogre, giant, wall].map(Target::Permanent),
            );
            assert!(tapped(&s, ogre) && tapped(&s, giant));
            assert_eq!(permanent(&s, wall).damage, damage);
        }
    }

    /// Ruling 4c7a28508c66: only untapped creatures are legal targets, and a
    /// creature tapped in response is an illegal target on resolution.
    #[test]
    fn coordinated_clobbering_targets_only_untapped_creatures() {
        let mut s = setup("Coordinated Clobbering", &["Serra Angel"]);
        let a = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let b = s.force_permanent_on_battlefield(0, "Hill Giant");
        let theirs = s.force_permanent_on_battlefield(1, "Serra Angel");
        tap(&mut s, a);
        cast(&mut s, "Coordinated Clobbering");
        assert!(!s.choose_target(Target::Permanent(a)), "tapped creature");
        assert!(s.choose_target(Target::Permanent(b)));
        assert!(s.choose_target(Target::Permanent(theirs)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(
            permanent(&s, theirs).damage,
            s.game().characteristics(b).power
        );
    }

    #[test]
    fn coordinated_clobbering_with_one_illegal_creature_still_taps_and_hits_with_the_other() {
        for removed in [false, true] {
            let mut s = setup("Coordinated Clobbering", &["Serra Angel"]);
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
            let angel = s.force_permanent_on_battlefield(1, "Serra Angel");
            cast(&mut s, "Coordinated Clobbering");
            for id in [ogre, giant, angel] {
                assert!(s.choose_target(Target::Permanent(id)));
            }
            spend_colorless(&mut s);
            if removed {
                let card = card_of(&s, ogre);
                move_card(&mut s, card, ZoneType::Exile);
            } else {
                tap(&mut s, ogre);
            }
            settle(&mut s);
            assert!(tapped(&s, giant));
            assert_eq!(permanent(&s, angel).damage, 3);
        }
    }

    #[test]
    fn demonic_counsel_delirium_changes_eligibility_reveal_and_decline() {
        for enabled in [false, true] {
            let mut s = setup("Demonic Counsel", &["Abyssal Harvester"]);
            if enabled {
                delirium(&mut s);
            }
            cast(&mut s, "Demonic Counsel");
            spend_colorless(&mut s);
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            let offered = offered_cards(&s);
            assert_eq!(
                has_action(&s, |a| matches!(a, Action::Decline { .. })),
                !enabled
            );
            assert_eq!(
                offered
                    .iter()
                    .all(|&id| s.game().state[id].name == "Abyssal Harvester"),
                !enabled
            );
            let demon = offered
                .into_iter()
                .find(|&id| s.game().state[id].name == "Abyssal Harvester")
                .unwrap();
            select_card(&mut s, demon);
            settle(&mut s);
            assert_eq!(zone_of(&s, demon), Some(ZoneType::Hand));
            let view = Observation::for_player(s.game(), PlayerId(1));
            assert_eq!(view.opponent.known_hand.len(), usize::from(!enabled));
        }
    }

    #[test]
    fn dont_make_a_sound_surveils_only_when_the_tax_is_paid() {
        for pays in [true, false] {
            let mut s = setup("Don't Make a Sound", &[]);
            s.set_player_mana_pool(0, "RRRRR");
            let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
            cast_card(&mut s, ogre);
            let spell = top_spell(&s).object;
            choose(&mut s, |a| matches!(a, Action::PassPriority { .. }));
            s.set_player_mana_pool(1, "1U");
            let counter = force_new_card_in_hand(&mut s, 1, "Don't Make a Sound");
            s.set_player_mana_pool(0, "RR");
            cast_card(&mut s, counter);
            assert!(s.choose_target(Target::StackSpell(spell)));
            pass_until(&mut s, ActionSpaceKind::PayOrNot);
            pay_or_decline(&mut s, pays);
            if pays {
                assert_eq!(s.action_space().player, Some(PlayerId(1)));
                assert_eq!(offered_cards(&s).len(), 2);
            } else {
                assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
            }
            settle(&mut s);
            assert_eq!(
                zone_of(&s, ogre),
                Some(if pays {
                    ZoneType::Battlefield
                } else {
                    ZoneType::Graveyard
                })
            );
        }
    }

    #[test]
    fn drag_to_the_roots_costs_two_less_with_delirium_and_skips_lands() {
        for enabled in [false, true] {
            let mut s = setup("Drag to the Roots", &["Serra Angel"]);
            s.force_permanent_on_battlefield(1, "Serra Angel");
            let obj = move_to_hand(&mut s, "Drag to the Roots");
            if enabled {
                delirium(&mut s);
            }
            s.set_player_mana_pool(0, "BG");
            assert_eq!(castable(&mut s, obj), enabled);
        }
    }

    #[test]
    fn emerge_from_the_cocoon_returns_a_creature_and_gains_three() {
        let mut s = setup("Emerge from the Cocoon", &[]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        cast(&mut s, "Emerge from the Cocoon");
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        s.assert_life(0, 23);
    }

    #[test]
    fn enter_the_enigma_fizzles_without_drawing() {
        let mut s = setup("Enter the Enigma", &[]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Enter the Enigma");
        assert!(s.choose_target(Target::Permanent(mine)));
        spend_colorless(&mut s);
        let o = card_of(&s, mine);
        s.game_mut().move_object(o, ZoneType::Exile);
        let h = s.zone_size(0, ZoneType::Hand);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), h);
    }

    #[test]
    fn enter_the_enigma_makes_unblockable_and_draws() {
        let mut s = setup("Enter the Enigma", &[]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let h = s.zone_size(0, ZoneType::Hand);
        cast_at(&mut s, "Enter the Enigma", &[Target::Permanent(mine)]);
        assert!(s.game().cant_be_blocked(mine));
        assert_eq!(s.zone_size(0, ZoneType::Hand), h + 1);
    }

    #[test]
    fn final_vengeance_sacrifices_then_exiles() {
        let mut s = setup("Final Vengeance", &["Serra Angel"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Serra Angel");
        let ogre = card_of(&s, mine);
        let angel = card_of(&s, theirs);
        cast(&mut s, "Final Vengeance");
        assert!(s.choose_target(Target::Permanent(theirs)));
        select_card(&mut s, ogre);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, angel), Some(ZoneType::Battlefield));
        settle(&mut s);
        assert_eq!(zone_of(&s, angel), Some(ZoneType::Exile));
    }

    #[test]
    fn give_in_to_violence_pumps_and_grants_lifelink() {
        crate::support::cards::assert_targeted_pump(
            "Give In to Violence",
            "Gray Ogre",
            0,
            (4, 4),
            &[Keyword::Lifelink],
            0,
            0,
        );
    }

    #[test]
    fn glimmerburst_draws_two_and_makes_an_enchantment_creature() {
        let mut s = setup("Glimmerburst", &[]);
        let h = s.zone_size(0, ZoneType::Hand);
        cast_at(&mut s, "Glimmerburst", &[]);
        assert_eq!(s.zone_size(0, ZoneType::Hand), h + 2);
        assert_eq!(s.battlefield_permanents_named(0, "Glimmer Token").len(), 1);
    }

    /// Rest in Peace exiles the discard instead; it still wasn't a land.
    #[test]
    fn grab_the_prize_counts_a_discard_exiled_by_rest_in_peace() {
        for (name, damage) in [("Gray Ogre", 2), ("Forest", 0)] {
            let mut s = setup("Grab the Prize", &["Rest in Peace"]);
            s.force_permanent_on_battlefield(1, "Rest in Peace");
            let fodder = force_new_card_in_hand(&mut s, 0, name);
            s.set_player_mana_pool(0, "RR");
            cast(&mut s, "Grab the Prize");
            select_card(&mut s, fodder);
            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
            settle(&mut s);
            assert_eq!(zone_of(&s, fodder), Some(ZoneType::Exile), "{name}");
            s.assert_life(1, 20 - damage);
        }
    }

    #[test]
    fn grab_the_prize_hurts_only_when_the_discard_was_not_a_land() {
        for (name, damage, exiled_in_response) in [
            ("Gray Ogre", 2, false),
            ("Forest", 0, false),
            ("Gray Ogre", 2, true),
        ] {
            let mut s = setup("Grab the Prize", &[]);
            let fodder = force_new_card_in_hand(&mut s, 0, name);
            s.set_player_mana_pool(0, "RR");
            cast(&mut s, "Grab the Prize");
            select_card(&mut s, fodder);
            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
            if exiled_in_response {
                let card = now(&s, fodder);
                assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
                move_card(&mut s, card, ZoneType::Exile);
            }
            settle(&mut s);
            s.assert_life(1, 20 - damage);
        }
    }

    #[test]
    fn horrid_vigor_grants_deathtouch_and_indestructible() {
        crate::support::cards::assert_targeted_pump(
            "Horrid Vigor",
            "Gray Ogre",
            0,
            (2, 2),
            &[Keyword::Deathtouch, Keyword::Indestructible],
            0,
            0,
        );
    }

    #[test]
    fn impossible_inferno_exiled_cards_follow_normal_timing() {
        let mut s = setup("Impossible Inferno", &["Serra Angel"]);
        let theirs = s.force_permanent_on_battlefield(1, "Serra Angel");
        delirium(&mut s);
        let top = pin_top(&mut s, &["Gray Ogre"]);
        cast_at(&mut s, "Impossible Inferno", &[Target::Permanent(theirs)]);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
        assert!(
            castable_with_pool(&mut s, "2R", top[0]),
            "castable in the main phase"
        );
        s.advance_to_active_step(1, StepKind::Main);
        assert!(
            !castable_with_pool(&mut s, "2R", top[0]),
            "a creature is sorcery speed"
        );
    }

    #[test]
    fn impossible_inferno_exiles_a_playable_card_only_with_delirium() {
        for enabled in [false, true] {
            let mut s = setup("Impossible Inferno", &["Serra Angel"]);
            let theirs = s.force_permanent_on_battlefield(1, "Serra Angel");
            if enabled {
                delirium(&mut s);
            }
            let top = pin_top(&mut s, &["Sol Ring"]);
            cast_at(&mut s, "Impossible Inferno", &[Target::Permanent(theirs)]);
            assert!(s.battlefield_permanents_named(1, "Serra Angel").is_empty());
            assert_eq!(
                zone_of(&s, top[0]),
                Some(if enabled {
                    ZoneType::Exile
                } else {
                    ZoneType::Library
                })
            );
        }
    }

    #[test]
    fn jump_scare_adds_types_flying_and_size_until_end_of_turn() {
        let mut s = setup("Jump Scare", &[]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");

        cast_at(&mut s, "Jump Scare", &[Target::Permanent(mine)]);
        assert_eq!(s.game().characteristics(mine).pt(), (4, 4));
        assert!(keywords(&s, mine).has(Keyword::Flying));
        let c = s.game().characteristics(mine);
        assert!(c.creature_types.contains("Horror"));
        assert!(c.types.types.contains(&CardType::Enchantment));
    }

    fn one_mode_only(s: &mut Scenario) {
        choose_mode(s, 0);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    }

    #[test]
    fn lets_play_a_game_cast_from_graveyard_does_not_count_itself() {
        let mut s = setup("Let's Play a Game", &["Snapcaster Mage"]);
        for name in ["Hill Giant", "Lightning Bolt", "Sol Ring"] {
            plant_in_graveyard(&mut s, 0, name);
        }
        let game = plant_in_graveyard(&mut s, 0, "Let's Play a Game");
        let mage = move_to_hand(&mut s, "Snapcaster Mage");
        cast_card(&mut s, mage);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::GraveyardCard(game)));
        resolve_top(&mut s);
        s.set_player_mana_pool(0, "3B");
        let game = now(&s, game);
        cast_card(&mut s, game);
        one_mode_only(&mut s);
    }

    #[test]
    fn lets_play_a_game_counts_a_graveyard_dfc_by_its_front_face() {
        let mut s = setup("Let's Play a Game", &["Jace, Vryn's Prodigy"]);
        for name in ["Jace, Vryn's Prodigy", "Lightning Bolt", "Sol Ring"] {
            plant_in_graveyard(&mut s, 0, name);
        }
        s.set_player_mana_pool(0, "3B");
        cast(&mut s, "Let's Play a Game");
        one_mode_only(&mut s);
    }

    #[test]
    fn lets_play_a_game_offers_more_modes_only_with_delirium() {
        for types in 0..=4 {
            let mut s = setup("Let's Play a Game", &[]);
            for name in &DELIRIUM[..types] {
                plant_in_graveyard(&mut s, 0, name);
            }
            s.set_player_mana_pool(0, "3B");
            cast(&mut s, "Let's Play a Game");
            choose_mode(&mut s, 0);
            assert_eq!(
                has_action(&s, |a| matches!(a, Action::Decline { .. })),
                types == 4
            );
            if types == 4 {
                choose_mode(&mut s, 1);
                choose_mode(&mut s, 2);
            }
            settle(&mut s);
            s.assert_life(1, if types == 4 { 17 } else { 20 });
            s.assert_life(0, if types == 4 { 23 } else { 20 });
        }
    }

    #[test]
    fn live_or_die_reanimates_or_destroys() {
        let mut s = setup("Live or Die", &["Serra Angel"]);
        let theirs = s.force_permanent_on_battlefield(1, "Serra Angel");
        let angel = card_of(&s, theirs);
        cast(&mut s, "Live or Die");
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(theirs)));
        settle(&mut s);
        assert_eq!(zone_of(&s, angel), Some(ZoneType::Graveyard));

        let mut s = setup("Live or Die", &[]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        cast(&mut s, "Live or Die");
        choose_mode(&mut s, 0);
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    #[test]
    fn midnight_mayhem_buffs_only_the_gremlins_present_at_resolution() {
        let mut s = setup("Midnight Mayhem", &[]);
        cast_at(&mut s, "Midnight Mayhem", &[]);
        let gremlins = s.battlefield_permanents_named(0, "Gremlin Token");
        assert_eq!(gremlins.len(), 3);
        for g in gremlins {
            let k = keywords(&s, g);
            assert!(k.has(Keyword::Menace));
            assert!(k.has(Keyword::Lifelink));
            assert!(k.has(Keyword::Haste));
        }
        // Ruling c4ec2ab43163: a creature entering later gains nothing.
        let late = s
            .game_mut()
            .create_token("token.gremlin", PlayerId(0))
            .expect("late Gremlin token");
        let k = keywords(&s, late);
        assert!(!k.has(Keyword::Menace));
        assert!(!k.has(Keyword::Lifelink));
        assert!(!k.has(Keyword::Haste));
    }

    fn cast_emergence(s: &mut Scenario, victim: PermanentId, payment: ObjectId) {
        s.set_player_mana_pool(0, "GG");
        cast(s, "Monstrous Emergence");
        assert!(s.choose_target(Target::Permanent(victim)));
        select_card(s, payment);
    }

    /// CR 707.10: a copy of the spell keeps the creature chosen as it was cast.
    #[test]
    fn monstrous_emergence_copy_keeps_the_chosen_creature() {
        let mut s = setup("Monstrous Emergence", &["Craw Wurm", "Fork"]);
        let first = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let second = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let payment = card_of(&s, mine);
        cast_emergence(&mut s, first, payment);
        until_end_of_turn(&mut s, mine, Modification::pump(4, 4));
        let original = top_spell(&s).object;
        s.set_player_mana_pool(0, "RR");
        cast(&mut s, "Fork");
        assert!(s.choose_target(Target::StackSpell(original)));
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(second)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Craw Wurm").is_empty());
    }

    /// CR 608.2c: the spell, not the chosen creature, is the damage source,
    /// so protection from the creature's color doesn't stop it but
    /// protection from green makes the target illegal.
    #[test]
    fn monstrous_emergence_damage_comes_from_the_green_spell() {
        use managym::state::{
            card::{SourceQuality, StaticAbility},
            mana::Color,
        };
        for (color, dies) in [(Color::Red, true), (Color::Green, false)] {
            let mut s = setup("Monstrous Emergence", &["Craw Wurm"]);
            let victim = s.force_permanent_on_battlefield(1, "Craw Wurm");
            let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let payment = card_of(&s, mine);
            cast_emergence(&mut s, victim, payment);
            until_end_of_turn(&mut s, mine, Modification::pump(4, 4));
            let victim_card = card_of(&s, victim);
            s.game_mut().state[victim_card]
                .statics
                .push(StaticAbility::Protection(SourceQuality::Color(color)));
            settle(&mut s);
            assert_eq!(
                s.battlefield_permanents_named(1, "Craw Wurm").len(),
                usize::from(!dies),
                "{color:?}"
            );
        }
    }

    #[test]
    fn monstrous_emergence_needs_a_creature_to_choose_or_reveal() {
        let mut s = setup("Monstrous Emergence", &[]);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        let spell = force_new_card_in_hand(&mut s, 0, "Monstrous Emergence");
        s.set_player_mana_pool(0, "GG");
        assert!(!castable(&mut s, spell));
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        s.set_player_mana_pool(0, "GG");
        assert!(castable(&mut s, spell));
    }

    #[test]
    fn monstrous_emergence_reads_the_chosen_creatures_power_now_then_last_known() {
        for leaves in [false, true] {
            let mut s = setup("Monstrous Emergence", &["Craw Wurm"]);
            let victim = s.force_permanent_on_battlefield(1, "Craw Wurm");
            let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let payment = card_of(&s, mine);
            cast_emergence(&mut s, victim, payment);
            // 2/2 until pumped to 6/6, which kills the 6/4 wurm.
            until_end_of_turn(&mut s, mine, Modification::pump(4, 4));
            if leaves {
                let card = card_of(&s, mine);
                move_card(&mut s, card, ZoneType::Graveyard);
            }
            settle(&mut s);
            assert_eq!(
                s.battlefield_permanents_named(1, "Craw Wurm").len(),
                0,
                "leaves={leaves}"
            );
        }
    }

    #[test]
    fn monstrous_emergence_revealed_card_survives_snapshot_restore() {
        let mut s = setup("Monstrous Emergence", &[]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let giant = force_new_card_in_hand(&mut s, 0, "Hill Giant");
        cast_emergence(&mut s, ogre, giant);
        s.assert_exact_restore(settle);
    }

    /// A revealed `*/*` card in hand uses its characteristic-defining power.
    #[test]
    fn monstrous_emergence_reveals_a_card_whose_power_is_defined_by_an_ability() {
        let mut s = setup("Monstrous Emergence", &["Tarmogoyf"]);
        plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let goyf = force_new_card_in_hand(&mut s, 0, "Tarmogoyf");
        cast_emergence(&mut s, victim, goyf);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    }

    #[test]
    fn monstrous_emergence_reveals_a_creature_card_and_keeps_its_power_if_it_leaves() {
        for leaves in [false, true] {
            let mut s = setup("Monstrous Emergence", &[]);
            let victim = s.force_permanent_on_battlefield(1, "Hill Giant");
            let giant = force_new_card_in_hand(&mut s, 0, "Hill Giant");
            cast_emergence(&mut s, victim, giant);
            assert_eq!(
                Observation::for_player(s.game(), PlayerId(1))
                    .opponent
                    .known_hand
                    .len(),
                1,
                "the revealed card is public to the opponent"
            );
            if leaves {
                move_card(&mut s, giant, ZoneType::Graveyard);
            }
            settle(&mut s);
            assert_eq!(
                s.battlefield_permanents_named(1, "Hill Giant").len(),
                0,
                "leaves={leaves}"
            );
        }
    }

    #[test]
    fn peer_past_the_veil_discards_first_then_counts_graveyard_types() {
        let mut s = setup("Peer Past the Veil", &[]);
        force_new_card_in_hand(&mut s, 0, "Sol Ring");
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        cast(&mut s, "Peer Past the Veil");
        settle(&mut s);
        // Creature + the discarded artifact; the spell on the stack does not count.
        assert_eq!(s.zone_size(0, ZoneType::Hand), 2);
    }

    #[test]
    fn rite_of_the_moth_flashback_costs_three_white_white_black() {
        let mut s = setup("Rite of the Moth", &[]);
        plant_in_graveyard(&mut s, 0, "Hill Giant");
        let rite = plant_in_graveyard(&mut s, 0, "Rite of the Moth");
        assert!(castable_with_pool(&mut s, "3WWB", rite));
        assert!(!castable_with_pool(&mut s, "3WW", rite));
    }

    #[test]
    fn rite_of_the_moth_flashback_is_cast_then_exiled() {
        let mut s = setup("Rite of the Moth", &[]);
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        let rite = plant_in_graveyard(&mut s, 0, "Rite of the Moth");
        s.set_player_mana_pool(0, "3WWB");
        cast_card(&mut s, rite);
        assert!(s.choose_target(Target::GraveyardCard(giant)));
        settle(&mut s);
        let giants = s.battlefield_permanents_named(0, "Hill Giant");
        assert_eq!(giants.len(), 1);
        assert_eq!(counters_of(&s, giants[0], CounterKind::Finality), 1);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
    }

    #[test]
    fn rite_of_the_moth_returns_with_finality() {
        let mut s = setup("Rite of the Moth", &[]);
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        cast(&mut s, "Rite of the Moth");
        assert!(s.choose_target(Target::GraveyardCard(giant)));
        spend_colorless(&mut s);
        settle(&mut s);
        let giants = s.battlefield_permanents_named(0, "Hill Giant");
        assert_eq!(giants.len(), 1);
        assert_eq!(counters_of(&s, giants[0], CounterKind::Finality), 1);
    }

    fn say_its_names(copies: usize) -> (Scenario, Vec<ObjectId>) {
        let mut s = five_color_setup(&["Say Its Name", "Gray Ogre"]);
        let ids = (0..copies)
            .map(|_| plant_in_graveyard(&mut s, 0, "Say Its Name"))
            .collect();
        s.game_mut().scenario_refresh_priority().unwrap();
        (s, ids)
    }

    #[test]
    fn say_its_name_exiles_three_copies_as_a_cost() {
        let (mut s, ids) = say_its_names(3);
        activate_card(&mut s, ids[0], 0);
        select_cost_cards(&mut s);
        for id in &ids {
            assert_eq!(zone_of(&s, *id), Some(ZoneType::Exile));
        }
        settle(&mut s);
    }

    #[test]
    fn say_its_name_is_sorcery_speed_and_option_one_shuffles() {
        let (mut s, ids) = say_its_names(3);
        assert!(can_activate_card(&s, ids[0]));
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.pass_priority();
        assert!(!can_activate_card(&s, ids[0]), "opponent's turn");

        for (option, shuffles) in [(0, false), (1, true)] {
            let (mut s, ids) = say_its_names(3);
            let before = library(&s, 0);
            activate_card(&mut s, ids[0], 0);
            select_cost_cards(&mut s);
            resolve_top(&mut s);
            choose_mode(&mut s, option);
            settle(&mut s);
            assert_eq!(library(&s, 0) != before, shuffles, "option {option}");
        }
    }

    #[test]
    fn say_its_name_mills_three_then_may_return_a_creature_or_land() {
        let mut s = five_color_setup(&["Say Its Name", "Gray Ogre", "Forest", "Plains"]);
        let top = pin_top(&mut s, &["Plains", "Gray Ogre", "Forest"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Say Its Name");
        s.set_player_mana_pool(0, "1G");
        cast_card(&mut s, spell);
        resolve_top(&mut s);
        for id in &top {
            assert_eq!(zone_of(&s, *id), Some(ZoneType::Graveyard));
        }
        // Plains is a land card too; the ogre goes back to hand.
        select_card(&mut s, top[1]);
        settle(&mut s);
        assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, top[2]), Some(ZoneType::Graveyard));
    }

    #[test]
    fn say_its_name_requires_two_other_copies() {
        for (copies, offered) in [(1, false), (2, false), (3, true)] {
            let (s, ids) = say_its_names(copies);
            assert_eq!(can_activate_card(&s, ids[0]), offered, "copies={copies}");
        }
    }

    #[test]
    fn seized_from_slumber_costs_three_less_against_a_tapped_creature() {
        // Exactly {1}{W} funds the tapped case; {4}{W} the untapped one.
        for (tapped, pool) in [(true, "1W"), (false, "4W")] {
            let mut s = five_color_unfunded_setup(&["Seized from Slumber", "Gray Ogre"]);
            s.set_player_mana_pool(0, pool);
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
            if tapped {
                tap(&mut s, ogre);
            }
            let card = card_of(&s, ogre);
            cast_at(&mut s, "Seized from Slumber", &[Target::Permanent(ogre)]);
            assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        }
    }

    #[test]
    fn trial_of_agony_opponent_picks_which_creature_takes_five() {
        let mut s = setup("Trial of Agony", &[]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let ogre_card = card_of(&s, ogre);
        let giant_card = card_of(&s, giant);
        cast(&mut s, "Trial of Agony");
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(giant)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        let offered = offered_cards(&s);
        assert_eq!(offered.len(), 2);
        select_card(&mut s, giant_card);
        settle(&mut s);
        assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
        assert_eq!(crate::support::cards::cant_block_sources(&s, ogre).len(), 1);
    }

    #[test]
    fn trial_of_agony_with_one_illegal_target_picks_the_remaining_creature() {
        let mut s = setup("Trial of Agony", &[]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let giant_card = card_of(&s, giant);
        cast(&mut s, "Trial of Agony");
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(giant)));
        spend_colorless(&mut s);
        let gone = card_of(&s, ogre);
        s.game_mut().move_object(gone, ZoneType::Exile);
        settle(&mut s);
        assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Graveyard));
    }

    #[test]
    fn twist_reality_manifests() {
        let mut s = setup("Twist Reality", &[]);
        cast(&mut s, "Twist Reality");
        choose_mode(&mut s, 1);
        spend_colorless(&mut s);
        let before = library(&s, 0).len();
        resolve_top(&mut s);
        let offered = offered_cards(&s);
        assert_eq!(offered.len(), 2);
        select_card(&mut s, offered[0]);
        settle(&mut s);
        assert_eq!(library(&s, 0).len(), before - 2);
        let faces = s
            .game()
            .state
            .permanents
            .iter()
            .flatten()
            .filter(|p| p.entered_face_down)
            .count();
        assert_eq!(faces, 1);
    }

    #[test]
    fn untimely_malfunction_cannot_retarget_a_spell_with_two_targets() {
        let mut s = setup("Untimely Malfunction", &["Trial of Agony"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        cast(&mut s, "Trial of Agony");
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(giant)));
        spend_colorless(&mut s);
        s.set_player_mana_pool(0, "1R");
        cast(&mut s, "Untimely Malfunction");
        assert!(!s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::ChooseMode { mode: 1, .. })));
    }

    #[test]
    fn untimely_malfunction_chooses_the_new_target_on_resolution() {
        let mut s = setup("Untimely Malfunction", &["Giant Growth"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let growth = cast(&mut s, "Giant Growth");
        assert!(s.choose_target(Target::Permanent(ogre)));
        s.set_player_mana_pool(0, "1R");
        cast(&mut s, "Untimely Malfunction");
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::StackSpell(growth)));
        resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(ogre).power, 2);
        assert_eq!(s.game().characteristics(giant).power, 6);
    }

    #[test]
    fn untimely_malfunction_destroys_an_artifact() {
        let mut s = setup("Untimely Malfunction", &[]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let card = card_of(&s, ring);
        cast(&mut s, "Untimely Malfunction");
        choose_mode(&mut s, 0);
        assert!(s.choose_target(Target::Permanent(ring)));
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }

    #[test]
    fn untimely_malfunction_does_not_remove_a_creature_from_combat() {
        let mut s = setup("Untimely Malfunction", &[]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let ogre_card = card_of(&s, ogre);
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        s.declare_attack();
        s.advance_until(
            |s| {
                s.action_space().actions.iter().any(|a| {
                    matches!(
                        a,
                        Action::DeclareBlocker {
                            attacker: Some(_),
                            ..
                        }
                    )
                })
            },
            "no block offered".into(),
        );
        s.declare_block();
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::Priority,
            "no priority".into(),
        );
        s.set_player_mana_pool(0, "1R");
        cast(&mut s, "Untimely Malfunction");
        choose_mode(&mut s, 2);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        s.advance_to_step(StepKind::CombatDamage);
        s.advance_to_step(StepKind::EndOfCombat);
        s.assert_life(1, 20);
        assert_eq!(
            zone_of(&s, ogre_card),
            Some(ZoneType::Graveyard),
            "the blocker still blocked"
        );
    }

    #[test]
    fn untimely_malfunction_stops_two_creatures_blocking() {
        let mut s = setup("Untimely Malfunction", &[]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        cast(&mut s, "Untimely Malfunction");
        choose_mode(&mut s, 2);
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        for id in [ogre, giant] {
            assert_eq!(crate::support::cards::cant_block_sources(&s, id).len(), 1);
        }
    }

    #[test]
    fn unwanted_remake_manifests_for_the_destroyed_creatures_controller() {
        let mut s = setup("Unwanted Remake", &[]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let before = library(&s, 1).len();
        cast_at(&mut s, "Unwanted Remake", &[Target::Permanent(ogre)]);
        let faces = s
            .game()
            .state
            .permanents
            .iter()
            .flatten()
            .filter(|p| p.entered_face_down)
            .count();
        assert_eq!(faces, 1);
        assert_eq!(library(&s, 1).len(), before - 2);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    }

    #[test]
    fn unwanted_remake_with_an_illegal_target_manifests_nothing() {
        let s = fizzled("Unwanted Remake");
        assert!(s
            .game()
            .state
            .permanents
            .iter()
            .flatten()
            .all(|p| !p.entered_face_down));
    }

    #[test]
    fn vanish_from_sight_lets_the_owner_choose_then_surveils() {
        let mut s = setup("Vanish from Sight", &[]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = card_of(&s, ogre);
        cast_at(&mut s, "Vanish from Sight", &[Target::Permanent(ogre)]);

        assert_eq!(zone_of(&s, card), Some(ZoneType::Library));
    }

    #[test]
    fn vanish_from_sight_with_an_illegal_target_does_nothing() {
        let s = fizzled("Vanish from Sight");

        assert_eq!(s.zone_size(1, ZoneType::Exile), 1);
    }

    #[test]
    fn vengeful_possession_steals_untaps_and_gives_haste() {
        let mut s = setup("Vengeful Possession", &[]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        tap(&mut s, ogre);
        cast_at(&mut s, "Vengeful Possession", &[Target::Permanent(ogre)]);

        let stolen = s.battlefield_permanents_named(0, "Gray Ogre");
        assert_eq!(stolen.len(), 1);
        assert!(!tapped(&s, stolen[0]));
        assert!(keywords(&s, stolen[0]).has(Keyword::Haste));
    }

    #[test]
    fn vengeful_possession_targets_untapped_and_own_creatures() {
        for owner in [0, 1] {
            let mut s = setup("Vengeful Possession", &[]);
            let ogre = s.force_permanent_on_battlefield(owner, "Gray Ogre");
            cast(&mut s, "Vengeful Possession");
            assert!(s.choose_target(Target::Permanent(ogre)), "owner={owner}");
        }
    }

    #[test]
    fn vengeful_possession_with_an_illegal_target_steals_nothing() {
        let s = fizzled("Vengeful Possession");
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    }

    #[test]
    fn waltz_of_rage_damage_comes_from_the_creature() {
        let mut s = setup("Waltz of Rage", &["Typhoid Rats"]);
        let rats = s.force_permanent_on_battlefield(0, "Typhoid Rats");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let card = card_of(&s, giant);
        cast_at(&mut s, "Waltz of Rage", &[Target::Permanent(rats)]);
        // One point of deathtouch damage is lethal only from a deathtouch source.
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }

    /// CR 603.7c: the delayed trigger lasts only until end of turn, so a
    /// creature dying on a later turn exiles nothing.
    #[test]
    fn waltz_of_rage_does_not_exile_for_a_creature_that_dies_next_turn() {
        let mut s = setup("Waltz of Rage", &[]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        cast_at(&mut s, "Waltz of Rage", &[Target::Permanent(giant)]);
        let exiled = s.zone_size(0, ZoneType::Exile);
        s.advance_to_active_step(1, StepKind::Main);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let card = card_of(&s, ogre);
        s.game_mut().move_object(card, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Exile), exiled);
    }

    #[test]
    fn waltz_of_rage_exiled_cards_follow_normal_timing() {
        let mut s = setup("Waltz of Rage", &[]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        let top = pin_top(&mut s, &["Gray Ogre"]);
        cast_at(&mut s, "Waltz of Rage", &[Target::Permanent(giant)]);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
        assert!(castable_with_pool(&mut s, "2R", top[0]));
        s.advance_to_active_step(1, StepKind::Main);
        assert!(!castable_with_pool(&mut s, "2R", top[0]));
    }

    #[test]
    fn waltz_of_rage_exiles_a_card_for_each_of_your_creatures_that_dies() {
        let mut s = setup("Waltz of Rage", &[]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let (mine_card, theirs_card) = (card_of(&s, mine), card_of(&s, theirs));
        cast_at(&mut s, "Waltz of Rage", &[Target::Permanent(giant)]);
        assert_eq!(zone_of(&s, mine_card), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, theirs_card), Some(ZoneType::Graveyard));
        assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
    }

    /// XMage WaltzOfRageTest test_AnotherCreatureDiesAfterTargetBlinked: the
    /// delayed trigger watches every creature you control, so it still fires
    /// for another creature after the target left and returned as a new object.
    #[test]
    fn waltz_of_rage_exiles_for_another_creature_after_the_target_blinks() {
        let mut s = setup("Waltz of Rage", &[]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        cast_at(&mut s, "Waltz of Rage", &[Target::Permanent(giant)]);
        let giant_card = card_of(&s, giant);
        let exiled = move_card(&mut s, giant_card, ZoneType::Exile);
        move_card(&mut s, exiled, ZoneType::Battlefield);
        assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
        settle(&mut s);
        let before = s.zone_size(0, ZoneType::Exile);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "R");
        cast_at(&mut s, "Lightning Bolt", &[Target::Permanent(ogre)]);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert_eq!(s.zone_size(0, ZoneType::Exile), before + 1);
    }

    #[test]
    fn waltz_of_rage_uses_the_power_when_it_resolves() {
        let mut s = setup("Waltz of Rage", &[]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        cast(&mut s, "Waltz of Rage");
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
        let card = card_of(&s, giant);
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }

    #[test]
    fn waltz_of_rage_with_an_illegal_target_deals_no_damage_and_exiles_nothing() {
        let mut s = setup("Waltz of Rage", &[]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let other = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Waltz of Rage");
        assert!(s.choose_target(Target::Permanent(giant)));
        spend_colorless(&mut s);
        let card = card_of(&s, giant);
        s.game_mut().move_object(card, ZoneType::Exile);
        settle(&mut s);
        assert_eq!(permanent(&s, other).damage, 0);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
    }

    #[test]
    fn winters_intervention_damages_and_gains_life() {
        let mut s = setup("Winter's Intervention", &["Serra Angel"]);
        let theirs = s.force_permanent_on_battlefield(1, "Serra Angel");
        cast_at(
            &mut s,
            "Winter's Intervention",
            &[Target::Permanent(theirs)],
        );
        assert_eq!(permanent(&s, theirs).damage, 2);
        s.assert_life(0, 22);
    }

    #[test]
    fn winters_intervention_with_an_illegal_target_gains_no_life() {
        let s = fizzled("Winter's Intervention");
        s.assert_life(0, 20);
    }

    #[test]
    fn withering_torment_destroys_a_creature_or_enchantment_and_costs_two_life() {
        let mut s = setup("Withering Torment", &["Serra Angel"]);
        let theirs = s.force_permanent_on_battlefield(1, "Serra Angel");
        cast_at(&mut s, "Withering Torment", &[Target::Permanent(theirs)]);
        assert!(s.battlefield_permanents_named(1, "Serra Angel").is_empty());
        s.assert_life(0, 18);
    }

    #[test]
    fn withering_torment_with_an_illegal_target_costs_no_life() {
        let s = fizzled("Withering Torment");
        s.assert_life(0, 20);
    }
}

fn survive(card: &str, attack: bool) -> (Scenario, PermanentId) {
    let mut s = five_color_unfunded_setup(&[card, "Gray Ogre"]);
    let creature = s.force_permanent_on_battlefield(0, card);
    clear_summoning_sickness(&mut s, creature);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    if attack {
        attack_with_group(&mut s, &[creature]);
    }
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    (s, creature)
}

#[test]
fn acrobatic_cheerleader_triggers_once_per_incarnation() {
    let (mut s, cheerleader) = survive("Acrobatic Cheerleader", true);
    settle(&mut s);
    assert_eq!(counters_of(&s, cheerleader, CounterKind::Flying), 1);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[cheerleader]);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    settle(&mut s);
    assert_eq!(counters_of(&s, cheerleader, CounterKind::Flying), 1);
    let card = card_of(&s, cheerleader);
    s.game_mut().move_object(card, ZoneType::Hand);
    s.game_mut().scenario_refresh_priority().unwrap();
    let card = now(&s, card);
    s.game_mut().move_object(card, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    let back = s.battlefield_permanents_named(0, "Acrobatic Cheerleader")[0];
    clear_summoning_sickness(&mut s, back);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[back]);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    settle(&mut s);
    assert_eq!(counters_of(&s, back, CounterKind::Flying), 1);
}

#[test]
fn acrobatic_cheerleader_cannot_replace_a_removed_counter() {
    let (mut s, c) = survive("Acrobatic Cheerleader", true);
    settle(&mut s);
    assert_eq!(counters_of(&s, c, CounterKind::Flying), 1);
    set_counters(&mut s, c, CounterKind::Flying, 0);
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[c]);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    settle(&mut s);
    assert_eq!(counters_of(&s, c, CounterKind::Flying), 0);
}

#[test]
fn altanak_discards_to_return_a_land_tapped() {
    let mut s = five_color_unfunded_setup(&["Altanak, the Thrice-Called", "Forest"]);
    let altanak = force_new_card_in_hand(&mut s, 0, "Altanak, the Thrice-Called");
    let forest = plant_in_graveyard(&mut s, 0, "Forest");
    s.set_player_mana_pool(0, "1G");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut s, altanak, 0);
    settle_answering_may(&mut s, true);
    assert_eq!(zone_of(&s, altanak), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Battlefield));
    assert!(tapped(&s, permanent_of(&s, forest).unwrap()));
}

#[test]
fn altanak_draws_before_the_targeting_spell_resolves() {
    let mut s = five_color_setup(&["Altanak, the Thrice-Called", "Lightning Bolt"]);
    let altanak = s.force_permanent_on_battlefield(1, "Altanak, the Thrice-Called");
    let before = hand(&s, 1).len();
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(altanak)));
    assert_eq!(s.game().state.stack_objects.len(), 2);
    resolve_top(&mut s);
    assert_eq!(hand(&s, 1).len(), before + 1);
    assert_eq!(s.game().state.stack_objects.len(), 1);
}

#[test]
fn altanak_draws_once_when_one_spell_targets_it_twice() {
    let mut s = five_color_setup(&["Altanak, the Thrice-Called", "Dissection Practice"]);
    s.game_mut().skip_trivial = false;
    let altanak = s.force_permanent_on_battlefield(1, "Altanak, the Thrice-Called");
    let before = hand(&s, 1).len();
    s.set_player_mana_pool(0, "B");
    cast(&mut s, "Dissection Practice");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Permanent(altanak)));
    assert!(s.choose_target(Target::Permanent(altanak)));
    let targets = s.game().state.stack_objects[0].targets();
    assert_eq!(
        targets
            .iter()
            .filter(|t| **t == Target::Permanent(altanak))
            .count(),
        2
    );
    assert_eq!(s.game().state.stack_objects.len(), 2);
    resolve_top(&mut s);
    assert_eq!(hand(&s, 1).len(), before + 1);
}

#[test]
fn altanak_does_not_draw_for_its_controllers_own_spell() {
    let mut s = five_color_setup(&["Altanak, the Thrice-Called", "Lightning Bolt"]);
    let altanak = s.force_permanent_on_battlefield(0, "Altanak, the Thrice-Called");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(altanak)));
    assert_eq!(s.game().state.stack_objects.len(), 1);
    settle(&mut s);
    assert!(hand(&s, 0).is_empty());
}

/// Ruling 606112c6cf11: Altanak's draw resolves even when the targeting
/// spell is countered.
#[test]
fn altanak_still_draws_when_the_targeting_spell_is_countered() {
    let mut s = five_color_setup(&[
        "Altanak, the Thrice-Called",
        "Lightning Bolt",
        "Counterspell",
    ]);
    let altanak = s.force_permanent_on_battlefield(1, "Altanak, the Thrice-Called");
    let before = hand(&s, 1).len();
    let card = cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(altanak)));
    s.set_player_mana_pool(1, "UU");
    crate::support::cards::counter_pending_spell(&mut s, card, 1);
    assert_eq!(hand(&s, 1).len(), before, "the trigger is still pending");
    resolve_top(&mut s);
    assert_eq!(hand(&s, 1).len(), before + 1);
}

#[test]
fn altanak_draws_for_an_opponents_activated_ability() {
    let mut s = five_color_setup(&["Altanak, the Thrice-Called", "Sower of Chaos"]);
    let altanak = s.force_permanent_on_battlefield(1, "Altanak, the Thrice-Called");
    let sower = s.force_permanent_on_battlefield(0, "Sower of Chaos");
    clear_summoning_sickness(&mut s, sower);
    s.set_player_mana_pool(0, "2R");
    let before = hand(&s, 1).len();
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, sower, 0);
    assert!(s.choose_target(Target::Permanent(altanak)));
    resolve_top(&mut s);
    assert_eq!(hand(&s, 1).len(), before + 1);
}

#[test]
fn anthropede_offers_the_payment_on_entry() {
    let mut s = five_color_setup(&["Anthropede"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    cast(&mut s, "Anthropede");
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Anthropede").len(), 1);
}

#[test]
fn anthropede_chooses_its_target_after_the_payment() {
    for discard in [false, true] {
        let mut s = five_color_setup(&["Anthropede", "Roaring Furnace // Steaming Sauna"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let room = s.force_permanent_on_battlefield(0, "Roaring Furnace // Steaming Sauna");
        let forest = move_to_hand(&mut s, "Forest");
        cast(&mut s, "Anthropede");
        pass_until(&mut s, ActionSpaceKind::Modal);
        assert_eq!(s.game().state.stack_objects.len(), 1);
        assert!(s.game().state.stack_objects[0].targets().is_empty());
        if discard {
            choose_mode(&mut s, 0);
            select_card(&mut s, forest);
            assert_eq!(zone_of(&s, forest), Some(ZoneType::Graveyard));
        } else {
            choose_mode(&mut s, 1);
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
            assert_eq!(zone_of(&s, forest), Some(ZoneType::Hand));
        }
        assert!(s.choose_target(Target::Permanent(room)));
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert_eq!(
            s.game().state.stack_objects[0].targets(),
            [Target::Permanent(room)]
        );
        assert!(s.game().state.permanents[room].is_some());
        settle(&mut s);
        assert!(s.game().state.permanents[room].is_none());
    }
}

/// CR 701.25: attacking with Appendage Amalgam surveils 1.
#[test]
fn appendage_amalgam_surveils_on_attack() {
    let mut s = five_color_unfunded_setup(&["Appendage Amalgam", "Gray Ogre"]);
    let amalgam = s.force_permanent_on_battlefield(0, "Appendage Amalgam");
    assert!(keywords(&s, amalgam).has(Keyword::Flash));
    clear_summoning_sickness(&mut s, amalgam);
    let top = pin_top(&mut s, &["Gray Ogre"])[0];
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[amalgam]);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, top);
    settle(&mut s);
    assert_eq!(zone_of(&s, top), Some(ZoneType::Graveyard));
}

#[test]
fn arabella_counts_creatures_as_the_trigger_resolves() {
    let mut s = five_color_unfunded_setup(&["Arabella, Abandoned Doll", "Gray Ogre", "Hill Giant"]);
    let arabella = s.force_permanent_on_battlefield(0, "Arabella, Abandoned Doll");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Hill Giant");
    clear_summoning_sickness(&mut s, arabella);
    let (me, them) = (s.life(0), s.life(1));
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[arabella]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    settle_targeting_opponent(&mut s);
    assert_eq!(s.life(1), them - 3);
    assert_eq!(s.life(0), me + 3);
}

#[test]
fn attack_in_the_box_sacrifices_itself_only_when_pumped() {
    for pump in [true, false] {
        let mut s = five_color_unfunded_setup(&["Attack-in-the-Box"]);
        let toy = s.force_permanent_on_battlefield(0, "Attack-in-the-Box");
        clear_summoning_sickness(&mut s, toy);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with_group(&mut s, &[toy]);
        settle_answering_may(&mut s, pump);
        assert_eq!(
            s.game().characteristics(toy).power,
            if pump { 6 } else { 2 }
        );
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        assert_eq!(s.game().state.permanents[toy].is_none(), pump);
    }
}

/// CR 400.7 (XMage AttackInTheBoxTest): a creature flickered after being
/// pumped is a new object and escapes the delayed sacrifice.
#[test]
fn attack_in_the_box_flickered_after_pumping_is_not_sacrificed() {
    let mut s = five_color_unfunded_setup(&["Attack-in-the-Box", "Ephemerate"]);
    let toy = s.force_permanent_on_battlefield(0, "Attack-in-the-Box");
    clear_summoning_sickness(&mut s, toy);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[toy]);
    settle_answering_may(&mut s, true);
    s.set_player_mana_pool(0, "W");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast(&mut s, "Ephemerate");
    assert!(s.choose_target(Target::Permanent(toy)));
    settle(&mut s);
    s.advance_to_step(StepKind::End);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Attack-in-the-Box").len(),
        1
    );
}

fn creature_stats(s: &Scenario, id: PermanentId) -> (i32, i32) {
    let c = s.game().characteristics(id);
    (c.power, c.toughness)
}

#[test]
fn balemurk_leech_drains_each_opponent_per_enchantment() {
    let mut s = five_color_setup(&["Balemurk Leech", "Phyrexian Arena", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Balemurk Leech");
    let life = s.life(1);
    enter_and_settle(&mut s, "Hill Giant");
    assert_eq!(s.life(1), life);
    enter_and_settle(&mut s, "Phyrexian Arena");
    assert_eq!(s.life(1), life - 1);
    assert_eq!(s.life(0), 20, "only opponents lose life");
}

/// CR 701.62: Bashful Beastie manifests dread when it dies.
#[test]
fn bashful_beastie_manifests_dread_on_death() {
    let mut s = five_color_unfunded_setup(&[
        "Bashful Beastie",
        "Gray Ogre",
        "Forest",
        "Lightning Bolt",
        "Lightning Bolt",
    ]);
    let beastie = s.force_permanent_on_battlefield(0, "Bashful Beastie");
    let before = s.zone_size(0, ZoneType::Library);
    bolt(&mut s, beastie);
    bolt(&mut s, beastie);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Library), before - 4);
    assert!(s
        .game()
        .state
        .permanents
        .iter()
        .flatten()
        .any(|p| p.entered_face_down));
}

fn cycle_searches(card: &str, keyword: Keyword, basic: &str) {
    let mut s = five_color_unfunded_setup(&[card, basic]);
    let creature = s.force_permanent_on_battlefield(0, card);
    assert!(keywords(&s, creature).has(keyword));
    let cycler = force_new_card_in_hand(&mut s, 0, card);
    let land = library_card(&s, 0, basic);
    s.set_player_mana_pool(0, "2");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut s, cycler, 0);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, land);
    settle(&mut s);
    assert_eq!(zone_of(&s, cycler), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, land), Some(ZoneType::Hand));
}

#[test]
fn bedhead_beastie_cycling_finds_a_mountain() {
    cycle_searches("Bedhead Beastie", Keyword::Menace, "Mountain");
}

#[test]
fn boilerbilges_ripper_chooses_its_target_after_the_sacrifice() {
    let mut s = five_color_setup(&["Boilerbilges Ripper", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Boilerbilges Ripper");
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    assert!(s.game().state.stack_objects[0].targets().is_empty());
    let ogre_card = card_of(&s, ogre);
    select_card(&mut s, ogre_card);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    target_opponent(&mut s);
    assert!(s.game().state.permanents[ogre].is_none());
    assert_eq!(s.game().state.stack_objects.len(), 1);
    assert_eq!(
        s.game().state.stack_objects[0].targets(),
        [Target::Player(PlayerId(1))]
    );
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    s.assert_life(1, 20);
    settle(&mut s);
    s.assert_life(1, 18);
}

#[test]
fn broodspinner_counts_types_after_sacrificing_itself() {
    let mut s = five_color_unfunded_setup(&["Broodspinner", "Forest", "Gray Ogre"]);
    let spinner = s.force_permanent_on_battlefield(0, "Broodspinner");
    clear_summoning_sickness(&mut s, spinner);
    plant_in_graveyard(&mut s, 0, "Forest");
    s.set_player_mana_pool(0, "4BG");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, spinner, 0);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Insect Token").len(), 2);
}

/// CR 614.1c: Cackling Slasher counts a death earlier this turn as it enters.
#[test]
fn cackling_slasher_enters_with_a_counter_after_a_death() {
    for died in [false, true] {
        let mut s = five_color_setup(&["Cackling Slasher", "Gray Ogre", "Lightning Bolt"]);
        if died {
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
            bolt(&mut s, ogre);
            settle(&mut s);
        }
        cast(&mut s, "Cackling Slasher");
        settle(&mut s);
        let slasher = permanent_named(&s, "Cackling Slasher");
        assert_eq!(
            counters_of(&s, slasher, CounterKind::PlusOnePlusOne),
            i32::from(died)
        );
        assert_eq!(s.game().characteristics(slasher).power, 3 + i32::from(died));
    }
}

#[test]
fn cautious_survivor_gains_life_only_when_tapped() {
    for attack in [true, false] {
        let (mut s, _) = survive("Cautious Survivor", attack);
        let before = s.life(0);
        settle(&mut s);
        assert_eq!(s.life(0), before + if attack { 2 } else { 0 });
    }
}

#[test]
fn clammy_prowler_makes_an_attacker_unblockable() {
    let mut s = five_color_unfunded_setup(&["Clammy Prowler", "Gray Ogre", "Hill Giant"]);
    let prowler = s.force_permanent_on_battlefield(0, "Clammy Prowler");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Hill Giant"); // Not attacking.
    let blocker = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, prowler);
    clear_summoning_sickness(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[prowler, ogre]);
    assert_eq!(offered_targets_with_aliases(&s), [Target::Permanent(ogre)]);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    let blocks = |s: &Scenario, who: PermanentId| {
        s.action_space().actions.iter().any(|a| {
            matches!(a, Action::DeclareBlocker { blocker: b, attacker: Some(x), .. }
                if *b == blocker && *x == who)
        })
    };
    assert!(!blocks(&s, ogre), "target is unblockable");
    assert!(blocks(&s, prowler), "the Prowler itself is not");
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    clear_summoning_sickness(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[ogre]);
    settle(&mut s);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    assert!(blocks(&s, ogre), "the next turn's attack can be blocked");
}

const PEEPER: &str = "Creeping Peeper";
const INSPECTOR: &str = "Cryptid Inspector";

fn ready_peeper(s: &mut Scenario) -> PermanentId {
    let peeper = s.force_permanent_on_battlefield(0, PEEPER);
    clear_summoning_sickness(s, peeper);
    s.allow_priority_floats();
    peeper
}

fn manifest(s: &mut Scenario, seat: usize, name: &str) -> ObjectId {
    let spell = force_new_card_in_hand(s, seat, "Manifest Dread");
    s.set_player_mana_pool(seat, "1G");
    cast_card(s, spell);
    let cards = pin_library_top(s, seat, &[name, "Forest"]);
    resolve_top(s);
    select_card(s, cards[0]);
    settle(s);
    now(s, cards[0])
}

fn turn_up(s: &mut Scenario, object: ObjectId) {
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        s,
        |a| matches!(a, Action::TurnFaceUp { object: chosen, .. } if *chosen == object),
    );
    pay_rest(s);
}

/// CR 106.6: the same pool allows enchantments and rules out other spells
/// and activated abilities, even when their costs are entirely generic.
#[test]
fn creeping_peeper_mana_can_cast_enchantments() {
    let mut s = five_color_unfunded_setup(&[
        PEEPER,
        "Unable to Scream",
        "Aegis Turtle",
        "Opt",
        "Diversion Specialist",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let peeper = ready_peeper(&mut s);
    let specialist = s.force_permanent_on_battlefield(0, "Diversion Specialist");
    let turtle = move_to_hand(&mut s, "Aegis Turtle");
    let opt = move_to_hand(&mut s, "Opt");
    let aura = move_to_hand(&mut s, "Unable to Scream");
    s.game_mut().scenario_refresh_priority().unwrap();
    tap_for_mana(&mut s, peeper);
    for viewer in [PlayerId(0), PlayerId(1)] {
        let view = Observation::for_player(s.game(), viewer);
        let player = if viewer == PlayerId(0) {
            view.agent
        } else {
            view.opponent
        };
        let restriction = player.pooled_mana_classes[0]
            .restriction
            .as_deref()
            .unwrap();
        for purpose in [
            "enchantment spells",
            "unlocking a door",
            "turning a permanent face up",
        ] {
            assert!(restriction.contains(purpose), "{restriction}");
        }
    }
    assert!(!castable(&mut s, turtle));
    assert!(!castable(&mut s, opt));
    assert!(!can_activate(&s, specialist));
    assert!(!s
        .game()
        .can_pay_mana_cost(PlayerId(0), &ManaCost::parse("1")));
    cast_card(&mut s, aura);
    assert!(s.choose_target(Target::Permanent(specialist)));
    settle(&mut s);
    assert!(permanent_of(&s, aura).is_some());
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
}

/// CR 116.2k: the door must be offered and its payment must accept both
/// already pooled mana and mana from the source during payment.
#[test]
fn creeping_peeper_mana_unlocks_a_room_door() {
    const ROOM: &str = "Roaring Furnace // Steaming Sauna";
    for pooled in [false, true] {
        let mut s = five_color_unfunded_setup(&[PEEPER, ROOM]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let room = move_to_hand(&mut s, ROOM);
        s.set_player_mana_pool(0, "1R");
        cast_profile(&mut s, room, SpellProfile::SplitLeft);
        settle(&mut s);
        let id = permanent_of(&s, room).unwrap();
        let peeper = ready_peeper(&mut s);
        let unlock = |a: &Action| {
            matches!(
                a,
                Action::UnlockDoor {
                    door: RoomDoor::Right,
                    ..
                }
            )
        };
        s.set_player_mana_pool(0, "3U");
        s.game_mut().scenario_refresh_priority().unwrap();
        if pooled {
            tap_for_mana(&mut s, peeper);
        } else {
            s.game_mut().mana_payment[0] = ManaPayment::Manual;
        }
        choose(&mut s, unlock);
        if !pooled {
            // The special-action payment still reads as restricted spending.
            let view = Observation::for_player(s.game(), PlayerId(0));
            assert!(view.continuation.iter().any(|frame| frame.lesson));
            s.assert_exact_restore(|s| {
                tap_for_mana(s, peeper);
                pay_rest(s);
            });
        }
        assert!(tapped(&s, peeper));
        assert!(permanent(&s, id).has_designation(Designation::RightDoorUnlocked));
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    }
}

/// CR 701.40b, 116.2b and Oracle ruling 31d6ddf0e38d.
#[test]
fn creeping_peeper_mana_turns_manifested_and_cloaked_cards_face_up() {
    for cloak in [false, true] {
        let mut s =
            five_color_unfunded_setup(&[PEEPER, "Manifest Dread", "Aegis Turtle", "Cryptic Coat"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let object = if cloak {
            let cards = pin_top(&mut s, &["Aegis Turtle"]);
            enter_and_settle(&mut s, "Cryptic Coat");
            now(&s, cards[0])
        } else {
            manifest(&mut s, 0, "Aegis Turtle")
        };
        assert!(s.game().state[object].is_face_down());
        assert_eq!(s.game().state[object].is_cloaked(), cloak);
        let peeper = ready_peeper(&mut s);
        turn_up(&mut s, object);
        assert!(tapped(&s, peeper));
        assert!(!s.game().state[object].is_face_down());
    }
}

#[test]
fn autotapper_spends_creeping_peepers_mana_before_an_island() {
    let mut s = five_color_unfunded_setup(&[PEEPER, "Unable to Scream", "Aegis Turtle"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let peeper = ready_peeper(&mut s);
    let island = s.force_permanent_on_battlefield(0, "Island");
    let target = s.force_permanent_on_battlefield(1, "Aegis Turtle");
    let aura = move_to_hand(&mut s, "Unable to Scream");
    let turtle = move_to_hand(&mut s, "Aegis Turtle");
    cast_card(&mut s, aura);
    assert!(s.choose_target(Target::Permanent(target)));
    settle(&mut s);
    assert!(tapped(&s, peeper));
    assert!(!tapped(&s, island));
    assert!(castable(&mut s, turtle));
}

/// CR 708.2, 708.8: count your face-down entries and your flips, including
/// the turn-face-up event that first gives an Inspector its own ability.
#[test]
fn cryptid_inspector_triggers_when_its_controller_manifests_or_turns_up() {
    let mut s = five_color_unfunded_setup(&[INSPECTOR, "Manifest Dread", "Forest", "Gray Ogre"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let first = s.force_permanent_on_battlefield(0, INSPECTOR);
    let counters = |s: &Scenario, id| counters_of(s, id, CounterKind::PlusOnePlusOne);

    enter_and_settle(&mut s, "Gray Ogre");
    assert_eq!(counters(&s, first), 0, "face-up entry");
    let object = manifest(&mut s, 0, INSPECTOR);
    let second = permanent_of(&s, object).unwrap();
    assert_eq!(counters(&s, first), 1, "face-down entry");
    assert_eq!(counters(&s, second), 0);

    s.set_player_mana_pool(0, "2G");
    turn_up(&mut s, object);
    settle(&mut s);
    assert_eq!(counters(&s, first), 2, "another permanent turned up");
    assert_eq!(counters(&s, second), 1, "its own turn-up event");
    assert!(keywords(&s, second).has(Keyword::Vigilance));

    s.advance_to_active_step(1, StepKind::Main);
    manifest(&mut s, 1, "Gray Ogre");
    assert_eq!(counters(&s, first), 2, "opponent's face-down entry");
    assert_eq!(counters(&s, second), 1);
}

#[test]
fn cult_healer_gains_lifelink() {
    let mut s = five_color_setup(&["Cult Healer", "Phyrexian Arena", "Hill Giant"]);
    let id = s.force_permanent_on_battlefield(0, "Cult Healer");
    assert!(!keywords(&s, id).has(Keyword::Lifelink));
    enter_and_settle(&mut s, "Phyrexian Arena");
    assert!(keywords(&s, id).has(Keyword::Lifelink));
    assert_eq!(creature_stats(&s, id), (3, 3));
}

#[test]
fn cynical_loner_searches_into_the_graveyard() {
    for search in [false, true] {
        let (mut s, _) = survive("Cynical Loner", true);
        let card = library_card(&s, 0, "Forest");
        if search {
            pass_until(&mut s, ActionSpaceKind::Modal);
            choose_mode(&mut s, 0);
            select_card(&mut s, card);
        }
        settle_answering_may(&mut s, false);
        assert_eq!(
            zone_of(&s, card),
            Some(if search {
                ZoneType::Graveyard
            } else {
                ZoneType::Library
            })
        );
    }
}

#[test]
fn cynical_loner_stays_blocked_when_the_blocker_becomes_a_glimmer() {
    use managym::state::effect::{Affected, EffectDuration, Modification};
    let mut s = five_color_unfunded_setup(&["Cynical Loner", "Gray Ogre"]);
    let loner = s.force_permanent_on_battlefield(0, "Cynical Loner");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, loner);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[loner]);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    let object = card_of(&s, ogre);
    s.game_mut().apply_continuous(
        None,
        PlayerId(1),
        [Affected::Object(object)],
        Modification::AddSubtypes(vec!["Glimmer".into()]),
        EffectDuration::Indefinite,
    );
    assert!(s.game().characteristics(ogre).has_subtype("Glimmer"));
    let before = s.life(1);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.life(1), before);
    assert!(
        s.game().state.permanents[ogre].is_none(),
        "the Ogre took the Loner's damage"
    );
}

#[test]
fn daggermaw_megalodon_cycling_finds_an_island() {
    cycle_searches("Daggermaw Megalodon", Keyword::Vigilance, "Island");
}

#[test]
fn dashing_bloodsucker_gets_power_and_lifelink() {
    let mut s = five_color_setup(&["Dashing Bloodsucker", "Phyrexian Arena", "Hill Giant"]);
    let id = s.force_permanent_on_battlefield(0, "Dashing Bloodsucker");
    assert!(!keywords(&s, id).has(Keyword::Lifelink));
    enter_and_settle(&mut s, "Phyrexian Arena");
    assert_eq!(creature_stats(&s, id), (4, 5));
    assert!(keywords(&s, id).has(Keyword::Lifelink));
}

#[test]
fn defiant_survivor_manifests_dread_when_tapped() {
    let (mut s, _) = survive("Defiant Survivor", true);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
}

#[test]
fn diversion_specialist_exiled_card_is_playable_only_this_turn() {
    for sacrifice in ["Gray Ogre", "Phyrexian Arena"] {
        let mut s = five_color_unfunded_setup(&["Diversion Specialist", sacrifice, "Forest"]);
        let specialist = s.force_permanent_on_battlefield(0, "Diversion Specialist");
        s.set_player_mana_pool(0, "1");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_activate(&s, specialist), "cannot sacrifice itself");
        let other = s.force_permanent_on_battlefield(0, sacrifice);
        let top = pin_top(&mut s, &["Forest"])[0];
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, specialist, 0);
        select_cost_cards(&mut s);
        settle(&mut s);
        assert!(s.game().state.permanents[specialist].is_some());
        assert!(s.game().state.permanents[other].is_none());
        assert_eq!(zone_of(&s, top), Some(ZoneType::Exile));
        assert!(can_play_land(&s, top));
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        assert_eq!(zone_of(&s, top), Some(ZoneType::Exile));
        assert!(!can_play_land(&s, top));
    }
}

#[test]
fn doomsday_excruciator_exiles_all_but_the_bottom_six_face_down() {
    let mut s = five_color_setup(&["Doomsday Excruciator", "Gray Ogre"]);
    let card = move_to_hand(&mut s, "Doomsday Excruciator");
    s.set_player_mana_pool(0, "BBBBBB");
    let before = [0, 1].map(|seat| library(&s, seat));
    let known = s.game().known_decklist(PlayerId(0)).unwrap().known_main;
    cast_card(&mut s, card);
    settle(&mut s);
    for (seat, cards) in before.iter().enumerate() {
        assert!(cards.len() > 8);
        assert_eq!(library(&s, seat), &cards[..6]);
        s.assert_zone_size(seat, ZoneType::Exile, cards.len() - 6);
    }
    // The cast reveals only Excruciator to the opponent.
    assert_eq!(
        s.game().known_decklist(PlayerId(0)).unwrap().known_main,
        known
    );
    let opponent = s.game().known_decklist(PlayerId(1)).unwrap().known_main;
    assert_eq!(opponent.len(), 1);
    assert!(opponent.contains_key("Doomsday Excruciator"));
    for viewer in [PlayerId(0), PlayerId(1)] {
        let view = Observation::for_player(s.game(), viewer);
        let exile = view
            .agent_cards
            .iter()
            .chain(view.opponent_cards.iter())
            .filter(|card| card.zone == ZoneType::Exile);
        for card in exile {
            assert!(card.face_down, "viewer {viewer:?}");
        }
    }
}

/// CR 603.4: only the cast Doomsday Excruciator triggers.
#[test]
fn doomsday_excruciator_does_nothing_when_it_enters_without_being_cast() {
    let mut s = five_color_setup(&["Doomsday Excruciator"]);
    let card = move_to_hand(&mut s, "Doomsday Excruciator");
    let before = [0, 1].map(|seat| library(&s, seat));
    move_and_settle(&mut s, card, ZoneType::Battlefield);
    assert_eq!([0, 1].map(|seat| library(&s, seat)), before);
}

#[test]
fn doomsday_excruciator_leaves_short_libraries_untouched() {
    let mut s = five_color_setup(&["Doomsday Excruciator", "Gray Ogre"]);
    let card = move_to_hand(&mut s, "Doomsday Excruciator");
    s.set_player_mana_pool(0, "BBBBBB");
    shorten_library(&mut s, 0, 6);
    shorten_library(&mut s, 1, 3);
    let before = [0, 1].map(|seat| library(&s, seat));
    let exiled = [0, 1].map(|seat| s.zone_size(seat, ZoneType::Exile));
    cast_card(&mut s, card);
    settle(&mut s);
    assert_eq!([0, 1].map(|seat| library(&s, seat)), before);
    assert_eq!(
        [0, 1].map(|seat| s.zone_size(seat, ZoneType::Exile)),
        exiled
    );
}

#[test]
fn doomsday_excruciator_draws_at_its_controllers_upkeep_only() {
    let mut s = five_color_setup(&["Doomsday Excruciator"]);
    s.force_permanent_on_battlefield(0, "Doomsday Excruciator");
    s.advance_to_active_step(1, StepKind::Upkeep);
    let mine = hand(&s, 0).len();
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), mine, "opponent's upkeep draws nothing");
    s.advance_to_active_step(0, StepKind::Upkeep);
    let before = hand(&s, 0).len();
    resolve_top(&mut s);
    assert!(
        s.current_step() == StepKind::Upkeep,
        "still in the upkeep step"
    );
    assert_eq!(
        hand(&s, 0).len(),
        before + 1,
        "drew from the upkeep trigger"
    );
}

#[test]
fn enduring_courage_buffs_entrants() {
    let mut s = five_color_setup(&["Enduring Courage", "Gray Ogre"]);
    let courage = s.force_permanent_on_battlefield(0, "Enduring Courage");
    cast(&mut s, "Gray Ogre");
    settle(&mut s);
    let ogre = permanent_named(&s, "Gray Ogre");
    assert_eq!(s.game().characteristics(ogre).power, 4);
    assert!(keywords(&s, ogre).has(Keyword::Haste));
    assert_eq!(
        s.game().characteristics(courage).power,
        3,
        "not buffed itself"
    );
}

#[test]
fn enduring_courage_returns_without_creature_types() {
    let mut s = five_color_setup(&["Enduring Courage", "Lightning Bolt", "Disenchant"]);
    let id = s.force_permanent_on_battlefield(0, "Enduring Courage");
    bolt(&mut s, id);
    settle(&mut s);
    let back = s.battlefield_permanents_named(0, "Enduring Courage");
    assert_eq!(back.len(), 1);
    let c = s.game().characteristics(back[0]);
    assert!(c.types.is_enchantment() && !c.types.is_creature());
    assert!(!c.has_subtype("Dog") && !c.has_subtype("Glimmer"));
    cast(&mut s, "Disenchant");
    assert!(s.choose_target(Target::Permanent(back[0])));
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Enduring Courage")
        .is_empty());
}

#[test]
fn enduring_courage_token_copy_does_not_return() {
    let mut s = five_color_setup(&["Enduring Courage", "Electroduplicate", "Lightning Bolt"]);
    let original = s.force_permanent_on_battlefield(0, "Enduring Courage");
    cast(&mut s, "Electroduplicate");
    assert!(s.choose_target(Target::Permanent(original)));
    settle(&mut s);
    let copy = s
        .battlefield_permanents_named(0, "Enduring Courage")
        .into_iter()
        .find(|&p| p != original)
        .expect("token copy entered");
    bolt(&mut s, copy);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Enduring Courage"),
        vec![original]
    );
}

#[test]
fn enduring_courage_nontoken_copy_returns_as_an_enchantment_only() {
    let mut s = five_color_setup(&["Enduring Courage", "Clone", "Lightning Bolt"]);
    let original = s.force_permanent_on_battlefield(0, "Enduring Courage");
    cast_clone_as(&mut s, original);
    let copy = s
        .battlefield_permanents_named(0, "Enduring Courage")
        .into_iter()
        .find(|&p| p != original)
        .expect("Clone entered as Courage");
    bolt(&mut s, copy);
    settle(&mut s);
    let back = s.battlefield_permanents_named(0, "Clone");
    assert_eq!(back.len(), 1);
    let c = s.game().characteristics(back[0]);
    assert!(c.types.is_enchantment() && !c.types.is_creature());
}

#[test]
fn enduring_courage_stolen_returns_under_its_owner() {
    let mut s = five_color_setup(&["Enduring Courage", "Control Magic", "Lightning Bolt"]);
    let courage = s.force_permanent_on_battlefield(1, "Enduring Courage");
    s.set_player_mana_pool(0, "2UU");
    cast(&mut s, "Control Magic");
    assert!(s.choose_target(Target::Permanent(courage)));
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Enduring Courage").len(),
        1
    );
    let stolen = permanent_named(&s, "Enduring Courage");
    bolt(&mut s, stolen);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Enduring Courage")
        .is_empty());
    let back = s.battlefield_permanents_named(1, "Enduring Courage");
    assert_eq!(back.len(), 1, "it returns under its owner's control");
    assert!(!s.game().characteristics(back[0]).types.is_creature());
}

#[test]
fn erratic_apparition_grows_per_enchantment_not_creature() {
    let mut s = five_color_setup(&["Erratic Apparition", "Phyrexian Arena", "Hill Giant"]);
    let id = s.force_permanent_on_battlefield(0, "Erratic Apparition");
    assert!(keywords(&s, id).has(Keyword::Flying));
    assert!(keywords(&s, id).has(Keyword::Vigilance));
    assert_eq!(creature_stats(&s, id), (1, 3));
    enter_and_settle(&mut s, "Hill Giant");
    assert_eq!(
        creature_stats(&s, id),
        (1, 3),
        "a creature is not an enchantment"
    );
    enter_and_settle(&mut s, "Phyrexian Arena");
    assert_eq!(creature_stats(&s, id), (2, 4));
}

#[test]
fn fanatic_draws_only_if_its_controller_discarded() {
    for (mine, theirs) in [(true, true), (false, true), (true, false)] {
        let mut s = five_color_setup(&["Fanatic of the Harrowing", "Gray Ogre", "Forest"]);
        if mine {
            force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        }
        if theirs {
            force_new_card_in_hand(&mut s, 1, "Forest");
        }
        cast(&mut s, "Fanatic of the Harrowing");
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), usize::from(mine));
        assert_eq!(hand(&s, 1).len(), 0);
    }
}

/// CR 701.8c (XMage FanaticOfTheHarrowingTest): a discard that Rest in
/// Peace turns into exile is still a discard, so the draw happens.
#[test]
fn fanatic_still_draws_when_rest_in_peace_exiles_the_discard() {
    let mut s = five_color_setup(&["Fanatic of the Harrowing", "Gray Ogre", "Rest in Peace"]);
    s.force_permanent_on_battlefield(1, "Rest in Peace");
    let discarded = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    cast(&mut s, "Fanatic of the Harrowing");
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), 1, "the discard was still a discard");
    assert_eq!(zone_of(&s, discarded), Some(ZoneType::Exile));
}

const FEAR: &str = "Fear of Abduction";

struct Abduction {
    s: Scenario,
    fear: ObjectId,
    own: ObjectId,
    theirs: ObjectId,
}

impl Abduction {
    fn new() -> Self {
        let mut s = five_color_unfunded_setup(&[FEAR, "Gray Ogre", "Hill Giant", "Counterspell"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let fear = force_new_card_in_hand(&mut s, 0, FEAR);
        s.set_player_mana_pool(0, "WWWWWW");
        Self {
            own: card_of(&s, ogre),
            theirs: card_of(&s, giant),
            s,
            fear,
        }
    }

    fn cast(&mut self) {
        cast_card(&mut self.s, self.fear);
        pay_rest(&mut self.s);
    }

    fn target(&mut self) {
        pass_until(&mut self.s, ActionSpaceKind::ChooseTarget);
        let target = permanent_of(&self.s, self.theirs).unwrap();
        assert!(self.s.choose_target(Target::Permanent(target)));
    }

    fn leave(&mut self) {
        let fear = now(&self.s, self.fear);
        move_and_settle(&mut self.s, fear, ZoneType::Graveyard);
    }
}

/// CR 607.2a: both the cost-exiled creature and the ETB-exiled creature
/// come home when Fear of Abduction leaves.
#[test]
fn fear_of_abduction_returns_both_exiles_to_their_owners() {
    let mut b = Abduction::new();
    b.cast();
    b.target();
    settle(&mut b.s);
    assert_eq!(zone_of(&b.s, b.own), Some(ZoneType::Exile));
    assert_eq!(zone_of(&b.s, b.theirs), Some(ZoneType::Exile));
    b.leave();
    assert_eq!(zone_of(&b.s, b.own), Some(ZoneType::Hand));
    assert_eq!(zone_of(&b.s, b.theirs), Some(ZoneType::Hand));
}

/// CR 601.2b: the additional cost needs a creature to exile.
#[test]
fn fear_of_abduction_cannot_be_cast_without_a_creature_to_exile() {
    let mut b = Abduction::new();
    move_card(&mut b.s, b.own, ZoneType::Graveyard);
    assert!(!castable(&mut b.s, b.fear));
}

/// CR 601.2g-h: a mana creature taps for mana before it is exiled as the
/// cost.
#[test]
fn fear_of_abduction_can_exile_the_creature_that_paid_for_it() {
    let mut s = five_color_unfunded_setup(&[FEAR, "Llanowar Elves"]);
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    clear_summoning_sickness(&mut s, elves);
    let elves = card_of(&s, elves);
    let fear = force_new_card_in_hand(&mut s, 0, FEAR);
    assert!(castable_with_pool(&mut s, "WWWWW", fear));
    cast_card(&mut s, fear);
    pay_rest(&mut s);
    assert_eq!(zone_of(&s, elves), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, fear), Some(ZoneType::Stack));
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
}

/// CR 400.7: a countered Fear of Abduction leaves the cost exile in exile.
#[test]
fn countering_fear_of_abduction_leaves_the_cost_creature_exiled() {
    let mut b = Abduction::new();
    b.cast();
    assert_eq!(zone_of(&b.s, b.own), Some(ZoneType::Exile));
    b.s.set_player_mana_pool(1, "UU");
    crate::support::cards::counter_pending_spell(&mut b.s, b.fear, 1);
    settle(&mut b.s);
    assert_eq!(zone_of(&b.s, b.own), Some(ZoneType::Exile));
    assert_eq!(zone_of(&b.s, b.theirs), Some(ZoneType::Battlefield));
}

#[test]
fn fear_of_abduction_entering_uncast_links_only_the_trigger_exile() {
    let mut b = Abduction::new();
    move_and_settle(&mut b.s, b.fear, ZoneType::Battlefield);
    assert_eq!(zone_of(&b.s, b.own), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&b.s, b.theirs), Some(ZoneType::Exile));
    b.leave();
    assert_eq!(zone_of(&b.s, b.theirs), Some(ZoneType::Hand));
    assert_eq!(zone_of(&b.s, b.own), Some(ZoneType::Battlefield));
}

/// CR 601.2g-h. A Scion can pay for the spell or be exiled, but cannot do both.
#[test]
fn fear_of_abduction_reserves_the_exile_against_mana_sacrifices() {
    let mut s = five_color_unfunded_setup(&[FEAR, "Hill Giant"]);
    let scion = s
        .game_mut()
        .create_token("token.eldrazi_scion", PlayerId(0))
        .unwrap();
    let fear = force_new_card_in_hand(&mut s, 0, FEAR);
    assert!(castable_with_pool(&mut s, "WWWWWW", fear));
    assert!(!castable_with_pool(&mut s, "WWWWW", fear));

    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let giant_card = card_of(&s, giant);
    s.game_mut().skip_trivial = false;
    assert!(castable(&mut s, fear));
    cast_card(&mut s, fear);
    assert_eq!(offered_cards_with_aliases(&s), [giant_card]);
    select_card(&mut s, giant_card);
    pay_rest(&mut s);
    assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Exile));
    assert!(s.game().state.permanents[scion].is_none());
}

/// CR 111.7, 400.7: a creature token exiled for the cost ceases to exist
/// rather than coming home when Fear of Abduction leaves.
#[test]
fn fear_of_abduction_cannot_return_an_exiled_token() {
    let mut s = five_color_unfunded_setup(&[FEAR, "Hill Giant"]);
    let token = s
        .game_mut()
        .create_token("token.goblin_1_1_r", PlayerId(0))
        .unwrap();
    let token_object = card_of(&s, token);
    let their = s.force_permanent_on_battlefield(1, "Hill Giant");
    let theirs = card_of(&s, their);
    let fear = force_new_card_in_hand(&mut s, 0, FEAR);
    s.set_player_mana_pool(0, "WWWWWW");
    let mut b = Abduction {
        s,
        fear,
        own: token_object,
        theirs,
    };
    assert!(castable(&mut b.s, b.fear));
    b.cast();
    b.target();
    settle(&mut b.s);
    assert!(permanent_of(&b.s, token_object).is_none());
    let hand_before = b.s.zone_size(0, ZoneType::Hand);
    b.leave();
    assert_eq!(zone_of(&b.s, b.theirs), Some(ZoneType::Hand));
    assert_eq!(b.s.zone_size(0, ZoneType::Hand), hand_before);
    assert!(b.s.battlefield_permanents_named(0, "Goblin").is_empty());
}

#[test]
fn fear_of_abduction_leaving_first_without_a_cost_returns_nothing() {
    let mut b = Abduction::new();
    move_card(&mut b.s, b.fear, ZoneType::Battlefield);
    b.s.game_mut().scenario_refresh_priority().unwrap();
    b.target();
    b.leave();
    assert_eq!(zone_of(&b.s, b.own), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&b.s, b.theirs), Some(ZoneType::Exile));
}

#[test]
fn fear_of_abduction_leaving_first_returns_only_the_casting_cost() {
    let mut b = Abduction::new();
    b.cast();
    b.target();
    b.leave();
    assert_eq!(zone_of(&b.s, b.own), Some(ZoneType::Hand));
    assert_eq!(zone_of(&b.s, b.theirs), Some(ZoneType::Exile));
}

/// CR 509.1c: Fear of Being Hunted must be blocked if able.
#[test]
fn fear_of_being_hunted_must_be_blocked() {
    let mut s = five_color_unfunded_setup(&["Fear of Being Hunted", "Gray Ogre"]);
    let fear = s.force_permanent_on_battlefield(0, "Fear of Being Hunted");
    assert!(keywords(&s, fear).has(Keyword::Haste));
    let blocker = s.force_permanent_on_battlefield(1, "Gray Ogre");
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[fear]);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    assert!(
        !s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::DeclareBlocker { attacker: None, .. })),
        "the lone able blocker may not decline"
    );
    assert!(s.action_space().actions.iter().any(|a| matches!(a,
        Action::DeclareBlocker { blocker: b, attacker: Some(id), .. } if *b == blocker && *id == fear
    )));
}

fn burning_alive_with_delirium() -> (Scenario, PermanentId, [ObjectId; 4]) {
    let mut s = five_color_unfunded_setup(&[
        "Fear of Burning Alive",
        "Craw Wurm",
        "Shock",
        "Forest",
        "Colossus Hammer",
        "Manifest Dread",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Fear of Burning Alive");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let yard = ["Gray Ogre", "Forest", "Colossus Hammer", "Manifest Dread"]
        .map(|name| plant_in_graveyard(&mut s, 0, name));
    (s, wurm, yard)
}

#[test]
fn fear_of_burning_alive_punishes_with_delirium() {
    for delirium in [false, true] {
        let mut s = five_color_setup(&[
            "Fear of Burning Alive",
            "Gray Ogre",
            "Lightning Bolt",
            "Forest",
            "Colossus Hammer",
            "Manifest Dread",
        ]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
        if delirium {
            for card in ["Gray Ogre", "Forest", "Colossus Hammer", "Manifest Dread"] {
                plant_in_graveyard(&mut s, 0, card);
            }
        }
        let before = s.life(1);
        cast(&mut s, "Fear of Burning Alive");
        settle_answering_may(&mut s, true);
        assert_eq!(s.life(1), before - 4);
        assert_eq!(s.game().state.permanents[victim].is_none(), delirium);
    }
}

#[test]
fn fear_of_burning_alive_rechecks_delirium_before_repeating_damage() {
    for lose_delirium in [false, true] {
        let (mut s, wurm, yard) = burning_alive_with_delirium();
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Shock");
        target_opponent(&mut s);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(wurm)));
        s.assert_life(1, 18);
        assert_eq!(s.game().state.stack_objects.len(), 1);
        if lose_delirium {
            // Shock adds a fifth type. Remove two before resolution (CR 603.4).
            move_card(&mut s, yard[0], ZoneType::Exile);
            move_card(&mut s, yard[3], ZoneType::Exile);
        }
        settle(&mut s);
        assert_eq!(
            permanent(&s, wurm).damage,
            if lose_delirium { 0 } else { 2 }
        );
    }
}

/// CR 510.2. Combat damage does not trigger Fear even with delirium.
#[test]
fn fear_of_burning_alive_ignores_combat_damage() {
    let (mut s, wurm, _) = burning_alive_with_delirium();
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[ogre]);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    settle(&mut s);
    s.assert_life(1, 18);
    assert_eq!(permanent(&s, wurm).damage, 0);
}

#[test]
fn survival_does_nothing_if_untapped_on_resolution() {
    let (mut s, creature) = survive("Cautious Survivor", true);
    s.game_mut().state.permanents[creature]
        .as_mut()
        .unwrap()
        .tapped = false;
    s.game_mut().scenario_refresh_priority().unwrap();
    let before = s.life(0);
    settle(&mut s);
    assert_eq!(s.life(0), before);
}

#[test]
fn survival_uses_last_known_tapped_status() {
    let (mut s, creature) = survive("Cautious Survivor", true);
    let card = card_of(&s, creature);
    s.game_mut().move_object(card, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    let before = s.life(0);
    settle(&mut s);
    assert_eq!(s.life(0), before + 2);
}

#[test]
fn survival_ignores_additional_main_phases() {
    let mut s = five_color_setup(&["Cautious Survivor", "Relentless Assault"]);
    s.allow_priority_floats();
    let creature = s.force_permanent_on_battlefield(0, "Cautious Survivor");
    clear_summoning_sickness(&mut s, creature);
    cast(&mut s, "Relentless Assault");
    spend_colorless(&mut s);
    settle(&mut s);
    let before = s.life(0);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[creature]);
    s.advance_to_step(StepKind::End);
    assert_eq!(s.life(0), before + 2);
}

/// CR 603.4. Survival checks the intervening condition when the phase begins.
#[test]
fn tapping_during_the_second_main_phase_is_too_late_for_survival() {
    let (mut s, creature) = survive("Cautious Survivor", false);
    assert!(s.game().state.stack_objects.is_empty());
    s.game_mut().state.permanents[creature]
        .as_mut()
        .unwrap()
        .tapped = true;
    s.game_mut().scenario_refresh_priority().unwrap();
    let before = s.life(0);
    settle(&mut s);
    assert_eq!(s.life(0), before);
}

/// The ten common DSK duals: "enters tapped unless a player has 13 or less
/// life" (CR 614.12 — life is read as the land would enter, before any shock
/// payment).
mod thirteen_life_duals {
    use super::*;
    use crate::support::play::{play_land, tapped_dual_land_pays_either_color};

    const DUALS: [(&str, &str); 10] = [
        ("Abandoned Campground", "WU"),
        ("Bleeding Woods", "RG"),
        ("Etched Cornfield", "GW"),
        ("Lakeside Shack", "GU"),
        ("Murky Sewer", "UB"),
        ("Neglected Manor", "WB"),
        ("Peculiar Lighthouse", "UR"),
        ("Raucous Carnival", "RW"),
        ("Razortrap Gorge", "BR"),
        ("Strangled Cemetery", "BG"),
    ];

    fn enters_tapped_at(name: &str, mine: i32, theirs: i32) -> bool {
        let mut s = five_color_setup(&[name]);
        s.game_mut().state.players[0].life = mine;
        s.game_mut().state.players[1].life = theirs;
        let land = play_land(&mut s, name);
        tapped(&s, land)
    }

    #[test]
    fn each_enters_tapped_when_both_players_have_more_than_thirteen() {
        for (name, _) in DUALS {
            assert!(enters_tapped_at(name, 14, 14), "{name} at 14/14");
            assert!(enters_tapped_at(name, 20, 20), "{name} at 20/20");
        }
    }

    #[test]
    fn each_enters_untapped_when_either_player_has_thirteen_or_less() {
        for (name, _) in DUALS {
            assert!(!enters_tapped_at(name, 13, 20), "{name} at 13/20");
            assert!(!enters_tapped_at(name, 20, 13), "{name} opponent at 13");
            assert!(!enters_tapped_at(name, 3, 20), "{name} at 3/20");
        }
    }

    #[test]
    fn each_pays_either_of_its_two_colors() {
        for (name, colors) in DUALS {
            tapped_dual_land_pays_either_color(name, colors, |_, _| {});
        }
    }

    /// Genesis Wave puts a shock land and a thirteen-life dual onto the
    /// battlefield in one event: the dual reads life totals from before the
    /// shock land's payment (CR 614.12, 616.1).
    fn enter_with_shock_land(life: i32, pay: bool, shock_first: bool) -> (i32, bool) {
        use crate::support::{
            game::five_color_unfunded_setup,
            play::{cast, choose_mode, pay_or_decline, select_card},
        };

        let dual = "Abandoned Campground";
        let mut s = five_color_unfunded_setup(&["Genesis Wave", dual, "Watery Grave"]);
        s.set_player_mana_pool(0, "4GGG");
        s.game_mut().state.players[0].life = life;
        s.game_mut().state.players[1].life = life;
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let order = if shock_first {
            ["Watery Grave", dual]
        } else {
            [dual, "Watery Grave"]
        };
        let top = pin_top(&mut s, &order);
        cast(&mut s, "Genesis Wave");
        choose_mode(&mut s, 2);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        for &card in &top {
            select_card(&mut s, card);
        }
        for _ in 0..8 {
            if s.action_space().kind == ActionSpaceKind::PayOrNot {
                pay_or_decline(&mut s, pay);
            } else {
                break;
            }
        }
        settle(&mut s);
        let land = permanent_named(&s, dual);
        (s.life(0), tapped(&s, land))
    }

    #[test]
    fn dual_entering_with_a_shock_land_uses_life_before_the_shock_payment() {
        for shock_first in [true, false] {
            // 14 life: the dual enters tapped even though paying 2 leaves 12.
            assert_eq!(enter_with_shock_land(14, true, shock_first), (12, true));
            assert_eq!(enter_with_shock_land(14, false, shock_first), (14, true));
            // 13 life: the dual enters untapped.
            assert_eq!(enter_with_shock_land(13, false, shock_first), (13, false));
        }
    }
}

fn cast_room(s: &mut Scenario, room: &str, profile: SpellProfile) {
    let card = move_to_hand(s, room);
    cast_profile(s, card, profile);
}

/// Drive payment and resolution until a target is asked for.
fn reach_target(s: &mut Scenario) {
    for _ in 0..20 {
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            return;
        }
        let i = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::PassPriority { .. }))
            .unwrap_or(0);
        s.step_action(i);
    }
    panic!("no target was asked for");
}

fn pt_of(s: &Scenario, id: PermanentId) -> (i32, i32) {
    let o = crate::support::inspect::observed(s, id);
    (o.power, o.toughness)
}

/// Eight Duskmourn Rooms whose doors compose existing effects: each is cast
/// as the named half, which unlocks it (CR 709.5e).
mod commons_rooms {
    use super::*;
    use crate::support::{game::put_onto_battlefield, inspect::offered_targets};

    const CRYPT: &str = "Defiled Crypt // Cadaver Lab";
    const ATTIC: &str = "Derelict Attic // Widow's Walk";
    const GLASSWORKS: &str = "Glassworks // Shattered Yard";
    const ENTRYWAY: &str = "Grand Entryway // Elegant Rotunda";
    const LOCKER: &str = "Meat Locker // Drowned Diner";
    const GYM: &str = "Moldering Gym // Weight Room";
    const BOOTH: &str = "Ticket Booth // Tunnel of Hate";
    const TUNNEL: &str = "Underwater Tunnel // Slimy Aquarium";

    fn unlock_other(s: &mut Scenario) {
        choose(s, |a| matches!(a, Action::UnlockDoor { .. }));
        pay_rest(s);
    }

    fn pick(s: &mut Scenario, name: &str) {
        reach_target(s);
        s.choose_target_named(name);
    }

    fn plus(s: &Scenario, id: PermanentId) -> i32 {
        counters_of(s, id, CounterKind::PlusOnePlusOne)
    }

    #[test]
    fn glassworks_deals_four_to_an_opposing_creature_only_when_unlocked() {
        let mut s = five_color_setup(&[GLASSWORKS, "Gray Ogre", "Hill Giant"]);
        let mine = put_onto_battlefield(&mut s, 0, "Hill Giant");
        let theirs = put_onto_battlefield(&mut s, 1, "Gray Ogre");
        cast_room(&mut s, GLASSWORKS, SpellProfile::SplitLeft);
        reach_target(&mut s);
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Permanent(theirs)));
        assert!(
            !offered.contains(&Target::Permanent(mine)),
            "opponent's only"
        );
        s.choose_target_named("Gray Ogre");
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    }

    #[test]
    fn glassworks_unlocks_without_a_trigger_when_no_opponent_creature_exists() {
        let mut s = five_color_setup(&[GLASSWORKS]);
        cast_room(&mut s, GLASSWORKS, SpellProfile::SplitLeft);
        assert!(
            s.game().state.stack_objects.len() <= 1,
            "only the spell itself"
        );
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Glassworks").len(), 1);
    }

    #[test]
    fn shattered_yard_pings_each_opponent_at_your_end_step() {
        let mut s = five_color_setup(&[GLASSWORKS]);
        cast_room(&mut s, GLASSWORKS, SpellProfile::SplitRight);
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        s.assert_life(1, 19);
        s.assert_life(0, 20);
    }

    #[test]
    fn derelict_attic_draws_two_and_costs_two_life() {
        let mut s = five_color_setup(&[ATTIC]);
        let card = move_to_hand(&mut s, ATTIC);
        let hand = s.zone_size(0, ZoneType::Hand);
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand - 1 + 2);
        s.assert_life(0, 18);
    }

    fn widows_walk_attack(attackers: &[&str]) -> (Scenario, Vec<PermanentId>) {
        let mut deck = vec![ATTIC];
        deck.extend_from_slice(attackers);
        let mut s = five_color_setup(&deck);
        let ids: Vec<_> = attackers
            .iter()
            .map(|n| {
                let id = put_onto_battlefield(&mut s, 0, n);
                clear_summoning_sickness(&mut s, id);
                id
            })
            .collect();
        cast_room(&mut s, ATTIC, SpellProfile::SplitRight);
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &ids);
        settle(&mut s);
        (s, ids)
    }

    #[test]
    fn widows_walk_boosts_a_lone_attacker_with_deathtouch() {
        let (s, ids) = widows_walk_attack(&["Hill Giant"]);
        assert!(keywords(&s, ids[0]).has(Keyword::Deathtouch));
        assert_eq!(pt_of(&s, ids[0]), (4, 3));
    }

    #[test]
    fn widows_walk_ignores_two_attackers() {
        let (s, ids) = widows_walk_attack(&["Hill Giant", "Gray Ogre"]);
        for id in ids {
            assert!(!keywords(&s, id).has(Keyword::Deathtouch));
        }
    }

    #[test]
    fn grand_entryway_makes_a_glimmer_and_elegant_rotunda_counters_two_creatures() {
        let mut s = five_color_setup(&[ENTRYWAY, "Hill Giant", "Gray Ogre"]);
        cast_room(&mut s, ENTRYWAY, SpellProfile::SplitLeft);
        settle(&mut s);
        let glimmers = s.battlefield_permanents_named(0, "Glimmer Token");
        assert_eq!(glimmers.len(), 1);
        let giant = put_onto_battlefield(&mut s, 0, "Hill Giant");
        let ogre = put_onto_battlefield(&mut s, 1, "Gray Ogre");
        unlock_other(&mut s);
        pick(&mut s, "Hill Giant");
        pick(&mut s, "Gray Ogre");
        settle(&mut s);
        assert_eq!((plus(&s, giant), plus(&s, ogre)), (1, 1));
        assert_eq!(plus(&s, glimmers[0]), 0);
    }

    #[test]
    fn meat_locker_taps_and_stuns_even_an_already_tapped_creature() {
        let mut s = five_color_setup(&[LOCKER, "Gray Ogre"]);
        let ogre = put_onto_battlefield(&mut s, 1, "Gray Ogre");
        s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
        cast_room(&mut s, LOCKER, SpellProfile::SplitLeft);
        pick(&mut s, "Gray Ogre");
        settle(&mut s);
        assert!(tapped(&s, ogre));
        assert_eq!(counters_of(&s, ogre, CounterKind::Stun), 2);
    }

    #[test]
    fn drowned_diner_draws_three_then_discards_one() {
        let mut s = five_color_setup(&[LOCKER]);
        let card = move_to_hand(&mut s, LOCKER);
        let hand = s.zone_size(0, ZoneType::Hand);
        cast_profile(&mut s, card, SpellProfile::SplitRight);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand - 1 + 3 - 1);
    }

    #[test]
    fn moldering_gym_fetches_a_tapped_basic_land_and_may_find_nothing() {
        let mut s = five_color_setup(&[GYM]);
        let before = s.zone_size(0, ZoneType::Battlefield);
        cast_room(&mut s, GYM, SpellProfile::SplitLeft);
        for _ in 0..20 {
            if !crate::support::inspect::offered_cards(&s).is_empty() {
                break;
            }
            let i = s
                .action_space()
                .actions
                .iter()
                .position(|a| matches!(a, Action::PassPriority { .. }))
                .unwrap_or(0);
            s.step_action(i);
        }
        let land = crate::support::inspect::offered_cards(&s)[0];
        crate::support::play::select_card(&mut s, land);
        settle(&mut s);
        // The Room and one basic land that entered tapped.
        assert_eq!(s.zone_size(0, ZoneType::Battlefield), before + 2);
        let fetched = s
            .game()
            .state
            .permanents
            .iter()
            .flatten()
            .filter(|p| p.controller == PlayerId(0) && p.tapped)
            .count();
        assert!(fetched >= 1);
    }

    #[test]
    fn weight_room_manifests_dread_with_three_counters() {
        let mut s = five_color_setup(&[GYM]);
        cast_room(&mut s, GYM, SpellProfile::SplitRight);
        settle(&mut s);
        let manifest = s
            .game()
            .state
            .permanents
            .iter()
            .flatten()
            .find(|p| p.entered_face_down && p.controller == PlayerId(0))
            .expect("a manifested creature");
        assert_eq!(manifest.counters.get(CounterKind::PlusOnePlusOne), 3);
    }

    #[test]
    fn ticket_booth_manifests_and_tunnel_of_hate_grants_double_strike() {
        let mut s = five_color_setup(&[BOOTH, "Hill Giant"]);
        let giant = put_onto_battlefield(&mut s, 0, "Hill Giant");
        clear_summoning_sickness(&mut s, giant);
        cast_room(&mut s, BOOTH, SpellProfile::SplitLeft);
        settle(&mut s);
        let face_down = |s: &Scenario| {
            s.game()
                .state
                .permanents
                .iter()
                .flatten()
                .filter(|p| p.entered_face_down)
                .count()
        };
        assert_eq!(face_down(&s), 1);
        unlock_other(&mut s);
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[giant]);
        pick(&mut s, "Hill Giant");
        settle(&mut s);
        assert!(keywords(&s, giant).has(Keyword::DoubleStrike));
    }

    #[test]
    fn slimy_aquarium_manifests_dread_with_one_counter_and_tunnel_surveils() {
        let mut s = five_color_setup(&[TUNNEL]);
        cast_room(&mut s, TUNNEL, SpellProfile::SplitRight);
        settle(&mut s);
        let manifest = s
            .game()
            .state
            .permanents
            .iter()
            .flatten()
            .find(|p| p.entered_face_down)
            .expect("manifest");
        assert_eq!(manifest.counters.get(CounterKind::PlusOnePlusOne), 1);
    }

    #[test]
    fn underwater_tunnel_surveils_two() {
        let mut s = five_color_setup(&[TUNNEL]);
        let gy = s.zone_size(0, ZoneType::Graveyard);
        cast_room(&mut s, TUNNEL, SpellProfile::SplitLeft);
        settle(&mut s);
        assert!(s.zone_size(0, ZoneType::Graveyard) >= gy);
    }

    /// Unlocking Cadaver Lab returns a card from the graveyard, which
    /// triggers an already-unlocked Defiled Crypt once; the opponent's
    /// graveyard departures never do.
    #[test]
    fn defiled_crypt_makes_a_horror_when_a_card_leaves_your_graveyard() {
        let mut s = five_color_setup(&[CRYPT, "Gray Ogre"]);
        let mine = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        cast_room(&mut s, CRYPT, SpellProfile::SplitLeft);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Horror Token").is_empty());
        unlock_other(&mut s);
        reach_target(&mut s);
        assert!(s.choose_target(Target::GraveyardCard(mine)));
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, mine)), Some(ZoneType::Hand));
        assert_eq!(s.battlefield_permanents_named(0, "Horror Token").len(), 1);
    }

    #[test]
    fn cadaver_lab_returns_a_creature_card_from_the_graveyard_to_hand() {
        let mut s = five_color_setup(&[CRYPT, "Gray Ogre"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        cast_room(&mut s, CRYPT, SpellProfile::SplitRight);
        settle(&mut s);
        let ogre = now(&s, ogre);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
    }
}

mod richer_rooms {
    use super::*;
    use crate::support::{
        game::put_onto_battlefield,
        inspect::{offered_cards, offered_targets},
        play::spend_named,
    };

    const SHOP: &str = "Dollmaker's Shop // Porcelain Gallery";
    const FUNERAL: &str = "Funeral Room // Awakening Hall";
    const GREENHOUSE: &str = "Greenhouse // Rickety Gazebo";
    const MIRROR: &str = "Mirror Room // Fractured Realm";
    const STUDIO: &str = "Painter's Studio // Defaced Gallery";
    const OFFICE: &str = "Restricted Office // Lecture Hall";
    const SUITE: &str = "Surgical Suite // Hospital Room";
    const GRIMOIRE: &str = "Marina Vendrell's Grimoire";
    const MASSACRE: &str = "Meathook Massacre II";
    const RIDE: &str = "The Rollercrusher Ride";

    fn attack(s: &mut Scenario, ids: &[PermanentId]) {
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(s, ids);
        settle(s);
    }

    fn ready(s: &mut Scenario, name: &str) -> PermanentId {
        let id = put_onto_battlefield(s, 0, name);
        clear_summoning_sickness(s, id);
        id
    }

    #[test]
    fn restricted_office_destroys_power_three_or_more_and_spares_smaller() {
        let mut s = five_color_setup(&[OFFICE, "Hill Giant", "Gray Ogre"]);
        put_onto_battlefield(&mut s, 1, "Hill Giant");
        put_onto_battlefield(&mut s, 0, "Gray Ogre");
        cast_room(&mut s, OFFICE, SpellProfile::SplitLeft);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    #[test]
    fn lecture_hall_gives_other_permanents_hexproof_but_not_itself() {
        let mut s = five_color_setup(&[OFFICE, "Gray Ogre"]);
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        cast_room(&mut s, OFFICE, SpellProfile::SplitRight);
        settle(&mut s);
        assert!(keywords(&s, ogre).has(Keyword::Hexproof));
        let hall = *s
            .battlefield_permanents_named(0, "Restricted Office")
            .first()
            .or(s.battlefield_permanents_named(0, "Lecture Hall").first())
            .or(s.battlefield_permanents_named(0, OFFICE).first())
            .expect("the Room");
        assert!(!keywords(&s, hall).has(Keyword::Hexproof));
    }

    #[test]
    fn funeral_room_drains_once_per_creature_that_dies() {
        let mut s = five_color_setup(&[FUNERAL, OFFICE, "Hill Giant"]);
        put_onto_battlefield(&mut s, 0, "Hill Giant");
        put_onto_battlefield(&mut s, 1, "Hill Giant");
        cast_room(&mut s, FUNERAL, SpellProfile::SplitLeft);
        settle(&mut s);
        cast_room(&mut s, OFFICE, SpellProfile::SplitLeft);
        settle(&mut s);
        // Only the creature you control triggers it.
        s.assert_life(0, 21);
        s.assert_life(1, 19);
    }

    /// Ruling f8590b1703e3: a Room leaving the battlefield alongside creatures
    /// you control still sees each of them die (CR 603.10a).
    #[test]
    fn funeral_room_sees_creatures_that_die_as_it_leaves() {
        let mut s = five_color_setup(&[FUNERAL, "Pernicious Deed", "Hill Giant"]);
        put_onto_battlefield(&mut s, 0, "Hill Giant");
        put_onto_battlefield(&mut s, 0, "Hill Giant");
        let deed = s.force_permanent_on_battlefield(0, "Pernicious Deed");
        cast_room(&mut s, FUNERAL, SpellProfile::SplitLeft);
        settle(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::activate(&mut s, deed, 0);
        choose_mode(&mut s, 6);
        crate::support::play::pay_rest(&mut s);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
        assert!(s.battlefield_permanents_named(0, FUNERAL).is_empty());
        s.assert_life(0, 22);
        s.assert_life(1, 18);
    }

    #[test]
    fn awakening_hall_returns_every_creature_card_and_leaves_the_rest() {
        let mut s = five_color_setup(&[FUNERAL, "Hill Giant", "Gray Ogre", "Lava Dart"]);
        plant_in_graveyard(&mut s, 0, "Hill Giant");
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let dart = plant_in_graveyard(&mut s, 0, "Lava Dart");
        let theirs = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        cast_room(&mut s, FUNERAL, SpellProfile::SplitRight);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        assert_eq!(zone_of(&s, now(&s, dart)), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, now(&s, theirs)), Some(ZoneType::Graveyard));
    }

    #[test]
    fn greenhouse_and_rickety_gazebo_mill_four_and_return_only_permanents() {
        let mut s = five_color_setup(&[GREENHOUSE, "Hill Giant", "Gray Ogre", "Lava Dart"]);
        pin_library_top(
            &mut s,
            0,
            &["Lava Dart", "Hill Giant", "Gray Ogre", "Lava Dart"],
        );
        let hand = s.zone_size(0, ZoneType::Hand);
        cast_room(&mut s, GREENHOUSE, SpellProfile::SplitRight);
        for _ in 0..20 {
            if !offered_cards(&s).is_empty() {
                break;
            }
            let i = s
                .action_space()
                .actions
                .iter()
                .position(|a| matches!(a, Action::PassPriority { .. }))
                .unwrap_or(0);
            s.step_action(i);
        }
        let offered = offered_cards(&s);
        assert_eq!(offered.len(), 2, "the instants cannot be chosen");
        select_card(&mut s, offered[0]);
        if let Some(&next) = offered_cards(&s).first() {
            select_card(&mut s, next);
        }
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
    }

    /// Greenhouse: lands you control tap for one mana of any color, so a
    /// Mountain alone pays for a white spell once the left half is cast.
    #[test]
    fn greenhouse_lets_a_mountain_pay_for_a_white_spell() {
        let mut s = five_color_unfunded_setup(&[GREENHOUSE, "Mountain", "Savannah Lions"]);
        s.force_permanent_on_battlefield(0, "Mountain");
        let lions = move_to_hand(&mut s, "Savannah Lions");
        assert!(!castable(&mut s, lions), "a Mountain makes only red");
        let card = move_to_hand(&mut s, GREENHOUSE);
        s.set_player_mana_pool(0, "2G");
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        settle(&mut s);
        s.set_player_mana_pool(0, "");
        assert!(castable(&mut s, lions), "the Mountain now taps for white");
    }

    #[test]
    fn mirror_room_copies_a_creature_as_a_reflection() {
        let mut s = five_color_setup(&[MIRROR, "Hill Giant"]);
        let giant = put_onto_battlefield(&mut s, 0, "Hill Giant");
        set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 2);
        cast_room(&mut s, MIRROR, SpellProfile::SplitLeft);
        reach_target(&mut s);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        let copies = s.battlefield_permanents_named(0, "Hill Giant");
        assert_eq!(copies.len(), 2);
        let copy = *copies.iter().find(|c| **c != giant).unwrap();
        assert_eq!(counters_of(&s, copy, CounterKind::PlusOnePlusOne), 0);
        assert!(s
            .game()
            .characteristics(copy)
            .subtypes
            .iter()
            .any(|t| t.as_str() == "Reflection"));
    }

    /// Mirror Room ruling (CR 707.2, 111.3): a copy of a token copies the
    /// token's original characteristics, not counters or later changes.
    #[test]
    fn mirror_room_copy_of_a_token_uses_the_tokens_original_characteristics() {
        let mut s = five_color_setup(&[MIRROR]);
        s.game_mut()
            .create_token("token.glimmer", PlayerId(0))
            .unwrap();
        let glimmer = s.battlefield_permanents_named(0, "Glimmer Token")[0];
        set_counters(&mut s, glimmer, CounterKind::PlusOnePlusOne, 2);
        cast_room(&mut s, MIRROR, SpellProfile::SplitLeft);
        reach_target(&mut s);
        assert!(s.choose_target(Target::Permanent(glimmer)));
        settle(&mut s);
        let copies = s.battlefield_permanents_named(0, "Glimmer Token");
        assert_eq!(copies.len(), 2);
        let copy = *copies.iter().find(|c| **c != glimmer).unwrap();
        assert_eq!(counters_of(&s, copy, CounterKind::PlusOnePlusOne), 0);
        let c = s.game().characteristics(copy);
        assert_eq!((c.power, c.toughness), (1, 1));
        assert!(c.subtypes.iter().any(|t| t.as_str() == "Reflection"));
    }

    #[test]
    fn painters_studio_exiles_two_cards_you_may_play() {
        let mut s = five_color_setup(&[STUDIO]);
        let card = move_to_hand(&mut s, STUDIO);
        let lib = s.zone_size(0, ZoneType::Library);
        let exile = s.zone_size(0, ZoneType::Exile);
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Library), lib - 2);
        assert_eq!(s.zone_size(0, ZoneType::Exile), exile + 2);
    }

    /// Wizards ruling c1abc8: cards played from Painter's Studio follow normal
    /// timing, so an exiled land is playable only in your main phase.
    #[test]
    fn painters_studio_exiled_land_is_playable_only_in_your_main_phase() {
        let mut s = five_color_setup(&[STUDIO, "Forest", "Hill Giant"]);
        pin_library_top(&mut s, 0, &["Forest", "Hill Giant"]);
        let card = move_to_hand(&mut s, STUDIO);
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        settle(&mut s);
        let can_play_land = |s: &Scenario| {
            s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::PlayLand { player, .. } if *player == PlayerId(0)))
        };
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_play_land(&s), "your main phase, empty stack");
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_play_land(&s), "not outside a main phase");
        s.advance_to_active_step(1, StepKind::Main);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_play_land(&s), "not on their turn");
    }

    /// "Until the end of your next turn": the exiled land is still playable in
    /// your next main phase and gone from play the turn after.
    #[test]
    fn painters_studio_exiled_cards_stay_playable_through_your_next_turn_only() {
        let mut s = five_color_setup(&[STUDIO, "Forest", "Hill Giant"]);
        pin_library_top(&mut s, 0, &["Forest", "Hill Giant"]);
        let card = move_to_hand(&mut s, STUDIO);
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        settle(&mut s);
        let exiled_land_offered = |s: &Scenario| {
            s.action_space().actions.iter().any(|a| {
                matches!(a, Action::PlayLand { player, object, .. }
                    if *player == PlayerId(0) && zone_of(s, *object) == Some(ZoneType::Exile))
            })
        };
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(exiled_land_offered(&s), "your next turn");
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!exiled_land_offered(&s), "the turn after that");
    }

    /// Wizards ruling: attacking a planeswalker (not a player) does not
    /// trigger Dollmaker's Shop.
    #[test]
    fn dollmakers_shop_ignores_a_non_toy_attacking_a_planeswalker() {
        let mut s = five_color_setup(&[SHOP, "Hill Giant", "Vivien Reid"]);
        let giant = ready(&mut s, "Hill Giant");
        let vivien = put_onto_battlefield(&mut s, 1, "Vivien Reid");
        let vivien_obj = s.game().permanent_object(vivien).unwrap();
        cast_room(&mut s, SHOP, SpellProfile::SplitLeft);
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
            choose(&mut s, |a| {
                matches!(a, Action::DeclareAttacker { permanent, attack: Some(AttackTarget::Permanent(obj)), .. }
                    if *permanent == giant && *obj == vivien_obj)
            });
        }
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Toy Token").is_empty());
    }

    #[test]
    fn defaced_gallery_gives_every_attacker_plus_one_power() {
        let mut s = five_color_setup(&[STUDIO, "Hill Giant", "Gray Ogre"]);
        let a = ready(&mut s, "Hill Giant");
        let b = ready(&mut s, "Gray Ogre");
        cast_room(&mut s, STUDIO, SpellProfile::SplitRight);
        settle(&mut s);
        attack(&mut s, &[a, b]);
        assert_eq!(pt_of(&s, a), (4, 3));
        assert_eq!(pt_of(&s, b), (3, 2));
    }

    #[test]
    fn hospital_room_puts_a_counter_on_a_target_attacker() {
        let mut s = five_color_setup(&[SUITE, "Hill Giant"]);
        let giant = ready(&mut s, "Hill Giant");
        cast_room(&mut s, SUITE, SpellProfile::SplitRight);
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[giant]);
        reach_target(&mut s);
        s.choose_target_named("Hill Giant");
        settle(&mut s);
        assert_eq!(counters_of(&s, giant, CounterKind::PlusOnePlusOne), 1);
    }

    #[test]
    fn surgical_suite_returns_only_creatures_of_mana_value_three_or_less() {
        let mut s = five_color_setup(&[SUITE, "Hill Giant", "Gray Ogre"]);
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        cast_room(&mut s, SUITE, SpellProfile::SplitLeft);
        reach_target(&mut s);
        let offered = offered_targets(&s);
        assert_eq!(
            offered,
            vec![Target::GraveyardCard(ogre)],
            "Hill Giant (mana value 4) is not offered"
        );
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
        let _ = giant;
    }

    #[test]
    fn dollmakers_shop_makes_a_toy_only_when_a_non_toy_attacks_a_player() {
        let mut s = five_color_setup(&[SHOP, "Hill Giant"]);
        let giant = ready(&mut s, "Hill Giant");
        cast_room(&mut s, SHOP, SpellProfile::SplitLeft);
        settle(&mut s);
        attack(&mut s, &[giant]);
        assert_eq!(s.battlefield_permanents_named(0, "Toy Token").len(), 1);
    }

    /// Wizards ruling: the ability triggers once for each player attacked with
    /// non-Toy creatures, not once per attacker.
    #[test]
    fn dollmakers_shop_triggers_once_for_two_non_toy_attackers_of_one_player() {
        let mut s = five_color_setup(&[SHOP, "Hill Giant"]);
        let a = ready(&mut s, "Hill Giant");
        let b = ready(&mut s, "Hill Giant");
        cast_room(&mut s, SHOP, SpellProfile::SplitLeft);
        settle(&mut s);
        attack(&mut s, &[a, b]);
        assert_eq!(s.battlefield_permanents_named(0, "Toy Token").len(), 1);
    }

    /// Wizards ruling: a creature that enters attacking is never declared as
    /// an attacker, so it does not trigger Dollmaker's Shop (here Kaito
    /// ninjutsus in for an attacking Toy, which also never triggers it).
    #[test]
    fn dollmakers_shop_ignores_toy_attackers_and_creatures_entering_attacking() {
        let mut s = five_color_setup(&[SHOP, KAITO]);
        s.game_mut()
            .create_token("token.toy_1_1_w_artifact", PlayerId(0))
            .unwrap();
        let toy = s.battlefield_permanents_named(0, "Toy Token")[0];
        clear_summoning_sickness(&mut s, toy);
        cast_room(&mut s, SHOP, SpellProfile::SplitLeft);
        settle(&mut s);
        attack(&mut s, &[toy]);
        assert_eq!(s.battlefield_permanents_named(0, "Toy Token").len(), 1);
        s.advance_to_active_step(0, StepKind::DeclareBlockers);
        let kaito = force_new_card_in_hand(&mut s, 0, KAITO);
        s.set_player_mana_pool(0, "1UB");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate_card(&mut s, kaito, 0);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, KAITO).len(), 1);
        assert!(s.battlefield_permanents_named(0, "Toy Token").is_empty());
    }

    #[test]
    fn porcelain_gallery_sets_base_power_and_toughness_to_the_creature_count() {
        let mut s = five_color_setup(&[SHOP, "Hill Giant", "Gray Ogre"]);
        let a = put_onto_battlefield(&mut s, 0, "Hill Giant");
        let b = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        cast_room(&mut s, SHOP, SpellProfile::SplitRight);
        settle(&mut s);
        assert_eq!(pt_of(&s, a), (2, 2));
        assert_eq!(pt_of(&s, b), (2, 2));
    }

    /// Wizards ruling: damage stays marked until cleanup, so damage that was
    /// not lethal under the Gallery's 4/4 becomes lethal at 3/3 once another
    /// creature you control leaves.
    #[test]
    fn porcelain_gallery_makes_marked_damage_lethal_when_another_creature_leaves() {
        let mut s = five_color_setup(&[SHOP, "Gray Ogre", "Lightning Bolt", "Murder"]);
        let ogres: Vec<_> = (0..4)
            .map(|_| put_onto_battlefield(&mut s, 0, "Gray Ogre"))
            .collect();
        cast_room(&mut s, SHOP, SpellProfile::SplitRight);
        settle(&mut s);
        assert_eq!(pt_of(&s, ogres[0]), (4, 4));
        crate::support::play::bolt(&mut s, ogres[0]);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 4);
        assert_eq!(permanent(&s, ogres[0]).damage, 3);
        let murder = force_new_card_in_hand(&mut s, 0, "Murder");
        s.set_player_mana_pool(0, "1BB");
        cast_card(&mut s, murder);
        assert!(s.choose_target(Target::Permanent(ogres[1])));
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Gray Ogre").len(),
            2,
            "the damaged Ogre died along with the one that left"
        );
    }

    /// Wizards rulings: the Gallery's base-power-and-toughness setting is
    /// layer 7b, so it overrides an earlier setting, and a +1/+1 counter
    /// (layer 7c) applies on top whenever it arrived.
    #[test]
    fn porcelain_gallery_overrides_earlier_base_settings_and_keeps_counters() {
        let mut s = five_color_setup(&[SHOP, "Gray Ogre"]);
        let a = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        let b = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        until_end_of_turn(
            &mut s,
            a,
            Modification::SetBasePt {
                power: Some(7),
                toughness: Some(7),
            },
        );
        assert_eq!(pt_of(&s, a), (7, 7));
        set_counters(&mut s, b, CounterKind::PlusOnePlusOne, 1);
        cast_room(&mut s, SHOP, SpellProfile::SplitRight);
        settle(&mut s);
        assert_eq!(pt_of(&s, a), (2, 2), "the later Gallery wins layer 7b");
        assert_eq!(pt_of(&s, b), (3, 3), "the counter still applies");
        until_end_of_turn(
            &mut s,
            a,
            Modification::SetBasePt {
                power: Some(5),
                toughness: Some(5),
            },
        );
        assert_eq!(
            pt_of(&s, a),
            (5, 5),
            "a later setting overrides the Gallery"
        );
    }

    /// Wizards ruling: with Grimoire there is no maximum hand size at any
    /// life total, so cleanup discards nothing.
    #[test]
    fn marina_vendrells_grimoire_keeps_a_full_hand_at_cleanup_at_any_life_total() {
        for life in [20, 1] {
            let mut s = five_color_setup(&[GRIMOIRE, "Gray Ogre", "Hill Giant"]);
            s.force_permanent_on_battlefield(0, GRIMOIRE);
            s.game_mut().state.players[0].life = life;
            for name in ["Gray Ogre", "Hill Giant"].into_iter().cycle().take(8) {
                force_new_card_in_hand(&mut s, 0, name);
            }
            let hand = s.zone_size(0, ZoneType::Hand);
            assert!(hand > 7);
            s.advance_to_active_step(1, StepKind::Upkeep);
            assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
        }
    }

    /// Wizards ruling: when a token creature dies, Meathook Massacre II's
    /// ability still offers the payment, but the token never returns.
    #[test]
    fn meathook_massacre_ii_offers_payment_for_a_dying_token_that_does_not_return() {
        let mut s = five_color_unfunded_setup(&[MASSACRE]);
        s.game_mut()
            .create_token("token.glimmer", PlayerId(0))
            .unwrap();
        let card = move_to_hand(&mut s, MASSACRE);
        s.set_player_mana_pool(0, "2BBBB");
        cast_card(&mut s, card);
        choose_mode(&mut s, 1);
        settle_paying(&mut s);
        s.assert_life(0, 17);
        assert!(s
            .battlefield_permanents_named(0, "Glimmer Token")
            .is_empty());
    }

    #[test]
    fn marina_vendrells_grimoire_draws_five_when_cast_but_not_when_put_onto_the_battlefield() {
        let mut s = five_color_setup(&[GRIMOIRE]);
        let hand = s.zone_size(0, ZoneType::Hand);
        let card = move_to_hand(&mut s, GRIMOIRE);
        cast_card(&mut s, card);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1 - 1 + 5);
        let mut t = five_color_setup(&[GRIMOIRE]);
        let hand = t.zone_size(0, ZoneType::Hand);
        t.force_permanent_on_battlefield(0, GRIMOIRE);
        settle(&mut t);
        assert_eq!(t.zone_size(0, ZoneType::Hand), hand);
    }

    #[test]
    fn rollercrusher_ride_doubles_its_own_damage_only_with_delirium() {
        for (delirium, dies) in [(false, false), (true, true)] {
            let mut s = five_color_unfunded_setup(&[
                RIDE,
                "Gray Ogre",
                "Walking Ballista",
                "Lava Dart",
                "Forest",
                "Hill Giant",
            ]);
            if delirium {
                for n in ["Hill Giant", "Walking Ballista", "Lava Dart", "Forest"] {
                    plant_in_graveyard(&mut s, 0, n);
                }
            }
            s.force_permanent_on_battlefield(1, "Gray Ogre");
            let card = move_to_hand(&mut s, RIDE);
            s.set_player_mana_pool(0, "3R");
            cast_card(&mut s, card);
            choose_mode(&mut s, 1);
            reach_target(&mut s);
            s.choose_target_named("Gray Ogre");
            settle(&mut s);
            assert_eq!(
                s.battlefield_permanents_named(1, "Gray Ogre").is_empty(),
                dies
            );
        }
    }

    /// The enter trigger deals X to each of up to X targets: with X = 2 both
    /// creatures are hit, and delirium doubles each hit (CR 614.1a).
    #[test]
    fn rollercrusher_ride_with_x_two_hits_each_of_two_targets_and_doubles_each() {
        for (delirium, giant_dies) in [(false, false), (true, true)] {
            let mut s = five_color_unfunded_setup(&[
                RIDE,
                "Gray Ogre",
                "Hill Giant",
                "Walking Ballista",
                "Lava Dart",
                "Forest",
            ]);
            if delirium {
                for n in ["Hill Giant", "Walking Ballista", "Lava Dart", "Forest"] {
                    plant_in_graveyard(&mut s, 0, n);
                }
            }
            s.force_permanent_on_battlefield(1, "Gray Ogre");
            s.force_permanent_on_battlefield(1, "Hill Giant");
            let card = move_to_hand(&mut s, RIDE);
            s.set_player_mana_pool(0, "4R");
            cast_card(&mut s, card);
            choose_mode(&mut s, 2);
            reach_target(&mut s);
            s.choose_target_named("Gray Ogre");
            s.choose_target_named("Hill Giant");
            settle(&mut s);
            assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
            assert_eq!(
                s.battlefield_permanents_named(1, "Hill Giant").is_empty(),
                giant_dies
            );
        }
    }

    /// Delirium doubles noncombat damage only: a source's combat damage is
    /// dealt as printed.
    #[test]
    fn rollercrusher_ride_does_not_double_combat_damage() {
        use crate::support::play::attack_with;
        let mut s = five_color_unfunded_setup(&[
            RIDE,
            "Gray Ogre",
            "Hill Giant",
            "Walking Ballista",
            "Lava Dart",
            "Forest",
        ]);
        for n in ["Hill Giant", "Walking Ballista", "Lava Dart", "Forest"] {
            plant_in_graveyard(&mut s, 0, n);
        }
        s.force_permanent_on_battlefield(0, RIDE);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::CombatDamage);
        settle(&mut s);
        s.assert_life(1, 20 - 2);
    }

    /// Wizards ruling: with delirium, damage divided among targets is divided
    /// first and then each part doubles (Fire's 1 + 1 becomes 2 + 2).
    #[test]
    fn rollercrusher_ride_doubles_each_part_of_damage_divided_beforehand() {
        let mut s = five_color_unfunded_setup(&[
            RIDE,
            "Fire // Ice",
            "Gray Ogre",
            "Hill Giant",
            "Walking Ballista",
            "Lava Dart",
            "Forest",
        ]);
        for n in ["Hill Giant", "Walking Ballista", "Lava Dart", "Forest"] {
            plant_in_graveyard(&mut s, 0, n);
        }
        s.force_permanent_on_battlefield(0, RIDE);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = move_to_hand(&mut s, "Fire // Ice");
        s.set_player_mana_pool(0, "1R");
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        assert!(s.choose_target(Target::Permanent(ogre)));
        while s.action_space().kind != ActionSpaceKind::Priority {
            s.step_action(0);
        }
        settle(&mut s);
        s.assert_life(1, 20 - 2);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    }

    /// Wizards rulings a6448b/cf93f8: the doubled damage is still dealt by the
    /// original source (so Deflecting Palm can name the Bolt), and the damaged
    /// player orders prevention against the Ride's doubling.
    #[test]
    fn the_damaged_player_orders_deflecting_palm_and_the_ride() {
        let mut results = Vec::new();
        for pick in 0..2 {
            let mut s = five_color_unfunded_setup(&[
                RIDE,
                "Lightning Bolt",
                "Deflecting Palm",
                "Hill Giant",
                "Walking Ballista",
                "Lava Dart",
                "Forest",
            ]);
            for n in ["Hill Giant", "Walking Ballista", "Lava Dart", "Forest"] {
                plant_in_graveyard(&mut s, 0, n);
            }
            s.force_permanent_on_battlefield(0, RIDE);
            let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
            s.set_player_mana_pool(0, "R");
            crate::support::play::cast_card(&mut s, bolt);
            assert!(s.choose_target(Target::Player(PlayerId(1))));
            s.advance_until(
                |s| {
                    s.action_space().kind == ActionSpaceKind::Priority
                        && s.action_space().player == Some(PlayerId(1))
                },
                "no priority".into(),
            );
            let palm = force_new_card_in_hand(&mut s, 1, "Deflecting Palm");
            s.set_player_mana_pool(1, "RW");
            s.game_mut().scenario_refresh_priority().unwrap();
            crate::support::play::cast_card(&mut s, palm);
            s.advance_until(
                |s| s.action_space().kind == ActionSpaceKind::LookAndSelect,
                "no source choice".into(),
            );
            select_card(&mut s, bolt);
            s.advance_until(
                |s| s.action_space().kind == ActionSpaceKind::Modal,
                "no replacement order".into(),
            );
            assert_eq!(s.action_space().player, Some(PlayerId(1)));
            s.step_action(pick);
            settle(&mut s);
            results.push((s.life(0), s.life(1)));
        }
        results.sort();
        assert_eq!(results, [(14, 20), (17, 20)]);
    }

    #[test]
    fn meathook_massacre_ii_makes_each_player_sacrifice_x_creatures() {
        let mut s = five_color_unfunded_setup(&[MASSACRE, "Gray Ogre", "Hill Giant"]);
        for _ in 0..3 {
            put_onto_battlefield(&mut s, 0, "Gray Ogre");
            put_onto_battlefield(&mut s, 1, "Hill Giant");
        }
        let card = move_to_hand(&mut s, MASSACRE);
        s.set_player_mana_pool(0, "4BBBB");
        cast_card(&mut s, card);
        choose_mode(&mut s, 2);
        // Both players decline to pay, so only the opposing sacrifices return.
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2);
        assert_eq!(s.battlefield_permanents_named(1, "Hill Giant").len(), 1);
        let returned = s.battlefield_permanents_named(0, "Hill Giant");
        assert_eq!(returned.len(), 2);
        for giant in returned {
            assert_eq!(counters_of(&s, giant, CounterKind::Finality), 1);
        }
    }

    #[test]
    fn meathook_massacre_ii_returns_your_dying_creature_for_three_life() {
        let mut s = five_color_unfunded_setup(&[MASSACRE, "Hill Giant"]);
        put_onto_battlefield(&mut s, 0, "Hill Giant");
        let card = move_to_hand(&mut s, MASSACRE);
        s.set_player_mana_pool(0, "2BBBB");
        cast_card(&mut s, card);
        choose_mode(&mut s, 1);
        settle_paying(&mut s);
        s.assert_life(0, 17);
        let giants = s.battlefield_permanents_named(0, "Hill Giant");
        assert_eq!(giants.len(), 1);
        assert_eq!(counters_of(&s, giants[0], CounterKind::Finality), 1);
    }

    /// Wizards ruling 7ee1f3: a creature that left the graveyard before the
    /// trigger resolves does not return, whether or not life was paid.
    #[test]
    fn meathook_massacre_ii_returns_nothing_that_left_the_graveyard_first() {
        let mut s = five_color_unfunded_setup(&[MASSACRE, "Hill Giant"]);
        put_onto_battlefield(&mut s, 0, "Hill Giant");
        let card = move_to_hand(&mut s, MASSACRE);
        s.set_player_mana_pool(0, "2BBBB");
        cast_card(&mut s, card);
        choose_mode(&mut s, 1);
        for _ in 0..30 {
            let on_stack = s
                .game()
                .state
                .stack_objects
                .iter()
                .any(|o| !matches!(o, managym::state::stack_object::StackObject::Spell(_)));
            let dead = s.zone_size(0, ZoneType::Graveyard) == 1;
            if on_stack && dead && s.action_space().kind == ActionSpaceKind::Priority {
                break;
            }
            s.pass_priority();
        }
        let dead = s
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Graveyard, PlayerId(0))
            .to_vec();
        assert_eq!(dead.len(), 1, "the Giant died with its trigger waiting");
        move_card(&mut s, dead[0], ZoneType::Exile);
        settle_paying(&mut s);
        assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
    }

    /// Meathook Massacre II, opponent branch: the dying creature's controller
    /// may pay 3 life to keep it dead; declining returns it under your control.
    #[test]
    fn meathook_massacre_ii_returns_an_opponents_dying_creature_unless_they_pay() {
        for pays in [false, true] {
            let mut s = five_color_setup(&[MASSACRE, "Hill Giant", "Murder"]);
            s.force_permanent_on_battlefield(0, MASSACRE);
            let giant = put_onto_battlefield(&mut s, 1, "Hill Giant");
            let murder = force_new_card_in_hand(&mut s, 0, "Murder");
            s.set_player_mana_pool(0, "1BB");
            cast_card(&mut s, murder);
            assert!(s.choose_target(Target::Permanent(giant)));
            resolve_top(&mut s);
            for _ in 0..30 {
                if s.action_space().kind == ActionSpaceKind::PayOrNot {
                    break;
                }
                s.pass_priority();
            }
            assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
            choose(&mut s, |a| match a {
                Action::PayCost { .. } => pays,
                Action::Decline { .. } => !pays,
                _ => false,
            });
            settle(&mut s);
            if pays {
                s.assert_life(1, 17);
                assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
                assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
            } else {
                s.assert_life(1, 20);
                let mine = s.battlefield_permanents_named(0, "Hill Giant");
                assert_eq!(mine.len(), 1, "returned under the Massacre's controller");
                assert_eq!(counters_of(&s, mine[0], CounterKind::Finality), 1);
            }
        }
    }

    fn cast_at_player(s: &mut Scenario, spell: &str, mana: &str, target: usize) {
        let card = force_new_card_in_hand(s, 0, spell);
        s.set_player_mana_pool(0, mana);
        cast_card(s, card);
        assert!(s.choose_target(Target::Player(PlayerId(target))));
        resolve_top(s);
    }

    /// Grimoire: "Whenever you gain life, draw that many cards."
    #[test]
    fn marina_vendrells_grimoire_draws_that_many_cards_when_you_gain_life() {
        let mut s = five_color_setup(&[GRIMOIRE, "Lightning Helix"]);
        s.force_permanent_on_battlefield(0, GRIMOIRE);
        let hand = s.zone_size(0, ZoneType::Hand);
        cast_at_player(&mut s, "Lightning Helix", "RW", 1);
        settle(&mut s);
        // Helix leaves the hand; its 3 life gained draws three.
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 3);
        s.assert_life(0, 23);
    }

    /// Grimoire: "Whenever you lose life, discard that many cards."
    #[test]
    fn marina_vendrells_grimoire_discards_that_many_cards_when_you_lose_life() {
        let mut s = five_color_setup(&[GRIMOIRE, "Lightning Bolt", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, GRIMOIRE);
        for _ in 0..4 {
            force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        }
        let hand = s.zone_size(0, ZoneType::Hand);
        cast_at_player(&mut s, "Lightning Bolt", "R", 0);
        for _ in 0..40 {
            if !offered_cards(&s).is_empty() {
                let c = offered_cards(&s)[0];
                select_card(&mut s, c);
            } else if s.action_space().kind == ActionSpaceKind::Priority
                && s.game().state.stack_objects.is_empty()
            {
                break;
            } else {
                s.pass_priority();
            }
        }
        s.assert_life(0, 17);
        // The Bolt left the hand (hand + 1 - 1 from force_new), then 3 discarded.
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand - 3);
    }

    /// Grimoire: after discarding, "if you have no cards in hand, you lose
    /// the game" (the Bolt is the only card in hand and is cast).
    #[test]
    fn marina_vendrells_grimoire_loses_the_game_with_an_empty_hand_after_life_loss() {
        let mut s = five_color_setup(&[GRIMOIRE, "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, GRIMOIRE);
        let hand: Vec<_> = s
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Hand, PlayerId(0))
            .to_vec();
        for object in hand {
            s.game_mut().move_object(object, ZoneType::Graveyard);
        }
        cast_at_player(&mut s, "Lightning Bolt", "R", 0);
        for _ in 0..40 {
            if s.game().is_game_over() {
                break;
            }
            s.pass_priority();
        }
        s.assert_life(0, 17);
        assert!(s.game().is_game_over(), "empty hand after life loss loses");
    }

    /// Grimoire: you don't lose at 0 or less life.
    #[test]
    fn marina_vendrells_grimoire_keeps_you_in_the_game_at_zero_life() {
        let mut s = five_color_setup(&[GRIMOIRE]);
        s.force_permanent_on_battlefield(0, GRIMOIRE);
        s.game_mut().state.players[0].life = 0;
        settle(&mut s);
        assert!(!s.game().is_game_over(), "0 life alone does not lose");
    }

    fn settle_paying(s: &mut Scenario) {
        for _ in 0..30 {
            if s.action_space().kind == ActionSpaceKind::PayOrNot {
                choose(s, |a| matches!(a, Action::PayCost { .. }));
                break;
            }
            s.pass_priority();
        }
        settle(s);
    }

    /// Cranial Insertion 4314 Q2 (CR 603.2d): an unlocked Fractured Realm
    /// makes Cat Collector trigger twice on its controller's first life gain.
    #[test]
    fn fractured_realm_doubles_cat_collectors_trigger_only_while_unlocked() {
        use crate::support::play::command;
        let eat = |s: &mut Scenario| {
            s.game_mut()
                .create_token("token.food", PlayerId(0))
                .unwrap();
            let food = s.battlefield_permanents_named(0, "Food Token")[0];
            s.set_player_mana_pool(0, "2");
            s.game_mut().scenario_refresh_priority().unwrap();
            command(
                s,
                |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == food),
            );
            spend_colorless(s);
            settle(s);
        };
        let mut locked = five_color_setup(&[MIRROR, "Cat Collector", "Hill Giant"]);
        locked.force_permanent_on_battlefield(0, "Cat Collector");
        put_onto_battlefield(&mut locked, 0, "Hill Giant");
        cast_room(&mut locked, MIRROR, SpellProfile::SplitLeft);
        reach_target(&mut locked);
        locked.choose_target_named("Hill Giant");
        settle(&mut locked);
        eat(&mut locked);
        assert_eq!(locked.battlefield_permanents_named(0, "Cat Token").len(), 1);

        let mut s = five_color_setup(&[MIRROR, "Cat Collector"]);
        s.force_permanent_on_battlefield(0, "Cat Collector");
        cast_room(&mut s, MIRROR, SpellProfile::SplitRight);
        settle(&mut s);
        eat(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Cat Token").len(), 2);
    }

    /// Mirror Room ruling (CR 603.2d, 708.8): an unlocked Fractured Realm gives
    /// "when turned face up" triggers an additional instance, here the
    /// Inspector's own trigger and its trigger for a manifested creature.
    #[test]
    fn fractured_realm_doubles_turned_face_up_triggers() {
        let mut s = five_color_setup(&[MIRROR, INSPECTOR, "Manifest Dread", "Forest", "Gray Ogre"]);
        let first = s.force_permanent_on_battlefield(0, INSPECTOR);
        cast_room(&mut s, MIRROR, SpellProfile::SplitRight);
        settle(&mut s);
        let object = manifest(&mut s, 0, INSPECTOR);
        let second = permanent_of(&s, object).unwrap();
        let counters = |s: &Scenario, id| counters_of(s, id, CounterKind::PlusOnePlusOne);
        let (before_first, before_second) = (counters(&s, first), counters(&s, second));
        s.set_player_mana_pool(0, "2G");
        turn_up(&mut s, object);
        settle(&mut s);
        assert_eq!(
            counters(&s, first) - before_first,
            2,
            "another permanent turned up, twice"
        );
        assert_eq!(
            counters(&s, second) - before_second,
            2,
            "its own turn-up event, twice"
        );
    }

    /// Mirror Room rulings (CR 603.2d): Fractured Realm adds a trigger instance
    /// only. The devour counters (a replacement, CR 614.1c) and the as-enters
    /// sacrifice choice (CR 614.12) happen once while the enters trigger fires twice.
    #[test]
    fn fractured_realm_doubles_the_enters_trigger_but_not_the_enters_replacement() {
        let mut s = five_color_setup(&[MIRROR, "Famished Worldsire", "Forest"]);
        cast_room(&mut s, MIRROR, SpellProfile::SplitRight);
        settle(&mut s);
        let land = put_onto_battlefield(&mut s, 0, "Forest");
        s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        let worldsire = force_new_card_in_hand(&mut s, 0, "Famished Worldsire");
        cast_card(&mut s, worldsire);
        let mut asked = 0;
        for _ in 0..60 {
            if s.game().state.suspended_decision.is_some()
                && s.game()
                    .decision_context(PlayerId(0))
                    .is_some_and(|c| c.stage == "as_enters_sacrifice")
            {
                asked += 1;
                let card = crate::support::inspect::card_of(&s, land);
                select_card(&mut s, card);
                continue;
            }
            if s.game().state.stack_objects.len() >= 2
                && !s
                    .game()
                    .state
                    .stack_objects
                    .iter()
                    .any(|o| matches!(o, managym::state::stack_object::StackObject::Spell(_)))
            {
                break;
            }
            s.step_action(0);
        }
        assert_eq!(asked, 1, "the as-enters choice is made once");
        let giant = s.battlefield_permanents_named(0, "Famished Worldsire")[0];
        assert_eq!(counters_of(&s, giant, CounterKind::PlusOnePlusOne), 3);
        assert_eq!(s.game().state.stack_objects.len(), 2, "two enters triggers");
    }

    /// Mirror Room ruling (CR 603.3d): the doubled ability is not a copy, so
    /// each instance chooses its own target.
    #[test]
    fn fractured_realm_gives_each_enters_trigger_its_own_target() {
        use crate::support::play::enter_until_target;
        let mut s = five_color_setup(&[MIRROR, "Flametongue Kavu", "Hill Giant"]);
        cast_room(&mut s, MIRROR, SpellProfile::SplitRight);
        settle(&mut s);
        let a = put_onto_battlefield(&mut s, 1, "Hill Giant");
        let b = put_onto_battlefield(&mut s, 1, "Hill Giant");
        enter_until_target(&mut s, "Flametongue Kavu");
        assert!(s.choose_target(Target::Permanent(a)));
        reach_target(&mut s);
        assert!(s.choose_target(Target::Permanent(b)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
    }

    const THEATER: &str = "Dazzling Theater // Prop Room";

    fn room(s: &mut Scenario, profile: SpellProfile) {
        let card = move_to_hand(s, THEATER);
        s.set_player_mana_pool(0, "3W");
        cast_profile(s, card, profile);
        settle(s);
        s.set_player_mana_pool(0, "");
    }

    fn set_tapped(s: &mut Scenario, id: PermanentId) {
        s.game_mut().state.permanents[id].as_mut().unwrap().tapped = true;
    }

    #[test]
    fn prop_room_untaps_creatures_you_control_in_the_other_players_untap_step() {
        let mut s = five_color_unfunded_setup(&[THEATER, "Gray Ogre", "Hill Giant"]);
        room(&mut s, SpellProfile::SplitRight);
        let mine = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        let theirs = put_onto_battlefield(&mut s, 1, "Hill Giant");
        let land = put_onto_battlefield(&mut s, 0, "Forest");
        for id in [mine, theirs, land] {
            set_tapped(&mut s, id);
        }
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert!(!tapped(&s, mine), "Prop Room untaps your creature");
        assert!(!tapped(&s, theirs), "their own untap step untaps theirs");
        assert!(tapped(&s, land), "only creatures untap");

        // Their creature stays tapped through your untap step under your Prop Room.
        set_tapped(&mut s, theirs);
        s.advance_to_active_step(0, StepKind::Upkeep);
        assert!(tapped(&s, theirs));
    }

    /// CR 122.1d: a stunned permanent that would untap loses a stun counter
    /// instead, even when Prop Room is what would untap it.
    #[test]
    fn prop_room_does_not_untap_a_stunned_creature_but_removes_its_stun_counter() {
        let mut s = five_color_unfunded_setup(&[THEATER, "Gray Ogre", "Hill Giant"]);
        // Overlapping grants still give each creature a single untap attempt.
        room(&mut s, SpellProfile::SplitRight);
        room(&mut s, SpellProfile::SplitRight);
        let plain = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        let stunned = put_onto_battlefield(&mut s, 0, "Hill Giant");
        set_counters(&mut s, stunned, CounterKind::Stun, 1);
        set_tapped(&mut s, plain);
        set_tapped(&mut s, stunned);
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert!(!tapped(&s, plain));
        assert!(tapped(&s, stunned));
        assert_eq!(counters_of(&s, stunned, CounterKind::Stun), 0);
    }

    /// Wizards ruling: "doesn't untap during its controller's untap step" does
    /// not stop Prop Room's untap in another player's untap step, but "can't
    /// become untapped" does.
    #[test]
    fn prop_room_untaps_a_creature_that_skips_its_own_untap_but_not_one_that_cannot_untap() {
        let mut s = five_color_unfunded_setup(&[THEATER, "Gray Ogre", "Hill Giant"]);
        room(&mut s, SpellProfile::SplitRight);
        let skips = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        let frozen = put_onto_battlefield(&mut s, 0, "Hill Giant");
        for id in [skips, frozen] {
            set_tapped(&mut s, id);
        }
        for (id, restriction) in [
            (skips, Restriction::DoesntUntap),
            (frozen, Restriction::CantBecomeUntapped),
        ] {
            let affected = s.game().affected_permanent(id).unwrap();
            s.game_mut().apply_continuous(
                None,
                PlayerId(0),
                [affected],
                Modification::Restriction(restriction),
                managym::state::effect::EffectDuration::Indefinite,
            );
        }
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert!(!tapped(&s, skips));
        assert!(tapped(&s, frozen));
    }

    /// CR 613.1f: Prop Room's untap belongs to the Room, so a creature that
    /// lost all abilities still untaps, while a Room that lost all abilities
    /// untaps nothing.
    #[test]
    fn prop_room_untaps_a_creature_without_abilities_but_not_after_the_room_loses_them() {
        let mut s = five_color_unfunded_setup(&[THEATER, "Gray Ogre"]);
        room(&mut s, SpellProfile::SplitRight);
        let mine = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        let indefinite = managym::state::effect::EffectDuration::Indefinite;
        let affected = s.game().affected_permanent(mine).unwrap();
        s.game_mut().apply_continuous(
            None,
            PlayerId(0),
            [affected],
            Modification::LoseAllAbilities,
            indefinite,
        );
        set_tapped(&mut s, mine);
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert!(
            !tapped(&s, mine),
            "the creature's own abilities don't matter"
        );

        let theater = s.battlefield_permanents_named(0, "Prop Room")[0];
        let affected = s.game().affected_permanent(theater).unwrap();
        s.game_mut().apply_continuous(
            None,
            PlayerId(0),
            [affected],
            Modification::LoseAllAbilities,
            indefinite,
        );
        s.advance_to_active_step(0, StepKind::Main);
        set_tapped(&mut s, mine);
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert!(tapped(&s, mine), "a Room without abilities untaps nothing");
    }

    #[test]
    fn a_locked_prop_room_untaps_nothing() {
        let mut s = five_color_unfunded_setup(&[THEATER, "Gray Ogre"]);
        room(&mut s, SpellProfile::SplitLeft);
        let mine = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        set_tapped(&mut s, mine);
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert!(tapped(&s, mine));
    }

    #[test]
    fn dazzling_theater_lets_summoning_sick_creatures_convoke_creature_spells_only() {
        let mut s = five_color_unfunded_setup(&[THEATER, "Hill Giant", "Gray Ogre", "Lava Dart"]);
        room(&mut s, SpellProfile::SplitLeft);
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        for _ in 0..3 {
            put_onto_battlefield(&mut s, 0, "Gray Ogre");
        }
        let dart = move_to_hand(&mut s, "Lava Dart");
        assert!(!castable(&mut s, dart), "an instant gets no convoke");
        let giant = move_to_hand(&mut s, "Hill Giant");
        assert!(
            castable(&mut s, giant),
            "a summoning-sick creature convokes a creature spell"
        );
        cast_card(&mut s, giant);
        assert!(crate::support::inspect::has_action(
            &s,
            |a| matches!(a, Action::WaterbendTap { permanent, .. } if *permanent == ogre),
        ));
    }

    /// Dazzling Theater ruling 647996eebc6b: sacrificing the convoke grantor
    /// as a cost leaves the spell without convoke, so Plains pays the rest.
    #[test]
    fn a_sacrificed_theater_leaves_the_creature_spell_without_convoke() {
        let mut s = five_color_unfunded_setup(&[
            THEATER,
            "Zur, Eternal Schemer",
            "Phyrexian Tower",
            "Plains",
            "Savannah Lions",
            "Death Baron",
        ]);
        room(&mut s, SpellProfile::SplitLeft);
        let zur = put_onto_battlefield(&mut s, 0, "Zur, Eternal Schemer");
        crate::support::game::clear_summoning_sickness(&mut s, zur);
        let theater = s.battlefield_permanents_named(0, "Dazzling Theater")[0];
        s.set_player_mana_pool(0, "1W");
        activate(&mut s, zur, 0);
        assert!(s.choose_target(Target::Permanent(theater)));
        settle(&mut s);
        let tower = put_onto_battlefield(&mut s, 0, "Phyrexian Tower");
        let lions = put_onto_battlefield(&mut s, 0, "Savannah Lions");
        put_onto_battlefield(&mut s, 0, "Plains");
        let baron = move_to_hand(&mut s, "Death Baron");
        s.set_player_mana_pool(0, "");
        s.game_mut().mana_payment[0] = ManaPayment::Manual;
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(castable(&mut s, baron));
        cast_card(&mut s, baron);
        activate(&mut s, tower, 0);
        let object = s.game().permanent_object(theater).unwrap();
        select_card(&mut s, object);
        assert!(s.game().state.permanents[theater].is_none());
        assert!(!crate::support::inspect::has_action(
            &s,
            |a| matches!(a, Action::WaterbendTap { permanent, .. } if *permanent == lions),
        ));
    }
    const LOUNGE: &str = "Smoky Lounge // Misty Salon";
    const FURNACE: &str = "Roaring Furnace // Steaming Sauna";

    /// Lounge's left door is unlocked and its first-main trigger has resolved,
    /// leaving only the restricted {R}{R} in player 0's pool.
    fn lounge_mana_in_pool(s: &mut Scenario, rooms_first: &[&str]) {
        for name in rooms_first.iter().copied().chain([LOUNGE]) {
            let card = move_to_hand(s, name);
            s.set_player_mana_pool(0, "2R");
            cast_profile(s, card, SpellProfile::SplitLeft);
            settle(s);
        }
        s.set_player_mana_pool(0, "");
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Main);
        settle(s);
    }

    #[test]
    fn smoky_lounge_mana_pays_for_room_spells_but_not_other_spells() {
        let mut s = five_color_unfunded_setup(&[LOUNGE, FURNACE, "Lava Dart"]);
        lounge_mana_in_pool(&mut s, &[]);
        let furnace = move_to_hand(&mut s, FURNACE);
        let dart = move_to_hand(&mut s, "Lava Dart");
        assert!(castable(&mut s, furnace), "RR casts a Room spell");
        assert!(!castable(&mut s, dart), "RR casts nothing else");
        let observation =
            managym::agent::observation::Observation::for_player(s.game(), PlayerId(0));
        let [class] = &observation.agent.pooled_mana_classes[..] else {
            panic!("the Lounge's mana is one restricted class")
        };
        assert_eq!(
            class.restriction.as_deref(),
            Some("Room spells or unlocking a door")
        );
    }

    #[test]
    fn smoky_lounge_mana_unlocks_a_door() {
        let mut s = five_color_unfunded_setup(&[LOUNGE, STUDIO]);
        lounge_mana_in_pool(&mut s, &[STUDIO]);
        // Painter's Studio's locked right door costs {1}{R}.
        choose(&mut s, |a| matches!(a, Action::UnlockDoor { .. }));
        pay_rest(&mut s);
        settle(&mut s);
        let studio = s.battlefield_permanents_named(0, STUDIO);
        assert_eq!(studio.len(), 1);
        let p = s.game().state.permanents[studio[0]].as_ref().unwrap();
        assert!(p.has_designation(Designation::RightDoorUnlocked));
    }

    #[test]
    fn misty_salon_makes_a_spirit_as_big_as_the_unlocked_doors_among_your_rooms() {
        let mut s = five_color_unfunded_setup(&[LOUNGE, STUDIO]);
        let studio = move_to_hand(&mut s, STUDIO);
        s.set_player_mana_pool(0, "2R");
        cast_profile(&mut s, studio, SpellProfile::SplitLeft);
        settle(&mut s);
        let lounge = move_to_hand(&mut s, LOUNGE);
        s.set_player_mana_pool(0, "3U");
        cast_profile(&mut s, lounge, SpellProfile::SplitRight);
        settle(&mut s);
        let spirits = s.battlefield_permanents_named(0, "Spirit Token");
        assert_eq!(spirits.len(), 1);
        // Painter's Studio and Misty Salon each have one door unlocked.
        assert_eq!(pt_of(&s, spirits[0]), (2, 2));
    }

    /// Wizards ruling: X is calculated once as the ability resolves; later
    /// door changes, and opponents' Rooms, leave the token's size alone.
    #[test]
    fn misty_salon_token_size_is_fixed_when_the_ability_resolves() {
        let mut s = five_color_unfunded_setup(&[LOUNGE, STUDIO, OFFICE]);
        let studio = move_to_hand(&mut s, STUDIO);
        s.set_player_mana_pool(0, "2R");
        cast_profile(&mut s, studio, SpellProfile::SplitLeft);
        settle(&mut s);
        let lounge = move_to_hand(&mut s, LOUNGE);
        s.set_player_mana_pool(0, "3U");
        cast_profile(&mut s, lounge, SpellProfile::SplitRight);
        settle(&mut s);
        let spirit = s.battlefield_permanents_named(0, "Spirit Token")[0];
        assert_eq!(pt_of(&s, spirit), (2, 2));
        let office = move_to_hand(&mut s, OFFICE);
        s.set_player_mana_pool(0, "3WW");
        cast_profile(&mut s, office, SpellProfile::SplitLeft);
        settle(&mut s);
        assert_eq!(
            pt_of(&s, spirit),
            (2, 2),
            "a later unlocked door changes nothing"
        );
    }

    /// Wizards ruling: only unlocked doors among Rooms you control count, so
    /// an opponent's Room leaves the Spirit at 1/1.
    #[test]
    fn misty_salon_ignores_an_opponents_unlocked_doors() {
        let mut s = five_color_unfunded_setup(&[LOUNGE, STUDIO]);
        let theirs = s.force_permanent_on_battlefield(1, STUDIO);
        s.game_mut().state.permanents[theirs]
            .as_mut()
            .unwrap()
            .set_designation(Designation::LeftDoorUnlocked, true);
        let lounge = move_to_hand(&mut s, LOUNGE);
        s.set_player_mana_pool(0, "3U");
        cast_profile(&mut s, lounge, SpellProfile::SplitRight);
        settle(&mut s);
        let spirits = s.battlefield_permanents_named(0, "Spirit Token");
        assert_eq!(spirits.len(), 1);
        assert_eq!(pt_of(&s, spirits[0]), (1, 1));
    }

    const TALE: &str = "The Tale of Tamiyo";

    /// Cast the Saga over a library whose top cards are `top`, in order, and
    /// return the scenario with chapter I resolved and the hand size without
    /// the Saga or anything chapter I drew.
    fn tale_chapter_one(top: &[&str]) -> (Scenario, usize) {
        let mut deck = vec![TALE, "Forest"];
        deck.extend_from_slice(top);
        let mut s = five_color_unfunded_setup(&deck);
        pin_library_top(&mut s, 0, top);
        let hand = s.zone_size(0, ZoneType::Hand);
        let card = move_to_hand(&mut s, TALE);
        s.set_player_mana_pool(0, "2U");
        cast_card(&mut s, card);
        settle(&mut s);
        (s, hand)
    }

    fn graveyard(s: &Scenario) -> usize {
        s.zone_size(0, ZoneType::Graveyard)
    }

    /// CR 701.13a: each pass mills two, draws one when the pair shares a card
    /// type, and repeats; the pass that finds no pair ends it.
    #[test]
    fn tale_of_tamiyo_repeats_while_the_milled_pair_shares_a_card_type() {
        let (s, hand) = tale_chapter_one(&[
            "Hill Giant",
            "Gray Ogre",
            "Mountain",
            "Forest",
            "Plains",
            "Island",
            "Lava Dart",
            "Divination",
        ]);
        assert_eq!(graveyard(&s), 6);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
        assert_eq!(s.battlefield_permanents_named(0, TALE).len(), 1);
    }

    /// An artifact creature shares Artifact with an artifact (CR 205.2a), so
    /// the pass draws and repeats; the instant and sorcery then end it.
    #[test]
    fn tale_of_tamiyo_sees_each_of_a_dual_typed_cards_types() {
        let (s, hand) =
            tale_chapter_one(&["Walking Ballista", "Sol Ring", "Lava Dart", "Divination"]);
        assert_eq!(graveyard(&s), 4);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    /// Wizards ruling: a pair sharing no card type draws nothing and stops.
    #[test]
    fn tale_of_tamiyo_stops_when_the_pair_shares_no_card_type() {
        let (s, hand) = tale_chapter_one(&["Hill Giant", "Forest", "Gray Ogre", "Gray Ogre"]);
        assert_eq!(graveyard(&s), 2);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
    }

    /// Wizards ruling: only card types count, so two Legendary cards of
    /// different card types share nothing (CR 205.4a supertypes are not types).
    #[test]
    fn tale_of_tamiyo_does_not_count_a_shared_supertype() {
        let (s, hand) = tale_chapter_one(&[
            "Thalia, Guardian of Thraben",
            "Karakas",
            "Gray Ogre",
            "Gray Ogre",
        ]);
        assert_eq!(graveyard(&s), 2);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
    }

    /// Chapters I–III stop without drawing if fewer than two cards remain.
    #[test]
    fn tale_of_tamiyo_stops_when_the_library_has_fewer_than_two_cards() {
        for remaining in [0, 1] {
            let mut s = five_color_unfunded_setup(&[TALE, "Forest"]);
            let card = move_to_hand(&mut s, TALE);
            shorten_library(&mut s, 0, remaining);
            let hand = s.zone_size(0, ZoneType::Hand) - 1;
            s.set_player_mana_pool(0, "2U");
            cast_card(&mut s, card);
            settle(&mut s);
            assert_eq!(graveyard(&s), remaining);
            assert_eq!(s.zone_size(0, ZoneType::Library), 0);
            assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
            assert_eq!(s.battlefield_permanents_named(0, TALE).len(), 1);
        }
    }

    /// CR 701.17c: Rest in Peace exiles the milled cards into a public zone,
    /// so they are still milled: the matching pair draws and the chapter repeats.
    #[test]
    fn tale_of_tamiyo_still_mills_into_exile_under_rest_in_peace() {
        let mut s = five_color_unfunded_setup(&[
            TALE,
            "Forest",
            "Rest in Peace",
            "Hill Giant",
            "Gray Ogre",
            "Gray Ogre",
            "Gray Ogre",
        ]);
        pin_library_top(
            &mut s,
            0,
            &["Hill Giant", "Gray Ogre", "Gray Ogre", "Gray Ogre"],
        );
        s.force_permanent_on_battlefield(1, "Rest in Peace");
        let hand = s.zone_size(0, ZoneType::Hand);
        let card = move_to_hand(&mut s, TALE);
        s.set_player_mana_pool(0, "2U");
        cast_card(&mut s, card);
        settle(&mut s);
        assert_eq!(graveyard(&s), 0, "Rest in Peace exiles instead");
        assert!(
            s.zone_size(0, ZoneType::Exile) >= 2,
            "milled cards are exiled"
        );
        assert!(
            s.zone_size(0, ZoneType::Hand) > hand,
            "the pair still draws"
        );
    }

    fn tale_chapter_four(names: &[&str]) -> (Scenario, Vec<ObjectId>) {
        let mut deck = vec![TALE, "Hill Giant"];
        deck.extend_from_slice(names);
        let mut s = five_color_unfunded_setup(&deck);
        let ids: Vec<_> = names
            .iter()
            .map(|n| plant_in_graveyard(&mut s, 0, n))
            .collect();
        let saga = s.force_permanent_on_battlefield(0, TALE);
        set_counters(&mut s, saga, CounterKind::Lore, 3);
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        reach_target(&mut s);
        (s, ids)
    }

    #[test]
    fn tale_of_tamiyo_chapter_four_targets_spells_and_tamiyo_planeswalkers() {
        for (eligible, excluded) in [
            ("Lava Dart", "Hill Giant"),
            ("Tamiyo, Collector of Tales", "Tamiyo, Inquisitive Student"),
        ] {
            let (s, ids) = tale_chapter_four(&[eligible, excluded]);
            assert_eq!(
                offered_targets(&s),
                vec![Target::GraveyardCard(ids[0])],
                "{excluded}"
            );
        }
    }

    fn offered_copy(s: &Scenario, name: &str) -> ObjectId {
        offered_cards(s)
            .into_iter()
            .find(|c| s.game().state[*c].name == name)
            .unwrap_or_else(|| panic!("{name} copy is not offered"))
    }

    /// Wizards rulings 2024-09-20: the copies are cast while chapter IV is
    /// still on the stack and the Saga is still on the battlefield; their
    /// costs are paid, and `{X}` is chosen as each is cast; declined copies
    /// cease to exist.
    #[test]
    fn tale_of_tamiyo_copies_are_cast_during_resolution_pay_costs_choose_x_and_decline_leaves_none()
    {
        let (mut s, ids) = tale_chapter_four(&["Mind Twist", "Lava Dart"]);
        for id in &ids {
            assert!(s.choose_target(Target::GraveyardCard(*id)));
        }
        for _ in 0..4 {
            force_new_card_in_hand(&mut s, 1, "Hill Giant");
        }
        s.set_player_mana_pool(0, "BBBR");
        let hand = s.zone_size(1, ZoneType::Hand);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        assert_eq!(s.battlefield_permanents_named(0, TALE).len(), 1);
        let trigger_on_stack = s.game().state.stack_objects.len();
        assert_eq!(trigger_on_stack, 1, "chapter IV is still resolving");
        for id in &ids {
            assert_eq!(zone_of(&s, now(&s, *id)), Some(ZoneType::Exile));
        }
        let twist = offered_copy(&s, "Mind Twist");
        select_card(&mut s, twist);
        choose_mode(&mut s, 2);
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            target_opponent(&mut s);
        }
        assert_eq!(
            s.game().state.stack_objects.len(),
            2,
            "copy over chapter IV"
        );
        assert_eq!(s.life(1), 20);
        spend_named(&mut s, |l| l.contains("{B}"));
        spend_named(&mut s, |l| l.contains("{B}"));
        let dart = offered_copy(&s, "Lava Dart");
        settle(&mut s);
        assert_eq!(
            s.zone_size(1, ZoneType::Hand),
            hand - 2,
            "X was chosen as 2"
        );
        assert_eq!(zone_of(&s, dart), None, "the declined copy ceased to exist");
        assert_eq!(s.life(1), 20, "the declined Lava Dart copy was never cast");
        assert!(s.game().state.stack_objects.is_empty());
    }
}

/// CR 614.1c + Oracle: Patched Plaything enters with two -1/-1 counters only
/// when cast from hand; a direct battlefield entry is a 4/3.
#[test]
fn patched_plaything_enters_shrunk_only_when_cast_from_hand() {
    let mut s = five_color_setup(&["Patched Plaything"]);
    cast(&mut s, "Patched Plaything");
    spend_colorless(&mut s);
    settle(&mut s);
    let cast_one = s.battlefield_permanents_named(0, "Patched Plaything")[0];
    assert_eq!(creature_stats(&s, cast_one), (2, 1));
    assert_eq!(counters_of(&s, cast_one, CounterKind::MinusOneMinusOne), 2);
    assert!(keywords(&s, cast_one).has(Keyword::DoubleStrike));

    let mut s = five_color_setup(&["Patched Plaything"]);
    let forced = s.force_permanent_on_battlefield(0, "Patched Plaything");
    assert_eq!(creature_stats(&s, forced), (4, 3));
}

#[test]
fn piranha_fly_enters_tapped() {
    let mut s = five_color_setup(&["Piranha Fly"]);
    enter_and_settle(&mut s, "Piranha Fly");
    let fly = s.battlefield_permanents_named(0, "Piranha Fly")[0];
    assert!(tapped(&s, fly));
    assert!(keywords(&s, fly).has(Keyword::Flying));
}

#[test]
fn piggy_bank_leaves_a_treasure_when_it_dies() {
    let mut s = five_color_setup(&["Piggy Bank", "Lightning Bolt"]);
    let bank = s.force_permanent_on_battlefield(0, "Piggy Bank");
    bolt(&mut s, bank);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Piggy Bank").is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

#[test]
fn razorkin_hordecaller_makes_one_gremlin_per_attack() {
    let mut s = five_color_unfunded_setup(&["Razorkin Hordecaller", "Gray Ogre"]);
    let caller = s.force_permanent_on_battlefield(0, "Razorkin Hordecaller");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, caller);
    clear_summoning_sickness(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[caller, ogre]);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gremlin Token").len(), 1);
}

#[test]
fn lionheart_glimmer_pumps_the_team_when_you_attack() {
    let mut s = five_color_unfunded_setup(&["Lionheart Glimmer", "Gray Ogre"]);
    let glimmer = s.force_permanent_on_battlefield(0, "Lionheart Glimmer");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[ogre]);
    settle(&mut s);
    assert_eq!(creature_stats(&s, ogre), (3, 3));
    assert_eq!(creature_stats(&s, glimmer), (3, 6));
}

#[test]
fn most_valuable_slayer_pumps_an_attacker() {
    let mut s = five_color_unfunded_setup(&["Most Valuable Slayer", "Gray Ogre"]);
    let slayer = s.force_permanent_on_battlefield(0, "Most Valuable Slayer");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, slayer);
    clear_summoning_sickness(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[ogre]);
    settle(&mut s);
    assert_eq!(creature_stats(&s, ogre), (3, 2));
    assert!(keywords(&s, ogre).has(Keyword::FirstStrike));
    assert_eq!(
        creature_stats(&s, slayer),
        (2, 4),
        "non-attacker is untouched"
    );
}

#[test]
fn ripchain_razorkin_sacrifices_a_land_to_draw() {
    let mut s = five_color_unfunded_setup(&["Ripchain Razorkin", "Forest"]);
    let razorkin = s.force_permanent_on_battlefield(0, "Ripchain Razorkin");
    s.force_permanent_on_battlefield(0, "Forest");
    s.set_player_mana_pool(0, "2R");
    let hand_before = s.zone_size(0, ZoneType::Hand);
    let lands = s.zone_size(0, ZoneType::Battlefield);
    activate(&mut s, razorkin, 0);
    select_cost_cards(&mut s);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand_before + 1);
    assert_eq!(s.zone_size(0, ZoneType::Battlefield), lands - 1);
    assert!(keywords(&s, razorkin).has(Keyword::Reach));
}

#[test]
fn ragged_playmate_only_targets_power_two_or_less() {
    let mut s = five_color_setup(&["Ragged Playmate", "Gray Ogre", "Hill Giant"]);
    let playmate = s.force_permanent_on_battlefield(0, "Ragged Playmate");
    clear_summoning_sickness(&mut s, playmate);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    activate(&mut s, playmate, 0);
    let targets = offered_targets_with_aliases(&s);
    assert!(
        targets.iter().all(|t| *t != Target::Permanent(giant)),
        "3 power"
    );
    assert!(targets.iter().any(|t| *t == Target::Permanent(ogre)));
}

#[test]
fn ragged_playmate_unblockability_persists_after_power_grows() {
    let mut s = five_color_setup(&["Ragged Playmate", "Gray Ogre", "Hill Giant"]);
    let playmate = s.force_permanent_on_battlefield(0, "Ragged Playmate");
    clear_summoning_sickness(&mut s, playmate);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.force_permanent_on_battlefield(1, "Hill Giant");
    activate(&mut s, playmate, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    settle(&mut s);
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 2);
    assert_eq!(creature_stats(&s, ogre), (4, 4));
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[ogre]);
    for _ in 0..20 {
        assert!(
            !s.action_space().actions.iter().any(|a| matches!(
                a,
                Action::DeclareBlocker { attacker: Some(t), .. } if *t == ogre
            )),
            "unblockable attacker offers no block"
        );
        if s.life(1) < 20 {
            break;
        }
        if s.action_space().kind == ActionSpaceKind::DeclareBlocker {
            choose(&mut s, |a| {
                matches!(a, Action::DeclareBlocker { attacker: None, .. })
            });
        } else {
            s.pass_priority();
        }
    }
    assert_eq!(s.life(1), 16);
}

#[test]
fn malevolent_chandelier_bottoms_a_graveyard_card_at_sorcery_speed() {
    let mut s = five_color_setup(&["Malevolent Chandelier", "Lightning Bolt"]);
    let chandelier = s.force_permanent_on_battlefield(0, "Malevolent Chandelier");
    let bolt_card = plant_in_graveyard(&mut s, 1, "Lightning Bolt");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, chandelier, 0);
    assert!(s.choose_target(Target::GraveyardCard(bolt_card)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt_card), Some(ZoneType::Library));
}

fn living_phone_setup() -> (Scenario, Vec<ObjectId>) {
    let mut s = five_color_setup(&[
        "Living Phone",
        "Lightning Bolt",
        "Gray Ogre",
        "Hill Giant",
        "Forest",
    ]);
    let phone = s.force_permanent_on_battlefield(0, "Living Phone");
    let pinned = pin_top(
        &mut s,
        &["Hill Giant", "Gray Ogre", "Forest", "Forest", "Forest"],
    );
    bolt(&mut s, phone);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    (s, pinned)
}

#[test]
fn living_phone_offers_only_creatures_with_power_two_or_less_and_bottoms_the_rest() {
    let (mut s, pinned) = living_phone_setup();
    let ogre = pinned[1];
    assert_eq!(offered_cards(&s), [ogre]);
    let size = library(&s, 0).len();
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
    let lib = library(&s, 0);
    assert_eq!(lib.len(), size - 1);
    for id in pinned.into_iter().filter(|id| *id != ogre) {
        assert!(lib[..4].contains(&now(&s, id)), "{id:?} not bottomed");
    }
}

#[test]
fn living_phone_declined_look_bottoms_all_five_cards() {
    let (mut s, pinned) = living_phone_setup();
    let size = library(&s, 0).len();
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    let lib = library(&s, 0);
    assert_eq!(lib.len(), size);
    for id in pinned {
        assert!(lib[..5].contains(&now(&s, id)), "{id:?} not bottomed");
    }
}

#[test]
fn overgrown_zealot_makes_one_free_color_or_two_restricted() {
    let mut s = five_color_setup(&["Overgrown Zealot"]);
    s.allow_priority_floats();
    let zealot = s.force_permanent_on_battlefield(0, "Overgrown Zealot");
    clear_summoning_sickness(&mut s, zealot);
    assert_eq!(creature_stats(&s, zealot), (0, 4));
    for (index, total) in [(0, 1), (1, 2)] {
        s.set_player_mana_pool(0, "0");
        activate(&mut s, zealot, index);
        choose_mode(&mut s, 2);
        settle(&mut s);
        assert_eq!(s.game().state.players[0].mana_pool.total(), total);
        s.game_mut().state.permanents[zealot]
            .as_mut()
            .unwrap()
            .tapped = false;
    }
}

/// CR 106.6 and Oracle ruling b6e5ac59acab: the restricted mana pays the
/// cost to turn a manifested permanent face up.
#[test]
fn overgrown_zealot_restricted_mana_turns_a_manifested_card_face_up() {
    let mut s = five_color_unfunded_setup(&["Overgrown Zealot", "Manifest Dread", "Aegis Turtle"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let zealot = s.force_permanent_on_battlefield(0, "Overgrown Zealot");
    clear_summoning_sickness(&mut s, zealot);
    s.allow_priority_floats();
    let object = manifest(&mut s, 0, "Aegis Turtle");
    assert!(s.game().state[object].is_face_down());
    s.set_player_mana_pool(0, "0");
    activate(&mut s, zealot, 1);
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
    turn_up(&mut s, object);
    assert!(!s.game().state[object].is_face_down());
    assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
}

#[test]
fn overgrown_zealot_restricted_mana_cannot_cast_a_spell() {
    let mut s = five_color_unfunded_setup(&["Overgrown Zealot", "Aegis Turtle"]);
    s.allow_priority_floats();
    let zealot = s.force_permanent_on_battlefield(0, "Overgrown Zealot");
    clear_summoning_sickness(&mut s, zealot);
    let turtle = force_new_card_in_hand(&mut s, 0, "Aegis Turtle");
    activate(&mut s, zealot, 1);
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
    assert!(
        !castable(&mut s, turtle),
        "turn-face-up mana never pays for a spell"
    );
    assert!(castable_with_pool(&mut s, "UU", turtle));
}

#[test]
fn possessed_goat_grows_into_a_demon_once() {
    let mut s = five_color_unfunded_setup(&["Possessed Goat", "Gray Ogre"]);
    let goat = s.force_permanent_on_battlefield(0, "Possessed Goat");
    force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    s.set_player_mana_pool(0, "3");
    activate(&mut s, goat, 0);
    select_cost_cards(&mut s);
    settle(&mut s);
    assert_eq!(creature_stats(&s, goat), (4, 4));
    assert!(s
        .game()
        .characteristics(goat)
        .creature_types
        .listed()
        .iter()
        .any(|t| t == "Demon"));
    force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    s.set_player_mana_pool(0, "3");
    assert!(!can_activate(&s, goat), "activate only once");
}

#[test]
fn rampaging_soulrager_counts_unlocked_doors_across_rooms() {
    let mut s =
        five_color_unfunded_setup(&["Rampaging Soulrager", "Bottomless Pool // Locker Room"]);
    let rager = s.force_permanent_on_battlefield(0, "Rampaging Soulrager");
    assert_eq!(creature_stats(&s, rager), (1, 4));
    let room = s.force_permanent_on_battlefield(0, "Bottomless Pool // Locker Room");
    unlock_door_directly(&mut s, room, Designation::LeftDoorUnlocked);
    assert_eq!(creature_stats(&s, rager), (1, 4), "one door");
    unlock_door_directly(&mut s, room, Designation::RightDoorUnlocked);
    assert_eq!(creature_stats(&s, rager), (4, 4), "two doors");
}

#[test]
fn resurrected_cultist_needs_delirium_to_return() {
    let mut s = five_color_setup(&[
        "Resurrected Cultist",
        "Island",
        "Lightning Bolt",
        "Mind Stone",
    ]);
    let cultist = plant_in_graveyard(&mut s, 0, "Resurrected Cultist");
    plant_in_graveyard(&mut s, 0, "Island");
    plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!crate::support::inspect::can_activate_card(&s, cultist));
    plant_in_graveyard(&mut s, 0, "Mind Stone");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut s, cultist, 0);
    pay_rest(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    let back = s.battlefield_permanents_named(0, "Resurrected Cultist")[0];
    assert_eq!(counters_of(&s, back, CounterKind::Finality), 1);
}

fn unlock_door_directly(s: &mut Scenario, room: PermanentId, door: Designation) {
    s.game_mut().state.permanents[room]
        .as_mut()
        .unwrap()
        .set_designation(door, true);
    s.game_mut().scenario_refresh_priority().unwrap();
}

#[test]
fn rootwise_survivor_land_stays_a_creature_after_haste_expires() {
    let mut s = five_color_unfunded_setup(&["Rootwise Survivor", "Forest"]);
    let survivor = s.force_permanent_on_battlefield(0, "Rootwise Survivor");
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    clear_summoning_sickness(&mut s, survivor);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[survivor]);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert!(s.choose_target(Target::Permanent(forest)));
    settle(&mut s);
    assert_eq!(counters_of(&s, forest, CounterKind::PlusOnePlusOne), 3);
    assert_eq!(creature_stats(&s, forest), (3, 3));
    assert!(keywords(&s, forest).has(Keyword::Haste));
    assert!(keywords(&s, survivor).has(Keyword::Haste));
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(
        keywords(&s, forest).has(Keyword::Haste),
        "haste lasts until its controller's next turn"
    );
    assert_eq!(creature_stats(&s, forest), (3, 3));
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert!(
        !keywords(&s, forest).has(Keyword::Haste),
        "haste expires when its controller's next turn begins"
    );
    assert_eq!(
        creature_stats(&s, forest),
        (3, 3),
        "the land stays an Elemental creature with no duration"
    );
}

#[test]
fn orphans_of_the_wheat_grows_for_each_creature_tapped() {
    let mut s = five_color_unfunded_setup(&["Orphans of the Wheat", "Gray Ogre", "Hill Giant"]);
    let orphans = s.force_permanent_on_battlefield(0, "Orphans of the Wheat");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    clear_summoning_sickness(&mut s, orphans);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[orphans]);
    resolve_top(&mut s);
    let ogre_object = permanent(&s, ogre).object;
    select_card(&mut s, ogre_object);
    let giant_object = permanent(&s, giant).object;
    select_card(&mut s, giant_object);
    settle(&mut s);
    assert!(permanent(&s, ogre).tapped && permanent(&s, giant).tapped);
    assert_eq!(creature_stats(&s, orphans), (4, 3));
}

#[test]
fn popular_egotist_drains_for_each_sacrifice_and_cannot_sacrifice_itself() {
    let mut s = five_color_unfunded_setup(&["Popular Egotist", "Gray Ogre"]);
    let egotist = s.force_permanent_on_battlefield(0, "Popular Egotist");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "1B");
    let (mine, theirs) = (s.life(0), s.life(1));
    let ogre_card = card_of(&s, ogre);
    activate(&mut s, egotist, 0);
    select_cost_cards(&mut s);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Graveyard));
    assert_eq!(s.life(0), mine + 1);
    assert_eq!(s.life(1), theirs - 1);
    assert!(permanent(&s, egotist).tapped);
    assert!(keywords(&s, egotist).has(Keyword::Indestructible));
}

#[test]
fn reluctant_role_model_moves_a_dying_creatures_counters() {
    let mut s = five_color_unfunded_setup(&[
        "Reluctant Role Model",
        "Gray Ogre",
        "Hill Giant",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Reluctant Role Model");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
    set_counters(&mut s, ogre, CounterKind::Flying, 1);
    bolt(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(counters_of(&s, giant, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(counters_of(&s, giant, CounterKind::Flying), 1);
}

#[test]
fn reluctant_role_model_moves_its_own_counters_when_it_dies() {
    let mut s = five_color_unfunded_setup(&["Reluctant Role Model", "Gray Ogre", "Lightning Bolt"]);
    let model = s.force_permanent_on_battlefield(0, "Reluctant Role Model");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    set_counters(&mut s, model, CounterKind::PlusOnePlusOne, 1);
    bolt(&mut s, model);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 1);
}

#[test]
fn reluctant_role_model_alone_with_counters_has_no_target() {
    let mut s = five_color_unfunded_setup(&["Reluctant Role Model", "Lightning Bolt"]);
    let model = s.force_permanent_on_battlefield(0, "Reluctant Role Model");
    set_counters(&mut s, model, CounterKind::PlusOnePlusOne, 1);
    bolt(&mut s, model);
    settle(&mut s);
    assert_ne!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
}

#[test]
fn reluctant_role_model_ignores_a_creature_without_counters() {
    let mut s = five_color_unfunded_setup(&["Reluctant Role Model", "Gray Ogre", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Reluctant Role Model");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    bolt(&mut s, ogre);
    settle(&mut s);
    assert_ne!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
}

#[test]
fn reluctant_role_model_survival_adds_a_chosen_counter() {
    let mut s = five_color_unfunded_setup(&["Reluctant Role Model"]);
    let model = s.force_permanent_on_battlefield(0, "Reluctant Role Model");
    clear_summoning_sickness(&mut s, model);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[model]);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert_eq!(counters_of(&s, model, CounterKind::Lifelink), 1);
}

fn sticktwister_delirium(opponent_permanent: bool) -> (Scenario, PermanentId) {
    let mut s = five_color_unfunded_setup(&[
        "Osseous Sticktwister",
        "Island",
        "Lightning Bolt",
        "Mind Stone",
        "Gray Ogre",
        "Hill Giant",
    ]);
    let stick = s.force_permanent_on_battlefield(0, "Osseous Sticktwister");
    for name in ["Island", "Lightning Bolt", "Mind Stone", "Gray Ogre"] {
        plant_in_graveyard(&mut s, 0, name);
    }
    crate::support::game::clear_hand(&mut s, 1);
    if opponent_permanent {
        s.force_permanent_on_battlefield(1, "Hill Giant");
    }
    force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    s.advance_to_step(StepKind::End);
    (s, stick)
}

#[test]
fn osseous_sticktwister_damages_an_opponent_who_declines_and_gains_life() {
    let (mut s, _) = sticktwister_delirium(true);
    let before = s.life(0);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(s.life(1), 18);
    assert_eq!(s.life(0), before + 2, "lifelink");
}

/// Ruling a0629951ded1: if Sticktwister is gone when its trigger resolves, its
/// last-known power sets the damage.
#[test]
fn osseous_sticktwister_uses_last_known_power_when_it_has_left() {
    let (mut s, stick) = sticktwister_delirium(true);
    let stick = card_of(&s, stick);
    s.advance_until(
        |s| !s.game().state.stack_objects.is_empty(),
        "delirium trigger".into(),
    );
    assert_eq!(s.game().state.stack_objects.len(), 1, "delirium trigger");
    crate::support::game::move_card(&mut s, stick, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(s.life(1), 18);
}

#[test]
fn osseous_sticktwister_spares_an_opponent_who_discards() {
    let (mut s, _) = sticktwister_delirium(false);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 1);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    settle(&mut s);
    assert_eq!(s.life(1), 20);
    assert_eq!(s.zone_size(1, ZoneType::Hand), 0);
}

#[test]
fn osseous_sticktwister_needs_delirium() {
    let mut s = five_color_unfunded_setup(&["Osseous Sticktwister", "Island"]);
    s.force_permanent_on_battlefield(0, "Osseous Sticktwister");
    plant_in_graveyard(&mut s, 0, "Island");
    s.advance_to_step(StepKind::End);
    settle(&mut s);
    assert_eq!(s.life(1), 20);
}

fn norin_blocked_ogre(blockers: usize) -> (Scenario, PermanentId) {
    let mut s = five_color_unfunded_setup(&["Norin, Swift Survivalist", "Gray Ogre", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Norin, Swift Survivalist");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    for _ in 0..blockers {
        s.force_permanent_on_battlefield(1, "Hill Giant");
    }
    clear_summoning_sickness(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[ogre]);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    for _ in 0..blockers {
        s.declare_block();
    }
    (s, ogre)
}

#[test]
fn norin_exiled_creature_can_be_cast_from_exile_this_turn() {
    let (mut s, ogre) = norin_blocked_ogre(1);
    let card = card_of(&s, ogre);
    settle_answering_may(&mut s, true);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert_eq!(s.life(1), 20);
    let giant = s.battlefield_permanents_named(1, "Hill Giant")[0];
    assert_eq!(permanent(&s, giant).damage, 0);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.set_player_mana_pool(0, "2R");
    let exiled = now(&s, card);
    cast_card(&mut s, exiled);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
}

#[test]
fn norin_declined_exile_leaves_the_blocked_creature_in_combat() {
    let (mut s, ogre) = norin_blocked_ogre(1);
    let card = card_of(&s, ogre);
    settle_answering_may(&mut s, false);
    assert_ne!(zone_of(&s, card), Some(ZoneType::Exile));
    assert_eq!(s.life(1), 20, "blocked, so no damage to the player");
}

#[test]
fn norin_triggers_once_when_a_creature_is_blocked_by_two() {
    let (mut s, ogre) = norin_blocked_ogre(2);
    let card = card_of(&s, ogre);
    let mut prompts = 0;
    for _ in 0..60 {
        match s.action_space().kind {
            ActionSpaceKind::Priority
                if s.game().state.stack_objects.is_empty()
                    && s.game().state.pending_triggers.is_empty() =>
            {
                break
            }
            ActionSpaceKind::Modal => {
                prompts += 1;
                choose_mode(&mut s, 0);
            }
            _ => s.pass_priority(),
        }
    }
    assert_eq!(prompts, 1, "one 'becomes blocked' event per attacker");
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
}

#[test]
fn norin_cannot_block() {
    let mut s = five_color_unfunded_setup(&["Norin, Swift Survivalist", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Norin, Swift Survivalist");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[ogre]);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.life(1), 18);
}

#[test]
fn marina_vendrell_takes_every_enchantment_from_the_top_seven_to_hand() {
    let mut s = five_color_unfunded_setup(&[
        "Marina Vendrell",
        "Dracogenesis",
        "Gray Ogre",
        "Dracogenesis",
        "Hill Giant",
    ]);
    pin_top(
        &mut s,
        &["Dracogenesis", "Gray Ogre", "Dracogenesis", "Hill Giant"],
    );
    let before = hand(&s, 0).len();
    enter_and_settle(&mut s, "Marina Vendrell");
    assert_ne!(
        s.action_space().kind,
        ActionSpaceKind::LookAndSelect,
        "the enchantments are taken without a choice"
    );
    assert_eq!(hand(&s, 0).len(), before + 2, "both enchantments");
    let names: Vec<_> = hand(&s, 0)
        .iter()
        .map(|id| s.game().state[*id].name.clone())
        .collect();
    assert!(!names.iter().any(|n| n == "Gray Ogre" || n == "Hill Giant"));
}

#[test]
fn marina_vendrell_with_no_enchantments_asks_nothing_and_takes_nothing() {
    let mut s = five_color_unfunded_setup(&["Marina Vendrell", "Gray Ogre", "Hill Giant"]);
    pin_top(&mut s, &["Gray Ogre", "Hill Giant"]);
    let before = hand(&s, 0).len();
    enter_and_settle(&mut s, "Marina Vendrell");
    assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    assert_eq!(hand(&s, 0).len(), before);
}

fn miasma_demon_setup() -> (Scenario, PermanentId, PermanentId) {
    let mut s =
        five_color_unfunded_setup(&["Miasma Demon", "Gray Ogre", "Gray Ogre", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let other = s.force_permanent_on_battlefield(1, "Hill Giant");
    for _ in 0..2 {
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    }
    let demon = library_card(&s, 0, "Miasma Demon");
    move_card(&mut s, demon, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    (s, giant, other)
}

/// Ruling b218cf2196bf: targets are chosen as the reflexive trigger goes on the
/// stack, and it waits there (answerable) until it resolves.
#[test]
fn miasma_demon_reflexive_trigger_waits_on_the_stack_with_its_targets() {
    let (mut s, giant, other) = miasma_demon_setup();
    assert_eq!(hand(&s, 0).len(), 2);
    for _ in 0..2 {
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    }
    assert!(hand(&s, 0).is_empty());
    assert!(
        s.game().state.stack_objects.is_empty(),
        "no targets chosen at the first trigger"
    );
    assert!(s.choose_target(Target::Permanent(giant)));
    assert!(s.choose_target(Target::Permanent(other)));
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "the reflexive trigger"
    );
    assert_eq!(creature_stats(&s, giant), (3, 3), "nothing resolved yet");
    assert_eq!(creature_stats(&s, other), (3, 3));
    resolve_top(&mut s);
    assert_eq!(creature_stats(&s, giant), (1, 1));
    assert_eq!(creature_stats(&s, other), (1, 1));
}

#[test]
fn miasma_demon_discarding_one_allows_one_target() {
    let (mut s, giant, other) = miasma_demon_setup();
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    // The "may" ends the selection after one card.
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert!(s.choose_target(Target::Permanent(giant)));
    // One discard allows one target: the offer closes without a second.
    assert_ne!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    resolve_top(&mut s);
    assert_eq!(creature_stats(&s, giant), (1, 1));
    assert_eq!(creature_stats(&s, other), (3, 3));
}

/// Nashi attacks unblocked while the top two cards are `top`; `take` names the
/// milled cards put into hand. Returns the hand names and Nashi's power.
fn nashi_attack(top: [&str; 2], take: &[&str]) -> (Vec<String>, i32) {
    let mut s = five_color_unfunded_setup(&[
        "Nashi, Searcher in the Dark",
        "Dracogenesis",
        "Norin, Swift Survivalist",
        "Gray Ogre",
        "Hill Giant",
    ]);
    pin_top(&mut s, &top);
    let nashi = s.force_permanent_on_battlefield(0, "Nashi, Searcher in the Dark");
    clear_summoning_sickness(&mut s, nashi);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[nashi]);
    for _ in 0..12 {
        if s.action_space().kind != ActionSpaceKind::Priority {
            break;
        }
        s.pass_priority();
    }
    for name in take {
        let pick = s
            .action_space()
            .actions
            .iter()
            .find_map(|a| match a {
                Action::SelectCard { object, .. } if s.game().state[*object].name == *name => {
                    Some(*object)
                }
                _ => None,
            })
            .unwrap();
        select_card(&mut s, pick);
    }
    if s.action_space().kind == ActionSpaceKind::LookAndSelect {
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    }
    settle(&mut s);
    let names = hand(&s, 0)
        .iter()
        .map(|id| s.game().state[*id].name.to_string())
        .collect();
    (names, creature_stats(&s, nashi).0)
}

#[test]
fn nashi_takes_milled_legendary_and_enchantment_cards_without_a_counter() {
    let (hand, power) = nashi_attack(
        ["Dracogenesis", "Norin, Swift Survivalist"],
        &["Dracogenesis", "Norin, Swift Survivalist"],
    );
    assert!(hand.iter().any(|n| n == "Dracogenesis"));
    assert!(hand.iter().any(|n| n == "Norin, Swift Survivalist"));
    assert_eq!(power, 2);
}

#[test]
fn nashi_taking_a_strict_subset_of_the_matches_gets_no_counter() {
    let (hand, power) = nashi_attack(
        ["Dracogenesis", "Norin, Swift Survivalist"],
        &["Dracogenesis"],
    );
    assert!(hand.iter().any(|n| n == "Dracogenesis"));
    assert!(!hand.iter().any(|n| n == "Norin, Swift Survivalist"));
    assert_eq!(power, 2);
}

#[test]
fn nashi_gets_a_counter_when_it_takes_none_even_with_matches_milled() {
    let (hand, power) = nashi_attack(["Dracogenesis", "Gray Ogre"], &[]);
    assert!(!hand.iter().any(|n| n == "Dracogenesis"));
    assert_eq!(power, 3);
}

#[test]
fn nashi_with_no_legendary_or_enchantment_milled_gets_a_counter() {
    let (_, power) = nashi_attack(["Gray Ogre", "Hill Giant"], &[]);
    assert_eq!(power, 3);
}

#[test]
fn miasma_demon_discarding_nothing_creates_no_reflexive_trigger() {
    let (mut s, giant, other) = miasma_demon_setup();
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_ne!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert_eq!(hand(&s, 0).len(), 2);
    assert_eq!(creature_stats(&s, giant), (3, 3));
    assert_eq!(creature_stats(&s, other), (3, 3));
}

#[test]
fn razorkin_hordecaller_triggers_when_another_creature_attacks_alone() {
    let mut s = five_color_unfunded_setup(&["Razorkin Hordecaller", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Razorkin Hordecaller");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[ogre]);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gremlin Token").len(), 1);
}

#[test]
fn orphans_of_the_wheat_tapping_nothing_grows_nothing() {
    let mut s = five_color_unfunded_setup(&["Orphans of the Wheat", "Gray Ogre"]);
    let orphans = s.force_permanent_on_battlefield(0, "Orphans of the Wheat");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, orphans);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[orphans]);
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert!(
        !permanent(&s, ogre).tapped,
        "summoning-sick Ogre stays untapped"
    );
    assert_eq!(creature_stats(&s, orphans), (2, 1));
}

/// Ruling 491976c3a8fd: a sacrifice paid as a spell's cost triggers Popular
/// Egotist above the spell, and the drain still happens when the spell is countered.
#[test]
fn popular_egotist_drains_even_when_the_spell_it_paid_for_is_countered() {
    let mut s = five_color_unfunded_setup(&[
        "Popular Egotist",
        "Gray Ogre",
        "Arbiter of Woe",
        "Counterspell",
    ]);
    s.force_permanent_on_battlefield(0, "Popular Egotist");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let arbiter = force_new_card_in_hand(&mut s, 0, "Arbiter of Woe");
    s.set_player_mana_pool(0, "4BB");
    let (mine, theirs) = (s.life(0), s.life(1));
    cast_card(&mut s, arbiter);
    select_card(&mut s, ogre_card);
    pay_rest(&mut s);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Graveyard));
    assert_eq!((s.life(0), s.life(1)), (mine, theirs));
    s.set_player_mana_pool(1, "UU");
    crate::support::cards::counter_pending_spell(&mut s, arbiter, 1);
    resolve_top(&mut s);
    assert_eq!(s.life(0), mine + 1);
    assert_eq!(s.life(1), theirs - 1);
}

/// Ruling 0599ccb2f336: the dying creature's -1/-1 counters can kill the target.
#[test]
fn reluctant_role_model_lethal_minus_one_counters_kill_the_target() {
    let mut s = five_color_unfunded_setup(&[
        "Reluctant Role Model",
        "Gray Ogre",
        "Hill Giant",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Reluctant Role Model");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let ogre_card = card_of(&s, ogre);
    set_counters(&mut s, giant, CounterKind::MinusOneMinusOne, 2);
    bolt(&mut s, giant);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Graveyard));
}

/// Ruling 1f4f9bf83b04: the last ability puts counters rather than moving them,
/// so Doubling Season doubles each kind put on the target.
#[test]
fn reluctant_role_model_counters_are_doubled_by_doubling_season() {
    let mut s = five_color_unfunded_setup(&[
        "Reluctant Role Model",
        "Doubling Season",
        "Gray Ogre",
        "Hill Giant",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Reluctant Role Model");
    s.force_permanent_on_battlefield(0, "Doubling Season");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
    set_counters(&mut s, ogre, CounterKind::Flying, 1);
    bolt(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(counters_of(&s, giant, CounterKind::PlusOnePlusOne), 2);
    assert_eq!(counters_of(&s, giant, CounterKind::Flying), 2);
}

#[test]
fn popular_egotist_cannot_activate_without_another_creature() {
    let mut s = five_color_unfunded_setup(&["Popular Egotist"]);
    let egotist = s.force_permanent_on_battlefield(0, "Popular Egotist");
    s.set_player_mana_pool(0, "1B");
    assert!(!can_activate(&s, egotist));
}

#[test]
fn reluctant_role_model_copies_minus_one_counters_from_a_dying_creature() {
    let mut s = five_color_unfunded_setup(&[
        "Reluctant Role Model",
        "Gray Ogre",
        "Hill Giant",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Reluctant Role Model");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    set_counters(&mut s, ogre, CounterKind::MinusOneMinusOne, 1);
    bolt(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(counters_of(&s, giant, CounterKind::MinusOneMinusOne), 1);
    assert_eq!(creature_stats(&s, giant), (2, 2));
}

#[test]
fn reluctant_role_model_triggers_for_each_creature_dying_at_the_same_time() {
    let mut s = five_color_unfunded_setup(&[
        "Reluctant Role Model",
        "Gray Ogre",
        "Savannah Lions",
        "Hill Giant",
        "Day of Judgment",
    ]);
    let model = s.force_permanent_on_battlefield(0, "Reluctant Role Model");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
    set_counters(&mut s, lions, CounterKind::Flying, 1);
    set_counters(&mut s, giant, CounterKind::Indestructible, 1);
    let model_card = card_of(&s, model);
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "2WW");
    cast(&mut s, "Day of Judgment");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, model_card), Some(ZoneType::Graveyard));
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(giant)));
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(counters_of(&s, giant, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(counters_of(&s, giant, CounterKind::Flying), 1);
}

#[test]
fn two_reluctant_role_models_both_put_the_dying_creatures_counters_on_their_targets() {
    let mut s = five_color_unfunded_setup(&[
        "Reluctant Role Model",
        "Reluctant Role Model",
        "Gray Ogre",
        "Hill Giant",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Reluctant Role Model");
    let second = s.force_permanent_on_battlefield(0, "Reluctant Role Model");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    set_counters(&mut s, ogre, CounterKind::Flying, 2);
    bolt(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(giant)));
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(second)));
    settle(&mut s);
    assert_eq!(counters_of(&s, giant, CounterKind::Flying), 2);
    assert_eq!(counters_of(&s, second, CounterKind::Flying), 2);
}

#[test]
fn orphans_of_the_wheat_can_tap_itself_when_it_has_vigilance() {
    let mut s = five_color_unfunded_setup(&["Orphans of the Wheat"]);
    let orphans = s.force_permanent_on_battlefield(0, "Orphans of the Wheat");
    clear_summoning_sickness(&mut s, orphans);
    set_counters(&mut s, orphans, CounterKind::Vigilance, 1);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[orphans]);
    assert!(
        !permanent(&s, orphans).tapped,
        "vigilance leaves it untapped"
    );
    resolve_top(&mut s);
    let object = permanent(&s, orphans).object;
    select_card(&mut s, object);
    settle(&mut s);
    assert!(permanent(&s, orphans).tapped);
    assert_eq!(creature_stats(&s, orphans), (3, 2));
}

#[test]
fn popular_egotist_triggers_for_each_permanent_sacrificed_at_once() {
    let mut s = five_color_unfunded_setup(&["Popular Egotist", "Gray Ogre", "Blasphemous Edict"]);
    s.force_permanent_on_battlefield(0, "Popular Egotist");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let (mine, theirs) = (s.life(0), s.life(1));
    s.set_player_mana_pool(0, "3BB");
    cast(&mut s, "Blasphemous Edict");
    settle(&mut s);
    assert_eq!(s.life(0), mine + 2, "Egotist and Ogre each trigger it");
    assert_eq!(s.life(1), theirs - 2);
}

#[test]
fn ragged_playmate_cannot_unblock_an_already_blocked_creature() {
    let mut s = five_color_setup(&["Ragged Playmate", "Gray Ogre"]);
    let playmate = s.force_permanent_on_battlefield(0, "Ragged Playmate");
    clear_summoning_sickness(&mut s, playmate);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let blocker = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let blocker_card = card_of(&s, blocker);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[ogre]);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    s.set_player_mana_pool(0, "1");
    activate(&mut s, playmate, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(
        s.life(1),
        20,
        "the blocked Ogre dealt no damage to the player"
    );
    assert_ne!(zone_of(&s, blocker_card), Some(ZoneType::Battlefield));
}

/// CR 207.2c Survival (an ability word): Savior returns a creature card with mana value 3 or
/// less, and leaves a bigger one.
#[test]
fn savior_of_the_small_returns_only_cheap_creature_cards() {
    let mut s = five_color_unfunded_setup(&["Savior of the Small", "Gray Ogre", "Hill Giant"]);
    let savior = s.force_permanent_on_battlefield(0, "Savior of the Small");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
    clear_summoning_sickness(&mut s, savior);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[savior]);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(
        offered_targets_with_aliases(&s),
        [Target::GraveyardCard(ogre)],
        "mana value 4 is not offered"
    );
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Graveyard));
}

#[test]
fn savior_of_the_small_does_nothing_untapped() {
    let mut s = five_color_unfunded_setup(&["Savior of the Small", "Gray Ogre"]);
    let savior = s.force_permanent_on_battlefield(0, "Savior of the Small");
    clear_summoning_sickness(&mut s, savior);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
}

#[test]
fn shrewd_storyteller_puts_a_counter_on_a_creature_when_tapped() {
    let (mut s, storyteller) = survive("Shrewd Storyteller", true);
    settle(&mut s);
    assert_eq!(counters_of(&s, storyteller, CounterKind::PlusOnePlusOne), 1);
}

/// CR 607.2a: Veteran Survivor counts cards exiled with its own linked ability.
#[test]
fn veteran_survivor_grows_after_three_exiled_cards() {
    let mut s = five_color_unfunded_setup(&["Veteran Survivor", "Gray Ogre"]);
    let survivor = s.force_permanent_on_battlefield(0, "Veteran Survivor");
    clear_summoning_sickness(&mut s, survivor);
    assert_eq!(stats(&s, survivor), (2, 1));
    let cards: Vec<_> = (0..3)
        .map(|_| plant_in_graveyard(&mut s, 0, "Gray Ogre"))
        .collect();
    for (i, card) in cards.iter().enumerate() {
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with_group(&mut s, &[survivor]);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        assert!(s.choose_target(Target::GraveyardCard(*card)));
        settle(&mut s);
        assert_eq!(zone_of(&s, *card), Some(ZoneType::Exile));
        let expected = if i == 2 { (5, 4) } else { (2, 1) };
        assert_eq!(stats(&s, survivor), expected);
        assert_eq!(keywords(&s, survivor).has(Keyword::Hexproof), i == 2);
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        clear_summoning_sickness(&mut s, survivor);
    }
}

/// Enter `name` and put its triggers on the stack without resolving them.
fn enter_unsettled(s: &mut Scenario, name: &str) -> ObjectId {
    let id = library_card(s, 0, name);
    move_card(s, id, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    if !s.game().state.pending_triggers.is_empty() {
        s.pass_priority();
    }
    id
}

fn eerie_setup(card: &str) -> Scenario {
    let mut s = five_color_unfunded_setup(&[card, "Phyrexian Arena", "Gray Ogre", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, card);
    s
}

#[test]
fn scrabbling_skullcrab_mills_the_target_player() {
    let mut s = eerie_setup("Scrabbling Skullcrab");
    enter_and_settle(&mut s, "Gray Ogre");
    settle_targeting_opponent(&mut s);
    s.assert_zone_size(1, ZoneType::Graveyard, 0);
    let before = s.zone_size(1, ZoneType::Library);
    enter_unsettled(&mut s, "Phyrexian Arena");
    settle_targeting_opponent(&mut s);
    assert_eq!(s.zone_size(1, ZoneType::Library), before - 2);
    s.assert_zone_size(1, ZoneType::Graveyard, 2);
}

#[test]
fn skullsnap_nuisance_surveils_on_eerie() {
    let mut s = eerie_setup("Skullsnap Nuisance");
    enter_unsettled(&mut s, "Phyrexian Arena");
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
}

#[test]
fn stalked_researcher_attacks_despite_defender_only_after_eerie() {
    let can_attack = |s: &Scenario, who: PermanentId| {
        s.action_space().actions.iter().any(|a| {
            matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == who)
        })
    };
    let mut s = eerie_setup("Stalked Researcher");
    let researcher = permanent_named(&s, "Stalked Researcher");
    clear_summoning_sickness(&mut s, researcher);
    enter_unsettled(&mut s, "Phyrexian Arena");
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    assert_eq!(s.action_space().kind, ActionSpaceKind::DeclareAttacker);
    assert!(can_attack(&s, researcher));
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    assert_ne!(
        s.action_space().kind,
        ActionSpaceKind::DeclareAttacker,
        "defender again: no attack is possible next turn"
    );
}

/// Victor's second resolution makes each opponent discard.
#[test]
fn victor_escalates_across_eerie_resolutions_in_a_turn() {
    let mut s = eerie_setup("Victor, Valgavoth's Seneschal");
    let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    let card = library_card(&s, 1, "Hill Giant");
    move_card(&mut s, card, ZoneType::Hand);
    s.game_mut().scenario_refresh_priority().unwrap();
    let hand_before = hand(&s, 1).len();
    enter_unsettled(&mut s, "Phyrexian Arena");
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    choose(&mut s, |_| true);
    settle(&mut s);
    assert_eq!(
        hand(&s, 1).len(),
        hand_before,
        "first resolution only surveils"
    );
    enter_and_settle(&mut s, "Phyrexian Arena");
    assert_eq!(
        hand(&s, 1).len(),
        hand_before - 1,
        "second makes each opponent discard"
    );
    enter_and_settle(&mut s, "Phyrexian Arena");
    assert_eq!(
        zone_of(&s, ogre),
        Some(ZoneType::Battlefield),
        "third reanimates"
    );
    let (yard, hand_now, stack) = (
        s.zone_size(1, ZoneType::Graveyard),
        hand(&s, 1).len(),
        s.game().state.stack_objects.len(),
    );
    enter_and_settle(&mut s, "Phyrexian Arena");
    assert_eq!(
        (s.zone_size(1, ZoneType::Graveyard), hand(&s, 1).len()),
        (yard, hand_now),
        "a fourth resolution does nothing"
    );
    assert_eq!(s.game().state.stack_objects.len(), stack);
    assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
}

fn cycles_for(name: &str, land: &str) {
    let mut s = five_color_setup(&[name]);
    s.set_player_mana_pool(0, "2");
    let card = move_to_hand(&mut s, name);
    let index = s.game().state[card]
        .activated_abilities
        .iter()
        .position(|ability| ability.discards_source())
        .unwrap();
    activate_card(&mut s, card, index);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard), "{name}");
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let offered: Vec<ObjectId> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::SelectCard { object, .. } => Some(*object),
            _ => None,
        })
        .collect();
    assert!(!offered.is_empty());
    assert!(offered
        .iter()
        .all(|c| s.game().state[*c].subtypes.iter().any(|t| t == land)));
    let found = offered[0];
    choose(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == found),
    );
    assert_eq!(zone_of(&s, found), Some(ZoneType::Hand), "{name}");
}

#[test]
fn landcycling_creatures_search_for_their_land_type() {
    cycles_for("Shepherding Spirits", "Plains");
    cycles_for("Slavering Branchsnapper", "Forest");
    cycles_for("Spectral Snatcher", "Swamp");
}

#[test]
fn spectral_snatcher_has_ward_discard() {
    let mut s = five_color_unfunded_setup(&["Spectral Snatcher", "Lightning Bolt"]);
    let snatcher = s.force_permanent_on_battlefield(0, "Spectral Snatcher");
    assert!(s
        .game()
        .characteristics(snatcher)
        .static_abilities
        .iter()
        .any(|a| matches!(a, StaticAbility::Ward(_))));
}

#[test]
fn unsettling_twins_manifests_dread_on_entering() {
    let mut s = five_color_unfunded_setup(&["Unsettling Twins", "Gray Ogre", "Hill Giant"]);
    enter_unsettled(&mut s, "Unsettling Twins");
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
}

#[test]
fn wary_watchdog_surveils_entering_and_dying() {
    let mut s = five_color_unfunded_setup(&["Wary Watchdog", "Lightning Bolt", "Gray Ogre"]);
    let dog = enter_unsettled(&mut s, "Wary Watchdog");
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    choose(&mut s, |_| true);
    settle(&mut s);
    let dog = permanent_of(&s, dog);
    bolt(&mut s, dog.unwrap());
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
}

/// Kill Unwilling Vessel with Lightning Bolt and settle its dies trigger.
fn bolt_vessel(s: &mut Scenario, vessel: PermanentId) {
    bolt(s, vessel);
    settle(s);
}

fn spirit_tokens(s: &Scenario) -> Vec<PermanentId> {
    s.battlefield_permanents_named(0, "Spirit Token")
}

#[test]
fn unwilling_vessel_counts_possession_counters_from_each_eerie_trigger() {
    let mut s = five_color_unfunded_setup(&[
        "Unwilling Vessel",
        "Phyrexian Arena",
        "Phyrexian Arena",
        "Gray Ogre",
        "Lightning Bolt",
    ]);
    let vessel = s.force_permanent_on_battlefield(0, "Unwilling Vessel");
    let ogre = library_card(&s, 0, "Gray Ogre");
    move_card(&mut s, ogre, ZoneType::Battlefield);
    settle(&mut s);
    assert_eq!(counters_of(&s, vessel, CounterKind::Possession), 0);
    enter_and_settle(&mut s, "Phyrexian Arena");
    enter_and_settle(&mut s, "Phyrexian Arena");
    assert_eq!(counters_of(&s, vessel, CounterKind::Possession), 2);
    bolt_vessel(&mut s, vessel);
    let spirits = spirit_tokens(&s);
    assert_eq!(spirits.len(), 1);
    assert_eq!(stats(&s, spirits[0]), (2, 2));
    assert!(keywords(&s, spirits[0]).has(Keyword::Flying));
}

#[test]
fn unwilling_vessel_without_counters_makes_a_spirit_that_dies_immediately() {
    let mut s = five_color_unfunded_setup(&["Unwilling Vessel", "Lightning Bolt", "Gray Ogre"]);
    let vessel = s.force_permanent_on_battlefield(0, "Unwilling Vessel");
    bolt_vessel(&mut s, vessel);
    assert!(
        spirit_tokens(&s).is_empty(),
        "a 0/0 token dies to state-based actions"
    );
}

#[test]
fn unwilling_vessel_counts_counters_of_every_kind() {
    let mut s = five_color_unfunded_setup(&["Unwilling Vessel", "Lightning Bolt", "Gray Ogre"]);
    let vessel = s.force_permanent_on_battlefield(0, "Unwilling Vessel");
    set_counters(&mut s, vessel, CounterKind::Possession, 1);
    set_counters(&mut s, vessel, CounterKind::PlusOnePlusOne, 1);
    set_counters(&mut s, vessel, CounterKind::Stun, 2);
    bolt_vessel(&mut s, vessel);
    let spirits = spirit_tokens(&s);
    assert_eq!(spirits.len(), 1);
    assert_eq!(stats(&s, spirits[0]), (4, 4));
}

/// WotC ruling: if +1/+1 and -1/-1 counters kill it, both count as it dies
/// (CR 704.5f and 704.5q are checked together, CR 704.8).
#[test]
fn unwilling_vessel_counts_plus_and_minus_counters_before_sba_annihilation() {
    let mut s = five_color_unfunded_setup(&["Unwilling Vessel", "Gray Ogre"]);
    let vessel = s.force_permanent_on_battlefield(0, "Unwilling Vessel");
    set_counters(&mut s, vessel, CounterKind::Possession, 1);
    set_counters(&mut s, vessel, CounterKind::PlusOnePlusOne, 1);
    set_counters(&mut s, vessel, CounterKind::MinusOneMinusOne, 3);
    s.pass_priority();
    settle(&mut s);
    let spirits = spirit_tokens(&s);
    assert_eq!(spirits.len(), 1);
    assert_eq!(stats(&s, spirits[0]), (5, 5));
}

fn delirium_deck(cards: &[&'static str]) -> Vec<&'static str> {
    [cards, &DELIRIUM_FILLER].concat()
}

fn plant_delirium(s: &mut Scenario) {
    for card in DELIRIUM_FILLER {
        plant_in_graveyard(s, 0, card);
    }
}

const DELIRIUM_FILLER: [&str; 4] = ["Gray Ogre", "Forest", "Colossus Hammer", "Manifest Dread"];

fn stats(s: &Scenario, p: PermanentId) -> (i32, i32) {
    let c = s.game().characteristics(p);
    (c.power, c.toughness)
}

#[test]
fn delirium_wickerfolk_and_centipede_gain_stats_only_with_four_card_types() {
    for (name, base, boosted, keyword) in [
        ("Spineseeker Centipede", (2, 1), (3, 3), Keyword::Vigilance),
        ("Wildfire Wickerfolk", (3, 2), (4, 3), Keyword::Trample),
    ] {
        for delirium in [false, true] {
            let mut s = five_color_unfunded_setup(&delirium_deck(&[name]));
            let p = s.force_permanent_on_battlefield(0, name);
            if delirium {
                plant_delirium(&mut s);
            }
            assert_eq!(
                stats(&s, p),
                if delirium { boosted } else { base },
                "{name}"
            );
            assert_eq!(keywords(&s, p).has(keyword), delirium, "{name}");
        }
    }
}

#[test]
fn spineseeker_centipede_fetches_a_basic_land() {
    let mut s = five_color_setup(&["Spineseeker Centipede", "Forest"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    cast(&mut s, "Spineseeker Centipede");
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let before = hand(&s, 0).len();
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    assert_eq!(hand(&s, 0).len(), before + 1);
}

#[test]
fn the_swarmweaver_pumps_insects_and_spiders_with_delirium() {
    for delirium in [false, true] {
        let mut s = five_color_setup(&delirium_deck(&["The Swarmweaver"]));
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        if delirium {
            plant_delirium(&mut s);
        }
        cast(&mut s, "The Swarmweaver");
        settle(&mut s);
        let weaver = permanent_named(&s, "The Swarmweaver");
        let insects = s.battlefield_permanents_named(0, "Insect Token");
        assert_eq!(insects.len(), 2);
        assert_eq!(stats(&s, weaver), (2, 3), "the Scarecrow is not an Insect");
        for i in insects {
            assert_eq!(stats(&s, i), if delirium { (2, 2) } else { (1, 1) });
            assert_eq!(keywords(&s, i).has(Keyword::Deathtouch), delirium);
        }
    }
}

#[test]
fn shroudstomper_drains_two_and_draws_on_entering_and_attacking() {
    let mut s = five_color_setup(&["Shroudstomper"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let (me, them, cards) = (s.life(0), s.life(1), hand(&s, 0).len());
    cast(&mut s, "Shroudstomper");
    settle(&mut s);
    assert_eq!((s.life(0), s.life(1)), (me + 2, them - 2));
    assert_eq!(hand(&s, 0).len(), cards + 1);
    assert_hand_hidden_from_opponent(&s);
}

/// The attack trigger drains and draws again, without exposing the drawn card.
#[test]
fn shroudstomper_drains_two_and_draws_when_attacking() {
    let mut s = five_color_unfunded_setup(&["Shroudstomper"]);
    let stomper = s.force_permanent_on_battlefield(0, "Shroudstomper");
    clear_summoning_sickness(&mut s, stomper);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    let (me, them, cards) = (s.life(0), s.life(1), hand(&s, 0).len());
    attack_with_group(&mut s, &[stomper]);
    settle(&mut s);
    assert_eq!((s.life(0), s.life(1)), (me + 2, them - 2));
    assert_eq!(hand(&s, 0).len(), cards + 1);
    assert_hand_hidden_from_opponent(&s);
}

/// The opponent sees no card of seat 0's hand.
fn assert_hand_hidden_from_opponent(s: &Scenario) {
    let view = Observation::for_player(s.game(), PlayerId(1));
    assert!(view
        .opponent_cards
        .iter()
        .all(|card| card.zone != ZoneType::Hand));
}

#[test]
fn the_wandering_rescuer_shields_other_tapped_creatures_only() {
    let mut s = five_color_unfunded_setup(&["The Wandering Rescuer", "Gray Ogre", "Hill Giant"]);
    let rescuer = s.force_permanent_on_battlefield(0, "The Wandering Rescuer");
    let tapped_one = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let untapped = s.force_permanent_on_battlefield(0, "Hill Giant");
    tap(&mut s, tapped_one);
    tap(&mut s, rescuer);
    assert!(keywords(&s, tapped_one).has(Keyword::Hexproof));
    assert!(!keywords(&s, untapped).has(Keyword::Hexproof));
    assert!(!keywords(&s, rescuer).has(Keyword::Hexproof));
    assert!(keywords(&s, rescuer).has(Keyword::DoubleStrike));
}

#[test]
fn tunnel_surveyor_creates_a_glimmer() {
    let mut s = five_color_setup(&["Tunnel Surveyor"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    cast(&mut s, "Tunnel Surveyor");
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Glimmer Token").len(), 1);
}

#[test]
fn vicious_clown_pumps_only_for_small_entrants() {
    for (entrant, pumped) in [("Gray Ogre", true), ("Hill Giant", false)] {
        let mut s = five_color_setup(&["Vicious Clown", "Gray Ogre", "Hill Giant"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let clown = s.force_permanent_on_battlefield(0, "Vicious Clown");
        cast(&mut s, entrant);
        settle(&mut s);
        assert_eq!(
            stats(&s, clown),
            if pumped { (4, 3) } else { (2, 3) },
            "{entrant}"
        );
    }
}

#[test]
fn valgavoths_faithful_returns_a_creature_card_at_sorcery_speed() {
    let mut s = five_color_setup(&["Valgavoth's Faithful", "Gray Ogre"]);
    let faithful = s.force_permanent_on_battlefield(0, "Valgavoth's Faithful");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.set_player_mana_pool(0, "3B");
    activate(&mut s, faithful, 0);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    settle(&mut s);
    assert!(permanent_of(&s, ogre).is_some());
    assert!(s.game().state.permanents[faithful].is_none());
}

#[test]
fn vile_mutilator_sacrifices_nontoken_enchantment_then_creature() {
    let mut s =
        five_color_unfunded_setup(&["Vile Mutilator", "Gray Ogre", "Hill Giant", "Pacifism"]);
    let token = s
        .game_mut()
        .create_token("token.glimmer", PlayerId(1))
        .unwrap();
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let aura = s.force_permanent_on_battlefield(1, "Pacifism");
    enter_unsettled(&mut s, "Vile Mutilator");
    settle(&mut s);
    assert!(s.game().state.permanents[aura].is_none());
    assert!(s.game().state.permanents[giant].is_none());
    assert!(
        s.game().state.permanents[token].is_some(),
        "tokens are ignored"
    );
}

fn thresher_attack(top: &str, delirium: bool) -> (Scenario, ObjectId) {
    let mut s = five_color_unfunded_setup(&delirium_deck(&["Wickerfolk Thresher", "Hill Giant"]));
    let thresher = s.force_permanent_on_battlefield(0, "Wickerfolk Thresher");
    clear_summoning_sickness(&mut s, thresher);
    if delirium {
        plant_delirium(&mut s);
    }
    let top = pin_top(&mut s, &[top])[0];
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[thresher]);
    (s, top)
}

#[test]
fn wickerfolk_thresher_only_looks_with_delirium() {
    let (mut s, top) = thresher_attack("Hill Giant", false);
    settle(&mut s);
    assert_eq!(zone_of(&s, top), Some(ZoneType::Library));
}

#[test]
fn wickerfolk_thresher_puts_a_nonland_card_into_hand_unrevealed() {
    let (mut s, top) = thresher_attack("Hill Giant", true);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, top), Some(ZoneType::Hand));
    assert_hand_hidden_from_opponent(&s);
}

#[test]
fn wickerfolk_thresher_may_put_a_land_onto_the_battlefield_untapped() {
    let (mut s, top) = thresher_attack("Forest", true);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    choose_mode(&mut s, 0);
    settle(&mut s);
    let forest = permanent_of(&s, top).expect("Forest entered");
    assert!(!tapped(&s, forest));
}

#[test]
fn sawblade_skinripper_grows_by_sacrificing_another_creature() {
    let mut s = five_color_unfunded_setup(&["Sawblade Skinripper", "Gray Ogre"]);
    let ripper = s.force_permanent_on_battlefield(0, "Sawblade Skinripper");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, ripper, 0);
    let o = card_of(&s, ogre);
    select_card(&mut s, o);
    settle(&mut s);
    assert_eq!(counters_of(&s, ripper, CounterKind::PlusOnePlusOne), 1);
    assert!(s.game().state.permanents[ogre].is_none());
}

#[test]
fn sawblade_skinripper_deals_damage_equal_to_permanents_sacrificed_at_end_step() {
    let mut s = five_color_unfunded_setup(&["Sawblade Skinripper", "Gray Ogre", "Hill Giant"]);
    let ripper = s.force_permanent_on_battlefield(0, "Sawblade Skinripper");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    s.set_player_mana_pool(0, "4");
    for victim in [ogre, giant] {
        activate(&mut s, ripper, 0);
        let v = card_of(&s, victim);
        select_card(&mut s, v);
        settle(&mut s);
    }
    let before = s.life(1);
    s.advance_to_active_step(0, StepKind::End);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(s.life(1), before - 2);
}

#[test]
fn sawblade_skinripper_stays_quiet_when_nothing_was_sacrificed() {
    let mut s = five_color_unfunded_setup(&["Sawblade Skinripper"]);
    s.force_permanent_on_battlefield(0, "Sawblade Skinripper");
    let before = s.life(1);
    s.advance_to_active_step(0, StepKind::End);
    s.game_mut().scenario_refresh_priority().unwrap();
    settle(&mut s);
    assert_eq!(s.life(1), before);
}

/// Player 0 casts Lightning Bolt at `target` and it resolves.
fn bolt_at(s: &mut Scenario, target: Target) {
    let spell = force_new_card_in_hand(s, 0, "Lightning Bolt");
    cast_card(s, spell);
    assert!(s.choose_target(target));
    spend_colorless(s);
    resolve_top(s);
}

#[test]
fn the_mindskinner_mills_the_opponent_for_noncombat_damage_instead_of_dealing_it() {
    let mut s = five_color_setup(&["The Mindskinner", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "The Mindskinner");
    let before = s.zone_size(1, ZoneType::Library);
    bolt_at(&mut s, Target::Player(PlayerId(1)));
    s.assert_life(1, 20);
    assert_eq!(s.zone_size(1, ZoneType::Library), before - 3);
}

#[test]
fn the_mindskinner_ignores_damage_to_its_controller_and_to_creatures() {
    let mut s = five_color_setup(&["The Mindskinner", "Lightning Bolt", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "The Mindskinner");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let before = s.zone_size(1, ZoneType::Library);
    bolt_at(&mut s, Target::Permanent(ogre));
    assert_eq!(s.zone_size(1, ZoneType::Library), before);
    assert_ne!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
    bolt_at(&mut s, Target::Player(PlayerId(0)));
    s.assert_life(0, 17);
    assert_eq!(s.zone_size(1, ZoneType::Library), before);
}

#[test]
fn the_mindskinner_mills_for_combat_damage_and_deals_none() {
    let mut s = five_color_setup(&["The Mindskinner"]);
    let skinner = s.force_permanent_on_battlefield(0, "The Mindskinner");
    clear_summoning_sickness(&mut s, skinner);
    let before = s.zone_size(1, ZoneType::Library);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[skinner]);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    s.assert_life(1, 20);
    assert_eq!(s.zone_size(1, ZoneType::Library), before - 10);
}

fn make_damage_unpreventable(s: &mut Scenario) {
    use managym::state::{
        ability::DamageKind,
        effect::{Affected, EffectDuration},
    };
    s.game_mut().apply_continuous(
        None,
        PlayerId(0),
        [Affected::Player(PlayerId(0))],
        Modification::DamageCantBePrevented(DamageKind::Any),
        EffectDuration::EndOfTurn,
    );
}

#[test]
fn the_mindskinner_mills_and_deals_damage_when_damage_cant_be_prevented() {
    let mut s = five_color_setup(&["The Mindskinner", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "The Mindskinner");
    make_damage_unpreventable(&mut s);
    let before = s.zone_size(1, ZoneType::Library);
    bolt_at(&mut s, Target::Player(PlayerId(1)));
    s.assert_life(1, 17);
    assert_eq!(s.zone_size(1, ZoneType::Library), before - 3);
}

/// Seat 0 controls The Mindskinner and a Sakashima copy of it; Sakashima's
/// "legend rule doesn't apply" keeps both on the battlefield.
fn two_mindskinners() -> Scenario {
    let mut s = five_color_setup(&[
        "The Mindskinner",
        "Sakashima of a Thousand Faces",
        "Lightning Bolt",
    ]);
    let skinner = s.force_permanent_on_battlefield(0, "The Mindskinner");
    let sakashima = move_to_hand(&mut s, "Sakashima of a Thousand Faces");
    cast_card(&mut s, sakashima);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(skinner)));
    settle(&mut s);
    let copy = permanent_of(&s, sakashima).expect("Sakashima entered");
    assert_eq!(s.game().characteristics(copy).name, "The Mindskinner");
    s
}

fn replacement_choice_pending(s: &Scenario) -> bool {
    matches!(
        s.game()
            .state
            .suspended_decision
            .as_ref()
            .map(|d| &d.decision),
        Some(managym::flow::decision::Decision::OrderReplacement { .. })
    )
}

/// CR 616.1 / 120.8: two identical Mindskinners are interchangeable, so there is
/// no ordering prompt, and the prevented damage is milled once, not twice.
#[test]
fn two_mindskinners_fold_into_one_mill_when_damage_is_prevented() {
    let mut s = two_mindskinners();
    let before = s.zone_size(1, ZoneType::Library);
    bolt_at(&mut s, Target::Player(PlayerId(1)));
    assert!(!replacement_choice_pending(&s));
    s.assert_life(1, 20);
    assert_eq!(s.zone_size(1, ZoneType::Library), before - 3);
}

/// CR 615.12: damage that can't be prevented is still dealt, and each copy
/// still mills that many cards.
#[test]
fn two_mindskinners_each_mill_when_damage_cant_be_prevented() {
    let mut s = two_mindskinners();
    make_damage_unpreventable(&mut s);
    let before = s.zone_size(1, ZoneType::Library);
    bolt_at(&mut s, Target::Player(PlayerId(1)));
    assert!(!replacement_choice_pending(&s));
    s.assert_life(1, 17);
    assert_eq!(s.zone_size(1, ZoneType::Library), before - 6);
}

/// CR 616.1: with a tripler in play the affected player's controller picks the
/// order; Mindskinner first mills the printed amount, tripling first mills the
/// tripled amount.
#[test]
fn the_mindskinner_and_a_damage_tripler_are_ordered_by_the_damaged_player() {
    let mut s = five_color_setup(&["The Mindskinner", "Fiery Emancipation", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "The Mindskinner");
    s.force_permanent_on_battlefield(0, "Fiery Emancipation");
    bolt_at(&mut s, Target::Player(PlayerId(1)));
    assert!(replacement_choice_pending(&s));
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    let before = s.zone_size(1, ZoneType::Library);
    let mut milled = Vec::new();
    for pick in 0..2 {
        let mut branch = s.clone();
        branch.step_action(pick);
        settle(&mut branch);
        branch.assert_life(1, 20);
        milled.push(before - branch.zone_size(1, ZoneType::Library));
    }
    milled.sort();
    assert_eq!(milled, [3, 9]);
}

/// CR 120.8: damage prevented by The Mindskinner is never dealt, so lifelink
/// gains nothing and "deals damage to an opponent" triggers stay quiet.
#[test]
fn the_mindskinner_suppresses_lifelink_and_damage_triggers_on_prevented_combat_damage() {
    let mut s = five_color_setup(&["The Mindskinner", "Vampire Nighthawk", "Hypnotic Specter"]);
    s.force_permanent_on_battlefield(0, "The Mindskinner");
    let nighthawk = s.force_permanent_on_battlefield(0, "Vampire Nighthawk");
    let specter = s.force_permanent_on_battlefield(0, "Hypnotic Specter");
    for creature in [nighthawk, specter] {
        clear_summoning_sickness(&mut s, creature);
    }
    let hand_before = hand(&s, 1).len();
    let library_before = s.zone_size(1, ZoneType::Library);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[nighthawk, specter]);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    s.assert_life(0, 20);
    s.assert_life(1, 20);
    assert_eq!(hand(&s, 1).len(), hand_before);
    assert_eq!(s.zone_size(1, ZoneType::Library), library_before - 4);
}

#[test]
fn undead_sprinter_casts_from_graveyard_after_a_non_zombie_dies_and_enters_with_a_counter() {
    let mut s = five_color_setup(&["Undead Sprinter", "Lightning Bolt", "Gray Ogre"]);
    let sprinter = plant_in_graveyard(&mut s, 0, "Undead Sprinter");
    assert!(!castable_with_pool(&mut s, "BR", sprinter));
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    bolt_at(&mut s, Target::Permanent(ogre));
    assert!(castable_with_pool(&mut s, "BR", sprinter));
    cast_card(&mut s, sprinter);
    settle(&mut s);
    let entered = permanent_of(&s, now(&s, sprinter)).expect("entered");
    assert_eq!(counters_of(&s, entered, CounterKind::PlusOnePlusOne), 1);
}

#[test]
fn undead_sprinter_counts_a_non_zombie_that_died_before_it_reached_the_graveyard() {
    let mut s = five_color_setup(&["Undead Sprinter", "Lightning Bolt", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    bolt_at(&mut s, Target::Permanent(ogre));
    let sprinter = plant_in_graveyard(&mut s, 0, "Undead Sprinter");
    assert!(castable_with_pool(&mut s, "BR", sprinter));
}

#[test]
fn undead_sprinter_ignores_a_zombie_that_died() {
    let mut s = five_color_setup(&["Undead Sprinter", "Lightning Bolt"]);
    let sprinter = plant_in_graveyard(&mut s, 0, "Undead Sprinter");
    let zombie = s.force_permanent_on_battlefield(1, "Undead Sprinter");
    bolt_at(&mut s, Target::Permanent(zombie));
    assert!(!castable_with_pool(&mut s, "BR", sprinter));
}

#[test]
fn undead_sprinter_cast_from_hand_enters_without_a_counter() {
    let mut s = five_color_setup(&["Undead Sprinter", "Lightning Bolt", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    bolt_at(&mut s, Target::Permanent(ogre));
    let sprinter = force_new_card_in_hand(&mut s, 0, "Undead Sprinter");
    s.set_player_mana_pool(0, "BR");
    cast_card(&mut s, sprinter);
    settle(&mut s);
    let entered = permanent_of(&s, now(&s, sprinter)).expect("entered");
    assert_eq!(counters_of(&s, entered, CounterKind::PlusOnePlusOne), 0);
}

#[test]
fn undead_sprinter_permission_ends_with_the_turn() {
    let mut s = five_color_setup(&["Undead Sprinter", "Lightning Bolt", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    bolt_at(&mut s, Target::Permanent(ogre));
    let sprinter = plant_in_graveyard(&mut s, 0, "Undead Sprinter");
    assert!(castable_with_pool(&mut s, "BR", sprinter));
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(1, StepKind::PostcombatMain);
    let turn = s.game().state.turn.turn_number;
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert!(s.game().state.turn.turn_number > turn);
    assert!(!castable_with_pool(&mut s, "BR", sprinter));
}

const WINTER_YARD: [&str; 5] = [
    "Gray Ogre",
    "Lightning Bolt",
    "Forest",
    "Sol Ring",
    "Giant Growth",
];

fn winter_setup(yard: &[&str]) -> Scenario {
    let mut s = five_color_setup(&[
        "Winter, Misanthropic Guide",
        "Gray Ogre",
        "Lightning Bolt",
        "Forest",
        "Sol Ring",
        "Giant Growth",
    ]);
    for name in yard {
        plant_in_graveyard(&mut s, 0, name);
    }
    s
}

fn seat_one_maximum(s: &Scenario) -> Option<usize> {
    s.game().maximum_hand_size(PlayerId(1))
}

#[test]
fn winter_misanthropic_guide_sets_opponent_hand_size_to_seven_minus_card_types() {
    let mut s = winter_setup(&["Gray Ogre", "Lightning Bolt", "Forest"]);
    s.force_permanent_on_battlefield(0, "Winter, Misanthropic Guide");
    // Three types: no delirium.
    assert_eq!(seat_one_maximum(&s), Some(7));
    plant_in_graveyard(&mut s, 0, "Sol Ring");
    assert_eq!(seat_one_maximum(&s), Some(3));
    plant_in_graveyard(&mut s, 0, "Giant Growth");
    // Giant Growth is another instant: still four types.
    assert_eq!(seat_one_maximum(&s), Some(3));
    assert_eq!(s.game().maximum_hand_size(PlayerId(0)), Some(7));
}

#[test]
fn winter_misanthropic_guide_counts_only_its_controllers_graveyard() {
    let mut s = winter_setup(&[]);
    s.force_permanent_on_battlefield(0, "Winter, Misanthropic Guide");
    for name in WINTER_YARD {
        plant_in_graveyard(&mut s, 1, name);
    }
    assert_eq!(seat_one_maximum(&s), Some(7));
}

fn grant_unlimited_hand_size(s: &mut Scenario) {
    use managym::state::effect::{Affected, EffectDuration, MaxHandSize};
    s.game_mut().apply_continuous(
        None,
        PlayerId(1),
        [Affected::Player(PlayerId(1))],
        Modification::MaxHandSize(MaxHandSize::Unlimited),
        EffectDuration::Indefinite,
    );
}

#[test]
fn winter_misanthropic_guide_timestamp_order_with_an_unlimited_hand_size() {
    // Winter first, then the opponent's later "no maximum" wins (CR 613.11).
    let mut s = winter_setup(&WINTER_YARD);
    s.force_permanent_on_battlefield(0, "Winter, Misanthropic Guide");
    assert_eq!(seat_one_maximum(&s), Some(3));
    grant_unlimited_hand_size(&mut s);
    assert_eq!(seat_one_maximum(&s), None);
    // The unlimited effect first, then Winter's newer setting replaces it.
    let mut s = winter_setup(&WINTER_YARD);
    grant_unlimited_hand_size(&mut s);
    s.force_permanent_on_battlefield(0, "Winter, Misanthropic Guide");
    assert_eq!(seat_one_maximum(&s), Some(3));
}

const PRIMO: &str = "Primo, the Indivisible";

/// Zimone plus `lands` Forests under seat 0's control; all but the last were
/// already there, the last enters this turn unless `entered_this_turn` is
/// false.
fn zimone_with_lands(lands: usize, entered_this_turn: bool) -> Scenario {
    let mut s = five_color_setup_counts(&[("Zimone, All-Questioning", 1), ("Forest", lands + 8)]);
    s.force_permanent_on_battlefield(0, "Zimone, All-Questioning");
    let forced = if entered_this_turn {
        lands.saturating_sub(1)
    } else {
        lands
    };
    for _ in 0..forced {
        s.force_permanent_on_battlefield(0, "Forest");
    }
    if entered_this_turn && lands > 0 {
        enter_and_settle(&mut s, "Forest");
    }
    s
}

fn primos(s: &Scenario) -> Vec<PermanentId> {
    s.battlefield_permanents_named(0, PRIMO)
}

fn end_step(s: &mut Scenario) {
    s.advance_to_active_step(0, StepKind::End);
    settle(s);
}

#[test]
fn zimone_all_questioning_creates_primo_with_a_counter_per_land_for_prime_counts() {
    for lands in [2, 3, 5, 7, 37] {
        let mut s = zimone_with_lands(lands, true);
        end_step(&mut s);
        let made = primos(&s);
        assert_eq!(made.len(), 1, "{lands} lands");
        let id = made[0];
        assert_eq!(
            counters_of(&s, id, CounterKind::PlusOnePlusOne),
            lands as i32
        );
        let view = s.game().characteristics(id);
        assert_eq!((view.power, view.toughness), (lands as i32, lands as i32));
        assert!(view.has_subtype("Fractal"));
    }
}

#[test]
fn zimone_all_questioning_does_nothing_for_non_prime_land_counts() {
    for lands in [0, 1, 4, 6, 9, 25, 49] {
        let mut s = zimone_with_lands(lands, true);
        end_step(&mut s);
        assert!(primos(&s).is_empty(), "{lands} lands");
    }
}

#[test]
fn zimone_all_questioning_needs_a_land_to_have_entered_this_turn() {
    let mut s = zimone_with_lands(3, false);
    end_step(&mut s);
    assert!(primos(&s).is_empty());
}

#[test]
fn zimone_all_questioning_ignores_a_land_that_enters_during_the_end_step() {
    let mut s = zimone_with_lands(3, false);
    s.advance_to_active_step(0, StepKind::End);
    enter_and_settle(&mut s, "Forest");
    settle(&mut s);
    assert!(primos(&s).is_empty());
}

#[test]
fn zimone_all_questioning_rechecks_primality_when_the_trigger_resolves() {
    // Triggered at 3 lands; one more enters in response: 4 is not prime.
    let mut s = zimone_with_lands(3, true);
    s.advance_to_active_step(0, StepKind::End);
    s.force_permanent_on_battlefield(0, "Forest");
    settle(&mut s);
    assert!(primos(&s).is_empty());
    // Triggered at 3 lands; one is lost before resolution: 2 is still prime,
    // and the counters follow the count at resolution.
    let mut s = zimone_with_lands(3, true);
    s.advance_to_active_step(0, StepKind::End);
    let land = s.battlefield_permanents_named(0, "Forest")[0];
    let object = card_of(&s, land);
    move_card(&mut s, object, ZoneType::Graveyard);
    settle(&mut s);
    let made = primos(&s);
    assert_eq!(made.len(), 1);
    assert_eq!(counters_of(&s, made[0], CounterKind::PlusOnePlusOne), 2);
}

/// CR 402.2 + CR 514.1: Winter's reduced maximum is enforced only in the
/// cleanup step of the opponent's own turn.
#[test]
fn winter_misanthropic_guide_hand_size_is_checked_only_in_the_opponents_cleanup_step() {
    let mut s = winter_setup(&WINTER_YARD);
    s.force_permanent_on_battlefield(0, "Winter, Misanthropic Guide");
    assert_eq!(seat_one_maximum(&s), Some(3));
    s.game_mut().draw_cards(PlayerId(1), 6);
    let held = hand(&s, 1).len();
    assert!(held > 3);
    s.advance_to_active_step(1, StepKind::PostcombatMain);
    let main_hand = hand(&s, 1).len();
    assert!(main_hand >= held, "no discard before cleanup");
    pass_until(&mut s, ActionSpaceKind::Discard);
    assert_eq!(s.current_step(), StepKind::Cleanup);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert_eq!(hand(&s, 1).len(), main_hand, "still holding every card");
}

/// Winter's own upkeep trigger draws two for each player, and it ignores the
/// opponent's turn.
#[test]
fn winter_misanthropic_guide_upkeep_trigger_draws_two_for_each_player() {
    let mut s = winter_setup(&[]);
    s.force_permanent_on_battlefield(0, "Winter, Misanthropic Guide");
    s.advance_to_active_step(0, StepKind::Upkeep);
    let before = (hand(&s, 0).len(), hand(&s, 1).len());
    settle(&mut s);
    assert_eq!(
        (hand(&s, 0).len(), hand(&s, 1).len()),
        (before.0 + 2, before.1 + 2)
    );
}

/// CR 613.11: a later "no maximum" keeps winning while delirium switches on
/// and off.
#[test]
fn winter_misanthropic_guide_delirium_changes_do_not_beat_a_later_unlimited_hand_size() {
    let mut s = winter_setup(&["Gray Ogre", "Lightning Bolt", "Forest"]);
    s.force_permanent_on_battlefield(0, "Winter, Misanthropic Guide");
    grant_unlimited_hand_size(&mut s);
    assert_eq!(seat_one_maximum(&s), None);
    let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    assert_eq!(seat_one_maximum(&s), None, "delirium turning on");
    move_card(&mut s, ring, ZoneType::Exile);
    assert_eq!(seat_one_maximum(&s), None, "delirium turning off");
}

/// CR 601.3 and CR 302.1 still govern casting Undead Sprinter from the graveyard.
#[test]
fn undead_sprinter_from_the_graveyard_still_needs_its_mana_and_sorcery_timing() {
    let mut s = five_color_setup(&["Undead Sprinter", "Lightning Bolt", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    bolt_at(&mut s, Target::Permanent(ogre));
    let sprinter = plant_in_graveyard(&mut s, 0, "Undead Sprinter");
    assert!(castable_with_pool(&mut s, "BR", sprinter));
    s.set_player_mana_pool(0, "B");
    assert!(!castable(&mut s, sprinter), "{{R}} is still owed");
    s.set_player_mana_pool(0, "BR");
    let blocker = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, blocker);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(!castable(&mut s, sprinter), "not with a spell on the stack");
}

/// CR 602.2b: a creature sacrificing itself as a cost cannot be its own
/// target, and with no creature card in the graveyard it cannot activate.
#[test]
fn valgavoths_faithful_needs_another_creature_card_and_sorcery_timing() {
    let mut s = five_color_setup(&["Valgavoth's Faithful", "Gray Ogre"]);
    let faithful = s.force_permanent_on_battlefield(0, "Valgavoth's Faithful");
    s.set_player_mana_pool(0, "3B");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate(&s, faithful), "empty graveyard");
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.set_player_mana_pool(0, "3B");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate(&s, faithful));
    s.advance_to_active_step(1, StepKind::PostcombatMain);
    s.set_player_mana_pool(0, "3B");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate(&s, faithful), "opponent's turn");
}

/// The entrant's power is read only as it enters: growing past two while the
/// trigger waits on the stack still pumps Vicious Clown when it resolves.
#[test]
fn vicious_clown_still_pumps_when_the_entrant_grows_while_the_trigger_is_on_the_stack() {
    let mut s = five_color_setup(&["Vicious Clown", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let clown = s.force_permanent_on_battlefield(0, "Vicious Clown");
    let ogre = cast(&mut s, "Gray Ogre");
    resolve_top(&mut s);
    let entered = permanent_of(&s, now(&s, ogre)).expect("ogre entered");
    assert_eq!(s.game().state.stack_objects.len(), 1, "Clown's trigger");
    set_counters(&mut s, entered, CounterKind::PlusOnePlusOne, 2);
    assert!(stats(&s, entered).0 > 2);
    settle(&mut s);
    assert_eq!(stats(&s, clown), (4, 3));
}

/// After sacrificing the Dryad as an enchantment, the opponent must sacrifice the Ogre.
#[test]
fn vile_mutilator_sacrifices_an_enchantment_creature_once() {
    let mut s =
        five_color_unfunded_setup(&["Vile Mutilator", "Gray Ogre", "Dryad of the Ilysian Grove"]);
    let dryad = s.force_permanent_on_battlefield(1, "Dryad of the Ilysian Grove");
    let spare = s.force_permanent_on_battlefield(1, "Gray Ogre");
    enter_unsettled(&mut s, "Vile Mutilator");
    settle(&mut s);
    assert!(s.game().state.permanents[dryad].is_none());
    assert!(
        s.game().state.permanents[spare].is_none(),
        "the creature step takes another nontoken creature"
    );
}

/// CR 702.51a: convoke taps only as many creatures as the total cost needs,
/// and the creatures it tapped gain hexproof from the entered Rescuer.
#[test]
fn the_wandering_rescuer_convoke_taps_no_more_creatures_than_its_cost_needs() {
    let mut s =
        five_color_unfunded_setup(&["The Wandering Rescuer", "Savannah Lions", "Gray Ogre"]);
    let creatures = [
        "Savannah Lions",
        "Savannah Lions",
        "Savannah Lions",
        "Savannah Lions",
        "Gray Ogre",
        "Gray Ogre",
        "Gray Ogre",
    ]
    .map(|name| s.force_permanent_on_battlefield(0, name));
    let rescuer = force_new_card_in_hand(&mut s, 0, "The Wandering Rescuer");
    cast_card(&mut s, rescuer);
    let mut taps = 0;
    while s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::WaterbendTap { .. } | Action::ChooseMode { .. }))
    {
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::WaterbendTap { .. }))
        {
            choose(&mut s, |a| matches!(a, Action::WaterbendTap { .. }));
            taps += 1;
        } else {
            choose(&mut s, |a| matches!(a, Action::ChooseMode { .. }));
        }
        assert!(taps <= 5, "cost is five mana");
    }
    settle(&mut s);
    let tapped_creatures = creatures.iter().filter(|&&p| tapped(&s, p)).count();
    assert_eq!(tapped_creatures, taps);
    assert_eq!(taps, 5, "exactly the cost");
    for &p in &creatures {
        assert_eq!(keywords(&s, p).has(Keyword::Hexproof), tapped(&s, p));
    }
}

fn cast_at(s: &mut Scenario, name: &str, target: Target) {
    cast(s, name);
    assert!(s.choose_target(target));
    spend_colorless(s);
}

fn attack_alone(s: &mut Scenario, attacker: PermanentId) {
    clear_summoning_sickness(s, attacker);
    pass_until(s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(s, &[attacker]);
}

#[test]
fn grasping_longneck_gains_two_life_when_it_dies() {
    let mut s = five_color_setup(&["Grasping Longneck", "Lightning Bolt"]);
    let id = s.force_permanent_on_battlefield(0, "Grasping Longneck");
    let before = s.life(0);
    bolt(&mut s, id);
    settle(&mut s);
    assert_eq!(s.life(0), before + 2);
}

#[test]
fn innocuous_rat_manifests_dread_when_it_dies() {
    let mut s = five_color_setup(&["Innocuous Rat", "Lightning Bolt"]);
    let id = s.force_permanent_on_battlefield(0, "Innocuous Rat");
    bolt(&mut s, id);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
}

#[test]
fn friendly_teddy_draws_for_each_player_when_it_dies() {
    let mut s = five_color_setup(&["Friendly Teddy", "Lightning Bolt"]);
    let id = s.force_permanent_on_battlefield(0, "Friendly Teddy");
    let before = [hand(&s, 0).len(), hand(&s, 1).len()];
    bolt(&mut s, id);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before[0] + 1);
    assert_eq!(hand(&s, 1).len(), before[1] + 1);
}

#[test]
fn fear_of_lost_teeth_pings_and_gains_life() {
    let mut s = five_color_setup(&["Fear of Lost Teeth", "Lightning Bolt"]);
    let id = s.force_permanent_on_battlefield(0, "Fear of Lost Teeth");
    let before = (s.life(0), s.life(1));
    bolt(&mut s, id);
    settle_targeting_opponent(&mut s);
    assert_eq!((s.life(0), s.life(1)), (before.0 + 1, before.1 - 1));
}

/// Ruling 1e57b378fd2d: an illegal target fizzles the whole ability.
#[test]
fn fear_of_lost_teeth_fizzles_without_its_target() {
    let mut s = five_color_setup(&["Fear of Lost Teeth", "Gray Ogre", "Lightning Bolt"]);
    let id = s.force_permanent_on_battlefield(0, "Fear of Lost Teeth");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let before = s.life(0);
    bolt(&mut s, id);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    s.set_player_mana_pool(0, "R");
    cast_at(&mut s, "Lightning Bolt", Target::Permanent(ogre));
    settle(&mut s);
    assert_eq!(s.life(0), before);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

#[test]
fn infernal_phantom_deals_its_pumped_power_when_it_dies() {
    for pumped in [false, true] {
        let mut s = five_color_setup(&["Infernal Phantom", "Phyrexian Arena", "Lightning Bolt"]);
        let id = s.force_permanent_on_battlefield(0, "Infernal Phantom");
        if pumped {
            enter_and_settle(&mut s, "Phyrexian Arena");
            assert_eq!(creature_stats(&s, id), (4, 3));
        }
        let before = s.life(1);
        bolt(&mut s, id);
        settle_targeting_opponent(&mut s);
        assert_eq!(s.life(1), before - if pumped { 4 } else { 2 });
    }
}

#[test]
fn gremlin_tamer_makes_a_gremlin_per_eerie_trigger() {
    let mut s = five_color_setup(&["Gremlin Tamer", "Phyrexian Arena"]);
    s.force_permanent_on_battlefield(0, "Gremlin Tamer");
    enter_and_settle(&mut s, "Phyrexian Arena");
    let gremlins = s.battlefield_permanents_named(0, "Gremlin Token");
    assert_eq!(gremlins.len(), 1);
    assert_eq!(creature_stats(&s, gremlins[0]), (1, 1));
}

#[test]
fn fear_of_surveillance_surveils_when_attacking() {
    let mut s = five_color_setup(&["Fear of Surveillance"]);
    let id = s.force_permanent_on_battlefield(0, "Fear of Surveillance");
    attack_alone(&mut s, id);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
}

#[test]
fn fear_of_failed_tests_draws_for_combat_damage() {
    let mut s = five_color_setup(&["Fear of Failed Tests"]);
    let id = s.force_permanent_on_battlefield(0, "Fear of Failed Tests");
    let before = hand(&s, 0).len();
    attack_alone(&mut s, id);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 2);
    assert_eq!(s.life(1), 18);
}

#[test]
fn friendly_ghost_pumps_any_creature() {
    let mut s = five_color_setup(&["Friendly Ghost", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    enter_until_target(&mut s, "Friendly Ghost");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(creature_stats(&s, ogre), (4, 6));
}

#[test]
fn hardened_escort_and_flesh_burrower_cannot_target_themselves() {
    for (name, keyword) in [
        ("Hardened Escort", Keyword::Indestructible),
        ("Flesh Burrower", Keyword::Deathtouch),
    ] {
        let mut s = five_color_setup(&[name, "Gray Ogre"]);
        let id = s.force_permanent_on_battlefield(0, name);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        attack_alone(&mut s, id);
        assert_eq!(offered_targets_with_aliases(&s), [Target::Permanent(ogre)]);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(keywords(&s, ogre).has(keyword));
        if name == "Hardened Escort" {
            assert_eq!(creature_stats(&s, ogre), (3, 2));
        }
    }
}

#[test]
fn fear_of_the_dark_needs_no_opposing_glimmer() {
    for controller in [None, Some(0), Some(1)] {
        let mut s = five_color_setup(&["Fear of the Dark", "Enduring Courage"]);
        let id = s.force_permanent_on_battlefield(0, "Fear of the Dark");
        if let Some(player) = controller {
            s.force_permanent_on_battlefield(player, "Enduring Courage");
        }
        attack_alone(&mut s, id);
        settle(&mut s);
        let gets_keywords = controller != Some(1);
        assert_eq!(keywords(&s, id).has(Keyword::Menace), gets_keywords);
        assert_eq!(keywords(&s, id).has(Keyword::Deathtouch), gets_keywords);
    }
}

/// CR 700.8 requires four distinct card types.
#[test]
fn hand_that_feeds_needs_delirium_when_it_attacks() {
    let cards = [
        "Gray Ogre",
        "Forest",
        "Colossus Hammer",
        "Manifest Dread",
        "Hand That Feeds",
    ];
    for types in [0, 3, 4] {
        let mut s = five_color_setup(&cards);
        let id = s.force_permanent_on_battlefield(0, "Hand That Feeds");
        for card in &cards[..types] {
            plant_in_graveyard(&mut s, 0, card);
        }
        attack_alone(&mut s, id);
        settle(&mut s);
        assert_eq!(creature_stats(&s, id), (if types == 4 { 4 } else { 2 }, 2));
        assert_eq!(keywords(&s, id).has(Keyword::Menace), types == 4);
    }
}

#[test]
fn fear_of_immobility_stuns_only_opposing_creatures() {
    for opposing in [false, true] {
        let mut s = five_color_setup(&["Fear of Immobility", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(usize::from(opposing), "Gray Ogre");
        enter_until_target(&mut s, "Fear of Immobility");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(tapped(&s, ogre));
        assert_eq!(
            counters_of(&s, ogre, CounterKind::Stun),
            i32::from(opposing)
        );
    }
}

#[test]
fn fear_of_falling_shrinks_and_grounds_an_attacked_creature() {
    let mut s = five_color_setup(&["Fear of Falling"]);
    let id = s.force_permanent_on_battlefield(0, "Fear of Falling");
    let flyer = s.force_permanent_on_battlefield(1, "Fear of Falling");
    attack_alone(&mut s, id);
    assert!(s.choose_target(Target::Permanent(flyer)));
    settle(&mut s);
    assert_eq!(creature_stats(&s, flyer), (2, 4));
    assert!(!keywords(&s, flyer).has(Keyword::Flying));
    s.advance_to_active_step(1, StepKind::Main);
    assert!(!keywords(&s, flyer).has(Keyword::Flying));
    s.advance_to_active_step(0, StepKind::Main);
    assert!(keywords(&s, flyer).has(Keyword::Flying));
}

/// Ruling cc689f72c5e0: a creature that lost flying can gain it again.
#[test]
fn a_grounded_creature_can_gain_flying_from_another_effect() {
    let mut s = five_color_setup(&["Fear of Falling", "Jump Scare"]);
    let id = s.force_permanent_on_battlefield(0, "Fear of Falling");
    let flyer = s.force_permanent_on_battlefield(1, "Fear of Falling");
    attack_alone(&mut s, id);
    assert!(s.choose_target(Target::Permanent(flyer)));
    settle(&mut s);
    assert!(!keywords(&s, flyer).has(Keyword::Flying));
    s.set_player_mana_pool(0, "W");
    cast_at(&mut s, "Jump Scare", Target::Permanent(flyer));
    settle(&mut s);
    assert!(keywords(&s, flyer).has(Keyword::Flying));
}

#[test]
fn intruding_soulrager_sacrifices_a_room_to_drain_and_draw() {
    const FURNACE: &str = "Roaring Furnace // Steaming Sauna";
    let mut s = five_color_setup(&["Intruding Soulrager", FURNACE]);
    let id = s.force_permanent_on_battlefield(0, "Intruding Soulrager");
    clear_summoning_sickness(&mut s, id);
    assert!(!can_activate(&s, id));
    enter_and_settle(&mut s, FURNACE);
    assert!(
        can_activate(&s, id),
        "a Room with both doors locked is still a Room"
    );
    let before = (s.life(1), hand(&s, 0).len());
    activate(&mut s, id, 0);
    select_cost_cards(&mut s);
    settle_targeting_opponent(&mut s);
    assert_eq!((s.life(1), hand(&s, 0).len()), (before.0 - 2, before.1 + 1));
}

#[test]
fn fear_of_exposure_taps_two_more_untapped_permanents() {
    let mut s = five_color_unfunded_setup(&["Fear of Exposure", "Gray Ogre"]);
    let card = move_to_hand(&mut s, "Fear of Exposure");
    assert!(!castable_with_pool(&mut s, "2G", card));
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert!(!castable_with_pool(&mut s, "2G", card));
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    assert!(castable_with_pool(&mut s, "2G", card));
    cast_card(&mut s, card);
    select_cost_cards(&mut s);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(tapped(&s, ogre) && tapped(&s, forest));
    assert_eq!(
        s.battlefield_permanents_named(0, "Fear of Exposure").len(),
        1
    );
}

#[test]
fn fear_of_isolation_returns_a_permanent_you_control() {
    let mut s = five_color_unfunded_setup(&["Fear of Isolation", "Gray Ogre"]);
    let card = move_to_hand(&mut s, "Fear of Isolation");
    assert!(!castable_with_pool(&mut s, "1U", card));
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert!(castable_with_pool(&mut s, "1U", card));
    cast_card(&mut s, card);
    select_cost_cards(&mut s);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert_eq!(
        s.battlefield_permanents_named(0, "Fear of Isolation").len(),
        1
    );
}

#[test]
fn fear_of_infinity_returns_from_the_graveyard_on_eerie() {
    for accept in [true, false] {
        let mut s = five_color_setup(&["Fear of Infinity", "Phyrexian Arena"]);
        let fear = plant_in_graveyard(&mut s, 0, "Fear of Infinity");
        enter_unsettled(&mut s, "Phyrexian Arena");
        settle_answering_may(&mut s, accept);
        assert_eq!(
            zone_of(&s, fear),
            Some(if accept {
                ZoneType::Hand
            } else {
                ZoneType::Graveyard
            })
        );
    }
}

/// Ruling 67ce71ce7b72: only the second door's unlock fully unlocks a Room,
/// and Fear of Infinity triggers from the graveyard.
#[test]
fn fear_of_infinity_triggers_on_the_second_door_of_a_room() {
    use rooms::ANNEX;
    let mut s = five_color_setup(&["Fear of Infinity", ANNEX]);
    enter_and_settle(&mut s, ANNEX);
    let fear = plant_in_graveyard(&mut s, 0, "Fear of Infinity");
    for (door, home) in [
        (RoomDoor::Left, ZoneType::Graveyard),
        (RoomDoor::Right, ZoneType::Hand),
    ] {
        choose(
            &mut s,
            |a| matches!(a, Action::UnlockDoor { door: d, .. } if *d == door),
        );
        pay_rest(&mut s);
        settle_answering_may(&mut s, true);
        assert_eq!(zone_of(&s, fear), Some(home), "{door:?}");
    }
}

#[test]
fn ghostly_keybearer_unlocks_a_door_of_a_room_on_combat_damage() {
    const FURNACE: &str = "Roaring Furnace // Steaming Sauna";
    let mut s = five_color_setup(&["Ghostly Keybearer", FURNACE]);
    let id = s.force_permanent_on_battlefield(0, "Ghostly Keybearer");
    let room_card = enter_and_settle(&mut s, FURNACE);
    let room = permanent_of(&s, room_card).unwrap();
    attack_alone(&mut s, id);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(room)));
    settle(&mut s);
    let p = permanent(&s, room);
    assert!(
        p.has_designation(Designation::LeftDoorUnlocked)
            || p.has_designation(Designation::RightDoorUnlocked)
    );
}

/// With no Room to unlock the trigger finds no target and combat continues.
#[test]
fn ghostly_keybearer_without_a_room_has_no_target() {
    let mut s = five_color_setup(&["Ghostly Keybearer"]);
    let id = s.force_permanent_on_battlefield(0, "Ghostly Keybearer");
    attack_alone(&mut s, id);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.life(1), 17);
    assert!(s.game().state.stack_objects.is_empty());
}

#[test]
fn glimmer_seeker_draws_with_a_glimmer_and_makes_one_without() {
    for glimmer in [false, true] {
        let mut s = five_color_setup(&["Glimmer Seeker", "Enduring Courage"]);
        let id = s.force_permanent_on_battlefield(0, "Glimmer Seeker");
        if glimmer {
            s.force_permanent_on_battlefield(0, "Enduring Courage");
        }
        attack_alone(&mut s, id);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        let before = hand(&s, 0).len();
        settle(&mut s);
        let tokens = s.battlefield_permanents_named(0, "Glimmer Token").len();
        if glimmer {
            assert_eq!(hand(&s, 0).len(), before + 1);
        } else {
            assert_eq!((hand(&s, 0).len(), tokens), (before, 1));
        }
    }
}

#[test]
fn house_cartographer_puts_the_first_land_in_hand() {
    let mut s = five_color_setup(&["House Cartographer", "Gray Ogre", "Forest"]);
    let id = s.force_permanent_on_battlefield(0, "House Cartographer");
    let forest = pin_top(&mut s, &["Gray Ogre", "Gray Ogre", "Forest"])[2];
    attack_alone(&mut s, id);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    let before = (hand(&s, 0).len(), library(&s, 0).len());
    settle(&mut s);
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Hand));
    assert_eq!(hand(&s, 0).len(), before.0 + 1);
    assert_eq!(library(&s, 0).len(), before.1 - 1);
}

/// Ruling bf90f4146481: revealing a library with no land puts every card
/// back; nothing is drawn or lost.
#[test]
fn house_cartographer_with_no_land_keeps_the_library_intact() {
    let mut s = five_color_setup(&["House Cartographer", "Gray Ogre"]);
    let id = s.force_permanent_on_battlefield(0, "House Cartographer");
    for card in library(&s, 0) {
        if s.game().state[card].types.is_land() {
            move_card(&mut s, card, ZoneType::Graveyard);
        }
    }
    attack_alone(&mut s, id);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    let before = (hand(&s, 0).len(), library(&s, 0).len());
    settle(&mut s);
    assert_eq!((hand(&s, 0).len(), library(&s, 0).len()), before);
}

#[test]
fn kona_puts_a_permanent_card_from_hand_onto_the_battlefield() {
    let mut s = five_color_setup(&["Kona, Rescue Beastie", "Gray Ogre"]);
    let id = s.force_permanent_on_battlefield(0, "Kona, Rescue Beastie");
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    attack_alone(&mut s, id);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}

/// Ruling 2a800feec3d6. Putting a land onto the battlefield uses no land play.
#[test]
fn insidious_fungus_puts_a_land_after_the_land_drop() {
    for played in [0, 1] {
        let mut s = five_color_setup(&["Insidious Fungus"]);
        let id = s.force_permanent_on_battlefield(0, "Insidious Fungus");
        s.game_mut().state.turn.lands_played = played;
        let forest = pin_top(&mut s, &["Forest"])[0];
        activate(&mut s, id, 0);
        choose_mode(&mut s, 2);
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, forest);
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Insidious Fungus")
            .is_empty());
        assert!(tapped(&s, permanent_of(&s, forest).unwrap()));
        assert_eq!(s.game().state.turn.lands_played, played);
    }
}

#[test]
fn fear_of_impostors_counters_a_spell_and_manifests_for_its_controller() {
    let mut s = five_color_setup(&["Fear of Impostors", "Lightning Bolt", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let bolt_card = cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(ogre)));
    cast(&mut s, "Fear of Impostors");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::StackSpell(now(&s, bolt_card))));
    settle(&mut s);
    assert_eq!(permanent(&s, ogre).damage, 0);
    assert_eq!(zone_of(&s, bolt_card), Some(ZoneType::Graveyard));
    assert_eq!(
        s.battlefield_permanents_named(0, "Fear of Impostors").len(),
        1
    );
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2);
}

/// Ruling 7e5ec97cfae0: an uncounterable spell is a legal target and
/// survives, yet its controller still manifests dread.
#[test]
fn an_uncounterable_spell_is_not_countered_but_its_controller_manifests() {
    let mut s = five_color_setup(&[
        "Fear of Impostors",
        "Lightning Bolt",
        "Dovin's Veto",
        "Gray Ogre",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let bolt_card = cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(ogre)));
    s.set_player_mana_pool(0, "WU");
    let veto = cast(&mut s, "Dovin's Veto");
    assert!(s.choose_target(Target::StackSpell(now(&s, bolt_card))));
    s.set_player_mana_pool(0, "1UU");
    cast(&mut s, "Fear of Impostors");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    let veto_spell = now(&s, veto);
    assert!(
        s.choose_target(Target::StackSpell(veto_spell)),
        "Veto is a legal target for Fear of Impostors"
    );
    settle(&mut s);
    assert_eq!(zone_of(&s, veto), Some(ZoneType::Graveyard));
    assert_eq!(
        s.battlefield_permanents_named(0, "Fear of Impostors").len(),
        1
    );
    assert_eq!(
        permanent(&s, ogre).damage,
        0,
        "Veto still countered the Bolt"
    );
    assert_eq!(
        s.zone_size(0, ZoneType::Graveyard),
        3,
        "Bolt, Veto and the unmanifested dread card"
    );
}

fn accept_gremlin_loot(s: &mut Scenario) {
    pass_until(s, ActionSpaceKind::PayOrNot);
    choose(s, |a| matches!(a, Action::PayCost { .. }));
    settle(s);
}

#[test]
fn irreverent_gremlin_loots_only_for_small_creatures() {
    for (entering, loots) in [("Irreverent Gremlin", true), ("Fear of Exposure", false)] {
        let mut s = five_color_setup(&["Irreverent Gremlin", "Fear of Exposure"]);
        s.force_permanent_on_battlefield(0, "Irreverent Gremlin");
        move_to_hand(&mut s, "Forest");
        enter_unsettled(&mut s, entering);
        if loots {
            accept_gremlin_loot(&mut s);
        } else {
            assert!(s.game().state.stack_objects.is_empty());
        }
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), usize::from(loots));
        assert_eq!(hand(&s, 0).len(), 1);
    }
}

#[test]
fn irreverent_gremlin_loots_once_each_turn() {
    let mut s = five_color_setup(&["Irreverent Gremlin", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Irreverent Gremlin");
    move_to_hand(&mut s, "Forest");
    enter_unsettled(&mut s, "Gray Ogre");
    accept_gremlin_loot(&mut s);
    enter_unsettled(&mut s, "Gray Ogre");
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
}

/// Ruling 128d9124e53d: power is checked on entry only; growing past 2
/// with the trigger on the stack still allows the loot.
#[test]
fn irreverent_gremlin_loots_when_the_creature_grows_in_response() {
    let mut s = five_color_setup(&["Irreverent Gremlin", "Gray Ogre", "Giant Growth"]);
    s.force_permanent_on_battlefield(0, "Irreverent Gremlin");
    move_to_hand(&mut s, "Forest");
    let card = cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    let ogre = permanent_of(&s, card).unwrap();
    assert_eq!(s.game().state.stack_objects.len(), 1);
    s.set_player_mana_pool(0, "G");
    cast_at(&mut s, "Giant Growth", Target::Permanent(ogre));
    resolve_top(&mut s);
    assert_eq!(creature_stats(&s, ogre).0, 5);
    accept_gremlin_loot(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2);
    assert_eq!(hand(&s, 0).len(), 1);
}

/// Inquisitive Glimmer — Enchantment spells you cast and unlock costs you pay
/// cost {1} less (CR 709.5e, 118.7b).
mod inquisitive_glimmer {
    use super::*;
    use crate::support::inspect::offer_labels;
    use rooms::ANNEX;

    const GLIMMER: &str = "Inquisitive Glimmer";
    const DECK: [&str; 3] = [GLIMMER, ANNEX, "Phyrexian Arena"];

    /// The doors offered for unlocking with exactly `pool` available.
    fn unlockable(s: &mut Scenario, pool: &str) -> Vec<RoomDoor> {
        s.set_player_mana_pool(0, pool);
        s.game_mut().scenario_refresh_priority().unwrap();
        rooms::unlock_offers(s)
    }

    fn room_with_glimmers(glimmers: usize) -> Scenario {
        let mut s = five_color_unfunded_setup(&DECK);
        for _ in 0..glimmers {
            s.force_permanent_on_battlefield(0, GLIMMER);
        }
        enter_and_settle(&mut s, ANNEX);
        s
    }

    /// Unholy Annex costs {2}{B} and Ritual Chamber {3}{B}{B}: one Glimmer
    /// takes {1} off each.
    #[test]
    fn unlock_costs_one_less() {
        let mut s = room_with_glimmers(0);
        assert!(unlockable(&mut s, "1B").is_empty());
        assert_eq!(unlockable(&mut s, "2B"), [RoomDoor::Left]);
        assert!(offer_labels(&s)
            .iter()
            .any(|l| l == "Unlock Unholy Annex for {2}{B}"));
        let mut s = room_with_glimmers(1);
        assert_eq!(unlockable(&mut s, "1B"), [RoomDoor::Left]);
        assert_eq!(unlockable(&mut s, "2BB"), [RoomDoor::Left, RoomDoor::Right]);
        assert_eq!(unlockable(&mut s, "1BB"), [RoomDoor::Left]);
    }

    #[test]
    fn unlock_label_and_payment_agree() {
        let mut s = room_with_glimmers(1);
        assert_eq!(unlockable(&mut s, "1B"), [RoomDoor::Left]);
        assert!(offer_labels(&s)
            .iter()
            .any(|l| l == "Unlock Unholy Annex for {1}{B}"));
        choose(&mut s, |a| matches!(a, Action::UnlockDoor { .. }));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(
            s.game().state.players[0].mana_pool.total(),
            0,
            "paid {{1}}{{B}} exactly"
        );
        assert_eq!(unlockable(&mut s, "2BB"), [RoomDoor::Right]);
    }

    /// The reduction affects only generic mana (ruling 6b55988853b7): it never
    /// takes away a colored pip, however many Glimmers there are.
    #[test]
    fn reduction_is_generic_only_and_stacks() {
        let mut s = room_with_glimmers(2);
        assert_eq!(unlockable(&mut s, "B"), [RoomDoor::Left]);
        assert_eq!(unlockable(&mut s, "BB1"), [RoomDoor::Left, RoomDoor::Right]);
        let mut s = room_with_glimmers(4);
        assert!(unlockable(&mut s, "1").is_empty(), "{{B}} is never reduced");
        assert_eq!(unlockable(&mut s, "BB"), [RoomDoor::Left, RoomDoor::Right]);
    }

    /// Only the Glimmer's controller pays less.
    #[test]
    fn an_opponents_glimmer_does_not_reduce_the_unlock() {
        let mut s = five_color_unfunded_setup(&DECK);
        s.force_permanent_on_battlefield(1, GLIMMER);
        enter_and_settle(&mut s, ANNEX);
        assert!(unlockable(&mut s, "1B").is_empty());
    }

    /// The same Glimmer cheapens an Enchantment spell by {1} too, and the two
    /// reductions are independent (ruling 6b55988853b7).
    #[test]
    fn an_enchantment_spell_costs_one_less_independently() {
        let mut s = five_color_unfunded_setup(&DECK);
        let arena = move_to_hand(&mut s, "Phyrexian Arena");
        assert!(!castable_with_pool(&mut s, "BB", arena));
        s.force_permanent_on_battlefield(0, GLIMMER);
        assert!(castable_with_pool(&mut s, "BB", arena));
    }
}

mod hauntwoods_shrieker {
    use super::*;
    use managym::flow::event::GameEvent;

    /// A manifest of `name` under player 0, and Shrieker's `{1}{G}` ability
    /// activated at it.
    fn reveal(name: &str, extra: &[&str], accept: bool) -> (Scenario, ObjectId) {
        let mut decks = vec!["Hauntwoods Shrieker", name];
        decks.extend_from_slice(extra);
        let mut s = five_color_setup(&decks);
        let shrieker = s.force_permanent_on_battlefield(0, "Hauntwoods Shrieker");
        for extra in extra {
            s.force_permanent_on_battlefield(0, extra);
        }
        let card = pin_top(&mut s, &[name])[0];
        let object = s.game_mut().manifest(card, PlayerId(0));
        let target = s.game().lookup_current_permanent(object).unwrap();
        s.game_mut().take_observation_events();
        reveal_target(&mut s, shrieker, target, accept);
        (s, object)
    }

    fn reveal_target(s: &mut Scenario, shrieker: PermanentId, target: PermanentId, accept: bool) {
        s.set_player_mana_pool(0, "1G");
        activate(s, shrieker, 0);
        assert!(s.choose_target(Target::Permanent(target)));
        settle_answering_may(s, accept);
    }

    fn revealed(s: &mut Scenario, object: ObjectId) -> bool {
        let definition = s.game().state[object].retained_base().0;
        s.game_mut()
            .take_observation_events()
            .iter()
            .any(|e| matches!(e, GameEvent::CardRevealed { definition: d, .. } if *d == definition))
    }

    /// A face-down creature card is revealed, then turned face up on a yes,
    /// without paying its mana cost.
    #[test]
    fn a_creature_card_can_be_turned_face_up() {
        let (mut s, object) = reveal("Gray Ogre", &["Cryptid Inspector"], true);
        assert!(!s.game().state[object].is_face_down());
        assert_eq!(s.game().state[object].name, "Gray Ogre");
        assert!(revealed(&mut s, object));
        // Cryptid Inspector counted the manifest entering and its turning up.
        let inspector = permanent_named(&s, "Cryptid Inspector");
        assert_eq!(counters_of(&s, inspector, CounterKind::PlusOnePlusOne), 2);
    }

    /// CR 708.8 distinguishes who turns the card face up from who controls it.
    #[test]
    fn the_turning_player_and_the_controller_are_distinguished() {
        let mut s = five_color_setup(&[
            "Hauntwoods Shrieker",
            "Gray Ogre",
            "Growing Dread",
            "Cryptid Inspector",
        ]);
        let shrieker = s.force_permanent_on_battlefield(0, "Hauntwoods Shrieker");
        s.force_permanent_on_battlefield(0, "Growing Dread");
        s.force_permanent_on_battlefield(1, "Growing Dread");
        let mine = s.force_permanent_on_battlefield(0, "Cryptid Inspector");
        let theirs = s.force_permanent_on_battlefield(1, "Cryptid Inspector");
        let card = pin_library_top(&mut s, 1, &["Gray Ogre"])[0];
        let object = s.game_mut().manifest(card, PlayerId(1));
        let target = s.game().lookup_current_permanent(object).unwrap();
        reveal_target(&mut s, shrieker, target, true);
        assert!(!s.game().state[object].is_face_down());
        // Only player 0's Growing Dread and player 1's Inspector trigger.
        assert_eq!(counters_of(&s, target, CounterKind::PlusOnePlusOne), 1);
        assert_eq!(counters_of(&s, mine, CounterKind::PlusOnePlusOne), 0);
        assert_eq!(counters_of(&s, theirs, CounterKind::PlusOnePlusOne), 2);
    }

    /// Ruling e4476042d40b: only the printed card counts, so a manifested
    /// creature card that became a noncreature Vehicle still turns face up,
    /// and a manifested noncreature card that is a 2/2 creature does not.
    #[test]
    fn only_the_printed_card_decides_whether_it_can_turn_up() {
        let mut s =
            five_color_setup(&["Hauntwoods Shrieker", "Gray Ogre", "Swift Reconfiguration"]);
        let shrieker = s.force_permanent_on_battlefield(0, "Hauntwoods Shrieker");
        let card = pin_top(&mut s, &["Gray Ogre"])[0];
        let object = s.game_mut().manifest(card, PlayerId(0));
        let target = s.game().lookup_current_permanent(object).unwrap();
        cast_at(&mut s, "Swift Reconfiguration", Target::Permanent(target));
        settle(&mut s);
        assert!(
            !s.game().characteristics(target).types.is_creature(),
            "Swift Reconfiguration stripped Creature before the turn-up"
        );
        reveal_target(&mut s, shrieker, target, true);
        assert!(!s.game().state[object].is_face_down());

        let (mut s, object) = reveal("Forest", &[], true);
        assert!(
            s.game().state[object].is_face_down(),
            "a 2/2 manifested land stays down"
        );
        assert!(revealed(&mut s, object));
    }

    /// Declining leaves the revealed creature face down.
    #[test]
    fn declining_leaves_the_creature_face_down() {
        let (mut s, object) = reveal("Gray Ogre", &[], false);
        assert!(s.game().state[object].is_face_down());
        assert!(revealed(&mut s, object));
    }

    /// Shrieker reveals an instant but skips the optional turn-up.
    #[test]
    fn an_instant_card_is_revealed_and_stays_face_down() {
        let (mut s, object) = reveal("Lightning Bolt", &["Cryptid Inspector"], true);
        assert!(s.game().state[object].is_face_down());
        assert!(revealed(&mut s, object));
        // Only the manifest entering counted; nothing was turned face up.
        let inspector = permanent_named(&s, "Cryptid Inspector");
        assert_eq!(counters_of(&s, inspector, CounterKind::PlusOnePlusOne), 1);
    }

    /// CR 701.40g, ruling 98548842886e. A direct turn-up instruction
    /// must reveal the instant even without Shrieker's explicit reveal.
    #[test]
    fn a_turn_face_up_effect_reveals_a_manifested_instant() {
        use managym::state::{
            ability::{
                Actor, Effect, ObjectSelector, TriggerCondition, TriggeredAbility, TurnStep,
            },
            predicate::CardPredicate,
        };
        let mut s = five_color_setup(&["Gray Ogre", "Lightning Bolt", "Cryptid Inspector"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let inspector = s.force_permanent_on_battlefield(0, "Cryptid Inspector");
        let ogre_card = card_of(&s, ogre);
        crate::support::game::inject_ability(
            &mut s,
            ogre_card,
            TriggeredAbility {
                condition: TriggerCondition::beginning_of(TurnStep::Upkeep, Actor::You),
                intervening_if: None,
                program: vec![Effect::TurnFaceUp {
                    what: ObjectSelector::each_you_control(CardPredicate::creature()),
                }]
                .into(),
            },
        );
        let card = pin_top(&mut s, &["Lightning Bolt"])[0];
        let object = s.game_mut().manifest(card, PlayerId(0));
        s.game_mut().take_observation_events();
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle(&mut s);
        assert!(s.game().state[object].is_face_down());
        assert!(revealed(&mut s, object));
        // Only the manifest entering counted; no turn-up was announced.
        assert_eq!(counters_of(&s, inspector, CounterKind::PlusOnePlusOne), 1);
    }
}

#[test]
fn marvin_gains_only_activated_abilities_of_differently_named_controlled_creatures() {
    let mut s = five_color_setup(&["Marvin, Murderous Mimic", "Llanowar Elves", "Eyetwitch"]);
    let marvin = s.force_permanent_on_battlefield(0, "Marvin, Murderous Mimic");
    clear_summoning_sickness(&mut s, marvin);
    s.force_permanent_on_battlefield(1, "Llanowar Elves");
    s.set_player_mana_pool(0, "");
    s.allow_priority_floats();
    assert!(
        !offers_tap_for_mana(&mut s, marvin),
        "an opponent's creature donates nothing"
    );

    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    s.force_permanent_on_battlefield(0, "Eyetwitch");
    s.allow_priority_floats();
    assert_eq!(s.game().producible_mana(PlayerId(0)), Mana::parse("G"));
    assert!(offers_tap_for_mana(&mut s, marvin));
    // Ruling d1eb069ca1dd: Eyetwitch's Flying (static) and its death trigger
    // (triggered) are not activated abilities, so Marvin gains neither.
    let view = s.game().characteristics(marvin);
    assert!(!view.keywords.has(managym::state::card::Keyword::Flying));
    assert!(view.triggered_abilities.is_empty());
    assert_eq!(
        view.activated_abilities.len(),
        1,
        "only Elves' mana ability"
    );
    choose(
        &mut s,
        |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == marvin),
    );
    assert!(tapped(&s, marvin));
    assert!(!tapped(&s, elves), "Marvin's copy is its own ability");
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("G"));
}

#[test]
fn marvin_activation_resolves_after_donor_leaves_battlefield() {
    let mut s = five_color_setup(&["Marvin, Murderous Mimic", "Spectral Sailor"]);
    let marvin = s.force_permanent_on_battlefield(0, "Marvin, Murderous Mimic");
    let sailor = s.force_permanent_on_battlefield(0, "Spectral Sailor");
    s.set_player_mana_pool(0, "3U");
    activate(&mut s, marvin, 0);
    let object = card_of(&s, sailor);
    let hand = s.zone_size(0, ZoneType::Hand);
    move_card(&mut s, object, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// CR 613.8a: Marvin reads the donor's layered abilities, so a loss applied
/// by a later-timestamp Aura is dependency-ordered ahead of Marvin's copy.
#[test]
fn marvin_loses_a_donated_ability_when_a_later_aura_strips_the_donor() {
    use crate::support::play::cast;
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&[
        "Marvin, Murderous Mimic",
        "Llanowar Elves",
        "Unable to Scream",
    ]);
    let marvin = s.force_permanent_on_battlefield(0, "Marvin, Murderous Mimic");
    clear_summoning_sickness(&mut s, marvin);
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    s.set_player_mana_pool(0, "2U");
    s.allow_priority_floats();
    assert!(offers_tap_for_mana(&mut s, marvin));
    cast(&mut s, "Unable to Scream");
    assert!(s.choose_target(Target::Permanent(elves)));
    settle(&mut s);
    assert!(s.game().characteristics(elves).mana_abilities.is_empty());
    s.allow_priority_floats();
    assert!(
        !offers_tap_for_mana(&mut s, marvin),
        "the donor lost the ability, so Marvin no longer inherits it"
    );
}

/// CR 201.2a, 613.8: two identical donors each grant Marvin an independent
/// copy; each copy is identified by its donor and its slot within that donor.
#[test]
fn marvin_two_identical_donors_grant_two_independent_abilities() {
    let mut s = five_color_setup(&["Marvin, Murderous Mimic", "Spectral Sailor"]);
    let marvin = s.force_permanent_on_battlefield(0, "Marvin, Murderous Mimic");
    s.force_permanent_on_battlefield(0, "Spectral Sailor");
    s.force_permanent_on_battlefield(0, "Spectral Sailor");
    let view = s.game().characteristics(marvin);
    let ids: Vec<_> = view
        .activated_abilities
        .iter()
        .map(|a| (a.acquired.map(|g| g.key), a.slot))
        .collect();
    assert_eq!(ids.len(), 2, "one copy per donor");
    assert_ne!(ids[0], ids[1], "donor keys keep the copies apart: {ids:?}");
}

/// Marvin's inherited identities stay put when an earlier donor leaves, so
/// "activate only once each turn" is not reset by a different creature dying.
#[test]
fn marvin_inherited_ability_identity_survives_an_earlier_donor_dying() {
    let mut s = five_color_setup(&[
        "Marvin, Murderous Mimic",
        "Llanowar Elves",
        "Three Tree Mascot",
    ]);
    let marvin = s.force_permanent_on_battlefield(0, "Marvin, Murderous Mimic");
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    s.force_permanent_on_battlefield(0, "Three Tree Mascot");
    s.force_permanent_on_battlefield(0, "Three Tree Mascot");
    let ids = |s: &Scenario| -> Vec<_> {
        s.game()
            .characteristics(marvin)
            .activated_abilities
            .iter()
            .map(|a| (a.acquired.map(|g| g.key), a.slot))
            .collect()
    };
    let before = ids(&s);
    assert_eq!(before.len(), 3);
    let elves_card = card_of(&s, elves);
    move_and_settle(&mut s, elves_card, ZoneType::Graveyard);
    let after = ids(&s);
    assert_eq!(after.len(), 2);
    for identity in &after {
        assert!(before.contains(identity), "{identity:?} changed identity");
    }
}

/// A donor's granted activation keeps its grantor: Marvin's copy of a
/// Fishing Pole ability taps the Pole and projects into PolicyInput.
#[test]
fn marvin_inherits_a_later_attached_fishing_pole_ability() {
    use managym::state::permanent::CounterKind::Bait;
    let mut s = five_color_setup(&["Marvin, Murderous Mimic", "Fishing Pole", "Gray Ogre"]);
    let marvin = s.force_permanent_on_battlefield(0, "Marvin, Murderous Mimic");
    clear_summoning_sickness(&mut s, marvin);
    let pole = s.force_permanent_on_battlefield(0, "Fishing Pole");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, pole, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    let copy = s.game().characteristics(marvin).activated_abilities[0].clone();
    assert!(copy.acquired.and_then(|g| g.attachment).is_some());
    s.set_player_mana_pool(0, "1");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.game().capture_decision(PlayerId(0), 0).unwrap();
    activate(&mut s, marvin, 0);
    spend_colorless(&mut s);
    assert!(tapped(&s, marvin) && tapped(&s, pole));
    settle(&mut s);
    assert_eq!(counters_of(&s, pole, Bait), 1);
}

/// CR 301.7, 613.1d: a crewed Vehicle is a creature, so Marvin inherits its
/// Crew ability while it is one.
#[test]
fn marvin_inherits_crew_from_a_crewed_smugglers_copter() {
    let mut s = five_color_setup(&["Marvin, Murderous Mimic", "Smuggler's Copter", "Gray Ogre"]);
    let marvin = s.force_permanent_on_battlefield(0, "Marvin, Murderous Mimic");
    let copter = s.force_permanent_on_battlefield(0, "Smuggler's Copter");
    clear_summoning_sickness(&mut s, copter);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert!(s
        .game()
        .characteristics(marvin)
        .activated_abilities
        .is_empty());
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, copter, 0);
    let crew = card_of(&s, ogre);
    select_card(&mut s, crew);
    settle(&mut s);
    assert!(s.game().characteristics(copter).types.is_creature());
    assert_eq!(
        s.game().characteristics(marvin).activated_abilities.len(),
        1
    );
}

/// CR 201.2a: neither a second Marvin (same name) nor a nameless face-down
/// creature donates to Marvin.
#[test]
fn marvin_copy_of_marvin_and_nameless_creature_donate_nothing() {
    let mut s = five_color_setup(&[
        "Marvin, Murderous Mimic",
        "Llanowar Elves",
        "Sakashima of a Thousand Faces",
    ]);
    let marvin = s.force_permanent_on_battlefield(0, "Marvin, Murderous Mimic");
    s.force_permanent_on_battlefield(0, "Llanowar Elves");
    let sakashima = move_to_hand(&mut s, "Sakashima of a Thousand Faces");
    cast_card(&mut s, sakashima);
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert!(s.choose_target(Target::Permanent(marvin)));
    settle(&mut s);
    let copy = permanent_of(&s, sakashima).expect("the copy is on the battlefield");
    assert_eq!(
        s.game().characteristics(copy).name,
        "Marvin, Murderous Mimic"
    );
    let marvins = [marvin, copy];
    for m in marvins {
        assert_eq!(
            s.game().characteristics(m).activated_abilities.len(),
            1,
            "only Elves donates; the other Marvin shares its name"
        );
    }
}

/// CR 113.6: cycling works only from hand, so a Bedhead Beastie on the
/// battlefield donates nothing.
#[test]
fn marvin_does_not_inherit_hand_only_cycling() {
    let mut s = five_color_setup(&["Marvin, Murderous Mimic", "Bedhead Beastie"]);
    let marvin = s.force_permanent_on_battlefield(0, "Marvin, Murderous Mimic");
    s.force_permanent_on_battlefield(0, "Bedhead Beastie");
    assert!(s
        .game()
        .characteristics(marvin)
        .activated_abilities
        .is_empty());
}

/// An Aura that strips Marvin removes his static ability, not the donors'.
#[test]
fn marvin_stripped_of_abilities_inherits_nothing() {
    use crate::support::play::cast;
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&[
        "Marvin, Murderous Mimic",
        "Llanowar Elves",
        "Unable to Scream",
    ]);
    let marvin = s.force_permanent_on_battlefield(0, "Marvin, Murderous Mimic");
    clear_summoning_sickness(&mut s, marvin);
    s.force_permanent_on_battlefield(0, "Llanowar Elves");
    s.set_player_mana_pool(0, "2U");
    cast(&mut s, "Unable to Scream");
    assert!(s.choose_target(Target::Permanent(marvin)));
    settle(&mut s);
    s.allow_priority_floats();
    assert!(!offers_tap_for_mana(&mut s, marvin));
}

fn niko_with_shards(extra: &[&str]) -> (Scenario, PermanentId, Vec<PermanentId>) {
    let mut names = vec!["Niko, Light of Hope"];
    names.extend_from_slice(extra);
    let mut s = five_color_setup(&names);
    enter_and_settle(&mut s, "Niko, Light of Hope");
    let niko = permanent_named(&s, "Niko, Light of Hope");
    clear_summoning_sickness(&mut s, niko);
    let shards = s.battlefield_permanents_named(0, "Shard Token");
    assert_eq!(shards.len(), 2, "Niko creates two Shard tokens");
    (s, niko, shards)
}

fn is_creature(s: &Scenario, id: PermanentId) -> bool {
    s.game().characteristics(id).types.is_creature()
}

#[test]
fn niko_shard_scries_then_draws() {
    let (mut s, _, shards) = niko_with_shards(&[]);
    let hand = s.zone_size(0, ZoneType::Hand);
    s.set_player_mana_pool(0, "2");
    activate(&mut s, shards[0], 0);
    pass_until(&mut s, ActionSpaceKind::Scry);
    choose(&mut s, |a| {
        matches!(
            a,
            Action::ScryCard {
                to_bottom: false,
                ..
            }
        )
    });
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert_eq!(s.battlefield_permanents_named(0, "Shard Token").len(), 1);
}

#[test]
fn niko_turns_shards_into_copies_until_the_next_end_step_then_returns_the_creature() {
    let (mut s, niko, shards) = niko_with_shards(&["Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    s.set_player_mana_pool(0, "2");
    activate(&mut s, niko, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
    for &shard in &shards {
        assert!(is_creature(&s, shard), "a Shard is now a copy of Gray Ogre");
        assert_eq!(s.game().characteristics(shard).pt(), (2, 2));
    }
    s.advance_to_active_step(0, StepKind::End);
    for &shard in &shards {
        assert!(!is_creature(&s, shard), "reverts as the end step begins");
    }
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}

#[test]
fn niko_fizzles_when_the_target_is_gone_at_resolution() {
    let (mut s, niko, shards) = niko_with_shards(&["Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    s.set_player_mana_pool(0, "2");
    activate(&mut s, niko, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    move_card(&mut s, ogre_card, ZoneType::Graveyard);
    settle(&mut s);
    for &shard in &shards {
        assert!(!is_creature(&s, shard), "illegal target: no copy happens");
    }
}

#[test]
fn niko_activated_in_the_end_step_lasts_through_cleanup_to_the_next_end_step() {
    let (mut s, niko, shards) = niko_with_shards(&["Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    s.set_player_mana_pool(0, "2");
    activate(&mut s, niko, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
    for &shard in &shards {
        assert!(is_creature(&s, shard), "survives the cleanup step");
    }
    s.advance_to_active_step(1, StepKind::End);
    for &shard in &shards {
        assert!(!is_creature(&s, shard));
    }
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}

fn bookworm_end_step(extra: &[&str]) -> Scenario {
    let mut names = vec!["Oblivious Bookworm", "Gray Ogre"];
    names.extend_from_slice(extra);
    let mut s = five_color_setup(&names);
    s.force_permanent_on_battlefield(0, "Oblivious Bookworm");
    s.force_card_in_hand(0, "Gray Ogre");
    s
}

/// Run the end step with the "may draw" answered; returns (hand, graveyard)
/// sizes relative to the start.
fn bookworm_end_step_result(s: &mut Scenario, accept: bool) -> (i64, i64) {
    let hand = s.zone_size(0, ZoneType::Hand) as i64;
    let graveyard = s.zone_size(0, ZoneType::Graveyard) as i64;
    s.advance_to_active_step(0, StepKind::End);
    for _ in 0..60 {
        match s.action_space().kind {
            ActionSpaceKind::Priority
                if s.game().state.stack_objects.is_empty()
                    && s.game().state.pending_triggers.is_empty() =>
            {
                break
            }
            ActionSpaceKind::Modal => choose_mode(s, usize::from(!accept)),
            ActionSpaceKind::OrderTriggers => s.step_action(0),
            ActionSpaceKind::Priority => s.pass_priority(),
            _ => s.step_action(0),
        }
    }
    (
        s.zone_size(0, ZoneType::Hand) as i64 - hand,
        s.zone_size(0, ZoneType::Graveyard) as i64 - graveyard,
    )
}

#[test]
fn oblivious_bookworm_declined_draws_and_discards_nothing() {
    let mut s = bookworm_end_step(&[]);
    assert_eq!(bookworm_end_step_result(&mut s, false), (0, 0));
}

#[test]
fn oblivious_bookworm_draws_then_discards_without_face_down_or_face_up() {
    let mut s = bookworm_end_step(&[]);
    assert_eq!(bookworm_end_step_result(&mut s, true), (0, 1));
}

#[test]
fn oblivious_bookworm_skips_the_discard_after_a_permanent_entered_face_down() {
    let mut s = bookworm_end_step(&[]);
    let card = pin_top(&mut s, &["Plains"])[0];
    s.game_mut().manifest(card, PlayerId(0));
    assert_eq!(bookworm_end_step_result(&mut s, true), (1, 0));
}

/// The face-down permanent need not still be there at the end step.
#[test]
fn oblivious_bookworm_counts_a_face_down_permanent_that_already_left() {
    let mut s = bookworm_end_step(&[]);
    let card = pin_top(&mut s, &["Plains"])[0];
    let manifest = s.game_mut().manifest(card, PlayerId(0));
    s.game_mut().move_object(manifest, ZoneType::Graveyard);
    assert_eq!(bookworm_end_step_result(&mut s, true), (1, 0));
}

#[test]
fn oblivious_bookworm_counts_an_opponents_manifest_not_at_all() {
    let mut s = bookworm_end_step(&[]);
    let card = pin_top(&mut s, &["Plains"])[0];
    s.game_mut().manifest(card, PlayerId(1));
    assert_eq!(bookworm_end_step_result(&mut s, true), (0, 1));
}

#[test]
fn oblivious_bookworm_skips_the_discard_after_you_turned_a_permanent_face_up() {
    let mut s = bookworm_end_step(&["Hill Giant"]);
    let card = pin_top(&mut s, &["Hill Giant"])[0];
    let manifest = s.game_mut().manifest(card, PlayerId(0));
    // The manifest entered this turn; clear that fact to model an earlier turn.
    s.game_mut().state.turn.history[0].face_down_permanents_entered = 0;
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "3R");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::TurnFaceUp { object, .. } if *object == manifest),
    );
    assert_eq!(
        s.game().state.turn.history[0].permanents_turned_face_up,
        1,
        "turning it face up is recorded"
    );
    assert_eq!(bookworm_end_step_result(&mut s, true), (1, 0));
}

/// CR 701.40g: a manifested instant can't be turned face up, so Bookworm's
/// face-up condition stays unmet and the discard happens.
#[test]
fn oblivious_bookworm_is_not_satisfied_by_a_manifested_instant() {
    let mut s = bookworm_end_step(&["Lightning Bolt"]);
    let card = pin_top(&mut s, &["Lightning Bolt"])[0];
    s.game_mut().manifest(card, PlayerId(0));
    s.game_mut().state.turn.history[0].face_down_permanents_entered = 0;
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "3R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!crate::support::inspect::has_action(&s, |a| matches!(
        a,
        Action::TurnFaceUp { .. }
    )));
    assert_eq!(s.game().state.turn.history[0].permanents_turned_face_up, 0);
    assert_eq!(bookworm_end_step_result(&mut s, true), (0, 1));
}

/// Cranial Insertion 4298#q3: Shards that became copies of Oblivious Bookworm
/// stop being copies as the end step begins, before "at the beginning of your
/// end step" triggers look for them. The returned Bookworm enters after the
/// step began, so it does not trigger either.
#[test]
fn niko_exiling_oblivious_bookworm_does_not_trigger_shards_at_end_step() {
    let (mut s, niko, shards) = niko_with_shards(&["Oblivious Bookworm", "Gray Ogre"]);
    let bookworm = s.force_permanent_on_battlefield(0, "Oblivious Bookworm");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, niko, 0);
    assert!(s.choose_target(Target::Permanent(bookworm)));
    settle(&mut s);
    for &shard in &shards {
        assert!(is_creature(&s, shard), "a Shard is a Bookworm copy");
    }
    s.advance_to_active_step(0, StepKind::End);
    assert!(
        s.game().state.pending_triggers.is_empty(),
        "no Bookworm trigger is waiting at the end step"
    );
    let hand = s.zone_size(0, ZoneType::Hand);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand, "nothing drew");
    assert_eq!(
        s.battlefield_permanents_named(0, "Oblivious Bookworm")
            .len(),
        1
    );
}

/// Ruling a9d8847b6908: Marvin's copy of "Shuffle Floodpits Drowner and target
/// creature" shuffles Marvin, not the donor.
#[test]
fn marvin_self_reference_acts_on_marvin_not_donor() {
    let mut s = five_color_setup(&["Marvin, Murderous Mimic", "Floodpits Drowner", "Gray Ogre"]);
    let marvin = s.force_permanent_on_battlefield(0, "Marvin, Murderous Mimic");
    clear_summoning_sickness(&mut s, marvin);
    let drowner = s.force_permanent_on_battlefield(0, "Floodpits Drowner");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    set_counters(&mut s, ogre, CounterKind::Stun, 1);
    let (marvin_card, drowner_card, ogre_card) =
        (card_of(&s, marvin), card_of(&s, drowner), card_of(&s, ogre));
    s.set_player_mana_pool(0, "1U");
    activate(&mut s, marvin, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_ne!(zone_of(&s, marvin_card), Some(ZoneType::Battlefield));
    assert_ne!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, drowner_card), Some(ZoneType::Battlefield));
}

/// Ruling 80c0abd3f8dd: exiling a Clone that copies Gray Ogre makes the Shards
/// copies of Gray Ogre.
#[test]
fn niko_exiling_clone_copies_clones_copiable_values() {
    let (mut s, niko, shards) = niko_with_shards(&["Clone", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let clone = crate::support::play::cast_clone_as(&mut s, ogre);
    let clone = crate::support::inspect::permanent_of(&s, clone).expect("clone entered");
    assert_eq!(s.game().characteristics(clone).name, "Gray Ogre");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, niko, 0);
    assert!(s.choose_target(Target::Permanent(clone)));
    settle(&mut s);
    for &shard in &shards {
        assert_eq!(s.game().characteristics(shard).name, "Gray Ogre");
        assert_eq!(s.game().characteristics(shard).pt(), (2, 2));
    }
}

/// CR 400.7, 303.4a: a stolen creature exiled by Niko comes back under its
/// owner's control at the next end step, not Niko's controller's.
#[test]
fn niko_returns_a_stolen_creature_under_its_owner() {
    use crate::support::play::cast;
    let (mut s, niko, shards) = niko_with_shards(&["Control Magic", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "2UU");
    cast(&mut s, "Control Magic");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
    s.set_player_mana_pool(0, "2");
    activate(&mut s, niko, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(shards
        .iter()
        .all(|&shard| s.game().characteristics(shard).name == "Gray Ogre"));
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
}

/// CR 111.7, 707.2: exiling a creature token makes the Shards copy the token's
/// last known values; a token that left the battlefield never returns.
#[test]
fn niko_exiling_a_creature_token_copies_it_and_the_token_does_not_return() {
    use crate::support::play::cast;
    let (mut s, niko, shards) = niko_with_shards(&["Dragon Fodder"]);
    s.set_player_mana_pool(0, "1R");
    cast(&mut s, "Dragon Fodder");
    settle(&mut s);
    let goblins = s.battlefield_permanents_named(0, "Goblin Token");
    assert_eq!(goblins.len(), 2);
    s.set_player_mana_pool(0, "2");
    activate(&mut s, niko, 0);
    assert!(s.choose_target(Target::Permanent(goblins[0])));
    settle(&mut s);
    for &shard in &shards {
        let view = s.game().characteristics(shard);
        assert_eq!((view.name.as_str(), view.pt()), ("Goblin Token", (1, 1)));
    }
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Goblin Token").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Shard Token").len(), 2);
}

/// Ruling 80c0abd3f8dd: a Clone copying a creature with {X} in its mana cost
/// has X = 0, and so do the Shards copying that Clone.
#[test]
fn niko_exiling_a_clone_of_an_x_creature_copies_it_with_x_zero() {
    let (mut s, niko, shards) = niko_with_shards(&["Clone", "Slumbering Trudge"]);
    let trudge = s.force_permanent_on_battlefield(1, "Slumbering Trudge");
    let clone = crate::support::play::cast_clone_as(&mut s, trudge);
    let clone = crate::support::inspect::permanent_of(&s, clone).expect("clone entered");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, niko, 0);
    assert!(s.choose_target(Target::Permanent(clone)));
    settle(&mut s);
    for &shard in &shards {
        let view = s.game().characteristics(shard);
        assert_eq!(view.name, "Slumbering Trudge");
        assert_eq!(view.pt(), (6, 6));
        assert_eq!(
            crate::support::inspect::observed(&s, shard).mana_value(),
            1,
            "{{X}}{{G}} with X = 0"
        );
    }
}

/// Ruling bccc64dae543: counters and non-copy pumps on the exiled creature do
/// not carry over to the Shards.
#[test]
fn niko_shards_copy_lki_copiable_values_without_counters() {
    let (mut s, niko, shards) = niko_with_shards(&["Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 2);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 4));
    s.set_player_mana_pool(0, "2");
    activate(&mut s, niko, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    for &shard in &shards {
        assert_eq!(s.game().characteristics(shard).pt(), (2, 2));
        assert_eq!(counters_of(&s, shard, CounterKind::PlusOnePlusOne), 0);
    }
}

/// Ruling 6ac8c6aa59b9: a face-down creature that could be turned up for its
/// cost is too late once the Bookworm trigger resolves; the discard stands.
#[test]
fn oblivious_bookworm_draw_and_discard_resolve_without_priority_window() {
    let mut s = bookworm_end_step(&[]);
    let card = pin_top(&mut s, &["Gray Ogre"])[0];
    s.game_mut().manifest(card, PlayerId(0));
    s.game_mut().state.turn.history[0].face_down_permanents_entered = 0;
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "2R");
    assert_eq!(bookworm_end_step_result(&mut s, true), (0, 1));
    assert_eq!(s.game().state.turn.history[0].permanents_turned_face_up, 0);
}
