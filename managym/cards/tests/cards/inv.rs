//! Tests for cards filed in `src/inv.rs`, in card order.

use crate::support::{
    game::five_color_setup,
    inspect::{library_card, offered_cards, tapped, zone_of},
    play::{activate, select_card, settle},
};
use managym::state::zone::ZoneType;

#[test]
fn captain_sisay_finds_only_a_legendary_card() {
    let mut s = five_color_setup(&["Captain Sisay", "Gray Ogre"]);
    let sisay = s.force_permanent_on_battlefield(0, "Captain Sisay");
    crate::support::game::clear_summoning_sickness(&mut s, sisay);
    s.game_mut().scenario_refresh_priority().unwrap();
    let ogre = library_card(&s, 0, "Gray Ogre");
    let legend = library_card(&s, 0, "Captain Sisay");
    activate(&mut s, sisay, 0);
    for _ in 0..4 {
        if offered_cards(&s).contains(&legend) {
            break;
        }
        s.pass_priority();
    }
    assert!(!offered_cards(&s).contains(&ogre));
    select_card(&mut s, legend);
    settle(&mut s);
    assert_eq!(zone_of(&s, legend), Some(ZoneType::Hand));
    assert!(tapped(&s, sisay));
}

#[test]
fn foundations_5e_opt() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{hand, library};
    use crate::support::play::{cast, choose, pass_until};
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::game_object::PlayerId;
    let mut s = five_color_setup(&["Opt"]);
    cast(&mut s, "Opt");
    pass_until(&mut s, ActionSpaceKind::Scry);
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    let order = library(&s, 0);
    let (top, second) = (order[order.len() - 1], order[order.len() - 2]);
    for bottom in [false, true] {
        let mut fork = s.clone();
        choose(
            &mut fork,
            |a| matches!(a, Action::ScryCard { to_bottom, .. } if *to_bottom == bottom),
        );
        // The draw follows the scry within the same resolution.
        assert!(fork.game().state.stack_objects.is_empty());
        let drawn = if bottom { second } else { top };
        assert!(hand(&fork, 0).contains(&crate::support::inspect::now(&fork, drawn)));
        if bottom {
            assert_eq!(library(&fork, 0)[0], top);
        }
    }
}

#[test]
fn cr_700_3c_fact_or_fiction_piles_remain_in_the_library() {
    use crate::support::{
        inspect::{hand, library, now},
        play::{cast, choose_mode, resolve_top},
    };
    use managym::{
        agent::observation::Observation,
        flow::{decision::Decision, decision_group::DecisionSpec},
        state::game_object::PlayerId,
    };

    let caster = PlayerId(0);
    let splitter = PlayerId(1);
    let mut s = five_color_setup(&["Fact or Fiction"]);
    s.set_player_mana_pool(0, "3U");
    cast(&mut s, "Fact or Fiction");
    let original_library = library(&s, 0);
    let top: Vec<_> = original_library.iter().rev().take(5).copied().collect();
    let assert_revealed_in_library = |s: &crate::support::game::Scenario| {
        assert_eq!(library(s, 0), original_library);
        assert!(hand(s, 0).is_empty());
        for viewer in [caster, splitter] {
            let obs = Observation::for_player(s.game(), viewer);
            let owner_cards = if viewer == caster {
                &obs.agent_cards
            } else {
                &obs.opponent_cards
            };
            for &object in &top {
                let public_id = s.game().state[object].id.0 as i32;
                assert!(owner_cards.iter().any(|card| card.id == public_id));
                assert_eq!(zone_of(s, object), Some(ZoneType::Library));
            }
        }
    };
    resolve_top(&mut s);

    let group = s.game().decision(Some(splitter)).unwrap();
    assert!(matches!(
        group.spec,
        DecisionSpec::PartitionPiles { public: true, .. }
    ));
    assert_eq!(s.action_space().player, Some(splitter));
    for mode in [0, 1, 0, 1, 1] {
        assert_revealed_in_library(&s);
        choose_mode(&mut s, mode);
    }
    assert_revealed_in_library(&s);
    assert!(matches!(
        &s.game().state.suspended_decision.as_ref().unwrap().decision,
        Decision::ChoosePile { player, owner, public: true, .. } if *player == caster && *owner == caster
    ));
    assert_eq!(s.action_space().player, Some(caster));
    let obs = Observation::for_player(s.game(), caster);
    assert!(obs.action_space.actions[1]
        .description
        .as_ref()
        .unwrap()
        .starts_with("Choose second pile ("));

    for mode in [0, 1] {
        let mut branch = s.clone();
        choose_mode(&mut branch, mode);
        assert_eq!(
            library(&branch, 0),
            original_library[..original_library.len() - 5]
        );
        for (index, &object) in top.iter().enumerate() {
            let first = index == 0 || index == 2;
            let to = if first == (mode == 0) {
                ZoneType::Hand
            } else {
                ZoneType::Graveyard
            };
            assert_eq!(zone_of(&branch, now(&branch, object)), Some(to));
        }
        let seen = Observation::for_player(branch.game(), splitter);
        assert_eq!(
            seen.opponent.known_hand.values().sum::<u32>(),
            if mode == 0 { 2 } else { 3 }
        );
    }
}

#[test]
fn fact_or_fiction_can_make_and_choose_an_empty_pile() {
    use crate::support::{
        inspect::{hand, library, zone_of},
        play::{cast, choose_mode, resolve_top},
    };
    let mut s = five_color_setup(&["Fact or Fiction"]);
    s.set_player_mana_pool(0, "3U");
    cast(&mut s, "Fact or Fiction");
    let top: Vec<_> = library(&s, 0).into_iter().rev().take(5).collect();
    resolve_top(&mut s);
    for _ in 0..5 {
        choose_mode(&mut s, 0);
    }
    choose_mode(&mut s, 1);
    assert!(hand(&s, 0).is_empty());
    assert!(top
        .iter()
        .all(|&card| zone_of(&s, card) == Some(ZoneType::Graveyard)));
}

/// Empress Galina: control of a legendary permanent changes indefinitely.
#[test]
fn empress_galina_steals_legendary_permanent() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::{offered_targets, permanent},
        play::{activate, settle},
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_setup(&["Empress Galina", "Torbran, Thane of Red Fell", "Gray Ogre"]);
    let galina = s.force_permanent_on_battlefield(0, "Empress Galina");
    clear_summoning_sickness(&mut s, galina);
    let torbran = s.force_permanent_on_battlefield(1, "Torbran, Thane of Red Fell");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "UU");
    activate(&mut s, galina, 0);
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::Permanent(torbran)));
    assert!(!offered.contains(&Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(torbran)));
    settle(&mut s);
    assert_eq!(permanent(&s, torbran).controller, PlayerId(0));
}

#[test]
fn tangle_prevents_combat_damage_and_freezes_only_the_current_attackers() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, move_to_hand},
        play::{attack_with, bolt, cast_card, pay_rest},
    };
    use managym::{
        flow::{combat::AttackTarget, turn::StepKind},
        state::game_object::PlayerId,
    };

    let mut s = combat_priority_setup(&["Tangle", "Gray Ogre", "Hill Giant", "Lightning Bolt"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let fog = move_to_hand(&mut s, "Tangle");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    let spawn_attacker = |s: &mut crate::support::game::Scenario| {
        s.game_mut()
            .create_token_attacking(
                "token.goblin_1_1_r",
                PlayerId(0),
                AttackTarget::Player(PlayerId(1)),
            )
            .unwrap()
    };
    let early = spawn_attacker(&mut s);
    s.game_mut().scenario_refresh_priority().unwrap();
    s.set_player_mana_pool(0, "1GR");
    cast_card(&mut s, fog);
    pay_rest(&mut s);
    settle(&mut s);
    let late = spawn_attacker(&mut s);
    s.game_mut().scenario_refresh_priority().unwrap();
    s.set_player_mana_pool(0, "R");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    bolt(&mut s, victim);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    s.advance_to_active_step(0, StepKind::End);
    assert_eq!(s.life(1), 20);
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(tapped(&s, ogre));
    assert!(tapped(&s, early), "already attacking as Tangle resolved");
    assert!(!tapped(&s, late), "entered attacking after Tangle resolved");
    assert!(!tapped(&s, giant));
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(!tapped(&s, ogre));
}

#[test]
fn urzas_rage_kicker_bypasses_shield_prevention_but_removes_the_counter() {
    use crate::support::{
        game::{five_color_setup, set_counters, until_end_of_turn},
        inspect::{counters_of, permanent},
        play::{cast, choose, settle},
    };
    use managym::{
        agent::action::Action,
        state::{effect::Modification, permanent::CounterKind, player::ManaPayment},
    };

    for kicked in [false, true] {
        let mut s = five_color_setup(&["Urza's Rage", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "10RR");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        set_counters(&mut s, ogre, CounterKind::Shield, 1);
        until_end_of_turn(
            &mut s,
            ogre,
            Modification::ModifyPt {
                power: 0,
                toughness: 10,
            },
        );
        cast(&mut s, "Urza's Rage");
        choose(&mut s, |action| {
            if kicked {
                matches!(action, Action::PayCost { .. })
            } else {
                matches!(action, Action::Decline { .. })
            }
        });
        s.choose_target_named("Gray Ogre");
        settle(&mut s);
        assert_eq!(counters_of(&s, ogre, CounterKind::Shield), 0);
        assert_eq!(permanent(&s, ogre).damage, if kicked { 10 } else { 0 });
    }
}

#[test]
fn urzas_rage_can_be_targeted_by_a_counterspell_and_fizzles_without_its_target() {
    use crate::support::{
        game::{force_new_card_in_hand, move_card},
        inspect::{card_of, top_spell},
        play::{cast, cast_card, choose, resolve_top},
    };
    use managym::{
        agent::action::Action,
        state::{
            ability::{Effect, PlayerSelector},
            game_object::Target,
            player::ManaPayment,
        },
    };

    let mut s = five_color_setup(&["Urza's Rage", "Counterspell", "Gray Ogre"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    s.game_mut().state[counter]
        .spell_effects
        .effects_mut()
        .unwrap()
        .push(Effect::GainLife {
            who: PlayerSelector::You,
            amount: 1.into(),
        });
    cast(&mut s, "Urza's Rage");
    choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
    s.choose_target_named("Gray Ogre");
    let rage = top_spell(&s).object;
    s.pass_priority();
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(rage)));
    resolve_top(&mut s);
    assert_eq!(top_spell(&s).object, rage);
    assert_eq!(top_spell(&s).announced_costs.kicker_count(), 1);
    move_card(&mut s, ogre_card, ZoneType::Exile);
    settle(&mut s);
    assert_eq!(
        zone_of(&s, crate::support::inspect::now(&s, rage)),
        Some(ZoneType::Graveyard)
    );
    s.assert_life(1, 21);
}

#[test]
fn urzas_rage_leaves_a_prevention_effect_for_the_next_source() {
    use crate::support::{
        game::player_effect,
        play::{cast, choose, target_opponent},
    };
    use managym::{
        agent::action::Action,
        state::{
            ability::DamageKind,
            card::{DamageRecipient, DamageSource, DamageTransform, ReplacementEffect},
            effect::{EffectDuration, Modification},
            player::ManaPayment,
        },
    };

    let mut s = five_color_setup(&["Urza's Rage", "Lightning Bolt"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    player_effect(
        &mut s,
        1,
        Modification::replacement(ReplacementEffect::ModifyDamage {
            source: DamageSource::any(),
            recipient: DamageRecipient::any(),
            kind: DamageKind::Any,
            transform: DamageTransform::PreventNext { then: Vec::new() },
        }),
        EffectDuration::EndOfTurn,
    );

    cast(&mut s, "Urza's Rage");
    choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
    target_opponent(&mut s);
    settle(&mut s);
    s.assert_life(1, 10);

    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    settle(&mut s);
    s.assert_life(1, 10);

    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    settle(&mut s);
    s.assert_life(1, 7);
}

/// Recoil returns the permanent to its owner's hand, then that player (the
/// owner) discards a card.
#[test]
fn recoil_bounces_a_permanent_and_its_owner_discards() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast, resolve_everything, spend_colorless},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Recoil", "Gray Ogre", "Lightning Bolt"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    cast(&mut s, "Recoil");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    s.assert_zone_size(1, ZoneType::Hand, 1);
    s.assert_zone_size(1, ZoneType::Graveyard, 1);
    s.assert_zone_size(0, ZoneType::Hand, 0);
}

/// Domain counts distinct basic land types among your lands: Taiga and Tundra
/// together are four.
#[test]
fn tribal_flames_deals_damage_equal_to_distinct_basic_land_types() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, resolve_everything, spend_colorless},
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_setup(&["Tribal Flames", "Taiga", "Tundra"]);
    s.force_permanent_on_battlefield(0, "Taiga");
    s.force_permanent_on_battlefield(0, "Tundra");
    cast(&mut s, "Tribal Flames");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    s.assert_life(1, 16);
}

/// With no lands, Domain is zero and nothing is dealt.
#[test]
fn tribal_flames_without_lands_deals_no_damage() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, resolve_everything, spend_colorless},
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_setup(&["Tribal Flames"]);
    cast(&mut s, "Tribal Flames");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    s.assert_life(1, 20);
}

/// Recoil on a permanent its controller doesn't own returns it to its
/// owner's hand, and the owner (not the controller) discards.
#[test]
fn recoil_on_a_stolen_permanent_makes_its_owner_discard() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{card_of, zone_of},
        play::{cast, resolve_everything, spend_colorless},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };
    let mut s = five_color_setup(&["Recoil", "Gray Ogre", "Lightning Bolt"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().state.permanents[ogre]
        .as_mut()
        .unwrap()
        .controller = PlayerId(0);
    let card = card_of(&s, ogre);
    force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    cast(&mut s, "Recoil");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    // Ogre returned to its owner's hand, and the owner discarded one of two cards.
    assert_ne!(zone_of(&s, card), Some(ZoneType::Battlefield));
    s.assert_zone_size(1, ZoneType::Hand, 1);
    s.assert_zone_size(1, ZoneType::Graveyard, 1);
    s.assert_zone_size(0, ZoneType::Hand, 0);
}

/// Chromatic Sphere's ability sacrifices itself and draws, so it is not a
/// mana ability (CR 605.1a): it uses the stack and resolves into mana and a
/// card (CR 602.2).
#[test]
fn chromatic_sphere_uses_the_stack() {
    use crate::support::{
        game::{five_color_unfunded_setup, put_onto_battlefield},
        inspect::permanent_named,
        play::pay_rest,
    };

    let mut s = five_color_unfunded_setup(&["Chromatic Sphere", "Sol Ring", "Gray Ogre"]);
    for name in ["Chromatic Sphere", "Sol Ring"] {
        put_onto_battlefield(&mut s, 0, name);
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    let sphere = permanent_named(&s, "Chromatic Sphere");
    activate(&mut s, sphere, 0);
    pay_rest(&mut s);
    assert!(
        !s.game().state.stack_objects.is_empty(),
        "the activation waits on the stack"
    );
}

/// Chromatic Sphere's ability is offered at priority, but not while another
/// spell's cost is being paid: it is not a mana ability (CR 605.1a, CR 601.2g).
#[test]
fn chromatic_sphere_cannot_be_activated_while_paying_a_cost() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand, put_onto_battlefield},
        inspect::{has_action, permanent_named},
        play::cast_card,
    };
    use managym::agent::action::Action;

    let mut s = five_color_unfunded_setup(&["Chromatic Sphere", "Sol Ring"]);
    for name in ["Chromatic Sphere", "Sol Ring"] {
        put_onto_battlefield(&mut s, 0, name);
    }
    let ring = move_to_hand(&mut s, "Sol Ring");
    let sphere = permanent_named(&s, "Chromatic Sphere");
    let offers_sphere = |s: &mut crate::support::game::Scenario| {
        has_action(
            s,
            |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == sphere),
        )
    };
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(offers_sphere(&mut s), "offered at priority");
    cast_card(&mut s, ring);
    assert!(!offers_sphere(&mut s), "not offered mid-payment");
}
