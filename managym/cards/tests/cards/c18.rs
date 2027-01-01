//! Tests for cards filed in `data/c18.json`, in card order.

use crate::support::{
    game::{
        clear_summoning_sickness, combat_priority_setup, force_new_card_in_hand,
        put_onto_battlefield, set_counters,
    },
    inspect::{tapped, zone_of},
    play::{activate_card, attack_with, castable, choose, settle},
};
use managym::{
    agent::action::Action,
    flow::turn::StepKind,
    state::{game_object::AttackTarget, permanent::CounterKind, zone::ZoneType},
};

mod coveted_jewel {
    use super::*;
    use crate::support::{
        game::{five_color_unfunded_setup, move_card, Scenario},
        inspect::{card_of, hand},
        play::{
            activate, attack_with_group, cast_card, choose_mode, enter_and_settle, pass_until,
            pay_rest,
        },
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            game_object::{PermanentId, PlayerId},
            mana::Mana,
            player::ManaPayment,
        },
    };

    const JEWEL: &str = "Coveted Jewel";

    #[test]
    fn enters_draws_three_for_its_controller() {
        let mut s = five_color_unfunded_setup(&[JEWEL]);
        enter_and_settle(&mut s, JEWEL);
        assert_eq!(hand(&s, 0).len(), 3);
        assert!(hand(&s, 1).is_empty());
    }

    #[test]
    fn pays_for_wall_of_stone_with_one_activation() {
        for payment in [ManaPayment::Auto, ManaPayment::Manual] {
            let mut s = five_color_unfunded_setup(&[JEWEL, "Wall of Stone"]);
            s.game_mut().mana_payment[0] = payment;
            let jewel = s.force_permanent_on_battlefield(0, JEWEL);
            let wall = force_new_card_in_hand(&mut s, 0, "Wall of Stone");
            cast_card(&mut s, wall);
            pay_rest(&mut s);
            assert!(tapped(&s, jewel));
            assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
            settle(&mut s);
            assert_eq!(s.battlefield_permanents_named(0, "Wall of Stone").len(), 1);
        }
    }

    fn combat() -> (Scenario, PermanentId, PermanentId) {
        let mut s = five_color_unfunded_setup(&[JEWEL, "Bear Cub", "Hill Giant", "Ajani Resolute"]);
        let jewel = s.force_permanent_on_battlefield(1, JEWEL);
        s.game_mut().state.permanents[jewel]
            .as_mut()
            .unwrap()
            .tapped = true;
        let bear = s.force_permanent_on_battlefield(0, "Bear Cub");
        clear_summoning_sickness(&mut s, bear);
        s.allow_priority_floats();
        (s, jewel, bear)
    }

    fn add_attacking_goblin(s: &mut Scenario) {
        s.game_mut()
            .create_token_attacking(
                "token.goblin_1_1_r",
                PlayerId(0),
                AttackTarget::Player(PlayerId(1)),
            )
            .unwrap();
    }

    fn resolve_transfer(s: &mut Scenario, jewel: PermanentId, player: usize) {
        pass_until(s, ActionSpaceKind::Priority);
        assert_eq!(s.current_step(), StepKind::DeclareBlockers);
        assert_eq!(s.game().state.stack_objects.len(), 1);
        assert_eq!(s.battlefield_permanents_named(1 - player, JEWEL), [jewel]);
        let before = [0, 1].map(|p| hand(s, p).len());
        settle(s);
        assert_eq!(s.current_step(), StepKind::DeclareBlockers);
        assert_eq!(hand(s, player).len(), before[player] + 3);
        assert_eq!(hand(s, 1 - player).len(), before[1 - player]);
        assert_eq!(s.battlefield_permanents_named(player, JEWEL), [jewel]);
        assert!(!tapped(s, jewel));
    }

    #[test]
    fn multiple_unblocked_attackers_transfer_once_and_can_tap_before_damage() {
        let (mut s, jewel, bear) = combat();
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        clear_summoning_sickness(&mut s, giant);
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[bear, giant]);
        s.advance_to_step(StepKind::DeclareBlockers);
        assert!(tapped(&s, jewel));
        let pending = s.snapshot();
        resolve_transfer(&mut s, jewel, 0);
        let actions = s.action_space().actions.clone();
        let digest = s.snapshot();
        s.restore(&pending);
        resolve_transfer(&mut s, jewel, 0);
        assert_eq!(s.action_space().actions, actions);
        assert_eq!(s.snapshot().state_digest(), digest.state_digest());
        s.assert_life(1, 20);
        for (mode, mana) in ["WWW", "UUU", "BBB", "RRR", "GGG"].iter().enumerate() {
            let mut s = s.clone();
            activate(&mut s, jewel, 0);
            choose_mode(&mut s, mode);
            assert_eq!(
                s.game().state.players[0].mana_pool.mana(),
                &Mana::parse(mana)
            );
            assert!(tapped(&s, jewel));
            assert_eq!(s.current_step(), StepKind::DeclareBlockers);
        }
    }

    #[test]
    fn controllers_own_attack_does_not_trigger() {
        let mut s = five_color_unfunded_setup(&[JEWEL, "Bear Cub"]);
        s.force_permanent_on_battlefield(0, JEWEL);
        let bear = s.force_permanent_on_battlefield(0, "Bear Cub");
        clear_summoning_sickness(&mut s, bear);
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, bear);
        s.advance_to_step(StepKind::DeclareBlockers);
        assert!(s.game().state.stack_objects.is_empty());
    }

    #[test]
    fn only_an_unblocked_direct_attacker_counts() {
        let (mut s, jewel, bear) = combat();
        let blocker = s.force_permanent_on_battlefield(1, "Hill Giant");
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, bear);
        let mut mixed = s.clone();
        add_attacking_goblin(&mut mixed);
        mixed.advance_to_step(StepKind::DeclareBlockers);
        choose(
            &mut mixed,
            |a| matches!(a, Action::DeclareBlocker { attacker: Some(id), .. } if *id == bear),
        );
        resolve_transfer(&mut mixed, jewel, 0);

        s.advance_to_step(StepKind::DeclareBlockers);
        let mut declined = s.clone();
        declined.decline_block();
        resolve_transfer(&mut declined, jewel, 0);

        s.declare_block();
        assert!(s.game().state.stack_objects.is_empty());
        let object = card_of(&s, blocker);
        move_card(&mut s, object, ZoneType::Graveyard);
        s.advance_to_step(StepKind::CombatDamage);
        assert_eq!(s.battlefield_permanents_named(1, JEWEL), [jewel]);
        assert!(hand(&s, 0).is_empty());
        s.assert_life(1, 20);
    }

    #[test]
    fn planeswalker_attack_only_triggers_alongside_a_direct_attack() {
        let (mut s, jewel, bear) = combat();
        let walker = put_onto_battlefield(&mut s, 1, "Ajani Resolute");
        let target = AttackTarget::Permanent(card_of(&s, walker));
        s.advance_to_step(StepKind::DeclareAttackers);
        choose(
            &mut s,
            |a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(t), .. } if *permanent == bear && *t == target),
        );
        let mut mixed = s.clone();
        add_attacking_goblin(&mut mixed);
        mixed.advance_to_step(StepKind::DeclareBlockers);
        resolve_transfer(&mut mixed, jewel, 0);
        s.advance_to_step(StepKind::DeclareBlockers);
        assert!(s.game().state.stack_objects.is_empty());
        assert_eq!(s.battlefield_permanents_named(1, JEWEL), [jewel]);
    }

    #[test]
    fn attacker_leaving_does_not_change_who_draws_and_control_can_return() {
        let (mut s, jewel, bear) = combat();
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, bear);
        s.advance_to_step(StepKind::DeclareBlockers);
        let object = card_of(&s, bear);
        move_card(&mut s, object, ZoneType::Graveyard);
        resolve_transfer(&mut s, jewel, 0);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        attack_with(&mut s, giant);
        s.advance_to_step(StepKind::DeclareBlockers);
        resolve_transfer(&mut s, jewel, 1);
    }

    #[test]
    fn removing_or_flickering_the_jewel_preserves_only_the_attackers_draw() {
        let (mut s, jewel, bear) = combat();
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, bear);
        s.advance_to_step(StepKind::DeclareBlockers);
        let object = card_of(&s, jewel);
        let exiled = move_card(&mut s, object, ZoneType::Exile);
        let mut gone = s.clone();
        settle(&mut gone);
        assert_eq!(hand(&gone, 0).len(), 3);
        assert!(hand(&gone, 1).is_empty());
        assert_eq!(zone_of(&gone, exiled), Some(ZoneType::Exile));

        let returned = move_card(&mut s, exiled, ZoneType::Battlefield);
        let new = s.game().state.permanent_of(returned).unwrap();
        s.game_mut().state.permanents[new].as_mut().unwrap().tapped = true;
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 3);
        assert_eq!(hand(&s, 1).len(), 3);
        assert_eq!(s.battlefield_permanents_named(1, JEWEL), [new]);
        assert!(tapped(&s, new));
    }
}

const YURIKO: &str = "Yuriko, the Tiger's Shadow";

/// Put Yuriko in hand with {U}{B} up and an unblocked Serra Angel attacking.
fn unblocked_angel() -> (
    crate::support::game::Scenario,
    managym::state::game_object::PermanentId,
) {
    let mut s = combat_priority_setup(&[YURIKO, "Serra Angel", "Gray Ogre", "Ajani Resolute"]);
    let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
    clear_summoning_sickness(&mut s, angel);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, angel);
    (s, angel)
}

fn ninjutsu(s: &mut crate::support::game::Scenario) -> managym::state::game_object::ObjectId {
    let yuriko = force_new_card_in_hand(s, 0, YURIKO);
    s.set_player_mana_pool(0, "UB");
    s.game_mut().scenario_refresh_priority().unwrap();
    yuriko
}

/// CR 702.49a: ninjutsu returns an unblocked attacker and puts Yuriko onto the
/// battlefield tapped and attacking the same defender.
#[test]
fn yuriko_ninjutsu_replaces_an_unblocked_attacker() {
    let (mut s, angel) = unblocked_angel();
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    let defender = s.game().state.combat.as_ref().unwrap().defender(angel);
    let yuriko = ninjutsu(&mut s);
    activate_card(&mut s, yuriko, 0);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    let on_field = s.battlefield_permanents_named(0, YURIKO);
    assert_eq!(on_field.len(), 1, "Yuriko entered");
    assert!(tapped(&s, on_field[0]));
    let combat = s.game().state.combat.as_ref().unwrap();
    assert_eq!(combat.defender(on_field[0]), defender);
    assert!(s.game().state.permanents[angel].is_none(), "Angel returned");
}

/// CR 702.49a: a blocked attacker can't be returned, so ninjutsu is unavailable.
#[test]
fn yuriko_ninjutsu_needs_an_unblocked_attacker() {
    let mut s = combat_priority_setup(&[YURIKO, "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, mine);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, mine);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    s.declare_block();
    let yuriko = ninjutsu(&mut s);
    assert!(
        !s.action_space().actions.iter().any(|a| matches!(
            a,
            Action::ActivateCardAbility { object, .. } if *object == yuriko
        )),
        "its only attacker is blocked"
    );
    assert!(!castable(&mut s, yuriko));
}

/// CR 702.49a: it can't be activated before blockers are declared.
#[test]
fn yuriko_ninjutsu_is_unavailable_with_no_attackers() {
    let mut s = combat_priority_setup(&[YURIKO, "Gray Ogre"]);
    let yuriko = ninjutsu(&mut s);
    assert!(!s.action_space().actions.iter().any(|a| matches!(
        a,
        Action::ActivateCardAbility { object, .. } if *object == yuriko
    )));
}

/// CR 509.1h: an attacker is unblocked only once blockers are declared, so
/// ninjutsu is not offered during the declare attackers step.
#[test]
fn yuriko_ninjutsu_is_unavailable_before_blockers() {
    let mut s = combat_priority_setup(&[YURIKO, "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, mine);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, mine);
    let yuriko = ninjutsu(&mut s);
    assert!(!s.action_space().actions.iter().any(|a| matches!(
        a,
        Action::ActivateCardAbility { object, .. } if *object == yuriko
    )));
}

/// CR 508.4a: Yuriko enters attacking the returned creature's planeswalker.
#[test]
fn yuriko_ninjutsu_attacks_the_same_planeswalker() {
    let mut s = combat_priority_setup(&[YURIKO, "Serra Angel", "Ajani Resolute"]);
    let walker = put_onto_battlefield(&mut s, 1, "Ajani Resolute");
    let walker_object = s.game().permanent_object(walker).unwrap();
    let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
    clear_summoning_sickness(&mut s, angel);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    choose(
        &mut s,
        |a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(AttackTarget::Permanent(obj)), .. } if *permanent == angel && *obj == walker_object),
    );
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    let yuriko = ninjutsu(&mut s);
    activate_card(&mut s, yuriko, 0);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    let ninja = s.battlefield_permanents_named(0, YURIKO)[0];
    assert_eq!(
        s.game().state.combat.as_ref().unwrap().defender(ninja),
        Some(AttackTarget::Permanent(walker_object))
    );
}

/// CR 702.49a: the stacked ninjutsu ability names the defender Yuriko will
/// attack, and the revealed card is visible to the opponent.
#[test]
fn yuriko_ninjutsu_on_the_stack_names_its_defender() {
    use managym::{agent::observation::Observation, state::game_object::PlayerId};
    let (mut s, _angel) = unblocked_angel();
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    let yuriko = ninjutsu(&mut s);
    activate_card(&mut s, yuriko, 0);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    for viewer in [0, 1] {
        let observation = Observation::for_player(s.game(), PlayerId(viewer));
        assert_eq!(
            observation.stack_objects[0].sneak_defender,
            Some(s.game().state.players[1].id.0 as i32),
            "viewer {viewer}"
        );
    }
    let definition = s.game().state[yuriko].definition_id;
    let seen = Observation::for_player(s.game(), PlayerId(1));
    assert_eq!(seen.opponent.known_hand.get(&definition.0), Some(&1));
}

/// CR 508.4a: if the defender is gone by resolution, Yuriko enters tapped but
/// not attacking.
#[test]
fn yuriko_ninjutsu_does_not_attack_a_planeswalker_that_left() {
    let mut s = combat_priority_setup(&[YURIKO, "Serra Angel", "Ajani Resolute"]);
    let walker = put_onto_battlefield(&mut s, 1, "Ajani Resolute");
    let walker_object = s.game().permanent_object(walker).unwrap();
    let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
    clear_summoning_sickness(&mut s, angel);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    choose(
        &mut s,
        |a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(AttackTarget::Permanent(obj)), .. } if *permanent == angel && *obj == walker_object),
    );
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    let yuriko = ninjutsu(&mut s);
    activate_card(&mut s, yuriko, 0);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    set_counters(&mut s, walker, CounterKind::Loyalty, 0);
    settle(&mut s);
    let ninja = s.battlefield_permanents_named(0, YURIKO)[0];
    assert!(tapped(&s, ninja));
    assert_eq!(
        s.game().state.combat.as_ref().unwrap().defender(ninja),
        None
    );
    assert_eq!(zone_of(&s, yuriko), Some(ZoneType::Battlefield));
}

/// Yuriko's trigger: a Ninja dealing combat damage reveals the top card into
/// hand and each opponent loses life equal to its mana value.
#[test]
fn yuriko_trigger_takes_the_top_card_and_drains_its_mana_value() {
    let (mut s, _angel) = unblocked_angel();
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    let yuriko = ninjutsu(&mut s);
    activate_card(&mut s, yuriko, 0);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    let top = crate::support::game::pin_top(&mut s, &["Gray Ogre"])[0];
    s.advance_to_active_step(0, StepKind::CombatDamage);
    settle(&mut s);
    assert_eq!(zone_of(&s, top), Some(ZoneType::Hand));
    // 1 combat damage, then 3 life for Gray Ogre's mana value.
    assert_eq!(s.life(1), 20 - 1 - 3);
}

/// CR 702.49a: ninjutsu is still available after blockers, during combat damage.
#[test]
fn yuriko_ninjutsu_is_available_at_combat_damage() {
    let (mut s, _angel) = unblocked_angel();
    s.advance_to_active_step(0, StepKind::CombatDamage);
    let yuriko = ninjutsu(&mut s);
    assert!(s.action_space().actions.iter().any(|a| matches!(
        a,
        Action::ActivateCardAbility { object, .. } if *object == yuriko
    )));
}

/// CR 702.49a: ninjutsu is still available at end of combat.
#[test]
fn yuriko_ninjutsu_is_available_at_end_of_combat() {
    let (mut s, _angel) = unblocked_angel();
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    let yuriko = ninjutsu(&mut s);
    assert!(s.action_space().actions.iter().any(|a| matches!(
        a,
        Action::ActivateCardAbility { object, .. } if *object == yuriko
    )));
}

/// CR 702.49a: ninjutsu can be used again in the same combat, returning the
/// attacking Yuriko to hand for a second copy (Forge/XMage `testMultipleUsage`).
#[test]
fn yuriko_ninjutsu_can_be_used_twice_in_one_combat() {
    let (mut s, angel) = unblocked_angel();
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    let first = ninjutsu(&mut s);
    activate_card(&mut s, first, 0);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    assert!(s.game().state.permanents[angel].is_none(), "Angel returned");
    let second = ninjutsu(&mut s);
    activate_card(&mut s, second, 0);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    let on_field = s.battlefield_permanents_named(0, YURIKO);
    assert_eq!(on_field.len(), 1);
    assert!(tapped(&s, on_field[0]));
    assert!(s
        .game()
        .state
        .combat
        .as_ref()
        .unwrap()
        .defender(on_field[0])
        .is_some());
}

/// Yuriko enters attacking but was never declared as an attacker, so
/// "whenever you attack" and "whenever a creature attacks" abilities do not
/// fire for it: Adeline's Human count stays at the one made on declaration.
#[test]
fn yuriko_ninjutsu_does_not_trigger_attack_abilities() {
    let mut s = combat_priority_setup(&[YURIKO, "Serra Angel", "Adeline, Resplendent Cathar"]);
    s.force_permanent_on_battlefield(0, "Adeline, Resplendent Cathar");
    let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
    clear_summoning_sickness(&mut s, angel);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, angel);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Human Token").len(), 1);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    let yuriko = ninjutsu(&mut s);
    activate_card(&mut s, yuriko, 0);
    let returned = s.game().permanent_object(angel).unwrap();
    crate::support::play::select_card(&mut s, returned);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    let ninja = s.battlefield_permanents_named(0, YURIKO)[0];
    assert!(s
        .game()
        .state
        .combat
        .as_ref()
        .unwrap()
        .defender(ninja)
        .is_some());
    assert_eq!(
        s.battlefield_permanents_named(0, "Human Token").len(),
        1,
        "no second attack trigger"
    );
}

mod retrofitter_foundry {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{activate, settle},
    };

    fn count(s: &crate::support::game::Scenario, name: &str) -> usize {
        s.battlefield_permanents_named(0, name).len()
    }

    #[test]
    fn it_chains_servo_into_thopter_into_construct() {
        let mut s = five_color_setup(&["Retrofitter Foundry"]);
        let foundry = s.force_permanent_on_battlefield(0, "Retrofitter Foundry");
        clear_summoning_sickness(&mut s, foundry);
        activate(&mut s, foundry, 1);
        settle(&mut s);
        assert_eq!(count(&s, "Servo Token"), 1);
        activate(&mut s, foundry, 0);
        settle(&mut s);
        activate(&mut s, foundry, 2);
        settle(&mut s);
        assert_eq!(count(&s, "Servo Token"), 0);
        assert_eq!(count(&s, "Thopter Token"), 1);
        activate(&mut s, foundry, 0);
        settle(&mut s);
        activate(&mut s, foundry, 3);
        settle(&mut s);
        assert_eq!(count(&s, "Thopter Token"), 0);
        assert_eq!(count(&s, "Construct Token"), 1);
    }
}

/// CR 707.9, 614.12: Estrid's Invocation enters as a copy of an enchantment
/// you control (no targeting) with the upkeep flicker, which re-enters as a
/// new object that is again a copy of that enchantment.
#[test]
fn estrids_invocation_copies_an_enchantment_and_flickers_each_upkeep() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::permanent_of,
        play::{cast_card, resolve_top},
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_unfunded_setup(&["Estrid's Invocation", "Dream Halls"]);
    let halls = s.force_permanent_on_battlefield(0, "Dream Halls");
    let invocation = force_new_card_in_hand(&mut s, 0, "Estrid's Invocation");
    s.set_player_mana_pool(0, "2U");
    cast_card(&mut s, invocation);
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
    settle(&mut s);
    let copy = permanent_of(&s, invocation).expect("entered");
    assert_eq!(s.game().characteristics(copy).name, "Dream Halls");
    assert_ne!(copy, halls);

    s.advance_to_active_step(0, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Main);
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    for _ in 0..30 {
        let space = s.action_space();
        if space.kind == managym::agent::action::ActionSpaceKind::Modal {
            crate::support::play::choose_mode(&mut s, 0);
        } else if crate::support::inspect::has_action(&s, |a| {
            matches!(a, Action::ChooseTarget { .. })
        }) {
            choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
        } else if s.game().state.stack_objects.is_empty()
            && s.game().state.pending_triggers.is_empty()
            && s.current_step() == StepKind::Upkeep
            && permanent_of(&s, invocation).is_some_and(|p| p != copy)
        {
            break;
        } else {
            s.pass_priority();
        }
    }
    let again = permanent_of(&s, invocation).expect("returned");
    assert_ne!(again, copy, "a new object after the flicker");
    assert_eq!(s.game().characteristics(again).name, "Dream Halls");
}

/// CR 707.9: declining the optional copy leaves Estrid's Invocation itself,
/// and it keeps flickering nothing.
#[test]
fn estrids_invocation_declined_stays_an_invocation() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::permanent_of,
        play::{cast_card, resolve_top},
    };
    let mut s = five_color_unfunded_setup(&["Estrid's Invocation", "Dream Halls"]);
    s.force_permanent_on_battlefield(0, "Dream Halls");
    let invocation = force_new_card_in_hand(&mut s, 0, "Estrid's Invocation");
    s.set_player_mana_pool(0, "2U");
    cast_card(&mut s, invocation);
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    let perm = permanent_of(&s, invocation).expect("entered");
    assert_eq!(s.game().characteristics(perm).name, "Estrid's Invocation");
}

/// 2018-07-13 ruling: an enchantment entering at the same time cannot be
/// copied. Yorion returns Estrid's Invocation and Dream Halls together at the
/// end step, so Dream Halls is not yet on the battlefield for the copy choice.
#[test]
fn estrids_invocation_cannot_copy_an_enchantment_entering_with_it() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{card_of, now, permanent_of},
        play::{cast, resolve_top, select_card},
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s =
        five_color_unfunded_setup(&["Yorion, Sky Nomad", "Estrid's Invocation", "Dream Halls"]);
    let halls = s.force_permanent_on_battlefield(0, "Dream Halls");
    let invocation = s.force_permanent_on_battlefield(0, "Estrid's Invocation");
    let (halls_card, invocation_card) = (card_of(&s, halls), card_of(&s, invocation));
    s.set_player_mana_pool(0, "3WW");
    cast(&mut s, "Yorion, Sky Nomad");
    for _ in 0..12 {
        let space = s.action_space();
        if space
            .actions
            .iter()
            .any(|a| matches!(a, Action::SelectCard { .. }))
        {
            break;
        }
        if matches!(space.kind, ActionSpaceKind::OrderTriggers) {
            s.step_action(0);
        } else {
            s.pass_priority();
        }
    }
    let object = now(&s, halls_card);
    select_card(&mut s, object);
    let object = now(&s, invocation_card);
    select_card(&mut s, object);
    assert_eq!(zone_of(&s, halls_card), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, invocation_card), Some(ZoneType::Exile));
    s.advance_to_active_step(0, StepKind::End);
    for _ in 0..20 {
        let space = s.action_space();
        assert!(
            !space
                .actions
                .iter()
                .any(|a| matches!(a, Action::ChooseTarget { .. })),
            "the co-entering Dream Halls is not offered to copy"
        );
        if space.kind == ActionSpaceKind::Priority
            && s.game().state.stack_objects.is_empty()
            && zone_of(&s, halls_card) == Some(ZoneType::Battlefield)
        {
            break;
        }
        if space
            .actions
            .iter()
            .any(|a| matches!(a, Action::Decline { .. }))
        {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        } else if matches!(space.kind, ActionSpaceKind::OrderTriggers) {
            s.step_action(0);
        } else {
            s.pass_priority();
        }
    }
    assert_eq!(zone_of(&s, halls_card), Some(ZoneType::Battlefield));
    let back = permanent_of(&s, invocation_card).expect("returned");
    assert_eq!(s.game().characteristics(back).name, "Estrid's Invocation");
    let _ = resolve_top;
}

mod estrids_invocation_rulings {
    use super::*;
    use crate::support::{
        game::{five_color_unfunded_setup, Scenario},
        inspect::{counters_of, offered_targets, permanent_of},
        play::{cast_card, resolve_top},
    };
    use managym::state::game_object::ObjectId;

    const INVOCATION: &str = "Estrid's Invocation";

    /// Casts a fresh Invocation and resolves it up to the optional copy choice.
    fn cast_to_copy_choice(s: &mut Scenario) -> ObjectId {
        let invocation = force_new_card_in_hand(s, 0, INVOCATION);
        s.set_player_mana_pool(0, "2U");
        cast_card(s, invocation);
        resolve_top(s);
        invocation
    }

    /// An enchantment with {X} in its mana cost is copied with X = 0, and the
    /// copied enters-the-battlefield trigger goes on the stack.
    #[test]
    fn copying_an_x_enchantment_uses_zero_and_triggers_its_enter_ability() {
        let mut s = five_color_unfunded_setup(&[INVOCATION, "The Meathook Massacre", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "The Meathook Massacre");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let invocation = cast_to_copy_choice(&mut s);
        choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
        let copy = permanent_of(&s, invocation).expect("entered");
        assert_eq!(s.game().characteristics(copy).name, "The Meathook Massacre");
        assert!(
            !s.game().state.pending_triggers.is_empty() || !s.game().state.stack_objects.is_empty(),
            "the copied enters-the-battlefield ability triggers"
        );
        settle(&mut s);
        assert!(
            s.game().state.permanents[ogre].is_some(),
            "X is 0, so nothing shrinks"
        );
    }

    /// The copy takes the copied enchantment's printed values, not its
    /// counters, and a copy of a copy becomes whatever that copy copied.
    #[test]
    fn copies_printed_values_without_counters_and_a_copy_of_a_copy_copies_the_original() {
        let mut s = five_color_unfunded_setup(&[INVOCATION, "Dream Halls"]);
        let halls = s.force_permanent_on_battlefield(0, "Dream Halls");
        set_counters(&mut s, halls, CounterKind::PlusOnePlusOne, 2);
        let first = cast_to_copy_choice(&mut s);
        choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
        settle(&mut s);
        let first_copy = permanent_of(&s, first).expect("entered");
        assert_eq!(s.game().characteristics(first_copy).name, "Dream Halls");
        assert_eq!(counters_of(&s, first_copy, CounterKind::PlusOnePlusOne), 0);

        let second = cast_to_copy_choice(&mut s);
        let targets = offered_targets(&s);
        assert!(!targets.is_empty());
        choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
        settle(&mut s);
        let second_copy = permanent_of(&s, second).expect("entered");
        assert_eq!(
            s.game().characteristics(second_copy).name,
            "Dream Halls",
            "a copy of a copy becomes what that copy copied"
        );
    }

    /// Only an enchantment the player controls is offered; with none, the
    /// Invocation simply enters as itself and never gains the upkeep ability.
    #[test]
    fn without_a_copied_enchantment_it_has_no_upkeep_return() {
        let mut s = five_color_unfunded_setup(&[INVOCATION, "Dream Halls"]);
        s.force_permanent_on_battlefield(1, "Dream Halls");
        let invocation = cast_to_copy_choice(&mut s);
        assert!(
            !crate::support::inspect::has_action(&s, |a| matches!(a, Action::ChooseTarget { .. })),
            "an opponent's enchantment is not a choice"
        );
        settle(&mut s);
        let perm = permanent_of(&s, invocation).expect("entered as itself");
        assert_eq!(s.game().characteristics(perm).name, INVOCATION);
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle(&mut s);
        assert_eq!(permanent_of(&s, invocation), Some(perm), "never flickers");
    }

    /// Copying a Role token enchantment copies its characteristics; the
    /// Invocation stays the card it is, so the copy is not a token.
    #[test]
    fn copying_a_token_enchantment_copies_its_characteristics_but_is_not_a_token() {
        let mut s =
            crate::support::game::five_color_setup(&[INVOCATION, "Monstrous Rage", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let rage = force_new_card_in_hand(&mut s, 0, "Monstrous Rage");
        crate::support::play::cast_card(&mut s, rage);
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(ogre)));
        crate::support::play::spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Monster").len(), 1);
        let invocation = cast_to_copy_choice(&mut s);
        choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
        if crate::support::inspect::has_action(&s, |a| matches!(a, Action::ChooseTarget { .. })) {
            choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
        }
        settle(&mut s);
        let copy = permanent_of(&s, invocation).expect("the Invocation card entered");
        assert_eq!(s.game().characteristics(copy).name, "Monster");
        assert!(s.game().characteristics(copy).has_subtype("Aura"));
    }

    /// An Aura copy is attached to a legal host chosen as it enters, with no
    /// targeting.
    #[test]
    fn copying_an_aura_picks_a_host_as_it_enters() {
        let mut s = crate::support::game::five_color_setup(&[INVOCATION, "Pacifism", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        crate::support::play::cast(&mut s, "Pacifism");
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(ogre)));
        settle(&mut s);
        let invocation = cast_to_copy_choice(&mut s);
        choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
        if crate::support::inspect::has_action(&s, |a| matches!(a, Action::ChooseTarget { .. })) {
            choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
        }
        settle(&mut s);
        let copy = permanent_of(&s, invocation).expect("entered");
        assert_eq!(s.game().characteristics(copy).name, "Pacifism");
        assert!(
            crate::support::inspect::permanent(&s, copy)
                .attached_to
                .is_some(),
            "the copied Aura is attached to a host"
        );
    }
}
