//! Tests for cards filed in `src/ori.rs`, in card order.
use crate::support::inspect::{card_of, zone_of};
use crate::support::play::settle;
use managym::flow::turn::StepKind;
use managym::state::card::Restriction;

use crate::support::{
    game::{five_color_setup, Scenario},
    play::enter_and_settle,
};
use managym::state::{
    game_object::{ObjectId, PermanentId, PlayerId},
    zone::ZoneType,
};

#[test]
fn elemental_bond_draws_for_a_creature_with_power_three_or_more() {
    let mut s = five_color_setup(&[
        "Elemental Bond",
        "Gray Ogre",
        "Craw Wurm",
        "Anthem of Champions",
    ]);
    s.force_permanent_on_battlefield(0, "Elemental Bond");
    s.game_mut().scenario_refresh_priority().unwrap();
    let hand = s.zone_size(0, ZoneType::Hand);
    enter_and_settle(&mut s, "Gray Ogre");
    s.assert_zone_size(0, ZoneType::Hand, hand);
    enter_and_settle(&mut s, "Craw Wurm");
    s.assert_zone_size(0, ZoneType::Hand, hand + 1);
    s.force_permanent_on_battlefield(0, "Anthem of Champions");
    enter_and_settle(&mut s, "Gray Ogre");
    s.assert_zone_size(0, ZoneType::Hand, hand + 2);
}

#[test]
fn fiery_impulse_checks_spell_mastery_on_resolution_without_counting_itself() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{offered_targets, permanent},
        play::{cast, target_opponent},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Fiery Impulse", "Craw Wurm", "Ponder", "Shock"]);
    plant_in_graveyard(&mut s, 0, "Ponder");
    plant_in_graveyard(&mut s, 0, "Forest");
    plant_in_graveyard(&mut s, 1, "Shock");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    cast(&mut s, "Fiery Impulse");
    assert_eq!(offered_targets(&s), [Target::Permanent(wurm)]);
    assert!(s.choose_target(Target::Permanent(wurm)));

    let mut response = s.clone();
    settle(&mut s);
    assert_eq!(permanent(&s, wurm).damage, 2);

    // Shock resolves first, joining Ponder in the caster's graveyard.
    cast(&mut response, "Shock");
    target_opponent(&mut response);
    settle(&mut response);
    assert_eq!(permanent(&response, wurm).damage, 3);
}

/// Pyromancer's Goggles copies a red instant its mana paid for, once, with
/// the copy trigger above the spell; mana tapped at priority first carries
/// the rider through the pool.
#[test]
fn pyromancers_goggles_copies_a_red_instant_its_mana_paid_for() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::card_of,
        play::{cast_card, settle, tap_for_mana, target_opponent},
    };
    use managym::state::{
        game_object::PlayerId, mana::SpendEffect, player::ManaPayment, stack_object::StackObject,
    };

    for (auto, floated) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut s = five_color_unfunded_setup(&["Pyromancer's Goggles", "Lightning Bolt"]);
        let goggles = s.force_permanent_on_battlefield(0, "Pyromancer's Goggles");
        if auto {
            s.game_mut().mana_payment[0] = ManaPayment::Auto;
        }
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        if floated {
            s.allow_priority_floats();
            tap_for_mana(&mut s, goggles);
        }
        cast_card(&mut s, bolt);
        target_opponent(&mut s);
        let case = format!("auto={auto} floated={floated}");
        // The trigger is the Goggles's, above the spell it will copy.
        let [StackObject::Spell(spell), StackObject::TriggeredAbility(trigger)] =
            &s.game().state.stack_objects[..]
        else {
            panic!("{case}: {:?}", s.game().state.stack_objects)
        };
        let [unit] = spell.spent.mana() else {
            panic!("one mana was spent, {case}")
        };
        assert_eq!(unit.source.unwrap().object, card_of(&s, goggles), "{case}");
        assert!(matches!(unit.effect, Some(SpendEffect::CopySpell { .. })));
        assert_eq!(trigger.controller, PlayerId(0));
        assert_eq!(
            trigger.source_identity.unwrap().object(),
            card_of(&s, goggles),
            "{case}"
        );
        let context = s.game().decision_context(PlayerId(0)).unwrap();
        assert!(
            context
                .pending
                .iter()
                .any(|line| line.contains("that mana copies it 1 time(s)")),
            "{case}: {:?}",
            context.pending
        );
        // The copy keeps its target unless a new one is chosen.
        settle(&mut s);
        s.assert_life(1, 14);
    }
}

#[test]
fn pyromancers_goggles_does_not_copy_other_spells_or_without_its_mana() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{card_of, tapped, top_spell},
        play::{cast_card, pay_rest, settle_targeting_opponent, tap_for_mana, target_opponent},
    };
    use managym::state::player::ManaPayment;

    for auto in [false, true] {
        // A blue instant paid for with the Goggles's red: no trigger.
        let mut s = five_color_unfunded_setup(&["Pyromancer's Goggles", "Dramatic Reversal"]);
        let goggles = s.force_permanent_on_battlefield(0, "Pyromancer's Goggles");
        s.force_permanent_on_battlefield(0, "Island");
        if auto {
            s.game_mut().mana_payment[0] = ManaPayment::Auto;
        }
        let reversal = force_new_card_in_hand(&mut s, 0, "Dramatic Reversal");
        cast_card(&mut s, reversal);
        if !auto && s.game().state.stack_objects.is_empty() {
            tap_for_mana(&mut s, goggles);
            pay_rest(&mut s);
        }
        assert!(tapped(&s, goggles), "auto={auto}");
        assert_eq!(s.game().state.stack_objects.len(), 1, "auto={auto}");
        assert!(top_spell(&s)
            .spent
            .mana()
            .iter()
            .all(|unit| unit.effect.is_none()));
    }

    // The Goggles's unit floats; a Mountain pays for the Bolt instead. The
    // unit stays in the pool and nothing is copied.
    let mut s = five_color_unfunded_setup(&["Pyromancer's Goggles", "Lightning Bolt"]);
    let goggles = s.force_permanent_on_battlefield(0, "Pyromancer's Goggles");
    let mountain = s.force_permanent_on_battlefield(0, "Mountain");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.allow_priority_floats();
    tap_for_mana(&mut s, goggles);
    cast_card(&mut s, bolt);
    target_opponent(&mut s);
    tap_for_mana(&mut s, mountain);
    while s.game().state.turn.casts.this_turn[0].is_empty() {
        let frame = s.game().semantic_decision_frame().unwrap();
        let plain = frame
            .offers
            .iter()
            .position(|offer| offer.label.starts_with("Spend") && !offer.label.contains("copy"))
            .unwrap_or_else(|| panic!("the Mountain's red is offered: {:?}", frame.offers));
        s.step_action(plain);
    }
    assert_eq!(s.game().state.stack_objects.len(), 1);
    assert_eq!(
        top_spell(&s).spent.mana()[0].source.unwrap().object,
        card_of(&s, mountain)
    );
    assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
    settle_targeting_opponent(&mut s);
    s.assert_life(1, 17);

    // Both units float before the cast, or the Mountain's floats and the
    // Goggles are tapped while paying: either way the payment asks which to
    // spend, and the Goggles's unit is not committed as it is made. A fork
    // at that choice: the Goggles's unit copies, the Mountain's does not.
    for goggles_first in [true, false] {
        let mut s = five_color_unfunded_setup(&["Pyromancer's Goggles", "Lightning Bolt"]);
        let goggles = s.force_permanent_on_battlefield(0, "Pyromancer's Goggles");
        let mountain = s.force_permanent_on_battlefield(0, "Mountain");
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        s.allow_priority_floats();
        if goggles_first {
            tap_for_mana(&mut s, goggles);
        }
        tap_for_mana(&mut s, mountain);
        cast_card(&mut s, bolt);
        target_opponent(&mut s);
        if !goggles_first {
            tap_for_mana(&mut s, goggles);
            // Neither unit was committed; with no source left the payment
            // goes on to spending.
        }
        let frame = s.game().semantic_decision_frame().unwrap();
        for (copies, source) in [(true, goggles), (false, mountain)] {
            let spend = frame
                .offers
                .iter()
                .position(|offer| {
                    offer.label.starts_with("Spend") && offer.label.contains("copy") == copies
                })
                .unwrap_or_else(|| panic!("both units are offered: {:?}", frame.offers));
            let fork = crate::support::play::fork_stepping(&s, spend);
            assert_eq!(
                fork.game().state.stack_objects.len(),
                1 + usize::from(copies)
            );
            assert_eq!(
                top_spell(&fork).spent.mana()[0].source.unwrap().object,
                card_of(&fork, source)
            );
            assert_eq!(fork.game().state.players[0].mana_pool.total(), 1);
        }
        // The announced Bolt is on the stack (CR 601.2a) but not yet cast.
        assert_eq!(s.game().state.stack_objects.len(), 1);
        assert!(s.game().state.turn.casts.this_turn[0].is_empty());
    }
}

#[test]
fn printed_creature_skyraker_giant() {
    use managym::state::card::Keyword;
    crate::printed_creature_combat("Skyraker Giant", 4, 3, &[Keyword::Reach]);
}

#[test]
fn demonic_pact_loss_can_be_answered_with_herald() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, command, settle},
    };
    use managym::{agent::action::Action, flow::turn::StepKind};

    let mut s = five_color_setup(&["Demonic Pact", "Herald of Eternal Dawn"]);
    s.force_permanent_on_battlefield(0, "Demonic Pact");
    let herald = force_new_card_in_hand(&mut s, 0, "Herald of Eternal Dawn");
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.set_player_mana_pool(0, "4WWW");
    assert_eq!(s.action_space().actions.len(), 4);
    let root = s.game().clone();
    for protected in [false, true] {
        *s.game_mut() = root.clone();
        command(&mut s, |action| {
            matches!(action, Action::ChooseMode { mode: 3, .. })
        });
        assert_eq!(s.game().state.stack_objects.len(), 1);
        if protected {
            cast_card(&mut s, herald);
            settle(&mut s);
            let permanent = s.battlefield_permanents_named(0, "Herald of Eternal Dawn")[0];
            let object = s.game().state.permanents[permanent]
                .as_ref()
                .unwrap()
                .object;
            s.game_mut().move_object(object, ZoneType::Exile);
            s.pass_priority();
            assert!(!s.game().is_game_over());
            s.advance_to_active_step(1, StepKind::Upkeep);
            s.advance_to_active_step(0, StepKind::Upkeep);
            assert_eq!(s.action_space().actions.len(), 3);
            assert!(!s
                .action_space()
                .actions
                .iter()
                .any(|action| matches!(action, Action::ChooseMode { mode: 3, .. })));
        } else {
            s.pass_priority();
            s.pass_priority();
            s.assert_winner(1);
            assert!(s.game().state.loss(0).unwrap().instructed);
        }
    }
}

#[test]
fn demonic_pact_resolves_each_resource_mode() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{command, settle, target_opponent},
    };
    use managym::{agent::action::Action, flow::turn::StepKind};

    for mode in 0..3 {
        let mut s = five_color_setup(&["Demonic Pact"]);
        s.force_permanent_on_battlefield(0, "Demonic Pact");
        s.advance_to_active_step(0, StepKind::Upkeep);
        for name in ["Forest", "Swamp", "Island"] {
            force_new_card_in_hand(&mut s, 1, name);
        }
        let hands = [0, 1].map(|seat| s.zone_size(seat, ZoneType::Hand));
        command(
            &mut s,
            |a| matches!(a, Action::ChooseMode {mode: choice, ..} if *choice == mode),
        );
        if mode != 2 {
            target_opponent(&mut s);
        }
        settle(&mut s);
        s.assert_life(0, if mode == 0 { 24 } else { 20 });
        s.assert_life(1, if mode == 0 { 16 } else { 20 });
        s.assert_zone_size(0, ZoneType::Hand, hands[0] + if mode == 2 { 2 } else { 0 });
        s.assert_zone_size(1, ZoneType::Hand, hands[1] - if mode == 1 { 2 } else { 0 });
    }
}

#[test]
fn demonic_pact_uses_three_different_modes_on_successive_upkeeps() {
    use crate::support::{
        game::combat_priority_setup,
        play::{cast, choose_mode, settle, spend_colorless, target_opponent},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};

    let mut s = combat_priority_setup(&["Demonic Pact"]);
    cast(&mut s, "Demonic Pact");
    spend_colorless(&mut s);
    settle(&mut s);
    for (turn, mode) in [2, 1, 0].into_iter().enumerate() {
        s.advance_to_active_step(0, StepKind::Upkeep);
        assert_eq!(s.action_space().actions.len(), 4 - turn);
        choose_mode(&mut s, mode);
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            target_opponent(&mut s);
        }
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::Main);
    }
    assert_eq!(s.battlefield_permanents_named(0, "Demonic Pact").len(), 1);
    s.assert_life(0, 24);
    s.assert_life(1, 16);
    s.assert_zone_size(0, ZoneType::Hand, 5);
    s.assert_zone_size(1, ZoneType::Hand, 1);
}

#[test]
fn exhausted_pact_keeps_its_history_until_it_leaves() {
    use crate::support::{
        inspect::card_of,
        play::{choose_mode, settle, target_opponent},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};

    let mut s = five_color_setup(&["Demonic Pact", "Herald of Eternal Dawn"]);
    let original = s.force_permanent_on_battlefield(0, "Demonic Pact");
    let object = card_of(&s, original);
    s.force_permanent_on_battlefield(0, "Herald of Eternal Dawn");
    for mode in 0..4 {
        s.advance_to_active_step(0, StepKind::Upkeep);
        assert_eq!(s.action_space().actions.len(), 4 - mode);
        if mode == 3 {
            assert!(matches!(
                s.action_space().actions.as_slice(),
                [managym::agent::action::Action::ChooseMode { mode: 3, .. }]
            ));
        }
        choose_mode(&mut s, mode);
        if mode < 2 {
            target_opponent(&mut s);
        }
        settle(&mut s);
        s.advance_to_active_step(1, StepKind::Upkeep);
    }
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert!(s.game().state.stack_objects.is_empty());

    let exhausted = s.game().clone();
    for blink in [false, true] {
        *s.game_mut() = exhausted.clone();
        if blink {
            let exiled = s.game_mut().move_object(object, ZoneType::Exile);
            s.game_mut().move_object(exiled, ZoneType::Battlefield);
        } else {
            let second = s.force_permanent_on_battlefield(0, "Demonic Pact");
            assert_ne!(original, second);
        }
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Upkeep);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::Modal,
            "fresh Pact has no modes".into(),
        );
        assert_eq!(s.action_space().actions.len(), 4);
    }
}

#[test]
fn countered_pact_mode_stays_used_when_the_permanent_is_stolen() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{
            cast_card, choose_mode, counter_stacked_ability, resolve_top, settle, target_opponent,
        },
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{
            game_object::{PlayerId, Target},
            player::ManaPayment,
        },
    };

    let mut s = five_color_setup(&[
        "Demonic Pact",
        "Gray Ogre",
        "Agent of Treachery",
        "Crystal Barricade",
    ]);
    let pact = s.force_permanent_on_battlefield(0, "Demonic Pact");
    s.advance_to_active_step(0, StepKind::Upkeep);
    let mut target_lost = s.clone();
    choose_mode(&mut target_lost, 1);
    target_opponent(&mut target_lost);
    force_new_card_in_hand(&mut target_lost, 1, "Forest");
    let wall = target_lost.force_permanent_on_battlefield(1, "Crystal Barricade");
    let wall = card_of(&target_lost, wall);
    let hand = target_lost.zone_size(1, ZoneType::Hand);
    settle(&mut target_lost);
    target_lost.assert_zone_size(1, ZoneType::Hand, hand);
    target_lost
        .game_mut()
        .move_object(wall, ZoneType::Graveyard);
    target_lost.advance_to_active_step(1, StepKind::Upkeep);
    target_lost.advance_to_active_step(0, StepKind::Upkeep);
    assert_eq!(target_lost.action_space().actions.len(), 3);
    assert!(!target_lost
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::ChooseMode { mode: 1, .. })));

    choose_mode(&mut s, 2);
    let hand = s.zone_size(0, ZoneType::Hand);
    s.pass_priority();
    counter_stacked_ability(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, hand);

    s.advance_to_active_step(1, StepKind::Main);
    let agent = force_new_card_in_hand(&mut s, 1, "Agent of Treachery");
    s.game_mut().mana_payment[1] = ManaPayment::Auto;
    s.set_player_mana_pool(1, "5UU");
    cast_card(&mut s, agent);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(pact)));
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    let modes: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::ChooseMode { mode, .. } => Some(*mode),
            _ => None,
        })
        .collect();
    assert_eq!(modes, [0, 1, 3]);
}

/// Dwynen's Elite makes an Elf Warrior only if its controller controls
/// another Elf; an opponent's Elf does not count.
#[test]
fn dwynens_elite_makes_an_elf_warrior_with_another_elf() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::zone_of,
        play::{cast_card, enter_and_settle, resolve_top},
    };
    use managym::state::player::ManaPayment;
    let mut s = five_color_setup(&["Dwynen's Elite", "Llanowar Elves"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(1, "Llanowar Elves");
    enter_and_settle(&mut s, "Dwynen's Elite");
    assert!(s
        .battlefield_permanents_named(0, "Elf Warrior Token")
        .is_empty());
    let first = s.battlefield_permanents_named(0, "Dwynen's Elite")[0];
    let first_card = card_of(&s, first);
    let second = move_to_hand(&mut s, "Dwynen's Elite");
    cast_card(&mut s, second);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, second), Some(ZoneType::Battlefield));
    assert_eq!(s.game().state.stack_objects.len(), 1);
    for keep in [true, false] {
        let mut branch = s.clone();
        if !keep {
            branch
                .game_mut()
                .move_object(first_card, ZoneType::Graveyard);
        }
        settle(&mut branch);
        assert_eq!(
            branch
                .battlefield_permanents_named(0, "Elf Warrior Token")
                .len(),
            usize::from(keep)
        );
    }
}

/// Each offered prefix must extend to an optimum. With three attackers and
/// two blockers every pair of distinct attackers is a possible declaration.
#[test]
fn joraga_invocation_offers_every_maximal_declaration() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{cast, choose, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
    };
    let mut s = five_color_setup(&["Joraga Invocation", "Gray Ogre", "Vampire Soulcaller"]);
    for _ in 0..3 {
        let a = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, a);
    }
    for _ in 0..2 {
        s.force_permanent_on_battlefield(1, "Gray Ogre");
    }
    let vampire = s.force_permanent_on_battlefield(1, "Vampire Soulcaller");
    cast(&mut s, "Joraga Invocation");
    settle(&mut s);
    let attackers = s.battlefield_permanents_named(0, "Gray Ogre");
    for &a in &attackers {
        assert_eq!(s.game().characteristics(a).pt(), (5, 5));
    }
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
        choose(&mut s, |action| {
            matches!(
                action,
                Action::DeclareAttacker {
                    attack: Some(_),
                    ..
                }
            )
        });
    }
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    assert_eq!(s.action_space().actions.len(), 3);
    for first in &attackers {
        let mut line = s.clone();
        choose(
            &mut line,
            |a| matches!(a, Action::DeclareBlocker {attacker: Some(id), blocker,..} if id == first && *blocker != vampire),
        );
        assert_eq!(line.action_space().actions.len(), 2);
        for second in attackers.iter().filter(|&id| id != first) {
            let mut done = line.clone();
            choose(
                &mut done,
                |a| matches!(a, Action::DeclareBlocker {attacker: Some(id), blocker,..} if id == second && *blocker != vampire),
            );
            assert_ne!(done.action_space().kind, ActionSpaceKind::DeclareBlocker);
            let blocks = &done
                .game()
                .state
                .combat
                .as_ref()
                .unwrap()
                .attacker_to_blockers;
            assert_eq!((blocks[first].len(), blocks[second].len()), (1, 1));
        }
    }
}

/// The Spider can block either attacker, but the Ogre can block only the Ogre.
/// A lure on the ground attacker makes piling both blockers onto it equally good.
#[test]
fn joraga_invocation_counts_overlapping_lure_and_flying_requirements() {
    use crate::support::{
        game::{clear_summoning_sickness, until_end_of_turn},
        play::{cast, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::effect::Modification,
    };
    let mut s = five_color_setup(&[
        "Joraga Invocation",
        "Wind Drake",
        "Gray Ogre",
        "Giant Spider",
    ]);
    let flier = s.force_permanent_on_battlefield(0, "Wind Drake");
    let ground = s.force_permanent_on_battlefield(0, "Gray Ogre");
    for a in [flier, ground] {
        clear_summoning_sickness(&mut s, a);
    }
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let spider = s.force_permanent_on_battlefield(1, "Giant Spider");
    cast(&mut s, "Joraga Invocation");
    settle(&mut s);
    for lure in [false, true] {
        let mut line = s.clone();
        if lure {
            until_end_of_turn(
                &mut line,
                ground,
                Modification::Restriction(Restriction::MustBeBlockedByAllAble),
            );
        }
        line.advance_to_active_step(0, StepKind::DeclareAttackers);
        while line.action_space().kind == ActionSpaceKind::DeclareAttacker {
            line.declare_attack();
        }
        line.advance_to_active_step(0, StepKind::DeclareBlockers);
        // In either declaration order the ground blocker has one assignment.
        while line.action_space().kind == ActionSpaceKind::DeclareBlocker {
            let actions = &line.action_space().actions;
            if matches!(actions[0],Action::DeclareBlocker {blocker,..} if blocker==spider) {
                assert!(actions.iter().any(
                    |a| matches!(a,Action::DeclareBlocker{attacker:Some(id),..} if *id==flier)
                ));
                assert_eq!(
                    actions.iter().any(
                        |a| matches!(a,Action::DeclareBlocker{attacker:Some(id),..} if *id==ground)
                    ),
                    lure
                );
                assert_eq!(actions.len(), 1 + usize::from(lure));
            } else {
                assert!(
                    matches!(actions.as_slice(), [Action::DeclareBlocker{attacker:Some(id),..}] if *id==ground)
                );
            }
            line.step_action(0);
        }
    }
}

#[test]
fn dwynen_counts_attacking_elves_including_a_changeling() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with_group, pass_until, settle},
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&["Dwynen, Gilt-Leaf Daen", "Taurean Mauler", "Llanowar Elves"]);
    let dwynen = s.force_permanent_on_battlefield(0, "Dwynen, Gilt-Leaf Daen");
    let mauler = s.force_permanent_on_battlefield(0, "Taurean Mauler");
    s.force_permanent_on_battlefield(0, "Llanowar Elves");
    assert_eq!(s.game().characteristics(mauler).pt(), (3, 3));
    assert_eq!(s.game().characteristics(dwynen).pt(), (3, 4));
    for id in [dwynen, mauler] {
        clear_summoning_sickness(&mut s, id);
    }
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[dwynen, mauler]);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    let mut fewer_attackers = s.clone();
    fewer_attackers
        .game_mut()
        .move_object(card_of(&s, mauler), ZoneType::Graveyard);
    settle(&mut fewer_attackers);
    fewer_attackers.assert_life(0, 21);
    settle(&mut s);
    s.assert_life(0, 22);
}

#[test]
fn joraga_invocation_requires_crystal_barricade_to_block() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::{card_of, zone_of},
        play::{attack_with, cast, settle},
    };
    use managym::{agent::action::Action, flow::turn::StepKind};

    let mut s = five_color_setup(&["Joraga Invocation", "Gray Ogre", "Crystal Barricade"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let wall = s.force_permanent_on_battlefield(1, "Crystal Barricade");
    let card = card_of(&s, wall);
    cast(&mut s, "Joraga Invocation");
    settle(&mut s);
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    assert!(
        matches!(s.action_space().actions.as_slice(), [Action::DeclareBlocker {
        blocker, attacker: Some(attacker), ..
    }] if *blocker == wall && *attacker == ogre)
    );
    s.declare_block();
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(1, 20);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

fn tutelage_opponent_top(s: &mut Scenario, names: &[&str]) -> Vec<ObjectId> {
    let player = PlayerId(1);
    let state = &mut s.game_mut().state;
    let mut top = Vec::new();
    for name in names {
        let object = state
            .zones
            .zone_objects(ZoneType::Library, player)
            .iter()
            .copied()
            .find(|object| state[*object].name == *name && !top.contains(object))
            .unwrap_or_else(|| panic!("no remaining library copy of {name}"));
        top.push(object);
    }
    state.fixture_library_mut(player.0).forget_order();
    for &object in top.iter().rev() {
        state
            .zones
            .reposition(ZoneType::Library, player, object, usize::MAX);
    }
    top
}

#[test]
fn sphinx_s_tutelage_draw_step_mills_only_while_nonlands_share_a_color() {
    use crate::support::{
        game::pin_top,
        inspect::zone_of,
        play::{cast, settle, target_opponent},
    };
    use managym::{flow::turn::StepKind, state::mana::Color};

    for (stop, skip_trivial) in [
        (["Island", "Counterspell"], false),
        (["Gray Ogre", "Counterspell"], true),
        (["Meteor Golem", "Solemn Simulacrum"], false),
    ] {
        let top = [
            "Lightning Bolt",
            "Burst Lightning",
            "Trygon Predator",
            "Dreadwing Scavenger",
            stop[0],
            stop[1],
            "Plains",
        ];
        let names = [&["Sphinx's Tutelage"][..], &top].concat();
        let mut s = five_color_setup(&names);
        cast(&mut s, "Sphinx's Tutelage");
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::Upkeep);
        let cards = tutelage_opponent_top(&mut s, &top);
        if stop[0] == "Island" {
            // A colored land still fails the nonland check (as Dryad Arbor would).
            s.game_mut().state[cards[4]].color_override = Some([Color::Blue].into());
        }
        if skip_trivial {
            // A land drop guarantees a stop after automatic draw-step decisions.
            pin_top(&mut s, &["Island"]);
            s.game_mut().skip_trivial = true;
            s.advance_to_active_step(0, StepKind::Main);
        } else {
            s.advance_to_active_step(0, StepKind::Draw);
            target_opponent(&mut s);
            settle(&mut s);
        }
        for &card in &cards[..6] {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard), "{stop:?}");
        }
        assert_eq!(zone_of(&s, cards[6]), Some(ZoneType::Library), "{stop:?}");
    }
}

#[test]
fn sphinx_s_tutelage_finishes_discarding_before_its_draw_trigger() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::zone_of,
        play::{activate, resolve_top, select_card, settle, target_opponent},
    };
    use managym::{agent::action::ActionSpaceKind, state::stack_object::StackObject};

    let mut s = five_color_setup(&["Sphinx's Tutelage", "Gray Ogre", "Progenitus"]);
    let source = s.force_permanent_on_battlefield(0, "Sphinx's Tutelage");
    let discard = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let cards = tutelage_opponent_top(&mut s, &["Progenitus", "Gray Ogre", "Gray Ogre"]);
    s.set_player_mana_pool(0, "5U");
    activate(&mut s, source, 0);
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Discard);
    assert!(s
        .game()
        .state
        .stack_objects
        .iter()
        .all(|entry| !matches!(entry, StackObject::TriggeredAbility(_))));
    s.assert_zone_size(0, ZoneType::Hand, 2);
    select_card(&mut s, discard);
    assert_eq!(zone_of(&s, discard), Some(ZoneType::Graveyard));
    target_opponent(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, cards[0]), Some(ZoneType::Library));
    assert_eq!(zone_of(&s, cards[1]), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, cards[2]), Some(ZoneType::Library));
    s.assert_zone_size(1, ZoneType::Graveyard, 1);
}

#[test]
fn sphinx_s_tutelage_repeats_after_mill_to_exile_and_resumes_exactly() {
    use crate::support::{
        inspect::zone_of,
        play::{cast, command, pass_until, resolve_top, target_opponent},
    };
    use managym::{
        agent::{
            action::{Action, ActionSpaceKind, ActionType},
            observation::Observation,
        },
        state::player::DecklistDisclosure,
    };

    let mut s = five_color_setup(&[
        "Sphinx's Tutelage",
        "Dryad Militant",
        "Opt",
        "Lightning Bolt",
        "Burst Lightning",
        "Gray Ogre",
        "Meteor Golem",
    ]);
    s.game_mut().state.disclosure = DecklistDisclosure::Closed;
    for player in 0..2 {
        s.force_permanent_on_battlefield(player, "Dryad Militant");
    }
    s.force_permanent_on_battlefield(0, "Sphinx's Tutelage");
    let cards = tutelage_opponent_top(
        &mut s,
        &[
            "Lightning Bolt",
            "Burst Lightning",
            "Mountain",
            "Gray Ogre",
            "Meteor Golem",
        ],
    );
    cast(&mut s, "Opt");
    resolve_top(&mut s);
    assert!(s.take_action_by_type(ActionType::ScryKeep));
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    // The caster orders replacement for Opt, then puts Tutelage's trigger on the stack.
    s.step_action(0);
    target_opponent(&mut s);
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    let before = Observation::for_player(s.game(), PlayerId(0));
    assert!(before.opponent_cards.is_empty());
    assert!(before.action_space.actions.is_empty());
    assert!(cards
        .iter()
        .all(|card| zone_of(&s, *card) == Some(ZoneType::Library)));
    command(&mut s, |action| {
        matches!(action, Action::ChooseMode { mode: 0, .. })
    });
    let (fork, _) = command(&mut s, |action| {
        matches!(action, Action::ChooseMode { mode: 1, .. })
    });
    for branch in [&s, &fork] {
        let view = Observation::for_player(branch.game(), PlayerId(0));
        let visible: Vec<_> = view
            .opponent_cards
            .iter()
            .map(|card| (card.characteristics.name.as_str(), card.zone))
            .collect();
        for name in ["Lightning Bolt", "Burst Lightning"] {
            assert!(visible.contains(&(name, ZoneType::Exile)));
        }
        for name in ["Mountain", "Gray Ogre"] {
            assert!(visible.contains(&(name, ZoneType::Graveyard)));
        }
        assert_eq!(visible.len(), 4);
        assert_eq!(zone_of(branch, cards[4]), Some(ZoneType::Library));
    }
}

#[test]
fn sphinx_s_tutelage_stops_at_a_short_library() {
    use crate::support::{
        game::deck,
        play::{activate, resolve_top, settle, target_opponent},
    };
    use managym::flow::turn::StepKind;

    for remaining in [0, 1, 2, 3] {
        let mut s = Scenario::new(
            deck(&[("Island", 24), ("Sphinx's Tutelage", 4)]),
            deck(&[("Gray Ogre", 7 + remaining)]),
            161,
        );
        s.advance_to_active_step(0, StepKind::Main);
        s.assert_zone_size(1, ZoneType::Library, remaining);
        let source = s.force_permanent_on_battlefield(0, "Sphinx's Tutelage");
        s.set_player_mana_pool(0, "5U");
        activate(&mut s, source, 0);
        resolve_top(&mut s);
        s.step_action(0); // Discard a card from the resolving activation.
        target_opponent(&mut s);
        settle(&mut s);
        s.assert_zone_size(1, ZoneType::Library, 0);
        s.assert_zone_size(1, ZoneType::Graveyard, remaining);
        assert!(!s.game().is_game_over());
    }
}

/// A resolving effect supplies the timing of its casts (CR 608.2g), so Etali's
/// free combat cast of Harbinger owes no flash surcharge even with {2} open.
#[test]
fn harbinger_cast_by_a_resolving_effect_owes_no_flash_surcharge() {
    use crate::support::{
        game::{five_color_unfunded_setup, pin_top},
        inspect::{now, top_spell},
        play::{attack_with, choose, pass_until},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    let mut s = five_color_unfunded_setup(&["Etali, Primal Storm", "Harbinger of the Tides"]);
    let etali = s
        .game_mut()
        .scenario_force_battlefield(PlayerId(0), "Etali, Primal Storm", true)
        .unwrap();
    let harbinger = pin_top(&mut s, &["Harbinger of the Tides"])[0];
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, etali);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    s.set_player_mana_pool(0, "2");
    let harbinger = now(&s, harbinger);
    choose(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == harbinger),
    );
    assert_ne!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    assert_eq!(top_spell(&s).object, now(&s, harbinger));
    assert_eq!(top_spell(&s).spent.total(), 0);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
}

#[test]
fn harbinger_requires_its_surcharge_only_for_its_own_flash_permission() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_from_library},
        inspect::{can_cast, top_spell, zone_of},
        play::{cast_profile, choose, fork_choosing, pass_until, select_card},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::cast_permission::PlayRoute,
        state::{card::SpellProfile, game_object::Target},
    };
    let mut root = five_color_unfunded_setup(&[
        "Harbinger of the Tides",
        "Gray Ogre",
        "Omniscience",
        "High Fae Trickster",
    ]);
    root.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    root.advance_to_active_step(0, StepKind::Upkeep);
    let ogre = root.force_permanent_on_battlefield(1, "Gray Ogre");
    let other = root.force_permanent_on_battlefield(1, "Gray Ogre");
    root.game_mut().state.permanents[ogre]
        .as_mut()
        .unwrap()
        .tapped = true;
    let target = card_of(&root, ogre);
    let card = move_from_library(&mut root, 0, "Harbinger of the Tides", ZoneType::Hand);
    root.set_player_mana_pool(0, "UU");
    root.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&root, card));
    root.set_player_mana_pool(0, "2UU");
    let mut paid = root.clone();
    cast_profile(&mut paid, card, SpellProfile::Front);
    assert_eq!(top_spell(&paid).spent.total(), 4);
    pass_until(&mut paid, ActionSpaceKind::ChooseTarget);
    assert!(!paid.choose_target(Target::Permanent(other)));
    assert!(paid.choose_target(Target::Permanent(ogre)));
    crate::support::play::resolve_top(&mut paid);
    let mut declined = paid.clone();
    choose(&mut declined, |a| matches!(a, Action::Decline { .. }));
    settle(&mut declined);
    assert_eq!(zone_of(&declined, target), Some(ZoneType::Battlefield));
    select_card(&mut paid, target);
    settle(&mut paid);
    assert_eq!(zone_of(&paid, target), Some(ZoneType::Hand));

    root.force_permanent_on_battlefield(0, "Omniscience");
    root.set_player_mana_pool(0, "2");
    root.game_mut().scenario_refresh_priority().unwrap();
    let free = |a: &Action| matches!(a,Action::CastSpell{object,route:Some(PlayRoute::Static { kind: None, .. }),..} if *object==card);
    let forced = fork_choosing(&root, free);
    assert_eq!(top_spell(&forced).spent.total(), 2);

    // With another flash permission the player can choose either price.
    root.force_permanent_on_battlefield(0, "High Fae Trickster");
    root.game_mut().scenario_refresh_priority().unwrap();
    let optional = fork_choosing(&root, free);
    for (pay, price) in [(true, 2), (false, 0)] {
        let branch = fork_choosing(&optional, |a| {
            if pay {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        assert_eq!(top_spell(&branch).spent.total(), price);
        assert!(!top_spell(&branch)
            .announced_costs
            .has_optional_additional_cost());
    }
}

/// Boggart Brute's menace means a lone creature cannot block it, but two can.
#[test]
fn boggart_brute_needs_two_blockers() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with, pass_until},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    for blockers in [1, 2] {
        let mut s = five_color_setup(&["Boggart Brute", "Gray Ogre"]);
        let brute = s.force_permanent_on_battlefield(0, "Boggart Brute");
        clear_summoning_sickness(&mut s, brute);
        for _ in 0..blockers {
            s.force_permanent_on_battlefield(1, "Gray Ogre");
        }
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, brute);
        s.advance_to_active_step(0, StepKind::DeclareBlockers);
        let offered = s.action_space().actions.iter().any(|a| {
            matches!(
                a,
                Action::DeclareBlocker {
                    attacker: Some(_),
                    ..
                }
            )
        });
        if blockers == 1 {
            assert!(!offered || s.action_space().kind != ActionSpaceKind::DeclareBlocker);
        } else {
            assert!(offered);
        }
    }
}

#[test]
fn pyromancers_goggles_copies_each_spent_unit_and_keeps_x_after_departures() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{permanent, top_spell, zone_of},
        play::{cast, choose_mode, resolve_top, tap_for_mana},
    };
    use managym::{
        agent::action::ActionType,
        state::{game_object::Target, player::ManaPayment},
    };

    let mut s = five_color_unfunded_setup(&[
        "Pyromancer's Goggles",
        "Emerald Charm",
        "Rolling Thunder",
        "Counterspell",
        "Disenchant",
        "Hill Giant",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "3G");
    let goggles = s.force_permanent_on_battlefield(0, "Pyromancer's Goggles");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.allow_priority_floats();
    tap_for_mana(&mut s, goggles);
    cast(&mut s, "Emerald Charm");
    choose_mode(&mut s, 0);
    assert!(s.choose_target(Target::Permanent(goggles)));
    resolve_top(&mut s);
    tap_for_mana(&mut s, goggles);

    let thunder = cast(&mut s, "Rolling Thunder");
    let player = Target::Player(PlayerId(1));
    let creature = Target::Permanent(giant);
    choose_mode(&mut s, 3);
    assert!(s.choose_target(player));
    assert!(s.choose_target(creature));
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    choose_mode(&mut s, 2);
    // Skip the trigger-order decision, preserving the response window above both triggers.
    while s.action_space().kind == managym::agent::action::ActionSpaceKind::OrderTriggers {
        s.step_action(0);
    }
    assert_eq!(s.game().state.stack_objects.len(), 3);
    let original = top_spell(&s).object;
    for counter in [false, true] {
        let mut branch = s.clone();
        // The artifact can leave before either copy trigger resolves.
        branch.set_player_mana_pool(0, "1W");
        cast(&mut branch, "Disenchant");
        assert!(branch.choose_target(Target::Permanent(goggles)));
        resolve_top(&mut branch);
        assert!(branch.game().state.permanents[goggles].is_none());
        if counter {
            branch.set_player_mana_pool(0, "UU");
            cast(&mut branch, "Counterspell");
            assert!(branch.choose_target(Target::StackSpell(original)));
            resolve_top(&mut branch);
            assert_eq!(zone_of(&branch, thunder), Some(ZoneType::Graveyard));
        }
        for i in 1..=2 {
            resolve_top(&mut branch);
            // Keep one slot and change the other. Its assigned share stays fixed.
            assert!(branch.choose_target(Target::Player(PlayerId(0))));
            assert!(branch.take_action_by_type(ActionType::DeclineChoice));
            assert_eq!(top_spell(&branch).x, 3);
            assert_eq!(top_spell(&branch).answers.divisions, [2, 1]);
            resolve_top(&mut branch);
            assert_eq!(branch.life(0), 20 - 2 * i);
            assert_eq!(permanent(&branch, giant).damage, i);
            assert_eq!(branch.life(1), 20);
        }
        settle(&mut branch);
        assert_eq!(branch.life(1), if counter { 20 } else { 18 });
    }
}

#[test]
fn pyromancers_goggles_copies_a_targetless_spell() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{cast, resolve_top, tap_for_mana},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_unfunded_setup(&["Pyromancer's Goggles", "Brass's Bounty"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "6");
    let goggles = s.force_permanent_on_battlefield(0, "Pyromancer's Goggles");
    s.force_permanent_on_battlefield(0, "Island");
    s.allow_priority_floats();
    tap_for_mana(&mut s, goggles);
    cast(&mut s, "Brass's Bounty");
    resolve_top(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    resolve_top(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    resolve_top(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 2);
}

#[test]
fn pact_omits_a_mode_with_no_legal_target_and_removes_the_trigger_if_none_remain() {
    use crate::support::play::{choose_mode, target_opponent};
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&[
        "Demonic Pact",
        "Crystal Barricade",
        "Herald of Eternal Dawn",
    ]);
    s.force_permanent_on_battlefield(0, "Demonic Pact");
    s.force_permanent_on_battlefield(0, "Herald of Eternal Dawn");
    let wall = s.force_permanent_on_battlefield(1, "Crystal Barricade");
    for mode in [0, 2, 3] {
        s.advance_to_active_step(0, StepKind::Upkeep);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
        assert!(!s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::ChooseMode { mode: 1, .. })));
        choose_mode(&mut s, mode);
        if mode == 0 {
            assert!(s.choose_target(Target::Player(PlayerId(0))));
        }
        settle(&mut s);
        s.advance_to_active_step(1, StepKind::Upkeep);
    }
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert!(s.game().state.stack_objects.is_empty());

    // When targeting the opponent is legal again, the unchosen mode is required.
    let wall = card_of(&s, wall);
    s.game_mut().move_object(wall, ZoneType::Graveyard);
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    choose_mode(&mut s, 1);
    target_opponent(&mut s);
    settle(&mut s);
    assert!(s.game().state.stack_objects.is_empty());
}

#[test]
fn menace_stays_blocked_when_both_declared_blockers_leave_combat() {
    use crate::support::{
        game::{clear_summoning_sickness, move_card},
        inspect::card_of,
        play::attack_with,
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Boggart Brute", "Gray Ogre", "Hill Giant"]);
    let brute = s.force_permanent_on_battlefield(0, "Boggart Brute");
    let blockers =
        ["Gray Ogre", "Hill Giant"].map(|name| s.force_permanent_on_battlefield(1, name));
    clear_summoning_sickness(&mut s, brute);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, brute);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    s.declare_block();
    s.declare_block();
    for blocker in blockers {
        let object = card_of(&s, blocker);
        move_card(&mut s, object, ZoneType::Hand);
    }
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    s.assert_life(1, 20);
}

/// Chandra's Ignition: the chosen creature is the damage source, hits every
/// other creature and each opponent, and spares itself.
#[test]
fn chandras_ignition_damages_each_other_creature_and_opponent_by_power() {
    use crate::support::play::{cast, settle, spend_colorless};
    let mut s = five_color_setup(&["Chandra's Ignition", "Gray Ogre", "Llanowar Elves"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let mine = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Chandra's Ignition");
    spend_colorless(&mut s);
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(ogre)));
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_some(), "source spared");
    assert!(s.game().state.permanents[mine].is_none());
    assert!(s.game().state.permanents[theirs].is_none());
    s.assert_life(1, 20 - 2);
    s.assert_life(0, 20);
}

/// 2025-02-07: if the chosen creature is gone when Chandra's Ignition tries to
/// resolve, the spell fizzles and nothing else is damaged.
#[test]
fn chandras_ignition_fizzles_when_its_target_has_left_the_battlefield() {
    use crate::support::{
        game::move_card,
        inspect::card_of,
        play::{cast, settle, spend_colorless},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Chandra's Ignition", "Gray Ogre", "Llanowar Elves"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let mine = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Chandra's Ignition");
    spend_colorless(&mut s);
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(ogre)));
    let object = card_of(&s, ogre);
    move_card(&mut s, object, ZoneType::Graveyard);
    settle(&mut s);
    assert!(s.game().state.permanents[mine].is_some());
    assert!(s.game().state.permanents[theirs].is_some());
    s.assert_life(1, 20);
}

/// 2025-02-07: the chosen creature is the damage source, not Chandra's
/// Ignition, so its lifelink gains life for each damage it deals.
#[test]
fn chandras_ignition_damage_is_dealt_by_the_chosen_creature_with_its_lifelink() {
    use crate::support::play::{cast, settle, spend_colorless};
    let mut s = five_color_setup(&["Chandra's Ignition", "Bishop's Soldier", "Gray Ogre"]);
    let soldier = s.force_permanent_on_battlefield(0, "Bishop's Soldier");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Chandra's Ignition");
    spend_colorless(&mut s);
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(soldier)));
    settle(&mut s);
    s.assert_life(1, 20 - 2);
    s.assert_life(0, 20 + 4);
}

const JACE_PRODIGY: &str = "Jace, Vryn's Prodigy";
const JACE_TELEPATH: &str = "Jace, Telepath Unbound";

fn jace_with_graveyard(cards: usize) -> Scenario {
    jace_with_spells(cards, &["Lightning Bolt"])
}

fn jace_with_spells(cards: usize, spells: &[&str]) -> Scenario {
    use crate::support::game::{force_new_card_in_hand, move_card};
    let mut deck = vec![JACE_PRODIGY, "Forest", "Gray Ogre"];
    deck.extend_from_slice(spells);
    let mut s = five_color_setup(&deck);
    s.force_permanent_on_battlefield(0, JACE_PRODIGY);
    for _ in 0..cards {
        let id = force_new_card_in_hand(&mut s, 0, "Forest");
        move_card(&mut s, id, ZoneType::Graveyard);
    }
    crate::support::play::next_precombat_main_of(&mut s, 0);
    s
}

/// The graveyard is counted after the discard, so four cards plus the
/// looted one transform Jace (CR 712.14); three plus the discard do not.
#[test]
fn jace_vryns_prodigy_transforms_only_with_five_cards_after_the_discard() {
    use crate::support::{
        inspect::permanent_named,
        play::{activate, resolve_top},
    };
    let mut s = jace_with_graveyard(4);
    let jace = permanent_named(&s, JACE_PRODIGY);
    activate(&mut s, jace, 0);
    resolve_top(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, JACE_PRODIGY).is_empty());
    assert_eq!(s.battlefield_permanents_named(0, JACE_TELEPATH).len(), 1);

    let mut s = jace_with_graveyard(3);
    let jace = permanent_named(&s, JACE_PRODIGY);
    activate(&mut s, jace, 0);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, JACE_PRODIGY).len(), 1);
}

/// CR 712.14 / 306.5b / 712.8: a Jace transformed by his own ability enters
/// with his printed loyalty, uses only the back face's characteristics (mana
/// value of the front face), and may activate in the main phase it arrives.
#[test]
fn jace_telepath_unbound_enters_with_loyalty_and_activates_the_turn_it_transforms() {
    use crate::support::{
        inspect::{counters_of, observed, permanent_named},
        play::{activate, resolve_top},
    };
    use managym::state::permanent::CounterKind;
    let mut s = jace_with_graveyard(4);
    let jace = permanent_named(&s, JACE_PRODIGY);
    activate(&mut s, jace, 0);
    resolve_top(&mut s);
    settle(&mut s);
    let walker = permanent_named(&s, JACE_TELEPATH);
    assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 5);
    assert_eq!(observed(&s, walker).mana_value(), 2);
    activate(&mut s, walker, 0);
    settle(&mut s);
    assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 6);
}

/// CR 712.8a: off the battlefield the card has only its front face, so the
/// graveyard Jace has mana value 2 and the planeswalker face is never offered
/// as a cast.
#[test]
fn jace_vryns_prodigy_off_the_battlefield_is_only_its_front_face() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::inspect::now;
    let mut s = five_color_setup(&[JACE_PRODIGY]);
    let card = plant_in_graveyard(&mut s, 0, JACE_PRODIGY);
    let object = now(&s, card);
    assert_eq!(s.game().state[object].name, JACE_PRODIGY);
    assert_eq!(s.game().state[object].mana_value_with_x(0), 2);
}

/// CR 712.2 / 704.5j: the front face and the transformed back face have
/// different names, so one of each stays under the legend rule.
#[test]
fn jace_front_and_back_faces_coexist_under_the_legend_rule() {
    use crate::support::play::{activate, resolve_top};
    let mut s = jace_with_graveyard(4);
    let jace = crate::support::inspect::permanent_named(&s, JACE_PRODIGY);
    activate(&mut s, jace, 0);
    resolve_top(&mut s);
    settle(&mut s);
    s.force_permanent_on_battlefield(0, JACE_PRODIGY);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, JACE_PRODIGY).len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, JACE_TELEPATH).len(), 1);
}

/// −3 lets you cast the card at sorcery timing, pays full costs, exiles it
/// when it would be put into the graveyard, and leaves it alone if it is not
/// cast (CR 601.2, 117.1a).
#[test]
fn jace_telepath_unbound_minus_three_casts_from_the_graveyard_and_exiles() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{can_cast, now, permanent_named, zone_of},
        play::{activate, cast_card, resolve_top, settle},
    };
    use managym::state::game_object::Target;
    let mut s = jace_with_graveyard(4);
    let jace = permanent_named(&s, JACE_PRODIGY);
    activate(&mut s, jace, 0);
    resolve_top(&mut s);
    settle(&mut s);
    let walker = permanent_named(&s, JACE_TELEPATH);
    let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    activate(&mut s, walker, 1);
    assert!(s.choose_target(Target::GraveyardCard(now(&s, bolt))));
    assert!(!s.choose_target(Target::GraveyardCard(now(&s, ogre))));
    resolve_top(&mut s);
    settle(&mut s);
    s.set_player_mana_pool(0, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, bolt));
    cast_card(&mut s, bolt);
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
}

/// Ruling 2015-06-22: the −3 permission follows the card's timing rules and
/// full costs: a sorcery is castable in your main phase with an empty stack,
/// not in combat, and only with its whole cost.
#[test]
fn jace_telepath_unbound_minus_three_keeps_sorcery_timing_and_full_cost() {
    use crate::support::{
        game::{force_new_card_in_hand, move_card, plant_in_graveyard},
        inspect::{can_cast, now, permanent_named},
        play::{activate, resolve_top, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&[JACE_PRODIGY, "Forest", "Divination"]);
    s.force_permanent_on_battlefield(0, JACE_PRODIGY);
    for _ in 0..4 {
        let id = force_new_card_in_hand(&mut s, 0, "Forest");
        move_card(&mut s, id, ZoneType::Graveyard);
    }
    crate::support::play::next_precombat_main_of(&mut s, 0);
    let jace = permanent_named(&s, JACE_PRODIGY);
    activate(&mut s, jace, 0);
    resolve_top(&mut s);
    settle(&mut s);
    let walker = permanent_named(&s, JACE_TELEPATH);
    let divination = plant_in_graveyard(&mut s, 0, "Divination");
    activate(&mut s, walker, 1);
    assert!(s.choose_target(Target::GraveyardCard(now(&s, divination))));
    resolve_top(&mut s);
    settle(&mut s);
    s.set_player_mana_pool(0, "1U");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, divination), "{{2}}{{U}} is the full cost");
    s.set_player_mana_pool(0, "2U");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, divination));
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    s.set_player_mana_pool(0, "2U");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, divination), "sorcery timing");
}

/// "If you don't cast the card that turn, nothing happens": it stays in the
/// graveyard, and the permission ends with the turn.
#[test]
fn jace_telepath_unbound_minus_three_uncast_card_stays_in_the_graveyard() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{can_cast, now, permanent_named, zone_of},
        play::{activate, resolve_top, settle},
    };
    use managym::state::game_object::Target;
    let mut s = jace_with_graveyard(4);
    let jace = permanent_named(&s, JACE_PRODIGY);
    activate(&mut s, jace, 0);
    resolve_top(&mut s);
    settle(&mut s);
    let walker = permanent_named(&s, JACE_TELEPATH);
    let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    activate(&mut s, walker, 1);
    assert!(s.choose_target(Target::GraveyardCard(now(&s, bolt))));
    resolve_top(&mut s);
    settle(&mut s);
    crate::support::play::next_precombat_main_of(&mut s, 1);
    s.set_player_mana_pool(0, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    assert!(!can_cast(&s, bolt));
}

/// The exile applies only to a spell cast from the graveyard under the
/// permission: a card that goes to hand and is later put into the graveyard
/// is not exiled, though it was targeted.
#[test]
fn jace_telepath_unbound_minus_three_loses_track_of_a_card_in_a_hidden_zone() {
    use crate::support::{
        game::{move_card, plant_in_graveyard},
        inspect::{now, permanent_named, zone_of},
        play::{activate, resolve_top, settle},
    };
    use managym::state::game_object::Target;
    let mut s = jace_with_graveyard(4);
    let jace = permanent_named(&s, JACE_PRODIGY);
    activate(&mut s, jace, 0);
    resolve_top(&mut s);
    settle(&mut s);
    let walker = permanent_named(&s, JACE_TELEPATH);
    let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    activate(&mut s, walker, 1);
    assert!(s.choose_target(Target::GraveyardCard(now(&s, bolt))));
    resolve_top(&mut s);
    settle(&mut s);
    let in_hand = move_card(&mut s, bolt, ZoneType::Hand);
    s.set_player_mana_pool(0, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    let again = move_card(&mut s, in_hand, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(zone_of(&s, again), Some(ZoneType::Graveyard));
}

/// Ruling [2015-06-22]: a transform effect on the front-face creature Jace
/// makes a planeswalker with no loyalty counters, which goes to the graveyard.
#[test]
fn jace_vryns_prodigy_transformed_by_a_spell_dies_without_loyalty() {
    use crate::support::{
        inspect::zone_of,
        play::{cast_card, resolve_top},
    };
    use managym::state::ability::{Effect, ObjectSelector, TargetSpec};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Jace, Vryn's Prodigy", "Unsummon"]);
    let jace = s.force_permanent_on_battlefield(0, "Jace, Vryn's Prodigy");
    let card = card_of(&s, jace);
    let spell = crate::support::game::move_to_hand(&mut s, "Unsummon");
    s.game_mut().state[spell].spell_effects = vec![Effect::Transform {
        what: ObjectSelector::target(TargetSpec::creature()),
        may: false,
    }]
    .into();
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(jace)));
    resolve_top(&mut s);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Jace, Telepath Unbound")
        .is_empty());
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// Day's Undoing shuffles every hand and graveyard into its library, deals
/// both players seven, then ends the caster's turn: the spell leaves the
/// stack for exile instead of its graveyard (CR 725.1a) and the opponent's
/// turn begins.
#[test]
fn days_undoing_wheels_both_players_then_ends_the_turn() {
    use crate::support::{
        game::{force_new_card_in_hand, plant_in_graveyard},
        play::{cast_card, spend_colorless},
    };
    let mut s = five_color_setup(&["Day's Undoing", "Gray Ogre", "Shivan Dragon"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    force_new_card_in_hand(&mut s, 1, "Shivan Dragon");
    let undoing = force_new_card_in_hand(&mut s, 0, "Day's Undoing");
    s.set_player_mana_pool(0, "2U");
    cast_card(&mut s, undoing);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, undoing), Some(ZoneType::Exile));
    assert_ne!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), 7);
    assert_eq!(s.active_player(), 1);
}

/// With an empty hand and graveyard Day's Undoing still shuffles the library
/// before the draw, so the seven cards dealt are not the seven that were on
/// top (Oracle ruling 2015-06-22).
#[test]
fn days_undoing_shuffles_even_with_empty_hand_and_graveyard() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, spend_colorless},
    };
    let mut s = five_color_setup(&["Day's Undoing", "Gray Ogre"]);
    let undoing = force_new_card_in_hand(&mut s, 0, "Day's Undoing");
    s.set_player_mana_pool(0, "2U");
    cast_card(&mut s, undoing);
    assert!(crate::support::inspect::hand(&s, 0).is_empty());
    let top_seven: Vec<_> = crate::support::inspect::library(&s, 0)
        .into_iter()
        .rev()
        .take(7)
        .collect();
    assert_eq!(
        top_seven.len(),
        7,
        "fixture library too small to witness a shuffle"
    );
    spend_colorless(&mut s);
    settle(&mut s);
    let mut drawn = crate::support::inspect::hand(&s, 0);
    drawn.sort();
    let mut before = top_seven.clone();
    before.sort();
    assert_ne!(
        drawn, before,
        "the library was not shuffled before the draw"
    );
}

/// Abilities that trigger while Day's Undoing wheels the table cease to
/// exist when the turn ends: the opponent's Orcish Bowmasters never gets to
/// put its seven "draws a card" triggers on the stack (Oracle ruling
/// 2017-04-18).
#[test]
fn days_undoing_draw_triggers_cease_when_the_turn_ends() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, spend_colorless},
    };
    let mut s = five_color_setup(&["Day's Undoing", "Orcish Bowmasters"]);
    s.force_permanent_on_battlefield(1, "Orcish Bowmasters");
    let undoing = force_new_card_in_hand(&mut s, 0, "Day's Undoing");
    s.set_player_mana_pool(0, "2U");
    cast_card(&mut s, undoing);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.active_player(), 1);
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), 7);
    assert_eq!(
        s.life(0),
        20,
        "a draw trigger resolved after the turn ended"
    );
    assert!(s.battlefield_permanents_named(1, "Orc Army").is_empty());
}

/// Cast on the opponent's turn through High Fae Trickster, Day's Undoing
/// wheels both players but leaves that turn running (Cranial Insertion
/// 4328 Q9).
#[test]
fn days_undoing_cast_on_an_opponents_turn_does_not_end_it() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, spend_colorless},
    };
    use managym::agent::action::ActionSpaceKind;
    use managym::flow::turn::StepKind;
    use managym::state::game_object::PlayerId;
    let mut s = five_color_setup(&["Day's Undoing", "High Fae Trickster"]);
    s.force_permanent_on_battlefield(0, "High Fae Trickster");
    s.advance_until(
        |s| {
            s.active_player() == 1
                && s.current_step() == StepKind::Main
                && s.action_space().kind == ActionSpaceKind::Priority
                && s.action_space().player == Some(PlayerId(0))
        },
        "player 0 never got priority in the opponent's main phase".into(),
    );
    let undoing = force_new_card_in_hand(&mut s, 0, "Day's Undoing");
    s.set_player_mana_pool(0, "2U");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, undoing);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, undoing), Some(ZoneType::Graveyard));
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), 7);
    assert_eq!(s.active_player(), 1);
    assert_eq!(s.current_step(), StepKind::Main);
}

const KYTHEON: &str = "Kytheon, Hero of Akros";
const GIDEON: &str = "Gideon, Battle-Forged";

fn kytheon_attacks_with(others: usize, extras: &[&str]) -> Scenario {
    use crate::support::{game::clear_summoning_sickness, play::attack_with_group};
    let mut deck = vec![KYTHEON, "Gray Ogre"];
    deck.extend_from_slice(extras);
    let mut s = five_color_setup(&deck);
    s.game_mut().skip_trivial = false;
    let kytheon = s.force_permanent_on_battlefield(0, KYTHEON);
    clear_summoning_sickness(&mut s, kytheon);
    let mut attackers = vec![kytheon];
    for _ in 0..others {
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        attackers.push(ogre);
    }
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &attackers);
    s
}

fn finish_combat(s: &mut Scenario) {
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    settle(s);
}

/// CR 508.1a: Kytheon and two other declared attackers transform it at end of
/// combat, returning under its owner's control with Gideon's printed loyalty.
#[test]
fn kytheon_transforms_at_end_of_combat_after_two_other_attackers() {
    use crate::support::inspect::{counters_of, permanent_named};
    use managym::state::permanent::CounterKind;
    let mut s = kytheon_attacks_with(2, &[]);
    finish_combat(&mut s);
    assert!(s.battlefield_permanents_named(0, KYTHEON).is_empty());
    let gideon = permanent_named(&s, GIDEON);
    assert_eq!(counters_of(&s, gideon, CounterKind::Loyalty), 3);
}

/// Only one other attacker: the intervening "if" is false, so nothing happens.
#[test]
fn kytheon_stays_a_creature_with_only_one_other_attacker() {
    let mut s = kytheon_attacks_with(1, &[]);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.battlefield_permanents_named(0, KYTHEON).len(), 1);
    assert!(s.battlefield_permanents_named(0, GIDEON).is_empty());
}

fn gideon_targets_opposing_ogre() -> (Scenario, PermanentId, PermanentId) {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::permanent_named,
        play::{activate, resolve_top},
    };
    use managym::state::game_object::Target;
    let mut s = kytheon_attacks_with(2, &[]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    finish_combat(&mut s);
    let gideon = permanent_named(&s, GIDEON);
    activate(&mut s, gideon, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_top(&mut s);
    settle(&mut s);
    (s, gideon, ogre)
}

/// Gideon's +2 (ruling 2015-07-13): the opponent's creature must attack Gideon
/// on its controller's next turn, and the requirement does not bind before then.
#[test]
fn gideon_battle_forged_makes_a_creature_attack_him_next_turn() {
    use crate::support::play::attack_requirements;
    let (mut s, _, ogre) = gideon_targets_opposing_ogre();
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    let (forced, optional) = attack_requirements(&mut s);
    assert_eq!((forced, optional), (vec![ogre], vec![]));
}

fn gideon_in_postcombat_main(extras: &[&str]) -> (Scenario, PermanentId) {
    let mut s = kytheon_attacks_with(2, extras);
    finish_combat(&mut s);
    let gideon = crate::support::inspect::permanent_named(&s, GIDEON);
    (s, gideon)
}

/// Gideon's +1 gives a creature indestructible and untaps it.
#[test]
fn gideon_battle_forged_plus_one_untaps_and_grants_indestructible() {
    use crate::support::{
        inspect::{keywords, tapped},
        play::{activate, resolve_top},
    };
    use managym::state::{card::Keyword, game_object::Target};
    let (mut s, gideon) = gideon_in_postcombat_main(&[]);
    let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
    s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
    activate(&mut s, gideon, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_top(&mut s);
    settle(&mut s);
    assert!(!tapped(&s, ogre));
    assert!(keywords(&s, ogre).has(Keyword::Indestructible));
}

/// Gideon's +1 lasts "until your next turn": indestructible survives the
/// opponent's turn and ends when your next turn begins.
#[test]
fn gideon_battle_forged_plus_one_lasts_until_your_next_turn() {
    use crate::support::{
        inspect::keywords,
        play::{activate, resolve_top},
    };
    use managym::state::{card::Keyword, game_object::Target};
    let (mut s, gideon) = gideon_in_postcombat_main(&[]);
    let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
    activate(&mut s, gideon, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_top(&mut s);
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Main);
    assert!(keywords(&s, ogre).has(Keyword::Indestructible));
    s.advance_to_active_step(0, StepKind::Main);
    assert!(!keywords(&s, ogre).has(Keyword::Indestructible));
}

/// CR 201.5: "Kytheon and at least two other creatures" needs Kytheon himself
/// among the attackers; three other attackers alone do not transform him.
#[test]
fn kytheon_needs_to_attack_himself() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with_group};
    let mut s = five_color_setup(&[KYTHEON, "Gray Ogre"]);
    s.game_mut().skip_trivial = false;
    s.force_permanent_on_battlefield(0, KYTHEON);
    let mut attackers = vec![];
    for _ in 0..3 {
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        attackers.push(ogre);
    }
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &attackers);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.battlefield_permanents_named(0, KYTHEON).len(), 1);
    assert!(s.battlefield_permanents_named(0, GIDEON).is_empty());
}

/// Gideon's 0 makes him a 4/4 indestructible creature that's still a planeswalker.
#[test]
fn gideon_battle_forged_zero_becomes_a_creature_planeswalker() {
    use crate::support::{
        inspect::keywords,
        play::{activate, resolve_top},
    };
    use managym::state::card::{CardType, Keyword};
    let (mut s, gideon) = gideon_in_postcombat_main(&[]);
    activate(&mut s, gideon, 2);
    resolve_top(&mut s);
    settle(&mut s);
    let c = s.game().characteristics(gideon);
    assert!(c.types.types.contains(&CardType::Creature));
    assert!(c.types.types.contains(&CardType::Planeswalker));
    assert_eq!((c.power, c.toughness), (4, 4));
    assert!(keywords(&s, gideon).has(Keyword::Indestructible));
}

/// Ruling 2015-07-13: if Gideon is gone before the creature's controller's next
/// combat, the creature is no longer required to attack.
#[test]
fn gideon_battle_forged_plus_two_binds_nothing_once_gideon_is_gone() {
    use crate::support::{game::set_counters, play::attack_requirements};
    use managym::state::permanent::CounterKind;
    let (mut s, gideon, _) = gideon_targets_opposing_ogre();
    set_counters(&mut s, gideon, CounterKind::Loyalty, 0);
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(s.battlefield_permanents_named(0, GIDEON).is_empty());
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    let (forced, _) = attack_requirements(&mut s);
    assert!(forced.is_empty());
}

/// Ruling 2015-06-22: Gideon's +2 requirement is skipped for a creature that
/// is tapped when attackers are declared (CR 508.1c).
#[test]
fn gideon_forced_attack_skips_a_tapped_creature() {
    use crate::support::play::attack_requirements;
    let (mut s, _, ogre) = gideon_targets_opposing_ogre();
    s.advance_to_active_step(1, StepKind::Main);
    s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    let (forced, _) = attack_requirements(&mut s);
    assert!(forced.is_empty());
}

/// Ruling 2015-06-22 (7ad40f): Gideon becoming a creature is not entering the
/// battlefield, so Impact Tremors does not trigger.
#[test]
fn gideon_becoming_a_creature_does_not_trigger_enter_abilities() {
    use crate::support::play::{activate, resolve_top};
    let (mut s, gideon) = gideon_in_postcombat_main(&["Impact Tremors"]);
    s.force_permanent_on_battlefield(0, "Impact Tremors");
    let before = s.life(1);
    activate(&mut s, gideon, 2);
    resolve_top(&mut s);
    settle(&mut s);
    assert!(s.game().characteristics(gideon).is_creature());
    s.assert_life(1, before);
    // The trigger is live: an actual creature entering pings the opponent.
    enter_and_settle(&mut s, "Gray Ogre");
    s.assert_life(1, before - 1);
}

/// Ruling 2015-06-22 (10f4ff): damage to an animated Gideon is marked as damage
/// to a creature and also removes that many loyalty counters. His prevention
/// shield is switched off by Stomp (damage can't be prevented this turn).
#[test]
fn damage_to_an_animated_planeswalker_is_marked_and_removes_loyalty() {
    use crate::support::{
        inspect::counters_of,
        play::{activate, cast_profile, resolve_top},
    };
    use managym::state::{card::SpellProfile, game_object::Target, permanent::CounterKind};
    let (mut s, gideon) = gideon_in_postcombat_main(&["Bonecrusher Giant"]);
    activate(&mut s, gideon, 2);
    resolve_top(&mut s);
    settle(&mut s);
    let giant = crate::support::game::force_new_card_in_hand(&mut s, 0, "Bonecrusher Giant");
    s.set_player_mana_pool(0, "2R");
    cast_profile(&mut s, giant, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Permanent(gideon)));
    settle(&mut s);
    assert_eq!(counters_of(&s, gideon, CounterKind::Loyalty), 1);
    assert_eq!(
        s.game().state.permanents[gideon].as_ref().unwrap().damage,
        2
    );
}

/// Ruling 2015-06-22 (7c3164): Kytheon counts creatures declared as attackers,
/// not creatures put onto the battlefield attacking. Kari Zev's Ragavan makes a
/// third attacker, but only Kari Zev was declared besides Kytheon.
#[test]
fn kytheon_does_not_count_a_token_put_onto_the_battlefield_attacking() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with_group};
    let mut s = five_color_setup(&[KYTHEON, "Kari Zev, Skyship Raider"]);
    s.game_mut().skip_trivial = false;
    let kytheon = s.force_permanent_on_battlefield(0, KYTHEON);
    let kari = s.force_permanent_on_battlefield(0, "Kari Zev, Skyship Raider");
    clear_summoning_sickness(&mut s, kytheon);
    clear_summoning_sickness(&mut s, kari);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[kytheon, kari]);
    finish_combat(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, KYTHEON).len(), 1);
    assert!(s.battlefield_permanents_named(0, GIDEON).is_empty());
}

/// Ruling 2015-06-22 (7c3164): a declared attacker that has since left the
/// battlefield still counts.
#[test]
fn kytheon_counts_a_declared_attacker_that_left_the_battlefield() {
    use crate::support::{inspect::permanent_named, play::cast};
    use managym::state::game_object::Target;
    let mut s = kytheon_attacks_with(2, &["Lightning Bolt"]);
    let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
    s.set_player_mana_pool(0, "R");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    finish_combat(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert!(s.battlefield_permanents_named(0, KYTHEON).is_empty());
    permanent_named(&s, GIDEON);
}

/// Ruling 2015-06-22 (d7f7c3): an animated Gideon controlled by an opponent can
/// be attacked and can block in the same combat.
#[test]
fn an_animated_gideon_you_gave_away_is_attacked_and_blocks_at_once() {
    use crate::support::{
        game::{clear_summoning_sickness, force_new_card_in_hand},
        play::{activate, cast_card, choose, resolve_top},
    };
    use managym::{
        agent::action::Action,
        state::game_object::{AttackTarget, PlayerId, Target},
    };
    let (mut s, gideon) = gideon_in_postcombat_main(&["Harmless Offering"]);
    s.advance_to_active_step(0, StepKind::Main);
    let ogres = s.battlefield_permanents_named(0, "Gray Ogre");
    for ogre in &ogres {
        clear_summoning_sickness(&mut s, *ogre);
    }
    activate(&mut s, gideon, 2);
    resolve_top(&mut s);
    settle(&mut s);
    let offering = force_new_card_in_hand(&mut s, 0, "Harmless Offering");
    s.set_player_mana_pool(0, "2R");
    cast_card(&mut s, offering);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Permanent(gideon)));
    settle(&mut s);
    assert_eq!(
        s.game().state.permanents[gideon]
            .as_ref()
            .unwrap()
            .controller,
        PlayerId(1)
    );

    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    let target = s.game().permanent_object(gideon).unwrap();
    let (index, attacker) = s
        .action_space()
        .actions
        .iter()
        .enumerate()
        .find_map(|(index, a)| match a {
            Action::DeclareAttacker {
                permanent,
                attack: Some(AttackTarget::Permanent(o)),
                ..
            } if *o == target => Some((index, *permanent)),
            _ => None,
        })
        .expect("the opponent's animated Gideon can be attacked");
    s.step_action(index);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    choose(
        &mut s,
        |a| matches!(a, Action::DeclareBlocker { blocker, attacker: Some(t), .. } if *blocker == gideon && *t == attacker),
    );
}

/// Hangarback Walker's dies trigger counts the +1/+1 counters it had on the
/// battlefield (CR 603.10a), and its tap ability grows it.
#[test]
fn hangarback_walker_grows_then_dies_into_a_thopter_per_counter() {
    use crate::support::{
        game::{clear_summoning_sickness, force_new_card_in_hand, set_counters},
        inspect::{counters_of, permanent_named},
        play::{activate, cast_card},
    };
    use managym::state::{permanent::CounterKind, target::Target};
    let mut s = five_color_setup(&["Hangarback Walker", "Lightning Bolt"]);
    let walker = s.force_permanent_on_battlefield(0, "Hangarback Walker");
    clear_summoning_sickness(&mut s, walker);
    set_counters(&mut s, walker, CounterKind::PlusOnePlusOne, 1);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, walker, 0);
    settle(&mut s);
    let walker = permanent_named(&s, "Hangarback Walker");
    assert_eq!(counters_of(&s, walker, CounterKind::PlusOnePlusOne), 2);
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.set_player_mana_pool(0, "R");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(walker)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Thopter Token").len(), 2);
}

/// Hangarback Walker rulings 2015-06-22: both X values are equal, and a
/// simultaneous lethal -1/-1 batch still counts its +1/+1 counters.
#[test]
fn hangarback_walker_pays_both_x_and_counts_counters_before_a_lethal_batch() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, set_counters},
        inspect::{counters_of, permanent_named},
        play::{cast_card, choose_mode},
    };
    use managym::state::permanent::CounterKind;

    let mut s = five_color_unfunded_setup(&["Hangarback Walker"]);
    let card = force_new_card_in_hand(&mut s, 0, "Hangarback Walker");
    s.set_player_mana_pool(0, "4");
    cast_card(&mut s, card);
    choose_mode(&mut s, 2);
    settle(&mut s);
    let walker = permanent_named(&s, "Hangarback Walker");
    assert_eq!(counters_of(&s, walker, CounterKind::PlusOnePlusOne), 2);
    assert_eq!(
        s.game().state.players[0].mana_pool.total(),
        0,
        "X paid twice"
    );

    set_counters(&mut s, walker, CounterKind::PlusOnePlusOne, 3);
    set_counters(&mut s, walker, CounterKind::MinusOneMinusOne, 4);
    s.pass_priority();
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Thopter Token").len(), 3);
}

mod pia_and_kiran_nalaar {
    use crate::support::{
        game::five_color_setup,
        play::{activate, enter_and_settle, resolve_top, settle, target_opponent},
    };

    #[test]
    fn enters_with_two_thopters() {
        let mut s = five_color_setup(&["Pia and Kiran Nalaar"]);
        enter_and_settle(&mut s, "Pia and Kiran Nalaar");
        assert_eq!(s.battlefield_permanents_named(0, "Thopter Token").len(), 2);
    }

    /// Sacrificing an artifact pays for 2 damage to any target.
    #[test]
    fn sacrificing_an_artifact_deals_two_damage_to_any_target() {
        let mut s = five_color_setup(&["Pia and Kiran Nalaar"]);
        enter_and_settle(&mut s, "Pia and Kiran Nalaar");
        let pia = s.battlefield_permanents_named(0, "Pia and Kiran Nalaar")[0];
        s.set_player_mana_pool(0, "2R");
        let before = s.life(1);
        activate(&mut s, pia, 0);
        target_opponent(&mut s);
        settle(&mut s);
        resolve_top(&mut s);
        assert_eq!(s.life(1), before - 2);
        assert_eq!(s.battlefield_permanents_named(0, "Thopter Token").len(), 1);
    }
}

#[test]
fn impersonator_looting_as_jace_stays_exiled_when_it_cannot_return_transformed() {
    use crate::support::{
        game::{clear_summoning_sickness, plant_in_graveyard},
        inspect::{card_of, permanent_of, zone_of},
        play::{activate, cast, resolve_top, select_card},
    };
    use managym::state::{game_object::Target, player::ManaPayment};
    let mut s = five_color_setup(&[JACE_PRODIGY, "Clever Impersonator", "Forest"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    for _ in 0..4 {
        plant_in_graveyard(&mut s, 0, "Forest");
    }
    let jace = s.force_permanent_on_battlefield(0, JACE_PRODIGY);
    let original = card_of(&s, jace);
    let card = cast(&mut s, "Clever Impersonator");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(jace)));
    let copy = permanent_of(&s, card).unwrap();
    let keep = card_of(&s, copy);
    select_card(&mut s, keep);
    settle(&mut s);
    assert_eq!(zone_of(&s, original), Some(ZoneType::Graveyard));
    clear_summoning_sickness(&mut s, copy);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, copy, 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert!(s.battlefield_permanents_named(0, JACE_TELEPATH).is_empty());
}

#[test]
fn jace_casts_ice_or_a_modal_front_from_the_graveyard_and_exiles_the_card() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{card_of, now, permanent_named, tapped, zone_of},
        play::{activate, cast_card, cast_profile},
    };
    use managym::state::{card::SpellProfile, game_object::Target};

    for (name, mana) in [("Fire // Ice", "1U"), ("Sink into Stupor", "1UU")] {
        let mut s = jace_with_spells(4, &[name]);
        let jace = permanent_named(&s, JACE_PRODIGY);
        activate(&mut s, jace, 0);
        settle(&mut s);
        let walker = permanent_named(&s, JACE_TELEPATH);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let creature = card_of(&s, ogre);
        let spell = plant_in_graveyard(&mut s, 0, name);
        activate(&mut s, walker, 1);
        assert!(s.choose_target(Target::GraveyardCard(now(&s, spell))));
        settle(&mut s);
        s.set_player_mana_pool(0, mana);
        s.game_mut().scenario_refresh_priority().unwrap();
        let hand = s.zone_size(0, ZoneType::Hand);
        if name == "Fire // Ice" {
            cast_profile(&mut s, spell, SpellProfile::SplitRight);
        } else {
            cast_card(&mut s, spell);
        }
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(zone_of(&s, spell), Some(ZoneType::Exile));
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
        if name == "Fire // Ice" {
            assert!(tapped(&s, ogre));
            s.assert_zone_size(0, ZoneType::Hand, hand + 1);
        } else {
            assert_eq!(zone_of(&s, creature), Some(ZoneType::Hand));
        }
    }
}

/// Spell mastery counts instant and sorcery cards in the graveyard; Dark
/// Petition itself is still on the stack and does not count.
#[test]
fn dark_petition_adds_bbb_only_with_two_instants_or_sorceries_in_the_graveyard() {
    use crate::support::{
        game::{five_color_unfunded_setup, plant_in_graveyard},
        inspect::hand,
        play::{cast, resolve_top, search_select},
    };
    for (spells, mana) in [(0, 0), (1, 0), (2, 3)] {
        let mut s = five_color_unfunded_setup(&["Dark Petition", "Serra Angel", "Lightning Bolt"]);
        for _ in 0..spells {
            plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        }
        s.set_player_mana_pool(0, "3BB");
        cast(&mut s, "Dark Petition");
        resolve_top(&mut s);
        let offered = search_select(&mut s, |name| name == "Serra Angel");
        assert!(offered.iter().any(|n| n == "Serra Angel"));
        assert!(hand(&s, 0)
            .iter()
            .any(|id| s.game().state[*id].name == "Serra Angel"));
        assert_eq!(
            s.game().state.players[0].mana_pool.total(),
            mana,
            "{spells}"
        );
    }
}

#[test]
fn whirler_rogue_makes_thopters_that_tap_for_unblockability_while_summoning_sick() {
    use crate::support::{
        game::five_color_setup,
        inspect::{permanent_of, tapped},
        play::{activate, enter_and_settle, select_cost_cards, settle},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Whirler Rogue", "Gray Ogre"]);
    let rogue = enter_and_settle(&mut s, "Whirler Rogue");
    let rogue = permanent_of(&s, rogue).unwrap();
    let thopters = s.battlefield_permanents_named(0, "Thopter Token");
    assert_eq!(thopters.len(), 2);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    activate(&mut s, rogue, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    select_cost_cards(&mut s);
    settle(&mut s);
    assert!(thopters.iter().all(|t| tapped(&s, *t)));
}

/// Oracle ruling: making a creature unblockable after it was blocked does not
/// remove the blocker.
#[test]
fn whirler_rogue_unblockable_after_blockers_leaves_the_attacker_blocked() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        inspect::permanent_of,
        play::{
            activate, attack_with, choose, enter_and_settle, pass_until, select_cost_cards, settle,
        },
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::game_object::Target,
    };

    let mut s = combat_priority_setup(&["Whirler Rogue", "Gray Ogre", "Hill Giant"]);
    let rogue = enter_and_settle(&mut s, "Whirler Rogue");
    let rogue = permanent_of(&s, rogue).unwrap();
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.force_permanent_on_battlefield(1, "Hill Giant");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    choose(&mut s, |a| {
        matches!(
            a,
            Action::DeclareBlocker {
                attacker: Some(_),
                ..
            }
        )
    });
    pass_until(&mut s, ActionSpaceKind::Priority);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, rogue, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    select_cost_cards(&mut s);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(
        s.life(1),
        20,
        "the blocked Ogre deals no damage to the player"
    );
}

mod archangel_of_tithes {
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_unfunded_setup, set_counters, until_end_of_turn,
            Scenario,
        },
        play::{attack_with, attack_with_group, pass_until, spend_colorless},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::{combat::AttackTarget, turn::StepKind},
        state::{
            card::{Restriction, StaticAbility, StaticRestriction, StaticScope},
            effect::Modification,
            game_object::{PermanentId, PlayerId},
            permanent::CounterKind,
        },
    };

    const ARCHANGEL: &str = "Archangel of Tithes";
    const CHANDRA: &str = "Chandra, Chill of Compliance";
    const PLAYER: Option<AttackTarget> = Some(AttackTarget::Player(PlayerId(1)));

    fn board() -> Scenario {
        five_color_unfunded_setup(&[
            ARCHANGEL,
            CHANDRA,
            "Gray Ogre",
            "Bear Cub",
            "Llanowar Elves",
            "Wind Drake",
            "Boggart Brute",
            "Invasion of Gobakhan",
        ])
    }

    fn creature(s: &mut Scenario, player: usize, name: &str) -> PermanentId {
        let id = s.force_permanent_on_battlefield(player, name);
        clear_summoning_sickness(s, id);
        id
    }

    fn offers(s: &Scenario) -> Vec<Option<AttackTarget>> {
        s.action_space()
            .actions
            .iter()
            .filter_map(|action| match action {
                Action::DeclareAttacker { attack, .. } => Some(*attack),
                _ => None,
            })
            .collect()
    }

    fn to_attack(s: &mut Scenario) {
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(s, ActionSpaceKind::DeclareAttacker);
    }

    /// Blockers offered a block of `attacker`, in the order asked.
    fn block_offers(s: &Scenario) -> Vec<Option<PermanentId>> {
        s.action_space()
            .actions
            .iter()
            .filter_map(|action| match action {
                Action::DeclareBlocker { attacker, .. } => Some(*attacker),
                _ => None,
            })
            .collect()
    }

    fn blocked_by(s: &Scenario, attacker: PermanentId) -> Vec<PermanentId> {
        s.game()
            .state
            .combat
            .as_ref()
            .and_then(|combat| combat.attacker_to_blockers.get(&attacker).cloned())
            .unwrap_or_default()
    }

    /// Untapped, Archangel taxes attacks on its controller and on their
    /// planeswalkers ({1} each, CR 508.1d) but not on a battle (CR 506.2);
    /// an attacker with no mana to pay can only decline. Tapped, it taxes
    /// nothing.
    #[test]
    fn archangel_of_tithes_taxes_attacks_on_you_and_your_planeswalkers_while_untapped() {
        let mut s = board();
        let archangel = s.force_permanent_on_battlefield(1, ARCHANGEL);
        let walker = s.force_permanent_on_battlefield(1, CHANDRA);
        set_counters(&mut s, walker, CounterKind::Loyalty, 3);
        creature(&mut s, 0, "Gray Ogre");
        to_attack(&mut s);
        assert_eq!(offers(&s), vec![None], "no mana pays for any attack");

        // CR 506.2: a battle isn't a player or planeswalker, so it is untaxed.
        let mut s = board();
        s.force_permanent_on_battlefield(1, ARCHANGEL);
        let siege = crate::support::play::enter_and_settle(&mut s, "Invasion of Gobakhan");
        creature(&mut s, 0, "Gray Ogre");
        to_attack(&mut s);
        assert!(
            offers(&s).contains(&Some(AttackTarget::Permanent(siege))),
            "the battle can be attacked without paying"
        );
        assert!(!offers(&s).contains(&PLAYER), "the player stays taxed");

        let mut s = board();
        let archangel_id = s.force_permanent_on_battlefield(1, ARCHANGEL);
        let walker = s.force_permanent_on_battlefield(1, CHANDRA);
        set_counters(&mut s, walker, CounterKind::Loyalty, 3);
        creature(&mut s, 0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Forest");
        to_attack(&mut s);
        let walker_target = s.game().state.permanents[walker].as_ref().unwrap().object;
        let mut taxed = offers(&s);
        taxed.sort_by_key(|o| o.is_some());
        assert_eq!(
            taxed,
            vec![None, PLAYER, Some(AttackTarget::Permanent(walker_target))],
            "{{1}} pays for the player or the planeswalker"
        );

        let mut s = board();
        let tapped = s.force_permanent_on_battlefield(1, ARCHANGEL);
        s.game_mut().state.permanents[tapped]
            .as_mut()
            .unwrap()
            .tapped = true;
        creature(&mut s, 0, "Gray Ogre");
        to_attack(&mut s);
        assert!(
            offers(&s).contains(&PLAYER),
            "a tapped Archangel taxes nothing"
        );
        let _ = (archangel, archangel_id);
    }

    /// Ruling ee51f5021031: an untapped creature that attacks each combat if
    /// able, with mana available to pay, may still stay home: it is never
    /// required to pay the tax (CR 508.1d).
    #[test]
    fn archangel_of_tithes_excuses_a_creature_that_must_attack() {
        let mut s = board();
        s.force_permanent_on_battlefield(1, ARCHANGEL);
        let ogre = creature(&mut s, 0, "Gray Ogre");
        until_end_of_turn(
            &mut s,
            ogre,
            Modification::GrantStatic(Box::new(StaticAbility::Restriction(StaticRestriction {
                any_zone: false,
                kind: Restriction::AttacksEachCombat,
                scope: StaticScope::This,
                unless: None,
            }))),
        );
        s.force_permanent_on_battlefield(0, "Forest");
        to_attack(&mut s);
        let offered = offers(&s);
        assert!(offered.contains(&PLAYER), "{{1}} pays for the attack");
        assert!(offered.contains(&None), "the Ogre may decline to attack");
    }

    fn attacking_archangel(s: &mut Scenario) -> PermanentId {
        let archangel = creature(s, 0, ARCHANGEL);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with(s, archangel);
        pass_until(s, ActionSpaceKind::DeclareBlocker);
        archangel
    }

    /// An attacking Archangel taxes each blocking creature {1} (CR 509.1c):
    /// with one {1} only one of two blockers may block, and the tax is paid
    /// after the last blocker answers; with two, both may.
    #[test]
    fn archangel_of_tithes_taxes_every_block_while_attacking() {
        for (plains, blockers) in [(1, 1), (2, 2)] {
            let mut s = board();
            for _ in 0..plains {
                s.force_permanent_on_battlefield(1, "Plains");
            }
            s.force_permanent_on_battlefield(1, "Wind Drake");
            s.force_permanent_on_battlefield(1, "Wind Drake");
            let archangel = attacking_archangel(&mut s);
            assert!(block_offers(&s).contains(&Some(archangel)));
            s.declare_block();
            while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
                if block_offers(&s).contains(&None) && blocked_by(&s, archangel).len() < blockers {
                    assert!(blocked_by(&s, archangel).len() < blockers);
                    s.declare_block();
                } else {
                    s.decline_block();
                }
            }
            spend_colorless(&mut s);
            assert_eq!(
                blocked_by(&s, archangel).len(),
                blockers,
                "{plains} mana pays for {blockers} blockers"
            );
        }
    }

    /// Menace needs two blockers (CR 509.1b) and each costs {1}: one {1}
    /// leaves a Menace attacker unblockable, two let a pair block it.
    #[test]
    fn archangel_of_tithes_budget_decides_whether_menace_can_be_blocked() {
        for (plains, offered) in [(1, false), (2, true)] {
            let mut s = board();
            for _ in 0..plains {
                s.force_permanent_on_battlefield(1, "Plains");
            }
            s.force_permanent_on_battlefield(1, "Wind Drake");
            s.force_permanent_on_battlefield(1, "Wind Drake");
            let archangel = creature(&mut s, 0, ARCHANGEL);
            let brute = creature(&mut s, 0, "Boggart Brute");
            s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
            attack_with_group(&mut s, &[archangel, brute]);
            pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
            if offered {
                assert_eq!(block_offers(&s), [Some(brute), Some(archangel), None]);
                s.step_action(0);
                // The second Drake must finish the group, even with one payment left.
                if s.action_space().kind == ActionSpaceKind::DeclareBlocker {
                    assert_eq!(block_offers(&s), [Some(brute)]);
                    s.declare_block();
                }
                assert_eq!(blocked_by(&s, brute).len(), 2);
            } else {
                assert_eq!(block_offers(&s), [Some(archangel), None]);
                s.decline_block();
                assert!(block_offers(&s).iter().all(Option::is_none));
            }
        }
    }

    #[test]
    fn archangel_of_tithes_last_payment_can_join_but_not_start_a_menace_group() {
        let mut s = board();
        for _ in 0..4 {
            s.force_permanent_on_battlefield(1, "Plains");
            creature(&mut s, 1, "Wind Drake");
        }
        let angel = creature(&mut s, 0, ARCHANGEL);
        let ogre = creature(&mut s, 0, "Gray Ogre");
        let brute = creature(&mut s, 0, "Boggart Brute");
        let other = creature(&mut s, 0, "Boggart Brute");
        until_end_of_turn(
            &mut s,
            ogre,
            Modification::GrantStatic(Box::new(StaticAbility::Restriction(StaticRestriction {
                any_zone: false,
                kind: Restriction::CantBeBlockedByMoreThanOne,
                scope: StaticScope::This,
                unless: None,
            }))),
        );
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[angel, ogre, brute, other]);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        for target in [ogre, other, other] {
            let index = block_offers(&s)
                .iter()
                .position(|a| *a == Some(target))
                .unwrap();
            s.step_action(index);
        }
        assert_eq!(block_offers(&s), [Some(other), Some(angel), None]);
    }

    /// With nothing to pay, blocking isn't offered at all.
    #[test]
    fn archangel_of_tithes_leaves_blockers_unoffered_without_mana() {
        let mut s = board();
        s.force_permanent_on_battlefield(1, "Wind Drake");
        let archangel = creature(&mut s, 0, ARCHANGEL);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with(&mut s, archangel);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::CombatDamage);
        assert!(blocked_by(&s, archangel).is_empty());
    }

    /// The tax applies to every block while Archangel attacks (CR 509.1c),
    /// not only blocks of Archangel: a Bear Cub blocking a different
    /// attacker is offered that block only with {1} to pay.
    #[test]
    fn archangel_of_tithes_taxes_a_block_of_a_different_attacker() {
        for (plains, offered) in [(0, false), (1, true)] {
            let mut s = board();
            for _ in 0..plains {
                s.force_permanent_on_battlefield(1, "Plains");
            }
            creature(&mut s, 1, "Bear Cub");
            let archangel = creature(&mut s, 0, ARCHANGEL);
            let ogre = creature(&mut s, 0, "Gray Ogre");
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with_group(&mut s, &[archangel, ogre]);
            pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
            assert_eq!(
                block_offers(&s).contains(&Some(ogre)),
                offered,
                "{plains} mana: blocking the Ogre offered = {offered}"
            );
        }
    }

    /// A blocking mana creature pays its own {1} block tax by tapping for
    /// mana; a Bear Cub with no mana source cannot.
    #[test]
    fn archangel_of_tithes_lets_a_mana_creature_pay_its_own_block_tax() {
        for (blocker, offered) in [("Llanowar Elves", true), ("Bear Cub", false)] {
            let mut s = board();
            creature(&mut s, 1, blocker);
            let archangel = creature(&mut s, 0, ARCHANGEL);
            let ogre = creature(&mut s, 0, "Gray Ogre");
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with_group(&mut s, &[archangel, ogre]);
            pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
            assert_eq!(
                block_offers(&s).contains(&Some(ogre)),
                offered,
                "{blocker} blocking the Ogre offered = {offered}"
            );
        }
    }

    /// Two attacking Archangels each tax a block {1}: a lone blocker needs
    /// {2} (CR 509.1c, 117.7).
    #[test]
    fn archangel_of_tithes_taxes_stack_across_two_attacking_archangels() {
        for (plains, offered) in [(1, false), (2, true)] {
            let mut s = board();
            for _ in 0..plains {
                s.force_permanent_on_battlefield(1, "Plains");
            }
            s.force_permanent_on_battlefield(1, "Wind Drake");
            let first = creature(&mut s, 0, ARCHANGEL);
            let second = creature(&mut s, 0, ARCHANGEL);
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with_group(&mut s, &[first, second]);
            pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
            assert_eq!(
                block_offers(&s).contains(&Some(first)),
                offered,
                "{plains} mana against two Archangels: block offered = {offered}"
            );
        }
    }

    /// A block tax excuses a blocking requirement (CR 509.1c: no requirement
    /// compels paying a cost): with {1} available, a creature that must block
    /// is offered both the block and declining.
    #[test]
    fn archangel_of_tithes_excuses_a_creature_that_must_block() {
        let mut s = board();
        s.force_permanent_on_battlefield(1, "Plains");
        let drake = s.force_permanent_on_battlefield(1, "Wind Drake");
        until_end_of_turn(
            &mut s,
            drake,
            Modification::GrantStatic(Box::new(StaticAbility::Restriction(StaticRestriction {
                any_zone: false,
                kind: Restriction::BlocksEachCombat,
                scope: StaticScope::This,
                unless: None,
            }))),
        );
        let archangel = attacking_archangel(&mut s);
        let offered = block_offers(&s);
        assert!(
            offered.contains(&Some(archangel)),
            "{{1}} pays for the block"
        );
        assert!(offered.contains(&None), "the tax excuses the must-block");
    }

    /// The grouped DeclareBlockers decision enforces the block tax the same
    /// way (CR 509.1c): a group costing more than the budget is refused
    /// without touching the game, and a legal group parks on the payment.
    #[test]
    fn archangel_of_tithes_taxes_a_grouped_block_declaration() {
        use managym::{
            experience::ObjectRenderId,
            flow::decision_group::{DecisionChoice, PlannedBlock},
        };
        let render = |s: &Scenario, id: PermanentId| {
            let permanent = s.game().state.permanents[id].as_ref().unwrap();
            ObjectRenderId {
                entity: permanent.id.0,
                incarnation: permanent.object.generation(),
            }
        };
        let mut s = board();
        s.force_permanent_on_battlefield(1, "Plains");
        let drakes = [
            s.force_permanent_on_battlefield(1, "Wind Drake"),
            s.force_permanent_on_battlefield(1, "Wind Drake"),
        ];
        let archangel = attacking_archangel(&mut s);
        let active = s.game().decision(Some(PlayerId(1))).unwrap();
        let group = |s: &Scenario, blockers: &[PermanentId]| DecisionChoice::DeclareBlockers {
            blocks: blockers
                .iter()
                .map(|blocker| PlannedBlock {
                    blocker: render(s, *blocker),
                    attacker: render(s, archangel),
                })
                .collect(),
        };

        let over_budget = group(&s, &drakes);
        let before = s.game().state.deterministic_hash();
        assert!(s
            .game()
            .preview(Some(&active.address), &over_budget)
            .unwrap()
            .refused
            .is_some());
        assert!(s
            .game_mut()
            .submit(Some(&active.address), &over_budget)
            .is_err());
        assert_eq!(
            s.game().state.deterministic_hash(),
            before,
            "refusal is read-only"
        );
        assert!(!s.game().state.combat.as_ref().unwrap().block_tax_charged);

        let one = group(&s, &drakes[..1]);
        s.game_mut().submit(Some(&active.address), &one).unwrap();
        assert!(s.game().state.combat.as_ref().unwrap().block_tax_charged);
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);

        let parked = s.snapshot();
        s.step_action(0);
        spend_colorless(&mut s);
        let live = s.game().state.deterministic_hash();
        // Identical Drakes are interchangeable, so either may be the one that blocks.
        let blockers = blocked_by(&s, archangel);
        assert!(blockers.len() == 1 && drakes.contains(&blockers[0]));
        s.restore(&parked);
        s.step_action(0);
        spend_colorless(&mut s);
        assert_eq!(
            s.game().state.deterministic_hash(),
            live,
            "a fork mid-payment matches"
        );
    }

    /// A Archangel that isn't attacking taxes no block.
    #[test]
    fn archangel_of_tithes_taxes_no_block_while_not_attacking() {
        let mut s = board();
        s.force_permanent_on_battlefield(0, ARCHANGEL);
        let ogre = creature(&mut s, 0, "Gray Ogre");
        creature(&mut s, 1, "Bear Cub");
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        assert!(block_offers(&s).contains(&Some(ogre)));
    }
}
