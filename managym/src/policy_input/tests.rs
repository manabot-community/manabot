//! Read directed engine positions through the same policy input used by Env.
use super::*;
use crate::cards::content_pack::accesses_outside_game;
use crate::flow::decision::PaymentXKind;
use crate::state::card::TextSwap;
use crate::state::stack_object::AdditionalCostKind;
use crate::{
    agent::{action::Action, observation::Observation},
    cards::{
        content_pack::default_content_pack,
        tokens::{definition_tokens_unchecked, name_value, TokenKind},
    },
    flow::{
        cast_permission::{FaceDownViewer, PlayRoute},
        event::GameEvent,
        mana::{preview_action, PaymentPreviewState},
        proposed_event::{DiscardCause, EventBinding, EventCause},
        scenario::exile_card,
    },
    possible_worlds::{MaterializeError, MaterializeMode, PossibleWorldSpace},
    state::{
        ability::{Aggregate, DayNight, Effect, ObjectProperty, ObjectSelector, TargetSpec},
        card::{CardDefId, CardTypes, Keyword, Keywords, Restriction},
        effect::EffectDuration,
        game_object::{ObjectId, PermanentId},
        mana::{Mana, ManaCost},
        permanent::CounterKind,
        permission::{PlayDuration, PlayKeyword},
        player::{DecklistDisclosure, DecklistMode, GameSetup, ManaPayment, PlayerConfig},
    },
};
use std::collections::BTreeMap;

pub(crate) fn offers(input: &PolicyInput) -> impl Iterator<Item = &Edge> {
    input.edges.iter().filter(|edge| edge.offered.is_some())
}

pub(crate) fn answers<'a>(input: &'a PolicyInput, label: &str) -> impl Iterator<Item = &'a Edge> {
    let label = field(label);
    input.edges.iter().filter(move |edge| {
        edge.offered.is_none()
            && edge.kind == variant("Edge::Answers")
            && edge.label.map(AnswerLabel::word) == Some(label)
    })
}

fn ask_text(input: &PolicyInput) -> &[(u16, i32)] {
    let ask = &input.ask;
    &input.nodes[ask.holder].programs[ask.span.text][ask.span.start..ask.span.end]
}

fn admitted_input(game: &Game, card_frames: bool) -> PolicyInput {
    project_with_offer_limit(game, usize::MAX, card_frames)
        .unwrap()
        .admit()
        .unwrap()
}

pub(super) fn priority_fixture(names: &[&str]) -> Game {
    priority_fixture_with_decklists(names, DecklistMode::Closed)
}

fn priority_fixture_with_decklists(names: &[&str], decklists: DecklistMode) -> Game {
    let mut deck = BTreeMap::from([("Island".to_owned(), 40)]);
    for &name in names {
        *deck.entry(name.to_owned()).or_default() += 1;
    }
    let mut setup = GameSetup::from(vec![
        PlayerConfig::new("active", deck.clone()),
        PlayerConfig::new("opponent", deck),
    ]);
    setup.decklists = decklists;
    setup.mana_payment = [ManaPayment::Auto; 2];
    let mut game = Game::new(setup, 161, false);
    game.keep_opening_hands();
    while !game.can_cast_sorceries(PlayerId(0)) {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    game.scenario_clear_hand(PlayerId(0));
    game.scenario_clear_hand(PlayerId(1));
    game
}

fn step_offer(game: &mut Game, matches: impl Fn(&Action) -> bool) -> usize {
    let actions = &game.action_space().unwrap().actions;
    let slot = actions
        .iter()
        .position(matches)
        .unwrap_or_else(|| panic!("expected offer in {actions:?}"));
    game.step(slot).unwrap();
    slot
}

fn hand_card(game: &mut Game, player: PlayerId, name: &str) -> ObjectId {
    game.scenario_force_card_in_hand(player, name).unwrap();
    game.state
        .zones
        .zone_objects(ZoneType::Hand, player)
        .iter()
        .copied()
        .find(|&object| game.state[object].name == name)
        .unwrap()
}

fn gain_control_until_end_of_turn(game: &mut Game, controller: PlayerId, object: ObjectId) {
    use crate::{
        flow::decision::Frame,
        state::{ability::PlayerSelector, effect::EffectDuration},
    };
    let mut frame = Frame::new(
        controller,
        vec![Effect::GainControl {
            player: PlayerSelector::You,
            what: ObjectSelector::Selected,
            duration: EffectDuration::EndOfTurn,
        }],
    );
    frame.scope_mut().selected.push(object);
    game.run_execution(frame).unwrap();
}

#[test]
fn painters_servant_projects_current_colors_only_for_disclosed_cards() {
    let [a, b] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture(&["Gray Ogre", "Painter's Servant"]);
    let hands = [
        hand_card(&mut game, a, "Gray Ogre"),
        hand_card(&mut game, b, "Island"),
    ];
    let public_ogre = hand_card(&mut game, b, "Gray Ogre");
    let public_ogre = game.move_object(public_ogre, ZoneType::Graveyard);
    let check = |game: &mut Game, colors: [&[Color]; 2]| {
        let names = |colors: &[Color]| {
            (!colors.is_empty()).then(|| colors.iter().map(|color| format!("{color:?}")).collect())
        };
        let public = Observation::public(game);
        let ogre = public
            .opponent_cards
            .iter()
            .find(|c| c.id == game.state[public_ogre].id.0 as i32)
            .unwrap();
        assert_eq!(ogre.colors, names(colors[a.0]));
        for viewer in [a, b] {
            game.refresh_priority_actions(viewer);
            let hand = hands[viewer.0];
            let expected = colors[viewer.0];
            let obs = Observation::for_player(game, viewer);
            let own: Vec<_> = obs
                .agent_cards
                .iter()
                .filter(|c| c.zone == ZoneType::Hand)
                .collect();
            assert_eq!(own.len(), 1);
            assert_eq!(own[0].id, game.state[hand].id.0 as i32);
            assert_eq!(own[0].colors, names(expected));
            assert!(obs.opponent_cards.iter().all(|c| c.zone != ZoneType::Hand));

            let input = admitted_input(game, true);
            for (owned, definition, colors) in [
                (1, Some(game.state[hand].definition_id.0), expected),
                (0, None, &[][..]),
            ] {
                let mut nodes = input.nodes.iter().filter(|n| {
                    matches!(&n.data, NodeData::Object(row) if row.zone == ZoneType::Hand as i32 + 1 && row.viewer_owns == owned)
                });
                let node = nodes.next().unwrap();
                assert!(nodes.next().is_none());
                assert_eq!(node.definition, definition);
                let mut facts = node
                    .programs
                    .iter()
                    .filter(|p| p.first() == Some(&TextTerm::EffectiveColors.word()));
                let wanted = (!colors.is_empty())
                    .then(|| fact(TextTerm::EffectiveColors, program(&colors).unwrap()));
                assert_eq!(facts.next(), wanted.as_ref());
                assert!(facts.next().is_none());
            }
        }
    };

    check(&mut game, [&[], &[]]);
    let red = game
        .scenario_force_battlefield(a, "Painter's Servant", true)
        .unwrap();
    game.state.permanents[red].as_mut().unwrap().chosen =
        Some(ValueChoice::Color(Color::Red).into());
    check(&mut game, [&[], &[Color::Red]]);
    let blue = game
        .scenario_force_battlefield(b, "Painter's Servant", true)
        .unwrap();
    game.state.permanents[blue].as_mut().unwrap().chosen =
        Some(ValueChoice::Color(Color::Blue).into());
    let painted = &[Color::Blue, Color::Red];
    check(&mut game, [painted, painted]);
    let object = game.permanent_object(blue).unwrap();
    game.apply_continuous(
        None,
        b,
        [Affected::Object(object)],
        Modification::LoseAllAbilities,
        EffectDuration::EndOfTurn,
    );
    check(&mut game, [painted, painted]);
    game.move_object(object, ZoneType::Graveyard);
    check(&mut game, [&[], &[Color::Red]]);
    for color in [Color::White, Color::Black, Color::Green] {
        game.state.permanents[red].as_mut().unwrap().chosen =
            Some(ValueChoice::Color(color).into());
        let mut ogre_colors = [Color::Red, color];
        ogre_colors.sort_unstable();
        check(&mut game, [&ogre_colors, &[color]]);
    }
}

#[test]
fn input_and_text_show_reserved_returns_until_payment_completes() {
    use crate::{
        agent::continuation::kind,
        state::{
            ability::PaymentCost,
            card::{AdditionalCost, CardType, SacrificeCost},
            predicate::CardPredicate,
        },
    };

    let [payer, opponent] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture(&["Gray Ogre", "Mountain", "Forest"]);
    let spell = hand_card(&mut game, payer, "Gray Ogre");
    game.state[spell].additional_costs = vec![AdditionalCost::Pay(PaymentCost::ReturnToHand(
        SacrificeCost {
            count: 2,
            predicate: CardPredicate::card_type(CardType::Land),
            another: false,
            attached_to_source: false,
            distinct_names: false,
        },
    ))];
    let stolen = game
        .scenario_force_battlefield(opponent, "Mountain", true)
        .unwrap();
    let owned = game
        .scenario_force_battlefield(payer, "Forest", true)
        .unwrap();
    game.scenario_force_battlefield(payer, "Island", true)
        .unwrap();
    let [stolen, owned] = [stolen, owned].map(|id| game.permanent_object(id).unwrap());
    let [stolen_card, owned_card] = [stolen, owned].map(|id| game.state.card_of(id).unwrap());
    gain_control_until_end_of_turn(&mut game, payer, stolen);
    game.state
        .mana_pool_mut(payer)
        .add(&Mana::parse("2R"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |action| matches!(action, Action::CastSpell { object, .. } if *object == spell),
    );

    for (remaining, pick) in [(2, stolen), (1, owned)] {
        let input = project(&game).unwrap().admit().unwrap();
        assert!(ask_text(&input).contains(&AskTerm::ReturnToHand.word()));
        assert_eq!(input.ask.remaining, Some(remaining));
        let context = game.decision_context(payer).unwrap();
        assert!(context
            .instruction
            .contains(&format!("{remaining} still owed, including this one")));
        let frames = game.continuation_frames(payer);
        let announcement = frames
            .iter()
            .find(|frame| frame.kind == kind::ANNOUNCEMENT)
            .unwrap();
        let balance = (TokenKind::Text as u16, name_value("returns remaining"));
        assert!(announcement
            .effect_execution
            .windows(2)
            .any(|words| { words == [balance, (TokenKind::Integer as u16, remaining)] }));
        assert!(context
            .pending
            .contains(&format!("{remaining} still to return to hand.")));

        let returned: Vec<_> = answers(&input, "returned").collect();
        if remaining == 2 {
            assert!(returned.is_empty());
            assert!(context.paid.is_empty());
        } else {
            let [edge] = returned[..] else {
                panic!("expected one reserved return")
            };
            assert_eq!(edge.source, input.ask.holder);
            assert_eq!(
                input.nodes[edge.target].definition,
                Some(game.state[stolen].definition_id.0)
            );
            assert!(!game.action_space().unwrap().actions.iter().any(|action| {
                matches!(action, Action::SelectCard { object, .. } if *object == stolen)
            }));
            let phrase = "Mountain, returned to its owner's hand when the payment completes";
            assert!(context.pending.iter().any(|line| line.contains(phrase)));
            assert_eq!(context.paid.len(), 1);
            assert_eq!(context.paid[0].phrase, phrase);
        }
        for permanent in [stolen, owned] {
            assert_eq!(
                game.state.zones.zone_of(permanent),
                Some(ZoneType::Battlefield)
            );
        }
        step_offer(
            &mut game,
            |action| matches!(action, Action::SelectCard { object, .. } if *object == pick),
        );
    }

    let input = project(&game).unwrap().admit().unwrap();
    assert!(!game.state.stack_objects.is_empty());
    assert!(game.pending_choice.is_none());
    assert_eq!(input.ask.remaining, None);
    assert_eq!(answers(&input, "returned").count(), 0);
    for (owner, card) in [(opponent, stolen_card), (payer, owned_card)] {
        assert!(game
            .state
            .zones
            .zone_objects(ZoneType::Hand, owner)
            .contains(game.state.object_of(card)));
    }
}

#[test]
fn cast_from_objects_projects_each_live_zone() {
    use crate::{
        agent::continuation::kind,
        flow::decision::Frame,
        state::ability::{CastFrom, CastWindow},
    };

    let player = PlayerId(0);
    for (exile, graveyard) in [(true, false), (false, true), (true, true)] {
        let mut game = priority_fixture(&["Gray Ogre", "Lightning Bolt", "Giant Growth"]);
        let ogre = hand_card(&mut game, player, "Gray Ogre");
        let bolt = hand_card(&mut game, player, "Lightning Bolt");
        let growth = hand_card(&mut game, player, "Giant Growth");
        let mut frame = Frame::new(
            player,
            vec![Effect::MayCast(Box::new(
                CastWindow::new(CastFrom::Objects(ObjectSelector::Selected)).free(),
            ))],
        );
        let departed = game.move_object(growth, ZoneType::Exile);
        game.move_object(departed, ZoneType::Hand);
        frame.scope_mut().selected.push(departed);
        if exile {
            frame
                .scope_mut()
                .selected
                .push(game.move_object(ogre, ZoneType::Exile));
        }
        if graveyard {
            frame
                .scope_mut()
                .selected
                .push(game.move_object(bolt, ZoneType::Graveyard));
        }
        game.run_execution(frame).unwrap();
        game.publish_action_space(game.suspended_decision_action_space().unwrap());

        let input = project(&game).unwrap().admit().unwrap();
        let frames = game.build_continuation_frames(player, true);
        let decision = frames
            .iter()
            .find(|frame| frame.kind == kind::OBLIGATION)
            .unwrap();
        let description = decision.effect_execution_description.as_deref().unwrap();
        for (zone, name, expected) in [
            (ZoneType::Exile, "cast from exile", exile),
            (ZoneType::Graveyard, "cast from graveyard", graveyard),
        ] {
            let zone = program(&zone).unwrap();
            assert_eq!(
                ask_text(&input)
                    .windows(zone.len())
                    .any(|part| part == zone),
                expected
            );
            let token = (TokenKind::Text as u16, name_value(name));
            let references = decision
                .effect_execution
                .iter()
                .filter(|word| **word == token)
                .count();
            assert_eq!(references, usize::from(expected));
            assert_eq!(description.contains(name), expected);
        }
    }
}

/// "If you do" instructions of a resolution cast window ride the cast offer
/// (CR 608.2g), not the decline offer, under both card-frame layouts.
#[test]
fn cast_window_after_cast_projects_onto_the_cast_offer_only() {
    use crate::{
        flow::decision::Frame,
        state::ability::{CastFrom, CastWindow, PlayerSelector},
    };

    let player = PlayerId(0);
    let literals = |after_cast: Vec<Effect>, card_frames: bool| {
        let mut game = priority_fixture(&["Lightning Bolt"]);
        let bolt = hand_card(&mut game, player, "Lightning Bolt");
        let mut frame = Frame::new(
            player,
            vec![Effect::MayCast(Box::new(CastWindow {
                after_cast,
                ..CastWindow::new(CastFrom::Objects(ObjectSelector::Selected)).free()
            }))],
        );
        frame
            .scope_mut()
            .selected
            .push(game.move_object(bolt, ZoneType::Exile));
        game.run_execution(frame).unwrap();
        game.publish_action_space(game.suspended_decision_action_space().unwrap());
        let input = project_with_offer_limit(&game, usize::MAX, card_frames)
            .unwrap()
            .admit()
            .unwrap();
        let actions = &game.action_space().unwrap().actions;
        let literal = |want: fn(&Action) -> bool| {
            offers(&input)
                .find(|edge| want(&actions[edge.offered.unwrap()]))
                .unwrap()
                .literal
                .clone()
        };
        (
            literal(|a| matches!(a, Action::SelectCard { .. } | Action::CastSpell { .. })),
            literal(|a| matches!(a, Action::Decline { .. })),
        )
    };
    let lose_two = || {
        vec![Effect::LoseLife {
            player: PlayerSelector::You,
            amount: 2.into(),
        }]
    };
    for card_frames in [false, true] {
        let (plain_cast, plain_decline) = literals(Vec::new(), card_frames);
        let (cast, decline) = literals(lose_two(), card_frames);
        assert_ne!(cast, plain_cast, "frames={card_frames}");
        assert_eq!(decline, plain_decline, "frames={card_frames}");
    }
}

#[test]
fn baleful_mastery_exposes_the_chosen_cost_to_both_viewers() {
    let mut root = priority_fixture(&["Baleful Mastery", "Gray Ogre"]);
    root.scenario_force_battlefield(PlayerId(1), "Gray Ogre", true)
        .unwrap();
    hand_card(&mut root, PlayerId(0), "Baleful Mastery");
    *root.state.mana_pool_mut(PlayerId(0)) = Mana::parse("3B").into();
    root.scenario_refresh_priority().unwrap();
    step_offer(&mut root, |a| matches!(a, Action::CastSpell { .. }));
    let marker = fact(
        TextTerm::CastWith,
        program(&PlayKeyword::AlternativeCost).unwrap(),
    );
    for alternative in [false, true] {
        let mut game = root.clone();
        step_offer(&mut game, |a| {
            matches!(
                (alternative, a),
                (true, Action::PayCost { .. }) | (false, Action::Decline { .. })
            )
        });
        step_offer(&mut game, |a| matches!(a, Action::ChooseTarget { .. }));
        check_views(&game, |input| {
            let json = Observation::for_player(&game, input.viewer).to_json();
            let view: serde_json::Value = serde_json::from_str(&json).unwrap();
            assert_eq!(
                view["stack_objects"][0].get("cast_with"),
                alternative.then_some(&serde_json::json!("AlternativeCost"))
            );
            let spell = input
                .nodes
                .iter()
                .find(|node| {
                    matches!(&node.data,
                        NodeData::Object(data) if data.zone == ZoneType::Stack as i32 + 1
                    )
                })
                .unwrap();
            assert_eq!(spell.programs.contains(&marker), alternative);
        });
    }
}

fn flashback_fixture(card: &str, mana: &str, iroh: bool) -> (Game, ObjectId) {
    let player = PlayerId(0);
    let mut game = priority_fixture(&[card, "Iroh, Grand Lotus", "Forest"]);
    if iroh {
        game.scenario_force_battlefield(player, "Iroh, Grand Lotus", true)
            .unwrap();
    }
    if card == "Rockalanche" {
        game.scenario_force_battlefield(player, "Forest", false)
            .unwrap();
        game.scenario_force_battlefield(player, "Island", false)
            .unwrap();
    }
    let object = hand_card(&mut game, player, card);
    let object = game.move_object(object, ZoneType::Graveyard);
    game.state.players[player.0]
        .mana_pool
        .add(&Mana::parse(mana), None);
    game.scenario_refresh_priority().unwrap();
    (game, object)
}

#[test]
fn a_harmonize_offer_sits_beside_flashback_and_its_tap_has_a_payer() {
    // Iroh grants flashback; the printed harmonize keeps its own name.
    let (mut game, object) = flashback_fixture("Channeled Dragonfire", "7RR", true);
    let input = project(&game).unwrap().admit().unwrap();
    let actions = &game.action_space().unwrap().actions;
    let harmonize = program(&PlayKeyword::Harmonize).unwrap();
    let (named, other): (Vec<_>, Vec<_>) = offers(&input)
        .filter(|offer| {
            matches!(
                actions[offer.offered.unwrap()],
                Action::CastSpell { object: card, .. } if card == object
            )
        })
        .partition(|offer| {
            offer
                .literal
                .windows(harmonize.len())
                .any(|window| window == harmonize)
        });
    let ([offer], [flashback]) = (&named[..], &other[..]) else {
        panic!("expected one harmonize and one flashback offer")
    };
    assert!(!offer.literal.contains(&TextTerm::PrintedFlashback.word()));
    assert!(flashback
        .literal
        .contains(&TextTerm::GrantedFlashback.word()));
    game.step(offer.offered.unwrap()).unwrap();
    assert!(matches!(
        game.pending_choice,
        Some(PendingChoice::HarmonizeTap { .. })
    ));
    // Nothing is paid yet, and the spell on the stack is already harmonize.
    let observed = crate::agent::observation::Observation::new(&game, &[]);
    let [spell] = &observed.stack_objects[..] else {
        panic!("expected the announced spell")
    };
    assert_eq!(spell.cast_with.as_deref(), Some("Harmonize"));
    assert!(!spell.flashback);
    let input = project(&game).unwrap().admit().unwrap();
    assert!(input
        .nodes
        .iter()
        .any(|node| matches!(&node.data, NodeData::Player(player) if player.payer != 0)));
}

fn flashback_nodes(input: &PolicyInput) -> impl Iterator<Item = &Node> {
    let exile = program(&LeaveStack::Exile).unwrap();
    input
        .nodes
        .iter()
        .filter(move |node| node.programs.contains(&exile))
}

fn miracle_bolt(printed: bool) -> (Game, ObjectId) {
    let player = PlayerId(0);
    let mut names = vec!["Lorehold, the Historian"];
    names.extend(["Lightning Bolt"; 20]);
    let mut game = priority_fixture(&names);
    game.scenario_force_battlefield(player, "Lorehold, the Historian", true)
        .unwrap();
    let second = hand_card(&mut game, player, "Lightning Bolt");
    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("R"), None);
    let bolt = (game
        .state
        .zones
        .zone_objects(ZoneType::Library, player)
        .iter())
    .copied()
    .find(|&object| game.state[object].name == "Lightning Bolt")
    .unwrap();
    game.state
        .zones
        .reposition(ZoneType::Library, player, bolt, usize::MAX);
    if printed {
        game.state[bolt]
            .statics
            .push(StaticAbility::Miracle(ManaCost::parse("{1}{B}")));
    }
    game.state.turn.history[player.0].cards_drawn = 0;
    game.draw_cards(player, 1);
    game.publish_action_space(game.suspended_decision_action_space().unwrap());

    (game, second)
}

#[test]
fn miracle_printed_then_granted_names_each_price_and_pins_only_the_reveal() {
    let (game, second) = miracle_bolt(true);
    let definition = game.state[second].definition_id.catalog_id().unwrap().0;
    let check_prompt = |game: &Game, cost: &str, public: bool| {
        let price = program(&ManaCost::parse(cost)).unwrap();
        for frames in [false, true] {
            let input = admitted_input(game, frames);
            let ask = ask_text(&input);
            assert!(ask.contains(&AskTerm::Miracle.word()));
            assert!(ask.windows(price.len()).any(|part| part == price));
            let waiting = project_for_player(game, PlayerId(1), 64, frames)
                .unwrap()
                .admit()
                .unwrap();
            assert_eq!(offers(&waiting).count(), 0);
            assert_eq!(
                zone_definitions(&waiting, ZoneType::Hand).contains(&definition),
                public
            );
        }
    };

    check_prompt(&game, "{1}{B}", false);
    for reveal in [false, true] {
        let mut game = game.clone();
        step_offer(&mut game, |action| {
            matches!(
                (reveal, action),
                (true, Action::PayCost { .. }) | (false, Action::Decline { .. })
            )
        });
        check_prompt(&game, "{2}", reveal);
        let pinned = game.pending_public_objects();
        assert!(!pinned.contains(&second));
        assert_eq!(
            pinned
                .iter()
                .filter(|&&id| game.state.zones.zone_of(id) == Some(ZoneType::Hand))
                .count(),
            usize::from(reveal)
        );
    }
}

/// CR 702.94a: the ask is about the miracle cost, and accepting is not a payment.
#[test]
fn miracle_reveals_only_the_drawn_copy_until_it_leaves_hand() {
    let (mut game, second) = miracle_bolt(false);
    let input = project(&game).unwrap().admit().unwrap();
    let ask = ask_text(&input);
    assert!(ask.contains(&AskTerm::Miracle.word()));
    assert!(!ask.contains(&AskTerm::MayPay.word()));
    let paid = TextTerm::PayCost.word();
    assert!(offers(&input).all(|offer| !offer.literal.contains(&paid)));

    step_offer(&mut game, |a| matches!(a, Action::PayCost { .. }));
    let revealed = game
        .state
        .stack_objects
        .last()
        .unwrap()
        .source_object()
        .unwrap();
    let viewer = PlayerId(1);
    for (object, still_revealed) in [(second, true), (revealed, false)] {
        let mut branch = game.clone();
        step_offer(
            &mut branch,
            |a| matches!(a, Action::CastSpell { object: cast, .. } if *cast == object),
        );
        step_offer(&mut branch, |a| {
            matches!(
                a,
                Action::ChooseTarget {
                    target: Target::Player(_),
                    ..
                }
            )
        });
        assert!(branch
            .view(viewer)
            .unwrap()
            .known_hand(PlayerId(0))
            .is_empty());
        let input = project_for_player(&branch, viewer, 64, false)
            .unwrap()
            .admit()
            .unwrap();
        let source_in_hand = input.edges.iter().any(|edge| {
            edge.kind == variant("Edge::Source") && matches!(&input.nodes[edge.target].data, NodeData::Object(card) if card.zone == ZoneType::Hand as i32 + 1)
        });
        assert_eq!(source_in_hand, still_revealed);
        assert_eq!(
            branch.known_decklist(viewer).unwrap().known_main["Lightning Bolt"],
            if still_revealed { 2 } else { 1 }
        );
    }
}

#[test]
fn input_distinguishes_equal_price_warp_and_normal_casts() {
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Gray Ogre", "Tannuk, Steadfast Second"]);
    game.scenario_force_battlefield(player, "Tannuk, Steadfast Second", true)
        .unwrap();
    let ogre = hand_card(&mut game, player, "Gray Ogre");
    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("2R"), None);
    game.scenario_refresh_priority().unwrap();

    let warp = program(&crate::state::permission::PlayKeyword::Warp).unwrap();
    let input = project(&game).unwrap().admit().unwrap();
    let actions = &game.action_space().unwrap().actions;
    let casts: Vec<_> = offers(&input)
        .filter(|offer| matches!(actions[offer.offered.unwrap()], Action::CastSpell { object, .. } if object == ogre))
        .collect();
    let [normal, warped] = casts[..] else {
        panic!("expected normal and Warp offers");
    };
    assert_eq!(normal.target, warped.target);
    assert!(!normal.literal.windows(warp.len()).any(|part| part == warp));
    let mut price = program(&ManaCost::parse("{2}{R}")).unwrap();
    price.extend(warp);
    assert!(warped
        .literal
        .ends_with(&literal(Some(TextTerm::PayCost.word()), price)));
    for (offer, expected) in [(normal, false), (warped, true)] {
        let mut branch = game.clone();
        branch.step(offer.offered.unwrap()).unwrap();
        let Some(StackObject::Spell(spell)) = branch.state.stack_objects.last() else {
            panic!("expected announced Ogre");
        };
        assert_eq!(spell.spent.total(), 3);
        assert_eq!(
            spell
                .spent
                .was_cast_with(crate::state::permission::PlayKeyword::Warp),
            expected
        );
    }
}

fn permission_for(player_id: i32) -> CastPermissionData {
    serde_json::from_value(serde_json::json!({ "player_id": player_id })).unwrap()
}

fn check_grantee(input: &PolicyInput, edge: &Edge, is_viewer: bool, terms: &Program) {
    assert!(matches!(&input.nodes[edge.target].data,
        NodeData::Player(p) if p.is_viewer == i32::from(is_viewer)));
    let span = edge.span.as_ref().unwrap();
    let program = &input.nodes[edge.source].programs[span.text];
    assert_eq!(&program[span.start..span.end], terms);
}

// CR 406.3. A look permission survives independently of a play grant.
fn check_private_exile(game: &Game, object: ObjectId, expected: Option<CastPermissionData>) {
    let terms = expected
        .as_ref()
        .map(|grant| grant_program(grant, grant.player_id).unwrap());
    let definition = game.state[object].definition_id.catalog_id().unwrap().0;
    for viewer in [PlayerId(0), PlayerId(1)] {
        let visible = viewer == PlayerId(0);
        let view = Observation::for_player(game, viewer);
        let mut cards = view
            .agent_cards
            .iter()
            .chain(&view.opponent_cards)
            .filter(|card| card.zone == ZoneType::Exile);
        if visible {
            let card = cards.next().unwrap();
            assert_eq!(card.name, game.state[object].name);
            assert!(card.face_down);
            assert_eq!(card.cast_permissions, expected.as_slice());
        }
        assert!(cards.next().is_none());
        for frames in [false, true] {
            let input = project_for_player(game, viewer, 64, frames)
                .unwrap()
                .admit()
                .unwrap();
            let mut exile = input.nodes.iter().enumerate().filter(|(_, node)|
                matches!(&node.data, NodeData::Object(data) if data.zone == ZoneType::Exile as i32 + 1));
            let (index, node) = exile.next().unwrap();
            assert!(exile.next().is_none());
            assert_eq!(node.definition, visible.then_some(definition));
            assert!(
                matches!(&node.data, NodeData::Object(data) if data.face_down == i32::from(visible))
            );
            let mut edges = answers(&input, "grantee");
            if let Some(expected) = terms.as_ref().filter(|_| visible) {
                let edge = edges.next().unwrap();
                assert_eq!(edge.source, index);
                check_grantee(&input, edge, true, expected);
            } else {
                assert!(node.programs.is_empty());
            }
            assert!(edges.next().is_none());
            if !visible {
                // The opponent's own deck pool can contain the same printing.
                for other in &input.nodes {
                    if other.definition == Some(definition) {
                        assert!(
                            matches!(&other.data, NodeData::Object(data) if data.zone == nodes::POOL_ZONE)
                        );
                    }
                    if let Some(expected) = &terms {
                        assert!(!other.programs.contains(expected));
                    }
                }
            }
        }
    }
}

#[test]
fn play_grant_foretold_card_and_grant_are_private_to_the_owner() {
    let mut game = priority_fixture(&["Sozin's Comet"]);
    let player = PlayerId(0);
    let comet = hand_card(&mut game, player, "Sozin's Comet");
    let before = game.known_decklist(PlayerId(1)).unwrap();
    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("2"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |action| matches!(action, Action::Foretell { object, .. } if *object == comet),
    );
    let exiled = *game
        .state
        .zones
        .zone_objects(ZoneType::Exile, player)
        .iter()
        .next()
        .unwrap();
    let grant = CastPermissionData {
        cost: game.state[exiled].foretell().cloned(),
        after_turn: Some(game.state.turn.turn_number),
        foretold: true,
        ..permission_for(game.state.players[player.0].id.0 as i32)
    };
    check_private_exile(&game, exiled, Some(grant));
    assert_eq!(
        game.known_decklist(PlayerId(1)).unwrap().known_main,
        before.known_main
    );
}

#[test]
fn play_grant_face_down_adventure_only_ends_when_its_source_leaves() {
    use crate::state::permission::{PlayFace, PlayTerms};
    let owner = PlayerId(0);
    let mut game = priority_fixture(&["Mosswood Dreadknight", "Hill Giant"]);
    let source = game
        .scenario_force_battlefield(owner, "Hill Giant", true)
        .unwrap();
    let source_id = game.permanent_event_ref(source).unwrap().entity.0 as i32;
    let source = game.permanent_object(source).unwrap();
    let knight = hand_card(&mut game, owner, "Mosswood Dreadknight");
    let before = game.known_decklist(PlayerId(1)).unwrap();
    let exiled = exile_card(&mut game, knight, true);
    game.let_look_at_face_down(
        exiled,
        FaceDownViewer::Player(owner),
        None,
        Default::default(),
    );
    // Construct a source-linked CR 716.3a permission independently of the death trigger.
    let mut grant = PlayGrant::new(
        exiled,
        owner,
        PlayDuration::WhileSourceOnBattlefield,
        PlayTerms {
            face: PlayFace::AdventureOnly,
            ..Default::default()
        },
    );
    grant.source = Some(source);
    game.state.cast_permissions.grant(grant);
    game.refresh_priority_actions(owner);
    let expected = CastPermissionData {
        cost: Some(ManaCost::parse("{1}{B}")),
        source_permanent_id: Some(source_id),
        follows_source_controller: true,
        face_down: true,
        adventure_only: true,
        ..permission_for(game.state.players[owner.0].id.0 as i32)
    };
    check_private_exile(&game, exiled, Some(expected));
    assert_eq!(
        game.known_decklist(PlayerId(1)).unwrap().known_main,
        before.known_main
    );
    game.move_object(source, ZoneType::Graveyard);
    game.refresh_priority_actions(owner);
    check_private_exile(&game, exiled, None);
}

/// Sentinel of Lost Lore targets only face-up exiled Adventure cards: a
/// face-down one has no characteristics (CR 708.2), so mode 1 is not offered.
#[test]
fn sentinel_of_lost_lore_offers_the_adventure_mode_only_for_face_up_exile() {
    use crate::agent::action::ActionSpaceKind;
    use crate::flow::proposed_event::ZoneEntry;
    for face_down in [false, true] {
        let owner = PlayerId(0);
        let mut game = priority_fixture(&["Sentinel of Lost Lore", "Mosswood Dreadknight"]);
        let knight = hand_card(&mut game, owner, "Mosswood Dreadknight");
        let appearance = game.latest_appearance(knight).unwrap();
        let _ = game
            .move_object_with_entry(
                appearance,
                ZoneType::Exile,
                ZoneEntry {
                    face_down,
                    ..Default::default()
                },
            )
            .unwrap();
        let sentinel = hand_card(&mut game, owner, "Sentinel of Lost Lore");
        game.move_object(sentinel, ZoneType::Battlefield);
        game.scenario_refresh_priority().unwrap();
        for _ in 0..4 {
            if game.action_space().unwrap().kind == ActionSpaceKind::Modal {
                break;
            }
            step_offer(&mut game, pass_priority);
        }
        assert_eq!(game.action_space().unwrap().kind, ActionSpaceKind::Modal);
        let offered_first = game
            .action_space()
            .unwrap()
            .actions
            .iter()
            .any(|a| matches!(a, Action::ChooseMode { mode: 0, .. }));
        assert_eq!(offered_first, !face_down, "face_down = {face_down}");
    }
}

#[test]
fn flameshape_projects_conditional_land_grants_only_for_the_controller() {
    use crate::state::card::SpellProfile;

    let mut game = priority_fixture(&["Gandalf, Goblins' Bane"]);
    let owner = PlayerId(0);
    let gandalf = hand_card(&mut game, owner, "Gandalf, Goblins' Bane");
    game.state
        .mana_pool_mut(owner)
        .add(&Mana::parse("RRRRR"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, profile: SpellProfile::Adventure, .. } if *object == gandalf),
    );
    for _ in 0..2 {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    // Gandalf is the Wizard that permits looking at the two Islands.
    step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
    for _ in 0..2 {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    for card_frames in [false, true] {
        for viewer in [owner, PlayerId(1)] {
            let input = project_for_player(&game, viewer, 64, card_frames)
                .unwrap()
                .admit()
                .unwrap();
            let grants = answers(&input, "grantee").count();
            assert_eq!(grants, if viewer == owner { 2 } else { 0 });
            let terms = input
                .nodes
                .iter()
                .flat_map(|node| &node.programs)
                .filter(|program| {
                    ["face_down", "condition", "play_lands"]
                        .iter()
                        .all(|key| program.contains(&field(key)))
                });
            assert_eq!(terms.count(), grants);
        }
    }
}

fn pass_to_target(game: &mut Game) {
    for _ in 0..8 {
        if matches!(
            game.action_space().unwrap().actions.first(),
            Some(Action::ChooseTarget { .. })
        ) {
            return;
        }
        step_offer(game, pass_priority);
    }
    panic!("expected target choice");
}

#[test]
fn soul_partition_projects_cost_increase_of_the_owners_exile_permission() {
    let (owner, foe) = (PlayerId(0), PlayerId(1));
    let mut game = priority_fixture(&["Soul Partition", "Gray Ogre"]);
    game.scenario_force_battlefield(foe, "Gray Ogre", true)
        .unwrap();
    hand_card(&mut game, owner, "Soul Partition");
    game.state
        .mana_pool_mut(owner)
        .add(&Mana::parse("1W"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
    pass_to_target(&mut game);
    step_offer(&mut game, |a| matches!(a, Action::ChooseTarget { .. }));
    for _ in 0..4 {
        step_offer(&mut game, pass_priority);
    }
    for card_frames in [false, true] {
        for viewer in [owner, foe] {
            let input = project_for_player(&game, viewer, 64, card_frames)
                .unwrap()
                .admit()
                .unwrap();
            let taxed = input
                .nodes
                .iter()
                .flat_map(|node| &node.programs)
                .any(|program| program.contains(&field("cost_increase")));
            assert!(taxed, "viewer {viewer:?}, card_frames {card_frames}");
        }
    }
}

/// CR 614.12, 616.1a: Recommission's "if it's a creature" counter is still
/// pending while the returned Phantasmal Image chooses what to copy, so every
/// consumer projection names it.
#[test]
fn recommission_conditional_counter_projects_while_the_copy_choice_waits() {
    let owner = PlayerId(0);
    let mut game = priority_fixture(&["Recommission", "Phantasmal Image", "Gray Ogre"]);
    game.scenario_force_battlefield(PlayerId(1), "Gray Ogre", true)
        .unwrap();
    let image = hand_card(&mut game, owner, "Phantasmal Image");
    game.move_object(image, ZoneType::Graveyard);
    hand_card(&mut game, owner, "Recommission");
    game.state
        .mana_pool_mut(owner)
        .add(&Mana::parse("1W"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
    pass_to_target(&mut game);
    step_offer(&mut game, |a| matches!(a, Action::ChooseTarget { .. }));
    pass_to_target(&mut game);
    let kind = program(&(
        crate::state::predicate::CardPredicate::card_type(crate::state::card::CardType::Creature),
        CounterKind::PlusOnePlusOne,
        1i32,
    ))
    .unwrap();
    for card_frames in [false, true] {
        for viewer in [owner, PlayerId(1)] {
            let input = project_for_player(&game, viewer, 64, card_frames)
                .unwrap()
                .admit()
                .unwrap();
            let carries = input.nodes.iter().any(|node| {
                node.programs
                    .iter()
                    .any(|p| p.windows(kind.len()).any(|w| w == kind))
            });
            // Suspended decision frames are acting-seat-only.
            assert_eq!(
                carries,
                viewer == owner,
                "viewer {viewer:?}, frames {card_frames}"
            );
        }
    }
    let frames = game.build_continuation_frames(owner, true);
    let field_name = "entry conditional counters";
    assert!(
        frames.iter().any(|frame| frame
            .effect_execution_description
            .as_deref()
            .is_some_and(|d| d.contains(field_name))),
        "{frames:#?}"
    );
}

#[test]
fn over_the_top_copy_choice_projects_only_revealed_cards_under_both_layouts() {
    let owner = PlayerId(0);
    let mut game = priority_fixture(&[
        "Over the Top",
        "Clone",
        "Hill Giant",
        "Gray Ogre",
        "Gray Ogre",
        "Goblin Firebomb",
    ]);
    for _ in 0..2 {
        game.scenario_force_battlefield(owner, "Gray Ogre", true)
            .unwrap();
    }
    let top: Vec<ObjectId> = ["Clone", "Hill Giant", "Goblin Firebomb"]
        .iter()
        .map(|name| {
            game.state
                .zones
                .zone_objects(ZoneType::Library, owner)
                .iter()
                .copied()
                .find(|id| game.state[*id].name == *name)
                .unwrap()
        })
        .collect();
    for object in top.iter().rev() {
        let appearance = game.latest_appearance(*object).unwrap();
        game.reposition_library_object(owner, appearance, usize::MAX);
    }
    hand_card(&mut game, owner, "Over the Top");
    game.state
        .mana_pool_mut(owner)
        .add(&Mana::parse("5RR"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
    pass_to_target(&mut game);
    // The reveal is public: the revealed cards project as the owner's library
    // objects for both viewers under both layouts; the unrevealed third card
    // neither projects as a library object nor leaks into a known decklist.
    let def = |i: usize| game.state[top[i]].definition_id.0;
    let (clone, giant, firebomb) = (def(0), def(1), def(2));
    for card_frames in [false, true] {
        for viewer in [owner, PlayerId(1)] {
            let input = project_for_player(&game, viewer, 64, card_frames)
                .unwrap()
                .admit()
                .unwrap();
            let library = |definition: u32| {
                input
                    .nodes
                    .iter()
                    .filter(|n| {
                        n.definition == Some(definition)
                            && matches!(&n.data, NodeData::Object(o)
                                if o.zone == ZoneType::Library as i32 + 1
                                    && o.viewer_owns == i32::from(viewer == owner))
                    })
                    .count()
            };
            let ctx = format!("viewer {viewer:?}, frames {card_frames}");
            assert_eq!(library(clone), 1, "Clone revealed: {ctx}");
            assert_eq!(library(giant), 1, "Hill Giant revealed: {ctx}");
            assert_eq!(library(firebomb), 0, "Firebomb stays hidden: {ctx}");
        }
    }
}

#[test]
fn input_offers_warp_exile_recast_only_on_a_later_turn() {
    use crate::state::permission::PlayKeyword;

    let player = PlayerId(0);
    let mut game = priority_fixture(&["Bygone Colossus", "High Fae Trickster"]);
    game.scenario_force_battlefield(player, "High Fae Trickster", true)
        .unwrap();
    let card = hand_card(&mut game, player, "Bygone Colossus");
    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("3"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == card),
    );
    let first_turn = game.state.turn.turn_number;
    let pass = |a: &Action| {
        matches!(
            a,
            Action::PassPriority { .. } | Action::DeclareAttacker { attack: None, .. }
        )
    };
    let exiled = (0..64)
        .find_map(|_| {
            let exile = game.state.zones.zone_objects(ZoneType::Exile, player);
            if let Some(&object) = exile.iter().next() {
                return Some(object);
            }
            step_offer(&mut game, pass);
            None
        })
        .expect("Warp exiles Colossus on the first end step");
    assert_eq!(game.state.turn.turn_number, first_turn);
    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("9"), None);
    assert_eq!(game.action_space().unwrap().player, Some(player));
    game.scenario_refresh_priority().unwrap();
    let input = project(&game).unwrap().admit().unwrap();
    let obs = Observation::for_player(&game, player);
    let grant = obs
        .agent_cards
        .iter()
        .chain(&obs.opponent_cards)
        .find_map(|row| row.cast_permissions.first())
        .unwrap();
    assert_eq!(grant.after_turn, Some(first_turn));
    let terms = grant_program(grant, obs.agent.id).unwrap();
    assert!(input
        .nodes
        .iter()
        .any(|node| node.programs.contains(&terms)));
    let cast =
        |action: &Action| matches!(action, Action::CastSpell { object, .. } if *object == exiled);
    assert!(!offers(&input)
        .any(|offer| cast(&game.action_space().unwrap().actions[offer.offered.unwrap()])));

    for _ in 0..64 {
        if game.state.turn.turn_number > first_turn && game.can_cast_sorceries(player) {
            break;
        }
        step_offer(&mut game, pass);
    }
    assert!(game.can_cast_sorceries(player));
    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("9"), None);
    game.scenario_refresh_priority().unwrap();
    let input = project(&game).unwrap().admit().unwrap();
    let matching: Vec<_> = offers(&input)
        .filter(|offer| cast(&game.action_space().unwrap().actions[offer.offered.unwrap()]))
        .collect();
    let [offer] = matching[..] else {
        panic!("expected exactly one later policy input offer for the exiled Colossus");
    };
    let warp = program(&PlayKeyword::Warp).unwrap();
    assert!(!offer.literal.windows(warp.len()).any(|part| part == warp));
    let price = literal(
        Some(TextTerm::PayCost.word()),
        program(&ManaCost::parse("{9}")).unwrap(),
    );
    assert!(offer.literal.ends_with(&price));
    game.step(offer.offered.unwrap()).unwrap();
    let Some(StackObject::Spell(spell)) = game.state.stack_objects.last() else {
        panic!("expected announced Colossus");
    };
    assert_eq!(spell.spent.total(), 9);
    assert!(!spell.spent.was_cast_with(PlayKeyword::Warp));
}

#[test]
fn input_prices_both_flashback_routes_and_shows_the_stack_exit() {
    let (game, object) = flashback_fixture("Fire Nation Attacks", "8R", true);
    let input = project(&game).unwrap().admit().unwrap();
    let actions = &game.action_space().unwrap().actions;
    let casts: Vec<_> = offers(&input)
        .filter(|offer| {
            matches!(actions[offer.offered.unwrap()],
            Action::CastSpell { object: card, .. } if card == object)
        })
        .collect();
    assert_eq!(casts.len(), 2);
    assert_eq!(casts[0].target, casts[1].target);
    for offer in casts {
        let slot = offer.offered.unwrap();
        let (mana, left, role) = match game.resolved_play_route(&actions[slot]).unwrap() {
            PlayRoute::SelfCard(_) => ("{8}{R}", 0, TextTerm::PrintedFlashback),
            PlayRoute::Static { .. } => ("{4}{R}", 4, TextTerm::GrantedFlashback),
            route => panic!("unexpected route {route:?}"),
        };
        let mut price = program(&ManaCost::parse(mana)).unwrap();
        price.push(role.word());
        let clause = literal(Some(TextTerm::PayCost.word()), price);
        assert!(offer
            .literal
            .windows(clause.len())
            .any(|words| words == clause));
        let mut branch = game.clone();
        branch.step(slot).unwrap();
        assert_eq!(branch.state.players[0].mana_pool.total(), left);
        let stack = project(&branch).unwrap().admit().unwrap();
        assert_eq!(flashback_nodes(&stack).count(), 1);
        let spell = branch.state.stack_objects.last().unwrap().as_target();
        let Target::StackSpell(stacked) = spell else {
            panic!("expected a spell")
        };
        let mut bounce = branch.clone();
        let arrival = bounce.move_object(stacked, ZoneType::Hand);
        assert_eq!(bounce.state.zones.zone_of(arrival), Some(ZoneType::Exile));

        let mut copied = branch.clone();
        copied
            .copy_stack_object(spell, PlayerId(0), &[], None)
            .unwrap();
        let stack = project(&copied).unwrap().admit().unwrap();
        assert_eq!(flashback_nodes(&stack).count(), 1);
        assert!(matches!(
            &flashback_nodes(&stack).next().unwrap().data,
            NodeData::Object(data) if data.is_copy == 0
        ));

        while !branch.state.stack_objects.is_empty() {
            step_offer(&mut branch, |a| matches!(a, Action::PassPriority { .. }));
        }
        let exile = branch
            .state
            .zones
            .zone_objects(ZoneType::Exile, PlayerId(0));
        assert_eq!(exile.len(), 1);
        assert_eq!(branch.state[exile[0]].name, "Fire Nation Attacks");
    }
}

#[test]
fn yawgmoths_will_projects_player_effects_after_leaving_the_stack() {
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Yawgmoth's Will", "Dark Ritual", "Forest"]);
    let spell = hand_card(&mut game, player, "Dark Ritual");
    let spell = game.move_object(spell, ZoneType::Graveyard);
    let land = hand_card(&mut game, player, "Forest");
    let land = game.move_object(land, ZoneType::Graveyard);
    let will = hand_card(&mut game, player, "Yawgmoth's Will");
    let definition = game.state[will].definition_id.0;
    *game.state.mana_pool_mut(player) = Mana::parse("BBBB").into();
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == will),
    );
    step_offer(&mut game, pass_priority);
    step_offer(&mut game, pass_priority);

    let holder = game.state.players[player.0].id.0 as i32;
    for viewer in [player, PlayerId(1)] {
        let shared = Observation::for_player(&game, viewer)
            .shared_effects
            .unwrap();
        assert_eq!(shared.len(), 2);
        for record in shared {
            assert_eq!(record.controller_id, holder);
            assert_eq!(record.members.len(), 1);
            assert_eq!(record.members[0].target.object_id, Some(holder));
            assert_eq!(record.source.unwrap().object_id, None);
        }
    }
    check_views(&game, |input| {
        let effects = links(input, EdgeKind::Affects.word());
        assert_eq!(effects.len(), 2);
        for (effect, target) in effects {
            assert!(matches!(&input.nodes[target].data, NodeData::Player(p)
                if p.is_viewer == i32::from(input.viewer == player)));
            assert!(matches!(input.nodes[effect].data, NodeData::Effect(_)));
            assert_eq!(input.nodes[effect].definition, Some(definition));
            assert!(!input
                .edges
                .iter()
                .any(|edge| edge.source == effect && edge.kind == EdgeKind::Source.word()));
        }
        if input.viewer == player {
            let actions = &game.action_space().unwrap().actions;
            assert!(
                offers(input).any(|edge| matches!(actions[edge.offered.unwrap()],
                Action::CastSpell { object, .. } if object == spell)),
                "expected {spell:?} in {actions:?}"
            );
            assert!(
                offers(input).any(|edge| matches!(actions[edge.offered.unwrap()],
                Action::PlayLand { object, .. } if object == land)),
                "expected {land:?} in {actions:?}"
            );
        }
    });
}

#[test]
fn input_names_escape_on_the_graveyard_cast_offer() {
    let player = PlayerId(0);
    let mut game = priority_fixture(&[
        "Underworld Breach",
        "Gray Ogre",
        "Forest",
        "Forest",
        "Forest",
    ]);
    game.scenario_force_battlefield(player, "Underworld Breach", true)
        .unwrap();
    let ogre = hand_card(&mut game, player, "Gray Ogre");
    let ogre = game.move_object(ogre, ZoneType::Graveyard);
    for _ in 0..3 {
        let forest = hand_card(&mut game, player, "Forest");
        game.move_object(forest, ZoneType::Graveyard);
    }
    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("2R"), None);
    game.scenario_refresh_priority().unwrap();
    let input = project(&game).unwrap().admit().unwrap();
    let actions = &game.action_space().unwrap().actions;
    let offer = offers(&input)
        .find(|offer| {
            matches!(actions[offer.offered.unwrap()],
                Action::CastSpell { object, .. } if object == ogre)
        })
        .unwrap();
    let escape = program(&PlayKeyword::Escape).unwrap();
    assert!(offer
        .literal
        .windows(escape.len())
        .any(|part| part == escape));
}

/// Fblthp offers the top card's printed and granted Plot prices as two
/// library-top offers under either card-frame layout.
#[test]
fn input_projects_library_top_plot_offers_at_each_price() {
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Fblthp, Lost on the Range", "Djinn of Fool's Fall"]);
    game.scenario_force_battlefield(player, "Fblthp, Lost on the Range", true)
        .unwrap();
    let djinn = hand_card(&mut game, player, "Djinn of Fool's Fall");
    let djinn = game.move_object(djinn, ZoneType::Library);
    assert_eq!(game.state.zones.top(ZoneType::Library, player), Some(djinn));
    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("4U"), None);
    game.scenario_refresh_priority().unwrap();
    let actions = game.action_space().unwrap().actions.clone();
    let plots: Vec<_> = actions
        .iter()
        .enumerate()
        .filter_map(|(slot, action)| match action {
            Action::Plot {
                object, granted, ..
            } if *object == djinn => Some((slot, *granted)),
            _ => None,
        })
        .collect();
    assert_eq!(
        plots
            .iter()
            .map(|(_, granted)| *granted)
            .collect::<Vec<_>>(),
        [false, true]
    );
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        let projected: Vec<_> = offers(&input)
            .filter(|offer| {
                offer
                    .offered
                    .is_some_and(|slot| plots.iter().any(|(plot, _)| *plot == slot))
            })
            .collect();
        assert_eq!(projected.len(), 2, "frames={card_frames}");
        assert_ne!(
            projected[0].literal, projected[1].literal,
            "printed and granted prices read differently, frames={card_frames}"
        );
    }
}

#[test]
fn input_reads_lone_flashback_offers_and_the_announced_spell() {
    for (name, mana, iroh, role) in [
        (
            "Fire Nation Attacks",
            "4R",
            true,
            TextTerm::GrantedFlashback,
        ),
        (
            "Fire Nation Attacks",
            "8R",
            false,
            TextTerm::PrintedFlashback,
        ),
        ("Lightning Bolt", "R", true, TextTerm::GrantedFlashback),
        ("Rockalanche", "5G", false, TextTerm::PrintedFlashback),
    ] {
        let (mut game, object) = flashback_fixture(name, mana, iroh);
        let input = project(&game).unwrap().admit().unwrap();
        let actions = &game.action_space().unwrap().actions;
        let [offer] = offers(&input)
            .filter(|offer| {
                matches!(
                    actions[offer.offered.unwrap()],
                    Action::CastSpell { object: card, .. } if card == object
                )
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("expected one flashback offer for {name} with {mana}")
        };
        assert!(offer
            .literal
            .ends_with(&program(&LeaveStack::Exile).unwrap()));
        assert!(offer.literal.contains(&role.word()));
        game.step(offer.offered.unwrap()).unwrap();
        let input = project(&game).unwrap().admit().unwrap();
        let [node] = flashback_nodes(&input).collect::<Vec<_>>()[..] else {
            panic!("expected a flashback spell")
        };
        if name == "Rockalanche" {
            assert!(std::ptr::eq(&input.nodes[input.ask.holder], node));
            assert!(matches!(&node.data, NodeData::Object(data) if data.stack_depth == 1));
        }
    }
}

#[test]
fn autumns_veil_projects_only_legal_targets_and_replays_the_choice() {
    let [caster, opponent] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture(&[
        "Autumn's Veil",
        "Unsummon",
        "Gray Ogre",
        "Hill Giant",
        "Opt",
    ]);
    let veil = hand_card(&mut game, caster, "Autumn's Veil");
    let bounce = hand_card(&mut game, caster, "Unsummon");
    let secrets = [
        hand_card(&mut game, caster, "Island"),
        hand_card(&mut game, opponent, "Opt"),
    ]
    .map(|id| game.state[id].definition_id.catalog_id().unwrap().0);
    game.scenario_force_battlefield(caster, "Gray Ogre", true)
        .unwrap();
    let legal = ["Gray Ogre", "Hill Giant"].map(|name| {
        Target::Permanent(
            game.scenario_force_battlefield(opponent, name, true)
                .unwrap(),
        )
    });
    *game.state.mana_pool_mut(caster) = Mana::parse("GU").into();
    game.scenario_refresh_priority().unwrap();
    let mut replay = game.clone();
    let cast = |id| move |a: &Action| matches!(a, Action::CastSpell {object, ..} if *object == id);
    replay_choice(&mut game, &mut replay, cast(veil));
    replay_resolution(&mut game, &mut replay);
    replay_choice(&mut game, &mut replay, cast(bounce));
    let actions = &game.action_space().unwrap().actions;
    check_views(&game, |input| {
        assert_eq!(
            zone_definitions(input, ZoneType::Hand),
            [secrets[input.viewer.0]]
        );
        let shields = input.edges.iter().filter(|edge| {
            edge.kind == EdgeKind::Affects.word()
                && input.nodes[edge.source]
                    .programs
                    .iter()
                    .any(|text| text.contains(&field("spells_only")))
        });
        assert_eq!(shields.clone().count(), 2);
        for shield in shields {
            assert!(
                matches!(&input.nodes[shield.target].data, NodeData::Player(player)
                if player.is_viewer == i32::from(input.viewer == caster))
            );
        }
        if input.viewer == caster {
            let targets = offers(input).map(|edge| match actions[edge.offered.unwrap()] {
                Action::ChooseTarget { target, .. } => target,
                _ => panic!("expected a target"),
            });
            assert!(targets.eq(legal));
        }
    });
    replay_choice(
        &mut game,
        &mut replay,
        |a| matches!(a, Action::ChooseTarget {target, ..} if *target == legal[1]),
    );
}

#[test]
fn input_binds_each_force_of_negation_payment_and_keeps_the_hand_private() {
    use crate::state::{
        payment::{How, Toward},
        stack_object::StackObject,
    };
    let mut game =
        priority_fixture(&["Force of Negation", "Counterspell", "Opt", "Lightning Bolt"]);
    let active = PlayerId(0);
    let opponent = PlayerId(1);
    let force = hand_card(&mut game, opponent, "Force of Negation");
    let candidates = ["Counterspell", "Opt"].map(|name| hand_card(&mut game, opponent, name));
    let bolt = hand_card(&mut game, active, "Lightning Bolt");
    game.state.players[0].mana_pool.add(&Mana::parse("R"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == bolt),
    );
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Player(p), .. } if *p == opponent),
    );
    let before = project(&game).unwrap().admit().unwrap();
    assert_eq!(before.viewer, active);
    let [hand] = before
        .nodes
        .iter()
        .filter(|node| {
            matches!(&node.data,
        NodeData::Object(data) if data.zone == ZoneType::Hand as i32 + 1 && data.viewer_owns == 0)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("expected one concealed opponent hand")
    };
    assert_eq!(hand.definition, None);
    assert_eq!(hand.count, 3.);
    game.state
        .mana_pool_mut(opponent)
        .add(&Mana::parse("1UU"), None);
    step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == force),
    );
    let alternatives = project(&game).unwrap().admit().unwrap();
    assert_eq!(
        offers(&alternatives)
            .map(offer_mana_value)
            .collect::<Vec<_>>(),
        [Some(0), Some(3)]
    );
    step_offer(&mut game, |a| matches!(a, Action::PayCost { .. }));
    let target = game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .position(|a| matches!(a, Action::ChooseTarget { .. }))
        .unwrap();
    assert_eq!(
        preview_action(&game, target).state,
        PaymentPreviewState::NeedsChoice
    );
    step_offer(&mut game, |a| {
        matches!(
            a,
            Action::ChooseTarget {
                target: Target::StackSpell(_),
                ..
            }
        )
    });
    let input = project(&game).unwrap().admit().unwrap();
    assert_eq!(input.viewer, opponent);
    assert!(ask_text(&input).contains(&AskTerm::ExileFromHand.word()));
    assert_eq!(offers(&input).count(), 2);
    for offer in offers(&input) {
        let slot = offer.offered.unwrap();
        let Action::SelectCard { object, .. } = game.action_space().unwrap().actions[slot] else {
            panic!("expected a card payment")
        };
        assert!(candidates.contains(&object));
        assert_eq!(
            input.nodes[offer.target].definition,
            Some(game.state[object].definition_id.0)
        );
        let mut branch = game.clone();
        branch.step(slot).unwrap();
        let Some(StackObject::Spell(spell)) = branch.state.stack_objects.last() else {
            panic!("expected Force on stack")
        };
        assert!(spell.spent.mana().is_empty());
        assert!(spell
            .spent
            .contributed(How::Exiled, Toward::Alternative)
            .eq([branch.state.zones.zone_objects(ZoneType::Exile, opponent)[0]]));
        while !branch.state.stack_objects.is_empty() {
            step_offer(&mut branch, |a| matches!(a, Action::PassPriority { .. }));
        }
        let exiled = |player| branch.state.zones.zone_objects(ZoneType::Exile, player);
        assert_eq!(
            branch.state[exiled(opponent)[0]].name,
            game.state[object].name
        );
        assert_eq!(branch.state[exiled(active)[0]].name, "Lightning Bolt");
    }
}

/// A behold-and-exile pick is linked to the permanent, not revealed, and a
/// multi-behold cost shows how many distinct picks are still owed.
#[test]
fn input_projects_behold_exile_and_remaining_picks() {
    let mut game = priority_fixture(&[
        "Champion of the Clachan",
        "Kindle the Inner Flame",
        "Changeling Wayfinder",
    ]);
    let champion = hand_card(&mut game, PlayerId(0), "Champion of the Clachan");
    let wayfinder = hand_card(&mut game, PlayerId(0), "Changeling Wayfinder");
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse("3W"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == champion),
    );
    let input = project(&game).unwrap().admit().unwrap();
    assert!(ask_text(&input).contains(&AskTerm::Behold.word()));
    assert!(offers(&input).count() >= 1);
    assert!(offers(&input).all(|offer| offer.literal.contains(&AskTerm::ExileLinked.word())));
    assert!(offers(&input).all(|offer| !offer.literal.contains(&TextTerm::Revealed.word())));
    assert!(!ask_text(&input).contains(&TextTerm::Revealed.word()));
    let pick = game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .find(|a| matches!(a, Action::SelectCard { object, .. } if *object == wayfinder))
        .unwrap();
    assert_eq!(
        game.action_description(pick).as_deref(),
        Some("Exile Changeling Wayfinder to behold")
    );

    // Kindle the Inner Flame's flashback owes three distinct picks.
    let mut game = priority_fixture(&[
        "Kindle the Inner Flame",
        "Changeling Wayfinder",
        "Changeling Wayfinder",
        "Changeling Wayfinder",
    ]);
    for _ in 0..3 {
        hand_card(&mut game, PlayerId(0), "Changeling Wayfinder");
    }
    game.scenario_force_battlefield(PlayerId(0), "Changeling Wayfinder", true)
        .unwrap();
    let kindle = hand_card(&mut game, PlayerId(0), "Kindle the Inner Flame");
    let kindle = game.move_object(kindle, ZoneType::Graveyard);
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse("3R"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == kindle),
    );
    while game.action_space().is_some_and(|space| {
        !space
            .actions
            .iter()
            .any(|a| matches!(a, Action::SelectCard { .. }))
    }) {
        game.step(0).unwrap();
    }
    let input = project(&game).unwrap().admit().unwrap();
    let three = (TokenKind::Integer as u16, 3);
    assert!(
        ask_text(&input).contains(&three),
        "three picks owed: {:?}",
        ask_text(&input)
    );
}

#[test]
fn siphon_insight_keeps_the_pick_and_bottom_private_to_the_caster() {
    let [caster, owner] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture(&["Siphon Insight", "Forest", "Hill Giant"]);
    hand_card(&mut game, caster, "Siphon Insight");
    let [giant, forest] = ["Hill Giant", "Forest"].map(|name| {
        let card = hand_card(&mut game, owner, name);
        game.state.place_object(card, owner, ZoneType::Library);
        card
    });
    let top = [forest, giant];
    let definitions = top.map(|card| game.state[card].definition_id.0);
    *game.state.mana_pool_mut(caster) = Mana::parse("UB").into();
    game.scenario_refresh_priority().unwrap();
    step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Player(p), .. } if *p == owner),
    );
    step_offer(&mut game, pass_priority);
    step_offer(&mut game, pass_priority);

    check_projections(&game, |obs, input| {
        let expected = if input.viewer == caster {
            &definitions[..]
        } else {
            &[]
        };
        let inspected: Vec<_> = obs
            .opponent_cards
            .iter()
            .chain(&obs.agent_cards)
            .filter(|card| card.zone == ZoneType::Library)
            .map(|card| card.registry_key as u32)
            .collect();
        assert_eq!(inspected, expected);
        assert_eq!(zone_definitions(input, ZoneType::Library), expected);
    });

    let [first, second] = [0, 1].map(|pick| {
        let mut branch = game.clone();
        step_offer(
            &mut branch,
            |a| matches!(a, Action::SelectCard { object, .. } if *object == top[pick]),
        );
        let bottom = branch.library_from_top(owner).count() as u32 - 1;
        check_projections(&branch, |obs, input| {
            let exile = zone_definitions(input, ZoneType::Exile);
            let library = zone_definitions(input, ZoneType::Library);
            if input.viewer == caster {
                let exiled = obs
                    .opponent_cards
                    .iter()
                    .find(|c| c.zone == ZoneType::Exile)
                    .unwrap();
                assert!(exiled.face_down);
                assert_eq!(exiled.registry_key as u32, definitions[pick]);
                assert_eq!(
                    obs.opponent.known_library,
                    BTreeMap::from([(bottom, definitions[1 - pick])])
                );
                assert_eq!(exile, [definitions[pick]]);
                assert_eq!(library, [definitions[1 - pick]]);
            } else {
                assert!(obs.agent_cards.iter().all(|c| c.zone != ZoneType::Exile));
                assert!(obs.agent.known_library.is_empty());
                assert!(exile.is_empty() && library.is_empty());
            }
        });
        branch
    });
    assert_same_view(&first, &second, owner);
}

#[test]
fn huskburster_swarm_ignores_face_down_creatures_even_when_inspectable() {
    let [caster, opponent] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture(&["Huskburster Swarm", "Savannah Lions", "Gray Ogre"]);
    let swarm = hand_card(&mut game, caster, "Huskburster Swarm");
    let lions = hand_card(&mut game, caster, "Savannah Lions");
    game.move_object(lions, ZoneType::Graveyard);
    *game.state.mana_pool_mut(caster) = Mana::parse("6B").into();
    let [mut creature, land] = ["Gray Ogre", "Island"].map(|name| {
        let mut branch = game.clone();
        let card = hand_card(&mut branch, caster, name);
        exile_card(&mut branch, card, true);
        branch.scenario_refresh_priority().unwrap();
        branch
    });
    for viewer in [caster, opponent] {
        assert_same_view(&creature, &land, viewer);
    }
    let exiled = creature.state.zones.zone_objects(ZoneType::Exile, caster)[0];
    creature.let_look_at_face_down(
        exiled,
        FaceDownViewer::Player(caster),
        None,
        Default::default(),
    );
    creature.scenario_refresh_priority().unwrap();
    assert_same_view(&creature, &land, opponent);
    check_private_exile(&creature, exiled, None);
    // Ordinary hand casts expose their cost through legality at the payment boundary.
    for mana in ["5B", "6B"] {
        *creature.state.mana_pool_mut(caster) = Mana::parse(mana).into();
        creature.scenario_refresh_priority().unwrap();
        check_projections(&creature, |obs, input| {
            let expected = input.viewer == caster && mana == "6B";
            let cast = obs
                .action_space
                .actions
                .iter()
                .any(|a| a.action_type == crate::agent::action::ActionType::PriorityCastSpell);
            assert_eq!(cast, expected);
            let offered = offers(input).any(|edge| {
                matches!(
                    creature.action_space().unwrap().actions[edge.offered.unwrap()],
                    Action::CastSpell { object, .. } if object == swarm
                )
            });
            assert_eq!(offered, expected);
        });
    }
}

#[test]
fn input_expensive_taste_hides_the_face_down_exile_from_its_owner() {
    use crate::state::card::SpellProfile;

    let [caster, owner] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture(&["Decadent Dragon"]);
    let dragon = hand_card(&mut game, caster, "Decadent Dragon");
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse("5BB"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, profile: SpellProfile::Adventure, .. } if *object == dragon),
    );
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Player(p), .. } if *p == owner),
    );
    while game
        .state
        .zones
        .zone_objects(ZoneType::Exile, owner)
        .is_empty()
    {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    let exiled_objects = game
        .state
        .zones
        .zone_objects(ZoneType::Exile, owner)
        .to_vec();
    let definition = game.state[exiled_objects[0]].definition_id.0;
    let name = game.state[exiled_objects[0]].name.to_string();
    let before = game.known_decklist(owner).unwrap();

    for (viewer, visible) in [(caster, true), (owner, false)] {
        game.refresh_priority_actions(viewer);
        for card_frames in [false, true] {
            let input = admitted_input(&game, card_frames);
            assert_eq!(input.viewer, viewer);
            let exiled: Vec<_> = input
                .nodes
                .iter()
                .filter(|node| matches!(&node.data, NodeData::Object(data) if data.zone == ZoneType::Exile as i32 + 1))
                .filter(|node| node.definition == Some(definition))
                .collect();
            assert_eq!(
                !exiled.is_empty(),
                visible,
                "{viewer:?} frames={card_frames}"
            );
        }
        let view = Observation::for_player(&game, viewer);
        assert_eq!(
            view.agent_cards
                .iter()
                .chain(&view.opponent_cards)
                .any(|c| c.zone == ZoneType::Exile && c.name == name),
            visible
        );
    }
    // The owner's evidence about the caster's deck never learns the exiled cards.
    let after = game.known_decklist(owner).unwrap();
    assert_eq!(after.known_main, before.known_main);
    assert_eq!(after.known_sideboard, before.known_sideboard);
}

#[test]
fn input_fae_of_wishes_projects_the_sideboard_and_revealed_companion() {
    use crate::state::player::PlayerConfig;

    let [owner, opponent] = [PlayerId(0), PlayerId(1)];
    let pack = default_content_pack();
    let fae = pack.definition_id("Fae of Wishes").unwrap();
    assert!(accesses_outside_game(fae));
    assert!(!accesses_outside_game(
        pack.definition_id("Island").unwrap()
    ));
    let [opt, jegantha] =
        ["Opt", "Jegantha, the Wellspring"].map(|n| pack.definition_id(n).unwrap().0);

    let deck = BTreeMap::from([("Island".to_owned(), 39), ("Fae of Wishes".to_owned(), 1)]);
    let mut setup = GameSetup::from(vec![
        PlayerConfig::new("owner", deck).with_sideboard(BTreeMap::from([
            ("Opt".into(), 1),
            ("Jegantha, the Wellspring".into(), 1),
        ])),
        PlayerConfig::new("opponent", BTreeMap::from([("Island".to_owned(), 40)])),
    ]);
    setup.decklists = DecklistMode::Closed;
    setup.mana_payment = [ManaPayment::Auto; 2];
    let mut game = Game::new(setup, 71, false);
    step_offer(&mut game, |a| matches!(a, Action::SelectCard { .. }));
    game.keep_opening_hands();
    let companion = game.state.players[owner.0]
        .companion
        .expect("revealed companion");
    let companion = companion.definition.0;
    assert_eq!(companion, jegantha);

    let outside = |game: &Game, viewer: PlayerId, card_frames: bool, definition: u32| {
        project_for_player(game, viewer, usize::MAX, card_frames)
            .unwrap()
            .admit()
            .unwrap()
            .nodes
            .iter()
            .filter(|node| matches!(&node.data, NodeData::Object(row) if row.zone == 0))
            .filter(|node| node.definition == Some(definition))
            .count()
    };
    let before = game.known_decklist(opponent).unwrap();
    for card_frames in [false, true] {
        // The Wish source is in the owner's deck, so the owner sees the whole sideboard.
        assert_eq!(outside(&game, owner, card_frames, opt), 1);
        assert_eq!(outside(&game, owner, card_frames, jegantha), 1);
        // The opponent sees the declaration but never the unchosen sideboard card.
        assert_eq!(outside(&game, opponent, card_frames, opt), 0);
        assert_eq!(outside(&game, opponent, card_frames, jegantha), 1);
    }
    assert_eq!(
        game.known_decklist(opponent).unwrap().known_sideboard,
        before.known_sideboard
    );
}

#[test]
fn input_hideaway_shares_the_exiled_card_with_each_controller() {
    let [owner, thief] = [PlayerId(0), PlayerId(1)];
    let legends = [
        "Quistis Trepe",
        "Seifer Almasy",
        "Vaan, Street Thief",
        "Reno and Rude",
    ];
    let mut game = priority_fixture(&[
        "Clive's Hideaway",
        "Gray Ogre",
        legends[0],
        legends[1],
        legends[2],
        legends[3],
    ]);
    for name in legends {
        game.scenario_force_battlefield(thief, name, true).unwrap();
    }
    let ogre = hand_card(&mut game, owner, "Gray Ogre");
    let ogre = game.move_object(ogre, ZoneType::Library);
    let physical_ogre = game.state.card_of(ogre).unwrap();
    let definition = game.state[ogre].definition_id.0;
    let hideaway = hand_card(&mut game, owner, "Clive's Hideaway");
    let physical_hideaway = game.state.card_of(hideaway).unwrap();
    game.refresh_priority_actions(owner);
    step_offer(
        &mut game,
        |a| matches!(a, Action::PlayLand { object, .. } if *object == hideaway),
    );
    while !game.state.stack_objects.is_empty() && game.state.suspended_decision.is_none() {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    step_offer(
        &mut game,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == ogre),
    );
    let exiled = game.state.object_of(physical_ogre);
    let source = game.state.object_of(physical_hideaway);
    let land = game.state.permanent_of(source).unwrap();
    assert_eq!(game.state.zones.zone_of(exiled), Some(ZoneType::Exile));

    let assert_visible = |game: &mut Game, viewer, visible: bool| {
        game.refresh_priority_actions(viewer);
        for card_frames in [false, true] {
            let input = admitted_input(game, card_frames);
            assert_eq!(input.viewer, viewer);
            let [exile] = input
                .nodes
                .iter()
                .filter(|node| matches!(&node.data, NodeData::Object(data) if data.zone == ZoneType::Exile as i32 + 1))
                .collect::<Vec<_>>()[..]
            else {
                panic!("expected one exiled object");
            };
            assert_eq!(exile.definition, visible.then_some(definition));
            assert!(
                matches!(&exile.data, NodeData::Object(data) if data.face_down == i32::from(visible))
            );
            if !visible {
                assert!(exile.programs.is_empty());
            }
        }
        let observation = Observation::for_player(game, viewer);
        assert_eq!(
            observation
                .agent_cards
                .iter()
                .chain(&observation.opponent_cards)
                .any(|card| card.zone == ZoneType::Exile && card.face_down),
            visible,
            "exiled observation for {viewer:?}"
        );
    };
    assert_visible(&mut game, owner, true);
    assert_visible(&mut game, thief, false);

    let mut departed = game.clone();
    departed.move_object(source, ZoneType::Graveyard);
    assert_visible(&mut departed, owner, true);
    assert_visible(&mut departed, thief, false);

    gain_control_until_end_of_turn(&mut game, thief, source);
    assert_eq!(
        game.state.permanents[land].as_ref().unwrap().controller,
        thief
    );

    let mut departed = game.clone();
    departed.move_object(source, ZoneType::Graveyard);
    for viewer in [owner, thief] {
        assert_visible(&mut game, viewer, true);
        assert_visible(&mut departed, viewer, true);
        let mut sample = game.clone();
        sample.state.disclosure = DecklistDisclosure::Open;
        sample.determinize(viewer, 17).unwrap();
        assert_eq!(sample.state.zones.zone_of(exiled), Some(ZoneType::Exile));
        assert_visible(&mut sample, viewer, true);
    }

    *game.state.mana_pool_mut(thief) = Mana::parse("RR").into();
    let holder = game.state.priority.holder;
    game.refresh_priority_actions(holder);
    if holder != thief {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    step_offer(
        &mut game,
        |a| matches!(a, Action::ActivateAbility { permanent, ability_index: 0, .. } if *permanent == land),
    );
    while !game.state.stack_objects.is_empty() && game.state.suspended_decision.is_none() {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    let input = project(&game).unwrap().admit().unwrap();
    assert_eq!(input.viewer, thief);
    let offer = offers(&input)
        .find(|offer| input.nodes[offer.target].definition == Some(definition))
        .unwrap();
    game.step(offer.offered.unwrap()).unwrap();
    while !game.state.stack_objects.is_empty() {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    let ogre = game.state.object_of(physical_ogre);
    let creature = game.state.permanent_of(ogre).unwrap();
    assert_eq!(game.state[ogre].owner, owner);
    assert_eq!(
        game.state.permanents[creature].as_ref().unwrap().controller,
        thief
    );
}

#[test]
fn input_boiling_rock_rioter_departed_graveyard_target_has_no_live_binding() {
    use crate::state::player::PlayerConfig;
    use std::collections::BTreeMap;

    let owner = PlayerId(0);
    let opponent = PlayerId(1);
    let mut game = Game::new(
        vec![
            PlayerConfig::new(
                "owner",
                BTreeMap::from([("Mountain".into(), 39), ("Boiling Rock Rioter".into(), 1)]),
            ),
            PlayerConfig::new(
                "opponent",
                BTreeMap::from([("Mountain".into(), 39), ("Gray Ogre".into(), 1)]),
            ),
        ],
        631,
        false,
    );
    game.keep_opening_hands();
    let rioter = game
        .scenario_force_battlefield(owner, "Boiling Rock Rioter", true)
        .unwrap();
    let ogre = game
        .state
        .latest_objects()
        .find(|(_, object)| object.owner == opponent && object.name == "Gray Ogre")
        .unwrap()
        .0;
    let ogre = game.move_object(ogre, ZoneType::Graveyard);
    let definition = game.state[ogre].definition_id.0;
    game.refresh_priority_actions(owner);

    let target = Target::GraveyardCard(ogre);
    for action in [
        Action::ActivateAbility {
            player: owner,
            permanent: rioter,
            ability_index: 0,
        },
        Action::ChooseTarget {
            player: owner,
            target,
        },
        Action::SelectCard {
            player: owner,
            object: game.permanent_object(rioter).unwrap(),
        },
    ] {
        let space = game.action_space().unwrap();
        let index = space
            .actions
            .iter()
            .position(|offer| *offer == action)
            .unwrap_or_else(|| panic!("expected {action:?} in {space:?}"));
        game.step(index).unwrap();
    }
    let [ability] = game.state.stack_objects.as_slice() else {
        panic!("expected one pending Rioter activation");
    };
    assert_eq!(ability.targets(), [target]);

    for zone in [ZoneType::Graveyard, ZoneType::Exile] {
        if zone == ZoneType::Exile {
            game.move_object(ogre, zone);
        }
        for viewer in [owner, opponent] {
            game.refresh_priority_actions(viewer);
            for card_frames in [false, true] {
                let input = admitted_input(&game, card_frames);
                assert_eq!(input.viewer, viewer);
                let edges: Vec<_> = answers(&input, "target")
                    .filter(|edge| matches!(&input.nodes[edge.source].data, NodeData::Effect(data) if data.stack_depth == 1))
                    .collect();
                let [edge] = edges.as_slice() else {
                    panic!("expected one target binding for {viewer:?} in {zone:?}, got {edges:?}");
                };
                let node = &input.nodes[edge.target];
                if zone == ZoneType::Graveyard {
                    assert_eq!(node.definition, Some(definition));
                    assert!(
                        matches!(&node.data, NodeData::Object(data) if data.zone == zone as i32 + 1)
                    );
                } else {
                    assert_eq!(node.definition, None);
                    assert_eq!(
                        node.data,
                        NodeData::Object(ObjectNode {
                            frame: card_frames.then(CardFrame::default),
                            ..Default::default()
                        })
                    );
                    assert!(input.nodes.iter().any(|node| node.definition == Some(definition)
                        && matches!(&node.data, NodeData::Object(data) if data.zone == zone as i32 + 1)));
                }
            }
        }
    }
}

#[test]
fn every_designation_has_its_own_flag_word() {
    use crate::state::permanent::Designation;
    let words: std::collections::HashSet<_> = Designation::ALL
        .into_iter()
        .map(|designation| super::designation_term(designation).word())
        .collect();
    assert_eq!(words.len(), Designation::ALL.len());
}

#[test]
fn monstrous_is_public_in_both_policy_layouts_without_counters() {
    let mut game = priority_fixture(&["Gray Ogre"]);
    let ogre = game
        .scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
        .unwrap();
    let permanent = game.state.permanents[ogre].as_mut().unwrap();
    permanent.set_designation(crate::state::permanent::Designation::Monstrous, true);
    let public_id = permanent.id.0 as i32;
    game.refresh_priority_actions(PlayerId(0));
    for viewer in [PlayerId(0), PlayerId(1)] {
        let observation = Observation::for_player(&game, viewer);
        let permanent = observation
            .agent_permanents
            .iter()
            .chain(&observation.opponent_permanents)
            .find(|p| p.id == public_id)
            .unwrap();
        assert_eq!(permanent.designations, ["monstrous"]);
        for frames in [false, true] {
            let input = project_for_player(&game, viewer, 64, frames)
                .unwrap()
                .admit()
                .unwrap();
            assert!(input.nodes.iter().any(|node| {
                matches!(&node.data, NodeData::Object(data) if data.zone == ZoneType::Battlefield as i32 + 1)
                    && node.programs.iter().any(|text| text == &[TextTerm::Monstrous.word()])
            }));
        }
    }
}

#[test]
fn input_keeps_the_prepared_designation_on_the_phased_out_source() {
    use crate::state::player::PlayerConfig;
    use std::collections::BTreeMap;

    let owner = PlayerId(0);
    let deck = BTreeMap::from([
        ("Mountain".into(), 32),
        ("Goblin Glasswright".into(), 4),
        ("Gray Ogre".into(), 4),
    ]);
    let mut game = Game::new(
        vec![
            PlayerConfig::new("owner", deck.clone()),
            PlayerConfig::new("opponent", deck),
        ],
        652,
        false,
    );
    game.keep_opening_hands();
    let glasswright = game
        .state
        .latest_objects()
        .find(|(_, object)| object.owner == owner && object.name == "Goblin Glasswright")
        .unwrap()
        .0;
    let prepared = game.move_object(glasswright, ZoneType::Battlefield);
    let ogre = game
        .scenario_force_battlefield(owner, "Gray Ogre", true)
        .unwrap();
    let unprepared = game.permanent_object(ogre).unwrap();
    game.refresh_priority_actions(owner);
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        assert!(input.nodes.iter().any(|node| {
            matches!(&node.data, NodeData::Object(data) if data.zone == ZoneType::Exile as i32 + 1 && data.is_token == 1)
        }));
    }
    let phased =
        [prepared, unprepared].map(|object| game.lookup_current_permanent(object).unwrap());
    game.phase_out(phased);
    game.refresh_priority_actions(owner);

    let input = project(&game).unwrap().admit().unwrap();
    let with_flag = |term: TextTerm| {
        input
            .nodes
            .iter()
            .filter(|node| {
                matches!(&node.data, NodeData::Object(data) if data.zone == ZoneType::Battlefield as i32 + 1)
                    && node.programs.iter().any(|text| text == &[term.word()])
            })
            .map(|node| node.definition.unwrap())
            .collect::<Vec<_>>()
    };
    let glasswright = game.state[prepared].definition_id.0;
    let ogre = game.state[unprepared].definition_id.0;
    assert_eq!(with_flag(TextTerm::Prepared), [glasswright]);
    let phased = with_flag(TextTerm::PhasedOut);
    assert_eq!(phased.len(), 2);
    assert!(phased.contains(&glasswright) && phased.contains(&ogre));
}

#[test]
fn input_reads_noted_mana_types_with_the_color_vocabulary() {
    use crate::state::{
        mana::{Color, ManaTypeSet},
        player::PlayerConfig,
    };
    use std::collections::BTreeMap;

    let owner = PlayerId(0);
    let deck = BTreeMap::from([("Mountain".into(), 36), ("Gray Ogre".into(), 4)]);
    let mut game = Game::new(
        vec![
            PlayerConfig::new("owner", deck.clone()),
            PlayerConfig::new("opponent", deck),
        ],
        652,
        false,
    );
    game.keep_opening_hands();
    let [blue, colorless, unnoted] = [(); 3].map(|()| {
        game.scenario_force_battlefield(owner, "Gray Ogre", true)
            .unwrap()
    });
    for (id, noted) in [(blue, Color::Blue), (colorless, Color::Colorless)] {
        game.state.permanents[id].as_mut().unwrap().noted_mana_types = ManaTypeSet::of(noted);
    }
    game.refresh_priority_actions(owner);
    let noted_program = |color: Color| {
        let mut fact = vec![TextTerm::NotedManaType.word()];
        fact.extend(program(&color).unwrap());
        fact
    };
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        let noting = |fact: &Vec<(u16, i32)>| {
            input
                .nodes
                .iter()
                .filter(|node| node.programs.iter().any(|text| text == fact))
                .count()
        };
        assert_eq!(noting(&noted_program(Color::Blue)), 1, "{card_frames}");
        assert_eq!(noting(&noted_program(Color::Colorless)), 1, "{card_frames}");
        let any_noted = input
            .nodes
            .iter()
            .filter(|node| {
                node.programs
                    .iter()
                    .any(|text| text.first() == Some(&TextTerm::NotedManaType.word()))
            })
            .count();
        assert_eq!(
            any_noted, 2,
            "unnoted permanent carries no fact: {card_frames}"
        );
    }
    let _ = unnoted;
}

#[test]
fn input_shows_blockerless_attacker_and_blocker_after_its_attacker_leaves() {
    use crate::{
        flow::{
            combat::{AttackTarget, CombatState},
            turn::PhaseKind,
        },
        state::player::PlayerConfig,
    };
    use std::collections::BTreeMap;

    let owner = PlayerId(0);
    let defender = PlayerId(1);
    let deck = BTreeMap::from([("Mountain".into(), 36), ("Gray Ogre".into(), 4)]);
    let mut game = Game::new(
        vec![
            PlayerConfig::new("owner", deck.clone()),
            PlayerConfig::new("defender", deck),
        ],
        652,
        false,
    );
    game.keep_opening_hands();
    let attacker = game
        .scenario_force_battlefield(owner, "Gray Ogre", true)
        .unwrap();
    game.state.permanents[attacker].as_mut().unwrap().attacking = true;
    game.state.turn.current_phase = PhaseKind::Combat as usize;
    game.state.turn.current_step = 2;
    game.state.turn.turn_based_actions_complete = true;
    game.state.combat = Some(Box::new(CombatState {
        attack_targets: vec![(attacker, Some(AttackTarget::Player(defender)))],
        ..Default::default()
    }));
    game.refresh_priority_actions(owner);

    assert!(game.make_attacker_blocked(attacker));
    let input = project(&game).unwrap();
    assert!(input.nodes.iter().any(|node| matches!(&node.data, NodeData::Object(data) if data.attacking == 1 && data.blocked == 1)));
    let blocks = variant("Edge::Blocks");
    assert!(input.edges.iter().all(|edge| edge.kind != blocks));

    game.create_token_blocking("token.soldier", defender, attacker)
        .unwrap();
    let input = project(&game).unwrap();
    assert_eq!(
        input
            .edges
            .iter()
            .filter(|edge| edge.kind == blocks)
            .count(),
        1
    );
    assert!(input.nodes.iter().any(|node| matches!(&node.data, NodeData::Object(data) if data.is_token == 1 && data.blocking == 1)));

    let object = game.permanent_object(attacker).unwrap();
    game.remove_permanent_from_combat(attacker);
    game.move_object(object, ZoneType::Graveyard);
    let input = project(&game).unwrap();
    assert!(input.edges.iter().all(|edge| edge.kind != blocks));
    assert!(input.nodes.iter().any(|node| matches!(&node.data, NodeData::Object(data) if data.is_token == 1 && data.blocking == 1)));
}

#[test]
fn input_prices_iroh_flashback_offers_in_native_order() {
    use crate::{decision::Command, search_state::witness, state::player::PlayerConfig};
    use std::collections::BTreeMap;

    let deck = BTreeMap::from([
        ("Island".into(), 37),
        ("Iroh, Grand Lotus".into(), 1),
        ("Inspiration from Beyond".into(), 1),
        ("Revenge of the Rats".into(), 1),
    ]);
    let mut game = Game::new(
        vec![
            PlayerConfig::new("caster", deck.clone()),
            PlayerConfig::new("opponent", deck),
        ],
        161,
        false,
    );
    game.keep_opening_hands();
    let caster = game.active_player();
    while !game.can_cast_sorceries(caster) {
        let space = game.action_space().unwrap();
        let pass = space
            .actions
            .iter()
            .position(|action| matches!(action, Action::PassPriority { .. }))
            .unwrap();
        game.step(pass).unwrap();
    }
    game.scenario_clear_hand(caster);
    game.scenario_force_battlefield(caster, "Iroh, Grand Lotus", true)
        .unwrap();
    let spells = ["Inspiration from Beyond", "Revenge of the Rats"].map(|name| {
        game.scenario_force_card_in_hand(caster, name).unwrap();
        let object = *game
            .state
            .zones
            .zone_objects(ZoneType::Hand, caster)
            .last()
            .unwrap();
        game.move_object(object, ZoneType::Graveyard)
    });
    *game.state.mana_pool_mut(caster) = Mana::parse("5BBUU").into();
    game.scenario_refresh_priority().unwrap();

    let actions = &game.action_space().unwrap().actions;
    let frame = game.semantic_decision_frame().unwrap();
    let observation = Observation::for_player(&game, caster);
    let exile = program(&LeaveStack::Exile).unwrap();
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        assert!(offers(&input)
            .map(|edge| edge.offered.unwrap())
            .eq(0..actions.len()));
        for (object, costs) in spells.into_iter().zip([&[7, 3][..], &[4]]) {
            let casts: Vec<_> = offers(&input)
                .filter(|edge| matches!(actions[edge.offered.unwrap()], Action::CastSpell { object: card, .. } if card == object))
                .collect();
            assert_eq!(casts.len(), costs.len());
            for (edge, &cost) in casts.iter().zip(costs) {
                let slot = edge.offered.unwrap();
                assert_eq!(
                    observation.action_space.actions[slot].route_mana_value,
                    Some(cost)
                );
                assert_eq!(edge.target, casts[0].target);
                assert!(edge.literal.contains(&TextTerm::PayCost.word()));
                let amount = number(cost.into());
                assert!(edge
                    .literal
                    .windows(amount.len())
                    .any(|words| words == amount));
                assert!(edge.literal.ends_with(&exile));

                let mut native = game.clone();
                native.step(slot).unwrap();
                native.take_observation_events();
                let mut command = game.clone();
                command
                    .execute_semantic_command(&Command {
                        command_id: "input-cast-price".into(),
                        expected_revision: frame.revision,
                        offer_id: frame.offers[slot].id.0,
                        object_preconditions: vec![],
                    })
                    .unwrap();
                assert!(witness(&native) == witness(&command), "cast offer {slot}");
                let next = admitted_input(&command, card_frames);
                assert!(next.nodes.iter().any(|node| node.programs.contains(&exile)));
            }
            if casts.len() == 2 {
                assert_ne!(casts[0].literal, casts[1].literal);
            }
        }
    }
}

fn green_mana_tap() -> crate::state::card::ActivatedAbilityDefinition {
    crate::state::card::ActivatedAbilityDefinition {
        costs: vec![crate::state::ability::PaymentCost::source(
            crate::state::payment::How::Tapped,
        )],
        effects: vec![Effect::add_mana(Mana::parse("G"))].into(),
        ..Default::default()
    }
}

#[test]
fn repeated_mana_grants_keep_each_program_and_description_in_order() {
    use crate::agent::ability_description::activated_ability_description;
    use crate::state::effect::{Affected, Modification};

    let owner = PlayerId(0);
    let mut game = priority_fixture(&["Gray Ogre"]);
    let ogre = game
        .scenario_force_battlefield(owner, "Gray Ogre", true)
        .unwrap();
    let target = Affected::Object(game.permanent_object(ogre).unwrap());
    let mut blue = green_mana_tap();
    blue.effects = vec![Effect::add_mana(Mana::parse("U"))].into();
    let grants = [green_mana_tap(), blue, green_mana_tap()];
    for grant in &grants {
        game.apply_continuous(
            None,
            owner,
            [target],
            Modification::GrantActivated(Box::new(grant.clone())),
            EffectDuration::EndOfTurn,
        );
    }
    game.refresh_priority_actions(owner);
    let expected = grants
        .each_ref()
        .map(crate::cards::tokens::public_activation);
    let observation = Observation::for_player(&game, owner);
    let row = observation
        .agent_permanents
        .iter()
        .find(|row| row.id == game.state.permanents[ogre].as_ref().unwrap().id.0 as i32)
        .unwrap();
    assert_eq!(row.granted_mana_activations, expected);
    assert_eq!(
        row.granted_mana_abilities,
        expected.each_ref().map(activated_ability_description)
    );
    let programs = expected.each_ref().map(|ability| program(ability).unwrap());
    for frames in [false, true] {
        let input = admitted_input(&game, frames);
        assert!(input
            .nodes
            .iter()
            .any(|node| matches!(&node.data, NodeData::Object(_))
                && node.programs.windows(3).any(|window| window == programs)));
    }
}

#[test]
fn exposed_back_face_in_temporary_copies_and_pending_token_creation() {
    use crate::flow::{
        decision::{Decision, Frame, SuspendedResolution},
        proposed_event::{ProposedEvent, TokenSource, ZoneEntry},
    };

    let player = PlayerId(0);
    let names = ["Cecil, Dark Knight", "Delver of Secrets", "Gray Ogre"];
    let mut game = priority_fixture(&names);
    let [cecil, delver, ogre] = names.map(|name| {
        let permanent = game.scenario_force_battlefield(player, name, true).unwrap();
        game.permanent_object(permanent).unwrap()
    });
    let mut values = default_content_pack().copiable_values(&game.state[cecil]);
    let back = values.exposed_back_face().unwrap();
    let pair = [
        field("back_face"),
        (TokenKind::DefinitionRef as u16, back.0 as i32),
    ];
    let mut single = game.clone();
    let mut front_only = values.clone();
    front_only.faces = None;
    for (branch, copy) in [(&mut game, values.clone()), (&mut single, front_only)] {
        branch.apply_continuous(
            Some(cecil),
            player,
            [Affected::Object(delver)],
            Modification::Copy(copy.into()),
            EffectDuration::EndOfTurn,
        );
    }
    assert_ne!(
        game.state.deterministic_hash(),
        single.state.deterministic_hash()
    );
    let state = game.state.deterministic_hash_value();
    let copy = &state["effects"][0]["modification"]["Copy"];
    assert!(copy["faces"].is_object());
    assert!(!copy["definition"]
        .as_object()
        .unwrap()
        .contains_key("back_face"));

    game.apply_continuous(
        Some(cecil),
        player,
        [Affected::Object(ogre)],
        Modification::Copy(values.clone().into()),
        EffectDuration::EndOfTurn,
    );
    game.scenario_refresh_priority().unwrap();
    for frames in [false, true] {
        let input = admitted_input(&game, frames);
        assert_eq!(
            input
                .nodes
                .iter()
                .filter(|node| matches!(node.data, NodeData::Effect(_))
                    && node
                        .programs
                        .iter()
                        .any(|text| text.windows(2).any(|w| w == pair)))
                .count(),
            2
        );
    }

    // Modified printed power forces the proposed token to inline its definition.
    std::sync::Arc::make_mut(&mut values.definition.printed).power = Some(7);
    let mut frame = Frame::new(player, vec![]);
    frame.batch = Some(game.event_batch(
        EventBinding::Created { attacking: false },
        [ProposedEvent::CreateTokens {
            definition: Box::new(TokenSource::Copy {
                values,
                exceptions: vec![],
            }),
            controller: player,
            count: 1,
            added: None,
            entry: ZoneEntry::default(),
        }],
    ));
    game.state.suspended_decision = Some(SuspendedResolution {
        execution: frame.into(),
        decision: Decision::ChooseOption {
            player,
            options: vec![vec![], vec![Effect::gain_life(2)]],
        },
    });
    game.publish_action_space(game.suspended_decision_action_space().unwrap());
    for frames in [false, true] {
        let input = admitted_input(&game, frames);
        assert!(ask_text(&input).windows(2).any(|w| w == pair));
    }
}

/// While Transmute Artifact waits on the optional payment of the difference,
/// the chooser's input projects and admits the offer under both card-frame
/// layouts (the opponent's hidden-information side is witnessed on
/// `Observation` in the card tests).
#[test]
fn transmute_artifact_suspended_payment_projects_the_offer_under_both_card_frame_layouts() {
    let owner = PlayerId(0);
    let mut game = priority_fixture(&[
        "Transmute Artifact",
        "Candelabra of Tawnos",
        "Ravenous Amulet",
    ]);
    game.scenario_force_battlefield(owner, "Candelabra of Tawnos", true)
        .unwrap();
    let found = hand_card(&mut game, owner, "Ravenous Amulet");
    let found = game.move_object(found, ZoneType::Library);
    hand_card(&mut game, owner, "Transmute Artifact");
    *game.state.mana_pool_mut(owner) = Mana::parse("UU").into();
    game.scenario_refresh_priority().unwrap();
    step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
    while game.state.suspended_decision.is_none() {
        step_offer(&mut game, |a| {
            matches!(a, Action::PassPriority { .. } | Action::SelectCard { .. })
        });
    }
    assert_eq!(game.state.zones.zone_of(found), Some(ZoneType::Library));
    game.publish_action_space(game.suspended_decision_action_space().unwrap());
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        assert_eq!(input.viewer, owner);
        assert!(!ask_text(&input).is_empty());
    }
}

#[test]
fn exposed_back_face_is_hidden_on_a_manifest_for_both_viewers() {
    let owner = PlayerId(0);
    let mut game = priority_fixture(&["Cecil, Dark Knight"]);
    let card = hand_card(&mut game, owner, "Cecil, Dark Knight");
    let back = default_content_pack()
        .transforming_faces(&game.state[card])
        .unwrap()
        .back
        .0;
    game.manifest(card, owner);
    for viewer in [owner, PlayerId(1)] {
        game.publish_action_space(game.priority_action_space(viewer));
        for frames in [false, true] {
            let input = admitted_input(&game, frames);
            assert!(input
                .nodes
                .iter()
                .all(|node| node.definition != Some(back.0)
                    && node
                        .programs
                        .iter()
                        .flatten()
                        .all(|&word| word != (TokenKind::DefinitionRef as u16, back.0 as i32))));
        }
    }
}

#[test]
fn input_projects_a_double_faced_permanent_under_a_temporary_token_copy() {
    use crate::{
        flow::decision::Frame,
        state::{effect::EffectDuration, player::PlayerConfig},
    };
    use std::collections::BTreeMap;

    let owner = PlayerId(0);
    let deck = BTreeMap::from([("Island".into(), 36), ("Delver of Secrets".into(), 4)]);
    let mut game = Game::new(
        vec![
            PlayerConfig::new("owner", deck.clone()),
            PlayerConfig::new("opponent", deck),
        ],
        609,
        false,
    );
    game.keep_opening_hands();
    let delver = game
        .scenario_force_battlefield(owner, "Delver of Secrets", true)
        .unwrap();
    let zombie = game.create_token("token.zombie", owner).unwrap();
    let object = game.permanent_object(delver).unwrap();
    let mut grant = green_mana_tap();
    grant.effects.effects_mut().unwrap()[0] = Effect::AddOneColorManaValue {
        expiry: Default::default(),
        spend_effect: None,
        amount: crate::state::ability::EffectValue::Fixed(2),
        chosen_color: false,
        restriction: None,
    };
    let mut frame = Frame::new(
        owner,
        vec![Effect::BecomeCopy {
            what: ObjectSelector::This,
            of: ObjectSelector::Selected,
            exceptions: vec![crate::state::effect::CopyException::GrantActivated(
                Box::new(grant.clone()),
            )],
            retain_ability: false,
            duration: Some(EffectDuration::EndOfTurn),
        }],
    );
    frame.bind_source(Some(object), Some(object));
    frame
        .scope_mut()
        .selected
        .push(game.permanent_object(zombie).unwrap());
    game.run_execution(frame).unwrap();
    game.refresh_priority_actions(owner);

    assert_eq!(
        game.characteristics(delver).name,
        game.characteristics(zombie).name
    );
    let input = project(&game).unwrap().admit().unwrap();
    let view = game.characteristics(delver);
    let finalized = crate::cards::tokens::public_activation(&view.activated_abilities[0].ability);
    assert_ne!(finalized.effects, grant.effects);
    let observation = Observation::for_player(&game, owner);
    let row = observation
        .agent_permanents
        .iter()
        .find(|p| p.id == game.state.permanents[delver].as_ref().unwrap().id.0 as i32)
        .unwrap();
    assert_eq!(row.granted_mana_activations, [finalized.clone()]);
    let tap = program(&finalized).unwrap();
    assert!(input
        .nodes
        .iter()
        .any(|node| { matches!(&node.data, NodeData::Object(_)) && node.programs.contains(&tap) }));
    assert!(input.nodes.iter().any(|node| {
        matches!(&node.data, NodeData::Effect(_))
            && node.programs[0].first() == Some(&TextTerm::Copy.word())
    }));
}

#[test]
fn random_opponent_binds_attack_requirement_without_a_decision_or_rng_draw() {
    use crate::{
        flow::decision::Frame,
        state::{
            ability::PlayerSelector, card::ValueChoiceKind, effect::RequiredDefender,
            game_object::AttackTarget,
        },
    };
    let actor = PlayerId(0);
    let opponent = PlayerId(1);
    let mut game = priority_fixture(&["Gray Ogre"]);
    let ogre = game
        .scenario_force_battlefield(actor, "Gray Ogre", true)
        .unwrap();
    let source = game.permanent_object(ogre);
    let mut frame = Frame::new(
        actor,
        vec![Effect::ChooseValue {
            secret: false,
            random: true,
            kind: ValueChoiceKind::Opponent,
            effects: vec![Effect::ApplyContinuous {
                affected: ObjectSelector::This,
                modification: Modification::AttackRequirement(Box::new(RequiredDefender::Player(
                    PlayerSelector::ChosenPlayer,
                ))),
                duration: EffectDuration::EndOfCombat,
            }],
        }],
    );
    frame.bind_source(source, source);
    let before = game.state.rng.clone();
    game.run_execution(frame).unwrap();
    assert_eq!(game.state.rng, before);
    assert!(game.suspended_decision_action_space().is_none());
    assert_eq!(
        game.required_defender(ogre),
        Some(AttackTarget::Player(opponent))
    );
    game.scenario_refresh_priority().unwrap();
    for viewer in [actor, opponent] {
        let records = Observation::for_player(&game, viewer)
            .shared_effects
            .unwrap();
        let effect = &records[0].effect;
        assert_eq!(effect.modification, "AttackRequirement");
        assert!(effect
            .description
            .as_ref()
            .unwrap()
            .contains("attacks opponent if able"));
    }
    check_views(&game, |input| {
        let attacks = links(input, EdgeKind::Attacks.word());
        let &[(effect, defender)] = attacks.as_slice() else {
            panic!("expected one required defender")
        };
        assert!(matches!(input.nodes[effect].data, NodeData::Effect(_)));
        let normalized = program(&(
            Modification::<i32>::AttackRequirement(Box::new(RequiredDefender::Player(
                PlayerSelector::ChosenPlayer,
            ))),
            EffectDuration::EndOfCombat,
        ))
        .unwrap();
        assert!(input.nodes[effect].programs.contains(&normalized));
        assert!(
            matches!(&input.nodes[defender].data, NodeData::Player(p) if p.is_viewer == i32::from(input.viewer == opponent))
        );
        assert!(links(input, EdgeKind::Affects.word()).iter().any(
            |&(from, to)| from == effect && matches!(input.nodes[to].data, NodeData::Object(_))
        ));
    });
}

#[test]
fn life_payment_input_keeps_the_highest_payable_amount() {
    use crate::{
        flow::decision::Frame,
        state::{card::ValueChoiceKind, player::PlayerConfig},
    };
    use std::collections::BTreeMap;

    let chooser = PlayerId(0);
    let deck = BTreeMap::from([("Forest".into(), 40)]);
    let mut game = Game::new(
        vec![
            PlayerConfig::new("chooser", deck.clone()),
            PlayerConfig::new("opponent", deck),
        ],
        609,
        false,
    );
    game.keep_opening_hands();
    game.scenario_set_life(chooser, i32::MAX);
    game.run_execution(Frame::new(
        chooser,
        vec![Effect::ChooseValue {
            secret: false,
            random: false,
            kind: ValueChoiceKind::LifeToPay,
            effects: vec![],
        }],
    ))
    .unwrap();
    game.publish_action_space(game.suspended_decision_action_space().unwrap());

    let input = project(&game).unwrap().admit().unwrap();
    let last_group = offers(&input).last().unwrap();
    assert_eq!(
        last_group.literal.last(),
        Some(&(TokenKind::Integer as u16, i32::MAX)),
    );
}

#[test]
fn anchor_word_input_offers_each_word() {
    use crate::{
        flow::decision::Frame,
        state::{card::ValueChoiceKind, player::PlayerConfig},
    };
    use std::collections::BTreeMap;

    let chooser = PlayerId(0);
    let deck = BTreeMap::from([("Forest".into(), 40)]);
    let mut game = Game::new(
        vec![
            PlayerConfig::new("chooser", deck.clone()),
            PlayerConfig::new("opponent", deck),
        ],
        609,
        false,
    );
    game.keep_opening_hands();
    game.run_execution(Frame::new(
        chooser,
        vec![Effect::ChooseValue {
            secret: false,
            random: false,
            kind: ValueChoiceKind::AnchorWord(vec!["Abzan".into(), "Mardu".into()]),
            effects: vec![],
        }],
    ))
    .unwrap();
    game.publish_action_space(game.suspended_decision_action_space().unwrap());

    let input = project(&game).unwrap().admit().unwrap();
    let words: Vec<_> = offers(&input).map(|offer| offer.literal.clone()).collect();
    assert_eq!(words.len(), 2);
    assert_ne!(words[0], words[1]);
}

#[test]
fn concealed_manifest_has_the_same_input_for_different_printings() {
    use crate::state::player::PlayerConfig;
    use std::collections::BTreeMap;

    let deck = BTreeMap::from([
        ("Forest".into(), 20),
        ("Pop Quiz".into(), 20),
        ("Scavenger Regent".into(), 20),
    ]);
    let mut setup = GameSetup::from(vec![
        PlayerConfig::new("owner", deck),
        PlayerConfig::new("viewer", BTreeMap::from([("Island".into(), 40)]))
            .with_sideboard(BTreeMap::from([("Combustion Technique".into(), 1)])),
    ]);
    setup.decklists = DecklistMode::Closed;
    let mut root = Game::new(setup, 609, false);
    root.keep_opening_hands();
    let owner = PlayerId(0);
    let viewer = PlayerId(1);
    root.scenario_clear_hand(owner);
    let views = ["Forest", "Pop Quiz", "Scavenger Regent"].map(|name| {
        let mut game = root.clone();
        let object = game
            .state
            .zones
            .zone_objects(ZoneType::Library, owner)
            .iter()
            .copied()
            .find(|object| game.state[*object].name == name)
            .unwrap();
        let manifest = game.manifest(object, owner);
        let permanent = game.state.permanent_of(manifest).unwrap();
        game.change_counters(permanent, CounterKind::PlusOnePlusOne, 1).unwrap();
        let hit = crate::flow::turn::CombatHitSource {
            player: viewer,
            source: game.snapshot_current_permanent(manifest).unwrap(),
        };
        game.state.record_combat_hit_source(hit);
        game.publish_action_space(game.priority_action_space(viewer));
        let input = admitted_input(&game, true);
        let [face] = input
            .nodes
            .iter()
            .filter(|node| matches!(&node.data, NodeData::Object(data) if data.face_down == 1))
            .collect::<Vec<_>>()[..]
        else {
            panic!("expected one face-down permanent");
        };
        let hit = answers(&input, "dealt_combat_damage_to").next().unwrap();
        assert!(input.nodes[hit.target].programs.iter().any(|entry| entry.first() == Some(&TextTerm::CombatDamageSource.word())));
        assert_eq!(face.definition, None);
        let NodeData::Object(data) = &face.data else {
            unreachable!()
        };
        assert_eq!((data.power, data.toughness), (3, 3));
        let frame = data.frame.as_ref().unwrap();
        assert_eq!(frame.plus_one_counters, 1);
        assert_eq!(frame.mana_value, 0);
        assert_eq!(frame.is_creature, 1);
        assert!(input
            .nodes
            .iter()
            .all(|node| { !matches!(&node.data, NodeData::Object(data) if data.frame.as_ref().unwrap().outside == 1) }));
        let characteristics = face.programs.last().unwrap();
        assert!(characteristics.contains(&variant("CardType::Creature")));
        assert!(!characteristics.contains(&variant("CardType::Land")));
        assert!(!characteristics.contains(&variant("CardType::Instant")));
        let compact = admitted_input(&game, false);
        (input, compact)
    });
    assert_eq!(views[0], views[1]);
    assert_eq!(views[0], views[2]);
}

#[test]
fn input_effective_facts_follow_layers_and_copy_exceptions() {
    use crate::{
        flow::decision::Frame,
        state::{ability::PaymentCost, card::SourceQuality, effect::CopyException},
    };

    let player = PlayerId(0);
    let mut game = priority_fixture(&["Gray Ogre", "Knight of Grace"]);
    let ogre = game
        .scenario_force_battlefield(player, "Gray Ogre", true)
        .unwrap();
    let knight = game
        .scenario_force_battlefield(player, "Knight of Grace", true)
        .unwrap();
    let ogre_ref = game.permanent_object(ogre).unwrap();
    let knight_ref = game.permanent_object(knight).unwrap();
    let definition = default_content_pack()
        .definition_id("Knight of Grace")
        .unwrap()
        .0;
    let printed_hexproof = StaticAbility::HexproofFrom(SourceQuality::Color(Color::Black));
    let protection = StaticAbility::Protection(SourceQuality::CardType(
        crate::state::card::CardType::Creature,
    ));
    let hexproof = StaticAbility::HexproofFrom(SourceQuality::subtype("Wizard"));
    let ward = PaymentCost::All(vec![
        PaymentCost::Mana(ManaCost::parse("{3}")),
        PaymentCost::Life(3),
        PaymentCost::Discard,
    ]);
    let tap = green_mana_tap();
    let copy_exceptions = vec![
        CopyException::GrantActivated(Box::new(tap.clone())),
        CopyException::SetColors([Color::Blue].into()),
        CopyException::SetName("Gray Ogre".into()),
        CopyException::SetCreatureTypes(vec!["Ally".into()]),
        CopyException::GrantStatic(Box::new(StaticAbility::Ward(ward.clone()))),
        CopyException::GrantStatic(Box::new(protection.clone())),
    ];
    let mut frame = Frame::new(
        player,
        vec![Effect::BecomeCopy {
            what: ObjectSelector::This,
            of: ObjectSelector::Selected,
            exceptions: copy_exceptions,
            retain_ability: false,
            duration: None,
        }],
    );
    frame.bind_source(Some(ogre_ref), Some(ogre_ref));
    frame.scope_mut().selected.push(knight_ref);
    game.run_execution(frame).unwrap();
    game.apply_continuous(
        None,
        player,
        [Affected::Object(knight_ref)],
        Modification::LoseKeywords(Keywords::of(&[Keyword::Hexproof])),
        EffectDuration::EndOfTurn,
    );
    for modification in [
        Modification::AddTypes(vec![crate::state::card::CardType::Enchantment]),
        Modification::AddSubtypes(vec!["Shrine".into()]),
        Modification::AllCreatureTypes,
        Modification::Firebending(2),
        Modification::Restriction(Restriction::CantBeBlocked),
        Modification::GrantStatic(Box::new(hexproof.clone())),
    ] {
        game.apply_continuous(
            None,
            player,
            [Affected::Object(ogre_ref)],
            modification,
            EffectDuration::EndOfTurn,
        );
    }
    game.refresh_priority_actions(player);

    let check = |game: &Game, after_loss: bool, card_frames| {
        let input = admitted_input(game, card_frames);
        let mut copies = input.nodes.iter().filter(|node| {
            node.definition == Some(definition)
                && matches!(&node.data, NodeData::Object(row) if row.zone == ZoneType::Battlefield as i32 + 1)
        });
        let copy = copies
            .find(|node| {
                node.programs
                    .iter()
                    .any(|p| p.first() == Some(&TextTerm::EffectiveName.word()))
            })
            .unwrap();
        let original = input
            .nodes
            .iter()
            .find(|node| {
                node.definition == Some(definition)
                    && node
                        .programs
                        .contains(&vec![TextTerm::HexproofFromLost.word()])
            })
            .unwrap();
        assert!(!original
            .programs
            .contains(&program(&printed_hexproof).unwrap()));
        assert!(copy.programs.contains(&vec![
            TextTerm::EffectiveName.word(),
            (TokenKind::Text as u16, name_value("Gray Ogre"))
        ]));
        assert!(copy.programs.contains(&fact(
            TextTerm::EffectiveColors,
            program(&[Color::Blue]).unwrap()
        )));
        let mut subtypes = program(&["Ally", "Shrine"]).unwrap();
        subtypes.extend(program(&CreatureTypes::All).unwrap());
        assert!(copy
            .programs
            .contains(&fact(TextTerm::EffectiveSubtypes, subtypes)));
        assert!(copy
            .programs
            .contains(&fact(TextTerm::GrantedFirebending, number(2))));
        assert!(copy
            .programs
            .contains(&program(&Restriction::CantBeBlocked).unwrap()));
        assert_eq!(
            copy.programs
                .contains(&fact(TextTerm::Ward, program(&ward).unwrap())),
            !after_loss
        );
        assert_eq!(
            copy.programs.contains(&program(&hexproof).unwrap()),
            !after_loss
        );
        assert_eq!(
            copy.programs.contains(&program(&protection).unwrap()),
            !after_loss
        );
        assert_eq!(
            copy.programs
                .contains(&program(&crate::cards::tokens::public_activation(&tap)).unwrap()),
            !after_loss
        );
        assert!(!copy.programs.contains(&program(&printed_hexproof).unwrap()));
        assert_eq!(
            copy.programs
                .contains(&vec![TextTerm::AbilitiesLost.word()]),
            after_loss
        );
    };
    for card_frames in [false, true] {
        check(&game, false, card_frames);
    }
    game.apply_continuous(
        None,
        player,
        [Affected::Object(ogre_ref)],
        Modification::LoseAllAbilities,
        EffectDuration::EndOfTurn,
    );
    game.apply_continuous(
        None,
        player,
        [Affected::Object(ogre_ref)],
        Modification::Firebending(2),
        EffectDuration::EndOfTurn,
    );
    for card_frames in [false, true] {
        check(&game, true, card_frames);
    }
    // An ability granted after the loss survives it and reaches the input.
    let granted = crate::state::card::ActivatedAbilityDefinition {
        effects: vec![Effect::untap(ObjectSelector::This)].into(),
        ..Default::default()
    };
    game.apply_continuous(
        None,
        player,
        [Affected::Object(ogre_ref)],
        Modification::GrantActivated(Box::new(granted.clone())),
        EffectDuration::EndOfTurn,
    );
    let survivor = program(&crate::cards::tokens::public_activation(&granted)).unwrap();
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        assert!(input
            .nodes
            .iter()
            .filter(|node| matches!(&node.data, NodeData::Object(_)))
            .any(|node| node.programs.contains(&survivor)));
    }
}

/// Each pool has two red mana and covers the same purposes. Only the first
/// can pay for a Lesson followed by a Shrine.
#[test]
fn input_keeps_overlapping_spending_restrictions_on_separate_mana_units() {
    use crate::state::mana::ManaRestriction;

    let mut game = priority_fixture(&["Gray Ogre"]);
    let pools = [
        [
            ManaRestriction::spell(["Lesson"]),
            ManaRestriction::only(["Shrine", "Ally"], ["Ally"]),
        ],
        [
            ManaRestriction::spell(["Lesson", "Shrine"]),
            ManaRestriction::only(["Ally"], ["Ally"]),
        ],
    ];
    let [first, second] = pools.map(|classes| {
        let mut mana = Mana::default();
        for restriction in classes {
            mana.add(&Mana::restricted_to(restriction, [0, 0, 0, 1, 0, 0]));
        }
        *game.state.mana_pool_mut(PlayerId(0)) = mana.clone().into();
        game.refresh_priority_actions(PlayerId(0));
        let input = admitted_input(&game, false);
        let viewer = input
            .nodes
            .iter()
            .find(|node| matches!(&node.data, NodeData::Player(row) if row.is_viewer == 1))
            .unwrap();
        let expected = program(&mana).unwrap();
        assert!(viewer.programs.contains(&expected));
        expected
    });
    assert_ne!(first, second);
}

#[test]
fn input_carries_mana_classes_and_timed_cast_and_death_restrictions() {
    use crate::state::{
        card::{GraveyardMover, ReplacementEffect, ReplacementZone},
        mana::{ManaClass, ManaExpiry, ManaRestriction, SpendEffect},
    };

    let player = PlayerId(0);
    let mut game = priority_fixture(&["Gray Ogre"]);
    let ogre = game
        .scenario_force_battlefield(player, "Gray Ogre", true)
        .unwrap();
    let mut mana = Mana::parse("W");
    for class in [
        ManaExpiry::EndOfCombat.into(),
        ManaRestriction::spell(["Lesson"]).into(),
        ManaRestriction::spell(["Ogre"]).into(),
        ManaClass {
            expiry: ManaExpiry::EndOfTurn,
            restriction: Some(ManaRestriction::ExceptNonartifactSpells),
            effect: Some(SpendEffect::CreatureEntersWithPlusOneCounter {
                without_subtype: "Human".into(),
            }),
        },
    ] {
        mana.add(&Mana::of_class(class, [0, 0, 0, 1, 0, 0]));
    }
    *game.state.mana_pool_mut(player) = mana.clone().into();
    let hand = Modification::CastOnlyFromHand;
    let exile = Modification::Replacement(Box::new(ReplacementEffect::GraveyardInstead {
        what: GraveyardMover::ThisPermanent,
        to: ReplacementZone::Exile,
        counter: None,
        linked: false,
    }));
    let affected = game.affected_permanent(ogre).unwrap();
    game.apply_continuous(
        None,
        player,
        [Affected::Player(player)],
        hand.clone(),
        EffectDuration::UntilYourNextTurn,
    );
    game.apply_continuous(
        None,
        player,
        [affected],
        exile.clone(),
        EffectDuration::EndOfTurn,
    );
    game.refresh_priority_actions(player);

    assert_eq!(game.hand_only_until(player), Some(player));
    assert!(game.exiled_if_it_would_die(ogre));
    let viewer = Observation::for_player(&game, player);
    assert_eq!(viewer.agent.restricted_mana.len(), 2);
    assert!(viewer.agent.pooled_mana_classes.iter().any(|class| {
        class.restriction.as_deref() == Some("Ogre spells") && class.mana == [0, 0, 0, 1, 0, 0]
    }));
    let input = project(&game).unwrap().admit().unwrap();
    let affects = links(&input, EdgeKind::Affects.word());
    let [player_node] = input
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(index, node)| {
            matches!(&node.data, NodeData::Player(row) if row.is_viewer == 1).then_some(index)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("expected one viewer");
    };
    assert!(input.nodes[player_node]
        .programs
        .contains(&program(&mana).unwrap()));
    let hand_program = program(&(hand, EffectDuration::UntilYourNextTurn)).unwrap();
    let exile_program = program(&(exile, EffectDuration::EndOfTurn)).unwrap();
    assert!(affects.iter().any(|&(from, to)| {
        to == player_node && input.nodes[from].programs.contains(&hand_program)
    }));
    assert!(affects.iter().any(|&(from, to)| {
        matches!(&input.nodes[to].data, NodeData::Object(row) if row.zone == ZoneType::Battlefield as i32 + 1)
            && input.nodes[from].programs.contains(&exile_program)
    }));
}

#[test]
fn cleaved_spell_keeps_its_printed_mana_value_on_the_stack() {
    use crate::{flow::turn::StepKind, state::player::PlayerConfig};
    use std::collections::BTreeMap;

    let deck = BTreeMap::from([("Forest".into(), 36), ("Dig Up".into(), 4)]);
    let mut game = Game::new(
        vec![
            PlayerConfig::new("a", deck.clone()),
            PlayerConfig::new("b", deck),
        ],
        161,
        false,
    );
    game.keep_opening_hands();
    while game.state.turn.current_step_kind() != StepKind::Main {
        let pass = game
            .action_space()
            .unwrap()
            .actions
            .iter()
            .position(|action| matches!(action, Action::PassPriority { .. }))
            .unwrap();
        game.step(pass).unwrap();
    }

    let caster = game.active_player();
    game.scenario_clear_hand(caster);
    game.scenario_force_card_in_hand(caster, "Dig Up").unwrap();
    *game.state.mana_pool_mut(caster) = Mana::parse("1BBG").into();
    game.scenario_refresh_priority().unwrap();
    let cleave = game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .position(|action| {
            matches!(
                action,
                Action::CastSpell {
                    profile: SpellProfile::Swapped(TextSwap::Cleave),
                    ..
                }
            )
        })
        .unwrap();
    game.step(cleave).unwrap();

    let input = project(&game).unwrap().admit().unwrap();
    let node = input
        .nodes
        .iter()
        .find(|node| matches!(&node.data, NodeData::Object(data) if data.stack_depth == 1))
        .unwrap();
    let NodeData::Object(spell) = &node.data else {
        unreachable!()
    };
    assert!(node.programs.contains(&vec![field("cleave")]));
    assert_eq!(spell.frame.as_ref().unwrap().mana_value, 1);
}

#[test]
fn object_keyword_columns_follow_the_observation_flags() {
    use crate::agent::observation::KEYWORD_COUNT;
    let columns = |card_frames| {
        nodes::columns(card_frames)
            .into_iter()
            .find(|(kind, _)| *kind == nodes::NodeKind::Object.word())
            .unwrap()
            .1
    };
    let base = columns(false);
    let columns = columns(true);
    assert_eq!(base.len(), 20);
    assert_eq!(columns.len(), 47);
    assert_eq!(base, columns[..20]);
    for (index, keyword) in Keyword::ALL[..KEYWORD_COUNT].iter().enumerate() {
        let node = NodeData::Object(ObjectNode::with_frame(
            (0, 0),
            CardFrame::new(&CardTypes::default(), false, Keywords::of(&[*keyword]), 0),
        ));
        let start = columns.len() - KEYWORD_COUNT;
        assert_eq!(columns[start + index].0, keyword.name());
        assert_eq!(
            &node.values()[start..],
            &std::array::from_fn::<_, KEYWORD_COUNT, _>(|flag| i32::from(flag == index)),
        );
    }
}

#[test]
fn input_shows_intervening_flying_grant_when_the_later_removal_expires() {
    use crate::state::{card::CardType, effect::EffectDuration, player::PlayerConfig};
    use std::collections::BTreeMap;

    let owner = PlayerId(0);
    let deck = BTreeMap::from([("Mountain".into(), 36), ("Gray Ogre".into(), 4)]);
    let mut game = Game::new(
        vec![
            PlayerConfig::new("owner", deck.clone()),
            PlayerConfig::new("opponent", deck),
        ],
        613,
        false,
    );
    game.keep_opening_hands();
    let ogre = game
        .scenario_force_battlefield(owner, "Gray Ogre", true)
        .unwrap();
    let affected = game.affected_permanent(ogre).unwrap();
    let flying = Keywords::of(&[Keyword::Flying]);
    for (modification, duration) in [
        (
            Modification::LoseKeywords(flying),
            EffectDuration::Indefinite,
        ),
        (
            Modification::AddKeywords(flying),
            EffectDuration::Indefinite,
        ),
        (
            Modification::LoseKeywords(flying),
            EffectDuration::EndOfTurn,
        ),
    ] {
        game.apply_continuous(None, owner, [affected], modification, duration);
    }
    game.refresh_priority_actions(owner);
    let flying_index = Keyword::ALL
        .iter()
        .position(|&k| k == Keyword::Flying)
        .unwrap();
    let check = |game: &Game, expected_keywords: Keywords, expected_records| {
        let input = project(game).unwrap().admit().unwrap();
        let affects = links(&input, variant("Edge::Affects"));
        assert_eq!(affects.len(), expected_records);
        let object = affects[0].1;
        for (effect, target) in affects {
            assert_eq!(target, object);
            assert!(matches!(input.nodes[effect].data, NodeData::Effect(_)));
        }
        let node = &input.nodes[object];
        let NodeData::Object(data) = &node.data else {
            panic!("active effects must point to the Ogre");
        };
        assert_eq!(
            data.frame.as_ref().unwrap().keywords[flying_index],
            expected_keywords.has(Keyword::Flying)
        );
        let mut characteristics = vec![TextTerm::EffectiveCharacteristics.word()];
        characteristics.extend(
            program(&(
                CardTypes::new([CardType::Creature]).types,
                expected_keywords,
            ))
            .unwrap(),
        );
        assert!(node.programs.contains(&characteristics));
    };
    check(&game, Keywords::default(), 3);
    game.end_turn_effects();
    check(&game, flying, 2);
}

pub(crate) fn check_stack_combat_hit(input: &PolicyInput, victim: Option<PlayerId>) {
    let hits = answers(input, "dealt_combat_damage_to")
        .filter(|edge| matches!(&input.nodes[edge.source].data, NodeData::Effect(data) if data.stack_depth == 1))
        .map(|edge| {
            let NodeData::Player(player) = &input.nodes[edge.target].data else {
                panic!("expected a player as combat damage recipient");
            };
            player.is_viewer == 1
        })
        .collect::<Vec<_>>();
    assert_eq!(hits, victim.map(|seat| seat == input.viewer).as_slice());
}

pub(crate) fn check_division(game: &Game, x: i32, remaining: i32) -> usize {
    let input = admitted_input(game, false);
    assert!(matches!(&input.nodes[input.ask.holder].data, NodeData::Effect(data) if data.x == x));
    assert_eq!(ask_text(&input)[0], AskTerm::Division.word());
    assert_eq!(input.ask.remaining, Some(remaining));
    let [recipient] = answers(&input, "recipient").collect::<Vec<_>>()[..] else {
        panic!("one recipient per division");
    };
    let actions = &game.action_space().unwrap().actions;
    assert_eq!(offers(&input).count(), actions.len());
    for offer in offers(&input) {
        let Action::ChooseMode { mode, .. } = actions[offer.offered.unwrap()] else {
            panic!("expected division amount")
        };
        assert_eq!(offer.literal, number(mode as i32));
    }
    recipient.target
}

pub(crate) fn check_trigger_causes(input: &PolicyInput, event_depths: &[i32]) {
    let ordering = ask_text(input) == [variant("Rule::Triggers")];
    let occurrences: Vec<_> = if ordering {
        offers(input).map(|offer| offer.target).collect()
    } else {
        assert_eq!(ask_text(input), [variant("Rule::Priority")]);
        input
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(node, row)| {
                matches!(&row.data, NodeData::Effect(a) if a.stack_depth > 0).then_some(node)
            })
            .collect()
    };
    assert_eq!(occurrences.len(), event_depths.len());
    let spell = |depth| {
        input
            .nodes
            .iter()
            .position(|row| matches!(&row.data, NodeData::Object(s) if s.stack_depth == depth))
            .unwrap()
    };
    let source = spell(if ordering { 2 } else { 5 });
    let expected: Vec<_> = occurrences
        .iter()
        .copied()
        .zip(event_depths.iter().map(|&depth| spell(depth)))
        .collect();
    let mut causes: Vec<_> = answers(input, "context")
        .map(|edge| (edge.source, edge.target))
        .collect();
    causes.sort_unstable();
    assert_eq!(causes, expected);
    assert_eq!(
        links(input, variant("Edge::Source")),
        occurrences
            .iter()
            .map(|&node| (node, source))
            .collect::<Vec<_>>()
    );
    assert!(occurrences
        .windows(2)
        .all(|pair| input.nodes[pair[0]].programs == input.nodes[pair[1]].programs));
}

fn links(input: &PolicyInput, kind: (u16, i32)) -> Vec<(usize, usize)> {
    let mut pairs: Vec<_> = input
        .edges
        .iter()
        .filter(|edge| edge.kind == kind)
        .map(|edge| (edge.source, edge.target))
        .collect();
    pairs.sort_unstable();
    pairs
}

#[test]
fn radiant_restraints_input_links_the_chosen_player() {
    use crate::{
        flow::{
            decision::Frame,
            proposed_event::{EntryFace, EventBinding, ZoneEntry},
        },
        state::player::PlayerConfig,
    };
    use std::collections::BTreeMap;

    let owner = PlayerId(0);
    let enchanted = PlayerId(1);
    let deck = BTreeMap::from([
        ("Plains".into(), 37),
        ("Radiant Grace".into(), 2),
        ("Gray Ogre".into(), 1),
    ]);
    let mut game = Game::new(
        vec![
            PlayerConfig::new("owner", deck.clone()),
            PlayerConfig::new("opponent", deck),
        ],
        609,
        false,
    );
    game.keep_opening_hands();
    let host = game
        .scenario_force_battlefield(owner, "Gray Ogre", true)
        .unwrap();
    let host = game.permanent_object(host).unwrap();
    let grace = game
        .state
        .latest_objects()
        .find(|(_, card)| card.owner == owner && card.name == "Radiant Grace")
        .unwrap()
        .0;
    let front = game
        .move_object_with_entry(
            game.latest_appearance(grace).unwrap(),
            ZoneType::Battlefield,
            ZoneEntry {
                attached_to: Some(AttachmentTarget::Permanent(host)),
                ..ZoneEntry::default()
            },
        )
        .unwrap()
        .arrival
        .into_id();
    let attachment = EdgeKind::Attached.word();
    game.refresh_priority_actions(owner);
    let input = project(&game).unwrap();
    let pass = game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .position(|action| matches!(action, Action::PassPriority { .. }))
        .unwrap();
    let edge = offers(&input).nth(pass).unwrap();
    assert_eq!(edge.offered, Some(pass));
    assert_eq!(
        (edge.source, edge.target),
        (input.ask.holder, input.ask.holder)
    );
    assert_eq!(
        edge.literal,
        [TextTerm::AnswerTerm.word(), TextTerm::PassPriority.word()]
    );
    let [(aura, creature)] = links(&input, attachment)[..] else {
        panic!("expected one attachment to a creature");
    };
    assert_eq!(
        input.nodes[aura].definition,
        Some(game.state[front].definition_id.0)
    );
    assert_eq!(
        input.nodes[creature].definition,
        Some(game.state[host].definition_id.0)
    );

    let grave = game.move_object(front, ZoneType::Graveyard);
    let restraints = default_content_pack()
        .definition_id("Radiant Restraints")
        .unwrap();
    let entry = game.zone_move_proposal(
        grave,
        ZoneType::Battlefield,
        ZoneEntry {
            face: EntryFace::Transformed,
            ..ZoneEntry::default()
        },
    );
    let mut frame = Frame::new(owner, vec![]);
    frame.batch = Some(game.event_batch(EventBinding::None, [entry]));
    game.run_execution(frame).unwrap();
    game.publish_action_space(game.suspended_decision_action_space().unwrap());
    let input = project(&game).unwrap().admit().unwrap();
    assert_eq!(offers(&input).count(), 2);
    let mut selected = None;
    for (slot, offer) in offers(&input).enumerate() {
        assert_eq!(offer.offered, Some(slot));
        assert_eq!(offer.source, input.ask.holder);
        let Action::ChooseTarget {
            target: Target::Player(seat),
            ..
        } = game.action_space().unwrap().actions[slot]
        else {
            panic!("expected an offer to enchant a player");
        };
        assert!(
            matches!(&input.nodes[offer.target].data, NodeData::Player(player)
            if player.is_viewer == i32::from(seat == owner))
        );
        if seat == enchanted {
            selected = Some(slot);
        }
    }
    game.step(selected.unwrap()).unwrap();
    let input = project(&game).unwrap().admit().unwrap();
    let [(aura, player)] = links(&input, attachment)[..] else {
        panic!("expected one attachment to a player");
    };
    assert_eq!(input.nodes[aura].definition, Some(restraints.0));
    let viewer = game.action_space().unwrap().player.unwrap();
    assert!(matches!(&input.nodes[player].data, NodeData::Player(data)
        if data.is_viewer == i32::from(enchanted == viewer)));

    let object = game
        .state
        .zones
        .zone_objects(ZoneType::Battlefield, owner)
        .iter()
        .copied()
        .find(|&object| game.state[object].definition_id == restraints)
        .unwrap();
    game.move_object(object, ZoneType::Graveyard);
    game.refresh_priority_actions(owner);
    assert!(links(&project(&game).unwrap(), attachment).is_empty());
}

pub(crate) fn check_bonus_mana_choice(
    game: &Game,
    source: ObjectId,
    tapped: ObjectId,
    subject: CardDefId,
) {
    let input = project(game).unwrap();
    let holder = input.ask.holder;
    let mut expected = vec![variant("Effect::AddMana")];
    expected.extend(program(&Mana::parse("UR")).unwrap());
    assert_eq!(ask_text(&input), expected);
    assert_eq!(
        input.nodes[holder].definition,
        Some(game.state[source].definition_id.0)
    );
    let context = |label| {
        let [edge] = answers(&input, label)
            .filter(|edge| edge.source == holder)
            .collect::<Vec<_>>()[..]
        else {
            panic!("expected one {label} answer")
        };
        edge.target
    };
    assert_eq!(
        input.nodes[context("context")].definition,
        Some(game.state[tapped].definition_id.0)
    );
    let payment = &input.nodes[context("payment")];
    assert_eq!(payment.definition, Some(subject.0));
    assert_eq!(
        payment.programs.last(),
        Some(&program(&ManaCost::parse("UR")).unwrap())
    );
    let space = game.action_space().unwrap();
    assert_eq!(offers(&input).count(), 2);
    for (offer, color) in offers(&input).zip(["U", "R"]) {
        let Action::ChooseMode { mode, .. } = space.actions[offer.offered.unwrap()] else {
            panic!("native mana choice");
        };
        assert_eq!(["U", "R"][mode], color);
        assert_eq!((offer.source, offer.target), (holder, holder));
        assert_eq!(offer.literal, program(&Mana::parse(color)).unwrap());
    }
}

pub(crate) fn check_trigger_reference(input: &PolicyInput, definition: CardDefId) {
    let [edge] = answers(input, "context").collect::<Vec<_>>()[..] else {
        panic!("one visible event subject");
    };
    let (source, cause) = (edge.source, edge.target);
    assert_eq!(offers(input).next().unwrap().target, source);
    assert!(matches!(&input.nodes[cause].data, NodeData::Object(card) if card.zone == 0));
    assert_eq!(input.nodes[cause].definition, Some(definition.0));
}

#[test]
fn connive_zero_skips_even_leaders_replacement() {
    use crate::flow::decision::Frame;
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Leader, Super-Genius"]);
    let leader = game
        .scenario_force_battlefield(player, "Leader, Super-Genius", true)
        .unwrap();
    let cursor = game.state.events.len();
    for count in [0, -1] {
        let mut frame = Frame::new(
            player,
            vec![Effect::Connive {
                what: ObjectSelector::Selected,
                count: count.into(),
            }],
        );
        frame
            .scope_mut()
            .selected
            .push(game.permanent_object(leader).unwrap());
        game.run_execution(frame).unwrap();
        assert!(game.state.suspended_decision.is_none());
        assert_eq!(game.state.events.len(), cursor);
        assert!(game
            .state
            .zones
            .zone_objects(ZoneType::Hand, player)
            .is_empty());
    }
}

#[test]
fn connive_cannot_count_a_hidden_nonland_discard() {
    use crate::flow::decision::Frame;
    use crate::state::permanent::CounterKind;
    let player = PlayerId(0);
    for count in [1, 2] {
        let mut game = priority_fixture(&["Library of Leng", "Gray Ogre", "Lightning Bolt"]);
        game.scenario_force_battlefield(player, "Library of Leng", true)
            .unwrap();
        let ogre = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        let bolt = hand_card(&mut game, player, "Lightning Bolt");
        let mut frame = Frame::new(
            player,
            vec![Effect::Connive {
                what: ObjectSelector::Selected,
                count: count.into(),
            }],
        );
        frame
            .scope_mut()
            .selected
            .push(game.permanent_object(ogre).unwrap());
        game.run_execution(frame).unwrap();
        game.publish_action_space(game.suspended_decision_action_space().unwrap());
        step_offer(
            &mut game,
            |a| matches!(a, Action::SelectCard {object,..} if *object == bolt),
        );
        if count == 2 {
            step_offer(&mut game, |a| matches!(a, Action::SelectCard { .. }));
        }
        step_offer(&mut game, |a| matches!(a, Action::ChooseMode { .. }));
        if count == 2 {
            step_offer(&mut game, |a| matches!(a, Action::Decline { .. }));
        }
        assert_eq!(
            game.state.permanents[ogre]
                .as_ref()
                .unwrap()
                .counter_count(CounterKind::PlusOnePlusOne),
            0
        );
    }
}

#[test]
fn two_leaders_keep_a_departed_conniver_in_the_input() {
    let player = PlayerId(0);
    let mut game = priority_fixture(&[
        "Leader, Super-Genius",
        "Sakashima of a Thousand Faces",
        "Red Room Recruit",
    ]);
    let leader = game
        .scenario_force_battlefield(player, "Leader, Super-Genius", true)
        .unwrap();
    let sakashima = hand_card(&mut game, player, "Sakashima of a Thousand Faces");
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse("3U"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == sakashima),
    );
    for _ in 0..2 {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == leader),
    );

    let recruit = hand_card(&mut game, player, "Red Room Recruit");
    let recruit = game.move_object(recruit, ZoneType::Battlefield);
    assert!(game.flush_triggers().is_none());
    assert_eq!(game.state.stack_objects.len(), 1);
    let definition = game.state[recruit].definition_id;
    game.move_object(recruit, ZoneType::Graveyard);
    game.resolve_top_of_stack().unwrap();
    assert!(matches!(
        &game.state.suspended_decision.as_ref().unwrap().decision,
        Decision::OrderReplacement { candidates, .. } if candidates.len() == 2
    ));
    game.publish_action_space(game.suspended_decision_action_space().unwrap());

    let input = project(&game).unwrap().admit().unwrap();
    assert!(ask_text(&input).contains(&EventWord::Connive.word()));
    assert_eq!(offers(&input).count(), 2);
    let subject = &input.nodes[input.ask.holder];
    assert_eq!(subject.definition, Some(definition.0));
    // The prompt names the past battlefield object, not the new graveyard card.
    assert!(matches!(&subject.data, NodeData::Object(card)
        if card.zone == 0 && (card.power, card.toughness) == (1, 2)));

    let event = &mut game
        .state
        .suspended_decision_mut()
        .as_mut()
        .unwrap()
        .execution
        .batch
        .as_mut()
        .unwrap()
        .events[0]
        .event;
    assert!(serde_json::to_value(&*event).unwrap()["Connive"]
        .get("count")
        .is_none());
    let crate::flow::proposed_event::ProposedEvent::Connive { count, .. } = event else {
        unreachable!()
    };
    *count = 3;
    assert_eq!(
        serde_json::to_value(&*event).unwrap()["Connive"]["count"],
        3
    );
    for frames in [false, true] {
        let input = admitted_input(&game, frames);
        assert!(ask_text(&input).contains(&(TokenKind::Integer as u16, 3)));
    }
}

#[test]
fn time_vault_replays_from_opening_hands_through_an_ordinary_skip() {
    let mut setup = GameSetup::from(vec![
        PlayerConfig::new(
            "active",
            BTreeMap::from([("Ancient Tomb".to_owned(), 4), ("Time Vault".to_owned(), 4)]),
        ),
        PlayerConfig::new("opponent", BTreeMap::from([("Island".to_owned(), 40)])),
    ]);
    setup.mana_payment = [ManaPayment::Auto; 2];
    let [mut game, mut replay] = [(); 2].map(|_| {
        let mut game = Game::new(setup.clone(), 161, false);
        game.keep_opening_hands();
        game
    });
    for _ in 0..8 {
        if game.can_cast_sorceries(PlayerId(0)) {
            break;
        }
        replay_choice(&mut game, &mut replay, pass_priority);
    }
    replay_choice(&mut game, &mut replay, |a| {
        matches!(a, Action::PlayLand { .. })
    });
    replay_choice(&mut game, &mut replay, |a| {
        matches!(a, Action::CastSpell { .. })
    });
    for _ in 0..64 {
        let actions = &game.action_space().unwrap().actions;
        if matches!(
            actions.as_slice(),
            [Action::ChooseMode { mode: 0, .. }, Action::Decline { .. }]
        ) {
            break;
        }
        // Play the opponent's Island to stay below the cleanup discard limit.
        let play_land = |a: &Action| matches!(a, Action::PlayLand { .. });
        if actions.iter().any(play_land) {
            replay_choice(&mut game, &mut replay, play_land);
        } else {
            replay_choice(&mut game, &mut replay, pass_priority);
        }
    }
    assert_eq!(game.action_space().unwrap().player, Some(PlayerId(0)));
    assert_eq!(game.state.turn.turn_number, 2);
    for frames in [false, true] {
        let input = admitted_input(&game, frames);
        assert!(ask_text(&input).contains(&EventWord::BeginTurn.word()));
        assert_eq!(offers(&input).count(), 2);
    }
    replay_choice(&mut game, &mut replay, |a| {
        matches!(a, Action::ChooseMode { mode: 0, .. })
    });
    assert_eq!(game.active_player(), PlayerId(1));
    assert_eq!(game.state.turn.turn_number, 3);
}

#[test]
fn turn_skip_choice_preserves_source_across_chained_turns() {
    use crate::flow::turn::ExtraTurn;
    let player = PlayerId(1);
    let mut game = priority_fixture(&["Time Vault", "Time Vault"]);
    let sources = [(); 2].map(|_| {
        let id = game
            .scenario_force_battlefield(player, "Time Vault", true)
            .unwrap();
        game.state.permanents[id].as_mut().unwrap().tapped = true;
        id
    });
    game.state.turn.extra_turns.push(ExtraTurn::plain(player));
    game.process_game_events();
    for _ in 0..32 {
        if game.state.suspended_decision.is_some() {
            break;
        }
        step_offer(&mut game, pass_priority);
    }
    for frames in [false, true] {
        let input = admitted_input(&game, frames);
        assert!(ask_text(&input).contains(&EventWord::BeginExtraTurn.word()));
        assert_eq!(offers(&input).count(), 3);
    }
    assert_eq!(game.action_space().unwrap().actions.len(), 3);
    let mut declined = game.fork_observed();
    step_offer(&mut declined, |a| matches!(a, Action::Decline { .. }));
    assert_eq!(declined.state.turn.extra_turns_begun[player.0], 1);
    let branches = [0, 1].map(|mode| {
        let mut branch = game.fork_unobserved();
        step_offer(
            &mut branch,
            |a| matches!(a, Action::ChooseMode { mode: m, .. } if *m == mode),
        );
        assert_eq!(branch.state.turn.turn_number, 1);
        assert_eq!(branch.state.turn.extra_turns_begun[player.0], 0);
        assert!(sources
            .iter()
            .all(|&id| branch.state.permanents[id].as_ref().unwrap().tapped));
        branch
    });
    assert!(serde_json::to_value(game.public_schedule())
        .unwrap()
        .get("skipped_turn_actions")
        .is_none());
    for viewer in [PlayerId(0), PlayerId(1)] {
        for (branch, id) in branches.iter().zip(sources) {
            let obs = Observation::for_player(branch, viewer);
            let queued = obs
                .continuation
                .iter()
                .find(|frame| frame.kind == crate::agent::continuation::kind::SKIPPED_TURN_ACTION)
                .unwrap();
            let source = branch.state.permanents[id].as_ref().unwrap().id.0 as i32;
            assert_eq!(queued.source.object, Some(source));
            assert_eq!(queued.controller, player.0);
            assert_eq!(queued.mode, Some(0));
            let schedule = branch.public_schedule();
            let [action] = schedule.skipped_turn_actions.as_slice() else {
                panic!("expected one queued action")
            };
            assert_eq!(action.source_id as i32, source);
            assert_eq!(action.player_index, player.0 as u32);
            assert_eq!(
                queued.program_description.as_ref(),
                Some(&action.description)
            );
            assert!(action.description.to_lowercase().contains("untap"));
        }
        for frames in [false, true] {
            let [first, second] = branches.each_ref().map(|branch| {
                let input = project_for_player(branch, viewer, 64, frames)
                    .unwrap()
                    .admit()
                    .unwrap();
                if viewer == player {
                    assert!(ask_text(&input).contains(&EventWord::BeginTurn.word()));
                    assert_eq!(offers(&input).count(), 3);
                }
                input
                    .nodes
                    .iter()
                    .position(|node| {
                        node.programs
                            .iter()
                            .any(|p| p.first() == Some(&TextTerm::SkippedTurnAction.word()))
                    })
                    .unwrap()
            });
            assert_ne!(first, second);
        }
    }
    let [mut branch, _] = branches;
    step_offer(&mut branch, |a| {
        matches!(a, Action::ChooseMode { mode: 0, .. })
    });
    assert_eq!(branch.active_player(), PlayerId(0));
    assert_eq!(branch.state.turn.turn_number, 2);
    assert!(branch.state.turn.skipped_turn_actions.is_none());
    assert_eq!(
        sources
            .iter()
            .filter(|&&id| branch.state.permanents[id].as_ref().unwrap().tapped)
            .count(),
        1
    );
}

#[test]
fn extra_turn_skip_order_projects_in_input_and_text() {
    use crate::{
        flow::turn::{ExtraTurn, PlayerControl},
        state::{
            ability::{Actor, PlayerControlDuration},
            card::{ReplacementEffect, Skipped},
            effect::{Affected, Modification},
        },
    };
    let mut game = priority_fixture(&["Trouble in Pairs", "Ral Zarek, Guest Lecturer"]);
    game.scenario_force_battlefield(PlayerId(1), "Trouble in Pairs", true)
        .unwrap();
    let ral = game
        .scenario_force_battlefield(PlayerId(1), "Ral Zarek, Guest Lecturer", true)
        .unwrap();
    let affected = PlayerId(0);
    // The finishing turn is controlled by the opponent. The affected player
    // must choose their own replacement even when their extra turn is next.
    game.state.push_player_control(PlayerControl {
        player: affected,
        controller: PlayerId(1),
        duration: PlayerControlDuration::NextTurn,
        active: true,
        extra_turn_after: false,
    });
    game.apply_continuous(
        game.permanent_object(ral),
        PlayerId(1),
        [Affected::Player(affected)],
        Modification::replacement(ReplacementEffect::Skip {
            optional: false,
            then: Vec::new(),
            who: Actor::You,
            what: Skipped::Turn,
        }),
        EffectDuration::Indefinite,
    );
    game.state.turn.extra_turns.push(ExtraTurn::plain(affected));
    game.process_game_events();
    while game.state.suspended_decision.is_none() && game.state.turn.turn_number == 1 {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    assert_eq!(game.action_space().unwrap().player, Some(affected));
    // Existing extra-turn prompts retain their canonical hash representation.
    let state = game.state.deterministic_hash_value();
    assert!(state["turn"].get("skipped_turn_actions").is_none());
    assert_eq!(
        state["suspended_decision"]["frame"]["batch"]["events"][0]["event"],
        serde_json::json!({"BeginExtraTurn": {"player": 0}})
    );
    let input = project(&game).unwrap().admit().unwrap();
    assert!(ask_text(&input).contains(&EventWord::BeginExtraTurn.word()));
    assert_eq!(offers(&input).count(), 2);
    let mut frames = game.continuation_frames(affected);
    game.project_effect_execution(&game.view(affected).unwrap(), &mut frames, true)
        .unwrap();
    assert!(frames
        .iter()
        .flat_map(|frame| &frame.effect_execution_summary)
        .any(|line| line == "Pending: player 0 begins an extra turn."));
}

#[test]
fn mill_replacement_order_projects_in_input() {
    use crate::{
        flow::decision::Frame,
        state::{
            ability::{Actor, Effect},
            card::ReplacementEffect,
        },
    };
    let mut game = priority_fixture(&["The Water Crystal"]);
    let crystal = game
        .scenario_force_battlefield(PlayerId(0), "The Water Crystal", true)
        .unwrap();
    let object = game.permanent_object(crystal).unwrap();
    game.state[object]
        .replacement_effects
        .push(ReplacementEffect::ModifyMill {
            who: Actor::AnyPlayer,
            multiplier: 2,
            additional: 0,
        });
    game.process_game_events();
    let opponent = PlayerId(1);
    let mut frame = Frame::new(opponent, vec![Effect::mill(3)]);
    frame.bind_source(Some(object), Some(object));
    game.run_execution(frame).unwrap();
    assert!(matches!(
        &game.state.suspended_decision.as_ref().unwrap().decision,
        Decision::OrderReplacement { player, candidates }
            if *player == opponent && candidates.len() == 2
    ));
    game.publish_action_space(game.suspended_decision_action_space().unwrap());

    let input = project(&game).unwrap().admit().unwrap();
    assert!(ask_text(&input).contains(&EventWord::Mill.word()));
    assert_eq!(offers(&input).count(), 2);
    let viewer = opponent;
    let mut frames = game.continuation_frames(viewer);
    game.project_effect_execution(&game.view(viewer).unwrap(), &mut frames, true)
        .unwrap();
    let mill = (
        crate::policy_input::TokenKind::Text as u16,
        crate::cards::tokens::name_value("mill"),
    );
    let frame = frames
        .iter()
        .find(|frame| frame.effect_execution.contains(&mill))
        .expect("a frame projects the pending mill");
    assert!(frame
        .effect_execution_summary
        .iter()
        .any(|line| line == "Pending: player 1 mills 3 cards."));
}

/// A destruction stays proposed while a shield counter and a regeneration
/// shield compete to replace it (CR 616.1), and both projections read it.
#[test]
fn destruction_replacement_order_projects_in_input_and_text() {
    use crate::{
        flow::decision::Frame,
        state::{
            ability::{Effect, ObjectSelector},
            card::ReplacementEffect,
            effect::{EffectDuration, Modification},
            permanent::CounterKind,
        },
    };
    let mut game = priority_fixture(&["Gray Ogre"]);
    let ogre = game
        .scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
        .unwrap();
    let object = game.permanent_object(ogre).unwrap();
    assert!(game.change_counters(ogre, CounterKind::Shield, 1).unwrap());
    let affected = game.affected_permanent(ogre).unwrap();
    game.apply_continuous(
        None,
        PlayerId(0),
        [affected],
        Modification::replacement(ReplacementEffect::Regenerate),
        EffectDuration::EndOfTurn,
    );
    game.process_game_events();
    let mut frame = Frame::new(
        PlayerId(1),
        vec![Effect::Destroy {
            cant_regenerate: false,
            what: ObjectSelector::This,
        }],
    );
    frame.bind_source(Some(object), Some(object));
    game.run_execution(frame).unwrap();
    assert!(matches!(
        &game.state.suspended_decision.as_ref().unwrap().decision,
        Decision::OrderReplacement { player, candidates }
            if *player == PlayerId(0) && candidates.len() == 2
    ));
    game.publish_action_space(game.suspended_decision_action_space().unwrap());

    let input = project(&game).unwrap().admit().unwrap();
    assert!(ask_text(&input).contains(&EventWord::Destroy.word()));
    assert_eq!(offers(&input).count(), 2);
    let mut frames = game.continuation_frames(PlayerId(0));
    game.project_effect_execution(&game.view(PlayerId(0)).unwrap(), &mut frames, true)
        .unwrap();
    assert!(frames
        .iter()
        .flat_map(|frame| &frame.effect_execution_summary)
        .any(|line| line.ends_with("would be destroyed.")));
}

#[test]
fn adventure_replacement_order_projects_in_input() {
    use crate::state::{card::SpellProfile, permission::LeaveStack, stack_object::StackObject};
    let (active, opponent) = (PlayerId(0), PlayerId(1));
    let mut game = priority_fixture(&["Giant Killer", "Steel Hellkite"]);
    let ogre = game
        .scenario_force_battlefield(opponent, "Steel Hellkite", true)
        .unwrap();
    let killer = hand_card(&mut game, active, "Giant Killer");
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse("2W"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, profile: SpellProfile::Adventure, .. } if *object == killer),
    );
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == ogre),
    );
    // A competing stack-departure replacement orders against the Adventure exile (CR 616.1).
    for item in &mut game.state.stack_objects {
        if let StackObject::Spell(spell) = item {
            spell.leave_stack = LeaveStack::ExileInsteadOfGraveyard;
        }
    }
    for _ in 0..2 {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    assert!(matches!(
        &game.state.suspended_decision.as_ref().unwrap().decision,
        Decision::OrderReplacement { candidates, .. } if candidates.len() == 2
    ));
    game.publish_action_space(game.suspended_decision_action_space().unwrap());

    let input = project(&game).unwrap().admit().unwrap();
    assert_eq!(offers(&input).count(), 2);
    let viewer = game
        .state
        .suspended_decision
        .as_ref()
        .unwrap()
        .decision
        .player();
    let mut frames = game.continuation_frames(viewer);
    game.project_effect_execution(&game.view(viewer).unwrap(), &mut frames, true)
        .unwrap();
    let token = (
        crate::policy_input::TokenKind::Variant as u16,
        crate::cards::tokens::name_value("ReplacementEffect::AdventureExile"),
    );
    assert!(frames
        .iter()
        .any(|frame| frame.effect_execution.contains(&token)));
}

/// CR 702.174d: a gift whose delivery waits on a replacement order projects
/// the suspended `GaveGift` completion under both card-frame layouts.
#[test]
fn gift_completion_projects_while_the_delivery_order_is_pending() {
    use crate::state::{
        ability::{Actor, Effect},
        card::ReplacementEffect,
    };
    let (active, opponent) = (PlayerId(0), PlayerId(1));
    let mut game = priority_fixture(&["Dawn's Truce", "Gray Ogre", "Gray Ogre"]);
    for _ in 0..2 {
        let ogre = game
            .scenario_force_battlefield(opponent, "Gray Ogre", true)
            .unwrap();
        let object = game.state.permanents[ogre].as_ref().unwrap().object;
        game.state[object].replacement_effects = vec![ReplacementEffect::DrawInstead {
            who: Actor::You,
            except_first_in_draw_step: false,
            effects: vec![Effect::gain_life(1)],
        }];
    }
    let truce = hand_card(&mut game, active, "Dawn's Truce");
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse("1W"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == truce),
    );
    for _ in 0..8 {
        let space = game.action_space().unwrap();
        if game
            .state
            .suspended_decision
            .as_ref()
            .is_some_and(|d| matches!(d.decision, Decision::OrderReplacement { .. }))
        {
            break;
        }
        let slot = space
            .actions
            .iter()
            .position(|a| matches!(a, Action::ChooseMode { mode: 0, .. }))
            .or_else(|| {
                space
                    .actions
                    .iter()
                    .position(|a| matches!(a, Action::PassPriority { .. }))
            })
            .unwrap_or(0);
        game.step(slot).unwrap();
    }
    assert!(matches!(
        &game.state.suspended_decision.as_ref().unwrap().decision,
        Decision::OrderReplacement { .. }
    ));
    game.publish_action_space(game.suspended_decision_action_space().unwrap());
    let viewer = game
        .state
        .suspended_decision
        .as_ref()
        .unwrap()
        .decision
        .player();
    let token = (
        crate::policy_input::TokenKind::Variant as u16,
        crate::cards::tokens::name_value("GameEvent::GaveGift"),
    );
    for card_frames in [false, true] {
        let input = project(&game).unwrap().admit().unwrap();
        assert!(offers(&input).count() >= 2);
        let mut frames = game.continuation_frames(viewer);
        game.project_effect_execution(&game.view(viewer).unwrap(), &mut frames, card_frames)
            .unwrap();
        if card_frames {
            assert!(frames
                .iter()
                .any(|frame| frame.effect_execution.contains(&token)));
        }
    }
}

pub(crate) fn check_resolving_ability(game: &Game, stack_slot: usize, definition: CardDefId) {
    let input = project(game).unwrap().admit().unwrap();
    let [edge] = answers(&input, "ability").collect::<Vec<_>>()[..] else {
        panic!("one link from the prompt to the ability");
    };
    assert_eq!(edge.source, input.ask.holder);
    let ability = &input.nodes[edge.target];
    assert!(matches!(
        &ability.data,
        NodeData::Effect(effect) if effect.stack_depth == (stack_slot + 1) as i32
    ));
    assert_eq!(ability.definition, Some(definition.0));
    assert!(input.edges.iter().any(|link| {
        link.source == edge.target
            && link.kind == EdgeKind::Source.word()
            && input.nodes[link.target].definition == ability.definition
    }));
}

pub(crate) fn check_execution_choice(
    game: &Game,
    case: &str,
    choice: i32,
    first: PermanentId,
    second: PermanentId,
) -> PolicyInput {
    let input = project(game).unwrap().admit().unwrap();
    let holder = input.ask.holder;
    let viewer = game.action_space().unwrap().player.unwrap();
    let words = vocabulary_words();
    let columns: std::collections::HashMap<_, _> = nodes::columns(true).into_iter().collect();
    for node in &input.nodes {
        let kind = node.data.kind().word();
        assert!(words.contains(&kind));
        for text in &node.programs {
            for missing in crate::agent::record_vocabulary::missing_program_tokens(text) {
                assert!(words.contains(&missing), "{case}: unadmitted {missing:?}");
            }
        }
        assert_eq!(node.data.values().len(), columns[&kind].len());
    }
    assert_eq!(ask_text(&input)[0], variant("Effect::ChooseOne"));
    let [empty, gain] = offers(&input).collect::<Vec<_>>()[..] else {
        panic!("two native mode offers")
    };
    for (offer, effects) in [(empty, vec![]), (gain, vec![Effect::gain_life(2)])] {
        assert_eq!(offer.literal, program(&effects).unwrap());
        assert_eq!((offer.source, offer.target), (holder, holder));
    }
    let link = |source, label| {
        let mut matching = answers(&input, label).filter(|edge| edge.source == source);
        let edge = matching.next().expect("missing public operand");
        assert!(matching.next().is_none());
        edge
    };
    let (node, proposed) = if matches!(case, "counter_cause" | "token_count") {
        (
            link(holder, "resolving").target,
            Some(&ask_text(&input)[1..]),
        )
    } else {
        (holder, None)
    };
    let resolving = &input.nodes[node];
    assert!(matches!(&resolving.data, NodeData::Effect(_)));
    let subject = if choice == 0 { first } else { second };
    // Join the exact battlefield occurrence. Both Gray Ogres have the same printing.
    let permanent_node = |id| {
        let ids = [viewer, game.next_player(viewer)]
            .into_iter()
            .flat_map(|seat| game.iter_battlefield_including_phased_out(seat));
        let nodes = input.nodes
            .iter()
            .enumerate()
            .filter(|(_, r)| matches!(&r.data, NodeData::Object(o) if o.zone == crate::state::zone::ZoneType::Battlefield as i32 + 1));
        ids.zip(nodes)
            .find_map(|(p, (node, _))| (p == id).then_some(node))
            .unwrap()
    };
    let mut branch = game.clone();
    let action = branch.action_space().unwrap().actions[empty.offered.unwrap()].clone();
    branch.execute_decision_action(&action).unwrap();
    match case {
        "selected" => {
            assert_eq!(link(node, "selected").target, permanent_node(subject));
            assert_eq!(
                resolving.programs[0],
                program(&[Effect::Tap {
                    what: ObjectSelector::Selected
                }])
                .unwrap()
            );
            assert!(branch.state.permanents[subject].as_ref().unwrap().tapped);
        }
        "iteration" => {
            let edge = link(node, "remaining");
            assert_eq!(edge.target, permanent_node(subject));
            let span = edge.span.as_ref().unwrap();
            assert_eq!(edge.slot, 0);
            assert_eq!(
                resolving.programs[span.text][span.start..span.end],
                program(&[Effect::Tap {
                    what: ObjectSelector::Targets
                }])
                .unwrap()
            );
            assert!(branch.state.permanents[subject].as_ref().unwrap().tapped);
        }
        "completion" => {
            let word = if choice == 0 {
                "GameEvent::Scried"
            } else {
                "GameEvent::Surveilled"
            };
            assert!(resolving
                .programs
                .contains(&vec![(TokenKind::Variant as u16, name_value(word))]));
            assert!(
                matches!(&input.nodes[link(node, "player").target].data, NodeData::Player(p) if p.is_viewer == 1)
            );
            assert!(branch.drain_events().iter().any(|e| match e {
                GameEvent::Scried { player, .. } => choice == 0 && *player == viewer,
                GameEvent::Surveilled { player } => choice == 1 && *player == viewer,
                _ => false,
            }));
        }
        "counter_cause" => {
            assert_eq!(holder, permanent_node(first));
            let cause = if choice == 0 {
                EventCause::Effect
            } else {
                EventCause::TurnAction
            };
            let mut terms = vec![EventWord::CounterChange.word()];
            terms.extend(program(&(CounterKind::PlusOnePlusOne, 1, cause, false)).unwrap());
            assert_eq!(proposed.unwrap(), terms);
            assert_eq!(
                branch.state.permanents[first]
                    .as_ref()
                    .unwrap()
                    .counter_count(CounterKind::PlusOnePlusOne),
                1
            );
        }
        "token_count" => {
            assert!(matches!(&input.nodes[holder].data, NodeData::Player(p) if p.is_viewer == 1));
            let food = default_content_pack().token_id("token.food").unwrap();
            assert_eq!(
                proposed.unwrap(),
                [
                    EventWord::CreateTokens.word(),
                    (TokenKind::DefinitionRef as u16, food.0 as i32),
                    (TokenKind::Integer as u16, choice + 1)
                ]
            );
            assert_eq!(
                branch.iter_battlefield_permanents(viewer).count(),
                (choice + 1) as usize
            );
        }
        "departed_source" => {
            assert_eq!(
                resolving.definition,
                default_content_pack()
                    .definition_id("Gray Ogre")
                    .map(|id| id.0)
            );
            let value = ObjectSelector::This.property(ObjectProperty::Power, Aggregate::Sum);
            assert!(resolving
                .programs
                .contains(&program(&(value, 2 + choice)).unwrap()));
            assert_eq!(
                branch.state.players[viewer.0].life - game.state.players[viewer.0].life,
                2 + choice
            );
        }
        _ => panic!("unknown execution witness {case}"),
    }
    input
}

#[test]
fn stargaze_policy_shows_only_the_inspected_prefix_to_the_caster() {
    use crate::flow::game::CastChoices;

    let player = PlayerId(0);
    for (n, x) in [(2, 3), (3, 2), (5, 2)] {
        let mut game = priority_fixture(&["Stargaze", "Plains", "Forest", "Mountain", "Swamp"]);
        let spell = hand_card(&mut game, player, "Stargaze");
        let mut top = Vec::new();
        for id in game.library_from_top(player).collect::<Vec<_>>() {
            let definition = game.state[id].definition_id.0;
            if top.len() < n && !top.contains(&definition) {
                top.push(definition);
            } else {
                game.move_object(id, ZoneType::Exile);
            }
        }
        game.announce_spell_on_stack(
            player,
            spell,
            CastChoices {
                x,
                ..Default::default()
            },
        )
        .unwrap();
        game.resolve_top_of_stack().unwrap();
        game.publish_action_space(game.suspended_decision_action_space().unwrap());
        step_offer(&mut game, |a| matches!(a, Action::SelectCard { .. }));

        assert_eq!(top.len(), n);
        top.truncate(2 * usize::from(x));
        for (viewer, expected) in [(player, top.as_slice()), (PlayerId(1), &[])] {
            for frames in [false, true] {
                let input = project_for_player(&game, viewer, 64, frames)
                    .unwrap()
                    .admit()
                    .unwrap();
                let inspected: Vec<_> = answers(&input, "looked")
                    .map(|edge| (edge.slot, input.nodes[edge.target].definition.unwrap()))
                    .collect();
                assert_eq!(
                    inspected,
                    expected.iter().copied().enumerate().collect::<Vec<_>>()
                );
                let visible = input.nodes.iter().filter(|node| {
                    matches!(&node.data, NodeData::Object(row) if row.zone == ZoneType::Library as i32 + 1)
                        && node.definition.is_some()
                }).count();
                assert_eq!(visible, expected.len());
            }
        }
    }
}

/// A selection from cards already looked at or revealed in the same
/// instruction shows those cards as the chooser's inspected pool, as a
/// `LibraryTop` look does.
#[test]
fn nested_library_selections_show_their_looked_at_pool() {
    use crate::state::{
        ability::EffectValue, card::CardType, player::PlayerConfig, predicate::CardPredicate,
    };
    use std::collections::BTreeMap;

    let looked = |game: &Game| {
        let input = project(game).unwrap().admit().unwrap();
        assert_eq!(input.viewer, PlayerId(0));
        answers(&input, "looked").count()
    };
    let deck = BTreeMap::from([
        ("Gray Ogre".into(), 10),
        ("Lightning Bolt".into(), 10),
        ("Memories Returning".into(), 4),
        ("Mountain".into(), 16),
    ]);
    let new_game = || {
        let mut game = Game::new(
            vec![
                PlayerConfig::new("p0", deck.clone()),
                PlayerConfig::new("p1", deck.clone()),
            ],
            401_2,
            false,
        );
        game.keep_opening_hands();
        game
    };
    let in_hand = |game: &Game, name: &str| {
        game.state
            .latest_objects()
            .find(|(id, object)| {
                object.owner == PlayerId(0)
                    && object.name == name
                    && game.state.zones.zone_of(*id) == Some(ZoneType::Hand)
            })
            .map(|(id, _)| id)
    };

    // Memories Returning: every pick chooses from the publicly revealed pool.
    let mut game = new_game();
    game.scenario_force_card_in_hand(PlayerId(0), "Memories Returning")
        .unwrap();
    let spell = in_hand(&game, "Memories Returning").unwrap();
    game.announce_spell_on_stack(PlayerId(0), spell, Default::default())
        .unwrap();
    game.resolve_top_of_stack().unwrap();
    game.publish_action_space(game.suspended_decision_action_space().unwrap());
    assert_eq!(looked(&game), 5, "the caster's first pick");
    step_offer(&mut game, |a| matches!(a, Action::SelectCard { .. }));
    step_offer(&mut game, |a| matches!(a, Action::SelectCard { .. }));
    assert_eq!(game.action_space().unwrap().player, Some(PlayerId(0)));
    assert_eq!(looked(&game), 3, "the caster's second pick");

    // A Choco-shaped look: decline the hand card, then choose lands from
    // the same three privately looked-at cards.
    let mut game = new_game();
    game.scenario_force_card_in_hand(PlayerId(0), "Lightning Bolt")
        .unwrap();
    let vessel = in_hand(&game, "Lightning Bolt").unwrap();
    let rest = || Effect::move_to(ObjectSelector::Unselected, ZoneType::Graveyard);
    let lands = Effect::select_cards(
        ObjectSelector::Unselected,
        CardPredicate::card_type(CardType::Land),
        0,
        ObjectSelector::Unselected.count(),
        vec![rest()],
        vec![rest()],
    );
    game.state[vessel].spell_effects = vec![Effect::select_cards(
        ObjectSelector::LibraryTop(Box::new(EffectValue::Fixed(3))),
        CardPredicate::default(),
        0,
        1.into(),
        vec![lands.clone()],
        vec![lands],
    )]
    .into();
    game.announce_spell_on_stack(PlayerId(0), vessel, Default::default())
        .unwrap();
    game.resolve_top_of_stack().unwrap();
    game.publish_action_space(game.suspended_decision_action_space().unwrap());
    assert_eq!(looked(&game), 3, "the hand pick");
    step_offer(&mut game, |a| matches!(a, Action::Decline { .. }));
    let stage = &game.state.suspended_decision.as_ref().unwrap().decision;
    assert!(matches!(
        stage,
        crate::flow::decision::Decision::SelectObjects {
            from: Some(crate::flow::decision::SelectionDomain::LibraryPool(_)),
            ..
        }
    ));
    assert_eq!(looked(&game), 3, "the land pick");
}

/// Resolves a "different powers" pick over three library cards and returns
/// the projected input; `if_declined` is what an empty pick does instead.
fn distinct_powers_input(if_declined: Vec<Effect>) -> PolicyInput {
    use crate::state::{ability::EffectValue, player::PlayerConfig, predicate::CardPredicate};
    use std::collections::BTreeMap;

    let deck = BTreeMap::from([
        ("Gray Ogre".into(), 10),
        ("Lightning Bolt".into(), 10),
        ("Mountain".into(), 20),
    ]);
    let mut game = Game::new(
        vec![
            PlayerConfig::new("p0", deck.clone()),
            PlayerConfig::new("p1", deck),
        ],
        401_3,
        false,
    );
    game.keep_opening_hands();
    game.scenario_force_card_in_hand(PlayerId(0), "Lightning Bolt")
        .unwrap();
    let vessel = game
        .state
        .latest_objects()
        .find(|(id, object)| {
            object.owner == PlayerId(0)
                && object.name == "Lightning Bolt"
                && game.state.zones.zone_of(*id) == Some(ZoneType::Hand)
        })
        .map(|(id, _)| id)
        .unwrap();
    game.state[vessel].spell_effects = vec![Effect::SelectObjects {
        may: false,
        distinct_names: false,
        distinct_powers: true,
        random: false,
        from: ObjectSelector::LibraryTop(Box::new(EffectValue::Fixed(3))),
        predicate: Box::new(CardPredicate::default()),
        max_total_mana_value: None,
        exact_mana_value: None,
        slots: Vec::new(),
        max_mana_value: None,
        min: 0,
        max: EffectValue::Fixed(2),
        effects: Vec::new(),
        if_declined,
        slot_per_color: false,
    }]
    .into();
    game.announce_spell_on_stack(PlayerId(0), vessel, Default::default())
        .unwrap();
    game.resolve_top_of_stack().unwrap();
    game.publish_action_space(game.suspended_decision_action_space().unwrap());
    project(&game).unwrap().admit().unwrap()
}

/// "Different powers" picks ask with the `distinct_powers` word, not the
/// plain card-selection one.
#[test]
fn distinct_powers_selection_asks_with_its_own_word() {
    let input = distinct_powers_input(Vec::new());
    assert!(ask_text(&input).contains(&AskTerm::DistinctPowers.word()));
    assert!(!ask_text(&input).contains(&AskTerm::SelectCards.word()));
}

/// Declining a "different powers" pick (CR 608.2d "up to") runs `if_declined`,
/// so the Decline offer must encode it rather than the take effects.
#[test]
fn distinct_powers_decline_encodes_if_declined() {
    use crate::state::ability::{EffectValue, PlayerSelector};
    let plain = distinct_powers_input(Vec::new());
    let declined = distinct_powers_input(vec![Effect::DrawCards {
        who: PlayerSelector::You,
        count: EffectValue::Fixed(1),
    }]);
    assert_ne!(
        plain
            .nodes
            .iter()
            .map(|n| n.programs.clone())
            .collect::<Vec<_>>(),
        declined
            .nodes
            .iter()
            .map(|n| n.programs.clone())
            .collect::<Vec<_>>(),
        "the Decline offer carries the if_declined program"
    );
}

#[test]
fn zenos_input_links_chosen_permanent() {
    use crate::state::permanent::ValueChoice;
    use std::sync::Arc;

    let mut game = priority_fixture(&["Zenos yae Galvus", "Gray Ogre"]);
    let zenos = game
        .scenario_force_battlefield(PlayerId(0), "Zenos yae Galvus", true)
        .unwrap();
    let ogre = game
        .scenario_force_battlefield(PlayerId(1), "Gray Ogre", true)
        .unwrap();
    let zenos_def = game.state[game.permanent_object(zenos).unwrap()]
        .definition_id
        .0;
    let ogre_obj = game.permanent_object(ogre).unwrap();
    let ogre_def = game.state[ogre_obj].definition_id.0;

    game.refresh_priority_actions(PlayerId(0));
    let before = project(&game).unwrap().admit().unwrap();
    assert_eq!(
        answers(&before, "chosen").count(),
        0,
        "no chosen-permanent edge before Zenos records a choice"
    );

    game.state.permanents[zenos].as_mut().unwrap().chosen =
        Some(Arc::new(ValueChoice::Objects(vec![ogre_obj])));
    let after = project(&game).unwrap().admit().unwrap();
    let edges: Vec<_> = answers(&after, "chosen").collect();
    assert_eq!(
        edges.len(),
        1,
        "policy input emits a chosen edge from Zenos to its chosen creature"
    );
    assert_eq!(after.nodes[edges[0].source].definition, Some(zenos_def));
    assert_eq!(after.nodes[edges[0].target].definition, Some(ogre_def));
}

#[test]
fn secret_permanent_choice_is_private_and_sampled_from_its_domain() {
    use crate::{
        flow::decision::Frame,
        state::{card::ValueChoiceKind, permanent::ValueChoice},
    };
    let chooser = PlayerId(0);
    let other = PlayerId(1);
    let mut root = priority_fixture_with_decklists(
        &["Gray Ogre", "Forest", "Mountain", "Plains", "Swamp"],
        DecklistMode::Open,
    );
    let ogre = root
        .scenario_force_battlefield(chooser, "Gray Ogre", true)
        .unwrap();
    root.draw_cards(chooser, 3);
    let without_secret = root.clone();
    let source = root.permanent_object(ogre);
    let mut frame = Frame::new(
        chooser,
        vec![Effect::ChooseValue {
            secret: true,
            random: false,
            kind: ValueChoiceKind::CreatureTypes(vec!["Human", "Merfolk", "Goblin"]),
            effects: vec![Effect::RememberChoice {
                on: ObjectSelector::This,
            }],
        }],
    );
    frame.bind_source(source, source);
    root.run_execution(frame).unwrap();
    root.publish_action_space(root.suspended_decision_action_space().unwrap());
    let choose = |row| {
        let mut game = root.clone();
        step_offer(
            &mut game,
            |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == row),
        );
        game
    };
    let human = choose(0);
    let goblin = choose(2);
    let answer = |game: &Game| {
        Observation::for_player(game, chooser).agent_permanents[0]
            .chosen
            .clone()
    };
    assert_eq!(
        answer(&human),
        Some(ValueChoice::CreatureType("Human".into()))
    );
    assert_eq!(
        answer(&goblin),
        Some(ValueChoice::CreatureType("Goblin".into()))
    );
    assert_ne!(
        human.state.deterministic_hash(),
        goblin.state.deterministic_hash()
    );
    assert_same_view(&human, &goblin, other);
    for frames in [false, true] {
        let input = |game| project_for_player(game, chooser, 64, frames).unwrap();
        assert_ne!(input(&human), input(&goblin));
    }
    check_sampled_views(&human, chooser);
    let deal = |game: &Game| {
        [ZoneType::Hand, ZoneType::Library]
            .into_iter()
            .flat_map(|zone| {
                [chooser, other].into_iter().flat_map(move |player| {
                    game.state
                        .zones
                        .zone_objects(zone, player)
                        .iter()
                        .map(|&id| game.state[id].definition_id)
                })
            })
            .collect::<Vec<_>>()
    };
    let mut seen = std::collections::BTreeSet::new();
    for seed in 0..24 {
        let sample = |game: &Game| {
            let mut branch = game.clone();
            branch.determinize(other, seed).unwrap();
            (answer(&branch), deal(&branch))
        };
        let world = |game: &Game| {
            let branch = PossibleWorldSpace::for_viewer(game, other)
                .materialize_index(game, 0, seed, MaterializeMode::PreserveViewerRoot)
                .unwrap();
            (answer(&branch), deal(&branch))
        };
        let (_, baseline_deal) = sample(&without_secret);
        let (chosen, human_deal) = sample(&human);
        let (goblin_chosen, goblin_deal) = sample(&goblin);
        assert_eq!(human_deal, baseline_deal);
        assert_eq!(goblin_deal, baseline_deal);
        assert_eq!(chosen, goblin_chosen);
        let (_, baseline_world_deal) = world(&without_secret);
        assert_eq!(world(&human), (chosen.clone(), baseline_world_deal.clone()));
        assert_eq!(world(&goblin), (chosen.clone(), baseline_world_deal));
        let Some(ValueChoice::CreatureType(name)) = chosen else {
            panic!("missing type")
        };
        seen.insert(name);
    }
    assert_eq!(seen.len(), 3);
}

#[test]
fn every_permanent_entry_choice_changes_input() {
    use crate::state::{
        mana::Color,
        permanent::{Parity, ValueChoice},
    };
    use std::sync::Arc;

    let mut game = priority_fixture(&["Zenos yae Galvus", "Gray Ogre"]);
    let zenos = game
        .scenario_force_battlefield(PlayerId(0), "Zenos yae Galvus", true)
        .unwrap();
    let ogre = game
        .scenario_force_battlefield(PlayerId(1), "Gray Ogre", true)
        .unwrap();
    let ogre_obj = game.permanent_object(ogre).unwrap();
    game.refresh_priority_actions(PlayerId(0));

    let baseline = project(&game).unwrap().admit().unwrap();
    let base_programs: Vec<_> = baseline.nodes.iter().map(|n| n.programs.clone()).collect();
    let base_edges: Vec<_> = baseline
        .edges
        .iter()
        .map(|e| (e.source, e.target, e.kind, e.label.map(AnswerLabel::word)))
        .collect();

    let witnesses = [
        ValueChoice::Color(Color::Red),
        ValueChoice::CreatureType("Ogre".into()),
        ValueChoice::CardName("Gray Ogre".into()),
        ValueChoice::Opponent(PlayerId(1)),
        ValueChoice::Parity(Parity::Odd),
        ValueChoice::CardType(crate::state::card::CardType::Artifact),
        ValueChoice::BasicLandType("Island".into()),
        ValueChoice::Objects(vec![ogre_obj]),
        ValueChoice::Number(2),
        ValueChoice::AnchorWord("Abzan".into()),
    ];
    for choice in witnesses {
        #[deny(unreachable_patterns)]
        let permanent_carried = match &choice {
            ValueChoice::Color(_)
            | ValueChoice::CreatureType(_)
            | ValueChoice::CardName(_)
            | ValueChoice::Opponent(_)
            | ValueChoice::Player(_)
            | ValueChoice::Parity(_)
            | ValueChoice::CardType(_)
            | ValueChoice::BasicLandType(_)
            | ValueChoice::AnchorWord(_)
            | ValueChoice::Number(_)
            | ValueChoice::Objects(_) => true,
        };
        if !permanent_carried {
            continue;
        }
        game.state.permanents[zenos].as_mut().unwrap().chosen = Some(Arc::new(choice.clone()));
        let input = project(&game).unwrap().admit().unwrap();
        let programs: Vec<_> = input.nodes.iter().map(|n| n.programs.clone()).collect();
        let edges: Vec<_> = input
            .edges
            .iter()
            .map(|e| (e.source, e.target, e.kind, e.label.map(AnswerLabel::word)))
            .collect();
        assert!(
            programs != base_programs || edges != base_edges,
            "EntryChoice::{choice:?} must reach the admitted PolicyInput"
        );
    }
}

/// Nullhide Ferox's any-player activation (CR 602.2) is the opponent's own
/// offer: in both card layouts the input is the opponent's and carries an
/// activation action, and it does not appear when the opponent cannot pay.
#[test]
fn nullhide_ferox_activation_is_an_offer_in_the_opponents_input() {
    use crate::agent::action::ActionType;
    let mut game = priority_fixture(&["Nullhide Ferox"]);
    game.scenario_force_battlefield(PlayerId(0), "Nullhide Ferox", true)
        .unwrap();
    game.scenario_refresh_priority().unwrap();
    step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    assert_eq!(game.action_space().unwrap().player, Some(PlayerId(1)));
    let activations = |game: &Game, card_frames: bool| {
        let input = project_for_player(game, PlayerId(1), 64, card_frames).unwrap();
        input.clone().admit().unwrap();
        assert_eq!(input.viewer, PlayerId(1));
        input
            .action_metadata
            .iter()
            .filter(|(kind, _)| *kind == ActionType::PriorityActivateAbility as i32)
            .count()
    };
    for card_frames in [false, true] {
        assert_eq!(activations(&game, card_frames), 0, "opponent has no mana");
    }
    game.state.players[1].mana_pool.add(&Mana::parse("2"), None);
    game.scenario_refresh_priority().unwrap();
    for card_frames in [false, true] {
        assert_eq!(activations(&game, card_frames), 1, "frames={card_frames}");
    }
}

/// True-Name Nemesis's chosen player (CR 702.16a) reaches the input as an
/// Answers edge to that player's node, and choosing yourself differs from
/// choosing the opponent.
#[test]
fn true_name_nemesis_chosen_player_is_an_answer_edge_to_that_seat() {
    use crate::state::permanent::ValueChoice;
    use std::sync::Arc;

    let mut game = priority_fixture(&["True-Name Nemesis"]);
    let nemesis = game
        .scenario_force_battlefield(PlayerId(0), "True-Name Nemesis", true)
        .unwrap();
    game.refresh_priority_actions(PlayerId(0));
    let answered = |game: &mut Game, seat: usize, card_frames: bool| {
        game.state.permanents[nemesis].as_mut().unwrap().chosen =
            Some(Arc::new(ValueChoice::Player(PlayerId(seat))));
        let input = project_with_offer_limit(game, usize::MAX, card_frames)
            .unwrap()
            .admit()
            .unwrap();
        let edges: Vec<_> = answers(&input, "opponent")
            .map(|edge| (edge.source, edge.target))
            .collect();
        assert_eq!(edges.len(), 1, "one chosen-player edge for seat {seat}");
        edges[0]
    };
    for card_frames in [false, true] {
        let (own_source, own) = answered(&mut game, 0, card_frames);
        let (opp_source, opp) = answered(&mut game, 1, card_frames);
        assert_eq!(own_source, opp_source, "the edge leaves the Nemesis node");
        assert_ne!(own, opp, "self and opponent are different player nodes");
    }
}

#[test]
fn hexdrinker_keeps_level_counters_under_dress_down_in_both_layouts() {
    use crate::state::card::SourceQuality;

    let player = PlayerId(0);
    let mut game = priority_fixture(&["Hexdrinker", "Dress Down"]);
    let snake = game
        .scenario_force_battlefield(player, "Hexdrinker", true)
        .unwrap();
    game.change_counters(snake, CounterKind::Level, 8).unwrap();
    let counters = program(&(CounterKind::Level, 8)).unwrap();
    let protection = program(&StaticAbility::Protection(SourceQuality::Everything)).unwrap();

    for suppressed in [false, true] {
        if suppressed {
            game.scenario_force_battlefield(player, "Dress Down", true)
                .unwrap();
        }
        game.refresh_priority_actions(player);
        for card_frames in [false, true] {
            let input = admitted_input(&game, card_frames);
            let node = input
                .nodes
                .iter()
                .find(|node| node.programs.contains(&counters))
                .expect("eight level counters");
            let NodeData::Object(row) = &node.data else {
                panic!("expected a permanent");
            };
            let body = if suppressed { (2, 1) } else { (6, 6) };
            assert_eq!((row.power, row.toughness), body);
            assert_eq!(node.programs.contains(&protection), !suppressed);
        }
    }
}

#[test]
fn flood_counters_are_a_distinct_input_program_in_both_layouts() {
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Island", "Eluge, the Shoreless Sea"]);
    let island = game
        .scenario_force_battlefield(player, "Island", true)
        .unwrap();
    game.scenario_force_battlefield(player, "Eluge, the Shoreless Sea", true)
        .unwrap();
    let flood = program(&(CounterKind::Flood, 1)).unwrap();
    assert_ne!(flood, program(&(CounterKind::PlusOnePlusOne, 1)).unwrap());

    for card_frames in [false, true] {
        game.refresh_priority_actions(player);
        let has_flood = |game: &Game| {
            admitted_input(game, card_frames)
                .nodes
                .iter()
                .any(|node| node.programs.contains(&flood))
        };
        assert!(!has_flood(&game), "no flood counter yet");
        game.change_counters(island, CounterKind::Flood, 1).unwrap();
        game.refresh_priority_actions(player);
        assert!(has_flood(&game), "the Island carries a flood counter");
        game.change_counters(island, CounterKind::Flood, -1)
            .unwrap();
    }
}

#[test]
fn forage_is_its_own_cost_program_and_survives_in_a_composite() {
    use crate::state::ability::PaymentCost;

    let forage = program(&PaymentCost::Forage).unwrap();
    assert_ne!(forage, program(&PaymentCost::Discard).unwrap());
    assert_ne!(forage, program(&PaymentCost::CollectEvidence(3)).unwrap());
    let both = program(&PaymentCost::All(vec![
        PaymentCost::Mana(ManaCost::parse("{B}")),
        PaymentCost::Forage,
    ]))
    .unwrap();
    assert_ne!(
        both,
        program(&PaymentCost::Mana(ManaCost::parse("{B}"))).unwrap()
    );
}

#[test]
fn a_counter_put_this_turn_is_a_input_program_on_the_permanent() {
    let mut game = priority_fixture(&["Gray Ogre"]);
    let ogre = game
        .scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
        .unwrap();
    let put = vec![
        TextTerm::CounterPutThisTurn.word(),
        variant("CounterKind::lore"),
    ];
    let has_put = |game: &Game| {
        let mut game = game.clone();
        game.publish_action_space(game.priority_action_space(PlayerId(0)));
        project(&game)
            .unwrap()
            .nodes
            .iter()
            .any(|node| node.programs.contains(&put))
    };
    assert!(!has_put(&game), "no counter was put on the Ogre");
    let object = game.permanent_object(ogre).unwrap();
    game.state
        .turn
        .record_counter_put(object, PlayerId(0), CounterKind::Lore);
    assert!(
        has_put(&game),
        "the Ogre's controller put a lore counter this turn"
    );
    game.state.turn.counters_put_this_turn.clear();
    assert!(
        !has_put(&game),
        "a counter from a prior turn leaves no program"
    );
    game.state
        .turn
        .record_counter_put(object, PlayerId(1), CounterKind::Lore);
    assert!(
        !has_put(&game),
        "an opponent's counter is not the controller's"
    );
    let mut by_opponent = put.clone();
    by_opponent.extend(program(&false).unwrap());
    game.publish_action_space(game.priority_action_space(PlayerId(0)));
    assert!(project(&game)
        .unwrap()
        .nodes
        .iter()
        .any(|node| node.programs.contains(&by_opponent)));
}

#[test]
fn targeting_this_turn_is_a_program_on_the_permanent_per_seat() {
    let mut game = priority_fixture(&["Emberheart Challenger"]);
    let challenger = game
        .scenario_force_battlefield(PlayerId(0), "Emberheart Challenger", true)
        .unwrap();
    let object = game.permanent_object(challenger).unwrap();
    let own = vec![TextTerm::TargetedThisTurn.word()];
    let mut opponent = own.clone();
    opponent.extend(program(&false).unwrap());
    let check = |game: &mut Game, expected| {
        game.publish_action_space(game.priority_action_space(PlayerId(0)));
        for card_frames in [false, true] {
            let input = project_with_offer_limit(game, usize::MAX, card_frames)
                .unwrap()
                .admit()
                .unwrap();
            let targeted = [&own, &opponent].map(|program| {
                input
                    .nodes
                    .iter()
                    .any(|node| node.programs.contains(program))
            });
            assert_eq!(targeted, expected, "frames={card_frames}");
        }
    };
    check(&mut game, [false, false]);
    game.state.turn.record_targeted(object, PlayerId(0));
    check(&mut game, [true, false]);
    game.state.turn.record_targeted(object, PlayerId(1));
    check(&mut game, [true, true]);
}

#[test]
fn day_and_night_are_turn_programs_with_the_priority_ask() {
    let mut game = priority_fixture(&[]);
    game.scenario_refresh_priority().unwrap();
    let neither = project(&game).unwrap().admit().unwrap();
    assert_eq!(neither.ask.holder, neither.turn);
    assert_eq!(neither.nodes[neither.turn].programs, [ask_text(&neither)]);
    for state in [DayNight::Day, DayNight::Night] {
        game.set_day_night(state);
        let input = project(&game).unwrap().admit().unwrap();
        assert_eq!(input.ask.holder, input.turn);
        assert_eq!(ask_text(&input), ask_text(&neither));
        assert_eq!(
            input.nodes[input.turn].programs[0],
            program(&state).unwrap()
        );
        assert_eq!(
            input.nodes[input.turn].data,
            neither.nodes[neither.turn].data
        );
        assert!(offers(&input).all(|edge| edge.span.as_ref() == Some(&input.ask.span)));
    }
}

#[test]
fn power_up_counts_both_wonder_man_activations_and_tracks_entry_separately() {
    let actor = PlayerId(0);
    let quicksilver = "Quicksilver, Brash Blur";
    let wonder = "Wonder Man, Hollywood Hero";
    let mut game = priority_fixture(&[quicksilver, wonder]);
    game.scenario_force_battlefield(actor, wonder, true)
        .unwrap();
    let quick = game
        .scenario_force_battlefield(actor, quicksilver, true)
        .unwrap();
    game.state.permanents[quick].as_mut().unwrap().entry_turn = game.state.turn.turn_number;
    game.scenario_refresh_priority().unwrap();
    let definition = default_content_pack().definition_id(quicksilver).unwrap();
    for count in 0..=2 {
        let observation = Observation::for_player(&game, actor);
        let permanent = observation
            .agent_permanents
            .iter()
            .find(|p| p.registry_key == definition.0 as i32)
            .unwrap();
        assert_eq!(permanent.power_up_activations, count);
        if count < 2 {
            assert!(permanent.used_abilities.is_empty());
        }
        let json = observation.to_json();
        assert_eq!(json.contains("\"power_up_activations\""), count > 0);
        let restored: Observation = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.agent_permanents, observation.agent_permanents);

        let input = project(&game).unwrap().admit().unwrap();
        let node = input
            .nodes
            .iter()
            .find(|node| node.definition == Some(definition.0))
            .unwrap();
        assert!(node
            .programs
            .contains(&vec![TextTerm::EnteredThisTurn.word()]));
        let activation_program = node
            .programs
            .iter()
            .find(|words| words[0] == TextTerm::PowerUpActivations.word());
        assert_eq!(
            activation_program,
            (count > 0)
                .then(|| vec![
                    TextTerm::PowerUpActivations.word(),
                    (TokenKind::Integer as u16, count as i32),
                ])
                .as_ref()
        );

        if count < 2 {
            game.state.players[actor.0]
                .mana_pool
                .add(&Mana::parse("4R"), None);
            game.scenario_refresh_priority().unwrap();
            step_offer(&mut game, |action| {
                matches!(action,
                Action::ActivateAbility { permanent, .. } if *permanent == quick)
            });
            while !game.state.stack_objects.is_empty() {
                step_offer(&mut game, |action| {
                    matches!(action, Action::PassPriority { .. })
                });
            }
        }
    }
    let entry_turn = game.state.turn.turn_number;
    while game.state.turn.turn_number == entry_turn {
        step_offer(&mut game, |action| {
            matches!(
                action,
                Action::PassPriority { .. } | Action::DeclareAttacker { attack: None, .. }
            )
        });
    }
    let input = project(&game).unwrap().admit().unwrap();
    let node = input
        .nodes
        .iter()
        .find(|node| node.definition == Some(definition.0))
        .unwrap();
    assert!(!node
        .programs
        .contains(&vec![TextTerm::EnteredThisTurn.word()]));
    assert!(node.programs.contains(&vec![
        TextTerm::PowerUpActivations.word(),
        (TokenKind::Integer as u16, 2),
    ]));
}

#[test]
fn blocking_restrictions_bind_to_their_exact_permanent() {
    let actor = PlayerId(0);
    let ogre = "Gray Ogre";
    let robot = "Relentless X-ATM092";
    let mut game = priority_fixture(&[ogre, ogre, robot]);
    let harnessed = game.scenario_force_battlefield(actor, ogre, true).unwrap();
    game.scenario_force_battlefield(actor, ogre, true).unwrap();
    game.scenario_force_battlefield(actor, robot, true).unwrap();
    game.scenario_refresh_priority().unwrap();
    let pack = default_content_pack();
    let ogre_id = pack.definition_id(ogre).unwrap().0;
    let robot_id = pack.definition_id(robot).unwrap();
    let ogres = |input: &PolicyInput| {
        input
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(row, node)| {
                (node.definition == Some(ogre_id)
                    && matches!(&node.data, NodeData::Object(data)
                if data.zone == ZoneType::Battlefield as i32 + 1))
                .then_some((row, node.count))
            })
            .collect::<Vec<_>>()
    };
    let before = project(&game).unwrap().admit().unwrap();
    assert!(matches!(ogres(&before).as_slice(), [(_, 2.0)]));

    let target = game.permanent_object(harnessed).unwrap();
    game.apply_continuous(
        None,
        actor,
        [Affected::Object(target)],
        Modification::Restriction(Restriction::CantBeBlocked),
        EffectDuration::EndOfTurn,
    );
    let input = project(&game).unwrap().admit().unwrap();
    assert!(matches!(ogres(&input).as_slice(), [(_, 1.0), (_, 1.0)]));

    game.apply_continuous(
        None,
        actor,
        [Affected::Object(target)],
        Modification::Restriction(Restriction::MinBlockers(4)),
        EffectDuration::EndOfTurn,
    );
    game.apply_continuous(
        None,
        actor,
        [Affected::Object(target)],
        Modification::Restriction(Restriction::CantBlockAlone),
        EffectDuration::EndOfTurn,
    );
    game.scenario_refresh_priority().unwrap();
    let public = game.state.permanents[harnessed].as_ref().unwrap().id.0;
    for viewer in [actor, PlayerId(1)] {
        assert!(game.permanent_details(viewer)[&public]
            .restrictions
            .iter()
            .any(
                |rule| rule.kind == crate::experience::PermanentRestriction::CantBlockAlone
                    && rule.source.is_none()
            ));
    }
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        let harness = effect_target(&input, variant("Restriction::CantBeBlocked"));
        let minimum = effect_target(&input, variant("Restriction::MinBlockers"));
        let alone = effect_target(&input, variant("Restriction::CantBlockAlone"));
        assert!(input
            .nodes
            .iter()
            .any(|node| node.definition == Some(robot_id.0)));
        assert_eq!(harness.target, minimum.target);
        assert_eq!(harness.target, alone.target);
        assert!(ogres(&input).iter().any(|&(row, _)| row == harness.target));
        assert!(input.nodes[minimum.source].programs[0].contains(&(TokenKind::Integer as u16, 4)));
    }
    let printed = definition_tokens_unchecked(pack.definition(robot_id).unwrap(), pack).unwrap();
    assert!(printed.windows(2).any(|words| words
        == [
            variant("Restriction::MinBlockers"),
            (TokenKind::Integer as u16, 3),
        ]));
    assert_eq!(
        crate::agent::observation::MODIFICATION_NAMES[115],
        "CantBlockAlone"
    );
    let observation = Observation::for_player(&game, actor);
    assert!(observation
        .agent_permanents
        .iter()
        .any(|p| p.registry_key == robot_id.0 as i32));
    assert!(observation
        .shared_effects
        .unwrap()
        .iter()
        .any(
            |effect| effect.effect.modification == "MinBlockers" && effect.effect.amount == Some(4)
        ));
}

#[test]
fn next_creature_flash_and_power_up_bar_bind_to_the_player() {
    let actor = PlayerId(0);
    let warning = "Scout's Warning";
    let mut game = priority_fixture(&[warning]);
    let card = hand_card(&mut game, actor, warning);
    game.state.players[actor.0]
        .mana_pool
        .add(&Mana::parse("W"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |action| matches!(action, Action::CastSpell { object, .. } if *object == card),
    );
    while !game.state.stack_objects.is_empty() {
        step_offer(&mut game, |action| {
            matches!(action, Action::PassPriority { .. })
        });
    }
    game.apply_continuous(
        None,
        actor,
        [Affected::Player(actor)],
        Modification::CantActivatePowerUp,
        EffectDuration::EndOfTurn,
    );
    game.scenario_refresh_priority().unwrap();
    let input = project(&game).unwrap().admit().unwrap();
    let flash = effect_target(&input, variant("Modification::NextCreatureCastFlash"));
    let bar = effect_target(&input, variant("Modification::CantActivatePowerUp"));
    assert_eq!(flash.target, bar.target);
    assert!(
        matches!(&input.nodes[flash.target].data, NodeData::Player(player) if player.is_viewer == 1)
    );
}

fn effect_target(input: &PolicyInput, marker: Word) -> &Edge {
    input
        .edges
        .iter()
        .find(|edge| {
            edge.kind == EdgeKind::Affects.word()
                && matches!(input.nodes[edge.source].data, NodeData::Effect(_))
                && input.nodes[edge.source]
                    .programs
                    .iter()
                    .any(|program| program.contains(&marker))
        })
        .expect("the continuous effect attaches to its subject")
}

#[test]
fn reserved_counter_removals_project_permanent_and_kind() {
    use crate::{
        agent::continuation::kind,
        flow::{
            decision::{Decision, Frame, SuspendedResolution},
            payment::{CostComponent, PaymentProgress},
        },
        state::predicate::CardPredicate,
    };

    let player = PlayerId(0);
    let mut game = priority_fixture(&["Gray Ogre"]);
    let ogre = game
        .scenario_force_battlefield(player, "Gray Ogre", true)
        .unwrap();
    let object = game.permanent_object(ogre).unwrap();
    let mut payment = PaymentProgress::new(
        player,
        vec![CostComponent::RemoveCounters {
            from: ObjectSelector::each_you_control(CardPredicate::creature()),
            kind: None,
            remaining: 1,
            choosing_from: None,
        }],
        vec![Effect::gain_life(1)],
        Vec::new(),
    );
    let kinds = [CounterKind::Charge, CounterKind::Shield];
    for kind in kinds {
        game.change_counters(ogre, kind, 2).unwrap();
        payment
            .receipt
            .contribute(object, How::CounterRemoved(kind), Toward::Printed);
    }
    game.state.suspended_decision = Some(SuspendedResolution {
        execution: Frame::new(player, Vec::new()).into(),
        decision: Decision::Payment(payment),
    });
    game.publish_action_space(game.suspended_decision_action_space().unwrap());

    let input = admitted_input(&game, false);
    let target = offers(&input).next().unwrap().target;
    let edges: Vec<_> = answers(&input, "counter_removed").collect();
    assert_eq!(edges.len(), kinds.len());
    let observation = Observation::for_player(&game, player);
    let frame = observation
        .continuation
        .iter()
        .find(|frame| frame.kind == kind::OBLIGATION)
        .unwrap();
    let context = game.decision_context(player).unwrap();
    assert_eq!(context.paid.len(), kinds.len());
    let text = game
        .pending_lines(&game.view(player).unwrap())
        .unwrap()
        .join("\n");
    for ((kind, edge), paid) in kinds.into_iter().zip(edges).zip(context.paid) {
        assert_eq!((edge.source, edge.target), (input.ask.holder, target));
        assert_eq!(edge.literal, program(&kind).unwrap());
        let tokens = program(&(How::CounterRemoved(kind), Toward::Printed)).unwrap();
        assert!(frame
            .effect_execution
            .windows(tokens.len())
            .any(|window| window == tokens));
        let phrase = format!(
            "Gray Ogre, {} counter removed when the payment completes",
            crate::agent::ability_description::counter_description(kind)
        );
        assert_eq!(paid.phrase, phrase);
        assert_eq!(paid.object.unwrap().label, "Gray Ogre");
        assert!(text.contains(&phrase));
    }
}

/// Pause halfway through a two-creature tap cost so the announced exert
/// (CR 701.43a) must survive projection, restore and both search forks.
#[test]
fn exerting_mana_upfront_survives_projection_restore_and_forks() {
    use crate::{
        flow::decision::Decision,
        search_state::witness,
        state::{
            ability::PaymentCost,
            card::{ActivatedAbilityDefinition, TapCost},
            payment::Toward,
            predicate::CardPredicate,
        },
        Env,
    };
    let player = PlayerId(0);
    let mut env = Env::new(353, false, false);
    env.reset(vec![
        PlayerConfig::new(
            "payer",
            [("Mountain".into(), 34), ("Gray Ogre".into(), 6)].into(),
        ),
        PlayerConfig::new("opponent", [("Forest".into(), 40)].into()),
    ])
    .unwrap();
    let game = env.fixture_game_mut();
    game.keep_opening_hands();
    while !game.can_cast_sorceries(player) {
        step_offer(game, |a| matches!(a, Action::PassPriority { .. }));
    }
    game.scenario_clear_hand(player);
    game.mana_floats[player.0] = crate::state::player::ManaFloats::All;
    let source = game
        .scenario_force_battlefield(player, "Gray Ogre", true)
        .unwrap();
    let helpers = [(); 2].map(|_| {
        game.scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap()
    });
    game.scenario_force_battlefield(player, "Mountain", true)
        .unwrap();
    let source_object = game.permanent_object(source).unwrap();
    game.state[source_object].activated_abilities = vec![ActivatedAbilityDefinition {
        mana_cost: ManaCost::parse("{R}"),
        costs: vec![
            PaymentCost::source(How::Exerted),
            PaymentCost::Tap(
                TapCost {
                    predicate: CardPredicate::creature(),
                    count: 2,
                    another: false,
                },
                Toward::Printed,
            ),
        ],
        effects: vec![Effect::add_mana(Mana::parse("RRR"))].into(),
        ..Default::default()
    }];
    hand_card(game, player, "Gray Ogre");
    game.refresh_priority_actions(player);
    step_offer(game, |a| matches!(a, Action::CastSpell { .. }));
    step_offer(
        game,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == source),
    );
    let tapped = game.permanent_object(helpers[0]).unwrap();
    step_offer(
        game,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == tapped),
    );
    let context = |game: &Game| {
        assert!(matches!(
            game.state.suspended_decision.as_ref().unwrap().decision,
            Decision::ManaUpfront { tap_remaining: 1, ref activation, .. } if activation.exert_source
        ));
        serde_json::to_value(game.decision_context(player).unwrap()).unwrap()
    };
    let live = context(game);
    let mut restored = env.snapshot().unwrap().restore(Default::default()).unwrap();
    let cold = restored.fixture_game_mut();
    assert_eq!(context(cold), live);

    let game = env.fixture_game_mut();
    let exerted = program(&PaymentCost::source(How::Exerted)).unwrap();
    check_views(game, |input| {
        if input.viewer == player {
            assert!(
                input.nodes.iter().any(|node| {
                    matches!(node.data, NodeData::Effect(_))
                        && node
                            .programs
                            .iter()
                            .any(|p| p.windows(exerted.len()).any(|w| w == exerted))
                }),
                "the announced ability shows the exert cost"
            );
        }
    });
    let mut observed = game.fork_observed();
    let mut unobserved = game.fork_unobserved();
    let slot = step_offer(game, |a| matches!(a, Action::SelectCard { .. }));
    let expected = witness(game).legal_surface.hash;
    for branch in [cold, &mut observed, &mut unobserved] {
        branch.step(slot).unwrap();
        assert_eq!(witness(branch).legal_surface.hash, expected);
    }
}

#[test]
fn brynhildr_input_carries_put_lore_counter_on_source() {
    use crate::state::{
        ability::Condition,
        permission::{PlayDuration, PlayTerms},
    };

    let mut game = priority_fixture(&["Summon: Brynhildr", "Lightning Bolt"]);
    let saga = game
        .scenario_force_battlefield(PlayerId(0), "Summon: Brynhildr", true)
        .unwrap();
    let saga_obj = game.permanent_object(saga).unwrap();
    let bolt = game
        .state
        .latest_objects()
        .find(|(_, card)| card.owner == PlayerId(0) && card.name == "Lightning Bolt")
        .unwrap()
        .0;
    let exiled = game.move_object(bolt, ZoneType::Exile);
    let mut grant = PlayGrant::new(
        exiled,
        PlayerId(0),
        PlayDuration::WhileInZone,
        PlayTerms {
            condition: Some(Condition::PutCounterOnSourceThisTurn {
                kind: Some(CounterKind::Lore),
            }),
            ..PlayTerms::default()
        },
    );
    grant.source = Some(saga_obj);
    game.state.cast_permissions.grant(grant);
    let field_word = field("put_lore_counter_on_source");
    let has_field = |input: &PolicyInput| {
        input
            .nodes
            .iter()
            .any(|node| node.programs.iter().any(|prog| prog.contains(&field_word)))
    };

    game.refresh_priority_actions(PlayerId(0));
    let before = project(&game).unwrap().admit().unwrap();
    assert!(
        !has_field(&before),
        "without a lore counter this turn, put_lore_counter_on_source stays absent"
    );

    game.state
        .turn
        .record_counter_put(saga_obj, PlayerId(0), CounterKind::Lore);
    let after = project(&game).unwrap().admit().unwrap();
    assert!(
        has_field(&after),
        "policy input carries put_lore_counter_on_source when a lore counter was put on the Saga this turn"
    );
}

fn offer_mana_value(offer: &Edge) -> Option<i32> {
    offer
        .literal
        .windows(2)
        .find_map(|words| (words[0] == field("mana_value")).then_some(words[1].1))
}

#[test]
fn input_prices_indexed_additional_costs_independently() {
    use crate::state::{ability::PaymentCost, card::AdditionalCost, stack_object::StackObject};
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Goblin Bushwhacker"]);
    let spell = hand_card(&mut game, player, "Goblin Bushwhacker");
    let flash = AdditionalCost::FlashSurcharge(PaymentCost::Mana(ManaCost::parse("{1}")));
    let kicker = game.state[spell].additional_costs[0].clone();
    game.state[spell].additional_costs.push(flash.clone());
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse("1RR"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell {object, ..} if *object == spell),
    );

    let check = |game: &Game, cost: &AdditionalCost, prices: [i32; 2]| {
        let input = project(game).unwrap().admit().unwrap();
        let mut prompt = vec![AskTerm::AdditionalCosts.word()];
        prompt.extend(program(&[cost]).unwrap());
        assert_eq!(ask_text(&input), prompt);
        let values = offers(&input).map(offer_mana_value).collect::<Vec<_>>();
        assert_eq!(values, prices.map(Some));
    };
    check(&game, &flash, [2, 1]);
    for pay_flash in [false, true] {
        let mut branch = game.clone();
        step_offer(&mut branch, |a| {
            matches!(a, Action::PayCost { .. }) == pay_flash
        });
        check(&branch, &kicker, if pay_flash { [3, 2] } else { [2, 1] });
        for pay_kicker in [false, true] {
            let mut result = branch.clone();
            step_offer(&mut result, |a| {
                matches!(a, Action::PayCost { .. }) == pay_kicker
            });
            let Some(StackObject::Spell(spell)) = result.state.stack_objects.last() else {
                panic!("expected a spell")
            };
            assert_eq!(spell.announced_costs.has_flash_surcharge(), pay_flash);
            assert_eq!(spell.announced_costs.was_kicked(), pay_kicker);
            assert_eq!(
                spell.spent.mana().len(),
                1 + usize::from(pay_flash) + usize::from(pay_kicker)
            );
        }
    }
}

#[test]
fn later_kicker_unlocks_both_flash_answers_without_a_creature_target() {
    use crate::state::{ability::PaymentCost, card::AdditionalCost};
    let mut game = priority_fixture(&["Divine Resilience"]);
    let spell = hand_card(&mut game, PlayerId(0), "Divine Resilience");
    game.state[spell]
        .additional_costs
        .push(AdditionalCost::FlashSurcharge(PaymentCost::Mana(
            ManaCost::parse("{1}"),
        )));
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse("3WW"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell {object, ..} if *object == spell),
    );
    let input = project(&game).unwrap().admit().unwrap();
    let values = offers(&input).map(offer_mana_value).collect::<Vec<_>>();
    assert_eq!(values, [Some(5), Some(4)]);
}

#[test]
fn bargain_does_not_promise_a_gift() {
    use crate::state::{
        card::{AdditionalCost, GiftKind},
        stack_object::StackObject,
    };
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Dark Ritual", "Howling Mine", "Sol Ring"]);
    game.scenario_force_battlefield(player, "Sol Ring", true)
        .unwrap();
    game.scenario_force_battlefield(player, "Howling Mine", true)
        .unwrap();
    let ritual = hand_card(&mut game, player, "Dark Ritual");
    game.state[ritual].mana_cost = Some(ManaCost::default());
    game.state[ritual].additional_costs = vec![
        AdditionalCost::Gift(GiftKind::Treasure),
        AdditionalCost::Bargain,
    ];
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == ritual),
    );
    for (bargain, gift) in [(true, false), (false, true), (true, true)] {
        let mut branch = game.clone();
        for pay in [bargain, gift] {
            step_offer(&mut branch, |a| matches!(a, Action::PayCost { .. }) == pay);
        }
        if bargain {
            step_offer(&mut branch, |a| matches!(a, Action::SelectCard { .. }));
        }
        let Some(StackObject::Spell(spell)) = branch.state.stack_objects.last() else {
            panic!("expected Dark Ritual on stack")
        };
        assert_eq!(
            spell
                .announced_costs
                .paid_count(AdditionalCostKind::Bargain)
                > 0,
            bargain
        );
        assert_eq!(
            spell.announced_costs.gift_promised(),
            gift.then_some(GiftKind::Treasure)
        );
        assert_eq!(spell.spent.is_empty(), !bargain);
        while !branch.stack_is_empty() {
            step_offer(&mut branch, |a| matches!(a, Action::PassPriority { .. }));
        }
        assert_eq!(
            branch.iter_battlefield_permanents(PlayerId(1)).count(),
            usize::from(gift)
        );
    }
}

#[test]
fn bring_to_light_projects_a_public_card_and_one_private_free_cast_choice() {
    let owner = PlayerId(0);
    let opponent = PlayerId(1);
    let mut game = priority_fixture(&[
        "Bring to Light",
        "Lightning Bolt",
        "An Offer You Can't Refuse",
    ]);
    let tutor = hand_card(&mut game, owner, "Bring to Light");
    let counter = hand_card(&mut game, opponent, "An Offer You Can't Refuse");
    game.state
        .mana_pool_mut(owner)
        .add(&Mana::parse("3GU"), None);
    game.state
        .mana_pool_mut(opponent)
        .add(&Mana::parse("U"), None);
    game.scenario_refresh_priority().unwrap();
    let pass = |game: &mut Game| step_offer(game, |a| matches!(a, Action::PassPriority { .. }));
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == tutor),
    );
    pass(&mut game);
    pass(&mut game);
    let bolt = *game
        .state
        .zones
        .zone_objects(ZoneType::Library, owner)
        .iter()
        .find(|&&id| game.state[id].name == "Lightning Bolt")
        .unwrap();
    let definition = game.state[bolt].definition_id.catalog_id().unwrap().0;
    let project_view = |game: &Game, viewer, frames| {
        let input = project_for_player(game, viewer, usize::MAX, frames)
            .unwrap()
            .admit()
            .unwrap();
        if viewer == opponent {
            assert!(!input.nodes.iter().any(|node| {
                matches!(&node.data, NodeData::Object(data) if data.zone == ZoneType::Library as i32 + 1)
                    && node.definition.is_some()
            }));
        }
        input
    };
    for frames in [false, true] {
        let input = project_view(&game, opponent, frames);
        assert_eq!(offers(&input).count(), 0);
    }
    step_offer(
        &mut game,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == bolt),
    );
    for viewer in [owner, opponent] {
        for frames in [false, true] {
            let input = project_view(&game, viewer, frames);
            let index = input.nodes.iter().position(|node| {
                node.definition == Some(definition)
                    && matches!(&node.data, NodeData::Object(data) if data.zone == ZoneType::Exile as i32 + 1)
            }).unwrap();
            assert!(!answers(&input, "grantee").any(|edge| edge.source == index));
            let mut choices = offers(&input);
            if viewer == owner {
                let cast = choices.next().unwrap();
                assert_eq!(cast.target, index);
                assert!(cast.literal.contains(&TextTerm::Free.word()));
                assert_eq!(
                    choices.next().unwrap().literal,
                    literal(Some(TextTerm::Decline.word()), vec![])
                );
            }
            assert!(choices.next().is_none());
        }
    }
    let check_closed = |game: &Game, zone| {
        check_public_grant(game, "Lightning Bolt", zone, None);
        for frames in [false, true] {
            project_view(game, opponent, frames);
        }
    };
    let mut declined = game.clone();
    step_offer(&mut declined, |a| matches!(a, Action::Decline { .. }));
    check_closed(&declined, ZoneType::Exile);

    step_offer(&mut game, |a| matches!(a, Action::SelectCard { .. }));
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Player(id), .. } if *id == opponent),
    );
    pass(&mut game);
    let mut resolved = game.clone();
    pass(&mut resolved);
    check_closed(&resolved, ZoneType::Graveyard);

    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == counter),
    );
    step_offer(&mut game, |a| {
        matches!(
            a,
            Action::ChooseTarget {
                target: Target::StackSpell(_),
                ..
            }
        )
    });
    pass(&mut game);
    pass(&mut game);
    check_closed(&game, ZoneType::Graveyard);
}

#[test]
fn input_prices_taxed_free_cast_during_resolution() {
    use crate::{
        flow::decision::Frame,
        state::{
            ability::{CastFrom, CastWindow},
            mana::ManaRestriction,
            stack_object::StackObject,
        },
    };
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Opt", "Thalia, Guardian of Thraben"]);
    game.scenario_force_battlefield(PlayerId(1), "Thalia, Guardian of Thraben", true)
        .unwrap();
    let opt = hand_card(&mut game, player, "Opt");
    let restricted = Mana::restricted_to(ManaRestriction::spell(["Lesson"]), [0, 1, 0, 0, 0, 0]);
    game.state.mana_pool_mut(player).add(&restricted, None);
    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("R"), None);
    let mut frame = Frame::new(
        player,
        vec![
            Effect::MayCast(Box::new(
                CastWindow::new(CastFrom::Objects(ObjectSelector::Selected)).free(),
            )),
            Effect::gain_life(1),
        ],
    );
    frame
        .scope_mut()
        .selected
        .push(game.move_object(opt, ZoneType::Exile));
    let life = game.state.players[0].life;
    game.run_execution(frame).unwrap();
    game.publish_action_space(game.suspended_decision_action_space().unwrap());

    let input = project(&game).unwrap().admit().unwrap();
    let offer = offers(&input)
        .find(|edge| {
            matches!(
                game.action_space().unwrap().actions[edge.offered.unwrap()],
                Action::SelectCard { .. }
            )
        })
        .unwrap();
    let index = offer.offered.unwrap();
    let preview = preview_action(&game, index);
    assert_eq!(preview.state, PaymentPreviewState::Exact);
    assert_eq!(preview.cost.as_deref(), Some("{1}"));
    assert_eq!(
        preview.pool_after_spending.unwrap().amounts,
        [0, 1, 0, 0, 0, 0]
    );
    assert_eq!(offer_mana_value(offer), Some(1));

    game.step(index).unwrap();
    let Some(StackObject::Spell(spell)) = game.state.stack_objects.last() else {
        panic!("expected Opt on stack")
    };
    assert_eq!(spell.spent.amounts(), [0, 0, 0, 1, 0, 0]);
    assert_eq!(game.pooled_mana(player), restricted);
    assert_eq!(game.state.players[0].life, life + 1);
    assert!(game.state.cast_caller.is_none());
}

#[test]
fn input_reads_free_cast_then_kicker_prices() {
    use crate::flow::game::PendingChoice;
    let player = PlayerId(0);
    let mut game = priority_fixture(&["World War Hulk", "Goblin Bushwhacker"]);
    game.state.players[player.0]
        .mana_pool
        .add(&Mana::parse("3GG"), None);
    let hulk = hand_card(&mut game, player, "World War Hulk");
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == hulk),
    );
    while !game.stack_is_empty() {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    game.state.players[player.0]
        .mana_pool
        .add(&Mana::parse("RR"), None);
    let goblin = hand_card(&mut game, player, "Goblin Bushwhacker");
    game.scenario_refresh_priority().unwrap();
    let priority_quote = |game: &Game| {
        let input = project(game).unwrap().admit().unwrap();
        let actions = &game.action_space().unwrap().actions;
        let offer = offers(&input)
            .find(|edge| matches!(actions[edge.offered.unwrap()], Action::CastSpell { object, .. } if object == goblin))
            .unwrap();
        offer_mana_value(offer)
    };
    assert_eq!(priority_quote(&game), None);
    let mut forced_free = game.clone();
    forced_free.state.players[player.0].mana_pool = Default::default();
    forced_free.scenario_refresh_priority().unwrap();
    assert_eq!(priority_quote(&forced_free), Some(0));

    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == goblin),
    );
    let mana_values = |game: &Game| {
        let input = project(game).unwrap().admit().unwrap();
        offers(&input).map(offer_mana_value).collect::<Vec<_>>()
    };
    assert!(matches!(
        game.pending_choice,
        Some(PendingChoice::FreeCastChoice { .. })
    ));
    assert_eq!(mana_values(&game), [Some(0), Some(1)]);
    step_offer(&mut game, |a| matches!(a, Action::PayCost { .. }));
    assert!(matches!(
        game.pending_choice,
        Some(PendingChoice::CastCostChoice { .. })
    ));
    assert_eq!(mana_values(&game), [Some(1), Some(0)]);
}

#[test]
fn input_prices_each_web_slinging_answer() {
    use crate::{
        flow::{game::PendingChoice, zones::TransformCause},
        state::{card::AlternativeCost, predicate::CardPredicate},
    };

    let player = PlayerId(0);
    let scarlet = "Scarlet Spider, Ben Reilly";
    let mut game = priority_fixture(&[scarlet, "Peter Parker", "Gray Ogre"]);
    let peter = game
        .scenario_force_battlefield(player, "Peter Parker", true)
        .unwrap();
    game.transform_permanent(peter, TransformCause::Instruction);
    let ogre = game
        .scenario_force_battlefield(player, "Gray Ogre", true)
        .unwrap();
    game.state.permanents[ogre].as_mut().unwrap().tapped = true;
    let spider = hand_card(&mut game, player, scarlet);
    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("RGWU"), None);

    for (printed_payable, third_price) in [(true, false), (false, false), (false, true)] {
        let mut game = game.clone();
        if !printed_payable {
            // Both web-slinging prices remain payable.
            game.state[spider].mana_cost = Some(ManaCost::parse("{3}{R}{G}"));
        }
        if third_price {
            let source = game.permanent_object(ogre).unwrap();
            game.state[source].statics = ["{G}{W}{U}", "{W}"]
                .map(|price| StaticAbility::SpellsHaveAlternative {
                    who: crate::state::ability::Actor::You,
                    predicate: CardPredicate::default(),
                    origin: crate::state::cost_modification::CastOrigin::Any,
                    once_each_turn: false,
                    cost: Box::new(AlternativeCost::WebSlinging(ManaCost::parse(price))),
                })
                .into();
        }
        game.scenario_refresh_priority().unwrap();
        step_offer(
            &mut game,
            |a| matches!(a, Action::CastSpell { object, .. } if *object == spider),
        );
        let check = |game: &Game, web: &str, decline: Option<&str>| {
            let input = project(game).unwrap().admit().unwrap();
            let web = ManaCost::parse(web);
            let instructions = program(&[AlternativeCost::WebSlinging(web.clone())]).unwrap();
            assert!(ask_text(&input)
                .windows(instructions.len())
                .any(|w| w == instructions));
            let actions = &game.action_space().unwrap().actions;
            for edge in offers(&input) {
                let (term, price) = match &actions[edge.offered.unwrap()] {
                    Action::PayCost { .. } => (TextTerm::PayCost, Some(web.clone())),
                    Action::Decline { .. } => (TextTerm::Decline, decline.map(ManaCost::parse)),
                    action => panic!("unexpected action {action:?}"),
                };
                let price = price
                    .as_ref()
                    .map(program)
                    .transpose()
                    .unwrap()
                    .unwrap_or_default();
                assert_eq!(edge.literal, literal(Some(term.word()), price));
            }
        };
        check(
            &game,
            "{R}{G}",
            if printed_payable {
                Some("{1}{R}{G}")
            } else if third_price {
                None
            } else {
                Some("{G}{W}{U}")
            },
        );
        step_offer(&mut game, |a| matches!(a, Action::Decline { .. }));
        if printed_payable {
            check(&game, "{G}{W}{U}", Some("{1}{R}{G}"));
        } else {
            if third_price {
                check(&game, "{G}{W}{U}", Some("{W}"));
                step_offer(&mut game, |a| matches!(a, Action::Decline { .. }));
            }
            assert!(!matches!(
                game.pending_choice,
                Some(PendingChoice::CastCostChoice { .. })
            ));
        }
    }
}

#[test]
fn input_keeps_the_casting_choices_on_the_permanent_it_became() {
    use crate::state::permanent::SpellEntry;
    use std::sync::Arc;

    let owner = PlayerId(0);
    let mut game = priority_fixture(&["Gray Ogre", "Hill Giant"]);
    let [sneaked, plain] = ["Gray Ogre", "Hill Giant"].map(|name| {
        let id = game.scenario_force_battlefield(owner, name, true).unwrap();
        game.permanent_object(id).unwrap()
    });
    let permanent = game.state.permanent_of(sneaked).unwrap();
    game.state.permanents[permanent]
        .as_mut()
        .unwrap()
        .spell_entry = Some(Arc::new(SpellEntry {
        announced_costs: crate::state::stack_object::AnnouncedCosts::from_legacy_kicked(None),
        x: 2,
        payment: Some(Default::default()),
        cast_from: Some(ZoneType::Hand),
        cast_keyword: Some(crate::state::permission::PlayKeyword::Sneak),
        gift_recipient: None,
        cast_spell: None,
    }));
    game.scenario_refresh_priority().unwrap();
    let input = project(&game).unwrap().admit().unwrap();
    let cast = |object: ObjectId| {
        let definition = game.state[object].definition_id.0;
        input
            .nodes
            .iter()
            .find_map(|node| match (&node.data, node.definition) {
                (NodeData::Object(o), Some(d)) if d == definition => Some((o.kicked, o.x)),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(cast(sneaked), (1, 2));
    assert_eq!(cast(plain), (0, 0));
    let cast_with = |object: ObjectId| {
        let definition = game.state[object].definition_id.0;
        input
            .nodes
            .iter()
            .filter(|node| node.definition == Some(definition))
            .flat_map(|node| node.programs.iter())
            .any(|program| program.first() == Some(&TextTerm::CastWith.word()))
    };
    assert!(cast_with(sneaked));
    assert!(!cast_with(plain));

    // The Observation record and its tensor row keep the same choice.
    let obs = crate::agent::observation::Observation::new(&game, &[]);
    let kicked = obs.agent_permanents.iter().filter(|p| p.kicked).count();
    assert_eq!(kicked, 1);
}

#[test]
fn input_links_a_stacked_sneak_spell_to_the_planeswalker_it_will_attack() {
    use crate::state::game_object::AttackTarget;

    let owner = PlayerId(0);
    let mut game = priority_fixture(&["Gray Ogre", "The Theorist, Jace Beleren"]);
    let walker = game
        .scenario_force_battlefield(PlayerId(1), "The Theorist, Jace Beleren", false)
        .unwrap();
    game.state.permanents[walker]
        .as_mut()
        .unwrap()
        .change_counters(CounterKind::Loyalty, 3);
    let walker = game.permanent_object(walker).unwrap();
    let ogre = hand_card(&mut game, owner, "Gray Ogre");
    let (ogre_definition, walker_definition) = (
        game.state[ogre].definition_id.0,
        game.state[walker].definition_id.0,
    );
    game.state
        .mana_pool_mut(owner)
        .add(&Mana::parse("2R"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |action| matches!(action, Action::CastSpell { object, .. } if *object == ogre),
    );
    for item in game.state.stack_objects.iter_mut() {
        if let StackObject::Spell(spell) = item {
            spell.sneak_defender = Some(AttackTarget::Permanent(walker));
        }
    }
    let input = project(&game).unwrap().admit().unwrap();
    let attacks: Vec<_> = input
        .edges
        .iter()
        .filter(|edge| edge.kind == EdgeKind::Attacks.word())
        .map(|edge| {
            (
                input.nodes[edge.source].definition,
                input.nodes[edge.target].definition,
            )
        })
        .collect();
    assert_eq!(attacks, [(Some(ogre_definition), Some(walker_definition))]);
}

#[test]
fn input_folds_permanent_history_when_the_roster_cannot_read_it() {
    let cases: [(&str, TextTerm, fn(&mut Game, PermanentId)); 3] = [
        (
            "Varragoth, Bloodsky Sire",
            TextTerm::AttackedThisTurn,
            |game, ogre| {
                let object = game.permanent_object(ogre).unwrap();
                game.state.turn.record_attack(object);
            },
        ),
        (
            "Red Guardian, Super-Soldier",
            TextTerm::HasDealtDamageThisTurn,
            |game, ogre| game.state.record_damage_dealt(ogre),
        ),
        (
            "Captain America, Living Legend",
            TextTerm::TappedThisTurn,
            |game, ogre| {
                assert!(game.state.tap(ogre));
                assert!(game.state.untap(ogre));
            },
        ),
    ];
    let player = PlayerId(0);
    let definition = default_content_pack().definition_id("Gray Ogre").unwrap();
    for (reader, term, record) in cases {
        for reads_history in [false, true] {
            let mut names = vec!["Gray Ogre", "Gray Ogre"];
            if reads_history {
                names.push(reader);
            }
            let mut game = priority_fixture_with_decklists(&names, DecklistMode::Open);
            let ogre = game
                .scenario_force_battlefield(player, "Gray Ogre", true)
                .unwrap();
            game.scenario_force_battlefield(player, "Gray Ogre", true)
                .unwrap();
            record(&mut game, ogre);
            game.scenario_refresh_priority().unwrap();
            for card_frames in [false, true] {
                let input = admitted_input(&game, card_frames);
                let ogres: Vec<_> = input.nodes.iter().filter(|node| {
                    node.definition == Some(definition.0)
                        && matches!(&node.data, NodeData::Object(object) if object.zone == ZoneType::Battlefield as i32 + 1)
                }).collect();
                assert_eq!(
                    ogres.len(),
                    if reads_history { 2 } else { 1 },
                    "{term:?}, reader present: {reads_history}"
                );
                assert_eq!(ogres.iter().map(|node| node.count).sum::<f32>(), 2.);
                assert_eq!(
                    ogres
                        .iter()
                        .filter(|node| node
                            .programs
                            .iter()
                            .any(|program| program.as_slice() == [term.word()]))
                        .count(),
                    usize::from(reads_history),
                    "{term:?}, reader present: {reads_history}",
                );
            }
        }
    }
}

/// CR 120.3: damage a permanent received this turn reaches the model as a
/// number only when a card in the game reads the amount (Tangled Colony), under
/// both frame layouts.
#[test]
fn input_projects_damage_received_this_turn_when_the_roster_reads_it() {
    let player = PlayerId(0);
    let definition = default_content_pack().definition_id("Gray Ogre").unwrap();
    for reads in [false, true] {
        let mut names = vec!["Gray Ogre"];
        if reads {
            names.push("Tangled Colony");
        }
        let mut game = priority_fixture_with_decklists(&names, DecklistMode::Open);
        let ogre = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        let object = game.permanent_object(ogre).unwrap();
        game.state.record_damage_received(object, 3);
        game.scenario_refresh_priority().unwrap();
        for card_frames in [false, true] {
            let input = admitted_input(&game, card_frames);
            let expected = fact(TextTerm::DamageReceivedThisTurn, number(3));
            let carriers = input
                .nodes
                .iter()
                .filter(|node| {
                    node.definition == Some(definition.0) && node.programs.contains(&expected)
                })
                .count();
            assert_eq!(carriers, usize::from(reads), "reader present: {reads}");
        }
    }
}

/// CR 601.2a: spells cast from hand reach the model as their own count only
/// when a card in the game reads it (Emergent Haunting), under both frame
/// layouts, and a cast from exile does not count.
#[test]
fn input_projects_spells_cast_from_hand_when_the_roster_reads_it() {
    use crate::flow::turn::RecordedCast;
    use crate::state::ability::TurnCount;
    use crate::state::card::SpellProfile;
    let player = PlayerId(0);
    for reads in [false, true] {
        let mut names = vec!["Gray Ogre"];
        if reads {
            names.push("Emergent Haunting");
        }
        let mut game = priority_fixture_with_decklists(&names, DecklistMode::Open);
        let ogre = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        let object = game.permanent_object(ogre).unwrap();
        for (outside_hand, ordinal) in [(false, 0), (true, 1), (false, 2)] {
            game.state.record_cast(
                player,
                RecordedCast {
                    object,
                    profile: SpellProfile::Front,
                    outside_hand,
                    ordinal,
                },
            );
        }
        game.scenario_refresh_priority().unwrap();
        let mut expected = program(&TurnCount::SpellsCastFromHand).unwrap();
        expected.extend(number(2));
        for card_frames in [false, true] {
            let input = admitted_input(&game, card_frames);
            let carriers = input
                .nodes
                .iter()
                .filter(|node| node.programs.contains(&expected))
                .count();
            assert_eq!(carriers, usize::from(reads), "reader present: {reads}");
        }
    }
}

/// CR 702.122a: the creatures that crewed a Vehicle this turn reach the model
/// as a number, even after a crewer has left, only when a card in the game
/// reads it (Luxurious Locomotive), under both frame layouts.
#[test]
fn input_projects_crewers_this_turn_when_the_roster_reads_it() {
    let player = PlayerId(0);
    let definition = default_content_pack().definition_id("Gray Ogre").unwrap();
    for reads in [false, true] {
        let mut names = vec!["Gray Ogre", "Gray Ogre", "Gray Ogre"];
        if reads {
            names.push("Luxurious Locomotive");
        }
        let mut game = priority_fixture_with_decklists(&names, DecklistMode::Open);
        let vehicle = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        let crewer = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        let (vehicle, crewer) = (
            game.permanent_object(vehicle).unwrap(),
            game.permanent_object(crewer).unwrap(),
        );
        game.state.turn.record_crew(crewer, vehicle);
        game.state.turn.record_crew(crewer, vehicle);
        let other = game
            .scenario_force_battlefield(PlayerId(1), "Gray Ogre", true)
            .unwrap();
        let other = game.permanent_object(other).unwrap();
        game.state.turn.record_crew(crewer, other);
        // The departed crewer still counts, but its own crew history stays
        // with the old appearance when it returns (CR 400.7).
        let departed = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        let departed = game.permanent_object(departed).unwrap();
        game.state.turn.record_crew(departed, vehicle);
        game.state.turn.record_crew(crewer, departed);
        let gone = game.move_object(departed, ZoneType::Graveyard);
        let returned = game.move_object(gone, ZoneType::Battlefield);
        game.scenario_refresh_priority().unwrap();
        let counts = game.state.turn.crewer_counts(game.history_reads());
        for object in [vehicle, other, crewer, departed, returned] {
            assert_eq!(
                counts(object),
                if reads {
                    game.state.turn.crewers_of(object)
                } else {
                    0
                }
            );
        }
        let obs = Observation::for_player(&game, player);
        for (rows, objects) in [
            (&obs.agent_permanents, &[vehicle, crewer, returned][..]),
            (&obs.opponent_permanents, &[other][..]),
        ] {
            assert_eq!(rows.len(), objects.len());
            for (row, &object) in rows.iter().zip(objects) {
                assert_eq!(row.crewers_this_turn, counts(object));
            }
        }
        for card_frames in [false, true] {
            let input = admitted_input(&game, card_frames);
            for count in [1, 2] {
                let expected = fact(TextTerm::CrewersThisTurn, number(count));
                let carriers = input
                    .nodes
                    .iter()
                    .filter(|node| {
                        node.definition == Some(definition.0) && node.programs.contains(&expected)
                    })
                    .count();
                assert_eq!(carriers, usize::from(reads), "reader present: {reads}");
            }
        }
    }
}

/// CR 702.171c: the Mounts a creature saddled this turn reach the model as an
/// edge only when a card in the game reads it (Giant Beaver), under both frame
/// layouts, never mix up with crew, and always reach the observation.
/// A departed Mount drops out of the model input.
#[test]
fn input_projects_saddled_mounts_when_the_roster_reads_it() {
    let player = PlayerId(0);
    for reads in [false, true] {
        let mut names = vec!["Gray Ogre", "Gray Ogre"];
        if reads {
            names.push("Giant Beaver");
        }
        let mut game = priority_fixture_with_decklists(&names, DecklistMode::Open);
        let mount = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        let saddler = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        let (mount, saddler) = (
            game.permanent_object(mount).unwrap(),
            game.permanent_object(saddler).unwrap(),
        );
        game.state.turn.record_saddle(saddler, mount);
        game.state.turn.record_saddle(saddler, mount);
        game.scenario_refresh_priority().unwrap();
        assert!(game.state.turn.saddled_by(saddler, mount));
        assert!(!game.state.turn.crewed_by(saddler, mount));
        let obs = Observation::for_player(&game, player);
        let rows: Vec<_> = obs
            .agent_permanents
            .iter()
            .map(|row| row.saddled_mounts.len())
            .collect();
        assert_eq!(rows.iter().sum::<usize>(), 1, "{rows:?}");
        for card_frames in [false, true] {
            let input = admitted_input(&game, card_frames);
            assert_eq!(
                answers(&input, "saddled").count(),
                usize::from(reads),
                "reader present: {reads}"
            );
            assert_eq!(answers(&input, "crewed").count(), 0);
        }
        game.move_object(mount, ZoneType::Graveyard);
        game.scenario_refresh_priority().unwrap();
        let departed = project(&game).unwrap().admit().unwrap();
        assert_eq!(answers(&departed, "saddled").count(), 0);
    }
}

/// CR 120.2: the damage log reaches the model only when a card in the game
/// reads it (Ojer Axonil's Temple of Power), under both frame layouts, summed
/// per (seat, combat, colors) on each seat's node, and a search fork keeps it.
#[test]
fn input_projects_damage_dealt_this_turn_when_the_roster_reads_it() {
    use crate::flow::turn::RecordedDamageDealt;
    use crate::state::mana::Color;
    let player = PlayerId(0);
    let facts = |input: &PolicyInput, term: TextTerm| -> Vec<Vec<(u16, i32)>> {
        let mut found: Vec<_> = input
            .nodes
            .iter()
            .flat_map(|node| node.programs.iter())
            .filter(|program| program.first() == Some(&term.word()))
            .cloned()
            .collect();
        found.sort();
        found
    };
    let temple = "Ojer Axonil, Deepest Might";
    let masks = "Case of the Burning Masks";
    for (roster, mode, reads, distinct) in [
        (&["Island"][..], DecklistMode::Open, false, false),
        (&[temple], DecklistMode::Open, true, false),
        (&[masks], DecklistMode::Open, true, true),
        (&[temple, masks], DecklistMode::Open, true, true),
        (&["Island"], DecklistMode::Closed, true, true),
        (&[masks], DecklistMode::Closed, true, true),
    ] {
        let mut game = priority_fixture_with_decklists(roster, mode);
        let [source, opponent] = [player, PlayerId(1)]
            .map(|seat| game.state.zones.zone_objects(ZoneType::Library, seat)[0]);
        let next = crate::state::zone::ZoneManager::successor_id(source).unwrap();
        for (combat, amount, colors, source) in [
            (false, 3, Color::Red.bit(), source),
            (false, 1, Color::Red.bit(), source),
            (true, 2, 0, next),
        ] {
            game.state.record_damage_dealt_log(RecordedDamageDealt {
                controller: player,
                combat,
                amount,
                colors,
                source: Some(source),
            });
        }
        game.state.record_damage_dealt_log(RecordedDamageDealt {
            controller: PlayerId(1),
            combat: false,
            amount: 9,
            colors: Color::Black.bit(),
            source: Some(opponent),
        });
        game.scenario_refresh_priority().unwrap();
        let fork = game.fork_unobserved();
        for card_frames in [false, true] {
            let input = admitted_input(&game, card_frames);
            let forked = admitted_input(&fork, card_frames);
            let sources = facts(&input, TextTerm::DamageSourcesThisTurn);
            let counts: Vec<_> = sources.iter().map(|p| p[1].1).collect();
            assert_eq!(
                counts,
                if distinct { &[1, 2][..] } else { &[] },
                "{roster:?}"
            );
            assert_eq!(sources, facts(&forked, TextTerm::DamageSourcesThisTurn));
            let seen = facts(&input, TextTerm::DamageDealtThisTurn);
            assert_eq!(
                seen.len(),
                if reads { 3 } else { 0 },
                "{roster:?} frames={card_frames} {seen:?}"
            );
            assert_eq!(
                seen,
                facts(&forked, TextTerm::DamageDealtThisTurn),
                "fork keeps the log"
            );
            if reads {
                let amounts: Vec<_> = seen.iter().map(|p| p[1].1).collect();
                assert_eq!(amounts, [2, 4, 9], "per seat, red noncombat 3+1 summed");
            }
        }
        assert_eq!(
            fork.state.turn.damage_dealt_this_turn(),
            game.state.turn.damage_dealt_this_turn()
        );
        if !reads {
            continue;
        }
        let red = &[(false, Color::Red.bit(), 4), (true, 0, 2)][..];
        let black = &[(false, Color::Black.bit(), 9)][..];
        for (viewer, own, other) in [(player, red, black), (PlayerId(1), black, red)] {
            let view = Observation::for_player(&fork, viewer);
            let counts = if !distinct {
                (0, 0)
            } else if viewer == player {
                (2, 1)
            } else {
                (1, 2)
            };
            assert_eq!(
                (
                    view.agent.damage_sources_this_turn,
                    view.opponent.damage_sources_this_turn
                ),
                counts
            );
            assert_eq!(view.agent.damage_dealt_this_turn, own);
            assert_eq!(view.opponent.damage_dealt_this_turn, other);
        }

        let turn = game.state.turn.turn_number;
        while game.state.turn.turn_number == turn {
            game.state.turn.advance_step();
        }
        let view = Observation::for_player(&game, player);
        assert_eq!(view.agent.damage_sources_this_turn, 0);
        assert_eq!(view.opponent.damage_sources_this_turn, 0);
        assert!(view.agent.damage_dealt_this_turn.is_empty());
        assert!(view.opponent.damage_dealt_this_turn.is_empty());
    }
}

#[test]
fn input_folds_graveyard_history_when_the_roster_cannot_read_it() {
    use TextTerm::{DiscardedThisTurn, FromBattlefieldThisTurn, PutIntoGraveyardThisTurn};

    let player = PlayerId(0);
    let definition = default_content_pack().definition_id("Gray Ogre").unwrap();
    let arrival = vec![PutIntoGraveyardThisTurn.word()];
    let folded = [(3., vec![])];
    let arrivals = [
        (1., vec![]),
        (1., vec![arrival.clone()]),
        (1., vec![arrival, vec![FromBattlefieldThisTurn.word()]]),
    ];
    let discards = [(2., vec![]), (1., vec![vec![DiscardedThisTurn.word()]])];
    for (roster_card, expected) in [
        ("Island", folded.as_slice()),
        ("Night Nurse, Healer of Heroes", arrivals.as_slice()),
        ("Spider-Islanders", discards.as_slice()),
        ("Norman Osborn", discards.as_slice()),
    ] {
        let names = ["Gray Ogre", "Gray Ogre", "Gray Ogre", roster_card];
        let mut game = priority_fixture_with_decklists(&names, DecklistMode::Open);
        let old = hand_card(&mut game, player, "Gray Ogre");
        game.move_object(old, ZoneType::Graveyard);
        game.state.turn.graveyard_arrivals.clear();
        let permanent = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        game.move_object(
            game.permanent_object(permanent).unwrap(),
            ZoneType::Graveyard,
        );
        let card = hand_card(&mut game, player, "Gray Ogre");
        let discard = game.discard_batch(EventBinding::None, DiscardCause::Cost(player), [card]);
        assert!(game.complete_immediate_batch(discard).unwrap()[0].committed);
        game.refresh_priority_actions(player);

        for card_frames in [false, true] {
            let input = admitted_input(&game, card_frames);
            let ogres: Vec<_> = input.nodes.iter().filter(|node| {
                node.definition == Some(definition.0)
                    && matches!(&node.data, NodeData::Object(object) if object.zone == ZoneType::Graveyard as i32 + 1)
            }).collect();
            assert_eq!(ogres.len(), expected.len(), "{roster_card}");
            for (count, programs) in expected {
                assert!(
                    ogres
                        .iter()
                        .any(|ogre| ogre.count == *count && ogre.programs == *programs),
                    "{roster_card}, card_frames={card_frames}: missing {count} × {programs:?}"
                );
            }
        }
    }
}

#[test]
fn drawn_this_turn_splits_hand_twins_only_with_recorded_history() {
    let owner = PlayerId(0);
    for reader in [false, true] {
        let roster_card = if reader { "Sylvan Library" } else { "Island" };
        let mut game = priority_fixture_with_decklists(&[roster_card], DecklistMode::Open);
        let held = hand_card(&mut game, owner, "Island");
        let top = game.state.zones.top(ZoneType::Library, owner).unwrap();
        if game.state[top].definition_id != game.state[held].definition_id {
            game.move_object(top, ZoneType::Exile);
        }
        game.draw_cards(owner, 1);
        // Leave both Islands unbound by land-play offers so policy input can fold them.
        game.state.turn.lands_played = 1;
        game.refresh_priority_actions(owner);

        let obs = Observation::for_player(&game, owner);
        let hand: Vec<_> = obs
            .agent_cards
            .iter()
            .filter(|c| c.zone == ZoneType::Hand)
            .collect();
        assert_eq!(hand.len(), 2);
        assert_eq!(
            hand.iter().filter(|c| c.drawn_this_turn).count(),
            usize::from(reader)
        );
        let json = obs.to_json();
        assert_eq!(
            json.matches("\"drawn_this_turn\":true").count(),
            usize::from(reader)
        );
        assert_eq!(
            crate::agent::observation_json::parse(&json)
                .unwrap()
                .agent_cards,
            obs.agent_cards
        );

        for card_frames in [false, true] {
            let input = admitted_input(&game, card_frames);
            let hand: Vec<_> = input.nodes.iter().filter(|node| {
                matches!(&node.data, NodeData::Object(object) if object.zone == ZoneType::Hand as i32 + 1)
            }).collect();
            assert_eq!(hand.len(), if reader { 2 } else { 1 });
            assert_eq!(hand.iter().map(|node| node.count).sum::<f32>(), 2.);
            assert_eq!(
                hand.iter()
                    .filter(|node| node
                        .programs
                        .contains(&vec![TextTerm::DrawnThisTurn.word()]))
                    .count(),
                usize::from(reader)
            );
        }
    }
}

#[test]
fn drawn_this_turn_stays_private_in_a_revealed_hand_and_expires() {
    use crate::{flow::turn::PlayerControl, state::ability::PlayerControlDuration};

    let [viewer, owner] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture(&["Telepathy"]);
    game.scenario_force_battlefield(viewer, "Telepathy", true)
        .unwrap();
    game.draw_cards(owner, 1);
    let drawn = game.state.zones.zone_objects(ZoneType::Hand, owner)[0];
    let has_fact = |game: &mut Game, seat, expected| {
        game.refresh_priority_actions(seat);
        let obs = Observation::for_player(game, seat);
        let cards = if seat == owner {
            &obs.agent_cards
        } else {
            &obs.opponent_cards
        };
        let card = cards
            .iter()
            .find(|card| card.zone == ZoneType::Hand)
            .unwrap();
        assert_eq!(card.drawn_this_turn, expected);
        for card_frames in [false, true] {
            let input = admitted_input(game, card_frames);
            let card = input.nodes.iter().find(|node| {
                matches!(&node.data, NodeData::Object(object) if object.zone == ZoneType::Hand as i32 + 1)
            }).unwrap();
            assert_eq!(
                card.programs
                    .contains(&vec![TextTerm::DrawnThisTurn.word()]),
                expected
            );
        }
    };
    has_fact(&mut game, owner, true);
    has_fact(&mut game, viewer, false);
    game.state.turn.player_controls.push(PlayerControl {
        player: owner,
        controller: viewer,
        duration: PlayerControlDuration::NextTurn,
        active: true,
        extra_turn_after: false,
    });
    has_fact(&mut game, viewer, true);
    game.state.turn.player_controls.clear();

    let mut bounced = game.clone();
    let exiled = bounced.move_object(drawn, ZoneType::Exile);
    bounced.move_object(exiled, ZoneType::Hand);
    has_fact(&mut bounced, owner, false);
    let turn_number = game.state.turn.turn_number;
    while game.state.turn.turn_number == turn_number {
        game.state.turn.advance_step();
    }
    has_fact(&mut game, owner, false);
}

#[test]
fn drawn_this_turn_does_not_split_revealed_opponent_hand_twins() {
    let [viewer, owner] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture(&["Telepathy", "Sylvan Library"]);
    game.scenario_force_battlefield(viewer, "Telepathy", true)
        .unwrap();
    game.scenario_force_battlefield(owner, "Sylvan Library", true)
        .unwrap();
    let held = hand_card(&mut game, owner, "Island");
    loop {
        let top = game.state.zones.top(ZoneType::Library, owner).unwrap();
        if game.state[top].definition_id == game.state[held].definition_id {
            break;
        }
        game.move_object(top, ZoneType::Exile);
    }
    game.draw_cards(owner, 1);
    let hand = game.state.zones.zone_objects(ZoneType::Hand, owner);
    assert_eq!(hand.len(), 2);
    let drawn = hand.iter().copied().find(|&object| object != held).unwrap();
    assert!(game.view_for_seat(owner).drawn_this_turn(drawn));
    assert!(!game.interchangeable(held, drawn));
    game.refresh_priority_actions(viewer);

    let mut no_history = game.clone();
    no_history
        .state
        .turn
        .drawn_this_turn
        .retain(|object| *object != drawn);
    for card_frames in [false, true] {
        for root in [&game, &no_history] {
            let input = admitted_input(root, card_frames);
            let hand: Vec<_> = input.nodes.iter().filter(|node| {
                matches!(&node.data, NodeData::Object(object) if object.zone == ZoneType::Hand as i32 + 1)
            }).collect();
            assert_eq!(hand.len(), 1);
            assert_eq!(hand[0].count, 2.);
            assert!(!hand[0]
                .programs
                .contains(&vec![TextTerm::DrawnThisTurn.word()]));
        }
    }
}

#[test]
fn drawn_this_turn_does_not_split_revealed_hand_discard_offers() {
    use crate::agent::action::ActionSpaceKind;

    let [viewer, owner] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture(&[
        "Duress",
        "Swamp",
        "Telepathy",
        "Sylvan Library",
        "Fancy Footwork",
        "Fancy Footwork",
    ]);
    game.scenario_force_battlefield(viewer, "Telepathy", true)
        .unwrap();
    game.scenario_force_battlefield(viewer, "Swamp", true)
        .unwrap();
    game.scenario_force_battlefield(owner, "Sylvan Library", true)
        .unwrap();
    hand_card(&mut game, viewer, "Duress");
    for _ in 0..2 {
        hand_card(&mut game, owner, "Fancy Footwork");
    }
    let mut copies = game
        .state
        .zones
        .zone_objects(ZoneType::Hand, owner)
        .to_vec();
    copies.sort_unstable();
    let [survivor, alias] = copies.try_into().unwrap();
    game.state.turn.drawn_this_turn.push(alias);
    let mut owner_priority = game.clone();
    *owner_priority.state.mana_pool_mut(owner) = Mana::parse("WWW").into();
    owner_priority.create_token("token.ally", owner).unwrap();
    owner_priority.refresh_priority_actions(owner);
    assert_eq!(
        owner_priority
            .action_space()
            .unwrap()
            .actions
            .iter()
            .filter(|action| matches!(action, Action::CastSpell { .. }))
            .count(),
        2
    );
    let mut cleared = game.clone();
    cleared.state.turn.drawn_this_turn.clear();
    for branch in [&mut game, &mut cleared] {
        branch.scenario_refresh_priority().unwrap();
        step_offer(branch, |action| matches!(action, Action::CastSpell { .. }));
        if branch
            .action_space()
            .unwrap()
            .actions
            .iter()
            .any(|action| matches!(action, Action::ChooseTarget { .. }))
        {
            step_offer(branch, |action| {
                matches!(action, Action::ChooseTarget { .. })
            });
        }
        for _ in 0..2 {
            step_offer(branch, |action| {
                matches!(action, Action::PassPriority { .. })
            });
        }
        let space = branch.action_space().unwrap();
        assert_eq!(space.kind, ActionSpaceKind::Discard);
        assert_eq!(
            space.actions,
            [Action::SelectCard {
                player: viewer,
                object: survivor
            }]
        );
        assert_eq!(
            branch.resolve_action_index(
                space,
                &Action::SelectCard {
                    player: viewer,
                    object: alias
                }
            ),
            Some(0)
        );
    }
    assert_eq!(
        Observation::for_player(&game, viewer),
        Observation::for_player(&cleared, viewer)
    );
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        assert_eq!(offers(&input).count(), 1);
        assert_eq!(input, admitted_input(&cleared, card_frames));
    }
}

/// CR 702.82a: devour is a choice made as the creature enters.
#[test]
fn input_admits_a_devour_choice() {
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Famished Worldsire", "Forest"]);
    game.scenario_force_battlefield(player, "Forest", true)
        .unwrap();
    hand_card(&mut game, player, "Famished Worldsire");
    *game.state.mana_pool_mut(player) = Mana::parse("GGGGGGGG").into();
    game.scenario_refresh_priority().unwrap();
    step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
    for _ in 0..4 {
        if game.state.suspended_decision.is_some() {
            break;
        }
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    assert_eq!(
        game.decision_context(player).unwrap().stage,
        "as_enters_sacrifice"
    );
    for card_frames in [false, true] {
        admitted_input(&game, card_frames);
    }
}

#[test]
fn play_grant_program_preserves_positional_tails_and_appends_adventure_only() {
    use crate::{agent::ability_description::condition_text, state::ability::Condition};

    // The 0.4.x tuple is bare until the first later term is present.
    let cost = ManaCost::parse("{1}{B}");
    let grant = CastPermissionData {
        cost: Some(cost.clone()),
        this_turn: true,
        own_turn_only: true,
        after_turn: Some(3),
        source_permanent_id: Some(9),
        any_mana: true,
        foretold: true,
        ..permission_for(0)
    };
    let condition = condition_text("permanent", &Condition::YourTurn);
    let increase = ManaCost::parse("{2}");
    for viewer in [0, 1] {
        let base = (
            viewer == 0,
            Some(&cost),
            true,
            false,
            true,
            Some(3u32),
            true,
            false,
            true,
            false,
            true,
        );
        let check = |data: &CastPermissionData, expected: Program| {
            let actual = grant_program(data, viewer).unwrap();
            assert_eq!(actual, expected);
            admit_words(actual).unwrap();
        };
        check(&grant, program(&base).unwrap());
        let mut data = grant.clone();
        data.on_adventure = true;
        check(&data, program(&(base, true)).unwrap());
        data.on_adventure = false;
        data.follows_source_controller = true;
        check(&data, program(&(base, false, true)).unwrap());
        data.follows_source_controller = false;
        data.flashback = true;
        check(&data, program(&(base, false, false, true)).unwrap());

        // Each named term must independently open the extension, keeping
        // all three positional flags even when they are false.
        macro_rules! extension {
            ($key:ident, $value:expr, $expected:expr) => {{
                let data = CastPermissionData {
                    $key: $value,
                    ..grant.clone()
                };
                let ext = PlayGrantExtension {
                    $key: $expected,
                    ..Default::default()
                };
                check(&data, program(&(base, false, false, false, ext)).unwrap());
            }};
            ($key:ident) => {
                extension!($key, true, true)
            };
        }
        extension!(any_color);
        extension!(prepared);
        extension!(face_down);
        extension!(condition, Some(condition.clone()), Some(condition.as_str()));
        extension!(play_lands);
        extension!(pay_life);
        extension!(put_lore_counter_on_source);
        extension!(until_your_next_end_step);
        extension!(one_of);
        extension!(cost_increase, Some(increase.clone()), Some(&increase));
        extension!(lands_enter_tapped);
        extension!(warped);
        extension!(plotted);
        extension!(harmonize);
        extension!(adventure_only);
        extension!(until_next_turn_of, Some(viewer), Some(true));

        let data = CastPermissionData {
            face_down: true,
            cost_increase: Some(increase.clone()),
            adventure_only: true,
            ..grant.clone()
        };
        let extension = PlayGrantExtension {
            face_down: true,
            cost_increase: Some(&increase),
            adventure_only: true,
            ..Default::default()
        };
        let expected = program(&(base, false, false, false, &extension)).unwrap();
        let position = |name| expected.iter().position(|&w| w == field(name)).unwrap();
        assert!(position("face_down") < position("cost_increase"));
        assert!(position("cost_increase") < position("adventure_only"));
        check(&data, expected);
    }
}

#[test]
fn input_binds_each_graveyard_grant_to_its_own_program() {
    use crate::state::permission::{PlayCost, PlayDuration, PlayTerms};

    let player = PlayerId(0);
    let mut game = priority_fixture(&["Gray Ogre", "Hill Giant"]);
    let source = game
        .scenario_force_battlefield(player, "Hill Giant", true)
        .unwrap();
    let source = game.permanent_object(source).unwrap();
    let card = hand_card(&mut game, player, "Gray Ogre");
    let card = game.move_object(card, ZoneType::Graveyard);
    game.state
        .object_counters
        .entry(card)
        .or_default()
        .change(CounterKind::Lore, 2);
    let mut expected = Vec::new();
    for cost in [PlayCost::Normal, PlayCost::WithoutPayingManaCost] {
        let terms = PlayTerms {
            cost,
            ..PlayTerms::default()
        };
        let mut grant = PlayGrant::new(card, player, PlayDuration::WhileInZone, terms);
        grant.source = Some(source);
        let face = game.grant_display_face(&grant, player).unwrap();
        let data = CastPermissionData::from_grant(&game, &grant, player, face);
        expected.push(grant_program(&data, game.state.players[player.0].id.0 as i32).unwrap());
        game.state.cast_permissions.grant(grant);
    }
    game.refresh_priority_actions(player);
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        let grantees: Vec<_> = answers(&input, "grantee").collect();
        assert_eq!(grantees.len(), 2);
        let node = &input.nodes[grantees[0].source];
        assert!(node
            .programs
            .contains(&vec![TextTerm::PutIntoGraveyardThisTurn.word()]));
        assert!(node
            .programs
            .contains(&program(&(CounterKind::Lore, 2)).unwrap()));
        for (edge, terms) in grantees.into_iter().zip(&expected) {
            let span = edge.span.as_ref().unwrap();
            assert_eq!((span.start, span.end), (0, terms.len()));
            assert_eq!(&input.nodes[edge.source].programs[span.text], terms);
            assert!(input.edges.iter().any(|link| {
                link.source == edge.source
                    && link.span.as_ref() == Some(span)
                    && link.kind == EdgeKind::Source.word()
                    && input.nodes[link.target].definition
                        == Some(game.state[source].definition_id.0)
            }));
        }
    }
}

#[test]
fn buyback_is_public_in_both_layouts_only_when_paid() {
    use crate::state::stack_object::AnnouncedPrintedCost;
    let player = PlayerId(0);
    let buyback = fact(
        TextTerm::CastWith,
        program(&AnnouncedPrintedCost::Buyback).unwrap(),
    );
    for paid in [false, true] {
        let mut game = priority_fixture(&["Corpse Dance"]);
        let card = hand_card(&mut game, player, "Corpse Dance");
        *game.state.mana_pool_mut(player) = Mana::parse("4B").into();
        game.scenario_refresh_priority().unwrap();
        step_offer(
            &mut game,
            |a| matches!(a, Action::CastSpell { object, .. } if *object == card),
        );
        step_offer(&mut game, |a| {
            matches!(
                (paid, a),
                (true, Action::PayCost { .. }) | (false, Action::Decline { .. })
            )
        });
        check_views(&game, |input| {
            let json = Observation::for_player(&game, input.viewer).to_json();
            assert_eq!(json.contains("\"buyback\""), paid);
            let view: Observation = serde_json::from_str(&json).unwrap();
            assert_eq!(view.stack_objects[0].buyback, paid);
            assert!(!view.stack_objects[0].kicked);
            assert_eq!(
                input
                    .nodes
                    .iter()
                    .any(|node| node.programs.contains(&buyback)),
                paid
            );
        });
    }
}

#[test]
fn collected_evidence_is_public_in_both_layouts_only_when_paid() {
    use crate::state::stack_object::AnnouncedPrintedCost;
    let player = PlayerId(0);
    let evidence = fact(
        TextTerm::CastWith,
        program(&AnnouncedPrintedCost::CollectEvidence).unwrap(),
    );
    for paid in [false, true] {
        let mut game = priority_fixture(&["Analyze the Pollen", "Serra Angel", "Gray Ogre"]);
        for name in ["Serra Angel", "Gray Ogre"] {
            let card = hand_card(&mut game, player, name);
            game.move_object(card, ZoneType::Graveyard);
        }
        let spell = hand_card(&mut game, player, "Analyze the Pollen");
        *game.state.mana_pool_mut(player) = Mana::parse("G").into();
        game.scenario_refresh_priority().unwrap();
        step_offer(
            &mut game,
            |a| matches!(a, Action::CastSpell { object, .. } if *object == spell),
        );
        step_offer(&mut game, |a| {
            matches!(
                (paid, a),
                (true, Action::PayCost { .. }) | (false, Action::Decline { .. })
            )
        });
        while paid && game.state.stack_objects.is_empty() {
            let slot = game
                .action_space()
                .unwrap()
                .actions
                .iter()
                .position(|a| matches!(a, Action::SelectCard { .. }))
                .expect("evidence selection");
            game.step(slot).unwrap();
        }
        check_views(&game, |input| {
            let json = Observation::for_player(&game, input.viewer).to_json();
            assert_eq!(json.contains("\"evidence_collected\""), paid);
            let view: Observation = serde_json::from_str(&json).unwrap();
            assert_eq!(view.stack_objects[0].evidence_collected, paid);
            assert!(!view.stack_objects[0].kicked);
            assert_eq!(
                input
                    .nodes
                    .iter()
                    .any(|node| node.programs.contains(&evidence)),
                paid
            );
        });
    }
}

#[test]
fn faerie_fencing_cast_condition_is_public_in_both_layouts_only_when_it_held() {
    let player = PlayerId(0);
    let condition = vec![TextTerm::CastConditionMet.word()];
    for faerie in [false, true] {
        let mut game =
            priority_fixture(&["Faerie Fencing", "Spellstutter Sprite", "Shivan Dragon"]);
        let dragon = game
            .scenario_force_battlefield(PlayerId(1), "Shivan Dragon", true)
            .unwrap();
        if faerie {
            game.scenario_force_battlefield(player, "Spellstutter Sprite", true)
                .unwrap();
        }
        let spell = hand_card(&mut game, player, "Faerie Fencing");
        *game.state.mana_pool_mut(player) = Mana::parse("1B").into();
        game.scenario_refresh_priority().unwrap();
        step_offer(
            &mut game,
            |a| matches!(a, Action::CastSpell { object, .. } if *object == spell),
        );
        step_offer(&mut game, |a| {
            matches!(a, Action::ChooseMode { mode: 1, .. })
        });
        step_offer(
            &mut game,
            |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == dragon),
        );
        check_views(&game, |input| {
            assert_eq!(
                input
                    .nodes
                    .iter()
                    .any(|node| node.programs.contains(&condition)),
                faerie
            );
        });
    }
}

#[test]
fn the_end_search_offers_library_copies_without_leaking_the_library() {
    let player = PlayerId(0);
    let mut game = priority_fixture(&["The End", "Hill Giant", "Hill Giant"]);
    let giant = game
        .scenario_force_battlefield(PlayerId(1), "Hill Giant", true)
        .unwrap();
    let spell = hand_card(&mut game, player, "The End");
    *game.state.mana_pool_mut(player) = Mana::parse("2BB").into();
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == spell),
    );
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == giant),
    );
    while !game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .any(|a| matches!(a, Action::SelectCard { .. }))
    {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    // CR 701.19: the searcher sees the searched library while the decision is
    // pending; the library's owner and nobody else's view may.
    let chooser = game.action_space().unwrap().player.unwrap();
    for card_frames in [false, true] {
        for viewer in [chooser, game.next_player(chooser)] {
            let input = project_for_player(&game, viewer, usize::MAX, card_frames)
                .unwrap()
                .admit()
                .unwrap();
            let library = zone_definitions(&input, ZoneType::Library);
            if viewer == chooser {
                assert!(!library.is_empty());
            } else {
                assert!(library.is_empty(), "{library:?}");
            }
        }
    }
}

#[test]
fn compleated_stack_payment_is_public_in_both_layouts() {
    use crate::flow::decision::Decision;
    const NISSA: &str = "Nissa, Ascended Animist";
    let player = PlayerId(0);
    for (name, mana, paid, visible) in [
        (NISSA, "3GGGG", 0, 0),
        (NISSA, "3GGG", 1, 1),
        (NISSA, "3GG", 2, 2),
        ("Dismember", "1", 2, 0),
        ("Phyrexian Metamorph", "3", 1, 0),
    ] {
        let mut game = priority_fixture(&[name, "Doubling Season", "Gray Ogre"]);
        let card = hand_card(&mut game, player, name);
        game.scenario_force_battlefield(player, "Doubling Season", true)
            .unwrap();
        let ogre = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        *game.state.mana_pool_mut(player) = Mana::parse(mana).into();
        game.scenario_refresh_priority().unwrap();
        check_views(&game, |_| {});
        step_offer(
            &mut game,
            |a| matches!(a, Action::CastSpell { object, .. } if *object == card),
        );
        if name == "Dismember" {
            step_offer(
                &mut game,
                |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == ogre),
            );
        }
        for _ in 0..paid {
            step_offer(&mut game, |a| matches!(a, Action::ChooseMode { .. }));
        }
        if game
            .action_space()
            .unwrap()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. }))
        {
            step_offer(&mut game, |a| matches!(a, Action::PayCost { .. }));
        }
        assert_eq!(game.state.players[0].life, 20 - 2 * paid);
        check_views(&game, |input| {
            let json = Observation::for_player(&game, input.viewer).to_json();
            assert_eq!(json.contains("phyrexian_paid_with_life"), visible > 0);
            let view: Observation = serde_json::from_str(&json).unwrap();
            assert_eq!(view.stack_objects[0].phyrexian_paid_with_life, visible);
            let term = TextTerm::PhyrexianPaidWithLife;
            let mut facts = input
                .nodes
                .iter()
                .flat_map(|node| &node.programs)
                .filter(|p| p.first() == Some(&term.word()));
            assert_eq!(
                facts.next(),
                (visible > 0)
                    .then(|| fact(term, number(i32::from(visible))))
                    .as_ref()
            );
            assert!(facts.next().is_none());
        });
        if visible > 0 {
            for _ in 0..2 {
                step_offer(&mut game, pass_priority);
            }
            assert!(matches!(
                game.state.suspended_decision.as_ref().map(|s| &s.decision),
                Some(Decision::OrderReplacement { .. })
            ));
            check_views(&game, |_| {});
            game.step(0).unwrap();
            step_offer(&mut game, |a| {
                matches!(
                    a,
                    Action::ActivateAbility {
                        ability_index: 0,
                        ..
                    }
                )
            });
            check_views(&game, |_| {});
        }
    }
}

#[test]
fn input_projects_stack_spell_origin_keywords_and_mana() {
    use crate::{
        agent::effect_execution::ManaSpent,
        state::{
            mana::SpendEffect,
            permission::{PlayDuration, PlayTerms},
        },
    };

    let player = PlayerId(0);
    for (decklists, has_reader, bonus, show_mana) in [
        (DecklistMode::Open, false, false, false),
        (DecklistMode::Open, true, false, true),
        (DecklistMode::Closed, false, false, true),
        (DecklistMode::Open, false, true, true),
    ] {
        let mut names = vec!["Gray Ogre"];
        if has_reader {
            names.push("Toph, Greatest Earthbender");
        }
        let mut game = priority_fixture_with_decklists(&names, decklists);
        let card = hand_card(&mut game, player, "Gray Ogre");
        let characteristics = fact(
            TextTerm::EffectiveCharacteristics,
            program(&(
                &game.state[card].types.types,
                Keywords::of(&[Keyword::SplitSecond]),
            ))
            .unwrap(),
        );
        let card = game.move_object(card, ZoneType::Graveyard);
        game.state.cast_permissions.grant(PlayGrant::new(
            card,
            player,
            PlayDuration::ThisTurn,
            PlayTerms::default(),
        ));
        *game.state.mana_pool_mut(player) = Mana::parse("2R").into();
        game.refresh_priority_actions(player);
        step_offer(
            &mut game,
            |a| matches!(a, Action::CastSpell { object, .. } if *object == card),
        );
        let Some(StackObject::Spell(spell)) = game.state.stack_objects_mut().last_mut() else {
            panic!("expected a cast spell");
        };
        if bonus {
            // Apply a spend rider that has no evergreen keyword column.
            let mut units = spell.spent.mana().to_vec();
            units[0].effect = Some(SpendEffect::SpellGainsKeyword {
                spell: Default::default(),
                keyword: Keyword::SplitSecond,
            });
            spell.spent = PaymentReceipt::NONE;
            spell.spent.record_mana(units);
        }
        let mana = program(&ManaSpent::of(&spell.spent)).unwrap();
        let target = Target::StackSpell(spell.object);
        let cast_from = fact(TextTerm::CastFrom, program(&ZoneType::Graveyard).unwrap());
        game.copy_stack_object(target, player, &[], None).unwrap();
        for card_frames in [false, true] {
            let input = admitted_input(&game, card_frames);
            let mut spells = 0;
            for node in &input.nodes {
                let NodeData::Object(data) = &node.data else {
                    continue;
                };
                if data.stack_depth > 0 {
                    spells += 1;
                    let cast = data.is_copy == 0;
                    assert_eq!(node.programs.contains(&cast_from), cast);
                    assert_eq!(node.programs.contains(&mana), cast && show_mana);
                    assert_eq!(node.programs.contains(&characteristics), cast && bonus);
                }
            }
            assert_eq!(spells, 2);
        }
    }
}

#[test]
fn input_projects_stack_ability_source_and_paid_power() {
    let [player, opponent] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture(&["Heartfire Immolator", "Hill Giant", "Gray Ogre"]);
    let immolator = game
        .scenario_force_battlefield(player, "Heartfire Immolator", true)
        .unwrap();
    let source = game.permanent_object(immolator).unwrap();
    let target = game
        .scenario_force_battlefield(opponent, "Hill Giant", true)
        .unwrap();
    game.scenario_force_battlefield(opponent, "Gray Ogre", true)
        .unwrap();
    *game.state.mana_pool_mut(player) = Mana::parse("R").into();
    game.refresh_priority_actions(player);
    step_offer(
        &mut game,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == immolator),
    );
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(chosen), .. } if *chosen == target),
    );
    assert!(game.state.permanent_of(source).is_none());
    let value = ObjectSelector::This.property(ObjectProperty::Power, Aggregate::Sum);
    let source_power = program(&(&value, 2)).unwrap();
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        assert!(input.nodes.iter().any(|node| {
            matches!(&node.data, NodeData::Effect(data) if data.stack_depth == 1)
                && node.programs.contains(&source_power)
        }));
    }

    let mut game = priority_fixture(&["Lumen-Class Frigate", "Hill Giant", "Gray Ogre"]);
    let frigate = game
        .scenario_force_battlefield(player, "Lumen-Class Frigate", true)
        .unwrap();
    let giant = game
        .scenario_force_battlefield(player, "Hill Giant", true)
        .unwrap();
    let payer = game.permanent_object(giant).unwrap();
    game.scenario_force_battlefield(player, "Gray Ogre", true)
        .unwrap();
    game.refresh_priority_actions(player);
    step_offer(
        &mut game,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == frigate),
    );
    step_offer(
        &mut game,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == payer),
    );
    let Some(StackObject::ActivatedAbility(ability)) = game.state.stack_objects.last() else {
        panic!("expected a station ability");
    };
    let amount = ability
        .bound
        .effects()
        .find_map(Effect::paid_cost_amount)
        .unwrap();
    let paid_power = program(&(&amount, 3)).unwrap();
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        assert!(input.nodes.iter().any(|node| {
            matches!(&node.data, NodeData::Effect(data) if data.stack_depth == 1)
                && node.programs.contains(&paid_power)
        }));
    }
}

#[test]
fn input_projects_stack_ability_history_after_departure() {
    use crate::flow::proposed_event::ProposedDamageTarget;

    let [player, opponent] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture_with_decklists(&["Steel Hellkite"], DecklistMode::Open);
    let hellkite = game
        .scenario_force_battlefield(player, "Steel Hellkite", true)
        .unwrap();
    let source = game.permanent_object(hellkite).unwrap();
    assert!(
        game.commit_damage(
            Some(source),
            ProposedDamageTarget::Player(opponent),
            1,
            true
        )
        .committed
    );
    *game.state.mana_pool_mut(player) = Mana::parse("2").into();
    game.refresh_priority_actions(player);
    step_offer(
        &mut game,
        |a| matches!(a, Action::ActivateAbility { permanent, ability_index: 1, .. } if *permanent == hellkite),
    );
    step_offer(&mut game, |a| {
        matches!(a, Action::ChooseMode { mode: 0, .. })
    });
    for departed in [false, true] {
        if departed {
            game.move_object(source, ZoneType::Graveyard);
            game.refresh_priority_actions(player);
        }
        for card_frames in [false, true] {
            let input = admitted_input(&game, card_frames);
            let [edge] = answers(&input, "dealt_combat_damage_to").collect::<Vec<_>>()[..] else {
                panic!("expected one combat-hit edge");
            };
            assert_eq!(
                matches!(&input.nodes[edge.source].data, NodeData::Effect(data) if data.stack_depth == 1),
                departed
            );
            assert!(
                matches!(&input.nodes[edge.target].data, NodeData::Player(data) if data.is_viewer == 0)
            );
        }
    }

    let mut game = priority_fixture(&["Venom Connoisseur"]);
    let connoisseur = game
        .scenario_force_battlefield(player, "Venom Connoisseur", true)
        .unwrap();
    let source = game.permanent_object(connoisseur).unwrap();
    let trigger = |game: &mut Game| {
        game.create_token("token.ally", player).unwrap();
        game.process_game_events();
        assert!(game.flush_triggers().is_none());
    };
    trigger(&mut game);
    game.resolve_top_of_stack().unwrap();
    trigger(&mut game);
    game.move_object(source, ZoneType::Graveyard);
    game.refresh_priority_actions(player);
    let resolved = fact(TextTerm::AbilityResolved, number(1));
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        assert!(input.nodes.iter().any(|node| {
            matches!(&node.data, NodeData::Effect(data) if data.stack_depth == 1)
                && node.programs.contains(&resolved)
        }));
    }
}

#[test]
fn every_player_history_bit_emits_a_distinct_input_fact() {
    use crate::{
        agent::record_vocabulary::PLAYER_HISTORY_WITNESS,
        flow::{
            history_reads::PlayerHistoryFact,
            turn::{Bending, CompletedTurn, PlayerTurnHistory},
        },
        state::ability::HistoryTurn,
    };
    use std::{collections::HashSet, sync::Arc};

    let mut game = priority_fixture(&["Gray Ogre"]);
    let seat = PlayerId(1);
    let cast_object = hand_card(&mut game, PlayerId(0), "Gray Ogre");
    let turn = &mut game.state.turn;
    turn.history[seat.0] = PlayerTurnHistory {
        bent: Bending::ALL.iter().fold(0, |bits, &kind| bits | kind as u8),
        ..PLAYER_HISTORY_WITNESS
    };
    let casts = Arc::make_mut(&mut turn.casts);
    casts.unidentified[seat.0] = 1;
    // A spell cast from hand, which the from-hand count reads (CR 601.2a).
    casts.this_turn[seat.0].push(crate::flow::turn::RecordedCast {
        object: cast_object,
        profile: crate::state::card::SpellProfile::Front,
        outside_hand: false,
        ordinal: 0,
    });
    casts.previous = Some(Arc::new(CompletedTurn {
        active_player: PlayerId(0),
        casts: casts.this_turn.clone(),
        unidentified: casts.unidentified,
        history: turn.history,
    }));

    let mut distinct = HashSet::new();
    for when in [HistoryTurn::ThisTurn, HistoryTurn::LastTurn] {
        for &fact in PlayerHistoryFact::ALL {
            let mut programs = Vec::new();
            runtime_facts::player_programs(&game, seat, fact.reader(when), &mut programs).unwrap();
            // The speed trigger's once-per-turn mark is a standing player fact, not a history read.
            programs.retain(|text| text != &vec![TextTerm::SpeedTriggerFired.word()]);
            let expected = match fact {
                PlayerHistoryFact::Bent => Bending::ALL.len(),
                _ => 1,
            };
            assert_eq!(programs.len(), expected, "{fact:?} {when:?}");
            for text in programs {
                assert!(!text.is_empty(), "{fact:?} {when:?}");
                assert_eq!(
                    text.contains(&variant("HistoryTurn::LastTurn")),
                    when == HistoryTurn::LastTurn
                );
                admit_words(text.iter().copied()).unwrap();
                assert!(distinct.insert(text), "{fact:?} {when:?} repeats a program");
            }
        }
    }
}

#[test]
fn input_player_history_uses_only_the_turn_and_count_read_by_the_roster() {
    use crate::flow::turn::{CompletedTurn, PlayerTurnHistory};
    use std::sync::Arc;

    let mut game = priority_fixture_with_decklists(&["Command the Stage"], DecklistMode::Open);
    let seat = game.active_player();
    game.state.turn.history[seat.0].noncombat_damage_taken = 5;
    game.state.turn.history[seat.0].cards_drawn = 7;
    let mut last_history = [PlayerTurnHistory::default(); 2];
    last_history[seat.0].noncombat_damage_taken = 3;
    Arc::make_mut(&mut game.state.turn.casts).previous = Some(Arc::new(CompletedTurn {
        active_player: seat,
        casts: Default::default(),
        unidentified: [0; 2],
        history: last_history,
    }));
    game.scenario_refresh_priority().unwrap();
    let reading = project(&game).unwrap().admit().unwrap();
    let node = reading
        .nodes
        .iter()
        .find(|node| matches!(&node.data, NodeData::Player(player) if player.active > 0))
        .unwrap();
    assert!(node.programs.contains(&vec![
        variant("TurnCount::NoncombatDamageTaken"),
        variant("HistoryTurn::LastTurn"),
        (TokenKind::Integer as u16, 3),
    ]));
    assert!(node
        .programs
        .contains(&vec![TextTerm::WasActiveLastTurn.word()]));
    assert!(!node.programs.iter().any(|entry| {
        entry
            == &vec![
                variant("TurnCount::NoncombatDamageTaken"),
                (TokenKind::Integer as u16, 5),
            ]
            || entry.first() == Some(&variant("TurnCount::CardsDrawn"))
    }));
    game.pool_history_reads = Default::default();
    let unread = project(&game).unwrap().admit().unwrap();
    assert!(!unread
        .nodes
        .iter()
        .flat_map(|node| &node.programs)
        .any(|entry| { entry.first() == Some(&variant("TurnCount::NoncombatDamageTaken")) }));
}

#[test]
fn upkeep_only_phases_and_combats_are_encoded_in_execution_order() {
    use crate::{flow::turn::AdditionalCombat, state::ability::AdditionalStep};
    let mut game = priority_fixture(&[]);
    game.scenario_refresh_priority().unwrap();
    let turn = &mut game.state.turn;
    for _ in 0..2 {
        turn.push_additional_combat(AdditionalCombat::default());
    }
    let mut legacy = game.clone();
    legacy.state.turn.add_steps(AdditionalStep::Upkeep, 3);
    game.state
        .turn
        .add_steps(AdditionalStep::UpkeepAfterPhase, 3);
    let mut reversed = game.clone();
    reversed.state.turn.additional_phases.make_mut().reverse();
    let upkeep = fact(TextTerm::AdditionalUpkeepSteps, number(3));
    let combat = fact(TextTerm::AdditionalCombat, number(2));
    for card_frames in [false, true] {
        for (game, expected) in [
            (&game, [&upkeep, &combat]),
            (&reversed, [&combat, &upkeep]),
            (&legacy, [&combat, &upkeep]),
        ] {
            let input = admitted_input(game, card_frames);
            let programs: Vec<_> = input
                .nodes
                .iter()
                .flat_map(|node| &node.programs)
                .filter(|entry| {
                    [TextTerm::AdditionalCombat, TextTerm::AdditionalUpkeepSteps]
                        .iter()
                        .any(|term| entry.first() == Some(&term.word()))
                })
                .collect();
            assert_eq!(programs, expected);
        }
    }
}

#[test]
fn input_player_schedule_and_permanent_use_facts_reach_the_board() {
    use crate::{
        flow::{
            combat::CombatState,
            turn::{AdditionalCombat, ExtraTurn},
        },
        state::{
            ability::AbilityKey,
            card::{ActivatedAbilityDefinition, CardType},
            predicate::CardPredicate,
        },
    };
    let (player, opponent) = (PlayerId(0), PlayerId(1));
    let mut game = priority_fixture(&["Gray Ogre", "Qutrub Forayer"]);
    let ogre = game
        .scenario_force_battlefield(opponent, "Gray Ogre", true)
        .unwrap();
    let creature = game.permanent_object(ogre).unwrap();
    gain_control_until_end_of_turn(&mut game, player, creature);
    assert_eq!(
        game.state.permanents[ogre].as_ref().unwrap().controller,
        player
    );
    let reader = game
        .scenario_force_battlefield(opponent, "Qutrub Forayer", true)
        .unwrap();
    let recipient = game.permanent_object(reader).unwrap();
    let row = game.state.permanents[ogre].as_mut().unwrap();
    row.transforms = 2;
    row.loyalty_activated_this_turn = true;
    let permanent_id = row.id;
    game.state.players[player.0]
        .counters
        .change(CounterKind::Poison, 2);
    game.state.players[player.0].enduring_story = true;
    game.state.players[player.0].citys_blessing = true;
    game.state.players[player.0].speed = 3;
    game.state.players[player.0].dungeon = crate::state::dungeon::PlayerDungeon {
        current: Some((crate::state::dungeon::DungeonId::TombOfAnnihilation, 2)),
        completed: 0b001,
    };
    game.state.mark_speed_trigger_fired(player);
    game.state
        .turn
        .extra_turns
        .extend([ExtraTurn::plain(player), ExtraTurn::plain(player)]);
    let combat = AdditionalCombat {
        attackers: Some(CardPredicate::land()),
        followed_by_main: false,
        after_main: false,
    };
    for combat in [
        AdditionalCombat::default(),
        combat.clone(),
        AdditionalCombat::default(),
    ] {
        game.state.turn.push_additional_combat(combat);
    }
    game.state.turn.additional_end_steps = 1;
    game.state.combat = Some(Box::new(CombatState {
        first_strikers: vec![ogre],
        ..Default::default()
    }));
    game.state.cast_permissions.spent_types.push((
        opponent,
        PlayRoute::Static {
            source: creature,
            permanent_id,
            slot: 0,
            kind: Some(CardType::Land),
        },
    ));
    game.state.record_combat_damage_dealt(ogre);
    game.state.permanents[ogre]
        .as_mut()
        .unwrap()
        .history
        .record_taken();
    game.state.turn.damage_pairs.record(creature, recipient);
    game.state.turn.record_crew(creature, recipient);
    game.state.turn.record_attack(creature);
    let hit = crate::flow::turn::CombatHitSource {
        player: opponent,
        source: game.snapshot_current_permanent(creature).unwrap(),
    };
    game.state
        .turn
        .combat_hit_sources
        .extend([hit.clone(), hit]);

    let left = ActivatedAbilityDefinition {
        effects: vec![Effect::tap(ObjectSelector::This)].into(),
        ..Default::default()
    };
    let mut right = left.clone();
    right.effects = vec![Effect::untap(ObjectSelector::This)].into();
    for mut ability in [left, right] {
        ability.restrictions.once_each_turn = true;
        game.apply_continuous(
            None,
            player,
            [Affected::Object(creature)],
            Modification::GrantActivated(Box::new(ability)),
            EffectDuration::EndOfTurn,
        );
    }
    let view = game.characteristics(ogre);
    assert_eq!(view.activated_abilities.len(), 2);
    let definition = game.state[recipient].definition_id;
    let key = AbilityKey::printed(recipient, definition, 0);
    game.state.turn.ability_resolutions_this_turn.insert(key, 2);
    game.state.turn.ability_uses_this_turn.insert(key, 1);
    let creature_face = game.state[creature].definition_id;
    game.state
        .turn
        .ability_resolutions_this_turn
        .insert(AbilityKey::activated(creature, creature_face, 1), 3);
    let trigger = &default_content_pack()
        .definition(definition)
        .unwrap()
        .printed
        .abilities[0];

    for active in view.activated_abilities.iter() {
        let mut activated = game.clone();
        activated.record_activation(ogre, active, &[]);
        // A spent triggered ability counts beside the activated one, and the
        // activated one's ledger entry does not also read as triggered.
        let triggered = AbilityKey::printed(creature, creature_face, 0);
        activated
            .state
            .turn
            .ability_uses_this_turn
            .insert(triggered, 1);
        let observed = crate::agent::observation::Observation::for_player(&mut activated, player);
        let used = observed
            .agent_permanents
            .iter()
            .chain(&observed.opponent_permanents)
            .find(|permanent| {
                permanent.id == activated.state.permanents[ogre].as_ref().unwrap().id.0 as i32
            })
            .unwrap();
        assert_eq!(used.once_each_turn_used, 2);
        activated.scenario_refresh_priority().unwrap();
        for card_frames in [false, true] {
            let input = admitted_input(&activated, card_frames);
            let entry = answers(&input, "entry_controller").next().unwrap();
            let source = entry.source;
            assert!(
                matches!(&input.nodes[entry.target].data, NodeData::Player(player) if player.is_viewer == 0)
            );
            let programs = &input.nodes[source].programs;
            for term in [
                TextTerm::Transforms,
                TextTerm::FirstStrikeParticipant,
                TextTerm::LoyaltyActivatedThisTurn,
                TextTerm::DealtCombatDamage,
                TextTerm::DealtDamageThisTurn,
                TextTerm::AttackedThisTurn,
            ] {
                assert!(
                    programs
                        .iter()
                        .any(|entry| entry.first() == Some(&term.word())),
                    "{term:?}"
                );
            }
            let mut spent = fact(
                TextTerm::SpentGraveyardType,
                program(&CardType::Land).unwrap(),
            );
            spent.extend(program(&false).unwrap());
            assert!(programs.contains(&spent));
            let used: Vec<_> = programs
                .iter()
                .filter(|entry| entry.first() == Some(&TextTerm::UsedAbility.word()))
                .collect();
            let mut expected = fact(TextTerm::UsedAbility, number(1));
            expected.extend(program(&crate::cards::tokens::public_activation(active)).unwrap());
            assert_eq!(used, vec![&expected]);
            assert!(!programs
                .iter()
                .any(|entry| entry.first() == Some(&TextTerm::AbilityTriggered.word())));
            for edge_label in ["damaged", "crewed", "dealt_combat_damage_to"] {
                let edges: Vec<_> = answers(&input, edge_label).collect();
                assert_eq!(edges.len(), 1, "{edge_label}");
                assert_eq!(edges[0].source, source, "{edge_label}");
            }
            let damaged = answers(&input, "damaged").next().unwrap();
            for (term, count) in [
                (TextTerm::AbilityResolved, 2),
                (TextTerm::AbilityTriggered, 1),
            ] {
                let mut expected = fact(term, number(count));
                expected.extend(program(trigger).unwrap());
                assert!(input.nodes[damaged.target].programs.contains(&expected));
            }
            let mut counted = fact(TextTerm::AbilityResolved, number(3));
            counted.extend(
                program(&crate::cards::tokens::public_activation(
                    &view.activated_abilities[1],
                ))
                .unwrap(),
            );
            assert!(input.nodes[source].programs.contains(&counted));
            let hit = answers(&input, "dealt_combat_damage_to").next().unwrap();
            assert!(matches!(&input.nodes[hit.target].data, NodeData::Player(_)));
            assert_eq!(
                input.nodes[hit.target]
                    .programs
                    .iter()
                    .filter(|entry| entry.first() == Some(&TextTerm::CombatDamageSource.word()))
                    .count(),
                1,
            );
            let player = input
                .nodes
                .iter()
                .find(|node| matches!(&node.data, NodeData::Player(player) if player.is_viewer > 0))
                .unwrap();
            assert!(player
                .programs
                .contains(&fact(TextTerm::ExtraTurn, number(2))));
            assert!(player
                .programs
                .contains(&fact(TextTerm::AdditionalEndSteps, number(1))));
            assert!(player
                .programs
                .contains(&vec![TextTerm::EnduringStory.word()]));
            assert!(player
                .programs
                .contains(&vec![TextTerm::CitysBlessing.word()]));
            assert!(player.programs.contains(&fact(TextTerm::Speed, number(3))));
            let mut marker = number(2);
            marker.extend(number(2));
            assert!(player
                .programs
                .contains(&fact(TextTerm::VentureMarker, marker)));
            assert!(player
                .programs
                .contains(&fact(TextTerm::CompletedDungeons, number(1))));
            assert!(player
                .programs
                .contains(&vec![TextTerm::SpeedTriggerFired.word()]));
            assert!(player
                .programs
                .contains(&program(&(CounterKind::Poison, 2)).unwrap()));
            let mut expected = fact(TextTerm::AdditionalCombat, number(1));
            expected.extend(program(&combat).unwrap());
            let plain = fact(TextTerm::AdditionalCombat, number(1));
            let scheduled: Vec<_> = player
                .programs
                .iter()
                .filter(|entry| entry.first() == Some(&TextTerm::AdditionalCombat.word()))
                .collect();
            assert_eq!(scheduled, vec![&plain, &expected, &plain]);
        }
    }
    game.move_object(creature, ZoneType::Exile);
    game.scenario_refresh_priority().unwrap();
    let departed = project(&game).unwrap().admit().unwrap();
    assert_eq!(answers(&departed, "dealt_combat_damage_to").count(), 0);
    assert_eq!(answers(&departed, "damaged").count(), 0);
    assert_eq!(answers(&departed, "crewed").count(), 0);
    assert!(departed.nodes.iter().any(|node| {
        matches!(node.data, NodeData::Player(_))
            && node
                .programs
                .iter()
                .any(|entry| entry.first() == Some(&TextTerm::CombatDamageSource.word()))
    }));
}

#[test]
fn riot_entry_choice_projects_counter_and_haste_offers() {
    let mut game = priority_fixture(&["Spider-Punk", "Mountain", "Mountain"]);
    for _ in 0..2 {
        game.scenario_force_battlefield(PlayerId(0), "Mountain", true)
            .unwrap();
    }
    let punk = hand_card(&mut game, PlayerId(0), "Spider-Punk");
    game.refresh_priority_actions(PlayerId(0));
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == punk),
    );
    for _ in 0..8 {
        let space = game.action_space().unwrap();
        if space
            .actions
            .iter()
            .any(|a| matches!(a, Action::ChooseMode { .. }))
        {
            break;
        }
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    let input = admitted_input(&game, false);
    let operands: Vec<_> = offers(&input).map(|edge| edge.literal.clone()).collect();
    assert_eq!(operands.len(), 2, "counter and haste: {operands:?}");
    assert_ne!(operands[0], operands[1], "each riot offer names its choice");
}

/// CR 702.179d: the speed trigger has no source object, so its stack node has
/// no definition and no Source edge, and a fork projects the same input.
#[test]
fn input_projects_the_source_less_speed_trigger_stack_node() {
    let (active, opponent) = (PlayerId(0), PlayerId(1));
    let mut game = priority_fixture(&["Gray Ogre"]);
    game.set_player_speed(active, 1);
    game.change_life(opponent, -1).unwrap();
    game.process_game_events();
    let _ = game.flush_triggers();
    assert_eq!(game.state.stack_objects.len(), 1);
    game.refresh_priority_actions(active);
    let fork = game.clone();
    let input = project(&game).unwrap().admit().unwrap();
    let nodes: Vec<_> = input
        .nodes
        .iter()
        .enumerate()
        .filter(
            |(_, node)| matches!(&node.data, NodeData::Effect(effect) if effect.stack_depth == 1),
        )
        .collect();
    let [(index, node)] = nodes[..] else {
        panic!("one stack ability node");
    };
    assert_eq!(node.definition, None);
    assert!(
        !node.programs.is_empty(),
        "the ChangeSpeed program is shown"
    );
    assert!(input
        .edges
        .iter()
        .all(|link| !(link.source == index && link.kind == EdgeKind::Source.word())));
    let forked = project(&fork).unwrap().admit().unwrap();
    assert_eq!(format!("{input:?}"), format!("{forked:?}"));
    let (mut game, mut fork) = (game, fork);
    game.resolve_top_of_stack().unwrap();
    fork.resolve_top_of_stack().unwrap();
    assert_eq!(game.state.players[active.0].speed, 2);
    assert_eq!(fork.state.players[active.0].speed, 2);
}

/// CR 614.1a: an optional token replacement is one offer to take and one to
/// decline, with or without a doubler competing (CR 616.1).
#[test]
fn input_offers_declining_an_optional_token_replacement() {
    for doubler in [false, true] {
        let mut game = priority_fixture(&[
            "Moonlit Meditation",
            "Hill Giant",
            "Dragon Fodder",
            "Doubling Season",
        ]);
        let host = game
            .scenario_force_battlefield(PlayerId(0), "Hill Giant", true)
            .unwrap();
        let aura = game
            .scenario_force_battlefield(PlayerId(0), "Moonlit Meditation", true)
            .unwrap();
        game.state.permanents[aura].as_mut().unwrap().attached_to =
            Some(crate::state::game_object::AttachmentTarget::Permanent(
                game.state.permanents[host].as_ref().unwrap().object,
            ));
        if doubler {
            game.scenario_force_battlefield(PlayerId(0), "Doubling Season", true)
                .unwrap();
        }
        let fodder = hand_card(&mut game, PlayerId(0), "Dragon Fodder");
        game.announce_spell_on_stack(PlayerId(0), fodder, Default::default())
            .unwrap();
        game.resolve_top_of_stack().unwrap();
        game.publish_action_space(game.suspended_decision_action_space().unwrap());

        let input = project(&game).unwrap().admit().unwrap();
        let actions = &game.action_space().unwrap().actions;
        assert_eq!(offers(&input).count(), if doubler { 3 } else { 2 });
        let declined = offers(&input)
            .filter(|edge| matches!(actions[edge.offered.unwrap()], Action::Decline { .. }))
            .map(|edge| edge.literal.clone())
            .collect::<Vec<_>>();
        assert_eq!(
            declined,
            [literal(Some(TextTerm::Decline.word()), Vec::new())]
        );

        for accept in [false, true] {
            let mut game = game.clone();
            step_offer(&mut game, |action| match action {
                Action::ChooseMode { mode: 0, .. } => accept,
                Action::Decline { .. } => !accept,
                _ => false,
            });
            let creatures = |name: &str| {
                game.state
                    .permanents
                    .iter()
                    .flatten()
                    .filter(|permanent| game.state[permanent.object].name == name)
                    .count()
            };
            let doubled = if doubler { 2 } else { 1 };
            if accept {
                assert_eq!(creatures("Hill Giant"), 1 + 2 * doubled);
            } else {
                assert_eq!(creatures("Goblin Token"), 2 * doubled);
            }
        }
    }
}

#[test]
fn input_project_for_player_matches_chooser_and_hides_opponent_hand() {
    let mut game = priority_fixture(&["Hill Giant", "Gray Ogre"]);
    let chooser = game.action_space().unwrap().player.unwrap();
    let other = game.next_player(chooser);
    let chooser_card = hand_card(&mut game, chooser, "Hill Giant");
    let other_card = hand_card(&mut game, other, "Gray Ogre");
    game.publish_action_space(game.priority_action_space(chooser));

    let live = project_with_offer_limit(&game, 64, false)
        .unwrap()
        .admit()
        .unwrap();
    let acting = project_for_player(&game, chooser, 64, false)
        .unwrap()
        .admit()
        .unwrap();
    assert_eq!(acting.viewer, live.viewer);
    assert_eq!(acting.nodes.len(), live.nodes.len());
    assert_eq!(acting.edges.len(), live.edges.len());
    assert_eq!(acting.action_metadata, live.action_metadata);

    let paused = project_for_player(&game, other, 64, false)
        .unwrap()
        .admit()
        .unwrap();
    assert_eq!(paused.viewer, other);
    assert!(paused.action_metadata.is_empty());
    assert_eq!(offers(&paused).count(), 0);
    let hill_giant = game.state[chooser_card]
        .definition_id
        .catalog_id()
        .unwrap()
        .0;
    let gray_ogre = game.state[other_card].definition_id.catalog_id().unwrap().0;
    let hand_defs = zone_definitions(&paused, ZoneType::Hand);
    assert!(hand_defs.contains(&gray_ogre));
    assert!(!hand_defs.contains(&hill_giant));
    assert!(project_for_player(&game, PlayerId(99), 64, false).is_err());
}

/// Lie in Wait has returned Tarmogoyf and its damage waits on a replacement
/// order, so the frame still holds the power the card left with.
#[test]
fn departed_power_projects_while_damage_replacements_are_ordered() {
    use crate::agent::{observation::Observation, record_vocabulary::missing_program_tokens};
    let mut game = priority_fixture(&[
        "Lie in Wait",
        "Tarmogoyf",
        "Daunting Defender",
        "Twinflame Tyrant",
        "Forest",
        "Forest",
        "Swamp",
    ]);
    let (caster, opponent) = (PlayerId(0), PlayerId(1));
    for land in ["Island", "Swamp", "Forest"] {
        game.scenario_force_battlefield(caster, land, true).unwrap();
    }
    game.scenario_force_battlefield(caster, "Twinflame Tyrant", true)
        .unwrap();
    let defender = game
        .scenario_force_battlefield(opponent, "Daunting Defender", true)
        .unwrap();
    // Creature and land make Tarmogoyf's power 2 there, and 1 once it leaves.
    let [goyf, _] = ["Tarmogoyf", "Forest"].map(|name| {
        let card = hand_card(&mut game, caster, name);
        game.move_object(card, ZoneType::Graveyard)
    });
    let lie = hand_card(&mut game, caster, "Lie in Wait");
    game.process_game_events();
    game.scenario_refresh_priority().unwrap();

    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == lie),
    );
    for target in [Target::GraveyardCard(goyf), Target::Permanent(defender)] {
        step_offer(
            &mut game,
            |a| matches!(a, Action::ChooseTarget { target: t, .. } if *t == target),
        );
    }
    while !matches!(
        game.state.suspended_decision.as_ref().map(|s| &s.decision),
        Some(Decision::OrderReplacement { candidates, .. }) if candidates.len() == 2
    ) {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }

    project(&game).unwrap().admit().unwrap();
    let departed = (
        crate::policy_input::TokenKind::Text as u16,
        crate::cards::tokens::name_value("power as it left the graveyard"),
    );
    for viewer in [caster, opponent] {
        let observation = Observation::for_player(&game, viewer);
        let mut frames = game.continuation_frames(viewer);
        game.project_effect_execution(&game.view(viewer).unwrap(), &mut frames, true)
            .unwrap();
        for frames in [&observation.continuation, &frames] {
            // Only the player ordering the replacements sees the frame.
            assert_eq!(
                frames
                    .iter()
                    .any(|frame| frame.effect_execution.contains(&departed)),
                viewer == opponent
            );
            for frame in frames {
                assert!(missing_program_tokens(&frame.effect_execution).is_empty());
            }
        }
    }
}

/// With casualty X announced and mana left to choose, the paused payment
/// frame projects with only known vocabulary tokens.
#[test]
fn casualty_announcement_projects_while_the_spell_awaits_mana() {
    use crate::agent::record_vocabulary::missing_program_tokens;
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Ob Nixilis, the Adversary", "Craw Wurm"]);
    game.mana_payment[0] = ManaPayment::Manual;
    game.scenario_force_battlefield(player, "Craw Wurm", true)
        .unwrap();
    *game.state.mana_pool_mut(player) = Mana::parse("BBRR").into();
    let ob = hand_card(&mut game, player, "Ob Nixilis, the Adversary");
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == ob),
    );
    step_offer(&mut game, |a| matches!(a, Action::PayCost { .. }));
    step_offer(&mut game, |a| {
        matches!(a, Action::ChooseMode { mode: 5, .. })
    });
    step_offer(&mut game, |a| matches!(a, Action::SelectCard { .. }));
    assert!(game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .all(|a| matches!(a, Action::ChooseMode { .. })));

    for card_frames in [false, true] {
        project_for_player(&game, player, 64, card_frames)
            .unwrap()
            .admit()
            .unwrap();
    }
    let mut frames = game.continuation_frames(player);
    game.project_effect_execution(&game.view(player).unwrap(), &mut frames, true)
        .unwrap();
    assert!(frames.iter().any(|frame| frame
        .effect_execution_summary
        .iter()
        .any(|line| line.starts_with("Mana already spent"))));
    for frame in &frames {
        assert!(missing_program_tokens(&frame.effect_execution).is_empty());
    }
}

#[test]
fn a_chosen_damage_source_shield_reads_encodes_and_names_its_source() {
    use crate::state::{
        card::{DamageRecipient, DamageSource, DamageTransform, ReplacementEffect},
        effect::EffectDuration,
    };

    let player = PlayerId(0);
    let mut game = priority_fixture(&["Gray Ogre", "Knight of Grace"]);
    let ogre = game
        .scenario_force_battlefield(PlayerId(1), "Gray Ogre", true)
        .unwrap();
    let knight = game
        .scenario_force_battlefield(PlayerId(1), "Knight of Grace", true)
        .unwrap();
    let sources = [
        game.permanent_object(ogre).unwrap(),
        game.permanent_object(knight).unwrap(),
    ];
    for source in sources {
        game.apply_continuous(
            None,
            player,
            [Affected::Player(player)],
            Modification::Replacement(Box::new(ReplacementEffect::ModifyDamage {
                source: DamageSource::Exact(source),
                recipient: DamageRecipient::Matching {
                    players: Some(crate::state::ability::Actor::You),
                    whose: Default::default(),
                    permanents: None,
                    another: false,
                },
                kind: Default::default(),
                transform: DamageTransform::PreventAll,
            })),
            EffectDuration::EndOfTurn,
        );
    }
    game.refresh_priority_actions(player);

    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        let shields = input
            .nodes
            .iter()
            .filter(|node| matches!(node.data, NodeData::Effect(_)))
            .count();
        assert_eq!(shields, 2, "card_frames={card_frames}");
    }
    let observation = Observation::for_player(&game, player);
    let shared = observation.shared_effects.unwrap();
    let described: Vec<_> = shared
        .iter()
        .filter_map(|effect| effect.effect.description.as_deref())
        .collect();
    assert_eq!(
        described,
        [
            "Prevent all damage Gray Ogre would deal",
            "Prevent all damage Knight of Grace would deal"
        ]
    );
    assert_eq!(
        shared.len(),
        2,
        "shields on different sources stay separate"
    );
}

/// CR 601.2h: Throw's Unattach is paid with the cost, so the announced
/// Equipment stays attached while the policy input asks for Unattach, targets, and
/// damage division, and remains observable on the announcement throughout.
#[test]
fn input_keeps_announced_unattach_attached_until_payment() {
    use crate::state::game_object::AttachmentTarget;
    let mut game = priority_fixture(&[
        "Captain America, First Avenger",
        "Buster Sword",
        "Hill Giant",
    ]);
    let captain = game
        .scenario_force_battlefield(PlayerId(0), "Captain America, First Avenger", true)
        .unwrap();
    let sword = game
        .scenario_force_battlefield(PlayerId(0), "Buster Sword", true)
        .unwrap();
    let giant = game
        .scenario_force_battlefield(PlayerId(1), "Hill Giant", true)
        .unwrap();
    let host = game.state.permanents[captain].as_ref().unwrap().object;
    game.state.permanents[sword].as_mut().unwrap().attached_to =
        Some(AttachmentTarget::Permanent(host));
    game.state.players[0].mana_pool.add(&Mana::parse("3"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == captain),
    );
    let sword_object = game.state.permanents[sword].as_ref().unwrap().object;
    let sword_def = Some(game.state[sword_object].definition_id.0);

    // PendingChoice::ActivationUnattach asks with AskTerm::Unattach while still attached.
    let unattach_input = admitted_input(&game, false);
    assert!(
        ask_text(&unattach_input).contains(&AskTerm::Unattach.word()),
        "ask: {:?}",
        ask_text(&unattach_input)
    );
    assert!(game.state.permanents[sword]
        .as_ref()
        .unwrap()
        .attached_to
        .is_some());

    step_offer(
        &mut game,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == sword_object),
    );

    let assert_announced_unattach = |game: &Game, stage: &str| {
        assert!(
            game.state.permanents[sword]
                .as_ref()
                .unwrap()
                .attached_to
                .is_some(),
            "{stage}: Equipment must remain attached until payment"
        );
        let input = admitted_input(game, false);
        let selected: Vec<_> = answers(&input, "selected").collect();
        let [edge] = selected[..] else {
            panic!("{stage}: expected one announced unattach selection edge, got {selected:?}");
        };
        assert_eq!(edge.source, input.ask.holder, "{stage}");
        assert_eq!(input.nodes[edge.target].definition, sword_def, "{stage}");
        let program = game
            .view(PlayerId(0))
            .unwrap()
            .announced_program(game.pending_choice.as_ref().unwrap())
            .unwrap();
        assert_eq!(
            program.remembered,
            vec![game
                .view_for_seat(PlayerId(0))
                .object_reference(sword_object)],
            "{stage}"
        );
    };

    // PendingChoice::ActivatedTarget: announced, not yet paid.
    assert_announced_unattach(&game, "ActivatedTarget");

    // Choose two targets to enter PendingChoice::DivideAmount (Buster Sword MV 3).
    step_offer(&mut game, |a| {
        matches!(
            a,
            Action::ChooseTarget {
                target: Target::Player(PlayerId(1)),
                ..
            }
        )
    });
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == giant),
    );
    step_offer(&mut game, |a| matches!(a, Action::Decline { .. }));
    assert_announced_unattach(&game, "DivideAmount");

    // Finish dividing damage; payment completes and unattaches the Equipment.
    step_offer(&mut game, |a| {
        matches!(a, Action::ChooseMode { mode: 2, .. })
    });
    assert!(game.state.permanents[sword]
        .as_ref()
        .unwrap()
        .attached_to
        .is_none());
    let stack_input = admitted_input(&game, false);
    assert!(
        answers(&stack_input, "selected")
            .any(|edge| stack_input.nodes[edge.target].definition == sword_def),
        "stacked activation should keep its unattached Equipment edge"
    );
}

pub(crate) fn check_pending_stun_counters(branch: &Game, player: PlayerId, same: bool) {
    let input = admitted_input(branch, false);
    let selected: Vec<_> = answers(&input, "selected")
        .map(|edge| edge.target)
        .collect();
    assert_eq!(selected.len(), 2);
    assert_eq!(selected[0] == selected[1], same);
    let pending = branch.decision_context(player).unwrap().pending;
    assert!(
        pending
            .iter()
            .any(|line| line.contains("1 stun counter left to assign")),
        "{pending:?}"
    );
    let amounts = if same {
        "2 stun counters pending on"
    } else {
        "1 stun counter pending on"
    };
    assert_eq!(
        pending.iter().filter(|line| line.contains(amounts)).count(),
        if same { 1 } else { 2 },
        "{pending:?}"
    );
}

pub(crate) fn check_grant_source(game: &Game, name: &str) {
    let input = admitted_input(game, false);
    let grantor = default_content_pack().definition_id(name).unwrap();
    let sources = answers(&input, "from")
        .filter(|edge| input.nodes[edge.target].definition == Some(grantor.0))
        .count();
    assert_eq!(sources, 1);
}

#[test]
fn opening_reveal_source_remains_public_in_turn_one_policy_input_and_sampled_worlds() {
    let revealer = PlayerId(0);
    let viewer = PlayerId(1);
    let name = "Chancellor of the Annex";
    let mut setup = GameSetup::from(vec![
        PlayerConfig::new(
            "revealer",
            BTreeMap::from([(name.into(), 7), ("Plains".into(), 1)]),
        ),
        PlayerConfig::new("opponent", BTreeMap::from([("Island".into(), 8)])),
    ]);
    setup.decklists = DecklistMode::Open;
    let mut game = Game::new(setup, 7, false);
    for _ in 0..2 {
        step_offer(&mut game, |action| {
            matches!(action, Action::ChooseMode { mode: 0, .. })
        });
    }
    let opening_input = admitted_input(&game, false);
    assert_eq!(ask_text(&opening_input), [AskTerm::Revealed.word()]);
    assert!(offers(&opening_input).any(|offer| offer.literal.contains(&TextTerm::Revealed.word())));

    let revealed = game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .find_map(|action| match action {
            Action::SelectCard { object, .. } => Some(*object),
            _ => None,
        })
        .unwrap();
    let definition = game.state[revealed].definition_id.0;
    step_offer(
        &mut game,
        |action| matches!(action, Action::SelectCard { object, .. } if *object == revealed),
    );
    assert!(game.pending_public_objects().contains(&revealed));
    step_offer(&mut game, |action| matches!(action, Action::Decline { .. }));
    assert_eq!(game.state.turn.turn_number, 1);
    assert!(!game.pending_public_objects().contains(&revealed));
    let check = |game: &Game| {
        let graph = project_for_player(game, viewer, 64, false)
            .unwrap()
            .admit()
            .unwrap();
        assert!(graph
            .nodes
            .iter()
            .any(|node| matches!(&node.data, NodeData::Effect(_))
                && node.definition == Some(definition)));
        assert!(game
            .state
            .zones
            .zone_objects(ZoneType::Hand, revealer)
            .iter()
            .any(|&object| game.state[object].definition_id.0 == definition));
    };
    check(&game);
    for seed in 0..8 {
        let mut branch = game.clone();
        branch.determinize(viewer, seed).unwrap();
        check(&branch);
    }
}

#[test]
fn companion_declaration_is_public_without_identifying_a_hidden_copy() {
    let name = "Kaheera, the Orphanguard";
    let definition = default_content_pack().definition_id(name).unwrap().0;
    let owner = PlayerId(0);
    let opponent = PlayerId(1);
    let deck = BTreeMap::from([("Forest".to_owned(), 20)]);
    let mut setup = GameSetup::from(vec![
        PlayerConfig::new("owner", deck.clone()).with_sideboard([(name.into(), 1)].into()),
        PlayerConfig::new("opponent", deck),
    ]);
    setup.decklists = DecklistMode::Closed;
    setup.mana_payment = [ManaPayment::Auto; 2];
    let mut game = Game::new(setup, 7, false);
    let marker = TextTerm::RevealedCompanion.word();
    let declaration = [marker, (TokenKind::DefinitionRef as u16, definition as i32)];
    let check = |game: &Game, declared: bool, outside: bool| {
        for viewer in [owner, opponent] {
            let graph = project_for_player(game, viewer, usize::MAX, true)
                .unwrap()
                .admit()
                .unwrap();
            let mut declarations = 0;
            let mut outside_cards = 0;
            let mut hand_copies = 0;
            for (index, node) in graph.nodes.iter().enumerate() {
                for program in &node.programs {
                    assert!(!program.contains(&(TokenKind::Text as u16, name_value(name))));
                    if program.first() == Some(&marker) {
                        match &node.data {
                            NodeData::Player(player) => {
                                assert_eq!(player.is_viewer, i32::from(viewer == owner));
                                assert_eq!(program.as_slice(), declaration);
                                declarations += 1;
                            }
                            NodeData::Object(row) => {
                                assert!(outside && row.zone == 0);
                                assert_eq!(node.definition, Some(definition));
                            }
                            _ => panic!("unexpected companion marker"),
                        }
                    }
                }
                if let NodeData::Object(row) = &node.data {
                    if row.zone == 0 && node.definition == Some(definition) {
                        outside_cards += 1;
                        assert_eq!(node.programs.contains(&vec![marker]), declared);
                    }
                    if row.zone != ZoneType::Hand as i32 + 1 {
                        continue;
                    }
                    if node.definition == Some(definition) {
                        hand_copies += 1;
                    }
                    // A known count in the opponent's hand has no physical links.
                    if viewer == opponent && row.viewer_owns == 0 {
                        assert!(graph
                            .edges
                            .iter()
                            .all(|e| e.target != index && e.source != index));
                    }
                }
            }
            assert_eq!(declarations, usize::from(declared));
            assert_eq!(hand_copies, usize::from(declared && !outside));
            assert_eq!(
                outside_cards,
                usize::from(outside || (!declared && viewer == owner))
            );
        }
    };
    check(&game, false, false);
    step_offer(&mut game, |a| matches!(a, Action::SelectCard { .. }));
    check(&game, true, true);
    game.keep_opening_hands();
    while !game.can_cast_sorceries(owner) {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    game.state.players[owner.0]
        .mana_pool
        .add(&Mana::parse("CCC"), None);
    game.tick().unwrap();
    step_offer(&mut game, |a| matches!(a, Action::TakeCompanion { .. }));
    let companion = game.state.players[owner.0].companion.unwrap();
    assert!(game
        .state
        .zones
        .contains(game.state.object_of(companion.card), ZoneType::Hand, owner));
    check(&game, true, false);
}

#[test]
fn modal_activation_projects_picks_targets_and_payment() {
    use crate::state::{
        ability::{EffectValue, Modes, PaymentCost, TargetSpec},
        card::ActivatedAbilityDefinition,
    };
    let player = PlayerId(0);
    for count in [1, 2] {
        let mut game = priority_fixture(&["Gray Ogre", "Forest"]);
        let source = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        hand_card(&mut game, player, "Forest");
        hand_card(&mut game, player, "Island");
        let object = game.state.permanents[source].as_ref().unwrap().object;
        let effects = Modes {
            modes: vec![
                vec![Effect::gain_life(1)],
                vec![Effect::deal_damage(
                    1,
                    ObjectSelector::target(TargetSpec::any_target()),
                )],
                vec![Effect::gain_life(3)],
            ],
            min: count,
            up_to: Some(EffectValue::Fixed(count as i32)),
            allow_repeat: true,
            ..Default::default()
        };
        let chosen: Vec<_> = (2 - count..2).collect();
        let selected = program(
            &chosen
                .iter()
                .flat_map(|&i| &effects.modes[i])
                .collect::<Vec<_>>(),
        )
        .unwrap();
        game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
            costs: vec![PaymentCost::Discard],
            effects: effects.into(),
            ..Default::default()
        }];
        game.scenario_refresh_priority().unwrap();
        step_offer(
            &mut game,
            |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == source),
        );
        for (index, &mode) in chosen.iter().enumerate() {
            let input = admitted_input(&game, false);
            let picks = input.nodes[input.ask.holder]
                .programs
                .iter()
                .filter(|p| p[0] == TextTerm::ChosenMode.word())
                .count();
            assert_eq!(picks, index);
            step_offer(
                &mut game,
                |a| matches!(a, Action::ChooseMode {mode: m, ..} if *m == mode),
            );
        }
        let check = |game: &Game| {
            let input = admitted_input(game, false);
            assert!(input
                .nodes
                .iter()
                .any(|n| n.programs.first() == Some(&selected)));
            if count > 1 {
                assert!(game.continuation_frames(player).iter().any(|frame| {
                    crate::agent::effect_execution::chosen_spell_modes(frame)
                        .eq(chosen.iter().copied())
                }));
            }
        };
        check(&game);
        step_offer(&mut game, |a| {
            matches!(
                a,
                Action::ChooseTarget {
                    target: Target::Player(PlayerId(1)),
                    ..
                }
            )
        });
        assert!(matches!(
            game.pending_choice,
            Some(crate::flow::game::PendingChoice::Pay { .. })
        ));
        check(&game);
    }
}

fn check_card_activation_offer(
    game: &Game,
    source: ObjectId,
    index: usize,
    expected: &crate::state::card::ActivatedAbilityDefinition,
) -> usize {
    let slot = game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .position(|action| {
            matches!(action, Action::ActivateCardAbility { object, ability_index, .. }
            if *object == source && *ability_index == index)
        })
        .unwrap();
    let literal = program(&crate::cards::tokens::public_activation(expected)).unwrap();
    for card_frames in [false, true] {
        let input = admitted_input(game, card_frames);
        let offer = offers(&input)
            .find(|edge| edge.offered == Some(slot))
            .unwrap();
        assert_eq!(
            input.nodes[offer.target].definition,
            Some(game.state[source].definition_id.0)
        );
        assert!(offer.literal.ends_with(&literal));
    }
    slot
}

#[test]
fn varolz_scavenge_projects_the_graveyard_card_and_effective_activation() {
    use crate::{
        flow::decision::{Decision, SpendCompletion},
        state::card::ActivatedAbilityDefinition,
    };

    let player = PlayerId(0);
    let varolz = "Varolz, the Scar-Striped";
    let mut game = priority_fixture(&[
        varolz,
        "Tarmogoyf",
        "Phyrexian Tower",
        "Dryad Arbor",
        "Forest",
        "Savannah Lions",
        "Lightning Bolt",
    ]);
    let lion = game
        .scenario_force_battlefield(player, "Savannah Lions", true)
        .unwrap();
    for seat in [player, PlayerId(1)] {
        hand_card(&mut game, seat, "Lightning Bolt");
        *game.state.mana_pool_mut(seat) = Mana::parse("RR").into();
    }
    let grant = game
        .scenario_force_battlefield(player, varolz, true)
        .unwrap();
    let goyf = hand_card(&mut game, player, "Tarmogoyf");
    let goyf = game.move_object(goyf, ZoneType::Graveyard);
    let tower = game
        .scenario_force_battlefield(player, "Phyrexian Tower", true)
        .unwrap();
    let arbor = game
        .scenario_force_battlefield(player, "Dryad Arbor", true)
        .unwrap();
    let sacrifice = game.permanent_object(arbor).unwrap();
    game.scenario_force_battlefield(player, "Forest", true)
        .unwrap();
    game.mana_payment[0] = ManaPayment::Manual;
    game.scenario_refresh_priority().unwrap();

    let mut activation = ActivatedAbilityDefinition::scavenge(ManaCost::parse("{1}{G}"));
    activation.effects = vec![Effect::PutCounters {
        on: ObjectSelector::target(TargetSpec::creature()),
        kind: CounterKind::PlusOnePlusOne,
        amount: 1.into(),
    }]
    .into();
    let slot = check_card_activation_offer(&game, goyf, 0, &activation);
    let observation = Observation::for_player(&game, player);
    let action = &observation.action_space.actions[slot];
    assert!(action
        .description
        .as_deref()
        .unwrap()
        .contains("Scavenge Tarmogoyf ({1}{G}, Exile: Put 1 +1/+1 counters"));
    assert_eq!(action.focus.as_slice(), &[game.state[goyf].id.0 as i32]);

    let check_prompt = |game: &Game, amount: i32| {
        let counters =
            program(&ActivatedAbilityDefinition::scavenge_effects(amount.into())).unwrap();
        for card_frames in [false, true] {
            let input = admitted_input(game, card_frames);
            assert!(
                input.nodes[input.ask.holder].programs.contains(&counters),
                "expected {amount} at {:?}",
                game.action_space().unwrap().actions
            );
        }
    };
    game.step(slot).unwrap();
    check_prompt(&game, 1);
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == lion),
    );
    check_prompt(&game, 1);
    // CR 601.2g. The sacrifice adds land to the graveyard before we pay green.
    step_offer(
        &mut game,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == tower),
    );
    step_offer(
        &mut game,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == sacrifice),
    );
    step_offer(&mut game, |a| {
        matches!(a, Action::ChooseMode { mode: 0, .. })
    });
    check_prompt(&game, 2);
    let Some(Decision::ManaSpend { completion, .. }) =
        game.state.suspended_decision.as_ref().map(|s| &s.decision)
    else {
        panic!(
            "expected mana spend at {:?}",
            game.action_space().unwrap().actions
        );
    };
    let SpendCompletion::Announced(payment) = completion.as_ref() else {
        panic!("expected announced cost");
    };
    let crate::flow::payment::Operation::Activation { ability, .. } = &payment.operation else {
        panic!("expected activation");
    };
    assert_eq!(
        ability.effects,
        ActivatedAbilityDefinition::scavenge(ManaCost::parse("{1}{G}")).effects
    );
    step_offer(&mut game, |a| matches!(a, Action::ChooseMode { .. }));
    let effects = ActivatedAbilityDefinition::scavenge_effects(2.into());
    let counters = program(&effects).unwrap();
    let Some(StackObject::ActivatedAbility(stacked)) = game.state.stack_objects.last() else {
        panic!("expected Scavenge on the stack");
    };
    assert!(stacked.program);
    assert_eq!(stacked.bound.displayed().as_ref(), effects);
    for seat in [player, PlayerId(1)] {
        assert_eq!(game.action_space().unwrap().player, Some(seat));
        assert!(game
            .continuation_frames(seat)
            .iter()
            .any(|frame| frame.program == counters));
        for card_frames in [false, true] {
            let input = admitted_input(&game, card_frames);
            assert!(input.nodes.iter().any(|node| {
                matches!(&node.data, NodeData::Effect(data) if data.stack_depth == 1)
                    && node.programs.contains(&counters)
            }));
        }
        if seat == player {
            step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
        }
    }
    // The instant adds a third type and removes the grant after exile.
    step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == grant),
    );
    for _ in 0..4 {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    assert!(game.state.permanents[grant].is_none());
    assert_eq!(
        game.state.permanents[lion]
            .as_ref()
            .unwrap()
            .counter_count(CounterKind::PlusOnePlusOne),
        2
    );
}

#[test]
fn varolz_scavenge_leaves_printed_card_activations_in_the_catalog() {
    let player = PlayerId(0);
    let varolz = "Varolz, the Scar-Striped";
    for (name, zone, mana) in [
        ("Deathless Pilot", ZoneType::Graveyard, "3B"),
        ("Chitin Gravestalker", ZoneType::Hand, "2"),
    ] {
        let mut game = priority_fixture(&[varolz, name, "Lightning Bolt"]);
        game.scenario_force_battlefield(player, varolz, true)
            .unwrap();
        hand_card(&mut game, PlayerId(1), "Lightning Bolt");
        *game.state.mana_pool_mut(PlayerId(1)) = Mana::parse("R").into();
        let mut source = hand_card(&mut game, player, name);
        if zone == ZoneType::Graveyard {
            source = game.move_object(source, zone);
        }
        *game.state.mana_pool_mut(player) = Mana::parse(mana).into();
        game.scenario_refresh_priority().unwrap();
        let printed = &game.state[source].activated_abilities[0];
        assert!(matches!(
            game.card_activation_effects(source, printed),
            std::borrow::Cow::Borrowed(_)
        ));
        let slot = check_card_activation_offer(&game, source, 0, printed);
        game.step(slot).unwrap();
        let Some(StackObject::ActivatedAbility(stacked)) = game.state.stack_objects.last() else {
            panic!("expected {name} on the stack");
        };
        assert!(!stacked.program, "{name}");
    }
}

#[test]
fn varolz_scavenge_projects_independently_reduced_printed_and_granted_costs() {
    use crate::state::{
        card::ActivatedAbilityDefinition,
        cost_modification::{CostModification, CostSubject},
        predicate::CardPredicate,
    };

    let player = PlayerId(0);
    let varolz = "Varolz, the Scar-Striped";
    let mut game = priority_fixture(&[varolz, "Tarmogoyf", "Training Grounds", "Lightning Bolt"]);
    let target = game
        .scenario_force_battlefield(player, varolz, true)
        .unwrap();
    let grounds = game
        .scenario_force_battlefield(player, "Training Grounds", true)
        .unwrap();
    let modifier = game.permanent_object(grounds).unwrap();
    let mut reduction =
        CostModification::reduce(CostSubject::activated(CardPredicate::default()), 1);
    reduction.activation_zone = Some(ZoneType::Graveyard);
    game.state[modifier].statics.push(reduction.into());
    let goyf = hand_card(&mut game, player, "Tarmogoyf");
    let goyf = game.move_object(goyf, ZoneType::Graveyard);
    game.state[goyf].activated_abilities = vec![ActivatedAbilityDefinition::scavenge(
        ManaCost::parse("{2}{G}"),
    )];
    hand_card(&mut game, PlayerId(1), "Lightning Bolt");
    *game.state.mana_pool_mut(PlayerId(1)) = Mana::parse("R").into();
    *game.state.mana_pool_mut(player) = Mana::parse("1G").into();
    game.scenario_refresh_priority().unwrap();

    // CR 113.2c. Both abilities exile the same card, but pay different costs.
    for (index, cost) in ["{1}{G}", "{G}"].into_iter().enumerate() {
        let mut expected = ActivatedAbilityDefinition::scavenge(ManaCost::parse(cost));
        expected.effects = ActivatedAbilityDefinition::scavenge_effects(1.into()).into();
        let slot = check_card_activation_offer(&game, goyf, index, &expected);
        let mut branch = game.fork_observed();
        branch.step(slot).unwrap();
        step_offer(
            &mut branch,
            |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == target),
        );
        let Some(StackObject::ActivatedAbility(stacked)) = branch.state.stack_objects.last() else {
            panic!("expected Scavenge on the stack");
        };
        assert!(stacked.program);
        assert_eq!(
            stacked.bound.displayed().as_ref(),
            expected.effects.selected(&[]).as_ref()
        );
        assert_eq!(branch.state.players[0].mana_pool.total(), index as u16);
    }
}

#[test]
fn prosper_preserves_mastery_copy_offers_in_both_policy_layouts() {
    use crate::agent::action::ActionSpaceKind;

    fn pass_both(game: &mut Game) {
        step_offer(game, pass_priority);
        step_offer(game, pass_priority);
    }

    let mut game = priority_fixture(&[
        "Prosper, Tome-Bound",
        "Gwen Stacy",
        "Mizzix's Mastery",
        "Lightning Bolt",
    ]);
    let player = PlayerId(0);
    let prosper = game
        .scenario_force_battlefield(player, "Prosper, Tome-Bound", true)
        .unwrap();
    let prosper = game.state[game.permanent_object(prosper).unwrap()]
        .definition_id
        .0;
    let bolt = hand_card(&mut game, player, "Lightning Bolt");
    let bolt = game.move_object(bolt, ZoneType::Graveyard);
    let mastery = hand_card(&mut game, player, "Mizzix's Mastery");
    let gwen = hand_card(&mut game, player, "Gwen Stacy");
    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("1R"), None);
    let gwen = cast_creature(&mut game, gwen);
    let front = game.state[gwen].definition_id.0;
    // Only Islands remain in the library when Gwen enters.
    pass_both(&mut game);
    let island = game.state.zones.zone_objects(ZoneType::Exile, player)[0];
    let permanent = game.state.permanent_of(gwen).unwrap();
    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("2URW"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::ActivateAbility { permanent: id, .. } if *id == permanent),
    );
    pass_both(&mut game);
    let ghost = game.state[gwen].definition_id.0;
    assert_ne!(ghost, front);
    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("3R"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == mastery),
    );
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::GraveyardCard(id), .. } if *id == bolt),
    );
    pass_both(&mut game);
    let origin = fact(TextTerm::CastFrom, program(&ZoneType::Exile).unwrap());
    let check_stack = |game: &Game, sources: &[u32], cast_copy: bool| {
        let space = game.action_space().unwrap();
        assert_eq!(space.player, Some(player));
        for (viewer, count) in [(player, space.actions.len()), (PlayerId(1), 0)] {
            for frames in [false, true] {
                let input = project_for_player(game, viewer, usize::MAX, frames)
                    .unwrap()
                    .admit()
                    .unwrap();
                let slots = input.edges.iter().filter_map(|edge| edge.offered);
                assert!(slots.eq(0..count));
                let mut triggers = input
                    .nodes
                    .iter()
                    .filter_map(|node| match &node.data {
                        NodeData::Effect(data) if data.stack_depth > 0 => node.definition,
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                triggers.sort_unstable();
                assert_eq!(triggers, sources);
                let mut copies = input.nodes.iter().filter(|node| {
                    matches!(&node.data, NodeData::Object(data)
                        if data.stack_depth > 0 && data.is_copy == 1)
                });
                if cast_copy {
                    assert!(copies.next().unwrap().programs.contains(&origin));
                }
                assert!(copies.next().is_none());
            }
        }
    };
    check_stack(&game, &[], false);
    let mut declined = game.fork_unobserved();
    step_offer(&mut declined, |a| matches!(a, Action::Decline { .. }));
    assert_eq!(declined.state.zones.size(ZoneType::Exile, player), 3);
    check_stack(&declined, &[], false);
    step_offer(
        &mut declined,
        |a| matches!(a, Action::PlayLand { object, .. } if *object == island),
    );
    while declined.action_space().unwrap().kind == ActionSpaceKind::OrderTriggers {
        step_offer(&mut declined, |a| matches!(a, Action::ChooseTrigger { .. }));
    }
    let mut both = [ghost, prosper];
    both.sort_unstable();
    check_stack(&declined, &both, false);

    step_offer(&mut game, |a| matches!(a, Action::SelectCard { .. }));
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target, .. } if *target == Target::Player(PlayerId(1))),
    );
    check_stack(&game, &[ghost], true);
}

fn check_public_grant(
    game: &Game,
    name: &str,
    zone: ZoneType,
    expected: Option<(SpellProfile, &str, PlayDuration)>,
) {
    let owner = PlayerId(0);
    let object = *game
        .state
        .zones
        .zone_objects(zone, owner)
        .iter()
        .find(|&&id| game.state[id].name == name)
        .unwrap();
    let definition = game.state[object].definition_id.catalog_id().unwrap().0;
    for viewer in [owner, PlayerId(1)] {
        let view = Observation::for_player(game, viewer);
        let card = view
            .agent_cards
            .iter()
            .chain(&view.opponent_cards)
            .find(|card| card.zone == zone && card.name == name)
            .unwrap();
        assert_eq!(card.cast_permissions.len(), usize::from(expected.is_some()));
        for frames in [false, true] {
            let input = project_for_player(game, viewer, 64, frames)
                .unwrap()
                .admit()
                .unwrap();
            let (index, node) = input.nodes.iter().enumerate().find(|(_, node)|
                node.definition == Some(definition) &&
                matches!(&node.data, NodeData::Object(data) if data.zone == zone as i32 + 1)
            ).unwrap();
            let mut edges = answers(&input, "grantee").filter(|edge| edge.source == index);
            let mut casts = offers(&input).filter(|edge| edge.target == index);
            let Some((profile, price, duration)) = expected else {
                assert!(edges.next().is_none() && casts.next().is_none());
                assert!(!input
                    .edges
                    .iter()
                    .any(|e| e.source == index && e.kind == EdgeKind::Source.word()));
                assert!(node
                    .programs
                    .iter()
                    .all(|p| p == &[TextTerm::PutIntoGraveyardThisTurn.word()]));
                continue;
            };
            let grant = &card.cast_permissions[0];
            let cost = ManaCost::parse(price);
            assert_eq!(grant.cost.as_ref(), Some(&cost));
            assert_eq!(grant.this_turn, duration == PlayDuration::ThisTurn);
            assert_eq!(
                grant.through_next_turn,
                duration == PlayDuration::ThroughYourNextTurn
            );
            assert_eq!(grant.adventure_only, profile == SpellProfile::Adventure);
            assert_eq!(grant.on_adventure, zone == ZoneType::Exile);
            assert_eq!(grant.player_id == view.agent.id, viewer == owner);
            let terms = grant_program(grant, view.agent.id).unwrap();
            let edge = edges.next().unwrap();
            assert!(edges.next().is_none());
            check_grantee(&input, edge, viewer == owner, &terms);
            if viewer == owner {
                let cast = casts.next().expect("one cast on the permitted face");
                assert!(
                    matches!(game.action_space().unwrap().actions[cast.offered.unwrap()],
                    Action::CastSpell { object: id, profile: face, .. } if id == object && face == profile)
                );
                let mut suffix = if profile == SpellProfile::Adventure {
                    literal(Some(TextTerm::Face.word()), vec![field("adventure")])
                } else {
                    assert!(!cast.literal.contains(&TextTerm::Face.word()));
                    Vec::new()
                };
                append_term(
                    &mut suffix,
                    literal(Some(TextTerm::Permission.word()), terms),
                );
                append_term(
                    &mut suffix,
                    literal(Some(TextTerm::PayCost.word()), program(&cost).unwrap()),
                );
                assert!(
                    cast.literal.ends_with(&suffix),
                    "{:?} vs {suffix:?}",
                    cast.literal
                );
            }
            assert!(casts.next().is_none());
        }
    }
}

fn pass_to_main(game: &mut Game, player: PlayerId, turn: u32) {
    for _ in 0..96 {
        if game.state.turn.turn_number == turn && game.can_cast_sorceries(player) {
            game.state
                .mana_pool_mut(player)
                .add(&Mana::parse("5BGR"), None);
            game.refresh_priority_actions(player);
            return;
        }
        step_offer(game, |a| {
            matches!(
                a,
                Action::PassPriority { .. } | Action::DeclareAttacker { attack: None, .. }
            )
        });
    }
    panic!("missed main phase on turn {turn}");
}

#[test]
fn play_grant_dreadknight_death_prices_only_the_adventure_until_next_cleanup() {
    let knight = "Mosswood Dreadknight";
    let owner = PlayerId(0);
    let mut game = priority_fixture(&[knight, "Lightning Bolt"]);
    let turn = game.state.turn.turn_number;
    let target = game
        .scenario_force_battlefield(owner, knight, true)
        .unwrap();
    hand_card(&mut game, owner, "Lightning Bolt");
    pass_to_main(&mut game, owner, turn);
    step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == target),
    );
    pass_to_main(&mut game, owner, turn);
    let adventure = Some((
        SpellProfile::Adventure,
        "{1}{B}",
        PlayDuration::ThroughYourNextTurn,
    ));
    check_public_grant(&game, knight, ZoneType::Graveyard, adventure);

    // CR 400.7, 716.3d. Dread Whispers resolves to a new object with a front-only grant.
    let mut cast = game.fork_unobserved();
    step_offer(&mut cast, |a| {
        matches!(
            a,
            Action::CastSpell {
                profile: SpellProfile::Adventure,
                ..
            }
        )
    });
    pass_to_main(&mut cast, owner, turn);
    check_public_grant(
        &cast,
        knight,
        ZoneType::Exile,
        Some((SpellProfile::Front, "{1}{G}", PlayDuration::WhileInZone)),
    );

    // CR 514.2. Survive this cleanup and the opponent's, then expire at ours.
    pass_to_main(&mut game, owner, turn + 2);
    check_public_grant(&game, knight, ZoneType::Graveyard, adventure);
    pass_to_main(&mut game, PlayerId(1), turn + 3);
    check_public_grant(&game, knight, ZoneType::Graveyard, None);
}

#[test]
fn play_grant_missing_face_and_ungranted_cards_have_no_permission() {
    use crate::state::permission::{PlayFace, PlayTerms};
    let owner = PlayerId(0);
    let knight = "Mosswood Dreadknight";
    let mut game = priority_fixture(&["Gray Ogre", knight, knight]);
    let ogre = hand_card(&mut game, owner, "Gray Ogre");
    let ogre = game.move_object(ogre, ZoneType::Graveyard);
    let grant = PlayGrant::new(
        ogre,
        owner,
        PlayDuration::ThisTurn,
        PlayTerms {
            face: PlayFace::AdventureOnly,
            ..Default::default()
        },
    );
    assert!(game.grant_display_face(&grant, owner).is_none());
    game.state.cast_permissions.grant(grant);
    for zone in [ZoneType::Graveyard, ZoneType::Exile] {
        let id = hand_card(&mut game, owner, knight);
        game.move_object(id, zone);
    }
    let turn = game.state.turn.turn_number;
    pass_to_main(&mut game, owner, turn);
    check_public_grant(&game, "Gray Ogre", ZoneType::Graveyard, None);
    check_public_grant(&game, knight, ZoneType::Graveyard, None);
    check_public_grant(&game, knight, ZoneType::Exile, None);
}

#[test]
fn play_grant_ends_at_cleanup_or_when_control_is_lost_even_if_regained() {
    let owner = PlayerId(0);
    let mut game = priority_fixture(&["Gray Ogre", "Hill Giant"]);
    let turn = game.state.turn.turn_number;
    let source = game
        .scenario_force_battlefield(owner, "Hill Giant", true)
        .unwrap();
    let source = game.permanent_object(source).unwrap();
    let ogre = hand_card(&mut game, owner, "Gray Ogre");
    let ogre = game.move_object(ogre, ZoneType::Graveyard);
    for duration in [PlayDuration::ThisTurn, PlayDuration::WhileControllingSource] {
        let mut branch = game.fork_unobserved();
        let mut grant = PlayGrant::new(
            ogre,
            owner,
            duration,
            crate::state::permission::PlayTerms::default(),
        );
        grant.source = Some(source);
        branch.state.cast_permissions.grant(grant);
        pass_to_main(&mut branch, owner, turn);
        check_public_grant(
            &branch,
            "Gray Ogre",
            ZoneType::Graveyard,
            Some((SpellProfile::Front, "{2}{R}", duration)),
        );
        if duration == PlayDuration::WhileControllingSource {
            gain_control_until_end_of_turn(&mut branch, PlayerId(1), source);
            branch.refresh_priority_actions(owner);
            check_public_grant(&branch, "Gray Ogre", ZoneType::Graveyard, None);
        }
        pass_to_main(&mut branch, PlayerId(1), turn + 1);
        check_public_grant(&branch, "Gray Ogre", ZoneType::Graveyard, None);
    }
}

#[test]
fn orcish_bowmasters_target_offers_keep_the_draw_private() {
    let mut game = priority_fixture(&["Orcish Bowmasters"]);
    let controller = PlayerId(0);
    let opponent = PlayerId(1);
    game.scenario_force_battlefield(controller, "Orcish Bowmasters", true)
        .unwrap();
    game.draw_cards(opponent, 1);
    step_offer(&mut game, pass_priority);
    let space = game.action_space().unwrap();
    assert_eq!(space.player, Some(controller));
    assert_eq!(space.actions.len(), 3);
    assert!(space
        .actions
        .iter()
        .all(|action| matches!(action, Action::ChooseTarget { .. })));
    check_views(&game, |view| {
        assert_eq!(
            zone_definitions(view, ZoneType::Hand).len(),
            usize::from(view.viewer == opponent)
        );
    });
}

#[test]
fn turned_face_up_trigger_is_admitted_in_both_layouts() {
    use crate::agent::record_vocabulary::missing_program_tokens;
    use crate::state::ability::{Modes, TriggerCondition, TriggerSubject, TriggeredAbility};
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Llanowar Elves", "Delney, Streetwise Lookout"]);
    game.scenario_force_battlefield(player, "Delney, Streetwise Lookout", true)
        .unwrap();
    let card = hand_card(&mut game, player, "Llanowar Elves");
    let condition = TriggerCondition::TurnedFaceUp {
        subject: TriggerSubject::This,
        by: crate::state::ability::Actor::AnyPlayer,
    };
    // The printing carries the condition. Pending triggers expose their rule body.
    let tokens = program(&condition).unwrap();
    assert!(tokens.contains(&variant("TriggerCondition::TurnedFaceUp")));
    assert!(missing_program_tokens(&tokens).is_empty());
    let modes = vec![vec![Effect::gain_life(1)], vec![Effect::gain_life(2)]];
    game.state[card].abilities.push(TriggeredAbility {
        condition,
        intervening_if: None,
        program: Modes {
            modes: modes.clone(),
            ..Default::default()
        }
        .into(),
    });
    let manifest = game.manifest(card, player);
    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("G"), None);
    game.publish_action_space(game.priority_action_space(player));
    step_offer(
        &mut game,
        |a| matches!(a, Action::TurnFaceUp { object, .. } if *object == manifest),
    );
    for chosen in [0, 1] {
        if game.action_space().unwrap().kind == crate::agent::action::ActionSpaceKind::OrderTriggers
        {
            step_offer(&mut game, |a| matches!(a, Action::ChooseTrigger { .. }));
        }
        for card_frames in [false, true] {
            let input = admitted_input(&game, card_frames);
            assert_eq!(offers(&input).count(), modes.len());
            for offer in offers(&input) {
                let Action::ChooseMode { mode, .. } =
                    game.action_space().unwrap().actions[offer.offered.unwrap()]
                else {
                    panic!("expected a trigger mode");
                };
                assert_eq!(offer.literal, program(&modes[mode]).unwrap());
                assert!(missing_program_tokens(&offer.literal).is_empty());
            }
        }
        step_offer(
            &mut game,
            |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == chosen),
        );
    }
}

fn response_fixture(names: &[&str]) -> Game {
    let mut game = priority_fixture(names);
    game.skip_trivial = true;
    game.mana_floats = [crate::state::player::ManaFloats::All; 2];
    for player in [PlayerId(0), PlayerId(1)] {
        game.scenario_force_battlefield(player, "Mountain", true)
            .unwrap();
    }
    game
}

fn pass_priority(action: &Action) -> bool {
    matches!(action, Action::PassPriority { .. })
}

fn cast_creature(game: &mut Game, card: ObjectId) -> ObjectId {
    let physical = game.state.card_id(card).unwrap();
    game.scenario_refresh_priority().unwrap();
    step_offer(
        game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == card),
    );
    for _ in 0..2 {
        step_offer(game, pass_priority);
    }
    let source = game.state.object_of(physical);
    assert_eq!(
        game.state.zones.zone_of(source),
        Some(ZoneType::Battlefield)
    );
    source
}

fn trigger_sources(game: &Game) -> Vec<ObjectId> {
    game.state
        .events
        .iter()
        .filter_map(|event| match event {
            GameEvent::AbilityTriggered { source_object, .. } => *source_object,
            _ => None,
        })
        .collect()
}

fn replay_resolution(game: &mut Game, replay: &mut Game) {
    for _ in 0..2 {
        replay_choice(game, replay, pass_priority);
    }
}

// Replay each native choice through the semantic offer at the same slot.
fn replay_choice(game: &mut Game, replay: &mut Game, choose: impl Fn(&Action) -> bool) {
    use crate::{decision::Command, search_state::witness};
    let frame = checked_frame(game);
    let slot = step_offer(game, choose);
    let command = Command {
        command_id: format!("choice-{}", frame.revision),
        expected_revision: frame.revision,
        offer_id: frame.offers[slot].id.0,
        object_preconditions: vec![],
    };
    game.take_observation_events();
    replay.execute_semantic_command(&command).unwrap();
    assert!(witness(game) == witness(replay), "offer {slot}");
}

fn checked_frame(game: &Game) -> crate::decision::DecisionFrame {
    let space = game.action_space().unwrap();
    let chooser = space.player.unwrap();
    let frame = game.semantic_decision_frame().unwrap();
    assert_eq!(frame.actor as usize, chooser.0);
    assert_eq!(frame.offers.len(), space.actions.len());
    for (slot, action) in space.actions.iter().enumerate() {
        let offer = &frame.offers[slot];
        assert_eq!(offer.id.0 as usize, slot);
        if let Some(label) = game.action_description(action) {
            assert_eq!(offer.label, label);
        }
    }
    frame
}

pub(crate) fn assert_same_view(first: &Game, second: &Game, viewer: PlayerId) {
    let observe = |game| Observation::for_player(game, viewer);
    assert_eq!(observe(first), observe(second), "{viewer:?}");
    for frames in [false, true] {
        let project = |game| {
            project_for_player(game, viewer, usize::MAX, frames)
                .unwrap()
                .admit()
                .unwrap()
        };
        assert_eq!(
            project(first),
            project(second),
            "{viewer:?} frames={frames}"
        );
    }
}

fn check_projections(game: &Game, check: impl Fn(&Observation, &PolicyInput)) {
    for viewer in [PlayerId(0), PlayerId(1)] {
        let obs = Observation::for_player(game, viewer);
        for frames in [false, true] {
            let input = project_for_player(game, viewer, usize::MAX, frames)
                .unwrap()
                .admit()
                .unwrap();
            check(&obs, &input);
        }
    }
}

fn check_sampled_views(game: &Game, viewer: PlayerId) -> PossibleWorldSpace {
    let fork = game.fork_unobserved();
    let space = PossibleWorldSpace::for_viewer(&fork, viewer);
    let exact = space
        .materialize_index(&fork, 0, 13, MaterializeMode::PreserveViewerRoot)
        .unwrap();
    let mut sampled = fork.fork_unobserved();
    sampled.determinize(viewer, 17).unwrap();
    // Refreshing opponent choices may advance the decision revision.
    let hash = game.semantic_viewer_state_hash(viewer).unwrap();
    for branch in [&fork, &exact, &sampled] {
        assert_eq!(hash, branch.semantic_viewer_state_hash(viewer).unwrap());
        assert_same_view(game, branch, viewer);
    }
    space
}

fn check_views(game: &Game, check: impl Fn(&PolicyInput)) {
    let frame = checked_frame(game);
    let chooser = game.action_space().unwrap().player.unwrap();
    for card_frames in [false, true] {
        let input = admitted_input(game, card_frames);
        assert_eq!(input.viewer, chooser);
        assert!(offers(&input)
            .map(|edge| edge.offered.unwrap())
            .eq(0..frame.offers.len()));
        let other = project_for_player(game, game.next_player(chooser), usize::MAX, card_frames)
            .unwrap()
            .admit()
            .unwrap();
        assert_eq!(offers(&other).count(), 0);
        assert!(other.action_metadata.is_empty());
        for view in [&input, &other] {
            assert!(zone_definitions(view, ZoneType::Library).is_empty());
            check(view);
        }
    }
}

fn zone_definitions(input: &PolicyInput, zone: ZoneType) -> Vec<u32> {
    input
        .nodes
        .iter()
        .filter_map(|node| match &node.data {
            NodeData::Object(obj) if obj.zone == zone as i32 + 1 => node.definition,
            _ => None,
        })
        .collect()
}

#[test]
fn coveted_jewel_replays_the_transfer_and_keeps_draws_private() {
    let attacker = PlayerId(0);
    let defender = PlayerId(1);
    let mut game = priority_fixture(&["Coveted Jewel", "Bear Cub", "Forest", "Forest", "Forest"]);
    game.scenario_force_battlefield(attacker, "Bear Cub", true)
        .unwrap();
    game.scenario_force_battlefield(defender, "Coveted Jewel", true)
        .unwrap();
    game.scenario_refresh_priority().unwrap();
    let mut replay = game.clone();
    for _ in 0..20 {
        if !game.state.stack_objects.is_empty() {
            break;
        }
        replay_choice(&mut game, &mut replay, |a| {
            pass_priority(a)
                || matches!(
                    a,
                    Action::DeclareAttacker {
                        attack: Some(_),
                        ..
                    }
                )
        });
    }
    assert_eq!(game.state.stack_objects.len(), 1);
    check_views(&game, |view| {
        assert!(zone_definitions(view, ZoneType::Hand).is_empty())
    });
    let resolve = |name: &str| {
        let mut branch = game.clone();
        let mut replay = replay.clone();
        for card in game
            .state
            .zones
            .zone_objects(ZoneType::Library, attacker)
            .iter()
            .copied()
            .filter(|&id| game.state[id].name == name)
            .take(3)
        {
            for position in [&mut branch, &mut replay] {
                position
                    .state
                    .zones
                    .reposition(ZoneType::Library, attacker, card, usize::MAX);
            }
        }
        replay_resolution(&mut branch, &mut replay);
        let pack = default_content_pack();
        assert_eq!(
            branch.state_digest_over(pack),
            replay.state_digest_over(pack)
        );
        check_views(&branch, |view| {
            // Identical unbound draws can share a node.
            let visible: f32 = view.nodes.iter().filter(|node| {
                node.definition.is_some() && matches!(&node.data, NodeData::Object(obj) if obj.zone == ZoneType::Hand as i32 + 1)
            }).map(|node| node.count).sum();
            assert_eq!(visible, if view.viewer == attacker { 3.0 } else { 0.0 });
        });
        branch
    };
    let forest = resolve("Forest");
    let island = resolve("Island");
    for frames in [false, true] {
        let view = |game, player| {
            project_for_player(game, player, usize::MAX, frames)
                .unwrap()
                .admit()
                .unwrap()
        };
        assert_ne!(view(&forest, attacker), view(&island, attacker));
        assert_eq!(view(&forest, defender), view(&island, defender));
    }
}

#[test]
fn offspring_ability_loss_entry_views_and_replay() {
    use crate::{
        agent::action::ActionSpaceKind,
        state::{
            card::{StaticAbility, StaticScope},
            effect::Modification,
            predicate::CardPredicate,
        },
    };
    #[derive(Clone, Copy, PartialEq)]
    enum Entry {
        Paid,
        Declined,
        Lost,
        Respond,
        Suppressed,
    }
    use Entry::*;

    let (owner, opponent) = (PlayerId(0), PlayerId(1));
    for (name, mana, prices) in [
        ("Darkstar Augur", "2BB", [4, 3]),
        ("Pawpatch Recruit", "2G", [3, 1]),
    ] {
        let mut root = response_fixture(&[
            "Mountain",
            name,
            "Forest",
            "Doorkeeper Thrull",
            "Final Showdown",
            "Hill Giant",
        ]);
        let card = hand_card(&mut root, owner, name);
        let showdown = hand_card(&mut root, opponent, "Final Showdown");
        let giant = hand_card(&mut root, owner, "Hill Giant");
        let definition = |id: ObjectId| root.state[id].definition_id.catalog_id().unwrap().0;
        let private = [definition(giant), definition(showdown)];
        let creature = Some(definition(card));
        *root.state.mana_pool_mut(owner) = Mana::parse(mana).into();
        *root.state.mana_pool_mut(opponent) = Mana::parse("1W").into();
        for case in [Paid, Declined, Lost, Respond, Suppressed] {
            let mut game = root.clone();
            if case == Lost {
                let forest = game
                    .scenario_force_battlefield(opponent, "Forest", true)
                    .unwrap();
                let host = game.state.permanents[forest].as_ref().unwrap().object;
                game.state[host].statics.push(StaticAbility::continuous(
                    StaticScope::all(CardPredicate::creature()),
                    None,
                    vec![Modification::LoseAllAbilities],
                ));
            }
            if case == Suppressed {
                game.scenario_force_battlefield(opponent, "Doorkeeper Thrull", true)
                    .unwrap();
            }
            game.scenario_refresh_priority().unwrap();
            let mut replay = game.clone();
            replay_choice(
                &mut game,
                &mut replay,
                |a| matches!(a, Action::CastSpell {object, ..} if *object == card),
            );
            let space = game.action_space().unwrap();
            assert_eq!(space.player, Some(owner));
            assert_eq!(space.kind, ActionSpaceKind::PayOrNot);
            check_views(&game, |input| {
                if input.viewer == owner {
                    assert!(offers(input).map(offer_mana_value).eq(prices.map(Some)));
                }
                assert_eq!(
                    zone_definitions(input, ZoneType::Hand),
                    [private[input.viewer.0]]
                );
            });
            replay_choice(&mut game, &mut replay, |a| {
                if case == Declined {
                    matches!(a, Action::Decline { .. })
                } else {
                    matches!(a, Action::PayCost { .. })
                }
            });
            replay_resolution(&mut game, &mut replay);

            let check = |game: &Game, stacked: bool, expected: &[(i32, bool)]| {
                check_views(game, |input| {
                    let hand = game.state.zones.zone_objects(ZoneType::Hand, input.viewer);
                    let expected_hand = (input.viewer == owner || !hand.is_empty())
                        .then_some(private[input.viewer.0]);
                    assert_eq!(
                        zone_definitions(input, ZoneType::Hand),
                        expected_hand.as_slice()
                    );
                    let effects = input.nodes.iter().filter(|n| {
                        matches!(n.data, NodeData::Effect(_)) && n.definition == creature
                    });
                    assert_eq!(effects.count(), usize::from(stacked));
                    let mut bodies = input
                        .nodes
                        .iter()
                        .filter_map(|node| match &node.data {
                            NodeData::Object(row)
                                if row.zone == ZoneType::Battlefield as i32 + 1
                                    && (node.definition == creature || row.is_token == 1) =>
                            {
                                Some((
                                    row.is_token,
                                    node.programs
                                        .contains(&vec![TextTerm::AbilitiesLost.word()]),
                                ))
                            }
                            _ => None,
                        })
                        .collect::<Vec<_>>();
                    bodies.sort();
                    assert_eq!(bodies, expected);
                });
            };
            let triggered = matches!(case, Paid | Respond);
            check(&game, triggered, &[(0, case == Lost)]);
            if case == Respond {
                replay_choice(&mut game, &mut replay, pass_priority);
                replay_choice(
                    &mut game,
                    &mut replay,
                    |a| matches!(a, Action::CastSpell {object, ..} if *object == showdown),
                );
                replay_choice(&mut game, &mut replay, |a| {
                    matches!(a, Action::ChooseMode { mode: 0, .. })
                });
                if game.action_space().unwrap().kind == ActionSpaceKind::Modal {
                    replay_choice(&mut game, &mut replay, |a| {
                        matches!(a, Action::Decline { .. })
                    });
                }
                replay_resolution(&mut game, &mut replay);
                check(&game, true, &[(0, true)]);
            }
            if triggered {
                replay_resolution(&mut game, &mut replay);
                check(&game, false, &[(0, case == Respond), (1, false)]);
            }
        }
    }
}

#[test]
fn crucible_eternal_witness_entry_targeting_suppression_and_policy_input() {
    use crate::agent::action::ActionSpaceKind;
    let (owner, opponent) = (PlayerId(0), PlayerId(1));
    let mut root = response_fixture(&[
        "Mountain",
        "Eternal Witness",
        "Hushwing Gryff",
        "Marionette Apprentice",
        "Lightning Bolt",
        "Gray Ogre",
        "Giant Growth",
        "Hill Giant",
    ]);
    let apprentice = root
        .scenario_force_battlefield(owner, "Marionette Apprentice", true)
        .unwrap();
    let [growth, ogre] = ["Giant Growth", "Gray Ogre"].map(|name| {
        let card = hand_card(&mut root, owner, name);
        root.move_object(card, ZoneType::Graveyard)
    });
    let illegal = hand_card(&mut root, opponent, "Gray Ogre");
    root.move_object(illegal, ZoneType::Graveyard);
    let witness_card = hand_card(&mut root, owner, "Eternal Witness");
    let bolt = hand_card(&mut root, owner, "Lightning Bolt");
    let giant = hand_card(&mut root, opponent, "Hill Giant");
    *root.state.mana_pool_mut(owner) = Mana::parse("1GG").into();
    let definition = |id: ObjectId| root.state[id].definition_id.catalog_id().unwrap().0;
    let private = [definition(bolt), definition(giant)];
    let witness_def = Some(definition(witness_card));
    for suppressed in [true, false] {
        let mut game = root.clone();
        if suppressed {
            game.scenario_force_battlefield(opponent, "Hushwing Gryff", true)
                .unwrap();
        }
        let source = cast_creature(&mut game, witness_card);
        let space = game.action_space().unwrap();
        assert_eq!(space.player, Some(owner));
        check_views(&game, |input| {
            assert_eq!(
                zone_definitions(input, ZoneType::Hand),
                [private[input.viewer.0]]
            );
            if suppressed {
                assert!(!input
                    .nodes
                    .iter()
                    .any(|n| matches!(n.data, NodeData::Effect(_)) && n.definition == witness_def));
                return;
            }
            if input.viewer != owner {
                return;
            }
            let holder = input.ask.holder;
            assert_eq!(input.nodes[holder].definition, witness_def);
            assert!(input.edges.iter().any(|e| e.source == holder
                && e.kind == EdgeKind::Source.word()
                && input.nodes[e.target].definition == witness_def));
            for (edge, action) in offers(input).zip(&space.actions) {
                let Action::ChooseTarget {
                    target: Target::GraveyardCard(id),
                    ..
                } = action
                else {
                    panic!("expected graveyard target")
                };
                let node = &input.nodes[edge.target];
                assert_eq!(node.definition, Some(definition(*id)));
                assert!(
                    matches!(&node.data, NodeData::Object(o) if o.zone == ZoneType::Graveyard as i32 + 1 && o.viewer_owns == 1)
                );
            }
        });
        // CR 603.2g suppresses entry, but the death still triggers (603.10a).
        if suppressed {
            assert_eq!(space.kind, ActionSpaceKind::Priority);
            assert!(game.state.stack_objects.is_empty());
            assert!(trigger_sources(&game).is_empty());
            for id in [growth, ogre] {
                assert_eq!(game.state.zones.zone_of(id), Some(ZoneType::Graveyard));
            }
            let permanent = game.state.permanent_of(source).unwrap();
            *game.state.mana_pool_mut(owner) = Mana::parse("R").into();
            game.scenario_refresh_priority().unwrap();
            let mut replay = game.clone();
            replay_choice(
                &mut game,
                &mut replay,
                |a| matches!(a, Action::CastSpell { object, .. } if *object == bolt),
            );
            replay_choice(
                &mut game,
                &mut replay,
                |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == permanent),
            );
            for _ in 0..4 {
                replay_choice(&mut game, &mut replay, pass_priority);
            }
            assert_eq!(
                trigger_sources(&game),
                [game.permanent_object(apprentice).unwrap()]
            );
            assert_eq!(game.state.players[1].life, 19);
            continue;
        }
        // CR 603.3d requires a target before the optional return is decided.
        assert_eq!(space.kind, ActionSpaceKind::ChooseTarget);
        assert_eq!(space.actions.len(), 2);
        for (target, mode) in [(growth, 0), (ogre, 0), (growth, 1)] {
            let (mut branch, mut replay) = (game.clone(), game.clone());
            replay_choice(
                &mut branch,
                &mut replay,
                |a| matches!(a, Action::ChooseTarget { target: Target::GraveyardCard(id), .. } if *id == target),
            );
            assert_eq!(trigger_sources(&branch), [source]);
            for _ in 0..2 {
                replay_choice(&mut branch, &mut replay, pass_priority);
            }
            replay_choice(
                &mut branch,
                &mut replay,
                |a| matches!(a, Action::ChooseMode { mode: m, .. } if *m == mode),
            );
            let returned = (mode == 0).then(|| definition(target));
            for id in [growth, ogre] {
                assert_eq!(
                    branch.state.zones.zone_of(id) == Some(ZoneType::Graveyard),
                    id != target || mode == 1
                );
            }
            for viewer in [owner, opponent] {
                let obs = Observation::for_player(&branch, viewer);
                assert_eq!(
                    obs.agent_cards
                        .iter()
                        .filter(|c| c.zone == ZoneType::Hand)
                        .count(),
                    1 + usize::from(viewer == owner && returned.is_some())
                );
                if viewer == opponent {
                    assert!(obs.opponent.known_hand.keys().copied().eq(returned));
                }
            }
            check_views(&branch, |input| {
                let mut expected = vec![private[input.viewer.0]];
                expected.extend(returned);
                let mut hand = zone_definitions(input, ZoneType::Hand);
                hand.sort();
                expected.sort();
                assert_eq!(hand, expected);
            });
        }
    }
}

#[test]
fn crucible_siege_rhino_delney_threshold_doorkeeper_thrull_and_policy_input() {
    use crate::{agent::action::ActionSpaceKind, search_state::witness};
    let (owner, opponent) = (PlayerId(0), PlayerId(1));
    let mut root = response_fixture(&[
        "Mountain",
        "Delney, Streetwise Lookout",
        "Alacrian Armory",
        "Heartless Summoning",
        "Heartless Summoning",
        "Siege Rhino",
        "Doorkeeper Thrull",
        "Consign to Memory",
    ]);
    let delney = root
        .scenario_force_battlefield(owner, "Delney, Streetwise Lookout", true)
        .unwrap();
    // Armory keeps Delney alive through both -1/-1 effects (CR 613.4c).
    for name in ["Alacrian Armory", "Heartless Summoning"] {
        root.scenario_force_battlefield(owner, name, true).unwrap();
    }
    let rhino = hand_card(&mut root, owner, "Siege Rhino");
    let consign = hand_card(&mut root, opponent, "Consign to Memory");
    let rhino_def = root.state[rhino].definition_id.catalog_id().unwrap().0;
    let consign_def = root.state[consign].definition_id.catalog_id().unwrap().0;
    *root.state.mana_pool_mut(owner) = Mana::parse("WBG").into();
    *root.state.mana_pool_mut(opponent) = Mana::parse("U").into();
    for (power, suppressed, count) in [(3, false, 1), (2, false, 2), (3, true, 0), (2, true, 0)] {
        let mut game = root.clone();
        if power == 2 {
            game.scenario_force_battlefield(owner, "Heartless Summoning", true)
                .unwrap();
        }
        if suppressed {
            game.scenario_force_battlefield(opponent, "Doorkeeper Thrull", true)
                .unwrap();
        }
        let source = cast_creature(&mut game, rhino);
        let pt = (power, power + 2);
        assert_eq!(
            game.characteristics(game.state.permanent_of(source).unwrap())
                .pt(),
            pt
        );
        assert_eq!(game.characteristics(delney).pt(), (power - 2, power - 1));

        // CR 603.2d, 603.2g. Only triggers that actually fire can double.
        if count == 2 {
            let space = game.action_space().unwrap();
            assert_eq!(space.kind, ActionSpaceKind::OrderTriggers);
            assert_eq!(space.player, Some(owner));
            assert_eq!(space.actions.len(), 2);
            check_views(&game, |input| {
                if input.viewer == owner {
                    let targets: Vec<_> = offers(input).map(|edge| edge.target).collect();
                    assert_ne!(targets[0], targets[1]);
                    for node in targets {
                        assert_eq!(input.nodes[node].definition, Some(rhino_def));
                        assert!(matches!(input.nodes[node].data, NodeData::Effect(_)));
                    }
                }
            });
            let mut replay = game.clone();
            replay_choice(&mut game, &mut replay, |a| {
                matches!(a, Action::ChooseTrigger { .. })
            });
        }
        assert_eq!(game.action_space().unwrap().kind, ActionSpaceKind::Priority);
        assert_eq!(trigger_sources(&game), vec![source; count]);
        assert_eq!(game.state.stack_objects.len(), count);
        for viewer in [owner, opponent] {
            let obs = Observation::for_player(&game, viewer);
            let body = obs
                .agent_permanents
                .iter()
                .chain(&obs.opponent_permanents)
                .map(|p| &p.characteristics)
                .find(|c| c.name == "Siege Rhino")
                .unwrap();
            assert_eq!((body.power, body.toughness), pt);
            assert_eq!(obs.stack_objects.len(), count);
            assert!(obs.opponent.known_hand.is_empty());
        }
        check_views(&game, |input| {
            assert!(zone_definitions(input, ZoneType::Hand)
                .into_iter()
                .eq((input.viewer == opponent).then_some(consign_def)));
            let mut depths = Vec::new();
            let mut bodies = Vec::new();
            for node in input
                .nodes
                .iter()
                .filter(|n| n.definition == Some(rhino_def))
            {
                match &node.data {
                    NodeData::Effect(e) => depths.push(e.stack_depth),
                    NodeData::Object(o) if o.zone == ZoneType::Battlefield as i32 + 1 => {
                        bodies.push((o.power, o.toughness))
                    }
                    _ => {}
                }
            }
            assert_eq!(bodies, [pt]);
            assert!(depths.into_iter().eq(1..=count as i32));
        });

        let life = |g: &Game| (g.state.players[0].life, g.state.players[1].life);
        assert_eq!(life(&game), (20, 20));
        if count == 0 {
            continue;
        }
        step_offer(&mut game, pass_priority);
        assert_eq!(game.action_space().unwrap().player, Some(opponent));
        let (mut passed, mut replay) = (game.clone(), game.clone());
        for _ in 0..2 * count - 1 {
            replay_choice(&mut passed, &mut replay, pass_priority);
        }
        assert!(passed.state.stack_objects.is_empty());
        assert_eq!(life(&passed), if count == 2 { (26, 14) } else { (23, 17) });
        if count != 2 {
            continue;
        }
        let mut countered = game;
        let mut replay = countered.clone();
        let stack = &countered.state.stack_objects;
        let targets = [1, 0].map(|i| Action::ChooseTarget {
            player: opponent,
            target: Target::StackAbility(stack[i].id()),
        });
        replay_choice(
            &mut countered,
            &mut replay,
            |a| matches!(a, Action::CastSpell { object, .. } if *object == consign),
        );
        replay_choice(&mut countered, &mut replay, |a| {
            matches!(a, Action::ChooseMode { mode: 0, .. })
        });
        assert_eq!(
            countered.action_space().unwrap().actions.as_slice(),
            targets
        );
        // CR 601.2a, 601.2c. Consign is already above both triggers.
        assert_eq!(countered.state.stack_objects.len(), 3);
        check_views(&countered, |input| {
            if input.viewer == opponent {
                assert_eq!(input.nodes[input.ask.holder].definition, Some(consign_def));
            }
            for edge in offers(input) {
                let slot = edge.offered.unwrap();
                let NodeData::Effect(effect) = &input.nodes[edge.target].data else {
                    panic!("expected a stacked trigger");
                };
                assert_eq!(effect.stack_depth, slot as i32 + 2);
            }
        });
        replay_choice(&mut countered, &mut replay, |a| a == &targets[1]);
        for _ in 0..4 {
            replay_choice(&mut countered, &mut replay, pass_priority);
        }
        assert!(countered.state.stack_objects.is_empty());
        assert_eq!(life(&countered), (23, 17));
        assert!(witness(&passed) != witness(&countered));
    }
}

#[test]
fn glimpse_of_nature_keeps_its_source_through_ordering_and_stacking() {
    use crate::agent::action::ActionSpaceKind;

    let owner = PlayerId(0);
    let mut game = priority_fixture(&["Glimpse of Nature", "Flamehold Grappler", "Gray Ogre"]);
    let glimpse = hand_card(&mut game, owner, "Glimpse of Nature");
    let grappler = hand_card(&mut game, owner, "Flamehold Grappler");
    let ogre = hand_card(&mut game, owner, "Gray Ogre");
    let draw = game.state[glimpse].definition_id.0;
    let copy = game.state[grappler].definition_id.0;
    game.state
        .mana_pool_mut(owner)
        .add(&Mana::parse("2GWURR"), None);
    game.scenario_refresh_priority().unwrap();
    let cast = |game: &mut Game, card| {
        step_offer(
            game,
            |a| matches!(a, Action::CastSpell { object, .. } if *object == card),
        );
    };
    let resolve = |game: &mut Game| {
        for _ in 0..2 {
            step_offer(game, |a| matches!(a, Action::PassPriority { .. }));
        }
    };
    cast(&mut game, glimpse);
    resolve(&mut game);
    cast(&mut game, grappler);
    resolve(&mut game); // Glimpse draws before Grappler enters.
    resolve(&mut game);
    resolve(&mut game); // Grappler sets up its copy.

    let check = |game: &Game, expected: &[(i32, u32)], pending: &[u32]| {
        let space = game.action_space().unwrap();
        for viewer in [owner, PlayerId(1)] {
            let mut wanted = expected.to_vec();
            if viewer == owner {
                wanted.extend(pending.iter().map(|&id| (0, id)));
            }
            wanted.sort_unstable();
            for frames in [false, true] {
                let input = project_for_player(game, viewer, usize::MAX, frames)
                    .unwrap()
                    .admit()
                    .unwrap();
                let count = if space.player == Some(viewer) {
                    space.actions.len()
                } else {
                    0
                };
                assert!(offers(&input).filter_map(|e| e.offered).eq(0..count));

                let visible_hand = input.nodes.iter().filter_map(|node| match &node.data {
                    NodeData::Object(row) if row.zone == ZoneType::Hand as i32 + 1 => {
                        node.definition
                    }
                    _ => None,
                });
                let hand = game.state.zones.zone_objects(ZoneType::Hand, viewer);
                assert_eq!(visible_hand.count(), hand.len());

                if viewer == owner && !pending.is_empty() {
                    let choices =
                        offers(&input).map(|edge| input.nodes[edge.target].definition.unwrap());
                    assert!(choices.eq(pending.iter().copied()));
                }
                let mut effects = input
                    .nodes
                    .iter()
                    .filter_map(|node| match &node.data {
                        NodeData::Effect(row) => Some((row.stack_depth, node.definition?)),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                effects.sort_unstable();
                assert_eq!(effects, wanted, "{viewer:?} frames={frames}");
            }
        }
    };
    check(&game, &[(0, draw), (0, copy)], &[]);
    cast(&mut game, ogre);
    let space = game.action_space().unwrap();
    assert_eq!(space.kind, ActionSpaceKind::OrderTriggers);
    let placement = game.state.trigger_placement.as_ref().unwrap();
    let pending = space
        .actions
        .iter()
        .map(|action| {
            let Action::ChooseTrigger { trigger_id, .. } = action else {
                panic!("expected trigger")
            };
            let trigger = placement
                .remaining
                .iter()
                .find(|t| t.id == *trigger_id)
                .unwrap();
            game.pending_trigger_definition(trigger).0
        })
        .collect::<Vec<_>>();
    assert!(pending == [draw, copy] || pending == [copy, draw]);
    check(&game, &[(0, draw)], &pending);
    for first in 0..2 {
        let mut branch = game.clone();
        branch.step(first).unwrap();
        check(
            &branch,
            &[(0, draw), (1, pending[1 - first]), (2, pending[first])],
            &[],
        );
    }
}

fn ironworks_fixture(payment: ManaPayment, skip_trivial: bool) -> (Game, [PermanentId; 4]) {
    let me = PlayerId(0);
    let names = [
        "Mox Opal",
        "Krark-Clan Ironworks",
        "Myr Retriever",
        "Scrap Trawler",
        "Chromatic Sphere",
    ];
    let mut game = priority_fixture(&names);
    game.skip_trivial = skip_trivial;
    game.mana_payment[me.0] = payment;
    let board =
        std::array::from_fn(|i| game.scenario_force_battlefield(me, names[i], true).unwrap());
    hand_card(&mut game, me, "Chromatic Sphere");
    game.refresh_priority_actions(me);
    (game, board)
}

/// Mid-payment for Chromatic Sphere, with Krark-Clan Ironworks still offered
/// after `{1}` is covered (CR 601.2g-h), every consumer of the decision agrees:
/// both viewers' policy input in both layouts, the semantic frame, and forks.
#[test]
fn krark_clan_ironworks_payment_window_reads_the_same_everywhere() {
    use crate::search_state::witness;
    for payment in [ManaPayment::Manual, ManaPayment::Auto] {
        let (mut game, [opal, kci, _, _]) = ironworks_fixture(payment, false);
        step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
        if payment == ManaPayment::Manual {
            step_offer(
                &mut game,
                |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == opal),
            );
            // Opal taps for one mana of any color: the color is the player's pick.
            check_views(&game, |_| {});
            step_offer(&mut game, |a| {
                matches!(a, Action::ChooseMode { mode: 0, .. })
            });
        }
        let has_kci =
            game.action_space().unwrap().actions.iter().any(
                |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == kci),
            );
        // Automatic payment pays {1} itself; only manual keeps the window open.
        assert_eq!(
            has_kci,
            payment == ManaPayment::Manual,
            "{payment:?}: {:?}",
            game.action_space().unwrap().actions
        );
        check_views(&game, |_| {});
        // Forks offer the same decisions and stay in lockstep with the original.
        let mut observed = game.fork_observed();
        let mut unobserved = game.fork_unobserved();
        for fork in [&observed, &unobserved] {
            assert_eq!(
                fork.action_space().unwrap().actions,
                game.action_space().unwrap().actions,
                "{payment:?}"
            );
        }
        let pay = |a: &Action| matches!(a, Action::PayCost { .. } | Action::PassPriority { .. });
        let slot = step_offer(&mut game, pay);
        observed.step(slot).unwrap();
        unobserved.step(slot).unwrap();
        // Same step, same outcome: pool, stack, and the next legal surface.
        for fork in [&observed, &unobserved] {
            assert_eq!(
                fork.state.players[0].mana_pool.total(),
                game.state.players[0].mana_pool.total(),
                "{payment:?}"
            );
            assert_eq!(fork.state.stack_objects.len(), 1, "{payment:?}");
            assert_eq!(
                witness(fork).legal_surface.hash,
                witness(&game).legal_surface.hash,
                "{payment:?}"
            );
        }
        assert_eq!(game.state.stack_objects.len(), 1);
    }
}

/// Only the forced final sacrifice may disappear under trivial skipping.
#[test]
fn krark_clan_ironworks_sacrifices_through_env_semantic_commands_under_skip_trivial() {
    use crate::{agent::action::ActionSpaceKind, decision::Command, Env};

    for skip_trivial in [false, true] {
        let (game, [opal, kci, retriever, trawler]) =
            ironworks_fixture(ManaPayment::Manual, skip_trivial);
        let sacrifices = [retriever, opal, trawler, kci];
        let mut env = Env::new(1, skip_trivial, false);
        env.game = Some(game);
        let mut chosen = 0;
        for _ in 0..40 {
            let game = env.game.as_ref().unwrap();
            let space = game.action_space().unwrap();
            check_views(game, |_| {});
            if space.kind == ActionSpaceKind::OrderTriggers {
                break;
            }
            assert_eq!(
                game.fork_unobserved().action_space().unwrap().actions,
                space.actions
            );
            let frame = game.semantic_decision_frame().unwrap();
            let slot = space
                .actions
                .iter()
                .position(|a| match a {
                    Action::CastSpell { .. } => true,
                    Action::ActivateAbility { permanent, .. } => *permanent == kci,
                    Action::SelectCard { object, .. } => {
                        game.permanent_object(sacrifices[chosen]) == Some(*object)
                    }
                    Action::ChooseMode { mode: 0, .. } => true,
                    _ => false,
                })
                .unwrap_or_else(|| panic!("unexpected payment offers: {:?}", space.actions));
            if matches!(space.actions[slot], Action::SelectCard { .. }) {
                chosen += 1;
            }
            env.step_semantic_command(&Command {
                command_id: format!("kci-{}", frame.revision),
                expected_revision: frame.revision,
                offer_id: frame.offers[slot].id.0,
                object_preconditions: vec![],
            })
            .unwrap();
        }
        let game = env.game.as_ref().unwrap();
        let space = game.action_space().unwrap();
        assert_eq!(space.kind, ActionSpaceKind::OrderTriggers);
        assert_eq!(chosen, if skip_trivial { 3 } else { 4 });
        assert_eq!(space.actions.len(), 4);
        for first in 0..space.actions.len() {
            let mut branch = game.fork_unobserved();
            branch.step(first).unwrap();
            check_views(&branch, |_| {});
        }
    }
}

/// A cold `GameSnapshot` restore at every decision of Chromatic Sphere's
/// payment (mid-payment through the Krark-Clan Ironworks sacrifices and at
/// `OrderTriggers`) offers the same actions and projects the same observation
/// and policy input in both layouts as the live game, and stays in lockstep
/// when both take the same step.
#[test]
fn krark_clan_ironworks_payment_survives_a_cold_snapshot_restore() {
    use crate::agent::{action::ActionSpaceKind, env::Env};
    let (mut game, _) = ironworks_fixture(ManaPayment::Manual, false);
    step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
    let mut live = Env::new(1, false, false);
    live.game = Some(game);
    let same = |live: &mut Env, restored: &mut Env, at: &str| {
        let (live_game, cold) = (live.fixture_game_mut(), restored.fixture_game_mut());
        assert_eq!(
            cold.action_space().unwrap(),
            live_game.action_space().unwrap(),
            "{at}"
        );
        for card_frames in [false, true] {
            assert_eq!(
                admitted_input(cold, card_frames),
                admitted_input(live_game, card_frames),
                "{at} card_frames={card_frames}"
            );
        }
        for player in 0..2 {
            assert_eq!(
                restored.observation_for_player(player).unwrap(),
                live.observation_for_player(player).unwrap(),
                "{at} viewer {player}"
            );
        }
    };

    let (mut mid_payment, mut ordering) = (0, 0);
    for _ in 0..40 {
        let space = live.fixture_game_mut().action_space().unwrap().clone();
        let mut restored = live
            .snapshot()
            .unwrap()
            .restore(Default::default())
            .unwrap();
        same(&mut live, &mut restored, &format!("{:?}", space.kind));
        let ordering_window = space.kind == ActionSpaceKind::OrderTriggers;
        if ordering_window {
            ordering += 1;
        } else {
            mid_payment += 1;
        }
        // Both continue with the same step and still agree.
        let slot = space
            .actions
            .iter()
            .position(|a| matches!(a, Action::ActivateAbility { .. }))
            .unwrap_or(0);
        live.fixture_game_mut().step(slot).unwrap();
        restored.fixture_game_mut().step(slot).unwrap();
        same(&mut live, &mut restored, &format!("after step {slot}"));
        if ordering_window {
            break;
        }
    }
    assert!(mid_payment >= 4, "restored mid-payment: {mid_payment}");
    assert_eq!(ordering, 1, "restored at OrderTriggers");
}

/// With `{1}` already floating when Chromatic Sphere is activated, the cost
/// is covered at once (CR 601.2g-h): Manual keeps Mox Opal and Krark-Clan
/// Ironworks offered beside `PayCost`; Auto commits the payment itself.
#[test]
fn floating_mana_keeps_the_window_open_for_manual_and_commits_for_auto() {
    let me = PlayerId(0);
    for payment in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut game = priority_fixture(&["Mox Opal", "Krark-Clan Ironworks", "Chromatic Sphere"]);
        game.mana_payment[me.0] = payment;
        for name in ["Mox Opal", "Krark-Clan Ironworks"] {
            game.scenario_force_battlefield(me, name, true).unwrap();
        }
        game.scenario_force_battlefield(me, "Chromatic Sphere", true)
            .unwrap();
        game.state.players[0].mana_pool.add(&Mana::parse("1"), None);
        game.refresh_priority_actions(me);
        step_offer(&mut game, |a| matches!(a, Action::ActivateAbility { .. }));
        let actions = game.action_space().unwrap().actions.clone();
        let offers_sources = actions
            .iter()
            .any(|a| matches!(a, Action::ActivateAbility { .. }));
        let offers_pay = actions.iter().any(|a| matches!(a, Action::PayCost { .. }));
        if payment == ManaPayment::Manual {
            assert!(offers_sources && offers_pay, "{actions:?}");
            check_views(&game, |_| {});
        } else {
            assert!(!offers_sources, "{actions:?}");
        }
    }
}

/// Control: with no Krark-Clan Ironworks or Mox Opal on the board, casting
/// Chromatic Sphere from a basic land asks for no decision beyond the cast
/// and the land tap, in both payment modes.
#[test]
fn an_ordinary_land_cast_offers_no_extra_payment_decisions() {
    let me = PlayerId(0);
    for payment in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut game = priority_fixture(&["Island", "Chromatic Sphere"]);
        game.mana_payment[me.0] = payment;
        game.scenario_force_battlefield(me, "Island", true).unwrap();
        hand_card(&mut game, me, "Chromatic Sphere");
        game.refresh_priority_actions(me);
        step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
        let mut decisions = 0;
        while game.state.stack_objects.is_empty() {
            let space = game.action_space().unwrap();
            check_views(&game, |_| {});
            let slot = space
                .actions
                .iter()
                .position(|a| matches!(a, Action::ActivateAbility { .. }))
                .unwrap_or(0);
            game.step(slot).unwrap();
            decisions += 1;
            assert!(decisions <= 1, "{payment:?}: {:?}", game.action_space());
        }
        assert_eq!(game.state.stack_objects.len(), 1, "{payment:?}");
    }
}

fn investigators(game: &Game) -> Vec<PlayerId> {
    game.state
        .events
        .iter()
        .filter_map(|event| match event {
            GameEvent::Investigated { player } => Some(*player),
            _ => None,
        })
        .collect()
}

fn clue_replacements(actor: PlayerId, spell: &str) -> Game {
    let sources = ["Academy Manufactor", "Doubling Season"];
    let mut game = priority_fixture(&[sources[0], sources[1], spell]);
    for source in sources {
        game.scenario_force_battlefield(actor, source, true)
            .unwrap();
    }
    game.process_game_events();
    game
}

#[test]
fn investigate_is_visible_on_the_stack_before_replacement_order_is_chosen() {
    let actor = PlayerId(0);
    for (spell, investigate) in [("Deduce", true), ("Forecasting Fortune Teller", false)] {
        let mut game = clue_replacements(actor, spell);
        let card = hand_card(&mut game, actor, spell);
        game.state
            .mana_pool_mut(actor)
            .add(&Mana::parse("1U"), None);
        game.scenario_refresh_priority().unwrap();
        step_offer(
            &mut game,
            |a| matches!(a, Action::CastSpell { object, .. } if *object == card),
        );
        // Fortune Teller also needs a round of priority for its entry trigger.
        let passes = if investigate { 2 } else { 4 };
        for _ in 0..passes {
            step_offer(&mut game, pass_priority);
        }
        assert_eq!(game.action_space().unwrap().player, Some(actor));
        assert_eq!(
            game.decision_context(actor).unwrap().stage,
            "order_replacement"
        );
        assert!(investigators(&game).is_empty());
        for card_frames in [false, true] {
            let input = admitted_input(&game, card_frames);
            assert_eq!(offers(&input).count(), 2);
            let stack = input
                .nodes
                .iter()
                .find(|node| match &node.data {
                    NodeData::Object(card) => card.stack_depth == 1,
                    NodeData::Effect(ability) => ability.stack_depth == 1,
                    _ => false,
                })
                .expect("resolving spell or trigger");
            let contains = |name| {
                stack
                    .programs
                    .iter()
                    .any(|program| program.contains(&(TokenKind::Variant as u16, name_value(name))))
            };
            assert_eq!(contains("Effect::Investigate"), investigate, "{spell}");
            assert_eq!(contains("Effect::CreateToken"), !investigate, "{spell}");
        }
        for pick in [0, 1] {
            let mut game = game.clone();
            step_offer(
                &mut game,
                |action| matches!(action, Action::ChooseMode { mode, .. } if *mode == pick),
            );
            assert_eq!(
                investigators(&game),
                if investigate { vec![actor] } else { vec![] }
            );
            for name in ["Clue Token", "Food Token", "Treasure Token"] {
                assert_eq!(
                    game.state
                        .permanents
                        .iter()
                        .flatten()
                        .filter(|p| p.controller == actor && game.state[p.object].name == name)
                        .count(),
                    2,
                    "{name}"
                );
            }
        }
    }
}

#[test]
fn investigate_completes_for_the_instructed_player_after_replacements() {
    use crate::{flow::decision::Frame, state::ability::PlayerSelector};

    let actor = PlayerId(1);
    let mut game = clue_replacements(actor, "Deduce");
    game.run_execution(Frame::new(
        PlayerId(0),
        vec![Effect::ForPlayer {
            player: PlayerSelector::EachOpponent,
            effects: vec![Effect::Investigate {
                token: "token.clue".into(),
            }],
        }],
    ))
    .unwrap();
    game.publish_action_space(game.suspended_decision_action_space().unwrap());
    assert_eq!(game.action_space().unwrap().player, Some(actor));
    assert!(investigators(&game).is_empty());
    game.step(0).unwrap();
    assert_eq!(investigators(&game), [actor]);
}

#[test]
fn open_decklists_keep_hidden_agendas_private_until_reveal() {
    use crate::{state::player::StartingCommandCard, Env};

    let start = |name: &str, chosen: &str| {
        let seat = |name| PlayerConfig::new(name, [("Plains".into(), 12)].into());
        let mut env = Env::new(7, true, false);
        env.reset(vec![
            seat("owner").with_command(vec![StartingCommandCard {
                name: name.into(),
                chosen_name: Some(chosen.into()),
                face_down: true,
            }]),
            seat("opponent"),
        ])
        .unwrap();
        env.step(0).unwrap();
        env.step(0).unwrap();
        env
    };
    let mut first = start("Immediate Action", "Stomp");
    let graph = |env: &Env, seat, frames| {
        project_for_player(env.game.as_ref().unwrap(), PlayerId(seat), 64, frames)
            .unwrap()
            .admit()
            .unwrap()
    };
    for other in [
        start("Brago's Favor", "Stomp"),
        start("Immediate Action", "Oblivion"),
    ] {
        assert_ne!(first.state_digest().unwrap(), other.state_digest().unwrap());
        let json = |env: &Env| {
            env.observation_for_player(1)
                .unwrap()
                .to_json_with_history()
        };
        assert_eq!(json(&first), json(&other));
        let view = |env: &Env| format!("{:?}", env.decision_view(1).unwrap());
        assert_eq!(view(&first), view(&other));
        for frames in [false, true] {
            assert!(graph(&first, 1, frames) == graph(&other, 1, frames));
            assert!(graph(&first, 0, frames) != graph(&other, 0, frames));
        }
    }

    let pack = default_content_pack();
    let definition = pack.definition_id("Immediate Action").unwrap().0;
    let chosen = replacements::name_word("Stomp", &pack.name_candidates());
    for revealed in [false, true] {
        if revealed {
            let game = first.game.as_ref().unwrap();
            let index = game
                .action_space()
                .unwrap()
                .actions
                .iter()
                .position(|a| matches!(a, Action::TurnFaceUp { .. }))
                .unwrap();
            first.step(index as i64).unwrap();
        }
        for seat in 0..2 {
            let mut branch = first.fork().unwrap();
            let sampled = branch.determinize(seat, 42);
            assert_eq!(sampled.is_ok(), seat == 0 || revealed);
            for frames in [false, true] {
                let input = graph(&first, seat, frames);
                assert!(graph(&branch, seat, frames) == input);
                let card = input
                    .nodes
                    .iter()
                    .find(|node| node.definition == Some(definition));
                assert_eq!(card.is_some(), seat == 0 || revealed);
                if let Some(card) = card {
                    let NodeData::Object(row) = &card.data else {
                        panic!("expected a card")
                    };
                    assert_eq!(row.zone, ZoneType::Command as i32 + 1);
                    assert_eq!(row.face_down, i32::from(!revealed));
                    assert_eq!(row.is_token, 0);
                    assert!(card
                        .programs
                        .iter()
                        .any(|program| program.contains(&chosen)));
                }
            }
        }
    }
}

/// CR 701.49a, 309.4: a venture's dungeon choice is a `ChooseOption` offer per
/// dungeon, and a room's ability waits on the stack as a `DungeonRoom` trigger;
/// both project, admit and encode under either `card_frames` layout.
#[test]
fn input_projects_venture_choice_and_room_trigger() {
    use crate::{
        flow::decision::Decision,
        state::{ability::Effect, dungeon::DungeonId},
    };
    let player = PlayerId(0);
    let mut game = priority_fixture(&[]);
    let options = DungeonId::ALL
        .iter()
        .map(|&dungeon| vec![Effect::EnterRoom { dungeon, room: 0 }])
        .collect();
    game.suspend_rule_decision(Decision::ChooseOption { player, options });
    game.publish_action_space(game.suspended_decision_action_space().unwrap());
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        assert_eq!(
            offers(&input).count(),
            DungeonId::ALL.len(),
            "frames={card_frames}"
        );
    }

    let mut game = priority_fixture(&[]);
    game.enter_room(player, DungeonId::LostMineOfPhandelver, 0);
    let _ = game.flush_triggers();
    assert_eq!(game.state.stack_objects.len(), 1);
    game.refresh_priority_actions(player);
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        assert!(
            input.nodes.iter().any(
                |node| matches!(&node.data, NodeData::Effect(effect) if effect.stack_depth == 1)
            ),
            "frames={card_frames}"
        );
    }
}

#[test]
fn mana_split_projects_remaining_and_chosen_colors() {
    use crate::{
        flow::decision::Frame,
        state::mana::{Color, Colors},
    };

    let mut root = priority_fixture(&[]);
    root.run_execution(Frame::new(
        PlayerId(0),
        vec![Effect::AddManaCombination {
            amount: 4.into(),
            colors: Colors::from(Color::COLORS),
            restriction: None,
        }],
    ))
    .unwrap();
    root.publish_action_space(root.suspended_decision_action_space().unwrap());

    let pick = |game: &Game, index: usize| {
        let mut next = game.fork_unobserved();
        next.execute_decision_action(&game.action_space().unwrap().actions[index])
            .unwrap();
        next.publish_action_space(next.suspended_decision_action_space().unwrap());
        next
    };
    let white = pick(&root, 0);
    let ww = pick(&white, 0);
    let wu = pick(&white, 1);
    let uu = pick(&pick(&root, 1), 0);
    for viewer in [PlayerId(0), PlayerId(1)] {
        for frames in [false, true] {
            let check = |game: &Game, remaining, chosen| {
                let input = project_for_player(game, viewer, 64, frames)
                    .unwrap()
                    .admit()
                    .unwrap();
                let actions = game.action_space().unwrap();
                let count = if actions.player == Some(viewer) {
                    actions.actions.len()
                } else {
                    0
                };
                assert_eq!(offers(&input).count(), count);
                assert_eq!(input.ask.remaining, Some(remaining));
                let NodeData::Turn(turn) = &input.nodes[input.turn].data else {
                    panic!()
                };
                assert_eq!(turn.remaining, remaining);
                let mut expected = vec![AskTerm::AddMana.word()];
                expected.extend(program(&Mana::parse(chosen)).unwrap());
                expected.extend(number(remaining));
                assert_eq!(ask_text(&input), expected);
                input
            };
            check(&root, 4, "");
            assert_ne!(check(&white, 3, "W"), check(&ww, 2, "WW"));
            assert_ne!(check(&wu, 2, "WU"), check(&uu, 2, "UU"));
        }
    }
}

#[test]
fn intrepid_adversary_offers_only_payable_counts_to_the_chooser() {
    let mut game = priority_fixture(&["Intrepid Adversary"]);
    let player = PlayerId(0);
    hand_card(&mut game, player, "Intrepid Adversary");
    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("WWWWWW"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
    for _ in 0..4 {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    let actions = &game.action_space().unwrap().actions;
    assert!(matches!(
        actions.as_slice(),
        [
            Action::ChooseMode { mode: 1, .. },
            Action::ChooseMode { mode: 2, .. },
            Action::Decline { .. }
        ]
    ));
    assert_eq!(
        game.action_description(&actions[1]).as_deref(),
        Some("Pay {2}{W}{W} (2 times)")
    );
    for card_frames in [false, true] {
        for viewer in [player, PlayerId(1)] {
            let input = project_for_player(&game, viewer, usize::MAX, card_frames)
                .unwrap()
                .admit()
                .unwrap();
            assert_eq!(offers(&input).count(), if viewer == player { 3 } else { 0 });
        }
    }
    let hash = game.state.deterministic_hash();
    for mode in [0, 3, 128, usize::MAX] {
        assert!(game
            .execute_decision_action(&Action::ChooseMode { player, mode })
            .is_err());
        assert_eq!(game.state.deterministic_hash(), hash);
    }
}

#[test]
fn party_thrasher_projects_convoke_taps_in_both_frame_layouts() {
    use crate::state::{mana::Color, payment::Toward, permission::PlayTerms};

    let payer = PlayerId(0);
    let mut game = priority_fixture(&["Party Thrasher", "Gray Ogre", "Mazemind Tome"]);
    let creatures = ["Party Thrasher", "Gray Ogre"]
        .map(|name| game.scenario_force_battlefield(payer, name, true).unwrap());
    let tome = hand_card(&mut game, payer, "Mazemind Tome");
    let spell = game.move_object(tome, ZoneType::Exile);
    game.state.cast_permissions.grant(PlayGrant::new(
        spell,
        payer,
        PlayDuration::ThisTurn,
        PlayTerms::default(),
    ));
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == spell),
    );

    let actions = &game.action_space().unwrap().actions;
    for frames in [false, true] {
        let input = admitted_input(&game, frames);
        for permanent in creatures {
            let tap = Action::WaterbendTap {
                player: payer,
                permanent,
            };
            let edge = offers(&input)
                .find(|edge| actions[edge.offered.unwrap()] == tap)
                .expect("each creature can convoke the Tome");
            let object = game.permanent_object(permanent).unwrap();
            assert_eq!(
                input.nodes[edge.target].definition,
                Some(game.state[object].definition_id.0)
            );
            assert_eq!(
                edge.literal,
                program(&(Toward::Convoke, Color::Generic)).unwrap()
            );
        }
    }
}

#[test]
fn heirloom_epic_projects_creature_taps_in_both_frame_layouts() {
    use crate::state::{mana::Color, payment::Toward};

    let payer = PlayerId(0);
    let mut game = priority_fixture(&[
        "Heirloom Epic",
        "Gray Ogre",
        "Gray Ogre",
        "Gray Ogre",
        "Gray Ogre",
    ]);
    let epic = game
        .scenario_force_battlefield(payer, "Heirloom Epic", true)
        .unwrap();
    let ogres = [0; 4].map(|_| {
        game.scenario_force_battlefield(payer, "Gray Ogre", true)
            .unwrap()
    });
    let ogre = ogres[0];
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == epic),
    );

    let actions = &game.action_space().unwrap().actions;
    let tap = Action::WaterbendTap {
        player: payer,
        permanent: ogre,
    };
    for frames in [false, true] {
        let input = admitted_input(&game, frames);
        let edge = offers(&input)
            .find(|edge| actions[edge.offered.unwrap()] == tap)
            .expect("the creature can pay generic mana of Heirloom Epic");
        assert_eq!(
            edge.literal,
            program(&(Toward::TapCreatureForMana, Color::Generic)).unwrap()
        );
    }
}

#[test]
fn delve_offers_exclude_reserved_cards_in_both_frame_layouts() {
    let payer = PlayerId(0);
    let teval = "Teval, Arbiter of Virtue";
    let mut game = priority_fixture(&[
        teval,
        "Gray Ogre",
        "Forest",
        "Mountain",
        "Opt",
        "Counterspell",
    ]);
    game.scenario_force_battlefield(payer, teval, true).unwrap();
    let spell = hand_card(&mut game, payer, "Gray Ogre");
    hand_card(&mut game, PlayerId(1), "Counterspell");
    let [reserved, second, spare] = ["Forest", "Mountain", "Opt"].map(|name| {
        let card = hand_card(&mut game, payer, name);
        game.move_object(card, ZoneType::Graveyard)
    });
    game.state.mana_pool_mut(payer).add(&Mana::parse("R"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == spell),
    );

    for pick in [reserved, second] {
        step_offer(
            &mut game,
            |a| matches!(a, Action::SelectCard { object, .. } if *object == pick),
        );
        let pending = pick == reserved;
        let actions = &game.action_space().unwrap().actions;
        for frames in [false, true] {
            let input = admitted_input(&game, frames);
            assert!(offers(&input)
                .map(|edge| edge.offered.unwrap())
                .eq(0..actions.len()));
            if pending {
                use crate::state::{mana::Color, payment::Toward};
                let mut remaining = vec![second, spare];
                for edge in offers(&input) {
                    let Action::SelectCard { object, .. } = actions[edge.offered.unwrap()] else {
                        panic!("expected a delve payment")
                    };
                    assert!(remaining.contains(&object));
                    remaining.retain(|&id| id != object);
                    assert_eq!(
                        input.nodes[edge.target].definition,
                        Some(game.state[object].definition_id.0)
                    );
                    assert_eq!(
                        edge.literal,
                        program(&(Toward::Delve, Color::Generic)).unwrap()
                    );
                }
                assert!(remaining.is_empty());
            } else {
                assert!(actions
                    .iter()
                    .any(|a| matches!(a, Action::PassPriority { .. })));
            }
            let count = |zone: ZoneType, owned| {
                input
                    .nodes
                    .iter()
                    .filter_map(|node| {
                        let NodeData::Object(data) = &node.data else {
                            return None;
                        };
                        if data.zone != zone as i32 + 1 || data.viewer_owns != owned {
                            return None;
                        }
                        assert_eq!(node.definition.is_some(), owned == 1);
                        Some(node.count)
                    })
                    .sum::<f32>()
            };
            assert_eq!(count(ZoneType::Hand, 0), 1.);
            assert_eq!(count(ZoneType::Graveyard, 1), if pending { 3. } else { 1. });
            assert_eq!(count(ZoneType::Exile, 1), if pending { 0. } else { 2. });
        }
    }
}

/// CR 113.6b + CR 205.1b: Grist in hand projects its off-battlefield face (a
/// 1/1 Insect creature) to every consumer, with and without card frames.
#[test]
fn grist_in_hand_projects_its_off_battlefield_face_in_every_consumer() {
    let mut game = priority_fixture(&["Grist, the Hunger Tide"]);
    let grist = hand_card(&mut game, PlayerId(0), "Grist, the Hunger Tide");
    game.scenario_refresh_priority().unwrap();
    let definition = game.state[grist].definition_id.0;
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        let row = input
            .nodes
            .iter()
            .find_map(|node| match &node.data {
                NodeData::Object(data)
                    if node.definition == Some(definition)
                        && data.zone == ZoneType::Hand as i32 + 1 =>
                {
                    Some(data)
                }
                _ => None,
            })
            .expect("Grist in hand");
        // Frames carry the off-battlefield body; without them a hand row has none.
        let body = if card_frames { (1, 1) } else { (0, 0) };
        assert_eq!((row.power, row.toughness), body, "frames={card_frames}");
    }
    let view = Observation::for_player(&game, PlayerId(0));
    let card = view
        .agent_cards
        .iter()
        .find(|c| c.name == "Grist, the Hunger Tide")
        .expect("observed Grist");
    assert_eq!((card.power, card.toughness), (1, 1));
}

/// CR 702.151b + CR 611.2b: a reconfigured Lion Sash's `WhileAttached` effect
/// (and the other source/affected-bound durations) is an admitted program word
/// with and without card frames.
#[test]
fn bound_continuous_durations_are_admitted_in_both_frame_layouts() {
    let mut game = priority_fixture(&["Lion Sash"]);
    let sash = game
        .scenario_force_battlefield(PlayerId(0), "Lion Sash", true)
        .unwrap();
    let object = game.state.permanents[sash].as_ref().unwrap().object;
    for duration in [
        EffectDuration::WhileAttached,
        EffectDuration::WhileYouControlAffected,
        EffectDuration::WhileSourceTapped,
    ] {
        game.apply_continuous(
            Some(object),
            PlayerId(0),
            [Affected::Object(object)],
            Modification::RemoveTypes(vec![crate::state::card::CardType::Creature]),
            duration,
        );
    }
    game.scenario_refresh_priority().unwrap();
    for card_frames in [false, true] {
        admitted_input(&game, card_frames);
    }
}

/// CR 700.3: Liliana of the Veil's `-6` permanent-pile decisions (`PartitionPiles`
/// and `ChoosePile` with `PileOutcome::SacrificeChosen`) admit cleanly in both
/// frame layouts — including the `"unassigned permanents"` execution field.
#[test]
fn liliana_permanent_piles_admit_in_both_frame_layouts() {
    use crate::flow::decision::{Decision, PileOutcome};
    use crate::state::ability::PlayerSelector;
    let mut game = priority_fixture(&["Liliana of the Veil", "Island", "Swamp"]);
    let _p1 = game
        .scenario_force_battlefield(PlayerId(1), "Island", false)
        .unwrap();
    let _p2 = game
        .scenario_force_battlefield(PlayerId(1), "Swamp", false)
        .unwrap();
    let frame = crate::flow::decision::Frame::new(
        PlayerId(0),
        vec![Effect::SeparatePiles {
            look: 0,
            public: true,
            permanents_of: Some(PlayerSelector::EachOpponent),
            controller_splits: false,
        }],
    );
    game.run_execution(frame).unwrap();
    if let Some(space) = game.suspended_decision_action_space() {
        game.publish_action_space(space);
    }
    assert!(matches!(
        game.state.suspended_decision.as_ref().map(|s| &s.decision),
        Some(Decision::PartitionPiles {
            outcome: PileOutcome::SacrificeChosen,
            ..
        })
    ));
    for card_frames in [false, true] {
        admitted_input(&game, card_frames);
    }
    // Assign the two permanents to pile 1 and pile 2, then verify ChoosePile.
    step_offer(&mut game, |a| {
        matches!(a, Action::ChooseMode { mode: 0, .. })
    });
    step_offer(&mut game, |a| {
        matches!(a, Action::ChooseMode { mode: 1, .. })
    });
    assert!(matches!(
        game.state.suspended_decision.as_ref().map(|s| &s.decision),
        Some(Decision::ChoosePile {
            outcome: PileOutcome::SacrificeChosen,
            ..
        })
    ));
    for card_frames in [false, true] {
        admitted_input(&game, card_frames);
    }
}

/// CR 111.10i + CR 701.53a: a transformed Incubator token (`Phyrexian Token`,
/// `DefinitionKind::TokenBackFace`) reports `is_token: true` in its public
/// definition and admits cleanly across both policy-input frame layouts.
#[test]
fn exposed_back_face_of_incubator_in_both_frame_layouts() {
    let mut game = priority_fixture(&["Sunfall"]);
    let frame = crate::flow::decision::Frame::new(
        PlayerId(0),
        vec![Effect::Incubate {
            count: crate::state::ability::EffectValue::Fixed(2),
            token: "token.incubator".to_owned(),
        }],
    );
    game.run_execution(frame).unwrap();
    let incubator = game
        .iter_battlefield_permanents(PlayerId(0))
        .find(|&id| {
            let object = game.state.permanents[id].as_ref().unwrap().object;
            game.state[object].name == "Incubator Token"
        })
        .expect("Incubator token on battlefield");
    game.scenario_refresh_priority().unwrap();
    for frames in [false, true] {
        admitted_input(&game, frames);
    }
    let back = default_content_pack()
        .transforming_faces(&game.state[game.permanent_object(incubator).unwrap()])
        .unwrap()
        .back
        .0;
    game.create_token("token.zombie", PlayerId(0)).unwrap();
    let state = game.state.deterministic_hash_value();
    let backs: Vec<_> = state["cards"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|card| card.get("back_definition_id"))
        .collect();
    assert_eq!(backs, [&serde_json::json!(back)]);

    // Transform the Incubator token to its Phyrexian Token back face.
    let object = game.state.permanents[incubator].as_ref().unwrap().object;
    game.transform_permanent(incubator, crate::flow::zones::TransformCause::Instruction);
    game.scenario_refresh_priority().unwrap();
    let back_def_id = game.state[object].definition_id;
    let pub_def = default_content_pack()
        .public_definition(back_def_id)
        .expect("public definition for Phyrexian Token");
    assert_eq!(pub_def["name"], serde_json::json!("Phyrexian Token"));
    assert_eq!(pub_def["is_token"], serde_json::json!(true));
    let view = Observation::for_player(&game, PlayerId(0));
    let perm = view
        .agent_permanents
        .iter()
        .find(|p| p.back_face_up == Some(true))
        .expect("observed Phyrexian Token");
    assert!(perm.is_token);
    for card_frames in [false, true] {
        admitted_input(&game, card_frames);
    }
}

/// CR 702.81a: Wrenn and Six's emblem grants Retrace to instants and sorceries
/// in the graveyard and admits cleanly in both policy-input frame layouts.
#[test]
fn wrenn_and_six_emblem_retrace_admits_in_both_frame_layouts() {
    let mut game = priority_fixture(&["Wrenn and Six", "Lightning Bolt", "Mountain"]);
    let frame = crate::flow::decision::Frame::new(
        PlayerId(0),
        vec![Effect::CreateEmblem {
            key: "emblem.wrenn_and_six".to_owned(),
        }],
    );
    game.run_execution(frame).unwrap();
    let bolt = hand_card(&mut game, PlayerId(0), "Lightning Bolt");
    let _bolt = game.move_object(bolt, ZoneType::Graveyard);
    let _land = hand_card(&mut game, PlayerId(0), "Mountain");
    game.state
        .mana_pool_mut(PlayerId(0))
        .add(&Mana::parse("R"), None);
    game.scenario_refresh_priority().unwrap();
    assert!(
        game.action_space()
            .unwrap()
            .actions
            .iter()
            .any(|a| matches!(a, Action::CastSpell { .. })),
        "Retrace should offer casting Lightning Bolt from the graveyard"
    );
    for card_frames in [false, true] {
        admitted_input(&game, card_frames);
    }
}

/// CR 114.4: an emblem naming a source (Tibalt, Cosmic Impostor's emblem) reads
/// what that source exiled, so the projection links the emblem to the exiled card
/// even after the source is gone.
#[test]
fn emblem_naming_a_source_projects_the_exiled_object_edge() {
    use crate::flow::trigger::ExileReturn;
    use crate::state::ability::AbilitySet;
    use crate::state::permanent::ValueChoice;
    let me = PlayerId(0);
    let mut game = priority_fixture(&["Parallax Wave", "Hill Giant"]);
    let source = game
        .scenario_force_battlefield(me, "Parallax Wave", true)
        .unwrap();
    let source = game.permanent_object(source).unwrap();
    let exiled = hand_card(&mut game, me, "Hill Giant");
    let exiled = game.move_object(exiled, ZoneType::Exile);
    let emblem = game.create_emblem("emblem.wrenn_and_six", me);
    game.state[emblem].set_chosen_value(ValueChoice::Objects(vec![source]));
    let set = AbilitySet::Printed(game.state[source].definition_id);
    game.state
        .link_exile(source, set, exiled, ExileReturn::Never);
    // CR 114.4: the emblem outlives its source, so the edge must not need it on the battlefield.
    game.move_object(source, ZoneType::Graveyard);
    game.scenario_refresh_priority().unwrap();
    // The named object is an edge, never an observed answer: a captured
    // observation must read back from its own JSON.
    let json = crate::agent::observation::Observation::new(&game, &[]).to_json();
    serde_json::from_str::<crate::agent::observation::Observation>(&json)
        .expect("observation with an emblem naming a source reads back");
    let hill = default_content_pack()
        .definition_id("Hill Giant")
        .unwrap()
        .0;
    check_views(&game, |input| {
        let edge = answers(input, "exiled_object")
            .find(|e| {
                input.nodes[e.target].definition == Some(hill) && {
                    let from = &input.nodes[e.source];
                    from.definition != input.nodes[e.target].definition
                        && from.definition
                            != default_content_pack()
                                .definition_id("Parallax Wave")
                                .map(|d| d.0)
                }
            })
            .expect("emblem to exiled-card edge");
        assert_ne!(edge.source, edge.target);
    });
}

#[test]
fn rockets_projects_announcement_fee_and_partial_output() {
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Wizard's Rockets"]);
    game.mana_floats[0] = crate::state::player::ManaFloats::All;
    game.mana_payment[0] = ManaPayment::Manual;
    let source = game
        .scenario_force_battlefield(player, "Wizard's Rockets", true)
        .unwrap();
    for _ in 0..2 {
        game.scenario_force_battlefield(player, "Island", true)
            .unwrap();
    }
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == source),
    );
    let announcement = game.fork_unobserved();
    step_offer(&mut game, |a| {
        matches!(a, Action::ChooseMode { mode: 2, .. })
    });
    let fee = game.fork_unobserved();
    step_offer(&mut game, |a| matches!(a, Action::PayCost { .. }));
    step_offer(&mut game, |a| {
        matches!(a, Action::ChooseMode { mode: 1, .. })
    });
    for viewer in [player, PlayerId(1)] {
        for frames in [false, true] {
            let project = |game: &Game| {
                let input = project_for_player(game, viewer, 64, frames)
                    .unwrap()
                    .admit()
                    .unwrap();
                assert_eq!(
                    offers(&input).count(),
                    if viewer == player {
                        game.action_space().unwrap().actions.len()
                    } else {
                        0
                    }
                );
                input
            };
            let x = project(&announcement);
            assert_eq!(ask_text(&x), [AskTerm::X.word()]);
            let paid = project(&fee);
            if viewer == player {
                assert_eq!(ask_text(&paid).first(), Some(&AskTerm::Mana.word()));
            } else {
                let mut expected = vec![AskTerm::X.word()];
                expected.extend(number(2));
                assert_eq!(ask_text(&paid), expected);
            }
            let split = project(&game);
            let mut expected = vec![AskTerm::AddMana.word()];
            expected.extend(program(&Mana::parse("U")).unwrap());
            expected.extend(number(1));
            assert_eq!(ask_text(&split), expected);
        }
    }
}

#[test]
fn monarch_replay_keeps_the_player_held_return_until_combat_damage() {
    use crate::{agent::env::Env, state::ability::LinkedExile};
    let [holder, challenger] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture_with_decklists(
        &[
            "Palace Jailer",
            "Unsummon",
            "Gray Ogre",
            "Forth Eorlingas!",
            "Plains",
            "Mountain",
        ],
        DecklistMode::Open,
    );
    let jailer = hand_card(&mut game, holder, "Palace Jailer");
    let bounce = hand_card(&mut game, holder, "Unsummon");
    let forth = hand_card(&mut game, challenger, "Forth Eorlingas!");
    for land in ["Plains", "Mountain", "Island"] {
        game.scenario_force_battlefield(challenger, land, true)
            .unwrap();
    }
    let ogre = game
        .scenario_force_battlefield(challenger, "Gray Ogre", true)
        .unwrap();
    let card = game
        .state
        .card_id(game.permanent_object(ogre).unwrap())
        .unwrap();
    *game.state.mana_pool_mut(holder) = Mana::parse("WWUUU").into();
    game.scenario_refresh_priority().unwrap();
    let mut env = Env::new(161, false, false);
    env.game = Some(game.clone());
    let mut cold = env.snapshot().unwrap().restore(Default::default()).unwrap();
    let replay = cold.fixture_game_mut();
    let cast = |id| move |a: &Action| matches!(a, Action::CastSpell {object, ..} if *object == id);
    assert_eq!(game.state.monarch, None);
    check_views(&game, |input| {
        assert!(!input
            .nodes
            .iter()
            .any(|node| node.programs.contains(&vec![TextTerm::Monarch.word()])));
    });
    replay_choice(&mut game, replay, cast(jailer));
    replay_resolution(&mut game, replay);
    replay_choice(&mut game, replay, |a| {
        matches!(a, Action::ChooseTrigger { .. })
    });
    replay_choice(
        &mut game,
        replay,
        |a| matches!(a, Action::ChooseTarget {target: Target::Permanent(id), ..} if *id == ogre),
    );
    replay_resolution(&mut game, replay);
    replay_resolution(&mut game, replay);
    replay_choice(&mut game, replay, cast(bounce));
    // The Jailer is the only creature left.
    replay_choice(&mut game, replay, |a| {
        matches!(a, Action::ChooseTarget { .. })
    });
    replay_resolution(&mut game, replay);
    for _ in 0..40 {
        if game.can_cast_sorceries(challenger) {
            break;
        }
        replay_choice(&mut game, replay, pass_priority);
    }
    replay_choice(&mut game, replay, cast(forth));
    replay_choice(&mut game, replay, |a| {
        matches!(a, Action::ChooseMode { mode: 1, .. })
    });
    replay_resolution(&mut game, replay);
    for _ in 0..30 {
        if game.state.stack_objects.len() == 2 {
            break;
        }
        replay_choice(&mut game, replay, |a| {
            pass_priority(a)
                || matches!(
                    a,
                    Action::DeclareAttacker {
                        attack: Some(_),
                        ..
                    }
                )
        });
    }
    // APNAP puts the monarch's inherent trigger above Forth's delayed trigger.
    assert_eq!(game.state.stack_objects.len(), 2);
    let exiled = game.state.object_of(card);
    let duration = program(&LinkedExile::UntilOpponentBecomesMonarch).unwrap();
    let check_pending = |branch: &Game| {
        assert_eq!(branch.state.monarch, Some(holder));
        assert_eq!(branch.state.zones.zone_of(exiled), Some(ZoneType::Exile));
        check_views(branch, |input| {
            let mut links = answers(input, "exiled_object");
            let link = links.next().unwrap();
            assert!(links.next().is_none());
            let player = &input.nodes[link.source];
            assert!(
                matches!(&player.data, NodeData::Player(p) if p.is_viewer == i32::from(input.viewer == holder))
            );
            assert!(player.programs.contains(&vec![TextTerm::Monarch.word()]));
            assert!(input.nodes[link.target].programs.contains(&duration));
        });
    };
    check_pending(replay);
    check_pending(&game.fork_observed());
    for viewer in [holder, challenger] {
        let mut world = game.fork_observed();
        world.determinize(viewer, 7).unwrap();
        check_pending(&world);
    }
    replay_resolution(&mut game, replay);
    assert_eq!(game.state.monarch, Some(challenger));
    let returned = game.state.object_of(card);
    assert_ne!(returned, exiled);
    assert_eq!(
        game.state.zones.zone_of(returned),
        Some(ZoneType::Battlefield)
    );
    replay_resolution(&mut game, replay);
    assert_eq!(game.state.object_of(card), returned);
    check_views(&game, |input| {
        assert!(answers(input, "exiled_object").next().is_none())
    });
}

#[test]
fn monarch_and_source_less_draw_are_public_in_both_layouts() {
    let mut game = priority_fixture_with_decklists(&["Gray Ogre"], DecklistMode::Open);
    let active = PlayerId(0);
    game.enable_presentation();
    game.become_monarch(active);
    game.emit(GameEvent::StepStarted {
        step: crate::flow::turn::StepKind::End,
    });
    game.process_game_events();
    assert!(game.flush_triggers().is_none());
    game.refresh_priority_actions(active);
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        let mut crowns = input
            .nodes
            .iter()
            .filter(|node| node.programs.contains(&vec![TextTerm::Monarch.word()]));
        assert!(matches!(&crowns.next().unwrap().data, NodeData::Player(p) if p.is_viewer == 1));
        assert!(crowns.next().is_none());
        let (index, draw) = input.nodes.iter().enumerate().find(|(_, node)| {
            matches!(&node.data, NodeData::Effect(effect) if effect.stack_depth == 1)
        }).unwrap();
        assert_eq!(draw.definition, None);
        assert!(!draw.programs.is_empty());
        assert!(!input
            .edges
            .iter()
            .any(|edge| { edge.source == index && edge.kind == EdgeKind::Source.word() }));
    }
    for viewer in [active, PlayerId(1)] {
        let facts = game.presentation_facts(viewer);
        assert!(facts.iter().flat_map(|fact| &fact.lines).any(|line| {
            matches!(&line.kind, crate::experience::PresentationKind::Monarch { player } if player.0 == 0)
        }));
        let mut world = game.fork_observed();
        world.determinize(viewer, 7).unwrap();
        let view = Observation::for_player(&world, viewer);
        assert_eq!(view.agent.monarch, viewer == active);
        assert_eq!(view.opponent.monarch, viewer != active);
    }
}

#[test]
fn fastbond_projects_the_next_land_play_in_both_payment_modes() {
    let me = PlayerId(0);
    let pack = default_content_pack();
    let id = pack.definition_id("Fastbond").unwrap();
    let printed = definition_tokens_unchecked(pack.definition(id).unwrap(), pack).unwrap();
    assert!(printed.contains(&variant("Modification::UnlimitedLandPlays")));
    assert!(printed.contains(&variant("TriggerCondition::PlaysLand")));
    assert!(printed
        .windows(2)
        .any(|pair| pair == [field("min_nth"), (TokenKind::Integer as u16, 2)]));

    let [manual, auto] = [ManaPayment::Manual, ManaPayment::Auto].map(|payment| {
        let mut game = priority_fixture(&["Fastbond", "Forest", "Mountain"]);
        game.mana_payment[0] = payment;
        game.scenario_force_battlefield(me, "Fastbond", true).unwrap();
        let first = hand_card(&mut game, me, "Forest");
        let second = hand_card(&mut game, me, "Mountain");
        let hidden = game.state[second].definition_id;
        game.refresh_priority_actions(me);
        step_offer(
            &mut game,
            |a| matches!(a, Action::PlayLand {object,..} if *object == first),
        );
        for frames in [false, true] {
            let input = admitted_input(&game, frames);
            assert!(input.nodes.iter().any(|n| n.definition == Some(id.0)));
            assert!(input.nodes.iter().any(|n| matches!(&n.data, NodeData::Player(p) if p.is_viewer == 1 && p.lands_played_this_turn == 1)));
            let actions = &game.action_space().unwrap().actions;
            let lands: Vec<_> = offers(&input)
                .filter_map(|e| match actions[e.offered.unwrap()] {
                    Action::PlayLand { object, .. } => Some(object),
                    _ => None,
                })
                .collect();
            assert_eq!(lands, [second]);
            let opponent = project_for_player(&game, PlayerId(1), 64, frames)
                .unwrap()
                .admit()
                .unwrap();
            let mut opponent_hand = opponent.nodes.iter().filter(|n| {
                matches!(
                    &n.data,
                    NodeData::Object(row)
                        if row.zone == ZoneType::Hand as i32 + 1 && row.viewer_owns == 0
                )
            });
            let hidden_card = opponent_hand.next().unwrap();
            assert!(opponent_hand.next().is_none());
            assert_eq!(hidden_card.definition, None);
            assert_eq!(hidden_card.count, 1.0);
            // Both seats share a cloned decklist in priority_fixture, so the opponent's
            // own pool row may still name Mountain while the active player's hand stays hidden.
            assert!(opponent
                .nodes
                .iter()
                .filter(|n| n.definition == Some(hidden.0))
                .all(|n| matches!(
                    &n.data,
                    NodeData::Object(row) if row.viewer_owns == 1 && row.zone == nodes::POOL_ZONE
                )));
        }
        step_offer(
            &mut game,
            |a| matches!(a, Action::PlayLand {object,..} if *object == second),
        );
        assert_eq!(game.state.stack_objects.len(), 1);
        game.state.deterministic_hash()
    });
    assert_eq!(manual, auto);
}

#[test]
fn fading_wave_replays_the_cost_and_public_exile_link() {
    let me = PlayerId(0);
    let mut game = priority_fixture(&["Parallax Wave", "Gray Ogre", "Hill Giant"]);
    let wave = game
        .scenario_force_battlefield(me, "Parallax Wave", true)
        .unwrap();
    let ogre = game
        .scenario_force_battlefield(PlayerId(1), "Gray Ogre", true)
        .unwrap();
    game.scenario_force_battlefield(me, "Hill Giant", true)
        .unwrap();
    game.change_counters(wave, CounterKind::Fade, 5).unwrap();
    game.scenario_refresh_priority().unwrap();
    let mut replay = game.clone();
    replay_choice(
        &mut game,
        &mut replay,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == wave),
    );
    replay_choice(
        &mut game,
        &mut replay,
        |a| matches!(a, Action::ChooseTarget {target: Target::Permanent(id), ..} if *id == ogre),
    );
    replay_resolution(&mut game, &mut replay);
    let pack = default_content_pack();
    let id = pack.definition_id("Parallax Wave").unwrap();
    assert_eq!(game.state_digest_over(pack), replay.state_digest_over(pack));
    let printed = definition_tokens_unchecked(pack.definition(id).unwrap(), pack).unwrap();
    assert!(printed.contains(&variant("StaticAbility::Fading")));
    check_views(&game, |input| {
        let mut links = answers(input, "exiled_object");
        let link = links.next().unwrap();
        assert!(links.next().is_none());
        let source = &input.nodes[link.source];
        assert_eq!(source.definition, Some(id.0));
        assert!(source
            .programs
            .contains(&program(&(CounterKind::Fade, 4)).unwrap()));
        assert_eq!(
            input.nodes[link.target].definition,
            Some(pack.definition_id("Gray Ogre").unwrap().0)
        );
    });
}

#[test]
fn ravenous_amulet_projects_soul_counters_after_sacrifice() {
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Ravenous Amulet"]);
    let amulet = game
        .scenario_force_battlefield(player, "Ravenous Amulet", true)
        .unwrap();
    let source = game.permanent_object(amulet).unwrap();
    *game.state.mana_pool_mut(player) = Mana::parse("4").into();
    for count in [1, 3] {
        let mut branch = game.clone();
        branch
            .change_counters(amulet, CounterKind::Soul, count)
            .unwrap();
        branch.refresh_priority_actions(player);
        step_offer(
            &mut branch,
            |a| matches!(a, Action::ActivateAbility { permanent, ability_index: 1, .. } if *permanent == amulet),
        );
        assert!(branch.state.permanent_of(source).is_none());
        let soul = program(&(CounterKind::Soul, count)).unwrap();
        check_views(&branch, |input| {
            assert!(input
                .nodes
                .iter()
                .any(|node| matches!(node.data, NodeData::Effect(_))
                    && node.programs.contains(&soul)));
        });
    }
}

#[test]
fn fading_wire_replays_last_known_count_and_ordered_picks() {
    use crate::agent::env::Env;
    let opponent = PlayerId(1);
    let lands = ["Island", "Mountain", "Swamp", "Forest"];
    let mut game = priority_fixture(&["Tangle Wire", "Mountain", "Swamp", "Forest"]);
    let wire = game
        .scenario_force_battlefield(PlayerId(0), "Tangle Wire", true)
        .unwrap();
    let source = game.permanent_object(wire).unwrap();
    let pool = lands.map(|name| {
        game.scenario_force_battlefield(opponent, name, true)
            .unwrap()
    });
    game.scenario_refresh_priority().unwrap();
    for _ in 0..30 {
        if !game.state.stack_objects.is_empty() {
            break;
        }
        step_offer(&mut game, pass_priority);
    }
    assert_eq!(game.state.stack_objects.len(), 1);
    for count in [1, 3] {
        let mut branch = game.clone();
        branch
            .change_counters(wire, CounterKind::Fade, count)
            .unwrap();
        let fade = program(&(CounterKind::Fade, count)).unwrap();
        check_views(&branch, |input| {
            assert!(input
                .nodes
                .iter()
                .any(|node| matches!(node.data, NodeData::Object(_))
                    && node.programs.contains(&fade)));
        });
        branch.move_object(source, ZoneType::Graveyard);
        branch.scenario_refresh_priority().unwrap();
        check_views(&branch, |input| {
            assert!(input
                .nodes
                .iter()
                .any(|node| matches!(node.data, NodeData::Effect(_))
                    && node.programs.contains(&fade)));
        });
        let mut env = Env::new(161, false, false);
        env.game = Some(branch.clone());
        let mut cold = env.snapshot().unwrap().restore(Default::default()).unwrap();
        let replay = cold.fixture_game_mut();
        replay_resolution(&mut branch, replay);
        for i in 0..count as usize {
            let expected = pool[i..]
                .iter()
                .map(|&id| branch.permanent_object(id).unwrap())
                .collect::<Vec<_>>();
            let space = branch.action_space().unwrap();
            assert_eq!(space.player, Some(opponent));
            assert_eq!(
                space.actions,
                expected
                    .iter()
                    .map(|&object| Action::SelectCard {
                        player: opponent,
                        object
                    })
                    .collect::<Vec<_>>()
            );
            check_views(&branch, |input| {
                if input.viewer == opponent {
                    assert!(offers(input)
                        .map(|edge| input.nodes[edge.target].definition)
                        .eq(expected
                            .iter()
                            .map(|&obj| Some(branch.state[obj].definition_id.0))));
                }
            });
            replay_choice(
                &mut branch,
                replay,
                |a| matches!(a, Action::SelectCard {object, ..} if *object == expected[0]),
            );
        }
        for (i, id) in pool.iter().enumerate() {
            assert_eq!(
                branch.state.permanents[*id].as_ref().unwrap().tapped,
                i < count as usize
            );
        }
        assert_eq!(
            branch.state_digest_over(default_content_pack()),
            cold.state_digest().unwrap()
        );
    }
}

pub(crate) fn assert_public_vote(game: &Game, voter: PlayerId, object: ObjectId) {
    let chooser = game.next_player(voter);
    for viewer in [voter, chooser] {
        for frames in [false, true] {
            let input = project_for_player(game, viewer, 64, frames)
                .unwrap()
                .admit()
                .unwrap();
            assert_eq!(ask_text(&input)[0], variant("Effect::Vote"));
            let link = |label| {
                answers(&input, label)
                    .find(|e| e.source == input.ask.holder)
                    .unwrap()
            };
            for (label, seat) in [("player", chooser), ("by", voter)] {
                assert!(matches!(&input.nodes[link(label).target].data,
                    NodeData::Player(p) if p.is_viewer == i32::from(viewer == seat)));
            }
            let voted = link("voted");
            assert_eq!(voted.slot, link("by").slot);
            if viewer == chooser {
                let actions = &game.action_space().unwrap().actions;
                let index = actions
                    .iter()
                    .position(|a| {
                        *a == Action::SelectCard {
                            player: chooser,
                            object,
                        }
                    })
                    .unwrap();
                assert_eq!(offers(&input).nth(index).unwrap().target, voted.target);
            } else {
                assert_eq!(offers(&input).count(), 0);
            }
        }
    }
}

pub(crate) fn check_oath_decision(game: &Game, actor: PlayerId, choices: usize) {
    for viewer in [PlayerId(0), PlayerId(1)] {
        for frames in [false, true] {
            let input = project_for_player(game, viewer, 64, frames)
                .unwrap()
                .admit()
                .unwrap();
            assert_eq!(
                offers(&input).count(),
                if viewer == actor { choices } else { 0 }
            );
            assert!(!input.nodes.iter().any(|node| {
                matches!(&node.data, NodeData::Object(row) if row.zone == ZoneType::Library as i32 + 1)
                    && node.definition.is_some()
            }));
        }
    }
}

#[test]
fn detectives_phoenix_projects_bestow_price_and_evidence_progress() {
    use crate::{flow::payment::CostComponent, state::ability::PaymentCost};
    let player = PlayerId(0);
    let opponent = PlayerId(1);
    let mut game = priority_fixture(&[
        "Detective's Phoenix",
        "Hill Giant",
        "Bear Cub",
        "Forest",
        "Gray Ogre",
    ]);
    game.scenario_force_battlefield(player, "Gray Ogre", true)
        .unwrap();
    let [phoenix, giant, cub, _] =
        ["Detective's Phoenix", "Hill Giant", "Bear Cub", "Forest"].map(|name| {
            let object = hand_card(&mut game, player, name);
            game.move_object(object, ZoneType::Graveyard)
        });
    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("R"), None);
    game.scenario_refresh_priority().unwrap();
    let cast = |a: &Action| matches!(a, Action::CastSpell { object, profile: SpellProfile::Swapped(TextSwap::Bestow), .. } if *object == phoenix);
    let mut price = program(&ManaCost::parse("{R}")).unwrap();
    price.extend(program(&[PaymentCost::CollectEvidence(6)]).unwrap());
    let cost = literal(Some(TextTerm::PayCost.word()), price);
    for frames in [false, true] {
        let input = admitted_input(&game, frames);
        let actions = &game.action_space().unwrap().actions;
        let offer = offers(&input)
            .find(|edge| cast(&actions[edge.offered.unwrap()]))
            .unwrap();
        assert!(offer.literal.ends_with(&cost));
    }
    step_offer(&mut game, cast);
    step_offer(&mut game, |a| matches!(a, Action::ChooseTarget { .. }));
    let evidence = program(&CostComponent::CollectEvidence {
        min_value: 6,
        value: 0,
        linked: false,
    })
    .unwrap();
    for (remaining, pick) in [(6, Some(giant)), (2, Some(cub)), (0, None)] {
        let actions = &game.action_space().unwrap().actions;
        for frames in [false, true] {
            let input = admitted_input(&game, frames);
            assert_eq!(input.ask.remaining, Some(remaining));
            assert!(ask_text(&input)
                .windows(evidence.len())
                .any(|part| part == evidence));
            assert_eq!(offers(&input).count(), actions.len());
            assert_eq!(
                offers(&input)
                    .any(|edge| matches!(actions[edge.offered.unwrap()], Action::PayCost { .. })),
                remaining == 0
            );
            let waiting = project_for_player(&game, opponent, 64, frames)
                .unwrap()
                .admit()
                .unwrap();
            assert_eq!(offers(&waiting).count(), 0);
            assert_eq!(waiting.ask.remaining, None);
        }
        if let Some(card) = pick {
            let before = crate::search_state::witness(&game);
            assert!(game.pay_cost_action(player).is_err());
            if card == cub {
                assert!(game.pay_with_object(player, giant).is_err());
            }
            assert_eq!(crate::search_state::witness(&game), before);
            step_offer(
                &mut game,
                |a| matches!(a, Action::SelectCard { object, .. } if *object == card),
            );
        }
    }
}

/// Ward—Collect evidence 4 resolves as a payment: the payer sees the evidence
/// still owed fall 4 -> 2 -> 0 in both frames, and the waiting seat sees none.
#[test]
fn axebane_ferox_ward_projects_collect_evidence_progress() {
    use crate::flow::payment::CostComponent;
    let [payer, owner] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture(&[
        "Axebane Ferox",
        "Lightning Strike",
        "Bear Cub",
        "Hill Giant",
    ]);
    let ferox = game
        .scenario_force_battlefield(owner, "Axebane Ferox", true)
        .unwrap();
    let strike = hand_card(&mut game, payer, "Lightning Strike");
    let cubs = ["Bear Cub", "Hill Giant"].map(|name| {
        let card = hand_card(&mut game, payer, name);
        game.move_object(card, ZoneType::Graveyard)
    });
    *game.state.mana_pool_mut(payer) = Mana::parse("1R").into();
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == strike),
    );
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == ferox),
    );
    while !matches!(
        game.action_space().unwrap().actions.first(),
        Some(Action::SelectCard { .. })
    ) {
        step_offer(&mut game, pass_priority);
    }
    let evidence = program(&CostComponent::CollectEvidence {
        min_value: 4,
        value: 0,
        linked: false,
    })
    .unwrap();
    for (remaining, pick) in [(4, cubs[0]), (2, cubs[1])] {
        let actions = &game.action_space().unwrap().actions;
        for frames in [false, true] {
            let input = admitted_input(&game, frames);
            assert_eq!(input.ask.remaining, Some(remaining));
            assert!(ask_text(&input)
                .windows(evidence.len())
                .any(|part| part == evidence));
            assert_eq!(offers(&input).count(), actions.len());
            let waiting = project_for_player(&game, owner, 64, frames)
                .unwrap()
                .admit()
                .unwrap();
            assert_eq!(offers(&waiting).count(), 0);
            assert_eq!(waiting.ask.remaining, None);
        }
        step_offer(
            &mut game,
            |a| matches!(a, Action::SelectCard { object, .. } if *object == pick),
        );
    }
    // The threshold is met and only the finish remains, so the lone offer is taken.
    assert!(matches!(
        game.action_space().unwrap().actions[..],
        [Action::PassPriority { .. }]
    ));
}

/// CR 101.4: Exhume's second chooser sees the first chooser's public
/// graveyard pick as a `Chosen` edge, whichever card it was, in both frames.
#[test]
fn exhume_projects_the_first_choosers_graveyard_pick_to_the_next_chooser() {
    let [ap, nap] = [PlayerId(0), PlayerId(1)];
    for pick in 0..2 {
        let mut game =
            priority_fixture(&["Exhume", "Savannah Lions", "Llanowar Elves", "Siege Rhino"]);
        let exhume = hand_card(&mut game, ap, "Exhume");
        let mut bury = |player, name: &str| {
            let card = hand_card(&mut game, player, name);
            game.move_object(card, ZoneType::Graveyard)
        };
        let picked = [bury(ap, "Savannah Lions"), bury(ap, "Llanowar Elves")][pick];
        bury(nap, "Llanowar Elves");
        bury(nap, "Siege Rhino");
        *game.state.mana_pool_mut(ap) = Mana::parse("1B").into();
        game.scenario_refresh_priority().unwrap();
        step_offer(
            &mut game,
            |a| matches!(a, Action::CastSpell { object, .. } if *object == exhume),
        );
        while !matches!(
            game.action_space().unwrap().actions.first(),
            Some(Action::SelectCard { .. })
        ) {
            step_offer(&mut game, pass_priority);
        }
        assert_eq!(game.action_space().unwrap().player, Some(ap));
        let definition = game.state[picked].definition_id.0;
        step_offer(
            &mut game,
            |a| matches!(a, Action::SelectCard { object, .. } if *object == picked),
        );
        assert_eq!(game.action_space().unwrap().player, Some(nap));
        check_views(&game, |input| {
            let chosen: Vec<_> = answers(input, "chosen")
                .map(|edge| input.nodes[edge.target].definition)
                .collect();
            // Only the player being asked carries the decision's answers.
            let expected = if input.viewer == nap {
                vec![Some(definition)]
            } else {
                vec![]
            };
            assert_eq!(chosen, expected);
        });
        step_offer(&mut game, |a| matches!(a, Action::SelectCard { .. }));
        while !game.state.stack_objects.is_empty() {
            step_offer(&mut game, pass_priority);
        }
        for player in [ap, nap] {
            assert_eq!(
                game.state
                    .zones
                    .zone_objects(ZoneType::Battlefield, player)
                    .len(),
                1
            );
        }
    }
}

#[test]
fn splice_policy_follows_private_picks_and_public_clauses() {
    let player = PlayerId(0);
    let names = [
        "Otherworldly Journey",
        "Through the Breach",
        "Goryo's Vengeance",
        "Azusa, Lost but Seeking",
        "Gray Ogre",
        "Forest",
    ];
    let mut game = priority_fixture(&names);
    let [main, breach, vengeance, legend] =
        [0, 1, 2, 3].map(|i| hand_card(&mut game, player, names[i]));
    let legend = game.move_object(legend, ZoneType::Graveyard);
    hand_card(&mut game, player, "Island");
    let ogre = game
        .scenario_force_battlefield(player, names[4], true)
        .unwrap();
    *game.state.mana_pool_mut(player) = Mana::parse("5WRRB").into();
    game.scenario_refresh_priority().unwrap();
    let mut replay = game.clone();
    replay_choice(
        &mut game,
        &mut replay,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == main),
    );
    let pick =
        |card| move |a: &Action| matches!(a, Action::SelectCard {object, ..} if *object == card);
    replay_choice(&mut game, &mut replay, pick(breach));
    let bound = |game: &Game| match &game.state.stack_objects[0] {
        StackObject::Spell(spell) => spell.bound.clone(),
        _ => panic!("expected the announced spell"),
    };
    assert!(!bound(&game).has_splice());
    check_views(&game, |input| {
        let view = Observation::for_player(&game, input.viewer);
        assert!(!view.to_json().contains("spliced_cards"));
        assert_eq!(
            input
                .edges
                .iter()
                .filter(|e| e.label == Some(AnswerLabel::Chosen))
                .count(),
            usize::from(input.viewer == player)
        );
        if input.viewer != player {
            assert!(!view.to_json().contains(names[1]));
        }
    });
    let viewer = PlayerId(1);
    let mut private = game.fork_unobserved();
    private.state.disclosure = DecklistDisclosure::Open;
    assert!(private
        .determinize(viewer, 17)
        .unwrap_err()
        .to_string()
        .contains("casting or activating"));
    assert!(matches!(
        PossibleWorldSpace::for_viewer(&private, viewer).materialize_index(
            &private,
            0,
            13,
            MaterializeMode::PreserveViewerRoot
        ),
        Err(MaterializeError::UnsupportedActingPrompt)
    ));
    replay_choice(&mut game, &mut replay, pick(vengeance));
    let revealed = bound(&game);
    assert_eq!(revealed.segments().len(), 3);
    assert_eq!(
        revealed.clause_id(1),
        Some(crate::state::bound_program::ClauseId {
            segment: 2,
            local: 0
        })
    );
    for target in [
        Some(Target::Permanent(ogre)),
        Some(Target::GraveyardCard(legend)),
        None,
    ] {
        check_views(&game, |input| {
            let view = Observation::for_player(&game, input.viewer);
            let spell = &view.stack_objects[0];
            assert_eq!(spell.spliced_cards, names[1..3]);
            assert!(spell.description.is_none());
            assert!(view.to_json().contains("spliced_cards"));
        });
        for fork in [game.fork_observed(), game.fork_unobserved()] {
            assert!(crate::search_state::witness(&game) == crate::search_state::witness(&fork));
            let copied = bound(&fork);
            assert_eq!(copied.segments().len(), revealed.segments().len());
            for (a, b) in revealed.segments().iter().zip(copied.segments()) {
                assert!(std::ptr::eq(a.effects(), b.effects()));
            }
        }
        if let Some(expected) = target {
            replay_choice(
                &mut game,
                &mut replay,
                |a| matches!(a, Action::ChooseTarget {target, ..} if *target == expected),
            );
        }
    }
    let mut public = game.fork_unobserved();
    public.state.disclosure = DecklistDisclosure::Open;
    let space = check_sampled_views(&public, viewer);
    assert!(space.worlds().len() > 1);
    for world in space.worlds() {
        for name in &names[1..3] {
            assert_eq!(world.hand.get(*name), Some(&1));
        }
    }
}

#[test]
fn booster_tutor_projects_only_the_open_pack_to_both_viewers() {
    use crate::{agent::heuristic::Heuristic, state::player::SealedPacks};
    let owner = PlayerId(0);
    let setup = GameSetup::from(vec![
        PlayerConfig::new("a", BTreeMap::from([("Booster Tutor".into(), 40)])),
        PlayerConfig::new("b", BTreeMap::from([("Island".into(), 40)])),
    ])
    .with_sealed_packs(SealedPacks::Packs {
        seats: [
            vec![
                vec!["Opt".into(), "Swamp".into()],
                vec!["Dark Ritual".into()],
            ],
            vec![],
        ],
    });
    let mut game = Game::new(setup, 161, false);
    game.keep_opening_hands();
    while !game.can_cast_sorceries(owner) {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    let spell = hand_card(&mut game, owner, "Booster Tutor");
    game.announce_spell_on_stack(owner, spell, Default::default())
        .unwrap();
    game.resolve_top_of_stack().unwrap();
    game.publish_action_space(game.suspended_decision_action_space().unwrap());
    assert_eq!(game.decision_context(owner).unwrap().stage, "sealed_pack");
    for viewer in [owner, PlayerId(1)] {
        let obs = Observation::for_player(&game, viewer);
        let mut names = obs
            .agent_sideboard
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>();
        names.sort();
        assert_eq!(names, ["Opt", "Swamp"]);
        let view = game.try_decision_view(viewer).unwrap();
        assert_eq!(view.board.agent_sideboard, obs.agent_sideboard);
        let text = game
            .pending_lines(&game.view(viewer).unwrap())
            .unwrap()
            .join(" ");
        assert!(
            text.contains("Opt") && text.contains("Swamp") && !text.contains("Dark Ritual"),
            "{viewer:?} {text}"
        );
        if viewer == owner {
            let index = Heuristic::default().select_action(&view, None).unwrap();
            let swamp = obs
                .agent_sideboard
                .iter()
                .find(|c| c.name == "Swamp")
                .unwrap();
            assert_eq!(
                obs.action_space.actions[index].focus.first(),
                Some(&swamp.candidate_id)
            );
        }
        for frames in [false, true] {
            let input = project_for_player(&game, viewer, 64, frames)
                .unwrap()
                .admit()
                .unwrap();
            for name in ["Opt", "Swamp", "Dark Ritual"] {
                let id = default_content_pack().definition_id(name).unwrap().0;
                let mut count = 0;
                for node in &input.nodes {
                    if let NodeData::Object(row) = &node.data {
                        if node.definition == Some(id) {
                            assert_eq!(row.zone, 0);
                            if frames {
                                assert_eq!(row.frame.as_ref().unwrap().outside, 1);
                            }
                            count += 1;
                        }
                    }
                }
                assert_eq!(
                    count,
                    usize::from(name != "Dark Ritual"),
                    "{viewer:?} {name}"
                );
            }
        }
    }
}

#[test]
fn esper_sentinel_projects_and_replays_the_bound_payment() {
    use crate::{
        agent::env::Env,
        state::{ability::PaymentCost, effect::Modification},
    };
    let [caster, controller] = [PlayerId(0), PlayerId(1)];
    for amount in [0, 3] {
        let mut game = priority_fixture(&["Esper Sentinel", "Swiftfoot Boots"]);
        let sentinel = game
            .scenario_force_battlefield(controller, "Esper Sentinel", true)
            .unwrap();
        game.apply_continuous(
            None,
            controller,
            [game.affected_permanent(sentinel).unwrap()],
            Modification::ModifyPt {
                power: i32::from(amount) - 1,
                toughness: 0,
            },
            EffectDuration::EndOfTurn,
        );
        hand_card(&mut game, caster, "Swiftfoot Boots");
        game.state
            .mana_pool_mut(caster)
            .add(&Mana::parse(if amount == 0 { "2" } else { "5" }), None);
        game.scenario_refresh_priority().unwrap();
        step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
        step_offer(&mut game, pass_priority);
        step_offer(&mut game, pass_priority);

        let mut cost =
            program(&[PaymentCost::Mana(ManaCost::default().with_generic(amount))]).unwrap();
        cost.insert(0, AskTerm::MayPay.word());
        assert_eq!(game.action_space().unwrap().player, Some(caster));
        check_views(&game, |input| {
            if input.viewer == caster {
                assert_eq!(offers(input).count(), 2);
                assert_eq!(ask_text(input), cost);
            } else {
                assert!(ask_text(input).is_empty());
            }
        });
        let mut env = Env::new(161, false, false);
        env.game = Some(game.clone());
        let snapshot = env.snapshot().unwrap();
        for pay in [true, false] {
            let mut branch = game.clone();
            let mut cold = snapshot.restore(Default::default()).unwrap();
            let replay = cold.fixture_game_mut();
            for frames in [false, true] {
                assert_eq!(
                    admitted_input(replay, frames),
                    admitted_input(&branch, frames)
                );
            }
            replay_choice(&mut branch, replay, |action| {
                matches!(
                    (pay, action),
                    (true, Action::PayCost { .. }) | (false, Action::Decline { .. })
                )
            });
            assert_eq!(
                branch.state_digest_over(default_content_pack()),
                cold.state_digest().unwrap()
            );
        }
    }
}

#[test]
fn variable_kicker_requires_a_payable_positive_x_and_quotes_the_open_pip() {
    use crate::state::stack_object::StackObject;
    let player = PlayerId(0);
    let mut base = priority_fixture(&["Thieving Skydiver"]);
    let card = hand_card(&mut base, player, "Thieving Skydiver");
    let cast = |mana| {
        let mut game = base.clone();
        game.state.players[0]
            .mana_pool
            .add(&Mana::parse(mana), None);
        game.scenario_refresh_priority().unwrap();
        step_offer(
            &mut game,
            |a| matches!(a, Action::CastSpell { object, .. } if *object == card),
        );
        game
    };
    let check = |game: &Game, x: u8| {
        let Some(StackObject::Spell(spell)) = game.state.stack_objects.last() else {
            panic!()
        };
        assert_eq!(spell.spent.mana().len(), 2 + usize::from(x));
        assert_eq!(spell.announced_costs.was_kicked(), x != 0);
        let view = Observation::for_player(game, PlayerId(1));
        let item = &view.stack_objects[0];
        let seen = item.spell.as_ref().unwrap();
        assert_eq!(seen.has_announced_x, x != 0);
        assert_eq!(seen.effective_mana_value, 2);
        assert_eq!(item.x, i32::from(x));
        for frames in [false, true] {
            let input = admitted_input(game, frames);
            let stack = input.nodes.iter().find_map(|node| match &node.data {
                NodeData::Object(o) if o.zone == ZoneType::Stack as i32 + 1 => {
                    Some((o.x, o.kicked))
                }
                _ => None,
            });
            assert_eq!(stack, Some((i32::from(x), i32::from(x != 0))));
        }
    };
    check(&cast("1U"), 0);
    let mut game = cast("4U");
    for frames in [false, true] {
        let input = admitted_input(&game, frames);
        assert_eq!(
            offers(&input)
                .map(|edge| edge
                    .literal
                    .windows(2)
                    .any(|w| w[0] == field("x") && w[1].1 == 1))
                .collect::<Vec<_>>(),
            [true, false]
        );
    }
    let mut declined = game.clone();
    step_offer(&mut declined, |a| matches!(a, Action::Decline { .. }));
    check(&declined, 0);
    step_offer(&mut game, |a| matches!(a, Action::PayCost { .. }));
    assert_eq!(
        game.action_space()
            .unwrap()
            .actions
            .iter()
            .map(|a| match a {
                Action::ChooseMode { mode, .. } => *mode,
                _ => panic!(),
            })
            .collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert!(game.announce_x_action(player, 0).is_err());
    step_offer(&mut game, |a| {
        matches!(a, Action::ChooseMode { mode: 2, .. })
    });
    check(&game, 2);
}

#[test]
fn variable_kicker_keeps_zero_distinct_from_no_announcement() {
    use crate::state::{ability::PaymentCost, card::AdditionalCost};
    let mut game = priority_fixture(&["Gray Ogre"]);
    let player = PlayerId(0);
    let card = hand_card(&mut game, player, "Gray Ogre");
    game.state[card]
        .additional_costs
        .push(AdditionalCost::Kicker(PaymentCost::Mana(ManaCost::parse(
            "{X}",
        ))));
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse("2R"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == card),
    );
    step_offer(&mut game, |a| matches!(a, Action::PayCost { .. }));
    step_offer(&mut game, |a| {
        matches!(a, Action::ChooseMode { mode: 0, .. })
    });
    let view = Observation::public(&game);
    assert!(
        view.stack_objects[0]
            .spell
            .as_ref()
            .unwrap()
            .has_announced_x
    );
    assert_eq!(view.stack_objects[0].x, 0);
}

#[test]
fn announced_x_survives_cold_replay_in_both_policy_layouts() {
    use crate::{
        agent::env::{Env, GameSnapshot, RestoreOptions},
        decision::Command,
        flow::state_edit::{CardDestination, GameStateEdit},
    };

    fn slot(env: &Env, matches: impl Fn(&Action) -> bool) -> Option<usize> {
        env.game
            .as_ref()?
            .action_space()?
            .actions
            .iter()
            .position(matches)
    }

    for (seed, spell, land, x, kicked) in [
        (601, "Thieving Skydiver", "Island", 2, true),
        (702, "Jacked Rabbit", "Plains", 5, false),
    ] {
        for payment in [ManaPayment::Auto, ManaPayment::Manual] {
            let deck = BTreeMap::from([(land.to_owned(), 36), (spell.to_owned(), 4)]);
            let mut setup = GameSetup::from(vec![
                PlayerConfig::new("caster", deck.clone()),
                PlayerConfig::new("opponent", deck),
            ]);
            setup.mana_payment = [payment; 2];
            let mut env = Env::new(seed, false, false);
            env.reset(setup).unwrap();
            env.step(0).unwrap();
            env.step(0).unwrap();
            let mut edits = vec![
                GameStateEdit::ClearHand { player: 0 },
                GameStateEdit::MoveCard {
                    player: 0,
                    name: spell.into(),
                    zone: None,
                    to: CardDestination::Hand,
                },
            ];
            edits.extend((0..x + 2).map(|_| GameStateEdit::MoveToBattlefield {
                player: 0,
                name: land.into(),
                zone: None,
                controller: None,
                ready: true,
                tapped: false,
                attached_to: None,
            }));
            env.edit_game_state(edits).unwrap();
            for _ in 0..10 {
                if let Some(cast) = slot(&env, |a| matches!(a, Action::CastSpell { .. })) {
                    env.step(cast as i64).unwrap();
                    break;
                }
                let pass = slot(&env, pass_priority).unwrap();
                env.step(pass as i64).unwrap();
            }
            if kicked {
                let pay = slot(&env, |a| matches!(a, Action::PayCost { .. })).unwrap();
                env.step(pay as i64).unwrap();
            }
            let choice = slot(
                &env,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == x),
            )
            .unwrap();
            let frame = env.semantic_decision_frame().unwrap();
            let command = Command {
                command_id: "announce-x".into(),
                expected_revision: frame.revision,
                offer_id: frame.offers[choice].id.0,
                object_preconditions: vec![],
            };
            let json = env.snapshot().unwrap().to_replay_json().unwrap();
            let mut restored = GameSnapshot::from_replay_json(&json)
                .unwrap()
                .restore(RestoreOptions::default())
                .unwrap();
            for frames in [false, true] {
                assert_eq!(
                    env.policy_input(64, frames).unwrap(),
                    restored.policy_input(64, frames).unwrap()
                );
            }
            for branch in [&mut env, &mut restored] {
                branch.execute_semantic_command(&command).unwrap();
                for _ in 0..x + 2 {
                    let Some(tap) = slot(branch, |a| matches!(a, Action::TapForMana { .. })) else {
                        break;
                    };
                    branch.step(tap as i64).unwrap();
                }
            }
            assert_eq!(
                env.state_digest().unwrap(),
                restored.state_digest().unwrap()
            );
            for frames in [false, true] {
                let input = env.policy_input(64, frames).unwrap();
                assert_eq!(input, restored.policy_input(64, frames).unwrap());
                assert!(input.nodes.iter().any(|n| matches!(&n.data, NodeData::Object(o)
                    if o.zone == ZoneType::Stack as i32 + 1 && o.x == x as i32 && o.kicked == i32::from(kicked))));
            }
        }
    }
}

#[test]
fn splice_must_fit_beside_the_announced_kicker() {
    use crate::state::{ability::PaymentCost, card::AdditionalCost};

    let player = PlayerId(0);
    let names = ["Otherworldly Journey", "Through the Breach", "Gray Ogre"];
    let mut game = priority_fixture(&names);
    let journey = hand_card(&mut game, player, names[0]);
    let breach = hand_card(&mut game, player, names[1]);
    game.scenario_force_battlefield(player, names[2], true)
        .unwrap();
    game.state[journey]
        .additional_costs
        .push(AdditionalCost::Kicker(PaymentCost::Mana(ManaCost::parse(
            "{X}",
        ))));
    // Journey costs {1}{W} and Breach splices for {2}{R}{R}.
    *game.state.mana_pool_mut(player) = Mana::parse("4WRR").into();
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == journey),
    );
    step_offer(&mut game, |a| matches!(a, Action::PayCost { .. }));
    for x in [1, 2] {
        let mut branch = game.clone();
        step_offer(
            &mut branch,
            |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == x),
        );
        let offered = branch
            .action_space()
            .unwrap()
            .actions
            .iter()
            .any(|a| matches!(a, Action::SelectCard { object, .. } if *object == breach));
        assert_eq!(offered, x == 1);
    }
}

fn okoye_at_declaration() -> (crate::agent::env::Env, PermanentId) {
    use crate::{
        agent::env::Env,
        flow::state_edit::{CardDestination, GameStateEdit},
        state::game_object::Target,
    };
    const OKOYE: &str = "Okoye, Mighty and Adored";
    let deck = BTreeMap::from([
        ("Plains".into(), 30),
        ("Forest".into(), 10),
        (OKOYE.into(), 2),
        ("Gray Ogre".into(), 2),
    ]);
    let mut setup = GameSetup::from(vec![
        PlayerConfig::new("monarch", deck.clone()),
        PlayerConfig::new("challenger", deck),
    ]);
    setup.mana_payment = [ManaPayment::Auto; 2];
    let mut env = Env::new(161, false, false);
    env.reset(setup).unwrap();
    env.step(0).unwrap();
    env.step(0).unwrap();
    // The first Okoye enters normally to establish the crown. The second
    // already occupies the battlefield and watches an Ogre on the next turn.
    let permanent = |player, name: &str| GameStateEdit::MoveToBattlefield {
        player,
        name: name.into(),
        zone: None,
        controller: None,
        ready: true,
        tapped: false,
        attached_to: None,
    };
    env.edit_game_state(vec![
        GameStateEdit::ClearHand { player: 0 },
        GameStateEdit::MoveCard {
            player: 0,
            name: OKOYE.into(),
            zone: None,
            to: CardDestination::Hand,
        },
        permanent(0, "Plains"),
        permanent(0, "Plains"),
        permanent(0, "Plains"),
        permanent(0, "Forest"),
        permanent(1, OKOYE),
        permanent(1, "Gray Ogre"),
    ])
    .unwrap();
    let game = env.game.as_ref().unwrap();
    let ogre = game
        .battlefield_permanents(PlayerId(1))
        .into_iter()
        .find(|&id| game.state[game.permanent_object(id).unwrap()].name == "Gray Ogre")
        .unwrap();
    for _ in 0..80 {
        let game = env.game.as_ref().unwrap();
        if game.active_player() == PlayerId(1) && !game.state.delayed_triggers.is_empty() {
            break;
        }
        let actions = &game.action_space().unwrap().actions;
        let slot = actions
            .iter()
            .position(|a| match a {
                Action::CastSpell { .. } => game.active_player() == PlayerId(0),
                Action::ChooseTarget {
                    target: Target::Permanent(id),
                    ..
                } => *id == ogre,
                Action::DeclareAttacker { attack: None, .. } | Action::ChooseTrigger { .. } => true,
                _ => pass_priority(a),
            })
            .unwrap_or_else(|| panic!("{actions:?}"));
        env.step(slot as i64).unwrap();
    }
    let game = env.game.as_ref().unwrap();
    assert_eq!(game.state.monarch, Some(PlayerId(0)));
    assert_eq!(game.state.delayed_triggers[0].controller, PlayerId(1));
    (env, ogre)
}

#[test]
fn okoye_replays_the_remembered_monarch_attack_in_both_layouts() {
    use crate::agent::env::GameSnapshot;

    let (mut env, ogre) = okoye_at_declaration();
    let game = env.game.as_ref().unwrap();
    let watcher = &game.state.delayed_triggers[0];
    let predicate = program(&watcher.event.as_delayed_event().unwrap()).unwrap();
    let definition = default_content_pack().definition_id("Gray Ogre").unwrap();
    check_views(game, |input| {
        let edge = answers(input, "remembered").next().unwrap();
        assert_eq!(input.nodes[edge.target].definition, Some(definition.0));
        assert!(input.nodes[edge.source].programs.contains(&predicate));
        assert!(!zone_definitions(input, ZoneType::Hand).is_empty());
        for node in &input.nodes {
            if let NodeData::Object(card) = &node.data {
                if card.zone == ZoneType::Hand as i32 + 1 && node.definition.is_some() {
                    assert_eq!(card.viewer_owns, 1);
                }
            }
        }
    });
    let json = env.snapshot().unwrap().to_replay_json().unwrap();
    let mut restored = GameSnapshot::from_replay_json(&json)
        .unwrap()
        .restore(Default::default())
        .unwrap();
    let game = env.fixture_game_mut();
    let replay = restored.fixture_game_mut();
    for _ in 0..10 {
        if !game.state.stack_objects.is_empty() {
            break;
        }
        replay_choice(game, replay, |a| match a {
            Action::DeclareAttacker {
                permanent, attack, ..
            } => (*permanent == ogre) == attack.is_some(),
            _ => pass_priority(a),
        });
    }
    assert_eq!(game.state.stack_objects.len(), 1);
    check_views(game, |input| {
        let link = answers(input, "context").next().unwrap();
        assert!(
            matches!(&input.nodes[link.source].data, NodeData::Effect(data) if data.stack_depth == 1)
        );
        assert_eq!(input.nodes[link.target].definition, Some(definition.0));
    });
    for frames in [false, true] {
        assert_eq!(admitted_input(game, frames), admitted_input(replay, frames));
    }
    replay_resolution(game, replay);
    for keyword in [Keyword::DoubleStrike, Keyword::Trample] {
        assert!(game.characteristics(ogre).keywords.has(keyword));
    }
}

#[test]
fn okoye_watcher_controlled_by_the_defender_excludes_a_battle() {
    use crate::state::{card::CardType, game_object::AttackTarget};

    let (mut env, ogre) = okoye_at_declaration();
    let game = env.fixture_game_mut();
    let active = game.active_player();
    let defender = game.next_player(active);
    let permanent = game
        .scenario_force_battlefield(active, "Forest", true)
        .unwrap();
    let battle = game.permanent_object(permanent).unwrap();
    // Duel offers don't yet include battles. Supply the declaration directly
    // with the defending monarch controlling the delayed ability.
    game.state[battle].types = CardTypes::new([CardType::Battle]);
    game.state.delayed_triggers_mut()[0].controller = defender;
    for attacks_battle in [true, false] {
        let mut line = game.clone();
        line.emit(GameEvent::AttackersDeclared {
            player: active,
            attackers: vec![ogre],
            permanent_defenders: attacks_battle
                .then(|| Box::new(vec![(ogre, AttackTarget::Permanent(battle))])),
            total_power: 3,
            earlier_max_power: 0,
        });
        line.process_game_events();
        assert_eq!(
            line.state.pending_triggers.len(),
            usize::from(!attacks_battle)
        );
    }
}

#[test]
fn raffine_connive_replays_between_discard_choices() {
    use crate::agent::{
        action::ActionSpaceKind,
        env::{Env, GameSnapshot, RestoreOptions},
    };
    use crate::flow::state_edit::GameStateEdit;

    let attackers = ["Raffine, Scheming Seer", "Gray Ogre"];
    let deck = BTreeMap::from([
        (attackers[0].to_owned(), 4),
        (attackers[1].to_owned(), 4),
        ("Island".to_owned(), 32),
    ]);
    for seed in [213, 214, 215] {
        for payment in [ManaPayment::Auto, ManaPayment::Manual] {
            let mut setup = GameSetup::from(vec![
                PlayerConfig::new("attacker", deck.clone()),
                PlayerConfig::new("defender", deck.clone()),
            ]);
            setup.mana_payment = [payment; 2];
            let mut env = Env::new(seed, false, false);
            env.reset(setup).unwrap();
            env.step(0).unwrap();
            env.step(0).unwrap();
            env.edit_game_state(
                attackers
                    .map(|name| GameStateEdit::MoveToBattlefield {
                        player: 0,
                        name: name.into(),
                        zone: None,
                        controller: None,
                        ready: true,
                        tapped: false,
                        attached_to: None,
                    })
                    .to_vec(),
            )
            .unwrap();
            for _ in 0..32 {
                let space = env.game.as_ref().unwrap().action_space().unwrap();
                if space.kind == ActionSpaceKind::Discard {
                    break;
                }
                let choice = space
                    .actions
                    .iter()
                    .position(|a| {
                        pass_priority(a)
                            || matches!(
                                a,
                                Action::DeclareAttacker {
                                    attack: Some(_),
                                    ..
                                } | Action::ChooseTarget { .. }
                            )
                    })
                    .unwrap_or(0);
                env.step(choice as i64).unwrap();
            }
            assert_eq!(env.action_space_kind(), Some(ActionSpaceKind::Discard));
            env.step(0).unwrap();
            assert_eq!(env.action_space_kind(), Some(ActionSpaceKind::Discard));
            let json = env.snapshot().unwrap().to_replay_json().unwrap();
            let mut restored = GameSnapshot::from_replay_json(&json)
                .unwrap()
                .restore(RestoreOptions::default())
                .unwrap();
            for frames in [false, true] {
                assert_eq!(
                    env.policy_input(64, frames).unwrap(),
                    restored.policy_input(64, frames).unwrap()
                );
            }
            env.step(0).unwrap();
            restored.step(0).unwrap();
            assert_ne!(env.action_space_kind(), Some(ActionSpaceKind::Discard));
            assert_eq!(
                env.state_digest().unwrap(),
                restored.state_digest().unwrap()
            );
        }
    }
}

#[test]
fn soul_scar_mage_replays_both_damage_orders_in_both_layouts() {
    let (caster, opponent) = (PlayerId(0), PlayerId(1));
    let mut game = priority_fixture(&[
        "Mountain",
        "Lightning Bolt",
        "Soul-Scar Mage",
        "Twinflame Tyrant",
        "Wall of Stone",
    ]);
    for name in ["Mountain", "Soul-Scar Mage", "Twinflame Tyrant"] {
        game.scenario_force_battlefield(caster, name, true).unwrap();
    }
    let wall = game
        .scenario_force_battlefield(opponent, "Wall of Stone", true)
        .unwrap();
    let bolt = hand_card(&mut game, caster, "Lightning Bolt");
    game.scenario_refresh_priority().unwrap();
    let mut replay = game.clone();
    replay_choice(
        &mut game,
        &mut replay,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == bolt),
    );
    replay_choice(
        &mut game,
        &mut replay,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == wall),
    );
    replay_resolution(&mut game, &mut replay); // prowess
    replay_resolution(&mut game, &mut replay); // Bolt
    let space = game.action_space().unwrap();
    assert_eq!(space.player, Some(opponent));
    assert_eq!(space.actions.len(), 2);
    check_views(&game, |view| {
        assert_eq!(
            offers(view).count(),
            if view.viewer == opponent { 2 } else { 0 }
        );
    });
    let pack = default_content_pack();
    let definition = pack.definition_id("Wall of Stone").unwrap();
    for (first, count) in [("Soul-Scar Mage", 3), ("Twinflame Tyrant", 6)] {
        let slot = space
            .actions
            .iter()
            .position(|a| game.action_description(a).unwrap().starts_with(first))
            .unwrap();
        let (mut branch, mut replay) = (game.clone(), replay.clone());
        replay_choice(
            &mut branch,
            &mut replay,
            |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == slot),
        );
        assert_eq!(
            branch.state_digest_over(pack),
            replay.state_digest_over(pack)
        );
        let counters = program(&(CounterKind::MinusOneMinusOne, count)).unwrap();
        check_views(&branch, |view| {
            assert!(view
                .nodes
                .iter()
                .any(|node| node.definition == Some(definition.0)
                    && node.programs.contains(&counters)));
        });
    }
}

#[test]
fn phyrexian_revoker_publishes_the_nonland_choice_in_both_layouts() {
    use crate::{cards::names::NameOption, flow::decision::Decision, state::card::NameFilter};
    let me = PlayerId(0);
    let name = "Phyrexian Revoker";
    let pack = default_content_pack();
    let id = pack.definition_id(name).unwrap();
    let printed = definition_tokens_unchecked(pack.definition(id).unwrap(), pack).unwrap();
    assert!(printed.contains(&field("any_zone")));
    assert!(printed.contains(&variant("Restriction::CantActivateAbilities")));

    let mut game = priority_fixture(&[name]);
    let card = hand_card(&mut game, me, name);
    *game.state.mana_pool_mut(me) = Mana::parse("2").into();
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell {object,..} if *object == card),
    );
    for _ in 0..2 {
        step_offer(&mut game, pass_priority);
    }

    let chosen = loop {
        let Decision::NameCard { names, scope, .. } =
            &game.state.suspended_decision.as_ref().unwrap().decision
        else {
            panic!("expected entry choice")
        };
        assert_eq!(scope.filter, NameFilter::Nonland);
        if *scope == names.scope(NameFilter::Nonland) {
            let mut pending = vec![*scope];
            while let Some(group) = pending.pop() {
                for index in 0..group.option_count() {
                    match names.option(group, index).unwrap() {
                        NameOption::Group(child) => pending.push(child),
                        NameOption::Name(row) => assert!(!matches!(
                            names.get(row).unwrap().name.as_str(),
                            "Island" | "Plains" | "Forest" | "Ballistic Boulder"
                        )),
                    }
                }
            }
        }
        for frames in [false, true] {
            let input = admitted_input(&game, frames);
            assert_eq!(offers(&input).count(), scope.option_count());
        }
        let choice = match names.option(*scope, 0).unwrap() {
            NameOption::Group(_) => None,
            NameOption::Name(row) => Some(replacements::name_word(
                &names.get(row).unwrap().name,
                names,
            )),
        };
        game.step(0).unwrap();
        if let Some(word) = choice {
            break word;
        }
    };
    for viewer in [me, PlayerId(1)] {
        for frames in [false, true] {
            let input = project_for_player(&game, viewer, 64, frames)
                .unwrap()
                .admit()
                .unwrap();
            assert!(input.nodes.iter().any(|node| node.definition == Some(id.0)
                && node
                    .programs
                    .iter()
                    .any(|program| program.contains(&chosen))));
        }
    }
}

#[test]
fn march_count_prices_and_private_reservations_replay_in_offer_order() {
    use crate::agent::decision_surface::{AtomicCommand, DecisionSubmission};
    use crate::agent::env::Env;
    let reject = |game: &mut Game, action: Action| {
        let before = game.state_digest_over(default_content_pack());
        let surface = game.decision_surface().unwrap();
        let AtomicCommand::SearchAction { binding, .. } = surface
            .decode(&DecisionSubmission {
                offer_id: surface.projection().offers[0].id,
            })
            .unwrap();
        assert!(game
            .apply_atomic_command(&AtomicCommand::SearchAction { binding, action })
            .is_err());
        assert_eq!(game.state_digest_over(default_content_pack()), before);
    };
    let caster = PlayerId(0);
    let other = PlayerId(1);
    let name = "March of Wretched Sorrow";
    let mut game = priority_fixture(&[name, "Dark Ritual", "Duress", "Gray Ogre", "Opt"]);
    let target = hand_card(&mut game, other, "Gray Ogre");
    game.move_object(target, ZoneType::Battlefield);
    let spell = hand_card(&mut game, caster, name);
    let cards = ["Dark Ritual", "Duress"].map(|name| hand_card(&mut game, caster, name));
    let wrong = hand_card(&mut game, caster, "Opt");
    game.state
        .mana_pool_mut(caster)
        .add(&Mana::parse("3B"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == spell),
    );
    step_offer(&mut game, |a| {
        matches!(a, Action::ChooseMode { mode: 3, .. })
    });
    check_views(&game, |input| {
        if input.viewer == caster {
            assert_eq!(
                offers(input).map(offer_mana_value).collect::<Vec<_>>(),
                [Some(4), Some(2), Some(1)]
            );
        } else {
            assert!(zone_definitions(input, ZoneType::Hand).is_empty());
        }
    });
    reject(
        &mut game,
        Action::ChooseMode {
            player: caster,
            mode: 3,
        },
    );
    let mut env = Env::new(161, false, false);
    env.game = Some(game.clone());
    let mut cold = env.snapshot().unwrap().restore(Default::default()).unwrap();
    let replay = cold.fixture_game_mut();
    replay_choice(&mut game, replay, |a| {
        matches!(a, Action::ChooseMode { mode: 2, .. })
    });
    replay_choice(&mut game, replay, |a| {
        matches!(a, Action::ChooseTarget { .. })
    });
    let cursor = game.state.events.len();
    for (i, card) in cards.into_iter().enumerate() {
        check_views(&game, |input| {
            if input.viewer == caster {
                assert!(ask_text(input).contains(&AskTerm::ExileFromHand.word()));
                assert_eq!(offers(input).count(), 2 - i);
                for edge in offers(input) {
                    let Action::SelectCard { object, .. } =
                        game.action_space().unwrap().actions[edge.offered.unwrap()]
                    else {
                        panic!("expected a hand payment")
                    };
                    assert!(cards[i..].contains(&object));
                    assert_eq!(
                        input.nodes[edge.target].definition,
                        Some(game.state[object].definition_id.0)
                    );
                }
            } else {
                assert!(zone_definitions(input, ZoneType::Hand).is_empty());
                assert!(zone_definitions(input, ZoneType::Exile).is_empty());
            }
        });
        for object in [spell, wrong].into_iter().chain(cards[..i].iter().copied()) {
            reject(
                &mut game,
                Action::SelectCard {
                    player: caster,
                    object,
                },
            );
        }
        assert_eq!(game.state.events.len(), cursor);
        let context = game.decision_context(other).unwrap();
        assert!(context.pending.is_empty());
        assert!(context.instruction.starts_with("Waiting for Seat 1"));
        let waiting = Observation::for_player(&game, other);
        for reserved in cards {
            assert!(!waiting
                .opponent_cards
                .iter()
                .any(|c| c.id == game.state[reserved].id.0 as i32));
        }
        replay_choice(
            &mut game,
            replay,
            |a| matches!(a, Action::SelectCard {object, ..} if *object == card),
        );
    }
    assert_eq!(
        game.state_digest_over(default_content_pack()),
        cold.state_digest().unwrap()
    );
    check_views(&game, |input| {
        assert_eq!(zone_definitions(input, ZoneType::Exile).len(), 2)
    });
}

#[test]
fn march_free_cast_at_zero_can_exile_to_pay_thalias_tax() {
    use crate::{
        flow::decision::Frame,
        state::{
            ability::{CastFrom, CastWindow},
            stack_object::StackObject,
        },
    };
    let player = PlayerId(0);
    let name = "March of Wretched Sorrow";
    let mut game = priority_fixture(&[name, "Dark Ritual", "Thalia, Guardian of Thraben"]);
    game.scenario_force_battlefield(PlayerId(1), "Thalia, Guardian of Thraben", true)
        .unwrap();
    let march = hand_card(&mut game, player, name);
    let ritual = hand_card(&mut game, player, "Dark Ritual");
    let mut frame = Frame::new(
        player,
        vec![Effect::MayCast(Box::new(
            CastWindow::new(CastFrom::Objects(ObjectSelector::Selected)).free(),
        ))],
    );
    frame
        .scope_mut()
        .selected
        .push(game.move_object(march, ZoneType::Exile));
    game.run_execution(frame).unwrap();
    game.publish_action_space(game.suspended_decision_action_space().unwrap());
    step_offer(&mut game, |a| matches!(a, Action::SelectCard { .. }));
    step_offer(&mut game, |a| matches!(a, Action::ChooseTarget { .. }));
    step_offer(
        &mut game,
        |a| matches!(a, Action::SelectCard {object, ..} if *object == ritual),
    );
    let Some(StackObject::Spell(spell)) = game.state.stack_objects.last() else {
        panic!("expected March on stack")
    };
    assert!(spell.spent.mana().is_empty());
    assert_eq!(
        Observation::for_player(&game, player).stack_objects[0].effective_mana_value(),
        Some(1)
    );
}

#[test]
fn graveyard_order_ranks_are_public_only_when_order_can_matter() {
    for (mode, closed_rule, extra, ranked) in [
        (DecklistMode::Open, false, "Forest", false),
        (DecklistMode::Open, false, "Shallow Grave", true),
        (DecklistMode::Closed, false, "Forest", false),
        (DecklistMode::Closed, false, "Shallow Grave", false),
        (DecklistMode::Closed, true, "Forest", true),
        (DecklistMode::Closed, true, "Shallow Grave", true),
    ] {
        let mut deck = BTreeMap::from([("Island".to_owned(), 40)]);
        for name in ["Gray Ogre", "Llanowar Elves", extra] {
            *deck.entry(name.to_owned()).or_default() += 1;
        }
        let mut setup = GameSetup::from(vec![
            PlayerConfig::new("active", deck.clone()),
            PlayerConfig::new("opponent", deck),
        ]);
        setup.decklists = mode;
        setup.closed_graveyard_order = closed_rule;
        setup.mana_payment = [ManaPayment::Auto; 2];
        let mut game = Game::new(setup, 161, false);
        game.keep_opening_hands();
        while !game.can_cast_sorceries(PlayerId(0)) {
            step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
        }
        game.scenario_clear_hand(PlayerId(0));
        game.scenario_clear_hand(PlayerId(1));
        let definitions = ["Gray Ogre", "Llanowar Elves"].map(|name| {
            let id = hand_card(&mut game, PlayerId(1), name);
            let card = game.move_object(id, ZoneType::Graveyard);
            game.state[card].definition_id
        });
        game.publish_action_space(game.priority_action_space(PlayerId(0)));
        let expected = if ranked { [2, 1] } else { [0, 0] };
        let public = Observation::public(&game);
        let depths = ["Gray Ogre", "Llanowar Elves"].map(|name| {
            public
                .opponent_cards
                .iter()
                .find(|card| card.name == name)
                .unwrap()
                .graveyard_rank
        });
        assert_eq!(depths, expected);
        for frames in [false, true] {
            let input = admitted_input(&game, frames);
            let ranks = definitions.map(|definition| {
                input
                    .nodes
                    .iter()
                    .find_map(|node| match &node.data {
                        NodeData::Object(row)
                            if node.definition == Some(definition.0)
                                && row.zone == ZoneType::Graveyard as i32 + 1 =>
                        {
                            Some(row.rank)
                        }
                        _ => None,
                    })
                    .unwrap()
            });
            assert_eq!(ranks, expected);
        }
    }
}

#[test]
fn chthonian_nightmare_projects_choices_only_to_the_activator() {
    let player = PlayerId(0);
    for mode in [ManaPayment::Auto, ManaPayment::Manual] {
        let mut game = priority_fixture(&[
            "Chthonian Nightmare",
            "Bear Cub",
            "Gray Ogre",
            "Savannah Lions",
            "Vampire Nighthawk",
        ]);
        game.mana_payment[0] = mode;
        let source = game
            .scenario_force_battlefield(player, "Chthonian Nightmare", true)
            .unwrap();
        for name in ["Gray Ogre", "Savannah Lions", "Vampire Nighthawk"] {
            let object = hand_card(&mut game, player, name);
            game.move_object(object, ZoneType::Graveyard);
        }
        game.state
            .change_player_counters(player, CounterKind::Energy, 4);
        game.scenario_force_battlefield(player, "Bear Cub", true)
            .unwrap();
        game.scenario_refresh_priority().unwrap();
        step_offer(
            &mut game,
            |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == source),
        );
        let check = |game: &Game, count| {
            for frames in [false, true] {
                let input = admitted_input(game, frames);
                assert_eq!(input.viewer, player);
                assert_eq!(offers(&input).count(), count);
                let waiting = project_for_player(game, PlayerId(1), usize::MAX, frames)
                    .unwrap()
                    .admit()
                    .unwrap();
                assert_eq!(offers(&waiting).count(), 0);
            }
        };
        check(&game, 2);
        step_offer(&mut game, |a| {
            matches!(a, Action::ChooseMode { mode: 3, .. })
        });
        check(&game, 2);
        step_offer(&mut game, |a| matches!(a, Action::ChooseTarget { .. }));
        check(&game, 1);
        let invalid = Action::SelectCard {
            player,
            object: game.permanent_object(source).unwrap(),
        };
        assert!(game.execute_action(&invalid).is_err());
        assert_eq!(game.state.players[0].counters.get(CounterKind::Energy), 4);
        step_offer(&mut game, |a| matches!(a, Action::SelectCard { .. }));
        assert_eq!(game.state.players[0].counters.get(CounterKind::Energy), 1);
    }
}

#[test]
fn additional_count_prices_follow_x_and_replay_from_cold() {
    use crate::{
        agent::env::Env,
        state::{ability::PaymentCost, card::AdditionalCost, mana::ManaCost},
    };
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Gray Ogre"]);
    let spell = hand_card(&mut game, player, "Gray Ogre");
    game.state[spell].mana_cost = Some(ManaCost::parse("{X}{R}"));
    game.state[spell].additional_costs = vec![AdditionalCost::Multikicker(PaymentCost::Mana(
        ManaCost::parse("{2}"),
    ))];
    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("5R"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell {object, ..} if *object == spell),
    );
    assert!(game.announces_x());
    step_offer(&mut game, |a| {
        matches!(a, Action::ChooseMode { mode: 1, .. })
    });
    assert!(!game.announces_x());
    check_views(&game, |input| {
        if input.viewer == player {
            assert_eq!(
                offers(input).map(offer_mana_value).collect::<Vec<_>>(),
                [Some(2), Some(4), Some(6)]
            );
        }
    });
    let mut env = Env::new(161, false, false);
    env.game = Some(game.clone());
    let mut cold = env.snapshot().unwrap().restore(Default::default()).unwrap();
    replay_choice(&mut game, cold.fixture_game_mut(), |a| {
        matches!(a, Action::ChooseMode { mode: 2, .. })
    });
    if game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .any(|a| matches!(a, Action::PayCost { .. }))
    {
        step_offer(&mut game, |a| matches!(a, Action::PayCost { .. }));
    }
    check_views(&game, |input| {
        let json = Observation::for_player(&game, input.viewer).to_json();
        let view: Observation = serde_json::from_str(&json).unwrap();
        let item = &view.stack_objects[0];
        assert_eq!(item.x, 1);
        assert!(item.kicked);
        assert_eq!(item.additional_cost_count, 2);
        let paid = program(&(crate::state::ability::EffectValue::TimesKicked, 2u8)).unwrap();
        assert!(input.nodes.iter().any(|node| node.programs.contains(&paid)));
    });
}

#[test]
fn additional_count_legacy_replicate_replays_from_cold() {
    use crate::agent::env::Env;
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Shattering Spree", "Sol Ring"]);
    let artifact = hand_card(&mut game, player, "Sol Ring");
    game.move_object(artifact, ZoneType::Battlefield);
    let spell = hand_card(&mut game, player, "Shattering Spree");
    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("RRR"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell {object, ..} if *object == spell),
    );
    assert!(game.announces_x());
    let mut env = Env::new(161, false, false);
    env.game = Some(game.clone());
    let mut cold = env.snapshot().unwrap().restore(Default::default()).unwrap();
    replay_choice(&mut game, cold.fixture_game_mut(), |a| {
        matches!(a, Action::ChooseMode { mode: 2, .. })
    });
}

#[test]
fn additional_count_squad_is_public_on_spell_and_trigger() {
    let player = PlayerId(0);
    let name = "Securitron Squadron";
    let mut game = priority_fixture(&[name]);
    hand_card(&mut game, player, name);
    *game.state.mana_pool_mut(player) = Mana::parse("7W").into();
    game.scenario_refresh_priority().unwrap();
    step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
    step_offer(&mut game, |a| {
        matches!(a, Action::ChooseMode { mode: 2, .. })
    });
    let paid = program(&(
        crate::state::ability::EffectValue::TimesAdditionalCostPaid(AdditionalCostKind::Squad),
        2u8,
    ))
    .unwrap();
    for trigger in [false, true] {
        if trigger {
            for _ in 0..2 {
                step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
            }
        }
        check_views(&game, |input| {
            let view = Observation::for_player(&game, input.viewer);
            assert_eq!(view.stack_objects.len(), 1);
            let item = &view.stack_objects[0];
            assert_eq!(item.source_permanent_id.is_some(), trigger);
            assert_eq!(item.additional_cost_count, 2);
            assert!(!item.kicked);
            assert!(input.nodes.iter().any(|node| node.programs.contains(&paid)));
        });
    }
}

/// CR 406.3 / 400.3: Bomat Courier's face-down exile has no look-at grant, so
/// neither seat sees the card in `Observation` or `PolicyInput` (both
/// layouts), `known_decklist` learns nothing, and a thief who gains control
/// of the Courier returns the card to its owner's hand.
#[test]
fn bomat_courier_face_down_exile_is_hidden_from_both_viewers_and_returns_to_its_owner() {
    let [owner, thief] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture(&["Bomat Courier"]);
    let courier = game
        .scenario_force_battlefield(owner, "Bomat Courier", true)
        .unwrap();
    let known = [owner, thief].map(|viewer| game.known_decklist(viewer).unwrap().known_main);
    game.scenario_refresh_priority().unwrap();
    for _ in 0..40 {
        if !game
            .state
            .zones
            .zone_objects(ZoneType::Exile, owner)
            .is_empty()
        {
            break;
        }
        step_offer(&mut game, |a| {
            pass_priority(a)
                || matches!(
                    a,
                    Action::DeclareAttacker {
                        attack: Some(_),
                        ..
                    }
                )
        });
    }
    let exiled = game.state.zones.zone_objects(ZoneType::Exile, owner)[0];
    let card = game.state.card_id(exiled).unwrap();
    let definition = game.state[exiled].definition_id.0;

    let mut open = game.fork_unobserved();
    open.state.disclosure = DecklistDisclosure::Open;
    for viewer in [owner, thief] {
        check_sampled_views(&open, viewer);
    }

    let assert_hidden = |game: &mut Game| {
        for viewer in [owner, thief] {
            game.refresh_priority_actions(viewer);
            for card_frames in [false, true] {
                let input = project_for_player(game, viewer, usize::MAX, card_frames)
                    .unwrap()
                    .admit()
                    .unwrap();
                let exile = input
                    .nodes
                    .iter()
                    .filter(|node| matches!(&node.data, NodeData::Object(data) if data.zone == ZoneType::Exile as i32 + 1))
                    .collect::<Vec<_>>();
                assert_eq!(exile.len(), 1, "{viewer:?} frames={card_frames}");
                assert_eq!(exile[0].definition, None, "{viewer:?} frames={card_frames}");
                assert!(exile[0].programs.is_empty());
            }
            let view = Observation::for_player(game, viewer);
            assert!(view
                .agent_cards
                .iter()
                .chain(&view.opponent_cards)
                .all(|card| card.zone != ZoneType::Exile));
        }
        let now = [owner, thief].map(|viewer| game.known_decklist(viewer).unwrap().known_main);
        assert_eq!(now, known);
    };
    assert_hidden(&mut game);

    let source = game.state.object_of(
        game.state
            .card_id(game.state.permanents[courier].as_ref().unwrap().object)
            .unwrap(),
    );
    gain_control_until_end_of_turn(&mut game, thief, source);
    assert_eq!(
        game.state.permanents[courier].as_ref().unwrap().controller,
        thief
    );
    assert_hidden(&mut game);
    *game.state.mana_pool_mut(thief) = Mana::parse("R").into();
    let holder = game.state.priority.holder;
    game.refresh_priority_actions(holder);
    if holder != thief {
        step_offer(&mut game, |a| pass_priority(a));
    }
    step_offer(
        &mut game,
        |a| matches!(a, Action::ActivateAbility { permanent, ability_index: 0, .. } if *permanent == courier),
    );
    for _ in 0..20 {
        if game.state.stack_objects.is_empty() && game.state.suspended_decision.is_none() {
            break;
        }
        step_offer(&mut game, |a| pass_priority(a));
    }
    let returned = game.state.object_of(card);
    assert_eq!(game.state.zones.zone_of(returned), Some(ZoneType::Hand));
    assert_eq!(game.state[returned].owner, owner);
    assert_eq!(game.state[returned].definition_id.0, definition);
    assert!(game
        .state
        .zones
        .zone_objects(ZoneType::Hand, thief)
        .iter()
        .all(|&object| game.state.card_id(object) != Some(card)));
}

/// CR 604.3, 607.2a: Unlicensed Hearse's "exiled with it" power/toughness
/// reads zero in hand, on the stack, in the graveyard and in exile, so every
/// consumer projects it without a source.
#[test]
fn unlicensed_hearse_projects_zero_power_off_the_battlefield_in_every_consumer() {
    let [owner, other] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture(&["Unlicensed Hearse"]);
    let hearse = hand_card(&mut game, owner, "Unlicensed Hearse");
    game.state.mana_pool_mut(owner).add(&Mana::parse("2"), None);
    let check = |game: &mut Game, object: ObjectId, zone: ZoneType| {
        assert_eq!(game.object_pt(object), (0, 0), "{zone:?}");
        for viewer in [owner, other] {
            game.refresh_priority_actions(viewer);
            let view = Observation::for_player(game, viewer);
            for card in view
                .agent_cards
                .iter()
                .chain(&view.opponent_cards)
                .filter(|card| card.name == "Unlicensed Hearse")
            {
                assert_eq!(card.zone, zone);
                assert_eq!(card.power, 0, "{zone:?} {viewer:?}");
            }
            for card_frames in [false, true] {
                project_for_player(game, viewer, usize::MAX, card_frames)
                    .unwrap()
                    .admit()
                    .unwrap();
            }
        }
    };
    check(&mut game, hearse, ZoneType::Hand);
    game.refresh_priority_actions(owner);
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == hearse),
    );
    let Some(StackObject::Spell(spell)) = game.state.stack_objects.last() else {
        panic!("Hearse is on the stack");
    };
    let stacked = spell.object;
    check(&mut game, stacked, ZoneType::Stack);
    for zone in [ZoneType::Graveyard, ZoneType::Exile] {
        let physical = game.state.card_id(hearse).unwrap();
        let current = game.state.object_of(physical);
        let moved = game.move_object(current, zone);
        check(&mut game, moved, zone);
    }
}

#[test]
fn ring_choice_replays_for_both_viewers_and_layouts() {
    use crate::{
        agent::env::{Env, GameSnapshot},
        flow::state_edit::{CardDestination, GameStateEdit},
    };
    const SAM: &str = "Samwise the Stouthearted";
    let deck = BTreeMap::from([
        ("Plains".into(), 36),
        (SAM.into(), 2),
        ("Gray Ogre".into(), 2),
    ]);
    let mut setup = GameSetup::from(vec![
        PlayerConfig::new("caster", deck.clone()),
        PlayerConfig::new("opponent", deck),
    ]);
    setup.mana_payment = [ManaPayment::Auto; 2];
    let mut env = Env::new(161, false, false);
    env.reset(setup).unwrap();
    env.step(0).unwrap();
    env.step(0).unwrap();
    let mut edits = vec![
        GameStateEdit::ClearHand { player: 0 },
        GameStateEdit::MoveCard {
            player: 0,
            name: SAM.into(),
            zone: None,
            to: CardDestination::Hand,
        },
    ];
    edits.extend(
        ["Plains", "Plains", "Gray Ogre"].map(|name| GameStateEdit::MoveToBattlefield {
            player: 0,
            name: name.into(),
            zone: None,
            controller: None,
            ready: true,
            tapped: false,
            attached_to: None,
        }),
    );
    env.edit_game_state(edits).unwrap();
    for _ in 0..20 {
        let game = env.game.as_ref().unwrap();
        let actions = &game.action_space().unwrap().actions;
        if actions
            .iter()
            .any(|a| matches!(a, Action::SelectCard { .. }))
        {
            break;
        }
        let slot = actions
            .iter()
            .position(|a| {
                matches!(
                    a,
                    Action::CastSpell { .. }
                        | Action::ChooseTrigger { .. }
                        | Action::Decline { .. }
                ) || pass_priority(a)
            })
            .unwrap_or_else(|| panic!("{actions:?}"));
        env.step(slot as i64).unwrap();
    }
    let game = env.game.as_ref().unwrap();
    let slot = game.action_space().unwrap().actions.iter().position(|a| matches!(a, Action::SelectCard {object, ..} if game.state[*object].name == "Gray Ogre")).unwrap();
    let ring = default_content_pack().emblem_id("emblem.the_ring").unwrap();
    let ogre = default_content_pack().definition_id("Gray Ogre").unwrap();
    for chosen in [false, true] {
        let json = env.snapshot().unwrap().to_replay_json().unwrap();
        let mut restored = GameSnapshot::from_replay_json(&json)
            .unwrap()
            .restore(Default::default())
            .unwrap();
        assert_eq!(
            env.state_digest().unwrap(),
            restored.state_digest().unwrap()
        );
        let game = restored.game.as_ref().unwrap();
        check_views(game, |input| {
            assert_eq!(zone_definitions(input, ZoneType::Command), vec![ring.0]);
            for node in &input.nodes {
                if let NodeData::Player(player) = &node.data {
                    assert_eq!(
                        node.programs
                            .contains(&fact(TextTerm::RingTemptations, number(1))),
                        (player.is_viewer == 1) == (input.viewer == PlayerId(0))
                    );
                }
            }
            let bearer = input
                .nodes
                .iter()
                .filter(|node| node.programs.contains(&vec![TextTerm::RingBearer.word()]))
                .map(|node| node.definition)
                .collect::<Vec<_>>();
            assert_eq!(bearer, if chosen { vec![Some(ogre.0)] } else { vec![] });
            let view = Observation::for_player(game, input.viewer);
            let (player, cards) = if input.viewer == PlayerId(0) {
                (&view.agent, &view.agent_cards)
            } else {
                (&view.opponent, &view.opponent_cards)
            };
            assert_eq!(player.ring_temptations, 1);
            let emblem = cards.iter().find(|c| c.zone == ZoneType::Command).unwrap();
            assert!(emblem.text_box.contains("legendary"));
            assert_eq!(emblem.text_box.lines().count(), 1);
        });
        if !chosen {
            env.step(slot as i64).unwrap();
            restored.step(slot as i64).unwrap();
            assert_eq!(
                env.state_digest().unwrap(),
                restored.state_digest().unwrap()
            );
        }
    }
}

/// CR 614.9: two Nomads en-Kor shields aimed at two different creatures stay
/// distinguishable when the damaged player orders them (CR 616.1).
#[test]
fn nomads_shields_name_their_destinations_in_replacement_order() {
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Nomads en-Kor", "Llanowar Elves", "Wall of Tears", "Shock"]);
    let nomads = game
        .scenario_force_battlefield(player, "Nomads en-Kor", true)
        .unwrap();
    let bears = ["Llanowar Elves", "Wall of Tears"]
        .map(|name| game.scenario_force_battlefield(player, name, true).unwrap());
    let shock = hand_card(&mut game, player, "Shock");
    game.state.players[0].mana_pool.add(&Mana::parse("R"), None);
    game.scenario_refresh_priority().unwrap();
    for bear in bears {
        step_offer(
            &mut game,
            |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == nomads),
        );
        step_offer(
            &mut game,
            |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == bear),
        );
        for _ in 0..2 {
            step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
        }
    }
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == shock),
    );
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == nomads),
    );
    for _ in 0..2 {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    assert!(matches!(
        &game.state.suspended_decision.as_ref().unwrap().decision,
        Decision::OrderReplacement { candidates, .. } if candidates.len() == 2
    ));
    game.publish_action_space(game.suspended_decision_action_space().unwrap());
    for frames in [false, true] {
        let input = admitted_input(&game, frames);
        let focus: Vec<_> = offers(&input).map(|edge| edge.target).collect();
        assert_eq!(focus.len(), 2);
        assert_ne!(focus[0], focus[1], "frames={frames}");
    }
    let labels: Vec<_> = game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .enumerate()
        .filter_map(|(i, a)| matches!(a, Action::ChooseMode { .. }).then_some(i))
        .collect();
    assert_eq!(labels.len(), 2);
    let space = game.action_space().unwrap();
    let described: Vec<_> = labels
        .iter()
        .map(|&i| game.action_description(&space.actions[i]).unwrap())
        .collect();
    for (label, destination) in described.iter().zip(["Llanowar Elves", "Wall of Tears"]) {
        assert!(label.contains(destination), "{described:?}");
    }
    let shields: Vec<_> = game
        .state
        .effects
        .on(game.permanent_object(nomads).unwrap())
        .map(|effect| crate::agent::observation::ContinuousEffectData::observed(&game, effect))
        .filter(|data| data.amount == Some(1))
        .collect();
    assert_eq!(shields.len(), 2, "{shields:?}");
    for (shield, destination) in shields.iter().zip(["Llanowar Elves", "Wall of Tears"]) {
        let description = shield.description.as_deref().unwrap();
        assert!(description.contains("this permanent"), "{description}");
        assert!(description.contains(destination), "{description}");
        assert!(
            !description.contains("the chosen permanent"),
            "{description}"
        );
    }
}

/// CR 614.9: a Nomads en-Kor shield aimed at one of two identical creatures
/// keeps the pair distinguishable (they are not interchangeable targets).
#[test]
fn nomads_redirect_target_is_not_interchangeable_with_its_twin() {
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Nomads en-Kor", "Llanowar Elves", "Llanowar Elves"]);
    let nomads = game
        .scenario_force_battlefield(player, "Nomads en-Kor", true)
        .unwrap();
    let [first, second] = ["Llanowar Elves", "Llanowar Elves"]
        .map(|name| game.scenario_force_battlefield(player, name, true).unwrap());
    assert!(game.interchangeable_permanents(first, second));
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == nomads),
    );
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == first),
    );
    for _ in 0..2 {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    assert!(!game.interchangeable_permanents(first, second));
}

/// Casts Shock at the opponent, then resolves Harm's Way naming that
/// Shock as the source and `destination` as where its damage is redirected.
/// Returns the game with the shield registered and the Shock still on the stack.
fn harms_way_shield(to_player: bool, elf_source: bool) -> (Game, [PermanentId; 2], ObjectId) {
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Harm's Way", "Llanowar Elves", "Llanowar Elves", "Shock"]);
    let elves = ["Llanowar Elves", "Llanowar Elves"]
        .map(|name| game.scenario_force_battlefield(player, name, true).unwrap());
    let shock = hand_card(&mut game, player, "Shock");
    let harm = hand_card(&mut game, player, "Harm's Way");
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse("RW"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == shock),
    );
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Player(p), .. } if *p == PlayerId(1)),
    );
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == harm),
    );
    step_offer(&mut game, |a| match a {
        Action::ChooseTarget { target, .. } if to_player => *target == Target::Player(PlayerId(1)),
        Action::ChooseTarget { target, .. } => matches!(target, Target::Permanent(_)),
        _ => false,
    });
    for _ in 0..2 {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    let elf = game.permanent_object(elves[0]).unwrap();
    let source = |game: &Game, object: ObjectId| {
        if elf_source {
            object == elf
        } else {
            game.state[object].name == "Shock"
        }
    };
    let slot = game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .position(|a| matches!(a, Action::SelectCard { object, .. } if source(&game, *object)))
        .expect("source offered");
    game.step(slot).unwrap();
    (game, elves, shock)
}

/// Oracle (Harm's Way): the shield's observed text names the chosen source and
/// the redirect destination, whether that is a player or a permanent.
#[test]
fn harms_way_shield_names_chosen_source_and_destination() {
    for (to_player, destination) in [(true, "opponent"), (false, "Llanowar Elves")] {
        let (game, _, _) = harms_way_shield(to_player, false);
        let shields: Vec<_> = game
            .state
            .effects
            .iter()
            .map(|effect| crate::agent::observation::ContinuousEffectData::observed(&game, effect))
            .filter(|data| data.amount == Some(2))
            .collect();
        assert_eq!(shields.len(), 1, "to_player={to_player}: {shields:?}");
        let description = shields[0].description.as_deref().unwrap();
        assert!(description.contains("from Shock"), "{description}");
        assert!(description.contains(destination), "{description}");
        assert!(
            !description.contains("the chosen permanent"),
            "{description}"
        );
        for card_frames in [false, true] {
            let input = admitted_input(&game, card_frames);
            // Shock's and Harm's Way's own targets plus the shield's destination.
            assert_eq!(
                answers(&input, "target").count(),
                3,
                "to_player={to_player} frames={card_frames}: destination edge"
            );
        }
    }
}

/// CR 614.9: an Elf chosen as Harm's Way's source is no longer
/// interchangeable with its identical twin.
#[test]
fn harms_way_chosen_source_keeps_identical_creatures_distinct() {
    let (game, [first, second], _) = harms_way_shield(true, true);
    assert!(!game.interchangeable_permanents(first, second));
    let (game, [first, second], _) = harms_way_shield(true, false);
    assert!(game.interchangeable_permanents(first, second));
}

/// Winter Orb's suspended untap choice reports the `untap_limit` stage, not
/// the generic card selection, in both viewers' context and the input.
#[test]
fn winter_orb_untap_choice_reports_the_untap_limit_stage() {
    let owner = PlayerId(0);
    let mut game = priority_fixture(&["Winter Orb", "Mountain", "Mountain"]);
    game.scenario_force_battlefield(owner, "Winter Orb", true)
        .unwrap();
    for _ in 0..2 {
        let land = game
            .scenario_force_battlefield(owner, "Mountain", true)
            .unwrap();
        game.state.permanents[land].as_mut().unwrap().tapped = true;
    }
    for _ in 0..200 {
        if game.state.suspended_decision.is_some() {
            break;
        }
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    assert!(game.state.suspended_decision.is_some());
    game.publish_action_space(game.suspended_decision_action_space().unwrap());
    assert_eq!(game.decision_context(owner).unwrap().stage, "untap_limit");
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        assert_eq!(input.viewer, owner);
        assert!(!ask_text(&input).is_empty());
    }
}

/// Toxic (CR 702.164b) projects its effective total to the observation and,
/// when it differs from the printed total, to the input: stacked grants sum,
/// and a re-grant after losing all abilities survives the loss.
#[test]
fn effective_toxic_reaches_the_observation_and_the_input() {
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Gray Ogre", "Skrelv, Defector Mite"]);
    let ogre = game
        .scenario_force_battlefield(player, "Gray Ogre", true)
        .unwrap();
    let skrelv = game
        .scenario_force_battlefield(player, "Skrelv, Defector Mite", true)
        .unwrap();
    // Tapped, so Skrelv's activation is not on offer.
    game.state.permanents[skrelv].as_mut().unwrap().tapped = true;
    game.scenario_refresh_priority().unwrap();
    let ogre_ref = game.permanent_object(ogre).unwrap();
    let skrelv_ref = game.permanent_object(skrelv).unwrap();
    let toxic = |game: &Game, name: &str| {
        let obs = crate::agent::observation::Observation::new(game, &[]);
        obs.agent_permanents
            .iter()
            .chain(&obs.opponent_permanents)
            .find(|p| p.characteristics.name == name)
            .unwrap()
            .toxic
    };
    let has_toxic_program = |game: &Game, n: u8, card_frames: bool| {
        let want = program(&StaticAbility::Toxic(n)).unwrap();
        admitted_input(game, card_frames)
            .nodes
            .iter()
            .any(|node| node.programs.contains(&want))
    };
    let grant = |game: &mut Game, target| {
        game.apply_continuous(
            None,
            player,
            [Affected::Object(target)],
            Modification::GrantStatic(Box::new(StaticAbility::Toxic(1))),
            EffectDuration::EndOfTurn,
        );
    };

    // Printed Toxic 1 is the baseline: observed, but not repeated in the input.
    assert_eq!(toxic(&game, "Skrelv, Defector Mite"), 1);
    assert_eq!(toxic(&game, "Gray Ogre"), 0);
    for card_frames in [false, true] {
        assert!(!has_toxic_program(&game, 1, card_frames));
    }

    // Two grants stack on a creature without Toxic; one on Skrelv makes 2.
    grant(&mut game, ogre_ref);
    grant(&mut game, ogre_ref);
    grant(&mut game, skrelv_ref);
    assert_eq!(toxic(&game, "Gray Ogre"), 2);
    assert_eq!(toxic(&game, "Skrelv, Defector Mite"), 2);
    for card_frames in [false, true] {
        assert!(has_toxic_program(&game, 2, card_frames));
    }

    // Losing all abilities drops printed and earlier grants; a later grant stays.
    game.apply_continuous(
        None,
        player,
        [Affected::Object(skrelv_ref)],
        Modification::LoseAllAbilities,
        EffectDuration::EndOfTurn,
    );
    assert_eq!(toxic(&game, "Skrelv, Defector Mite"), 0);
    grant(&mut game, skrelv_ref);
    assert_eq!(toxic(&game, "Skrelv, Defector Mite"), 1);
    for card_frames in [false, true] {
        assert!(has_toxic_program(&game, 1, card_frames));
    }
}

/// Sundering Titan asks once per basic land type; the Mountain and Forest
/// prompts must differ in the input's ask text under both layouts.
#[test]
fn sundering_titan_prompts_for_distinct_basic_land_types_differ_in_the_input() {
    let owner = PlayerId(0);
    let mut game = priority_fixture(&[
        "Sundering Titan",
        "Mountain",
        "Mountain",
        "Forest",
        "Forest",
    ]);
    for name in ["Mountain", "Mountain", "Forest", "Forest"] {
        game.scenario_force_battlefield(PlayerId(1), name, true)
            .unwrap();
    }
    hand_card(&mut game, owner, "Sundering Titan");
    game.state.mana_pool_mut(owner).add(&Mana::parse("8"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
    let mut asks: [Vec<Vec<(u16, i32)>>; 2] = Default::default();
    for _ in 0..2 {
        for _ in 0..40 {
            if game
                .action_space()
                .unwrap()
                .actions
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. }))
            {
                break;
            }
            step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
        }
        for (slot, card_frames) in [false, true].into_iter().enumerate() {
            let input = admitted_input(&game, card_frames);
            asks[slot].push(ask_text(&input).to_vec());
        }
        step_offer(&mut game, |a| matches!(a, Action::SelectCard { .. }));
    }
    for layout in &asks {
        assert!(!layout[0].is_empty());
        assert_ne!(layout[0], layout[1], "Mountain and Forest prompts differ");
    }
}

fn replay_position(
    decklists: DecklistMode,
    hand: &[&str],
    board: &[&str],
    land: &str,
    count: usize,
) -> crate::Env {
    use crate::flow::state_edit::{CardDestination, GameStateEdit};
    let mut deck = BTreeMap::from([(land.to_owned(), 39)]);
    for name in hand.iter().chain(board) {
        *deck.entry(name.to_string()).or_default() += 1;
    }
    let mut setup = GameSetup::from(vec![
        PlayerConfig::new("caster", deck.clone()),
        PlayerConfig::new("opponent", deck),
    ]);
    setup.decklists = decklists;
    setup.mana_payment = [ManaPayment::Auto; 2];
    let mut env = crate::Env::new(161, false, false);
    env.reset(setup).unwrap();
    env.step(0).unwrap();
    env.step(0).unwrap();
    // Each edit can draw only from appearances present at the start of its
    // batch. Let cleared opening-hand cards rejoin the library first.
    env.edit_game_state([
        GameStateEdit::ClearHand { player: 0 },
        GameStateEdit::ClearHand { player: 1 },
    ])
    .unwrap();
    let mut edits = Vec::new();
    edits.extend(hand.iter().map(|name| GameStateEdit::MoveCard {
        player: 0,
        name: name.to_string(),
        zone: None,
        to: CardDestination::Hand,
    }));
    edits.extend(
        board
            .iter()
            .copied()
            .chain(std::iter::repeat_n(land, count))
            .map(|name| GameStateEdit::MoveToBattlefield {
                player: 0,
                name: name.into(),
                zone: None,
                controller: None,
                ready: true,
                tapped: false,
                attached_to: None,
            }),
    );
    env.edit_game_state(edits).unwrap();
    env
}

fn pass_until_offer(env: &mut crate::Env, choose: impl Fn(&Action) -> bool) -> i64 {
    for _ in 0..64 {
        let actions = &env.game.as_ref().unwrap().action_space().unwrap().actions;
        if let Some(slot) = actions.iter().position(&choose) {
            return slot as i64;
        }
        let pass = actions
            .iter()
            .position(pass_priority)
            .unwrap_or_else(|| panic!("{actions:?}"));
        env.step(pass as i64).unwrap();
    }
    panic!("missing offer");
}

fn take_offer(env: &mut crate::Env, choose: impl Fn(&Action) -> bool) {
    let slot = pass_until_offer(env, choose);
    env.step(slot).unwrap();
}

#[test]
fn nonland_explore_replays_both_choices_in_both_layouts() {
    let mut env = replay_position(
        DecklistMode::Open,
        &["River Herald Scout"],
        &["Island", "Island", "Merfolk Cave-Diver"],
        "Gray Ogre",
        0,
    );
    take_offer(&mut env, |a| matches!(a, Action::CastSpell { .. }));
    pass_until_offer(&mut env, |a| matches!(a, Action::SelectCard { .. }));
    let game = env.game.as_ref().unwrap();
    let top = game.library_top_objects(PlayerId(0), 1)[0];
    assert!(matches!(
        game.action_space().unwrap().actions.as_slice(),
        [Action::SelectCard { object, .. }, Action::Decline { .. }] if *object == top
    ));
    let capture = env.capture_decision(0, 0).unwrap();
    let marker = (TokenKind::Text as u16, name_value("exploring creature"));
    let frame = capture
        .frames
        .iter()
        .find(|f| f.effect_execution.contains(&marker))
        .unwrap();
    assert!(frame
        .effect_execution_description
        .as_ref()
        .unwrap()
        .contains("event: explore"));
    for name in ["River Herald Scout", "Gray Ogre"] {
        let id = default_content_pack().definition_id(name).unwrap().0;
        assert!(frame
            .effect_execution_references
            .iter()
            .any(|r| r.definition == Some(id) && r.object.is_some()));
        assert!(frame
            .effect_execution_summary
            .iter()
            .any(|line| line.contains(name)));
    }
    assert!(env.capture_decision(1, 0).is_err());
    assert!(!env
        .observation_for_player(1)
        .unwrap()
        .continuation
        .iter()
        .any(|f| f.effect_execution.contains(&marker)));
    let event = vec![variant("GameEvent::Explored")];
    assert!(crate::agent::record_vocabulary::missing_program_tokens(&event).is_empty());
    check_projections(game, |_, input| {
        let node = input.nodes.iter().position(|n| n.programs.contains(&event));
        if input.viewer == PlayerId(1) {
            assert!(node.is_none());
            assert_eq!(offers(input).count(), 0);
            return;
        }
        assert_eq!(offers(input).count(), 2);
        let source = node.unwrap();
        let operand = |label| {
            let edge = answers(input, label).find(|e| e.source == source).unwrap();
            &input.nodes[edge.target]
        };
        assert!(matches!(&operand("player").data, NodeData::Player(p) if p.is_viewer == 1));
        for (role, card) in [
            ("remembered", "River Herald Scout"),
            ("revealed", "Gray Ogre"),
        ] {
            assert_eq!(
                operand(role).definition,
                Some(default_content_pack().definition_id(card).unwrap().0)
            );
        }
    });
    for viewer in [PlayerId(0), PlayerId(1)] {
        check_sampled_views(game, viewer);
    }
    let json = env.snapshot().unwrap().to_replay_json().unwrap();
    let replay = crate::agent::env::GameSnapshot::from_replay_json(&json).unwrap();
    for (slot, mill) in [(0, true), (1, false)] {
        let mut branch = env.fork().unwrap();
        let mut restored = replay.restore(Default::default()).unwrap();
        for viewer in [PlayerId(0), PlayerId(1)] {
            assert_same_view(game, restored.game.as_ref().unwrap(), viewer);
        }
        branch.step(slot).unwrap();
        restored.step(slot).unwrap();
        assert_eq!(
            branch.state_digest().unwrap(),
            restored.state_digest().unwrap()
        );
        let game = branch.game.as_ref().unwrap();
        assert_eq!(game.library_top_objects(PlayerId(0), 1)[0] != top, mill);
        assert_eq!(
            game.state
                .zones
                .zone_objects(ZoneType::Graveyard, PlayerId(0))
                .len(),
            usize::from(mill)
        );
        assert_eq!(game.state.stack_objects.len(), 1, "Cave-Diver triggered");
        for viewer in [PlayerId(0), PlayerId(1)] {
            assert_same_view(game, restored.game.as_ref().unwrap(), viewer);
        }
    }
}

#[test]
fn room_door_states() {
    use crate::state::permanent::RoomDoor::{Left, Right};
    const ROOM: &str = "Spiked Corridor // Torture Pit";
    let mut env = replay_position(DecklistMode::Open, &[], &[ROOM], "Mountain", 8);
    let unlock = |a: &Action| matches!(a, Action::UnlockDoor { .. });
    pass_until_offer(&mut env, unlock);
    let game = env.game.as_ref().unwrap();
    let observed = env.observation_for_player(0).unwrap();
    let room = &observed.agent_permanents[0];
    assert_ne!(room.object_id, Some(room.id));
    for (i, action) in game.action_space().unwrap().actions.iter().enumerate() {
        if unlock(action) {
            assert_eq!(observed.action_space.actions[i].focus, [room.id]);
        }
    }
    let id = default_content_pack().definition_id(ROOM).unwrap().0;
    for doors in 0..=2 {
        for viewer in [PlayerId(0), PlayerId(1)] {
            let game = env.game.as_ref().unwrap();
            check_sampled_views(game, viewer);
            let obs = Observation::for_player(game, viewer);
            let room = obs
                .agent_permanents
                .iter()
                .chain(&obs.opponent_permanents)
                .find(|p| p.registry_key == id as i32)
                .unwrap();
            for (door, open) in [(Right, doors >= 1), (Left, doors == 2)] {
                assert_eq!(
                    room.designations
                        .iter()
                        .any(|d| d == door.designation().name()),
                    open
                );
            }
        }
        check_cold_views(&env, |input| {
            let (room, o) = input
                .nodes
                .iter()
                .find_map(|node| match &node.data {
                    NodeData::Object(o)
                        if node.definition == Some(id)
                            && o.zone == ZoneType::Battlefield as i32 + 1 =>
                    {
                        Some((node, o))
                    }
                    _ => None,
                })
                .unwrap();
            if let Some(frame) = &o.frame {
                assert_eq!(frame.mana_value, 4 * doors);
            }
            for (door, open) in [(Right, doors >= 1), (Left, doors == 2)] {
                assert_eq!(
                    room.programs
                        .contains(&vec![designation_term(door.designation()).word()]),
                    open
                );
            }
            let name = room
                .programs
                .iter()
                .find(|p| p.first() == Some(&TextTerm::EffectiveName.word()));
            match doors {
                0 => assert_eq!(name.unwrap().len(), 1),
                1 => assert_eq!(
                    name.unwrap()[1],
                    (TokenKind::Text as u16, name_value("Torture Pit"))
                ),
                _ => assert!(name.is_none()),
            }
            if input.viewer == PlayerId(0) {
                let programs: std::collections::HashSet<_> = offers(input)
                    .filter(|e| e.literal.contains(&TextTerm::UnlockDoor.word()))
                    .map(|e| &e.literal)
                    .collect();
                assert_eq!(programs.len(), (2 - doors) as usize);
            }
        });
        if doors < 2 {
            let next = if doors == 0 { Right } else { Left };
            take_offer(
                &mut env,
                |a| matches!(a, Action::UnlockDoor { door, .. } if *door == next),
            );
        }
    }
}

/// CR 709.5e: an unlock instruction's door choice names the Room and each
/// locked door, and pays no mana.
#[test]
fn room_door_choice_projects_room_and_doors_without_cost() {
    use crate::state::permanent::RoomDoor::{Left, Right};
    const ROOM: &str = "Unholy Annex // Ritual Chamber";
    let mut env = replay_position(
        DecklistMode::Open,
        &["Ghostly Dancers"],
        &[ROOM],
        "Plains",
        8,
    );
    take_offer(&mut env, |a| matches!(a, Action::CastSpell { .. }));
    take_offer(&mut env, |a| matches!(a, Action::ChooseMode { .. }));
    take_offer(&mut env, |a| matches!(a, Action::SelectCard { .. }));
    pass_until_offer(&mut env, |a| matches!(a, Action::UnlockDoor { .. }));
    let game = env.game.as_ref().unwrap();
    assert!(matches!(
        game.state.suspended_decision.as_ref().map(|s| &s.decision),
        Some(crate::flow::decision::Decision::ChooseRoomDoor { .. })
    ));
    let observed = env.observation_for_player(0).unwrap();
    let room = observed.action_space.actions[0].focus[0];
    assert!(observed.agent_permanents.iter().any(|p| p.id == room));
    let labels: Vec<_> = observed
        .action_space
        .actions
        .iter()
        .map(|a| {
            assert_eq!(a.focus, [room]);
            a.description.clone().unwrap()
        })
        .collect();
    assert_eq!(labels, ["Unlock Unholy Annex", "Unlock Ritual Chamber"]);
    let id = default_content_pack().definition_id(ROOM).unwrap().0;
    check_cold_views(&env, |input| {
        if input.viewer != PlayerId(0) {
            return;
        }
        let doors: Vec<_> = offers(input).collect();
        assert_eq!(doors.len(), 2);
        for (edge, door) in doors.iter().zip([Left, Right]) {
            assert!(edge.literal.contains(&TextTerm::UnlockDoor.word()));
            assert!(edge
                .literal
                .contains(&designation_term(door.designation()).word()));
            // A paid unlock would add one pip per mana symbol of the half's cost.
            assert_eq!(edge.literal.len(), 3, "{:?}", edge.literal);
            assert_eq!(input.nodes[edge.target].definition, Some(id));
        }
    });
}

#[test]
fn battle_siege_projects() {
    use crate::{flow::combat::AttackTarget, state::card::SpellProfile};
    let mut env = replay_position(
        DecklistMode::Open,
        &["Invasion of Gobakhan"],
        &["Serra Angel"],
        "Plains",
        2,
    );
    let check_defense = |env: &crate::Env| {
        let json = env.observation_for_player(0).unwrap().to_json();
        let parsed = crate::agent::observation_json::parse(&json).unwrap();
        assert_eq!(parsed.to_json(), json);
        assert_eq!(json.matches("printed_defense").count(), 1);
        assert_eq!(
            parsed
                .object_records()
                .find(|o| o.characteristics.name == "Invasion of Gobakhan")
                .unwrap()
                .characteristics
                .printed_defense,
            Some(3)
        );
    };
    check_defense(&env);
    take_offer(&mut env, |a| matches!(a, Action::CastSpell { .. }));
    take_offer(&mut env, |a| {
        matches!(
            a,
            Action::ChooseTarget {
                target: Target::Player(PlayerId(1)),
                ..
            }
        )
    });
    take_offer(&mut env, |a| {
        matches!(
            a,
            Action::DeclareAttacker {
                attack: Some(AttackTarget::Permanent(_)),
                ..
            }
        )
    });
    check_defense(&env);
    let game = env.game.as_ref().unwrap();
    let combat = game.state.combat.as_ref().unwrap();
    let [(_, Some(AttackTarget::Permanent(target)))] = combat.attack_targets.as_slice() else {
        panic!("expected one attack on the Siege");
    };
    let battle = game.state.permanent_of(*target).unwrap();
    assert_eq!(game.protector(battle), Some(PlayerId(1)));
    for viewer in [PlayerId(0), PlayerId(1)] {
        check_sampled_views(game, viewer);
        let obs = Observation::for_player(game, viewer);
        let siege = obs
            .agent_permanents
            .iter()
            .chain(&obs.opponent_permanents)
            .find(|p| p.characteristics.name == "Invasion of Gobakhan")
            .unwrap();
        assert_eq!(siege.characteristics.printed_defense, Some(3));
        assert_eq!(siege.counters["defense"], 3);
        assert_eq!(siege.controller_id, game.state.players[0].id.0 as i32);
        assert_eq!(
            siege.id,
            game.state.permanents[battle].as_ref().unwrap().id.0 as i32
        );
        assert!(obs
            .agent_permanents
            .iter()
            .chain(&obs.opponent_permanents)
            .any(|p| p.attacked_permanent == Some(siege.id)));
    }
    check_cold_views(&env, |input| {
        let attacks = links(input, EdgeKind::Attacks.word());
        let [(attacker, battle)] = attacks[..] else {
            panic!("{attacks:?}")
        };
        assert_eq!(
            input.nodes[attacker].definition,
            Some(
                default_content_pack()
                    .definition_id("Serra Angel")
                    .unwrap()
                    .0
            )
        );
        let siege = &input.nodes[battle];
        assert!(siege
            .programs
            .contains(&program(&(CounterKind::Defense, 3)).unwrap()));
        let NodeData::Object(o) = &siege.data else {
            unreachable!()
        };
        if let Some(frame) = &o.frame {
            assert_eq!(frame.is_battle, 1);
        }
    });
    let cast = |a: &Action| {
        matches!(
            a,
            Action::CastSpell {
                profile: SpellProfile::BackFace,
                ..
            }
        )
    };
    let slot = pass_until_offer(&mut env, cast);
    check_cold_views(&env, |input| {
        assert_eq!(
            zone_definitions(input, ZoneType::Exile),
            [default_content_pack()
                .definition_id("Invasion of Gobakhan")
                .unwrap()
                .0]
        )
    });
    env.step(slot).unwrap();
    check_cold_views(&env, |input| {
        assert!(zone_definitions(input, ZoneType::Exile).is_empty());
        assert_eq!(zone_definitions(input, ZoneType::Stack).len(), 1);
    });
}

#[test]
fn madness_projects() {
    const CARD: &str = "Basking Rootwalla";
    let mut env = replay_position(DecklistMode::Open, &[CARD; 8], &[], "Mountain", 0);
    take_offer(&mut env, |a| matches!(a, Action::SelectCard { .. }));
    let id = default_content_pack().definition_id(CARD).unwrap().0;
    let exiled = |input: &PolicyInput| {
        assert_eq!(zone_definitions(input, ZoneType::Exile), [id]);
        if input.viewer == PlayerId(1) {
            assert!(zone_definitions(input, ZoneType::Hand).is_empty());
        }
    };
    check_sampled_views(env.game.as_ref().unwrap(), PlayerId(1));
    check_cold_views(&env, exiled);
    pass_until_offer(&mut env, |a| matches!(a, Action::SelectCard { .. }));
    check_sampled_views(env.game.as_ref().unwrap(), PlayerId(1));
    check_cold_views(&env, |input| {
        exiled(input);
        if input.viewer == PlayerId(0) {
            assert_eq!(offers(input).count(), 2);
        }
    });
    let snapshot = env.snapshot().unwrap();
    for (cast, zone) in [(true, ZoneType::Stack), (false, ZoneType::Graveyard)] {
        let mut branch = snapshot.restore(Default::default()).unwrap();
        take_offer(&mut branch, |a| {
            matches!(
                (a, cast),
                (Action::SelectCard { .. }, true) | (Action::Decline { .. }, false)
            )
        });
        check_sampled_views(branch.game.as_ref().unwrap(), PlayerId(1));
        check_cold_views(&branch, |input| {
            assert!(zone_definitions(input, ZoneType::Exile).is_empty());
            assert_eq!(zone_definitions(input, zone), [id]);
        });
    }
}

#[test]
fn conjure_projects() {
    let library_size = |delta| {
        move |input: &PolicyInput| {
            let owner = input
                .nodes
                .iter()
                .find_map(|node| match &node.data {
                    NodeData::Player(p) if (p.is_viewer == 1) == (input.viewer == PlayerId(0)) => {
                        Some(p)
                    }
                    _ => None,
                })
                .unwrap();
            assert_eq!(owner.library_count, 36 + delta);
        }
    };
    let viewer = PlayerId(1);
    for mode in [DecklistMode::Open, DecklistMode::Closed] {
        let mut env = replay_position(mode, &["Oracle of the Alpha"], &[], "Island", 3);
        take_offer(&mut env, |a| matches!(a, Action::CastSpell { .. }));
        check_cold_views(&env, library_size(0));
        for _ in 0..4 {
            take_offer(&mut env, pass_priority);
        }
        check_cold_views(&env, library_size(9));
        let game = env.game.as_ref().unwrap();
        assert_eq!(
            game.known_decklist(viewer).unwrap().known_main["Black Lotus"],
            1
        );
        if mode == DecklistMode::Open {
            let space = check_sampled_views(game, viewer);
            assert_eq!(space.pool()["Black Lotus"], 1);
        } else {
            // Rollouts discard the seen ledger but retain the created cards.
            let mut fork = game.fork_unobserved();
            assert_eq!(fork.state.conjured_cards(), game.state.conjured_cards());
            assert!(!fork.may_sample(viewer));
            assert!(fork.determinize(viewer, 17).is_err());
            check_views(&fork, library_size(9));
        }
    }
}

/// CR 615.1: Dromoka's Command's shield names the still-stacked targeted spell
/// as its source, in both card-frame layouts and for both viewers.
#[test]
fn dromokas_command_shield_links_to_the_live_targeted_spell() {
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Dromoka's Command", "Lightning Bolt", "Gray Ogre"]);
    let ogre = game
        .scenario_force_battlefield(player, "Gray Ogre", true)
        .unwrap();
    let bolt = hand_card(&mut game, player, "Lightning Bolt");
    let command = hand_card(&mut game, player, "Dromoka's Command");
    let bolt_definition = game.state[bolt].definition_id.0;
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse("RWG"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == bolt),
    );
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Player(p), .. } if p.0 == 1),
    );
    let bolt_target = game.state.stack_objects.last().unwrap().as_target();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == command),
    );
    for mode in [0, 2] {
        step_offer(
            &mut game,
            |a| matches!(a, Action::ChooseMode { mode: m, .. } if *m == mode),
        );
    }
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target, .. } if *target == bolt_target),
    );
    let ogre_target = Target::Permanent(ogre);
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target, .. } if *target == ogre_target),
    );
    // Resolve the Command only: the Bolt stays on the stack beneath it.
    while game.state.stack_objects.len() > 1 {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    assert_eq!(game.state.stack_objects.len(), 1);
    check_views(&game, |input| {
        let linked: Vec<_> = input
            .edges
            .iter()
            .filter(|edge| {
                edge.kind == EdgeKind::Source.word()
                    && matches!(input.nodes[edge.source].data, NodeData::Effect(_))
                    && matches!(input.nodes[edge.target].data, NodeData::Object(_))
                    && input.nodes[edge.target].definition == Some(bolt_definition)
            })
            .collect();
        // One shield for damage to players and one for damage to permanents.
        assert_eq!(linked.len(), 2, "viewer {:?}", input.viewer);
        assert!(linked.iter().all(|edge| edge.span.is_none()));
    });
}

#[test]
fn depleting_redirect_keeps_the_destination_and_remaining_amount() {
    use crate::state::{
        ability::Actor,
        card::{DamageRecipient, DamageTransform},
    };
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Serra Angel", "Shock"]);
    let angel = game
        .scenario_force_battlefield(player, "Serra Angel", true)
        .unwrap();
    let dest = game.permanent_object(angel).unwrap();
    let shield = |amount, to| {
        Modification::replacement(ReplacementEffect::ModifyDamage {
            source: DamageSource::any(),
            recipient: DamageRecipient::player(Actor::You),
            kind: Default::default(),
            transform: DamageTransform::RedirectNext { amount, to },
        })
    };
    game.apply_continuous(
        None,
        player,
        [Affected::Player(player)],
        shield(3, RedirectTarget::Exact(dest)),
        EffectDuration::EndOfTurn,
    );
    hand_card(&mut game, player, "Shock");
    game.state.players[0].mana_pool.add(&Mana::parse("R"), None);
    game.scenario_refresh_priority().unwrap();
    for amount in [3, 1] {
        if amount == 1 {
            step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
            step_offer(&mut game, |a| {
                matches!(
                    a,
                    Action::ChooseTarget {
                        target: Target::Player(PlayerId(0)),
                        ..
                    }
                )
            });
            for _ in 0..2 {
                step_offer(&mut game, pass_priority);
            }
        }
        let expected = program(&(
            shield(amount, RedirectTarget::Selected),
            EffectDuration::EndOfTurn,
        ))
        .unwrap();
        check_views(&game, |input| {
            let sent = answers(input, "target").any(|edge| {
                input.nodes[edge.source].programs.contains(&expected)
                    && input.nodes[edge.target].definition == Some(game.state[dest].definition_id.0)
            });
            assert!(sent, "amount {amount}");
        });
    }
}

fn check_cold_views(env: &crate::agent::env::Env, check: impl Fn(&PolicyInput)) {
    use crate::agent::env::GameSnapshot;
    let json = env.snapshot().unwrap().to_replay_json().unwrap();
    let restored = GameSnapshot::from_replay_json(&json)
        .unwrap()
        .restore(Default::default())
        .unwrap();
    check_views(restored.game.as_ref().unwrap(), |input| {
        let live = project_for_player(
            env.game.as_ref().unwrap(),
            input.viewer,
            usize::MAX,
            input.card_frames,
        )
        .unwrap();
        assert_eq!(input, &live);
        check(input);
    });
}

fn check_emrakul_inspection(game: &Game, active: bool) {
    let [controller, owner] = [PlayerId(0), PlayerId(1)];
    let mut fork = game.fork_unobserved();
    fork.scenario_clear_hand(owner);
    let hand = hand_card(&mut fork, owner, "Island");
    let card = hand_card(&mut fork, owner, "Emrakul, the Promised End");
    let exiled = exile_card(&mut fork, card, true);
    fork.let_look_at_face_down(
        exiled,
        FaceDownViewer::Player(owner),
        None,
        Default::default(),
    );
    fork.refresh_priority_actions(owner);
    let chooser = if active { controller } else { owner };
    let space = fork.action_space().unwrap();
    assert_eq!(space.player, Some(chooser));
    assert!(space.actions.iter().all(|a| a.player() == owner));
    check_projections(&fork, |obs, input| {
        let sees = input.viewer == owner || active;
        let cards = if input.viewer == owner {
            &obs.agent_cards
        } else {
            &obs.opponent_cards
        };
        for (zone, object) in [(ZoneType::Hand, hand), (ZoneType::Exile, exiled)] {
            let definition = fork.state[object].definition_id.0;
            let expected = sees.then_some(definition);
            assert_eq!(
                cards
                    .iter()
                    .find(|c| c.zone == zone)
                    .map(|c| c.registry_key as u32),
                expected
            );
            assert_eq!(zone_definitions(input, zone), expected.as_slice());
        }
        assert_eq!(
            !obs.action_space.actions.is_empty(),
            input.viewer == chooser
        );
        assert_eq!(offers(input).next().is_some(), input.viewer == chooser);
    });
}

#[test]
fn player_control_and_extra_turn_after() {
    use crate::state::ability::{PlayerControlDuration, PlayerSelector};
    let mut env = replay_position(
        DecklistMode::Open,
        &["Emrakul, the Promised End"],
        &[],
        "Island",
        13,
    );
    let mut scheduled = false;
    let mut priorities = [false; 2];
    for _ in 0..120 {
        let game = env.game.as_ref().unwrap();
        let space = game.action_space().unwrap();
        let control = game.state.turn.player_controls.first();
        let active = control.is_some_and(|c| c.active);
        let ended = scheduled && control.is_none();
        let owner = space.actions[0].player();
        let priority = active && space.actions.iter().any(pass_priority);
        if (control.is_some() && !scheduled) || (priority && !priorities[owner.0]) || ended {
            if !scheduled || (priority && owner == PlayerId(1)) || ended {
                check_emrakul_inspection(game, active);
            }
            if !scheduled && !active {
                let mut fork = game.fork_unobserved();
                hand_card(&mut fork, PlayerId(1), "Island");
                let space = check_sampled_views(&fork, PlayerId(0));
                assert!(space.worlds().len() > 1);
                assert!(Observation::for_player(&fork, PlayerId(0))
                    .opponent_cards
                    .iter()
                    .all(|c| c.zone != ZoneType::Hand));
            }
            if priority {
                assert_eq!(space.player, Some(PlayerId(0)));
                priorities[owner.0] = true;
            }
            check_cold_views(&env, |input| {
                let affected = input.nodes.iter().position(|node| {
                    matches!(&node.data, NodeData::Player(p) if (p.is_viewer == 1) == (input.viewer == PlayerId(1)))
                }).unwrap();
                let effects: Vec<_> = links(input, EdgeKind::Affects.word())
                    .into_iter()
                    .filter(|&(_, target)| target == affected)
                    .collect();
                if ended {
                    assert!(effects.is_empty());
                    return;
                }
                let [(source, _)] = effects[..] else {
                    panic!("{effects:?}")
                };
                let node = &input.nodes[source];
                assert!(
                    matches!(&node.data, NodeData::Effect(e) if (e.viewer_controls == 1) == (input.viewer == PlayerId(0)))
                );
                let mut expected = program(&Effect::ControlPlayer {
                    player: PlayerSelector::Target(None),
                    duration: PlayerControlDuration::NextTurn,
                    extra_turn_after: !active,
                })
                .unwrap();
                if active {
                    expected.push(TextTerm::PlayerControlActive.word());
                }
                assert_eq!(node.programs, [expected]);
                assert_eq!(
                    input.nodes[affected]
                        .programs
                        .contains(&fact(TextTerm::ExtraTurn, number(1))),
                    active
                );
                if priority {
                    assert_eq!(
                        answers(input, "player")
                            .any(|edge| edge.source == input.ask.holder && edge.target == affected),
                        input.viewer == PlayerId(0) && owner == PlayerId(1)
                    );
                }
            });
            if ended {
                assert_eq!(priorities, [true, true]);
                assert_eq!(game.active_player(), PlayerId(1));
                return;
            }
            scheduled = true;
        }
        let slot = space
            .actions
            .iter()
            .position(|a| {
                matches!(
                    a,
                    Action::CastSpell { .. }
                        | Action::ChooseTarget {
                            target: Target::Player(PlayerId(1)),
                            ..
                        }
                ) || pass_priority(a)
            })
            .unwrap_or(0);
        env.step(slot as i64).unwrap();
    }
    panic!("did not reach the compensating turn");
}

#[test]
fn player_control_preserves_schedule_order_and_duration() {
    use crate::{
        flow::turn::PlayerControl,
        state::ability::{PlayerControlDuration, PlayerSelector},
    };
    let mut game = priority_fixture(&[]);
    let durations = [
        PlayerControlDuration::NextCombat,
        PlayerControlDuration::NextTurn,
    ];
    for duration in durations {
        game.state.push_player_control(PlayerControl {
            player: PlayerId(1),
            controller: PlayerId(0),
            duration,
            active: false,
            extra_turn_after: false,
        });
    }
    game.scenario_refresh_priority().unwrap();
    check_views(&game, |input| {
        let links = links(input, EdgeKind::Affects.word());
        assert_eq!(links.len(), 2);
        for ((source, _), duration) in links.into_iter().zip(durations) {
            assert_eq!(
                input.nodes[source].programs,
                [program(&Effect::ControlPlayer {
                    player: PlayerSelector::Target(None),
                    duration,
                    extra_turn_after: false,
                })
                .unwrap()]
            );
        }
    });
}

/// CR 601.2i: a name cast twice appears twice, so a second cast of the same
/// name differs from the first in the policy input.
#[test]
fn a_twice_cast_name_repeats_in_the_player_programs() {
    use crate::{
        cards::tokens::TokenKind,
        flow::history_reads::PlayerHistoryFact,
        state::{ability::HistoryTurn, game_object::PlayerId},
    };
    use std::sync::Arc;

    let mut game = priority_fixture(&[]);
    let seat = PlayerId(0);
    let island = default_content_pack().definition_id("Island").unwrap();
    let cast_named = |game: &Game| {
        let mut programs = Vec::new();
        runtime_facts::player_programs(
            game,
            seat,
            PlayerHistoryFact::Bent.reader(HistoryTurn::ThisTurn),
            &mut programs,
        )
        .unwrap();
        let wanted = vec![
            TextTerm::CastNamed.word(),
            (TokenKind::DefinitionRef as u16, island.0 as i32),
        ];
        programs.iter().filter(|text| **text == wanted).count()
    };
    assert_eq!(cast_named(&game), 0);
    Arc::make_mut(&mut game.state.turn.casts).record_name(seat, "Island");
    assert_eq!(cast_named(&game), 1);
    Arc::make_mut(&mut game.state.turn.casts).record_name(seat, "Island");
    assert_eq!(cast_named(&game), 2);
    Arc::make_mut(&mut game.state.turn.casts).record_name(seat, "Island");
    assert_eq!(cast_named(&game), 2, "the count saturates at two");
}

#[test]
fn duplicator_waiting_trigger_projects_the_ceased_token_it_remembers() {
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Esoteric Duplicator"]);
    game.scenario_force_battlefield(player, "Esoteric Duplicator", true)
        .unwrap();
    for _ in 0..4 {
        game.scenario_force_battlefield(player, "Island", true)
            .unwrap();
    }
    game.create_token("token.clue", player).unwrap();
    game.scenario_refresh_priority().unwrap();
    step_offer(&mut game, |a| matches!(a, Action::ActivateAbility { .. }));
    for _ in 0..40 {
        if !game.state.delayed_triggers.is_empty() {
            break;
        }
        let pay = game
            .action_space()
            .unwrap()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. }));
        step_offer(&mut game, |a| {
            if pay {
                matches!(a, Action::PayCost { .. })
            } else {
                pass_priority(a)
            }
        });
    }
    let waiting = &game.state.delayed_triggers[0];
    assert!(!waiting.remembered.is_empty());
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        let edge = answers(&input, "remembered").next().unwrap();
        assert!(input.nodes[edge.target].definition.is_some());
    }
}

/// CR 603.2h: a spent "triggers only once" ability reaches the policy input
/// as one `spent_trigger` fact on its source, and only once it is spent.
#[test]
fn spent_once_trigger_reaches_the_policy_input() {
    use crate::state::ability::{AbilitySet, AbilitySlot};
    let mut game = priority_fixture(&["Jet Collector"]);
    let collector = game
        .scenario_force_battlefield(PlayerId(0), "Jet Collector", true)
        .unwrap();
    game.scenario_refresh_priority().unwrap();
    let object = game.permanent_object(collector).unwrap();
    let face = game.state[object].definition_id;
    let spent_facts = |game: &Game, card_frames: bool| {
        let input = admitted_input(game, card_frames);
        input
            .nodes
            .iter()
            .flat_map(|node| &node.programs)
            .filter(|entry| entry.first() == Some(&TextTerm::SpentTrigger.word()))
            .count()
    };
    for card_frames in [false, true] {
        assert_eq!(spent_facts(&game, card_frames), 0);
    }
    game.state.permanents[collector]
        .as_mut()
        .unwrap()
        .spend_trigger((AbilitySet::Printed(face), AbilitySlot::Triggered(0)));
    for card_frames in [false, true] {
        assert_eq!(spent_facts(&game, card_frames), 1);
    }
}

/// CR 614.9: Harm's Way's controller divides its shield among two identical
/// Ogres; the prompt projects for the acting seat only, in both card-frame
/// layouts, and the Ogres stay distinct rows.
#[test]
fn harms_way_allocation_projects_to_its_controller_only() {
    let [caster, shield] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture(&["Pyroclasm", "Gray Ogre", "Gray Ogre", "Harm's Way"]);
    let ogres: Vec<_> = (0..2)
        .map(|_| {
            let permanent = game
                .scenario_force_battlefield(shield, "Gray Ogre", true)
                .unwrap();
            game.permanent_object(permanent).unwrap()
        })
        .collect();
    let pyroclasm = hand_card(&mut game, caster, "Pyroclasm");
    game.state
        .mana_pool_mut(caster)
        .add(&Mana::parse("1R"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == pyroclasm),
    );
    step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    hand_card(&mut game, shield, "Harm's Way");
    game.state
        .mana_pool_mut(shield)
        .add(&Mana::parse("W"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Player(p), .. } if *p == caster),
    );
    for _ in 0..6 {
        let space = game.action_space().unwrap();
        if space
            .actions
            .iter()
            .any(|a| matches!(a, Action::SelectCard { .. }))
        {
            let named = |game: &Game, object: ObjectId| game.state[object].name == "Pyroclasm";
            let slot = space
                .actions
                .iter()
                .position(
                    |a| matches!(a, Action::SelectCard { object, .. } if named(&game, *object)),
                )
                .unwrap_or_else(|| panic!("Pyroclasm not offered: {space:?}"));
            game.step(slot).unwrap();
            continue;
        }
        if matches!(
            game.state.suspended_decision.as_ref().map(|s| &s.decision),
            Some(Decision::AllocateRedirection(_))
        ) {
            break;
        }
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    assert!(
        matches!(
            game.state.suspended_decision.as_ref().map(|s| &s.decision),
            Some(Decision::AllocateRedirection(_))
        ),
        "{:?}",
        game.action_space()
    );
    game.publish_action_space(game.suspended_decision_action_space().unwrap());
    // compatibility: remove in 0.5.0 (v61 suspended allocation)
    assert_eq!(
        blake3::hash(&serde_json::to_vec(&game.state.suspended_decision).unwrap()).to_string(),
        "4a0211ac9b326a926701bdb492ca2e807643f641d3284044b7b96b6060ed130b"
    );
    let definition = game.state[ogres[0]].definition_id.0;

    for card_frames in [false, true] {
        let input = project_for_player(&game, shield, usize::MAX, card_frames)
            .unwrap()
            .admit()
            .unwrap();
        assert_eq!(offers(&input).count(), 3, "frames={card_frames}");
        let ask = ask_text(&input);
        assert!(
            ask.contains(&EventWord::Damage.word())
                && ask.contains(&(TokenKind::Integer as u16, 2)),
            "the prompt names the damage and its amount: {ask:?}, frames={card_frames}"
        );
        let incoming = answers(&input, "damage")
            .filter(|edge| edge.literal == [(TokenKind::Integer as u16, 2)])
            .count();
        assert_eq!(
            incoming, 2,
            "one incoming damage edge per Ogre, frames={card_frames}"
        );
        let rows = input
            .nodes
            .iter()
            .filter(|node| {
                node.definition == Some(definition)
                    && matches!(&node.data, NodeData::Object(data) if data.zone == ZoneType::Battlefield as i32 + 1)
            })
            .count();
        assert_eq!(
            rows, 2,
            "identical Ogres stay distinct, frames={card_frames}"
        );

        let waiting = project_for_player(&game, caster, usize::MAX, card_frames)
            .unwrap()
            .admit()
            .unwrap();
        assert_eq!(offers(&waiting).count(), 0, "frames={card_frames}");
    }
}

/// CR 702.174d: a Food gift is named on the promise decision, recorded on the
/// stack spell for both viewers and both policy layouts, and the Food the
/// opponent creates is a real, activatable Food.
#[test]
fn a_food_gift_projects_to_every_consumer_and_the_food_activates() {
    use crate::state::{card::GiftKind, stack_object::StackObject};
    let [caster, opponent] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture(&["Crumb and Get It", "Gray Ogre"]);
    let spell = hand_card(&mut game, caster, "Crumb and Get It");
    let ogre = game
        .scenario_force_battlefield(caster, "Gray Ogre", true)
        .unwrap();
    *game.state.mana_pool_mut(caster) = Mana::parse("W").into();
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == spell),
    );
    let context = game.decision_context(caster).unwrap();
    assert!(
        context.instruction.contains("a Food"),
        "{}",
        context.instruction
    );
    step_offer(&mut game, |a| matches!(a, Action::PayCost { .. }));
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == ogre),
    );
    while !matches!(game.state.stack_objects.last(), Some(StackObject::Spell(_))) {
        step_offer(&mut game, |_| true);
    }
    let Some(StackObject::Spell(on_stack)) = game.state.stack_objects.last() else {
        panic!("Crumb and Get It should be on the stack");
    };
    assert_eq!(
        on_stack.announced_costs.gift_promised(),
        Some(GiftKind::Food)
    );
    for viewer in [caster, opponent] {
        let observation = Observation::for_player(&game, viewer);
        let seen = observation.stack_objects.last().unwrap();
        assert_eq!(seen.gift_recipient, Some(opponent.0 as i32));
        for card_frames in [false, true] {
            let input = project_for_player(&game, viewer, usize::MAX, card_frames).unwrap();
            input.admit().unwrap();
        }
    }
    while !game.stack_is_empty() {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    let food = game
        .iter_battlefield_permanents(opponent)
        .find(|&p| {
            game.state[game.permanent_object(p).unwrap()]
                .name
                .contains("Food")
        })
        .expect("the promised opponent creates a Food");
    while !game.can_cast_sorceries(opponent) {
        step_offer(&mut game, |a| {
            matches!(
                a,
                Action::PassPriority { .. } | Action::DeclareAttacker { attack: None, .. }
            )
        });
    }
    *game.state.mana_pool_mut(opponent) = Mana::parse("2").into();
    game.scenario_refresh_priority().unwrap();
    let life = game.state.players[opponent.0].life;
    step_offer(
        &mut game,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == food),
    );
    while !game.stack_is_empty() || game.state.players[opponent.0].life == life {
        step_offer(&mut game, |a| {
            matches!(a, Action::PassPriority { .. } | Action::PayCost { .. })
        });
    }
    assert_eq!(game.state.players[opponent.0].life, life + 3);
}

/// CR 601.2a, 613.1d: a creature spell is typed by whoever casts it, so a card
/// the opponent owns, cast by Leyline's controller, gains the chosen type.
#[test]
fn leyline_of_transformation_types_a_foreign_cast_by_its_caster() {
    use crate::state::permanent::ValueChoice;
    let mut game = priority_fixture(&["Leyline of Transformation", "Gray Ogre"]);
    let enemy_ogre = hand_card(&mut game, PlayerId(1), "Gray Ogre");
    hand_card(&mut game, PlayerId(0), "Leyline of Transformation");
    let leyline = game
        .scenario_force_battlefield(PlayerId(0), "Leyline of Transformation", true)
        .unwrap();
    game.state.permanents[leyline].as_mut().unwrap().chosen =
        Some(ValueChoice::CreatureType("Ally".into()).into());
    game.scenario_refresh_priority().unwrap();
    assert!(game.spell_creature_types(enemy_ogre, None).is_empty());
    assert_eq!(
        game.spell_creature_types(enemy_ogre, Some(PlayerId(0))),
        ["Ally"]
    );
    assert!(game
        .spell_creature_types(enemy_ogre, Some(PlayerId(1)))
        .is_empty());
}

/// CR 613.1d: a disclosed creature card in hand carries the type Leyline of
/// Transformation adds, in both card-frame layouts, and the opponent's does not.
#[test]
fn leyline_of_transformation_types_a_hand_creature_in_policy_input() {
    use crate::state::permanent::ValueChoice;
    let mut game = priority_fixture(&["Leyline of Transformation", "Gray Ogre"]);
    let ogre = hand_card(&mut game, PlayerId(0), "Gray Ogre");
    let enemy_ogre = hand_card(&mut game, PlayerId(1), "Gray Ogre");
    let leyline = game
        .scenario_force_battlefield(PlayerId(0), "Leyline of Transformation", true)
        .or_else(|_| {
            hand_card(&mut game, PlayerId(0), "Leyline of Transformation");
            game.scenario_force_battlefield(PlayerId(0), "Leyline of Transformation", true)
        })
        .unwrap();
    game.state.permanents[leyline].as_mut().unwrap().chosen =
        Some(ValueChoice::CreatureType("Ally".into()).into());
    game.scenario_refresh_priority().unwrap();
    let ally = fact(
        TextTerm::EffectiveSubtypes,
        program(&["Ogre", "Ally"]).unwrap(),
    );
    let ogre_only = fact(TextTerm::EffectiveSubtypes, program(&["Ogre"]).unwrap());
    assert!(game.effective_off_battlefield_subtypes(ogre).is_some());
    assert!(game
        .effective_off_battlefield_subtypes(enemy_ogre)
        .is_none());
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        let typed = input
            .nodes
            .iter()
            .filter(|node| node.programs.contains(&ally))
            .count();
        assert!(
            typed >= 1,
            "card_frames={card_frames}: hand Ogre is an Ally"
        );
        assert!(
            !input
                .nodes
                .iter()
                .any(|node| node.programs.contains(&ogre_only)),
            "card_frames={card_frames}: no creature card is typed without the Ally"
        );
    }
}

#[test]
fn spending_a_grant_reorders_distinct_alternative_costs() {
    use crate::{
        flow::game::{CastAlternative, CastChoices},
        state::{
            ability::{AbilityKey, AbilitySet, AbilitySlot, Actor},
            card::AlternativeCost,
            cost_modification::CastOrigin,
        },
    };
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Gray Ogre"]);
    let ogre = hand_card(&mut game, player, "Gray Ogre");
    let id = game
        .scenario_force_battlefield(player, "Island", true)
        .unwrap();
    let source = game.permanent_object(id).unwrap();
    let cost = |price| AlternativeCost::WebSlinging(ManaCost::parse(price));
    game.state[source].statics = ["{R}", "{G}", "{R}", "{R}"]
        .map(|price| StaticAbility::SpellsHaveAlternative {
            who: Actor::You,
            predicate: Default::default(),
            origin: CastOrigin::Any,
            once_each_turn: true,
            cost: Box::new(cost(price)),
        })
        .into();
    let cast = CastChoices::default();
    let at = |game: &Game, index| {
        game.chosen_alternative(
            ogre,
            &cast
                .clone()
                .choose_alternative(CastAlternative::Cost(index))
                .unwrap(),
        )
    };
    assert_eq!(
        game.alternative_costs(ogre, &cast),
        [cost("{R}"), cost("{G}")]
    );
    let key = |slot| AbilityKey {
        source,
        set: AbilitySet::Printed(game.state[source].definition_id),
        slot: AbilitySlot::Static(slot),
    };
    let keys = [0, 2, 3].map(key);
    for key in keys {
        game.state.turn.ability_uses_this_turn.insert(key, 1);
        assert_eq!(at(&game, 0), Some(cost("{G}")));
        assert_eq!(at(&game, 1), (key != keys[2]).then(|| cost("{R}")));
        assert_eq!(at(&game, 2), None);
    }
}

/// CR 118.9: a spent once-each-turn static (Warped Space) projects as
/// `AbilityTriggered` on its own Room only, in both card-frame layouts.
#[test]
fn spent_warped_space_projects_on_its_own_room_in_policy_input() {
    use crate::state::ability::{AbilityKey, AbilitySet, AbilitySlot};
    use crate::state::permanent::Designation;
    const FOYER: &str = "Charred Foyer // Warped Space";
    let mut game = priority_fixture(&[FOYER]);
    let mut rooms = Vec::new();
    for seat in [PlayerId(0), PlayerId(1)] {
        hand_card(&mut game, seat, FOYER);
        let id = game.scenario_force_battlefield(seat, FOYER, true).unwrap();
        game.state.permanents[id]
            .as_mut()
            .unwrap()
            .set_designation(Designation::RightDoorUnlocked, true);
        rooms.push(id);
    }
    let key_of = |game: &Game, id: crate::state::game_object::PermanentId| {
        let object = game.state.permanents[id].as_ref().unwrap().object;
        let index = game
            .characteristics(id)
            .static_abilities
            .iter()
            .position(|ability| {
                matches!(
                    ability,
                    StaticAbility::SpellsHaveAlternative {
                        once_each_turn: true,
                        ..
                    }
                )
            })
            .expect("Warped Space is a functioning static");
        AbilityKey {
            source: object,
            set: AbilitySet::Printed(game.state[object].definition_id),
            slot: AbilitySlot::Static(index),
        }
    };
    let spent = |input: &PolicyInput| {
        input
            .nodes
            .iter()
            .filter(|node| {
                node.programs
                    .iter()
                    .any(|entry| entry.first() == Some(&TextTerm::AbilityTriggered.word()))
            })
            .count()
    };
    game.scenario_refresh_priority().unwrap();
    for card_frames in [false, true] {
        assert_eq!(spent(&admitted_input(&game, card_frames)), 0);
    }
    let first = key_of(&game, rooms[0]);
    game.state.turn.ability_uses_this_turn.insert(first, 1);
    game.scenario_refresh_priority().unwrap();
    for card_frames in [false, true] {
        assert_eq!(
            spent(&admitted_input(&game, card_frames)),
            1,
            "{card_frames}"
        );
    }
    let second = key_of(&game, rooms[1]);
    game.state.turn.ability_uses_this_turn.insert(second, 1);
    game.scenario_refresh_priority().unwrap();
    for card_frames in [false, true] {
        assert_eq!(
            spent(&admitted_input(&game, card_frames)),
            2,
            "{card_frames}"
        );
    }
}

/// CR 708.5: Found Footage's controller sees the opponent's face-down
/// creature's definition in both card-frame layouts; the permission is not
/// symmetric and ends when the artifact leaves. (With two seats a turn
/// controller's shared view, CR 724.4, adds no viewer: the controlled seat is
/// either the Footage owner, who already sees it, or the manifest's owner.)
#[test]
fn found_footage_exposes_the_opponents_face_down_creature_to_its_controller() {
    let mut game = priority_fixture(&["Found Footage", "Gray Ogre"]);
    let footage_owner = PlayerId(0);
    let hidden_owner = PlayerId(1);
    let ogre = hand_card(&mut game, hidden_owner, "Gray Ogre");
    let ogre_definition = game.state[ogre].definition_id.0 as u32;
    hand_card(&mut game, footage_owner, "Found Footage");
    let footage = game
        .scenario_force_battlefield(footage_owner, "Found Footage", true)
        .unwrap();
    game.manifest(ogre, hidden_owner);
    game.scenario_refresh_priority().unwrap();
    let seen = |game: &Game, viewer: PlayerId, card_frames: bool| {
        let input = project_for_player(game, viewer, usize::MAX, card_frames)
            .unwrap()
            .admit()
            .unwrap();
        let faces: Vec<_> = input
            .nodes
            .iter()
            .filter(|node| matches!(&node.data, NodeData::Object(data) if data.face_down == 1))
            .map(|node| node.definition)
            .collect();
        assert_eq!(faces.len(), 1, "one face-down creature");
        faces[0]
    };
    let mut gone = game.clone();
    let object = gone.state.permanents[footage].as_ref().unwrap().object;
    gone.move_object(object, ZoneType::Graveyard);
    gone.scenario_refresh_priority().unwrap();
    for card_frames in [false, true] {
        let with = seen(&game, footage_owner, card_frames);
        assert_eq!(with, Some(ogre_definition), "frames={card_frames}");
        assert_eq!(seen(&gone, footage_owner, card_frames), None);
    }
}

/// CR 701.20a: a creature card revealed to pay Monstrous Emergence stays
/// public while the spell is on the stack: the opponent's input shows it
/// answering the stacked spell as `Revealed`, and a determinized hidden world
/// keeps that card in the revealer's hand.
#[test]
fn revealed_cost_card_stays_public_and_pinned_while_the_spell_is_on_the_stack() {
    let mut game = priority_fixture_with_decklists(
        &["Monstrous Emergence", "Hill Giant", "Gray Ogre"],
        DecklistMode::Open,
    );
    let spell = hand_card(&mut game, PlayerId(0), "Monstrous Emergence");
    let giant = hand_card(&mut game, PlayerId(0), "Hill Giant");
    game.scenario_force_battlefield(PlayerId(1), "Gray Ogre", true)
        .unwrap();
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse("GG"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == spell),
    );
    step_offer(&mut game, |a| matches!(a, Action::ChooseTarget { .. }));
    step_offer(
        &mut game,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == giant),
    );
    assert!(game.pending_public_objects().contains(&giant));
    assert_eq!(game.state.zones.zone_of(giant), Some(ZoneType::Hand));
    for card_frames in [false, true] {
        let input = project_for_player(&game, PlayerId(1), 64, card_frames)
            .unwrap()
            .admit()
            .unwrap();
        let [edge] = answers(&input, "revealed").collect::<Vec<_>>()[..] else {
            panic!("expected one reveal for card_frames={card_frames}");
        };
        assert_eq!(
            input.nodes[edge.target].definition,
            Some(game.state[giant].definition_id.0)
        );
    }
    for fork in [game.fork_observed(), game.fork_unobserved()] {
        assert!(fork.pending_public_objects().contains(&giant));
        assert_eq!(fork.state.zones.zone_of(giant), Some(ZoneType::Hand));
    }
    let mut world = game.clone();
    world.determinize(PlayerId(1), 7).unwrap();
    assert_eq!(world.state.zones.zone_of(giant), Some(ZoneType::Hand));
    assert_eq!(
        world.state[giant].definition_id,
        game.state[giant].definition_id
    );
}

#[test]
fn pawprint_modes_project_remaining_budget_and_weights_in_both_layouts() {
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Season of Weaving"]);
    let spell = hand_card(&mut game, player, "Season of Weaving");
    *game.state.mana_pool_mut(player) = Mana::parse("4UU").into();
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == spell),
    );
    assert_eq!(
        game.action_space().unwrap().kind,
        crate::agent::action::ActionSpaceKind::Modal
    );
    for frames in [false, true] {
        let input = admitted_input(&game, frames);
        assert_eq!(input.ask.remaining, Some(5), "frames={frames}");
    }
    step_offer(&mut game, |a| {
        matches!(a, Action::ChooseMode { mode: 0, .. })
    });
    for frames in [false, true] {
        let input = admitted_input(&game, frames);
        assert_eq!(input.ask.remaining, Some(4), "frames={frames}");
        assert_eq!(
            offers(&input).count(),
            game.action_space().unwrap().actions.len()
        );
        // CR 700.2i: the announced spell carries the mode already chosen.
        let chosen: Vec<_> = input.nodes[input.ask.holder]
            .programs
            .iter()
            .filter(|p| p[0] == TextTerm::ChosenMode.word())
            .collect();
        assert_eq!(
            chosen,
            vec![&vec![
                TextTerm::ChosenMode.word(),
                (TokenKind::Integer as u16, 0)
            ]],
            "frames={frames}"
        );
        // Every mode bullet leads with its {P} weight.
        let weights: Vec<_> = offers(&input).take(3).map(|edge| edge.literal[0]).collect();
        assert_eq!(
            weights,
            [1, 2, 3].map(|n| (TokenKind::Integer as u16, n)),
            "frames={frames}"
        );
    }
    // The fork replays the same remaining budget from the same commitments.
    let fork = game.fork_unobserved();
    assert_eq!(
        admitted_input(&fork, true).ask.remaining,
        admitted_input(&game, true).ask.remaining
    );
}

#[test]
fn simian_spirit_guide_stays_private_until_exiled_for_mana_tithe() {
    let [payer, viewer] = [PlayerId(0), PlayerId(1)];
    let tax = |hidden: &str| {
        let mut game = priority_fixture(&["Lightning Bolt", "Mana Tithe", "Simian Spirit Guide"]);
        let bolt = hand_card(&mut game, payer, "Lightning Bolt");
        let tithe = hand_card(&mut game, payer, "Mana Tithe");
        game.state
            .mana_pool_mut(payer)
            .add(&Mana::parse("RW"), None);
        game.scenario_refresh_priority().unwrap();
        for spell in [bolt, tithe] {
            step_offer(
                &mut game,
                |a| matches!(a, Action::CastSpell { object, .. } if *object == spell),
            );
            step_offer(&mut game, |a| {
                matches!(a, Action::ChooseTarget { target, .. }
                if (*target == Target::Player(viewer) && spell == bolt)
                || (matches!(target, Target::StackSpell(_)) && spell == tithe))
            });
        }
        let card = hand_card(&mut game, payer, hidden);
        for _ in 0..2 {
            step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
        }
        (game, card)
    };
    let waiting = |game: &Game, frames| {
        project_for_player(game, viewer, 64, frames)
            .unwrap()
            .admit()
            .unwrap()
    };
    let (mut game, guide) = tax("Simian Spirit Guide");
    let (mut control, _) = tax("Island");
    let definition = game.state[guide].definition_id.catalog_id().unwrap().0;
    let slot = game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .position(|a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == guide))
        .unwrap();
    let compare = |left: &Game, right: &Game| {
        assert_eq!(
            Observation::for_player(left, viewer).to_json(),
            Observation::for_player(right, viewer).to_json()
        );
        for frames in [false, true] {
            assert_eq!(waiting(left, frames), waiting(right, frames));
        }
    };
    compare(&game, &control);
    for frames in [false, true] {
        let acting = admitted_input(&game, frames);
        let offer = offers(&acting)
            .find(|edge| edge.offered == Some(slot))
            .unwrap();
        assert_eq!(acting.nodes[offer.target].definition, Some(definition));
        assert!(offer.literal.contains(&TextTerm::ActivateAbility.word()));
        assert!(!zone_definitions(&waiting(&game, frames), ZoneType::Hand).contains(&definition));
    }
    let mut declined = game.clone();
    for branch in [&mut declined, &mut control] {
        step_offer(branch, |a| matches!(a, Action::Decline { .. }));
    }
    compare(&declined, &control);
    game.step(slot).unwrap();
    assert!(Observation::for_player(&game, viewer)
        .to_json()
        .contains("Simian Spirit Guide"));
    for frames in [false, true] {
        assert!(zone_definitions(&waiting(&game, frames), ZoneType::Exile).contains(&definition));
    }
}

/// "Collect evidence X" (CR 701.59a) is a `ChoosePaymentX` whose X is exiled
/// mana value rather than mana: the ask carries the evidence cost, and every
/// offer (each X and the decline) projects under both card-frame layouts.
#[test]
fn collect_evidence_x_choice_projects_the_evidence_cost() {
    use crate::flow::decision::Decision;
    use crate::state::ability::PaymentCost;

    let player = PlayerId(0);
    let mut game = priority_fixture(&["Incinerator of the Guilty", "Gray Ogre", "Lightning Bolt"]);
    game.scenario_force_battlefield(player, "Incinerator of the Guilty", true)
        .unwrap();
    for name in ["Gray Ogre", "Lightning Bolt"] {
        let card = hand_card(&mut game, player, name);
        game.move_object(card, ZoneType::Graveyard);
    }
    game.scenario_refresh_priority().unwrap();
    let attack = |a: &Action| {
        matches!(
            a,
            Action::DeclareAttacker {
                attack: Some(_),
                ..
            }
        )
    };
    let pass = |a: &Action| {
        matches!(
            a,
            Action::PassPriority { .. } | Action::DeclareAttacker { attack: None, .. }
        )
    };
    for _ in 0..64 {
        if matches!(
            game.state.suspended_decision.as_ref().map(|s| &s.decision),
            Some(Decision::ChoosePaymentX {
                kind: PaymentXKind::CollectEvidence,
                ..
            })
        ) {
            break;
        }
        if game.action_space().unwrap().actions.iter().any(attack) {
            step_offer(&mut game, attack);
        } else {
            step_offer(&mut game, pass);
        }
    }
    assert!(matches!(
        game.state.suspended_decision.as_ref().map(|s| &s.decision),
        Some(Decision::ChoosePaymentX {
            kind: PaymentXKind::CollectEvidence,
            ..
        })
    ));
    let offered = game.action_space().unwrap().actions.len();
    assert_eq!(offered, 6, "X = 0..=4 plus decline");
    for frames in [false, true] {
        let input = admitted_input(&game, frames);
        assert_eq!(offers(&input).count(), offered);
        let evidence = program(&PaymentCost::CollectEvidenceX).unwrap();
        let mana = program(&PaymentCost::Mana(Default::default())).unwrap();
        assert_ne!(evidence, mana);
        assert!(ask_text(&input).ends_with(&evidence));
        assert!(!ask_text(&input).ends_with(&mana));
        let waiting = project_for_player(&game, PlayerId(1), 64, frames).unwrap();
        assert_eq!(offers(&waiting).count(), 0);
        assert_eq!(waiting.ask.remaining, None);
    }
}

#[test]
fn turn_face_up_x_projects_to_both_seats_and_the_policy_input() {
    use crate::agent::observation::Observation;
    let mut game = priority_fixture(&["Aurelia's Vindicator"]);
    let player = PlayerId(0);
    let card = game
        .state
        .zones
        .zone_objects(ZoneType::Library, player)
        .iter()
        .copied()
        .find(|&object| game.state[object].name == "Aurelia's Vindicator")
        .unwrap();
    let object = game.cloak(card, player);
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse("5W"), None);
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::TurnFaceUp { object: o, .. } if *o == object),
    );
    assert!(matches!(
        game.pending_choice,
        Some(crate::flow::game::PendingChoice::TurnFaceUpX { .. })
    ));
    let announced = game.state[object].id.0 as i32;
    let mine = Observation::for_player(&game, player);
    assert_eq!(mine.action_space.focus, [announced]);
    assert_eq!(mine.action_space.actions.len(), 3);
    // The waiting seat sees neither the offers nor the focus.
    let theirs = Observation::for_player(&game, PlayerId(1));
    assert!(theirs.action_space.actions.is_empty());
    assert!(theirs.action_space.focus.is_empty());
    // The announced turn-up shows the card to both seats while X is chosen
    // (CR 702.168e).
    let definition = default_content_pack()
        .definition_id("Aurelia's Vindicator")
        .unwrap();
    let [permanent] = theirs.opponent_permanents.as_slice() else {
        panic!("the cloaked permanent is the only opposing permanent");
    };
    assert_eq!(permanent.registry_key, definition.0 as i32);
    project(&game).unwrap().admit().unwrap();
    step_offer(&mut game, |a| {
        matches!(a, Action::ChooseMode { mode: 2, .. })
    });
    assert!(!game.state[object].is_face_down());
    assert!(Observation::for_player(&game, PlayerId(1))
        .to_json()
        .contains("Aurelia's Vindicator"));
}

#[test]
fn turn_face_up_x_survives_cold_replay_in_both_policy_layouts() {
    use crate::{
        agent::env::{Env, GameSnapshot, RestoreOptions},
        flow::state_edit::{CardDestination, GameStateEdit},
    };

    fn slot(env: &Env, matches: impl Fn(&Action) -> bool) -> Option<usize> {
        env.game
            .as_ref()?
            .action_space()?
            .actions
            .iter()
            .position(matches)
    }
    fn drain_taps(env: &mut Env, limit: usize) {
        for _ in 0..limit {
            let Some(tap) = slot(env, |a| matches!(a, Action::TapForMana { .. })) else {
                break;
            };
            env.step(tap as i64).unwrap();
        }
    }

    let deck = BTreeMap::from([
        ("Plains".to_owned(), 36),
        ("Aurelia's Vindicator".to_owned(), 4),
    ]);
    let mut setup = GameSetup::from(vec![
        PlayerConfig::new("caster", deck.clone()),
        PlayerConfig::new("opponent", deck),
    ]);
    setup.mana_payment = [ManaPayment::Auto; 2];
    let mut env = Env::new(811, false, false);
    env.reset(setup).unwrap();
    env.step(0).unwrap();
    env.step(0).unwrap();
    let mut edits = vec![
        GameStateEdit::ClearHand { player: 0 },
        GameStateEdit::MoveCard {
            player: 0,
            name: "Aurelia's Vindicator".into(),
            zone: None,
            to: CardDestination::Hand,
        },
    ];
    edits.extend((0..10).map(|_| GameStateEdit::MoveToBattlefield {
        player: 0,
        name: "Plains".into(),
        zone: None,
        controller: None,
        ready: true,
        tapped: false,
        attached_to: None,
    }));
    env.edit_game_state(edits).unwrap();
    for _ in 0..10 {
        if let Some(cast) = slot(&env, |a| {
            matches!(
                a,
                Action::CastSpell {
                    profile: SpellProfile::FaceDown,
                    ..
                }
            )
        }) {
            env.step(cast as i64).unwrap();
            break;
        }
        let pass = slot(&env, pass_priority).unwrap();
        env.step(pass as i64).unwrap();
    }
    drain_taps(&mut env, 3);
    for _ in 0..4 {
        if slot(&env, |a| matches!(a, Action::TurnFaceUp { .. })).is_some() {
            break;
        }
        let pass = slot(&env, pass_priority).unwrap();
        env.step(pass as i64).unwrap();
    }
    let turn = slot(&env, |a| matches!(a, Action::TurnFaceUp { .. })).unwrap();
    env.step(turn as i64).unwrap();
    assert!(matches!(
        env.game.as_ref().unwrap().pending_choice,
        Some(crate::flow::game::PendingChoice::TurnFaceUpX { .. })
    ));

    let json = env.snapshot().unwrap().to_replay_json().unwrap();
    let mut restored = GameSnapshot::from_replay_json(&json)
        .unwrap()
        .restore(RestoreOptions::default())
        .unwrap();
    for frames in [false, true] {
        assert_eq!(
            env.policy_input(64, frames).unwrap(),
            restored.policy_input(64, frames).unwrap()
        );
    }
    for branch in [&mut env, &mut restored] {
        let two = slot(branch, |a| matches!(a, Action::ChooseMode { mode: 2, .. })).unwrap();
        branch.step(two as i64).unwrap();
        drain_taps(branch, 6);
    }
    assert_eq!(
        env.state_digest().unwrap(),
        restored.state_digest().unwrap()
    );
    for frames in [false, true] {
        assert_eq!(
            env.policy_input(64, frames).unwrap(),
            restored.policy_input(64, frames).unwrap()
        );
    }
}

/// Lumbering Laundry (CR 708.5, 611.2c): the activator's look shows the
/// definition of an opponent's face-down creature in both frame layouts, the
/// opponent never learns they looked, `determinize` pins the seen card during
/// the turn, and the look ends at cleanup.
#[test]
fn lumbering_laundry_look_shows_the_face_down_creature_until_cleanup() {
    let [looker, owner] = [PlayerId(0), PlayerId(1)];
    let mut game =
        priority_fixture_with_decklists(&["Lumbering Laundry", "Gray Ogre"], DecklistMode::Open);
    let laundry = game
        .scenario_force_battlefield(looker, "Lumbering Laundry", true)
        .unwrap();
    let ogre = hand_card(&mut game, owner, "Gray Ogre");
    let ogre_definition = game.state[ogre].definition_id.0;
    game.manifest(ogre, owner);
    game.scenario_refresh_priority().unwrap();

    let seen_definitions = |game: &Game, viewer: PlayerId, card_frames: bool| {
        project_for_player(game, viewer, usize::MAX, card_frames)
            .unwrap()
            .admit()
            .unwrap()
            .nodes
            .iter()
            .filter(|node| matches!(&node.data, NodeData::Object(row) if row.face_down == 1))
            .filter(|node| node.definition == Some(ogre_definition))
            .count()
    };
    for card_frames in [false, true] {
        assert_eq!(seen_definitions(&game, looker, card_frames), 0);
    }

    *game.state.mana_pool_mut(looker) = Mana::parse("2").into();
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == laundry),
    );
    while !game.stack_is_empty() {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    for card_frames in [false, true] {
        assert_eq!(seen_definitions(&game, looker, card_frames), 1);
        assert_eq!(seen_definitions(&game, owner, card_frames), 1);
    }
    for seed in 0..8 {
        let mut sampled = game.clone();
        sampled.determinize(looker, seed).unwrap();
        assert_eq!(seen_definitions(&sampled, looker, true), 1, "seed {seed}");
    }

    let turn = game.state.turn.turn_number;
    for _ in 0..400 {
        if game.state.turn.turn_number != turn {
            break;
        }
        step_offer(&mut game, |a| {
            matches!(
                a,
                Action::PassPriority { .. } | Action::DeclareAttacker { attack: None, .. }
            )
        });
    }
    assert_ne!(game.state.turn.turn_number, turn);
    for card_frames in [false, true] {
        assert_eq!(seen_definitions(&game, looker, card_frames), 0);
    }
    let resampled = (0..16).any(|seed| {
        let mut sampled = game.clone();
        sampled.determinize(looker, seed).unwrap();
        seen_definitions(&sampled, looker, true) == 0
    });
    assert!(
        resampled,
        "the hidden face-down card is resampled after cleanup"
    );
}

/// CR 406.3: while Binding Negotiation's look-at-and-select is pending, the
/// opponent's face-down exiled card is offered to nobody and shown only to its
/// owner, in `Observation` and `PolicyInput` (both layouts); the face-up exiled
/// card is public and selectable.
#[test]
fn binding_negotiation_keeps_a_face_down_exile_private_to_its_owner() {
    let [caster, owner] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture(&["Binding Negotiation", "Hill Giant", "Gray Ogre", "Forest"]);
    hand_card(&mut game, caster, "Binding Negotiation");
    hand_card(&mut game, owner, "Forest");
    let [up, down] = ["Hill Giant", "Gray Ogre"].map(|name| {
        let card = hand_card(&mut game, owner, name);
        crate::flow::scenario::exile_card(&mut game, card, name == "Gray Ogre")
    });
    game.let_look_at_face_down(
        down,
        FaceDownViewer::Player(owner),
        None,
        Default::default(),
    );
    let definitions = [up, down].map(|card| game.state[card].definition_id.0);
    *game.state.mana_pool_mut(caster) = Mana::parse("1B").into();
    game.scenario_refresh_priority().unwrap();
    step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
    step_offer(
        &mut game,
        |a| matches!(a, Action::ChooseTarget { target: Target::Player(p), .. } if *p == owner),
    );
    step_offer(&mut game, pass_priority);
    step_offer(&mut game, pass_priority);

    let offered = &game.action_space().unwrap().actions;
    assert!(offered
        .iter()
        .any(|a| matches!(a, Action::SelectCard { object, .. } if *object == up)));
    assert!(!offered
        .iter()
        .any(|a| matches!(a, Action::SelectCard { object, .. } if *object == down)));

    check_projections(&game, |obs, input| {
        let exile = zone_definitions(input, ZoneType::Exile);
        if input.viewer == owner {
            assert!(exile.contains(&definitions[1]), "owner sees its own card");
        } else {
            assert!(!exile.contains(&definitions[1]), "caster must not see it");
            assert!(obs
                .opponent_cards
                .iter()
                .all(|c| c.registry_key as u32 != definitions[1]));
        }
        assert!(exile.contains(&definitions[0]), "face-up card is public");
    });
    let mut open = game.fork_unobserved();
    open.state.disclosure = DecklistDisclosure::Open;
    for viewer in [caster, owner] {
        check_sampled_views(&open, viewer);
    }
}

/// While One Last Job's Equipment waits to pick a host (`AttachOnEntry`), the
/// choice belongs to the caster alone: every projection stays consistent for
/// both seats, the opponent is offered nothing, and forks and sampled worlds
/// see the same view.
#[test]
fn one_last_job_attach_choice_is_acting_seat_only_and_fork_stable() {
    let [caster, other] = [PlayerId(0), PlayerId(1)];
    let mut game = priority_fixture(&["One Last Job", "Bonesplitter", "Gray Ogre", "Bear Cub"]);
    hand_card(&mut game, caster, "One Last Job");
    let gear = hand_card(&mut game, caster, "Bonesplitter");
    game.move_object(gear, ZoneType::Graveyard);
    for name in ["Gray Ogre", "Bear Cub"] {
        hand_card(&mut game, caster, name);
        game.scenario_force_battlefield(caster, name, true).unwrap();
    }
    *game.state.mana_pool_mut(caster) = Mana::parse("3W").into();
    game.scenario_refresh_priority().unwrap();
    step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
    step_offer(&mut game, |a| {
        matches!(a, Action::ChooseMode { mode: 2, .. })
    });
    if game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .any(|a| matches!(a, Action::Decline { .. }))
    {
        step_offer(&mut game, |a| matches!(a, Action::Decline { .. }));
    }
    step_offer(&mut game, |a| {
        matches!(
            a,
            Action::ChooseTarget {
                target: Target::GraveyardCard(_),
                ..
            }
        )
    });
    step_offer(&mut game, pass_priority);
    step_offer(&mut game, pass_priority);

    let space = game.action_space().unwrap();
    assert_eq!(space.player, Some(caster));
    assert_eq!(space.actions.len(), 2);
    assert!(space.actions.iter().all(|a| matches!(
        a,
        Action::ChooseTarget {
            target: Target::Permanent(_),
            ..
        }
    )));

    check_projections(&game, |_, input| {
        if input.viewer == other {
            assert_eq!(offers(input).count(), 0, "waiting seat is offered nothing");
        } else {
            assert_eq!(offers(input).count(), 2);
        }
    });
    let branch = game.fork_unobserved();
    for viewer in [caster, other] {
        assert_same_view(&game, &branch, viewer);
    }
    let mut open = game.fork_unobserved();
    open.state.disclosure = DecklistDisclosure::Open;
    for viewer in [caster, other] {
        check_sampled_views(&open, viewer);
    }
}

/// Tolsimir's required block becomes a `Blocks` edge once declared, in both
/// card-frame layouts, and the edge disappears with its departed attacker.
#[test]
fn tolsimir_required_block_projects_a_blocks_edge_until_the_attacker_departs() {
    let (active, other) = (PlayerId(0), PlayerId(1));
    let mut game = priority_fixture(&["Tolsimir, Midnight's Light", "Gray Ogre"]);
    let tolsimir = game
        .scenario_force_battlefield(active, "Tolsimir, Midnight's Light", true)
        .unwrap();
    let voja = game.create_token("token.voja_fenstalker", active).unwrap();
    game.state.clear_summoning_sickness(voja);
    let ogre = game
        .scenario_force_battlefield(other, "Gray Ogre", true)
        .unwrap();
    game.scenario_refresh_priority().unwrap();

    for _ in 0..80 {
        if game
            .state
            .combat
            .as_ref()
            .is_some_and(|c| c.attacker_to_blockers.values().any(|b| !b.is_empty()))
        {
            break;
        }
        let actions = &game.action_space().unwrap().actions;
        let slot = actions
            .iter()
            .position(|a| match a {
                Action::DeclareAttacker {
                    permanent, attack, ..
                } => (*permanent == tolsimir || *permanent == voja) == attack.is_some(),
                Action::ChooseTarget {
                    target: Target::Permanent(id),
                    ..
                } => *id == ogre,
                Action::DeclareBlocker { attacker, .. } => *attacker == Some(voja),
                Action::ChooseTrigger { .. } => true,
                _ => pass_priority(a),
            })
            .unwrap_or_else(|| panic!("{actions:?}"));
        game.step(slot).unwrap();
    }
    let combat = game.state.combat.as_ref().expect("in combat");
    assert_eq!(combat.attacker_to_blockers.get(&voja), Some(&vec![ogre]));

    let blocks = variant("Edge::Blocks");
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        assert_eq!(
            input
                .edges
                .iter()
                .filter(|edge| edge.kind == blocks)
                .count(),
            2,
            "declared block plus the requirement effect, frames={card_frames}"
        );
    }

    let object = game.permanent_object(voja).unwrap();
    game.remove_permanent_from_combat(voja);
    game.move_object(object, ZoneType::Graveyard);
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        assert!(
            input.edges.iter().all(|edge| edge.kind != blocks),
            "departed attacker keeps no edge, frames={card_frames}"
        );
    }
}

/// CR 111.7, 400.7: a token lingering in a hand is no hidden card. Neither
/// card-frame layout counts a phantom printing in the unseen pool, resampling
/// and exact hand materialization leave it in place, including under player control.
#[test]
fn a_token_in_hand_is_not_a_hidden_card() {
    use crate::possible_worlds::HiddenHandConstraints;

    fn pool_total(game: &Game, card_frames: bool) -> f32 {
        let input = admitted_input(game, card_frames);
        input
            .nodes
            .iter()
            .filter(|node| matches!(&node.data, NodeData::Object(data) if data.zone == nodes::POOL_ZONE))
            .map(|node| node.count)
            .sum()
    }
    fn tokens(game: &Game) -> [Vec<ObjectId>; 2] {
        [PlayerId(0), PlayerId(1)].map(|owner| {
            game.state
                .zones
                .zone_objects(ZoneType::Hand, owner)
                .iter()
                .filter(|&&object| !game.state[object].is_card())
                .copied()
                .collect()
        })
    }

    let mut game = priority_fixture_with_decklists(&["Gray Ogre"], DecklistMode::Open);
    let viewer = PlayerId(0);
    hand_card(&mut game, viewer, "Gray Ogre");
    game.scenario_refresh_priority().unwrap();
    let before = [false, true].map(|frames| pool_total(&game, frames));
    let control = HiddenHandConstraints::for_viewer(&game, viewer);
    control
        .materialize_hand(&game, &control.known_hand, 3)
        .expect("control without tokens");
    for owner in [PlayerId(0), PlayerId(1)] {
        let permanent = game.create_token("token.treasure", owner).unwrap();
        let object = game.permanent_object(permanent).unwrap();
        game.move_object(object, ZoneType::Hand);
    }
    let placed = tokens(&game);
    assert!(placed.iter().all(|owned| owned.len() == 1));
    assert_eq!(
        [false, true].map(|frames| pool_total(&game, frames)),
        before
    );
    for perspective in [PlayerId(0), PlayerId(1)] {
        for seed in 0..6 {
            let mut world = game.clone();
            world.determinize(perspective, seed).unwrap();
            assert_eq!(tokens(&world), placed, "{perspective:?} {seed}");
        }
    }
    let constraints = HiddenHandConstraints::for_viewer(&game, viewer);
    let branch = constraints
        .materialize_hand(&game, &constraints.known_hand, 3)
        .unwrap();
    assert_eq!(tokens(&branch), placed);
    use crate::{flow::turn::PlayerControl, state::ability::PlayerControlDuration};
    hand_card(&mut game, PlayerId(1), "Gray Ogre");
    game.state.push_player_control(PlayerControl {
        player: PlayerId(1),
        controller: viewer,
        duration: PlayerControlDuration::NextTurn,
        active: true,
        extra_turn_after: false,
    });
    let shared = HiddenHandConstraints::for_viewer(&game, viewer);
    assert_eq!(
        shared.known_hand,
        BTreeMap::from([("Gray Ogre".to_owned(), 1)])
    );
}

#[test]
fn collect_evidence_mana_projects_only_the_payers_choices() {
    use crate::flow::decision::Decision;
    use crate::state::ability::PaymentCost;
    let player = PlayerId(0);
    let mut game = priority_fixture(&["Gray Ogre", "Bear Cub", "Hill Giant", "Savannah Lions"]);
    game.mana_floats[0] = crate::state::player::ManaFloats::All;
    game.mana_payment[0] = ManaPayment::Manual;
    let source = game
        .scenario_force_battlefield(player, "Gray Ogre", true)
        .unwrap();
    let id = game.permanent_object(source).unwrap();
    let mut ability = green_mana_tap();
    ability.costs.push(PaymentCost::CollectEvidence(3));
    game.state[id].activated_abilities = vec![ability];
    let [cub, giant, _] = ["Bear Cub", "Hill Giant", "Savannah Lions"].map(|name| {
        let card = hand_card(&mut game, player, name);
        game.move_object(card, ZoneType::Graveyard)
    });
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::ActivateAbility {permanent,..} if *permanent == source),
    );
    let pick = |object| Action::SelectCard { player, object };
    step_offer(&mut game, |a| *a == pick(cub));
    let receipt = |game: &Game| {
        let Decision::ManaUpfront { activation, .. } =
            &game.state.suspended_decision.as_ref().unwrap().decision
        else {
            panic!()
        };
        serde_json::to_value(activation).unwrap()
    };
    let before = receipt(&game);
    assert_eq!(before["collect_evidence"], 3);
    assert!(before.get("chosen").is_some());
    assert!(before.get("evidence_value").is_none());
    for action in [pick(cub), pick(id), Action::PayCost { player }] {
        assert!(game.execute_decision_action(&action).is_err());
        assert_eq!(receipt(&game), before);
    }
    for frames in [false, true] {
        let input = admitted_input(&game, frames);
        assert_eq!(input.ask.remaining, Some(1));
        assert_eq!(offers(&input).count(), 2);
        let waiting = project_for_player(&game, PlayerId(1), 64, frames)
            .unwrap()
            .admit()
            .unwrap();
        assert_eq!(offers(&waiting).count(), 0);
        assert_eq!(waiting.ask.remaining, None);
    }
    step_offer(&mut game, |a| *a == pick(giant));
    let pay = Action::PayCost { player };
    assert_eq!(
        game.action_description(&pay).as_deref(),
        Some("Finish exiling cards")
    );
    step_offer(&mut game, |a| *a == pay);
    assert_eq!(
        game.state.zones.zone_objects(ZoneType::Exile, player).len(),
        2
    );
}

/// CR 508.1a: an attack on a player or planeswalker (not a battle) is a
/// history fact the roster's Sandswirl Wanderglyph reads; its player-level
/// "can't attack you or planeswalkers you control" effect rides the same
/// frames in both card-frame layouts.
#[test]
fn input_projects_attacks_on_players_and_planeswalkers_apart_from_battles() {
    use crate::{agent::action::ActionSpaceKind, state::game_object::AttackTarget};

    #[derive(Clone, Copy, PartialEq)]
    enum Defender {
        Player,
        Planeswalker,
        Battle,
    }
    let attacker = PlayerId(0);
    let fact = field("attacked_player_or_planeswalker");
    for defender in [Defender::Player, Defender::Planeswalker, Defender::Battle] {
        let mut game = priority_fixture_with_decklists(
            &[
                "Gray Ogre",
                "Unstable Glyphbridge",
                "The Theorist, Jace Beleren",
                "Invasion of Gobakhan",
            ],
            DecklistMode::Open,
        );
        let ogre = game
            .scenario_force_battlefield(attacker, "Gray Ogre", true)
            .unwrap();
        let walker = game
            .scenario_force_battlefield(PlayerId(1), "The Theorist, Jace Beleren", false)
            .unwrap();
        game.state.permanents[walker]
            .as_mut()
            .unwrap()
            .change_counters(CounterKind::Loyalty, 3);
        let battle = game
            .scenario_force_battlefield(PlayerId(0), "Invasion of Gobakhan", false)
            .unwrap();
        game.state.permanents[battle]
            .as_mut()
            .unwrap()
            .change_counters(CounterKind::Defense, 3);
        let (walker, battle) = (
            game.permanent_object(walker).unwrap(),
            game.permanent_object(battle).unwrap(),
        );
        game.scenario_refresh_priority().unwrap();
        for card_frames in [false, true] {
            let before = admitted_input(&game, card_frames);
            assert!(
                !before
                    .nodes
                    .iter()
                    .any(|n| n.programs.contains(&vec![fact])),
                "no attack yet, frames={card_frames}"
            );
        }
        while game.action_space().unwrap().kind != ActionSpaceKind::DeclareAttacker {
            step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
        }
        let wanted = match defender {
            Defender::Player => AttackTarget::Player(PlayerId(1)),
            Defender::Planeswalker => AttackTarget::Permanent(walker),
            Defender::Battle => AttackTarget::Permanent(battle),
        };
        step_offer(&mut game, |a| {
            matches!(a, Action::DeclareAttacker { permanent, attack: Some(t), .. }
                if *permanent == ogre && *t == wanted)
        });
        while game.action_space().unwrap().kind == ActionSpaceKind::DeclareAttacker {
            step_offer(&mut game, |a| {
                matches!(a, Action::DeclareAttacker { attack: None, .. })
            });
        }
        for card_frames in [false, true] {
            let input = admitted_input(&game, card_frames);
            let projected = input.nodes.iter().any(|n| n.programs.contains(&vec![fact]));
            assert_eq!(
                projected,
                defender != Defender::Battle,
                "attack on a battle alone leaves no fact, frames={card_frames}"
            );
        }
    }

    let mut unread = priority_fixture_with_decklists(&["Gray Ogre"], DecklistMode::Open);
    let unread_ogre = unread
        .scenario_force_battlefield(attacker, "Gray Ogre", true)
        .unwrap();
    unread.scenario_refresh_priority().unwrap();
    while unread.action_space().unwrap().kind != ActionSpaceKind::DeclareAttacker {
        step_offer(&mut unread, |a| matches!(a, Action::PassPriority { .. }));
    }
    step_offer(&mut unread, |a| {
        matches!(
            a,
            Action::DeclareAttacker {
                permanent,
                attack: Some(AttackTarget::Player(PlayerId(1))),
                ..
            } if *permanent == unread_ogre
        )
    });
    while unread.action_space().unwrap().kind == ActionSpaceKind::DeclareAttacker {
        step_offer(&mut unread, |a| {
            matches!(a, Action::DeclareAttacker { attack: None, .. })
        });
    }
    assert!(
        unread.state.turn.history[attacker.0].attacked,
        "general raid history is still recorded"
    );
    assert!(
        !unread.state.turn.history[attacker.0].attacked_player_or_planeswalker,
        "open-decklist matches with no reader leave attacked_player_or_planeswalker unset"
    );

    let mut game = priority_fixture(&["Gray Ogre"]);
    game.apply_continuous(
        None,
        attacker,
        [Affected::Player(PlayerId(1))],
        Modification::Restriction(Restriction::CantAttackYouOrPlaneswalkers),
        EffectDuration::EndOfTurn,
    );
    game.scenario_refresh_priority().unwrap();
    for card_frames in [false, true] {
        let input = admitted_input(&game, card_frames);
        let bar = effect_target(&input, variant("Restriction::CantAttackYouOrPlaneswalkers"));
        assert!(
            matches!(&input.nodes[bar.target].data, NodeData::Player(p) if p.is_viewer == 0),
            "the bar attaches to the barred opponent, frames={card_frames}"
        );
    }
}

#[test]
fn forage_mana_projects_only_the_payers_receipt_and_offers() {
    use crate::flow::{decision::Decision, payment::CostComponent};
    let player = PlayerId(0);
    let mut game = priority_fixture(&[
        "Thornvault Forager",
        "Bear Cub",
        "Hill Giant",
        "Savannah Lions",
    ]);
    game.mana_floats[0] = crate::state::player::ManaFloats::All;
    game.mana_payment[0] = ManaPayment::Manual;
    let source = game
        .scenario_force_battlefield(player, "Thornvault Forager", true)
        .unwrap();
    let id = game.permanent_object(source).unwrap();
    let food = game.create_token("token.food", player).unwrap();
    let food = game.permanent_object(food).unwrap();
    let [cub, giant, _] = ["Bear Cub", "Hill Giant", "Savannah Lions"].map(|name| {
        let card = hand_card(&mut game, player, name);
        game.move_object(card, ZoneType::Graveyard)
    });
    game.scenario_refresh_priority().unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::ActivateAbility {permanent,..} if *permanent == source),
    );
    let pick = |object| Action::SelectCard { player, object };
    assert_eq!(
        game.action_description(&pick(food)).as_deref(),
        Some("Sacrifice Food Token (forage)")
    );
    assert_eq!(
        game.action_description(&pick(cub)).as_deref(),
        Some("Exile Bear Cub (forage)")
    );
    for (exiled, next, count) in [(0, None, 4), (1, Some(cub), 2), (2, Some(giant), 1)] {
        if let Some(object) = next {
            step_offer(&mut game, |a| *a == pick(object));
        }
        for frames in [false, true] {
            let input = admitted_input(&game, frames);
            assert_eq!(
                ask_text(&input),
                program(&CostComponent::Forage { exiled }).unwrap()
            );
            assert_eq!(answers(&input, "selected").count(), usize::from(exiled));
            assert_eq!(offers(&input).count(), count);
            let waiting = project_for_player(&game, PlayerId(1), 64, frames)
                .unwrap()
                .admit()
                .unwrap();
            assert_eq!(offers(&waiting).count(), 0);
            assert_eq!(answers(&waiting, "selected").count(), 0);
            assert_eq!(waiting.ask.remaining, None);
        }
    }
    let before = game.state.suspended_decision.clone();
    let Decision::ManaUpfront { activation, .. } = &before.as_ref().unwrap().decision else {
        panic!()
    };
    let saved = serde_json::to_value(activation).unwrap();
    assert_eq!(saved["forage"], true);
    assert!(saved.get("chosen").is_some());
    assert!(saved.get("exiled").is_none());
    for action in [pick(cub), pick(food), pick(id), Action::PayCost { player }] {
        assert!(game.execute_decision_action(&action).is_err());
        assert_eq!(game.state.suspended_decision, before);
    }
}

fn check_damage_life_loss_order(game: &Game, floor: bool) {
    let defender = PlayerId(1);
    assert!(matches!(
        &game.state.suspended_decision.as_ref().unwrap().decision,
        Decision::OrderReplacement { player, candidates }
            if *player == defender && candidates.len() == 2
    ));
    assert_eq!(game.action_space().unwrap().player, Some(defender));
    check_views(game, |input| {
        if input.viewer == defender {
            assert!(ask_text(input).contains(&EventWord::Damage.word()));
            let choices: Vec<_> = offers(input).collect();
            assert_ne!(choices[0].target, choices[1].target);
            assert_ne!(choices[0].literal, choices[1].literal);
            assert_eq!(
                choices.iter().any(|edge| edge
                    .literal
                    .contains(&variant("ReplacementEffect::DamageLifeFloor"))),
                floor
            );
        }
    });
    let waiting = |name, frames| {
        let mut branch = game.fork_observed();
        hand_card(&mut branch, defender, name);
        project_for_player(&branch, PlayerId(0), usize::MAX, frames)
            .unwrap()
            .admit()
            .unwrap()
    };
    for frames in [false, true] {
        let view = waiting("Lightning Bolt", frames);
        assert_eq!(view, waiting("Mountain", frames));
        assert!(view.action_metadata.is_empty());
    }
}

#[test]
fn damage_life_loss_order_replays_angels_grace_from_cold() {
    use crate::{
        agent::env::GameSnapshot,
        flow::state_edit::{CardDestination, GameStateEdit},
    };
    let mut env = replay_position(
        DecklistMode::Closed,
        &["Lightning Bolt", "Angel's Grace"],
        &["Bloodletter of Aclazotz", "Mountain"],
        "Plains",
        0,
    );
    env.edit_game_state([
        GameStateEdit::SetLife { player: 1, life: 3 },
        GameStateEdit::MoveCard {
            player: 1,
            name: "Angel's Grace".into(),
            zone: None,
            to: CardDestination::Hand,
        },
        GameStateEdit::MoveToBattlefield {
            player: 1,
            name: "Plains".into(),
            zone: None,
            controller: None,
            ready: true,
            tapped: false,
            attached_to: None,
        },
    ])
    .unwrap();
    take_offer(&mut env, |a| {
        matches!(
            a,
            Action::CastSpell {
                player: PlayerId(0),
                ..
            }
        )
    });
    take_offer(&mut env, |a| {
        matches!(
            a,
            Action::ChooseTarget {
                target: Target::Player(PlayerId(1)),
                ..
            }
        )
    });
    take_offer(&mut env, |a| {
        matches!(
            a,
            Action::CastSpell {
                player: PlayerId(1),
                ..
            }
        )
    });
    pass_until_offer(&mut env, |a| matches!(a, Action::ChooseMode { .. }));
    let game = env.game.as_ref().unwrap();
    check_damage_life_loss_order(game, true);
    let json = env.snapshot().unwrap().to_replay_json().unwrap();
    for (slot, action) in game.action_space().unwrap().actions.iter().enumerate() {
        let mut cold = GameSnapshot::from_replay_json(&json)
            .unwrap()
            .restore(Default::default())
            .unwrap();
        let mut fork = env.fork().unwrap();
        assert_eq!(cold.state_digest().unwrap(), env.state_digest().unwrap());
        assert_eq!(fork.state_digest().unwrap(), env.state_digest().unwrap());
        fork.step(slot as i64).unwrap();
        cold.step(slot as i64).unwrap();
        assert_eq!(cold.state_digest().unwrap(), fork.state_digest().unwrap());
        let first = game.action_description(action).unwrap();
        let expected = if first.starts_with("Angel's Grace") {
            -1
        } else {
            1
        };
        assert_eq!(cold.game.as_ref().unwrap().state.players[1].life, expected);
    }
}

#[test]
fn damage_life_loss_order_replays_distinct_modifiers() {
    use crate::state::{ability::Actor, card::ReplacementEffect};
    let mut game = priority_fixture(&[
        "Bloodletter of Aclazotz",
        "Gray Ogre",
        "Lightning Bolt",
        "Mountain",
    ]);
    game.scenario_force_battlefield(PlayerId(0), "Bloodletter of Aclazotz", true)
        .unwrap();
    let ogre = game
        .scenario_force_battlefield(PlayerId(1), "Gray Ogre", true)
        .unwrap();
    let object = game.permanent_object(ogre).unwrap();
    game.state[object]
        .replacement_effects
        .push(ReplacementEffect::ModifyLifeLoss {
            who: Actor::You,
            multiplier: 1,
            additional: 1,
        });
    hand_card(&mut game, PlayerId(0), "Lightning Bolt");
    *game.state.mana_pool_mut(PlayerId(0)) = Mana::parse("R").into();
    game.scenario_refresh_priority().unwrap();
    let mut replay = game.clone();
    replay_choice(&mut game, &mut replay, |a| {
        matches!(a, Action::CastSpell { .. })
    });
    replay_choice(&mut game, &mut replay, |a| {
        matches!(
            a,
            Action::ChooseTarget {
                target: Target::Player(PlayerId(1)),
                ..
            }
        )
    });
    replay_resolution(&mut game, &mut replay);
    check_damage_life_loss_order(&game, false);
    for slot in 0..2 {
        let mut fork = game.fork_unobserved();
        let mut branch = replay.clone();
        replay_choice(
            &mut fork,
            &mut branch,
            |a| matches!(a, Action::ChooseMode {mode, ..} if *mode == slot),
        );
        let pack = default_content_pack();
        assert_eq!(fork.state_digest_over(pack), branch.state_digest_over(pack));
        let first = game
            .action_description(&game.action_space().unwrap().actions[slot])
            .unwrap();
        assert_eq!(
            fork.state.players[1].life,
            if first.starts_with("Gray Ogre") {
                12
            } else {
                13
            }
        );
    }
}

#[test]
fn squandered_resources_projects_only_the_payable_frozen_mode_to_the_payer() {
    let player = PlayerId(0);
    let mut game = priority_fixture(&[
        "Squandered Resources",
        "Tropical Island",
        "Forest",
        "Leaf-Crowned Visionary",
    ]);
    game.mana_payment[0] = ManaPayment::Manual;
    let [resources, dual, forest] = ["Squandered Resources", "Tropical Island", "Forest"]
        .map(|name| game.scenario_force_battlefield(player, name, true).unwrap());
    for land in [dual, forest] {
        game.state.permanents[land].as_mut().unwrap().tapped = true;
    }
    let object = game.permanent_object(dual).unwrap();
    hand_card(&mut game, player, "Leaf-Crowned Visionary");
    game.scenario_refresh_priority().unwrap();
    step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
    step_offer(
        &mut game,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == resources),
    );
    step_offer(&mut game, |a| *a == Action::SelectCard { player, object });
    assert!(game.permanent_object(dual).is_none());
    assert_eq!(
        game.action_space().unwrap().actions,
        [Action::ChooseMode { player, mode: 1 }]
    );
    for frames in [false, true] {
        let input = admitted_input(&game, frames);
        let mut choices = offers(&input);
        let green = choices.next().unwrap();
        assert_eq!(green.offered, Some(0));
        assert_eq!(green.literal, program(&Mana::parse("G")).unwrap());
        assert!(choices.next().is_none());
        let waiting = project_for_player(&game, PlayerId(1), 64, frames)
            .unwrap()
            .admit()
            .unwrap();
        assert_eq!(offers(&waiting).count(), 0);
    }
}

#[test]
fn wear_tear_fused_offer_and_target_slots_follow_the_announcement() {
    use crate::flow::decision::{CastOffer, OfferedCards};
    use SpellProfile::{SplitFused, SplitLeft, SplitRight};

    let player = PlayerId(0);
    let other = PlayerId(1);
    let name = "Wear // Tear";
    let mut game = priority_fixture(&[name, "Sol Ring", "Blood Moon"]);
    let spell = hand_card(&mut game, player, name);
    let targets = ["Sol Ring", "Blood Moon"]
        .map(|name| Target::Permanent(game.scenario_force_battlefield(other, name, true).unwrap()));
    *game.state.mana_pool_mut(player) = Mana::parse("1RW").into();
    game.scenario_refresh_priority().unwrap();

    // A resolving instruction has its own offer builder (CR 608.2g).
    for zone in [ZoneType::Hand, ZoneType::Graveyard, ZoneType::Exile] {
        let mut branch = game.clone();
        let cards = if zone == ZoneType::Hand {
            OfferedCards::Zone(zone)
        } else {
            OfferedCards::Objects(vec![branch.move_object(spell, zone)])
        };
        let profiles = branch
            .resolution_cast_candidates(player, &CastOffer::new(cards))
            .into_iter()
            .map(|(_, cast)| cast.profile)
            .collect::<Vec<_>>();
        if zone == ZoneType::Hand {
            assert_eq!(profiles, [SplitLeft, SplitRight, SplitFused]);
        } else {
            assert_eq!(profiles, [SplitLeft, SplitRight]);
        }
    }

    let fused = field("split_fused");
    check_views(&game, |input| {
        assert_eq!(
            offers(input)
                .filter(|edge| edge.literal.contains(&fused))
                .count(),
            usize::from(input.viewer == player)
        );
        if input.viewer == other {
            assert!(!Observation::for_player(&game, other)
                .to_json()
                .contains(name));
        }
    });
    let mut env = crate::Env::new(161, false, false);
    env.game = Some(game.clone());
    let mut cold = env.snapshot().unwrap().restore(Default::default()).unwrap();
    let replay = cold.fixture_game_mut();
    replay_choice(&mut game, replay, |action| {
        action.spell_profile() == SplitFused
    });
    for (slot, target) in targets.into_iter().enumerate() {
        let context = game.decision_context(player).unwrap();
        assert_eq!(context.source.0.unwrap().label, name);
        assert!(game.decision_context(other).unwrap().source.0.is_none());
        assert!(game
            .continuation_frames(player)
            .iter()
            .any(|frame| frame.spell_profile == 9));
        assert!(game
            .continuation_frames(other)
            .iter()
            .all(|frame| frame.spell_profile == 0));
        check_views(&game, |input| {
            assert!(input
                .nodes
                .iter()
                .any(|node| node.programs.iter().any(|p| p == &[fused])));
            if input.viewer == player {
                assert!(ask_text(input).contains(&variant("Effect::TargetClause")));
                assert_eq!(offers(input).next().unwrap().slot, slot);
            }
        });
        replay_choice(
            &mut game,
            replay,
            |action| matches!(action, Action::ChooseTarget { target: chosen, .. } if *chosen == target),
        );
    }
    let Some(StackObject::Spell(spell)) = replay.state.stack_objects.last() else {
        panic!("expected fused spell on the stack")
    };
    assert_eq!(spell.profile, SplitFused);
    assert_eq!(spell.answers.chosen, targets);
    check_views(&game, |input| {
        let obs = Observation::for_player(&game, input.viewer);
        assert_eq!(obs.stack_objects[0].targets.len(), 2);
        assert_eq!(obs.stack_objects[0].effective_mana_value(), Some(3));
    });
    replay_resolution(&mut game, replay);
    assert_eq!(
        game.state_digest_over(default_content_pack()),
        cold.state_digest().unwrap()
    );
}

#[test]
fn suppression_ray_keeps_tapped_objects_only_for_pending_readers() {
    use crate::{
        flow::decision::Frame,
        state::{ability::EffectValue, card::ValueChoiceKind},
    };

    let counters = |on| Effect::PutCounters {
        on,
        kind: CounterKind::Stun,
        amount: EffectValue::Fixed(1),
    };
    let choice = |effects| Effect::ChooseValue {
        secret: false,
        random: false,
        kind: ValueChoiceKind::Number { min: 0, max: 2 },
        effects,
    };
    let actor = PlayerId(0);
    for later_read in [false, true] {
        let mut game = priority_fixture(&["Gray Ogre", "Gray Ogre"]);
        let objects: Vec<_> = (0..2)
            .map(|_| {
                let id = game
                    .scenario_force_battlefield(actor, "Gray Ogre", true)
                    .unwrap();
                game.permanent_object(id).unwrap()
            })
            .collect();
        let mut effects = vec![
            Effect::Tap {
                what: ObjectSelector::Selected,
            },
            choice(vec![Effect::select_cards(
                ObjectSelector::TappedThisWay,
                Default::default(),
                1,
                EffectValue::Fixed(1),
                vec![],
                vec![],
            )]),
        ];
        if later_read {
            effects.push(counters(ObjectSelector::TappedThisWay));
        }
        let mut frame = Frame::new(actor, effects);
        frame.scope_mut().selected = objects.clone();
        game.run_execution(frame).unwrap();
        let parent = if later_read { objects.as_slice() } else { &[] };
        let execution = &game.state.suspended_decision.as_ref().unwrap().execution;
        assert_eq!(execution.callers[0].results().tapped, parent);
        assert_eq!(execution.results().tapped, objects);
        game.publish_action_space(game.suspended_decision_action_space().unwrap());
        game.step(1).unwrap();
        let execution = &game.state.suspended_decision.as_ref().unwrap().execution;
        assert_eq!(execution.callers[0].results().tapped, parent);
        assert!(execution.results().tapped.is_empty());
        let offered: Vec<_> = game
            .action_space()
            .unwrap()
            .actions
            .iter()
            .filter_map(|action| match action {
                Action::SelectCard { object, .. } => Some(*object),
                _ => None,
            })
            .collect();
        assert_eq!(offered, objects);
    }

    let mut game = priority_fixture(&["Gray Ogre"]);
    let id = game
        .scenario_force_battlefield(actor, "Gray Ogre", true)
        .unwrap();
    let mut frame = Frame::new(
        actor,
        vec![counters(ObjectSelector::Selected), choice(vec![])],
    );
    frame
        .scope_mut()
        .selected
        .push(game.permanent_object(id).unwrap());
    game.run_execution(frame).unwrap();
    let execution = &game.state.suspended_decision.as_ref().unwrap().execution;
    assert!(execution.callers[0].results.is_some());
    assert!(execution.results.is_none());
}

/// Suppression Ray paused at its energy choice (CR 701.26a): the creatures the
/// spell tapped, not the ones already tapped, reach both graph settings and
/// the agent's effect view, and they enter the state digest.
#[test]
fn suppression_ray_tapped_this_way_reaches_every_projection_and_the_digest() {
    let paused = |spell_taps_first: bool| {
        let mut game = priority_fixture(&["Suppression Ray", "Gray Ogre", "Gray Ogre"]);
        game.state.players[0]
            .counters
            .change(CounterKind::Energy, 2);
        let ogres = [
            game.scenario_force_battlefield(PlayerId(1), "Gray Ogre", true)
                .unwrap(),
            game.scenario_force_battlefield(PlayerId(1), "Gray Ogre", true)
                .unwrap(),
        ];
        let spent = ogres[usize::from(spell_taps_first)];
        game.state.permanents[spent].as_mut().unwrap().tap();
        hand_card(&mut game, PlayerId(0), "Suppression Ray");
        *game.state.mana_pool_mut(PlayerId(0)) = Mana::parse("3WW").into();
        game.scenario_refresh_priority().unwrap();
        step_offer(&mut game, |a| matches!(a, Action::CastSpell { .. }));
        step_offer(&mut game, |a| {
            matches!(
                a,
                Action::ChooseTarget {
                    target: Target::Player(PlayerId(1)),
                    ..
                }
            )
        });
        for _ in 0..2 {
            step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
        }
        (game, ogres, spent)
    };
    let (first, _, spent) = paused(false);
    let (second, _, _) = paused(true);
    assert_ne!(
        first.state_digest_over(default_content_pack()),
        second.state_digest_over(default_content_pack()),
        "which creature the spell tapped is state"
    );
    assert!(first.state.permanents[spent].as_ref().unwrap().tapped);
    check_views(&first, |input| {
        let edges: Vec<_> = answers(input, "tapped").collect();
        // Suspended decisions are acting-seat-only.
        let expected = usize::from(input.viewer == PlayerId(0));
        assert_eq!(edges.len(), expected, "only the freshly tapped creature");
    });
    let mut fork = first.clone();
    let mut replay = first.clone();
    for game in [&mut fork, &mut replay] {
        game.step(2).unwrap();
    }
    assert_eq!(
        fork.action_space().unwrap().actions,
        replay.action_space().unwrap().actions
    );
    assert_eq!(
        fork.state_digest_over(default_content_pack()),
        replay.state_digest_over(default_content_pack())
    );
}

/// Wish grants its outside-game play through `PlayScope::OutsideGame`, so the
/// owner's graph lists the sideboard while Wish is in the deck and the
/// opponent's graph never shows an unplayed sideboard card.
#[test]
fn input_wish_projects_the_sideboard_to_its_owner_only() {
    use crate::state::player::PlayerConfig;

    let [owner, opponent] = [PlayerId(0), PlayerId(1)];
    let pack = default_content_pack();
    let wish = pack.definition_id("Wish").unwrap();
    assert!(accesses_outside_game(wish));
    let sideboard = ["Opt", "Forest", "Boggart Trawler"];
    let deck = BTreeMap::from([("Island".to_owned(), 38), ("Wish".to_owned(), 2)]);
    let mut setup = GameSetup::from(vec![
        PlayerConfig::new("owner", deck)
            .with_sideboard(sideboard.map(|name| (name.to_owned(), 1)).into()),
        PlayerConfig::new("opponent", BTreeMap::from([("Island".to_owned(), 40)])),
    ]);
    setup.decklists = DecklistMode::Closed;
    setup.mana_payment = [ManaPayment::Auto; 2];
    let mut game = Game::new(setup, 71, false);
    game.keep_opening_hands();
    let check = |game: &Game, remaining: &[&str]| {
        check_views(game, |input| {
            for name in sideboard {
                let id = pack.definition_id(name).unwrap().0;
                let copies: f32 = input
                    .nodes
                    .iter()
                    .filter(|node| matches!(&node.data, NodeData::Object(row) if row.zone == 0))
                    .filter(|node| node.definition == Some(id))
                    .map(|node| node.count)
                    .sum();
                let visible = input.viewer == owner && remaining.contains(&name);
                assert_eq!(copies, u8::from(visible) as f32, "{name}");
            }
        });
        assert_eq!(
            Observation::for_player(game, owner).agent_sideboard.len(),
            remaining.len()
        );
        assert!(Observation::for_player(game, opponent)
            .agent_sideboard
            .is_empty());
    };
    check(&game, &sideboard);
    while !game.can_cast_sorceries(owner) {
        step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
    }
    for _ in 0..2 {
        let wish = hand_card(&mut game, owner, "Wish");
        *game.state.mana_pool_mut(owner) = Mana::parse("RRR").into();
        game.scenario_refresh_priority().unwrap();
        step_offer(
            &mut game,
            |a| matches!(a, Action::CastSpell { object, .. } if *object == wish),
        );
        for _ in 0..2 {
            step_offer(&mut game, |a| matches!(a, Action::PassPriority { .. }));
        }
    }
    *game.state.mana_pool_mut(owner) = Mana::parse("2UB").into();
    game.scenario_refresh_priority().unwrap();
    check(&game, &sideboard);
    let routes = |game: &Game, name: &str, land: bool| {
        game.action_space()
            .unwrap()
            .actions
            .iter()
            .filter_map(|a| {
                let object = match a {
                    Action::PlayLand { object, .. } if land => *object,
                    Action::CastSpell { object, .. } if !land => *object,
                    _ => return None,
                };
                (game.state[object].name == name).then(|| game.resolved_play_route(a).unwrap())
            })
            .collect::<Vec<_>>()
    };
    for (name, land) in [
        ("Opt", false),
        ("Forest", true),
        ("Boggart Trawler", false),
        ("Boggart Trawler", true),
    ] {
        let permissions = routes(&game, name, land);
        assert_eq!(permissions.len(), 2, "{name}");
        assert_ne!(permissions[0], permissions[1]);
    }
    let forest = game
        .remaining_sideboard(owner)
        .map(|c| game.state.object_of(c))
        .find(|&object| game.state[object].name == "Forest")
        .unwrap();
    step_offer(
        &mut game,
        |a| matches!(a, Action::PlayLand { object, .. } if *object == forest),
    );
    check(&game, &["Opt", "Boggart Trawler"]);
    assert_eq!(routes(&game, "Opt", false).len(), 1);
}
