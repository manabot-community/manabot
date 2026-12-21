#[test]
fn crucible_nashi_exiles_and_casts_a_legendary_permanent_copy() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard},
        inspect::{card_of, permanent_named, zone_of},
        play::{attack_with, choose, pay_rest, resolve_top, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            game_object::{ObjectKind, Target},
            zone::ZoneType,
        },
    };
    let mut s = five_color_setup(&["Nashi, Moon's Legacy", "Squee, the Immortal"]);
    let nashi = s.force_permanent_on_battlefield(0, "Nashi, Moon's Legacy");
    clear_summoning_sickness(&mut s, nashi);
    let squee = plant_in_graveyard(&mut s, 0, "Squee, the Immortal");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    s.set_player_mana_pool(0, "1RR");
    attack_with(&mut s, nashi);
    assert!(s.choose_target(Target::GraveyardCard(squee)));
    resolve_top(&mut s);
    choose(&mut s, |a| {
        matches!(a, managym::agent::action::Action::SelectCard { .. })
    });
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, squee), Some(ZoneType::Exile));
    let squee = permanent_named(&s, "Squee, the Immortal");
    assert_eq!(s.game().state[card_of(&s, squee)].kind(), ObjectKind::Token);
}

#[test]
fn crucible_nashi_offers_the_normal_x_cost_or_decline_during_resolution() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard},
        inspect::{counters, permanent_named, zone_of},
        play::{attack_with, choose, choose_mode, pay_rest, resolve_top, settle},
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{game_object::Target, zone::ZoneType},
    };

    for cast_copy in [false, true] {
        let mut s = five_color_setup(&["Nashi, Moon's Legacy", "Mikaeus, the Lunarch"]);
        let nashi = s.force_permanent_on_battlefield(0, "Nashi, Moon's Legacy");
        clear_summoning_sickness(&mut s, nashi);
        let mikaeus = plant_in_graveyard(&mut s, 0, "Mikaeus, the Lunarch");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        s.set_player_mana_pool(0, "2W");
        attack_with(&mut s, nashi);
        assert!(s.choose_target(Target::GraveyardCard(mikaeus)));
        resolve_top(&mut s);
        choose(&mut s, |a| {
            if cast_copy {
                matches!(a, Action::SelectCard { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        if cast_copy {
            choose_mode(&mut s, 2);
            pay_rest(&mut s);
            settle(&mut s);
            assert_eq!(counters(&s, permanent_named(&s, "Mikaeus, the Lunarch")), 2);
        } else {
            settle(&mut s);
            assert!(s
                .battlefield_permanents_named(0, "Mikaeus, the Lunarch")
                .is_empty());
        }
        assert_eq!(zone_of(&s, mikaeus), Some(ZoneType::Exile));
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
    }
}

/// Mana value 3 or less may enter the battlefield; a larger card goes to hand.
/// Either way its owner gains 3 life.
#[test]
fn cosmic_rebirth_returns_big_card_to_hand_and_gains_life() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::zone_of,
        play::{cast_card, pay_rest, resolve_everything},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Cosmic Rebirth", "Wurmcoil Engine"]);
    let engine = plant_in_graveyard(&mut s, 0, "Wurmcoil Engine");
    let card = force_new_card_in_hand(&mut s, 0, "Cosmic Rebirth");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::GraveyardCard(engine)));
    pay_rest(&mut s);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, engine), Some(ZoneType::Hand));
    s.assert_life(0, 23);
}

/// Mana value 3 or less: the owner may put it onto the battlefield, and still gains 3.
#[test]
fn cosmic_rebirth_puts_a_small_card_onto_the_battlefield() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::zone_of,
        play::{cast_card, pay_rest, resolve_everything},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Cosmic Rebirth", "Gray Ogre"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let card = force_new_card_in_hand(&mut s, 0, "Cosmic Rebirth");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    pay_rest(&mut s);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Battlefield));
    s.assert_life(0, 23);
}

/// Declining the optional put leaves a small card to go to hand instead.
#[test]
fn cosmic_rebirth_declined_small_card_goes_to_hand() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::zone_of,
        play::{cast_card, choose, pay_rest, resolve_everything},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Cosmic Rebirth", "Gray Ogre"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let card = force_new_card_in_hand(&mut s, 0, "Cosmic Rebirth");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    pay_rest(&mut s);
    crate::support::play::pass_until(&mut s, managym::agent::action::ActionSpaceKind::Modal);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
    s.assert_life(0, 23);
}

/// Karn's power and toughness equal the greatest mana value among artifacts
/// its controller controls, itself included.
#[test]
fn karn_legacy_reforged_is_as_big_as_the_greatest_artifact() {
    use crate::support::game::five_color_setup;
    let mut s = five_color_setup(&["Karn, Legacy Reforged", "Ichor Wellspring"]);
    let karn = s.force_permanent_on_battlefield(0, "Karn, Legacy Reforged");
    s.force_permanent_on_battlefield(0, "Ichor Wellspring");
    let c = s.game().characteristics(karn);
    assert_eq!((c.power, c.toughness), (5, 5));
}

/// Karn adds `{C}` for each artifact at upkeep, and the mana survives the
/// steps that follow until end of turn.
#[test]
fn karn_legacy_reforged_upkeep_mana_persists_through_the_turn() {
    use crate::support::{game::five_color_unfunded_setup, play::settle};
    use managym::flow::turn::StepKind;

    let mut s = five_color_unfunded_setup(&["Karn, Legacy Reforged", "Ichor Wellspring"]);
    s.force_permanent_on_battlefield(0, "Karn, Legacy Reforged");
    s.force_permanent_on_battlefield(0, "Ichor Wellspring");
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Upkeep);
    settle(&mut s);
    s.advance_to_step(StepKind::Main);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
}

/// Karn, Legacy Reforged rulings 2023-05-12: the upkeep ability uses the
/// stack and counts artifacts as it resolves, and its mana pays for
/// artifact spells but not nonartifact spells.
#[test]
fn karn_legacy_reforged_counts_on_resolution_and_only_pays_for_artifacts() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{castable, settle},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_unfunded_setup(&[
        "Karn, Legacy Reforged",
        "Ichor Wellspring",
        "Mox Amber",
        "Changeling Wayfinder",
        "Fire Nation Cadets",
    ]);
    s.force_permanent_on_battlefield(0, "Karn, Legacy Reforged");
    s.force_permanent_on_battlefield(0, "Ichor Wellspring");
    let cadets = s.force_permanent_on_battlefield(0, "Fire Nation Cadets");
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "an ability, not a mana ability"
    );
    s.force_permanent_on_battlefield(0, "Mox Amber");
    settle(&mut s);
    s.advance_to_step(StepKind::Main);
    assert_eq!(
        s.game().state.players[0].mana_pool.total(),
        3,
        "counted on resolution"
    );
    let wayfinder = force_new_card_in_hand(&mut s, 0, "Changeling Wayfinder");
    let artifact = force_new_card_in_hand(&mut s, 0, "Ichor Wellspring");
    assert!(!castable(&mut s, wayfinder), "no nonartifact spells");
    assert!(castable(&mut s, artifact));
    // Ruling: the mana also pays for activated abilities of nonartifacts.
    s.allow_priority_floats();
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(crate::support::play::offers_ability(&mut s, cadets, 0));
    crate::support::play::activate(&mut s, cadets, 0);
    settle(&mut s);
    assert_eq!(
        s.game().state.players[0].mana_pool.total(),
        1,
        "{{2}} paid from the restricted pool"
    );
}

/// Karn, Legacy Reforged ruling 2023-05-12: its characteristic-defining
/// power and toughness apply in every zone, counting the other artifacts
/// its controller has on the battlefield.
#[test]
fn karn_legacy_reforged_is_as_big_as_the_greatest_artifact_in_every_zone() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand, move_card};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Karn, Legacy Reforged", "Ichor Wellspring"]);
    s.force_permanent_on_battlefield(0, "Ichor Wellspring");
    let mut karn = force_new_card_in_hand(&mut s, 0, "Karn, Legacy Reforged");
    assert_eq!(s.game().object_pt(karn), (2, 2), "hand");
    for zone in [ZoneType::Graveyard, ZoneType::Exile, ZoneType::Library] {
        karn = move_card(&mut s, karn, zone);
        assert_eq!(s.game().object_pt(karn), (2, 2), "{zone:?}");
    }
}
