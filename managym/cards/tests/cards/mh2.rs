//! Modern Horizons 2 card behavior.

#[test]
fn foundations_5d_vile_entomber() {
    use managym::state::zone::ZoneType;
    crate::assert_required_library_search("Vile Entomber", ZoneType::Graveyard);
}

#[test]
fn cr_606_5_carth_changes_positive_and_negative_loyalty_costs() {
    use crate::support::{
        game::{five_color_setup, set_counters, until_end_of_turn},
        inspect::has_action,
        play::{activate, settle},
    };
    use managym::{
        agent::action::Action,
        state::{
            card::CardType, effect::Modification, game_object::Target, permanent::CounterKind,
        },
    };

    let mut s = five_color_setup(&["Carth the Lion", "Chandra, Flameshaper", "Bear Cub"]);
    s.force_permanent_on_battlefield(0, "Carth the Lion");
    let walker = s.force_permanent_on_battlefield(0, "Chandra, Flameshaper");
    let bear = s.force_permanent_on_battlefield(0, "Bear Cub");
    set_counters(&mut s, walker, CounterKind::Loyalty, 3);
    let mut plus = s.clone();
    activate(&mut plus, walker, 1);
    assert!(plus.choose_target(Target::Permanent(bear)));
    assert_eq!(
        plus.game().state.permanents[walker]
            .as_ref()
            .unwrap()
            .counter_count(CounterKind::Loyalty),
        5
    );

    let mut nonplaneswalker = s.clone();
    until_end_of_turn(
        &mut nonplaneswalker,
        walker,
        Modification::SetTypes {
            types: vec![CardType::Artifact],
            subtypes: vec![],
        },
    );
    activate(&mut nonplaneswalker, walker, 1);
    assert!(nonplaneswalker.choose_target(Target::Permanent(bear)));
    assert_eq!(
        nonplaneswalker.game().state.permanents[walker]
            .as_ref()
            .unwrap()
            .counter_count(CounterKind::Loyalty),
        4
    );

    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(has_action(
        &s,
        |a| matches!(a, Action::ActivateAbility { permanent, ability_index: 2, .. } if *permanent == walker)
    ));
    activate(&mut s, walker, 2);
    crate::support::play::choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert!(
        s.game().state.permanents[walker].is_none(),
        "the cost removed all three loyalty"
    );
    settle(&mut s);
}

#[test]
fn cr_606_5_locked_loyalty_cost_survives_carth_changing_control_or_leaving() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_card, move_to_hand, set_counters},
        inspect::{card_of, top_activation},
        play::{activate, pay_rest},
    };
    use managym::{
        flow::{event::GameEvent, game::PendingChoice, payment::CostComponent},
        state::{
            card::{ActivatedAbilityDefinition, LoyaltyCost},
            effect::{Affected, EffectDuration, Modification},
            game_object::PlayerId,
            mana::ManaCost,
            permanent::CounterKind,
            zone::ZoneType,
        },
    };

    for (printed, removed, delta) in [(-3, 1, -1), (-1, 2, 0)] {
        let mut s = five_color_unfunded_setup(&["Carth the Lion", "Chandra, Flameshaper"]);
        let carth = s.force_permanent_on_battlefield(0, "Carth the Lion");
        let walker = s.force_permanent_on_battlefield(0, "Chandra, Flameshaper");
        let walker_object = card_of(&s, walker);
        s.force_permanent_on_battlefield(0, "Mountain");
        move_to_hand(&mut s, "Forest");
        move_to_hand(&mut s, "Swamp");
        set_counters(&mut s, walker, CounterKind::Loyalty, 5);
        s.game_mut().state[walker_object].activated_abilities = vec![ActivatedAbilityDefinition {
            mana_cost: ManaCost::parse("{R}"),
            costs: vec![
                managym::state::ability::PaymentCost::Loyalty(LoyaltyCost::Fixed(printed)),
                managym::state::ability::PaymentCost::Discard,
                managym::state::ability::PaymentCost::AddCounters {
                    kind: CounterKind::Loyalty,
                    count: 2,
                },
                managym::state::ability::PaymentCost::remove_counters(
                    CounterKind::Loyalty,
                    removed,
                ),
            ],
            ..Default::default()
        }];
        activate(&mut s, walker, 0);
        let Some(PendingChoice::Pay { payment, .. }) = &s.game().pending_choice else {
            panic!("expected locked mana payment");
        };
        let value = serde_json::to_value(payment).unwrap();
        assert!(payment.owed.contains(&CostComponent::Loyalty(delta)));
        assert!(value["owed"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!({"Loyalty": delta})));

        let mut fork = s.clone();
        fork.restore(&s.snapshot());
        let carth_object = card_of(&s, carth);
        move_card(&mut s, carth_object, ZoneType::Graveyard);
        fork.game_mut().apply_continuous(
            None,
            PlayerId(1),
            [Affected::Object(carth_object)],
            Modification::Control,
            EffectDuration::EndOfTurn,
        );
        assert_eq!(
            fork.game().state.permanents[carth]
                .as_ref()
                .unwrap()
                .controller,
            PlayerId(1),
        );
        for s in [&mut s, &mut fork] {
            pay_rest(s);
            assert_eq!(top_activation(s).loyalty_change, Some(delta));
            assert_eq!(
                s.game().state.permanents[walker]
                    .as_ref()
                    .unwrap()
                    .counter_count(CounterKind::Loyalty),
                5 + delta
            );
            assert!(s.game_mut().drain_events().iter().any(|event| matches!(
                event,
                GameEvent::LoyaltyAbilityActivated { counters_removed, .. }
                    if *counters_removed == delta.unsigned_abs()
            )));
        }
    }
}

#[test]
fn cr_606_5_combined_loyalty_cost_sets_offers_and_trigger_thresholds() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::{card_of, hand, has_action, top_activation},
        play::{activate, choose_mode, settle},
    };
    use managym::{
        agent::action::Action,
        flow::event::GameEvent,
        state::{
            card::{ActivatedAbilityDefinition, LoyaltyCost},
            permanent::CounterKind,
        },
    };

    for (symbol, starting, removed, delta) in [
        (LoyaltyCost::Fixed(-3), 2, 1, -1),
        (LoyaltyCost::Fixed(-1), 1, 2, 0),
        (LoyaltyCost::MinusX, 2, 1, -1),
    ] {
        let mut s = five_color_setup(&[
            "Carth the Lion",
            "Chandra, Flameshaper",
            "Way of the Mind Sculptor",
        ]);
        s.force_permanent_on_battlefield(0, "Carth the Lion");
        s.force_permanent_on_battlefield(0, "Way of the Mind Sculptor");
        let walker = s.force_permanent_on_battlefield(0, "Chandra, Flameshaper");
        let object = card_of(&s, walker);
        set_counters(&mut s, walker, CounterKind::Loyalty, starting);
        s.game_mut().state[object].activated_abilities = vec![ActivatedAbilityDefinition {
            costs: vec![
                managym::state::ability::PaymentCost::Loyalty(symbol),
                managym::state::ability::PaymentCost::AddCounters {
                    kind: CounterKind::Loyalty,
                    count: 2,
                },
                managym::state::ability::PaymentCost::remove_counters(
                    CounterKind::Loyalty,
                    removed,
                ),
            ],
            ..Default::default()
        }];
        s.game_mut().scenario_refresh_priority().unwrap();
        let offered = |a: &Action| {
            matches!(
                a,
                Action::ActivateAbility { permanent, ability_index: 0, .. } if *permanent == walker
            )
        };
        assert!(has_action(&s, offered));
        s.game_mut().drain_events();
        let cards = hand(&s, 0).len();
        activate(&mut s, walker, 0);
        if symbol == LoyaltyCost::MinusX {
            let values = s
                .action_space()
                .actions
                .iter()
                .filter_map(|action| match action {
                    Action::ChooseMode { mode, .. } => Some(*mode),
                    _ => None,
                });
            assert_eq!(values.collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
            choose_mode(&mut s, 3);
        }
        assert_eq!(top_activation(&s).loyalty_change, Some(delta));
        assert_eq!(
            s.game().state.permanents[walker]
                .as_ref()
                .unwrap()
                .counter_count(CounterKind::Loyalty),
            starting + delta
        );
        let events = s.game_mut().drain_events();
        assert!(!events.iter().any(|event| matches!(
            event,
            GameEvent::CountersPut { permanent, kind: CounterKind::Loyalty, .. }
                if *permanent == walker
        )));
        assert_eq!(
            events
                .iter()
                .filter_map(|event| match event {
                    GameEvent::LoyaltyAbilityActivated {
                        source_object,
                        counters_removed,
                        ..
                    } if *source_object == object => Some(*counters_removed),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            [delta.unsigned_abs()]
        );
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), cards);
        assert!(!has_action(&s, offered));
    }
}

/// Tireless Provisioner makes a Food or a Treasure, as chosen, whenever a land
/// enters under its controller.
#[test]
fn tireless_provisioner_makes_the_chosen_token_on_landfall() {
    use crate::support::{
        game::five_color_setup,
        play::{choose_mode, settle},
    };
    for (mode, token) in [(0, "Food Token"), (1, "Treasure Token")] {
        let mut s = five_color_setup(&["Tireless Provisioner", "Forest"]);
        s.force_permanent_on_battlefield(0, "Tireless Provisioner");
        s.game_mut().scenario_refresh_priority().unwrap();
        let forest = crate::support::inspect::library_card(&s, 0, "Forest");
        crate::support::game::move_card(
            &mut s,
            forest,
            managym::state::zone::ZoneType::Battlefield,
        );
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::pass_until(&mut s, managym::agent::action::ActionSpaceKind::Modal);
        choose_mode(&mut s, mode);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, token).len(), 1, "{token}");
        let other = if mode == 0 {
            "Treasure Token"
        } else {
            "Food Token"
        };
        assert!(s.battlefield_permanents_named(0, other).is_empty());
    }
}

#[test]
fn carth_modifiers_stack_and_the_combined_payment_is_replaced_once() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup},
        inspect::{card_of, counters_of, permanent_of},
        play::{activate, cast, resolve_top, settle, spend_colorless},
    };
    use managym::state::{
        card::{CardType, ReplacementEffect},
        game_object::Target,
        permanent::CounterKind,
        predicate::CardPredicate,
    };

    for replace in [false, true] {
        let mut s = five_color_setup(&[
            "Carth the Lion",
            "Sakashima of a Thousand Faces",
            "Chandra, Flameshaper",
            "Gray Ogre",
        ]);
        let carth = s.force_permanent_on_battlefield(0, "Carth the Lion");
        let walker = enter_battlefield(&mut s, "Chandra, Flameshaper");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        if replace {
            // A replacement that applies to placement from costs as well as effects.
            let source = card_of(&s, ogre);
            s.game_mut().state[source].replacement_effects.push(
                ReplacementEffect::ModifyCounters {
                    controlled_by: managym::state::ability::Actor::You,
                    effects_only: false,
                    kind: Some(CounterKind::Loyalty),
                    predicate: CardPredicate::card_type(CardType::Planeswalker),
                    multiplier: 2,
                    additional: 1,
                    who: managym::state::ability::Actor::AnyPlayer,
                    divisor: 1,
                    players: false,
                },
            );
        }
        let copy = cast(&mut s, "Sakashima of a Thousand Faces");
        spend_colorless(&mut s);
        assert_eq!(
            s.game().state.stack_objects.len(),
            1,
            "{:?}",
            s.action_space()
        );
        resolve_top(&mut s);
        let offer = format!("{:?}", s.action_space());
        assert!(s.choose_target(Target::Permanent(carth)), "{offer}");
        settle(&mut s);
        let copied = permanent_of(&s, copy).unwrap();
        assert_eq!(s.game().characteristics(copied).name, "Carth the Lion");

        let starting = counters_of(&s, walker, CounterKind::Loyalty);
        activate(&mut s, walker, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        let added = if replace { 7 } else { 3 };
        assert_eq!(
            counters_of(&s, walker, CounterKind::Loyalty),
            starting + added
        );
    }
}

#[test]
fn power_depot_restricts_mana_and_moves_its_counters_as_a_land() {
    use crate::support::{
        game::{five_color_setup, move_to_hand, set_counters},
        inspect::{card_of, counters_of, permanent_named},
        play::{activate, choose, resolve_top, select_card, settle},
    };
    use managym::{
        agent::action::Action,
        state::{permanent::CounterKind, target::Target},
    };

    let mut s = five_color_setup(&["Power Depot", "Arcbound Ravager"]);
    move_to_hand(&mut s, "Power Depot");
    choose(&mut s, |a| matches!(a, Action::PlayLand { .. }));
    settle(&mut s);
    let depot = permanent_named(&s, "Power Depot");
    assert_eq!(counters_of(&s, depot, CounterKind::PlusOnePlusOne), 1);
    let view = s.game().characteristics(depot);
    assert!(view.activated_abilities[1]
        .mana_choices()
        .unwrap()
        .iter()
        .all(|mana| {
            let (class, _) = mana.amounts_by_class().nth(1).unwrap();
            class.unwrap().restriction.as_ref().unwrap().describe()
                == "artifact spells or abilities of artifacts"
        }));
    drop(view);
    // The Depot dies as a noncreature land, and the counters moved are those
    // it last had (CR 603.10a). The Ravager is the only artifact creature.
    set_counters(&mut s, depot, CounterKind::PlusOnePlusOne, 3);
    let ravager = s.force_permanent_on_battlefield(0, "Arcbound Ravager");
    set_counters(&mut s, ravager, CounterKind::PlusOnePlusOne, 1);
    let card = card_of(&s, depot);
    activate(&mut s, ravager, 0);
    select_card(&mut s, card);
    assert!(s.choose_target(Target::Permanent(ravager)));
    resolve_top(&mut s);
    crate::support::play::choose_mode(&mut s, 0);
    settle(&mut s);
    // One it had, three from the Depot, one for the sacrifice.
    assert_eq!(counters_of(&s, ravager, CounterKind::PlusOnePlusOne), 5);
}

#[test]
fn power_depot_is_only_ever_a_land_play() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::{can_cast, can_play_land},
    };

    let mut s = five_color_setup(&["Power Depot"]);
    let depot = move_to_hand(&mut s, "Power Depot");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_play_land(&s, depot));
    assert!(!can_cast(&s, depot));
}

#[test]
fn power_depot_killed_by_minus_counters_passes_on_its_plus_counters() {
    use crate::support::{
        game::{animate, five_color_setup, set_counters},
        inspect::counters_of,
        play::{resolve_top, settle},
    };
    use managym::state::{permanent::CounterKind, target::Target};

    let mut s = five_color_setup(&["Power Depot", "Arcbound Ravager"]);
    let ravager = s.force_permanent_on_battlefield(0, "Arcbound Ravager");
    set_counters(&mut s, ravager, CounterKind::PlusOnePlusOne, 1);
    let depot = s.force_permanent_on_battlefield(0, "Power Depot");
    animate(&mut s, depot);
    set_counters(&mut s, depot, CounterKind::PlusOnePlusOne, 2);
    set_counters(&mut s, depot, CounterKind::MinusOneMinusOne, 2);
    // State-based actions: toughness 0 (CR 704.5f).
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    assert!(s.game().state.permanents[depot].is_none());
    assert!(s.choose_target(Target::Permanent(ravager)));
    resolve_top(&mut s);
    crate::support::play::choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(counters_of(&s, ravager, CounterKind::PlusOnePlusOne), 3);
}

/// CR 702.43a: moving the counters is a "may", chosen as the trigger resolves.
#[test]
fn modular_counters_may_be_left_behind() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::counters_of,
        play::{bolt, choose_mode, resolve_top},
    };
    use managym::state::{permanent::CounterKind, target::Target};

    let mut s = five_color_setup(&["Arcbound Ravager", "Lightning Bolt"]);
    let dying = s.force_permanent_on_battlefield(0, "Arcbound Ravager");
    set_counters(&mut s, dying, CounterKind::PlusOnePlusOne, 1);
    let other = s.force_permanent_on_battlefield(0, "Arcbound Ravager");
    set_counters(&mut s, other, CounterKind::PlusOnePlusOne, 1);
    bolt(&mut s, dying);
    assert!(s.choose_target(Target::Permanent(other)));
    resolve_top(&mut s);
    choose_mode(&mut s, 1);
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(counters_of(&s, other, CounterKind::PlusOnePlusOne), 1);
}

/// CR 603.3d: with no artifact creature the trigger has no target and leaves
/// the stack.
#[test]
fn modular_with_no_artifact_creature_does_nothing() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::counters_of,
        play::{bolt, settle},
    };
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Arcbound Ravager", "Gray Ogre", "Lightning Bolt"]);
    let dying = s.force_permanent_on_battlefield(0, "Arcbound Ravager");
    set_counters(&mut s, dying, CounterKind::PlusOnePlusOne, 1);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    bolt(&mut s, dying);
    settle(&mut s);
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 0);
}

/// An animated Inkmoth Nexus is an artifact creature, and each death of a
/// Depot moves the counters it had that time.
#[test]
fn modular_moves_each_deaths_counters_to_an_animated_nexus() {
    use crate::support::{
        game::{animate, five_color_setup, move_card, set_counters},
        inspect::{card_of, counters_of, permanent_named},
        play::{activate, bolt, choose, choose_mode, resolve_top, settle},
    };
    use managym::{
        agent::action::Action,
        state::{permanent::CounterKind, target::Target, zone::ZoneType},
    };

    let mut s = five_color_setup(&["Power Depot", "Inkmoth Nexus", "Lightning Bolt"]);
    let nexus = s.force_permanent_on_battlefield(0, "Inkmoth Nexus");
    // Its own ability: that is what makes it an artifact creature.
    s.set_player_mana_pool(0, "1");
    activate(&mut s, nexus, 0);
    resolve_top(&mut s);
    let mut depot = s.force_permanent_on_battlefield(0, "Power Depot");
    let card = card_of(&s, depot);
    for (counters, total) in [(2, 2), (3, 5)] {
        animate(&mut s, depot);
        set_counters(&mut s, depot, CounterKind::PlusOnePlusOne, counters);
        bolt(&mut s, depot);
        assert!(s.choose_target(Target::Permanent(nexus)));
        resolve_top(&mut s);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(counters_of(&s, nexus, CounterKind::PlusOnePlusOne), total);
        if counters == 2 {
            // Back to hand and played again: a new object with its own counters.
            move_card(&mut s, card, ZoneType::Hand);
            s.game_mut().scenario_refresh_priority().unwrap();
            choose(&mut s, |a| matches!(a, Action::PlayLand { .. }));
            settle(&mut s);
            depot = permanent_named(&s, "Power Depot");
        }
    }
}

#[test]
fn prismatic_ending_exiles_a_permanent_up_to_the_colors_spent() {
    use crate::support::play::{cast_owned, choose_mode, settle, spend_colorless};
    let mut s = crate::support::game::five_color_setup(&[
        "Prismatic Ending",
        "Llanowar Elves",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(1, "Llanowar Elves");
    s.set_player_mana_pool(0, "W");
    cast_owned(&mut s, "Prismatic Ending");
    choose_mode(&mut s, 0);
    s.choose_target_named("Llanowar Elves");
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(1, "Llanowar Elves")
        .is_empty());
}

/// The blockers offered at least one attacker when `attacker` attacks.
fn legal_blocks(
    s: &mut crate::support::game::Scenario,
    attacker: managym::state::game_object::PermanentId,
) -> Vec<(
    managym::state::game_object::PermanentId,
    Vec<managym::state::game_object::PermanentId>,
)> {
    let mut blocks = crate::support::cards::blocks_against(s, attacker);
    blocks.retain(|(_, offered)| !offered.is_empty());
    blocks
}

/// CR 702.28b: shadow blocks and is blocked only across shadow.
#[test]
fn cr_702_28b_shadow_creatures_block_and_are_blocked_only_by_shadow() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&["Dauthi Voidwalker", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let shadow_attacker = s.force_permanent_on_battlefield(0, "Dauthi Voidwalker");
    assert!(legal_blocks(&mut s.clone(), shadow_attacker).is_empty());

    let shadow_blocker = s.force_permanent_on_battlefield(1, "Dauthi Voidwalker");
    assert_eq!(
        legal_blocks(&mut s, shadow_attacker),
        [(shadow_blocker, vec![shadow_attacker])]
    );

    // A shadow creature can't block a creature without shadow.
    let mut s = five_color_setup(&["Dauthi Voidwalker", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Dauthi Voidwalker");
    let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert!(legal_blocks(&mut s, attacker).is_empty());
    let _ = ogre;
}

/// CR 509.1b example: shadow plus flying needs a blocker with both.
#[test]
fn cr_509_1b_shadow_and_flying_need_a_blocker_with_both() {
    use crate::support::game::{five_color_setup, until_end_of_turn};
    use managym::state::{
        card::{Keyword, Keywords},
        effect::Modification,
    };

    let mut s = five_color_setup(&["Dauthi Voidwalker"]);
    let attacker = s.force_permanent_on_battlefield(0, "Dauthi Voidwalker");
    until_end_of_turn(
        &mut s,
        attacker,
        Modification::AddKeywords(Keywords::of(&[Keyword::Flying])),
    );
    let shadow = s.force_permanent_on_battlefield(1, "Dauthi Voidwalker");
    assert!(legal_blocks(&mut s.clone(), attacker).is_empty());
    until_end_of_turn(
        &mut s,
        shadow,
        Modification::AddKeywords(Keywords::of(&[Keyword::Reach])),
    );
    assert_eq!(legal_blocks(&mut s, attacker), [(shadow, vec![attacker])]);
}

/// CR 702.36b: fear is blocked only by artifact and/or black creatures.
#[test]
fn cr_702_36b_fear_is_blocked_only_by_black_or_artifact_creatures() {
    use crate::support::game::{five_color_setup, until_end_of_turn};
    use managym::state::{
        card::{Keyword, Keywords},
        effect::Modification,
    };

    let mut s = five_color_setup(&["Gray Ogre", "Vile Entomber", "Bear Cub"]);
    let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
    until_end_of_turn(
        &mut s,
        attacker,
        Modification::AddKeywords(Keywords::of(&[Keyword::Fear])),
    );
    s.force_permanent_on_battlefield(1, "Bear Cub");
    assert!(legal_blocks(&mut s.clone(), attacker).is_empty());
    let black = s.force_permanent_on_battlefield(1, "Vile Entomber");
    assert_eq!(legal_blocks(&mut s, attacker), [(black, vec![attacker])]);
}

/// Dauthi Voidwalker exiles opponents' cards with void counters (never
/// tokens or its controller's cards), and any Voidwalker can play one free.
#[test]
fn dauthi_voidwalker_exiles_opponent_cards_with_void_counters_and_plays_one_free() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{activate, bolt, castable, settle},
    };
    use managym::state::{game_object::PlayerId, permanent::CounterKind, zone::ZoneType};

    let mut s = five_color_setup(&[
        "Dauthi Voidwalker",
        "Gray Ogre",
        "Bear Cub",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Dauthi Voidwalker");
    let mine = s.force_permanent_on_battlefield(0, "Bear Cub");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    bolt(&mut s, mine);
    settle(&mut s);
    assert_eq!(
        s.game()
            .state
            .zones
            .zone_objects(ZoneType::Graveyard, PlayerId(0))
            .len(),
        2,
        "own card (and the Bolt) go to the graveyard"
    );
    s.set_player_mana_pool(0, "R");
    bolt(&mut s, theirs);
    settle(&mut s);
    let exile = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Exile, PlayerId(1))
        .to_vec();
    let [exiled] = exile[..] else {
        panic!("expected the Ogre in exile, got {exile:?}");
    };
    assert_eq!(
        s.game().state.object_counters[&exiled].get(CounterKind::Void),
        1
    );
    assert!(s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Graveyard, PlayerId(1))
        .is_empty());

    // A second Voidwalker plays the card; the marker lives on the card.
    let walker = s.force_permanent_on_battlefield(0, "Dauthi Voidwalker");
    clear_summoning_sickness(&mut s, walker);
    assert!(!castable(&mut s, exiled));
    activate(&mut s, walker, 0);
    settle(&mut s);
    assert!(castable(&mut s, exiled));
    cast_card(&mut s, exiled);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}

/// Ruling 2021-06-18: tokens still die under Dauthi Voidwalker.
#[test]
fn dauthi_voidwalker_leaves_dying_tokens_to_cease_in_the_graveyard() {
    use crate::support::{
        game::five_color_setup,
        play::{bolt, settle},
    };
    use managym::state::{game_object::PlayerId, zone::ZoneType};

    let mut s = five_color_setup(&["Dauthi Voidwalker", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Dauthi Voidwalker");
    s.game_mut().create_token("token.bear_2_2_g", PlayerId(1));
    let bear = s.battlefield_permanents_named(1, "Bear Token")[0];
    bolt(&mut s, bear);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Bear Token").is_empty());
    assert!(s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Exile, PlayerId(1))
        .is_empty());
}

/// Ruling 2021-06-18: a card discarded by an opponent is exiled with a void
/// counter instead of reaching the graveyard (CR 614.6, 122.1).
#[test]
fn dauthi_voidwalker_exiles_cards_an_opponent_discards() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast, choose_mode, settle, spend_colorless, target_opponent},
    };
    use managym::agent::action::ActionSpaceKind;
    use managym::state::{game_object::PlayerId, permanent::CounterKind, zone::ZoneType};

    let mut s = five_color_setup(&["Dauthi Voidwalker", "Mind Twist", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Dauthi Voidwalker");
    for _ in 0..4 {
        force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    }
    cast(&mut s, "Mind Twist");
    choose_mode(&mut s, 1);
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        target_opponent(&mut s);
    }
    spend_colorless(&mut s);
    settle(&mut s);
    let exile = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Exile, PlayerId(1))
        .to_vec();
    assert_eq!(exile.len(), 1);
    assert_eq!(
        s.game().state.object_counters[&exile[0]].get(CounterKind::Void),
        1
    );
    // The exiled card was still discarded (CR 701.9c), so discard triggers see it.
    assert_eq!(s.game().state.turn.history[1].cards_discarded, 1);
    assert!(s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Graveyard, PlayerId(1))
        .is_empty());
}

/// Rulings 2021-06-18: playing an exiled card still follows normal timing
/// (CR 601.3) and still requires its additional costs (CR 601.2b, 118.9d).
#[test]
fn dauthi_voidwalker_play_permission_keeps_timing_and_additional_costs() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, force_new_card_in_hand},
        play::{activate, cast, castable, choose_mode, settle, spend_colorless, target_opponent},
    };
    use managym::agent::action::ActionSpaceKind;
    use managym::state::{game_object::PlayerId, zone::ZoneType};

    let mut s = five_color_setup(&[
        "Dauthi Voidwalker",
        "Mind Twist",
        "Thrill of Possibility",
        "Gray Ogre",
        "Lightning Bolt",
        "Lightning Bolt",
    ]);
    let walker = s.force_permanent_on_battlefield(0, "Dauthi Voidwalker");
    clear_summoning_sickness(&mut s, walker);
    force_new_card_in_hand(&mut s, 1, "Thrill of Possibility");
    cast(&mut s, "Mind Twist");
    choose_mode(&mut s, 1);
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        target_opponent(&mut s);
    }
    spend_colorless(&mut s);
    settle(&mut s);
    let exile = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Exile, PlayerId(1))
        .to_vec();
    let [thrill] = exile[..] else {
        panic!("expected Thrill in exile, got {exile:?}");
    };
    activate(&mut s, walker, 0);
    settle(&mut s);

    // The additional discard cost is still owed; with no card to discard the
    // free cast is unavailable.
    assert!(!castable(&mut s, thrill));
    force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    assert!(castable(&mut s, thrill));
}

/// Ruling 2021-06-18: a card played through Dauthi Voidwalker keeps its
/// normal timing (CR 601.3).
#[test]
fn dauthi_voidwalker_play_permission_keeps_sorcery_timing() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{activate, bolt, castable, settle},
    };
    use managym::state::{game_object::PlayerId, zone::ZoneType};

    let mut s = five_color_setup(&["Dauthi Voidwalker", "Gray Ogre", "Lightning Bolt"]);
    let walker = s.force_permanent_on_battlefield(0, "Dauthi Voidwalker");
    clear_summoning_sickness(&mut s, walker);
    let their_ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "R");
    bolt(&mut s, their_ogre);
    settle(&mut s);
    let exile = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Exile, PlayerId(1))
        .to_vec();
    let [ogre] = exile[..] else {
        panic!("expected the Ogre in exile, got {exile:?}");
    };
    activate(&mut s, walker, 0);
    settle(&mut s);
    assert!(castable(&mut s, ogre));
    let other = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "R");
    bolt(&mut s, other);
    assert!(
        !castable(&mut s, ogre),
        "a spell on the stack blocks sorcery-speed casting"
    );
}

#[test]
fn dauthi_voidwalker_recasts_a_countered_bolt_against_its_owner() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::now,
        play::{activate, cast, settle, target_opponent},
    };
    use managym::state::game_object::{PlayerId, Target};

    let mut s = five_color_setup(&["Dauthi Voidwalker", "Lightning Bolt", "Counterspell"]);
    let walker = s.force_permanent_on_battlefield(0, "Dauthi Voidwalker");
    clear_summoning_sickness(&mut s, walker);
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.set_player_mana_pool(1, "R");
    s.set_player_mana_pool(0, "UU");
    s.pass_priority();
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    s.pass_priority();
    cast(&mut s, "Counterspell");
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::StackSpell(now(&s, bolt))));
    }
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
    activate(&mut s, walker, 0);
    settle(&mut s);
    cast_card(&mut s, bolt);
    target_opponent(&mut s);
    settle(&mut s);
    s.assert_life(0, 20);
    s.assert_life(1, 17);
}

/// XMage #13089: Dauthi Voidwalker's replacement functions only on the
/// battlefield; in hand an opponent's dying creature reaches the graveyard.
#[test]
fn dauthi_voidwalker_in_hand_does_not_exile_opponent_cards() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{bolt, settle},
    };
    use managym::state::{game_object::PlayerId, zone::ZoneType};

    let mut s = five_color_setup(&["Dauthi Voidwalker", "Gray Ogre", "Lightning Bolt"]);
    force_new_card_in_hand(&mut s, 0, "Dauthi Voidwalker");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "R");
    bolt(&mut s, theirs);
    settle(&mut s);
    assert_eq!(
        s.game()
            .state
            .zones
            .zone_objects(ZoneType::Graveyard, PlayerId(1))
            .len(),
        1
    );
    assert!(s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Exile, PlayerId(1))
        .is_empty());
}

/// XMage `test_FromStack`: an opponent's resolving instant is exiled with a
/// void counter instead of reaching the graveyard (CR 614.6, 122.1).
#[test]
fn dauthi_voidwalker_exiles_an_opponents_resolving_spell() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast, cast_card, settle, target_opponent},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        permanent::CounterKind,
        zone::ZoneType,
    };

    let mut s = five_color_setup(&["Dauthi Voidwalker", "Lightning Bolt", "Mountain"]);
    s.force_permanent_on_battlefield(0, "Dauthi Voidwalker");
    s.force_permanent_on_battlefield(0, "Mountain");
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    s.pass_priority();
    s.force_permanent_on_battlefield(1, "Mountain");
    let theirs = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    cast_card(&mut s, theirs);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    let exile = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Exile, PlayerId(1))
        .to_vec();
    let [exiled] = exile[..] else {
        panic!("expected their Bolt in exile, got {exile:?}");
    };
    assert_eq!(
        s.game().state.object_counters[&exiled].get(CounterKind::Void),
        1
    );
    // Our own Bolt still goes to our graveyard.
    assert_eq!(
        s.game()
            .state
            .zones
            .zone_objects(ZoneType::Graveyard, PlayerId(0))
            .len(),
        1
    );
}

use crate::support::{
    game::{five_color_setup, force_new_card_in_hand, Scenario},
    inspect::zone_of,
    play::{attack_with, cast_card, choose, resolve_everything, spend_colorless},
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::StepKind,
    state::{game_object::ObjectId, zone::ZoneType},
};

const RAGAVAN: &str = "Ragavan, Nimble Pilferer";

/// Cast Ragavan in the first main phase, dashing it or not.
fn cast_ragavan(s: &mut Scenario, dash: bool) -> ObjectId {
    let card = force_new_card_in_hand(s, 0, RAGAVAN);
    s.advance_to_active_step(0, StepKind::Main);
    cast_card(s, card);
    assert_eq!(
        s.action_space().kind,
        ActionSpaceKind::PayOrNot,
        "dash is offered"
    );
    choose(s, |a| {
        if dash {
            matches!(a, Action::PayCost { .. })
        } else {
            matches!(a, Action::Decline { .. })
        }
    });
    spend_colorless(s);
    resolve_everything(s);
    card
}

/// CR 702.109a: the dashed creature has haste, so it attacks the turn it is
/// cast; the Treasure and exiled card come from its combat damage.
#[test]
fn dashed_ragavan_attacks_immediately_and_steals_the_top_card() {
    let mut s = five_color_setup(&[RAGAVAN, "Gray Ogre"]);
    let card = cast_ragavan(&mut s, true);
    let ragavan = s.battlefield_permanents_named(0, RAGAVAN)[0];
    let top = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Library, managym::state::game_object::PlayerId(1))
        .last()
        .copied();
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ragavan);
    resolve_everything(&mut s);
    s.advance_to_active_step(0, StepKind::Main);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    assert_eq!(zone_of(&s, top.unwrap()), Some(ZoneType::Exile));
    let _ = card;
}

/// CR 702.109a: the dashed creature returns at the beginning of the next
/// end step.
#[test]
fn dashed_ragavan_returns_to_hand_at_the_end_step() {
    let mut s = five_color_setup(&[RAGAVAN]);
    let card = cast_ragavan(&mut s, true);
    assert_eq!(s.battlefield_permanents_named(0, RAGAVAN).len(), 1);
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert!(s.battlefield_permanents_named(0, RAGAVAN).is_empty());
    assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
}

/// CR 702.109a: the return is a delayed trigger created on resolution, so
/// losing all abilities before the end step doesn't stop it.
#[test]
fn dashed_ragavan_that_lost_all_abilities_still_returns() {
    let mut s = five_color_setup(&[RAGAVAN]);
    let card = cast_ragavan(&mut s, true);
    let ragavan = s.battlefield_permanents_named(0, RAGAVAN)[0];
    crate::support::game::until_end_of_turn(
        &mut s,
        ragavan,
        managym::state::effect::Modification::LoseAllAbilities,
    );
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
}

/// Ruling 2021-06-18: a creature that left the battlefield before the end
/// step doesn't return.
#[test]
fn dashed_ragavan_that_died_stays_in_the_graveyard() {
    let mut s = five_color_setup(&[RAGAVAN, "Lightning Bolt"]);
    let card = cast_ragavan(&mut s, true);
    let ragavan = s.battlefield_permanents_named(0, RAGAVAN)[0];
    crate::support::play::bolt(&mut s, ragavan);
    resolve_everything(&mut s);
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// Ruling 2021-06-18: a Clone copying a dashed Ragavan isn't dashed
/// itself, so it stays on the battlefield at the end step.
#[test]
fn a_copy_of_a_dashed_ragavan_is_not_dashed() {
    let mut s = five_color_setup(&[RAGAVAN, "Clone"]);
    let card = cast_ragavan(&mut s, true);
    let ragavan = s.battlefield_permanents_named(0, RAGAVAN)[0];
    let clone = force_new_card_in_hand(&mut s, 0, "Clone");
    cast_card(&mut s, clone);
    spend_colorless(&mut s);
    crate::support::play::resolve_top(&mut s);
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(ragavan)));
    // The copy is legendary too (CR 704.5j): keep the copy, so the dash
    // return trigger's object is gone and nothing returns the copy.
    assert_eq!(s.action_space().kind, ActionSpaceKind::LegendRule);
    let copy = crate::support::inspect::permanent_of(&s, clone).unwrap();
    let copy_object = crate::support::inspect::card_of(&s, copy);
    let index = s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::SelectCard { object, .. } if *object == copy_object))
        .unwrap();
    s.step_action(index);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, clone), Some(ZoneType::Battlefield));
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, clone), Some(ZoneType::Battlefield));
}

/// Dash Ragavan into an undefended opponent with `top` pinned on their
/// library; returns the exiled card and the second main phase scenario.
fn steal_with_ragavan(top: &str) -> Scenario {
    let mut s = five_color_setup(&[RAGAVAN, "Gray Ogre", "Mountain"]);
    crate::support::game::pin_library_top(&mut s, 1, &[top]);
    cast_ragavan(&mut s, true);
    let ragavan = s.battlefield_permanents_named(0, RAGAVAN)[0];
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ragavan);
    resolve_everything(&mut s);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s
}

/// Whether any offered cast takes a card out of exile.
fn cast_offered_from_exile(s: &Scenario) -> bool {
    s.action_space().actions.iter().any(|a| {
        matches!(a, Action::CastSpell { object, .. }
            if zone_of(s, *object) == Some(ZoneType::Exile))
    })
}

/// Ruling 2021-06-18: the exiled card is cast with all costs paid and at
/// ordinary timing (a creature only in a main phase, never at the end step).
#[test]
fn the_exiled_card_can_be_cast_with_its_mana_cost() {
    let mut s = steal_with_ragavan("Gray Ogre");
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !cast_offered_from_exile(&s),
        "the exiled card still costs its mana cost"
    );
    s.set_player_mana_pool(0, "2R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(cast_offered_from_exile(&s));
    s.advance_to_active_step(0, StepKind::End);
    s.set_player_mana_pool(0, "2R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !cast_offered_from_exile(&s),
        "a creature keeps sorcery timing"
    );
}

/// Ruling 2021-06-18: the Treasure is created even when the defending
/// player has no card left to exile.
#[test]
fn ragavan_creates_a_treasure_when_the_library_is_empty() {
    let mut s = five_color_setup(&[RAGAVAN, "Gray Ogre"]);
    crate::support::game::shorten_library(&mut s, 1, 0);
    cast_ragavan(&mut s, true);
    let ragavan = s.battlefield_permanents_named(0, RAGAVAN)[0];
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ragavan);
    resolve_everything(&mut s);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Ruling 2021-06-18: paying the dash cost is still casting a spell, so it
/// can be countered and then never reaches the battlefield.
#[test]
fn a_dashed_ragavan_is_still_cast_as_a_spell_and_can_be_countered() {
    use crate::support::cards::counter_pending_spell;
    let mut s = five_color_setup(&[RAGAVAN, "Counterspell"]);
    let card = force_new_card_in_hand(&mut s, 0, RAGAVAN);
    s.advance_to_active_step(0, StepKind::Main);
    cast_card(&mut s, card);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    spend_colorless(&mut s);
    counter_pending_spell(&mut s, card, 1);
    assert!(s.battlefield_permanents_named(0, RAGAVAN).is_empty());
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// Ruling 2021-06-18: a land exiled this way can't be played.
#[test]
fn an_exiled_land_cannot_be_played() {
    let s = steal_with_ragavan("Mountain");
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::PlayLand { object, .. } if zone_of(&s, *object) == Some(ZoneType::Exile))));
}

/// The permission lasts until end of turn only.
#[test]
fn the_exiled_card_cannot_be_cast_next_turn() {
    let mut s = steal_with_ragavan("Gray Ogre");
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(0, "2R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!cast_offered_from_exile(&s));
}

/// Casting for {R} neither grants haste nor returns it.
#[test]
fn normally_cast_ragavan_is_summoning_sick_and_stays() {
    let mut s = five_color_setup(&[RAGAVAN]);
    cast_ragavan(&mut s, false);
    let ragavan = s.battlefield_permanents_named(0, RAGAVAN)[0];
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::DeclareAttacker { permanent, .. } if *permanent == ragavan)));
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, RAGAVAN).len(), 1);
}

/// CR 702.74a, 603.3b and 603.3d: the pitch cost and the independent
/// enters triggers use the ordinary payment and trigger decisions.
#[test]
fn fury_pitch_evoke_keeps_mana_value_and_orders_divided_damage() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, move_card},
        inspect::{card_of, offered_targets, top_spell, zone_of},
        play::{
            cast_card, cast_profiles, choose, choose_mode, fork_stepping, resolve_top,
            selection_command, settle, spend_colorless,
        },
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{game_object::Target, permission::PlayKeyword, zone::ZoneType},
    };

    let mut s = five_color_unfunded_setup(&[
        "Fury",
        "Lightning Bolt",
        "Giant Growth",
        "Hill Giant",
        "Craw Wurm",
    ]);
    let fury = force_new_card_in_hand(&mut s, 0, "Fury");
    force_new_card_in_hand(&mut s, 0, "Giant Growth");
    let first = s.force_permanent_on_battlefield(1, "Hill Giant");
    let second = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let first_card = card_of(&s, first);
    assert!(cast_profiles(&mut s, fury).is_empty());

    let mut normal = s.clone();
    normal.set_player_mana_pool(0, "3RR");
    cast_card(&mut normal, fury);
    spend_colorless(&mut normal);
    let spell = top_spell(&normal);
    assert_eq!(spell.spent.mana().len(), 5);
    assert!(!spell.spent.was_cast_with(PlayKeyword::Evoke));
    resolve_top(&mut normal);
    choose(&mut normal, |action| {
        matches!(action, Action::Decline { .. })
    });
    settle(&mut normal);
    assert_eq!(zone_of(&normal, fury), Some(ZoneType::Battlefield));

    let red = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, fury);
    let pitches = s
        .action_space()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::SelectCard { object, .. } => Some(*object),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(pitches, [red]);
    let pitch = selection_command(&s, red);
    s.assert_exact_restore(|branch| {
        branch.game_mut().execute_semantic_command(&pitch).unwrap();
    });
    assert_eq!(zone_of(&s, red), Some(ZoneType::Exile));
    let spell = top_spell(&s);
    assert_eq!(s.game().state[spell.object].mana_value_with_x(0), 5);
    assert!(spell.spent.mana().is_empty());
    assert!(spell.spent.was_cast_with(PlayKeyword::Evoke));

    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
    assert_eq!(s.action_space().actions.len(), 2);
    let mut saw_damage_first = [false; 2];
    for order in 0..2 {
        let mut line = fork_stepping(&s, order);
        let targets = offered_targets(&line);
        assert!(targets.iter().all(|t| matches!(t, Target::Permanent(_))));
        assert!(line.choose_target(Target::Permanent(first)));
        assert!(line.choose_target(Target::Permanent(second)));
        choose(&mut line, |action| matches!(action, Action::Decline { .. }));
        assert_eq!(line.action_space().actions.len(), 3);
        choose_mode(&mut line, 1);
        move_card(&mut line, first_card, ZoneType::Graveyard);
        resolve_top(&mut line);
        let damage_first = zone_of(&line, fury) == Some(ZoneType::Battlefield);
        saw_damage_first[usize::from(damage_first)] = true;
        let damage = |line: &crate::support::game::Scenario| {
            line.game().state.permanents[second]
                .as_ref()
                .unwrap()
                .damage
        };
        assert_eq!(damage(&line), if damage_first { 3 } else { 0 });
        settle(&mut line);
        assert_eq!(damage(&line), 3);
        assert_eq!(zone_of(&line, fury), Some(ZoneType::Graveyard));
    }
    assert_eq!(saw_damage_first, [true; 2]);
}

/// A reanimated Fury divides damage on entry without asking for an evoke
/// sacrifice. Four damage can name at most four recipients (CR 603.3d).
#[test]
fn fury_pitch_evoke_reanimation_uses_divided_entry_without_sacrifice() {
    use crate::support::{
        game::{five_color_setup, move_from_library},
        inspect::{now, zone_of},
        play::{cast, resolve_top, settle, spend_colorless},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::Target, zone::ZoneType},
    };

    let mut s = five_color_setup(&["Fury", "Animate Dead", "Hill Giant", "Craw Wurm"]);
    let giants = [0, 1, 2, 3].map(|_| s.force_permanent_on_battlefield(1, "Hill Giant"));
    let untouched = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let fury = move_from_library(&mut s, 0, "Fury", ZoneType::Graveyard);
    cast(&mut s, "Animate Dead");
    assert!(s.choose_target(Target::GraveyardCard(now(&s, fury))));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    resolve_top(&mut s);
    for giant in giants {
        assert!(s.choose_target(Target::Permanent(giant)));
    }
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    settle(&mut s);
    assert_eq!(zone_of(&s, fury), Some(ZoneType::Battlefield));
    for giant in giants {
        assert_eq!(s.game().state.permanents[giant].as_ref().unwrap().damage, 1);
    }
    assert_eq!(
        s.game().state.permanents[untouched]
            .as_ref()
            .unwrap()
            .damage,
        0
    );
}

#[test]
fn fury_reanimated_by_animate_dead_can_choose_no_targets() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{offered_targets, permanent_of, zone_of},
        play::{cast, choose, resolve_top, settle, spend_colorless},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, zone::ZoneType},
    };

    for with_opposing_creature in [false, true] {
        let mut s = five_color_setup(&["Fury", "Animate Dead", "Hill Giant"]);
        let giant =
            with_opposing_creature.then(|| s.force_permanent_on_battlefield(1, "Hill Giant"));
        let fury = plant_in_graveyard(&mut s, 0, "Fury");
        let aura = cast(&mut s, "Animate Dead");
        assert!(s.choose_target(Target::GraveyardCard(fury)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        resolve_top(&mut s);
        let fury_target = Target::Permanent(permanent_of(&s, fury).unwrap());
        let targets = offered_targets(&s);
        assert!(targets.contains(&fury_target));
        if let Some(giant) = giant {
            assert!(targets.contains(&Target::Permanent(giant)));
        } else {
            assert_eq!(targets, vec![fury_target]);
        }
        choose(&mut s, |action| matches!(action, Action::Decline { .. }));
        settle(&mut s);
        if let Some(giant) = giant {
            assert_eq!(s.game().state.permanents[giant].as_ref().unwrap().damage, 0);
        }
        assert_eq!(zone_of(&s, fury), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, aura), Some(ZoneType::Battlefield));
    }
}

#[test]
fn crucible_strike_it_rich_flashes_back_into_exile_and_creates_treasure() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::inspect::zone_of;
    use crate::support::play::{cast_card, pay_rest, settle};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Strike It Rich"]);
    let card = plant_in_graveyard(&mut s, 0, "Strike It Rich");
    cast_card(&mut s, card);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

#[test]
fn crucible_sudden_edict_leaves_the_sacrifice_to_the_targeted_player() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{can_cast, card_of, zone_of},
        play::{cast, pay_rest, select_card, target_opponent},
    };
    use managym::state::{game_object::PlayerId, zone::ZoneType};
    let mut s = five_color_setup(&["Sudden Edict", "Gray Ogre", "Hill Giant", "Lightning Bolt"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    let sacrificed = card_of(&s, giant);
    cast(&mut s, "Sudden Edict");
    target_opponent(&mut s);
    pay_rest(&mut s);
    s.pass_priority();
    assert!(!can_cast(&s, bolt));
    s.pass_priority();
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    select_card(&mut s, sacrificed);
    assert_eq!(zone_of(&s, sacrificed), Some(ZoneType::Graveyard));
    assert!(s.game().state.permanents[ogre].is_some());
}

/// Harmonic Prodigy doubles another Wizard's triggers but not its own
/// (CR 603.2d): a lone Prodigy's prowess gives +1/+1, two give +2/+2 each.
#[test]
fn harmonic_prodigy_doubles_only_other_wizards() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, resolve_top, settle, spend_colorless},
    };
    for (prodigies, bonus) in [(1, 1), (2, 2)] {
        let mut s = five_color_setup(&["Harmonic Prodigy", "Opt"]);
        let first = s.force_permanent_on_battlefield(0, "Harmonic Prodigy");
        if prodigies == 2 {
            s.force_permanent_on_battlefield(0, "Harmonic Prodigy");
        }
        let spell = force_new_card_in_hand(&mut s, 0, "Opt");
        s.set_player_mana_pool(0, "U");
        cast_card(&mut s, spell);
        spend_colorless(&mut s);
        settle(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(s.game().characteristics(first).pt(), (1 + bonus, 3 + bonus));
    }
}

/// Verdant Command's loyalty-ability bullet (CR 606.2) counters a planeswalker's
/// loyalty ability, whose loyalty cost stays paid, and the other bullet still
/// resolves (2021-06-18 ruling).
#[test]
fn verdant_command_counters_a_loyalty_ability_but_not_other_abilities() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{activate, cast_card, choose_mode, resolve_everything, spend_colorless},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            game_object::{PlayerId, Target},
            permanent::CounterKind,
        },
    };

    let mut s = five_color_setup(&["Verdant Command", "Chandra, Flameshaper", "Bear Cub"]);
    let walker = s.force_permanent_on_battlefield(0, "Chandra, Flameshaper");
    let bear = s.force_permanent_on_battlefield(0, "Bear Cub");
    activate(&mut s, walker, 1);
    assert!(s.choose_target(Target::Permanent(bear)));
    let ability = Target::StackAbility(s.game().state.stack_objects.last().unwrap().id());
    let loyalty = |s: &crate::support::game::Scenario| {
        s.game().state.permanents[walker]
            .as_ref()
            .unwrap()
            .counter_count(CounterKind::Loyalty)
    };
    let paid = loyalty(&s);

    let card = force_new_card_in_hand(&mut s, 0, "Verdant Command");
    cast_card(&mut s, card);
    choose_mode(&mut s, 1);
    choose_mode(&mut s, 3);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(ability));
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    spend_colorless(&mut s);
    let life = s.life(0);
    resolve_everything(&mut s);
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(loyalty(&s), paid);
    s.assert_life(0, life + 3);
}

/// An activated ability that is not a loyalty ability is no target for the
/// loyalty bullet, so the mode has nothing to aim at.
#[test]
fn verdant_command_cannot_aim_its_loyalty_bullet_at_other_activated_abilities() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{activate, cast_card},
    };
    use managym::{agent::action::Action, state::game_object::Target};

    let mut s = five_color_setup(&["Verdant Command", "Feldon's Cane"]);
    let cane = s.force_permanent_on_battlefield(0, "Feldon's Cane");
    activate(&mut s, cane, 0);
    let ability = Target::StackAbility(s.game().state.stack_objects.last().unwrap().id());
    let card = force_new_card_in_hand(&mut s, 0, "Verdant Command");
    cast_card(&mut s, card);
    assert!(
        !s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::ChooseMode { mode: 1, .. })),
        "no loyalty ability to counter: {ability:?}"
    );
}

/// Solitude exiles another creature; its controller gains life equal to its power.
#[test]
fn solitude_exiles_a_creature_and_its_controller_gains_life() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, pay_rest, resolve_everything},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Solitude", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = force_new_card_in_hand(&mut s, 0, "Solitude");
    cast_card(&mut s, card);
    pay_rest(&mut s);
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 0);
    s.assert_life(1, 22);
}

/// CR 702.74a: evoked Solitude exiles a white card as its cost, its enter
/// trigger exiles the target, and it is then sacrificed.
#[test]
fn solitude_evoked_exiles_target_then_is_sacrificed() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, choose, resolve_everything},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::game_object::Target,
    };
    let mut s = five_color_setup(&["Solitude", "Savannah Lions", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    force_new_card_in_hand(&mut s, 0, "Savannah Lions");
    let card = force_new_card_in_hand(&mut s, 0, "Solitude");
    cast_card(&mut s, card);
    assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    s.step_action(0);
    crate::support::play::pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_everything(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert!(s.battlefield_permanents_named(0, "Solitude").is_empty());
    s.assert_life(1, 22);
}

/// CR 608.2b: a mode whose only target became illegal does nothing while the
/// other mode, still holding a legal target, resolves (2021-06-18 ruling).
#[test]
fn verdant_command_resolves_the_legal_mode_when_the_other_target_is_gone() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, move_card, plant_in_graveyard},
        inspect::zone_of,
        play::{cast_card, choose_mode, resolve_everything, spend_colorless},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };

    let mut s = five_color_setup(&["Verdant Command", "Bear Cub"]);
    let cub = plant_in_graveyard(&mut s, 1, "Bear Cub");
    let card = force_new_card_in_hand(&mut s, 0, "Verdant Command");
    cast_card(&mut s, card);
    choose_mode(&mut s, 2);
    choose_mode(&mut s, 3);
    assert!(s.choose_target(Target::GraveyardCard(cub)));
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    spend_colorless(&mut s);
    let moved = move_card(&mut s, cub, ZoneType::Hand);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, moved), Some(ZoneType::Hand));
    s.assert_life(0, 23);
}

/// Scion of Draco costs {2} less per distinct basic land type, and grants a
/// keyword to each creature of the matching color.
#[test]
fn scion_of_draco_counts_basic_land_types_and_grants_color_keywords() {
    use crate::support::{
        game::{five_color_setup, five_color_unfunded_setup, move_to_hand},
        inspect::keywords,
        play::castable,
    };
    use managym::state::card::Keyword;

    let mut s = five_color_unfunded_setup(&["Scion of Draco", "Island", "Swamp"]);
    let scion = move_to_hand(&mut s, "Scion of Draco");
    s.set_player_mana_pool(0, "8");
    assert!(!castable(&mut s, scion));
    for land in ["Island", "Swamp", "Island"] {
        let land = s.force_permanent_on_battlefield(0, land);
        s.game_mut().state.permanents[land].as_mut().unwrap().tapped = true;
    }
    assert!(castable(&mut s, scion));
    s.set_player_mana_pool(0, "7");
    assert!(!castable(&mut s, scion));

    let mut s = five_color_setup(&["Scion of Draco", "Stoic Sphinx", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Scion of Draco");
    let sphinx = s.force_permanent_on_battlefield(0, "Stoic Sphinx");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert!(keywords(&s, sphinx).has(Keyword::Hexproof));
    assert!(!keywords(&s, sphinx).has(Keyword::Vigilance));
    assert!(keywords(&s, ogre).has(Keyword::FirstStrike));
    assert!(!keywords(&s, ogre).has(Keyword::Hexproof));
}

/// General Ferrous Rokiric makes a 4/4 Golem for each multicolored spell
/// its controller casts, and none for a monocolored one.
#[test]
fn general_ferrous_rokiric_makes_a_golem_per_multicolored_spell() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle},
    };

    let mut s = five_color_setup(&["General Ferrous Rokiric", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "General Ferrous Rokiric");
    cast(&mut s, "Gray Ogre");
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Golem Token").is_empty());
    cast(&mut s, "General Ferrous Rokiric");
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Golem Token").len(), 1);
}

/// Hexproof from monocolored: a monocolored spell cannot target General Ferrous
/// Rokiric, a multicolored one can (CR 702.11d).
#[test]
fn general_ferrous_rokiric_is_hexproof_from_monocolored_sources_only() {
    use crate::support::{game::five_color_setup, inspect::offered_targets, play::cast};
    use managym::state::game_object::Target;

    for (spell, targetable) in [("Lightning Bolt", false), ("Terminate", true)] {
        let mut s = five_color_setup(&["General Ferrous Rokiric", spell]);
        let general = s.force_permanent_on_battlefield(1, "General Ferrous Rokiric");
        cast(&mut s, spell);
        assert_eq!(
            offered_targets(&s).contains(&Target::Permanent(general)),
            targetable,
            "{spell}"
        );
    }
}

/// Damn destroys one target creature and it can't be regenerated; overloaded
/// ({2}{W}{W}) it destroys each creature without targeting (CR 702.96a).
#[test]
fn damn_destroys_one_creature_or_each_when_overloaded() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast, cast_profile, settle},
    };
    use managym::state::{
        card::{SpellProfile, TextSwap},
        game_object::Target,
    };
    let mut s = five_color_unfunded_setup(&["Damn", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "BB");
    cast(&mut s, "Damn");
    assert!(s.choose_target(Target::Permanent(theirs)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre"), vec![mine]);

    let mut s = five_color_unfunded_setup(&["Damn", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let damn = force_new_card_in_hand(&mut s, 0, "Damn");
    s.set_player_mana_pool(0, "2WW");
    cast_profile(&mut s, damn, SpellProfile::Swapped(TextSwap::Overload));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

/// Mine Collapse deals 5 damage, and on its caster's turn may be cast by
/// sacrificing a Mountain rather than paying {3}{R}.
#[test]
fn mine_collapse_sacrifices_a_mountain_on_your_turn_instead_of_paying() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::zone_of,
        play::{cast, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Mine Collapse", "Hill Giant"]);
    let mountain = s.force_permanent_on_battlefield(0, "Mountain");
    let mountain_card = s.game().state.permanents[mountain].as_ref().unwrap().object;
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.set_player_mana_pool(0, "");
    cast(&mut s, "Mine Collapse");
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
    assert_eq!(zone_of(&s, mountain_card), Some(ZoneType::Graveyard));
}

/// Lose Focus replicates once per {U} paid; each copy is a new spell-less
/// copy that takes its own target.
#[test]
fn lose_focus_replicates_and_each_copy_counters_unless_paid() {
    use crate::support::{
        game::five_color_setup,
        inspect::{stack_spell_card, zone_of},
        play::{cast, choose_mode, pass_until, settle, target_opponent},
    };
    use managym::{
        agent::action::{ActionSpaceKind, ActionType},
        state::{game_object::Target, player::ManaPayment, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Lose Focus", "Lightning Bolt"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    let bolt = stack_spell_card(&s, "Lightning Bolt");
    cast(&mut s, "Lose Focus");
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::StackSpell(bolt)));
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    // The copy may take a new target; keeping the old one is declining.
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    for _ in 0..8 {
        if s.action_space().kind == ActionSpaceKind::PayOrNot {
            assert!(s.take_action_by_type(ActionType::DeclineChoice));
        } else {
            settle(&mut s);
            break;
        }
    }
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    s.assert_life(1, 20);
    assert_eq!(s.game().state.turn.casts.this_turn[0].len(), 2);
}

/// The replicate trigger still copies Lose Focus when the original spell has
/// been countered before the trigger resolves.
#[test]
fn lose_focus_replicate_copies_even_when_the_original_is_gone() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{stack_spell_card, zone_of},
        play::{cast, cast_card, choose_mode, pay_rest, settle, target_opponent},
    };
    use managym::state::{game_object::Target, player::ManaPayment, zone::ZoneType};
    let mut s = five_color_setup(&["Lose Focus", "Lightning Bolt", "Counterspell"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    let bolt = stack_spell_card(&s, "Lightning Bolt");
    cast(&mut s, "Lose Focus");
    choose_mode(&mut s, 1);
    let focus = stack_spell_card(&s, "Lose Focus");
    assert!(s.choose_target(Target::StackSpell(bolt)));
    // The replicate trigger is on the stack; the opponent counters the original.
    s.pass_priority();
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    s.set_player_mana_pool(1, "UU");
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(focus)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, focus), Some(ZoneType::Graveyard));
    // Only a copy made by the replicate trigger can counter the Bolt now.
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    s.assert_life(1, 20);
}

/// Endurance's enter trigger puts all of one player's graveyard on the bottom
/// of their library (CR 401.4); nothing is chosen when no player is targeted.
#[test]
fn endurance_puts_a_graveyard_on_the_bottom_of_its_owners_library() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{library, zone_of},
        play::{cast, pay_rest, settle_targeting_opponent},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Endurance", "Gray Ogre", "Hill Giant"]);
    let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    let giant = plant_in_graveyard(&mut s, 1, "Hill Giant");
    let before = library(&s, 1).len();
    cast(&mut s, "Endurance");
    pay_rest(&mut s);
    settle_targeting_opponent(&mut s);
    assert_ne!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    assert_ne!(zone_of(&s, giant), Some(ZoneType::Graveyard));
    let cards = library(&s, 1);
    assert_eq!(cards.len(), before + 2);
    let mut bottom: Vec<_> = cards[..2]
        .iter()
        .map(|id| s.game().state[*id].name.to_string())
        .collect();
    bottom.sort();
    assert_eq!(bottom, ["Gray Ogre", "Hill Giant"]);
}

/// Evoked Grief (CR 702.74a) exiles a black card instead of paying, its enter
/// trigger discards the chosen nonland card from the revealed hand, and it is
/// then sacrificed.
#[test]
fn grief_evoked_discards_a_chosen_nonland_card_and_is_sacrificed() {
    use crate::support::{
        game::{clear_hand, five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{offered_cards, zone_of},
        play::{cast_card, pass_until, resolve_top, select_card, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_unfunded_setup(&["Grief", "Gray Ogre", "Dark Ritual"]);
    clear_hand(&mut s, 1);
    let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    let forest = force_new_card_in_hand(&mut s, 1, "Forest");
    let grief = force_new_card_in_hand(&mut s, 0, "Grief");
    let pitched = force_new_card_in_hand(&mut s, 0, "Dark Ritual");
    cast_card(&mut s, grief);
    select_card(&mut s, pitched);
    assert_eq!(zone_of(&s, pitched), Some(ZoneType::Exile));
    resolve_top(&mut s);
    for _ in 0..6 {
        match s.action_space().kind {
            ActionSpaceKind::Discard => break,
            ActionSpaceKind::ChooseTarget => {
                assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
            }
            ActionSpaceKind::OrderTriggers => s.step_action(0),
            _ => pass_until(&mut s, ActionSpaceKind::Discard),
        }
    }
    assert_eq!(offered_cards(&s), vec![ogre]);
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Hand));
    assert!(s.battlefield_permanents_named(0, "Grief").is_empty());
}

/// Subtlety answers a creature spell on the stack: its owner puts the spell
/// on the top of their library, and the spell never resolves.
#[test]
fn subtlety_puts_a_creature_spell_on_top_of_its_owners_library() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{library_top, now, stack_spell_card},
        play::{cast, choose_mode, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Subtlety", "Gray Ogre"]);
    s.set_player_mana_pool(0, "2R");
    cast(&mut s, "Gray Ogre");
    let ogre = stack_spell_card(&s, "Gray Ogre");
    s.set_player_mana_pool(0, "2UU");
    cast(&mut s, "Subtlety");
    crate::support::play::resolve_top(&mut s);
    assert!(s.choose_target(Target::StackSpell(ogre)));
    crate::support::play::resolve_top(&mut s);
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(library_top(&s, 0), now(&s, ogre));
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Subtlety").len(), 1);
}

/// Subtlety's trigger targets only spells on the stack: a creature on the
/// battlefield is not an offered target.
#[test]
fn subtlety_cannot_target_a_creature_on_the_battlefield() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{cast, resolve_top},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Subtlety", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "2UU");
    cast(&mut s, "Subtlety");
    resolve_top(&mut s);
    assert!(!s.choose_target(Target::Permanent(ogre)));
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

/// Subtlety puts an uncounterable spell into its owner's library: it never
/// resolves, and no counter effect is involved.
#[test]
fn subtlety_puts_a_cant_be_countered_spell_into_the_library() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{library_top, now, stack_spell_card},
        play::{cast, choose_mode, resolve_top, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Subtlety", "Frenzied Baloth"]);
    s.set_player_mana_pool(0, "3GG");
    cast(&mut s, "Frenzied Baloth");
    let baloth = stack_spell_card(&s, "Frenzied Baloth");
    s.set_player_mana_pool(0, "2UU");
    cast(&mut s, "Subtlety");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::StackSpell(baloth)));
    resolve_top(&mut s);
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(library_top(&s, 0), now(&s, baloth));
    assert!(s
        .battlefield_permanents_named(0, "Frenzied Baloth")
        .is_empty());
}

/// The spell's owner, not Subtlety's controller, picks top or bottom.
#[test]
fn subtlety_lets_the_spells_owner_choose_top_or_bottom() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{library, now, stack_spell_card},
        play::{cast, cast_card, choose_mode, resolve_top, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Subtlety", "Gray Ogre"]);
    s.set_player_mana_pool(0, "2R");
    cast(&mut s, "Gray Ogre");
    let ogre = stack_spell_card(&s, "Gray Ogre");
    s.pass_priority();
    s.set_player_mana_pool(1, "2UU");
    let subtlety = force_new_card_in_hand(&mut s, 1, "Subtlety");
    cast_card(&mut s, subtlety);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::StackSpell(ogre)));
    resolve_top(&mut s);
    assert_eq!(
        s.action_space().player.unwrap().0,
        0,
        "the Ogre's owner chooses"
    );
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert_eq!(library(&s, 0)[0], now(&s, ogre));
}

fn savor_with_order_pick(
    manufactors: usize,
    extra: &[&str],
    pick: usize,
) -> crate::support::game::Scenario {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_replacement, settle, spend_colorless},
    };
    use managym::state::game_object::Target;

    let mut names = vec!["Academy Manufactor", "Savor", "Gray Ogre", "Bear Cub"];
    names.extend_from_slice(extra);
    let mut s = five_color_setup(&names);
    crate::support::cards::watch_investigations(&mut s, 0);
    for name in extra {
        s.force_permanent_on_battlefield(0, name);
    }
    for _ in 0..manufactors {
        s.force_permanent_on_battlefield(0, "Academy Manufactor");
    }
    let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Savor");
    assert!(s.choose_target(Target::Permanent(victim)));
    spend_colorless(&mut s);
    if manufactors + extra.len() > 1 {
        choose_replacement(&mut s, pick);
    }
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Academy Manufactor")
            .len(),
        manufactors
    );
    s
}

fn savor_tokens(manufactors: usize, extra: &[&str], pick: usize) -> [usize; 3] {
    let s = savor_with_order_pick(manufactors, extra, pick);
    manufactor_tokens(&s)
}

fn manufactor_tokens(s: &crate::support::game::Scenario) -> [usize; 3] {
    ["Clue Token", "Food Token", "Treasure Token"]
        .map(|name| s.battlefield_permanents_named(0, name).len())
}

#[test]
fn academy_manufactor_only_triggers_investigate_for_deduce() {
    use crate::support::{
        cards::{investigators, watch_investigations},
        game::five_color_setup,
        play::{cast, choose_replacement, settle, spend_colorless},
    };

    // CR 701.16a, 614.6. Replacing Savor's Food creates a Clue directly.
    let savor = savor_with_order_pick(1, &[], 0);
    assert_eq!(manufactor_tokens(&savor), [1; 3]);
    assert!(investigators(&savor).is_empty());
    savor.assert_life(0, 20);

    for pick in [None, Some(0), Some(1)] {
        let mut s = five_color_setup(&[
            "Bear Cub",
            "Academy Manufactor",
            "Doubling Season",
            "Deduce",
        ]);
        watch_investigations(&mut s, 0);
        s.force_permanent_on_battlefield(0, "Academy Manufactor");
        if pick.is_some() {
            s.force_permanent_on_battlefield(0, "Doubling Season");
        }
        cast(&mut s, "Deduce");
        spend_colorless(&mut s);
        if let Some(pick) = pick {
            choose_replacement(&mut s, pick);
        }
        settle(&mut s);
        assert_eq!(
            manufactor_tokens(&s),
            [if pick.is_some() { 2 } else { 1 }; 3]
        );
        assert_eq!(investigators(&s), [0]);
        s.assert_life(0, 21);
    }
}

#[test]
fn deduce_still_investigates_when_food_replaces_the_clue() {
    use crate::support::{
        cards::{investigators, watch_investigations},
        game::five_color_setup,
        inspect::card_of,
        play::play_and_settle,
    };
    use managym::state::{
        card::{ReplacementEffect, TokenReplacement},
        predicate::CardPredicate,
    };
    let mut s = five_color_setup(&["Bear Cub", "Gray Ogre", "Deduce"]);
    watch_investigations(&mut s, 0);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let source = card_of(&s, ogre);
    s.game_mut().state[source].replacement_effects =
        vec![ReplacementEffect::ReplaceTokenCreation {
            predicate: CardPredicate::default(),
            with: TokenReplacement::Token("token.food".into()),
            optional: false,
        }];
    play_and_settle(&mut s, "Deduce");
    assert_eq!(manufactor_tokens(&s), [0, 1, 0]);
    assert_eq!(investigators(&s), [0]);
    s.assert_life(0, 21);
}

#[test]
fn academy_manufactor_makes_one_of_each_for_a_food_and_stacks_to_three_each() {
    assert_eq!(savor_tokens(0, &[], 0), [0, 1, 0]);
    assert_eq!(savor_tokens(1, &[], 0), [1; 3]);
    // CR 616.1: the second Manufactor replaces the three tokens again.
    assert_eq!(savor_tokens(2, &[], 0), [3; 3]);
}

#[test]
fn academy_manufactor_replacements_keep_multiplying_with_every_additional_copy() {
    // CR 616.1: each further Manufactor replaces every token of the previous
    // result with one of each type, so three of them turn one Food into nine
    // of each (the ruling's eighteen-Manufactor case repeats this per copy).
    assert_eq!(savor_tokens(3, &[], 0), [9; 3]);
}

#[test]
fn academy_manufactor_with_doubling_season_is_order_independent_for_either_pick() {
    // CR 616.1: choosing Manufactor first or Doubling Season first both end
    // with two of each.
    for pick in [0, 1] {
        assert_eq!(savor_tokens(2, &["Doubling Season"], pick), [6; 3]);
        assert_eq!(
            savor_tokens(1, &["Doubling Season"], pick),
            [2; 3],
            "pick {pick}"
        );
    }
}

/// XMage `AcademyManufactorTest::testGingerbruteToken`: a token copy of a Food
/// creature is a Food token, so two Manufactors create three of each (CR 614.1a).
#[test]
fn academy_manufactor_replaces_a_token_copy_of_a_food_creature() {
    use crate::support::{game::five_color_setup, play::cast};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Academy Manufactor", "Tough Cookie", "Electroduplicate"]);
    s.force_permanent_on_battlefield(0, "Academy Manufactor");
    s.force_permanent_on_battlefield(0, "Academy Manufactor");
    let cookie = s.force_permanent_on_battlefield(0, "Tough Cookie");
    cast(&mut s, "Electroduplicate");
    assert!(s.choose_target(Target::Permanent(cookie)));
    crate::support::play::settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Tough Cookie"), [cookie]);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 3);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 3);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 3);
}

/// Quina adds a Frog to Savor's Food; with Manufactor chosen second the Food is
/// split into Clue, Food and Treasure while the Frog is left untouched.
#[test]
fn academy_manufactor_leaves_a_non_matching_token_in_the_same_batch() {
    let s = savor_with_order_pick(1, &["Quina, Qu Gourmet"], 0);
    assert_eq!(s.battlefield_permanents_named(0, "Frog Token").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Ignoble Hierarch (CR 702.83a): exalted gives a lone attacker +1/+1 for each instance
/// and taps for any of BRG, and no other color.
mod ignoble_hierarch {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, move_to_hand},
        play::{attack_with, attack_with_group, castable, pass_until, settle},
    };
    use managym::agent::action::ActionSpaceKind;

    #[test]
    fn a_lone_attacker_gets_plus_one_plus_one_per_instance() {
        for (attackers, hierarchs, expected) in [(1, 1, (3, 3)), (2, 1, (2, 2)), (1, 2, (4, 4))] {
            let mut s = five_color_setup(&["Ignoble Hierarch", "Gray Ogre", "Hill Giant"]);
            for _ in 0..hierarchs {
                s.force_permanent_on_battlefield(0, "Ignoble Hierarch");
            }
            let ogres =
                ["Gray Ogre", "Hill Giant"].map(|name| s.force_permanent_on_battlefield(0, name));
            for ogre in ogres {
                clear_summoning_sickness(&mut s, ogre);
            }
            pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
            if attackers == 1 {
                attack_with(&mut s, ogres[0]);
            } else {
                attack_with_group(&mut s, &ogres);
            }
            settle(&mut s);
            assert_eq!(s.game().characteristics(ogres[0]).pt(), expected);
        }
    }

    #[test]
    fn counts_declared_attackers_only() {
        crate::support::cards::exalted_counts_declared_attackers("Ignoble Hierarch");
    }

    #[test]
    fn taps_for_exactly_its_three_colors() {
        for (color, spell) in [
            ('W', "Healer's Hawk"),
            ('U', "Wind Drake"),
            ('B', "Typhoid Rats"),
            ('R', "Raging Goblin"),
            ('G', "Llanowar Elves"),
        ] {
            let mut s = five_color_setup(&["Ignoble Hierarch", spell]);
            let hierarch = s.force_permanent_on_battlefield(0, "Ignoble Hierarch");
            clear_summoning_sickness(&mut s, hierarch);
            // Wind Drake is {2}{U}: the pool pays its generic part.
            s.set_player_mana_pool(0, if color == 'U' { "2" } else { "0" });
            let id = move_to_hand(&mut s, spell);
            assert_eq!(castable(&mut s, id), "BRG".contains(color), "{color}");
        }
    }
}

/// Dragon's Rage Channeler and Unholy Heat: delirium (CR 207.2c) counts the card types
/// among cards in your graveyard.
mod delirium {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        play::{cast_card, settle},
    };
    use managym::state::game_object::Target;

    fn four_types(s: &mut crate::support::game::Scenario) {
        for name in ["Forest", "Gray Ogre", "Lightning Bolt", "Sol Ring"] {
            plant_in_graveyard(s, 0, name);
        }
    }

    #[test]
    fn dragons_rage_channeler_needs_four_types_for_its_bonus() {
        let mut s = five_color_setup(&[
            "Dragon's Rage Channeler",
            "Forest",
            "Gray Ogre",
            "Lightning Bolt",
            "Sol Ring",
        ]);
        let drc = s.force_permanent_on_battlefield(0, "Dragon's Rage Channeler");
        assert_eq!(s.game().characteristics(drc).pt(), (1, 1));
        for name in ["Forest", "Gray Ogre", "Lightning Bolt"] {
            plant_in_graveyard(&mut s, 0, name);
        }
        assert_eq!(s.game().characteristics(drc).pt(), (1, 1));
        plant_in_graveyard(&mut s, 0, "Sol Ring");
        assert_eq!(s.game().characteristics(drc).pt(), (3, 3));
        assert!(
            crate::support::inspect::keywords(&s, drc).has(managym::state::card::Keyword::Flying)
        );
    }

    /// Ruling 2021-06-18: damage stays marked until cleanup, so nonlethal damage
    /// becomes lethal when delirium drops (CR 120.6, 704.5g).
    #[test]
    fn dragons_rage_channeler_dies_to_marked_damage_when_delirium_drops() {
        use crate::support::{
            inspect::permanent,
            play::{cast, move_and_settle},
        };
        use managym::state::zone::ZoneType;
        let mut s = five_color_setup(&[
            "Dragon's Rage Channeler",
            "Forest",
            "Gray Ogre",
            "Lightning Bolt",
            "Sol Ring",
            "Burst Lightning",
        ]);
        let drc = s.force_permanent_on_battlefield(0, "Dragon's Rage Channeler");
        let mut sol_ring = None;
        for name in ["Forest", "Gray Ogre", "Lightning Bolt", "Sol Ring"] {
            sol_ring = Some(plant_in_graveyard(&mut s, 0, name));
        }
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Burst Lightning");
        assert!(s.choose_target(Target::Permanent(drc)));
        settle(&mut s);
        assert_eq!(permanent(&s, drc).damage, 2);
        assert_eq!(s.game().characteristics(drc).pt(), (3, 3));
        move_and_settle(&mut s, sol_ring.unwrap(), ZoneType::Exile);
        s.pass_priority();
        assert!(s
            .battlefield_permanents_named(0, "Dragon's Rage Channeler")
            .is_empty());
    }

    #[test]
    fn dragons_rage_channeler_surveils_only_for_a_noncreature_cast() {
        use crate::support::play::target_opponent;
        use managym::agent::action::ActionSpaceKind;
        for (spell, surveils) in [("Lightning Bolt", true), ("Gray Ogre", false)] {
            let mut s = five_color_setup(&["Dragon's Rage Channeler", spell]);
            s.force_permanent_on_battlefield(0, "Dragon's Rage Channeler");
            s.set_player_mana_pool(0, "2RR");
            let card = force_new_card_in_hand(&mut s, 0, spell);
            cast_card(&mut s, card);
            if surveils {
                target_opponent(&mut s);
            }
            let mut saw_surveil = false;
            for _ in 0..8 {
                if matches!(
                    s.action_space().kind,
                    ActionSpaceKind::Scry | ActionSpaceKind::LookAndSelect
                ) {
                    saw_surveil = true;
                    break;
                }
                if s.action_space().kind != ActionSpaceKind::Priority {
                    eprintln!("{spell}: {:?}", s.action_space().kind);
                    break;
                }
                s.pass_priority();
            }
            assert_eq!(saw_surveil, surveils, "{spell}");
        }
    }

    #[test]
    fn unholy_heat_deals_two_or_six() {
        for (delirious, dies) in [(false, false), (true, true)] {
            let mut s = five_color_setup(&[
                "Unholy Heat",
                "Hill Giant",
                "Forest",
                "Gray Ogre",
                "Lightning Bolt",
                "Sol Ring",
            ]);
            let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
            if delirious {
                four_types(&mut s);
            }
            s.set_player_mana_pool(0, "R");
            let heat = force_new_card_in_hand(&mut s, 0, "Unholy Heat");
            cast_card(&mut s, heat);
            assert!(s.choose_target(Target::Permanent(giant)));
            settle(&mut s);
            assert_eq!(
                s.battlefield_permanents_named(1, "Hill Giant").len(),
                usize::from(!dies)
            );
        }
    }
}

const GRIST: &str = "Grist, the Hunger Tide";

/// CR 113.6b + 205.1b: off the battlefield Grist is a 1/1 Insect creature in
/// addition to its other types; its static stops functioning on the
/// battlefield, where it is only a planeswalker (Gatherer ruling 2021-06-18;
/// XMage `GristTheHungerTideTest.testGristInHandBattlefieldGraveLibrary`).
#[test]
fn cr_113_6b_grist_is_an_insect_creature_everywhere_but_the_battlefield() {
    use crate::support::{
        game::{force_new_card_in_hand, move_card, plant_in_graveyard, put_onto_battlefield},
        inspect::observed,
    };
    use managym::state::card::CardType;

    let grist = "Grist, the Hunger Tide";
    let mut s = crate::support::game::five_color_setup_counts(&[(grist, 5)]);
    let in_hand = force_new_card_in_hand(&mut s, 0, grist);
    let in_graveyard = plant_in_graveyard(&mut s, 0, grist);
    let extra = force_new_card_in_hand(&mut s, 0, grist);
    let exile = move_card(&mut s, extra, managym::state::zone::ZoneType::Exile);
    let library = crate::support::inspect::library_card(&s, 0, grist);
    for object in [in_hand, in_graveyard, library, exile] {
        let card = &s.game().state[object];
        assert!(card.types.types.contains(&CardType::Creature), "{object:?}");
        assert!(card.types.types.contains(&CardType::Planeswalker));
        assert_eq!((card.power, card.toughness), (Some(1), Some(1)));
        assert!(card.subtypes.iter().any(|t| t == "Insect"));
    }

    let walker = put_onto_battlefield(&mut s, 0, grist);
    let now = s.game().characteristics(walker);
    assert!(!now.is_creature(), "a planeswalker only on the battlefield");
    assert!(now.types.types.contains(&CardType::Planeswalker));
    assert!(
        !now.has_subtype("Insect"),
        "CR 205.3d: Insect left with Creature"
    );
    assert!(now.has_subtype("Grist"));
    let row = observed(&s, walker);
    assert!(!row.characteristics.card_types.is_creature);
    assert!(row.characteristics.card_types.is_planeswalker);
}

/// Gatherer ruling 2021-06-18 via CR 113.6b: a Grist spell is a creature
/// spell, so Essence Scatter counters it and a noncreature-only Negate can't
/// be cast against it; a Grist in the library is a creature card for a tutor.
#[test]
fn cr_113_6b_grist_is_a_creature_spell_and_a_creature_card_in_the_library() {
    use crate::support::{
        game::{five_color_setup_counts, force_from_library},
        inspect::{offered_targets, top_spell, zone_of},
        play::{cast, castable, settle},
    };
    use managym::state::{player::ManaPayment, target::Target, zone::ZoneType};

    let mut s = five_color_setup_counts(&[(GRIST, 3), ("Essence Scatter", 1), ("Negate", 1)]);
    let in_library = force_from_library(&mut s, 0, GRIST);
    assert!(
        s.game().state[in_library].types.is_creature(),
        "a tutor for a creature card finds Grist in the library"
    );
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let grist = cast(&mut s, GRIST);
    let spell = Target::StackSpell(top_spell(&s).object);
    let negate = crate::support::game::move_to_hand(&mut s, "Negate");
    assert!(
        !castable(&mut s, negate),
        "Negate needs a noncreature spell"
    );
    let scatter = cast(&mut s, "Essence Scatter");
    assert!(offered_targets(&s).contains(&spell));
    assert!(s.choose_target(spell));
    settle(&mut s);
    assert_eq!(zone_of(&s, scatter), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, grist), Some(ZoneType::Graveyard));
}

/// CR 113.6b: Eladamri's Call (a real creature tutor) offers the library
/// Grist, because off the battlefield it is a creature card.
#[test]
fn cr_113_6b_a_creature_tutor_finds_grist_in_the_library() {
    use crate::support::{
        game::five_color_setup_counts,
        inspect::{library_card, offered_cards, zone_of},
        play::{cast_owned, select_card, settle},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup_counts(&[(GRIST, 1), ("Eladamri's Call", 1), ("Sol Ring", 1)]);
    let grist = library_card(&s, 0, GRIST);
    let ring = library_card(&s, 0, "Sol Ring");
    cast_owned(&mut s, "Eladamri's Call");
    for _ in 0..4 {
        if offered_cards(&s).contains(&grist) {
            break;
        }
        s.pass_priority();
    }
    assert!(!offered_cards(&s).contains(&ring));
    select_card(&mut s, grist);
    settle(&mut s);
    assert_eq!(zone_of(&s, grist), Some(ZoneType::Hand));
}

/// CR 701.40b + 113.6b: a manifested Grist is a face-down 2/2 creature; it
/// cannot be turned face up, because the card is not a creature card on the
/// battlefield.
#[test]
fn cr_701_40b_a_manifested_grist_cannot_be_turned_face_up() {
    use crate::support::{
        game::{five_color_setup_counts, force_from_library},
        play::settle,
    };
    use managym::{agent::action::Action, state::game_object::PlayerId};

    let mut s = five_color_setup_counts(&[(GRIST, 2)]);
    let card = force_from_library(&mut s, 0, GRIST);
    let object = s.game_mut().manifest(card, PlayerId(0));
    let permanent = s.game().lookup_current_permanent(object).unwrap();
    assert!(s.game().characteristics(permanent).is_creature());
    s.set_player_mana_pool(0, "1BG");
    s.game_mut().scenario_refresh_priority().unwrap();
    settle(&mut s);
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::TurnFaceUp { .. })));
}

/// CR 205.1b: Grist's printed face is a planeswalker, so an effect that
/// animates it (a Layer 4 type change) makes it a creature planeswalker
/// whatever its timestamp; no static of its own strips Creature back off.
#[test]
fn cr_113_6b_an_animated_grist_is_a_creature_planeswalker() {
    use crate::support::game::{animate, put_onto_battlefield};
    use managym::state::card::CardType;

    let mut s = crate::support::game::five_color_setup_counts(&[(GRIST, 3)]);
    let walker = put_onto_battlefield(&mut s, 0, GRIST);
    animate(&mut s, walker);
    let now = s.game().characteristics(walker);
    assert!(now.is_creature());
    assert!(now.types.types.contains(&CardType::Planeswalker));
}

/// CR 707.2: a copy of Grist on the battlefield takes the battlefield face,
/// a noncreature planeswalker (CR 113.6b, Clever Impersonator).
#[test]
fn cr_707_2_a_copy_of_grist_is_a_noncreature_planeswalker() {
    use crate::support::{
        game::five_color_setup_counts,
        inspect::permanent_of,
        play::{cast, resolve_top, settle},
    };
    use managym::state::{permanent::CounterKind, target::Target};

    let mut s = five_color_setup_counts(&[(GRIST, 3), ("Clever Impersonator", 1)]);
    let grist = s.force_permanent_on_battlefield(1, GRIST);
    crate::support::game::set_counters(&mut s, grist, CounterKind::Loyalty, 3);
    s.set_player_mana_pool(0, "2UU");
    let spell = cast(&mut s, "Clever Impersonator");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(grist)));
    settle(&mut s);
    let copy = permanent_of(&s, spell).unwrap();
    let now = s.game().characteristics(copy);
    assert_eq!(now.name, GRIST);
    assert!(!now.is_creature());
    assert!(!now.has_subtype("Insect"));
    assert!(now.has_subtype("Grist"));
    assert_eq!(
        crate::support::inspect::permanent(&s, copy)
            .counters
            .get(CounterKind::Loyalty),
        3
    );
}

/// Grist's +1 mills after making an Insect token and repeats while the milled
/// card is an Insect card, Grist itself included (Gatherer ruling 2021-06-18).
#[test]
fn cr_608_2c_grist_plus_one_repeats_while_it_mills_an_insect_card() {
    use crate::support::{
        game::{pin_top, put_onto_battlefield, set_counters},
        inspect::counters_of,
        play::{activate, settle},
    };
    use managym::state::{permanent::CounterKind, zone::ZoneType};

    let mut s = crate::support::game::five_color_setup_counts(&[(GRIST, 3), ("Bear Cub", 3)]);
    let walker = put_onto_battlefield(&mut s, 0, GRIST);
    set_counters(&mut s, walker, CounterKind::Loyalty, 3);
    pin_top(&mut s, &[GRIST, "Bear Cub"]);
    activate(&mut s, walker, 0);
    settle(&mut s);
    assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 3 + 1 + 1);
    assert_eq!(s.battlefield_permanents_named(0, "Insect Token").len(), 2);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2);
}

/// Ruling 2021-06-18: if Grist is gone as the +1 resolves, the Insect and the
/// mill still happen, no counter is added, and an Insect card still repeats it.
#[test]
fn cr_608_2c_grist_plus_one_resolves_in_full_after_grist_has_left() {
    use crate::support::{
        game::{move_card, pin_top, put_onto_battlefield, set_counters},
        inspect::card_of,
        play::{activate, resolve_top, settle},
    };
    use managym::state::{permanent::CounterKind, zone::ZoneType};

    let mut s = crate::support::game::five_color_setup_counts(&[(GRIST, 3), ("Bear Cub", 3)]);
    let walker = put_onto_battlefield(&mut s, 0, GRIST);
    set_counters(&mut s, walker, CounterKind::Loyalty, 3);
    pin_top(&mut s, &[GRIST, "Bear Cub"]);
    activate(&mut s, walker, 0);
    let card = card_of(&s, walker);
    move_card(&mut s, card, ZoneType::Graveyard);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Insect Token").len(), 2);
    assert!(s.battlefield_permanents_named(0, GRIST).is_empty());
    assert_eq!(
        s.zone_size(0, ZoneType::Graveyard),
        3,
        "Grist herself plus the two milled cards"
    );
}

/// Grist's -5 counts every creature card in your graveyard, and Grist in the
/// graveyard is one: at 5 loyalty the cost kills her, so she counts herself
/// when the ability resolves (Gatherer ruling 2021-06-18).
#[test]
fn cr_205_1b_grist_minus_five_counts_grist_in_the_graveyard() {
    use crate::support::{
        game::{plant_in_graveyard, put_onto_battlefield, set_counters},
        play::{activate, settle},
    };
    use managym::state::permanent::CounterKind;

    let mut s = crate::support::game::five_color_setup_counts(&[(GRIST, 3), ("Bear Cub", 3)]);
    let walker = put_onto_battlefield(&mut s, 0, GRIST);
    set_counters(&mut s, walker, CounterKind::Loyalty, 5);
    plant_in_graveyard(&mut s, 0, GRIST);
    plant_in_graveyard(&mut s, 0, "Bear Cub");
    let before = s.life(1);
    activate(&mut s, walker, 2);
    settle(&mut s);
    assert_eq!(
        s.life(1),
        before - 3,
        "Bear Cub, the planted Grist, and Grist"
    );
}

/// Grist's -2: the sacrifice is optional and only the reflexive trigger
/// destroys a target, chosen after the sacrifice (Gatherer ruling 2021-06-18).
#[test]
fn cr_603_12_grist_minus_two_destroys_only_after_a_sacrifice() {
    use crate::support::{
        game::{put_onto_battlefield, set_counters},
        play::{activate, choose, resolve_top, settle},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, permanent::CounterKind, zone::ZoneType},
    };

    let mut s = crate::support::game::five_color_setup_counts(&[(GRIST, 1), ("Bear Cub", 3)]);
    let walker = put_onto_battlefield(&mut s, 0, GRIST);
    set_counters(&mut s, walker, CounterKind::Loyalty, 3);
    let fodder = put_onto_battlefield(&mut s, 0, "Bear Cub");
    let victim = put_onto_battlefield(&mut s, 1, "Bear Cub");
    let mut declined = s.clone();
    activate(&mut declined, walker, 1);
    resolve_top(&mut declined);
    choose(&mut declined, |a| matches!(a, Action::Decline { .. }));
    settle(&mut declined);
    assert!(declined.game().state.permanents[victim].is_some());
    assert!(declined.game().state.permanents[fodder].is_some());

    activate(&mut s, walker, 1);
    resolve_top(&mut s);
    choose(&mut s, |a| !matches!(a, Action::Decline { .. }));
    assert!(s.choose_target(Target::Permanent(victim)));
    settle(&mut s);
    assert!(s.game().state.permanents[fodder].is_none(), "sacrificed");
    assert!(s.game().state.permanents[victim].is_none(), "destroyed");
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), 1);
}

/// Nettlecyst's living weapon attaches its Germ before state-based actions,
/// and the bonus counts every artifact and enchantment, itself included.
#[test]
fn nettlecyst_germ_survives_and_grows_with_artifacts_and_enchantments() {
    use crate::support::game::five_color_setup;
    use crate::support::{inspect::observed, play::enter_and_settle};
    let mut s = five_color_setup(&["Nettlecyst", "Sol Ring", "Exploration"]);
    enter_and_settle(&mut s, "Nettlecyst");
    let [germ] = s.battlefield_permanents_named(0, "Phyrexian Germ Token")[..] else {
        panic!("one Germ");
    };
    assert_eq!(
        (observed(&s, germ).power, observed(&s, germ).toughness),
        (1, 1)
    );
    s.force_permanent_on_battlefield(0, "Sol Ring");
    s.force_permanent_on_battlefield(0, "Exploration");
    assert_eq!(
        (observed(&s, germ).power, observed(&s, germ).toughness),
        (3, 3)
    );
}

/// Territorial Kavu's size is the number of basic land types among lands its
/// controller controls (CR 305.6), counted once per type.
#[test]
fn territorial_kavu_counts_distinct_basic_land_types() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::observed;
    let mut s = five_color_setup(&["Territorial Kavu", "Forest", "Mountain", "Plains"]);
    let kavu = s.force_permanent_on_battlefield(0, "Territorial Kavu");
    assert_eq!(observed(&s, kavu).power, 0);
    s.force_permanent_on_battlefield(0, "Forest");
    s.force_permanent_on_battlefield(0, "Mountain");
    assert_eq!(observed(&s, kavu).power, 2);
    s.force_permanent_on_battlefield(0, "Forest");
    assert_eq!(
        (observed(&s, kavu).power, observed(&s, kavu).toughness),
        (2, 2)
    );
}

/// Ruling 2021-06-18: the Germ enters as a 0/0 before Nettlecyst attaches, so
/// a "power 4 or greater enters" ability (Vaultborn Tyrant) does not trigger
/// even though the Germ is 4/4 once equipped.
#[test]
fn nettlecyst_germ_enters_as_a_zero_zero_for_power_checking_triggers() {
    use crate::support::game::five_color_setup;
    use crate::support::{inspect::observed, play::enter_and_settle};
    let mut s = five_color_setup(&["Nettlecyst", "Sol Ring", "Vaultborn Tyrant"]);
    s.force_permanent_on_battlefield(0, "Vaultborn Tyrant");
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Sol Ring");
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    let life = s.game().state.players[0].life;
    enter_and_settle(&mut s, "Nettlecyst");
    let [germ] = s.battlefield_permanents_named(0, "Phyrexian Germ Token")[..] else {
        panic!("one Germ");
    };
    assert_eq!(observed(&s, germ).power, 4, "equipped Germ is 4/4");
    assert_eq!(s.game().state.players[0].life, life, "no entry trigger");
}

fn nettlecyst_germs(
    s: &crate::support::game::Scenario,
) -> Vec<managym::state::game_object::PermanentId> {
    s.battlefield_permanents_named(0, "Phyrexian Germ Token")
}

/// Ruling: a permanent that is both an artifact and an enchantment counts
/// once for the equipped creature's bonus.
#[test]
fn nettlecyst_counts_an_artifact_enchantment_once() {
    use crate::support::game::{five_color_setup, until_end_of_turn};
    use crate::support::{inspect::observed, play::enter_and_settle};
    use managym::state::{card::CardType, effect::Modification};
    let mut s = five_color_setup(&["Nettlecyst", "Sol Ring"]);
    enter_and_settle(&mut s, "Nettlecyst");
    let [germ] = nettlecyst_germs(&s)[..] else {
        panic!("one Germ");
    };
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    assert_eq!(observed(&s, germ).power, 2);
    until_end_of_turn(
        &mut s,
        ring,
        Modification::AddTypes(vec![CardType::Enchantment]),
    );
    assert_eq!(
        observed(&s, germ).power,
        2,
        "Sol Ring counts once, not twice"
    );
}

/// Ruling: destroying the Germ leaves the Equipment on the battlefield.
#[test]
fn nettlecyst_stays_when_its_germ_is_destroyed() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand};
    use crate::support::play::{cast_card, enter_and_settle, settle};
    let mut s = five_color_setup(&["Nettlecyst", "Lightning Bolt"]);
    enter_and_settle(&mut s, "Nettlecyst");
    let [germ] = nettlecyst_germs(&s)[..] else {
        panic!("one Germ");
    };
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.set_player_mana_pool(0, "R");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(germ)));
    settle(&mut s);
    assert!(nettlecyst_germs(&s).is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Nettlecyst").len(), 1);
}

/// Ruling: paying the equip cost moves Nettlecyst to another creature, and
/// the unequipped Germ, a 0/0, goes to the graveyard and ceases to exist.
#[test]
fn nettlecyst_equip_moves_it_and_the_unequipped_germ_dies() {
    use crate::support::game::{clear_summoning_sickness, five_color_setup};
    use crate::support::{
        inspect::observed,
        play::{activate, enter_and_settle, settle, spend_colorless},
    };
    let mut s = five_color_setup(&["Nettlecyst", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    enter_and_settle(&mut s, "Nettlecyst");
    let nettlecyst = s.battlefield_permanents_named(0, "Nettlecyst")[0];
    s.set_player_mana_pool(0, "2R");
    activate(&mut s, nettlecyst, 0);
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(nettlecyst_germs(&s).is_empty(), "the Germ left the game");
    assert_eq!(observed(&s, ogre).power, 3, "the Ogre is equipped");
}

/// Ruling: with two Germs created, the Equipment attaches to one and the
/// other dies as a 0/0.
#[test]
fn nettlecyst_with_doubled_tokens_attaches_to_one_germ() {
    use crate::support::game::five_color_setup;
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Nettlecyst", "Doubling Season"]);
    s.force_permanent_on_battlefield(0, "Doubling Season");
    enter_and_settle(&mut s, "Nettlecyst");
    let created = s
        .game()
        .state
        .latest_objects()
        .filter(|(_, object)| object.name == "Phyrexian Germ Token")
        .count();
    assert_eq!(created, 2, "Doubling Season made two Germs");
    let [attached] = nettlecyst_germs(&s)[..] else {
        panic!("one Germ survives");
    };
    assert_eq!(crate::support::inspect::observed(&s, attached).power, 2);
}

/// Ruling: the Germ token is named "Phyrexian Germ".
#[test]
fn nettlecyst_makes_a_phyrexian_germ() {
    use crate::support::game::five_color_setup;
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Nettlecyst"]);
    enter_and_settle(&mut s, "Nettlecyst");
    let [germ] = nettlecyst_germs(&s)[..] else {
        panic!("one Germ");
    };
    let view = s.game().characteristics(germ);
    assert!(view.has_subtype("Phyrexian") && view.has_subtype("Germ"));
}

/// Cast Bone Shards at an opposing Hill Giant with the given extra cards in
/// hand and creatures on the battlefield; stops at the additional-cost choice.
fn bone_shards_at_giant(
    hand: &[&str],
    creatures: usize,
) -> (
    crate::support::game::Scenario,
    managym::state::game_object::PermanentId,
) {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::cast_card,
    };
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Bone Shards", "Gray Ogre", "Hill Giant"]);
    for _ in 0..creatures {
        s.force_permanent_on_battlefield(0, "Gray Ogre");
    }
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    for name in hand {
        force_new_card_in_hand(&mut s, 0, name);
    }
    s.set_player_mana_pool(0, "B");
    let shards = force_new_card_in_hand(&mut s, 0, "Bone Shards");
    cast_card(&mut s, shards);
    // A lone legal target is chosen for the player.
    if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::Permanent(giant)));
    }
    (s, giant)
}

fn cost_offers(s: &crate::support::game::Scenario) -> Vec<String> {
    s.game()
        .semantic_decision_frame()
        .unwrap()
        .offers
        .iter()
        .map(|o| o.label.clone())
        .collect()
}

/// The additional cost is exactly one of sacrificing a creature or discarding
/// a card (CR 601.2b); the spell itself is on the stack, so it cannot be the
/// discarded card, and an empty hand leaves only the sacrifice.
#[test]
fn bone_shards_requires_exactly_one_additional_cost() {
    use crate::support::play::settle;
    let (s, _) = bone_shards_at_giant(&[], 1);
    assert_eq!(cost_offers(&s), ["Sacrifice Gray Ogre"]);
    let (s, _) = bone_shards_at_giant(&["Hill Giant"], 0);
    assert_eq!(
        cost_offers(&s),
        ["SelectCard"],
        "the discard, nothing to sacrifice"
    );
    let (mut s, giant) = bone_shards_at_giant(&["Hill Giant"], 1);
    let offers = cost_offers(&s);
    assert!(
        offers.iter().any(|o| o.starts_with("Sacrifice")),
        "{offers:?}"
    );
    assert!(
        offers.iter().any(|o| o.starts_with("Discard")),
        "{offers:?}"
    );
    let discard = offers
        .iter()
        .position(|o| o.starts_with("Discard"))
        .unwrap();
    s.step_action(discard);
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
}

/// CR 601.2a-b: with Bone Shards as the only card in hand (the spell leaves the
/// hand to be cast, so nothing else can be discarded) and no creature to
/// sacrifice, the additional cost cannot be paid and the spell is not offered.
#[test]
fn bone_shards_is_not_castable_as_the_last_card_with_no_creature() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::can_cast,
    };
    let mut s = five_color_unfunded_setup(&["Bone Shards", "Hill Giant"]);
    s.force_permanent_on_battlefield(1, "Hill Giant");
    s.set_player_mana_pool(0, "B");
    let shards = force_new_card_in_hand(&mut s, 0, "Bone Shards");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, shards));
}

/// Bone Shards destroys a planeswalker as well as a creature.
#[test]
fn bone_shards_destroys_a_planeswalker() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, set_counters},
        play::{cast_card, settle},
    };
    use managym::state::{game_object::Target, permanent::CounterKind};
    let mut s = five_color_unfunded_setup(&["Bone Shards", "Gray Ogre", "Chandra, Flameshaper"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let walker = s.force_permanent_on_battlefield(1, "Chandra, Flameshaper");
    set_counters(&mut s, walker, CounterKind::Loyalty, 4);
    s.set_player_mana_pool(0, "B");
    let shards = force_new_card_in_hand(&mut s, 0, "Bone Shards");
    cast_card(&mut s, shards);
    if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::Permanent(walker)));
    }
    s.step_action(0);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(1, "Chandra, Flameshaper")
        .is_empty());
}

/// CR 601.2g-h: the sole creature can pay for the spell's {B} and then be
/// sacrificed as its additional cost; Bone Shards still resolves.
#[test]
fn bone_shards_sacrifices_the_only_creature_that_paid_its_mana() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Bone Shards", "Birds of Paradise", "Hill Giant"]);
    let birds = s.force_permanent_on_battlefield(0, "Birds of Paradise");
    clear_summoning_sickness(&mut s, birds);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let shards = force_new_card_in_hand(&mut s, 0, "Bone Shards");
    cast_card(&mut s, shards);
    if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::Permanent(giant)));
    }
    assert_eq!(cost_offers(&s), ["Sacrifice Birds of Paradise"]);
    s.step_action(0);
    assert!(s
        .battlefield_permanents_named(0, "Birds of Paradise")
        .is_empty());
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
}

/// Both costs are paid during casting (CR 601.2g-h): the sacrificed creature
/// is already in the graveyard while Bone Shards waits on the stack.
#[test]
fn bone_shards_additional_cost_cannot_be_responded_to() {
    use crate::support::play::settle;
    let (mut s, _) = bone_shards_at_giant(&[], 1);
    s.step_action(0);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert_eq!(
        s.battlefield_permanents_named(1, "Hill Giant").len(),
        1,
        "still waiting on the stack"
    );
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
}

/// <https://www.cranial-insertion.com/article/3738#q6>
/// The level symbol itself is lost before
/// it can grant protection in layer 6 or set base P/T in layer 7b.
#[test]
fn dress_down_suppresses_hexdrinker_in_either_timestamp_order() {
    use crate::support::{
        game::set_counters,
        inspect::{counters_of, has_action, library, observed},
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, permanent::CounterKind};

    for dress_first in [false, true] {
        for (level, pt, quality) in [(3, (4, 4), "instant"), (8, (6, 6), "everything")] {
            let mut s = five_color_setup(&["Hexdrinker", "Dress Down", "Lightning Bolt"]);
            let place_snake = |s: &mut Scenario| {
                let snake = s.force_permanent_on_battlefield(0, "Hexdrinker");
                set_counters(s, snake, CounterKind::Level, level);
                snake
            };
            let cast_dress = |s: &mut Scenario| {
                let dress = cast(s, "Dress Down");
                let before = library(s, 0).len();
                spend_colorless(s);
                settle(s);
                assert_eq!(library(s, 0).len(), before - 1);
                dress
            };
            let (snake, dress) = if dress_first {
                let dress = cast_dress(&mut s);
                (place_snake(&mut s), dress)
            } else {
                let snake = place_snake(&mut s);
                assert_eq!(s.game().characteristics(snake).pt(), pt);
                (snake, cast_dress(&mut s))
            };
            let level_up = |a: &Action| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == snake);
            s.game_mut().scenario_refresh_priority().unwrap();
            assert_eq!(counters_of(&s, snake, CounterKind::Level), level);
            assert_eq!(s.game().characteristics(snake).pt(), (2, 1));
            assert!(observed(&s, snake).protection_from.is_empty());
            assert!(!has_action(&s, level_up));

            let mut bolt = s.clone();
            cast(&mut bolt, "Lightning Bolt");
            assert!(bolt.choose_target(Target::Permanent(snake)));
            settle(&mut bolt);
            assert!(bolt.game().state.permanents[snake].is_none());

            s.advance_to_active_step(0, StepKind::End);
            settle(&mut s);
            assert_eq!(zone_of(&s, dress), Some(ZoneType::Graveyard));
            assert_eq!(counters_of(&s, snake, CounterKind::Level), level);
            assert_eq!(s.game().characteristics(snake).pt(), pt);
            assert_eq!(observed(&s, snake).protection_from, [quality]);
            s.advance_to_active_step(0, StepKind::Main);
            s.set_player_mana_pool(0, "1");
            s.game_mut().scenario_refresh_priority().unwrap();
            assert!(has_action(&s, level_up));
        }
    }
}

#[test]
fn dress_down_flashed_during_end_step_waits_for_opponents_end_step() {
    use crate::support::play::{cast, settle};

    let mut s = five_color_setup(&["Dress Down"]);
    s.advance_to_active_step(0, StepKind::End);
    s.set_player_mana_pool(0, "1U");
    let dress = cast(&mut s, "Dress Down");
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(zone_of(&s, dress), Some(ZoneType::Battlefield));
    s.advance_to_active_step(1, StepKind::End);
    settle(&mut s);
    assert_eq!(zone_of(&s, dress), Some(ZoneType::Graveyard));
}

#[test]
fn dress_down_stops_entry_triggers_but_allows_later_keyword_grants() {
    use crate::support::{
        game::until_end_of_turn,
        inspect::{keywords, permanent_of},
        play::enter_and_settle,
    };
    use managym::state::{
        card::{Keyword, Keywords},
        effect::Modification,
    };
    for suppressed in [false, true] {
        let mut s = five_color_setup(&["Dress Down", "Inspiring Overseer"]);
        if suppressed {
            s.force_permanent_on_battlefield(0, "Dress Down");
        }
        let life = s.game().state.players[0].life;
        let card = enter_and_settle(&mut s, "Inspiring Overseer");
        let angel = permanent_of(&s, card).unwrap();
        assert_eq!(
            s.game().state.players[0].life,
            life + if suppressed { 0 } else { 1 }
        );
        assert_eq!(keywords(&s, angel).has(Keyword::Flying), !suppressed);
        until_end_of_turn(
            &mut s,
            angel,
            Modification::AddKeywords(Keywords::of(&[Keyword::Haste])),
        );
        assert!(keywords(&s, angel).has(Keyword::Haste));
    }
}

/// Dress Down only stops creatures' entry triggers and abilities; Tibalt,
/// Cosmic Impostor is a planeswalker, so its entry-time emblem (CR 614.12,
/// not a triggered ability) is still created and keeps its exiled cards playable.
#[test]
fn tibalt_still_gets_its_emblem_under_dress_down() {
    use crate::support::{
        game::{move_to_hand, pin_library_top},
        inspect::{can_cast, permanent_of, zone_of},
        play::{activate, cast_profiles, command, settle},
    };
    use managym::state::{card::SpellProfile, zone::ZoneType};

    let mut s = five_color_setup(&["Valki, God of Lies", "Dress Down", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Dress Down");
    let tibalt = move_to_hand(&mut s, "Valki, God of Lies");
    let top = pin_library_top(&mut s, 0, &["Hill Giant"])[0];
    s.set_player_mana_pool(0, "BBBBBBR");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(cast_profiles(&mut s, tibalt).contains(&SpellProfile::BackFace));
    command(&mut s, |action| {
        matches!(action, Action::CastSpell { object, profile, .. }
            if *object == tibalt && *profile == SpellProfile::BackFace)
    });
    settle(&mut s);
    let walker = permanent_of(&s, tibalt).expect("Tibalt on the battlefield");
    assert_eq!(s.zone_size(0, ZoneType::Command), 1);
    activate(&mut s, walker, 0);
    settle(&mut s);
    let top = crate::support::inspect::now(&s, top);
    assert_eq!(zone_of(&s, top), Some(ZoneType::Exile));
    s.set_player_mana_pool(0, "WWWW");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, top));
}

#[test]
fn blazing_rootwalla_casts_during_cleanup_and_pumps_once() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::{can_activate, now, permanent_of, stack_spell_card, zone_of},
        play::{activate, pass_until, resolve_top, select_card, settle},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind, state::zone::ZoneType};

    let mut s = five_color_unfunded_setup(&["Blazing Rootwalla"]);
    let card = move_to_hand(&mut s, "Blazing Rootwalla");
    for _ in 0..7 {
        move_to_hand(&mut s, "Forest");
    }
    s.advance_to_active_step(0, StepKind::Cleanup);
    pass_until(&mut s, ActionSpaceKind::Discard);
    select_card(&mut s, card);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    resolve_top(&mut s);
    select_card(&mut s, card);
    assert_eq!(stack_spell_card(&s, "Blazing Rootwalla"), now(&s, card));
    settle(&mut s);
    let lizard = permanent_of(&s, card).unwrap();
    s.set_player_mana_pool(0, "RR");
    activate(&mut s, lizard, 0);
    settle(&mut s);
    let c = s.game().characteristics(lizard);
    assert_eq!((c.power, c.toughness), (3, 1));
    assert!(!can_activate(&s, lizard));
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(s.game().characteristics(lizard).power, 1);
}

/// Archon of Cruelty: entering makes the targeted opponent sacrifice a
/// creature, discard and lose 3 life while its controller draws and gains 3.
#[test]
fn archon_of_cruelty_drains_the_targeted_opponent_when_it_enters() {
    use crate::support::{
        game::five_color_setup,
        play::{enter_and_settle, settle, target_opponent},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    let mut s = five_color_setup(&["Archon of Cruelty", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    crate::support::game::force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    let (mine, theirs) = (s.life(0), s.life(1));
    let (hand0, hand1) = (
        s.zone_size(0, ZoneType::Hand),
        s.zone_size(1, ZoneType::Hand),
    );
    enter_and_settle(&mut s, "Archon of Cruelty");
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        target_opponent(&mut s);
    }
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert_eq!(s.life(1), theirs - 3);
    assert_eq!(s.life(0), mine + 3);
    assert_eq!(s.zone_size(1, ZoneType::Hand), hand1 - 1);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand0 + 1);
}

/// Living weapon (CR 702.92): Kaldra Compleat's Germ enters 0/0 and, equipped,
/// is a 5/5 with first strike, trample, indestructible and haste.
#[test]
fn kaldra_compleat_germ_is_a_five_five_with_granted_keywords() {
    use crate::support::game::five_color_setup;
    use crate::support::{inspect::observed, play::enter_and_settle};
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Kaldra Compleat"]);
    enter_and_settle(&mut s, "Kaldra Compleat");
    let [germ] = s.battlefield_permanents_named(0, "Phyrexian Germ Token")[..] else {
        panic!("one Germ");
    };
    let view = observed(&s, germ);
    assert_eq!((view.power, view.toughness), (5, 5));
    for k in [
        Keyword::FirstStrike,
        Keyword::Trample,
        Keyword::Indestructible,
        Keyword::Haste,
    ] {
        assert!(view.keywords.has(k), "{k:?}");
    }
}

mod esper_sentinel {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, until_end_of_turn, Scenario},
        inspect::{hand, zone_of},
        play::{cast, cast_card, pass_until, pay_or_decline, resolve_top, settle, spend_colorless},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{effect::Modification, player::ManaPayment, target::Target, zone::ZoneType},
    };

    fn check_payment(s: &mut Scenario, amount: u16) {
        pass_until(s, ActionSpaceKind::PayOrNot);
        assert_eq!(s.action_space().player.unwrap().0, 0);
        let pool = s.game().state.players[0].mana_pool.total();
        let hands = [0, 1].map(|seat| hand(s, seat).len());
        let mut paid = s.clone();
        pay_or_decline(&mut paid, true);
        spend_colorless(&mut paid);
        assert_eq!(
            paid.game().state.players[0].mana_pool.total(),
            pool - amount
        );
        assert_eq!([0, 1].map(|seat| hand(&paid, seat).len()), hands);

        pay_or_decline(s, false);
        assert_eq!(s.game().state.players[0].mana_pool.total(), pool);
        assert_eq!(hand(s, 0).len(), hands[0]);
        assert_eq!(hand(s, 1).len(), hands[1] + 1);
    }

    #[test]
    fn caster_can_pay_or_decline_even_at_nonpositive_power() {
        for mode in [ManaPayment::Auto, ManaPayment::Manual] {
            for power in [1, 0, -1] {
                let mut s = five_color_setup(&["Esper Sentinel", "Mishra's Bauble"]);
                s.game_mut().mana_payment = [mode; 2];
                let sentinel = s.force_permanent_on_battlefield(1, "Esper Sentinel");
                until_end_of_turn(
                    &mut s,
                    sentinel,
                    Modification::ModifyPt {
                        power: power - 1,
                        toughness: 0,
                    },
                );
                s.set_player_mana_pool(0, if power > 0 { "1" } else { "" });
                let bauble = cast(&mut s, "Mishra's Bauble");
                check_payment(&mut s, u16::from(power > 0));
                assert_eq!(zone_of(&s, bauble), Some(ZoneType::Stack));
            }
        }
    }

    #[test]
    fn reads_pumped_power_at_resolution_and_after_bounce() {
        for bounce in [false, true] {
            let mut s = five_color_setup(&[
                "Esper Sentinel",
                "Mishra's Bauble",
                "Giant Growth",
                "Unsummon",
            ]);
            let sentinel = s.force_permanent_on_battlefield(1, "Esper Sentinel");
            cast(&mut s, "Mishra's Bauble");
            cast(&mut s, "Giant Growth");
            assert!(s.choose_target(Target::Permanent(sentinel)));
            spend_colorless(&mut s);
            resolve_top(&mut s);
            if bounce {
                cast(&mut s, "Unsummon");
                assert!(s.choose_target(Target::Permanent(sentinel)));
                spend_colorless(&mut s);
            }
            check_payment(&mut s, 4);
        }
    }

    #[test]
    fn each_caster_has_a_first_spell_even_on_the_same_turn() {
        let mut s = five_color_setup(&["Esper Sentinel", "Mishra's Bauble", "Giant Growth"]);
        let sentinel = s.force_permanent_on_battlefield(0, "Esper Sentinel");
        s.force_permanent_on_battlefield(1, "Esper Sentinel");
        let growth = force_new_card_in_hand(&mut s, 1, "Giant Growth");
        cast(&mut s, "Mishra's Bauble");
        check_payment(&mut s, 1);
        s.pass_priority();
        cast_card(&mut s, growth);
        assert!(s.choose_target(Target::Permanent(sentinel)));
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::PayOrNot);
        assert_eq!(s.action_space().player.unwrap().0, 1);
        pay_or_decline(&mut s, false);
        assert_eq!(hand(&s, 0).len(), 1);
    }

    #[test]
    fn first_opposing_noncreature_counts_before_entry_and_resets_each_turn() {
        for late in [false, true] {
            let mut s = five_color_setup(&["Esper Sentinel", "Gray Ogre", "Mishra's Bauble"]);
            if !late {
                s.force_permanent_on_battlefield(1, "Esper Sentinel");
            }
            cast(&mut s, "Gray Ogre");
            spend_colorless(&mut s);
            settle(&mut s);
            assert!(hand(&s, 1).is_empty());
            cast(&mut s, "Mishra's Bauble");
            if !late {
                check_payment(&mut s, 1);
            }
            settle(&mut s);
            if late {
                s.force_permanent_on_battlefield(1, "Esper Sentinel");
            }
            cast(&mut s, "Mishra's Bauble");
            assert_eq!(s.game().state.stack_objects.len(), 1);
            settle(&mut s);
            assert_eq!(hand(&s, 1).len(), usize::from(!late));
            s.advance_to_active_step(1, StepKind::Main);
            s.advance_to_active_step(0, StepKind::Main);
            s.set_player_mana_pool(0, "1");
            cast(&mut s, "Mishra's Bauble");
            check_payment(&mut s, 1);
        }
    }
}

/// Kaldra Compleat: the equipped creature exiles an indestructible creature
/// it deals combat damage to, but a creature blocked by nothing only hits the
/// player.
#[test]
fn kaldra_compleat_exiles_an_indestructible_creature_it_damages_in_combat() {
    use crate::support::{
        game::five_color_setup,
        inspect::zone_of,
        play::{attack_with, enter_and_settle, pass_until, settle},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};

    let setup = || {
        let mut s = five_color_setup(&["Kaldra Compleat", "Blightsteel Colossus"]);
        let colossus = s.force_permanent_on_battlefield(1, "Blightsteel Colossus");
        let object = s.game().state.permanents[colossus].as_ref().unwrap().object;
        enter_and_settle(&mut s, "Kaldra Compleat");
        let [germ] = s.battlefield_permanents_named(0, "Phyrexian Germ Token")[..] else {
            panic!("one Germ");
        };
        (s, germ, object)
    };

    let (mut s, germ, colossus) = setup();
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, germ);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
        s.decline_block();
    }
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    settle(&mut s);
    assert_eq!(
        zone_of(&s, crate::support::inspect::now(&s, colossus)),
        Some(managym::state::zone::ZoneType::Exile)
    );

    let (mut s, germ, colossus) = setup();
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, germ);
    while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
        s.decline_block();
    }
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(1, 15);
    assert_eq!(
        zone_of(&s, crate::support::inspect::now(&s, colossus)),
        Some(managym::state::zone::ZoneType::Battlefield)
    );
}

/// Archon of Cruelty ruling 2021-06-18: the opponent loses 3 life while the
/// sacrificed creature is already gone, and if that loss is lethal the
/// creature's death trigger never reaches the stack.
#[test]
fn archon_of_cruelty_lethal_life_loss_stops_the_opponents_death_trigger() {
    use crate::support::{
        game::five_color_setup,
        play::{enter_and_settle, settle, target_opponent},
    };
    use managym::agent::action::ActionSpaceKind;
    for (life, over) in [(3, true), (20, false)] {
        let mut s = five_color_setup(&["Archon of Cruelty", "Vengeful Bloodwitch"]);
        s.force_permanent_on_battlefield(1, "Vengeful Bloodwitch");
        s.game_mut().state.players[1].life = life;
        enter_and_settle(&mut s, "Archon of Cruelty");
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            target_opponent(&mut s);
        }
        settle(&mut s);
        assert_eq!(s.game().is_game_over(), over, "life={life}");
        if over {
            // Bloodwitch's drain never happened: only Archon's own gain.
            s.assert_life(0, 23);
        } else {
            // The trigger waited, then drained after Archon resolved.
            s.assert_life(0, 22);
            s.assert_life(1, 18);
        }
    }
}

/// Archon of Cruelty: the attack trigger drains the targeted opponent the same
/// way, and a planeswalker is a legal sacrifice when no creature remains.
#[test]
fn archon_of_cruelty_attack_trigger_drains_and_may_take_a_planeswalker() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, force_new_card_in_hand},
        play::{attack_with, pass_until, target_opponent},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    for victim in ["Gray Ogre", "Oko, Thief of Crowns"] {
        let mut s = five_color_setup(&["Archon of Cruelty", "Gray Ogre", "Oko, Thief of Crowns"]);
        let archon = s.force_permanent_on_battlefield(0, "Archon of Cruelty");
        clear_summoning_sickness(&mut s, archon);
        s.force_permanent_on_battlefield(1, victim);
        force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        let hands = (
            s.zone_size(0, ZoneType::Hand),
            s.zone_size(1, ZoneType::Hand),
        );
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, archon);
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            target_opponent(&mut s);
        }
        for _ in 0..6 {
            if s.game().state.stack_objects.is_empty() && s.game().state.pending_triggers.is_empty()
            {
                break;
            }
            if s.action_space().kind == ActionSpaceKind::Priority {
                s.pass_priority();
            } else {
                s.step_action(0);
            }
        }
        assert!(
            s.battlefield_permanents_named(1, victim).is_empty(),
            "{victim}: {:?}",
            s.action_space()
        );
        s.assert_life(1, 17);
        s.assert_life(0, 23);
        assert_eq!(s.zone_size(1, ZoneType::Hand), hands.1 - 1);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hands.0 + 1);
    }
}

/// CR 608.2b: with its only target illegal on resolution, none of Archon's
/// instructions happen, including the controller's draw and life gain.
#[test]
fn archon_of_cruelty_does_nothing_when_its_target_becomes_illegal() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, player_effect},
        play::{enter_until_target, settle, target_opponent},
    };
    use managym::state::{
        effect::{EffectDuration, Modification},
        zone::ZoneType,
    };

    let mut s = five_color_setup(&["Archon of Cruelty", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    let hands = (
        s.zone_size(0, ZoneType::Hand),
        s.zone_size(1, ZoneType::Hand),
    );
    enter_until_target(&mut s, "Archon of Cruelty");
    target_opponent(&mut s);
    player_effect(&mut s, 1, Modification::Hexproof, EffectDuration::EndOfTurn);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    s.assert_life(0, 20);
    s.assert_life(1, 20);
    assert_eq!(s.zone_size(1, ZoneType::Hand), hands.1);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hands.0);
}

mod urzas_saga {
    use crate::support::{
        game::{five_color_setup, move_to_hand, until_end_of_turn, Scenario},
        inspect::{
            can_cast, can_play_land, card_of, counters_of, has_action, library, library_card,
            offered_cards, offered_cards_with_aliases, permanent_named, permanent_of, tapped,
            zone_of,
        },
        play::{
            activate, fork_selecting, next_precombat_main_of, pass_until, play_land, settle,
            tap_for_mana,
        },
    };
    use managym::{
        agent::{
            action::{Action, ActionSpaceKind},
            observation::Observation,
        },
        flow::{event::GameEvent, turn::StepKind},
        state::{
            effect::Modification,
            game_object::{PermanentId, PlayerId},
            mana::{Mana, ManaCost},
            permanent::CounterKind,
            zone::ZoneType,
        },
    };

    const SAGA: &str = "Urza's Saga";
    const MOON: &str = "Magus of the Moon";

    fn chapter_two(s: &mut Scenario) -> PermanentId {
        let saga = play_land(s, SAGA);
        assert_eq!(counters_of(s, saga, CounterKind::Lore), 1);
        assert!(s
            .game()
            .characteristics(saga)
            .activated_abilities
            .is_empty());
        settle(s);
        assert_eq!(s.game().characteristics(saga).activated_abilities.len(), 1);
        next_precombat_main_of(s, 0);
        assert_eq!(counters_of(s, saga, CounterKind::Lore), 2);
        saga
    }

    fn final_chapter(s: &mut Scenario, saga: PermanentId) {
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        assert_eq!(counters_of(s, saga, CounterKind::Lore), 3);
        assert_eq!(s.game().state.stack_objects.len(), 1);
    }

    #[test]
    fn second_construct_in_response_to_chapter_three() {
        use crate::support::play::{cast, select_card};
        let mut s = five_color_setup(&[SAGA, "Sol Ring", "Black Lotus"]);
        s.set_player_mana_pool(0, "");
        let saga = play_land(&mut s, SAGA);
        let object = card_of(&s, saga);
        settle(&mut s);
        s.allow_priority_floats();
        tap_for_mana(&mut s, saga);
        cast(&mut s, "Sol Ring");
        settle(&mut s);
        let ring = permanent_named(&s, "Sol Ring");

        next_precombat_main_of(&mut s, 0);
        settle(&mut s);
        tap_for_mana(&mut s, ring);
        activate(&mut s, saga, 1);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Construct Token").len(),
            1
        );

        final_chapter(&mut s, saga);
        tap_for_mana(&mut s, ring);
        activate(&mut s, saga, 1);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let lotus = offered_cards(&s)
            .into_iter()
            .find(|&id| s.game().state[id].name == "Black Lotus")
            .unwrap();
        select_card(&mut s, lotus);
        settle(&mut s);
        assert_eq!(zone_of(&s, object), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, lotus), Some(ZoneType::Battlefield));
        let tokens = s.battlefield_permanents_named(0, "Construct Token");
        assert_eq!(tokens.len(), 2);
        for token in tokens {
            assert_eq!(s.game().characteristics(token).pt(), (4, 4));
        }
    }

    #[test]
    fn cr_715_3a_blood_moon_on_entry_pauses_chapters_without_replaying_one() {
        let mut s = five_color_setup(&[SAGA, MOON]);
        let moon = s.force_permanent_on_battlefield(0, MOON);
        s.set_player_mana_pool(0, "");
        let saga = play_land(&mut s, SAGA);
        let view = s.game().characteristics(saga);
        assert!(view.has_subtype("Saga") && view.has_subtype("Mountain"));
        assert!(!view.has_subtype("Urza's"));
        assert!(view.triggered_abilities.is_empty());
        assert_eq!(view.activated_abilities.len(), 1);
        assert!(s.game().state.stack_objects.is_empty());
        s.allow_priority_floats();
        tap_for_mana(&mut s, saga);
        assert_eq!(
            s.game().state.players[0].mana_pool.mana(),
            &Mana::parse("R")
        );
        next_precombat_main_of(&mut s, 0);
        assert_eq!(counters_of(&s, saga, CounterKind::Lore), 1);
        let source = card_of(&s, moon);
        s.game_mut().move_object(source, ZoneType::Graveyard);
        settle(&mut s);
        assert!(s
            .game()
            .characteristics(saga)
            .activated_abilities
            .is_empty());
        next_precombat_main_of(&mut s, 0);
        assert_eq!(counters_of(&s, saga, CounterKind::Lore), 2);
        assert_eq!(s.game().characteristics(saga).activated_abilities.len(), 1);
        let object = card_of(&s, saga);
        final_chapter(&mut s, saga);
        settle(&mut s);
        assert_eq!(zone_of(&s, object), Some(ZoneType::Graveyard));
    }

    #[test]
    fn cr_305_7_blood_moon_preserves_granted_abilities() {
        for chapter in [1, 2] {
            let mut s = five_color_setup(&[SAGA, MOON]);
            let saga = play_land(&mut s, SAGA);
            settle(&mut s);
            if chapter == 2 {
                next_precombat_main_of(&mut s, 0);
            }
            let grants = s.game().characteristics(saga).activated_abilities.clone();
            s.force_permanent_on_battlefield(0, MOON);
            next_precombat_main_of(&mut s, 0);
            assert_eq!(counters_of(&s, saga, CounterKind::Lore), chapter);
            let view = s.game().characteristics(saga);
            assert!(view.triggered_abilities.is_empty());
            assert_eq!(view.activated_abilities.len(), grants.len() + 1);
            for grant in grants.iter() {
                assert!(view
                    .activated_abilities
                    .iter()
                    .any(|a| a.acquired == grant.acquired && a.effects == grant.effects));
            }
        }
    }

    #[test]
    fn cr_715_4_losing_chapters_at_three_delays_sacrifice_until_they_return() {
        let mut s = five_color_setup(&[SAGA]);
        let saga = chapter_two(&mut s);
        let object = card_of(&s, saga);
        final_chapter(&mut s, saga);
        until_end_of_turn(&mut s, saga, Modification::LoseAllAbilities);
        settle(&mut s);
        assert_eq!(permanent_of(&s, object), Some(saga));
        s.advance_to_active_step(1, StepKind::Main);
        assert_eq!(zone_of(&s, object), Some(ZoneType::Graveyard));
    }

    #[test]
    fn urzas_land_type_alone_does_not_complete_tron() {
        let mut s = five_color_setup(&[SAGA]);
        let saga = play_land(&mut s, SAGA);
        let view = s.game().characteristics(saga);
        assert!(view.has_subtype("Urza's"));
        for subtype in ["Mine", "Power-Plant", "Tower"] {
            assert!(!view.has_subtype(subtype));
        }
    }

    #[test]
    fn cr_400_7_land_grants_belong_to_one_incarnation() {
        let mut s = five_color_setup(&[SAGA]);
        let mut hand = s.clone();
        let card = move_to_hand(&mut hand, SAGA);
        assert!(can_play_land(&hand, card));
        assert!(!can_cast(&hand, card));
        let saga = chapter_two(&mut s);
        s.allow_priority_floats();
        tap_for_mana(&mut s, saga);
        assert_eq!(
            s.game().state.players[0].mana_pool.mana(),
            &Mana::parse("C")
        );
        let object = card_of(&s, saga);
        let exiled = s.game_mut().move_object(object, ZoneType::Exile);
        let returned = s.game_mut().move_object(exiled, ZoneType::Battlefield);
        let fresh = permanent_of(&s, returned).unwrap();
        assert!(s
            .game()
            .characteristics(fresh)
            .activated_abilities
            .is_empty());
        assert_eq!(counters_of(&s, fresh, CounterKind::Lore), 1);
    }

    #[test]
    fn chapter_three_searches_privately_by_printed_cost_and_always_shuffles() {
        const ZERO: &str = "Mishra's Bauble";
        const ONE: &str = "Soul-Guide Lantern";
        let cards = [
            SAGA,
            ZERO,
            ONE,
            "Engineered Explosives",
            "Atomic Microsizer",
            "Treasure Vault",
            "Chromatic Star",
            "Bear Cub",
        ];
        let mut s = five_color_setup(&cards);
        let saga = chapter_two(&mut s);
        s.set_player_mana_pool(0, "2R");
        activate(&mut s, saga, 1);
        settle(&mut s);
        let token = permanent_named(&s, "Construct Token");
        assert_eq!(s.game().characteristics(token).pt(), (1, 1));
        let object = card_of(&s, saga);
        final_chapter(&mut s, saga);
        // The catalog lacks both a {C} artifact and a nonartifact costing {1}.
        let before = library(&s, 0);
        for &id in &before {
            let cost = match s.game().state[id].name.as_str() {
                "Chromatic Star" => "{C}",
                "Bear Cub" => "{1}",
                _ => continue,
            };
            s.game_mut().state[id].mana_cost = Some(ManaCost::parse(cost));
        }
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        assert!(has_action(&s, |a| matches!(a, Action::Decline { .. })));
        let mut offers = offered_cards_with_aliases(&s);
        let mut expected: Vec<_> = before
            .iter()
            .copied()
            .filter(|&id| matches!(s.game().state[id].name.as_str(), ZERO | ONE))
            .collect();
        offers.sort();
        expected.sort();
        assert_eq!(offers, expected);
        let waiting = Observation::for_player(s.game(), PlayerId(1));
        assert!(waiting.action_space.actions.is_empty());
        assert_eq!(
            waiting.continuation.len(),
            s.game().state.stack_objects.len()
        );
        assert!(waiting
            .opponent_cards
            .iter()
            .all(|card| card.zone != ZoneType::Library));
        for &name in &cards[1..] {
            library_card(&s, 0, name);
        }
        for name in [ZERO, ONE] {
            let chosen = offered_cards(&s)
                .into_iter()
                .find(|&id| s.game().state[id].name == name)
                .unwrap();
            let cursor = s.game().state.events.len();
            let mut found = fork_selecting(&s, chosen);
            settle(&mut found);
            let permanent = permanent_of(&found, chosen).unwrap();
            assert!(!tapped(&found, permanent));
            assert_eq!(found.game().characteristics(token).pt(), (2, 2));
            assert!(!found
                .game()
                .state
                .events
                .iter()
                .skip(cursor)
                .any(|event| matches!(event, GameEvent::SpellCast { .. })));
            assert_ne!(
                library(&found, 0),
                before
                    .iter()
                    .copied()
                    .filter(|&id| id != chosen)
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                zone_of(&found, object),
                Some(if name == ONE {
                    ZoneType::Exile
                } else {
                    ZoneType::Graveyard
                })
            );
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, object), Some(ZoneType::Graveyard));
        assert_eq!(library(&s, 0).len(), before.len());
        assert_ne!(library(&s, 0), before);
    }
}

/// Breya's Apprentice makes a Thopter on entry, and "{T}, Sacrifice an
/// artifact" can feed either mode: an exiled card playable through your next
/// turn, or +2/+0 on a target creature.
#[test]
fn breyas_apprentice_sacrifices_any_artifact_for_either_mode() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, pin_top},
        inspect::{now, zone_of},
        play::{activate, choose_mode, enter_and_settle, resolve_top, settle},
    };
    use managym::{agent::action::Action, flow::turn::StepKind, state::zone::ZoneType};
    let mut s = five_color_setup(&["Breya's Apprentice", "Gray Ogre", "Forest"]);
    let top = pin_top(&mut s, &["Forest"]);
    let entered = enter_and_settle(&mut s, "Breya's Apprentice");
    let apprentice =
        crate::support::inspect::permanent_of(&s, crate::support::inspect::now(&s, entered))
            .expect("entered");
    let thopter = s.battlefield_permanents_named(0, "Thopter Token");
    assert_eq!(thopter.len(), 1);
    let thopter_object = s.game().state.permanents[thopter[0]]
        .as_ref()
        .unwrap()
        .object;
    clear_summoning_sickness(&mut s, apprentice);
    s.advance_to_active_step(0, StepKind::Main);
    activate(&mut s, apprentice, 0);
    choose_mode(&mut s, 0);
    crate::support::play::select_card(&mut s, thopter_object);
    resolve_top(&mut s);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Thopter Token")
        .is_empty());
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
    let exiled = now(&s, top[0]);
    assert!(s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::PlayLand { object, .. } if *object == exiled)));
}

/// Breya's Apprentice rulings 2021-06-18: the exiled card is face up, costs
/// and timing still apply, and any artifact (not only a Thopter) can be
/// sacrificed to choose the +2/+0 mode.
#[test]
fn breyas_apprentice_exiles_face_up_keeps_costs_and_accepts_any_artifact() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, pin_top},
        inspect::{card_of, now, observed, zone_of},
        play::{activate, castable, choose_mode, resolve_top, select_card, settle},
    };
    use managym::{
        agent::observation::Observation,
        flow::turn::StepKind,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };
    let mut s = five_color_setup(&["Breya's Apprentice", "Gray Ogre", "Sol Ring"]);
    let top = pin_top(&mut s, &["Gray Ogre"]);
    let apprentice = s.force_permanent_on_battlefield(0, "Breya's Apprentice");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    clear_summoning_sickness(&mut s, apprentice);
    s.advance_to_active_step(0, StepKind::Main);
    activate(&mut s, apprentice, 0);
    choose_mode(&mut s, 0);
    let ring_card = card_of(&s, ring);
    select_card(&mut s, ring_card);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
    let exiled = now(&s, top[0]);
    let id = s.game().state[exiled].id.0 as i32;
    let opponent = Observation::for_player(s.game(), PlayerId(1));
    let seen = opponent
        .opponent_cards
        .iter()
        .find(|c| c.id == id)
        .expect("face up");
    assert!(!seen.face_down);
    s.set_player_mana_pool(0, "");
    assert!(!castable(&mut s, exiled), "the mana cost is still owed");
    s.set_player_mana_pool(0, "2R");
    assert!(castable(&mut s, exiled));

    let mut s = five_color_setup(&["Breya's Apprentice", "Gray Ogre", "Sol Ring"]);
    let apprentice = s.force_permanent_on_battlefield(0, "Breya's Apprentice");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, apprentice);
    s.advance_to_active_step(0, StepKind::Main);
    activate(&mut s, apprentice, 0);
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    let ring_card = card_of(&s, ring);
    select_card(&mut s, ring_card);
    resolve_top(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Sol Ring").is_empty());
    assert_eq!(
        (observed(&s, ogre).power, observed(&s, ogre).toughness),
        (4, 2)
    );
}

#[allow(unused_imports)]
mod hard_evidence_persist_tests {
    use crate::support::{
        game::{
            five_color_setup, five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard,
        },
        inspect::{counters_of, offered_targets, permanent_named, zone_of},
        play::{cast_card, resolve_everything},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};

    #[test]
    fn hard_evidence_makes_a_crab_and_a_clue() {
        let mut s = five_color_setup(&["Hard Evidence"]);
        let card = force_new_card_in_hand(&mut s, 0, "Hard Evidence");
        s.set_player_mana_pool(0, "U");
        cast_card(&mut s, card);
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Crab Token").len(), 1);
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    }

    #[test]
    fn persist_returns_a_one_toughness_creature_only_to_die_to_state_based_actions() {
        use crate::support::inspect::hand;
        let mut s = five_color_setup(&["Persist", "Helpful Hunter"]);
        let hunter = plant_in_graveyard(&mut s, 0, "Helpful Hunter");
        let card = force_new_card_in_hand(&mut s, 0, "Persist");
        s.set_player_mana_pool(0, "1B");
        let before = hand(&s, 0).len();
        cast_card(&mut s, card);
        assert!(s.choose_target(Target::GraveyardCard(hunter)));
        resolve_everything(&mut s);
        assert_eq!(
            hand(&s, 0).len(),
            before,
            "the Hunter drew a card after dying"
        );
        assert!(s
            .battlefield_permanents_named(0, "Helpful Hunter")
            .is_empty());
        assert_eq!(zone_of(&s, hunter), Some(ZoneType::Graveyard));
    }

    #[test]
    fn persist_returns_a_nonlegendary_creature_with_a_minus_counter() {
        let mut s = five_color_setup(&["Persist", "Gray Ogre", "Thalia, Guardian of Thraben"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let thalia = plant_in_graveyard(&mut s, 0, "Thalia, Guardian of Thraben");
        let card = force_new_card_in_hand(&mut s, 0, "Persist");
        s.set_player_mana_pool(0, "1B");
        cast_card(&mut s, card);
        let targets = offered_targets(&s);
        assert!(targets
            .iter()
            .any(|t| matches!(t, Target::GraveyardCard(o) if *o == ogre)));
        assert!(!targets
            .iter()
            .any(|t| matches!(t, Target::GraveyardCard(o) if *o == thalia)));
        assert!(s.choose_target(targets[0].clone()));
        resolve_everything(&mut s);
        let back = permanent_named(&s, "Gray Ogre");
        assert_eq!(counters_of(&s, back, CounterKind::MinusOneMinusOne), 1);
    }
}

mod unmarked_grave {
    use crate::support::{
        game::five_color_setup,
        inspect::{library_card, offered_cards, zone_of},
        play::{cast_owned, resolve_top, select_card, settle, spend_colorless},
    };
    use managym::state::zone::ZoneType;

    #[test]
    fn finds_a_nonlegendary_card_but_never_a_legendary_one() {
        let mut s =
            five_color_setup(&["Unmarked Grave", "Sol Ring", "Thalia, Guardian of Thraben"]);
        let ring = library_card(&s, 0, "Sol Ring");
        let thalia = library_card(&s, 0, "Thalia, Guardian of Thraben");
        cast_owned(&mut s, "Unmarked Grave");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        let offered = offered_cards(&s);
        assert!(offered.contains(&ring));
        assert!(!offered.contains(&thalia));
        select_card(&mut s, ring);
        settle(&mut s);
        assert_eq!(zone_of(&s, ring), Some(ZoneType::Graveyard));
    }
}

/// Barbed Spike: enters with a Thopter and attaches to it (1/1 flier becomes
/// 2/1); the Thopter is still created when the Equipment is destroyed in response.
#[test]
fn barbed_spike_makes_and_equips_a_thopter() {
    use crate::support::{game::five_color_setup, play::enter_and_settle};
    let mut s = five_color_setup(&["Barbed Spike"]);
    enter_and_settle(&mut s, "Barbed Spike");
    let [thopter] = s.battlefield_permanents_named(0, "Thopter Token")[..] else {
        panic!("one Thopter");
    };
    assert_eq!(s.game().characteristics(thopter).pt(), (2, 1));
    let spike = s.battlefield_permanents_named(0, "Barbed Spike")[0];
    assert!(crate::support::inspect::permanent(&s, spike)
        .attached_to
        .is_some());
}

/// Barbed Spike: one resolution of the enters trigger both creates the Thopter
/// and attaches, so the next priority window already sees a 2/1 equipped Thopter.
#[test]
fn barbed_spike_creates_and_attaches_in_a_single_resolution() {
    use crate::support::{
        game::five_color_setup,
        inspect::permanent,
        play::{cast, resolve_top},
    };
    let mut s = five_color_setup(&["Barbed Spike"]);
    s.set_player_mana_pool(0, "1W");
    cast(&mut s, "Barbed Spike");
    resolve_top(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    assert!(s
        .battlefield_permanents_named(0, "Thopter Token")
        .is_empty());
    resolve_top(&mut s);
    assert!(s.game().state.stack_objects.is_empty());
    let [thopter] = s.battlefield_permanents_named(0, "Thopter Token")[..] else {
        panic!("one Thopter");
    };
    assert_eq!(s.game().characteristics(thopter).pt(), (2, 1));
    let spike = s.battlefield_permanents_named(0, "Barbed Spike")[0];
    assert_eq!(
        permanent(&s, spike).attached_object(),
        Some(permanent(&s, thopter).object)
    );
}

/// Barbed Spike: destroyed before its enters trigger resolves, it still makes
/// the Thopter, which stays unequipped.
#[test]
fn barbed_spike_destroyed_before_its_trigger_resolves_still_makes_a_thopter() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::permanent,
        play::settle,
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Barbed Spike"]);
    s.set_player_mana_pool(0, "1W");
    crate::support::play::cast(&mut s, "Barbed Spike");
    crate::support::play::resolve_top(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    let spike = s.battlefield_permanents_named(0, "Barbed Spike")[0];
    let object = permanent(&s, spike).object;
    move_card(&mut s, object, ZoneType::Graveyard);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    settle(&mut s);
    let [thopter] = s.battlefield_permanents_named(0, "Thopter Token")[..] else {
        panic!("one Thopter");
    };
    assert_eq!(s.game().characteristics(thopter).pt(), (1, 1));
    assert!(permanent(&s, thopter).attached_to.is_none());
}

/// Silverbluff Bridge is an indestructible artifact land that enters tapped
/// and taps for {U} or {R}.
#[test]
fn silverbluff_bridge_is_an_indestructible_artifact_land_for_blue_or_red() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::tapped,
        play::{activate, choose_mode, play_land},
    };
    use managym::state::{
        card::{CardType, Keyword},
        mana::Mana,
    };

    let mut s = five_color_unfunded_setup(&["Silverbluff Bridge"]);
    s.allow_priority_floats();
    let bridge = play_land(&mut s, "Silverbluff Bridge");
    assert!(tapped(&s, bridge), "enters tapped");
    let characteristics = s.game().characteristics(bridge);
    assert!(characteristics.keywords.has(Keyword::Indestructible));
    assert!(characteristics.types.types.contains(&CardType::Artifact));
    for (mode, color) in [(0, "U"), (1, "R")] {
        s.game_mut().state.permanents[bridge]
            .as_mut()
            .unwrap()
            .tapped = false;
        s.set_player_mana_pool(0, "");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, bridge, 0);
        choose_mode(&mut s, mode);
        assert_eq!(s.game().state.players[0].mana_pool, Mana::parse(color));
    }
}

/// Yavimaya makes every land a Forest, including itself and opposing lands.
#[test]
fn yavimaya_cradle_of_growth_makes_every_land_a_forest() {
    use crate::support::game::five_color_setup;
    let mut s = five_color_setup(&["Yavimaya, Cradle of Growth", "Island"]);
    let theirs = s.force_permanent_on_battlefield(1, "Island");
    let yavimaya = s.force_permanent_on_battlefield(0, "Yavimaya, Cradle of Growth");
    for land in [theirs, yavimaya] {
        assert!(s.game().characteristics(land).has_subtype("Forest"));
    }
    assert!(s.game().characteristics(theirs).has_subtype("Island"));
}

/// Murktide Regent delves five cards, but only the instant and sorcery cards
/// it exiled become counters; later an instant leaving the graveyard grows it
/// once per card.
#[test]
fn murktide_regent_counts_exiled_instants_and_sorceries_and_grows_when_they_leave() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{can_cast, counters_of, now, permanent_named, top_spell, zone_of},
        play::{cast_card, select_card, settle},
    };
    use managym::state::{
        payment::{How, Toward},
        permanent::CounterKind,
        player::ManaPayment,
        zone::ZoneType,
    };

    let names = [
        "Lightning Bolt",
        "Counterspell",
        "Divination",
        "Hill Giant",
        "Gray Ogre",
        "Giant Growth",
        "Shock",
    ];
    let mut deck = vec!["Murktide Regent"];
    deck.extend(names);
    let mut s = five_color_unfunded_setup(&deck);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "UU");
    let murktide = force_new_card_in_hand(&mut s, 0, "Murktide Regent");
    let graveyard: Vec<_> = names
        .into_iter()
        .map(|name| {
            let card = plant_in_graveyard(&mut s, 0, name);
            now(&s, card)
        })
        .collect();
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, murktide));
    cast_card(&mut s, murktide);
    for card in &graveyard {
        if s.action_space().kind != managym::agent::action::ActionSpaceKind::PayOrNot {
            break;
        }
        select_card(&mut s, *card);
    }
    let spell = top_spell(&s);
    assert_eq!(
        spell.spent.contributed(How::Exiled, Toward::Delve).count(),
        5
    );
    assert_eq!(s.game().state[spell.object].mana_value_with_x(spell.x), 7);
    settle(&mut s);
    let regent = permanent_named(&s, "Murktide Regent");
    // Bolt, Counterspell and Divination count; the two creatures do not.
    assert_eq!(counters_of(&s, regent, CounterKind::PlusOnePlusOne), 3);
    assert_eq!(s.game().characteristics(regent).pt(), (6, 6));

    for (i, card) in graveyard[5..].iter().enumerate() {
        let object = now(&s, *card);
        assert_eq!(zone_of(&s, object), Some(ZoneType::Graveyard));
        crate::support::play::move_and_settle(&mut s, object, ZoneType::Exile);
        assert_eq!(
            counters_of(&s, regent, CounterKind::PlusOnePlusOne),
            3 + (i as i32 + 1)
        );
    }
}

/// CR 707.10: a copy of a delved Murktide Regent spell paid no delve cost, so
/// it enters without counters while the original keeps its own.
#[test]
fn murktide_regent_spell_copy_has_no_delve_counters() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{counters_of, now},
        play::{cast_card, copy_creature_spell, select_card, settle},
    };
    use managym::state::{permanent::CounterKind, player::ManaPayment};

    let mut s = five_color_unfunded_setup(&[
        "Murktide Regent",
        "Choreographed Sparks",
        "Lightning Bolt",
        "Shock",
        "Hill Giant",
        "Gray Ogre",
        "Bear Cub",
        "Serra Angel",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "UU");
    let murktide = force_new_card_in_hand(&mut s, 0, "Murktide Regent");
    force_new_card_in_hand(&mut s, 0, "Choreographed Sparks");
    let graveyard: Vec<_> = [
        "Lightning Bolt",
        "Shock",
        "Hill Giant",
        "Gray Ogre",
        "Bear Cub",
        "Serra Angel",
    ]
    .into_iter()
    .map(|name| {
        let card = plant_in_graveyard(&mut s, 0, name);
        now(&s, card)
    })
    .collect();
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, murktide);
    for card in &graveyard {
        if s.action_space().kind != managym::agent::action::ActionSpaceKind::PayOrNot {
            break;
        }
        select_card(&mut s, *card);
    }
    let spell = crate::support::inspect::top_spell(&s).object;
    s.set_player_mana_pool(0, "RRRRUUUUUU");
    copy_creature_spell(&mut s, spell);
    settle(&mut s);
    let mut counts: Vec<_> = s
        .battlefield_permanents_named(0, "Murktide Regent")
        .into_iter()
        .map(|p| counters_of(&s, p, CounterKind::PlusOnePlusOne))
        .collect();
    counts.sort();
    assert_eq!(counts, [0, 2]);
}

/// Timeless Dragon plainscycles for a Plains without drawing, and
/// eternalizes from the graveyard into a 4/4 black Zombie Dragon token with no
/// mana cost.
#[test]
fn timeless_dragon_plainscycles_and_eternalizes() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{card_of, hand, now, zone_of},
        play::{activate_card, choose, pass_until, pay_rest, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::zone::ZoneType,
    };

    let mut s = five_color_setup(&["Timeless Dragon", "Plains", "Hill Giant"]);
    let dragon = force_new_card_in_hand(&mut s, 0, "Timeless Dragon");
    s.set_player_mana_pool(0, "2");
    let hand_before = hand(&s, 0).len();
    activate_card(&mut s, dragon, 0);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, dragon)), Some(ZoneType::Graveyard));
    assert_eq!(
        hand(&s, 0).len(),
        hand_before,
        "dragon out, Plains in, no draw"
    );
    assert!(hand(&s, 0)
        .iter()
        .any(|c| s.game().state[*c].name == "Plains"));

    let mut s = five_color_setup(&["Timeless Dragon"]);
    let card = plant_in_graveyard(&mut s, 0, "Timeless Dragon");
    s.set_player_mana_pool(0, "2WW");
    activate_card(&mut s, card, 1);
    pay_rest(&mut s);
    assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Exile));
    settle(&mut s);
    let copies = s.battlefield_permanents_named(0, "Timeless Dragon");
    assert_eq!(copies.len(), 1);
    let copy = &s.game().state[card_of(&s, copies[0])];
    assert_eq!(
        copy.colors(),
        [managym::state::mana::Color::Black].into_iter().collect()
    );
    assert!(copy.has_subtype("Zombie") && copy.has_subtype("Dragon"));
    assert!(copy.mana_cost.is_none());
    assert_eq!(s.game().characteristics(copies[0]).pt(), (4, 4));
}

/// Priest of Fell Rites reanimates by sacrificing itself (it cannot target
/// itself), and unearths from the graveyard with haste, to be exiled at end
/// of turn.
#[test]
fn priest_of_fell_rites_reanimates_and_unearths() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard},
        play::{activate, activate_card, pay_rest, settle},
    };
    use managym::state::{card::Keyword, game_object::Target};

    let mut s = five_color_setup(&["Priest of Fell Rites", "Hill Giant"]);
    let priest = s.force_permanent_on_battlefield(0, "Priest of Fell Rites");
    clear_summoning_sickness(&mut s, priest);
    let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
    let life = s.life(0);
    activate(&mut s, priest, 0);
    assert!(s.choose_target(Target::GraveyardCard(giant)));
    settle(&mut s);
    assert_eq!(s.life(0), life - 3);
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
    assert!(s
        .battlefield_permanents_named(0, "Priest of Fell Rites")
        .is_empty());

    let card = plant_in_graveyard(&mut s, 0, "Priest of Fell Rites");
    s.set_player_mana_pool(0, "3WB");
    activate_card(&mut s, card, 1);
    pay_rest(&mut s);
    settle(&mut s);
    let [back] = s.battlefield_permanents_named(0, "Priest of Fell Rites")[..] else {
        panic!("unearthed");
    };
    assert!(s.game().characteristics(back).keywords.has(Keyword::Haste));
}

/// Unearth is an activated ability, not a cast (ruling 2021-06-18): the card
/// never reaches the stack, and a creature it returns is exiled instead of
/// going to the graveyard.
#[test]
fn priest_of_fell_rites_unearth_is_not_a_cast_and_exiles_if_it_would_die() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{now, top_activation, zone_of},
        play::{activate_card, bolt, pay_rest, settle},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Priest of Fell Rites", "Lightning Bolt"]);
    let card = plant_in_graveyard(&mut s, 0, "Priest of Fell Rites");
    s.set_player_mana_pool(0, "3WB");
    activate_card(&mut s, card, 1);
    pay_rest(&mut s);
    let _ = top_activation(&s);
    assert!(
        s.game()
            .state
            .stack_objects
            .iter()
            .all(|object| object.ability_kind().is_some()),
        "only the unearth ability is on the stack, no spell"
    );
    assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Graveyard));
    settle(&mut s);
    let [priest] = s.battlefield_permanents_named(0, "Priest of Fell Rites")[..] else {
        panic!("unearthed");
    };
    bolt(&mut s, priest);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Priest of Fell Rites")
        .is_empty());
    assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Exile));
}

/// Eternalize is activatable right after a main-phase death (ruling
/// 2021-06-18): the owner has priority before anyone can exile the card.
#[test]
fn timeless_dragon_eternalizes_with_priority_after_a_main_phase_death() {
    use crate::support::{
        game::five_color_setup,
        inspect::{now, zone_of},
        play::{activate_card, pay_rest, settle},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};

    let mut s = five_color_setup(&["Timeless Dragon"]);
    s.advance_to_active_step(0, StepKind::Main);
    let dragon = s.force_permanent_on_battlefield(0, "Timeless Dragon");
    let card_object = crate::support::inspect::card_of(&s, dragon);
    crate::support::play::move_and_settle(&mut s, card_object, ZoneType::Graveyard);
    assert_eq!(zone_of(&s, now(&s, card_object)), Some(ZoneType::Graveyard));
    s.set_player_mana_pool(0, "2WW");
    activate_card(&mut s, card_object, 1);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Timeless Dragon").len(),
        1
    );
}

mod master_of_death {
    //! Surveil 2 on entering; recurs from the graveyard at its owner's upkeep
    //! for 1 life.
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{now, zone_of},
        play::{pass_until, pay_or_decline, settle},
    };
    use managym::state::zone::ZoneType;

    fn upkeep_with_master_in_graveyard(
        pay: bool,
    ) -> (
        crate::support::game::Scenario,
        managym::state::game_object::ObjectId,
    ) {
        let mut s = five_color_setup(&["Master of Death"]);
        let master = plant_in_graveyard(&mut s, 0, "Master of Death");
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Upkeep);
        pass_until(&mut s, managym::agent::action::ActionSpaceKind::PayOrNot);
        pay_or_decline(&mut s, pay);
        settle(&mut s);
        (s, master)
    }

    #[test]
    fn pays_one_life_at_upkeep_to_return_to_hand() {
        let (s, master) = upkeep_with_master_in_graveyard(true);
        assert_eq!(zone_of(&s, now(&s, master)), Some(ZoneType::Hand));
        s.assert_life(0, 19);
    }

    #[test]
    fn declining_keeps_it_in_the_graveyard() {
        let (s, master) = upkeep_with_master_in_graveyard(false);
        assert_eq!(zone_of(&s, now(&s, master)), Some(ZoneType::Graveyard));
        s.assert_life(0, 20);
    }
}

mod asmoranomardicadaistinaculdacar {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{activate, cast, castable_with_pool, enter_and_settle, select_card, settle},
    };
    use managym::state::game_object::Target;

    const ASMO: &str = "Asmoranomardicadaistinaculdacar";

    /// No mana cost makes it uncastable until a card has been discarded this
    /// turn; then {B/R} (either color) casts it.
    #[test]
    fn casts_for_one_black_or_red_only_after_a_discard_this_turn() {
        let mut s = five_color_setup(&[ASMO, "Faithless Looting", "Gray Ogre"]);
        let asmo = force_new_card_in_hand(&mut s, 0, ASMO);
        for pool in ["R", "B", "BBBBBBBB"] {
            assert!(
                !castable_with_pool(&mut s, pool, asmo),
                "no discard yet: {pool}"
            );
        }
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Faithless Looting");
        settle(&mut s);
        let asmo = force_new_card_in_hand(&mut s, 0, ASMO);
        assert!(
            !castable_with_pool(&mut s, "G", asmo),
            "green cannot pay {{B/R}}"
        );
        assert!(castable_with_pool(&mut s, "B", asmo));
        assert!(castable_with_pool(&mut s, "R", asmo));
    }

    #[test]
    fn sacrificing_two_foods_makes_the_target_creature_hit_itself_for_six() {
        let mut s = five_color_setup(&[ASMO, "Unlucky Cabbage Merchant", "Gray Ogre"]);
        let asmo = s.force_permanent_on_battlefield(0, ASMO);
        crate::support::game::clear_summoning_sickness(&mut s, asmo);
        enter_and_settle(&mut s, "Unlucky Cabbage Merchant");
        enter_and_settle(&mut s, "Unlucky Cabbage Merchant");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 2);
        activate(&mut s, asmo, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        for food in s.battlefield_permanents_named(0, "Food Token") {
            let card = s.game().state.permanents[food].as_ref().unwrap().object;
            select_card(&mut s, card);
        }
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    }
    /// The target creature is the damage source, so its lifelink applies to the
    /// damage it deals itself (CR 120.3f).
    #[test]
    fn the_targeted_creature_is_the_source_so_its_lifelink_applies() {
        let mut s = five_color_setup(&[ASMO, "Unlucky Cabbage Merchant", "Vampire Nighthawk"]);
        let asmo = s.force_permanent_on_battlefield(0, ASMO);
        crate::support::game::clear_summoning_sickness(&mut s, asmo);
        enter_and_settle(&mut s, "Unlucky Cabbage Merchant");
        enter_and_settle(&mut s, "Unlucky Cabbage Merchant");
        let nighthawk = s.force_permanent_on_battlefield(1, "Vampire Nighthawk");
        activate(&mut s, asmo, 0);
        assert!(s.choose_target(Target::Permanent(nighthawk)));
        for food in s.battlefield_permanents_named(0, "Food Token") {
            let card = s.game().state.permanents[food].as_ref().unwrap().object;
            select_card(&mut s, card);
        }
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(1, "Vampire Nighthawk")
            .is_empty());
        s.assert_life(1, 20 + 6);
    }
}

#[test]
fn the_underworld_cookbook_makes_food_by_discarding_and_returns_any_creature_card() {
    use crate::support::game::{five_color_unfunded_setup, move_to_hand, plant_in_graveyard};
    use crate::support::inspect::zone_of;
    use crate::support::play::{activate, select_card, settle, spend_colorless};
    use managym::state::zone::ZoneType;

    let mut s = five_color_unfunded_setup(&["The Underworld Cookbook", "Gray Ogre"]);
    let book = s.force_permanent_on_battlefield(0, "The Underworld Cookbook");
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    s.allow_priority_floats();
    activate(&mut s, book, 0);
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);

    let mut s = five_color_unfunded_setup(&["The Underworld Cookbook", "Gray Ogre"]);
    let book = s.force_permanent_on_battlefield(0, "The Underworld Cookbook");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.set_player_mana_pool(0, "4");
    s.allow_priority_floats();
    activate(&mut s, book, 1);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
}

#[test]
fn thought_monitor_costs_one_less_per_artifact_and_draws_two() {
    use crate::support::game::{five_color_unfunded_setup, move_to_hand};
    use crate::support::play::{castable_with_pool, settle};
    use managym::state::zone::ZoneType;

    let mut s = five_color_unfunded_setup(&["Thought Monitor", "Voltaic Key"]);
    s.allow_priority_floats();
    let monitor = move_to_hand(&mut s, "Thought Monitor");
    assert!(castable_with_pool(&mut s, "6U", monitor));
    assert!(!castable_with_pool(&mut s, "5U", monitor));
    s.force_permanent_on_battlefield(0, "Voltaic Key");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(castable_with_pool(&mut s, "5U", monitor));
    let hand = s.zone_size(0, ZoneType::Hand);
    crate::support::play::cast_card(&mut s, monitor);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand - 1 + 2);
}

mod sanctum_weaver {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, ready},
        play::{cast_card, castable, settle},
    };
    use managym::state::player::ManaPayment;

    /// It adds one mana of a single color for each enchantment you control,
    /// itself included: three enchantments pay {2}{R}, one does not.
    #[test]
    fn adds_a_mana_for_each_enchantment_you_control() {
        let mut s = five_color_unfunded_setup(&[
            "Sanctum Weaver",
            "Seal of Fire",
            "Tortured Existence",
            "Gray Ogre",
        ]);
        let weaver = s.force_permanent_on_battlefield(0, "Sanctum Weaver");
        ready(&mut s, "Sanctum Weaver");
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        assert!(!castable(&mut s, ogre));
        s.force_permanent_on_battlefield(0, "Seal of Fire");
        s.force_permanent_on_battlefield(0, "Tortured Existence");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(castable(&mut s, ogre));
        cast_card(&mut s, ogre);
        // Only the Ogre spell is on the stack: the mana ability never used it.
        assert_eq!(s.game().state.stack_objects.len(), 1);
        settle(&mut s);
        assert!(crate::support::inspect::tapped(&s, weaver));
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }
}

const CHATTERFANG: &str = "Chatterfang, Squirrel General";

/// CR 614.1a: Chatterfang adds one Squirrel per token created, so a three-token
/// creation yields three more (XMage `ChatterfangSquirrelGeneral`).
#[test]
fn chatterfang_adds_a_squirrel_for_each_token_created() {
    use crate::support::play::{choose_mode, settle};
    let mut s = five_color_setup(&[CHATTERFANG, "Aerith Rescue Mission"]);
    s.force_permanent_on_battlefield(0, CHATTERFANG);
    crate::support::play::cast(&mut s, "Aerith Rescue Mission");
    choose_mode(&mut s, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Hero Token").len(), 3);
    let squirrels = s.battlefield_permanents_named(0, "Squirrel Token");
    assert_eq!(squirrels.len(), 3);
    assert_eq!(s.game().characteristics(squirrels[0]).pt(), (1, 1));
}

/// Chatterfang ruling: the tokens only need to be created under your control,
/// and only yours; an opponent's creation adds nothing.
#[test]
fn chatterfang_ignores_the_opponents_token_creation() {
    use crate::support::play::{choose_mode, settle};
    let mut s = five_color_setup(&[CHATTERFANG, "Aerith Rescue Mission"]);
    s.force_permanent_on_battlefield(0, CHATTERFANG);
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "20WWWWUUUUBBBBRRRRGGGG");
    let spell = force_new_card_in_hand(&mut s, 1, "Aerith Rescue Mission");
    cast_card(&mut s, spell);
    choose_mode(&mut s, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Hero Token").len(), 3);
    assert!(s
        .battlefield_permanents_named(0, "Squirrel Token")
        .is_empty());
    assert!(s
        .battlefield_permanents_named(1, "Squirrel Token")
        .is_empty());
}

/// CR 616.1, 614.1a: Chatterfang adds a Squirrel for each token in the event it
/// replaces, so its place in the order against Quina's extra Frog matters. One Clue:
/// Chatterfang first leaves Clue + Squirrel, then Quina adds a Frog (3 tokens);
/// Quina first leaves Clue + Frog, then Chatterfang adds two Squirrels (4 tokens).
/// Doubling Season doubles the Squirrel instruction too, so either order makes 4.
#[test]
fn chatterfang_squirrels_follow_the_replacement_order_with_quina_and_doubling_season() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_replacement, settle, spend_colorless},
    };
    let tokens = |others: &[&str], pick: usize| {
        let mut s = five_color_setup(&[&[CHATTERFANG, "Bear Cub", "Deduce"], others].concat());
        s.force_permanent_on_battlefield(0, CHATTERFANG);
        for other in others {
            s.force_permanent_on_battlefield(0, other);
        }
        cast(&mut s, "Deduce");
        spend_colorless(&mut s);
        choose_replacement(&mut s, pick);
        settle(&mut s);
        let count = |name: &str| s.battlefield_permanents_named(0, name).len();
        (
            count("Clue Token"),
            count("Squirrel Token"),
            count("Frog Token"),
        )
    };
    let mut quina: Vec<_> = (0..2)
        .map(|pick| tokens(&["Quina, Qu Gourmet"], pick))
        .collect();
    quina.sort_by_key(|(clues, squirrels, frogs)| clues + squirrels + frogs);
    assert_eq!(quina, [(1, 1, 1), (1, 2, 1)]);
    for pick in 0..2 {
        assert_eq!(tokens(&["Doubling Season"], pick), (2, 2, 0), "pick {pick}");
    }
}

/// `{B}, Sacrifice X Squirrels: +X/-X until end of turn`.
#[test]
fn chatterfang_sacrifices_other_squirrels_for_plus_x_minus_x() {
    use crate::support::{
        inspect::offered_cards,
        play::{activate, choose_mode, select_card, settle},
    };
    let mut s = five_color_setup(&[CHATTERFANG, "Aerith Rescue Mission"]);
    let fang = s.force_permanent_on_battlefield(0, CHATTERFANG);
    crate::support::play::cast(&mut s, "Aerith Rescue Mission");
    choose_mode(&mut s, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Squirrel Token").len(), 3);
    s.set_player_mana_pool(0, "B");
    activate(&mut s, fang, 0);
    choose_mode(&mut s, 2);
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(fang)));
    let fang_object = s.game().state.permanents[fang].as_ref().unwrap().object;
    for _ in 0..2 {
        let card = offered_cards(&s)
            .into_iter()
            .find(|card| *card != fang_object)
            .unwrap();
        select_card(&mut s, card);
    }
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Squirrel Token").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, CHATTERFANG).len(), 1);
    assert_eq!(s.game().characteristics(fang).pt(), (5, 1));
    assert_eq!(s.battlefield_permanents_named(0, "Squirrel Token").len(), 1);
}

/// CR 107.1c: announcing X = 0 sacrifices nothing and gives +0/-0.
#[test]
fn chatterfang_sacrificing_zero_squirrels_is_plus_zero_minus_zero() {
    use crate::support::play::{activate, choose_mode, settle};
    let mut s = five_color_setup(&[CHATTERFANG]);
    let fang = s.force_permanent_on_battlefield(0, CHATTERFANG);
    s.set_player_mana_pool(0, "B");
    activate(&mut s, fang, 0);
    choose_mode(&mut s, 0);
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(fang)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, CHATTERFANG).len(), 1);
    assert_eq!(s.game().characteristics(fang).pt(), (3, 3));
}

/// Chatterfang's Squirrels are plain 1/1s: they have none of the abilities the other tokens
/// were created with, and the replacement applies to Treasure tokens as well.
#[test]
fn chatterfang_squirrels_copy_no_abilities_and_accompany_treasure_tokens() {
    use crate::support::{
        inspect::card_of,
        play::{cast, settle},
    };
    let mut s = five_color_setup(&[CHATTERFANG, "Strike It Rich"]);
    s.force_permanent_on_battlefield(0, CHATTERFANG);
    cast(&mut s, "Strike It Rich");
    spend_colorless(&mut s);
    settle(&mut s);
    let treasures = s.battlefield_permanents_named(0, "Treasure Token");
    let squirrels = s.battlefield_permanents_named(0, "Squirrel Token");
    assert_eq!((treasures.len(), squirrels.len()), (1, 1));
    let treasure = &s.game().state[card_of(&s, treasures[0])];
    assert!(!treasure.mana_abilities.is_empty() || !treasure.activated_abilities.is_empty());
    let squirrel = &s.game().state[card_of(&s, squirrels[0])];
    assert!(squirrel.mana_abilities.is_empty());
    assert!(squirrel.activated_abilities.is_empty());
    assert!(squirrel.abilities.is_empty());
    assert_eq!(s.game().characteristics(squirrels[0]).pt(), (1, 1));
}

/// CR 702.14c: Forestwalk makes Chatterfang unblockable while the defender controls a Forest.
#[test]
fn chatterfang_forestwalk_is_unblockable_only_against_a_forest() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with, pass_until},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
    };
    for (land, unblockable) in [("Forest", true), ("Mountain", false)] {
        let mut s = five_color_setup(&[CHATTERFANG, "Bear Cub", "Forest", "Mountain"]);
        let fang = s.force_permanent_on_battlefield(0, CHATTERFANG);
        clear_summoning_sickness(&mut s, fang);
        let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
        clear_summoning_sickness(&mut s, cub);
        s.force_permanent_on_battlefield(1, land);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, fang);
        s.advance_to_active_step(0, StepKind::DeclareBlockers);
        let offered = s.action_space().kind == ActionSpaceKind::DeclareBlocker
            && s.action_space().actions.iter().any(|a| {
                matches!(
                    a,
                    Action::DeclareBlocker {
                        attacker: Some(_),
                        ..
                    }
                )
            });
        assert_eq!(!offered, unblockable, "defender land {land}");
    }
}

/// Monoskelion enters with a +1/+1 counter and pings by removing it.
#[test]
fn monoskelion_enters_with_a_counter_and_removes_it_to_ping() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::{counters_of, permanent_named},
        play::{activate, enter_and_settle, settle, target_opponent},
    };
    use managym::state::permanent::CounterKind;
    let mut s = crate::support::game::five_color_setup(&["Monoskelion"]);
    enter_and_settle(&mut s, "Monoskelion");
    let m = permanent_named(&s, "Monoskelion");
    assert_eq!(counters_of(&s, m, CounterKind::PlusOnePlusOne), 1);
    clear_summoning_sickness(&mut s, m);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, m, 0);
    target_opponent(&mut s);
    settle(&mut s);
    assert_eq!(counters_of(&s, m, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(s.life(1), 19);
}

mod tourach_dread_cantor {
    use crate::support::{
        game::{clear_hand, five_color_setup, force_new_card_in_hand, Scenario},
        inspect::{counters_of, permanent_named},
        play::{cast, cast_card, choose, pass_until, pay_rest, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{
            game_object::{PlayerId, Target},
            permanent::CounterKind,
            zone::ZoneType,
        },
    };

    fn opponent_with_hand(s: &mut Scenario, n: usize) {
        clear_hand(s, 1);
        for _ in 0..n {
            force_new_card_in_hand(s, 1, "Gray Ogre");
        }
    }

    /// Kicker `{B}{B}`: the kicked ETB makes the opponent discard two at
    /// random, and each discard puts a +1/+1 counter on Tourach.
    #[test]
    fn kicked_entry_discards_two_and_grows() {
        let mut s = five_color_setup(&["Tourach, Dread Cantor", "Gray Ogre"]);
        opponent_with_hand(&mut s, 3);
        s.set_player_mana_pool(0, "BBBB");
        let card = force_new_card_in_hand(&mut s, 0, "Tourach, Dread Cantor");
        cast_card(&mut s, card);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        pay_rest(&mut s);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        s.assert_zone_size(1, ZoneType::Hand, 1);
        s.assert_zone_size(1, ZoneType::Graveyard, 2);
        let t = permanent_named(&s, "Tourach, Dread Cantor");
        assert_eq!(counters_of(&s, t, CounterKind::PlusOnePlusOne), 2);
    }

    /// Unkicked entry discards nothing.
    #[test]
    fn unkicked_entry_discards_nothing() {
        let mut s = five_color_setup(&["Tourach, Dread Cantor", "Gray Ogre"]);
        opponent_with_hand(&mut s, 3);
        cast(&mut s, "Tourach, Dread Cantor");
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        pay_rest(&mut s);
        settle(&mut s);
        s.assert_zone_size(1, ZoneType::Hand, 3);
        let t = permanent_named(&s, "Tourach, Dread Cantor");
        assert_eq!(counters_of(&s, t, CounterKind::PlusOnePlusOne), 0);
    }

    /// Ruling 5edd745b: triggers go on the stack in turn order, so on your
    /// turn an opponent's madness trigger resolves before Tourach's counter.
    #[test]
    fn a_madness_trigger_resolves_before_tourach_on_your_turn() {
        use crate::support::{inspect::offer_labels, play::resolve_top};
        let mut s = five_color_setup(&["Tourach, Dread Cantor", "Hymn to Tourach", "Fiery Temper"]);
        let t = s.force_permanent_on_battlefield(0, "Tourach, Dread Cantor");
        clear_hand(&mut s, 1);
        force_new_card_in_hand(&mut s, 1, "Fiery Temper");
        s.set_player_mana_pool(0, "1BB");
        cast(&mut s, "Hymn to Tourach");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        resolve_top(&mut s);
        assert_eq!(s.game().state.stack_objects.len(), 2);
        resolve_top(&mut s);
        assert_eq!(counters_of(&s, t, CounterKind::PlusOnePlusOne), 0);
        assert!(offer_labels(&s)
            .iter()
            .any(|l| l.contains("Cast Fiery Temper with madness")));
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(counters_of(&s, t, CounterKind::PlusOnePlusOne), 1);
    }

    /// Only the opponent's discards count: Hymn to Tourach on yourself adds nothing.
    #[test]
    fn own_discard_adds_nothing() {
        let mut s = five_color_setup(&["Tourach, Dread Cantor", "Hymn to Tourach", "Gray Ogre"]);
        let t = s.force_permanent_on_battlefield(0, "Tourach, Dread Cantor");
        for _ in 0..2 {
            force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        }
        cast(&mut s, "Hymn to Tourach");
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(&mut s);
        assert_eq!(counters_of(&s, t, CounterKind::PlusOnePlusOne), 0);
    }
}

#[test]
fn primeval_bounty_sees_grist_as_a_creature_only_on_the_stack() {
    use crate::support::{inspect::permanent_of, play::play_and_settle};
    let mut s = five_color_setup(&[GRIST, "Primeval Bounty"]);
    s.force_permanent_on_battlefield(0, "Primeval Bounty");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    let grist = play_and_settle(&mut s, GRIST);
    assert_eq!(s.battlefield_permanents_named(0, "Beast Token").len(), 1);
    assert!(!s
        .game()
        .characteristics(permanent_of(&s, grist).unwrap())
        .is_creature());
}

#[test]
fn chatterfang_counts_the_tokens_created_by_manufactor_if_applied_second() {
    use crate::support::play::{cast, choose_replacement, resolve_top, settle};
    let mut counts = [0, 1].map(|pick| {
        let mut s = five_color_setup(&[CHATTERFANG, "Academy Manufactor", "Thraben Inspector"]);
        s.force_permanent_on_battlefield(0, CHATTERFANG);
        s.force_permanent_on_battlefield(0, "Academy Manufactor");
        cast(&mut s, "Thraben Inspector");
        resolve_top(&mut s);
        resolve_top(&mut s);
        choose_replacement(&mut s, pick);
        settle(&mut s);
        for token in ["Clue Token", "Food Token", "Treasure Token"] {
            assert_eq!(s.battlefield_permanents_named(0, token).len(), 1);
        }
        s.battlefield_permanents_named(0, "Squirrel Token").len()
    });
    counts.sort();
    assert_eq!(counts, [1, 3]);
}

fn faithless_salvaging_discard(s: &mut crate::support::game::Scenario) {
    use managym::agent::action::{Action, ActionSpaceKind};
    if s.action_space().kind != ActionSpaceKind::Priority {
        crate::support::play::choose(s, |a| {
            matches!(a, Action::SelectCard { .. } | Action::ChooseMode { .. })
        });
    }
}

/// [2021-06-18] Cast from hand it is exiled as it resolves, then rebounds at the
/// next upkeep and goes to the graveyard.
#[test]
fn faithless_salvaging_rebounds_once_then_goes_to_the_graveyard() {
    use crate::support::{
        game::five_color_setup,
        inspect::zone_of,
        play::{cast, choose, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::zone::ZoneType,
    };
    let mut s = five_color_setup(&["Faithless Salvaging", "Forest"]);
    let spell = cast(&mut s, "Faithless Salvaging");
    faithless_salvaging_discard(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Exile));
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Exile));
    s.advance_to_active_step(0, StepKind::Upkeep);
    for _ in 0..4 {
        if s.action_space().kind != ActionSpaceKind::Priority {
            break;
        }
        s.pass_priority();
    }
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    faithless_salvaging_discard(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Graveyard));
}

/// [2021-06-18] With no card to discard, the spell still draws a card.
#[test]
fn faithless_salvaging_draws_even_with_an_empty_hand() {
    use crate::support::{
        game::{clear_hand, five_color_setup, move_to_hand},
        play::{cast_card, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Faithless Salvaging"]);
    clear_hand(&mut s, 0);
    let spell = move_to_hand(&mut s, "Faithless Salvaging");
    cast_card(&mut s, spell);
    let library = s.zone_size(0, ZoneType::Library);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Library), library - 1);
    assert_eq!(s.zone_size(0, ZoneType::Hand), 1);
}

/// [2021-06-18] Casting the card from exile with rebound is optional; declining
/// leaves it exiled for good.
#[test]
fn faithless_salvaging_rebound_can_be_declined() {
    use crate::support::{
        game::five_color_setup,
        inspect::zone_of,
        play::{cast, choose, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::zone::ZoneType,
    };
    let mut s = five_color_setup(&["Faithless Salvaging", "Forest"]);
    let spell = cast(&mut s, "Faithless Salvaging");
    faithless_salvaging_discard(&mut s);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::Upkeep);
    for _ in 0..4 {
        if s.action_space().kind != ActionSpaceKind::Priority {
            break;
        }
        s.pass_priority();
    }
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Exile));
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Exile));
}

/// [2021-06-18] A countered spell never resolves, so it does not rebound.
#[test]
fn a_countered_faithless_salvaging_does_not_rebound() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{now, zone_of},
        play::{cast_card, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Faithless Salvaging", "Counterspell"]);
    let spell = force_new_card_in_hand(&mut s, 0, "Faithless Salvaging");
    s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
    cast_card(&mut s, spell);
    s.pass_priority();
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(now(&s, spell))));
    s.advance_until(
        |s| zone_of(s, spell) == Some(ZoneType::Graveyard),
        "Counterspell countered Faithless Salvaging".into(),
    );
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Graveyard));
}

#[test]
fn timeless_witness_returns_a_card_to_hand() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::zone_of,
        play::{enter_until_target, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Timeless Witness", "Gray Ogre"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    enter_until_target(&mut s, "Timeless Witness");
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
}

#[test]
fn timeless_witness_eternalizes_from_the_graveyard_into_a_four_four_zombie() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{permanent_named, zone_of},
        play::{activate_card, settle},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Timeless Witness", "Gray Ogre"]);
    let witness = plant_in_graveyard(&mut s, 0, "Timeless Witness");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.set_player_mana_pool(0, "5GG");
    activate_card(&mut s, witness, 0);
    settle(&mut s);
    let token = permanent_named(&s, "Timeless Witness");
    let stats = s.game().characteristics(token);
    assert_eq!((stats.power, stats.toughness), (4, 4));
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 0);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
}

mod obsidian_charmaw {
    use crate::support::{
        game::{five_color_unfunded_setup, force_lands, force_new_card_in_hand},
        inspect::{
            card_of, keywords, library_card, offered_targets, permanent_named, top_spell, zone_of,
        },
        play::{
            cast_card, castable, castable_with_pool, move_and_settle, pay_rest, resolve_top,
            settle, tap,
        },
    };
    use managym::state::{card::Keyword, game_object::Target, player::ManaPayment, zone::ZoneType};

    const DRAGON: &str = "Obsidian Charmaw";
    const POOL: &str = "Reflecting Pool";

    #[test]
    fn counts_only_opposing_lands_including_tapped_sources_and_pools() {
        let mut s = five_color_unfunded_setup(&[
            DRAGON,
            POOL,
            "Wastes",
            "Battlefield Forge",
            "Sol Ring",
            "Blood Moon",
        ]);
        let dragon = force_new_card_in_hand(&mut s, 0, DRAGON);
        let own = s.force_permanent_on_battlefield(0, "Wastes");
        tap(&mut s, own);
        s.force_permanent_on_battlefield(1, "Sol Ring");
        s.force_permanent_on_battlefield(1, "Mountain");
        force_lands(&mut s, 1, POOL, 2);
        assert!(!castable_with_pool(&mut s, "CCRR", dragon));
        assert!(castable_with_pool(&mut s, "CCCRR", dragon));
        let forge = s.force_permanent_on_battlefield(1, "Battlefield Forge");
        tap(&mut s, forge);
        assert!(castable_with_pool(&mut s, "RR", dragon));
        s.force_permanent_on_battlefield(1, "Wastes");
        assert!(!castable_with_pool(&mut s, "CR", dragon));
        s.force_permanent_on_battlefield(0, "Blood Moon");
        assert!(!castable_with_pool(&mut s, "CRR", dragon));
        assert!(castable_with_pool(&mut s, "CCRR", dragon));
    }

    #[test]
    fn counts_the_mana_ability_granted_by_saga_chapter_one() {
        let mut s = five_color_unfunded_setup(&[DRAGON, "Urza's Saga"]);
        let dragon = force_new_card_in_hand(&mut s, 0, DRAGON);
        let saga = library_card(&s, 1, "Urza's Saga");
        move_and_settle(&mut s, saga, ZoneType::Battlefield);
        assert!(castable_with_pool(&mut s, "CCRR", dragon));
        assert!(!castable_with_pool(&mut s, "CRR", dragon));
    }

    #[test]
    fn pays_discounted_price_and_destroys_only_an_opposing_nonbasic() {
        for mode in [ManaPayment::Auto, ManaPayment::Manual] {
            let mut s = five_color_unfunded_setup(&[DRAGON, POOL, "Wastes", "Arena of Glory"]);
            s.game_mut().mana_payment[0] = mode;
            s.force_permanent_on_battlefield(1, "Wastes");
            let pool = s.force_permanent_on_battlefield(1, POOL);
            let arena = s.force_permanent_on_battlefield(1, "Arena of Glory");
            let own = s.force_permanent_on_battlefield(0, "Arena of Glory");
            tap(&mut s, own);
            let land = card_of(&s, arena);
            let dragon = force_new_card_in_hand(&mut s, 0, DRAGON);
            force_lands(&mut s, 0, "Mountain", 2);
            assert!(!castable(&mut s, dragon));
            s.force_permanent_on_battlefield(0, "Plains");
            cast_card(&mut s, dragon);
            pay_rest(&mut s);
            assert_eq!(top_spell(&s).spent.total(), 3);
            resolve_top(&mut s);
            let targets = offered_targets(&s);
            assert_eq!(targets.len(), 2);
            assert!(targets.contains(&Target::Permanent(pool)));
            assert!(s.choose_target(Target::Permanent(arena)));
            settle(&mut s);
            assert_eq!(zone_of(&s, land), Some(ZoneType::Graveyard));
            assert!(keywords(&s, permanent_named(&s, DRAGON)).has(Keyword::Flying));
        }
    }
}

/// Suspend 3 (CR 702.62): Inevitable Betrayal is never cast from hand; when its
/// last time counter goes it is cast for free, and it takes a creature from the
/// targeted opponent's library under the caster's control.
#[test]
fn inevitable_betrayal_is_suspended_then_steals_a_creature_from_the_opponents_library() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::{library_card, now, permanent_of, zone_of},
        play::{select_card, settle, spend_colorless, target_opponent},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};

    let mut s = five_color_setup(&["Inevitable Betrayal", "Cloudblazer"]);
    let card = move_to_hand(&mut s, "Inevitable Betrayal");
    let creature = library_card(&s, 1, "Cloudblazer");
    s.set_player_mana_pool(0, "1UU");
    s.game_mut().scenario_refresh_priority().unwrap();
    let actions = &s.action_space().actions;
    assert!(!actions
        .iter()
        .any(|a| matches!(a, Action::CastSpell { .. })));
    let index = actions
        .iter()
        .position(|a| matches!(a, Action::Suspend { .. }))
        .expect("suspend offered");
    s.step_action(index);
    spend_colorless(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    let time = |s: &crate::support::game::Scenario| {
        s.game()
            .state
            .object_counters
            .get(&now(s, card))
            .map_or(0, |c| c.get(managym::state::permanent::CounterKind::Time))
    };
    assert_eq!(time(&s), 3);

    s.advance_until(
        |s| {
            s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. }))
        },
        "free cast never offered".into(),
    );
    let cast = s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::SelectCard { .. }))
        .unwrap();
    s.step_action(cast);
    target_opponent(&mut s);
    crate::support::play::resolve_top(&mut s);
    select_card(&mut s, creature);
    settle(&mut s);
    let taken = permanent_of(&s, creature).expect("entered the battlefield");
    let permanent = s.game().state.permanents[taken].as_ref().unwrap();
    assert_eq!(
        permanent.controller,
        managym::state::game_object::PlayerId(0)
    );
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// Oracle ruling 2021-06-18: the search for a creature is optional, so the
/// caster may decline even though the opponent's library holds one.
#[test]
fn inevitable_betrayal_may_find_no_creature_in_the_opponents_library() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::{library_card, now, permanent_of, zone_of},
        play::{select_card, settle, spend_colorless, target_opponent},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};

    let mut s = five_color_setup(&["Inevitable Betrayal", "Cloudblazer"]);
    let card = move_to_hand(&mut s, "Inevitable Betrayal");
    let creature = library_card(&s, 1, "Cloudblazer");
    s.set_player_mana_pool(0, "1UU");
    s.game_mut().scenario_refresh_priority().unwrap();
    let actions = &s.action_space().actions;
    assert!(!actions
        .iter()
        .any(|a| matches!(a, Action::CastSpell { .. })));
    let index = actions
        .iter()
        .position(|a| matches!(a, Action::Suspend { .. }))
        .expect("suspend offered");
    s.step_action(index);
    spend_colorless(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    let time = |s: &crate::support::game::Scenario| {
        s.game()
            .state
            .object_counters
            .get(&now(s, card))
            .map_or(0, |c| c.get(managym::state::permanent::CounterKind::Time))
    };
    assert_eq!(time(&s), 3);

    s.advance_until(
        |s| {
            s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. }))
        },
        "free cast never offered".into(),
    );
    let cast = s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::SelectCard { .. }))
        .unwrap();
    s.step_action(cast);
    target_opponent(&mut s);
    crate::support::play::resolve_top(&mut s);
    let decline = s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::Decline { .. }))
        .expect("finding a creature is optional");
    s.step_action(decline);
    settle(&mut s);
    assert_eq!(permanent_of(&s, creature), None, "nothing was found");
    assert_eq!(zone_of(&s, creature), Some(ZoneType::Library));
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// Break the Ice destroys a land that is snow or could produce {C} (CR 106.7),
/// tapped or not, and spares a land that produces only colored mana; overloaded
/// it destroys each such land without targeting, and Blood Moon removes the {C}.
mod break_the_ice {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{offered_targets, zone_of},
        play::{cast, cast_profile, castable, settle, tap},
    };
    use managym::state::{
        card::{SpellProfile, TextSwap},
        game_object::Target,
        zone::ZoneType,
    };

    const CARDS: &[&str] = &[
        "Break the Ice",
        "Dark Depths",
        "Wastes",
        "Eldrazi Temple",
        "Blood Moon",
    ];

    #[test]
    fn targets_snow_and_colorless_lands_including_tapped_and_spares_colored_ones() {
        let mut s = five_color_unfunded_setup(CARDS);
        let depths = s.force_permanent_on_battlefield(1, "Dark Depths");
        let wastes = s.force_permanent_on_battlefield(1, "Wastes");
        let temple = s.force_permanent_on_battlefield(1, "Eldrazi Temple");
        let mountain = s.force_permanent_on_battlefield(1, "Mountain");
        tap(&mut s, temple);
        s.set_player_mana_pool(0, "BB");
        cast(&mut s, "Break the Ice");
        let targets = offered_targets(&s);
        for land in [depths, wastes, temple] {
            assert!(targets.contains(&Target::Permanent(land)));
        }
        assert!(!targets.contains(&Target::Permanent(mountain)));
        let card = s.game().state.permanents[temple].as_ref().unwrap().object;
        assert!(s.choose_target(Target::Permanent(temple)));
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }

    #[test]
    fn overload_destroys_each_matching_land_and_spares_the_rest() {
        let mut s = five_color_unfunded_setup(CARDS);
        s.force_permanent_on_battlefield(0, "Dark Depths");
        s.force_permanent_on_battlefield(1, "Wastes");
        s.force_permanent_on_battlefield(1, "Eldrazi Temple");
        s.force_permanent_on_battlefield(1, "Mountain");
        let spell = force_new_card_in_hand(&mut s, 0, "Break the Ice");
        s.set_player_mana_pool(0, "4BB");
        cast_profile(&mut s, spell, SpellProfile::Swapped(TextSwap::Overload));
        settle(&mut s);
        for (seat, name) in [(0, "Dark Depths"), (1, "Wastes"), (1, "Eldrazi Temple")] {
            assert!(
                s.battlefield_permanents_named(seat, name).is_empty(),
                "{name}"
            );
        }
        assert_eq!(s.battlefield_permanents_named(1, "Mountain").len(), 1);
    }

    #[test]
    fn reflecting_pool_cycles_follow_only_their_controllers_current_lands() {
        use crate::support::{game::move_card, inspect::card_of, play::cast_card};

        let mut s = five_color_unfunded_setup(&[
            "Break the Ice",
            "Reflecting Pool",
            "Wastes",
            "Dark Depths",
        ]);
        s.force_permanent_on_battlefield(0, "Reflecting Pool");
        s.force_permanent_on_battlefield(0, "Reflecting Pool");
        let first = s.force_permanent_on_battlefield(1, "Reflecting Pool");
        let second = s.force_permanent_on_battlefield(1, "Reflecting Pool");
        tap(&mut s, second);
        let spell = force_new_card_in_hand(&mut s, 0, "Break the Ice");
        s.set_player_mana_pool(0, "BB");
        assert!(!castable(&mut s, spell));

        let outlet = s.force_permanent_on_battlefield(1, "Wastes");
        let snow = s.force_permanent_on_battlefield(1, "Dark Depths");
        cast_card(&mut s, spell);
        assert_eq!(
            offered_targets(&s),
            [first, second, outlet, snow].map(Target::Permanent)
        );
        assert!(s.choose_target(Target::Permanent(first)));

        // CR 608.2b checks the chosen Pool again after the sole outlet leaves.
        let wastes = card_of(&s, outlet);
        move_card(&mut s, wastes, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(1, "Reflecting Pool").len(),
            2
        );
    }

    /// Reflecting Pool reads what other lands could produce (CR 106.7) and is
    /// itself read by Break the Ice on the same board, so the predicate must
    /// resolve on the completed layer board without re-entering it.
    #[test]
    fn reflecting_pool_is_destroyed_only_when_a_land_it_reflects_makes_colorless() {
        let mut s = five_color_unfunded_setup(&["Break the Ice", "Reflecting Pool", "Wastes"]);
        s.force_permanent_on_battlefield(1, "Reflecting Pool");
        s.force_permanent_on_battlefield(1, "Wastes");
        let spell = force_new_card_in_hand(&mut s, 0, "Break the Ice");
        s.set_player_mana_pool(0, "4BB");
        cast_profile(&mut s, spell, SpellProfile::Swapped(TextSwap::Overload));
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(1, "Reflecting Pool")
            .is_empty());
        assert!(s.battlefield_permanents_named(1, "Wastes").is_empty());
    }

    #[test]
    fn reflecting_pool_over_colored_lands_is_spared() {
        let mut s = five_color_unfunded_setup(&["Break the Ice", "Reflecting Pool"]);
        s.force_permanent_on_battlefield(1, "Reflecting Pool");
        s.force_permanent_on_battlefield(1, "Mountain");
        let spell = force_new_card_in_hand(&mut s, 0, "Break the Ice");
        s.set_player_mana_pool(0, "4BB");
        cast_profile(&mut s, spell, SpellProfile::Swapped(TextSwap::Overload));
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(1, "Reflecting Pool").len(),
            1
        );
    }

    #[test]
    fn blood_moon_removes_the_colorless_ability_so_the_land_is_no_longer_a_target() {
        let mut s = five_color_unfunded_setup(CARDS);
        let temple = s.force_permanent_on_battlefield(1, "Eldrazi Temple");
        let spell = force_new_card_in_hand(&mut s, 0, "Break the Ice");
        s.set_player_mana_pool(0, "BB");
        assert!(castable(&mut s, spell));
        s.force_permanent_on_battlefield(1, "Blood Moon");
        assert!(
            !castable(&mut s, spell),
            "{temple:?} is a Mountain with no {{C}} ability"
        );
    }
}
