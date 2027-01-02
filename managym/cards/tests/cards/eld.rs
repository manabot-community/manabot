//! Tests for cards filed in `src/eld.rs`, in card order.

use crate::support::game::planeswalker_with_loyalty;
use crate::support::inspect::permanent;
use crate::support::inspect::permanent_of;
use crate::support::{
    game::{
        five_color_setup, five_color_unfunded_setup, force_new_card_in_hand, move_to_hand, Scenario,
    },
    inspect::{can_cast, counters_of, has_action, library_card, permanent_named, zone_of},
    play::{
        activate, activate_first, cast, cast_card, castable, choose, choose_mode, pass_until,
        play_and_settle, select_card, settle,
    },
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::StepKind,
    state::{
        ability::{Effect, ObjectSelector, PlayerSelector},
        effect::{EffectDuration, Modification},
        game_object::{ObjectId, PlayerId, Target},
        mana::Mana,
        permanent::CounterKind,
        predicate::CardPredicate,
        zone::ZoneType,
    },
};

#[test]
fn giant_killer_uses_its_creature_face_in_the_graveyard_and_as_a_creature_spell() {
    use crate::support::{
        game::{move_card, pin_top, response_priority_setup},
        inspect::{now, top_spell},
        play::cast_profile,
    };
    use managym::state::{card::SpellProfile, mana::Color};

    let bird = "Most Decrepit Old Bird";
    let mut s = response_priority_setup(&["Giant Killer", bird, "Think Twice"]);
    s.set_player_mana_pool(0, "1U");
    let milled = pin_top(
        &mut s,
        &["Giant Killer", "Think Twice", "Island", "Mountain"],
    );
    let bird = move_to_hand(&mut s, bird);
    cast_profile(&mut s, bird, SpellProfile::Adventure);
    settle(&mut s);
    assert_eq!(zone_of(&s, milled[1]), Some(ZoneType::Hand));
    let assert_creature = |s: &Scenario, zone| {
        assert_eq!(zone_of(s, milled[0]), Some(zone));
        let shown = &s.game().state[now(s, milled[0])];
        assert_eq!(shown.name, "Giant Killer");
        assert!(shown.types.is_creature());
        assert_eq!(shown.colors(), [Color::White].into_iter().collect());
        assert_eq!(shown.mana_value_with_x(0), 1);
    };
    assert_creature(&s, ZoneType::Graveyard);
    let in_hand = move_card(&mut s, milled[0], ZoneType::Hand);
    assert_creature(&s, ZoneType::Hand);
    s.set_player_mana_pool(0, "W");
    cast_profile(&mut s, in_hand, SpellProfile::Front);
    assert_eq!(top_spell(&s).profile, SpellProfile::Front);
    assert_creature(&s, ZoneType::Stack);
    settle(&mut s);
    assert_creature(&s, ZoneType::Battlefield);
}

#[test]
fn fetch_lands_have_distinct_entry_and_life_rules() {
    use managym::flow::event::GameEvent;

    for (name, forests, tapped, life) in [
        ("Fabled Passage", 2, true, 20),
        ("Fabled Passage", 3, false, 20),
        ("Prismatic Vista", 0, false, 19),
    ] {
        let mut s = five_color_setup(&[name]);
        for _ in 0..forests {
            s.force_permanent_on_battlefield(0, "Forest");
        }
        play_and_settle(&mut s, name);
        let source = permanent_named(&s, name);
        activate_first(&mut s, source);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let found = library_card(&s, 0, "Forest");
        select_card(&mut s, found);
        settle(&mut s);
        let id = permanent_of(&s, found).unwrap();
        assert_eq!(
            s.game().state.permanents[id].as_ref().unwrap().tapped,
            tapped
        );
        let untapped_after_entry = s.game().state.events.iter().any(
            |event| matches!(event, GameEvent::PermanentUntapped { permanent } if *permanent == id),
        );
        assert_eq!(untapped_after_entry, name == "Fabled Passage" && !tapped);
        assert_eq!(s.game().state.players[0].life, life);
        assert!(s.battlefield_permanents_named(0, name).is_empty());
    }
}

#[test]
fn return_of_the_wildspeaker_reads_and_pumps_only_non_humans() {
    use crate::support::{
        game::until_end_of_turn,
        play::{cast, choose_mode},
    };
    use managym::state::{effect::Modification, zone::ZoneType};
    let setup = || {
        let mut s = five_color_setup(&[
            "Return of the Wildspeaker",
            "Gray Ogre",
            "Agent of Treachery",
        ]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let agent = s.force_permanent_on_battlefield(0, "Agent of Treachery");
        // The Human is the strongest creature, and must not count.
        until_end_of_turn(
            &mut s,
            agent,
            Modification::ModifyPt {
                power: 5,
                toughness: 0,
            },
        );
        (s, ogre, agent)
    };
    let (mut s, _, _) = setup();
    let hand = s.zone_size(0, ZoneType::Hand);
    cast(&mut s, "Return of the Wildspeaker");
    choose_mode(&mut s, 0);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, hand + 2);

    let (mut s, ogre, agent) = setup();
    cast(&mut s, "Return of the Wildspeaker");
    choose_mode(&mut s, 1);
    settle(&mut s);
    let ogre_view = s.game().characteristics(ogre);
    assert_eq!((ogre_view.power, ogre_view.toughness), (5, 5));
    let agent_view = s.game().characteristics(agent);
    assert_eq!((agent_view.power, agent_view.toughness), (7, 3));
}

/// Take the one offered output of a single-output mana ability when the
/// scenario shows it.
fn take_single_output(s: &mut Scenario) {
    if s.action_space().kind == ActionSpaceKind::Modal {
        assert_eq!(s.action_space().actions.len(), 1);
        choose_mode(s, 0);
    }
}

/// The greatest power among your creatures comes off the generic cost; tokens
/// and the Henge's own entry do not trigger it, a nontoken creature gets a
/// counter and draws.
#[test]
fn the_great_henge_costs_less_by_greatest_power_and_rewards_nontoken_creatures() {
    let mut s = five_color_unfunded_setup(&["The Great Henge", "Hill Giant", "Lotus Cobra"]);
    let henge = move_to_hand(&mut s, "The Great Henge");
    s.set_player_mana_pool(0, "3GG");
    assert!(!castable(&mut s, henge));
    s.force_permanent_on_battlefield(0, "Hill Giant");
    s.set_player_mana_pool(0, "6G");
    assert!(!castable(&mut s, henge), "both green pips are required");
    s.set_player_mana_pool(0, "4GG");
    assert!(
        castable(&mut s, henge),
        "power 3 takes {{3}} off {{7}}{{G}}{{G}}"
    );
    s.set_player_mana_pool(0, "3GG");
    assert!(!castable(&mut s, henge));
    s.set_player_mana_pool(0, "4GG");
    cast_card(&mut s, henge);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "The Great Henge").len(),
        1
    );

    let hand = s.zone_size(0, ZoneType::Hand);
    s.set_player_mana_pool(0, "1G");
    cast(&mut s, "Lotus Cobra");
    settle(&mut s);
    let cobra = permanent_named(&s, "Lotus Cobra");
    assert_eq!(counters_of(&s, cobra, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);

    let hand = s.zone_size(0, ZoneType::Hand);
    let spirit = s
        .game_mut()
        .create_token("token.spirit", PlayerId(0))
        .unwrap();
    settle(&mut s);
    assert_eq!(counters_of(&s, spirit, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
}

#[test]
fn the_great_henge_draws_when_the_entering_creature_leaves_before_its_trigger_resolves() {
    use crate::support::{game::move_card, inspect::card_of, play::resolve_top};
    let mut s = five_color_setup(&["The Great Henge", "Lotus Cobra"]);
    s.force_permanent_on_battlefield(0, "The Great Henge");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    cast(&mut s, "Lotus Cobra");
    resolve_top(&mut s);
    let cobra = card_of(&s, permanent_named(&s, "Lotus Cobra"));
    assert_eq!(s.game().state.stack_objects.len(), 1);
    let hand = s.zone_size(0, ZoneType::Hand);
    move_card(&mut s, cobra, ZoneType::Graveyard);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, hand + 1);
}

/// "{T}: Add {G}{G}. You gain 2 life." is a mana ability: it never uses the
/// stack, and the life arrives once with the mana, at priority and while
/// paying a spell.
#[test]
fn the_great_henge_adds_gg_and_gains_two_life_once_per_activation() {
    let mut s = five_color_unfunded_setup(&["The Great Henge", "Heroic Intervention"]);
    s.allow_priority_floats();
    let henge = s.force_permanent_on_battlefield(0, "The Great Henge");
    activate(&mut s, henge, 0);
    take_single_output(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("GG"));
    assert_eq!(s.life(0), 22);
    assert!(s.game().state.stack_objects.is_empty(), "no stack");
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);

    s.game_mut().state.permanents[henge]
        .as_mut()
        .unwrap()
        .tapped = false;
    s.set_player_mana_pool(0, "");
    let intervention = move_to_hand(&mut s, "Heroic Intervention");
    assert!(castable(&mut s, intervention), "the Henge pays {{1}}{{G}}");
    cast_card(&mut s, intervention);
    assert_ne!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(s.life(0), 22, "nothing is produced before the choice");
    activate(&mut s, henge, 0);
    take_single_output(&mut s);
    assert_eq!(s.life(0), 24);
    if has_action(&s, |a| matches!(a, Action::PayCost { .. })) {
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    }
    assert_eq!(zone_of(&s, intervention), Some(ZoneType::Stack));
    assert_eq!(s.life(0), 24, "one more activation, one more gain");
    settle(&mut s);
    assert_eq!(s.life(0), 24);
}

/// Wildborn Preserver's trigger chooses X only as it resolves (CR 107.3),
/// so its stacked text keeps X symbolic rather than reading an unbound 0.
#[test]
fn wildborn_preserver_trigger_keeps_x_unchosen_on_the_stack() {
    use managym::agent::observation::Observation;
    let mut s = five_color_setup(&["Wildborn Preserver", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Wildborn Preserver");
    crate::support::game::enters_battlefield_with_triggers(&mut s, 0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.advance_until(
        |sc| !sc.game().state.stack_objects.is_empty(),
        "the Preserver's trigger is stacked".into(),
    );
    for viewer in [PlayerId(0), PlayerId(1)] {
        let obs = Observation::for_player(s.game(), viewer);
        let [entry] = obs.stack_objects.as_slice() else {
            panic!("one trigger: {:?}", obs.stack_objects);
        };
        let text = entry.description.clone().unwrap();
        assert!(
            text.contains("Choose X. You may pay {X}")
                && text.contains("the announced value of X")
                && !text.contains("(0)")
                && !text.contains("that many"),
            "{text}"
        );
    }
}

/// Wildborn Preserver's trigger asks for X as it resolves; paying puts X
/// counters on it through the reflexive trigger. A Human does not trigger it.
#[test]
fn wildborn_preserver_pays_x_for_x_counters_when_a_non_human_creature_enters() {
    use crate::support::{inspect::tapped, play::fork_choosing};
    use managym::state::player::ManaPayment;
    for auto in [false, true] {
        let mut s = five_color_unfunded_setup(&["Wildborn Preserver", "Gray Ogre", "Glory Seeker"]);
        let preserver = s.force_permanent_on_battlefield(0, "Wildborn Preserver");
        let forests = [0; 3].map(|_| s.force_permanent_on_battlefield(0, "Forest"));
        if auto {
            s.game_mut().mana_payment[0] = ManaPayment::Auto;
        }
        crate::support::game::enters_battlefield_with_triggers(&mut s, 0, "Glory Seeker");
        settle(&mut s);
        assert_eq!(counters_of(&s, preserver, CounterKind::PlusOnePlusOne), 0);

        crate::support::game::enters_battlefield_with_triggers(&mut s, 0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        s.advance_until(
            |sc| sc.action_space().kind == ActionSpaceKind::Modal,
            "the Preserver asks for X".into(),
        );
        let pay = |s: &mut Scenario| {
            if !auto {
                crate::support::play::pay_committed(s);
            }
            assert_eq!(counters_of(s, preserver, CounterKind::PlusOnePlusOne), 0);
            crate::support::play::stack_departures(s);
            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
            use managym::state::{ability::TriggerCarrier, stack_object::StackObject};
            let [StackObject::TriggeredAbility(trigger)] = s.game().state.stack_objects.as_slice()
            else {
                panic!("expected the separate payment trigger for auto={auto}");
            };
            assert!(matches!(
                trigger.inline.as_ref().map(|rule| &rule.event),
                Some(TriggerCarrier::Reflexive)
            ));
            settle(s);
        };
        // A fork at the choice of X: the lands tapped and the counters follow it.
        for x in [1, 2] {
            let mut fork = fork_choosing(
                &s,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == x),
            );
            pay(&mut fork);
            assert_eq!(
                counters_of(&fork, preserver, CounterKind::PlusOnePlusOne),
                x as i32,
                "auto={auto}"
            );
            let spent = forests.iter().filter(|land| tapped(&fork, **land)).count();
            assert_eq!(spent, x, "auto={auto}");
        }
        choose_mode(&mut s, 3);
        pay(&mut s);
        assert_eq!(
            counters_of(&s, preserver, CounterKind::PlusOnePlusOne),
            3,
            "auto={auto}"
        );
        assert!(forests.iter().all(|land| tapped(&s, *land)), "auto={auto}");
    }
}

#[test]
fn wildborn_preserver_can_commit_x_from_ancient_tomb_and_a_forest() {
    use managym::state::player::ManaPayment;
    for payment in [ManaPayment::Auto, ManaPayment::Manual] {
        let mut s = five_color_unfunded_setup(&["Wildborn Preserver", "Gray Ogre", "Ancient Tomb"]);
        s.game_mut().mana_payment[0] = payment;
        let preserver = s.force_permanent_on_battlefield(0, "Wildborn Preserver");
        s.force_permanent_on_battlefield(0, "Forest");
        s.force_permanent_on_battlefield(0, "Ancient Tomb");
        crate::support::game::enters_battlefield_with_triggers(&mut s, 0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 3);
        if payment == ManaPayment::Manual {
            assert!(!has_action(&s, |a| matches!(a, Action::Decline { .. })));
            crate::support::play::pay_rest(&mut s);
        }
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        settle(&mut s);
        assert_eq!(counters_of(&s, preserver, CounterKind::PlusOnePlusOne), 3);
        assert_eq!(s.life(0), 18);
    }
}

/// Thrill of Possibility's discard is paid as it is cast, from the other cards
/// in hand; the receipt names the discarded card, and it then draws two.
#[test]
fn thrill_of_possibility_discards_a_chosen_card_as_it_is_cast() {
    for auto in [false, true] {
        let s =
            crate::support::play::cast_discarding_a_chosen_card("Thrill of Possibility", 2, auto);
        // The Ogre and two drawn cards.
        assert_eq!(s.zone_size(0, ZoneType::Hand), 3);
    }
}

#[test]
fn printed_creature_raging_redcap() {
    use managym::state::card::Keyword;
    crate::printed_creature_combat("Raging Redcap", 1, 2, &[Keyword::DoubleStrike]);
}

// Release notes: fdn/food #3 (CR 608.2b)
#[test]
fn foundations_5e_bake_into_a_pie() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{card_of, zone_of};
    use crate::support::play::{cast, settle};
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Bake into a Pie", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&s, ogre);
    cast(&mut s, "Bake into a Pie");
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    crate::support::play::spend_colorless(&mut s);
    let mut lost_target = s.clone();
    crate::support::game::move_card(&mut lost_target, card, ZoneType::Hand);
    settle(&mut lost_target);
    assert!(lost_target
        .battlefield_permanents_named(0, "Food Token")
        .is_empty());
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
    assert!(s.battlefield_permanents_named(1, "Food Token").is_empty());
}

#[test]
fn bake_into_a_pie_food_cannot_be_spent_for_two_costs() {
    use crate::support::play::{cast, settle};
    let mut s = five_color_setup(&[
        "Bake into a Pie",
        "Gray Ogre",
        "Feed the Cycle",
        "Solemn Simulacrum",
    ]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Bake into a Pie");
    s.choose_target_named("Gray Ogre");
    settle(&mut s);
    crate::food_subtype_and_sacrifice(&mut s);
}

#[test]
fn foundations_5f_syr_alin_the_lions_claw() {
    crate::attack_pumps_the_team("Syr Alin, the Lion's Claw", (4, 4), false);
}

/// "Scorching Dragonfire deals 3 damage to target creature or planeswalker.
/// If that creature or planeswalker would die this turn, exile it instead."
#[test]
fn foundations_5g_scorching_dragonfire() {
    crate::assert_damage_exiles_creature_or_planeswalker("Scorching Dragonfire", 3);
}

#[test]
fn scorching_dragonfire_exiles_its_target_even_when_the_damage_is_prevented() {
    use crate::support::inspect::{card_of, permanent};
    let mut s = five_color_setup(&[
        "Scorching Dragonfire",
        "Gray Ogre",
        "Fumigate",
        "Crystal Barricade",
    ]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&s, ogre);
    s.force_permanent_on_battlefield(1, "Crystal Barricade");
    cast(&mut s, "Scorching Dragonfire");
    s.choose_target_named("Gray Ogre");
    settle(&mut s);
    assert_eq!(permanent(&s, ogre).damage, 0);
    cast(&mut s, "Fumigate");
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
}

#[test]
fn entry_choice_heraldic_banner() {
    use crate::support::play::{choose_entry_value, resolve_top, spend_colorless};
    let mut s = five_color_setup(&["Heraldic Banner", "Gray Ogre", "Giant Koi"]);
    let red = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let blue = s.force_permanent_on_battlefield(0, "Giant Koi");
    cast(&mut s, "Heraldic Banner");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.action_space().actions.len(), 5);
    let mut available = crate::support::inspect::offer_labels(&s);
    available.sort();
    assert_eq!(
        available,
        [
            "Choose Black",
            "Choose Blue",
            "Choose Green",
            "Choose Red",
            "Choose White"
        ]
    );
    choose_entry_value(&mut s, "Red");
    assert_eq!(s.game().characteristics(red).power, 3);
    assert_eq!(s.game().characteristics(blue).power, 5);
    let banner = permanent_named(&s, "Heraldic Banner");
    assert_eq!(
        s.game().characteristics(banner).activated_abilities[0].mana_choices(),
        Some(vec![Mana::parse("R")])
    );
}

#[test]
fn heraldic_banner_without_a_chosen_color_adds_no_mana_and_buffs_nothing() {
    let mut s = five_color_unfunded_setup(&["Heraldic Banner", "Gray Ogre", "Solemn Simulacrum"]);
    let red = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let colorless = s.force_permanent_on_battlefield(0, "Solemn Simulacrum");
    // Skip the entry choice to exercise the no-color fallback.
    let banner = s.force_permanent_on_battlefield(0, "Heraldic Banner");
    assert_eq!(s.game().characteristics(red).power, 2);
    assert_eq!(s.game().characteristics(colorless).power, 2);
    s.allow_priority_floats();
    activate(&mut s, banner, 0);
    assert!(crate::support::inspect::tapped(&s, banner));
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
}

#[test]
fn charming_prince_can_blink_its_owners_stolen_creature_until_the_next_end_step() {
    use crate::support::{
        game::enters_battlefield_with_triggers,
        inspect::{card_of, offered_targets, permanent},
        play::resolve_top,
    };
    use managym::state::game_object::AttachmentTarget;
    use managym::{flow::turn::StepKind, state::game_object::Target};
    let mut s = five_color_setup(&[
        "Charming Prince",
        "Agent of Treachery",
        "Gray Ogre",
        "Pacifism",
        "Trusty Boomerang",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = card_of(&s, ogre);
    enters_battlefield_with_triggers(&mut s, 1, "Agent of Treachery");
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(permanent(&s, ogre).controller, PlayerId(1));
    let [aura, equipment] = ["Pacifism", "Trusty Boomerang"].map(|name| {
        let id = s.force_permanent_on_battlefield(1, name);
        s.game_mut().state.permanents[id]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(card));
        id
    });
    let aura = card_of(&s, aura);
    crate::support::game::set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
    enters_battlefield_with_triggers(&mut s, 0, "Charming Prince");
    pass_until(&mut s, ActionSpaceKind::Modal);
    let root = s.snapshot();
    choose_mode(&mut s, 0);
    pass_until(&mut s, ActionSpaceKind::Scry);
    s.restore(&root);
    choose_mode(&mut s, 1);
    settle(&mut s);
    s.assert_life(0, 23);
    s.restore(&root);
    choose_mode(&mut s, 2);
    assert_eq!(offered_targets(&s), [Target::Permanent(ogre)]);
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, aura), Some(ZoneType::Graveyard));
    assert_eq!(permanent(&s, equipment).attached_to, None);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    let returned = permanent_of(&s, card).unwrap();
    assert_ne!(returned, ogre);
    assert_eq!(counters_of(&s, returned, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(permanent(&s, returned).controller, PlayerId(0));
}

/// Run Away Together needs two creatures with different controllers: with
/// only one player's creatures it cannot be cast, and the second target
/// is offered only among the other player's creatures. A control change in
/// response leaves both under one controller, so both targets are illegal
/// and neither returns. A target that leaves in response is compared by
/// its last known controller, so the other still returns.
#[test]
fn run_away_together_returns_two_creatures_controlled_by_different_players() {
    use crate::support::{
        game::{move_card, move_from_library},
        inspect::offered_targets,
        play::spend_colorless,
    };
    use managym::state::{game_object::Target, player::ManaPayment};
    #[derive(Clone, Copy, PartialEq)]
    enum Response {
        None,
        ControlChange,
        TheirsLeaves,
    }
    let mut s = five_color_setup(&["Run Away Together", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let spell = move_from_library(&mut s, 0, "Run Away Together", ZoneType::Hand);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let other_mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert!(!castable(&mut s, spell));
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let root = s.snapshot();
    for response in [
        Response::None,
        Response::ControlChange,
        Response::TheirsLeaves,
    ] {
        s.restore(&root);
        cast_card(&mut s, spell);
        let mut first = crate::support::inspect::offered_targets_with_aliases(&s);
        first.sort();
        let mut all = [mine, other_mine, theirs].map(Target::Permanent).to_vec();
        all.sort();
        assert_eq!(first, all);
        assert!(s.choose_target(Target::Permanent(mine)));
        assert_eq!(offered_targets(&s), [Target::Permanent(theirs)]);
        assert!(s.choose_target(Target::Permanent(theirs)));
        spend_colorless(&mut s);
        match response {
            Response::None => {}
            // The scenario seam models a completed control change in response.
            Response::ControlChange => {
                s.game_mut().state.permanents[theirs]
                    .as_mut()
                    .unwrap()
                    .controller = PlayerId(0);
            }
            Response::TheirsLeaves => {
                let object = s.game().permanent_object(theirs).unwrap();
                move_card(&mut s, object, ZoneType::Graveyard);
            }
        }
        let hands = [0, 1].map(|player| s.zone_size(player, ZoneType::Hand));
        settle(&mut s);
        let mine_returns = response != Response::ControlChange;
        let theirs_returns = response == Response::None;
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            hands[0] + usize::from(mine_returns)
        );
        assert_eq!(
            s.zone_size(1, ZoneType::Hand),
            hands[1] + usize::from(theirs_returns)
        );
        assert_eq!(s.game().state.permanents[mine].is_none(), mine_returns);
        assert!(s.game().state.permanents[other_mine].is_some());
    }
}

#[test]
fn wishclaw_talisman_counters_and_opponent_turn_only() {
    use crate::support::game::{five_color_setup, move_to_hand};
    use crate::support::inspect::{counters_of, offered_cards, permanent, permanent_of, zone_of};
    use crate::support::play::{
        activate, cast_card, offers_ability, pass_until, select_card, settle, spend_colorless,
    };
    use managym::agent::action::ActionSpaceKind;
    use managym::flow::turn::StepKind;
    use managym::state::game_object::PlayerId;
    use managym::state::permanent::CounterKind;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Wishclaw Talisman", "Gray Ogre"]);
    let card = move_to_hand(&mut s, "Wishclaw Talisman");
    cast_card(&mut s, card);
    spend_colorless(&mut s);
    settle(&mut s);
    let talisman = permanent_of(&s, card).unwrap();
    assert_eq!(counters_of(&s, talisman, CounterKind::Wish), 3);

    activate(&mut s, talisman, 0);
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let found = offered_cards(&s)[0];
    assert_eq!(permanent(&s, talisman).controller, PlayerId(0));
    select_card(&mut s, found);
    settle(&mut s);
    assert_eq!(zone_of(&s, found), Some(ZoneType::Hand));
    assert_eq!(counters_of(&s, talisman, CounterKind::Wish), 2);
    assert_eq!(permanent(&s, talisman).controller, PlayerId(1));

    // Even if untapped during player 0's turn, opponent cannot activate it off-turn.
    s.game_mut().state.permanents[talisman]
        .as_mut()
        .unwrap()
        .tapped = false;
    s.set_player_mana_pool(1, "2");
    s.pass_priority();
    assert!(!offers_ability(&mut s, talisman, 0));

    // On opponent's own turn, they can activate it and pass control back.
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "2");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(offers_ability(&mut s, talisman, 0));
    activate(&mut s, talisman, 0);
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let foe_found = offered_cards(&s)[0];
    select_card(&mut s, foe_found);
    settle(&mut s);
    assert_eq!(counters_of(&s, talisman, CounterKind::Wish), 1);
    assert_eq!(permanent(&s, talisman).controller, PlayerId(0));

    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "2");
    activate(&mut s, talisman, 0);
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let last_found = offered_cards(&s)[0];
    select_card(&mut s, last_found);
    settle(&mut s);
    assert_eq!(counters_of(&s, talisman, CounterKind::Wish), 0);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "2");
    assert!(!permanent(&s, talisman).tapped);
    assert!(!offers_ability(&mut s, talisman, 0));
}

#[test]
fn embercleave_counts_attacking_creatures_and_keeps_its_printed_mana_value() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::top_spell,
        play::{attack_with_group, cast_card, castable},
    };
    use managym::flow::turn::StepKind;

    let names = [
        "Gray Ogre",
        "Hill Giant",
        "Bear Cub",
        "Savannah Lions",
        "Giant Spider",
    ];
    let mut cards = names.to_vec();
    cards.push("Embercleave");
    let mut s = five_color_unfunded_setup(&cards);
    let embercleave = move_to_hand(&mut s, "Embercleave");
    let attackers = names.map(|name| {
        let id = s.force_permanent_on_battlefield(0, name);
        clear_summoning_sickness(&mut s, id);
        id
    });
    s.advance_to_step(StepKind::DeclareAttackers);

    for (count, generic) in [4, 3, 2, 1, 0, 0].into_iter().enumerate() {
        let mut combat = s.clone();
        attack_with_group(&mut combat, &attackers[..count]);
        let short = if generic == 0 {
            "5R".into()
        } else {
            format!("{}RR", generic - 1)
        };
        combat.set_player_mana_pool(0, &short);
        assert!(!castable(&mut combat, embercleave), "{count} attackers");
        combat.set_player_mana_pool(0, &format!("{generic}RR"));
        cast_card(&mut combat, embercleave);
        let spell = top_spell(&combat);
        assert_eq!(spell.spent.total(), generic + 2);
        assert_eq!(combat.game().state[spell.object].mana_value_with_x(0), 6);
    }
}

#[test]
fn embercleave_finishes_discounted_payment_before_opponent_can_remove_an_attacker() {
    use crate::support::{
        game::{clear_summoning_sickness, force_new_card_in_hand},
        inspect::{card_of, offered_targets, top_spell, zone_of},
        play::{attack_with_group, cast_card, spend_colorless},
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    let mut s =
        five_color_unfunded_setup(&["Embercleave", "Gray Ogre", "Hill Giant", "Lightning Bolt"]);
    let attackers = ["Gray Ogre", "Hill Giant"].map(|name| {
        let attacker = s.force_permanent_on_battlefield(0, name);
        clear_summoning_sickness(&mut s, attacker);
        attacker
    });
    let ogre = card_of(&s, attackers[0]);
    let cleave = move_to_hand(&mut s, "Embercleave");
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");

    s.advance_to_step(StepKind::DeclareAttackers);
    attack_with_group(&mut s, &attackers);
    s.set_player_mana_pool(0, "2RRR");
    s.set_player_mana_pool(1, "R");
    cast_card(&mut s, cleave);
    assert_ne!(
        s.action_space().kind,
        managym::agent::action::ActionSpaceKind::Priority
    );
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    spend_colorless(&mut s);
    assert_eq!(top_spell(&s).spent.total(), 4);

    s.pass_priority();
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(attackers[0])));
    crate::support::play::resolve_top(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    assert_eq!(top_spell(&s).spent.total(), 4);
    crate::support::play::resolve_top(&mut s);
    if offered_targets(&s).contains(&Target::Permanent(attackers[1])) {
        assert!(s.choose_target(Target::Permanent(attackers[1])));
    }
    settle(&mut s);
    assert_eq!(zone_of(&s, cleave), Some(ZoneType::Battlefield));
}

#[test]
fn embercleave_flashes_in_after_blockers_and_tramples_in_both_damage_steps() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::{keywords, permanent},
        play::{attack_with, offers_ability, resolve_top},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, game_object::Target},
    };

    let mut s = five_color_unfunded_setup(&["Embercleave", "Hill Giant", "Bear Cub"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    clear_summoning_sickness(&mut s, giant);
    let blocker = s.force_permanent_on_battlefield(1, "Bear Cub");
    s.advance_to_step(StepKind::DeclareAttackers);
    attack_with(&mut s, giant);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    choose(&mut s, |a| {
        matches!(a, Action::DeclareBlocker {
        blocker: id, attacker: Some(target), ..
    } if *id == blocker && *target == giant)
    });
    assert_eq!(s.current_step(), StepKind::DeclareBlockers);

    s.set_player_mana_pool(0, "6RR");
    let equipment = cast(&mut s, "Embercleave");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    let equipment = permanent_of(&s, equipment).unwrap();
    assert_eq!(
        permanent(&s, equipment).attached_object(),
        Some(crate::support::inspect::card_of(&s, giant))
    );
    assert_eq!(s.game().characteristics(giant).pt(), (4, 4));
    assert!(keywords(&s, giant).has(Keyword::DoubleStrike));
    assert!(keywords(&s, giant).has(Keyword::Trample));
    assert!(!offers_ability(&mut s, equipment, 0));

    s.advance_to_step(StepKind::EndOfCombat);
    assert_eq!(s.life(1), 14);
    assert!(s.game().state.permanents[blocker].is_none());
    assert_eq!(permanent(&s, giant).damage, 0);

    s.advance_to_step(StepKind::PostcombatMain);
    s.set_player_mana_pool(0, "2");
    assert!(!offers_ability(&mut s, equipment, 0));
    s.set_player_mana_pool(0, "3");
    assert!(offers_ability(&mut s, equipment, 0));
}

#[test]
fn embercleave_has_a_legend_rule_choice() {
    use crate::support::inspect::card_of;
    use crate::support::play::resolve_top;

    let mut s = five_color_unfunded_setup(&["Embercleave"]);
    let original = s.force_permanent_on_battlefield(0, "Embercleave");
    let keep = card_of(&s, original);
    s.set_player_mana_pool(0, "4RR");
    let second = cast(&mut s, "Embercleave");
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LegendRule);
    select_card(&mut s, keep);
    settle(&mut s);
    assert_eq!(zone_of(&s, second), Some(ZoneType::Graveyard));
    assert_eq!(s.battlefield_permanents_named(0, "Embercleave"), [original]);
}

/// Epic Downfall exiles a creature with mana value 3 or greater and cannot
/// target one with mana value 2 or less.
#[test]
fn epic_downfall_exiles_only_creatures_with_mana_value_three_or_more() {
    use managym::state::zone::ZoneType;
    crate::check_targeted_removal("Epic Downfall", "Gray Ogre", "Bear Cub", ZoneType::Exile);
}

#[test]
fn epic_downfall_uses_zero_for_x_on_the_battlefield() {
    use crate::support::{game::move_from_library, inspect::card_of, play::spend_colorless};
    use managym::state::game_object::Target;

    let mut s = five_color_unfunded_setup(&["Epic Downfall", "Wildwood Scourge", "Gray Ogre"]);
    let scourge = move_from_library(&mut s, 1, "Wildwood Scourge", ZoneType::Hand);
    let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let victim_card = card_of(&s, victim);
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(1, "3G");
    cast_card(&mut s, scourge);
    choose_mode(&mut s, 3);
    spend_colorless(&mut s);
    assert_eq!(crate::support::inspect::top_spell(&s).x, 3);
    settle(&mut s);
    let hydra = permanent_of(&s, scourge).unwrap();
    assert_eq!(counters_of(&s, hydra, CounterKind::PlusOnePlusOne), 3);

    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(0, "1B");
    cast(&mut s, "Epic Downfall");
    assert!(
        !s.choose_target(Target::Permanent(hydra)),
        "its mana value is 1"
    );
    assert!(
        s.choose_target(Target::Permanent(victim)),
        "its mana value is 3"
    );
    settle(&mut s);
    assert_eq!(zone_of(&s, scourge), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, victim_card), Some(ZoneType::Exile));
}

/// Chop Down destroys a creature with power 4 or greater (not a smaller one)
/// and exiles Giant Killer on an adventure, from where it can be cast; Giant
/// Killer then taps a target creature for `{1}{W}`.
#[test]
fn giant_killer_chops_down_a_big_creature_then_is_cast_to_tap_another() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, move_from_library},
        inspect::{card_of, now, permanent_named, tapped, zone_of},
        play::{activate, cast_card, cast_profile, settle},
    };
    use managym::state::{card::SpellProfile, game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Giant Killer", "Craw Wurm", "Gray Ogre"]);
    s.set_player_mana_pool(0, "20WWWWW");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let wurm_card = card_of(&s, wurm);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let killer = move_from_library(&mut s, 0, "Giant Killer", ZoneType::Hand);
    cast_profile(&mut s, killer, SpellProfile::Adventure);
    assert!(!s.choose_target(Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert_eq!(zone_of(&s, wurm_card), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, now(&s, killer)), Some(ZoneType::Exile));

    let in_exile = now(&s, killer);
    cast_card(&mut s, in_exile);
    settle(&mut s);
    let killer = permanent_named(&s, "Giant Killer");
    clear_summoning_sickness(&mut s, killer);
    activate(&mut s, killer, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(tapped(&s, ogre));
    assert!(tapped(&s, killer));
}

#[test]
fn the_great_henge_counts_maros_power_after_moving_to_the_stack() {
    use crate::support::{game::force_new_card_in_hand, inspect::permanent};
    let mut s = five_color_unfunded_setup(&["The Great Henge", "Maro"]);
    let maro = s.force_permanent_on_battlefield(0, "Maro");
    let henge = move_to_hand(&mut s, "The Great Henge");
    for _ in 0..2 {
        force_new_card_in_hand(&mut s, 0, "Maro");
    }
    let before = s.zone_size(0, ZoneType::Hand);
    assert_eq!(s.game().characteristics(maro).power as usize, before);
    assert!(before < 7);
    let short = format!("{}GG", 7 - before);
    s.set_player_mana_pool(0, &short);
    assert!(
        !castable(&mut s, henge),
        "Maro shrinks when the Henge leaves hand"
    );
    s.set_player_mana_pool(0, &format!("{}GG", 8 - before));
    cast_card(&mut s, henge);
    settle(&mut s);
    assert_eq!(s.game().characteristics(maro).power as usize, before - 1);
    let henge = s.battlefield_permanents_named(0, "The Great Henge")[0];
    assert_eq!(permanent(&s, henge).controller.0, 0);
}

#[test]
fn kenrith_has_five_activations_with_their_own_targets() {
    use crate::support::{
        game::{clear_summoning_sickness, move_from_library},
        inspect::{hand, keywords, now},
        play::activate,
    };
    use managym::state::{card::Keyword, game_object::Target};

    let mut s = five_color_setup(&["Kenrith, the Returned King", "Craw Wurm", "Gray Ogre"]);
    s.set_player_mana_pool(0, "20RGWUB");
    let kenrith = s.force_permanent_on_battlefield(0, "Kenrith, the Returned King");
    clear_summoning_sickness(&mut s, kenrith);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");

    // {R}: every creature, ours and theirs, gains trample and haste.
    activate(&mut s, kenrith, 0);
    settle(&mut s);
    for id in [kenrith, wurm] {
        assert!(keywords(&s, id).has(Keyword::Trample) && keywords(&s, id).has(Keyword::Haste));
    }

    // {1}{G}: +1/+1 counter on an opponent's creature.
    s.set_player_mana_pool(0, "20RGWUB");
    activate(&mut s, kenrith, 1);
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert_eq!(counters_of(&s, wurm, CounterKind::PlusOnePlusOne), 1);

    // {2}{W}: an opponent may gain 5.
    let opp_life = s.life(1);
    s.set_player_mana_pool(0, "20RGWUB");
    activate(&mut s, kenrith, 2);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, opp_life + 5);

    // {3}{U}: an opponent draws.
    let opp_hand = hand(&s, 1).len();
    s.set_player_mana_pool(0, "20RGWUB");
    activate(&mut s, kenrith, 3);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), opp_hand + 1);

    // {4}{B}: reanimate the opponent's creature card under its owner's control.
    let ogre = move_from_library(&mut s, 1, "Gray Ogre", ZoneType::Graveyard);
    s.set_player_mana_pool(0, "20RGWUB");
    activate(&mut s, kenrith, 4);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    settle(&mut s);
    let back = s.battlefield_permanents_named(1, "Gray Ogre")[0];
    assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Battlefield));
    assert_eq!(
        s.game().state.permanents[back].as_ref().unwrap().controller,
        PlayerId(1)
    );
}

#[test]
fn syr_konrad_counts_deaths_graveyard_entries_and_departures_separately() {
    use crate::support::{
        game::{clear_summoning_sickness, move_card, pin_library_top},
        inspect::card_of,
    };
    use managym::experience::PresentationKind;

    let mut s = five_color_setup(&[
        "Syr Konrad, the Grim",
        "Lightning Bolt",
        "Gray Ogre",
        "Giant Killer",
    ]);
    s.set_player_mana_pool(0, "20BBBBR");
    let konrad = s.force_permanent_on_battlefield(0, "Syr Konrad, the Grim");
    clear_summoning_sickness(&mut s, konrad);
    let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let mut expect = s.life(1);
    let mut check = |s: &mut Scenario, drop: i32, why: &str| {
        settle(s);
        expect -= drop;
        assert_eq!(s.life(1), expect, "{why}");
    };

    // Another creature dying counts once; the creature card entering the
    // graveyard from the battlefield is not a second trigger.
    crate::support::play::bolt(&mut s, victim);
    check(&mut s, 1, "another creature dies");

    // Each player milling a creature card is two entries; lands add nothing.
    let mill = |s: &mut Scenario| {
        s.set_player_mana_pool(0, "20B");
        crate::support::play::activate(s, konrad, 0);
        settle(s);
    };
    let ogre = pin_library_top(&mut s, 0, &["Gray Ogre", "Island"])[0];
    let killer = pin_library_top(&mut s, 1, &["Giant Killer", "Island"])[0];
    s.game_mut().enable_presentation();
    mill(&mut s);
    check(&mut s, 2, "creature cards milled from both libraries");
    let facts = s.game().presentation_facts(PlayerId(0));
    let seats: Vec<_> = facts
        .iter()
        .flat_map(|fact| &fact.lines)
        .filter_map(|line| match line.kind {
            PresentationKind::Milled { player, .. } => Some(player.0),
            _ => None,
        })
        .collect();
    assert_eq!(seats, [0, 1]);
    mill(&mut s);
    check(&mut s, 0, "land cards milled");

    // A creature card leaving your graveyard counts; leaving theirs doesn't.
    crate::support::play::move_and_settle(&mut s, ogre, ZoneType::Exile);
    check(&mut s, 1, "creature card leaves your graveyard");
    crate::support::play::move_and_settle(&mut s, killer, ZoneType::Exile);
    check(&mut s, 0, "creature card leaves their graveyard");

    // Konrad dying himself triggers nothing.
    let konrad_obj = card_of(&s, konrad);
    move_card(&mut s, konrad_obj, ZoneType::Graveyard);
    check(&mut s, 0, "Konrad's own death");
}

#[test]
fn syr_konrad_counts_only_our_departures_when_both_graveyards_empty() {
    use crate::support::{game::plant_in_graveyard, play::spend_colorless};

    let mut s = five_color_setup(&[
        "Syr Konrad, the Grim",
        "Lantern of the Lost",
        "Runeclaw Bear",
    ]);
    for player in [0, 0, 1] {
        plant_in_graveyard(&mut s, player, "Runeclaw Bear");
    }
    s.force_permanent_on_battlefield(0, "Syr Konrad, the Grim");
    let lantern = s.force_permanent_on_battlefield(0, "Lantern of the Lost");
    activate(&mut s, lantern, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    for player in [0, 1] {
        assert_eq!(s.zone_size(player, ZoneType::Graveyard), 0);
    }
    assert_eq!((s.life(0), s.life(1)), (20, 18));
}

#[test]
fn syr_konrad_ignores_reanimating_an_opponents_creature_under_our_control() {
    use crate::support::{game::plant_in_graveyard, play::resolve_top};

    let mut s = five_color_setup(&["Syr Konrad, the Grim", "Grave Researcher", "Runeclaw Bear"]);
    s.force_permanent_on_battlefield(0, "Grave Researcher");
    for _ in 0..3 {
        plant_in_graveyard(&mut s, 0, "Runeclaw Bear");
    }
    s.advance_to_active_step(0, StepKind::Upkeep);
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::Main);
    let reanimate = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Exile, PlayerId(0))[0];
    let bear = plant_in_graveyard(&mut s, 1, "Runeclaw Bear");
    s.force_permanent_on_battlefield(0, "Syr Konrad, the Grim");
    s.set_player_mana_pool(0, "B");
    cast_card(&mut s, reanimate);
    assert!(s.choose_target(Target::GraveyardCard(bear)));
    settle(&mut s);
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), 0);
    assert_eq!(s.battlefield_permanents_named(0, "Runeclaw Bear").len(), 1);
    assert_eq!((s.life(0), s.life(1)), (18, 20));
}

/// Kenrith's first ability affects only creatures on the battlefield when it
/// resolves.
#[test]
fn kenrith_haste_and_trample_skip_creatures_that_enter_later() {
    use crate::support::{game::clear_summoning_sickness, inspect::keywords};
    use managym::state::card::Keyword;

    let mut s = five_color_setup(&["Kenrith, the Returned King", "Gray Ogre"]);
    s.set_player_mana_pool(0, "20RGWUB");
    let kenrith = s.force_permanent_on_battlefield(0, "Kenrith, the Returned King");
    clear_summoning_sickness(&mut s, kenrith);
    activate(&mut s, kenrith, 0);
    settle(&mut s);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert!(!keywords(&s, ogre).has(Keyword::Trample));
    assert!(!keywords(&s, ogre).has(Keyword::Haste));
    assert!(keywords(&s, kenrith).has(Keyword::Trample));
}

/// A creature that dies at the same time as Konrad still triggers it, once for
/// each such creature.
#[test]
fn syr_konrad_triggers_for_creatures_dying_with_it() {
    use crate::support::{game::clear_summoning_sickness, play::spend_colorless};

    let mut s = five_color_setup(&[
        "Syr Konrad, the Grim",
        "Gray Ogre",
        "Craw Wurm",
        "Day of Judgment",
    ]);
    let konrad = s.force_permanent_on_battlefield(0, "Syr Konrad, the Grim");
    clear_summoning_sickness(&mut s, konrad);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Craw Wurm");
    let life = s.life(1);
    cast(&mut s, "Day of Judgment");
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Syr Konrad, the Grim")
        .is_empty());
    s.assert_life(1, life - 2);
}

fn silence_board() -> Scenario {
    let mut s = five_color_setup(&["Deafening Silence", "Lightning Bolt", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Deafening Silence");
    s
}

fn put_in_hand(s: &mut Scenario, player: usize, name: &str) -> ObjectId {
    let card = force_new_card_in_hand(s, player, name);
    s.game_mut().scenario_refresh_priority().unwrap();
    card
}

fn bolt_player(s: &mut Scenario, card: ObjectId, player: usize) {
    cast_card(s, card);
    assert!(s.choose_target(Target::Player(PlayerId(player))));
    settle(s);
}

/// CR 601.3: one noncreature spell each turn, counted per player.
/// Creature spells neither count nor stop.
#[test]
fn deafening_silence_limits_each_player_to_one_noncreature_spell() {
    let mut s = silence_board();
    let first = put_in_hand(&mut s, 0, "Lightning Bolt");
    let ogre = put_in_hand(&mut s, 0, "Gray Ogre");
    cast_card(&mut s, ogre);
    settle(&mut s);
    let ogre = put_in_hand(&mut s, 0, "Gray Ogre");
    bolt_player(&mut s, first, 1);
    let second = put_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(!can_cast(&s, second));
    assert!(can_cast(&s, ogre), "creature spells are not limited");

    let theirs = put_in_hand(&mut s, 1, "Lightning Bolt");
    s.pass_priority();
    assert!(can_cast(&s, theirs), "the other player still has theirs");
    bolt_player(&mut s, theirs, 0);

    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "R");
    let theirs = put_in_hand(&mut s, 1, "Lightning Bolt");
    assert!(can_cast(&s, theirs), "the count resets each turn");
}

/// The same limit from a resolved effect rather than a static: it counts the
/// turn's earlier casts, applies per player and ends with the turn.
#[test]
fn a_resolved_cast_limit_lasts_until_end_of_turn() {
    let mut s = five_color_setup(&["Lightning Bolt", "Gray Ogre"]);
    let limit = Effect::ApplyContinuous {
        affected: ObjectSelector::Players(PlayerSelector::EachPlayer),
        modification: Modification::CantCastMoreThan {
            spells: Box::new(CardPredicate::default()),
            each_turn: 1,
        },
        duration: EffectDuration::EndOfTurn,
    };
    let rule = put_in_hand(&mut s, 0, "Lightning Bolt");
    s.game_mut().state[rule].spell_effects = vec![limit].into();
    cast_card(&mut s, rule);
    settle(&mut s);

    let second = put_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(!can_cast(&s, second), "the limiting spell itself counts");

    let theirs = put_in_hand(&mut s, 1, "Lightning Bolt");
    s.pass_priority();
    bolt_player(&mut s, theirs, 0);
    let theirs = put_in_hand(&mut s, 1, "Lightning Bolt");
    assert!(!can_cast(&s, theirs), "one each");

    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "R");
    let theirs = put_in_hand(&mut s, 1, "Lightning Bolt");
    assert!(can_cast(&s, theirs), "the effect ended with the turn");
}

/// A spell cast before Silence entered still counts, and so does Silence.
#[test]
fn deafening_silence_counts_earlier_casts_and_itself() {
    let mut s = five_color_setup(&["Deafening Silence", "Lightning Bolt"]);
    let bolt = put_in_hand(&mut s, 0, "Lightning Bolt");
    bolt_player(&mut s, bolt, 1);
    s.force_permanent_on_battlefield(0, "Deafening Silence");
    let second = put_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(!can_cast(&s, second));

    let mut s = five_color_setup(&["Deafening Silence", "Lightning Bolt"]);
    let silence = put_in_hand(&mut s, 0, "Deafening Silence");
    cast_card(&mut s, silence);
    settle(&mut s);
    permanent_named(&s, "Deafening Silence");
    let bolt = put_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(!can_cast(&s, bolt));
}

/// Oracle ruling (2019-10-04): a countered noncreature spell was still cast.
#[test]
fn deafening_silence_counts_a_countered_spell() {
    let mut s = five_color_setup(&["Deafening Silence", "Lightning Bolt", "Cancel"]);
    s.force_permanent_on_battlefield(0, "Deafening Silence");
    let bolt = put_in_hand(&mut s, 0, "Lightning Bolt");
    let cancel = put_in_hand(&mut s, 1, "Cancel");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    s.pass_priority();
    cast_card(&mut s, cancel);
    settle(&mut s);
    s.assert_life(1, 20);
    let second = put_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(!can_cast(&s, second));
}

/// Torbran, Thane of Red Fell rulings [2019-10-04]: red sources you control
/// deal 2 more damage to opponents and their permanents, not to you or yours.
#[test]
fn torbran_adds_two_to_red_damage_against_opponents_only() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle},
    };
    use managym::state::game_object::{PlayerId, Target};

    let mut s = five_color_setup(&["Torbran, Thane of Red Fell", "Lightning Bolt", "Shock"]);
    s.force_permanent_on_battlefield(0, "Torbran, Thane of Red Fell");
    s.set_player_mana_pool(0, "RR");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(s.life(1), 15, "3 + 2");
    cast(&mut s, "Shock");
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    assert_eq!(s.life(0), 18, "no bonus to yourself");
}

#[test]
fn torbran_boosts_both_bolts_and_his_own_combat_damage() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::card_of,
        play::{attack_with, bolt},
    };

    let mut s = five_color_setup(&[
        "Torbran, Thane of Red Fell",
        "Lightning Bolt",
        "Giant Spider",
    ]);
    let torbran = s.force_permanent_on_battlefield(0, "Torbran, Thane of Red Fell");
    clear_summoning_sickness(&mut s, torbran);
    let spider = s.force_permanent_on_battlefield(1, "Giant Spider");
    let victim = card_of(&s, spider);
    let first = put_in_hand(&mut s, 0, "Lightning Bolt");
    bolt_player(&mut s, first, 1);
    assert_eq!(s.life(1), 15);
    bolt(&mut s, spider);
    settle(&mut s);
    assert_eq!(zone_of(&s, victim), Some(ZoneType::Graveyard));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, torbran);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!((s.life(0), s.life(1)), (20, 11));
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2);
}

#[test]
fn torbran_boosts_his_controllers_attacker_but_not_the_opposing_planeswalker() {
    use crate::support::{
        game::{clear_summoning_sickness, enter_battlefield, pin_top},
        play::attack_with,
    };

    let mut s = five_color_setup(&[
        "Chandra, Torch of Defiance",
        "Torbran, Thane of Red Fell",
        "Shivan Dragon",
    ]);
    let chandra = enter_battlefield(&mut s, "Chandra, Torch of Defiance");
    s.force_permanent_on_battlefield(1, "Torbran, Thane of Red Fell");
    let dragon = s.force_permanent_on_battlefield(1, "Shivan Dragon");
    clear_summoning_sickness(&mut s, dragon);
    pin_top(&mut s, &["Mountain"]);
    activate(&mut s, chandra, 0);
    settle(&mut s);
    assert_eq!(s.life(1), 18);

    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    attack_with(&mut s, dragon);
    s.advance_to_active_step(0, StepKind::Main);
    assert_eq!(s.life(0), 13);
    activate(&mut s, chandra, 2);
    assert!(s.choose_target(Target::Permanent(dragon)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Shivan Dragon"), [dragon]);
    assert_eq!(counters_of(&s, chandra, CounterKind::Loyalty), 2);
}

/// Torbran, Thane of Red Fell [2019-10-04]: divided damage is divided first and
/// then each amount gets +2.
#[test]
fn torbran_adds_two_to_each_amount_after_arc_trail_divides_damage() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle},
    };
    use managym::state::game_object::{PlayerId, Target};

    let mut s = five_color_setup(&["Torbran, Thane of Red Fell", "Arc Trail", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Torbran, Thane of Red Fell");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.set_player_mana_pool(0, "1R");
    cast(&mut s, "Arc Trail");
    assert!(s.choose_target(Target::Permanent(giant)));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert!(
        s.battlefield_permanents_named(1, "Hill Giant").is_empty(),
        "2 + 2 kills the 3/3"
    );
    assert_eq!(s.life(1), 17, "1 + 2");
}

/// Torbran, Thane of Red Fell [2019-10-04]: if all of the damage is
/// prevented, Torbran's added damage no longer applies.
#[test]
fn torbran_adds_nothing_when_all_the_damage_is_prevented() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{attack_with, cast, settle},
    };
    use managym::flow::turn::StepKind;
    for darkness in [false, true] {
        let mut s = five_color_setup(&["Torbran, Thane of Red Fell", "Gray Ogre", "Darkness"]);
        s.force_permanent_on_battlefield(0, "Torbran, Thane of Red Fell");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        if darkness {
            s.set_player_mana_pool(0, "B");
            cast(&mut s, "Darkness");
            settle(&mut s);
        }
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        s.advance_to_step(StepKind::EndOfCombat);
        assert_eq!(
            s.life(1),
            if darkness { 20 } else { 16 },
            "2 + 2 unless prevented"
        );
    }
}

/// Cranial Insertion 3912#q3: lethal damage is assigned without Torbran's
/// bonus (CR 510.1c), so a 3-power trampling Torbran puts 2 on a 2/2 blocker
/// and 1 on the player, and each of those hits is 2 higher (CR 614.1);
/// lifelink gains all 7.
#[test]
fn torbran_with_shadowspear_tramples_over_a_blocker_for_seven() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    let mut s = five_color_setup(&["Torbran, Thane of Red Fell", "Shadowspear", "Bear Cub"]);
    let torbran = s.force_permanent_on_battlefield(0, "Torbran, Thane of Red Fell");
    clear_summoning_sickness(&mut s, torbran);
    let spear = s.force_permanent_on_battlefield(0, "Shadowspear");
    let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
    let cub_card = s.game().permanent_object(cub).unwrap();
    s.set_player_mana_pool(0, "8");
    activate(&mut s, spear, 1);
    assert!(s.choose_target(Target::Permanent(torbran)));
    crate::support::play::spend_colorless(&mut s);
    settle(&mut s);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, torbran);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    while s.action_space().kind != ActionSpaceKind::Modal {
        s.pass_priority();
    }
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 2, .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, cub_card), Some(ZoneType::Graveyard));
    s.assert_life(1, 17);
    s.assert_life(0, 27);
}

/// Escape to the Wilds exiles the top five cards, lets you play them through
/// your next turn, and allows an extra land this turn.
#[test]
fn escape_to_the_wilds_exiles_five_and_allows_an_extra_land() {
    use crate::support::{game::pin_top, inspect::can_play_land, play::play_land};

    let mut s = five_color_setup(&["Escape to the Wilds", "Lightning Bolt"]);
    let escape = move_to_hand(&mut s, "Escape to the Wilds");
    let bolt = pin_top(&mut s, &["Lightning Bolt"])[0];
    let before = s.zone_size(0, ZoneType::Library);
    cast_card(&mut s, escape);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Exile), 5);
    assert_eq!(s.zone_size(0, ZoneType::Library), before - 5);
    play_land(&mut s, "Forest");
    play_land(&mut s, "Forest");
    let third = put_in_hand(&mut s, 0, "Forest");
    assert!(!can_play_land(&s, third));

    for (player, step, allowed) in [
        (1, StepKind::PostcombatMain, true),
        (0, StepKind::End, true),
        (0, StepKind::Main, false),
    ] {
        s.advance_to_active_step(player, step);
        s.set_player_mana_pool(0, "R");
        s.game_mut().scenario_refresh_priority().unwrap();
        if player == 1 {
            s.pass_priority();
        }
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        assert_eq!(can_cast(&s, bolt), allowed, "{step:?}");
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
    }
    assert_eq!(s.zone_size(0, ZoneType::Exile), 5);
}

/// Escape to the Wilds grants permission to play the exiled cards, not a new
/// timing: a land still needs a land play, and an unplayed card stays exiled.
#[test]
fn escape_to_the_wilds_keeps_normal_timing_and_unplayed_cards_stay_exiled() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{can_play_land, zone_of},
        play::{cast, play_land, settle},
    };
    use managym::state::{game_object::PlayerId, zone::ZoneType};

    let mut s = five_color_setup(&["Escape to the Wilds", "Forest"]);
    cast(&mut s, "Escape to the Wilds");
    settle(&mut s);
    let exiled = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Exile, PlayerId(0))
        .to_vec();
    assert_eq!(exiled.len(), 5);
    let land = exiled
        .iter()
        .copied()
        .find(|&c| can_play_land(&s, c))
        .expect("a land among the top five");
    // Escape grants one extra land play this turn; spend both.
    let hand_land = force_new_card_in_hand(&mut s, 0, "Forest");
    s.game_mut().scenario_refresh_priority().unwrap();
    play_land(&mut s, "Forest");
    let _ = hand_land;
    s.game_mut().scenario_refresh_priority().unwrap();
    play_land(&mut s, "Forest");
    // No land play remains, so the exiled land cannot be played.
    assert!(!can_play_land(&s, land));
    assert_eq!(zone_of(&s, land), Some(ZoneType::Exile));
}

#[test]
fn crucible_stomp_resolves_into_adventure_and_bonecrusher_punishes_targeting() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::permanent_of;
    use crate::support::inspect::zone_of;
    use crate::support::play::{cast, cast_card, cast_profile, pay_rest, resolve_top, settle};
    use managym::state::card::SpellProfile;
    use managym::state::game_object::PlayerId;
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Bonecrusher Giant", "Giant Growth", "Counterspell"]);
    let counter =
        crate::support::game::move_from_library(&mut s, 1, "Counterspell", ZoneType::Hand);
    let card = crate::support::game::move_to_hand(&mut s, "Bonecrusher Giant");
    cast_profile(&mut s, card, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pay_rest(&mut s);
    settle(&mut s);
    s.assert_life(1, 18);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    cast_card(&mut s, card);
    pay_rest(&mut s);
    settle(&mut s);
    let giant = permanent_of(&s, card).unwrap();
    let growth = cast(&mut s, "Giant Growth");
    assert!(s.choose_target(Target::Permanent(giant)));
    pay_rest(&mut s);
    let mut countered = s.clone();
    countered.pass_priority();
    cast_card(&mut countered, counter);
    let spell = crate::support::inspect::now(&countered, growth);
    assert!(countered.choose_target(Target::StackSpell(spell)));
    pay_rest(&mut countered);
    settle(&mut countered);
    countered.assert_life(0, 18);
    assert_eq!(countered.game().characteristics(giant).pt(), (4, 3));

    resolve_top(&mut s);
    s.assert_life(0, 18);
    assert_eq!(zone_of(&s, growth), Some(ZoneType::Stack));
    settle(&mut s);
}

#[test]
fn crucible_petty_theft_targets_only_opponents_nonland_permanents() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::card_of;
    use crate::support::inspect::offered_targets;
    use crate::support::inspect::zone_of;
    use crate::support::play::{cast_profile, pay_rest, settle};
    use managym::state::card::SpellProfile;
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Brazen Borrower", "Hill Giant"]);
    let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
    let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
    let card = crate::support::game::move_to_hand(&mut s, "Brazen Borrower");
    cast_profile(&mut s, card, SpellProfile::Adventure);
    assert!(!offered_targets(&s).contains(&Target::Permanent(mine)));
    let bounced = card_of(&s, theirs);
    assert!(s.choose_target(Target::Permanent(theirs)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, bounced), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
}

#[test]
fn crucible_mesmeric_glare_counters_a_three_mana_spell() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::top_spell;
    use crate::support::inspect::zone_of;
    use crate::support::play::{cast, cast_profile, pay_rest, settle};
    use managym::state::card::SpellProfile;
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Hypnotic Sprite", "Divination"]);
    let card =
        crate::support::game::move_from_library(&mut s, 1, "Hypnotic Sprite", ZoneType::Hand);
    let divination = cast(&mut s, "Divination");
    pay_rest(&mut s);
    let spell = top_spell(&s).object;
    s.pass_priority();
    cast_profile(&mut s, card, SpellProfile::Adventure);
    assert!(s.choose_target(Target::StackSpell(spell)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, divination), Some(ZoneType::Graveyard));
}

#[test]
fn crucible_stomp_stops_prevention_only_if_it_resolves() {
    use crate::support::game::{five_color_setup, move_card, move_to_hand};
    use crate::support::inspect::{card_of, permanent, zone_of};
    use crate::support::play::{cast, cast_profile, pay_rest, settle};
    use managym::state::{card::SpellProfile, game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Bonecrusher Giant", "Hill Giant", "Progenitus", "Pyroclasm"]);
    let hydra = s.force_permanent_on_battlefield(1, "Progenitus");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let stomp = move_to_hand(&mut s, "Bonecrusher Giant");
    cast_profile(&mut s, stomp, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Permanent(giant)));
    pay_rest(&mut s);

    let mut illegal = s.clone();
    let giant_card = card_of(&illegal, giant);
    move_card(&mut illegal, giant_card, ZoneType::Hand);
    settle(&mut illegal);
    assert_eq!(zone_of(&illegal, stomp), Some(ZoneType::Graveyard));
    cast(&mut illegal, "Pyroclasm");
    settle(&mut illegal);
    assert_eq!(permanent(&illegal, hydra).damage, 0);

    settle(&mut s);
    cast(&mut s, "Pyroclasm");
    settle(&mut s);
    assert_eq!(permanent(&s, hydra).damage, 2);
}

#[test]
fn crucible_bonecrusher_triggers_once_for_repeated_target() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand};
    use crate::support::play::{cast_card, pay_rest, settle};
    use managym::state::{
        ability::{Effect, ObjectSelector, TargetRequirement, TargetSpec},
        game_object::Target,
    };

    let mut s = five_color_setup(&["Bonecrusher Giant", "Hill Giant", "Lightning Bolt"]);
    let giant = s.force_permanent_on_battlefield(0, "Bonecrusher Giant");
    s.force_permanent_on_battlefield(0, "Hill Giant");
    let spell = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.game_mut().state[spell].spell_effects = (0..2)
        .map(|_| Effect::TargetClause {
            requirement: Box::new(TargetRequirement::one(TargetSpec::creature())),
            effects: vec![Effect::deal_damage(1, ObjectSelector::Target(None))],
        })
        .collect::<Vec<_>>()
        .into();
    cast_card(&mut s, spell);
    for _ in 0..2 {
        assert!(s.choose_target(Target::Permanent(giant)));
    }
    pay_rest(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    settle(&mut s);
    s.assert_life(0, 18);
}

#[test]
fn brazen_borrower_faces_require_enough_mana_and_a_legal_adventure_target() {
    use crate::support::play::cast_profiles;
    use managym::state::card::SpellProfile::{Adventure, Front};

    let mut s = five_color_unfunded_setup(&["Brazen Borrower", "Hill Giant"]);
    let borrower = move_to_hand(&mut s, "Brazen Borrower");
    s.force_permanent_on_battlefield(0, "Island");
    let mut without_target = s.clone();
    without_target.force_permanent_on_battlefield(0, "Island");
    assert!(cast_profiles(&mut without_target, borrower).is_empty());

    s.force_permanent_on_battlefield(1, "Hill Giant");
    assert!(cast_profiles(&mut s, borrower).is_empty());
    s.force_permanent_on_battlefield(0, "Island");
    assert_eq!(cast_profiles(&mut s, borrower), [Adventure]);
    s.force_permanent_on_battlefield(0, "Island");
    assert_eq!(cast_profiles(&mut s, borrower), [Front, Adventure]);
}

#[test]
fn crucible_thranduils_decree_counters_stomp_as_an_instant() {
    use crate::support::game::{five_color_setup, move_from_library, move_to_hand};
    use crate::support::inspect::{current_object, top_spell, zone_of};
    use crate::support::play::{cast_card, cast_profile, pay_rest, settle, target_opponent};
    use managym::state::{card::SpellProfile, game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Bonecrusher Giant", "Thranduil's Decree"]);
    let decree = move_from_library(&mut s, 1, "Thranduil's Decree", ZoneType::Hand);
    let giant = move_to_hand(&mut s, "Bonecrusher Giant");
    cast_profile(&mut s, giant, SpellProfile::Adventure);
    target_opponent(&mut s);
    pay_rest(&mut s);
    let stomp = top_spell(&s).object;
    s.pass_priority();
    cast_card(&mut s, decree);
    assert!(s.choose_target(Target::StackSpell(stomp)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Graveyard));
    assert_eq!(current_object(&s, giant).name, "Bonecrusher Giant");
    assert!(current_object(&s, giant).types.is_creature());
    s.assert_life(1, 20);
}

#[test]
fn mystic_sanctuary_enters_tapped_without_three_other_islands_and_untapped_returns_a_spell() {
    use crate::support::{
        game::{force_lands, plant_in_graveyard},
        inspect::{library_top, now, offered_targets, tapped},
        play::play_land,
    };
    use managym::state::game_object::Target;
    // Fewer than three other Islands: tapped, no trigger.
    let mut s = five_color_setup(&["Mystic Sanctuary", "Island", "Lightning Bolt"]);
    force_lands(&mut s, 0, "Island", 2);
    let sanctuary = play_land(&mut s, "Mystic Sanctuary");
    assert!(tapped(&s, sanctuary));
    assert_ne!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    // Three other Islands: untapped, and its trigger may stack an instant on the library.
    let mut s = five_color_setup(&["Mystic Sanctuary", "Island", "Lightning Bolt", "Gray Ogre"]);
    force_lands(&mut s, 0, "Island", 3);
    let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let sanctuary = play_land(&mut s, "Mystic Sanctuary");
    assert!(!tapped(&s, sanctuary));
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::GraveyardCard(now(&s, bolt))));
    assert!(!offered.contains(&Target::GraveyardCard(now(&s, ogre))));
    assert!(s.choose_target(Target::GraveyardCard(now(&s, bolt))));
    settle(&mut s);
    assert_eq!(library_top(&s, 0), now(&s, bolt));
}

#[test]
fn animating_faerie_bring_to_life_makes_a_noncreature_artifact_a_four_counter_creature() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::counters_of,
        play::{cast_profile, settle},
    };
    use managym::state::card::SpellProfile;
    let mut s = five_color_setup(&["Animating Faerie", "Sol Ring", "Gray Ogre"]);
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let faerie = move_to_hand(&mut s, "Animating Faerie");
    cast_profile(&mut s, faerie, SpellProfile::Adventure);
    let offered = crate::support::inspect::offered_targets(&s);
    assert!(offered.contains(&Target::Permanent(ring)));
    assert!(
        !offered.contains(&Target::Permanent(ogre)),
        "creatures are not noncreature artifacts"
    );
    assert!(s.choose_target(Target::Permanent(ring)));
    settle(&mut s);
    let c = s.game().characteristics(ring);
    assert!(c.types.is_creature() && c.types.is_artifact());
    assert_eq!(c.pt(), (4, 4));
    assert_eq!(counters_of(&s, ring, CounterKind::PlusOnePlusOne), 4);
}

/// Mystic Sanctuary ruling: its "when this land enters untapped" trigger still
/// resolves if the land is tapped in response (it was already put on the stack).
#[test]
fn mystic_sanctuary_trigger_still_resolves_after_it_is_tapped_in_response() {
    use crate::support::{
        game::{force_lands, plant_in_graveyard},
        inspect::{library_top, now},
        play::play_land,
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Mystic Sanctuary", "Island", "Lightning Bolt"]);
    force_lands(&mut s, 0, "Island", 3);
    let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    let sanctuary = play_land(&mut s, "Mystic Sanctuary");
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::GraveyardCard(now(&s, bolt))));
    s.game_mut().state.permanents[sanctuary]
        .as_mut()
        .unwrap()
        .tapped = true;
    settle(&mut s);
    assert_eq!(library_top(&s, 0), now(&s, bolt));
}

/// Mystic Sanctuary ruling: a land another effect puts onto the battlefield
/// tapped enters tapped even with three other Islands, so no trigger.
#[test]
fn mystic_sanctuary_put_onto_the_battlefield_tapped_stays_tapped_with_three_islands() {
    use crate::support::{
        game::{force_lands, pin_top},
        inspect::tapped,
    };
    let mut s = five_color_setup(&[
        "Lessons from Life",
        "Mystic Sanctuary",
        "Gray Ogre",
        "Island",
    ]);
    force_lands(&mut s, 0, "Island", 3);
    pin_top(&mut s, &["Gray Ogre", "Gray Ogre", "Gray Ogre"]);
    force_new_card_in_hand(&mut s, 0, "Mystic Sanctuary");
    let spell = force_new_card_in_hand(&mut s, 0, "Lessons from Life");
    s.set_player_mana_pool(0, "2UG");
    cast_card(&mut s, spell);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    assert_ne!(
        s.action_space().kind,
        ActionSpaceKind::ChooseTarget,
        "tapped entry has no untapped trigger"
    );
    settle(&mut s);
    let sanctuary = permanent_named(&s, "Mystic Sanctuary");
    assert!(tapped(&s, sanctuary));
}

/// Bring to Life rulings: the artifact is summoning-sick until controlled
/// since your turn began, the effect is indefinite, and a later base-P/T
/// effect (Ensoul Artifact) applies beneath the four counters.
#[test]
fn bring_to_life_is_indefinite_summoning_sick_and_layered_by_timestamp() {
    use crate::support::play::attack_with;
    use managym::state::card::SpellProfile;
    let mut s = five_color_setup(&["Animating Faerie", "Sol Ring", "Ensoul Artifact"]);
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let faerie = move_to_hand(&mut s, "Animating Faerie");
    crate::support::play::cast_profile(&mut s, faerie, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Permanent(ring)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ring).pt(), (4, 4));

    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    assert!(
        !s.action_space().actions.iter().any(|a| matches!(
            a,
            Action::DeclareAttacker { permanent: p, attack: Some(_), .. } if *p == ring
        )),
        "not controlled continuously since this turn began"
    );

    // Next own turn: still a creature (indefinite) and now able to attack.
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    assert!(s.game().characteristics(ring).types.is_creature());
    assert_eq!(s.game().characteristics(ring).pt(), (4, 4));
    attack_with(&mut s, ring);

    // A later effect that sets base P/T applies beneath the four counters.
    let ensoul = force_new_card_in_hand(&mut s, 0, "Ensoul Artifact");
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.set_player_mana_pool(0, "1U");
    cast_card(&mut s, ensoul);
    assert!(s.choose_target(Target::Permanent(ring)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ring).pt(), (9, 9));
}

/// Animating Faerie ruling: an Equipment turned into a creature stops being
/// attached (CR 301.5c, 704.5n). A countered Adventure spell goes to the
/// graveyard, not exile (CR 715.4).
#[test]
fn animating_faerie_unattaches_animated_equipment_and_countered_goes_to_the_graveyard() {
    use crate::support::{
        game::move_to_hand,
        inspect::{now, zone_of},
        play::{cast_card, cast_profile, settle},
    };
    use managym::state::{card::SpellProfile, game_object::AttachmentTarget};
    let mut s = five_color_setup(&["Animating Faerie", "Swiftfoot Boots", "Gray Ogre", "Cancel"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let boots = s.force_permanent_on_battlefield(0, "Swiftfoot Boots");
    let ogre_card = crate::support::inspect::card_of(&s, ogre);
    s.game_mut().state.permanents[boots]
        .as_mut()
        .unwrap()
        .attached_to = Some(AttachmentTarget::Permanent(ogre_card));
    let root = s.snapshot();
    let faerie = move_to_hand(&mut s, "Animating Faerie");
    cast_profile(&mut s, faerie, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Permanent(boots)));
    settle(&mut s);
    let c = s.game().characteristics(boots);
    assert!(c.types.is_creature());
    assert!(s.game().state.permanents[boots]
        .as_ref()
        .unwrap()
        .attached_to
        .is_none());
    // Countered: the card goes to the graveyard.
    s.restore(&root);
    let faerie = move_to_hand(&mut s, "Animating Faerie");
    let cancel = put_in_hand(&mut s, 1, "Cancel");
    cast_profile(&mut s, faerie, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Permanent(boots)));
    crate::support::play::spend_colorless(&mut s);
    s.pass_priority();
    cast_card(&mut s, cancel);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, faerie)), Some(ZoneType::Graveyard));
}

#[test]
fn edgewall_innkeeper_draws_for_creature_spells_that_have_an_adventure_only() {
    use crate::support::{
        game::{move_to_hand, response_priority_setup},
        play::cast_profile,
    };
    use managym::state::card::SpellProfile;

    let hand_after = |name: &str, profile: SpellProfile| {
        let mut s = response_priority_setup(&["Edgewall Innkeeper", name, "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Edgewall Innkeeper");
        s.set_player_mana_pool(0, "2UURR");
        let card = move_to_hand(&mut s, name);
        let before = s.zone_size(0, ZoneType::Hand);
        cast_profile(&mut s, card, profile);
        settle(&mut s);
        s.zone_size(0, ZoneType::Hand) as i32 - before as i32
    };
    // The cast card leaves the hand; only the creature spell draws.
    assert_eq!(hand_after("Most Decrepit Old Bird", SpellProfile::Front), 0);
    assert_eq!(
        hand_after("Most Decrepit Old Bird", SpellProfile::Adventure),
        -1
    );
    assert_eq!(hand_after("Gray Ogre", SpellProfile::Front), -1);
}

/// Ruling 2019-10-04: Edgewall Innkeeper's trigger resolves before the
/// creature spell that caused it, which is still on the stack.
#[test]
fn edgewall_innkeeper_draws_before_the_spell_that_triggered_it_resolves() {
    use crate::support::{
        game::{move_to_hand, response_priority_setup},
        play::{cast_profile, resolve_top},
    };
    use managym::state::card::SpellProfile;

    let mut s =
        response_priority_setup(&["Edgewall Innkeeper", "Most Decrepit Old Bird", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Edgewall Innkeeper");
    s.set_player_mana_pool(0, "2UURR");
    let bird = move_to_hand(&mut s, "Most Decrepit Old Bird");
    let before = s.zone_size(0, ZoneType::Hand);
    cast_profile(&mut s, bird, SpellProfile::Front);
    assert_eq!(s.zone_size(0, ZoneType::Hand), before - 1);
    resolve_top(&mut s);
    assert_eq!(
        s.zone_size(0, ZoneType::Hand),
        before,
        "the trigger drew first"
    );
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "the spell is still on the stack"
    );
}

#[test]
fn faerie_guidemother_gift_exiles_on_an_adventure_and_the_creature_casts_from_exile() {
    use crate::support::game::{five_color_setup, move_to_hand};
    use crate::support::play::{cast_profile, pay_rest};
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&["Faerie Guidemother", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = move_to_hand(&mut s, "Faerie Guidemother");
    cast_profile(&mut s, card, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 3));
    assert!(s
        .game()
        .characteristics(ogre)
        .keywords
        .has(managym::state::card::Keyword::Flying));
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert!(castable(&mut s, card));
    cast_card(&mut s, card);
    pay_rest(&mut s);
    settle(&mut s);
    let guide = permanent_of(&s, card).expect("creature face on battlefield");
    assert_eq!(s.game().characteristics(guide).pt(), (1, 1));
}

#[test]
fn faerie_guidemother_countered_adventure_goes_to_the_graveyard_without_permission() {
    use crate::support::game::{five_color_setup, move_from_library, move_to_hand};
    use crate::support::inspect::now;
    use crate::support::play::{cast_profile, pay_rest};
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&["Faerie Guidemother", "Counterspell", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let counter = move_from_library(&mut s, 1, "Counterspell", ZoneType::Hand);
    let card = move_to_hand(&mut s, "Faerie Guidemother");
    cast_profile(&mut s, card, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    s.pass_priority();
    cast_card(&mut s, counter);
    let spell = now(&s, card);
    assert!(s.choose_target(Target::StackSpell(spell)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert!(!castable(&mut s, card));
}

#[test]
fn faerie_guidemother_fizzled_adventure_goes_to_the_graveyard_without_permission() {
    use crate::support::game::{five_color_setup, move_from_library, move_to_hand};
    use crate::support::play::{cast_profile, pay_rest};
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&["Faerie Guidemother", "Lightning Bolt", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = move_to_hand(&mut s, "Faerie Guidemother");
    cast_profile(&mut s, card, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    s.pass_priority();
    let bolt = move_from_library(&mut s, 1, "Lightning Bolt", ZoneType::Hand);
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert!(!castable(&mut s, card));
}

#[test]
fn lucky_clover_copies_an_adventure_without_a_cast_grant_for_the_creature() {
    use crate::support::game::{five_color_setup, move_to_hand};
    use crate::support::play::{cast_profile, pay_rest};
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&["Faerie Guidemother", "Lucky Clover", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Lucky Clover");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = move_to_hand(&mut s, "Faerie Guidemother");
    cast_profile(&mut s, card, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    settle(&mut s);
    // Original + copy both resolved: +2/+1 twice.
    assert_eq!(s.game().characteristics(ogre).pt(), (6, 4));
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert_eq!(
        s.zone_size(0, ZoneType::Exile),
        1,
        "the copy ceases to exist instead of lingering in exile"
    );
}

/// CR 707.10c: Lucky Clover's copy may choose a new target; the original
/// keeps its own.
#[test]
fn lucky_clover_copy_may_be_retargeted_onto_another_creature() {
    use crate::support::game::{five_color_setup, move_to_hand};
    use crate::support::play::{cast_profile, pay_rest, resolve_top};
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&["Faerie Guidemother", "Lucky Clover", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Lucky Clover");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let other = s.force_permanent_on_battlefield(1, "Gray Ogre");
    assert_ne!(ogre, other);
    let card = move_to_hand(&mut s, "Faerie Guidemother");
    cast_profile(&mut s, card, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(
        s.choose_target(Target::Permanent(other)),
        "the copy is offered new targets"
    );
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 3));
    assert_eq!(s.game().characteristics(other).pt(), (4, 3));
}

/// An untargeted Adventure is copied with no target choice, so the copy
/// resolves as a second instance.
#[test]
fn lucky_clover_copies_an_untargeted_adventure() {
    use crate::support::game::{five_color_setup, move_to_hand};
    use crate::support::play::{cast_profile, pay_rest};
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&["Beanstalk Giant", "Lucky Clover", "Forest"]);
    s.force_permanent_on_battlefield(0, "Lucky Clover");
    let lands = s.battlefield_permanents_named(0, "Forest").len();
    let card = move_to_hand(&mut s, "Beanstalk Giant");
    cast_profile(&mut s, card, SpellProfile::Adventure);
    pay_rest(&mut s);
    // Take the first offered land for each search (never decline or pass).
    for _ in 0..40 {
        let space = s.action_space();
        if space.kind == managym::agent::action::ActionSpaceKind::Priority
            && s.game().state.stack_objects.is_empty()
        {
            break;
        }
        let pick = space
            .actions
            .iter()
            .position(|a| !matches!(a, Action::PassPriority { .. } | Action::Decline { .. }))
            .or_else(|| space.actions.iter().position(|_| true))
            .unwrap();
        s.step_action(pick);
    }
    assert_eq!(
        s.battlefield_permanents_named(0, "Forest").len(),
        lands + 2,
        "original and copy each fetched a basic land"
    );
}

/// Lucky Clover's copy is created and resolves even when the original
/// Adventure spell is countered while the trigger is still on the stack.
#[test]
fn lucky_clover_copy_resolves_even_if_the_original_adventure_is_countered() {
    use crate::support::game::{five_color_setup, move_to_hand};
    use crate::support::inspect::{now, zone_of};
    use crate::support::play::{cast_card, cast_profile, pay_rest};
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&[
        "Faerie Guidemother",
        "Lucky Clover",
        "Gray Ogre",
        "Counterspell",
    ]);
    s.force_permanent_on_battlefield(0, "Lucky Clover");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let counter =
        crate::support::game::move_from_library(&mut s, 1, "Counterspell", ZoneType::Hand);
    let card = move_to_hand(&mut s, "Faerie Guidemother");
    cast_profile(&mut s, card, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    // Lucky Clover's trigger is above the Adventure; the opponent counters
    // the Adventure before the copy exists.
    s.pass_priority();
    cast_card(&mut s, counter);
    let original = now(&s, card);
    assert!(s.choose_target(Target::StackSpell(original)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(
        s.game().characteristics(ogre).pt(),
        (4, 3),
        "only the copy resolved: +2/+1 once"
    );
}

#[test]
fn lucky_clover_ignores_the_creature_face_of_an_adventurer() {
    use crate::support::game::{five_color_setup, move_to_hand};
    use crate::support::inspect::now;
    use crate::support::play::{cast_profile, pay_rest};
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&["Faerie Guidemother", "Lucky Clover"]);
    s.force_permanent_on_battlefield(0, "Lucky Clover");
    let card = move_to_hand(&mut s, "Faerie Guidemother");
    cast_profile(&mut s, card, SpellProfile::Front);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(
        zone_of(&s, now(&s, card)),
        Some(ZoneType::Battlefield),
        "the creature spell resolves with no copy trigger in between"
    );
}

#[test]
fn fae_of_wishes_granted_fetches_a_noncreature_outside_the_game_and_exiles() {
    use crate::support::game::{deck, Scenario};
    use crate::support::inspect::{hand, offered_cards};
    use crate::support::play::{cast_profile, pay_rest, resolve_top};
    use managym::state::{
        card::SpellProfile,
        game_object::PlayerId,
        player::{DecklistDisclosure, ManaPayment},
    };

    let mut s = Scenario::with_sideboards(
        deck(&[("Island", 36), ("Fae of Wishes", 4)]),
        deck(&[("Island", 40)]),
        deck(&[("Opt", 1), ("Gray Ogre", 1)]),
        deck(&[]),
        71,
    );
    s.game_mut().state.disclosure = DecklistDisclosure::Closed;
    s.advance_to_active_step(0, StepKind::Main);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "3U");
    let fae = force_new_card_in_hand(&mut s, 0, "Fae of Wishes");
    cast_profile(&mut s, fae, SpellProfile::Adventure);
    pay_rest(&mut s);
    resolve_top(&mut s);
    let names: Vec<_> = offered_cards(&s)
        .into_iter()
        .map(|c| s.game().state[c].name.to_string())
        .collect();
    assert_eq!(names, ["Opt"]);
    let opt = offered_cards(&s)[0];
    select_card(&mut s, opt);
    settle(&mut s);
    assert_eq!(zone_of(&s, opt), Some(ZoneType::Hand));
    assert!(hand(&s, 0).contains(&opt));
    let exiled: Vec<_> = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Exile, PlayerId(0))
        .iter()
        .map(|&c| s.game().state[c].name.to_string())
        .collect();
    assert_eq!(exiled, ["Fae of Wishes"]);
}

#[test]
fn fae_of_wishes_granted_cannot_fetch_a_revealed_companion_creature() {
    use crate::support::game::{deck, Scenario};
    use crate::support::inspect::offered_cards;
    use crate::support::play::{cast_profile, pay_rest, resolve_top};
    use managym::state::{
        card::SpellProfile,
        game_object::PlayerId,
        player::{DecklistDisclosure, ManaPayment},
    };

    let mut s = Scenario::opening_with_sideboards(
        deck(&[("Island", 36), ("Fae of Wishes", 4)]),
        deck(&[("Island", 40)]),
        deck(&[("Jegantha, the Wellspring", 1), ("Opt", 1)]),
        deck(&[]),
        71,
    );
    s.game_mut().state.disclosure = DecklistDisclosure::Closed;
    choose(&mut s, |action| matches!(action, Action::SelectCard { .. }));
    s.keep_opening_hands();
    let declared = s.game().state.players[0].companion.unwrap();
    s.advance_to_active_step(0, StepKind::Main);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "3U");
    let fae = force_new_card_in_hand(&mut s, 0, "Fae of Wishes");
    cast_profile(&mut s, fae, SpellProfile::Adventure);
    pay_rest(&mut s);
    resolve_top(&mut s);
    let names: Vec<_> = offered_cards(&s)
        .into_iter()
        .map(|c| s.game().state[c].name.to_string())
        .collect();
    assert_eq!(names, ["Opt"]);
    choose(&mut s, |action| {
        !matches!(action, Action::SelectCard { .. })
    });
    settle(&mut s);
    assert_eq!(s.game().state.players[0].companion, Some(declared));
    let outside: Vec<_> =
        managym::agent::observation::Observation::for_player(s.game(), PlayerId(0))
            .agent_sideboard
            .into_iter()
            .map(|card| card.name)
            .collect();
    assert_eq!(outside, ["Jegantha, the Wellspring", "Opt"]);
}

#[test]
fn fae_of_wishes_returns_to_hand_by_discarding_two_cards() {
    use crate::support::game::{five_color_setup, move_to_hand};
    use crate::support::inspect::hand;

    let mut s = five_color_setup(&["Fae of Wishes", "Gray Ogre", "Opt"]);
    let fae = s.force_permanent_on_battlefield(0, "Fae of Wishes");
    let fae_card = crate::support::inspect::card_of(&s, fae);
    move_to_hand(&mut s, "Gray Ogre");
    move_to_hand(&mut s, "Opt");
    let hand_before = hand(&s, 0).len();
    activate(&mut s, fae, 0);
    for _ in 0..2 {
        if s.action_space().kind != ActionSpaceKind::Priority {
            choose(&mut s, |action| matches!(action, Action::SelectCard { .. }));
        }
    }
    settle(&mut s);
    assert_eq!(zone_of(&s, fae_card), Some(ZoneType::Hand));
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2);
    assert_eq!(hand(&s, 0).len(), hand_before - 2 + 1);
}

#[test]
fn cauldron_familiar_drains_on_entering_and_returns_by_sacrificing_a_food() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::play::{activate_card, cast, pay_rest, settle};

    let mut s = five_color_setup(&["Cauldron Familiar", "Unlucky Cabbage Merchant"]);
    let card = plant_in_graveyard(&mut s, 0, "Cauldron Familiar");
    // Without a Food the graveyard ability is not offered.
    assert!(!castable(&mut s, card));
    cast(&mut s, "Unlucky Cabbage Merchant");
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
    let life = (s.life(0), s.life(1));
    activate_card(&mut s, card, 0);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(permanent_of(&s, card).is_some());
    assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
    assert_eq!((s.life(0), s.life(1)), (life.0 + 1, life.1 - 1));
}

#[test]
fn feasting_troll_king_makes_foods_only_when_cast_from_hand_and_recurs_with_three() {
    use crate::support::game::five_color_setup;
    use crate::support::play::{activate_card, cast, pay_rest, settle};

    let mut s = five_color_setup(&["Feasting Troll King", "Bake into a Pie"]);
    let king = cast(&mut s, "Feasting Troll King");
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 3);
    // Bake into a Pie kills our own king and adds a fourth Food.
    cast(&mut s, "Bake into a Pie");
    let target = permanent_of(&s, king).unwrap();
    assert!(s.choose_target(Target::Permanent(target)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, king), Some(ZoneType::Graveyard));
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 4);
    activate_card(&mut s, king, 0);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(permanent_of(&s, king).is_some());
    // Three Foods paid; the recurred king was not cast, so no new Foods.
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
}

#[test]
fn feasting_troll_king_makes_foods_even_if_removed_before_trigger_resolves() {
    use crate::support::{
        game::{five_color_setup, move_card},
        play::{cast, pay_rest, resolve_top, settle},
    };

    let mut s = five_color_setup(&["Feasting Troll King"]);
    let king = cast(&mut s, "Feasting Troll King");
    pay_rest(&mut s);
    resolve_top(&mut s);
    move_card(&mut s, king, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 3);
}

#[test]
fn feasting_troll_king_does_not_recur_with_only_two_foods() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::play::{cast, pay_rest, settle};

    let mut s = five_color_setup(&[
        "Feasting Troll King",
        "Unlucky Cabbage Merchant",
        "Bake into a Pie",
    ]);
    let king = plant_in_graveyard(&mut s, 0, "Feasting Troll King");
    cast(&mut s, "Unlucky Cabbage Merchant");
    pay_rest(&mut s);
    settle(&mut s);
    assert!(!castable(&mut s, king));
}

#[test]
fn murderous_rider_goes_to_the_library_bottom_and_swift_end_costs_two_life() {
    use crate::support::game::five_color_setup;
    use crate::support::play::{cast_profile, pay_rest};
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&["Murderous Rider", "Lightning Bolt", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let rider = move_to_hand(&mut s, "Murderous Rider");
    cast_profile(&mut s, rider, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.life(0), 18);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert_eq!(zone_of(&s, rider), Some(ZoneType::Exile));
    cast_card(&mut s, rider);
    pay_rest(&mut s);
    settle(&mut s);
    let body = permanent_of(&s, rider).expect("creature cast from exile");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(body)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, rider), Some(ZoneType::Library));
}

#[test]
fn order_of_midnight_alter_fate_returns_only_a_creature_from_your_graveyard() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::play::{cast_profile, pay_rest};
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&["Order of Midnight", "Gray Ogre", "Lightning Bolt"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    let card = move_to_hand(&mut s, "Order of Midnight");
    cast_profile(&mut s, card, SpellProfile::Adventure);
    assert_eq!(
        crate::support::inspect::offered_targets(&s),
        vec![Target::GraveyardCard(ogre)]
    );
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
}

#[test]
fn realm_cloaked_giant_cast_off_spares_giants() {
    use crate::support::game::five_color_setup;
    use crate::support::play::{cast_profile, pay_rest};
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&["Realm-Cloaked Giant", "Gray Ogre", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Hill Giant");
    let card = move_to_hand(&mut s, "Realm-Cloaked Giant");
    cast_profile(&mut s, card, SpellProfile::Adventure);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Hill Giant").len(), 1);
}

#[test]
fn rimrock_knight_boulder_rush_adds_power_only() {
    use crate::support::game::five_color_setup;
    use crate::support::play::{cast_profile, pay_rest};
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&["Rimrock Knight", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let base = s.game().characteristics(ogre).pt();
    let card = move_to_hand(&mut s, "Rimrock Knight");
    cast_profile(&mut s, card, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (base.0 + 2, base.1));
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
}

#[test]
fn shepherd_of_the_flock_usher_to_safety_returns_a_permanent_you_control() {
    use crate::support::game::five_color_setup;
    use crate::support::play::{cast_profile, pay_rest};
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&["Shepherd of the Flock", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre_card = crate::support::inspect::card_of(&s, ogre);
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = move_to_hand(&mut s, "Shepherd of the Flock");
    cast_profile(&mut s, card, SpellProfile::Adventure);
    let offered = crate::support::inspect::offered_targets(&s);
    assert!(offered.contains(&Target::Permanent(ogre)));
    assert!(!offered.contains(&Target::Permanent(theirs)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Hand));
    assert!(castable(&mut s, card));
}

#[test]
fn beanstalk_giant_counts_lands_and_fertile_footsteps_fetches_an_untapped_basic() {
    use crate::support::game::five_color_setup;
    use crate::support::play::{cast_profile, pay_rest};
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&["Beanstalk Giant", "Forest"]);
    s.force_permanent_on_battlefield(0, "Forest");
    let giant = s.force_permanent_on_battlefield(0, "Beanstalk Giant");
    let lands = |s: &crate::support::game::Scenario| {
        s.game()
            .state
            .permanents
            .iter()
            .flatten()
            .filter(|p| p.controller == PlayerId(0) && s.game().state[p.object].types.is_land())
            .count() as i32
    };
    let before = lands(&s);
    assert_eq!(s.game().characteristics(giant).pt(), (before, before));
    let card = move_to_hand(&mut s, "Beanstalk Giant");
    cast_profile(&mut s, card, SpellProfile::Adventure);
    pay_rest(&mut s);
    pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::LookAndSelect,
    );
    let forest = library_card(&s, 0, "Forest");
    select_card(&mut s, forest);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert_eq!(lands(&s), before + 1);
    assert_eq!(
        s.game().characteristics(giant).pt(),
        (before + 1, before + 1)
    );
}

/// CR 604.3: Beanstalk Giant's size is defined in every zone.
#[test]
fn beanstalk_giant_counts_lands_in_every_zone() {
    use crate::support::game::{force_new_card_in_hand, plant_in_graveyard};

    let mut s = five_color_setup(&["Beanstalk Giant", "Forest", "Island"]);
    let in_hand = force_new_card_in_hand(&mut s, 0, "Beanstalk Giant");
    let in_graveyard = plant_in_graveyard(&mut s, 0, "Beanstalk Giant");
    s.force_permanent_on_battlefield(0, "Forest");
    s.force_permanent_on_battlefield(0, "Island");
    let lands = s
        .game()
        .state
        .permanents
        .iter()
        .flatten()
        .filter(|p| p.controller == PlayerId(0) && s.game().state[p.object].types.is_land())
        .count() as i32;
    assert!(lands >= 2);
    assert_eq!(s.game().object_pt(in_hand), (lands, lands));
    assert_eq!(s.game().object_pt(in_graveyard), (lands, lands));
}

/// A creature spell cast as a copy of Feasting Troll King was cast, so the
/// copy's enters-the-battlefield ability triggers.
#[test]
fn a_cast_clone_of_feasting_troll_king_makes_its_foods() {
    use crate::support::game::five_color_setup;
    use crate::support::play::{cast_clone_as, enter_and_settle};

    let mut s = five_color_setup(&["Feasting Troll King", "Clone"]);
    let king = enter_and_settle(&mut s, "Feasting Troll King");
    assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
    let king = permanent_of(&s, king).unwrap();
    cast_clone_as(&mut s, king);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 3);
}

/// Fae of Wishes' return-to-hand ability works only from the battlefield.
#[test]
fn fae_of_wishes_cannot_return_itself_from_hand() {
    use crate::support::game::{five_color_setup, move_to_hand};
    use crate::support::inspect::can_activate_card;

    let mut s = five_color_setup(&["Fae of Wishes", "Island", "Gray Ogre"]);
    let card = move_to_hand(&mut s, "Fae of Wishes");
    assert!(!can_activate_card(&s, card));
}

/// Once Upon a Time is free only as the first spell its caster has cast this
/// game (CR 601.2b); a second cast must pay {1}{G}.
#[test]
fn once_upon_a_time_is_free_only_as_the_first_spell_cast() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, castable_with_pool, settle},
    };
    let mut s = five_color_unfunded_setup(&["Once Upon a Time", "Lightning Bolt"]);
    let once = force_new_card_in_hand(&mut s, 0, "Once Upon a Time");
    let again = force_new_card_in_hand(&mut s, 0, "Once Upon a Time");
    assert!(castable_with_pool(&mut s, "", once));
    cast_card(&mut s, once);
    settle(&mut s);
    assert!(!castable_with_pool(&mut s, "", again));
    assert!(castable_with_pool(&mut s, "1G", again));
}

/// Lovestruck Beast can attack only while its controller controls a 1/1 creature,
/// checked live when attackers are declared (CR 508.1c), including its own 1/1 size.
#[test]
fn lovestruck_beast_attacks_only_while_a_one_one_creature_is_controlled() {
    use crate::support::game::clear_summoning_sickness;
    use managym::{agent::action::Action, flow::turn::StepKind};
    let offers_attack = |s: &Scenario, beast| {
        s.action_space().actions.iter().any(|a| {
            matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == beast)
        })
    };
    for (partner, expect) in [
        (None, false),
        (Some("Savannah Lions"), false),
        (Some("Llanowar Elves"), true),
    ] {
        let mut s = five_color_setup(&["Lovestruck Beast", "Savannah Lions", "Llanowar Elves"]);
        let beast = s.force_permanent_on_battlefield(0, "Lovestruck Beast");
        clear_summoning_sickness(&mut s, beast);
        if let Some("Savannah Lions") = partner {
            // A 2/1 is not a 1/1.
            s.force_permanent_on_battlefield(0, "Savannah Lions");
        }
        if let Some("Llanowar Elves") = partner {
            s.force_permanent_on_battlefield(0, "Llanowar Elves");
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        assert_eq!(offers_attack(&s, beast), expect, "{partner:?}");
    }
}

/// Ruling: once Lovestruck Beast is attacking it stays attacking even if the
/// controller no longer controls a 1/1 creature (CR 506.4a).
#[test]
fn lovestruck_beast_stays_attacking_after_the_one_one_leaves() {
    use crate::support::{
        game::{clear_summoning_sickness, move_card},
        inspect::card_of,
        play::{attack_with, settle},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};
    let mut s = five_color_setup(&["Lovestruck Beast", "Llanowar Elves"]);
    let beast = s.force_permanent_on_battlefield(0, "Lovestruck Beast");
    clear_summoning_sickness(&mut s, beast);
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, beast);
    let object = card_of(&s, elves);
    move_card(&mut s, object, ZoneType::Graveyard);
    settle(&mut s);
    let combat = s.game().state.combat.as_ref().unwrap();
    assert!(combat.attackers().any(|id| id == beast));
}

/// Ruling: Lovestruck Beast shrunk to 1/1 is itself a 1/1 creature, so it may
/// attack with no other 1/1 around (CR 508.1c).
#[test]
fn lovestruck_beast_reduced_to_one_one_can_attack_alone() {
    use crate::support::game::{clear_summoning_sickness, set_counters};
    use managym::{agent::action::Action, flow::turn::StepKind, state::permanent::CounterKind};
    let mut s = five_color_setup(&["Lovestruck Beast"]);
    let beast = s.force_permanent_on_battlefield(0, "Lovestruck Beast");
    clear_summoning_sickness(&mut s, beast);
    set_counters(&mut s, beast, CounterKind::MinusOneMinusOne, 4);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    assert!(s.action_space().actions.iter().any(|a| {
        matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == beast)
    }));
}

fn questing_beast_cohort(extra: &[&str]) -> (Scenario, managym::state::game_object::PermanentId) {
    let mut names = vec!["Questing Beast"];
    names.extend_from_slice(extra);
    let mut s = five_color_setup(&names);
    let beast = s.force_permanent_on_battlefield(0, "Questing Beast");
    crate::support::game::clear_summoning_sickness(&mut s, beast);
    (s, beast)
}

fn questing_beast_attack(s: &mut Scenario, beast: managym::state::game_object::PermanentId) {
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    crate::support::play::attack_with(s, beast);
}

/// CR 615.12: combat damage dealt by creatures its controller controls can't
/// be prevented, so a shield counter does not save a blocker from deathtouch.
#[test]
fn questing_beast_combat_damage_ignores_shield_counters() {
    let (mut s, beast) = questing_beast_cohort(&["Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    crate::support::game::set_counters(&mut s, giant, CounterKind::Shield, 1);
    questing_beast_attack(&mut s, beast);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    choose(&mut s, |a| {
        matches!(
            a,
            Action::DeclareBlocker {
                attacker: Some(_),
                ..
            }
        )
    });
    s.advance_to_step(StepKind::EndOfCombat);
    assert_eq!(s.battlefield_permanents_named(1, "Hill Giant").len(), 0);
}

/// Scope: only combat damage. Noncombat damage stays preventable.
#[test]
fn questing_beast_leaves_noncombat_damage_preventable() {
    let (mut s, _) = questing_beast_cohort(&["Hill Giant", "Lightning Bolt"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    crate::support::game::set_counters(&mut s, giant, CounterKind::Shield, 1);
    s.set_player_mana_pool(0, "R");
    let bolt = crate::support::game::force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Hill Giant").len(), 1);
}

/// Daunt (power 2 or less can't block) and ruling 4: with no planeswalker
/// to target, the trigger does nothing while the player takes the damage.
#[test]
fn questing_beast_is_not_blocked_by_small_creatures_and_hits_the_player() {
    let (mut s, beast) = questing_beast_cohort(&["Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    questing_beast_attack(&mut s, beast);
    s.advance_to_step(StepKind::EndOfCombat);
    settle(&mut s);
    assert_eq!(s.game().state.players[1].life, 16);
}

/// Robber of the Rich exiles the defender's top card only when they hold more
/// cards in hand, and the card is castable in any turn a Rogue attacked.
#[test]
fn robber_of_the_rich_exiles_only_when_defender_has_more_cards() {
    use crate::support::game::{
        clear_summoning_sickness, combat_priority_setup, force_new_card_in_hand, pin_library_top,
    };
    use crate::support::inspect::zone_of;
    use crate::support::play::{attack_with, pass_until};
    use managym::agent::action::ActionSpaceKind;
    use managym::state::zone::ZoneType;

    for (extra, exiled) in [(0, false), (2, true)] {
        let mut s = combat_priority_setup(&["Robber of the Rich", "Gray Ogre"]);
        let robber = s.force_permanent_on_battlefield(0, "Robber of the Rich");
        clear_summoning_sickness(&mut s, robber);
        for _ in 0..extra {
            force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        }
        let top = pin_library_top(&mut s, 1, &["Gray Ogre", "Gray Ogre"]);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, robber);
        for _ in 0..6 {
            if s.action_space().kind != ActionSpaceKind::Priority {
                break;
            }
            s.pass_priority();
        }
        assert_eq!(
            zone_of(&s, top[0]) == Some(ZoneType::Exile),
            exiled,
            "extra cards in hand = {extra}"
        );
    }
}

/// Oracle ruling: the damage Questing Beast deals to the planeswalker is not
/// combat damage, so a shield counter on the planeswalker still prevents it.
#[test]
fn questing_beast_damage_to_the_planeswalker_is_preventable_noncombat_damage() {
    use crate::support::game::set_counters;
    let (mut s, beast) = questing_beast_cohort(&["Jace, the Mind Sculptor"]);
    let jace = s.force_permanent_on_battlefield(1, "Jace, the Mind Sculptor");
    set_counters(&mut s, jace, CounterKind::Loyalty, 3);
    set_counters(&mut s, jace, CounterKind::Shield, 1);
    questing_beast_attack(&mut s, beast);
    s.advance_to_step(StepKind::CombatDamage);
    for _ in 0..4 {
        if s.choose_target(Target::Permanent(jace)) {
            break;
        }
        s.pass_priority();
    }
    settle(&mut s);
    assert_eq!(s.game().state.players[1].life, 16);
    assert_eq!(counters_of(&s, jace, CounterKind::Loyalty), 3);
    assert_eq!(counters_of(&s, jace, CounterKind::Shield), 0);
}

/// Oracle ruling: once a power-3-or-greater creature has blocked Questing
/// Beast, lowering that creature's power does not unblock it.
#[test]
fn questing_beast_stays_blocked_when_the_blockers_power_drops() {
    use crate::support::game::until_end_of_turn;
    let (mut s, beast) = questing_beast_cohort(&["Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    questing_beast_attack(&mut s, beast);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    choose(&mut s, |a| {
        matches!(
            a,
            Action::DeclareBlocker {
                attacker: Some(_),
                ..
            }
        )
    });
    until_end_of_turn(&mut s, giant, Modification::pump(-2, 0));
    s.advance_to_step(StepKind::EndOfCombat);
    settle(&mut s);
    assert_eq!(s.game().state.players[1].life, 20);
}

/// Pin `top` on the defender's library, give the defender two extra cards and
/// attack with Robber of the Rich; the trigger has resolved on return.
fn robber_attacks(
    top: &[&str],
    attack_walker: bool,
) -> (
    Scenario,
    managym::state::game_object::PermanentId,
    Vec<ObjectId>,
) {
    use crate::support::game::{combat_priority_setup, pin_library_top};
    let mut names = vec![
        "Robber of the Rich",
        "Gray Ogre",
        "Craw Wurm",
        "Jace, the Mind Sculptor",
    ];
    names.extend_from_slice(top);
    let mut s = combat_priority_setup(&names);
    let robber = s.force_permanent_on_battlefield(0, "Robber of the Rich");
    crate::support::game::clear_summoning_sickness(&mut s, robber);
    for _ in 0..2 {
        force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    }
    let jace = attack_walker.then(|| {
        let j = s.force_permanent_on_battlefield(1, "Jace, the Mind Sculptor");
        crate::support::game::set_counters(&mut s, j, CounterKind::Loyalty, 3);
        j
    });
    let cards = pin_library_top(&mut s, 1, top);
    let walker = jace.map(|j| permanent_of_walker(&s, j));
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
        let index = s.action_space().actions.iter().position(|a| match a {
            Action::DeclareAttacker {
                permanent,
                attack: Some(target),
                ..
            } => {
                *permanent == robber
                    && matches!(
                        (target, walker),
                        (managym::state::game_object::AttackTarget::Permanent(o), Some(w)) if *o == w
                    ) == attack_walker
            }
            _ => false,
        });
        match index {
            Some(i) => s.step_action(i),
            None => s.decline_attack(),
        }
    }
    for _ in 0..6 {
        if s.action_space().kind != ActionSpaceKind::Priority {
            break;
        }
        if zone_of(&s, cards[0]) == Some(ZoneType::Exile) {
            break;
        }
        s.pass_priority();
    }
    (s, robber, cards)
}

fn permanent_of_walker(s: &Scenario, walker: managym::state::game_object::PermanentId) -> ObjectId {
    crate::support::inspect::permanent(s, walker).object
}

/// Oracle ruling: the exiled card keeps its normal timing, with any-color mana.
#[test]
fn robber_of_the_rich_exiled_card_keeps_its_timing() {
    let (mut s, _, cards) = robber_attacks(&["Divination", "Gray Ogre"], false);
    assert_eq!(zone_of(&s, cards[0]), Some(ZoneType::Exile));
    s.set_player_mana_pool(0, "RRR");
    assert!(
        !can_cast(&s, cards[0]),
        "a sorcery waits for the main phase"
    );
    s.advance_to_phase(managym::flow::turn::PhaseKind::PostcombatMain);
    s.set_player_mana_pool(0, "RRR");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        can_cast(&s, cards[0]),
        "castable after combat with any-color mana"
    );
}

/// Oracle rulings: the Rogue may have left combat or the battlefield and the
/// card is still castable that turn; a land is never playable.
#[test]
fn robber_of_the_rich_card_is_castable_after_the_rogue_leaves_but_lands_are_not_playable() {
    for (top, castable) in [("Lightning Bolt", true), ("Forest", false)] {
        let (mut s, robber, cards) = robber_attacks(&[top, "Gray Ogre"], false);
        assert_eq!(zone_of(&s, cards[0]), Some(ZoneType::Exile));
        let card = crate::support::inspect::card_of(&s, robber);
        crate::support::play::move_and_settle(&mut s, card, ZoneType::Graveyard);
        s.set_player_mana_pool(0, "5");
        assert_eq!(can_cast(&s, cards[0]), castable, "{top}");
        assert!(!crate::support::inspect::can_play_land(&s, cards[0]));
    }
}

/// Oracle ruling: an Adventure cast with Robber of the Rich lets the thief,
/// not the owner, cast the creature from exile later.
#[test]
fn robber_of_the_rich_adventure_creature_is_cast_by_the_thief() {
    use managym::state::card::SpellProfile;
    let (mut s, _, cards) = robber_attacks(&["Giant Killer", "Gray Ogre"], false);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let wurm_card = crate::support::inspect::card_of(&s, wurm);
    s.set_player_mana_pool(0, "RRRR");
    crate::support::play::cast_profile(&mut s, cards[0], SpellProfile::Adventure);
    let _ = s.choose_target(Target::Permanent(wurm));
    crate::support::play::pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, wurm_card), Some(ZoneType::Graveyard));
    let exiled = crate::support::inspect::now(&s, cards[0]);
    assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
    s.advance_to_phase(managym::flow::turn::PhaseKind::PostcombatMain);
    s.set_player_mana_pool(0, "W");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, exiled));
    cast_card(&mut s, exiled);
    crate::support::play::pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Giant Killer").len(), 1);
}

/// Oracle ruling: when Robber attacks a planeswalker, its controller is the
/// defending player whose hand size is compared.
#[test]
fn robber_of_the_rich_attacking_a_planeswalker_compares_its_controllers_hand() {
    let (s, _, cards) = robber_attacks(&["Gray Ogre", "Gray Ogre"], true);
    assert_eq!(zone_of(&s, cards[0]), Some(ZoneType::Exile));
}

/// Oracle ruling: the permission is per-turn on attacking with a Rogue, even
/// after Robber leaves the battlefield.
#[test]
fn robber_of_the_rich_permission_returns_when_another_rogue_attacks_later() {
    let (mut s, robber, cards) = robber_attacks(&["Lightning Bolt", "Faerie Mastermind"], false);
    let card = crate::support::inspect::card_of(&s, robber);
    crate::support::play::move_and_settle(&mut s, card, ZoneType::Graveyard);
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Draw);
    s.set_player_mana_pool(0, "5");
    assert!(!can_cast(&s, cards[0]), "no Rogue has attacked this turn");
    let second = s.force_permanent_on_battlefield(0, "Faerie Mastermind");
    crate::support::game::clear_summoning_sickness(&mut s, second);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    crate::support::play::attack_with(&mut s, second);
    s.set_player_mana_pool(0, "5");
    assert!(can_cast(&s, cards[0]));
    let before = s.life(1);
    cast_card(&mut s, cards[0]);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    crate::support::play::pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.life(1), before - 3);
    assert_eq!(zone_of(&s, cards[0]), Some(ZoneType::Graveyard));
}

/// Oracle ruling: the trigger does nothing if the defender no longer has more
/// cards in hand as it resolves.
#[test]
fn robber_of_the_rich_does_nothing_when_the_hand_shrinks_before_resolution() {
    use crate::support::game::{clear_hand, combat_priority_setup, pin_library_top};
    let mut s = combat_priority_setup(&["Robber of the Rich", "Gray Ogre"]);
    let robber = s.force_permanent_on_battlefield(0, "Robber of the Rich");
    crate::support::game::clear_summoning_sickness(&mut s, robber);
    for _ in 0..2 {
        force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    }
    let top = pin_library_top(&mut s, 1, &["Gray Ogre"]);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    crate::support::play::attack_with(&mut s, robber);
    assert!(!crate::support::inspect::stack_text(&s).is_empty());
    clear_hand(&mut s, 1);
    for _ in 0..6 {
        if s.action_space().kind != ActionSpaceKind::Priority {
            break;
        }
        s.pass_priority();
    }
    assert_ne!(zone_of(&s, top[0]), Some(ZoneType::Exile));
}

/// Ruling 2019-10-04: Questing Beast stops only prevention effects, so a
/// damage replacement (Gratuitous Violence doubling) still applies to its
/// combat damage, CR 615.12 vs 614.1.
#[test]
fn questing_beast_combat_damage_is_still_doubled_by_a_replacement_effect() {
    let (mut s, beast) = questing_beast_cohort(&["Gratuitous Violence"]);
    s.force_permanent_on_battlefield(0, "Gratuitous Violence");
    s.game_mut().scenario_refresh_priority().unwrap();
    questing_beast_attack(&mut s, beast);
    s.advance_to_step(StepKind::EndOfCombat);
    settle(&mut s);
    assert_eq!(s.game().state.players[1].life, 12);
}

/// Scope: another creature its controller controls also deals combat damage
/// that can't be prevented, CR 615.12.
#[test]
fn questing_beast_makes_other_creatures_you_control_unpreventable() {
    let (mut s, _) = questing_beast_cohort(&["Hill Giant"]);
    let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
    crate::support::game::clear_summoning_sickness(&mut s, mine);
    let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
    crate::support::game::set_counters(&mut s, theirs, CounterKind::Shield, 1);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    crate::support::play::attack_with(&mut s, mine);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    choose(&mut s, |a| {
        matches!(
            a,
            Action::DeclareBlocker {
                attacker: Some(_),
                ..
            }
        )
    });
    s.advance_to_step(StepKind::EndOfCombat);
    assert_eq!(s.battlefield_permanents_named(1, "Hill Giant").len(), 0);
}

/// Negative scope: it protects only creatures its controller controls; an
/// opponent's creature's combat damage can still be prevented.
#[test]
fn questing_beast_does_not_stop_prevention_of_an_opponents_combat_damage() {
    let (mut s, _) = questing_beast_cohort(&["Hill Giant"]);
    let blocker = s.force_permanent_on_battlefield(0, "Hill Giant");
    crate::support::game::clear_summoning_sickness(&mut s, blocker);
    crate::support::game::set_counters(&mut s, blocker, CounterKind::Shield, 1);
    let attacker = s.force_permanent_on_battlefield(1, "Hill Giant");
    crate::support::game::clear_summoning_sickness(&mut s, attacker);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    crate::support::play::attack_with(&mut s, attacker);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    choose(&mut s, |a| {
        matches!(
            a,
            Action::DeclareBlocker {
                attacker: Some(_),
                ..
            }
        )
    });
    s.advance_to_step(StepKind::EndOfCombat);
    assert_eq!(counters_of(&s, blocker, CounterKind::Shield), 0);
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
}

/// Ruling 2019-10-04: the card Robber of the Rich exiles is exiled face up,
/// so both seats see it by name in exile.
#[test]
fn robber_of_the_rich_exiles_the_card_face_up_for_both_seats() {
    use crate::support::game::{
        clear_summoning_sickness, combat_priority_setup, force_new_card_in_hand, pin_library_top,
    };
    use crate::support::play::attack_with;
    use managym::agent::observation::Observation;

    let mut s = combat_priority_setup(&["Robber of the Rich", "Gray Ogre", "Giant Spider"]);
    let robber = s.force_permanent_on_battlefield(0, "Robber of the Rich");
    clear_summoning_sickness(&mut s, robber);
    for _ in 0..2 {
        force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    }
    pin_library_top(&mut s, 1, &["Giant Spider", "Gray Ogre"]);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, robber);
    for _ in 0..6 {
        if s.action_space().kind != ActionSpaceKind::Priority {
            break;
        }
        s.pass_priority();
    }
    for viewer in [PlayerId(0), PlayerId(1)] {
        let obs = Observation::for_player(s.game(), viewer);
        let cards = if viewer == PlayerId(1) {
            &obs.agent_cards
        } else {
            &obs.opponent_cards
        };
        let exiled: Vec<_> = cards
            .iter()
            .filter(|c| c.zone == ZoneType::Exile && c.characteristics.name == "Giant Spider")
            .collect();
        assert_eq!(exiled.len(), 1, "viewer {viewer:?} sees the exiled card");
        assert!(!exiled[0].face_down, "viewer {viewer:?}");
    }
}

mod rankle_master_of_pranks {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        play::{attack_with, choose_mode, pass_until, settle},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};

    #[test]
    fn the_life_and_draw_mode_affects_each_player() {
        let mut s = combat_priority_setup(&["Rankle, Master of Pranks"]);
        let rankle = s.force_permanent_on_battlefield(0, "Rankle, Master of Pranks");
        clear_summoning_sickness(&mut s, rankle);
        let lives = [
            s.game().state.players[0].life,
            s.game().state.players[1].life,
        ];
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, rankle);
        s.advance_to_step(StepKind::CombatDamage);
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 1);
        settle(&mut s);
        assert_eq!(s.game().state.players[0].life, lives[0] - 1);
        assert_eq!(s.game().state.players[1].life, lives[1] - 3 - 1);
    }

    use crate::support::{game::force_new_card_in_hand, inspect::zone_of};
    use managym::{
        agent::action::{Action, ActionSpaceKind as Kind},
        state::{
            game_object::{ObjectId, PlayerId},
            zone::ZoneType,
        },
    };

    /// Rankle attacks into an opponent with a Spider, with one extra card in
    /// each hand, and stops at the mode choice.
    fn at_modes() -> (crate::support::game::Scenario, ObjectId, ObjectId) {
        let mut s =
            combat_priority_setup(&["Rankle, Master of Pranks", "Gray Ogre", "Giant Spider"]);
        let rankle = s.force_permanent_on_battlefield(0, "Rankle, Master of Pranks");
        clear_summoning_sickness(&mut s, rankle);
        let mine = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let theirs = force_new_card_in_hand(&mut s, 1, "Giant Spider");
        force_new_card_in_hand(&mut s, 0, "Giant Spider");
        force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, rankle);
        s.advance_to_step(StepKind::CombatDamage);
        pass_until(&mut s, Kind::Modal);
        (s, mine, theirs)
    }

    fn decline(s: &mut crate::support::game::Scenario) {
        let i = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::Decline { .. }))
            .unwrap();
        s.step_action(i);
    }

    /// Ruling 2019-10-04: you may choose zero modes.
    #[test]
    fn choosing_zero_modes_does_nothing() {
        let (mut s, mine, theirs) = at_modes();
        let lives = [
            s.game().state.players[0].life,
            s.game().state.players[1].life,
        ];
        decline(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, mine), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, theirs), Some(ZoneType::Hand));
        assert_eq!(s.game().state.players[0].life, lives[0]);
        assert_eq!(s.game().state.players[1].life, lives[1]);
    }

    /// Ruling 2019-10-04: a mode cannot be chosen twice, and the chosen modes
    /// are offered only while unchosen ones remain.
    #[test]
    fn a_chosen_mode_is_not_offered_again() {
        let (mut s, _, _) = at_modes();
        choose_mode(&mut s, 1);
        let again = s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::ChooseMode { mode: 1, .. }));
        assert!(!again);
    }

    /// Ruling 2019-10-04: the first mode is a simultaneous hidden discard
    /// (the turn player picks first, then the other player, then both cards
    /// are discarded together).
    #[test]
    fn each_player_picks_a_discard_before_either_card_is_discarded() {
        let (mut s, mine, theirs) = at_modes();
        choose_mode(&mut s, 0);
        decline(&mut s);
        pass_until(&mut s, Kind::LookAndSelect);
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        crate::support::play::select_card(&mut s, mine);
        // The opponent now chooses; nothing has been discarded yet.
        assert_eq!(zone_of(&s, mine), Some(ZoneType::Hand));
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        crate::support::play::select_card(&mut s, theirs);
        settle(&mut s);
        assert_eq!(zone_of(&s, mine), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, theirs), Some(ZoneType::Graveyard));
    }

    /// Rulings 2019-10-04: chosen modes run in printed order, each completely
    /// before the next, and a mode is performed even when some players are
    /// unaffected (here the opponent controls no creature to sacrifice).
    #[test]
    fn modes_run_in_printed_order_discard_before_sacrifice() {
        let (mut s, mine, theirs) = at_modes();
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 2);
        pass_until(&mut s, Kind::LookAndSelect);
        // Discard (printed first) is asked before the sacrifice.
        assert_eq!(zone_of(&s, mine), Some(ZoneType::Hand));
        assert_eq!(
            s.battlefield_permanents_named(0, "Rankle, Master of Pranks")
                .len(),
            1
        );
        crate::support::play::select_card(&mut s, mine);
        crate::support::play::select_card(&mut s, theirs);
        settle(&mut s);
        // The sacrifice mode still ran: Rankle is the turn player's only
        // creature and the opponent has none to sacrifice.
        assert_eq!(zone_of(&s, mine), Some(ZoneType::Graveyard));
        assert!(s
            .battlefield_permanents_named(0, "Rankle, Master of Pranks")
            .is_empty());
    }

    /// Ruling 2019-10-04: players choose creatures to sacrifice in turn
    /// order and all chosen creatures are sacrificed at once.
    #[test]
    fn sacrifice_mode_lets_each_player_pick_before_any_creature_is_sacrificed() {
        let mut s =
            combat_priority_setup(&["Rankle, Master of Pranks", "Gray Ogre", "Giant Spider"]);
        let rankle = s.force_permanent_on_battlefield(0, "Rankle, Master of Pranks");
        clear_summoning_sickness(&mut s, rankle);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let spider = s.force_permanent_on_battlefield(1, "Giant Spider");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        let (ogre, spider) = (
            crate::support::inspect::card_of(&s, ogre),
            crate::support::inspect::card_of(&s, spider),
        );
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, rankle);
        s.advance_to_step(StepKind::CombatDamage);
        pass_until(&mut s, Kind::Modal);
        choose_mode(&mut s, 2);
        pass_until(&mut s, Kind::LookAndSelect);
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        crate::support::play::select_card(&mut s, ogre);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Battlefield));
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        crate::support::play::select_card(&mut s, spider);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, spider), Some(ZoneType::Graveyard));
    }
}

mod food_cards {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, counters_of, zone_of},
        play::{activate, enter_and_settle, settle},
    };
    use managym::state::{permanent::CounterKind, zone::ZoneType};

    fn foods(s: &crate::support::game::Scenario) -> usize {
        s.battlefield_permanents_named(0, "Food Token").len()
    }

    #[test]
    fn gilded_goose_makes_food_and_sacrifices_it_for_mana() {
        let mut s = five_color_setup(&["Gilded Goose"]);
        enter_and_settle(&mut s, "Gilded Goose");
        assert_eq!(foods(&s), 1);
        let goose = s.battlefield_permanents_named(0, "Gilded Goose")[0];
        crate::support::game::clear_summoning_sickness(&mut s, goose);
        s.set_player_mana_pool(0, "");
        let second = crate::support::game::move_to_hand(&mut s, "Gilded Goose");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            crate::support::inspect::can_cast(&s, second),
            "the first Goose pays {{G}} by sacrificing its Food"
        );
    }

    #[test]
    fn gilded_goose_pays_for_food_with_its_second_ability() {
        let mut s = five_color_setup(&["Gilded Goose"]);
        enter_and_settle(&mut s, "Gilded Goose");
        let goose = s.battlefield_permanents_named(0, "Gilded Goose")[0];
        crate::support::game::clear_summoning_sickness(&mut s, goose);
        activate(&mut s, goose, 0);
        settle(&mut s);
        assert_eq!(foods(&s), 2);
    }

    #[test]
    fn witch_s_oven_makes_two_foods_for_toughness_four_or_more() {
        let mut s = five_color_setup(&["Witch's Oven", "Gray Ogre", "Serra Angel"]);
        let oven = s.force_permanent_on_battlefield(0, "Witch's Oven");
        s.force_permanent_on_battlefield(0, "Serra Angel");
        activate(&mut s, oven, 0);
        settle(&mut s);
        assert_eq!(foods(&s), 2, "Serra Angel has toughness 4");
    }

    #[test]
    fn witch_s_oven_makes_one_food_for_a_small_creature() {
        let mut s = five_color_setup(&["Witch's Oven", "Gray Ogre", "Serra Angel"]);
        let oven = s.force_permanent_on_battlefield(0, "Witch's Oven");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        activate(&mut s, oven, 0);
        settle(&mut s);
        assert_eq!(foods(&s), 1);
    }

    #[test]
    fn trail_of_crumbs_makes_food_when_it_enters() {
        let mut s = five_color_setup(&["Trail of Crumbs"]);
        enter_and_settle(&mut s, "Trail of Crumbs");
        assert_eq!(foods(&s), 1);
    }

    #[test]
    fn trail_of_crumbs_pays_one_to_take_a_permanent_from_the_top_two() {
        use crate::support::{game::pin_top, play::select_card};
        use managym::agent::action::{Action, ActionSpaceKind};
        let mut s = five_color_setup(&["Trail of Crumbs", "Lightning Bolt", "Gray Ogre"]);
        enter_and_settle(&mut s, "Trail of Crumbs");
        let top = pin_top(&mut s, &["Lightning Bolt", "Gray Ogre"]);
        let food = s.battlefield_permanents_named(0, "Food Token")[0];
        s.set_player_mana_pool(0, "3");
        activate(&mut s, food, 0);
        // Both players pass to resolve the Food ability, then pay the Trail's {1}.
        s.step_action(0);
        s.step_action(0);
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        s.step_action(0);
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        let offered: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::SelectCard { object, .. } => Some(*object),
                _ => None,
            })
            .collect();
        assert!(offered.contains(&top[1]), "Gray Ogre is a permanent card");
        assert!(!offered.contains(&top[0]), "Lightning Bolt is not");
        select_card(&mut s, top[1]);
        settle(&mut s);
        assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Library));
    }

    /// Ruling 2019-10-04: the {1} is paid once per trigger; it cannot be paid again
    /// to look at more cards.
    #[test]
    fn trail_of_crumbs_cannot_pay_one_repeatedly_to_see_more_cards() {
        use crate::support::{game::pin_top, play::select_card};
        use managym::agent::action::{Action, ActionSpaceKind};
        let mut s = five_color_setup(&[
            "Trail of Crumbs",
            "Lightning Bolt",
            "Gray Ogre",
            "Hill Giant",
        ]);
        enter_and_settle(&mut s, "Trail of Crumbs");
        let top = pin_top(&mut s, &["Lightning Bolt", "Gray Ogre", "Hill Giant"]);
        let food = s.battlefield_permanents_named(0, "Food Token")[0];
        s.set_player_mana_pool(0, "3");
        activate(&mut s, food, 0);
        s.step_action(0);
        s.step_action(0);
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        s.step_action(0);
        let offered: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::SelectCard { object, .. } => Some(*object),
                _ => None,
            })
            .collect();
        assert!(
            !offered.contains(&top[2]),
            "only the top two cards are looked at"
        );
        select_card(&mut s, top[1]);
        settle(&mut s);
        assert_ne!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        assert_eq!(zone_of(&s, top[2]), Some(ZoneType::Library));
    }

    #[test]
    fn wicked_wolf_fights_and_grows_by_sacrificing_food() {
        let mut s = five_color_setup(&["Wicked Wolf", "Gilded Goose", "Gray Ogre"]);
        enter_and_settle(&mut s, "Gilded Goose");
        let bears = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let bears_card = card_of(&s, bears);
        crate::support::play::enter_until_target(&mut s, "Wicked Wolf");
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(bears)));
        settle(&mut s);
        let wolf = s.battlefield_permanents_named(0, "Wicked Wolf")[0];
        assert_eq!(zone_of(&s, bears_card), Some(ZoneType::Graveyard));
        assert_eq!(foods(&s), 1);
        activate(&mut s, wolf, 0);
        settle(&mut s);
        assert_eq!(counters_of(&s, wolf, CounterKind::PlusOnePlusOne), 1);
        assert_eq!(foods(&s), 0);
    }

    /// Ruling 2019-10-04: the sacrifice ability can be activated any number of
    /// times while the fight is on the stack, even when the Wolf is already tapped.
    #[test]
    fn wicked_wolf_can_grow_repeatedly_while_its_fight_is_on_the_stack() {
        use managym::agent::action::ActionSpaceKind;
        let mut s = five_color_setup(&["Wicked Wolf", "Gilded Goose", "Hill Giant"]);
        enter_and_settle(&mut s, "Gilded Goose");
        let goose = s.battlefield_permanents_named(0, "Gilded Goose")[0];
        crate::support::game::clear_summoning_sickness(&mut s, goose);
        activate(&mut s, goose, 0);
        settle(&mut s);
        assert_eq!(foods(&s), 2);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        crate::support::play::cast(&mut s, "Wicked Wolf");
        crate::support::play::spend_colorless(&mut s);
        s.pass_priority();
        s.pass_priority();
        crate::support::play::pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(giant)));
        let wolf = s.battlefield_permanents_named(0, "Wicked Wolf")[0];
        for _ in 0..2 {
            activate(&mut s, wolf, 0);
            crate::support::play::select_cost_cards(&mut s);
        }
        settle(&mut s);
        assert_eq!(counters_of(&s, wolf, CounterKind::PlusOnePlusOne), 2);
        assert_eq!(foods(&s), 0);
    }

    /// Ruling 2019-10-04: an illegal target means the fight does not happen, and
    /// without the Wolf on the battlefield the target neither deals nor takes
    /// damage.
    #[test]
    fn wicked_wolf_does_not_fight_an_illegal_target_or_without_the_wolf() {
        use managym::state::{game_object::Target, zone::ZoneType};
        for wolf_leaves in [false, true] {
            let mut s = five_color_setup(&["Wicked Wolf", "Hill Giant"]);
            let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
            let giant_card = card_of(&s, giant);
            let wolf_card = crate::support::play::enter_until_target(&mut s, "Wicked Wolf");
            assert!(s.choose_target(Target::Permanent(giant)));
            if wolf_leaves {
                crate::support::game::move_card(&mut s, wolf_card, ZoneType::Graveyard);
            } else {
                crate::support::game::until_end_of_turn(
                    &mut s,
                    giant,
                    crate::support::game::protection(
                        managym::state::card::SourceQuality::Everything,
                    ),
                );
            }
            settle(&mut s);
            let giant_now = crate::support::inspect::now(&s, giant_card);
            assert_eq!(zone_of(&s, giant_now), Some(ZoneType::Battlefield));
            assert_eq!(s.game().state.permanents[giant].as_ref().unwrap().damage, 0);
            if !wolf_leaves {
                let wolf = s.battlefield_permanents_named(0, "Wicked Wolf")[0];
                assert_eq!(s.game().state.permanents[wolf].as_ref().unwrap().damage, 0);
            }
        }
    }

    /// Ruling 2019-10-04: no player may act between announcing Witch's Oven and
    /// sacrificing the creature, so the sacrifice is chosen inside the activation.
    #[test]
    fn witch_s_oven_chooses_its_sacrifice_before_anyone_can_respond() {
        use managym::agent::action::ActionSpaceKind;
        let mut s = five_color_setup(&["Witch's Oven", "Gray Ogre", "Serra Angel"]);
        let oven = s.force_permanent_on_battlefield(0, "Witch's Oven");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Serra Angel");
        activate(&mut s, oven, 0);
        assert_ne!(s.action_space().kind, ActionSpaceKind::Priority);
        assert_eq!(s.action_space().player.unwrap().0, 0);
        assert!(foods(&s) == 0, "nothing has resolved yet");
        crate::support::play::select_cost_cards(&mut s);
        settle(&mut s);
        assert_eq!(foods(&s), 1);
    }
}

/// Oracle ruling 2020-08-07 (Pentad Prism): Sunburst counts the colors of mana
/// actually spent, not the colors it may be treated as. Casting Pentad Prism
/// with Robber of the Rich's any-color permission, `RR` makes one counter and
/// `RU` makes two.
#[test]
fn robber_of_the_rich_any_color_mana_does_not_change_the_colors_sunburst_counts() {
    use managym::state::permanent::CounterKind;

    for (pool, expected) in [("RR", 1), ("RU", 2)] {
        let (mut s, _, cards) = robber_attacks(&["Pentad Prism", "Gray Ogre"], false);
        assert_eq!(zone_of(&s, cards[0]), Some(ZoneType::Exile));
        s.advance_to_phase(managym::flow::turn::PhaseKind::PostcombatMain);
        s.set_player_mana_pool(0, pool);
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, cards[0]);
        crate::support::play::pay_rest(&mut s);
        settle(&mut s);
        let prism = s.battlefield_permanents_named(0, "Pentad Prism")[0];
        let counters = s.game().state.permanents[prism]
            .as_ref()
            .unwrap()
            .counter_count(CounterKind::Charge);
        assert_eq!(counters, expected, "{pool}");
    }
}

const OKO: &str = "Oko, Thief of Crowns";

/// +2: create a Food token.
#[test]
fn oko_plus_two_creates_a_food() {
    let mut s = five_color_setup(&[OKO]);
    let walker = planeswalker_with_loyalty(&mut s, OKO, 4);
    activate(&mut s, walker, 0);
    settle(&mut s);
    let food = permanent_named(&s, "Food Token");
    assert!(s.game().characteristics(food).types.is_artifact());
    assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 6);
}

/// +1 turns a Food into a 3/3 green Elk creature that is no longer an
/// artifact and has lost its abilities (Oko ruling 2019-10-04).
#[test]
fn oko_plus_one_makes_a_food_a_vanilla_green_elk() {
    let mut s = five_color_setup(&[OKO]);
    let walker = planeswalker_with_loyalty(&mut s, OKO, 4);
    let food = s
        .game_mut()
        .create_token("token.food", PlayerId(0))
        .unwrap();
    activate(&mut s, walker, 1);
    assert!(s.choose_target(Target::Permanent(food)));
    settle(&mut s);
    let c = s.game().characteristics(food);
    assert!(c.types.is_creature());
    assert!(!c.types.is_artifact());
    assert_eq!(c.subtypes.as_slice(), ["Elk"]);
    assert_eq!((c.power, c.toughness), (3, 3));
}

/// +1 on a creature overwrites its base power and toughness and creature
/// types; it also loses its abilities, so a keyword creature loses flying.
#[test]
fn oko_plus_one_strips_a_creatures_abilities_and_types() {
    let mut s = five_color_setup(&[OKO, "Serra Angel"]);
    let walker = planeswalker_with_loyalty(&mut s, OKO, 4);
    let flyer = s.force_permanent_on_battlefield(1, "Serra Angel");
    activate(&mut s, walker, 1);
    assert!(s.choose_target(Target::Permanent(flyer)));
    settle(&mut s);
    let c = s.game().characteristics(flyer);
    assert_eq!((c.power, c.toughness), (3, 3));
    assert_eq!(c.subtypes.as_slice(), ["Elk"]);
    assert!(!c.keywords.has(managym::state::card::Keyword::Flying));
}

/// Oko's +1 overwrites colors with green and leaves supertypes alone, so a
/// Legendary creature stays Legendary (Oko ruling 2019-10-04).
#[test]
fn oko_plus_one_makes_a_legendary_creature_green_and_keeps_legendary() {
    use managym::state::mana::{Color, Colors};
    let mut s = five_color_setup(&[OKO, "Griselbrand"]);
    let walker = planeswalker_with_loyalty(&mut s, OKO, 4);
    let demon = s.force_permanent_on_battlefield(1, "Griselbrand");
    assert!(s.game().characteristics(demon).is_legendary);
    activate(&mut s, walker, 1);
    assert!(s.choose_target(Target::Permanent(demon)));
    settle(&mut s);
    let c = s.game().characteristics(demon);
    assert_eq!(c.colors, Colors::from_iter([Color::Green]));
    assert!(c.is_legendary);
    assert_eq!((c.power, c.toughness), (3, 3));
}

/// Oko's -5 exchange lasts indefinitely: it survives the turn ending, and
/// pumping the stolen creature above power 3 afterward does not undo it
/// (Oko ruling 2019-10-04).
#[test]
fn oko_minus_five_exchange_persists_past_cleanup_and_a_pump_above_three() {
    let mut s = five_color_setup(&[OKO, "Gray Ogre", "Hill Giant"]);
    let walker = planeswalker_with_loyalty(&mut s, OKO, 5);
    let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
    let small = s.force_permanent_on_battlefield(1, "Gray Ogre");
    activate(&mut s, walker, 2);
    assert!(s.choose_target(Target::Permanent(mine)));
    assert!(s.choose_target(Target::Permanent(small)));
    settle(&mut s);
    crate::support::game::set_counters(&mut s, small, CounterKind::PlusOnePlusOne, 3);
    s.advance_to_active_step(1, StepKind::Main);
    assert!(s.game().characteristics(small).power > 3);
    assert_eq!(permanent(&s, mine).controller, PlayerId(1));
    assert_eq!(permanent(&s, small).controller, PlayerId(0));
}

/// −5 exchanges an artifact or creature you control with an opponent's
/// creature of power 3 or less; a bigger creature isn't a legal target.
#[test]
fn oko_minus_five_exchanges_for_a_small_creature_only() {
    let mut s = five_color_setup(&[OKO, "Gray Ogre", "Serra Angel", "Hill Giant"]);
    let walker = planeswalker_with_loyalty(&mut s, OKO, 5);
    let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
    let small = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let big = s.force_permanent_on_battlefield(1, "Serra Angel");
    activate(&mut s, walker, 2);
    assert!(s.choose_target(Target::Permanent(mine)));
    let offered = crate::support::inspect::offered_targets(&s);
    assert!(offered.contains(&Target::Permanent(small)));
    assert!(!offered.contains(&Target::Permanent(big)));
    assert!(s.choose_target(Target::Permanent(small)));
    settle(&mut s);
    assert_eq!(permanent(&s, mine).controller, PlayerId(1));
    assert_eq!(permanent(&s, small).controller, PlayerId(0));
}

/// CR 608.2b: if the opponent's creature grows past power 3 in response, the
/// -5 target is illegal on resolution and nothing is exchanged.
#[test]
fn oko_minus_five_fizzles_when_the_target_is_pumped_above_three_in_response() {
    let mut s = five_color_setup(&[OKO, "Gray Ogre", "Hill Giant"]);
    let walker = planeswalker_with_loyalty(&mut s, OKO, 5);
    let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
    let small = s.force_permanent_on_battlefield(1, "Gray Ogre");
    activate(&mut s, walker, 2);
    assert!(s.choose_target(Target::Permanent(mine)));
    assert!(s.choose_target(Target::Permanent(small)));
    crate::support::game::set_counters(&mut s, small, CounterKind::PlusOnePlusOne, 3);
    assert!(s.game().characteristics(small).power > 3);
    settle(&mut s);
    assert_eq!(permanent(&s, mine).controller, PlayerId(0));
    assert_eq!(permanent(&s, small).controller, PlayerId(1));
}

/// Oko's +1 lasts indefinitely: it survives Oko leaving and the turn ending
/// (Oko rulings 2019-10-04).
#[test]
fn oko_effect_outlasts_oko_and_the_turn() {
    let mut s = five_color_setup(&[OKO, "Serra Angel"]);
    let walker = planeswalker_with_loyalty(&mut s, OKO, 5);
    let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
    activate(&mut s, walker, 1);
    assert!(s.choose_target(Target::Permanent(angel)));
    settle(&mut s);
    let card = crate::support::inspect::card_of(&s, walker);
    crate::support::play::move_and_settle(&mut s, card, ZoneType::Graveyard);
    s.advance_to_active_step(1, StepKind::Main);
    let c = s.game().characteristics(angel);
    assert_eq!((c.power, c.toughness), (3, 3));
    assert_eq!(c.subtypes.as_slice(), ["Elk"]);
}

/// Damage stays marked until end of turn, so lowering toughness with Oko's +1
/// makes nonlethal damage lethal (Oko ruling 2019-10-04).
#[test]
fn oko_toughness_change_makes_marked_damage_lethal() {
    let mut s = five_color_setup(&[OKO, "Serra Angel"]);
    let walker = planeswalker_with_loyalty(&mut s, OKO, 4);
    let angel = s.force_permanent_on_battlefield(1, "Serra Angel");
    s.game_mut().state.permanents[angel]
        .as_mut()
        .unwrap()
        .damage = 3;
    activate(&mut s, walker, 1);
    assert!(s.choose_target(Target::Permanent(angel)));
    settle(&mut s);
    s.assert_zone_size(1, ZoneType::Graveyard, 1);
}

/// Oko may target a land that is only temporarily a creature; the Elk effect
/// outlasts the animation (Oko ruling 2019-10-04).
#[test]
fn oko_makes_a_temporarily_animated_land_a_permanent_elk() {
    use crate::support::{game::clear_summoning_sickness, play::animate_land};
    let mut s = five_color_setup(&[OKO, "Mishra's Factory"]);
    let walker = planeswalker_with_loyalty(&mut s, OKO, 4);
    let factory = s.force_permanent_on_battlefield(0, "Mishra's Factory");
    clear_summoning_sickness(&mut s, factory);
    animate_land(&mut s, factory, 0, "1");
    activate(&mut s, walker, 1);
    assert!(s.choose_target(Target::Permanent(factory)));
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Main);
    let c = s.game().characteristics(factory);
    assert!(c.types.is_creature());
    assert_eq!(c.subtypes.as_slice(), ["Elk"]);
    assert_eq!((c.power, c.toughness), (3, 3));
}

/// Counters and gained abilities apply to the Elk whenever they arrive, and
/// the effect never expires at cleanup (Oko rulings 2019-10-04).
#[test]
fn oko_elk_keeps_later_abilities_and_counters_across_turns() {
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&[OKO, "Serra Angel", "Lightning Greaves"]);
    let walker = planeswalker_with_loyalty(&mut s, OKO, 4);
    let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
    activate(&mut s, walker, 1);
    assert!(s.choose_target(Target::Permanent(angel)));
    settle(&mut s);
    let greaves = s.force_permanent_on_battlefield(0, "Lightning Greaves");
    activate(&mut s, greaves, 0);
    assert!(s.choose_target(Target::Permanent(angel)));
    settle(&mut s);
    crate::support::game::set_counters(&mut s, angel, CounterKind::PlusOnePlusOne, 1);
    s.advance_to_active_step(1, StepKind::Main);
    let c = s.game().characteristics(angel);
    assert!(c.keywords.has(Keyword::Haste));
    assert_eq!((c.power, c.toughness), (4, 4));
    assert_eq!(c.subtypes.as_slice(), ["Elk"]);
}

/// Taking a creature leaves its Equipment with its old controller, still
/// attached (Oko ruling 2019-10-04).
#[test]
fn oko_exchange_does_not_take_equipment_attached_to_the_creature() {
    let mut s = five_color_setup(&[OKO, "Gray Ogre", "Hill Giant", "Skullclamp"]);
    let walker = planeswalker_with_loyalty(&mut s, OKO, 5);
    let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
    let small = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let greaves = s.force_permanent_on_battlefield(1, "Skullclamp");
    let ogre_card = crate::support::inspect::card_of(&s, small);
    s.game_mut().state.permanents[greaves]
        .as_mut()
        .unwrap()
        .attached_to = Some(managym::state::game_object::AttachmentTarget::Permanent(
        ogre_card,
    ));
    activate(&mut s, walker, 2);
    assert!(s.choose_target(Target::Permanent(mine)));
    assert!(s.choose_target(Target::Permanent(small)));
    settle(&mut s);
    let g = s.game().state.permanents[greaves].as_ref().unwrap();
    assert_eq!(g.controller, PlayerId(1));
    assert_eq!(g.attached_object(), Some(ogre_card));
    let o = s.game().state.permanents[small].as_ref().unwrap();
    assert_eq!(o.controller, PlayerId(0));
}

/// Oko ruling 2019-10-04: the Elk's base 3/3 overwrites an earlier setter, and
/// a setter that starts later overwrites the Elk's.
#[test]
fn oko_elk_base_size_overwrites_earlier_and_yields_to_later_setters() {
    use crate::support::{game::force_new_card_in_hand, play::cast_card};
    let mut s = five_color_setup(&[OKO, "Serra Angel", "Diminish"]);
    let walker = planeswalker_with_loyalty(&mut s, OKO, 5);
    let angel = s.force_permanent_on_battlefield(1, "Serra Angel");
    let size = |s: &Scenario| {
        let c = s.game().characteristics(angel);
        (c.power, c.toughness)
    };
    let diminish = |s: &mut Scenario| {
        s.set_player_mana_pool(0, "U");
        let card = force_new_card_in_hand(s, 0, "Diminish");
        cast_card(s, card);
        assert!(s.choose_target(Target::Permanent(angel)));
        s.pass_priority();
        s.pass_priority();
    };
    diminish(&mut s);
    assert_eq!(size(&s), (1, 1));
    activate(&mut s, walker, 1);
    assert!(s.choose_target(Target::Permanent(angel)));
    settle(&mut s);
    assert_eq!(size(&s), (3, 3), "Oko's later effect wins");
    diminish(&mut s);
    assert_eq!(size(&s), (1, 1), "a later setter wins");
}

/// Ruling 2019-10-04: the exchange does nothing if either target is illegal
/// on resolution.
#[test]
fn oko_exchange_does_nothing_if_a_target_phases_out_in_response() {
    use crate::support::{
        game::move_from_library,
        play::{choose, settle},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};
    let mut s = five_color_setup(&[OKO, "Gray Ogre", "Hill Giant", "Teferi's Protection"]);
    let walker = planeswalker_with_loyalty(&mut s, OKO, 5);
    let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let protection = move_from_library(&mut s, 1, "Teferi's Protection", ZoneType::Hand);
    s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
    s.set_player_mana_pool(1, "2W");
    activate(&mut s, walker, 2);
    assert!(s.choose_target(Target::Permanent(mine)));
    assert!(s.choose_target(Target::Permanent(theirs)));
    s.pass_priority();
    choose(
        &mut s,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == protection),
    );
    settle(&mut s);
    assert!(s.game().is_phased_out(theirs));
    assert_eq!(permanent(&s, mine).controller, PlayerId(0));
    assert_eq!(permanent(&s, theirs).controller, PlayerId(1));
}

fn fires_with_lands(lands: usize, hand: &[&str]) -> (Scenario, Vec<ObjectId>) {
    let mut names = vec!["Fires of Invention", "Mountain"];
    names.extend_from_slice(hand);
    let mut s = five_color_unfunded_setup(&names);
    s.force_permanent_on_battlefield(0, "Fires of Invention");
    for _ in 0..lands {
        s.force_permanent_on_battlefield(0, "Mountain");
    }
    let ids = hand
        .iter()
        .map(|name| force_new_card_in_hand(&mut s, 0, name))
        .collect();
    s.game_mut().scenario_refresh_priority().unwrap();
    (s, ids)
}

#[test]
fn fires_of_invention_unlocks_with_the_next_land() {
    use crate::support::inspect::top_spell;
    let (mut s, ids) = fires_with_lands(2, &["Gray Ogre"]);
    assert!(!can_cast(&s, ids[0]));
    s.force_permanent_on_battlefield(0, "Mountain");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, ids[0]));
    cast_free(&mut s, ids[0]);
    assert_eq!(top_spell(&s).spent.total(), 0);
}

#[test]
fn fires_of_invention_counts_a_temporary_land_until_it_leaves_play() {
    use crate::support::game::{move_card, until_end_of_turn};
    use managym::state::card::CardType;

    let (mut s, ids) = fires_with_lands(2, &["Gray Ogre", "Llanowar Elves"]);
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    let object = permanent(&s, elves).object;
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, ids[0]));

    until_end_of_turn(&mut s, elves, Modification::AddTypes(vec![CardType::Land]));
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, ids[0]));

    move_card(&mut s, object, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, ids[0]));
}

fn cast_free(s: &mut Scenario, id: ObjectId) {
    cast_card(s, id);
    choose(s, |a| !matches!(a, Action::PassPriority { .. }));
}

/// The two-spell cap counts one turn: the next turn of yours casts free again.
#[test]
fn fires_of_invention_cap_resets_on_the_next_turn() {
    let (mut s, ids) = fires_with_lands(4, &["Gray Ogre", "Gray Ogre", "Gray Ogre"]);
    for id in &ids[..2] {
        cast_free(&mut s, *id);
        settle(&mut s);
    }
    assert!(!can_cast(&s, ids[2]));
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, ids[2]));
}

/// Oracle ruling (2019-10-04): Fires beats any permission to cast on another
/// player's turn, and a third spell can't be cast on your own.
#[test]
fn fires_of_invention_denies_casting_on_an_opponents_turn() {
    let mut s = five_color_setup(&["Fires of Invention", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Fires of Invention");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, bolt));
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, bolt));
}

/// Oracle ruling (2019-10-04): Fires restricts neither land plays nor
/// activated abilities, even after the second spell.
#[test]
fn fires_of_invention_leaves_lands_and_abilities_alone() {
    use crate::support::inspect::can_play_land;
    let (mut s, ids) = fires_with_lands(4, &["Gray Ogre", "Gray Ogre", "Forest", "Gingerbrute"]);
    let brute = s.force_permanent_on_battlefield(0, "Gingerbrute");
    crate::support::game::clear_summoning_sickness(&mut s, brute);
    for id in &ids[..2] {
        cast_free(&mut s, *id);
        settle(&mut s);
    }
    assert!(can_play_land(&s, ids[2]));
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(has_action(
        &s,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == brute)
    ));
}

/// Oracle ruling (2019-10-04): the whole turn counts, including spells cast
/// before Fires arrived, and Fires itself.
#[test]
fn fires_of_invention_counts_spells_cast_before_it_arrived() {
    let mut s = five_color_setup(&["Fires of Invention", "Gray Ogre", "Mountain"]);
    for _ in 0..4 {
        s.force_permanent_on_battlefield(0, "Mountain");
    }
    let ogres = [
        force_new_card_in_hand(&mut s, 0, "Gray Ogre"),
        force_new_card_in_hand(&mut s, 0, "Gray Ogre"),
        force_new_card_in_hand(&mut s, 0, "Gray Ogre"),
    ];
    s.game_mut().scenario_refresh_priority().unwrap();
    for id in &ogres[..2] {
        cast_card(&mut s, *id);
        choose(&mut s, |a| !matches!(a, Action::PassPriority { .. }));
        settle(&mut s);
    }
    s.force_permanent_on_battlefield(0, "Fires of Invention");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, ogres[2]), "two spells were already cast");
}

/// Oracle ruling (2019-10-04): a countered spell still counts as cast.
#[test]
fn fires_of_invention_counts_a_countered_spell() {
    use crate::support::game::move_card;
    use crate::support::inspect::now;
    let (mut s, ids) = fires_with_lands(4, &["Gray Ogre", "Gray Ogre", "Gray Ogre"]);
    cast_free(&mut s, ids[0]);
    let first = now(&s, ids[0]);
    move_card(&mut s, first, ZoneType::Graveyard);
    settle(&mut s);
    cast_free(&mut s, ids[1]);
    settle(&mut s);
    assert!(!can_cast(&s, ids[2]));
}

/// Oracle ruling (2019-10-04): casting a card from exile after its Adventure
/// is a second spell.
#[test]
fn fires_of_invention_counts_an_adventure_and_its_creature_as_two_spells() {
    use crate::support::play::cast_profile;
    use managym::state::card::SpellProfile;
    let (mut s, ids) = fires_with_lands(4, &["Bonecrusher Giant", "Gray Ogre"]);
    cast_profile(&mut s, ids[0], SpellProfile::Adventure);
    while s.action_space().kind != ActionSpaceKind::Priority {
        if !s.choose_target(Target::Player(PlayerId(1))) {
            choose(&mut s, |a| !matches!(a, Action::PassPriority { .. }));
        }
    }
    settle(&mut s);
    cast_free(&mut s, ids[0]);
    settle(&mut s);
    assert!(!can_cast(&s, ids[1]));
}

/// Oracle ruling (2019-10-04): the two-spell cap also stops a spell cast
/// during resolution (cascade), though the cascade spell itself counts.
#[test]
fn fires_of_invention_cap_blocks_a_cascade_cast_during_resolution() {
    let (mut s, ids) = fires_with_lands(4, &["Gray Ogre", "Bloodbraid Elf"]);
    crate::support::game::pin_library_top(&mut s, 0, &["Gray Ogre"]);
    cast_free(&mut s, ids[0]);
    settle(&mut s);
    cast_card(&mut s, ids[1]);
    for _ in 0..12 {
        if s.action_space().kind != ActionSpaceKind::Priority {
            panic!("cascade must not offer a cast: {:?}", s.action_space());
        }
        if s.game().state.stack_objects.is_empty() {
            break;
        }
        s.pass_priority();
    }
    assert_eq!(s.battlefield_permanents_named(0, "Bloodbraid Elf").len(), 1);
    assert_eq!(
        s.battlefield_permanents_named(0, "Gray Ogre").len(),
        1,
        "the cascaded Gray Ogre was not cast"
    );
}

/// XMage FiresOfInventionTest: Fires counts the lands its controller has, not the
/// exiled card's owner, and the {0} alternative applies to Robber's play grant.
#[test]
fn fires_of_invention_counts_your_lands_for_an_opponents_exiled_card() {
    use crate::support::inspect::top_spell;
    use crate::support::play::tap;
    let (mut s, _, cards) = robber_attacks(&["Hill Giant", "Fires of Invention"], false);
    assert_eq!(zone_of(&s, cards[0]), Some(ZoneType::Exile));
    s.advance_to_phase(managym::flow::turn::PhaseKind::PostcombatMain);
    s.set_player_mana_pool(0, "");
    s.force_permanent_on_battlefield(0, "Fires of Invention");
    let mut mine = s.battlefield_permanents_named(0, "Mountain");
    for _ in 0..2 {
        mine.push(s.force_permanent_on_battlefield(0, "Mountain"));
    }
    for _ in 0..4 {
        s.force_permanent_on_battlefield(1, "Forest");
    }
    for land in &mine {
        tap(&mut s, *land);
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !can_cast(&s, cards[0]),
        "three lands of yours, four of theirs"
    );
    let island = s.force_permanent_on_battlefield(0, "Island");
    tap(&mut s, island);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, cards[0]));
    cast_free(&mut s, cards[0]);
    assert_eq!(top_spell(&s).spent.total(), 0);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
}

/// Oracle ruling (2019-10-04): a flashback permission still costs its
/// flashback cost under Fires; it can't be cast for free.
#[test]
fn fires_of_invention_does_not_make_flashback_free() {
    use crate::support::game::plant_in_graveyard;
    let mut s = five_color_unfunded_setup(&["Fires of Invention", "Mountain", "Faithless Looting"]);
    s.force_permanent_on_battlefield(0, "Fires of Invention");
    for _ in 0..2 {
        s.force_permanent_on_battlefield(0, "Mountain");
    }
    let looting = plant_in_graveyard(&mut s, 0, "Faithless Looting");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, looting), "{:?}", s.action_space());
}

/// Oracle rulings (2019-10-04): a free cast still pays mandatory additional
/// costs (Fling's sacrifice), and the mana cost may be paid instead.
#[test]
fn fires_of_invention_free_cast_keeps_additional_costs_and_normal_payment() {
    let mut s =
        five_color_unfunded_setup(&["Fires of Invention", "Mountain", "Fling", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Fires of Invention");
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Mountain");
    }
    let fling = force_new_card_in_hand(&mut s, 0, "Fling");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, fling), "no creature to sacrifice");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, fling));
    s.set_player_mana_pool(0, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, fling);
    assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    assert!(
        has_action(&s, |a| matches!(a, Action::Decline { .. })),
        "mana may be paid instead"
    );
}

/// `{1}`: can't be blocked this turn except by creatures with haste; once
/// blocked, the ability does not unblock (ruling 2019-10-04).
#[test]
fn gingerbrute_evades_only_non_haste_blockers() {
    use crate::support::play::{attack_with, pass_until, spend_colorless};
    use managym::agent::action::{Action, ActionSpaceKind};
    for (blocker, blockable) in [("Gray Ogre", false), ("Gingerbrute", true)] {
        let mut s = five_color_setup(&["Gingerbrute", "Gray Ogre"]);
        let brute = s.force_permanent_on_battlefield(0, "Gingerbrute");
        let other = s.force_permanent_on_battlefield(1, blocker);
        crate::support::game::clear_summoning_sickness(&mut s, brute);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
        activate(&mut s, brute, 0);
        spend_colorless(&mut s);
        settle(&mut s);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, brute);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        let offered = has_action(
            &s,
            |a| matches!(a, Action::DeclareBlocker { blocker, attacker: Some(a), .. } if *blocker == other && *a == brute),
        );
        assert_eq!(offered, blockable, "{blocker}");
    }
}

/// `{2}, {T}, Sacrifice`: gain 3 life; Food is an artifact subtype.
#[test]
fn gingerbrute_sacrifices_itself_for_three_life() {
    let mut s = five_color_setup(&["Gingerbrute"]);
    let brute = s.force_permanent_on_battlefield(0, "Gingerbrute");
    crate::support::game::clear_summoning_sickness(&mut s, brute);
    s.game_mut().scenario_refresh_priority().unwrap();
    let life = s.game().state.players[0].life;
    activate(&mut s, brute, 1);
    crate::support::play::spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].life, life + 3);
    assert!(s.battlefield_permanents_named(0, "Gingerbrute").is_empty());
}

/// Activating Gingerbrute's evasion after a non-haste creature has already
/// blocked it does not remove the block (ruling 2019-10-04).
#[test]
fn gingerbrute_stays_blocked_when_evasion_is_activated_after_the_block() {
    use crate::support::play::{attack_with, pass_until, spend_colorless};
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&["Gingerbrute", "Gray Ogre"]);
    let brute = s.force_permanent_on_battlefield(0, "Gingerbrute");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    crate::support::game::clear_summoning_sickness(&mut s, brute);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, brute);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    settle(&mut s);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, brute, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    let combat = s.game().state.combat.as_ref().unwrap();
    assert!(combat.blocked.contains(&brute), "still blocked");
    assert_eq!(combat.attacker_to_blockers[&brute], vec![ogre]);
}

/// Stonecoil Serpent enters with X +1/+1 counters (CR 107.3, CR 614.1c) and
/// has protection from multicolored (CR 702.16a, CR 105.2b): a multicolored
/// spell cannot target it but a monocolored one can.
#[test]
fn stonecoil_serpent_enters_with_x_counters_and_is_protected_from_multicolored_sources() {
    use crate::support::inspect::observed;
    for x in [0, 3] {
        let mut s =
            five_color_unfunded_setup(&["Stonecoil Serpent", "Terminate", "Lightning Bolt"]);
        let card = force_new_card_in_hand(&mut s, 0, "Stonecoil Serpent");
        s.set_player_mana_pool(0, "3");
        cast_card(&mut s, card);
        choose_mode(&mut s, x);
        settle(&mut s);
        if x == 0 {
            assert_eq!(
                zone_of(&s, crate::support::inspect::now(&s, card)),
                Some(ZoneType::Graveyard)
            );
            continue;
        }
        let serpent = permanent_named(&s, "Stonecoil Serpent");
        assert_eq!(counters_of(&s, serpent, CounterKind::PlusOnePlusOne), 3);
        assert_eq!(observed(&s, serpent).protection_from, ["multicolored"]);
        s.set_player_mana_pool(0, "BR");
        let helix = force_new_card_in_hand(&mut s, 0, "Terminate");
        // The Serpent is the only creature, so a multicolored spell has no legal target.
        assert!(!castable(&mut s, helix));
    }
    let mut s = five_color_setup(&["Stonecoil Serpent", "Lightning Bolt"]);
    let serpent = s.force_permanent_on_battlefield(0, "Stonecoil Serpent");
    s.set_player_mana_pool(0, "R");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(crate::support::inspect::offered_targets(&s).contains(&Target::Permanent(serpent)));
}

/// CR 702.16b/e: protection from multicolored means multicolored creatures
/// can't block it, and damage multicolored sources deal to it is prevented.
#[test]
fn stonecoil_serpent_cant_be_blocked_by_and_takes_no_damage_from_multicolored_creatures() {
    use crate::support::game::{clear_summoning_sickness, set_counters};
    use crate::support::play::attack_with;
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Stonecoil Serpent", "Kitchen Finks", "Bear Cub"]);
    let serpent = s.force_permanent_on_battlefield(0, "Stonecoil Serpent");
    set_counters(&mut s, serpent, CounterKind::PlusOnePlusOne, 3);
    clear_summoning_sickness(&mut s, serpent);
    let finks = s.force_permanent_on_battlefield(1, "Kitchen Finks");
    let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
    s.advance_to_step(StepKind::DeclareAttackers);
    attack_with(&mut s, serpent);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    let blockers: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::DeclareBlocker {
                blocker,
                attacker: Some(target),
                ..
            } if *target == serpent => Some(*blocker),
            _ => None,
        })
        .collect();
    assert!(blockers.contains(&cub), "a monocolored creature may block");
    assert!(!blockers.contains(&finks), "multicolored can't block it");
}

/// CR 702.16c/d: protection from multicolored means a multicolored Aura
/// can't stay attached (it goes to the graveyard) and a multicolored
/// Equipment becomes unattached (it stays on the battlefield); a
/// monocolored Aura is unaffected.
#[test]
fn stonecoil_serpent_loses_multicolored_auras_and_equipment_but_keeps_monocolored_ones() {
    use crate::support::inspect::card_of;
    use managym::state::game_object::AttachmentTarget;

    let mut s = five_color_setup(&[
        "Stonecoil Serpent",
        "Unflinching Courage",
        "Cranial Ram",
        "Pacifism",
    ]);
    let serpent = s.force_permanent_on_battlefield(0, "Stonecoil Serpent");
    crate::support::game::set_counters(&mut s, serpent, CounterKind::PlusOnePlusOne, 3);
    let serpent_card = card_of(&s, serpent);
    let [multi_aura, equipment, mono_aura] = ["Unflinching Courage", "Cranial Ram", "Pacifism"]
        .map(|name| {
            let id = s.force_permanent_on_battlefield(0, name);
            s.game_mut().state.permanents[id]
                .as_mut()
                .unwrap()
                .attached_to = Some(AttachmentTarget::Permanent(serpent_card));
            id
        });
    let multi_aura_card = card_of(&s, multi_aura);
    let mono_aura_card = card_of(&s, mono_aura);
    s.pass_priority();
    assert_eq!(zone_of(&s, multi_aura_card), Some(ZoneType::Graveyard));
    assert_eq!(permanent(&s, equipment).attached_to, None);
    assert_eq!(
        zone_of(&s, card_of(&s, equipment)),
        Some(ZoneType::Battlefield)
    );
    assert_eq!(zone_of(&s, mono_aura_card), Some(ZoneType::Battlefield));
}

#[test]
fn stonecoil_serpent_blocking_a_multicolored_attacker_takes_no_damage() {
    use crate::support::game::{clear_summoning_sickness, set_counters};
    use crate::support::play::attack_with;
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Stonecoil Serpent", "Kitchen Finks"]);
    let finks = s.force_permanent_on_battlefield(0, "Kitchen Finks");
    clear_summoning_sickness(&mut s, finks);
    let serpent = s.force_permanent_on_battlefield(1, "Stonecoil Serpent");
    set_counters(&mut s, serpent, CounterKind::PlusOnePlusOne, 3);
    s.advance_to_step(StepKind::DeclareAttackers);
    attack_with(&mut s, finks);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    choose(&mut s, |a| {
        matches!(a, Action::DeclareBlocker {
            blocker, attacker: Some(target), ..
        } if *blocker == serpent && *target == finks)
    });
    s.advance_to_step(StepKind::EndOfCombat);
    assert_eq!(
        s.game().state.permanents[serpent].as_ref().unwrap().damage,
        0
    );
}

#[test]
fn the_royal_scions_loyalty_abilities() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup, set_counters},
        inspect::keywords,
        play::{activate, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            card::Keyword, game_object::PlayerId, permanent::CounterKind, target::Target,
            zone::ZoneType,
        },
    };

    let mut s = five_color_setup(&["The Royal Scions", "Gray Ogre"]);
    let scions = enter_battlefield(&mut s, "The Royal Scions");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");

    // +1: draw then discard (hand size unchanged).
    let hand = s.game().state.zones.size(ZoneType::Hand, PlayerId(0));
    activate(&mut s, scions, 0);
    settle(&mut s);
    assert_eq!(s.game().state.zones.size(ZoneType::Hand, PlayerId(0)), hand);

    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    // +1: +2/+0, first strike and trample until end of turn.
    activate(&mut s, scions, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 2));
    assert!(keywords(&s, ogre).has(Keyword::FirstStrike));
    assert!(keywords(&s, ogre).has(Keyword::Trample));

    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    // -8: draw four, then damage equal to the cards in hand to any target.
    set_counters(&mut s, scions, CounterKind::Loyalty, 8);
    let life = s.life(1);
    activate(&mut s, scions, 2);
    crate::support::play::settle_targeting_opponent(&mut s);
    let in_hand = s.game().state.zones.size(ZoneType::Hand, PlayerId(0)) as i32;
    assert_eq!(s.life(1), life - in_hand);
}

/// The Royal Scions -8 (rulings b7fec7ba39f9, 9db8f9f9e067): the ability has no
/// target when it goes on the stack; the reflexive trigger picks its target
/// after the four cards are drawn, and not at all if fewer than four were.
#[test]
fn the_royal_scions_last_ability_targets_only_after_drawing_four() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup, set_counters},
        play::activate,
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{game_object::PlayerId, permanent::CounterKind, zone::ZoneType},
    };

    let mut s = five_color_setup(&["The Royal Scions", "Gray Ogre"]);
    let scions = enter_battlefield(&mut s, "The Royal Scions");
    set_counters(&mut s, scions, CounterKind::Loyalty, 8);
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    let hand = s.game().state.zones.size(ZoneType::Hand, PlayerId(0));
    let life = s.life(1);
    activate(&mut s, scions, 2);
    let ability = s
        .game()
        .state
        .stack_objects
        .last()
        .expect("ability on stack");
    assert!(
        ability.targets().is_empty(),
        "no target when put on the stack"
    );
    s.pass_priority();
    s.pass_priority();
    for _ in 0..4 {
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            break;
        }
        s.pass_priority();
    }
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert_eq!(
        s.game().state.zones.size(ZoneType::Hand, PlayerId(0)),
        hand + 4,
        "the target is picked after the draw"
    );
    crate::support::play::settle_targeting_opponent(&mut s);
    assert_eq!(s.life(1), life - (hand as i32 + 4));
}

/// The Royal Scions -8 (ruling 83941166f856): drawing five with Quantum Riddler
/// still counts as having drawn four or more, and the reflexive trigger
/// happens once.
#[test]
fn the_royal_scions_reflexive_trigger_happens_once_when_riddler_draws_five() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        play::{activate, settle_targeting_opponent},
    };
    use managym::{
        flow::turn::StepKind,
        state::{game_object::PlayerId, permanent::CounterKind, zone::ZoneType},
    };

    let mut s = five_color_setup(&["The Royal Scions", "Quantum Riddler"]);
    s.force_permanent_on_battlefield(0, "Quantum Riddler");
    let scions = s.force_permanent_on_battlefield(0, "The Royal Scions");
    set_counters(&mut s, scions, CounterKind::Loyalty, 8);
    s.game_mut().scenario_clear_hand(PlayerId(0));
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    s.game_mut().scenario_clear_hand(PlayerId(0));
    let life = s.life(1);
    activate(&mut s, scions, 2);
    settle_targeting_opponent(&mut s);
    let hand = s.game().state.zones.size(ZoneType::Hand, PlayerId(0)) as i32;
    assert_eq!(hand, 5, "Riddler turns four draws into five");
    assert_eq!(s.life(1), life - hand, "damage dealt exactly once");
}

#[test]
fn the_royal_scions_deals_no_damage_when_fewer_than_four_cards_are_drawn() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        play::{activate, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{game_object::PlayerId, permanent::CounterKind, zone::ZoneType},
    };

    // Narset, Parter of Veils: its opponent can't draw more than one card each turn.
    let mut s = five_color_setup(&["The Royal Scions", "Narset, Parter of Veils"]);
    let narset = s.force_permanent_on_battlefield(0, "Narset, Parter of Veils");
    set_counters(&mut s, narset, CounterKind::Loyalty, 5);
    s.advance_to_active_step(1, StepKind::Main);
    let scions = s.force_permanent_on_battlefield(1, "The Royal Scions");
    set_counters(&mut s, scions, CounterKind::Loyalty, 8);
    let hand = s.game().state.zones.size(ZoneType::Hand, PlayerId(1));
    let life = s.life(0);
    activate(&mut s, scions, 2);
    settle(&mut s);
    let drawn = s.game().state.zones.size(ZoneType::Hand, PlayerId(1)) - hand;
    assert!(drawn < 4, "Narset caps the draws, drew {drawn}");
    assert_eq!(s.life(0), life, "no reflexive trigger, so no damage");
}

/// CR 715.4: Battle Display destroys the artifact and exiles its card
/// on resolution; the creature is then castable from exile.
#[test]
fn embereth_shieldbreaker_battle_display_destroys_an_artifact_then_the_creature_casts_from_exile() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::zone_of,
        play::{cast_profile, cast_profiles, settle},
    };
    use managym::state::{card::SpellProfile, game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Embereth Shieldbreaker", "Sol Ring"]);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let ring_card = crate::support::inspect::card_of(&s, ring);
    let card = force_new_card_in_hand(&mut s, 0, "Embereth Shieldbreaker");
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    assert_eq!(
        cast_profiles(&mut s, card),
        vec![SpellProfile::Front, SpellProfile::Adventure]
    );
    cast_profile(&mut s, card, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Permanent(ring)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ring_card), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    assert_eq!(cast_profiles(&mut s, card), vec![SpellProfile::Front]);
}

/// Korvold sacrifices another permanent on entering, which triggers his own counter-and-draw.
#[test]
fn korvold_sacrifices_another_permanent_to_grow_and_draw() {
    use crate::support::{
        game::five_color_setup,
        inspect::counters_of,
        play::{enter_and_settle, settle},
    };
    use managym::state::{permanent::CounterKind, zone::ZoneType};

    let mut s = five_color_setup(&["Korvold, Fae-Cursed King", "Gray Ogre", "Island"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let hand = s.zone_size(0, ZoneType::Hand);
    enter_and_settle(&mut s, "Korvold, Fae-Cursed King");
    settle(&mut s);
    let korvold = s.battlefield_permanents_named(0, "Korvold, Fae-Cursed King")[0];
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert_eq!(counters_of(&s, korvold, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// Emry mills four cards when it enters.
#[test]
fn emry_lurker_of_the_loch_mills_four_on_entering() {
    use crate::support::play::{enter_and_settle, settle};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Emry, Lurker of the Loch"]);
    let graveyard = s.zone_size(0, ZoneType::Graveyard);
    enter_and_settle(&mut s, "Emry, Lurker of the Loch");
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), graveyard + 4);
}

/// Emry's tap ability lets its controller cast an artifact card from their graveyard this turn.
#[test]
fn emry_lurker_of_the_loch_taps_to_allow_casting_an_artifact_from_the_graveyard() {
    use crate::support::{
        game::{clear_summoning_sickness, plant_in_graveyard},
        play::{activate, castable, resolve_everything},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Emry, Lurker of the Loch", "Sol Ring"]);
    let emry = s.force_permanent_on_battlefield(0, "Emry, Lurker of the Loch");
    clear_summoning_sickness(&mut s, emry);
    let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    assert!(!castable(&mut s, ring), "no permission before Emry taps");
    activate(&mut s, emry, 0);
    let target = Target::GraveyardCard(ring);
    assert!(s.choose_target(target));
    resolve_everything(&mut s);
    assert!(castable(&mut s, ring));
}

/// Korvold's last ability is a triggered ability: it fires for any sacrifice, including
/// one paid as a cost (resolving before the sacrificing ability), the sacrifice of Korvold
/// itself (drawing without a counter), and it never asks for a sacrifice that cannot be made.
#[test]
fn korvold_fae_cursed_king_triggers_on_every_sacrifice_but_forces_none() {
    use crate::support::{
        game::{clear_summoning_sickness, force_new_card_in_hand},
        inspect::counters_of,
        play::{activate, attack_with, resolve_top, select_cost_cards, settle, spend_colorless},
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind, state::zone::ZoneType};
    const KORVOLD: &str = "Korvold, Fae-Cursed King";

    // A sacrifice paid as a cost resolves Korvold's trigger before the ability itself.
    let mut s = five_color_setup(&[KORVOLD, "Goblin Bombardment", "Gray Ogre"]);
    let korvold = s.force_permanent_on_battlefield(0, KORVOLD);
    let bombardment = s.force_permanent_on_battlefield(0, "Goblin Bombardment");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre_card = crate::support::inspect::card_of(&s, ogre);
    let hand = s.zone_size(0, ZoneType::Hand);
    activate(&mut s, bombardment, 0);
    assert!(s.choose_target(managym::state::game_object::Target::Player(
        managym::state::game_object::PlayerId(1)
    )));
    crate::support::play::select_card(&mut s, ogre_card);
    spend_colorless(&mut s);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(
        s.game().state.stack_objects.len(),
        2,
        "trigger over the ability"
    );
    resolve_top(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert_eq!(counters_of(&s, korvold, CounterKind::PlusOnePlusOne), 1);
    s.assert_life(1, 20);
    settle(&mut s);
    s.assert_life(1, 19);

    // Sacrificing Korvold draws a card and puts the counter nowhere.
    let mut s = five_color_setup(&[KORVOLD, "Goblin Bombardment"]);
    let korvold = s.force_permanent_on_battlefield(0, KORVOLD);
    let bombardment = s.force_permanent_on_battlefield(0, "Goblin Bombardment");
    let hand = s.zone_size(0, ZoneType::Hand);
    activate(&mut s, bombardment, 0);
    assert!(s.choose_target(managym::state::game_object::Target::Player(
        managym::state::game_object::PlayerId(1)
    )));
    select_cost_cards(&mut s);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, KORVOLD).is_empty());
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    let _ = korvold;

    // With no other permanent to sacrifice, Korvold still attacks and nothing happens.
    let mut s = five_color_setup(&[KORVOLD]);
    let korvold = s.force_permanent_on_battlefield(0, KORVOLD);
    clear_summoning_sickness(&mut s, korvold);
    let hand = s.zone_size(0, ZoneType::Hand);
    let _ = force_new_card_in_hand;
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, korvold);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
    assert_eq!(counters_of(&s, korvold, CounterKind::PlusOnePlusOne), 0);
}

const EMRY: &str = "Emry, Lurker of the Loch";

/// Affinity reduces only the generic part of Emry's cost, after cost increases are added
/// (CR 601.2f), and never changes the spell's mana value.
#[test]
fn emry_lurker_of_the_loch_cost_reduction_applies_after_increases_and_only_to_generic() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, castable_with_pool, choose_entry_value, resolve_top, spend_colorless},
    };
    let mut s = five_color_setup(&[EMRY, "Colossus Hammer", "Disruptor Flute"]);
    for _ in 0..4 {
        s.force_permanent_on_battlefield(0, "Colossus Hammer");
    }
    let emry = force_new_card_in_hand(&mut s, 0, EMRY);
    assert!(
        castable_with_pool(&mut s, "U", emry),
        "four artifacts leave only {{U}}"
    );
    assert!(
        !castable_with_pool(&mut s, "2", emry),
        "colored mana is still required"
    );

    let flute = force_new_card_in_hand(&mut s, 0, "Disruptor Flute");
    s.set_player_mana_pool(0, "2");
    cast_card(&mut s, flute);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, EMRY);
    // {2}{U} + {3} = {5}{U}; five artifacts then reduce the generic part to nothing.
    assert!(castable_with_pool(&mut s, "U", emry));
    assert!(!castable_with_pool(&mut s, "", emry));
    s.set_player_mana_pool(0, "U");
    cast_card(&mut s, emry);
    assert_eq!(
        s.game().state[crate::support::inspect::now(&s, emry)].mana_value_with_x(0),
        3,
        "mana value ignores the reduction"
    );
}

/// Emry grants permission to cast, not play: an artifact land in the graveyard cannot be
/// played, and a cast artifact leaves the graveyard as a new object so it cannot be cast
/// again from there this turn.
#[test]
fn emry_lurker_of_the_loch_casts_artifacts_not_lands_and_each_permission_is_used_once() {
    use crate::support::{
        game::{clear_summoning_sickness, plant_in_graveyard},
        inspect::can_play_land,
        play::{activate, castable, resolve_everything},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&[EMRY, "Power Depot", "Sol Ring"]);
    let emry = s.force_permanent_on_battlefield(0, EMRY);
    clear_summoning_sickness(&mut s, emry);
    let land = plant_in_graveyard(&mut s, 0, "Power Depot");
    activate(&mut s, emry, 0);
    assert!(s.choose_target(Target::GraveyardCard(land)));
    resolve_everything(&mut s);
    assert!(!can_play_land(&s, land), "granted permission is to cast");
    assert!(!castable(&mut s, land));

    // An artifact that was cast leaves the graveyard as a new object; once it returns,
    // Emry's permission no longer covers it this turn.
    let mut s = five_color_setup(&[EMRY, "Sol Ring"]);
    let emry = s.force_permanent_on_battlefield(0, EMRY);
    clear_summoning_sickness(&mut s, emry);
    let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    activate(&mut s, emry, 0);
    assert!(s.choose_target(Target::GraveyardCard(ring)));
    resolve_everything(&mut s);
    s.set_player_mana_pool(0, "1");
    crate::support::play::cast_card(&mut s, ring);
    crate::support::play::spend_colorless(&mut s);
    resolve_everything(&mut s);
    let permanent = s.battlefield_permanents_named(0, "Sol Ring")[0];
    let object = crate::support::inspect::card_of(&s, permanent);
    let returned = crate::support::play::move_and_settle(
        &mut s,
        object,
        managym::state::zone::ZoneType::Graveyard,
    );
    assert!(!castable(&mut s, returned));
}

/// Emry's permission is only to cast: the artifact keeps its normal timing, so a sorcery-speed
/// artifact is not castable before the main phase even after the permission is granted.
#[test]
fn emry_lurker_of_the_loch_keeps_the_casting_timing_of_the_artifact() {
    use crate::support::{
        game::{clear_summoning_sickness, plant_in_graveyard},
        play::{activate, castable, resolve_everything},
    };
    use managym::{flow::turn::StepKind, state::game_object::Target};
    let mut s = five_color_setup(&[EMRY, "Sol Ring"]);
    let emry = s.force_permanent_on_battlefield(0, EMRY);
    clear_summoning_sickness(&mut s, emry);
    let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, emry, 0);
    assert!(s.choose_target(Target::GraveyardCard(ring)));
    resolve_everything(&mut s);
    assert!(!castable(&mut s, ring), "upkeep is not sorcery timing");
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "1");
    assert!(castable(&mut s, ring), "the main phase is");
}

#[test]
fn once_upon_a_time_can_pay_or_cast_free_and_take_a_creature() {
    use crate::support::{game::pin_top, play::resolve_top};
    for paid in [false, true] {
        let mut s = five_color_unfunded_setup(&["Once Upon a Time", "Gray Ogre"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Once Upon a Time");
        let ogre = pin_top(&mut s, &["Gray Ogre"])[0];
        s.set_player_mana_pool(0, "1G");
        cast_card(&mut s, spell);
        choose(&mut s, |a| {
            if paid {
                matches!(a, Action::Decline { .. })
            } else {
                matches!(a, Action::PayCost { .. })
            }
        });
        assert_eq!(
            s.game().state.players[0].mana_pool.total(),
            if paid { 0 } else { 2 }
        );
        resolve_top(&mut s);
        select_card(&mut s, ogre);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, spell), Some(ZoneType::Graveyard));
    }
}

/// Glass Casket exiles an opposing creature with mana value 3 or less (not a
/// larger one) until it leaves the battlefield.
#[test]
fn glass_casket_exiles_small_creatures_until_it_leaves() {
    use crate::support::{
        inspect::card_of,
        play::{move_and_settle, spend_colorless},
    };
    let mut s = five_color_setup(&["Glass Casket", "Gray Ogre", "Shivan Dragon"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let dragon = s.force_permanent_on_battlefield(1, "Shivan Dragon");
    cast(&mut s, "Glass Casket");
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert!(!s.choose_target(Target::Permanent(dragon)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 0);
    assert_eq!(s.battlefield_permanents_named(1, "Shivan Dragon").len(), 1);
    let casket = card_of(&s, permanent_named(&s, "Glass Casket"));
    move_and_settle(&mut s, casket, ZoneType::Graveyard);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

/// Ruling 2019-10-04: if Glass Casket leaves before its trigger resolves, the
/// target is not exiled.
#[test]
fn glass_casket_exiles_nothing_when_it_leaves_before_its_trigger_resolves() {
    use crate::support::{game::move_card, inspect::card_of, play::spend_colorless};
    let mut s = five_color_setup(&["Glass Casket", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Glass Casket");
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert!(s.choose_target(Target::Permanent(ogre)));
    let casket = card_of(&s, permanent_named(&s, "Glass Casket"));
    move_card(&mut s, casket, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

/// Mystical Dispute: needs a spell to target.
mod mystical_dispute {
    use super::{settle, zone_of, ActionSpaceKind, ZoneType};
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::castable,
    };

    #[test]
    fn cannot_be_cast_with_an_empty_stack() {
        let mut s = five_color_setup(&["Mystical Dispute"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Mystical Dispute");
        assert!(!castable(&mut s, spell));
    }

    /// Cast `target_card` as player 0, then Mystical Dispute targeting it with `pool`.
    /// Returns the scenario with the "pays {3}" choice pending when the Dispute resolves.
    fn dispute(
        target_card: &str,
        target_pool: &str,
        dispute_pool: &str,
    ) -> (
        crate::support::game::Scenario,
        managym::state::game_object::ObjectId,
    ) {
        use crate::support::{game::five_color_unfunded_setup, inspect::stack_spell_card};
        use managym::state::game_object::Target;
        let mut s = five_color_unfunded_setup(&["Mystical Dispute", target_card]);
        s.set_player_mana_pool(0, target_pool);
        crate::support::play::cast(&mut s, target_card);
        let target = stack_spell_card(&s, target_card);
        s.set_player_mana_pool(0, dispute_pool);
        crate::support::play::cast(&mut s, "Mystical Dispute");
        assert!(s.choose_target(Target::StackSpell(target)));
        (s, target)
    }

    #[test]
    fn costs_only_u_against_a_blue_spell() {
        let (s, _) = dispute("Divination", "2U", "U");
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    }

    #[test]
    fn costs_two_u_against_a_non_blue_spell() {
        let (s, _) = dispute("Gray Ogre", "2R", "2U");
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    }

    #[test]
    fn the_spells_controller_pays_three_or_it_is_countered() {
        use crate::support::play::spend_colorless;
        use managym::agent::action::ActionType;
        for paid in [false, true] {
            let (mut s, target) = dispute("Divination", "2U", "U");
            s.set_player_mana_pool(0, "3");
            s.pass_priority();
            s.pass_priority();
            assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
            if paid {
                assert!(s.take_action_by_type(ActionType::PayCost));
                spend_colorless(&mut s);
            } else {
                assert!(s.take_action_by_type(ActionType::DeclineChoice));
            }
            settle(&mut s);
            let hand = s.zone_size(0, ZoneType::Hand);
            assert_eq!(
                hand,
                if paid { 2 } else { 0 },
                "Divination draws only if paid"
            );
            assert_eq!(zone_of(&s, target), Some(ZoneType::Graveyard));
        }
    }
}

#[test]
fn charmed_sleep_taps_its_creature_and_keeps_it_tapped_through_untap() {
    use crate::support::{
        game::five_color_setup,
        inspect::tapped,
        play::{cast, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Charmed Sleep", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast(&mut s, "Charmed Sleep");
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert!(tapped(&s, giant));
    // The enchanted creature's controller untaps next turn; it stays tapped.
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
    assert!(tapped(&s, giant));
}

/// Irencrag Feat adds seven {R}, then allows exactly one more spell no matter
/// how many were cast before it (Oracle ruling 2019-10-04; XMage
/// `castThirdNotOnStack`).
#[test]
fn irencrag_feat_allows_one_more_spell_after_earlier_casts() {
    let mut s = five_color_setup(&["Irencrag Feat", "Lightning Bolt"]);
    let first = put_in_hand(&mut s, 0, "Lightning Bolt");
    bolt_player(&mut s, first, 1);
    let feat = put_in_hand(&mut s, 0, "Irencrag Feat");
    s.set_player_mana_pool(0, "1RRR");
    cast_card(&mut s, feat);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 7);

    let second = put_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(can_cast(&s, second), "exactly one more spell");
    bolt_player(&mut s, second, 1);
    let third = put_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(!can_cast(&s, third), "and no more after that");
}

/// A spell cast in response to Irencrag Feat counts before it resolves, yet
/// exactly one more spell is still allowed afterwards (XMage `castOnStack`).
#[test]
fn irencrag_feat_allows_one_more_spell_after_casting_in_response() {
    let mut s = five_color_setup(&["Irencrag Feat", "Lightning Bolt"]);
    let feat = put_in_hand(&mut s, 0, "Irencrag Feat");
    s.set_player_mana_pool(0, "1RRR");
    cast_card(&mut s, feat);
    s.set_player_mana_pool(0, "R");
    let response = put_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, response);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    let next = put_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(can_cast(&s, next), "exactly one more spell");
    bolt_player(&mut s, next, 1);
    let last = put_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(!can_cast(&s, last), "and no more after that");
}

/// The limit ends with the turn and binds only the Feat's controller.
#[test]
fn irencrag_feat_limit_binds_its_controller_until_end_of_turn() {
    let mut s = five_color_setup(&["Irencrag Feat", "Lightning Bolt"]);
    let feat = put_in_hand(&mut s, 0, "Irencrag Feat");
    s.set_player_mana_pool(0, "1RRR");
    cast_card(&mut s, feat);
    settle(&mut s);
    let one = put_in_hand(&mut s, 0, "Lightning Bolt");
    bolt_player(&mut s, one, 1);
    let two = put_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(!can_cast(&s, two));

    s.pass_priority();
    let theirs = put_in_hand(&mut s, 1, "Lightning Bolt");
    assert!(can_cast(&s, theirs), "the opponent is unrestricted");

    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "R");
    let next_turn = put_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(can_cast(&s, next_turn), "the effect ended with the turn");
}

/// Irencrag Feat's permission is not a way around another effect's limit:
/// under Deafening Silence (one noncreature spell each turn) the Feat itself
/// is the turn's noncreature spell, so no "one more" follows (Oracle ruling
/// 2019-10-04, CR 101.2).
#[test]
fn irencrag_feat_does_not_let_a_second_spell_past_another_cast_limit() {
    let mut s = five_color_setup(&[
        "Irencrag Feat",
        "Deafening Silence",
        "Lightning Bolt",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Deafening Silence");
    let feat = put_in_hand(&mut s, 0, "Irencrag Feat");
    s.set_player_mana_pool(0, "1RRR");
    cast_card(&mut s, feat);
    settle(&mut s);
    let bolt = put_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(
        !can_cast(&s, bolt),
        "Deafening Silence still limits the turn"
    );
    let ogre = put_in_hand(&mut s, 0, "Gray Ogre");
    assert!(can_cast(&s, ogre), "creature spells are outside that limit");
}

/// The Feat's restriction takes precedence over a permission to cast another
/// spell: a cascade trigger from the one extra spell casts nothing (Oracle
/// ruling 2019-10-04, CR 702.85a, 101.2).
#[test]
fn irencrag_feat_restriction_beats_cascade_casting_another_spell() {
    use crate::support::game::pin_top;
    let mut s = five_color_setup(&["Irencrag Feat", "Bloodbraid Elf", "Gray Ogre"]);
    let feat = put_in_hand(&mut s, 0, "Irencrag Feat");
    s.set_player_mana_pool(0, "1RRR");
    cast_card(&mut s, feat);
    settle(&mut s);
    let pinned = pin_top(&mut s, &["Gray Ogre"]);
    s.set_player_mana_pool(0, "RRRRG");
    let elf = put_in_hand(&mut s, 0, "Bloodbraid Elf");
    assert!(can_cast(&s, elf), "the one extra spell");
    cast_card(&mut s, elf);
    settle(&mut s);
    assert_eq!(
        zone_of(&s, pinned[0]),
        Some(managym::state::zone::ZoneType::Library),
        "cascade could not cast the Ogre"
    );
}

/// Irencrag Feat restricts casting spells only: once the extra spell is used
/// up, the controller can still play a land (Oracle ruling 2019-10-04).
#[test]
fn irencrag_feat_does_not_stop_playing_lands() {
    let mut s = five_color_setup(&["Irencrag Feat", "Lightning Bolt", "Mountain"]);
    let feat = put_in_hand(&mut s, 0, "Irencrag Feat");
    s.set_player_mana_pool(0, "1RRR");
    cast_card(&mut s, feat);
    settle(&mut s);
    let one = put_in_hand(&mut s, 0, "Lightning Bolt");
    bolt_player(&mut s, one, 1);
    let two = put_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(!can_cast(&s, two));
    let land = put_in_hand(&mut s, 0, "Mountain");
    assert!(
        s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PlayLand { object, .. } if *object == land)),
        "the land drop is still offered"
    );
}
