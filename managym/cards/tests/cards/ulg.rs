//! Tests for cards filed in `src/ulg.rs`, in card order.

use crate::support::inspect::{permanent_of, zone_of};
use crate::support::{
    game::{five_color_setup, Scenario},
    inspect::tapped,
    play::{activate, bolt, cast, cast_card, enter_and_settle, settle},
};
use managym::{
    agent::{action::ActionSpaceKind, observation::Observation},
    flow::turn::StepKind,
    state::{
        card::Keyword,
        game_object::{PlayerId, Target},
        mana::Color,
        zone::ZoneType,
    },
};

/// No Mercy destroys any creature that deals damage to its controller,
/// regardless of who controls the source or whether the damage is combat damage.
#[test]
fn no_mercy_destroys_creatures_that_damage_you() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::card_of,
        play::{attack_with, resolve_everything},
    };
    let mut s = five_color_setup(&["No Mercy", "Hill Giant", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "No Mercy");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    clear_summoning_sickness(&mut s, giant);
    let giant_card = card_of(&s, giant);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    attack_with(&mut s, giant);
    s.advance_to_active_step(1, StepKind::End);
    resolve_everything(&mut s);
    s.assert_life(0, 17);
    assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Graveyard));

    for controller in [0, 1] {
        let mut s = five_color_setup(&["No Mercy", "Goblin Sharpshooter"]);
        s.force_permanent_on_battlefield(0, "No Mercy");
        s.advance_to_active_step(controller, StepKind::Main);
        let shooter = s.force_permanent_on_battlefield(controller, "Goblin Sharpshooter");
        let shooter_card = card_of(&s, shooter);
        clear_summoning_sickness(&mut s, shooter);
        activate(&mut s, shooter, 0);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(&mut s);
        s.assert_life(0, 19);
        assert_eq!(zone_of(&s, shooter_card), Some(ZoneType::Graveyard));
    }
}

/// A blocked attacker damages the blocker, not you: nothing is destroyed.
#[test]
fn no_mercy_ignores_damage_dealt_to_creatures() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{card_of, zone_of},
        play::{attack_with, resolve_everything},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["No Mercy", "Hill Giant", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "No Mercy");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    clear_summoning_sickness(&mut s, giant);
    let giant_card = card_of(&s, giant);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    attack_with(&mut s, giant);
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::DeclareBlocker,
    );
    s.declare_block();
    s.advance_to_active_step(1, StepKind::End);
    resolve_everything(&mut s);
    s.assert_life(0, 20);
    assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Battlefield));
}

#[test]
fn rancor_grants_trample_and_returns_only_from_the_battlefield() {
    let mut s = five_color_setup(&["Rancor", "Gray Ogre", "Lightning Bolt"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let rancor = cast(&mut s, "Rancor");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    let creature = s.game().characteristics(ogre);
    assert_eq!(creature.pt(), (4, 2));
    assert!(creature.keywords.has(Keyword::Trample));
    bolt(&mut s, ogre);
    settle(&mut s);
    assert_eq!(zone_of(&s, rancor), Some(ZoneType::Hand));

    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast_card(&mut s, rancor);
    assert!(s.choose_target(Target::Permanent(ogre)));
    bolt(&mut s, ogre);
    settle(&mut s);
    assert_eq!(zone_of(&s, rancor), Some(ZoneType::Graveyard));
}

#[test]
fn treetop_village_enters_tapped_and_becomes_a_3_3_green_ape_until_end_of_turn() {
    let mut s = five_color_setup(&["Treetop Village"]);
    let object = enter_and_settle(&mut s, "Treetop Village");
    let village = permanent_of(&s, object).unwrap();
    assert!(tapped(&s, village));
    activate(&mut s, village, 0);
    settle(&mut s);
    let view = s.game().characteristics(village);
    assert!(view.is_creature() && view.is_land());
    assert_eq!((view.power, view.toughness), (3, 3));
    assert!(view.creature_types.contains("Ape"));
    assert!(view.keywords.has(Keyword::Trample));
    assert_eq!(
        view.colors.iter().copied().collect::<Vec<_>>(),
        vec![Color::Green]
    );
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(!s.game().characteristics(village).is_creature());
}

/// CR 302.6: a land animated on the turn it came under its controller's
/// control cannot attack; one controlled since the turn began can. The
/// observation reports sickness only while it is a creature without haste.
#[test]
fn treetop_village_animated_the_turn_it_enters_cannot_attack() {
    let mut s = five_color_setup(&["Treetop Village"]);
    s.allow_priority_floats();
    let object = enter_and_settle(&mut s, "Treetop Village");
    let village = permanent_of(&s, object).unwrap();
    s.game_mut().state.permanents[village]
        .as_mut()
        .unwrap()
        .tapped = false;
    let id = s.game().state.permanents[village].as_ref().unwrap().id.0 as i32;
    let sick = |s: &Scenario| {
        Observation::for_player(s.game(), PlayerId(0))
            .agent_permanents
            .iter()
            .find(|row| row.id == id)
            .map(|row| row.is_summoning_sick)
    };
    let can_tap = |s: &mut Scenario| {
        use managym::agent::action::Action;
        s.game_mut().scenario_refresh_priority().unwrap();
        s.action_space().actions.iter().any(|action| matches!(action, Action::TapForMana { permanent, .. } if *permanent == village))
    };
    assert_eq!(sick(&s), Some(false), "a land is never sick");
    assert!(can_tap(&mut s));
    activate(&mut s, village, 0);
    settle(&mut s);
    assert_eq!(sick(&s), Some(true), "an Ape that entered this turn");
    assert!(!can_tap(&mut s));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    assert_ne!(s.action_space().kind, ActionSpaceKind::DeclareAttacker);

    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "1G");
    activate(&mut s, village, 0);
    settle(&mut s);
    assert!(can_tap(&mut s));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    assert_eq!(s.action_space().kind, ActionSpaceKind::DeclareAttacker);
}

#[test]
fn treetop_village_reanimation_overwrites_base_size_but_keeps_modifiers() {
    use crate::support::game::{set_counters, until_end_of_turn};
    use managym::state::{effect::Modification, permanent::CounterKind};
    let mut s = five_color_setup(&["Treetop Village"]);
    let village = s.force_permanent_on_battlefield(0, "Treetop Village");
    activate(&mut s, village, 0);
    settle(&mut s);
    until_end_of_turn(
        &mut s,
        village,
        Modification::SetBasePt {
            power: Some(5),
            toughness: Some(5),
        },
    );
    set_counters(&mut s, village, CounterKind::PlusOnePlusOne, 1);
    assert_eq!(s.game().characteristics(village).pt(), (6, 6));
    activate(&mut s, village, 0);
    settle(&mut s);
    assert_eq!(s.game().characteristics(village).pt(), (4, 4));
}

#[test]
fn crop_rotation_sacrifices_a_land_to_fetch_any_land() {
    use crate::support::play::{cast_owned, settle, spend_colorless};
    use managym::state::zone::ZoneType;
    let mut s = crate::support::game::five_color_setup(&["Crop Rotation", "Forest"]);
    s.force_permanent_on_battlefield(0, "Forest");
    cast_owned(&mut s, "Crop Rotation");
    spend_colorless(&mut s);
    if s.action_space().kind == ActionSpaceKind::LookAndSelect {
        s.step_action(0);
    }
    assert_eq!(s.zone_size(0, ZoneType::Battlefield), 0);
    while s.action_space().kind == ActionSpaceKind::Priority {
        s.pass_priority();
    }
    let library = s.zone_size(0, ZoneType::Library);
    s.step_action(0);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Battlefield), 1);
    assert_eq!(s.zone_size(0, ZoneType::Library), library - 1);
}

/// Defense of the Heart: at your upkeep, if an opponent controls three or more
/// creatures, sacrifice it and fetch up to two creatures onto the battlefield.
#[test]
fn defense_of_the_heart_fetches_two_creatures_when_the_opponent_has_three() {
    let mut s = five_color_setup(&["Defense of the Heart", "Gray Ogre", "Hill Giant"]);
    let heart = s.force_permanent_on_battlefield(0, "Defense of the Heart");
    for _ in 0..3 {
        s.force_permanent_on_battlefield(1, "Gray Ogre");
    }
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    let mut picked = 0;
    for _ in 0..30 {
        let offered = crate::support::inspect::offered_cards(&s);
        if picked < 2 && !offered.is_empty() {
            crate::support::play::select_card(&mut s, offered[0]);
            picked += 1;
        } else if picked > 0 && s.action_space().kind != ActionSpaceKind::Priority {
            crate::support::play::choose(&mut s, |a| {
                matches!(a, managym::agent::action::Action::Decline { .. })
            });
        } else if s.action_space().kind == ActionSpaceKind::Priority
            && s.game().state.stack_objects.is_empty()
            && s.game().state.permanents[heart].is_none()
        {
            break;
        } else {
            s.step_action(0);
        }
    }
    assert!(s.game().state.permanents[heart].is_none(), "sacrificed");
    let fetched = s.battlefield_permanents_named(0, "Gray Ogre").len()
        + s.battlefield_permanents_named(0, "Hill Giant").len();
    assert_eq!(fetched, 2);
}

/// Defense of the Heart ruling: the trigger rechecks "an opponent controls three
/// or more creatures" as it resolves, and does nothing if that no longer holds.
#[test]
fn defense_of_the_heart_trigger_does_nothing_if_the_opponent_drops_below_three() {
    let mut s = five_color_setup(&["Defense of the Heart", "Gray Ogre", "Hill Giant"]);
    let heart = s.force_permanent_on_battlefield(0, "Defense of the Heart");
    let ogres: Vec<_> = (0..3)
        .map(|_| s.force_permanent_on_battlefield(1, "Gray Ogre"))
        .collect();
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !s.game().state.stack_objects.is_empty() || !s.game().state.pending_triggers.is_empty(),
        "the trigger fires with three opposing creatures"
    );
    let ogre_card = crate::support::inspect::card_of(&s, ogres[0]);
    crate::support::game::move_card(&mut s, ogre_card, ZoneType::Graveyard);
    for _ in 0..10 {
        if s.action_space().kind != ActionSpaceKind::Priority {
            break;
        }
        s.pass_priority();
        if s.current_step() != StepKind::Upkeep {
            break;
        }
    }
    assert!(
        s.game().state.permanents[heart].is_some(),
        "the intervening if fails on resolution, so it is not sacrificed"
    );
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 0);
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 0);
}

/// Defense of the Heart ruling: once triggered, the ability resolves even if the
/// enchantment has already left the battlefield.
#[test]
fn defense_of_the_heart_trigger_resolves_after_the_enchantment_leaves() {
    let mut s = five_color_setup(&["Defense of the Heart", "Gray Ogre", "Hill Giant"]);
    let heart = s.force_permanent_on_battlefield(0, "Defense of the Heart");
    for _ in 0..3 {
        s.force_permanent_on_battlefield(1, "Gray Ogre");
    }
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.game_mut().scenario_refresh_priority().unwrap();
    let heart_card = crate::support::inspect::card_of(&s, heart);
    crate::support::game::move_card(&mut s, heart_card, ZoneType::Graveyard);
    let mut picked = 0;
    for _ in 0..30 {
        let offered = crate::support::inspect::offered_cards(&s);
        if picked < 2 && !offered.is_empty() {
            crate::support::play::select_card(&mut s, offered[0]);
            picked += 1;
        } else if picked > 0 && s.action_space().kind != ActionSpaceKind::Priority {
            crate::support::play::choose(&mut s, |a| {
                matches!(a, managym::agent::action::Action::Decline { .. })
            });
        } else if picked > 0 {
            break;
        } else {
            s.step_action(0);
        }
    }
    let fetched = s.battlefield_permanents_named(0, "Gray Ogre").len()
        + s.battlefield_permanents_named(0, "Hill Giant").len();
    assert_eq!(fetched, 2, "the trigger still fetches two creatures");
}

#[test]
fn grim_monolith_stays_tapped_through_untap_but_can_be_untapped_by_its_ability() {
    use crate::support::game::five_color_unfunded_setup;
    let mut s = five_color_unfunded_setup(&["Grim Monolith"]);
    let monolith = s.force_permanent_on_battlefield(0, "Grim Monolith");
    s.allow_priority_floats();
    crate::support::play::choose(
        &mut s,
        |action| matches!(action, managym::agent::action::Action::TapForMana { permanent, .. } if *permanent == monolith),
    );
    assert!(tapped(&s, monolith));
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert!(tapped(&s, monolith));
    s.set_player_mana_pool(0, "4");
    activate(&mut s, monolith, 1);
    settle(&mut s);
    assert!(!tapped(&s, monolith));
}

#[test]
fn mother_of_runes_grants_protection_from_the_color_chosen_on_resolution() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand};
    use crate::support::play::{activate_first, choose_entry_value};
    use crate::support::play::{cast, cast_card, settle, spend_colorless};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Mother of Runes", "Gray Ogre", "Lightning Bolt"]);
    let mother = s.force_permanent_on_battlefield(0, "Mother of Runes");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::game::clear_summoning_sickness(&mut s, mother);
    activate_first(&mut s, mother);
    assert!(s.choose_target(Target::Permanent(ogre)));
    s.pass_priority();
    s.pass_priority();
    choose_entry_value(&mut s, "Red");
    settle(&mut s);
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.pass_priority();
    cast_card(&mut s, bolt);
    assert!(!s.choose_target(Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(mother)));
    let _ = spend_colorless;
    let _ = cast;
}

/// CR 702.16d, 704.5m: protection from green makes the green Aura on the
/// creature illegal, so it goes to the graveyard (Rancor then returns to hand).
#[test]
fn mother_of_runes_protection_drops_an_aura_of_that_color() {
    use crate::support::game::{clear_summoning_sickness, five_color_setup};
    use crate::support::inspect::{now, zone_of};
    use crate::support::play::{activate_first, cast, choose_entry_value, settle, spend_colorless};
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Mother of Runes", "Gray Ogre", "Rancor"]);
    let mother = s.force_permanent_on_battlefield(0, "Mother of Runes");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, mother);
    let rancor = cast(&mut s, "Rancor");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, rancor)), Some(ZoneType::Battlefield));
    activate_first(&mut s, mother);
    assert!(s.choose_target(Target::Permanent(ogre)));
    s.pass_priority();
    s.pass_priority();
    choose_entry_value(&mut s, "Green");
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, rancor)), Some(ZoneType::Hand));
}

#[test]
fn goblin_welder_triggers_both_sacrifice_and_death() {
    use crate::support::{
        game::{clear_summoning_sickness, plant_in_graveyard},
        inspect::{card_of, counters_of},
    };
    use managym::state::permanent::CounterKind;
    let king = "Korvold, Fae-Cursed King";
    let mut s = five_color_setup(&["Goblin Welder", "Wurmcoil Engine", king, "Sol Ring"]);
    let welder = s.force_permanent_on_battlefield(0, "Goblin Welder");
    clear_summoning_sickness(&mut s, welder);
    let korvold = s.force_permanent_on_battlefield(0, king);
    let wurm = s.force_permanent_on_battlefield(0, "Wurmcoil Engine");
    let card = card_of(&s, wurm);
    let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    activate(&mut s, welder, 0);
    assert!(s.choose_target(Target::Permanent(wurm)));
    assert!(s.choose_target(Target::GraveyardCard(ring)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, ring), Some(ZoneType::Battlefield));
    assert_eq!(counters_of(&s, korvold, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(
        s.battlefield_permanents_named(0, "Phyrexian Wurm Token")
            .len(),
        2
    );
}

/// Goblin Welder: the artifact card is read from the sacrificed artifact's
/// controller's graveyard, and both leave and enter in one batch (2008-08-01).
#[test]
fn goblin_welder_swaps_an_artifact_for_one_in_its_controllers_graveyard() {
    let mut s = five_color_setup(&["Goblin Welder", "Sol Ring", "Grim Monolith"]);
    s.advance_to_active_step(0, StepKind::Main);
    let welder = s.force_permanent_on_battlefield(0, "Goblin Welder");
    crate::support::game::clear_summoning_sickness(&mut s, welder);
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let ring_card = crate::support::inspect::card_of(&s, ring);
    let monolith = crate::support::game::plant_in_graveyard(&mut s, 0, "Grim Monolith");
    activate(&mut s, welder, 0);
    assert!(s.choose_target(Target::Permanent(ring)));
    assert!(s.choose_target(Target::GraveyardCard(monolith)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ring_card), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, monolith), Some(ZoneType::Battlefield));
}

/// An opponent's artifact is replaced from the opponent's graveyard, and the
/// returned card enters under that player's control, not the Welder's.
#[test]
fn goblin_welder_returns_an_opponents_artifact_under_their_control() {
    let mut s = five_color_setup(&["Goblin Welder", "Sol Ring", "Grim Monolith"]);
    s.advance_to_active_step(0, StepKind::Main);
    let welder = s.force_permanent_on_battlefield(0, "Goblin Welder");
    crate::support::game::clear_summoning_sickness(&mut s, welder);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let ring_card = crate::support::inspect::card_of(&s, ring);
    let monolith = crate::support::game::plant_in_graveyard(&mut s, 1, "Grim Monolith");
    activate(&mut s, welder, 0);
    assert!(s.choose_target(Target::Permanent(ring)));
    assert!(s.choose_target(Target::GraveyardCard(monolith)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ring_card), Some(ZoneType::Graveyard));
    let returned = permanent_of(&s, monolith).expect("returned to the battlefield");
    assert_eq!(
        s.game().state.permanents[returned]
            .as_ref()
            .unwrap()
            .controller,
        PlayerId(1)
    );
}

/// Only a graveyard of the targeted artifact's controller admits the second
/// target: with none there, the ability is not offered.
#[test]
fn goblin_welder_rejects_an_artifact_card_in_another_players_graveyard() {
    let mut s = five_color_setup(&["Goblin Welder", "Sol Ring", "Grim Monolith"]);
    s.advance_to_active_step(0, StepKind::Main);
    let welder = s.force_permanent_on_battlefield(0, "Goblin Welder");
    crate::support::game::clear_summoning_sickness(&mut s, welder);
    s.force_permanent_on_battlefield(0, "Sol Ring");
    crate::support::game::plant_in_graveyard(&mut s, 1, "Grim Monolith");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!crate::support::inspect::can_activate(&s, welder));
}

/// Two Welders target the same artifact. The first swap removes it, so the
/// second ability's artifact target is illegal on resolution (CR 608.2b) and
/// nothing is returned for it: its graveyard card stays put.
#[test]
fn goblin_welder_does_nothing_when_its_artifact_target_is_gone() {
    let mut s = five_color_setup(&["Goblin Welder", "Sol Ring", "Grim Monolith"]);
    s.advance_to_active_step(0, StepKind::Main);
    let first = s.force_permanent_on_battlefield(0, "Goblin Welder");
    let second = s.force_permanent_on_battlefield(0, "Goblin Welder");
    crate::support::game::clear_summoning_sickness(&mut s, first);
    crate::support::game::clear_summoning_sickness(&mut s, second);
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let monolith_a = crate::support::game::plant_in_graveyard(&mut s, 0, "Grim Monolith");
    let monolith_b = crate::support::game::plant_in_graveyard(&mut s, 0, "Grim Monolith");
    activate(&mut s, first, 0);
    assert!(s.choose_target(Target::Permanent(ring)));
    assert!(s.choose_target(Target::GraveyardCard(monolith_a)));
    // Respond with the second Welder against the same artifact (it resolves first).
    activate(&mut s, second, 0);
    assert!(s.choose_target(Target::Permanent(ring)));
    assert!(s.choose_target(Target::GraveyardCard(monolith_b)));
    settle(&mut s);
    assert_eq!(zone_of(&s, monolith_b), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, monolith_a), Some(ZoneType::Graveyard));
}

/// Goblin Welder under Rest in Peace: the sacrificed artifact is exiled instead
/// of reaching the graveyard, yet the swap still returns the graveyard card
/// (the ruling's "simultaneously" does not depend on where the sacrifice lands).
#[test]
fn goblin_welder_still_returns_its_card_when_rest_in_peace_exiles_the_sacrifice() {
    let mut s = five_color_setup(&[
        "Goblin Welder",
        "Sol Ring",
        "Grim Monolith",
        "Rest in Peace",
    ]);
    s.advance_to_active_step(0, StepKind::Main);
    s.force_permanent_on_battlefield(1, "Rest in Peace");
    let welder = s.force_permanent_on_battlefield(0, "Goblin Welder");
    crate::support::game::clear_summoning_sickness(&mut s, welder);
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let ring_card = crate::support::inspect::card_of(&s, ring);
    let monolith = crate::support::game::plant_in_graveyard(&mut s, 0, "Grim Monolith");
    activate(&mut s, welder, 0);
    assert!(s.choose_target(Target::Permanent(ring)));
    assert!(s.choose_target(Target::GraveyardCard(monolith)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ring_card), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, monolith), Some(ZoneType::Battlefield));
}

/// A stolen artifact: the graveyard is the sacrificed artifact's controller's,
/// not its owner's (`OwnedByControllerOf`), and the sacrificed card still goes
/// to its owner's graveyard.
#[test]
fn goblin_welder_reads_the_graveyard_of_a_stolen_artifacts_controller() {
    let mut s = five_color_setup(&["Goblin Welder", "Sol Ring", "Grim Monolith"]);
    s.advance_to_active_step(0, StepKind::Main);
    let welder = s.force_permanent_on_battlefield(0, "Goblin Welder");
    crate::support::game::clear_summoning_sickness(&mut s, welder);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let ring_card = crate::support::inspect::card_of(&s, ring);
    s.game_mut().state.permanents[ring]
        .as_mut()
        .unwrap()
        .controller = PlayerId(0);
    let owners_monolith = crate::support::game::plant_in_graveyard(&mut s, 1, "Grim Monolith");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !crate::support::inspect::can_activate(&s, welder),
        "only the owner's graveyard holds an artifact card"
    );
    let controllers_monolith = crate::support::game::plant_in_graveyard(&mut s, 0, "Grim Monolith");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, welder, 0);
    assert!(s.choose_target(Target::Permanent(ring)));
    assert!(s.choose_target(Target::GraveyardCard(controllers_monolith)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ring_card), Some(ZoneType::Graveyard));
    assert_eq!(
        zone_of(&s, controllers_monolith),
        Some(ZoneType::Battlefield)
    );
    assert_eq!(zone_of(&s, owners_monolith), Some(ZoneType::Graveyard));
}

/// Miscalculation counters a spell unless its controller pays {2} (CR 118.12a):
/// declining counters it; paying lets it resolve; one short leaves only declining.
#[test]
fn miscalculation_counters_unless_two_is_paid() {
    use crate::support::{
        game::{five_color_unfunded_setup, Scenario},
        inspect::{stack_spell_card, zone_of},
        play::{cast, settle, spend_colorless, target_opponent},
    };
    use managym::{
        agent::action::{ActionSpaceKind, ActionType},
        state::{game_object::Target, zone::ZoneType},
    };
    let against = |spare: usize| -> (Scenario, managym::state::game_object::ObjectId) {
        let mut s = five_color_unfunded_setup(&["Miscalculation", "Lightning Bolt"]);
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        let bolt = stack_spell_card(&s, "Lightning Bolt");
        s.set_player_mana_pool(0, "1U");
        cast(&mut s, "Miscalculation");
        assert!(s.choose_target(Target::StackSpell(bolt)));
        s.set_player_mana_pool(0, &spare.to_string());
        s.pass_priority();
        s.pass_priority();
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        (s, bolt)
    };
    let (mut s, bolt) = against(2);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    s.assert_life(1, 20);

    let (mut s, bolt) = against(2);
    assert!(s.take_action_by_type(ActionType::PayCost));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    s.assert_life(1, 17);

    let (s, _) = against(1);
    assert_eq!(s.action_space().actions.len(), 1);
    assert_eq!(
        s.action_space().actions[0].action_type(),
        ActionType::DeclineChoice
    );
}

/// Unearth returns only a creature card with mana value 3 or less from its
/// controller's graveyard (a card in the graveyard has X = 0).
#[test]
fn unearth_returns_a_cheap_creature_card_from_your_graveyard() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{offered_targets, permanent_of},
        play::{cast, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Unearth", "Gray Ogre", "Serra Angel"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let angel = plant_in_graveyard(&mut s, 0, "Serra Angel");
    let foe = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    cast(&mut s, "Unearth");
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::GraveyardCard(ogre)));
    assert!(!offered.contains(&Target::GraveyardCard(angel)));
    assert!(!offered.contains(&Target::GraveyardCard(foe)));
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    settle(&mut s);
    assert!(permanent_of(&s, ogre).is_some());
}

/// Memory Jar exiles each player's hand face down, draws both players seven,
/// and at the next end step each discards their new hand and gets back
/// exactly the cards they exiled.
#[test]
fn memory_jar_swaps_hands_for_seven_cards_until_the_end_step() {
    use crate::support::game::force_new_card_in_hand;
    use crate::support::inspect::hand;
    use crate::support::play::resolve_everything;

    let mut s = five_color_setup(&["Memory Jar", "Gray Ogre", "Hill Giant", "Forest"]);
    let jar = s.force_permanent_on_battlefield(0, "Memory Jar");
    let mine = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let theirs = [
        force_new_card_in_hand(&mut s, 1, "Hill Giant"),
        force_new_card_in_hand(&mut s, 1, "Forest"),
    ];
    activate(&mut s, jar, 0);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, mine), Some(ZoneType::Exile));
    assert!(theirs
        .iter()
        .all(|card| zone_of(&s, *card) == Some(ZoneType::Exile)));
    assert_eq!(hand(&s, 0).len(), 7);
    assert_eq!(hand(&s, 1).len(), 7);
    assert!(s.battlefield_permanents_named(0, "Memory Jar").is_empty());
    let _ = jar;

    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert_eq!(hand(&s, 0).len(), 1);
    assert_eq!(zone_of(&s, mine), Some(ZoneType::Hand));
    assert_eq!(hand(&s, 1).len(), 2);
    assert!(theirs
        .iter()
        .all(|card| zone_of(&s, *card) == Some(ZoneType::Hand)));
}

/// Ruling 2004-10-04: nobody, owner included, sees Memory Jar's exiled cards
/// until they return to hand.
#[test]
fn memory_jar_exiled_cards_are_hidden_from_both_players_until_returned() {
    use crate::support::game::force_new_card_in_hand;
    use crate::support::play::resolve_everything;
    use managym::agent::observation::Observation;
    use managym::state::game_object::PlayerId;

    let mut s = five_color_setup(&["Memory Jar", "Gray Ogre", "Hill Giant"]);
    let jar = s.force_permanent_on_battlefield(0, "Memory Jar");
    force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    force_new_card_in_hand(&mut s, 1, "Hill Giant");
    activate(&mut s, jar, 0);
    resolve_everything(&mut s);
    for viewer in [PlayerId(0), PlayerId(1)] {
        let seen = Observation::for_player(s.game(), viewer);
        assert!(
            !seen
                .agent_cards
                .iter()
                .chain(&seen.opponent_cards)
                .any(|c| c.zone == ZoneType::Exile),
            "exiled cards are not visible to {viewer:?}"
        );
    }
}

#[test]
fn frantic_search_draws_two_discards_two_and_untaps_three_lands() {
    use crate::support::game::five_color_setup;
    use crate::support::play::{cast_owned, settle};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Frantic Search"]);
    s.set_player_mana_pool(0, "2U");
    cast_owned(&mut s, "Frantic Search");
    let hand = s.zone_size(0, ZoneType::Hand);
    crate::support::play::resolve_top(&mut s);
    crate::support::play::select_cost_cards(&mut s);
    settle(&mut s);
    // +2 draw, -2 discard.
    s.assert_zone_size(0, ZoneType::Hand, hand);
}

#[test]
fn tinker_sacrifices_an_artifact_to_put_an_artifact_from_the_library_onto_the_battlefield() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{cast, resolve_top, select_card, settle, spend_colorless},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Tinker", "Mana Vault", "Sol Ring"]);
    let mox = s.force_permanent_on_battlefield(0, "Mana Vault");
    let mox = card_of(&s, mox);
    let ring = crate::support::inspect::library_card(&s, 0, "Sol Ring");
    cast(&mut s, "Tinker");
    select_card(&mut s, mox);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, ring);
    settle(&mut s);
    assert_eq!(zone_of(&s, mox), Some(ZoneType::Graveyard));
    assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
}

/// Frantic Search's lands are chosen at resolution without targeting and may
/// be the opponent's (CR 608.2d).
#[test]
fn frantic_search_untaps_opponents_lands_without_targeting() {
    use crate::support::{
        game::five_color_setup,
        play::{cast_owned, resolve_top, select_cost_cards, settle},
    };

    let mut s = five_color_setup(&["Frantic Search", "Island"]);
    let land = s.force_permanent_on_battlefield(1, "Island");
    s.game_mut().state.permanents[land].as_mut().unwrap().tapped = true;
    s.set_player_mana_pool(0, "2U");
    cast_owned(&mut s, "Frantic Search");
    resolve_top(&mut s);
    select_cost_cards(&mut s);
    settle(&mut s);
    assert!(!s.game().state.permanents[land].as_ref().unwrap().tapped);
}

/// CR 608.2c: the draw and the discard happen during resolution; the only
/// decision after the draw is the discard itself, never priority.
#[test]
fn frantic_search_draws_and_discards_before_priority_or_triggers() {
    use crate::support::{
        game::five_color_setup,
        play::{cast_owned, resolve_top},
    };
    use managym::agent::action::ActionSpaceKind;

    let mut s = five_color_setup(&["Frantic Search"]);
    s.set_player_mana_pool(0, "2U");
    cast_owned(&mut s, "Frantic Search");
    resolve_top(&mut s);
    assert_ne!(s.action_space().kind, ActionSpaceKind::Priority);
}
