//! Tests for cards filed in `src/dtk.rs`, in card order.

use crate::support::inspect::now;
use crate::support::{
    game::{five_color_setup, move_card},
    inspect::{card_of, offered_targets},
    play::{cast, choose, settle, spend_colorless, target_opponent},
};
use managym::{
    agent::action::Action,
    state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    },
};

/// One token per creature the target player controls, each a copy under the
/// caster's control; the originals stay with their controller.
#[test]
fn clone_legion_copies_each_creature_target_player_controls() {
    let mut s = five_color_setup(&["Clone Legion", "Gray Ogre", "Agent of Treachery"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Agent of Treachery");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Clone Legion");
    target_opponent(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 2);
    let copies = s.battlefield_permanents_named(0, "Agent of Treachery");
    assert_eq!(copies.len(), 1);
    let copy = s.game().state.permanents[copies[0]]
        .as_ref()
        .unwrap()
        .object;
    assert!(!s.game().state[copy].is_card());
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    assert_eq!(
        s.battlefield_permanents_named(1, "Agent of Treachery")
            .len(),
        1
    );
}

#[test]
fn rending_volley_targets_white_or_blue_creatures_and_cannot_be_countered() {
    let mut s = five_color_setup(&[
        "Rending Volley",
        "Gray Ogre",
        "Agent of Treachery",
        "Counterspell",
    ]);
    let red = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let blue = s.force_permanent_on_battlefield(1, "Agent of Treachery");
    s.force_card_in_hand(1, "Counterspell");
    let volley = cast(&mut s, "Rending Volley");
    let targets = offered_targets(&s);
    assert!(targets.contains(&Target::Permanent(blue)));
    assert!(!targets.contains(&Target::Permanent(red)));
    assert!(s.choose_target(Target::Permanent(blue)));
    s.pass_priority();
    choose(&mut s, |action| {
        matches!(
            action,
            Action::CastSpell {
                player: PlayerId(1),
                ..
            }
        )
    });
    assert!(s.choose_target(Target::StackSpell(now(&s, volley))));
    settle(&mut s);
    assert!(s.game().state.permanents[blue].is_none());
    assert!(s.game().state.permanents[red].is_some());
}

/// Dragonlord's Servant makes its controller's Dragon spells cost {1} less,
/// and no other spell.
#[test]
fn dragonlords_servant_reduces_only_dragon_spells() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_lands, force_new_card_in_hand},
        inspect::top_spell,
        play::{cast_card, castable, settle},
    };
    use managym::state::player::ManaPayment;
    let mut s = five_color_unfunded_setup(&["Dragonlord's Servant", "Shivan Dragon", "Hill Giant"]);
    force_lands(&mut s, 0, "Mountain", 5);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let dragon = force_new_card_in_hand(&mut s, 0, "Shivan Dragon");
    let giant = force_new_card_in_hand(&mut s, 0, "Hill Giant");
    assert!(
        !castable(&mut s, dragon),
        "{{4}}{{R}}{{R}} with five Mountains"
    );
    s.force_permanent_on_battlefield(0, "Dragonlord's Servant");
    assert!(castable(&mut s, dragon));
    cast_card(&mut s, dragon);
    assert_eq!(top_spell(&s).spent.total(), 5);
    settle(&mut s);
    // The {3}{R} Giant gets no reduction.
    for land in s.battlefield_permanents_named(0, "Mountain") {
        s.game_mut().state.permanents[land].as_mut().unwrap().tapped = false;
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, giant);
    assert_eq!(top_spell(&s).spent.total(), 4);
}

#[test]
fn dragonlords_servant_reduces_alternative_and_additional_generic_costs() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::top_spell,
        play::{cast_card, castable},
    };
    use managym::state::{
        ability::Condition,
        card::{AdditionalCost, AlternativeCost},
        mana::ManaCost,
        player::ManaPayment,
    };
    for kicker in [false, true] {
        let mut s = five_color_unfunded_setup(&["Dragonlord's Servant", "Shivan Dragon"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.force_permanent_on_battlefield(0, "Dragonlord's Servant");
        let dragon = force_new_card_in_hand(&mut s, 0, "Shivan Dragon");
        if kicker {
            // A purely colored baseline makes the kicker's generic part the
            // only mana the discount could remove.
            s.game_mut().state[dragon].mana_cost = Some(ManaCost::parse("{R}{R}"));
            s.game_mut().state[dragon]
                .additional_costs
                .push(AdditionalCost::Kicker(
                    managym::state::ability::PaymentCost::Mana(ManaCost::parse("{1}")),
                ));
        } else {
            s.game_mut().state[dragon]
                .alternative_costs
                .push(AlternativeCost::pay_mana(
                    ManaCost::parse("{1}{R}{R}"),
                    Condition::YourTurn,
                ));
        }
        s.set_player_mana_pool(0, "5R");
        assert!(!castable(&mut s, dragon));
        s.set_player_mana_pool(0, "RR");
        cast_card(&mut s, dragon);
        if kicker {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        }
        let spell = top_spell(&s);
        assert_eq!(spell.spent.total(), 2);
        assert_eq!(
            s.game().state[spell.object].mana_value_with_x(0),
            if kicker { 2 } else { 6 }
        );
    }
}

/// Inspiring Call draws one card for each creature its caster controls with
/// a +1/+1 counter and makes exactly those creatures indestructible.
#[test]
fn inspiring_call_draws_for_and_protects_creatures_with_counters() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::{hand, keywords},
        play::{cast, settle},
    };
    use managym::state::{card::Keyword, permanent::CounterKind};
    let mut s = five_color_setup(&["Inspiring Call", "Gray Ogre"]);
    let first = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let plain = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    for id in [first, second, theirs] {
        set_counters(&mut s, id, CounterKind::PlusOnePlusOne, 1);
    }
    let before = hand(&s, 0).len();
    cast(&mut s, "Inspiring Call");
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 2);
    for (id, protected) in [
        (first, true),
        (second, true),
        (plain, false),
        (theirs, false),
    ] {
        assert_eq!(keywords(&s, id).has(Keyword::Indestructible), protected);
    }
    set_counters(&mut s, first, CounterKind::PlusOnePlusOne, 0);
    set_counters(&mut s, plain, CounterKind::PlusOnePlusOne, 1);
    assert!(keywords(&s, first).has(Keyword::Indestructible));
    assert!(!keywords(&s, plain).has(Keyword::Indestructible));
}

#[test]
fn surrak_sums_signed_power_and_rechecks_after_targeting() {
    use crate::support::{
        game::{set_counters, until_end_of_turn},
        inspect::offered_targets,
    };
    use managym::flow::turn::StepKind;
    use managym::state::card::Keyword;
    use managym::state::{effect::Modification, game_object::Target, permanent::CounterKind};
    let name = "Surrak, the Hunt Caller";
    let mut s = five_color_setup(&[name, "Hill Giant", "Gray Ogre"]);
    let surrak = s.force_permanent_on_battlefield(0, name);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::ModifyPt {
            power: -3,
            toughness: 0,
        },
    );
    let root = s.game().clone(); // 5 + 3 - 1
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    assert!(s.game().state.stack_objects.is_empty());
    *s.game_mut() = root;
    set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 1);
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    let offered = offered_targets(&s);
    assert_eq!(offered.len(), 3);
    assert!([surrak, giant, ogre]
        .iter()
        .all(|&id| offered.contains(&Target::Permanent(id))));
    s.choose_target_named("Gray Ogre");
    let pending = s.game().clone();
    for meets in [false, true] {
        *s.game_mut() = pending.clone();
        if !meets {
            set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 0);
        }
        settle(&mut s);
        assert_eq!(
            s.game().characteristics(ogre).keywords.has(Keyword::Haste),
            meets
        );
    }
}

#[test]
fn formidable_activation_checks_power_only_when_activated() {
    use crate::support::{
        game::{set_counters, until_end_of_turn},
        inspect::{can_activate, card_of},
        play::activate,
    };
    use managym::state::{
        ability::{Effect, TriggeredAbility},
        card::{ActivatedAbilityDefinition, ActivationRestrictions},
        effect::Modification,
        permanent::CounterKind,
    };
    let name = "Surrak, the Hunt Caller";
    let mut s = five_color_setup(&[name, "Gray Ogre"]);
    let surrak = s.force_permanent_on_battlefield(0, name);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let TriggeredAbility { intervening_if, .. } = &s.game().state[card_of(&s, surrak)].abilities[0];
    let ability = ActivatedAbilityDefinition {
        restrictions: ActivationRestrictions {
            condition: intervening_if.clone().map(Box::new),
            ..Default::default()
        },
        effects: vec![Effect::gain_life(1)].into(),
        ..Default::default()
    };
    // Use the printed threshold in the activation restriction, not its trigger condition.
    until_end_of_turn(
        &mut s,
        surrak,
        Modification::GrantActivated(Box::new(ability)),
    );
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate(&s, surrak));
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, surrak, 0);
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 0);
    settle(&mut s);
    s.assert_life(0, 21);
}

#[test]
fn impact_tremors_triggers_for_each_goblin() {
    use crate::support::{
        inspect::card_of,
        play::{cast_owned, pass_until, resolve_top, spend_colorless},
    };
    use managym::agent::action::ActionSpaceKind;
    use managym::state::{
        mana::{Color, Colors},
        stack_object::StackObject,
    };
    use std::collections::HashSet;

    for (doubling_season, count) in [(false, 2), (true, 4)] {
        let mut s = five_color_setup(&["Impact Tremors", "Dragon Fodder", "Doubling Season"]);
        let tremors = s.force_permanent_on_battlefield(0, "Impact Tremors");
        s.set_player_mana_pool(0, "1R");
        if doubling_season {
            s.force_permanent_on_battlefield(0, "Doubling Season");
        }
        cast_owned(&mut s, "Dragon Fodder");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        pass_until(&mut s, ActionSpaceKind::Priority);
        let goblins = s.battlefield_permanents_named(0, "Goblin Token");
        assert_eq!(goblins.len(), count);
        assert_eq!(goblins.iter().collect::<HashSet<_>>().len(), count);
        for goblin in goblins {
            let face = s.game().characteristics(goblin);
            assert_eq!(face.pt(), (1, 1));
            assert_eq!(face.colors, Colors::from_iter([Color::Red]));
            assert_eq!(face.creature_types.listed(), ["Goblin"]);
        }
        s.assert_life(1, 20);
        let stack = s.game().state.stack_objects.clone();
        assert_eq!(stack.len(), count);
        assert!(stack
            .iter()
            .all(|item| matches!(item, StackObject::TriggeredAbility(_))
                && item.source_object() == Some(card_of(&s, tremors))));
        let mut fork = s.clone();
        resolve_top(&mut fork);
        fork.assert_life(1, 19);
        assert_eq!(fork.game().state.stack_objects, stack[..count - 1]);
        s.assert_life(1, 20);
        assert_eq!(s.game().state.stack_objects, stack);
        resolve_top(&mut s);
        s.assert_life(1, 19);
        assert_eq!(
            s.game().state.stack_objects,
            fork.game().state.stack_objects
        );
        for branch in [&mut s, &mut fork] {
            settle(branch);
            branch.assert_life(1, 20 - count as i32);
        }
    }
}

#[test]
fn impact_tremors_sees_creatures_entering_in_its_own_batch() {
    let mut s = five_color_setup(&["Genesis Wave", "Impact Tremors", "Gray Ogre"]);
    crate::resolve_genesis_wave_into(&mut s, &["Impact Tremors", "Gray Ogre", "Gray Ogre"], 3);
    s.assert_life(1, 18);
}

#[test]
fn foundations_5e_seismic_rupture() {
    use crate::support::game::{five_color_setup, until_end_of_turn};
    use crate::support::inspect::{card_of, permanent, zone_of};
    use crate::support::play::{cast, settle};
    use managym::state::card::{Keyword, Keywords};
    use managym::state::effect::Modification;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Seismic Rupture", "Gray Ogre", "Hill Giant", "Wind Drake"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let drake = s.force_permanent_on_battlefield(1, "Wind Drake");
    // A creature that gained flying is a creature with flying.
    let lifted = s.force_permanent_on_battlefield(1, "Gray Ogre");
    until_end_of_turn(
        &mut s,
        lifted,
        Modification::AddKeywords(Keywords::of(&[Keyword::Flying])),
    );
    let ogre_card = card_of(&s, ogre);
    cast(&mut s, "Seismic Rupture");
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Graveyard));
    assert_eq!(permanent(&s, giant).damage, 2);
    assert_eq!(permanent(&s, drake).damage, 0);
    assert_eq!(permanent(&s, lifted).damage, 0);
}

#[test]
fn savage_ventmaw_mana_survives_until_cleanup() {
    use crate::support::game::{clear_summoning_sickness, five_color_unfunded_setup};
    use crate::support::inspect::offer_labels;
    use crate::support::play::{attack_with, cast, settle};
    use managym::agent::action::Action;
    use managym::agent::observation::Observation;
    use managym::flow::turn::StepKind;
    use managym::state::game_object::{PlayerId, Target};
    use managym::state::mana::{Mana, ManaExpiry};

    let mut s = five_color_unfunded_setup(&["Savage Ventmaw", "Lightning Bolt"]);
    let ventmaw = s.force_permanent_on_battlefield(0, "Savage Ventmaw");
    clear_summoning_sickness(&mut s, ventmaw);
    s.advance_to_step(StepKind::DeclareAttackers);
    attack_with(&mut s, ventmaw);
    settle(&mut s);

    // Ordinary mana added now empties at step end; Ventmaw's RRRGGG survives.
    s.game_mut().state.players[0]
        .mana_pool
        .add(&Mana::parse("U"), None);
    let obs = Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(obs.agent.combat_mana, 0);
    assert_eq!(obs.agent.pooled_mana_classes.len(), 1);
    assert!(!obs.agent.pooled_mana_classes[0].combat);
    assert_eq!(obs.agent.pooled_mana_classes[0].expiry, "end_of_turn");

    // Payment preview reports `expiry: "end_of_turn"` for Ventmaw's floating mana.
    let mut preview_fork = s.clone();
    preview_fork.force_card_in_hand(0, "Lightning Bolt");
    preview_fork.game_mut().scenario_refresh_priority().unwrap();
    let bolt_index = preview_fork
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::CastSpell { .. }))
        .unwrap();
    let frame = preview_fork.game().semantic_decision_frame().unwrap();
    let preview = preview_fork
        .game()
        .payment_preview(PlayerId(0), frame.revision, &frame.fingerprint, bolt_index)
        .unwrap();
    let after_prod = preview.pool_after_production.unwrap();
    assert_eq!(after_prod.classes.len(), 1);
    assert!(!after_prod.classes[0].combat);
    assert_eq!(after_prod.classes[0].expiry, "end_of_turn");

    // Spending choices distinguish Step, EndOfCombat, and EndOfTurn mana.
    let mut spend_fork = preview_fork;
    spend_fork.game_mut().state.players[0]
        .mana_pool
        .add(&Mana::parse("R"), None);
    spend_fork.game_mut().state.players[0]
        .mana_pool
        .add(&Mana::parse("R").with_expiry(ManaExpiry::EndOfCombat), None);
    spend_fork.game_mut().scenario_refresh_priority().unwrap();
    cast(&mut spend_fork, "Lightning Bolt");
    assert!(spend_fork.choose_target(Target::Player(PlayerId(1))));
    let labels = offer_labels(&spend_fork);
    assert!(
        labels.iter().any(|l| l.contains("expires at step end")),
        "expected step-end spend label in {labels:?}"
    );
    assert!(
        labels
            .iter()
            .any(|l| l.contains("expires at end of combat")),
        "expected end-of-combat spend label in {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l.contains("expires at end of turn")),
        "expected end-of-turn spend label in {labels:?}"
    );

    let object = crate::support::inspect::card_of(&s, ventmaw);
    crate::support::game::move_card(&mut s, object, managym::state::zone::ZoneType::Hand);
    s.advance_to_step(StepKind::PostcombatMain);
    let pool = &s.game().state.players[0].mana_pool;
    assert_eq!(pool.total(), 6);
    assert_eq!(pool.unrestricted_colors(), [0, 0, 0, 3, 3, 0]);

    // Empties at cleanup (next turn has 0 mana).
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
}

#[test]
fn clone_legion_copies_enter_before_essence_can_replace_the_others() {
    let mut s = five_color_setup(&["Clone Legion", "Gray Ogre", "Essence of the Wild"]);
    s.force_permanent_on_battlefield(1, "Essence of the Wild");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Clone Legion");
    target_opponent(&mut s);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Essence of the Wild")
            .len(),
        1
    );
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}

/// 2 damage on one target, or 1 on each of two; a lost target's damage is not
/// moved to the other (CR 601.2d, 608.2b).
#[test]
fn twin_bolt_divides_two_damage_and_keeps_the_division() {
    for (targets, lose_one) in [(1, false), (2, false), (2, true)] {
        let mut s = five_color_setup(&["Twin Bolt", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        cast(&mut s, "Twin Bolt");
        target_opponent(&mut s);
        if targets == 2 {
            choose(
                &mut s,
                |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == giant),
            );
        } else {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        spend_colorless(&mut s);
        if lose_one {
            let card = card_of(&s, giant);
            move_card(&mut s, card, ZoneType::Graveyard);
        }
        settle(&mut s);
        s.assert_life(1, if targets == 2 { 19 } else { 18 });
        if !lose_one {
            let damage = s.game().state.permanents[giant].as_ref().unwrap().damage;
            assert_eq!(damage, i32::from(targets == 2));
        }
    }
}

/// Two distinct bullets chosen at cast, each with its own target (CR 700.2,
/// 601.2c): the creature card returns to its owner's hand and 2 damage hits a
/// player; bullets with no legal target are not offered.
#[test]
fn kolaghans_command_resolves_both_chosen_bullets() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, choose_mode, resolve_everything},
    };
    use managym::agent::action::ActionSpaceKind;

    let mut s = five_color_setup(&["Kolaghan's Command", "Gray Ogre"]);
    let ogre = crate::support::game::plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let card = force_new_card_in_hand(&mut s, 0, "Kolaghan's Command");
    cast_card(&mut s, card);
    assert!(
        !s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::ChooseMode { mode: 2, .. })),
        "no artifact to destroy"
    );
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 3);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(
        crate::support::inspect::zone_of(&s, ogre),
        Some(ZoneType::Hand)
    );
    s.assert_life(1, 18);
}

/// CR 608.2b: when one bullet's target is illegal on resolution, the other
/// bullet still resolves with its own legal target.
#[test]
fn kolaghans_command_resolves_the_legal_bullet_when_the_other_target_is_gone() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, choose_mode, resolve_everything},
    };

    let mut s = five_color_setup(&["Kolaghan's Command", "Gray Ogre"]);
    let ogre = crate::support::game::plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let card = force_new_card_in_hand(&mut s, 0, "Kolaghan's Command");
    cast_card(&mut s, card);
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 3);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    move_card(&mut s, ogre, ZoneType::Exile);
    resolve_everything(&mut s);
    assert_ne!(
        crate::support::inspect::zone_of(&s, ogre),
        Some(ZoneType::Hand)
    );
    s.assert_life(1, 18);
}

/// CR 707.10c: a copy of a modal Command keeps the chosen modes, and its
/// controller chooses new targets for each of them.
#[test]
fn kolaghans_command_copy_keeps_the_modes_and_chooses_new_targets() {
    use crate::support::{
        game::{force_new_card_in_hand, plant_in_graveyard},
        inspect::{top_spell, zone_of},
        play::{cast_card, choose_mode, resolve_everything, resolve_top},
    };

    let mut s = five_color_setup(&["Kolaghan's Command", "Fork", "Gray Ogre", "Runeclaw Bear"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let bear = plant_in_graveyard(&mut s, 0, "Runeclaw Bear");
    let card = force_new_card_in_hand(&mut s, 0, "Kolaghan's Command");
    cast_card(&mut s, card);
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 3);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    let command = s.game().state.stack_objects.last().unwrap().as_target();
    s.set_player_mana_pool(0, "RR");
    cast(&mut s, "Fork");
    assert!(s.choose_target(command));
    resolve_top(&mut s);
    assert!(s.choose_target(Target::GraveyardCard(bear)));
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    assert_eq!(top_spell(&s).bound.chosen_modes().as_slice(), [0, 3]);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, bear), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
    s.assert_life(0, 18);
    s.assert_life(1, 18);
}

/// CR 608.2b: when every chosen bullet's target is illegal the whole spell is
/// removed from the stack and none of its effects happen.
#[test]
fn kolaghans_command_fizzles_when_every_target_is_gone() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, choose_mode, resolve_everything},
    };

    let mut s = five_color_setup(&["Kolaghan's Command", "Gray Ogre"]);
    let ogre = crate::support::game::plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let foe_card = card_of(&s, foe);
    let card = force_new_card_in_hand(&mut s, 0, "Kolaghan's Command");
    cast_card(&mut s, card);
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 3);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    assert!(s.choose_target(Target::Permanent(foe)));
    spend_colorless(&mut s);
    move_card(&mut s, ogre, ZoneType::Exile);
    move_card(&mut s, foe_card, ZoneType::Exile);
    resolve_everything(&mut s);
    assert_eq!(
        crate::support::inspect::zone_of(&s, ogre),
        Some(ZoneType::Exile)
    );
    assert_eq!(
        crate::support::inspect::zone_of(&s, card),
        Some(ZoneType::Graveyard)
    );
    s.assert_life(1, 20);
    s.assert_life(0, 20);
}

/// The bullets the caster may still choose.
fn offered_modes(s: &crate::support::game::Scenario) -> Vec<usize> {
    use managym::agent::action::Action;
    s.action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::ChooseMode { mode, .. } => Some(*mode),
            _ => None,
        })
        .collect()
}

/// Dromoka's Command's first bullet (CR 115.1, 615.1): damage from the targeted
/// instant is prevented while a later, unrelated source still damages, and the
/// +1/+1 counter bullet resolves alongside it.
#[test]
fn dromokas_command_prevents_all_damage_from_only_the_targeted_spell() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::counters,
        play::{cast_card, choose_mode, resolve_everything},
    };

    let mut s = five_color_setup(&["Dromoka's Command", "Lightning Bolt", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    spend_colorless(&mut s);
    let bolt = s.game().state.stack_objects.last().unwrap().as_target();
    let card = force_new_card_in_hand(&mut s, 0, "Dromoka's Command");
    cast_card(&mut s, card);
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 2);
    assert!(s.choose_target(bolt));
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_everything(&mut s);
    s.assert_life(1, 20);
    assert_eq!(counters(&s, ogre), 1);
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    s.assert_life(1, 17);
}

/// CR 608.2b: when the targeted spell is gone the first bullet does nothing, no
/// prevention is installed, and the other bullet still resolves.
#[test]
fn dromokas_command_with_a_gone_spell_installs_no_prevention() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::counters,
        play::{cast_card, choose_mode, resolve_everything},
    };

    let mut s = five_color_setup(&["Dromoka's Command", "Lightning Bolt", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    spend_colorless(&mut s);
    let bolt = s.game().state.stack_objects.last().unwrap().as_target();
    let Target::StackSpell(bolt_object) = bolt else {
        panic!("bolt is a spell")
    };
    let card = force_new_card_in_hand(&mut s, 0, "Dromoka's Command");
    cast_card(&mut s, card);
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 2);
    assert!(s.choose_target(bolt));
    assert!(s.choose_target(Target::Permanent(ogre)));
    // Remove the Bolt under the Command, as a counterspell would.
    move_card(&mut s, bolt_object, ZoneType::Graveyard);
    resolve_everything(&mut s);
    assert_eq!(counters(&s, ogre), 1);
    s.assert_life(1, 20);
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    s.assert_life(1, 17);
}

/// Ruling 2015-02-25: bullets resolve in printed order, so the counter lands
/// before the fight, and damage dealt by creatures is not prevented.
#[test]
fn dromokas_command_counter_precedes_the_fight_and_fight_damage_is_unprevented() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, choose_mode, resolve_everything},
    };

    let mut s = five_color_setup(&["Dromoka's Command", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = force_new_card_in_hand(&mut s, 0, "Dromoka's Command");
    cast_card(&mut s, card);
    choose_mode(&mut s, 2);
    choose_mode(&mut s, 3);
    assert!(s.choose_target(Target::Permanent(mine)));
    assert!(s.choose_target(Target::Permanent(mine)));
    assert!(s.choose_target(Target::Permanent(foe)));
    resolve_everything(&mut s);
    assert!(s.game().state.permanents[mine].is_some(), "3/3 survives");
    assert!(s.game().state.permanents[foe].is_none(), "foe took 3");
}

/// Ruling 2015-02-25 (a84ee3e329c0): the first bullet stops damage dealt by
/// the targeted spell, but not damage creatures deal in a fight. Targeting a
/// fight spell (Bushwhack's second bullet) shields nothing the fighters deal.
#[test]
fn dromokas_command_prevention_leaves_fight_damage_alone() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, choose_mode, resolve_everything},
    };

    let mut s = five_color_setup(&["Dromoka's Command", "Bushwhack", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Bushwhack");
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::Permanent(mine)));
    assert!(s.choose_target(Target::Permanent(foe)));
    spend_colorless(&mut s);
    let bushwhack = s.game().state.stack_objects.last().unwrap().as_target();
    let card = force_new_card_in_hand(&mut s, 0, "Dromoka's Command");
    cast_card(&mut s, card);
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 2);
    assert!(s.choose_target(bushwhack));
    assert!(s.choose_target(Target::Permanent(mine)));
    resolve_everything(&mut s);
    assert!(
        s.game().state.permanents[foe].is_none(),
        "fight damage kills"
    );
    // The counter bullet made the fighter 3/3, so it survives the foe's 2.
    assert!(s.game().state.permanents[mine].is_some());
    assert_eq!(s.game().state.permanents[mine].as_ref().unwrap().damage, 2);
}

/// CR 615.1, Phase `source_scoped_shield_only_prevents_chosen_spell_not_other_sources`:
/// the shield covers every recipient of the targeted sweep (both players'
/// creatures) and nothing else: a later, unrelated Lightning Bolt still kills.
#[test]
fn dromokas_command_prevents_a_sweep_for_every_recipient_but_not_other_sources() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, choose_mode, resolve_everything},
    };

    let mut s = five_color_setup(&[
        "Dromoka's Command",
        "Lightning Bolt",
        "Seismic Rupture",
        "Gray Ogre",
    ]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Seismic Rupture");
    spend_colorless(&mut s);
    let rupture = s.game().state.stack_objects.last().unwrap().as_target();
    let card = force_new_card_in_hand(&mut s, 0, "Dromoka's Command");
    cast_card(&mut s, card);
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 2);
    assert!(s.choose_target(rupture));
    assert!(s.choose_target(Target::Permanent(mine)));
    resolve_everything(&mut s);
    assert!(s.game().state.permanents[foe].is_some(), "foe's creature");
    assert!(
        s.game().state.permanents[mine].is_some(),
        "and mine, shielded"
    );
    assert_eq!(
        s.game().state.permanents[mine].as_ref().unwrap().damage,
        0,
        "buffed 3/3 took no sweep damage"
    );
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(foe)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert!(
        s.game().state.permanents[foe].is_none(),
        "unrelated Bolt kills"
    );
}

/// CR 615.1: the exact-source shield leaves an unrelated damage source alone:
/// Seismic Rupture still damages creatures after Dromoka's Command shields
/// Lightning Bolt.
#[test]
fn dromokas_command_prevention_leaves_an_unrelated_sweep_unprevented() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, choose_mode, resolve_everything},
    };

    let mut s = five_color_setup(&[
        "Dromoka's Command",
        "Lightning Bolt",
        "Seismic Rupture",
        "Gray Ogre",
    ]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    spend_colorless(&mut s);
    let bolt = s.game().state.stack_objects.last().unwrap().as_target();
    let card = force_new_card_in_hand(&mut s, 0, "Dromoka's Command");
    cast_card(&mut s, card);
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 2);
    assert!(s.choose_target(bolt));
    assert!(s.choose_target(Target::Permanent(mine)));
    resolve_everything(&mut s);
    s.assert_life(1, 20);
    cast(&mut s, "Seismic Rupture");
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert!(s.game().state.permanents[foe].is_none(), "sweep deals 2");
}

/// CR 615.1: the prevention covers damage to permanents, not only players.
#[test]
fn dromokas_command_prevents_the_targeted_spells_damage_to_a_creature() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, choose_mode, resolve_everything},
    };

    let mut s = five_color_setup(&["Dromoka's Command", "Lightning Bolt", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(foe)));
    spend_colorless(&mut s);
    let bolt = s.game().state.stack_objects.last().unwrap().as_target();
    let card = force_new_card_in_hand(&mut s, 0, "Dromoka's Command");
    cast_card(&mut s, card);
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 2);
    assert!(s.choose_target(bolt));
    assert!(s.choose_target(Target::Permanent(mine)));
    resolve_everything(&mut s);
    assert!(
        s.game().state.permanents[foe].is_some(),
        "bolt damage prevented"
    );
}

/// Ruling 2015-02-25 (ef885e29ed03): the sacrifice bullet may target a player
/// who controls no enchantment.
#[test]
fn dromokas_command_sacrifice_may_target_a_player_without_enchantments() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::counters,
        play::{cast_card, choose_mode, resolve_everything},
    };

    let mut s = five_color_setup(&["Dromoka's Command", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = force_new_card_in_hand(&mut s, 0, "Dromoka's Command");
    cast_card(&mut s, card);
    choose_mode(&mut s, 1);
    choose_mode(&mut s, 2);
    target_opponent(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_everything(&mut s);
    assert_eq!(counters(&s, ogre), 1);
}

/// Ruling 2015-02-25 (48d828cc0186): two different bullets are chosen as the
/// spell is cast, and only bullets with legal targets are offered.
#[test]
fn dromokas_command_offers_two_different_bullets_with_legal_targets() {
    use crate::support::{game::force_new_card_in_hand, play::cast_card};

    let mut s = five_color_setup(&["Dromoka's Command", "Gray Ogre"]);
    let card = force_new_card_in_hand(&mut s, 0, "Dromoka's Command");
    // Only the sacrifice bullet has a legal target, so two bullets cannot be chosen.
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| format!("{a:?}").contains("Dromoka")));
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast_card(&mut s, card);
    let first = offered_modes(&s);
    assert!(first.contains(&1) && !first.contains(&0) && !first.contains(&3));
    crate::support::play::choose_mode(&mut s, 1);
    assert_eq!(offered_modes(&s), [2]);
}

/// Ruling 2015-02-25 (5dbfa68bd1bc, ae96c1e4d3ef): a copy keeps the chosen
/// bullets and takes new targets; bullets resolve in printed order.
#[test]
fn dromokas_command_copy_keeps_the_bullets_and_chooses_new_targets() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{counters, top_spell},
        play::{cast_card, choose_mode, resolve_everything, resolve_top},
    };

    let mut s = five_color_setup(&["Dromoka's Command", "Fork", "Gray Ogre", "Runeclaw Bear"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let bear = s.force_permanent_on_battlefield(0, "Runeclaw Bear");
    let card = force_new_card_in_hand(&mut s, 0, "Dromoka's Command");
    cast_card(&mut s, card);
    choose_mode(&mut s, 1);
    choose_mode(&mut s, 2);
    target_opponent(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    let command = s.game().state.stack_objects.last().unwrap().as_target();
    s.set_player_mana_pool(0, "RR");
    cast(&mut s, "Fork");
    assert!(s.choose_target(command));
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    assert!(s.choose_target(Target::Permanent(bear)));
    assert_eq!(top_spell(&s).bound.chosen_modes().as_slice(), [1, 2]);
    resolve_everything(&mut s);
    assert_eq!(counters(&s, ogre), 1);
    assert_eq!(counters(&s, bear), 1);
}

/// Ruling 2015-02-25 (68b7ced6e41e): one legal target keeps the spell
/// resolving for that bullet; none removes the whole spell.
#[test]
fn dromokas_command_partial_and_total_illegal_targets() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::counters,
        play::{cast_card, choose_mode, resolve_everything},
    };

    for gone in [1, 3] {
        let mut s = five_color_setup(&["Dromoka's Command", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = force_new_card_in_hand(&mut s, 0, "Dromoka's Command");
        cast_card(&mut s, card);
        choose_mode(&mut s, 2);
        choose_mode(&mut s, 3);
        assert!(s.choose_target(Target::Permanent(mine)));
        assert!(s.choose_target(Target::Permanent(mine)));
        assert!(s.choose_target(Target::Permanent(foe)));
        let foe_card = card_of(&s, foe);
        move_card(&mut s, foe_card, ZoneType::Graveyard);
        if gone == 3 {
            let mine_card = card_of(&s, mine);
            move_card(&mut s, mine_card, ZoneType::Graveyard);
        }
        resolve_everything(&mut s);
        if gone == 1 {
            assert_eq!(counters(&s, mine), 1, "the counter bullet still resolves");
        } else {
            assert!(s.game().state.permanents[mine].is_none());
        }
    }
}

/// XMage `DeflectingPalmTest::testPreventDamageWithDromokasCommand`: the first
/// bullet targets Deflecting Palm itself, so Palm still stops the Bolt but its
/// retaliatory damage (dealt by Palm) is prevented.
#[test]
fn dromokas_command_prevents_the_damage_deflecting_palm_deals_later() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::top_spell,
        play::{cast_card, choose_mode, select_card},
    };
    use managym::agent::action::ActionSpaceKind;

    let mut s = five_color_setup(&["Dromoka's Command", "Deflecting Palm", "Lightning Bolt"]);
    let bolt = cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    s.pass_priority();
    let palm_card = force_new_card_in_hand(&mut s, 1, "Deflecting Palm");
    s.set_player_mana_pool(1, "RW");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, palm_card);
    let palm = top_spell(&s).object;
    s.pass_priority();
    let command = force_new_card_in_hand(&mut s, 0, "Dromoka's Command");
    s.set_player_mana_pool(0, "WG");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, command);
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::StackSpell(palm)));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    s.advance_until(
        |s| s.action_space().kind == ActionSpaceKind::LookAndSelect,
        "no source choice".into(),
    );
    select_card(&mut s, bolt);
    settle(&mut s);
    s.assert_life(1, 20);
    s.assert_life(0, 20);
}

/// CR 615.12: damage that can't be prevented ignores a prevention effect, so
/// Bonecrusher Giant's Stomp still damages after Dromoka's Command targets it.
#[test]
fn dromokas_command_cannot_prevent_stomp_damage() {
    use crate::support::{
        game::{force_new_card_in_hand, move_to_hand},
        inspect::top_spell,
        play::{cast_card, cast_profile, choose_mode, pay_rest},
    };
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&["Dromoka's Command", "Bonecrusher Giant"]);
    let stomp_card = move_to_hand(&mut s, "Bonecrusher Giant");
    cast_profile(&mut s, stomp_card, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pay_rest(&mut s);
    let stomp = top_spell(&s).object;
    let command = force_new_card_in_hand(&mut s, 0, "Dromoka's Command");
    cast_card(&mut s, command);
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::StackSpell(stomp)));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, 18);
}

#[test]
fn epic_confrontation_pumps_then_fights() {
    use crate::support::{game::five_color_setup, inspect::permanent_of};
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Epic Confrontation", "Gray Ogre", "Bear Cub"]);
    s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Bear Cub");
    cast(&mut s, "Epic Confrontation");
    assert!(s.choose_target(Target::Permanent(mine)));
    assert!(s.choose_target(Target::Permanent(theirs)));
    settle(&mut s);
    // 3/4 Ogre deals 3 to the 2/2 Bear; the Bear deals 2 to the Ogre.
    assert!(s.game().state.permanents[theirs].is_none());
    assert!(s.game().state.permanents[mine].is_some());
    let _ = permanent_of;
}

#[test]
fn epic_confrontation_needs_both_a_mine_and_a_theirs_target_to_be_cast() {
    use crate::support::{game::five_color_setup, inspect::find_owned_card};
    let mut s = five_color_setup(&["Epic Confrontation", "Gray Ogre"]);
    s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let spell = find_owned_card(&s, 0, "Epic Confrontation");
    assert!(!crate::support::play::castable(&mut s, spell));
}

/// If either target is illegal on resolution, neither creature fights; the
/// pump applies only while the creature you control is still a legal target.
#[test]
fn epic_confrontation_with_an_illegal_target_never_fights() {
    use crate::support::{game::five_color_setup, inspect::pt_modifications};
    use managym::state::{game_object::Target, zone::ZoneType};
    for lose_mine in [true, false] {
        let mut s = five_color_setup(&["Epic Confrontation", "Gray Ogre", "Bear Cub"]);
        s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Bear Cub");
        cast(&mut s, "Epic Confrontation");
        assert!(s.choose_target(Target::Permanent(mine)));
        assert!(s.choose_target(Target::Permanent(theirs)));
        let gone = if lose_mine { mine } else { theirs };
        let object = s.game().state.permanents[gone].as_ref().unwrap().object;
        crate::support::game::move_card(&mut s, object, ZoneType::Graveyard);
        settle(&mut s);
        if lose_mine {
            assert!(s.game().state.permanents[theirs].is_some());
        } else {
            assert!(s.game().state.permanents[mine].is_some());
            assert_eq!(pt_modifications(&s, mine), (1, 2));
        }
    }
}
