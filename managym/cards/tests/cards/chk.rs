//! Tests for cards filed in `src/chk.rs`, in card order.

use crate::support::{
    game::{
        clear_summoning_sickness, five_color_setup, five_color_unfunded_setup,
        force_new_card_in_hand, move_to_hand, plant_in_graveyard, until_end_of_turn, Scenario,
    },
    inspect::{assert_choice_contract, card_of, permanent, permanent_named, tapped, zone_of},
    play::{
        activate, activate_card, attack_with, cast, cast_card, castable, choose, choose_mode,
        resolve_top, settle, spend_colorless, target_opponent,
    },
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::{AdditionalCombat, StepKind},
    state::{
        ability::{Effect, PaymentCost},
        card::{ActivatedAbilityDefinition, CardType, Keyword, Keywords},
        effect::Modification,
        game_object::{ObjectId, PermanentId, PlayerId},
        mana::{Color, Mana},
        payment::How,
        target::Target,
        zone::ZoneType,
    },
};

fn pool(s: &Scenario, player: usize) -> &Mana {
    &s.game().state.players[player].mana_pool
}

/// Heartbeat of Spring with only `lands` producing mana for player 0.
fn heartbeat_setup(heartbeat_controller: usize, lands: &[&str]) -> (Scenario, Vec<PermanentId>) {
    let mut names = vec![
        "Heartbeat of Spring",
        "Badgermole Cub",
        "Hermitic Herbalist",
    ];
    names.extend(lands.iter().filter(|name| !is_basic(name)));
    let mut s = five_color_unfunded_setup(&names);
    for permanent in s.game_mut().state.permanents.iter_mut().flatten() {
        permanent.tapped = true;
    }
    s.force_permanent_on_battlefield(heartbeat_controller, "Heartbeat of Spring");
    let lands = lands
        .iter()
        .map(|name| s.force_permanent_on_battlefield(0, name))
        .collect();
    (s, lands)
}

fn is_basic(name: &str) -> bool {
    ["Plains", "Island", "Swamp", "Mountain", "Forest"].contains(&name)
}

/// Give `land` an extra "{T}: Add [mana]" (sacrificing it when asked), a
/// shape no printed land has, to exercise several produced types.
fn add_tap_ability(s: &mut Scenario, land: PermanentId, mana: &str, sacrifice: bool) -> usize {
    let card = card_of(s, land);
    let abilities = &mut s.game_mut().state[card].activated_abilities;
    abilities.push(ActivatedAbilityDefinition {
        costs: if sacrifice {
            vec![
                PaymentCost::source(How::Tapped),
                PaymentCost::source(How::Sacrificed),
            ]
        } else {
            vec![PaymentCost::source(How::Tapped)]
        },
        effects: vec![Effect::add_mana(Mana::parse(mana))].into(),
        ..Default::default()
    });
    abilities.len() - 1
}

/// A single output is chosen automatically when skipping is on.
fn take_single_output(s: &mut Scenario) {
    if s.action_space().kind == ActionSpaceKind::Modal && s.action_space().actions.len() == 1 {
        choose_mode(s, 0);
    }
}

/// One Forest pays {1}{G}: the Heartbeat's {G} joins the Forest's while the
/// spell's cost is paid, either player's Heartbeat adds to the tapping
/// player's pool, and the bonus is not itself a tap.
#[test]
fn cr_605_4a_heartbeat_adds_mana_during_payment() {
    for controller in [0, 1] {
        let (mut s, lands) = heartbeat_setup(controller, &["Forest"]);
        assert_eq!(
            s.game().producible_mana(PlayerId(0)),
            Mana::parse("GG"),
            "controller {controller}"
        );
        let cub = move_to_hand(&mut s, "Badgermole Cub");
        assert!(castable(&mut s, cub), "controller {controller}");
        cast_card(&mut s, cub);
        if s.action_space().kind == ActionSpaceKind::PayOrNot {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        }
        assert_eq!(
            zone_of(&s, cub),
            Some(ZoneType::Stack),
            "controller {controller}"
        );
        assert!(tapped(&s, lands[0]));
        assert_eq!(pool(&s, 0).total(), 0);
        assert_eq!(
            pool(&s, 1).total(),
            0,
            "the bonus never goes to its controller"
        );
    }
}

/// The bonus copies the type the ability actually produced: the chosen half
/// of a dual land, and colorless.
#[test]
fn heartbeat_of_spring_copies_the_chosen_or_colorless_type() {
    let (mut s, lands) = heartbeat_setup(1, &["North Pole Gates"]);
    s.allow_priority_floats();
    activate(&mut s, lands[0], 1);
    choose_mode(&mut s, 1);
    assert_eq!(*pool(&s, 0), Mana::parse("UU"));

    let (mut s, _) = heartbeat_setup(0, &["Jasmine Dragon Tea Shop"]);
    s.allow_priority_floats();
    assert_eq!(s.game().producible_mana(PlayerId(0)), Mana::parse("CC"));
}

/// Each Heartbeat is its own triggered mana ability: after a land produces
/// two types, the tapping player chooses each one's type separately, and a
/// choice may differ from the other's.
#[test]
fn two_heartbeats_choose_their_types_separately_after_two_types_are_produced() {
    let (mut s, lands) = heartbeat_setup(0, &["Forest"]);
    s.allow_priority_floats();
    s.force_permanent_on_battlefield(1, "Heartbeat of Spring");
    let ability = add_tap_ability(&mut s, lands[0], "WU", false);
    activate(&mut s, lands[0], ability);
    take_single_output(&mut s);
    assert_eq!(*pool(&s, 0), Mana::parse("WU"));
    for (pick, expected) in [(0, "WUW"), (1, "WUWU")] {
        assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
        assert_eq!(s.action_space().actions.len(), 2, "W or U");
        choose_mode(&mut s, pick);
        assert_eq!(*pool(&s, 0), Mana::parse(expected));
    }
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
}

/// A land sacrificed to its own mana ability was still tapped for mana: the
/// Heartbeat reads it as it was when tapped.
#[test]
fn heartbeat_of_spring_triggers_for_a_land_sacrificed_in_its_mana_ability() {
    let (mut s, lands) = heartbeat_setup(0, &["Forest"]);
    s.allow_priority_floats();
    let ability = add_tap_ability(&mut s, lands[0], "G", true);
    activate(&mut s, lands[0], ability);
    take_single_output(&mut s);
    assert!(s.game().state.permanents[lands[0]].is_none());
    assert_eq!(*pool(&s, 0), Mana::parse("GG"));
}

/// Triggered mana abilities are read from the board when the mana is
/// produced (CR 106.12a), so a Heartbeat that the mana ability sacrifices
/// before its output is produced adds nothing.
#[test]
fn heartbeat_of_spring_sacrificed_by_the_mana_ability_adds_nothing() {
    let (mut s, _) = heartbeat_setup(0, &[]);
    s.allow_priority_floats();
    let source = permanent_named(&s, "Heartbeat of Spring");
    let heartbeat = card_of(&s, source);
    // The same permanent qualifies as the tapped land and supplies the trigger.
    s.game_mut().state[heartbeat]
        .types
        .types
        .insert(CardType::Land);
    let ability = add_tap_ability(&mut s, source, "G", true);
    activate(&mut s, source, ability);
    take_single_output(&mut s);
    assert_eq!(zone_of(&s, heartbeat), Some(ZoneType::Graveyard));
    assert_eq!(*pool(&s, 0), Mana::parse("G"));
}

/// The bonus type choice names the Heartbeat as its source and the tapped
/// land as context, so it reads apart from the land's own output choice.
#[test]
fn heartbeat_of_spring_type_choice_names_its_source_and_the_tapped_land() {
    let (mut s, lands) = heartbeat_setup(0, &["Forest"]);
    s.allow_priority_floats();
    let ability = add_tap_ability(&mut s, lands[0], "WU", false);
    activate(&mut s, lands[0], ability);
    take_single_output(&mut s);
    let heartbeat = card_of(&s, permanent_named(&s, "Heartbeat of Spring"));
    let definition = |object: ObjectId| Some(s.game().state[object].definition_id.0);
    let frames = s.game().continuation_frames(PlayerId(0));
    let frame = frames
        .iter()
        .find(|frame| frame.kind == 6 && frame.decision == 3)
        .expect("the type choice's obligation frame");
    assert_eq!(frame.source.definition, definition(heartbeat));
    let land = frame.context.as_ref().expect("the tapped land");
    assert_eq!(land.definition, definition(card_of(&s, lands[0])));
    let context = s.game().decision_context(PlayerId(0)).unwrap();
    assert!(context.instruction.contains("triggered mana ability"));
}

/// Tapping a nonland for mana triggers nothing; Badgermole Cub's bonus stays
/// with its own controller's creatures.
#[test]
fn heartbeat_of_spring_ignores_nonlands_and_badgermole_stays_with_its_controller() {
    let (mut s, _) = heartbeat_setup(0, &[]);
    s.allow_priority_floats();
    s.force_permanent_on_battlefield(1, "Badgermole Cub");
    let herbalist = s.force_permanent_on_battlefield(0, "Hermitic Herbalist");
    clear_summoning_sickness(&mut s, herbalist);
    activate(&mut s, herbalist, 0);
    choose_mode(&mut s, 1);
    assert_eq!(*pool(&s, 0), Mana::parse("U"));
}

/// Cast Time Stop from the defending seat over a spell and an activated
/// ability. Cleanup still demands the active player's discard.
#[test]
fn time_stop_exiles_the_stack_during_opposing_combat() {
    let mut s = five_color_unfunded_setup(&[
        "Time Stop",
        "Sundial of the Infinite",
        "Sphinx of the Final Word",
        "Lightning Bolt",
        "Gray Ogre",
    ]);
    let sundial = s.force_permanent_on_battlefield(0, "Sundial of the Infinite");
    s.force_permanent_on_battlefield(0, "Sphinx of the Final Word");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    assert!(permanent(&s, ogre).attacking);
    s.game_mut()
        .state
        .turn
        .push_additional_combat(AdditionalCombat::default());
    s.game_mut()
        .state
        .turn
        .extra_turns
        .push(managym::flow::turn::ExtraTurn::plain(PlayerId(0)));
    s.set_player_mana_pool(0, "1R");
    s.set_player_mana_pool(1, "4UU");
    let bolt = cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    activate(&mut s, sundial, 0);
    s.pass_priority();
    let stop = force_new_card_in_hand(&mut s, 1, "Time Stop");
    cast_card(&mut s, stop);
    assert_eq!(s.game().state.stack_objects.len(), 3);
    s.game_mut().draw_cards(PlayerId(0), 8);
    let turn = s.game().state.turn.turn_number;
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, stop), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
    assert!(s.game().state.stack_objects.is_empty());
    assert!(s.game().state.combat.is_none());
    assert!(!permanent(&s, ogre).attacking);
    assert!(s.game().state.turn.additional_combats().next().is_none());
    assert_eq!(s.current_step(), StepKind::Cleanup);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Discard);
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    assert_choice_contract(&s);
    s.step_action(0);
    assert_eq!(s.game().state.turn.turn_number, turn + 1);
    assert_eq!(s.active_player(), 0, "the queued extra turn is preserved");
    s.assert_life(1, 20);
}

/// Unearth's delayed trigger waits for an end step that actually begins.
#[test]
fn time_stop_skips_the_end_step_but_preserves_its_delayed_trigger() {
    let mut s = five_color_setup(&["Time Stop", "Cityscape Leveler"]);
    let leveler = plant_in_graveyard(&mut s, 0, "Cityscape Leveler");
    activate_card(&mut s, leveler, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    cast(&mut s, "Time Stop");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.active_player(), 1);
    assert_eq!(zone_of(&s, leveler), Some(ZoneType::Battlefield));
    s.advance_to_active_step(1, StepKind::End);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, leveler), Some(ZoneType::Exile));
}

#[test]
fn time_stop_puts_cleanup_discard_triggers_on_the_stack_then_cleans_up_again() {
    use crate::support::{
        inspect::offered_cards,
        play::{pass_until, select_card, spend_colorless},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_setup(&["Time Stop", "Tinybones, Bauble Burglar", "Arcane Epiphany"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(1, "Tinybones, Bauble Burglar");
    let epiphany = force_new_card_in_hand(&mut s, 0, "Arcane Epiphany");
    s.game_mut().draw_cards(PlayerId(0), 7);
    let stop = cast(&mut s, "Time Stop");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, stop), Some(ZoneType::Exile));
    assert_eq!(s.current_step(), StepKind::Cleanup);
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(s.action_space().kind, ActionSpaceKind::Discard);
    let discard = offered_cards(&s)
        .into_iter()
        .find(|id| *id != epiphany)
        .unwrap();
    select_card(&mut s, discard);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "Tinybones's discard trigger"
    );
    s.set_player_mana_pool(0, "3UU");
    cast_card(&mut s, epiphany);
    resolve_top(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, 9);
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::Discard);
    assert_eq!(s.current_step(), StepKind::Cleanup);
    assert_eq!(s.active_player(), 0);
}

#[test]
fn myojin_discard_resumes_each_sampled_hand_and_removes_divinity_once() {
    use crate::support::{
        game::{clear_hand, move_from_library},
        inspect::{counters_of, keywords},
        play::{enter_and_settle, pass_until},
    };
    use managym::{
        possible_worlds::{MaterializeMode, PossibleWorldSpace},
        state::{card::Keyword, permanent::CounterKind},
    };
    let myojin = "Myojin of Night's Reach";
    let mut s = five_color_setup(&[
        myojin,
        "Dryad Militant",
        "Lightning Bolt",
        "Wilt-Leaf Liege",
        "Gray Ogre",
    ]);
    let mut uncast = s.clone();
    enter_and_settle(&mut uncast, myojin);
    let spirit = permanent_named(&uncast, myojin);
    assert_eq!(counters_of(&uncast, spirit, CounterKind::Divinity), 0);
    assert!(!keywords(&uncast, spirit).has(Keyword::Indestructible));

    cast(&mut s, myojin);
    settle(&mut s);
    let spirit = permanent_named(&s, myojin);
    assert_eq!(counters_of(&s, spirit, CounterKind::Divinity), 1);
    assert!(keywords(&s, spirit).has(Keyword::Indestructible));
    for player in 0..2 {
        s.force_permanent_on_battlefield(player, "Dryad Militant");
    }
    clear_hand(&mut s, 1);
    for name in ["Gray Ogre", "Lightning Bolt", "Wilt-Leaf Liege"] {
        move_from_library(&mut s, 1, name, ZoneType::Hand);
    }
    activate(&mut s, spirit, 0);
    assert!(!keywords(&s, spirit).has(Keyword::Indestructible));
    let viewer = PlayerId(0);
    let space = PossibleWorldSpace::for_viewer(s.game(), viewer);
    let materialized = space
        .materialize_index(s.game(), 0, 17, MaterializeMode::RefreshOpponentCommitment)
        .unwrap();
    let mut sampled = s.game().clone();
    sampled.determinize(viewer, 0).unwrap();
    for world in [sampled, materialized] {
        let mut branch = s.clone();
        *branch.game_mut() = world;
        assert_eq!(counters_of(&branch, spirit, CounterKind::Divinity), 0);
        let hand = branch
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Hand, PlayerId(1))
            .to_vec();
        let expected: Vec<_> = hand
            .iter()
            .map(|&object| {
                let row = &branch.game().state[object];
                (
                    object,
                    if row.name == "Wilt-Leaf Liege" {
                        ZoneType::Battlefield
                    } else if row.types.is_instant_or_sorcery() {
                        ZoneType::Exile
                    } else {
                        ZoneType::Graveyard
                    },
                )
            })
            .collect();
        while !branch.game().state.stack_objects.is_empty()
            || branch.action_space().kind == ActionSpaceKind::Modal
        {
            if branch.action_space().kind == ActionSpaceKind::Modal {
                choose_mode(&mut branch, 0);
            } else {
                branch.pass_priority();
            }
        }
        branch.assert_zone_size(1, ZoneType::Hand, 0);
        for (object, zone) in expected {
            assert_eq!(zone_of(&branch, object), Some(zone));
        }
    }

    pass_until(&mut s, ActionSpaceKind::Modal);
    s.assert_zone_size(1, ZoneType::Hand, 3);
    let mut exact = s.clone();
    choose_mode(&mut exact, 1);
    settle(&mut exact);
    exact.assert_zone_size(1, ZoneType::Hand, 0);
    assert_eq!(
        exact
            .battlefield_permanents_named(1, "Wilt-Leaf Liege")
            .len(),
        1
    );
    let paused_space = PossibleWorldSpace::for_viewer(s.game(), viewer);
    assert!(matches!(
        paused_space.materialize_index(s.game(), 0, 17, MaterializeMode::RefreshOpponentCommitment),
        Err(managym::possible_worlds::MaterializeError::UnsupportedActingPrompt)
    ));
    let error = s.game().clone().determinize(viewer, 0).unwrap_err();
    assert!(
        error.to_string().contains("resolving replacements"),
        "unexpected error: {error}"
    );
    s.assert_zone_size(1, ZoneType::Hand, 3);
}

#[test]
fn myojin_discards_two_lieges_into_play_together() {
    use crate::support::{game::move_from_library, inspect::permanent_of};

    let mut s = five_color_setup(&["Myojin of Night's Reach", "Wilt-Leaf Liege", "Gray Ogre"]);
    cast(&mut s, "Myojin of Night's Reach");
    settle(&mut s);
    let myojin = permanent_named(&s, "Myojin of Night's Reach");
    let mine = move_to_hand(&mut s, "Wilt-Leaf Liege");
    let lieges = [(); 2].map(|_| move_from_library(&mut s, 1, "Wilt-Leaf Liege", ZoneType::Hand));
    let ogre = move_from_library(&mut s, 1, "Gray Ogre", ZoneType::Hand);

    activate(&mut s, myojin, 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, mine), Some(ZoneType::Hand));
    s.assert_zone_size(1, ZoneType::Hand, 0);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    for card in lieges {
        let liege = permanent_of(&s, card).unwrap();
        assert_eq!(permanent(&s, liege).controller, PlayerId(1));
        assert_eq!(s.game().characteristics(liege).pt(), (6, 6));
    }
}

#[test]
fn cr_713_8c_otherworldly_journey_returns_both_meld_cards_with_counters() {
    use crate::support::{
        cards::meld_chittering_host,
        game::five_color_setup,
        inspect::{counters, permanent, permanent_of, zone_of},
        play::{cast_card, settle, spend_colorless},
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    let mut s = five_color_setup(&["Graf Rats", "Midnight Scavengers", "Otherworldly Journey"]);
    let (host, cards) = meld_chittering_host(&mut s, 0);
    let journey = crate::support::game::force_new_card_in_hand(&mut s, 1, "Otherworldly Journey");
    s.set_player_mana_pool(1, "1W");
    s.pass_priority();
    cast_card(&mut s, journey);
    assert!(s.choose_target(Target::Permanent(host)));
    spend_colorless(&mut s);
    settle(&mut s);
    for card in cards {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    for card in cards {
        let returned = permanent_of(&s, card).unwrap();
        assert_eq!(permanent(&s, returned).controller, PlayerId(0));
        assert_eq!(counters(&s, returned), 1);
    }
}

// CR 400.7, 513.2, 704.5m and 704.5n.
#[test]
fn otherworldly_journey_cast_in_end_step_returns_a_new_creature_next_turn() {
    use crate::support::{
        game::set_counters,
        inspect::{counters, permanent_of},
        play::{enter_and_settle, equip_hammer},
    };
    use managym::state::{game_object::Target, permanent::CounterKind};

    let mut s = five_color_setup(&[
        "Otherworldly Journey",
        "Graft Surgeon",
        "Pacifism",
        "Colossus Hammer",
    ]);
    let card = enter_and_settle(&mut s, "Graft Surgeon");
    let surgeon = permanent_of(&s, card).unwrap();
    let old = card_of(&s, surgeon);
    assert_eq!(counters(&s, surgeon), 1);
    set_counters(&mut s, surgeon, CounterKind::PlusOnePlusOne, 4);
    let hammer = s.force_permanent_on_battlefield(0, "Colossus Hammer");
    equip_hammer(&mut s, hammer, surgeon);
    s.set_player_mana_pool(0, "1W");
    let aura = cast(&mut s, "Pacifism");
    assert!(s.choose_target(Target::Permanent(surgeon)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, aura), Some(ZoneType::Battlefield));
    assert_eq!(permanent(&s, hammer).attached_object(), Some(old));

    s.advance_to_active_step(0, StepKind::End);
    s.set_player_mana_pool(0, "1W");
    cast(&mut s, "Otherworldly Journey");
    assert!(s.choose_target(Target::Permanent(surgeon)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, aura), Some(ZoneType::Graveyard));
    assert_eq!(permanent(&s, hammer).attached_object(), None);

    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    s.advance_to_active_step(1, StepKind::End);
    settle(&mut s);
    let returned = permanent_of(&s, card).unwrap();
    assert_ne!(card_of(&s, returned), old);
    assert_eq!(counters(&s, returned), 2);
    assert_eq!(permanent(&s, hammer).attached_object(), None);
}

#[test]
fn heartbeat_of_spring_does_not_copy_mana_spending_restrictions() {
    use managym::state::mana::ManaRestriction;
    let (mut s, lands) = heartbeat_setup(0, &["Forest"]);
    s.allow_priority_floats();
    let ability = add_tap_ability(&mut s, lands[0], "G", false);
    let object = card_of(&s, lands[0]);
    let restricted =
        Mana::restricted_to(ManaRestriction::ExceptNonartifactSpells, [0, 0, 0, 0, 1, 0]);
    s.game_mut().state[object].activated_abilities[ability].effects =
        vec![Effect::add_mana(restricted.clone())].into();
    activate(&mut s, lands[0], ability);
    take_single_output(&mut s);
    let mut expected = restricted;
    expected.add(&Mana::parse("G"));
    assert_eq!(pool(&s, 0), &expected);
}

#[test]
fn glimpse_of_nature_draws_for_each_creature_spell_cast_this_turn() {
    let mut s = five_color_setup(&["Glimpse of Nature", "Gray Ogre", "Spectral Sailor"]);
    let glimpse = cast(&mut s, "Glimpse of Nature");
    settle(&mut s);
    assert_eq!(zone_of(&s, glimpse), Some(ZoneType::Graveyard));

    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.set_player_mana_pool(0, "4RR");
    for _ in 0..2 {
        cast(&mut s, "Gray Ogre");
        spend_colorless(&mut s);
        settle(&mut s);
    }
    let sailor = force_new_card_in_hand(&mut s, 1, "Spectral Sailor");
    s.set_player_mana_pool(1, "U");
    s.pass_priority();
    cast_card(&mut s, sailor);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 2);
    assert_eq!(zone_of(&s, sailor), Some(ZoneType::Battlefield));
    assert_eq!(s.zone_size(0, ZoneType::Hand), 2);
    assert_eq!(s.zone_size(1, ZoneType::Hand), 0);
}

#[test]
fn glimpse_of_nature_trigger_resolves_before_the_creature_spell() {
    let mut s = five_color_setup(&["Glimpse of Nature", "Gray Ogre"]);
    cast(&mut s, "Glimpse of Nature");
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.set_player_mana_pool(0, "4RR");
    let ogre = cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    let hand = s.zone_size(0, ZoneType::Hand);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    resolve_top(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Stack));
}

fn land_play_offered(s: &Scenario) -> bool {
    s.action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::PlayLand { .. }))
}

#[test]
fn azusa_allows_three_land_plays_and_no_fourth() {
    use crate::support::play::{enter_and_settle, play_land};
    let mut s = five_color_setup(&["Azusa, Lost but Seeking", "Forest", "Island"]);
    enter_and_settle(&mut s, "Azusa, Lost but Seeking");
    s.game_mut().scenario_refresh_priority().unwrap();
    play_land(&mut s, "Forest");
    play_land(&mut s, "Forest");
    let _third = move_to_hand(&mut s, "Island");
    assert!(land_play_offered(&s), "a third land play is allowed");
    play_land(&mut s, "Island");
    let _fourth = move_to_hand(&mut s, "Island");
    assert!(!land_play_offered(&s), "a fourth land play is not allowed");
}

/// Godo's first attack each turn untaps it and every Samurai, then adds a combat phase.
#[test]
fn godo_first_attack_untaps_samurai_and_adds_a_combat_phase() {
    let mut s = five_color_unfunded_setup(&["Godo, Bandit Warlord", "Gilgamesh, Master-at-Arms"]);
    let godo = s.force_permanent_on_battlefield(0, "Godo, Bandit Warlord");
    let isshin = s.force_permanent_on_battlefield(0, "Gilgamesh, Master-at-Arms");
    clear_summoning_sickness(&mut s, godo);
    clear_summoning_sickness(&mut s, isshin);
    s.game_mut().state.permanents[isshin]
        .as_mut()
        .unwrap()
        .tapped = true;
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::DeclareAttacker,
    );
    attack_with(&mut s, godo);
    resolve_top(&mut s);
    assert!(!tapped(&s, godo));
    assert!(!tapped(&s, isshin));
    assert_eq!(s.game().state.turn.additional_combats().count(), 1);
}

/// Whether the blocker declaration offers any block at all.
fn block_offered(s: &Scenario) -> bool {
    s.action_space().kind == ActionSpaceKind::DeclareBlocker
        && s.action_space().actions.iter().any(|a| {
            matches!(
                a,
                Action::DeclareBlocker {
                    attacker: Some(_),
                    ..
                }
            )
        })
}

/// CR 702.36b: a creature with fear can't be blocked except by artifact
/// creatures and/or black creatures.
#[test]
fn cr_702_36b_fear_allows_only_artifact_or_black_blockers() {
    for (blocker, modification, expect_block) in [
        ("Bear Cub", None, false),
        ("Vampire Nighthawk", None, true),
        (
            "Bear Cub",
            Some(Modification::SetColors([Color::Black].into())),
            true,
        ),
        (
            "Bear Cub",
            Some(Modification::AddTypes(vec![CardType::Artifact])),
            true,
        ),
    ] {
        let mut s = five_color_setup(&["Gray Ogre", blocker]);
        let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, attacker);
        let b = s.force_permanent_on_battlefield(1, blocker);
        clear_summoning_sickness(&mut s, b);
        until_end_of_turn(
            &mut s,
            attacker,
            Modification::AddKeywords(Keywords::of(&[Keyword::Fear])),
        );
        if let Some(modification) = modification {
            until_end_of_turn(&mut s, b, modification);
        }
        crate::support::play::pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, attacker);
        s.advance_to_active_step(0, StepKind::DeclareBlockers);
        assert_eq!(
            block_offered(&s),
            expect_block,
            "{blocker} blocking a fear attacker"
        );
    }
}

/// Shizo: "{B}, {T}: Target legendary creature gains fear until end of turn";
/// a nonlegendary creature isn't a legal target.
#[test]
fn shizo_grants_fear_to_a_legendary_creature_only() {
    let mut s = five_color_setup(&[
        "Shizo, Death's Storehouse",
        "Gray Ogre",
        "Thada Adel, Acquisitor",
        "Bear Cub",
    ]);
    let shizo = s.force_permanent_on_battlefield(0, "Shizo, Death's Storehouse");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let thada = s.force_permanent_on_battlefield(0, "Thada Adel, Acquisitor");
    clear_summoning_sickness(&mut s, thada);
    s.force_permanent_on_battlefield(1, "Bear Cub");
    s.set_player_mana_pool(0, "B");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, shizo, 0);
    assert!(!s.choose_target(Target::Permanent(ogre)), "not legendary");
    assert!(s.choose_target(Target::Permanent(thada)));
    resolve_top(&mut s);
    assert!(s.game().characteristics(thada).keywords.has(Keyword::Fear));
    crate::support::play::pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, thada);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    assert!(!block_offered(&s), "a green blocker can't block fear");
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(!s.game().characteristics(thada).keywords.has(Keyword::Fear));
}

/// Minamo, School at Water's Edge: untaps only legendary permanents.
#[test]
fn minamo_targets_only_legendary_permanents() {
    use crate::support::{inspect::offered_targets, play::activate};
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&[
        "Minamo, School at Water's Edge",
        "Torbran, Thane of Red Fell",
        "Gray Ogre",
    ]);
    let minamo = s.force_permanent_on_battlefield(0, "Minamo, School at Water's Edge");
    let torbran = s.force_permanent_on_battlefield(1, "Torbran, Thane of Red Fell");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "U");
    activate(&mut s, minamo, 0);
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::Permanent(torbran)));
    assert!(offered.contains(&Target::Permanent(minamo)));
    assert!(!offered.contains(&Target::Permanent(ogre)));
}

#[test]
fn glimpse_of_nature_names_the_same_trigger_on_placement_and_resolution() {
    use crate::support::inspect::observed;
    use managym::experience::{ObjectRenderId, PresentationKind as Kind};

    let mut s = five_color_setup(&["Glimpse of Nature", "Flamehold Grappler", "Gray Ogre"]);
    let glimpse = cast(&mut s, "Glimpse of Nature");
    let spell = ObjectRenderId {
        entity: s.game().state[glimpse].id.0,
        incarnation: glimpse.generation(),
    };
    settle(&mut s);
    assert_eq!(zone_of(&s, glimpse), Some(ZoneType::Graveyard));
    cast(&mut s, "Flamehold Grappler");
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, 1);
    let grappler = permanent(&s, permanent_named(&s, "Flamehold Grappler"));
    let creature = ObjectRenderId {
        entity: grappler.id.0,
        incarnation: grappler.object.generation(),
    };

    // CR 603.7c. Grappler fires once. Glimpse keeps watching.
    s.game_mut().enable_presentation();
    cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
    assert_eq!(s.action_space().actions.len(), 2);
    let remaining = &s.game().state.delayed_triggers;
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].source_object(), glimpse);
    let mut fork = s.clone();
    settle(&mut s);
    settle(&mut fork);
    assert_eq!(
        s.game().state.deterministic_hash(),
        fork.game().state.deterministic_hash()
    );

    // CR 707.10. The copy becomes a token without another cast or draw.
    let ogres = s.battlefield_permanents_named(0, "Gray Ogre");
    assert_eq!(ogres.len(), 2);
    assert_eq!(
        ogres
            .iter()
            .filter(|&&id| observed(&s, id).is_token)
            .count(),
        1
    );
    s.assert_zone_size(0, ZoneType::Hand, 2);
    for viewer in [PlayerId(0), PlayerId(1)] {
        let facts = s.game().presentation_facts(viewer);
        let lines = facts
            .iter()
            .flat_map(|fact| fact.lines.iter().map(move |line| (fact, line)));
        let mut casts = lines
            .clone()
            .filter(|(_, line)| matches!(line.kind, Kind::Cast { .. }));
        let (cause, _) = casts.next().expect("Ogre cast");
        assert!(casts.next().is_none());
        for (original, key) in [
            (spell, "chk.glimpse_of_nature"),
            (creature, "tdm.flamehold_grappler"),
        ] {
            let mut events = lines.clone().filter(|(_, line)| matches!(line.kind,
                Kind::Triggered { source, .. } | Kind::AbilityResolved { source, .. } if source == original
            ));
            let (fact, placed) = events.next().expect("trigger placement");
            let Kind::Triggered { stack, .. } = placed.kind else {
                panic!("{key} resolved before placement")
            };
            assert_eq!(fact.cause, Some(cause.id));
            let (_, resolved) = events.next().expect("trigger resolution");
            assert!(
                matches!(resolved.kind, Kind::AbilityResolved { stack: id, .. } if id == stack)
            );
            assert!(events.next().is_none());

            let id = format!("{}:{}", original.entity, original.incarnation);
            let stack_id = stack.0.to_string();
            for line in [placed, resolved] {
                assert_eq!(line.labels.object_keys[&id], key);
                assert_eq!(line.labels.stack_keys[&stack_id], key);
            }
        }
    }
}

/// CR 603.3, CR 603.7a, CR 113.7a. Neither the source card nor the
/// triggering spell needs to remain where it was when the ability triggered.
#[test]
fn glimpse_of_nature_draws_before_the_creature_even_if_countered_or_returned() {
    use crate::support::{game::move_card, inspect::now};

    let mut root =
        five_color_setup(&["Glimpse of Nature", "Gray Ogre", "Counterspell", "Reprieve"]);
    let glimpse = cast(&mut root, "Glimpse of Nature");
    settle(&mut root);
    move_card(&mut root, glimpse, ZoneType::Exile);
    let ogre = cast(&mut root, "Gray Ogre");
    spend_colorless(&mut root);
    let spell = now(&root, ogre);
    assert_eq!(root.game().state.stack_objects.len(), 2);

    for (response, zone) in [
        (None, ZoneType::Stack),
        (Some("Counterspell"), ZoneType::Graveyard),
        (Some("Reprieve"), ZoneType::Hand),
    ] {
        let mut s = root.clone();
        if let Some(name) = response {
            let answer = force_new_card_in_hand(&mut s, 1, name);
            s.pass_priority();
            cast_card(&mut s, answer);
            assert!(s.choose_target(Target::StackSpell(spell)));
            spend_colorless(&mut s);
            resolve_top(&mut s);
            assert_eq!(s.game().state.stack_objects.len(), 1);
        }
        assert_eq!(zone_of(&s, spell), Some(zone));
        let hand = usize::from(zone == ZoneType::Hand);
        s.assert_zone_size(0, ZoneType::Hand, hand);
        resolve_top(&mut s);
        s.assert_zone_size(0, ZoneType::Hand, hand + 1);
        assert_eq!(zone_of(&s, spell), Some(zone));
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Gray Ogre").len(),
            usize::from(response.is_none())
        );
    }
}

/// CR 603.7a, CR 603.7b, CR 514.2. Only casts between resolution and cleanup count.
#[test]
fn glimpse_of_nature_only_watches_after_resolution_until_cleanup() {
    let mut s = five_color_setup(&["Glimpse of Nature", "Spectral Sailor", "Counterspell"]);
    let glimpse = cast(&mut s, "Glimpse of Nature");
    let mut countered = s.clone();
    cast(&mut countered, "Counterspell");
    assert!(countered.choose_target(Target::StackSpell(glimpse)));
    settle(&mut countered);
    cast(&mut countered, "Spectral Sailor");
    settle(&mut countered);
    countered.assert_zone_size(0, ZoneType::Hand, 0);

    cast(&mut s, "Spectral Sailor");
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, 0);
    assert_eq!(s.game().state.delayed_triggers.len(), 1);
    cast(&mut s, "Glimpse of Nature");
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, 0);
    assert_eq!(s.game().state.delayed_triggers.len(), 2);

    s.advance_to_active_step(1, StepKind::Main);
    assert!(s.game().state.delayed_triggers.is_empty());
    s.set_player_mana_pool(0, "U");
    let sailor = force_new_card_in_hand(&mut s, 0, "Spectral Sailor");
    s.pass_priority();
    cast_card(&mut s, sailor);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, 0);
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "U");
    let before = s.zone_size(0, ZoneType::Hand);
    cast(&mut s, "Spectral Sailor");
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, before);
}

/// CR 603.7, CR 707.10. The copy ceases to exist but its watcher survives.
#[test]
fn glimpse_of_nature_and_its_spell_copy_each_draw() {
    let mut s = five_color_setup(&["Teach by Example", "Glimpse of Nature", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    cast(&mut s, "Teach by Example");
    settle(&mut s);
    cast(&mut s, "Glimpse of Nature");
    settle(&mut s);
    let watchers = &s.game().state.delayed_triggers;
    assert_eq!(watchers.len(), 2);
    assert_ne!(watchers[0].source_object(), watchers[1].source_object());
    cast(&mut s, "Gray Ogre");
    assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, 2);
}

const BREACH: &str = "Through the Breach";
const VENGEANCE: &str = "Goryo's Vengeance";
const AZUSA: &str = "Azusa, Lost but Seeking";

#[test]
fn through_the_breach_and_goryos_vengeance_splice_ordered_reveal_payment() {
    use crate::support::{
        game::move_card,
        inspect::{offered_cards, permanent_of, top_spell},
        play::{pay_rest, select_card},
    };
    use managym::state::player::ManaPayment;

    for payment in [ManaPayment::Auto, ManaPayment::Manual] {
        for lose_target in [false, true] {
            let mut s = five_color_unfunded_setup(&[
                "Otherworldly Journey",
                BREACH,
                VENGEANCE,
                AZUSA,
                "Gray Ogre",
                "Hill Giant",
            ]);
            s.game_mut().mana_payment[0] = payment;
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let original = card_of(&s, ogre);
            let giant = force_new_card_in_hand(&mut s, 0, "Hill Giant");
            let legend = plant_in_graveyard(&mut s, 0, AZUSA);
            let vengeance = force_new_card_in_hand(&mut s, 0, VENGEANCE);
            let breach = force_new_card_in_hand(&mut s, 0, BREACH);
            let known = |s: &Scenario, id: ObjectId| {
                s.game().state.fixture_hand(0).contains_key(
                    &s.game().state[crate::support::inspect::now(s, id)].definition_id,
                )
            };
            s.set_player_mana_pool(0, "5WRRB");
            cast(&mut s, "Otherworldly Journey");
            select_card(&mut s, breach);
            assert!(!known(&s, breach));
            assert_eq!(offered_cards(&s), [vengeance]);
            select_card(&mut s, vengeance);
            assert!(known(&s, breach) && known(&s, vengeance) && !known(&s, giant));
            assert!(s.choose_target(Target::Permanent(ogre)));
            assert!(s.choose_target(Target::GraveyardCard(legend)));
            if payment == ManaPayment::Manual {
                pay_rest(&mut s);
            }
            assert_eq!(pool(&s, 0).total(), 0);
            assert_eq!(
                top_spell(&s)
                    .announced_costs
                    .spliced()
                    .filter_map(|(_, id)| id)
                    .collect::<Vec<_>>(),
                [breach, vengeance]
            );
            move_card(&mut s, vengeance, ZoneType::Graveyard);
            assert!(!known(&s, vengeance));
            if lose_target {
                move_card(&mut s, legend, ZoneType::Hand);
            }
            resolve_top(&mut s);
            assert_eq!(zone_of(&s, original), Some(ZoneType::Exile));
            assert_eq!(
                zone_of(&s, legend),
                Some(if lose_target {
                    ZoneType::Hand
                } else {
                    ZoneType::Graveyard
                })
            );
            select_card(&mut s, giant);
            settle(&mut s);
            assert_eq!(
                s.game().state.delayed_triggers.len(),
                if lose_target { 2 } else { 3 }
            );
            for card in [giant, legend]
                .into_iter()
                .take(if lose_target { 1 } else { 2 })
            {
                assert!(s
                    .game()
                    .characteristics(permanent_of(&s, card).unwrap())
                    .keywords
                    .has(Keyword::Haste));
            }
            assert_eq!(zone_of(&s, breach), Some(ZoneType::Hand));
            s.advance_to_active_step(1, StepKind::Upkeep);
            assert_eq!(zone_of(&s, original), Some(ZoneType::Battlefield));
            assert_eq!(zone_of(&s, giant), Some(ZoneType::Graveyard));
            assert_eq!(
                zone_of(&s, legend),
                Some(if lose_target {
                    ZoneType::Hand
                } else {
                    ZoneType::Exile
                })
            );
        }
    }
}

#[test]
fn through_the_breach_can_decline_splice_and_creature_or_put_a_creature_that_reenters() {
    use crate::support::{game::move_card, inspect::offered_cards, play::select_card};
    for put in [true, false] {
        let mut s = five_color_setup(&[BREACH, "Gray Ogre"]);
        let other = force_new_card_in_hand(&mut s, 0, BREACH);
        let creature = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let main = force_new_card_in_hand(&mut s, 0, BREACH);
        cast_card(&mut s, main);
        let remaining = [other, main]
            .into_iter()
            .filter(|&id| zone_of(&s, id) == Some(ZoneType::Hand))
            .collect::<Vec<_>>();
        assert_eq!(remaining.len(), 1);
        assert_eq!(offered_cards(&s), remaining);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert_eq!(offered_cards(&s), [creature]);
        if put {
            select_card(&mut s, creature);
            settle(&mut s);
            assert_eq!(s.game().state.delayed_triggers.len(), 1);
            let bounced = move_card(&mut s, creature, ZoneType::Hand);
            move_card(&mut s, bounced, ZoneType::Battlefield);
            s.advance_to_active_step(1, StepKind::Upkeep);
            assert_eq!(zone_of(&s, creature), Some(ZoneType::Battlefield));
        } else {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            settle(&mut s);
            assert!(s.game().state.delayed_triggers.is_empty());
            assert_eq!(zone_of(&s, creature), Some(ZoneType::Hand));
        }
    }
}

#[test]
fn spliced_through_the_breach_declined_leaves_only_journeys_delayed_trigger() {
    use crate::support::play::select_card;
    use managym::state::player::ManaPayment;
    let mut s =
        five_color_unfunded_setup(&["Otherworldly Journey", BREACH, "Gray Ogre", "Hill Giant"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = force_new_card_in_hand(&mut s, 0, "Hill Giant");
    let breach = force_new_card_in_hand(&mut s, 0, BREACH);
    s.set_player_mana_pool(0, "3WRR");
    cast(&mut s, "Otherworldly Journey");
    select_card(&mut s, breach);
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(s.game().state.delayed_triggers.len(), 1);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Hand));

    // CR 702.47a: revealing the card to splice leaves that same card castable.
    assert_eq!(zone_of(&s, breach), Some(ZoneType::Hand));
    s.set_player_mana_pool(0, "4R");
    crate::support::play::cast_card(&mut s, breach);
    assert_eq!(zone_of(&s, breach), Some(ZoneType::Stack));
}

#[test]
fn through_the_breach_splice_requires_arcane_and_legal_targets() {
    use crate::support::{game::move_card, inspect::offered_cards, play::select_card};
    let mut s = five_color_setup(&[BREACH, VENGEANCE, AZUSA, "Gray Ogre", "Lightning Bolt"]);
    let breach = force_new_card_in_hand(&mut s, 0, BREACH);
    let vengeance = force_new_card_in_hand(&mut s, 0, VENGEANCE);
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    plant_in_graveyard(&mut s, 1, AZUSA);
    assert!(!castable(&mut s, vengeance));
    cast(&mut s, "Lightning Bolt");
    assert!(offered_cards(&s).is_empty());
    target_opponent(&mut s);
    settle(&mut s);
    let creature = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    cast_card(&mut s, breach);
    assert!(offered_cards(&s).is_empty());
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    let legend = plant_in_graveyard(&mut s, 0, AZUSA);
    cast(&mut s, BREACH);
    select_card(&mut s, vengeance);
    assert!(s.choose_target(Target::GraveyardCard(legend)));
    spend_colorless(&mut s);
    move_card(&mut s, legend, ZoneType::Exile);
    resolve_top(&mut s);
    assert!(offered_cards(&s).is_empty());
    assert_eq!(zone_of(&s, creature), Some(ZoneType::Hand));
    assert!(s.game().state.delayed_triggers.is_empty());
}

/// Sensei's Divining Top: `{1}` orders the top three cards (CR 701.20-style
/// look then rearrange), and the second ability draws then puts the Top itself
/// on top of its owner's library, even above the cards it just looked at.
#[test]
fn senseis_divining_top_orders_the_top_three_then_draws_and_returns_itself() {
    use crate::support::{
        game::pin_top,
        inspect::{hand, library_top},
        play::{activate, resolve_top},
    };
    let mut s = five_color_setup(&["Sensei's Divining Top", "Gray Ogre", "Hill Giant"]);
    let top = s.force_permanent_on_battlefield(0, "Sensei's Divining Top");
    let [first, second, third] = pin_top(&mut s, &["Island", "Gray Ogre", "Hill Giant"])
        .try_into()
        .unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, top, 0);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    order_top(&mut s, &[third, first, second]);
    settle(&mut s);
    assert_eq!(
        library_top(&s, 0),
        third,
        "the chosen order puts Hill Giant first"
    );

    let hand_before = hand(&s, 0).len();
    activate(&mut s, top, 1);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), hand_before + 1);
    assert!(
        hand(&s, 0).contains(&third)
            || hand(&s, 0)
                .iter()
                .any(|c| s.game().state[*c].name == "Hill Giant")
    );
    let on_top = library_top(&s, 0);
    assert_eq!(s.game().state[on_top].name, "Sensei's Divining Top");
    assert!(s.game().state.permanents[top].is_none());
}

mod kiki_jiki_mirror_breaker {
    use super::*;

    const KIKI: &str = "Kiki-Jiki, Mirror Breaker";

    fn ogre_copy(s: &Scenario, original: PermanentId) -> PermanentId {
        s.battlefield_permanents_named(0, "Gray Ogre")
            .into_iter()
            .find(|&id| id != original)
            .expect("token copy")
    }

    /// The token copy has haste and is sacrificed at the next end step.
    #[test]
    fn copies_a_nonlegendary_creature_with_haste_and_sacrifices_it_at_end_step() {
        let mut s = five_color_setup(&[KIKI, "Gray Ogre"]);
        let kiki = s.force_permanent_on_battlefield(0, KIKI);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        activate(&mut s, kiki, 0);
        assert!(
            !s.choose_target(Target::Permanent(theirs)),
            "opponent's creature"
        );
        assert!(!s.choose_target(Target::Permanent(kiki)), "legendary");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        let token = ogre_copy(&s, ogre);
        assert!(crate::support::inspect::keywords(&s, token).has(Keyword::Haste));
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre"), vec![ogre]);
    }

    /// The end-step sacrifice still happens after Kiki-Jiki has left.
    #[test]
    fn sacrifice_trigger_survives_kiki_jiki_leaving() {
        let mut s = five_color_setup(&[KIKI, "Gray Ogre"]);
        let kiki = s.force_permanent_on_battlefield(0, KIKI);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        activate(&mut s, kiki, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        let kiki_card = card_of(&s, kiki);
        crate::support::game::move_card(&mut s, kiki_card, ZoneType::Graveyard);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre"), vec![ogre]);
    }

    /// The copy takes the copiable values only: counters on the original do
    /// not carry over.
    #[test]
    fn the_token_copy_does_not_copy_counters() {
        use crate::support::{game::set_counters, inspect::counters};
        let mut s = five_color_setup(&[KIKI, "Gray Ogre"]);
        let kiki = s.force_permanent_on_battlefield(0, KIKI);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        set_counters(
            &mut s,
            ogre,
            managym::state::permanent::CounterKind::PlusOnePlusOne,
            2,
        );
        activate(&mut s, kiki, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        let token = ogre_copy(&s, ogre);
        assert_eq!(counters(&s, token), 0);
        assert_eq!(s.game().characteristics(token).pt(), (2, 2));
    }

    /// Doubling Season doubles the token; each one is sacrificed.
    #[test]
    fn every_token_made_with_doubling_season_is_sacrificed() {
        let mut s = five_color_setup(&[KIKI, "Gray Ogre", "Doubling Season"]);
        let kiki = s.force_permanent_on_battlefield(0, KIKI);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Doubling Season");
        activate(&mut s, kiki, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 3);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre"), vec![ogre]);
    }
}

/// The draw-and-return ability can answer the look ability, and if the Top
/// has left the battlefield by then the card is drawn and the Top stays put.
#[test]
fn senseis_divining_top_second_ability_in_response_and_after_leaving() {
    use crate::support::{
        game::move_card,
        inspect::{hand, library_top},
        play::{activate, resolve_top},
    };
    let mut s = five_color_setup(&["Sensei's Divining Top", "Gray Ogre"]);
    let top = s.force_permanent_on_battlefield(0, "Sensei's Divining Top");
    let top_card = card_of(&s, top);
    s.game_mut().scenario_refresh_priority().unwrap();
    let mut left = s.clone();

    activate(&mut s, top, 0);
    spend_colorless(&mut s);
    activate(&mut s, top, 1);
    let before = hand(&s, 0).len();
    resolve_top(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1, "drew in response");
    assert_eq!(
        s.game().state[library_top(&s, 0)].name,
        "Sensei's Divining Top"
    );
    // Ruling fda2462c10ad: the look ability resolves after the Top went back,
    // so the Top is one of the three cards it rearranges.
    resolve_top(&mut s);
    let seen = top_cards(&s, 3);
    assert!(
        seen.iter()
            .any(|&card| s.game().state[card].name == "Sensei's Divining Top"),
        "the Top is among the top three"
    );
    order_top(&mut s, &[seen[2], seen[1], seen[0]]);
    settle(&mut s);
    assert_eq!(library_top(&s, 0), seen[2]);
    assert_eq!(zone_of(&s, top_card), Some(ZoneType::Library));

    activate(&mut left, top, 1);
    move_card(&mut left, top_card, ZoneType::Graveyard);
    let before = hand(&left, 0).len();
    resolve_top(&mut left);
    settle(&mut left);
    assert_eq!(hand(&left, 0).len(), before + 1, "still draws");
    assert_eq!(zone_of(&left, top_card), Some(ZoneType::Graveyard));
}

/// The top `n` cards of player 0's library, top first.
fn top_cards(s: &Scenario, n: usize) -> Vec<ObjectId> {
    crate::support::inspect::library(s, 0)
        .into_iter()
        .rev()
        .take(n)
        .collect()
}

/// Answer the Top's pending `OrderLibrary` decision, first listed on top.
fn order_top(s: &mut Scenario, order: &[ObjectId]) {
    let order = order
        .iter()
        .map(|&object| managym::experience::ObjectRenderId {
            entity: s.game().state[object].id.0,
            incarnation: object.generation(),
        })
        .collect();
    s.game_mut()
        .submit(
            None,
            &managym::flow::decision_group::DecisionChoice::OrderLibrary { order },
        )
        .unwrap();
}

/// CR 400.3: a stolen Top returns to its owner's library, while its
/// controller draws from their own.
#[test]
fn senseis_divining_top_goes_to_its_owners_library_when_controlled_by_another() {
    use crate::support::game::{enter_battlefield, put_onto_battlefield};
    use crate::support::{
        inspect::{hand, library, library_top},
        play::{activate, resolve_top},
    };
    let mut s = five_color_setup(&["Sensei's Divining Top", "Zealous Conscripts"]);
    let top = put_onto_battlefield(&mut s, 1, "Sensei's Divining Top");
    enter_battlefield(&mut s, "Zealous Conscripts");
    crate::support::play::pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(top)));
    settle(&mut s);
    assert_eq!(
        s.game().state.permanents[top].as_ref().unwrap().controller,
        PlayerId(0)
    );
    let mine = library(&s, 0).len();
    let theirs = library(&s, 1).len();
    let before = hand(&s, 0).len();
    activate(&mut s, top, 1);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1, "the controller draws");
    assert_eq!(library(&s, 0).len(), mine - 1);
    assert_eq!(
        library(&s, 1).len(),
        theirs + 1,
        "the Top goes to its owner"
    );
    assert_eq!(
        s.game().state[library_top(&s, 1)].name,
        "Sensei's Divining Top"
    );
}

/// `{1}` looks at as many cards as the library has, up to three: an empty or
/// one-card library has nothing to rearrange, and two cards can swap.
#[test]
fn senseis_divining_top_look_with_a_short_library() {
    use crate::support::{
        game::shorten_library,
        play::{activate, resolve_top},
    };
    for left in [0usize, 1, 2] {
        let mut s = five_color_setup(&["Sensei's Divining Top"]);
        let top = s.force_permanent_on_battlefield(0, "Sensei's Divining Top");
        shorten_library(&mut s, 0, left);
        let kept = top_cards(&s, 3);
        assert_eq!(kept.len(), left);
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, top, 0);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        let mut expected = kept.clone();
        if left == 2 {
            expected.reverse();
            order_top(&mut s, &expected);
        }
        settle(&mut s);
        assert_eq!(top_cards(&s, 3), expected, "{left} cards left");
        assert!(s.game().state.stack_objects.is_empty());
    }
}

/// The cards the Top shows are known to its controller alone.
#[test]
fn senseis_divining_top_look_is_concealed_from_the_opponent() {
    use crate::support::{
        game::pin_top,
        play::{activate, resolve_top},
    };
    use managym::agent::observation::Observation;
    let mut s = five_color_setup(&["Sensei's Divining Top", "Gray Ogre", "Hill Giant"]);
    let top = s.force_permanent_on_battlefield(0, "Sensei's Divining Top");
    let pinned = pin_top(&mut s, &["Island", "Gray Ogre", "Hill Giant"]);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, top, 0);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    order_top(&mut s, &[pinned[2], pinned[1], pinned[0]]);
    settle(&mut s);
    let mine = Observation::for_player(s.game(), PlayerId(0));
    let theirs = Observation::for_player(s.game(), PlayerId(1));
    assert!(
        !mine.agent.known_library.is_empty(),
        "the controller knows what they ordered"
    );
    assert!(
        theirs.opponent.known_library.is_empty(),
        "the opponent learns nothing"
    );
}

/// Hullbreacher replaces the Top's draw with a Treasure for its controller,
/// but the rest of the ability still puts the Top on top of the library.
#[test]
fn senseis_divining_top_still_goes_on_top_when_hullbreacher_replaces_the_draw() {
    use crate::support::{
        inspect::{hand, library_top},
        play::{activate, resolve_top},
    };
    let mut s = five_color_setup(&["Sensei's Divining Top", "Hullbreacher"]);
    let top = s.force_permanent_on_battlefield(0, "Sensei's Divining Top");
    s.force_permanent_on_battlefield(1, "Hullbreacher");
    s.game_mut().scenario_refresh_priority().unwrap();
    let before = hand(&s, 0).len();
    activate(&mut s, top, 1);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before, "the draw was replaced");
    assert_eq!(s.battlefield_permanents_named(1, "Treasure Token").len(), 1);
    assert_eq!(
        s.game().state[library_top(&s, 0)].name,
        "Sensei's Divining Top"
    );
}

/// Commune with Nature puts a chosen creature from the top five into hand
/// and the rest on the bottom; declining puts all five on the bottom.
#[test]
fn commune_with_nature_takes_a_creature_and_bottoms_the_rest() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, pin_top},
        inspect::{library, now, offered_cards, zone_of},
        play::{cast_card, choose, pass_until, select_card, settle, spend_colorless},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::zone::ZoneType,
    };
    for take in [true, false] {
        let mut s = five_color_setup(&["Commune with Nature", "Gray Ogre", "Hill Giant"]);
        let top = pin_top(
            &mut s,
            &["Gray Ogre", "Hill Giant", "Forest", "Forest", "Forest"],
        );
        let card = force_new_card_in_hand(&mut s, 0, "Commune with Nature");
        cast_card(&mut s, card);
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        assert_eq!(offered_cards(&s).len(), 2);
        if take {
            select_card(&mut s, top[0]);
        } else {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        settle(&mut s);
        let lib = library(&s, 0);
        for (i, id) in top.iter().enumerate() {
            let object = now(&s, *id);
            if take && i == 0 {
                assert_eq!(zone_of(&s, object), Some(ZoneType::Hand));
            } else {
                assert_eq!(zone_of(&s, object), Some(ZoneType::Library));
                assert!(lib[lib.len() - 5..].contains(&object) || lib[..5].contains(&object));
            }
        }
    }
}

/// Lava Spike hits only players and planeswalkers, never creatures.
#[test]
fn lava_spike_deals_three_to_a_player_and_cannot_target_a_creature() {
    use crate::support::{
        game::five_color_setup,
        inspect::offered_targets,
        play::{cast, pay_rest, settle},
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_setup(&["Lava Spike", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Lava Spike");
    let offered = offered_targets(&s);
    assert!(!offered.contains(&Target::Permanent(ogre)));
    assert!(offered.contains(&Target::Player(PlayerId(1))));
    let life = s.life(1);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.life(1), life - 3);
}

/// Spliced onto Lava Spike (CR 702.47), Desperate Ritual's text runs after
/// the Spike's damage, so {R}{R}{R} lands in the pool as the spell resolves.
#[test]
fn desperate_ritual_spliced_onto_lava_spike_adds_three_red_after_the_damage() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast, pay_rest, select_card, settle},
    };
    let mut s = five_color_unfunded_setup(&["Lava Spike", "Desperate Ritual"]);
    let ritual = force_new_card_in_hand(&mut s, 0, "Desperate Ritual");
    s.set_player_mana_pool(0, "RR1");
    cast(&mut s, "Lava Spike");
    select_card(&mut s, ritual);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pay_rest(&mut s);
    let life = s.life(1);
    settle(&mut s);
    assert_eq!(s.life(1), life - 3);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 3);
    assert_eq!(zone_of(&s, ritual), Some(ZoneType::Hand));
}

/// Desperate Ritual adds {R}{R}{R} on resolution (it is a spell, not a mana
/// ability).
#[test]
fn desperate_ritual_adds_three_red_as_it_resolves() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{cast, pay_rest, settle},
    };
    let mut s = five_color_unfunded_setup(&["Desperate Ritual"]);
    s.set_player_mana_pool(0, "1R");
    cast(&mut s, "Desperate Ritual");
    pay_rest(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 3);
}
