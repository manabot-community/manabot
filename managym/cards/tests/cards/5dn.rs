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
    let sphere = move_to_hand(&mut s, "Wurmcoil Engine");
    cast_card(&mut s, sphere);
    assert_ne!(
        s.action_space().kind,
        managym::agent::action::ActionSpaceKind::Priority,
        "the artifact to sacrifice must be the player's pick: {:?}",
        s.action_space()
    );
}

/// Scenario 1: with `{1}` already covered by Mox Opal, Krark-Clan Ironworks is
/// still offered, so the chosen sacrifices (Myr Retriever, Mox Opal, Scrap
/// Trawler) resolve in order, one mana each time, before the cost is paid
/// (CR 601.2g-h, CR 605.3b). The triggers wait for priority (CR 603.3), and
/// Sphere's ability sits beneath them.
#[test]
fn krark_clan_ironworks_sacrifices_in_a_chosen_order_during_one_payment() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand, put_onto_battlefield},
        inspect::{card_of, offered_targets, permanent_named, zone_of},
        play::{activate, cast_card, select_card, tap_for_mana},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::zone::ZoneType,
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
    assert!(
        s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. }))
    );
    crate::support::play::choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    // Opal, Retriever, and Trawler each left; Opal's mana value 0 leaves its
    // Trawler trigger without a legal target, so four of the five wait to be ordered.
    crate::support::play::choose_mode(&mut s, 0);
    assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
    assert_eq!(s.action_space().actions.len(), 4);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 6);
    assert_eq!(s.game().state.stack_objects.len(), 1, "Sphere waits below");
    let mut targeted = 0;
    for _ in 0..40 {
        match s.action_space().kind {
            ActionSpaceKind::ChooseTarget => {
                let offered = offered_targets(&s);
                assert!(s.choose_target(offered[0]));
                targeted += 1;
            }
            ActionSpaceKind::OrderTriggers => s.step_action(0),
            _ if s.game().state.stack_objects.is_empty() => break,
            _ => s.pass_priority(),
        }
    }
    assert!(targeted >= 3, "each live trigger chose a target: {targeted}");
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(zone_of(&s, sphere), Some(ZoneType::Battlefield));
}
