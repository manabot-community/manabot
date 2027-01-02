//! Tests for cards filed in `src/znr.rs`, in card order.
use crate::support::game::{clear_summoning_sickness, five_color_setup, until_end_of_turn};
use crate::support::inspect::{hand, offered_targets};
use crate::support::play::{attack_with, cast, pass_until, resolve_top, settle};
use managym::agent::action::ActionSpaceKind;
use managym::agent::observation::Observation;
use managym::cards::content_pack::default_content_pack;
use managym::cards::tokens::{definition_tokens, name_value, TokenKind};
use managym::flow::turn::StepKind;
use managym::state::card::{Keyword, Keywords};
use managym::state::effect::Modification;
use managym::state::game_object::{PlayerId, Target};

/// Feed the Swarm targets only an opponent's creature or enchantment, and
/// its caster loses life equal to that permanent's mana value as it last
/// existed, or as it still is when it survives.
#[test]
fn feed_the_swarm_loses_life_equal_to_the_targets_mana_value() {
    use crate::support::{game::move_card, inspect::card_of, play::spend_colorless};
    use managym::state::zone::ZoneType;
    for (indestructible, removed) in [(false, false), (true, false), (false, true)] {
        let mut s = five_color_setup(&["Feed the Swarm", "Gray Ogre"]);
        let own = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let land = s.force_permanent_on_battlefield(1, "Plains");
        if indestructible {
            until_end_of_turn(
                &mut s,
                ogre,
                Modification::AddKeywords(Keywords::of(&[Keyword::Indestructible])),
            );
        }
        cast(&mut s, "Feed the Swarm");
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Permanent(ogre)));
        assert!(!offered.contains(&Target::Permanent(own)));
        assert!(!offered.contains(&Target::Permanent(land)));
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        if removed {
            let card = card_of(&s, ogre);
            move_card(&mut s, card, ZoneType::Graveyard);
        }
        settle(&mut s);
        assert_eq!(s.game().state.permanents[ogre].is_some(), indestructible);
        s.assert_life(0, if removed { 20 } else { 17 });
    }
}

#[test]
fn feed_the_swarm_reads_the_battlefield_copied_cost_and_treats_x_as_zero() {
    use crate::support::{
        inspect::{permanent_named, permanent_of},
        play::{cast_clone_as, choose_mode, spend_colorless, target_opponent},
    };
    for copied in [false, true] {
        let mut s = five_color_setup(&[
            "Feed the Swarm",
            "Harmless Offering",
            "Clone",
            "Wildwood Scourge",
            "Gray Ogre",
        ]);
        let target = if copied {
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let clone = cast_clone_as(&mut s, ogre);
            permanent_of(&s, clone).unwrap()
        } else {
            cast(&mut s, "Wildwood Scourge");
            choose_mode(&mut s, 4);
            settle(&mut s);
            permanent_named(&s, "Wildwood Scourge")
        };
        cast(&mut s, "Harmless Offering");
        target_opponent(&mut s);
        assert!(s.choose_target(Target::Permanent(target)));
        spend_colorless(&mut s);
        settle(&mut s);
        cast(&mut s, "Feed the Swarm");
        assert!(s.choose_target(Target::Permanent(target)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(s.game().state.permanents[target].is_none());
        s.assert_life(0, if copied { 17 } else { 19 });
    }
}

#[test]
fn blight_priest_drains_once_per_reaver_hit() {
    let priest = "Marauding Blight-Priest";
    let pack = default_content_pack();
    let definition = pack
        .definition(pack.definition_id(priest).unwrap())
        .unwrap();
    let tokens = definition_tokens(definition, pack).unwrap();
    assert!(tokens.contains(&(
        TokenKind::Variant,
        name_value("TriggerCondition::GainsLife")
    )));

    let mut s = five_color_setup(&[priest, "Drogskol Reaver"]);
    s.force_permanent_on_battlefield(0, priest);
    let reaver = s.force_permanent_on_battlefield(0, "Drogskol Reaver");
    clear_summoning_sickness(&mut s, reaver);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    let opening = hand(&s, 0).len();
    attack_with(&mut s, reaver);
    for (hit, attacker, defender) in [(1, 23, 16), (2, 26, 12)] {
        pass_until(&mut s, ActionSpaceKind::OrderTriggers);
        assert_eq!(s.current_step(), StepKind::CombatDamage);
        pass_until(&mut s, ActionSpaceKind::Priority);
        let expected_step = if hit == 1 {
            StepKind::FirstStrikeCombatDamage
        } else {
            StepKind::CombatDamage
        };
        for seat in 0..2 {
            let obs = Observation::for_player(s.game(), PlayerId(seat));
            assert_eq!(obs.turn.step, expected_step);
            assert_eq!(obs.stack_objects.len(), 2);
            assert!(obs.stack_objects.iter().any(|object| object.description.as_deref() == Some("Marauding Blight-Priest — Whenever you gain life: each opponent loses 1 life")));
        }
        assert_eq!((s.life(0), s.life(1)), (attacker, defender + 1));
        resolve_top(&mut s);
        resolve_top(&mut s);
        assert!(s.game().state.stack_objects.is_empty());
        assert_eq!((s.life(0), s.life(1)), (attacker, defender));
        assert_eq!(hand(&s, 0).len(), opening + hit);
    }
}

#[test]
fn blight_priest_drains_once_for_an_amount_of_life_gained() {
    use crate::support::play::play_and_settle;
    let mut s = five_color_setup(&[
        "Marauding Blight-Priest",
        "Dazzling Angel",
        "Gray Ogre",
        "Fumigate",
    ]);
    let priest = s.force_permanent_on_battlefield(0, "Marauding Blight-Priest");
    until_end_of_turn(
        &mut s,
        priest,
        Modification::AddKeywords(Keywords::of(&[Keyword::Indestructible])),
    );
    s.force_permanent_on_battlefield(0, "Dazzling Angel");
    play_and_settle(&mut s, "Gray Ogre");
    s.assert_life(0, 21);
    s.assert_life(1, 19);
    for _ in 0..2 {
        s.force_permanent_on_battlefield(1, "Gray Ogre");
    }
    play_and_settle(&mut s, "Fumigate");
    s.assert_life(0, 25);
    s.assert_life(1, 18);
}

#[test]
fn blight_priest_counts_lifelink_sources_not_damage_recipients() {
    for split_damage in [false, true] {
        let s = crate::lifelink_combat(&["Marauding Blight-Priest"], split_damage);
        s.assert_life(0, 22);
        s.assert_life(1, if split_damage { 18 } else { 16 });
    }
}

#[test]
fn printed_creature_highborn_vampire() {
    crate::printed_creature_combat("Highborn Vampire", 4, 3, &[]);
}

#[test]
fn foundations_spell_broken_wings() {
    use managym::state::zone::ZoneType;
    crate::check_targeted_removal(
        "Broken Wings",
        "Serra Angel",
        "Gray Ogre",
        ZoneType::Graveyard,
    );
}

#[test]
fn foundations_5d_crawling_barrens() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::counters;
    use crate::support::play::{activate, choose_mode, pass_until, settle};
    use managym::agent::action::ActionSpaceKind;
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Crawling Barrens"]);
    let id = s.force_permanent_on_battlefield(0, "Crawling Barrens");
    s.set_player_mana_pool(0, "4");
    activate(&mut s, id, 0);
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert_eq!(counters(&s, id), 2);
    assert!(crate::support::inspect::mode_labels(&s)[0].contains("becomes a creature"));
    let mut decline = s.clone();
    choose_mode(&mut decline, 1);
    settle(&mut decline);
    assert!(!decline.game().characteristics(id).is_creature());
    choose_mode(&mut s, 0);
    settle(&mut s);
    let face = s.game().characteristics(id);
    assert!(face.is_creature() && face.has_subtype("Elemental"));
    assert_eq!(face.pt(), (2, 2));
    s.advance_to_active_step(1, StepKind::Main);
    assert!(!s.game().characteristics(id).is_creature());
    assert_eq!(counters(&s, id), 2);
}

#[test]
fn foundations_5f_spitfire_lagac() {
    use crate::support::inspect::library_card;
    use crate::support::play::{enter_and_settle, move_and_settle};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Spitfire Lagac"]);
    s.force_permanent_on_battlefield(0, "Spitfire Lagac");
    enter_and_settle(&mut s, "Forest");
    assert_eq!((s.life(0), s.life(1)), (20, 19));
    let theirs = library_card(&s, 1, "Forest");
    move_and_settle(&mut s, theirs, ZoneType::Battlefield);
    assert_eq!((s.life(0), s.life(1)), (20, 19));
}

#[test]
fn kicked_nullpriest_returns_only_creatures() {
    super::check_kicked_return("Nullpriest of Oblivion", "4BB", "Gray Ogre", "Sol Ring");
}

/// The counters stay; the animation is optional and lasts the turn, and a
/// Barrens that entered this turn can't attack (CR 302.6).
#[test]
fn crawling_barrens_keeps_its_counters_and_animates_only_when_chosen() {
    use crate::support::{
        game::response_priority_setup,
        inspect::{counters, permanent_of},
        play::{activate, choose_mode, enter_and_settle, pass_until, settle, spend_colorless},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};
    let mut s = response_priority_setup(&["Crawling Barrens"]);
    let object = enter_and_settle(&mut s, "Crawling Barrens");
    let barrens = permanent_of(&s, object).unwrap();
    assert!(crate::support::cards::offers_tap_for_mana(&mut s, barrens));
    activate(&mut s, barrens, 0);
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert_eq!(counters(&s, barrens), 2);
    assert!(!s.game().characteristics(barrens).is_creature());

    activate(&mut s, barrens, 0);
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    settle(&mut s);
    let view = s.game().characteristics(barrens);
    assert!(view.is_creature() && view.is_land() && view.has_subtype("Elemental"));
    assert_eq!(view.pt(), (4, 4));
    assert!(!crate::support::cards::offers_tap_for_mana(&mut s, barrens));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    assert_ne!(s.action_space().kind, ActionSpaceKind::DeclareAttacker);

    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(!s.game().characteristics(barrens).is_creature());
    assert_eq!(counters(&s, barrens), 4);
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "4");
    activate(&mut s, barrens, 0);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(s.game().characteristics(barrens).pt(), (6, 6));
}

#[test]
fn crawling_barrens_places_counters_before_animation_and_can_activate_again() {
    use crate::support::{
        game::response_priority_setup,
        inspect::{counters, permanent_named},
        play::{activate, choose_mode},
    };
    let mut s = response_priority_setup(&["Crawling Barrens", "Wildwood Scourge"]);
    let barrens = s.force_permanent_on_battlefield(0, "Crawling Barrens");
    cast(&mut s, "Wildwood Scourge");
    choose_mode(&mut s, 1);
    settle(&mut s);
    let hydra = permanent_named(&s, "Wildwood Scourge");
    for (mode, barrens_counters, hydra_counters) in [(0, 2, 1), (1, 4, 2)] {
        activate(&mut s, barrens, 0);
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, mode);
        settle(&mut s);
        assert_eq!(counters(&s, barrens), barrens_counters);
        assert_eq!(counters(&s, hydra), hydra_counters);
        assert_eq!(
            s.game().characteristics(barrens).pt(),
            (barrens_counters, barrens_counters)
        );
    }
}

#[test]
fn gnarlid_colony_kicker_counters_and_trample() {
    use crate::support::game::{five_color_setup, set_counters};
    use crate::support::inspect::{counters, keywords, permanent_of};
    use crate::support::play::{cast_card, choose, settle, spend_colorless};
    use managym::agent::action::Action;
    use managym::state::card::Keyword;
    use managym::state::permanent::CounterKind;

    for kicked in [false, true] {
        let mut s = five_color_setup(&["Gnarlid Colony", "Gray Ogre", "Hill Giant"]);
        let bare = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let countered = s.force_permanent_on_battlefield(0, "Hill Giant");
        set_counters(&mut s, countered, CounterKind::PlusOnePlusOne, 1);

        let card = crate::support::game::move_to_hand(&mut s, "Gnarlid Colony");
        cast_card(&mut s, card);
        if kicked {
            choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
        } else {
            choose(&mut s, |action| matches!(action, Action::Decline { .. }));
        }
        spend_colorless(&mut s);
        settle(&mut s);

        let colony = permanent_of(&s, card).unwrap();
        assert_eq!(counters(&s, colony), if kicked { 2 } else { 0 });
        assert_eq!(keywords(&s, colony).has(Keyword::Trample), kicked);
        assert!(keywords(&s, countered).has(Keyword::Trample));
        assert!(!keywords(&s, bare).has(Keyword::Trample));
    }
}

#[test]
fn felidar_retreat_landfall_creates_cat_beast_or_counters_and_vigilance() {
    use crate::support::{
        inspect::{counters, keywords, library_card},
        play::{choose_mode, move_and_settle},
    };
    use managym::state::{mana::Color, zone::ZoneType};

    let mut s = five_color_setup(&["Felidar Retreat"]);
    s.force_permanent_on_battlefield(0, "Felidar Retreat");
    let first_land = library_card(&s, 0, "Plains");
    crate::support::game::move_card(&mut s, first_land, ZoneType::Battlefield);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    settle(&mut s);
    let tokens = s.battlefield_permanents_named(0, "Cat Beast Token");
    assert_eq!(tokens.len(), 1);
    let token = tokens[0];
    let view = s.game().characteristics(token);
    assert_eq!(view.pt(), (2, 2));
    assert!(view.has_subtype("Cat") && view.has_subtype("Beast"));
    assert!(view.colors.contains(&Color::White));
    let second_land = library_card(&s, 0, "Plains");
    crate::support::game::move_card(&mut s, second_land, ZoneType::Battlefield);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert_eq!(counters(&s, token), 1);
    assert!(keywords(&s, token).has(Keyword::Vigilance));

    // Opponent's land does not trigger.
    let their_land = library_card(&s, 1, "Plains");
    move_and_settle(&mut s, their_land, ZoneType::Battlefield);
    assert_eq!(counters(&s, token), 1);
}

#[test]
fn felidar_retreat_grants_vigilance_without_counters_but_not_to_a_late_creature() {
    use crate::support::{
        game::move_card,
        inspect::{card_of, counters, keywords, library_card},
        play::choose_mode,
    };
    use managym::state::{
        card::ReplacementEffect, permanent::CounterKind, predicate::CardPredicate, zone::ZoneType,
    };
    let mut s = five_color_setup(&["Felidar Retreat", "Sol Ring", "Gray Ogre", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Felidar Retreat");
    let source = s.force_permanent_on_battlefield(0, "Sol Ring");
    let source = card_of(&s, source);
    s.game_mut().state[source]
        .replacement_effects
        .push(ReplacementEffect::ModifyCounters {
            controlled_by: managym::state::ability::Actor::You,
            effects_only: true,
            kind: Some(CounterKind::PlusOnePlusOne),
            predicate: CardPredicate::creature()
                .with(|fields| fields.named = Some("Gray Ogre".into())),
            multiplier: 0,
            additional: 0,
            who: managym::state::ability::Actor::AnyPlayer,
            divisor: 1,
            players: false,
        });
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let land = library_card(&s, 0, "Plains");
    move_card(&mut s, land, ZoneType::Battlefield);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 1);
    settle(&mut s);
    let late = s.force_permanent_on_battlefield(0, "Hill Giant");
    assert_eq!(counters(&s, ogre), 0);
    assert!(keywords(&s, ogre).has(Keyword::Vigilance));
    assert_eq!(counters(&s, late), 0);
    assert!(!keywords(&s, late).has(Keyword::Vigilance));
}

#[test]
fn cr_707_9d_glasspool_mimic_keeps_changeling() {
    use crate::support::{
        game::five_color_setup,
        inspect::{offered_targets, permanent_of},
        play::{cast, resolve_top, settle, spend_colorless},
    };
    use managym::state::subtype::CreatureTypes;

    let mut s = five_color_setup(&["Chameleon Colossus", "Glasspool Mimic"]);
    let colossus = s.force_permanent_on_battlefield(0, "Chameleon Colossus");
    let opposing = s.force_permanent_on_battlefield(1, "Chameleon Colossus");
    let mimic = cast(&mut s, "Glasspool Mimic");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(offered_targets(&s).contains(&Target::Permanent(colossus)));
    assert!(!offered_targets(&s).contains(&Target::Permanent(opposing)));
    assert!(s.choose_target(Target::Permanent(colossus)));
    settle(&mut s);
    let copy = permanent_of(&s, mimic).unwrap();
    let view = s.game().characteristics(copy);
    assert!(view.keywords.has(Keyword::Changeling));
    assert!(view.subtypes.iter().any(|name| name == "Rogue"));
    assert_eq!(view.creature_types, CreatureTypes::All);
}

/// Glasspool Mimic put onto the battlefield from hand, not cast, still
/// chooses its copy as it enters (CR 614.12). Howlpack Piper stands in for
/// Aether Vial.
#[test]
fn glasspool_mimic_put_onto_the_battlefield_enters_as_a_copy() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, force_new_card_in_hand},
        inspect::permanent_of,
        play::{activate, pass_until, select_card, settle, spend_colorless},
    };
    use managym::agent::action::ActionSpaceKind;

    let mut s = five_color_setup(&["Howlpack Piper", "Glasspool Mimic", "Runeclaw Bear"]);
    let piper = s.force_permanent_on_battlefield(0, "Howlpack Piper");
    clear_summoning_sickness(&mut s, piper);
    let bear = s.force_permanent_on_battlefield(0, "Runeclaw Bear");
    let mimic = force_new_card_in_hand(&mut s, 0, "Glasspool Mimic");
    activate(&mut s, piper, 0);
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, mimic);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(bear)));
    settle(&mut s);
    let copy = permanent_of(&s, mimic).expect("entered");
    assert_eq!(&*s.game().characteristics(copy).name, "Runeclaw Bear");
    assert_eq!(s.battlefield_permanents_named(0, "Runeclaw Bear").len(), 2);
}

// Release notes: fdn/kicker #3–5 (CR 702.33d, 707.10)
#[test]
fn gnarlid_colony_copies_its_kicker_on_the_stack_but_not_on_the_battlefield() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::{counters, now, permanent_of, top_spell},
        play::{cast_card, cast_clone_as, choose, resolve_top, settle, spend_colorless},
    };
    use managym::{
        agent::action::Action,
        state::{
            ability::{CopyTargets, Effect, ObjectSelector, TargetSpec},
            game_object::Target,
            zone::ZoneType,
        },
    };
    let mut s = five_color_setup(&["Gnarlid Colony", "Clone", "Counterspell"]);
    let uncast = move_to_hand(&mut s, "Gnarlid Colony");
    let uncast = crate::support::game::move_card(&mut s, uncast, ZoneType::Battlefield);
    assert_eq!(counters(&s, permanent_of(&s, uncast).unwrap()), 0);

    let colony = move_to_hand(&mut s, "Gnarlid Colony");
    let copy = move_to_hand(&mut s, "Counterspell");
    s.game_mut().state[copy].spell_effects = vec![Effect::CopySpell {
        what: ObjectSelector::target(TargetSpec::spell()),
        exceptions: vec![],
        targets: CopyTargets::MayChooseNew,
    }]
    .into();
    cast_card(&mut s, colony);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    spend_colorless(&mut s);
    cast_card(&mut s, copy);
    assert!(s.choose_target(Target::StackSpell(now(&s, colony))));
    resolve_top(&mut s);
    assert!(top_spell(&s).announced_costs.was_kicked());
    resolve_top(&mut s);
    let copy = s
        .battlefield_permanents_named(0, "Gnarlid Colony")
        .into_iter()
        .find(|&id| counters(&s, id) == 2)
        .expect("kicked spell copy resolved first");
    assert_eq!(
        s.game().state[crate::support::inspect::card_of(&s, copy)].kind(),
        managym::state::game_object::ObjectKind::Token
    );
    settle(&mut s);
    let original = permanent_of(&s, colony).unwrap();
    assert_eq!(counters(&s, original), 2);
    let clone = cast_clone_as(&mut s, original);
    assert_eq!(counters(&s, permanent_of(&s, clone).unwrap()), 0);
}

#[test]
fn glasspool_mana_value_tracks_the_face_in_use() {
    use crate::support::{
        game::{move_card, move_to_hand},
        inspect::{current_object, permanent_of},
        play::{cast_card, choose, spend_colorless},
    };
    use managym::{
        agent::action::Action,
        state::{card::SpellProfile, zone::ZoneType},
    };

    let mut s = five_color_setup(&["Glasspool Mimic"]);
    let card = move_to_hand(&mut s, "Glasspool Mimic");
    s.game_mut().scenario_refresh_priority().unwrap();
    let value = |s: &crate::support::game::Scenario| current_object(s, card).mana_value_with_x(0);
    assert_eq!(value(&s), 3);

    let mut front = s.clone();
    cast_card(&mut front, card);
    spend_colorless(&mut front);
    assert_eq!(value(&front), 3);
    settle(&mut front);
    assert_eq!(value(&front), 3);

    choose(
        &mut s,
        |a| matches!(a, Action::PlayLand { object, profile: SpellProfile::BackFace, .. } if *object == card),
    );
    assert!(permanent_of(&s, card).is_some());
    assert_eq!(current_object(&s, card).name, "Glasspool Shore");
    assert_eq!(value(&s), 0);

    for zone in [
        ZoneType::Hand,
        ZoneType::Graveyard,
        ZoneType::Exile,
        ZoneType::Library,
    ] {
        let mut returned = s.clone();
        move_card(&mut returned, card, zone);
        assert_eq!(
            current_object(&returned, card).name,
            "Glasspool Mimic",
            "{zone:?}"
        );
        assert_eq!(value(&returned), 3, "{zone:?}");
    }
}

#[test]
fn glasspool_chosen_name_matches_only_the_face_cast_or_played() {
    use crate::support::{
        game::{inject_ability, move_to_hand},
        inspect::card_of,
        play::{cast_card, choose, choose_entry_value, spend_colorless},
    };
    use managym::{
        agent::action::Action,
        state::{
            ability::{Actor, Effect, TriggerCondition, TriggeredAbility},
            card::SpellProfile,
            predicate::{CardPredicate, SourceRelation},
        },
    };

    let mut s = five_color_setup(&["Sorcerous Spyglass", "Glasspool Mimic"]);
    cast(&mut s, "Sorcerous Spyglass");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    for (name, choose_land) in [("Glasspool Mimic", false), ("Glasspool Shore", true)] {
        let mut s = s.clone();
        choose_entry_value(&mut s, name);
        let spyglass = s.battlefield_permanents_named(0, "Sorcerous Spyglass")[0];
        let source = card_of(&s, spyglass);
        let named = CardPredicate::default().with_source(SourceRelation::ChosenName);
        // Use the Spyglass's real name choice with both event predicates.
        // Their different life gains identify which face matched.
        for (condition, amount) in [
            (TriggerCondition::casts(Actor::You, named.clone()), 1),
            (TriggerCondition::plays_land(Actor::You, named), 2),
        ] {
            inject_ability(
                &mut s,
                source,
                TriggeredAbility {
                    condition,
                    intervening_if: None,
                    program: vec![Effect::gain_life(amount)].into(),
                },
            );
        }
        let spell = move_to_hand(&mut s, "Glasspool Mimic");
        let land = move_to_hand(&mut s, "Glasspool Mimic");
        cast_card(&mut s, spell);
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(s.life(0), if choose_land { 20 } else { 21 });
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::PlayLand { object, profile: SpellProfile::BackFace, .. } if *object == land),
        );
        settle(&mut s);
        assert_eq!(s.life(0), if choose_land { 22 } else { 21 });
    }
}

#[test]
fn glasspool_mimics_added_types_are_copiable() {
    use crate::support::{
        inspect::permanent_of,
        play::{cast_clone_as, spend_colorless},
    };

    let mut s = five_color_setup(&["Glasspool Mimic", "Hill Giant", "Clone"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let object = cast(&mut s, "Glasspool Mimic");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    let mimic = permanent_of(&s, object).unwrap();
    let clone = cast_clone_as(&mut s, mimic);
    let clone = permanent_of(&s, clone).unwrap();

    for id in [mimic, clone] {
        let view = s.game().characteristics(id);
        assert_eq!(view.name, "Hill Giant");
        assert!(view.has_subtype("Giant"));
        assert!(view.has_subtype("Rogue"));
        assert!(view.has_subtype("Shapeshifter"));
    }
}

#[test]
fn crucible_stormcaller_keeps_its_delayed_copy_after_it_leaves() {
    use crate::support::{
        game::move_card,
        play::{choose, pay_rest, target_opponent},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};

    for kicked in [false, true] {
        let mut s = five_color_setup(&["Sea Gate Stormcaller", "Lightning Bolt", "Divination"]);
        let source = cast(&mut s, "Sea Gate Stormcaller");
        choose(&mut s, |action| {
            if kicked {
                matches!(action, Action::PayCost { .. })
            } else {
                matches!(action, Action::Decline { .. })
            }
        });
        pay_rest(&mut s);
        resolve_top(&mut s);
        move_card(&mut s, source, ZoneType::Graveyard);
        settle(&mut s);

        // A three-mana, targetless spell leaves the one-shot trigger waiting.
        cast(&mut s, "Divination");
        pay_rest(&mut s);
        settle(&mut s);
        s.assert_life(1, 20);
        assert_eq!(s.game().state.delayed_triggers.len(), 1);
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        settle(&mut s);
        s.assert_life(1, if kicked { 11 } else { 14 });
        assert!(s.game().state.delayed_triggers.is_empty());
    }
}

#[test]
fn crucible_stormcaller_copies_a_targetless_spell_when_the_original_is_countered() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::zone_of,
        play::{cast_card, choose, pay_rest},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};

    let mut s = five_color_setup(&["Sea Gate Stormcaller", "Opt", "Counterspell"]);
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    cast(&mut s, "Sea Gate Stormcaller");
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    pay_rest(&mut s);
    settle(&mut s);
    let opt = cast(&mut s, "Opt");
    pay_rest(&mut s);
    s.pass_priority();
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(opt)));
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, opt), Some(ZoneType::Graveyard));
    let hand = s.zone_size(0, ZoneType::Hand);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// Omnath, Locus of Creation (CR 603.4, 608.2b): the landfall ability
/// counts resolutions, not triggers.
mod omnath_locus_of_creation {
    use crate::support::{
        game::{five_color_unfunded_setup, move_card, Scenario},
        inspect::library_card,
        play::{counter_stacked_ability, settle},
    };
    use managym::state::zone::ZoneType;

    /// Put a land onto the battlefield and leave its landfall trigger
    /// on the stack.
    fn land_until_stacked(s: &mut Scenario) {
        let id = library_card(s, 0, "Forest");
        move_card(s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        if !s.game().state.pending_triggers.is_empty() {
            s.pass_priority();
        }
    }

    fn land(s: &mut Scenario) {
        land_until_stacked(s);
        settle(s);
    }

    fn board() -> Scenario {
        let mut s = five_color_unfunded_setup(&["Omnath, Locus of Creation", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Omnath, Locus of Creation");
        s
    }

    fn pool(s: &Scenario) -> usize {
        s.game().state.players[0].mana_pool.total() as usize
    }

    #[test]
    fn landfall_scales_with_each_resolution_this_turn() {
        let mut s = board();
        land(&mut s);
        s.assert_life(0, 24);
        assert_eq!(pool(&s), 0);

        land(&mut s);
        s.assert_life(0, 24);
        assert_eq!(pool(&s), 4);

        land(&mut s);
        s.assert_life(1, 16);

        land(&mut s);
        s.assert_life(0, 24);
        s.assert_life(1, 16);
        assert_eq!(pool(&s), 4, "the fourth landfall does nothing");
    }

    #[test]
    fn a_countered_trigger_does_not_count_as_a_resolution() {
        let mut s = board();
        land_until_stacked(&mut s);
        counter_stacked_ability(&mut s);
        s.assert_life(0, 20);
        land(&mut s);
        s.assert_life(0, 24);
    }

    #[test]
    fn third_landfall_damages_opponent_and_planeswalker_in_one_batch() {
        use crate::support::{game::until_end_of_turn, inspect::counters_of};
        use managym::state::{
            card::{Keyword, Keywords},
            effect::Modification,
            permanent::CounterKind,
        };

        let mut s = five_color_unfunded_setup(&[
            "Omnath, Locus of Creation",
            "Ajani's Pridemate",
            "Chandra, Flameshaper",
        ]);
        let omnath = s.force_permanent_on_battlefield(0, "Omnath, Locus of Creation");
        // Resolve the first two landfalls before Pridemate enters so only the
        // third landfall's lifelink lifegain can trigger Pridemate.
        land(&mut s);
        land(&mut s);
        let chandra = s.force_permanent_on_battlefield(1, "Chandra, Flameshaper");
        s.game_mut().state.permanents[chandra]
            .as_mut()
            .unwrap()
            .change_counters(CounterKind::Loyalty, 6);
        let pridemate = s.force_permanent_on_battlefield(0, "Ajani's Pridemate");
        until_end_of_turn(
            &mut s,
            omnath,
            Modification::AddKeywords(Keywords::of(&[Keyword::Lifelink])),
        );

        land(&mut s);
        s.assert_life(1, 16);
        assert_eq!(counters_of(&s, chandra, CounterKind::Loyalty), 2);
        s.assert_life(0, 32);
        assert_eq!(
            counters_of(&s, pridemate, CounterKind::PlusOnePlusOne),
            1,
            "CR 120.4: opponent and planeswalker damage happen in one simultaneous batch"
        );
    }
}

/// Luminarch Aspirant: a counter on a creature you control each combat.
mod luminarch_aspirant {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters_of, permanent_named},
        play::{enter_and_settle, settle},
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};

    #[test]
    fn puts_a_counter_on_itself_at_the_beginning_of_combat() {
        let mut s = five_color_setup(&["Luminarch Aspirant"]);
        enter_and_settle(&mut s, "Luminarch Aspirant");
        let aspirant = permanent_named(&s, "Luminarch Aspirant");
        s.advance_to_step(StepKind::BeginningOfCombat);
        settle(&mut s);
        assert_eq!(counters_of(&s, aspirant, CounterKind::PlusOnePlusOne), 1);
    }
}

mod skyclave_apparition {
    use crate::support::{
        game::five_color_setup,
        play::{bolt, enter_until_target, settle},
    };
    use managym::state::game_object::Target;

    /// Exiles a cheap nontoken permanent; when the Apparition leaves, its
    /// owner gets an X/X Illusion with X the exiled card's mana value, and the
    /// card stays exiled.
    #[test]
    fn leaving_gives_the_owner_an_illusion_of_the_exiled_cards_value() {
        let mut s = five_color_setup(&[
            "Skyclave Apparition",
            "Gray Ogre",
            "Craw Wurm",
            "Lightning Bolt",
        ]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        enter_until_target(&mut s, "Skyclave Apparition");
        assert!(!s.choose_target(Target::Permanent(wurm)));
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        let app = s.battlefield_permanents_named(0, "Skyclave Apparition")[0];
        bolt(&mut s, app);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        let illusions = s.battlefield_permanents_named(1, "Illusion Token");
        assert_eq!(illusions.len(), 1);
        let (p, t) = s.game().characteristics(illusions[0]).pt();
        assert_eq!((p, t), (3, 3));
    }

    /// Ruling 2020-09-25: if the Apparition leaves before its first ability
    /// resolves, that ability still exiles its target and, with nothing yet
    /// exiled when it left, nobody gets an Illusion.
    #[test]
    fn leaving_before_the_exile_resolves_still_exiles_and_makes_no_illusion() {
        let mut s = five_color_setup(&["Skyclave Apparition", "Gray Ogre", "Lightning Bolt"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        enter_until_target(&mut s, "Skyclave Apparition");
        assert!(s.choose_target(Target::Permanent(ogre)));
        let app = s.battlefield_permanents_named(0, "Skyclave Apparition")[0];
        let card = crate::support::inspect::card_of(&s, app);
        crate::support::game::move_card(&mut s, card, managym::state::zone::ZoneType::Graveyard);
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Skyclave Apparition")
            .is_empty());
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        assert!(s
            .battlefield_permanents_named(1, "Illusion Token")
            .is_empty());
        assert!(s
            .battlefield_permanents_named(0, "Illusion Token")
            .is_empty());
    }
}

mod thieving_skydiver {
    use super::*;
    use crate::support::{
        game::{animate, enter_battlefield, five_color_unfunded_setup, move_card, Scenario},
        inspect::{card_of, permanent, permanent_named, top_spell},
        play::{cast_clone_as, choose, choose_mode, copy_creature_spell, spend_colorless},
    };
    use managym::{
        agent::action::Action,
        state::{card::CardType, game_object::AttachmentTarget, zone::ZoneType},
    };

    const DIVER: &str = "Thieving Skydiver";

    fn kick(s: &mut Scenario, x: usize) {
        choose(s, |a| matches!(a, Action::PayCost { .. }));
        assert!(!s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::ChooseMode { mode: 0, .. })));
        choose_mode(s, x);
        spend_colorless(s);
        let spell = top_spell(s);
        assert!(spell.announced_costs.was_kicked());
        assert_eq!(spell.x as usize, x);
        assert_eq!(s.game().state[spell.object].mana_value_with_x(spell.x), 2);
    }

    #[test]
    fn kicker_is_optional_and_requires_one_extra_mana() {
        for (pool, kicked) in [("1U", false), ("2U", false), ("2U", true)] {
            let mut s = five_color_unfunded_setup(&[DIVER, "Sol Ring"]);
            if !kicked {
                s.force_permanent_on_battlefield(1, "Sol Ring");
            }
            s.set_player_mana_pool(0, pool);
            cast(&mut s, DIVER);
            if kicked {
                kick(&mut s, 1);
            } else {
                if pool == "2U" {
                    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
                }
                spend_colorless(&mut s);
                assert!(!top_spell(&s).announced_costs.was_kicked());
            }
            resolve_top(&mut s);
            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
            assert!(s.game().state.stack_objects.is_empty());
            assert_eq!(s.battlefield_permanents_named(0, DIVER).len(), 1);
        }
    }

    #[test]
    fn kicker_survives_a_discount_or_a_waived_base_cost() {
        for (source, pool) in [("The Water Crystal", "1U"), ("Omniscience", "1")] {
            let mut s = five_color_unfunded_setup(&[DIVER, source, "Sol Ring"]);
            s.force_permanent_on_battlefield(0, source);
            let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
            s.set_player_mana_pool(0, pool);
            cast(&mut s, DIVER);
            kick(&mut s, 1);
            resolve_top(&mut s);
            assert!(s.choose_target(Target::Permanent(ring)));
            settle(&mut s);
            assert_eq!(permanent(&s, ring).controller, PlayerId(0));
        }
    }

    #[test]
    fn theft_checks_targets_twice_and_attaches_only_when_legal() {
        for case in [
            "own",
            "steal",
            "left",
            "animated",
            "lost type",
            "too expensive",
        ] {
            let mut s = five_color_setup(&[
                DIVER,
                "Swiftfoot Boots",
                "Sol Ring",
                "Chromatic Lantern",
                "Mox Opal",
                "Gray Ogre",
            ]);
            let boots =
                s.force_permanent_on_battlefield(usize::from(case != "own"), "Swiftfoot Boots");
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let host = AttachmentTarget::Permanent(card_of(&s, ogre));
            if case != "animated" {
                s.game_mut().state.permanents[boots]
                    .as_mut()
                    .unwrap()
                    .attached_to = Some(host);
            }
            let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
            let mox = s.force_permanent_on_battlefield(1, "Mox Opal");
            let lantern = s.force_permanent_on_battlefield(1, "Chromatic Lantern");
            cast(&mut s, DIVER);
            kick(&mut s, 2);
            resolve_top(&mut s);
            let targets = offered_targets(&s);
            for id in [mox, ring, boots] {
                assert!(targets.contains(&Target::Permanent(id)));
            }
            assert!(!targets.contains(&Target::Permanent(lantern)));
            assert!(s.choose_target(Target::Permanent(boots)));
            let diver = card_of(&s, permanent_named(&s, DIVER));
            match case {
                "left" => {
                    move_card(&mut s, diver, ZoneType::Graveyard);
                }
                "animated" => {
                    animate(&mut s, boots);
                    until_end_of_turn(
                        &mut s,
                        boots,
                        Modification::ModifyPt {
                            power: 1,
                            toughness: 1,
                        },
                    );
                }
                "too expensive" => {
                    let card = card_of(&s, boots);
                    s.game_mut().state[card].mana_cost =
                        Some(managym::state::mana::ManaCost::parse("{3}"));
                }
                "lost type" => until_end_of_turn(
                    &mut s,
                    boots,
                    Modification::SetTypes {
                        types: vec![CardType::Enchantment],
                        subtypes: vec![],
                    },
                ),
                _ => {}
            }
            settle(&mut s);
            assert_eq!(
                permanent(&s, boots).controller == PlayerId(0),
                !matches!(case, "lost type" | "too expensive"),
                "{case}"
            );
            let expected = match case {
                "left" | "too expensive" => Some(host),
                "animated" | "lost type" => None,
                _ => Some(AttachmentTarget::Permanent(diver)),
            };
            assert_eq!(permanent(&s, boots).attached_to, expected, "{case}");
        }
    }

    #[test]
    fn only_spell_copies_keep_kicker_and_x() {
        let mut s = five_color_setup(&[
            DIVER,
            "Sol Ring",
            "Swiftfoot Boots",
            "Clone",
            "Choreographed Sparks",
        ]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let boots = s.force_permanent_on_battlefield(1, "Swiftfoot Boots");
        let spell = cast(&mut s, DIVER);
        kick(&mut s, 1);
        copy_creature_spell(&mut s, spell);
        for _ in 0..2 {
            resolve_top(&mut s);
            assert!(!offered_targets(&s).contains(&Target::Permanent(boots)));
            assert!(s.choose_target(Target::Permanent(ring)));
            resolve_top(&mut s);
        }
        assert_eq!(permanent(&s, ring).controller, PlayerId(0));
        assert!(permanent(&s, ring).attached_to.is_none());
        let diver = permanent_named(&s, DIVER);
        cast_clone_as(&mut s, diver);
        enter_battlefield(&mut s, DIVER);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert!(s.game().state.stack_objects.is_empty());
        assert_eq!(
            s.battlefield_permanents_named(1, "Swiftfoot Boots"),
            [boots]
        );
    }
}

/// Bloodchief's Thirst destroys a creature or planeswalker with mana value 2
/// or less; kicked (CR 702.33a), any creature or planeswalker instead.
#[test]
fn bloodchiefs_thirst_widens_its_target_clause_only_when_kicked() {
    use crate::support::inspect::{card_of, zone_of};
    use managym::agent::action::ActionType;
    use managym::state::zone::ZoneType;
    for kicked in [false, true] {
        let mut s = five_color_setup(&["Bloodchief's Thirst", "Savannah Lions", "Siege Rhino"]);
        let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
        let rhino = s.force_permanent_on_battlefield(1, "Siege Rhino");
        let (lions_card, rhino_card) = (card_of(&s, lions), card_of(&s, rhino));
        cast(&mut s, "Bloodchief's Thirst");
        assert!(s.take_action_by_type(if kicked {
            ActionType::PayCost
        } else {
            ActionType::DeclineChoice
        }));
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Permanent(lions)));
        assert_eq!(offered.contains(&Target::Permanent(rhino)), kicked);
        assert!(s.choose_target(Target::Permanent(lions)));
        settle(&mut s);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, lions_card), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, rhino_card), Some(ZoneType::Battlefield));
    }
}

fn archon_bolt(
    s: &mut crate::support::game::Scenario,
    player: usize,
    target: usize,
) -> managym::state::game_object::ObjectId {
    let card = crate::support::game::force_new_card_in_hand(s, player, "Lightning Bolt");
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::cast_card(s, card);
    assert!(s.choose_target(Target::Player(PlayerId(target))));
    settle(s);
    card
}

fn archon_can_cast(s: &mut crate::support::game::Scenario, player: usize) -> bool {
    let card = crate::support::game::force_new_card_in_hand(s, player, "Lightning Bolt");
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::inspect::can_cast(s, card)
}

/// Each player gets one spell each turn, counted separately.
#[test]
fn archon_of_emeria_limits_each_player_to_one_spell_each_turn() {
    let mut s = five_color_setup(&["Archon of Emeria", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Archon of Emeria");
    assert!(archon_can_cast(&mut s, 0));
    archon_bolt(&mut s, 0, 1);
    assert!(!archon_can_cast(&mut s, 0), "a second spell is barred");
    s.pass_priority();
    assert!(archon_can_cast(&mut s, 1), "the opponent has their own");
    archon_bolt(&mut s, 1, 0);
    assert!(!archon_can_cast(&mut s, 1));
}

/// Ruling: spells cast earlier in the turn count, as does Archon itself.
#[test]
fn archon_of_emeria_counts_spells_cast_before_it_and_itself() {
    let mut s = five_color_setup(&["Archon of Emeria", "Lightning Bolt"]);
    archon_bolt(&mut s, 0, 1);
    s.force_permanent_on_battlefield(0, "Archon of Emeria");
    assert!(!archon_can_cast(&mut s, 0));

    let mut s = five_color_setup(&["Archon of Emeria", "Lightning Bolt"]);
    let archon = crate::support::game::force_new_card_in_hand(&mut s, 0, "Archon of Emeria");
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::cast_card(&mut s, archon);
    settle(&mut s);
    assert!(
        !archon_can_cast(&mut s, 0),
        "casting Archon was the one spell"
    );
}

/// Ruling: a countered spell was still cast and counts.
#[test]
fn archon_of_emeria_counts_a_countered_spell() {
    let mut s = five_color_setup(&["Archon of Emeria", "Lightning Bolt", "Cancel"]);
    s.force_permanent_on_battlefield(0, "Archon of Emeria");
    let bolt = crate::support::game::force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    let cancel = crate::support::game::force_new_card_in_hand(&mut s, 1, "Cancel");
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    s.pass_priority();
    crate::support::play::cast_card(&mut s, cancel);
    settle(&mut s);
    s.assert_life(1, 20);
    assert!(!archon_can_cast(&mut s, 0));
}

/// Opponents' nonbasic lands enter tapped; their basics and your own
/// nonbasics enter untapped.
#[test]
fn archon_of_emeria_taps_only_opposing_nonbasic_lands() {
    use crate::support::{inspect::tapped, play::play_land_as};
    let mut s = five_color_setup(&["Archon of Emeria", "Mishra's Workshop", "Plains"]);
    s.force_permanent_on_battlefield(0, "Archon of Emeria");
    let own = play_land_as(&mut s, 0, "Mishra's Workshop");
    assert!(!tapped(&s, own), "your own nonbasic land");
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    let basic = play_land_as(&mut s, 1, "Plains");
    assert!(!tapped(&s, basic), "their basic land");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    let nonbasic = play_land_as(&mut s, 1, "Mishra's Workshop");
    assert!(tapped(&s, nonbasic), "their nonbasic land enters tapped");
}

/// Ruling: a land that would enter untapped because a condition is met still
/// enters tapped under Archon of Emeria.
#[test]
fn archon_of_emeria_taps_a_conditional_land_even_when_its_condition_is_met() {
    use crate::support::{inspect::tapped, play::play_land_as};
    let mut s = five_color_setup(&["Archon of Emeria", "Country Roads", "Smuggler's Copter"]);
    s.force_permanent_on_battlefield(0, "Archon of Emeria");
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    s.force_permanent_on_battlefield(1, "Smuggler's Copter");
    let land = play_land_as(&mut s, 1, "Country Roads");
    assert!(tapped(&s, land));
}

/// CR 712.12: Brightclimb Pathway offers both land faces from hand; the back
/// enters as Grimclimb Pathway and taps for {B}.
#[test]
fn brightclimb_pathway_offers_both_faces_and_the_back_taps_for_black() {
    use crate::support::{game::move_to_hand, inspect::permanent_of, play::choose};
    use managym::agent::action::Action;
    use managym::state::card::SpellProfile;

    for (profile, name) in [
        (SpellProfile::Front, "Brightclimb Pathway"),
        (SpellProfile::BackFace, "Grimclimb Pathway"),
    ] {
        let mut s = five_color_setup(&["Brightclimb Pathway"]);
        let card = move_to_hand(&mut s, "Brightclimb Pathway");
        s.game_mut().scenario_refresh_priority().unwrap();
        let faces: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::PlayLand {
                    object, profile, ..
                } if *object == card => Some(*profile),
                _ => None,
            })
            .collect();
        assert_eq!(faces, vec![SpellProfile::Front, SpellProfile::BackFace]);
        choose(
            &mut s,
            |a| matches!(a, Action::PlayLand { object, profile: p, .. } if *object == card && *p == profile),
        );
        let land = permanent_of(&s, card).unwrap();
        assert_eq!(s.game().characteristics(land).name, name);
    }
}

/// Maul of the Skyclaves: attaches itself on entry for free; +2/+2 flying and
/// first strike.
#[test]
fn maul_of_the_skyclaves_attaches_on_entry() {
    use crate::support::{inspect::keywords, play::enter_and_settle};
    let mut s = five_color_setup(&["Maul of the Skyclaves", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::play::enter_until_target(&mut s, "Maul of the Skyclaves");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 4));
    assert!(keywords(&s, ogre).has(Keyword::Flying));
    assert!(keywords(&s, ogre).has(Keyword::FirstStrike));
    let _ = enter_and_settle;
}

/// Scourge of the Skyclaves' power and toughness are 20 minus the highest
/// life total among players, so it dies on entering when anyone has 21+.
#[test]
fn scourge_of_the_skyclaves_tracks_the_highest_life_total() {
    use crate::support::game::{five_color_setup, move_to_hand};
    use crate::support::inspect::{observed, permanent_of};
    use crate::support::play::{cast_card, choose, settle, spend_colorless};
    use managym::agent::action::Action;

    for (mine, theirs, expected) in [(14, 8, Some(6)), (8, 14, Some(6)), (21, 5, None)] {
        let mut s = five_color_setup(&["Scourge of the Skyclaves"]);
        s.game_mut().scenario_set_life(PlayerId(0), mine);
        s.game_mut().scenario_set_life(PlayerId(1), theirs);
        let card = move_to_hand(&mut s, "Scourge of the Skyclaves");
        cast_card(&mut s, card);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        spend_colorless(&mut s);
        settle(&mut s);
        match expected {
            Some(size) => {
                let scourge = permanent_of(&s, card).expect("Scourge entered");
                let row = observed(&s, scourge);
                assert_eq!((row.power, row.toughness), (size, size));
            }
            None => assert!(permanent_of(&s, card).is_none(), "negative toughness dies"),
        }
    }
}

/// The kicked cast trigger resolves before the spell, halving every life
/// total (rounded up) so Scourge enters as a live 10/10 instead of dying at
/// 20 life.
#[test]
fn scourge_of_the_skyclaves_kicked_trigger_resolves_before_the_spell() {
    use crate::support::game::{five_color_setup, move_to_hand};
    use crate::support::inspect::{observed, permanent_of};
    use crate::support::play::{cast_card, choose, settle, spend_colorless};
    use managym::agent::action::Action;

    for (mine, theirs, left_mine, left_theirs, size) in [(20, 20, 10, 10, 10), (19, 20, 9, 10, 10)]
    {
        let mut s = five_color_setup(&["Scourge of the Skyclaves"]);
        s.game_mut().scenario_set_life(PlayerId(0), mine);
        s.game_mut().scenario_set_life(PlayerId(1), theirs);
        let card = move_to_hand(&mut s, "Scourge of the Skyclaves");
        cast_card(&mut s, card);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        spend_colorless(&mut s);
        settle(&mut s);
        s.assert_life(0, left_mine);
        s.assert_life(1, left_theirs);
        let scourge = permanent_of(&s, card).expect("Scourge survived entering");
        let row = observed(&s, scourge);
        assert_eq!((row.power, row.toughness), (size, size));
    }
}

/// Inscription of Abundance: kicked, choose any number of modes instead of one
/// (CR 702.33a, 700.2).
mod inscription_of_abundance {
    use crate::support::{
        game::{five_color_setup, move_to_hand, Scenario},
        play::{cast_card, choose, choose_mode, settle, spend_colorless},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{
            game_object::{PermanentId, Target},
            permanent::CounterKind,
        },
    };

    fn start(kicked: bool) -> (Scenario, PermanentId, PermanentId) {
        let mut s = five_color_setup(&["Inscription of Abundance", "Gray Ogre", "Hill Giant"]);
        let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = move_to_hand(&mut s, "Inscription of Abundance");
        cast_card(&mut s, card);
        if kicked {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        } else {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        (s, mine, theirs)
    }

    #[test]
    fn unkicked_chooses_exactly_one_mode() {
        let (mut s, mine, _) = start(false);
        choose_mode(&mut s, 0);
        assert_ne!(
            s.action_space().kind,
            ActionSpaceKind::Modal,
            "no second pick or decline"
        );
        assert!(s.choose_target(Target::Permanent(mine)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(
            crate::support::inspect::counters_of(&s, mine, CounterKind::PlusOnePlusOne),
            2
        );
    }

    #[test]
    fn kicked_may_choose_counters_and_life_but_not_repeat_a_mode() {
        let (mut s, mine, _) = start(true);
        let life = s.life(0);
        choose_mode(&mut s, 0);
        // Declining is offered after one mode; the same mode is not.
        assert!(s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::Decline { .. })));
        assert!(!s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::ChooseMode { mode: 0, .. })));
        choose_mode(&mut s, 1);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        assert!(s.choose_target(Target::Permanent(mine)));
        assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(0))));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(
            crate::support::inspect::counters_of(&s, mine, CounterKind::PlusOnePlusOne),
            2
        );
        // Counters resolve first (printed order): the Giant is 5/5 when X is read.
        assert_eq!(s.life(0), life + 5);
    }

    #[test]
    fn kicked_may_choose_no_mode() {
        let (mut s, _, _) = start(true);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    }

    fn pass_to_resolution(s: &mut Scenario) {
        crate::support::play::resolve_top(s);
    }

    /// Ruling 2020-09-25: with either target of the damage mode illegal, no
    /// creature deals or is dealt damage.
    #[test]
    fn the_damage_mode_does_nothing_when_a_target_is_illegal() {
        use crate::support::{
            game::move_card,
            inspect::{card_of, permanent},
        };
        let (mut s, mine, theirs) = start(false);
        let theirs_card = card_of(&s, theirs);
        choose_mode(&mut s, 2);
        assert!(s.choose_target(Target::Permanent(mine)));
        assert!(s.choose_target(Target::Permanent(theirs)));
        spend_colorless(&mut s);
        move_card(&mut s, theirs_card, managym::state::zone::ZoneType::Hand);
        pass_to_resolution(&mut s);
        assert_eq!(permanent(&s, mine).damage, 0);
    }

    /// Ruling 2020-09-25: other targets are still affected when one is illegal.
    #[test]
    fn other_modes_still_resolve_when_a_target_is_illegal() {
        use crate::support::{game::move_card, inspect::card_of};
        let (mut s, mine, theirs) = start(true);
        let life = s.life(0);
        let theirs_card = card_of(&s, theirs);
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 1);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        assert!(s.choose_target(Target::Permanent(theirs)));
        assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(0))));
        spend_colorless(&mut s);
        move_card(&mut s, theirs_card, managym::state::zone::ZoneType::Hand);
        pass_to_resolution(&mut s);
        // Hill Giant (3 power) is still the greatest power among our creatures.
        assert_eq!(s.life(0), life + 3);
        let _ = mine;
    }

    /// Ruling 2020-09-25: with every creature's power negative, no life changes.
    #[test]
    fn no_life_changes_when_every_creature_has_negative_power() {
        use crate::support::game::until_end_of_turn;
        use managym::state::effect::Modification;
        let (mut s, mine, _) = start(true);
        until_end_of_turn(&mut s, mine, Modification::pump(-5, 0));
        let life = s.life(0);
        choose_mode(&mut s, 1);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(0))));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(s.life(0), life);
    }
}

/// Spikefield Hazard pings any target; a permanent it damaged is exiled if it
/// would die this turn, while an undamaged one goes to the graveyard.
#[test]
fn spikefield_hazard_exiles_only_what_it_damaged() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{card_of, zone_of},
        play::cast_card,
    };
    use managym::state::zone::ZoneType;
    for damaged in [false, true] {
        let mut s =
            five_color_unfunded_setup(&["Spikefield Hazard", "Gray Ogre", "Lightning Bolt"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = card_of(&s, ogre);
        if damaged {
            s.set_player_mana_pool(0, "R");
            let hazard =
                crate::support::game::force_new_card_in_hand(&mut s, 0, "Spikefield Hazard");
            cast_card(&mut s, hazard);
            assert!(s.choose_target(Target::Permanent(ogre)));
            settle(&mut s);
        }
        s.set_player_mana_pool(0, "R");
        let bolt = crate::support::game::force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        let want = if damaged {
            ZoneType::Exile
        } else {
            ZoneType::Graveyard
        };
        assert_eq!(zone_of(&s, card), Some(want));
    }
}

#[test]
fn spikefield_hazard_can_target_a_player() {
    let mut s = five_color_setup(&["Spikefield Hazard"]);
    cast(&mut s, "Spikefield Hazard");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    crate::support::play::spend_colorless(&mut s);
    settle(&mut s);
    s.assert_life(1, 19);
}

/// CR 712.12: Riverglide Pathway offers both land faces; the back taps for {R}.
#[test]
fn riverglide_pathway_offers_both_faces_and_the_back_is_lavaglide() {
    use crate::support::{game::move_to_hand, inspect::permanent_of, play::choose};
    use managym::agent::action::Action;
    use managym::state::card::SpellProfile;
    for (profile, name) in [
        (SpellProfile::Front, "Riverglide Pathway"),
        (SpellProfile::BackFace, "Lavaglide Pathway"),
    ] {
        let mut s = five_color_setup(&["Riverglide Pathway"]);
        let card = move_to_hand(&mut s, "Riverglide Pathway");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::PlayLand { object, profile: p, .. } if *object == card && *p == profile),
        );
        let land = permanent_of(&s, card).unwrap();
        assert_eq!(s.game().characteristics(land).name, name);
    }
}

/// Cast Shatterskull Smashing with `x`, targeting two Gray Ogres, then assign
/// `first` of the divided damage to the first (CR 601.2d).
fn shatterskull_dividing(
    x: usize,
    first: usize,
) -> (
    crate::support::game::Scenario,
    [managym::state::game_object::PermanentId; 2],
) {
    use crate::support::play::{cast_owned, choose_mode};
    let mut s = five_color_setup(&["Shatterskull Smashing", "Gray Ogre"]);
    let ogres = [
        s.force_permanent_on_battlefield(1, "Gray Ogre"),
        s.force_permanent_on_battlefield(1, "Gray Ogre"),
    ];
    s.set_player_mana_pool(0, &format!("{}RR", "R".repeat(x)));
    cast_owned(&mut s, "Shatterskull Smashing");
    choose_mode(&mut s, x);
    for ogre in ogres {
        assert!(s.choose_target(Target::Permanent(ogre)));
    }
    choose_mode(&mut s, first);
    (s, ogres)
}

/// CR 107.3a, 601.2d: X below 6 divides X; at 6 or more it divides twice X, so
/// the split is free (7 and 5), not a doubled even split (ruling 2020-09-25).
#[test]
fn shatterskull_smashing_divides_x_or_twice_x_at_six() {
    for (x, first, total) in [(5, 3, 5), (6, 7, 12), (6, 11, 12)] {
        let (mut s, ogres) = shatterskull_dividing(x, first);
        settle(&mut s);
        let left: Vec<_> = ogres
            .iter()
            .map(|ogre| s.game().state.permanents[*ogre].is_some())
            .collect();
        // Gray Ogre is 2/2: any share of 2 or more kills it.
        let want = [first < 2, total - first < 2];
        assert_eq!(left, want, "x={x} first={first}");
    }
}

/// X = 0 casts with no targets at all (up to two targets, damage divided among zero).
#[test]
fn shatterskull_smashing_with_x_zero_needs_no_target() {
    use crate::support::play::{cast_owned, choose_mode};
    let mut s = five_color_setup(&["Shatterskull Smashing", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "RR");
    cast_owned(&mut s, "Shatterskull Smashing");
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_some());
    assert!(s.game().state.stack_objects.is_empty());
}

/// CR 608.2b: the announced division stands when a target becomes illegal;
/// the other target takes only its own share.
#[test]
fn shatterskull_smashing_keeps_its_division_when_a_target_leaves() {
    use crate::support::{game::move_card, inspect::card_of};
    use managym::state::zone::ZoneType;
    let (mut s, ogres) = shatterskull_dividing(6, 7);
    let gone = card_of(&s, ogres[1]);
    move_card(&mut s, gone, ZoneType::Graveyard);
    settle(&mut s);
    assert!(s.game().state.permanents[ogres[0]].is_none());
}

/// The back face is a land that taps for {R}; paying 3 life as it enters
/// keeps it untapped, declining enters it tapped (CR 712.12, 614.12).
#[test]
fn shatterskull_the_hammer_pass_enters_untapped_only_for_three_life() {
    use crate::support::{
        game::move_to_hand,
        inspect::permanent_named,
        play::{choose, pay_or_decline},
    };
    use managym::agent::action::Action;
    use managym::state::card::SpellProfile;
    for paid in [true, false] {
        let mut s = five_color_setup(&["Shatterskull Smashing"]);
        let card = move_to_hand(&mut s, "Shatterskull Smashing");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::PlayLand { object, profile, .. } if *object == card && *profile == SpellProfile::BackFace),
        );
        pay_or_decline(&mut s, paid);
        let land = permanent_named(&s, "Shatterskull, the Hammer Pass");
        assert_eq!(s.life(0), if paid { 17 } else { 20 });
        assert_eq!(
            s.game().state.permanents[land].as_ref().unwrap().tapped,
            !paid
        );
    }
}

/// Cleansing Wildfire destroys a land, lets its controller fetch a tapped
/// basic, and draws you a card.
#[test]
fn cleansing_wildfire_replaces_the_land_and_draws() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, pay_rest, settle_answering_may},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Cleansing Wildfire"]);
    let land = s.force_permanent_on_battlefield(1, "Forest");
    let before = s.battlefield_permanents_named(1, "Forest").len();
    let hand = s.zone_size(0, ZoneType::Hand);
    cast(&mut s, "Cleansing Wildfire");
    assert!(s.choose_target(Target::Permanent(land)));
    pay_rest(&mut s);
    settle_answering_may(&mut s, true);
    assert!(s.game().state.permanents[land].is_none());
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert!(s.battlefield_permanents_named(1, "Forest").len() >= before - 1);
}

/// Beyeen Veil shrinks only creatures the opponent controls by 2 power.
#[test]
fn beyeen_veil_gives_opposing_creatures_minus_two_power() {
    use crate::support::{
        game::five_color_setup,
        inspect::pt_modifications,
        play::{cast, pay_rest, settle},
    };
    let mut s = five_color_setup(&["Beyeen Veil", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Beyeen Veil");
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(pt_modifications(&s, theirs), (-2, 0));
    assert_eq!(pt_modifications(&s, mine), (0, 0));
}

/// Emeria's Call makes two Angel Warriors; only the non-Angels already in
/// play gain indestructible.
#[test]
fn emerias_call_protects_non_angels_only() {
    use crate::support::{
        game::five_color_setup,
        inspect::keywords,
        play::{cast, pay_rest, settle},
    };
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Emeria's Call", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "4WWW");
    cast(&mut s, "Emeria's Call");
    pay_rest(&mut s);
    settle(&mut s);
    assert!(keywords(&s, ogre).has(Keyword::Indestructible));
    assert!(!keywords(&s, theirs).has(Keyword::Indestructible));
    let angels = s.battlefield_permanents_named(0, "Angel Warrior Token");
    assert_eq!(angels.len(), 2);
    for angel in angels {
        assert!(keywords(&s, angel).has(Keyword::Flying));
        assert!(!keywords(&s, angel).has(Keyword::Vigilance));
        assert!(!keywords(&s, angel).has(Keyword::Indestructible));
    }
}

/// Ruling 2020-09-25: an indestructible target still draws and fetches; an
/// illegal target makes the spell do nothing.
#[test]
fn cleansing_wildfire_needs_a_legal_target_but_not_a_destroyed_one() {
    use crate::support::{
        game::{five_color_setup, move_card, until_end_of_turn},
        inspect::card_of,
        play::{cast, pay_rest, settle_answering_may},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Cleansing Wildfire"]);
    let land = s.force_permanent_on_battlefield(1, "Forest");
    until_end_of_turn(
        &mut s,
        land,
        Modification::AddKeywords(Keywords::of(&[Keyword::Indestructible])),
    );
    let (before, hand) = (
        s.zone_size(1, ZoneType::Battlefield),
        s.zone_size(0, ZoneType::Hand),
    );
    cast(&mut s, "Cleansing Wildfire");
    assert!(s.choose_target(Target::Permanent(land)));
    pay_rest(&mut s);
    settle_answering_may(&mut s, true);
    assert!(s.game().state.permanents[land].is_some());
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert!(s.zone_size(1, ZoneType::Battlefield) >= before);

    let gone = s.force_permanent_on_battlefield(1, "Island");
    s.set_player_mana_pool(0, "1R");
    let (hand, lands) = (
        s.zone_size(0, ZoneType::Hand),
        s.zone_size(1, ZoneType::Battlefield),
    );
    cast(&mut s, "Cleansing Wildfire");
    assert!(s.choose_target(Target::Permanent(gone)));
    let card = card_of(&s, gone);
    move_card(&mut s, card, ZoneType::Hand);
    pay_rest(&mut s);
    settle_answering_may(&mut s, true);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
    assert_eq!(s.zone_size(1, ZoneType::Battlefield), lands - 1);
}

/// Ruling 2020-09-25: Emeria's Call affects only creatures present on
/// resolution.
#[test]
fn emerias_call_does_not_protect_creatures_that_arrive_later() {
    use crate::support::{
        game::five_color_setup,
        inspect::keywords,
        play::{cast, pay_rest, settle},
    };
    let mut s = five_color_setup(&["Emeria's Call", "Gray Ogre"]);
    s.set_player_mana_pool(0, "4WWW");
    cast(&mut s, "Emeria's Call");
    pay_rest(&mut s);
    settle(&mut s);
    let late = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert!(!keywords(&s, late).has(Keyword::Indestructible));
}
