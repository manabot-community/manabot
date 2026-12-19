use managym::{
    state::{card::Keyword, game_object::PlayerId, player::StartingCommandCard, zone::ZoneType},
    Game, PlayerConfig,
};

#[test]
fn hidden_agendas_are_physical_cards_that_stay_in_command() {
    let agendas = [
        "Brago's Favor",
        "Immediate Action",
        "Muzzio's Preparations",
        "Unexpected Potential",
    ];
    let seat = |name| PlayerConfig::new(name, [("Mountain".into(), 10)].into());
    let owner = seat("first").with_command(
        agendas
            .map(|name| StartingCommandCard {
                name: name.into(),
                chosen_name: Some("Gray Ogre".into()),
                face_down: true,
            })
            .into(),
    );
    let mut game = Game::new(vec![owner, seat("second")], 7, false);
    let objects: Vec<_> = game
        .state
        .zones
        .zone_objects(ZoneType::Command, PlayerId(0))
        .iter()
        .copied()
        .collect();
    assert_eq!(objects.len(), agendas.len());
    assert_eq!(
        game.state.zones.size(ZoneType::Library, PlayerId(0))
            + game.state.zones.size(ZoneType::Hand, PlayerId(0)),
        10
    );
    assert_eq!(game.state.zones.size(ZoneType::Command, PlayerId(1)), 0);
    for (id, name) in objects.into_iter().zip(agendas) {
        let card = game.state.objects.card_id(id).unwrap();
        assert_eq!(game.state.object_of(card), id);
        assert_eq!(game.state[id].owner, PlayerId(0));
        assert!(game.state[id].is_face_down());
        assert!(game.state[id].name.is_empty());
        let printed = game.state[id].retained_base().1;
        assert_eq!(printed.name, name);
        assert!(printed.keywords.has(Keyword::HiddenAgenda));
        assert!(printed.types.is_conspiracy());
        assert!(!printed.types.is_castable());
        assert_eq!(printed.color_bits(), 0);
        assert!(printed.mana_cost.is_none());
        assert!(!printed.types.is_permanent());
        for zone in [ZoneType::Hand, ZoneType::Battlefield, ZoneType::Exile] {
            game.move_object(id, zone);
            assert_eq!(game.state.zones.zone_of(id), Some(ZoneType::Command));
        }
    }
}

#[test]
fn conspiracies_are_neither_deck_entries_nor_recorded_type_choices() {
    use managym::state::card::{CardType, ValueChoiceKind};

    for kind in [
        ValueChoiceKind::CardType,
        ValueChoiceKind::NoncreatureCardType,
    ] {
        assert!(!kind.card_types().contains(&CardType::Conspiracy));
    }
    let plains = || PlayerConfig::new("first", [("Plains".into(), 60)].into());
    let submit = |player: PlayerConfig| {
        managym::Env::new(7, true, false).reset(vec![
            player.submit_to_world(),
            PlayerConfig::new("second", [("Island".into(), 60)].into()),
        ])
    };
    submit(plains()).unwrap();
    for player in [
        PlayerConfig::new(
            "first",
            [("Plains".into(), 59), ("Immediate Action".into(), 1)].into(),
        ),
        plains().with_sideboard([("Immediate Action".into(), 1)].into()),
    ] {
        assert!(submit(player).is_err());
    }
}

#[test]
fn named_spells_and_creatures_only_benefit_from_matching_face_up_agendas() {
    use crate::support::{
        game::{deck, move_to_hand, Scenario},
        inspect::{counters, keywords, permanent_named},
        play::{cast_card, castable_with_pool, settle},
    };
    use managym::flow::turn::StepKind;

    for (chosen, face_down, applies) in [
        ("Gray Ogre", false, true),
        ("Bonecrusher Giant", false, false),
        ("Gray Ogre", true, false),
    ] {
        let command = [
            "Brago's Favor",
            "Unexpected Potential",
            "Immediate Action",
            "Muzzio's Preparations",
            "Muzzio's Preparations",
        ]
        .map(|name| StartingCommandCard {
            name: name.into(),
            chosen_name: Some(chosen.into()),
            face_down,
        });
        let first = PlayerConfig::new("first", deck(&[("Gray Ogre", 12), ("Island", 12)]))
            .with_command(command.into());
        let second = PlayerConfig::new("second", deck(&[("Island", 24)]));
        let mut s = Scenario::opening_with_players([first, second], 7);
        s.keep_opening_hands();
        s.advance_to_active_step(0, StepKind::Main);
        let ogre = move_to_hand(&mut s, "Gray Ogre");
        assert!(castable_with_pool(&mut s, "2R", ogre));
        assert_eq!(castable_with_pool(&mut s, "1R", ogre), applies);
        assert_eq!(castable_with_pool(&mut s, "UUU", ogre), applies);
        assert_eq!(castable_with_pool(&mut s, "UU", ogre), applies);
        assert!(!castable_with_pool(&mut s, "U", ogre));

        s.set_player_mana_pool(0, if applies { "UU" } else { "2R" });
        cast_card(&mut s, ogre);
        settle(&mut s);
        let creature = permanent_named(&s, "Gray Ogre");
        assert_eq!(keywords(&s, creature).has(Keyword::Haste), applies);
        assert_eq!(counters(&s, creature), if applies { 2 } else { 0 });
    }
}

#[test]
fn secret_names_belong_to_each_card_and_are_revealed_without_using_the_stack() {
    use managym::{agent::decision_surface::PublicCommitment, state::permanent::ValueChoice};

    let seat = |name| PlayerConfig::new(name, [("Plains".into(), 7)].into());
    let setup = |names: [&str; 2]| {
        let cards = names.map(|name| StartingCommandCard {
            name: "Immediate Action".into(),
            chosen_name: Some(name.into()),
            face_down: true,
        });
        vec![seat("first").with_command(cards.into()), seat("second")]
    };
    let mut env = managym::Env::new(7, true, false);
    assert!(env.reset(setup(["Goblin Token", "Plains"])).is_err());
    let mut bluff = setup(["Mountain", "Plains"]);
    bluff[0].command[0].name = "Mountain".into();
    assert!(env.reset(bluff).is_err());

    for names in [["Mountain", "Plains"], ["Island", "Forest"]] {
        env.reset(setup(names)).unwrap();
        let other = env.observation_for_player(1).unwrap();
        assert_eq!(other.opponent.zone_counts[ZoneType::Command as usize], 2);
        assert!(!other
            .opponent_cards
            .iter()
            .any(|c| c.zone == ZoneType::Command));
        let owner = env.observation_for_player(0).unwrap();
        let own: Vec<_> = owner
            .agent_cards
            .iter()
            .filter(|c| c.zone == ZoneType::Command)
            .collect();
        assert_eq!(own.len(), 2);
        for (card, name) in own.iter().zip(names) {
            assert!(card.face_down);
            assert_eq!(card.chosen, Some(ValueChoice::CardName(name.into())));
        }
        env.step(0).unwrap();
        env.step(0).unwrap();
        let label = format!("Turn Immediate Action ({}) face up", names[1]);
        let reveal = env
            .semantic_decision_frame()
            .unwrap()
            .offers
            .iter()
            .position(|o| o.label == label)
            .unwrap();
        env.step(reveal as i64).unwrap();
        let public = env.observation_for_player(1).unwrap();
        assert!(public.stack_objects.is_empty());
        let visible: Vec<_> = public
            .opponent_cards
            .iter()
            .filter(|c| c.zone == ZoneType::Command)
            .collect();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].characteristics.name, "Immediate Action");
        assert_eq!(
            visible[0].chosen,
            Some(ValueChoice::CardName(names[1].into()))
        );
        // Seven cards leave the next draw empty. Keep the first agenda hidden.
        for _ in 0..64 {
            if env.is_game_over() {
                break;
            }
            let pass = env
                .semantic_decision_frame()
                .unwrap()
                .offers
                .iter()
                .position(|o| o.public_commitment == Some(PublicCommitment::PassPriority))
                .unwrap();
            env.step(pass as i64).unwrap();
        }
        assert!(env.is_game_over());
        let end = env.observation_for_player(1).unwrap();
        let remaining = end
            .opponent_cards
            .iter()
            .find(|c| c.zone == ZoneType::Command && c.face_down)
            .unwrap();
        assert_eq!(
            remaining.chosen,
            Some(ValueChoice::CardName(names[0].into()))
        );
    }
}

#[test]
fn bragos_favor_reduces_overload_and_kicker_but_preserves_colored_mana() {
    use crate::support::{
        game::{deck, move_to_hand, Scenario},
        inspect::top_spell,
        play::{cast_card, castable_with_pool, choose},
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{game_object::Target, player::ManaPayment},
    };

    let names = ["Cyclonic Rift", "Burst Lightning"];
    let command = names.map(|name| StartingCommandCard {
        name: "Brago's Favor".into(),
        chosen_name: Some(name.into()),
        face_down: false,
    });
    let first = PlayerConfig::new("first", deck(&[(names[0], 12), (names[1], 12)]))
        .with_command(command.into());
    let second = PlayerConfig::new("second", deck(&[("Island", 24)]));
    let mut s = Scenario::opening_with_players([first, second], 7);
    s.keep_opening_hands();
    s.advance_to_active_step(0, StepKind::Main);
    // With no legal target, only the {6}{U} overload profile is available.
    let rift = move_to_hand(&mut s, names[0]);
    assert!(!castable_with_pool(&mut s, "4U", rift));
    assert!(!castable_with_pool(&mut s, "6", rift));
    assert!(castable_with_pool(&mut s, "5U", rift));

    let burst = move_to_hand(&mut s, names[1]);
    assert!(!castable_with_pool(&mut s, "1", burst));
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "3R");
    cast_card(&mut s, burst);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let spell = top_spell(&s);
    assert!(spell.announced_costs.was_kicked());
    assert_eq!(spell.spent.total(), 4);
}

use crate::support::{
    game::{five_color_setup, force_new_card_in_hand, Scenario},
    inspect::{card_of, now, zone_of},
    play::{cast, cast_card, resolve_top, select_card},
};
use managym::{
    agent::action::Action,
    flow::event::GameEvent,
    state::{
        game_object::{ObjectId, Target},
        player::ManaPayment,
    },
};

const JUDGMENT: &str = "Council's Judgment";
const URENI: &str = "Ureni, the Song Unending";

fn judgment_position() -> Scenario {
    let mut s = five_color_setup(&[
        JUDGMENT,
        URENI,
        "Sol Ring",
        "Gray Ogre",
        "Ephemerate",
        "Lightning Bolt",
    ]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Island");
    for seat in 0..2 {
        force_new_card_in_hand(&mut s, seat, "Lightning Bolt");
    }
    s
}

fn assert_ballot(s: &Scenario, player: PlayerId, objects: &[ObjectId]) {
    let space = s.action_space();
    assert_eq!(space.player, Some(player));
    assert_eq!(space.actions.len(), objects.len());
    for &object in objects {
        assert!(space
            .actions
            .contains(&Action::SelectCard { player, object }));
    }
}

// CR 701.38, 702.16b, 117.2e. Both seats have an instant available outside resolution.
#[test]
fn councils_judgment_public_vote_exiles_protected_winner_and_any_tie() {
    for split in [false, true] {
        let mut s = judgment_position();
        let dragon = s.force_permanent_on_battlefield(1, URENI);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let candidates @ [dragon, ring] = [card_of(&s, dragon), card_of(&s, ring)];
        let spell = cast(&mut s, JUDGMENT);
        resolve_top(&mut s);
        assert_ballot(&s, PlayerId(0), &candidates);
        select_card(&mut s, dragon);
        assert_ballot(&s, PlayerId(1), &candidates);
        for viewer in [PlayerId(0), PlayerId(1)] {
            let context = s.game().decision_context(viewer).unwrap();
            assert_eq!(context.actor, 1);
            assert!(context
                .recent_facts
                .contains(&format!("Seat 1 voted for {URENI}.")));
        }
        s.assert_exact_restore(|s| {
            select_card(s, if split { ring } else { dragon });
            assert_eq!(zone_of(s, dragon), Some(ZoneType::Exile));
            assert_eq!(
                zone_of(s, ring),
                Some(if split {
                    ZoneType::Exile
                } else {
                    ZoneType::Battlefield
                })
            );
            assert_eq!(zone_of(s, spell), Some(ZoneType::Graveyard));
        });
    }
}

// CR 400.7, 608.2h. Ephemerate returns a different object before voting begins.
#[test]
fn councils_judgment_votes_on_returned_object_after_response() {
    let mut s = judgment_position();
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let original = card_of(&s, ogre);
    let response = force_new_card_in_hand(&mut s, 1, "Ephemerate");
    cast(&mut s, JUDGMENT);
    s.pass_priority();
    cast_card(&mut s, response);
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_top(&mut s);
    let returned = now(&s, original);
    assert_ne!(original, returned);
    assert!(!s
        .drain_events()
        .iter()
        .any(|e| matches!(e, GameEvent::Voted { .. })));
    resolve_top(&mut s);
    for player in [PlayerId(0), PlayerId(1)] {
        assert_ballot(&s, player, &[returned]);
        select_card(&mut s, returned);
    }
    assert_eq!(zone_of(&s, returned), Some(ZoneType::Exile));
}

#[test]
fn councils_judgment_skips_forced_votes_but_records_both() {
    let mut s = judgment_position();
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let ring = card_of(&s, ring);
    s.game_mut().skip_trivial = true;
    cast(&mut s, JUDGMENT);
    let before = s.game().skip_trivial_count;
    resolve_top(&mut s);
    assert_eq!(s.game().skip_trivial_count, before + 2);
    let votes: Vec<_> = s
        .drain_events()
        .into_iter()
        .filter_map(|e| match e {
            GameEvent::Voted { player, object } => Some((player, object)),
            _ => None,
        })
        .collect();
    assert_eq!(votes, [(PlayerId(0), ring), (PlayerId(1), ring)]);
    assert_eq!(zone_of(&s, ring), Some(ZoneType::Exile));
}

#[test]
fn councils_judgment_without_candidates_exiles_nothing() {
    let mut s = judgment_position();
    let spell = cast(&mut s, JUDGMENT);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Graveyard));
    assert!(!s
        .drain_events()
        .iter()
        .any(|e| matches!(e, GameEvent::Voted { .. })));
    for seat in 0..2 {
        s.assert_zone_size(seat, ZoneType::Exile, 0);
    }
}

/// Resolve the stack, taking the first real choice at each decision (accept a
/// "may", pick the first discard) rather than declining.
fn settle_choosing(s: &mut crate::support::game::Scenario) {
    use managym::agent::action::{Action, ActionSpaceKind};
    for _ in 0..100 {
        if s.action_space().kind == ActionSpaceKind::Priority {
            if s.game().state.stack_objects.is_empty()
                && s.game().state.suspended_decision.is_none()
            {
                return;
            }
            s.pass_priority();
            continue;
        }
        let index = s
            .action_space()
            .actions
            .iter()
            .position(|a| !matches!(a, Action::Decline { .. } | Action::PassPriority { .. }))
            .unwrap_or(0);
        s.step_action(index);
    }
    panic!("resolution did not settle")
}

const DACK: &str = "Dack Fayden";

fn dack_for(
    s: &mut crate::support::game::Scenario,
    loyalty: i32,
) -> managym::state::game_object::PermanentId {
    use managym::state::permanent::CounterKind;
    let walker = s.force_permanent_on_battlefield(0, DACK);
    crate::support::game::set_counters(s, walker, CounterKind::Loyalty, loyalty);
    walker
}

/// +1: the target player draws two cards, then discards two cards.
#[test]
fn dack_fayden_plus_one_loots_twice_for_the_target_player() {
    use crate::support::{
        inspect::{hand, library},
        play::activate,
    };
    use managym::state::game_object::Target;
    for seat in [0usize, 1] {
        let mut s = crate::support::game::five_color_setup(&[DACK]);
        let walker = dack_for(&mut s, 3);
        let (cards, deck) = (hand(&s, seat).len(), library(&s, seat).len());
        activate(&mut s, walker, 0);
        assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(seat))));
        settle_choosing(&mut s);
        assert_eq!(hand(&s, seat).len(), cards, "seat={seat}");
        assert_eq!(library(&s, seat).len(), deck - 2, "seat={seat}");
    }
}

/// −2: gain control of target artifact; creatures are not legal targets.
#[test]
fn dack_fayden_minus_two_steals_only_artifacts() {
    use crate::support::{inspect::offered_targets, play::activate};
    use managym::state::game_object::{PlayerId, Target};
    let mut s = crate::support::game::five_color_setup(&[DACK, "Sol Ring", "Gray Ogre"]);
    let walker = dack_for(&mut s, 3);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    activate(&mut s, walker, 1);
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::Permanent(ring)));
    assert!(!offered.contains(&Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(ring)));
    settle_choosing(&mut s);
    let controller = |s: &crate::support::game::Scenario,
                      id: managym::state::game_object::PermanentId| {
        s.game().state.permanents[id].as_ref().unwrap().controller
    };
    assert_eq!(controller(&s, ring), PlayerId(0));
    assert_eq!(controller(&s, ogre), PlayerId(1));
}

/// −6: the emblem steals the permanents a spell you cast targets, but a spell
/// that targets only a player takes nothing.
#[test]
fn dack_fayden_emblem_gains_control_of_targeted_permanents() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{activate, cast_card},
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = crate::support::game::five_color_setup(&[DACK, "Lightning Bolt", "Serra Angel"]);
    let walker = dack_for(&mut s, 6);
    let angel = s.force_permanent_on_battlefield(1, "Serra Angel");
    activate(&mut s, walker, 2);
    settle_choosing(&mut s);
    let controller = |s: &crate::support::game::Scenario| {
        s.game().state.permanents[angel]
            .as_ref()
            .unwrap()
            .controller
    };
    assert_eq!(controller(&s), PlayerId(1));
    s.set_player_mana_pool(0, "R");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle_choosing(&mut s);
    assert_eq!(
        controller(&s),
        PlayerId(1),
        "a player target steals nothing"
    );
    s.set_player_mana_pool(0, "R");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(angel)));
    settle_choosing(&mut s);
    assert_eq!(controller(&s), PlayerId(0));
}

/// Dack's −2 lasts indefinitely: the artifact stays yours after Dack leaves
/// and the turn passes (Dack ruling 2016-06-08).
#[test]
fn dack_fayden_stolen_artifact_outlasts_dack_and_the_turn() {
    use crate::support::{
        inspect::card_of,
        play::{activate, move_and_settle},
    };
    use managym::flow::turn::StepKind;
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };
    let mut s = crate::support::game::five_color_setup(&[DACK, "Sol Ring"]);
    let walker = dack_for(&mut s, 3);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    activate(&mut s, walker, 1);
    assert!(s.choose_target(Target::Permanent(ring)));
    settle_choosing(&mut s);
    let card = card_of(&s, walker);
    move_and_settle(&mut s, card, ZoneType::Graveyard);
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(
        s.game().state.permanents[ring].as_ref().unwrap().controller,
        PlayerId(0)
    );
}

/// Dack ruling 2016-06-08: the target draws two and discards two in a single
/// resolution; the discard is chosen before anyone gets priority again.
#[test]
fn dack_fayden_plus_one_discards_before_anyone_gets_priority() {
    use crate::support::{inspect::hand, play::activate};
    use managym::{
        agent::action::ActionSpaceKind,
        state::game_object::{PlayerId, Target},
    };
    let mut s = crate::support::game::five_color_setup(&[DACK]);
    let walker = dack_for(&mut s, 3);
    let cards = hand(&s, 0).len();
    activate(&mut s, walker, 0);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    s.pass_priority();
    s.pass_priority();
    assert_ne!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(hand(&s, 0).len(), cards + 2, "both cards drawn first");
    assert!(
        !s.game().state.stack_objects.is_empty(),
        "ability still resolving"
    );
    settle_choosing(&mut s);
    assert_eq!(hand(&s, 0).len(), cards);
}

/// Dack ruling 2016-06-08: the emblem's trigger goes above the spell that
/// caused it and resolves first, so the stolen permanent is yours while the
/// spell is still on the stack.
#[test]
fn dack_fayden_emblem_trigger_resolves_before_the_spell() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{activate, cast_card},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        stack_object::StackObject,
    };
    let mut s = crate::support::game::five_color_setup(&[DACK, "Lightning Bolt", "Serra Angel"]);
    let walker = dack_for(&mut s, 6);
    let angel = s.force_permanent_on_battlefield(1, "Serra Angel");
    activate(&mut s, walker, 2);
    settle_choosing(&mut s);
    s.set_player_mana_pool(0, "R");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(angel)));
    assert!(!matches!(
        s.game().state.stack_objects.last(),
        Some(StackObject::Spell(_))
    ));
    s.pass_priority();
    s.pass_priority();
    assert_eq!(
        s.game().state.permanents[angel]
            .as_ref()
            .unwrap()
            .controller,
        PlayerId(0)
    );
    assert!(matches!(
        s.game().state.stack_objects.last(),
        Some(StackObject::Spell(_))
    ));
}

/// Dack ruling 2016-06-08: the emblem trigger resolves before the spell, so the
/// permanent stays stolen even when the spell is then countered.
#[test]
fn dack_fayden_emblem_still_steals_when_the_spell_is_countered() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::top_spell,
        play::{activate, cast_card, pay_rest},
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = crate::support::game::five_color_setup(&[
        DACK,
        "Lightning Bolt",
        "Serra Angel",
        "Counterspell",
    ]);
    let walker = dack_for(&mut s, 6);
    let angel = s.force_permanent_on_battlefield(1, "Serra Angel");
    activate(&mut s, walker, 2);
    settle_choosing(&mut s);
    s.set_player_mana_pool(0, "R");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(angel)));
    s.pass_priority();
    s.pass_priority();
    let spell = top_spell(&s).object;
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    s.set_player_mana_pool(1, "UU");
    s.pass_priority();
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(spell)));
    pay_rest(&mut s);
    settle_choosing(&mut s);
    assert_eq!(
        s.game().state.permanents[angel]
            .as_ref()
            .unwrap()
            .controller,
        PlayerId(0)
    );
}
