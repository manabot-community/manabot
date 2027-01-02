//! Tests for cards filed in `src/ltr.rs`, in card order.

use crate::support::{
    game::five_color_setup,
    inspect::zone_of,
    play::{cast, cast_only, settle, spend_colorless},
};
use managym::state::{game_object::Target, zone::ZoneType};

/// Reprieve removes the spell from the stack, so it never resolves, and draws.
#[test]
fn reprieve_returns_the_spell_to_its_owners_hand_and_draws() {
    let mut s = five_color_setup(&["Craw Wurm", "Reprieve"]);
    let wurm = cast(&mut s, "Craw Wurm");
    spend_colorless(&mut s);
    s.force_card_in_hand(1, "Reprieve");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    let hand = s.zone_size(1, ZoneType::Hand);
    cast_only(&mut s);
    assert!(s.choose_target(Target::StackSpell(wurm)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, wurm), Some(ZoneType::Hand));
    assert!(s.battlefield_permanents_named(0, "Craw Wurm").is_empty());
    assert_eq!(s.zone_size(1, ZoneType::Hand), hand);
}

/// Lotho triggers on either player's second spell each turn, not the first.
#[test]
fn lotho_pays_off_on_the_second_spell_of_the_turn() {
    use crate::support::play::cast_owned;

    let mut s = five_color_setup(&["Lotho, Corrupt Shirriff", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Lotho, Corrupt Shirriff");
    let life = s.life(0);
    cast_owned(&mut s, "Gray Ogre");
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
    cast_owned(&mut s, "Gray Ogre");
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    s.assert_life(0, life - 1);
}

/// Stern Scolding counters a creature spell with power or toughness 2 or
/// less: a 0/8 qualifies by power, a 3/3 by neither.
#[test]
fn stern_scolding_checks_power_or_toughness_of_creature_spells() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{can_cast, offered_targets, zone_of},
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_unfunded_setup(&["Stern Scolding", "Hill Giant"]);
    s.set_player_mana_pool(0, "3R");
    cast(&mut s, "Hill Giant");
    s.set_player_mana_pool(0, "U");
    let scolding = force_new_card_in_hand(&mut s, 0, "Stern Scolding");
    assert!(!can_cast(&s, scolding));

    let mut s = five_color_unfunded_setup(&["Stern Scolding", "Wall of Stone"]);
    s.set_player_mana_pool(0, "1RR");
    let wall = cast(&mut s, "Wall of Stone");
    s.set_player_mana_pool(0, "U");
    cast(&mut s, "Stern Scolding");
    assert_eq!(offered_targets(&s), vec![Target::StackSpell(wall)]);
    assert!(s.choose_target(Target::StackSpell(wall)));
    settle(&mut s);
    assert_eq!(zone_of(&s, wall), Some(ZoneType::Graveyard));
}

mod the_bath_song {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{hand, library},
        play::{cast, next_precombat_main_of, resolve_top, settle},
    };
    use managym::state::player::ManaPayment;

    /// Chapters I and II loot (draw two, discard one); III shuffles targeted
    /// graveyard cards into the library and adds {U}{U}.
    #[test]
    fn loots_twice_then_shuffles_the_graveyard_back_and_adds_mana() {
        let mut s = five_color_setup(&["The Bath Song", "Gray Ogre", "Lightning Bolt"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        cast(&mut s, "The Bath Song");
        let hand_before = hand(&s, 0).len();
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), hand_before + 1, "draw 2, discard 1");
        let library_before = library(&s, 0).len();
        next_precombat_main_of(&mut s, 0);
        assert!(library(&s, 0).len() <= library_before + 1);
        next_precombat_main_of(&mut s, 0);
        assert!(s
            .battlefield_permanents_named(0, "The Bath Song")
            .is_empty());
    }

    /// Drive The Bath Song to its third chapter with `targets` in the graveyard
    /// and return the scenario with the chapter ability on the stack.
    fn chapter_three_on_stack() -> crate::support::game::Scenario {
        use crate::support::{game::clear_summoning_sickness, inspect::counters_of};
        use managym::state::permanent::CounterKind;
        let mut s = five_color_setup(&["The Bath Song", "Gray Ogre", "Lightning Bolt"]);
        let saga = s.force_permanent_on_battlefield(0, "The Bath Song");
        clear_summoning_sickness(&mut s, saga);
        s.game_mut()
            .state
            .change_counters(saga, CounterKind::Lore, 2);
        plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        let turn = s.game().state.turn.turn_number;
        s.advance_until(
            |s| {
                s.game().state.turn.turn_number > turn
                    && s.active_player() == 0
                    && !s.game().state.stack_objects.is_empty()
            },
            "chapter III never reached the stack".to_string(),
        );
        assert_eq!(counters_of(&s, saga, CounterKind::Lore), 3);
        s
    }

    /// Ruling 2023-06-16: chapter III may target nothing and still add {U}{U}.
    #[test]
    fn final_chapter_with_no_targets_still_adds_mana() {
        use managym::agent::action::ActionSpaceKind;
        let mut s = chapter_three_on_stack();
        let graveyard = s.zone_size(0, managym::state::zone::ZoneType::Graveyard);
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            s.step_action(
                s.action_space()
                    .actions
                    .iter()
                    .position(|a| matches!(a, managym::agent::action::Action::Decline { .. }))
                    .expect("zero targets is legal"),
            );
        }
        resolve_top(&mut s);
        assert_eq!(
            s.game().state.players[0].mana_pool.mana(),
            &managym::state::mana::Mana::parse("UU")
        );
        assert_eq!(
            s.zone_size(0, managym::state::zone::ZoneType::Graveyard),
            graveyard,
            "nothing was shuffled away"
        );
    }

    /// Ruling 2023-06-16: chapter III is not a mana ability; it uses the stack
    /// and gives the opponent priority before any mana is added.
    #[test]
    fn final_chapter_uses_the_stack_and_is_not_a_mana_ability() {
        let s = chapter_three_on_stack();
        assert!(!s.game().state.stack_objects.is_empty());
        assert!(s.game().state.players[0].mana_pool.mana().total() == 0);
    }
}

/// Bill the Pony: sacrificing a Food makes the target assign combat damage by
/// toughness, even when toughness is lower than power (CR 510.1a).
#[test]
fn bill_the_pony_assigns_toughness_even_when_lower_than_power() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{activate_named, attack_with, enter_and_settle},
    };
    use managym::flow::turn::StepKind;
    for (name, expected) in [("Savannah Lions", 1), ("Bill the Pony", 4)] {
        let mut s = five_color_setup(&["Bill the Pony", "Savannah Lions"]);
        enter_and_settle(&mut s, "Bill the Pony");
        let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 2);
        let target = if name == "Bill the Pony" {
            crate::support::inspect::permanent_named(&s, "Bill the Pony")
        } else {
            lions
        };
        activate_named(&mut s, "Bill the Pony", 0);
        assert!(s.choose_target(Target::Permanent(target)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
        clear_summoning_sickness(&mut s, target);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, target);
        s.advance_to_active_step(0, StepKind::End);
        s.assert_life(1, 20 - expected);
    }
}

/// Gandalf the White: a legendary permanent entering makes a triggered
/// ability of a permanent you control trigger an additional time, including
/// the entering permanent's own (CR 603.2d).
#[test]
fn gandalf_doubles_a_legendary_permanents_own_enter_trigger() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Gandalf the White", "Bill the Pony"]);
    s.force_permanent_on_battlefield(0, "Gandalf the White");
    enter_and_settle(&mut s, "Bill the Pony");
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 4);
}

/// Gandalf the White: a legendary creature leaving the battlefield doubles a
/// "whenever a creature you control dies" trigger, a nonlegendary, nonartifact
/// one does not (CR 603.2d, 603.10a).
#[test]
fn gandalf_doubles_departure_triggers_only_for_legendary_or_artifact() {
    for (creature, opponent_life, own_life) in [
        ("Yargle, Glutton of Urborg", 18, 22),
        ("Savannah Lions", 19, 21),
    ] {
        let mut s = five_color_setup(&[
            "Gandalf the White",
            "Bastion of Remembrance",
            creature,
            "Lightning Bolt",
        ]);
        s.force_permanent_on_battlefield(0, "Gandalf the White");
        s.force_permanent_on_battlefield(0, "Bastion of Remembrance");
        let target = s.force_permanent_on_battlefield(0, creature);
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Permanent(target)));
        settle(&mut s);
        assert_eq!(s.life(1), opponent_life, "{creature}");
        assert_eq!(s.life(0), own_life, "{creature}");
    }
}

/// Gandalf the White: only the trigger's source must be yours; an opponent's
/// legendary creature dying still doubles it (CR 603.2d).
#[test]
fn gandalf_doubles_a_trigger_for_an_opponents_legendary_creature_leaving() {
    let mut s = five_color_setup(&[
        "Gandalf the White",
        "Sephiroth, Fabled SOLDIER",
        "Yargle, Glutton of Urborg",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Gandalf the White");
    s.force_permanent_on_battlefield(0, "Sephiroth, Fabled SOLDIER");
    let target = s.force_permanent_on_battlefield(1, "Yargle, Glutton of Urborg");
    s.set_player_mana_pool(0, "R");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(target)));
    settle(&mut s);
    assert_eq!(s.life(1), 18);
    assert_eq!(s.life(0), 22);
}

/// Gandalf the White: a watcher that leaves in the same batch as Gandalf and
/// the creature it watches still sees Gandalf's doubling, read from the board
/// before the batch (CR 603.2d, 603.10a).
#[test]
fn gandalf_doubles_a_departing_watchers_trigger_when_gandalf_leaves_with_it() {
    let mut s = five_color_setup(&[
        "Gandalf the White",
        "Sephiroth, Fabled SOLDIER",
        "Yargle, Glutton of Urborg",
        "Crux of Fate",
    ]);
    s.force_permanent_on_battlefield(0, "Gandalf the White");
    s.force_permanent_on_battlefield(0, "Sephiroth, Fabled SOLDIER");
    s.force_permanent_on_battlefield(1, "Yargle, Glutton of Urborg");
    crate::support::play::cast_owned(&mut s, "Crux of Fate");
    crate::support::play::choose_mode(&mut s, 1);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Gandalf the White")
        .is_empty());
    assert!(s
        .battlefield_permanents_named(0, "Sephiroth, Fabled SOLDIER")
        .is_empty());
    // Gandalf and Yargle die, each drained twice.
    assert_eq!(s.life(1), 16);
    assert_eq!(s.life(0), 24);
}

/// Gandalf the White: when Gandalf dies together with a nonlegendary,
/// nonartifact creature, only Gandalf's own death is doubled; the other
/// creature's death triggers the watcher once (CR 603.2d, 603.10a).
#[test]
fn gandalf_simultaneous_death_does_not_double_a_plain_creature() {
    let mut s = five_color_setup(&[
        "Gandalf the White",
        "Bastion of Remembrance",
        "Savannah Lions",
        "Crux of Fate",
    ]);
    s.force_permanent_on_battlefield(0, "Gandalf the White");
    s.force_permanent_on_battlefield(0, "Bastion of Remembrance");
    s.force_permanent_on_battlefield(0, "Savannah Lions");
    crate::support::play::cast_owned(&mut s, "Crux of Fate");
    crate::support::play::choose_mode(&mut s, 1);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Savannah Lions")
        .is_empty());
    // Gandalf's death drains twice, Savannah Lions' once.
    assert_eq!(s.life(1), 17);
    assert_eq!(s.life(0), 23);
}

/// Gandalf the White: the doubled trigger is two separate instances, each
/// choosing its own target as it is put on the stack (CR 603.3d).
#[test]
fn gandalf_doubled_triggers_choose_their_targets_separately() {
    use crate::support::{
        game::{move_card, plant_in_graveyard},
        inspect::{card_of, now},
        play::pass_until,
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&[
        "Gandalf the White",
        "Scrap Trawler",
        "Gilded Lotus",
        "Sol Ring",
        "Mox Opal",
    ]);
    s.force_permanent_on_battlefield(0, "Gandalf the White");
    s.force_permanent_on_battlefield(0, "Scrap Trawler");
    let lotus = s.force_permanent_on_battlefield(0, "Gilded Lotus");
    let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    let opal = plant_in_graveyard(&mut s, 0, "Mox Opal");
    let lotus = card_of(&s, lotus);
    s.game_mut().scenario_refresh_priority().unwrap();
    move_card(&mut s, lotus, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::GraveyardCard(now(&s, ring))));
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::GraveyardCard(now(&s, opal))));
    settle(&mut s);
    assert_eq!(zone_of(&s, ring), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, opal), Some(ZoneType::Hand));
}

/// Plants Scrap Trawler under Gandalf, three cheap artifacts in the graveyard,
/// and moves `leaving` to the graveyard; returns how many graveyard artifacts
/// went back to hand.
fn trawler_returns_after_leaving(
    leaving: &str,
    controller: usize,
    departing_triggers: bool,
) -> usize {
    let trawler_owner = 0;
    use crate::support::{
        game::{move_card, plant_in_graveyard},
        inspect::{card_of, now},
        play::pass_until,
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&[
        "Gandalf the White",
        "Scrap Trawler",
        leaving,
        "Sol Ring",
        "Mox Opal",
        "Chrome Mox",
    ]);
    s.force_permanent_on_battlefield(0, "Gandalf the White");
    let trawler = s.force_permanent_on_battlefield(trawler_owner, "Scrap Trawler");
    let departing = if leaving == "Scrap Trawler" {
        trawler
    } else {
        s.force_permanent_on_battlefield(controller, leaving)
    };
    let yard: Vec<_> = ["Sol Ring", "Mox Opal", "Chrome Mox"]
        .into_iter()
        .map(|n| plant_in_graveyard(&mut s, 0, n))
        .collect();
    let departing = card_of(&s, departing);
    s.game_mut().scenario_refresh_priority().unwrap();
    move_card(&mut s, departing, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    if departing_triggers {
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    }
    let mut chosen = 0;
    for _ in 0..12 {
        match s.action_space().kind {
            ActionSpaceKind::ChooseTarget => {
                let next = yard[chosen % yard.len()];
                chosen += 1;
                assert!(s.choose_target(Target::GraveyardCard(now(&s, next))));
            }
            ActionSpaceKind::OrderTriggers => {
                s.step_action(0);
            }
            _ if s.game().state.stack_objects.is_empty() => break,
            _ => s.pass_priority(),
        }
    }
    settle(&mut s);
    yard.iter()
        .filter(|c| zone_of(&s, **c) == Some(ZoneType::Hand))
        .count()
}

/// Gandalf the White: a legendary artifact leaving is one event that doubles
/// once, so Scrap Trawler triggers twice rather than three times (CR 603.2d).
#[test]
fn gandalf_doubles_a_legendary_artifact_leaving_exactly_once() {
    assert_eq!(
        trawler_returns_after_leaving("Sting, Bilbo's Sword", 0, true),
        2
    );
}

/// Gandalf the White: Scrap Trawler dying is an artifact leaving, so its own
/// trigger is doubled (CR 603.2d, 603.10a).
#[test]
fn gandalf_doubles_scrap_trawlers_own_death() {
    // Trawler has mana value 3, so all three cheap artifacts qualify.
    assert_eq!(trawler_returns_after_leaving("Scrap Trawler", 0, true), 2);
}

/// Gandalf the White: an opponent's artifact leaving causes no Scrap Trawler
/// trigger, so Gandalf has nothing to double.
#[test]
fn gandalf_adds_nothing_when_an_opponents_artifact_leaves() {
    assert_eq!(trawler_returns_after_leaving("Sol Ring", 1, false), 0);
}

/// Gandalf the White: each Gandalf adds its own additional trigger, so two of
/// them (legend rule switched off by Sakashima) trigger an ability three times
/// (ruling 2023-06-16, CR 603.2d).
#[test]
fn two_gandalfs_trigger_an_ability_three_times() {
    let mut s = five_color_setup(&[
        "Gandalf the White",
        "Sakashima of a Thousand Faces",
        "Sephiroth, Fabled SOLDIER",
        "Yargle, Glutton of Urborg",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Gandalf the White");
    s.force_permanent_on_battlefield(0, "Gandalf the White");
    s.force_permanent_on_battlefield(0, "Sakashima of a Thousand Faces");
    s.force_permanent_on_battlefield(0, "Sephiroth, Fabled SOLDIER");
    let target = s.force_permanent_on_battlefield(1, "Yargle, Glutton of Urborg");
    s.set_player_mana_pool(0, "R");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(target)));
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Gandalf the White").len(),
        2
    );
    assert_eq!(s.life(1), 17);
    assert_eq!(s.life(0), 23);
}

/// Gandalf the White: a replacement effect such as "enters with a +1/+1
/// counter" is not a triggered ability, so no extra counter is added (CR 614.1c).
#[test]
fn gandalf_does_not_double_enters_with_counters() {
    use crate::support::{inspect::counters_of, play::enter_and_settle};
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Gandalf the White", "Zack Fair"]);
    s.force_permanent_on_battlefield(0, "Gandalf the White");
    enter_and_settle(&mut s, "Zack Fair");
    let zack = s.battlefield_permanents_named(0, "Zack Fair")[0];
    assert_eq!(counters_of(&s, zack, CounterKind::PlusOnePlusOne), 1);
}

/// Gandalf the White: "as this permanent enters" choices are not triggered
/// abilities, so an artifact entering asks for its color once (CR 614.12).
#[test]
fn gandalf_does_not_double_an_as_enters_choice() {
    use crate::support::play::{choose_entry_value, resolve_top};
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&["Gandalf the White", "Heraldic Banner", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Gandalf the White");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Heraldic Banner");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Red");
    settle(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(s.game().characteristics(ogre).power, 3);
}

/// Gandalf the White: its flash permission covers casting only; an
/// "only as a sorcery" activation (equip) stays sorcery-speed (CR 702.6a).
#[test]
fn gandalf_flash_does_not_open_sorcery_speed_activations() {
    use crate::support::{
        game::force_new_card_in_hand, inspect::can_activate, play::castable_with_pool,
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Gandalf the White", "Colossus Hammer", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Gandalf the White");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let hammer = s.force_permanent_on_battlefield(0, "Colossus Hammer");
    s.set_player_mana_pool(0, "8");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate(&s, hammer));
    s.advance_to_active_step(0, StepKind::End);
    s.set_player_mana_pool(0, "8");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate(&s, hammer));
    let spare = force_new_card_in_hand(&mut s, 0, "Colossus Hammer");
    assert!(castable_with_pool(&mut s, "8", spare));
}

/// X counts instants and sorceries in the graveyard (not the resolving
/// Sanction); excess beyond lethal goes to the creature's controller.
#[test]
fn gandalfs_sanction_sends_excess_damage_to_the_controller() {
    use crate::support::game::{force_new_card_in_hand, plant_in_graveyard};
    use crate::support::play::cast_card;
    let mut s = five_color_setup(&[
        "Gandalf's Sanction",
        "Gray Ogre",
        "Lightning Strike",
        "Consider",
    ]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    for name in [
        "Lightning Strike",
        "Consider",
        "Lightning Strike",
        "Gray Ogre",
    ] {
        plant_in_graveyard(&mut s, 0, name);
    }
    let life = s.life(1);
    let card = force_new_card_in_hand(&mut s, 0, "Gandalf's Sanction");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    // X = 3 (the creature card does not count): 2 lethal to the Ogre, 1 excess.
    assert!(s.game().state.permanents[ogre].is_none());
    assert_eq!(s.life(1), life - 1);
}

/// If the target is gone when Gandalf's Sanction resolves the whole spell
/// fizzles, so no damage reaches the creature's controller (CR 608.2b).
#[test]
fn gandalfs_sanction_fizzles_without_damaging_the_controller() {
    use crate::support::game::{force_new_card_in_hand, plant_in_graveyard};
    use crate::support::play::{cast_card, resolve_top};
    let mut s = five_color_setup(&[
        "Gandalf's Sanction",
        "Gray Ogre",
        "Lightning Strike",
        "Lightning Bolt",
    ]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    for _ in 0..4 {
        plant_in_graveyard(&mut s, 0, "Lightning Strike");
    }
    let life = s.life(1);
    let card = force_new_card_in_hand(&mut s, 0, "Gandalf's Sanction");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::Permanent(ogre)));
    // Sanction's own X choice comes first.
    s.step_action(0);
    s.set_player_mana_pool(0, "R");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_top(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_none());
    assert_eq!(
        s.life(1),
        life,
        "the fizzled Sanction deals no excess damage"
    );
}

/// Bill the Pony's ability changes only the combat damage a creature assigns;
/// a fight still deals damage equal to its real power (CR 701.14a, 510.1a).
#[test]
fn bill_the_pony_does_not_change_fight_damage() {
    use crate::support::play::{activate_named, enter_and_settle, resolve_top};
    let mut s = five_color_setup(&[
        "Bill the Pony",
        "Savannah Lions",
        "Gray Ogre",
        "The Last Agni Kai",
    ]);
    enter_and_settle(&mut s, "Bill the Pony");
    let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    activate_named(&mut s, "Bill the Pony", 0);
    assert!(s.choose_target(Target::Permanent(lions)));
    settle(&mut s);
    s.set_player_mana_pool(0, "1R");
    cast(&mut s, "The Last Agni Kai");
    assert!(s.choose_target(Target::Permanent(lions)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_top(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

/// Oliphaunt: attacking pumps another creature, and Mountaincycling {1}
/// fetches a Mountain.
mod oliphaunt {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, force_new_card_in_hand},
        inspect::{keywords, zone_of},
        play::{activate_card, attack_with, choose, pass_until, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{card::Keyword, game_object::Target, zone::ZoneType},
    };

    #[test]
    fn attacking_gives_another_creature_plus_two_and_trample_until_end_of_turn() {
        let mut s = five_color_setup(&["Oliphaunt", "Gray Ogre"]);
        let oliphaunt = s.force_permanent_on_battlefield(0, "Oliphaunt");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, oliphaunt);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, oliphaunt);
        // "Another" excludes the attacker itself.
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(ogre).pt(), (4, 2));
        assert!(keywords(&s, ogre).has(Keyword::Trample));
        assert_eq!(s.game().characteristics(oliphaunt).pt(), (6, 4));
    }

    #[test]
    fn typecycling_is_cycling_that_searches() {
        crate::support::cards::typecycling_is_cycling("Oliphaunt", "Mountain");
    }

    #[test]
    fn mountaincycling_fetches_a_mountain() {
        let mut s = five_color_setup(&["Oliphaunt"]);
        let cycler = force_new_card_in_hand(&mut s, 0, "Oliphaunt");
        s.set_player_mana_pool(0, "1");
        activate_card(&mut s, cycler, 0);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, cycler), Some(ZoneType::Graveyard));
        assert!(crate::support::inspect::hand(&s, 0)
            .iter()
            .any(|c| s.game().state[*c].name == "Mountain"));
    }
}

/// Troll of Khazad-dûm: can't be blocked except by three or more creatures,
/// and Swampcycling {1} fetches a Swamp.
mod troll_of_khazad_dum {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, force_new_card_in_hand},
        inspect::zone_of,
        play::{activate_card, attack_with, choose, pass_until},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::zone::ZoneType,
    };

    fn blockers_offered(blockers: usize) -> bool {
        let mut s = five_color_setup(&["Troll of Khazad-dûm", "Gray Ogre"]);
        let troll = s.force_permanent_on_battlefield(0, "Troll of Khazad-dûm");
        clear_summoning_sickness(&mut s, troll);
        for _ in 0..blockers {
            s.force_permanent_on_battlefield(1, "Gray Ogre");
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, troll);
        for _ in 0..4 {
            if s.action_space().kind == ActionSpaceKind::DeclareBlocker {
                break;
            }
            s.pass_priority();
        }
        s.action_space().kind == ActionSpaceKind::DeclareBlocker
            && s.action_space().actions.iter().any(|a| {
                matches!(a, Action::DeclareBlocker { attacker: Some(attacker), .. } if *attacker == troll)
            })
    }

    #[test]
    fn needs_three_blockers() {
        assert!(!blockers_offered(1));
        assert!(!blockers_offered(2));
        assert!(blockers_offered(3));
    }

    #[test]
    fn typecycling_is_cycling_that_searches() {
        crate::support::cards::typecycling_is_cycling("Troll of Khazad-dûm", "Swamp");
    }

    #[test]
    fn swampcycling_fetches_a_swamp() {
        let mut s = five_color_setup(&["Troll of Khazad-dûm"]);
        let cycler = force_new_card_in_hand(&mut s, 0, "Troll of Khazad-dûm");
        s.set_player_mana_pool(0, "1");
        activate_card(&mut s, cycler, 0);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        assert_eq!(zone_of(&s, cycler), Some(ZoneType::Graveyard));
        assert!(crate::support::inspect::hand(&s, 0)
            .iter()
            .any(|c| s.game().state[*c].name == "Swamp"));
    }
}

mod palantir_of_orthanc {
    use crate::support::{
        game::{five_color_setup, pin_library_top},
        inspect::counters_of,
        play::enter_and_settle,
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{
            game_object::{PlayerId, Target},
            permanent::CounterKind,
            zone::ZoneType,
        },
    };

    /// Run player 0's end step trigger: keep both scried cards on top and give
    /// the opponent's choice (`mode` 0 draws, 1 mills and drains) to the
    /// opponent. Returns the Palantír's influence counters.
    fn end_step(
        s: &mut crate::support::game::Scenario,
        palantir: managym::state::game_object::ObjectId,
        mode: usize,
    ) -> i32 {
        s.advance_to_active_step(0, StepKind::End);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        loop {
            match s.action_space().kind {
                ActionSpaceKind::Priority if s.game().state.stack_objects.is_empty() => break,
                ActionSpaceKind::Priority => s.pass_priority(),
                ActionSpaceKind::Modal => {
                    assert_eq!(s.action_space().player, Some(PlayerId(1)));
                    s.step_action(mode);
                }
                _ => s.step_action(0),
            }
        }
        let _ = palantir;
        let palantir = crate::support::inspect::permanent_named(s, "Palantír of Orthanc");
        counters_of(s, palantir, CounterKind::Influence)
    }

    /// The opponent may have the controller draw: nothing is milled and no
    /// life is lost.
    #[test]
    fn opponent_lets_you_draw_instead_of_milling() {
        let mut s = five_color_setup(&["Palantír of Orthanc", "Hill Giant"]);
        let palantir = enter_and_settle(&mut s, "Palantír of Orthanc");
        pin_library_top(&mut s, 0, &["Hill Giant", "Hill Giant"]);
        let hand = s.zone_size(0, ZoneType::Hand);
        let graveyard = s.zone_size(0, ZoneType::Graveyard);
        let life = s.life(1);
        assert_eq!(end_step(&mut s, palantir, 0), 1);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), graveyard);
        assert_eq!(s.life(1), life);
    }

    /// Declining: mill X (the influence counters) and the opponent loses life
    /// equal to the milled cards' total mana value.
    #[test]
    fn declining_mills_one_card_and_drains_its_mana_value() {
        let mut s = five_color_setup(&["Palantír of Orthanc", "Hill Giant"]);
        let palantir = enter_and_settle(&mut s, "Palantír of Orthanc");
        pin_library_top(&mut s, 0, &["Hill Giant", "Hill Giant"]);
        let hand = s.zone_size(0, ZoneType::Hand);
        let graveyard = s.zone_size(0, ZoneType::Graveyard);
        let life = s.life(1);
        assert_eq!(end_step(&mut s, palantir, 1), 1);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), graveyard + 1);
        assert_eq!(s.life(1), life - 4);
    }
}

/// Eagles of the North pumps only the creatures on the battlefield as the
/// trigger resolves; a later arrival is untouched.
#[test]
fn eagles_of_the_north_pumps_creatures_present_at_resolution_only() {
    use crate::support::{
        inspect::{keywords, observed},
        play::enter_and_settle,
    };
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Eagles of the North", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    enter_and_settle(&mut s, "Eagles of the North");
    assert_eq!(observed(&s, ogre).power, 3);
    assert!(keywords(&s, ogre).has(Keyword::FirstStrike));
    enter_and_settle(&mut s, "Gray Ogre");
    let [_, late] = s.battlefield_permanents_named(0, "Gray Ogre")[..] else {
        panic!("two ogres");
    };
    assert_eq!(observed(&s, late).power, 2);
    assert!(!keywords(&s, late).has(Keyword::FirstStrike));
}

/// Plainscycling and Forestcycling are cycling: they discard the card for a
/// land search of that type.
#[test]
fn eagles_and_generous_ent_typecycle_for_their_land_types() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{hand, now, zone_of},
        play::{activate_card, choose, pass_until},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    for (card, land) in [
        ("Eagles of the North", "Plains"),
        ("Generous Ent", "Forest"),
    ] {
        let mut s = five_color_setup(&[card]);
        let cycler = force_new_card_in_hand(&mut s, 0, card);
        s.set_player_mana_pool(0, "1");
        activate_card(&mut s, cycler, 0);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, cycler)), Some(ZoneType::Graveyard));
        assert!(hand(&s, 0).iter().any(|c| s.game().state[*c].name == land));
    }
}

/// Generous Ent makes a Food token when it enters.
#[test]
fn generous_ent_creates_a_food() {
    let mut s = five_color_setup(&["Generous Ent"]);
    crate::support::play::enter_and_settle(&mut s, "Generous Ent");
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
}

/// Ruling 2024-11-08: Food is an artifact type, never a creature type, even on
/// a creature like Generous Ent; the token is an artifact, not a creature.
#[test]
fn food_is_an_artifact_subtype_and_never_a_creature_type() {
    let mut s = five_color_setup(&["Generous Ent"]);
    crate::support::play::enter_and_settle(&mut s, "Generous Ent");
    let [food] = s.battlefield_permanents_named(0, "Food Token")[..] else {
        panic!("no Food");
    };
    let types = &s.game().characteristics(food).types;
    assert!(types.is_artifact() && !types.is_creature());
    assert!(!managym::state::subtype::is_creature_type("Food"));
}

/// Ruling 2023-06-16: Palantír's target is chosen as the trigger goes on the
/// stack; if the opponent stops being a legal target, the whole ability is
/// removed: no counter, no scry, no draw or mill.
#[test]
fn palantir_of_orthanc_does_nothing_when_its_target_becomes_illegal() {
    use crate::support::{
        game::pin_top,
        inspect::{counters_of, hand, library},
        play::resolve_everything,
    };
    use managym::flow::turn::StepKind;
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Palantír of Orthanc", "Crystal Barricade", "Gray Ogre"]);
    let palantir = s.force_permanent_on_battlefield(0, "Palantír of Orthanc");
    pin_top(&mut s, &["Gray Ogre", "Gray Ogre", "Gray Ogre"]);
    s.advance_to_active_step(0, StepKind::End);
    assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "trigger is on the stack"
    );
    let (cards_in_hand, cards_in_library) = (hand(&s, 0).len(), library(&s, 0).len());
    s.force_permanent_on_battlefield(1, "Crystal Barricade");
    resolve_everything(&mut s);
    assert_eq!(counters_of(&s, palantir, CounterKind::Influence), 0);
    assert_eq!(
        (hand(&s, 0).len(), library(&s, 0).len()),
        (cards_in_hand, cards_in_library)
    );
}

/// Delighted Halfling's colored mana pays only for a legendary spell, which
/// then can't be countered; a nonlegendary spell cannot spend it.
#[test]
fn delighted_halfling_mana_makes_a_legendary_spell_uncounterable() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::top_spell,
        play::{activate, cast_card, castable, choose_mode, pay_rest},
    };
    use managym::state::mana::SpendEffect;

    let mut s = five_color_unfunded_setup(&[
        "Delighted Halfling",
        "Ragavan, Nimble Pilferer",
        "Lightning Bolt",
    ]);
    s.allow_priority_floats();
    let halfling = s.force_permanent_on_battlefield(0, "Delighted Halfling");
    crate::support::game::clear_summoning_sickness(&mut s, halfling);
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    let ragavan = force_new_card_in_hand(&mut s, 0, "Ragavan, Nimble Pilferer");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !castable(&mut s, bolt),
        "colorless or legendary-only mana cannot pay for a nonlegendary {{R}} spell"
    );
    activate(&mut s, halfling, 0);
    choose_mode(&mut s, 3);
    cast_card(&mut s, ragavan);
    pay_rest(&mut s);
    let spell = top_spell(&s);
    assert!(spell
        .spent
        .mana()
        .iter()
        .any(|unit| matches!(unit.effect, Some(SpendEffect::SpellCantBeCountered))));
}

/// Delighted Halfling's plain `{T}: Add {C}` pays generic costs of
/// nonlegendary spells.
#[test]
fn delighted_halfling_taps_for_colorless_to_cast_a_nonlegendary_spell() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::castable,
    };
    let mut s = five_color_unfunded_setup(&["Delighted Halfling", "Sol Ring"]);
    s.allow_priority_floats();
    let halfling = s.force_permanent_on_battlefield(0, "Delighted Halfling");
    crate::support::game::clear_summoning_sickness(&mut s, halfling);
    let ring = force_new_card_in_hand(&mut s, 0, "Sol Ring");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(castable(&mut s, ring));
}

/// Arwen enters with an indestructible counter; removing it as a cost makes
/// another creature indestructible and puts a +1/+1 and a lifelink counter on
/// both creatures.
#[test]
fn arwen_trades_her_indestructible_counter_for_counters_on_two_creatures() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{counters_of, keywords},
        play::{activate, enter_and_settle, settle},
    };
    use managym::state::{card::Keyword, game_object::Target, permanent::CounterKind};
    let mut s = five_color_unfunded_setup(&["Arwen, Mortal Queen", "Gray Ogre"]);
    let arwen = enter_and_settle(&mut s, "Arwen, Mortal Queen");
    let arwen = crate::support::inspect::permanent_of(&s, arwen).unwrap();
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert_eq!(counters_of(&s, arwen, CounterKind::Indestructible), 1);
    assert!(keywords(&s, arwen).has(Keyword::Indestructible));
    s.set_player_mana_pool(0, "1");
    activate(&mut s, arwen, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(counters_of(&s, arwen, CounterKind::Indestructible), 0);
    for creature in [arwen, ogre] {
        assert_eq!(counters_of(&s, creature, CounterKind::PlusOnePlusOne), 1);
        assert_eq!(counters_of(&s, creature, CounterKind::Lifelink), 1);
    }
    assert!(keywords(&s, ogre).has(Keyword::Indestructible));
}

/// The counter comes off as a cost, so lethal damage marked on Arwen kills
/// her before the ability can resolve (CR 704.5g).
#[test]
fn arwen_dies_to_marked_damage_when_removing_indestructible_counter() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{counters_of, keywords},
        play::{activate, bolt, enter_and_settle, settle},
    };
    use managym::state::{card::Keyword, game_object::Target, permanent::CounterKind};
    let mut s = five_color_unfunded_setup(&["Arwen, Mortal Queen", "Gray Ogre", "Lightning Bolt"]);
    let arwen = enter_and_settle(&mut s, "Arwen, Mortal Queen");
    let arwen = crate::support::inspect::permanent_of(&s, arwen).unwrap();
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    bolt(&mut s, arwen);
    assert_eq!(
        s.battlefield_permanents_named(0, "Arwen, Mortal Queen")
            .len(),
        1
    );
    s.set_player_mana_pool(0, "1");
    activate(&mut s, arwen, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    assert!(s
        .battlefield_permanents_named(0, "Arwen, Mortal Queen")
        .is_empty());
    settle(&mut s);
    assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(counters_of(&s, ogre, CounterKind::Lifelink), 1);
    assert!(keywords(&s, ogre).has(Keyword::Indestructible));
}

/// With her only target gone, the ability fizzles and Arwen gets no counters.
#[test]
fn arwen_fizzled_ability_gives_no_counters() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_card},
        inspect::{card_of, counters_of},
        play::{activate, enter_and_settle, resolve_top},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};
    let mut s = five_color_unfunded_setup(&["Arwen, Mortal Queen", "Gray Ogre"]);
    let arwen = enter_and_settle(&mut s, "Arwen, Mortal Queen");
    let arwen = crate::support::inspect::permanent_of(&s, arwen).unwrap();
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "1");
    activate(&mut s, arwen, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    let card = card_of(&s, ogre);
    move_card(&mut s, card, ZoneType::Hand);
    resolve_top(&mut s);
    assert_eq!(counters_of(&s, arwen, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(counters_of(&s, arwen, CounterKind::Lifelink), 0);
}

/// Islandcycling finds any Island card (a nonbasic dual included), never
/// draws, and discards the card as the cost.
#[test]
fn lorien_revealed_islandcycling_searches_without_drawing() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::{hand, offered_cards, zone_of},
        play::{activate_card, pass_until, select_card},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};
    let mut s =
        five_color_unfunded_setup(&["Lórien Revealed", "Watery Grave", "Azorius Guildgate"]);
    let lorien = move_to_hand(&mut s, "Lórien Revealed");
    s.set_player_mana_pool(0, "1");
    s.game_mut().scenario_refresh_priority().unwrap();
    let index = s.game().state[lorien]
        .activated_abilities
        .iter()
        .position(|a| a.discards_source())
        .unwrap();
    activate_card(&mut s, lorien, index);
    assert_eq!(zone_of(&s, lorien), Some(ZoneType::Graveyard));
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let names: Vec<String> = offered_cards(&s)
        .iter()
        .map(|c| s.game().state[*c].name.to_string())
        .collect();
    assert!(names.iter().any(|n| n == "Watery Grave"), "{names:?}");
    assert!(
        names.iter().all(|n| n == "Island" || n == "Watery Grave"),
        "{names:?}"
    );
    let island = offered_cards(&s)[0];
    select_card(&mut s, island);
    assert_eq!(hand(&s, 0).len(), 1, "one searched card, no draw");
}

/// Lórien Revealed draws three cards when cast.
#[test]
fn lorien_revealed_draws_three_cards() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::hand,
        play::{cast, settle},
    };
    let mut s = five_color_unfunded_setup(&["Lórien Revealed"]);
    s.set_player_mana_pool(0, "3UU");
    cast(&mut s, "Lórien Revealed");
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), 3);
}

/// Ruling 2023-06-16: Typecycling is cycling, so cycle triggers fire for it.
#[test]
fn lorien_revealed_typecycling_is_cycling() {
    crate::support::cards::typecycling_is_cycling("Lórien Revealed", "Island");
}

/// Ruling 2023-06-16: only the original spell was paid with the Halfling's
/// mana; its copy (Flamehold Grappler) can still be countered.
#[test]
fn delighted_halfling_copy_of_the_spell_can_be_countered() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup, force_new_card_in_hand},
        inspect::top_spell,
        play::{activate, cast_card, choose_mode, pay_rest, settle},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_unfunded_setup(&[
        "Delighted Halfling",
        "Flamehold Grappler",
        "Ragavan, Nimble Pilferer",
        "Counterspell",
    ]);
    s.allow_priority_floats();
    let halfling = s.force_permanent_on_battlefield(0, "Delighted Halfling");
    clear_summoning_sickness(&mut s, halfling);
    s.set_player_mana_pool(0, "WUR");
    let grappler = force_new_card_in_hand(&mut s, 0, "Flamehold Grappler");
    cast_card(&mut s, grappler);
    pay_rest(&mut s);
    settle(&mut s);
    let ragavan = force_new_card_in_hand(&mut s, 0, "Ragavan, Nimble Pilferer");
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, halfling, 0);
    choose_mode(&mut s, 3);
    cast_card(&mut s, ragavan);
    pay_rest(&mut s);
    let copy = top_spell(&s).object;
    assert_ne!(copy, ragavan, "the copy sits above the original");
    s.set_player_mana_pool(1, "UU");
    s.pass_priority();
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(copy)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Ragavan, Nimble Pilferer")
            .len(),
        1,
        "the original resolved; its copy was countered"
    );
}

/// Ruling 2023-06-16: mana spent on an alternative cost (Dash) still protects
/// the spell, and a one-mana nonlegendary spell cannot spend the
/// legendary-only mana at all.
#[test]
fn delighted_halfling_mana_spent_on_dash_prevents_counters() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup, force_new_card_in_hand},
        inspect::top_spell,
        play::{activate, cast_card, castable, choose, choose_mode, pay_rest, settle},
    };
    use managym::{agent::action::Action, state::game_object::Target};

    let mut s = five_color_unfunded_setup(&[
        "Delighted Halfling",
        "Ragavan, Nimble Pilferer",
        "Lightning Bolt",
        "Counterspell",
    ]);
    s.allow_priority_floats();
    let halfling = s.force_permanent_on_battlefield(0, "Delighted Halfling");
    clear_summoning_sickness(&mut s, halfling);
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    let ragavan = force_new_card_in_hand(&mut s, 0, "Ragavan, Nimble Pilferer");
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.set_player_mana_pool(0, "1");
    activate(&mut s, halfling, 0);
    choose_mode(&mut s, 3);
    assert!(
        !castable(&mut s, bolt),
        "legendary-only mana can't pay Bolt"
    );
    cast_card(&mut s, ragavan);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pay_rest(&mut s);
    let spell = top_spell(&s).object;
    s.set_player_mana_pool(1, "UU");
    s.pass_priority();
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(spell)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Ragavan, Nimble Pilferer")
            .len(),
        1,
        "the dashed spell was paid with protected mana"
    );
}

#[test]
fn wizards_rockets_announces_before_sacrifice_and_splits_before_draw() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{mode_labels, tapped},
        play::{activate, choose, choose_mode},
    };
    use managym::{
        agent::action::Action,
        state::{mana::Mana, player::ManaFloats},
    };
    for x in [0, 2] {
        let mut s = five_color_unfunded_setup(&["Wizard's Rockets"]);
        s.game_mut().mana_floats = [ManaFloats::Usable; 2];
        let rockets = s.force_permanent_on_battlefield(0, "Wizard's Rockets");
        for _ in 0..2 {
            s.force_permanent_on_battlefield(0, "Mountain");
        }
        activate(&mut s, rockets, 0);
        assert_eq!(mode_labels(&s), ["X = 0", "X = 1", "X = 2"]);
        assert!(!tapped(&s, rockets));
        choose_mode(&mut s, x);
        if x > 0 {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
            assert!(s
                .battlefield_permanents_named(0, "Wizard's Rockets")
                .is_empty());
            assert_eq!(
                mode_labels(&s),
                ["W", "U", "B", "R", "G"].map(|color| format!("Choose {{{color}}} (2 remaining)"))
            );
            choose_mode(&mut s, 1);
            assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
            assert!(s.game().state.stack_objects.is_empty());
            assert_eq!(mode_labels(&s).len(), 4);
            choose_mode(&mut s, 3);
        }
        assert_eq!(s.game().state.stack_objects.len(), 1);
        assert_eq!(
            s.game().state.players[0].mana_pool.mana(),
            &if x == 0 {
                Mana::default()
            } else {
                Mana::parse("UG")
            }
        );
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), 1);
    }
}

#[test]
fn wizards_rockets_enters_tapped() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{permanent_named, tapped},
        play::enter_and_settle,
    };
    let mut s = five_color_unfunded_setup(&["Wizard's Rockets"]);
    enter_and_settle(&mut s, "Wizard's Rockets");
    assert!(tapped(&s, permanent_named(&s, "Wizard's Rockets")));
}

#[test]
fn wizards_rockets_filters_mountains_for_thrasios() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, pay_rest},
    };
    use managym::state::player::ManaPayment;
    for payment in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut s = five_color_unfunded_setup(&["Wizard's Rockets", "Thrasios, Triton Hero"]);
        s.game_mut().mana_payment = [payment; 2];
        s.force_permanent_on_battlefield(0, "Wizard's Rockets");
        for _ in 0..2 {
            s.force_permanent_on_battlefield(0, "Mountain");
        }
        let spell = force_new_card_in_hand(&mut s, 0, "Thrasios, Triton Hero");
        cast_card(&mut s, spell);
        if payment.is_manual() {
            pay_rest(&mut s);
        }
        assert!(s
            .battlefield_permanents_named(0, "Wizard's Rockets")
            .is_empty());
        assert_eq!(s.untapped_permanents_named(0, "Mountain"), 0);
        assert_eq!(s.game().state.stack_objects.len(), 2);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), 1);
        assert_eq!(
            s.battlefield_permanents_named(0, "Thrasios, Triton Hero")
                .len(),
            1
        );
    }
}

#[test]
fn wizards_rockets_announcement_preserves_the_enclosing_spell_payment() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::mode_labels,
        play::{activate, cast_card},
    };
    for (land, expected) in [
        ("Mountain", vec!["X = 2"]),
        ("Island", vec!["X = 1", "X = 2"]),
    ] {
        let mut s = five_color_unfunded_setup(&["Wizard's Rockets", "Thrasios, Triton Hero"]);
        let rockets = s.force_permanent_on_battlefield(0, "Wizard's Rockets");
        s.force_permanent_on_battlefield(0, "Mountain");
        s.force_permanent_on_battlefield(0, land);
        let spell = force_new_card_in_hand(&mut s, 0, "Thrasios, Triton Hero");
        cast_card(&mut s, spell);
        activate(&mut s, rockets, 0);
        assert_eq!(mode_labels(&s), expected);
    }
}

#[test]
fn wizards_rockets_draws_only_from_battlefield_to_graveyard() {
    use crate::support::{
        game::five_color_unfunded_setup, inspect::card_of, play::move_and_settle,
    };
    for (from, to, draws) in [
        (ZoneType::Battlefield, ZoneType::Graveyard, 1),
        (ZoneType::Battlefield, ZoneType::Exile, 0),
        (ZoneType::Hand, ZoneType::Graveyard, 0),
    ] {
        let mut s = five_color_unfunded_setup(&["Wizard's Rockets"]);
        let card = if from == ZoneType::Battlefield {
            let rockets = s.force_permanent_on_battlefield(0, "Wizard's Rockets");
            card_of(&s, rockets)
        } else {
            crate::support::game::force_new_card_in_hand(&mut s, 0, "Wizard's Rockets")
        };
        let moved = move_and_settle(&mut s, card, to);
        assert_eq!(zone_of(&s, moved), Some(to));
        assert_eq!(s.zone_size(0, ZoneType::Hand), draws);
    }
}

#[test]
fn wizards_rockets_triples_the_split_then_kinnan_adds_one_of_its_colors() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::mode_labels,
        play::{activate, choose_mode},
    };
    use managym::state::mana::Mana;
    let mut s = five_color_unfunded_setup(&[
        "Wizard's Rockets",
        "Nyxbloom Ancient",
        "Kinnan, Bonder Prodigy",
    ]);
    s.force_permanent_on_battlefield(0, "Nyxbloom Ancient");
    s.force_permanent_on_battlefield(0, "Kinnan, Bonder Prodigy");
    let rockets = s.force_permanent_on_battlefield(0, "Wizard's Rockets");
    s.set_player_mana_pool(0, "2");
    s.allow_priority_floats();
    activate(&mut s, rockets, 0);
    choose_mode(&mut s, 2);
    choose_mode(&mut s, 1);
    choose_mode(&mut s, 3);
    assert_eq!(
        s.game().state.players[0].mana_pool.mana(),
        &Mana::parse("UUUGGG")
    );
    assert_eq!(mode_labels(&s), ["Add {U}", "Add {G}"]);
    assert!(s.game().state.stack_objects.is_empty());
    choose_mode(&mut s, 1);
    assert_eq!(
        s.game().state.players[0].mana_pool.mana(),
        &Mana::parse("UUUGGGG")
    );
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), 1);
}

#[test]
fn wizards_rockets_under_nyxbloom_funds_a_seven_mana_spell() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::can_cast,
        play::{cast_card, pay_rest},
    };
    use managym::state::player::ManaPayment;
    for payment in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut s =
            five_color_unfunded_setup(&["Wizard's Rockets", "Nyxbloom Ancient", "Iron Giant"]);
        s.game_mut().mana_payment = [payment; 2];
        s.force_permanent_on_battlefield(0, "Nyxbloom Ancient");
        s.force_permanent_on_battlefield(0, "Wizard's Rockets");
        s.force_permanent_on_battlefield(0, "Mountain");
        let spell = force_new_card_in_hand(&mut s, 0, "Iron Giant");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, spell));
        cast_card(&mut s, spell);
        if payment.is_manual() {
            pay_rest(&mut s);
        }
        assert!(s
            .battlefield_permanents_named(0, "Wizard's Rockets")
            .is_empty());
        assert_eq!(s.untapped_permanents_named(0, "Mountain"), 0);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Iron Giant").len(), 1);
        assert_eq!(s.zone_size(0, ZoneType::Hand), 1);
    }

    let mut s = five_color_unfunded_setup(&["Wizard's Rockets", "Iron Giant"]);
    s.force_permanent_on_battlefield(0, "Wizard's Rockets");
    s.force_permanent_on_battlefield(0, "Mountain");
    let spell = force_new_card_in_hand(&mut s, 0, "Iron Giant");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !can_cast(&s, spell),
        "without the tripler one land funds at most {{2}}"
    );
}

/// CR 700.2: without a Wizard Flame of Anor chooses exactly one bullet; the
/// second is never offered.
#[test]
fn flame_of_anor_offers_one_bullet_without_a_wizard() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{choose_mode, resolve_everything},
    };
    use managym::agent::action::ActionSpaceKind;

    let mut s = five_color_setup(&["Flame of Anor"]);
    let card = force_new_card_in_hand(&mut s, 0, "Flame of Anor");
    crate::support::play::cast_card(&mut s, card);
    choose_mode(&mut s, 0);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(0))));
    spend_colorless(&mut s);
    let hand = s.zone_size(0, ZoneType::Hand);
    resolve_everything(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
}

/// CR 700.2, 601.2b: with a Wizard the caster may choose two bullets, and
/// losing the Wizard afterwards leaves both chosen bullets to resolve.
#[test]
fn flame_of_anor_keeps_two_modes_if_wizard_leaves_in_response() {
    use crate::support::{
        game::{force_new_card_in_hand, move_card},
        inspect::{card_of, zone_of},
        play::{choose_mode, resolve_everything},
    };
    use managym::agent::action::ActionSpaceKind;

    let mut s = five_color_setup(&[
        "Flame of Anor",
        "Thassa's Oracle",
        "Grindstone",
        "Gray Ogre",
    ]);
    let wizard = s.force_permanent_on_battlefield(0, "Thassa's Oracle");
    let artifact = s.force_permanent_on_battlefield(1, "Grindstone");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let artifact_card = card_of(&s, artifact);
    let card = force_new_card_in_hand(&mut s, 0, "Flame of Anor");
    crate::support::play::cast_card(&mut s, card);
    choose_mode(&mut s, 1);
    choose_mode(&mut s, 2);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(artifact)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    let wizard_card = card_of(&s, wizard);
    move_card(&mut s, wizard_card, ZoneType::Graveyard);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, artifact_card), Some(ZoneType::Graveyard));
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

/// CR 700.2, 115.1a: Flame of Anor must choose a bullet (no Decline at zero
/// bullets), and its damage bullet targets creatures only.
#[test]
fn flame_of_anor_must_choose_a_bullet_and_its_damage_bullet_never_targets_players() {
    use crate::support::{game::force_new_card_in_hand, inspect::has_action, play::choose_mode};
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::game_object::PlayerId;

    let mut s = five_color_setup(&["Flame of Anor", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = force_new_card_in_hand(&mut s, 0, "Flame of Anor");
    crate::support::play::cast_card(&mut s, card);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    assert!(!has_action(&s, |a| matches!(a, Action::Decline { .. })));
    choose_mode(&mut s, 2);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(!s.choose_target(Target::Player(PlayerId(0))));
    assert!(!s.choose_target(Target::Player(PlayerId(1))));
}

mod orcish_bowmasters {
    use super::*;
    use crate::support::{
        game::{move_card, move_from_library, Scenario},
        inspect::{card_of, counters, offered_targets},
        play::{enter_and_settle, enter_until_target, pass_until, resolve_top, select_card},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{game_object::PlayerId, mana::Color},
    };

    const BOW: &str = "Orcish Bowmasters";
    const ARMY: &str = "Orc Army Token";
    const OPPONENT: Target = Target::Player(PlayerId(1));

    fn resolve_pings(s: &mut Scenario, count: i32) {
        let before = s.life(1);
        for _ in 0..count {
            pass_until(s, ActionSpaceKind::ChooseTarget);
            assert!(s.choose_target(OPPONENT));
        }
        settle(s);
        assert_eq!(s.life(1), before - count);
    }

    #[test]
    fn flash_entry_targets_and_amasses() {
        let mut s = five_color_setup(&[BOW, "Gray Ogre", "Liliana of the Veil"]);
        s.advance_to_active_step(1, StepKind::Upkeep);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let walker = s.force_permanent_on_battlefield(1, "Liliana of the Veil");
        crate::support::game::set_counters(
            &mut s,
            walker,
            managym::state::permanent::CounterKind::Loyalty,
            3,
        );
        s.set_player_mana_pool(0, "2BB");
        s.pass_priority();
        cast(&mut s, BOW);
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        let bow = s.battlefield_permanents_named(0, BOW)[0];
        let targets = offered_targets(&s);
        assert_eq!(targets.len(), 5);
        for target in [
            Target::Player(PlayerId(0)),
            OPPONENT,
            Target::Permanent(ogre),
            Target::Permanent(walker),
            Target::Permanent(bow),
        ] {
            assert!(targets.contains(&target));
        }
        resolve_pings(&mut s, 1);
        let [army] = s.battlefield_permanents_named(0, ARMY)[..] else {
            panic!("one Orc Army")
        };
        let token = &s.game().state[card_of(&s, army)];
        assert_eq!((token.power, token.toughness), (Some(0), Some(0)));
        let view = s.game().characteristics(army);
        assert!(view.has_subtype("Orc") && view.has_subtype("Army"));
        assert_eq!(view.colors, [Color::Black].into());
        assert_eq!(view.pt(), (1, 1));
        assert_eq!(counters(&s, army), 1);
    }

    #[test]
    fn the_army_enters_before_it_gets_a_counter() {
        let mut s = five_color_setup(&[BOW, "Mentor of the Meek", "Anthem of Champions"]);
        for _ in 0..2 {
            s.force_permanent_on_battlefield(0, "Anthem of Champions");
        }
        s.force_permanent_on_battlefield(0, "Mentor of the Meek");
        // Bowmasters enters as a 3/3. Only the 0/0 Army enters small enough
        // for Mentor, even though it too is 3/3 by the time Mentor resolves.
        enter_until_target(&mut s, BOW);
        assert!(s.choose_target(OPPONENT));
        resolve_top(&mut s);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::PayOrNot,
            "Mentor offers payment".into(),
        );
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        let army = s.battlefield_permanents_named(0, ARMY)[0];
        assert_eq!(s.game().characteristics(army).pt(), (3, 3));
    }

    #[test]
    fn upkeep_is_not_the_draw_step_and_only_opponent_draws_count() {
        let mut s = five_color_setup(&[BOW, "Forest"]);
        s.force_permanent_on_battlefield(0, BOW);
        s.advance_to_active_step(1, StepKind::Upkeep);
        move_from_library(&mut s, 1, "Forest", ZoneType::Hand);
        s.game_mut().draw_cards(PlayerId(0), 1);
        s.pass_priority();
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        s.game_mut().draw_cards(PlayerId(1), 1);
        resolve_pings(&mut s, 1);
        s.advance_to_active_step(1, StepKind::Draw);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert_eq!(s.game().state.turn.history[1].cards_drawn, 2);
        s.game_mut().draw_cards(PlayerId(1), 1);
        resolve_pings(&mut s, 1);
        s.advance_to_active_step(0, StepKind::Draw);
        s.game_mut().draw_cards(PlayerId(1), 2);
        resolve_pings(&mut s, 2);
        assert_eq!(counters(&s, s.battlefield_permanents_named(0, ARMY)[0]), 4);
    }

    #[test]
    fn replacing_the_draw_with_exile_preserves_the_exception() {
        let eruth = "Eruth, Tormented Prophet";
        let mut s = five_color_setup(&[BOW, eruth]);
        s.force_permanent_on_battlefield(0, BOW);
        let prophet = s.force_permanent_on_battlefield(1, eruth);
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.game_mut().draw_cards(PlayerId(1), 1);
        s.advance_to_active_step(1, StepKind::Draw);
        assert_eq!(s.zone_size(1, ZoneType::Exile), 4);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        let object = card_of(&s, prophet);
        move_card(&mut s, object, ZoneType::Graveyard);
        s.game_mut().draw_cards(PlayerId(1), 1);
        s.pass_priority();
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert_eq!(s.current_step(), StepKind::Draw);
        s.game_mut().draw_cards(PlayerId(1), 1);
        resolve_pings(&mut s, 1);
    }

    #[test]
    fn replacing_the_turn_draw_with_two_draws_triggers_once() {
        let spock = "Mr. Spock, Science Officer";
        let mut s = five_color_setup(&[BOW, spock]);
        s.force_permanent_on_battlefield(0, BOW);
        s.force_permanent_on_battlefield(1, spock);
        s.advance_to_active_step(1, StepKind::Draw);
        assert_eq!(s.game().state.turn.history[1].cards_drawn, 2);
        resolve_pings(&mut s, 1);
        assert_eq!(counters(&s, s.battlefield_permanents_named(0, ARMY)[0]), 1);
    }

    #[test]
    fn illegal_target_prevents_amass() {
        let mut s = five_color_setup(&[BOW, "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        enter_until_target(&mut s, BOW);
        assert!(s.choose_target(Target::Permanent(ogre)));
        let object = card_of(&s, ogre);
        move_card(&mut s, object, ZoneType::Graveyard);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, ARMY).is_empty());
    }

    #[test]
    fn only_the_chosen_army_grows_and_becomes_an_orc() {
        let mut s = five_color_setup(&[BOW, "Goblin-town Flunkies", "Taurean Mauler"]);
        enter_and_settle(&mut s, "Goblin-town Flunkies");
        let goblins = s.battlefield_permanents_named(0, "Goblin Army Token")[0];
        let mauler = s.force_permanent_on_battlefield(0, "Taurean Mauler");
        enter_until_target(&mut s, BOW);
        assert!(s.choose_target(OPPONENT));
        resolve_top(&mut s);
        for chosen in [goblins, mauler] {
            let mut branch = s.clone();
            select_card(&mut branch, card_of(&s, chosen));
            settle(&mut branch);
            assert_eq!(counters(&branch, goblins), 1 + i32::from(chosen == goblins));
            assert_eq!(counters(&branch, mauler), i32::from(chosen == mauler));
            branch.advance_to_active_step(1, StepKind::Upkeep);
            let view = branch.game().characteristics(goblins);
            assert!(view.has_subtype("Goblin") && view.has_subtype("Army"));
            assert_eq!(view.has_subtype("Orc"), chosen == goblins);
            assert!(branch.battlefield_permanents_named(0, ARMY).is_empty());
        }
    }
}

/// Cranial Insertion 4052#q1 (CR 701.47a, 702.26b, 702.26d): while an Orc
/// Army is phased out, amass creates a second Orc Army token; once the first
/// phases back in with its original identity intact, the next amass chooses
/// one of the two to receive the counter.
#[test]
fn orcish_bowmasters_phased_out_army_creates_second_then_amass_chooses_one() {
    use crate::support::{
        inspect::{card_of, counters},
        play::{choose, enter_until_target, pass_until, resolve_top, select_card},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::game_object::PlayerId,
    };

    const BOW: &str = "Orcish Bowmasters";
    const ARMY: &str = "Orc Army Token";
    const OPPONENT: Target = Target::Player(PlayerId(1));

    let mut s = five_color_setup(&[BOW, "Galadriel's Dismissal"]);
    enter_until_target(&mut s, BOW);
    assert!(s.choose_target(OPPONENT));
    settle(&mut s);

    let [first_army] = s.battlefield_permanents_named(0, ARMY)[..] else {
        panic!("expected one initial Orc Army");
    };
    let first_card = card_of(&s, first_army);
    assert_eq!(counters(&s, first_army), 1);

    // Grow the original Army to 2 counters so the two Armies remain
    // distinguishable when both are on the battlefield together.
    s.game_mut().draw_cards(PlayerId(1), 1);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(OPPONENT));
    settle(&mut s);
    assert_eq!(counters(&s, first_army), 2);

    // Phase out the original Orc Army with unkicked Galadriel's Dismissal.
    cast(&mut s, "Galadriel's Dismissal");
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert!(s.choose_target(Target::Permanent(first_army)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.game().is_phased_out(first_army));

    // Opponent draws while the first Army is phased out: amass creates a second.
    s.game_mut().draw_cards(PlayerId(1), 1);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(OPPONENT));
    settle(&mut s);

    let armies = s.battlefield_permanents_named(0, ARMY);
    let second_army = armies
        .into_iter()
        .find(|&id| id != first_army && !s.game().is_phased_out(id))
        .expect("amass while phased out must create a second Orc Army");
    assert_ne!(card_of(&s, second_army), first_card);
    assert!(s.game().is_phased_out(first_army));
    assert_eq!(counters(&s, second_army), 1);

    // Advance through player 1's turn (normal draw stays exempt) to player 0's
    // next turn so the original Army phases back in at player 0's untap step.
    s.advance_to_active_step(1, StepKind::Main);
    assert!(s.game().is_phased_out(first_army));
    s.advance_to_active_step(0, StepKind::Main);
    assert!(!s.game().is_phased_out(first_army));
    assert!(!s.game().is_phased_out(second_army));
    assert_eq!(card_of(&s, first_army), first_card);
    assert_eq!(counters(&s, first_army), 2);
    assert_eq!(counters(&s, second_army), 1);
    let active_armies = s.battlefield_permanents_named(0, ARMY);
    assert_eq!(active_armies.len(), 2);
    assert!(active_armies.contains(&first_army));
    assert!(active_armies.contains(&second_army));

    // Next amass offers a choice between the two Armies; only the chosen one grows.
    s.game_mut().draw_cards(PlayerId(1), 1);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(OPPONENT));
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    let offered: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::SelectCard { object, .. } => Some(*object),
            _ => None,
        })
        .collect();
    assert_eq!(offered.len(), 2);
    assert!(offered.contains(&first_card));
    assert!(offered.contains(&card_of(&s, second_army)));
    for chosen in [first_army, second_army] {
        let mut branch = s.clone();
        select_card(&mut branch, card_of(&s, chosen));
        settle(&mut branch);
        assert_eq!(
            counters(&branch, first_army),
            2 + i32::from(chosen == first_army)
        );
        assert_eq!(
            counters(&branch, second_army),
            1 + i32::from(chosen == second_army)
        );
        assert_eq!(card_of(&branch, first_army), first_card);
        assert_eq!(branch.battlefield_permanents_named(0, ARMY).len(), 2);
    }
}

const ONE_RING: &str = "The One Ring";

/// Whether `caster`'s Lightning Bolt may target seat 0, the Ring's controller.
fn bolt_can_target_seat_zero(s: &mut crate::support::game::Scenario, caster: usize) -> bool {
    use crate::support::{game::force_new_card_in_hand, inspect::offered_targets, play::cast_card};
    use managym::state::game_object::PlayerId;
    s.set_player_mana_pool(caster, "R");
    let bolt = force_new_card_in_hand(s, caster, "Lightning Bolt");
    cast_card(s, bolt);
    let offered = offered_targets(s);
    assert!(offered.contains(&Target::Player(PlayerId(1))));
    offered.contains(&Target::Player(PlayerId(0)))
}

/// Entering after being cast gives its controller protection from everything
/// (even from their own spells); entering any other way does not.
#[test]
fn the_one_ring_protects_only_when_cast() {
    for cast_it in [true, false] {
        let mut s = five_color_setup(&[ONE_RING, "Lightning Bolt"]);
        if cast_it {
            cast(&mut s, ONE_RING);
            spend_colorless(&mut s);
            settle(&mut s);
        } else {
            s.force_permanent_on_battlefield(0, ONE_RING);
        }
        assert_eq!(
            bolt_can_target_seat_zero(&mut s, 0),
            !cast_it,
            "cast={cast_it}"
        );
    }
}

/// The protection lasts through the opponent's turn and ends when its
/// controller's next turn begins.
#[test]
fn the_one_ring_protection_expires_on_your_next_turn() {
    use managym::flow::turn::StepKind;
    for (seat, step, protected) in [(1, StepKind::Upkeep, true), (0, StepKind::Draw, false)] {
        let mut s = five_color_setup(&[ONE_RING, "Lightning Bolt"]);
        cast(&mut s, ONE_RING);
        spend_colorless(&mut s);
        settle(&mut s);
        s.advance_to_active_step(seat, step);
        assert_eq!(
            !bolt_can_target_seat_zero(&mut s, seat),
            protected,
            "seat={seat}"
        );
    }
}

/// {T}: a burden counter, then draw a card for each burden counter; each
/// upkeep costs 1 life per counter.
#[test]
fn the_one_ring_burdens_accumulate_cards_and_life_loss() {
    use crate::support::{
        game::set_counters,
        inspect::{counters_of, hand},
        play::activate,
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};
    let mut s = five_color_setup(&[ONE_RING]);
    let ring = s.force_permanent_on_battlefield(0, ONE_RING);
    let before = hand(&s, 0).len();
    activate(&mut s, ring, 0);
    settle(&mut s);
    assert_eq!(counters_of(&s, ring, CounterKind::Burden), 1);
    assert_eq!(hand(&s, 0).len(), before + 1);
    set_counters(&mut s, ring, CounterKind::Burden, 2);
    let life = s.life(0);
    s.advance_to_active_step(1, StepKind::Draw);
    s.advance_to_active_step(0, StepKind::Draw);
    settle(&mut s);
    assert_eq!(s.life(0), life - 2);
}

/// The One Ring ruling 2023-06-16: protection from everything prevents damage
/// to you, but damage that can't be prevented (Questing Beast) still reduces
/// your life total.
#[test]
fn the_one_ring_does_not_stop_unpreventable_damage() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{attack_with, cast, settle, spend_colorless},
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["The One Ring", "Questing Beast"]);
    cast(&mut s, "The One Ring");
    spend_colorless(&mut s);
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Main);
    let beast = s.force_permanent_on_battlefield(1, "Questing Beast");
    clear_summoning_sickness(&mut s, beast);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    attack_with(&mut s, beast);
    s.advance_to_active_step(1, StepKind::PostcombatMain);
    s.assert_life(0, 16);
}

/// The One Ring: with its ability on the stack, the Ring leaving the
/// battlefield makes the draw count use its last-known burden counters; no
/// new counter is placed on the departed Ring.
#[test]
fn the_one_ring_draw_uses_last_known_burden_counters() {
    use crate::support::{
        game::set_counters,
        inspect::{card_of, hand},
        play::{activate, move_and_settle},
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&[ONE_RING]);
    let ring = s.force_permanent_on_battlefield(0, ONE_RING);
    set_counters(&mut s, ring, CounterKind::Burden, 2);
    let card = card_of(&s, ring);
    let before = hand(&s, 0).len();
    activate(&mut s, ring, 0);
    move_and_settle(&mut s, card, ZoneType::Graveyard);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(hand(&s, 0).len(), before + 2);
}

mod samwise {
    use super::*;
    use crate::support::{
        game::{
            clear_summoning_sickness, enter_battlefield, move_card, move_from_library,
            until_end_of_turn,
        },
        inspect::{card_of, offered_targets, permanent, permanent_of},
        play::{
            attack_with, cast_owned, choose, enter_until_target, pass_until, resolve_top,
            select_card,
        },
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{effect::Modification, game_object::PlayerId, permanent::Designation},
    };

    const SAM: &str = "Samwise the Stouthearted";

    #[test]
    fn only_this_turns_battlefield_departure_is_optional_and_must_stay_legal() {
        let mut s = crate::support::game::response_priority_setup(&[SAM, "Gray Ogre"]);
        let old = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let old = card_of(&s, old);
        move_card(&mut s, old, ZoneType::Graveyard);
        s.advance_to_active_step(1, StepKind::Main);
        move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let object = card_of(&s, ogre);
        let died = move_card(&mut s, object, ZoneType::Graveyard);
        enter_until_target(&mut s, SAM);
        assert_eq!(offered_targets(&s), vec![Target::GraveyardCard(died)]);
        let mut skip = s.clone();
        choose(&mut skip, |a| matches!(a, Action::Decline { .. }));
        resolve_top(&mut skip);
        assert_eq!(zone_of(&skip, died), Some(ZoneType::Graveyard));
        assert_eq!(skip.game().state.players[0].ring_temptations, 1);
        assert!(s.choose_target(Target::GraveyardCard(died)));
        let mut illegal = s.clone();
        move_card(&mut illegal, died, ZoneType::Exile);
        settle(&mut illegal);
        assert_eq!(illegal.game().state.players[0].ring_temptations, 0);
        assert_eq!(illegal.zone_size(0, ZoneType::Command), 0);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, died), Some(ZoneType::Hand));
        let sam = s.battlefield_permanents_named(0, SAM)[0];
        assert!(permanent(&s, sam).has_designation(Designation::RingBearer));
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    }

    #[test]
    fn repeated_temptation_without_creatures_keeps_one_emblem() {
        let mut s = five_color_setup(&[SAM]);
        for n in 1..=5 {
            s.set_player_mana_pool(0, "WW");
            cast_owned(&mut s, SAM);
            resolve_top(&mut s);
            let sam = s.battlefield_permanents_named(0, SAM)[0];
            let object = card_of(&s, sam);
            move_card(&mut s, object, ZoneType::Hand);
            settle(&mut s);
            assert_eq!(s.game().state.players[0].ring_temptations, n);
            assert_eq!(s.zone_size(0, ZoneType::Command), 1);
        }
    }

    #[test]
    fn samwise_bearer_cannot_be_blocked_by_greater_power() {
        let mut s = five_color_setup(&[SAM, "Gray Ogre", "Craw Wurm"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        let large = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let equal = s.force_permanent_on_battlefield(1, "Gray Ogre");
        enter_battlefield(&mut s, SAM);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let object = card_of(&s, ogre);
        select_card(&mut s, object);
        let ring = s
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Command, PlayerId(0))[0];
        assert_eq!(
            s.game().state[ring].definition_id,
            managym::cards::content_pack::default_content_pack()
                .emblem_id("emblem.the_ring")
                .unwrap()
        );
        settle(&mut s);
        assert!(s.game().characteristics(ogre).is_legendary);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        let offered = |id| {
            s.action_space().actions.iter().any(|a| matches!(a,
            Action::DeclareBlocker { blocker, attacker: Some(target), .. } if *target == ogre && *blocker == id))
        };
        assert!(offered(equal));
        assert!(!offered(large));
    }

    #[test]
    fn restriction_reads_live_power_and_only_binds_the_bearer() {
        for (pump, wurm_blocks, bearer_chosen) in
            [(0, false, true), (4, true, true), (0, true, false)]
        {
            let mut s = five_color_setup(&[SAM, "Gray Ogre", "Craw Wurm"]);
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            clear_summoning_sickness(&mut s, ogre);
            let other = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
            enter_battlefield(&mut s, SAM);
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            let chosen = if bearer_chosen { ogre } else { other };
            let object = card_of(&s, chosen);
            select_card(&mut s, object);
            settle(&mut s);
            if pump > 0 {
                until_end_of_turn(
                    &mut s,
                    ogre,
                    Modification::ModifyPt {
                        power: pump,
                        toughness: 0,
                    },
                );
            }
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, ogre);
            pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
            let offered = s.action_space().actions.iter().any(|a| {
                matches!(a, Action::DeclareBlocker { blocker, attacker: Some(target), .. }
                    if *target == ogre && *blocker == wurm)
            });
            assert_eq!(offered, wurm_blocks, "pump {pump}, bearer {bearer_chosen}");
        }
    }

    #[test]
    fn combat_abilities_accumulate_and_remember_each_blocker() {
        for tier in 1..=4 {
            let mut s = five_color_setup(&[SAM, "Gray Ogre", "Wall of Stone"]);
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            clear_summoning_sickness(&mut s, ogre);
            let object = card_of(&s, ogre);
            for _ in 0..tier {
                let sam = enter_battlefield(&mut s, SAM);
                pass_until(&mut s, ActionSpaceKind::LookAndSelect);
                select_card(&mut s, object);
                settle(&mut s);
                assert!(permanent(&s, ogre).has_designation(Designation::RingBearer));
                let source = card_of(&s, sam);
                move_card(&mut s, source, ZoneType::Exile);
            }
            until_end_of_turn(&mut s, ogre, Modification::LoseAllAbilities);
            assert!(s.game().characteristics(ogre).is_legendary);
            let walls = [0, 1].map(|_| {
                let wall = s.force_permanent_on_battlefield(1, "Wall of Stone");
                card_of(&s, wall)
            });
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            let library = s.zone_size(0, ZoneType::Library);
            assert_eq!(s.zone_size(0, ZoneType::Hand), 0);
            attack_with(&mut s, ogre);
            s.advance_until(
                |s| s.action_space().kind == ActionSpaceKind::DeclareBlocker,
                "no blockers".into(),
            );
            assert_eq!(
                library - s.zone_size(0, ZoneType::Library),
                usize::from(tier >= 2)
            );
            assert_eq!(s.zone_size(0, ZoneType::Hand), 0);
            let mut open = s.clone();
            let life = open.life(1);
            open.advance_to_active_step(0, StepKind::CombatDamage);
            assert_eq!(open.life(1), life - 2);
            open.advance_to_active_step(0, StepKind::PostcombatMain);
            assert_eq!(open.life(1), life - 2 - if tier >= 4 { 3 } else { 0 });

            s.declare_block();
            s.declare_block();
            s.advance_to_active_step(0, StepKind::CombatDamage);
            assert_eq!(
                s.game().state.delayed_triggers.len(),
                if tier >= 3 { 2 } else { 0 }
            );
            if tier == 3 {
                let mut changed = s.clone();
                let stolen = permanent_of(&changed, walls[0]).unwrap();
                until_end_of_turn(&mut changed, stolen, Modification::Control);
                let gone = move_card(&mut changed, walls[1], ZoneType::Exile);
                let returned = move_card(&mut changed, gone, ZoneType::Battlefield);
                changed.advance_to_active_step(0, StepKind::EndOfCombat);
                assert_eq!(permanent(&changed, stolen).controller, PlayerId(0));
                changed.advance_to_active_step(0, StepKind::PostcombatMain);
                assert_eq!(zone_of(&changed, walls[0]), Some(ZoneType::Graveyard));
                assert_eq!(zone_of(&changed, returned), Some(ZoneType::Battlefield));
                assert_eq!(zone_of(&changed, object), Some(ZoneType::Battlefield));
            }
            s.advance_to_active_step(0, StepKind::PostcombatMain);
            assert_eq!(s.life(1), life);
            for wall in walls {
                assert_eq!(
                    zone_of(&s, wall),
                    Some(if tier >= 3 {
                        ZoneType::Graveyard
                    } else {
                        ZoneType::Battlefield
                    })
                );
            }
        }
    }

    #[test]
    fn switching_bearers_releases_the_previous_one_and_flicker_resets_the_next() {
        let mut s = five_color_setup(&[SAM, "Gray Ogre", "Craw Wurm"]);
        let first = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let second = s.force_permanent_on_battlefield(0, "Craw Wurm");
        for id in [first, second] {
            let sam = enter_battlefield(&mut s, SAM);
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            let chosen = card_of(&s, id);
            select_card(&mut s, chosen);
            settle(&mut s);
            assert!(s.game().characteristics(id).is_legendary);
            let source = card_of(&s, sam);
            move_card(&mut s, source, ZoneType::Exile);
        }
        assert!(!s.game().characteristics(first).is_legendary);
        let chosen = card_of(&s, second);
        let gone = move_card(&mut s, chosen, ZoneType::Exile);
        let returned = move_card(&mut s, gone, ZoneType::Battlefield);
        let returned = permanent_of(&s, returned).unwrap();
        assert!(!permanent(&s, returned).has_designation(Designation::RingBearer));
        assert!(!s.game().characteristics(returned).is_legendary);
    }

    #[test]
    fn solver_combines_ring_bearer_restriction_with_menace_and_must_block() {
        use managym::state::card::{Keyword, Keywords, Restriction};

        // Menace with 1 equal-power and 1 greater-power defender: no legal pair exists.
        let mut s = five_color_setup(&[SAM, "Gray Ogre", "Craw Wurm"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Craw Wurm");
        enter_battlefield(&mut s, SAM);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let object = card_of(&s, ogre);
        select_card(&mut s, object);
        settle(&mut s);
        until_end_of_turn(
            &mut s,
            ogre,
            Modification::AddKeywords(Keywords::of(&[Keyword::Menace])),
        );
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        s.advance_until(
            |s| {
                s.action_space().kind == ActionSpaceKind::DeclareBlocker
                    || s.current_step() == StepKind::CombatDamage
            },
            "combat never reached blockers or damage".into(),
        );
        while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
            assert!(
                !s.action_space().actions.iter().any(|a| matches!(
                    a,
                    Action::DeclareBlocker {
                        attacker: Some(target),
                        ..
                    } if *target == ogre
                )),
                "greater-power Craw Wurm cannot pair with Gray Ogre to satisfy menace"
            );
            s.step_action(0);
        }

        // Menace with 2 equal-power and 1 greater-power defender: committing one forces the second.
        let mut s = five_color_setup(&[SAM, "Gray Ogre", "Craw Wurm"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        let b1 = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let b2 = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        enter_battlefield(&mut s, SAM);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let object = card_of(&s, ogre);
        select_card(&mut s, object);
        settle(&mut s);
        until_end_of_turn(
            &mut s,
            ogre,
            Modification::AddKeywords(Keywords::of(&[Keyword::Menace])),
        );
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        let mut committed = 0usize;
        let mut forced_second = false;
        while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
            assert!(!s.action_space().actions.iter().any(|a| matches!(
                a,
                Action::DeclareBlocker {
                    blocker,
                    attacker: Some(target),
                    ..
                } if *blocker == wurm && *target == ogre
            )));
            if s.action_space().actions.iter().any(|a| {
                matches!(
                    a,
                    Action::DeclareBlocker {
                        blocker,
                        attacker: Some(target),
                        ..
                    } if (*blocker == b1 || *blocker == b2) && *target == ogre
                )
            }) {
                if committed == 1 {
                    assert!(
                        !s.action_space().actions.iter().any(|a| matches!(
                            a,
                            Action::DeclareBlocker {
                                blocker,
                                attacker: None,
                                ..
                            } if *blocker == b1 || *blocker == b2
                        )),
                        "second equal-power blocker must complete the menace pair"
                    );
                    forced_second = true;
                }
                choose(&mut s, |a| {
                    matches!(
                        a,
                        Action::DeclareBlocker {
                            blocker,
                            attacker: Some(target),
                            ..
                        } if (*blocker == b1 || *blocker == b2) && *target == ogre
                    )
                });
                committed += 1;
            } else {
                s.step_action(0);
            }
        }
        assert_eq!(committed, 2);
        assert!(forced_second);

        // MustBeBlocked with 1 equal-power and 1 greater-power defender: equal must block, larger cannot.
        let mut s = five_color_setup(&[SAM, "Gray Ogre", "Craw Wurm"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        let equal = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        enter_battlefield(&mut s, SAM);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let object = card_of(&s, ogre);
        select_card(&mut s, object);
        settle(&mut s);
        until_end_of_turn(
            &mut s,
            ogre,
            Modification::Restriction(Restriction::MustBeBlocked),
        );
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        let mut saw_equal_forced = false;
        while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
            assert!(!s.action_space().actions.iter().any(|a| matches!(
                a,
                Action::DeclareBlocker {
                    blocker,
                    attacker: Some(target),
                    ..
                } if *blocker == wurm && *target == ogre
            )));
            if s.action_space().actions.iter().any(|a| {
                matches!(
                    a,
                    Action::DeclareBlocker {
                        blocker,
                        attacker: Some(target),
                        ..
                    } if *blocker == equal && *target == ogre
                )
            }) {
                assert!(
                    !s.action_space().actions.iter().any(|a| matches!(
                        a,
                        Action::DeclareBlocker {
                            blocker,
                            attacker: None,
                            ..
                        } if *blocker == equal
                    )),
                    "equal-power blocker must satisfy MustBeBlocked"
                );
                saw_equal_forced = true;
            }
            s.step_action(0);
        }
        assert!(saw_equal_forced);
    }

    #[test]
    fn cloning_a_ring_bearer_does_not_copy_the_designation_or_legendary() {
        use crate::support::play::cast_clone_as;

        let mut s = five_color_setup(&[SAM, "Gray Ogre", "Clone"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        enter_battlefield(&mut s, SAM);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let object = card_of(&s, ogre);
        select_card(&mut s, object);
        settle(&mut s);
        assert!(permanent(&s, ogre).has_designation(Designation::RingBearer));
        assert!(s.game().characteristics(ogre).is_legendary);

        let copy_obj = cast_clone_as(&mut s, ogre);
        let copy = permanent_of(&s, copy_obj).expect("clone stayed on battlefield");
        assert!(permanent(&s, ogre).has_designation(Designation::RingBearer));
        assert!(s.game().characteristics(ogre).is_legendary);
        assert!(!permanent(&s, copy).has_designation(Designation::RingBearer));
        assert!(!s.game().characteristics(copy).is_legendary);
    }

    #[test]
    fn planeswalker_is_not_offered_and_noncreature_bearer_keeps_designation() {
        use crate::support::game::planeswalker_with_loyalty;

        // With only a planeswalker on board, temptation advances without offering it.
        let mut s = five_color_setup(&[SAM, "Jace, the Mind Sculptor", "Sol Ring"]);
        let jace = planeswalker_with_loyalty(&mut s, "Jace, the Mind Sculptor", 3);
        let ring_artifact = s.force_permanent_on_battlefield(0, "Sol Ring");
        s.set_player_mana_pool(0, "WW");
        cast_owned(&mut s, SAM);
        resolve_top(&mut s);
        let sam = s.battlefield_permanents_named(0, SAM)[0];
        let sam_obj = card_of(&s, sam);
        move_card(&mut s, sam_obj, ZoneType::Hand);
        settle(&mut s);
        assert_eq!(s.game().state.players[0].ring_temptations, 1);
        assert!(!permanent(&s, jace).has_designation(Designation::RingBearer));
        assert!(!permanent(&s, ring_artifact).has_designation(Designation::RingBearer));

        // An animated noncreature chosen as Ring-bearer keeps the designation after reverting.
        until_end_of_turn(&mut s, ring_artifact, Modification::BecomeCreature);
        until_end_of_turn(
            &mut s,
            ring_artifact,
            Modification::SetBasePt {
                power: Some(3),
                toughness: Some(3),
            },
        );
        enter_battlefield(&mut s, SAM);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let artifact_obj = card_of(&s, ring_artifact);
        select_card(&mut s, artifact_obj);
        settle(&mut s);
        assert!(permanent(&s, ring_artifact).has_designation(Designation::RingBearer));
        assert!(s.game().characteristics(ring_artifact).is_legendary);

        s.advance_to_active_step(1, StepKind::Main);
        assert!(!s.game().characteristics(ring_artifact).types.is_creature());
        assert!(permanent(&s, ring_artifact).has_designation(Designation::RingBearer));
        assert!(s.game().characteristics(ring_artifact).is_legendary);
    }
}

fn anduril_attack(creature: &str) -> crate::support::game::Scenario {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{activate, attack_with},
    };
    let mut s = five_color_setup(&["Andúril, Flame of the West", creature]);
    let host = s.force_permanent_on_battlefield(0, creature);
    clear_summoning_sickness(&mut s, host);
    let anduril = s.force_permanent_on_battlefield(0, "Andúril, Flame of the West");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, anduril, 0);
    assert!(s.choose_target(Target::Permanent(host)));
    settle(&mut s);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, host);
    settle(&mut s);
    s
}

fn attacking_spirits(s: &crate::support::game::Scenario) -> usize {
    let combat = s.game().state.combat.as_ref().unwrap();
    s.battlefield_permanents_named(0, "Spirit Token")
        .into_iter()
        .filter(|id| combat.attackers().any(|a| a == *id))
        .count()
}

/// Andúril: a nonlegendary equipped attacker makes two tapped Spirits that are
/// not attacking.
#[test]
fn anduril_makes_two_tapped_spirits_for_a_nonlegendary_attacker() {
    let s = anduril_attack("Gray Ogre");
    let spirits = s.battlefield_permanents_named(0, "Spirit Token");
    assert_eq!(spirits.len(), 2);
    assert!(spirits
        .iter()
        .all(|&id| crate::support::inspect::tapped(&s, id)));
    assert_eq!(attacking_spirits(&s), 0);
}

/// Andúril: a legendary equipped attacker makes the Spirits tapped and attacking.
#[test]
fn anduril_makes_the_spirits_attack_alongside_a_legendary_creature() {
    let s = anduril_attack("Yargle, Goliath of Otaria");
    assert_eq!(s.battlefield_permanents_named(0, "Spirit Token").len(), 2);
    assert_eq!(attacking_spirits(&s), 2);
    assert_eq!(
        s.game()
            .characteristics(s.battlefield_permanents_named(0, "Yargle, Goliath of Otaria")[0])
            .pt(),
        (6, 10)
    );
}

/// Andúril attached to an opposing creature (CR 303.4e: its controller stays
/// you): when that creature attacks, you create the tapped Spirits, and they
/// do not attack.
#[test]
fn anduril_on_an_opponents_creature_gives_its_controller_the_spirits() {
    use crate::support::{game::clear_summoning_sickness, inspect::tapped, play::attack_with};
    use managym::state::game_object::AttachmentTarget;
    let mut s = five_color_setup(&["Andúril, Flame of the West", "Gray Ogre"]);
    let host = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, host);
    let anduril = s.force_permanent_on_battlefield(0, "Andúril, Flame of the West");
    let host_object = s.game().permanent_object(host).expect("host object");
    s.game_mut().state.permanents[anduril]
        .as_mut()
        .unwrap()
        .attached_to = Some(AttachmentTarget::Permanent(host_object));
    s.advance_to_active_step(1, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, host);
    settle(&mut s);
    let spirits = s.battlefield_permanents_named(0, "Spirit Token");
    assert_eq!(spirits.len(), 2);
    assert!(s.battlefield_permanents_named(1, "Spirit Token").is_empty());
    assert!(spirits.iter().all(|&id| tapped(&s, id)));
    assert_eq!(attacking_spirits(&s), 0);
}

mod samwise_gamgee {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{now, offered_targets, zone_of},
        play::{activate, enter_and_settle, select_cost_cards, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    #[test]
    fn nontoken_creatures_entering_make_food_but_samwise_itself_does_not() {
        let mut s = five_color_setup(&["Samwise Gamgee", "Gray Ogre"]);
        enter_and_settle(&mut s, "Samwise Gamgee");
        assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
        enter_and_settle(&mut s, "Gray Ogre");
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
    }

    #[test]
    fn three_foods_return_a_historic_card_only() {
        let mut s = five_color_setup(&["Samwise Gamgee", "Gray Ogre", "Pia and Kiran Nalaar"]);
        let samwise = s.force_permanent_on_battlefield(0, "Samwise Gamgee");
        for _ in 0..3 {
            enter_and_settle(&mut s, "Gray Ogre");
        }
        let pia = plant_in_graveyard(&mut s, 0, "Pia and Kiran Nalaar");
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        activate(&mut s, samwise, 0);
        select_cost_cards(&mut s);
        let targets = offered_targets(&s);
        assert_eq!(targets.len(), 1);
        assert!(s.choose_target(Target::GraveyardCard(pia)));
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, pia)), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Graveyard));
        assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
    }
}

#[test]
fn gandalf_doubles_only_death_triggers_that_include_the_artifact() {
    use crate::support::inspect::counters_of;
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&[
        "Gandalf the White",
        "Chainsaw",
        "Ajani, Nacatl Pariah",
        "Savannah Lions",
        "Gingerbrute",
        "Pyroclasm",
    ]);
    s.force_permanent_on_battlefield(0, "Gandalf the White");
    let saw = s.force_permanent_on_battlefield(0, "Chainsaw");
    let ajani = s.force_permanent_on_battlefield(0, "Ajani, Nacatl Pariah");
    crate::support::game::set_counters(&mut s, ajani, CounterKind::PlusOnePlusOne, 2);
    s.force_permanent_on_battlefield(0, "Savannah Lions");
    s.force_permanent_on_battlefield(1, "Gingerbrute");
    cast(&mut s, "Pyroclasm");
    spend_colorless(&mut s);
    crate::support::play::resolve_top(&mut s);
    crate::support::play::pass_until(&mut s, managym::agent::action::ActionSpaceKind::Priority);
    // Chainsaw sees both deaths as one event. Ajani sees only the Lions.
    assert_eq!(s.game().state.stack_objects.len(), 3);
    settle(&mut s);
    assert_eq!(counters_of(&s, saw, CounterKind::Rev), 2);
}

#[test]
fn gandalf_doubles_a_single_trigger_for_two_artifact_tokens_entering() {
    let watcher = "Mister Fantastic, Reed Richards";
    let mut s = five_color_setup(&["Gandalf the White", watcher, "Bristlebud Farmer"]);
    s.force_permanent_on_battlefield(0, "Gandalf the White");
    s.force_permanent_on_battlefield(0, watcher);
    let before = s.zone_size(0, ZoneType::Hand);
    cast(&mut s, "Bristlebud Farmer");
    spend_colorless(&mut s);
    crate::support::play::settle_answering_may(&mut s, true);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 2);
    assert_eq!(s.zone_size(0, ZoneType::Hand), before + 2);
}

/// Boromir only counters spells cast without mana: a paid Lightning Bolt
/// resolves, and sacrificing Boromir makes your other creatures indestructible.
#[test]
fn boromir_leaves_paid_spells_alone_and_sacrifices_for_indestructible() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::zone_of,
        play::{activate_first, cast_card, settle, spend_colorless},
    };
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&[
        "Boromir, Warden of the Tower",
        "Craw Wurm",
        "Lightning Bolt",
    ]);
    let boromir = s.force_permanent_on_battlefield(0, "Boromir, Warden of the Tower");
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    s.pass_priority();
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(0))));
    spend_colorless(&mut s);
    settle(&mut s);
    s.assert_life(0, 17);
    activate_first(&mut s, boromir);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Boromir, Warden of the Tower")
        .is_empty());
    assert!(s
        .game()
        .characteristics(wurm)
        .keywords
        .has(Keyword::Indestructible));
}

/// Boromir counters a spell cast with no mana spent, yet the cast still
/// happened: the opponent's cast trigger (prowess) resolves and the counted
/// spell keeps its place in the game's history.
#[test]
fn boromir_counters_a_free_spell_that_still_triggers_cast_abilities() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{now, zone_of},
        play::cast_card,
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&[
        "Boromir, Warden of the Tower",
        "Monastery Swiftspear",
        "Mishra's Bauble",
    ]);
    s.force_permanent_on_battlefield(0, "Boromir, Warden of the Tower");
    let swift = s.force_permanent_on_battlefield(1, "Monastery Swiftspear");
    s.advance_to_active_step(1, StepKind::Main);
    let bauble = force_new_card_in_hand(&mut s, 1, "Mishra's Bauble");
    cast_card(&mut s, bauble);
    settle(&mut s);
    assert_eq!(
        zone_of(&s, now(&s, bauble)),
        Some(ZoneType::Graveyard),
        "no mana was spent, so Boromir counters it"
    );
    assert_eq!(
        s.game().characteristics(swift).power,
        2,
        "prowess still triggered and resolved"
    );
}

/// A spell cast with an alternative cost that includes mana (flashback) is
/// not countered by Boromir.
#[test]
fn boromir_leaves_a_flashback_spell_paid_with_mana_alone() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{hand, now, zone_of},
        play::cast_card,
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Boromir, Warden of the Tower", "Think Twice"]);
    s.force_permanent_on_battlefield(0, "Boromir, Warden of the Tower");
    s.advance_to_active_step(1, StepKind::Main);
    let think = plant_in_graveyard(&mut s, 1, "Think Twice");
    s.set_player_mana_pool(1, "2U");
    let before = hand(&s, 1).len();
    cast_card(&mut s, think);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, think)), Some(ZoneType::Exile));
    assert_eq!(hand(&s, 1).len(), before + 1, "Think Twice drew a card");
}
