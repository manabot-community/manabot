//! Tests for cards first printed in Scars of Mirrodin.
use crate::support::{
    game::{five_color_setup, force_new_card_in_hand},
    play::{cast, cast_card, choose_mode, settle},
};
use managym::flow::turn::StepKind;

#[test]
fn exsanguinate_gains_the_life_actually_lost() {
    for (life, protected, x, lost) in [
        (20, false, 3, 3),
        (20, true, 3, 0),
        (20, false, 0, 0),
        (2, false, 3, 3),
    ] {
        let mut s = five_color_setup(&["Exsanguinate", "Teferi's Protection"]);
        s.game_mut().state.players[0].life = life;
        if protected {
            cast(&mut s, "Teferi's Protection");
            settle(&mut s);
        }
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(1, "3BB");
        let spell = force_new_card_in_hand(&mut s, 1, "Exsanguinate");
        cast_card(&mut s, spell);
        choose_mode(&mut s, x);
        settle(&mut s);
        s.assert_life(0, life - lost);
        s.assert_life(1, 20 + lost);
    }
}

#[test]
fn steel_hellkite_spends_its_own_activation_and_destroys_exact_mana_value() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{activate, attack_with, pass_until},
    };
    use managym::{
        agent::{action::ActionSpaceKind, observation::Observation},
        state::game_object::PlayerId,
    };
    let mut s = five_color_setup(&["Steel Hellkite", "Hill Giant"]);
    let hit = s.force_permanent_on_battlefield(0, "Steel Hellkite");
    let other = s.force_permanent_on_battlefield(0, "Steel Hellkite");
    assert_ne!(hit, other);
    clear_summoning_sickness(&mut s, hit);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, hit);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(1, 15);
    let land = s.force_permanent_on_battlefield(1, "Forest");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let own = s
        .game_mut()
        .create_token("token.food", PlayerId(0))
        .unwrap();
    let target = s
        .game_mut()
        .create_token("token.food", PlayerId(1))
        .unwrap();
    s.set_player_mana_pool(0, "2");
    let saved = s.game().clone();
    for source in [other, hit] {
        *s.game_mut() = saved.clone();
        activate(&mut s, source, 1);
        choose_mode(&mut s, 0);
        let view = Observation::for_player(s.game(), PlayerId(0));
        for (id, used) in [
            (source, true),
            (if source == hit { other } else { hit }, false),
        ] {
            let object = s.game().state.permanents[id].as_ref().unwrap();
            let row = view
                .agent_permanents
                .iter()
                .find(|row| row.id == object.id.0 as i32)
                .unwrap();
            assert_eq!(row.used_abilities.contains(&1), used);
        }
        settle(&mut s);
        assert_eq!(s.game().state.permanents[target].is_none(), source == hit);
        for kept in [own, land, giant] {
            assert!(s.game().state.permanents[kept].is_some());
        }
    }
    *s.game_mut() = saved.clone();
    s.set_player_mana_pool(0, "4");
    activate(&mut s, hit, 1);
    choose_mode(&mut s, 4);
    settle(&mut s);
    assert!(s.game().state.permanents[giant].is_none());
    assert!(s.game().state.permanents[target].is_some());

    *s.game_mut() = saved;
    activate(&mut s, hit, 1);
    choose_mode(&mut s, 0);
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Main);
    let view = Observation::for_player(s.game(), PlayerId(0));
    assert!(view
        .agent_permanents
        .iter()
        .all(|p| p.used_abilities.is_empty() && p.combat_damage_to_players.is_empty()));
    s.pass_priority();
    s.set_player_mana_pool(0, "1");
    activate(&mut s, hit, 1);
    choose_mode(&mut s, 0);
    let fresh = s
        .game_mut()
        .create_token("token.food", PlayerId(1))
        .unwrap();
    settle(&mut s);
    assert!(s.game().state.permanents[fresh].is_some());
}

#[test]
fn steel_hellkite_offers_only_payable_x_values() {
    use crate::support::{game::five_color_unfunded_setup, play::activate};
    use managym::agent::action::Action;

    for with_mountain in [false, true] {
        let mut s = five_color_unfunded_setup(&["Steel Hellkite"]);
        let source = s.force_permanent_on_battlefield(0, "Steel Hellkite");
        let mountain = with_mountain.then(|| s.force_permanent_on_battlefield(0, "Mountain"));
        activate(&mut s, source, 1);
        let offered: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .map(|action| match action {
                Action::ChooseMode { mode, .. } => *mode,
                _ => panic!("expected an X announcement"),
            })
            .collect();
        assert_eq!(offered, if with_mountain { vec![0, 1] } else { vec![0] });
        let decision = s.game().clone();
        for x in offered {
            *s.game_mut() = decision.clone();
            choose_mode(&mut s, x);
            settle(&mut s);
            let hellkite = s.game().state.permanents[source].as_ref().unwrap();
            assert!(!hellkite.tapped);
            if let Some(land) = mountain {
                assert_eq!(
                    s.game().state.permanents[land].as_ref().unwrap().tapped,
                    x == 1
                );
            }
        }
    }
}

/// Painful Quandary's trigger is the casting opponent's choice: discard a
/// card or lose 5 life, restored from one pending choice. With an empty hand
/// only the life loss remains.
#[test]
fn painful_quandary_makes_the_caster_discard_or_lose_five_life() {
    use crate::support::{
        game::move_card,
        inspect::{hand, now, zone_of},
        play::select_card,
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            game_object::{PlayerId, Target},
            player::ManaPayment,
            zone::ZoneType,
        },
    };
    let mut s = five_color_setup(&["Painful Quandary", "Lightning Bolt", "Gray Ogre"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(0, "Painful Quandary");
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "RRR");
    s.game_mut().scenario_clear_hand(PlayerId(1));
    let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    while s.action_space().kind == ActionSpaceKind::Priority {
        s.pass_priority();
    }
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert_eq!(s.life(0), 20, "Bolt has not resolved");
    assert_eq!(s.game().state.stack_objects.len(), 2);
    assert_eq!(
        s.game().state.stack_objects[0].as_target(),
        Target::StackSpell(now(&s, bolt))
    );
    let choice = s.game().clone();
    select_card(&mut s, ogre);
    settle(&mut s);
    s.assert_life(1, 20);
    assert!(hand(&s, 1).is_empty());
    assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Graveyard));
    *s.game_mut() = choice;
    settle(&mut s);
    s.assert_life(1, 15);
    assert_eq!(hand(&s, 1), vec![ogre]);
    // Empty-handed, the caster just loses 5 life.
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.set_player_mana_pool(1, "R");
    move_card(&mut s, ogre, ZoneType::Graveyard);
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    s.assert_life(1, 10);
}

/// A trigger reading "that spell's mana value" after its spell is countered
/// reads the spell as it last existed on the stack (CR 608.2h), its
/// announced X included: X = 3 Exsanguinate has mana value 5. Both seats see
/// the departed spell on the pending trigger.
#[test]
fn a_countered_x_spell_keeps_its_stack_mana_value_for_its_cast_trigger() {
    use crate::support::game::inject_ability;
    use crate::support::inspect::{card_of, stack_spell_card};
    use managym::{
        agent::observation::Observation,
        state::{
            ability::{
                Ability, Actor, Aggregate, CompareOp, Condition, Effect, EffectValue,
                ObjectProperty, ObjectSelector, PlayerSelector, TriggerCondition,
            },
            game_object::{PlayerId, Target},
            player::ManaPayment,
            predicate::CardPredicate,
        },
    };
    let mut s = five_color_setup(&["Exsanguinate", "Counterspell", "Gray Ogre"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let watcher = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let watcher = card_of(&s, watcher);
    let mana_value = EffectValue::Property {
        of: Box::new(ObjectSelector::Triggering),
        property: ObjectProperty::ManaValue,
        aggregate: Aggregate::Sum,
    };
    inject_ability(
        &mut s,
        watcher,
        Ability::Triggered {
            condition: TriggerCondition::casts(Actor::Opponent, CardPredicate::default()),
            intervening_if: Some(Condition::compare(mana_value.clone(), CompareOp::Eq, 5)),
            program: vec![Effect::LoseLife {
                player: PlayerSelector::TriggeringPlayer,
                amount: mana_value,
            }]
            .into(),
        },
    );
    let spell = force_new_card_in_hand(&mut s, 0, "Exsanguinate");
    cast_card(&mut s, spell);
    choose_mode(&mut s, 3);
    let spell = stack_spell_card(&s, "Exsanguinate");
    assert_eq!(s.game().state.stack_objects.len(), 2);
    s.pass_priority();
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(spell)));
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.game().state.stack_objects.len(), 1, "the trigger waits");
    let projected = [PlayerId(0), PlayerId(1)].map(|viewer| {
        Observation::for_player(s.game(), viewer)
            .continuation
            .into_iter()
            .find(|frame| frame.kind == 3)
            .expect("the cast trigger")
            .effect_execution
    });
    assert!(!projected[0].is_empty());
    assert_eq!(projected[0], projected[1], "public last known spell");
    let text = s
        .game()
        .decision_context(PlayerId(0))
        .unwrap()
        .pending
        .join(" ");
    assert!(
        text.contains("Last known spell Exsanguinate: mana value 5"),
        "{text}"
    );
    settle(&mut s);
    s.assert_life(0, 15);
    s.assert_life(1, 20);
}

#[test]
fn genesis_wave_simultaneous_entry_and_graveyard_rest() {
    use crate::support::game::{five_color_setup, move_to_hand, pin_top};
    use crate::support::inspect::{offered_cards, zone_of};
    use crate::support::play::{
        cast_card, choose, choose_mode, pass_until, select_card, settle, spend_colorless,
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::zone::ZoneType;

    // Top 5 for X = 5:
    // - Impact Tremors (MV 2 enchantment; triggers whenever a creature you control enters!)
    // - Gray Ogre (MV 3 creature; enters simultaneously so Impact Tremors sees it!)
    // - Hill Giant (MV 4 creature; eligible, left unselected -> graveyard)
    // - Lightning Bolt (Instant -> ineligible -> graveyard)
    // - Steel Hellkite (MV 6 permanent -> MV > X -> ineligible -> graveyard)
    let mut s = five_color_setup(&[
        "Genesis Wave",
        "Impact Tremors",
        "Gray Ogre",
        "Hill Giant",
        "Lightning Bolt",
        "Steel Hellkite",
    ]);
    s.set_player_mana_pool(0, "5GGG");
    let top = pin_top(
        &mut s,
        &[
            "Impact Tremors",
            "Gray Ogre",
            "Hill Giant",
            "Lightning Bolt",
            "Steel Hellkite",
        ],
    );
    let wave = move_to_hand(&mut s, "Genesis Wave");
    cast_card(&mut s, wave);
    // Choose X = 5.
    choose_mode(&mut s, 5);
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);

    let names: Vec<_> = offered_cards(&s)
        .into_iter()
        .map(|id| s.game().state[id].name.clone())
        .collect();
    assert_eq!(names.len(), 3);
    assert!(names.iter().any(|n| n == "Impact Tremors"));
    assert!(names.iter().any(|n| n == "Gray Ogre"));
    assert!(names.iter().any(|n| n == "Hill Giant"));
    assert!(!names.iter().any(|n| n == "Lightning Bolt"));
    assert!(!names.iter().any(|n| n == "Steel Hellkite"));

    // Select Impact Tremors and Gray Ogre; decline further picks (leaving Hill Giant unselected).
    select_card(&mut s, top[0]);
    select_card(&mut s, top[1]);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);

    assert_eq!(s.battlefield_permanents_named(0, "Impact Tremors").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    // Simultaneous entry: Impact Tremors saw Gray Ogre enter (1 damage -> opponent at 19).
    s.assert_life(1, 19);
    // Unselected eligible + ineligible cards all went to graveyard.
    assert_eq!(zone_of(&s, top[2]), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, top[3]), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, top[4]), Some(ZoneType::Graveyard));
}

#[test]
fn cr_111_12_mimic_vat_needs_an_imprint_to_create_a_token() {
    use crate::support::{
        game::move_card,
        inspect::{card_of, zone_of},
        play::{activate, resolve_top, select_card, spend_colorless},
    };
    use managym::state::{card::Keyword, zone::ZoneType};

    let mut s = five_color_setup(&["Mimic Vat", "Bear Cub", "Gray Ogre"]);
    let vat = s.force_permanent_on_battlefield(0, "Mimic Vat");
    let mut empty = s.clone();
    activate(&mut empty, vat, 0);
    spend_colorless(&mut empty);
    settle(&mut empty);
    assert_eq!(empty.zone_size(0, ZoneType::Battlefield), 1);
    assert!(empty.game().state.delayed_triggers.is_empty());

    let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
    let cub_card = card_of(&s, cub);
    move_card(&mut s, cub_card, ZoneType::Graveyard);
    s.pass_priority();
    s.advance_until(
        |s| s.action_space().kind == managym::agent::action::ActionSpaceKind::Modal,
        "expected Mimic Vat's imprint choice".into(),
    );
    choose_mode(&mut s, 0);
    assert_eq!(zone_of(&s, cub_card), Some(ZoneType::Exile));
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    move_card(&mut s, ogre_card, ZoneType::Graveyard);
    s.pass_priority();
    s.advance_until(
        |s| s.action_space().kind == managym::agent::action::ActionSpaceKind::Modal,
        "expected Mimic Vat's imprint choice".into(),
    );
    let mut decline = s.clone();
    choose_mode(&mut decline, 1);
    assert_eq!(zone_of(&decline, cub_card), Some(ZoneType::Exile));
    assert_eq!(zone_of(&decline, ogre_card), Some(ZoneType::Graveyard));
    choose_mode(&mut s, 0);
    assert_eq!(zone_of(&s, cub_card), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
    activate(&mut s, vat, 0);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, ogre_card);
    settle(&mut s);
    let copy = s.battlefield_permanents_named(0, "Gray Ogre")[0];
    assert!(s.game().characteristics(copy).keywords.has(Keyword::Haste));
    s.advance_to_step(StepKind::End);
    resolve_top(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
}

#[test]
fn cr_707_9d_quicksilver_gargantuan_does_not_copy_the_goyf_cda() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::permanent_of,
        play::{cast, resolve_top, settle, spend_colorless},
    };
    use managym::state::{card::StaticAbility, game_object::Target};

    let mut s = five_color_setup(&[
        "Tarmogoyf",
        "Quicksilver Gargantuan",
        "Gray Ogre",
        "Lightning Bolt",
    ]);
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let goyf = s.force_permanent_on_battlefield(0, "Tarmogoyf");
    let gargantuan = cast(&mut s, "Quicksilver Gargantuan");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(goyf)));
    settle(&mut s);
    let copy = permanent_of(&s, gargantuan).unwrap();
    let copied = s.game().characteristics(copy);
    assert_eq!(copied.name, "Tarmogoyf");
    assert!(copied.static_abilities.iter().all(|ability| {
        !matches!(ability, StaticAbility::Continuous(effect) if effect.characteristic_defining)
    }));
    assert_eq!(copied.pt(), (7, 7));
    plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    assert_eq!(s.game().characteristics(goyf).pt(), (2, 3));
    assert_eq!(s.game().characteristics(copy).pt(), (7, 7));
}

#[test]
fn cr_713_8c_mimic_vat_makes_one_choice_for_both_meld_cards() {
    use crate::support::{
        cards::meld_chittering_host,
        game::five_color_setup,
        inspect::zone_of,
        play::{activate, cast, choose_mode, pass_until, select_card, spend_colorless},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::{decision::Decision, turn::StepKind},
        state::zone::ZoneType,
    };

    let mut s = five_color_setup(&[
        "Graf Rats",
        "Midnight Scavengers",
        "Mimic Vat",
        "Day of Judgment",
    ]);
    let (_, cards) = meld_chittering_host(&mut s, 0);
    s.force_permanent_on_battlefield(0, "Mimic Vat");
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.set_player_mana_pool(0, "2WW");
    cast(&mut s, "Day of Judgment");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::Modal);
    // Order the two physical cards in the graveyard before resolving the one imprint trigger.
    assert!(matches!(
        &s.game().state.suspended_decision.as_ref().unwrap().decision,
        Decision::OrderMeldedCards { .. }
    ));
    choose_mode(&mut s, 0);
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert!(matches!(
        &s.game().state.suspended_decision.as_ref().unwrap().decision,
        Decision::ChooseOption { .. }
    ));
    for (mode, zone) in [(0, ZoneType::Exile), (1, ZoneType::Graveyard)] {
        let mut branch = s.clone();
        choose_mode(&mut branch, mode);
        assert_eq!(branch.action_space().kind, ActionSpaceKind::Priority);
        for card in cards {
            assert_eq!(zone_of(&branch, card), Some(zone));
        }
        if mode == 0 {
            let vat = branch.battlefield_permanents_named(0, "Mimic Vat")[0];
            branch.set_player_mana_pool(0, "3");
            activate(&mut branch, vat, 0);
            spend_colorless(&mut branch);
            pass_until(&mut branch, ActionSpaceKind::LookAndSelect);
            for (card, name, other) in [
                (cards[0], "Graf Rats", "Midnight Scavengers"),
                (cards[1], "Midnight Scavengers", "Graf Rats"),
            ] {
                let mut line = branch.clone();
                select_card(&mut line, card);
                settle(&mut line);
                assert_eq!(line.battlefield_permanents_named(0, name).len(), 1);
                assert!(line.battlefield_permanents_named(0, other).is_empty());
                assert!(cards
                    .iter()
                    .all(|&card| zone_of(&line, card) == Some(ZoneType::Exile)));
            }
        }
    }
}

#[test]
fn mimic_vat_checks_the_imprint_on_resolution_and_exiles_the_next_end_step() {
    use crate::support::{
        game::{move_card, until_end_of_turn},
        inspect::{card_of, keywords, zone_of},
        play::{
            activate, counter_stacked_ability, pass_until, resolve_top, select_card,
            spend_colorless,
        },
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            card::{CardType, Keyword},
            effect::{EffectDuration, Modification},
            game_object::PlayerId,
            zone::ZoneType,
        },
    };

    let mut s = five_color_setup(&["Mimic Vat", "Gray Ogre", "Prophetic Prism"]);
    let vat = s.force_permanent_on_battlefield(0, "Mimic Vat");
    let vat_card = card_of(&s, vat);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre = card_of(&s, ogre);
    move_card(&mut s, ogre, ZoneType::Graveyard);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    s.advance_to_active_step(0, StepKind::End);
    s.set_player_mana_pool(0, "3");
    activate(&mut s, vat, 0);
    spend_colorless(&mut s);

    let prism = s.force_permanent_on_battlefield(1, "Prophetic Prism");
    let prism_card = card_of(&s, prism);
    until_end_of_turn(
        &mut s,
        prism,
        Modification::AddTypes(vec![CardType::Creature]),
    );
    until_end_of_turn(&mut s, prism, Modification::pump(2, 2));
    assert!(s.game().characteristics(prism).types.is_creature());
    move_card(&mut s, prism_card, ZoneType::Graveyard);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, prism_card), Some(ZoneType::Exile));

    let hand = s.zone_size(0, ZoneType::Hand);
    resolve_top(&mut s);
    select_card(&mut s, prism_card);
    settle(&mut s);
    let [token] = s.battlefield_permanents_named(0, "Prophetic Prism")[..] else {
        panic!("expected one Prism token");
    };
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert!(!s.game().characteristics(token).types.is_creature());
    assert!(keywords(&s, token).has(Keyword::Haste));
    move_card(&mut s, vat_card, ZoneType::Graveyard);
    move_card(&mut s, prism_card, ZoneType::Graveyard);
    let affected = s.game().affected_permanent(token).unwrap();
    s.game_mut().apply_continuous(
        None,
        PlayerId(1),
        [affected],
        Modification::Control,
        EffectDuration::Indefinite,
    );
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(
        s.battlefield_permanents_named(1, "Prophetic Prism"),
        [token]
    );
    s.advance_to_active_step(1, StepKind::End);
    let mut countered = s.clone();
    counter_stacked_ability(&mut countered);
    countered.advance_to_active_step(0, StepKind::End);
    settle(&mut countered);
    assert_eq!(
        countered.battlefield_permanents_named(1, "Prophetic Prism"),
        [token]
    );
    assert!(keywords(&countered, token).has(Keyword::Haste));
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(1, "Prophetic Prism")
        .is_empty());
}

#[test]
fn mimic_vat_imprints_a_manifested_instant_but_cannot_create_its_token() {
    use crate::support::{
        game::{move_card, move_to_hand},
        inspect::zone_of,
        play::{activate, pass_until, resolve_top, select_card, spend_colorless},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::PlayerId, zone::ZoneType},
    };

    let mut s = five_color_setup(&["Mimic Vat", "Lightning Bolt"]);
    let vat = s.force_permanent_on_battlefield(0, "Mimic Vat");
    let bolt = move_to_hand(&mut s, "Lightning Bolt");
    let manifest = s.game_mut().manifest(bolt, PlayerId(0));
    move_card(&mut s, manifest, ZoneType::Graveyard);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
    let permanents = s.zone_size(0, ZoneType::Battlefield);
    activate(&mut s, vat, 0);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, bolt);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Battlefield), permanents);
    assert!(s.game().state.delayed_triggers.is_empty());
}

#[test]
fn mimic_vat_orders_simultaneous_deaths_and_can_keep_its_imprint() {
    use crate::support::{
        game::move_card,
        inspect::{card_of, zone_of},
        play::{pass_until, resolve_top, spend_colorless},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    let mut s = five_color_setup(&[
        "Mimic Vat",
        "Gray Ogre",
        "Hill Giant",
        "Bear Cub",
        "Day of Judgment",
    ]);
    s.force_permanent_on_battlefield(0, "Mimic Vat");
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    let cub = card_of(&s, cub);
    move_card(&mut s, cub, ZoneType::Graveyard);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let cards = [card_of(&s, ogre), card_of(&s, giant)];
    cast(&mut s, "Day of Judgment");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
    assert_eq!(s.action_space().actions.len(), 2);
    let mut first_imprinted = Vec::new();
    for order in [0, 1] {
        let mut line = s.clone();
        line.step_action(order);
        pass_until(&mut line, ActionSpaceKind::Modal);
        let mut decline = line.clone();
        choose_mode(&mut decline, 1);
        assert_eq!(zone_of(&decline, cub), Some(ZoneType::Exile));
        choose_mode(&mut line, 0);
        assert_eq!(zone_of(&line, cub), Some(ZoneType::Graveyard));
        let (first, last) = if zone_of(&line, cards[0]) == Some(ZoneType::Exile) {
            (cards[0], cards[1])
        } else {
            (cards[1], cards[0])
        };
        first_imprinted.push(first);

        let mut moved = line.clone();
        move_card(&mut moved, last, ZoneType::Exile);
        resolve_top(&mut moved);
        assert_eq!(moved.action_space().kind, ActionSpaceKind::Priority);
        assert_eq!(zone_of(&moved, first), Some(ZoneType::Exile));

        pass_until(&mut line, ActionSpaceKind::Modal);
        choose_mode(&mut line, 0);
        assert_eq!(zone_of(&line, first), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&line, last), Some(ZoneType::Exile));
    }
    assert_ne!(first_imprinted[0], first_imprinted[1]);
}

#[test]
fn mimic_vat_token_reruns_entry_and_does_not_copy_x() {
    use crate::support::{
        game::move_card,
        inspect::{card_of, counters, observed, permanent_of, top_spell},
        play::{
            activate, choose_entry_value, pass_until, resolve_top, select_card, spend_colorless,
        },
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    for (donor, original_counters, token_counters) in [
        ("Wildwood Scourge", 4, 0),
        ("Adaptive Automaton", 0, 0),
        ("Mossborn Hydra", 1, 1),
        ("Wall of Omens", 0, 0),
    ] {
        let mut s = five_color_setup(&["Mimic Vat", "Anthem of Champions", donor]);
        let vat = s.force_permanent_on_battlefield(0, "Mimic Vat");
        s.force_permanent_on_battlefield(0, "Anthem of Champions");
        let donor_card = cast(&mut s, donor);
        if donor == "Wildwood Scourge" {
            choose_mode(&mut s, 4);
            assert_eq!(top_spell(&s).x, 4);
        }
        spend_colorless(&mut s);
        resolve_top(&mut s);
        if donor == "Adaptive Automaton" {
            choose_entry_value(&mut s, "Elf");
        }
        settle(&mut s);
        let original = permanent_of(&s, donor_card).unwrap();
        assert_eq!(counters(&s, original), original_counters);
        move_card(&mut s, donor_card, ZoneType::Graveyard);
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 0);
        let hand = s.zone_size(0, ZoneType::Hand);
        activate(&mut s, vat, 0);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        select_card(&mut s, donor_card);
        if donor == "Adaptive Automaton" {
            choose_entry_value(&mut s, "Goblin");
        }
        settle(&mut s);
        let [copy] = s.battlefield_permanents_named(0, donor)[..] else {
            panic!("expected one imprinted token");
        };
        assert_ne!(card_of(&s, copy).slot(), donor_card.slot());
        assert_eq!(counters(&s, copy), token_counters);
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            hand + usize::from(donor == "Wall of Omens")
        );
        if donor == "Wildwood Scourge" {
            assert_eq!(observed(&s, copy).mana_value(), 1);
        } else if donor == "Adaptive Automaton" {
            assert!(s.game().characteristics(copy).has_subtype("Goblin"));
            assert!(!s.game().characteristics(copy).has_subtype("Elf"));
        }
    }
}

/// A Clone imprinted on Mimic Vat makes a token that chooses what to copy as
/// it enters; a card that left the graveyard before the trigger resolves
/// cannot be imprinted.
#[test]
fn mimic_vat_clone_token_copies_anew_and_a_moved_card_is_not_imprinted() {
    use crate::support::{
        game::move_card,
        inspect::{card_of, permanent_of, zone_of},
        play::{activate, bolt, cast_clone_as, resolve_top, select_card, spend_colorless},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&[
        "Mimic Vat",
        "Clone",
        "Hill Giant",
        "Gray Ogre",
        "Lightning Bolt",
    ]);
    let vat = s.force_permanent_on_battlefield(0, "Mimic Vat");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");

    let mut moved = s.clone();
    let ogre_card = card_of(&moved, ogre);
    bolt(&mut moved, ogre);
    assert_eq!(zone_of(&moved, ogre_card), Some(ZoneType::Graveyard));
    assert!(
        !moved.game().state.stack_objects.is_empty()
            || !moved.game().state.pending_triggers.is_empty()
    );
    move_card(&mut moved, ogre_card, ZoneType::Exile);
    settle(&mut moved);
    let permanents = moved.zone_size(0, ZoneType::Battlefield);
    activate(&mut moved, vat, 0);
    spend_colorless(&mut moved);
    settle(&mut moved);
    assert_eq!(moved.zone_size(0, ZoneType::Battlefield), permanents);

    let clone_card = cast_clone_as(&mut s, giant);
    let clone = permanent_of(&s, clone_card).unwrap();
    bolt(&mut s, clone);
    s.pass_priority();
    s.advance_until(
        |s| s.action_space().kind == managym::agent::action::ActionSpaceKind::Modal,
        "expected Mimic Vat's imprint choice".into(),
    );
    choose_mode(&mut s, 0);
    assert_eq!(zone_of(&s, clone_card), Some(ZoneType::Exile));
    activate(&mut s, vat, 0);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, clone_card);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    let token = s.battlefield_permanents_named(0, "Gray Ogre");
    assert_eq!(token.len(), 1);
    assert_eq!(zone_of(&s, clone_card), Some(ZoneType::Exile));
}

/// Arc Trail deals 2 damage to one target and 1 to a different one; the same
/// target cannot be chosen twice.
#[test]
fn arc_trail_splits_two_and_one_damage_between_different_targets() {
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_setup(&["Arc Trail", "Hill Giant", "Gray Ogre"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast(&mut s, "Arc Trail");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(!s.choose_target(Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(s.life(1), 18);
    assert_eq!(s.game().state.permanents[giant].as_ref().unwrap().damage, 1);
}

#[test]
fn genesis_wave_counts_only_the_fixed_symbols_in_a_library_cards_x_cost() {
    use crate::support::{
        game::{move_to_hand, pin_top},
        inspect::{offered_cards, zone_of},
        play::{pass_until, select_card, spend_colorless},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    let mut s = five_color_setup(&["Genesis Wave", "Gray Ogre", "Altered Ego"]);
    s.set_player_mana_pool(0, "4GGG");
    let ego = pin_top(&mut s, &["Altered Ego", "Gray Ogre", "Forest", "Forest"])[0];
    let wave = move_to_hand(&mut s, "Genesis Wave");
    cast_card(&mut s, wave);
    choose_mode(&mut s, 4);
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    assert!(
        offered_cards(&s).contains(&ego),
        "library mana value is four, not four plus Wave's X"
    );
    select_card(&mut s, ego);
    settle(&mut s);
    assert_eq!(
        zone_of(&s, ego),
        Some(ZoneType::Graveyard),
        "put onto the battlefield as a 0/0, not cast for X"
    );
}

#[test]
fn steel_hellkite_uses_copiable_mana_cost_not_x_or_the_price_paid() {
    use crate::support::{
        game::{clear_summoning_sickness, force_new_card_in_hand, response_priority_setup},
        inspect::{permanent_of, zone_of},
        play::{activate, attack_with, choose, pass_until},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::zone::ZoneType,
    };

    let mut s = response_priority_setup(&[
        "Steel Hellkite",
        "Gnarlid Colony",
        "Wildwood Scourge",
        "Clone",
    ]);
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "8GGU");
    let colony = force_new_card_in_hand(&mut s, 1, "Gnarlid Colony");
    cast_card(&mut s, colony);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    s.set_player_mana_pool(1, "3G");
    let hydra = force_new_card_in_hand(&mut s, 1, "Wildwood Scourge");
    cast_card(&mut s, hydra);
    choose_mode(&mut s, 3);
    settle(&mut s);
    let colony_permanent = permanent_of(&s, colony).unwrap();
    s.set_player_mana_pool(1, "3U");
    let clone = force_new_card_in_hand(&mut s, 1, "Clone");
    cast_card(&mut s, clone);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(
        s.choose_target(managym::state::game_object::Target::Permanent(
            colony_permanent
        ))
    );
    settle(&mut s);

    let hit = s.force_permanent_on_battlefield(0, "Steel Hellkite");
    clear_summoning_sickness(&mut s, hit);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, hit);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(1, 15);

    for (x, destroyed) in [
        (1, [false, true, false]),
        (2, [true, false, true]),
        (4, [false, false, false]),
    ] {
        let mut branch = s.clone();
        branch.set_player_mana_pool(0, "4");
        activate(&mut branch, hit, 1);
        choose_mode(&mut branch, x);
        settle(&mut branch);
        for (object, died) in [colony, hydra, clone].into_iter().zip(destroyed) {
            assert_eq!(
                zone_of(&branch, object),
                Some(if died {
                    ZoneType::Graveyard
                } else {
                    ZoneType::Battlefield
                })
            );
        }
    }
}

#[test]
fn genesis_wave_reveals_its_short_library_and_can_put_a_land_onto_the_battlefield() {
    use crate::support::{
        game::{move_card, pin_top},
        inspect::{library, offered_cards, zone_of},
        play::{pass_until, select_card, spend_colorless},
    };
    use managym::{agent::action::ActionSpaceKind, flow::event::GameEvent, state::zone::ZoneType};

    let names = [
        "Genesis Wave",
        "Sol Ring",
        "Ajani, Caller of the Pride",
        "Forest",
        "Gray Ogre",
        "Impact Tremors",
        "Lightning Bolt",
    ];
    let mut s = five_color_setup(&names);
    let top = pin_top(&mut s, &names[1..]);
    let wave = force_new_card_in_hand(&mut s, 0, "Genesis Wave");
    for card in library(&s, 0)
        .into_iter()
        .filter(|card| !top.contains(card))
    {
        move_card(&mut s, card, ZoneType::Exile);
    }
    let expected_reveals: Vec<_> = top
        .iter()
        .map(|card| s.game().state[*card].definition_id)
        .collect();
    let event_cursor = s.game().state.events.len();
    s.set_player_mana_pool(0, "7GGG");
    cast_card(&mut s, wave);
    choose_mode(&mut s, 7);
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let revealed: Vec<_> = s
        .game()
        .state
        .events
        .iter()
        .skip(event_cursor)
        .filter_map(|event| match event {
            GameEvent::CardRevealed { definition, .. } => Some(*definition),
            _ => None,
        })
        .collect();
    assert_eq!(revealed, expected_reveals);
    let (&instant, permanents) = top.split_last().unwrap();
    assert_eq!(offered_cards(&s).len(), permanents.len());
    for &card in permanents {
        assert!(offered_cards(&s).contains(&card));
        select_card(&mut s, card);
    }
    settle(&mut s);
    for &card in permanents {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
    }
    assert_eq!(zone_of(&s, instant), Some(ZoneType::Graveyard));
    assert!(!s.game().is_game_over());
}

/// Galvanic Blast reads metalcraft on resolution: 2 damage below three
/// artifacts, 4 at three, to any target.
#[test]
fn galvanic_blast_deals_four_only_with_three_artifacts() {
    use crate::support::play::target_opponent;
    for (artifacts, damage) in [(0, 2), (2, 2), (3, 4)] {
        let mut s = five_color_setup(&["Galvanic Blast", "Sol Ring"]);
        for _ in 0..artifacts {
            s.force_permanent_on_battlefield(0, "Sol Ring");
        }
        s.set_player_mana_pool(0, "R");
        let spell = force_new_card_in_hand(&mut s, 0, "Galvanic Blast");
        cast_card(&mut s, spell);
        target_opponent(&mut s);
        settle(&mut s);
        s.assert_life(1, 20 - damage);
    }
}

#[test]
fn skithiryx_paid_haste_enables_a_first_turn_infect_attack() {
    use crate::support::{
        game::combat_priority_setup,
        inspect::permanent_of,
        play::{activate_first, attack_with, cast, pass_until, settle},
    };
    use managym::state::permanent::CounterKind;
    let mut s = combat_priority_setup(&["Skithiryx, the Blight Dragon"]);
    s.set_player_mana_pool(0, "3BB");
    let spell = cast(&mut s, "Skithiryx, the Blight Dragon");
    settle(&mut s);
    let skithiryx = permanent_of(&s, spell).unwrap();
    s.set_player_mana_pool(0, "B");
    activate_first(&mut s, skithiryx);
    settle(&mut s);
    pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::DeclareAttacker,
    );
    attack_with(&mut s, skithiryx);
    let mut lethal = s.clone();
    lethal.game_mut().state.players[1]
        .counters
        .change(CounterKind::Poison, 6);
    lethal.advance_to_active_step(0, StepKind::End);
    lethal.assert_winner(0);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::End);
    s.assert_life(1, 20);
    assert_eq!(
        s.game().state.players[1].counters.get(CounterKind::Poison),
        4
    );
}

#[test]
fn skithiryx_regeneration_is_one_shield_and_preserves_counters() {
    use crate::support::{
        game::set_counters,
        inspect::{permanent, tapped},
        play::{activate_named, cast, settle},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};
    let mut s = five_color_setup(&["Skithiryx, the Blight Dragon", "Hero's Downfall"]);
    let dragon = s.force_permanent_on_battlefield(0, "Skithiryx, the Blight Dragon");
    set_counters(&mut s, dragon, CounterKind::MinusOneMinusOne, 1);
    s.set_player_mana_pool(0, "BB");
    activate_named(&mut s, "Skithiryx, the Blight Dragon", 1);
    settle(&mut s);
    for expected in [1, 0] {
        s.set_player_mana_pool(0, "1BB");
        cast(&mut s, "Hero's Downfall");
        assert!(s.choose_target(Target::Permanent(dragon)));
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Skithiryx, the Blight Dragon")
                .len(),
            expected
        );
        if expected == 1 {
            assert!(tapped(&s, dragon));
            assert_eq!(
                permanent(&s, dragon)
                    .counters
                    .get(CounterKind::MinusOneMinusOne),
                1
            );
        }
    }
    s.assert_zone_size(0, ZoneType::Graveyard, 3);
}

#[test]
fn skithiryx_infect_counters_survive_combat_and_regeneration_heals_lethal_damage() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        inspect::{permanent, tapped},
        play::{activate_named, attack_with, pass_until},
    };
    use managym::{agent::action::ActionSpaceKind, state::permanent::CounterKind};
    let mut s = combat_priority_setup(&["Skithiryx, the Blight Dragon", "Shivan Dragon"]);
    let skithiryx = s.force_permanent_on_battlefield(0, "Skithiryx, the Blight Dragon");
    let blocker = s.force_permanent_on_battlefield(1, "Shivan Dragon");
    clear_summoning_sickness(&mut s, skithiryx);
    s.set_player_mana_pool(0, "BB");
    activate_named(&mut s, "Skithiryx, the Blight Dragon", 1);
    settle(&mut s);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, skithiryx);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    s.advance_to_active_step(0, StepKind::End);
    let defender = permanent(&s, blocker);
    assert_eq!(defender.damage, 0);
    assert_eq!(defender.counters.get(CounterKind::MinusOneMinusOne), 4);
    assert_eq!(permanent(&s, skithiryx).damage, 0);
    assert!(tapped(&s, skithiryx));
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(
        permanent(&s, blocker)
            .counters
            .get(CounterKind::MinusOneMinusOne),
        4
    );
}

#[test]
fn skithiryx_damage_still_uses_lifelink_and_can_be_prevented() {
    use crate::support::{
        game::{
            clear_summoning_sickness, combat_priority_setup, move_from_library, until_end_of_turn,
        },
        play::{attack_with, cast_card, pass_until},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            card::{Keyword, Keywords},
            effect::Modification,
            permanent::CounterKind,
            zone::ZoneType,
        },
    };
    let mut s = combat_priority_setup(&["Skithiryx, the Blight Dragon", "Darkness"]);
    let dragon = s.force_permanent_on_battlefield(0, "Skithiryx, the Blight Dragon");
    clear_summoning_sickness(&mut s, dragon);
    let darkness = move_from_library(&mut s, 1, "Darkness", ZoneType::Hand);
    until_end_of_turn(
        &mut s,
        dragon,
        Modification::AddKeywords(Keywords::of(&[Keyword::Lifelink])),
    );
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, dragon);
    let mut prevented = s.clone();
    prevented.set_player_mana_pool(1, "B");
    prevented.pass_priority();
    cast_card(&mut prevented, darkness);
    settle(&mut prevented);
    prevented.advance_to_active_step(0, StepKind::End);
    prevented.assert_life(0, 20);
    assert_eq!(
        prevented.game().state.players[1]
            .counters
            .get(CounterKind::Poison),
        0
    );

    s.advance_to_active_step(0, StepKind::End);
    s.assert_life(0, 24);
    s.assert_life(1, 20);
    assert_eq!(
        s.game().state.players[1].counters.get(CounterKind::Poison),
        4
    );
}

#[test]
fn precursor_golem_caster_orders_copies_and_original_resolves_last() {
    use crate::support::{
        inspect::{card_of, permanent_named},
        play::{enter_and_settle, resolve_top, selection_command},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        stack_object::StackObject,
    };

    let mut s = five_color_setup(&["Precursor Golem", "Lightning Bolt"]);
    enter_and_settle(&mut s, "Precursor Golem");
    let precursor = permanent_named(&s, "Precursor Golem");
    let tokens: Vec<_> = s
        .game()
        .state
        .permanents
        .iter()
        .flatten()
        .filter(|p| s.game().state[p.object].name == "Golem Token")
        .map(|p| s.game().state.permanent_of(p.object).unwrap())
        .collect();
    assert_eq!(tokens.len(), 2);
    for token in &tokens {
        let golem = s.game().characteristics(*token);
        assert!(golem.types.is_artifact() && golem.is_creature());
        assert_eq!((golem.power, golem.toughness), (3, 3));
    }
    let enemy = s
        .game_mut()
        .create_token("token.golem_3_3", PlayerId(1))
        .unwrap();
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "R");
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(tokens[0])));
    resolve_top(&mut s);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));

    let mut cold = s.clone();
    cold.restore(&s.snapshot());
    for recipient in [enemy, precursor, tokens[1]] {
        let command = selection_command(&s, card_of(&s, recipient));
        s.game_mut().execute_semantic_command(&command).unwrap();
        cold.game_mut().execute_semantic_command(&command).unwrap();
        if s.action_space().kind == managym::agent::action::ActionSpaceKind::Priority {
            break;
        }
    }
    for branch in [&mut s, &mut cold] {
        let targets: Vec<_> = branch
            .game()
            .state
            .stack_objects
            .iter()
            .map(|entry| {
                let StackObject::Spell(spell) = entry else {
                    panic!("copies do not trigger Precursor Golem");
                };
                assert_eq!(spell.controller, PlayerId(1));
                spell.answers.chosen[0]
            })
            .collect();
        assert_eq!(
            targets,
            [tokens[0], tokens[1], precursor, enemy].map(Target::Permanent)
        );
        for killed in [enemy, precursor, tokens[1], tokens[0]] {
            resolve_top(branch);
            assert!(branch.game().state.permanents[killed].is_none());
        }
    }
}

#[test]
fn precursor_golem_ignores_spells_targeting_two_distinct_recipients() {
    use crate::support::{inspect::permanent_named, play::enter_and_settle};
    use managym::state::{
        game_object::{PlayerId, Target},
        stack_object::StackObject,
    };

    let mut s = five_color_setup(&["Precursor Golem", "Arc Trail"]);
    enter_and_settle(&mut s, "Precursor Golem");
    let precursor = permanent_named(&s, "Precursor Golem");
    let second = permanent_named(&s, "Golem Token");
    for target in [Target::Permanent(second), Target::Player(PlayerId(1))] {
        let mut branch = s.clone();
        let spell = force_new_card_in_hand(&mut branch, 0, "Arc Trail");
        cast_card(&mut branch, spell);
        assert!(branch.choose_target(Target::Permanent(precursor)));
        assert!(branch.choose_target(target));
        assert!(matches!(
            &branch.game().state.stack_objects[..],
            [StackObject::Spell(_)]
        ));
        settle(&mut branch);
    }
}

#[test]
fn precursor_golem_replaces_both_slots_and_skips_illegal_golems() {
    use crate::support::{
        inspect::{card_of, permanent_named, top_spell},
        play::{enter_and_settle, resolve_top},
    };
    use managym::state::{
        ability::{Effect, ObjectSelector, TargetRequirement, TargetSpec},
        card::Keyword,
        game_object::Target,
    };

    let mut s = five_color_setup(&["Precursor Golem", "Lightning Bolt"]);
    enter_and_settle(&mut s, "Precursor Golem");
    let golem = permanent_named(&s, "Precursor Golem");
    let tokens = s.battlefield_permanents_named(0, "Golem Token");
    let shrouded = card_of(&s, tokens[1]);
    s.game_mut().state[shrouded]
        .keywords
        .insert(Keyword::Shroud);

    // Two independent target clauses, as on Agony Warp.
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
        assert!(s.choose_target(Target::Permanent(golem)));
    }
    resolve_top(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    assert_eq!(
        top_spell(&s).answers.chosen,
        vec![Target::Permanent(tokens[0]); 2]
    );
    settle(&mut s);
    for (id, damage) in [(golem, 2), (tokens[0], 2), (tokens[1], 0)] {
        assert_eq!(
            s.game().state.permanents[id].as_ref().unwrap().damage,
            damage
        );
    }
}

#[test]
fn precursor_golem_copies_the_paid_x_kicker_and_chosen_mode() {
    use crate::support::{
        inspect::{permanent_named, top_spell},
        play::{choose, enter_and_settle, resolve_top, spend_colorless},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, stack_object::StackObject},
    };

    for (name, pool) in [
        ("Goblin Negotiation", "5RR"),
        ("Burst Lightning", "4R"),
        ("Collision Course", "1W"),
    ] {
        let mut s = five_color_setup(&["Precursor Golem", name]);
        enter_and_settle(&mut s, "Precursor Golem");
        let golem = permanent_named(&s, "Precursor Golem");
        s.set_player_mana_pool(0, pool);
        let spell = force_new_card_in_hand(&mut s, 0, name);
        cast_card(&mut s, spell);
        match name {
            "Goblin Negotiation" => choose_mode(&mut s, 5),
            "Burst Lightning" => choose(&mut s, |a| matches!(a, Action::PayCost { .. })),
            _ => choose_mode(&mut s, 1),
        }
        assert!(s.choose_target(Target::Permanent(golem)));
        spend_colorless(&mut s);
        let original = top_spell(&s).clone();
        assert_eq!(original.x, if name == "Goblin Negotiation" { 5 } else { 0 });
        assert_eq!(
            original.announced_costs.was_kicked(),
            name == "Burst Lightning"
        );
        resolve_top(&mut s);
        while s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::SelectCard { .. }))
        {
            choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        }
        assert_eq!(s.game().state.stack_objects.len(), 3);
        for entry in s.game().state.stack_objects.iter().skip(1) {
            let StackObject::Spell(copy) = entry else {
                panic!("expected spell copy");
            };
            assert_eq!(copy.x, original.x);
            assert_eq!(copy.announced_costs, original.announced_costs);
            assert_eq!(copy.chosen_modes, original.chosen_modes);
        }
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Golem Token").is_empty());
    }
}

use crate::support::{
    game::{
        clear_summoning_sickness, combat_priority_setup, enters_battlefield_with_triggers, Scenario,
    },
    inspect::{pt_modifications, tapped},
    play::{attack_with, choose, pass_until, resolve_until_priority, select_card},
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    state::game_object::PermanentId,
};

const SPHERE: &str = "Myr Battlesphere";

/// A Battlesphere with its four entry Myr, ready to attack.
fn sphere_with_myr() -> (Scenario, PermanentId, ()) {
    let mut s = combat_priority_setup(&[SPHERE]);
    let sphere = enters_battlefield_with_triggers(&mut s, 0, SPHERE);
    resolve_until_priority(&mut s);
    clear_summoning_sickness(&mut s, sphere);
    (s, sphere, ())
}

fn myr(s: &Scenario) -> Vec<PermanentId> {
    s.battlefield_permanents_named(0, "Myr Token")
}

fn tap_myr(s: &mut Scenario, chosen: &[PermanentId]) {
    for &token in chosen {
        let object = s.game().permanent_object(token).unwrap();
        select_card(s, object);
    }
    if selecting(s) {
        choose(s, |a| !matches!(a, Action::SelectCard { .. }));
    }
}

#[test]
fn taps_summoning_sick_myr_for_power_and_damage_to_the_player() {
    let (mut s, sphere, _) = sphere_with_myr();
    let tokens = myr(&s);
    assert_eq!(tokens.len(), 4, "entry makes four Myr");
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, sphere);
    settle_to_selection(&mut s);
    tap_myr(&mut s, &tokens[..3]);
    settle(&mut s);
    assert_eq!(s.life(1), 17, "three tapped Myr deal 3 to the defender");
    assert_eq!(pt_modifications(&s, sphere), (3, 0));
    assert_eq!(tokens.iter().filter(|&&t| tapped(&s, t)).count(), 3);
}

fn settle_to_selection(s: &mut Scenario) {
    for _ in 0..6 {
        if selecting(s) {
            return;
        }
        s.step_action(0);
    }
    panic!("no selection offered: {:?}", s.action_space());
}

fn selecting(s: &Scenario) -> bool {
    s.action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::SelectCard { .. }))
}

#[test]
fn declining_to_tap_deals_nothing() {
    let (mut s, sphere, _) = sphere_with_myr();
    let tokens = myr(&s);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, sphere);
    settle_to_selection(&mut s);
    tap_myr(&mut s, &[]);
    settle(&mut s);
    assert_eq!(s.life(1), 20);
    assert_eq!(pt_modifications(&s, sphere), (0, 0));
    assert!(tokens.iter().all(|&t| !tapped(&s, t)));
}

const JACE: &str = "The Theorist, Jace Beleren";

fn attack_planeswalker(s: &mut Scenario, sphere: PermanentId, jace: PermanentId) {
    use managym::flow::combat::AttackTarget;
    let _ = jace;
    pass_until(s, ActionSpaceKind::DeclareAttacker);
    choose(s, |a| {
        matches!(a, Action::DeclareAttacker { permanent, attack: Some(AttackTarget::Permanent(_)), .. }
                if *permanent == sphere)
    });
    settle_to_selection(s);
}

fn setup_with_jace() -> (Scenario, PermanentId, PermanentId) {
    use crate::support::game::set_counters;
    let mut s = combat_priority_setup(&[SPHERE, JACE]);
    let sphere = enters_battlefield_with_triggers(&mut s, 0, SPHERE);
    resolve_until_priority(&mut s);
    clear_summoning_sickness(&mut s, sphere);
    let jace = s.force_permanent_on_battlefield(1, JACE);
    set_counters(
        &mut s,
        jace,
        managym::state::permanent::CounterKind::Loyalty,
        5,
    );
    (s, sphere, jace)
}

#[test]
fn damages_the_planeswalker_it_attacks_not_the_player() {
    use crate::support::inspect::counters_of;
    let (mut s, sphere, jace) = setup_with_jace();
    let tokens = myr(&s);
    attack_planeswalker(&mut s, sphere, jace);
    tap_myr(&mut s, &tokens[..2]);
    settle(&mut s);
    assert_eq!(s.life(1), 20);
    assert_eq!(
        counters_of(&s, jace, managym::state::permanent::CounterKind::Loyalty),
        3
    );
}

#[test]
fn a_planeswalker_gone_before_resolution_takes_nothing() {
    let (mut s, sphere, jace) = setup_with_jace();
    let tokens = myr(&s);
    attack_planeswalker(&mut s, sphere, jace);
    let object = s.game().permanent_object(jace).unwrap();
    s.game_mut()
        .move_object(object, managym::state::zone::ZoneType::Graveyard);
    tap_myr(&mut s, &tokens[..2]);
    settle(&mut s);
    assert_eq!(s.life(1), 20, "the player was never the defender");
}

#[test]
fn leaving_before_resolution_still_taps_and_deals_damage_without_the_bonus() {
    let (mut s, sphere, _) = sphere_with_myr();
    let tokens = myr(&s);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, sphere);
    settle_to_selection(&mut s);
    let object = s.game().permanent_object(sphere).unwrap();
    s.game_mut()
        .move_object(object, managym::state::zone::ZoneType::Graveyard);
    tap_myr(&mut s, &tokens[..3]);
    settle(&mut s);
    assert_eq!(s.life(1), 17);
    assert_eq!(tokens.iter().filter(|&&t| tapped(&s, t)).count(), 3);
}

#[test]
fn taps_a_non_token_myr_too() {
    let (mut s, sphere, _) = sphere_with_myr();
    let other = s.force_permanent_on_battlefield(0, SPHERE);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, sphere);
    settle_to_selection(&mut s);
    tap_myr(&mut s, &[other]);
    settle(&mut s);
    assert!(tapped(&s, other), "a Myr card is a Myr, token or not");
    assert_eq!(s.life(1), 19);
    assert_eq!(pt_modifications(&s, sphere), (1, 0));
}

#[test]
fn offers_only_untapped_myr_never_the_tapped_attacker_or_a_tapped_token() {
    let (mut s, sphere, _) = sphere_with_myr();
    let tokens = myr(&s);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    s.game_mut().state.permanents[tokens[0]]
        .as_mut()
        .unwrap()
        .tapped = true;
    attack_with(&mut s, sphere);
    settle_to_selection(&mut s);
    let offered: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::SelectCard { object, .. } => Some(*object),
            _ => None,
        })
        .collect();
    let object_of = |s: &Scenario, p| s.game().permanent_object(p).unwrap();
    assert!(!offered.contains(&object_of(&s, tokens[0])), "tapped token");
    assert!(!offered.contains(&object_of(&s, sphere)), "tapped attacker");
    assert!(!offered.is_empty(), "untapped Myr are still offered");
}

/// Wurmcoil Engine leaves two distinct 3/3 colorless Wurms that enter together
/// (2011-01-01 ruling): one with deathtouch, one with lifelink.
#[test]
fn wurmcoil_engine_leaves_a_deathtouch_wurm_and_a_lifelink_wurm() {
    use crate::support::play::bolt;
    use managym::state::card::Keyword;

    let mut s = five_color_setup(&["Wurmcoil Engine", "Lightning Bolt"]);
    let engine = s.force_permanent_on_battlefield(0, "Wurmcoil Engine");
    bolt(&mut s, engine);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Phyrexian Wurm Token")
            .len(),
        0
    );
    s.set_player_mana_pool(0, "R");
    bolt(&mut s, engine);
    settle(&mut s);
    let wurms = s.battlefield_permanents_named(0, "Phyrexian Wurm Token");
    assert_eq!(wurms.len(), 2);
    let views: Vec<_> = wurms.iter().map(|&w| s.game().characteristics(w)).collect();
    assert!(views.iter().all(|v| v.pt() == (3, 3)));
    assert_eq!(
        views
            .iter()
            .filter(|v| v.keywords.has(Keyword::Deathtouch))
            .count(),
        1
    );
    assert_eq!(
        views
            .iter()
            .filter(|v| v.keywords.has(Keyword::Lifelink))
            .count(),
        1
    );
    assert!(views
        .iter()
        .all(|v| !(v.keywords.has(Keyword::Deathtouch) && v.keywords.has(Keyword::Lifelink))));
}

/// 2011-01-01 ruling: Wurmcoil Engine's two Wurm tokens enter at the same
/// time, so one "one or more tokens enter" trigger (CR 603.2c) fires once for
/// both, not once per token.
#[test]
fn wurmcoil_engine_wurms_entering_together_fire_a_batch_trigger_once() {
    use crate::support::play::{bolt, resolve_top};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&[
        "Wurmcoil Engine",
        "Mister Fantastic, Reed Richards",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Mister Fantastic, Reed Richards");
    let engine = s.force_permanent_on_battlefield(0, "Wurmcoil Engine");
    bolt(&mut s, engine);
    settle(&mut s);
    s.set_player_mana_pool(0, "R");
    bolt(&mut s, engine);
    resolve_top(&mut s);
    resolve_top(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Phyrexian Wurm Token")
            .len(),
        2
    );
    assert_eq!(s.game().state.stack_objects.len(), 1, "one batched trigger");
    let hand = s.zone_size(0, ZoneType::Hand);
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(
        s.zone_size(0, ZoneType::Hand),
        hand + 1,
        "one draw for both Wurms"
    );
}

/// Mox Opal costs `{0}` and its mana ability is offered only with three or
/// more artifacts under your control (metalcraft).
#[test]
fn mox_opal_needs_metalcraft() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand, put_onto_battlefield},
        inspect::{has_action, permanent_named, zone_of},
        play::resolve_everything,
    };
    use managym::{agent::action::Action, state::zone::ZoneType};

    let mut s =
        five_color_unfunded_setup(&["Mox Opal", "Sol Ring", "Sol Ring", "Chromatic Sphere"]);
    let opal_card = move_to_hand(&mut s, "Mox Opal");
    cast_card(&mut s, opal_card);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, opal_card), Some(ZoneType::Battlefield));
    let opal = permanent_named(&s, "Mox Opal");
    let taps = |s: &mut crate::support::game::Scenario| {
        has_action(
            s,
            |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == opal),
        )
    };
    // Mana abilities are offered while a cost is being paid (CR 601.2g).
    let spell = move_to_hand(&mut s, "Chromatic Sphere");
    put_onto_battlefield(&mut s, 0, "Sol Ring");
    s.game_mut().scenario_refresh_priority().unwrap();
    let mut two = s.clone();
    cast_card(&mut two, spell);
    assert!(!taps(&mut two), "two artifacts are not metalcraft");
    put_onto_battlefield(&mut s, 0, "Sol Ring");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, spell);
    assert!(taps(&mut s), "three artifacts are metalcraft");
}

/// A second Mox Opal is put into the graveyard by the legend rule (CR 704.5j)
/// before priority, so neither Opal's mana ability can be activated first.
#[test]
fn mox_opal_legend_rule_leaves_no_window_to_tap_either() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand, put_onto_battlefield},
        inspect::{card_of, zone_of},
        play::{cast_card, resolve_everything},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_unfunded_setup(&["Mox Opal", "Sol Ring"]);
    put_onto_battlefield(&mut s, 0, "Sol Ring");
    let first = put_onto_battlefield(&mut s, 0, "Mox Opal");
    s.game_mut().scenario_refresh_priority().unwrap();
    let second = move_to_hand(&mut s, "Mox Opal");
    cast_card(&mut s, second);
    resolve_everything(&mut s);
    // The legend rule keeps one Opal before anyone receives priority, so no
    // mana was produced from either.
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    let first = card_of(&s, first);
    let on_battlefield = [first, second]
        .into_iter()
        .filter(|o| zone_of(&s, *o) == Some(ZoneType::Battlefield))
        .count();
    assert_eq!(on_battlefield, 1, "exactly one Mox Opal remains");
}

/// A fastland enters untapped with up to two other lands and tapped with
/// three or more (CR 614.1c); the opponent's lands never count.
fn fastland_enters_tapped(name: &str, mine: usize, theirs: usize) -> bool {
    use crate::support::{game::five_color_setup, inspect::tapped, play::play_land};
    let mut s = five_color_setup(&[name]);
    for basic in ["Forest", "Island", "Swamp", "Mountain"].iter().take(mine) {
        s.force_permanent_on_battlefield(0, basic);
    }
    for _ in 0..theirs {
        s.force_permanent_on_battlefield(1, "Plains");
    }
    let land = play_land(&mut s, name);
    tapped(&s, land)
}

/// A fastland taps for either printed color through one choice ability.
fn fastland_taps_for(name: &str, mode: usize, color: &str) {
    use crate::support::{
        game::five_color_setup,
        play::{activate, choose_mode, play_land},
    };
    use managym::state::mana::Mana;
    let mut s = five_color_setup(&[name]);
    s.allow_priority_floats();
    let land = play_land(&mut s, name);
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, land, 0);
    choose_mode(&mut s, mode);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse(color));
}

#[test]
fn blackcleave_cliffs_enters_untapped_with_up_to_two_other_lands() {
    for others in 0..=2 {
        assert!(
            !fastland_enters_tapped("Blackcleave Cliffs", others, 0),
            "{others} other lands"
        );
    }
    assert!(fastland_enters_tapped("Blackcleave Cliffs", 3, 0));
    assert!(fastland_enters_tapped("Blackcleave Cliffs", 4, 0));
    // Only your own lands count.
    assert!(!fastland_enters_tapped("Blackcleave Cliffs", 0, 3));
    fastland_taps_for("Blackcleave Cliffs", 0, "B");
    fastland_taps_for("Blackcleave Cliffs", 1, "R");
}

#[test]
fn copperline_gorge_enters_untapped_with_up_to_two_other_lands() {
    for others in 0..=2 {
        assert!(
            !fastland_enters_tapped("Copperline Gorge", others, 0),
            "{others} other lands"
        );
    }
    assert!(fastland_enters_tapped("Copperline Gorge", 3, 0));
    assert!(fastland_enters_tapped("Copperline Gorge", 4, 0));
    // Only your own lands count.
    assert!(!fastland_enters_tapped("Copperline Gorge", 0, 3));
    fastland_taps_for("Copperline Gorge", 0, "R");
    fastland_taps_for("Copperline Gorge", 1, "G");
}

#[test]
fn darkslick_shores_enters_untapped_with_up_to_two_other_lands() {
    for others in 0..=2 {
        assert!(
            !fastland_enters_tapped("Darkslick Shores", others, 0),
            "{others} other lands"
        );
    }
    assert!(fastland_enters_tapped("Darkslick Shores", 3, 0));
    assert!(fastland_enters_tapped("Darkslick Shores", 4, 0));
    // Only your own lands count.
    assert!(!fastland_enters_tapped("Darkslick Shores", 0, 3));
    fastland_taps_for("Darkslick Shores", 0, "U");
    fastland_taps_for("Darkslick Shores", 1, "B");
}

#[test]
fn razorverge_thicket_enters_untapped_with_up_to_two_other_lands() {
    for others in 0..=2 {
        assert!(
            !fastland_enters_tapped("Razorverge Thicket", others, 0),
            "{others} other lands"
        );
    }
    assert!(fastland_enters_tapped("Razorverge Thicket", 3, 0));
    assert!(fastland_enters_tapped("Razorverge Thicket", 4, 0));
    // Only your own lands count.
    assert!(!fastland_enters_tapped("Razorverge Thicket", 0, 3));
    fastland_taps_for("Razorverge Thicket", 0, "G");
    fastland_taps_for("Razorverge Thicket", 1, "W");
}

#[test]
fn seachrome_coast_enters_untapped_with_up_to_two_other_lands() {
    for others in 0..=2 {
        assert!(
            !fastland_enters_tapped("Seachrome Coast", others, 0),
            "{others} other lands"
        );
    }
    assert!(fastland_enters_tapped("Seachrome Coast", 3, 0));
    assert!(fastland_enters_tapped("Seachrome Coast", 4, 0));
    // Only your own lands count.
    assert!(!fastland_enters_tapped("Seachrome Coast", 0, 3));
    fastland_taps_for("Seachrome Coast", 0, "W");
    fastland_taps_for("Seachrome Coast", 1, "U");
}

/// Lands entering together do not count each other (CR 614.12): Genesis Wave
/// puts three fastlands onto the battlefield at once, and the existing lands
/// alone decide whether they enter tapped.
#[test]
fn fastlands_simultaneous_entry_ignores_other_entering_lands() {
    use crate::support::{
        game::{five_color_setup, move_to_hand, pin_top},
        inspect::{has_action, tapped},
        play::{cast_card, choose, choose_mode, pass_until, select_card, settle, spend_colorless},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    let fastlands = ["Blackcleave Cliffs", "Copperline Gorge", "Darkslick Shores"];
    for (existing, tapped_expected) in [(0, false), (2, false), (3, true)] {
        let mut s = five_color_setup(&[
            "Genesis Wave",
            "Blackcleave Cliffs",
            "Copperline Gorge",
            "Darkslick Shores",
        ]);
        for basic in ["Forest", "Island", "Swamp"].iter().take(existing) {
            s.force_permanent_on_battlefield(0, basic);
        }
        s.set_player_mana_pool(0, "3GGG");
        let top = pin_top(&mut s, &fastlands);
        let wave = move_to_hand(&mut s, "Genesis Wave");
        cast_card(&mut s, wave);
        choose_mode(&mut s, 3);
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        for card in top {
            select_card(&mut s, card);
        }
        if has_action(&s, |a| matches!(a, Action::Decline { .. })) {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        settle(&mut s);
        for name in fastlands {
            let [land] = s.battlefield_permanents_named(0, name)[..] else {
                panic!("{name} entered with {existing} existing lands")
            };
            assert_eq!(tapped(&s, land), tapped_expected, "{name} with {existing}");
        }
    }
}

#[test]
fn fastlands_pay_either_printed_color_for_a_real_spell_but_not_both() {
    use crate::support::play::fastland_pays_real_spell;
    fastland_pays_real_spell("Blackcleave Cliffs", "BR", Some("Terminate"));
    fastland_pays_real_spell("Copperline Gorge", "RG", None);
    fastland_pays_real_spell("Darkslick Shores", "UB", None);
    fastland_pays_real_spell("Razorverge Thicket", "GW", None);
    fastland_pays_real_spell("Seachrome Coast", "WU", None);
}

/// CR 614.12 / 613.1f: Magus of the Moon removes Blackcleave Cliffs's abilities
/// before it enters, so its replacement does not apply and it enters untapped
/// even with three other lands.
#[test]
fn magus_of_the_moon_stops_blackcleave_cliffs_entering_tapped() {
    use crate::support::{game::five_color_setup, inspect::tapped, play::play_land};
    let mut s = five_color_setup(&["Blackcleave Cliffs", "Magus of the Moon"]);
    s.force_permanent_on_battlefield(0, "Magus of the Moon");
    for basic in ["Forest", "Island", "Swamp"] {
        s.force_permanent_on_battlefield(0, basic);
    }
    let land = play_land(&mut s, "Blackcleave Cliffs");
    assert!(!tapped(&s, land));
    assert!(s.game().characteristics(land).has_subtype("Mountain"));
}
