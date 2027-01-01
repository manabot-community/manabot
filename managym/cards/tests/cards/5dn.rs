//! Fifth Dawn card behavior.

/// Steelshaper's Gift finds only an Equipment card (not another artifact or a
/// creature), reveals it to hand, and shuffles; hand draw triggers are not
/// involved because the card is searched, not drawn.
#[test]
fn steelshaper_s_gift_fetches_only_an_equipment() {
    use crate::support::{
        game::five_color_setup,
        inspect::{library_card, offered_cards, zone_of},
        play::{cast, pass_until, resolve_top, select_card, settle, spend_colorless},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    let mut s = five_color_setup(&["Steelshaper's Gift", "Sword of Fire and Ice", "Sol Ring"]);
    cast(&mut s, "Steelshaper's Gift");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let sword = library_card(&s, 0, "Sword of Fire and Ice");
    assert!(offered_cards(&s).contains(&sword));
    assert!(!offered_cards(&s).contains(&library_card(&s, 0, "Sol Ring")));
    select_card(&mut s, sword);
    settle(&mut s);
    assert_eq!(zone_of(&s, sword), Some(ZoneType::Hand));
}

/// Eternal Witness returns any card type from your graveyard, and the
/// "may" can be declined.
#[test]
fn eternal_witness_returns_a_graveyard_card() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{now, zone_of},
        play::{enter_until_target, resolve_everything},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Eternal Witness", "Lightning Bolt"]);
    let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    enter_until_target(&mut s, "Eternal Witness");
    assert!(s.choose_target(Target::GraveyardCard(now(&s, bolt))));
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Hand));
}

/// A resolving spell that puts Eternal Witness onto the battlefield is already
/// in the graveyard when the trigger is put on the stack, so it can target the
/// spell (CR 608.2n, CR 603.3).
#[test]
fn eternal_witness_returned_by_a_spell_can_target_that_spell() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{now, zone_of},
        play::{cast_card, choose, pass_until, pay_rest, resolve_top},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Cosmic Rebirth", "Eternal Witness"]);
    let witness = plant_in_graveyard(&mut s, 0, "Eternal Witness");
    let rebirth = force_new_card_in_hand(&mut s, 0, "Cosmic Rebirth");
    cast_card(&mut s, rebirth);
    assert!(s.choose_target(Target::GraveyardCard(witness)));
    pay_rest(&mut s);
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert_eq!(zone_of(&s, witness), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, rebirth), Some(ZoneType::Graveyard));
    assert!(s.choose_target(Target::GraveyardCard(now(&s, rebirth))));
}

/// Declining Eternal Witness's "may" leaves the card in the graveyard.
#[test]
fn eternal_witness_may_be_declined() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{now, zone_of},
        play::{command, enter_until_target, resolve_everything},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Eternal Witness", "Lightning Bolt"]);
    let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    enter_until_target(&mut s, "Eternal Witness");
    assert!(s.choose_target(Target::GraveyardCard(now(&s, bolt))));
    s.pass_priority();
    s.pass_priority();
    command(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
}

/// Tapping Mox Opal for exactly the `{1}` a spell costs leaves the CR 601.2g
/// window open while Krark-Clan Ironworks (another mana ability) is still
/// available; only paying the cost closes it (CR 601.2h).
#[test]
fn krark_clan_ironworks_stays_offered_after_the_cost_is_covered() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand, put_onto_battlefield},
        inspect::{has_action, permanent_named},
        play::{cast_card, tap_for_mana},
    };
    use managym::agent::action::Action;

    let mut s = five_color_unfunded_setup(&[
        "Mox Opal",
        "Krark-Clan Ironworks",
        "Chromatic Sphere",
        "Sol Ring",
    ]);
    for name in ["Mox Opal", "Krark-Clan Ironworks", "Sol Ring"] {
        put_onto_battlefield(&mut s, 0, name);
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    let opal = permanent_named(&s, "Mox Opal");
    let sphere = move_to_hand(&mut s, "Chromatic Sphere");
    cast_card(&mut s, sphere);
    tap_for_mana(&mut s, opal);
    assert!(
        has_action(&mut s, |a| matches!(a, Action::ActivateAbility { .. })),
        "KCI must stay offered: {:?}",
        s.action_space()
    );
    assert!(has_action(&mut s, |a| matches!(a, Action::PayCost { .. })));
}

/// Under automatic payment, paying with Krark-Clan Ironworks leaves the
/// artifact to sacrifice as the player's pick (CR 602.2b, CR 118.3): the
/// automatic payer never chooses an object.
#[test]
fn krark_clan_ironworks_sacrifice_is_chosen_under_automatic_payment() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand, put_onto_battlefield},
        play::cast_card,
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_unfunded_setup(&[
        "Krark-Clan Ironworks",
        "Wurmcoil Engine",
        "Sol Ring",
        "Mox Opal",
        "Sol Ring",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    for name in ["Krark-Clan Ironworks", "Sol Ring", "Mox Opal", "Sol Ring"] {
        put_onto_battlefield(&mut s, 0, name);
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    let wurmcoil = move_to_hand(&mut s, "Wurmcoil Engine");
    cast_card(&mut s, wurmcoil);
    assert_eq!(
        s.action_space().kind,
        managym::agent::action::ActionSpaceKind::LookAndSelect,
        "the artifact to sacrifice must be the player's pick: {:?}",
        s.action_space()
    );
    assert!(s
        .action_space()
        .actions
        .iter()
        .all(|a| matches!(a, managym::agent::action::Action::SelectCard { .. })));
}

/// Scenario 1: with `{1}` already covered by Mox Opal, Krark-Clan Ironworks is
/// still offered, so the chosen sacrifices (Myr Retriever, Mox Opal, Scrap
/// Trawler) resolve in order, two mana each time, before the cost is paid
/// (CR 601.2g-h, CR 605.3b). The triggers wait for priority (CR 603.3), and
/// the Sphere spell sits beneath them.
#[test]
fn krark_clan_ironworks_sacrifices_in_a_chosen_order_during_one_payment() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand, put_onto_battlefield},
        inspect::{card_of, now, offered_targets, permanent_named, zone_of},
        play::{activate, cast_card, select_card, tap_for_mana},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{game_object::Target, zone::ZoneType},
    };

    let mut s = five_color_unfunded_setup(&[
        "Mox Opal",
        "Krark-Clan Ironworks",
        "Chromatic Sphere",
        "Scrap Trawler",
        "Myr Retriever",
    ]);
    for name in [
        "Mox Opal",
        "Krark-Clan Ironworks",
        "Scrap Trawler",
        "Myr Retriever",
    ] {
        put_onto_battlefield(&mut s, 0, name);
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    let opal = permanent_named(&s, "Mox Opal");
    let kci = permanent_named(&s, "Krark-Clan Ironworks");
    let objects = ["Myr Retriever", "Mox Opal", "Scrap Trawler"]
        .map(|name| card_of(&s, permanent_named(&s, name)));
    let sphere = move_to_hand(&mut s, "Chromatic Sphere");
    cast_card(&mut s, sphere);
    tap_for_mana(&mut s, opal);
    for object in objects {
        activate(&mut s, kci, 0);
        select_card(&mut s, object);
        crate::support::play::choose_mode(&mut s, 0);
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    }
    assert_eq!(s.game().state.players[0].mana_pool.total(), 7);
    assert!(s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::PayCost { .. })));
    crate::support::play::choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    // Four triggers total: one Myr Retriever plus three Scrap Trawler (one per
    // departed artifact). Opal's mana value 0 leaves its Trawler trigger without
    // a legal target, so it is removed at targeting; the other three choose targets.
    crate::support::play::choose_mode(&mut s, 0);
    assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
    assert_eq!(s.action_space().actions.len(), 4);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 6);
    assert_eq!(s.game().state.stack_objects.len(), 1, "Sphere waits below");
    let [retriever_obj, opal_obj, trawler_obj] = objects;
    let gy = |o| Target::GraveyardCard(now(&s, o));
    let mut expected = vec![
        // Myr Retriever: another artifact card, the later-departing Trawler included.
        vec![gy(trawler_obj), gy(opal_obj)],
        // Scrap Trawler from Trawler (MV 3): strictly lesser, Retriever (2) and Opal (0).
        vec![gy(retriever_obj), gy(opal_obj)],
        // Scrap Trawler from Retriever (MV 2): only Opal; never Retriever or Trawler.
        vec![gy(opal_obj)],
    ];
    let mut prompts: Vec<Vec<Target>> = Vec::new();
    for _ in 0..40 {
        match s.action_space().kind {
            ActionSpaceKind::ChooseTarget => {
                let mut offered = offered_targets(&s);
                prompts.push(offered.clone());
                offered.sort_by_key(|t| format!("{t:?}"));
                assert!(s.choose_target(offered[0]));
            }
            ActionSpaceKind::OrderTriggers => s.step_action(0),
            _ if s.game().state.stack_objects.is_empty() => break,
            _ => s.pass_priority(),
        }
    }
    for v in prompts.iter_mut().chain(expected.iter_mut()) {
        v.sort_by_key(|t| format!("{t:?}"));
    }
    prompts.sort_by_key(|v| format!("{v:?}"));
    expected.sort_by_key(|v| format!("{v:?}"));
    assert_eq!(prompts, expected);
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(zone_of(&s, sphere), Some(ZoneType::Battlefield));
}

/// Contrast to Scenario 1: sacrificed in separate payments (separate priority
/// actions), each departure's triggers are put on the stack before the next
/// sacrifice (CR 603.3), so Myr Retriever cannot target the still-present
/// Scrap Trawler, and a sacrificed artifact is gone from the next choice
/// (CR 701.21a).
#[test]
fn krark_clan_ironworks_sacrifices_across_separate_priority_see_the_graveyard_so_far() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand, put_onto_battlefield},
        inspect::{card_of, now, offered_targets, permanent_named, zone_of},
        play::{activate, cast_card, choose, choose_mode, select_card},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{game_object::Target, zone::ZoneType},
    };

    let mut s = five_color_unfunded_setup(&[
        "Krark-Clan Ironworks",
        "Scrap Trawler",
        "Myr Retriever",
        "Chromatic Sphere",
        "Sol Ring",
    ]);
    for name in ["Krark-Clan Ironworks", "Scrap Trawler", "Myr Retriever"] {
        put_onto_battlefield(&mut s, 0, name);
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    let kci = permanent_named(&s, "Krark-Clan Ironworks");
    let [retriever, trawler] =
        ["Myr Retriever", "Scrap Trawler"].map(|name| card_of(&s, permanent_named(&s, name)));

    // First payment: Retriever departs; no artifact card is in the graveyard,
    // and the still-present Trawler is not a legal target.
    let sphere = move_to_hand(&mut s, "Chromatic Sphere");
    cast_card(&mut s, sphere);
    activate(&mut s, kci, 0);
    select_card(&mut s, retriever);
    choose_mode(&mut s, 0);
    assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    for _ in 0..8 {
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            panic!("Retriever must have no target: {:?}", offered_targets(&s));
        }
        if s.game().state.stack_objects.is_empty() {
            break;
        }
        if s.action_space().kind == ActionSpaceKind::OrderTriggers {
            s.step_action(0);
            continue;
        }
        s.pass_priority();
    }
    assert_eq!(zone_of(&s, retriever), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, trawler), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, sphere), Some(ZoneType::Battlefield));

    // Second payment: Trawler departs and now sees Retriever (MV 2) in the
    // graveyard; Retriever cannot be sacrificed again.
    let ring = move_to_hand(&mut s, "Sol Ring");
    cast_card(&mut s, ring);
    activate(&mut s, kci, 0);
    assert!(
        !s.action_space().actions.iter().any(|a| matches!(
            a, Action::SelectCard { object, .. } if *object == now(&s, retriever)
        )),
        "a sacrificed artifact is not offered again"
    );
    select_card(&mut s, trawler);
    choose_mode(&mut s, 0);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert_eq!(
        offered_targets(&s),
        vec![Target::GraveyardCard(now(&s, retriever))]
    );
}

/// Scenario 2: Chromatic Sphere's ability uses the stack (CR 605.1a), so the
/// four-card loop runs through its payment window: tap Mox Opal, sacrifice
/// Opal, Myr Retriever, and Krark-Clan Ironworks itself (Scrap Trawler stays)
/// for seven mana, pay `{1}` and the Sphere, let the triggers return all four,
/// resolve the ability for a seventh mana and a card, then recast for exactly
/// seven. Two full turns of the loop, then the player declines to go again.
#[test]
fn krark_clan_ironworks_loop_returns_the_engine_for_a_card_each_iteration() {
    use crate::support::{
        game::{five_color_unfunded_setup, put_onto_battlefield},
        inspect::{card_of, library, now, offered_targets, permanent_named, zone_of},
        play::{
            activate, cast_card, choose, choose_mode, pay_rest, resolve_everything, select_card,
            tap_for_mana,
        },
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{game_object::Target, zone::ZoneType},
    };

    const ENGINE: [(&str, u8); 4] = [
        ("Krark-Clan Ironworks", 4),
        ("Myr Retriever", 2),
        ("Chromatic Sphere", 1),
        ("Mox Opal", 0),
    ];
    let mut s = five_color_unfunded_setup(&[
        "Mox Opal",
        "Krark-Clan Ironworks",
        "Chromatic Sphere",
        "Scrap Trawler",
        "Myr Retriever",
    ]);
    // Highest mana value first. Follow these exact cards through each zone change.
    let pieces = ENGINE.map(|(name, cost)| {
        let id = put_onto_battlefield(&mut s, 0, name);
        (card_of(&s, id), cost)
    });
    put_onto_battlefield(&mut s, 0, "Scrap Trawler");
    s.game_mut().scenario_refresh_priority().unwrap();

    let pool = |s: &crate::support::game::Scenario| s.game().state.players[0].mana_pool.total();
    let mut sphere_object = card_of(&s, permanent_named(&s, "Chromatic Sphere"));
    for iteration in 0..2 {
        let before_draw = library(&s, 0).len();
        let opal = permanent_named(&s, "Mox Opal");
        let kci = permanent_named(&s, "Krark-Clan Ironworks");
        let sacrifices = ["Mox Opal", "Myr Retriever", "Krark-Clan Ironworks"]
            .map(|name| card_of(&s, permanent_named(&s, name)));
        let sphere = permanent_named(&s, "Chromatic Sphere");
        activate(&mut s, sphere, 0);
        tap_for_mana(&mut s, opal);
        for object in sacrifices {
            activate(&mut s, kci, 0);
            select_card(&mut s, object);
            choose_mode(&mut s, 0);
        }
        assert_eq!(
            pool(&s),
            7,
            "iteration {iteration}: Opal and three sacrifices"
        );
        // With Ironworks gone nothing is left to activate, so the engine asks
        // which unit of mana pays `{1}` instead of offering PayCost.
        if s.action_space().kind == ActionSpaceKind::PayOrNot {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        }
        assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
        choose_mode(&mut s, 0);
        assert_eq!(
            pool(&s),
            6,
            "iteration {iteration}: Sphere's {{1}} was spent"
        );

        let targets = pieces.map(|(card, _)| Target::GraveyardCard(now(&s, card)));
        let mut chosen = Vec::new();
        for _ in 0..60 {
            match s.action_space().kind {
                ActionSpaceKind::ChooseTarget => {
                    let offered = offered_targets(&s);
                    let pick = targets
                        .into_iter()
                        .find(|t| offered.contains(t) && !chosen.contains(t))
                        .expect("a fresh target is offered");
                    assert!(s.choose_target(pick));
                    chosen.push(pick);
                }
                ActionSpaceKind::OrderTriggers => s.step_action(0),
                ActionSpaceKind::Modal => choose_mode(&mut s, 0),
                _ if s.game().state.stack_objects.is_empty() => break,
                _ => s.pass_priority(),
            }
        }
        assert!(s.game().state.stack_objects.is_empty());
        assert_eq!(pool(&s), 7, "iteration {iteration}: Sphere's mana arrived");
        assert_eq!(
            library(&s, 0).len(),
            before_draw - 1,
            "iteration {iteration}: one draw"
        );
        assert_eq!(chosen.len(), pieces.len());
        for (card, cost) in pieces {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
            let before = pool(&s);
            let current = now(&s, card);
            cast_card(&mut s, current);
            pay_rest(&mut s);
            resolve_everything(&mut s);
            assert_eq!(pool(&s), before - u16::from(cost));
            assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
        }
        assert_eq!(pool(&s), 0);
        let fresh = card_of(&s, permanent_named(&s, "Chromatic Sphere"));
        assert_ne!(fresh, sphere_object, "the recast Sphere is a new object");
        sphere_object = fresh;
        assert_eq!(zone_of(&s, fresh), Some(ZoneType::Battlefield));
    }
    permanent_named(&s, "Scrap Trawler");
}

/// Krark-Clan Ironworks is a sacrifice supply, not a source (CR 605.1, CR 118.3):
/// with itself and one other artifact it yields two sacrifices, four mana, so a
/// `{4}` spell is castable and a `{5}` spell is not.
#[test]
fn krark_clan_ironworks_castability_counts_each_sacrifice_once() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand, put_onto_battlefield},
        inspect::can_cast,
    };

    let mut s = five_color_unfunded_setup(&[
        "Krark-Clan Ironworks",
        "Myr Retriever",
        "Solemn Simulacrum",
        "Gilded Lotus",
    ]);
    for name in ["Krark-Clan Ironworks", "Myr Retriever"] {
        put_onto_battlefield(&mut s, 0, name);
    }
    let four = move_to_hand(&mut s, "Solemn Simulacrum");
    let five = move_to_hand(&mut s, "Gilded Lotus");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, four), "two sacrifices pay {{4}}");
    assert!(!can_cast(&s, five), "no sacrifice is counted twice");
}

/// Activating Chromatic Sphere reserves it as its own sacrifice (CR 602.2b), so
/// Krark-Clan Ironworks cannot offer it during Sphere's own `{1}` window.
#[test]
fn krark_clan_ironworks_cannot_sacrifice_the_artifact_being_activated() {
    use crate::support::{
        game::{five_color_unfunded_setup, put_onto_battlefield},
        inspect::{card_of, now, offered_cards, permanent_named},
        play::activate,
    };

    let mut s =
        five_color_unfunded_setup(&["Krark-Clan Ironworks", "Chromatic Sphere", "Myr Retriever"]);
    for name in ["Krark-Clan Ironworks", "Chromatic Sphere", "Myr Retriever"] {
        put_onto_battlefield(&mut s, 0, name);
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    let sphere = permanent_named(&s, "Chromatic Sphere");
    let kci = permanent_named(&s, "Krark-Clan Ironworks");
    let sphere_card = card_of(&s, sphere);
    let retriever = card_of(&s, permanent_named(&s, "Myr Retriever"));
    let kci_card = card_of(&s, kci);
    activate(&mut s, sphere, 0);
    activate(&mut s, kci, 0);
    let offered = offered_cards(&s);
    assert!(offered.contains(&now(&s, retriever)));
    assert!(offered.contains(&now(&s, kci_card)));
    assert!(!offered.contains(&now(&s, sphere_card)), "{offered:?}");
}

/// Each charge counter pays one activation, so a two-counter Prism alone funds
/// X = 2 for Wizard's Rockets (CR 602.2, CR 605.3b).
#[test]
fn pentad_prism_counters_fund_every_x_it_can_cover() {
    use crate::support::{game::five_color_unfunded_setup, inspect::mode_labels, play::activate};
    use managym::state::{permanent::CounterKind, player::ManaFloats};

    let mut s = five_color_unfunded_setup(&["Wizard's Rockets", "Pentad Prism"]);
    s.game_mut().mana_floats = [ManaFloats::Usable; 2];
    let rockets = s.force_permanent_on_battlefield(0, "Wizard's Rockets");
    let prism = s.force_permanent_on_battlefield(0, "Pentad Prism");
    crate::support::game::set_counters(&mut s, prism, CounterKind::Charge, 2);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, rockets, 0);
    assert_eq!(mode_labels(&s), ["X = 0", "X = 1", "X = 2"]);
}

/// Once Pentad Prism has run out of charge counters, it remains on the
/// battlefield (ruling 2020-08-07).
#[test]
fn pentad_prism_stays_on_the_battlefield_at_zero_counters() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        play::{cast_card, settle},
    };
    use managym::state::{permanent::CounterKind, player::ManaPayment};

    let mut s = five_color_unfunded_setup(&["Pentad Prism", "Sol Ring"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let prism = s.force_permanent_on_battlefield(0, "Pentad Prism");
    crate::support::game::set_counters(&mut s, prism, CounterKind::Charge, 1);
    s.game_mut().scenario_refresh_priority().unwrap();
    let ring = move_to_hand(&mut s, "Sol Ring");
    cast_card(&mut s, ring);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
    let counters = s.game().state.permanents[prism]
        .as_ref()
        .map(|p| p.counter_count(CounterKind::Charge));
    assert_eq!(counters, Some(0));
}

/// A two-counter Pentad Prism pays a two-mana cost by removing both counters
/// in one payment, in manual and automatic modes (CR 602.2, CR 605.3b).
#[test]
fn pentad_prism_removes_both_counters_to_pay_one_spell() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::counters_of,
        play::{activate, cast_card, choose_mode, settle},
    };
    use managym::state::{permanent::CounterKind, player::ManaPayment};

    for payment in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut s = five_color_unfunded_setup(&["Pentad Prism", "Talisman of Dominance"]);
        s.game_mut().mana_payment[0] = payment;
        let prism = s.force_permanent_on_battlefield(0, "Pentad Prism");
        crate::support::game::set_counters(&mut s, prism, CounterKind::Charge, 2);
        s.game_mut().scenario_refresh_priority().unwrap();
        let stone = move_to_hand(&mut s, "Talisman of Dominance");
        cast_card(&mut s, stone);
        if payment == ManaPayment::Manual {
            for _ in 0..2 {
                activate(&mut s, prism, 0);
                choose_mode(&mut s, 0);
            }
        }
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Talisman of Dominance")
                .len(),
            1
        );
        assert_eq!(counters_of(&s, prism, CounterKind::Charge), 0);
    }
}

/// Sunburst counts distinct colors actually spent (CR 702.44a).
#[test]
fn pentad_prism_sunburst_counts_distinct_colors_and_non_cast_entry_has_none() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::counters_of,
        play::{cast, settle},
    };
    use managym::state::permanent::CounterKind;

    for (pool, expected) in [("WU", 2), ("WW", 1)] {
        let mut s = five_color_unfunded_setup(&["Pentad Prism"]);
        s.set_player_mana_pool(0, pool);
        cast(&mut s, "Pentad Prism");
        settle(&mut s);
        let prism = s.battlefield_permanents_named(0, "Pentad Prism")[0];
        assert_eq!(
            counters_of(&s, prism, CounterKind::Charge),
            expected,
            "{pool}"
        );
    }

    let mut s = five_color_unfunded_setup(&["Pentad Prism"]);
    let prism = s.force_permanent_on_battlefield(0, "Pentad Prism");
    assert_eq!(counters_of(&s, prism, CounterKind::Charge), 0);
}

/// The Prism's cost has no `{T}`, so a tapped Prism that entered this turn
/// still removes a counter to pay for a spell (CR 605.1a, CR 602.2).
#[test]
fn pentad_prism_pays_while_tapped_and_on_its_entry_turn() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::counters_of,
        play::{cast, cast_card, settle},
    };
    use managym::state::{permanent::CounterKind, player::ManaPayment};

    let mut s = five_color_unfunded_setup(&["Pentad Prism", "Sol Ring"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "WU");
    cast(&mut s, "Pentad Prism");
    settle(&mut s);
    let prism = s.battlefield_permanents_named(0, "Pentad Prism")[0];
    s.game_mut().state.permanents[prism]
        .as_mut()
        .unwrap()
        .tapped = true;
    s.game_mut().scenario_refresh_priority().unwrap();
    let ring = move_to_hand(&mut s, "Sol Ring");
    cast_card(&mut s, ring);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
    assert_eq!(counters_of(&s, prism, CounterKind::Charge), 1);
}

/// Removing a charge counter for mana is a recorded Command: it replays across
/// a cold snapshot restore and an in-memory fork to the same state digest, and
/// differs from passing priority (CR 602.2, CR 605.3b).
#[test]
fn pentad_prism_counter_removal_replays_across_cold_restore_and_fork() {
    use crate::support::game::five_color_unfunded_setup;
    use managym::{
        decision::Command,
        state::{
            permanent::CounterKind,
            player::{ManaFloats, ManaPayment},
        },
    };

    let mut s = five_color_unfunded_setup(&["Pentad Prism"]);
    s.game_mut().mana_payment[0] = ManaPayment::Manual;
    s.game_mut().mana_floats = [ManaFloats::Usable; 2];
    let prism = s.force_permanent_on_battlefield(0, "Pentad Prism");
    crate::support::game::set_counters(&mut s, prism, CounterKind::Charge, 2);
    s.game_mut().scenario_refresh_priority().unwrap();
    let snapshot = s.snapshot();
    let mut env = snapshot.restore(Default::default()).unwrap();
    let mut cold = snapshot.restore(Default::default()).unwrap();
    let mut fork = env.fork().unwrap();
    let frame = env.semantic_decision_frame().unwrap();
    let command_for = |label: &str| {
        let offer = frame
            .offers
            .iter()
            .find(|o| o.label == label)
            .unwrap_or_else(|| panic!("missing {label}"));
        Command {
            command_id: offer.label.clone(),
            expected_revision: frame.revision,
            offer_id: offer.id.0,
            object_preconditions: vec![],
        }
    };
    let remove = command_for("PriorityActivateAbility");
    let recorded = serde_json::to_string(&remove).unwrap();
    env.execute_semantic_command(&remove).unwrap();
    cold.execute_semantic_command(&serde_json::from_str(&recorded).unwrap())
        .unwrap();
    fork.execute_semantic_command(&remove).unwrap();
    let digest = env.state_digest().unwrap();
    assert_eq!(cold.state_digest().unwrap(), digest);
    assert_eq!(fork.state_digest().unwrap(), digest);

    let mut idle = snapshot.restore(Default::default()).unwrap();
    idle.execute_semantic_command(&command_for("PriorityPassPriority"))
        .unwrap();
    assert_ne!(idle.state_digest().unwrap(), digest);
}

/// Trinket Mage's search offers an artifact with mana value 1 or less and
/// withholds one that costs more; the chosen card is revealed to hand.
#[test]
fn trinket_mage_finds_only_an_artifact_with_mana_value_one_or_less() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup},
        inspect::{library_card, offered_cards, zone_of},
        play::{choose_mode, pass_until, select_card, settle},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    let mut s = five_color_setup(&["Trinket Mage", "Sol Ring", "Sword of Fire and Ice"]);
    enter_battlefield(&mut s, "Trinket Mage");
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    let ring = library_card(&s, 0, "Sol Ring");
    let sword = library_card(&s, 0, "Sword of Fire and Ice");
    assert!(offered_cards(&s).contains(&ring));
    assert!(!offered_cards(&s).contains(&sword));
    select_card(&mut s, ring);
    settle(&mut s);
    assert_eq!(zone_of(&s, ring), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, sword), Some(ZoneType::Library));
}

/// Declining the "may" leaves the library alone, and accepting with only an
/// over-cost artifact present finds nothing: the card stays in the library.
#[test]
fn trinket_mage_may_fail_to_find() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup},
        inspect::{library_card, zone_of},
        play::{choose_mode, pass_until, settle},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    for mode in [0, 1] {
        let mut s = five_color_setup(&["Trinket Mage", "Sword of Fire and Ice"]);
        enter_battlefield(&mut s, "Trinket Mage");
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, mode);
        settle(&mut s);
        let sword = library_card(&s, 0, "Sword of Fire and Ice");
        assert_eq!(zone_of(&s, sword), Some(ZoneType::Library));
    }
}

/// Auriok Salvagers returns only an artifact card with mana value 1 or less
/// from its controller's graveyard.
#[test]
fn auriok_salvagers_returns_a_cheap_artifact_only() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard, put_onto_battlefield},
        inspect::{now, zone_of},
        play::{activate_named, resolve_everything},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Auriok Salvagers", "Sol Ring", "Sword of Fire and Ice"]);
    put_onto_battlefield(&mut s, 0, "Auriok Salvagers");
    s.game_mut().scenario_refresh_priority().unwrap();
    let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    let sword = plant_in_graveyard(&mut s, 0, "Sword of Fire and Ice");
    activate_named(&mut s, "Auriok Salvagers", 0);
    assert!(!s.choose_target(Target::GraveyardCard(now(&s, sword))));
    assert!(s.choose_target(Target::GraveyardCard(now(&s, ring))));
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, ring), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, sword), Some(ZoneType::Graveyard));
}

/// Crucible of Worlds lets you play lands, and only lands, from your own graveyard.
#[test]
fn crucible_of_worlds_plays_your_graveyard_lands_only() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{can_play_land, permanent_of, zone_of},
        play::choose,
    };
    use managym::{agent::action::Action, state::zone::ZoneType};
    let mut s = five_color_setup(&["Crucible of Worlds", "Gray Ogre"]);
    let mine = plant_in_graveyard(&mut s, 0, "Forest");
    let second = plant_in_graveyard(&mut s, 0, "Plains");
    let theirs = plant_in_graveyard(&mut s, 1, "Forest");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_play_land(&s, mine));
    s.force_permanent_on_battlefield(0, "Crucible of Worlds");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_play_land(&s, mine));
    assert!(!can_play_land(&s, theirs));
    assert!(!can_play_land(&s, ogre));
    assert!(can_play_land(&s, second));
    choose(
        &mut s,
        |a| matches!(a, Action::PlayLand { object, .. } if *object == mine),
    );
    assert!(permanent_of(&s, mine).is_some());
    assert!(!can_play_land(&s, second));
    assert_eq!(zone_of(&s, second), Some(ZoneType::Graveyard));
}

#[allow(unused_imports)]
mod nights_whisper_tests {
    use crate::support::{
        game::{
            five_color_setup, five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard,
        },
        inspect::{counters_of, offered_targets, permanent_named, zone_of},
        play::{cast_card, resolve_everything},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};

    #[test]
    fn nights_whisper_draws_two_and_loses_two_life() {
        let mut s = five_color_setup(&["Night's Whisper"]);
        let card = force_new_card_in_hand(&mut s, 0, "Night's Whisper");
        let hand = s.zone_size(0, ZoneType::Hand);
        s.set_player_mana_pool(0, "1B");
        cast_card(&mut s, card);
        resolve_everything(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        assert_eq!(s.life(0), 18);
    }
}

/// Crucible of Worlds grants land plays only: a graveyard land's cycling stays
/// unavailable (ruling 2018-07-13), and the play still spends the one land
/// drop per turn (CR 305.2) in your own main phase.
#[test]
fn crucible_of_worlds_grants_no_cycling_and_keeps_land_drop_timing() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand, plant_in_graveyard},
        inspect::{can_activate_card, can_play_land},
    };
    let mut s = five_color_unfunded_setup(&["Crucible of Worlds", "Indatha Triome", "Forest"]);
    s.force_permanent_on_battlefield(0, "Crucible of Worlds");
    let triome = plant_in_graveyard(&mut s, 0, "Indatha Triome");
    s.set_player_mana_pool(0, "3");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_play_land(&s, triome));
    assert!(!can_activate_card(&s, triome), "cycling stays hand-only");

    let forest = move_to_hand(&mut s, "Forest");
    crate::support::play::play_land(&mut s, "Forest");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_play_land(&s, triome), "the land drop is spent");
    let _ = forest;
}
