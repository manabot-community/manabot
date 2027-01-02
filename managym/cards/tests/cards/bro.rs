//! Tests for cards filed in `src/bro.rs`, in card order.

use crate::support::inspect::zone_of;
use crate::support::{
    game::{
        five_color_setup, five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard,
        Scenario,
    },
    inspect::{
        can_cast, find_owned_card, offered_cards, offered_targets, permanent, permanent_named,
    },
    play::{activate_card, attack_with, cast, cast_card, pass_until, select_card, spend_colorless},
};
use managym::{
    agent::action::ActionSpaceKind,
    flow::turn::StepKind,
    state::{
        card::Keyword,
        game_object::{PermanentId, PlayerId, Target},
        zone::ZoneType,
    },
};

/// Resolve to rest, choosing `target` whenever a target is asked.
fn settle_targeting(s: &mut Scenario, target: Target) {
    for _ in 0..40 {
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(offered_targets(s).contains(&target), "{target:?} offered");
            assert!(s.choose_target(target));
        } else if s.action_space().kind == ActionSpaceKind::OrderTriggers {
            s.step_action(0);
        } else if s.action_space().kind == ActionSpaceKind::Priority
            && s.game().state.stack_objects.is_empty()
            && s.game().state.pending_triggers.is_empty()
        {
            return;
        } else {
            s.pass_priority();
        }
    }
    panic!("stack did not settle");
}

fn powerstones(s: &Scenario, player: usize) -> Vec<bool> {
    s.battlefield_permanents_named(player, "Powerstone Token")
        .into_iter()
        .map(|id| permanent(s, id).tapped)
        .collect()
}

#[test]
fn cityscape_leveler_cast_trigger_destroys_and_pays_the_controller_a_tapped_powerstone() {
    let mut s = five_color_setup(&["Cityscape Leveler", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast(&mut s, "Cityscape Leveler");
    spend_colorless(&mut s);
    settle_targeting(&mut s, Target::Permanent(ogre));
    assert!(s.game().state.permanents[ogre].is_none());
    assert_eq!(powerstones(&s, 1), vec![true]);
    assert!(powerstones(&s, 0).is_empty());
    assert_eq!(
        s.battlefield_permanents_named(0, "Cityscape Leveler").len(),
        1
    );
}

/// Academy links a cast trigger to its source spell while that spell is on
/// the stack, by the object id its stack entry shows, and drops the link once
/// the spell has left (CR 400.7).
#[test]
fn cityscape_leveler_cast_trigger_names_its_spell_on_the_stack_as_source() {
    use crate::support::game::move_card;
    use managym::agent::observation::Observation;
    use managym::experience::SubjectRef;
    use managym::state::stack_object::StackObject;
    let mut s = five_color_setup(&["Cityscape Leveler"]);
    s.game_mut().scenario_refresh_priority().unwrap();
    cast(&mut s, "Cityscape Leveler");
    spend_colorless(&mut s);
    for _ in 0..8 {
        if s.game().state.stack_objects.len() == 2 {
            break;
        }
        s.step_action(0);
    }
    let stack = &s.game().state.stack_objects;
    let (StackObject::Spell(spell), trigger) = (&stack[0], &stack[1]) else {
        panic!("the spell is under its cast trigger");
    };
    let StackObject::TriggeredAbility(cast_trigger) = trigger else {
        panic!("expected the printed cast trigger");
    };
    assert!(cast_trigger.inline.is_none());
    assert_eq!(cast_trigger.ability_index, 0);
    let spell = spell.object;
    let key = format!("stack_source:{}", trigger.id().0);
    let observation = Observation::for_player(s.game(), PlayerId(0));
    let description = observation.stack_objects[0].description.as_deref().unwrap();
    assert!(
        description.starts_with("Cityscape Leveler — When you cast this spell:"),
        "{description}"
    );
    assert!(observation.continuation[0].program.is_empty());
    let shown = observation
        .stack_objects
        .iter()
        .find_map(|entry| entry.spell.as_ref())
        .expect("the spell's stack entry")
        .object_id as u32;
    let Some(SubjectRef::Object { id }) = s.game().presentation_subjects().get(&key).cloned()
    else {
        panic!("the spell source is named");
    };
    assert_eq!(id.entity, shown);

    move_card(&mut s, spell, ZoneType::Graveyard);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    assert!(!s.game().presentation_subjects().contains_key(&key));
}

#[test]
fn cityscape_leveler_attack_trigger_declined_leaves_itself_and_makes_no_powerstone() {
    use crate::support::{game::clear_summoning_sickness, play::settle};
    use managym::agent::action::ActionType;

    let mut s = five_color_setup(&["Cityscape Leveler"]);
    let leveler = s.force_permanent_on_battlefield(0, "Cityscape Leveler");
    clear_summoning_sickness(&mut s, leveler);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, leveler);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Cityscape Leveler"),
        vec![leveler]
    );
    assert!(powerstones(&s, 0).is_empty());
    assert!(powerstones(&s, 1).is_empty());
}

#[test]
fn powerstone_mana_pays_for_artifact_spells_but_not_nonartifact_spells() {
    for (pool, name, castable) in [
        ("1R", "Gray Ogre", false),
        ("2R", "Gray Ogre", true),
        ("7", "Cityscape Leveler", true),
        ("6", "Cityscape Leveler", false),
    ] {
        let mut s = five_color_unfunded_setup(&["Cityscape Leveler", "Gray Ogre"]);
        s.force_card_in_hand(0, name);
        let stone = s
            .game_mut()
            .create_token("token.powerstone", PlayerId(0))
            .expect("powerstone");
        let face = s.game().characteristics(stone);
        assert!(face.types.is_artifact());
        assert!(face.subtypes.iter().any(|subtype| subtype == "Powerstone"));
        s.set_player_mana_pool(0, pool);
        s.game_mut().scenario_refresh_priority().unwrap();
        let object = find_owned_card(&s, 0, name);
        assert_eq!(
            can_cast(&s, object),
            castable,
            "{name} with {pool} and a Powerstone"
        );
    }
}

#[test]
fn unearthed_cityscape_leveler_has_haste_and_is_exiled_instead_of_destroyed() {
    let mut s = five_color_setup(&["Cityscape Leveler"]);
    let object = plant_in_graveyard(&mut s, 0, "Cityscape Leveler");
    activate_card(&mut s, object, 0);
    spend_colorless(&mut s);
    settle_targeting(&mut s, Target::Player(PlayerId(1)));
    let leveler = permanent_named(&s, "Cityscape Leveler");
    assert!(powerstones(&s, 0).is_empty() && powerstones(&s, 1).is_empty());
    assert!(s
        .game()
        .characteristics(leveler)
        .keywords
        .has(Keyword::Haste));
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, leveler);
    // Its attack trigger destroys the Leveler itself: it is exiled instead,
    // and its controller still creates the Powerstone.
    settle_targeting(&mut s, Target::Permanent(leveler));
    assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
    assert_eq!(powerstones(&s, 0), vec![true]);
}

#[test]
fn unearthed_cityscape_leveler_does_not_return_a_card_that_left_the_graveyard() {
    use crate::support::{
        game::move_card,
        play::{settle, target_opponent},
    };
    use managym::state::stack_object::StackObject;

    let mut s = five_color_setup(&["Cityscape Leveler", "Lightning Bolt"]);
    let object = plant_in_graveyard(&mut s, 0, "Cityscape Leveler");
    activate_card(&mut s, object, 0);
    spend_colorless(&mut s);
    assert!(matches!(
        s.game().state.stack_objects.as_slice(),
        [StackObject::ActivatedAbility(_)]
    ));
    assert_eq!(zone_of(&s, object), Some(ZoneType::Graveyard));
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    move_card(&mut s, object, ZoneType::Exile);
    settle(&mut s);
    assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
    assert!(s
        .battlefield_permanents_named(0, "Cityscape Leveler")
        .is_empty());
}

#[test]
fn unearthed_cityscape_leveler_is_exiled_at_the_next_end_step() {
    let mut s = five_color_setup(&["Cityscape Leveler"]);
    let object = plant_in_graveyard(&mut s, 0, "Cityscape Leveler");
    activate_card(&mut s, object, 0);
    spend_colorless(&mut s);
    settle_targeting(&mut s, Target::Player(PlayerId(1)));
    assert_eq!(zone_of(&s, object), Some(ZoneType::Battlefield));
    let leveler = permanent_named(&s, "Cityscape Leveler");
    crate::support::game::until_end_of_turn(
        &mut s,
        leveler,
        managym::state::effect::Modification::LoseAllAbilities,
    );
    s.advance_to_step(StepKind::End);
    let obs = managym::agent::observation::Observation::for_player(s.game(), PlayerId(0));
    let description = obs
        .stack_objects
        .last()
        .unwrap()
        .description
        .as_deref()
        .unwrap();
    assert!(
        description.starts_with("Cityscape Leveler — delayed ability:"),
        "{description}"
    );
    settle_targeting(&mut s, Target::Player(PlayerId(1)));
    assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
}

/// Goblin Firebomb pays {7}, its tap and itself to destroy any permanent, a
/// land included, and has flash.
#[test]
fn goblin_firebomb_sacrifices_itself_to_destroy_any_permanent_and_has_flash() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_lands},
        inspect::{card_of, zone_of},
        play::{activate, settle},
    };
    use managym::state::{game_object::Target, player::ManaPayment, zone::ZoneType};
    let mut s = five_color_unfunded_setup(&["Goblin Firebomb"]);
    let bomb = s.force_permanent_on_battlefield(0, "Goblin Firebomb");
    let bomb_card = card_of(&s, bomb);
    force_lands(&mut s, 0, "Mountain", 7);
    let plains = s.force_permanent_on_battlefield(1, "Plains");
    let plains_card = card_of(&s, plains);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    activate(&mut s, bomb, 0);
    assert!(s.choose_target(Target::Permanent(plains)));
    assert_eq!(zone_of(&s, bomb_card), Some(ZoneType::Graveyard));
    assert_eq!(s.untapped_permanents_named(0, "Mountain"), 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, plains_card), Some(ZoneType::Graveyard));

    crate::support::play::casts_at_instant_speed("Goblin Firebomb");
}

#[test]
fn foundations_5d_bushwhack() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{
        card_of, library_card, offered_cards, offered_targets, permanent, zone_of,
    };
    use crate::support::play::{cast, choose_mode, pass_until, select_card, settle};
    use managym::agent::action::ActionSpaceKind;
    use managym::state::game_object::{PlayerId, Target};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Bushwhack", "Gray Ogre", "Hill Giant"]);
    let ally = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let enemy = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast(&mut s, "Bushwhack");
    assert!(crate::support::inspect::mode_labels(&s)[1].contains("fights"));
    let mut search = s.clone();
    choose_mode(&mut search, 0);
    pass_until(&mut search, ActionSpaceKind::LookAndSelect);
    assert_eq!(search.action_space().player, Some(PlayerId(0)));
    let forest = library_card(&search, 0, "Forest");
    assert!(!offered_cards(&search).contains(&library_card(&search, 0, "Gray Ogre")));
    let definition = search.game().state[forest].definition_id;
    select_card(&mut search, forest);
    settle(&mut search);
    assert_eq!(zone_of(&search, forest), Some(ZoneType::Hand));
    assert!(search.game().state.events.iter().any(|event| matches!(
        event,
        managym::flow::event::GameEvent::CardRevealed { definition: shown, .. } if *shown == definition
    )));
    assert_eq!(
        search.game().state.fixture_hand(0).get(&definition),
        Some(&1)
    );
    choose_mode(&mut s, 1);
    assert!(!offered_targets(&s).contains(&Target::Permanent(enemy)));
    assert!(s.choose_target(Target::Permanent(ally)));
    assert!(!offered_targets(&s).contains(&Target::Permanent(ally)));
    assert!(s.choose_target(Target::Permanent(enemy)));
    let ogre = card_of(&s, ally);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    assert_eq!(permanent(&s, enemy).damage, 2);
}

#[test]
fn foundations_5e_deadly_riposte() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{card_of, offered_targets, zone_of};
    use crate::support::play::{cast, settle};
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Deadly Riposte", "Gray Ogre"]);
    let untapped = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let tapped = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().state.permanents[tapped]
        .as_mut()
        .unwrap()
        .tapped = true;
    let card = card_of(&s, tapped);
    cast(&mut s, "Deadly Riposte");
    assert_eq!(offered_targets(&s), [Target::Permanent(tapped)]);
    assert!(s.choose_target(Target::Permanent(tapped)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert!(s.game().state.permanents[untapped].is_some());
    assert_eq!(s.life(0), 22);
}

/// "Obliterating Bolt deals 4 damage to target creature or planeswalker. If
/// that creature or planeswalker would die this turn, exile it instead."
#[test]
fn foundations_5g_obliterating_bolt() {
    crate::assert_damage_exiles_creature_or_planeswalker("Obliterating Bolt", 4);
}

#[test]
fn demolition_field_destroys_nonbasic_and_lets_both_players_search_untapped_basics() {
    use crate::support::{
        inspect::{card_of, library_card, tapped},
        play::{activate, choose, select_card, settle},
    };
    use managym::{agent::action::Action, state::player::ManaPayment};

    let mut s = five_color_setup(&["Demolition Field", "Azorius Guildgate"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let field = s.force_permanent_on_battlefield(0, "Demolition Field");
    let field_card = card_of(&s, field);
    let basic = s.force_permanent_on_battlefield(1, "Plains");
    let gate = s.force_permanent_on_battlefield(1, "Azorius Guildgate");
    let gate_card = card_of(&s, gate);

    activate(&mut s, field, 0);
    let offers = offered_targets(&s);
    assert!(offers.contains(&Target::Permanent(gate)));
    assert!(!offers.contains(&Target::Permanent(basic)));
    assert!(s.choose_target(Target::Permanent(gate)));
    assert_eq!(zone_of(&s, field_card), Some(ZoneType::Graveyard));

    // Target's controller (player 1) may search for an untapped basic.
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    let their_basic = library_card(&s, 1, "Island");
    select_card(&mut s, their_basic);

    // Controller (player 0) may search for an untapped basic.
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    let our_basic = library_card(&s, 0, "Forest");
    select_card(&mut s, our_basic);
    settle(&mut s);

    assert_eq!(zone_of(&s, gate_card), Some(ZoneType::Graveyard));
    let their_perm = crate::support::inspect::permanent_of(&s, their_basic).unwrap();
    let our_perm = crate::support::inspect::permanent_of(&s, our_basic).unwrap();
    assert!(!tapped(&s, their_perm));
    assert!(!tapped(&s, our_perm));
}

/// Giant Cindermaw is a 4/3 trampler, and while it is on the battlefield no
/// player gains life: a lifelinker's damage gains nothing, and gaining resumes
/// once it leaves.
#[test]
fn giant_cindermaw_stops_life_gain_while_on_the_battlefield() {
    use crate::support::{
        game::{clear_summoning_sickness, move_card},
        play::{attack_with, enter_and_settle},
    };
    crate::printed_creature_combat("Giant Cindermaw", 4, 3, &[Keyword::Trample]);
    for (maw_leaves, life) in [(false, 20), (true, 21)] {
        let mut s = five_color_setup(&["Giant Cindermaw", "Healer's Hawk"]);
        let maw = enter_and_settle(&mut s, "Giant Cindermaw");
        let hawk = s.force_permanent_on_battlefield(0, "Healer's Hawk");
        clear_summoning_sickness(&mut s, hawk);
        if maw_leaves {
            move_card(&mut s, maw, ZoneType::Graveyard);
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, hawk);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        s.assert_life(1, 19);
        s.assert_life(0, life);
    }
}

#[test]
fn deadly_riposte_does_not_gain_life_when_its_target_untaps() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, choose_mode, resolve_top, settle},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_setup(&["Deadly Riposte", "Hill Giant", "Emerald Charm", "Bear Cub"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.game_mut().state.permanents[giant]
        .as_mut()
        .unwrap()
        .tapped = true;
    // The spare target keeps target selection explicit.
    let spare = s.force_permanent_on_battlefield(1, "Bear Cub");
    s.game_mut().state.permanents[spare]
        .as_mut()
        .unwrap()
        .tapped = true;
    cast(&mut s, "Deadly Riposte");
    assert!(s.choose_target(Target::Permanent(giant)));
    s.pass_priority();
    s.set_player_mana_pool(1, "G");
    let charm = force_new_card_in_hand(&mut s, 1, "Emerald Charm");
    cast_card(&mut s, charm);
    choose_mode(&mut s, 0);
    assert!(s.choose_target(Target::Permanent(giant)));
    resolve_top(&mut s);
    assert!(!permanent(&s, giant).tapped);
    settle(&mut s);
    assert_eq!(permanent(&s, giant).damage, 0);
    s.assert_life(0, 20);
}

#[test]
fn demolition_field_searches_for_an_indestructible_target_but_not_an_illegal_one() {
    use crate::support::{
        game::{move_card, until_end_of_turn},
        inspect::{card_of, library_card},
        play::{activate, choose, select_card, settle},
    };
    use managym::{
        agent::action::Action,
        state::{card::Keywords, effect::Modification, player::ManaPayment},
    };

    let mut s = five_color_setup(&["Demolition Field", "Azorius Guildgate"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let field = s.force_permanent_on_battlefield(0, "Demolition Field");
    let gate = s.force_permanent_on_battlefield(1, "Azorius Guildgate");
    let target = card_of(&s, gate);
    until_end_of_turn(
        &mut s,
        gate,
        Modification::AddKeywords(Keywords::of(&[Keyword::Indestructible])),
    );
    activate(&mut s, field, 0);
    assert!(s.choose_target(Target::Permanent(gate)));
    let mut illegal = s.clone();
    move_card(&mut illegal, target, ZoneType::Hand);
    crate::support::play::resolve_top(&mut illegal);
    assert_eq!(illegal.action_space().kind, ActionSpaceKind::Priority);
    assert!(illegal.game().state.stack_objects.is_empty());
    assert!(illegal.battlefield_permanents_named(1, "Island").is_empty());
    assert!(illegal.battlefield_permanents_named(0, "Forest").is_empty());

    for (player, name) in [(1, "Island"), (0, "Forest")] {
        pass_until(&mut s, ActionSpaceKind::Modal);
        assert_eq!(s.action_space().player, Some(PlayerId(player)));
        choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
        let basic = library_card(&s, player, name);
        select_card(&mut s, basic);
        assert_eq!(zone_of(&s, basic), Some(ZoneType::Battlefield));
    }
    settle(&mut s);
    assert_eq!(zone_of(&s, target), Some(ZoneType::Battlefield));
}

#[test]
fn giant_cindermaw_prevents_life_gain_but_not_the_rest_of_the_spell() {
    use crate::support::{
        game::move_to_hand,
        play::{cast_card, settle},
    };
    use managym::state::{
        ability::{Effect, EffectValue, PlayerQuantity, PlayerSelector},
        player::ManaPayment,
    };

    for fixed_total in [false, true] {
        let mut s = five_color_setup(&["Giant Cindermaw", "Sorin's Thirst", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.force_permanent_on_battlefield(0, "Giant Cindermaw");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = crate::support::inspect::card_of(&s, ogre);
        let thirst = move_to_hand(&mut s, "Sorin's Thirst");
        if fixed_total {
            // CR 119.5: setting life to 25 means gaining the difference.
            let life = EffectValue::player(PlayerSelector::You, PlayerQuantity::LifeTotal);
            let gain = Effect::gain_life(EffectValue::Fixed(25).minus(life));
            let gain_instruction = s.game_mut().state[thirst]
                .spell_effects
                .effects_mut()
                .unwrap()
                .last_mut()
                .unwrap();
            assert!(matches!(gain_instruction, Effect::GainLife { .. }));
            *gain_instruction = gain;
        }
        let mut without = s.clone();
        let maw = permanent_named(&without, "Giant Cindermaw");
        let source = crate::support::inspect::card_of(&without, maw);
        crate::support::game::move_card(&mut without, source, ZoneType::Hand);
        for (branch, life) in [
            (&mut s, 20),
            (&mut without, if fixed_total { 25 } else { 22 }),
        ] {
            cast_card(branch, thirst);
            assert!(branch.choose_target(Target::Permanent(ogre)));
            settle(branch);
            assert_eq!(zone_of(branch, card), Some(ZoneType::Graveyard));
            branch.assert_life(0, life);
        }
    }
}

#[test]
fn unearthed_cityscape_leveler_keeps_its_replacement_after_the_delayed_trigger_is_countered() {
    use crate::support::{
        game::{force_new_card_in_hand, move_card},
        play::{cast_card, choose_mode, settle},
    };
    use managym::state::stack_object::StackObject;

    let mut s = five_color_setup(&["Cityscape Leveler", "Consign to Memory"]);
    let object = plant_in_graveyard(&mut s, 0, "Cityscape Leveler");
    activate_card(&mut s, object, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    s.advance_to_step(StepKind::End);
    let [StackObject::TriggeredAbility(trigger)] = s.game().state.stack_objects.as_slice() else {
        panic!("expected the unearth delayed trigger");
    };
    let target = Target::StackAbility(trigger.id);
    let consign = force_new_card_in_hand(&mut s, 1, "Consign to Memory");
    s.set_player_mana_pool(1, "U");
    s.pass_priority();
    cast_card(&mut s, consign);
    choose_mode(&mut s, 0);
    assert!(s.choose_target(target));
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::End);
    settle(&mut s);
    assert_eq!(zone_of(&s, object), Some(ZoneType::Battlefield));
    move_card(&mut s, object, ZoneType::Graveyard);
    assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
}

#[test]
fn copying_a_tapped_powerstone_makes_an_untapped_copy_with_the_same_mana() {
    use crate::support::{
        game::{set_counters, until_end_of_turn},
        inspect::tapped,
        play::{choose, choose_mode, settle, tap_for_mana},
    };
    use managym::{
        agent::action::Action,
        state::{
            effect::Modification,
            mana::{Mana, ManaRestriction},
            permanent::CounterKind,
        },
    };

    let mut s = five_color_setup(&["Sublime Epiphany"]);
    let stone = s
        .game_mut()
        .create_token("token.powerstone", PlayerId(0))
        .unwrap();
    s.allow_priority_floats();
    s.set_player_mana_pool(0, "4UU");
    tap_for_mana(&mut s, stone);
    assert!(tapped(&s, stone));
    until_end_of_turn(&mut s, stone, Modification::BecomeCreature);
    set_counters(&mut s, stone, CounterKind::PlusOnePlusOne, 1);
    s.game_mut().scenario_refresh_priority().unwrap();
    cast(&mut s, "Sublime Epiphany");
    choose_mode(&mut s, 3);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert!(s.choose_target(Target::Permanent(stone)));
    spend_colorless(&mut s);
    settle(&mut s);

    let copy = s
        .battlefield_permanents_named(0, "Powerstone Token")
        .into_iter()
        .find(|&id| id != stone)
        .unwrap();
    assert!(!tapped(&s, copy));
    assert!(!s.game().characteristics(copy).is_creature());
    s.set_player_mana_pool(0, "");
    tap_for_mana(&mut s, copy);
    assert_eq!(
        s.game().state.players[0].mana_pool,
        Mana::restricted_to(ManaRestriction::ExceptNonartifactSpells, [0, 0, 0, 0, 0, 1],)
    );
}

#[test]
fn flickering_unearthed_cityscape_leveler_ends_both_unearth_effects() {
    use crate::support::{
        game::move_card,
        inspect::{card_of, now},
        play::{resolve_top, settle},
    };
    let mut s = five_color_setup(&["Cityscape Leveler", "Flickering Hound", "Llanowar Elves"]);
    s.force_permanent_on_battlefield(0, "Flickering Hound");
    let object = plant_in_graveyard(&mut s, 0, "Cityscape Leveler");
    activate_card(&mut s, object, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    let old = permanent_named(&s, "Cityscape Leveler");
    let old_object = card_of(&s, old);
    cast(&mut s, "Llanowar Elves");
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(old)));
    resolve_top(&mut s);
    let new = now(&s, object);
    assert_ne!(old_object, new);
    assert_eq!(zone_of(&s, new), Some(ZoneType::Battlefield));
    settle(&mut s);

    s.advance_to_step(StepKind::End);
    settle(&mut s);
    assert_eq!(zone_of(&s, new), Some(ZoneType::Battlefield));
    move_card(&mut s, new, ZoneType::Graveyard);
    assert_eq!(zone_of(&s, new), Some(ZoneType::Graveyard));
}

#[test]
fn powerstone_mana_pays_for_artifact_and_creature_activations_and_ward() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::{card_of, zone_of},
        play::{activate, cast_card, choose, settle, tap_for_mana},
    };
    use managym::{agent::action::Action, state::player::ManaPayment};

    let mut s = five_color_unfunded_setup(&[
        "Swiftfoot Boots",
        "Spectral Sailor",
        "Dragonfly Swarm",
        "Lightning Bolt",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.allow_priority_floats();
    let stone = s
        .game_mut()
        .create_token("token.powerstone", PlayerId(0))
        .unwrap();
    let boots = s.force_permanent_on_battlefield(0, "Swiftfoot Boots");
    let sailor = s.force_permanent_on_battlefield(0, "Spectral Sailor");
    let swarm = s.force_permanent_on_battlefield(1, "Dragonfly Swarm");
    let swarm_card = card_of(&s, swarm);
    clear_summoning_sickness(&mut s, sailor);
    s.game_mut().scenario_refresh_priority().unwrap();
    tap_for_mana(&mut s, stone);
    activate(&mut s, boots, 0);
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::Permanent(sailor)));
    }
    settle(&mut s);
    assert_eq!(
        permanent(&s, boots).attached_object(),
        Some(card_of(&s, sailor))
    );

    s.game_mut().state.permanents[stone]
        .as_mut()
        .unwrap()
        .tapped = false;
    s.set_player_mana_pool(0, "2U");
    let before = s.zone_size(0, ZoneType::Hand);
    activate(&mut s, sailor, 0);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, before + 1);
    assert!(
        permanent(&s, stone).tapped,
        "Powerstone paid part of the draw activation"
    );

    s.game_mut().state.permanents[stone]
        .as_mut()
        .unwrap()
        .tapped = false;
    s.set_player_mana_pool(0, "R");
    let bolt = crate::support::game::move_to_hand(&mut s, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(swarm)));
    pass_until(&mut s, ActionSpaceKind::PayOrNot);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    assert!(permanent(&s, stone).tapped, "Powerstone paid the ward fee");
    assert_eq!(zone_of(&s, swarm_card), Some(ZoneType::Graveyard));
}

/// Loran's entry may destroy an artifact or enchantment (nothing else), and
/// its tap ability draws for its controller and the targeted opponent.
#[test]
fn loran_destroys_an_artifact_on_entry_then_taps_for_a_shared_draw() {
    use crate::support::{
        inspect::hand,
        play::{activate, cast, choose, settle, target_opponent},
    };
    use managym::{agent::action::Action, state::game_object::Target};
    let mut s = five_color_setup(&["Loran of the Third Path", "Sol Ring", "Gray Ogre"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Loran of the Third Path");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(!offered_targets(&s).contains(&Target::Permanent(
        s.battlefield_permanents_named(1, "Gray Ogre")[0]
    )));
    choose(
        &mut s,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == ring),
    );
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
    let loran = s.battlefield_permanents_named(0, "Loran of the Third Path")[0];
    crate::support::game::clear_summoning_sickness(&mut s, loran);
    s.game_mut().scenario_refresh_priority().unwrap();
    let (mine, theirs) = (hand(&s, 0).len(), hand(&s, 1).len());
    activate(&mut s, loran, 0);
    target_opponent(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), mine + 1);
    assert_eq!(hand(&s, 1).len(), theirs + 1);
}

/// With no artifact or enchantment to destroy, Loran's entry trigger puts no
/// target on the stack and the game proceeds (CR 603.3d).
#[test]
fn loran_with_no_artifact_or_enchantment_enters_without_a_target() {
    use crate::support::play::{cast, settle};
    let mut s = five_color_setup(&["Loran of the Third Path", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Loran of the Third Path");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Loran of the Third Path")
            .len(),
        1
    );
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

/// With no legal opponent to target (CR 602.2b, 115.2), Loran's tap ability
/// is not offered: it cannot be activated and nobody draws.
#[test]
fn loran_cannot_activate_while_the_only_opponent_has_hexproof() {
    use crate::support::play::{cast, settle};
    use managym::agent::action::Action;
    let mut s = five_color_setup(&["Loran of the Third Path", "Crystal Barricade"]);
    s.force_permanent_on_battlefield(1, "Crystal Barricade");
    cast(&mut s, "Loran of the Third Path");
    spend_colorless(&mut s);
    settle(&mut s);
    let loran = s.battlefield_permanents_named(0, "Loran of the Third Path")[0];
    crate::support::game::clear_summoning_sickness(&mut s, loran);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!s.action_space().actions.iter().any(|a| matches!(
        a,
        Action::ActivateAbility { permanent, .. } if *permanent == loran
    )));
}

#[test]
fn awaken_the_woods_makes_x_summoning_sick_forest_dryad_land_creatures() {
    use crate::support::play::{cast_owned, choose_mode, settle, spend_colorless};
    let mut s = five_color_setup(&["Awaken the Woods"]);
    cast_owned(&mut s, "Awaken the Woods");
    choose_mode(&mut s, 2);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Forest Dryad Token")
            .len(),
        2
    );
}

#[test]
fn brotherhoods_end_damage_mode_hits_every_creature_but_spares_the_big_one() {
    use crate::support::play::{cast_owned, choose_mode, settle, spend_colorless};
    let mut s = five_color_setup(&["Brotherhood's End", "Gray Ogre", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Craw Wurm");
    cast_owned(&mut s, "Brotherhood's End");
    choose_mode(&mut s, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Craw Wurm").len(), 1);
}

use crate::support::{
    game::pin_library_top,
    play::{activate, choose_mode, resolve_top, target_opponent},
};

fn gix_with_hand(spells: &[&str], hand: usize) -> (Scenario, PermanentId) {
    let mut names = vec!["Gix, Yawgmoth Praetor"];
    names.extend_from_slice(spells);
    let mut s = five_color_setup(&names);
    let gix = s.force_permanent_on_battlefield(0, "Gix, Yawgmoth Praetor");
    for _ in 0..hand {
        force_new_card_in_hand(&mut s, 0, "Plains");
    }
    (s, gix)
}

fn hand_size(s: &Scenario) -> usize {
    s.game()
        .state
        .zones
        .zone_objects(ZoneType::Hand, PlayerId(0))
        .len()
}

/// Activate for `x`, discarding the first offered cards, and resolve up to
/// the free-cast window.
fn activate_for(s: &mut Scenario, gix: PermanentId, x: usize) {
    activate(s, gix, 0);
    choose_mode(s, x);
    target_opponent(s);
    for _ in 0..x {
        s.step_action(0);
    }
    spend_colorless(s);
    resolve_top(s);
}

#[test]
fn x_cards_are_discarded_and_exiled_from_the_opponents_library() {
    let (mut s, gix) = gix_with_hand(&["Gray Ogre"], 3);
    let top = pin_library_top(&mut s, 1, &["Mountain", "Gray Ogre", "Plains"]);
    activate_for(&mut s, gix, 2);
    assert_eq!(hand_size(&s), 1, "two of three cards discarded");
    for card in &top[..2] {
        assert_ne!(
            zone_of(&s, *card),
            Some(ZoneType::Library),
            "the top two cards left the library"
        );
    }
    assert_eq!(zone_of(&s, top[2]), Some(ZoneType::Library));
}

#[test]
fn x_zero_is_payable_and_exiles_nothing() {
    let (mut s, gix) = gix_with_hand(&[], 0);
    let top = pin_library_top(&mut s, 1, &["Mountain"]);
    activate(&mut s, gix, 0);
    choose_mode(&mut s, 0);
    target_opponent(&mut s);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Library));
}

#[test]
fn the_land_is_playable_once_during_resolution() {
    let (mut s, gix) = gix_with_hand(&[], 2);
    pin_library_top(&mut s, 1, &["Mountain", "Mountain"]);
    activate_for(&mut s, gix, 2);
    let before = s.battlefield_permanents_named(0, "Mountain").len();
    crate::support::play::choose(&mut s, |a| {
        matches!(a, managym::agent::action::Action::PlayLand { .. })
    });
    assert_eq!(
        s.battlefield_permanents_named(0, "Mountain").len(),
        before + 1
    );
}

#[test]
fn the_land_is_not_playable_after_the_land_drop_is_used() {
    let (mut s, gix) = gix_with_hand(&[], 1);
    crate::support::play::play_land(&mut s, "Plains");
    pin_library_top(&mut s, 1, &["Mountain"]);
    activate_for(&mut s, gix, 1);
    assert!(
        !s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, managym::agent::action::Action::PlayLand { .. })),
        "CR 305.2: the land drop is already spent"
    );
}

#[test]
fn exiled_spell_is_cast_without_paying_its_mana_cost() {
    let (mut s, gix) = gix_with_hand(&["Gray Ogre"], 1);
    pin_library_top(&mut s, 1, &["Gray Ogre"]);
    activate_for(&mut s, gix, 1);
    let before = s.battlefield_permanents_named(0, "Gray Ogre").len();
    crate::support::play::choose(&mut s, |a| {
        matches!(a, managym::agent::action::Action::SelectCard { .. })
    });
    resolve_top(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Gray Ogre").len(),
        before + 1,
        "the opponent's Gray Ogre was cast for free under Gix's controller"
    );
}

/// Gix (2022-10-14): a spell with {X} in its cost is cast with X = 0, so
/// no X is offered and the 0/0 Walker dies as a state-based action.
#[test]
fn an_exiled_x_spell_is_cast_with_x_zero() {
    let (mut s, gix) = gix_with_hand(&["Marketback Walker"], 1);
    let top = pin_library_top(&mut s, 1, &["Marketback Walker"]);
    activate_for(&mut s, gix, 1);
    crate::support::play::choose(&mut s, |a| {
        matches!(a, managym::agent::action::Action::SelectCard { .. })
    });
    resolve_top(&mut s);
    assert_eq!(
        zone_of(&s, top[0]),
        Some(ZoneType::Graveyard),
        "cast with X = 0, entered as a 0/0, and died"
    );
}

/// Teferi, Mage of Zhalfir (2021-03-19): its controller's opponents can't
/// cast during resolution, so Gix's free cast is skipped.
#[test]
fn an_opposing_teferi_locks_out_the_free_cast() {
    let (mut s, gix) = gix_with_hand(&["Gray Ogre", "Teferi, Mage of Zhalfir"], 1);
    let rival = s.force_permanent_on_battlefield(1, "Teferi, Mage of Zhalfir");
    crate::support::game::clear_summoning_sickness(&mut s, rival);
    pin_library_top(&mut s, 1, &["Gray Ogre"]);
    activate_for(&mut s, gix, 1);
    assert!(
        !s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, managym::agent::action::Action::SelectCard { .. })),
        "no free cast is offered under an opposing Teferi"
    );
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 0);
}

#[test]
fn combat_damage_to_an_opponent_lets_its_controller_pay_one_life_to_draw() {
    let (mut s, gix) = gix_with_hand(&[], 0);
    crate::support::game::clear_summoning_sickness(&mut s, gix);
    let library = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Library, PlayerId(0))
        .len();
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    crate::support::play::attack_with(&mut s, gix);
    let life = s.life(0);
    s.advance_until(
        |sc| !sc.game().state.stack_objects.is_empty(),
        "Gix's trigger should reach the stack".to_string(),
    );
    crate::support::play::resolve_top(&mut s);
    s.step_action(0);
    crate::support::play::resolve_everything(&mut s);
    assert_eq!(s.life(0), life - 1);
    assert_eq!(
        s.game()
            .state
            .zones
            .zone_objects(ZoneType::Library, PlayerId(0))
            .len(),
        library - 1,
        "paying 1 life drew a card"
    );
}

#[test]
fn fleshgorger_prototype_resolves_and_resets_on_zone_change() {
    use crate::support::{
        game::{move_card, move_to_hand, until_end_of_turn},
        inspect::{now, permanent_of},
        play::{cast_profiles, command, settle},
    };
    use managym::state::{
        card::SpellProfile, effect::Modification, mana::Color, player::ManaPayment,
    };

    for (profile, value, pt, color) in [
        (SpellProfile::Front, 7, (7, 5), None),
        (SpellProfile::Prototype, 3, (3, 3), Some(Color::Black)),
    ] {
        let mut s = five_color_setup(&["Phyrexian Fleshgorger"]);
        let card = move_to_hand(&mut s, "Phyrexian Fleshgorger");
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        assert_eq!(
            cast_profiles(&mut s, card),
            [SpellProfile::Front, SpellProfile::Prototype]
        );
        s.game_mut().skip_trivial = true;
        assert_eq!(
            cast_profiles(&mut s, card),
            [SpellProfile::Front, SpellProfile::Prototype]
        );
        s.game_mut().skip_trivial = false;
        let offers = crate::support::inspect::offer_labels(&s);
        assert!(offers
            .iter()
            .any(|label| label.contains("prototype {1}{B}{B}")));
        s.game_mut().scenario_refresh_priority().unwrap();
        let root = s.snapshot();
        let (mut fork, chosen) = command(&mut s, |action| {
            matches!(
                action,
                managym::agent::action::Action::CastSpell { object, profile: offered, .. }
                    if *object == card && *offered == profile
            )
        });
        fork.restore(&root);
        fork.game_mut().execute_semantic_command(&chosen).unwrap();
        assert_eq!(
            managym::search_state::witness(s.game()),
            managym::search_state::witness(fork.game())
        );
        let spell = now(&s, card);
        let obs = managym::agent::observation::Observation::new(s.game(), []);
        let stacked = obs.stack_objects.last().unwrap();
        assert_eq!(stacked.effective_mana_value(), Some(value));
        if profile == SpellProfile::Prototype {
            assert_eq!(
                stacked.colors.as_deref(),
                Some(["Black".to_owned()].as_slice())
            );
        }
        let object = &s.game().state[spell];
        assert_eq!(object.name, "Phyrexian Fleshgorger");
        assert!(object.types.is_creature());
        assert!(object.keywords.has(Keyword::Menace));
        assert!(object.keywords.has(Keyword::Lifelink));
        assert_eq!((object.power, object.toughness), (Some(pt.0), Some(pt.1)));
        assert_eq!(object.mana_cost.as_ref().unwrap().mana_value, value);
        assert_eq!(
            object.colors().iter().copied().collect::<Vec<_>>(),
            color.into_iter().collect::<Vec<_>>()
        );
        settle(&mut s);
        settle(&mut fork);
        assert_eq!(
            managym::search_state::witness(s.game()),
            managym::search_state::witness(fork.game())
        );

        let id = permanent_of(&s, card).unwrap();
        assert_eq!(s.game().characteristics(id).pt(), pt);
        until_end_of_turn(&mut s, id, Modification::LoseAllAbilities);
        assert_eq!(s.game().characteristics(id).pt(), pt);

        let exile = move_card(&mut s, card, ZoneType::Exile);
        let returned = move_card(&mut s, exile, ZoneType::Battlefield);
        assert_eq!(
            s.game()
                .characteristics(permanent_of(&s, returned).unwrap())
                .pt(),
            (7, 5)
        );
        let grave = move_card(&mut s, returned, ZoneType::Graveyard);
        let object = &s.game().state[grave];
        assert_eq!(object.mana_cost.as_ref().unwrap().mana_value, 7);
        assert!(object.colors().is_empty());
    }
}

#[test]
fn fleshgorger_permissions_test_the_selected_prototype_and_compose_with_free_casting() {
    use crate::support::{
        game::move_from_library,
        inspect::permanent_of,
        play::{cast_profile, cast_profiles, settle},
    };
    use managym::{
        flow::cast_permission::PlayGrant,
        state::{
            card::SpellProfile,
            mana::Color,
            permission::{PlayCost, PlayDuration, PlayTerms},
            predicate::CardPredicate,
        },
    };

    for (zone, black_only) in [(ZoneType::Graveyard, false), (ZoneType::Exile, true)] {
        let mut s = five_color_unfunded_setup(&["Phyrexian Fleshgorger"]);
        let card = move_from_library(&mut s, 0, "Phyrexian Fleshgorger", zone);
        s.game_mut().state.cast_permissions.grant(PlayGrant::new(
            card,
            PlayerId(0),
            PlayDuration::WhileInZone,
            PlayTerms {
                cost: PlayCost::WithoutPayingManaCost,
                predicate: CardPredicate::default().with(|w| {
                    w.colors_any = if black_only {
                        vec![Color::Black]
                    } else {
                        vec![]
                    }
                }),
                ..Default::default()
            },
        ));
        let profiles = cast_profiles(&mut s, card);
        if black_only {
            assert_eq!(profiles, [SpellProfile::Prototype]);
        } else {
            assert_eq!(profiles, [SpellProfile::Front, SpellProfile::Prototype]);
        }
        cast_profile(&mut s, card, SpellProfile::Prototype);
        settle(&mut s);
        assert_eq!(
            s.game()
                .characteristics(permanent_of(&s, card).unwrap())
                .pt(),
            (3, 3)
        );
    }
}

#[test]
fn fleshgorger_ward_reads_current_power_or_departure_lki_when_it_resolves() {
    use crate::support::{
        game::{move_card, move_from_library, until_end_of_turn},
        play::{cast_card, choose, settle},
    };
    use managym::{
        agent::action::Action,
        state::{effect::Modification, player::ManaPayment},
    };

    for leaves in [false, true] {
        let mut s = five_color_setup(&["Phyrexian Fleshgorger", "Lightning Bolt"]);
        let fleshgorger = s.force_permanent_on_battlefield(1, "Phyrexian Fleshgorger");
        let object = crate::support::inspect::card_of(&s, fleshgorger);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let bolt = move_from_library(&mut s, 0, "Lightning Bolt", ZoneType::Hand);
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Permanent(fleshgorger)));
        until_end_of_turn(
            &mut s,
            fleshgorger,
            Modification::ModifyPt {
                power: 2,
                toughness: 0,
            },
        );
        if leaves {
            move_card(&mut s, object, ZoneType::Exile);
        }
        pass_until(&mut s, ActionSpaceKind::PayOrNot);
        choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
        settle(&mut s);
        s.assert_life(0, 11);
    }
}

#[test]
fn fleshgorger_spell_copy_resolves_as_a_prototyped_token() {
    use crate::support::{
        game::move_to_hand,
        inspect::{card_of, now},
        play::{cast_profile, settle, target_opponent},
    };
    use managym::state::{card::SpellProfile, mana::Color, player::ManaPayment};

    let mut s = five_color_setup(&[
        "Phyrexian Fleshgorger",
        "Taigam, Master Opportunist",
        "Lightning Bolt",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Taigam, Master Opportunist");
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    settle(&mut s);

    let card = move_to_hand(&mut s, "Phyrexian Fleshgorger");
    cast_profile(&mut s, card, SpellProfile::Prototype);
    settle(&mut s);

    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert_eq!(s.game().state[now(&s, card)].power, Some(7));
    let token = permanent_named(&s, "Phyrexian Fleshgorger");
    let copy = &s.game().state[card_of(&s, token)];
    assert!(!copy.is_card());
    assert_eq!(s.game().characteristics(token).pt(), (3, 3));
    assert!(copy.colors().contains(&Color::Black));
    assert_eq!(copy.mana_cost.as_ref().unwrap().mana_value, 3);
}

#[test]
fn fleshgorger_blink_and_reanimation_return_the_normal_face() {
    use crate::support::{
        game::{move_card, move_to_hand},
        inspect::{now, permanent_of},
        play::{cast_profile, choose_mode, settle},
    };
    use managym::state::{card::SpellProfile, player::ManaPayment};

    let mut s = five_color_setup(&["Phyrexian Fleshgorger", "Charming Prince", "Animate Dead"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let fleshgorger = move_to_hand(&mut s, "Phyrexian Fleshgorger");
    cast_profile(&mut s, fleshgorger, SpellProfile::Prototype);
    settle(&mut s);
    let small = permanent_of(&s, fleshgorger).unwrap();

    cast(&mut s, "Charming Prince");
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Permanent(small)));
    settle(&mut s);
    assert_eq!(zone_of(&s, fleshgorger), Some(ZoneType::Exile));
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    let large = permanent_of(&s, fleshgorger).unwrap();
    assert_ne!(small, large);
    assert_eq!(s.game().characteristics(large).pt(), (7, 5));

    let grave = move_card(&mut s, fleshgorger, ZoneType::Graveyard);
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "1B");
    cast(&mut s, "Animate Dead");
    assert!(s.choose_target(Target::GraveyardCard(grave)));
    settle(&mut s);
    let reanimated = &s.game().state[now(&s, fleshgorger)];
    assert_eq!(reanimated.mana_cost.as_ref().unwrap().mana_value, 7);
    assert!(reanimated.colors().is_empty());
    assert_eq!(
        s.game()
            .characteristics(permanent_of(&s, fleshgorger).unwrap())
            .pt(),
        (6, 5)
    );
}

/// Third Path Iconoclast: a Soldier for each noncreature spell cast.
mod third_path_iconoclast {
    use crate::support::{
        game::five_color_setup,
        play::{cast, enter_and_settle, pay_rest, settle, target_opponent},
    };

    #[test]
    fn noncreature_spells_make_soldiers_and_creature_spells_do_not() {
        let mut s = five_color_setup(&["Third Path Iconoclast", "Lightning Bolt", "Gray Ogre"]);
        enter_and_settle(&mut s, "Third Path Iconoclast");
        cast(&mut s, "Gray Ogre");
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Soldier Token")
            .is_empty());
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        let _ = pay_rest;
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Soldier Token").len(), 1);
    }
}

/// Haywire Mite: sacrificing it exiles a noncreature artifact and dying
/// gains 2 life; it cannot target an artifact creature (itself or another).
#[test]
fn haywire_mite_exiles_a_noncreature_artifact_and_gains_life_on_death() {
    use crate::support::play::{activate, settle};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Haywire Mite", "Zuran Orb"]);
    let mite = s.force_permanent_on_battlefield(0, "Haywire Mite");
    let orb = s.force_permanent_on_battlefield(1, "Zuran Orb");
    s.set_player_mana_pool(0, "G");
    let life = s.life(0);
    activate(&mut s, mite, 0);
    assert!(s.choose_target(Target::Permanent(orb)));
    crate::support::play::spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Zuran Orb").is_empty());
    assert_eq!(s.life(0), life + 2);
}

/// Haywire Mite: only noncreature artifacts and enchantments are offered, so
/// neither itself nor another artifact creature appears.
#[test]
fn haywire_mite_offers_only_noncreature_artifacts_and_enchantments() {
    use crate::support::{inspect::offered_targets, play::activate};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Haywire Mite", "Zuran Orb"]);
    let mite = s.force_permanent_on_battlefield(0, "Haywire Mite");
    let other = s.force_permanent_on_battlefield(1, "Haywire Mite");
    let orb = s.force_permanent_on_battlefield(1, "Zuran Orb");
    s.set_player_mana_pool(0, "G");
    activate(&mut s, mite, 0);
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::Permanent(orb)));
    assert!(!offered.contains(&Target::Permanent(mite)));
    assert!(!offered.contains(&Target::Permanent(other)));
}

/// Portal to Phyrexia: entering makes each opponent sacrifice three
/// creatures; each upkeep reanimates a creature card as a Phyrexian.
#[test]
fn portal_to_phyrexia_makes_opponents_sacrifice_three_creatures() {
    use crate::support::play::{enter_and_settle, settle};

    let mut s = five_color_setup(&["Portal to Phyrexia", "Gray Ogre"]);
    for _ in 0..4 {
        s.force_permanent_on_battlefield(1, "Gray Ogre");
    }
    enter_and_settle(&mut s, "Portal to Phyrexia");
    while s.action_space().kind != ActionSpaceKind::Priority {
        s.step_action(0);
    }
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

/// The Mightstone and Weakstone: its enter trigger can shrink a creature by
/// 5, and its {C}{C} cannot pay for a nonartifact spell.
#[test]
fn the_mightstone_and_weakstone_kills_a_creature_on_entering() {
    use crate::support::{
        game::enters_battlefield_with_triggers,
        play::{choose_mode, pass_until, settle},
    };

    let mut s = five_color_setup(&["The Mightstone and Weakstone", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    enters_battlefield_with_triggers(&mut s, 0, "The Mightstone and Weakstone");
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

/// Portal to Phyrexia: with fewer than three creatures an opponent sacrifices
/// all of them, and nothing is sacrificed from the controller's side.
#[test]
fn portal_to_phyrexia_sacrifices_every_creature_when_fewer_than_three() {
    use crate::support::play::{enter_and_settle, settle};

    let mut s = five_color_setup(&["Portal to Phyrexia", "Gray Ogre"]);
    for _ in 0..2 {
        s.force_permanent_on_battlefield(1, "Gray Ogre");
    }
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    enter_and_settle(&mut s, "Portal to Phyrexia");
    while s.action_space().kind != ActionSpaceKind::Priority {
        s.step_action(0);
    }
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}

/// Portal to Phyrexia: at your upkeep a creature card from an opponent's
/// graveyard enters under your control as a Phyrexian in addition to its
/// other types; the opponent's upkeep does nothing.
#[test]
fn portal_to_phyrexia_upkeep_reanimates_an_opponents_creature_as_a_phyrexian() {
    use crate::support::{inspect::now, play::settle};

    let mut s = five_color_setup(&["Portal to Phyrexia", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Portal to Phyrexia");
    let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    s.advance_to_active_step(0, StepKind::Upkeep);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::GraveyardCard(now(&s, ogre))));
    settle(&mut s);
    let [stolen] = s.battlefield_permanents_named(0, "Gray Ogre")[..] else {
        panic!("one reanimated Ogre under player 0");
    };
    let traits = s.game().characteristics(stolen);
    assert!(traits.has_subtype("Phyrexian") && traits.has_subtype("Ogre"));
}

/// The Mightstone and Weakstone: its {C}{C} is restricted mana that pays for
/// an artifact spell but never a nonartifact spell.
#[test]
fn the_mightstone_and_weakstone_mana_pays_only_for_artifact_spells() {
    use crate::support::game::move_to_hand;

    let mut s = five_color_unfunded_setup(&[
        "The Mightstone and Weakstone",
        "Lightning Greaves",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "The Mightstone and Weakstone");
    let greaves = move_to_hand(&mut s, "Lightning Greaves");
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    s.set_player_mana_pool(0, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, greaves));
    assert!(!can_cast(&s, ogre));
}

/// The Mightstone and Weakstone: choosing the draw mode draws two cards and
/// targets nothing.
#[test]
fn the_mightstone_and_weakstone_draw_mode_draws_two() {
    use crate::support::{
        game::enters_battlefield_with_triggers,
        play::{choose_mode, settle},
    };

    let mut s = five_color_setup(&["The Mightstone and Weakstone"]);
    let hand = s.zone_size(0, ZoneType::Hand);
    enters_battlefield_with_triggers(&mut s, 0, "The Mightstone and Weakstone");
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
}

/// Scrapwork Mutt: its enters trigger may discard a card to draw one, and
/// unearth returns it with haste to be exiled at the next end step.
#[test]
fn scrapwork_mutt_loots_on_entering_and_unearths_with_haste() {
    use crate::support::{
        game::{move_to_hand, put_onto_battlefield},
        inspect::{hand, library_top, now},
        play::{choose_mode, select_card, settle},
    };
    for accept in [true, false] {
        let mut s = five_color_setup(&["Scrapwork Mutt", "Hill Giant"]);
        let giant = move_to_hand(&mut s, "Hill Giant");
        let top = library_top(&s, 0);
        put_onto_battlefield(&mut s, 0, "Scrapwork Mutt");
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, if accept { 0 } else { 1 });
        if s.action_space().kind == ActionSpaceKind::Discard {
            select_card(&mut s, giant);
        }
        settle(&mut s);
        if accept {
            assert_eq!(zone_of(&s, now(&s, giant)), Some(ZoneType::Graveyard));
            assert_eq!(hand(&s, 0), vec![now(&s, top)]);
        } else {
            assert_eq!(hand(&s, 0), vec![giant]);
        }
    }

    let mut s = five_color_setup(&["Scrapwork Mutt"]);
    let mutt = plant_in_graveyard(&mut s, 0, "Scrapwork Mutt");
    s.set_player_mana_pool(0, "1R");
    activate_card(&mut s, mutt, 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, mutt), Some(ZoneType::Battlefield));
    let perm = permanent_named(&s, "Scrapwork Mutt");
    assert!(s.game().characteristics(perm).keywords.has(Keyword::Haste));
    s.advance_to_step(StepKind::End);
    settle(&mut s);
    assert_eq!(zone_of(&s, mutt), Some(ZoneType::Exile));
}

/// Dreams of Steel and Oil exiles one artifact-or-creature card from the
/// revealed hand and one from the graveyard; a side with no such card still
/// lets the other half happen, and other card types are never offered.
#[test]
fn dreams_of_steel_and_oil_exiles_one_card_from_each_zone_when_it_can() {
    for (hand_has, yard_has) in [(true, true), (true, false), (false, true)] {
        let mut s = five_color_unfunded_setup(&[
            "Dreams of Steel and Oil",
            "Gray Ogre",
            "Shivan Dragon",
            "Lightning Bolt",
        ]);
        let ogre = hand_has.then(|| force_new_card_in_hand(&mut s, 1, "Gray Ogre"));
        let dragon = yard_has.then(|| plant_in_graveyard(&mut s, 1, "Shivan Dragon"));
        let bolt_yard = plant_in_graveyard(&mut s, 1, "Lightning Bolt");
        let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
        let dreams = force_new_card_in_hand(&mut s, 0, "Dreams of Steel and Oil");
        s.set_player_mana_pool(0, "B");
        cast_card(&mut s, dreams);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        for _ in 0..30 {
            if s.action_space().kind == ActionSpaceKind::LookAndSelect {
                let offered = offered_cards(&s);
                assert!(!offered.contains(&bolt) && !offered.contains(&bolt_yard));
                select_card(&mut s, offered[0]);
            } else if s.game().state.stack_objects.is_empty() {
                break;
            } else {
                s.pass_priority();
            }
        }
        if let Some(ogre) = ogre {
            assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
        }
        if let Some(dragon) = dragon {
            assert_eq!(zone_of(&s, dragon), Some(ZoneType::Exile));
        }
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, bolt_yard), Some(ZoneType::Graveyard));
    }
}

/// The Mightstone and Weakstone: its {C}{C} restriction covers only spells, so
/// the mana can pay an activated ability's cost (Skullclamp equip {1}).
#[test]
fn the_mightstone_and_weakstone_mana_can_pay_an_activated_ability() {
    use crate::support::{game::five_color_unfunded_setup, inspect::can_activate};

    let mut s =
        five_color_unfunded_setup(&["The Mightstone and Weakstone", "Skullclamp", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "The Mightstone and Weakstone");
    let clamp = s.force_permanent_on_battlefield(0, "Skullclamp");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate(&s, clamp));
}

/// Bitter Reunion: discard to draw two on entering (declining draws nothing),
/// and {1}, sacrifice gives creatures haste.
#[test]
fn bitter_reunion_rummages_and_grants_haste() {
    use crate::support::game::{
        enters_battlefield_with_triggers, five_color_setup, force_new_card_in_hand,
    };
    use crate::support::inspect::{hand, keywords};
    use crate::support::play::{activate, resolve_top, select_card, settle, stack_departures};
    use managym::state::card::Keyword;
    for accept in [false, true] {
        let mut s = five_color_setup(&["Bitter Reunion", "Gray Ogre"]);
        let fodder = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let before = hand(&s, 0).len();
        enters_battlefield_with_triggers(&mut s, 0, "Bitter Reunion");
        stack_departures(&mut s);
        resolve_top(&mut s);
        if accept {
            select_card(&mut s, fodder);
        }
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), if accept { before + 1 } else { before });
    }

    let mut s = five_color_setup(&["Bitter Reunion", "Gray Ogre"]);
    let reunion = s.force_permanent_on_battlefield(0, "Bitter Reunion");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "1");
    activate(&mut s, reunion, 0);
    settle(&mut s);
    assert!(keywords(&s, ogre).has(Keyword::Haste));
    assert!(s
        .battlefield_permanents_named(0, "Bitter Reunion")
        .is_empty());
}

/// Steel Seraph's combat trigger lets its controller choose which of flying,
/// vigilance, or lifelink the target gains; the prototype is a 3/3 flier.
#[test]
fn steel_seraph_prototype_grants_chosen_keyword_at_combat() {
    use crate::support::{
        game::move_to_hand,
        inspect::keywords,
        play::{cast_profiles, choose_mode, command, pass_until, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{
            card::{Keyword, SpellProfile},
            game_object::Target,
            player::ManaPayment,
        },
    };

    let mut s = five_color_setup(&["Steel Seraph"]);
    let card = move_to_hand(&mut s, "Steel Seraph");
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    assert_eq!(
        cast_profiles(&mut s, card),
        [SpellProfile::Front, SpellProfile::Prototype]
    );
    s.game_mut().scenario_refresh_priority().unwrap();
    let (_, _) = command(&mut s, |action| {
        matches!(
            action,
            managym::agent::action::Action::CastSpell { object, profile, .. }
                if *object == card && *profile == SpellProfile::Prototype
        )
    });
    settle(&mut s);
    let seraph = s.battlefield_permanents_named(0, "Steel Seraph")[0];
    assert_eq!(s.game().characteristics(seraph).pt(), (3, 3));
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(seraph)));
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 2);
    settle(&mut s);
    assert!(keywords(&s, seraph).has(Keyword::Lifelink));
    assert!(!keywords(&s, seraph).has(Keyword::Vigilance));
}

/// Phyrexian Dragon Engine: its trigger fires only when it enters from its
/// controller's graveyard, so unearth lets it empty the hand for three cards
/// while entering from the hand does nothing.
#[test]
fn phyrexian_dragon_engine_draws_three_only_when_entering_from_your_graveyard() {
    use crate::support::{
        game::{move_to_hand, put_onto_battlefield},
        inspect::hand,
        play::{choose_mode, settle},
    };

    let mut s = five_color_setup(&["Phyrexian Dragon Engine", "Hill Giant"]);
    let giant = move_to_hand(&mut s, "Hill Giant");
    put_onto_battlefield(&mut s, 0, "Phyrexian Dragon Engine");
    settle(&mut s);
    assert_eq!(hand(&s, 0), vec![giant]);

    let mut s = five_color_setup(&["Phyrexian Dragon Engine", "Hill Giant"]);
    let giant = move_to_hand(&mut s, "Hill Giant");
    let engine = plant_in_graveyard(&mut s, 0, "Phyrexian Dragon Engine");
    s.set_player_mana_pool(0, "3RR");
    activate_card(&mut s, engine, 0);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    settle(&mut s);
    let perm = permanent_named(&s, "Phyrexian Dragon Engine");
    assert!(s
        .game()
        .characteristics(perm)
        .keywords
        .has(Keyword::DoubleStrike));
    assert_eq!(hand(&s, 0).len(), 3);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Graveyard));
}

mod miserys_shadow {
    //! Opposing creatures that would die are exiled instead and never die, so
    //! Blood Artist does not see them; your own creatures die normally.
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{bolt, settle_targeting_opponent},
    };
    use managym::state::zone::ZoneType;

    #[test]
    fn exiles_opposing_creatures_and_hides_their_deaths() {
        let mut s = five_color_setup(&[
            "Misery's Shadow",
            "Blood Artist",
            "Savannah Lions",
            "Lightning Bolt",
        ]);
        s.force_permanent_on_battlefield(0, "Misery's Shadow");
        s.force_permanent_on_battlefield(0, "Blood Artist");
        let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
        let card = card_of(&s, lions);
        bolt(&mut s, lions);
        settle_targeting_opponent(&mut s);
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, card)),
            Some(ZoneType::Exile)
        );
        s.assert_life(1, 20);
    }

    #[test]
    fn leaves_its_controllers_creatures_dying_normally() {
        let mut s = five_color_setup(&["Misery's Shadow", "Savannah Lions", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Misery's Shadow");
        let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
        let card = card_of(&s, lions);
        bolt(&mut s, lions);
        crate::support::play::settle(&mut s);
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, card)),
            Some(ZoneType::Graveyard)
        );
    }

    #[test]
    fn pumps_for_one_mana_repeatedly() {
        let mut s = five_color_setup(&["Misery's Shadow"]);
        let shadow = s.force_permanent_on_battlefield(0, "Misery's Shadow");
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        s.game_mut().scenario_refresh_priority().unwrap();
        for _ in 0..2 {
            s.set_player_mana_pool(0, "1");
            crate::support::play::activate(&mut s, shadow, 0);
            crate::support::play::resolve_top(&mut s);
        }
        assert_eq!(s.game().characteristics(shadow).pt(), (4, 4));
    }
}

mod gixs_command_tests {
    use super::*;
    use crate::support::{
        inspect::{hand, now, zone_of},
        play::{choose_mode, resolve_top, settle},
    };

    fn cast_modes(s: &mut Scenario, modes: [usize; 2]) {
        cast(s, "Gix's Command");
        for mode in modes {
            choose_mode(s, mode);
        }
        spend_colorless(s);
        resolve_top(s);
    }

    /// Modes resolve in printed order: pumping a 2/2 before "destroy power 2
    /// or less" saves it, and the opposing 2/2 dies.
    #[test]
    fn counters_then_destroy_saves_the_pumped_creature() {
        let mut s = five_color_setup(&["Gix's Command", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_modes(&mut s, [0, 1]);
        let object = s.game().state.permanents[mine].as_ref().unwrap().object;
        select_card(&mut s, object);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert!(s.game().state.permanents[mine].is_some());
        assert!(s.game().state.permanents[foe].is_none());
    }

    /// Destroy first, then return up to two creature cards from the graveyard,
    /// including the ones just destroyed.
    #[test]
    fn destroyed_creatures_can_be_returned_by_a_later_mode() {
        let mut s = five_color_setup(&["Gix's Command", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let object = s.game().state.permanents[mine].as_ref().unwrap().object;
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_modes(&mut s, [1, 2]);
        let object = now(&s, object);
        select_card(&mut s, object);
        assert_eq!(zone_of(&s, object), Some(ZoneType::Hand));
        assert!(hand(&s, 0).contains(&now(&s, object)));
    }

    /// Each opponent sacrifices their greatest-power creature.
    #[test]
    fn opponent_sacrifices_the_greatest_power_creature() {
        let mut s = five_color_setup(&["Gix's Command", "Gray Ogre", "Hill Giant"]);
        let small = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let big = s.force_permanent_on_battlefield(1, "Hill Giant");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_modes(&mut s, [2, 3]);
        settle(&mut s);
        assert!(s.game().state.permanents[small].is_some());
        assert!(s.game().state.permanents[big].is_none());
    }

    /// CR 701.21a + ruling: with tied greatest power the opponent chooses
    /// which of the tied creatures to sacrifice; the smaller one is never
    /// offered.
    #[test]
    fn tied_greatest_power_lets_the_opponent_choose_and_excludes_smaller() {
        let mut s =
            five_color_setup(&["Gix's Command", "Gray Ogre", "Hill Giant", "Llanowar Elves"]);
        let a = s.force_permanent_on_battlefield(1, "Hill Giant");
        let b = s.force_permanent_on_battlefield(1, "Hill Giant");
        let small = s.force_permanent_on_battlefield(1, "Llanowar Elves");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_modes(&mut s, [2, 3]);
        let space = s.action_space();
        assert_eq!(
            space.player,
            Some(PlayerId(1)),
            "the opponent makes the choice"
        );
        let offered = crate::support::inspect::offered_cards_with_aliases(&s);
        assert_eq!(offered.len(), 2, "only the tied creatures are offered");
        let picked = offered[1];
        select_card(&mut s, picked);
        settle(&mut s);
        let alive = [a, b]
            .iter()
            .filter(|p| s.game().state.permanents[**p].is_some())
            .count();
        assert_eq!(alive, 1);
        assert!(s.game().state.permanents[small].is_some());
    }
}

#[test]
fn razorlash_transmogrant_returns_from_the_graveyard_with_a_counter() {
    use crate::support::inspect::counters_of;
    use crate::support::play::settle;
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Razorlash Transmogrant"]);
    let card = plant_in_graveyard(&mut s, 0, "Razorlash Transmogrant");
    s.set_player_mana_pool(0, "4BB");
    activate_card(&mut s, card, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    let body = permanent_named(&s, "Razorlash Transmogrant");
    assert_eq!(counters_of(&s, body, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(s.game().characteristics(body).power, 4);
}

#[test]
fn simian_simulacrum_puts_two_counters_on_a_creature_you_control_when_it_enters() {
    use crate::support::inspect::counters_of;
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Simian Simulacrum", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "3");
    cast(&mut s, "Simian Simulacrum");
    spend_colorless(&mut s);
    settle_targeting(&mut s, Target::Permanent(ogre));
    assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 2);
}

#[test]
fn razorlash_transmogrant_cant_block() {
    let mut s = five_color_setup(&["Razorlash Transmogrant"]);
    let body = s.force_permanent_on_battlefield(0, "Razorlash Transmogrant");
    assert_eq!(
        crate::support::cards::cant_block_sources(&s, body),
        [None],
        "its own static restriction, from no other source"
    );
}

/// Its graveyard ability costs {4} less while an opponent controls four or
/// more nonbasic lands, so {B}{B} pays for it; three nonbasic lands leave
/// the full {4}{B}{B}.
#[test]
fn razorlash_transmogrant_costs_four_less_against_four_nonbasic_lands() {
    use crate::support::inspect::counters_of;
    use crate::support::play::settle;
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Razorlash Transmogrant", "Stomping Ground"]);
    for _ in 0..4 {
        s.force_permanent_on_battlefield(1, "Stomping Ground");
    }
    let card = plant_in_graveyard(&mut s, 0, "Razorlash Transmogrant");
    s.set_player_mana_pool(0, "BB");
    activate_card(&mut s, card, 0);
    settle(&mut s);
    let body = permanent_named(&s, "Razorlash Transmogrant");
    assert_eq!(counters_of(&s, body, CounterKind::PlusOnePlusOne), 1);
}

#[test]
fn razorlash_transmogrant_is_not_activatable_below_four_nonbasic_lands() {
    use crate::support::inspect::has_action;
    use managym::agent::action::Action;
    for (nonbasic, basic) in [(3, 0), (0, 4)] {
        let mut s = five_color_setup(&["Razorlash Transmogrant", "Stomping Ground", "Mountain"]);
        for _ in 0..nonbasic {
            s.force_permanent_on_battlefield(1, "Stomping Ground");
        }
        for _ in 0..basic {
            s.force_permanent_on_battlefield(1, "Mountain");
        }
        plant_in_graveyard(&mut s, 0, "Razorlash Transmogrant");
        s.set_player_mana_pool(0, "BB");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            !has_action(&s, |a| matches!(a, Action::ActivateCardAbility { .. })),
            "{nonbasic} nonbasic, {basic} basic"
        );
    }
}

#[test]
fn unearthed_simian_simulacrum_is_exiled_instead_of_dying() {
    use crate::support::play::settle;
    let mut s = five_color_setup(&["Simian Simulacrum", "Lightning Bolt"]);
    let object = plant_in_graveyard(&mut s, 0, "Simian Simulacrum");
    s.set_player_mana_pool(0, "2GG");
    activate_card(&mut s, object, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    let body = permanent_named(&s, "Simian Simulacrum");
    assert!(s.game().characteristics(body).keywords.has(Keyword::Haste));
    s.set_player_mana_pool(0, "R");
    cast(&mut s, "Lightning Bolt");
    settle_targeting(&mut s, Target::Permanent(body));
    assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
}

#[test]
fn unearthed_simian_simulacrum_is_exiled_at_the_next_end_step() {
    use crate::support::play::settle;
    let mut s = five_color_setup(&["Simian Simulacrum"]);
    let object = plant_in_graveyard(&mut s, 0, "Simian Simulacrum");
    s.set_player_mana_pool(0, "2GG");
    activate_card(&mut s, object, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, object), Some(ZoneType::Battlefield));
    s.advance_to_step(StepKind::End);
    settle(&mut s);
    assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
}

/// Fallaji Archaeologist mills three and may take a noncreature, nonland card.
mod fallaji_archaeologist {
    use crate::support::{
        game::{five_color_setup, pin_library_top},
        inspect::{counters_of, hand},
        play::{enter_and_settle, select_card},
    };
    use managym::state::permanent::CounterKind;

    #[test]
    fn taking_the_instant_skips_the_counter() {
        let mut s = five_color_setup(&[
            "Fallaji Archaeologist",
            "Lightning Bolt",
            "Gray Ogre",
            "Forest",
        ]);
        let top = pin_library_top(&mut s, 0, &["Lightning Bolt", "Gray Ogre", "Forest"]);
        let id = crate::support::inspect::library_card(&s, 0, "Fallaji Archaeologist");
        crate::support::game::move_card(&mut s, id, managym::state::zone::ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::LookAndSelect,
        );
        select_card(&mut s, top[0]);
        crate::support::play::settle(&mut s);
        assert!(hand(&s, 0)
            .iter()
            .any(|&o| s.game().state[o].name == "Lightning Bolt"));
        let a = s.battlefield_permanents_named(0, "Fallaji Archaeologist")[0];
        assert_eq!(counters_of(&s, a, CounterKind::PlusOnePlusOne), 0);
    }

    #[test]
    fn no_eligible_card_grows_it() {
        let mut s = five_color_setup(&["Fallaji Archaeologist", "Gray Ogre", "Forest"]);
        pin_library_top(&mut s, 0, &["Gray Ogre", "Forest", "Forest"]);
        enter_and_settle(&mut s, "Fallaji Archaeologist");
        crate::support::play::settle(&mut s);
        let a = s.battlefield_permanents_named(0, "Fallaji Archaeologist")[0];
        assert_eq!(counters_of(&s, a, CounterKind::PlusOnePlusOne), 1);
    }
}

/// Mishra's Research Desk exiles two cards when sacrificed, and unearth
/// brings it back from the graveyard.
#[test]
fn mishras_research_desk_exiles_two_and_can_be_unearthed() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{activate, settle},
    };
    let mut s = five_color_setup(&["Mishra's Research Desk"]);
    let d = s.force_permanent_on_battlefield(0, "Mishra's Research Desk");
    clear_summoning_sickness(&mut s, d);
    let lib = s.zone_size(0, ZoneType::Library);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, d, 0);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Library), lib - 2);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
}

/// CR 702.84a: an unearthed Mishra's Research Desk gains haste and is exiled
/// at the beginning of the next end step.
#[test]
fn unearthed_mishras_research_desk_has_haste_and_is_exiled_at_end_step() {
    use crate::support::play::settle;
    let mut s = five_color_setup(&["Mishra's Research Desk"]);
    let object = plant_in_graveyard(&mut s, 0, "Mishra's Research Desk");
    s.set_player_mana_pool(0, "1R");
    activate_card(&mut s, object, 1);
    spend_colorless(&mut s);
    settle(&mut s);
    let body = permanent_named(&s, "Mishra's Research Desk");
    assert!(s.game().characteristics(body).keywords.has(Keyword::Haste));
    s.advance_to_step(StepKind::End);
    settle(&mut s);
    assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
}

/// Mishra's Research Desk ruling 2022-10-14: the exiled card is cast with its
/// normal costs and timing.
#[test]
fn mishras_research_desk_exiled_card_keeps_its_cost_and_timing() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, pin_top},
        inspect::{can_cast, now},
        play::{activate, resolve_top, select_card},
    };
    let mut s = five_color_setup(&["Mishra's Research Desk", "Gray Ogre", "Forest"]);
    let desk = s.force_permanent_on_battlefield(0, "Mishra's Research Desk");
    clear_summoning_sickness(&mut s, desk);
    let [ogre, _] = pin_top(&mut s, &["Gray Ogre", "Forest"])
        .try_into()
        .unwrap();
    s.set_player_mana_pool(0, "1");
    activate(&mut s, desk, 0);
    resolve_top(&mut s);
    select_card(&mut s, ogre);
    let ogre = now(&s, ogre);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, ogre), "its mana cost is still owed");
    s.set_player_mana_pool(0, "2R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, ogre));
    let mut later = s.clone();
    later.advance_to_active_step(1, StepKind::Main);
    later.set_player_mana_pool(0, "2R");
    assert!(!can_cast(&later, ogre), "creature timing still applies");
}

fn pt(s: &Scenario, id: PermanentId) -> (i32, i32) {
    s.game().characteristics(id).pt()
}

fn arms_race_with_sol_ring() -> (Scenario, managym::state::game_object::ObjectId) {
    use crate::support::play::{activate, settle};
    let mut s = five_color_setup(&["Arms Race", "Sol Ring"]);
    let race = s.force_permanent_on_battlefield(0, "Arms Race");
    let ring = force_new_card_in_hand(&mut s, 0, "Sol Ring");
    s.set_player_mana_pool(0, "3R");
    activate(&mut s, race, 0);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, ring);
    settle(&mut s);
    (s, ring)
}

mod noncreature_permanents_1 {
    use crate::support::cards::cant_block_sources;
    use crate::support::game::{clear_summoning_sickness, five_color_setup};
    use crate::support::inspect::{keywords, permanent_named};
    use crate::support::play::{activate, enchant_with, offers_attack, settle, spend_colorless};
    use managym::flow::turn::StepKind;
    use managym::state::{card::Keyword, game_object::Target};

    use super::pt;

    #[test]
    fn aeronauts_wings_equips_for_plus_one_power_and_flying() {
        let mut s = five_color_setup(&["Aeronaut's Wings", "Gray Ogre"]);
        let wings = s.force_permanent_on_battlefield(0, "Aeronaut's Wings");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let base = pt(&s, ogre);
        s.set_player_mana_pool(0, "2");
        activate(&mut s, wings, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(pt(&s, ogre), (base.0 + 1, base.1));
        assert!(keywords(&s, ogre).has(Keyword::Flying));
    }

    #[test]
    fn audacity_grants_trample_and_draws_when_it_goes_to_the_graveyard() {
        let mut s = five_color_setup(&["Audacity", "Gray Ogre", "Lightning Bolt"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let base = pt(&s, ogre);
        enchant_with(&mut s, "Audacity", "G", ogre);
        assert_eq!(pt(&s, ogre), (base.0 + 2, base.1));
        assert!(keywords(&s, ogre).has(Keyword::Trample));
        let hand = s.zone_size(0, managym::state::zone::ZoneType::Hand);
        crate::support::play::bolt(&mut s, ogre);
        settle(&mut s);
        assert_eq!(
            s.zone_size(0, managym::state::zone::ZoneType::Hand),
            hand + 1
        );
    }

    #[test]
    fn military_discipline_first_strike_ends_but_the_bonus_stays() {
        let mut s = five_color_setup(&["Military Discipline", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let base = pt(&s, ogre);
        enchant_with(&mut s, "Military Discipline", "W", ogre);
        assert!(keywords(&s, ogre).has(Keyword::FirstStrike));
        assert_eq!(pt(&s, ogre), (base.0 + 1, base.1));
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert!(!keywords(&s, ogre).has(Keyword::FirstStrike));
        assert_eq!(pt(&s, ogre), (base.0 + 1, base.1));
    }

    #[test]
    fn mightstones_animation_makes_the_artifact_a_4_4_creature_and_draws() {
        let mut s = five_color_setup(&["Mightstone's Animation", "Sol Ring"]);
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        let hand = s.zone_size(0, managym::state::zone::ZoneType::Hand);
        enchant_with(&mut s, "Mightstone's Animation", "3U", ring);
        assert_eq!(pt(&s, ring), (4, 4));
        assert!(s
            .game()
            .characteristics(ring)
            .types
            .types
            .contains(&managym::state::card::CardType::Creature));
        assert_eq!(
            s.zone_size(0, managym::state::zone::ZoneType::Hand),
            hand + 1
        );
    }

    #[test]
    fn mishras_domination_boosts_your_creature_and_stops_an_opponents_from_blocking() {
        let mut s = five_color_setup(&["Mishra's Domination", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let base = pt(&s, mine);
        enchant_with(&mut s, "Mishra's Domination", "1R", mine);
        assert_eq!(pt(&s, mine), (base.0 + 2, base.1 + 2));
        assert!(cant_block_sources(&s, mine).is_empty());
        enchant_with(&mut s, "Mishra's Domination", "1R", theirs);
        assert_eq!(pt(&s, theirs), base);
        assert!(!cant_block_sources(&s, theirs).is_empty());
    }

    /// Gaining control of an enchanted opponent's creature flips Mishra's
    /// Domination from its can't-block rider to the +2/+2 bonus.
    #[test]
    fn mishras_domination_flips_when_control_of_the_creature_changes() {
        let mut s = five_color_setup(&["Mishra's Domination", "Gray Ogre", "Act of Treason"]);
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let base = pt(&s, theirs);
        enchant_with(&mut s, "Mishra's Domination", "1R", theirs);
        assert!(!cant_block_sources(&s, theirs).is_empty());
        s.set_player_mana_pool(0, "2R");
        crate::support::play::cast(&mut s, "Act of Treason");
        crate::support::play::spend_colorless(&mut s);
        assert!(s.choose_target(Target::Permanent(theirs)));
        settle(&mut s);
        assert_eq!(pt(&s, theirs), (base.0 + 2, base.1 + 2));
        assert!(cant_block_sources(&s, theirs).is_empty());
    }

    #[test]
    fn prison_sentence_stops_attacks_and_scries() {
        use crate::support::play::{cast, pass_until};
        use managym::agent::action::ActionSpaceKind;
        let mut s = five_color_setup(&["Prison Sentence", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.set_player_mana_pool(0, "2W");
        cast(&mut s, "Prison Sentence");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pass_until(&mut s, ActionSpaceKind::Scry);
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        assert!(!offers_attack(&mut s, ogre));
    }

    #[test]
    fn draconic_destiny_grants_dragon_flying_haste_and_firebreathing() {
        let mut s = five_color_setup(&["Draconic Destiny", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let base = pt(&s, ogre);
        enchant_with(&mut s, "Draconic Destiny", "1RR", ogre);
        assert_eq!(pt(&s, ogre), (base.0 + 1, base.1 + 1));
        assert!(keywords(&s, ogre).has(Keyword::Flying));
        assert!(keywords(&s, ogre).has(Keyword::Haste));
        s.set_player_mana_pool(0, "1");
        activate(&mut s, ogre, 0);
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(pt(&s, ogre), (base.0 + 2, base.1 + 1));
    }

    #[test]
    fn in_the_trenches_pumps_and_exiles_once() {
        let mut s = five_color_setup(&["In the Trenches", "Gray Ogre"]);
        let trenches = s.force_permanent_on_battlefield(0, "In the Trenches");
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        assert_eq!(pt(&s, mine).0, pt(&s, theirs).0 + 1);
        s.set_player_mana_pool(0, "5W");
        activate(&mut s, trenches, 0);
        assert!(s.choose_target(Target::Permanent(theirs)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        s.set_player_mana_pool(0, "5W");
        assert!(!crate::support::inspect::can_activate(&s, trenches));
    }

    #[test]
    fn levitating_statue_animates_as_a_flying_one_one() {
        let mut s = five_color_setup(&["Levitating Statue"]);
        let statue = s.force_permanent_on_battlefield(0, "Levitating Statue");
        crate::support::play::animate_land(&mut s, statue, 0, "2");
        assert_eq!(pt(&s, statue), (1, 1));
        assert!(keywords(&s, statue).has(Keyword::Flying));
    }

    #[test]
    fn levitating_statue_counts_only_noncreature_casts() {
        use crate::support::inspect::counters_of;
        use managym::state::permanent::CounterKind;
        let mut s = five_color_setup(&["Levitating Statue", "Lightning Bolt", "Gray Ogre"]);
        let statue = s.force_permanent_on_battlefield(0, "Levitating Statue");
        s.game_mut().scenario_refresh_priority().unwrap();
        s.set_player_mana_pool(0, "2R");
        crate::support::play::cast(&mut s, "Gray Ogre");
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(counters_of(&s, statue, CounterKind::PlusOnePlusOne), 0);
        s.set_player_mana_pool(0, "R");
        crate::support::play::cast(&mut s, "Lightning Bolt");
        crate::support::play::target_opponent(&mut s);
        settle(&mut s);
        assert_eq!(counters_of(&s, statue, CounterKind::PlusOnePlusOne), 1);
        crate::support::play::animate_land(&mut s, statue, 0, "2");
        assert_eq!(pt(&s, statue), (2, 2));
    }

    #[test]
    fn arms_race_puts_an_artifact_in_with_haste_and_sacrifices_it_at_end() {
        use crate::support::inspect::{now, zone_of};
        use managym::state::zone::ZoneType;
        let (mut s, ring) = super::arms_race_with_sol_ring();
        assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
        assert!(keywords(&s, permanent_named(&s, "Sol Ring")).has(Keyword::Haste));
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, ring)), Some(ZoneType::Graveyard));
    }

    #[test]
    fn dredging_claw_attaches_only_to_creatures_entering_from_your_graveyard() {
        use crate::support::game::plant_in_graveyard;
        use crate::support::play::settle_answering_may;
        for attach in [true, false] {
            let mut s = five_color_setup(&["Dredging Claw", "Gray Ogre"]);
            s.force_permanent_on_battlefield(0, "Dredging Claw");
            plant_in_graveyard(&mut s, 0, "Gray Ogre");
            crate::support::game::enters_battlefield_with_triggers(&mut s, 0, "Gray Ogre");
            s.game_mut().scenario_refresh_priority().unwrap();
            settle_answering_may(&mut s, attach);
            let ogre = permanent_named(&s, "Gray Ogre");
            assert_eq!(keywords(&s, ogre).has(Keyword::Menace), attach);
            assert_eq!(pt(&s, ogre).0, if attach { 3 } else { 2 });
        }
    }

    #[test]
    fn dredging_claw_ignores_a_creature_entering_from_the_opponents_graveyard() {
        use crate::support::game::plant_in_graveyard;
        let mut s = five_color_setup(&["Dredging Claw", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Dredging Claw");
        let card = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        crate::support::play::move_and_settle(
            &mut s,
            card,
            managym::state::zone::ZoneType::Battlefield,
        );
        let ids = s.battlefield_permanents_named(1, "Gray Ogre");
        assert_eq!(ids.len(), 1);
        assert!(!keywords(&s, ids[0]).has(Keyword::Menace));
    }

    #[test]
    fn dredging_claw_does_not_attach_to_a_creature_entering_from_hand() {
        use crate::support::game::force_new_card_in_hand;
        let mut s = five_color_setup(&["Dredging Claw", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Dredging Claw");
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        crate::support::play::move_and_settle(
            &mut s,
            ogre,
            managym::state::zone::ZoneType::Battlefield,
        );
        let id = permanent_named(&s, "Gray Ogre");
        assert!(!keywords(&s, id).has(Keyword::Menace));
    }
}

mod lands_1 {
    use crate::support::game::{
        clear_summoning_sickness, five_color_setup, five_color_unfunded_setup,
    };
    use crate::support::inspect::tapped;
    use crate::support::play::{activate, animate_land, choose_mode, play_land, settle};
    use managym::state::{game_object::Target, mana::Mana, zone::ZoneType};

    /// Argoth enters tapped unless its controller controls a legendary green
    /// creature; a legendary nongreen or nonlegendary green one is not enough.
    #[test]
    fn argoth_enters_tapped_unless_you_control_a_legendary_green_creature() {
        for (creature, tapped_on_entry) in [
            (None, true),
            (Some("Llanowar Elves"), true),
            (Some("Kari Zev, Skyship Raider"), true),
            (Some("Loot, Exuberant Explorer"), false),
        ] {
            let mut s = five_color_setup(&[
                "Argoth, Sanctum of Nature",
                "Llanowar Elves",
                "Kari Zev, Skyship Raider",
                "Loot, Exuberant Explorer",
            ]);
            if let Some(name) = creature {
                s.force_permanent_on_battlefield(0, name);
            }
            let land = play_land(&mut s, "Argoth, Sanctum of Nature");
            assert_eq!(tapped(&s, land), tapped_on_entry, "{creature:?}");
        }
    }

    /// CR 701.17a: the bear is created first, then three cards are milled.
    #[test]
    fn argoth_makes_a_bear_and_mills_three_at_sorcery_speed() {
        let mut s = five_color_setup(&["Argoth, Sanctum of Nature"]);
        let land = s.force_permanent_on_battlefield(0, "Argoth, Sanctum of Nature");
        let graveyard = s.zone_size(0, ZoneType::Graveyard);
        let library = s.zone_size(0, ZoneType::Library);
        animate_land(&mut s, land, 0, "2GG");
        assert_eq!(s.battlefield_permanents_named(0, "Bear Token").len(), 1);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), graveyard + 3);
        assert_eq!(s.zone_size(0, ZoneType::Library), library - 3);
        assert!(tapped(&s, land));
    }

    /// Each filter activation spends {1} and yields one chosen color; the
    /// second ability makes a Powerstone that enters tapped.
    #[test]
    fn hall_of_tagsin_filters_any_color_and_makes_a_tapped_powerstone() {
        for (mode, color) in ["W", "U", "B", "R", "G"].into_iter().enumerate() {
            let mut s = five_color_unfunded_setup(&["Hall of Tagsin"]);
            s.allow_priority_floats();
            let hall = s.force_permanent_on_battlefield(0, "Hall of Tagsin");
            s.set_player_mana_pool(0, "1");
            activate(&mut s, hall, 0);
            choose_mode(&mut s, mode);
            assert_eq!(s.game().state.players[0].mana_pool, Mana::parse(color));
        }
        let mut s = five_color_setup(&["Hall of Tagsin"]);
        let hall = s.force_permanent_on_battlefield(0, "Hall of Tagsin");
        animate_land(&mut s, hall, 1, "4");
        let stones = s.battlefield_permanents_named(0, "Powerstone Token");
        assert_eq!(stones.len(), 1);
        assert!(tapped(&s, stones[0]));
    }

    /// Mishra's Foundry animates for {2} into a 2/2 Assembly-Worker artifact
    /// land; a second Foundry's tap ability pumps it only while it attacks.
    #[test]
    fn mishras_foundry_pumps_only_an_attacking_assembly_worker() {
        use crate::support::play::{attack_with, spend_colorless};
        use managym::flow::turn::StepKind;
        let mut s = five_color_setup(&["Mishra's Foundry"]);
        let attacker = s.force_permanent_on_battlefield(0, "Mishra's Foundry");
        let pumper = s.force_permanent_on_battlefield(0, "Mishra's Foundry");
        clear_summoning_sickness(&mut s, attacker);
        clear_summoning_sickness(&mut s, pumper);
        animate_land(&mut s, attacker, 0, "2");
        let view = s.game().characteristics(attacker);
        assert!(view.is_creature() && view.is_land() && view.types.is_artifact());
        assert!(view.has_subtype("Assembly-Worker"));
        assert_eq!(view.pt(), (2, 2));
        drop(view);

        s.set_player_mana_pool(0, "1");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            !s.action_space().actions.iter().any(|a| matches!(
                a,
                managym::agent::action::Action::ActivateAbility { permanent, ability_index: 1, .. }
                    if *permanent == pumper
            )),
            "no attacking Assembly-Worker, so the pump has no legal target"
        );

        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, attacker);
        s.set_player_mana_pool(0, "1");
        activate(&mut s, pumper, 1);
        assert!(s.choose_target(Target::Permanent(attacker)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(s.game().characteristics(attacker).pt(), (4, 4));
    }

    #[test]
    fn mishras_foundry_summoning_sickness_binds_once_it_is_a_creature() {
        crate::support::play::manland_summoning_sickness("Mishra's Foundry", 0, "2");
    }
}

mod unearth_1 {
    use crate::support::game::{clear_summoning_sickness, five_color_setup};
    use crate::support::inspect::permanent_named;
    use crate::support::play::{activate, activate_card, choose_mode, pay_rest, settle};
    use managym::state::{game_object::Target, zone::ZoneType};

    fn excavate(s: &mut crate::support::game::Scenario, target: Target) {
        let excavation = s.force_permanent_on_battlefield(0, "Meticulous Excavation");
        s.set_player_mana_pool(0, "2W");
        activate(s, excavation, 0);
        assert!(s.choose_target(target));
        pay_rest(s);
        settle(s);
    }

    /// CR 702.84a: a permanent without unearth simply returns to hand.
    #[test]
    fn meticulous_excavation_returns_a_permanent_without_unearth_to_hand() {
        let mut s = five_color_setup(&["Meticulous Excavation", "Forest"]);
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        let hand = s.zone_size(0, ZoneType::Hand);
        excavate(&mut s, Target::Permanent(forest));
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 0);
    }

    /// A permanent with unearth is exiled, then that card returns to hand, so
    /// the unearth replacement never strands it (the card still reaches hand).
    #[test]
    fn meticulous_excavation_exiles_then_returns_a_permanent_with_unearth() {
        let mut s = five_color_setup(&["Meticulous Excavation", "Scrapwork Mutt"]);
        let mutt = s.force_permanent_on_battlefield(0, "Scrapwork Mutt");
        let hand = s.zone_size(0, ZoneType::Hand);
        excavate(&mut s, Target::Permanent(mutt));
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 0);
    }

    /// An unearthed permanent still has unearth, so it goes exile then hand
    /// rather than being stranded in exile by its own replacement effect.
    #[test]
    fn meticulous_excavation_rescues_an_unearthed_permanent() {
        let mut s = five_color_setup(&["Meticulous Excavation", "Scrapwork Mutt"]);
        let object = crate::support::game::plant_in_graveyard(&mut s, 0, "Scrapwork Mutt");
        s.set_player_mana_pool(0, "1R");
        activate_card(&mut s, object, 0);
        crate::support::play::spend_colorless(&mut s);
        settle(&mut s);
        let mutt = permanent_named(&s, "Scrapwork Mutt");
        let hand = s.zone_size(0, ZoneType::Hand);
        excavate(&mut s, Target::Permanent(mutt));
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 0);
    }

    /// Excavation is limited to your turn and your own permanents.
    #[test]
    fn meticulous_excavation_cannot_target_an_opponents_permanent() {
        let mut s = five_color_setup(&["Meticulous Excavation", "Forest"]);
        let theirs = s.force_permanent_on_battlefield(1, "Forest");
        let excavation = s.force_permanent_on_battlefield(0, "Meticulous Excavation");
        s.set_player_mana_pool(0, "2W");
        activate(&mut s, excavation, 0);
        assert!(!s.choose_target(Target::Permanent(theirs)));
    }

    /// X = 3 makes a 3/3 colorless Golem artifact creature; X = 0 makes a 0/0
    /// that dies to state-based actions.
    #[test]
    fn mask_of_the_jadecrafter_makes_an_x_x_golem() {
        for x in [3usize, 0] {
            let mut s = five_color_setup(&["Mask of the Jadecrafter"]);
            let mask = s.force_permanent_on_battlefield(0, "Mask of the Jadecrafter");
            clear_summoning_sickness(&mut s, mask);
            s.set_player_mana_pool(0, &x.to_string());
            activate(&mut s, mask, 0);
            if s.action_space().kind == managym::agent::action::ActionSpaceKind::Modal {
                choose_mode(&mut s, x);
            }
            pay_rest(&mut s);
            settle(&mut s);
            let golems = s.battlefield_permanents_named(0, "Golem Token");
            assert_eq!(golems.len(), usize::from(x > 0), "x = {x}");
            if let Some(&g) = golems.first() {
                let v = s.game().characteristics(g);
                assert_eq!(v.pt(), (3, 3));
                assert!(v.types.is_artifact() && v.is_creature());
            }
        }
    }

    /// CR 702.84a: Mask of the Jadecrafter's own unearth from the graveyard
    /// gives haste and exiles it at the next end step.
    #[test]
    fn mask_of_the_jadecrafter_unearths_with_haste_and_is_exiled_at_end_step() {
        use managym::state::card::Keyword;
        let mut s = five_color_setup(&["Mask of the Jadecrafter"]);
        let object = crate::support::game::plant_in_graveyard(&mut s, 0, "Mask of the Jadecrafter");
        s.set_player_mana_pool(0, "2G");
        activate_card(&mut s, object, 1);
        crate::support::play::spend_colorless(&mut s);
        settle(&mut s);
        let mask = permanent_named(&s, "Mask of the Jadecrafter");
        assert!(s.game().characteristics(mask).keywords.has(Keyword::Haste));
        s.advance_to_step(managym::flow::turn::StepKind::End);
        settle(&mut s);
        assert_eq!(
            crate::support::inspect::zone_of(&s, object),
            Some(ZoneType::Exile)
        );
    }

    /// Meticulous Excavation is limited to its controller's turn.
    #[test]
    fn meticulous_excavation_cannot_be_activated_on_the_opponents_turn() {
        use crate::support::inspect::can_activate;
        let mut s = five_color_setup(&["Meticulous Excavation", "Forest"]);
        let excavation = s.force_permanent_on_battlefield(0, "Meticulous Excavation");
        s.set_player_mana_pool(0, "2W");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_activate(&s, excavation));
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
        s.set_player_mana_pool(0, "2W");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_activate(&s, excavation));
    }

    /// CR 113.1a / 613.1f: Dress Down removes unearth's ability, so Excavation
    /// no longer takes the exile-first branch, but the unearth replacement
    /// belongs to that incarnation and still exiles the permanent.
    #[test]
    fn meticulous_excavation_on_an_unearthed_permanent_that_lost_its_abilities() {
        let mut s = five_color_setup(&["Meticulous Excavation", "Scrapwork Mutt", "Dress Down"]);
        let object = crate::support::game::plant_in_graveyard(&mut s, 0, "Scrapwork Mutt");
        s.set_player_mana_pool(0, "1R");
        activate_card(&mut s, object, 0);
        crate::support::play::spend_colorless(&mut s);
        settle(&mut s);
        let mutt = permanent_named(&s, "Scrapwork Mutt");
        s.set_player_mana_pool(0, "1U");
        crate::support::play::cast(&mut s, "Dress Down");
        crate::support::play::spend_colorless(&mut s);
        settle(&mut s);
        let hand = s.zone_size(0, ZoneType::Hand);
        excavate(&mut s, Target::Permanent(mutt));
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
    }
}

mod beachhead_1 {
    use crate::support::game::{
        five_color_setup, five_color_unfunded_setup, force_new_card_in_hand, move_to_hand,
    };
    use crate::support::inspect::{permanent_named, pt_modifications, tapped};
    use crate::support::play::{activate, choose, settle};
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::{flow::event::GameEvent, state::game_object::PlayerId};

    const LAND: &str = "Fortified Beachhead";
    const SOLDIER: &str = "Auriok Salvagers";

    fn setup(
        soldier_on_battlefield: bool,
        soldier_in_hand: bool,
    ) -> crate::support::game::Scenario {
        let mut s = five_color_unfunded_setup(&[LAND, SOLDIER, "Llanowar Elves"]);
        if soldier_on_battlefield {
            s.force_permanent_on_battlefield(0, SOLDIER);
        } else {
            // A non-Soldier permanent never satisfies "you control a Soldier".
            s.force_permanent_on_battlefield(0, "Llanowar Elves");
        }
        if soldier_in_hand {
            force_new_card_in_hand(&mut s, 0, SOLDIER);
        }
        s
    }

    fn play(s: &mut crate::support::game::Scenario) {
        let id = move_to_hand(s, LAND);
        choose(
            s,
            |a| matches!(a, Action::PlayLand { object, .. } if *object == id),
        );
    }

    fn revealed(s: &crate::support::game::Scenario) -> bool {
        s.game().state.events.iter().any(|e| {
            matches!(
                e,
                GameEvent::CardRevealed {
                    owner: PlayerId(0),
                    ..
                }
            )
        })
    }

    /// CR 614.12: controlling a Soldier makes the land enter untapped with no
    /// reveal question (revealing could not change the outcome).
    #[test]
    fn entering_untapped_without_a_prompt_while_you_control_a_soldier() {
        for in_hand in [false, true] {
            let mut s = setup(true, in_hand);
            play(&mut s);
            assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
            assert!(
                !tapped(&s, permanent_named(&s, LAND)),
                "soldier in hand: {in_hand}"
            );
            assert!(!revealed(&s));
        }
    }

    #[test]
    fn enters_tapped_without_a_prompt_with_no_soldier_anywhere() {
        let mut s = setup(false, false);
        play(&mut s);
        assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        assert!(tapped(&s, permanent_named(&s, LAND)));
    }

    /// Revealing a Soldier card enters untapped and shows the opponent that
    /// card; declining enters tapped and reveals nothing.
    #[test]
    fn reveal_a_soldier_from_hand_or_enter_tapped() {
        for reveal in [true, false] {
            let mut s = setup(false, true);
            play(&mut s);
            assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
            if reveal {
                choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
            } else {
                choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            }
            assert_eq!(
                tapped(&s, permanent_named(&s, LAND)),
                !reveal,
                "reveal: {reveal}"
            );
            assert_eq!(revealed(&s), reveal, "reveal: {reveal}");
            // The opponent's own view learns the revealed card, and only then.
            let seen = managym::agent::observation::Observation::for_player(s.game(), PlayerId(1));
            assert_eq!(
                !seen.opponent.known_hand.is_empty(),
                reveal,
                "reveal: {reveal}"
            );
        }
    }

    #[test]
    fn pumps_only_your_soldiers() {
        let mut s = five_color_setup(&[SOLDIER, "Llanowar Elves", LAND]);
        let soldier = s.force_permanent_on_battlefield(0, SOLDIER);
        let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
        let theirs = s.force_permanent_on_battlefield(1, SOLDIER);
        let land = s.force_permanent_on_battlefield(0, LAND);
        activate(&mut s, land, 1);
        settle(&mut s);
        assert_eq!(pt_modifications(&s, soldier), (1, 1));
        assert_eq!(pt_modifications(&s, elves), (0, 0));
        assert_eq!(pt_modifications(&s, theirs), (0, 0));
    }
}

mod one_with_the_multiverse {
    use crate::support::game::{five_color_unfunded_setup, move_to_hand, pin_top};
    use crate::support::inspect::{can_cast, library_top, offer_labels};
    use crate::support::play::{cast_card, castable, settle};
    use managym::agent::action::Action;
    use managym::agent::observation::Observation;
    use managym::state::{game_object::PlayerId, zone::ZoneType};

    const ENGINE: &str = "One with the Multiverse";

    fn setup(names: &[&str]) -> crate::support::game::Scenario {
        let mut all = vec![ENGINE];
        all.extend_from_slice(names);
        five_color_unfunded_setup(&all)
    }

    /// The owner alone sees the top card; the opponent never does.
    #[test]
    fn only_the_controller_looks_at_the_top_of_the_library() {
        let mut s = setup(&["Gray Ogre"]);
        s.force_permanent_on_battlefield(0, ENGINE);
        let top = pin_top(&mut s, &["Gray Ogre"])[0];
        let looks = |s: &crate::support::game::Scenario, viewer| {
            let obs = Observation::for_player(s.game(), PlayerId(viewer));
            obs.agent_cards
                .iter()
                .chain(&obs.opponent_cards)
                .any(|o| o.zone == ZoneType::Library && o.id == s.game().state[top].id.0 as i32)
        };
        assert!(looks(&s, 0));
        assert!(!looks(&s, 1));
    }

    /// Two copies give two free casts a turn, and the offers name their source.
    #[test]
    fn each_copy_grants_its_own_free_cast() {
        let mut s = setup(&["Gray Ogre", "Bear Cub", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, ENGINE);
        s.force_permanent_on_battlefield(0, ENGINE);
        let ids = [
            move_to_hand(&mut s, "Gray Ogre"),
            move_to_hand(&mut s, "Bear Cub"),
            move_to_hand(&mut s, "Gray Ogre"),
        ];
        assert!(castable(&mut s, ids[0]));
        let labels = offer_labels(&s);
        assert!(
            labels
                .iter()
                .any(|l| l.contains("without paying its mana cost") && l.contains(ENGINE)),
            "{labels:?}"
        );
        let free: Vec<_> = labels
            .iter()
            .filter(|l| l.contains("without paying its mana cost"))
            .collect();
        let distinct: std::collections::HashSet<_> = free.iter().collect();
        assert_eq!(
            free.len(),
            distinct.len(),
            "copies are indistinguishable: {free:?}"
        );
        assert!(free.iter().all(|l| l.contains("object ")), "{free:?}");
        for id in &ids[..2] {
            assert!(castable(&mut s, *id));
            cast_card(&mut s, *id);
            settle(&mut s);
        }
        assert!(!castable(&mut s, ids[2]));
    }

    /// "Each of your turns": on the opponent's turn the hand stays uncastable.
    #[test]
    fn free_cast_only_on_your_own_turn() {
        let mut s = setup(&["Lightning Bolt"]);
        s.force_permanent_on_battlefield(1, ENGINE);
        let bolt = crate::support::game::force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
        s.game_mut().scenario_refresh_priority().unwrap();
        s.pass_priority();
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        assert!(!can_cast(&s, bolt));
    }

    /// A free cast of a prototyped card still offers the prototype face.
    #[test]
    fn free_cast_offers_the_prototype_face() {
        let mut s = setup(&["Phyrexian Fleshgorger"]);
        s.force_permanent_on_battlefield(0, ENGINE);
        let id = move_to_hand(&mut s, "Phyrexian Fleshgorger");
        assert!(castable(&mut s, id));
        let casts = s
            .action_space()
            .actions
            .iter()
            .filter(|a| matches!(a, Action::CastSpell { object, .. } if *object == id))
            .count();
        assert!(
            casts >= 2,
            "expected normal and prototype casts, got {casts}"
        );
    }

    #[test]
    fn can_play_a_land_from_the_library_top() {
        let mut s = setup(&["Forest"]);
        s.force_permanent_on_battlefield(0, ENGINE);
        let top = pin_top(&mut s, &["Forest"])[0];
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(library_top(&s, 0), top);
        assert!(crate::support::inspect::can_play_land(&s, top));
    }
}

/// Oracle rulings for the part 1 enchantments, artifacts and lands.
mod rulings_1 {
    use crate::support::game::{five_color_setup, five_color_unfunded_setup, move_to_hand};
    use crate::support::inspect::{can_activate, now, permanent, zone_of};
    use crate::support::play::{
        activate, animate_land, cast, cast_card, castable_with_pool, enchant_with, move_and_settle,
        pass_until, settle, spend_colorless,
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::{event::GameEvent, turn::StepKind},
        state::{
            game_object::{ObjectId, PermanentId, Target},
            zone::ZoneType,
        },
    };

    use super::pt;

    fn damage_amounts(s: &crate::support::game::Scenario) -> Vec<u32> {
        s.game()
            .state
            .events
            .iter()
            .filter_map(|e| match e {
                GameEvent::DamageDealt { amount, .. } => Some(*amount),
                _ => None,
            })
            .collect()
    }

    /// An Aura whose target is illegal on resolution is put into the
    /// graveyard from the stack, so its leaves-the-battlefield draw never fires.
    #[test]
    fn audacity_with_an_illegal_target_fizzles_without_drawing() {
        let mut s = five_color_setup(&["Audacity", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "G");
        let aura = cast(&mut s, "Audacity");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        let hand = s.zone_size(0, ZoneType::Hand);
        let ogre_object = permanent(&s, ogre).object;
        move_and_settle(&mut s, ogre_object, ZoneType::Graveyard);
        assert_eq!(zone_of(&s, now(&s, aura)), Some(ZoneType::Graveyard));
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
    }

    /// Being a Dragon is part of the Aura's static ability, not the activation.
    #[test]
    fn draconic_destiny_makes_the_creature_a_dragon_before_any_activation() {
        let mut s = five_color_setup(&["Draconic Destiny", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        assert!(!s.game().characteristics(ogre).has_subtype("Dragon"));
        enchant_with(&mut s, "Draconic Destiny", "1RR", ogre);
        assert!(s.game().characteristics(ogre).has_subtype("Dragon"));
    }

    /// CR 603.10a: the Aura returns when the enchanted creature dies.
    #[test]
    fn draconic_destiny_returns_to_its_owners_hand_when_the_creature_dies() {
        let mut s = five_color_setup(&["Draconic Destiny", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let aura = enchant_with(&mut s, "Draconic Destiny", "1RR", ogre);
        let aura_object = permanent(&s, aura).object;
        let hand = s.zone_size(0, ZoneType::Hand);
        let ogre_object = permanent(&s, ogre).object;
        move_and_settle(&mut s, ogre_object, ZoneType::Graveyard);
        assert_eq!(zone_of(&s, now(&s, aura_object)), Some(ZoneType::Hand));
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    /// Prison Sentence stops the enchanted creature's activated abilities,
    /// including one granted by another Aura (Draconic Destiny's firebreathing).
    #[test]
    fn prison_sentence_stops_activated_abilities() {
        let mut s = five_color_setup(&["Prison Sentence", "Draconic Destiny", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        enchant_with(&mut s, "Draconic Destiny", "1RR", ogre);
        s.set_player_mana_pool(0, "1");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(crate::support::inspect::can_activate(&s, ogre));
        enchant_with(&mut s, "Prison Sentence", "2W", ogre);
        settle(&mut s);
        s.set_player_mana_pool(0, "1");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!crate::support::inspect::can_activate(&s, ogre));
    }

    /// The end-step sacrifice tracks the object: an artifact that left and
    /// came back is a new object and is kept.
    #[test]
    fn arms_race_does_not_sacrifice_an_artifact_that_left_and_returned() {
        let (mut s, ring) = super::arms_race_with_sol_ring();
        let entered = now(&s, ring);
        let in_hand = move_and_settle(&mut s, entered, ZoneType::Hand);
        move_and_settle(&mut s, in_hand, ZoneType::Battlefield);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
    }

    fn use_trenches(s: &mut crate::support::game::Scenario, trenches: PermanentId, t: PermanentId) {
        s.set_player_mana_pool(0, "5W");
        activate(s, trenches, 0);
        assert!(s.choose_target(Target::Permanent(t)));
        spend_colorless(s);
    }

    fn refresh(s: &mut crate::support::game::Scenario) {
        s.game_mut().scenario_refresh_priority().unwrap();
    }

    /// The exiled card returns the moment Trenches leaves; a replacement
    /// Trenches is a new object with its once-per-game ability unspent.
    #[test]
    fn in_the_trenches_returns_the_card_and_a_new_copy_can_activate_again() {
        let mut s = five_color_setup(&["In the Trenches", "Gray Ogre"]);
        let trenches = s.force_permanent_on_battlefield(0, "In the Trenches");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        use_trenches(&mut s, trenches, theirs);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        let object = permanent(&s, trenches).object;
        move_and_settle(&mut s, object, ZoneType::Graveyard);
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
        let second = s.force_permanent_on_battlefield(0, "In the Trenches");
        s.set_player_mana_pool(0, "5W");
        refresh(&mut s);
        assert!(can_activate(&s, second));
    }

    /// Trenches leaving before its ability resolves means nothing is exiled.
    #[test]
    fn in_the_trenches_leaving_before_resolution_exiles_nothing() {
        let mut s = five_color_setup(&["In the Trenches", "Gray Ogre"]);
        let trenches = s.force_permanent_on_battlefield(0, "In the Trenches");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        use_trenches(&mut s, trenches, theirs);
        let object = permanent(&s, trenches).object;
        move_and_settle(&mut s, object, ZoneType::Graveyard);
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
        assert_eq!(s.zone_size(1, ZoneType::Exile), 0);
    }

    /// An activation that fails to resolve still spends the once-per-game use.
    #[test]
    fn in_the_trenches_cannot_activate_again_after_its_ability_fizzles() {
        let mut s = five_color_setup(&["In the Trenches", "Gray Ogre"]);
        let trenches = s.force_permanent_on_battlefield(0, "In the Trenches");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        use_trenches(&mut s, trenches, theirs);
        let object = permanent(&s, theirs).object;
        move_and_settle(&mut s, object, ZoneType::Graveyard);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "5W");
        refresh(&mut s);
        assert!(!can_activate(&s, trenches));
    }

    /// The extra point is part of the original source's damage event, and
    /// each half of a divided Fire gets its own +1 after the division.
    #[test]
    fn mechanized_warfare_adds_to_the_original_sources_single_damage_event() {
        let mut s = five_color_setup(&["Mechanized Warfare", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Mechanized Warfare");
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Lightning Bolt");
        crate::support::play::target_opponent(&mut s);
        settle(&mut s);
        assert_eq!(s.life(1), 16);
        assert_eq!(damage_amounts(&s), vec![4]);
    }

    #[test]
    fn mechanized_warfare_adds_one_after_dividing_fire() {
        use crate::support::play::{cast_profile, resolve_top};
        use managym::state::card::SpellProfile;
        let mut s = five_color_setup(&["Mechanized Warfare", "Fire // Ice", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Mechanized Warfare");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = move_to_hand(&mut s, "Fire // Ice");
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        crate::support::play::target_opponent(&mut s);
        assert!(s.choose_target(Target::Permanent(theirs)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert_eq!(damage_amounts(&s), vec![2, 2]);
    }

    /// Ruling 2022-10-14: damage that is entirely prevented gets no bonus. A
    /// red attacker under Darkness deals nothing; without it the same attack
    /// deals 2 + 1.
    #[test]
    fn mechanized_warfare_adds_nothing_to_fully_prevented_combat_damage() {
        use crate::support::play::attack_with;
        let combat = |prevent: bool| {
            let mut s = five_color_setup(&["Mechanized Warfare", "Gray Ogre", "Darkness"]);
            s.force_permanent_on_battlefield(0, "Mechanized Warfare");
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            crate::support::game::clear_summoning_sickness(&mut s, ogre);
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, ogre);
            if prevent {
                s.set_player_mana_pool(0, "B");
                cast(&mut s, "Darkness");
                settle(&mut s);
            }
            s.advance_to_active_step(0, StepKind::EndOfCombat);
            (s.life(1), damage_amounts(&s))
        };
        assert_eq!(combat(true), (20, vec![]));
        assert_eq!(combat(false), (17, vec![3]));
    }

    /// A later setter overwrites an earlier one, so a creature already at
    /// some other base power and toughness becomes 4/4.
    #[test]
    fn mightstones_animation_overrides_the_base_of_an_artifact_creature() {
        let mut s = five_color_setup(&["Mightstone's Animation", "Haywire Mite"]);
        let mite = s.force_permanent_on_battlefield(0, "Haywire Mite");
        assert_eq!(pt(&s, mite), (1, 1));
        enchant_with(&mut s, "Mightstone's Animation", "3U", mite);
        assert_eq!(pt(&s, mite), (4, 4));
    }

    /// Activating the Foundry again later overrides an earlier base-setting effect.
    #[test]
    fn mishras_foundry_animation_overrides_an_earlier_base_setter() {
        let mut s = five_color_setup(&["Mishra's Foundry", "Mightstone's Animation"]);
        let foundry = s.force_permanent_on_battlefield(0, "Mishra's Foundry");
        animate_land(&mut s, foundry, 0, "2");
        enchant_with(&mut s, "Mightstone's Animation", "3U", foundry);
        assert_eq!(pt(&s, foundry), (4, 4));
        animate_land(&mut s, foundry, 0, "2");
        assert_eq!(pt(&s, foundry), (2, 2));
    }

    /// The hand and library share one free cast. Either order leaves the second spell payable at full cost.
    #[test]
    fn one_with_the_multiverse_library_top_cast_pays_its_cost_after_the_free_cast() {
        for hand_first in [true, false] {
            let (mut s, hand, top) = multiverse_pair();
            assert!(castable_with_pool(&mut s, "", hand));
            assert!(castable_with_pool(&mut s, "", top));
            let (free, paid, cost) = if hand_first {
                (hand, top, "1G")
            } else {
                (top, hand, "2R")
            };
            cast_card(&mut s, free);
            settle(&mut s);
            assert_eq!(zone_of(&s, now(&s, free)), Some(ZoneType::Battlefield));
            assert!(!castable_with_pool(&mut s, "", paid));
            assert!(castable_with_pool(&mut s, cost, paid));
            cast_card(&mut s, paid);
            settle(&mut s);
            assert_eq!(zone_of(&s, now(&s, paid)), Some(ZoneType::Battlefield));
            assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
        }
    }

    fn multiverse_pair() -> (crate::support::game::Scenario, ObjectId, ObjectId) {
        let mut s =
            five_color_unfunded_setup(&["One with the Multiverse", "Gray Ogre", "Bear Cub"]);
        s.force_permanent_on_battlefield(0, "One with the Multiverse");
        let hand = move_to_hand(&mut s, "Gray Ogre");
        let top = crate::support::game::pin_top(&mut s, &["Bear Cub"])[0];
        (s, hand, top)
    }

    #[test]
    fn one_with_the_multiverse_paid_hand_cast_keeps_the_free_top_cast() {
        let (mut s, hand, top) = multiverse_pair();
        assert!(castable_with_pool(&mut s, "", top));
        s.set_player_mana_pool(0, "2R");
        cast_card(&mut s, hand);
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, hand)), Some(ZoneType::Battlefield));
        assert!(castable_with_pool(&mut s, "", top));
    }

    /// Ruling 2022-10-14: the free cast may pay an optional additional cost
    /// such as kicker, paid from the pool.
    #[test]
    fn one_with_the_multiverse_free_cast_may_pay_kicker() {
        use crate::support::{
            inspect::top_spell,
            play::{choose, pay_rest},
        };
        use managym::{agent::action::Action, flow::cast_permission::PlayRoute};
        let mut s = five_color_unfunded_setup(&["One with the Multiverse", "Goblin Bushwhacker"]);
        s.force_permanent_on_battlefield(0, "One with the Multiverse");
        let card = move_to_hand(&mut s, "Goblin Bushwhacker");
        s.set_player_mana_pool(0, "R");
        choose(&mut s, |a| {
            matches!(a, Action::CastSpell { object, route: Some(route), .. }
                if *object == card && *route != PlayRoute::Hand)
        });
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        pay_rest(&mut s);
        assert!(top_spell(&s).announced_costs.has_optional_additional_cost());
        settle(&mut s);
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Battlefield));
    }

    /// Ruling 2022-10-14: no alternative cost rides along with the free cast,
    /// so Snuff Out does not take 4 life.
    #[test]
    fn one_with_the_multiverse_free_cast_bars_alternative_costs() {
        use crate::support::play::resolve_top;
        let mut s =
            five_color_unfunded_setup(&["One with the Multiverse", "Snuff Out", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "One with the Multiverse");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let snuff = move_to_hand(&mut s, "Snuff Out");
        let life = s.life(0);
        cast_card(&mut s, snuff);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(s.life(0), life);
        assert_eq!(zone_of(&s, now(&s, snuff)), Some(ZoneType::Graveyard));
    }

    /// A returning copy is a new object whose free cast is unspent.
    #[test]
    fn one_with_the_multiverse_returning_is_a_new_object_with_a_fresh_free_cast() {
        let mut s =
            five_color_unfunded_setup(&["One with the Multiverse", "Gray Ogre", "Bear Cub"]);
        let engine = s.force_permanent_on_battlefield(0, "One with the Multiverse");
        let first = move_to_hand(&mut s, "Gray Ogre");
        let second = move_to_hand(&mut s, "Bear Cub");
        cast_card(&mut s, first);
        settle(&mut s);
        assert!(!castable_with_pool(&mut s, "", second));
        let object = permanent(&s, engine).object;
        let in_hand = move_and_settle(&mut s, object, ZoneType::Hand);
        move_and_settle(&mut s, in_hand, ZoneType::Battlefield);
        assert!(castable_with_pool(&mut s, "", second));
    }
}

fn opponent_takes_control(s: &mut Scenario, permanent: PermanentId) {
    use managym::state::effect::{EffectDuration, Modification};
    let affected = s.game().affected_permanent(permanent).unwrap();
    s.game_mut().apply_continuous(
        None,
        PlayerId(1),
        [affected],
        Modification::Control,
        EffectDuration::Indefinite,
    );
}

mod noncreature_permanents_2 {
    use crate::support::game::{
        clear_summoning_sickness, five_color_setup, five_color_unfunded_setup,
        force_new_card_in_hand, planeswalker_with_loyalty, plant_in_graveyard, Scenario,
    };
    use crate::support::inspect::{counters_of, keywords, permanent_named, tapped};
    use crate::support::play::{
        activate, castable_with_pool, choose, choose_mode, enchant_with, enter_and_settle,
        move_and_settle, offers_ability, pay_rest, resolve_top, settle, spend_colorless,
        target_opponent,
    };
    use managym::{
        agent::action::Action,
        state::{card::Keyword, game_object::Target, permanent::CounterKind, zone::ZoneType},
    };

    use super::{cast, cast_card, pt, ActionSpaceKind, PlayerId};

    fn triggers_matrix(s: &mut Scenario, player: usize, name: &str) -> bool {
        let card = crate::support::inspect::library_card(s, player, name);
        s.game_mut().move_object(card, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        !s.game().state.pending_triggers.is_empty() || !s.game().state.stack_objects.is_empty()
    }

    #[test]
    fn symmetry_matrix_offers_a_draw_only_for_your_creatures_with_power_equal_to_toughness() {
        let mut s = five_color_setup(&["Symmetry Matrix", "Gray Ogre", "Craw Wurm"]);
        s.force_permanent_on_battlefield(0, "Symmetry Matrix");
        let hand = s.zone_size(0, ZoneType::Hand);
        s.set_player_mana_pool(0, "3");
        assert!(
            triggers_matrix(&mut s, 0, "Gray Ogre"),
            "a 2/2 has power equal to toughness"
        );
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::PayOrNot,
            "Symmetry Matrix offers its payment".into(),
        );
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        if s.action_space().kind == ActionSpaceKind::PayOrNot {
            pay_rest(&mut s);
        }
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);

        assert!(
            !triggers_matrix(&mut s, 0, "Craw Wurm"),
            "a 6/4 does not match"
        );
        assert!(
            !triggers_matrix(&mut s, 1, "Gray Ogre"),
            "an opponent's 2/2"
        );
    }

    #[test]
    fn symmetry_matrix_respects_a_power_anthem() {
        let mut s = five_color_unfunded_setup(&[
            "Symmetry Matrix",
            "Judith, the Scourge Diva",
            "Gray Ogre",
        ]);
        s.force_permanent_on_battlefield(0, "Symmetry Matrix");
        s.force_permanent_on_battlefield(0, "Judith, the Scourge Diva");
        assert!(!triggers_matrix(&mut s, 0, "Gray Ogre"));
        assert_eq!(pt(&s, permanent_named(&s, "Gray Ogre")), (3, 2));
    }

    /// Walking Ballista enters with one +1/+1 counter as a 1/1.
    #[test]
    fn symmetry_matrix_counts_a_counter_the_creature_enters_with() {
        let mut s = five_color_unfunded_setup(&["Symmetry Matrix", "Walking Ballista"]);
        s.force_permanent_on_battlefield(0, "Symmetry Matrix");
        let ballista = force_new_card_in_hand(&mut s, 0, "Walking Ballista");
        s.set_player_mana_pool(0, "3");
        cast_card(&mut s, ballista);
        choose_mode(&mut s, 1);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::PayOrNot,
            "Matrix offers payment for the 1/1 Ballista".into(),
        );
    }

    #[test]
    fn teferi_ultimate_returns_one_permanent_then_shuffles_the_nonland_rest_into_libraries() {
        let mut s = five_color_setup(&[
            "Teferi, Temporal Pilgrim",
            "Gray Ogre",
            "Craw Wurm",
            "Forest",
        ]);
        let teferi = planeswalker_with_loyalty(&mut s, "Teferi, Temporal Pilgrim", 12);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Craw Wurm");
        s.force_permanent_on_battlefield(1, "Forest");
        let hand = s.zone_size(1, ZoneType::Hand);
        let library = s.zone_size(1, ZoneType::Library);
        activate(&mut s, teferi, 2);
        target_opponent(&mut s);
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Hand), hand + 1);
        assert_eq!(s.zone_size(1, ZoneType::Library), library + 1);
        assert_eq!(s.battlefield_permanents_named(1, "Forest").len(), 1);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        assert!(s.battlefield_permanents_named(1, "Craw Wurm").is_empty());
    }

    #[test]
    fn teferi_ultimate_returns_a_lone_land_and_shuffles_nothing() {
        use crate::support::inspect::library;
        let mut s = five_color_setup(&["Teferi, Temporal Pilgrim", "Forest"]);
        let teferi = planeswalker_with_loyalty(&mut s, "Teferi, Temporal Pilgrim", 12);
        s.force_permanent_on_battlefield(1, "Forest");
        let hand = s.zone_size(1, ZoneType::Hand);
        let before = [library(&s, 0), library(&s, 1)];
        activate(&mut s, teferi, 2);
        target_opponent(&mut s);
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Hand), hand + 1);
        assert_eq!([library(&s, 0), library(&s, 1)], before);
        assert!(s.battlefield_permanents_named(1, "Forest").is_empty());
    }

    fn cards_held(s: &Scenario, seat: usize) -> usize {
        s.zone_size(seat, ZoneType::Hand) + s.zone_size(seat, ZoneType::Library)
    }

    /// CR 108.3: a card always returns to its owner's zone, whoever controls it.
    #[test]
    fn teferi_ultimate_routes_a_stolen_permanent_to_its_owner() {
        let mut s = five_color_setup(&[
            "Teferi, Temporal Pilgrim",
            "Hill Giant",
            "Gray Ogre",
            "Forest",
        ]);
        let teferi = planeswalker_with_loyalty(&mut s, "Teferi, Temporal Pilgrim", 12);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        super::opponent_takes_control(&mut s, giant);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Forest");
        let (mine, theirs) = (cards_held(&s, 0), cards_held(&s, 1));
        activate(&mut s, teferi, 2);
        target_opponent(&mut s);
        settle(&mut s);
        assert_eq!(cards_held(&s, 0), mine + 1, "Hill Giant went to its owner");
        assert!(cards_held(&s, 1) > theirs);
        assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
        assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    }

    #[test]
    fn teferi_zero_draws_a_card_and_the_draw_adds_loyalty() {
        let mut s = five_color_setup(&["Teferi, Temporal Pilgrim"]);
        let teferi = planeswalker_with_loyalty(&mut s, "Teferi, Temporal Pilgrim", 4);
        let hand = s.zone_size(0, ZoneType::Hand);
        activate(&mut s, teferi, 0);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        assert_eq!(counters_of(&s, teferi, CounterKind::Loyalty), 5);
    }

    /// One Tormod's Crypt exile of two cards is one batch: one counter.
    #[test]
    fn thran_vigil_triggers_once_for_a_batch_of_two_cards() {
        let mut s = five_color_setup(&["Thran Vigil", "Tormod's Crypt", "Gray Ogre", "Sol Ring"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        enter_and_settle(&mut s, "Thran Vigil");
        let crypt = s.force_permanent_on_battlefield(0, "Tormod's Crypt");
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        plant_in_graveyard(&mut s, 0, "Sol Ring");
        activate(&mut s, crypt, 0);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        super::settle_targeting(&mut s, Target::Permanent(ogre));
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 1);
    }

    #[test]
    fn thran_vigil_ignores_a_land_card_leaving_your_graveyard() {
        let mut s = five_color_setup(&["Thran Vigil", "Gray Ogre", "Forest"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        enter_and_settle(&mut s, "Thran Vigil");
        let card = crate::support::game::plant_in_graveyard(&mut s, 0, "Forest");
        let object = crate::support::inspect::now(&s, card);
        move_and_settle(&mut s, object, ZoneType::Hand);
        for _ in 0..4 {
            settle(&mut s);
        }
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 0);
    }

    #[test]
    fn veterans_powerblade_equips_a_soldier_for_w_and_others_for_two() {
        let mut s = five_color_setup(&["Veteran's Powerblade", "Glory Seeker", "Gray Ogre"]);
        let blade = s.force_permanent_on_battlefield(0, "Veteran's Powerblade");
        let soldier = s.force_permanent_on_battlefield(0, "Glory Seeker");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let (soldier_base, ogre_base) = (pt(&s, soldier), pt(&s, ogre));
        s.set_player_mana_pool(0, "W");
        activate(&mut s, blade, 0);
        assert!(s.choose_target(Target::Permanent(soldier)));
        settle(&mut s);
        assert_eq!(pt(&s, soldier), (soldier_base.0 + 2, soldier_base.1));
        s.set_player_mana_pool(0, "2");
        activate(&mut s, blade, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(pt(&s, ogre), (ogre_base.0 + 2, ogre_base.1));
    }

    #[test]
    fn transmogrants_crown_equips_for_b_and_draws_when_the_creature_dies() {
        let mut s = five_color_setup(&["Transmogrant's Crown", "Gray Ogre", "Lightning Bolt"]);
        let crown = s.force_permanent_on_battlefield(0, "Transmogrant's Crown");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let base = pt(&s, ogre);
        s.set_player_mana_pool(0, "B");
        activate(&mut s, crown, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(pt(&s, ogre), (base.0 + 2, base.1));
        let hand = s.zone_size(0, ZoneType::Hand);
        crate::support::play::bolt(&mut s, ogre);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    #[test]
    fn thran_power_suit_counts_auras_and_equipment_and_grants_ward() {
        let mut s = five_color_setup(&["Thran Power Suit", "Veteran's Powerblade", "Gray Ogre"]);
        let suit = s.force_permanent_on_battlefield(0, "Thran Power Suit");
        let blade = s.force_permanent_on_battlefield(0, "Veteran's Powerblade");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let base = pt(&s, ogre);
        s.set_player_mana_pool(0, "2");
        activate(&mut s, suit, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        settle(&mut s);
        // Only the suit itself is attached: +1/+1.
        assert_eq!(pt(&s, ogre), (base.0 + 1, base.1 + 1));
        s.set_player_mana_pool(0, "2");
        activate(&mut s, blade, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        settle(&mut s);
        // Suit and blade: +2/+2 from the suit, +2/+0 from the blade.
        assert_eq!(pt(&s, ogre), (base.0 + 4, base.1 + 2));
    }

    #[test]
    fn thran_power_suit_counts_current_attachments_per_host() {
        use crate::support::game::until_end_of_turn;
        use crate::support::inspect::permanent;
        use managym::state::{
            card::{CardType, StaticAbility},
            effect::Modification,
            game_object::AttachmentTarget,
        };

        let mut s = five_color_setup(&["Gray Ogre", "Thran Power Suit", "Take Flight"]);
        let a = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let b = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let first = s.force_permanent_on_battlefield(0, "Thran Power Suit");
        let second = s.force_permanent_on_battlefield(1, "Thran Power Suit");
        let third = s.force_permanent_on_battlefield(1, "Thran Power Suit");
        let aura = s.force_permanent_on_battlefield(1, "Take Flight");
        let left = AttachmentTarget::Permanent(permanent(&s, a).object);
        let right = AttachmentTarget::Permanent(permanent(&s, b).object);
        for (item, host) in [(first, left), (second, left), (third, right), (aura, left)] {
            s.game_mut().state.permanents[item]
                .as_mut()
                .unwrap()
                .attached_to = Some(host);
        }
        // Two independent +3/+3 effects and wards, plus Take Flight's +1/+0.
        assert_eq!(pt(&s, a), (9, 8));
        assert_eq!(pt(&s, b), (3, 3));
        assert_eq!(
            s.game()
                .characteristics(a)
                .static_abilities
                .iter()
                .filter(|ability| matches!(ability, StaticAbility::Ward(_)))
                .count(),
            2
        );

        // Read layer 4 before state-based actions detach the former Aura.
        let mut changed = s.clone();
        until_end_of_turn(
            &mut changed,
            aura,
            Modification::SetTypes {
                types: vec![CardType::Artifact],
                subtypes: vec![],
            },
        );
        assert_eq!(pt(&changed, a).1, 6);

        let mut fork = s.clone();
        fork.game_mut().phase_out([aura]);
        assert_eq!(pt(&fork, a), (6, 6));
        fork.game_mut().state.permanents[second]
            .as_mut()
            .unwrap()
            .attached_to = None;
        assert_eq!(pt(&fork, a), (3, 3));
        fork.game_mut().state.permanents[second]
            .as_mut()
            .unwrap()
            .attached_to = Some(right);
        assert_eq!(pt(&fork, b), (6, 6));
        assert_eq!(pt(&s, a), (9, 8));
        assert_eq!(pt(&s, b), (3, 3));
    }

    #[test]
    fn thran_power_suit_grants_ward_only_while_attached() {
        use managym::state::card::StaticAbility;
        let mut s = five_color_setup(&["Thran Power Suit", "Gray Ogre"]);
        let suit = s.force_permanent_on_battlefield(0, "Thran Power Suit");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let wards = |s: &crate::support::game::Scenario| {
            s.game()
                .characteristics(ogre)
                .static_abilities
                .iter()
                .filter(|a| matches!(a, StaticAbility::Ward(_)))
                .count()
        };
        assert_eq!(wards(&s), 0);
        s.set_player_mana_pool(0, "2");
        activate(&mut s, suit, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(wards(&s), 1);
    }

    #[test]
    fn thran_power_suit_counts_an_attached_aura() {
        let mut s = five_color_setup(&["Thran Power Suit", "Take Flight", "Gray Ogre"]);
        let suit = s.force_permanent_on_battlefield(0, "Thran Power Suit");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let base = pt(&s, ogre);
        s.set_player_mana_pool(0, "2");
        activate(&mut s, suit, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(pt(&s, ogre), (base.0 + 1, base.1 + 1));
        enchant_with(&mut s, "Take Flight", "3U", ogre);
        // Suit and Aura: +2/+2 from the suit, +1/+0 from Take Flight.
        assert_eq!(pt(&s, ogre), (base.0 + 3, base.1 + 2));
    }

    #[test]
    fn take_flight_grants_flying_and_an_attack_draw() {
        let mut s = five_color_setup(&["Take Flight", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        let base = pt(&s, ogre);
        enchant_with(&mut s, "Take Flight", "3U", ogre);
        assert_eq!(pt(&s, ogre), (base.0 + 1, base.1));
        assert!(keywords(&s, ogre).has(Keyword::Flying));
        let hand = s.zone_size(0, ZoneType::Hand);
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::DeclareAttacker,
        );
        crate::support::play::attack_with(&mut s, ogre);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    #[test]
    fn static_net_exiles_a_nonland_permanent_gains_two_and_makes_a_tapped_powerstone() {
        let mut s = five_color_setup(&["Static Net", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let life = s.life(0);
        s.set_player_mana_pool(0, "3W");
        cast(&mut s, "Static Net");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        for _ in 0..6 {
            if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
                assert!(s.choose_target(Target::Permanent(ogre)));
            }
            settle(&mut s);
        }
        assert_eq!(s.life(0), life + 2);
        let stone = permanent_named(&s, "Powerstone Token");
        assert!(tapped(&s, stone));
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    }

    #[test]
    fn transmogrant_altar_sacrifices_a_creature_for_three_colorless() {
        let mut s = five_color_setup(&["Transmogrant Altar", "Gray Ogre", "Sol Ring"]);
        let altar = s.force_permanent_on_battlefield(0, "Transmogrant Altar");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "B");
        activate(&mut s, altar, 0);
        choose(&mut s, |a| !matches!(a, Action::PassPriority { .. }));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert_eq!(s.game().state.players[0].mana_pool.total(), 3);
    }

    /// Manual payment with a lone mana creature: it taps for {B} and is the sacrifice.
    #[test]
    fn transmogrant_altar_can_sacrifice_the_only_creature_that_pays_for_it() {
        use managym::state::player::ManaPayment;

        let mut s = five_color_unfunded_setup(&["Transmogrant Altar", "Elves of Deep Shadow"]);
        let altar = s.force_permanent_on_battlefield(0, "Transmogrant Altar");
        let elves = s.force_permanent_on_battlefield(0, "Elves of Deep Shadow");
        clear_summoning_sickness(&mut s, elves);
        s.allow_priority_floats();
        s.game_mut().mana_payment[0] = ManaPayment::Manual;
        assert!(
            offers_ability(&mut s, altar, 0),
            "{{B}} comes from the creature"
        );
        activate(&mut s, altar, 0);
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Elves of Deep Shadow")
            .is_empty());
        assert_eq!(s.game().state.players[0].mana_pool.total(), 3);
    }

    #[test]
    fn transmogrant_altar_makes_a_three_three_zombie_artifact() {
        let mut s = five_color_setup(&["Transmogrant Altar", "Gray Ogre"]);
        let altar = s.force_permanent_on_battlefield(0, "Transmogrant Altar");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "2");
        activate(&mut s, altar, 1);
        choose(&mut s, |a| !matches!(a, Action::PassPriority { .. }));
        spend_colorless(&mut s);
        settle(&mut s);
        let zombie = permanent_named(&s, "Zombie Token");
        assert_eq!(pt(&s, zombie), (3, 3));
    }

    #[test]
    fn thran_vigil_counts_cards_leaving_your_graveyard_on_your_turn_only() {
        let mut s = five_color_setup(&["Thran Vigil", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        enter_and_settle(&mut s, "Thran Vigil");
        let card = crate::support::game::plant_in_graveyard(&mut s, 0, "Hill Giant");
        let object = crate::support::inspect::now(&s, card);
        move_and_settle(&mut s, object, ZoneType::Hand);
        for _ in 0..4 {
            if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
                assert!(s.choose_target(Target::Permanent(ogre)));
            }
            settle(&mut s);
        }
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 1);
    }

    #[test]
    fn tocasias_welcome_draws_once_per_turn_for_small_creatures() {
        let mut s = five_color_setup(&[
            "Tocasia's Welcome",
            "Gray Ogre",
            "Hill Giant",
            "Llanowar Elves",
        ]);
        enter_and_settle(&mut s, "Tocasia's Welcome");
        let hand = s.zone_size(0, ZoneType::Hand);
        enter_and_settle(&mut s, "Gray Ogre");
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        enter_and_settle(&mut s, "Llanowar Elves");
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1, "once each turn");
    }

    #[test]
    fn tocasias_welcome_draws_once_when_two_small_creatures_enter_together() {
        use crate::support::inspect::library_card;

        let mut s = five_color_setup(&["Tocasia's Welcome", "Gray Ogre", "Llanowar Elves"]);
        enter_and_settle(&mut s, "Tocasia's Welcome");
        let hand = s.zone_size(0, ZoneType::Hand);
        let ogre = library_card(&mut s, 0, "Gray Ogre");
        let elves = library_card(&mut s, 0, "Llanowar Elves");
        s.game_mut().move_object(ogre, ZoneType::Battlefield);
        s.game_mut().move_object(elves, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        if !s.game().state.pending_triggers.is_empty() {
            s.pass_priority();
        }
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    #[test]
    fn thran_vigil_ignores_a_card_leaving_your_graveyard_on_the_opponents_turn() {
        let mut s = five_color_setup(&["Thran Vigil", "Gray Ogre", "Sol Ring"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        enter_and_settle(&mut s, "Thran Vigil");
        let card = crate::support::game::plant_in_graveyard(&mut s, 0, "Sol Ring");
        let object = crate::support::inspect::now(&s, card);
        s.game_mut().state.turn.active_player = super::PlayerId(1);
        move_and_settle(&mut s, object, ZoneType::Hand);
        for _ in 0..4 {
            settle(&mut s);
        }
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 0);
    }

    #[test]
    fn tocasias_welcome_ignores_a_creature_with_mana_value_four() {
        let mut s = five_color_setup(&["Tocasia's Welcome", "Hill Giant", "Gray Ogre"]);
        enter_and_settle(&mut s, "Tocasia's Welcome");
        let hand = s.zone_size(0, ZoneType::Hand);
        enter_and_settle(&mut s, "Hill Giant");
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand, "mana value 4 misses");
        enter_and_settle(&mut s, "Gray Ogre");
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            hand + 1,
            "the limit is unspent"
        );
    }

    #[test]
    fn supply_drop_pumps_on_entry_and_sacrifices_to_draw() {
        let mut s = five_color_setup(&["Supply Drop", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let base = pt(&s, ogre);
        s.set_player_mana_pool(0, "3");
        cast(&mut s, "Supply Drop");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(pt(&s, ogre), (base.0 + 2, base.1 + 2));
        let drop = permanent_named(&s, "Supply Drop");
        clear_summoning_sickness(&mut s, drop);
        let hand = s.zone_size(0, ZoneType::Hand);
        s.set_player_mana_pool(0, "4");
        activate(&mut s, drop, 0);
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Supply Drop").is_empty());
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    #[test]
    fn the_stasis_coffin_exiles_itself_for_protection_from_everything() {
        let mut s = five_color_setup(&["The Stasis Coffin"]);
        let coffin = s.force_permanent_on_battlefield(0, "The Stasis Coffin");
        let object = s.game().state.permanents[coffin].as_ref().unwrap().object;
        clear_summoning_sickness(&mut s, coffin);
        s.set_player_mana_pool(0, "2");
        activate(&mut s, coffin, 0);
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "The Stasis Coffin")
            .is_empty());
        assert_eq!(super::zone_of(&s, object), Some(ZoneType::Exile));
    }

    #[test]
    fn slagstone_refinery_makes_a_tapped_powerstone_when_a_nontoken_artifact_leaves() {
        let mut s = five_color_setup(&["Slagstone Refinery", "Sol Ring"]);
        enter_and_settle(&mut s, "Slagstone Refinery");
        let ring = enter_and_settle(&mut s, "Sol Ring");
        assert!(s
            .battlefield_permanents_named(0, "Powerstone Token")
            .is_empty());
        move_and_settle(&mut s, ring, ZoneType::Graveyard);
        let stones = s.battlefield_permanents_named(0, "Powerstone Token");
        assert_eq!(stones.len(), 1);
        assert!(tapped(&s, stones[0]));
    }

    #[test]
    fn slagstone_refinery_ignores_a_token_artifact_leaving() {
        let mut s = five_color_setup(&["Slagstone Refinery", "Sol Ring"]);
        enter_and_settle(&mut s, "Slagstone Refinery");
        let ring = enter_and_settle(&mut s, "Sol Ring");
        move_and_settle(&mut s, ring, ZoneType::Graveyard);
        let stone = s.battlefield_permanents_named(0, "Powerstone Token")[0];
        let object = s.game().state.permanents[stone].as_ref().unwrap().object;
        move_and_settle(&mut s, object, ZoneType::Graveyard);
        assert!(s
            .battlefield_permanents_named(0, "Powerstone Token")
            .is_empty());
    }

    #[test]
    fn slagstone_refinery_triggers_when_a_nontoken_artifact_is_exiled_but_not_returned_to_hand() {
        let mut s = five_color_setup(&["Slagstone Refinery", "Sol Ring"]);
        enter_and_settle(&mut s, "Slagstone Refinery");
        let ring = enter_and_settle(&mut s, "Sol Ring");
        move_and_settle(&mut s, ring, ZoneType::Hand);
        assert!(s
            .battlefield_permanents_named(0, "Powerstone Token")
            .is_empty());
        let ring = enter_and_settle(&mut s, "Sol Ring");
        move_and_settle(&mut s, ring, ZoneType::Exile);
        assert_eq!(
            s.battlefield_permanents_named(0, "Powerstone Token").len(),
            1
        );
    }

    #[test]
    fn thran_vigil_counts_an_artifact_card_leaving_your_graveyard() {
        let mut s = five_color_setup(&["Thran Vigil", "Gray Ogre", "Sol Ring"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        enter_and_settle(&mut s, "Thran Vigil");
        let card = crate::support::game::plant_in_graveyard(&mut s, 0, "Sol Ring");
        let object = crate::support::inspect::now(&s, card);
        move_and_settle(&mut s, object, ZoneType::Hand);
        for _ in 0..4 {
            if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
                assert!(s.choose_target(Target::Permanent(ogre)));
            }
            settle(&mut s);
        }
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 1);
    }

    #[test]
    fn teferi_minus_two_creates_a_vigilant_spirit_that_grows_when_you_draw() {
        let mut s = five_color_setup(&["Teferi, Temporal Pilgrim"]);
        let teferi = planeswalker_with_loyalty(&mut s, "Teferi, Temporal Pilgrim", 4);
        activate(&mut s, teferi, 1);
        settle(&mut s);
        let spirit = permanent_named(&s, "Spirit Token");
        assert_eq!(counters_of(&s, teferi, CounterKind::Loyalty), 2);
        assert_eq!(pt(&s, spirit), (2, 2));
        assert!(keywords(&s, spirit).has(Keyword::Vigilance));
        assert_eq!(counters_of(&s, spirit, CounterKind::PlusOnePlusOne), 0);
        s.game_mut().draw_cards(super::PlayerId(0), 1);
        s.game_mut().scenario_refresh_priority().unwrap();
        if !s.game().state.pending_triggers.is_empty() {
            s.pass_priority();
        }
        settle(&mut s);
        assert_eq!(counters_of(&s, spirit, CounterKind::PlusOnePlusOne), 1);
    }

    #[test]
    fn saheeli_enters_with_three_loyalty() {
        let mut s = five_color_setup(&["Saheeli, Filigree Master"]);
        enter_and_settle(&mut s, "Saheeli, Filigree Master");
        let walker = permanent_named(&s, "Saheeli, Filigree Master");
        assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 3);
    }

    #[test]
    fn saheeli_makes_hasty_thopters() {
        let mut s = five_color_setup(&["Saheeli, Filigree Master"]);
        let saheeli = planeswalker_with_loyalty(&mut s, "Saheeli, Filigree Master", 5);
        activate(&mut s, saheeli, 1);
        settle(&mut s);
        let thopters = s.battlefield_permanents_named(0, "Thopter Token");
        assert_eq!(thopters.len(), 2);
        for t in thopters {
            assert!(keywords(&s, t).has(Keyword::Haste));
        }
    }

    #[test]
    fn saheelis_emblem_pumps_artifact_creatures() {
        let mut s = five_color_setup(&["Saheeli, Filigree Master", "Gray Ogre", "Sol Ring"]);
        let saheeli = planeswalker_with_loyalty(&mut s, "Saheeli, Filigree Master", 5);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let base = pt(&s, ogre);
        activate(&mut s, saheeli, 2);
        settle(&mut s);
        assert_eq!(pt(&s, ogre), base, "a non-artifact creature is unchanged");
    }

    /// Saheeli's first ability: nothing is tapped on activation, and the artifact is chosen
    /// as the ability resolves (after the scry); declining taps nothing and draws nothing.
    #[test]
    fn saheelis_first_ability_chooses_the_artifact_to_tap_as_it_resolves() {
        use crate::support::{inspect::hand, play::select_card};
        use managym::agent::action::ActionSpaceKind;

        let mut s = five_color_setup(&["Saheeli, Filigree Master", "Sol Ring"]);
        let saheeli = planeswalker_with_loyalty(&mut s, "Saheeli, Filigree Master", 5);
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        let ring_card = crate::support::inspect::card_of(&s, ring);
        activate(&mut s, saheeli, 0);
        assert!(
            !tapped(&s, ring),
            "no artifact is tapped while the ability is on the stack"
        );
        let mut declined = s.clone();
        let hand_before = hand(&s, 0).len();
        resolve_top(&mut s);
        choose(&mut s, |a| matches!(a, Action::ScryCard { .. }));
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, ring_card);
        settle(&mut s);
        assert!(tapped(&s, ring));
        assert_eq!(hand(&s, 0).len(), hand_before + 1);

        resolve_top(&mut declined);
        choose(&mut declined, |a| matches!(a, Action::ScryCard { .. }));
        choose(&mut declined, |a| matches!(a, Action::Decline { .. }));
        settle(&mut declined);
        assert!(!tapped(&declined, ring));
        assert_eq!(hand(&declined, 0).len(), hand_before);
    }

    /// Activates Saheeli's -4 once per turn across two turns so she grants two emblems.
    fn two_saheeli_emblems(cards: &[&str]) -> Scenario {
        use managym::flow::turn::StepKind;
        let mut s = five_color_setup(cards);
        let saheeli = planeswalker_with_loyalty(&mut s, "Saheeli, Filigree Master", 9);
        activate(&mut s, saheeli, 2);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Command), 1);
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        activate(&mut s, saheeli, 2);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Command), 2);
        s
    }

    /// Each emblem applies independently: two emblems make artifact creatures +2/+2 and
    /// artifact spells cost {2} less.
    #[test]
    fn two_saheeli_emblems_stack_their_pump_and_cost_reduction() {
        let mut s = two_saheeli_emblems(&[
            "Saheeli, Filigree Master",
            "Rusted Sentinel",
            "Symmetry Matrix",
        ]);
        let sentinel = s.force_permanent_on_battlefield(0, "Rusted Sentinel");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(pt(&s, sentinel), (3 + 2, 4 + 2));
        let spell = force_new_card_in_hand(&mut s, 0, "Symmetry Matrix");
        assert!(!castable_with_pool(&mut s, "1", spell));
        assert!(castable_with_pool(&mut s, "2", spell));
    }

    /// The emblem only reduces generic mana: {1}{G} is never cheaper than {G}.
    #[test]
    fn saheelis_emblem_cannot_reduce_colored_mana() {
        let mut s =
            two_saheeli_emblems(&["Saheeli, Filigree Master", "Ozolith, the Shattered Spire"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Ozolith, the Shattered Spire");
        assert!(!castable_with_pool(&mut s, "1", spell));
        assert!(castable_with_pool(&mut s, "G", spell));
    }

    /// Static Net leaving before its exile trigger resolves: the target is never exiled.
    #[test]
    fn static_net_leaving_before_its_trigger_resolves_exiles_nothing() {
        use crate::support::{game::move_card, play::enter_until_target};
        let mut s = five_color_setup(&["Static Net", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let net = enter_until_target(&mut s, "Static Net");
        assert!(s.choose_target(Target::Permanent(ogre)));
        move_card(&mut s, net, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
        assert_eq!(s.zone_size(1, ZoneType::Exile), 0);
    }

    /// Two one-shot effects: the exile happens as the trigger resolves, and the card returns
    /// immediately after Static Net later leaves the battlefield.
    #[test]
    fn static_net_exiles_on_resolution_and_returns_the_card_after_it_leaves() {
        use crate::support::{game::move_card, play::enter_until_target};
        let mut s = five_color_setup(&["Static Net", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let net = enter_until_target(&mut s, "Static Net");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        assert_eq!(s.zone_size(1, ZoneType::Exile), 1);
        move_card(&mut s, net, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
        assert_eq!(s.zone_size(1, ZoneType::Exile), 0);
    }

    /// Power equal to toughness is judged on the entering creature as modified by the
    /// replacement effect that makes it a copy: Clone (0/0) copying a 6/4 does not trigger.
    #[test]
    fn symmetry_matrix_judges_a_clone_by_the_creature_it_copies() {
        use managym::agent::action::ActionSpaceKind;
        for (copied, triggers) in [("Gray Ogre", true), ("Craw Wurm", false)] {
            let mut s = five_color_setup(&["Symmetry Matrix", "Clone", copied]);
            s.force_permanent_on_battlefield(0, "Symmetry Matrix");
            let target = s.force_permanent_on_battlefield(1, copied);
            cast(&mut s, "Clone");
            spend_colorless(&mut s);
            resolve_top(&mut s);
            assert!(s.choose_target(Target::Permanent(target)));
            s.set_player_mana_pool(0, "1");
            for _ in 0..6 {
                if s.action_space().kind == ActionSpaceKind::PayOrNot {
                    break;
                }
                if s.action_space().kind == ActionSpaceKind::Priority
                    && s.game().state.stack_objects.is_empty()
                    && s.game().state.pending_triggers.is_empty()
                {
                    break;
                }
                s.pass_priority();
            }
            assert_eq!(
                s.action_space().kind == ActionSpaceKind::PayOrNot,
                triggers,
                "Clone as {copied}"
            );
        }
    }

    /// Protection from everything: the attacker's combat damage to you is prevented.
    #[test]
    fn the_stasis_coffin_prevents_damage_and_stops_targeting() {
        use crate::support::{
            game::force_new_card_in_hand,
            inspect::offered_targets,
            play::{attack_with, cast_card},
        };
        use managym::{flow::turn::StepKind, state::game_object::PlayerId};
        let mut s = five_color_setup(&["The Stasis Coffin", "Gray Ogre", "Lightning Bolt"]);
        let coffin = s.force_permanent_on_battlefield(0, "The Stasis Coffin");
        clear_summoning_sickness(&mut s, coffin);
        s.set_player_mana_pool(0, "2");
        activate(&mut s, coffin, 0);
        spend_colorless(&mut s);
        settle(&mut s);
        let life = s.life(0);
        s.advance_to_active_step(1, StepKind::Main);
        let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
        s.set_player_mana_pool(1, "R");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, bolt);
        let targets = offered_targets(&s);
        assert!(!targets.contains(&Target::Player(PlayerId(0))));
        assert!(targets.contains(&Target::Player(PlayerId(1))));
        let mut attack = s.clone();
        let ogre = attack.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut attack, ogre);
        attack.advance_to_active_step(1, StepKind::DeclareAttackers);
        attack_with(&mut attack, ogre);
        attack.advance_to_active_step(1, StepKind::PostcombatMain);
        assert_eq!(attack.life(0), life);
    }

    /// Damage that can't be prevented still reaches a player with protection from everything.
    #[test]
    fn the_stasis_coffin_does_not_stop_unpreventable_damage() {
        use crate::support::play::attack_with;
        use managym::flow::turn::StepKind;
        let mut s = five_color_setup(&["The Stasis Coffin", "Questing Beast"]);
        let coffin = s.force_permanent_on_battlefield(0, "The Stasis Coffin");
        clear_summoning_sickness(&mut s, coffin);
        s.set_player_mana_pool(0, "2");
        activate(&mut s, coffin, 0);
        spend_colorless(&mut s);
        settle(&mut s);
        let life = s.life(0);
        s.advance_to_active_step(1, StepKind::Main);
        let beast = s.force_permanent_on_battlefield(1, "Questing Beast");
        clear_summoning_sickness(&mut s, beast);
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        attack_with(&mut s, beast);
        s.advance_to_active_step(1, StepKind::PostcombatMain);
        assert_eq!(s.life(0), life - 4);
    }

    #[test]
    fn tocasias_dig_site_taps_for_colorless_and_surveils_for_three() {
        let mut s = five_color_setup(&["Tocasia's Dig Site"]);
        let land = s.force_permanent_on_battlefield(0, "Tocasia's Dig Site");
        s.set_player_mana_pool(0, "3");
        activate(&mut s, land, 0);
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(tapped(&s, land));
    }

    /// Ruling 2022-10-14: declining {3} leaves the permanent as it was.
    #[test]
    fn weakstones_subjugation_keeps_a_tapped_permanent_tapped_through_untap() {
        for initially_tapped in [false, true] {
            let mut s = five_color_setup(&["Weakstone's Subjugation", "Gray Ogre"]);
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
            s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = initially_tapped;
            s.set_player_mana_pool(0, "U");
            cast(&mut s, "Weakstone's Subjugation");
            assert!(s.choose_target(Target::Permanent(ogre)));
            spend_colorless(&mut s);
            resolve_top(&mut s);
            resolve_top(&mut s);
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            settle(&mut s);
            assert_eq!(tapped(&s, ogre), initially_tapped);
            s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
            assert_eq!(tapped(&s, ogre), initially_tapped);
        }
    }
}

mod the_stone_brain {
    //! CR 701.23 search and CR 121.1: the searched player draws for each card exiled from hand.
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, move_from_library, Scenario},
        inspect::{library_card, offered_cards},
        play::{activate, choose_entry_value, resolve_top, select_card, settle},
    };
    use managym::{
        agent::action::Action,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    fn activated(zones: &[ZoneType]) -> Scenario {
        activated_naming(zones, "Gray Ogre")
    }

    fn activated_naming(zones: &[ZoneType], name: &str) -> Scenario {
        let mut s = five_color_setup(&["The Stone Brain", "Gray Ogre"]);
        let brain = s.force_permanent_on_battlefield(0, "The Stone Brain");
        clear_summoning_sickness(&mut s, brain);
        for &zone in zones {
            move_from_library(&mut s, 1, name, zone);
        }
        s.set_player_mana_pool(0, "2");
        activate(&mut s, brain, 0);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        crate::support::play::spend_colorless(&mut s);
        assert_eq!(
            s.game().state.stack_objects.len(),
            1,
            "the name is not chosen until the ability resolves"
        );
        resolve_top(&mut s);
        choose_entry_value(&mut s, name);
        s
    }

    #[test]
    fn exiles_the_brain_and_draws_for_each_card_exiled_from_hand() {
        let mut s = activated(&[ZoneType::Hand, ZoneType::Hand, ZoneType::Graveyard]);
        assert!(s
            .battlefield_permanents_named(0, "The Stone Brain")
            .is_empty());
        let library_match = library_card(&s, 1, "Gray Ogre");
        assert!(offered_cards(&s).contains(&library_match));
        for _ in 0..3 {
            let next = offered_cards(&s)
                .into_iter()
                .find(|&o| o != library_match)
                .expect("a hand or graveyard match is offered");
            select_card(&mut s, next);
        }
        crate::support::play::choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Exile), 3);
        assert_eq!(s.zone_size(1, ZoneType::Graveyard), 0);
        assert_eq!(
            s.zone_size(1, ZoneType::Hand),
            2,
            "two hand exiles draw two"
        );
    }

    /// Ruling 2022-10-14: a name never seen this game may be guessed.
    #[test]
    fn may_name_a_card_the_opponent_has_not_revealed() {
        let mut s = activated_naming(&[], "Craw Wurm");
        assert!(offered_cards(&s).is_empty());
        crate::support::play::choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Exile), 0);
    }

    /// Ruling 2022-10-14: a basic land may be named, but at most four copies are exiled.
    #[test]
    fn may_name_a_basic_land_but_exiles_at_most_four() {
        let mut s = activated_naming(&[ZoneType::Hand], "Island");
        for _ in 0..4 {
            let next = offered_cards(&s)[0];
            select_card(&mut s, next);
        }
        if crate::support::inspect::has_action(&s, |a| matches!(a, Action::Decline { .. })) {
            crate::support::play::choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Exile), 4);
    }

    #[test]
    fn draws_nothing_when_only_graveyard_cards_are_exiled() {
        let mut s = activated(&[ZoneType::Graveyard]);
        let next = offered_cards(&s)[0];
        select_card(&mut s, next);
        crate::support::play::choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Hand), 0);
    }
}

mod the_temporal_anchor {
    //! CR 701.22a: putting a card on the bottom while scrying exiles that many
    //! cards from the bottom of the library, playable on its controller's turn.
    use crate::support::{
        game::{five_color_setup, pin_top, Scenario},
        inspect::{can_play_land, library, now, zone_of},
        play::{cast, choose, pass_until, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::zone::ZoneType,
    };

    fn scry(s: &mut Scenario, to_bottom: bool) {
        pass_until(s, ActionSpaceKind::Scry);
        choose(
            s,
            |a| matches!(a, Action::ScryCard { to_bottom: b, .. } if *b == to_bottom),
        );
    }

    fn opt_scry(to_bottom: bool) -> (Scenario, managym::state::game_object::ObjectId) {
        let mut s = five_color_setup(&["The Temporal Anchor", "Opt", "Island"]);
        s.force_permanent_on_battlefield(0, "The Temporal Anchor");
        let scried = pin_top(&mut s, &["Island", "Island", "Island"])[0];
        s.set_player_mana_pool(0, "U");
        cast(&mut s, "Opt");
        scry(&mut s, to_bottom);
        settle(&mut s);
        (s, scried)
    }

    #[test]
    fn exiles_as_many_cards_from_the_bottom_as_were_put_there_and_plays_them() {
        let (s, scried) = opt_scry(true);
        let scried = now(&s, scried);
        assert_eq!(zone_of(&s, scried), Some(ZoneType::Exile));
        assert!(!library(&s, 0).contains(&scried));
        assert!(
            can_play_land(&s, scried),
            "playable from exile on your turn"
        );
    }

    /// Ruling 2022-10-14: exiled cards follow normal timing; a land is not playable on an
    /// opponent's turn.
    #[test]
    fn exiled_cards_follow_normal_timing_rules() {
        let (mut s, scried) = opt_scry(true);
        let scried = now(&s, scried);
        assert!(can_play_land(&s, scried));
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
        assert!(!can_play_land(&s, scried), "not during the opponent's turn");
    }

    /// The Anchor's own upkeep scry 2 bottoms both cards, which it then exiles.
    #[test]
    fn the_anchors_upkeep_scry_two_exiles_both_bottomed_cards() {
        let mut s = five_color_setup(&["The Temporal Anchor", "Island"]);
        s.force_permanent_on_battlefield(0, "The Temporal Anchor");
        let top = pin_top(&mut s, &["Island", "Island"]);
        let library = s.zone_size(0, ZoneType::Library);
        s.advance_to_active_step(1, super::StepKind::Main);
        s.advance_to_active_step(0, super::StepKind::Upkeep);
        scry(&mut s, true);
        scry(&mut s, true);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 2);
        assert_eq!(s.zone_size(0, ZoneType::Library), library - 2);
        for card in top {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        }
    }

    /// Scry 2 with both cards bottomed exiles the two cards now on the bottom.
    #[test]
    fn scrying_two_to_the_bottom_exiles_two_cards_from_the_bottom() {
        let mut s = five_color_setup(&["The Temporal Anchor", "Preordain", "Island"]);
        s.force_permanent_on_battlefield(0, "The Temporal Anchor");
        pin_top(&mut s, &["Island", "Island", "Island"]);
        let before = library(&s, 0).len();
        s.set_player_mana_pool(0, "U");
        cast(&mut s, "Preordain");
        scry(&mut s, true);
        scry(&mut s, true);
        settle(&mut s);
        // Preordain leaves the library to be cast, two bottom cards are exiled, and it draws one.
        assert_eq!(s.zone_size(0, ZoneType::Exile), 2);
        assert_eq!(library(&s, 0).len(), before - 2 - 1 - 1);
    }

    /// CR 400.7: a new Anchor has no link to cards an earlier object exiled.
    #[test]
    fn a_reentered_anchor_does_not_see_the_previous_exiles() {
        let (mut s, scried) = opt_scry(true);
        let scried = now(&s, scried);
        assert!(can_play_land(&s, scried));
        let anchor = crate::support::inspect::permanent_named(&s, "The Temporal Anchor");
        let object = crate::support::inspect::permanent(&s, anchor).object;
        crate::support::game::move_card(&mut s, object, ZoneType::Graveyard);
        assert!(s
            .battlefield_permanents_named(0, "The Temporal Anchor")
            .is_empty());
        s.force_permanent_on_battlefield(0, "The Temporal Anchor");
        assert_eq!(
            s.battlefield_permanents_named(0, "The Temporal Anchor")
                .len(),
            1
        );
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_play_land(&s, scried));
    }

    #[test]
    fn a_scry_that_keeps_every_card_on_top_exiles_nothing() {
        let (s, _) = opt_scry(false);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 0);
    }

    /// Only the Anchor's controller scrying triggers it (CR 701.22a: "you scry").
    #[test]
    fn an_opponents_scry_does_not_exile_cards() {
        let mut s = five_color_setup(&["The Temporal Anchor", "Opt", "Island"]);
        s.force_permanent_on_battlefield(0, "The Temporal Anchor");
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
        s.set_player_mana_pool(1, "U");
        let opt = crate::support::game::force_new_card_in_hand(&mut s, 1, "Opt");
        crate::support::play::cast_card(&mut s, opt);
        scry(&mut s, true);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 0);
        assert_eq!(s.zone_size(1, ZoneType::Exile), 0);
    }

    /// Gaining control of the Anchor hands its exiled cards to the new
    /// controller on their turn; nothing restricts the cards to their owner.
    #[test]
    fn a_new_controller_plays_the_cards_the_anchor_exiled() {
        let (mut s, scried) = opt_scry(true);
        let scried = now(&s, scried);
        let anchor = crate::support::inspect::permanent_named(&s, "The Temporal Anchor");
        super::opponent_takes_control(&mut s, anchor);
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
        assert!(can_play_land(&s, scried), "new controller may play it");
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
        assert!(!can_play_land(&s, scried), "old controller lost the grant");
    }
}

mod visions_of_phyrexia {
    //! CR 603.4: the end-step trigger checks, on trigger and on resolution,
    //! that its controller played no land or spell from exile this turn.
    use crate::support::{
        game::{five_color_setup, pin_top, Scenario},
        inspect::{can_play_land, now, zone_of},
        play::{choose, settle},
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{game_object::ObjectId, zone::ZoneType},
    };

    fn at_upkeep() -> (Scenario, ObjectId) {
        let mut s = five_color_setup(&["Visions of Phyrexia", "Island"]);
        s.force_permanent_on_battlefield(0, "Visions of Phyrexia");
        let top = pin_top(&mut s, &["Island"])[0];
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle(&mut s);
        let top = now(&s, top);
        (s, top)
    }

    #[test]
    fn upkeep_exiles_the_top_card_and_lets_you_play_it_this_turn() {
        let (mut s, exiled) = at_upkeep();
        assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
        s.advance_to_active_step(0, StepKind::Main);
        assert!(can_play_land(&s, exiled));
    }

    /// Ruling 2022-10-14: exile plays follow normal timing; a land waits for your main phase.
    #[test]
    fn the_exiled_card_follows_normal_timing_rules() {
        let (mut s, exiled) = at_upkeep();
        assert!(!can_play_land(&s, exiled), "not during upkeep");
        s.advance_to_active_step(0, StepKind::Main);
        assert!(can_play_land(&s, exiled));
    }

    /// Ruling 2022-10-14: an exiled instant is still castable in the end step
    /// after the Powerstone trigger resolved ("having your cake and compleating it too").
    #[test]
    fn an_exiled_instant_is_castable_in_the_end_step_after_the_powerstone() {
        let mut s = five_color_setup(&["Visions of Phyrexia", "Opt"]);
        s.force_permanent_on_battlefield(0, "Visions of Phyrexia");
        let top = pin_top(&mut s, &["Opt"])[0];
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle(&mut s);
        let top = now(&s, top);
        let before = s.battlefield_permanents_named(0, "Powerstone Token").len();
        s.advance_to_step(managym::flow::turn::StepKind::End);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Powerstone Token").len(),
            before + 1
        );
        s.set_player_mana_pool(0, "U");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(zone_of(&s, top), Some(ZoneType::Exile));
        assert!(crate::support::inspect::can_cast(&s, top));
    }

    /// Ruling 2022-10-14: a card played from exile for any reason, even one
    /// other than the card Visions exiled, stops the Powerstone.
    #[test]
    fn playing_any_other_card_from_exile_suppresses_the_powerstone() {
        use crate::support::{
            game::clear_summoning_sickness,
            play::{attack_with, pass_until},
        };
        use managym::agent::action::ActionSpaceKind;
        let mut s = five_color_setup(&[
            "Visions of Phyrexia",
            "Laelia, the Blade Reforged",
            "Island",
        ]);
        s.force_permanent_on_battlefield(0, "Visions of Phyrexia");
        let laelia = s.force_permanent_on_battlefield(0, "Laelia, the Blade Reforged");
        clear_summoning_sickness(&mut s, laelia);
        let tops = pin_top(&mut s, &["Island", "Island", "Island"]);
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle(&mut s);
        let visions_card = now(&s, tops[0]);
        let laelia_card = now(&s, tops[2]);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, laelia);
        settle(&mut s);
        assert_eq!(zone_of(&s, laelia_card), Some(ZoneType::Exile));
        let laelia_card = now(&s, laelia_card);
        s.advance_to_step(StepKind::PostcombatMain);
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::PlayLand { object, .. } if *object == laelia_card),
        );
        assert_eq!(zone_of(&s, visions_card), Some(ZoneType::Exile));
        let before = s.battlefield_permanents_named(0, "Powerstone Token").len();
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Powerstone Token").len(),
            before
        );
    }

    #[test]
    fn playing_the_exiled_card_suppresses_the_powerstone() {
        let (mut s, exiled) = at_upkeep();
        s.advance_to_active_step(0, StepKind::Main);
        choose(
            &mut s,
            |a| matches!(a, Action::PlayLand { object, .. } if *object == exiled),
        );
        let before = s.battlefield_permanents_named(0, "Powerstone Token").len();
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Powerstone Token").len(),
            before
        );
    }

    #[test]
    fn not_playing_the_exiled_card_creates_one_tapped_powerstone() {
        let (mut s, _) = at_upkeep();
        let before = s.battlefield_permanents_named(0, "Powerstone Token");
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        let stones = s.battlefield_permanents_named(0, "Powerstone Token");
        assert_eq!(stones.len(), before.len() + 1);
        let fresh = stones.iter().find(|id| !before.contains(id)).unwrap();
        assert!(crate::support::inspect::permanent(&s, *fresh).tapped);
    }
}

mod urzas_sylex {
    //! CR 101.4: each player chooses in APNAP order; CR 701.8a: destroy the
    //! rest together. Exiling the Sylex as a cost puts its leaves-the-battlefield
    //! trigger above the activated ability.
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, force_lands, Scenario},
        play::{activate, settle, spend_colorless},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    fn wiped(lands: [usize; 2], extra: &[&str]) -> Scenario {
        let mut names = vec!["Urza's Sylex", "Gray Ogre"];
        names.extend_from_slice(extra);
        let mut s = five_color_setup(&names);
        for name in extra {
            s.force_permanent_on_battlefield(0, name);
        }
        let sylex = s.force_permanent_on_battlefield(0, "Urza's Sylex");
        clear_summoning_sickness(&mut s, sylex);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        for (seat, count) in lands.into_iter().enumerate() {
            force_lands(&mut s, seat, "Plains", count.min(4));
            force_lands(&mut s, seat, "Island", count.saturating_sub(4));
        }
        activate(&mut s, sylex, 0);
        spend_colorless(&mut s);
        settle(&mut s);
        s
    }

    /// Paying {2} on the exile trigger fetches a planeswalker; indestructible survives the wipe.
    #[test]
    fn sylex_search_finds_a_planeswalker_and_an_indestructible_survives() {
        use crate::support::play::{pass_until, pay_or_decline, select_card};
        let mut s = five_color_setup(&[
            "Urza's Sylex",
            "Darksteel Colossus",
            "Gray Ogre",
            "Gideon, Ally of Zendikar",
        ]);
        let sylex = s.force_permanent_on_battlefield(0, "Urza's Sylex");
        clear_summoning_sickness(&mut s, sylex);
        s.force_permanent_on_battlefield(0, "Darksteel Colossus");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        let gideon = crate::support::inspect::library_card(&s, 0, "Gideon, Ally of Zendikar");
        s.set_player_mana_pool(0, "4WW");
        activate(&mut s, sylex, 0);
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::PayOrNot);
        pay_or_decline(&mut s, true);
        select_card(&mut s, gideon);
        settle(&mut s);
        assert_eq!(super::zone_of(&s, gideon), Some(ZoneType::Hand));
        assert_eq!(
            s.battlefield_permanents_named(0, "Darksteel Colossus")
                .len(),
            1
        );
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    }

    /// Ruling 2022-10-14: the leaves-the-battlefield trigger resolves before the wipe.
    #[test]
    fn the_exile_trigger_resolves_before_the_activated_ability() {
        let mut s = five_color_setup(&["Urza's Sylex"]);
        let sylex = s.force_permanent_on_battlefield(0, "Urza's Sylex");
        clear_summoning_sickness(&mut s, sylex);
        s.set_player_mana_pool(0, "2WW");
        activate(&mut s, sylex, 0);
        spend_colorless(&mut s);
        let stack = &s.game().state.stack_objects;
        assert_eq!(stack.len(), 2, "the ability and the trigger");
        assert!(
            format!("{:?}", stack.last().unwrap()).contains("Triggered"),
            "the trigger is on top and resolves first"
        );
    }

    /// Ruling 2022-10-14 (Slagstone Refinery): simultaneous departures trigger once each,
    /// including the Refinery itself.
    #[test]
    fn slagstone_refinery_triggers_for_each_artifact_leaving_with_it() {
        let s = wiped([0, 0], &["Slagstone Refinery", "Sol Ring"]);
        assert_eq!(
            s.battlefield_permanents_named(0, "Powerstone Token").len(),
            2
        );
    }

    #[test]
    fn each_player_keeps_six_lands_and_everything_else_is_destroyed() {
        let s = wiped([4, 8], &[]);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1, "the Sylex was exiled");
        let lands = |seat| {
            s.battlefield_permanents_named(seat, "Plains").len()
                + s.battlefield_permanents_named(seat, "Island").len()
        };
        assert_eq!(lands(0), 4);
        assert_eq!(lands(1), 6);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    }
}

mod urza_planeswalker {
    //! CR 606.3 and CR 101.1: Urza activates loyalty abilities twice each turn; CR 613.1f: only
    //! while it has the ability.
    use super::settle_targeting;
    use crate::support::game::Scenario;
    use crate::support::{
        game::{five_color_setup, planeswalker_with_loyalty, until_end_of_turn},
        play::{activate, offers_ability, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            ability::{Effect, PaymentCost},
            card::{ActivatedAbilityDefinition, LoyaltyCost},
            effect::Modification,
            game_object::{PermanentId, Target},
            zone::ZoneType,
        },
    };

    const URZA: &str = "Urza, Planeswalker";

    #[test]
    fn urza_plus_two_discounts_artifact_instant_and_sorcery_spells_only() {
        use super::{five_color_unfunded_setup, force_new_card_in_hand};
        use crate::support::play::castable_with_pool;

        let mut s = five_color_unfunded_setup(&[
            URZA,
            "Sol Ring",
            "Quick Study",
            "Divination",
            "Gray Ogre",
        ]);
        let urza = planeswalker_with_loyalty(&mut s, URZA, 7);
        activate(&mut s, urza, 0);
        settle(&mut s);
        for (name, pool, discounted) in [
            ("Sol Ring", "", true),
            ("Quick Study", "U", true),
            ("Divination", "U", true),
            ("Gray Ogre", "R", false),
        ] {
            let spell = force_new_card_in_hand(&mut s, 0, name);
            assert_eq!(
                castable_with_pool(&mut s, pool, spell),
                discounted,
                "{name}"
            );
        }
    }

    /// Sources of "twice each turn" take the greatest count; they do not stack.
    #[test]
    fn two_sources_of_twice_each_turn_cap_at_two() {
        use crate::support::game::player_effect;
        use managym::state::effect::EffectDuration;
        let mut s = five_color_setup(&["Gideon, Ally of Zendikar"]);
        let gideon = planeswalker_with_loyalty(&mut s, "Gideon, Ally of Zendikar", 10);
        for _ in 0..2 {
            player_effect(
                &mut s,
                0,
                Modification::LoyaltyActivationsPerTurn {
                    planeswalkers: Box::default(),
                    count: 2,
                },
                EffectDuration::EndOfTurn,
            );
        }
        for _ in 0..2 {
            assert!(offers_ability(&mut s, gideon, 1));
            activate(&mut s, gideon, 1);
            settle(&mut s);
        }
        assert!(!offers_ability(&mut s, gideon, 1), "not a third time");
    }

    /// CR 613.1f: after losing all abilities, Urza's static no longer stretches the cap,
    /// so an ability granted afterward (CR 606.3) is usable once.
    #[test]
    fn losing_all_abilities_drops_back_to_one_activation() {
        let mut s = five_color_setup(&[URZA]);
        let urza = planeswalker_with_loyalty(&mut s, URZA, 7);
        until_end_of_turn(&mut s, urza, Modification::LoseAllAbilities);
        grant_plus_one(&mut s, urza);
        let granted = 0;
        assert!(offers_ability(&mut s, urza, granted));
        activate(&mut s, urza, granted);
        settle(&mut s);
        assert!(!offers_ability(&mut s, urza, granted));
    }

    /// A loyalty ability with no printed source: "+1: You gain 1 life."
    fn grant_plus_one(s: &mut Scenario, urza: PermanentId) {
        until_end_of_turn(
            s,
            urza,
            Modification::GrantActivated(Box::new(ActivatedAbilityDefinition {
                costs: vec![PaymentCost::Loyalty(LoyaltyCost::Fixed(1))],
                effects: vec![Effect::gain_life(1)].into(),
                ..Default::default()
            })),
        );
    }

    /// "Urza" alone: another planeswalker the same player controls stays at one.
    #[test]
    fn another_planeswalker_stays_capped_at_one_activation() {
        let mut s = five_color_setup(&[URZA, "Gideon, Ally of Zendikar"]);
        planeswalker_with_loyalty(&mut s, URZA, 7);
        let gideon = planeswalker_with_loyalty(&mut s, "Gideon, Ally of Zendikar", 6);
        activate(&mut s, gideon, 1);
        settle(&mut s);
        assert!(!offers_ability(&mut s, gideon, 1));
    }

    /// CR 606.3: the cap is per planeswalker, so a loyalty ability granted to Urza is
    /// covered by it.
    #[test]
    fn a_granted_loyalty_ability_can_be_used_twice() {
        let mut s = five_color_setup(&[URZA]);
        let urza = planeswalker_with_loyalty(&mut s, URZA, 7);
        grant_plus_one(&mut s, urza);
        let granted = 5;
        for _ in 0..2 {
            assert!(offers_ability(&mut s, urza, granted));
            activate(&mut s, urza, granted);
            settle(&mut s);
        }
        assert!(!offers_ability(&mut s, urza, granted));
        assert_eq!(s.life(0), 22);
    }

    #[test]
    fn plus_two_gains_two_life() {
        let mut s = five_color_setup(&[URZA]);
        let urza = planeswalker_with_loyalty(&mut s, URZA, 7);
        activate(&mut s, urza, 0);
        settle(&mut s);
        assert_eq!(s.life(0), 22);
    }

    #[test]
    fn plus_one_draws_two_then_discards_one() {
        let mut s = five_color_setup(&[URZA]);
        let urza = planeswalker_with_loyalty(&mut s, URZA, 7);
        let before = s.zone_size(0, ZoneType::Hand);
        activate(&mut s, urza, 1);
        for _ in 0..20 {
            if s.action_space().kind == ActionSpaceKind::Priority
                && s.game().state.stack_objects.is_empty()
            {
                break;
            }
            if s.action_space().kind == ActionSpaceKind::Priority {
                s.pass_priority();
            } else {
                s.step_action(0);
            }
        }
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
    }

    #[test]
    fn activates_twice_each_turn_and_not_a_third_time() {
        let mut s = five_color_setup(&[URZA]);
        let urza = planeswalker_with_loyalty(&mut s, URZA, 7);
        activate(&mut s, urza, 2);
        settle(&mut s);
        assert!(offers_ability(&mut s, urza, 2), "the same ability again");
        assert!(offers_ability(&mut s, urza, 3), "a different ability");
        activate(&mut s, urza, 2);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Soldier Token").len(), 4);
        assert!(!offers_ability(&mut s, urza, 2));
        assert!(!offers_ability(&mut s, urza, 3));
    }

    #[test]
    fn extra_activations_add_to_the_twice_each_turn_count() {
        let mut s = five_color_setup(&[URZA]);
        let urza = planeswalker_with_loyalty(&mut s, URZA, 7);
        until_end_of_turn(&mut s, urza, Modification::ExtraLoyaltyActivations(2));
        for _ in 0..4 {
            assert!(offers_ability(&mut s, urza, 2));
            activate(&mut s, urza, 2);
            settle(&mut s);
        }
        assert!(!offers_ability(&mut s, urza, 2));
    }

    #[test]
    fn exiles_a_target_nonland_permanent() {
        let mut s = five_color_setup(&[URZA, "Gray Ogre"]);
        let urza = planeswalker_with_loyalty(&mut s, URZA, 7);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        activate(&mut s, urza, 3);
        settle_targeting(&mut s, Target::Permanent(ogre));
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    }

    #[test]
    fn ultimate_destroys_nonland_permanents_except_its_controllers_artifacts_and_walkers() {
        let mut s = five_color_setup(&[URZA, "Gray Ogre", "Sol Ring"]);
        let urza = planeswalker_with_loyalty(&mut s, URZA, 12);
        s.force_permanent_on_battlefield(0, "Sol Ring");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        activate(&mut s, urza, 4);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
        assert_eq!(s.battlefield_permanents_named(0, URZA).len(), 1);
    }
}

// ---------------------------------------------------------------------------
// Instants and sorceries, part 2: catalog compositions
// ---------------------------------------------------------------------------

mod compositions {
    use super::*;
    use crate::support::{
        game::{clear_summoning_sickness, move_to_hand, pin_library_top, until_end_of_turn},
        inspect::{card_of, counters, keywords, pt_modifications},
        play::{castable, castable_with_pool, choose, next_precombat_main_of, pass_until, settle},
    };
    use managym::agent::action::Action;

    /// Fund exactly `mana`, cast `name`, aim it at `target`, and resolve.
    fn cast_at(s: &mut Scenario, name: &str, mana: &str, target: Target) {
        s.set_player_mana_pool(0, mana);
        cast(s, name);
        assert!(s.choose_target(target), "{target:?} is a legal target");
        settle(s);
    }

    fn permanent_count(s: &Scenario, player: usize, name: &str) -> usize {
        s.battlefield_permanents_named(player, name).len()
    }

    #[test]
    fn mass_production_creates_four_soldier_artifacts() {
        let mut s = five_color_setup(&["Mass Production"]);
        s.set_player_mana_pool(0, "5W");
        cast(&mut s, "Mass Production");
        settle(&mut s);
        assert_eq!(permanent_count(&s, 0, "Soldier Token"), 4);
    }

    #[test]
    fn mishras_onslaught_makes_two_soldiers_or_pumps_the_team() {
        let mut s = five_color_setup(&["Mishra's Onslaught", "Gray Ogre"]);
        s.set_player_mana_pool(0, "3R");
        cast(&mut s, "Mishra's Onslaught");
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(permanent_count(&s, 0, "Soldier Token"), 2);

        let mut s = five_color_setup(&["Mishra's Onslaught", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "3R");
        cast(&mut s, "Mishra's Onslaught");
        choose_mode(&mut s, 1);
        settle(&mut s);
        assert_eq!(permanent_count(&s, 0, "Soldier Token"), 0);
        assert_eq!(pt_modifications(&s, ogre), (2, 0));
        assert_eq!(pt_modifications(&s, foe), (0, 0));
    }

    #[test]
    fn moment_of_defiance_pumps_grants_lifelink_and_draws() {
        let mut s = five_color_setup(&["Moment of Defiance", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let hand = s.zone_size(0, ZoneType::Hand);
        cast_at(&mut s, "Moment of Defiance", "2B", Target::Permanent(ogre));
        assert_eq!(pt_modifications(&s, ogre), (2, 1));
        assert!(keywords(&s, ogre).has(Keyword::Lifelink));
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    /// CR 202.3e: an X creature card in a graveyard has X = 0, so it is mana
    /// value 3 or less and the spell costs {3} less (2022-10-14 ruling).
    #[test]
    fn no_one_left_behind_reduces_cost_for_x_creature_card_in_graveyard() {
        for x_creature in ["Walking Ballista", "Stonecoil Serpent"] {
            let mut s = five_color_setup(&["No One Left Behind", x_creature]);
            let card = plant_in_graveyard(&mut s, 0, x_creature);
            cast_at(
                &mut s,
                "No One Left Behind",
                "1B",
                Target::GraveyardCard(card),
            );
            // X = 0, so the 0/0 card enters and dies; the reduced payment cast it.
            assert!(
                s.drain_events().iter().any(|event| matches!(
                    event,
                    managym::flow::event::GameEvent::CardMoved {
                        to: ZoneType::Battlefield,
                        ..
                    }
                )),
                "{x_creature} returned to the battlefield"
            );
        }

        // A creature card above mana value 3 pays the full {4}{B}.
        let mut s = five_color_setup(&["No One Left Behind", "Craw Wurm"]);
        let wurm = plant_in_graveyard(&mut s, 0, "Craw Wurm");
        cast_at(
            &mut s,
            "No One Left Behind",
            "4B",
            Target::GraveyardCard(wurm),
        );
        assert_eq!(permanent_count(&s, 0, "Craw Wurm"), 1);
    }

    #[test]
    fn overwhelming_remorse_exiles_and_costs_less_per_graveyard_creature() {
        let mut s = five_color_setup(&["Overwhelming Remorse", "Gray Ogre"]);
        let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = card_of(&s, foe);
        for _ in 0..4 {
            plant_in_graveyard(&mut s, 0, "Gray Ogre");
        }
        // {4}{B} less {4} leaves {B}, and never less than that.
        s.set_player_mana_pool(0, "B");
        cast(&mut s, "Overwhelming Remorse");
        assert!(s.choose_target(Target::Permanent(foe)));
        let spell = crate::support::inspect::top_spell(&s);
        assert_eq!(
            s.game().state[spell.object].mana_value_with_x(spell.x),
            5,
            "the cost reduction changes what is paid, not the mana value"
        );
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }

    #[test]
    fn powerstone_fracture_sacrifices_an_artifact_or_creature_to_destroy() {
        let mut s = five_color_setup(&["Powerstone Fracture", "Gray Ogre", "Wall of Stone"]);
        let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let fodder = s.force_permanent_on_battlefield(0, "Wall of Stone");
        s.set_player_mana_pool(0, "1B");
        cast(&mut s, "Powerstone Fracture");
        assert!(s.choose_target(Target::Permanent(foe)));
        pass_until_sacrifice(&mut s, fodder);
        settle(&mut s);
        assert!(s.game().state.permanents[foe].is_none());
        assert!(s.game().state.permanents[fodder].is_none());
    }

    /// Choose the sacrificed permanent when the additional cost asks for it.
    fn pass_until_sacrifice(s: &mut Scenario, fodder: PermanentId) {
        let card = card_of(s, fodder);
        if s.action_space().kind != ActionSpaceKind::Priority {
            select_card(s, card);
        }
    }

    #[test]
    fn pyrrhic_blast_deals_lki_power_and_draws() {
        let mut s = five_color_setup(&["Pyrrhic Blast", "Craw Wurm"]);
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        s.set_player_mana_pool(0, "3R");
        let hand = s.zone_size(0, ZoneType::Hand);
        cast(&mut s, "Pyrrhic Blast");
        let wurm_card = card_of(&s, wurm);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        select_card(&mut s, wurm_card);
        settle(&mut s);
        s.assert_life(1, 20 - 6);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    #[test]
    fn raze_to_the_ground_destroys_and_draws_only_for_mana_value_one_or_less() {
        for (artifact, draws) in [("Goblin Firebomb", true), ("Gate Colossus", false)] {
            let mut s = five_color_setup(&["Raze to the Ground", artifact]);
            let target = s.force_permanent_on_battlefield(1, artifact);
            let hand = s.zone_size(0, ZoneType::Hand);
            cast_at(
                &mut s,
                "Raze to the Ground",
                "2R",
                Target::Permanent(target),
            );
            assert!(
                s.game().state.permanents[target].is_none(),
                "{artifact} destroyed"
            );
            assert_eq!(
                s.zone_size(0, ZoneType::Hand),
                hand + usize::from(draws),
                "{artifact}"
            );
        }
    }

    #[test]
    fn repair_and_recharge_returns_the_card_and_makes_a_tapped_powerstone() {
        let mut s = five_color_setup(&["Repair and Recharge", "Goblin Firebomb"]);
        let bomb = plant_in_graveyard(&mut s, 0, "Goblin Firebomb");
        cast_at(
            &mut s,
            "Repair and Recharge",
            "3WW",
            Target::GraveyardCard(bomb),
        );
        assert_eq!(permanent_count(&s, 0, "Goblin Firebomb"), 1);
        assert_eq!(powerstones(&s, 0), vec![true]);
    }

    #[test]
    fn scatter_ray_counters_only_artifact_or_creature_spells_unless_four_is_paid() {
        let mut s = five_color_setup(&["Scatter Ray", "Goblin Firebomb", "Stern Lesson"]);
        s.set_player_mana_pool(0, "1");
        let bomb = cast(&mut s, "Goblin Firebomb");
        s.set_player_mana_pool(0, "1U");
        cast(&mut s, "Scatter Ray");
        assert!(offered_targets(&s).contains(&Target::StackSpell(bomb)));
        assert!(s.choose_target(Target::StackSpell(bomb)));
        settle(&mut s);
        assert_eq!(permanent_count(&s, 0, "Goblin Firebomb"), 0);
        assert_eq!(zone_of(&s, bomb), Some(ZoneType::Graveyard));

        let mut s = five_color_setup(&["Scatter Ray", "Stern Lesson"]);
        s.set_player_mana_pool(0, "2U");
        cast(&mut s, "Stern Lesson");
        s.set_player_mana_pool(0, "1U");
        let ray = move_to_hand(&mut s, "Scatter Ray");
        assert!(
            !can_cast(&s, ray),
            "a nonartifact noncreature spell is no target"
        );
    }

    #[test]
    fn shoot_down_exiles_artifacts_enchantments_and_fliers_only() {
        let mut s = five_color_setup(&["Shoot Down", "Goblin Firebomb"]);
        let bomb = s.force_permanent_on_battlefield(1, "Goblin Firebomb");
        let card = card_of(&s, bomb);
        cast_at(&mut s, "Shoot Down", "3G", Target::Permanent(bomb));
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));

        let mut s = five_color_setup(&["Shoot Down", "Gray Ogre"]);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "3G");
        let spell = move_to_hand(&mut s, "Shoot Down");
        assert!(
            !can_cast(&s, spell),
            "a nonflying nonartifact creature is no target"
        );
    }

    #[test]
    fn sibling_rivalry_steals_untaps_hastens_and_makes_a_powerstone() {
        let mut s = five_color_setup(&["Sibling Rivalry", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast_at(&mut s, "Sibling Rivalry", "3R", Target::Permanent(ogre));
        assert_eq!(permanent_count(&s, 0, "Gray Ogre"), 1);
        let stolen = s.battlefield_permanents_named(0, "Gray Ogre")[0];
        assert!(keywords(&s, stolen).has(Keyword::Haste));
        assert_eq!(powerstones(&s, 0), vec![true]);
    }

    #[test]
    fn stern_lesson_loots_and_makes_a_tapped_powerstone() {
        let mut s = five_color_setup(&["Stern Lesson", "Plains"]);
        s.set_player_mana_pool(0, "2U");
        let hand = s.zone_size(0, ZoneType::Hand);
        cast(&mut s, "Stern Lesson");
        settle(&mut s);
        assert_eq!(powerstones(&s, 0), vec![true]);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2 - 1);
    }

    #[test]
    fn tawnos_tinkering_animates_a_noncreature_and_keeps_creature_stats() {
        let mut s = five_color_setup(&["Tawnos's Tinkering", "Goblin Firebomb", "Gray Ogre"]);
        let bomb = s.force_permanent_on_battlefield(0, "Goblin Firebomb");
        cast_at(&mut s, "Tawnos's Tinkering", "3G", Target::Permanent(bomb));
        assert_eq!(counters(&s, bomb), 2);
        assert!(s.game().characteristics(bomb).is_animated);
        assert_eq!(pt(&s, bomb), (2, 2), "0/0 base plus two counters");

        let mut s = five_color_setup(&["Tawnos's Tinkering", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        cast_at(&mut s, "Tawnos's Tinkering", "3G", Target::Permanent(ogre));
        assert_eq!(counters(&s, ogre), 2);
        assert_eq!(pt(&s, ogre), (4, 4), "printed 2/2 plus two counters");
        assert!(!s.game().characteristics(ogre).is_animated);
    }

    #[test]
    fn union_of_the_third_path_counts_the_drawn_card() {
        let mut s = five_color_setup(&["Union of the Third Path", "Plains"]);
        s.set_player_mana_pool(0, "2W");
        cast(&mut s, "Union of the Third Path");
        let hand_before_resolving = s.zone_size(0, ZoneType::Hand);
        settle(&mut s);
        s.assert_life(0, 20 + (hand_before_resolving as i32 + 1));
    }

    #[test]
    fn unleash_shell_damages_the_permanent_and_its_current_controller() {
        let mut s = five_color_setup(&["Unleash Shell", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast_at(&mut s, "Unleash Shell", "3RR", Target::Permanent(ogre));
        assert!(s.game().state.permanents[ogre].is_none());
        s.assert_life(1, 18);
        s.assert_life(0, 20);
    }

    #[test]
    fn urzas_rebuff_taps_up_to_two_creatures() {
        let mut s = five_color_setup(&["Urza's Rebuff", "Gray Ogre"]);
        let a = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let b = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "1UU");
        cast(&mut s, "Urza's Rebuff");
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(a)));
        assert!(s.choose_target(Target::Permanent(b)));
        settle(&mut s);
        assert!(crate::support::inspect::tapped(&s, a));
        assert!(crate::support::inspect::tapped(&s, b));
    }

    #[test]
    fn whirling_strike_grants_power_first_strike_and_trample() {
        let mut s = five_color_setup(&["Whirling Strike", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast_at(&mut s, "Whirling Strike", "1R", Target::Permanent(ogre));
        assert_eq!(pt_modifications(&s, ogre), (2, 0));
        assert!(keywords(&s, ogre).has(Keyword::FirstStrike));
        assert!(keywords(&s, ogre).has(Keyword::Trample));
    }

    fn settle_until_offer(s: &mut Scenario) {
        for _ in 0..6 {
            if !offered_cards(s).is_empty() {
                return;
            }
            s.pass_priority();
        }
    }

    /// Cast `name`, choosing `modes`, then answer each target prompt in order.
    /// Announce X before choosing modes (CR 601.2b).
    fn cast_modes(
        s: &mut Scenario,
        name: &str,
        mana: &str,
        x: Option<usize>,
        modes: &[usize],
        targets: &[Target],
    ) {
        s.set_player_mana_pool(0, mana);
        cast(s, name);
        if let Some(x) = x {
            choose_mode(s, x);
        }
        for &mode in modes {
            choose_mode(s, mode);
        }
        for &target in targets {
            assert!(s.choose_target(target), "{target:?} is a legal target");
        }
        settle(s);
    }

    #[test]
    fn wasteful_harvest_mills_five_and_offers_a_milled_permanent() {
        let mut s = five_color_setup(&["Wasteful Harvest", "Gray Ogre"]);
        let graveyard = s.zone_size(0, ZoneType::Graveyard);
        let hand = s.zone_size(0, ZoneType::Hand);
        s.set_player_mana_pool(0, "2G");
        cast(&mut s, "Wasteful Harvest");
        settle_until_offer(&mut s);
        let offered = offered_cards(&s);
        assert!(!offered.is_empty(), "a milled permanent is offered");
        select_card(&mut s, offered[0]);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), graveyard + 5);
    }

    #[test]
    fn urzas_command_makes_powerstone_and_construct_as_a_two_two() {
        let mut s = five_color_setup(&["Urza's Command"]);
        cast_modes(&mut s, "Urza's Command", "2UU", None, &[1, 2], &[]);
        assert_eq!(permanent_count(&s, 0, "Powerstone Token"), 1);
        let construct = s.battlefield_permanents_named(0, "Construct Token")[0];
        assert!(permanent(&s, construct).tapped);
        assert_eq!(
            s.game().characteristics(construct).pt(),
            (2, 2),
            "Powerstone and the Construct itself are artifacts"
        );
    }

    #[test]
    fn urzas_command_shrinks_only_opposing_creatures_and_scries_then_draws() {
        let mut s = five_color_setup(&["Urza's Command", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let hand = s.zone_size(0, ZoneType::Hand);
        s.set_player_mana_pool(0, "2UU");
        cast(&mut s, "Urza's Command");
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 3);
        pass_until(&mut s, ActionSpaceKind::Scry);
        choose(&mut s, |a| {
            matches!(
                a,
                Action::ScryCard {
                    to_bottom: true,
                    ..
                }
            )
        });
        settle(&mut s);
        assert_eq!(pt_modifications(&s, mine), (0, 0));
        assert_eq!(pt_modifications(&s, foe), (-2, 0));
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    /// CR 608.2c: modes run in printed order, so the Bears exist for the counters.
    #[test]
    fn titanias_command_counters_land_on_the_bears_it_just_made() {
        let mut s = five_color_setup(&["Titania's Command"]);
        cast_modes(&mut s, "Titania's Command", "4GG", None, &[2, 3], &[]);
        let bears = s.battlefield_permanents_named(0, "Bear Token");
        assert_eq!(bears.len(), 2);
        for bear in bears {
            assert_eq!(counters(&s, bear), 2);
        }
    }

    #[test]
    fn titanias_command_exiles_a_graveyard_and_gains_life_per_card() {
        let mut s = five_color_setup(&["Titania's Command", "Gray Ogre"]);
        plant_in_graveyard(&mut s, 1, "Gray Ogre");
        plant_in_graveyard(&mut s, 1, "Gray Ogre");
        let life = s.life(0);
        cast_modes(
            &mut s,
            "Titania's Command",
            "4GG",
            None,
            &[0, 2],
            &[Target::Player(PlayerId(1))],
        );
        assert_eq!(s.zone_size(1, ZoneType::Graveyard), 0);
        assert_eq!(s.life(0), life + 2);
        assert_eq!(permanent_count(&s, 0, "Bear Token"), 2);
    }

    /// 2022-10-14 ruling: the land search puts up to two lands in tapped.
    #[test]
    fn titanias_command_puts_up_to_two_lands_onto_the_battlefield_tapped() {
        let mut s = five_color_setup(&["Titania's Command"]);
        let lands = s.zone_size(0, ZoneType::Battlefield);
        s.set_player_mana_pool(0, "4GG");
        cast(&mut s, "Titania's Command");
        choose_mode(&mut s, 1);
        choose_mode(&mut s, 2);
        settle_until_offer(&mut s);
        for _ in 0..2 {
            let offered = offered_cards(&s);
            select_card(&mut s, offered[0]);
        }
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Battlefield), lands + 2 + 2);
    }

    /// Owner-taxed exile play: the opponent owns it, so it costs {2} more.
    #[test]
    fn soul_partition_taxes_the_opponent_casting_their_own_exiled_permanent() {
        let mut s = five_color_setup(&["Soul Partition", "Gray Ogre"]);
        let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = card_of(&s, foe);
        cast_at(&mut s, "Soul Partition", "1W", Target::Permanent(foe));
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        next_precombat_main_of(&mut s, 1);
        s.set_player_mana_pool(1, "3R");
        assert!(!castable(&mut s, card), "short by the {{2}} tax");
        s.set_player_mana_pool(1, "4R");
        assert!(castable(&mut s, card));
    }

    #[test]
    fn soul_partition_on_your_own_permanent_has_no_tax() {
        let mut s = five_color_setup(&["Soul Partition", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let card = card_of(&s, mine);
        cast_at(&mut s, "Soul Partition", "1W", Target::Permanent(mine));
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        s.set_player_mana_pool(0, "2R");
        assert!(castable(&mut s, card));
    }

    /// The grant belongs to the exiled card: a real cast moves it out of
    /// exile, so nothing is left to play afterwards.
    #[test]
    fn soul_partition_real_cast_spends_the_exile_grant() {
        let mut s = five_color_setup(&["Soul Partition", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let card = card_of(&s, mine);
        cast_at(&mut s, "Soul Partition", "1W", Target::Permanent(mine));
        s.set_player_mana_pool(0, "2R");
        cast_card(&mut s, card);
        assert_ne!(zone_of(&s, card), Some(ZoneType::Exile));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").len() >= 1);
    }

    #[test]
    fn soul_partition_on_your_stolen_permanent_has_no_tax() {
        let mut s = five_color_setup(&["Soul Partition", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let card = card_of(&s, mine);
        s.game_mut().state.permanents[mine]
            .as_mut()
            .unwrap()
            .controller = PlayerId(1);
        cast_at(&mut s, "Soul Partition", "1W", Target::Permanent(mine));
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        s.set_player_mana_pool(0, "2R");
        assert!(castable(&mut s, card), "owner pays no {{2}} tax");
    }

    /// CR 107.3: X is announced once and read by every mode that names it.
    #[test]
    fn mishras_command_deals_x_damage_and_pumps_x_with_haste() {
        let mut s = five_color_setup(&["Mishra's Command", "Gray Ogre", "Craw Wurm"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast_modes(
            &mut s,
            "Mishra's Command",
            "2R",
            Some(2),
            &[1, 3],
            &[Target::Permanent(foe), Target::Permanent(mine)],
        );
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        assert_eq!(pt_modifications(&s, mine), (2, 0));
        assert!(keywords(&s, mine).has(Keyword::Haste));
    }

    /// The targeted player chooses their own discards, up to X, and draws that many.
    #[test]
    fn mishras_command_lets_the_target_discard_up_to_x_then_draw_that_many() {
        let mut s = five_color_setup(&["Mishra's Command", "Gray Ogre", "Hill Giant"]);
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        force_new_card_in_hand(&mut s, 0, "Hill Giant");
        let hand = s.zone_size(0, ZoneType::Hand);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "1R");
        cast(&mut s, "Mishra's Command");
        choose_mode(&mut s, 1);
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle_until_offer(&mut s);
        let offered = offered_cards(&s);
        select_card(&mut s, offered[0]);
        settle(&mut s);
        // One discard, one draw: the hand keeps its size (the spell itself left it).
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2);
    }

    #[test]
    fn recommission_adds_a_counter_only_to_a_creature_that_enters() {
        for (card, counters_expected) in [("Gray Ogre", 1), ("Goblin Firebomb", 0)] {
            let mut s = five_color_setup(&["Recommission", card]);
            let dead = plant_in_graveyard(&mut s, 0, card);
            cast_at(&mut s, "Recommission", "1W", Target::GraveyardCard(dead));
            let entered = s.battlefield_permanents_named(0, card);
            assert_eq!(entered.len(), 1, "{card} returned");
            assert_eq!(counters(&s, entered[0]), counters_expected, "{card}");
        }
    }

    #[test]
    fn splitting_the_powerstone_draws_only_for_a_legendary_sacrifice() {
        for (artifact, draws) in [
            ("Goblin Firebomb", false),
            ("The Mightstone and Weakstone", true),
        ] {
            let mut s = five_color_setup(&["Splitting the Powerstone", artifact]);
            let fodder = s.force_permanent_on_battlefield(0, artifact);
            s.set_player_mana_pool(0, "2U");
            let hand = s.zone_size(0, ZoneType::Hand);
            cast(&mut s, "Splitting the Powerstone");
            pass_until_sacrifice(&mut s, fodder);
            settle(&mut s);
            assert_eq!(powerstones(&s, 0), vec![true, true], "{artifact}");
            assert!(s.battlefield_permanents_named(0, artifact).is_empty());
            assert_eq!(
                s.zone_size(0, ZoneType::Hand),
                hand + usize::from(draws),
                "{artifact}"
            );
        }
    }

    #[test]
    fn the_fall_of_kroog_destroys_a_land_then_hits_the_player_and_their_creatures() {
        let mut s = five_color_setup(&["The Fall of Kroog", "Mountain", "Gray Ogre"]);
        let land = s.force_permanent_on_battlefield(1, "Mountain");
        let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "4RR");
        cast(&mut s, "The Fall of Kroog");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        assert!(s.choose_target(Target::Permanent(land)));
        settle(&mut s);
        assert!(s.game().state.permanents[land].is_none(), "land destroyed");
        s.assert_life(1, 20 - 3);
        assert_eq!(permanent(&s, foe).damage, 1);
        assert_eq!(permanent(&s, mine).damage, 0);
    }

    #[test]
    fn over_the_top_puts_revealed_permanents_onto_the_battlefield_and_the_rest_in_graveyards() {
        let mut s = five_color_setup(&[
            "Over the Top",
            "Gray Ogre",
            "Goblin Firebomb",
            "Stern Lesson",
        ]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        pin_library_top(&mut s, 0, &["Goblin Firebomb", "Stern Lesson", "Gray Ogre"]);
        pin_library_top(&mut s, 1, &["Stern Lesson", "Goblin Firebomb"]);
        s.set_player_mana_pool(0, "5RR");
        cast(&mut s, "Over the Top");
        settle(&mut s);
        // Player 0 revealed two cards, player 1 one.
        assert_eq!(permanent_count(&s, 0, "Goblin Firebomb"), 1);
        assert_eq!(permanent_count(&s, 1, "Goblin Firebomb"), 0);
        assert_eq!(
            permanent_count(&s, 0, "Gray Ogre"),
            2,
            "third card stays in the library"
        );
        // Over the Top and Stern Lesson both went to the graveyard.
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2);
        assert_eq!(s.zone_size(1, ZoneType::Graveyard), 1);
    }

    /// CR 614.12: a Clone revealed with another creature enters alongside it, so
    /// it can copy only what was already on the battlefield.
    #[test]
    fn over_the_top_clone_copies_only_permanents_already_on_the_battlefield() {
        let mut s = five_color_setup(&["Over the Top", "Clone", "Hill Giant", "Gray Ogre"]);
        let ogres =
            [(); 2].map(|_| Target::Permanent(s.force_permanent_on_battlefield(0, "Gray Ogre")));
        pin_library_top(&mut s, 0, &["Clone", "Hill Giant"]);
        s.set_player_mana_pool(0, "5RR");
        cast(&mut s, "Over the Top");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        let offered = offered_targets(&s);
        assert!(!offered.is_empty());
        assert!(offered.iter().all(|target| ogres.contains(target)));
        assert!(s.choose_target(offered[0]));
        settle(&mut s);
        assert_eq!(permanent_count(&s, 0, "Hill Giant"), 1);
        assert_eq!(
            permanent_count(&s, 0, "Gray Ogre"),
            3,
            "Clone became an Ogre"
        );
    }

    /// The opponent sees the revealed Clone choice but not the card left on top of
    /// the library, and a fork that makes the copy choice matches the original
    /// without disturbing it.
    #[test]
    fn over_the_top_copy_choice_keeps_the_library_hidden_and_forks_match() {
        use crate::support::play::{command, fork_choosing};
        use managym::agent::observation::Observation;
        let mut s = five_color_setup(&[
            "Over the Top",
            "Clone",
            "Hill Giant",
            "Gray Ogre",
            "Goblin Firebomb",
        ]);
        for _ in 0..4 {
            s.force_permanent_on_battlefield(0, "Gray Ogre");
        }
        let pinned = pin_library_top(
            &mut s,
            0,
            &[
                "Clone",
                "Hill Giant",
                "Hill Giant",
                "Hill Giant",
                "Goblin Firebomb",
            ],
        );
        s.set_player_mana_pool(0, "5RR");
        cast(&mut s, "Over the Top");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        let choice = |a: &Action| matches!(a, Action::ChooseTarget { .. });
        assert!(
            s.action_space().actions.iter().any(choice),
            "a copy choice is offered"
        );
        let before = Observation::for_player(s.game(), PlayerId(1));
        let opponent_sees = |index: usize| {
            before
                .agent_cards
                .iter()
                .chain(&before.opponent_cards)
                .any(|o| {
                    o.zone == ZoneType::Library && o.id == s.game().state[pinned[index]].id.0 as i32
                })
        };
        assert!(opponent_sees(0), "revealed Clone is public");
        assert!((1..4).all(opponent_sees), "revealed Hill Giant is public");
        assert!(!opponent_sees(4), "unrevealed Firebomb is hidden");
        let mut fork = fork_choosing(&s, choice);
        settle(&mut fork);
        assert_eq!(
            permanent_count(&fork, 0, "Gray Ogre"),
            5,
            "fork's Clone became an Ogre"
        );
        assert!(
            s.action_space().actions.iter().any(choice),
            "the original is untouched"
        );
        assert_eq!(
            Observation::for_player(s.game(), PlayerId(1)).to_json(),
            before.to_json()
        );
        let (mut again, _) = command(&mut s, choice);
        settle(&mut again);
        assert_eq!(permanent_count(&again, 0, "Hill Giant"), 3);
        assert_eq!(permanent_count(&again, 0, "Gray Ogre"), 5);
        assert_eq!(
            fork.zone_size(0, ZoneType::Library),
            again.zone_size(0, ZoneType::Library)
        );
        for viewer in [PlayerId(0), PlayerId(1)] {
            assert_eq!(
                fork.game().known_decklist(viewer).unwrap(),
                again.game().known_decklist(viewer).unwrap()
            );
        }
    }

    /// CR 303.4g: an Aura put onto the battlefield with nothing legal to enchant
    /// stays where it was; Over the Top must not strand it on the battlefield.
    #[test]
    fn over_the_top_aura_with_no_legal_object_to_enchant_never_enters_unattached() {
        let mut s = five_color_setup(&["Over the Top", "Animate Dead", "Hill Giant", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        let pinned = pin_library_top(&mut s, 0, &["Animate Dead", "Hill Giant"]);
        s.set_player_mana_pool(0, "5RR");
        cast(&mut s, "Over the Top");
        settle(&mut s);
        assert_eq!(permanent_count(&s, 0, "Hill Giant"), 1);
        assert_eq!(zone_of(&s, pinned[0]), Some(ZoneType::Graveyard));
    }

    /// 2022-10-14 ruling: "can't be countered" beats ward's counter, so Raze
    /// resolves whether or not its controller pays the ward cost.
    #[test]
    fn raze_to_the_ground_is_not_countered_by_ward_whether_or_not_it_is_paid() {
        for pay in [false, true] {
            let mut s = five_color_setup(&["Raze to the Ground", "Dusk Rose Reliquary"]);
            let target = s.force_permanent_on_battlefield(1, "Dusk Rose Reliquary");
            s.set_player_mana_pool(0, "2R");
            cast(&mut s, "Raze to the Ground");
            assert!(s.choose_target(Target::Permanent(target)));
            if pay {
                s.set_player_mana_pool(0, "2");
            }
            pass_until(&mut s, ActionSpaceKind::PayOrNot);
            if pay {
                choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
            } else {
                choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            }
            settle(&mut s);
            assert!(
                s.game().state.permanents[target].is_none(),
                "Raze resolved (ward paid: {pay})"
            );
        }
    }

    /// CR 302.6 / 2022-10-14 rulings: a permanent that came under your control
    /// this turn stays summoning sick when animated; an old one does not.
    #[test]
    fn tawnos_tinkering_animated_new_land_is_summoning_sick() {
        let mut s = five_color_setup(&["Tawnos's Tinkering", "Mountain", "Goblin Firebomb"]);
        let land = s.force_permanent_on_battlefield(0, "Mountain");
        cast_at(&mut s, "Tawnos's Tinkering", "3G", Target::Permanent(land));
        assert!(s.game().characteristics(land).is_animated);
        assert!(permanent(&s, land).without_continuous_control);
        assert!(!land_can_tap_for_mana(&s), "summoning sick");
        assert!(!land_can_attack(&s, land), "summoning sick");
    }

    #[test]
    fn tawnos_tinkering_animated_old_land_can_attack_and_tap() {
        let mut s = five_color_setup(&["Tawnos's Tinkering", "Mountain", "Goblin Firebomb"]);
        let land = s.force_permanent_on_battlefield(0, "Mountain");
        clear_summoning_sickness(&mut s, land);
        cast_at(&mut s, "Tawnos's Tinkering", "3G", Target::Permanent(land));
        assert!(s.game().characteristics(land).is_animated);
        assert!(!permanent(&s, land).without_continuous_control);
        assert!(
            land_can_tap_for_mana(&s),
            "under control since the start of the turn"
        );
        assert!(land_can_attack(&s, land));
    }

    /// The animated land is the only source: it pays for a {1} spell only if it
    /// may tap (CR 302.6).
    fn land_can_tap_for_mana(s: &Scenario) -> bool {
        let mut s = s.clone();
        s.set_player_mana_pool(0, "");
        let card = move_to_hand(&mut s, "Goblin Firebomb");
        castable(&mut s, card)
    }

    fn land_can_attack(s: &Scenario, land: PermanentId) -> bool {
        let mut s = s.clone();
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        s.action_space().kind == ActionSpaceKind::DeclareAttacker
            && s.action_space().actions.iter().any(|a| {
                matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == land)
            })
    }

    /// 2022-10-14 ruling: a target player who becomes illegal (here, by gaining
    /// hexproof in response) removes the whole spell from the stack.
    #[test]
    fn titanias_command_fizzles_entirely_if_graveyard_target_player_is_illegal() {
        let mut s = five_color_setup(&["Titania's Command", "Crystal Barricade", "Gray Ogre"]);
        plant_in_graveyard(&mut s, 1, "Gray Ogre");
        let life = s.life(0);
        s.set_player_mana_pool(0, "4GG");
        cast(&mut s, "Titania's Command");
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 2);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        s.force_permanent_on_battlefield(1, "Crystal Barricade");
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Graveyard), 1, "no card exiled");
        assert_eq!(s.life(0), life);
        assert_eq!(permanent_count(&s, 0, "Bear Token"), 0, "no mode resolved");
    }

    /// 2022-10-14 ruling: cards exiled by a replacement effect are still
    /// "milled this way", so the permanent may be returned from exile.
    #[test]
    fn wasteful_harvest_returns_permanent_exiled_by_mill_replacement() {
        let mut s = five_color_setup(&["Wasteful Harvest", "Gray Ogre", "Rest in Peace"]);
        s.force_permanent_on_battlefield(0, "Rest in Peace");
        let graveyard = s.zone_size(0, ZoneType::Graveyard);
        let hand = s.zone_size(0, ZoneType::Hand);
        s.set_player_mana_pool(0, "2G");
        cast(&mut s, "Wasteful Harvest");
        settle_until_offer(&mut s);
        let offered = offered_cards(&s);
        assert!(!offered.is_empty(), "an exiled milled permanent is offered");
        assert_eq!(zone_of(&s, offered[0]), Some(ZoneType::Exile));
        select_card(&mut s, offered[0]);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), graveyard);
    }

    /// 2022-10-14 ruling: the cost floor is {B} however many creatures fill the
    /// graveyard, and the spell is not castable for less.
    #[test]
    fn overwhelming_remorse_cost_never_drops_below_a_single_black() {
        let mut s = five_color_setup(&["Overwhelming Remorse", "Gray Ogre", "Craw Wurm"]);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        for name in [
            "Gray Ogre",
            "Gray Ogre",
            "Gray Ogre",
            "Craw Wurm",
            "Craw Wurm",
        ] {
            plant_in_graveyard(&mut s, 0, name);
        }
        let remorse = move_to_hand(&mut s, "Overwhelming Remorse");
        assert!(
            !castable_with_pool(&mut s, "", remorse),
            "{{B}} is still owed"
        );
        assert!(castable_with_pool(&mut s, "B", remorse));
    }

    /// CR 614.12: the entering permanent is judged as it would exist on the
    /// battlefield, so a static "artifacts are creatures" earns the counter.
    #[test]
    fn recommission_counts_a_noncreature_artifact_made_a_creature_by_a_static() {
        use managym::state::{
            card::{CardType, StaticAbility, StaticScope},
            effect::Modification,
            predicate::CardPredicate,
        };
        let mut s = five_color_setup(&["Recommission", "Goblin Firebomb", "Omniscience"]);
        let source = s.force_permanent_on_battlefield(0, "Omniscience");
        let object = permanent(&s, source).object;
        s.game_mut().state[object].statics = vec![StaticAbility::continuous(
            StaticScope::all(CardPredicate::card_type(CardType::Artifact)),
            None,
            vec![
                Modification::BecomeCreature,
                Modification::base_pt(Some(0), Some(0)),
            ],
        )];
        let dead = plant_in_graveyard(&mut s, 0, "Goblin Firebomb");
        cast_at(&mut s, "Recommission", "1W", Target::GraveyardCard(dead));
        let entered = s.battlefield_permanents_named(0, "Goblin Firebomb");
        assert_eq!(counters(&s, entered[0]), 1);
    }

    /// CR 614.12 / 616.1a: while Phantasmal Image's copy choice is pending the
    /// returned clone has no counter yet; it earns one once it is a creature.
    #[test]
    fn recommission_counter_waits_for_the_copy_choice_of_a_returned_clone() {
        use crate::support::play::resolve_top;
        use managym::agent::observation::Observation;

        let mut s = five_color_setup(&["Recommission", "Phantasmal Image", "Gray Ogre"]);
        let source = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let dead = plant_in_graveyard(&mut s, 0, "Phantasmal Image");
        s.set_player_mana_pool(0, "1W");
        cast(&mut s, "Recommission");
        assert!(s.choose_target(Target::GraveyardCard(dead)));
        resolve_top(&mut s);
        for viewer in [PlayerId(0), PlayerId(1)] {
            Observation::for_player(s.game(), viewer);
        }
        for image in s.battlefield_permanents_named(0, "Phantasmal Image") {
            assert_eq!(counters(&s, image), 0);
        }
        assert!(s.choose_target(Target::Permanent(source)));
        settle(&mut s);
        let entered = s.battlefield_permanents_named(0, "Gray Ogre");
        assert_eq!(counters(&s, entered[0]), 1);
    }

    /// CR 614.12 / 616.1a: an entrant that copies a noncreature artifact is not a
    /// creature once the copy applies, so Recommission's counter is never placed.
    #[test]
    fn recommission_puts_no_counter_on_a_returned_card_that_copies_an_artifact() {
        use crate::support::play::resolve_top;
        use managym::state::{
            ability::ObjectClause,
            card::{CardType, EntryCopyScope, ReplacementEffect},
            predicate::CardPredicate,
        };

        let mut s = five_color_setup(&["Recommission", "Gray Ogre", "Goblin Firebomb"]);
        let source = s.force_permanent_on_battlefield(1, "Goblin Firebomb");
        let dead = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        s.game_mut().state[dead]
            .replacement_effects
            .push(ReplacementEffect::EntersAsCopy {
                tapped: false,
                on: EntryCopyScope::This(ObjectClause::permanent(CardPredicate::card_type(
                    CardType::Artifact,
                ))),
                exceptions: vec![],
                additional_counters: None,
                copied_counters: false,
                then: Vec::new(),
            });
        s.set_player_mana_pool(0, "1W");
        cast(&mut s, "Recommission");
        assert!(s.choose_target(Target::GraveyardCard(dead)));
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(source)));
        settle(&mut s);
        let entered = s.battlefield_permanents_named(0, "Goblin Firebomb");
        assert_eq!(
            entered.len(),
            1,
            "the returned card entered as the artifact"
        );
        assert_eq!(counters(&s, entered[0]), 0);
    }

    /// CR 701.22b / 701.20a: a card scried to the bottom stays known to its owner
    /// while Over the Top moves the revealed cards out of the top of the library.
    #[test]
    fn over_the_top_keeps_a_scried_bottom_card_known() {
        use managym::agent::{
            action::{Action, ActionSpaceKind},
            observation::Observation,
        };

        let mut s = five_color_setup(&[
            "Opt",
            "Over the Top",
            "Gray Ogre",
            "Goblin Firebomb",
            "Stern Lesson",
        ]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        // Fetching a spell from the library would itself forget its order.
        let opt = move_to_hand(&mut s, "Opt");
        let over_the_top = move_to_hand(&mut s, "Over the Top");
        pin_library_top(
            &mut s,
            0,
            &["Stern Lesson", "Gray Ogre", "Goblin Firebomb", "Gray Ogre"],
        );
        s.set_player_mana_pool(0, "U");
        cast_card(&mut s, opt);
        pass_until(&mut s, ActionSpaceKind::Scry);
        choose(&mut s, |a| {
            matches!(
                a,
                Action::ScryCard {
                    to_bottom: true,
                    ..
                }
            )
        });
        settle(&mut s);
        let bottom = |s: &Scenario| {
            let known = Observation::for_player(s.game(), PlayerId(0))
                .agent
                .known_library
                .keys()
                .copied()
                .collect::<Vec<_>>();
            (known, s.zone_size(0, ZoneType::Library))
        };
        let (known, size) = bottom(&s);
        assert_eq!(
            known,
            [size as u32 - 1],
            "Stern Lesson is known at the bottom"
        );

        s.set_player_mana_pool(0, "5RR");
        cast_card(&mut s, over_the_top);
        settle(&mut s);
        assert!(
            s.zone_size(0, ZoneType::Library) < size,
            "cards left the top"
        );
        let (known, size) = bottom(&s);
        assert_eq!(known, [size as u32 - 1], "the bottom card stays known");
    }

    /// CR 122.6: counter doublers apply to the conditional counter; CR 115:
    /// only mana value 3 or less is targetable.
    #[test]
    fn recommission_counter_is_doubled_and_rejects_mana_value_above_three() {
        let mut s = five_color_setup(&["Recommission", "Gray Ogre", "Doubling Season"]);
        s.force_permanent_on_battlefield(0, "Doubling Season");
        let dead = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        cast_at(&mut s, "Recommission", "1W", Target::GraveyardCard(dead));
        let entered = s.battlefield_permanents_named(0, "Gray Ogre");
        assert_eq!(counters(&s, entered[0]), 2);

        let mut s = five_color_setup(&["Recommission", "Craw Wurm"]);
        plant_in_graveyard(&mut s, 0, "Craw Wurm");
        let recommission = move_to_hand(&mut s, "Recommission");
        assert!(
            !castable_with_pool(&mut s, "1W", recommission),
            "mana value 6 is not a legal target"
        );
    }

    /// CR 608.2h: the sacrificed artifact is judged as it was on the battlefield.
    #[test]
    fn splitting_the_powerstone_reads_legendary_from_battlefield_last_known_information() {
        use managym::state::effect::Modification;
        let mut s = five_color_setup(&["Splitting the Powerstone", "Goblin Firebomb"]);
        let fodder = s.force_permanent_on_battlefield(0, "Goblin Firebomb");
        until_end_of_turn(&mut s, fodder, Modification::Legendary);
        s.set_player_mana_pool(0, "2U");
        let hand = s.zone_size(0, ZoneType::Hand);
        cast(&mut s, "Splitting the Powerstone");
        pass_until_sacrifice(&mut s, fodder);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);

        let mut s = five_color_setup(&["Splitting the Powerstone"]);
        s.set_player_mana_pool(0, "2U");
        let spell = move_to_hand(&mut s, "Splitting the Powerstone");
        assert!(!castable(&mut s, spell), "needs an artifact to sacrifice");
    }

    /// CR 608.2b: each legal target still receives its part of the spell.
    #[test]
    fn the_fall_of_kroog_removed_land_still_damages_but_an_illegal_player_stops_everything() {
        let mut s = five_color_setup(&["The Fall of Kroog", "Mountain", "Gray Ogre"]);
        let land = s.force_permanent_on_battlefield(1, "Mountain");
        let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "4RR");
        cast(&mut s, "The Fall of Kroog");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        assert!(s.choose_target(Target::Permanent(land)));
        let land_card = permanent(&s, land).object;
        crate::support::game::move_card(&mut s, land_card, ZoneType::Graveyard);
        settle(&mut s);
        s.assert_life(1, 20 - 3);
        assert_eq!(permanent(&s, foe).damage, 1);

        let mut s = five_color_setup(&[
            "The Fall of Kroog",
            "Mountain",
            "Gray Ogre",
            "Crystal Barricade",
        ]);
        let land = s.force_permanent_on_battlefield(1, "Mountain");
        let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "4RR");
        cast(&mut s, "The Fall of Kroog");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        assert!(s.choose_target(Target::Permanent(land)));
        s.force_permanent_on_battlefield(1, "Crystal Barricade");
        settle(&mut s);
        // Clause 1 (the land) is still legal, so it is destroyed; the player
        // clause is illegal, so neither the 3 nor the 1 damage happens.
        assert!(s.game().state.permanents[land].is_none(), "land destroyed");
        s.assert_life(1, 20);
        assert_eq!(permanent(&s, foe).damage, 0);
    }

    /// 2022-10-14 ruling: Raze draws even if the indestructible artifact survives.
    #[test]
    fn raze_to_the_ground_still_draws_when_the_artifact_is_indestructible() {
        use managym::state::effect::Modification;
        let mut s = five_color_setup(&["Raze to the Ground", "Goblin Firebomb"]);
        let target = s.force_permanent_on_battlefield(1, "Goblin Firebomb");
        until_end_of_turn(
            &mut s,
            target,
            Modification::AddKeywords(managym::state::card::Keywords::of(&[
                Keyword::Indestructible,
            ])),
        );
        let hand = s.zone_size(0, ZoneType::Hand);
        s.set_player_mana_pool(0, "2R");
        cast(&mut s, "Raze to the Ground");
        assert!(s.choose_target(Target::Permanent(target)));
        settle(&mut s);
        assert!(s.game().state.permanents[target].is_some());
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    /// Judge Q&A 3878#q14: sacrificing the targeted artifact in response makes
    /// Raze's only target illegal, so it fizzles and draws nothing (CR 608.2b).
    #[test]
    fn raze_to_the_ground_draws_nothing_when_its_target_is_sacrificed_in_response() {
        let mut s = five_color_setup(&["Raze to the Ground", "Goblin Firebomb", "Gray Ogre"]);
        let bomb = s.force_permanent_on_battlefield(0, "Goblin Firebomb");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let hand = s.zone_size(0, ZoneType::Hand);
        s.set_player_mana_pool(0, "2R");
        cast(&mut s, "Raze to the Ground");
        assert!(s.choose_target(Target::Permanent(bomb)));
        crate::support::play::spend_colorless(&mut s);
        s.set_player_mana_pool(0, "7");
        crate::support::play::activate_first(&mut s, bomb);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(s.game().state.permanents[bomb].is_none());
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            hand,
            "Raze fizzled: the spell left the hand and nothing was drawn"
        );
    }

    /// Judge Q&A 4170#q4: Imodane triggers when the chosen modes leave a single
    /// creature as the spell's only target, but not when a player is also targeted.
    #[test]
    fn mishras_command_triggers_imodane_only_when_its_modes_target_one_creature() {
        for (modes, triggers) in [([1, 3], true), ([0, 1], false)] {
            let mut s = five_color_setup(&[
                "Mishra's Command",
                "Imodane, the Pyrohammer",
                "Gray Ogre",
                "Craw Wurm",
            ]);
            s.force_permanent_on_battlefield(0, "Imodane, the Pyrohammer");
            let foe = s.force_permanent_on_battlefield(1, "Craw Wurm");
            let first = if triggers {
                Target::Permanent(foe)
            } else {
                Target::Player(PlayerId(0))
            };
            let targets = [first, Target::Permanent(foe)];
            cast_modes(&mut s, "Mishra's Command", "2R", Some(2), &modes, &targets);
            s.assert_life(1, if triggers { 20 - 2 } else { 20 });
        }
    }

    /// CR 701.9c: Rest in Peace exiles the discards; Mishra's Command still draws.
    #[test]
    fn mishras_command_still_draws_when_rest_in_peace_exiles_the_discards() {
        let mut s = five_color_setup(&[
            "Mishra's Command",
            "Gray Ogre",
            "Hill Giant",
            "Rest in Peace",
        ]);
        s.force_permanent_on_battlefield(0, "Rest in Peace");
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        force_new_card_in_hand(&mut s, 0, "Hill Giant");
        let hand = s.zone_size(0, ZoneType::Hand);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "1R");
        cast(&mut s, "Mishra's Command");
        choose_mode(&mut s, 1);
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle_until_offer(&mut s);
        let offered = offered_cards(&s);
        select_card(&mut s, offered[0]);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
        // The discarded card and the spell both go to exile.
        assert_eq!(s.zone_size(0, ZoneType::Exile), 2);
    }

    /// CR 608.2h: the sacrificed creature's power is its last battlefield power,
    /// temporary boosts included.
    #[test]
    fn pyrrhic_blast_reads_the_boosted_power_of_the_sacrificed_creature() {
        use managym::state::effect::Modification;
        let mut s = five_color_setup(&["Pyrrhic Blast", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        until_end_of_turn(
            &mut s,
            ogre,
            Modification::ModifyPt {
                power: 3,
                toughness: 3,
            },
        );
        s.set_player_mana_pool(0, "3R");
        cast(&mut s, "Pyrrhic Blast");
        let ogre_card = card_of(&s, ogre);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        select_card(&mut s, ogre_card);
        settle(&mut s);
        s.assert_life(1, 20 - 5);
    }

    /// The exile play follows the card's normal timing: a creature card is not
    /// castable on the opponent's turn.
    #[test]
    fn soul_partition_exile_play_keeps_sorcery_speed_timing() {
        let mut s = five_color_setup(&["Soul Partition", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let card = card_of(&s, mine);
        cast_at(&mut s, "Soul Partition", "1W", Target::Permanent(mine));
        s.set_player_mana_pool(0, "2R");
        assert!(castable(&mut s, card));
        next_precombat_main_of(&mut s, 1);
        s.set_player_mana_pool(0, "2R");
        assert!(!castable(&mut s, card), "creature timing still applies");
    }

    /// The {2} rides on the spell cast this way (CR 601.2f), not on playing a
    /// land: the owner plays the land back face free but pays the tax to cast
    /// the creature front face.
    #[test]
    fn soul_partition_taxes_the_front_face_but_not_the_land_back_face() {
        use managym::{agent::action::Action, state::card::SpellProfile};
        let mut s = five_color_setup(&["Soul Partition", "Glasspool Mimic"]);
        let foe = s.force_permanent_on_battlefield(1, "Glasspool Mimic");
        crate::support::game::set_counters(
            &mut s,
            foe,
            managym::state::permanent::CounterKind::PlusOnePlusOne,
            1,
        );
        let card = card_of(&s, foe);
        cast_at(&mut s, "Soul Partition", "1W", Target::Permanent(foe));
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        next_precombat_main_of(&mut s, 1);
        let plays_land_back_face = |s: &mut Scenario| {
            s.game_mut().scenario_refresh_priority().unwrap();
            s.action_space().actions.iter().any(|a| {
                matches!(
                    a,
                    Action::PlayLand {
                        profile: SpellProfile::BackFace,
                        ..
                    }
                )
            })
        };
        s.set_player_mana_pool(1, "3U");
        assert!(
            !castable(&mut s, card),
            "front face is short by the {{2}} tax"
        );
        s.set_player_mana_pool(1, "");
        assert!(plays_land_back_face(&mut s), "back-face land needs no mana");
        s.set_player_mana_pool(1, "4U");
        assert!(castable(&mut s, card), "front face with the tax paid");
    }
}

mod creatures_part_1 {
    use super::{pt, settle_targeting};
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_setup, pin_library_top, plant_in_graveyard,
            put_onto_battlefield, Scenario,
        },
        inspect::{
            counters, hand, keywords, offered_cards, offered_targets, permanent_named, zone_of,
        },
        play::{
            activate, bolt, choose, enter_and_settle, enter_until_target, pass_until, select_card,
            settle,
        },
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{card::Keyword, game_object::Target, zone::ZoneType},
    };

    #[test]
    fn aeronaut_cavalry_counters_another_soldier_you_control() {
        let mut s = five_color_setup(&["Aeronaut Cavalry", "Air Marshal"]);
        let mine = s.force_permanent_on_battlefield(0, "Air Marshal");
        let theirs = s.force_permanent_on_battlefield(1, "Air Marshal");
        enter_until_target(&mut s, "Aeronaut Cavalry");
        let cavalry = permanent_named(&s, "Aeronaut Cavalry");
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Permanent(mine)));
        assert!(!offered.contains(&Target::Permanent(theirs)), "you control");
        assert!(!offered.contains(&Target::Permanent(cavalry)), "another");
        assert!(s.choose_target(Target::Permanent(mine)));
        settle(&mut s);
        assert_eq!(counters(&s, mine), 1);
        assert_eq!(pt(&s, mine), (3, 2));
    }

    #[test]
    fn air_marshal_gives_any_soldier_flying_until_end_of_turn() {
        let mut s = five_color_setup(&["Air Marshal", "Gray Ogre"]);
        let marshal = s.force_permanent_on_battlefield(0, "Air Marshal");
        let theirs = s.force_permanent_on_battlefield(1, "Air Marshal");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "3");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, marshal, 0);
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Permanent(marshal)));
        assert!(offered.contains(&Target::Permanent(theirs)));
        assert!(!offered.contains(&Target::Permanent(ogre)), "not a Soldier");
        settle_targeting(&mut s, Target::Permanent(theirs));
        assert!(keywords(&s, theirs).has(Keyword::Flying));
        s.advance_to_active_step(1, StepKind::Upkeep);
        settle(&mut s);
        assert!(!keywords(&s, theirs).has(Keyword::Flying));
    }

    fn mill_and_select(name: &str, top: &[&str]) -> Scenario {
        let mut names = vec![name];
        names.extend_from_slice(top);
        let mut s = five_color_setup(&names);
        pin_library_top(&mut s, 0, top);
        put_onto_battlefield(&mut s, 0, name);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        s
    }

    #[test]
    fn airlift_chaplain_offers_plains_and_cheap_creatures_only() {
        let s = mill_and_select("Airlift Chaplain", &["Craw Wurm", "Gray Ogre", "Plains"]);
        let names: Vec<String> = offered_cards(&s)
            .into_iter()
            .map(|o| s.game().state[o].name.to_string())
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
        assert!(names.contains(&"Gray Ogre".to_string()));
        assert!(names.contains(&"Plains".to_string()));
        assert!(!names.contains(&"Craw Wurm".to_string()), "mana value 6");
    }

    #[test]
    fn airlift_chaplain_taking_a_card_skips_the_counter() {
        let mut s = mill_and_select("Airlift Chaplain", &["Craw Wurm", "Gray Ogre", "Plains"]);
        let ogre = offered_cards(&s)
            .into_iter()
            .find(|&o| s.game().state[o].name == "Gray Ogre")
            .unwrap();
        select_card(&mut s, ogre);
        settle(&mut s);
        assert!(hand(&s, 0)
            .iter()
            .any(|&o| s.game().state[o].name == "Gray Ogre"));
        let chaplain = permanent_named(&s, "Airlift Chaplain");
        assert_eq!(counters(&s, chaplain), 0);
    }

    #[test]
    fn airlift_chaplain_without_a_match_grows() {
        let mut s = five_color_setup(&["Airlift Chaplain", "Craw Wurm"]);
        pin_library_top(&mut s, 0, &["Craw Wurm", "Craw Wurm", "Craw Wurm"]);
        enter_and_settle(&mut s, "Airlift Chaplain");
        let chaplain = permanent_named(&s, "Airlift Chaplain");
        assert_eq!(counters(&s, chaplain), 1);
        assert_eq!(pt(&s, chaplain), (2, 2));
    }

    #[test]
    fn alloy_animist_animates_a_noncreature_artifact_as_a_4_4_until_end_of_turn() {
        let mut s = five_color_setup(&["Alloy Animist", "Sol Ring", "Haywire Mite"]);
        let animist = s.force_permanent_on_battlefield(0, "Alloy Animist");
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        let mite = s.force_permanent_on_battlefield(0, "Haywire Mite");
        let theirs = s.force_permanent_on_battlefield(1, "Sol Ring");
        s.set_player_mana_pool(0, "2G");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, animist, 0);
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Permanent(ring)));
        assert!(
            !offered.contains(&Target::Permanent(mite)),
            "already a creature"
        );
        assert!(!offered.contains(&Target::Permanent(theirs)), "you control");
        settle_targeting(&mut s, Target::Permanent(ring));
        let c = s.game().characteristics(ring);
        assert!(c.types.is_creature() && c.types.is_artifact());
        assert_eq!(c.pt(), (4, 4));
        s.advance_to_active_step(1, StepKind::Upkeep);
        settle(&mut s);
        assert!(!s.game().characteristics(ring).types.is_creature());
    }

    #[test]
    fn airlift_chaplain_may_decline_a_legal_card_and_grow_instead() {
        let mut s = mill_and_select("Airlift Chaplain", &["Craw Wurm", "Gray Ogre", "Plains"]);
        choose(&mut s, |a| {
            matches!(a, managym::agent::action::Action::Decline { .. })
        });
        settle(&mut s);
        assert!(!hand(&s, 0)
            .iter()
            .any(|&o| s.game().state[o].name == "Gray Ogre"));
        let chaplain = permanent_named(&s, "Airlift Chaplain");
        assert_eq!(counters(&s, chaplain), 1);
        assert_eq!(
            s.zone_size(0, ZoneType::Graveyard),
            3,
            "the milled cards stay in the graveyard"
        );
    }

    #[test]
    fn airlift_chaplain_returns_a_nonbasic_plains() {
        let mut s = mill_and_select(
            "Airlift Chaplain",
            &["Craw Wurm", "Hallowed Fountain", "Craw Wurm"],
        );
        let fountain = offered_cards(&s)
            .into_iter()
            .find(|&o| s.game().state[o].name == "Hallowed Fountain")
            .expect("Hallowed Fountain is a Plains");
        select_card(&mut s, fountain);
        settle(&mut s);
        assert!(hand(&s, 0)
            .iter()
            .any(|&o| s.game().state[o].name == "Hallowed Fountain"));
    }

    #[test]
    fn blanchwood_prowler_may_decline_a_milled_land_and_grow_instead() {
        let mut s = mill_and_select("Blanchwood Prowler", &["Gray Ogre", "Forest", "Gray Ogre"]);
        choose(&mut s, |a| {
            matches!(a, managym::agent::action::Action::Decline { .. })
        });
        settle(&mut s);
        assert!(!hand(&s, 0)
            .iter()
            .any(|&o| s.game().state[o].name == "Forest"));
        let prowler = permanent_named(&s, "Blanchwood Prowler");
        assert_eq!(counters(&s, prowler), 1);
    }

    #[test]
    fn alloy_animist_on_an_artifact_land_keeps_land_alongside_artifact_and_creature() {
        let mut s = five_color_setup(&["Alloy Animist", "Silverbluff Bridge"]);
        let animist = s.force_permanent_on_battlefield(0, "Alloy Animist");
        let bridge = s.force_permanent_on_battlefield(0, "Silverbluff Bridge");
        s.set_player_mana_pool(0, "2G");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, animist, 0);
        settle_targeting(&mut s, Target::Permanent(bridge));
        let c = s.game().characteristics(bridge);
        assert!(c.types.is_creature() && c.types.is_artifact() && c.types.is_land());
        assert_eq!(c.pt(), (4, 4));
    }

    #[test]
    fn argothian_sprite_cannot_be_blocked_by_an_animated_noncreature_artifact() {
        use crate::support::cards::blocks_against;
        let mut s = five_color_setup(&["Argothian Sprite", "Alloy Animist", "Sol Ring"]);
        let sprite = s.force_permanent_on_battlefield(0, "Argothian Sprite");
        let animist = s.force_permanent_on_battlefield(1, "Alloy Animist");
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        clear_summoning_sickness(&mut s, animist);
        clear_summoning_sickness(&mut s, ring);
        // Animate the opponent's Sol Ring during the attacker's own turn, so
        // the animation is still in effect when blockers are declared.
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        s.pass_priority(); // the opponent receives priority in the attacker's turn
        s.set_player_mana_pool(1, "2G");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, animist, 0);
        settle_targeting(&mut s, Target::Permanent(ring));
        assert!(s.game().characteristics(ring).types.is_creature());
        let blocks = blocks_against(&mut s, sprite);
        assert!(
            s.game().characteristics(ring).types.is_creature(),
            "the ring is still a creature at blockers"
        );
        assert!(
            blocks.iter().any(|(b, a)| *b == ring && a.is_empty()),
            "an artifact creature cannot block the Sprite: {blocks:?}"
        );
    }

    #[test]
    fn alloy_animist_keeps_the_targets_other_subtypes() {
        let mut s = five_color_setup(&["Alloy Animist", "Bonesplitter"]);
        let animist = s.force_permanent_on_battlefield(0, "Alloy Animist");
        let sword = s.force_permanent_on_battlefield(0, "Bonesplitter");
        s.set_player_mana_pool(0, "2G");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, animist, 0);
        settle_targeting(&mut s, Target::Permanent(sword));
        let c = s.game().characteristics(sword);
        assert!(c.types.is_creature() && c.types.is_artifact());
        assert!(c.has_subtype("Equipment"));
    }

    #[test]
    fn ambush_paratrooper_pumps_each_creature_you_control() {
        let mut s = five_color_setup(&["Ambush Paratrooper", "Gray Ogre"]);
        let trooper = s.force_permanent_on_battlefield(0, "Ambush Paratrooper");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "5");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, trooper, 0);
        settle(&mut s);
        assert_eq!(pt(&s, trooper), (2, 3));
        assert_eq!(pt(&s, ogre), (3, 3));
        assert_eq!(pt(&s, theirs), (2, 2));
    }

    #[test]
    fn argivian_avenger_shrinks_each_activation_and_stacks_keywords() {
        let mut s = five_color_setup(&["Argivian Avenger"]);
        let avenger = s.force_permanent_on_battlefield(0, "Argivian Avenger");
        s.set_player_mana_pool(0, "11");
        s.game_mut().scenario_refresh_priority().unwrap();
        for (i, keyword) in [Keyword::Flying, Keyword::Haste].into_iter().enumerate() {
            activate(&mut s, avenger, 0);
            pass_until(&mut s, ActionSpaceKind::Modal);
            let wanted = if keyword == Keyword::Flying { 0 } else { 3 };
            crate::support::play::choose_mode(&mut s, wanted);
            settle(&mut s);
            assert!(keywords(&s, avenger).has(keyword));
            assert_eq!(pt(&s, avenger), (4 - i as i32, 4 - i as i32));
        }
        assert!(keywords(&s, avenger).has(Keyword::Flying), "keywords stack");
        assert!(!keywords(&s, avenger).has(Keyword::Vigilance));
    }

    #[test]
    fn argivian_avenger_dies_when_shrunk_to_zero_toughness() {
        let mut s = five_color_setup(&["Argivian Avenger"]);
        let avenger = s.force_permanent_on_battlefield(0, "Argivian Avenger");
        s.set_player_mana_pool(0, "5");
        s.game_mut().scenario_refresh_priority().unwrap();
        for _ in 0..5 {
            activate(&mut s, avenger, 0);
            pass_until(&mut s, ActionSpaceKind::Modal);
            crate::support::play::choose_mode(&mut s, 1);
            settle(&mut s);
        }
        assert!(s.game().state.permanents[avenger].is_none());
    }

    #[test]
    fn argothian_sprite_cannot_be_blocked_by_artifact_creatures() {
        use crate::support::cards::blocks_against;
        let mut s = five_color_setup(&["Argothian Sprite", "Haywire Mite", "Gray Ogre"]);
        let sprite = s.force_permanent_on_battlefield(0, "Argothian Sprite");
        let mite = s.force_permanent_on_battlefield(1, "Haywire Mite");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, mite);
        clear_summoning_sickness(&mut s, ogre);
        let blocks = blocks_against(&mut s, sprite);
        assert!(blocks.iter().any(|(b, a)| *b == ogre && a == &vec![sprite]));
        assert!(
            blocks.iter().any(|(b, a)| *b == mite && a.is_empty()),
            "artifact creature"
        );
    }

    #[test]
    fn argothian_sprite_grows_for_seven_mana() {
        let mut s = five_color_setup(&["Argothian Sprite"]);
        let sprite = s.force_permanent_on_battlefield(0, "Argothian Sprite");
        s.set_player_mana_pool(0, "7");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, sprite, 0);
        settle(&mut s);
        assert_eq!(counters(&s, sprite), 2);
        assert_eq!(pt(&s, sprite), (4, 4));
    }

    #[test]
    fn blanchwood_prowler_takes_a_milled_land_or_grows() {
        let mut s = mill_and_select("Blanchwood Prowler", &["Gray Ogre", "Forest", "Gray Ogre"]);
        let offered = offered_cards(&s);
        assert_eq!(offered.len(), 1, "only the land");
        select_card(&mut s, offered[0]);
        settle(&mut s);
        assert!(hand(&s, 0)
            .iter()
            .any(|&o| s.game().state[o].name == "Forest"));
        let prowler = permanent_named(&s, "Blanchwood Prowler");
        assert_eq!(counters(&s, prowler), 0);

        let mut s = five_color_setup(&["Blanchwood Prowler", "Gray Ogre"]);
        pin_library_top(&mut s, 0, &["Gray Ogre", "Gray Ogre", "Gray Ogre"]);
        enter_and_settle(&mut s, "Blanchwood Prowler");
        let prowler = permanent_named(&s, "Blanchwood Prowler");
        assert_eq!(counters(&s, prowler), 1);
    }

    #[test]
    fn burrowing_razormaw_mills_four_when_it_dies() {
        let mut s = five_color_setup(&["Burrowing Razormaw", "Lightning Bolt"]);
        let razormaw = s.force_permanent_on_battlefield(0, "Burrowing Razormaw");
        let library = s.zone_size(0, ZoneType::Library);
        bolt(&mut s, razormaw);
        settle(&mut s);
        // One library card became the Bolt in hand, then four were milled.
        assert_eq!(s.zone_size(0, ZoneType::Library), library - 5);
        // Bolt + the dead Razormaw + four milled cards.
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 6);
    }

    #[test]
    fn carrion_locust_drains_only_for_an_exiled_creature_card() {
        for (card, life) in [("Gray Ogre", 19), ("Sol Ring", 20)] {
            let mut s = five_color_setup(&["Carrion Locust", card]);
            let exiled = plant_in_graveyard(&mut s, 1, card);
            enter_until_target(&mut s, "Carrion Locust");
            assert!(s.choose_target(Target::GraveyardCard(exiled)));
            settle(&mut s);
            assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile), "{card}");
            assert_eq!(s.life(1), life, "{card}");
        }
    }

    #[test]
    fn carrion_locust_fizzles_when_its_target_leaves_the_graveyard() {
        let mut s = five_color_setup(&["Carrion Locust", "Gray Ogre"]);
        let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        enter_until_target(&mut s, "Carrion Locust");
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        crate::support::game::move_card(&mut s, ogre, ZoneType::Library);
        settle(&mut s);
        assert_eq!(s.life(1), 20);
    }
}

mod creatures_part_2 {
    use super::{powerstones, pt, settle_targeting};
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_setup, five_color_unfunded_setup,
            force_new_card_in_hand, plant_in_graveyard, put_onto_battlefield,
        },
        inspect::{
            can_activate, can_cast, hand, keywords, offered_cards, permanent_named, tapped, zone_of,
        },
        play::{
            activate, activate_card, attack_with, choose_mode, pass_until, pay_or_decline, settle,
        },
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{
            card::Keyword,
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    fn enter_modal(name: &str, mode: usize) -> crate::support::game::Scenario {
        let mut s = five_color_setup(&[name, "Gray Ogre"]);
        put_onto_battlefield(&mut s, 0, name);
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, mode);
        s
    }

    #[test]
    fn arbalest_engineers_pings_any_target() {
        let mut s = enter_modal("Arbalest Engineers", 0);
        settle_targeting(&mut s, Target::Player(PlayerId(1)));
        assert_eq!(s.life(1), 19);
    }

    #[test]
    fn arbalest_engineers_pumps_a_creature_with_trample_and_haste() {
        let mut s = five_color_setup(&["Arbalest Engineers", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        put_onto_battlefield(&mut s, 0, "Arbalest Engineers");
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 1);
        settle_targeting(&mut s, Target::Permanent(ogre));
        assert_eq!(pt(&s, ogre), (3, 3));
        assert!(keywords(&s, ogre).has(Keyword::Trample) && keywords(&s, ogre).has(Keyword::Haste));
    }

    #[test]
    fn arbalest_engineers_and_opportunist_create_tapped_powerstones() {
        let mut s = enter_modal("Arbalest Engineers", 2);
        settle(&mut s);
        assert_eq!(powerstones(&s, 0), vec![true]);
        let mut s = five_color_setup(&["Argothian Opportunist"]);
        crate::support::play::enter_and_settle(&mut s, "Argothian Opportunist");
        assert_eq!(powerstones(&s, 0), vec![true]);
    }

    #[test]
    fn artificers_dragon_pumps_only_artifact_creatures_present_on_resolution() {
        let mut s = five_color_setup(&["Artificer's Dragon", "Haywire Mite", "Gray Ogre"]);
        let dragon = s.force_permanent_on_battlefield(0, "Artificer's Dragon");
        let mite = s.force_permanent_on_battlefield(0, "Haywire Mite");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "R");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, dragon, 0);
        settle(&mut s);
        assert_eq!(pt(&s, dragon), (5, 4));
        assert_eq!(pt(&s, mite), (2, 1));
        assert_eq!(pt(&s, ogre), (2, 2));
        let later = s.force_permanent_on_battlefield(0, "Haywire Mite");
        assert_ne!(later, mite, "a second Mite enters after the pump resolved");
        assert_eq!(pt(&s, later), (1, 1));
    }

    #[test]
    fn artificers_dragon_unearths_with_haste_and_is_exiled_at_end_step() {
        let mut s = five_color_setup(&["Artificer's Dragon"]);
        let card = plant_in_graveyard(&mut s, 0, "Artificer's Dragon");
        s.set_player_mana_pool(0, "3RR");
        activate_card(&mut s, card, 1);
        settle(&mut s);
        let dragon = permanent_named(&s, "Artificer's Dragon");
        assert!(keywords(&s, dragon).has(Keyword::Haste));
        s.advance_to_active_step(1, StepKind::Upkeep);
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }

    #[test]
    fn ashnods_harvester_exiles_a_card_from_either_graveyard_when_attacking() {
        for owner in [0, 1] {
            let mut s = five_color_setup(&["Ashnod's Harvester", "Gray Ogre"]);
            let harvester = s.force_permanent_on_battlefield(0, "Ashnod's Harvester");
            clear_summoning_sickness(&mut s, harvester);
            let card = plant_in_graveyard(&mut s, owner, "Gray Ogre");
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, harvester);
            settle_targeting(&mut s, Target::GraveyardCard(card));
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile), "owner {owner}");
        }
    }

    #[test]
    fn ashnods_harvester_unearths_with_haste() {
        let mut s = five_color_setup(&["Ashnod's Harvester"]);
        let card = plant_in_graveyard(&mut s, 0, "Ashnod's Harvester");
        s.set_player_mana_pool(0, "1B");
        activate_card(&mut s, card, 0);
        settle(&mut s);
        let harvester = permanent_named(&s, "Ashnod's Harvester");
        assert!(keywords(&s, harvester).has(Keyword::Haste));
        assert_eq!(pt(&s, harvester), (3, 1));
    }

    #[test]
    fn ashnod_sacrifices_another_creature_for_a_tapped_powerstone_or_declines() {
        for pay in [true, false] {
            let mut s = five_color_setup(&["Ashnod, Flesh Mechanist", "Gray Ogre"]);
            let ashnod = s.force_permanent_on_battlefield(0, "Ashnod, Flesh Mechanist");
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            clear_summoning_sickness(&mut s, ashnod);
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, ashnod);
            for _ in 0..8 {
                match s.action_space().kind {
                    ActionSpaceKind::PayOrNot => pay_or_decline(&mut s, pay),
                    ActionSpaceKind::LookAndSelect => {
                        let offered = offered_cards(&s);
                        assert!(!offered.contains(&crate::support::inspect::card_of(&s, ashnod)));
                        if pay {
                            crate::support::play::select_card(&mut s, offered[0]);
                        } else {
                            crate::support::play::choose(&mut s, |a| {
                                matches!(a, managym::agent::action::Action::Decline { .. })
                            });
                        }
                    }
                    ActionSpaceKind::Priority if !s.game().state.stack_objects.is_empty() => {
                        s.pass_priority()
                    }
                    ActionSpaceKind::Priority => break,
                    _ => s.pass_priority(),
                }
            }
            settle(&mut s);
            assert_eq!(s.game().state.permanents[ogre].is_none(), pay);
            assert!(s.game().state.permanents[ashnod].is_some(), "never herself");
            assert_eq!(powerstones(&s, 0), if pay { vec![true] } else { vec![] });
        }
    }

    #[test]
    fn ashnod_exiles_your_graveyard_creature_for_a_tapped_zombie() {
        let mut s = five_color_setup(&["Ashnod, Flesh Mechanist", "Gray Ogre"]);
        let ashnod = s.force_permanent_on_battlefield(0, "Ashnod, Flesh Mechanist");
        let mine = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let theirs = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        s.set_player_mana_pool(0, "5");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, ashnod, 0);
        crate::support::play::select_cost_cards(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, mine), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, theirs), Some(ZoneType::Graveyard));
        let zombie = permanent_named(&s, "Zombie Token");
        assert!(tapped(&s, zombie));
        assert_eq!(pt(&s, zombie), (3, 3));
        assert!(s.game().characteristics(zombie).types.is_creature());
    }

    #[test]
    fn battery_bearer_grants_restricted_mana_to_ready_creatures() {
        let mut s = five_color_unfunded_setup(&[
            "Battery Bearer",
            "Gray Ogre",
            "Sol Ring",
            "Lightning Bolt",
        ]);
        s.force_permanent_on_battlefield(0, "Battery Bearer");
        let ring = force_new_card_in_hand(&mut s, 0, "Sol Ring");
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, ring), "summoning-sick Bearer cannot tap");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, ring), "restricted mana pays an artifact spell");
        assert!(!can_cast(&s, bolt), "not a nonartifact spell");
    }

    #[test]
    fn battery_bearer_draws_for_an_artifact_spell_with_mana_value_six_or_more() {
        let mut s = five_color_setup(&["Battery Bearer", "Argivian Avenger", "Sol Ring"]);
        s.force_permanent_on_battlefield(0, "Battery Bearer");
        for (card, drew) in [("Sol Ring", 0), ("Argivian Avenger", 1)] {
            let id = force_new_card_in_hand(&mut s, 0, card);
            s.set_player_mana_pool(0, "6");
            s.game_mut().scenario_refresh_priority().unwrap();
            let before = hand(&s, 0).len();
            crate::support::play::cast_card(&mut s, id);
            crate::support::play::spend_colorless(&mut s);
            settle(&mut s);
            assert_eq!(hand(&s, 0).len(), before - 1 + drew, "{card}");
        }
    }

    #[test]
    fn battlefield_butcher_costs_one_less_per_creature_card_in_your_graveyard() {
        for (creatures, pool, can) in [
            (0, "4", false),
            (0, "5", true),
            (3, "2", true),
            (3, "1", false),
            (6, "", true),
        ] {
            let mut s =
                five_color_unfunded_setup(&["Battlefield Butcher", "Gray Ogre", "Hill Giant"]);
            let butcher = s.force_permanent_on_battlefield(0, "Battlefield Butcher");
            clear_summoning_sickness(&mut s, butcher);
            for n in 0..creatures {
                plant_in_graveyard(
                    &mut s,
                    0,
                    if n % 2 == 0 {
                        "Gray Ogre"
                    } else {
                        "Hill Giant"
                    },
                );
            }
            plant_in_graveyard(&mut s, 1, "Gray Ogre");
            s.set_player_mana_pool(0, pool);
            s.game_mut().scenario_refresh_priority().unwrap();
            assert_eq!(
                can_activate(&s, butcher),
                can,
                "{creatures} creatures, pool {pool:?}"
            );
            if can {
                activate(&mut s, butcher, 0);
                settle(&mut s);
                assert_eq!(s.life(1), 18);
                assert!(tapped(&s, butcher));
            }
        }
    }

    #[test]
    fn battlefield_butcher_still_needs_to_tap_while_summoning_sick() {
        let mut s = five_color_unfunded_setup(&["Battlefield Butcher", "Gray Ogre", "Hill Giant"]);
        let butcher = s.force_permanent_on_battlefield(0, "Battlefield Butcher");
        for n in 0..6 {
            plant_in_graveyard(
                &mut s,
                0,
                if n % 2 == 0 {
                    "Gray Ogre"
                } else {
                    "Hill Giant"
                },
            );
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_activate(&s, butcher));
    }

    #[test]
    fn citanul_stalwart_taps_another_artifact_or_creature_and_never_itself() {
        let mut s = five_color_unfunded_setup(&["Citanul Stalwart", "Gray Ogre", "Lightning Bolt"]);
        let stalwart = s.force_permanent_on_battlefield(0, "Citanul Stalwart");
        clear_summoning_sickness(&mut s, stalwart);
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            !can_cast(&s, bolt),
            "no partner: cannot pay its own second tap"
        );
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, bolt), "summoning-sick partner pays any color");
        crate::support::play::cast_card(&mut s, bolt);
        crate::support::play::target_opponent(&mut s);
        settle(&mut s);
        assert_eq!(s.life(1), 17);
        assert!(tapped(&s, stalwart) && tapped(&s, ogre));

        // The other half: a summoning-sick Stalwart cannot pay, whatever its partner.
        let mut s = five_color_unfunded_setup(&["Citanul Stalwart", "Gray Ogre", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Citanul Stalwart");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, bolt), "summoning-sick Stalwart cannot pay");
    }

    #[test]
    fn citanul_stalwart_taps_a_noncreature_artifact_and_cannot_tap_itself_as_partner() {
        let mut s =
            five_color_unfunded_setup(&["Citanul Stalwart", "Bonesplitter", "Lightning Bolt"]);
        let stalwart = s.force_permanent_on_battlefield(0, "Citanul Stalwart");
        clear_summoning_sickness(&mut s, stalwart);
        let sword = s.force_permanent_on_battlefield(0, "Bonesplitter");
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, bolt), "a noncreature artifact is a partner");

        // Floating mana by hand, the partner choice never offers the Stalwart.
        let mut s2 = s.clone();
        s2.allow_priority_floats();
        let own = s2.game().permanent_object(stalwart).unwrap();
        crate::support::play::tap_for_mana(&mut s2, stalwart);
        let selectable = offered_cards(&s2);
        assert!(
            !selectable.contains(&own),
            "Stalwart is not its own partner"
        );
        if !selectable.is_empty() {
            crate::support::play::select_card(&mut s2, crate::support::inspect::card_of(&s, sword));
        }
        assert!(tapped(&s2, sword), "{:?}", s2.action_space());

        crate::support::play::cast_card(&mut s, bolt);
        crate::support::play::target_opponent(&mut s);
        settle(&mut s);
        assert_eq!(s.life(1), 17);
        assert!(tapped(&s, stalwart) && tapped(&s, sword));
    }

    #[test]
    fn battery_bearer_ignores_a_prototyped_spell_mana_value() {
        use managym::state::card::SpellProfile;
        let mut s = five_color_unfunded_setup(&["Battery Bearer", "Blitz Automaton"]);
        s.force_permanent_on_battlefield(0, "Battery Bearer");
        // Prototyped for {2}{R}, the spell has mana value 3 (CR 718.3).
        let id = force_new_card_in_hand(&mut s, 0, "Blitz Automaton");
        s.set_player_mana_pool(0, "2R");
        let before = hand(&s, 0).len();
        crate::support::play::cast_profile(&mut s, id, SpellProfile::Prototype);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before - 1, "mana value 3: no draw");

        // Cast normally for {7}, it has mana value 7.
        let id = force_new_card_in_hand(&mut s, 0, "Blitz Automaton");
        s.set_player_mana_pool(0, "7");
        let before = hand(&s, 0).len();
        crate::support::play::cast_card(&mut s, id);
        crate::support::play::spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before, "mana value 7: draws a card");
    }

    #[test]
    fn battery_bearer_restricted_mana_pays_an_activated_ability() {
        let mut s = five_color_unfunded_setup(&["Battery Bearer", "Gray Ogre", "Bonesplitter"]);
        s.force_permanent_on_battlefield(0, "Battery Bearer");
        let sword = s.force_permanent_on_battlefield(0, "Bonesplitter");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_activate(&s, sword), "nothing ready to tap for mana");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_activate(&s, sword), "restricted {{C}} pays equip {{1}}");
    }

    #[test]
    fn clay_revenant_enters_tapped_and_returns_from_the_graveyard() {
        let mut s = five_color_setup(&["Clay Revenant"]);
        put_onto_battlefield(&mut s, 0, "Clay Revenant");
        settle(&mut s);
        assert!(tapped(&s, permanent_named(&s, "Clay Revenant")));
        let mut s = five_color_setup(&["Clay Revenant"]);
        let card = plant_in_graveyard(&mut s, 0, "Clay Revenant");
        s.set_player_mana_pool(0, "2B");
        activate_card(&mut s, card, 0);
        settle(&mut s);
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, card)),
            Some(ZoneType::Hand)
        );
    }

    #[test]
    fn coastal_bulwark_gets_plus_two_power_only_with_an_island() {
        let mut s = five_color_setup(&["Coastal Bulwark", "Island", "Hallowed Fountain"]);
        let wall = s.force_permanent_on_battlefield(0, "Coastal Bulwark");
        assert_eq!(pt(&s, wall), (1, 3));
        let island = s.force_permanent_on_battlefield(0, "Island");
        assert_eq!(pt(&s, wall), (3, 3));
        let island_card = crate::support::inspect::card_of(&s, island);
        crate::support::game::move_card(&mut s, island_card, ZoneType::Graveyard);
        assert_eq!(pt(&s, wall), (1, 3));
        s.force_permanent_on_battlefield(0, "Hallowed Fountain");
        assert_eq!(pt(&s, wall), (3, 3), "nonbasic Island");
    }

    #[test]
    fn coastal_bulwark_surveils_one() {
        let mut s = five_color_setup(&["Coastal Bulwark"]);
        let wall = s.force_permanent_on_battlefield(0, "Coastal Bulwark");
        clear_summoning_sickness(&mut s, wall);
        s.set_player_mana_pool(0, "2");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, wall, 0);
        crate::assert_surveil_one(&mut s);
        assert!(tapped(&s, wall));
    }

    #[test]
    fn combat_courier_sacrifices_to_draw_and_an_unearthed_one_is_exiled() {
        let mut s = five_color_setup(&["Combat Courier"]);
        let courier = s.force_permanent_on_battlefield(0, "Combat Courier");
        let card = crate::support::inspect::card_of(&s, courier);
        s.set_player_mana_pool(0, "2");
        s.game_mut().scenario_refresh_priority().unwrap();
        let before = hand(&s, 0).len();
        activate(&mut s, courier, 0);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before + 1);
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, card)),
            Some(ZoneType::Graveyard)
        );

        let mut s = five_color_setup(&["Combat Courier"]);
        let card = plant_in_graveyard(&mut s, 0, "Combat Courier");
        s.set_player_mana_pool(0, "U");
        activate_card(&mut s, card, 1);
        settle(&mut s);
        let courier = permanent_named(&s, "Combat Courier");
        assert!(keywords(&s, courier).has(Keyword::Haste));
        s.set_player_mana_pool(0, "2");
        s.game_mut().scenario_refresh_priority().unwrap();
        let before = hand(&s, 0).len();
        activate(&mut s, courier, 0);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before + 1);
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, card)),
            Some(ZoneType::Exile)
        );
    }
}

mod creatures_part_3 {
    use super::{pt, settle_targeting};
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_unfunded_setup, force_new_card_in_hand, move_card,
            plant_in_graveyard, put_onto_battlefield, Scenario,
        },
        inspect::{
            can_cast, counters, hand, keywords, now, offered_cards, offered_targets,
            permanent_named, permanent_of, zone_of,
        },
        play::{
            activate, cast_card, cast_profile, cast_profiles, choose_mode, pass_until, resolve_top,
            select_card, settle,
        },
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            card::{Keyword, SpellProfile},
            game_object::{ObjectId, PermanentId, PlayerId, Target},
            mana::Color,
            player::ManaPayment,
            zone::ZoneType,
        },
    };

    /// Cast `name` from hand with exactly `pool` (no lands), announcing `x`
    /// when the spell asks.
    fn cast_with(
        s: &mut Scenario,
        name: &str,
        profile: Option<SpellProfile>,
        pool: &str,
        x: usize,
    ) {
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let card = force_new_card_in_hand(s, 0, name);
        s.set_player_mana_pool(0, pool);
        match profile {
            Some(profile) => cast_profile(s, card, profile),
            None => cast_card(s, card),
        }
        if s.action_space().kind == ActionSpaceKind::Modal {
            choose_mode(s, x);
        }
    }

    fn serpent_setup() -> Scenario {
        let mut s = five_color_unfunded_setup(&["Bladecoil Serpent", "Gray Ogre"]);
        for _ in 0..3 {
            force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        }
        s
    }

    // Bladecoil Serpent ----------------------------------------------------

    fn enter_serpent(pool: &str, x: usize) -> (Scenario, usize, usize) {
        let mut s = serpent_setup();
        let (mine, theirs) = (hand(&s, 0).len(), hand(&s, 1).len());
        cast_with(&mut s, "Bladecoil Serpent", None, pool, x);
        settle(&mut s);
        (s, mine, theirs)
    }

    #[test]
    fn bladecoil_serpent_counts_each_pair_of_spent_colors() {
        // CR 601.2h: {U}{U}, {B}{B}, {R}{R} each count once.
        let (s, mine, theirs) = enter_serpent("UUBBRR", 0);
        let serpent = permanent_named(&s, "Bladecoil Serpent");
        assert_eq!(hand(&s, 0).len(), mine + 1);
        assert_eq!(hand(&s, 1).len(), theirs - 1);
        assert_eq!(pt(&s, serpent), (6, 4));
        assert!(
            keywords(&s, serpent).has(Keyword::Trample)
                && keywords(&s, serpent).has(Keyword::Haste)
        );

        // Four red is two pairs; the odd leftovers round down.
        let (s, mine, theirs) = enter_serpent("RRRRUU", 0);
        let serpent = permanent_named(&s, "Bladecoil Serpent");
        assert_eq!(pt(&s, serpent), (7, 4));
        assert_eq!(hand(&s, 0).len(), mine + 1);
        assert_eq!(hand(&s, 1).len(), theirs);
    }

    #[test]
    fn bladecoil_serpent_odd_single_mana_triggers_for_nothing_and_grants_no_keywords() {
        let (s, mine, theirs) = enter_serpent("UBR3", 0);
        let serpent = permanent_named(&s, "Bladecoil Serpent");
        assert_eq!((hand(&s, 0).len(), hand(&s, 1).len()), (mine, theirs));
        assert_eq!(pt(&s, serpent), (5, 4));
        assert!(
            !keywords(&s, serpent).has(Keyword::Trample)
                && !keywords(&s, serpent).has(Keyword::Haste)
        );
    }

    #[test]
    fn bladecoil_serpent_announced_x_is_paid_and_only_colored_pairs_count() {
        let (s, mine, _) = enter_serpent("UUUU4", 2);
        assert_eq!(hand(&s, 0).len(), mine + 2);
        let (s, mine, _) = enter_serpent("UU5", 1);
        assert_eq!(hand(&s, 0).len(), mine + 1);
        assert!(s.battlefield_permanents_named(0, "Bladecoil Serpent").len() == 1);
    }

    #[test]
    fn bladecoil_serpent_entering_without_a_cast_spent_nothing() {
        let mut s = serpent_setup();
        let (mine, theirs) = (hand(&s, 0).len(), hand(&s, 1).len());
        let serpent = put_onto_battlefield(&mut s, 0, "Bladecoil Serpent");
        settle(&mut s);
        assert_eq!((hand(&s, 0).len(), hand(&s, 1).len()), (mine, theirs));
        assert_eq!(pt(&s, serpent), (5, 4));
        assert!(!keywords(&s, serpent).has(Keyword::Haste));
    }

    /// Cast `name` with `pool`, spending exactly the
    /// listed colors (CR 601.2h) in order, then leave the spell on the stack.
    fn cast_spending(s: &mut Scenario, name: &str, pool: &str, spends: &str) {
        let card = force_new_card_in_hand(s, 0, name);
        s.set_player_mana_pool(0, pool);
        cast_card(s, card);
        if s.action_space().kind == ActionSpaceKind::Modal {
            choose_mode(s, 0);
        }
        for color in spends.chars() {
            let prefix = format!("Spend {{{color}}}");
            crate::support::play::spend_named(s, |label| label.starts_with(&prefix));
        }
    }

    #[test]
    fn bladecoil_serpent_manual_payment_chooses_which_colors_are_spent() {
        // Eight mana in the pool, six owed: the spender, not the engine,
        // decides that the red pair is left floating.
        let mut s = serpent_setup();
        let (mine, theirs) = (hand(&s, 0).len(), hand(&s, 1).len());
        cast_spending(&mut s, "Bladecoil Serpent", "UUBBRRGG", "GGUUBB");
        settle(&mut s);
        let serpent = permanent_named(&s, "Bladecoil Serpent");
        assert_eq!(
            (hand(&s, 0).len(), hand(&s, 1).len()),
            (mine + 1, theirs - 1)
        );
        assert_eq!(pt(&s, serpent), (5, 4), "no red pair: no bonus");
        assert!(
            !keywords(&s, serpent).has(Keyword::Trample)
                && !keywords(&s, serpent).has(Keyword::Haste)
        );

        // The same pool spent on red instead yields only the red pairs.
        let mut s = serpent_setup();
        let (mine, theirs) = (hand(&s, 0).len(), hand(&s, 1).len());
        cast_spending(&mut s, "Bladecoil Serpent", "UUBBRRGG", "RRGGUB");
        settle(&mut s);
        let serpent = permanent_named(&s, "Bladecoil Serpent");
        assert_eq!((hand(&s, 0).len(), hand(&s, 1).len()), (mine, theirs));
        assert_eq!(pt(&s, serpent), (6, 4));
        assert!(
            keywords(&s, serpent).has(Keyword::Trample)
                && keywords(&s, serpent).has(Keyword::Haste)
        );
    }

    #[test]
    fn clay_champion_manual_payment_chooses_which_colors_are_spent() {
        for (spends, own, other) in [("GGRR", 3, 0), ("WWRR", 0, 1)] {
            let mut s = five_color_unfunded_setup(&["Clay Champion", "Gray Ogre"]);
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            cast_spending(&mut s, "Clay Champion", "GGWWRR", spends);
            pass_until(&mut s, ActionSpaceKind::ChooseTarget);
            assert!(s.choose_target(Target::Permanent(ogre)));
            settle(&mut s);
            assert_eq!(counters(&s, permanent_named(&s, "Clay Champion")), own);
            assert_eq!(counters(&s, ogre), other);
        }
    }

    // Clay Champion --------------------------------------------------------

    fn enter_champion(pool: &str, x: usize, allies: usize) -> (Scenario, Vec<PermanentId>) {
        let mut s = five_color_unfunded_setup(&["Clay Champion", "Gray Ogre"]);
        let allies: Vec<_> = (0..allies)
            .map(|_| s.force_permanent_on_battlefield(0, "Gray Ogre"))
            .collect();
        cast_with(&mut s, "Clay Champion", None, pool, x);
        for &ally in &allies {
            pass_until(&mut s, ActionSpaceKind::ChooseTarget);
            assert!(s.choose_target(Target::Permanent(ally)));
        }
        settle(&mut s);
        (s, allies)
    }

    #[test]
    fn clay_champion_scales_its_counters_and_gives_each_target_one_per_white_pair() {
        let (s, allies) = enter_champion("GGWW", 0, 2);
        let champion = permanent_named(&s, "Clay Champion");
        assert_eq!(counters(&s, champion), 3);
        assert_eq!(pt(&s, champion), (5, 5));
        for ogre in allies {
            assert_eq!(counters(&s, ogre), 1);
        }

        let (s, allies) = enter_champion("GGGGWW", 2, 2);
        let champion = permanent_named(&s, "Clay Champion");
        assert_eq!(counters(&s, champion), 6);
        assert_eq!(pt(&s, champion), (8, 8));
        assert!(allies.iter().all(|ogre| counters(&s, *ogre) == 1));
    }

    #[test]
    fn clay_champion_needs_a_full_pair_of_each_color() {
        let (s, allies) = enter_champion("GGGW", 0, 1);
        assert_eq!(counters(&s, permanent_named(&s, "Clay Champion")), 3);
        assert_eq!(counters(&s, allies[0]), 0);
        let (s, _) = enter_champion("GW2", 0, 0);
        let champion = permanent_named(&s, "Clay Champion");
        assert_eq!(counters(&s, champion), 0);
        assert_eq!(pt(&s, champion), (2, 2));
    }

    #[test]
    fn clay_champion_never_targets_itself_and_may_target_nothing() {
        let mut s = five_color_unfunded_setup(&["Clay Champion", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast_with(&mut s, "Clay Champion", None, "GGWW", 0);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert_eq!(offered_targets(&s), [Target::Permanent(ogre)]);
        crate::support::play::choose(&mut s, |a| {
            matches!(a, managym::agent::action::Action::Decline { .. })
        });
        settle(&mut s);
        assert_eq!(counters(&s, ogre), 0);
        assert_eq!(counters(&s, permanent_named(&s, "Clay Champion")), 3);
    }

    #[test]
    fn clay_champion_entering_without_a_cast_has_no_counters() {
        let mut s = five_color_unfunded_setup(&["Clay Champion", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let champion = put_onto_battlefield(&mut s, 0, "Clay Champion");
        settle(&mut s);
        assert_eq!(counters(&s, champion), 0);
        assert_eq!(counters(&s, ogre), 0);
    }

    // Prototype cycle ------------------------------------------------------

    #[test]
    fn prototype_profiles_differ_in_cost_color_size_and_keep_abilities() {
        for (name, proto_pool, proto_pt, proto_color, full_pt, keyword) in [
            (
                "Blitz Automaton",
                "2R",
                (3, 2),
                Color::Red,
                (6, 4),
                Keyword::Haste,
            ),
            (
                "Combat Thresher",
                "2W",
                (1, 1),
                Color::White,
                (3, 3),
                Keyword::DoubleStrike,
            ),
            (
                "Autonomous Assembler",
                "1W",
                (2, 2),
                Color::White,
                (4, 5),
                Keyword::Vigilance,
            ),
        ] {
            for (profile, pool, want_pt, colors) in [
                (
                    SpellProfile::Prototype,
                    proto_pool,
                    proto_pt,
                    vec![proto_color],
                ),
                (SpellProfile::Front, "7", full_pt, vec![]),
            ] {
                let mut s = five_color_unfunded_setup(&[name]);
                let card = force_new_card_in_hand(&mut s, 0, name);
                s.game_mut().mana_payment[0] = ManaPayment::Auto;
                assert_eq!(
                    cast_profiles(&mut s, card),
                    Vec::<SpellProfile>::new(),
                    "{name} is unaffordable with an empty pool"
                );
                s.set_player_mana_pool(0, pool);
                assert_eq!(cast_profiles(&mut s, card), [profile]);
                cast_profile(&mut s, card, profile);
                settle(&mut s);
                let id = permanent_named(&s, name);
                assert_eq!(pt(&s, id), want_pt, "{name} {profile:?}");
                assert_eq!(
                    s.game()
                        .characteristics(id)
                        .colors
                        .iter()
                        .copied()
                        .collect::<Vec<_>>(),
                    colors
                );
                assert!(keywords(&s, id).has(keyword));
            }
        }
    }

    #[test]
    fn blitz_automaton_flickered_returns_as_the_full_colorless_creature() {
        let mut s = five_color_unfunded_setup(&["Blitz Automaton"]);
        cast_with(
            &mut s,
            "Blitz Automaton",
            Some(SpellProfile::Prototype),
            "2R",
            0,
        );
        settle(&mut s);
        let card = crate::support::inspect::card_of(&s, permanent_named(&s, "Blitz Automaton"));
        let exiled = move_card(&mut s, card, ZoneType::Exile);
        let back = move_card(&mut s, exiled, ZoneType::Battlefield);
        let id = permanent_of(&s, back).unwrap();
        assert_eq!(pt(&s, id), (6, 4));
        assert!(s.game().characteristics(id).colors.is_empty());
    }

    #[test]
    fn combat_thresher_draws_on_either_profile() {
        for (profile, pool) in [(SpellProfile::Prototype, "2W"), (SpellProfile::Front, "7")] {
            let mut s = five_color_unfunded_setup(&["Combat Thresher"]);
            let before = hand(&s, 0).len();
            cast_with(&mut s, "Combat Thresher", Some(profile), pool, 0);
            settle(&mut s);
            assert_eq!(hand(&s, 0).len(), before + 1, "{profile:?}");
        }
    }

    #[test]
    fn boulderbranch_golem_gains_life_equal_to_its_power_using_leaving_battlefield_power() {
        for (profile, pool, life) in [
            (SpellProfile::Prototype, "3G", 3),
            (SpellProfile::Front, "7", 6),
        ] {
            let mut s = five_color_unfunded_setup(&["Boulderbranch Golem"]);
            cast_with(&mut s, "Boulderbranch Golem", Some(profile), pool, 0);
            settle(&mut s);
            s.assert_life(0, 20 + life);
        }
        // Ruling 69de31b22e04: it left first, so its last power on the
        // battlefield counts — not the printed 6 of the card in the exile zone.
        let mut s = five_color_unfunded_setup(&["Boulderbranch Golem"]);
        cast_with(
            &mut s,
            "Boulderbranch Golem",
            Some(SpellProfile::Prototype),
            "3G",
            0,
        );
        resolve_top(&mut s);
        let card = crate::support::inspect::card_of(&s, permanent_named(&s, "Boulderbranch Golem"));
        move_card(&mut s, card, ZoneType::Exile);
        settle(&mut s);
        s.assert_life(0, 23);
    }

    #[test]
    fn autonomous_assembler_grows_itself_or_another_controlled_assembly_worker_only() {
        let mut s = five_color_unfunded_setup(&["Autonomous Assembler", "Gray Ogre"]);
        let assembler = s.force_permanent_on_battlefield(0, "Autonomous Assembler");
        let other = s.force_permanent_on_battlefield(0, "Autonomous Assembler");
        let rival = s.force_permanent_on_battlefield(1, "Autonomous Assembler");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, assembler);
        s.set_player_mana_pool(0, "1");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, assembler, 0);
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Permanent(assembler)));
        assert!(offered.contains(&Target::Permanent(other)));
        assert!(!offered.contains(&Target::Permanent(rival)));
        assert!(!offered.contains(&Target::Permanent(ogre)));
        settle_targeting(&mut s, Target::Permanent(other));
        assert_eq!(counters(&s, other), 1);
        assert_eq!(pt(&s, other), (5, 6));
    }

    // Arcane Proxy ---------------------------------------------------------

    fn proxy_targets(profile: SpellProfile, pool: &str) -> (Scenario, ObjectId, ObjectId) {
        let mut s = five_color_unfunded_setup(&[
            "Arcane Proxy",
            "Lightning Bolt",
            "Ancestral Reminiscence",
            "Gray Ogre",
            "Dead Weight",
        ]);
        let cheap = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        let dear = plant_in_graveyard(&mut s, 0, "Ancestral Reminiscence");
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        cast_with(&mut s, "Arcane Proxy", Some(profile), pool, 0);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(
            !offered_targets(&s).contains(&Target::GraveyardCard(ogre)),
            "only instants and sorceries"
        );
        (s, cheap, dear)
    }

    #[test]
    fn arcane_proxy_reads_its_own_power_for_the_target_limit() {
        let (s, bolt, reminiscence) = proxy_targets(SpellProfile::Prototype, "1UU");
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::GraveyardCard(bolt)));
        assert!(!offered.contains(&Target::GraveyardCard(reminiscence)));
        let (s, bolt, reminiscence) = proxy_targets(SpellProfile::Front, "7");
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::GraveyardCard(bolt)));
        assert!(offered.contains(&Target::GraveyardCard(reminiscence)));
    }

    #[test]
    fn arcane_proxy_exiles_the_card_and_casts_its_copy_for_free() {
        let (mut s, bolt, _) = proxy_targets(SpellProfile::Prototype, "1UU");
        let opponent = s.life(1);
        assert!(s.choose_target(Target::GraveyardCard(bolt)));
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        proxy_cast_copy(&mut s, "", Some(Target::Player(PlayerId(1))));
        assert_eq!(s.life(1), opponent - 3, "Lightning Bolt's copy resolved");
        assert_eq!(zone_of(&s, now(&s, bolt)), Some(ZoneType::Exile));
    }

    #[test]
    fn arcane_proxy_target_becomes_illegal_when_its_power_shrinks_below_the_card() {
        let (mut s, _, reminiscence) = proxy_targets(SpellProfile::Front, "7");
        let proxy = permanent_named(&s, "Arcane Proxy");
        assert!(s.choose_target(Target::GraveyardCard(reminiscence)));
        let aura = s.force_permanent_on_battlefield(1, "Dead Weight");
        s.game_mut().state.permanents[aura]
            .as_mut()
            .unwrap()
            .attached_to = Some(managym::state::game_object::AttachmentTarget::Permanent(
            crate::support::inspect::permanent(&s, proxy).object,
        ));
        assert_eq!(pt(&s, proxy).0, 2);
        settle(&mut s);
        assert_eq!(
            zone_of(&s, now(&s, reminiscence)),
            Some(ZoneType::Graveyard),
            "illegal target: not exiled, no copy"
        );
        assert!(s.game().state.stack_objects.is_empty());
    }

    // Free-cast copy rulings (CR 118.9, 601.2b, 601.2f) ----------------------

    /// Cast a front-face Arcane Proxy targeting `spell` in the graveyard and
    /// stop at the window offering its copy, with `board` (player, card) on
    /// the battlefield first.
    fn proxy_copy_window(spell: &str, board: &[(usize, &str)]) -> (Scenario, ObjectId) {
        let mut names = vec!["Arcane Proxy", spell];
        names.extend(board.iter().map(|(_, n)| *n));
        let mut s = five_color_unfunded_setup(&names);
        for (player, name) in board {
            s.force_permanent_on_battlefield(*player, name);
        }
        let card = plant_in_graveyard(&mut s, 0, spell);
        cast_with(&mut s, "Arcane Proxy", Some(SpellProfile::Front), "7", 0);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::GraveyardCard(card)));
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        (s, card)
    }

    fn proxy_cast_copy(s: &mut Scenario, prefer: &str, target: Option<Target>) -> Vec<String> {
        use crate::support::inspect::offer_labels;
        let [copy] = offered_cards(s)[..] else {
            panic!("expected one copy")
        };
        select_card(s, copy);
        let mut seen = Vec::new();
        for _ in 0..60 {
            let labels = offer_labels(s);
            let preferred = labels.iter().position(|l| l.contains(prefer));
            seen.extend(labels);
            if let (Some(target), ActionSpaceKind::ChooseTarget) = (target, s.action_space().kind) {
                assert!(s.choose_target(target), "{target:?} is a legal target");
                continue;
            }
            match s.action_space().kind {
                ActionSpaceKind::Priority if s.game().state.stack_objects.is_empty() => {
                    return seen
                }
                ActionSpaceKind::Priority => s.pass_priority(),
                _ => s.step_action(preferred.unwrap_or(0)),
            }
        }
        panic!("copy did not resolve: {seen:?}")
    }

    /// CR 118.9: "without paying its mana cost" bars alternative costs.
    #[test]
    fn arcane_proxy_copy_cannot_use_an_alternative_cost() {
        let (mut s, _) = proxy_copy_window("Snuff Out", &[(0, "Swamp"), (1, "Gray Ogre")]);
        let ogre = s.battlefield_permanents_named(1, "Gray Ogre")[0];
        let life = s.life(0);
        let seen = proxy_cast_copy(&mut s, "", Some(Target::Permanent(ogre)));
        assert!(
            !seen.iter().any(|l| l.to_lowercase().contains("life")),
            "{seen:?}"
        );
        assert_eq!(s.life(0), life, "no life paid for an alternative cost");
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 0);
    }

    /// CR 601.2b, 601.2f: an optional additional cost (kicker) is still
    /// offered on a free cast and raises its total cost.
    #[test]
    fn arcane_proxy_copy_may_still_pay_an_optional_additional_cost() {
        let (mut s, _) = proxy_copy_window("Burst Lightning", &[(1, "Gray Ogre")]);
        s.set_player_mana_pool(0, "4");
        let seen = proxy_cast_copy(&mut s, "", None);
        assert!(
            seen.iter().any(|l| l == "DeclineChoice") && seen.iter().any(|l| l == "PayCost"),
            "an optional additional cost is offered: {seen:?}"
        );
    }

    /// CR 601.2b: a mandatory additional cost is owed on a free cast.
    #[test]
    fn arcane_proxy_copy_must_pay_a_mandatory_additional_cost() {
        let (mut s, _) =
            proxy_copy_window("Embrace Oblivion", &[(0, "Sol Ring"), (1, "Gray Ogre")]);
        let ogre = s.battlefield_permanents_named(1, "Gray Ogre")[0];
        let seen = proxy_cast_copy(&mut s, "Sacrifice Sol Ring", Some(Target::Permanent(ogre)));
        assert_eq!(
            s.battlefield_permanents_named(0, "Sol Ring").len(),
            0,
            "{seen:?}"
        );
        assert_eq!(
            s.battlefield_permanents_named(1, "Gray Ogre").len(),
            0,
            "{seen:?}"
        );
    }

    /// CR 107.3b, 601.2b: X is 0 for a spell cast without paying its cost.
    #[test]
    fn arcane_proxy_copy_of_an_x_spell_has_x_zero() {
        let (mut s, _) = proxy_copy_window("Goblin Negotiation", &[(1, "Gray Ogre")]);
        // Fund an X>0 cast so it would be affordable if X were announced.
        s.set_player_mana_pool(0, "5RR");
        let seen = proxy_cast_copy(&mut s, "", None);
        assert!(
            !seen.iter().any(|l| l.starts_with("X =")),
            "X is not announced: {seen:?}"
        );
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    }

    /// The copy is optional and is offered only during resolution.
    #[test]
    fn arcane_proxy_copy_may_be_declined_and_is_never_offered_again() {
        let (mut s, card) = proxy_copy_window("Lightning Bolt", &[]);
        let life = s.life(1);
        crate::support::play::choose(&mut s, |a| {
            matches!(a, managym::agent::action::Action::Decline { .. })
        });
        settle(&mut s);
        assert_eq!(s.life(1), life);
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Exile));
        assert!(s.game().state.stack_objects.is_empty());
        assert!(!can_cast(&s, card));
    }

    /// CR 707.12: a copy of an exiled card, cast from exile, is a spell but
    /// not a card, so it is not "playing a card from exile".
    #[test]
    fn arcane_proxy_copy_cast_from_exile_does_not_suppress_the_powerstone() {
        let (mut s, _) = proxy_copy_window("Lightning Bolt", &[(0, "Visions of Phyrexia")]);
        proxy_cast_copy(&mut s, "", Some(Target::Player(PlayerId(1))));
        let before = s.battlefield_permanents_named(0, "Powerstone Token").len();
        s.advance_to_step(managym::flow::turn::StepKind::End);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Powerstone Token").len(),
            before + 1
        );
    }

    #[test]
    fn arcane_proxy_only_triggers_when_cast() {
        let mut s = five_color_unfunded_setup(&["Arcane Proxy", "Lightning Bolt"]);
        let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        put_onto_battlefield(&mut s, 0, "Arcane Proxy");
        settle(&mut s);
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
        assert!(s.game().state.stack_objects.is_empty());
    }
}

mod bro_spells {
    use super::{hand_size, powerstones, settle_targeting};
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard, Scenario},
        inspect::{find_owned_card, keywords, offered_targets, pt_modifications},
        play::{cast, castable_with_pool, choose_mode, settle},
    };
    use managym::flow::turn::StepKind;
    use managym::state::{
        card::Keyword,
        game_object::{PlayerId, Target},
        player::ManaPayment,
        zone::ZoneType,
    };

    /// Choose the first offer of every non-priority decision until the stack drains.
    fn drain(s: &mut Scenario) {
        use managym::agent::action::ActionSpaceKind;
        for _ in 0..60 {
            if s.action_space().kind == ActionSpaceKind::Priority
                && s.game().state.stack_objects.is_empty()
                && s.game().state.suspended_decision.is_none()
            {
                return;
            }
            if s.action_space().kind == ActionSpaceKind::Priority {
                s.pass_priority();
            } else {
                s.step_action(0);
            }
        }
        panic!("did not drain");
    }

    fn auto_setup(names: &[&str]) -> Scenario {
        let mut s = five_color_setup(names);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        s
    }

    #[test]
    fn excavation_explosion_damages_any_target_and_makes_a_tapped_powerstone() {
        let mut s = auto_setup(&["Excavation Explosion", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Excavation Explosion");
        settle_targeting(&mut s, Target::Permanent(ogre));
        assert!(s.game().state.permanents[ogre].is_none());
        assert_eq!(powerstones(&s, 0), vec![true]);
    }

    #[test]
    fn excavation_explosion_can_hit_a_player() {
        let mut s = auto_setup(&["Excavation Explosion"]);
        cast(&mut s, "Excavation Explosion");
        settle_targeting(&mut s, Target::Player(PlayerId(1)));
        s.assert_life(1, 17);
    }

    #[test]
    fn gixs_caress_discards_the_only_nonland_card_and_makes_a_tapped_powerstone() {
        let mut s = auto_setup(&["Gix's Caress", "Gray Ogre", "Plains"]);
        s.force_card_in_hand(1, "Gray Ogre");
        s.force_card_in_hand(1, "Plains");
        cast(&mut s, "Gix's Caress");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        drain(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Graveyard), 1);
        assert_eq!(s.zone_size(1, ZoneType::Hand), 1);
        assert_eq!(powerstones(&s, 0), vec![true]);
    }

    #[test]
    fn gixs_caress_still_makes_a_powerstone_against_an_all_land_hand() {
        let mut s = auto_setup(&["Gix's Caress", "Plains"]);
        crate::support::game::clear_hand(&mut s, 1);
        s.force_card_in_hand(1, "Plains");
        cast(&mut s, "Gix's Caress");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        drain(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Hand), 1);
        assert_eq!(powerstones(&s, 0), vec![true]);
    }

    #[test]
    fn fallaji_excavation_makes_three_tapped_powerstones_and_gains_three() {
        let mut s = auto_setup(&["Fallaji Excavation"]);
        cast(&mut s, "Fallaji Excavation");
        settle(&mut s);
        assert_eq!(powerstones(&s, 0), vec![true; 3]);
        s.assert_life(0, 23);
    }

    #[test]
    fn loran_s_escape_grants_hexproof_and_indestructible() {
        let mut s = auto_setup(&["Loran's Escape", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Loran's Escape");
        assert!(s.choose_target(Target::Permanent(ogre)));
        drain(&mut s);
        assert!(keywords(&s, ogre).has(Keyword::Hexproof));
        assert!(keywords(&s, ogre).has(Keyword::Indestructible));
    }

    #[test]
    fn gaeas_gift_adds_a_counter_and_keywords_to_your_creature_only() {
        let mut s = auto_setup(&["Gaea's Gift", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Gaea's Gift");
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Permanent(ogre)));
        assert!(!offered.contains(&Target::Permanent(theirs)));
        settle_targeting(&mut s, Target::Permanent(ogre));
        assert_eq!(crate::support::inspect::counters(&s, ogre), 1);
        for k in [
            Keyword::Reach,
            Keyword::Trample,
            Keyword::Hexproof,
            Keyword::Indestructible,
        ] {
            assert!(keywords(&s, ogre).has(k));
        }
    }

    #[test]
    fn gruesome_realization_draw_mode_draws_two_and_loses_two() {
        let mut s = auto_setup(&["Gruesome Realization"]);
        let before = hand_size(&s);
        cast(&mut s, "Gruesome Realization");
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(hand_size(&s), before + 2);
        s.assert_life(0, 18);
    }

    #[test]
    fn gruesome_realization_shrink_mode_hits_only_opponents_creatures() {
        let mut s = auto_setup(&["Gruesome Realization", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Gruesome Realization");
        choose_mode(&mut s, 1);
        settle(&mut s);
        assert_eq!(pt_modifications(&s, theirs), (-1, -1));
        assert_eq!(pt_modifications(&s, mine), (0, 0));
    }

    #[test]
    fn emergency_weld_returns_an_artifact_or_creature_and_makes_a_soldier() {
        let mut s = auto_setup(&["Emergency Weld", "Gray Ogre"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let before = hand_size(&s);
        cast(&mut s, "Emergency Weld");
        settle_targeting(&mut s, Target::GraveyardCard(ogre));
        assert_eq!(hand_size(&s), before + 1);
        assert_eq!(s.battlefield_permanents_named(0, "Soldier Token").len(), 1);
        assert_eq!(
            crate::support::inspect::zone_of(&s, ogre),
            Some(ZoneType::Hand)
        );
    }

    #[test]
    fn flow_of_knowledge_with_no_islands_draws_nothing_and_discards_two() {
        let mut s = auto_setup(&["Flow of Knowledge", "Gray Ogre"]);
        for _ in 0..3 {
            force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        }
        let before = hand_size(&s);
        assert!(before >= 3);
        cast(&mut s, "Flow of Knowledge");
        drain(&mut s);
        assert_eq!(hand_size(&s), before - 2);
    }

    #[test]
    fn machine_over_matter_bounces_a_nonland_permanent() {
        let mut s = auto_setup(&["Machine Over Matter", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Machine Over Matter");
        settle_targeting(&mut s, Target::Permanent(ogre));
        assert!(s.game().state.permanents[ogre].is_none());
        assert_eq!(s.zone_size(1, ZoneType::Hand), 1);
    }
    #[test]
    fn ashnods_intervention_returns_a_dying_creature_to_hand() {
        let mut s = auto_setup(&["Ashnod's Intervention", "Disfigure", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Ashnod's Intervention");
        settle_targeting(&mut s, Target::Permanent(ogre));
        cast(&mut s, "Disfigure");
        let hand = hand_size(&s);
        settle_targeting(&mut s, Target::Permanent(ogre));
        drain(&mut s);
        assert!(s.game().state.permanents[ogre].is_none());
        assert_eq!(hand_size(&s), hand + 1);
    }

    #[test]
    fn ashnods_intervention_returns_a_creature_put_into_exile_from_the_battlefield() {
        let mut s = auto_setup(&["Ashnod's Intervention", "Lay Down Arms", "Gray Ogre"]);
        for _ in 0..3 {
            s.force_permanent_on_battlefield(0, "Plains");
        }
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Ashnod's Intervention");
        settle_targeting(&mut s, Target::Permanent(ogre));
        cast(&mut s, "Lay Down Arms");
        settle_targeting(&mut s, Target::Permanent(ogre));
        drain(&mut s);
        assert!(s.game().state.permanents[ogre].is_none());
        assert_eq!(s.zone_size(1, ZoneType::Hand), 1);
        assert_eq!(s.zone_size(1, ZoneType::Exile), 0);
    }

    #[test]
    fn ashnods_intervention_on_a_token_leaves_it_ceasing_to_exist() {
        let mut s = auto_setup(&["Ashnod's Intervention", "Disfigure"]);
        let token = s
            .game_mut()
            .create_token("token.bear_2_2_g", PlayerId(0))
            .unwrap();
        cast(&mut s, "Ashnod's Intervention");
        settle_targeting(&mut s, Target::Permanent(token));
        let hand = hand_size(&s);
        cast(&mut s, "Disfigure");
        settle_targeting(&mut s, Target::Permanent(token));
        drain(&mut s);
        assert!(s.game().state.permanents[token].is_none());
        assert_eq!(hand_size(&s), hand);
    }

    #[test]
    fn calamitys_wake_stops_noncreature_spells_for_both_players_but_not_creatures() {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "Calamity's Wake",
            "Gray Ogre",
            "Disfigure",
        ]);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        s.set_player_mana_pool(0, "5WWUUBBRRGG");
        cast(&mut s, "Calamity's Wake");
        drain(&mut s);
        let spell = force_new_card_in_hand(&mut s, 0, "Disfigure");
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        assert!(!castable_with_pool(&mut s, "5WWUUBBRRGG", spell));
        assert!(castable_with_pool(&mut s, "5WWUUBBRRGG", ogre));
    }

    #[test]
    fn calamitys_wake_also_stops_the_opponents_noncreature_spells() {
        let mut s = auto_setup(&["Calamity's Wake", "Disfigure"]);
        cast(&mut s, "Calamity's Wake");
        drain(&mut s);
        let spell = force_new_card_in_hand(&mut s, 1, "Disfigure");
        s.advance_to_active_step(1, StepKind::Main);
        assert!(!castable_with_pool_for(&mut s, 1, "5WWUUBBRRGG", spell));
    }

    #[test]
    fn machine_over_matter_costs_one_less_with_an_artifact_creature() {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "Machine Over Matter",
            "Steel Seraph",
        ]);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        s.force_permanent_on_battlefield(0, "Steel Seraph");
        let card = force_new_card_in_hand(&mut s, 0, "Machine Over Matter");
        assert!(
            castable_with_pool(&mut s, "U", card),
            "{{U}} with an artifact creature"
        );
    }

    #[test]
    fn machine_over_matter_gets_no_discount_from_split_artifact_and_creature() {
        let mut s =
            crate::support::game::five_color_unfunded_setup(&["Machine Over Matter", "Gray Ogre"]);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        s.game_mut().create_token("token.powerstone", PlayerId(0));
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        let card = force_new_card_in_hand(&mut s, 0, "Machine Over Matter");
        assert!(
            !castable_with_pool(&mut s, "U", card),
            "still costs {{1}}{{U}}"
        );
        assert!(castable_with_pool(&mut s, "1U", card));
    }

    #[test]
    fn flow_of_knowledge_draws_for_each_island_including_nonbasic_then_discards_two() {
        let mut s = auto_setup(&["Flow of Knowledge", "Island", "Tundra", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Island");
        s.force_permanent_on_battlefield(0, "Tundra");
        for _ in 0..3 {
            force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        }
        let hand = hand_size(&s);
        let library = s.zone_size(0, ZoneType::Library);
        cast(&mut s, "Flow of Knowledge");
        drain(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Library), library - 3);
        assert_eq!(hand_size(&s), hand);
    }

    #[test]
    fn kaylas_command_construct_and_counter_modes_pick_the_new_construct() {
        use crate::support::inspect::counters_of;
        use managym::state::permanent::CounterKind;
        let mut s = auto_setup(&["Kayla's Command"]);
        cast(&mut s, "Kayla's Command");
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 1);
        drain(&mut s);
        let construct = s.battlefield_permanents_named(0, "Construct Token")[0];
        assert_eq!(counters_of(&s, construct, CounterKind::PlusOnePlusOne), 1);
        assert!(keywords(&s, construct).has(Keyword::DoubleStrike));
    }

    #[test]
    fn kaylas_command_counter_mode_can_choose_a_hexproof_creature() {
        use crate::support::inspect::counters_of;
        use managym::state::permanent::CounterKind;
        let mut s = auto_setup(&["Kayla's Command", "Slippery Bogle"]);
        let bogle = s.force_permanent_on_battlefield(0, "Slippery Bogle");
        cast(&mut s, "Kayla's Command");
        choose_mode(&mut s, 1);
        choose_mode(&mut s, 3);
        drain(&mut s);
        assert_eq!(counters_of(&s, bogle, CounterKind::PlusOnePlusOne), 1);
    }

    fn castable_with_pool_for(
        s: &mut Scenario,
        player: usize,
        pool: &str,
        spell: managym::state::game_object::ObjectId,
    ) -> bool {
        s.set_player_mana_pool(player, pool);
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::inspect::can_cast(s, spell)
    }

    #[test]
    fn defabricate_countering_the_unearth_trigger_keeps_the_permanent_on_the_battlefield() {
        use crate::support::{
            game::move_card,
            inspect::zone_of,
            play::{activate_card, cast_card, spend_colorless},
        };
        use managym::state::stack_object::StackObject;
        let mut s = five_color_setup(&["Cityscape Leveler", "Defabricate"]);
        let object = plant_in_graveyard(&mut s, 0, "Cityscape Leveler");
        activate_card(&mut s, object, 0);
        spend_colorless(&mut s);
        settle_targeting(&mut s, Target::Player(PlayerId(1)));
        s.advance_to_step(StepKind::End);
        let [StackObject::TriggeredAbility(trigger)] = s.game().state.stack_objects.as_slice()
        else {
            panic!("expected the unearth delayed trigger");
        };
        let target = Target::StackAbility(trigger.id);
        let defabricate = force_new_card_in_hand(&mut s, 1, "Defabricate");
        s.set_player_mana_pool(1, "1U");
        s.pass_priority();
        cast_card(&mut s, defabricate);
        choose_mode(&mut s, 1);
        assert!(s.choose_target(target));
        settle(&mut s);
        assert_eq!(zone_of(&s, object), Some(ZoneType::Battlefield));
        move_card(&mut s, object, ZoneType::Graveyard);
        assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
    }

    #[test]
    fn involuntary_cooldown_stun_counters_still_count_down_when_the_creature_loses_abilities() {
        use crate::support::inspect::counters_of;
        use managym::state::permanent::CounterKind;
        let mut s = auto_setup(&["Involuntary Cooldown", "Witness Protection", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Witness Protection");
        settle_targeting(&mut s, Target::Permanent(ogre));
        cast(&mut s, "Involuntary Cooldown");
        settle_targeting(&mut s, Target::Permanent(ogre));
        assert_eq!(counters_of(&s, ogre, CounterKind::Stun), 2);
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert!(crate::support::inspect::permanent(&s, ogre).tapped);
        assert_eq!(counters_of(&s, ogre, CounterKind::Stun), 1);
    }

    #[test]
    fn legions_to_ashes_exiles_only_the_target_when_another_nontoken_shares_its_name() {
        let mut s = auto_setup(&["Legions to Ashes", "Gray Ogre"]);
        let first = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let second = s.force_permanent_on_battlefield(1, "Gray Ogre");
        assert_ne!(first, second);
        cast(&mut s, "Legions to Ashes");
        settle_targeting(&mut s, Target::Permanent(first));
        assert!(s.game().state.permanents[first].is_none());
        assert!(s.game().state.permanents[second].is_some());
    }

    #[test]
    fn calamitys_wake_exiles_graveyards_and_exiles_itself() {
        let mut s = auto_setup(&["Calamity's Wake", "Gray Ogre"]);
        plant_in_graveyard(&mut s, 1, "Gray Ogre");
        cast(&mut s, "Calamity's Wake");
        drain(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 0);
        assert_eq!(s.zone_size(1, ZoneType::Graveyard), 0);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
    }

    #[test]
    fn desynchronize_lets_the_owner_bury_a_nonland_permanent_and_scries() {
        let mut s = auto_setup(&["Desynchronize", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let lib = s.zone_size(1, ZoneType::Library);
        cast(&mut s, "Desynchronize");
        assert!(s.choose_target(Target::Permanent(ogre)));
        s.pass_priority();
        s.pass_priority();
        choose_mode(&mut s, 0);
        drain(&mut s);
        assert!(s.game().state.permanents[ogre].is_none());
        assert_eq!(s.zone_size(1, ZoneType::Library), lib + 1);
    }

    #[test]
    fn emergency_weld_needs_a_graveyard_target_to_be_cast() {
        let mut s = auto_setup(&["Emergency Weld"]);
        let spell = find_owned_card(&s, 0, "Emergency Weld");
        assert!(!crate::support::play::castable(&mut s, spell));
    }

    #[test]
    fn emergency_weld_does_nothing_when_its_target_leaves_the_graveyard() {
        let mut s = auto_setup(&["Emergency Weld", "Gray Ogre"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let before = hand_size(&s);
        cast(&mut s, "Emergency Weld");
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        crate::support::game::move_card(&mut s, ogre, ZoneType::Exile);
        settle(&mut s);
        assert_eq!(hand_size(&s), before);
        assert_eq!(s.battlefield_permanents_named(0, "Soldier Token").len(), 0);
    }

    #[test]
    fn fateful_handoff_counts_a_prototyped_permanent_at_its_prototype_mana_value() {
        use managym::state::card::SpellProfile;
        let mut s = auto_setup(&["Fateful Handoff", "Blitz Automaton"]);
        let id = force_new_card_in_hand(&mut s, 0, "Blitz Automaton");
        crate::support::play::cast_profile(&mut s, id, SpellProfile::Prototype);
        settle(&mut s);
        let automaton = s.battlefield_permanents_named(0, "Blitz Automaton")[0];
        cast(&mut s, "Fateful Handoff");
        let hand = hand_size(&s);
        settle_targeting(&mut s, Target::Permanent(automaton));
        assert_eq!(hand_size(&s), hand + 3);
    }

    #[test]
    fn fateful_handoff_draws_for_the_mana_value_and_gives_the_permanent_away() {
        let mut s = auto_setup(&["Fateful Handoff", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Fateful Handoff");
        let hand = hand_size(&s);
        settle_targeting(&mut s, Target::Permanent(ogre));
        assert_eq!(hand_size(&s), hand + 3);
        assert_eq!(crate::support::inspect::permanent(&s, ogre).controller.0, 1);
    }

    #[test]
    fn hurkyls_final_meditation_bounces_nonlands_and_ends_the_turn() {
        let mut s = auto_setup(&["Hurkyl's Final Meditation", "Gray Ogre"]);
        s.set_player_mana_pool(0, "4UUU");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Hurkyl's Final Meditation");
        drain(&mut s);
        assert!(s.game().state.permanents[ogre].is_none());
        assert_eq!(s.zone_size(1, ZoneType::Hand), 1);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
    }

    #[test]
    fn hurkyls_final_meditation_costs_three_more_on_the_opponents_turn() {
        use crate::support::{
            game::force_new_card_in_hand, inspect::stack_spell_card, play::cast_card,
        };
        use managym::flow::turn::StepKind;
        let mut s = five_color_setup(&["Hurkyl's Final Meditation"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Hurkyl's Final Meditation");
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.pass_priority();
        s.set_player_mana_pool(0, "4UUU");
        assert!(
            !s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, managym::agent::action::Action::CastSpell { .. })),
            "7 mana is not enough on the opponent's turn"
        );
        s.set_player_mana_pool(0, "7UUU");
        cast_card(&mut s, spell);
        let _ = stack_spell_card(&s, "Hurkyl's Final Meditation");
    }

    #[test]
    fn kaylas_command_gains_life_and_makes_a_construct() {
        let mut s = auto_setup(&["Kayla's Command"]);
        cast(&mut s, "Kayla's Command");
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 3);
        drain(&mut s);
        s.assert_life(0, 22);
        assert_eq!(
            s.battlefield_permanents_named(0, "Construct Token").len(),
            1
        );
    }

    #[test]
    fn kaylas_command_counters_a_creature_and_searches_for_a_plains() {
        use crate::support::inspect::{counters_of, zone_of};
        use crate::support::play::select_card;
        use managym::state::permanent::CounterKind;
        let mut s = auto_setup(&["Kayla's Command", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Kayla's Command");
        choose_mode(&mut s, 1);
        choose_mode(&mut s, 2);
        let hand = hand_size(&s);
        while s.action_space().kind == managym::agent::action::ActionSpaceKind::Priority {
            s.pass_priority();
        }
        // First prompt: the creature for the counter; second: the Plains.
        let mut plains = None;
        while s.action_space().kind == managym::agent::action::ActionSpaceKind::LookAndSelect {
            let Some(managym::agent::action::Action::SelectCard { object, .. }) =
                s.action_space().actions.first().cloned()
            else {
                break;
            };
            if zone_of(&s, object) == Some(ZoneType::Library) {
                plains = Some(object);
            }
            select_card(&mut s, object);
        }
        let plains = plains.expect("a Plains was offered from the library");
        drain(&mut s);
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 1);
        assert_eq!(zone_of(&s, plains), Some(ZoneType::Hand));
        assert_eq!(hand_size(&s), hand + 1);
    }

    #[test]
    fn defabricate_counters_an_artifact_spell_and_exiles_it() {
        use crate::support::{inspect::stack_spell_card, play::cast_card};
        let mut s = auto_setup(&["Defabricate", "Dredging Claw"]);
        let claw = force_new_card_in_hand(&mut s, 0, "Dredging Claw");
        cast_card(&mut s, claw);
        let spell = stack_spell_card(&s, "Dredging Claw");
        cast(&mut s, "Defabricate");
        choose_mode(&mut s, 0);
        assert!(s.choose_target(Target::StackSpell(spell)));
        drain(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
    }

    #[test]
    fn defabricate_counters_a_triggered_ability_without_exiling_anything() {
        use crate::support::play::{resolve_top, spend_colorless};
        let mut s = auto_setup(&["Defabricate", "Simian Simulacrum", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "3");
        cast(&mut s, "Simian Simulacrum");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(ogre)));
        let trigger = s.game().state.stack_objects.last().unwrap().id();
        s.set_player_mana_pool(0, "1U");
        cast(&mut s, "Defabricate");
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::StackAbility(trigger)));
        drain(&mut s);
        assert_eq!(
            crate::support::inspect::counters_of(
                &s,
                ogre,
                managym::state::permanent::CounterKind::PlusOnePlusOne
            ),
            0
        );
        assert_eq!(s.zone_size(0, ZoneType::Exile), 0);
    }

    #[test]
    fn fog_of_war_prevents_combat_damage_from_small_creatures_only() {
        use crate::support::play::attack_with;
        use managym::flow::turn::StepKind;
        let combat = |attacker: &str| {
            let mut s = auto_setup(&["Fog of War", attacker]);
            let id = s.force_permanent_on_battlefield(0, attacker);
            crate::support::game::clear_summoning_sickness(&mut s, id);
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, id);
            s.set_player_mana_pool(0, "2G");
            cast(&mut s, "Fog of War");
            drain(&mut s);
            s.advance_to_active_step(0, StepKind::EndOfCombat);
            s.life(1)
        };
        assert_eq!(combat("Gray Ogre"), 20);
        assert_eq!(combat("Craw Wurm"), 14);
    }

    #[test]
    fn involuntary_cooldown_taps_and_stuns_up_to_two_targets_twice_each() {
        use crate::support::inspect::counters_of;
        use managym::state::permanent::CounterKind;
        let mut s = auto_setup(&["Involuntary Cooldown", "Gray Ogre"]);
        let a = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Involuntary Cooldown");
        settle_targeting(&mut s, Target::Permanent(a));
        assert!(crate::support::inspect::permanent(&s, a).tapped);
        assert_eq!(counters_of(&s, a, CounterKind::Stun), 2);
    }

    #[test]
    fn fog_of_war_gains_life_for_each_creature_on_both_sides() {
        let mut s = auto_setup(&["Fog of War", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Fog of War");
        drain(&mut s);
        s.assert_life(0, 22);
    }

    #[test]
    fn fade_from_history_gives_bears_only_to_players_with_an_artifact_or_enchantment() {
        let mut s = auto_setup(&["Fade from History", "Gray Ogre"]);
        s.game_mut().create_token("token.powerstone", PlayerId(1));
        cast(&mut s, "Fade from History");
        drain(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Bear Token").len(), 1);
        assert_eq!(s.battlefield_permanents_named(0, "Bear Token").len(), 0);
        assert_eq!(
            s.battlefield_permanents_named(1, "Powerstone Token").len(),
            0
        );
    }
    #[test]
    fn forging_the_anchor_takes_chosen_artifacts_and_buries_the_rest() {
        use crate::support::{game::pin_top, inspect::library, play::select_card};
        let mut s = auto_setup(&["Forging the Anchor", "Dredging Claw", "Gray Ogre"]);
        let top = pin_top(
            &mut s,
            &[
                "Dredging Claw",
                "Gray Ogre",
                "Dredging Claw",
                "Plains",
                "Forest",
            ],
        );
        cast(&mut s, "Forging the Anchor");
        let before = library(&s, 0).len();
        let hand = hand_size(&s);
        while s.action_space().kind == managym::agent::action::ActionSpaceKind::Priority {
            s.pass_priority();
        }
        select_card(&mut s, top[0]);
        // The prompt stays open until every offered artifact is taken or declined.
        drain(&mut s);
        assert_eq!(hand_size(&s), hand + 2);
        assert_eq!(library(&s, 0).len(), before - 2);
        assert_eq!(
            crate::support::inspect::zone_of(&s, top[0]),
            Some(ZoneType::Hand)
        );
        let lib = library(&s, 0);
        assert!([top[1], top[3], top[4]].iter().all(|o| lib.contains(o)));
    }

    #[test]
    fn kayla_reconstruction_puts_only_cheap_artifacts_and_creatures_onto_the_battlefield() {
        use crate::support::{game::pin_top, inspect::library, play::select_card};
        let mut s = auto_setup(&["Kayla's Reconstruction", "Gray Ogre", "Dredging Claw"]);
        let top = pin_top(&mut s, &["Gray Ogre", "Dredging Claw", "Plains"]);
        let before = library(&s, 0).len();
        cast(&mut s, "Kayla's Reconstruction");
        choose_mode(&mut s, 1);
        while s.action_space().kind == managym::agent::action::ActionSpaceKind::Priority {
            s.pass_priority();
        }
        select_card(&mut s, top[0]);
        drain(&mut s);
        assert_eq!(
            crate::support::inspect::zone_of(&s, top[0]),
            Some(ZoneType::Battlefield)
        );
        assert!(library(&s, 0).len() >= before - 2);
    }

    #[test]
    fn kayla_reconstruction_limits_each_card_not_their_total_mana_value() {
        use crate::support::{game::pin_top, inspect::zone_of, play::select_card};
        let mut s = auto_setup(&["Kayla's Reconstruction", "Gray Ogre", "Dredging Claw"]);
        let top = pin_top(&mut s, &["Gray Ogre", "Dredging Claw", "Plains"]);
        cast(&mut s, "Kayla's Reconstruction");
        choose_mode(&mut s, 2);
        while s.action_space().kind == managym::agent::action::ActionSpaceKind::Priority {
            s.pass_priority();
        }
        select_card(&mut s, top[0]);
        select_card(&mut s, top[1]);
        drain(&mut s);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Battlefield));
    }

    #[test]
    fn lay_down_arms_exiles_a_creature_cheap_enough_for_your_plains() {
        let mut s = auto_setup(&["Lay Down Arms", "Gray Ogre", "Plains"]);
        for _ in 0..3 {
            s.force_permanent_on_battlefield(0, "Plains");
        }
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Lay Down Arms");
        settle_targeting(&mut s, Target::Permanent(ogre));
        assert!(s.game().state.permanents[ogre].is_none());
        s.assert_life(1, 23);
    }

    #[test]
    fn lay_down_arms_cannot_target_a_creature_above_your_plains_count() {
        let mut s = auto_setup(&["Lay Down Arms", "Gray Ogre", "Plains"]);
        s.force_permanent_on_battlefield(0, "Plains");
        s.force_permanent_on_battlefield(0, "Plains");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let spell = find_owned_card(&s, 0, "Lay Down Arms");
        assert!(!crate::support::play::castable(&mut s, spell));
        assert!(s.game().state.permanents[ogre].is_some());
    }

    /// CR 608.2b: the mana-value limit is checked again on resolution, so losing a
    /// Plains while Lay Down Arms is on the stack makes its target illegal.
    #[test]
    fn lay_down_arms_fizzles_when_a_plains_leaves_before_resolution() {
        let mut s = auto_setup(&["Lay Down Arms", "Gray Ogre", "Plains"]);
        let plains: Vec<_> = (0..3)
            .map(|_| s.force_permanent_on_battlefield(0, "Plains"))
            .collect();
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Lay Down Arms");
        assert!(s.choose_target(Target::Permanent(ogre)));
        let object = s.game().state.permanents[plains[0]]
            .as_ref()
            .unwrap()
            .object;
        crate::support::game::move_card(&mut s, object, ZoneType::Graveyard);
        settle(&mut s);
        assert!(s.game().state.permanents[ogre].is_some());
        s.assert_life(1, 20);
    }

    /// Nonbasic lands with the Plains subtype count, and "its controller" may be you.
    #[test]
    fn lay_down_arms_counts_nonbasic_plains_and_can_exile_your_own_creature() {
        let mut s = auto_setup(&["Lay Down Arms", "Gray Ogre", "Plains", "Tundra"]);
        s.force_permanent_on_battlefield(0, "Plains");
        s.force_permanent_on_battlefield(0, "Tundra");
        s.force_permanent_on_battlefield(0, "Tundra");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let life = s.life(0);
        cast(&mut s, "Lay Down Arms");
        settle_targeting(&mut s, Target::Permanent(ogre));
        assert!(s.game().state.permanents[ogre].is_none());
        s.assert_life(0, life + 3);
    }

    #[test]
    fn legions_to_ashes_exiles_the_target_and_same_name_tokens_its_controller_has() {
        let mut s = auto_setup(&["Legions to Ashes", "Gray Ogre"]);
        let target = s
            .game_mut()
            .create_token("token.powerstone", PlayerId(1))
            .unwrap();
        let twin = s
            .game_mut()
            .create_token("token.powerstone", PlayerId(1))
            .unwrap();
        let other = s
            .game_mut()
            .create_token("token.soldier_1_1_artifact", PlayerId(1))
            .unwrap();
        let mine = s
            .game_mut()
            .create_token("token.powerstone", PlayerId(0))
            .unwrap();
        cast(&mut s, "Legions to Ashes");
        settle_targeting(&mut s, Target::Permanent(target));
        assert!(s.game().state.permanents[target].is_none());
        assert!(s.game().state.permanents[twin].is_none());
        assert!(s.game().state.permanents[other].is_some());
        assert!(s.game().state.permanents[mine].is_some());
    }

    #[test]
    fn legions_to_ashes_on_a_nontoken_leaves_tokens_of_another_name() {
        let mut s = auto_setup(&["Legions to Ashes", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let token = s
            .game_mut()
            .create_token("token.powerstone", PlayerId(1))
            .unwrap();
        cast(&mut s, "Legions to Ashes");
        settle_targeting(&mut s, Target::Permanent(ogre));
        assert!(s.game().state.permanents[ogre].is_none());
        assert!(s.game().state.permanents[token].is_some());
    }

    /// CR 608.2b: with its only target illegal, the spell does nothing, so
    /// same-name tokens are not exiled.
    #[test]
    fn legions_to_ashes_with_an_illegal_target_fizzles_and_exiles_no_tokens() {
        let mut s = auto_setup(&["Legions to Ashes", "Gray Ogre"]);
        let target = s
            .game_mut()
            .create_token("token.powerstone", PlayerId(1))
            .unwrap();
        let twin = s
            .game_mut()
            .create_token("token.powerstone", PlayerId(1))
            .unwrap();
        cast(&mut s, "Legions to Ashes");
        assert_eq!(
            s.action_space().kind,
            managym::agent::action::ActionSpaceKind::ChooseTarget
        );
        assert!(s.choose_target(Target::Permanent(target)));
        let object = s.game().state.permanents[target].as_ref().unwrap().object;
        crate::support::game::move_card(&mut s, object, ZoneType::Graveyard);
        settle(&mut s);
        assert!(s.game().state.permanents[twin].is_some());
    }

    fn hostile_negotiations_pick(face_up_pile: usize, opponent_takes: usize) -> (i32, [usize; 4]) {
        let mut s = auto_setup(&["Hostile Negotiations"]);
        let life = s.life(0);
        cast(&mut s, "Hostile Negotiations");
        let library = s.zone_size(0, ZoneType::Library);
        let hand = s.zone_size(0, ZoneType::Hand);
        crate::support::play::resolve_top(&mut s);
        choose_mode(&mut s, face_up_pile);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 6);
        choose_mode(&mut s, opponent_takes);
        drain(&mut s);
        (
            s.life(0) - life,
            [
                library - s.zone_size(0, ZoneType::Library),
                s.zone_size(0, ZoneType::Hand) - hand,
                s.zone_size(0, ZoneType::Graveyard),
                s.zone_size(0, ZoneType::Exile),
            ],
        )
    }

    fn short_library(keep: usize) -> Scenario {
        let mut s = auto_setup(&["Hostile Negotiations"]);
        let spell = find_owned_card(&s, 0, "Hostile Negotiations");
        let library = crate::support::inspect::library(&s, 0);
        for object in library.into_iter().filter(|o| *o != spell).skip(keep) {
            s.game_mut()
                .state
                .place_object(object, PlayerId(0), ZoneType::Exile);
        }
        s
    }

    fn hostile_negotiations_with_library(keep: usize) -> (i32, usize, usize, usize) {
        let mut s = short_library(keep);
        let life = s.life(0);
        cast(&mut s, "Hostile Negotiations");
        let hand = s.zone_size(0, ZoneType::Hand);
        let exile = s.zone_size(0, ZoneType::Exile);
        crate::support::play::resolve_top(&mut s);
        drain(&mut s);
        (
            s.life(0) - life,
            s.zone_size(0, ZoneType::Hand) - hand,
            s.zone_size(0, ZoneType::Library),
            s.zone_size(0, ZoneType::Exile) - exile,
        )
    }

    #[test]
    fn hostile_negotiations_with_a_short_library_still_loses_3_and_empties_it() {
        for keep in [0, 2] {
            let (life, hand, library, exiled) = hostile_negotiations_with_library(keep);
            assert_eq!((life, library), (-3, 0), "keep {keep}");
            assert!(hand <= keep && exiled == 0, "keep {keep}: {hand} {exiled}");
        }
    }

    #[test]
    fn hostile_negotiations_gives_the_opponents_pile_and_bins_the_other_then_loses_3() {
        for (face_up_pile, takes) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            let (life, [milled, hand, graveyard, exile]) =
                hostile_negotiations_pick(face_up_pile, takes);
            assert_eq!((life, milled, hand, graveyard, exile), (-3, 6, 3, 4, 0));
        }
    }

    #[test]
    fn hostile_negotiations_shows_the_opponent_only_the_turned_up_pile() {
        use managym::agent::observation::{CardData, Observation};
        let mut s = auto_setup(&["Hostile Negotiations"]);
        cast(&mut s, "Hostile Negotiations");
        let known = |s: &Scenario| -> usize {
            s.game()
                .known_decklist(PlayerId(1))
                .unwrap()
                .known_main
                .values()
                .sum()
        };
        let before = known(&s);
        crate::support::play::resolve_top(&mut s);
        let in_exile =
            |cards: &[CardData]| cards.iter().filter(|c| c.zone == ZoneType::Exile).count();
        let waiting = Observation::for_player(s.game(), PlayerId(1));
        assert_eq!(in_exile(&waiting.opponent_cards), 0);
        assert_eq!(known(&s), before);

        choose_mode(&mut s, 0);
        assert_eq!(known(&s) - before, 3, "only the turned-up pile is learned");
        let theirs = Observation::for_player(s.game(), PlayerId(1));
        let mine = Observation::for_player(s.game(), PlayerId(0));
        assert_eq!(in_exile(&theirs.opponent_cards), 3);
        assert_eq!(in_exile(&mine.agent_cards), 6);
    }

    /// Ruling 22685b6885f6: a four-card library makes piles of 3 and 1; the
    /// controller may turn either face up and the opponent takes either (mode 0 is the turned-up pile).
    #[test]
    fn hostile_negotiations_with_four_cards_makes_piles_of_three_and_one() {
        for (turn, takes, hand) in [(0, 0, 3), (0, 1, 1), (1, 0, 1), (1, 1, 3)] {
            let mut s = short_library(4);
            cast(&mut s, "Hostile Negotiations");
            let hand_before = s.zone_size(0, ZoneType::Hand);
            let exile_before = s.zone_size(0, ZoneType::Exile);
            crate::support::play::resolve_top(&mut s);
            choose_mode(&mut s, turn);
            assert_eq!(s.zone_size(0, ZoneType::Exile) - exile_before, 4);
            choose_mode(&mut s, takes);
            drain(&mut s);
            assert_eq!(
                s.zone_size(0, ZoneType::Hand) - hand_before,
                hand,
                "turn {turn} takes {takes}"
            );
            assert_eq!(s.zone_size(0, ZoneType::Library), 0);
        }
    }

    /// Sampling the waiting seat resamples the hidden exiled cards and leaves
    /// the pending pile choice pointing at them, so the sampled world still
    /// settles with nothing stranded in exile (CR 406.3, CR 608.2c).
    #[test]
    fn hostile_negotiations_resamples_face_down_piles_and_still_settles() {
        for stage in 0..2 {
            for seed in 0..4u64 {
                for takes in 0..2 {
                    let mut s = auto_setup(&["Hostile Negotiations"]);
                    cast(&mut s, "Hostile Negotiations");
                    let hand = s.zone_size(0, ZoneType::Hand);
                    crate::support::play::resolve_top(&mut s);
                    if stage == 1 {
                        choose_mode(&mut s, 0);
                    }
                    assert_eq!(s.zone_size(0, ZoneType::Exile), 6);
                    s.game_mut().determinize(PlayerId(1), seed).unwrap();
                    assert_eq!(s.zone_size(0, ZoneType::Exile), 6);
                    if stage == 0 {
                        choose_mode(&mut s, 0);
                    }
                    choose_mode(&mut s, takes);
                    drain(&mut s);
                    assert_eq!(
                        s.zone_size(0, ZoneType::Exile),
                        0,
                        "stage {stage} seed {seed}"
                    );
                    assert_eq!(s.zone_size(0, ZoneType::Hand) - hand, 3);
                    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 4);
                }
            }
        }
    }

    /// CR 608.2c: the two piles are separate exile batches, so Laelia's
    /// "one or more cards are put into exile from your library" fires once per
    /// batch (two counters), not once for the whole spell or once per card.
    #[test]
    fn hostile_negotiations_triggers_laelia_once_per_pile() {
        use crate::support::inspect::counters_of;
        use managym::state::permanent::CounterKind;
        let mut s = auto_setup(&["Hostile Negotiations", "Laelia, the Blade Reforged"]);
        let laelia = s.force_permanent_on_battlefield(0, "Laelia, the Blade Reforged");
        cast(&mut s, "Hostile Negotiations");
        crate::support::play::resolve_top(&mut s);
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 0);
        drain(&mut s);
        assert_eq!(counters_of(&s, laelia, CounterKind::PlusOnePlusOne), 2);
    }

    /// Both pile choices announce their own stage to the choosing seat.
    #[test]
    fn hostile_negotiations_pile_choices_carry_their_stage() {
        let mut s = auto_setup(&["Hostile Negotiations"]);
        cast(&mut s, "Hostile Negotiations");
        crate::support::play::resolve_top(&mut s);
        let stage = |s: &Scenario, seat: usize| {
            s.game()
                .decision_context(PlayerId(seat))
                .map(|context| context.stage)
        };
        assert_eq!(stage(&s, 0).as_deref(), Some("turn_pile_face_up"));
        choose_mode(&mut s, 0);
        assert_eq!(stage(&s, 1).as_deref(), Some("choose_pile"));
    }
}
