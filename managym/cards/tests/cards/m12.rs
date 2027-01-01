//! Tests for cards filed in `src/m12.rs`, in card order.
use crate::support::game::move_card;
use crate::support::inspect::permanent_of;
use crate::support::play::stack_departures;
use managym::state::card::Keyword;

#[test]
fn rusted_sentinel_enters_tapped_without_a_copy_replacement() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{permanent_of, tapped},
        play::play_and_settle,
    };

    let mut s = five_color_unfunded_setup(&["Rusted Sentinel"]);
    s.set_player_mana_pool(0, "4");
    let sentinel = play_and_settle(&mut s, "Rusted Sentinel");
    assert!(tapped(&s, permanent_of(&s, sentinel).unwrap()));
}

use crate::support::{
    game::{five_color_setup, plant_in_graveyard, until_end_of_turn},
    inspect::zone_of,
    play::{activate, cast, cast_owned, offers_ability, settle, spend_colorless, target_opponent},
};
use managym::{
    flow::turn::StepKind,
    state::{effect::Modification, zone::ZoneType},
};

/// Ending the turn exiles the spell beneath the ability, skips straight to
/// cleanup, where until-end-of-turn effects end; the next turn is the
/// opponent's, on whose turn the Sundial is not offered.
#[test]
fn sundial_of_the_infinite_ends_the_turn_exiling_the_stack() {
    let mut s = five_color_setup(&["Sundial of the Infinite", "Lightning Bolt", "Gray Ogre"]);
    let sundial = s.force_permanent_on_battlefield(0, "Sundial of the Infinite");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::ModifyPt {
            power: 3,
            toughness: 3,
        },
    );
    let turn = s.game().state.turn.turn_number;
    let bolt = cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    assert!(offers_ability(&mut s, sundial, 0));
    activate(&mut s, sundial, 0);
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
    assert!(s.game().state.stack_objects.is_empty());
    s.assert_life(1, 20);
    assert_eq!(s.game().state.turn.turn_number, turn + 1);
    assert_eq!(s.active_player(), 1);
    assert_eq!(s.game().characteristics(ogre).power, 2);

    s.advance_to_active_step(1, StepKind::Main);
    assert!(!offers_ability(&mut s, sundial, 0));
}

/// Either player's graveyard counts, read before drawing.
#[test]
fn visions_of_beyond_draws_three_when_any_graveyard_has_twenty_cards() {
    for (planted, draws) in [(19, 1), (20, 3)] {
        let mut s = five_color_setup(&["Visions of Beyond"]);
        for index in 0..planted {
            plant_in_graveyard(&mut s, 1, ["Island", "Swamp"][index % 2]);
        }
        cast_owned(&mut s, "Visions of Beyond");
        let hand = s.zone_size(0, ZoneType::Hand);
        settle(&mut s);
        s.assert_zone_size(0, ZoneType::Hand, hand + draws);
    }
}

/// The entering creature deals the damage, so its lifelink applies.
#[test]
fn warstorm_surge_has_the_entering_creature_deal_its_power() {
    use crate::support::play::{cast, settle_targeting_opponent};
    let mut s = five_color_setup(&["Warstorm Surge", "Aardvark Sloth"]);
    s.force_permanent_on_battlefield(0, "Warstorm Surge");
    cast(&mut s, "Aardvark Sloth");
    spend_colorless(&mut s);
    settle_targeting_opponent(&mut s);
    s.assert_life(1, 17);
    s.assert_life(0, 23);
}

#[test]
fn warstorm_surge_uses_current_or_last_known_power_and_lifelink() {
    use crate::support::{
        game::{move_card, until_end_of_turn},
        inspect::{card_of, permanent_named},
        play::{pass_until, resolve_top, target_opponent},
    };
    use managym::agent::action::ActionSpaceKind;

    let mut s = five_color_setup(&["Warstorm Surge", "Aardvark Sloth"]);
    s.force_permanent_on_battlefield(0, "Warstorm Surge");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    cast(&mut s, "Aardvark Sloth");
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    target_opponent(&mut s);
    let sloth = permanent_named(&s, "Aardvark Sloth");
    until_end_of_turn(
        &mut s,
        sloth,
        Modification::ModifyPt {
            power: 2,
            toughness: 0,
        },
    );
    let mut departed = s.clone();
    let object = card_of(&departed, sloth);
    move_card(&mut departed, object, ZoneType::Graveyard);
    for branch in [&mut s, &mut departed] {
        settle(branch);
        branch.assert_life(1, 15);
        branch.assert_life(0, 25);
    }
}

#[test]
fn foundations_grant_swiftfoot_boots() {
    use managym::state::card::Keyword;
    crate::check_attachment_grant(
        "Swiftfoot Boots",
        Some("1"),
        (2, 2),
        &[Keyword::Hexproof, Keyword::Haste],
    );
}

#[test]
fn swiftfoot_boots_allow_only_the_current_new_wearer_to_attack() {
    use crate::support::{
        game::five_color_setup,
        play::{activate, settle, spend_colorless},
    };
    use managym::{agent::action::Action, flow::turn::StepKind, state::game_object::Target};
    let mut s = five_color_setup(&["Swiftfoot Boots", "Gray Ogre", "Hill Giant"]);
    let boots = s.force_permanent_on_battlefield(0, "Swiftfoot Boots");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    for target in [ogre, giant] {
        activate(&mut s, boots, 0);
        assert!(s.choose_target(Target::Permanent(target)));
        spend_colorless(&mut s);
        settle(&mut s);
    }
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    let attackers: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::DeclareAttacker {
                permanent,
                attack: Some(_),
                ..
            } => Some(*permanent),
            _ => None,
        })
        .collect();
    assert_eq!(attackers, [giant]);
}

#[test]
fn foundations_5d_rune_scarred_demon() {
    use managym::state::zone::ZoneType;
    crate::assert_required_library_search("Rune-Scarred Demon", ZoneType::Hand);
}

#[test]
fn entry_choice_adaptive_automaton() {
    use crate::support::{
        inspect::permanent_named,
        play::{choose_entry_value, resolve_top, spend_colorless},
    };
    let mut s = five_color_setup(&["Adaptive Automaton", "Llanowar Elves", "Gate Colossus"]);
    let construct = s.force_permanent_on_battlefield(0, "Gate Colossus");
    let elf = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    cast(&mut s, "Adaptive Automaton");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    let types = managym::state::subtype::creature_type_names();
    assert!(types.contains(&"Human"));
    assert!(!types.contains(&"Artifact") && !types.contains(&"Legendary"));
    assert!(s
        .battlefield_permanents_named(0, "Adaptive Automaton")
        .is_empty());
    choose_entry_value(&mut s, "Elf");
    assert_eq!(
        s.action_space().kind,
        managym::agent::action::ActionSpaceKind::Priority
    );
    assert_eq!(s.game().characteristics(construct).toughness, 8);
    let first = permanent_named(&s, "Adaptive Automaton");
    assert!(s.game().characteristics(first).has_subtype("Elf"));
    assert_eq!(s.game().characteristics(first).power, 2);
    assert_eq!(s.game().characteristics(elf).power, 2);
    cast(&mut s, "Adaptive Automaton");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Construct");
    assert_eq!(s.game().characteristics(first).power, 3);
    assert_eq!(s.game().characteristics(construct).toughness, 9);
    cast(&mut s, "Adaptive Automaton");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Atog");
    assert!(s
        .battlefield_permanents_named(0, "Adaptive Automaton")
        .into_iter()
        .any(|id| s.game().characteristics(id).has_subtype("Atog")));
}

#[test]
fn cr_707_6_clone_makes_its_own_creature_type_choice() {
    use crate::support::{
        inspect::{permanent_named, permanent_of},
        play::{choose_entry_value, resolve_top, spend_colorless},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Adaptive Automaton", "Clone"]);
    cast(&mut s, "Adaptive Automaton");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Elf");
    let original = permanent_named(&s, "Adaptive Automaton");
    let copy = cast(&mut s, "Clone");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(original)));
    choose_entry_value(&mut s, "Atog");
    let copy = permanent_of(&s, copy).unwrap();
    assert!(s.game().characteristics(original).has_subtype("Elf"));
    assert!(s.game().characteristics(copy).has_subtype("Atog"));
    assert!(!s.game().characteristics(copy).has_subtype("Elf"));
}

#[test]
fn cr_111_3_jade_mage_saproling_has_only_created_characteristics() {
    use crate::support::inspect::card_of;
    use managym::state::{
        card::{CardType, CardTypes, Keywords},
        game_object::{ObjectKind, PermanentId},
        mana::{Color, Colors},
    };

    let mut s = five_color_setup(&["Jade Mage"]);
    let mage = s.force_permanent_on_battlefield(0, "Jade Mage");
    activate(&mut s, mage, 0);
    spend_colorless(&mut s);
    settle(&mut s);

    let created: Vec<_> = s
        .game()
        .state
        .permanents
        .iter()
        .enumerate()
        .filter_map(|(index, permanent)| {
            let id = PermanentId(index);
            (id != mage && permanent.is_some()).then_some(id)
        })
        .collect();
    let [saproling] = created.as_slice() else {
        panic!("expected one token, got {created:?}");
    };
    let saproling = *saproling;
    let token = &s.game().state[card_of(&s, saproling)];
    assert_eq!(token.kind(), ObjectKind::Token);
    assert_eq!(token.types, CardTypes::new([CardType::Creature]));
    assert_eq!(token.subtypes, ["Saproling"]);
    assert_eq!(token.colors(), Colors::from_iter([Color::Green]));
    assert_eq!(s.game().characteristics(saproling).pt(), (1, 1));
    assert!(token.mana_cost.is_none());
    assert!(token.supertypes.is_empty());
    assert!(token.text_box.is_empty());
    assert_eq!(token.keywords, Keywords::default());
    assert!(token.abilities.is_empty());
    assert!(token.statics.is_empty());
    assert!(token.activated_abilities.is_empty());
    assert!(token.mana_abilities.is_empty());
    assert!(token.triggered_mana_abilities.is_empty());
    assert!(token.replacement_effects.is_empty());
}

#[test]
fn cr_608_2b_sorin_s_thirst_with_illegal_target_does_not_gain_life() {
    use crate::support::{
        game::move_from_library,
        inspect::card_of,
        play::{cast_card, resolve_top},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Sorin's Thirst", "Gray Ogre", "Unsummon"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let unsummon = move_from_library(&mut s, 1, "Unsummon", ZoneType::Hand);
    let thirst = cast(&mut s, "Sorin's Thirst");
    assert!(s.choose_target(Target::Permanent(ogre)));

    let mut legal_target = s.clone();
    settle(&mut legal_target);
    legal_target.assert_life(0, 22);
    assert_eq!(zone_of(&legal_target, ogre_card), Some(ZoneType::Graveyard));

    s.pass_priority();
    cast_card(&mut s, unsummon);
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, thirst), Some(ZoneType::Stack));
    settle(&mut s);
    assert_eq!(zone_of(&s, thirst), Some(ZoneType::Graveyard));
    s.assert_life(0, 20);
}

#[test]
fn cr_611_2b_master_thief_requires_control_of_its_source() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, permanent, permanent_of},
        play::{enter_until_target, settle},
    };
    use managym::state::{
        effect::{EffectDuration, Modification},
        game_object::PlayerId,
    };

    let mut s = five_color_setup(&["Master Thief", "Sol Ring"]);
    let artifact = s.force_permanent_on_battlefield(1, "Sol Ring");
    let thief_card = enter_until_target(&mut s, "Master Thief");
    let thief = permanent_of(&s, thief_card).unwrap();
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(artifact)));
    let steal_thief = |s: &mut crate::support::game::Scenario| {
        let affected = s.game().affected_permanent(thief).unwrap();
        s.game_mut().apply_continuous(
            None,
            PlayerId(1),
            [affected],
            Modification::Control,
            EffectDuration::Indefinite,
        );
        assert_eq!(permanent(s, thief).controller, PlayerId(1));
    };
    let mut interrupted = s.clone();
    steal_thief(&mut interrupted);
    settle(&mut interrupted);
    assert_eq!(permanent(&interrupted, artifact).controller, PlayerId(1));
    assert_eq!(interrupted.game().effects_on(artifact).count(), 0);

    settle(&mut s);
    assert_eq!(permanent(&s, artifact).controller, PlayerId(0));
    assert_eq!(
        s.game().effects_on(artifact).next().unwrap().source_object,
        Some(card_of(&s, thief))
    );
    steal_thief(&mut s);
    assert_eq!(permanent(&s, artifact).controller, PlayerId(1));

    let affected = s.game().affected_permanent(thief).unwrap();
    s.game_mut().apply_continuous(
        None,
        PlayerId(0),
        [affected],
        Modification::Control,
        EffectDuration::Indefinite,
    );
    assert_eq!(permanent(&s, thief).controller, PlayerId(0));
    assert_eq!(permanent(&s, artifact).controller, PlayerId(1));
    assert_eq!(s.game().effects_on(artifact).count(), 0);
}

#[test]
fn angelic_destiny_returns_to_its_owners_hand_when_the_enchanted_creature_dies() {
    use crate::support::{
        game::five_color_setup,
        inspect::{permanent_of, zone_of},
        play::{cast, settle, spend_colorless},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Angelic Destiny", "Runeclaw Bear", "Day of Judgment"]);
    let bear = s.force_permanent_on_battlefield(0, "Runeclaw Bear");
    let destiny = cast(&mut s, "Angelic Destiny");
    if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::Permanent(bear)));
    }
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(permanent_of(&s, destiny).is_some());
    assert_eq!(s.game().characteristics(bear).pt(), (6, 6));

    cast(&mut s, "Day of Judgment");
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[bear].is_none());
    assert_eq!(zone_of(&s, destiny), Some(ZoneType::Hand));
}

/// CR 301.5c: equipment controlled by another player stays attached, so the
/// creature keeps its bonus after Master Thief's control effect ends.
#[test]
fn angelic_destiny_does_not_return_if_it_never_enchanted_its_target() {
    use crate::support::{
        game::five_color_setup,
        inspect::zone_of,
        play::{bolt, cast, settle, spend_colorless},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Angelic Destiny", "Gray Ogre", "Lightning Bolt"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let aura = cast(&mut s, "Angelic Destiny");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    bolt(&mut s, ogre);
    settle(&mut s);
    assert_eq!(zone_of(&s, aura), Some(ZoneType::Graveyard));
}

#[test]
fn master_thief_control_ends_when_it_leaves_and_an_attached_artifact_stays() {
    use crate::support::{
        game::five_color_setup,
        inspect::{keywords, permanent},
        play::{activate, bolt, enter_until_target, settle},
    };
    use managym::state::{
        card::Keyword,
        game_object::{PlayerId, Target},
    };

    for equipped in [false, true] {
        let mut s = five_color_setup(&[
            "Master Thief",
            "Basilisk Collar",
            "Runeclaw Bear",
            "Lightning Bolt",
        ]);
        let collar = s.force_permanent_on_battlefield(1, "Basilisk Collar");
        let bear = s.force_permanent_on_battlefield(0, "Runeclaw Bear");
        let thief_card = enter_until_target(&mut s, "Master Thief");
        assert!(s.choose_target(Target::Permanent(collar)));
        settle(&mut s);
        assert_eq!(permanent(&s, collar).controller, PlayerId(0));
        if equipped {
            activate(&mut s, collar, 0);
            assert!(s.choose_target(Target::Permanent(bear)));
            settle(&mut s);
            assert!(keywords(&s, bear).has(Keyword::Deathtouch));
        }
        let thief = crate::support::inspect::permanent_of(&s, thief_card).unwrap();
        bolt(&mut s, thief);
        settle(&mut s);
        assert!(s.game().state.permanents[thief].is_none());
        assert_eq!(permanent(&s, collar).controller, PlayerId(1));
        assert_eq!(keywords(&s, bear).has(Keyword::Deathtouch), equipped);
        assert_eq!(keywords(&s, bear).has(Keyword::Lifelink), equipped);
    }
}

#[test]
fn departure_angelic_destiny_and_enchanted_creature_die_together() {
    use crate::support::{game::until_end_of_turn, inspect::zone_of, play::cast};
    use managym::state::{effect::Modification, game_object::Target};
    let mut s = five_color_setup(&["Angelic Destiny", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let aura = cast(&mut s, "Angelic Destiny");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    let enchanted = s.game().characteristics(ogre);
    assert_eq!(enchanted.pt(), (6, 6));
    assert!(
        enchanted.has_subtype("Angel")
            && enchanted.keywords.has(Keyword::FirstStrike)
            && enchanted.keywords.has(Keyword::Flying)
    );
    let attached = s.snapshot();
    // The animated Aura has zero toughness in the same SBA batch that
    // destroys the lethally damaged creature it enchants.
    let id = permanent_of(&s, aura).unwrap();
    until_end_of_turn(&mut s, id, Modification::BecomeCreature);
    s.game_mut().state.permanents[ogre].as_mut().unwrap().damage = 6;
    s.pass_priority();
    assert!(s.game().state.permanents[ogre].is_none());
    assert_eq!(zone_of(&s, aura), Some(ZoneType::Graveyard));
    assert_eq!(s.game().state.stack_objects.len(), 1);
    let stacked = s.snapshot();
    settle(&mut s);
    assert_eq!(zone_of(&s, aura), Some(ZoneType::Hand));

    // A later graveyard appearance of the Aura is a new object (CR 400.7).
    s.restore(&stacked);
    let in_hand = move_card(&mut s, aura, ZoneType::Hand);
    move_card(&mut s, in_hand, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(zone_of(&s, aura), Some(ZoneType::Graveyard));

    // The Aura leaving alone does not trigger its enchanted-creature death.
    s.restore(&attached);
    move_card(&mut s, aura, ZoneType::Graveyard);
    stack_departures(&mut s);
    assert!(s.game().state.stack_objects.is_empty());
    assert!(s.game().state.permanents[ogre].is_some());
}

/// Garruk's Horde reveals the top of its controller's library to both players
/// and offers only creature spells from there.
#[test]
fn garruks_horde_reveals_the_top_and_casts_only_creatures_from_it() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::{can_play_land, has_action},
        play::pay_rest,
    };
    use managym::{
        agent::{action::Action, observation::Observation},
        state::{game_object::PlayerId, zone::ZoneType},
    };
    for (top, castable) in [
        ("Gray Ogre", true),
        ("Giant Growth", false),
        ("Dryad Arbor", false),
    ] {
        let mut s = five_color_setup(&["Garruk's Horde", top]);
        s.force_permanent_on_battlefield(0, "Garruk's Horde");
        let tops = pin_top(&mut s, &[top]);
        s.game_mut().scenario_refresh_priority().unwrap();
        for viewer in [PlayerId(0), PlayerId(1)] {
            let obs = Observation::for_player(s.game(), viewer);
            let shown: Vec<_> = obs
                .agent_cards
                .iter()
                .chain(&obs.opponent_cards)
                .filter(|c| c.zone == ZoneType::Library)
                .map(|c| c.characteristics.name.as_str())
                .collect();
            assert_eq!(shown, [top]);
        }
        assert_eq!(
            has_action(
                &s,
                |a| matches!(a, Action::CastSpell { object, .. } if *object == tops[0])
            ),
            castable,
            "{top}"
        );
        assert!(!can_play_land(&s, tops[0]), "{top}");
        if castable {
            crate::support::play::cast_card(&mut s, tops[0]);
            pay_rest(&mut s);
            assert_eq!(
                crate::support::inspect::top_spell(&s).cast_from,
                Some(ZoneType::Library)
            );
        }
    }
}

#[test]
fn garruks_horde_respects_flash_on_the_opponents_turn() {
    use crate::support::{
        game::{pin_top, response_priority_setup},
        inspect::{can_cast, top_spell},
        play::{cast_card, pay_rest},
    };
    use managym::state::game_object::PlayerId;

    for (name, flash) in [("Spectral Sailor", true), ("Bear Cub", false)] {
        let mut s = response_priority_setup(&["Garruk's Horde", name, "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Garruk's Horde");
        let top = pin_top(&mut s, &[name])[0];
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, top));
        let mut response = s.clone();
        cast(&mut response, "Lightning Bolt");
        target_opponent(&mut response);
        assert_eq!(can_cast(&response, top), flash);
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(0, "1GU");
        s.pass_priority();
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        assert_eq!(can_cast(&s, top), flash);
        if flash {
            cast_card(&mut s, top);
            pay_rest(&mut s);
            assert_eq!(top_spell(&s).cast_from, Some(ZoneType::Library));
        }
    }
}

#[test]
fn garruks_horde_casts_a_creature_for_its_full_kicked_cost() {
    use crate::support::{
        game::{five_color_unfunded_setup, pin_top},
        inspect::{can_cast, counters_of, top_spell},
        play::{cast_card, choose, pay_rest},
    };
    use managym::{agent::action::Action, state::permanent::CounterKind};

    let mut s = five_color_unfunded_setup(&["Garruk's Horde", "Gnarlid Colony"]);
    s.force_permanent_on_battlefield(0, "Garruk's Horde");
    let top = pin_top(&mut s, &["Gnarlid Colony"])[0];
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, top));
    s.set_player_mana_pool(0, "3GG");
    cast_card(&mut s, top);
    choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
    pay_rest(&mut s);
    assert!(top_spell(&s).announced_costs.has_optional_additional_cost());
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    settle(&mut s);
    assert_eq!(
        counters_of(
            &s,
            permanent_of(&s, top).unwrap(),
            CounterKind::PlusOnePlusOne
        ),
        2
    );
}

#[test]
fn sundial_can_respond_to_upkeep_and_skips_end_step_until_next_turn() {
    use crate::support::inspect::{card_of, counters_of};
    use managym::state::{
        ability::{Actor, Effect, TriggerCondition, TriggeredAbility, TurnStep},
        permanent::CounterKind,
    };

    let mut s = five_color_setup(&["Sundial of the Infinite", "Gray Ogre"]);
    let sundial = s.force_permanent_on_battlefield(0, "Sundial of the Infinite");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let object = card_of(&s, ogre);
    s.game_mut().state[object].abilities = vec![
        TriggeredAbility {
            condition: TriggerCondition::beginning_of(TurnStep::Upkeep, Actor::You),
            intervening_if: None,
            program: vec![Effect::gain_life(1)].into(),
        },
        TriggeredAbility {
            condition: TriggerCondition::beginning_of(TurnStep::End, Actor::AnyPlayer),
            intervening_if: None,
            program: vec![Effect::put_counters(
                managym::state::ability::ObjectSelector::This,
                CounterKind::PlusOnePlusOne,
                1,
            )]
            .into(),
        },
    ];
    s.advance_to_active_step(1, StepKind::End);
    settle(&mut s);
    let before = counters_of(&s, ogre, CounterKind::PlusOnePlusOne);
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, sundial, 0);
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert!(s.game().state.stack_objects.is_empty());
    s.assert_life(0, 20);
    assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), before);
    s.advance_to_active_step(1, StepKind::End);
    settle(&mut s);
    assert_eq!(
        counters_of(&s, ogre, CounterKind::PlusOnePlusOne),
        before + 1
    );
}

#[test]
fn warstorm_surge_targets_as_a_red_enchantment_but_deals_damage_as_a_creature() {
    use crate::support::{
        inspect::{offered_targets, permanent},
        play::{pass_until, resolve_top},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            card::{CardType, SourceQuality, StaticAbility},
            game_object::Target,
            mana::Color,
            player::ManaPayment,
        },
    };

    for protected in [false, true] {
        let mut s = five_color_setup(&["Warstorm Surge", "Vampire Nighthawk", "Hill Giant"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.force_permanent_on_battlefield(0, "Warstorm Surge");
        let red = s.force_permanent_on_battlefield(1, "Hill Giant");
        let target = s.force_permanent_on_battlefield(1, "Hill Giant");
        let target_card = permanent(&s, target).object;
        let red_card = permanent(&s, red).object;
        s.game_mut().state[red_card]
            .statics
            .push(StaticAbility::Protection(SourceQuality::Color(Color::Red)));
        if protected {
            s.game_mut().state[target_card]
                .statics
                .push(StaticAbility::Protection(SourceQuality::CardType(
                    CardType::Creature,
                )));
        }
        let nighthawk = cast(&mut s, "Vampire Nighthawk");
        resolve_top(&mut s);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        let targets = offered_targets(&s);
        assert!(!targets.contains(&Target::Permanent(red)));
        assert!(targets.contains(&Target::Permanent(target)));
        assert!(s.choose_target(Target::Permanent(target)));
        let nighthawk = crate::support::inspect::now(&s, nighthawk);
        move_card(&mut s, nighthawk, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(
            zone_of(&s, target_card),
            Some(if protected {
                ZoneType::Battlefield
            } else {
                ZoneType::Graveyard
            })
        );
        s.assert_life(0, if protected { 20 } else { 22 });
    }
}

/// Hunter's Insight watches only the chosen creature: it draws that many
/// cards when it deals combat damage to a player, or to a planeswalker, and
/// never for another creature's damage.
#[test]
fn hunters_insight_draws_only_for_the_chosen_creatures_combat_damage() {
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_unfunded_setup, move_card, put_onto_battlefield,
            set_counters,
        },
        play::{attack_with_group, cast_owned, choose, settle},
    };
    use managym::agent::{
        action::{Action, ActionSpaceKind},
        observation::Observation,
    };
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;
    use managym::state::{
        game_object::{AttackTarget, PlayerId, Target},
        permanent::CounterKind,
    };

    for (creature, at_planeswalker, flicker, expected) in [
        ("Gray Ogre", false, false, 2),
        ("Gray Ogre", true, false, 2),
        ("Fencing Ace", false, false, 2),
        ("Gray Ogre", false, true, 0),
    ] {
        let mut s =
            five_color_unfunded_setup(&["Hunter's Insight", creature, "Hill Giant", "Vivien Reid"]);
        let mut chosen = s.force_permanent_on_battlefield(0, creature);
        let other = s.force_permanent_on_battlefield(0, "Hill Giant");
        clear_summoning_sickness(&mut s, chosen);
        clear_summoning_sickness(&mut s, other);
        let vivien = at_planeswalker.then(|| {
            let vivien = put_onto_battlefield(&mut s, 1, "Vivien Reid");
            set_counters(&mut s, vivien, CounterKind::Loyalty, 2);
            vivien
        });
        s.set_player_mana_pool(0, "CCG");
        cast_owned(&mut s, "Hunter's Insight");
        assert!(s.choose_target(Target::Permanent(chosen)));
        settle(&mut s);
        let object = s.game().permanent_object(chosen).unwrap();
        for viewer in [PlayerId(0), PlayerId(1)] {
            let observation = Observation::for_player(s.game(), viewer);
            let waiting = observation
                .continuation
                .iter()
                .find(|frame| frame.delayed_frequency.is_some())
                .expect("public waiting trigger");
            assert_eq!(waiting.remembered.len(), 1);
            assert!(waiting
                .program_description
                .as_deref()
                .is_some_and(|text| text.contains("combat damage to a player or planeswalker")));
        }
        if flicker {
            let exiled = move_card(&mut s, object, ZoneType::Exile);
            let returned = move_card(&mut s, exiled, ZoneType::Battlefield);
            assert_ne!(object, returned);
            chosen = permanent_of(&s, returned).unwrap();
            clear_summoning_sickness(&mut s, chosen);
        }
        let hand = s.zone_size(0, ZoneType::Hand);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        match vivien {
            None => attack_with_group(&mut s, &[chosen, other]),
            Some(vivien) => {
                let vivien = s.game().permanent_object(vivien).unwrap();
                while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
                    choose(&mut s, |a| {
                        matches!(a, Action::DeclareAttacker { permanent, attack: Some(AttackTarget::Permanent(obj)), .. }
                            if (*permanent == chosen || *permanent == other) && *obj == vivien)
                    });
                }
            }
        }
        s.advance_to_active_step(0, StepKind::EndOfCombat);
        settle(&mut s);
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            hand + expected,
            "{creature}, planeswalker: {at_planeswalker}, flicker: {flicker}"
        );
    }
}

/// XMage HuntersInsightTest.testDrawingCards: the spell can be cast after
/// blockers are declared and draws one card per point of combat damage.
#[test]
fn hunters_insight_cast_after_blockers_draws_four() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        play::attack_with,
    };
    use managym::state::game_object::Target;

    let mut s = five_color_unfunded_setup(&["Hunter's Insight", "Serra Angel"]);
    let attacker = s.force_permanent_on_battlefield(0, "Serra Angel");
    clear_summoning_sickness(&mut s, attacker);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, attacker);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    s.set_player_mana_pool(0, "CCG");
    cast_owned(&mut s, "Hunter's Insight");
    assert!(s.choose_target(Target::Permanent(attacker)));
    settle(&mut s);
    let hand = s.zone_size(0, ZoneType::Hand);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    settle(&mut s);
    s.assert_life(1, 16);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 4);
}

#[test]
fn hunters_insight_ignores_noncombat_damage_and_damage_to_blockers() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        play::{attack_with, target_opponent},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_unfunded_setup(&[
        "Hunter's Insight",
        "Firebrand Archer",
        "Gray Ogre",
        "Lightning Bolt",
    ]);
    let archer = s.force_permanent_on_battlefield(0, "Firebrand Archer");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, archer);
    s.set_player_mana_pool(0, "CCG");
    cast_owned(&mut s, "Hunter's Insight");
    assert!(s.choose_target(Target::Permanent(archer)));
    settle(&mut s);

    let hand = s.zone_size(0, ZoneType::Hand);
    s.set_player_mana_pool(0, "R");
    cast_owned(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    settle(&mut s);
    s.assert_life(1, 15);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);

    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, archer);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    s.declare_block();
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    settle(&mut s);
    assert!(s.game().permanent_object(ogre).is_none());
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
}

#[test]
fn phantasmal_image_copies_prototype_and_its_own_exceptions_are_copiable() {
    use crate::support::{
        game::{move_to_hand, until_end_of_turn},
        inspect::{card_of, permanent_of},
        play::{cast_profile, resolve_top},
    };
    use managym::state::{
        card::SpellProfile, game_object::Target, mana::Color, player::ManaPayment,
    };

    let mut s = five_color_setup(&[
        "Phyrexian Fleshgorger",
        "Phantasmal Image",
        "Lightning Bolt",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let fleshgorger = move_to_hand(&mut s, "Phyrexian Fleshgorger");
    cast_profile(&mut s, fleshgorger, SpellProfile::Prototype);
    settle(&mut s);
    let original = permanent_of(&s, fleshgorger).unwrap();
    until_end_of_turn(
        &mut s,
        original,
        Modification::ModifyPt {
            power: 2,
            toughness: 0,
        },
    );
    let mut source = original;
    for _ in 0..2 {
        let image = cast(&mut s, "Phantasmal Image");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(source)));
        settle(&mut s);
        source = permanent_of(&s, image).unwrap();
        let object = &s.game().state[card_of(&s, source)];
        assert_eq!(object.name, "Phyrexian Fleshgorger");
        assert_eq!(object.mana_cost.as_ref().unwrap().mana_value, 3);
        assert!(object.colors().contains(&Color::Black));
        assert!(object.has_subtype("Illusion"));
        assert_eq!(s.game().characteristics(source).pt(), (3, 3));
        assert!(object.is_card());
    }
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(source)));
    settle(&mut s);
    assert!(s.game().state.permanents[source].is_none());
    assert_eq!(s.game().characteristics(original).pt(), (5, 3));
}

#[test]
fn phantasmal_image_can_copy_an_existing_token_but_stays_a_card() {
    use crate::support::{inspect::card_of, play::resolve_top};
    use managym::state::{
        game_object::{PlayerId, Target},
        player::ManaPayment,
    };

    let mut s = five_color_setup(&["Phantasmal Image"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let token = s
        .game_mut()
        .create_token("token.beast_3_3_g", PlayerId(0))
        .unwrap();
    let image = cast(&mut s, "Phantasmal Image");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(token)));
    settle(&mut s);
    let id = permanent_of(&s, image).unwrap();
    let object = &s.game().state[card_of(&s, id)];
    assert!(object.is_card());
    assert!(object.has_subtype("Beast"));
    assert!(object.has_subtype("Illusion"));
    assert_eq!(s.game().characteristics(id).pt(), (3, 3));
}

#[test]
fn phantasmal_image_cannot_copy_a_creature_entering_in_the_same_batch() {
    use crate::support::inspect::offered_targets;
    use managym::state::{game_object::Target, player::ManaPayment};

    let mut s = five_color_setup(&[
        "Phantasmal Image",
        "Gray Ogre",
        "Rise of the Dark Realms",
        "Steel Hellkite",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let hellkite = s.force_permanent_on_battlefield(1, "Steel Hellkite");
    let image = plant_in_graveyard(&mut s, 0, "Phantasmal Image");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    cast(&mut s, "Rise of the Dark Realms");
    crate::support::play::resolve_top(&mut s);
    assert_eq!(offered_targets(&s), vec![Target::Permanent(hellkite)]);
    assert!(s.choose_target(Target::Permanent(hellkite)));
    settle(&mut s);
    assert!(permanent_of(&s, ogre).is_some());
    let copied = permanent_of(&s, image).unwrap();
    assert_eq!(s.game().characteristics(copied).name, "Steel Hellkite");
    assert_eq!(s.game().characteristics(copied).pt(), (5, 5));
}

#[test]
fn phantasmal_image_copies_entry_abilities() {
    use crate::support::play::resolve_top;
    use managym::state::{game_object::Target, player::ManaPayment};

    let mut s = five_color_setup(&["Phantasmal Image", "Man-o'-War", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let original = s.force_permanent_on_battlefield(0, "Man-o'-War");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = crate::support::inspect::card_of(&s, ogre);
    let image = cast(&mut s, "Phantasmal Image");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(original)));
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(permanent_of(&s, image).is_some());
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Hand));
}

#[test]
fn phantasmal_image_copies_x_as_zero_and_does_not_copy_counters() {
    use crate::support::play::{choose_mode, resolve_top};
    use managym::state::{game_object::Target, player::ManaPayment};

    let mut s = five_color_setup(&["Phantasmal Image", "Marketback Walker"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let walker = cast(&mut s, "Marketback Walker");
    choose_mode(&mut s, 2);
    settle(&mut s);
    let original = permanent_of(&s, walker).unwrap();
    let image = cast(&mut s, "Phantasmal Image");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(original)));
    settle(&mut s);
    assert_eq!(zone_of(&s, image), Some(ZoneType::Graveyard));
    assert_eq!(s.game().characteristics(original).pt(), (2, 2));
}

#[test]
fn phantasmal_image_as_steel_hellkite_uses_its_own_combat_damage_to_destroy_at_zero() {
    use crate::support::{
        game::{clear_summoning_sickness, force_new_card_in_hand, response_priority_setup},
        play::{attack_with, cast_card, choose_mode, resolve_top},
    };
    use managym::state::game_object::Target;

    let mut s =
        response_priority_setup(&["Phantasmal Image", "Steel Hellkite", "Marketback Walker"]);
    let hellkite = s.force_permanent_on_battlefield(1, "Steel Hellkite");
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "4");
    let walker = force_new_card_in_hand(&mut s, 1, "Marketback Walker");
    cast_card(&mut s, walker);
    choose_mode(&mut s, 2);
    settle(&mut s);

    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "1U");
    s.game_mut().skip_trivial = false;
    let image = cast(&mut s, "Phantasmal Image");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(hellkite)));
    settle(&mut s);
    let copy = permanent_of(&s, image).unwrap();

    clear_summoning_sickness(&mut s, copy);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, copy);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(1, 15);
    s.set_player_mana_pool(0, "2");
    activate(&mut s, copy, 1);
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert!(s.game().state.permanents[hellkite].is_some());
    assert_eq!(zone_of(&s, walker), Some(ZoneType::Graveyard));
}

mod image {
    use super::*;
    use crate::support::{
        game::{clear_summoning_sickness, Scenario},
        inspect::card_of,
        play::{attack_with, pass_until, resolve_top},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            game_object::{PermanentId, Target},
            player::ManaPayment,
        },
    };

    const IMAGE: &str = "Phantasmal Image";

    fn copy(s: &mut Scenario, original: PermanentId) -> PermanentId {
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let card = cast(s, IMAGE);
        resolve_top(s);
        assert!(s.choose_target(Target::Permanent(original)));
        settle(s);
        permanent_of(s, card).unwrap()
    }

    #[test]
    fn copied_flying_restricts_blockers() {
        let mut s = five_color_setup(&[IMAGE, "Wind Drake", "Gray Ogre"]);
        let drake = s.force_permanent_on_battlefield(1, "Wind Drake");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let image = copy(&mut s, drake);
        assert_eq!(s.battlefield_permanents_named(0, "Wind Drake"), [image]);
        let blocks = crate::support::cards::blocks_against(&mut s, image);
        assert!(blocks.contains(&(drake, vec![image])));
        assert!(blocks.contains(&(ogre, vec![])));
    }

    #[test]
    fn wurmcoil_copies_trade_in_combat_and_both_trigger() {
        let mut s = five_color_setup(&[IMAGE, "Wurmcoil Engine"]);
        let engine = s.force_permanent_on_battlefield(1, "Wurmcoil Engine");
        let image = copy(&mut s, engine);
        let cards = [card_of(&s, image), card_of(&s, engine)];
        clear_summoning_sickness(&mut s, image);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, image);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        s.declare_block();
        s.advance_to_step(StepKind::EndOfCombat);
        for (player, card) in cards.into_iter().enumerate() {
            s.assert_life(player, 26);
            assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
            assert_eq!(
                s.battlefield_permanents_named(player, "Phyrexian Wurm Token")
                    .len(),
                2
            );
        }
    }

    #[test]
    fn targeted_image_dies_as_wurmcoil_or_returns_through_persist() {
        for name in ["Wurmcoil Engine", "Kitchen Finks"] {
            let mut s = five_color_setup(&[IMAGE, name, "Unsummon"]);
            let original = s.force_permanent_on_battlefield(1, name);
            let image = copy(&mut s, original);
            let card = card_of(&s, image);
            cast(&mut s, "Unsummon");
            assert!(s.choose_target(Target::Permanent(image)));
            if name == "Kitchen Finks" {
                pass_until(&mut s, ActionSpaceKind::ChooseTarget);
                assert!(s.choose_target(Target::Permanent(original)));
                settle(&mut s);
                let returned = permanent_of(&s, card).unwrap();
                assert_ne!(image, returned);
                assert_eq!(s.game().characteristics(returned).pt(), (2, 1));
                s.assert_life(0, 24);
            } else {
                settle(&mut s);
                assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
                assert_eq!(
                    s.battlefield_permanents_named(0, "Phyrexian Wurm Token")
                        .len(),
                    2
                );
            }
            assert_eq!(s.battlefield_permanents_named(1, name), [original]);
        }
    }

    #[test]
    fn image_copies_the_transformed_face_and_keeps_its_sacrifice_trigger() {
        let mut s = five_color_setup(&[IMAGE, "Huntmaster of the Fells", "Unsummon"]);
        let huntmaster = s.force_permanent_on_battlefield(1, "Huntmaster of the Fells");
        s.game_mut().transform_permanent(
            huntmaster,
            managym::flow::zones::TransformCause::Instruction,
        );
        stack_departures(&mut s);
        settle(&mut s);
        s.assert_life(0, 18);
        let image = copy(&mut s, huntmaster);
        assert_eq!(
            s.battlefield_permanents_named(0, "Ravager of the Fells"),
            [image]
        );
        let card = card_of(&s, image);
        cast(&mut s, "Unsummon");
        assert!(s.choose_target(Target::Permanent(image)));
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }

    #[test]
    fn only_kindred_keeps_illusion_when_animation_is_not_copied() {
        for name in ["Chimeric Staff", "Cloak and Dagger"] {
            let mut s = five_color_setup(&[IMAGE, name, "Ensoul Artifact", "Disenchant"]);
            s.game_mut().mana_payment[0] = ManaPayment::Auto;
            let artifact = s.force_permanent_on_battlefield(0, name);
            cast(&mut s, "Ensoul Artifact");
            assert!(s.choose_target(Target::Permanent(artifact)));
            settle(&mut s);
            let image = copy(&mut s, artifact);
            assert!(s.game().characteristics(artifact).types.is_creature());
            let view = s.game().characteristics(image);
            assert!(view.types.is_artifact() && !view.types.is_creature());
            assert_eq!(
                view.subtypes.iter().any(|t| t == "Illusion"),
                name == "Cloak and Dagger"
            );
            if name == "Cloak and Dagger" {
                for subtype in ["Rogue", "Equipment"] {
                    assert!(view.subtypes.iter().any(|t| t == subtype));
                }
            }
            cast(&mut s, "Disenchant");
            assert!(s.choose_target(Target::Permanent(image)));
            resolve_top(&mut s);
            assert!(s.game().state.permanents[image].is_none());
            assert_eq!(
                s.game().state.stack_objects.len(),
                1,
                "Disenchant still pending"
            );
            settle(&mut s);
        }
    }
}

/// CR 702.103d. The Horde checks the announced spell's types.
#[test]
fn garruks_horde_allows_only_the_creature_profile_of_bestow() {
    use crate::support::{
        game::{force_new_card_in_hand, pin_top},
        play::cast_profiles,
    };
    use managym::state::card::{SpellProfile, TextSwap};

    let name = "Springheart Nantuko";
    let mut s = five_color_setup(&["Garruk's Horde", name]);
    s.force_permanent_on_battlefield(0, "Garruk's Horde");
    let hand = force_new_card_in_hand(&mut s, 0, name);
    let top = pin_top(&mut s, &[name])[0];
    assert!(cast_profiles(&mut s, hand).contains(&SpellProfile::Swapped(TextSwap::Bestow)));
    assert_eq!(cast_profiles(&mut s, top), [SpellProfile::Front]);
}

/// Grand Abolisher: during its controller's turn the opponent can't cast
/// spells or activate abilities of battlefield artifacts, creatures or
/// enchantments, mana abilities included (CR 602.5, 605.3a); abilities of
/// cards in other zones and every ability on the opponent's own turn stay open.
mod grand_abolisher {
    use crate::support::{
        game::{five_color_unfunded_setup, Scenario},
        inspect::{can_activate, can_activate_card, find_owned_card, has_action},
    };
    use managym::{agent::action::ActionType, flow::turn::StepKind, state::game_object::PlayerId};

    /// The opponent holds Fuel the Flames (cycling {2}) and a Clue, with
    /// either a Sol Ring or two Forests as their only mana, an empty pool.
    fn setup(mana: &[&str]) -> Scenario {
        let mut s = five_color_unfunded_setup(&["Grand Abolisher", "Sol Ring", "Fuel the Flames"]);
        s.force_permanent_on_battlefield(0, "Grand Abolisher");
        for name in mana {
            s.force_permanent_on_battlefield(1, name);
        }
        s.force_card_in_hand(1, "Fuel the Flames");
        s.game_mut()
            .create_token("token.clue", PlayerId(1))
            .unwrap();
        s
    }

    fn opponent_has_priority(s: &mut Scenario) {
        s.pass_priority();
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
    }

    fn cycler(s: &Scenario) -> managym::state::game_object::ObjectId {
        find_owned_card(s, 1, "Fuel the Flames")
    }

    #[test]
    fn opponent_cannot_cast_spells_or_activate_permanents_of_those_types() {
        let mut s = setup(&["Sol Ring"]);
        s.set_player_mana_pool(1, "5");
        opponent_has_priority(&mut s);
        let clue = s.battlefield_permanents_named(1, "Clue Token")[0];
        assert!(!can_activate(&s, clue));
        assert!(!has_action(&s, |a| a.action_type() == ActionType::PriorityCastSpell));
    }

    #[test]
    fn mana_abilities_of_artifacts_are_barred_but_cards_in_hand_still_cycle_with_lands() {
        // Ruling: cycling is an ability of a card in hand, not of a permanent.
        let mut s = setup(&["Forest", "Forest"]);
        opponent_has_priority(&mut s);
        assert!(can_activate_card(&s, cycler(&s)));

        // Sol Ring's mana ability can't pay for it (CR 605.3a).
        let mut s = setup(&["Sol Ring"]);
        opponent_has_priority(&mut s);
        assert!(!can_activate_card(&s, cycler(&s)));
    }

    /// CR 113.6: a static ability of a permanent works only on the
    /// battlefield, so Grand Abolisher in hand or library bars nothing.
    #[test]
    fn grand_abolisher_in_hand_or_library_bars_nothing() {
        for in_hand in [false, true] {
            let mut s =
                five_color_unfunded_setup(&["Grand Abolisher", "Sol Ring", "Fuel the Flames"]);
            if in_hand {
                s.force_card_in_hand(0, "Grand Abolisher");
            }
            s.force_permanent_on_battlefield(1, "Sol Ring");
            s.force_card_in_hand(1, "Fuel the Flames");
            opponent_has_priority(&mut s);
            assert!(can_activate_card(&s, cycler(&s)), "in_hand={in_hand}");
        }
    }

    #[test]
    fn the_restriction_ends_on_the_opponents_own_turn() {
        let mut s = setup(&["Sol Ring"]);
        s.advance_to_active_step(1, StepKind::Main);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_activate_card(&s, cycler(&s)));
        let clue = s.battlefield_permanents_named(1, "Clue Token")[0];
        assert!(can_activate(&s, clue));
    }

    /// Ruling 2011-09-22: only activated abilities and spells are barred;
    /// the opponent's triggered abilities still fire on the Abolisher's turn.
    #[test]
    fn opponent_triggered_abilities_still_fire_on_the_abolishers_turn() {
        use crate::support::{inspect::library_card, play::move_and_settle};
        use managym::state::zone::ZoneType;
        let mut s =
            five_color_unfunded_setup(&["Grand Abolisher", "Weftstalker Ardent", "Fireshrieker"]);
        s.force_permanent_on_battlefield(0, "Grand Abolisher");
        s.force_permanent_on_battlefield(1, "Weftstalker Ardent");
        let artifact = library_card(&s, 1, "Fireshrieker");
        move_and_settle(&mut s, artifact, ZoneType::Battlefield);
        s.assert_life(0, 19);
    }

    /// Ruling 2011-09-22: static abilities are unaffected too. The
    /// opponent's Torpor Orb still stops the Abolisher player's own
    /// Chupacabra trigger on that player's turn.
    #[test]
    fn opponent_static_abilities_still_apply_on_the_abolishers_turn() {
        use crate::support::play::enter_and_settle;
        let mut s = five_color_unfunded_setup(&[
            "Grand Abolisher",
            "Torpor Orb",
            "Ravenous Chupacabra",
            "Gray Ogre",
        ]);
        s.force_permanent_on_battlefield(0, "Grand Abolisher");
        s.force_permanent_on_battlefield(1, "Torpor Orb");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        enter_and_settle(&mut s, "Ravenous Chupacabra");
        assert!(s.game().state.permanents[ogre].is_some());
    }
}

#[test]
fn titanic_growth_gives_plus_four_plus_four_until_end_of_turn() {
    use crate::support::{
        game::five_color_setup,
        inspect::pt_modifications,
        play::{cast, settle, spend_colorless},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Titanic Growth", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Titanic Growth");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(pt_modifications(&s, ogre), (4, 4));
}
