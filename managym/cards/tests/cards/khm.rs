//! Tests for cards filed in `src/khm.rs`, in card order.

use crate::support::{
    game::five_color_setup,
    inspect::{keywords, offered_targets},
    play::{activate, choose_mode, offers_ability, settle},
};
use managym::{
    flow::turn::StepKind,
    state::{
        card::Keyword,
        game_object::{PlayerId, Target},
    },
};

fn coils(s: &crate::support::game::Scenario) -> usize {
    s.game()
        .state
        .permanents
        .iter()
        .flatten()
        .filter(|permanent| s.game().state[permanent.object].name == "Koma's Coil")
        .count()
}

/// Koma makes a Coil at each player's upkeep. Sacrificing one taps a target
/// (Koma itself included) whose other abilities then stay unusable until the
/// turn ends; the other
/// mode makes Koma indestructible.
#[test]
fn koma_coils_each_upkeep_and_sacrifices_them_to_lock_or_protect() {
    let mut s = five_color_setup(&["Koma, Cosmos Serpent"]);
    let koma = s.force_permanent_on_battlefield(0, "Koma, Cosmos Serpent");
    let clue = s
        .game_mut()
        .create_token("token.clue", PlayerId(0))
        .unwrap();
    s.game_mut().create_token("token.komas_coil", PlayerId(0));
    assert!(offers_ability(&mut s, clue, 0));

    activate(&mut s, koma, 0);
    choose_mode(&mut s, 0);
    assert!(
        offered_targets(&s).contains(&Target::Permanent(koma)),
        "\"tap target permanent\" may name Koma itself"
    );
    assert!(s.choose_target(Target::Permanent(clue)));
    settle(&mut s);
    assert_eq!(coils(&s), 0);
    assert!(s.game().state.permanents[clue].as_ref().unwrap().tapped);
    assert!(s.game().activations_prohibited(clue));
    assert!(!offers_ability(&mut s, clue, 0));
    assert!(
        !offers_ability(&mut s, koma, 0),
        "no other Serpent to sacrifice"
    );

    s.game_mut().create_token("token.komas_coil", PlayerId(0));
    activate(&mut s, koma, 0);
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert!(keywords(&s, koma).has(Keyword::Indestructible));

    s.advance_to_active_step(1, StepKind::Draw);
    assert_eq!(coils(&s), 1, "the opponent's upkeep makes a Coil");
    assert!(!s.game().activations_prohibited(clue));
    assert!(!keywords(&s, koma).has(Keyword::Indestructible));
}

/// Seize the Spoils discards a chosen card as it is cast, then draws two and
/// makes a Treasure.
#[test]
fn seize_the_spoils_discards_a_chosen_card_then_draws_two_and_makes_a_treasure() {
    use managym::state::zone::ZoneType;
    for auto in [false, true] {
        let s = crate::support::play::cast_discarding_a_chosen_card("Seize the Spoils", 3, auto);
        // The Ogre and two drawn cards.
        assert_eq!(s.zone_size(0, ZoneType::Hand), 3);
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    }
}

#[test]
fn fynn_poison_and_herald_loss_protection() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with, pass_until},
    };
    use managym::{
        agent::{action::ActionSpaceKind, observation::Observation},
        state::{permanent::CounterKind, zone::ZoneType},
    };
    for protected in [false, true] {
        let mut s = five_color_setup(&["Fynn, the Fangbearer", "Herald of Eternal Dawn"]);
        let fynn = s.force_permanent_on_battlefield(0, "Fynn, the Fangbearer");
        clear_summoning_sickness(&mut s, fynn);
        s.game_mut().state.players[1]
            .counters
            .change(CounterKind::Poison, 8);
        let herald =
            protected.then(|| s.force_permanent_on_battlefield(1, "Herald of Eternal Dawn"));
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, fynn);
        while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
            s.decline_block();
        }
        s.advance_to_step(StepKind::EndOfCombat);
        for viewer in [0, 1] {
            let obs = Observation::for_player(s.game(), PlayerId(viewer));
            let poisoned = if viewer == 1 {
                &obs.agent
            } else {
                &obs.opponent
            };
            assert_eq!(poisoned.counters["poison"], 10);
        }
        assert_eq!(s.game().is_game_over(), !protected);
        if let Some(herald) = herald {
            s.game_mut().state.players[1].drew_when_empty = true;
            s.pass_priority();
            assert!(!s.game().state.players[1].drew_when_empty);
            for permanent in [fynn, herald] {
                let object = s.game().permanent_object(permanent).unwrap();
                s.game_mut().move_object(object, ZoneType::Exile);
            }
            s.pass_priority();
        }
        s.assert_winner(0);
        assert_eq!(s.game().state.loss(1).unwrap().reason(), Some("poison"));
    }
}

#[test]
fn axe_equipped_fynn_poisons_in_both_damage_steps() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with, pass_until},
    };
    use managym::{agent::action::ActionSpaceKind, state::permanent::CounterKind};

    let mut s = five_color_setup(&["Leyline Axe", "Fynn, the Fangbearer"]);
    let axe = s.force_permanent_on_battlefield(0, "Leyline Axe");
    let fynn = s.force_permanent_on_battlefield(0, "Fynn, the Fangbearer");
    clear_summoning_sickness(&mut s, fynn);
    s.set_player_mana_pool(0, "3");
    activate(&mut s, axe, 0);
    assert!(s.choose_target(Target::Permanent(fynn)));
    settle(&mut s);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, fynn);
    s.advance_to_step(StepKind::EndOfCombat);
    assert_eq!(
        s.game().state.players[1].counters.get(CounterKind::Poison),
        4
    );
    s.assert_life(1, 16);
}

#[test]
fn immersturm_predator_grows_when_it_becomes_tapped_unless_its_one_target_is_gone() {
    use crate::support::{
        game::{move_card, plant_in_graveyard},
        inspect::{card_of, counters_of, offered_targets, tapped, zone_of},
        play::{choose, select_card},
    };
    use managym::state::zone::ZoneType;
    use managym::{agent::action::Action, state::permanent::CounterKind::PlusOnePlusOne};

    let mut s = five_color_setup(&["Immersturm Predator", "Gray Ogre", "Craw Wurm"]);
    let predator = s.force_permanent_on_battlefield(0, "Immersturm Predator");
    let fodder = [0, 1].map(|_| {
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        card_of(&s, ogre)
    });
    let wurm = plant_in_graveyard(&mut s, 1, "Craw Wurm");
    activate(&mut s, predator, 0);
    select_card(&mut s, fodder[0]);
    s.advance_until(
        |s| !offered_targets(s).is_empty(),
        "the tap trigger chooses up to one graveyard card".into(),
    );
    assert!(tapped(&s, predator));
    assert!(keywords(&s, predator).has(Keyword::Indestructible));
    let wurm_target = Target::GraveyardCard(wurm);
    assert!(offered_targets(&s).contains(&wurm_target));
    let pending = s.game().clone();

    assert!(s.choose_target(wurm_target));
    settle(&mut s);
    assert_eq!(zone_of(&s, wurm), Some(ZoneType::Exile));
    assert_eq!(counters_of(&s, predator, PlusOnePlusOne), 1);

    // CR 608.2b: with its one target gone, the ability doesn't resolve.
    *s.game_mut() = pending.clone();
    assert!(s.choose_target(wurm_target));
    move_card(&mut s, wurm, ZoneType::Hand);
    settle(&mut s);
    assert_eq!(counters_of(&s, predator, PlusOnePlusOne), 0);

    // Choosing no target, it still grows.
    *s.game_mut() = pending;
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(counters_of(&s, predator, PlusOnePlusOne), 1);
    assert_eq!(zone_of(&s, wurm), Some(ZoneType::Graveyard));

    // Already tapped, "tap it" doesn't make it become tapped again.
    activate(&mut s, predator, 0);
    select_card(&mut s, fodder[1]);
    settle(&mut s);
    assert_eq!(counters_of(&s, predator, PlusOnePlusOne), 1);
}

#[test]
fn immersturm_predator_does_not_tap_itself_to_use_its_trigger() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::{counters, tapped},
        play::{attack_with, offers_ability},
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Immersturm Predator"]);
    let predator = s.force_permanent_on_battlefield(0, "Immersturm Predator");
    assert!(
        !offers_ability(&mut s, predator, 0),
        "no other creature to sacrifice"
    );
    s.pass_priority();
    settle(&mut s);
    assert!(!tapped(&s, predator));
    assert_eq!(counters(&s, predator), 0);

    clear_summoning_sickness(&mut s, predator);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, predator);
    assert!(tapped(&s, predator));
    settle(&mut s);
    assert_eq!(counters(&s, predator), 1);
}

#[test]
fn foundations_spell_snakeskin_veil() {
    use crate::support::game::five_color_setup;
    use crate::support::play::{cast, settle};
    use managym::flow::turn::StepKind;
    use managym::state::card::Keyword;
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Snakeskin Veil", "Hill Giant"]);
    let subject = s.force_permanent_on_battlefield(0, "Hill Giant");
    cast(&mut s, "Snakeskin Veil");
    assert!(s.choose_target(Target::Permanent(subject)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(subject).pt(), (4, 4));
    assert!(s
        .game()
        .characteristics(subject)
        .keywords
        .has(Keyword::Hexproof));
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(s.game().characteristics(subject).pt(), (4, 4));
    assert!(!s
        .game()
        .characteristics(subject)
        .keywords
        .has(Keyword::Hexproof));
}

#[test]
fn foundations_permanent_youthful_valkyrie() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{counters, permanent_named};
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Youthful Valkyrie", "Gray Ogre", "Serra Angel"]);
    enter_and_settle(&mut s, "Youthful Valkyrie");
    let source = permanent_named(&s, "Youthful Valkyrie");
    assert_eq!(counters(&s, source), 0);
    enter_and_settle(&mut s, "Gray Ogre");
    assert_eq!(counters(&s, permanent_named(&s, "Gray Ogre")), 0);
    assert_eq!(counters(&s, source), 0);
    enter_and_settle(&mut s, "Serra Angel");
    assert_eq!(counters(&s, source), 1);
}

#[test]
fn foundations_5d_goldvein_pick() {
    use crate::support::game::five_color_setup;
    use crate::support::play::{activate, attack_with, settle};
    use managym::flow::turn::StepKind;
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Goldvein Pick", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    for id in [ogre, giant] {
        crate::support::game::clear_summoning_sickness(&mut s, id);
    }
    let gear = s.force_permanent_on_battlefield(0, "Goldvein Pick");
    s.set_player_mana_pool(0, "1");
    activate(&mut s, gear, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (3, 3));
    let mut other = s.clone();
    for (branch, attacker, count) in [(&mut s, ogre, 1), (&mut other, giant, 0)] {
        branch.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(branch, attacker);
        branch.advance_to_active_step(0, StepKind::PostcombatMain);
        assert_eq!(
            branch
                .battlefield_permanents_named(0, "Treasure Token")
                .len(),
            count
        );
    }
}

/// "{T}: Target creature gains haste until end of turn": a summoning-sick
/// Gray Ogre is asked to attack this turn and loses haste at cleanup.
#[test]
fn foundations_5f_axgard_cavalry() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::keywords,
        play::{activate, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, game_object::Target},
    };
    let mut s = five_color_setup(&["Axgard Cavalry", "Gray Ogre"]);
    let cavalry = s.force_permanent_on_battlefield(0, "Axgard Cavalry");
    clear_summoning_sickness(&mut s, cavalry);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let mut unhasted = s.clone();
    activate(&mut s, cavalry, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(keywords(&s, ogre).has(Keyword::Haste));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    let asked = crate::walk_attack_declaration(&mut s, &[ogre]);
    assert!(asked.contains(&(ogre, vec![true, false])), "{asked:?}");
    s.advance_to_active_step(1, StepKind::Main);
    assert!(!keywords(&s, ogre).has(Keyword::Haste));

    unhasted.advance_to_active_step(0, StepKind::DeclareAttackers);
    let asked = crate::walk_attack_declaration(&mut unhasted, &[]);
    assert!(
        asked.iter().all(|(creature, _)| *creature != ogre),
        "{asked:?}"
    );
}

#[test]
fn cr_111_4_dwarven_reinforcements_unnamed_token_name() {
    use crate::support::play::{cast, spend_colorless};

    let mut s = five_color_setup(&["Dwarven Reinforcements"]);
    cast(&mut s, "Dwarven Reinforcements");
    spend_colorless(&mut s);
    settle(&mut s);

    let creatures: Vec<_> = s.game().state.permanents.iter().flatten().collect();
    assert_eq!(creatures.len(), 2);
    for permanent in creatures {
        let token = &s.game().state[permanent.object];
        assert_eq!(token.kind(), managym::state::game_object::ObjectKind::Token);
        assert_eq!(token.subtypes, ["Dwarf", "Berserker"]);
        assert_eq!(token.name, "Dwarf Berserker Token");
    }
    // Prose says "token" once.
    let content = managym::cards::content_pack::default_content_pack();
    assert_eq!(
        content.token_noun("token.dwarf_berserker"),
        "Dwarf Berserker token"
    );
    assert_eq!(content.token_noun("token.boo"), "Boo token");
}

#[test]
fn cr_613_7a_rune_keeps_its_flying_grant_after_the_hammer_reattaches() {
    rune_keeps_its_flying_grant_after_hammer_reattaches(false);
}

#[test]
fn cr_613_7a_rune_keeps_its_flying_grant_in_a_lower_slot() {
    rune_keeps_its_flying_grant_after_hammer_reattaches(true);
}

fn rune_keeps_its_flying_grant_after_hammer_reattaches(invert_slots: bool) {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, hand, keywords, observed, permanent_named},
        play::{cast, equip_hammer, settle, spend_colorless},
    };
    use managym::state::{card::Keyword, game_object::Target};

    let mut s = five_color_setup(&[
        "Rune of Flight",
        "Colossus Hammer",
        "Spectral Sailor",
        "Gray Ogre",
    ]);
    let hammer = s.force_permanent_on_battlefield(0, "Colossus Hammer");
    let sailor = s.force_permanent_on_battlefield(0, "Spectral Sailor");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    equip_hammer(&mut s, hammer, sailor);
    assert!(!keywords(&s, sailor).has(Keyword::Flying));
    assert_eq!(observed(&s, sailor).power, 11);

    s.set_player_mana_pool(0, "1U");
    let hand_before = hand(&s, 0).len();
    cast(&mut s, "Rune of Flight");
    assert!(s.choose_target(Target::Permanent(hammer)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), hand_before + 1);
    assert!(keywords(&s, sailor).has(Keyword::Flying));

    let hammer = if invert_slots {
        // Battlefield slots are append-only. Permute the fixture's storage
        // without changing its appearances, attachments or timestamps.
        let rune = permanent_named(&s, "Rune of Flight");
        let rune_object = card_of(&s, rune);
        let hammer_object = card_of(&s, hammer);
        let state = &mut s.game_mut().state;
        state.permanents.swap(rune.0, hammer.0);
        state.object_to_permanent[rune_object.slot()] = Some(hammer);
        state.object_to_permanent[hammer_object.slot()] = Some(rune);
        assert!(hammer.0 < rune.0);
        rune
    } else {
        hammer
    };
    equip_hammer(&mut s, hammer, ogre);
    assert!(keywords(&s, ogre).has(Keyword::Flying));
    assert_eq!(observed(&s, ogre).power, 12);
    assert_eq!(observed(&s, sailor).power, 1);
}

#[test]
fn rune_grants_flying_directly_to_an_enchanted_creature() {
    use crate::support::{
        game::five_color_setup,
        inspect::keywords,
        play::{cast, settle, spend_colorless},
    };
    use managym::state::{card::Keyword, game_object::Target};
    let mut s = five_color_setup(&["Rune of Flight", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Rune of Flight");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(keywords(&s, ogre).has(Keyword::Flying));
}

#[test]
fn koma_remains_on_stack_when_a_counterspell_draws_its_card() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::top_spell,
        play::{cast_card, resolve_top},
    };
    use managym::state::{player::ManaPayment, zone::ZoneType};
    let mut s = five_color_setup(&["Koma, Cosmos Serpent", "Sublime Epiphany"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let koma = force_new_card_in_hand(&mut s, 0, "Koma, Cosmos Serpent");
    cast_card(&mut s, koma);
    let koma = top_spell(&s).object;
    let epiphany = force_new_card_in_hand(&mut s, 1, "Sublime Epiphany");
    s.set_player_mana_pool(1, "4UU");
    s.pass_priority();
    cast_card(&mut s, epiphany);
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 4);
    assert!(s.choose_target(Target::StackSpell(koma)));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let hand = s.zone_size(1, ZoneType::Hand);
    resolve_top(&mut s);
    s.assert_zone_size(1, ZoneType::Hand, hand + 1);
    assert_eq!(top_spell(&s).object, koma);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Koma, Cosmos Serpent")
            .len(),
        1
    );
}

#[test]
fn koma_locks_mana_abilities_of_a_tapped_permanent_but_keeps_its_static_and_trigger() {
    use crate::support::{game::clear_summoning_sickness, inspect::permanent};
    use managym::state::{
        ability::{Actor, Effect, TriggerCondition, TriggeredAbility, TurnStep},
        card::ActivatedAbilityDefinition,
        mana::Mana,
    };

    let mut s = five_color_setup(&["Koma, Cosmos Serpent", "Elvish Archdruid", "Llanowar Elves"]);
    let koma = s.force_permanent_on_battlefield(0, "Koma, Cosmos Serpent");
    let elves = s.force_permanent_on_battlefield(0, "Elvish Archdruid");
    let other = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    let object = permanent(&s, elves).object;
    s.game_mut().state[object]
        .activated_abilities
        .push(ActivatedAbilityDefinition {
            effects: vec![Effect::add_mana(Mana::parse("G"))].into(),
            ..Default::default()
        });
    s.game_mut().state[object].abilities = vec![TriggeredAbility {
        condition: TriggerCondition::beginning_of(TurnStep::End, Actor::You),
        intervening_if: None,
        program: vec![Effect::gain_life(1)].into(),
    }];
    clear_summoning_sickness(&mut s, elves);
    s.game_mut().state.permanents[elves]
        .as_mut()
        .unwrap()
        .tapped = true;
    s.game_mut().create_token("token.komas_coil", PlayerId(0));
    assert!(offers_ability(&mut s, elves, 1));
    activate(&mut s, koma, 0);
    choose_mode(&mut s, 0);
    assert!(s.choose_target(Target::Permanent(elves)));
    settle(&mut s);
    assert!(!offers_ability(&mut s, elves, 1));
    assert_eq!(s.game().characteristics(other).power, 2);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    s.assert_life(0, 21);
}

#[test]
fn rune_of_flight_waits_for_its_vehicle_to_crew_and_cannot_enter_on_an_illegal_target() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{card_of, hand, keywords, zone_of},
        play::{activate, cast_card, pay_rest, select_card, settle},
    };
    use managym::state::{card::Keyword, game_object::Target, zone::ZoneType};

    let mut s = five_color_unfunded_setup(&[
        "Rune of Flight",
        "Cultivator's Caravan",
        "Hill Giant",
        "Disenchant",
    ]);
    let caravan = s.force_permanent_on_battlefield(0, "Cultivator's Caravan");
    let pilot = s.force_permanent_on_battlefield(0, "Hill Giant");
    let rune = force_new_card_in_hand(&mut s, 0, "Rune of Flight");
    let disenchant = force_new_card_in_hand(&mut s, 1, "Disenchant");
    s.set_player_mana_pool(0, "1U");
    cast_card(&mut s, rune);
    assert!(s.choose_target(Target::Permanent(caravan)));
    pay_rest(&mut s);
    let before = hand(&s, 0).len();
    let mut illegal = s.clone();
    illegal.pass_priority();
    illegal.set_player_mana_pool(1, "1W");
    cast_card(&mut illegal, disenchant);
    assert!(illegal.choose_target(Target::Permanent(caravan)));
    pay_rest(&mut illegal);
    settle(&mut illegal);
    assert_eq!(zone_of(&illegal, rune), Some(ZoneType::Graveyard));
    assert_eq!(hand(&illegal, 0).len(), before, "no entry trigger");

    settle(&mut s);
    assert_eq!(zone_of(&s, rune), Some(ZoneType::Battlefield));
    assert_eq!(hand(&s, 0).len(), before + 1);
    assert!(!s.game().characteristics(caravan).is_creature());
    assert!(!keywords(&s, caravan).has(Keyword::Flying));
    activate(&mut s, caravan, 1);
    let pilot = card_of(&s, pilot);
    select_card(&mut s, pilot);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.game().characteristics(caravan).is_creature());
    assert!(keywords(&s, caravan).has(Keyword::Flying));
}

/// Varragoth's boast needs an attack by Varragoth itself, once per turn; the
/// targeted player searches their own library and the chosen card ends on top.
#[test]
fn varragoth_boasts_only_after_attacking_and_tutors_for_the_target() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::{can_activate, library_card, library_top},
        play::{attack_with, select_card},
    };

    let mut s = five_color_setup(&["Varragoth, Bloodsky Sire", "Gray Ogre", "Craw Wurm"]);
    let varragoth = s.force_permanent_on_battlefield(0, "Varragoth, Bloodsky Sire");
    let _bystander = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, varragoth);
    s.set_player_mana_pool(0, "20BB");
    assert!(!can_activate(&s, varragoth), "boast before attacking");

    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, varragoth);
    settle(&mut s);
    s.set_player_mana_pool(0, "20BB");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate(&s, varragoth));
    activate(&mut s, varragoth, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    // Boast costs {1}; pay it with the floating colorless.
    crate::support::play::spend_colorless(&mut s);
    crate::support::play::resolve_top(&mut s);
    let wurm = library_card(&s, 1, "Craw Wurm");
    select_card(&mut s, wurm);
    settle(&mut s);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(
        s.game().state[library_top(&s, 1)].name,
        "Craw Wurm",
        "the opponent's chosen card is on top of their library"
    );
    assert!(!can_activate(&s, varragoth), "once each turn");
}

/// Another creature attacking does not enable Varragoth's boast; only Varragoth
/// itself having attacked this turn does.
#[test]
fn varragoth_boast_stays_off_when_only_another_creature_attacked() {
    use crate::support::{
        game::clear_summoning_sickness, inspect::can_activate, play::attack_with,
    };

    let mut s = five_color_setup(&["Varragoth, Bloodsky Sire", "Gray Ogre"]);
    let varragoth = s.force_permanent_on_battlefield(0, "Varragoth, Bloodsky Sire");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, varragoth);
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    settle(&mut s);
    s.set_player_mana_pool(0, "20BB");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate(&s, varragoth));
}

/// Boast is once per turn per permanent, even across an additional combat
/// phase: Varragoth attacks in both combats but boasts only once.
#[test]
fn varragoth_boasts_once_across_an_additional_combat() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::can_activate,
        play::{attack_with_group, select_card, spend_colorless},
    };
    use managym::agent::action::ActionSpaceKind;

    let mut s = five_color_setup(&["Varragoth, Bloodsky Sire", "Aurelia, the Warleader"]);
    let varragoth = s.force_permanent_on_battlefield(0, "Varragoth, Bloodsky Sire");
    let aurelia = s.force_permanent_on_battlefield(0, "Aurelia, the Warleader");
    clear_summoning_sickness(&mut s, varragoth);
    clear_summoning_sickness(&mut s, aurelia);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[varragoth, aurelia]);
    settle(&mut s);
    assert_eq!(s.game().state.turn.additional_combats().count(), 1);
    s.set_player_mana_pool(0, "20BB");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate(&s, varragoth), "first combat boast");
    activate(&mut s, varragoth, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    crate::support::play::resolve_top(&mut s);
    let card = crate::support::inspect::library_card(&s, 1, "Varragoth, Bloodsky Sire");
    select_card(&mut s, card);
    settle(&mut s);

    s.advance_until(
        |sc| sc.action_space().kind == ActionSpaceKind::DeclareAttacker,
        "the additional declare-attackers decision".into(),
    );
    attack_with_group(&mut s, &[varragoth, aurelia]);
    settle(&mut s);
    s.set_player_mana_pool(0, "20BB");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !can_activate(&s, varragoth),
        "attacking again in the extra combat does not refresh boast"
    );
}

/// A token copy that enters attacking never was declared as an attacker, so
/// it cannot boast, while the declared original can.
#[test]
fn varragoth_copy_put_onto_the_battlefield_attacking_cannot_boast() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::can_activate,
        play::{attack_with_group, select_card},
    };
    use managym::flow::zones::TransformCause;

    let mut s = five_color_setup(&["Varragoth, Bloodsky Sire", "Runo Stromkirk"]);
    let varragoth = s.force_permanent_on_battlefield(0, "Varragoth, Bloodsky Sire");
    let runo = s.force_permanent_on_battlefield(0, "Runo Stromkirk");
    clear_summoning_sickness(&mut s, varragoth);
    clear_summoning_sickness(&mut s, runo);
    s.game_mut()
        .transform_permanent(runo, TransformCause::Instruction);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[varragoth, runo]);
    assert!(s.choose_target(Target::Permanent(varragoth)));
    crate::support::play::resolve_top(&mut s);
    // The legend rule sees the original and the copy; keep the copy.
    assert_eq!(
        s.action_space().kind,
        managym::agent::action::ActionSpaceKind::LegendRule
    );
    let original = crate::support::inspect::card_of(&s, varragoth);
    let kept = crate::support::inspect::offered_cards(&s)
        .into_iter()
        .find(|card| *card != original)
        .expect("the token copy is offered");
    select_card(&mut s, kept);
    settle(&mut s);
    s.set_player_mana_pool(0, "20BB");
    s.game_mut().scenario_refresh_priority().unwrap();
    let copies = s.battlefield_permanents_named(0, "Varragoth, Bloodsky Sire");
    assert_eq!(copies.len(), 1, "only the copy survived the legend rule");
    let token = copies[0];
    assert!(
        !can_activate(&s, token),
        "a copy that entered attacking was never declared as an attacker"
    );
}

/// Boast tracks the permanent, not its controller: an opponent who gains
/// control of a Varragoth that already attacked this turn may boast with it.
#[test]
fn varragoth_that_already_attacked_boasts_for_its_new_controller() {
    use crate::support::{
        game::clear_summoning_sickness, inspect::can_activate, play::attack_with,
    };

    let mut s = five_color_setup(&["Varragoth, Bloodsky Sire", "Harmless Offering"]);
    let varragoth = s.force_permanent_on_battlefield(0, "Varragoth, Bloodsky Sire");
    clear_summoning_sickness(&mut s, varragoth);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, varragoth);
    settle(&mut s);
    s.advance_until(
        |sc| sc.current_phase() == managym::flow::turn::PhaseKind::PostcombatMain,
        "postcombat main".into(),
    );
    s.force_card_in_hand(0, "Harmless Offering");
    s.set_player_mana_pool(0, "2R");
    crate::support::play::cast(&mut s, "Harmless Offering");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Permanent(varragoth)));
    crate::support::play::resolve_top(&mut s);
    assert_eq!(
        s.game().state.permanents[varragoth]
            .as_ref()
            .unwrap()
            .controller,
        PlayerId(1)
    );
    s.set_player_mana_pool(1, "20BB");
    s.pass_priority();
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate(&s, varragoth), "the new controller may boast");
}

/// Sarulf, Realm Eater: a permanent (token or not, creature or not) an
/// opponent controls going to a graveyard adds a counter; at upkeep the
/// counters are all removed and other nonland permanents up to that mana
/// value are exiled, lands and Sarulf itself staying.
#[test]
fn sarulf_exiles_other_nonland_permanents_up_to_the_counters_removed() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::settle,
    };
    use managym::{
        flow::turn::StepKind,
        state::{permanent::CounterKind, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Sarulf, Realm Eater", "Gray Ogre", "Siege Wurm", "Forest"]);
    let sarulf = s.force_permanent_on_battlefield(0, "Sarulf, Realm Eater");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let wurm = s.force_permanent_on_battlefield(1, "Siege Wurm");
    let forest = s.force_permanent_on_battlefield(1, "Forest");
    crate::support::game::set_counters(&mut s, sarulf, CounterKind::PlusOnePlusOne, 3);
    let (ogre_card, wurm_card, forest_card, sarulf_card) = (
        card_of(&s, ogre),
        card_of(&s, wurm),
        card_of(&s, forest),
        card_of(&s, sarulf),
    );
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.pass_priority();
    s.pass_priority();
    crate::support::play::choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, wurm_card), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, forest_card), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, sarulf_card), Some(ZoneType::Battlefield));
}

/// An opponent's permanent reaching a graveyard grows Sarulf; its owner's
/// own permanents do not.
#[test]
fn sarulf_grows_only_when_an_opponents_permanent_hits_a_graveyard() {
    use crate::support::{
        game::five_color_setup,
        inspect::counters,
        play::{bolt, settle},
    };
    let mut s = five_color_setup(&["Sarulf, Realm Eater", "Gray Ogre", "Lightning Bolt"]);
    let sarulf = s.force_permanent_on_battlefield(0, "Sarulf, Realm Eater");
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    bolt(&mut s, mine);
    settle(&mut s);
    assert_eq!(counters(&s, sarulf), 0);
    bolt(&mut s, theirs);
    settle(&mut s);
    assert_eq!(counters(&s, sarulf), 1);
}

/// Removing Sarulf's +1/+1 counters leaves its other counters alone
/// (2021-02-05 ruling), and the removed count alone sets the exile cap.
#[test]
fn sarulf_removing_plus_one_counters_leaves_other_counters() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, counters_of, zone_of},
        play::settle,
    };
    use managym::{
        flow::turn::StepKind,
        state::{permanent::CounterKind, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Sarulf, Realm Eater", "Gray Ogre"]);
    let sarulf = s.force_permanent_on_battlefield(0, "Sarulf, Realm Eater");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::game::set_counters(&mut s, sarulf, CounterKind::PlusOnePlusOne, 1);
    crate::support::game::set_counters(&mut s, sarulf, CounterKind::Fire, 3);
    let ogre_card = card_of(&s, ogre);
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.pass_priority();
    s.pass_priority();
    crate::support::play::choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(counters_of(&s, sarulf, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(counters_of(&s, sarulf, CounterKind::Fire), 3);
    assert_eq!(
        zone_of(&s, ogre_card),
        Some(ZoneType::Battlefield),
        "only the one +1/+1 counter counts, so the mana value 3 Ogre stays"
    );
}

/// Sarulf may remove its counters even when that leaves lethal damage marked
/// on it (2021-02-05 ruling): the exile still happens, then Sarulf dies to
/// state-based actions as a 3/3 carrying 5 damage.
#[test]
fn sarulf_removes_counters_despite_marked_lethal_damage() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::settle,
    };
    use managym::{
        flow::turn::StepKind,
        state::{permanent::CounterKind, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Sarulf, Realm Eater", "Gray Ogre"]);
    let sarulf = s.force_permanent_on_battlefield(0, "Sarulf, Realm Eater");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::game::set_counters(&mut s, sarulf, CounterKind::PlusOnePlusOne, 3);
    let (ogre_card, sarulf_card) = (card_of(&s, ogre), card_of(&s, sarulf));
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.game_mut().state.permanents[sarulf]
        .as_mut()
        .unwrap()
        .damage = 5;
    s.pass_priority();
    s.pass_priority();
    crate::support::play::choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, sarulf_card), Some(ZoneType::Graveyard));
}

/// What matters is who controlled the permanent when it last existed on the
/// battlefield (2021-02-05 ruling): an opponent-controlled permanent that the
/// Sarulf player owns still grows Sarulf when it dies into their graveyard.
#[test]
fn sarulf_grows_when_a_permanent_you_own_but_an_opponent_controls_dies() {
    use crate::support::{
        game::five_color_setup,
        inspect::counters,
        play::{bolt, settle},
    };
    use managym::state::game_object::PlayerId;
    let mut s = five_color_setup(&["Sarulf, Realm Eater", "Gray Ogre", "Lightning Bolt"]);
    let sarulf = s.force_permanent_on_battlefield(0, "Sarulf, Realm Eater");
    let stolen = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.game_mut().state.permanents[stolen]
        .as_mut()
        .unwrap()
        .controller = PlayerId(1);
    s.game_mut().scenario_refresh_priority().unwrap();
    bolt(&mut s, stolen);
    settle(&mut s);
    assert_eq!(counters(&s, sarulf), 1);
}

/// Sarulf's "If you do" (CR 608.2c): when Sarulf has left the battlefield by
/// the time its upkeep trigger resolves, no counters are removed, so the
/// 0-mana-value permanent is not exiled.
#[test]
fn sarulf_exiles_nothing_when_it_leaves_before_the_upkeep_trigger_resolves() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{card_of, zone_of},
        play::settle,
    };
    use managym::{
        flow::turn::StepKind,
        state::{permanent::CounterKind, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Sarulf, Realm Eater"]);
    let sarulf = s.force_permanent_on_battlefield(0, "Sarulf, Realm Eater");
    let mox = s
        .game_mut()
        .create_token("token.treasure", managym::state::game_object::PlayerId(1))
        .unwrap();
    crate::support::game::set_counters(&mut s, sarulf, CounterKind::PlusOnePlusOne, 3);
    let (mox_card, sarulf_object) = (
        card_of(&s, mox),
        s.game().state.permanents[sarulf].as_ref().unwrap().object,
    );
    s.advance_to_active_step(0, StepKind::Upkeep);
    move_card(&mut s, sarulf_object, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    settle(&mut s);
    assert_eq!(zone_of(&s, mox_card), Some(ZoneType::Battlefield));
}

#[test]
fn goldspan_dragon_makes_treasures_pay_two_mana_of_one_color() {
    use crate::support::play::castable_with_pool;
    let mut s = five_color_setup(&["Goldspan Dragon", "Hedron Archive"]);
    s.game_mut()
        .create_token("token.treasure", managym::state::game_object::PlayerId(0))
        .unwrap();
    let archive = crate::support::game::force_new_card_in_hand(&mut s, 0, "Hedron Archive");
    assert!(
        !castable_with_pool(&mut s, "2", archive),
        "2 + one Treasure is only 3"
    );
    s.force_permanent_on_battlefield(0, "Goldspan Dragon");
    assert!(
        castable_with_pool(&mut s, "2", archive),
        "2 + a two-mana Treasure is 4"
    );
}

/// Goldspan Dragon: attacking makes a Treasure (CR 603.2), and with the Dragon
/// out that Treasure is sacrificed for two mana of one color (CR 106.1), which
/// pays Counterspell's {U}{U} so the spell resolves and counters Lightning Bolt.
#[test]
fn goldspan_dragon_attack_treasure_is_sacrificed_to_pay_for_a_resolving_spell() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{top_spell, zone_of},
        play::{attack_with, cast_card, pay_rest, resolve_top},
    };
    use managym::{
        flow::turn::StepKind,
        state::{game_object::Target, zone::ZoneType},
    };

    let mut s = five_color_unfunded_setup(&["Goldspan Dragon", "Lightning Bolt", "Counterspell"]);
    let dragon = s.force_permanent_on_battlefield(0, "Goldspan Dragon");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, dragon);
    resolve_top(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Treasure Token").len(),
        1,
        "attacking made exactly one Treasure"
    );

    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.set_player_mana_pool(0, "R");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
    pay_rest(&mut s);
    let bolt_spell = top_spell(&s).object;

    let counter = force_new_card_in_hand(&mut s, 0, "Counterspell");
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(bolt_spell)));
    pay_rest(&mut s);
    assert!(
        s.battlefield_permanents_named(0, "Treasure Token")
            .is_empty(),
        "the Treasure was sacrificed for the {{U}}{{U}}"
    );
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, bolt_spell), Some(ZoneType::Graveyard));
}

/// Goldspan Dragon ruling 2021-02-05: the becomes-the-target trigger resolves
/// before the spell, even if that spell is then countered (CR 603.3b, 608.2b).
#[test]
fn goldspan_dragons_target_trigger_resolves_even_if_the_spell_is_countered() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{top_spell, zone_of},
        play::{cast_card, pay_rest, resolve_top},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Goldspan Dragon", "Lightning Bolt", "Counterspell"]);
    let dragon = s.force_permanent_on_battlefield(0, "Goldspan Dragon");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(dragon)));
    pay_rest(&mut s);
    assert_eq!(
        s.game().state.stack_objects.len(),
        2,
        "Bolt and the trigger"
    );
    let bolt_spell = top_spell(&s).object;
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
    let counter = force_new_card_in_hand(&mut s, 0, "Counterspell");
    cast_card(&mut s, counter);
    if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::StackSpell(bolt_spell)));
    }
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert_eq!(
        zone_of(&s, bolt_spell),
        Some(ZoneType::Graveyard),
        "Counterspell countered Lightning Bolt"
    );
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Treasure Token").len(),
        1,
        "the trigger still made a Treasure"
    );
}

/// Goldspan Dragon ruling 2021-02-05: a spell that targets the Dragon more than
/// once triggers it only once (CR 603.2).
#[test]
fn goldspan_dragon_triggers_once_for_a_spell_targeting_it_twice() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, until_end_of_turn},
        play::{cast_only, choose_mode, pay_rest},
    };
    use managym::state::{card::CardType, effect::Modification};

    let mut s = five_color_setup(&["Goldspan Dragon", "Kolaghan's Command"]);
    let dragon = s.force_permanent_on_battlefield(0, "Goldspan Dragon");
    until_end_of_turn(
        &mut s,
        dragon,
        Modification::AddTypes(vec![CardType::Artifact]),
    );
    force_new_card_in_hand(&mut s, 0, "Kolaghan's Command");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_only(&mut s);
    // Modes are 0-indexed: 2 = destroy artifact, 3 = 2 damage to any target.
    for mode in [2, 3] {
        choose_mode(&mut s, mode);
    }
    let mut picks = 0;
    while s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::Permanent(dragon)));
        picks += 1;
    }
    assert_eq!(picks, 2, "both modes target the Dragon");
    pay_rest(&mut s);
    assert_eq!(
        s.game().state.stack_objects.len(),
        2,
        "Kolaghan's Command plus exactly one trigger"
    );
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Esika's Chariot makes two Cats when it enters; once crewed by them, its
/// attack trigger copies a token you control.
#[test]
fn esikas_chariot_makes_cats_and_copies_a_token_when_it_attacks() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::{card_of, permanent_named},
        play::{attack_with, cast, pay_rest, select_card},
    };
    let mut s = five_color_setup(&["Esika's Chariot"]);
    cast(&mut s, "Esika's Chariot");
    pay_rest(&mut s);
    settle(&mut s);
    let cats = s.battlefield_permanents_named(0, "Cat Token");
    assert_eq!(cats.len(), 2);
    let chariot = permanent_named(&s, "Esika's Chariot");
    clear_summoning_sickness(&mut s, chariot);
    activate(&mut s, chariot, 0);
    for cat in &cats {
        let card = card_of(&s, *cat);
        select_card(&mut s, card);
    }
    settle(&mut s);
    assert!(s.game().characteristics(chariot).is_creature());
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, chariot);
    assert!(s.choose_target(Target::Permanent(cats[0])));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Cat Token").len(), 3);
}

/// The token Esika's Chariot copies keeps neither the original's tapped
/// status nor its attacking: the copy enters untapped and not attacking.
#[test]
fn esikas_chariot_copy_is_untapped_and_not_a_copy_of_the_original_state() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::{card_of, permanent_named, tapped},
        play::{attack_with, cast, pay_rest, select_card},
    };
    let mut s = five_color_setup(&["Esika's Chariot"]);
    cast(&mut s, "Esika's Chariot");
    pay_rest(&mut s);
    settle(&mut s);
    let cats = s.battlefield_permanents_named(0, "Cat Token");
    let chariot = permanent_named(&s, "Esika's Chariot");
    clear_summoning_sickness(&mut s, chariot);
    activate(&mut s, chariot, 0);
    for cat in &cats {
        let card = card_of(&s, *cat);
        select_card(&mut s, card);
    }
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, chariot);
    assert!(tapped(&s, cats[0]), "crewing tapped the original token");
    assert!(s.choose_target(Target::Permanent(cats[0])));
    settle(&mut s);
    let copy = s
        .battlefield_permanents_named(0, "Cat Token")
        .into_iter()
        .find(|id| !cats.contains(id))
        .expect("a third Cat");
    assert!(!tapped(&s, copy));
}

/// CR 707.2, 707.10: when the targeted token is itself a copy of something
/// else, Esika's Chariot's token takes those copiable values, and the copied
/// permanent's "enters" ability triggers for it.
#[test]
fn esikas_chariot_copies_a_token_that_is_copying_something_else() {
    use crate::support::{
        game::{clear_summoning_sickness, force_new_card_in_hand},
        inspect::{card_of, permanent_named},
        play::{attack_with, cast, cast_card, pay_rest, select_card, spend_colorless},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Esika's Chariot", "Mirrorform", "Mistmeadow Council"]);
    let council = s.force_permanent_on_battlefield(1, "Mistmeadow Council");
    cast(&mut s, "Esika's Chariot");
    pay_rest(&mut s);
    settle(&mut s);
    let cats = s.battlefield_permanents_named(0, "Cat Token");
    let chariot = permanent_named(&s, "Esika's Chariot");
    clear_summoning_sickness(&mut s, chariot);
    activate(&mut s, chariot, 0);
    for cat in &cats {
        let card = card_of(&s, *cat);
        select_card(&mut s, card);
    }
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, chariot);
    assert!(s.choose_target(Target::Permanent(cats[0])));
    // In response, the Cats become copies of the Council.
    let mirror = force_new_card_in_hand(&mut s, 0, "Mirrorform");
    s.set_player_mana_pool(0, "4UU");
    cast_card(&mut s, mirror);
    assert!(s.choose_target(Target::Permanent(council)));
    spend_colorless(&mut s);
    let hand = s.zone_size(0, ZoneType::Hand);
    settle(&mut s);
    let councils = s.battlefield_permanents_named(0, "Mistmeadow Council");
    assert_eq!(councils.len(), 4, "Chariot, two Cats and the new token");
    let token = *councils
        .iter()
        .find(|id| ![chariot, cats[0], cats[1]].contains(id))
        .expect("the new token");
    assert_eq!(
        s.game().characteristics(token).pt(),
        s.game().characteristics(council).pt(),
    );
    assert_eq!(
        s.zone_size(0, ZoneType::Hand),
        hand + 1,
        "the copied Council's enters draw triggered for the token"
    );
}

mod showdown_of_the_skalds {
    use crate::support::{
        game::five_color_setup,
        inspect::library,
        play::{cast, resolve_top, settle},
    };
    use managym::state::player::ManaPayment;

    /// Chapter I exiles the top four cards of the library for you to play.
    #[test]
    fn chapter_one_exiles_four_cards_from_the_library() {
        let mut s = five_color_setup(&["Showdown of the Skalds", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        cast(&mut s, "Showdown of the Skalds");
        let library_before = library(&s, 0).len();
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(library(&s, 0).len(), library_before - 4);
    }

    /// Showdown rulings: the four cards are exiled face up, may be played
    /// by the normal rules (full cost, one land drop), and stay exiled once
    /// the controller's next turn ends.
    #[test]
    fn exiled_cards_are_face_up_and_played_by_the_normal_rules_until_your_next_turn_ends() {
        use crate::support::{
            game::pin_top,
            inspect::{can_cast, can_play_land, current_object, zone_of},
            play::choose,
        };
        use managym::{agent::action::Action, flow::turn::StepKind, state::zone::ZoneType};
        let mut s = five_color_setup(&[
            "Showdown of the Skalds",
            "Forest",
            "Mountain",
            "Gray Ogre",
            "Llanowar Elves",
        ]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        cast(&mut s, "Showdown of the Skalds");
        let exiled = pin_top(
            &mut s,
            &["Forest", "Mountain", "Gray Ogre", "Llanowar Elves"],
        );
        resolve_top(&mut s);
        settle(&mut s);
        let [forest, mountain, ogre, elves] = exiled[..] else {
            unreachable!()
        };
        for card in &exiled {
            assert_eq!(zone_of(&s, *card), Some(ZoneType::Exile));
            assert!(!current_object(&s, *card).is_face_down(), "exiled face up");
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_play_land(&s, forest) && can_play_land(&s, mountain));
        // Casting costs the card's full mana cost.
        s.set_player_mana_pool(0, "1R");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, ogre), "{{2}}{{R}} is not paid by two mana");
        s.set_player_mana_pool(0, "G");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, elves));
        // Playing a land spends the one land drop.
        let forest_now = crate::support::inspect::now(&s, forest);
        choose(
            &mut s,
            |a| matches!(a, Action::PlayLand { object, .. } if *object == forest_now),
        );
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_play_land(&s, mountain), "land drop already used");
        // Through the end of your next turn the cards stay playable,
        // afterward they remain exiled and unplayable.
        s.advance_to_active_step(0, StepKind::Upkeep);
        s.game_mut().scenario_refresh_priority().unwrap();
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().scenario_refresh_priority().unwrap();
        // Chapter II waits on the stack above the main phase.
        settle(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            can_play_land(&s, mountain),
            "still playable on the next turn"
        );
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(zone_of(&s, mountain), Some(ZoneType::Exile));
        assert!(!can_play_land(&s, mountain));
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    }

    /// Chapter II: "Whenever you cast a spell this turn" is a delayed trigger
    /// that fires once per spell cast that turn and lapses at end of turn.
    #[test]
    fn chapter_two_counts_each_spell_cast_this_turn_only() {
        use crate::support::{game::pin_top, inspect::counters_of, play::resolve_top};
        use managym::{flow::turn::StepKind, state::permanent::CounterKind};
        let mut s = five_color_setup(&[
            "Showdown of the Skalds",
            "Gray Ogre",
            "Llanowar Elves",
            "Llanowar Elves",
            "Llanowar Elves",
        ]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Showdown of the Skalds");
        pin_top(&mut s, &["Forest", "Forest", "Forest", "Forest"]);
        resolve_top(&mut s);
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Main);
        settle(&mut s);
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 0);
        for expected in 1..=2 {
            s.set_player_mana_pool(0, "G");
            cast(&mut s, "Llanowar Elves");
            settle(&mut s);
            assert_eq!(
                counters_of(&s, ogre, CounterKind::PlusOnePlusOne),
                expected,
                "one counter per spell cast this turn"
            );
        }
    }
}

/// Magda gives a Treasure each time one of its Dwarves becomes tapped.
#[test]
fn magda_makes_a_treasure_when_a_dwarf_attacks() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{attack_with, resolve_everything},
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Magda, Brazen Outlaw"]);
    let magda = s.force_permanent_on_battlefield(0, "Magda, Brazen Outlaw");
    clear_summoning_sickness(&mut s, magda);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, magda);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Sacrificing five Treasures puts an artifact or Dragon card from the
/// library onto the battlefield; four are not enough.
#[test]
fn magda_sacrifices_five_treasures_to_fetch_an_artifact() {
    use crate::support::{
        game::five_color_setup_counts,
        inspect::can_activate,
        play::{activate, enter_and_settle, resolve_everything, settle},
    };
    let mut s = five_color_setup_counts(&[
        ("Magda, Brazen Outlaw", 1),
        ("Prosperous Innkeeper", 6),
        ("Sol Ring", 1),
        ("Gray Ogre", 2),
    ]);
    let magda = s.force_permanent_on_battlefield(0, "Magda, Brazen Outlaw");
    for _ in 0..4 {
        enter_and_settle(&mut s, "Prosperous Innkeeper");
    }
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 4);
    assert!(!can_activate(&s, magda));
    enter_and_settle(&mut s, "Prosperous Innkeeper");
    activate(&mut s, magda, 0);
    for _ in 0..8 {
        if s.action_space().kind == managym::agent::action::ActionSpaceKind::LookAndSelect
            && s.game().state.stack_objects.len() == 1
        {
            break;
        }
        if s.action_space().kind == managym::agent::action::ActionSpaceKind::LookAndSelect {
            crate::support::play::choose(&mut s, |a| {
                matches!(a, managym::agent::action::Action::SelectCard { .. })
            });
        } else {
            s.pass_priority();
        }
    }
    crate::support::play::choose(&mut s, |a| {
        matches!(a, managym::agent::action::Action::SelectCard { .. })
    });
    settle(&mut s);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
}

/// Ruling 2021-02-05: Magda triggers only when a Dwarf actually changes from
/// untapped to tapped, and she never taps Dwarves herself.
#[test]
fn magda_triggers_only_on_an_actual_untapped_to_tapped_change() {
    use crate::support::{game::five_color_setup, inspect::tapped, play::resolve_everything};
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Magda, Brazen Outlaw", "Rapier Wit"]);
    let magda = s.force_permanent_on_battlefield(0, "Magda, Brazen Outlaw");
    assert!(!tapped(&s, magda), "Magda does not tap Dwarves herself");
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
    for expected in [1, 1] {
        s.set_player_mana_pool(0, "WC");
        crate::support::play::cast_owned(&mut s, "Rapier Wit");
        assert!(s.choose_target(Target::Permanent(magda)));
        resolve_everything(&mut s);
        assert!(tapped(&s, magda));
        assert_eq!(
            s.battlefield_permanents_named(0, "Treasure Token").len(),
            expected,
            "tapping an already tapped Dwarf makes no Treasure"
        );
    }
}

/// CR 702.142a: a boast ability needs this creature to have attacked this
/// turn and may be activated once each turn; Dragons reduce only its generic
/// cost (CR 601.2f, 118.7b).
#[test]
fn dragonkin_berserker_boasts_once_after_attacking() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with, offers_ability},
    };
    let mut s = five_color_setup(&["Dragonkin Berserker"]);
    let berserker = s.force_permanent_on_battlefield(0, "Dragonkin Berserker");
    clear_summoning_sickness(&mut s, berserker);
    s.set_player_mana_pool(0, "4R");
    assert!(
        !offers_ability(&mut s, berserker, 0),
        "boast needs an attack"
    );
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, berserker);
    s.advance_to_step(StepKind::DeclareBlockers);
    s.set_player_mana_pool(0, "3R");
    assert!(
        !offers_ability(&mut s, berserker, 0),
        "{{4}}{{R}} needs five mana"
    );
    s.set_player_mana_pool(0, "4R");
    assert!(offers_ability(&mut s, berserker, 0));
    activate(&mut s, berserker, 0);
    // Costs are paid at announcement, so no player acts before the ability is on the stack.
    assert_eq!(s.game().state.stack_objects.len(), 1);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Dragon Token").len(), 1);
    s.set_player_mana_pool(0, "4R");
    assert!(!offers_ability(&mut s, berserker, 0), "once each turn");
}

#[test]
fn dragonkin_berserker_dragons_reduce_only_generic_boast_cost() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with, offers_ability},
    };
    let mut s = five_color_setup(&["Dragonkin Berserker", "Shivan Dragon"]);
    let berserker = s.force_permanent_on_battlefield(0, "Dragonkin Berserker");
    clear_summoning_sickness(&mut s, berserker);
    s.force_permanent_on_battlefield(0, "Shivan Dragon");
    s.force_permanent_on_battlefield(0, "Shivan Dragon");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, berserker);
    s.advance_to_step(StepKind::DeclareBlockers);
    s.set_player_mana_pool(0, "1R");
    assert!(
        !offers_ability(&mut s, berserker, 0),
        "two Dragons leave {{2}}{{R}}"
    );
    s.set_player_mana_pool(0, "2R");
    assert!(offers_ability(&mut s, berserker, 0));
}

#[test]
fn dragonkin_berserker_does_not_reduce_other_activated_abilities() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::permanent_named,
        play::{enter_and_settle, offers_ability},
    };
    let mut s = five_color_setup(&[
        "Dragonkin Berserker",
        "Shivan Dragon",
        "Reckoner Bankbuster",
    ]);
    let berserker = s.force_permanent_on_battlefield(0, "Dragonkin Berserker");
    clear_summoning_sickness(&mut s, berserker);
    s.force_permanent_on_battlefield(0, "Shivan Dragon");
    s.force_permanent_on_battlefield(0, "Shivan Dragon");
    enter_and_settle(&mut s, "Reckoner Bankbuster");
    let bank = permanent_named(&s, "Reckoner Bankbuster");
    s.game_mut().state.permanents[bank].as_mut().unwrap().tapped = false;
    s.set_player_mana_pool(0, "0");
    assert!(
        !offers_ability(&mut s, bank, 0),
        "Bankbuster's {{2}} is not a boast cost"
    );
    s.set_player_mana_pool(0, "2");
    assert!(offers_ability(&mut s, bank, 0));
}

/// Usher of the Fallen's boast makes a Human Warrior only after it attacked,
/// and only once each turn.
#[test]
fn usher_of_the_fallen_boasts_once_after_attacking() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        inspect::can_activate,
        play::{activate, attack_with, pay_rest, resolve_everything, settle},
    };
    use managym::flow::turn::StepKind;

    let mut s = combat_priority_setup(&["Usher of the Fallen"]);
    let usher = s.force_permanent_on_battlefield(0, "Usher of the Fallen");
    clear_summoning_sickness(&mut s, usher);
    assert!(!can_activate(&s, usher));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, usher);
    settle(&mut s);
    s.set_player_mana_pool(0, "20WW");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate(&s, usher));
    activate(&mut s, usher, 0);
    pay_rest(&mut s);
    resolve_everything(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Human Warrior Token")
            .len(),
        1
    );
    assert!(!can_activate(&s, usher));
}

/// Valki: its enter trigger reveals the opponent's hand and exiles a creature
/// card from it until Valki leaves; {X} then turns Valki into a copy of the
/// exiled creature card with mana value X.
#[test]
fn valki_exiles_a_creature_card_and_x_makes_it_a_copy() {
    use crate::support::{
        game::{move_card, move_to_hand},
        inspect::{hand, permanent_of, zone_of},
        play::{cast_card, choose_mode},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Valki, God of Lies", "Hill Giant"]);
    let valki = move_to_hand(&mut s, "Valki, God of Lies");
    let giant = crate::support::game::force_new_card_in_hand(&mut s, 1, "Hill Giant");
    assert_eq!(hand(&s, 1), vec![giant]);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.set_player_mana_pool(0, "1B");
    cast_card(&mut s, valki);
    settle(&mut s);
    let giant = crate::support::inspect::now(&s, giant);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Exile));

    let valki_permanent = permanent_of(&s, valki).expect("Valki on the battlefield");
    s.set_player_mana_pool(0, "WWWW");
    activate(&mut s, valki_permanent, 0);
    choose_mode(&mut s, 4);
    settle(&mut s);
    assert_eq!(s.game().characteristics(valki_permanent).name, "Hill Giant");

    // Leaving the battlefield returns the exiled card to its owner's hand.
    let _ = move_card(&mut s, valki, ZoneType::Graveyard);
    settle(&mut s);
    let giant = crate::support::inspect::now(&s, giant);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Hand));
}

/// Valki: effects already applying to Valki survive its becoming a copy, and a
/// Clone copying the copied Valki becomes the exiled creature (rulings
/// 2021-02-05).
#[test]
fn valki_copy_keeps_prior_effects_and_a_clone_of_it_copies_the_creature() {
    use crate::support::{
        game::move_to_hand,
        inspect::permanent_of,
        play::{cast, cast_card, choose_mode, resolve_top, spend_colorless},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Valki, God of Lies", "Hill Giant", "Giant Growth", "Clone"]);
    let valki = move_to_hand(&mut s, "Valki, God of Lies");
    crate::support::game::force_new_card_in_hand(&mut s, 1, "Hill Giant");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.set_player_mana_pool(0, "1B");
    cast_card(&mut s, valki);
    settle(&mut s);
    let valki_permanent = permanent_of(&s, valki).expect("Valki on the battlefield");

    s.set_player_mana_pool(0, "3GR");
    cast(&mut s, "Giant Growth");
    assert!(s.choose_target(Target::Permanent(valki_permanent)));
    settle(&mut s);

    s.set_player_mana_pool(0, "WWWW");
    activate(&mut s, valki_permanent, 0);
    choose_mode(&mut s, 4);
    settle(&mut s);
    let view = s.game().characteristics(valki_permanent);
    assert_eq!(view.name, "Hill Giant");
    assert_eq!(view.pt(), (6, 6));

    s.set_player_mana_pool(0, "3U");
    let clone = cast(&mut s, "Clone");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(valki_permanent)));
    settle(&mut s);
    let copy = permanent_of(&s, clone).expect("Clone entered");
    let view = s.game().characteristics(copy);
    assert_eq!(view.name, "Hill Giant");
    assert_eq!(view.pt(), (3, 3));

    // Ruling 67c439: Clone stays a copy of the creature even if Valki leaves.
    let _ =
        crate::support::game::move_card(&mut s, valki, managym::state::zone::ZoneType::Graveyard);
    let view = s.game().characteristics(copy);
    assert_eq!(view.name, "Hill Giant");
    assert_eq!(view.pt(), (3, 3));
}

/// Tibalt, Cosmic Impostor: the emblem made as it enters keeps the cards its
/// +2 exiled playable, with mana of any color, after Tibalt has left.
#[test]
fn tibalt_emblem_keeps_exiled_cards_playable_after_tibalt_leaves() {
    use crate::support::{
        game::{move_card, move_to_hand, pin_library_top},
        inspect::{can_cast, permanent_of, zone_of},
        play::{cast_profiles, command},
    };
    use managym::{agent::action::Action, state::card::SpellProfile, state::zone::ZoneType};

    let mut s = five_color_setup(&[
        "Valki, God of Lies",
        "Hill Giant",
        "Ephemerate",
        "Gray Ogre",
    ]);
    let bear = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let flicker = pin_library_top(&mut s, 1, &["Ephemerate"])[0];
    let tibalt = move_to_hand(&mut s, "Valki, God of Lies");
    let top = pin_library_top(&mut s, 0, &["Hill Giant"])[0];
    s.set_player_mana_pool(0, "BBBBBBR");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(cast_profiles(&mut s, tibalt).contains(&SpellProfile::BackFace));
    command(&mut s, |action| {
        matches!(action, Action::CastSpell { object, profile, .. }
            if *object == tibalt && *profile == SpellProfile::BackFace)
    });
    settle(&mut s);
    let walker = permanent_of(&s, tibalt).expect("Tibalt on the battlefield");
    assert_eq!(
        crate::support::inspect::current_object(&s, tibalt).mana_value_with_x(0),
        7
    );
    assert_eq!(
        s.game().characteristics(walker).name,
        "Tibalt, Cosmic Impostor"
    );
    assert_eq!(s.zone_size(0, ZoneType::Command), 1);

    activate(&mut s, walker, 0);
    settle(&mut s);
    let top = crate::support::inspect::now(&s, top);
    assert_eq!(zone_of(&s, top), Some(ZoneType::Exile));

    s.set_player_mana_pool(0, "W");
    s.game_mut().scenario_refresh_priority().unwrap();
    let exiled = crate::support::inspect::now(&s, flicker);
    crate::support::play::cast_card(&mut s, exiled);
    assert!(s.choose_target(Target::Permanent(bear)));
    settle(&mut s);
    assert_eq!(
        zone_of(&s, flicker),
        Some(ZoneType::Graveyard),
        "rebound requires casting from hand"
    );
    assert_ne!(s.battlefield_permanents_named(0, "Gray Ogre")[0], bear);
    let _ = move_card(&mut s, tibalt, ZoneType::Graveyard);
    settle(&mut s);
    s.set_player_mana_pool(0, "WWWW");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, crate::support::inspect::now(&s, top)));
}

/// Birgi: each creature boasts twice on its controller's turn, but never a
/// third time; each cast adds {R} that survives the step change.
#[test]
fn birgi_lets_boast_twice_and_keeps_cast_mana_through_the_turn() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, move_to_hand},
        inspect::can_activate,
        play::{activate, attack_with, cast_card, pay_rest, resolve_everything, settle},
    };

    let mut s = combat_priority_setup(&[
        "Usher of the Fallen",
        "Birgi, God of Storytelling",
        "Hill Giant",
    ]);
    let usher = s.force_permanent_on_battlefield(0, "Usher of the Fallen");
    clear_summoning_sickness(&mut s, usher);
    s.force_permanent_on_battlefield(0, "Birgi, God of Storytelling");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, usher);
    settle(&mut s);
    for boast in 0..3 {
        s.set_player_mana_pool(0, "20WW");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(can_activate(&s, usher), boast < 2, "boast {boast}");
        if boast < 2 {
            activate(&mut s, usher, 0);
            pay_rest(&mut s);
            resolve_everything(&mut s);
        }
    }
    assert_eq!(
        s.battlefield_permanents_named(0, "Human Warrior Token")
            .len(),
        2
    );

    let giant = move_to_hand(&mut s, "Hill Giant");
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.set_player_mana_pool(0, "3R");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    cast_card(&mut s, giant);
    settle(&mut s);
    let kept = s.game().state.players[0]
        .mana_pool
        .expiry_total(managym::state::mana::ManaExpiry::EndOfTurn);
    assert_eq!(kept, 1, "Birgi's {{R}} stays until the turn ends");
    s.advance_to_active_step(0, StepKind::End);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
}

/// CR 603.3 / 605.1: Birgi's "whenever you cast a spell, add {R}" is a
/// triggered ability that uses the stack, not a mana ability.
#[test]
fn birgi_cast_trigger_waits_on_the_stack_before_adding_mana() {
    use crate::support::{
        game::move_to_hand,
        play::{cast_card, settle},
    };

    let mut s = five_color_setup(&["Birgi, God of Storytelling", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Birgi, God of Storytelling");
    let giant = move_to_hand(&mut s, "Hill Giant");
    s.set_player_mana_pool(0, "3R");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    cast_card(&mut s, giant);
    assert_eq!(
        s.game().state.stack_objects.len(),
        2,
        "spell and Birgi trigger"
    );
    assert_eq!(
        s.game().state.players[0].mana_pool.total(),
        0,
        "no {{R}} until the trigger resolves"
    );
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
}

/// Cast `front`'s back face from hand with `mana` and return its permanent.
fn cast_back_face(
    s: &mut crate::support::game::Scenario,
    front: &str,
    mana: &str,
) -> managym::state::game_object::PermanentId {
    use crate::support::{
        game::move_to_hand,
        inspect::permanent_of,
        play::{cast_profiles, command},
    };
    use managym::{agent::action::Action, state::card::SpellProfile};
    let card = move_to_hand(s, front);
    s.set_player_mana_pool(0, mana);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(cast_profiles(s, card).contains(&SpellProfile::BackFace));
    command(s, |action| {
        matches!(action, Action::CastSpell { object, profile, .. }
            if *object == card && *profile == SpellProfile::BackFace)
    });
    settle(s);
    permanent_of(s, card).expect("back face on the battlefield")
}

/// Tibalt's −3 exiles a target creature; −8 exiles every graveyard and adds
/// {R}{R}{R}.
#[test]
fn tibalt_minus_three_exiles_a_creature_and_minus_eight_exiles_graveyards() {
    use crate::support::{
        game::{force_new_card_in_hand, move_card, set_counters},
        inspect::{now, zone_of},
        play::{activate, resolve_top},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};

    let mut s = five_color_setup(&["Valki, God of Lies", "Hill Giant", "Gray Ogre"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let tibalt = cast_back_face(&mut s, "Valki, God of Lies", "BBBBBBR");
    set_counters(&mut s, tibalt, CounterKind::Loyalty, 8);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, tibalt, 1);
    assert!(s.choose_target(Target::Permanent(giant)));
    resolve_top(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());

    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let ogre = move_card(&mut s, ogre, ZoneType::Graveyard);
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    let tibalt = crate::support::inspect::permanent_named(&s, "Tibalt, Cosmic Impostor");
    set_counters(&mut s, tibalt, CounterKind::Loyalty, 8);
    s.set_player_mana_pool(0, "");
    activate(&mut s, tibalt, 2);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Exile));
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 0);
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), 0);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 3);
}

/// Harnfel: discarding a card exiles the top two cards, playable this turn.
#[test]
fn harnfel_discards_to_exile_two_cards_playable_this_turn() {
    use crate::support::{
        game::{force_new_card_in_hand, pin_library_top},
        inspect::{can_cast, now, zone_of},
        play::{activate, resolve_top},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Birgi, God of Storytelling", "Hill Giant", "Gray Ogre"]);
    let harnfel = cast_back_face(&mut s, "Birgi, God of Storytelling", "4R");
    let top = pin_library_top(&mut s, 0, &["Hill Giant", "Gray Ogre"]);
    force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    activate(&mut s, harnfel, 0);
    settle(&mut s);
    s.set_player_mana_pool(0, "RRRRRR");
    s.game_mut().scenario_refresh_priority().unwrap();
    if !crate::support::inspect::stack_text(&s).is_empty() {
        resolve_top(&mut s);
        settle(&mut s);
    }
    for card in top {
        let card = now(&s, card);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        assert!(can_cast(&s, card));
    }
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
}

/// Harnfel: the exiled cards that go unplayed stay exiled once the turn ends
/// and can no longer be cast; the discarded card is not among them.
#[test]
fn harnfel_unplayed_cards_stay_exiled_and_unplayable_next_turn() {
    use crate::support::{
        game::{force_new_card_in_hand, pin_library_top},
        inspect::{can_cast, now, zone_of},
        play::{activate, resolve_top},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Birgi, God of Storytelling", "Hill Giant", "Gray Ogre"]);
    let harnfel = cast_back_face(&mut s, "Birgi, God of Storytelling", "4R");
    let top = pin_library_top(&mut s, 0, &["Hill Giant", "Gray Ogre"]);
    let discarded = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    activate(&mut s, harnfel, 0);
    settle(&mut s);
    s.set_player_mana_pool(0, "RRRRRR");
    s.game_mut().scenario_refresh_priority().unwrap();
    if !crate::support::inspect::stack_text(&s).is_empty() {
        resolve_top(&mut s);
        settle(&mut s);
    }
    let discarded = now(&s, discarded);
    assert_eq!(zone_of(&s, discarded), Some(ZoneType::Graveyard));
    assert!(!can_cast(&s, discarded));

    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.set_player_mana_pool(0, "WWWWWW");
    s.game_mut().scenario_refresh_priority().unwrap();
    for card in top {
        let card = now(&s, card);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        assert!(!can_cast(&s, card));
    }
}

/// Harnfel: an exiled land is playable only while its controller still has a
/// land drop (CR 305.2), and the exiled cards stay playable after Harnfel
/// leaves the battlefield.
#[test]
fn harnfel_exiled_land_respects_the_land_drop_and_outlives_harnfel() {
    use crate::support::{
        game::{force_new_card_in_hand, move_card, pin_library_top},
        inspect::{can_cast, now},
        play::{activate, choose, resolve_top},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};

    for land_played_first in [true, false] {
        let mut s = five_color_setup(&[
            "Birgi, God of Storytelling",
            "Forest",
            "Plains",
            "Hill Giant",
            "Gray Ogre",
        ]);
        let harnfel = cast_back_face(&mut s, "Birgi, God of Storytelling", "4R");
        if land_played_first {
            let plains = force_new_card_in_hand(&mut s, 0, "Plains");
            s.game_mut().scenario_refresh_priority().unwrap();
            choose(
                &mut s,
                |a| matches!(a, Action::PlayLand { object, .. } if *object == plains),
            );
        }
        let top = pin_library_top(&mut s, 0, &["Forest", "Hill Giant"]);
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        activate(&mut s, harnfel, 0);
        settle(&mut s);
        s.set_player_mana_pool(0, "RRRRRR");
        s.game_mut().scenario_refresh_priority().unwrap();
        if !crate::support::inspect::stack_text(&s).is_empty() {
            resolve_top(&mut s);
            settle(&mut s);
        }
        let harnfel_object = s.game().state.permanents[harnfel]
            .as_ref()
            .expect("permanent")
            .object;
        let _ = move_card(&mut s, harnfel_object, ZoneType::Graveyard);
        settle(&mut s);
        let forest = now(&s, top[0]);
        let offered = s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PlayLand { object, .. } if *object == forest));
        assert_eq!(offered, !land_played_first);
        s.set_player_mana_pool(0, "WWWR");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            can_cast(&s, now(&s, top[1])),
            "Harnfel left; the exile stays playable"
        );
    }
}

/// Tibalt's −8 adds {R}{R}{R} even when every graveyard is already empty.
#[test]
fn tibalt_minus_eight_adds_mana_with_no_cards_to_exile() {
    use crate::support::{
        game::set_counters,
        play::{activate, resolve_top},
    };
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Valki, God of Lies"]);
    let tibalt = cast_back_face(&mut s, "Valki, God of Lies", "BBBBBBR");
    set_counters(&mut s, tibalt, CounterKind::Loyalty, 8);
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, tibalt, 2);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 3);
}

/// Valki: with no exiled creature card of mana value X, activating for that X
/// changes nothing.
#[test]
fn valki_with_no_creature_card_of_that_mana_value_does_nothing() {
    use crate::support::{
        game::{force_new_card_in_hand, move_to_hand},
        inspect::permanent_of,
        play::{cast_card, choose_mode},
    };

    let mut s = five_color_setup(&["Valki, God of Lies", "Hill Giant"]);
    let valki = move_to_hand(&mut s, "Valki, God of Lies");
    force_new_card_in_hand(&mut s, 1, "Hill Giant");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.set_player_mana_pool(0, "1B");
    cast_card(&mut s, valki);
    settle(&mut s);
    let valki_permanent = permanent_of(&s, valki).expect("Valki on the battlefield");
    s.set_player_mana_pool(0, "WW");
    activate(&mut s, valki_permanent, 0);
    choose_mode(&mut s, 2);
    settle(&mut s);
    assert_eq!(
        s.game().characteristics(valki_permanent).name,
        "Valki, God of Lies"
    );
}

/// Valki: if Valki leaves before its enter trigger resolves, the opponent
/// still reveals their hand but no card is exiled (ruling 2021-02-05).
#[test]
fn valki_leaving_before_the_trigger_resolves_exiles_nothing() {
    use crate::support::{
        game::{force_new_card_in_hand, move_card, move_to_hand},
        inspect::{now, zone_of},
        play::{cast_card, resolve_top, settle},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Valki, God of Lies", "Hill Giant"]);
    let valki = move_to_hand(&mut s, "Valki, God of Lies");
    let giant = force_new_card_in_hand(&mut s, 1, "Hill Giant");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.set_player_mana_pool(0, "1B");
    cast_card(&mut s, valki);
    resolve_top(&mut s);
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "Valki's enter trigger"
    );
    let _ = move_card(&mut s, valki, ZoneType::Graveyard);
    settle(&mut s);
    let giant = now(&s, giant);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Hand));
}

/// Valki: becoming a copy of a creature the turn Valki entered does not
/// let it attack (CR 302.6), since it has not been under its controller's
/// control since the turn began.
#[test]
fn valki_copy_keeps_summoning_sickness_from_when_valki_entered() {
    use crate::support::{
        game::{force_new_card_in_hand, move_to_hand},
        inspect::permanent_of,
        play::{cast_card, choose_mode},
    };

    let mut s = five_color_setup(&["Valki, God of Lies", "Hill Giant"]);
    let valki = move_to_hand(&mut s, "Valki, God of Lies");
    force_new_card_in_hand(&mut s, 1, "Hill Giant");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.set_player_mana_pool(0, "1B");
    cast_card(&mut s, valki);
    settle(&mut s);
    let valki_permanent = permanent_of(&s, valki).expect("Valki on the battlefield");
    s.set_player_mana_pool(0, "WWWW");
    activate(&mut s, valki_permanent, 0);
    choose_mode(&mut s, 4);
    settle(&mut s);
    assert_eq!(s.game().characteristics(valki_permanent).name, "Hill Giant");
    assert!(
        s.game().state.permanents[valki_permanent]
            .as_ref()
            .expect("permanent")
            .without_continuous_control,
        "the copy entered this turn and cannot attack"
    );
}

/// Valki, rulings 2021-02-05: with two creature cards exiled (Starfield
/// Vocalist doubles the enter trigger), the exiled card is chosen as the
/// ability resolves, so Valki can be activated in response to itself and
/// copy a different creature each time.
#[test]
fn valki_activated_in_response_to_itself_chooses_on_resolution() {
    use crate::support::{
        game::{force_new_card_in_hand, move_to_hand},
        inspect::permanent_of,
        play::{cast_card, choose_mode},
    };

    let mut s = five_color_setup(&[
        "Valki, God of Lies",
        "Starfield Vocalist",
        "Hill Giant",
        "Giant Spider",
    ]);
    s.force_permanent_on_battlefield(0, "Starfield Vocalist");
    let valki = move_to_hand(&mut s, "Valki, God of Lies");
    force_new_card_in_hand(&mut s, 1, "Hill Giant");
    force_new_card_in_hand(&mut s, 1, "Giant Spider");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.set_player_mana_pool(0, "1B");
    cast_card(&mut s, valki);
    settle(&mut s);
    let valki_permanent = permanent_of(&s, valki).expect("Valki on the battlefield");
    s.set_player_mana_pool(0, "WWWWWWWW");
    activate(&mut s, valki_permanent, 0);
    choose_mode(&mut s, 4);
    activate(&mut s, valki_permanent, 0);
    choose_mode(&mut s, 4);
    // Nothing is chosen on activation: Valki is still Valki with both abilities stacked.
    assert_eq!(
        s.game().characteristics(valki_permanent).name,
        "Valki, God of Lies"
    );
    // The exiled card is chosen as the ability resolves (LookAndSelect), not on activation.
    crate::support::play::resolve_top(&mut s);
    assert_eq!(
        s.action_space().kind,
        managym::agent::action::ActionSpaceKind::LookAndSelect
    );
    assert_eq!(s.action_space().actions.len(), 2);
    s.step_action(0);
    let first = s.game().characteristics(valki_permanent).name.to_string();
    assert!(
        ["Hill Giant", "Giant Spider"].contains(&first.as_str()),
        "{first}"
    );
    assert_eq!(
        s.action_space().kind,
        managym::agent::action::ActionSpaceKind::Priority
    );
    // Priority between the two abilities (the stack still holds the other one).
    crate::support::play::resolve_top(&mut s);
    assert_eq!(
        s.action_space().kind,
        managym::agent::action::ActionSpaceKind::LookAndSelect
    );
    s.step_action(1);
    let second = s.game().characteristics(valki_permanent).name.to_string();
    assert!(
        ["Hill Giant", "Giant Spider"].contains(&second.as_str()),
        "{second}"
    );
    assert_ne!(
        first, second,
        "each resolution copies a different exiled creature"
    );
}

/// Clarion Spirit triggers on exactly your second spell each turn, even when
/// the first was countered, and not when it is itself the second spell.
#[test]
fn clarion_spirit_triggers_on_the_second_spell_only() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, settle},
    };
    use managym::state::player::ManaPayment;
    for (order, spirits) in [
        (["Clarion Spirit", "Brainstorm", "Brainstorm"], 1),
        (["Brainstorm", "Clarion Spirit", "Brainstorm"], 0),
        (["Brainstorm", "Brainstorm", "Clarion Spirit"], 0),
    ] {
        let mut s = five_color_setup(&["Clarion Spirit", "Brainstorm"]);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        for name in order {
            let card = force_new_card_in_hand(&mut s, 0, name);
            cast_card(&mut s, card);
            settle(&mut s);
        }
        let tokens = s.battlefield_permanents_named(0, "Spirit Token").len();
        assert_eq!(tokens, spirits, "order {order:?}");
    }
}

mod vorinclex_monstrous_raider {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, Scenario},
        inspect::counters_of,
        play::{cast_card, choose_replacement, resolve_everything, spend_colorless},
    };
    use managym::{
        flow::{event::GameEvent, turn::StepKind},
        state::{
            game_object::{PermanentId, Target},
            permanent::CounterKind,
        },
    };

    const VORINCLEX: &str = "Vorinclex, Monstrous Raider";
    const ROT: &str = "Blight Rot";
    const OGRE: &str = "Gray Ogre";

    /// `caster` casts Blight Rot (four -1/-1 counters, CR 122.1) on `target`.
    fn rot(s: &mut Scenario, caster: usize, target: PermanentId) {
        s.set_player_mana_pool(caster, "20WWWWUUUUBBBBRRRRGGGG");
        let card = force_new_card_in_hand(s, caster, ROT);
        cast_card(s, card);
        assert!(s.choose_target(Target::Permanent(target)));
        spend_colorless(s);
        resolve_everything(s);
    }

    /// Counters the last placements put on `permanent` (the Ogre dies to them).
    fn put(s: &Scenario, permanent: PermanentId) -> i32 {
        s.game()
            .state
            .events
            .iter()
            .filter_map(|e| match e {
                GameEvent::CountersPut {
                    permanent: p,
                    count,
                    ..
                } if *p == permanent => Some(*count),
                _ => None,
            })
            .sum()
    }

    fn at_main(player: usize, names: &[&str]) -> Scenario {
        let mut s = five_color_setup(names);
        if player != 0 {
            s.advance_to_active_step(player, StepKind::Main);
        }
        s
    }

    /// "If you would put counters on a permanent or player, put twice that many": the
    /// controller's counters double on their own and on an opponent's permanent.
    #[test]
    fn you_put_twice_as_many_counters_on_any_permanent() {
        let mut s = at_main(0, &[VORINCLEX, ROT, OGRE]);
        s.force_permanent_on_battlefield(0, VORINCLEX);
        let mine = s.force_permanent_on_battlefield(0, OGRE);
        let theirs = s.force_permanent_on_battlefield(1, OGRE);
        rot(&mut s, 0, mine);
        rot(&mut s, 0, theirs);
        assert_eq!(put(&s, mine), 8);
        assert_eq!(put(&s, theirs), 8);
    }

    /// An opponent's counters are halved, rounded down, on either side's permanent.
    #[test]
    fn opponent_puts_half_as_many_counters_on_any_permanent() {
        let mut s = at_main(1, &[VORINCLEX, ROT, OGRE]);
        s.force_permanent_on_battlefield(0, VORINCLEX);
        let mine = s.force_permanent_on_battlefield(0, OGRE);
        let theirs = s.force_permanent_on_battlefield(1, OGRE);
        rot(&mut s, 1, mine);
        rot(&mut s, 1, theirs);
        assert_eq!(put(&s, mine), 2);
        assert_eq!(put(&s, theirs), 2);
    }

    /// Counters put on a player follow the same rule: Fynn's two poison counters
    /// double for the Vorinclex controller and halve for an opponent.
    #[test]
    fn poison_counters_on_a_player_double_or_halve() {
        use crate::support::{
            game::clear_summoning_sickness,
            play::{attack_with, pass_until},
        };
        use managym::agent::action::ActionSpaceKind;
        for (vorinclex_seat, expected) in [(0, 4), (1, 1)] {
            let mut s = five_color_setup(&[VORINCLEX, "Fynn, the Fangbearer"]);
            s.force_permanent_on_battlefield(vorinclex_seat, VORINCLEX);
            let fynn = s.force_permanent_on_battlefield(0, "Fynn, the Fangbearer");
            clear_summoning_sickness(&mut s, fynn);
            pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
            attack_with(&mut s, fynn);
            while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
                s.decline_block();
            }
            s.advance_to_step(StepKind::EndOfCombat);
            assert_eq!(
                s.game().state.players[1].counters.get(CounterKind::Poison),
                expected,
                "Vorinclex under seat {vorinclex_seat}"
            );
        }
    }

    /// Entering planeswalkers get their loyalty counters through the replacement
    /// (CR 122.6): 3 doubles to 6 for the controller, and a +1 then adds 2.
    #[test]
    fn planeswalker_loyalty_doubles_on_entry_and_on_plus_one() {
        use crate::support::play::{activate, settle};
        let mut s = at_main(0, &[VORINCLEX, "Liliana of the Veil"]);
        s.force_permanent_on_battlefield(0, VORINCLEX);
        let card = force_new_card_in_hand(&mut s, 0, "Liliana of the Veil");
        cast_card(&mut s, card);
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        let walker = s.battlefield_permanents_named(0, "Liliana of the Veil")[0];
        assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 6);
        activate(&mut s, walker, 0);
        settle(&mut s);
        assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 8);
    }

    /// An opponent's walker enters with half its loyalty (3 -> 1); its +1 is
    /// halved to 0 so loyalty stays 1 and no counters are put (CR 616.1e).
    #[test]
    fn opponents_planeswalker_enters_with_half_and_plus_one_adds_nothing() {
        use crate::support::play::{activate, settle};
        let mut s = at_main(1, &[VORINCLEX, "Liliana of the Veil"]);
        s.force_permanent_on_battlefield(0, VORINCLEX);
        s.set_player_mana_pool(1, "20WWWWUUUUBBBBRRRRGGGG");
        let card = force_new_card_in_hand(&mut s, 1, "Liliana of the Veil");
        cast_card(&mut s, card);
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        let walker = s.battlefield_permanents_named(1, "Liliana of the Veil")[0];
        assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 1);
        s.game_mut().state.events.clear();
        activate(&mut s, walker, 0);
        settle(&mut s);
        assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 1);
        assert!(!s.game().state.events.iter().any(
            |e| matches!(e, GameEvent::CountersPut { permanent, .. } if *permanent == walker)
        ));
    }

    /// CR 616.1: with a Vorinclex on each side, player 1's Liliana enters with 3
    /// loyalty; the entering permanent's controller picks the order, so the
    /// double-then-halve line keeps 3 and the halve-then-double line leaves 2.
    #[test]
    fn mirrored_vorinclex_lets_the_permanents_controller_order_double_and_half() {
        let mut results = Vec::new();
        for pick in 0..2 {
            let mut s = at_main(1, &[VORINCLEX, "Liliana of the Veil"]);
            s.force_permanent_on_battlefield(0, VORINCLEX);
            s.force_permanent_on_battlefield(1, VORINCLEX);
            s.set_player_mana_pool(1, "20WWWWUUUUBBBBRRRRGGGG");
            let card = force_new_card_in_hand(&mut s, 1, "Liliana of the Veil");
            cast_card(&mut s, card);
            spend_colorless(&mut s);
            choose_replacement(&mut s, pick);
            resolve_everything(&mut s);
            let walker = s.battlefield_permanents_named(1, "Liliana of the Veil")[0];
            results.push(counters_of(&s, walker, CounterKind::Loyalty));
        }
        results.sort();
        assert_eq!(results, [2, 3]);
    }
}

#[test]
fn showdown_instant_permission_ends_after_your_next_end_step() {
    use crate::support::{
        game::pin_library_top,
        inspect::{can_cast, zone_of},
        play::{cast, spend_colorless},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Showdown of the Skalds", "Lightning Bolt"]);
    let bolt = pin_library_top(&mut s, 0, &["Lightning Bolt"])[0];
    cast(&mut s, "Showdown of the Skalds");
    spend_colorless(&mut s);
    settle(&mut s);
    for (player, allowed) in [(1, true), (0, true), (1, false)] {
        s.advance_to_active_step(player, StepKind::End);
        s.set_player_mana_pool(0, "R");
        s.game_mut().scenario_refresh_priority().unwrap();
        if player == 1 {
            s.pass_priority();
        }
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
        assert_eq!(can_cast(&s, bolt), allowed);
    }
}

mod mtgo_pioneer_3 {
    #[allow(unused_imports)]
    use crate::support::{game::*, inspect::*, play::*};
    #[allow(unused_imports)]
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    #[test]
    fn reidane_taxes_only_opposing_large_noncreature_spells() {
        let mut s = five_color_setup(&["Reidane, God of the Worthy", "Wrath of God", "Serra Angel"]);
        let wrath = move_to_hand(&mut s, "Wrath of God");
        assert!(castable_with_pool(&mut s, "WWWW", wrath));
        s.force_permanent_on_battlefield(1, "Reidane, God of the Worthy");
        assert!(!castable_with_pool(&mut s, "WWWW", wrath));
        assert!(castable_with_pool(&mut s, "WWWWWW", wrath));
        let angel = move_to_hand(&mut s, "Serra Angel");
        assert!(castable_with_pool(&mut s, "WWWWW", angel));
    }

    #[test]
    fn valkmira_prevents_one_and_taxes_targeting() {
        let mut s = five_color_setup(&["Reidane, God of the Worthy", "Shock"]);
        let front = move_to_hand(&mut s, "Reidane, God of the Worthy");
        let back = cast_profiles(&mut s, front).pop().unwrap();
        cast_profile(&mut s, front, back);
        pay_rest(&mut s);
        settle(&mut s);
        permanent_named(&s, "Valkmira, Protector's Shield");
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(1, "RR");
        force_new_card_in_hand(&mut s, 1, "Shock");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(&mut s, |a| matches!(a, Action::CastSpell { .. }));
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        pay_rest(&mut s);
        resolve_top(&mut s);
        pay_or_decline(&mut s, true);
        settle(&mut s);
        s.assert_life(0, 19);
    }
}
