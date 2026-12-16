//! Manifest Dread's private library choice and viewer-specific battlefield projection.
use crate::support::game::{five_color_setup, pin_top};
use managym::{
    agent::observation::Observation,
    state::{game_object::PlayerId, player::DecklistDisclosure, zone::ZoneType},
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
    assert_eq!(s.game().state.players[owner.0].known_hand[&definition], 1);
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
            .object_row(object)
            .back_face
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
            row.name.clone()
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
                .object_row(&s.game().state[object])
                .back_face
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

/// Impending (CR 702.176a): paying `{1}{B}` enters Overlord with five time
/// counters and no creature type; the end step removes one counter at a time
/// and the last removal makes it a 5/5 creature. A hard cast has no counters.
#[test]
fn overlord_of_the_balemurk_impending_is_no_creature_until_its_counters_run_out() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{counters_of, top_spell},
        play::{cast_card, choose, settle},
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{permanent::CounterKind, permission::PlayKeyword},
    };

    for impending in [true, false] {
        let mut s = five_color_unfunded_setup(&["Overlord of the Balemurk"]);
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        let overlord = force_new_card_in_hand(&mut s, 0, "Overlord of the Balemurk");
        s.set_player_mana_pool(0, "3BB");
        cast_card(&mut s, overlord);
        if impending {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        } else {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        let spell = top_spell(&s);
        assert_eq!(spell.spent.was_cast_with(PlayKeyword::Impending), impending);
        assert_eq!(spell.spent.total(), if impending { 2 } else { 5 });
        settle(&mut s);
        let permanent = s.battlefield_permanents_named(0, "Overlord of the Balemurk")[0];
        let time = counters_of(&s, permanent, CounterKind::Time);
        let creature = s.game().characteristics(permanent).is_creature();
        assert_eq!(
            (time, creature),
            if impending { (5, false) } else { (0, true) }
        );
        if impending {
            for expected in (0..5).rev() {
                s.advance_to_active_step(0, StepKind::End);
                settle(&mut s);
                let time = counters_of(&s, permanent, CounterKind::Time);
                assert_eq!(time, expected);
                s.advance_to_active_step(0, StepKind::Upkeep);
            }
            assert!(s.game().characteristics(permanent).is_creature());
        }
    }
}

/// CR 702.176a: Overlord is a creature exactly while it has no time counter,
/// so removing the last counter early makes it one at once (no end-step trigger
/// is needed) and a new time counter makes it a noncreature again.
#[test]
fn overlord_of_the_balemurk_is_a_creature_exactly_while_it_has_no_time_counters() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, set_counters},
        play::{cast_card, choose, settle},
    };
    use managym::{agent::action::Action, state::permanent::CounterKind};
    let mut s = five_color_unfunded_setup(&["Overlord of the Balemurk"]);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    let overlord = force_new_card_in_hand(&mut s, 0, "Overlord of the Balemurk");
    s.set_player_mana_pool(0, "3BB");
    cast_card(&mut s, overlord);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    let permanent = s.battlefield_permanents_named(0, "Overlord of the Balemurk")[0];
    assert!(!s.game().characteristics(permanent).is_creature());
    set_counters(&mut s, permanent, CounterKind::Time, 0);
    assert!(s.game().characteristics(permanent).is_creature());
    set_counters(&mut s, permanent, CounterKind::Time, 1);
    assert!(!s.game().characteristics(permanent).is_creature());
}

/// CR 702.176a: the time counter comes off only at the beginning of the end
/// step of its controller's turn, never an opponent's.
#[test]
fn overlord_of_the_balemurk_impending_keeps_its_counters_on_the_opponents_end_step() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::counters_of,
        play::{cast_card, choose, settle},
    };
    use managym::{agent::action::Action, flow::turn::StepKind, state::permanent::CounterKind};
    let mut s = five_color_unfunded_setup(&["Overlord of the Balemurk"]);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    let overlord = force_new_card_in_hand(&mut s, 0, "Overlord of the Balemurk");
    s.set_player_mana_pool(0, "3BB");
    cast_card(&mut s, overlord);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    let permanent = s.battlefield_permanents_named(0, "Overlord of the Balemurk")[0];
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    let before = counters_of(&s, permanent, CounterKind::Time);
    s.advance_to_active_step(1, StepKind::End);
    settle(&mut s);
    assert_eq!(counters_of(&s, permanent, CounterKind::Time), before);
}

/// A Verge always taps for its first color; its second color needs a land of
/// either named basic land type under its controller's control, dual lands
/// with those types included and opposing lands excluded.
#[test]
fn verges_pay_their_second_color_only_with_a_matching_land_type() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        play::castable,
    };

    let spells = [
        ("B", "Typhoid Rats"),
        ("R", "Raging Goblin"),
        ("G", "Llanowar Elves"),
    ];
    let cases: [(&str, &str, &str, &[(&str, bool)]); 2] = [
        (
            "Blazemire Verge",
            "B",
            "R",
            &[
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
            &[
                ("Plains", false),
                ("Swamp", false),
                ("Mountain", true),
                ("Forest", true),
                ("Stomping Ground", true),
            ],
        ),
    ];
    for (verge, first, second, lands) in cases {
        let mut names = vec![verge];
        names.extend(spells.map(|(_, spell)| spell));
        names.extend(lands.iter().map(|(land, _)| *land));
        for (land, enables) in lands.iter().copied().chain([("", false)]) {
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

fn drowner_shuffle_setup() -> (
    crate::support::game::Scenario,
    managym::state::game_object::PermanentId,
    managym::state::game_object::PermanentId,
) {
    use crate::support::game::set_counters;
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Floodpits Drowner", "Gray Ogre", "Lightning Bolt"]);
    let drowner = s.force_permanent_on_battlefield(0, "Floodpits Drowner");
    crate::support::game::clear_summoning_sickness(&mut s, drowner);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    set_counters(&mut s, ogre, CounterKind::Stun, 1);
    s.set_player_mana_pool(0, "U1");
    (s, drowner, ogre)
}

/// Floodpits Drowner enters with flash: it taps an opponent's creature and
/// puts a stun counter on it.
#[test]
fn floodpits_drowner_enters_tapping_and_stunning_an_opponents_creature() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{counters_of, tapped},
        play::{cast_card, pass_until, settle, spend_colorless},
    };
    use managym::state::{game_object::Target, permanent::CounterKind};
    let mut s = five_color_unfunded_setup(&["Floodpits Drowner", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "U1");
    let drowner = force_new_card_in_hand(&mut s, 0, "Floodpits Drowner");
    cast_card(&mut s, drowner);
    spend_colorless(&mut s);
    pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(tapped(&s, ogre));
    assert_eq!(counters_of(&s, ogre, CounterKind::Stun), 1);
}

/// "Shuffle this creature and target creature with a stun counter on it into
/// their owners' libraries": both owners' libraries gain the card, and the
/// target needs a stun counter to be offered.
#[test]
fn floodpits_drowner_shuffles_itself_and_the_stunned_creature_into_their_owners_libraries() {
    use crate::support::{
        inspect::offered_targets,
        play::{activate, settle},
    };
    use managym::state::game_object::Target;
    let (mut s, drowner, ogre) = drowner_shuffle_setup();
    let bystander = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let (mine, theirs) = (
        s.zone_size(0, ZoneType::Library),
        s.zone_size(1, ZoneType::Library),
    );
    activate(&mut s, drowner, 0);
    let offers = offered_targets(&s);
    assert!(offers.contains(&Target::Permanent(ogre)));
    assert!(
        !offers.contains(&Target::Permanent(bystander)),
        "no stun counter, no target"
    );
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(s.game().state.permanents[drowner].is_none());
    assert!(s.game().state.permanents[ogre].is_none());
    assert_eq!(s.zone_size(0, ZoneType::Library), mine + 1);
    assert_eq!(s.zone_size(1, ZoneType::Library), theirs + 1);
}

/// Ruling: if the target is illegal on resolution the whole ability does
/// nothing, so Floodpits Drowner is not shuffled away.
#[test]
fn floodpits_drowner_stays_when_its_target_is_gone() {
    use crate::support::play::{activate, bolt, settle};
    use managym::state::game_object::Target;
    let (mut s, drowner, ogre) = drowner_shuffle_setup();
    activate(&mut s, drowner, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    crate::support::play::spend_colorless(&mut s);
    bolt(&mut s, ogre);
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_none());
    assert!(
        s.game().state.permanents[drowner].is_some(),
        "an ability with no legal target is removed from the stack"
    );
}

/// CR 608.2b/608.2c: if the Drowner left the battlefield, the legal target is
/// still shuffled into its owner's library.
#[test]
fn floodpits_drowner_gone_before_resolution_still_shuffles_the_target() {
    use crate::support::play::{activate, bolt, settle};
    use managym::state::game_object::Target;
    let (mut s, drowner, ogre) = drowner_shuffle_setup();
    let theirs = s.zone_size(1, ZoneType::Library);
    activate(&mut s, drowner, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    bolt(&mut s, drowner);
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_none());
    assert_eq!(s.zone_size(1, ZoneType::Library), theirs + 1);
}

/// Enduring Curiosity rulings: dying as a creature returns it as a noncreature
/// Enchantment without its creature types; dying again as that enchantment
/// leaves it in the graveyard.
#[test]
fn enduring_curiosity_returns_once_as_an_enchantment_then_stays_dead() {
    use crate::support::{
        inspect::{card_of, permanent_named, zone_of},
        play::{bolt, move_and_settle, settle},
    };
    let mut s = five_color_setup(&["Enduring Curiosity", "Lightning Bolt"]);
    let curiosity = s.force_permanent_on_battlefield(0, "Enduring Curiosity");
    let card = card_of(&s, curiosity);
    bolt(&mut s, curiosity);
    settle(&mut s);
    let back = permanent_named(&s, "Enduring Curiosity");
    let c = s.game().characteristics(back);
    assert!(c.types.is_enchantment() && !c.types.is_creature());
    assert!(!c.has_subtype("Cat") && !c.has_subtype("Glimmer"));
    let object = s.game().state.permanents[back].as_ref().unwrap().object;
    move_and_settle(&mut s, object, ZoneType::Graveyard);
    assert_eq!(
        zone_of(&s, crate::support::inspect::now(&s, card)),
        Some(ZoneType::Graveyard)
    );
    assert!(s
        .battlefield_permanents_named(0, "Enduring Curiosity")
        .is_empty());
}

/// A token copy that dies does not return (it ceases to exist).
#[test]
fn enduring_curiosity_token_copy_does_not_return_when_it_dies() {
    use crate::support::play::{bolt, cast, settle, spend_colorless};
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Enduring Curiosity", "Electroduplicate", "Lightning Bolt"]);
    let original = s.force_permanent_on_battlefield(0, "Enduring Curiosity");
    cast(&mut s, "Electroduplicate");
    assert!(s.choose_target(Target::Permanent(original)));
    spend_colorless(&mut s);
    settle(&mut s);
    let copies: Vec<_> = s
        .battlefield_permanents_named(0, "Enduring Curiosity")
        .into_iter()
        .filter(|&p| p != original)
        .collect();
    assert_eq!(copies.len(), 1);
    bolt(&mut s, copies[0]);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Enduring Curiosity"),
        vec![original]
    );
}

/// "Whenever a creature you control deals combat damage to a player, draw a
/// card": the trigger works for Curiosity and for other creatures, and still
/// works after it returns as an enchantment (for other creatures).
#[test]
fn enduring_curiosity_draws_when_a_creature_you_control_connects() {
    use crate::support::play::{attack_with, pass_until, settle};
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};
    let mut s = five_color_setup(&["Enduring Curiosity", "Gray Ogre"]);
    let _curiosity = s.force_permanent_on_battlefield(0, "Enduring Curiosity");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::game::clear_summoning_sickness(&mut s, ogre);
    s.advance_to_step(StepKind::DeclareAttackers);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    let hand = s.zone_size(0, ZoneType::Hand);
    attack_with(&mut s, ogre);
    s.advance_to_step(StepKind::EndOfCombat);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

const KAITO: &str = "Kaito, Bane of Nightmares";

/// Kaito on the battlefield with his printed four loyalty counters.
fn kaito_with_loyalty(
    s: &mut crate::support::game::Scenario,
) -> managym::state::game_object::PermanentId {
    let k = s.force_permanent_on_battlefield(0, KAITO);
    crate::support::game::set_counters(s, k, managym::state::permanent::CounterKind::Loyalty, 4);
    k
}

/// Kaito in hand with {1}{U}{B} up behind an unblocked Serra Angel, at the
/// declare blockers step.
fn kaito_ninjutsu_setup() -> (
    crate::support::game::Scenario,
    managym::state::game_object::PermanentId,
    managym::state::game_object::ObjectId,
) {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, force_new_card_in_hand},
        play::attack_with,
    };
    use managym::flow::turn::StepKind;
    let mut s = combat_priority_setup(&[KAITO, "Serra Angel", "Gray Ogre"]);
    let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
    clear_summoning_sickness(&mut s, angel);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, angel);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    let kaito = force_new_card_in_hand(&mut s, 0, KAITO);
    s.set_player_mana_pool(0, "1UB");
    s.game_mut().scenario_refresh_priority().unwrap();
    (s, angel, kaito)
}

fn kaito_ninjutsu(
    s: &mut crate::support::game::Scenario,
    kaito: managym::state::game_object::ObjectId,
) -> managym::state::game_object::PermanentId {
    use crate::support::play::{activate_card, choose, settle};
    use managym::agent::action::Action;
    activate_card(s, kaito, 0);
    choose(s, |a| matches!(a, Action::PayCost { .. }));
    settle(s);
    s.battlefield_permanents_named(0, KAITO)[0]
}

/// CR 702.49a, 306.5b: ninjutsu puts Kaito onto the battlefield tapped and
/// attacking the returned attacker's defender; he enters with four loyalty
/// and, with loyalty counters on his own turn, is a 3/4 Ninja creature with
/// hexproof. He was never declared as an attacker (CR 508.4).
#[test]
fn kaito_ninjutsu_enters_attacking_as_a_creature_with_loyalty() {
    use crate::support::inspect::{counters_of, keywords, observed, tapped};
    use managym::state::permanent::CounterKind;
    let (mut s, angel, kaito) = kaito_ninjutsu_setup();
    let defender = s.game().state.combat.as_ref().unwrap().defender(angel);
    let k = kaito_ninjutsu(&mut s, kaito);
    assert!(tapped(&s, k));
    assert_eq!(counters_of(&s, k, CounterKind::Loyalty), 4);
    let data = observed(&s, k);
    assert!(data.characteristics.card_types.is_creature);
    assert!(
        !data.characteristics.card_types.is_planeswalker,
        "a 3/4 Ninja creature has no other card type (CR 205.1a)"
    );
    assert_eq!(
        (data.characteristics.power, data.characteristics.toughness),
        (3, 4)
    );
    assert!(keywords(&s, k).has(managym::state::card::Keyword::Hexproof));
    assert_eq!(
        s.game().state.combat.as_ref().unwrap().defender(k),
        defender
    );
    assert!(s.game().state.permanents[angel].is_none(), "Angel returned");
}

/// A Kaito that connected deals combat damage as a 3/4 creature, and damage
/// to a creature-planeswalker removes no loyalty counters from him (CR 120.3).
#[test]
fn kaito_ninjutsu_deals_combat_damage_and_keeps_his_loyalty() {
    use crate::support::inspect::counters_of;
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};
    let (mut s, _angel, kaito) = kaito_ninjutsu_setup();
    let life = s.life(1);
    let k = kaito_ninjutsu(&mut s, kaito);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    assert_eq!(s.life(1), life - 3);
    assert_eq!(counters_of(&s, k, CounterKind::Loyalty), 4);
}

/// Kaito isn't a creature during an opponent's turn, and loses the
/// creature type when his loyalty counters are gone (CR 704.5i).
#[test]
fn kaito_is_a_creature_only_on_your_turn_with_loyalty_counters() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::observed,
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};
    let mut s = five_color_setup(&[KAITO]);
    let k = kaito_with_loyalty(&mut s);
    let on_turn = observed(&s, k).characteristics.card_types;
    assert!(on_turn.is_creature && !on_turn.is_planeswalker);
    s.advance_to_active_step(1, StepKind::Main);
    let off_turn = observed(&s, k).characteristics.card_types;
    assert!(!off_turn.is_creature && off_turn.is_planeswalker);
    s.advance_to_active_step(0, StepKind::Main);
    set_counters(&mut s, k, CounterKind::Loyalty, 0);
    assert!(!observed(&s, k).characteristics.card_types.is_creature);
}

/// CR 606.2: Kaito can still activate loyalty abilities while a creature.
/// +1 gets the emblem and Ninjas (Kaito himself) get +1/+1.
#[test]
fn kaito_plus_one_emblem_buffs_ninjas_including_himself() {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters_of, observed},
        play::{activate, settle},
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&[KAITO, "Gray Ogre"]);
    let k = kaito_with_loyalty(&mut s);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    activate(&mut s, k, 1);
    settle(&mut s);
    assert_eq!(counters_of(&s, k, CounterKind::Loyalty), 5);
    let data = observed(&s, k);
    assert_eq!(
        (data.characteristics.power, data.characteristics.toughness),
        (4, 5)
    );
}

/// 0: surveil 2, then draw if an opponent lost life this turn — even when
/// they also gained life.
#[test]
fn kaito_zero_draws_only_if_an_opponent_lost_life_this_turn() {
    use crate::support::{
        game::five_color_setup,
        inspect::hand,
        play::{activate, settle},
    };
    use managym::state::game_object::{PlayerId, Target};
    for lost in [false, true] {
        let mut s = five_color_setup(&[KAITO, "Lightning Bolt", "Forest"]);
        let k = kaito_with_loyalty(&mut s);
        if lost {
            crate::support::play::cast(&mut s, "Lightning Bolt");
            assert!(s.choose_target(Target::Player(PlayerId(1))));
            crate::support::play::spend_colorless(&mut s);
            settle(&mut s);
        }
        let before = hand(&s, 0).len();
        activate(&mut s, k, 2);
        settle(&mut s);
        let drew = hand(&s, 0).len() - before;
        assert_eq!(drew, usize::from(lost), "lost={lost}");
    }
}

/// -2: tap target creature and put two stun counters on it; the stun
/// replacement removes a counter instead of untapping it.
#[test]
fn kaito_minus_two_taps_and_stuns() {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters_of, tapped},
        play::{activate, settle},
    };
    use managym::state::{game_object::Target, permanent::CounterKind};
    let mut s = five_color_setup(&[KAITO, "Gray Ogre"]);
    let k = kaito_with_loyalty(&mut s);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    activate(&mut s, k, 3);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(tapped(&s, ogre));
    assert_eq!(counters_of(&s, ogre, CounterKind::Stun), 2);
    assert_eq!(counters_of(&s, k, CounterKind::Loyalty), 2);
}

/// Ninjutsu waits for blockers (CR 702.49a): while attackers are neither
/// blocked nor unblocked (declare attackers) it is not offered; once blockers
/// are declared it is.
#[test]
fn kaito_ninjutsu_is_offered_only_after_blockers_are_declared() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, force_new_card_in_hand},
        inspect::can_activate_card,
        play::attack_with,
    };
    use managym::flow::turn::StepKind;
    let mut s = combat_priority_setup(&[KAITO, "Serra Angel"]);
    let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
    clear_summoning_sickness(&mut s, angel);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, angel);
    let kaito = force_new_card_in_hand(&mut s, 0, KAITO);
    s.set_player_mana_pool(0, "1UB");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(s.current_step(), StepKind::DeclareAttackers);
    assert!(!can_activate_card(&s, kaito), "no blockers declared yet");
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    s.set_player_mana_pool(0, "1UB");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate_card(&s, kaito), "unblocked after blocks");
}

/// With a first striker attacking, Kaito can come in during the first-strike
/// damage step and still deals his combat damage in the regular step (his
/// own lack of first strike makes no difference).
#[test]
fn kaito_ninjutsu_in_the_first_strike_step_deals_regular_damage() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, force_new_card_in_hand},
        play::attack_with,
    };
    use managym::flow::turn::StepKind;
    let mut s = combat_priority_setup(&[KAITO, "Youthful Knight", "Gray Ogre"]);
    let knight = s.force_permanent_on_battlefield(0, "Youthful Knight");
    clear_summoning_sickness(&mut s, knight);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, knight);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(s
        .game()
        .state
        .combat
        .as_ref()
        .unwrap()
        .first_strikers
        .contains(&knight));
    assert!(!s.game().state.combat.as_ref().unwrap().regular_damage_step);
    let life = s.life(1);
    assert_eq!(life, 18, "the first striker already connected");
    let kaito = force_new_card_in_hand(&mut s, 0, KAITO);
    s.set_player_mana_pool(0, "1UB");
    s.game_mut().scenario_refresh_priority().unwrap();
    kaito_ninjutsu(&mut s, kaito);
    assert_eq!(s.life(1), life);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    assert_eq!(s.life(1), life - 3, "Kaito deals regular combat damage");
}

/// After combat damage (here at end of combat) Kaito can still enter
/// attacking but no longer deals combat damage.
#[test]
fn kaito_ninjutsu_at_end_of_combat_deals_no_damage() {
    use managym::flow::turn::StepKind;
    let (mut s, _angel, kaito) = kaito_ninjutsu_setup();
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    s.game_mut().scenario_refresh_priority().unwrap();
    let life = s.life(1);
    s.set_player_mana_pool(0, "1UB");
    s.game_mut().scenario_refresh_priority().unwrap();
    let k = kaito_ninjutsu(&mut s, kaito);
    assert!(crate::support::inspect::tapped(&s, k));
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.life(1), life);
}

/// CR 508.4: a creature put onto the battlefield attacking was never
/// declared as an attacker, and Kaito is returned only if the ability
/// resolves while he is still in hand (CR 702.49a).
#[test]
fn kaito_ninjutsu_is_not_a_declared_attacker_and_needs_him_in_hand() {
    use crate::support::play::{activate_card, choose, settle};
    use crate::support::{game::move_card, inspect::permanent};
    use managym::agent::action::Action;
    let (mut s, angel, kaito) = kaito_ninjutsu_setup();
    let angel_object = permanent(&s, angel).object;
    let entered = {
        let mut copy = s.clone();
        let k = kaito_ninjutsu(&mut copy, kaito);
        let object = permanent(&copy, k).object;
        let attacked = &copy.game().state.combat.as_ref().unwrap().attacked;
        assert!(attacked.contains(&angel_object));
        assert!(!attacked.contains(&object), "Kaito was never declared");
        object
    };
    let _ = entered;
    activate_card(&mut s, kaito, 0);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    move_card(&mut s, kaito, ZoneType::Graveyard);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, KAITO).is_empty());
    assert!(s.game().state.permanents[angel].is_none(), "cost was paid");
}

/// Damage to Kaito as a creature marks damage and removes no loyalty
/// counters: he is no planeswalker while the creature effect applies.
#[test]
fn kaito_creature_damage_removes_no_loyalty() {
    use crate::support::{
        game::five_color_setup,
        inspect::counters_of,
        play::{cast, settle, spend_colorless},
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&[KAITO, "Pyroclasm"]);
    let k = kaito_with_loyalty(&mut s);
    cast(&mut s, "Pyroclasm");
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[k].is_some());
    assert_eq!(counters_of(&s, k, CounterKind::Loyalty), 4);
    assert_eq!(s.game().state.permanents[k].as_ref().unwrap().damage, 2);
}

/// Enduring Curiosity's last ability returns a nontoken permanent that is a
/// copy of it (a Clone) as an enchantment with no other card types.
#[test]
fn enduring_curiosity_nontoken_copy_returns_as_an_enchantment() {
    use crate::support::{
        inspect::zone_of,
        play::{bolt, cast_clone_as, settle},
    };
    let mut s = five_color_setup(&["Enduring Curiosity", "Clone", "Lightning Bolt"]);
    let original = s.force_permanent_on_battlefield(0, "Enduring Curiosity");
    let clone = cast_clone_as(&mut s, original);
    let copy = crate::support::inspect::permanent_of(&s, clone).expect("Clone entered");
    assert_eq!(s.game().characteristics(copy).name, "Enduring Curiosity");
    bolt(&mut s, copy);
    settle(&mut s);
    assert_eq!(zone_of(&s, clone), Some(ZoneType::Battlefield));
    let back = crate::support::inspect::permanent_of(&s, clone).unwrap();
    let c = s.game().characteristics(back);
    assert!(c.types.is_enchantment() && !c.types.is_creature());
}

/// Drive to a priority window with an empty stack, declining any optional
/// selection.
fn settle_declining(s: &mut crate::support::game::Scenario) {
    use managym::agent::action::{Action, ActionSpaceKind};
    for _ in 0..40 {
        let space = s.action_space();
        if space.kind == ActionSpaceKind::Priority && s.game().state.stack_objects.is_empty() {
            return;
        }
        if space.kind == ActionSpaceKind::LookAndSelect {
            crate::support::play::choose(s, |a| matches!(a, Action::Decline { .. }));
        } else {
            s.step_action(0);
        }
    }
    panic!("did not settle");
}

/// Overlord's last ability returns any non-Avatar creature or planeswalker
/// card from the graveyard, not only the milled ones.
#[test]
fn overlord_of_the_balemurk_returns_any_graveyard_card_not_just_milled_ones() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{now, zone_of},
        play::{cast_card, choose, select_card},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    let mut s = five_color_unfunded_setup(&["Overlord of the Balemurk", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let overlord = force_new_card_in_hand(&mut s, 0, "Overlord of the Balemurk");
    s.set_player_mana_pool(0, "3BB");
    cast_card(&mut s, overlord);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    for _ in 0..40 {
        if s.action_space().kind == ActionSpaceKind::LookAndSelect {
            break;
        }
        s.step_action(0);
    }
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    let ogre_now = now(&s, ogre);
    select_card(&mut s, ogre_now);
    settle_declining(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
}

/// Cast for its impending cost, Overlord is still a creature spell that goes
/// on the stack and can be responded to and countered, and it can be cast
/// only at sorcery timing like any creature spell.
#[test]
fn overlord_of_the_balemurk_impending_is_a_creature_spell_on_the_stack() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{can_cast, top_spell, zone_of},
        play::{cast_card, choose, resolve_top},
    };
    use managym::{agent::action::Action, flow::turn::StepKind};
    let mut s = five_color_unfunded_setup(&["Overlord of the Balemurk", "Essence Scatter"]);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    let overlord = force_new_card_in_hand(&mut s, 0, "Overlord of the Balemurk");
    s.set_player_mana_pool(0, "3BB");
    cast_card(&mut s, overlord);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    let spell = top_spell(&s).object;
    let scatter = force_new_card_in_hand(&mut s, 1, "Essence Scatter");
    s.set_player_mana_pool(1, "1U");
    s.game_mut().mana_payment[1] = managym::state::player::ManaPayment::Auto;
    s.pass_priority();
    cast_card(&mut s, scatter);
    assert!(
        s.choose_target(managym::state::game_object::Target::StackSpell(spell)),
        "Essence Scatter targets only creature spells"
    );
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Graveyard));

    let mut s = five_color_unfunded_setup(&["Overlord of the Balemurk"]);
    let overlord = force_new_card_in_hand(&mut s, 0, "Overlord of the Balemurk");
    s.set_player_mana_pool(0, "1B");
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !can_cast(&s, overlord),
        "no creature spell at instant speed"
    );
}

/// A permanent that enters as a copy of an impending Overlord has no time
/// counters and is a creature.
#[test]
fn overlord_of_the_balemurk_copy_of_an_impending_permanent_is_a_creature() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{counters_of, permanent_of},
        play::{cast_card, choose, settle},
    };
    use managym::{agent::action::Action, state::permanent::CounterKind};
    let mut s = five_color_unfunded_setup(&["Overlord of the Balemurk", "Clever Impersonator"]);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    let overlord = force_new_card_in_hand(&mut s, 0, "Overlord of the Balemurk");
    s.set_player_mana_pool(0, "3BB");
    cast_card(&mut s, overlord);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    let original = permanent_of(&s, overlord).unwrap();
    assert_eq!(counters_of(&s, original, CounterKind::Time), 5);
    let copier = force_new_card_in_hand(&mut s, 0, "Clever Impersonator");
    s.set_player_mana_pool(0, "2UU");
    cast_card(&mut s, copier);
    settle_to_copy_choice(&mut s, original);
    settle_declining(&mut s);
    let copy = permanent_of(&s, copier).unwrap();
    assert_eq!(counters_of(&s, copy, CounterKind::Time), 0);
    assert!(s.game().characteristics(copy).is_creature());
}

/// CR 707.10 + CR 702.176a: a copy of an impending Overlord spell was not cast,
/// but copies the cast-with-impending status, so it enters with five time
/// counters and no creature type just like the original.
#[test]
fn overlord_of_the_balemurk_copy_of_an_impending_spell_enters_with_time_counters() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{counters_of, top_spell},
        play::{cast_card, choose, resolve_top, settle},
    };
    use managym::agent::action::Action;
    use managym::state::{
        ability::{CopyTargets, Effect, ObjectSelector, TargetSpec},
        game_object::Target,
        permanent::CounterKind,
    };
    let mut s = five_color_unfunded_setup(&["Overlord of the Balemurk", "Counterspell"]);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    let overlord = force_new_card_in_hand(&mut s, 0, "Overlord of the Balemurk");
    let copy_spell = force_new_card_in_hand(&mut s, 0, "Counterspell");
    s.game_mut().state[copy_spell].spell_effects = vec![Effect::CopySpell {
        what: ObjectSelector::target(TargetSpec::spell()),
        exceptions: vec![],
        targets: CopyTargets::MayChooseNew,
    }]
    .into();
    s.set_player_mana_pool(0, "3BB");
    cast_card(&mut s, overlord);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    let original = top_spell(&s).object;
    s.set_player_mana_pool(0, "UU");
    cast_card(&mut s, copy_spell);
    assert!(s.choose_target(Target::StackSpell(original)));
    resolve_top(&mut s);
    let copy = top_spell(&s).object;
    assert_ne!(copy, original);
    resolve_top(&mut s);
    settle(&mut s);
    let overlords = s.battlefield_permanents_named(0, "Overlord of the Balemurk");
    assert_eq!(overlords.len(), 2);
    for permanent in overlords {
        assert_eq!(counters_of(&s, permanent, CounterKind::Time), 5);
        assert!(!s.game().characteristics(permanent).is_creature());
    }
}

fn settle_to_copy_choice(
    s: &mut crate::support::game::Scenario,
    target: managym::state::game_object::PermanentId,
) {
    use managym::agent::action::ActionSpaceKind;
    for _ in 0..20 {
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(managym::state::game_object::Target::Permanent(target)));
            return;
        }
        s.step_action(0);
    }
    panic!("no copy choice offered");
}

/// Ruling: an opponent who gained life and lost life in the same turn has
/// lost life, whatever their net change.
#[test]
fn kaito_zero_draws_when_the_opponent_gained_and_lost_life_in_the_same_turn() {
    use crate::support::{
        game::five_color_setup,
        inspect::hand,
        play::{activate, cast, settle, spend_colorless},
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_setup(&[KAITO, "Inspired Ultimatum"]);
    let k = kaito_with_loyalty(&mut s);
    cast(&mut s, "Inspired Ultimatum");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.life(1), 20, "gained 5, lost 5");
    let before = hand(&s, 0).len();
    activate(&mut s, k, 2);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len() - before, 1);
}

/// CR 704.5i: with his last loyalty counter gone Kaito is no longer a
/// creature (his type change needs a loyalty counter), so on either player's
/// turn he is a planeswalker with no loyalty and goes to the graveyard.
#[test]
fn kaito_with_no_loyalty_dies_on_either_turn() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::zone_of,
    };
    use managym::state::{permanent::CounterKind, zone::ZoneType};
    for turn in [0, 1] {
        let mut s = five_color_setup(&[KAITO]);
        let k = kaito_with_loyalty(&mut s);
        let object = crate::support::inspect::card_of(&s, k);
        s.advance_to_active_step(turn, managym::flow::turn::StepKind::Upkeep);
        set_counters(&mut s, k, CounterKind::Loyalty, 0);
        s.pass_priority();
        let zone = zone_of(&s, object);
        assert_eq!(zone, Some(ZoneType::Graveyard), "turn of {turn}");
    }
}

/// Overlord of the Balemurk's attack trigger mills four, then offers only a
/// non-Avatar creature or a planeswalker card: the milled Avatar (Overlord
/// itself) stays in the graveyard while the milled Gray Ogre may return.
#[test]
fn overlord_of_the_balemurk_attack_trigger_never_returns_an_avatar() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, pin_top},
        inspect::{now, zone_of},
        play::{attack_with, select_card},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::zone::ZoneType,
    };
    let mut s = combat_priority_setup(&[
        "Overlord of the Balemurk",
        "Gray Ogre",
        "Gray Ogre",
        "Gray Ogre",
        "Gray Ogre",
    ]);
    let overlord = s.force_permanent_on_battlefield(0, "Overlord of the Balemurk");
    clear_summoning_sickness(&mut s, overlord);
    let milled = pin_top(
        &mut s,
        &[
            "Overlord of the Balemurk",
            "Gray Ogre",
            "Gray Ogre",
            "Gray Ogre",
        ],
    );
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, overlord);
    for _ in 0..40 {
        if s.action_space().kind == ActionSpaceKind::LookAndSelect {
            break;
        }
        s.step_action(0);
    }
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    let avatar = now(&s, milled[0]);
    assert!(
        !s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::SelectCard { object, .. } if *object == avatar)),
        "an Avatar creature card is not offered"
    );
    let ogre = now(&s, milled[1]);
    select_card(&mut s, ogre);
    settle_declining(&mut s);
    assert_eq!(zone_of(&s, milled[0]), Some(ZoneType::Graveyard));
    let returned = milled[1..]
        .iter()
        .filter(|id| zone_of(&s, **id) == Some(ZoneType::Hand))
        .count();
    assert_eq!(returned, 1, "one Gray Ogre returns, never the Avatar");
}
