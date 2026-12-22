//! New Capenna Commander behavior through ordinary play.
#[test]
fn named_coil_upkeep_copies_only_another_controlled_nonland() {
    use crate::support::inspect::offered_targets;
    use crate::support::{game::five_color_setup, inspect::card_of, play::settle};
    use managym::flow::turn::StepKind;
    use managym::state::game_object::{PlayerId, Target};
    use managym::state::{
        ability::{Ability, Effect, TriggerCondition, TriggerSubject},
        effect::{Affected, EffectDuration, Modification},
    };
    let mut s = five_color_setup(&["Extravagant Replication", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Extravagant Replication");
    let coil = s
        .game_mut()
        .create_token("token.komas_coil", PlayerId(0))
        .unwrap();
    let clue = s
        .game_mut()
        .create_token("token.clue", PlayerId(0))
        .unwrap();
    s.force_permanent_on_battlefield(0, "Island");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(s.game().state.stack_objects.is_empty() && offered_targets(&s).is_empty());
    s.advance_to_active_step(0, StepKind::Upkeep);
    let targets = offered_targets(&s);
    assert_eq!(targets.len(), 2);
    for candidate in [coil, clue] {
        assert!(targets.contains(&Target::Permanent(candidate)));
    }
    assert!(s.choose_target(Target::Permanent(coil)));
    let object = card_of(&s, coil);
    s.game_mut().apply_continuous(
        None,
        PlayerId(0),
        [Affected::Object(object)],
        Modification::GrantTriggered(Box::new(Ability::Triggered {
            condition: TriggerCondition::dies(TriggerSubject::This),
            intervening_if: None,
            program: vec![Effect::gain_life(3)].into(),
        })),
        EffectDuration::EndOfTurn,
    );
    settle(&mut s);
    let coils = s.battlefield_permanents_named(0, "Koma's Coil");
    assert_eq!(coils.len(), 2);
    for id in coils {
        assert_eq!(
            s.game().characteristics(id).triggered_abilities.len(),
            usize::from(id == coil)
        );
    }
}

mod currency_converter {
    use crate::support::{
        game::{
            clear_hand, clear_summoning_sickness, five_color_unfunded_setup, force_lands,
            force_new_card_in_hand,
        },
        inspect::{now, zone_of},
        play::{activate, cast_card, choose_mode, resolve_top, select_card, settle},
    };
    use managym::state::zone::ZoneType;

    /// A discarded card may be exiled with the Converter; tapping it puts
    /// that card into its owner's graveyard, and a land makes a Treasure.
    #[test]
    fn exiles_a_discard_then_converts_a_land_to_treasure() {
        let mut s =
            five_color_unfunded_setup(&["Currency Converter", "Thrill of Possibility", "Forest"]);
        force_lands(&mut s, 0, "Mountain", 2);
        let conv = s.force_permanent_on_battlefield(0, "Currency Converter");
        clear_summoning_sickness(&mut s, conv);
        clear_hand(&mut s, 0);
        let spell = force_new_card_in_hand(&mut s, 0, "Thrill of Possibility");
        let fodder = force_new_card_in_hand(&mut s, 0, "Forest");
        cast_card(&mut s, spell);
        select_card(&mut s, fodder);
        resolve_top(&mut s);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, fodder)), Some(ZoneType::Exile));
        activate(&mut s, conv, 1);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, fodder)), Some(ZoneType::Graveyard));
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    }

    /// Nonland cards come back as a 2/2 black Rogue, not a Treasure.
    #[test]
    fn converts_a_nonland_to_a_rogue() {
        let mut s = five_color_unfunded_setup(&[
            "Currency Converter",
            "Thrill of Possibility",
            "Gray Ogre",
        ]);
        force_lands(&mut s, 0, "Mountain", 2);
        let conv = s.force_permanent_on_battlefield(0, "Currency Converter");
        clear_summoning_sickness(&mut s, conv);
        clear_hand(&mut s, 0);
        let spell = force_new_card_in_hand(&mut s, 0, "Thrill of Possibility");
        let fodder = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        cast_card(&mut s, spell);
        select_card(&mut s, fodder);
        resolve_top(&mut s);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, fodder)), Some(ZoneType::Exile));
        activate(&mut s, conv, 1);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, fodder)), Some(ZoneType::Graveyard));
        assert_eq!(s.battlefield_permanents_named(0, "Rogue Token").len(), 1);
        assert!(s
            .battlefield_permanents_named(0, "Treasure Token")
            .is_empty());
    }

    /// The trigger says "from your graveyard": a card Rest in Peace already
    /// exiled never reached the graveyard, so it is not linked to the Converter.
    #[test]
    fn ignores_a_discard_exiled_by_rest_in_peace() {
        let mut s = five_color_unfunded_setup(&[
            "Currency Converter",
            "Thrill of Possibility",
            "Gray Ogre",
            "Rest in Peace",
        ]);
        force_lands(&mut s, 0, "Mountain", 2);
        let conv = s.force_permanent_on_battlefield(0, "Currency Converter");
        clear_summoning_sickness(&mut s, conv);
        s.force_permanent_on_battlefield(0, "Rest in Peace");
        clear_hand(&mut s, 0);
        let spell = force_new_card_in_hand(&mut s, 0, "Thrill of Possibility");
        let fodder = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        cast_card(&mut s, spell);
        select_card(&mut s, fodder);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, fodder)), Some(ZoneType::Exile));
        activate(&mut s, conv, 1);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, fodder)), Some(ZoneType::Exile));
        assert!(s.battlefield_permanents_named(0, "Rogue Token").is_empty());
        assert!(s
            .battlefield_permanents_named(0, "Treasure Token")
            .is_empty());
    }

    /// A land linked before Rest in Peace arrived is still a land card when the
    /// graveyard move is replaced into exile: the Treasure still comes.
    #[test]
    fn a_land_replaced_into_exile_by_rest_in_peace_still_makes_a_treasure() {
        let mut s = five_color_unfunded_setup(&[
            "Currency Converter",
            "Thrill of Possibility",
            "Forest",
            "Rest in Peace",
        ]);
        force_lands(&mut s, 0, "Mountain", 2);
        let conv = s.force_permanent_on_battlefield(0, "Currency Converter");
        clear_summoning_sickness(&mut s, conv);
        clear_hand(&mut s, 0);
        let spell = force_new_card_in_hand(&mut s, 0, "Thrill of Possibility");
        let fodder = force_new_card_in_hand(&mut s, 0, "Forest");
        cast_card(&mut s, spell);
        select_card(&mut s, fodder);
        resolve_top(&mut s);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, fodder)), Some(ZoneType::Exile));
        s.force_permanent_on_battlefield(0, "Rest in Peace");
        activate(&mut s, conv, 1);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, fodder)), Some(ZoneType::Exile));
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
        assert!(s.battlefield_permanents_named(0, "Rogue Token").is_empty());
    }
}

/// Lethal Scheme: every creature that convoked it connives when it resolves
/// (CR 702.51a, 701.50a), including one the spell itself destroyed, which
/// still draws and discards but gets no counter (CR 608.2h).
#[test]
fn lethal_scheme_connives_each_convoker_even_one_it_destroyed() {
    use crate::support::{
        game::{clear_hand, five_color_unfunded_setup, force_new_card_in_hand, pin_top},
        inspect::{counters_of, permanent_of},
        play::{cast_card, choose, pass_until, pay_rest, resolve_everything},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::{permanent::CounterKind, zone::ZoneType};
    // (target is a convoker, expected counters on the surviving convoker)
    for target_convoker in [false, true] {
        let mut s = five_color_unfunded_setup(&[
            "Lethal Scheme",
            "Gray Ogre",
            "Hill Giant",
            "Swamp",
            "Swamp",
            "Island",
        ]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Swamp");
        s.force_permanent_on_battlefield(0, "Swamp");
        clear_hand(&mut s, 0);
        let scheme = force_new_card_in_hand(&mut s, 0, "Lethal Scheme");
        pin_top(&mut s, &["Hill Giant", "Island"]);
        let (ogre_card, giant_card) = (
            crate::support::inspect::card_of(&s, ogre),
            crate::support::inspect::card_of(&s, giant),
        );
        cast_card(&mut s, scheme);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        let target = if target_convoker { giant } else { victim };
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(target)));
        for creature in [ogre, giant] {
            choose(
                &mut s,
                |a| matches!(a, Action::WaterbendTap { permanent, .. } if *permanent == creature),
            );
        }
        pay_rest(&mut s);
        resolve_everything(&mut s);
        let giant_gone = permanent_of(&s, giant_card).is_none();
        assert_eq!(giant_gone, target_convoker);
        // Two connives each drew a card and discarded one: the hand stays empty.
        assert!(crate::support::inspect::hand(&s, 0).is_empty());
        // The spell, both discards, and the destroyed convoker if any.
        s.assert_zone_size(0, ZoneType::Graveyard, 3 + usize::from(target_convoker));
        let counters = |card| {
            permanent_of(&s, card).map_or(0, |id| counters_of(&s, id, CounterKind::PlusOnePlusOne))
        };
        // Only the nonland discard earns a counter, and only a creature still
        // on the battlefield can take it.
        if target_convoker {
            assert_eq!(counters(ogre_card), 1, "ogre counters");
        } else {
            assert_eq!(counters(ogre_card) + counters(giant_card), 1);
        }
    }
}

/// Lethal Scheme: a convoker an opponent took control of before the spell
/// resolves connives under its current controller, who draws, discards, and
/// takes the counter (CR 702.51a, 701.50a); the caster's hand is untouched.
#[test]
fn lethal_scheme_connives_a_stolen_convoker_for_its_new_controller() {
    use crate::support::{
        game::{clear_hand, five_color_unfunded_setup, force_new_card_in_hand, pin_library_top},
        inspect::{counters_of, hand, permanent_of},
        play::{cast_card, choose, pass_until, pay_rest, resolve_everything},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::{
        game_object::{PlayerId, Target},
        permanent::CounterKind,
        zone::ZoneType,
    };

    let mut s = five_color_unfunded_setup(&[
        "Lethal Scheme",
        "Gray Ogre",
        "Hill Giant",
        "Swamp",
        "Swamp",
        "Island",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Swamp");
    }
    clear_hand(&mut s, 0);
    clear_hand(&mut s, 1);
    let scheme = force_new_card_in_hand(&mut s, 0, "Lethal Scheme");
    pin_library_top(&mut s, 1, &["Hill Giant"]);
    let ogre_card = crate::support::inspect::card_of(&s, ogre);
    cast_card(&mut s, scheme);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(victim)));
    choose(
        &mut s,
        |a| matches!(a, Action::WaterbendTap { permanent, .. } if *permanent == ogre),
    );
    pay_rest(&mut s);
    // The opponent gains control of the convoker while the spell is on the stack.
    s.game_mut().state.permanents[ogre]
        .as_mut()
        .unwrap()
        .controller = PlayerId(1);
    resolve_everything(&mut s);
    let stolen = permanent_of(&s, ogre_card).expect("the convoker survives");
    assert_eq!(counters_of(&s, stolen, CounterKind::PlusOnePlusOne), 1);
    assert!(hand(&s, 0).is_empty() && hand(&s, 1).is_empty());
    s.assert_zone_size(0, ZoneType::Graveyard, 1);
    s.assert_zone_size(1, ZoneType::Graveyard, 2);
}

/// Lethal Scheme cast with no convoke: nothing connives (CR 702.51a), so the
/// hand and graveyard change only by the spell itself.
#[test]
fn lethal_scheme_without_convokers_connives_nothing() {
    use crate::support::{
        game::{clear_hand, five_color_unfunded_setup, force_new_card_in_hand, pin_top},
        play::{cast_card, pass_until, pay_rest, resolve_everything},
    };
    use managym::agent::action::ActionSpaceKind;
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_unfunded_setup(&["Lethal Scheme", "Gray Ogre", "Swamp", "Island"]);
    let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
    for _ in 0..4 {
        s.force_permanent_on_battlefield(0, "Swamp");
    }
    clear_hand(&mut s, 0);
    let scheme = force_new_card_in_hand(&mut s, 0, "Lethal Scheme");
    pin_top(&mut s, &["Island"]);
    cast_card(&mut s, scheme);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(victim)));
    pay_rest(&mut s);
    resolve_everything(&mut s);
    assert!(crate::support::inspect::hand(&s, 0).is_empty());
    s.assert_zone_size(0, ZoneType::Graveyard, 1);
    s.assert_zone_size(1, ZoneType::Graveyard, 1);
}

#[test]
fn lethal_scheme_counts_the_discard_not_the_draw() {
    use crate::support::{
        game::{clear_hand, five_color_unfunded_setup, force_new_card_in_hand, pin_top},
        inspect::{counters, hand, now},
        play::{cast_card, choose, pass_until, pay_rest, resolve_everything, select_card},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::game_object::Target;

    for (held, draw) in [("Island", "Hill Giant"), ("Hill Giant", "Island")] {
        for discard_draw in [false, true] {
            let mut s = five_color_unfunded_setup(&[
                "Lethal Scheme",
                "Gray Ogre",
                "Hill Giant",
                "Swamp",
                "Swamp",
                "Swamp",
                "Island",
            ]);
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
            for _ in 0..3 {
                s.force_permanent_on_battlefield(0, "Swamp");
            }
            clear_hand(&mut s, 0);
            let scheme = force_new_card_in_hand(&mut s, 0, "Lethal Scheme");
            let old = force_new_card_in_hand(&mut s, 0, held);
            let new = pin_top(&mut s, &[draw])[0];
            cast_card(&mut s, scheme);
            pass_until(&mut s, ActionSpaceKind::ChooseTarget);
            assert!(s.choose_target(Target::Permanent(victim)));
            choose(
                &mut s,
                |a| matches!(a, Action::WaterbendTap { permanent, .. } if *permanent == ogre),
            );
            pay_rest(&mut s);
            pass_until(&mut s, ActionSpaceKind::Discard);
            let (discard, keep, name) = if discard_draw {
                (new, old, draw)
            } else {
                (old, new, held)
            };
            select_card(&mut s, discard);
            resolve_everything(&mut s);
            assert!(s.game().state.permanents[victim].is_none());
            assert_eq!(hand(&s, 0), [now(&s, keep)]);
            assert_eq!(counters(&s, ogre), if name == "Island" { 0 } else { 1 });
        }
    }
}

/// Lethal Scheme: two creatures told to connive together connive one at a
/// time, their controller choosing the order (CR 701.50d).
#[test]
fn lethal_scheme_offers_the_convokers_controller_the_connive_order() {
    use crate::support::{
        game::{clear_hand, five_color_unfunded_setup, force_new_card_in_hand, pin_top},
        play::{cast_card, choose, pass_until, pay_rest, resolve_top},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::game_object::Target;

    for first in 0..2 {
        let mut s = five_color_unfunded_setup(&[
            "Lethal Scheme",
            "Gray Ogre",
            "Hill Giant",
            "Swamp",
            "Island",
        ]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Swamp");
        s.force_permanent_on_battlefield(0, "Swamp");
        clear_hand(&mut s, 0);
        let scheme = force_new_card_in_hand(&mut s, 0, "Lethal Scheme");
        pin_top(&mut s, &["Hill Giant", "Island"]);
        cast_card(&mut s, scheme);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(victim)));
        for creature in [ogre, giant] {
            choose(
                &mut s,
                |a| matches!(a, Action::WaterbendTap { permanent, .. } if *permanent == creature),
            );
        }
        pay_rest(&mut s);
        resolve_top(&mut s);
        match &s.game().state.suspended_decision.as_ref().unwrap().decision {
            managym::flow::decision::Decision::ChooseConniver {
                player, candidates, ..
            } => {
                assert_eq!(*player, managym::state::game_object::PlayerId(0));
                assert_eq!(
                    candidates.as_slice(),
                    &[
                        s.game().permanent_object(ogre).unwrap(),
                        s.game().permanent_object(giant).unwrap()
                    ]
                );
            }
            other => panic!("expected ChooseConniver, got {other:?}"),
        }
        crate::support::play::choose_mode(&mut s, first);
        crate::support::play::resolve_everything(&mut s);
        for (index, id) in [ogre, giant].into_iter().enumerate() {
            assert_eq!(
                crate::support::inspect::counters(&s, id),
                if index == first { 1 } else { 0 }
            );
        }
    }
}

/// Convoke taps only as many creatures as the total cost needs: after four
/// creatures pay {2}{B}{B}, a fifth is not offered (CR 702.51a).
#[test]
fn lethal_scheme_convoke_cannot_tap_more_creatures_than_the_cost_needs() {
    use crate::support::{
        game::{clear_hand, five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, choose, pass_until},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::game_object::Target;

    let mut s = five_color_unfunded_setup(&[
        "Lethal Scheme",
        "Typhoid Rats",
        "Vampire Interloper",
        "Gray Ogre",
    ]);
    let mut crew = Vec::new();
    for _ in 0..4 {
        crew.push(s.force_permanent_on_battlefield(0, "Typhoid Rats"));
    }
    // A fifth black creature that could still pay if the cost allowed it.
    s.force_permanent_on_battlefield(0, "Vampire Interloper");
    let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_hand(&mut s, 0);
    let scheme = force_new_card_in_hand(&mut s, 0, "Lethal Scheme");
    cast_card(&mut s, scheme);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(victim)));
    for creature in &crew {
        // A creature able to pay either a colored or generic part asks which.
        if s.action_space().kind == ActionSpaceKind::Modal {
            s.step_action(0);
        }
        choose(
            &mut s,
            |a| matches!(a, Action::WaterbendTap { permanent, .. } if permanent == creature),
        );
    }
    if s.action_space().kind == ActionSpaceKind::Modal {
        s.step_action(0);
    }
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::WaterbendTap { .. })));
}

/// Caldaia Guardian: blitz (CR 702.152a), the dies trigger, and CR 707.10.
mod caldaia_guardian {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, Scenario},
        inspect::zone_of,
        play::{attack_with, cast_card, choose, resolve_everything, spend_colorless},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{
            game_object::{ObjectId, PlayerId},
            zone::ZoneType,
        },
    };

    const GUARDIAN: &str = "Caldaia Guardian";

    #[test]
    fn frog_copy_keeps_the_guardians_mana_value() {
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&[GUARDIAN, "Croaking Counterpart", "Lightning Bolt"]);
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        let guardian = s.force_permanent_on_battlefield(0, GUARDIAN);
        crate::support::play::cast(&mut s, "Croaking Counterpart");
        assert!(s.choose_target(Target::Permanent(guardian)));
        resolve_everything(&mut s);
        let frog = s
            .battlefield_permanents_named(0, GUARDIAN)
            .into_iter()
            .find(|&p| p != guardian)
            .unwrap();
        for (target, count) in [(frog, 4), (guardian, 6)] {
            let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
            cast_card(&mut s, bolt);
            assert!(s.choose_target(Target::Permanent(target)));
            resolve_everything(&mut s);
            assert_eq!(
                s.battlefield_permanents_named(0, "Citizen Token").len(),
                count
            );
        }
    }

    fn hand_size(s: &Scenario) -> usize {
        s.game()
            .state
            .zones
            .zone_objects(ZoneType::Hand, PlayerId(0))
            .len()
    }

    fn cast(s: &mut Scenario, blitz: bool) -> ObjectId {
        let card = force_new_card_in_hand(s, 0, GUARDIAN);
        s.advance_to_active_step(0, StepKind::Main);
        cast_card(s, card);
        assert_eq!(
            s.action_space().kind,
            ActionSpaceKind::PayOrNot,
            "blitz is offered"
        );
        choose(s, |a| {
            if blitz {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        spend_colorless(s);
        resolve_everything(s);
        card
    }

    /// A blitzed creature has haste, is sacrificed at the next end step,
    /// draws a card as it dies, and its own trigger makes two Citizens.
    #[test]
    fn blitzed_guardian_attacks_then_is_sacrificed_and_draws() {
        let mut s = five_color_setup(&[GUARDIAN]);
        let card = cast(&mut s, true);
        let guardian = s.battlefield_permanents_named(0, GUARDIAN)[0];
        let hand = hand_size(&s);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, guardian);
        resolve_everything(&mut s);
        s.advance_to_active_step(0, StepKind::End);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        assert_eq!(hand_size(&s), hand + 1);
        assert_eq!(s.battlefield_permanents_named(0, "Citizen Token").len(), 2);
    }

    /// Cast for its mana cost, the Guardian stays and draws nothing.
    #[test]
    fn unblitzed_guardian_stays_on_the_battlefield() {
        let mut s = five_color_setup(&[GUARDIAN]);
        cast(&mut s, false);
        let hand = hand_size(&s);
        s.advance_to_active_step(0, StepKind::End);
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, GUARDIAN).len(), 1);
        assert_eq!(hand_size(&s), hand);
    }

    /// CR 707.10 ruling: a Clone of a blitzed creature is not blitzed.
    #[test]
    fn a_clone_of_a_blitzed_guardian_is_not_blitzed() {
        let mut s = five_color_setup(&[GUARDIAN, "Clone"]);
        cast(&mut s, true);
        let guardian = s.battlefield_permanents_named(0, GUARDIAN)[0];
        let clone = force_new_card_in_hand(&mut s, 0, "Clone");
        cast_card(&mut s, clone);
        spend_colorless(&mut s);
        crate::support::play::resolve_top(&mut s);
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(guardian)));
        resolve_everything(&mut s);
        s.advance_to_active_step(0, StepKind::End);
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, GUARDIAN).len(), 1);
    }

    /// CR 707.10: a copy of a blitzed creature spell was cast for the same
    /// alternative cost, so the copy is hasty, sacrificed at the end step,
    /// and draws when it dies.
    #[test]
    fn a_copied_blitz_spell_makes_a_blitzed_copy() {
        use crate::support::play::{copy_creature_spell, resolve_top};
        let mut s = five_color_setup(&[GUARDIAN, "Choreographed Sparks"]);
        let card = force_new_card_in_hand(&mut s, 0, GUARDIAN);
        s.advance_to_active_step(0, StepKind::Main);
        cast_card(&mut s, card);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        spend_colorless(&mut s);
        copy_creature_spell(&mut s, card);
        resolve_top(&mut s);
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, GUARDIAN).len(), 2);
        let hand = hand_size(&s);
        s.advance_to_active_step(0, StepKind::End);
        resolve_everything(&mut s);
        assert!(s.battlefield_permanents_named(0, GUARDIAN).is_empty());
        assert_eq!(hand_size(&s), hand + 2);
    }

    /// Blitz does not require an attack: declining still sacrifices it.
    #[test]
    fn blitz_does_not_force_an_attack() {
        let mut s = five_color_setup(&[GUARDIAN]);
        let card = cast(&mut s, true);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        s.decline_attack();
        s.advance_to_active_step(0, StepKind::End);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }

    /// The draw triggers when it dies for any reason, not just the sacrifice.
    #[test]
    fn blitzed_guardian_draws_when_burned() {
        let mut s = five_color_setup(&[GUARDIAN, "Lightning Bolt"]);
        cast(&mut s, true);
        let guardian = s.battlefield_permanents_named(0, GUARDIAN)[0];
        let hand = hand_size(&s);
        crate::support::play::bolt(&mut s, guardian);
        resolve_everything(&mut s);
        assert!(s.battlefield_permanents_named(0, GUARDIAN).is_empty());
        assert_eq!(hand_size(&s), hand + 1);
    }

    /// A blitzed creature that left and returned before the end-step
    /// sacrifice resolves is a new object and stays.
    #[test]
    fn guardian_that_left_before_the_sacrifice_stays_where_it_is() {
        let mut s = five_color_setup(&[GUARDIAN, "Unsummon"]);
        cast(&mut s, true);
        s.advance_to_active_step(0, StepKind::End);
        let guardian = s.battlefield_permanents_named(0, GUARDIAN)[0];
        s.set_player_mana_pool(0, "U");
        crate::support::play::flicker_permanent(&mut s, guardian);
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, GUARDIAN).len(), 1);
    }

    /// Paying the blitz cost is still casting: the spell can be countered.
    #[test]
    fn blitz_spell_can_be_countered() {
        let mut s = five_color_setup(&[GUARDIAN, "Counterspell"]);
        let card = force_new_card_in_hand(&mut s, 0, GUARDIAN);
        s.advance_to_active_step(0, StepKind::Main);
        cast_card(&mut s, card);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        spend_colorless(&mut s);
        let spell = crate::support::inspect::top_spell(&s).object;
        let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
        s.set_player_mana_pool(1, "UU");
        s.pass_priority();
        cast_card(&mut s, counter);
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(managym::state::game_object::Target::StackSpell(spell)));
        }
        crate::support::play::pay_rest(&mut s);
        resolve_everything(&mut s);
        assert!(s.battlefield_permanents_named(0, GUARDIAN).is_empty());
    }
}
