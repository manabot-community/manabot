//! Tests for cards filed in `src/j25.rs`.

use crate::support::{
    game::five_color_setup,
    inspect::{card_of, keywords, offered_cards, permanent},
    play::{cast, resolve_top, select_card, settle, spend_colorless},
};
use managym::state::{card::Keyword, game_object::Target, stack_object::StackObject};

#[test]
fn cr_707_10e_frontline_heroism_chooses_one_of_two_created_soldiers() {
    let mut s = five_color_setup(&[
        "Anointed Procession",
        "Frontline Heroism",
        "Moment of Triumph",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Anointed Procession");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "2R");
    cast(&mut s, "Frontline Heroism");
    spend_colorless(&mut s);
    settle(&mut s);
    let old_soldiers = s.battlefield_permanents_named(0, "Soldier Token");
    assert_eq!(old_soldiers.len(), 2);

    s.set_player_mana_pool(0, "W");
    cast(&mut s, "Moment of Triumph");
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_top(&mut s);
    let soldiers: Vec<_> = s
        .battlefield_permanents_named(0, "Soldier Token")
        .into_iter()
        .filter(|id| !old_soldiers.contains(id))
        .collect();
    let [first, second] = soldiers[..] else {
        panic!("expected two new Soldiers")
    };
    let offered = offered_cards(&s);
    for id in soldiers {
        assert!(keywords(&s, id).has(Keyword::Haste));
        assert!(offered.contains(&card_of(&s, id)));
    }
    assert_eq!(offered.len(), 2);
    assert!(matches!(
        s.game().state.stack_objects.as_slice(),
        [StackObject::Spell(_), StackObject::TriggeredAbility(_)]
    ));
    for (chosen, other) in [(first, second), (second, first)] {
        let mut branch = s.clone();
        let choice = permanent(&branch, chosen).object;
        select_card(&mut branch, choice);
        let [StackObject::Spell(_), StackObject::Spell(copy)] =
            branch.game().state.stack_objects.as_slice()
        else {
            panic!("the spell and its copy remain after the trigger resolves")
        };
        assert_eq!(copy.answers.chosen, [Target::Permanent(chosen)]);
        resolve_top(&mut branch);
        assert_eq!(branch.game().characteristics(chosen).power, 3);
        assert_eq!(branch.game().characteristics(other).power, 1);
        assert_eq!(branch.game().characteristics(ogre).power, 2);
        branch.assert_life(0, 22);
        settle(&mut branch);
        assert_eq!(branch.game().characteristics(ogre).power, 4);
        branch.assert_life(0, 24);
    }
}

#[test]
fn frontline_heroism_still_makes_a_soldier_when_the_original_is_countered() {
    let mut s = five_color_setup(&[
        "Frontline Heroism",
        "Moment of Triumph",
        "Gray Ogre",
        "Counterspell",
    ]);
    s.force_permanent_on_battlefield(0, "Frontline Heroism");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let spell = cast(&mut s, "Moment of Triumph");
    assert!(s.choose_target(Target::Permanent(ogre)));
    assert!(matches!(
        s.game().state.stack_objects.as_slice(),
        [StackObject::Spell(_), StackObject::TriggeredAbility(_)]
    ));
    s.set_player_mana_pool(1, "UU");
    crate::counter_pending_spell(&mut s, spell, 1);
    assert!(matches!(
        s.game().state.stack_objects.as_slice(),
        [StackObject::TriggeredAbility(_)]
    ));
    settle(&mut s);
    let [soldier] = s.battlefield_permanents_named(0, "Soldier Token")[..] else {
        panic!("one Soldier");
    };
    assert_eq!(s.game().characteristics(ogre).pt(), (2, 2));
    assert_eq!(s.game().characteristics(soldier).pt(), (3, 3));
    s.assert_life(0, 22);
}

#[test]
fn frontline_heroism_retargets_every_occurrence_of_the_same_target() {
    use crate::support::{game::move_to_hand, play::cast_card};
    use managym::state::{
        ability::{Effect, ObjectSelector, TargetRequirement, TargetSpec},
        effect::Modification,
    };

    for same_creature in [false, true] {
        let mut s = five_color_setup(&["Frontline Heroism", "Moment of Triumph", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Frontline Heroism");
        let original = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let other = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let spell = move_to_hand(&mut s, "Moment of Triumph");
        // Separate instances of "target" can name the same object (CR 115.3).
        s.game_mut().state[spell].spell_effects = (0..2)
            .map(|index| Effect::TargetClause {
                requirement: Box::new(TargetRequirement::one(TargetSpec::creature())),
                effects: vec![Effect::until_end_of_turn(
                    ObjectSelector::ClauseTarget(index),
                    Modification::pump(1, 0),
                )],
            })
            .collect::<Vec<_>>()
            .into();
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(original)));
        assert!(s.choose_target(Target::Permanent(if same_creature {
            original
        } else {
            other
        })));

        if same_creature {
            resolve_top(&mut s);
            let [soldier] = s.battlefield_permanents_named(0, "Soldier Token")[..] else {
                panic!("one Soldier");
            };
            let [StackObject::Spell(_), StackObject::Spell(copy)] =
                s.game().state.stack_objects.as_slice()
            else {
                panic!("the spell and its copy remain after the trigger resolves");
            };
            assert_eq!(copy.answers.chosen, [Target::Permanent(soldier); 2]);
            resolve_top(&mut s);
            assert_eq!(s.game().characteristics(soldier).pt(), (3, 1));
            assert_eq!(s.game().characteristics(original).pt(), (2, 2));
        } else {
            settle(&mut s);
            assert!(s
                .battlefield_permanents_named(0, "Soldier Token")
                .is_empty());
        }
    }
}

#[test]
fn frontline_heroism_copies_an_aura_spell_without_doubling_the_aura_token() {
    use crate::support::inspect::{hand, permanent_of};
    use managym::state::{game_object::ObjectKind, player::ManaPayment};

    let mut s = five_color_setup(&[
        "Frontline Heroism",
        "Anointed Procession",
        "Sheltering Boughs",
        "Gray Ogre",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Frontline Heroism");
    s.force_permanent_on_battlefield(0, "Anointed Procession");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let aura = cast(&mut s, "Sheltering Boughs");
    assert!(s.choose_target(Target::Permanent(ogre)));
    let before = hand(&s, 0).len();
    resolve_top(&mut s);
    let soldiers = s.battlefield_permanents_named(0, "Soldier Token");
    assert_eq!(soldiers.len(), 2);
    let soldier = card_of(&s, soldiers[0]);
    select_card(&mut s, soldier);
    settle(&mut s);

    assert_eq!(hand(&s, 0).len(), before + 2, "both Auras enter");
    let original = permanent_of(&s, aura).unwrap();
    let auras = s.battlefield_permanents_named(0, "Sheltering Boughs");
    assert_eq!(
        auras.len(),
        2,
        "Procession doubles the Soldier, not the Aura"
    );
    let copy = auras.into_iter().find(|&id| id != original).unwrap();
    assert_eq!(s.game().state[card_of(&s, copy)].kind(), ObjectKind::Token);
    assert_eq!(permanent(&s, copy).attached_object(), Some(soldier));
    assert_eq!(
        permanent(&s, original).attached_object(),
        Some(card_of(&s, ogre))
    );
}

/// Plagon draws for each creature with toughness greater than power, and its
/// ability makes a 2/1 assign combat damage equal to its toughness (CR 510.1a).
#[test]
fn plagon_counts_toughness_heavy_creatures_and_assigns_by_toughness() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::hand,
        play::{activate_named, attack_with, enter_and_settle},
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Plagon, Lord of the Beach", "Savannah Lions", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Savannah Lions");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let before = hand(&s, 0).len();
    enter_and_settle(&mut s, "Plagon, Lord of the Beach");
    // Plagon itself (0/3) is the only creature with toughness above power.
    assert_eq!(hand(&s, 0).len(), before + 1);
    let lions = s.battlefield_permanents_named(0, "Savannah Lions")[0];
    s.set_player_mana_pool(0, "W");
    activate_named(&mut s, "Plagon, Lord of the Beach", 0);
    assert!(s.choose_target(Target::Permanent(lions)));
    settle(&mut s);
    clear_summoning_sickness(&mut s, lions);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, lions);
    s.advance_to_active_step(0, StepKind::End);
    s.assert_life(1, 20 - 1);
}

/// Plagon's ability changes only the combat damage a creature assigns; a fight
/// still deals damage equal to its real power (CR 701.14a, 510.1a).
#[test]
fn plagon_does_not_change_fight_damage() {
    use crate::support::play::{activate_named, cast, enter_and_settle, resolve_top, settle};
    let mut s = five_color_setup(&[
        "Plagon, Lord of the Beach",
        "Savannah Lions",
        "Gray Ogre",
        "The Last Agni Kai",
    ]);
    let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    enter_and_settle(&mut s, "Plagon, Lord of the Beach");
    s.set_player_mana_pool(0, "W");
    activate_named(&mut s, "Plagon, Lord of the Beach", 0);
    assert!(s.choose_target(Target::Permanent(lions)));
    settle(&mut s);
    s.set_player_mana_pool(0, "1R");
    cast(&mut s, "The Last Agni Kai");
    assert!(s.choose_target(Target::Permanent(lions)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_top(&mut s);
    settle(&mut s);
    // Lions' real power is 2, so the 2/2 Ogre dies even though combat damage
    // would be assigned by toughness (1).
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

/// Scythecat Cub (CR 603.4, 608.2b): the second resolution this turn
/// doubles the counters; a fizzled trigger does not resolve.
mod scythecat_cub {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, move_card, Scenario},
        inspect::{counters, library_card},
        play::{cast_card, resolve_top, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            game_object::{PermanentId, Target},
            zone::ZoneType,
        },
    };

    fn land_until_stacked(s: &mut Scenario) {
        let id = library_card(s, 0, "Forest");
        move_card(s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        if !s.game().state.pending_triggers.is_empty() {
            s.pass_priority();
        }
    }

    /// Play a land and settle, targeting `target` each time asked.
    fn landfall(s: &mut Scenario, target: PermanentId) {
        land_until_stacked(s);
        for _ in 0..40 {
            match s.action_space().kind {
                ActionSpaceKind::ChooseTarget => {
                    assert!(s.choose_target(Target::Permanent(target)))
                }
                ActionSpaceKind::Priority if s.game().state.stack_objects.is_empty() => return,
                _ => s.step_action(0),
            }
        }
        panic!("landfall did not settle");
    }

    fn board() -> (Scenario, PermanentId, PermanentId) {
        let mut s = five_color_setup(&["Scythecat Cub", "Gray Ogre", "Lightning Bolt"]);
        let cub = s.force_permanent_on_battlefield(0, "Scythecat Cub");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        (s, cub, ogre)
    }

    #[test]
    fn first_adds_one_second_doubles_third_adds_one() {
        let (mut s, cub, _) = board();
        landfall(&mut s, cub);
        assert_eq!(counters(&s, cub), 1);
        landfall(&mut s, cub);
        assert_eq!(counters(&s, cub), 2);
        landfall(&mut s, cub);
        assert_eq!(counters(&s, cub), 3);
    }

    #[test]
    fn the_second_resolution_can_target_another_creature() {
        let (mut s, cub, ogre) = board();
        landfall(&mut s, cub);
        landfall(&mut s, ogre);
        assert_eq!(counters(&s, ogre), 0, "doubling zero counters adds none");
        assert_eq!(counters(&s, cub), 1);
    }

    #[test]
    fn a_fizzled_trigger_does_not_count_as_a_resolution() {
        let (mut s, cub, ogre) = board();
        land_until_stacked(&mut s);
        assert!(s.choose_target(Target::Permanent(ogre)));
        // The opponent holds priority with the trigger on the stack.
        let spell = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_top(&mut s);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert_eq!(counters(&s, cub), 0);
        landfall(&mut s, cub);
        assert_eq!(counters(&s, cub), 1, "the next resolution is the first");
    }
}

/// Ivora, Insatiable Heir: Blood on entering, +1/+1 for each discard.
mod ivora_insatiable_heir {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{counters_of, permanent_named},
        play::{activate_first, enter_and_settle, settle},
    };
    use managym::state::permanent::CounterKind;

    #[test]
    fn entering_creates_blood_and_discarding_it_grows_ivora() {
        let mut s = five_color_setup(&["Ivora, Insatiable Heir", "Gray Ogre"]);
        let ivora = {
            enter_and_settle(&mut s, "Ivora, Insatiable Heir");
            permanent_named(&s, "Ivora, Insatiable Heir")
        };
        assert_eq!(s.battlefield_permanents_named(0, "Blood Token").len(), 1);
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let blood = permanent_named(&s, "Blood Token");
        activate_first(&mut s, blood);
        settle(&mut s);
        assert_eq!(counters_of(&s, ivora, CounterKind::PlusOnePlusOne), 1);
    }
}

mod phantasmal_shieldback {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, hand, now, zone_of},
        play::{bolt, settle},
    };
    use managym::state::zone::ZoneType;

    /// Targeting it sacrifices it first; the Bolt fizzles and it draws a card.
    #[test]
    fn sacrifices_when_targeted_and_draws() {
        let mut s = five_color_setup(&["Phantasmal Shieldback", "Lightning Bolt"]);
        let shieldback = s.force_permanent_on_battlefield(0, "Phantasmal Shieldback");
        let card = card_of(&s, shieldback);
        let before = hand(&s, 0).len();
        bolt(&mut s, shieldback);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Graveyard));
        assert_eq!(hand(&s, 0).len(), before + 1);
    }
}

mod anep {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{library, zone_of},
        play::settle,
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::zone::ZoneType,
    };

    const ANEP: &str = "Anep, Vizier of Hazoret";

    fn exert_attack(
        s: &mut crate::support::game::Scenario,
        anep: managym::state::game_object::PermanentId,
        exert: bool,
    ) {
        while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
            let index = s.action_space().actions.iter().position(|action| {
                matches!(action, Action::DeclareAttacker { permanent, attack: Some(_), exert: e, .. }
                    if *permanent == anep && *e == exert)
            });
            match index {
                Some(index) => s.step_action(index),
                None => s.decline_attack(),
            }
        }
    }

    #[test]
    fn exerting_exiles_the_top_two_cards_and_a_plain_attack_does_not() {
        for (exert, exiled) in [(true, 2), (false, 0)] {
            let mut s = five_color_setup(&[ANEP]);
            let anep = s.force_permanent_on_battlefield(0, ANEP);
            clear_summoning_sickness(&mut s, anep);
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            let top_two: Vec<_> = library(&s, 0).iter().rev().take(2).copied().collect();
            exert_attack(&mut s, anep, exert);
            settle(&mut s);
            let in_exile = top_two
                .iter()
                .filter(|o| zone_of(&s, **o) == Some(ZoneType::Exile))
                .count();
            assert_eq!(in_exile, exiled, "exert={exert}");
        }
    }
    /// CR 305.1, 117.1: the exile permission does not change timing: an exiled
    /// land is playable in a main phase with an empty stack, not during combat.
    #[test]
    fn an_exiled_land_can_be_played_only_in_a_main_phase() {
        use crate::support::{game::pin_top, inspect::can_play_land};
        let mut s = five_color_setup(&[ANEP, "Forest", "Hill Giant"]);
        let anep = s.force_permanent_on_battlefield(0, ANEP);
        clear_summoning_sickness(&mut s, anep);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        let top = pin_top(&mut s, &["Forest", "Hill Giant"]);
        exert_attack(&mut s, anep, true);
        settle(&mut s);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
        assert!(!can_play_land(&s, top[0]), "not during combat");
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        assert!(can_play_land(&s, top[0]), "in the second main phase");
    }
}
